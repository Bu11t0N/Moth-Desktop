//! Resolve explicitly chosen executable paths as the desktop user, never as the VPN service.
use moth_core::{ConnectionSettings, SplitMode};

/// Unknown processes remain in the tunnel. Stale or foreign paths in "only"
/// mode must not make all known programs bypass it.
pub fn verify_only_apps(settings: &mut ConnectionSettings) -> Result<(), &'static str> {
    if settings.split_mode != SplitMode::Only || settings.split_apps.is_empty() {
        return Ok(());
    }
    const MISSING: &str =
        "В режиме «Только выбранные» укажите существующие исполняемые файлы этой ОС";
    for entry in &mut settings.split_apps {
        let path = std::path::Path::new(entry);
        if !path.is_absolute() {
            return Err(MISSING);
        }
        let canonical = std::fs::canonicalize(path).map_err(|_| MISSING)?;
        let metadata = std::fs::metadata(&canonical).map_err(|_| MISSING)?;
        if !metadata.is_file() {
            return Err(MISSING);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return Err(MISSING);
            }
        }
        #[cfg(windows)]
        if !canonical
            .extension()
            .and_then(|part| part.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err(MISSING);
        }
        let canonical = canonical.to_str().ok_or(MISSING)?;
        #[cfg(windows)]
        let canonical = canonical.strip_prefix(r"\\?\").unwrap_or(canonical);
        *entry = canonical.to_owned();
    }
    settings.validate()
}

#[test]
fn only_mode_never_applies_a_missing_or_foreign_executable() {
    let mut policy = ConnectionSettings::default();
    assert!(verify_only_apps(&mut policy).is_ok());
    policy.split_mode = SplitMode::Only;
    assert!(verify_only_apps(&mut policy).is_ok());
    policy.split_apps = vec!["com.example.mobile".into()];
    assert!(verify_only_apps(&mut policy).is_err());
    policy.split_apps = vec![std::env::current_exe()
        .unwrap()
        .to_string_lossy()
        .into_owned()];
    assert!(verify_only_apps(&mut policy).is_ok());
    policy.split_apps[0].push_str(".not-a-program");
    assert!(verify_only_apps(&mut policy).is_err());
}
