//! Reference WebAssembly Component Model (WIT v1) extension for Dev Commander.
//!
//! Demonstrates every core API v1 capability in a small, sandboxed Rust WASM component:
//! - Command Palette command registration & execution (`referenceTodo.scanSummary`)
//! - Live status bar item updates (`referenceTodo.counter`)
//! - IDE toast notifications
//! - Real-time document diagnostics (`TODO001`, `FIXME001`)
//! - Completion, Hover, and Code-Action providers with proposed `TextEdit`s
//! - AI Chat slash command (`/todo-audit`) and context provider (`todo-list`)

wit_bindgen::generate!({
    path: "wit",
    world: "extension",
});

use dev_commander::extension::host;
use dev_commander::extension::types::{
    ChatContextProvider, ChatSlashCommand, CommandSpec, Notification, Severity, StatusBarItem,
    TextEdit, TextRange,
};

struct ReferenceTodoLinter;

fn scan_todos(doc: &DocumentSnapshot) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (idx, line) in doc.text.lines().enumerate() {
        let line_num = (idx + 1) as u32;
        if let Some(byte_col) = line.find("FIXME") {
            let col = (line[..byte_col].chars().count() + 1) as u32;
            diagnostics.push(Diagnostic {
                file_path: doc.file_path.clone(),
                range: TextRange {
                    start: Position {
                        line: line_num,
                        column: col,
                    },
                    end: Position {
                        line: line_num,
                        column: col + 5,
                    },
                },
                severity: Severity::Error,
                code: Some("FIXME001".to_string()),
                source: "reference-todo-linter".to_string(),
                message: format!("Unresolved FIXME marker: {}", line[byte_col..].trim()),
            });
        } else if let Some(byte_col) = line.find("TODO") {
            let col = (line[..byte_col].chars().count() + 1) as u32;
            diagnostics.push(Diagnostic {
                file_path: doc.file_path.clone(),
                range: TextRange {
                    start: Position {
                        line: line_num,
                        column: col,
                    },
                    end: Position {
                        line: line_num,
                        column: col + 4,
                    },
                },
                severity: Severity::Warning,
                code: Some("TODO001".to_string()),
                source: "reference-todo-linter".to_string(),
                message: format!("Open TODO marker: {}", line[byte_col..].trim()),
            });
        }
    }
    diagnostics
}

impl Guest for ReferenceTodoLinter {
    fn activate(activation_event: String) -> Result<(), String> {
        host::register_command(&CommandSpec {
            id: "referenceTodo.scanSummary".to_string(),
            title: "TODO Linter: Summarize Open TODOs".to_string(),
            category: Some("TODO Linter".to_string()),
        })?;
        host::set_status_bar(&StatusBarItem {
            id: "referenceTodo.counter".to_string(),
            text: "TODOs: Ready".to_string(),
            tooltip: Some("Click to summarize open TODO/FIXME annotations".to_string()),
            command_id: Some("referenceTodo.scanSummary".to_string()),
        })?;
        host::register_chat_slash_command(&ChatSlashCommand {
            name: "todo-audit".to_string(),
            description: "Summarize and prioritize all TODO/FIXME items in the active file"
                .to_string(),
            argument_hint: Some("[filter]".to_string()),
        })?;
        host::register_chat_context_provider(&ChatContextProvider {
            id: "todo-list".to_string(),
            label: "Active File TODOs".to_string(),
            description: "Provides structured TODO and FIXME annotations from the active file"
                .to_string(),
        })?;
        host::log(
            "info",
            &format!("Reference TODO Linter activated on '{activation_event}'"),
        );
        Ok(())
    }

    fn execute_command(
        command_id: String,
        _args_json: String,
        active_doc: Option<DocumentSnapshot>,
    ) -> Result<CommandResult, String> {
        if command_id != "referenceTodo.scanSummary" {
            return Err(format!("Unknown command '{command_id}'"));
        }
        let Some(doc) = active_doc else {
            let msg = "No active document to scan for TODO/FIXME markers.".to_string();
            host::show_notification(&Notification {
                level: Severity::Info,
                title: "TODO Linter".to_string(),
                detail: Some(msg.clone()),
            })?;
            return Ok(CommandResult {
                ok: true,
                message: msg,
                proposed_edits: Vec::new(),
            });
        };

        let diags = scan_todos(&doc);
        let count = diags.len();
        host::publish_diagnostics(&doc.file_path, &diags)?;
        host::set_status_bar(&StatusBarItem {
            id: "referenceTodo.counter".to_string(),
            text: format!("TODOs: {count}"),
            tooltip: Some(format!(
                "{count} open TODO/FIXME marker(s) in {}",
                doc.file_path
            )),
            command_id: Some("referenceTodo.scanSummary".to_string()),
        })?;

        let msg = format!(
            "Found {count} TODO/FIXME marker(s) in {}",
            doc.file_path
        );
        host::show_notification(&Notification {
            level: if count > 0 {
                Severity::Warning
            } else {
                Severity::Info
            },
            title: "TODO Linter Summary".to_string(),
            detail: Some(msg.clone()),
        })?;

        Ok(CommandResult {
            ok: true,
            message: msg,
            proposed_edits: Vec::new(),
        })
    }

    fn analyze_document(doc: DocumentSnapshot) -> Result<Vec<Diagnostic>, String> {
        let diags = scan_todos(&doc);
        host::set_status_bar(&StatusBarItem {
            id: "referenceTodo.counter".to_string(),
            text: format!("TODOs: {}", diags.len()),
            tooltip: Some(format!(
                "{} open TODO/FIXME marker(s) in {}",
                diags.len(),
                doc.file_path
            )),
            command_id: Some("referenceTodo.scanSummary".to_string()),
        })?;
        Ok(diags)
    }

    fn provide_completions(
        _doc: DocumentSnapshot,
        _pos: Position,
    ) -> Result<Vec<CompletionItem>, String> {
        Ok(vec![
            CompletionItem {
                label: "TODO(owner): ".to_string(),
                kind: "snippet".to_string(),
                detail: Some("Structured TODO annotation (TODO Linter)".to_string()),
                documentation: Some(
                    "Insert an owner-assigned TODO comment tracked by Reference TODO Linter."
                        .to_string(),
                ),
                insert_text: "TODO(team): ".to_string(),
            },
            CompletionItem {
                label: "FIXME(urgent): ".to_string(),
                kind: "snippet".to_string(),
                detail: Some("Urgent FIXME marker (TODO Linter)".to_string()),
                documentation: Some(
                    "Insert a high-priority FIXME marker surfaced as an error diagnostic."
                        .to_string(),
                ),
                insert_text: "FIXME(urgent): ".to_string(),
            },
        ])
    }

    fn provide_hover(
        doc: DocumentSnapshot,
        pos: Position,
    ) -> Result<Option<HoverResult>, String> {
        let line_idx = pos.line.saturating_sub(1) as usize;
        let Some(line) = doc.text.lines().nth(line_idx) else {
            return Ok(None);
        };
        if let Some(byte_col) = line.find("FIXME") {
            let col = (line[..byte_col].chars().count() + 1) as u32;
            return Ok(Some(HoverResult {
                contents_markdown: "**FIXME Marker (`FIXME001`)**\n\nHigh-priority defect marker flagged by `reference-todo-linter`. Resolve before merging.".to_string(),
                range: Some(TextRange {
                    start: Position { line: pos.line, column: col },
                    end: Position { line: pos.line, column: col + 5 },
                }),
            }));
        }
        if let Some(byte_col) = line.find("TODO") {
            let col = (line[..byte_col].chars().count() + 1) as u32;
            return Ok(Some(HoverResult {
                contents_markdown: "**TODO Marker (`TODO001`)**\n\nTracked follow-up task detected by `reference-todo-linter`. Use the Quick Fix to assign an owner.".to_string(),
                range: Some(TextRange {
                    start: Position { line: pos.line, column: col },
                    end: Position { line: pos.line, column: col + 4 },
                }),
            }));
        }
        Ok(None)
    }

    fn provide_code_actions(
        doc: DocumentSnapshot,
        line: u32,
    ) -> Result<Vec<CodeAction>, String> {
        let line_idx = line.saturating_sub(1) as usize;
        let Some(text_line) = doc.text.lines().nth(line_idx) else {
            return Ok(Vec::new());
        };
        if let Some(byte_col) = text_line.find("TODO:") {
            let col = (text_line[..byte_col].chars().count() + 1) as u32;
            return Ok(vec![CodeAction {
                title: "Assign TODO owner (TODO(team):)".to_string(),
                kind: "quickfix".to_string(),
                is_preferred: true,
                edits: vec![TextEdit {
                    file_path: doc.file_path,
                    range: TextRange {
                        start: Position { line, column: col },
                        end: Position {
                            line,
                            column: col + 5,
                        },
                    },
                    new_text: "TODO(team):".to_string(),
                }],
                command_id: None,
            }]);
        }
        Ok(Vec::new())
    }

    fn handle_chat_slash_command(
        name: String,
        prompt: String,
        active_doc: Option<DocumentSnapshot>,
    ) -> Result<ChatResponse, String> {
        if name != "todo-audit" {
            return Err(format!("Unknown chat slash command '/{name}'"));
        }
        let Some(doc) = active_doc else {
            return Ok(ChatResponse {
                markdown: "### TODO Audit\n\nNo active file open.".to_string(),
                proposed_edits: Vec::new(),
            });
        };
        let filter = prompt.trim().to_ascii_lowercase();
        let diags: Vec<Diagnostic> = scan_todos(&doc)
            .into_iter()
            .filter(|d| filter.is_empty() || d.message.to_ascii_lowercase().contains(&filter))
            .collect();
        if diags.is_empty() {
            return Ok(ChatResponse {
                markdown: format!(
                    "### TODO Audit (`{}`)\n\nNo matching TODO/FIXME items found.",
                    doc.file_path
                ),
                proposed_edits: Vec::new(),
            });
        }
        let mut md = format!(
            "### TODO Audit (`{}` — {} item(s))\n\n",
            doc.file_path,
            diags.len()
        );
        for d in &diags {
            md.push_str(&format!(
                "- Line {}: **{}** — {}\n",
                d.range.start.line,
                d.code.as_deref().unwrap_or("TODO"),
                d.message
            ));
        }
        Ok(ChatResponse {
            markdown: md,
            proposed_edits: Vec::new(),
        })
    }

    fn resolve_chat_context(
        provider_id: String,
        _query: String,
        active_doc: Option<DocumentSnapshot>,
    ) -> Result<String, String> {
        if provider_id != "todo-list" {
            return Err(format!("Unknown context provider '{provider_id}'"));
        }
        let Some(doc) = active_doc else {
            return Ok("No active document open.".to_string());
        };
        let diags = scan_todos(&doc);
        if diags.is_empty() {
            return Ok(format!("No open TODO/FIXME markers in {}.", doc.file_path));
        }
        let lines: Vec<String> = diags
            .iter()
            .map(|d| format!("{}:{} {}", d.file_path, d.range.start.line, d.message))
            .collect();
        Ok(lines.join("\n"))
    }
}

export!(ReferenceTodoLinter);
