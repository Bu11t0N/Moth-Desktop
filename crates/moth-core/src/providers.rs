//! Subscription-only identity, limited provider metadata and change records.
//! Android Moth 1.0.4 (554ff62), see THIRD_PARTY.md and docs/PROVIDERS-040.ru.md.
use crate::{
    default_agent, subscription_url, Library, Profile, Quota, Subscription, SubscriptionDevice,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct ProviderPreferences {
    pub hwid_enabled: bool,
    pub device_enabled: bool,
    pub custom_hwid: String,
    /// Empty selects the current build's Moth version.
    pub user_agent: String,
    pub device: SubscriptionDevice,
    pub traffic_warning: u8,
    pub expiry_warning: bool,
}
impl Default for ProviderPreferences {
    fn default() -> Self {
        Self {
            hwid_enabled: true,
            device_enabled: true,
            custom_hwid: String::new(),
            user_agent: String::new(),
            device: SubscriptionDevice::default(),
            traffic_warning: 90,
            expiry_warning: true,
        }
    }
}

pub(crate) fn printable(value: &str, max: usize) -> bool {
    value.len() <= max && value.bytes().all(|b| (32..=126).contains(&b))
}

impl ProviderPreferences {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.custom_hwid.is_empty()
            && (!(10..=64).contains(&self.custom_hwid.len())
                || !self
                    .custom_hwid
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'=' | b'-')))
        {
            return Err("HWID: 10–64 символа A–Z, a–z, 0–9, = или -");
        }
        if !printable(&self.user_agent, 160)
            || (!self.user_agent.is_empty() && self.user_agent.trim().is_empty())
            || !printable(&self.device.os, 64)
            || !printable(&self.device.os_version, 64)
            || !printable(&self.device.model, 120)
            || !matches!(self.traffic_warning, 0 | 75..=95)
        {
            return Err("Проверьте параметры подписок и порог трафика");
        }
        Ok(())
    }
    pub fn summary(&self, defaults: &SubscriptionDevice) -> ProviderSummary {
        ProviderSummary {
            hwid_enabled: self.hwid_enabled,
            device_enabled: self.device_enabled,
            has_custom_hwid: !self.custom_hwid.is_empty(),
            user_agent: self.user_agent.clone(),
            device: self.device.clone(),
            defaults: defaults.clone(),
            traffic_warning: self.traffic_warning,
            expiry_warning: self.expiry_warning,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSummary {
    hwid_enabled: bool,
    device_enabled: bool,
    has_custom_hwid: bool,
    user_agent: String,
    device: SubscriptionDevice,
    defaults: SubscriptionDevice,
    traffic_warning: u8,
    expiry_warning: bool,
}

/// Created once per download from the same locked library as the source generation.
/// Never serialized or kept in a policy preview.
pub struct SubscriptionIdentity {
    pub hwid_enabled: bool,
    pub device_enabled: bool,
    pub hwid: String,
    pub user_agent: String,
    pub device: SubscriptionDevice,
}
impl Library {
    pub fn subscription_identity(&self, defaults: SubscriptionDevice) -> SubscriptionIdentity {
        let p = &self.provider_preferences;
        let resolve = |s: &str, fallback: String| {
            if s.trim().is_empty() {
                fallback
            } else {
                s.trim().to_owned()
            }
        };
        SubscriptionIdentity {
            hwid_enabled: p.hwid_enabled,
            device_enabled: p.device_enabled,
            hwid: resolve(&p.custom_hwid, self.device_id.to_string()),
            user_agent: resolve(&p.user_agent, default_agent()),
            device: SubscriptionDevice {
                os: resolve(&p.device.os, defaults.os),
                os_version: resolve(&p.device.os_version, defaults.os_version),
                model: resolve(&p.device.model, defaults.model),
            },
        }
    }
    pub fn set_provider_preferences(
        &mut self,
        values: ProviderPreferences,
    ) -> Result<(), &'static str> {
        values.validate()?;
        if self.subscriptions.iter().any(|s| s.generation == u64::MAX) {
            return Err("Счётчик обновлений исчерпан");
        }
        for source in &mut self.subscriptions {
            source.generation += 1;
        }
        self.provider_preferences = values;
        Ok(())
    }
}

/// URLs may include account tokens. They never enter a snapshot.
#[derive(Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct ProviderMetadata {
    pub announcement: String,
    pub support: Option<String>,
    pub website: Option<String>,
    pub news: Option<String>,
    pub logo: Option<String>,
}
fn decoded(raw: &str) -> Option<String> {
    let value = raw.trim().trim_matches('"').trim();
    if value.len() > 8192 {
        return None;
    }
    if value
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("base64:"))
    {
        crate::import::decode_base64(&value[7..]).ok()
    } else {
        Some(value.to_owned())
    }
}
fn clean(raw: &str, limit: usize) -> String {
    raw.chars()
        .filter(|&ch| ch == '\n' || !(ch.is_control() || matches!(ch, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')))
        .take(limit)
        .collect::<String>().trim().to_owned()
}
impl ProviderMetadata {
    pub const HEADERS: [&'static str; 9] = [
        "announce",
        "support-url",
        "profile-web-page-url",
        "announce-url",
        "profile-logo",
        "x-logo-url",
        "profile-icon",
        "logo-url",
        "logo",
    ];
    pub fn parse(headers: &BTreeMap<String, String>, body: &str, source: &str) -> Self {
        let mut names = BTreeMap::new();
        for line in body.lines().take(128) {
            if let Some((key, value)) = line
                .trim()
                .strip_prefix('#')
                .and_then(|s| s.split_once(':'))
            {
                let key = key.trim().to_ascii_lowercase();
                if Self::HEADERS.contains(&key.as_str()) {
                    names.entry(key).or_insert(value);
                }
            }
        }
        let field = |key: &str| {
            headers
                .get(key)
                .map(String::as_str)
                .or_else(|| names.get(key).copied())
                .and_then(decoded)
        };
        let link = |key: &str| {
            let value = field(key)?;
            if value.len() > 2048 || value.chars().any(char::is_whitespace) {
                return None;
            }
            let url = subscription_url(&value, false).ok()?;
            if url.as_str() == source {
                return None;
            }
            Some(url.to_string())
        };
        let logo = Self::HEADERS[4..].iter().find_map(|key| {
            let raw = link(key)?;
            let url = subscription_url(&raw, false).ok()?;
            let origin = subscription_url(source, false).ok()?;
            (url.origin() == origin.origin() && url != origin).then_some(raw)
        });
        Self {
            announcement: field("announce")
                .map(|s| clean(&s, 1200))
                .unwrap_or_default(),
            support: link("support-url"),
            website: link("profile-web-page-url"),
            news: link("announce-url"),
            logo,
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionChange {
    pub at: u64,
    pub added: Vec<String>,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub metadata: bool,
    pub policy: bool,
    pub truncated: bool,
}
impl SubscriptionChange {
    pub fn between(source: &Subscription, old: &[Profile], new: &[Profile], now: u64) -> Self {
        let mut entry = Self {
            at: now,
            ..Default::default()
        };
        let mut previous: HashMap<_, _> = old
            .iter()
            .filter(|p| source.profiles.contains(&p.id))
            .map(|p| (p.id, p))
            .collect();
        let mut additions = Vec::new();
        for profile in new {
            if let Some(before) = previous.remove(&profile.id) {
                if profile != before {
                    entry.changed.push(clean(&profile.name, 100));
                }
            } else {
                additions.push(profile);
            }
        }
        // Same label with a changed endpoint counts as a change in history only.
        // Never move selection or consent solely because the label matched.
        for profile in additions {
            if let Some(id) = source
                .profiles
                .iter()
                .find(|id| previous.get(id).is_some_and(|p| p.name == profile.name))
            {
                previous.remove(id);
                entry.changed.push(clean(&profile.name, 100));
            } else {
                entry.added.push(clean(&profile.name, 100));
            }
        }
        for id in &source.profiles {
            if let Some(p) = previous.get(id) {
                entry.removed.push(clean(&p.name, 100));
            }
        }
        entry
    }
    fn count(&self) -> usize {
        self.added.len() + self.removed.len() + self.changed.len()
    }
}
impl Subscription {
    pub fn finish_update(&mut self, quota: Quota, mut change: SubscriptionChange) {
        change.metadata = self.quota.total_bytes != quota.total_bytes
            || self.quota.expires != quota.expires
            || self.quota.provider != quota.provider;
        self.quota = quota;
        self.last_success = Some(change.at);
        self.last_error = None;
        self.skipped_links = 0;
        if change.count() == 0 && !change.metadata && !change.policy {
            return;
        }
        for names in [&mut change.added, &mut change.removed, &mut change.changed] {
            if names.len() > 500 {
                names.truncate(500);
                change.truncated = true;
            }
        }
        self.history.insert(0, change);
        self.history.truncate(20);
        let mut names = 0;
        for (i, entry) in self.history.iter().enumerate() {
            names += entry.count();
            if i > 0 && names > 1000 {
                self.history.truncate(i);
                break;
            }
        }
    }
}
