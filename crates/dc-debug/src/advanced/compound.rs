use crate::models::{DebugAdapterKind, DebugSessionState};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Entry representing one live debug session within a multi-session compound coordinator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompoundSessionEntry {
    pub session_id: String,
    pub name: String,
    pub adapter: DebugAdapterKind,
    pub state: DebugSessionState,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_thread_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compound_name: Option<String>,
    pub stop_all: bool,
}

/// Coordinates parallel debug sessions (e.g. Rust Backend + Angular Frontend) and compound lifecycle.
#[derive(Debug, Clone, Default)]
pub struct CompoundSessionCoordinator {
    sessions: BTreeMap<String, CompoundSessionEntry>,
    active_session_id: Option<String>,
}

impl CompoundSessionCoordinator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a standalone or compound debug session.
    pub fn register_session(&mut self, entry: CompoundSessionEntry) -> DcResult<()> {
        if entry.session_id.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Debug session_id must not be empty",
            ));
        }
        if self.active_session_id.is_none() {
            self.active_session_id = Some(entry.session_id.clone());
        }
        self.sessions.insert(entry.session_id.clone(), entry);
        Ok(())
    }

    /// Registers a bundle of sessions belonging to a named `launch.json` compound configuration.
    pub fn start_compound(
        &mut self,
        compound_name: impl Into<String>,
        entries: Vec<CompoundSessionEntry>,
        stop_all: bool,
    ) -> DcResult<Vec<String>> {
        let compound_name = compound_name.into();
        if compound_name.trim().is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Compound name must not be empty",
            ));
        }
        let mut ids = Vec::with_capacity(entries.len());
        for mut entry in entries {
            entry.compound_name = Some(compound_name.clone());
            entry.stop_all = stop_all;
            let id = entry.session_id.clone();
            self.register_session(entry)?;
            ids.push(id);
        }
        Ok(ids)
    }

    /// Switches the focused session in the Call Stack / Variables UI.
    pub fn set_active_session(&mut self, session_id: &str) -> DcResult<()> {
        if !self.sessions.contains_key(session_id) {
            return Err(DcError::new(
                DcErrorCode::NotFound,
                format!("Debug session not found: {session_id}"),
            ));
        }
        self.active_session_id = Some(session_id.to_string());
        Ok(())
    }

    pub fn active_session(&self) -> Option<&CompoundSessionEntry> {
        self.active_session_id
            .as_deref()
            .and_then(|id| self.sessions.get(id))
    }

    /// Updates a session's state. If `state == Terminated` and `stop_all == true`, cascades
    /// termination to all sibling sessions in the same compound and returns affected sibling IDs.
    pub fn update_session_state(
        &mut self,
        session_id: &str,
        state: DebugSessionState,
    ) -> DcResult<Vec<String>> {
        let (compound_to_stop, should_stop_all) = {
            let entry = self.sessions.get_mut(session_id).ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("Debug session not found: {session_id}"),
                )
            })?;
            entry.state = state;
            (entry.compound_name.clone(), entry.stop_all)
        };

        let mut cascaded = Vec::new();
        if state == DebugSessionState::Terminated
            && should_stop_all
            && let Some(compound) = compound_to_stop
        {
            for (id, sibling) in &mut self.sessions {
                if id != session_id
                    && sibling.compound_name.as_deref() == Some(compound.as_str())
                    && sibling.state != DebugSessionState::Terminated
                {
                    sibling.state = DebugSessionState::Terminated;
                    cascaded.push(id.clone());
                }
            }
        }
        Ok(cascaded)
    }

    /// Stops all sessions belonging to `compound_name` and returns their session IDs.
    pub fn stop_compound(&mut self, compound_name: &str) -> Vec<String> {
        let mut stopped = Vec::new();
        for (id, entry) in &mut self.sessions {
            if entry.compound_name.as_deref() == Some(compound_name)
                && entry.state != DebugSessionState::Terminated
            {
                entry.state = DebugSessionState::Terminated;
                stopped.push(id.clone());
            }
        }
        stopped
    }

    /// Stops every active session across all compounds and standalone sessions.
    pub fn stop_all_sessions(&mut self) -> Vec<String> {
        let mut stopped = Vec::new();
        for (id, entry) in &mut self.sessions {
            if entry.state != DebugSessionState::Terminated {
                entry.state = DebugSessionState::Terminated;
                stopped.push(id.clone());
            }
        }
        stopped
    }

    pub fn remove_session(&mut self, session_id: &str) -> bool {
        let removed = self.sessions.remove(session_id).is_some();
        if removed && self.active_session_id.as_deref() == Some(session_id) {
            self.active_session_id = self.sessions.keys().next().cloned();
        }
        removed
    }

    pub fn sessions(&self) -> Vec<CompoundSessionEntry> {
        self.sessions.values().cloned().collect()
    }
}

/// Target callable returned by DAP `stepInTargets` for a multi-call line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepInTarget {
    pub id: u64,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
}

/// Target execution location returned by DAP `gotoTargets` (`Jump to Cursor / Set Next Statement`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GotoTarget {
    pub id: u64,
    pub label: String,
    pub line: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instruction_pointer_reference: Option<String>,
}

/// Deterministic mock `stepInTargets` entries for a chained function call line.
pub fn mock_step_in_targets() -> Vec<StepInTarget> {
    vec![
        StepInTarget {
            id: 1,
            label: "applyDiscount(subtotal, 0.1)".to_string(),
            line: Some(9),
            column: Some(22),
        },
        StepInTarget {
            id: 2,
            label: "roundCurrency(...)".to_string(),
            line: Some(9),
            column: Some(50),
        },
    ]
}

/// Deterministic mock `gotoTargets` entries for `Jump to Cursor / Set Next Statement`.
pub fn mock_goto_targets() -> Vec<GotoTarget> {
    vec![
        GotoTarget {
            id: 101,
            label: "line 9: const discounted = applyDiscount(...)".to_string(),
            line: 9,
            column: Some(3),
            instruction_pointer_reference: Some("0x0000000100003f44".to_string()),
        },
        GotoTarget {
            id: 102,
            label: "line 12: return total;".to_string(),
            line: 12,
            column: Some(3),
            instruction_pointer_reference: Some("0x0000000100003f4c".to_string()),
        },
    ]
}
