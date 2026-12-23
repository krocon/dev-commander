mod escapes_and_git;
mod restricted_mode;
mod restricted_mode_infra;
mod sessions_and_packs;

use crate::commands::BackendState;

#[test]
fn app_command_manifest_contains_core_and_dangerous_commands() {
    assert!(crate::command_manifest::APP_COMMANDS.contains(&"shell_spawn_session"));
    assert!(crate::command_manifest::APP_COMMANDS.contains(&"ai_sandbox_status"));
    assert!(crate::command_manifest::APP_COMMANDS.contains(&"security_trust_folder"));
    let state = BackendState::default();
    state.register_preview_port(41730);
    assert_eq!(state.active_preview_ports_snapshot(), vec![41730]);
    state.unregister_preview_port(41730);
    assert!(state.active_preview_ports_snapshot().is_empty());
}
