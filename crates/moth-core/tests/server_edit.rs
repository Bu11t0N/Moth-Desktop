//! Synthetic variants of Bu11t0N/Moth 1.0.4 Beta3Test.kt and ShareLinks.kt, GPL-3.0.
use moth_core::{import_links, share_link, Library, ServerChange};
use serde_json::{json, Value};

fn personal() -> Library {
    let mut library = Library::default();
    library.add(
        import_links(
            "trojan://fake-credential@example.test:443?security=tls&type=ws&path=%2Fhidden#A",
        )
        .unwrap(),
    );
    library
}

#[test]
fn edit_keeps_private_fields_and_identity_and_validates_replacements() {
    let mut library = personal();
    let id = library.selected.unwrap();
    library.favorites.push(id);
    let original = library.profiles[0].edit_template().unwrap();
    assert!(!original.contains("fake-credential") && !original.contains("hidden"));
    let mut doc: Value = serde_json::from_str(&original).unwrap();
    doc["port"] = json!(8443);
    doc["security"]["alpn"] = json!(["h2", "http/1.1"]);
    library
        .change_server(id, ServerChange::Edit(&doc.to_string()))
        .unwrap();
    assert_eq!(library.profiles[0].port, 8443);
    assert_eq!(library.selected, Some(id));
    assert_eq!(library.favorites, vec![id]);
    assert!(share_link(&library.profiles[0])
        .unwrap()
        .contains("%2Fhidden"));
    doc["transport"]["newPath"] = json!("/new");
    library
        .change_server(id, ServerChange::Edit(&doc.to_string()))
        .unwrap();
    assert!(share_link(&library.profiles[0]).unwrap().contains("%2Fnew"));
    library
        .change_server(id, ServerChange::Rename("Новый #1 + 100%"))
        .unwrap();
    assert_eq!(library.profiles[0].name, "Новый #1 + 100%");
    library.validate().unwrap();
}

#[test]
fn unsafe_fields_rejected_without_mutating_the_profile() {
    let mut library = personal();
    let initial = library.profiles[0].clone();
    let original = initial.edit_template().unwrap();
    for (field, invalid) in [
        ("name", json!("\u{0000}")),
        ("host", json!("example.test/other")),
        ("host", json!("other@example.test")),
        ("port", json!(0)),
        ("port", json!("443")),
        ("port", json!(65536)),
        ("inbounds", json!([])),
        ("credential", json!("replacement")),
        ("security", json!({"kind":"none"})),
        (
            "security",
            json!({"kind":"tls","sni":"example.test","alpn":[],"insecure":true}),
        ),
        ("transport", json!({"kind":"ws","newPath":"/x\n"})),
        ("transport", json!({"kind":"ws","command":"not-a-command"})),
    ] {
        let mut doc: Value = serde_json::from_str(&original).unwrap();
        doc[field] = invalid;
        assert!(library
            .change_server(initial.id, ServerChange::Edit(&doc.to_string()))
            .is_err());
    }
    for text in [
        original.replacen('{', "{\"port\":443,", 1),
        "x".repeat(16385),
    ] {
        assert!(library
            .change_server(initial.id, ServerChange::Duplicate(&text))
            .is_err());
    }
    assert!(library.profiles == [initial]);
}

#[test]
fn managed_copy_is_a_distinct_personal_profile() {
    let mut library = personal();
    let id = library.selected.unwrap();
    library.archived.push(id);
    let original = library.profiles[0].edit_template().unwrap();
    assert!(library
        .change_server(id, ServerChange::Rename("Wrong"))
        .is_err());
    assert!(library
        .change_server(id, ServerChange::Edit(&original))
        .is_err());
    library
        .change_server(id, ServerChange::Duplicate(&original))
        .unwrap();
    let new_id = library.profiles[1].id;
    assert_ne!(id, new_id);
    assert_eq!(library.selected, Some(id));
    assert!(!library.archived.contains(&new_id));
    assert!(library.profiles[0].same_server(&library.profiles[1]));
    library
        .change_server(new_id, ServerChange::Rename("Local"))
        .unwrap();
    library.remove(id);
    assert_eq!(library.profiles[0].name, "Local");
    library.validate().unwrap();
}

#[test]
fn android_style_links_roundtrip_without_reinterpreting_percent_escapes() {
    for link in [
        "vless://00000000-0000-4000-8000-000000000001@[2001:db8::1]:443?type=ws&security=tls&sni=front.example.test&path=%2Ftest%20path&alpn=h2%2Chttp%2F1.1#Name%20A",
        "trojan://a%2520%2Bb%25@example.test:443?type=grpc&serviceName=svc#Name%23%2B%2520",
        "ss://YWVzLTEyOC1nY206cHc@example.test:8388#SS",
        "hy2://a%2520%2Bb@example.test:443?obfs=salamander&obfs-password=x%20y%2Bz#Hy2",
        "tuic://00000000-0000-4000-8000-000000000001:pw@example.test:443?congestion_control=bbr&udp_relay_mode=native#Tuic",
        "anytls://a%25@example.test:443?sni=front.example.test&fp=chrome#Name%25",
        "socks5://user%25:pw%25@example.test:1080#Socks",
        "https://user%25:pw%25@example.test:8443#Proxy",
    ] {
        let p = import_links(link).unwrap().remove(0);
        let encoded = share_link(&p).unwrap();
        assert!(!encoded.contains('+'));
        let result = import_links(&encoded).unwrap().remove(0);
        assert!(p.same_server(&result));
        assert_eq!(p.name,result.name);
    }
}
