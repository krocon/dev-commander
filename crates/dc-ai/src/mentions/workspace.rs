use super::helpers::{build_sanitized_text_item, require_workspace, to_workspace_rel};
use super::{MentionHostSnapshot, ResolveMentionRequest, next_mention_id};
use crate::agent::AiIgnoreRules;
use crate::models::{ContextItem, ContextItemKind};
use dc_core::{
    DcError, DcErrorCode, DcResult, resolve_confined_path, resolve_confined_relative_path,
};
use dc_index::WorkspaceIndexStore;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn resolve_file_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let ws = require_workspace(workspace_root)?;
    let raw_target = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "@file requires a file path"))?;

    let confined = resolve_confined_path(ws, Path::new(raw_target))?;
    let rel = to_workspace_rel(Some(ws), &confined.to_string_lossy());
    if ignore.is_ignored(&rel) {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            format!("File '{rel}' is excluded by .dcaiignore/.aiignore and cannot be attached."),
            &confined,
        ));
    }

    // Prefer live (potentially unsaved) editor buffer when open; otherwise read from disk.
    let (raw_text, from_buffer) = if let Some(tab) = host
        .open_tabs
        .iter()
        .find(|t| to_workspace_rel(Some(ws), &t.path) == rel)
    {
        (tab.content.clone(), true)
    } else {
        if !confined.is_file() {
            return Err(DcError::with_path(
                DcErrorCode::NotFound,
                format!("File not found: {rel}"),
                &confined,
            ));
        }
        let bytes = fs::read(&confined).map_err(|err| DcError::from_io(err, &confined))?;
        if bytes.iter().take(2048).any(|&b| b == 0) {
            return Err(DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("Cannot attach binary file '{rel}' as text; use @image for images."),
                &confined,
            ));
        }
        let text = String::from_utf8(bytes).map_err(|_| {
            DcError::with_path(
                DcErrorCode::InvalidInput,
                format!("File '{rel}' is not valid UTF-8 text"),
                &confined,
            )
        })?;
        (text, false)
    };

    let file_name = rel.rsplit('/').next().unwrap_or(&rel);
    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@file:{file_name}"));
    let header = if from_buffer {
        format!("// File: {rel} (live editor buffer)\n")
    } else {
        format!("// File: {rel}\n")
    };
    let payload = format!("{header}{raw_text}");
    Ok(build_sanitized_text_item(
        next_mention_id("file"),
        ContextItemKind::OpenFile,
        label,
        Some(rel),
        &payload,
        max_bytes,
    ))
}

pub(super) fn resolve_folder_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let ws = require_workspace(workspace_root)?;
    let raw_target = req.target.as_deref().map(str::trim).unwrap_or(".");
    let confined = if raw_target.is_empty() || raw_target == "." {
        ws.to_path_buf()
    } else {
        resolve_confined_path(ws, Path::new(raw_target))?
    };
    if !confined.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            format!("Folder does not exist: {raw_target}"),
            &confined,
        ));
    }
    let rel_dir = to_workspace_rel(Some(ws), &confined.to_string_lossy());
    if !rel_dir.is_empty() && ignore.is_ignored(&rel_dir) {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            format!("Folder '{rel_dir}' is excluded by .dcaiignore/.aiignore."),
            &confined,
        ));
    }

    let mut listed = Vec::new();
    let mut ignored_count = 0usize;
    let mut stack = vec![confined.clone()];
    while let Some(dir) = stack.pop() {
        if listed.len() >= 200 {
            break;
        }
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        let mut subdirs = Vec::new();
        for child in children {
            let name = child.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if matches!(
                name,
                ".git" | "node_modules" | "target" | "dist" | ".angular"
            ) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&child) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            let rel = to_workspace_rel(Some(ws), &child.to_string_lossy());
            if ignore.is_ignored(&rel) {
                ignored_count += 1;
                continue;
            }
            if meta.is_dir() {
                subdirs.push(child);
            } else if meta.is_file() {
                listed.push((rel, child, meta.len()));
                if listed.len() >= 200 {
                    break;
                }
            }
        }
        for sub in subdirs.into_iter().rev() {
            stack.push(sub);
        }
    }

    let display_dir = if rel_dir.is_empty() { "." } else { &rel_dir };
    let mut out = format!(
        "Folder: {display_dir}\nFiles ({}, {} excluded by .dcaiignore):\n",
        listed.len(),
        ignored_count
    );
    for (rel, _, size) in &listed {
        out.push_str(&format!("- {rel} ({size} B)\n"));
    }
    // Include bounded snippets of the first few small text files for real folder context.
    let mut previewed = 0usize;
    for (rel, abs, size) in &listed {
        if previewed >= 8 || out.len() >= max_bytes {
            break;
        }
        if *size > 64 * 1024 {
            continue;
        }
        if let Ok(bytes) = fs::read(abs)
            && !bytes.iter().take(1024).any(|&b| b == 0)
            && let Ok(text) = String::from_utf8(bytes)
        {
            let head: String = text.lines().take(30).collect::<Vec<_>>().join("\n");
            out.push_str(&format!("\n--- {rel} ---\n{head}\n"));
            previewed += 1;
        }
    }

    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@folder:{display_dir}"));
    Ok(build_sanitized_text_item(
        next_mention_id("folder"),
        ContextItemKind::Folder,
        label,
        Some(display_dir.to_string()),
        &out,
        max_bytes,
    ))
}

pub(super) fn resolve_symbol_mention(
    workspace_root: Option<&Path>,
    index_db_path: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let ws = require_workspace(workspace_root)?;
    let raw = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| DcError::new(DcErrorCode::InvalidInput, "@symbol requires a symbol name"))?;

    // Accept either `rel_path::symbol_name::line` (from picker) or plain symbol name query.
    let (rel_path, sym_name, line_no) = if raw.contains("::") {
        let parts: Vec<&str> = raw.split("::").collect();
        let p = parts.first().copied().unwrap_or("");
        let n = parts.get(1).copied().unwrap_or(raw);
        let l = parts
            .get(2)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1);
        (p.to_string(), n.to_string(), l)
    } else if let Some(db) = index_db_path
        && db.is_file()
    {
        let store = WorkspaceIndexStore::open(db)?;
        let hits = store.search_symbols(raw, 20)?;
        let hit = hits
            .into_iter()
            .find(|h| !ignore.is_ignored(&h.rel_path))
            .ok_or_else(|| {
                DcError::new(
                    DcErrorCode::NotFound,
                    format!("No non-ignored symbol matching '{raw}' found in workspace index"),
                )
            })?;
        (hit.rel_path, hit.name, hit.line)
    } else {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            format!("Workspace index not initialized; cannot resolve symbol '{raw}'"),
        ));
    };

    if ignore.is_ignored(&rel_path) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Symbol '{sym_name}' resides in .dcaiignore-excluded file '{rel_path}'"),
        ));
    }

    let confined = resolve_confined_relative_path(ws, Path::new(&rel_path))?;
    let source = if let Some(tab) = host
        .open_tabs
        .iter()
        .find(|t| to_workspace_rel(Some(ws), &t.path) == rel_path)
    {
        tab.content.clone()
    } else {
        fs::read_to_string(&confined).map_err(|err| DcError::from_io(err, &confined))?
    };

    let lines: Vec<&str> = source.lines().collect();
    let start_idx = (line_no as usize).saturating_sub(3);
    let end_idx = ((line_no as usize) + 60).min(lines.len());
    let slice = if start_idx < end_idx {
        lines[start_idx..end_idx]
            .iter()
            .enumerate()
            .map(|(off, l)| format!("{:>4} | {l}", start_idx + off + 1))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };

    let payload = format!("// Symbol: {sym_name} ({rel_path}:{line_no})\n{slice}");
    let label = req
        .label
        .clone()
        .unwrap_or_else(|| format!("@symbol:{sym_name}"));
    Ok(build_sanitized_text_item(
        next_mention_id("symbol"),
        ContextItemKind::Symbol,
        label,
        Some(format!("{rel_path}:{line_no}")),
        &payload,
        max_bytes,
    ))
}

pub(super) fn resolve_selection_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    req: &ResolveMentionRequest,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    let (sel_path, range_label, text) = if let Some(sel) = &host.active_selection
        && !sel.text.trim().is_empty()
    {
        let rel = sel
            .path
            .as_deref()
            .map(|p| to_workspace_rel(workspace_root, p));
        (
            rel,
            format!("L{}-L{}", sel.start_line, sel.end_line),
            sel.text.clone(),
        )
    } else if let Some(inline) = req
        .inline_payload
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        let rel = req
            .target
            .as_deref()
            .map(|p| to_workspace_rel(workspace_root, p));
        (rel, "selection".to_string(), inline.to_string())
    } else {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "No active editor selection found to attach for @selection",
        ));
    };

    if let Some(ref rel) = sel_path
        && ignore.is_ignored(rel)
    {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("Selection is in .dcaiignore-excluded file '{rel}'"),
        ));
    }

    let label = req.label.clone().unwrap_or_else(|| {
        match sel_path.as_deref().and_then(|p| p.rsplit('/').next()) {
            Some(fname) => format!("@selection:{fname}:{range_label}"),
            None => format!("@selection:{range_label}"),
        }
    });
    let header = match &sel_path {
        Some(p) => format!("// Selection in {p} ({range_label})\n"),
        None => format!("// Active Selection ({range_label})\n"),
    };
    Ok(build_sanitized_text_item(
        next_mention_id("selection"),
        ContextItemKind::Selection,
        label,
        sel_path,
        &format!("{header}{text}"),
        max_bytes,
    ))
}

pub(super) fn resolve_open_tabs_mention(
    workspace_root: Option<&Path>,
    ignore: &AiIgnoreRules,
    host: &MentionHostSnapshot,
    max_bytes: usize,
) -> DcResult<ContextItem> {
    if host.open_tabs.is_empty() {
        return Err(DcError::new(
            DcErrorCode::NotFound,
            "No open editor tabs available to attach for @open-tabs",
        ));
    }
    let mut parts = Vec::new();
    let mut ignored_count = 0usize;
    for tab in &host.open_tabs {
        let rel = to_workspace_rel(workspace_root, &tab.path);
        if ignore.is_ignored(&rel) {
            ignored_count += 1;
            continue;
        }
        let dirty_tag = if tab.dirty { " [unsaved]" } else { "" };
        parts.push(format!("=== {rel}{dirty_tag} ===\n{}", tab.content));
    }
    if parts.is_empty() {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!("All open tabs ({ignored_count}) are excluded by .dcaiignore/.aiignore."),
        ));
    }
    let header = if ignored_count > 0 {
        format!(
            "Open Tabs ({} included, {} excluded by .dcaiignore):\n\n",
            parts.len(),
            ignored_count
        )
    } else {
        format!("Open Tabs ({}):\n\n", parts.len())
    };
    let payload = format!("{header}{}", parts.join("\n\n"));
    Ok(build_sanitized_text_item(
        next_mention_id("open-tabs"),
        ContextItemKind::OpenTabs,
        format!("@open-tabs ({})", parts.len()),
        None,
        &payload,
        max_bytes,
    ))
}
