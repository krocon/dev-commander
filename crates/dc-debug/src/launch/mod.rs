//! Launch configuration parsing/generation (`.dev-commander/launch.json` and `.vscode/launch.json`),
//! JSONC sanitization, variable expansion, preset generation, and cross-platform adapter discovery.

mod config_io;
mod discovery;
mod presets;
#[cfg(test)]
mod tests;
mod variables;
mod zero_config;

pub use config_io::{
    dev_commander_launch_path, load_workspace_launch_configs, parse_launch_json,
    read_launch_config_file, save_dev_commander_launch_config, strip_jsonc, vscode_launch_path,
};
pub use discovery::{
    default_extension_search_dirs, detect_debug_adapters, detect_debug_adapters_in_dirs,
    detect_debug_adapters_with_adapters_dir, detect_debug_adapters_with_env,
    find_executable_in_path,
};
pub use presets::{
    LaunchPresetKind, default_launch_presets, generate_launch_config_file, generate_launch_preset,
};
pub use variables::{
    VariableExpansionContext, expand_launch_configuration, expand_launch_variables,
};
pub use zero_config::{
    build_zero_config_cargo_launch, build_zero_config_file_launch, build_zero_config_launch,
    build_zero_config_npm_script_launch, build_zero_config_test_launch,
    detect_workspace_package_manager, parse_cargo_artifact_executable,
    resolve_cargo_launch_executable,
};
