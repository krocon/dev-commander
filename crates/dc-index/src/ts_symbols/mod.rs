//! Tree-sitter AST-based symbol extraction (`crates/dc-index`).
//!
//! Uses compiled-in native Tree-sitter walkers for the 7 core native languages and
//! generically extracts symbols via the loaded language pack's `outline.scm` query
//! for all 19 bundled WASM language packs and any `dc-ext` installed language packs.

mod rust_py_sql_css;
mod ts_java;

#[cfg(test)]
mod tests;

use crate::models::IndexedSymbol;
use rust_py_sql_css::{walk_css, walk_python, walk_rust, walk_sql};
use std::path::Path;
use tree_sitter::{Language, Node, Parser};
use ts_java::{walk_java, walk_ts_js};

const MAX_SIGNATURE_CHARS: usize = 160;

/// Extracts AST-accurate symbols from an already-parsed native Tree-sitter tree.
pub(crate) fn extract_symbols_from_native_tree(
    rel_path: &str,
    language: &str,
    text: &str,
    tree: &tree_sitter::Tree,
) -> Option<Vec<IndexedSymbol>> {
    let root = tree.root_node();
    let mut symbols = Vec::new();
    match language {
        "typescript" | "javascript" => walk_ts_js(rel_path, text, root, None, false, &mut symbols),
        "java" => walk_java(rel_path, text, root, None, &mut symbols),
        "rust" => walk_rust(rel_path, text, root, None, &mut symbols),
        "python" => walk_python(rel_path, text, root, None, &mut symbols),
        "sql" => walk_sql(rel_path, text, root, &mut symbols),
        "css" | "scss" => walk_css(rel_path, text, root, &mut symbols),
        _ => return None,
    }
    Some(symbols)
}

/// Extracts AST-accurate symbols using `tree-sitter` grammars (native walkers for core
/// languages, generic `outline.scm` query extraction for all WASM & extension language packs).
pub fn extract_symbols_treesitter(
    rel_path: &str,
    language: &str,
    text: &str,
) -> Option<Vec<IndexedSymbol>> {
    if let Some(ts_lang) = resolve_language(rel_path, language) {
        let mut parser = Parser::new();
        parser.set_language(&ts_lang).ok()?;
        let tree = parser.parse(text, None)?;
        return extract_symbols_from_native_tree(rel_path, language, text, &tree);
    }

    // Generic language-pack outline.scm extraction (covers all 19 WASM packs + dc-ext packs).
    let pack_id = resolve_pack_id(rel_path, language)?;
    let outline_symbols = dc_editor_core::extract_outline_symbols_for_pack(&pack_id, text)?;
    let symbols = outline_symbols
        .into_iter()
        .map(|sym| {
            let exported = is_pack_symbol_exported(&pack_id, &sym.name, &sym.signature);
            IndexedSymbol {
                rel_path: rel_path.to_owned(),
                name: sym.name,
                kind: sym.kind,
                container: None,
                signature: sym.signature,
                line: u32::try_from(sym.start_line).unwrap_or(u32::MAX),
                column: u32::try_from(sym.start_col + 1).unwrap_or(u32::MAX),
                exported,
            }
        })
        .collect();
    Some(symbols)
}

fn resolve_pack_id(rel_path: &str, language: &str) -> Option<String> {
    if let Some(detected) =
        dc_editor_core::detect_language_pack_id_for_path(Some(Path::new(rel_path)), None)
    {
        return Some(detected);
    }
    let lower = language.to_ascii_lowercase();
    let normalized = match lower.as_str() {
        "shell" | "sh" | "zsh" => "bash",
        "c_sharp" | "cs" => "csharp",
        "c++" | "cxx" => "cpp",
        "terraform" | "tf" => "hcl",
        "proto" => "protobuf",
        "gql" => "graphql",
        "yml" => "yaml",
        other => other,
    };
    if normalized.is_empty() || normalized == "text" || normalized == "plaintext" {
        None
    } else {
        Some(normalized.to_owned())
    }
}

fn is_pack_symbol_exported(pack_id: &str, name: &str, signature: &str) -> bool {
    match pack_id {
        "go" => name.chars().next().is_some_and(char::is_uppercase),
        "zig" | "kotlin" | "swift" | "csharp" | "php" => {
            signature.starts_with("pub ")
                || signature.starts_with("public ")
                || !signature.starts_with("private ")
        }
        _ => true,
    }
}

fn resolve_language(rel_path: &str, language: &str) -> Option<Language> {
    match language {
        "typescript" => {
            if rel_path.ends_with(".tsx") {
                Some(tree_sitter_typescript::LANGUAGE_TSX.into())
            } else {
                Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
            }
        }
        "javascript" => Some(tree_sitter_javascript::LANGUAGE.into()),
        "java" => Some(tree_sitter_java::LANGUAGE.into()),
        "rust" => Some(tree_sitter_rust::LANGUAGE.into()),
        "python" => Some(tree_sitter_python::LANGUAGE.into()),
        "sql" => Some(tree_sitter_sequel::LANGUAGE.into()),
        "css" | "scss" => Some(tree_sitter_css::LANGUAGE.into()),
        _ => None,
    }
}

pub(super) fn node_text<'a>(node: Node<'_>, source: &'a str) -> &'a str {
    source.get(node.byte_range()).unwrap_or("")
}

fn node_signature(node: Node<'_>, source: &str) -> String {
    let raw = node_text(node, source);
    let first_line = raw
        .split(['{', '\n'])
        .next()
        .unwrap_or(raw)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if first_line.chars().count() <= MAX_SIGNATURE_CHARS {
        first_line
    } else {
        let mut s: String = first_line.chars().take(MAX_SIGNATURE_CHARS - 3).collect();
        s.push_str("...");
        s
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn push_symbol(
    out: &mut Vec<IndexedSymbol>,
    rel_path: &str,
    name: &str,
    kind: &str,
    container: Option<&str>,
    node: Node<'_>,
    source: &str,
    exported: bool,
) {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return;
    }
    let pos = node.start_position();
    out.push(IndexedSymbol {
        rel_path: rel_path.to_string(),
        name: trimmed.to_string(),
        kind: kind.to_string(),
        container: container.map(ToOwned::to_owned),
        signature: node_signature(node, source),
        line: u32::try_from(pos.row + 1).unwrap_or(u32::MAX),
        column: u32::try_from(pos.column + 1).unwrap_or(u32::MAX),
        exported,
    });
}
