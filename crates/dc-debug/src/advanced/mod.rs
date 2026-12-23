//! Advanced debugging primitives for Dev Commander (Prompt 040):
//! - Cross-platform OS Process Picker (`#[cfg(unix)]` / `#[cfg(windows)]`) + deterministic mock
//! - Bidirectional Remote & Container Source Path Mapping (`localRoot <-> remoteRoot`)
//! - Function Breakpoints and Data Breakpoints (Watchpoints) registry
//! - Disassembly listing and Hex Memory Inspector with changed-byte diff highlighting
//! - Compound Multi-Session coordinator plus Step-In Targets and Goto Targets

mod compound;
mod memory;
mod path_mapping;
mod process_picker;
#[cfg(test)]
mod tests;
mod watchpoints;

pub use compound::{
    CompoundSessionCoordinator, CompoundSessionEntry, GotoTarget, StepInTarget, mock_goto_targets,
    mock_step_in_targets,
};
pub use memory::{
    DisassemblyInstruction, HexMemorySnapshot, MemoryRow, build_hex_memory_rows,
    mock_disassembly_listing, mock_memory_snapshot,
};
pub use path_mapping::{SourcePathMapping, map_local_to_remote, map_remote_to_local};
#[cfg(test)]
pub use process_picker::mock_attachable_processes;
pub use process_picker::{
    OsProcessInfo, detect_debug_port_and_runtime, filter_attachable_processes,
    list_attachable_processes, parse_unix_ps_output, parse_windows_process_output,
};
pub use watchpoints::{
    DataBreakpoint, DataBreakpointAccess, FunctionBreakpoint, WatchpointRegistry,
};
