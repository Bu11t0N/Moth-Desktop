use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub struct CrashLog(PathBuf);
impl CrashLog {
    pub fn install(directory: &Path) -> Self {
        let path = directory.join("moth-rust-panic.txt");
        let target = path.clone();
        let _ = fs::create_dir_all(directory);
        #[cfg(debug_assertions)]
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |_panic| {
            let at = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let _ = fs::write(&target, at.to_string());
            #[cfg(debug_assertions)]
            previous(_panic);
        }));
        Self(path)
    }
}
#[derive(serde::Serialize)]
pub struct CrashRecord {
    at: u64,
    version: &'static str,
    platform: &'static str,
}
fn read_timestamp(path: &Path) -> std::io::Result<Option<u64>> {
    let source = match fs::File::open(path) {
        Ok(value) => value,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut buffer = String::new();
    source.take(24).read_to_string(&mut buffer)?;
    let timestamp = buffer
        .parse::<u64>()
        .ok()
        .filter(|n| (1..=4_102_444_800).contains(n));
    Ok(timestamp)
}
#[tauri::command]
pub fn crash_record(state: tauri::State<CrashLog>) -> Result<Option<CrashRecord>, &'static str> {
    Ok(read_timestamp(&state.0)
        .map_err(|_| "crashLogUnavailable")?
        .map(|at| CrashRecord {
            at,
            version: env!("CARGO_PKG_VERSION"),
            platform: std::env::consts::OS,
        }))
}
#[tauri::command]
pub fn clear_crash_record(state: tauri::State<CrashLog>) -> Result<(), &'static str> {
    match fs::remove_file(&state.0) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("crashLogUnavailable"),
    }
}
