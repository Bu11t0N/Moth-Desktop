//! Structured stage events only. No API accepts arbitrary log text, URLs,
//! profile identifiers, HWID, raw configurations, OS usernames or file paths.
use crate::AppState;
use serde::Serialize;
use std::{
    collections::VecDeque,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::Manager;
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Code {
    ServiceSample,
    CounterSample,
    ConnectStarted,
    ConnectVerified,
    ConnectFailed,
    CheckFailed,
    Disconnected,
    DisconnectStarted,
    Recovering,
    ServiceUnavailable,
    ImportSucceeded,
    ImportPartial,
    ImportFailed,
    ProbeSucceeded,
    ProbeError,
    SubscriptionStarted,
    SubscriptionSucceeded,
    SubscriptionPartial,
    SubscriptionFailed,
    UpdateCheck,
    UpdateAvailable,
    UpdateCurrent,
    UpdateDownload,
    UpdateCancelled,
    UpdateReady,
    UpdateRequested,
    UpdateInstall,
    UpdateSuccess,
    UpdateFailed,
    StorageFailed,
    GuardEnable,
    GuardRelease,
    GuardVerified,
    GuardFailed,
    AutostartEnabled,
    AutostartDisabled,
    AutostartFailed,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub at: u64,
    pub level: &'static str,
    pub category: &'static str,
    pub code: Code,
    pub reason: Option<moth_ipc::ErrorCode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_ms: Option<u64>,
}
#[derive(Clone, Copy, Default, PartialEq, PartialOrd, serde::Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CaptureLevel {
    Off,
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Verbose,
}
impl CaptureLevel {
    fn label(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Error => "error",
            Self::Warn => "warning",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Verbose => "verbose",
        }
    }
}
#[derive(Default)]
struct Inner {
    events: VecDeque<Event>,
    capture: CaptureLevel,
    last_tunnel: Option<(moth_ipc::TunnelPhase, Option<moth_ipc::ErrorCode>)>,
    available: Option<bool>,
    last_update: Option<Code>,
}
#[derive(Default)]
pub struct Journal(Mutex<Inner>);
impl Journal {
    pub fn probe(&self, result: Result<u64, Option<moth_ipc::ErrorCode>>) {
        if let Ok(mut inner) = self.0.lock() {
            match result {
                Ok(ms) => append(&mut inner, Code::ProbeSucceeded, None, Some(ms)),
                Err(reason) => push(&mut inner, Code::ProbeError, reason),
            }
        }
    }

    fn update_phase(&self, phase: &str) {
        let code = match phase {
            "checking" => Code::UpdateCheck,
            "available" => Code::UpdateAvailable,
            "current" => Code::UpdateCurrent,
            "downloading" => Code::UpdateDownload,
            "cancelled" => Code::UpdateCancelled,
            "ready" => Code::UpdateReady,
            "authorizing" => Code::UpdateRequested,
            "installing" => Code::UpdateInstall,
            "complete" | "installed" | "success" => Code::UpdateSuccess,
            "error" => Code::UpdateFailed,
            _ => return,
        };
        if let Ok(mut inner) = self.0.lock() {
            if inner.last_update != Some(code) {
                push(&mut inner, code, None);
                inner.last_update = Some(code);
            }
        }
    }

    pub fn record(&self, code: Code, reason: Option<moth_ipc::ErrorCode>) {
        if let Ok(mut inner) = self.0.lock() {
            push(&mut inner, code, reason);
        }
    }
    pub fn observe(&self, state: Option<&moth_ipc::TunnelState>) {
        let Ok(mut inner) = self.0.lock() else {
            return;
        };
        if let Some(state) = state {
            let current = (state.phase, state.error);
            if inner.last_tunnel != Some(current) || inner.available != Some(true) {
                let code = if state.phase == moth_ipc::TunnelPhase::Failed && state.owned_by_caller
                {
                    Code::Recovering
                } else if state.phase == moth_ipc::TunnelPhase::Connected && state.error.is_some() {
                    Code::CheckFailed
                } else if state.error.is_some() {
                    Code::ConnectFailed
                } else {
                    match state.phase {
                        moth_ipc::TunnelPhase::Connected => Code::ConnectVerified,
                        moth_ipc::TunnelPhase::Connecting => Code::ConnectStarted,
                        moth_ipc::TunnelPhase::Failed => Code::Recovering,
                        moth_ipc::TunnelPhase::Disconnecting => Code::DisconnectStarted,
                        _ => Code::Disconnected,
                    }
                };
                push(&mut inner, code, state.error);
                inner.last_tunnel = Some(current);
            }
            inner.available = Some(true);
        } else if inner.available != Some(false) {
            push(&mut inner, Code::ServiceUnavailable, None);
            inner.available = Some(false);
        }
    }
}
fn push(inner: &mut Inner, code: Code, reason: Option<moth_ipc::ErrorCode>) {
    append(inner, code, reason, None);
}
fn append(
    inner: &mut Inner,
    code: Code,
    reason: Option<moth_ipc::ErrorCode>,
    latency_ms: Option<u64>,
) {
    let category = match code {
        Code::ImportSucceeded | Code::ImportPartial | Code::ImportFailed => "import",
        Code::ProbeSucceeded | Code::ProbeError => "probe",
        Code::SubscriptionStarted
        | Code::SubscriptionSucceeded
        | Code::SubscriptionPartial
        | Code::SubscriptionFailed => "subscription",
        Code::UpdateCheck
        | Code::UpdateAvailable
        | Code::UpdateCurrent
        | Code::UpdateDownload
        | Code::UpdateCancelled
        | Code::UpdateReady
        | Code::UpdateRequested
        | Code::UpdateInstall
        | Code::UpdateSuccess
        | Code::UpdateFailed => "update",
        Code::StorageFailed => "storage",
        Code::AutostartEnabled | Code::AutostartDisabled | Code::AutostartFailed => "startup",
        Code::GuardEnable | Code::GuardRelease | Code::GuardVerified | Code::GuardFailed => "guard",
        _ => "connection",
    };
    let level = match code {
        Code::ServiceSample => CaptureLevel::Debug,
        Code::CounterSample => CaptureLevel::Verbose,
        Code::ConnectFailed
        | Code::ImportFailed
        | Code::ProbeError
        | Code::SubscriptionFailed
        | Code::UpdateFailed
        | Code::StorageFailed
        | Code::GuardFailed
        | Code::AutostartFailed => CaptureLevel::Error,
        Code::ServiceUnavailable
        | Code::Recovering
        | Code::CheckFailed
        | Code::ImportPartial
        | Code::SubscriptionPartial => CaptureLevel::Warn,
        _ => CaptureLevel::Info,
    };
    if level > inner.capture {
        return;
    }
    inner.events.push_back(Event {
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        level: level.label(),
        category,
        code,
        reason,
        latency_ms,
    });
    while inner.events.len() > 256 {
        inner.events.pop_front();
    }
}
pub fn record(app: &tauri::AppHandle, code: Code) {
    if let Some(state) = app.try_state::<AppState>() {
        state.diagnostics.record(code, None);
    }
}
pub fn observe(app: &tauri::AppHandle, state: Option<&moth_ipc::TunnelState>) {
    if let Some(app_state) = app.try_state::<AppState>() {
        app_state.diagnostics.observe(state);
    }
}
pub fn update(app: &tauri::AppHandle, phase: &str) {
    if let Some(state) = app.try_state::<AppState>() {
        state.diagnostics.update_phase(phase);
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub version: &'static str,
    pub platform: &'static str,
    pub events: Vec<Event>,
}
#[tauri::command]
pub fn diagnostic_snapshot(state: tauri::State<AppState>) -> Result<Snapshot, String> {
    let inner = state
        .diagnostics
        .0
        .lock()
        .map_err(|_| "Журнал недоступен")?;
    Ok(Snapshot {
        version: env!("CARGO_PKG_VERSION"),
        platform: std::env::consts::OS,
        events: inner.events.iter().cloned().collect(),
    })
}
#[tauri::command]
pub fn clear_diagnostics(state: tauri::State<AppState>) -> Result<Snapshot, String> {
    state
        .diagnostics
        .0
        .lock()
        .map_err(|_| "Журнал недоступен")?
        .events
        .clear();
    diagnostic_snapshot(state)
}
#[tauri::command]
pub fn set_diagnostic_level(
    level: CaptureLevel,
    state: tauri::State<AppState>,
) -> Result<(), &'static str> {
    state
        .diagnostics
        .0
        .lock()
        .map_err(|_| "journalUnavailable")?
        .capture = level;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_level_filters_new_events_without_removing_prior_events() {
        let journal = Journal::default();
        journal.record(Code::CounterSample, None);
        journal.record(Code::ConnectStarted, None);
        journal.0.lock().unwrap().capture = CaptureLevel::Off;
        journal.record(Code::ConnectFailed, None);
        journal.0.lock().unwrap().capture = CaptureLevel::Debug;
        journal.record(Code::ServiceSample, None);
        journal.record(Code::CounterSample, None);
        let inner = journal.0.lock().unwrap();
        assert_eq!(inner.events.len(), 2);
        assert_eq!(inner.events[1].level, "debug");
    }
    #[test]
    fn probes_expose_only_timing_or_a_typed_error() {
        let journal = Journal::default();
        journal.probe(Ok(42));
        journal.probe(Err(Some(moth_ipc::ErrorCode::ProbeTls)));
        journal.probe(Err(None));
        let inner = journal.0.lock().unwrap();
        let events = serde_json::to_value(&inner.events).unwrap();
        assert_eq!(events[0]["latencyMs"], 42);
        assert_eq!(events[0]["code"], "probeSucceeded");
        assert_eq!(events[0]["category"], "probe");
        assert_eq!(events[1]["code"], "probeError");
        assert_eq!(events[1]["level"], "error");
        assert_eq!(events[1]["reason"], "probeTls");
        assert!(events[1].get("latencyMs").is_none());
        assert!(events[2]["reason"].is_null());
    }

    #[test]
    fn update_progress_records_stage_changes_not_bytes_or_messages() {
        let journal = Journal::default();
        for phase in [
            "checking",
            "available",
            "downloading",
            "downloading",
            "cancelled",
            "https://private.invalid/?token=sample-secret",
            "downloading",
            "ready",
            "authorizing",
        ] {
            journal.update_phase(phase);
        }
        let inner = journal.0.lock().unwrap();
        let events = serde_json::to_value(&inner.events).unwrap();
        let codes: Vec<_> = events
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["code"].as_str().unwrap())
            .collect();
        assert_eq!(
            codes,
            [
                "updateCheck",
                "updateAvailable",
                "updateDownload",
                "updateCancelled",
                "updateDownload",
                "updateReady",
                "updateRequested"
            ]
        );
        assert!(!events.to_string().contains("sample-secret"));
    }

    #[test]
    fn bounded_events_have_no_free_text_or_sensitive_context() {
        let journal = Journal::default();
        for _ in 0..300 {
            journal.record(Code::SubscriptionFailed, None);
        }
        let inner = journal.0.lock().unwrap();
        assert_eq!(inner.events.len(), 256);
        let event = serde_json::to_value(inner.events.front().unwrap()).unwrap();
        let fields = event.as_object().unwrap();
        assert_eq!(fields.len(), 5);
        assert!(
            fields.get("url").is_none()
                && fields.get("hwid").is_none()
                && fields.get("path").is_none()
        );
    }
}
