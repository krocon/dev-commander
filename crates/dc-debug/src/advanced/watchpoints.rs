use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Function breakpoint triggered whenever execution enters `name`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FunctionBreakpoint {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    pub enabled: bool,
    pub verified: bool,
}

/// Memory access kind that triggers a DAP data breakpoint (watchpoint).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DataBreakpointAccess {
    Read,
    Write,
    ReadWrite,
}

impl DataBreakpointAccess {
    /// Canonical DAP wire value for `DataBreakpoint.accessType`.
    pub fn dap_wire_value(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
            Self::ReadWrite => "readWrite",
        }
    }
}

/// Data breakpoint (watchpoint) triggered when a variable or memory address is read/written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataBreakpoint {
    pub id: String,
    pub data_id: String,
    pub label: String,
    pub access_type: DataBreakpointAccess,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    pub enabled: bool,
    pub verified: bool,
}

/// Registry managing DAP function breakpoints and data breakpoints (watchpoints).
#[derive(Debug, Clone, Default)]
pub struct WatchpointRegistry {
    function_breakpoints: BTreeMap<String, FunctionBreakpoint>,
    data_breakpoints: BTreeMap<String, DataBreakpoint>,
    next_id: u64,
}

impl WatchpointRegistry {
    pub fn new() -> Self {
        Self {
            function_breakpoints: BTreeMap::new(),
            data_breakpoints: BTreeMap::new(),
            next_id: 1,
        }
    }

    fn alloc_id(&mut self, prefix: &str) -> String {
        let id = format!("{prefix}-{}", self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Registers a new function breakpoint by function/symbol name.
    pub fn add_function_breakpoint(
        &mut self,
        name: impl Into<String>,
        condition: Option<String>,
        hit_condition: Option<String>,
    ) -> DcResult<FunctionBreakpoint> {
        let name = name.into().trim().to_string();
        if name.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Function breakpoint name must not be empty",
            ));
        }
        let bp = FunctionBreakpoint {
            id: self.alloc_id("fbp"),
            name,
            condition: clean_opt(condition),
            hit_condition: clean_opt(hit_condition),
            enabled: true,
            verified: false,
        };
        self.function_breakpoints.insert(bp.id.clone(), bp.clone());
        Ok(bp)
    }

    pub fn remove_function_breakpoint(&mut self, id: &str) -> bool {
        self.function_breakpoints.remove(id).is_some()
    }

    pub fn set_function_breakpoint_enabled(&mut self, id: &str, enabled: bool) -> bool {
        let Some(bp) = self.function_breakpoints.get_mut(id) else {
            return false;
        };
        bp.enabled = enabled;
        true
    }

    pub fn mark_function_verified(&mut self, id: &str, verified: bool) -> bool {
        let Some(bp) = self.function_breakpoints.get_mut(id) else {
            return false;
        };
        bp.verified = verified;
        true
    }

    pub fn list_function_breakpoints(&self) -> Vec<FunctionBreakpoint> {
        self.function_breakpoints.values().cloned().collect()
    }

    /// Registers a new data breakpoint (watchpoint) for `data_id`.
    pub fn add_data_breakpoint(
        &mut self,
        data_id: impl Into<String>,
        label: impl Into<String>,
        access_type: DataBreakpointAccess,
        condition: Option<String>,
        hit_condition: Option<String>,
    ) -> DcResult<DataBreakpoint> {
        let data_id = data_id.into().trim().to_string();
        if data_id.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Data breakpoint dataId must not be empty",
            ));
        }
        let label_raw = label.into();
        let label = if label_raw.trim().is_empty() {
            data_id.clone()
        } else {
            label_raw.trim().to_string()
        };
        let bp = DataBreakpoint {
            id: self.alloc_id("dbp"),
            data_id,
            label,
            access_type,
            condition: clean_opt(condition),
            hit_condition: clean_opt(hit_condition),
            enabled: true,
            verified: false,
        };
        self.data_breakpoints.insert(bp.id.clone(), bp.clone());
        Ok(bp)
    }

    pub fn remove_data_breakpoint(&mut self, id: &str) -> bool {
        self.data_breakpoints.remove(id).is_some()
    }

    pub fn set_data_breakpoint_enabled(&mut self, id: &str, enabled: bool) -> bool {
        let Some(bp) = self.data_breakpoints.get_mut(id) else {
            return false;
        };
        bp.enabled = enabled;
        true
    }

    pub fn mark_data_verified(&mut self, id: &str, verified: bool) -> bool {
        let Some(bp) = self.data_breakpoints.get_mut(id) else {
            return false;
        };
        bp.verified = verified;
        true
    }

    pub fn list_data_breakpoints(&self) -> Vec<DataBreakpoint> {
        self.data_breakpoints.values().cloned().collect()
    }

    /// Builds DAP `setFunctionBreakpoints` request arguments containing only enabled entries.
    pub fn to_dap_function_breakpoints_args(&self) -> Value {
        let bps: Vec<Value> = self
            .function_breakpoints
            .values()
            .filter(|bp| bp.enabled)
            .map(|bp| {
                let mut obj = serde_json::Map::new();
                obj.insert("name".to_string(), Value::String(bp.name.clone()));
                if let Some(cond) = &bp.condition {
                    obj.insert("condition".to_string(), Value::String(cond.clone()));
                }
                if let Some(hit) = &bp.hit_condition {
                    obj.insert("hitCondition".to_string(), Value::String(hit.clone()));
                }
                Value::Object(obj)
            })
            .collect();
        json!({ "breakpoints": bps })
    }

    /// Builds DAP `setDataBreakpoints` request arguments containing only enabled entries.
    pub fn to_dap_data_breakpoints_args(&self) -> Value {
        let bps: Vec<Value> = self
            .data_breakpoints
            .values()
            .filter(|bp| bp.enabled)
            .map(|bp| {
                let mut obj = serde_json::Map::new();
                obj.insert("dataId".to_string(), Value::String(bp.data_id.clone()));
                obj.insert(
                    "accessType".to_string(),
                    Value::String(bp.access_type.dap_wire_value().to_string()),
                );
                if let Some(cond) = &bp.condition {
                    obj.insert("condition".to_string(), Value::String(cond.clone()));
                }
                if let Some(hit) = &bp.hit_condition {
                    obj.insert("hitCondition".to_string(), Value::String(hit.clone()));
                }
                Value::Object(obj)
            })
            .collect();
        json!({ "breakpoints": bps })
    }
}

fn clean_opt(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
