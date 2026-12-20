use super::strip_jsonc;
use crate::models::{
    ImportedKeybinding, ImportedLaunchConfig, ImportedTaskConfig, KeybindingImportResult,
};
use dc_core::{
    DcError, DcErrorCode, DcResult, KeyBindingEntry, detect_keymap_conflicts, normalize_chord,
};
use serde_json::Value;
use std::collections::BTreeMap;

/// Imports a VS Code `keybindings.json` (JSONC) array, normalizes shortcuts, translates common
/// VS Code commands to Dev Commander action IDs, and reports conflicts against `existing_bindings`.
pub fn import_vscode_keybindings_json(
    raw_jsonc: &str,
    existing_bindings: &[KeyBindingEntry],
) -> DcResult<KeybindingImportResult> {
    let cleaned = strip_jsonc(raw_jsonc);
    let root: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VS Code keybindings JSON: {err}"),
        )
    })?;

    let Some(items) = root.as_array() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VS Code keybindings.json must be a JSON array",
        ));
    };

    let mut bindings = Vec::new();
    let mut warnings = Vec::new();
    let mut all_entries_for_conflict_check: Vec<KeyBindingEntry> = existing_bindings.to_vec();

    for (idx, item) in items.iter().enumerate() {
        let Some(obj) = item.as_object() else {
            warnings.push(format!(
                "Skipped keybinding entry #{}: expected JSON object",
                idx + 1
            ));
            continue;
        };

        let raw_key = obj
            .get("key")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let raw_command = obj
            .get("command")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        if raw_key.is_empty() || raw_command.is_empty() {
            warnings.push(format!(
                "Skipped keybinding entry #{}: missing 'key' or 'command'",
                idx + 1
            ));
            continue;
        }

        let (is_removal, clean_command) = match raw_command.strip_prefix('-') {
            Some(stripped) => (true, stripped.trim()),
            None => (false, raw_command),
        };

        let (action_id, mapped) = map_vscode_command_to_action(clean_command);
        if !mapped {
            warnings.push(format!(
                "Unmapped VS Code command '{clean_command}' preserved as '{action_id}'"
            ));
        }

        let shortcut = normalize_vscode_chord(raw_key);
        let when = translate_vscode_when(obj.get("when").and_then(Value::as_str));

        if !is_removal && !shortcut.is_empty() {
            all_entries_for_conflict_check.push(KeyBindingEntry {
                action_id: action_id.clone(),
                shortcut: shortcut.clone(),
                when: when.clone(),
            });
        }

        bindings.push(ImportedKeybinding {
            source_command: clean_command.to_string(),
            action_id,
            raw_key: raw_key.to_string(),
            shortcut,
            when,
            is_removal,
            mapped,
        });
    }

    let conflicts = detect_keymap_conflicts(&all_entries_for_conflict_check);

    Ok(KeybindingImportResult {
        bindings,
        conflicts,
        warnings,
    })
}

fn normalize_vscode_chord(raw: &str) -> String {
    let rewritten = raw
        .replace("win+", "cmd+")
        .replace("Win+", "Cmd+")
        .replace("WIN+", "Cmd+")
        .replace("oem_plus", "Plus")
        .replace("oem_minus", "Minus");
    normalize_chord(&rewritten)
}

fn translate_vscode_when(raw_when: Option<&str>) -> String {
    let Some(expr) = raw_when.map(str::trim).filter(|s| !s.is_empty()) else {
        return "global".to_string();
    };
    let lower = expr.to_ascii_lowercase();
    if lower.contains("terminalfocus") || lower.contains("terminal") {
        "terminal".to_string()
    } else if lower.contains("editortextfocus") || lower.contains("editorfocus") {
        "editor".to_string()
    } else if lower.contains("explorer") || lower.contains("filesexplorerfocus") {
        "explorer".to_string()
    } else if lower.contains("scm") || lower.contains("git") {
        "git".to_string()
    } else {
        "global".to_string()
    }
}

fn map_vscode_command_to_action(command: &str) -> (String, bool) {
    let mapped = match command {
        "workbench.action.showCommands" => Some("navigation.commandPalette"),
        "workbench.action.quickOpen" => Some("navigation.goToFile"),
        "workbench.action.gotoSymbol" => Some("navigation.goToSymbol"),
        "workbench.action.files.save" => Some("file.save"),
        "workbench.action.files.saveAll" => Some("file.saveAll"),
        "workbench.action.closeActiveEditor" => Some("file.closeTab"),
        "workbench.action.findInFiles" => Some("search.findInFiles"),
        "workbench.action.replaceInFiles" => Some("search.replaceInFiles"),
        "workbench.action.terminal.toggleTerminal" => Some("view.toggleTerminal"),
        "workbench.action.toggleSidebarVisibility" => Some("view.toggleProjectExplorer"),
        "workbench.action.openSettings" => Some("settings.open"),
        "editor.action.formatDocument" => Some("code.reformat"),
        "editor.action.commentLine" => Some("code.commentLine"),
        "editor.action.copyLinesDownAction" => Some("edit.duplicateLine"),
        "editor.action.deleteLines" => Some("edit.deleteLine"),
        "editor.action.triggerSuggest" => Some("code.completion"),
        "editor.action.quickFix" => Some("code.quickFix"),
        "editor.action.rename" => Some("refactor.rename"),
        "editor.action.revealDefinition" => Some("navigation.goToDefinition"),
        "editor.action.referenceSearch.trigger" => Some("navigation.findUsages"),
        "actions.find" => Some("search.findInFile"),
        "editor.action.startFindReplaceAction" => Some("search.replaceInFile"),
        _ => None,
    };

    match mapped {
        Some(action_id) => (action_id.to_string(), true),
        None => (format!("vscode.{command}"), false),
    }
}

/// Imports debug/run configurations from a VS Code `.vscode/launch.json` (JSONC) document.
pub fn import_vscode_launch_json(raw_jsonc: &str) -> DcResult<Vec<ImportedLaunchConfig>> {
    let cleaned = strip_jsonc(raw_jsonc);
    let root: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VS Code launch.json: {err}"),
        )
    })?;

    let Some(configs) = root.get("configurations").and_then(Value::as_array) else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VS Code launch.json must contain a 'configurations' array",
        ));
    };

    let mut out = Vec::new();
    for item in configs {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let request = obj
            .get("request")
            .and_then(Value::as_str)
            .unwrap_or("launch")
            .to_string();
        let adapter_type = obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("node")
            .to_string();
        let program = obj
            .get("program")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let args = obj
            .get("args")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let cwd = obj
            .get("cwd")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);
        let mut env = BTreeMap::new();
        if let Some(env_obj) = obj.get("env").and_then(Value::as_object) {
            for (k, v) in env_obj {
                if let Some(s) = v.as_str() {
                    env.insert(k.clone(), s.to_string());
                }
            }
        }
        let pre_launch_task = obj
            .get("preLaunchTask")
            .and_then(Value::as_str)
            .map(ToOwned::to_owned);

        out.push(ImportedLaunchConfig {
            name: name.to_string(),
            request,
            adapter_type,
            program,
            args,
            cwd,
            env,
            pre_launch_task,
        });
    }

    Ok(out)
}

/// Imports workspace tasks from a VS Code `.vscode/tasks.json` (JSONC) document.
pub fn import_vscode_tasks_json(raw_jsonc: &str) -> DcResult<Vec<ImportedTaskConfig>> {
    let cleaned = strip_jsonc(raw_jsonc);
    let root: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VS Code tasks.json: {err}"),
        )
    })?;

    let Some(tasks) = root.get("tasks").and_then(Value::as_array) else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VS Code tasks.json must contain a 'tasks' array",
        ));
    };

    let mut out = Vec::new();
    for item in tasks {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(label) = obj
            .get("label")
            .or_else(|| obj.get("script"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let task_type = obj
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("shell")
            .to_string();
        let command = obj
            .get("command")
            .or_else(|| obj.get("script"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let args = obj
            .get("args")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let group = match obj.get("group") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Object(g)) => g.get("kind").and_then(Value::as_str).map(ToOwned::to_owned),
            _ => None,
        };
        let is_background = obj
            .get("isBackground")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let depends_on = match obj.get("dependsOn") {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect(),
            _ => Vec::new(),
        };
        let problem_matcher = match obj.get("problemMatcher") {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(ToOwned::to_owned)
                .collect(),
            _ => Vec::new(),
        };

        out.push(ImportedTaskConfig {
            label: label.to_string(),
            task_type,
            command,
            args,
            group,
            is_background,
            depends_on,
            problem_matcher,
        });
    }

    Ok(out)
}
