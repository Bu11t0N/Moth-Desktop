//! Explicit single-server actions. Never send a URI, credential, or engine config
//! to the webview. A QR matrix is a secret and must be cleared on dismissal.
use super::{mutate, AppState, Snapshot};
use moth_core::{share_link, Profile, ServerChange};
use serde::Serialize;
use std::sync::Mutex;
use uuid::Uuid;
use zeroize::Zeroizing;

pub(crate) fn copy_text(text: &str) -> Result<(), String> {
    // X11/Wayland require a live owner after the command returns.
    static OWNER: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);
    let mut owner = OWNER.lock().map_err(|_| "clipboardUnavailable")?;
    if owner.is_none() {
        *owner = Some(arboard::Clipboard::new().map_err(|_| "clipboardUnavailable")?);
    }
    let setter = owner.as_mut().ok_or("clipboardUnavailable")?.set();
    #[cfg(windows)]
    let setter = arboard::SetExtWindows::exclude_from_monitoring(setter);
    #[cfg(target_os = "linux")]
    let setter = arboard::SetExtLinux::exclude_from_history(setter);
    setter.text(text).map_err(|_| "clipboardUnavailable".into())
}

fn with_profile<T>(
    state: &AppState,
    id: Uuid,
    f: impl FnOnce(&Profile) -> Result<T, &'static str>,
) -> Result<T, String> {
    let library = state.library.lock().map_err(|_| "storageUnavailable")?;
    let profile = library
        .profiles
        .iter()
        .find(|p| p.id == id)
        .ok_or("serverMissing")?;
    f(profile).map_err(str::to_owned)
}

#[tauri::command]
pub fn server_edit_template(id: Uuid, state: tauri::State<AppState>) -> Result<String, String> {
    with_profile(&state, id, Profile::edit_template)
}

#[tauri::command]
pub fn save_server_edit(
    id: Uuid,
    original: String,
    input: String,
    duplicate: bool,
    state: tauri::State<AppState>,
) -> Result<Snapshot, String> {
    mutate(&state, |library| {
        let current = library
            .profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or("serverMissing")?;
        if current.edit_template()? != original {
            return Err("serverChanged".into());
        }
        let edit = if duplicate {
            ServerChange::Duplicate(&input)
        } else {
            ServerChange::Edit(&input)
        };
        library.change_server(id, edit)?;
        library.validate().map_err(str::to_owned)
    })
}

#[tauri::command]
pub fn rename_server(
    id: Uuid,
    name: String,
    state: tauri::State<AppState>,
) -> Result<Snapshot, String> {
    mutate(&state, |library| {
        library.change_server(id, ServerChange::Rename(&name))?;
        library.validate().map_err(str::to_owned)
    })
}

#[derive(Serialize)]
pub struct Matrix {
    width: usize,
    cells: Vec<u8>,
}

fn matrix(link: &str) -> Result<Matrix, &'static str> {
    use qrcode::{Color, QrCode};
    let qr = QrCode::new(link.as_bytes()).map_err(|_| "qrTooLarge")?;
    Ok(Matrix {
        width: qr.width(),
        cells: qr
            .into_colors()
            .into_iter()
            .map(|c| u8::from(c == Color::Dark))
            .collect(),
    })
}

#[tauri::command]
pub fn export_server(
    id: Uuid,
    qr: bool,
    confirmed: bool,
    state: tauri::State<AppState>,
) -> Result<Option<Matrix>, String> {
    if !confirmed {
        return Err("confirmationRequired".into());
    }
    let link = Zeroizing::new(with_profile(&state, id, share_link)?);
    if qr {
        matrix(&link).map(Some).map_err(str::to_owned)
    } else {
        copy_text(&link)?;
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bounded_qr_is_square_and_rejects_oversize_payload() {
        let code = super::matrix("trojan://synthetic@example.test:443").unwrap();
        assert_eq!(code.width * code.width, code.cells.len());
        assert_eq!(&code.cells[..7], &[1; 7]);
        assert!(super::matrix(&"a".repeat(16_384)).is_err());
    }
}
