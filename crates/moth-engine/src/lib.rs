//! Verified external engines; no Tauri, privileged operations or OS routing changes.
mod checks;
#[cfg(any(windows, target_os = "linux"))]
pub mod guard;
pub use checks::request_error_code;
mod job;
mod upstream;
pub use upstream::profile_engine;
#[cfg(any(windows, target_os = "linux"))]
mod policy;
#[cfg(any(windows, target_os = "linux"))]
mod proxy;
#[cfg(any(windows, target_os = "linux"))]
pub use proxy::{Session, SessionPlan};
pub use upstream::ConnectionSource;
pub mod telemetry;
#[cfg(windows)]
mod tunnel;
#[cfg(windows)]
pub use tunnel::Tunnel;
#[cfg(target_os = "linux")]
mod linux_tunnel;
#[cfg(target_os = "linux")]
pub use linux_tunnel::{recover_network, Tunnel};
#[cfg(test)]
mod tests;
use job::ProcessJob;
use moth_core::{LocalBridge, Profile};

/// HTTPS health measurement forced through the authenticated active-tunnel
/// listener. This client has no direct or environment-proxy fallback.
pub async fn health_through_proxy(
    proxy: &moth_ipc::DownloadProxy,
    url: &str,
) -> Result<(), EngineError> {
    health_through_proxy_with_timeout(proxy, url, moth_core::DEFAULT_HEALTH_TIMEOUT_MS).await
}

pub async fn health_through_proxy_with_timeout(
    proxy: &moth_ipc::DownloadProxy,
    url: &str,
    timeout_ms: u32,
) -> Result<(), EngineError> {
    let proxy = reqwest::Proxy::all(format!("http://127.0.0.1:{}", proxy.port))
        .map_err(|_| EngineError::Probe)?
        .basic_auth(&proxy.username, &proxy.password);
    let client = reqwest::Client::builder()
        .no_proxy()
        .proxy(proxy)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(u64::from(timeout_ms)))
        .build()
        .map_err(|_| EngineError::Probe)?;
    let response = client.get(url).send().await.map_err(checks::failure)?;
    if !checks::healthy(&response) {
        return Err(EngineError::Check(moth_ipc::ErrorCode::ProbeRemote));
    }
    Ok(())
}

#[cfg(windows)]
fn normalize_windows_process_rules(rules: &mut [serde_json::Value]) -> Result<(), EngineError> {
    for rule in rules {
        if let Some(paths) = rule.as_object_mut().and_then(|r| r.remove("process_path")) {
            let patterns = paths
                .as_array()
                .ok_or(EngineError::InvalidConfig)?
                .iter()
                .map(|p| {
                    p.as_str()
                        .map(windows_process_pattern)
                        .ok_or(EngineError::InvalidConfig)
                })
                .collect::<Result<Vec<_>, _>>()?;
            rule["process_path_regex"] = serde_json::json!(patterns);
        }
        if let Some(nested) = rule
            .get_mut("rules")
            .and_then(serde_json::Value::as_array_mut)
        {
            normalize_windows_process_rules(nested)?;
        }
    }
    Ok(())
}

fn protect_verifier(
    config: &mut serde_json::Value,
    policy: &moth_core::ConnectionSettings,
) -> Result<(), EngineError> {
    let path = std::env::current_exe()
        .map_err(|_| EngineError::Process)?
        .to_string_lossy()
        .into_owned();
    for app in &policy.split_apps {
        if (cfg!(windows) && !(app.len() > 3 && app.as_bytes()[1] == b':'))
            || (!cfg!(windows) && !app.starts_with('/'))
            || (cfg!(windows)
                && app
                    .replace('/', "\\")
                    .eq_ignore_ascii_case(&path.replace('/', "\\")))
            || (!cfg!(windows) && app == &path)
        {
            return Err(EngineError::InvalidConfig);
        }
    }
    // The service's TUN-sourced startup verifier must not be excluded by an
    // only-selected-apps rule. This remains real TUN verification, not a probe.
    config["route"]["rules"]
        .as_array_mut()
        .ok_or(EngineError::InvalidConfig)?
        .insert(
            1,
            serde_json::json!({"process_path":[path],"action":"route","outbound":"proxy"}),
        );
    #[cfg(windows)]
    {
        // sing-box 1.12 uses exact case-sensitive process_path map keys even
        // on Windows. Match literal Win32 paths with Windows casing/separator
        // semantics; never use an unescaped user-provided regex.
        normalize_windows_process_rules(config["route"]["rules"].as_array_mut().unwrap())?;
    }
    Ok(())
}
#[cfg(windows)]
fn windows_process_pattern(path: &str) -> String {
    let normalized = path
        .strip_prefix("\\\\?\\")
        .unwrap_or(path)
        .replace('/', "\\");
    let mut pattern = String::from("(?i)^");
    for c in normalized.chars() {
        if ".+*?()|[]{}^$\\".contains(c) {
            pattern.push('\\');
        }
        pattern.push(c);
    }
    pattern.push('$');
    pattern
}
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};
use tokio::{
    io::AsyncWriteExt,
    process::{Child, Command},
    time::timeout,
};
use uuid::Uuid;
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("Сетевые ядра не установлены")]
    Missing,
    #[error("Проверка целостности сетевого ядра не пройдена")]
    Integrity,
    #[error("Не удалось запустить сетевое ядро")]
    Process,
    #[error("Ядро отклонило параметры сервера")]
    InvalidConfig,
    #[error("Проверка не завершилась за отведённое время")]
    Timeout,
    #[error("Сервер не прошёл HTTPS-проверку")]
    Probe,
    #[error("Ошибка HTTPS-проверки ({0:?})")]
    Check(moth_ipc::ErrorCode),
    #[error("Эта платформа пока не поддерживается")]
    Unsupported,
    #[error("Не удалось определить исходный сетевой адаптер; отключите другой VPN")]
    Network,
    #[error("Установка службы не готова или выполняется обновление")]
    Maintenance,
    #[error("Адрес прокси недоступен или порт уже занят")]
    PortUnavailable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    #[default]
    Xray,
    SingBox,
    Mihomo,
}
impl Engine {
    fn name(self) -> &'static str {
        match self {
            Self::Xray => "xray",
            Self::SingBox => "sing-box",
            Self::Mihomo => "mihomo",
        }
    }
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EngineLock {
    schema_version: u32,
    engines: BTreeMap<String, EnginePin>,
}
#[derive(Deserialize)]
struct EnginePin {
    version: String,
    platforms: BTreeMap<String, AssetPin>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AssetPin {
    file: String,
    binary_sha256: String,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub name: String,
    pub version: String,
    pub available: bool,
    pub message: Option<String>,
}

#[derive(Clone)]
pub struct EngineSet {
    directory: PathBuf,
}
impl EngineSet {
    async fn attach_telemetry(
        &self,
        config: &mut serde_json::Value,
    ) -> Result<
        (
            Option<std::sync::Arc<telemetry::Api>>,
            Option<std::net::TcpListener>,
        ),
        EngineError,
    > {
        let Ok((api, reservation)) = telemetry::Api::configure(config) else {
            self.validate(Engine::SingBox, config).await?;
            return Ok((None, None));
        };
        if self.validate(Engine::SingBox, config).await.is_ok() {
            return Ok((Some(api), Some(reservation)));
        }
        // Telemetry is optional. Never drop a routing/security option to make a
        // config pass: only remove our own auxiliary API and revalidate.
        config["experimental"]
            .as_object_mut()
            .ok_or(EngineError::InvalidConfig)?
            .remove("clash_api");
        self.validate(Engine::SingBox, config).await?;
        Ok((None, None))
    }
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }
    pub fn platform() -> Result<&'static str, EngineError> {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("windows", "x86_64") => Ok("win32-x64"),
            ("linux", "x86_64") => Ok("linux-x64"),
            _ => Err(EngineError::Unsupported),
        }
    }
    fn lock() -> Result<EngineLock, EngineError> {
        let lock: EngineLock = serde_json::from_str(include_str!("../../../engines.lock.json"))
            .map_err(|_| EngineError::Integrity)?;
        if lock.schema_version != 1 {
            return Err(EngineError::Integrity);
        }
        Ok(lock)
    }
    /// Every launch verifies the executable against a pin baked into this binary.
    /// Runtime engine directories are never accepted from the webview.
    pub fn verified_path(&self, engine: Engine) -> Result<PathBuf, EngineError> {
        if engine == Engine::Mihomo {
            return self.verified_mihomo();
        }
        let lock = Self::lock()?;
        let asset = lock
            .engines
            .get(engine.name())
            .and_then(|p| p.platforms.get(Self::platform().ok()?))
            .ok_or(EngineError::Unsupported)?;
        self.verify_asset(&asset.file, &asset.binary_sha256)
    }
    fn verify_asset(&self, name: &str, expected: &str) -> Result<PathBuf, EngineError> {
        let path = self.directory.join(name);
        if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file()) {
            return Err(EngineError::Missing);
        }
        let mut file = std::fs::File::open(&path).map_err(|_| EngineError::Missing)?;
        if file.metadata().map_err(|_| EngineError::Integrity)?.len() > 128 * 1024 * 1024 {
            return Err(EngineError::Integrity);
        }
        let mut hash = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = file.read(&mut buf).map_err(|_| EngineError::Integrity)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        if format!("{:x}", hash.finalize()) != expected {
            return Err(EngineError::Integrity);
        }
        std::fs::canonicalize(path).map_err(|_| EngineError::Missing)
    }
    pub fn status(&self) -> Vec<EngineStatus> {
        [Engine::Xray, Engine::SingBox]
            .into_iter()
            .map(|e| {
                let result = self.verified_path(e);
                let version = Self::lock()
                    .ok()
                    .and_then(|mut l| l.engines.remove(e.name()))
                    .map(|p| p.version)
                    .unwrap_or_default();
                EngineStatus {
                    name: e.name().into(),
                    version,
                    available: result.is_ok(),
                    message: result.err().map(|e| e.to_string()),
                }
            })
            .collect()
    }
    async fn spawn_config(
        &self,
        engine: Engine,
        config: &serde_json::Value,
        check: bool,
    ) -> Result<EngineProcess, EngineError> {
        self.spawn_config_at(engine, config, check, None).await
    }
    async fn spawn_config_at(
        &self,
        engine: Engine,
        config: &serde_json::Value,
        check: bool,
        home: Option<&Path>,
    ) -> Result<EngineProcess, EngineError> {
        let executable = self.verified_path(engine)?;
        let mut cmd = Command::new(&executable);
        cmd.current_dir(executable.parent().ok_or(EngineError::Missing)?)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        // Engine overrides accept multiple spellings, including dotted names.
        // Inherit only OS essentials; never merge unrelated config directories.
        cmd.env_clear();
        for (key, value) in std::env::vars_os() {
            if [
                "SYSTEMROOT",
                "WINDIR",
                "TEMP",
                "TMP",
                "PATH",
                "LANG",
                "LC_ALL",
            ]
            .contains(&key.to_string_lossy().to_ascii_uppercase().as_str())
            {
                cmd.env(key, value);
            }
        }
        match engine {
            Engine::Xray => {
                cmd.args(["run", "-format", "json", "-config", "stdin:"]);
                if check {
                    cmd.arg("-test");
                }
            }
            Engine::SingBox => {
                cmd.args([if check { "check" } else { "run" }, "-c", "stdin"]);
            }
            Engine::Mihomo => {
                cmd.args(["-f", "-", "-d"])
                    .arg(home.ok_or(EngineError::InvalidConfig)?);
                if check {
                    cmd.arg("-t");
                }
            }
        }
        #[cfg(windows)]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW; no console flashes.
        #[cfg(target_os = "linux")]
        {
            // SAFETY: only async-signal-safe syscalls between fork and exec.
            // Check the original parent too, closing the death-before-prctl race.
            let parent = unsafe { libc::getpid() };
            unsafe {
                cmd.pre_exec(move || {
                    if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    if libc::getppid() != parent {
                        return Err(std::io::Error::other("Engine parent exited"));
                    }
                    Ok(())
                });
            }
        }
        let mut child = cmd.spawn().map_err(|_| EngineError::Process)?;
        let job = match ProcessJob::attach(&child) {
            Ok(j) => j,
            Err(e) => {
                let _ = child.kill().await;
                return Err(e);
            }
        };
        let mut stdin = child.stdin.take().ok_or(EngineError::Process)?;
        let bytes =
            Zeroizing::new(serde_json::to_vec(config).map_err(|_| EngineError::InvalidConfig)?);
        let mut process = EngineProcess {
            child,
            _job: job,
            _data: None,
        };
        if timeout(Duration::from_secs(5), stdin.write_all(&bytes))
            .await
            .map_err(|_| EngineError::Timeout)?
            .is_err()
        {
            let _ = process.stop().await;
            return Err(EngineError::Process);
        }
        drop(stdin); // Xray must see EOF to finish loading stdin config.
        Ok(process)
    }
    pub async fn validate(
        &self,
        engine: Engine,
        config: &serde_json::Value,
    ) -> Result<(), EngineError> {
        let mut process = self.spawn_config(engine, config, true).await?;
        let status = timeout(Duration::from_secs(10), process.child.wait())
            .await
            .map_err(|_| EngineError::Timeout)?
            .map_err(|_| EngineError::Process)?;
        if !status.success() {
            return Err(EngineError::InvalidConfig);
        }
        Ok(())
    }
    pub async fn validate_profile(&self, profile: &Profile) -> Result<(), EngineError> {
        let bridge = LocalBridge {
            port: 15491,
            credential: Uuid::new_v4(),
        };
        let (engine, config) = upstream::config(profile, Some(&bridge))?;
        self.validate(engine, &config).await?;
        self.validate(Engine::SingBox, &moth_core::sing_box_tun_config(&bridge))
            .await
    }
    /// Measures real HTTPS through a short-lived, authenticated loopback proxy.
    /// Does not change system proxy, DNS, routes or firewall. Success is not VPN protection.
    pub async fn probe(&self, profile: &Profile) -> Result<ProbeResult, EngineError> {
        self.probe_with_health_url(profile, moth_core::DEFAULT_HEALTH_URL)
            .await
    }
    /// Revalidate the caller-supplied endpoint at the service boundary. Only
    /// private test fixtures may bypass HTTPS via the internal probe_url.
    pub async fn probe_with_health_url(
        &self,
        profile: &Profile,
        url: &str,
    ) -> Result<ProbeResult, EngineError> {
        self.probe_with_options(
            profile,
            url,
            moth_core::ProbeMode::Full,
            moth_core::DEFAULT_PROBE_TIMEOUT_MS,
        )
        .await
    }

    pub async fn probe_with_options(
        &self,
        profile: &Profile,
        url: &str,
        mode: moth_core::ProbeMode,
        timeout_ms: u32,
    ) -> Result<ProbeResult, EngineError> {
        moth_core::validate_health_url(url).map_err(|_| EngineError::InvalidConfig)?;
        moth_core::validate_probe_timeout(timeout_ms).map_err(|_| EngineError::InvalidConfig)?;
        if mode == moth_core::ProbeMode::Tcp {
            // TCP is handled by the ordinary desktop process, never by the service.
            return Err(EngineError::Check(moth_ipc::ErrorCode::Unsupported));
        }
        self.probe_url_with_options(profile, url, mode, timeout_ms)
            .await
    }

    /// Check only a saved TCP profile's own port. No request goes through VPN.
    pub async fn probe_tcp(
        &self,
        profile: &Profile,
        timeout_ms: u32,
    ) -> Result<ProbeResult, EngineError> {
        use moth_core::Protocol;
        moth_core::validate_probe_timeout(timeout_ms).map_err(|_| EngineError::InvalidConfig)?;
        if matches!(
            profile.protocol,
            Protocol::WireGuard | Protocol::AmneziaWg | Protocol::Hysteria2 | Protocol::Tuic
        ) {
            return Err(EngineError::Check(moth_ipc::ErrorCode::Unsupported));
        }
        #[cfg(any(windows, target_os = "linux"))]
        if guard::load()?.is_some() {
            return Err(EngineError::Check(moth_ipc::ErrorCode::Unsupported));
        }
        let start = Instant::now();
        timeout(
            Duration::from_millis(u64::from(timeout_ms)),
            tokio::net::TcpStream::connect((profile.host.as_str(), profile.port)),
        )
        .await
        .map_err(|_| EngineError::Check(moth_ipc::ErrorCode::ProbeTimeout))?
        .map_err(|_| EngineError::Check(moth_ipc::ErrorCode::ProbeTransport))?;
        Ok(ProbeResult {
            profile_id: profile.id,
            latency_ms: start.elapsed().as_millis() as u64,
            mode: moth_core::ProbeMode::Tcp,
        })
    }

    #[cfg(test)]
    async fn probe_url(&self, profile: &Profile, url: &str) -> Result<ProbeResult, EngineError> {
        self.probe_url_with_options(
            profile,
            url,
            moth_core::ProbeMode::Full,
            moth_core::DEFAULT_PROBE_TIMEOUT_MS,
        )
        .await
    }

    async fn probe_url_with_options(
        &self,
        profile: &Profile,
        url: &str,
        mode: moth_core::ProbeMode,
        timeout_ms: u32,
    ) -> Result<ProbeResult, EngineError> {
        let (engine, mut config) = upstream::config(profile, None)?;
        let listener =
            std::net::TcpListener::bind("127.0.0.1:0").map_err(|_| EngineError::Process)?;
        let port = listener
            .local_addr()
            .map_err(|_| EngineError::Process)?
            .port();
        drop(listener);
        let password = Uuid::new_v4().simple().to_string();
        #[cfg(any(windows, target_os = "linux"))]
        if let Some(guard) = guard::load()? {
            let address = guard.address_for(profile).ok_or(EngineError::Network)?;
            upstream::pin(
                &mut config,
                engine,
                profile,
                address,
                None,
                cfg!(target_os = "linux"),
            );
        }
        config["inbounds"] = if engine == Engine::SingBox {
            serde_json::json!([{"type":"socks","listen":"127.0.0.1","listen_port":port,"users":[{"username":"moth","password":password}]}])
        } else {
            serde_json::json!([{"listen":"127.0.0.1","port":port,"protocol":"socks","settings":{"auth":"password","accounts":[{"user":"moth","pass":password}],"udp":false}}])
        };
        self.validate(engine, &config).await?;
        let mut process = self.spawn_config(engine, &config, false).await?;
        let start = Instant::now();
        let result = async {
            loop {
                if process
                    .child
                    .try_wait()
                    .map_err(|_| EngineError::Process)?
                    .is_some()
                {
                    return Err(EngineError::Process);
                }
                if tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port))
                    .await
                    .is_ok()
                {
                    break;
                }
                if start.elapsed() > Duration::from_secs(3) {
                    return Err(EngineError::Timeout);
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            let proxy = reqwest::Proxy::all(format!("socks5h://moth:{password}@127.0.0.1:{port}"))
                .map_err(|_| EngineError::Probe)?;
            let client = reqwest::Client::builder()
                .no_proxy()
                .proxy(proxy)
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_millis(u64::from(timeout_ms)))
                .build()
                .map_err(|_| EngineError::Probe)?;
            let latency_ms = timeout(
                Duration::from_millis(u64::from(timeout_ms)),
                checks::measure_https(&client, url, mode),
            )
            .await
            .map_err(|_| EngineError::Check(moth_ipc::ErrorCode::ProbeTimeout))??;
            if process
                .child
                .try_wait()
                .map_err(|_| EngineError::Process)?
                .is_some()
            {
                return Err(EngineError::Process);
            }
            Ok(ProbeResult {
                profile_id: profile.id,
                latency_ms,
                mode,
            })
        }
        .await;
        process.stop().await?;
        result
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub profile_id: Uuid,
    pub latency_ms: u64,
    pub mode: moth_core::ProbeMode,
}

struct EngineProcess {
    child: Child,
    _job: ProcessJob,
    _data: Option<tempfile::TempDir>,
}
impl EngineProcess {
    async fn stop(&mut self) -> Result<(), EngineError> {
        if self
            .child
            .try_wait()
            .map_err(|_| EngineError::Process)?
            .is_none()
        {
            self.child.kill().await.map_err(|_| EngineError::Process)?;
        }
        Ok(())
    }
}

/// Resolve the fixed engine location used by the build/test harness.
pub fn development_directory() -> Result<PathBuf, EngineError> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../.local/engines")
        .join(EngineSet::platform()?))
}
