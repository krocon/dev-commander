//! `dc-server` — Headless remote workspace server binary for Dev Commander.
//!
//! Usage:
//!   dc-server --stdio [--workspace <DIR>] [--trusted <true|false>]
//!   dc-server --version
//!   dc-server --print-platform

use dc_remote::{REMOTE_SERVER_VERSION, RemotePlatform};
use dc_remote_server::{RemoteServerConfig, run_stdio_server};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
Dev Commander Remote Workspace Server (dc-server)

USAGE:
  dc-server --stdio [--workspace <DIR>] [--trusted <true|false>] [--config-dir <DIR>]
  dc-server --version
  dc-server --print-platform
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut stdio = false;
    let mut workspace: Option<PathBuf> = None;
    let mut trusted = false;
    let mut config_dir: Option<PathBuf> = None;
    let mut reported_version = REMOTE_SERVER_VERSION.to_string();

    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-v" | "--version" => {
                println!("dc-server {reported_version}");
                return ExitCode::SUCCESS;
            }
            "--print-platform" => {
                let p = RemotePlatform::current_host();
                println!(
                    "{{\"os\":\"{}\",\"arch\":\"{}\",\"triple\":\"{}\",\"version\":\"{}\"}}",
                    p.os,
                    p.arch,
                    p.canonical_triple(),
                    reported_version
                );
                return ExitCode::SUCCESS;
            }
            "--stdio" => {
                stdio = true;
            }
            "--workspace" => {
                if let Some(val) = args.get(i + 1) {
                    workspace = Some(PathBuf::from(val));
                    i += 1;
                }
            }
            "--trusted" => {
                if let Some(val) = args.get(i + 1) {
                    trusted = matches!(val.to_ascii_lowercase().as_str(), "true" | "1" | "yes");
                    i += 1;
                }
            }
            "--config-dir" => {
                if let Some(val) = args.get(i + 1) {
                    config_dir = Some(PathBuf::from(val));
                    i += 1;
                }
            }
            "--override-version" => {
                // Used by version-conflict integration tests to verify mismatch detection & upgrade.
                if let Some(val) = args.get(i + 1) {
                    reported_version = val.clone();
                    i += 1;
                }
            }
            other => {
                eprintln!("dc-server: unknown argument '{other}'\n\n{USAGE}");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }

    if !stdio {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }

    let ws_root =
        workspace.unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")));
    let mut cfg = RemoteServerConfig::new(ws_root);
    cfg.trusted = trusted;
    cfg.reported_version = reported_version;
    if let Some(dir) = config_dir {
        cfg.config_dir = dir;
    }

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("dc-server: failed to initialize tokio runtime: {err}");
            return ExitCode::from(1);
        }
    };

    match rt.block_on(run_stdio_server(cfg)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("dc-server: {}", err.message);
            ExitCode::from(1)
        }
    }
}
