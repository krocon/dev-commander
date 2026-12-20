use super::*;
use tempfile::TempDir;

#[test]
fn parses_multi_host_ssh_config_with_openssh_first_match_wins_precedence() {
    let raw = r#"
Host staging staging-alt
    HostName 10.0.1.50
    User deploy
    ProxyJump bastion.internal
    LocalForward 5432 127.0.0.1:5432
    RemoteForward 9000 localhost:9000
    Password should-never-be-stored # non-standard ignored directive

Host db-node
    HostName=10.0.2.20
    Port=54322
    ForwardAgent no

Host *.internal
    User internal-ops
    LocalForward 127.0.0.1:6379 127.0.0.1:6379

# Global defaults at bottom apply ONLY to unset options (OpenSSH first-match-wins)
Host *
    User default-user
    Port 2200
    IdentityFile "~/.ssh/id_ed25519"
    ForwardAgent yes
"#;

    let hosts = parse_ssh_config(raw);
    assert_eq!(hosts.len(), 3);

    let staging = &hosts[0];
    assert_eq!(staging.alias, "staging");
    assert_eq!(staging.host_name.as_deref(), Some("10.0.1.50"));
    assert_eq!(staging.user.as_deref(), Some("deploy"));
    assert_eq!(staging.port, Some(2200));
    assert_eq!(staging.identity_file.as_deref(), Some("~/.ssh/id_ed25519"));
    assert_eq!(staging.proxy_jump.as_deref(), Some("bastion.internal"));
    assert!(staging.forward_agent);
    assert_eq!(staging.local_forwards, vec!["5432:127.0.0.1:5432"]);
    assert_eq!(staging.remote_forwards, vec!["9000:localhost:9000"]);

    let staging_alt = &hosts[1];
    assert_eq!(staging_alt.alias, "staging-alt");
    assert_eq!(staging_alt.host_name.as_deref(), Some("10.0.1.50"));

    let db = &hosts[2];
    assert_eq!(db.alias, "db-node");
    assert_eq!(db.host_name.as_deref(), Some("10.0.2.20"));
    assert_eq!(db.user.as_deref(), Some("default-user"));
    assert_eq!(db.port, Some(54322));
    assert!(!db.forward_agent);

    let serialized = serde_json::to_string(&hosts).expect("serialize ssh hosts");
    assert!(!serialized.contains("should-never-be-stored"));
    assert!(serialized.contains("\"hostName\""));
}

#[test]
fn enforces_true_first_match_wins_when_wildcard_appears_before_concrete_host() {
    let raw = r#"
Host *
    User global-first
    Port 2200

Host prod-box
    HostName 10.10.0.5
    User specific-later
    Port 2222
"#;
    let hosts = parse_ssh_config(raw);
    assert_eq!(hosts.len(), 1);
    // OpenSSH spec: the FIRST obtained value for each parameter wins!
    assert_eq!(hosts[0].user.as_deref(), Some("global-first"));
    assert_eq!(hosts[0].port, Some(2200));
    assert_eq!(hosts[0].host_name.as_deref(), Some("10.10.0.5"));
}

#[test]
fn resolves_ssh_include_directives_and_match_blocks_with_cycle_guard() {
    let dir = TempDir::new().expect("ssh temp dir");
    let conf_d = dir.path().join("config.d");
    std::fs::create_dir_all(&conf_d).expect("mkdir config.d");

    std::fs::write(
        conf_d.join("01-prod.conf"),
        "Include ../config\nHost api-prod\n  HostName 10.99.0.1\n  User ops\n",
    )
    .expect("write include");

    let main_cfg = dir.path().join("config");
    std::fs::write(
            &main_cfg,
            "Include config.d/*.conf\nMatch host api-*\n  Port 2244\nMatch all\n  IdentityFile ~/.ssh/id_match\n",
        )
        .expect("write main config");

    let hosts = load_ssh_config_file(&main_cfg).expect("load with include");
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].alias, "api-prod");
    assert_eq!(hosts[0].host_name.as_deref(), Some("10.99.0.1"));
    assert_eq!(hosts[0].user.as_deref(), Some("ops"));
    assert_eq!(hosts[0].port, Some(2244));
    assert_eq!(hosts[0].identity_file.as_deref(), Some("~/.ssh/id_match"));
}

#[test]
fn inherits_bottom_of_file_host_star_defaults() {
    let raw = r#"
Host app-eu
    HostName eu.example.com

Host *
    User ubuntu
    IdentityFile ~/.ssh/shared_key
    ForwardAgent yes
"#;
    let hosts = parse_ssh_config(raw);
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0].user.as_deref(), Some("ubuntu"));
    assert_eq!(hosts[0].identity_file.as_deref(), Some("~/.ssh/shared_key"));
    assert!(hosts[0].forward_agent);
}

#[test]
fn builds_safe_ssh_terminal_command_with_all_tunnel_kinds() {
    let host = SshHostConfig {
        alias: "staging-dev".to_string(),
        host_name: Some("10.24.0.18".to_string()),
        user: Some("deploy".to_string()),
        port: Some(2222),
        identity_file: Some("~/.ssh/id_ed25519".to_string()),
        proxy_jump: Some("bastion.internal".to_string()),
        forward_agent: true,
        local_forwards: vec!["5432 127.0.0.1:5432".to_string()],
        remote_forwards: vec!["8080 127.0.0.1:3000".to_string()],
    };
    let tunnels = vec![
        SshTunnelSpec {
            id: "t-local".to_string(),
            kind: SshTunnelKind::Local,
            bind_address: Some("127.0.0.1".to_string()),
            local_port: 15432,
            remote_host: Some("db.internal".to_string()),
            remote_port: Some(5432),
            label: Some("Postgres".to_string()),
        },
        SshTunnelSpec {
            id: "t-remote".to_string(),
            kind: SshTunnelKind::Remote,
            bind_address: None,
            local_port: 4200,
            remote_host: Some("127.0.0.1".to_string()),
            remote_port: Some(14200),
            label: Some("Dev UI".to_string()),
        },
        SshTunnelSpec {
            id: "t-socks".to_string(),
            kind: SshTunnelKind::DynamicSocks,
            bind_address: Some("127.0.0.1".to_string()),
            local_port: 1080,
            remote_host: None,
            remote_port: None,
            label: Some("SOCKS".to_string()),
        },
    ];

    let cmd = build_ssh_terminal_command(&host, &tunnels);
    assert!(cmd[0].starts_with("ssh"));
    assert!(cmd.windows(2).any(|w| w == ["-p", "2222"]));
    assert!(cmd.windows(2).any(|w| w == ["-i", "~/.ssh/id_ed25519"]));
    assert!(cmd.windows(2).any(|w| w == ["-J", "bastion.internal"]));
    assert!(cmd.contains(&"-A".to_string()));
    assert!(cmd.windows(2).any(|w| w == ["-L", "5432:127.0.0.1:5432"]));
    assert!(cmd.windows(2).any(|w| w == ["-R", "8080:127.0.0.1:3000"]));
    assert!(
        cmd.windows(2)
            .any(|w| w == ["-L", "127.0.0.1:15432:db.internal:5432"])
    );
    assert!(cmd.windows(2).any(|w| w == ["-R", "14200:127.0.0.1:4200"]));
    assert!(cmd.windows(2).any(|w| w == ["-D", "127.0.0.1:1080"]));
    assert_eq!(cmd[cmd.len() - 2].as_str(), "--");
    assert_eq!(cmd.last().map(String::as_str), Some("staging-dev"));
}

#[test]
fn loads_ssh_config_from_tempdir_and_mocks_sftp_tree() {
    let dir = TempDir::new().expect("create tempdir");
    let cfg_path = dir.path().join("config");
    std::fs::write(&cfg_path, "Host demo\n  HostName 127.0.0.1\n  User dev\n")
        .expect("write ssh config");

    let parsed = load_ssh_config_file(&cfg_path).expect("load ssh config");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].alias, "demo");

    assert!(!mock_ssh_hosts().is_empty());
    let root_entries = mock_sftp_tree("/");
    assert!(root_entries.iter().any(|e| e.name == "srv" && e.is_dir));
    let app_entries = mock_sftp_tree("/srv/app/");
    assert!(
        app_entries
            .iter()
            .any(|e| e.name == "Cargo.toml" && !e.is_dir)
    );
}

#[test]
fn sanitizes_option_injection_in_ssh_command_and_serializes_transport() {
    let malicious = SshHostConfig {
        alias: "-oProxyCommand=evil".to_string(),
        host_name: Some("--evil.example.com".to_string()),
        user: Some("-oUser=bad".to_string()),
        port: Some(22),
        identity_file: Some("-oIdentityFile=/tmp/x".to_string()),
        proxy_jump: Some("-oJump=x".to_string()),
        forward_agent: false,
        local_forwards: Vec::new(),
        remote_forwards: Vec::new(),
    };
    let cmd = build_ssh_terminal_command(&malicious, &[]);
    assert!(!cmd.iter().any(|arg| arg.contains("ProxyCommand")));
    assert!(!cmd.iter().any(|arg| arg.starts_with("-o")));
    assert_eq!(cmd[cmd.len() - 2].as_str(), "--");
    assert_eq!(cmd.last().map(String::as_str), Some("evil.example.com"));

    // Whitespace and control characters must never leak into host/user arguments.
    let ws_host = SshHostConfig {
        alias: "prod box\n-oEvil=1".to_string(),
        host_name: Some("10.0.0.1\tbad".to_string()),
        user: Some("ops user".to_string()),
        port: None,
        identity_file: None,
        proxy_jump: None,
        forward_agent: false,
        local_forwards: Vec::new(),
        remote_forwards: Vec::new(),
    };
    let ws_cmd = build_ssh_terminal_command(&ws_host, &[]);
    assert!(
        ws_cmd
            .iter()
            .all(|a| !a.chars().any(|c| c.is_whitespace() || c.is_control()))
    );

    let json = serde_json::to_string(&WorkspaceTransport::DevContainer)
        .expect("serialize WorkspaceTransport");
    assert_eq!(json, "\"devContainer\"");
}

#[test]
fn parses_real_sftp_ls_la_output_cleanly() {
    let output = r#"
sftp> ls -la "/srv/app"
drwxr-xr-x    5 deploy   deploy       4096 Dec  4 18:10 .
drwxr-xr-x    3 root     root         4096 Dec  4 18:00 ..
drwxr-xr-x    2 deploy   deploy       4096 Dec  4 19:22 crates
-rw-r--r--    1 deploy   deploy       1842 Dec  4 19:22 Cargo.toml
-rw-r--r--    1 deploy   deploy       2310 Dec  4 20:15 my file.txt
"#;
    let parsed = parse_sftp_ls_output(output, "/srv/app/");
    assert_eq!(parsed.len(), 3);
    assert_eq!(parsed[0].name, "crates");
    assert!(parsed[0].is_dir);
    assert_eq!(parsed[0].path, "/srv/app/crates");
    assert_eq!(parsed[1].name, "Cargo.toml");
    assert!(!parsed[1].is_dir);
    assert_eq!(parsed[1].size_bytes, 1842);
    assert_eq!(parsed[2].name, "my file.txt");
}
