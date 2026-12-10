use crate::error::DcResult;
use crate::fs::{atomic_write_json, read_json_optional};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

pub const KEYMAP_FILE_NAME: &str = "keymap.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "kebab-case")]
pub enum KeymapProfileId {
    WebstormMacos,
    WebstormWinLinux,
    VsCode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyBindingEntry {
    pub action_id: String,
    pub shortcut: String,
    pub when: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ConflictKind {
    ActionCollision,
    SystemShortcut,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct KeymapConflict {
    pub shortcut: String,
    pub kind: ConflictKind,
    pub action_ids: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase", default)]
pub struct KeymapConfig {
    pub active_profile: KeymapProfileId,
    /// Map of `action_id` -> custom chord string (empty string unbinds the action).
    pub overrides: BTreeMap<String, String>,
}

impl KeymapConfig {
    /// Constructs a default-overrides keymap pinned to an explicit profile (platform-independent).
    pub fn with_profile(active_profile: KeymapProfileId) -> Self {
        Self {
            active_profile,
            overrides: BTreeMap::new(),
        }
    }
}

impl Default for KeymapConfig {
    fn default() -> Self {
        #[cfg(target_os = "macos")]
        let active_profile = KeymapProfileId::WebstormMacos;
        #[cfg(not(target_os = "macos"))]
        let active_profile = KeymapProfileId::WebstormWinLinux;

        Self {
            active_profile,
            overrides: BTreeMap::new(),
        }
    }
}

/// Normalizes a shortcut chord (e.g. `"shift + cmd + p"` -> `"Shift+Cmd+P"`).
pub fn normalize_chord(raw: &str) -> String {
    let mut compact = String::with_capacity(raw.len());
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '+' {
            while compact.ends_with(' ') {
                compact.pop();
            }
            compact.push('+');
            i += 1;
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
        } else {
            compact.push(chars[i]);
            i += 1;
        }
    }
    compact
        .split_whitespace()
        .map(normalize_stroke)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn normalize_stroke(stroke: &str) -> String {
    let trimmed = stroke.trim();
    if trimmed.eq_ignore_ascii_case("double-shift") {
        return "Double-Shift".to_string();
    }
    let mut has_ctrl = false;
    let mut has_alt = false;
    let mut has_shift = false;
    let mut has_cmd = false;
    let mut key: Option<String> = None;

    // Preserve literal `+` key chords such as `Cmd++`, `Ctrl++`, or standalone `+`.
    let trailing_plus = trimmed == "+" || trimmed.ends_with("++");
    let parse_target = if trimmed == "+" {
        ""
    } else if let Some(prefix) = trimmed.strip_suffix("++") {
        prefix
    } else {
        trimmed
    };

    for part in parse_target.split('+') {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => has_ctrl = true,
            "alt" | "opt" | "option" => has_alt = true,
            "shift" => has_shift = true,
            "cmd" | "meta" | "super" | "command" => has_cmd = true,
            other => {
                let canonical = if other.len() == 1 {
                    other.to_ascii_uppercase()
                } else {
                    let mut chars = other.chars();
                    match chars.next() {
                        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                        None => String::new(),
                    }
                };
                key = Some(canonical);
            }
        }
    }
    if trailing_plus {
        key = Some("+".to_string());
    }

    let mut parts = Vec::new();
    if has_ctrl {
        parts.push("Ctrl".to_string());
    }
    if has_alt {
        parts.push("Alt".to_string());
    }
    if has_shift {
        parts.push("Shift".to_string());
    }
    if has_cmd {
        parts.push("Cmd".to_string());
    }
    if let Some(k) = key {
        parts.push(k);
    }
    parts.join("+")
}

/// Known macOS system shortcuts that conflict with IDE keybindings.
const MACOS_SYSTEM_SHORTCUTS: &[(&str, &str)] = &[
    ("Cmd+Space", "macOS Spotlight Search"),
    ("Cmd+Tab", "macOS Application Switcher"),
    ("Cmd+Q", "macOS Quit Application"),
    ("Cmd+H", "macOS Hide Window"),
    ("Cmd+M", "macOS Minimize Window"),
    ("Ctrl+Up", "macOS Mission Control"),
    ("Ctrl+Down", "macOS Application Windows"),
    ("Ctrl+Left", "macOS Switch Desktop Left"),
    ("Ctrl+Right", "macOS Switch Desktop Right"),
    ("Shift+Cmd+3", "macOS Screenshot Full Screen"),
    ("Shift+Cmd+4", "macOS Screenshot Selection"),
];

fn contexts_overlap(a: &str, b: &str) -> bool {
    a == b || a == "global" || b == "global"
}

/// Deterministically detects duplicate shortcut bindings and platform-relevant system shortcut conflicts.
pub fn detect_keymap_conflicts(bindings: &[KeyBindingEntry]) -> Vec<KeymapConflict> {
    detect_keymap_conflicts_for_os(bindings, cfg!(target_os = "macos"))
}

/// Platform-parameterized conflict detector (checks macOS system shortcuts only when `is_macos == true`).
pub fn detect_keymap_conflicts_for_os(
    bindings: &[KeyBindingEntry],
    is_macos: bool,
) -> Vec<KeymapConflict> {
    let mut by_chord: BTreeMap<String, Vec<&KeyBindingEntry>> = BTreeMap::new();
    for entry in bindings {
        let normalized = normalize_chord(&entry.shortcut);
        if normalized.is_empty() {
            continue;
        }
        by_chord.entry(normalized).or_default().push(entry);
    }

    let mut conflicts = Vec::new();
    for (chord, entries) in &by_chord {
        // Check macOS system shortcut conflict ONLY on macOS so Windows/Linux users get zero false alarms.
        if is_macos
            && let Some((_, sys_label)) = MACOS_SYSTEM_SHORTCUTS
                .iter()
                .find(|(sys_chord, _)| *sys_chord == chord)
        {
            let action_ids = entries.iter().map(|e| e.action_id.clone()).collect();
            conflicts.push(KeymapConflict {
                shortcut: chord.clone(),
                kind: ConflictKind::SystemShortcut,
                action_ids,
                message: format!("Conflicts with system shortcut: {sys_label}"),
            });
        }

        // Check action-vs-action collision in overlapping contexts
        if entries.len() > 1 {
            let mut colliding: Vec<String> = Vec::new();
            for i in 0..entries.len() {
                for j in (i + 1)..entries.len() {
                    if entries[i].action_id != entries[j].action_id
                        && contexts_overlap(&entries[i].when, &entries[j].when)
                    {
                        if !colliding.contains(&entries[i].action_id) {
                            colliding.push(entries[i].action_id.clone());
                        }
                        if !colliding.contains(&entries[j].action_id) {
                            colliding.push(entries[j].action_id.clone());
                        }
                    }
                }
            }
            if !colliding.is_empty() {
                colliding.sort();
                conflicts.push(KeymapConflict {
                    shortcut: chord.clone(),
                    kind: ConflictKind::ActionCollision,
                    message: format!("Assigned to multiple actions: {}", colliding.join(", ")),
                    action_ids: colliding,
                });
            }
        }
    }

    // Check two-stroke chord prefix collisions (e.g. `Cmd+K` vs `Cmd+K Z` in overlapping contexts)
    for (chord, entries) in &by_chord {
        if let Some((prefix, _)) = chord.split_once(' ')
            && let Some(prefix_entries) = by_chord.get(prefix)
        {
            let mut colliding: Vec<String> = Vec::new();
            for prefix_entry in prefix_entries {
                for chord_entry in entries {
                    if prefix_entry.action_id != chord_entry.action_id
                        && contexts_overlap(&prefix_entry.when, &chord_entry.when)
                    {
                        if !colliding.contains(&prefix_entry.action_id) {
                            colliding.push(prefix_entry.action_id.clone());
                        }
                        if !colliding.contains(&chord_entry.action_id) {
                            colliding.push(chord_entry.action_id.clone());
                        }
                    }
                }
            }
            if !colliding.is_empty() {
                colliding.sort();
                conflicts.push(KeymapConflict {
                    shortcut: prefix.to_string(),
                    kind: ConflictKind::ActionCollision,
                    message: format!(
                        "Chord prefix '{prefix}' shadows single-stroke action: {}",
                        colliding.join(", ")
                    ),
                    action_ids: colliding,
                });
            }
        }
    }

    conflicts
}

pub fn load_keymap_config(config_dir: &Path) -> DcResult<KeymapConfig> {
    let path = config_dir.join(KEYMAP_FILE_NAME);
    match read_json_optional::<KeymapConfig>(&path)? {
        Some(cfg) => Ok(cfg),
        None => Ok(KeymapConfig::default()),
    }
}

pub fn save_keymap_config(config_dir: &Path, mut config: KeymapConfig) -> DcResult<KeymapConfig> {
    let normalized_overrides = config
        .overrides
        .into_iter()
        .map(|(action_id, chord)| (action_id, normalize_chord(&chord)))
        .collect();
    config.overrides = normalized_overrides;
    let path = config_dir.join(KEYMAP_FILE_NAME);
    atomic_write_json(&path, &config)?;
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn normalizes_single_chords_and_double_shift() {
        assert_eq!(normalize_chord("shift + cmd + p"), "Shift+Cmd+P");
        assert_eq!(normalize_chord("cmd+k   cmd+c"), "Cmd+K Cmd+C");
        assert_eq!(normalize_chord("double-shift"), "Double-Shift");
        assert_eq!(normalize_chord("opt+cmd+l"), "Alt+Cmd+L");
    }

    #[test]
    fn detects_action_collisions_and_system_shortcuts() {
        let bindings = vec![
            KeyBindingEntry {
                action_id: "file.saveAll".to_string(),
                shortcut: "cmd+s".to_string(),
                when: "global".to_string(),
            },
            KeyBindingEntry {
                action_id: "custom.other".to_string(),
                shortcut: "Cmd+S".to_string(),
                when: "editor".to_string(),
            },
            KeyBindingEntry {
                action_id: "code.completion".to_string(),
                shortcut: "Cmd+Space".to_string(),
                when: "editor".to_string(),
            },
            KeyBindingEntry {
                action_id: "git.push".to_string(),
                shortcut: "Cmd+P".to_string(),
                when: "git".to_string(),
            },
            KeyBindingEntry {
                action_id: "terminal.clear".to_string(),
                shortcut: "Cmd+P".to_string(),
                when: "terminal".to_string(),
            },
        ];

        // Pin the platform so the macOS system-shortcut check runs on every OS.
        let conflicts = detect_keymap_conflicts_for_os(&bindings, true);
        assert!(conflicts.iter().any(|c| {
            c.kind == ConflictKind::ActionCollision
                && c.shortcut == "Cmd+S"
                && c.action_ids == vec!["custom.other", "file.saveAll"]
        }));
        assert!(conflicts.iter().any(|c| {
            c.kind == ConflictKind::SystemShortcut
                && c.shortcut == "Cmd+Space"
                && c.action_ids == vec!["code.completion"]
        }));
        // Non-overlapping contexts ("git" vs "terminal") must NOT collide
        assert!(!conflicts.iter().any(|c| c.shortcut == "Cmd+P"));

        // Off macOS the system shortcuts are not reported, action collisions still are.
        let other_os = detect_keymap_conflicts_for_os(&bindings, false);
        assert!(
            !other_os
                .iter()
                .any(|c| c.kind == ConflictKind::SystemShortcut)
        );
        assert!(
            other_os
                .iter()
                .any(|c| c.kind == ConflictKind::ActionCollision && c.shortcut == "Cmd+S")
        );
    }

    #[test]
    fn detects_chord_prefix_shadowing_single_stroke() {
        let bindings = vec![
            KeyBindingEntry {
                action_id: "git.commit".to_string(),
                shortcut: "Cmd+K".to_string(),
                when: "global".to_string(),
            },
            KeyBindingEntry {
                action_id: "view.zenMode".to_string(),
                shortcut: "Cmd+K Z".to_string(),
                when: "global".to_string(),
            },
        ];

        let conflicts = detect_keymap_conflicts(&bindings);
        assert!(conflicts.iter().any(|c| {
            c.kind == ConflictKind::ActionCollision
                && c.shortcut == "Cmd+K"
                && c.action_ids == vec!["git.commit", "view.zenMode"]
        }));
    }

    #[test]
    fn persists_and_loads_keymap_overrides_atomically() {
        let dir = TempDir::new().expect("temp dir");
        let mut cfg = KeymapConfig {
            active_profile: KeymapProfileId::VsCode,
            overrides: BTreeMap::new(),
        };
        cfg.overrides.insert(
            "edit.duplicateLine".to_string(),
            "shift+alt+down".to_string(),
        );

        let saved = save_keymap_config(dir.path(), cfg).expect("save keymap");
        assert_eq!(
            saved
                .overrides
                .get("edit.duplicateLine")
                .map(String::as_str),
            Some("Alt+Shift+Down")
        );

        let reloaded = load_keymap_config(dir.path()).expect("load keymap");
        assert_eq!(reloaded, saved);
    }
}
