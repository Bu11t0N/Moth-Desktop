use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const DAY: u64 = 86400;
const DAYS: u64 = 90;
const APP_LIMIT: usize = 32;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ByteCounts {
    pub upload: u64,
    pub download: u64,
}
impl ByteCounts {
    pub fn plus(self, b: Self) -> Self {
        Self {
            upload: self.upload.saturating_add(b.upload),
            download: self.download.saturating_add(b.download),
        }
    }
    pub fn delta(self, b: Self) -> Self {
        Self {
            upload: self.upload.saturating_sub(b.upload),
            download: self.download.saturating_sub(b.download),
        }
    }
    fn cap(self, b: Self) -> Self {
        Self {
            upload: self.upload.min(b.upload),
            download: self.download.min(b.download),
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct TrafficHistory {
    pub enabled: bool,
    pub entries: Vec<TrafficRecord>,
    pub baseline_next: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub track_apps: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub daily: Vec<DailyUsage>,
}
fn is_false(value: &bool) -> bool {
    !value
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrafficRecord {
    pub session: String,
    pub first_seen: u64,
    pub last_seen: u64,
    pub uploaded_bytes: u64,
    pub downloaded_bytes: u64,
    pub origin_uploaded: u64,
    pub origin_downloaded: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_bytes: Option<ByteCounts>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DailyUsage {
    pub day: u64,
    pub bytes: ByteCounts,
    pub apps: BTreeMap<String, ByteCounts>,
}

pub fn safe_process_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 96
        && name.trim() == name
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '?' | '&' | '='))
}

impl TrafficHistory {
    pub fn set_enabled(&mut self, enabled: bool) {
        if enabled && !self.enabled {
            self.baseline_next = true;
        }
        self.enabled = enabled;
    }
    pub fn clear(&mut self) {
        self.entries.clear();
        self.daily.clear();
        self.baseline_next = true;
    }
    pub fn observe(
        &mut self,
        session: &str,
        uploaded: u64,
        downloaded: u64,
        now: u64,
    ) -> Result<(), &'static str> {
        self.observe_apps(
            session,
            ByteCounts {
                upload: uploaded,
                download: downloaded,
            },
            now,
            &BTreeMap::new(),
        )
    }
    pub fn observe_apps(
        &mut self,
        session: &str,
        bytes: ByteCounts,
        now: u64,
        apps: &BTreeMap<String, ByteCounts>,
    ) -> Result<(), &'static str> {
        if !self.enabled {
            return Ok(());
        }
        if session.len() != 32 || !session.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Некорректный идентификатор измерения");
        }
        let baseline = self.baseline_next;
        let delta;
        if let Some(entry) = self.entries.iter_mut().find(|e| e.session == session) {
            let previous = entry.last_bytes.unwrap_or(ByteCounts {
                upload: entry.origin_uploaded.saturating_add(entry.uploaded_bytes),
                download: entry
                    .origin_downloaded
                    .saturating_add(entry.downloaded_bytes),
            });
            delta = if baseline {
                ByteCounts::default()
            } else {
                bytes.delta(previous)
            };
            entry.last_bytes = Some(bytes);
            entry.uploaded_bytes = entry.uploaded_bytes.saturating_add(delta.upload);
            entry.downloaded_bytes = entry.downloaded_bytes.saturating_add(delta.download);
            entry.last_seen = now.max(entry.last_seen);
        } else {
            delta = if baseline {
                ByteCounts::default()
            } else {
                bytes
            };
            let origin = bytes.delta(delta);
            self.entries.push(TrafficRecord {
                session: session.into(),
                first_seen: now,
                last_seen: now,
                uploaded_bytes: delta.upload,
                downloaded_bytes: delta.download,
                origin_uploaded: origin.upload,
                origin_downloaded: origin.download,
                last_bytes: Some(bytes),
            });
        }
        self.baseline_next = false;
        self.entries
            .retain(|e| now.saturating_sub(e.last_seen) < DAYS * DAY);
        if self.entries.len() > 128 {
            self.entries.drain(..self.entries.len() - 128);
        }
        let day = now / DAY;
        self.daily.retain(|d| d.day <= day && day - d.day < DAYS);
        if delta != ByteCounts::default() {
            if !self.daily.iter().any(|d| d.day == day) {
                self.daily.push(DailyUsage {
                    day,
                    ..Default::default()
                });
            }
            if let Some(row) = self.daily.iter_mut().find(|d| d.day == day) {
                row.bytes = row.bytes.plus(delta);
                if self.track_apps && !baseline {
                    let mut remaining = delta;
                    for (name, counts) in apps {
                        if !safe_process_name(name)
                            || (row.apps.len() >= APP_LIMIT && !row.apps.contains_key(name))
                        {
                            continue;
                        }
                        let attributed = counts.cap(remaining);
                        if attributed == ByteCounts::default() {
                            continue;
                        }
                        remaining = remaining.delta(attributed);
                        let counter = row.apps.entry(name.clone()).or_default();
                        *counter = counter.plus(attributed);
                    }
                }
            }
        }
        self.validate()
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        let mut ids = HashSet::new();
        let mut days = HashSet::new();
        if self.entries.len() > 128
            || self.daily.len() > DAYS as usize
            || self.entries.iter().any(|e| {
                e.session.len() != 32
                    || !e.session.bytes().all(|b| b.is_ascii_hexdigit())
                    || !ids.insert(&e.session)
                    || e.first_seen > e.last_seen
            })
            || self.daily.iter().any(|d| {
                let total = d
                    .apps
                    .values()
                    .copied()
                    .fold(ByteCounts::default(), ByteCounts::plus);
                !days.insert(d.day)
                    || d.apps.len() > APP_LIMIT
                    || d.apps.keys().any(|n| !safe_process_name(n))
                    || total.upload > d.bytes.upload
                    || total.download > d.bytes.download
            })
        {
            return Err("Некорректная история расхода");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: &str = "00000000000000000000000000000001";

    #[test]
    fn only_enabled_observations_and_clear_resets_totals() {
        let mut h = TrafficHistory::default();
        h.observe(ID, 100, 200, 1).unwrap();
        assert!(h.entries.is_empty());
        h.set_enabled(true);
        h.observe(ID, 100, 200, 2).unwrap();
        h.observe(ID, 130, 250, 3).unwrap();
        assert_eq!(h.entries[0].uploaded_bytes, 30);
        h.set_enabled(false);
        h.observe(ID, 200, 400, 6).unwrap();
        h.set_enabled(true);
        h.observe(ID, 205, 405, 7).unwrap();
        h.observe(ID, 206, 406, 8).unwrap();
        assert_eq!(h.entries[0].uploaded_bytes, 31);
        h.clear();
        h.observe(ID, 250, 500, 9).unwrap();
        h.observe(ID, 260, 510, 10).unwrap();
        assert_eq!(h.entries[0].uploaded_bytes, 10);
        assert_eq!(
            h.daily[0].bytes,
            ByteCounts {
                upload: 10,
                download: 10
            }
        );
    }

    #[test]
    fn application_attribution_is_opt_in_never_above_device_bytes_and_no_paths() {
        let mut h = TrafficHistory::default();
        h.set_enabled(true);
        h.observe(ID, 100, 200, 1).unwrap();
        let apps = BTreeMap::from([
            (
                "Browser.exe".into(),
                ByteCounts {
                    upload: 800,
                    download: 32,
                },
            ),
            (
                "Private/User/App".into(),
                ByteCounts {
                    upload: 400,
                    download: 400,
                },
            ),
        ]);
        h.observe_apps(
            ID,
            ByteCounts {
                upload: 110,
                download: 210,
            },
            2,
            &apps,
        )
        .unwrap();
        assert!(h.daily[0].apps.is_empty());
        h.track_apps = true;
        h.observe_apps(
            ID,
            ByteCounts {
                upload: 120,
                download: 216,
            },
            DAY,
            &apps,
        )
        .unwrap();
        assert_eq!(h.daily[1].apps.len(), 1);
        assert_eq!(
            h.daily[1].apps["Browser.exe"],
            ByteCounts {
                upload: 10,
                download: 6
            }
        );
        assert!(!serde_json::to_string(&h).unwrap().contains("Private"));
        h.observe(ID, 120, 216, DAYS * DAY + 1).unwrap();
        assert_eq!(h.daily.len(), 1);
        assert_eq!(h.daily[0].day, 1);
    }
}
