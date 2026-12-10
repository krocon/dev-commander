use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;

/// Machine-readable error codes shared across Rust crates and Angular IPC consumers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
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
///
/// `message_key` + `params` allow the UI to render localized user-facing messages
/// (e.g. `errors.restrictedMode`, `errors.fileNotFound`) while `message` retains an
/// English diagnostic fallback for logs and CLI output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DcError {
    pub code: DcErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub message_key: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, String>,
}

pub type DcResult<T> = Result<T, DcError>;

impl DcError {
    pub fn new(code: DcErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            path: None,
            message_key: None,
            params: BTreeMap::new(),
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
            message_key: None,
            params: BTreeMap::new(),
        }
    }

    /// Creates a structured error carrying an i18n catalog key and interpolation parameters
    /// alongside an English fallback diagnostic message.
    pub fn localized(
        code: DcErrorCode,
        message_key: impl Into<String>,
        params: BTreeMap<String, String>,
        fallback_message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            message: fallback_message.into(),
            path: params.get("path").cloned(),
            message_key: Some(message_key.into()),
            params,
        }
    }

    /// Attaches an i18n catalog key and parameters to an existing error.
    pub fn with_i18n(
        mut self,
        message_key: impl Into<String>,
        params: BTreeMap<String, String>,
    ) -> Self {
        self.message_key = Some(message_key.into());
        self.params = params;
        self
    }

    pub fn from_io(err: std::io::Error, path: impl AsRef<Path>) -> Self {
        let (code, key) = match err.kind() {
            std::io::ErrorKind::NotFound => (DcErrorCode::NotFound, "errors.fileNotFound"),
            std::io::ErrorKind::PermissionDenied => {
                (DcErrorCode::PermissionDenied, "errors.permissionDenied")
            }
            std::io::ErrorKind::InvalidInput => (DcErrorCode::InvalidInput, "errors.invalidInput"),
            _ => (DcErrorCode::IoError, "errors.ioError"),
        };
        let path_str = path.as_ref().to_string_lossy().into_owned();
        let detail = err.to_string();
        let mut params = BTreeMap::new();
        params.insert("path".to_string(), path_str.clone());
        params.insert("detail".to_string(), detail.clone());
        Self {
            code,
            message: detail,
            path: Some(path_str),
            message_key: Some(key.to_string()),
            params,
        }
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
    fn maps_io_not_found_to_not_found_code_and_i18n_key() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "missing");
        let err = DcError::from_io(io_err, "/tmp/does-not-exist");
        assert_eq!(err.code, DcErrorCode::NotFound);
        assert_eq!(err.path.as_deref(), Some("/tmp/does-not-exist"));
        assert_eq!(err.message_key.as_deref(), Some("errors.fileNotFound"));
        assert_eq!(
            err.params.get("path").map(String::as_str),
            Some("/tmp/does-not-exist")
        );
    }

    #[test]
    fn serializes_error_to_camel_case_json_and_omits_empty_i18n_fields() {
        let err = DcError::new(DcErrorCode::InvalidInput, "bad value");
        let json = serde_json::to_string(&err).expect("serialize DcError");
        assert!(json.contains("\"code\":\"invalidInput\""));
        assert!(!json.contains("\"path\""));
        assert!(!json.contains("\"messageKey\""));
        assert!(!json.contains("\"params\""));

        let mut params = BTreeMap::new();
        params.insert("section".to_string(), "keymap".to_string());
        let loc = DcError::localized(
            DcErrorCode::InvalidInput,
            "errors.syncSecretDetected",
            params,
            "Sync secret detected",
        );
        let loc_json = serde_json::to_string(&loc).expect("serialize localized DcError");
        assert!(loc_json.contains("\"messageKey\":\"errors.syncSecretDetected\""));
        assert!(loc_json.contains("\"section\":\"keymap\""));
    }
}
