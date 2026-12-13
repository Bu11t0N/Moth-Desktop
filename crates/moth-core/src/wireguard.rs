//! URI conventions from Android Moth 1.0.4 ProxyProtocols.kt and AmneziaWg.kt
//! (Bu11t0N/Moth, GPL-3.0). One userspace peer. Never run wg-quick hooks.
use crate::{share::component, Profile, Protocol, ProxyOptions, Tls, Transport};
use base64::{
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
    Engine,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, net::IpAddr};
use url::Url;
use uuid::Uuid;
type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Некорректные параметры WireGuard";
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Peer {
    public: String,
    psk: Option<String>,
    addresses: Vec<String>,
    reserved: Option<[u8; 3]>,
    mtu: u16,
    noise: Option<(u8, u16, u16)>,
}
fn key(raw: &str) -> Result<String> {
    let bytes = [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD]
        .iter()
        .find_map(|e| e.decode(raw).ok())
        .ok_or(INVALID)?;
    if bytes.len() != 32 || bytes.iter().all(|b| *b == 0) {
        return Err(INVALID);
    }
    Ok(STANDARD.encode(bytes))
}
fn decode(s: &str) -> Result<String> {
    percent_encoding::percent_decode_str(s)
        .decode_utf8()
        .map(|s| s.into_owned())
        .map_err(|_| INVALID)
}
fn address(raw: &str) -> Result<String> {
    let (ip, prefix) = raw
        .trim()
        .split_once('/')
        .map_or((raw.trim(), None), |(ip, n)| (ip, Some(n)));
    let ip: IpAddr = ip.parse().map_err(|_| INVALID)?;
    let bits = if ip.is_ipv4() { 32u8 } else { 128u8 };
    let n = prefix
        .map(str::parse::<u8>)
        .transpose()
        .map_err(|_| INVALID)?
        .unwrap_or(bits);
    if n > bits || ip.is_multicast() || ip.is_unspecified() {
        return Err(INVALID);
    }
    Ok(format!("{ip}/{n}"))
}
pub(crate) fn parse(line: &str) -> Result<Profile> {
    let u = Url::parse(line).map_err(|_| INVALID)?;
    if !matches!(u.path(), "" | "/") || u.password().is_some() {
        return Err(INVALID);
    }
    let host = u
        .host_str()
        .ok_or(INVALID)?
        .trim_matches(['[', ']'])
        .to_owned();
    if host.is_empty()
        || host.len() > 253
        || (host.parse::<IpAddr>().is_err()
            && !host
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c)))
    {
        return Err(INVALID);
    }
    let port = u.port().unwrap_or(51820);
    if port == 0 {
        return Err(INVALID);
    }
    let name = decode(u.fragment().filter(|s| !s.is_empty()).unwrap_or(&host))?;
    if name.chars().count() > 160 || name.chars().any(char::is_control) {
        return Err(INVALID);
    }
    let mut params = BTreeMap::new();
    if !u.username().is_empty() {
        params.insert("privatekey".to_string(), decode(u.username())?);
    }
    for field in u.query().ok_or(INVALID)?.split('&') {
        let (k, v) = field.split_once('=').ok_or(INVALID)?;
        let k = k.to_ascii_lowercase();
        let k = match k.as_str() {
            "private_key" | "pk" => "privatekey",
            "public_key" | "peer_pk" | "peer_public_key" | "peerpublickey" => "publickey",
            "pre_shared_key" | "psk" => "presharedkey",
            "ip" | "local_address" | "localaddress" => "address",
            other => other,
        };
        if params.insert(k.to_owned(), decode(v)?).is_some() {
            return Err(INVALID);
        }
    }
    let credential = key(&params.remove("privatekey").ok_or(INVALID)?)?;
    let public = key(&params.remove("publickey").ok_or(INVALID)?)?;
    let psk = params.remove("presharedkey").map(|s| key(&s)).transpose()?;
    let addresses = params
        .remove("address")
        .ok_or(INVALID)?
        .split(',')
        .map(address)
        .collect::<Result<Vec<_>>>()?;
    let mtu = params
        .remove("mtu")
        .map(|s| s.parse::<u16>())
        .transpose()
        .map_err(|_| INVALID)?
        .unwrap_or(1280);
    if addresses.len() > 4 || !(1280..=1500).contains(&mtu) {
        return Err(INVALID);
    }
    let reserved = if let Some(v) = params.remove("reserved") {
        Some(
            v.split(',')
                .map(str::parse::<u8>)
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(|_| INVALID)?
                .try_into()
                .map_err(|_| INVALID)?,
        )
    } else {
        None
    };
    let noise = if params.is_empty() {
        None
    } else {
        for n in 1..=4 {
            if params.remove(&format!("s{n}")).is_some_and(|s| s != "0")
                || params
                    .remove(&format!("h{n}"))
                    .is_some_and(|s| s != n.to_string() && s != format!("{n}-{n}"))
            {
                return Err("Для этих S1–S4 или H1–H4 нужен отдельный движок AmneziaWG");
            }
        }
        let count = params
            .remove("jc")
            .and_then(|v| v.parse::<u8>().ok())
            .ok_or(INVALID)?;
        let min = params
            .remove("jmin")
            .and_then(|v| v.parse::<u16>().ok())
            .ok_or(INVALID)?;
        let max = params
            .remove("jmax")
            .map(|s| s.parse::<u16>())
            .transpose()
            .map_err(|_| INVALID)?
            .unwrap_or(min);
        if !(1..=128).contains(&count) || !(1..=1280).contains(&min) || !(min..=1280).contains(&max)
        {
            return Err(INVALID);
        }
        if !params.is_empty() {
            return Err("Параметр WireGuard или AmneziaWG не поддерживается");
        }
        Some((count, min, max))
    };
    let protocol = if noise.is_some() {
        Protocol::AmneziaWg
    } else {
        Protocol::WireGuard
    };
    let peer = Peer {
        public,
        psk,
        addresses,
        reserved,
        mtu,
        noise,
    };
    Ok(Profile {
        id: Uuid::new_v4(),
        name,
        host,
        port,
        protocol,
        credential,
        tls: Tls::None,
        transport: Transport::Tcp,
        flow: None,
        options: ProxyOptions {
            peer: Some(peer),
            ..Default::default()
        },
    })
}
fn endpoint(p: &Profile) -> String {
    if p.host.contains(':') {
        format!("[{}]:{}", p.host, p.port)
    } else {
        format!("{}:{}", p.host, p.port)
    }
}
pub(crate) fn share(p: &Profile) -> Result<String> {
    let peer = p.options.peer.as_ref().ok_or(INVALID)?;
    let mut uri = format!(
        "wireguard://{}@{}?publickey={}&address={}&mtu={}",
        component(&p.credential),
        endpoint(p),
        component(&peer.public),
        component(&peer.addresses.join(",")),
        peer.mtu
    );
    if let Some(psk) = &peer.psk {
        uri += &format!("&presharedkey={}", component(psk));
    }
    if let Some([a, b, c]) = peer.reserved {
        uri += &format!("&reserved={a},{b},{c}");
    }
    if let Some((jc, min, max)) = peer.noise {
        uri += &format!("&jc={jc}&jmin={min}&jmax={max}");
    }
    Ok(format!("{uri}#{}", component(&p.name)))
}
pub(crate) fn config(p: &Profile) -> Value {
    let Some(peer) = &p.options.peer else {
        return Value::Null;
    };
    let mut settings = json!({"secretKey":p.credential,"address":peer.addresses,"mtu":peer.mtu,"noKernelTun":true,
        "peers":[{"publicKey":peer.public,"endpoint":endpoint(p),"allowedIPs":["0.0.0.0/0","::/0"]}]});
    if let Some(key) = &peer.psk {
        settings["peers"][0]["preSharedKey"] = json!(key);
    }
    if let Some(r) = peer.reserved {
        settings["reserved"] = json!(r);
    }
    let mut stream = json!({});
    if let Some((count, min, max)) = peer.noise {
        let range = if min == max {
            min.to_string()
        } else {
            format!("{min}-{max}")
        };
        let noise = vec![json!({"rand":range}); usize::from(count)];
        stream["finalmask"] =
            json!({"udp":[{"type":"noise","settings":{"reset":"120","noise":noise}}]});
    }
    json!({"log":{"loglevel":"none"},"outbounds":[{"tag":"proxy","protocol":"wireguard","settings":settings,"streamSettings":stream}]})
}
pub(crate) fn conf(text: &str) -> Result<Profile> {
    if text.len() > 16384 {
        return Err(INVALID);
    }
    let mut section = 0;
    let mut query = vec![];
    let mut server = None;
    let mut full = false;
    for line in text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        match line {
            "[Interface]" if section == 0 => {
                section = 1;
                continue;
            }
            "[Peer]" if section == 1 => {
                section = 2;
                continue;
            }
            _ => {}
        }
        let (field, value) = line.split_once('=').ok_or(INVALID)?;
        let field = field.trim().to_ascii_lowercase();
        let value = value.trim();
        match (section, field.as_str()) {
            (
                1,
                "privatekey" | "address" | "mtu" | "jc" | "jmin" | "jmax" | "s1" | "s2" | "s3"
                | "s4" | "h1" | "h2" | "h3" | "h4",
            )
            | (2, "publickey" | "presharedkey" | "reserved") => {
                query.push(format!("{field}={}", component(value)))
            }
            (2, "endpoint")
                if server.is_none()
                    && !value.contains(['@', '/', '?', '#', '%', '\\'])
                    && value
                        .rsplit_once(':')
                        .is_some_and(|(_, port)| port.parse::<u16>().is_ok()) =>
            {
                server = Some(value)
            }
            (2, "allowedips")
                if !full
                    && matches!(
                        value.replace(' ', "").as_str(),
                        "0.0.0.0/0,::/0" | "::/0,0.0.0.0/0"
                    ) =>
            {
                full = true
            }
            _ => return Err("Нужен один peer без скриптов, DNS и дополнительных параметров"),
        }
    }
    if !full {
        return Err("Нужны полные маршруты WireGuard для IPv4 и IPv6");
    }
    parse(&format!(
        "wg://{}?{}",
        server.ok_or(INVALID)?,
        query.join("&")
    ))
}
