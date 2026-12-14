//! Android Moth 1.0.4 RuleText.kt (GPL-3.0). Disabled desktop rules
//! are preserved as comments so other readers cannot activate them.
use crate::{ConnectionSettings, RoutingRule, RuleKind, RuleTarget};
use serde::Serialize;
use std::{collections::HashSet, net::IpAddr};
use uuid::Uuid;
const INVALID: &str = "invalidRuleFile";
const MAX_RULES: usize = 128;

fn match_key(rule: &RoutingRule) -> (RuleKind, String) {
    let value = match rule.kind {
        RuleKind::Suffix => rule
            .value
            .trim_start_matches("*.")
            .trim_start_matches('.')
            .to_ascii_lowercase(),
        RuleKind::Cidr => {
            let subnet = rule.value.split_once('/').and_then(|(address, prefix)| {
                let address: IpAddr = address.parse().ok()?;
                let prefix: u32 = prefix.parse().ok()?;
                let network: IpAddr = match address {
                    IpAddr::V4(ip) if prefix <= 32 => std::net::Ipv4Addr::from(if prefix == 0 {
                        0
                    } else {
                        u32::from(ip) & (!0_u32 << (32 - prefix))
                    })
                    .into(),
                    IpAddr::V6(ip) if prefix <= 128 => std::net::Ipv6Addr::from(if prefix == 0 {
                        0
                    } else {
                        u128::from(ip) & (!0_u128 << (128 - prefix))
                    })
                    .into(),
                    _ => return None,
                };
                Some(format!("{network}/{prefix}"))
            });
            subnet.unwrap_or_else(|| rule.value.to_ascii_lowercase())
        }
        _ => rule.value.to_ascii_lowercase(),
    };
    (rule.kind, value)
}

pub fn validate_unique_rule_matches(rules: &[RoutingRule]) -> Result<(), &'static str> {
    let mut keys = HashSet::new();
    if rules.iter().any(|rule| !keys.insert(match_key(rule))) {
        return Err("Удалите правила с одинаковыми условиями");
    }
    Ok(())
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RuleImportPreview {
    pub rules: Vec<RoutingRule>,
    pub invalid: usize,
    pub duplicates: usize,
    pub over_limit: usize,
}

/// The UI must show these counts, confirm the draft changes and then save.
pub fn preview_rules(
    text: &str,
    existing: &[RoutingRule],
    default_kind: RuleKind,
    default_target: RuleTarget,
) -> Result<RuleImportPreview, &'static str> {
    if text.len() > 65536 || existing.len() > MAX_RULES {
        return Err(INVALID);
    }
    let mut keys: HashSet<_> = existing.iter().map(match_key).collect();
    let mut result = RuleImportPreview::default();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        match parse_line(line, Some(default_kind), default_target) {
            Ok(None) => {}
            Err(_) => result.invalid += 1,
            Ok(Some(rule)) => {
                if !keys.insert(match_key(&rule)) {
                    result.duplicates += 1;
                } else if existing.len() + result.rules.len() == MAX_RULES {
                    result.over_limit += 1;
                } else {
                    result.rules.push(rule);
                }
            }
        }
    }
    Ok(result)
}

pub fn import_rules(text: &str) -> Result<Vec<RoutingRule>, &'static str> {
    if text.len() > 65536 {
        return Err(INVALID);
    }
    let mut rules = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(rule) = parse_line(line, None, RuleTarget::Direct)? {
            if rules.len() >= MAX_RULES {
                return Err(INVALID);
            }
            rules.push(rule);
        }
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

fn parse_line(
    line: &str,
    default_kind: Option<RuleKind>,
    default_target: RuleTarget,
) -> Result<Option<RoutingRule>, &'static str> {
    let (enabled, line) = if let Some(row) = line.strip_prefix("# moth-disabled ") {
        (false, row)
    } else if line.is_empty() || line.starts_with('#') {
        return Ok(None);
    } else {
        (true, line)
    };
    let (body, name) = line.split_once(" #").unwrap_or((line, ""));
    let mut words = body.split_whitespace();
    let first = words.next().ok_or(INVALID)?;
    let target = match words.next() {
        None => default_target,
        Some("proxy") => RuleTarget::Proxy,
        Some("direct") => RuleTarget::Direct,
        Some("block") => RuleTarget::Block,
        _ => return Err(INVALID),
    };
    if words.next().is_some() {
        return Err(INVALID);
    }
    let (kind, raw) = match first.split_once(':') {
        Some(("domain", v)) => (RuleKind::Domain, v),
        Some(("suffix" | "domain_suffix" | "domain-suffix", v)) => (RuleKind::Suffix, v),
        Some(("keyword" | "domain_keyword" | "domain-keyword", v)) => (RuleKind::Keyword, v),
        Some(("ip" | "ip_cidr" | "ip-cidr" | "cidr", v)) => (RuleKind::Cidr, v),
        _ if default_kind.is_none() && (first.contains('/') || first.parse::<IpAddr>().is_ok()) => {
            (RuleKind::Cidr, first)
        }
        _ => (default_kind.unwrap_or(RuleKind::Suffix), first),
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
    let rule = RoutingRule {
        id: Uuid::new_v4(),
        name: name.trim().into(),
        enabled,
        kind,
        value,
        target,
    };
    let settings = ConnectionSettings {
        rules: vec![rule],
        ..Default::default()
    };
    settings.validate().map_err(|_| INVALID)?;
    Ok(settings.rules.into_iter().next())
}
#[test]
fn preview_routes_keeps_counts_and_never_activates_disabled_rows() {
    let existing = import_rules("ip:192.0.2.0/24 block").unwrap();
    let result = preview_rules(
        "# text\nEXAMPLE.org\n# moth-disabled suffix:legacy.invalid direct # Disabled\nexample.ORG proxy\nhttps://bad.invalid\nip:192.0.2.17/24 proxy",
        &existing, RuleKind::Suffix, RuleTarget::Proxy,
    ).unwrap();
    assert_eq!(result.rules.len(), 2);
    assert_eq!(result.rules[0].value, "example.org");
    assert!(result.rules[0].target == RuleTarget::Proxy);
    assert!(!result.rules[1].enabled);
    assert_eq!(result.invalid, 1);
    assert_eq!(result.duplicates, 2);
    assert_eq!(result.over_limit, 0);
    let at_capacity = vec![existing[0].clone(); 128];
    let overflow = preview_rules(
        "new.invalid",
        &at_capacity,
        RuleKind::Suffix,
        RuleTarget::Proxy,
    )
    .unwrap();
    assert!(overflow.rules.is_empty());
    assert_eq!(overflow.over_limit, 1);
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
