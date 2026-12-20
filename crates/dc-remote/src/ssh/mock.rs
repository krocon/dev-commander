use super::{SftpEntry, SshHostConfig, normalize_remote_path};

/// Returns deterministic mock SSH host entries for unit tests only.
pub fn mock_ssh_hosts() -> Vec<SshHostConfig> {
    vec![
        SshHostConfig {
            alias: "staging-dev".to_string(),
            host_name: Some("10.24.0.18".to_string()),
            user: Some("deploy".to_string()),
            port: Some(22),
            identity_file: Some("~/.ssh/id_ed25519".to_string()),
            proxy_jump: Some("bastion.internal".to_string()),
            forward_agent: true,
            local_forwards: vec!["5432:127.0.0.1:5432".to_string()],
            remote_forwards: Vec::new(),
        },
        SshHostConfig {
            alias: "prod-bastion".to_string(),
            host_name: Some("bastion.acme.internal".to_string()),
            user: Some("ops".to_string()),
            port: Some(2222),
            identity_file: Some("~/.ssh/id_ed25519_prod".to_string()),
            proxy_jump: None,
            forward_agent: false,
            local_forwards: Vec::new(),
            remote_forwards: Vec::new(),
        },
        SshHostConfig {
            alias: "rust-build-arm64".to_string(),
            host_name: Some("192.168.50.42".to_string()),
            user: Some("builder".to_string()),
            port: Some(22),
            identity_file: Some("~/.ssh/id_ed25519".to_string()),
            proxy_jump: None,
            forward_agent: true,
            local_forwards: vec!["127.0.0.1:8080:127.0.0.1:8080".to_string()],
            remote_forwards: vec!["9000:127.0.0.1:9000".to_string()],
        },
    ]
}

/// Returns a deterministic mock SFTP directory tree for unit tests only.
pub fn mock_sftp_tree(path: &str) -> Vec<SftpEntry> {
    let normalized = normalize_remote_path(path);
    match normalized.as_str() {
        "/" => vec![
            SftpEntry {
                name: "etc".to_string(),
                path: "/etc".to_string(),
                is_dir: true,
                size_bytes: 4096,
                permissions: "drwxr-xr-x".to_string(),
                modified_ms: 1_733_000_000_000,
            },
            SftpEntry {
                name: "home".to_string(),
                path: "/home".to_string(),
                is_dir: true,
                size_bytes: 4096,
                permissions: "drwxr-xr-x".to_string(),
                modified_ms: 1_733_100_000_000,
            },
            SftpEntry {
                name: "srv".to_string(),
                path: "/srv".to_string(),
                is_dir: true,
                size_bytes: 4096,
                permissions: "drwxr-xr-x".to_string(),
                modified_ms: 1_733_200_000_000,
            },
        ],
        "/srv" => vec![SftpEntry {
            name: "app".to_string(),
            path: "/srv/app".to_string(),
            is_dir: true,
            size_bytes: 4096,
            permissions: "drwxr-xr-x".to_string(),
            modified_ms: 1_733_250_000_000,
        }],
        "/srv/app" => vec![
            SftpEntry {
                name: "src".to_string(),
                path: "/srv/app/src".to_string(),
                is_dir: true,
                size_bytes: 4096,
                permissions: "drwxr-xr-x".to_string(),
                modified_ms: 1_733_260_000_000,
            },
            SftpEntry {
                name: "Cargo.toml".to_string(),
                path: "/srv/app/Cargo.toml".to_string(),
                is_dir: false,
                size_bytes: 1_420,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_261_000_000,
            },
            SftpEntry {
                name: "docker-compose.yml".to_string(),
                path: "/srv/app/docker-compose.yml".to_string(),
                is_dir: false,
                size_bytes: 2_380,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_262_000_000,
            },
            SftpEntry {
                name: "README.md".to_string(),
                path: "/srv/app/README.md".to_string(),
                is_dir: false,
                size_bytes: 3_110,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_263_000_000,
            },
        ],
        "/srv/app/src" => vec![
            SftpEntry {
                name: "main.rs".to_string(),
                path: "/srv/app/src/main.rs".to_string(),
                is_dir: false,
                size_bytes: 4_812,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_270_000_000,
            },
            SftpEntry {
                name: "server.rs".to_string(),
                path: "/srv/app/src/server.rs".to_string(),
                is_dir: false,
                size_bytes: 7_240,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_271_000_000,
            },
        ],
        "/home" => vec![SftpEntry {
            name: "deploy".to_string(),
            path: "/home/deploy".to_string(),
            is_dir: true,
            size_bytes: 4096,
            permissions: "drwxr-x---".to_string(),
            modified_ms: 1_733_200_000_000,
        }],
        "/home/deploy" => vec![
            SftpEntry {
                name: "workspace".to_string(),
                path: "/home/deploy/workspace".to_string(),
                is_dir: true,
                size_bytes: 4096,
                permissions: "drwxr-xr-x".to_string(),
                modified_ms: 1_733_280_000_000,
            },
            SftpEntry {
                name: ".bashrc".to_string(),
                path: "/home/deploy/.bashrc".to_string(),
                is_dir: false,
                size_bytes: 1_850,
                permissions: "-rw-r--r--".to_string(),
                modified_ms: 1_733_210_000_000,
            },
        ],
        "/etc" => vec![SftpEntry {
            name: "hosts".to_string(),
            path: "/etc/hosts".to_string(),
            is_dir: false,
            size_bytes: 412,
            permissions: "-rw-r--r--".to_string(),
            modified_ms: 1_733_050_000_000,
        }],
        _ => Vec::new(),
    }
}
