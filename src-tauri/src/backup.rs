//! Backups stay native until encrypted. Preview returns counts and an opaque,
//! expiring token; a concurrent library change invalidates confirmation/undo.
use crate::{mutate, AppState, Snapshot};
use moth_core::{BackupSummary, DecodedBackup, Library};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::Manager;
use uuid::Uuid;

#[derive(Default)]
pub struct BackupState(Mutex<Transactions>);
#[derive(Default)]
struct Transactions {
    loading: bool,
    preview: Option<Staged<DecodedBackup>>,
    undo: Option<Staged<Library>>,
}
struct Staged<T> {
    token: Uuid,
    base: [u8; 32],
    library: T,
    created: Instant,
}
impl<T> Staged<T> {
    fn valid(&self, token: Uuid, library: &Library) -> Result<(), String> {
        if self.token != token || self.created.elapsed() > Duration::from_secs(600) {
            return Err("Предварительный просмотр истёк. Откройте копию заново".into());
        }
        if self.base != fingerprint(library)? {
            return Err("Библиотека изменилась. Повторите предварительный просмотр".into());
        }
        Ok(())
    }
}
fn fingerprint(library: &Library) -> Result<[u8; 32], String> {
    let data = zeroize::Zeroizing::new(
        serde_json::to_vec(library).map_err(|_| "Не удалось проверить библиотеку")?,
    );
    Ok(Sha256::digest(data.as_slice()).into())
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    token: Uuid,
    summary: BackupSummary,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Restored {
    snapshot: Snapshot,
    undo_token: Uuid,
}

#[tauri::command]
pub async fn export_backup(password: String, app: tauri::AppHandle) -> Result<String, String> {
    let password = zeroize::Zeroizing::new(password);
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let library = state
            .library
            .lock()
            .map_err(|_| "Хранилище недоступно")?
            .clone();
        moth_core::export_backup(&library, &password).map_err(str::to_owned)
    })
    .await
    .map_err(|_| "Не удалось создать резервную копию".to_owned())?
}

#[tauri::command]
pub async fn preview_backup(
    text: String,
    password: String,
    app: tauri::AppHandle,
) -> Result<Preview, String> {
    let text = zeroize::Zeroizing::new(text);
    let password = zeroize::Zeroizing::new(password);
    if text.len() > 8 * 1024 * 1024 || password.len() > 1024 {
        return Err("Резервная копия слишком большая".into());
    }
    // Capture before KDF work, so a scheduled refresh during decryption cannot
    // be overwritten by a previously prepared replacement.
    let base = fingerprint(
        &*app
            .state::<AppState>()
            .library
            .lock()
            .map_err(|_| "Хранилище недоступно")?,
    )?;
    let token = Uuid::new_v4();
    {
        let backups = app.state::<BackupState>();
        let mut transactions = backups.0.lock().map_err(|_| "Хранилище недоступно")?;
        if transactions.loading {
            return Err("Дождитесь обработки резервной копии".into());
        }
        transactions.preview = None;
        transactions.loading = true;
    }
    let handle = app.clone();
    let outcome = tauri::async_runtime::spawn_blocking(move || {
        let decoded = moth_core::read_backup(&text, &password).map_err(str::to_owned)?;
        let summary = decoded.summary();
        let backups = handle.state::<BackupState>();
        let mut transactions = backups.0.lock().map_err(|_| "Хранилище недоступно")?;
        transactions.preview = Some(Staged {
            token,
            base,
            library: decoded,
            created: Instant::now(),
        });
        Ok(Preview { token, summary })
    })
    .await;
    app.state::<BackupState>()
        .0
        .lock()
        .map_err(|_| "Хранилище недоступно")?
        .loading = false;
    outcome.map_err(|_| "Не удалось прочитать резервную копию".to_owned())?
}

#[tauri::command]
pub fn discard_backup(token: Uuid, state: tauri::State<BackupState>) -> Result<(), String> {
    let mut transactions = state.0.lock().map_err(|_| "Хранилище недоступно")?;
    if transactions
        .preview
        .as_ref()
        .is_some_and(|p| p.token == token)
    {
        transactions.preview = None;
    }
    Ok(())
}

fn may_restore(phase: moth_ipc::TunnelPhase, owned: bool) -> bool {
    use moth_ipc::TunnelPhase::*;
    phase == Disconnected || phase == Failed && !owned
}

async fn with_restore_gates<T>(
    app: &tauri::AppHandle,
    action: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let lifecycle = app.state::<crate::tray::DesktopLifecycle>();
    let _controls = lifecycle
        .controls
        .try_write()
        .map_err(|_| "Перед восстановлением отключите VPN и завершите проверки")?;
    let state = app.state::<AppState>();
    // Reserve all slots so a probe blocks restore and vice versa.
    let _probe = state
        .probe_gate
        .try_acquire_many(moth_core::MAX_PARALLEL_PROBES.into())
        .map_err(|_| "Перед восстановлением отключите VPN и завершите проверки")?;
    let _subscriptions = crate::subscriptions::lock_refresh(&state)?;
    if lifecycle.busy.load(std::sync::atomic::Ordering::Acquire) {
        return Err("Дождитесь отключения VPN".into());
    }
    match crate::tunnel_call(moth_ipc::Command::ConnectionStatus {}).await {
        Ok(status) if may_restore(status.phase, status.owned_by_caller) => {}
        Ok(_) => return Err("Перед восстановлением отключите VPN и завершите проверки".into()),
        Err(_) =>
        {
            #[cfg(any(windows, target_os = "linux"))]
            if !matches!(moth_ipc::service_is_stopped(), Ok(true)) {
                return Err("Не удалось подтвердить, что VPN отключён".into());
            }
        }
    }
    action()
}

#[tauri::command]
pub async fn confirm_backup(
    token: Uuid,
    replace: bool,
    app: tauri::AppHandle,
) -> Result<Restored, String> {
    with_restore_gates(&app, || restore(token, replace, &app)).await
}

fn restore(token: Uuid, replace: bool, app: &tauri::AppHandle) -> Result<Restored, String> {
    let state = app.state::<AppState>();
    let backups = app.state::<BackupState>();
    let mut transactions = backups.0.lock().map_err(|_| "Хранилище недоступно")?;
    if transactions.loading
        || transactions
            .preview
            .as_ref()
            .is_none_or(|p| p.token != token)
    {
        return Err("Откройте резервную копию заново".into());
    }
    let staged = transactions
        .preview
        .take()
        .ok_or("Откройте резервную копию заново")?;
    let undo_token = Uuid::new_v4();
    let mut undo = None;
    let snapshot = mutate(&state, |library| {
        staged.valid(token, library)?;
        let next = staged
            .library
            .restore_into(library, replace)
            .map_err(str::to_owned)?;
        undo = Some(Staged {
            token: undo_token,
            base: fingerprint(&next)?,
            library: library.clone(),
            created: Instant::now(),
        });
        *library = next;
        Ok(())
    })?;
    transactions.undo = undo;
    Ok(Restored {
        snapshot,
        undo_token,
    })
}

#[tauri::command]
pub async fn undo_backup(token: Uuid, app: tauri::AppHandle) -> Result<Snapshot, String> {
    with_restore_gates(&app, || {
        let state = app.state::<AppState>();
        let backups = app.state::<BackupState>();
        let mut transactions = backups.0.lock().map_err(|_| "Хранилище недоступно")?;
        if transactions
            .undo
            .as_ref()
            .is_none_or(|undo| undo.token != token)
        {
            return Err("Нет доступной отмены восстановления".into());
        }
        let staged = transactions.undo.take().expect("checked token");
        mutate(&state, |library| {
            staged.valid(token, library)?;
            *library = staged.library;
            Ok(())
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirmation_and_undo_refuse_stale_library_or_expired_token() {
        let mut library = Library::default();
        let token = Uuid::new_v4();
        let mut staged = Staged {
            token,
            base: fingerprint(&library).unwrap(),
            library: library.clone(),
            created: Instant::now(),
        };
        assert!(staged.valid(token, &library).is_ok());
        assert!(staged.valid(Uuid::new_v4(), &library).is_err());
        library.add(moth_core::import_links("trojan://synthetic@example.com:443").unwrap());
        assert!(staged.valid(token, &library).is_err());
        staged.base = fingerprint(&library).unwrap();
        staged.created = Instant::now() - Duration::from_secs(601);
        assert!(staged.valid(token, &library).is_err());
    }

    #[test]
    fn restoration_refuses_active_or_recovering_tunnel() {
        use moth_ipc::TunnelPhase::*;
        assert!(may_restore(Disconnected, false));
        assert!(may_restore(Failed, false));
        assert!(!may_restore(Failed, true));
        for phase in [Connecting, Connected, Disconnecting] {
            assert!(!may_restore(phase, true));
            assert!(!may_restore(phase, false));
        }
    }
}
