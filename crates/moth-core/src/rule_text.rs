//! Android Moth 1.0.4 RuleText.kt (GPL-3.0). Disabled desktop rules
//! are preserved as comments so other readers cannot activate them.
use crate::{ConnectionSettings, RoutingRule, RuleKind, RuleTarget};
use std::net::IpAddr;
use uuid::Uuid;
const INVALID: &str = "invalidRuleFile";

pub fn import_rules(text: &str) -> Result<Vec<RoutingRule>, &'static str> {
    if text.len() > 65536 {
        return Err(INVALID);
    }
    let mut rules = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        let (enabled, line) = if let Some(row) = line.strip_prefix("# moth-disabled ") {
            (false, row)
        } else if line.is_empty() || line.starts_with('#') {
            continue;
        } else {
            (true, line)
        };
        let (body, name) = line.split_once(" #").unwrap_or((line, ""));
        let mut words = body.split_whitespace();
        let first = words.next().ok_or(INVALID)?;
        let target = match words.next().unwrap_or("direct") {
            "proxy" => RuleTarget::Proxy,
            "direct" => RuleTarget::Direct,
            "block" => RuleTarget::Block,
            _ => return Err(INVALID),
        };
        if words.next().is_some() || rules.len() >= 128 {
            return Err(INVALID);
        }
        let (kind, raw) = match first.split_once(':') {
            Some(("domain", v)) => (RuleKind::Domain, v),
            Some(("suffix" | "domain_suffix" | "domain-suffix", v)) => (RuleKind::Suffix, v),
            Some(("keyword" | "domain_keyword" | "domain-keyword", v)) => (RuleKind::Keyword, v),
            Some(("ip" | "ip_cidr" | "ip-cidr" | "cidr", v)) => (RuleKind::Cidr, v),
            _ if first.contains('/') || first.parse::<IpAddr>().is_ok() => (RuleKind::Cidr, first),
            _ => (RuleKind::Suffix, first),
        };
        let value = match kind {
            RuleKind::Cidr if !raw.contains('/') => {
                let ip: IpAddr = raw.parse().map_err(|_| INVALID)?;
                format!("{ip}/{}", if ip.is_ipv4() { 32 } else { 128 })
            }
            RuleKind::Suffix | RuleKind::Domain => {
                let domain = if kind == RuleKind::Suffix {
                    raw.strip_prefix("*.")
                        .or_else(|| raw.strip_prefix('.'))
                        .unwrap_or(raw)
                } else {
                    raw
                };
                if domain.contains('%') {
                    return Err(INVALID);
                }
                let Ok(url::Host::Domain(host)) = url::Host::parse(domain) else {
                    return Err(INVALID);
                };
                if host
                    .split('.')
                    .any(|p| p.is_empty() || p.len() > 63 || p.starts_with('-') || p.ends_with('-'))
                {
                    return Err(INVALID);
                }
                host
            }
            RuleKind::Keyword
                if raw.len() > 64
                    || !raw
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)) =>
            {
                return Err(INVALID)
            }
            _ => raw.to_ascii_lowercase(),
        };
        rules.push(RoutingRule {
            id: Uuid::new_v4(),
            name: name.trim().into(),
            enabled,
            kind,
            value,
            target,
        });
    }
    if rules.is_empty() {
        return Err(INVALID);
    }
    let settings = ConnectionSettings {
        rules,
        ..Default::default()
    };
    settings.validate().map_err(|_| INVALID)?;
    Ok(settings.rules)
}
#[test]
fn android_rules_are_atomic_and_disabled_comments_roundtrip() {
    let rows=import_rules("# sample\nsuffix:example.org direct # Work\n# moth-disabled ip:2001:db8::1 block\nkeyword:mail proxy").unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].name, "Work");
    assert_eq!(rows[1].value, "2001:db8::1/128");
    assert!(!rows[1].enabled);
    assert!(import_rules("domain:example.org block\nip:192.0.2.1/44 direct").is_err());
    assert!(import_rules("unknown:example.org direct").is_err());
}
