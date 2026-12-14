use super::*;
#[cfg(windows)]
#[test]
fn windows_process_paths_use_anchored_literal_case_insensitive_patterns() {
    assert_eq!(
        windows_process_pattern(r"C:\Windows/System32/curl.exe"),
        r"(?i)^C:\\Windows\\System32\\curl\.exe$"
    );
    assert_eq!(
        windows_process_pattern(r"\\?\C:\Apps\Client (1).exe"),
        r"(?i)^C:\\Apps\\Client \(1\)\.exe$"
    );
}
use tokio::io::AsyncReadExt;

fn engines() -> EngineSet {
    EngineSet::new(development_directory().unwrap())
}
fn fixture_links() -> Vec<String> {
    let base = "vless://c6b3a07a-8bf9-4a18-905b-ea41642633c3@example.com:443";
    let mut links = vec![];
    links.extend([
        "hy2://synthetic@example.com:443?sni=example.com&obfs=salamander&obfs-password=synthetic-obfs",
        "tuic://00000000-0000-4000-8000-000000000001:synthetic@example.com:443?congestion_control=bbr&udp_relay_mode=quic&alpn=h3",
        "anytls://synthetic@example.com:443?sni=example.com&fp=chrome",
    ].into_iter().map(str::to_owned));
    for suffix in ["", "&jc=2&jmin=25&jmax=50"] {
        links.push(format!("wg://AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE%3D@127.0.0.1:51820?address=10.8.0.2/32&publickey=AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI%3D{suffix}"));
    }
    let additional = r#"{"outbounds":[{"type":"vmess","tag":"VMess","server":"example.com","server_port":443,"uuid":"00000000-0000-4000-8000-000000000001","tls":{"enabled":true}},{"type":"shadowsocks","tag":"SS","server":"example.com","server_port":443,"method":"aes-256-gcm","password":"synthetic"},{"type":"socks","tag":"SOCKS","server":"example.com","server_port":1080,"username":"synthetic","password":"synthetic"},{"type":"http","tag":"HTTP","server":"example.com","server_port":8080,"username":"synthetic","password":"synthetic"}]}"#;
    for profile in moth_core::import_links(additional).unwrap() {
        links.push(moth_core::share_link(&profile).unwrap());
    }
    for transport in [
        "type=tcp",
        "type=httpupgrade&path=%2Fvpn&host=example.com",
        "type=ws&path=%2Fvpn&host=example.com",
        "type=grpc&serviceName=moth",
        "type=grpc&serviceName=fixture&authority=front.invalid&mode=multi",
        "type=ws&path=%2Ftest&heartbeatPeriod=15",
        "type=splithttp&mode=packet-up&path=%2Ftest",
        "type=xhttp&mode=auto&path=%2Fvpn",
    ] {
        links.push(format!(
            "{base}?security=tls&sni=example.com&fp=chrome&{transport}"
        ));
        links.push(format!(
            "trojan://fixture-secret@example.com:443?security=tls&sni=example.com&{transport}"
        ));
    }
    links.push(format!("{base}?security=reality&serverName=example.com&fp=chrome&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&sid=abcd&spx=%2Fassets&type=xhttp"));
    links.push(format!("{base}?security=reality&sni=example.com&fp=chrome&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA&sid=abcd&flow=xtls-rprx-vision"));
    links.push(
        "vless://c6b3a07a-8bf9-4a18-905b-ea41642633c3@127.0.0.1:443?security=none&type=tcp".into(),
    );
    links
}

#[tokio::test]
#[ignore = "requires pinned engines: npm run engines:fetch"]
async fn pinned_engines_accept_supported_profile_matrix_and_tun_plan() {
    for (index, link) in fixture_links().into_iter().enumerate() {
        let p = moth_core::import_links(&link).unwrap().remove(0);
        engines()
            .validate_profile(&p)
            .await
            .unwrap_or_else(|error| panic!("matrix row {index}: {error}"));
    }
    let bridge = LocalBridge {
        port: 15491,
        credential: Uuid::new_v4(),
    };
    let policy = moth_core::ConnectionSettings {
        mtu: 1400,
        ipv6: false,
        dns: "9.9.9.9".into(),
        split_apps: vec![if cfg!(windows) {
            "C:\\Windows\\System32\\curl.exe"
        } else {
            "/usr/bin/curl"
        }
        .into()],
        rules: vec![moth_core::RoutingRule {
            id: Uuid::new_v4(),
            name: "Fixture".into(),
            enabled: true,
            kind: moth_core::RuleKind::Suffix,
            value: "example.com".into(),
            target: moth_core::RuleTarget::Block,
        }],
        ..Default::default()
    };
    let mut config = moth_core::sing_box_tun_policy(&bridge, &policy).unwrap();
    protect_verifier(&mut config, &policy).unwrap();
    let (telemetry, reservation) = engines().attach_telemetry(&mut config).await.unwrap();
    assert!(
        telemetry.is_some(),
        "Pinned engine must support the configured telemetry API"
    );
    drop(reservation);
    engines().validate(Engine::SingBox, &config).await.unwrap();
    for stack in [moth_core::TunStack::Mixed, moth_core::TunStack::System] {
        let custom = moth_core::ConnectionSettings {
            tun_stack: stack,
            ..policy.clone()
        };
        let config = moth_core::sing_box_tun_policy(&bridge, &custom).unwrap();
        assert_eq!(config["inbounds"][0]["mtu"], 1400);
        assert_eq!(config["dns"]["strategy"], "ipv4_only");
        assert_eq!(config["dns"]["servers"][0]["detour"], "proxy");
        engines().validate(Engine::SingBox, &config).await.unwrap();
    }
    let split_only = moth_core::ConnectionSettings {
        dns: "tls://dns.example.org:853".into(),
        split_mode: moth_core::SplitMode::Only,
        ..policy.clone()
    };
    let mut typed = moth_core::sing_box_tun_policy(&bridge, &split_only).unwrap();
    protect_verifier(&mut typed, &split_only).unwrap();
    if cfg!(windows) {
        assert!(typed["route"]["rules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|rule| rule["type"] == "logical"
                && rule["rules"][1]["process_path_regex"].is_array()));
    }
    engines().validate(Engine::SingBox, &typed).await.unwrap();
    // A regression in config generation must not be hidden by a zero exit assumption.
    assert!(matches!(
        engines()
            .validate(
                Engine::Xray,
                &serde_json::json!({"outbounds":[{"protocol":"moth-invalid"}]})
            )
            .await,
        Err(EngineError::InvalidConfig)
    ));
    assert!(matches!(
        engines()
            .validate(
                Engine::SingBox,
                &serde_json::json!({"outbounds":[{"type":"moth-invalid"}]})
            )
            .await,
        Err(EngineError::InvalidConfig)
    ));
}

struct LoopbackVless {
    endpoint_port: u16,
    server: EngineProcess,
    endpoint_task: tokio::task::JoinHandle<()>,
    requests: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    profile: moth_core::Profile,
}

async fn loopback_vless() -> LoopbackVless {
    // Only loopback sockets. No routes, DNS/firewall settings or Internet access.
    let endpoint = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint_port = endpoint.local_addr().unwrap().port();
    let requests = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let received = requests.clone();
    let endpoint_task = tokio::spawn(async move {
        loop {
            let (mut socket, _) = endpoint.accept().await.unwrap();
            let received = received.clone();
            tokio::spawn(async move {
                let mut buf = [0; 1024];
                let _ = socket.read(&mut buf).await;
                received.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if buf.starts_with(b"GET /slow ") {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
                let status = if buf.starts_with(b"GET /custom ") {
                    "200 OK"
                } else {
                    "204 No Content"
                };
                let _ = socket
                    .write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                        .as_bytes(),
                    )
                    .await;
            });
        }
    });
    let reservation = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = reservation.local_addr().unwrap().port();
    drop(reservation);
    let id = Uuid::new_v4();
    let server = serde_json::json!({"log":{"loglevel":"none"},"inbounds":[{"listen":"127.0.0.1","port":port,"protocol":"vless","settings":{"decryption":"none","clients":[{"id":id.to_string()}]}}],"outbounds":[{"protocol":"freedom","settings":{"finalRules":[{"action":"allow"}]}}]});
    let server = engines()
        .spawn_config(Engine::Xray, &server, false)
        .await
        .unwrap();
    // The same server can arrive as an Android/provider Xray JSON export.
    // Exercise the real preview classifier, extraction, and actual engine path.
    let link = moth_core::import_links(&format!(
        "vless://{id}@127.0.0.1:{port}?security=none&type=tcp"
    ))
    .unwrap()
    .remove(0);
    let imported = serde_json::json!({
        "dns": {"servers": ["localhost"]},
        "routing": {"rules": []},
        "outbounds": [{"protocol": "vless", "settings": {"vnext": [{
            "address": "127.0.0.1", "port": port, "users": [{"id": id.to_string(), "encryption": "none"}]
        }]}}]
    }).to_string();
    assert!(moth_core::inspect_clash_policy(&imported)
        .unwrap()
        .is_none());
    let profile = moth_core::import_links(&imported).unwrap().remove(0);
    assert!(profile.same_server(&link));
    LoopbackVless {
        endpoint_port,
        server,
        endpoint_task,
        requests,
        profile,
    }
}

#[tokio::test]
#[ignore = "requires pinned engines; loopback only, no OS network changes"]
async fn probe_modes_are_measured_separately_on_loopback() {
    let LoopbackVless {
        endpoint_port,
        mut server,
        endpoint_task,
        requests,
        profile,
    } = loopback_vless().await;
    let url = format!("http://127.0.0.1:{endpoint_port}/generate_204");
    let response = engines().probe_url(&profile, &url).await.unwrap();
    assert_eq!(response.profile_id, profile.id);
    let custom = format!("http://127.0.0.1:{endpoint_port}/custom");
    assert!(engines().probe_url(&profile, &custom).await.is_ok());
    let before = requests.load(std::sync::atomic::Ordering::SeqCst);
    let warm = engines()
        .probe_url_with_options(&profile, &custom, moth_core::ProbeMode::Latency, 12_000)
        .await
        .unwrap();
    assert!(warm.mode == moth_core::ProbeMode::Latency);
    assert_eq!(
        requests.load(std::sync::atomic::Ordering::SeqCst),
        before + 2
    );
    let tcp = engines().probe_tcp(&profile, 1_000).await.unwrap();
    assert!(tcp.mode == moth_core::ProbeMode::Tcp);
    assert_eq!(
        requests.load(std::sync::atomic::Ordering::SeqCst),
        before + 2
    );
    let slow = format!("http://127.0.0.1:{endpoint_port}/slow");
    let late = engines()
        .probe_url_with_options(&profile, &slow, moth_core::ProbeMode::Full, 500)
        .await;
    assert!(matches!(
        late,
        Err(EngineError::Check(moth_ipc::ErrorCode::ProbeTimeout))
    ));
    server.stop().await.unwrap();
    endpoint_task.abort();
}

#[tokio::test]
#[ignore = "requires pinned engines: npm run engines:fetch"]
async fn real_vless_roundtrip_and_wrong_credential_failure() {
    let LoopbackVless {
        endpoint_port,
        mut server,
        endpoint_task,
        requests,
        profile,
    } = loopback_vless().await;
    let port = profile.port;
    let url = format!("http://127.0.0.1:{endpoint_port}/generate_204");
    assert_eq!(
        engines()
            .probe_url(&profile, &url)
            .await
            .unwrap()
            .profile_id,
        profile.id
    );
    // Exercise the production mixed-listener path with only loopback fixtures.
    // No global maintenance lease, TUN or OS proxy setting is created here.
    let reserved = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let public_port = reserved.local_addr().unwrap().port();
    drop(reserved);
    let plan = SessionPlan::new(
        moth_core::ConnectionMode::Proxy,
        Some(moth_core::PublicProxyOptions {
            port: public_port,
            ..Default::default()
        }),
    )
    .unwrap();
    let mut proxy_session = engines()
        .connect_proxy_inner(
            ConnectionSource::Profile(&profile),
            &Default::default(),
            &plan,
            None,
            format!("127.0.0.1:{port}").parse().unwrap(),
            &url,
        )
        .await
        .unwrap();
    let access = &plan.public.as_ref().unwrap().access;
    for scheme in ["http", "socks5h"] {
        let local = reqwest::Proxy::all(format!("{scheme}://127.0.0.1:{public_port}"))
            .unwrap()
            .basic_auth(&access.username, &access.password);
        let client = reqwest::Client::builder()
            .no_proxy()
            .proxy(local)
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap();
        assert_eq!(
            client.get(&url).send().await.unwrap().status(),
            reqwest::StatusCode::NO_CONTENT
        );
    }
    for password in [None, Some("wrong-password")] {
        let before = requests.load(std::sync::atomic::Ordering::SeqCst);
        let mut proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{public_port}")).unwrap();
        if let Some(password) = password {
            proxy = proxy.basic_auth("moth", password);
        }
        let response = reqwest::Client::builder()
            .no_proxy()
            .proxy(proxy)
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap()
            .get(&url)
            .send()
            .await;
        // Windows may report the engine's authentication close as a reset
        // instead of delivering its HTTP 407. Neither may reach the target.
        match response {
            Ok(response) => assert_eq!(
                response.status(),
                reqwest::StatusCode::PROXY_AUTHENTICATION_REQUIRED
            ),
            Err(error) => {
                let mut cause: Option<&dyn std::error::Error> = Some(&error);
                let mut reset = false;
                while let Some(current) = cause {
                    reset |= current
                        .downcast_ref::<std::io::Error>()
                        .is_some_and(|e| e.kind() == std::io::ErrorKind::ConnectionReset);
                    cause = current.source();
                }
                assert!(
                    reset,
                    "authentication failed for an unexpected transport reason"
                );
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), before);
    }
    let authorized = reqwest::Client::builder()
        .no_proxy()
        .proxy(
            reqwest::Proxy::all(format!("http://127.0.0.1:{public_port}"))
                .unwrap()
                .basic_auth(&access.username, &access.password),
        )
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    assert_eq!(
        authorized.get(&url).send().await.unwrap().status(),
        reqwest::StatusCode::NO_CONTENT
    );
    let api = proxy_session
        .telemetry()
        .expect("Pinned sing-box must support measured traffic");
    api.assert_requires_authentication().await;
    if std::env::var_os("MOTH_STREAM_SECONDS").is_some() {
        let mut fixture = tokio::process::Command::new("node")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../scripts/stream-fixture.mjs"
            ))
            .stdin(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let data = serde_json::json!({"port":public_port,"username":access.username,"password":access.password});
        fixture
            .stdin
            .take()
            .unwrap()
            .write_all(data.to_string().as_bytes())
            .await
            .unwrap();
        assert!(fixture.wait().await.unwrap().success());
    }
    // Hold a real response open and close only its sampled flow.
    let pending = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let pending_port = pending.local_addr().unwrap().port();
    let request = tokio::spawn(
        authorized
            .get(format!("http://127.0.0.1:{pending_port}/hold"))
            .send(),
    );
    let (mut socket, _) = tokio::time::timeout(Duration::from_secs(3), pending.accept())
        .await
        .unwrap()
        .unwrap();
    let mut buffer = [0; 1024];
    assert!(socket.read(&mut buffer).await.unwrap() > 0);
    let list = api.snapshot().await.unwrap();
    let token = list
        .connections
        .iter()
        .find(|r| r.port == Some(pending_port))
        .and_then(|r| r.token)
        .expect("flow token");
    assert!(api.close_flows(&[Uuid::new_v4()]).await.is_err());
    assert_eq!(api.close_flows(&[token]).await.unwrap(), 1);
    let interrupted = tokio::time::timeout(Duration::from_secs(2), request)
        .await
        .unwrap()
        .unwrap();
    // An HTTP proxy can answer the pending request with a failure status when
    // the upstream is closed. Verify the origin actually sees the close as well.
    if let Ok(response) = interrupted {
        assert_eq!(response.status(), reqwest::StatusCode::BAD_GATEWAY);
    }
    let eof = tokio::time::timeout(Duration::from_secs(3), socket.read(&mut buffer))
        .await
        .unwrap();
    assert!(
        matches!(eof, Ok(0)) || eof.is_err_and(|e| e.kind() == std::io::ErrorKind::ConnectionReset)
    );
    let measured = api.snapshot().await.unwrap();
    assert!(measured.connections.iter().all(|r| r.token != Some(token)));
    assert!(measured.uploaded_bytes > 0 && measured.downloaded_bytes > 0);
    assert!(proxy_session.alive());
    proxy_session.stop().await;
    assert!(
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, public_port))
            .await
            .is_err()
    );
    #[cfg(windows)]
    {
        let reservation = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let bridge = LocalBridge {
            port: reservation.local_addr().unwrap().port(),
            credential: Uuid::new_v4(),
        };
        drop(reservation);
        let mut config = moth_core::xray_bridge_config(&profile, &bridge);
        config["outbounds"][0]["streamSettings"]["sockopt"] = serde_json::json!({"interface":super::tunnel::upstream_interface("127.0.0.1".parse().unwrap()).unwrap()});
        let mut process = engines()
            .spawn_config(Engine::Xray, &config, false)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        super::tunnel::fixture_bridge(&bridge, std::net::Ipv4Addr::LOCALHOST, endpoint_port).await;
        process.stop().await.unwrap();
    }
    let mut bad = profile.clone();
    bad.credential = Uuid::new_v4().to_string();
    assert!(engines().probe_url(&bad, &url).await.is_err());
    server.stop().await.unwrap();
    endpoint_task.abort();
    // The owned listening process was actually reaped, not just hidden in UI state.
    assert!(server.child.try_wait().unwrap().is_some());
}

#[test]
fn missing_or_modified_engines_never_launch() {
    let set = EngineSet::new(std::env::temp_dir().join(format!("moth-missing-{}", Uuid::new_v4())));
    assert!(matches!(
        set.verified_path(Engine::Xray),
        Err(EngineError::Missing)
    ));
    let directory = tempfile::tempdir().unwrap();
    let file = if cfg!(windows) { "xray.exe" } else { "xray" };
    std::fs::write(directory.path().join(file), b"modified executable").unwrap();
    let set = EngineSet::new(directory.path().into());
    assert!(matches!(
        set.verified_path(Engine::Xray),
        Err(EngineError::Integrity)
    ));
}

#[tokio::test]
#[ignore = "requires pinned engines; loopback only, no OS network changes"]
async fn native_families_use_verified_tls_and_authenticated_real_roundtrips() {
    let certificate = include_str!("../tests/fixtures/public-test-only.pem");
    let private_key = include_str!("../tests/fixtures/public-test-only.key");
    let fixture = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = fixture.local_addr().unwrap();
    let endpoint = tokio::spawn(async move {
        loop {
            let (mut stream, _) = fixture.accept().await.unwrap();
            tokio::spawn(async move {
                let mut bytes = [0u8; 4096];
                let _ = stream.read(&mut bytes).await;
                let _=stream.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
            });
        }
    });
    for (kind,link) in [
        ("hysteria2","hy2://synthetic@127.0.0.1:443?sni=protocol.fixture.moth.invalid&obfs=salamander&obfs-password=fixture-obfs"),
        ("tuic","tuic://00000000-0000-4000-8000-000000000001:synthetic@127.0.0.1:443?sni=protocol.fixture.moth.invalid&alpn=h3&congestion_control=cubic&udp_relay_mode=native"),
        ("anytls","anytls://synthetic@127.0.0.1:443?sni=protocol.fixture.moth.invalid"),
    ] {
        // A QUIC listener needs UDP only. Reserving TCP on the same number
        // incorrectly makes QUIC tests depend on Windows TCP excluded ranges.
        let (udp, reservation, port) = if kind == "anytls" {
            let tcp = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = tcp.local_addr().unwrap().port();
            (None, Some(tcp), port)
        } else {
            let udp = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            let port = udp.local_addr().unwrap().port();
            (Some(udp), None, port)
        };
        let mut inbound=serde_json::json!({"type":kind,"listen":"127.0.0.1","listen_port":port,"users":[{"name":"fixture","password":"synthetic"}],"tls":{"enabled":true,"certificate":[certificate],"key":[private_key]}});
        if kind=="hysteria2"{inbound["obfs"]=serde_json::json!({"type":"salamander","password":"fixture-obfs"});}
        if kind=="tuic"{inbound["users"][0]["uuid"]=serde_json::json!("00000000-0000-4000-8000-000000000001");inbound["tls"]["alpn"]=serde_json::json!(["h3"]);}
        let server=serde_json::json!({"log":{"disabled":true},"inbounds":[inbound],"outbounds":[{"type":"direct","tag":"direct"}],"route":{"final":"direct"}});
        engines().validate(Engine::SingBox,&server).await.unwrap();drop(reservation);drop(udp);
        let mut server=engines().spawn_config(Engine::SingBox,&server,false).await.unwrap();
        let mut profile=moth_core::import_links(link).unwrap().remove(0);profile.port=port;
        for (valid_password,valid_name) in [(true,true),(false,true),(true,false)] {
            let mut profile=profile.clone();
            if !valid_password{profile.credential="wrong-password".into();}
            if !valid_name{if let moth_core::Tls::Tls{server_name,..}=&mut profile.tls{*server_name="wrong-name.moth.invalid".into();}}
            let reserved=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let client_port=reserved.local_addr().unwrap().port();
            let (engine,mut config)=super::upstream::config(&profile,None).unwrap();
            assert_eq!(engine,Engine::SingBox);
            config["outbounds"][0]["tls"]["certificate"]=serde_json::json!([certificate]);
            config["inbounds"]=serde_json::json!([{"type":"socks","listen":"127.0.0.1","listen_port":client_port,"users":[{"username":"fixture","password":"local-fixture"}]}]);
            engines().validate(engine,&config).await.unwrap();drop(reserved);
            let mut client_process=engines().spawn_config(engine,&config,false).await.unwrap();
            let client=reqwest::Client::builder().no_proxy().proxy(reqwest::Proxy::all(format!("socks5h://fixture:local-fixture@127.0.0.1:{client_port}")).unwrap()).timeout(Duration::from_secs(3)).build().unwrap();
            let started=Instant::now();
            loop {
                assert!(client_process.child.try_wait().unwrap().is_none(),"fixture client exited");
                assert!(server.child.try_wait().unwrap().is_none(),"fixture server exited");
                if tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST,client_port)).await.is_ok(){break;}
                assert!(started.elapsed()<Duration::from_secs(3),"fixture client did not listen");
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            let mut success=false;
            for _ in 0..3 {
                if client.get(format!("http://{target}/fixture")).send().await.is_ok_and(|r|r.status()==204){success=true;break;}
                if !valid_password||!valid_name{break;}
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            client_process.stop().await.unwrap();
            assert_eq!(success,valid_password&&valid_name,"{kind}: password={valid_password}, certificate name={valid_name}");
        }
        server.stop().await.unwrap();
    }
    endpoint.abort();
}
