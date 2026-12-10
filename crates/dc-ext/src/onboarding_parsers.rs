//! Source-editor configuration parsers for VS Code, Cursor, JetBrains (WebStorm / IntelliJ),
//! and Zed used by the onboarding importer.

use crate::importer::{
    import_vscode_keybindings_json, import_vscode_snippets_json,
    import_webstorm_live_templates_xml, strip_jsonc,
};
use crate::onboarding_importer::{
    OnboardingMappedSettings, OnboardingMcpServerPreview, OnboardingRulePreview,
    OnboardingSkippedItem, OnboardingSourceEditor, map_external_theme_to_dc_theme,
};
use dc_core::{
    SyncSecretStripReport, is_secret_key_name, looks_like_secret_value, normalize_chord,
    strip_secrets_from_json,
};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const MAX_READ_BYTES: u64 = 4 * 1024 * 1024;

pub(crate) struct ParsedEditorBundle {
    pub mapped_settings: OnboardingMappedSettings,
    pub keybindings: BTreeMap<String, String>,
    pub snippets: Vec<Value>,
    pub mcp_servers: Vec<(OnboardingMcpServerPreview, Value)>,
    pub rules: Vec<(OnboardingRulePreview, String)>,
    pub will_not_import: Vec<OnboardingSkippedItem>,
    pub secrets_stripped: usize,
}

fn read_text_bounded(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_READ_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn parse_mcp_servers_from_json(
    raw_json: &str,
    root_key: &str,
    source_prefix: &str,
    out_servers: &mut Vec<(OnboardingMcpServerPreview, Value)>,
    secrets_stripped: &mut usize,
) {
    let cleaned = strip_jsonc(raw_json);
    let Ok(root) = serde_json::from_str::<Value>(&cleaned) else {
        return;
    };
    let Some(servers_obj) = root
        .get(root_key)
        .or_else(|| root.get("mcpServers"))
        .or_else(|| root.get("servers"))
        .and_then(Value::as_object)
    else {
        return;
    };
    for (name, val) in servers_obj {
        let Some(obj) = val.as_object() else {
            continue;
        };
        let command = obj
            .get("command")
            .and_then(|v| {
                v.as_str()
                    .map(ToOwned::to_owned)
                    .or_else(|| v.get("path").and_then(Value::as_str).map(ToOwned::to_owned))
            })
            .unwrap_or_default();
        let args: Vec<String> = obj
            .get("args")
            .or_else(|| obj.get("command").and_then(|c| c.get("args")))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let url = obj
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|u| !u.is_empty() && !u.contains('@'))
            .map(ToOwned::to_owned);
        if command.trim().is_empty() && url.is_none() {
            continue;
        }
        let mut clean_env = Map::new();
        let mut stripped_here = 0usize;
        if let Some(env_obj) = obj
            .get("env")
            .or_else(|| obj.get("command").and_then(|c| c.get("env")))
            .and_then(Value::as_object)
        {
            for (k, v) in env_obj {
                let val_str = v.as_str().unwrap_or("");
                if is_secret_key_name(k) || looks_like_secret_value(val_str) {
                    stripped_here += 1;
                    *secrets_stripped += 1;
                } else if !val_str.is_empty() {
                    clean_env.insert(k.clone(), Value::String(val_str.to_string()));
                }
            }
        }
        if obj.get("headers").is_some() {
            stripped_here += 1;
            *secrets_stripped += 1;
        }
        let id = format!(
            "imported-{source_prefix}-{}",
            name.chars()
                .map(|c| if c.is_ascii_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                })
                .collect::<String>()
        );
        let transport = if url.is_some() {
            "streamableHttp"
        } else {
            "stdio"
        };
        let cfg_val = serde_json::json!({
            "id": id,
            "name": name,
            "command": command,
            "args": args,
            "enabled": true,
            "exposeIdeContextOptIn": false,
            "transport": transport,
            "url": url,
            "env": clean_env
        });
        out_servers.push((
            OnboardingMcpServerPreview {
                id: cfg_val["id"].as_str().unwrap_or("").to_string(),
                name: name.clone(),
                command,
                args,
                url,
                stripped_secret_env_count: stripped_here,
            },
            cfg_val,
        ));
    }
}

fn collect_rules_from_dir(
    search_dirs: &[PathBuf],
    source_prefix: &str,
    out_rules: &mut Vec<(OnboardingRulePreview, String)>,
) {
    let mut seen_paths = BTreeSet::new();
    let named_files = [
        ".cursorrules",
        "AGENTS.md",
        "CLAUDE.md",
        "GEMINI.md",
        ".github/copilot-instructions.md",
    ];
    for dir in search_dirs {
        for rel in named_files {
            let p = dir.join(rel);
            if p.is_file()
                && seen_paths.insert(p.clone())
                && let Some(content) = read_text_bounded(&p)
                && !content.trim().is_empty()
            {
                let slug = rel.replace(['/', '.'], "-").trim_matches('-').to_string();
                out_rules.push((
                    OnboardingRulePreview {
                        id: format!("imported-{source_prefix}-{slug}"),
                        title: format!("{rel} (imported)"),
                        source_file: p.to_string_lossy().into_owned(),
                        globs: Vec::new(),
                        content_chars: content.chars().count(),
                    },
                    content,
                ));
            }
        }
        let cursor_rules_dir = dir.join(".cursor/rules");
        if let Ok(entries) = std::fs::read_dir(&cursor_rules_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file()
                    && seen_paths.insert(p.clone())
                    && let Some(content) = read_text_bounded(&p)
                    && !content.trim().is_empty()
                {
                    let fname = entry.file_name().to_string_lossy().into_owned();
                    let slug = fname.replace('.', "-");
                    out_rules.push((
                        OnboardingRulePreview {
                            id: format!("imported-{source_prefix}-rule-{slug}"),
                            title: format!(".cursor/rules/{fname}"),
                            source_file: p.to_string_lossy().into_owned(),
                            globs: Vec::new(),
                            content_chars: content.chars().count(),
                        },
                        content,
                    ));
                }
            }
        }
    }
}

fn parse_vscode_or_cursor_bundle(
    editor: OnboardingSourceEditor,
    source_dir: &Path,
    workspace_root: Option<&Path>,
) -> ParsedEditorBundle {
    let mut mapped_settings = OnboardingMappedSettings::default();
    let mut keybindings = BTreeMap::new();
    let mut snippets = Vec::new();
    let mut mcp_servers = Vec::new();
    let mut rules = Vec::new();
    let mut will_not_import = Vec::new();
    let mut secrets_stripped = 0usize;

    if let Some(raw_settings) = read_text_bounded(&source_dir.join("settings.json"))
        && let Ok(mut val) = serde_json::from_str::<Value>(&strip_jsonc(&raw_settings))
    {
        let mut audit = SyncSecretStripReport::default();
        strip_secrets_from_json(&mut val, "settings", &mut audit);
        secrets_stripped += audit.stripped_count;
        if let Some(obj) = val.as_object() {
            let mut unmapped_keys = Vec::new();
            for (k, v) in obj {
                match k.as_str() {
                    "workbench.colorTheme" => {
                        if let Some(name) = v.as_str() {
                            mapped_settings.theme_name = Some(name.to_string());
                            mapped_settings.mapped_theme_id =
                                Some(map_external_theme_to_dc_theme(name));
                        }
                    }
                    "editor.fontSize" => {
                        if let Some(n) = v.as_u64() {
                            mapped_settings.font_size = Some(n.clamp(10, 24) as u16);
                        }
                    }
                    "editor.tabSize" => {
                        if let Some(n) = v.as_u64() {
                            mapped_settings.tab_size = Some(n.clamp(1, 16) as u8);
                        }
                    }
                    "editor.insertSpaces" => mapped_settings.insert_spaces = v.as_bool(),
                    "editor.wordWrap" => {
                        if let Some(s) = v.as_str() {
                            mapped_settings.word_wrap = Some(s != "off");
                        }
                    }
                    "vim.enable" => mapped_settings.vim_mode = v.as_bool(),
                    _ => unmapped_keys.push(k.clone()),
                }
            }
            if !unmapped_keys.is_empty() {
                let sample: Vec<String> = unmapped_keys.iter().take(4).cloned().collect();
                will_not_import.push(OnboardingSkippedItem {
                    category: "settings".to_string(),
                    reason_key: "onboarding.skip.unmappedSettings".to_string(),
                    detail: sample.join(", "),
                    item_count: unmapped_keys.len(),
                });
            }
        }
    }

    if let Some(raw_kb) = read_text_bounded(&source_dir.join("keybindings.json"))
        && let Ok(res) = import_vscode_keybindings_json(&raw_kb, &[])
    {
        for kb in res.bindings {
            if !kb.action_id.starts_with("vscode.") {
                keybindings.insert(kb.action_id, kb.shortcut);
            }
        }
    }

    if let Ok(entries) = std::fs::read_dir(source_dir.join("snippets")) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("json")
                && let Some(raw) = read_text_bounded(&p)
                && let Ok(parsed) = import_vscode_snippets_json(&raw, None)
            {
                for sn in parsed {
                    snippets.push(serde_json::json!({
                        "trigger": sn.prefix,
                        "description": sn.description,
                        "languages": [sn.language],
                        "body": sn.body.join("\n"),
                        "source": "imported",
                        "enabled": true
                    }));
                }
            }
        }
    }

    let prefix = if editor == OnboardingSourceEditor::Cursor {
        "cursor"
    } else {
        "vscode"
    };
    let mut mcp_candidates = vec![source_dir.join("mcp.json")];
    if let Some(parent) = source_dir.parent() {
        mcp_candidates.push(parent.join("mcp.json"));
    }
    if let Some(ws) = workspace_root {
        mcp_candidates.push(ws.join(".vscode/mcp.json"));
        mcp_candidates.push(ws.join(".cursor/mcp.json"));
    }
    for mcp_path in mcp_candidates {
        if let Some(raw) = read_text_bounded(&mcp_path) {
            parse_mcp_servers_from_json(
                &raw,
                "mcpServers",
                prefix,
                &mut mcp_servers,
                &mut secrets_stripped,
            );
        }
    }

    let mut rule_dirs = vec![source_dir.to_path_buf()];
    if let Some(ws) = workspace_root {
        rule_dirs.push(ws.to_path_buf());
    }
    collect_rules_from_dir(&rule_dirs, prefix, &mut rules);

    let mut js_ext_count = 0usize;
    if let Ok(entries) = std::fs::read_dir(source_dir.join("extensions")) {
        js_ext_count += entries.flatten().filter(|e| e.path().is_dir()).count();
    }
    if let Some(raw_ext_json) = read_text_bounded(&source_dir.join("extensions.json"))
        && let Ok(Value::Array(arr)) = serde_json::from_str::<Value>(&strip_jsonc(&raw_ext_json))
    {
        js_ext_count = js_ext_count.max(arr.len());
    }
    if let Some(ws) = workspace_root
        && let Some(raw_rec) = read_text_bounded(&ws.join(".vscode/extensions.json"))
        && let Ok(val) = serde_json::from_str::<Value>(&strip_jsonc(&raw_rec))
        && let Some(arr) = val.get("recommendations").and_then(Value::as_array)
    {
        js_ext_count += arr.len();
    }
    if js_ext_count > 0 {
        will_not_import.push(OnboardingSkippedItem {
            category: "extensions".to_string(),
            reason_key: "onboarding.skip.jsExtensions".to_string(),
            detail: format!("{js_ext_count} JS/Node extension(s)"),
            item_count: js_ext_count,
        });
    }
    if secrets_stripped > 0 {
        will_not_import.push(OnboardingSkippedItem {
            category: "secrets".to_string(),
            reason_key: "onboarding.skip.secretsStripped".to_string(),
            detail: format!("{secrets_stripped} API key/token field(s)"),
            item_count: secrets_stripped,
        });
    }

    ParsedEditorBundle {
        mapped_settings,
        keybindings,
        snippets,
        mcp_servers,
        rules,
        will_not_import,
        secrets_stripped,
    }
}

fn parse_jetbrains_bundle(source_dir: &Path, workspace_root: Option<&Path>) -> ParsedEditorBundle {
    let mut mapped_settings = OnboardingMappedSettings::default();
    let mut keybindings = BTreeMap::new();
    let mut snippets = Vec::new();
    let mut mcp_servers = Vec::new();
    let mut rules = Vec::new();
    let mut will_not_import = Vec::new();
    let mut secrets_stripped = 0usize;

    if let Some(laf_xml) = read_text_bounded(&source_dir.join("options/laf.xml"))
        && let Some(name) = extract_xml_attr(&laf_xml, "themeId")
            .or_else(|| extract_xml_attr(&laf_xml, "class-name"))
    {
        mapped_settings.theme_name = Some(name.clone());
        mapped_settings.mapped_theme_id = Some(map_external_theme_to_dc_theme(&name));
    }
    if mapped_settings.theme_name.is_none()
        && let Some(scheme_xml) = read_text_bounded(&source_dir.join("options/colors.scheme.xml"))
        && let Some(name) = extract_xml_attr(&scheme_xml, "name")
    {
        mapped_settings.theme_name = Some(name.clone());
        mapped_settings.mapped_theme_id = Some(map_external_theme_to_dc_theme(&name));
    }

    if let Some(font_xml) = read_text_bounded(&source_dir.join("options/editor-font.xml"))
        && let Some(size_str) = extract_option_value(&font_xml, "FONT_SIZE")
        && let Ok(sz) = size_str.parse::<u16>()
    {
        mapped_settings.font_size = Some(sz.clamp(10, 24));
    }
    if let Some(editor_xml) = read_text_bounded(&source_dir.join("options/editor.xml")) {
        if let Some(wrap) = extract_option_value(&editor_xml, "USE_SOFT_WRAPS") {
            mapped_settings.word_wrap = Some(!wrap.is_empty() && wrap != "false");
        }
        if let Some(tab) = extract_option_value(&editor_xml, "TAB_SIZE")
            && let Ok(n) = tab.parse::<u8>()
        {
            mapped_settings.tab_size = Some(n.clamp(1, 16));
        }
    }

    if let Ok(entries) = std::fs::read_dir(source_dir.join("keymaps")) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("xml")
                && let Some(xml) = read_text_bounded(&p)
            {
                parse_jetbrains_keymap_xml(&xml, &mut keybindings);
            }
        }
    }

    if let Ok(entries) = std::fs::read_dir(source_dir.join("templates")) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("xml")
                && let Some(xml) = read_text_bounded(&p)
                && let Ok(parsed) = import_webstorm_live_templates_xml(&xml, None)
            {
                for sn in parsed {
                    snippets.push(serde_json::json!({
                        "trigger": sn.prefix,
                        "description": sn.description,
                        "languages": [sn.language],
                        "body": sn.body.join("\n"),
                        "source": "imported",
                        "enabled": true
                    }));
                }
            }
        }
    }

    if let Some(raw_mcp) = read_text_bounded(&source_dir.join("options/mcp.json")) {
        parse_mcp_servers_from_json(
            &raw_mcp,
            "mcpServers",
            "jetbrains",
            &mut mcp_servers,
            &mut secrets_stripped,
        );
    }
    let mut rule_dirs = vec![source_dir.to_path_buf()];
    if let Some(ws) = workspace_root {
        rule_dirs.push(ws.to_path_buf());
    }
    collect_rules_from_dir(&rule_dirs, "jetbrains", &mut rules);

    if let Ok(entries) = std::fs::read_dir(source_dir.join("plugins")) {
        let count = entries.flatten().count();
        if count > 0 {
            will_not_import.push(OnboardingSkippedItem {
                category: "plugins".to_string(),
                reason_key: "onboarding.skip.jetbrainsPlugins".to_string(),
                detail: format!("{count} JetBrains JVM plugin(s)"),
                item_count: count,
            });
        }
    }
    if secrets_stripped > 0 {
        will_not_import.push(OnboardingSkippedItem {
            category: "secrets".to_string(),
            reason_key: "onboarding.skip.secretsStripped".to_string(),
            detail: format!("{secrets_stripped} API key/token field(s)"),
            item_count: secrets_stripped,
        });
    }

    ParsedEditorBundle {
        mapped_settings,
        keybindings,
        snippets,
        mcp_servers,
        rules,
        will_not_import,
        secrets_stripped,
    }
}

fn parse_zed_bundle(source_dir: &Path, workspace_root: Option<&Path>) -> ParsedEditorBundle {
    let mut mapped_settings = OnboardingMappedSettings::default();
    let mut keybindings = BTreeMap::new();
    let mut snippets = Vec::new();
    let mut mcp_servers = Vec::new();
    let mut rules = Vec::new();
    let mut will_not_import = Vec::new();
    let mut secrets_stripped = 0usize;

    if let Some(raw) = read_text_bounded(&source_dir.join("settings.json")) {
        parse_mcp_servers_from_json(
            &raw,
            "context_servers",
            "zed",
            &mut mcp_servers,
            &mut secrets_stripped,
        );
        if let Ok(mut val) = serde_json::from_str::<Value>(&strip_jsonc(&raw)) {
            let mut audit = SyncSecretStripReport::default();
            strip_secrets_from_json(&mut val, "zedSettings", &mut audit);
            secrets_stripped += audit.stripped_count;
            if let Some(obj) = val.as_object() {
                let mut unmapped = Vec::new();
                for (k, v) in obj {
                    match k.as_str() {
                        "theme" => {
                            let theme_str = v.as_str().or_else(|| {
                                v.get("dark")
                                    .or_else(|| v.get("light"))
                                    .and_then(Value::as_str)
                            });
                            if let Some(name) = theme_str {
                                mapped_settings.theme_name = Some(name.to_string());
                                mapped_settings.mapped_theme_id =
                                    Some(map_external_theme_to_dc_theme(name));
                            }
                        }
                        "buffer_font_size" | "ui_font_size" => {
                            if let Some(n) = v.as_u64() {
                                mapped_settings.font_size = Some(n.clamp(10, 24) as u16);
                            }
                        }
                        "tab_size" => {
                            if let Some(n) = v.as_u64() {
                                mapped_settings.tab_size = Some(n.clamp(1, 16) as u8);
                            }
                        }
                        "hard_tabs" => {
                            if let Some(hard) = v.as_bool() {
                                mapped_settings.insert_spaces = Some(!hard);
                            }
                        }
                        "soft_wrap" => {
                            if let Some(s) = v.as_str() {
                                mapped_settings.word_wrap = Some(s != "none");
                            }
                        }
                        "vim_mode" => mapped_settings.vim_mode = v.as_bool(),
                        "context_servers" => {}
                        _ => unmapped.push(k.clone()),
                    }
                }
                if !unmapped.is_empty() {
                    let sample: Vec<String> = unmapped.iter().take(4).cloned().collect();
                    will_not_import.push(OnboardingSkippedItem {
                        category: "settings".to_string(),
                        reason_key: "onboarding.skip.unmappedSettings".to_string(),
                        detail: sample.join(", "),
                        item_count: unmapped.len(),
                    });
                }
            }
        }
    }

    if let Some(raw_km) = read_text_bounded(&source_dir.join("keymap.json"))
        && let Ok(Value::Array(blocks)) = serde_json::from_str::<Value>(&strip_jsonc(&raw_km))
    {
        for block in blocks {
            if let Some(bindings) = block.get("bindings").and_then(Value::as_object) {
                for (raw_chord, action_val) in bindings {
                    if let Some(zed_action) = action_val.as_str()
                        && let Some(dc_action) = map_zed_action_to_dc(zed_action)
                    {
                        let normalized = normalize_chord(&raw_chord.replace('-', "+"));
                        if !normalized.is_empty() {
                            keybindings.insert(dc_action.to_string(), normalized);
                        }
                    }
                }
            }
        }
    }

    if let Ok(entries) = std::fs::read_dir(source_dir.join("snippets")) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) == Some("json")
                && let Some(raw) = read_text_bounded(&p)
                && let Ok(parsed) = import_vscode_snippets_json(&raw, None)
            {
                for sn in parsed {
                    snippets.push(serde_json::json!({
                        "trigger": sn.prefix,
                        "description": sn.description,
                        "languages": [sn.language],
                        "body": sn.body.join("\n"),
                        "source": "imported",
                        "enabled": true
                    }));
                }
            }
        }
    }

    let mut rule_dirs = vec![source_dir.to_path_buf()];
    if let Some(ws) = workspace_root {
        rule_dirs.push(ws.to_path_buf());
    }
    collect_rules_from_dir(&rule_dirs, "zed", &mut rules);

    if secrets_stripped > 0 {
        will_not_import.push(OnboardingSkippedItem {
            category: "secrets".to_string(),
            reason_key: "onboarding.skip.secretsStripped".to_string(),
            detail: format!("{secrets_stripped} API key/token field(s)"),
            item_count: secrets_stripped,
        });
    }

    ParsedEditorBundle {
        mapped_settings,
        keybindings,
        snippets,
        mcp_servers,
        rules,
        will_not_import,
        secrets_stripped,
    }
}

fn map_zed_action_to_dc(zed_action: &str) -> Option<&'static str> {
    match zed_action.trim() {
        "workspace::Save" => Some("file.saveAll"),
        "file_finder::Toggle" => Some("navigate.goToFile"),
        "command_palette::Toggle" => Some("view.commandPalette"),
        "project_panel::ToggleFocus" => Some("view.toggleProject"),
        "terminal_panel::ToggleFocus" => Some("view.toggleTerminal"),
        "editor::ToggleComments" => Some("code.lineComment"),
        "editor::Format" => Some("code.reformat"),
        "buffer_search::Deploy" => Some("edit.find"),
        "project_search::ToggleFocus" => Some("edit.findInFiles"),
        _ => None,
    }
}

fn extract_xml_attr(xml: &str, attr_name: &str) -> Option<String> {
    let needle = format!("{attr_name}=\"");
    let start = xml.find(&needle)? + needle.len();
    let end = xml[start..].find('"')? + start;
    Some(xml[start..end].to_string())
}

fn extract_option_value(xml: &str, option_name: &str) -> Option<String> {
    let needle = format!("name=\"{option_name}\"");
    let pos = xml.find(&needle)?;
    let tail = &xml[pos..xml.len().min(pos + 240)];
    extract_xml_attr(tail, "value")
}

fn parse_jetbrains_keymap_xml(xml: &str, out: &mut BTreeMap<String, String>) {
    let mut cursor = 0usize;
    while let Some(rel) = xml[cursor..].find("<action ") {
        let start = cursor + rel;
        let end = xml[start..]
            .find("</action>")
            .map(|e| start + e)
            .unwrap_or(xml.len());
        let block = &xml[start..end];
        if let Some(jb_id) = extract_xml_attr(block, "id")
            && let Some(raw_stroke) = extract_xml_attr(block, "first-keystroke")
            && let Some(dc_id) = map_jetbrains_action_to_dc(&jb_id)
        {
            let converted = raw_stroke
                .replace("meta ", "Cmd+")
                .replace("control ", "Ctrl+")
                .replace("shift ", "Shift+")
                .replace("alt ", "Alt+")
                .replace(' ', "+");
            let norm = normalize_chord(&converted);
            if !norm.is_empty() {
                out.insert(dc_id.to_string(), norm);
            }
        }
        cursor = end.saturating_add(1).min(xml.len());
    }
}

fn map_jetbrains_action_to_dc(jb_id: &str) -> Option<&'static str> {
    match jb_id.trim() {
        "SaveAll" => Some("file.saveAll"),
        "Find" => Some("edit.find"),
        "FindInPath" => Some("edit.findInFiles"),
        "Replace" => Some("edit.replace"),
        "GotoFile" => Some("navigate.goToFile"),
        "GotoSymbol" => Some("navigate.goToSymbol"),
        "ReformatCode" => Some("code.reformat"),
        "CommentByLineComment" => Some("code.lineComment"),
        "RenameElement" => Some("refactor.rename"),
        _ => None,
    }
}

pub(crate) fn parse_editor_bundle(
    editor: OnboardingSourceEditor,
    source_dir: &Path,
    workspace_root: Option<&Path>,
) -> ParsedEditorBundle {
    match editor {
        OnboardingSourceEditor::VsCode | OnboardingSourceEditor::Cursor => {
            parse_vscode_or_cursor_bundle(editor, source_dir, workspace_root)
        }
        OnboardingSourceEditor::JetBrains => parse_jetbrains_bundle(source_dir, workspace_root),
        OnboardingSourceEditor::Zed => parse_zed_bundle(source_dir, workspace_root),
    }
}
