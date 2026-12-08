//! Breakpoint manager with Visual Studio-style Breakpoint Groups, Mute All,
//! hit-count evaluation, logpoint message interpolation, and WebStorm-style inline value extraction.

use crate::models::{BreakpointSpec, DebugVariable, ExceptionBreakpointFilter, InlineDebugValue};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const MAX_INLINE_VALUE_CHARS: usize = 80;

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

/// Evaluates standard DAP / Visual Studio hit-count expressions against `hit_count`.
///
/// Supported forms: `"5"`, `"== 5"`, `"!= 5"`, `"> 5"`, `">= 5"`, `"< 5"`, `"<= 5"`, `"% 5"`.
pub fn matches_hit_condition(hit_condition: &str, hit_count: u64) -> bool {
    let trimmed = hit_condition.trim();
    if trimmed.is_empty() {
        return true;
    }

    if let Some(rest) = trimmed.strip_prefix(">=") {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count >= target);
    }
    if let Some(rest) = trimmed.strip_prefix("<=") {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count <= target);
    }
    if let Some(rest) = trimmed.strip_prefix("==") {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count == target);
    }
    if let Some(rest) = trimmed.strip_prefix("!=") {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count != target);
    }
    if let Some(rest) = trimmed.strip_prefix('>') {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count > target);
    }
    if let Some(rest) = trimmed.strip_prefix('<') {
        return rest
            .trim()
            .parse::<u64>()
            .is_ok_and(|target| hit_count < target);
    }
    if let Some(rest) = trimmed.strip_prefix('%') {
        return rest.trim().parse::<u64>().is_ok_and(|modulus| {
            modulus > 0 && hit_count > 0 && hit_count.is_multiple_of(modulus)
        });
    }

    trimmed
        .parse::<u64>()
        .is_ok_and(|target| hit_count == target)
}

/// Interpolates `{expr}` placeholders inside a logpoint template using `vars`.
///
/// Supports direct dotted keys (e.g. `vars["user.name"]`), nested JSON object values
/// (e.g. `vars["user"] = "{\"name\":\"Ada\"}"`), and escaped braces (`{{` -> `{`, `}}` -> `}`).
/// Placeholders not found in `vars` are preserved verbatim as `{expr}`.
pub fn interpolate_logpoint(template: &str, vars: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch == '{' {
            if chars.peek() == Some(&'{') {
                let _ = chars.next();
                out.push('{');
                continue;
            }

            let mut expr = String::new();
            let mut closed = false;
            for inner in chars.by_ref() {
                if inner == '}' {
                    closed = true;
                    break;
                }
                expr.push(inner);
            }

            if !closed {
                out.push('{');
                out.push_str(&expr);
                break;
            }

            let key = expr.trim();
            if let Some(value) = resolve_logpoint_variable(key, vars) {
                out.push_str(&value);
            } else {
                out.push('{');
                out.push_str(&expr);
                out.push('}');
            }
        } else if ch == '}' && chars.peek() == Some(&'}') {
            let _ = chars.next();
            out.push('}');
        } else {
            out.push(ch);
        }
    }

    out
}

fn resolve_logpoint_variable(key: &str, vars: &BTreeMap<String, String>) -> Option<String> {
    if let Some(direct) = vars.get(key) {
        return Some(direct.clone());
    }

    let (root, path) = key.split_once('.')?;
    let root_raw = vars.get(root)?;
    let parsed: Value = serde_json::from_str(root_raw).ok()?;
    let mut cursor = &parsed;
    for segment in path.split('.') {
        if let Ok(index) = segment.parse::<usize>() {
            cursor = cursor.get(index)?;
        } else {
            cursor = cursor.get(segment)?;
        }
    }

    match cursor {
        Value::String(s) => Some(s.clone()),
        Value::Null => Some("null".to_owned()),
        other => Some(other.to_string()),
    }
}

/// Convenience helper that builds a lookup map from [`DebugVariable`]s and calls [`interpolate_logpoint`].
pub fn interpolate_logpoint_from_variables(template: &str, variables: &[DebugVariable]) -> String {
    let mut map = BTreeMap::new();
    for var in variables {
        map.insert(var.name.clone(), var.value.clone());
        if let Some(ref eval_name) = var.evaluate_name {
            map.insert(eval_name.clone(), var.value.clone());
        }
    }
    interpolate_logpoint(template, &map)
}

fn is_ident_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

/// Strips `//` line comments and string literals from a single line of source code
/// Strips single-line comments, multi-line `/* ... */` block comments, and string/template/raw
/// literals across `source_lines` while tracking block-comment state across lines and computing
/// per-line brace scope stacks so inline variable extraction avoids comments, strings, property
/// accesses, and closed inner blocks.
struct CleanedLine {
    code: String,
    scope_id_path: Vec<u32>,
}

fn preprocess_source_for_inline_values(source_lines: &[&str]) -> Vec<CleanedLine> {
    let mut cleaned = Vec::with_capacity(source_lines.len());
    let mut in_block_comment = false;
    let mut in_template_string = false;
    let mut next_scope_id: u32 = 1;
    let mut scope_stack: Vec<u32> = vec![0];

    for line in source_lines {
        let mut out = String::with_capacity(line.len());
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        let mut quote: Option<char> = None;
        let mut escaped = false;
        let line_scope_before = scope_stack.clone();

        while i < chars.len() {
            let ch = chars[i];
            if in_block_comment {
                if ch == '*' && i + 1 < chars.len() && chars[i + 1] == '/' {
                    in_block_comment = false;
                    out.push(' ');
                    out.push(' ');
                    i += 2;
                    continue;
                }
                out.push(' ');
                i += 1;
                continue;
            }

            if in_template_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '`' {
                    in_template_string = false;
                }
                out.push(' ');
                i += 1;
                continue;
            }

            if let Some(active_quote) = quote {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == active_quote {
                    quote = None;
                }
                out.push(' ');
                i += 1;
                continue;
            }

            // Line comment `//`
            if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '/' {
                break;
            }
            // Block comment `/*`
            if ch == '/' && i + 1 < chars.len() && chars[i + 1] == '*' {
                in_block_comment = true;
                out.push(' ');
                out.push(' ');
                i += 2;
                continue;
            }
            // Rust raw string literal `r#"..."#`
            if ch == 'r' && i + 1 < chars.len() && (chars[i + 1] == '#' || chars[i + 1] == '"') {
                let mut hashes = 0usize;
                let mut j = i + 1;
                while j < chars.len() && chars[j] == '#' {
                    hashes += 1;
                    j += 1;
                }
                if j < chars.len() && chars[j] == '"' {
                    let prev_ok = i == 0 || !is_ident_char(chars[i - 1]);
                    if prev_ok {
                        j += 1;
                        while j < chars.len() {
                            if chars[j] == '"' {
                                let mut matched_hashes = 0usize;
                                while matched_hashes < hashes
                                    && j + 1 + matched_hashes < chars.len()
                                    && chars[j + 1 + matched_hashes] == '#'
                                {
                                    matched_hashes += 1;
                                }
                                if matched_hashes == hashes {
                                    j += 1 + hashes;
                                    break;
                                }
                            }
                            j += 1;
                        }
                        for _ in i..j {
                            out.push(' ');
                        }
                        i = j;
                        continue;
                    }
                }
            }

            if ch == '`' {
                in_template_string = true;
                out.push(' ');
                i += 1;
                continue;
            }
            if ch == '"' || ch == '\'' {
                quote = Some(ch);
                out.push(' ');
                i += 1;
                continue;
            }

            if ch == '{' {
                let id = next_scope_id;
                next_scope_id = next_scope_id.saturating_add(1);
                scope_stack.push(id);
            } else if ch == '}' && scope_stack.len() > 1 {
                scope_stack.pop();
            }

            out.push(ch);
            i += 1;
        }

        // Anchor lines with `{` (e.g. `if (x > 0) {`) in their enclosing scope so variables read
        // in the header stay visible outside the block body.
        let scope_id_path = if line_scope_before.len() <= scope_stack.len() {
            line_scope_before
        } else {
            scope_stack.clone()
        };
        cleaned.push(CleanedLine {
            code: out,
            scope_id_path,
        });
    }

    cleaned
}

fn cleaned_line_contains_identifier(cleaned: &str, ident: &str) -> bool {
    if ident.is_empty() {
        return false;
    }
    let mut start = 0;

    while let Some(rel_idx) = cleaned[start..].find(ident) {
        let abs_start = start + rel_idx;
        let abs_end = abs_start + ident.len();

        let prev_char = cleaned[..abs_start].chars().next_back();
        let prev_ok = prev_char.is_none_or(|c| !is_ident_char(c) && c != '.' && c != ':');
        let next_ok = cleaned[abs_end..]
            .chars()
            .next()
            .is_none_or(|c| !is_ident_char(c));

        // Skip object literal keys like `{ total: 10 }` where `:` immediately follows (ignoring whitespace),
        // unless it's a TypeScript type annotation after `const`/`let`/`var`/parameter declaration.
        let trimmed_after = cleaned[abs_end..].trim_start();
        let is_object_key = trimmed_after.starts_with(':')
            && !trimmed_after.starts_with("::")
            && !cleaned[..abs_start].contains("let ")
            && !cleaned[..abs_start].contains("const ")
            && !cleaned[..abs_start].contains("var ")
            && !cleaned[..abs_start].contains("fn ")
            && !cleaned[..abs_start].contains("function ");

        if prev_ok && next_ok && !is_object_key {
            return true;
        }
        start = abs_end;
    }

    false
}

fn is_scope_ancestor(candidate: &[u32], active: &[u32]) -> bool {
    candidate.len() <= active.len() && active.starts_with(candidate)
}

fn truncate_display_value(value: &str, max_chars: usize) -> String {
    let count = value.chars().count();
    if count <= max_chars {
        return value.to_owned();
    }
    let prefix: String = value.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{prefix}...")
}

/// Extracts WebStorm-style inline variable annotations for lines up to `active_line` (1-based).
///
/// Scope- and lexer-aware: ignores single-line and multi-line block comments, string/template/raw
/// literals, property accesses (`obj.x`), and references confined to closed sibling/inner blocks
/// that are not in the active lexical scope chain.
pub fn extract_inline_values(
    file_path: &str,
    source_lines: &[&str],
    active_line: u32,
    variables: &[DebugVariable],
    previous_values: &BTreeMap<String, String>,
) -> Vec<InlineDebugValue> {
    if source_lines.is_empty() || active_line == 0 || variables.is_empty() {
        return Vec::new();
    }

    let max_idx = (active_line as usize).min(source_lines.len());
    let preprocessed = preprocess_source_for_inline_values(&source_lines[..max_idx]);
    let active_scope = preprocessed
        .last()
        .map(|l| l.scope_id_path.as_slice())
        .unwrap_or(&[0]);
    let mut results = Vec::new();

    for var in variables {
        if var.name.trim().is_empty() || !var.name.chars().all(is_ident_char) {
            continue;
        }

        // Prefer the most recent line <= active_line in an active enclosing scope, falling back
        // to any non-comment code line if the adapter reports a hoisted/closure variable.
        let mut matched_line: Option<u32> = None;
        for idx in (0..preprocessed.len()).rev() {
            if is_scope_ancestor(&preprocessed[idx].scope_id_path, active_scope)
                && cleaned_line_contains_identifier(&preprocessed[idx].code, &var.name)
            {
                matched_line = Some((idx + 1) as u32);
                break;
            }
        }

        if let Some(line) = matched_line {
            let changed = var.changed
                || previous_values
                    .get(&var.name)
                    .is_some_and(|prev| prev != &var.value);
            results.push(InlineDebugValue {
                file_path: file_path.to_owned(),
                line,
                name: var.name.clone(),
                value: truncate_display_value(&var.value, MAX_INLINE_VALUE_CHARS),
                var_type: var.var_type.clone(),
                changed,
            });
        }
    }

    results.sort_by(|a, b| a.line.cmp(&b.line).then_with(|| a.name.cmp(&b.name)));
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_updates_and_groups_breakpoints() {
        let mut mgr = BreakpointManager::new();

        let ToggleBreakpointResult::Added { breakpoint: bp1 } = mgr.toggle("/src/app.ts", 10)
        else {
            panic!("expected added breakpoint");
        };
        assert_eq!(bp1.line, 10);
        assert_eq!(mgr.for_file("/src/app.ts").len(), 1);

        mgr.create_group("Auth Flow", Some("Login and JWT checks".to_owned()))
            .expect("create group");
        mgr.assign_to_group(&bp1.id, Some("Auth Flow".to_owned()))
            .expect("assign group");
        mgr.update(
            &bp1.id,
            BreakpointUpdate {
                condition: Some(Some("user.id === 42".to_owned())),
                ..BreakpointUpdate::default()
            },
        )
        .expect("update condition");

        assert_eq!(mgr.active_for_file("/src/app.ts").len(), 1);

        // Disabling the group deactivates all member breakpoints.
        let affected = mgr
            .set_group_enabled("Auth Flow", false)
            .expect("disable group");
        assert_eq!(affected, 1);
        assert!(mgr.active_for_file("/src/app.ts").is_empty());

        let summaries = mgr.list_groups();
        assert_eq!(summaries.len(), 1);
        assert_eq!(summaries[0].total_count, 1);
        assert_eq!(summaries[0].active_count, 0);

        // Re-enable group, then mute all globally.
        mgr.set_group_enabled("Auth Flow", true)
            .expect("enable group");
        assert_eq!(mgr.active_for_file("/src/app.ts").len(), 1);

        assert!(mgr.toggle_muted());
        assert!(mgr.active_for_file("/src/app.ts").is_empty());
        assert!(mgr.enabled_exception_filter_ids().is_empty());

        mgr.set_muted(false);
        assert_eq!(mgr.enabled_exception_filter_ids(), vec!["uncaught"]);

        // Toggling same file + line removes the breakpoint.
        let ToggleBreakpointResult::Removed {
            breakpoint: removed,
        } = mgr.toggle("/src/app.ts", 10)
        else {
            panic!("expected removed breakpoint");
        };
        assert_eq!(removed.id, bp1.id);
        assert!(mgr.for_file("/src/app.ts").is_empty());
    }

    #[test]
    fn evaluates_hit_count_conditions() {
        assert!(matches_hit_condition("3", 3));
        assert!(!matches_hit_condition("3", 2));
        assert!(matches_hit_condition(">= 10", 10));
        assert!(matches_hit_condition(">= 10", 15));
        assert!(!matches_hit_condition(">= 10", 9));
        assert!(matches_hit_condition("% 5", 10));
        assert!(!matches_hit_condition("% 5", 7));
        assert!(!matches_hit_condition("% 5", 0));
        assert!(matches_hit_condition("!= 2", 3));
        assert!(matches_hit_condition("< 4", 3));
        assert!(matches_hit_condition("<= 4", 4));
    }

    #[test]
    fn interpolates_logpoint_messages_with_dotted_paths_json_and_escapes() {
        let vars = BTreeMap::from([
            ("user.name".to_owned(), "Ada".to_owned()),
            ("count".to_owned(), "3".to_owned()),
            (
                "order".to_owned(),
                r#"{"id":99,"items":["book","pen"]}"#.to_owned(),
            ),
        ]);

        assert_eq!(
            interpolate_logpoint("User {user.name} has { count } items", &vars),
            "User Ada has 3 items"
        );
        assert_eq!(
            interpolate_logpoint("Order #{order.id} first={order.items.0}", &vars),
            "Order #99 first=book"
        );
        assert_eq!(
            interpolate_logpoint("Literal {{braces}} and {unknown}", &vars),
            "Literal {braces} and {unknown}"
        );
    }

    #[test]
    fn extracts_inline_values_with_changed_highlighting() {
        let source = [
            "function checkout(items) {",
            "  let subtotal = 0;",
            "  const tax = subtotal * 0.2; // subtotal comment",
            "  const label = \"subtotal\";",
            "  const total = subtotal + tax;",
            "  return total;",
            "}",
        ];
        let vars = vec![
            DebugVariable {
                name: "subtotal".to_owned(),
                value: "42".to_owned(),
                var_type: Some("number".to_owned()),
                variables_reference: 0,
                evaluate_name: Some("subtotal".to_owned()),
                named_variables: None,
                indexed_variables: None,
                changed: false,
                pinned: false,
                memory_reference: None,
            },
            DebugVariable {
                name: "tax".to_owned(),
                value: "8.4".to_owned(),
                var_type: Some("number".to_owned()),
                variables_reference: 0,
                evaluate_name: Some("tax".to_owned()),
                named_variables: None,
                indexed_variables: None,
                changed: false,
                pinned: false,
                memory_reference: None,
            },
            DebugVariable {
                name: "total".to_owned(),
                value: "50.4".to_owned(),
                var_type: Some("number".to_owned()),
                variables_reference: 0,
                evaluate_name: Some("total".to_owned()),
                named_variables: None,
                indexed_variables: None,
                changed: false,
                pinned: false,
                memory_reference: None,
            },
        ];
        let prev = BTreeMap::from([
            ("subtotal".to_owned(), "42".to_owned()),
            ("tax".to_owned(), "0".to_owned()),
        ]);

        let inline = extract_inline_values("/src/checkout.ts", &source, 5, &vars, &prev);
        assert_eq!(inline.len(), 3);
        // All three appear on line 5 (`const total = subtotal + tax;`), ignoring string on line 4!
        assert_eq!(inline[0].name, "subtotal");
        assert_eq!(inline[0].line, 5);
        assert!(!inline[0].changed);

        assert_eq!(inline[1].name, "tax");
        assert_eq!(inline[1].line, 5);
        assert!(inline[1].changed);

        assert_eq!(inline[2].name, "total");
        assert_eq!(inline[2].line, 5);
        assert!(!inline[2].changed);
    }

    #[test]
    fn delete_group_detaches_or_removes_members_and_handles_unicode_truncation() {
        let mut mgr = BreakpointManager::new();
        mgr.create_group("KeepBps", None).expect("group 1");
        mgr.create_group("DropBps", None).expect("group 2");

        let bp1 = mgr.add(BreakpointSpec::new("", "/src/a.ts", 4));
        let bp2 = mgr.add(BreakpointSpec::new("", "/src/a.ts", 8));
        mgr.assign_to_group(&bp1.id, Some("KeepBps".to_owned()))
            .expect("assign 1");
        mgr.assign_to_group(&bp2.id, Some("DropBps".to_owned()))
            .expect("assign 2");

        assert!(mgr.delete_group("KeepBps", false));
        assert_eq!(mgr.get(&bp1.id).and_then(|b| b.group.as_deref()), None);

        assert!(mgr.delete_group("DropBps", true));
        assert!(mgr.get(&bp2.id).is_none());

        // Unclosed brace and empty template in interpolate_logpoint
        let vars = BTreeMap::from([("x".to_owned(), "1".to_owned())]);
        assert_eq!(interpolate_logpoint("", &vars), "");
        assert_eq!(
            interpolate_logpoint("prefix {unclosed", &vars),
            "prefix {unclosed"
        );

        // Multi-byte Unicode truncation > 80 chars does not panic
        let long_unicode = "\u{00e4}".repeat(100);
        let source = ["let msg = \"hi\";"];
        let dbg_vars = vec![DebugVariable {
            name: "msg".to_owned(),
            value: long_unicode,
            var_type: Some("string".to_owned()),
            variables_reference: 0,
            evaluate_name: Some("msg".to_owned()),
            named_variables: None,
            indexed_variables: None,
            changed: false,
            pinned: false,
            memory_reference: None,
        }];
        let inline = extract_inline_values("/src/u.ts", &source, 1, &dbg_vars, &BTreeMap::new());
        assert_eq!(inline.len(), 1);
        assert!(inline[0].value.ends_with("..."));
        assert_eq!(inline[0].value.chars().count(), MAX_INLINE_VALUE_CHARS);
    }

    #[test]
    fn extract_inline_values_ignores_block_comments_raw_strings_and_closed_inner_blocks() {
        let source = [
            "function compute() {",
            "  const total = 10;",
            "  /* multi-line block comment mentioning total",
            "     total = 999;",
            "  */",
            "  if (true) {",
            "    const total = 42; // shadowed in closed inner block",
            "  }",
            "  const label = `total`;",
            "  return total;",
            "}",
        ];
        let vars = vec![DebugVariable {
            name: "total".to_owned(),
            value: "10".to_owned(),
            var_type: Some("number".to_owned()),
            variables_reference: 0,
            evaluate_name: Some("total".to_owned()),
            named_variables: None,
            indexed_variables: None,
            changed: false,
            pinned: false,
            memory_reference: None,
        }];
        // At line 9 (`const label = \`total\`;`), line 7 is in a closed inner block and line 4 is
        // inside a block comment, so `total` must anchor to outer line 2!
        let inline = extract_inline_values("/src/scope.ts", &source, 9, &vars, &BTreeMap::new());
        assert_eq!(inline.len(), 1);
        assert_eq!(inline[0].line, 2);
    }
}
