#[cfg(any(windows, target_os = "linux"))]
use moth_ipc::Reply;
use moth_ipc::{Command, IpcError, TunnelPhase, TunnelState};
use std::{
    future::Future,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};
use tokio::sync::RwLock;

pub struct DesktopLifecycle {
    pub controls: RwLock<()>,
    pub busy: AtomicBool,
    pub(super) allow_exit: AtomicBool,
    guard_enabled: AtomicBool,
    tray: Option<TrayIcon>,
    #[cfg(target_os = "linux")]
    pub(super) tray_available: AtomicBool,
    status: MenuItem<tauri::Wry>,
    preferences: Mutex<Option<TrayPreferences>>,
    open: MenuItem<tauri::Wry>,
    disconnect: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}
fn localized(app: &AppHandle, ru: &'static str, en: &'static str) -> &'static str {
    let saved = app
        .try_state::<DesktopLifecycle>()
        .and_then(|state| state.preferences.lock().ok().and_then(|value| *value));
    let english = saved.map(|value| value.english).unwrap_or_else(|| {
        app.state::<super::AppState>()
            .library
            .lock()
            .map(|l| l.settings.language == "en")
            .unwrap_or(false)
    });
    if english {
        en
    } else {
        ru
    }
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrayPreferences {
    english: bool,
    speed: bool,
    total: bool,
    uptime: bool,
}
impl Default for TrayPreferences {
    fn default() -> Self {
        Self {
            english: false,
            speed: true,
            total: true,
            uptime: false,
        }
    }
}

#[tauri::command]
pub fn set_tray_preferences(
    input: TrayPreferences,
    state: tauri::State<DesktopLifecycle>,
) -> Result<(), &'static str> {
    *state
        .preferences
        .lock()
        .map_err(|_| "trayPreferencesUnavailable")? = Some(input);
    Ok(())
}

fn bytes(mut value: f64) -> String {
    let labels = ["B", "KiB", "MiB", "GiB", "TiB"];
    for (i, label) in labels.iter().enumerate() {
        if value < 1024.0 || i == labels.len() - 1 {
            return if i == 0 {
                format!("{value:.0} {label}")
            } else {
                format!("{value:.1} {label}")
            };
        }
        value /= 1024.0;
    }
    unreachable!()
}

fn tray_metrics(prefs: TrayPreferences, snapshot: &moth_ipc::TrafficSnapshot) -> String {
    let mut parts = Vec::new();
    if prefs.speed {
        if let (Some(d), Some(u)) = (snapshot.download_per_second, snapshot.upload_per_second) {
            parts.push(format!("↓ {}/s ↑ {}/s", bytes(d as f64), bytes(u as f64)));
        }
    }
    if prefs.total {
        parts.push(format!(
            "↓ {} ↑ {}",
            bytes(snapshot.downloaded_bytes as f64),
            bytes(snapshot.uploaded_bytes as f64)
        ));
    }
    if prefs.uptime {
        let n = snapshot.elapsed_seconds;
        parts.push(format!("{}:{:02}:{:02}", n / 3600, n % 3600 / 60, n % 60));
    }
    parts.join(" · ")
}

async fn read_tray_metrics(prefs: TrayPreferences) -> Option<String> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        if !(prefs.speed || prefs.total || prefs.uptime) {
            return None;
        }
        let reply = tokio::time::timeout(
            Duration::from_millis(700),
            moth_ipc::ServiceClient::production().call(Command::Traffic {}),
        )
        .await
        .ok()?
        .ok()?;
        let Reply::Traffic(snapshot) = reply.result else {
            return None;
        };
        let metrics = tray_metrics(prefs, &snapshot);
        (!metrics.is_empty()).then_some(metrics)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = prefs;
        None
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

async fn service_call(command: Command) -> Result<TunnelState, IpcError> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        match moth_ipc::ServiceClient::production()
            .call(command)
            .await?
            .result
        {
            Reply::Tunnel(state) => Ok(state),
            _ => Err(IpcError::Protocol),
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        drop(command);
        Err(IpcError::Unavailable)
    }
}

/// No disconnect is sent for another account. Success must be confirmed by a
/// service reply; pipe errors are never silently treated as a disconnected VPN.
async fn stop_owned_with<F, Fut>(mut call: F) -> Result<(), IpcError>
where
    F: FnMut(Command) -> Fut,
    Fut: Future<Output = Result<TunnelState, IpcError>>,
{
    let state = call(Command::TunnelStatus {}).await?;
    if !state.owned_by_caller || matches!(state.phase, TunnelPhase::Disconnected) {
        return Ok(());
    }
    let stopped = call(Command::Disconnect {}).await?;
    if matches!(
        stopped.phase,
        TunnelPhase::Disconnected | TunnelPhase::Failed
    ) && !stopped.owned_by_caller
    {
        Ok(())
    } else {
        Err(IpcError::Protocol)
    }
}

pub(crate) async fn stop_owned() -> Result<(), IpcError> {
    match stop_owned_with(service_call).await {
        #[cfg(any(windows, target_os = "linux"))]
        Err(IpcError::Unavailable) if matches!(moth_ipc::service_is_stopped(), Ok(true)) => Ok(()),
        #[cfg(not(any(windows, target_os = "linux")))]
        Err(IpcError::Unavailable) => Ok(()), // Linux has no service/tunnel yet.
        result => result,
    }
}

pub fn request_action(app: &AppHandle, exit: bool) {
    let lifecycle = app.state::<DesktopLifecycle>();
    if lifecycle.busy.swap(true, Ordering::AcqRel) {
        return;
    }
    let _ = lifecycle.disconnect.set_enabled(false);
    let _ = lifecycle.quit.set_enabled(false);
    let _ = lifecycle.status.set_text("Отключаем VPN…");
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let lifecycle = app.state::<DesktopLifecycle>();
        let result = tokio::time::timeout(Duration::from_secs(40), async {
            // Cancel any current connect, then wait for commands already in
            // flight. A second stop closes the race with a not-yet-sent connect.
            stop_owned().await?;
            let _fence = lifecycle.controls.write().await;
            stop_owned().await?;
            crate::proxy::restore_owned(&app)
                .await
                .map_err(|_| IpcError::Unavailable)
        })
        .await;
        match result {
            Ok(Ok(())) if exit => {
                #[cfg(all(any(windows, target_os = "linux"), debug_assertions))]
                crate::native_acceptance::record_exit();
                lifecycle.allow_exit.store(true, Ordering::Release);
                app.exit(0);
            }
            Ok(Ok(())) => {
                lifecycle.busy.store(false, Ordering::Release);
                refresh(&app).await;
            }
            _ => {
                lifecycle.busy.store(false, Ordering::Release);
                let _ = lifecycle.quit.set_enabled(true);
                let _ = lifecycle
                    .status
                    .set_text("Не удалось подтвердить отключение VPN");
                if let Some(tray) = &lifecycle.tray {
                    let _ = tray.set_tooltip(Some("Мотылёк — ошибка отключения VPN"));
                }
                show_main(&app);
                let _=app.emit("moth-tray-error","Не удалось подтвердить отключение VPN. Moth остаётся запущен. Проверьте связь со службой и повторите выход в приложении или трее.");
            }
        }
    });
}

async fn refresh(app: &AppHandle) {
    let connection = crate::tunnel_call(Command::ConnectionStatus {}).await;
    let proxy_mode = connection
        .as_ref()
        .is_ok_and(|s| s.mode == moth_core::ConnectionMode::Proxy);
    let state = connection.map(|s| s.tunnel_state());
    crate::diagnostics::observe(app, state.as_ref().ok());
    if state.is_ok() {
        crate::diagnostics::record(app, crate::diagnostics::Code::ServiceSample);
    }
    let lifecycle = app.state::<DesktopLifecycle>();
    if lifecycle.busy.load(Ordering::Acquire) {
        return;
    }
    let prefs = lifecycle
        .preferences
        .lock()
        .ok()
        .and_then(|x| *x)
        .unwrap_or_default();
    let metrics = if lifecycle.tray.is_some()
        && state.as_ref().is_ok_and(|s| {
            s.owned_by_caller && s.phase == TunnelPhase::Connected && s.error.is_none()
        }) {
        read_tray_metrics(prefs).await
    } else {
        None
    };
    if lifecycle.busy.load(Ordering::Acquire) {
        return;
    }
    let (text, can_disconnect) = match state {
        Ok(state) => {
            let text = match state.phase {
                TunnelPhase::Connected if !state.owned_by_caller => {
                    "VPN включён другой учётной записью"
                }
                TunnelPhase::Connected if state.error.is_some() => {
                    "Доступность VPN не подтверждена"
                }
                TunnelPhase::Connected if proxy_mode => "HTTP/SOCKS прокси подключён",
                TunnelPhase::Connected => "VPN подключён",
                TunnelPhase::Connecting => "Подключаем VPN…",
                TunnelPhase::Disconnecting => "Отключаем VPN…",
                TunnelPhase::Failed if state.owned_by_caller => "Восстановление подключения",
                TunnelPhase::Failed => "VPN отключён после ошибки",
                TunnelPhase::Disconnected => "VPN не подключён",
            };
            (
                text,
                state.owned_by_caller
                    && matches!(
                        state.phase,
                        TunnelPhase::Connected | TunnelPhase::Connecting | TunnelPhase::Failed
                    ),
            )
        }
        Err(_) => ("Служба VPN недоступна", false),
    };
    let english = match text {
        "VPN включён другой учётной записью" => {
            "VPN belongs to another account"
        }
        "VPN подключён" => "VPN connected",
        "HTTP/SOCKS прокси подключён" => "HTTP/SOCKS proxy connected",
        "Доступность VPN не подтверждена" => {
            "VPN availability is unverified"
        }
        "Подключаем VPN…" => "Connecting VPN…",
        "Отключаем VPN…" => "Disconnecting VPN…",
        "Восстановление подключения" => "Recovering connection",
        "VPN отключён после ошибки" => "VPN disconnected after an error",
        "VPN не подключён" => "VPN disconnected",
        _ => "VPN service unavailable",
    };
    let text = localized(app, text, english);
    let menu_status = metrics.map_or_else(|| text.to_owned(), |m| format!("{text} · {m}"));
    let _ = lifecycle.status.set_text(&menu_status);
    let _ = lifecycle
        .open
        .set_text(localized(app, "Открыть Мотылёк", "Open Moth"));
    let _ = lifecycle
        .disconnect
        .set_text(localized(app, "Отключить VPN", "Disconnect VPN"));
    if let Ok(moth_ipc::Response {
        result: Reply::Guard(guard),
        ..
    }) = moth_ipc::ServiceClient::production()
        .call(Command::GuardStatus {})
        .await
    {
        lifecycle
            .guard_enabled
            .store(guard.enabled, Ordering::Release);
    }
    let guard = lifecycle.guard_enabled.load(Ordering::Acquire);
    let _ = lifecycle.quit.set_text(if guard {
        localized(
            app,
            "Выйти, сохранить блокировку",
            "Exit and keep network blocked",
        )
    } else {
        localized(app, "Выход", "Exit")
    });
    if let Some(tray) = &lifecycle.tray {
        let tooltip: String = format!("Moth — {menu_status}").chars().take(126).collect();
        let _ = tray.set_tooltip(Some(tooltip));
    }
    let _ = lifecycle.disconnect.set_enabled(can_disconnect);
    let _ = lifecycle.quit.set_enabled(true);
}

pub(super) fn menu_action(app: &AppHandle, id: &str) {
    match id {
        "moth-open" => show_main(app),
        "moth-disconnect" => request_action(app, false),
        "moth-quit" => request_action(app, true),
        _ => {}
    }
}

pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "moth-open", "Открыть Мотылёк", true, None::<&str>)?;
    let status = MenuItem::with_id(
        app,
        "moth-status",
        "Проверяем состояние VPN…",
        false,
        None::<&str>,
    )?;
    let disconnect =
        MenuItem::with_id(app, "moth-disconnect", "Отключить VPN", false, None::<&str>)?;
    let quit = MenuItem::with_id(app, "moth-quit", "Выход", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &status, &disconnect, &separator, &quit])?;
    let icon = app
        .default_window_icon()
        .ok_or_else(|| tauri::Error::AssetNotFound("window icon".into()))?
        .clone();
    let builder = TrayIconBuilder::with_id("moth-tray")
        .icon(icon)
        .tooltip("Мотылёк — проверяем состояние VPN…")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| menu_action(app, event.id.as_ref()))
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                show_main(tray.app_handle());
            }
        });
    #[cfg(target_os = "linux")]
    let tray = builder.build(app).ok();
    #[cfg(not(target_os = "linux"))]
    let tray = Some(builder.build(app)?);
    app.manage(DesktopLifecycle {
        guard_enabled: AtomicBool::new(false),
        controls: RwLock::new(()),
        busy: AtomicBool::new(false),
        allow_exit: AtomicBool::new(false),
        tray,
        #[cfg(target_os = "linux")]
        tray_available: AtomicBool::new(false),
        status,
        preferences: Mutex::new(None),
        open,
        disconnect,
        quit,
    });
    let app = app.handle().clone();
    #[cfg(target_os = "linux")]
    {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            loop {
                let present = tokio::time::timeout(Duration::from_millis(700), async {
                    let connection = zbus::Connection::session().await.ok()?;
                    let watcher = zbus::Proxy::new(
                        &connection,
                        "org.kde.StatusNotifierWatcher",
                        "/StatusNotifierWatcher",
                        "org.kde.StatusNotifierWatcher",
                    )
                    .await
                    .ok()?;
                    watcher
                        .get_property::<bool>("IsStatusNotifierHostRegistered")
                        .await
                        .ok()
                })
                .await
                .ok()
                .flatten()
                .unwrap_or(false);
                let lifecycle = app.state::<DesktopLifecycle>();
                let present = present && lifecycle.tray.is_some();
                let previous = lifecycle.tray_available.swap(present, Ordering::AcqRel);
                if previous
                    && !present
                    && app
                        .get_webview_window("main")
                        .is_some_and(|window| window.is_visible().ok() == Some(false))
                {
                    show_main(&app);
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        });
    }
    tauri::async_runtime::spawn(async move {
        loop {
            refresh(&app).await;
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
    Ok(())
}

pub fn run_event(app: &AppHandle, event: tauri::RunEvent) {
    match event {
        #[cfg(all(any(windows, target_os = "linux"), debug_assertions))]
        tauri::RunEvent::Ready => {
            crate::native_acceptance::start(app);
            crate::updater_acceptance::start(app);
        }
        tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } if label == "main" => {
            api.prevent_close();
            if let Some(window) = app.get_webview_window("main") {
                #[cfg(target_os = "linux")]
                if !app
                    .state::<DesktopLifecycle>()
                    .tray_available
                    .load(Ordering::Acquire)
                {
                    // With no real tray host keep a taskbar window. A failed
                    // minimize must leave it visible rather than losing access.
                    if window.minimize().is_err() {
                        let _ = window.show();
                    }
                    return;
                }
                let _ = window.hide();
            }
        }
        tauri::RunEvent::ExitRequested { api, .. } => {
            if let Some(lifecycle) = app.try_state::<DesktopLifecycle>() {
                if !lifecycle.allow_exit.load(Ordering::Acquire) {
                    api.prevent_exit();
                    request_action(app, true);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_metrics_only_show_requested_real_counters() {
        let sample = moth_ipc::TrafficSnapshot {
            session: "internal-session".into(),
            elapsed_seconds: 3661,
            uploaded_bytes: 4096,
            downloaded_bytes: 8,
            upload_per_second: Some(0),
            download_per_second: None,
            connections_total: 0,
            connections: vec![],
        };
        assert_eq!(
            tray_metrics(TrayPreferences::default(), &sample),
            "↓ 8 B ↑ 4.0 KiB"
        );
        let p = TrayPreferences {
            total: false,
            uptime: true,
            ..Default::default()
        };
        assert_eq!(tray_metrics(p, &sample), "1:01:01");
        let p = TrayPreferences { uptime: false, ..p };
        assert_eq!(tray_metrics(p, &sample), "");
        let mut sample = sample;
        sample.download_per_second = Some(1024);
        assert_eq!(tray_metrics(p, &sample), "↓ 1.0 KiB/s ↑ 0 B/s");
    }

    #[tokio::test]
    async fn exit_disconnects_owner_and_requires_confirmation() {
        let mut calls = 0;
        stop_owned_with(|command| {
            calls += 1;
            let state = match command {
                Command::TunnelStatus {} => TunnelState {
                    phase: TunnelPhase::Connected,
                    owned_by_caller: true,
                    error: None,
                },
                Command::Disconnect {} => TunnelState::default(),
                _ => panic!("unexpected command"),
            };
            std::future::ready(Ok(state))
        })
        .await
        .unwrap();
        assert_eq!(calls, 2);
        assert!(stop_owned_with(|_| std::future::ready(Ok(TunnelState {
            phase: TunnelPhase::Connected,
            owned_by_caller: true,
            error: None
        })))
        .await
        .is_err());
    }
    #[tokio::test]
    async fn exit_leaves_other_accounts_alone_and_fails_closed_on_pipe_errors() {
        let mut calls = 0;
        stop_owned_with(|_| {
            calls += 1;
            std::future::ready(Ok(TunnelState {
                phase: TunnelPhase::Connected,
                owned_by_caller: false,
                error: None,
            }))
        })
        .await
        .unwrap();
        assert_eq!(calls, 1);
        assert!(
            stop_owned_with(|_| std::future::ready(Err(IpcError::Unavailable)))
                .await
                .is_err()
        );
    }
}
