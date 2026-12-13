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
