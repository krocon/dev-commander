//! SSH Host Manager, SFTP remote browser, SSH tunnels & Dev Container (`.devcontainer/devcontainer.json`) engine.

pub mod devcontainer;
pub mod ssh;

pub use devcontainer::{
    DevContainerBuildSpec, DevContainerConfig, DevContainerStartupPlan, DevContainerTemplateKind,
    discover_devcontainers, generate_devcontainer_template, parse_devcontainer_json,
    plan_devcontainer_startup,
};
pub use ssh::{
    SftpEntry, SshHostConfig, SshTunnelKind, SshTunnelSpec, WorkspaceTransport,
    build_ssh_terminal_command, default_ssh_config_path, load_ssh_config_file, mock_sftp_tree,
    mock_ssh_hosts, parse_ssh_config,
};
