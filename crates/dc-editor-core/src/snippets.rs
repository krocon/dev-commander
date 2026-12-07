//! Full LSP 3.17 / TextMate Snippet Tabstop Engine and persistent Live Template store.
//!
//! Supports:
//! - Simple tabstops (`$0`, `$1`, `$2`, ...)
//! - Placeholders with defaults & nesting (`${1:name}`, `${1:foo ${2:bar}}`)
//! - Choice tabstops (`${1|public,private,protected|}`)
//! - Mirrored tabstops (multiple occurrences of the same index)
//! - Standard TextMate variables (`$TM_FILENAME`, `$TM_FILENAME_BASE`, `$TM_DIRECTORY`,
//!   `$TM_FILEPATH`, `$TM_CURRENT_LINE`, `$TM_SELECTED_TEXT`, `$CLIPBOARD`,
//!   `$CURRENT_YEAR`, `$CURRENT_MONTH`, `$CURRENT_DATE`, plus `${VAR:fallback}`)
//! - Escapes (`\$`, `\}`, `\\`) and automatic multi-line indentation (`base_indent` + `IndentStyle`).

use crate::session::IndentStyle;
use dc_core::{DcError, DcErrorCode, DcResult, atomic_write_bytes};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// Context variables supplied when expanding a snippet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnippetContext {
    #[serde(default)]
    pub base_indent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipboard: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_year: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_month: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_date: Option<String>,
}

/// Unicode scalar character range inside `ParsedSnippet::expanded_text`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnippetTabstopRange {
    pub start_offset: usize,
    pub end_offset: usize,
}

/// Grouped tabstop positions sharing the same tabstop number (`1, 2, ..., 0`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnippetTabstopGroup {
    pub index: u32,
    pub ranges: Vec<SnippetTabstopRange>,
    pub default_text: String,
    #[serde(default)]
    pub choices: Vec<String>,
}

/// Result of parsing an LSP 3.17 / TextMate snippet body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedSnippet {
    pub expanded_text: String,
    pub tabstops: Vec<SnippetTabstopGroup>,
}

/// Persistent user/builtin/imported Live Template definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveTemplateEntry {
    pub trigger: String,
    pub description: String,
    pub languages: Vec<String>,
    pub body: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_source() -> String {
    "user".to_owned()
}

const fn default_enabled() -> bool {
    true
}

/// Loads user-defined live templates from `<config_dir>/live-templates.json`.
#[must_use]
pub fn load_user_live_templates(config_dir: &Path) -> Vec<LiveTemplateEntry> {
    let path = config_dir.join("live-templates.json");
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

/// Saves user-defined live templates atomically to `<config_dir>/live-templates.json`.
pub fn save_user_live_templates(
    config_dir: &Path,
    templates: &[LiveTemplateEntry],
) -> DcResult<()> {
    let path = config_dir.join("live-templates.json");
    let bytes = serde_json::to_vec_pretty(templates).map_err(|err| {
        DcError::new(
            DcErrorCode::Internal,
            format!("failed to serialize live templates: {err}"),
        )
    })?;
    atomic_write_bytes(&path, &bytes)
}

/// Parses an LSP 3.17 / TextMate snippet body into expanded text and ordered tabstop groups.
#[must_use]
pub fn parse_snippet(
    body: &str,
    context: &SnippetContext,
    indent_style: IndentStyle,
) -> ParsedSnippet {
    let normalized = body.replace("\r\n", "\n").replace('\r', "\n");
    let chars: Vec<char> = normalized.chars().collect();
    let mut parser = SnippetParser {
        chars: &chars,
        pos: 0,
        ctx: context,
        indent_unit: indent_style.unit_str(),
        out: String::new(),
        char_len: 0,
        groups: BTreeMap::new(),
    };
    parser.parse_until(None);

    // Ensure every snippet ends with a `$0` final tabstop at the end if none was specified.
    parser.groups.entry(0).or_insert_with(|| RawGroup {
        ranges: vec![SnippetTabstopRange {
            start_offset: parser.char_len,
            end_offset: parser.char_len,
        }],
        default_text: String::new(),
        choices: Vec::new(),
    });

    // Order tabstops: 1, 2, ..., N, then 0 last.
    let mut ordered: Vec<SnippetTabstopGroup> = Vec::with_capacity(parser.groups.len());
    for (&index, group) in &parser.groups {
        if index == 0 {
            continue;
        }
        ordered.push(SnippetTabstopGroup {
            index,
            ranges: group.ranges.clone(),
            default_text: group.default_text.clone(),
            choices: group.choices.clone(),
        });
    }
    if let Some(final_group) = parser.groups.get(&0) {
        ordered.push(SnippetTabstopGroup {
            index: 0,
            ranges: final_group.ranges.clone(),
            default_text: final_group.default_text.clone(),
            choices: final_group.choices.clone(),
        });
    }

    ParsedSnippet {
        expanded_text: parser.out,
        tabstops: ordered,
    }
}

struct RawGroup {
    ranges: Vec<SnippetTabstopRange>,
    default_text: String,
    choices: Vec<String>,
}

struct SnippetParser<'a> {
    chars: &'a [char],
    pos: usize,
    ctx: &'a SnippetContext,
    indent_unit: String,
    out: String,
    char_len: usize,
    groups: BTreeMap<u32, RawGroup>,
}

impl<'a> SnippetParser<'a> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn push_str(&mut self, text: &str) {
        for ch in text.chars() {
            self.push_char(ch);
        }
    }

    fn push_char(&mut self, ch: char) {
        if ch == '\n' {
            self.out.push('\n');
            self.char_len += 1;
            if !self.ctx.base_indent.is_empty() {
                self.out.push_str(&self.ctx.base_indent);
                self.char_len += self.ctx.base_indent.chars().count();
            }
        } else if ch == '\t' {
            self.out.push_str(&self.indent_unit);
            self.char_len += self.indent_unit.chars().count();
        } else {
            self.out.push(ch);
            self.char_len += 1;
        }
    }

    fn record_tabstop(
        &mut self,
        index: u32,
        start_offset: usize,
        end_offset: usize,
        default_text: String,
        choices: Vec<String>,
    ) {
        let entry = self.groups.entry(index).or_insert_with(|| RawGroup {
            ranges: Vec::new(),
            default_text: String::new(),
            choices: Vec::new(),
        });
        entry.ranges.push(SnippetTabstopRange {
            start_offset,
            end_offset,
        });
        if entry.default_text.is_empty() && !default_text.is_empty() {
            entry.default_text = default_text;
        }
        if entry.choices.is_empty() && !choices.is_empty() {
            entry.choices = choices;
        }
    }

    fn parse_until(&mut self, stop_char: Option<char>) {
        while let Some(ch) = self.peek() {
            if Some(ch) == stop_char {
                self.pos += 1;
                return;
            }
            if ch == '\\' {
                if let Some(next) = self.chars.get(self.pos + 1).copied()
                    && matches!(next, '$' | '}' | '\\' | ',' | '|')
                {
                    self.pos += 2;
                    self.push_char(next);
                    continue;
                }
                self.pos += 1;
                self.push_char('\\');
                continue;
            }
            if ch == '$' {
                let saved = self.pos;
                self.pos += 1;
                if self.try_parse_dollar_expr() {
                    continue;
                }
                // Literal '$' when not followed by valid tabstop/variable syntax
                self.pos = saved + 1;
                self.push_char('$');
                continue;
            }
            self.pos += 1;
            self.push_char(ch);
        }
    }

    fn try_parse_dollar_expr(&mut self) -> bool {
        let Some(next) = self.peek() else {
            return false;
        };

        // 1. `$123` simple tabstop
        if next.is_ascii_digit() {
            let Some(num) = self.read_uint() else {
                return false;
            };
            let start = self.char_len;
            // If an earlier placeholder with the same index already established a default_text,
            // mirror its text into this occurrence as well.
            let mirrored = self
                .groups
                .get(&num)
                .map(|g| g.default_text.clone())
                .unwrap_or_default();
            if !mirrored.is_empty() {
                self.push_str(&mirrored);
            }
            let end = self.char_len;
            self.record_tabstop(num, start, end, mirrored, Vec::new());
            return true;
        }

        // 2. `$VAR` simple variable
        if next.is_ascii_alphabetic() || next == '_' {
            let var_name = self.read_ident();
            if let Some(val) = self.resolve_variable(&var_name) {
                self.push_str(&val);
                return true;
            }
            return false;
        }

        // 3. `${ ... }` braced tabstop / placeholder / choice / variable
        if next == '{' {
            self.pos += 1;
            return self.try_parse_braced_expr();
        }

        false
    }

    fn try_parse_braced_expr(&mut self) -> bool {
        let Some(first) = self.peek() else {
            return false;
        };

        // `${1}`, `${1:default}`, `${1|a,b,c|}`
        if first.is_ascii_digit() {
            let Some(num) = self.read_uint() else {
                return false;
            };
            match self.peek() {
                Some('}') => {
                    self.pos += 1;
                    let start = self.char_len;
                    let mirrored = self
                        .groups
                        .get(&num)
                        .map(|g| g.default_text.clone())
                        .unwrap_or_default();
                    if !mirrored.is_empty() {
                        self.push_str(&mirrored);
                    }
                    let end = self.char_len;
                    self.record_tabstop(num, start, end, mirrored, Vec::new());
                    return true;
                }
                Some(':') => {
                    self.pos += 1;
                    let start = self.char_len;
                    let start_byte = self.out.len();
                    self.parse_until(Some('}'));
                    let end = self.char_len;
                    let default_text = self.out[start_byte..].to_owned();
                    self.record_tabstop(num, start, end, default_text, Vec::new());
                    return true;
                }
                Some('|') => {
                    self.pos += 1;
                    let choices = self.read_choices();
                    let first_choice = choices.first().cloned().unwrap_or_default();
                    let start = self.char_len;
                    self.push_str(&first_choice);
                    let end = self.char_len;
                    self.record_tabstop(num, start, end, first_choice, choices);
                    return true;
                }
                _ => return false,
            }
        }

        // `${VAR}` or `${VAR:fallback}`
        if first.is_ascii_alphabetic() || first == '_' {
            let var_name = self.read_ident();
            match self.peek() {
                Some('}') => {
                    self.pos += 1;
                    if let Some(val) = self.resolve_variable(&var_name) {
                        self.push_str(&val);
                    }
                    return true;
                }
                Some(':') => {
                    self.pos += 1;
                    if let Some(val) = self.resolve_variable(&var_name)
                        && !val.is_empty()
                    {
                        self.skip_until_closing_brace();
                        self.push_str(&val);
                    } else {
                        self.parse_until(Some('}'));
                    }
                    return true;
                }
                _ => return false,
            }
        }

        false
    }

    fn read_uint(&mut self) -> Option<u32> {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return None;
        }
        let s: String = self.chars[start..self.pos].iter().collect();
        s.parse::<u32>().ok()
    }

    fn read_ident(&mut self) -> String {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                self.pos += 1;
            } else {
                break;
            }
        }
        self.chars[start..self.pos].iter().collect()
    }

    fn read_choices(&mut self) -> Vec<String> {
        let mut choices = Vec::new();
        let mut current = String::new();
        while let Some(ch) = self.peek() {
            if ch == '\\'
                && let Some(next) = self.chars.get(self.pos + 1).copied()
                && matches!(next, ',' | '|' | '\\')
            {
                current.push(next);
                self.pos += 2;
                continue;
            }
            if ch == ',' {
                choices.push(std::mem::take(&mut current));
                self.pos += 1;
                continue;
            }
            if ch == '|' {
                choices.push(std::mem::take(&mut current));
                self.pos += 1;
                if self.peek() == Some('}') {
                    self.pos += 1;
                }
                break;
            }
            current.push(ch);
            self.pos += 1;
        }
        choices
    }

    fn skip_until_closing_brace(&mut self) {
        let mut depth = 1_usize;
        while let Some(ch) = self.peek() {
            if ch == '\\' {
                self.pos = (self.pos + 2).min(self.chars.len());
                continue;
            }
            self.pos += 1;
            if ch == '{' {
                depth += 1;
            } else if ch == '}' {
                depth -= 1;
                if depth == 0 {
                    return;
                }
            }
        }
    }

    fn resolve_variable(&self, name: &str) -> Option<String> {
        let path_ref = self.ctx.file_path.as_deref().map(Path::new);
        match name {
            "TM_FILENAME" => Some(
                path_ref
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_owned(),
            ),
            "TM_FILENAME_BASE" => Some(
                path_ref
                    .and_then(|p| p.file_stem())
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_owned(),
            ),
            "TM_DIRECTORY" => Some(
                path_ref
                    .and_then(|p| p.parent())
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            ),
            "TM_FILEPATH" => Some(self.ctx.file_path.clone().unwrap_or_default()),
            "TM_CURRENT_LINE" => Some(self.ctx.current_line.clone().unwrap_or_default()),
            "TM_SELECTED_TEXT" => Some(self.ctx.selected_text.clone().unwrap_or_default()),
            "CLIPBOARD" => Some(self.ctx.clipboard.clone().unwrap_or_default()),
            "CURRENT_YEAR" => Some(
                self.ctx
                    .current_year
                    .clone()
                    .unwrap_or_else(|| "2026".to_owned()),
            ),
            "CURRENT_MONTH" => Some(
                self.ctx
                    .current_month
                    .clone()
                    .unwrap_or_else(|| "01".to_owned()),
            ),
            "CURRENT_DATE" => Some(
                self.ctx
                    .current_date
                    .clone()
                    .unwrap_or_else(|| "01".to_owned()),
            ),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_simple_defaults_nested_choices_mirrored_variables_escapes_and_indent() {
        let ctx = SnippetContext {
            base_indent: "    ".to_owned(),
            file_path: Some("/repo/src/user-service.ts".to_owned()),
            current_line: Some("    // line".to_owned()),
            selected_text: Some("selectedExpr".to_owned()),
            clipboard: Some("clipVal".to_owned()),
            current_year: Some("2026".to_owned()),
            current_month: Some("12".to_owned()),
            current_date: Some("07".to_owned()),
        };

        // 1. Nested placeholders + choice + mirrored tabstop + escapes + indent
        let body = "${1|const,let,var|} ${2:item} = create($2, \"${3:prefix ${4:inner}}\", \\$literal);\n\treturn $0;";
        let parsed = parse_snippet(
            body,
            &ctx,
            IndentStyle {
                use_tabs: false,
                size: 2,
            },
        );

        assert_eq!(
            parsed.expanded_text,
            "const item = create(item, \"prefix inner\", $literal);\n      return ;"
        );
        // Ordered: 1, 2, 3, 4, 0
        let indices: Vec<u32> = parsed.tabstops.iter().map(|g| g.index).collect();
        assert_eq!(indices, vec![1, 2, 3, 4, 0]);

        // Tabstop 1: choice
        assert_eq!(parsed.tabstops[0].choices, vec!["const", "let", "var"]);
        assert_eq!(
            parsed.tabstops[0].ranges,
            vec![SnippetTabstopRange {
                start_offset: 0,
                end_offset: 5
            }]
        );

        // Tabstop 2: mirrored twice ("item" at 6..10 and 20..24)
        assert_eq!(parsed.tabstops[1].ranges.len(), 2);
        assert_eq!(
            parsed.tabstops[1].ranges[0],
            SnippetTabstopRange {
                start_offset: 6,
                end_offset: 10
            }
        );
        assert_eq!(
            parsed.tabstops[1].ranges[1],
            SnippetTabstopRange {
                start_offset: 20,
                end_offset: 24
            }
        );

        // 2. Standard TextMate variables + fallback
        let var_body = "// $TM_FILENAME ($TM_FILENAME_BASE) in $TM_DIRECTORY - $CURRENT_YEAR-$CURRENT_MONTH-$CURRENT_DATE ${TM_SELECTED_TEXT:none}";
        let var_parsed = parse_snippet(var_body, &ctx, IndentStyle::default());
        assert_eq!(
            var_parsed.expanded_text,
            "// user-service.ts (user-service) in /repo/src - 2026-12-07 selectedExpr"
        );
    }

    #[test]
    fn roundtrips_live_templates_atomically_in_temp_dir() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let list = vec![LiveTemplateEntry {
            trigger: "sig".to_owned(),
            description: "Angular signal".to_owned(),
            languages: vec!["typeScript".to_owned()],
            body: "readonly ${1:name} = signal<${2:string}>(${3:''});$0".to_owned(),
            source: "user".to_owned(),
            enabled: true,
        }];
        save_user_live_templates(dir.path(), &list).expect("save templates");
        let loaded = load_user_live_templates(dir.path());
        assert_eq!(loaded, list);
    }
}
