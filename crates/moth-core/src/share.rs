use crate::{Profile, Protocol, Tls, Transport};
use url::Url;

// Android 1.0.4 ShareLinks.kt (Bu11t0N/Moth, GPL-3.0) encodes each field
// separately. Url::set_username and set_fragment leave literal '%' intact.
pub(crate) fn component(value: &str) -> String {
    use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
    const SET: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'~');
    utf8_percent_encode(value, SET).to_string()
}

/// Secret transport to the service or native export, never exposed to the webview or logs.
/// Re-import before sending to prevent invalid persisted models crossing the boundary.
pub fn share_link(profile: &Profile) -> Result<String, &'static str> {
    let link = encode(profile)?;
    let parsed = crate::import::parse(&link)?;
    if !profile.same_server(&parsed) || profile.name != parsed.name {
        return Err("Параметры профиля нельзя перенести без потери");
    }
    Ok(link)
}

fn encode(profile: &Profile) -> Result<String, &'static str> {
    if matches!(profile.protocol, Protocol::WireGuard | Protocol::AmneziaWg) {
        return crate::wireguard::share(profile);
    }
    if profile.protocol.uses_sing_box() {
        return crate::native_protocols::share(profile);
    }
    if profile.options.native.is_some() {
        return Err("Параметры не соответствуют протоколу");
    }
    if !matches!(profile.protocol, Protocol::Vless | Protocol::Trojan) {
        return crate::extra_protocols::share(profile);
    }
    let scheme = match profile.protocol {
        Protocol::Vless => "vless",
        Protocol::Trojan => "trojan",
        _ => unreachable!(),
    };
    let mut url =
        Url::parse(&format!("{scheme}://placeholder:443")).map_err(|_| "Некорректный профиль")?;
    let host = if profile.host.contains(':') {
        format!("[{}]", profile.host)
    } else {
        profile.host.clone()
    };
    url.set_host(Some(&host))
        .map_err(|_| "Некорректный адрес сервера")?;
    url.set_port(Some(profile.port))
        .map_err(|_| "Некорректный порт")?;
    url.set_username(&component(&profile.credential))
        .map_err(|_| "Некорректные данные доступа")?;
    url.set_fragment(Some(&component(&profile.name)));
    {
        let mut query = url.query_pairs_mut();
        match &profile.tls {
            Tls::None => {
                query.append_pair("security", "none");
            }
            Tls::Tls {
                server_name,
                fingerprint,
                alpn,
            } => {
                query
                    .append_pair("security", "tls")
                    .append_pair("sni", server_name);
                if let Some(fp) = fingerprint {
                    query.append_pair("fp", fp);
                }
                if !alpn.is_empty() {
                    query.append_pair("alpn", &alpn.join(","));
                }
            }
            Tls::Reality {
                server_name,
                fingerprint,
                public_key,
                short_id,
                spider_x,
            } => {
                query
                    .append_pair("security", "reality")
                    .append_pair("sni", server_name)
                    .append_pair("fp", fingerprint)
                    .append_pair("pbk", public_key)
                    .append_pair("sid", short_id);
                if let Some(path) = spider_x {
                    query.append_pair("spx", path);
                }
            }
        }
        match &profile.transport {
            Transport::Tcp => {
                query.append_pair("type", "tcp");
            }
            Transport::Ws { path, host, .. } | Transport::HttpUpgrade { path, host } => {
                if let Transport::Ws {
                    heartbeat: Some(seconds),
                    ..
                } = profile.transport
                {
                    query.append_pair("heartbeatPeriod", &seconds.to_string());
                }
                let kind = if matches!(profile.transport, Transport::Ws { .. }) {
                    "ws"
                } else {
                    "httpupgrade"
                };
                query.append_pair("type", kind).append_pair("path", path);
                if let Some(host) = host {
                    query.append_pair("host", host);
                }
            }
            Transport::Grpc {
                service_name,
                authority,
                multi_mode,
            } => {
                query
                    .append_pair("type", "grpc")
                    .append_pair("serviceName", service_name);
                if let Some(value) = authority {
                    query.append_pair("authority", value);
                }
                if *multi_mode {
                    query.append_pair("mode", "multi");
                }
            }
            Transport::Xhttp { path, host, mode } => {
                query
                    .append_pair("type", "xhttp")
                    .append_pair("path", path)
                    .append_pair("mode", mode);
                if let Some(host) = host {
                    query.append_pair("host", host);
                }
            }
        }
        if let Some(flow) = &profile.flow {
            query.append_pair("flow", flow);
        }
    }
    Ok(url.to_string().replace('+', "%20"))
}
