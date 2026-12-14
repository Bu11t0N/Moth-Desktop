use moth_core::{dns_server, sing_box_tun_policy, ConnectionSettings, LocalBridge};
use serde_json::{json, Value};
use uuid::Uuid;

#[test]
fn older_settings_keep_wire_defaults_and_can_opt_in_to_separate_checks() {
    let old = json!({"healthUrl":"https://custom.invalid/health","healthIntervalSeconds":900});
    let settings: ConnectionSettings = serde_json::from_value(old.clone()).unwrap();
    assert!(settings.validate().is_ok());
    let saved = serde_json::to_value(settings).unwrap();
    for key in [
        "healthTimeoutMs",
        "probeUrl",
        "probeMode",
        "probeTimeoutMs",
        "probeParallel",
        "autoSelectReuseMinutes",
    ] {
        assert!(saved.get(key).is_none());
    }
    let chosen = json!({
        "healthTimeoutMs":1000, "healthIntervalSeconds":900, "probeTimeoutMs":500,
        "probeUrl":"https://probe.invalid/health", "probeMode":"latency",
        "probeParallel":4,"autoSelectReuseMinutes":15
    });
    let config: ConnectionSettings = serde_json::from_value(chosen.clone()).unwrap();
    assert!(config.validate().is_ok());
    let saved = serde_json::to_value(config).unwrap();
    for (key, value) in chosen.as_object().unwrap() {
        assert_eq!(&saved[key], value);
    }
    for bad in [
        json!({"healthTimeoutMs":60100}),
        json!({"healthTimeoutMs":999}),
        json!({"probeTimeoutMs":499}),
        json!({"probeTimeoutMs":30001}),
        json!({"probeUrl":"http://probe.invalid/"}),
        json!({"probeUrl":"https://example.invalid/?p=a"}),
        json!({"probeParallel":0}),
        json!({"probeParallel":5}),
        json!({"autoSelectReuseMinutes":12}),
    ] {
        let config: ConnectionSettings = serde_json::from_value(bad).unwrap();
        assert!(config.validate().is_err());
    }
}

#[test]
fn encrypted_dns_and_bootstrap_stay_behind_the_tunnel() {
    assert_eq!(
        dns_server("tls://dns.invalid").unwrap(),
        json!({"type":"tls","server":"dns.invalid","server_port":853,
        "tls":{"enabled":true,"server_name":"dns.invalid"},"domain_resolver":"bootstrap"})
    );
    for bad in [
        "tls://dns.invalid/path",
        "tls://id@dns.invalid",
        "tls://1.1.1.1:0",
        "tls://dns.invalid?token=1",
    ] {
        assert!(dns_server(bad).is_err());
    }
    let settings: ConnectionSettings = serde_json::from_value(json!({
        "dns":"tls://dns.invalid:8853", "bootstrapDns":"tls://1.1.1.1"
    }))
    .unwrap();
    let config = sing_box_tun_policy(&fixture(), &settings).unwrap();
    assert_eq!(config["dns"]["servers"][0]["server_port"], 8853);
    for dns in config["dns"]["servers"].as_array().unwrap() {
        assert_eq!(dns["detour"], "proxy");
        assert!(dns["tls"].get("insecure").is_none());
    }
}

fn fixture() -> LocalBridge {
    LocalBridge {
        port: 11441,
        credential: Uuid::nil(),
    }
}

#[test]
fn only_selected_sends_unknown_processes_through_vpn() {
    for paths in [json!([]), json!(["/opt/example/app"])] {
        let settings: ConnectionSettings = serde_json::from_value(json!({
            "splitApps":paths, "splitMode":"only", "ipv6":false, "mtu":1280
        }))
        .unwrap();
        let config = sing_box_tun_policy(&fixture(), &settings).unwrap();
        assert_eq!(config["inbounds"][0]["mtu"], 1280);
        assert!(config["inbounds"][0]["strict_route"].as_bool().unwrap());
        assert_eq!(config["route"]["final"], "proxy");
        let rules = config["route"]["rules"].as_array().unwrap();
        assert_eq!(rules[3], json!({"ip_version":6,"action":"reject"}));
        if paths.as_array().unwrap().is_empty() {
            assert_eq!(rules.len(), 4);
        } else {
            assert_eq!(rules[4].get("type").unwrap_or(&Value::Null), "logical");
            assert_eq!(rules[4]["mode"], "and");
            assert_eq!(rules[4]["rules"][0]["process_path_regex"], json!([".+"]));
            assert_eq!(rules[4]["rules"][1]["process_path"], paths);
            assert_eq!(rules[4]["rules"][1]["invert"], true);
            assert_eq!(rules[4]["outbound"], "direct");
        }
    }
}
