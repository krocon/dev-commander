//! Persistent store for recently opened Remote Workspaces (`recent-remote-projects.json`).
//!
//! Always returns an honest empty list when no remote projects have been opened yet.

use crate::protocol::{RemoteRecentProject, RemoteTargetSpec};
use dc_core::{DcResult, atomic_write_json, read_json_optional};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const RECENT_REMOTE_PROJECTS_FILE_NAME: &str = "recent-remote-projects.json";
const MAX_RECENT_REMOTE_PROJECTS: usize = 25;

/// Loads recently opened remote projects from `config_dir/recent-remote-projects.json`.
pub fn load_recent_remote_projects(config_dir: &Path) -> DcResult<Vec<RemoteRecentProject>> {
    let path = config_dir.join(RECENT_REMOTE_PROJECTS_FILE_NAME);
    let mut items: Vec<RemoteRecentProject> = read_json_optional(&path)?.unwrap_or_default();
    items.sort_by_key(|item| std::cmp::Reverse(item.last_opened_ms));
    items.truncate(MAX_RECENT_REMOTE_PROJECTS);
    Ok(items)
}

/// Records or updates a remote project in `recent-remote-projects.json`, deduplicating by
/// canonical `trust_uri`.
pub fn record_recent_remote_project(
    config_dir: &Path,
    target: &RemoteTargetSpec,
    remote_path: &str,
) -> DcResult<Vec<RemoteRecentProject>> {
    let trust_uri = target.trust_uri(remote_path)?;
    let clean_path = remote_path.trim();
    let folder_name = clean_path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("remote");
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let entry = RemoteRecentProject {
        id: derive_recent_id(&trust_uri),
        name: folder_name.to_string(),
        label: target.display_label(),
        trust_uri: trust_uri.clone(),
        remote_path: if clean_path.is_empty() {
            "/".to_string()
        } else {
            clean_path.to_string()
        },
        target: target.clone(),
        last_opened_ms: now_ms,
    };

    let mut list = load_recent_remote_projects(config_dir)?;
    list.retain(|item| item.trust_uri != trust_uri);
    list.insert(0, entry);
    list.truncate(MAX_RECENT_REMOTE_PROJECTS);

    let path = config_dir.join(RECENT_REMOTE_PROJECTS_FILE_NAME);
    atomic_write_json(&path, &list)?;
    Ok(list)
}

/// Removes a recent remote project entry by `id` (or `trust_uri`) and persists atomically.
pub fn remove_recent_remote_project(
    config_dir: &Path,
    id: &str,
) -> DcResult<Vec<RemoteRecentProject>> {
    let mut list = load_recent_remote_projects(config_dir)?;
    list.retain(|item| item.id != id && item.trust_uri != id);
    let path = config_dir.join(RECENT_REMOTE_PROJECTS_FILE_NAME);
    atomic_write_json(&path, &list)?;
    Ok(list)
}

fn derive_recent_id(trust_uri: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in trust_uri.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("remote-{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn loads_honest_empty_list_records_dedups_and_removes_recent_projects() {
        let cfg = TempDir::new().expect("cfg dir");
        assert!(
            load_recent_remote_projects(cfg.path())
                .expect("empty")
                .is_empty()
        );

        let ssh = RemoteTargetSpec::Ssh {
            host_alias: "devbox".to_string(),
            host_name: Some("10.0.0.1".to_string()),
            user: Some("dev".to_string()),
            port: Some(22),
            identity_file: None,
            proxy_jump: None,
            forward_agent: false,
            ssh_config_file: None,
            remote_server_path: None,
        };
        let list1 = record_recent_remote_project(cfg.path(), &ssh, "/srv/api").expect("record 1");
        assert_eq!(list1.len(), 1);
        assert_eq!(list1[0].name, "api");
        assert_eq!(list1[0].trust_uri, "remote://ssh/devbox/srv/api");

        // Recording the same URI deduplicates cleanly.
        let list2 = record_recent_remote_project(cfg.path(), &ssh, "/srv/api/").expect("record 2");
        assert_eq!(list2.len(), 1);

        let list3 = remove_recent_remote_project(cfg.path(), &list2[0].id).expect("remove");
        assert!(list3.is_empty());
    }
}
