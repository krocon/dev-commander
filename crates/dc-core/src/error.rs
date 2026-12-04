use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::Path;

/// Machine-readable error codes shared across Rust crates and Angular IPC consumers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DcErrorCode {
    NotFound,
    PermissionDenied,
    InvalidPath,
    InvalidInput,
    IoError,
    Cancelled,
    Internal,
}

/// Structured, serializable error returned by Dev Commander core crates and Tauri commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DcError {
    pub code: DcErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

pub type DcResult<T> = Result<T, DcError>;

impl DcError {
    pub fn new(code: DcErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            path: None,
        }
    }

    pub fn with_path(
        code: DcErrorCode,
        message: impl Into<String>,
        path: impl AsRef<Path>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            path: Some(path.as_ref().to_string_lossy().into_owned()),
        }
    }

    pub fn from_io(err: std::io::Error, path: impl AsRef<Path>) -> Self {
        let code = match err.kind() {
            std::io::ErrorKind::NotFound => DcErrorCode::NotFound,
            std::io::ErrorKind::PermissionDenied => DcErrorCode::PermissionDenied,
            std::io::ErrorKind::InvalidInput => DcErrorCode::InvalidInput,
            _ => DcErrorCode::IoError,
        };
        Self::with_path(code, err.to_string(), path)
    }
}

impl fmt::Display for DcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.path {
            Some(path) => write!(f, "{:?}: {} ({})", self.code, self.message, path),
            None => write!(f, "{:?}: {}", self.code, self.message),
        }
    }
}

impl std::error::Error for DcError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_io_not_found_to_not_found_code() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "missing");
        let err = DcError::from_io(io_err, "/tmp/does-not-exist");
        assert_eq!(err.code, DcErrorCode::NotFound);
        assert_eq!(err.path.as_deref(), Some("/tmp/does-not-exist"));
    }

    #[test]
    fn serializes_error_to_camel_case_json() {
        let err = DcError::new(DcErrorCode::InvalidInput, "bad value");
        let json = serde_json::to_string(&err).expect("serialize DcError");
        assert!(json.contains("\"code\":\"invalidInput\""));
        assert!(!json.contains("\"path\""));
    }
}
