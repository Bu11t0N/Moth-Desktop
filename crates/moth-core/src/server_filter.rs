//! Behavior reference: Bu11t0N/Moth, ServerFilter.kt (554ff62, GPL-3.0).
//! Rules apply to current profile names, including after a subscription refresh.
use crate::{Library, Profile};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServerFilterMode {
    #[default]
    Exclude,
    Only,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerKeyword {
    pub text: String,
    pub enabled: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerFilter {
    pub mode: ServerFilterMode,
    pub keywords: Vec<ServerKeyword>,
    pub hide_unavailable: bool,
}

impl ServerFilter {
    pub fn validate(&self) -> Result<(), &'static str> {
        let mut unique = HashSet::new();
        if self.keywords.len() > 50
            || self.keywords.iter().any(|k| {
                k.text.is_empty()
                    || k.text.encode_utf16().count() > 64
                    || k.text.chars().any(char::is_control)
                    || k.text.split_whitespace().collect::<Vec<_>>().join(" ") != k.text
                    || !unique.insert(k.text.to_lowercase())
            })
        {
            return Err("Некорректный фильтр серверов");
        }
        Ok(())
    }

    fn matcher(&self) -> impl Fn(&str) -> bool + '_ {
        let terms: Vec<_> = self
            .keywords
            .iter()
            .filter(|k| k.enabled)
            .map(|k| k.text.to_lowercase())
            .collect();
        move |name| {
            if terms.is_empty() {
                return true;
            }
            let name = name.to_lowercase();
            terms.iter().any(|term| name.contains(term)) == (self.mode == ServerFilterMode::Only)
        }
    }
}

impl Library {
    /// One authoritative match for the visible list and automatic candidates.
    /// Temporary search, favorites and old probe failures never restrict failover.
    pub fn filtered_out(&self) -> Vec<Uuid> {
        let matches = self.server_filter.matcher();
        self.profiles
            .iter()
            .filter(|p| !matches(&p.name))
            .map(|p| p.id)
            .collect()
    }

    pub fn automatic_candidate(&self, id: Uuid) -> bool {
        !self.archived.contains(&id)
            && self
                .profiles
                .iter()
                .any(|p| p.id == id && self.server_filter.matcher()(&p.name))
    }

    pub fn failover_candidates(&self, primary: Uuid) -> Vec<&Profile> {
        let matches = self.server_filter.matcher();
        let mut backups: Vec<_> = self
            .profiles
            .iter()
            .filter(|p| p.id != primary && !self.archived.contains(&p.id) && matches(&p.name))
            .collect();
        let favorites: HashSet<_> = self.favorites.iter().copied().collect();
        backups.sort_by_key(|p| !favorites.contains(&p.id));
        backups.truncate(7);
        backups
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import_links;

    fn keyword(text: &str, enabled: bool) -> ServerKeyword {
        ServerKeyword {
            text: text.to_owned(),
            enabled,
        }
    }

    #[test]
    fn old_store_and_inactive_terms_leave_all_names_visible() {
        let mut library: Library =
            serde_json::from_str(r#"{"profiles":[],"selected":null}"#).unwrap();
        assert!(library.server_filter.matcher()("Any"));
        library.server_filter.mode = ServerFilterMode::Only;
        library.server_filter.keywords.push(keyword("РУ", false));
        assert!(library.server_filter.matcher()("Any"));
        library.server_filter.keywords[0].enabled = true;
        assert!(!library.server_filter.matcher()("Any"));
        assert!(library.server_filter.matcher()("Маршрут"));
        let restored: Library =
            serde_json::from_slice(&serde_json::to_vec(&library).unwrap()).unwrap();
        assert!(!restored.server_filter.matcher()("Any"));
        assert!(restored.server_filter.matcher()("Маршрут"));
    }

    #[test]
    fn bounds_and_uniqueness_apply_to_disabled_terms_too() {
        for invalid in ["", " a", "a  b", "a\0", &"💡".repeat(33)] {
            let filter = ServerFilter {
                keywords: vec![keyword(invalid, false)],
                ..Default::default()
            };
            assert!(filter.validate().is_err());
        }
        let mut filter = ServerFilter {
            keywords: vec![keyword("Test", false), keyword("TEST", true)],
            ..Default::default()
        };
        assert!(filter.validate().is_err());
        filter.keywords = (0..51).map(|i| keyword(&i.to_string(), true)).collect();
        assert!(filter.validate().is_err());
    }

    #[test]
    fn failover_respects_renames_favorites_archive_and_limit() {
        let mut library = Library::default();
        for i in 0..12 {
            let link = format!("trojan://fake@s{i}.example.org:443#Group{i}");
            library.add(import_links(&link).unwrap());
        }
        let ids: Vec<_> = library.profiles.iter().map(|p| p.id).collect();
        library.favorites = vec![ids[10], ids[11]];
        library.archived = vec![ids[1]];
        library.server_filter.keywords = vec![keyword("group10", true)];
        assert_eq!(library.filtered_out(), vec![ids[10]]);
        assert!(!library.automatic_candidate(ids[10]));
        assert!(!library.automatic_candidate(ids[1]));
        let backups = library.failover_candidates(ids[0]);
        assert_eq!(backups.len(), 7);
        assert_eq!(backups[0].id, ids[11]);
        assert!(backups
            .iter()
            .all(|p| ![ids[0], ids[1], ids[10]].contains(&p.id)));
        library.profiles[10].name = "New name".into();
        library.server_filter.mode = ServerFilterMode::Only;
        assert!(library.failover_candidates(ids[0]).is_empty());
        assert_eq!(library.filtered_out(), ids);
    }
}
