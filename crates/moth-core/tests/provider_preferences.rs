use moth_core::{
    export_backup, import_links, merge_backup, read_backup, Library, ProviderMetadata,
    ProviderPreferences, Quota, SubscriptionDevice, SubscriptionInput,
};
use std::collections::BTreeMap;
use url::Url;

fn subscription() -> SubscriptionInput {
    SubscriptionInput {
        name: "Synthetic".into(),
        id: None,
        url: "https://provider.invalid/synthetic-source".into(),
        user_agent: String::new(),
        refresh_hours: 0,
        send_hwid: true,
        send_device_info: true,
        vpn_only: true,
        allow_http: false,
    }
}
fn preferences() -> ProviderPreferences {
    ProviderPreferences {
        custom_hwid: "synthetic-hwid-0001".into(),
        user_agent: "v2rayNG/2.3.11".into(),
        device: SubscriptionDevice {
            os: "Desktop".into(),
            os_version: String::new(),
            model: "Notebook".into(),
        },
        ..Default::default()
    }
}
#[test]
fn headers_respect_global_and_source_gates_and_prevent_stale_refresh() {
    let mut library = Library::default();
    let id = library.put_subscription(subscription()).unwrap();
    let defaults = SubscriptionDevice {
        os_version: "11".into(),
        ..Default::default()
    };
    library.set_provider_preferences(preferences()).unwrap();
    let identity = library.subscription_identity(defaults.clone());
    let original = Url::parse("https://provider.invalid/next").unwrap();
    let source = &library.subscriptions[0];
    let h = source.request_headers(&original, &identity).unwrap();
    assert_eq!(h["User-Agent"], "v2rayNG/2.3.11");
    assert_eq!(h["x-hwid"], "synthetic-hwid-0001");
    assert_eq!(h["x-device-os"], "Desktop");
    assert_eq!(h["x-ver-os"], "11");
    assert_eq!(h["x-device-model"], "Notebook");
    for url in [
        "https://other.invalid",
        "http://provider.invalid",
        "https://provider.invalid:1234",
    ] {
        let h = source
            .request_headers(&Url::parse(url).unwrap(), &identity)
            .unwrap();
        assert!(!h.keys().any(|name| name.starts_with("x-")));
    }
    assert!(library
        .apply_subscription(
            id,
            0,
            import_links("trojan://synthetic@host.invalid:443#A").unwrap(),
            Default::default(),
            1
        )
        .is_err());
    let mut edit = subscription();
    edit.id = Some(id);
    edit.user_agent = "custom-agent".into();
    edit.url.clear();
    library.put_subscription(edit.clone()).unwrap();
    let mut settings = preferences();
    settings.device_enabled = false;
    library.set_provider_preferences(settings.clone()).unwrap();
    let headers = |l: &Library| {
        l.subscriptions[0]
            .request_headers(&original, &l.subscription_identity(defaults.clone()))
            .unwrap()
    };
    let h = headers(&library);
    assert_eq!(h["User-Agent"], "custom-agent");
    assert!(h.contains_key("x-hwid") && !h.contains_key("x-device-os"));
    settings.hwid_enabled = false;
    library.set_provider_preferences(settings).unwrap();
    assert!(!headers(&library).contains_key("x-hwid"));
    edit.url = "https://new.invalid/token".into();
    assert!(library.put_subscription(edit.clone()).is_err());
    edit.send_hwid = false;
    edit.send_device_info = false;
    library.put_subscription(edit).unwrap();
    library.set_provider_preferences(preferences()).unwrap();
    assert!(!library.subscriptions[0]
        .request_headers(&Url::parse("https://new.invalid").unwrap(), &identity)
        .unwrap()
        .contains_key("x-hwid"));
}

#[test]
fn strict_values_and_legacy_storage() {
    for hwid in ["abc", "123456789@", "123456789\r\n", "неподдерживается"] {
        assert!(ProviderPreferences {
            custom_hwid: hwid.into(),
            ..Default::default()
        }
        .validate()
        .is_err());
    }
    assert!(ProviderPreferences {
        user_agent: "a\r\nx-header: y".into(),
        ..Default::default()
    }
    .validate()
    .is_err());
    for threshold in [1, 74, 96, 255] {
        assert!(ProviderPreferences {
            traffic_warning: threshold,
            ..Default::default()
        }
        .validate()
        .is_err());
    }
    let old = r#"{"profiles":[],"selected":null,"deviceId":"00000000-0000-4000-8000-000000000001","subscriptions":[{"id":"00000000-0000-4000-8000-000000000002","name":"Demo","url":"https://provider.invalid/","userAgent":"Moth/0.3.8","sendHwid":true}]}"#;
    let lib: Library = serde_json::from_str(old).unwrap();
    lib.validate().unwrap();
    let h = lib.subscriptions[0]
        .request_headers(
            &Url::parse("https://provider.invalid/").unwrap(),
            &lib.subscription_identity(Default::default()),
        )
        .unwrap();
    assert_eq!(h["x-hwid"], "00000000-0000-4000-8000-000000000001");
    assert_eq!(h["User-Agent"], "Moth/0.3.8");
    assert!(lib.subscriptions[0].history.is_empty());
    let mut legacy = serde_json::to_value(&lib).unwrap();
    legacy["subscriptions"][0]["lastSuccess"] = serde_json::json!(1_789_000_000_500u64);
    let repaired: Library = serde_json::from_value(legacy).unwrap();
    assert_eq!(repaired.subscriptions[0].last_success, Some(1_789_000_000));
}

#[test]
fn provider_metadata_does_not_expose_private_links_or_hwid() {
    let mut library = Library::default();
    library.put_subscription(subscription()).unwrap();
    library.set_provider_preferences(preferences()).unwrap();
    let p = ProviderMetadata::parse(
        &BTreeMap::from([
            ("announce".into(), "base64:SGVsbG8=".into()),
            (
                "support-url".into(),
                "https://support.invalid/private-token".into(),
            ),
            ("announce-url".into(), "javascript:alert(1)".into()),
            ("profile-logo".into(), "https://foreign.invalid/logo".into()),
            (
                "profile-web-page-url".into(),
                "https://user:pass@web.invalid".into(),
            ),
        ]),
        "#logo: https://provider.invalid/logo.png\n#announce: ignored",
        &subscription().url,
    );
    assert_eq!(p.announcement, "Hello");
    assert!(p.news.is_none() && p.website.is_none());
    assert_eq!(p.logo.as_deref(), Some("https://provider.invalid/logo.png"));
    assert!(p.support.is_some());
    library.subscriptions[0].quota.provider = p;
    let snapshot = serde_json::to_string(&(
        library.subscriptions[0].summary(),
        library.provider_preferences.summary(&Default::default()),
    ))
    .unwrap();
    for secret in [
        "private-token",
        "synthetic-source",
        "synthetic-hwid",
        "Hello",
    ] {
        assert!(!snapshot.contains(secret));
    }
    let saved = serde_json::to_string(&library).unwrap();
    let loaded: Library = serde_json::from_str(&saved).unwrap();
    assert_eq!(loaded.device_id, library.device_id);
    assert_eq!(
        loaded.provider_preferences.custom_hwid,
        preferences().custom_hwid
    );
    let backup = export_backup(&loaded, "synthetic-only").unwrap();
    let restored = read_backup(&backup, "synthetic-only").unwrap().library;
    assert!(restored.provider_preferences.custom_hwid.is_empty());
    assert!(restored.subscriptions[0].quota.provider.support.is_none());
    assert!(!restored.subscriptions[0].send_hwid);
    let merged = merge_backup(&loaded, restored, true).unwrap();
    assert_eq!(
        merged.provider_preferences.custom_hwid,
        preferences().custom_hwid
    );
}

#[test]
fn history_ignores_usage_and_tracks_secret_rotation_without_recording_keys() {
    let mut library = Library::default();
    let id = library.put_subscription(subscription()).unwrap();
    let first = "trojan://synthetic-old@a.invalid:443#A\ntrojan://synthetic-old@b.invalid:443#B";
    let next = "trojan://synthetic-new@a.invalid:443#A\ntrojan://synthetic-new@c.invalid:443#C";
    let refresh = |l: &mut Library, document: &str, meta: &str, at: u64| {
        l.apply_subscription(
            id,
            0,
            import_links(document).unwrap(),
            Quota::parse(meta),
            at,
        )
        .unwrap();
    };
    refresh(&mut library, first, "download=1; total=100", 100);
    refresh(&mut library, first, "download=5; total=100", 200);
    let source = &library.subscriptions[0];
    assert_eq!(source.last_success, Some(200));
    assert_eq!(source.summary().last_changed, Some(100));
    refresh(&mut library, next, "download=6; total=100", 300);
    let change = &library.subscriptions[0].history[0];
    assert_eq!(change.added, ["C"]);
    assert_eq!(change.changed, ["A"]);
    assert_eq!(change.removed, ["B"]);
    assert!(!change.metadata);
    let json = serde_json::to_string(change).unwrap();
    assert!(!json.contains("synthetic") && !json.contains("invalid"));
    for step in 1..=25 {
        refresh(&mut library, next, &format!("total={step}"), 300 + step);
    }
    assert_eq!(library.subscriptions[0].history.len(), 20);
    assert!(library.subscriptions[0].history[0].metadata);
}
