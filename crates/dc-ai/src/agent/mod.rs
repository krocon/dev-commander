//! Autonomous IDE Agent Mode, Multi-File AI Editing, AI Code Review, Doc Gen,
//! Terminal AI Agent, and Codebase Q&A with `.dcaiignore` & secret redaction (`crates/dc-ai`).

mod engine;
mod ignore_redact;
#[cfg(test)]
mod mock_runner;
mod patch;
mod policy;
mod review_docs;
#[cfg(test)]
mod tests;

pub use engine::*;
pub use ignore_redact::*;
pub use patch::*;
pub use policy::*;
pub use review_docs::*;

use crate::agent_session::{AgentBudgetStatus, workspace_storage_hash};
use crate::models::{ContextBundle, ContextItem, redact_secrets_in_text};
use crate::sandbox::{SandboxStatus, detect_sandbox_status};
use dc_core::{
    DcError, DcErrorCode, DcResult, HistoryAction, LocalHistoryStore, atomic_write_bytes,
    atomic_write_json, read_json_optional,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// File name of the workspace AI exclusion file (`.gitignore`-like patterns).
pub const DCAIIGNORE_FILE_NAME: &str = ".dcaiignore";

/// Alternate workspace AI exclusion file supported alongside `.dcaiignore`.
pub const AIIGNORE_FILE_NAME: &str = ".aiignore";

#[cfg(test)]
const MAX_QA_FILES: usize = 500;
#[cfg(test)]
const MAX_QA_FILE_BYTES: usize = 256 * 1024;
#[cfg(test)]
const MAX_QA_CITATIONS: usize = 8;

static ID_SEQUENCE: AtomicU64 = AtomicU64::new(1);

fn next_id(prefix: &str) -> String {
    let seq = ID_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{seq}")
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
