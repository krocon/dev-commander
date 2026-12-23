use crate::models::{BreakpointSpec, ExceptionBreakpointFilter};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Metadata for a named breakpoint group (Visual Studio Breakpoint Groups feature).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakpointGroup {
    pub name: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Summary view of a breakpoint group with active and total breakpoint counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakpointGroupSummary {
    pub name: String,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub total_count: usize,
    pub active_count: usize,
}

/// Result of toggling a gutter breakpoint at `(file_path, line)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ToggleBreakpointResult {
    Added { breakpoint: BreakpointSpec },
    Removed { breakpoint: BreakpointSpec },
}

/// Partial update payload for editing an existing breakpoint (condition, hit count, logpoint, group).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BreakpointUpdate {
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub column: Option<Option<u32>>,
    #[serde(default)]
    pub condition: Option<Option<String>>,
    #[serde(default)]
    pub hit_condition: Option<Option<String>>,
    #[serde(default)]
    pub log_message: Option<Option<String>>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub group: Option<Option<String>>,
}

/// In-memory manager for source breakpoints, breakpoint groups, mute-all state, and exception filters.
#[derive(Debug, Clone)]
pub struct BreakpointManager {
    breakpoints: BTreeMap<String, BreakpointSpec>,
    groups: BTreeMap<String, BreakpointGroup>,
    muted: bool,
    exception_filters: Vec<ExceptionBreakpointFilter>,
    next_id: u64,
}

impl Default for BreakpointManager {
    fn default() -> Self {
        Self::new()
    }
}

impl BreakpointManager {
    /// Creates an empty [`BreakpointManager`] with standard default exception filters.
    pub fn new() -> Self {
        Self {
            breakpoints: BTreeMap::new(),
            groups: BTreeMap::new(),
            muted: false,
            exception_filters: vec![
                ExceptionBreakpointFilter {
                    filter: "uncaught".to_owned(),
                    label: "Uncaught Exceptions".to_owned(),
                    description: Some("Break when an unhandled exception is thrown".to_owned()),
                    default_enabled: true,
                    enabled: true,
                    supports_condition: false,
                    condition: None,
                },
                ExceptionBreakpointFilter {
                    filter: "all".to_owned(),
                    label: "All Exceptions".to_owned(),
                    description: Some(
                        "Break on all thrown exceptions, including caught ones".to_owned(),
                    ),
                    default_enabled: false,
                    enabled: false,
                    supports_condition: false,
                    condition: None,
                },
            ],
            next_id: 1,
        }
    }

    fn allocate_id(&mut self) -> String {
        let id = format!("bp-{}", self.next_id);
        self.next_id += 1;
        id
    }

    fn ensure_group_exists(&mut self, group_name: &str) {
        if !group_name.trim().is_empty() && !self.groups.contains_key(group_name) {
            self.groups.insert(
                group_name.to_owned(),
                BreakpointGroup {
                    name: group_name.to_owned(),
                    enabled: true,
                    description: None,
                },
            );
        }
    }

    /// Adds or replaces a breakpoint specification. If `spec.id` is empty, generates a unique ID.
    pub fn add(&mut self, mut spec: BreakpointSpec) -> BreakpointSpec {
        if spec.id.trim().is_empty() {
            spec.id = self.allocate_id();
        }
        if let Some(group_name) = spec.group.clone() {
            self.ensure_group_exists(&group_name);
        }
        self.breakpoints.insert(spec.id.clone(), spec.clone());
        spec
    }

    /// Toggles a line breakpoint at `(file_path, line)`.
    ///
    /// If one already exists at that file and line, removes and returns `Removed`;
    /// otherwise adds a new enabled line breakpoint and returns `Added`.
    pub fn toggle(&mut self, file_path: &str, line: u32) -> ToggleBreakpointResult {
        let existing_id = self
            .breakpoints
            .values()
            .find(|bp| bp.file_path == file_path && bp.line == line)
            .map(|bp| bp.id.clone());

        if let Some(id) = existing_id
            && let Some(removed) = self.breakpoints.remove(&id)
        {
            return ToggleBreakpointResult::Removed {
                breakpoint: removed,
            };
        }

        let id = self.allocate_id();
        let bp = BreakpointSpec::new(id, file_path, line);
        self.breakpoints.insert(bp.id.clone(), bp.clone());
        ToggleBreakpointResult::Added { breakpoint: bp }
    }

    /// Removes a breakpoint by ID, returning the removed entry if found.
    pub fn remove(&mut self, id: &str) -> Option<BreakpointSpec> {
        self.breakpoints.remove(id)
    }

    /// Looks up a breakpoint by ID.
    pub fn get(&self, id: &str) -> Option<&BreakpointSpec> {
        self.breakpoints.get(id)
    }

    /// Applies a partial [`BreakpointUpdate`] to an existing breakpoint.
    pub fn update(&mut self, id: &str, update: BreakpointUpdate) -> DcResult<BreakpointSpec> {
        if let Some(Some(ref group_name)) = update.group {
            self.ensure_group_exists(group_name);
        }

        let bp = self.breakpoints.get_mut(id).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("breakpoint '{id}' not found"),
            )
        })?;

        if let Some(line) = update.line {
            bp.line = line;
            bp.verified = false;
        }
        if let Some(column) = update.column {
            bp.column = column;
        }
        if let Some(condition) = update.condition {
            bp.condition = condition.filter(|s| !s.trim().is_empty());
        }
        if let Some(hit_condition) = update.hit_condition {
            bp.hit_condition = hit_condition.filter(|s| !s.trim().is_empty());
        }
        if let Some(log_message) = update.log_message {
            bp.log_message = log_message.filter(|s| !s.trim().is_empty());
        }
        if let Some(enabled) = update.enabled {
            bp.enabled = enabled;
        }
        if let Some(group) = update.group {
            bp.group = group.filter(|s| !s.trim().is_empty());
        }

        Ok(bp.clone())
    }

    /// Enables or disables a single breakpoint by ID.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> DcResult<BreakpointSpec> {
        self.update(
            id,
            BreakpointUpdate {
                enabled: Some(enabled),
                ..BreakpointUpdate::default()
            },
        )
    }

    /// Updates adapter verification status (`verified`, adjusted `line`, `adapter_id`, `message`).
    pub fn mark_verified(
        &mut self,
        id: &str,
        verified: bool,
        actual_line: Option<u32>,
        adapter_id: Option<u64>,
        message: Option<String>,
    ) -> Option<BreakpointSpec> {
        let bp = self.breakpoints.get_mut(id)?;
        bp.verified = verified;
        if let Some(line) = actual_line {
            bp.line = line;
        }
        if let Some(aid) = adapter_id {
            bp.adapter_id = Some(aid);
        }
        bp.message = message;
        Some(bp.clone())
    }

    /// Removes all breakpoints associated with `file_path`, returning the number removed.
    pub fn clear_file(&mut self, file_path: &str) -> usize {
        let before = self.breakpoints.len();
        self.breakpoints.retain(|_, bp| bp.file_path != file_path);
        before - self.breakpoints.len()
    }

    /// Removes all breakpoints while preserving group definitions.
    pub fn clear_all(&mut self) {
        self.breakpoints.clear();
    }

    /// Returns all breakpoints sorted deterministically by `(file_path, line, id)`.
    pub fn list(&self) -> Vec<BreakpointSpec> {
        let mut items: Vec<BreakpointSpec> = self.breakpoints.values().cloned().collect();
        items.sort_by(|a, b| {
            a.file_path
                .cmp(&b.file_path)
                .then_with(|| a.line.cmp(&b.line))
                .then_with(|| a.id.cmp(&b.id))
        });
        items
    }

    /// Returns all breakpoints registered for `file_path`, sorted by line number.
    pub fn for_file(&self, file_path: &str) -> Vec<BreakpointSpec> {
        let mut items: Vec<BreakpointSpec> = self
            .breakpoints
            .values()
            .filter(|bp| bp.file_path == file_path)
            .cloned()
            .collect();
        items.sort_by(|a, b| a.line.cmp(&b.line).then_with(|| a.id.cmp(&b.id)));
        items
    }

    /// Returns only the currently effective breakpoints for `file_path` to sync with DAP `setBreakpoints`.
    ///
    /// Returns an empty vector when breakpoints are globally muted; otherwise excludes
    /// individually disabled breakpoints and breakpoints belonging to a disabled group.
    pub fn active_for_file(&self, file_path: &str) -> Vec<BreakpointSpec> {
        if self.muted {
            return Vec::new();
        }
        self.for_file(file_path)
            .into_iter()
            .filter(|bp| self.is_breakpoint_effectively_enabled(bp))
            .collect()
    }

    /// Returns the sorted set of distinct file paths that currently have breakpoints.
    pub fn files_with_breakpoints(&self) -> Vec<String> {
        let files: BTreeSet<&str> = self
            .breakpoints
            .values()
            .map(|bp| bp.file_path.as_str())
            .collect();
        files.into_iter().map(str::to_owned).collect()
    }

    fn is_breakpoint_effectively_enabled(&self, bp: &BreakpointSpec) -> bool {
        if self.muted || !bp.enabled {
            return false;
        }
        if let Some(ref group_name) = bp.group {
            return self.is_group_enabled(group_name);
        }
        true
    }

    // -----------------------------------------------------------------------
    // Visual Studio-style Breakpoint Groups
    // -----------------------------------------------------------------------

    /// Creates a named breakpoint group. Returns an error if the name is empty.
    pub fn create_group(
        &mut self,
        name: impl Into<String>,
        description: Option<String>,
    ) -> DcResult<BreakpointGroup> {
        let name = name.into().trim().to_owned();
        if name.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "breakpoint group name cannot be empty",
            ));
        }
        let group = BreakpointGroup {
            name: name.clone(),
            enabled: true,
            description,
        };
        self.groups.insert(name, group.clone());
        Ok(group)
    }

    /// Deletes a breakpoint group. When `remove_breakpoints` is `true`, also removes all
    /// breakpoints belonging to that group; otherwise detaches them to ungrouped state.
    pub fn delete_group(&mut self, name: &str, remove_breakpoints: bool) -> bool {
        let existed = self.groups.remove(name).is_some();
        if remove_breakpoints {
            self.breakpoints
                .retain(|_, bp| bp.group.as_deref() != Some(name));
        } else {
            for bp in self.breakpoints.values_mut() {
                if bp.group.as_deref() == Some(name) {
                    bp.group = None;
                }
            }
        }
        existed
    }

    /// Assigns (or unassigns when `None`) a breakpoint to a named group.
    pub fn assign_to_group(
        &mut self,
        bp_id: &str,
        group: Option<String>,
    ) -> DcResult<BreakpointSpec> {
        self.update(
            bp_id,
            BreakpointUpdate {
                group: Some(group),
                ..BreakpointUpdate::default()
            },
        )
    }

    /// Enables or disables an entire breakpoint group, returning the number of member breakpoints.
    pub fn set_group_enabled(&mut self, group_name: &str, enabled: bool) -> DcResult<usize> {
        let group = self.groups.get_mut(group_name).ok_or_else(|| {
            DcError::new(
                DcErrorCode::NotFound,
                format!("breakpoint group '{group_name}' not found"),
            )
        })?;
        group.enabled = enabled;
        let count = self
            .breakpoints
            .values()
            .filter(|bp| bp.group.as_deref() == Some(group_name))
            .count();
        Ok(count)
    }

    /// Returns `true` if the named group is enabled (or not explicitly disabled).
    pub fn is_group_enabled(&self, group_name: &str) -> bool {
        self.groups
            .get(group_name)
            .map(|g| g.enabled)
            .unwrap_or(true)
    }

    /// Lists all breakpoint groups with total and currently active member counts.
    pub fn list_groups(&self) -> Vec<BreakpointGroupSummary> {
        self.groups
            .values()
            .map(|group| {
                let mut total_count = 0;
                let mut active_count = 0;
                for bp in self.breakpoints.values() {
                    if bp.group.as_deref() == Some(group.name.as_str()) {
                        total_count += 1;
                        if self.is_breakpoint_effectively_enabled(bp) {
                            active_count += 1;
                        }
                    }
                }
                BreakpointGroupSummary {
                    name: group.name.clone(),
                    enabled: group.enabled,
                    description: group.description.clone(),
                    total_count,
                    active_count,
                }
            })
            .collect()
    }

    /// Returns all breakpoints belonging to `group_name`.
    pub fn breakpoints_in_group(&self, group_name: &str) -> Vec<BreakpointSpec> {
        let mut items: Vec<BreakpointSpec> = self
            .breakpoints
            .values()
            .filter(|bp| bp.group.as_deref() == Some(group_name))
            .cloned()
            .collect();
        items.sort_by(|a, b| {
            a.file_path
                .cmp(&b.file_path)
                .then_with(|| a.line.cmp(&b.line))
                .then_with(|| a.id.cmp(&b.id))
        });
        items
    }

    // -----------------------------------------------------------------------
    // Global Mute All
    // -----------------------------------------------------------------------

    /// Sets global "Mute All Breakpoints" state.
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    /// Returns whether all breakpoints are currently muted.
    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// Flips the mute-all state and returns the new value.
    pub fn toggle_muted(&mut self) -> bool {
        self.muted = !self.muted;
        self.muted
    }

    // -----------------------------------------------------------------------
    // Exception Breakpoint Filters
    // -----------------------------------------------------------------------

    /// Replaces available exception breakpoint filters (e.g. from DAP `initialize` capabilities).
    pub fn set_exception_filters(&mut self, filters: Vec<ExceptionBreakpointFilter>) {
        self.exception_filters = filters;
    }

    /// Enables or disables a specific exception breakpoint filter by ID.
    pub fn set_exception_filter_enabled(&mut self, filter_id: &str, enabled: bool) -> DcResult<()> {
        let filter = self
            .exception_filters
            .iter_mut()
            .find(|f| f.filter == filter_id)
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("exception filter '{filter_id}' not found"),
                )
            })?;
        filter.enabled = enabled;
        Ok(())
    }

    /// Returns the IDs of all enabled exception breakpoint filters for `setExceptionBreakpoints`.
    pub fn enabled_exception_filter_ids(&self) -> Vec<String> {
        if self.muted {
            return Vec::new();
        }
        self.exception_filters
            .iter()
            .filter(|f| f.enabled)
            .map(|f| f.filter.clone())
            .collect()
    }

    /// Returns all configured exception breakpoint filters.
    pub fn exception_filters(&self) -> &[ExceptionBreakpointFilter] {
        &self.exception_filters
    }
}
