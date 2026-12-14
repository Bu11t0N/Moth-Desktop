//! Subscription lifecycle. Android Moth format/header behavior is the reference;
//! see THIRD_PARTY.md. URLs and device identifiers are credential-bearing data.
use crate::{Library, Profile, ProviderMetadata, SubscriptionChange, SubscriptionIdentity};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use url::Url;
use uuid::Uuid;

// 0.3.8 read Android's updatedAt (milliseconds) as seconds. Such a timestamp
// prevents scheduled refresh for centuries and shows an invalid calendar year.
pub(crate) fn update_seconds(value: u64) -> u64 {
    if value > 253_402_300_799 {
        value / 1000
    } else {
        value
    }
}
fn read_update<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u64>, D::Error> {
    Ok(Option::<u64>::deserialize(d)?.map(update_seconds))
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubscriptionDevice {
    pub os: String,
    pub os_version: String,
    pub model: String,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Quota {
    pub provider: ProviderMetadata,
    pub used_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub expires: Option<u64>,
}
impl Quota {
    pub fn reaches(&self, threshold: u8) -> bool {
        threshold != 0
            && self
                .used_bytes
                .zip(self.total_bytes)
                .is_some_and(|(used, total)| {
                    total != 0
                        && u128::from(used) * 100 >= u128::from(total) * u128::from(threshold)
                })
    }

    pub fn parse(header: &str) -> Self {
        let fields: BTreeMap<_, _> = header
            .split(';')
            .filter_map(|part| {
                let (k, v) = part.trim().split_once('=')?;
                Some((k.trim(), v.trim().parse::<u64>().ok()?))
            })
            .collect();
        Self {
            provider: Default::default(),
            used_bytes: if fields.contains_key("upload") || fields.contains_key("download") {
                Some(
                    fields
                        .get("upload")
                        .copied()
                        .unwrap_or(0)
                        .saturating_add(fields.get("download").copied().unwrap_or(0)),
                )
            } else {
                None
            },
            total_bytes: fields.get("total").copied(),
            expires: fields.get("expire").copied(),
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subscription {
    pub id: Uuid,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub profiles: Vec<Uuid>,
    #[serde(default)]
    pub send_hwid: bool,
    #[serde(default)]
    pub send_device_info: bool,
    #[serde(default = "default_agent")]
    pub user_agent: String,
    #[serde(default)]
    pub refresh_hours: u32,
    #[serde(default)]
    pub vpn_only: bool,
    #[serde(default)]
    pub allow_http: bool,
    #[serde(default)]
    pub generation: u64,
    #[serde(default)]
    pub last_attempt: Option<u64>,
    #[serde(default, deserialize_with = "read_update")]
    pub last_success: Option<u64>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub skipped_links: usize,
    #[serde(default)]
    pub quota: Quota,
    #[serde(default)]
    pub history: Vec<SubscriptionChange>,
}
pub fn default_agent() -> String {
    format!("Moth/{}", env!("CARGO_PKG_VERSION"))
}

fn effective_agent(value: &str) -> String {
    // The marker follows upgrades. Explicitly stored versioned agents stay literal.
    if value == "Moth" {
        default_agent()
    } else {
        value.to_owned()
    }
}

pub const SUBSCRIPTION_REFRESH_HOURS: [u32; 7] = [0, 1, 2, 3, 6, 12, 24];

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubscriptionRefreshSetting {
    pub id: Uuid,
    pub refresh_hours: u32,
    pub vpn_only: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionInput {
    pub id: Option<Uuid>,
    pub name: String,
    /// Empty when editing means keep the stored secret URL.
    pub url: String,
    pub send_hwid: bool,
    pub send_device_info: bool,
    pub user_agent: String,
    pub refresh_hours: u32,
    pub vpn_only: bool,
    #[serde(default)]
    pub allow_http: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionSummary {
    pub last_changed: Option<u64>,
    pub has_provider: bool,
    pub https: bool,
    pub id: Uuid,
    pub name: String,
    pub profiles: Vec<Uuid>,
    pub send_hwid: bool,
    pub send_device_info: bool,
    pub user_agent: String,
    pub refresh_hours: u32,
    pub vpn_only: bool,
    pub allow_http: bool,
    pub last_attempt: Option<u64>,
    pub last_success: Option<u64>,
    pub last_error: Option<String>,
    pub skipped_links: usize,
    pub quota: Quota,
}
impl Subscription {
    pub fn refresh_due(&self, now: u64) -> bool {
        self.refresh_hours != 0
            && self
                .last_success
                .is_none_or(|last| now.saturating_sub(last) >= u64::from(self.refresh_hours) * 3600)
            && self
                .last_attempt
                .is_none_or(|last| now.saturating_sub(last) >= 300)
    }

    pub fn summary(&self) -> SubscriptionSummary {
        SubscriptionSummary {
            last_changed: self.history.first().map(|entry| entry.at),
            has_provider: self.quota.provider != ProviderMetadata::default(),
            https: subscription_url(&self.url, false).is_ok(),
            id: self.id,
            name: self.name.clone(),
            profiles: self.profiles.clone(),
            send_hwid: self.send_hwid,
            send_device_info: self.send_device_info,
            user_agent: self.user_agent.clone(),
            refresh_hours: self.refresh_hours,
            vpn_only: self.vpn_only,
            allow_http: self.allow_http,
            last_attempt: self.last_attempt,
            last_success: self.last_success,
            last_error: self.last_error.clone(),
            skipped_links: self.skipped_links,
            quota: Quota {
                used_bytes: self.quota.used_bytes,
                total_bytes: self.quota.total_bytes,
                expires: self.quota.expires,
                ..Default::default()
            },
        }
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        subscription_url(&self.url, self.allow_http)?;
        if self.name.trim().is_empty()
            || self.name.chars().count() > 80
            || self.name.chars().any(char::is_control)
        {
            return Err("Укажите название подписки до 80 символов");
        }
        if !SUBSCRIPTION_REFRESH_HOURS.contains(&self.refresh_hours) {
            return Err("Недопустимый интервал обновления");
        }
        if !crate::providers::printable(&self.user_agent, 160)
            || (!self.user_agent.is_empty() && self.user_agent.trim().is_empty())
        {
            return Err("User-Agent должен содержать печатные ASCII-символы");
        }
        Ok(())
    }
    /// Device headers follow Android's same-origin rule on every redirect.
    /// Explicit source opt-in replaces Android's historical send-to-all default.
    pub fn headers(
        &self,
        destination: &Url,
        hwid: Uuid,
    ) -> Result<BTreeMap<String, String>, &'static str> {
        self.headers_for_device(
            destination,
            hwid,
            &SubscriptionDevice {
                os: if cfg!(windows) { "Windows" } else { "Linux" }.into(),
                os_version: "unknown".into(),
                model: format!("Desktop {}", std::env::consts::ARCH),
            },
        )
    }
    pub fn headers_for_device(
        &self,
        destination: &Url,
        hwid: Uuid,
        device: &SubscriptionDevice,
    ) -> Result<BTreeMap<String, String>, &'static str> {
        self.request_headers(
            destination,
            &SubscriptionIdentity {
                hwid_enabled: true,
                device_enabled: true,
                hwid: hwid.to_string(),
                device: device.clone(),
                user_agent: default_agent(),
            },
        )
    }
    pub fn request_headers(
        &self,
        destination: &Url,
        identity: &SubscriptionIdentity,
    ) -> Result<BTreeMap<String, String>, &'static str> {
        let original = subscription_url(&self.url, self.allow_http)?;
        let device = &identity.device;
        let agent = if self.user_agent.is_empty() {
            &identity.user_agent
        } else {
            &self.user_agent
        };
        let mut out = BTreeMap::from([
            ("User-Agent".into(), effective_agent(agent)),
            (
                "Accept".into(),
                "text/plain, application/yaml, application/json, application/octet-stream".into(),
            ),
        ]);
        if self.send_hwid
            && identity.hwid_enabled
            && original.origin() == destination.origin()
            && destination.scheme() == "https"
        {
            out.insert("x-hwid".into(), identity.hwid.clone());
            if self.send_device_info && identity.device_enabled {
                for (key, value, max) in [
                    ("x-device-os", &device.os, 64),
                    ("x-ver-os", &device.os_version, 64),
                    ("x-device-model", &device.model, 120),
                ] {
                    if value.len() > max || value.bytes().any(|b| !(32..127).contains(&b)) {
                        return Err("Некорректные сведения об устройстве");
                    }
                    out.insert(key.into(), value.clone());
                }
            }
        }
        Ok(out)
    }
}
pub fn subscription_url(text: &str, allow_http: bool) -> Result<Url, &'static str> {
    if text.len() > 16384 || text.chars().any(char::is_control) {
        return Err("Некорректный URL подписки");
    }
    let url = Url::parse(text.trim()).map_err(|_| "Некорректный URL подписки")?;
    if !(url.scheme() == "https" || (allow_http && url.scheme() == "http"))
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("Нужна HTTPS-ссылка без логина и фрагмента; HTTP требует явного разрешения");
    }
    Ok(url)
}
impl Library {
    pub fn set_subscription_refresh(
        &mut self,
        changes: &[SubscriptionRefreshSetting],
    ) -> Result<(), &'static str> {
        if changes.len() > self.subscriptions.len() {
            return Err("Список подписок изменился. Откройте настройки заново");
        }
        let mut seen = HashSet::new();
        let mut pending = Vec::new();
        for change in changes {
            if !seen.insert(change.id)
                || !SUBSCRIPTION_REFRESH_HOURS.contains(&change.refresh_hours)
            {
                return Err("Недопустимый интервал обновления");
            }
            let (index, current) = self
                .subscriptions
                .iter()
                .enumerate()
                .find(|(_, source)| source.id == change.id)
                .ok_or("Список подписок изменился. Откройте настройки заново")?;
            if current.refresh_hours != change.refresh_hours || current.vpn_only != change.vpn_only
            {
                let generation = current
                    .generation
                    .checked_add(1)
                    .ok_or("Счётчик обновлений исчерпан")?;
                pending.push((index, generation, change));
            }
        }
        for (index, generation, change) in pending {
            let current = &mut self.subscriptions[index];
            current.refresh_hours = change.refresh_hours;
            current.vpn_only = change.vpn_only;
            current.generation = generation;
        }
        Ok(())
    }

    pub fn put_subscription(&mut self, input: SubscriptionInput) -> Result<Uuid, &'static str> {
        let id = input.id.unwrap_or_else(Uuid::new_v4);
        let previous = self.subscriptions.iter().find(|s| s.id == id);
        if input.id.is_some() && previous.is_none() {
            return Err("Подписка не найдена");
        }
        let changed_url =
            !input.url.trim().is_empty() && previous.is_some_and(|s| s.url != input.url.trim());
        if changed_url && (input.send_hwid || input.send_device_info) {
            return Err("После замены ссылки разрешите передачу данных отдельно");
        }
        let metadata = previous.filter(|_| !changed_url);
        let source = Subscription {
            id,
            name: input.name.trim().into(),
            url: if input.url.trim().is_empty() {
                previous
                    .map(|s| s.url.clone())
                    .ok_or("Укажите URL подписки")?
            } else {
                input.url.trim().into()
            },
            profiles: previous.map(|s| s.profiles.clone()).unwrap_or_default(),
            send_hwid: input.send_hwid,
            send_device_info: input.send_device_info,
            user_agent: input.user_agent,
            refresh_hours: input.refresh_hours,
            vpn_only: input.vpn_only,
            allow_http: input.allow_http,
            generation: previous
                .map(|s| s.generation.saturating_add(1))
                .unwrap_or(0),
            last_attempt: metadata.and_then(|s| s.last_attempt),
            last_success: metadata.and_then(|s| s.last_success),
            last_error: None,
            skipped_links: metadata.map_or(0, |s| s.skipped_links),
            quota: metadata.map(|s| s.quota.clone()).unwrap_or_default(),
            history: metadata.map(|s| s.history.clone()).unwrap_or_default(),
        };
        source.validate()?;
        if self
            .subscriptions
            .iter()
            .any(|s| s.id != id && s.url == source.url)
        {
            return Err("Такая подписка уже добавлена");
        }
        if let Some(old) = self.subscriptions.iter_mut().find(|s| s.id == id) {
            *old = source;
        } else {
            if self.subscriptions.len() >= 100 {
                return Err("Не более 100 подписок");
            }
            self.subscriptions.push(source);
        }
        Ok(id)
    }
    pub fn remove_subscription(&mut self, id: Uuid) -> Result<(), &'static str> {
        let source = self
            .subscriptions
            .iter()
            .find(|s| s.id == id)
            .ok_or("Подписка не найдена")?;
        let ids: HashSet<_> = source.profiles.iter().copied().collect();
        self.profiles.retain(|p| !ids.contains(&p.id));
        self.favorites.retain(|p| !ids.contains(p));
        self.subscriptions.retain(|s| s.id != id);
        for profile in &mut self.clash_policies {
            if profile.subscription == Some(id) {
                profile.subscription = None;
                profile.refresh_seconds = None;
                profile.original = profile.resolved.clone();
            }
        }
        if self.selected.is_some_and(|p| ids.contains(&p)) {
            self.selected = self.profiles.first().map(|p| p.id);
        }
        Ok(())
    }
    pub fn apply_subscription(
        &mut self,
        id: Uuid,
        generation: u64,
        profiles: Vec<Profile>,
        quota: Quota,
        now: u64,
    ) -> Result<(), &'static str> {
        self.apply_server_list(
            id,
            generation,
            crate::ServerList {
                profiles,
                rejected: 0,
                first_error: None,
            },
            quota,
            now,
        )
    }
    pub fn apply_server_list(
        &mut self,
        id: Uuid,
        generation: u64,
        list: crate::ServerList,
        quota: Quota,
        now: u64,
    ) -> Result<(), &'static str> {
        let mut profiles = list.profiles;
        let source = self
            .subscriptions
            .iter()
            .find(|s| s.id == id && s.generation == generation)
            .ok_or("Подписка изменилась во время обновления")?;
        let old: HashSet<_> = source.profiles.iter().copied().collect();
        let mut seen = Vec::<Profile>::new();
        for mut p in profiles.drain(..) {
            if seen.iter().any(|v| v.same_server(&p)) {
                continue;
            }
            if let Some(existing) = self.profiles.iter().find(|v| {
                (old.contains(&v.id) || self.archived.contains(&v.id)) && v.same_server(&p)
            }) {
                p.id = existing.id;
            } else {
                let same_endpoint: Vec<_> = self
                    .profiles
                    .iter()
                    .filter(|v| old.contains(&v.id))
                    .filter(|v| {
                        let mut candidate = (*v).clone();
                        candidate.credential = p.credential.clone();
                        candidate.same_server(&p)
                    })
                    .collect();
                if same_endpoint.len() == 1 && !seen.iter().any(|v| v.id == same_endpoint[0].id) {
                    p.id = same_endpoint[0].id;
                }
            }
            seen.push(p);
        }
        if seen.is_empty() {
            return Err("В ответе нет поддерживаемых серверов");
        }
        let new_ids: Vec<_> = seen.iter().map(|p| p.id).collect();
        // A truncated or partly incompatible refresh must not erase known servers.
        if list.rejected != 0 && old.iter().any(|id| !new_ids.contains(id)) {
            return Err("Не все ссылки поддерживаются. Обновление удалило бы серверы, поэтому сохранён предыдущий список");
        }
        let change = SubscriptionChange::between(source, &self.profiles, &seen, now);
        let preserved: Vec<_> = self
            .profiles
            .iter()
            .filter(|p| {
                old.contains(&p.id)
                    && !new_ids.contains(&p.id)
                    && (self.selected == Some(p.id) || self.favorites.contains(&p.id))
            })
            .cloned()
            .collect();
        self.profiles
            .retain(|p| !old.contains(&p.id) && !new_ids.contains(&p.id));
        self.profiles.extend(seen);
        self.archived.retain(|id| !new_ids.contains(id));
        for p in preserved {
            if !self.archived.contains(&p.id) {
                self.archived.push(p.id);
            }
            self.profiles.push(p);
        }
        let source = self.subscriptions.iter_mut().find(|s| s.id == id).unwrap();
        source.profiles = new_ids;
        source.finish_update(quota, change);
        source.skipped_links = list.rejected;
        self.favorites
            .retain(|id| self.profiles.iter().any(|p| p.id == *id));
        if self
            .selected
            .is_none_or(|id| !self.profiles.iter().any(|p| p.id == id))
        {
            self.selected = self.profiles.first().map(|p| p.id);
        }
        self.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn input() -> SubscriptionInput {
        SubscriptionInput {
            id: None,
            name: "Provider".into(),
            url: "https://example.com/secret".into(),
            send_hwid: false,
            send_device_info: false,
            user_agent: default_agent(),
            refresh_hours: 6,
            vpn_only: false,
            allow_http: false,
        }
    }
    #[test]
    fn short_intervals_and_vpn_only_can_be_changed_together() {
        let mut library = Library::default();
        let first = library.put_subscription(input()).unwrap();
        let second = library
            .put_subscription(SubscriptionInput {
                url: "https://example.com/other".into(),
                send_hwid: true,
                send_device_info: true,
                ..input()
            })
            .unwrap();
        let plan = [
            SubscriptionRefreshSetting {
                id: first,
                refresh_hours: 1,
                vpn_only: true,
            },
            SubscriptionRefreshSetting {
                id: second,
                refresh_hours: 3,
                vpn_only: false,
            },
        ];
        let mut invalid = plan.clone();
        invalid[1].refresh_hours = 4;
        assert!(library.set_subscription_refresh(&invalid).is_err());
        assert_eq!(library.subscriptions[0].refresh_hours, 6);
        assert!(!library.subscriptions[0].vpn_only);
        invalid[1] = invalid[0].clone();
        assert!(library.set_subscription_refresh(&invalid).is_err());
        invalid[1].id = Uuid::new_v4();
        assert!(library.set_subscription_refresh(&invalid).is_err());
        assert_eq!(library.subscriptions[0].generation, 0);

        assert!(library.set_subscription_refresh(&plan).is_ok());
        assert_eq!(library.subscriptions[0].refresh_hours, 1);
        assert!(library.subscriptions[0].vpn_only && !library.subscriptions[0].send_hwid);
        assert!(library.subscriptions[1].send_hwid && library.subscriptions[1].send_device_info);
        assert_eq!(library.subscriptions[0].generation, 1);
        assert_eq!(library.subscriptions[1].refresh_hours, 3);
        assert!(library.validate().is_ok());
        assert!(library.set_subscription_refresh(&plan).is_ok());
        assert_eq!(library.subscriptions[0].generation, 1);
    }

    #[test]
    fn moth_user_agent_uses_running_version_and_custom_agent_is_unchanged() {
        assert_eq!(effective_agent("Moth"), default_agent());
        assert_eq!(effective_agent("Moth/1.0.4-beta.2"), "Moth/1.0.4-beta.2");
        assert_eq!(effective_agent("Moth/123 custom"), "Moth/123 custom");
        assert_eq!(effective_agent("v2rayNG/2.3.11"), "v2rayNG/2.3.11");
        assert!(Library::default()
            .put_subscription(SubscriptionInput {
                user_agent: "   ".into(),
                ..input()
            })
            .is_err());
    }

    #[test]
    fn refresh_schedule_waits_after_success_but_retries_after_first_failure() {
        let mut library = Library::default();
        library
            .put_subscription(SubscriptionInput {
                refresh_hours: 2,
                ..input()
            })
            .unwrap();
        let source = &mut library.subscriptions[0];
        assert!(source.refresh_due(100));
        source.last_attempt = Some(100);
        assert!(!source.refresh_due(399));
        assert!(source.refresh_due(400));
        source.last_success = Some(400);
        assert!(!source.refresh_due(7599));
        assert!(source.refresh_due(7600));
        source.last_attempt = Some(7600);
        assert!(!source.refresh_due(7899));
        assert!(source.refresh_due(7900));
        source.refresh_hours = 0;
        assert!(!source.refresh_due(u64::MAX));
    }

    #[test]
    fn quota_threshold_has_no_integer_overflow_or_unknown_limit_alert() {
        for (used_bytes, total_bytes, threshold, expected) in [
            (9, 10, 90, true),
            (89, 100, 90, false),
            (100, 100, 0, false),
            (100, 0, 90, false),
            (u64::MAX - 1, u64::MAX, 95, true),
        ] {
            assert_eq!(
                Quota {
                    used_bytes: Some(used_bytes),
                    total_bytes: Some(total_bytes),
                    ..Default::default()
                }
                .reaches(threshold),
                expected
            );
        }
        assert!(!Quota::default().reaches(90));
    }
    #[test]
    fn partial_refresh_never_discards_existing_servers() {
        let mut lib = Library::default();
        let id = lib.put_subscription(input()).unwrap();
        let first = "trojan://synthetic@first.invalid:443";
        let second = "trojan://synthetic@second.invalid:443";
        let mixed = format!("{first}\nunsupported://SECRET");
        let run = |lib: &mut Library, text: &str| {
            lib.apply_server_list(
                id,
                0,
                crate::import_server_list(text).unwrap(),
                Quota::default(),
                10,
            )
        };
        run(&mut lib, &mixed).unwrap();
        assert_eq!(lib.subscriptions[0].summary().skipped_links, 1);
        let selected = lib.selected;
        run(&mut lib, &format!("{first}\n{second}")).unwrap();
        assert_eq!(lib.subscriptions[0].summary().skipped_links, 0);
        let original = serde_json::to_string(&lib).unwrap();
        assert!(run(&mut lib, &mixed).is_err());
        assert_eq!(lib.selected, selected);
        assert!(serde_json::to_string(&lib).unwrap() == original);
    }
    #[test]
    fn private_defaults_and_origin_bound_device_headers() {
        let mut lib = Library::default();
        let id = lib.put_subscription(input()).unwrap();
        let hwid = lib.device_id;
        let source = &mut lib.subscriptions[0];
        let same = Url::parse("https://example.com/next").unwrap();
        assert!(!source.headers(&same, hwid).unwrap().contains_key("x-hwid"));
        source.send_hwid = true;
        source.send_device_info = true;
        assert_eq!(
            source.headers(&same, hwid).unwrap()["x-hwid"],
            hwid.to_string()
        );
        for destination in [
            "https://other.example/",
            "https://example.com:8443/",
            "http://example.com/",
        ] {
            assert!(!source
                .headers(&Url::parse(destination).unwrap(), hwid)
                .unwrap()
                .contains_key("x-hwid"));
        }
        let summary = serde_json::to_string(
            &lib.subscriptions
                .iter()
                .find(|s| s.id == id)
                .unwrap()
                .summary(),
        )
        .unwrap();
        assert!(!summary.contains("secret"));
        assert!(!summary.contains(&hwid.to_string()));
    }
    #[test]
    fn refresh_retains_identity_selection_and_favorite_and_rejects_stale() {
        let mut lib = Library::default();
        let id = lib.put_subscription(input()).unwrap();
        let parse = || crate::import_links("trojan://synthetic@example.com:443#one").unwrap();
        lib.apply_subscription(id, 0, parse(), Quota::default(), 1)
            .unwrap();
        let p = lib.selected.unwrap();
        lib.favorites.push(p);
        lib.apply_subscription(id, 0, parse(), Quota::default(), 2)
            .unwrap();
        assert_eq!(lib.selected, Some(p));
        assert_eq!(lib.favorites, vec![p]);
        let mut edit = input();
        edit.id = Some(id);
        edit.url = "".into();
        lib.put_subscription(edit).unwrap();
        assert!(lib
            .apply_subscription(id, 0, parse(), Quota::default(), 3)
            .is_err());
        lib.remove_subscription(id).unwrap();
        assert!(lib
            .apply_subscription(id, 1, parse(), Quota::default(), 4)
            .is_err());
    }
    #[test]
    fn old_library_migrates_without_loss() {
        let lib: Library = serde_json::from_str(r#"{"profiles":[],"selected":null}"#).unwrap();
        assert!(lib.subscriptions.is_empty());
        assert!(!lib.device_id.is_nil());
        let saved = serde_json::to_string(&lib).unwrap();
        let next: Library = serde_json::from_str(&saved).unwrap();
        assert_eq!(lib.device_id, next.device_id);
    }
    #[test]
    fn rotated_credentials_keep_identity_and_removed_selected_is_archived() {
        let mut library = Library::default();
        let id = library.put_subscription(input()).unwrap();
        let original = crate::import_links("trojan://synthetic-old@example.com:443#A").unwrap();
        library
            .apply_subscription(id, 0, original, Quota::default(), 1)
            .unwrap();
        let selected = library.selected.unwrap();
        library.favorites.push(selected);
        let rotated = crate::import_links("trojan://synthetic-new@example.com:443#A").unwrap();
        library
            .apply_subscription(id, 0, rotated, Quota::default(), 2)
            .unwrap();
        assert!(library.selected == Some(selected));
        assert!(library.favorites.contains(&selected));
        assert!(library
            .profiles
            .iter()
            .any(|p| p.id == selected && p.credential == "synthetic-new"));
        let replacement =
            crate::import_links("trojan://synthetic-other@other.example.com:443#B").unwrap();
        library
            .apply_subscription(id, 0, replacement, Quota::default(), 3)
            .unwrap();
        assert!(library.selected == Some(selected));
        assert!(library.archived.contains(&selected));
        assert!(library.validate().is_ok());
    }
}
