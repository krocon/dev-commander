//! Path canonicalization that does not leak Windows verbatim prefixes.
//!
//! `std::fs::canonicalize` returns extended-length paths on Windows (`\\?\C:\Users\...`). That
//! form is correct for the Win32 file APIs but breaks almost everything else a path is used for
//! in an IDE: `cmd.exe` refuses it as working directory (and with it every `.cmd` shim such as
//! language servers and package managers), many tools reject or mangle it on the command line,
//! it cannot be turned into a `file://` URI, and it ends up verbatim in the UI. Comparisons
//! against paths obtained any other way (`C:\Users\...`) fail as well.
//!
//! [`canonicalize`] is a drop-in replacement that resolves the path exactly like the standard
//! library and then returns the conventional spelling whenever that spelling means the same
//! file. On every other platform it is `std::fs::canonicalize` unchanged.

use std::io;
use std::path::{Path, PathBuf};

/// Longest path the classic Win32 APIs accept without the verbatim prefix (`MAX_PATH`,
/// including the terminating NUL).
#[cfg(any(windows, test))]
const MAX_CLASSIC_PATH_LEN: usize = 260;

/// Resolves symlinks and relative components like [`std::fs::canonicalize`], without the
/// Windows verbatim prefix when the conventional path is equivalent.
pub fn canonicalize<P: AsRef<Path>>(path: P) -> io::Result<PathBuf> {
    std::fs::canonicalize(path).map(simplify_canonical)
}

#[cfg(windows)]
fn simplify_canonical(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(simplify_verbatim) {
        Some(simple) => PathBuf::from(simple),
        None => path,
    }
}

#[cfg(not(windows))]
fn simplify_canonical(path: PathBuf) -> PathBuf {
    path
}

/// `\\?\C:\dir\file` -> `C:\dir\file` and `\\?\UNC\server\share\dir` -> `\\server\share\dir`.
///
/// Returns `None` when the verbatim form has to stay because the conventional spelling would
/// not name the same file: other verbatim namespaces (`\\?\Volume{...}`), paths at or beyond
/// `MAX_PATH`, and components the classic path parser rewrites or reserves (trailing dot or
/// space, DOS device names such as `NUL` or `COM1`, `.`/`..`).
#[cfg(any(windows, test))]
fn simplify_verbatim(raw: &str) -> Option<String> {
    let rest = raw.strip_prefix(r"\\?\")?;
    let (simple, relative) = if let Some(unc) = rest.strip_prefix(r"UNC\") {
        // `server\share\...`: at least a server and a share are required.
        let mut parts = unc.splitn(3, '\\');
        let server = parts.next().filter(|part| !part.is_empty())?;
        let share = parts.next().filter(|part| !part.is_empty())?;
        let tail = parts.next().unwrap_or("");
        if !is_classic_component(server) || !is_classic_component(share) {
            return None;
        }
        (format!(r"\\{unc}"), tail)
    } else {
        let bytes = rest.as_bytes();
        let is_drive_path = bytes.len() >= 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && bytes[2] == b'\\';
        if !is_drive_path {
            return None;
        }
        (rest.to_string(), &rest[3..])
    };

    if simple.len() >= MAX_CLASSIC_PATH_LEN {
        return None;
    }
    let tail = relative.strip_suffix('\\').unwrap_or(relative);
    if !tail.is_empty() && !tail.split('\\').all(is_classic_component) {
        return None;
    }
    Some(simple)
}

/// Whether the classic (non-verbatim) path parser keeps this component exactly as written.
#[cfg(any(windows, test))]
fn is_classic_component(component: &str) -> bool {
    if component.is_empty() || component == "." || component == ".." {
        return false;
    }
    if component.ends_with('.') || component.ends_with(' ') {
        return false;
    }
    if component
        .chars()
        .any(|ch| ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '|' | '?' | '*'))
    {
        return false;
    }
    let stem = component.split('.').next().unwrap_or(component).trim_end();
    !is_dos_device_name(stem)
}

#[cfg(any(windows, test))]
fn is_dos_device_name(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    if matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(digit) = upper
        .strip_prefix("COM")
        .or_else(|| upper.strip_prefix("LPT"))
    else {
        return false;
    };
    matches!(
        digit,
        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "\u{b9}" | "\u{b2}" | "\u{b3}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_verbatim_prefix_from_plain_drive_and_unc_paths() {
        assert_eq!(
            simplify_verbatim(r"\\?\C:\Users\runneradmin\AppData\Local\Temp\dc-e2e-wf1"),
            Some(r"C:\Users\runneradmin\AppData\Local\Temp\dc-e2e-wf1".to_string())
        );
        assert_eq!(simplify_verbatim(r"\\?\d:\"), Some(r"d:\".to_string()));
        assert_eq!(
            simplify_verbatim(r"\\?\C:\repo\src\main.rs"),
            Some(r"C:\repo\src\main.rs".to_string())
        );
        assert_eq!(
            simplify_verbatim(r"\\?\UNC\server\share\dir\file.txt"),
            Some(r"\\server\share\dir\file.txt".to_string())
        );
        assert_eq!(
            simplify_verbatim(r"\\?\UNC\server\share"),
            Some(r"\\server\share".to_string())
        );
    }

    #[test]
    fn keeps_paths_that_are_not_verbatim_or_use_another_namespace() {
        assert_eq!(simplify_verbatim(r"C:\repo"), None);
        assert_eq!(simplify_verbatim(r"\\server\share\dir"), None);
        assert_eq!(simplify_verbatim("/home/user/repo"), None);
        assert_eq!(
            simplify_verbatim(r"\\?\Volume{b75e2c83-0000-0000-0000-602f00000000}\dir"),
            None
        );
        assert_eq!(simplify_verbatim(r"\\?\GLOBALROOT\Device\Harddisk0"), None);
        assert_eq!(simplify_verbatim(r"\\?\UNC\server"), None);
        assert_eq!(simplify_verbatim(r"\\?\C:"), None);
    }

    #[test]
    fn keeps_verbatim_form_when_the_classic_parser_would_change_the_meaning() {
        // Trailing dot / space are stripped by the classic parser.
        assert_eq!(simplify_verbatim(r"\\?\C:\repo\name."), None);
        assert_eq!(simplify_verbatim(r"\\?\C:\repo\name \file"), None);
        // DOS device names resolve to devices, with or without extension.
        assert_eq!(simplify_verbatim(r"\\?\C:\repo\NUL"), None);
        assert_eq!(simplify_verbatim(r"\\?\C:\repo\com1.txt"), None);
        assert_eq!(simplify_verbatim(r"\\?\C:\repo\aux\file"), None);
        // Relative components are literal names in verbatim paths.
        assert_eq!(simplify_verbatim(r"\\?\C:\repo\..\other"), None);
        // Names that merely start like a device are fine.
        assert_eq!(
            simplify_verbatim(r"\\?\C:\repo\console\null.txt"),
            Some(r"C:\repo\console\null.txt".to_string())
        );
    }

    #[test]
    fn keeps_verbatim_form_for_paths_beyond_max_path() {
        let long = format!(r"\\?\C:\{}", "a".repeat(MAX_CLASSIC_PATH_LEN));
        assert_eq!(simplify_verbatim(&long), None);
        let fits = format!(r"\\?\C:\{}", "a".repeat(MAX_CLASSIC_PATH_LEN - 4));
        assert_eq!(
            simplify_verbatim(&fits).map(|p| p.len()),
            Some(MAX_CLASSIC_PATH_LEN - 1)
        );
    }

    #[test]
    fn canonicalize_matches_the_standard_library_on_this_platform() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let nested = dir.path().join("nested");
        std::fs::create_dir(&nested).expect("nested dir");
        let via_parent = nested.join("..").join("nested");

        let ours = canonicalize(&via_parent).expect("canonicalize");
        let std_form = std::fs::canonicalize(&via_parent).expect("std canonicalize");
        #[cfg(not(windows))]
        assert_eq!(ours, std_form);
        #[cfg(windows)]
        {
            assert!(!ours.to_string_lossy().starts_with(r"\\?\"), "got {ours:?}");
            assert_eq!(
                std::fs::canonicalize(&ours).expect("round trip"),
                std_form,
                "simplified path must name the same directory"
            );
        }
        assert!(canonicalize(dir.path().join("missing")).is_err());
    }
}
