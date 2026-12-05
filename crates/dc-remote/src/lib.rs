//! SSH Host Manager, SFTP remote browser, SSH tunnels & Dev Container (`.devcontainer/devcontainer.json`) engine.

pub mod devcontainer;
pub mod ssh;

pub use devcontainer::{
    DevContainerBuildSpec, DevContainerConfig, DevContainerRunResult, DevContainerStartupPlan,
    DevContainerTemplateKind, discover_devcontainers, generate_devcontainer_template,
    parse_devcontainer_json, plan_devcontainer_startup, start_devcontainer_live,
};
pub use ssh::{
    ActiveSshTunnelInfo, SftpEntry, SshHostConfig, SshTunnelKind, SshTunnelManager, SshTunnelSpec,
    WorkspaceTransport, build_ssh_terminal_command, default_ssh_config_path, list_sftp_dir_live,
    load_default_ssh_hosts, load_ssh_config_file, mock_sftp_tree, mock_ssh_hosts,
    parse_sftp_ls_output, parse_ssh_config,
};
