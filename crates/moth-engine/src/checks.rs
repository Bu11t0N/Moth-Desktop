//! Never return request URLs, response bodies, or backend error text across IPC.
use crate::EngineError;
use moth_ipc::ErrorCode;
use std::error::Error;

impl EngineError {
    pub fn probe_code(&self) -> ErrorCode {
        match self {
            Self::Check(code) => *code,
            Self::Timeout => ErrorCode::ProbeTimeout,
            Self::Missing | Self::Integrity | Self::Process => ErrorCode::EngineUnavailable,
            Self::InvalidConfig => ErrorCode::InvalidProfile,
            Self::Network => ErrorCode::ProbeTransport,
            _ => ErrorCode::ProbeFailed,
        }
    }
}

/// A generic HTTPS endpoint may answer 200, but an HTML response from a
/// generate_204 endpoint must not be mistaken for a successful check.
pub(super) fn healthy(response: &reqwest::Response) -> bool {
    accepts_status(response.url().path(), response.status())
}
fn accepts_status(path: &str, status: reqwest::StatusCode) -> bool {
    if matches!(
        path.trim_end_matches('/').rsplit('/').next(),
        Some("generate_204" | "gen_204")
    ) {
        status == reqwest::StatusCode::NO_CONTENT
    } else {
        status.is_success()
    }
}

#[test]
fn same_health_contract_for_manual_tun_proxy_and_retry() {
    use reqwest::StatusCode as S;
    for path in ["/generate_204", "/a/gen_204/", "/health", "/"] {
        assert!(accepts_status(path, S::NO_CONTENT));
        assert_eq!(accepts_status(path, S::OK), matches!(path, "/health" | "/"));
        for code in [S::FOUND, S::UNAUTHORIZED, S::BAD_GATEWAY] {
            assert!(!accepts_status(path, code));
        }
    }
}

/// Reuse the same client and consume the bounded warm-up body so a keepalive
/// connection can be reused. A server may close it; this is a second request,
/// not a guarantee of transport reuse.
pub(super) async fn measure_https(
    client: &reqwest::Client,
    url: &str,
    mode: moth_core::ProbeMode,
) -> Result<u64, EngineError> {
    if mode == moth_core::ProbeMode::Latency {
        let mut warm = client.get(url).send().await.map_err(failure)?;
        if !healthy(&warm) {
            return Err(EngineError::Check(ErrorCode::ProbeRemote));
        }
        let mut read = 0usize;
        while let Some(chunk) = warm.chunk().await.map_err(failure)? {
            read += chunk.len();
            if read > 32 * 1024 {
                return Err(EngineError::Check(ErrorCode::ProbeRemote));
            }
        }
    }
    let started = std::time::Instant::now();
    let result = client.get(url).send().await.map_err(failure)?;
    if !healthy(&result) {
        return Err(EngineError::Check(ErrorCode::ProbeRemote));
    }
    Ok(started.elapsed().as_millis() as u64)
}

pub(super) fn failure(error: reqwest::Error) -> EngineError {
    EngineError::Check(request_error_code(&error))
}
pub fn request_error_code(error: &reqwest::Error) -> ErrorCode {
    if error.is_timeout() {
        return ErrorCode::ProbeTimeout;
    }
    // reqwest may expose TLS/DNS as nested io errors. Only consider
    // sources, never the outer Display (which contains the request URL).
    let mut cause = error.source();
    while let Some(inner) = cause {
        if let Some(code) = category(&inner.to_string().to_ascii_lowercase()) {
            return code;
        }
        cause = inner.source();
    }
    if error.is_connect() || error.is_request() {
        ErrorCode::ProbeTransport
    } else {
        ErrorCode::ProbeFailed
    }
}
fn category(text: &str) -> Option<ErrorCode> {
    if [
        "certificate",
        "tls alert",
        "tls handshake",
        "bad record mac",
        "badrecordmac",
        "decrypt error",
        "decrypting tls",
        "invalid peer",
        "unknownissuer",
    ]
    .iter()
    .any(|needle| text.contains(needle))
    {
        Some(ErrorCode::ProbeTls)
    } else if [
        "dns error",
        "failed to lookup address",
        "name resolution",
        "no such host",
        "name or service not known",
    ]
    .iter()
    .any(|needle| text.contains(needle))
    {
        Some(ErrorCode::ProbeDns)
    } else {
        None
    }
}
#[test]
fn diagnostics_are_closed_codes() {
    assert_eq!(category("tls: bad record mac"), Some(ErrorCode::ProbeTls));
    assert_eq!(
        category("invalid peer certificate: unknownissuer"),
        Some(ErrorCode::ProbeTls)
    );
    assert_eq!(
        category("failed to lookup address information"),
        Some(ErrorCode::ProbeDns)
    );
    assert_eq!(category("model unavailable"), None);
    assert_eq!(
        EngineError::Process.probe_code(),
        ErrorCode::EngineUnavailable
    );
}
