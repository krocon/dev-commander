use serde::{Deserialize, Serialize};

/// Basic runtime metadata reported to the frontend workbench.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub tauri_version: String,
}

pub fn current_app_info(tauri_version: impl Into<String>) -> AppInfo {
    AppInfo {
        name: "Dev Commander".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        tauri_version: tauri_version.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_current_app_info() {
        let info = current_app_info("2.13.0");
        assert_eq!(info.name, "Dev Commander");
        assert!(!info.version.is_empty());
        assert!(!info.os.is_empty());
        assert!(!info.arch.is_empty());
        assert_eq!(info.tauri_version, "2.13.0");
    }
}
