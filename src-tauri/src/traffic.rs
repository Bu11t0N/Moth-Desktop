use crate::{mutate, AppState};
use moth_core::history::{safe_process_name, ByteCounts, DailyUsage};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};
use std::{
    sync::Mutex,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::Manager;
#[derive(Default)]
pub struct TrafficState(Mutex<Sampling>);
#[derive(Default)]
struct Sampling {
    last: Option<Instant>,
    session: String,
    flows: HashMap<uuid::Uuid, (String, ByteCounts)>,
    revision: u64,
}
impl Sampling {
    fn sample_apps(
        &mut self,
        snapshot: &moth_ipc::TrafficSnapshot,
        enabled: bool,
    ) -> BTreeMap<String, ByteCounts> {
        let mut deltas: BTreeMap<String, ByteCounts> = BTreeMap::new();
        let mut next = HashMap::new();
        if enabled {
            for flow in snapshot.connections.iter().take(128) {
                let (Some(token), Some(name)) = (flow.token, flow.process.as_deref()) else {
                    continue;
                };
                if !safe_process_name(name) {
                    continue;
                }
                let name = if cfg!(windows) {
                    name.to_ascii_lowercase()
                } else {
                    name.to_owned()
                };
                let bytes = ByteCounts {
                    upload: flow.uploaded_bytes,
                    download: flow.downloaded_bytes,
                };
                if self.session == snapshot.session && !next.contains_key(&token) {
                    if let Some((known, before)) =
                        self.flows.get(&token).filter(|(known, _)| known == &name)
                    {
                        let amount = deltas.entry(known.clone()).or_default();
                        *amount = amount.plus(bytes.delta(*before));
                    }
                }
                next.insert(token, (name, bytes));
            }
        }
        self.session.clone_from(&snapshot.session);
        self.flows = next;
        deltas
    }
}
fn epoch_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistorySummary {
    pub enabled: bool,
    pub track_apps: bool,
    pub daily: Vec<DailyUsage>,
    pub entries: Vec<HistoryRow>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryRow {
    pub first_seen: u64,
    pub last_seen: u64,
    pub uploaded_bytes: u64,
    pub downloaded_bytes: u64,
}
#[tauri::command]
pub fn traffic_history(state: tauri::State<AppState>) -> Result<HistorySummary, String> {
    let library = state.library.lock().map_err(|_| "Хранилище недоступно")?;
    let now = epoch_now();
    let day = now / 86400;
    Ok(HistorySummary {
        enabled: library.traffic_history.enabled,
        track_apps: library.traffic_history.track_apps,
        daily: library
            .traffic_history
            .daily
            .iter()
            .filter(|entry| day >= entry.day && day - entry.day < 90)
            .cloned()
            .collect(),
        entries: library
            .traffic_history
            .entries
            .iter()
            .filter(|entry| now.saturating_sub(entry.last_seen) < 90 * 86400)
            .map(|e| HistoryRow {
                first_seen: e.first_seen,
                last_seen: e.last_seen,
                uploaded_bytes: e.uploaded_bytes,
                downloaded_bytes: e.downloaded_bytes,
            })
            .collect(),
    })
}
#[tauri::command]
pub fn set_traffic_history(
    enabled: bool,
    clear: bool,
    track_apps: Option<bool>,
    state: tauri::State<AppState>,
    traffic: tauri::State<TrafficState>,
) -> Result<HistorySummary, String> {
    let mut sampling = traffic.0.lock().map_err(|_| "Хранилище недоступно")?;
    mutate(&state, |library| {
        library.traffic_history.set_enabled(enabled);
        if let Some(track) = track_apps {
            library.traffic_history.track_apps = track;
        }
        if clear {
            library.traffic_history.clear();
        }
        Ok(())
    })?;
    let revision = sampling.revision.wrapping_add(1);
    *sampling = Sampling {
        revision,
        ..Default::default()
    };
    traffic_history(state)
}
#[tauri::command]
pub async fn close_flows(session: String, tokens: Vec<uuid::Uuid>) -> Result<usize, String> {
    #[cfg(any(windows, target_os = "linux"))]
    if let Ok(response) = moth_ipc::ServiceClient::production()
        .call(moth_ipc::Command::CloseFlows { session, tokens })
        .await
    {
        if let moth_ipc::Reply::FlowsClosed { count } = response.result {
            return Ok(count);
        }
    }
    Err("flowsUnavailable".into())
}
// Home exposes only totals, never connection rows or the session ID. Do not call
// traffic_snapshot: its history sampler is restricted to the Traffic page.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSummary {
    bytes_per_second: Option<u64>,
    total_bytes: u64,
    elapsed_seconds: u64,
}

impl From<&moth_ipc::TrafficSnapshot> for SessionSummary {
    fn from(sample: &moth_ipc::TrafficSnapshot) -> Self {
        Self {
            bytes_per_second: sample
                .upload_per_second
                .zip(sample.download_per_second)
                .map(|(up, down)| up.saturating_add(down)),
            total_bytes: sample
                .uploaded_bytes
                .saturating_add(sample.downloaded_bytes),
            elapsed_seconds: sample.elapsed_seconds,
        }
    }
}

#[tauri::command]
pub async fn session_summary(app: tauri::AppHandle) -> Option<SessionSummary> {
    let main = app.get_webview_window("main")?;
    if !main.is_visible().ok()? || !main.is_focused().ok()? {
        return None;
    }
    #[cfg(any(windows, target_os = "linux"))]
    {
        let reply = tokio::time::timeout(
            Duration::from_secs(2),
            moth_ipc::ServiceClient::production().call(moth_ipc::Command::Traffic {}),
        )
        .await
        .ok()?
        .ok()?;
        if let moth_ipc::Reply::Traffic(sample) = reply.result {
            return Some(SessionSummary::from(&sample));
        }
    }
    None
}

#[tauri::command]
pub async fn traffic_snapshot(app: tauri::AppHandle) -> Result<moth_ipc::TrafficSnapshot, String> {
    if app
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().ok() != Some(true) || w.is_focused().ok() != Some(true))
    {
        return Err("Измерения приостановлены для неактивного окна".into());
    }
    #[cfg(any(windows, target_os = "linux"))]
    {
        let client = moth_ipc::ServiceClient::production();
        let reply = match client.call(moth_ipc::Command::InspectFlows {}).await {
            Ok(reply) => reply,
            Err(_) => client
                .call(moth_ipc::Command::Traffic {})
                .await
                .map_err(|_| "Счётчики службы недоступны")?,
        };
        let moth_ipc::Reply::Traffic(snapshot) = reply.result else {
            return Err("Нет доступных счётчиков вашей активной сессии".into());
        };
        let maybe_save = {
            let sample_state = app.state::<TrafficState>();
            let mut sampling = sample_state.0.lock().map_err(|_| "Хранилище недоступно")?;
            let history = app.state::<AppState>();
            let library = history.library.lock().map_err(|_| "Хранилище недоступно")?;
            let prefs = &library.traffic_history;
            if prefs.enabled
                && sampling
                    .last
                    .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
            {
                sampling.last = Some(Instant::now());
                let apps = sampling.sample_apps(&snapshot, prefs.track_apps);
                Some((sampling.revision, apps))
            } else {
                None
            }
        };
        if let Some((revision, apps)) = maybe_save {
            let session = snapshot.session.clone();
            let bytes = ByteCounts {
                upload: snapshot.uploaded_bytes,
                download: snapshot.downloaded_bytes,
            };
            let handle = app.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let sample_state = handle.state::<TrafficState>();
                let sampling = sample_state.0.lock().map_err(|_| "Хранилище недоступно")?;
                if sampling.revision != revision {
                    return Ok(());
                }
                let state = handle.state::<AppState>();
                mutate(&state, |library| {
                    library
                        .traffic_history
                        .observe_apps(&session, bytes, epoch_now(), &apps)
                        .map_err(str::to_owned)
                })
                .map(|_| ())
            })
            .await
            .map_err(|_| "Не удалось сохранить измерение")??;
        }
        crate::diagnostics::record(&app, crate::diagnostics::Code::CounterSample);
        Ok(snapshot)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        drop(app);
        Err("Статистика недоступна на этой платформе".into())
    }
}
static CLIENT_STARTED: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
pub fn start_clock() {
    CLIENT_STARTED.get_or_init(Instant::now);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceSample {
    cpu_ms: u64,
    uptime_ms: u64,
}
#[tauri::command]
pub fn resource_snapshot() -> Result<ResourceSample, &'static str> {
    Ok(ResourceSample {
        cpu_ms: cpu_millis().ok_or("resourceCountersUnavailable")?,
        uptime_ms: u64::try_from(
            CLIENT_STARTED
                .get_or_init(Instant::now)
                .elapsed()
                .as_millis(),
        )
        .unwrap_or(u64::MAX),
    })
}
#[cfg(target_os = "linux")]
fn cpu_millis() -> Option<u64> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // CLOCK_PROCESS_CPUTIME_ID measures this process, not its children.
    if unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut time) } != 0 {
        return None;
    }
    Some(
        u64::try_from(time.tv_sec)
            .ok()?
            .saturating_mul(1000)
            .saturating_add(u64::try_from(time.tv_nsec).ok()? / 1_000_000),
    )
}
#[cfg(windows)]
fn cpu_millis() -> Option<u64> {
    use windows_sys::Win32::Foundation::{FILETIME, HANDLE};
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> HANDLE;
        fn GetProcessTimes(
            process: HANDLE,
            creation: *mut FILETIME,
            exit: *mut FILETIME,
            kernel: *mut FILETIME,
            user: *mut FILETIME,
        ) -> i32;
    }
    let blank = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut creation, mut exit, mut kernel, mut user) = (blank, blank, blank, blank);
    // GetCurrentProcess returns a pseudohandle and all output pointers are writable.
    if unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    } == 0
    {
        return None;
    }
    let ticks =
        |value: FILETIME| (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime);
    Some(ticks(kernel).saturating_add(ticks(user)) / 10_000)
}
#[cfg(not(any(windows, target_os = "linux")))]
fn cpu_millis() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn home_summary_only_exposes_totals_and_requires_both_rates() {
        let mut sample = moth_ipc::TrafficSnapshot {
            session: "hidden".into(),
            elapsed_seconds: 30,
            uploaded_bytes: 32,
            downloaded_bytes: 68,
            upload_per_second: None,
            download_per_second: Some(12),
            connections_total: 4,
            connections: vec![],
        };
        let summary = serde_json::to_value(SessionSummary::from(&sample)).unwrap();
        assert_eq!(
            summary,
            serde_json::json!({"elapsedSeconds":30,"totalBytes":100,"bytesPerSecond":null})
        );
        sample.upload_per_second = Some(8);
        assert_eq!(SessionSummary::from(&sample).bytes_per_second, Some(20));
    }
}
