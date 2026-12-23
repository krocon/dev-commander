use super::{apply_workspace_edit_to_disk, lsp_apply_workspace_edit, lsp_preview_workspace_edit};
use crate::commands::BackendState;
use crate::remote_routing::infer_language_for_uri;
use dc_core::DcErrorCode;
use dc_lsp::{LspPosition, LspRange, LspTextEdit, LspWorkspaceEdit};
use std::collections::BTreeMap;
use tempfile::TempDir;

#[test]
fn applies_multifile_lsp_workspace_edit_with_scalar_offsets_resource_ops_and_trust_enforcement() {
    let dir = TempDir::new().expect("tempdir");
    let cfg_dir = dir.path().join("cfg");
    let ws = dir.path().join("workspace");
    std::fs::create_dir_all(&cfg_dir).expect("cfg dir");
    std::fs::create_dir_all(&ws).expect("ws dir");

    let file_a = ws.join("a.ts");
    let file_b = ws.join("b.ts");
    let file_created = ws.join("new_mod.ts");
    std::fs::write(&file_a, "const 🚀 = oldName();\nconst x = oldName();\n").expect("write a");
    std::fs::write(&file_b, "export function oldName() {}\n").expect("write b");

    let mut changes = BTreeMap::new();
    changes.insert(
        dc_lsp::path_to_file_uri(&file_a),
        vec![
            // 1-based Unicode scalar columns: "const "(6) + '🚀'(1) + " = "(3) = 10 -> col 11..18
            LspTextEdit {
                range: LspRange::new(LspPosition::new(1, 11), LspPosition::new(1, 18)),
                new_text: "newName".to_owned(),
            },
            LspTextEdit {
                range: LspRange::new(LspPosition::new(2, 11), LspPosition::new(2, 18)),
                new_text: "newName".to_owned(),
            },
        ],
    );
    changes.insert(
        dc_lsp::path_to_file_uri(&file_b),
        vec![LspTextEdit {
            range: LspRange::new(LspPosition::new(1, 17), LspPosition::new(1, 24)),
            new_text: "newName".to_owned(),
        }],
    );
    let edit = LspWorkspaceEdit {
        changes,
        resource_operations: vec![dc_lsp::LspResourceOperation::CreateFile {
            uri: dc_lsp::path_to_file_uri(&file_created),
            overwrite: false,
            ignore_if_exists: false,
        }],
        ordered_operations: Vec::new(),
    };
    let _trust_guard = crate::trust::TestTrustDirGuard::new(&cfg_dir);

    // Untrusted workspace MUST fail
    let denied = apply_workspace_edit_to_disk(&ws, &edit).expect_err("untrusted edit must fail");
    assert_eq!(denied.code, DcErrorCode::PermissionDenied);
    assert!(!file_created.exists());

    // Trust workspace and apply
    dc_core::trust_folder(&cfg_dir, &ws).expect("trust folder");

    let modified =
        apply_workspace_edit_to_disk(&ws, &edit).expect("trusted multi-file rename succeeds");
    assert_eq!(modified.len(), 3);
    assert!(file_created.is_file());
    assert_eq!(
        std::fs::read_to_string(&file_a).expect("read a"),
        "const 🚀 = newName();\nconst x = newName();\n"
    );
    assert_eq!(
        std::fs::read_to_string(&file_b).expect("read b"),
        "export function newName() {}\n"
    );
}

#[tokio::test]
async fn dirty_open_buffer_workspace_edit_preserves_unsaved_edits_without_offset_corruption() {
    use tauri::Manager;

    let dir = TempDir::new().expect("tempdir");
    let cfg_dir = dir.path().join("cfg");
    let ws = dir.path().join("workspace");
    std::fs::create_dir_all(&cfg_dir).expect("cfg dir");
    std::fs::create_dir_all(&ws).expect("ws dir");

    let file_a = ws.join("a.ts");
    let file_b = ws.join("b.ts");
    let orig_disk_a = "const 🚀 = oldFn();\n";
    std::fs::write(&file_a, orig_disk_a).expect("write a.ts");
    std::fs::write(&file_b, "export function oldFn() {}\n").expect("write b.ts");

    let _trust_guard = crate::trust::TestTrustDirGuard::new(&cfg_dir);
    dc_core::trust_folder(&cfg_dir, &ws).expect("trust ws");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(ws.clone()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    // Open `a.ts` in EditorSession and make an UNSAVED edit that shifts line 1 down to line 2!
    let opened = crate::editor_commands::editor_open_file(
        file_a.to_string_lossy().into_owned(),
        None,
        None,
        state.clone(),
    )
    .await
    .expect("open a.ts");
    let _ = crate::editor_commands::editor_apply_edit(
        opened.id.clone(),
        crate::editor_commands::EditorEditRequest::ReplaceRange {
            start: dc_editor_core::EditorPosition::new(1, 1),
            end: dc_editor_core::EditorPosition::new(1, 1),
            text: "// unsaved draft 🚀\n".to_owned(),
        },
        None,
        state.clone(),
    )
    .await
    .expect("insert unsaved line");

    // Verify `a.ts` is dirty in memory while disk still has original 1-line content.
    {
        let handle = state.editors.get(&opened.id).expect("session");
        let sess = handle.lock().expect("lock editor");
        assert!(
            sess.is_dirty(),
            "buffer must be dirty before workspace edit"
        );
        assert_eq!(sess.text(), "// unsaved draft 🚀\nconst 🚀 = oldFn();\n");
    }
    assert_eq!(
        std::fs::read_to_string(&file_a).expect("disk a"),
        orig_disk_a
    );

    // LSP computes workspace edit against the LIVE dirty Rope (where `oldFn` is on LINE 2, cols 11..16).
    let mut changes = BTreeMap::new();
    changes.insert(
        dc_lsp::path_to_file_uri(&file_a),
        vec![LspTextEdit {
            range: LspRange::new(LspPosition::new(2, 11), LspPosition::new(2, 16)),
            new_text: "renamedFn".to_owned(),
        }],
    );
    changes.insert(
        dc_lsp::path_to_file_uri(&file_b),
        vec![LspTextEdit {
            range: LspRange::new(LspPosition::new(1, 17), LspPosition::new(1, 22)),
            new_text: "renamedFn".to_owned(),
        }],
    );
    let edit = LspWorkspaceEdit {
        changes,
        resource_operations: Vec::new(),
        ordered_operations: Vec::new(),
    };

    // Preview MUST read live dirty Rope (line 2) cleanly.
    let preview = lsp_preview_workspace_edit(
        ws.to_string_lossy().into_owned(),
        edit.clone(),
        Some("Rename oldFn".to_owned()),
        state.clone(),
    )
    .await
    .expect("preview on dirty buffer");
    assert_eq!(preview.file_edits.len(), 2);
    let preview_a = preview
        .file_edits
        .iter()
        .find(|f| f.path.ends_with("a.ts"))
        .expect("preview for a.ts");
    assert!(preview_a.after_snippet.contains("// unsaved draft 🚀"));
    assert!(preview_a.after_snippet.contains("const 🚀 = renamedFn();"));

    // Apply workspace edit: MUST edit open dirty buffer IN-MEMORY without data loss or offset corruption!
    let touched = lsp_apply_workspace_edit(ws.to_string_lossy().into_owned(), edit, state.clone())
        .await
        .expect("apply on dirty buffer");
    assert_eq!(touched.len(), 2);

    // 1. Open dirty buffer preserves BOTH unsaved edit and workspace edit at exact offsets!
    {
        let handle = state.editors.get(&opened.id).expect("session");
        let sess = handle.lock().expect("lock editor");
        assert!(sess.is_dirty(), "dirty buffer must remain dirty");
        assert_eq!(
            sess.text(),
            "// unsaved draft 🚀\nconst 🚀 = renamedFn();\n"
        );
    }
    // 2. Disk for dirty `a.ts` was NOT overwritten with unconfirmed unsaved changes!
    assert_eq!(
        std::fs::read_to_string(&file_a).expect("disk a"),
        orig_disk_a
    );
    // 3. Closed file `b.ts` WAS atomically written to disk!
    assert_eq!(
        std::fs::read_to_string(&file_b).expect("disk b"),
        "export function renamedFn() {}\n"
    );
    // 4. Undo reverts ONLY the workspace edit while keeping the user's unsaved draft!
    let _ = crate::editor_commands::editor_undo(opened.id.clone(), None, state.clone())
        .await
        .expect("undo workspace edit");
    {
        let handle = state.editors.get(&opened.id).expect("session");
        let sess = handle.lock().expect("lock editor");
        assert_eq!(sess.text(), "// unsaved draft 🚀\nconst 🚀 = oldFn();\n");
    }
}

#[tokio::test]
async fn save_as_switches_lsp_rope_from_old_uri_to_new_uri() {
    use tauri::Manager;

    let dir = TempDir::new().expect("tempdir");
    let cfg_dir = dir.path().join("cfg");
    let ws = dir.path().join("workspace");
    std::fs::create_dir_all(&cfg_dir).expect("cfg dir");
    std::fs::create_dir_all(&ws).expect("ws dir");

    let old_file = ws.join("old.ts");
    let new_file = ws.join("new.ts");
    std::fs::write(&old_file, "export const v = 1;\n").expect("write old.ts");

    let _trust_guard = crate::trust::TestTrustDirGuard::new(&cfg_dir);
    dc_core::trust_folder(&cfg_dir, &ws).expect("trust ws");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(ws.clone()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    let opened = crate::editor_commands::editor_open_file(
        old_file.to_string_lossy().into_owned(),
        None,
        None,
        state.clone(),
    )
    .await
    .expect("open old.ts");
    let old_uri = dc_lsp::path_to_file_uri(&old_file);
    let new_uri = dc_lsp::path_to_file_uri(&new_file);
    assert!(state.lsp.ropes().get_open(&old_uri).is_some());

    // Save As to `new.ts` -> must close `old_uri` and open `new_uri` in `state.lsp`.
    let saved = crate::editor_commands::editor_save_file(
        opened.id,
        Some(new_file.to_string_lossy().into_owned()),
        state.clone(),
    )
    .await
    .expect("save as new.ts");
    assert!(saved.path.as_deref().unwrap_or("").ends_with("new.ts"));
    assert!(
        state.lsp.ropes().get_open(&old_uri).is_none(),
        "old URI must be closed in LSP after Save As"
    );
    assert!(
        state.lsp.ropes().get_open(&new_uri).is_some(),
        "new URI must be opened in LSP after Save As"
    );
}

#[tokio::test]
async fn ordered_rename_then_text_edit_on_dirty_open_buffer_handles_non_canonical_paths() {
    use tauri::Manager;

    let dir = TempDir::new().expect("tempdir");
    let cfg_dir = dir.path().join("cfg");
    let ws = dir.path().join("workspace");
    std::fs::create_dir_all(&cfg_dir).expect("cfg dir");
    std::fs::create_dir_all(&ws).expect("ws dir");

    // On macOS, `TempDir` lives under `/var/folders/...` (a symlink to `/private/var/folders/...`).
    // Also test via an explicit symlink alias on every Unix OS so non-canonical vs canonical
    // matching is guaranteed exercised across macOS and Linux CI.
    #[cfg(unix)]
    let open_ws = {
        let link = dir.path().join("ws-symlink");
        std::os::unix::fs::symlink(&ws, &link).expect("create symlink");
        link
    };
    #[cfg(not(unix))]
    let open_ws = ws.clone();

    let file_a_non_canon = open_ws.join("a.ts");
    let file_b_non_canon = open_ws.join("b.ts");
    let file_a_canon = ws.join("a.ts");
    let file_b_canon = ws.join("b.ts");
    std::fs::write(&file_a_canon, "const 🚀 = oldFn();\n").expect("write a.ts");

    let _trust_guard = crate::trust::TestTrustDirGuard::new(&cfg_dir);
    dc_core::trust_folder(&cfg_dir, &ws).expect("trust ws");

    let app = tauri::test::mock_app();
    let backend = BackendState::default();
    backend.set_active_workspace_root(Some(ws.clone()));
    app.manage(backend);
    let state = app.state::<BackendState>();

    // Open `a.ts` via the non-canonical symlink path and make an UNSAVED edit shifting line 1 -> line 2.
    let opened = crate::editor_commands::editor_open_file(
        file_a_non_canon.to_string_lossy().into_owned(),
        None,
        None,
        state.clone(),
    )
    .await
    .expect("open non-canonical a.ts");
    let _ = crate::editor_commands::editor_apply_edit(
        opened.id.clone(),
        crate::editor_commands::EditorEditRequest::ReplaceRange {
            start: dc_editor_core::EditorPosition::new(1, 1),
            end: dc_editor_core::EditorPosition::new(1, 1),
            text: "// unsaved draft 🚀\n".to_owned(),
        },
        None,
        state.clone(),
    )
    .await
    .expect("insert unsaved line");

    let old_non_canon_uri = dc_lsp::path_to_file_uri(&file_a_non_canon);
    let old_canon_uri = dc_lsp::path_to_file_uri(
        &dc_core::canonicalize(&file_a_canon).unwrap_or_else(|_| file_a_canon.clone()),
    );
    let new_uri = dc_lsp::path_to_file_uri(&file_b_non_canon);
    assert!(state.lsp.ropes().get_open(&old_non_canon_uri).is_some());

    // Ordered WorkspaceEdit: [RenameFile(a -> b), TextDocumentEdit(b, line 2 cols 11..16 -> "renamedFn")]
    let edit = LspWorkspaceEdit {
        changes: BTreeMap::new(),
        resource_operations: vec![dc_lsp::LspResourceOperation::RenameFile {
            old_uri: old_non_canon_uri.clone(),
            new_uri: new_uri.clone(),
            overwrite: false,
            ignore_if_exists: false,
        }],
        ordered_operations: vec![
            dc_lsp::LspDocumentChangeStep::ResourceOp {
                operation: dc_lsp::LspResourceOperation::RenameFile {
                    old_uri: old_non_canon_uri.clone(),
                    new_uri: new_uri.clone(),
                    overwrite: false,
                    ignore_if_exists: false,
                },
            },
            dc_lsp::LspDocumentChangeStep::TextEdits {
                uri: new_uri.clone(),
                edits: vec![LspTextEdit {
                    range: LspRange::new(LspPosition::new(2, 11), LspPosition::new(2, 16)),
                    new_text: "renamedFn".to_owned(),
                }],
            },
        ],
    };

    let touched =
        lsp_apply_workspace_edit(open_ws.to_string_lossy().into_owned(), edit, state.clone())
            .await
            .expect("ordered rename + text edit on dirty buffer succeeds");
    assert!(!touched.is_empty());
    assert!(
        !file_a_canon.exists(),
        "a.ts must have been renamed on disk"
    );
    assert!(file_b_canon.exists(), "b.ts must exist on disk");

    // 1. Open session path was migrated to `b.ts` and preserves BOTH dirty draft + post-rename edit!
    let canon_b = dc_core::canonicalize(&file_b_canon).unwrap_or_else(|_| file_b_canon.clone());
    {
        let handle = state.editors.get(&opened.id).expect("session");
        let sess = handle.lock().expect("lock editor");
        let sess_path = sess.document().path().expect("session has path");
        assert_eq!(
            dc_core::canonicalize(sess_path).unwrap_or_else(|_| sess_path.to_path_buf()),
            canon_b,
            "open session path must be updated to b.ts"
        );
        assert!(
            sess.is_dirty(),
            "dirty buffer must remain dirty after rename+edit"
        );
        assert_eq!(
            sess.text(),
            "// unsaved draft 🚀\nconst 🚀 = renamedFn();\n"
        );
    }

    // 2. Old URIs closed in LSP, new canonical URI open with exact live dirty+edited Rope!
    assert!(
        state.lsp.ropes().get_open(&old_non_canon_uri).is_none(),
        "old non-canonical URI must be closed in LSP"
    );
    assert!(
        state.lsp.ropes().get_open(&old_canon_uri).is_none(),
        "old canonical URI must be closed in LSP"
    );
    let new_canon_uri = dc_lsp::path_to_file_uri(&canon_b);
    let open_new_rope = state
        .lsp
        .ropes()
        .get_open(&new_canon_uri)
        .expect("new b.ts URI must be open in LSP");
    assert_eq!(
        open_new_rope.to_string(),
        "// unsaved draft 🚀\nconst 🚀 = renamedFn();\n"
    );
}

#[test]
fn infers_language_id_for_extensionless_dockerfile_containerfile_gemfile_rakefile() {
    assert_eq!(
        infer_language_for_uri("file:///repo/Dockerfile", None),
        "dockerfile"
    );
    assert_eq!(
        infer_language_for_uri("file:///repo/Dockerfile.dev", None),
        "dockerfile"
    );
    assert_eq!(
        infer_language_for_uri("file:///repo/Containerfile", None),
        "dockerfile"
    );
    assert_eq!(infer_language_for_uri("file:///repo/Gemfile", None), "ruby");
    assert_eq!(
        infer_language_for_uri("file:///repo/Rakefile", None),
        "ruby"
    );
}
