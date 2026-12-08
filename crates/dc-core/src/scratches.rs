use crate::error::{DcError, DcErrorCode, DcResult};
use crate::fs::atomic_write_bytes;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const SCRATCHES_DIR_NAME: &str = "scratches";

/// Metadata for a global scratch file stored under `config_dir/scratches/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ScratchFileEntry {
    pub name: String,
    pub path: String,
    pub language: String,
    pub byte_len: u64,
    pub modified_ms: u64,
}

/// Returns the scratch directory inside `config_dir`.
pub fn scratches_dir(config_dir: &Path) -> PathBuf {
    config_dir.join(SCRATCHES_DIR_NAME)
}

/// Lists all scratch files inside `config_dir/scratches/`, sorted newest-modified first then by name.
pub fn list_scratches(config_dir: &Path) -> DcResult<Vec<ScratchFileEntry>> {
    let dir = scratches_dir(config_dir);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    if !dir.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Scratches path exists but is not a directory",
            &dir,
        ));
    }

    let mut entries = Vec::new();
    let iter = std::fs::read_dir(&dir).map_err(|err| DcError::from_io(err, &dir))?;
    for item in iter {
        let entry = item.map_err(|err| DcError::from_io(err, &dir))?;
        let path = entry.path();
        let meta = std::fs::metadata(&path).map_err(|err| DcError::from_io(err, &path))?;
        if !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        entries.push(build_entry(&path, name, &meta));
    }

    entries.sort_by(|a, b| {
        b.modified_ms
            .cmp(&a.modified_ms)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

/// Creates a new scratch file inside `config_dir/scratches/` using an atomic write.
///
/// If `name` is `None` or blank, generates `scratch.<ext>` (or `scratch_1.<ext>`, etc. to avoid
/// collisions). If `name` lacks an extension, appends the canonical extension for `language`.
pub fn create_scratch_file(
    config_dir: &Path,
    name: Option<&str>,
    language: &str,
    initial_content: &str,
) -> DcResult<ScratchFileEntry> {
    let dir = scratches_dir(config_dir);
    std::fs::create_dir_all(&dir).map_err(|err| DcError::from_io(err, &dir))?;

    let ext = extension_for_language(language);
    let base_name = match name.map(str::trim).filter(|n| !n.is_empty()) {
        Some(custom) => {
            validate_scratch_name(custom)?;
            if Path::new(custom).extension().is_some() {
                custom.to_string()
            } else {
                format!("{custom}.{ext}")
            }
        }
        None => format!("scratch.{ext}"),
    };

    let unique_name = resolve_unique_scratch_name(&dir, &base_name);
    let target = dir.join(&unique_name);
    atomic_write_bytes(&target, initial_content.as_bytes())?;

    let meta = std::fs::metadata(&target).map_err(|err| DcError::from_io(err, &target))?;
    Ok(build_entry(&target, unique_name, &meta))
}

/// Reads the UTF-8 contents of a scratch file by filename inside `config_dir/scratches/`.
pub fn read_scratch_file(config_dir: &Path, name: &str) -> DcResult<String> {
    validate_scratch_name(name)?;
    let path = scratches_dir(config_dir).join(name);
    if !path.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Scratch file does not exist",
            &path,
        ));
    }
    std::fs::read_to_string(&path).map_err(|err| DcError::from_io(err, &path))
}

/// Atomically saves updated UTF-8 contents to a scratch file inside `config_dir/scratches/`.
pub fn save_scratch_file(
    config_dir: &Path,
    name: &str,
    content: &str,
) -> DcResult<ScratchFileEntry> {
    validate_scratch_name(name)?;
    let dir = scratches_dir(config_dir);
    std::fs::create_dir_all(&dir).map_err(|err| DcError::from_io(err, &dir))?;

    let path = dir.join(name);
    atomic_write_bytes(&path, content.as_bytes())?;
    let meta = std::fs::metadata(&path).map_err(|err| DcError::from_io(err, &path))?;
    Ok(build_entry(&path, name.to_string(), &meta))
}

/// Deletes a scratch file inside `config_dir/scratches/`.
pub fn delete_scratch_file(config_dir: &Path, name: &str) -> DcResult<()> {
    validate_scratch_name(name)?;
    let path = scratches_dir(config_dir).join(name);
    if !path.is_file() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Scratch file does not exist",
            &path,
        ));
    }
    std::fs::remove_file(&path).map_err(|err| DcError::from_io(err, &path))
}

fn build_entry(path: &Path, name: String, meta: &std::fs::Metadata) -> ScratchFileEntry {
    let modified_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    ScratchFileEntry {
        language: language_for_filename(&name).to_string(),
        name,
        path: path.to_string_lossy().replace('\\', "/"),
        byte_len: meta.len(),
        modified_ms,
    }
}

fn validate_scratch_name(name: &str) -> DcResult<()> {
    let trimmed = name.trim();
    const WINDOWS_RESERVED: &[&str] = &[
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let stem_upper = trimmed.split('.').next().unwrap_or("").to_ascii_uppercase();
    let has_illegal_win_char = trimmed
        .chars()
        .any(|c| matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'));
    if trimmed.is_empty()
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || has_illegal_win_char
        || WINDOWS_RESERVED.contains(&stem_upper.as_str())
        || trimmed.chars().any(|c| c.is_control() || c == '\0')
    {
        return Err(DcError::new(
            DcErrorCode::InvalidPath,
            format!("Invalid scratch file name: {name}"),
        ));
    }
    Ok(())
}

fn resolve_unique_scratch_name(dir: &Path, candidate: &str) -> String {
    if !dir.join(candidate).exists() {
        return candidate.to_string();
    }
    let path = Path::new(candidate);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("scratch");
    let ext = path.extension().and_then(|e| e.to_str());

    let mut idx = 1usize;
    loop {
        let next = match ext {
            Some(e) if !e.is_empty() => format!("{stem}_{idx}.{e}"),
            _ => format!("{stem}_{idx}"),
        };
        if !dir.join(&next).exists() {
            return next;
        }
        idx += 1;
    }
}

fn extension_for_language(language: &str) -> &'static str {
    match language.trim().to_ascii_lowercase().as_str() {
        "ts" | "typescript" => "ts",
        "tsx" => "tsx",
        "js" | "javascript" => "js",
        "jsx" => "jsx",
        "json" => "json",
        "sql" => "sql",
        "http" | "rest" => "http",
        "rs" | "rust" => "rs",
        "md" | "markdown" => "md",
        "html" => "html",
        "css" => "css",
        "scss" => "scss",
        "xml" => "xml",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "sh" | "bash" | "zsh" | "shell" => "sh",
        _ => "txt",
    }
}

fn language_for_filename(name: &str) -> &'static str {
    let ext = Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    match ext.as_deref() {
        Some("ts" | "tsx" | "mts" | "cts") => "typescript",
        Some("js" | "jsx" | "mjs" | "cjs") => "javascript",
        Some("json") => "json",
        Some("sql") => "sql",
        Some("http") => "http",
        Some("rs") => "rust",
        Some("md" | "markdown") => "markdown",
        Some("html" | "htm") => "html",
        Some("css" | "scss") => "css",
        Some("xml") => "xml",
        Some("yaml" | "yml") => "yaml",
        Some("toml") => "toml",
        Some("sh" | "bash" | "zsh") => "shell",
        _ => "plaintext",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn creates_reads_saves_lists_and_deletes_scratch_files() {
        let cfg = TempDir::new().expect("config temp dir");
        assert!(list_scratches(cfg.path()).expect("empty list").is_empty());

        let first = create_scratch_file(cfg.path(), None, "typescript", "const a = 1;\n")
            .expect("create first");
        assert_eq!(first.name, "scratch.ts");
        assert_eq!(first.language, "typescript");

        let second =
            create_scratch_file(cfg.path(), None, "ts", "const b = 2;\n").expect("create second");
        assert_eq!(second.name, "scratch_1.ts");

        let sql = create_scratch_file(cfg.path(), Some("audit"), "sql", "SELECT 1;\n")
            .expect("create sql");
        assert_eq!(sql.name, "audit.sql");
        assert_eq!(sql.language, "sql");

        let read_back = read_scratch_file(cfg.path(), "audit.sql").expect("read sql");
        assert_eq!(read_back, "SELECT 1;\n");

        let saved = save_scratch_file(cfg.path(), "audit.sql", "SELECT 2;\n").expect("save sql");
        assert_eq!(saved.byte_len, 10);
        assert_eq!(
            read_scratch_file(cfg.path(), "audit.sql").expect("read updated sql"),
            "SELECT 2;\n"
        );

        let all = list_scratches(cfg.path()).expect("list all");
        assert_eq!(all.len(), 3);

        delete_scratch_file(cfg.path(), "scratch_1.ts").expect("delete second");
        let after = list_scratches(cfg.path()).expect("list after delete");
        assert_eq!(after.len(), 2);
        assert!(!after.iter().any(|e| e.name == "scratch_1.ts"));
    }

    #[test]
    fn rejects_path_traversal_in_scratch_names() {
        let cfg = TempDir::new().expect("config temp dir");
        for bad in ["../escape.ts", "nested/file.ts", ".hidden.ts", ""] {
            assert_eq!(
                read_scratch_file(cfg.path(), bad)
                    .expect_err("reject bad read")
                    .code,
                DcErrorCode::InvalidPath
            );
            assert_eq!(
                save_scratch_file(cfg.path(), bad, "x")
                    .expect_err("reject bad save")
                    .code,
                DcErrorCode::InvalidPath
            );
            assert_eq!(
                delete_scratch_file(cfg.path(), bad)
                    .expect_err("reject bad delete")
                    .code,
                DcErrorCode::InvalidPath
            );
        }
    }
}
