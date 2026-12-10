//! CLI entrypoint for the self-hostable `dc-collab-relay` binary.

use dc_collab_relay::{
    DEFAULT_IDLE_TIMEOUT_SECS, DEFAULT_MAX_CLIENTS_PER_ROOM, DEFAULT_MAX_CONNECTIONS,
    DEFAULT_MAX_FRAME_BYTES, DEFAULT_MAX_MESSAGES_PER_SEC, DEFAULT_MAX_ROOMS, RelayConfig,
    RelayServer,
};
use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

fn print_usage() {
    eprintln!(
        "dc-collab-relay - Self-hostable zero-knowledge E2EE relay for Dev Commander Live Share\n\
         \n\
         USAGE:\n\
           dc-collab-relay [OPTIONS]\n\
         \n\
         OPTIONS:\n\
           --bind <ADDR>              Listen address (default: 127.0.0.1:8787, env: DC_RELAY_BIND)\n\
           --tls-cert <PATH>          PEM certificate chain path for wss:// (env: DC_RELAY_TLS_CERT)\n\
           --tls-key <PATH>           PEM private key path for wss:// (env: DC_RELAY_TLS_KEY)\n\
           --auth-token <TOKEN>       Optional pre-shared access token (env: DC_RELAY_AUTH_TOKEN)\n\
           --max-frame-bytes <BYTES>  Max WebSocket frame bytes (default: {DEFAULT_MAX_FRAME_BYTES})\n\
           --max-rooms <N>            Max concurrent rooms (default: {DEFAULT_MAX_ROOMS})\n\
           --max-clients <N>          Max clients per room (default: {DEFAULT_MAX_CLIENTS_PER_ROOM})\n\
           --max-connections <N>      Max global connections (default: {DEFAULT_MAX_CONNECTIONS})\n\
           --rate-limit <MSG_PER_S>   Max messages/sec per client (default: {DEFAULT_MAX_MESSAGES_PER_SEC})\n\
           --idle-timeout <SECS>      Idle disconnect seconds (default: {DEFAULT_IDLE_TIMEOUT_SECS})\n\
           -h, --help                 Show this help message"
    );
}

fn parse_args() -> Result<Option<RelayConfig>, String> {
    let mut cfg = RelayConfig::default();
    if let Ok(v) = env::var("DC_RELAY_BIND")
        && !v.trim().is_empty()
    {
        cfg.bind_addr = v;
    }
    if let Ok(v) = env::var("DC_RELAY_TLS_CERT")
        && !v.trim().is_empty()
    {
        cfg.tls_cert_path = Some(PathBuf::from(v));
    }
    if let Ok(v) = env::var("DC_RELAY_TLS_KEY")
        && !v.trim().is_empty()
    {
        cfg.tls_key_path = Some(PathBuf::from(v));
    }
    if let Ok(v) = env::var("DC_RELAY_AUTH_TOKEN")
        && !v.trim().is_empty()
    {
        cfg.auth_token = Some(v);
    }

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_usage();
                return Ok(None);
            }
            "--bind" => {
                cfg.bind_addr = args
                    .next()
                    .ok_or_else(|| "Missing value for --bind".to_string())?;
            }
            "--tls-cert" => {
                let p = args
                    .next()
                    .ok_or_else(|| "Missing value for --tls-cert".to_string())?;
                cfg.tls_cert_path = Some(PathBuf::from(p));
            }
            "--tls-key" => {
                let p = args
                    .next()
                    .ok_or_else(|| "Missing value for --tls-key".to_string())?;
                cfg.tls_key_path = Some(PathBuf::from(p));
            }
            "--auth-token" => {
                cfg.auth_token = Some(
                    args.next()
                        .ok_or_else(|| "Missing value for --auth-token".to_string())?,
                );
            }
            "--max-frame-bytes" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "Missing value for --max-frame-bytes".to_string())?;
                cfg.max_frame_bytes = raw
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid --max-frame-bytes: '{raw}'"))?;
            }
            "--max-rooms" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "Missing value for --max-rooms".to_string())?;
                cfg.max_rooms = raw
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid --max-rooms: '{raw}'"))?;
            }
            "--max-clients" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "Missing value for --max-clients".to_string())?;
                cfg.max_clients_per_room = raw
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid --max-clients: '{raw}'"))?;
            }
            "--max-connections" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "Missing value for --max-connections".to_string())?;
                cfg.max_connections = raw
                    .parse::<usize>()
                    .map_err(|_| format!("Invalid --max-connections: '{raw}'"))?;
            }
            "--rate-limit" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "Missing value for --rate-limit".to_string())?;
                cfg.max_messages_per_sec = raw
                    .parse::<u32>()
                    .map_err(|_| format!("Invalid --rate-limit: '{raw}'"))?;
            }
            "--idle-timeout" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "Missing value for --idle-timeout".to_string())?;
                let secs = raw
                    .parse::<u64>()
                    .map_err(|_| format!("Invalid --idle-timeout: '{raw}'"))?;
                cfg.idle_timeout = Duration::from_secs(secs.max(5));
            }
            other => return Err(format!("Unknown argument: '{other}'")),
        }
    }
    Ok(Some(cfg))
}

#[tokio::main]
async fn main() -> ExitCode {
    let config = match parse_args() {
        Ok(Some(cfg)) => cfg,
        Ok(None) => return ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            print_usage();
            return ExitCode::FAILURE;
        }
    };

    let server = match RelayServer::start(config).await {
        Ok(s) => s,
        Err(err) => {
            eprintln!("dc-collab-relay failed to start: {}", err.message);
            return ExitCode::FAILURE;
        }
    };

    println!(
        "dc-collab-relay listening on {} (zero-knowledge E2EE forwarding only)",
        server.ws_url()
    );

    if let Err(err) = tokio::signal::ctrl_c().await {
        eprintln!("Failed to listen for shutdown signal: {err}");
    }
    println!("dc-collab-relay shutting down...");
    server.shutdown();
    ExitCode::SUCCESS
}
