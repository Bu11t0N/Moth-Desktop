//! Typed connection policy; service revalidates it before generating engine JSON.
use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoutingRule {
    pub id: Uuid,
    pub name: String,
    pub enabled: bool,
    pub kind: RuleKind,
    pub value: String,
    pub target: RuleTarget,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "camelCase")]
pub enum RuleKind {
    Domain,
    Suffix,
    Keyword,
    Cidr,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RuleTarget {
    Proxy,
    Direct,
    Block,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum SplitMode {
    #[default]
    Bypass,
    Only,
}
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct ConnectionSettings {
    #[serde(skip_serializing_if = "TunStack::is_default")]
    pub tun_stack: TunStack,
    pub mtu: u16,
    pub ipv6: bool,
    pub dns: String,
    pub bootstrap_dns: String,
    pub rules: Vec<RoutingRule>,
    pub split_mode: SplitMode,
    /// Native executable paths, never Android package identifiers.
    pub split_apps: Vec<String>,
    pub health_enabled: bool,
    pub health_interval_seconds: u32,
    pub health_url: String,
    #[serde(skip_serializing_if = "is_u32::<8000>")]
    pub health_timeout_ms: u32,
    /// Absent in older libraries: continue using the configured health URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe_url: Option<String>,
    #[serde(skip_serializing_if = "ProbeMode::is_default")]
    pub probe_mode: ProbeMode,
    #[serde(skip_serializing_if = "is_u32::<12000>")]
    pub probe_timeout_ms: u32,
    #[serde(skip_serializing_if = "is_u8::<1>")]
    pub probe_parallel: u8,
    #[serde(skip_serializing_if = "is_u8::<30>")]
    pub auto_select_reuse_minutes: u8,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub auto_select_on_connect: bool,
    pub auto_reconnect: bool,
    pub failover: bool,
    pub auto_connect: bool,
    pub theme: String,
    pub language: String,
}
pub const DEFAULT_HEALTH_URL: &str = "https://cp.cloudflare.com/generate_204";
pub const DEFAULT_PROBE_TIMEOUT_MS: u32 = 12_000;
pub const DEFAULT_HEALTH_TIMEOUT_MS: u32 = 8000;
/// Leave capacity in the authenticated service for connection control and health.
pub const MAX_PARALLEL_PROBES: u8 = 4;
pub const MAX_PROBE_TIMEOUT_MS: u32 = 30_000;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProbeMode {
    #[default]
    Full,
    Latency,
    Tcp,
}
impl ProbeMode {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
fn is_u32<const N: u32>(value: &u32) -> bool {
    *value == N
}
fn is_u8<const N: u8>(value: &u8) -> bool {
    *value == N
}

pub fn validate_probe_timeout(timeout_ms: u32) -> Result<(), &'static str> {
    if !(500..=MAX_PROBE_TIMEOUT_MS).contains(&timeout_ms) {
        return Err("Тайм-аут замера должен быть от 500 до 30000 мс");
    }
    Ok(())
}

pub fn validate_health_url(url: &str) -> Result<(), &'static str> {
    if url.len() > 2048 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("Некорректный URL проверки");
    }
    let health = url::Url::parse(url).map_err(|_| "Некорректный URL проверки")?;
    if health.scheme() != "https"
        || !health.username().is_empty()
        || health.password().is_some()
        || health.host_str().is_none()
        || health.query().is_some()
        || health.fragment().is_some()
    {
        return Err("Проверка требует HTTPS URL без авторизации");
    }
    Ok(())
}

impl Default for ConnectionSettings {
    fn default() -> Self {
        Self {
            tun_stack: TunStack::default(),
            mtu: 1500,
            ipv6: true,
            dns: "https://1.1.1.1/dns-query".into(),
            bootstrap_dns: "https://1.1.1.1/dns-query".into(),
            rules: Vec::new(),
            split_mode: SplitMode::Bypass,
            split_apps: Vec::new(),
            health_enabled: false,
            health_interval_seconds: 300,
            health_url: DEFAULT_HEALTH_URL.into(),
            health_timeout_ms: DEFAULT_HEALTH_TIMEOUT_MS,
            probe_url: None,
            probe_mode: ProbeMode::default(),
            probe_timeout_ms: DEFAULT_PROBE_TIMEOUT_MS,
            probe_parallel: 1,
            auto_select_reuse_minutes: 30,
            auto_select_on_connect: false,
            auto_reconnect: false,
            failover: false,
            auto_connect: false,
            theme: "system".into(),
            language: "ru".into(),
        }
    }
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum TunStack {
    #[default]
    Gvisor,
    Mixed,
    System,
}
impl TunStack {
    fn is_default(&self) -> bool {
        *self == Self::Gvisor
    }
}
pub fn dns_server(address: &str) -> Result<serde_json::Value, &'static str> {
    use serde_json::json;
    if let Ok(ip) = address.parse::<IpAddr>() {
        return Ok(json!({"type":"udp","server":ip.to_string(),"server_port":53}));
    }
    const INVALID: &str = "DNS: нужен IP, HTTPS или tls:// без авторизации, query и фрагмента";
    if address.len() > 2048 || address.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(INVALID);
    }
    let u = url::Url::parse(address).map_err(|_| INVALID)?;
    if !matches!(u.scheme(), "https" | "tls")
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
        || u.query().is_some()
        || u.port() == Some(0)
    {
        return Err(INVALID);
    }
    let raw = u.host_str().ok_or(INVALID)?;
    // Non-special tls: URLs keep an opaque host; validate and canonicalize it.
    if raw.contains('%') {
        return Err(INVALID);
    }
    let host = url::Host::parse(raw).map_err(|_| INVALID)?;
    let server = host.to_string().trim_matches(['[', ']']).to_owned();
    let mut result = if u.scheme() == "tls" {
        if !matches!(u.path(), "" | "/") {
            return Err("DNS over TLS не принимает путь");
        }
        json!({"type":"tls","server":server,"server_port":u.port().unwrap_or(853),
            "tls":{"enabled":true,"server_name":server}})
    } else {
        json!({"type":"https","server":server,"server_port":u.port().unwrap_or(443),
            "path":if u.path().is_empty(){"/dns-query"}else{u.path()}})
    };
    if matches!(host, url::Host::Domain(_)) {
        result["domain_resolver"] = json!("bootstrap");
    }
    Ok(result)
}
impl ConnectionSettings {
    pub fn probe_endpoint(&self) -> &str {
        self.probe_url.as_deref().unwrap_or(&self.health_url)
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.failover && !self.auto_reconnect {
            return Err("Для автопереключения включите восстановление подключения");
        }
        if serde_json::to_vec(self)
            .map_err(|_| "Некорректные настройки")?
            .len()
            > 64 * 1024
        {
            return Err("Настройки превышают лимит 64 КБ");
        }
        if !(1280..=9000).contains(&self.mtu) {
            return Err("MTU должен быть от 1280 до 9000");
        }
        dns_server(&self.dns)?;
        let bootstrap = dns_server(&self.bootstrap_dns)?;
        if bootstrap["server"]
            .as_str()
            .is_none_or(|s| s.parse::<IpAddr>().is_err())
        {
            return Err("Bootstrap DNS должен использовать числовой IP");
        }
        validate_health_url(&self.health_url)?;
        validate_health_url(self.probe_endpoint())?;
        validate_probe_timeout(self.probe_timeout_ms)?;
        if !(1000..=60_000).contains(&self.health_timeout_ms) {
            return Err("Тайм-аут туннеля должен быть от 1000 до 60000 мс");
        }
        if !(1..=MAX_PARALLEL_PROBES).contains(&self.probe_parallel)
            || ![5, 15, 30, 60].contains(&self.auto_select_reuse_minutes)
        {
            return Err("Недопустимый лимит или срок годности замеров");
        }
        if ![60, 120, 300, 600, 900].contains(&self.health_interval_seconds) {
            return Err("Недопустимый интервал проверки");
        }
        if !["system", "light", "dark", "amoled"].contains(&self.theme.as_str())
            || !["ru", "en"].contains(&self.language.as_str())
        {
            return Err("Неизвестная тема или язык");
        }
        if self.rules.len() > 128 || self.split_apps.len() > 128 {
            return Err("Слишком много правил или приложений");
        }
        let mut ids = std::collections::HashSet::new();
        for rule in &self.rules {
            if !ids.insert(rule.id)
                || rule.name.chars().count() > 80
                || rule.name.chars().any(char::is_control)
                || rule.value.is_empty()
                || rule.value.len() > 255
                || rule.value.chars().any(char::is_control)
            {
                return Err("Некорректное правило маршрутизации");
            }
            match rule.kind {
                RuleKind::Cidr => {
                    let (ip, prefix) = rule
                        .value
                        .split_once('/')
                        .ok_or("CIDR требует адрес/префикс")?;
                    let ip: IpAddr = ip.parse().map_err(|_| "Некорректный IP в правиле")?;
                    let n = prefix.parse::<u8>().map_err(|_| "Некорректный CIDR")?;
                    if n > if ip.is_ipv4() { 32 } else { 128 } {
                        return Err("Некорректный CIDR");
                    }
                }
                RuleKind::Domain | RuleKind::Suffix => {
                    if rule
                        .value
                        .bytes()
                        .any(|c| !c.is_ascii_alphanumeric() && c != b'.' && c != b'-')
                    {
                        return Err("Используйте ASCII/punycode домен без URL");
                    }
                }
                RuleKind::Keyword => {}
            }
        }
        for path in &self.split_apps {
            if path.len() > 4096
                || path.chars().any(char::is_control)
                || !(path.starts_with('/')
                    || (path.len() > 3
                        && path.as_bytes()[0].is_ascii_alphabetic()
                        && path.as_bytes()[1] == b':'
                        && matches!(path.as_bytes()[2], b'\\' | b'/')))
            {
                return Err("Для разделения нужен абсолютный путь исполняемого файла");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn policy_rejects_invalid_dns_routes_and_paths() {
        let mut p = ConnectionSettings::default();
        assert!(p.validate().is_ok());
        p.bootstrap_dns = "https://dns.example/dns-query".into();
        assert!(p.validate().is_err());
        p = ConnectionSettings::default();
        p.split_apps.push("org.android.application".into());
        assert!(p.validate().is_err());
        p = ConnectionSettings::default();
        p.rules.push(RoutingRule {
            id: Uuid::new_v4(),
            name: "Rule".into(),
            enabled: true,
            kind: RuleKind::Cidr,
            value: "1.2.3.4/64".into(),
            target: RuleTarget::Direct,
        });
        assert!(p.validate().is_err());
    }
}
