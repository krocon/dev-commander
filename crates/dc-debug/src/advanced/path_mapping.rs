use serde::{Deserialize, Serialize};

/// Bidirectional path translation pair (`localRoot <-> remoteRoot`) for remote/container DAP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourcePathMapping {
    pub local_root: String,
    pub remote_root: String,
}

/// Maps a local IDE source path to its remote/container path using the longest matching `local_root`.
pub fn map_local_to_remote(path: &str, mappings: &[SourcePathMapping]) -> String {
    map_path_with_direction(path, mappings, true)
}

/// Maps a remote/container stack-frame path back to its local IDE path using the longest matching `remote_root`.
pub fn map_remote_to_local(path: &str, mappings: &[SourcePathMapping]) -> String {
    map_path_with_direction(path, mappings, false)
}

fn map_path_with_direction(
    path: &str,
    mappings: &[SourcePathMapping],
    local_to_remote: bool,
) -> String {
    let input_norm = normalize_mapping_path(path);
    let mut best_match: Option<(usize, &str, String)> = None;

    for mapping in mappings {
        let (src_raw, dst_raw) = if local_to_remote {
            (&mapping.local_root, &mapping.remote_root)
        } else {
            (&mapping.remote_root, &mapping.local_root)
        };
        let src_norm = normalize_mapping_path(src_raw);
        if src_norm.is_empty() {
            continue;
        }
        if let Some(remainder) = strip_path_prefix(&input_norm, &src_norm) {
            let score = src_norm.len();
            let is_better = best_match
                .as_ref()
                .is_none_or(|(best_len, _, _)| score > *best_len);
            if is_better {
                best_match = Some((score, dst_raw.as_str(), remainder.to_string()));
            }
        }
    }

    let Some((_, dst_raw, remainder)) = best_match else {
        return path.to_string();
    };

    let use_windows_sep = dst_raw.contains('\\') && !dst_raw.contains('/');
    let dst_clean = dst_raw.trim().trim_end_matches(['/', '\\']);

    if remainder.is_empty() {
        return dst_clean.to_string();
    }

    if use_windows_sep {
        let win_rem = remainder.replace('/', "\\");
        format!("{dst_clean}\\{win_rem}")
    } else {
        let posix_base = dst_clean.replace('\\', "/");
        let posix_rem = remainder.replace('\\', "/");
        if posix_base.is_empty() {
            format!("/{posix_rem}")
        } else {
            format!("{posix_base}/{posix_rem}")
        }
    }
}

fn normalize_mapping_path(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed == "/" {
        return "/".to_string();
    }
    trimmed.trim_end_matches('/').to_string()
}

fn strip_path_prefix<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    if prefix == "/" {
        return path.strip_prefix('/');
    }
    let case_insensitive = has_windows_drive(prefix) || has_windows_drive(path);
    let matches_prefix = if case_insensitive {
        path.len() >= prefix.len()
            && path
                .get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    } else {
        path.starts_with(prefix)
    };

    if !matches_prefix {
        return None;
    }

    let rest = &path[prefix.len()..];
    if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix('/')
    }
}

fn has_windows_drive(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}
