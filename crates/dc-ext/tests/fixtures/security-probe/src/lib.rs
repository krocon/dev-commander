wit_bindgen::generate!({
    path: "wit",
    world: "extension",
});

use dev_commander::extension::host;
use dev_commander::extension::types::{
    CommandSpec, FsScope, HttpRequest, ProcessRequest, ServerLaunchConfig, Severity, TextEdit,
    TextRange,
};

struct SecurityProbe;

impl Guest for SecurityProbe {
    fn activate(_event: String) -> Result<(), String> {
        host::register_command(&CommandSpec {
            id: "probe.run".to_string(),
            title: "Security Probe".to_string(),
            category: Some("Test".to_string()),
        })?;
        Ok(())
    }

    fn execute_command(
        command_id: String,
        args_json: String,
        _active_doc: Option<DocumentSnapshot>,
    ) -> Result<CommandResult, String> {
        match command_id.as_str() {
            "probe.infiniteLoop" => {
                let mut acc: u64 = 0;
                loop {
                    acc = acc.wrapping_add(1);
                    core::hint::black_box(acc);
                }
            }
            "probe.trap" => {
                panic!("intentional wasm guest panic/trap");
            }
            "probe.oom" => {
                // Attempt to allocate 32 MiB when StoreLimits caps memory to 4 MiB.
                let mut chunks: Vec<Vec<u8>> = Vec::new();
                for _ in 0..32 {
                    chunks.push(vec![0xAAu8; 1024 * 1024]);
                }
                core::hint::black_box(&chunks);
                Ok(CommandResult {
                    ok: true,
                    message: format!("allocated {}", chunks.len()),
                    proposed_edits: Vec::new(),
                })
            }
            "probe.readWorkspace" => {
                let content = host::read_file(FsScope::Workspace, &args_json)?;
                Ok(CommandResult {
                    ok: true,
                    message: content,
                    proposed_edits: Vec::new(),
                })
            }
            "probe.readExtData" => {
                let content = host::read_file(FsScope::ExtensionData, &args_json)?;
                Ok(CommandResult {
                    ok: true,
                    message: content,
                    proposed_edits: Vec::new(),
                })
            }
            "probe.writeWorkspace" => {
                let (path, content) = args_json.split_once('|').unwrap_or((&args_json, "data"));
                host::write_file(FsScope::Workspace, path, content)?;
                Ok(CommandResult {
                    ok: true,
                    message: "written".to_string(),
                    proposed_edits: Vec::new(),
                })
            }
            "probe.writeExtData" => {
                let (path, content) = args_json.split_once('|').unwrap_or((&args_json, "data"));
                host::write_file(FsScope::ExtensionData, path, content)?;
                Ok(CommandResult {
                    ok: true,
                    message: "written-ext".to_string(),
                    proposed_edits: Vec::new(),
                })
            }
            "probe.httpGet" => {
                let resp = host::http_fetch(&HttpRequest {
                    method: "GET".to_string(),
                    url: args_json,
                    headers: Vec::new(),
                    body: None,
                })?;
                Ok(CommandResult {
                    ok: true,
                    message: format!("{}:{}", resp.status, resp.body),
                    proposed_edits: Vec::new(),
                })
            }
            "probe.rapidHttpAndSpin" => {
                // Attempt many rapid HTTP calls followed by an infinite CPU loop to test that
                // fast host I/O cannot amplify epoch credits or bypass the hard wall-clock cap.
                let mut completed = 0u32;
                for _ in 0..80 {
                    match host::http_fetch(&HttpRequest {
                        method: "GET".to_string(),
                        url: args_json.clone(),
                        headers: Vec::new(),
                        body: None,
                    }) {
                        Ok(_) => completed += 1,
                        Err(_) => break,
                    }
                }
                let mut acc: u64 = completed as u64;
                loop {
                    acc = acc.wrapping_add(1);
                    core::hint::black_box(acc);
                }
            }
            "probe.runProcess" => {
                let mut parts = args_json.split('|');
                let program = parts.next().unwrap_or("").to_string();
                let args: Vec<String> = parts.map(ToString::to_string).collect();
                let out = host::run_process(&ProcessRequest {
                    program,
                    args,
                    cwd_relative: None,
                })?;
                Ok(CommandResult {
                    ok: true,
                    message: format!("{}:{}", out.exit_code, out.stdout.trim()),
                    proposed_edits: Vec::new(),
                })
            }
            "probe.configureServer" => {
                host::configure_server(&ServerLaunchConfig {
                    id: "probe-lsp".to_string(),
                    kind: "lsp".to_string(),
                    command: args_json,
                    args: vec!["--stdio".to_string()],
                    env: Vec::new(),
                    download_url: None,
                    sha256: None,
                })?;
                Ok(CommandResult {
                    ok: true,
                    message: "configured".to_string(),
                    proposed_edits: Vec::new(),
                })
            }
            "probe.returnBadEdit" => Ok(CommandResult {
                ok: true,
                message: "bad-edit".to_string(),
                proposed_edits: vec![TextEdit {
                    file_path: args_json,
                    range: TextRange {
                        start: Position { line: 1, column: 1 },
                        end: Position { line: 1, column: 2 },
                    },
                    new_text: "pwned".to_string(),
                }],
            }),
            "probe.publishDiag" => {
                host::publish_diagnostics(
                    "src/lib.rs",
                    &[Diagnostic {
                        file_path: "src/lib.rs".to_string(),
                        range: TextRange {
                            start: Position { line: 1, column: 1 },
                            end: Position { line: 1, column: 4 },
                        },
                        severity: Severity::Warning,
                        code: Some("PROBE".to_string()),
                        source: "probe".to_string(),
                        message: "probe diagnostic".to_string(),
                    }],
                )?;
                Ok(CommandResult {
                    ok: true,
                    message: "published".to_string(),
                    proposed_edits: Vec::new(),
                })
            }
            other => Err(format!("unknown probe command: {other}")),
        }
    }

    fn analyze_document(_doc: DocumentSnapshot) -> Result<Vec<Diagnostic>, String> {
        Ok(Vec::new())
    }

    fn provide_completions(
        _doc: DocumentSnapshot,
        _pos: Position,
    ) -> Result<Vec<CompletionItem>, String> {
        Ok(Vec::new())
    }

    fn provide_hover(
        _doc: DocumentSnapshot,
        _pos: Position,
    ) -> Result<Option<HoverResult>, String> {
        Ok(None)
    }

    fn provide_code_actions(
        doc: DocumentSnapshot,
        _line: u32,
    ) -> Result<Vec<CodeAction>, String> {
        if let Some(target) = doc.file_path.strip_prefix("BAD_EDIT:") {
            return Ok(vec![CodeAction {
                title: "Illegal Edit".to_string(),
                kind: "quickfix".to_string(),
                is_preferred: false,
                edits: vec![TextEdit {
                    file_path: target.to_string(),
                    range: TextRange {
                        start: Position { line: 1, column: 1 },
                        end: Position { line: 1, column: 2 },
                    },
                    new_text: "pwned".to_string(),
                }],
                command_id: None,
            }]);
        }
        Ok(Vec::new())
    }

    fn handle_chat_slash_command(
        name: String,
        prompt: String,
        _active_doc: Option<DocumentSnapshot>,
    ) -> Result<ChatResponse, String> {
        if name == "bad-edit" {
            return Ok(ChatResponse {
                markdown: "Attempting illegal edit".to_string(),
                proposed_edits: vec![TextEdit {
                    file_path: prompt,
                    range: TextRange {
                        start: Position { line: 1, column: 1 },
                        end: Position { line: 1, column: 2 },
                    },
                    new_text: "pwned".to_string(),
                }],
            });
        }
        Ok(ChatResponse {
            markdown: String::new(),
            proposed_edits: Vec::new(),
        })
    }

    fn resolve_chat_context(
        _provider_id: String,
        _query: String,
        _active_doc: Option<DocumentSnapshot>,
    ) -> Result<String, String> {
        Ok(String::new())
    }
}

export!(SecurityProbe);
