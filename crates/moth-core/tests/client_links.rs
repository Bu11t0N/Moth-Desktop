use base64::{engine::general_purpose::STANDARD, Engine};
use moth_core::{parse_client_link, ClientLink, Library, SubscriptionInput};
use serde_json::json;

fn input() -> SubscriptionInput {
    SubscriptionInput {
        id: None,
        name: "Reviewed name".into(),
        url: String::new(),
        send_hwid: false,
        send_device_info: false,
        user_agent: "Moth/fixture".into(),
        refresh_hours: 0,
        vpn_only: true,
        allow_http: false,
    }
}

#[test]
fn wrappers_keep_nested_queries_and_only_preview_the_origin_and_label() {
    let encoded = "https%3A%2F%2Fprovider.invalid%3A8443%2Fprivate%2Fa+b%252F%3Fx%3D%252B%26y%3D2";
    let url = "https://provider.invalid:8443/private/a+b%2F?x=%2B&y=2";
    let name = "Test+%D0%9C%D0%B8%D1%80";
    for link in [
        format!("moth://import-sub?url={encoded}&name={name}"),
        format!("MOTH://Add-Sub/?NAME={name}&URL={encoded}"),
        format!("moth://subscription?url={encoded}&name={name}"),
        format!("v2rayng://install-sub?url={encoded}#{name}"),
        format!("sing-box://import-remote-profile?url={encoded}#{name}"),
        format!("hiddify://import/{url}#{name}"),
        format!("hiddify://import/{encoded}#{name}"),
    ] {
        let link = parse_client_link(&link).unwrap();
        assert_eq!(
            serde_json::to_value(link.summary()).unwrap(),
            json!({"kind":"subscription","origin":"https://provider.invalid:8443","name":"Test+Мир"})
        );
        let mut library = Library::default();
        let id = link.apply(&mut library, Some(input())).unwrap().unwrap();
        let source = &library.subscriptions[0];
        assert_eq!(source.id, id);
        assert_eq!(source.name, "Reviewed name");
        assert_eq!(source.url, url);
        assert!(source.vpn_only && !source.send_hwid && !source.send_device_info);
        assert!(library.profiles.is_empty());
    }
}

#[test]
fn generic_actions_distinguish_https_from_credentials_and_never_implicitly_connect() {
    for wrapper in [
        "happ://add/https://a.invalid/s?key=a+b&part=%26",
        "v2rayng://install-config?url=https%3A%2F%2Fa.invalid%2Fs%3Fkey%3Da+b%26part%3D%2526",
        "moth://import?link=https%3A%2F%2Fa.invalid%2Fs%3Fkey%3Da+b%26part%3D%2526",
    ] {
        let link = parse_client_link(wrapper).unwrap();
        assert!(matches!(link, ClientLink::Subscription { .. }));
        let mut library = Library::default();
        link.apply(&mut library, Some(input())).unwrap();
        assert_eq!(
            library.subscriptions[0].url,
            "https://a.invalid/s?key=a+b&part=%26"
        );
    }
    let one = "trojan://synthetic-private@server.invalid:443#Demo";
    for wrapper in [
        format!("happ://add/{one}"),
        format!("hiddify://import/{one}"),
        "moth://import?link=trojan%3A%2F%2Fsynthetic-private%40server.invalid%3A443%23Demo".into(),
        format!("v2rayng://install-config?url={}", STANDARD.encode(one)),
    ] {
        let link = parse_client_link(&wrapper).unwrap();
        let preview = serde_json::to_value(link.summary()).unwrap();
        assert_eq!(
            preview,
            json!({"kind":"servers","endpoints":["Trojan · server.invalid:443"]})
        );
        let mut library = Library::default();
        assert_eq!(link.apply(&mut library, None).unwrap(), None);
        assert_eq!(library.profiles[0].name, "Demo");
        assert_eq!(library.profiles[0].credential, "synthetic-private");
        assert!(!library.settings.auto_connect);
        assert!(library.subscriptions.is_empty());
    }
}

#[test]
fn base64_is_a_strict_server_list_not_a_second_import_language() {
    let one = "trojan://synthetic@a.invalid:443";
    let two = "trojan://synthetic@b.invalid:443";
    let encoded = |s: &str| format!("moth://import?link={}", STANDARD.encode(s));
    let mut library = Library::default();
    parse_client_link(&encoded(&format!("{one}\n{two}\n{one}")))
        .unwrap()
        .apply(&mut library, None)
        .unwrap();
    assert_eq!(library.profiles.len(), 2);
    for invalid in [
        "https://a.invalid/token",
        "moth://import?link=...",
        "proxies: []",
        r#"{"outbounds":[{"type":"socks","tag":"Demo","server":"127.0.0.1","server_port":1080}]}"#,
        &format!("{one}\n{two}?allowInsecure=1"),
        &format!("{one}\nhttps://a.invalid/token"),
    ] {
        assert!(parse_client_link(&encoded(invalid)).is_err());
    }
}

#[test]
fn malformed_or_ambiguous_links_cannot_change_the_destination_or_print_secrets() {
    for raw in [
        "happ://add/https://a.invalid/%zzprivate",
        "moth://import-sub?url=http://provider.invalid/private",
        "moth://import-sub?url=https://a.invalid/private&name=%E2%80%AEname",
        "moth://import-sub?url=https://user:private@provider.invalid/",
        "moth://import-sub?url=https://@provider.invalid/private",
        "moth://import-sub?url=https://provider.invalid/%23private",
        "moth://import-sub?url=https://provider.invalid/&URL=https://other.invalid/private",
        "moth://import-sub?url=https://provider.invalid/?x=1&token=private",
        "moth://import-sub?url=https://provider.invalid/&sendHwid=1",
        "moth://import-sub?url=https://provider.invalid/private%0Ahttps://b.invalid/",
        "moth://import-sub?url=https://provider.invalid/%FFprivate",
        "moth://import-sub?url=https://provider.invalid/%private",
        "moth://import-sub?url=https:////provider.invalid/private",
        "moth://import?link=moth%3A%2F%2Fsubscription%3Furl%3Dhttps://a.invalid/private",
        "happ://add/https://provider.invalid\\@other.invalid/private",
        "happ://add/trojan://private@server.invalid:443?allowInsecure=1",
        "hiddify://import/https://provider.invalid/private#https://bad.invalid/private",
        "v2rayng://install-config?url=ssh://private@server.invalid:22",
        "sing-box://import-remote-profile?url=trojan://private@server.invalid:443",
        "other://import?link=private",
        &format!("happ://add/{}", "a".repeat(64 * 1024)),
    ] {
        let err = parse_client_link(raw).err().expect("expected rejection");
        assert!(!err.contains("private") && !err.contains("invalid"));
    }
}

#[test]
fn confirmation_cannot_replace_the_source_or_bypass_consent() {
    let link = "happ://add/https://a.invalid/synthetic";
    let mut library = Library::default();
    for settings in [
        None,
        Some(SubscriptionInput {
            url: "https://other.invalid/".into(),
            ..input()
        }),
        Some(SubscriptionInput {
            allow_http: true,
            ..input()
        }),
        Some(SubscriptionInput {
            id: Some(uuid::Uuid::new_v4()),
            ..input()
        }),
        Some(SubscriptionInput {
            send_device_info: true,
            ..input()
        }),
    ] {
        assert!(parse_client_link(link)
            .unwrap()
            .apply(&mut library, settings)
            .is_err());
        assert!(library.subscriptions.is_empty());
    }
    let save = |l: &mut Library| parse_client_link(link).unwrap().apply(l, Some(input()));
    save(&mut library).unwrap();
    assert!(save(&mut library).is_err());
    assert_eq!(library.subscriptions.len(), 1);
    assert!(
        parse_client_link("happ://add/trojan://secret@a.invalid:443")
            .unwrap()
            .apply(&mut library, Some(input()))
            .is_err()
    );
    assert!(library.profiles.is_empty());
}

#[test]
fn the_review_shows_the_actual_https_origin_including_ipv6_and_idn() {
    for (link, origin, expected_name) in [
        (
            "happ://add/https://[2001:db8::1]:8443/private",
            "https://[2001:db8::1]:8443",
            "[2001:db8::1]",
        ),
        (
            "\u{feff}hiddify://import/https://пример.рф/private#🇷🇺%20Тест",
            "https://xn--e1afmkfd.xn--p1ai",
            "🇷🇺 Тест",
        ),
    ] {
        let summary = serde_json::to_value(parse_client_link(link).unwrap().summary()).unwrap();
        assert_eq!(
            summary,
            json!({"kind":"subscription","origin":origin,"name":expected_name})
        );
    }
}
