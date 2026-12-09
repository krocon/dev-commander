//! SSH Host Manager, SFTP remote browser, SSH tunnels, Dev Container engine, WSL support,
//! automatic `dc-server` bootstrap/upgrade, multiplexed remote workspace client, and
//! automatic port-forwarding.

pub mod bootstrap;
pub mod client;
pub mod devcontainer;
pub mod port_forward;
pub mod protocol;
pub mod recent;
pub mod ssh;
pub mod transport;
pub mod wsl;

pub use bootstrap::{
    RemotePlatform, bootstrap_remote_server, compute_sha256_bytes, compute_sha256_file,
    parse_server_version_output, parse_uname_platform, resolve_local_server_binary_for_platform,
    verify_sha256_hex,
};
pub use client::{
    DirtyBufferJournal, RemoteClientOptions, RemoteWorkspaceClient, VERSION_MISMATCH_PREFIX,
    is_version_mismatch_error,
};
pub use devcontainer::{
    DevContainerBuildSpec, DevContainerConfig, DevContainerRunResult, DevContainerStartupPlan,
    DevContainerTemplateKind, discover_devcontainers, generate_devcontainer_template,
    parse_devcontainer_json, plan_devcontainer_startup, start_devcontainer_live,
};
pub use port_forward::RemotePortForwardManager;
pub use protocol::{
    MAX_WIRE_FRAME_BYTES, REMOTE_PROTOCOL_VERSION, REMOTE_SERVER_VERSION, RemoteBootstrapReport,
    RemoteConnectRequest, RemoteConnectionPhase, RemoteConnectionStatusDto, RemoteDirEntry,
    RemoteDirtyBufferSnapshot, RemoteLifecycleEvent, RemotePortForwardInfo, RemoteRecentProject,
    RemoteReconnectResult, RemoteTargetKind, RemoteTargetSpec, RemoteWireEvent, ServerReadyInfo,
    WireEnvelope, WirePayload, WslDistroInfo, decode_wire_frame, encode_wire_frame,
};
pub use recent::{
    RECENT_REMOTE_PROJECTS_FILE_NAME, load_recent_remote_projects, record_recent_remote_project,
    remove_recent_remote_project,
};
pub use ssh::{
    ActiveSshTunnelInfo, SftpEntry, SshHostConfig, SshTunnelKind, SshTunnelManager, SshTunnelSpec,
    WorkspaceTransport, build_ssh_terminal_command, default_ssh_config_path, list_sftp_dir_live,
    load_default_ssh_hosts, load_ssh_config_file, parse_sftp_ls_output, parse_ssh_config,
};
pub use transport::{
    ENV_REMOTE_SERVER_BIN, build_docker_exec_argv, build_server_launch_argv, build_ssh_exec_argv,
    docker_bin, resolve_local_dc_server_binary, server_exe_name, shell_single_quote, ssh_bin,
    validate_container_id, validate_remote_path, validate_ssh_file_path, validate_ssh_token,
};
pub use wsl::{
    build_wsl_exec_argv, decode_wsl_list_output, list_wsl_distros_live, parse_wsl_list_verbose,
    validate_wsl_distro_name, validate_wsl_user, wsl_executable,
};
