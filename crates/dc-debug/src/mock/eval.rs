use super::{MockDapServer, MockVarEntry};
use crate::breakpoints::{interpolate_logpoint, matches_hit_condition};
use crate::protocol::DapMessage;
use serde_json::json;
use std::collections::BTreeMap;

impl MockDapServer {
    pub(super) fn run_until_stop(&mut self, start_idx: usize) -> Vec<DapMessage> {
        let mut events = Vec::new();
        let program_path = self.program_path.clone();

        for idx in start_idx..self.steps.len() {
            let line = self.steps[idx].line;
            let flat_vars = self.build_flat_var_map(idx);

            // Inspect matching breakpoints for this file and line.
            let bp_count = self
                .breakpoints
                .get(&program_path)
                .map(Vec::len)
                .unwrap_or(0);

            for bp_idx in 0..bp_count {
                let (bp_line, bp_id, cond, hit_cond, log_msg) = {
                    let Some(list) = self.breakpoints.get(&program_path) else {
                        continue;
                    };
                    let bp = &list[bp_idx];
                    (
                        bp.line,
                        bp.adapter_id,
                        bp.condition.clone(),
                        bp.hit_condition.clone(),
                        bp.log_message.clone(),
                    )
                };

                if bp_line != line {
                    continue;
                }

                // Evaluate conditional expression if configured.
                if let Some(ref expr) = cond
                    && !self.evaluate_condition(expr, idx)
                {
                    continue;
                }

                // Increment hit count and check hitCondition.
                let hit_count = {
                    let Some(list) = self.breakpoints.get_mut(&program_path) else {
                        continue;
                    };
                    list[bp_idx].hit_count += 1;
                    list[bp_idx].hit_count
                };

                if let Some(ref hc) = hit_cond
                    && !matches_hit_condition(hc, hit_count)
                {
                    continue;
                }

                // Logpoint: emit interpolated output event and do NOT stop execution.
                if let Some(ref template) = log_msg {
                    let rendered = interpolate_logpoint(template, &flat_vars);
                    events.push(DapMessage::event(
                        self.next_seq(),
                        "output",
                        Some(json!({
                            "category": "logpoint",
                            "output": rendered,
                            "source": { "path": program_path },
                            "line": line,
                        })),
                    ));
                    continue;
                }

                // Normal / conditional / hit-count breakpoint matched: pause execution here.
                self.current_step = idx;
                events.push(DapMessage::event(
                    self.next_seq(),
                    "stopped",
                    Some(json!({
                        "reason": "breakpoint",
                        "description": format!("Paused on breakpoint at line {line}"),
                        "threadId": 1,
                        "allThreadsStopped": true,
                        "hitBreakpointIds": [bp_id],
                    })),
                ));
                return events;
            }
        }

        events.extend(self.emit_program_exit());
        events
    }

    fn build_flat_var_map(&self, step_idx: usize) -> BTreeMap<String, String> {
        let mut map = BTreeMap::new();
        for v in &self.global_vars {
            map.insert(v.name.clone(), v.value.clone());
        }
        for v in &self.closure_vars {
            map.insert(v.name.clone(), v.value.clone());
        }
        if let Some(step) = self.steps.get(step_idx) {
            for v in &step.locals {
                map.insert(v.name.clone(), v.value.clone());
                if v.variables_reference > 0
                    && let Some(kids) = self.children.get(&v.variables_reference)
                {
                    for kid in kids {
                        map.insert(format!("{}.{}", v.name, kid.name), kid.value.clone());
                        map.insert(kid.evaluate_name.clone(), kid.value.clone());
                    }
                }
            }
        }
        map
    }

    fn lookup_var_entry(&self, expr: &str, step_idx: usize) -> Option<MockVarEntry> {
        let trimmed = expr.trim();
        if let Some(step) = self.steps.get(step_idx) {
            if let Some(found) = step.locals.iter().find(|v| v.name == trimmed) {
                return Some(found.clone());
            }
            if let Some((root, field)) = trimmed.split_once('.')
                && let Some(parent) = step.locals.iter().find(|v| v.name == root)
                && parent.variables_reference > 0
                && let Some(kids) = self.children.get(&parent.variables_reference)
                && let Some(kid) = kids.iter().find(|k| k.name == field)
            {
                return Some(kid.clone());
            }
        }
        if let Some(found) = self.closure_vars.iter().find(|v| v.name == trimmed) {
            return Some(found.clone());
        }
        if let Some(found) = self.global_vars.iter().find(|v| v.name == trimmed) {
            return Some(found.clone());
        }
        None
    }

    fn evaluate_condition(&self, expr: &str, step_idx: usize) -> bool {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return true;
        }
        match self.evaluate_expression(trimmed, step_idx) {
            Some((val, _, _)) => matches!(val.trim().to_ascii_lowercase().as_str(), "true" | "1"),
            None => false,
        }
    }

    pub(super) fn evaluate_expression(
        &self,
        expr: &str,
        step_idx: usize,
    ) -> Option<(String, String, u64)> {
        let trimmed = expr.trim();
        if trimmed.is_empty() {
            return None;
        }

        // 1. Direct variable or dotted property lookup
        if let Some(entry) = self.lookup_var_entry(trimmed, step_idx) {
            return Some((entry.value, entry.var_type, entry.variables_reference));
        }

        // 2. Boolean and numeric/string literals
        if trimmed == "true" || trimmed == "false" {
            return Some((trimmed.to_owned(), "boolean".to_owned(), 0));
        }
        if trimmed.parse::<f64>().is_ok() {
            return Some((trimmed.to_owned(), "number".to_owned(), 0));
        }
        if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
        {
            return Some((
                trimmed[1..trimmed.len() - 1].to_owned(),
                "string".to_owned(),
                0,
            ));
        }

        // 3. Binary comparison operators
        for op in ["===", "!==", ">=", "<=", "==", "!=", ">", "<"] {
            if let Some((lhs, rhs)) = trimmed.split_once(op) {
                let (lval, _, _) = self.evaluate_expression(lhs, step_idx)?;
                let (rval, _, _) = self.evaluate_expression(rhs, step_idx)?;
                let result = compare_values(&lval, &rval, op)?;
                return Some((result.to_string(), "boolean".to_owned(), 0));
            }
        }

        // 4. Simple binary arithmetic operators (+, -, *, /)
        for op in ['+', '-', '*', '/'] {
            if let Some((lhs, rhs)) = trimmed.split_once(op)
                && !lhs.trim().is_empty()
                && !rhs.trim().is_empty()
            {
                let (lval, _, _) = self.evaluate_expression(lhs, step_idx)?;
                let (rval, _, _) = self.evaluate_expression(rhs, step_idx)?;
                let lnum = lval.parse::<f64>().ok()?;
                let rnum = rval.parse::<f64>().ok()?;
                let computed = match op {
                    '+' => lnum + rnum,
                    '-' => lnum - rnum,
                    '*' => lnum * rnum,
                    '/' => {
                        if rnum == 0.0 {
                            return None;
                        }
                        lnum / rnum
                    }
                    _ => return None,
                };
                return Some((format_number(computed), "number".to_owned(), 0));
            }
        }

        None
    }
}

fn compare_values(lhs: &str, rhs: &str, op: &str) -> Option<bool> {
    if let (Ok(l), Ok(r)) = (lhs.parse::<f64>(), rhs.parse::<f64>()) {
        return Some(match op {
            "===" | "==" => (l - r).abs() < f64::EPSILON,
            "!==" | "!=" => (l - r).abs() >= f64::EPSILON,
            ">" => l > r,
            ">=" => l >= r,
            "<" => l < r,
            "<=" => l <= r,
            _ => return None,
        });
    }
    match op {
        "===" | "==" => Some(lhs == rhs),
        "!==" | "!=" => Some(lhs != rhs),
        _ => None,
    }
}

fn format_number(value: f64) -> String {
    if (value.fract()).abs() < 1e-9 {
        format!("{}", value.round() as i64)
    } else {
        let rounded = (value * 1_000_000.0).round() / 1_000_000.0;
        format!("{rounded}")
    }
}
