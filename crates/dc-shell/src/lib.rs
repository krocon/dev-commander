//! Cross-platform PTY shell, ANSI/OSC parser, and AI CLI agent engine (`crates/dc-shell`).
//!
//! Tauri-free Rust core usable both inside Dev Commander IDE and standalone shell apps.

pub mod ansi;
pub mod profiles;
pub mod pty;

pub use ansi::{
    AnsiColor, AnsiParser, AnsiSpan, AnsiStyle, DetectedLink, DetectedLinkKind, ParsedAnsiChunk,
    detect_links, parse_ansi, parse_osc7_cwd,
};
pub use profiles::{
    CustomProfileSpec, ShellKind, ShellProfile, command_exists, default_shell_profile,
    detect_profiles, detect_profiles_for_workspace, detect_profiles_with_custom,
    resolve_spawn_command,
};
pub use pty::{PtyManager, ShellOutputChunk, ShellSessionInfo, ShellSignal, SpawnShellRequest};
