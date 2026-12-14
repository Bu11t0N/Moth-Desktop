//! Native subscription IO. Secret URLs/device headers never enter snapshots,
//! errors, events or logs. HTTPS certificate validation is never disabled.
use crate::{mutate, AppState, Snapshot};
use moth_core::{
    ProviderMetadata, ProviderPreferences, Quota, Subscription, SubscriptionIdentity,
    SubscriptionInput, SubscriptionRefreshSetting,
};
use moth_ipc::ErrorCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager};
use uuid::Uuid;

pub(crate) fn provider_defaults() -> &'static moth_core::SubscriptionDevice {
    static DEFAULTS: std::sync::OnceLock<moth_core::SubscriptionDevice> =
        std::sync::OnceLock::new();
    DEFAULTS.get_or_init(moth_platform::subscription_device)
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[tauri::command]
pub fn save_subscription(
    input: SubscriptionInput,
    state: tauri::State<AppState>,
) -> Result<Snapshot, String> {
    let _gate = lock_refresh(&state)?;
    mutate(&state, |library| {
        library.put_subscription(input).map_err(str::to_owned)?;
        library.validate().map_err(str::to_owned)
    })
}
pub(crate) fn lock_refresh(
    state: &AppState,
) -> Result<tokio::sync::MutexGuard<'_, ()>, &'static str> {
    state
        .subscription_gate
        .try_lock()
        .map_err(|_| "Другое обновление подписки ещё выполняется")
}

#[tauri::command]
pub fn save_subscription_plan(
    changes: Vec<SubscriptionRefreshSetting>,
    state: tauri::State<AppState>,
) -> Result<Snapshot, String> {
    let _gate = lock_refresh(&state)?;
    mutate(&state, |library| {
        library
            .set_subscription_refresh(&changes)
            .map_err(str::to_owned)
    })
}

#[tauri::command]
pub fn delete_subscription(id: Uuid, state: tauri::State<AppState>) -> Result<Snapshot, String> {
    let _gate = lock_refresh(&state)?;
    mutate(&state, |library| {
        library.remove_subscription(id).map_err(str::to_owned)
    })
}
#[tauri::command]
pub fn get_device_id(state: tauri::State<AppState>) -> Result<String, String> {
    // Persist before exposing the identifier. It is a random installation ID,
    // not a hardware fingerprint, and is excluded from portable backups.
    mutate(&state, |_| Ok(()))?;
    Ok(state
        .library
        .lock()
        .map_err(|_| "Хранилище недоступно")?
        .subscription_identity(provider_defaults().clone())
        .hwid)
}

#[tauri::command]
pub fn copy_device_id(state: tauri::State<AppState>) -> Result<(), String> {
    let hwid = zeroize::Zeroizing::new(get_device_id(state)?);
    crate::server_actions::copy_text(&hwid)
}

#[tauri::command]
pub fn save_provider_preferences(
    mut input: ProviderPreferences,
    reset_hwid: bool,
    state: tauri::State<AppState>,
) -> Result<Snapshot, String> {
    let _gate = lock_refresh(&state)?;
    mutate(&state, |library| {
        if reset_hwid {
            input.custom_hwid.clear();
        } else if input.custom_hwid.is_empty() {
            input
                .custom_hwid
                .clone_from(&library.provider_preferences.custom_hwid);
        }
        library
            .set_provider_preferences(input)
            .map_err(str::to_owned)
    })
}

#[derive(Clone, serde::Serialize)]
pub struct ResponseNames {
    headers: Vec<&'static str>,
    fields: Vec<&'static str>,
}

#[derive(Default)]
pub struct ResponseJournal(std::sync::Mutex<std::collections::VecDeque<(Uuid, ResponseNames)>>);
impl ResponseJournal {
    fn record(&self, id: Uuid, names: ResponseNames) {
        if let Ok(mut entries) = self.0.lock() {
            entries.retain(|(existing, _)| *existing != id);
            entries.push_front((id, names));
            entries.truncate(128);
        }
    }
    fn get(&self, id: Uuid) -> Option<ResponseNames> {
        self.0
            .lock()
            .ok()?
            .iter()
            .find(|(existing, _)| *existing == id)
            .map(|(_, names)| names.clone())
    }
}
fn response_names(headers: &reqwest::header::HeaderMap, body: &str) -> ResponseNames {
    // Record canonical application-supported names, not arbitrary names controlled by the server.
    const EXTRA: [&str; 4] = [
        "subscription-userinfo",
        "profile-title",
        "profile-update-interval",
        "content-type",
    ];
    let catalog = ProviderMetadata::HEADERS.into_iter().chain(EXTRA);
    let known_headers = catalog.filter(|name| headers.contains_key(*name)).collect();
    let mut fields = Vec::new();
    for line in body.lines().take(128) {
        let Some((key, _value)) = line
            .trim()
            .strip_prefix('#')
            .and_then(|line| line.split_once(':'))
        else {
            continue;
        };
        if let Some(name) = ProviderMetadata::HEADERS
            .into_iter()
            .find(|name| key.trim().eq_ignore_ascii_case(name))
        {
            if !fields.contains(&name) {
                fields.push(name);
            }
        }
    }
    ResponseNames {
        headers: known_headers,
        fields,
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDetails {
    announcement: String,
    history: Vec<moth_core::SubscriptionChange>,
    response_names: Option<ResponseNames>,
    links: Vec<(&'static str, String)>,
    logo: bool,
}

fn links(provider: &ProviderMetadata) -> [(&'static str, Option<&str>); 3] {
    [
        ("support", provider.support.as_deref()),
        ("website", provider.website.as_deref()),
        ("news", provider.news.as_deref()),
    ]
}

#[tauri::command]
pub fn provider_details(
    id: Uuid,
    state: tauri::State<AppState>,
) -> Result<ProviderDetails, String> {
    let library = state.library.lock().map_err(|_| "Хранилище недоступно")?;
    let source = library
        .subscriptions
        .iter()
        .find(|s| s.id == id)
        .ok_or("Подписка не найдена")?;
    let provider = &source.quota.provider;
    Ok(ProviderDetails {
        announcement: provider.announcement.clone(),
        history: source.history.clone(),
        response_names: state.response_names.get(id),
        links: links(provider)
            .into_iter()
            .filter_map(|(name, raw)| {
                let url = moth_core::subscription_url(raw?, false).ok()?;
                Some((name, url.origin().ascii_serialization()))
            })
            .collect(),
        logo: provider.logo.is_some(),
    })
}

#[tauri::command]
pub fn copy_provider_link(
    id: Uuid,
    kind: String,
    origin: String,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    let raw = {
        let library = state.library.lock().map_err(|_| "Хранилище недоступно")?;
        let source = library
            .subscriptions
            .iter()
            .find(|s| s.id == id)
            .ok_or("Подписка не найдена")?;
        let value = links(&source.quota.provider)
            .into_iter()
            .find(|(key, _)| *key == kind)
            .and_then(|(_, v)| v)
            .ok_or("Ссылка недоступна")?;
        let url = moth_core::subscription_url(value, false)?;
        if url.origin().ascii_serialization() != origin || value == source.url {
            return Err("Ссылка изменилась".into());
        }
        zeroize::Zeroizing::new(value.to_owned())
    };
    crate::server_actions::copy_text(&raw)
}

fn small_png(data: &[u8]) -> bool {
    data.len() >= 33
        && data.starts_with(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR")
        && data[16..24]
            .as_chunks::<4>()
            .0
            .iter()
            .all(|n| (1..=512).contains(&u32::from_be_bytes(*n)))
        && !data.windows(4).any(|s| s == b"acTL")
}

/// Explicit opt-in only. No redirects, UA override, device headers or automatic remote WebView loads.
#[tauri::command]
pub async fn provider_logo(id: Uuid, app: tauri::AppHandle) -> Result<Vec<u8>, String> {
    const ERROR: &str = "Логотип недоступен";
    let state = app.state::<AppState>();
    let _gate = state
        .subscription_gate
        .try_lock()
        .map_err(|_| "Другое обновление подписки ещё выполняется")?;
    let (url, vpn_only) = {
        let library = state.library.lock().map_err(|_| "Хранилище недоступно")?;
        let source = library
            .subscriptions
            .iter()
            .find(|s| s.id == id)
            .ok_or("Подписка не найдена")?;
        let logo = moth_core::subscription_url(
            source.quota.provider.logo.as_deref().ok_or(ERROR)?,
            false,
        )?;
        let original = moth_core::subscription_url(&source.url, false)?;
        if logo.origin() != original.origin() || logo == original {
            return Err(ERROR.into());
        }
        (logo, source.vpn_only)
    };
    let route = crate::proxy::native_route(&app, vpn_only).await?;
    if vpn_only && route.is_none() {
        return Err(ERROR.into());
    }
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(8));
    if let Some(proxy) = crate::proxy::reqwest_proxy(route.as_ref())? {
        builder = builder.proxy(proxy);
    }
    let mut response = builder
        .build()
        .map_err(|_| ERROR)?
        .get(url)
        .send()
        .await
        .map_err(|_| ERROR)?;
    if !response.status().is_success() {
        return Err(ERROR.into());
    }
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| ERROR)? {
        if data.len() + chunk.len() > 128 * 1024 {
            return Err(ERROR.into());
        }
        data.extend_from_slice(&chunk);
    }
    if !small_png(&data) {
        return Err(ERROR.into());
    }
    Ok(data)
}
#[tauri::command]
pub fn toggle_favorite(id: Uuid, state: tauri::State<AppState>) -> Result<Snapshot, String> {
    mutate(&state, |library| {
        if !library.profiles.iter().any(|p| p.id == id) {
            return Err("Сервер не найден".into());
        }
        if library.favorites.contains(&id) {
            library.favorites.retain(|p| *p != id);
        } else {
            library.favorites.push(id);
        }
        Ok(())
    })
}

const FAILURES: &[(ErrorCode, &str)] = &[
    (
        ErrorCode::ProbeTls,
        "Ошибка TLS или проверки сертификата подписки",
    ),
    (
        ErrorCode::ProbeDns,
        "Не удалось определить адрес сервера подписки через DNS",
    ),
    (
        ErrorCode::ProbeTimeout,
        "Истекло время ожидания ответа подписки",
    ),
    (
        ErrorCode::ProbeTransport,
        "Не удалось установить сетевое соединение с сервером подписки",
    ),
    (
        ErrorCode::ProbeRemote,
        "Сервис подписки вернул ошибку. Последний рабочий список сохранён",
    ),
];
fn request_failure(error: reqwest::Error) -> &'static str {
    let code = moth_engine::request_error_code(&error);
    FAILURES.iter().find(|(k, _)| *k == code).map_or(
        "Ответ подписки не загружен полностью",
        |(_, message)| message,
    )
}

fn redirect(
    current: &url::Url,
    location: &str,
    allow_http: bool,
) -> Result<url::Url, &'static str> {
    if location.trim().is_empty() {
        return Err("Нет адреса перенаправления");
    }
    let next = current
        .join(location)
        .map_err(|_| "Некорректное перенаправление подписки")?;
    if current.scheme() == "https" && next.scheme() == "http" {
        return Err("Перенаправление с HTTPS на HTTP запрещено");
    }
    moth_core::subscription_url(next.as_str(), allow_http)
}

async fn download(
    source: &Subscription,
    device: &SubscriptionIdentity,
    proxy: Option<moth_ipc::DownloadProxy>,
) -> Result<(moth_core::ServerList, Quota, ResponseNames), String> {
    let (document, quota, names) = download_document_with_names(source, device, proxy).await?;
    let profiles = moth_core::import_server_list(&document).map_err(|e| e.to_string())?;
    Ok((profiles, quota, names))
}

pub(crate) async fn download_document(
    source: &Subscription,
    device: &SubscriptionIdentity,
    proxy: Option<moth_ipc::DownloadProxy>,
) -> Result<(zeroize::Zeroizing<String>, Quota), String> {
    let (text, quota, _) = download_document_with_names(source, device, proxy).await?;
    Ok((text, quota))
}

async fn download_document_with_names(
    source: &Subscription,
    device: &SubscriptionIdentity,
    proxy: Option<moth_ipc::DownloadProxy>,
) -> Result<(zeroize::Zeroizing<String>, Quota, ResponseNames), String> {
    let mut destination =
        moth_core::subscription_url(&source.url, source.allow_http).map_err(str::to_owned)?;
    let mut builder = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(25));
    if source.vpn_only && proxy.is_none() {
        return Err("VPN-only: защищённый канал службы недоступен; прямой запрос запрещён".into());
    }
    if let Some(proxy) = &proxy {
        builder = builder.proxy(
            reqwest::Proxy::all(format!("http://127.0.0.1:{}", proxy.port))
                .map_err(|_| "Не удалось создать защищённый канал")?
                .basic_auth(&proxy.username, &proxy.password),
        );
    }
    let client = builder
        .build()
        .map_err(|_| "Не удалось создать HTTPS-клиент")?;
    for hop in 0..6 {
        let mut request = client.get(destination.clone());
        for (key, value) in source
            .request_headers(&destination, device)
            .map_err(str::to_owned)?
        {
            request = request.header(key, value);
        }
        let mut response = request.send().await.map_err(request_failure)?;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
        };
        if ["x-hwid-max-devices-reached", "x-hwid-limit"]
            .iter()
            .any(|key| header(key).eq_ignore_ascii_case("true"))
        {
            return Err("Провайдер сообщил о лимите устройств. Обратитесь к провайдеру".into());
        }
        if header("x-hwid-not-supported").eq_ignore_ascii_case("true") {
            return Err("Провайдер требует HWID. Разрешите его передачу этой подписке".into());
        }
        match response.status().as_u16() {
            301 | 302 | 303 | 307 | 308 => {
                if hop == 5 {
                    return Err("Слишком много перенаправлений".into());
                }
                destination = redirect(&destination, header("location"), source.allow_http)?;
                continue;
            }
            401 | 403 => return Err("Доступ к подписке отклонён. Проверьте ссылку и регистрацию устройства у провайдера".into()),
            200 => {}
            _ => return Err("Сервис подписки вернул ошибку. Последний рабочий список сохранён".into()),
        }
        let mut quota = Quota::parse(header("subscription-userinfo"));
        let provider_headers = ProviderMetadata::HEADERS
            .into_iter()
            .filter_map(|key| {
                let value = std::str::from_utf8(response.headers().get(key)?.as_bytes()).ok()?;
                Some((key.to_owned(), value.to_owned()))
            })
            .collect();
        if response
            .content_length()
            .is_some_and(|n| n > 2 * 1024 * 1024)
        {
            return Err("Ответ подписки больше 2 МБ".into());
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(request_failure)? {
            if body.len() + chunk.len() > 2 * 1024 * 1024 {
                return Err("Ответ подписки больше 2 МБ".into());
            }
            body.extend_from_slice(&chunk);
        }
        let text = String::from_utf8(body).map_err(|_| "Ответ подписки должен быть в UTF-8")?;
        quota.provider = ProviderMetadata::parse(&provider_headers, &text, &source.url);
        let names = response_names(response.headers(), &text);
        return Ok((zeroize::Zeroizing::new(text), quota, names));
    }
    Err("Слишком много перенаправлений".into())
}

#[tauri::command]
pub async fn refresh_subscription(id: Uuid, app: tauri::AppHandle) -> Result<Snapshot, String> {
    refresh(id, app, false).await
}

async fn refresh(id: Uuid, app: tauri::AppHandle, scheduled: bool) -> Result<Snapshot, String> {
    let state = app.state::<AppState>();
    let gate = lock_refresh(&state)?;
    let clash = {
        let library = state.library.lock().map_err(|_| "Хранилище недоступно")?;
        let source = library
            .subscriptions
            .iter()
            .find(|s| s.id == id)
            .ok_or("Подписка не найдена")?;
        if scheduled && !source.refresh_due(now()) {
            return Ok(crate::snapshot(&library, &state.engine_status));
        }
        library
            .clash_policies
            .iter()
            .find(|p| p.subscription == Some(id))
            .map(|p| p.id)
    };
    if let Some(policy) = clash {
        return crate::clash::refresh_under_gate(policy, true, &app, &gate).await;
    }
    crate::diagnostics::record(&app, crate::diagnostics::Code::SubscriptionStarted);
    let handle = app.clone();
    let (source, device) = tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        mutate(&state, |library| {
            let source = library
                .subscriptions
                .iter_mut()
                .find(|s| s.id == id)
                .ok_or("Подписка не найдена")?;
            source.generation = source
                .generation
                .checked_add(1)
                .ok_or("Счётчик обновлений исчерпан")?;
            source.last_attempt = Some(now());
            Ok(())
        })?;
        let library = state.library.lock().map_err(|_| "Хранилище недоступно")?;
        Ok::<_, String>((
            library
                .subscriptions
                .iter()
                .find(|s| s.id == id)
                .ok_or("Подписка не найдена")?
                .clone(),
            library.subscription_identity(provider_defaults().clone()),
        ))
    })
    .await
    .map_err(|_| "Обновление подписки прервано")??;
    let outcome = match crate::proxy::native_route(&app, source.vpn_only).await {
        Ok(route) => download(&source, &device, route).await,
        Err(error) => Err(error),
    };
    let app = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let mut failure = outcome.as_ref().err().cloned();
        let mut names = None;
        let snapshot = mutate(&state, |library| {
            if !library
                .subscriptions
                .iter()
                .any(|s| s.id == id && s.generation == source.generation)
            {
                return Err("Подписка изменилась во время обновления".into());
            }
            match outcome {
                Ok((profiles, quota, observed)) => {
                    let mut candidate = library.clone();
                    match candidate.apply_server_list(id, source.generation, profiles, quota, now())
                    {
                        Ok(()) => {
                            *library = candidate;
                            names = Some(observed);
                            Ok(())
                        }
                        Err(error) => {
                            failure = Some(error.into());
                            library
                                .subscriptions
                                .iter_mut()
                                .find(|s| s.id == id)
                                .unwrap()
                                .last_error = Some(error.into());
                            Ok(())
                        }
                    }
                }
                Err(error) => {
                    library
                        .subscriptions
                        .iter_mut()
                        .find(|s| s.id == id)
                        .unwrap()
                        .last_error = Some(error);
                    Ok(())
                }
            }
        })?;
        if let Some(names) = names {
            state.response_names.record(id, names);
        }
        let _ = app.emit("moth-library-changed", ());
        let reason = FAILURES
            .iter()
            .find_map(|(code, message)| (failure.as_deref() == Some(*message)).then_some(*code));
        state.diagnostics.record(
            if failure.is_some() {
                crate::diagnostics::Code::SubscriptionFailed
            } else if snapshot
                .subscriptions
                .iter()
                .any(|s| s.id == id && s.skipped_links > 0)
            {
                crate::diagnostics::Code::SubscriptionPartial
            } else {
                crate::diagnostics::Code::SubscriptionSucceeded
            },
            reason,
        );
        if let Some(error) = failure {
            Err(error)
        } else {
            Ok(snapshot)
        }
    })
    .await
    .map_err(|_| "Обновление подписки прервано")?;
    result
}

pub fn schedule(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let checked_at = now();
            let due = {
                let state = app.state::<AppState>();
                state
                    .library
                    .lock()
                    .map(|library| {
                        library
                            .subscriptions
                            .iter()
                            .filter(|s| s.refresh_due(checked_at))
                            .map(|s| s.id)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
            };
            for id in due {
                let _ = refresh(id, app.clone(), true).await;
            }
            crate::clash::refresh_due(&app).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn vpn_only_refuses_to_make_a_request_without_the_owned_channel() {
        let mut library = moth_core::Library::default();
        library
            .put_subscription(SubscriptionInput {
                id: None,
                name: "Fixture".into(),
                url: "https://provider.invalid/sub.secret.test".into(),
                user_agent: String::new(),
                send_hwid: false,
                send_device_info: false,
                refresh_hours: 2,
                vpn_only: true,
                allow_http: false,
            })
            .unwrap();
        let error = download_document(
            &library.subscriptions[0],
            &library.subscription_identity(provider_defaults().clone()),
            None,
        )
        .await
        .err()
        .unwrap();
        assert!(error.starts_with("VPN-only:"));
        assert!(!error.contains("sub.secret.test"));
    }

    #[test]
    fn redirect_never_downgrades_even_with_explicit_initial_http() {
        let initial = url::Url::parse("http://provider.invalid/sub").unwrap();
        let upgraded = redirect(&initial, "https://provider.invalid/sub", true).unwrap();
        assert!(redirect(&upgraded, "/next", true).is_ok());
        for unsafe_value in [
            "http://provider.invalid/",
            "//user:pass@other.invalid/",
            "file:///tmp/x",
            "",
            "#anchor",
        ] {
            assert!(redirect(&upgraded, unsafe_value, true).is_err());
        }
    }
    #[test]
    fn logo_is_a_bounded_nonanimated_png() {
        let mut bytes = b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\0\0\0\x10\0\0\0\x10".to_vec();
        bytes.resize(33, 0);
        assert!(small_png(&bytes));
        assert!(!small_png(b"<svg></svg>"));
        bytes[16] = 1;
        assert!(!small_png(&bytes));
        bytes[16] = 0;
        bytes.extend_from_slice(b"acTL");
        assert!(!small_png(&bytes));
    }
    #[tokio::test]
    #[ignore = "requires the disposable hosted HTTPS provider fixture and its trusted CA"]
    async fn native_provider_fixture() {
        assert!(std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true"));
        let base = std::env::var("MOTH_PROVIDER_BASE").expect("fixture endpoint required");
        let device = &moth_core::Library {
            device_id: Uuid::parse_str("00000000-0000-4000-8000-000000000009").unwrap(),
            ..Default::default()
        }
        .subscription_identity(provider_defaults().clone());
        let make = |case: &str, consent: bool| Subscription {
            id: Uuid::new_v4(),
            name: "Fixture".into(),
            url: format!("{base}/{case}"),
            profiles: Vec::new(),
            send_hwid: consent,
            send_device_info: consent,
            user_agent: "Moth/fixture".into(),
            refresh_hours: 0,
            vpn_only: false,
            allow_http: false,
            generation: 0,
            last_attempt: None,
            last_success: None,
            last_error: None,
            skipped_links: 0,
            quota: Quota::default(),
            history: Vec::new(),
        };
        for (case, consent, count) in [
            ("opt-out", false, 2),
            ("device", true, 2),
            ("redirect", true, 2),
            ("cross", true, 2),
            ("json", false, 1),
            ("yaml", false, 1),
            ("partial", false, 2),
        ] {
            let result = download(&make(case, consent), device, None).await;
            assert!(result.is_ok(), "synthetic provider request failed");
            let (profiles, quota, _) = result.unwrap();
            assert_eq!(profiles.profiles.len(), count);
            assert_eq!(profiles.rejected, usize::from(case == "partial"));
            assert!(quota.used_bytes == Some(30) && quota.total_bytes == Some(100));
        }
        for case in ["limit", "denied", "oversize", "downgrade"] {
            let result = download(&make(case, false), device, None).await;
            assert!(result.is_err());
            let error = result.err().unwrap();
            assert!(
                !error.contains(&base)
                    && !error.contains(&device.hwid)
                    && !error.contains("synthetic")
            );
        }
        let mut source = make("opt-out", false);
        source.vpn_only = true;
        assert!(
            download(&source, device, None).await.is_err(),
            "VPN-only must not fall back when no owned tunnel exists"
        );
    }
}

#[cfg(test)]
mod response_name_tests {
    use super::*;
    #[test]
    fn only_known_names_survive_and_no_values_are_retained() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            "announce",
            reqwest::header::HeaderValue::from_static("PRIVATE-VALUE"),
        );
        headers.insert(
            "x-private-token",
            reqwest::header::HeaderValue::from_static("PRIVATE-VALUE"),
        );
        let names = response_names(&headers, "# SUPPORT-URL: https://example.invalid/?access=PRIVATE-VALUE\n# x-private-token: PRIVATE-VALUE");
        assert_eq!(names.headers, ["announce"]);
        assert_eq!(names.fields, ["support-url"]);
        let saved = serde_json::to_string(&names).unwrap();
        assert!(!saved.contains("PRIVATE-VALUE"));
        assert!(!saved.contains("x-private-token"));
    }
}
