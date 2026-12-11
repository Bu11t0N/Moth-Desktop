use moth_core::{import_links, inspect_clash_policy};
use serde_json::{json, Value};

fn sing() -> Value {
    json!({
        "dns": {"servers": ["1.1.1.1"]},
        "route": {"rules": [{"protocol": "dns", "action": "hijack-dns"}]},
        "outbounds": [{"type":"socks","tag":"Demo","server":"127.0.0.1","server_port":1080}]
    })
}
fn xray() -> Value {
    json!({
        "dns":{"servers":["1.1.1.1"]},
        "routing":{"domainStrategy":"AsIs","rules":[]},
        "outbounds":[{"protocol":"socks","tag":"Demo","settings":{"servers":[{"address":"127.0.0.1","port":1080}]}}]
    })
}

#[test]
fn engine_json_with_dns_or_nested_rules_preserves_supported_outbounds() {
    for document in [sing(), xray(), json!([sing(), xray()])] {
        for input in [
            document.to_string(),
            serde_json::to_string_pretty(&document).unwrap(),
        ] {
            assert!(
                inspect_clash_policy(&input).unwrap().is_none(),
                "not a Clash policy"
            );
            let nodes = import_links(&input).unwrap();
            assert!(nodes
                .iter()
                .all(|n| n.host == "127.0.0.1" && n.port == 1080 && n.name == "Demo"));
            assert_eq!(nodes.len(), if document.is_array() { 2 } else { 1 });
        }
    }
}

#[test]
fn ordinary_json_keeps_its_own_byte_limit() {
    let mut document = sing();
    document["log"] = json!({"output": "x".repeat(195 * 1024)});
    let text = document.to_string();
    assert!(inspect_clash_policy(&text).unwrap().is_none());
    assert_eq!(import_links(&text).unwrap().len(), 1);
    let oversize = format!("{} ", "x".repeat(2 * 1024 * 1024));
    assert!(import_links(&oversize).is_err());
    let large_policy = format!(
        "proxies: []\nrules: [MATCH,DIRECT]\n#{}",
        "x".repeat(195 * 1024)
    );
    assert!(inspect_clash_policy(&large_policy).is_err());
}

#[test]
fn ambiguous_documents_do_not_silently_discard_clash_policy() {
    let mut mixed = sing();
    mixed["proxy-groups"] = json!([{"name":"Mixed","type":"select","proxies":["Demo"]}]);
    for input in [
        mixed.clone(),
        json!([mixed]),
        json!([{"proxies":[{"name":"Demo","type":"socks5","server":"127.0.0.1","port":1080}],"rules":["MATCH,DIRECT"]}]),
    ] {
        assert!(import_links(&input.to_string()).is_err());
    }
    let malformed = r#"{"outbounds": [{"type": "socks"}], "dns": {"servers": []}"#;
    assert!(import_links(malformed).is_err());
}
