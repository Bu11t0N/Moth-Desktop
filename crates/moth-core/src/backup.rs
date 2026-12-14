//! Versioned portable backups using standard AES-GCM/PBKDF2 components.
//! Android moth-backup v1 is read without copying its HWID or package IDs.
//! Format reference: Bu11t0N/Moth Backup.kt, SubscriptionBook.kt, ClientSettings.kt
//! and CustomRouting.kt, GPL-3.0-or-later, commit 554ff62 (Android 1.0.4).
use crate::{Library, Quota, SubscriptionInput};
use aes_gcm::{
    aead::{rand_core::RngCore, Aead, AeadCore, OsRng, Payload},
    Aes256Gcm, KeyInit,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::{BTreeMap, HashSet};
use uuid::Uuid;
use zeroize::Zeroizing;
const FORMAT: &str = "moth-desktop-backup";
const ANDROID_FORMAT: &str = "moth-backup";
const MAX: usize = 8 * 1024 * 1024;
const ITERATIONS: u32 = 600_000;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummary {
    pub format: &'static str,
    pub app_version: Option<String>,
    pub encrypted: bool,
    pub servers: usize,
    pub local_servers: usize,
    pub subscriptions: usize,
    pub vpn_only_subscriptions: usize,
    pub favorites: usize,
    pub rules: usize,
    pub warnings: Vec<String>,
}
pub struct DecodedBackup {
    pub library: Library,
    pub warnings: Vec<String>,
    format: &'static str,
    app_version: Option<String>,
    encrypted: bool,
    alerts: Option<AlertSettings>,
}

#[derive(Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AlertSettings {
    traffic_warning: u8,
    expiry_warning: bool,
}
impl AlertSettings {
    fn from_optional(value: &Value) -> Result<Option<Self>, &'static str> {
        if value.get("trafficWarning").is_none() && value.get("expiryWarning").is_none() {
            return Ok(None);
        }
        let invalid = "Некорректные предупреждения подписок в резервной копии";
        let traffic_warning = match value.get("trafficWarning") {
            Some(p) => p
                .as_u64()
                .filter(|n| matches!(*n, 0 | 75..=95))
                .ok_or(invalid)? as u8,
            None => 90,
        };
        let expiry_warning = match value.get("expiryWarning") {
            Some(p) => p.as_bool().ok_or(invalid)?,
            None => true,
        };
        Ok(Some(Self {
            traffic_warning,
            expiry_warning,
        }))
    }
}
impl DecodedBackup {
    pub fn summary(&self) -> BackupSummary {
        let from_subscriptions: usize = self
            .library
            .subscriptions
            .iter()
            .map(|s| s.profiles.len())
            .sum();
        BackupSummary {
            format: self.format,
            app_version: self.app_version.clone(),
            encrypted: self.encrypted,
            servers: self.library.profiles.len(),
            local_servers: self
                .library
                .profiles
                .len()
                .saturating_sub(from_subscriptions + self.library.archived.len()),
            subscriptions: self.library.subscriptions.len(),
            vpn_only_subscriptions: self
                .library
                .subscriptions
                .iter()
                .filter(|s| s.vpn_only)
                .count(),
            favorites: self.library.favorites.len(),
            rules: self.library.settings.rules.len(),
            warnings: self.warnings.clone(),
        }
    }

    pub fn restore_into(self, current: &Library, replace: bool) -> Result<Library, &'static str> {
        let mut next = merge_backup(current, self.library, replace)?;
        if replace && self.format == "android" {
            // Android's application language is stored outside its backup.
            next.settings
                .language
                .clone_from(&current.settings.language);
        }
        if let Some(alerts) = self.alerts.filter(|_| replace) {
            next.provider_preferences.traffic_warning = alerts.traffic_warning;
            next.provider_preferences.expiry_warning = alerts.expiry_warning;
        }
        Ok(next)
    }
}
fn key(password: &str, salt: &[u8], iterations: u32) -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, iterations, &mut *key);
    key
}
pub fn export_backup(library: &Library, password: &str) -> Result<String, &'static str> {
    library.validate()?;
    if password.chars().count() < 8 || password.len() > 1024 {
        return Err("Для резервной копии нужен пароль от 8 символов");
    }
    let mut data =
        serde_json::to_value(library).map_err(|_| "Не удалось создать резервную копию")?;
    data.as_object_mut().unwrap().remove("deviceId");
    data.as_object_mut().unwrap().remove("providerPreferences");
    if let Some(sources) = data["subscriptions"].as_array_mut() {
        for source in sources {
            if let Some(object) = source.as_object_mut() {
                object.remove("history");
                object.remove("lastError");
            }
            if let Some(quota) = source["quota"].as_object_mut() {
                quota.remove("provider");
            }
        }
    }
    data.as_object_mut().unwrap().remove("trafficHistory");
    data.as_object_mut().unwrap().remove("autostartOwnership");
    for name in [
        "proxyPreferences",
        "systemProxyOwnership",
        "proxySessionRequested",
    ] {
        data.as_object_mut().unwrap().remove(name);
    }
    let subscription_alerts = AlertSettings {
        traffic_warning: library.provider_preferences.traffic_warning,
        expiry_warning: library.provider_preferences.expiry_warning,
    };
    let plain = Zeroizing::new(
        serde_json::to_vec(&json!({"library":data,"appVersion":env!("CARGO_PKG_VERSION"),"subscriptionAlerts":subscription_alerts}))
            .map_err(|_| "Не удалось создать резервную копию")?,
    );
    if plain.len() > MAX / 2 {
        return Err("Резервная копия слишком большая");
    }
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);
    let derived = key(password, &salt, ITERATIONS);
    let cipher = Aes256Gcm::new_from_slice(derived.as_ref())
        .map_err(|_| "Не удалось создать резервную копию")?;
    let aad = format!("{FORMAT}/1");
    let ciphertext = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: plain.as_ref(),
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| "Не удалось зашифровать резервную копию")?;
    serde_json::to_string(&json!({"format":FORMAT,"version":1,"encrypted":true,"kdf":"PBKDF2WithHmacSHA256","iterations":ITERATIONS,"salt":STANDARD.encode(salt),"iv":STANDARD.encode(nonce),"data":STANDARD.encode(ciphertext)})).map_err(|_|"Не удалось создать резервную копию")
}
pub fn read_backup(text: &str, password: &str) -> Result<DecodedBackup, &'static str> {
    if text.len() > MAX || password.len() > 1024 {
        return Err("Резервная копия слишком большая");
    }
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| "Некорректная резервная копия")?;
    let format = root["format"]
        .as_str()
        .ok_or("Это не резервная копия Moth")?;
    if ![FORMAT, ANDROID_FORMAT].contains(&format) || root["version"].as_u64() != Some(1) {
        return Err("Неизвестная версия резервной копии");
    }
    let encrypted = match root.get("encrypted") {
        Some(Value::Bool(value)) => *value,
        None if format == ANDROID_FORMAT => false,
        _ => return Err("Некорректная резервная копия"),
    };
    let payload = if encrypted {
        if password.is_empty() {
            return Err("Для этой резервной копии нужен пароль");
        }
        if root["kdf"] != "PBKDF2WithHmacSHA256" {
            return Err("Неизвестный формат шифрования");
        }
        let iterations = root["iterations"]
            .as_u64()
            .filter(|n| (10_000..=5_000_000).contains(n))
            .ok_or("Некорректные параметры KDF")? as u32;
        let decode = |field: &str| {
            STANDARD
                .decode(root[field].as_str().ok_or("Некорректная резервная копия")?)
                .map_err(|_| "Некорректная резервная копия")
        };
        let salt = decode("salt")?;
        let nonce = decode("iv")?;
        let ciphertext = decode("data")?;
        if !(8..=64).contains(&salt.len()) || nonce.len() != 12 {
            return Err("Некорректные параметры шифрования");
        }
        let derived = key(password, &salt, iterations);
        let cipher = Aes256Gcm::new_from_slice(derived.as_ref())
            .map_err(|_| "Некорректная резервная копия")?;
        let aad = format!("{format}/1");
        let plain = Zeroizing::new(
            cipher
                .decrypt(
                    aes_gcm::Nonce::from_slice(&nonce),
                    Payload {
                        msg: &ciphertext,
                        aad: aad.as_bytes(),
                    },
                )
                .map_err(|_| "Неверный пароль или повреждённая резервная копия")?,
        );
        serde_json::from_slice::<Value>(&plain).map_err(|_| "Некорректная резервная копия")?
    } else {
        if format != ANDROID_FORMAT {
            return Err("Незашифрованный desktop backup не поддерживается");
        }
        root["payload"].clone()
    };
    let (mut library, mut warnings, alerts) = if format == FORMAT {
        (
            serde_json::from_value(payload["library"].clone())
                .map_err(|_| "Некорректная библиотека в резервной копии")?,
            Vec::new(),
            AlertSettings::from_optional(&payload["subscriptionAlerts"])?,
        )
    } else {
        (
            android(&payload)?,
            vec!["Android package IDs и Android-специфичные настройки не переносятся; проверьте сетевые настройки перед подключением".into()],
            AlertSettings::from_optional(&payload["settings"])?,
        )
    };
    if format == ANDROID_FORMAT
        && apply_android_connection(&mut library.settings, &payload["settings"])
    {
        warnings.push("Часть параметров соединения Android несовместима с Desktop; использованы стандартные значения или ограничения Desktop".into());
    }
    let mut decoded = DecodedBackup {
        library,
        format: if format == FORMAT {
            "desktop"
        } else {
            "android"
        },
        app_version: payload["appVersion"]
            .as_str()
            .filter(|v| {
                v.len() <= 40
                    && v.as_bytes().first().is_some_and(u8::is_ascii_digit)
                    && v.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
            })
            .map(str::to_owned),
        encrypted,
        warnings: Vec::new(),
        alerts,
    };
    decoded.library.device_id = Uuid::new_v4();
    decoded.library.provider_preferences = Default::default();
    decoded.library.traffic_history = Default::default();
    decoded.library.autostart_ownership = None;
    decoded.library.proxy_preferences = Default::default();
    decoded.library.system_proxy_ownership = None;
    decoded.library.proxy_session_requested = false;
    decoded.library.settings.auto_connect = false;
    for source in &mut decoded.library.subscriptions {
        source.history.clear();
        source.quota.provider = Default::default();
        source.send_hwid = false;
        source.send_device_info = false;
        source.refresh_hours = 0;
        source.generation = source.generation.saturating_add(1);
        source.last_attempt = None;
        source.last_error = None;
    }
    for policy in &mut decoded.library.clash_policies {
        policy.refresh_seconds = None;
    }
    warnings.push("HWID не переносится; передача данных устройства, расписание и автоподключение выключены до явного выбора".into());
    if format == ANDROID_FORMAT && payload["settings"].get("serverFilterWifi").is_some() {
        warnings.push(
            "Фильтр Wi-Fi используется как общий фильтр Desktop; мобильный фильтр не переносится"
                .into(),
        );
    }
    decoded.warnings = warnings;
    decoded.library.validate()?;
    for profile in &decoded.library.profiles {
        let link = crate::share_link(profile)?;
        let parsed =
            crate::import_links(&link).map_err(|_| "Неподдерживаемый профиль в резервной копии")?;
        if parsed.len() != 1 || !parsed[0].same_server(profile) {
            return Err("Параметры резервной копии нельзя перенести без потери");
        }
    }
    Ok(decoded)
}

fn android(payload: &Value) -> Result<Library, &'static str> {
    let mut library = Library::default();
    let settings = &payload["settings"];
    if !settings.is_object() {
        return Err("Некорректные настройки в Android backup");
    }
    library.server_filter = android_server_filter(settings)?;
    let valid_source_id = |id: &str| {
        (1..=64).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    };
    let vpn_only = match settings.get("subVpnOnlySubs") {
        Some(value) => {
            let values = value
                .as_array()
                .filter(|v| v.len() <= 500)
                .ok_or("Некорректный список подписок только через VPN")?;
            values
                .iter()
                .map(|value| {
                    value
                        .as_str()
                        .filter(|s| valid_source_id(s))
                        .ok_or("Некорректный список подписок только через VPN")
                })
                .collect::<Result<HashSet<_>, _>>()?
        }
        None => HashSet::new(),
    };
    let mut mapping = BTreeMap::new();
    let book = &payload["subscriptions"];
    let legacy = book.get("sources").is_none();
    let sources: &[Value] = match book.get("sources") {
        Some(value) => value
            .as_array()
            .filter(|v| v.len() <= 101)
            .ok_or("Некорректный список подписок Android")?,
        None if book.get("profiles").is_some() => std::slice::from_ref(book),
        None if payload.get("subscriptions").is_none()
            || book.as_object().is_some_and(|b| b.is_empty()) =>
        {
            &[]
        }
        None => return Err("Некорректный список подписок Android"),
    };
    let mut source_ids = HashSet::new();
    for source in sources {
        let url = match source.get("url") {
            Some(url) => url.as_str().ok_or("Некорректная подписка Android")?.trim(),
            // Older flattened exports used a missing URL for local profiles.
            None if legacy && vpn_only.is_empty() => "moth:local",
            None => return Err("Некорректная подписка Android"),
        };
        let source_id = match source.get("id") {
            Some(value) => value
                .as_str()
                .filter(|id| valid_source_id(id))
                .ok_or("Некорректный идентификатор подписки Android")?,
            None if legacy && url == "moth:local" => "local",
            None if legacy => "main",
            None if book["version"] == 2 || !vpn_only.is_empty() => {
                return Err("Нет идентификатора подписки Android");
            }
            None => "",
        };
        if !source_id.is_empty() && !source_ids.insert(source_id) {
            return Err("В Android backup повторяется подписка");
        }
        let mut profiles = Vec::new();
        for entry in source["profiles"]
            .as_array()
            .filter(|rows| rows.len() <= 2000)
            .ok_or("Некорректный список Android-профилей")?
        {
            let name = entry["name"].as_str().unwrap_or("Server");
            // Android keeps the old share link after an edit; only outbound reflects the live server.
            let edited = match entry.get("edited") {
                None => false,
                Some(value) => value
                    .as_bool()
                    .ok_or("Некорректный признак изменения профиля Android")?,
            };
            let mut parsed =
                if let Some(link) = entry["link"].as_str().filter(|s| !edited && !s.is_empty()) {
                    crate::import_links(link).map_err(|_| {
                        "Android backup содержит неподдерживаемый профиль; импорт отменён целиком"
                    })?
                } else {
                    let text = entry["outbound"]
                        .as_str()
                        .ok_or("В Android-профиле нет конфигурации")?;
                    let mut outbound: Value =
                        serde_json::from_str(text).map_err(|_| "Некорректный Android-профиль")?;
                    if !outbound.is_object()
                        || (outbound.get("type").is_none() && outbound.get("protocol").is_none())
                    {
                        return Err("В профиле Android ожидается один исходящий сервер");
                    }
                    outbound["tag"] = json!(name);
                    crate::formats::parse(
                        &serde_json::to_string(&outbound)
                            .map_err(|_| "Некорректный Android-профиль")?,
                    )
                    .map_err(|_| {
                        "Android backup содержит неподдерживаемый профиль; импорт отменён целиком"
                    })?
                };
            if parsed.len() != 1 {
                return Err("Неоднозначный Android-профиль");
            }
            let mut profile = parsed.remove(0);
            profile.name = name.into();
            let original_id = entry["id"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .ok_or("Некорректный идентификатор Android-профиля")?;
            // Android's flattened book uses the first profile for each ID.
            mapping
                .entry(original_id)
                .or_insert_with(|| (profile.clone(), url));
            profiles.push(profile);
        }
        if url == "moth:local" {
            library.add(profiles);
            continue;
        }
        let name = source["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .or_else(|| source["providerName"].as_str().filter(|s| !s.is_empty()))
            .unwrap_or("Imported subscription")
            .chars()
            .take(80)
            .collect();
        let id = library.put_subscription(SubscriptionInput {
            id: None,
            name,
            url: url.into(),
            send_hwid: false,
            send_device_info: false,
            user_agent: String::new(),
            refresh_hours: 0,
            vpn_only: vpn_only.contains(source_id),
            allow_http: false,
        })?;
        let quota = Quota {
            used_bytes: source["usedBytes"].as_u64(),
            total_bytes: source["totalBytes"].as_u64(),
            expires: source["expires"].as_u64().filter(|n| *n > 0),
            ..Default::default()
        };
        let last_success = source["updatedAt"]
            .as_u64()
            .map(|n| n / 1000)
            .filter(|n| *n > 0);
        if !profiles.is_empty() {
            library.apply_subscription(
                id,
                0,
                profiles,
                quota.clone(),
                last_success.unwrap_or(0),
            )?;
        }
        let saved = library
            .subscriptions
            .last_mut()
            .expect("subscription just inserted");
        saved.last_success = last_success;
        saved.quota = quota;
    }
    // Import/deduplication can replace generated UUIDs. Resolve Android IDs only
    // after the final desktop membership is known.
    let mapping: BTreeMap<_, _> = mapping
        .into_iter()
        .filter_map(|(old, (p, url))| {
            library
                .profiles
                .iter()
                .find(|actual| {
                    actual.same_server(&p)
                        && (url == "moth:local"
                            || library
                                .subscriptions
                                .iter()
                                .any(|s| s.url == url && s.profiles.contains(&actual.id)))
                })
                .map(|actual| (old, actual.id))
        })
        .collect();
    if let Some(id) = ["selected", "wifiSelected", "mobileSelected"]
        .iter()
        .find_map(|field| book[*field].as_str().and_then(|id| mapping.get(id)))
    {
        library.select(*id);
    }
    if let Some(favorites) = payload["settings"]["favorites"].as_array() {
        for id in favorites
            .iter()
            .filter_map(|v| v.as_str())
            .filter_map(|id| mapping.get(id))
        {
            if library.profiles.iter().any(|p| p.id == *id) && !library.favorites.contains(id) {
                library.favorites.push(*id);
            }
        }
    }
    if let Some(mtu) = payload["settings"]["mtu"].as_u64() {
        library.settings.mtu =
            u16::try_from(mtu).map_err(|_| "Некорректный MTU в Android backup")?;
    }
    if let Some(ipv6) = payload["settings"]["ipv6"].as_bool() {
        library.settings.ipv6 = ipv6;
    }
    if let Some(theme @ ("system" | "dark" | "light")) = settings["theme"].as_str() {
        library.settings.theme = theme.into();
    }
    if let Some(rules) = payload["settings"]["routingRules"].as_array() {
        for rule in rules {
            use crate::settings::{RoutingRule, RuleKind, RuleTarget};
            let kind = match rule["type"].as_str() {
                Some("domain") => RuleKind::Domain,
                Some("domain_suffix") => RuleKind::Suffix,
                Some("domain_keyword") => RuleKind::Keyword,
                Some("ip_cidr") => RuleKind::Cidr,
                _ => return Err("Неподдерживаемое правило Android; импорт отменён"),
            };
            let target = match rule["action"].as_str() {
                Some("proxy") => RuleTarget::Proxy,
                Some("direct") => RuleTarget::Direct,
                Some("block") => RuleTarget::Block,
                _ => return Err("Неподдерживаемое действие Android; импорт отменён"),
            };
            library.settings.rules.push(RoutingRule {
                id: Uuid::new_v4(),
                name: rule["name"].as_str().unwrap_or("").into(),
                enabled: rule["enabled"].as_bool().unwrap_or(true),
                kind,
                value: rule["value"]
                    .as_str()
                    .ok_or("Нет значения правила Android")?
                    .into(),
                target,
            });
        }
    }
    Ok(library)
}

fn apply_android_connection(out: &mut crate::ConnectionSettings, input: &Value) -> bool {
    use crate::{
        dns_server, validate_health_url, validate_probe_timeout, ProbeMode, MAX_PARALLEL_PROBES,
    };
    fn set<T>(
        changed: &mut bool,
        target: &mut T,
        value: Option<&Value>,
        read: impl FnOnce(&Value) -> Option<T>,
    ) {
        if let Some(value) = value {
            match read(value) {
                Some(value) => *target = value,
                None => *changed = true,
            }
        }
    }
    let mut limited = false;
    let string = |v: &Value| v.as_str().map(str::to_owned);
    let u32_value = |v: &Value| u32::try_from(v.as_u64()?).ok();
    set(&mut limited, &mut out.dns, input.get("dns"), |v| {
        let addr = string(v)?;
        dns_server(&addr).ok().map(|_| addr)
    });
    set(
        &mut limited,
        &mut out.bootstrap_dns,
        input.get("bootstrapDns"),
        |v| {
            let addr = string(v)?;
            dns_server(&addr).ok()?["server"]
                .as_str()?
                .parse::<std::net::IpAddr>()
                .ok()?;
            Some(addr)
        },
    );
    if let Some(value) = input.get("probeUrl") {
        match string(value).filter(|s| validate_health_url(s).is_ok()) {
            Some(url) => {
                out.health_url.clone_from(&url);
                out.probe_url = Some(url);
            }
            None => limited = true,
        }
    }
    set(
        &mut limited,
        &mut out.health_enabled,
        input.get("healthEnabled"),
        Value::as_bool,
    );
    set(
        &mut limited,
        &mut out.health_interval_seconds,
        input
            .get("healthCheckSeconds")
            .or_else(|| input.get("healthIntervalSeconds")),
        |v| u32_value(v).filter(|n| [60, 120, 300, 600, 900].contains(n)),
    );
    set(
        &mut limited,
        &mut out.health_timeout_ms,
        input.get("timeoutMs"),
        |v| u32_value(v).filter(|n| (1000..=60_000).contains(n)),
    );
    if input.get("probeTimeoutMs").is_some() {
        set(
            &mut limited,
            &mut out.probe_timeout_ms,
            input.get("probeTimeoutMs"),
            |v| u32_value(v).filter(|&n| validate_probe_timeout(n).is_ok()),
        );
    } else {
        set(
            &mut limited,
            &mut out.probe_timeout_ms,
            input.get("probeTimeoutSeconds"),
            |v| {
                u32_value(v)?
                    .checked_mul(1000)
                    .filter(|&n| validate_probe_timeout(n).is_ok())
            },
        );
    }
    set(
        &mut limited,
        &mut out.probe_mode,
        input.get("probeMode"),
        |v| match v.as_str()? {
            "latency" | "auto" | "https" => Some(ProbeMode::Latency),
            "full" => Some(ProbeMode::Full),
            "tcp" => Some(ProbeMode::Tcp),
            _ => None,
        },
    );
    let mut capped = false;
    set(
        &mut limited,
        &mut out.probe_parallel,
        input.get("probeParallel"),
        |v| {
            let requested = v.as_u64().filter(|&n| n > 0)?;
            capped = requested > u64::from(MAX_PARALLEL_PROBES);
            Some(requested.min(u64::from(MAX_PARALLEL_PROBES)) as u8)
        },
    );
    set(
        &mut limited,
        &mut out.auto_select_reuse_minutes,
        input.get("autoSelectReuseMinutes"),
        |v| {
            v.as_u64()
                .filter(|n| [5, 15, 30, 60].contains(n))
                .map(|n| n as u8)
        },
    );
    limited || capped
}

fn android_server_filter(settings: &Value) -> Result<crate::ServerFilter, &'static str> {
    use crate::{ServerFilter, ServerFilterMode, ServerKeyword};
    const ERROR: &str = "Некорректный фильтр серверов Android";
    fn keywords(value: Option<&Value>) -> Result<Vec<&str>, &'static str> {
        match value {
            None => Ok(Vec::new()),
            Some(values) => values
                .as_array()
                .filter(|v| v.len() <= 50)
                .ok_or(ERROR)?
                .iter()
                .map(|v| v.as_str().ok_or(ERROR))
                .collect(),
        }
    }
    let (active, disabled, mode) = match settings.get("serverFilterWifi") {
        Some(filter) if filter.is_object() => (
            keywords(filter.get("keywords"))?,
            keywords(filter.get("disabled"))?,
            filter.get("mode"),
        ),
        Some(_) => return Err(ERROR),
        None => (
            keywords(settings.get("serverFilter"))?,
            Vec::new(),
            settings.get("serverFilterMode"),
        ),
    };
    let disabled: HashSet<_> = disabled.into_iter().map(str::to_lowercase).collect();
    let filter = ServerFilter {
        mode: match mode {
            None => ServerFilterMode::Exclude,
            Some(v) if v == "exclude" => ServerFilterMode::Exclude,
            Some(v) if v == "only" => ServerFilterMode::Only,
            _ => return Err(ERROR),
        },
        keywords: active
            .into_iter()
            .map(|text| ServerKeyword {
                text: text.to_owned(),
                enabled: !disabled.contains(&text.to_lowercase()),
            })
            .collect(),
        hide_unavailable: settings["hideUnavailable"].as_bool().unwrap_or(false),
    };
    filter.validate().map_err(|_| ERROR)?;
    Ok(filter)
}

pub fn merge_backup(
    current: &Library,
    mut restored: Library,
    replace: bool,
) -> Result<Library, &'static str> {
    restored.device_id = current.device_id;
    restored.provider_preferences = current.provider_preferences.clone();
    restored.autostart_ownership = current.autostart_ownership.clone();
    restored.proxy_preferences = current.proxy_preferences.clone();
    restored.system_proxy_ownership = current.system_proxy_ownership.clone();
    restored.proxy_session_requested = current.proxy_session_requested;
    restored.traffic_history = current.traffic_history.clone();
    if replace {
        restored.validate()?;
        return Ok(restored);
    }
    let mut merged = current.clone();
    let mut ids = std::collections::BTreeMap::new();
    let owners: std::collections::BTreeMap<_, _> = restored
        .subscriptions
        .iter()
        .flat_map(|source| source.profiles.iter().map(|id| (*id, source.url.as_str())))
        .collect();
    for mut profile in restored.profiles {
        if let Some(existing) = merged.profiles.iter().find(|p| {
            let owner = merged
                .subscriptions
                .iter()
                .find(|s| s.profiles.contains(&p.id));
            p.same_server(&profile)
                && owner.map(|s| s.url.as_str()) == owners.get(&profile.id).copied()
                && !ids.values().any(|id| *id == p.id)
        }) {
            ids.insert(profile.id, existing.id);
            continue;
        }
        let old = profile.id;
        if merged.profiles.iter().any(|p| p.id == profile.id) {
            profile.id = Uuid::new_v4();
        }
        ids.insert(old, profile.id);
        merged.profiles.push(profile);
    }
    let mut source_ids = std::collections::BTreeMap::new();
    for mut source in restored.subscriptions {
        let original_id = source.id;
        source.profiles = source
            .profiles
            .iter()
            .filter_map(|id| ids.get(id).copied())
            .collect();
        if let Some(existing) = merged
            .subscriptions
            .iter_mut()
            .find(|s| s.url == source.url)
        {
            source_ids.insert(original_id, existing.id);
            if source.vpn_only && !existing.vpn_only {
                existing.vpn_only = true;
                existing.generation = existing
                    .generation
                    .checked_add(1)
                    .ok_or("Счётчик обновлений исчерпан")?;
            }
            for id in source.profiles {
                if !existing.profiles.contains(&id) {
                    existing.profiles.push(id);
                }
            }
        } else {
            if merged.subscriptions.iter().any(|s| s.id == source.id) {
                source.id = Uuid::new_v4();
            }
            // Keep each server owned by at most one subscription.
            source
                .profiles
                .retain(|id| !merged.subscriptions.iter().any(|s| s.profiles.contains(id)));
            source_ids.insert(original_id, source.id);
            merged.subscriptions.push(source);
        }
    }
    for mut policy in restored.clash_policies {
        policy.subscription = policy
            .subscription
            .and_then(|id| source_ids.get(&id).copied());
        if merged.clash_policies.iter().any(|existing| {
            existing.subscription == policy.subscription
                && (policy.subscription.is_some() || existing.original == policy.original)
        }) {
            continue;
        }
        if merged
            .clash_policies
            .iter()
            .any(|existing| existing.id == policy.id)
        {
            policy.id = Uuid::new_v4();
        }
        merged.clash_policies.push(policy);
    }
    for id in restored.favorites.iter().filter_map(|id| ids.get(id)) {
        if !merged.favorites.contains(id) {
            merged.favorites.push(*id);
        }
    }
    if merged.selected.is_none() {
        merged.selected = restored.selected.and_then(|id| ids.get(&id).copied());
    }
    for id in restored.archived.iter().filter_map(|id| ids.get(id)) {
        if !merged.archived.contains(id) {
            merged.archived.push(*id);
        }
    }
    merged
        .archived
        .retain(|id| !merged.subscriptions.iter().any(|s| s.profiles.contains(id)));
    merged.validate()?;
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn android_connection_choices_keep_desktop_bounds_and_never_grant_boot() {
        let text = json!({
            "format":"moth-backup", "version":1, "encrypted":false,
            "payload":{"settings":{"healthEnabled":true,"healthCheckSeconds":900,
                "healthIntervalSeconds":600,"timeoutMs":5000,"probeMode":"tcp",
                "probeUrl":"https://probe.invalid/generate_204","probeTimeoutMs":1200,
                "probeParallel":16,"autoSelectReuseMinutes":60,"bootConnect":true,
                "autoSelectWifi":true,"splitApps":["com.example.android"],
                "dns":"tls://resolver.invalid","bootstrapDns":"tls://resolver.invalid"},
                "subscriptions":{"sources":[]}}
        })
        .to_string();
        let decoded = read_backup(&text, "").unwrap();
        let s = &decoded.library.settings;
        assert_eq!(s.health_interval_seconds, 900);
        assert_eq!(s.health_timeout_ms, 5000);
        assert!(s.health_enabled && s.probe_mode == crate::ProbeMode::Tcp);
        assert_eq!(s.probe_endpoint(), "https://probe.invalid/generate_204");
        assert_eq!(s.health_url, s.probe_endpoint());
        assert_eq!(s.probe_timeout_ms, 1200);
        assert_eq!(s.probe_parallel, crate::MAX_PARALLEL_PROBES);
        assert_eq!(s.auto_select_reuse_minutes, 60);
        assert_eq!(s.dns, "tls://resolver.invalid");
        assert_eq!(
            s.bootstrap_dns,
            crate::ConnectionSettings::default().bootstrap_dns
        );
        assert!(!s.auto_connect && !s.auto_select_on_connect && s.split_apps.is_empty());
        assert!(decoded.warnings.iter().any(|w| w.contains("несовместима")));
    }

    #[test]
    fn invalid_android_url_and_interval_fall_back_without_rejecting_backup() {
        let mut settings = crate::ConnectionSettings::default();
        assert!(apply_android_connection(
            &mut settings,
            &json!({"probeUrl":"http://example.invalid","healthCheckSeconds":30,"probeTimeoutSeconds":7})
        ));
        assert_eq!(settings.health_url, crate::DEFAULT_HEALTH_URL);
        assert_eq!(settings.health_interval_seconds, 300);
        assert_eq!(settings.probe_timeout_ms, 7000);
    }

    #[test]
    fn android_source_identity_keeps_vpn_only_but_not_device_grants_or_background_work() {
        let text = json!({
            "format": "moth-backup", "version": 1, "encrypted": false,
            "payload": {
                "appVersion": "1.0.4",
                "settings": {
                    "hwid": "synthetic-phone-id", "hwidEnabled": true, "deviceInfo": true,
                    "deviceDataSelected": true, "deviceDataSubs": ["protected"],
                    "subUpdateHours": 3, "subVpnOnlySubs": ["protected"], "bootConnect": true,
                    "userAgent": "Moth/1.0.4", "trafficWarning": 76, "expiryWarning": false
                },
                "subscriptions": {
                    "version": 2, "selected": "manual", "wifiSelected": "private",
                    "mobileSelected": "public", "sources": [
                        { "id": "protected", "url": "https://provider.invalid/sub.secret-a", "updatedAt": 1733829301000_u64,
                          "profiles": [{ "id": "private", "name": "Protected", "link": "trojan://synthetic@vpn.invalid:443" }] },
                        { "id": "open", "url": "https://provider.invalid/sub.secret-b",
                          "profiles": [{ "id": "public", "name": "Open", "link": "trojan://synthetic@open.invalid:443" }] },
                        { "id": "local", "url": "moth:local",
                          "profiles": [{ "id": "manual", "name": "Manual", "link": "trojan://synthetic@local.invalid:443" }] }
                    ]
                }
            }
        }).to_string();
        let decoded = read_backup(&text, "").unwrap();
        let summary = decoded.summary();
        assert_eq!(summary.local_servers, 1);
        assert_eq!(summary.vpn_only_subscriptions, 1);
        assert_eq!(summary.app_version.as_deref(), Some("1.0.4"));
        assert_eq!(summary.format, "android");
        assert!(!summary.encrypted);
        assert!(!serde_json::to_string(&summary)
            .unwrap()
            .contains("sub.secret"));
        let restored = decoded.library;
        assert!(restored.subscriptions[0].vpn_only && !restored.subscriptions[1].vpn_only);
        assert_eq!(restored.subscriptions[0].last_success, Some(1733829301));
        assert!(restored
            .subscriptions
            .iter()
            .all(|s| !s.send_hwid && !s.send_device_info && s.refresh_hours == 0));
        assert!(!restored.settings.auto_connect);
        let mut current = Library::default();
        let same = current
            .put_subscription(SubscriptionInput {
                id: None,
                name: "Existing".into(),
                url: "https://provider.invalid/sub.secret-a".into(),
                send_hwid: false,
                send_device_info: false,
                user_agent: String::new(),
                refresh_hours: 1,
                vpn_only: false,
                allow_http: false,
            })
            .unwrap();
        let merged = merge_backup(&current, restored, false).unwrap();
        let merged_source = merged.subscriptions.iter().find(|s| s.id == same).unwrap();
        assert!(
            merged_source.vpn_only,
            "an imported VPN-only source must never be downgraded by merge"
        );
        assert_eq!(
            merged_source.refresh_hours, 1,
            "preserve explicitly configured Desktop schedule"
        );
    }

    #[test]
    fn malformed_android_payload_cannot_be_confirmed_as_an_empty_book() {
        let wrap = |payload: Value| {
            json!({"format":"moth-backup", "version":1, "encrypted":false, "payload":payload})
                .to_string()
        };
        for bad in [
            json!(null),
            json!({}),
            json!({"settings": []}),
            json!({"settings": {}, "subscriptions": "not a book"}),
            json!({"settings": {}, "subscriptions": {"sources": {}}}),
            json!({"settings": {"subVpnOnlySubs": "not a list"}, "subscriptions": {"sources":[]}}),
            json!({"settings": {}, "subscriptions": {"sources":[
                {"id":"same", "url":"https://one.invalid", "profiles":[]},
                {"id":"same", "url":"https://other.invalid", "profiles":[]}
            ]}}),
        ] {
            assert!(read_backup(&wrap(bad), "").is_err());
        }
        let empty = read_backup(
            &wrap(json!({"settings":{},"subscriptions":{"version":2, "sources":[]}})),
            "",
        )
        .unwrap();
        assert!(empty.library.subscriptions.is_empty());
        assert!(empty.library.profiles.is_empty());
    }
    #[test]
    fn reads_independent_android_encryption_fixture() {
        let text = include_str!("../tests/fixtures/android-backup-v1.json");
        let decoded = read_backup(text, "synthetic-android-password").unwrap();
        assert_eq!(decoded.library.profiles.len(), 1);
        assert_eq!(decoded.library.favorites.len(), 1);
        assert!(!decoded.library.settings.rules[0].enabled);
        assert!(!serde_json::to_string(&decoded.library)
            .unwrap()
            .contains("synthetic-phone-id"));
        assert!(read_backup(text, "wrong-password").is_err());
    }
    #[test]
    fn merge_preserves_distinct_subscription_ownership_and_archived_favorites() {
        let text = |url: &str| {
            json!({"format":"moth-backup","version":1,"encrypted":false,"payload":{"settings":{},"subscriptions":{"sources":[{"url":url,"profiles":[{"id":"one","name":"Test","link":"trojan://synthetic@example.com:443"}]}]}}}).to_string()
        };
        let first = read_backup(&text("https://example.com/one"), "")
            .unwrap()
            .library;
        let second = read_backup(&text("https://example.com/two"), "")
            .unwrap()
            .library;
        let merged = merge_backup(&first, second, false).unwrap();
        assert_eq!(merged.profiles.len(), 2);
        assert_eq!(merged.subscriptions.len(), 2);
        assert_ne!(
            merged.subscriptions[0].profiles,
            merged.subscriptions[1].profiles
        );
        let unchanged = merge_backup(&merged, first, false).unwrap();
        assert_eq!(unchanged.profiles.len(), 2);
        let mut archived = Library::default();
        archived.add(crate::import_links("trojan://other@example.com:443").unwrap());
        let id = archived.profiles[0].id;
        archived.archived.push(id);
        archived.favorites.push(id);
        let restored = merge_backup(&merged, archived, false).unwrap();
        assert_eq!(restored.archived, vec![id]);
        assert!(restored.favorites.contains(&id));
    }
    #[test]
    fn android_duplicate_aliases_and_ordered_rules_are_preserved() {
        let text = json!({"format":"moth-backup","version":1,"encrypted":false,"payload":{"settings":{"favorites":["alias"],"routingRules":[{"type":"domain_suffix","value":"example.com","action":"direct","enabled":false,"name":"First"},{"type":"ip_cidr","value":"192.0.2.0/24","action":"block"}]},"subscriptions":{"selected":"alias","sources":[{"url":"moth:local","profiles":[{"id":"first","name":"First","link":"trojan://synthetic@example.com:443"},{"id":"alias","name":"Alias","link":"trojan://synthetic@example.com:443"}]}]}}}).to_string();
        let decoded = read_backup(&text, "").unwrap();
        assert_eq!(decoded.library.profiles.len(), 1);
        assert_eq!(
            decoded.library.favorites,
            vec![decoded.library.selected.unwrap()]
        );
        assert_eq!(decoded.library.settings.rules.len(), 2);
        assert!(!decoded.library.settings.rules[0].enabled);
        assert_eq!(decoded.library.settings.rules[1].value, "192.0.2.0/24");
        assert!(read_backup(&text.replace("domain_suffix", "unknown"), "").is_err());
    }
    #[test]
    fn encrypted_roundtrip_and_tamper_refusal_keep_local_identity() {
        let mut original = Library::default();
        original.add(crate::import_links("trojan://synthetic@example.com:443#Test").unwrap());
        let encrypted = export_backup(&original, "synthetic-password").unwrap();
        assert!(
            !encrypted.contains("synthetic@example")
                && !encrypted.contains(&original.device_id.to_string())
        );
        assert!(read_backup(&encrypted, "wrong-password").is_err());
        let decoded = read_backup(&encrypted, "synthetic-password").unwrap();
        assert!(decoded.library.profiles[0].same_server(&original.profiles[0]));
        let current = Library::default();
        let id = current.device_id;
        let restored = merge_backup(&current, decoded.library, true).unwrap();
        assert!(restored.device_id == id);
        let mut changed: Value = serde_json::from_str(&encrypted).unwrap();
        changed["iterations"] = json!(700_000);
        assert!(read_backup(&changed.to_string(), "synthetic-password").is_err());
    }
    #[test]
    fn android_plain_backup_does_not_copy_device_id() {
        let text = r#"{"format":"moth-backup","version":1,"encrypted":false,"payload":{"settings":{"hwid":"phone-id","favorites":["old"]},"subscriptions":{"selected":"old","sources":[{"id":"local","url":"moth:local","profiles":[{"id":"old","name":"Test","link":"trojan://synthetic@example.com:443","outbound":"{}"}]}]}}}"#;
        let result = read_backup(text, "").unwrap();
        assert!(result.library.profiles.len() == 1 && result.library.favorites.len() == 1);
        assert!(!serde_json::to_string(&result.library)
            .unwrap()
            .contains("phone-id"));
    }
}
