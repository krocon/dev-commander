//! Multi-format AI rule engine: root & nested `AGENTS.md`/`CLAUDE.md`/`GEMINI.md`,
//! `.cursorrules`, `.cursor/rules/*` (YAML frontmatter `globs`/`alwaysApply`),
//! `.github/copilot-instructions.md`, `.github/instructions/*` (YAML frontmatter `applyTo`),
//! and user-wide global rules persisted under `app_config_dir()` (`crates/dc-ai`).

use crate::agent::{glob_match, redact_agent_secrets};
use crate::models::{ContextBundle, ContextItem, ContextItemKind, estimate_context_tokens};
use crate::providers::PROJECT_RULE_FILES;
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_json, read_json_optional, read_text_preview,
    resolve_confined_relative_path,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Persistent user-wide AI rules filename inside Dev Commander config dir.
pub const USER_RULES_FILE_NAME: &str = "user_rules.json";

const MAX_RULE_FILE_BYTES: usize = 64 * 1024;
const MAX_CURSOR_RULE_FILES: usize = 100;
const MAX_GITHUB_INSTRUCTION_FILES: usize = 100;

/// Origin category of a resolved rule entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum RuleSourceKind {
    UserGlobal,
    AgentsMd,
    ClaudeMd,
    GeminiMd,
    CursorRules,
    CursorRuleFile,
    CopilotInstructions,
    GitHubInstructions,
}

impl RuleSourceKind {
    pub const fn badge(self) -> &'static str {
        match self {
            Self::UserGlobal => "User Settings",
            Self::AgentsMd => "AGENTS.md",
            Self::ClaudeMd => "CLAUDE.md",
            Self::GeminiMd => "GEMINI.md",
            Self::CursorRules => ".cursorrules",
            Self::CursorRuleFile => ".cursor/rules",
            Self::CopilotInstructions => "copilot-instructions",
            Self::GitHubInstructions => ".github/instructions",
        }
    }
}

/// User-wide global rule editable in Settings and persisted under `app_config_dir()`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct UserRuleEntry {
    pub id: String,
    pub title: String,
    pub content: String,
    #[serde(default)]
    pub globs: Vec<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

const fn default_true() -> bool {
    true
}

/// Single active rule flowing into the current AI prompt with provenance, match reason, and token share.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ActiveRuleEntry {
    pub id: String,
    pub source_kind: RuleSourceKind,
    pub title: String,
    pub path: String,
    pub scope: String,
    pub match_reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub matched_glob: Option<String>,
    pub precedence: u32,
    pub byte_len: usize,
    pub token_estimate: usize,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub truncation_notice: Option<String>,
    pub content: String,
}

/// Complete transparent report of all rules active for a workspace and set of active/referenced paths.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedRulesReport {
    pub rules: Vec<ActiveRuleEntry>,
    pub total_bytes: usize,
    pub total_tokens: usize,
}

impl ResolvedRulesReport {
    /// Converts all active rules into transparent [`ContextItem`] entries for prompt injection.
    pub fn to_context_items(&self) -> Vec<ContextItem> {
        self.rules
            .iter()
            .map(|r| {
                let mut item = ContextItem::new(
                    r.id.clone(),
                    ContextItemKind::ProjectRules,
                    format!("@rule:{}", r.title),
                    Some(r.path.clone()),
                    r.content.clone(),
                    true,
                );
                item.truncated = r.truncated;
                item.truncation_notice = r.truncation_notice.clone();
                item
            })
            .collect()
    }

    /// Converts all active rules into a [`ContextBundle`].
    pub fn to_context_bundle(&self) -> ContextBundle {
        ContextBundle::new(self.to_context_items())
    }
}

/// Loads user-wide global rules from `config_dir/user_rules.json`.
pub fn load_user_rules(config_dir: &Path) -> DcResult<Vec<UserRuleEntry>> {
    let path = config_dir.join(USER_RULES_FILE_NAME);
    Ok(read_json_optional::<Vec<UserRuleEntry>>(&path)?.unwrap_or_default())
}

/// Saves user-wide global rules atomically to `config_dir/user_rules.json`.
pub fn save_user_rules(config_dir: &Path, rules: &[UserRuleEntry]) -> DcResult<Vec<UserRuleEntry>> {
    let mut normalized = Vec::with_capacity(rules.len());
    for (idx, rule) in rules.iter().enumerate() {
        let title = rule.title.trim();
        let content = rule.content.trim();
        if title.is_empty() && content.is_empty() {
            continue;
        }
        let id = if rule.id.trim().is_empty() {
            format!("user-rule-{}", idx + 1)
        } else {
            rule.id.trim().to_string()
        };
        let globs: Vec<String> = rule
            .globs
            .iter()
            .map(|g| g.trim().to_string())
            .filter(|g| !g.is_empty())
            .collect();
        normalized.push(UserRuleEntry {
            id,
            title: if title.is_empty() {
                format!("User Rule {}", idx + 1)
            } else {
                title.to_string()
            },
            content: content.to_string(),
            globs,
            enabled: rule.enabled,
        });
    }
    let path = config_dir.join(USER_RULES_FILE_NAME);
    atomic_write_json(&path, &normalized)?;
    Ok(normalized)
}

/// Resolves every applicable rule for `workspace_root` (optional) and `referenced_paths`
/// (workspace-relative or absolute paths inside `workspace_root`), combined with `user_rules`.
///
/// Ordering guarantees deterministic prompt caching AND clear precedence:
/// 1. User-wide global rules (precedence 0)
/// 2. Workspace root rules (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`, `.cursorrules`, `.github/copilot-instructions.md`) (precedence 10)
/// 3. Glob-scoped rules (`.cursor/rules/*`, `.github/instructions/*`) (precedence 20)
/// 4. Nested directory rules (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`) sorted shallow -> deepest so the closest directory appends/overrides root rules (precedence 30 + depth)
pub fn resolve_effective_rules(
    workspace_root: Option<&Path>,
    referenced_paths: &[String],
    user_rules: &[UserRuleEntry],
) -> DcResult<ResolvedRulesReport> {
    let norm_paths = normalize_referenced_paths(workspace_root, referenced_paths);
    let mut rules: Vec<ActiveRuleEntry> = Vec::new();
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();

    // 1. User-wide global rules
    for u in user_rules {
        if !u.enabled || u.content.trim().is_empty() {
            continue;
        }
        let (matched, reason, matched_glob) = if u.globs.is_empty() {
            (true, "User global rule (always active)".to_string(), None)
        } else if let Some((glob, target)) = first_glob_match(&u.globs, &norm_paths) {
            (
                true,
                format!("User rule matched glob '{glob}' on '{target}'"),
                Some(glob),
            )
        } else {
            (false, String::new(), None)
        };
        if !matched {
            continue;
        }
        let (clean_content, _) = redact_agent_secrets(&u.content);
        let (final_content, truncated, notice) = bound_rule_text(&clean_content);
        let byte_len = final_content.len();
        let token_estimate = estimate_context_tokens(&final_content);
        let id = format!("user-rule:{}", u.id);
        if seen_ids.insert(id.clone()) {
            rules.push(ActiveRuleEntry {
                id,
                source_kind: RuleSourceKind::UserGlobal,
                title: u.title.clone(),
                path: "User Settings".to_string(),
                scope: "global".to_string(),
                match_reason: reason,
                matched_glob,
                precedence: 0,
                byte_len,
                token_estimate,
                truncated,
                truncation_notice: notice,
                content: final_content,
            });
        }
    }

    let Some(ws) = workspace_root else {
        return Ok(finalize_report(rules));
    };
    if !ws.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            ws,
        ));
    }

    // 2. Workspace root AGENTS.md / CLAUDE.md / GEMINI.md
    for file_name in PROJECT_RULE_FILES {
        if let Some(entry) = load_confined_markdown_rule(
            ws,
            Path::new(file_name),
            rule_kind_for_markdown_name(file_name),
            "root",
            "Workspace root rule",
            None,
            10,
        ) && seen_ids.insert(entry.id.clone())
        {
            rules.push(entry);
        }
    }

    // 3. `.cursorrules` at workspace root
    if let Some(entry) = load_confined_markdown_rule(
        ws,
        Path::new(".cursorrules"),
        RuleSourceKind::CursorRules,
        "root",
        "Workspace root .cursorrules",
        None,
        12,
    ) && seen_ids.insert(entry.id.clone())
    {
        rules.push(entry);
    }

    // 4. `.github/copilot-instructions.md` at workspace root
    if let Some(entry) = load_confined_markdown_rule(
        ws,
        Path::new(".github/copilot-instructions.md"),
        RuleSourceKind::CopilotInstructions,
        "root",
        "Workspace root .github/copilot-instructions.md",
        None,
        14,
    ) && seen_ids.insert(entry.id.clone())
    {
        rules.push(entry);
    }

    // 5. `.cursor/rules/*` with YAML frontmatter (`globs`, `alwaysApply`, `description`)
    collect_cursor_rules_dir(ws, &norm_paths, &mut seen_ids, &mut rules);

    // 6. `.github/instructions/*` with YAML frontmatter (`applyTo`, `description`)
    collect_github_instructions_dir(ws, &norm_paths, &mut seen_ids, &mut rules);

    // 7. Nested `AGENTS.md` / `CLAUDE.md` / `GEMINI.md` in parent directories of referenced paths
    let mut parent_dirs: BTreeSet<(usize, PathBuf, String)> = BTreeSet::new();
    for rel in &norm_paths {
        let mut cursor = PathBuf::from(rel);
        while let Some(parent) = cursor.parent() {
            if parent.as_os_str().is_empty() {
                break;
            }
            let depth = parent.components().count();
            parent_dirs.insert((depth, parent.to_path_buf(), rel.clone()));
            cursor = parent.to_path_buf();
        }
    }
    let mut visited_nested_dirs: BTreeSet<PathBuf> = BTreeSet::new();
    for (depth, rel_dir, trigger_path) in parent_dirs {
        if !visited_nested_dirs.insert(rel_dir.clone()) {
            continue;
        }
        let scope = rel_dir.to_string_lossy().replace('\\', "/");
        for file_name in PROJECT_RULE_FILES {
            let rel_file = rel_dir.join(file_name);
            let reason = format!("Nested rule for parent of '{trigger_path}' (depth {depth})");
            if let Some(entry) = load_confined_markdown_rule(
                ws,
                &rel_file,
                rule_kind_for_markdown_name(file_name),
                &scope,
                &reason,
                None,
                30 + u32::try_from(depth).unwrap_or(10),
            ) && seen_ids.insert(entry.id.clone())
            {
                rules.push(entry);
            }
        }
    }

    rules.sort_by(|a, b| {
        a.precedence
            .cmp(&b.precedence)
            .then_with(|| a.path.cmp(&b.path))
    });

    Ok(finalize_report(rules))
}

fn finalize_report(rules: Vec<ActiveRuleEntry>) -> ResolvedRulesReport {
    let total_bytes = rules
        .iter()
        .map(|r| r.byte_len)
        .fold(0usize, usize::saturating_add);
    let total_tokens = rules
        .iter()
        .map(|r| r.token_estimate)
        .fold(0usize, usize::saturating_add);
    ResolvedRulesReport {
        rules,
        total_bytes,
        total_tokens,
    }
}

fn rule_kind_for_markdown_name(file_name: &str) -> RuleSourceKind {
    match file_name {
        "CLAUDE.md" => RuleSourceKind::ClaudeMd,
        "GEMINI.md" => RuleSourceKind::GeminiMd,
        _ => RuleSourceKind::AgentsMd,
    }
}

fn load_confined_markdown_rule(
    workspace_root: &Path,
    rel_file: &Path,
    source_kind: RuleSourceKind,
    scope: &str,
    match_reason: &str,
    matched_glob: Option<String>,
    precedence: u32,
) -> Option<ActiveRuleEntry> {
    let abs = resolve_confined_relative_path(workspace_root, rel_file).ok()?;
    if !abs.is_file() {
        return None;
    }
    let preview = read_text_preview(&abs, Some(MAX_RULE_FILE_BYTES)).ok()?;
    if preview.is_binary || preview.content.trim().is_empty() {
        return None;
    }
    let (clean, _) = redact_agent_secrets(&preview.content);
    let (content, extra_trunc, extra_notice) = bound_rule_text(&clean);
    let truncated = preview.truncated || extra_trunc;
    let truncation_notice = if truncated {
        extra_notice.or_else(|| {
            Some(format!(
                "Truncated rule file at {} KiB cap",
                MAX_RULE_FILE_BYTES / 1024
            ))
        })
    } else {
        None
    };

    let rel_str = rel_file.to_string_lossy().replace('\\', "/");
    let byte_len = content.len();
    let token_estimate = estimate_context_tokens(&content);

    Some(ActiveRuleEntry {
        id: format!("rule:{rel_str}"),
        source_kind,
        title: rel_str.clone(),
        path: rel_str,
        scope: scope.to_string(),
        match_reason: match_reason.to_string(),
        matched_glob,
        precedence,
        byte_len,
        token_estimate,
        truncated,
        truncation_notice,
        content,
    })
}

#[derive(Debug, Default)]
struct RuleFrontmatter {
    description: Option<String>,
    globs: Vec<String>,
    apply_to: Vec<String>,
    always_apply: Option<bool>,
}

/// Parses optional leading YAML frontmatter (`---\n...\n---`) without external dependencies
/// and returns `(frontmatter, body)`.
fn parse_frontmatter(raw: &str) -> (RuleFrontmatter, &str) {
    let trimmed = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let Some(rest) = trimmed
        .strip_prefix("---\n")
        .or_else(|| trimmed.strip_prefix("---\r\n"))
    else {
        return (RuleFrontmatter::default(), trimmed);
    };

    let mut end_offset: Option<(usize, usize)> = None;
    let mut cursor = 0usize;
    for line in rest.split_inclusive('\n') {
        let stripped = line.trim();
        if stripped == "---" {
            end_offset = Some((cursor, cursor + line.len()));
            break;
        }
        cursor += line.len();
    }
    let Some((fm_end, body_start)) = end_offset else {
        return (RuleFrontmatter::default(), trimmed);
    };

    let fm_text = &rest[..fm_end];
    let body = rest[body_start..].trim_start_matches(['\r', '\n']);

    let mut fm = RuleFrontmatter::default();
    let mut current_list_key: Option<&str> = None;

    for raw_line in fm_text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(item) = line.strip_prefix("- ") {
            let val = unquote_yaml(item);
            if !val.is_empty() {
                match current_list_key {
                    Some("globs") => fm.globs.push(val),
                    Some("applyTo") => fm.apply_to.push(val),
                    _ => {}
                }
            }
            continue;
        }
        current_list_key = None;
        let Some((key_raw, val_raw)) = line.split_once(':') else {
            continue;
        };
        let key = key_raw.trim();
        let val = val_raw.trim();
        match key {
            "description" => {
                let clean = unquote_yaml(val);
                if !clean.is_empty() {
                    fm.description = Some(clean);
                }
            }
            "alwaysApply" | "always_apply" => {
                if val.eq_ignore_ascii_case("true") {
                    fm.always_apply = Some(true);
                } else if val.eq_ignore_ascii_case("false") {
                    fm.always_apply = Some(false);
                }
            }
            "globs" => {
                if val.is_empty() {
                    current_list_key = Some("globs");
                } else {
                    fm.globs.extend(parse_glob_list_value(val));
                }
            }
            "applyTo" | "apply_to" => {
                if val.is_empty() {
                    current_list_key = Some("applyTo");
                } else {
                    fm.apply_to.extend(parse_glob_list_value(val));
                }
            }
            _ => {}
        }
    }

    (fm, body)
}

fn unquote_yaml(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].trim().to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_glob_list_value(val: &str) -> Vec<String> {
    let trimmed = val.trim();
    let inner = if trimmed.starts_with('[') && trimmed.ends_with(']') {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let unquoted = unquote_yaml(inner);
    unquoted
        .split(',')
        .map(unquote_yaml)
        .filter(|s| !s.is_empty())
        .collect()
}

fn collect_cursor_rules_dir(
    workspace_root: &Path,
    referenced_paths: &[String],
    seen_ids: &mut BTreeSet<String>,
    out: &mut Vec<ActiveRuleEntry>,
) {
    let Ok(dir_abs) = resolve_confined_relative_path(workspace_root, Path::new(".cursor/rules"))
    else {
        return;
    };
    if !dir_abs.is_dir() {
        return;
    }
    let files = walk_confined_rule_files(
        workspace_root,
        &dir_abs,
        &["mdc", "md", "txt"],
        MAX_CURSOR_RULE_FILES,
    );
    for (rel_str, abs) in files {
        let Ok(preview) = read_text_preview(&abs, Some(MAX_RULE_FILE_BYTES)) else {
            continue;
        };
        if preview.is_binary || preview.content.trim().is_empty() {
            continue;
        }
        let (fm, body) = parse_frontmatter(&preview.content);
        if body.trim().is_empty() {
            continue;
        }

        let (applies, reason, matched_glob) = if fm.always_apply == Some(true) {
            (true, "alwaysApply: true".to_string(), None)
        } else if !fm.globs.is_empty() {
            if let Some((g, target)) = first_glob_match(&fm.globs, referenced_paths) {
                (true, format!("Matched glob '{g}' on '{target}'"), Some(g))
            } else if fm.globs.iter().any(|g| g == "**" || g == "**/*") {
                (
                    true,
                    "Matched wildcard glob '**/*'".to_string(),
                    Some("**/*".to_string()),
                )
            } else {
                (false, String::new(), None)
            }
        } else if fm.always_apply == Some(false) {
            (false, String::new(), None)
        } else {
            (true, "Cursor rule (no glob restriction)".to_string(), None)
        };

        if !applies {
            continue;
        }

        let (clean, _) = redact_agent_secrets(body);
        let (content, extra_trunc, extra_notice) = bound_rule_text(&clean);
        let truncated = preview.truncated || extra_trunc;
        let byte_len = content.len();
        let token_estimate = estimate_context_tokens(&content);
        let id = format!("rule:{rel_str}");
        let title = fm.description.unwrap_or_else(|| rel_str.clone());
        if seen_ids.insert(id.clone()) {
            out.push(ActiveRuleEntry {
                id,
                source_kind: RuleSourceKind::CursorRuleFile,
                title,
                path: rel_str,
                scope: ".cursor/rules".to_string(),
                match_reason: reason,
                matched_glob,
                precedence: 20,
                byte_len,
                token_estimate,
                truncated,
                truncation_notice: extra_notice,
                content,
            });
        }
    }
}

fn collect_github_instructions_dir(
    workspace_root: &Path,
    referenced_paths: &[String],
    seen_ids: &mut BTreeSet<String>,
    out: &mut Vec<ActiveRuleEntry>,
) {
    let Ok(dir_abs) =
        resolve_confined_relative_path(workspace_root, Path::new(".github/instructions"))
    else {
        return;
    };
    if !dir_abs.is_dir() {
        return;
    }
    let files = walk_confined_rule_files(
        workspace_root,
        &dir_abs,
        &["md", "txt"],
        MAX_GITHUB_INSTRUCTION_FILES,
    );
    for (rel_str, abs) in files {
        let Ok(preview) = read_text_preview(&abs, Some(MAX_RULE_FILE_BYTES)) else {
            continue;
        };
        if preview.is_binary || preview.content.trim().is_empty() {
            continue;
        }
        let (fm, body) = parse_frontmatter(&preview.content);
        if body.trim().is_empty() {
            continue;
        }

        let globs = if !fm.apply_to.is_empty() {
            &fm.apply_to
        } else {
            &fm.globs
        };

        let (applies, reason, matched_glob) = if globs.is_empty() {
            (
                true,
                "GitHub instruction (no applyTo filter)".to_string(),
                None,
            )
        } else if let Some((g, target)) = first_glob_match(globs, referenced_paths) {
            (
                true,
                format!("Matched applyTo '{g}' on '{target}'"),
                Some(g),
            )
        } else if globs.iter().any(|g| g == "**" || g == "**/*") {
            (
                true,
                "Matched applyTo '**/*'".to_string(),
                Some("**/*".to_string()),
            )
        } else {
            (false, String::new(), None)
        };

        if !applies {
            continue;
        }

        let (clean, _) = redact_agent_secrets(body);
        let (content, extra_trunc, extra_notice) = bound_rule_text(&clean);
        let truncated = preview.truncated || extra_trunc;
        let byte_len = content.len();
        let token_estimate = estimate_context_tokens(&content);
        let id = format!("rule:{rel_str}");
        let title = fm.description.unwrap_or_else(|| rel_str.clone());
        if seen_ids.insert(id.clone()) {
            out.push(ActiveRuleEntry {
                id,
                source_kind: RuleSourceKind::GitHubInstructions,
                title,
                path: rel_str,
                scope: ".github/instructions".to_string(),
                match_reason: reason,
                matched_glob,
                precedence: 22,
                byte_len,
                token_estimate,
                truncated,
                truncation_notice: extra_notice,
                content,
            });
        }
    }
}

fn walk_confined_rule_files(
    workspace_root: &Path,
    start_dir: &Path,
    allowed_exts: &[&str],
    limit: usize,
) -> Vec<(String, PathBuf)> {
    let mut results = Vec::new();
    let mut stack = vec![start_dir.to_path_buf()];
    let canonical_ws =
        dc_core::canonicalize(workspace_root).unwrap_or_else(|_| workspace_root.to_path_buf());

    while let Some(dir) = stack.pop() {
        if results.len() >= limit {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        for child in children {
            if results.len() >= limit {
                break;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            // Always validate confinement via resolve_confined_relative_path so symlinks cannot escape!
            let rel_opt = child
                .strip_prefix(&canonical_ws)
                .or_else(|_| child.strip_prefix(workspace_root))
                .ok()
                .map(Path::to_path_buf);
            let Some(rel) = rel_opt else {
                continue;
            };
            let Ok(confined) = resolve_confined_relative_path(workspace_root, &rel) else {
                continue;
            };
            if meta.is_dir() {
                stack.push(confined);
            } else if confined.is_file() {
                let ext = confined
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                if allowed_exts.iter().any(|allowed| *allowed == ext) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    results.push((rel_str, confined));
                }
            }
        }
    }
    results.sort_by(|a, b| a.0.cmp(&b.0));
    results
}

fn normalize_referenced_paths(
    workspace_root: Option<&Path>,
    referenced_paths: &[String],
) -> Vec<String> {
    let canonical_ws = workspace_root.and_then(|ws| dc_core::canonicalize(ws).ok());
    let mut out = BTreeSet::new();
    for raw in referenced_paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let p = Path::new(trimmed);
        let rel = if p.is_absolute() {
            if let Some(ws) = workspace_root {
                p.strip_prefix(ws)
                    .ok()
                    .or_else(|| {
                        canonical_ws
                            .as_ref()
                            .and_then(|cws| {
                                dc_core::canonicalize(p)
                                    .ok()
                                    .and_then(|cp| cp.strip_prefix(cws).ok().map(Path::to_path_buf))
                            })
                            .as_deref()
                            .map(|_| Path::new(""))
                    })
                    .and_then(|stripped| {
                        if stripped.as_os_str().is_empty() {
                            canonical_ws.as_ref().and_then(|cws| {
                                dc_core::canonicalize(p).ok().and_then(|cp| {
                                    cp.strip_prefix(cws)
                                        .ok()
                                        .map(|s| s.to_string_lossy().replace('\\', "/"))
                                })
                            })
                        } else {
                            Some(stripped.to_string_lossy().replace('\\', "/"))
                        }
                    })
            } else {
                None
            }
        } else {
            Some(
                trimmed
                    .replace('\\', "/")
                    .trim_start_matches("./")
                    .trim_start_matches('/')
                    .to_string(),
            )
        };
        if let Some(clean) = rel
            && !clean.is_empty()
        {
            out.insert(clean);
        }
    }
    out.into_iter().collect()
}

fn first_glob_match(globs: &[String], paths: &[String]) -> Option<(String, String)> {
    for g in globs {
        let pat = g
            .trim()
            .replace('\\', "/")
            .trim_start_matches("./")
            .to_string();
        if pat.is_empty() {
            continue;
        }
        for target in paths {
            if glob_match(&pat, target)
                || (!pat.contains('/')
                    && target
                        .rsplit('/')
                        .next()
                        .is_some_and(|base| glob_match(&pat, base)))
            {
                return Some((pat, target.clone()));
            }
        }
    }
    None
}

fn bound_rule_text(text: &str) -> (String, bool, Option<String>) {
    if text.len() <= MAX_RULE_FILE_BYTES {
        (text.to_string(), false, None)
    } else {
        let mut cut = MAX_RULE_FILE_BYTES;
        while cut > 0 && !text.is_char_boundary(cut) {
            cut -= 1;
        }
        let notice = format!("Truncated rule from {} bytes to {} bytes", text.len(), cut);
        let mut s = text[..cut].to_string();
        s.push_str(&format!("\n... [{notice}]"));
        (s, true, Some(notice))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn resolves_nested_agents_cursor_github_and_user_rules_with_frontmatter_globs() {
        let ws = TempDir::new().expect("ws");
        fs::write(
            ws.path().join("AGENTS.md"),
            "Root agent rule: always run tests.",
        )
        .expect("root");
        fs::create_dir_all(ws.path().join("packages/web/src")).expect("mkdir web");
        fs::write(
            ws.path().join("packages/web/AGENTS.md"),
            "Nested web rule: use Angular 22 signals.",
        )
        .expect("nested agents");
        fs::write(
            ws.path().join("packages/web/CLAUDE.md"),
            "Nested Claude rule: prefer standalone.",
        )
        .expect("nested claude");
        fs::write(ws.path().join(".cursorrules"), "Cursor legacy root rule.").expect("cursorrules");
        fs::create_dir_all(ws.path().join(".cursor/rules")).expect("mkdir cursor rules");
        fs::write(
            ws.path().join(".cursor/rules/ts-only.mdc"),
            "---\ndescription: TypeScript Strictness\nglobs: \"**/*.ts, **/*.tsx\"\nalwaysApply: false\n---\nNever use `any` in TypeScript.\n",
        )
        .expect("ts rule");
        fs::write(
            ws.path().join(".cursor/rules/rust-only.mdc"),
            "---\ndescription: Rust Only\nglobs:\n  - \"**/*.rs\"\nalwaysApply: false\n---\nNo unwrap in Rust.\n",
        )
        .expect("rust rule");
        fs::write(
            ws.path().join(".cursor/rules/always.mdc"),
            "---\ndescription: Always Rule\nalwaysApply: true\n---\nAlways explain tradeoffs.\n",
        )
        .expect("always rule");
        fs::create_dir_all(ws.path().join(".github/instructions")).expect("mkdir gh");
        fs::write(
            ws.path().join(".github/copilot-instructions.md"),
            "Copilot root instructions.",
        )
        .expect("copilot");
        fs::write(
            ws.path().join(".github/instructions/angular.instructions.md"),
            "---\napplyTo: \"packages/web/**/*.ts\"\ndescription: Angular Web Instructions\n---\nUse zoneless Angular.\n",
        )
        .expect("gh inst");

        let user_rules = vec![UserRuleEntry {
            id: "u1".to_string(),
            title: "Concise replies".to_string(),
            content: "Be concise and cite file paths.".to_string(),
            globs: Vec::new(),
            enabled: true,
        }];

        let report = resolve_effective_rules(
            Some(ws.path()),
            &["packages/web/src/app.ts".to_string()],
            &user_rules,
        )
        .expect("resolve rules");

        let paths: Vec<&str> = report.rules.iter().map(|r| r.path.as_str()).collect();
        assert!(paths.contains(&"User Settings"));
        assert!(paths.contains(&"AGENTS.md"));
        assert!(paths.contains(&".cursorrules"));
        assert!(paths.contains(&".github/copilot-instructions.md"));
        assert!(paths.contains(&".cursor/rules/ts-only.mdc"));
        assert!(paths.contains(&".cursor/rules/always.mdc"));
        assert!(paths.contains(&".github/instructions/angular.instructions.md"));
        assert!(paths.contains(&"packages/web/AGENTS.md"));
        assert!(paths.contains(&"packages/web/CLAUDE.md"));
        // rust-only.mdc must NOT match a .ts target!
        assert!(!paths.contains(&".cursor/rules/rust-only.mdc"));

        // Nested rule must have higher precedence than root AGENTS.md so closest rule wins/appends
        let root_pos = paths.iter().position(|p| *p == "AGENTS.md").unwrap();
        let nested_pos = paths
            .iter()
            .position(|p| *p == "packages/web/AGENTS.md")
            .unwrap();
        assert!(nested_pos > root_pos);
        assert!(report.total_tokens > 0);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_escape_rule_file_is_ignored_by_confinement() {
        let ws = TempDir::new().expect("ws");
        let outside = TempDir::new().expect("outside");
        let secret_file = outside.path().join("outside.mdc");
        fs::write(&secret_file, "OUTSIDE_SECRET_CONTENT").expect("write outside");
        fs::create_dir_all(ws.path().join(".cursor/rules")).expect("mkdir");
        std::os::unix::fs::symlink(&secret_file, ws.path().join(".cursor/rules/escape.mdc"))
            .expect("symlink");

        let report = resolve_effective_rules(Some(ws.path()), &["src/a.ts".to_string()], &[])
            .expect("resolve");
        assert!(
            !report
                .rules
                .iter()
                .any(|r| r.content.contains("OUTSIDE_SECRET_CONTENT"))
        );
    }
}
