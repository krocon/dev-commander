//! Remote SSH/DevContainer, Kubernetes, and Live Share / Collaboration
//! part of the IPC contract export (`export_ipc_types`).

use super::{TypeCollector, ser};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn register_types(c: &mut TypeCollector) {
    // 21. Remote & Kubernetes
    c.register::<dc_remote::SshHostConfig>();
    c.register::<dc_remote::SftpEntry>();
    c.register::<dc_remote::ActiveSshTunnelInfo>();
    c.register::<dc_remote::DevContainerConfig>();
    c.register::<dc_k8s::KubeConfigSummary>();
    c.register::<dc_k8s::K8sPodInfo>();
    c.register::<dc_k8s::K8sWorkloadInfo>();
    c.register::<dc_k8s::K8sServiceInfo>();
    c.register::<dc_k8s::K8sSecretEntry>();
    c.register::<dc_k8s::HelmReleaseInfo>();

    // 22. Live Share / Collaboration
    c.register::<dc_collab::CollabParticipant>();
    c.register::<dc_collab::RemotePresence>();
    c.register::<dc_collab::CollabChatMessage>();
    c.register::<dc_collab::CollabSessionSnapshot>();
    c.register::<dc_collab::CollabLiveEvent>();
}

pub(super) fn remote_k8s_fixtures() -> Result<Value, String> {
    let ssh_host = dc_remote::SshHostConfig {
        alias: "dev-box".to_string(),
        host_name: Some("10.0.0.5".to_string()),
        user: Some("dev".to_string()),
        port: Some(22),
        identity_file: Some("~/.ssh/id_ed25519".to_string()),
        proxy_jump: None,
        forward_agent: false,
        local_forwards: Vec::new(),
        remote_forwards: Vec::new(),
    };
    let sftp_entry = dc_remote::SftpEntry {
        name: "src".to_string(),
        path: "/home/dev/src".to_string(),
        is_dir: true,
        size_bytes: 4096,
        permissions: "drwxr-xr-x".to_string(),
        modified_ms: 1_733_500_000_000,
    };
    let ssh_tunnel = dc_remote::ActiveSshTunnelInfo {
        id: "tun-1".to_string(),
        host_alias: "dev-box".to_string(),
        kind: dc_remote::SshTunnelKind::Local,
        local_port: 5432,
        remote_target: "127.0.0.1:5432".to_string(),
        pid: Some(9001),
        active: true,
    };
    let devcontainer = dc_remote::DevContainerConfig {
        name: "Rust & Node".to_string(),
        image: Some("mcr.microsoft.com/devcontainers/rust:1".to_string()),
        build: None,
        docker_compose_file: Vec::new(),
        service: None,
        workspace_folder: Some("/workspaces/app".to_string()),
        forward_ports: vec![1460],
        mounts: Vec::new(),
        features: Vec::new(),
        post_create_command: None,
        post_start_command: None,
        post_attach_command: None,
        initialize_command: None,
        on_create_command: None,
        update_content_command: None,
        remote_env: BTreeMap::new(),
        run_args: Vec::new(),
        source_path: Some(".devcontainer/devcontainer.json".to_string()),
    };
    let kube_summary = dc_k8s::KubeConfigSummary {
        current_context: Some("staging".to_string()),
        contexts: vec![dc_k8s::KubeContextInfo {
            name: "staging".to_string(),
            cluster: "staging-cluster".to_string(),
            namespace: "default".to_string(),
            user: "dev".to_string(),
            is_production: false,
        }],
        clusters: vec![dc_k8s::KubeClusterEntry {
            name: "staging-cluster".to_string(),
            server: "https://127.0.0.1:6443".to_string(),
        }],
        users: vec!["dev".to_string()],
    };
    let k8s_pod = dc_k8s::K8sPodInfo {
        name: "api-0".to_string(),
        namespace: "default".to_string(),
        status: "Running".to_string(),
        ready: "1/1".to_string(),
        restarts: 0,
        cpu: "12m".to_string(),
        memory: "64Mi".to_string(),
        age: "5m".to_string(),
        node: "node-1".to_string(),
        containers: vec!["api".to_string()],
        ports: vec![8080],
        labels: BTreeMap::new(),
    };
    let k8s_workload = dc_k8s::K8sWorkloadInfo {
        kind: dc_k8s::K8sResourceKind::Deployment,
        name: "api".to_string(),
        namespace: "default".to_string(),
        desired_replicas: 2,
        ready_replicas: 2,
        available_replicas: 2,
        image: "ghcr.io/acme/api:1.0".to_string(),
        age: "1h".to_string(),
        rollout_revision: 1,
        ports: vec![8080],
    };
    let k8s_service = dc_k8s::K8sServiceInfo {
        name: "api-svc".to_string(),
        namespace: "default".to_string(),
        service_type: "ClusterIP".to_string(),
        cluster_ip: "10.96.0.10".to_string(),
        external_ip: None,
        ports: vec!["80:8080/TCP".to_string()],
        selector: BTreeMap::new(),
    };
    let k8s_secret = dc_k8s::K8sSecretEntry {
        name: "api-secret".to_string(),
        namespace: "default".to_string(),
        secret_type: "Opaque".to_string(),
        data: BTreeMap::from([("TOKEN".to_string(), "********".to_string())]),
        masked: true,
        key_count: 1,
        age: "1h".to_string(),
    };
    let helm_release = dc_k8s::HelmReleaseInfo {
        name: "api-chart".to_string(),
        namespace: "default".to_string(),
        chart: "api-1.0.0".to_string(),
        app_version: "1.0.0".to_string(),
        revision: 1,
        status: "deployed".to_string(),
        updated: "2026-12-08T12:00:00Z".to_string(),
        values_preview: "replicaCount: 2".to_string(),
    };
    Ok(json!({
        "sshHost": ser(&ssh_host)?,
        "sftpEntry": ser(&sftp_entry)?,
        "sshTunnel": ser(&ssh_tunnel)?,
        "devContainer": ser(&devcontainer)?,
        "kubeSummary": ser(&kube_summary)?,
        "pod": ser(&k8s_pod)?,
        "workload": ser(&k8s_workload)?,
        "service": ser(&k8s_service)?,
        "secret": ser(&k8s_secret)?,
        "helmRelease": ser(&helm_release)?,
    }))
}

pub(super) fn collab_fixtures() -> Result<Value, String> {
    let collab_participant = dc_collab::CollabParticipant {
        id: "host-1".to_string(),
        site_id: 1,
        name: "Alice".to_string(),
        role: dc_collab::ParticipantRole::Host,
        permissions: dc_collab::ParticipantPermissions {
            can_edit: true,
            can_run_terminal: true,
            can_control_debugger: true,
        },
        color_token: "--dc-accent".to_string(),
        fingerprint: "sha256:abc123".to_string(),
        following_id: None,
    };
    let collab_presence = dc_collab::RemotePresence {
        participant_id: "host-1".to_string(),
        name: "Alice".to_string(),
        color_token: "--dc-accent".to_string(),
        file_path: "src/app.ts".to_string(),
        line: 3,
        column: 5,
        selection_end_line: None,
        selection_end_col: Some(12),
        following_id: None,
    };
    let collab_chat = dc_collab::CollabChatMessage {
        id: "msg-1".to_string(),
        sender_id: "host-1".to_string(),
        sender_name: "Alice".to_string(),
        text: "Reviewing diff".to_string(),
        code_ref: Some("src/app.ts:3".to_string()),
        timestamp_ms: 1_733_500_000_000,
    };
    let collab_snapshot = dc_collab::CollabSessionSnapshot {
        session_id: "sess-collab-1".to_string(),
        invite_token: "dc-live-token".to_string(),
        invite_expires_at_ms: 1_733_503_600_000,
        host_id: "host-1".to_string(),
        active: true,
        participants: vec![collab_participant.clone()],
        pending_requests: Vec::new(),
        presences: vec![collab_presence.clone()],
        chat: vec![collab_chat.clone()],
        spotlight: None,
        shared_files: vec!["src/app.ts".to_string()],
    };
    let collab_event = dc_collab::CollabLiveEvent::Snapshot {
        snapshot: collab_snapshot.clone(),
    };
    Ok(json!({
        "participant": ser(&collab_participant)?,
        "presence": ser(&collab_presence)?,
        "chat": ser(&collab_chat)?,
        "snapshot": ser(&collab_snapshot)?,
        "liveEvent": ser(&collab_event)?,
    }))
}
