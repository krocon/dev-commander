//! Tree-sitter AST-aware code chunker with line-window fallback for semantic indexing (`crates/dc-index`).

use crate::parser::normalize_rel_path;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tree_sitter::{Language, Node, Parser, Tree};

/// Maximum lines per single semantic chunk before sub-splitting with overlap.
pub const MAX_CHUNK_LINES: usize = 120;
/// Maximum characters per single semantic chunk before sub-splitting.
pub const MAX_CHUNK_CHARS: usize = 4_000;
/// Line-window size used when Tree-sitter grammar is unavailable or for large top-level glue blocks.
pub const FALLBACK_WINDOW_LINES: usize = 60;
/// Overlap lines between consecutive sub-chunks or fallback windows.
pub const CHUNK_OVERLAP_LINES: usize = 10;

/// Single semantic code chunk extracted from a workspace file along Tree-sitter AST boundaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct CodeChunkRecord {
    pub chunk_id: String,
    pub rel_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub symbol_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub symbol_kind: Option<String>,
    pub start_line: u32,
    pub end_line: u32,
    pub language: String,
    pub content: String,
    pub content_hash: String,
}

/// Extracts semantic code chunks from `text` using Tree-sitter AST boundaries (function, method,
/// class, interface, struct, enum, trait, impl, mod, def) with automatic line-based fallback for
/// unsupported languages or files without top-level AST declarations.
pub fn extract_code_chunks(rel_path: &str, language: &str, text: &str) -> Vec<CodeChunkRecord> {
    let norm_path = normalize_rel_path(rel_path);
    if text.trim().is_empty() {
        return Vec::new();
    }
    let parsed_tree = resolve_chunk_language(&norm_path, language).and_then(|ts_lang| {
        let mut parser = Parser::new();
        parser.set_language(&ts_lang).ok()?;
        parser.parse(text, None)
    });
    extract_code_chunks_with_tree(&norm_path, language, text, parsed_tree.as_ref())
}

/// Extracts semantic code chunks reusing a pre-parsed Tree-sitter [`Tree`] when available,
/// eliminating duplicate parsing during parallel workspace indexing.
pub(crate) fn extract_code_chunks_with_tree(
    rel_path: &str,
    language: &str,
    text: &str,
    parsed_tree: Option<&Tree>,
) -> Vec<CodeChunkRecord> {
    let norm_path = normalize_rel_path(rel_path);
    if text.trim().is_empty() {
        return Vec::new();
    }

    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }

    let mut raw_spans: Vec<(Option<String>, Option<String>, usize, usize)> = Vec::new();
    if let Some(tree) = parsed_tree {
        collect_ast_chunk_spans(language, text, tree.root_node(), None, &mut raw_spans);
    }

    let mut out = Vec::new();
    let mut chunk_index: usize = 0;

    if raw_spans.is_empty() {
        emit_windowed_chunks(
            &norm_path,
            language,
            &lines,
            None,
            None,
            0,
            lines.len(),
            FALLBACK_WINDOW_LINES,
            &mut chunk_index,
            &mut out,
        );
        return out;
    }

    raw_spans.sort_by_key(|s| (s.2, s.3));
    raw_spans.dedup_by(|a, b| a.2 == b.2 && a.3 == b.3 && a.0 == b.0);

    // Emit leading file header/imports if meaningful (>= 3 non-empty lines before first AST chunk).
    let first_start = raw_spans[0].2;
    if first_start >= 3 {
        let header_non_empty = lines[..first_start]
            .iter()
            .filter(|l| !l.trim().is_empty())
            .count();
        if header_non_empty >= 2 {
            emit_windowed_chunks(
                &norm_path,
                language,
                &lines,
                Some("file_header".to_string()),
                Some("module".to_string()),
                0,
                first_start,
                MAX_CHUNK_LINES,
                &mut chunk_index,
                &mut out,
            );
        }
    }

    for (sym_name, sym_kind, start_row, end_row) in raw_spans {
        let start = start_row.min(lines.len().saturating_sub(1));
        let end_excl = (end_row + 1).min(lines.len());
        if start >= end_excl {
            continue;
        }
        emit_windowed_chunks(
            &norm_path,
            language,
            &lines,
            sym_name,
            sym_kind,
            start,
            end_excl,
            MAX_CHUNK_LINES,
            &mut chunk_index,
            &mut out,
        );
    }

    if out.is_empty() {
        emit_windowed_chunks(
            &norm_path,
            language,
            &lines,
            None,
            None,
            0,
            lines.len(),
            FALLBACK_WINDOW_LINES,
            &mut chunk_index,
            &mut out,
        );
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn emit_windowed_chunks(
    rel_path: &str,
    language: &str,
    lines: &[&str],
    symbol_name: Option<String>,
    symbol_kind: Option<String>,
    start_idx: usize,
    end_excl: usize,
    max_lines: usize,
    chunk_index: &mut usize,
    out: &mut Vec<CodeChunkRecord>,
) {
    let mut cursor = start_idx;
    while cursor < end_excl {
        let mut slice_end = (cursor + max_lines).min(end_excl);
        // Also enforce MAX_CHUNK_CHARS so dense minified lines never blow up embedding context.
        let mut char_total = 0usize;
        let mut capped_end = cursor;
        for (offset, line) in lines[cursor..slice_end].iter().enumerate() {
            let line_chars = line.chars().count() + 1;
            if offset > 0 && char_total + line_chars > MAX_CHUNK_CHARS {
                break;
            }
            char_total += line_chars;
            capped_end = cursor + offset + 1;
        }
        if capped_end > cursor {
            slice_end = capped_end;
        }

        let content = lines[cursor..slice_end].join("\n");
        let trimmed = content.trim();
        if !trimmed.is_empty() {
            let start_line = u32::try_from(cursor + 1).unwrap_or(u32::MAX);
            let end_line = u32::try_from(slice_end).unwrap_or(u32::MAX);
            let content_hash = hash_chunk_parts(language, symbol_name.as_deref(), &content);
            let chunk_id = format!("{rel_path}#{start_line}-{end_line}#{}", *chunk_index);
            *chunk_index += 1;

            out.push(CodeChunkRecord {
                chunk_id,
                rel_path: rel_path.to_string(),
                symbol_name: symbol_name.clone(),
                symbol_kind: symbol_kind.clone(),
                start_line,
                end_line,
                language: language.to_string(),
                content,
                content_hash,
            });
        }

        if slice_end >= end_excl {
            break;
        }
        let step = slice_end
            .saturating_sub(cursor)
            .saturating_sub(CHUNK_OVERLAP_LINES)
            .max(1);
        cursor += step;
    }
}

fn hash_chunk_parts(language: &str, symbol_name: Option<&str>, content: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(language.as_bytes());
    hasher.update(b"\n");
    if let Some(sym) = symbol_name {
        hasher.update(sym.as_bytes());
    }
    hasher.update(b"\n");
    hasher.update(content.as_bytes());
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn resolve_chunk_language(rel_path: &str, language: &str) -> Option<Language> {
    match language {
        "typescript" => {
            if rel_path.ends_with(".tsx") {
                Some(tree_sitter_typescript::LANGUAGE_TSX.into())
            } else {
                Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            }
        }
        "javascript" => Some(tree_sitter_javascript::LANGUAGE.into()),
        "rust" => Some(tree_sitter_rust::LANGUAGE.into()),
        "python" => Some(tree_sitter_python::LANGUAGE.into()),
        "java" => Some(tree_sitter_java::LANGUAGE.into()),
        "sql" => Some(tree_sitter_sequel::LANGUAGE.into()),
        "css" | "scss" => Some(tree_sitter_css::LANGUAGE.into()),
        _ => None,
    }
}

fn node_text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    source.get(node.byte_range()).unwrap_or("")
}

fn qualified_name(container: Option<&str>, name: &str) -> Option<String> {
    let clean = name.trim();
    if clean.is_empty() {
        return container.map(ToOwned::to_owned);
    }
    match container {
        Some(c) if !c.is_empty() => Some(format!("{c}.{clean}")),
        _ => Some(clean.to_string()),
    }
}

fn collect_ast_chunk_spans(
    language: &str,
    source: &str,
    node: Node<'_>,
    container: Option<&str>,
    out: &mut Vec<(Option<String>, Option<String>, usize, usize)>,
) {
    let kind = node.kind();
    let start_row = node.start_position().row;
    let end_row = node.end_position().row;

    match language {
        "typescript" | "javascript" => match kind {
            "export_statement" => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    collect_ast_chunk_spans(language, source, child, container, out);
                }
                return;
            }
            "class_declaration" | "abstract_class_declaration" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                let qname = qualified_name(container, name);
                let line_span = end_row.saturating_sub(start_row) + 1;
                if line_span <= MAX_CHUNK_LINES {
                    out.push((qname, Some("class".to_string()), start_row, end_row));
                    return;
                }
                if let Some(body) = node.child_by_field_name("body") {
                    let mut method_count = 0usize;
                    let mut cursor = body.walk();
                    for child in body.named_children(&mut cursor) {
                        if matches!(
                            child.kind(),
                            "method_definition" | "public_field_definition" | "field_definition"
                        ) {
                            let before = out.len();
                            collect_ast_chunk_spans(language, source, child, qname.as_deref(), out);
                            if out.len() > before {
                                method_count += 1;
                            }
                        }
                    }
                    if method_count > 0 {
                        return;
                    }
                }
                out.push((qname, Some("class".to_string()), start_row, end_row));
                return;
            }
            "function_declaration" | "generator_function_declaration" | "method_definition" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                let sym_kind = if kind == "method_definition" {
                    "method"
                } else {
                    "function"
                };
                out.push((
                    qualified_name(container, name),
                    Some(sym_kind.to_string()),
                    start_row,
                    end_row,
                ));
                return;
            }
            "interface_declaration" | "type_alias_declaration" | "enum_declaration" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                let sym_kind = match kind {
                    "interface_declaration" => "interface",
                    "enum_declaration" => "enum",
                    _ => "type",
                };
                out.push((
                    qualified_name(container, name),
                    Some(sym_kind.to_string()),
                    start_row,
                    end_row,
                ));
                return;
            }
            "lexical_declaration" | "variable_declaration" if container.is_none() => {
                // Capture exported/top-level arrow functions or substantial constant objects.
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    if child.kind() == "variable_declarator" {
                        let name = child
                            .child_by_field_name("name")
                            .map(|n| node_text(n, source))
                            .unwrap_or("");
                        let val_kind = child
                            .child_by_field_name("value")
                            .map(|v| v.kind())
                            .unwrap_or("");
                        if matches!(val_kind, "arrow_function" | "function_expression")
                            || end_row.saturating_sub(start_row) >= 4
                        {
                            out.push((
                                qualified_name(container, name),
                                Some(
                                    if matches!(val_kind, "arrow_function" | "function_expression")
                                    {
                                        "function"
                                    } else {
                                        "const"
                                    }
                                    .to_string(),
                                ),
                                start_row,
                                end_row,
                            ));
                        }
                    }
                }
                return;
            }
            _ => {}
        },
        "rust" => match kind {
            "function_item" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                let sym_kind = if container.is_some() {
                    "method"
                } else {
                    "function"
                };
                out.push((
                    qualified_name(container, name),
                    Some(sym_kind.to_string()),
                    start_row,
                    end_row,
                ));
                return;
            }
            "struct_item" | "enum_item" | "trait_item" | "type_item" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                let sym_kind = kind.trim_end_matches("_item");
                out.push((
                    qualified_name(container, name),
                    Some(sym_kind.to_string()),
                    start_row,
                    end_row,
                ));
                return;
            }
            "impl_item" => {
                let ty_name = node
                    .child_by_field_name("type")
                    .map(|n| node_text(n, source))
                    .unwrap_or("impl");
                let line_span = end_row.saturating_sub(start_row) + 1;
                if line_span <= MAX_CHUNK_LINES {
                    out.push((
                        qualified_name(container, ty_name),
                        Some("impl".to_string()),
                        start_row,
                        end_row,
                    ));
                    return;
                }
                if let Some(body) = node.child_by_field_name("body") {
                    let before = out.len();
                    let mut cursor = body.walk();
                    for child in body.named_children(&mut cursor) {
                        collect_ast_chunk_spans(language, source, child, Some(ty_name), out);
                    }
                    if out.len() > before {
                        return;
                    }
                }
                out.push((
                    qualified_name(container, ty_name),
                    Some("impl".to_string()),
                    start_row,
                    end_row,
                ));
                return;
            }
            "mod_item" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                if let Some(body) = node.child_by_field_name("body") {
                    let mut cursor = body.walk();
                    for child in body.named_children(&mut cursor) {
                        collect_ast_chunk_spans(language, source, child, Some(name), out);
                    }
                    return;
                }
            }
            _ => {}
        },
        "python" => match kind {
            "decorated_definition" => {
                let mut cursor = node.walk();
                for child in node.named_children(&mut cursor) {
                    if matches!(child.kind(), "function_definition" | "class_definition") {
                        let name = child
                            .child_by_field_name("name")
                            .map(|n| node_text(n, source))
                            .unwrap_or("");
                        let sym_kind = if child.kind() == "class_definition" {
                            "class"
                        } else if container.is_some() {
                            "method"
                        } else {
                            "function"
                        };
                        out.push((
                            qualified_name(container, name),
                            Some(sym_kind.to_string()),
                            start_row,
                            end_row,
                        ));
                        return;
                    }
                }
            }
            "class_definition" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                let qname = qualified_name(container, name);
                let line_span = end_row.saturating_sub(start_row) + 1;
                if line_span <= MAX_CHUNK_LINES {
                    out.push((qname, Some("class".to_string()), start_row, end_row));
                    return;
                }
                if let Some(body) = node.child_by_field_name("body") {
                    let before = out.len();
                    let mut cursor = body.walk();
                    for child in body.named_children(&mut cursor) {
                        collect_ast_chunk_spans(language, source, child, qname.as_deref(), out);
                    }
                    if out.len() > before {
                        return;
                    }
                }
                out.push((qname, Some("class".to_string()), start_row, end_row));
                return;
            }
            "function_definition" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                let sym_kind = if container.is_some() {
                    "method"
                } else {
                    "function"
                };
                out.push((
                    qualified_name(container, name),
                    Some(sym_kind.to_string()),
                    start_row,
                    end_row,
                ));
                return;
            }
            _ => {}
        },
        "java" => match kind {
            "class_declaration"
            | "interface_declaration"
            | "enum_declaration"
            | "record_declaration" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                let qname = qualified_name(container, name);
                let line_span = end_row.saturating_sub(start_row) + 1;
                if line_span <= MAX_CHUNK_LINES {
                    out.push((
                        qname,
                        Some(kind.trim_end_matches("_declaration").to_string()),
                        start_row,
                        end_row,
                    ));
                    return;
                }
                if let Some(body) = node.child_by_field_name("body") {
                    let before = out.len();
                    let mut cursor = body.walk();
                    for child in body.named_children(&mut cursor) {
                        collect_ast_chunk_spans(language, source, child, qname.as_deref(), out);
                    }
                    if out.len() > before {
                        return;
                    }
                }
                out.push((
                    qname,
                    Some(kind.trim_end_matches("_declaration").to_string()),
                    start_row,
                    end_row,
                ));
                return;
            }
            "method_declaration" | "constructor_declaration" => {
                let name = node
                    .child_by_field_name("name")
                    .map(|n| node_text(n, source))
                    .unwrap_or("");
                out.push((
                    qualified_name(container, name),
                    Some("method".to_string()),
                    start_row,
                    end_row,
                ));
                return;
            }
            _ => {}
        },
        _ => {}
    }

    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect_ast_chunk_spans(language, source, child, container, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_treesitter_chunks_for_typescript_and_rust() {
        let ts = "import { helper } from './helper';\n\
import { cfg } from './cfg';\n\n\
export function calculateTax(amount: number): number {\n\
  return amount * 0.19;\n\
}\n\n\
export class InvoiceService {\n\
  total(items: number[]): number {\n\
    return items.reduce((a, b) => a + b, 0);\n\
  }\n\
}\n";
        let chunks = extract_code_chunks("src/invoice.ts", "typescript", ts);
        assert!(chunks.iter().any(|c| {
            c.symbol_name.as_deref() == Some("calculateTax")
                && c.symbol_kind.as_deref() == Some("function")
                && c.content.contains("amount * 0.19")
        }));
        assert!(chunks.iter().any(|c| {
            c.symbol_name.as_deref() == Some("InvoiceService")
                && c.symbol_kind.as_deref() == Some("class")
        }));

        let rs = "pub struct BillingEngine {\n    rate: f64,\n}\n\n\
pub fn compute_discount(price: f64) -> f64 {\n    price * 0.1\n}\n";
        let rs_chunks = extract_code_chunks("src/billing.rs", "rust", rs);
        assert!(
            rs_chunks
                .iter()
                .any(|c| c.symbol_name.as_deref() == Some("BillingEngine"))
        );
        assert!(
            rs_chunks
                .iter()
                .any(|c| c.symbol_name.as_deref() == Some("compute_discount"))
        );
    }

    #[test]
    fn falls_back_to_line_windows_for_unsupported_language() {
        let mut text = String::new();
        for i in 1..=130 {
            text.push_str(&format!("line_{i} = value_{i}\n"));
        }
        let chunks = extract_code_chunks("config/app.toml", "toml", &text);
        assert!(chunks.len() >= 2);
        assert_eq!(chunks[0].start_line, 1);
        assert_eq!(chunks[0].end_line, 60);
    }
}
