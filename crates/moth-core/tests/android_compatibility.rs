//! Synthetic fixtures following Android Moth 1.0.4 (see THIRD_PARTY.md).
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use moth_core::{import_links, read_backup, share_link, xray_check_config};
use serde_json::{json, Value};

#[test]
fn explicit_mixed_lists_keep_valid_links_and_report_failures() {
    let text="# fixture\r\ntrojan://synthetic@first.invalid:443\nunsupported://SECRET\ntrojan://bad@bad.invalid:443?insecure=true\n\ntrojan://synthetic@second.invalid:443";
    for input in [
        text.to_owned(),
        STANDARD.encode(text),
        URL_SAFE_NO_PAD.encode(text),
    ] {
        assert!(import_links(&input).is_err());
        let list = moth_core::import_server_list(&input).unwrap();
        assert_eq!(
            list.profiles
                .iter()
                .map(|p| p.host.as_str())
                .collect::<Vec<_>>(),
            ["first.invalid", "second.invalid"]
        );
        assert_eq!(list.rejected, 2);
        let err = list.first_error.unwrap();
        assert_eq!(err.line, 3);
        assert!(!err.to_string().contains("SECRET"));
    }
}

#[test]
fn empty_lossy_or_oversized_lists_never_replace_a_library() {
    let valid = "trojan://synthetic@edge.invalid:443\n";
    for input in [
        "unsupported://SECRET".to_owned(),
        format!("{valid}rules:\n  - MATCH,DIRECT"),
        format!("{valid}{{\"outbounds\":[]}}"),
        format!("{valid}{}", "bad://a\n".repeat(2000)),
        valid.repeat(1001),
    ] {
        assert!(moth_core::import_server_list(&input).is_err());
    }
    let at_limit = format!("{valid}{}", "bad://a\n".repeat(1999));
    assert_eq!(
        moth_core::import_server_list(&at_limit).unwrap().rejected,
        1999
    );
}

#[test]
fn custom_probe_endpoint_validation_matches_saved_settings() {
    for (url, allowed) in [
        ("https://health.invalid/status", true),
        ("http://health.invalid/", false),
        ("https://id:password@health.invalid/", false),
        ("https://health.invalid/path?secret=1", false),
        ("https://health.invalid/#token", false),
        ("https://health.invalid/\n", false),
    ] {
        assert_eq!(moth_core::validate_health_url(url).is_ok(), allowed);
        let settings = moth_core::ConnectionSettings {
            health_url: url.into(),
            ..Default::default()
        };
        assert_eq!(settings.validate().is_ok(), allowed);
    }
}

const ID: &str = "c6b3a07a-8bf9-4a18-905b-ea41642633c3";

fn round_trip(input: &str) -> Value {
    let a = import_links(input).unwrap().remove(0);
    let b = import_links(&share_link(&a).unwrap()).unwrap().remove(0);
    assert!(a.same_server(&b));
    assert_eq!(a.name, b.name);
    let out = xray_check_config(&b);
    let c = import_links(&out.to_string()).unwrap().remove(0);
    assert!(a.same_server(&c));
    out["outbounds"][0]["streamSettings"].clone()
}

#[test]
fn xhttp_aliases_and_reality_path_survive_export() {
    let key = URL_SAFE_NO_PAD.encode([7; 32]);
    let stream = round_trip(&format!("vless://{ID}@edge.invalid:443?security=reality&serverName=tls.invalid&pbk={key}&sid=ab&spx=%2Fassets%3Fx%3Dy&type=splithttp&host=front.invalid&path=%2Fa+b&mode=packet-up"));
    assert_eq!(stream["xhttpSettings"]["path"], "/a+b");
    assert_eq!(stream["xhttpSettings"]["mode"], "packet-up");
    assert_eq!(stream["realitySettings"]["serverName"], "tls.invalid");
    assert_eq!(stream["realitySettings"]["spiderX"], "/assets?x=y");
}

fn xray(network: &str, key: &str, value: Value) -> String {
    json!({"tag":"Fixture","protocol":"trojan","settings":{"servers":[{"address":"edge.invalid","port":443,"password":"synthetic"}]},"streamSettings":{"network":network,key:value,"security":"tls","tlsSettings":{"serverName":"tls.invalid"}}}).to_string()
}

#[test]
fn xray_transport_options_survive_export() {
    for (network, key, options, want) in [
        (
            "grpc",
            "grpcSettings",
            json!({"serviceName":"svc","multiMode":true,"authority":"front.invalid"}),
            "grpcSettings",
        ),
        (
            "splithttp",
            "splithttpSettings",
            json!({"path":"/hop","mode":"auto","host":"front.invalid"}),
            "xhttpSettings",
        ),
        (
            "ws",
            "wsSettings",
            json!({"path":"/socket","heartbeatPeriod":35,"host":"front.invalid"}),
            "wsSettings",
        ),
    ] {
        let stream = round_trip(&xray(network, key, options.clone()));
        assert_eq!(stream[want], options);
    }
}

#[test]
fn vmess_xhttp_and_upgrade_survive_export() {
    for network in ["splithttp", "httpupgrade"] {
        let mut v = json!({"id":ID,"add":"edge.invalid","port":"443","net":network,"tls":"tls","host":"front.invalid","path":"/test"});
        let kind = if network == "splithttp" {
            v["mode"] = json!("stream-up");
            "xhttp"
        } else {
            "httpupgrade"
        };
        let stream = round_trip(&format!("vmess://{}", STANDARD.encode(v.to_string())));
        assert_eq!(stream["network"], kind);
        assert_eq!(stream[format!("{kind}Settings")]["path"], "/test");
        assert_eq!(stream[format!("{kind}Settings")]["host"], "front.invalid");
        if kind == "xhttp" {
            assert_eq!(stream["xhttpSettings"]["mode"], "stream-up");
        }
    }
}

#[test]
fn unsupported_or_ambiguous_values_stay_rejected() {
    for query in [
        "type=grpc&authority=x+y",
        "type=grpc&mode=unknown",
        "type=grpc&authority=bad%0dheader",
        "type=ws&heartbeatPeriod=3601",
        "type=ws&authority=a.invalid",
        "type=tcp&spx=%2F",
        "type=xhttp&extra=%7B%7D",
        "sni=a.invalid&serverName=b.invalid",
        "type=grpc&heartbeatPeriod=20",
    ] {
        assert!(import_links(&format!("trojan://synthetic@edge.invalid:443?{query}")).is_err());
    }
    for (network, key, value) in [
        (
            "ws",
            "wsSettings",
            json!({"host":"first.invalid","headers":{"Host":"second.invalid"}}),
        ),
        (
            "grpc",
            "grpcSettings",
            json!({"mode":"gun","multiMode":true}),
        ),
        (
            "grpc",
            "grpcSettings",
            json!({"authority":{"raw":"anything"}}),
        ),
        (
            "splithttp",
            "splithttpSettings",
            json!({"extra":{"downloadSettings":{}}}),
        ),
    ] {
        assert!(import_links(&xray(network, key, value)).is_err());
    }
}

#[test]
fn edited_android_profile_uses_current_outbound_or_fails_atomically() {
    let mut entry = json!({"id":"one","name":"Edited","link":"trojan://old@old.invalid:443","edited":true,"outbound":json!({"type":"trojan","server":"new.invalid","server_port":443,"password":"synthetic","tls":{"enabled":true}}).to_string()});
    let backup = |p: &Value| {
        json!({"format":"moth-backup","version":1,"encrypted":false,"payload":{"settings":{"favorites":["one"]},"subscriptions":{"selected":"one","profiles":[p]}}}).to_string()
    };
    let data = read_backup(&backup(&entry), "").unwrap().library;
    let profile = &data.profiles[0];
    assert_eq!(profile.host, "new.invalid");
    assert_eq!(data.selected, Some(profile.id));
    assert_eq!(data.favorites, [profile.id]);
    for invalid in [json!("not json"), json!("[]"), json!("false"), Value::Null] {
        entry["outbound"] = invalid;
        assert!(read_backup(&backup(&entry), "").is_err());
    }
    entry["edited"] = json!("true");
    assert!(read_backup(&backup(&entry), "").is_err());
    entry["edited"] = json!(false);
    assert_eq!(
        read_backup(&backup(&entry), "").unwrap().library.profiles[0].host,
        "old.invalid"
    );
}
