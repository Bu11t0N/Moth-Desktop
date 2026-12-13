//! User-pasted client links. Format reference: Moth Android 1.0.4
//! (GPL-3.0-or-later), core/DeepLinks.kt at 554ff62. No OS dispatch or I/O.
//! An import is either a list of supported server URIs or one HTTPS source;
//! wrapper parameters never supply permissions, an existing ID or a download.
use crate::{import, subscription_url, Library, Profile, SubscriptionInput};
use percent_encoding::percent_decode_str;
use serde::Serialize;
use std::collections::BTreeMap;
use uuid::Uuid;

const INVALID: &str = "Некорректная или неподдерживаемая ссылка импорта";
const MISMATCH: &str = "Параметры не соответствуют предпросмотру";
const HTTPS: &str = "Для ссылки импорта нужна HTTPS-подписка без логина и фрагмента";
const MAX_LINK: usize = 64 * 1024;

// No Debug or Serialize: both variants can contain secrets.
pub enum ClientLink {
    Subscription {
        url: String,
        origin: String,
        name: String,
    },
    Servers(Vec<Profile>),
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ClientLinkSummary {
    Subscription { origin: String, name: String },
    Servers { endpoints: Vec<String> },
}

impl ClientLink {
    pub fn summary(&self) -> ClientLinkSummary {
        match self {
            Self::Subscription { origin, name, .. } => ClientLinkSummary::Subscription {
                origin: origin.clone(),
                name: name.clone(),
            },
            Self::Servers(profiles) => ClientLinkSummary::Servers {
                endpoints: profiles
                    .iter()
                    .map(|p| {
                        let host = if p.host.contains(':') {
                            format!("[{}]", p.host)
                        } else {
                            p.host.clone()
                        };
                        format!("{} · {host}:{}", p.protocol.label(), p.port)
                    })
                    .collect(),
            },
        }
    }

    /// Apply to a candidate library. The caller saves only after validation.
    pub fn apply(
        &self,
        library: &mut Library,
        input: Option<SubscriptionInput>,
    ) -> Result<Option<Uuid>, &'static str> {
        match (self, input) {
            (Self::Subscription { url, .. }, Some(mut settings))
                if settings.id.is_none()
                    && settings.url.is_empty()
                    && !settings.allow_http
                    && (!settings.send_device_info || settings.send_hwid) =>
            {
                settings.url = url.clone();
                library.put_subscription(settings).map(Some)
            }
            (Self::Servers(profiles), None) => {
                library.add(profiles.clone());
                Ok(None)
            }
            _ => Err(MISMATCH),
        }
    }
}

fn decode(value: &str) -> Result<String, &'static str> {
    // Unlike HTML form encoding, a literal '+' here is data (including Base64).
    if !import::valid_escapes(value) {
        return Err(INVALID);
    }
    percent_decode_str(value)
        .decode_utf8()
        .map(|s| s.into_owned())
        .map_err(|_| INVALID)
}

fn source(url: &str, name: Option<&str>) -> Result<ClientLink, &'static str> {
    let (scheme, rest) = url.split_once("://").ok_or(HTTPS)?;
    let authority = rest.split(['/', '?', '#']).next().ok_or(HTTPS)?;
    if !scheme.eq_ignore_ascii_case("https")
        || authority.is_empty()
        || authority.contains('@')
        || !import::valid_escapes(url)
        || url.contains('\\')
        || url.chars().any(char::is_whitespace)
    {
        return Err(HTTPS);
    }
    let parsed = subscription_url(url, false).map_err(|_| HTTPS)?;
    let name = name
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(parsed.host_str().ok_or(HTTPS)?);
    // Keep an untrusted label separate from the canonical destination. Do not
    // echo an embedded URL, markup, bidi overrides or a query as a label.
    if name.chars().count() > 80
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        || name.contains(['<', '>', '/', '\\', '?', '#', '@', '&', '=', '%'])
    {
        return Err("Недопустимое название в ссылке импорта");
    }
    Ok(ClientLink::Subscription {
        url: url.into(),
        origin: parsed.origin().ascii_serialization(),
        name: name.into(),
    })
}

fn target(value: &str) -> Result<ClientLink, &'static str> {
    if value
        .split_once("://")
        .is_some_and(|(s, _)| s.eq_ignore_ascii_case("https"))
    {
        return source(value, None);
    }
    let decoded;
    let text = if value.contains("://") {
        value
    } else {
        decoded = import::decode_base64(value)?;
        &decoded
    };
    // Only URI lists here. Do not let a wrapped Base64 document skip the
    // separate policy preview, or turn a web source into an HTTP proxy.
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (scheme, _) = line.split_once("://").ok_or(INVALID)?;
        if !matches!(
            scheme.to_ascii_lowercase().as_str(),
            "vless"
                | "trojan"
                | "vmess"
                | "ss"
                | "socks"
                | "socks5"
                | "socks5h"
                | "hy2"
                | "hysteria2"
                | "tuic"
                | "anytls"
                | "wg"
                | "wireguard"
        ) {
            return Err(INVALID);
        }
    }
    import::parse_uri_list(text)
        .map(ClientLink::Servers)
        .map_err(|e| e.reason)
}

pub fn parse_client_link(raw: &str) -> Result<ClientLink, &'static str> {
    if raw.len() > MAX_LINK {
        return Err("Ссылка импорта больше 64 КБ");
    }
    let text = raw.trim().trim_start_matches('\u{feff}').trim();
    if text.chars().any(char::is_control) {
        return Err(INVALID);
    }
    let (scheme, rest) = text.split_once("://").ok_or(INVALID)?;
    let scheme = scheme.to_ascii_lowercase();
    if matches!(scheme.as_str(), "happ" | "hiddify") {
        let (action, body) = rest.split_once('/').ok_or(INVALID)?;
        if !matches!(
            (scheme.as_str(), action.to_ascii_lowercase().as_str()),
            ("happ", "add") | ("hiddify", "import")
        ) {
            return Err(INVALID);
        }
        let (before, fragment) = body
            .split_once('#')
            .map_or((body, None), |(b, f)| (b, Some(f)));
        // A path wrapper often embeds a raw URI. Its query and escapes are
        // part of the target; only decode a fully encoded target once.
        let value = if before.contains("://") {
            before.to_owned()
        } else {
            decode(before)?
        };
        if scheme == "hiddify"
            && value
                .split_once("://")
                .is_some_and(|(s, _)| s.eq_ignore_ascii_case("https"))
        {
            return source(&value, fragment.map(decode).transpose()?.as_deref());
        }
        return match fragment {
            Some(fragment) => target(&format!("{value}#{fragment}")),
            None => target(&value),
        };
    }

    let (rest, fragment) = rest
        .split_once('#')
        .map_or((rest, None), |(b, f)| (b, Some(f)));
    let (path, query) = rest.split_once('?').ok_or(INVALID)?;
    let mut args = BTreeMap::new();
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').ok_or(INVALID)?;
        let key = decode(key)?.to_ascii_lowercase();
        if !matches!(key.as_str(), "url" | "link" | "name")
            || args.insert(key, decode(value)?).is_some()
        {
            return Err(INVALID);
        }
    }
    let path = path.trim_end_matches('/').to_ascii_lowercase();
    match (scheme.as_str(), path.as_str()) {
        ("moth", "import-sub" | "add-sub" | "subscription")
        | ("v2rayng", "install-sub")
        | ("sing-box", "import-remote-profile") => {
            if args.contains_key("link")
                || fragment.is_some() && (scheme == "moth" || args.contains_key("name"))
            {
                return Err(INVALID);
            }
            let name = fragment
                .map(decode)
                .transpose()?
                .or_else(|| args.remove("name"));
            source(args.get("url").ok_or(INVALID)?, name.as_deref())
        }
        ("moth", "import") | ("v2rayng", "install-config")
            if args.len() == 1 && fragment.is_none() =>
        {
            let key = if scheme == "moth" { "link" } else { "url" };
            target(args.get(key).ok_or(INVALID)?)
        }
        _ => Err(INVALID),
    }
}
