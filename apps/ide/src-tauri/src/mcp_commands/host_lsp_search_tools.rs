use super::host::{
    IdeMcpHostImpl, ensure_not_ai_ignored, load_ai_ignore, paths_match, rel_display_path,
};
use super::join_err;
use crate::acp_commands::reload_open_buffers_for_path;
use crate::commands::app_config_dir;
use dc_core::{
    DcError, DcErrorCode, DcResult, atomic_write_bytes, load_run_configurations,
    resolve_confined_path, scan_workspace_packages,
};
use dc_editor_core::extract_structure_outline;
use dc_index::WorkspaceIndexStore;
use dc_lsp::{
    LocationQueryKind, LspDocumentChangeStep, LspPosition, apply_editor_text_edits,
    effective_ordered_steps, file_uri_to_path,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

impl IdeMcpHostImpl {
    pub(super) async fn tool_get_diagnostics(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let rules = load_ai_ignore(&ws_root);
        let req_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let mut diagnostics = if let Some(rel) = req_path {
            let confined = self.resolve_confined_allowed(&ws_root, rel)?;
            let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
            let mut diags = self.lsp.diagnostics_for_uri(&uri);
            if diags.is_empty()
                && let Ok(pulled) = self.lsp.pull_document_diagnostics(&uri, lang).await
            {
                diags = pulled.diagnostics;
            }
            diags
        } else {
            let root_canon = dc_core::canonicalize(&ws_root).unwrap_or_else(|_| ws_root.clone());
            self.lsp
                .all_diagnostics()
                .into_iter()
                .filter(|d| {
                    file_uri_to_path(&d.uri).is_some_and(|p| {
                        let canon = dc_core::canonicalize(&p).unwrap_or(p);
                        if !canon.starts_with(&root_canon) {
                            return false;
                        }
                        let rel = rel_display_path(&ws_root, &canon);
                        !rules.is_ignored(&rel)
                    })
                })
                .collect()
        };

        diagnostics.sort_by(|a, b| {
            a.uri
                .cmp(&b.uri)
                .then_with(|| a.range.start.line.cmp(&b.range.start.line))
                .then_with(|| a.range.start.column.cmp(&b.range.start.column))
        });

        let items: Vec<Value> = diagnostics
            .iter()
            .take(200)
            .map(|d| {
                let path_str = file_uri_to_path(&d.uri)
                    .map(|p| rel_display_path(&ws_root, &p))
                    .unwrap_or_else(|| d.uri.clone());
                json!({
                    "path": path_str,
                    "line": d.range.start.line,
                    "column": d.range.start.column,
                    "endLine": d.range.end.line,
                    "endColumn": d.range.end.column,
                    "severity": format!("{:?}", d.severity),
                    "code": d.code,
                    "source": d.source,
                    "message": d.message,
                })
            })
            .collect();

        Ok(json!({
            "total": diagnostics.len(),
            "diagnostics": items,
        }))
    }

    pub(super) async fn tool_go_to_definition(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let (confined, line, column) = self.parse_location_args(&ws_root, arguments)?;
        let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
        let locs = self
            .lsp
            .merged_locations(
                &uri,
                lang,
                LocationQueryKind::Definition,
                LspPosition { line, column },
            )
            .await?;
        let rules = load_ai_ignore(&ws_root);
        let items: Vec<Value> = locs
            .into_iter()
            .filter_map(|loc| {
                let p = file_uri_to_path(&loc.uri)?;
                let rel = rel_display_path(&ws_root, &p);
                if rules.is_ignored(&rel) {
                    return None;
                }
                Some(json!({
                    "path": rel,
                    "line": loc.range.start.line,
                    "column": loc.range.start.column,
                }))
            })
            .collect();
        Ok(json!({ "definitions": items }))
    }

    pub(super) async fn tool_find_references(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let (confined, line, column) = self.parse_location_args(&ws_root, arguments)?;
        let include_declaration = arguments
            .get("includeDeclaration")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
        let locs = self
            .lsp
            .merged_locations(
                &uri,
                lang,
                LocationQueryKind::References {
                    include_declaration,
                },
                LspPosition { line, column },
            )
            .await?;
        let rules = load_ai_ignore(&ws_root);
        let items: Vec<Value> = locs
            .into_iter()
            .filter_map(|loc| {
                let p = file_uri_to_path(&loc.uri)?;
                let rel = rel_display_path(&ws_root, &p);
                if rules.is_ignored(&rel) {
                    return None;
                }
                Some(json!({
                    "path": rel,
                    "line": loc.range.start.line,
                    "column": loc.range.start.column,
                }))
            })
            .collect();
        Ok(json!({ "references": items }))
    }

    pub(super) async fn tool_get_symbols(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let req_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty());

        if let Some(p_str) = req_path {
            let confined = self.resolve_confined_allowed(&ws_root, p_str)?;
            let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
            if let Ok(doc_syms) = self.lsp.document_symbols(&uri, lang).await
                && !doc_syms.is_empty()
            {
                return Ok(json!({
                    "path": rel_display_path(&ws_root, &confined),
                    "source": "lsp",
                    "symbols": doc_syms,
                }));
            }
            // Fallback to Tree-sitter outline directly on the live buffer/file
            let open_info = self
                .editors
                .snapshot_handles()
                .into_iter()
                .find_map(|(_, h)| {
                    let s = h.lock().ok()?;
                    s.document()
                        .path()
                        .is_some_and(|p| paths_match(p, &confined))
                        .then(|| (s.text(), s.language()))
                });
            let (text, editor_lang) = if let Some(pair) = open_info {
                pair
            } else {
                let p_owned = confined.clone();
                let content =
                    tokio::task::spawn_blocking(move || std::fs::read_to_string(&p_owned))
                        .await
                        .map_err(join_err)?
                        .map_err(|e| DcError::from_io(e, &confined))?;
                let lang_id = dc_editor_core::LanguageId::from_path(&confined);
                (content, lang_id)
            };
            let outline = extract_structure_outline(&text, editor_lang);
            return Ok(json!({
                "path": rel_display_path(&ws_root, &confined),
                "source": "treesitter",
                "symbols": outline,
            }));
        }

        let q = query.unwrap_or("").to_string();
        let rules = load_ai_ignore(&ws_root);
        let lsp_syms: Vec<_> = self
            .lsp
            .merged_workspace_symbols(&q)
            .await
            .unwrap_or_default()
            .into_iter()
            .filter(|sym| {
                let Some(path) = file_uri_to_path(&sym.location.uri) else {
                    return false;
                };
                if resolve_confined_path(&ws_root, &path).is_err() {
                    return false;
                }
                let rel = rel_display_path(&ws_root, &path);
                !rules.is_ignored(&rel)
            })
            .collect();
        if !lsp_syms.is_empty() {
            return Ok(json!({ "source": "lsp", "symbols": lsp_syms }));
        }

        let cfg_dir = app_config_dir();
        let ws_clone = ws_root.clone();
        let indexed = tokio::task::spawn_blocking(move || {
            let db_path =
                crate::indexer_arch_commands::workspace_index_db_path(&cfg_dir, &ws_clone);
            let store = WorkspaceIndexStore::open(&db_path)?;
            store.search_symbols(&q, 50)
        })
        .await
        .map_err(join_err)??;
        let filtered: Vec<_> = indexed
            .into_iter()
            .filter(|s| !rules.is_ignored(&s.rel_path))
            .collect();
        Ok(json!({ "source": "index", "symbols": filtered }))
    }

    pub(super) async fn tool_get_hover(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let (confined, line, column) = self.parse_location_args(&ws_root, arguments)?;
        let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
        let hover = self
            .lsp
            .merged_hover(&uri, lang, LspPosition { line, column })
            .await?;
        Ok(json!({
            "path": rel_display_path(&ws_root, &confined),
            "line": line,
            "column": column,
            "hover": hover,
        }))
    }

    pub(super) async fn tool_search_workspace(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'query'"))?
            .to_string();
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(30)
            .clamp(1, 100) as usize;

        let cfg_dir = app_config_dir();
        let ws_clone = ws_root.clone();
        let (fts_hits, sym_hits) = tokio::task::spawn_blocking(move || -> DcResult<_> {
            let db_path =
                crate::indexer_arch_commands::workspace_index_db_path(&cfg_dir, &ws_clone);
            let mut store = WorkspaceIndexStore::open(&db_path)?;
            if store.stats().map(|s| s.indexed_files).unwrap_or(0) == 0 {
                let _ = store.index_workspace(&ws_clone, None);
            }
            let fts = store.search_fulltext(&query, limit).unwrap_or_default();
            let syms = store.search_symbols(&query, limit).unwrap_or_default();
            Ok((fts, syms))
        })
        .await
        .map_err(join_err)??;

        let rules = load_ai_ignore(&ws_root);
        let fts_filtered: Vec<_> = fts_hits
            .into_iter()
            .filter(|h| !rules.is_ignored(&h.rel_path))
            .collect();
        let sym_filtered: Vec<_> = sym_hits
            .into_iter()
            .filter(|s| !rules.is_ignored(&s.rel_path))
            .collect();
        Ok(json!({
            "fulltextHits": fts_filtered,
            "symbolHits": sym_filtered,
        }))
    }

    pub(super) async fn tool_codebase_search(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let query = arguments
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'query'"))?
            .to_string();
        let limit = arguments
            .get("limit")
            .and_then(Value::as_u64)
            .unwrap_or(10)
            .clamp(1, 30) as usize;
        let path_prefix = arguments
            .get("pathPrefix")
            .or_else(|| arguments.get("path_prefix"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
        let context_files: Vec<String> = arguments
            .get("contextFiles")
            .or_else(|| arguments.get("context_files"))
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default();

        let cfg_dir = app_config_dir();
        let ws_init = ws_root.clone();
        let secret_store = Arc::clone(&self.secret_store);
        let (db_path, embed_cfg, embed_api_key, rules) =
            tokio::task::spawn_blocking(move || -> DcResult<_> {
                let db = crate::indexer_arch_commands::workspace_index_db_path(&cfg_dir, &ws_init);
                let mut store = WorkspaceIndexStore::open(&db)?;
                if store.stats().map(|s| s.indexed_files).unwrap_or(0) == 0 {
                    let _ = store.index_workspace(&ws_init, None);
                }
                let trusted = crate::trust::is_workspace_trusted(&ws_init);
                let (embed_cfg, embed_api_key) =
                    crate::context_commands::load_effective_embedding_runtime_sync(
                        &cfg_dir,
                        trusted,
                        secret_store.as_ref(),
                    );
                let rules = load_ai_ignore(&ws_init);
                Ok((db, embed_cfg, embed_api_key, rules))
            })
            .await
            .map_err(join_err)??;

        let mut res = dc_index::hybrid_search_async(
            &db_path,
            &query,
            &embed_cfg,
            embed_api_key.as_deref(),
            dc_index::HybridSearchOptions {
                limit,
                context_files,
                path_prefix,
            },
            move |rel| rules.is_ignored(rel),
        )
        .await?;
        for hit in &mut res.hits {
            let (clean, _) = dc_ai::redact_agent_secrets(&hit.snippet);
            hit.snippet = clean;
        }
        serde_json::to_value(&res).map_err(|err| {
            DcError::new(
                DcErrorCode::Internal,
                format!("Failed to serialize codebase_search result: {err}"),
            )
        })
    }

    pub(super) async fn tool_list_run_configs(&self) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let ws_clone = ws_root.clone();
        let (configs, packages) = tokio::task::spawn_blocking(move || -> DcResult<_> {
            let run_cfgs = load_run_configurations(&ws_clone).unwrap_or_default();
            let pkgs = scan_workspace_packages(&ws_clone).ok();
            Ok((run_cfgs, pkgs))
        })
        .await
        .map_err(join_err)??;
        Ok(json!({
            "runConfigurations": configs,
            "workspacePackages": packages,
        }))
    }

    pub(super) async fn tool_rename_symbol(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let (confined, line, column) = self.parse_location_args(&ws_root, arguments)?;
        let new_name = arguments
            .get("newName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'newName'"))?;

        let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
        let Some(ws_edit) = self
            .lsp
            .rename(&uri, lang, LspPosition { line, column }, new_name)
            .await?
        else {
            return Ok(json!({ "renamed": false, "filesChanged": [] }));
        };

        let steps = effective_ordered_steps(&ws_edit);
        let mut updated_files: BTreeMap<PathBuf, String> = BTreeMap::new();
        for step in steps {
            if let LspDocumentChangeStep::TextEdits {
                uri: edit_uri,
                edits,
            } = step
            {
                let Some(target) = file_uri_to_path(&edit_uri) else {
                    continue;
                };
                let confined_target = resolve_confined_path(&ws_root, &target)?;
                ensure_not_ai_ignored(&ws_root, &confined_target)?;
                let current = if let Some(existing) = updated_files.get(&confined_target) {
                    existing.clone()
                } else if let Some(rope) = self.lsp.ropes().get_open(&edit_uri) {
                    rope.to_string()
                } else {
                    let read_path = confined_target.clone();
                    tokio::task::spawn_blocking(move || std::fs::read_to_string(&read_path).ok())
                        .await
                        .map_err(join_err)?
                        .unwrap_or_default()
                };
                let next = apply_editor_text_edits(&current, &edits);
                updated_files.insert(confined_target, next);
            }
        }

        let mut changed_rel = Vec::new();
        for (abs_path, new_content) in updated_files {
            let p_write = abs_path.clone();
            let bytes = new_content.as_bytes().to_vec();
            tokio::task::spawn_blocking(move || atomic_write_bytes(&p_write, &bytes))
                .await
                .map_err(join_err)??;
            reload_open_buffers_for_path(&self.editors, &self.lsp, &abs_path, Some(&new_content));
            changed_rel.push(rel_display_path(&ws_root, &abs_path));
        }

        Ok(json!({
            "renamed": true,
            "newName": new_name,
            "filesChanged": changed_rel,
        }))
    }

    pub(super) async fn tool_format_document(&self, arguments: &Value) -> DcResult<Value> {
        let ws_root = self.require_workspace()?;
        let raw_path = arguments
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "Missing required 'path'"))?;
        let confined = self.resolve_confined_allowed(&ws_root, raw_path)?;
        let (uri, lang) = self.sync_abs_path_to_lsp(&confined);
        let lang_id = lang.unwrap_or("plaintext");
        let edits = self.lsp.formatted_edits(&uri, lang_id, 2, true).await?;
        if edits.is_empty() {
            return Ok(json!({
                "path": rel_display_path(&ws_root, &confined),
                "formatted": false,
                "editsApplied": 0,
            }));
        }
        let current = if let Some(rope) = self.lsp.ropes().get_open(&uri) {
            rope.to_string()
        } else {
            let read_path = confined.clone();
            tokio::task::spawn_blocking(move || std::fs::read_to_string(&read_path).ok())
                .await
                .map_err(join_err)?
                .unwrap_or_default()
        };
        let next = apply_editor_text_edits(&current, &edits);
        let p_write = confined.clone();
        let bytes = next.as_bytes().to_vec();
        tokio::task::spawn_blocking(move || atomic_write_bytes(&p_write, &bytes))
            .await
            .map_err(join_err)??;
        reload_open_buffers_for_path(&self.editors, &self.lsp, &confined, Some(&next));
        Ok(json!({
            "path": rel_display_path(&ws_root, &confined),
            "formatted": true,
            "editsApplied": edits.len(),
        }))
    }
}
