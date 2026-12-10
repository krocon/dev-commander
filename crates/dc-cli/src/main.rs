//! `dc` — Cross-platform command-line launcher & extension authoring CLI for Dev Commander.

use dc_core::{CliExtSubcommand, CliLaunchAction, ParsedCliInvocation, parse_cli_args_strict};
use dc_ext::{
    build_extension_project, pack_extension_manifest_archive, publish_extension_to_registry,
    scaffold_extension_template, scaffold_wit_extension, test_extension_project,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

pub const USAGE_TEXT: &str = "\
Dev Commander CLI (`dc`)

USAGE:
  dc [OPTIONS] [PATH[:LINE[:COL]] ...]
  dc --diff <LEFT> <RIGHT>
  dc --merge <BASE> <LEFT> <RIGHT> [-o <OUTPUT>]
  dc --light-edit <FILE>
  dc mcp [--lockfile <PATH>]
  dc ext new <NAME> [--template wasm|language-pack|theme] [--dir <DIR>]
  dc ext build [<DIR>] [--release|--debug]
  dc ext test [<DIR>]
  dc ext publish [<DIR>] [--registry-dir <DIR>] [-o <ARCHIVE.dc-ext>]
  dc ext init <NAME> [--template theme|language|wasm-plugin] [--dir <DIR>]
  dc ext pack <DIR> [-o <ARCHIVE.dc-ext>]

OPTIONS:
  -w, --wait               Wait for the launched desktop process to exit and forward its exit code
  -n, --new-window         Open target(s) in a new window
  -g, --goto <FILE:L[:C]>  Open file at specific 1-based line and optional column
  -e, --light-edit <FILE>  Open single file directly in standalone Super-Editor
  -d, --diff <L> <R>       Launch File-Compare 2-way diff (files or folders)
  -m, --merge <B> <L> <R>  Launch File-Compare 3-way merge (-o <OUTPUT>)
      --print-plan         Print the resolved launch plan as JSON without spawning a GUI
  -h, --help               Show this help text
  -v, --version            Show version information
";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchPlan {
    pub binary_name: String,
    pub args: Vec<String>,
    pub wait: bool,
}

#[cfg(windows)]
fn exe_name(base: &str) -> String {
    format!("{base}.exe")
}

#[cfg(not(windows))]
fn exe_name(base: &str) -> String {
    base.to_string()
}

/// Resolves which Dev Commander executable and CLI argv should handle `invocation`.
pub fn build_launch_plan(invocation: &ParsedCliInvocation) -> Option<LaunchPlan> {
    match &invocation.action {
        CliLaunchAction::OpenWorkspace { path } => {
            let mut args = Vec::new();
            if invocation.new_window {
                args.push("--new-window".to_string());
            }
            if let Some(p) = path {
                args.push(p.clone());
            }
            Some(LaunchPlan {
                binary_name: exe_name("dev-commander-ide"),
                args,
                wait: invocation.wait,
            })
        }
        CliLaunchAction::OpenFileAt { path, line, column } => {
            let mut args = Vec::new();
            if invocation.new_window {
                args.push("--new-window".to_string());
            }
            args.push("--goto".to_string());
            args.push(format!("{path}:{line}:{column}"));
            Some(LaunchPlan {
                binary_name: exe_name("dev-commander-ide"),
                args,
                wait: invocation.wait,
            })
        }
        CliLaunchAction::OpenFiles { targets } => {
            let mut args = Vec::new();
            if invocation.new_window {
                args.push("--new-window".to_string());
            }
            for target in targets {
                match (target.line, target.column) {
                    (Some(l), Some(c)) => args.push(format!("{}:{l}:{c}", target.path)),
                    (Some(l), None) => args.push(format!("{}:{l}", target.path)),
                    _ => args.push(target.path.clone()),
                }
            }
            Some(LaunchPlan {
                binary_name: exe_name("dev-commander-ide"),
                args,
                wait: invocation.wait,
            })
        }
        CliLaunchAction::LightEdit { path } => Some(LaunchPlan {
            binary_name: exe_name("super-editor"),
            args: vec![path.clone()],
            wait: invocation.wait,
        }),
        CliLaunchAction::Diff { left, right } => Some(LaunchPlan {
            binary_name: exe_name("file-compare"),
            args: vec![left.clone(), right.clone()],
            wait: invocation.wait,
        }),
        CliLaunchAction::Merge {
            base,
            left,
            right,
            output,
        } => Some(LaunchPlan {
            binary_name: exe_name("file-compare"),
            args: vec![
                "--merge".to_string(),
                base.clone(),
                left.clone(),
                right.clone(),
                "-o".to_string(),
                output.clone(),
            ],
            wait: true, // Merge workflows always wait for exit code (git mergetool semantics)
        }),
        CliLaunchAction::Ext(_)
        | CliLaunchAction::Mcp { .. }
        | CliLaunchAction::ShowHelp
        | CliLaunchAction::ShowVersion => None,
    }
}

/// Finds a sibling executable next to the running `dc` binary, falling back to `$PATH`.
fn resolve_target_executable(binary_name: &str) -> PathBuf {
    if let Ok(current_exe) = std::env::current_exe()
        && let Some(dir) = current_exe.parent()
    {
        let sibling = dir.join(binary_name);
        if sibling.is_file() {
            return sibling;
        }
    }
    PathBuf::from(binary_name)
}

fn run_ext_command(cmd: &CliExtSubcommand) -> Result<String, String> {
    match cmd {
        CliExtSubcommand::Init {
            name,
            template,
            dir,
        } => {
            let target_dir = dir.as_deref().map(PathBuf::from).unwrap_or_else(|| {
                PathBuf::from(name.trim().to_ascii_lowercase().replace(' ', "-"))
            });
            let created = scaffold_extension_template(&target_dir, name, template)
                .map_err(|err| err.message)?;
            Ok(format!(
                "Scaffolded '{}' ({template}) in {} ({} files created).",
                name,
                target_dir.display(),
                created.len()
            ))
        }
        CliExtSubcommand::New {
            name,
            template,
            dir,
        } => {
            let target_dir = dir.as_deref().map(PathBuf::from).unwrap_or_else(|| {
                PathBuf::from(name.trim().to_ascii_lowercase().replace(' ', "-"))
            });
            let created =
                scaffold_wit_extension(&target_dir, name, template).map_err(|err| err.message)?;
            Ok(format!(
                "Created extension '{}' ({template}) in {} ({} files).",
                name,
                target_dir.display(),
                created.len()
            ))
        }
        CliExtSubcommand::Build {
            source_dir,
            release,
        } => {
            let report = build_extension_project(Path::new(source_dir), *release)
                .map_err(|err| err.message)?;
            match (report.wasm_output_path, report.wasm_sha256) {
                (Some(path), Some(sha)) => Ok(format!(
                    "Built {} v{} -> {} ({} bytes, sha256: {}).",
                    report.extension_id,
                    report.version,
                    path.display(),
                    report.wasm_bytes_len,
                    sha
                )),
                _ => Ok(format!(
                    "Validated declarative extension {} v{}.",
                    report.extension_id, report.version
                )),
            }
        }
        CliExtSubcommand::Test { source_dir } => {
            let report =
                test_extension_project(Path::new(source_dir)).map_err(|err| err.message)?;
            Ok(format!(
                "Tested {} (manifestValid={}, wasmActivated={}, commands={}, diagnostics={}, fuel={}).",
                report.extension_id,
                report.manifest_valid,
                report.wasm_activated,
                report.registered_commands.len(),
                report.diagnostics_count,
                report.fuel_consumed
            ))
        }
        CliExtSubcommand::Publish {
            source_dir,
            output_file,
            registry_dir,
        } => {
            let report = publish_extension_to_registry(
                Path::new(source_dir),
                output_file.as_deref().map(Path::new),
                registry_dir.as_deref().map(Path::new),
            )
            .map_err(|err| err.message)?;
            Ok(format!(
                "Published {} v{} -> {} (sha256: {}, {} bytes).",
                report.extension_id,
                report.version,
                report.archive_path.display(),
                report.sha256,
                report.archive_bytes
            ))
        }
        CliExtSubcommand::Pack {
            source_dir,
            output_file,
        } => {
            let src = Path::new(source_dir);
            let out = output_file
                .as_deref()
                .map(PathBuf::from)
                .unwrap_or_else(|| src.join("extension.dc-ext"));
            let packed = pack_extension_manifest_archive(src, &out).map_err(|err| err.message)?;
            Ok(format!(
                "Packed {} v{} -> {} (sha256: {}, {} bytes).",
                packed.extension_id,
                packed.version,
                out.display(),
                packed.sha256,
                packed.total_bytes
            ))
        }
    }
}

fn run_cli(args: &[String]) -> ExitCode {
    let invocation = match parse_cli_args_strict(args) {
        Ok(inv) => inv,
        Err(err) => {
            eprintln!("dc: {}\n\n{USAGE_TEXT}", err.message);
            return ExitCode::from(2);
        }
    };

    match &invocation.action {
        CliLaunchAction::ShowHelp => {
            println!("{USAGE_TEXT}");
            return ExitCode::SUCCESS;
        }
        CliLaunchAction::ShowVersion => {
            println!("dc {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        CliLaunchAction::Ext(ext_cmd) => match run_ext_command(ext_cmd) {
            Ok(msg) => {
                println!("{msg}");
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("dc ext: {err}");
                return ExitCode::from(1);
            }
        },
        CliLaunchAction::Mcp { lockfile } => return run_mcp_bridge_command(lockfile.as_deref()),
        _ => {}
    }

    let Some(plan) = build_launch_plan(&invocation) else {
        return ExitCode::SUCCESS;
    };

    if invocation.print_plan {
        match serde_json::to_string_pretty(&plan) {
            Ok(json) => {
                println!("{json}");
                return ExitCode::SUCCESS;
            }
            Err(err) => {
                eprintln!("dc: failed to serialize launch plan: {err}");
                return ExitCode::from(1);
            }
        }
    }

    let executable = resolve_target_executable(&plan.binary_name);
    let mut cmd = Command::new(&executable);
    cmd.args(&plan.args);

    if plan.wait {
        match cmd.status() {
            Ok(status) => {
                let code = status.code().unwrap_or(1).clamp(0, 255) as u8;
                ExitCode::from(code)
            }
            Err(err) => {
                eprintln!(
                    "dc: failed to launch '{}': {err}. Ensure Dev Commander binaries are installed on PATH.",
                    executable.display()
                );
                ExitCode::from(127)
            }
        }
    } else {
        match cmd.spawn() {
            Ok(_) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!(
                    "dc: failed to launch '{}': {err}. Ensure Dev Commander binaries are installed on PATH.",
                    executable.display()
                );
                ExitCode::from(127)
            }
        }
    }
}

fn run_mcp_bridge_command(lockfile: Option<&str>) -> ExitCode {
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("dc mcp: failed to start async runtime: {err}");
            return ExitCode::from(1);
        }
    };
    let path_opt = lockfile.map(PathBuf::from);
    match rt.block_on(dc_mcp::run_stdio_bridge(path_opt.as_deref())) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("dc mcp: {}", err.message);
            ExitCode::from(1)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    run_cli(&args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| (*i).to_string()).collect()
    }

    #[test]
    fn builds_correct_launch_plans_for_ide_editor_diff_and_merge() {
        let multi = parse_cli_args_strict(&s(&["--wait", "src/a.ts:12:4", "src/b.rs"]))
            .expect("parse multi");
        let plan = build_launch_plan(&multi).expect("plan");
        assert!(plan.binary_name.starts_with("dev-commander-ide"));
        assert!(plan.wait);
        assert_eq!(plan.args, vec!["src/a.ts:12:4", "src/b.rs"]);

        let light = parse_cli_args_strict(&s(&["--light-edit", "README.md"])).expect("light");
        let light_plan = build_launch_plan(&light).expect("light plan");
        assert!(light_plan.binary_name.starts_with("super-editor"));
        assert_eq!(light_plan.args, vec!["README.md"]);

        let diff = parse_cli_args_strict(&s(&["--diff", "a.txt", "b.txt"])).expect("diff");
        let diff_plan = build_launch_plan(&diff).expect("diff plan");
        assert!(diff_plan.binary_name.starts_with("file-compare"));
        assert_eq!(diff_plan.args, vec!["a.txt", "b.txt"]);

        let merge = parse_cli_args_strict(&s(&[
            "--merge", "base.rs", "left.rs", "right.rs", "-o", "out.rs",
        ]))
        .expect("merge");
        let merge_plan = build_launch_plan(&merge).expect("merge plan");
        assert!(merge_plan.binary_name.starts_with("file-compare"));
        assert!(merge_plan.wait, "merge mode must always wait for exit code");
        assert_eq!(
            merge_plan.args,
            vec!["--merge", "base.rs", "left.rs", "right.rs", "-o", "out.rs"]
        );
    }

    #[test]
    fn cli_rejects_unknown_flags_with_exit_code_2_and_runs_ext_init_pack() {
        assert_eq!(run_cli(&s(&["--unknown-flag"])), ExitCode::from(2));
        assert_eq!(run_cli(&s(&["--help"])), ExitCode::SUCCESS);
        assert_eq!(run_cli(&s(&["--version"])), ExitCode::SUCCESS);
        assert_eq!(
            run_cli(&s(&["--print-plan", "file1.ts:42:5", "file2.rs"])),
            ExitCode::SUCCESS
        );

        let tmp = TempDir::new().expect("tempdir");
        let ext_dir = tmp.path().join("demo-ext");
        let out_archive = tmp.path().join("demo.dc-ext");
        assert_eq!(
            run_cli(&s(&[
                "ext",
                "init",
                "Demo Plugin",
                "--template",
                "wasm-plugin",
                "--dir",
                ext_dir.to_str().expect("utf8 path"),
            ])),
            ExitCode::SUCCESS
        );
        assert_eq!(
            run_cli(&s(&[
                "ext",
                "pack",
                ext_dir.to_str().expect("utf8 path"),
                "-o",
                out_archive.to_str().expect("utf8 path"),
            ])),
            ExitCode::SUCCESS
        );
        assert!(out_archive.is_file());
    }
}
