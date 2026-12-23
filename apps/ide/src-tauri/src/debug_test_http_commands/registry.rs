use crate::remote_dev_routing::DcShellTerminalRunner;
use dc_debug::DebugSessionManager;
use dc_shell::PtyManager;
use dc_test::{CoverageReport, LiveTestWatcher, TestCaseResult, TestRunSummary};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

pub(super) const MAX_CONSOLE_ENTRIES: usize = 500;
pub(super) const MAX_OUTPUT_LINES: usize = 2_000;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugConsoleEntryDto {
    pub id: String,
    pub timestamp: String,
    pub kind: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

type SessionConsoleBuffer = Arc<Mutex<VecDeque<DebugConsoleEntryDto>>>;
type SessionMemoryCache = Arc<Mutex<HashMap<String, Vec<u8>>>>;

pub struct DebugSessionRegistry {
    pub manager: Arc<DebugSessionManager>,
    pub(super) consoles: Arc<Mutex<HashMap<String, SessionConsoleBuffer>>>,
    pub(super) memory_snapshots: Arc<Mutex<HashMap<String, SessionMemoryCache>>>,
}

impl Default for DebugSessionRegistry {
    fn default() -> Self {
        Self {
            manager: Arc::new(DebugSessionManager::new()),
            consoles: Arc::new(Mutex::new(HashMap::new())),
            memory_snapshots: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

impl DebugSessionRegistry {
    pub fn with_pty(pty: Arc<PtyManager>) -> Self {
        let runner = Arc::new(DcShellTerminalRunner::new(pty));
        Self {
            manager: Arc::new(DebugSessionManager::new().with_terminal_runner(runner)),
            consoles: Arc::new(Mutex::new(HashMap::new())),
            memory_snapshots: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub(super) fn console_for(
        &self,
        session_id: &str,
    ) -> Arc<Mutex<VecDeque<DebugConsoleEntryDto>>> {
        let mut guard = self
            .consoles
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(
            guard
                .entry(session_id.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(VecDeque::new()))),
        )
    }

    pub(super) fn memory_cache_for(
        &self,
        session_id: &str,
    ) -> Arc<Mutex<HashMap<String, Vec<u8>>>> {
        let mut guard = self
            .memory_snapshots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Arc::clone(
            guard
                .entry(session_id.to_owned())
                .or_insert_with(|| Arc::new(Mutex::new(HashMap::new()))),
        )
    }

    pub(super) fn cleanup_session_buffers(&self, session_id: &str) {
        if let Ok(mut guard) = self.consoles.lock() {
            guard.remove(session_id);
        }
        if let Ok(mut guard) = self.memory_snapshots.lock() {
            guard.remove(session_id);
        }
    }
}

#[derive(Default)]
pub struct TestRuntimeRegistry {
    pub(super) active_runs: Mutex<HashMap<String, Arc<AtomicBool>>>,
    pub(super) live_watcher: Mutex<Option<LiveTestWatcher>>,
    pub(super) last_failures: Mutex<Vec<TestCaseResult>>,
}

impl TestRuntimeRegistry {
    pub(crate) fn last_failures_snapshot(&self) -> Vec<TestCaseResult> {
        self.last_failures
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestRunExecutionDto {
    pub summary: TestRunSummary,
    pub results: Vec<TestCaseResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coverage: Option<CoverageReport>,
    pub output_lines: Vec<String>,
}
