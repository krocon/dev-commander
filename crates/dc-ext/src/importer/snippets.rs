use super::{slugify_id, strip_jsonc};
use crate::models::{ImportSourceIde, ImportedSnippet};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// Parses a VS Code `.code-snippets` JSONC document into normalized `ImportedSnippet` records.
pub fn import_vscode_snippets_json(
    raw_jsonc: &str,
    default_language: Option<&str>,
) -> DcResult<Vec<ImportedSnippet>> {
    let cleaned = strip_jsonc(raw_jsonc);
    let root: Value = serde_json::from_str(&cleaned).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid VS Code snippets JSON: {err}"),
        )
    })?;

    let Some(map) = root.as_object() else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "VS Code snippets file must be a JSON object",
        ));
    };

    let fallback_lang = default_language
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("*")
        .to_ascii_lowercase();

    let mut ordered: BTreeMap<String, &Value> = BTreeMap::new();
    for (name, val) in map {
        ordered.insert(name.clone(), val);
    }

    let mut snippets = Vec::new();
    for (name, entry) in ordered {
        let Some(entry_obj) = entry.as_object() else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Snippet '{name}' must be a JSON object"),
            ));
        };

        let prefixes = match entry_obj.get("prefix") {
            Some(Value::String(s)) if !s.trim().is_empty() => vec![s.trim().to_string()],
            Some(Value::Array(arr)) => arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>(),
            _ => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Snippet '{name}' is missing a valid 'prefix'"),
                ));
            }
        };
        if prefixes.is_empty() {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("Snippet '{name}' has an empty 'prefix' list"),
            ));
        }

        let body: Vec<String> = match entry_obj.get("body") {
            Some(Value::String(s)) => s
                .replace("\r\n", "\n")
                .split('\n')
                .map(ToOwned::to_owned)
                .collect(),
            Some(Value::Array(arr)) => arr
                .iter()
                .map(|v| {
                    v.as_str().map(|s| s.replace("\r\n", "\n")).ok_or_else(|| {
                        DcError::new(
                            DcErrorCode::InvalidInput,
                            format!("Snippet '{name}' body array must contain only strings"),
                        )
                    })
                })
                .collect::<DcResult<Vec<_>>>()?,
            _ => {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    format!("Snippet '{name}' is missing a valid 'body'"),
                ));
            }
        };

        let language = entry_obj
            .get("scope")
            .and_then(Value::as_str)
            .map(|scope| {
                scope
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_ascii_lowercase)
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| fallback_lang.clone());

        let description = entry_obj
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string();

        let placeholders = extract_snippet_placeholders(&body);

        for (idx, prefix) in prefixes.into_iter().enumerate() {
            let id = if idx == 0 {
                format!("vscode-snippet-{}", slugify_id(&format!("{name}-{prefix}")))
            } else {
                format!(
                    "vscode-snippet-{}-{idx}",
                    slugify_id(&format!("{name}-{prefix}"))
                )
            };
            snippets.push(ImportedSnippet {
                id,
                name: name.clone(),
                prefix,
                language: language.clone(),
                body: body.clone(),
                description: description.clone(),
                source_ide: ImportSourceIde::VsCode,
                reformat: false,
                placeholders: placeholders.clone(),
            });
        }
    }

    Ok(snippets)
}

fn extract_snippet_placeholders(body: &[String]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut result = Vec::new();
    let joined = body.join("\n");
    let chars: Vec<char> = joined.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i] == '\\' && i + 1 < len {
            i += 2;
            continue;
        }
        if chars[i] == '$' && i + 1 < len {
            if chars[i + 1] == '{' {
                let start = i + 2;
                let mut end = start;
                while end < len && chars[end] != '}' {
                    end += 1;
                }
                if end < len {
                    let inner: String = chars[start..end].iter().collect();
                    let label = inner
                        .split_once(':')
                        .map(|(_, rhs)| rhs)
                        .or_else(|| inner.split_once('|').map(|(lhs, _)| lhs))
                        .unwrap_or(&inner)
                        .trim()
                        .to_string();
                    if !label.is_empty() && seen.insert(label.clone()) {
                        result.push(label);
                    }
                    i = end + 1;
                    continue;
                }
            } else if chars[i + 1].is_ascii_alphanumeric() || chars[i + 1] == '_' {
                let start = i + 1;
                let mut end = start;
                while end < len && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                    end += 1;
                }
                let ident: String = chars[start..end].iter().collect();
                if ident != "0" && seen.insert(ident.clone()) {
                    result.push(ident);
                }
                i = end;
                continue;
            }
        }
        i += 1;
    }

    result
}

/// Parses a WebStorm / IntelliJ Live Templates XML document (`<templateSet>`) into normalized
/// Dev Commander `ImportedSnippet` records, converting `$VAR$` placeholders cleanly.
pub fn import_webstorm_live_templates_xml(
    raw_xml: &str,
    default_language: Option<&str>,
) -> DcResult<Vec<ImportedSnippet>> {
    let without_bom = raw_xml.strip_prefix('\u{FEFF}').unwrap_or(raw_xml).trim();
    if without_bom.is_empty() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "WebStorm Live Templates XML is empty",
        ));
    }

    let cleaned = strip_xml_comments(without_bom);
    if !cleaned.contains("<templateSet") && !cleaned.contains("<template") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Expected WebStorm Live Templates XML containing <templateSet> or <template>",
        ));
    }

    let group_lang = extract_first_tag_attrs(&cleaned, "templateSet")
        .and_then(|attrs| attrs.get("group").cloned())
        .map(|g| normalize_webstorm_language(&g))
        .filter(|s| !s.is_empty());

    let fallback_lang = group_lang
        .or_else(|| {
            default_language
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_ascii_lowercase)
        })
        .unwrap_or_else(|| "*".to_string());

    let mut snippets = Vec::new();
    let mut cursor = 0;

    while let Some(rel_start) = cleaned[cursor..].find("<template") {
        let start = cursor + rel_start;
        let after_name = start + "<template".len();
        let next_byte = cleaned.as_bytes().get(after_name).copied();
        // Skip `<templateSet` or `<templateFoo`.
        if !matches!(next_byte, Some(b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>')) {
            cursor = after_name;
            continue;
        }

        let Some((tag_end, self_closing)) = find_xml_tag_end(&cleaned, after_name) else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "Unterminated <template> tag in WebStorm XML",
            ));
        };

        let attr_slice = if self_closing {
            &cleaned[after_name..tag_end.saturating_sub(1)]
        } else {
            &cleaned[after_name..tag_end]
        };
        let attrs = parse_xml_attributes(attr_slice);

        let (inner_body, next_cursor) = if self_closing {
            ("", tag_end + 1)
        } else {
            let body_start = tag_end + 1;
            let Some(rel_close) = cleaned[body_start..].find("</template>") else {
                return Err(DcError::new(
                    DcErrorCode::InvalidInput,
                    "Missing closing </template> tag in WebStorm XML",
                ));
            };
            let close_pos = body_start + rel_close;
            (
                &cleaned[body_start..close_pos],
                close_pos + "</template>".len(),
            )
        };
        cursor = next_cursor;

        let Some(prefix) = attrs
            .get("name")
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
        else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                "WebStorm <template> is missing required 'name' attribute",
            ));
        };

        let Some(raw_value) = attrs.get("value") else {
            return Err(DcError::new(
                DcErrorCode::InvalidInput,
                format!("WebStorm <template name=\"{prefix}\"> is missing 'value' attribute"),
            ));
        };

        let description = attrs
            .get("description")
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let reformat = attrs
            .get("toReformat")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"));

        let var_defaults = extract_webstorm_variable_defaults(inner_body);
        let context_langs = extract_webstorm_context_languages(inner_body);
        let language = if context_langs.is_empty() {
            fallback_lang.clone()
        } else {
            context_langs.join(",")
        };

        let (converted_body, placeholders) =
            convert_webstorm_template_body(raw_value, &var_defaults);

        snippets.push(ImportedSnippet {
            id: format!(
                "webstorm-live-template-{}",
                slugify_id(&format!("{language}-{prefix}"))
            ),
            name: if description.is_empty() {
                prefix.clone()
            } else {
                description.clone()
            },
            prefix,
            language,
            body: converted_body,
            description,
            source_ide: ImportSourceIde::WebStorm,
            reformat,
            placeholders,
        });
    }

    Ok(snippets)
}

fn strip_xml_comments(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel) = input[cursor..].find("<!--") {
        let start = cursor + rel;
        out.push_str(&input[cursor..start]);
        if let Some(end_rel) = input[start + 4..].find("-->") {
            cursor = start + 4 + end_rel + 3;
        } else {
            return out;
        }
    }
    out.push_str(&input[cursor..]);
    out
}

fn find_xml_tag_end(input: &str, start: usize) -> Option<(usize, bool)> {
    let bytes = input.as_bytes();
    let mut i = start;
    let mut quote: Option<u8> = None;

    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => {
                let self_closing = i > start && bytes[i - 1] == b'/';
                return Some((i, self_closing));
            }
            None => {}
        }
        i += 1;
    }
    None
}

fn extract_first_tag_attrs(xml: &str, tag_name: &str) -> Option<BTreeMap<String, String>> {
    let needle = format!("<{tag_name}");
    let start = xml.find(&needle)?;
    let after = start + needle.len();
    let (end, self_closing) = find_xml_tag_end(xml, after)?;
    let slice = if self_closing {
        &xml[after..end.saturating_sub(1)]
    } else {
        &xml[after..end]
    };
    Some(parse_xml_attributes(slice))
}

fn parse_xml_attributes(input: &str) -> BTreeMap<String, String> {
    let mut attrs = BTreeMap::new();
    let chars: Vec<char> = input.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        while i < len && (chars[i].is_whitespace() || chars[i] == '/') {
            i += 1;
        }
        if i >= len {
            break;
        }
        let name_start = i;
        while i < len && !chars[i].is_whitespace() && chars[i] != '=' && chars[i] != '/' {
            i += 1;
        }
        let name: String = chars[name_start..i].iter().collect();
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= len || chars[i] != '=' {
            continue;
        }
        i += 1; // skip '='
        while i < len && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        let quote = chars[i];
        if quote != '"' && quote != '\'' {
            continue;
        }
        i += 1;
        let val_start = i;
        while i < len && chars[i] != quote {
            i += 1;
        }
        let raw_val: String = chars[val_start..i].iter().collect();
        if i < len {
            i += 1; // skip closing quote
        }
        if !name.is_empty() {
            attrs.insert(name, decode_xml_entities(&raw_val));
        }
    }

    attrs
}

fn decode_xml_entities(raw: &str) -> String {
    let step = raw
        .replace("&#13;&#10;", "\n")
        .replace("&#x0D;&#x0A;", "\n")
        .replace("&#10;", "\n")
        .replace("&#x0A;", "\n")
        .replace("&#xA;", "\n")
        .replace("&#13;", "\r")
        .replace("&#x0D;", "\r")
        .replace("&#9;", "\t")
        .replace("&#x09;", "\t")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">");
    step.replace("&amp;", "&")
}

fn extract_webstorm_variable_defaults(inner_xml: &str) -> BTreeMap<String, String> {
    let mut defaults = BTreeMap::new();
    let mut cursor = 0;
    while let Some(rel) = inner_xml[cursor..].find("<variable") {
        let start = cursor + rel;
        let after = start + "<variable".len();
        let Some((end, self_closing)) = find_xml_tag_end(inner_xml, after) else {
            break;
        };
        let slice = if self_closing {
            &inner_xml[after..end.saturating_sub(1)]
        } else {
            &inner_xml[after..end]
        };
        let attrs = parse_xml_attributes(slice);
        if let Some(var_name) = attrs
            .get("name")
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            && let Some(raw_default) = attrs.get("defaultValue")
        {
            let cleaned = strip_surrounding_quotes(raw_default.trim());
            if !cleaned.is_empty() {
                defaults.insert(var_name.to_string(), cleaned);
            }
        }
        cursor = end + 1;
    }
    defaults
}

fn strip_surrounding_quotes(s: &str) -> String {
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn extract_webstorm_context_languages(inner_xml: &str) -> Vec<String> {
    let mut langs = Vec::new();
    let mut seen = BTreeSet::new();
    let mut cursor = 0;
    while let Some(rel) = inner_xml[cursor..].find("<option") {
        let start = cursor + rel;
        let after = start + "<option".len();
        let Some((end, self_closing)) = find_xml_tag_end(inner_xml, after) else {
            break;
        };
        let slice = if self_closing {
            &inner_xml[after..end.saturating_sub(1)]
        } else {
            &inner_xml[after..end]
        };
        let attrs = parse_xml_attributes(slice);
        let enabled = attrs
            .get("value")
            .is_some_and(|v| v.eq_ignore_ascii_case("true"));
        if enabled && let Some(ctx_name) = attrs.get("name") {
            let lang = normalize_webstorm_language(ctx_name);
            if !lang.is_empty() && seen.insert(lang.clone()) {
                langs.push(lang);
            }
        }
        cursor = end + 1;
    }
    langs
}

fn normalize_webstorm_language(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "typescript" | "tsx" | "ts" | "type_script" => "typescript".to_string(),
        "javascript" | "java_script" | "js" | "ecmascript6" | "jsx_html" | "jsx" => {
            "javascript".to_string()
        }
        "html" | "html_text" => "html".to_string(),
        "css" | "scss" | "sass" | "less" => "css".to_string(),
        "json" => "json".to_string(),
        "xml" => "xml".to_string(),
        "sql" => "sql".to_string(),
        "rust" => "rust".to_string(),
        "markdown" | "md" => "markdown".to_string(),
        "shell" | "bash" | "sh" => "shell".to_string(),
        "python" => "python".to_string(),
        "go" => "go".to_string(),
        "java" => "java".to_string(),
        "kotlin" => "kotlin".to_string(),
        "other" | "general" | "all" | "" => "*".to_string(),
        other => other.to_string(),
    }
}

fn convert_webstorm_template_body(
    raw_value: &str,
    var_defaults: &BTreeMap<String, String>,
) -> (Vec<String>, Vec<String>) {
    let normalized = raw_value.replace("\r\n", "\n");
    let chars: Vec<char> = normalized.chars().collect();
    let len = chars.len();
    let mut out = String::with_capacity(normalized.len() + 16);
    let mut var_indices: BTreeMap<String, usize> = BTreeMap::new();
    let mut placeholders: Vec<String> = Vec::new();
    let mut next_index: usize = 1;

    let mut i = 0;
    while i < len {
        if chars[i] == '$' {
            if i + 1 < len && chars[i + 1] == '$' {
                out.push_str("\\$");
                i += 2;
                continue;
            }
            let start = i + 1;
            let mut end = start;
            while end < len && (chars[end].is_ascii_alphanumeric() || chars[end] == '_') {
                end += 1;
            }
            if end > start && end < len && chars[end] == '$' {
                let var_name: String = chars[start..end].iter().collect();
                match var_name.as_str() {
                    "END" => out.push_str("$0"),
                    "SELECTION" => out.push_str("$TM_SELECTED_TEXT"),
                    _ => {
                        if let Some(&existing_idx) = var_indices.get(&var_name) {
                            out.push_str(&format!("${existing_idx}"));
                        } else {
                            let idx = next_index;
                            next_index += 1;
                            var_indices.insert(var_name.clone(), idx);
                            placeholders.push(var_name.clone());
                            let default_text = var_defaults
                                .get(&var_name)
                                .map(String::as_str)
                                .unwrap_or(&var_name);
                            out.push_str(&format!("${{{idx}:{default_text}}}"));
                        }
                    }
                }
                i = end + 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }

    let lines = out.split('\n').map(ToOwned::to_owned).collect();
    (lines, placeholders)
}
