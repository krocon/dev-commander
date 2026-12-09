//! Loopback Fake-LLM integration tests for Prompt 017:
//! - Inline Completion (extended context, dc-index signatures, 4-state status/onboarding, latency)
//! - Next-Edit Prediction (edit history prompt, JSON parse/validate, version mismatch rejection, cross-file)
//! - Streamed Inline-Edit (live chunks, follow-up turns, rules + @-mentions, .dcaiignore)
//! - Real AI Git Workflows (Commit Message + style detection + .dcaiignore + redaction + budget,
//!   PR Title/Description, Explain Changes commit/range, Merge Conflict suggestion, Branch Review)
//! - Terminal Explain / Fix (secret redaction, risk classification, requires_confirmation = true)

use dc_ai::{
    AiHttpTransport, AiIgnoreRules, AiProviderKind, ApiProviderConfig, CancellationHandle,
    CommandRiskLevel, ContextBundle, ContextItem, ContextItemKind, DEFAULT_GIT_DIFF_MAX_TOKENS,
    GitCommitStyle, InlineCompletionCoordinator, InlineCompletionMode,
    InlineCompletionOpenTabContext, InlineCompletionRecentEdit, InlineCompletionRequest,
    InlineCompletionStatusKind, InlineCompletionTelemetry, InlineEditScopeMode, InlineEditTurn,
    LocalFimModelInfo, NextEditCoordinator, NextEditHistoryEntry, NextEditMode,
    NextEditOpenFileWindow, NextEditRejectReason, NextEditRequest,
    collect_index_signatures_for_completion, detect_local_fim_models,
    evaluate_inline_completion_status, explain_and_fix_terminal_output_live,
    explain_git_changes_live, extract_imports_from_source, generate_commit_message_live,
    generate_pr_description_live, infer_commit_style, prepare_sanitized_git_diff,
    review_git_branch_diff_live, stream_inline_edit_live, suggest_merge_conflict_resolution_live,
    validate_next_edit_proposal,
};
use dc_git::GitRepo;
use dc_index::WorkspaceIndexStore;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct CapturedRequest {
    _path: String,
    body: String,
}

async fn spawn_fake_llm<F>(handler: F) -> (String, Arc<Mutex<Vec<CapturedRequest>>>)
where
    F: Fn(&str, &str) -> (u16, String, String) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback fake LLM");
    let addr = listener.local_addr().expect("local addr");
    let captured = Arc::new(Mutex::new(Vec::<CapturedRequest>::new()));
    let captured_bg = Arc::clone(&captured);
    let handler = Arc::new(handler);

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let cap = Arc::clone(&captured_bg);
            let h = Arc::clone(&handler);
            tokio::spawn(async move {
                let mut buf = vec![0u8; 256 * 1024];
                let mut total = 0usize;
                let mut header_end = None;
                let mut content_len = 0usize;
                loop {
                    let Ok(n) = stream.read(&mut buf[total..]).await else {
                        return;
                    };
                    if n == 0 {
                        break;
                    }
                    total += n;
                    let text = String::from_utf8_lossy(&buf[..total]);
                    if header_end.is_none()
                        && let Some(pos) = text.find("\r\n\r\n")
                    {
                        header_end = Some(pos + 4);
                        for line in text[..pos].lines() {
                            if let Some((k, v)) = line.split_once(':')
                                && k.trim().eq_ignore_ascii_case("content-length")
                            {
                                content_len = v.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                    if let Some(h_end) = header_end
                        && total.saturating_sub(h_end) >= content_len
                    {
                        break;
                    }
                    if total == buf.len() {
                        break;
                    }
                }
                let raw = String::from_utf8_lossy(&buf[..total]).into_owned();
                let path = raw
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                let body = header_end.map(|e| raw[e..].to_string()).unwrap_or_default();
                cap.lock().expect("lock captured").push(CapturedRequest {
                    _path: path.clone(),
                    body: body.clone(),
                });

                let (status, content_type, resp_body) = h(&path, &body);
                let http = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                let _ = stream.write_all(http.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });

    (format!("http://{addr}"), captured)
}

fn local_provider(base_url: &str) -> ApiProviderConfig {
    ApiProviderConfig {
        id: "local-fake".to_string(),
        kind: AiProviderKind::LocalOpenAi,
        label: "Fake Loopback LLM".to_string(),
        model: "qwen2.5-coder:14b".to_string(),
        base_url: format!("{base_url}/v1"),
        api_key_env_var: None,
        enabled: true,
    }
}

fn openai_chat_json(content: &str) -> (u16, String, String) {
    (
        200,
        "application/json".to_string(),
        json!({
            "id": "chatcmpl-fake",
            "object": "chat.completion",
            "choices": [{
                "index": 0,
                "message": { "role": "assistant", "content": content },
                "finish_reason": "stop"
            }],
            "usage": { "prompt_tokens": 42, "completion_tokens": 18, "total_tokens": 60 }
        })
        .to_string(),
    )
}

fn run_git_cmd(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_AUTHOR_NAME", "Dev Commander Test")
        .env("GIT_AUTHOR_EMAIL", "test@dev-commander.local")
        .env("GIT_COMMITTER_NAME", "Dev Commander Test")
        .env("GIT_COMMITTER_EMAIL", "test@dev-commander.local")
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[tokio::test]
async fn inline_completion_status_extended_context_dc_index_and_latency_measurement() {
    // 1. Evaluate all 4 honest status states + explicit opt-in recommendation.
    let no_model_with_cloud = evaluate_inline_completion_status(
        InlineCompletionMode::LocalFim,
        false,
        &[],
        None,
        Some("Anthropic Claude"),
        Some("claude-sonnet-5-5"),
        InlineCompletionTelemetry::default(),
    );
    assert_eq!(
        no_model_with_cloud.state,
        InlineCompletionStatusKind::NoModel
    );
    assert!(no_model_with_cloud.cloud_opt_in_recommended);

    let local_ready = evaluate_inline_completion_status(
        InlineCompletionMode::LocalFim,
        false,
        &[LocalFimModelInfo {
            name: "qwen2.5-coder:1.5b".to_string(),
            family: "qwen2".to_string(),
            size_bytes: 1_000_000_000,
            supports_native_fim: true,
            recommended: true,
        }],
        None,
        Some("Anthropic Claude"),
        Some("claude-sonnet-5-5"),
        InlineCompletionTelemetry::default(),
    );
    assert_eq!(local_ready.state, InlineCompletionStatusKind::Local);
    assert!(!local_ready.cloud_opt_in_recommended);

    let cloud_active = evaluate_inline_completion_status(
        InlineCompletionMode::CloudFim,
        true,
        &[],
        None,
        Some("Anthropic Claude"),
        Some("claude-sonnet-5-5"),
        InlineCompletionTelemetry::default(),
    );
    assert_eq!(cloud_active.state, InlineCompletionStatusKind::Cloud);

    let off_state = evaluate_inline_completion_status(
        InlineCompletionMode::Disabled,
        false,
        &[],
        None,
        None,
        None,
        InlineCompletionTelemetry::default(),
    );
    assert_eq!(off_state.state, InlineCompletionStatusKind::Off);

    // 2. Build a real temp workspace + dc-index + .dcaiignore to test extended context.
    let ws = TempDir::new().expect("temp workspace");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::create_dir_all(ws.path().join("secrets")).expect("mkdir secrets");
    fs::write(ws.path().join(".dcaiignore"), "secrets/**\n").expect("write ignore");
    fs::write(
        ws.path().join("src/pricing.ts"),
        "export function calculateDiscount(amount: number): number { return amount * 0.9; }\n",
    )
    .expect("write pricing");
    fs::write(
        ws.path().join("secrets/vault.ts"),
        "export function secretVaultKey(): string { return 'sk-proj-secret123456789012345678'; }\n",
    )
    .expect("write vault");

    let db_path = ws.path().join("index.sqlite");
    let mut store = WorkspaceIndexStore::open(&db_path).expect("open index");
    store
        .index_workspace(ws.path(), None)
        .expect("index workspace");
    let ignore = AiIgnoreRules::load_from_workspace(ws.path()).expect("load ignore");

    let imports = extract_imports_from_source(
        "import { calculateDiscount } from './pricing';\nexport const x = 1;",
        "typescript",
    );
    assert_eq!(imports.len(), 1);

    let sigs = collect_index_signatures_for_completion(
        ws.path(),
        Some(&db_path),
        "src/checkout.ts",
        &imports,
        "const discounted = calculateDiscount(",
        Some(&ignore),
    );
    assert!(sigs.iter().any(|s| s.contains("calculateDiscount")));
    assert!(!sigs.iter().any(|s| s.contains("secretVaultKey")));

    // 3. Call loopback Ollama FIM and verify extended context + measured latency telemetry.
    let (base_url, captured) = spawn_fake_llm(|path, _body| {
        if path == "/api/generate" {
            (
                200,
                "application/json".to_string(),
                json!({ "response": "order.subtotal);" }).to_string(),
            )
        } else {
            (404, "application/json".to_string(), "{}".to_string())
        }
    })
    .await;

    let coordinator = InlineCompletionCoordinator::default();
    let transport = AiHttpTransport::default();
    let req = InlineCompletionRequest {
        request_id: "ic-ext-1".to_string(),
        buffer_id: "buf-checkout".to_string(),
        file_path: "src/checkout.ts".to_string(),
        language: "typescript".to_string(),
        prefix: "const discounted = calculateDiscount(".to_string(),
        suffix: "\nreturn discounted;".to_string(),
        mode: InlineCompletionMode::LocalFim,
        multiline: false,
        max_candidates: 1,
        model: Some("qwen2.5-coder:1.5b".to_string()),
        provider_id: None,
        base_url: Some(base_url),
        workspace_root: Some(ws.path().to_string_lossy().into_owned()),
        open_tabs: vec![InlineCompletionOpenTabContext {
            path: "src/order.ts".to_string(),
            language: "typescript".to_string(),
            header: "export interface Order { subtotal: number; }".to_string(),
        }],
        recent_edits: vec![
            InlineCompletionRecentEdit {
                file_path: "src/cart.ts".to_string(),
                line: 12,
                snippet: "const subtotal = items.reduce((a, b) => a + b.price, 0);".to_string(),
            },
            InlineCompletionRecentEdit {
                file_path: "secrets/vault.ts".to_string(),
                line: 1,
                snippet: "sk-proj-mustneverleak1234567890".to_string(),
            },
        ],
        imports,
        index_signatures: sigs,
    };

    let resp = coordinator
        .complete(&req, None, &transport)
        .await
        .expect("complete");
    assert_eq!(resp.candidates[0].text, "order.subtotal);");
    assert!(
        resp.latency_ms < 250,
        "loopback inline completion latency should stay well under target, got {} ms",
        resp.latency_ms
    );

    let sent = captured.lock().expect("lock")[0].body.clone();
    assert!(sent.contains("calculateDiscount"));
    assert!(sent.contains("Recent edit: src/cart.ts:12"));
    assert!(sent.contains("Open tab: src/order.ts"));
    assert!(!sent.contains("mustneverleak"));

    // Continuation hit measures 0 ms and updates telemetry.
    let mut req2 = req.clone();
    req2.request_id = "ic-ext-2".to_string();
    req2.prefix.push_str("order.");
    let resp2 = coordinator
        .complete(&req2, None, &transport)
        .await
        .expect("cache hit");
    assert!(resp2.from_cache);
    assert_eq!(resp2.latency_ms, 0);
    let telemetry = coordinator.telemetry_snapshot();
    assert_eq!(telemetry.sample_count, 2);
    assert_eq!(telemetry.cache_hits, 1);
    assert!(telemetry.p95_latency_ms.is_some());
}

#[tokio::test]
async fn next_edit_builds_history_prompt_validates_cross_file_and_discards_stale_versions() {
    let (base_url, captured) = spawn_fake_llm(|_path, body| {
        if body.contains("src/consumer.ts") && body.contains("CROSS_FILE") {
            openai_chat_json(
                &json!({
                    "targetFilePath": "src/consumer.ts",
                    "startLine": 2,
                    "startColumn": 11,
                    "endLine": 2,
                    "endColumn": 27,
                    "originalText": "computeTotal(10)",
                    "replacementText": "computeTotal(10, 0.2)",
                    "rationale": "Pass new taxRate argument added in math.ts"
                })
                .to_string(),
            )
        } else {
            openai_chat_json(
                &json!({
                    "targetFilePath": "src/math.ts",
                    "startLine": 4,
                    "startColumn": 3,
                    "endLine": 4,
                    "endColumn": 20,
                    "originalText": "return a + b;",
                    "replacementText": "return (a + b) * (1 + taxRate);",
                    "rationale": "Apply newly added taxRate parameter"
                })
                .to_string(),
            )
        }
    })
    .await;

    let provider = local_provider(&base_url);
    let transport = AiHttpTransport::default();
    let coordinator = NextEditCoordinator::default();

    let req = NextEditRequest {
        request_id: "ne-1".to_string(),
        buffer_id: "buf-math".to_string(),
        file_path: "src/math.ts".to_string(),
        language: "typescript".to_string(),
        document_version: 7,
        caret_line: 1,
        caret_column: 45,
        window_start_line: 1,
        document_window: "export function computeTotal(a: number, b: number, taxRate: number) {\n  // sum\n  const note = 'ok';\n  return a + b;\n}".to_string(),
        recent_edits: vec![NextEditHistoryEntry {
            file_path: "src/math.ts".to_string(),
            version: 7,
            start_line: 1,
            end_line: 1,
            old_text: "b: number)".to_string(),
            new_text: "b: number, taxRate: number)".to_string(),
        }],
        open_files: vec![],
        mode: NextEditMode::CloudFastModel,
        model: None,
        provider_id: None,
        base_url: None,
        workspace_root: None,
    };

    // 1. Live version matches -> valid proposal returned & prompt contains recent edit history.
    let resp = coordinator
        .predict(&req, Some((&provider, None)), &transport, |_| Some(7))
        .await
        .expect("predict");
    assert!(!resp.stale);
    let proposal = resp.proposal.expect("expected proposal");
    assert_eq!(proposal.start_line, 4);
    assert_eq!(proposal.original_text, "return a + b;");
    assert_eq!(proposal.replacement_text, "return (a + b) * (1 + taxRate);");
    assert_eq!(proposal.expected_version, 7);

    let sent_body = captured.lock().expect("lock")[0].body.clone();
    assert!(sent_body.contains("<RECENT_EDITS>"));
    assert!(sent_body.contains("taxRate: number"));

    // 2. Stale version check: if buffer advanced to version 8 while in flight, MUST discard!
    let stale_resp = coordinator
        .predict(&req, Some((&provider, None)), &transport, |_| Some(8))
        .await
        .expect("stale predict");
    assert!(stale_resp.stale);
    assert!(stale_resp.proposal.is_none());

    // 3. Direct validator rejects mismatched version and mismatched original text.
    let lines: Vec<&str> = req.document_window.lines().collect();
    assert_eq!(
        validate_next_edit_proposal(&proposal, "buf-math", 8, &lines),
        Err(NextEditRejectReason::VersionMismatch)
    );
    assert!(validate_next_edit_proposal(&proposal, "buf-math", 7, &lines).is_ok());

    // 4. Cross-file prediction targets another open file with its own buffer_id & version.
    let cross_req = NextEditRequest {
        request_id: "ne-cross".to_string(),
        buffer_id: "buf-math".to_string(),
        file_path: "src/math.ts".to_string(),
        language: "typescript".to_string(),
        document_version: 9,
        caret_line: 1,
        caret_column: 1,
        window_start_line: 1,
        document_window: "// CROSS_FILE\nexport function computeTotal(a: number, taxRate: number) { return a * taxRate; }".to_string(),
        recent_edits: vec![],
        open_files: vec![NextEditOpenFileWindow {
            buffer_id: "buf-consumer".to_string(),
            file_path: "src/consumer.ts".to_string(),
            language: "typescript".to_string(),
            document_version: 3,
            start_line: 1,
            content: "import { computeTotal } from './math';\nconst x = computeTotal(10);\n".to_string(),
        }],
        mode: NextEditMode::CloudFastModel,
        model: None,
        provider_id: None,
        base_url: None,
        workspace_root: None,
    };
    let cross_resp = coordinator
        .predict(&cross_req, Some((&provider, None)), &transport, |bid| {
            if bid == "buf-consumer" {
                Some(3)
            } else {
                Some(9)
            }
        })
        .await
        .expect("cross-file predict");
    let cross_prop = cross_resp.proposal.expect("cross-file proposal");
    assert_eq!(cross_prop.target_buffer_id, "buf-consumer");
    assert_eq!(cross_prop.target_file_path, "src/consumer.ts");
    assert_eq!(cross_prop.expected_version, 3);
    assert_eq!(cross_prop.replacement_text, "computeTotal(10, 0.2)");
}

#[tokio::test]
async fn streamed_inline_edit_emits_chunks_applies_rules_mentions_and_follow_up() {
    let (base_url, captured) = spawn_fake_llm(|_path, _body| {
        let sse = concat!(
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"export function safeDiv(a: number, b: number) {\\n\"}}]}\n\n",
            "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"  if (b === 0) throw new Error('div0');\\n  return a / b;\\n}\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n"
        );
        (200, "text/event-stream".to_string(), sse.to_string())
    })
    .await;

    let ws = TempDir::new().expect("ws");
    fs::write(
        ws.path().join("AGENTS.md"),
        "Always guard against division by zero.",
    )
    .expect("rules");
    let provider = local_provider(&base_url);
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let mut extra = ContextBundle::default();
    extra.add_item(ContextItem::new(
        "m-1",
        ContextItemKind::OpenFile,
        "@file:src/errors.ts",
        Some("src/errors.ts".to_string()),
        "export class DivZeroError extends Error {}",
        true,
    ));

    let mut events = Vec::new();
    let res = stream_inline_edit_live(
        "stream-ie-1",
        &provider,
        "",
        None,
        "src/math.ts",
        "typescript",
        "export function safeDiv(a: number, b: number) {\n  return a / b;\n}",
        "Also make it throw DivZeroError",
        InlineEditScopeMode::EnclosingBlock,
        Some("function_declaration"),
        None,
        None,
        &[InlineEditTurn {
            instruction: "Guard against b === 0".to_string(),
            proposed_code:
                "export function safeDiv(a: number, b: number) { if (!b) return 0; return a / b; }"
                    .to_string(),
        }],
        Some(extra),
        Some(ws.path()),
        &[],
        None,
        &transport,
        &cancel,
        |ev| events.push(ev),
    )
    .await
    .expect("stream inline edit");

    assert!(
        events.len() >= 3,
        "expected incremental chunks + done event"
    );
    assert!(events.last().expect("last").done);
    assert!(events.last().expect("last").active_rules_count >= 1);
    assert!(res.proposed_code.contains("throw new Error('div0')"));

    let sent = captured.lock().expect("lock")[0].body.clone();
    assert!(sent.contains("Always guard against division by zero"));
    assert!(sent.contains("DivZeroError"));
    assert!(sent.contains("Follow-up instruction"));
}

#[tokio::test]
async fn ai_git_workflows_use_real_diffs_infer_style_redact_secrets_and_never_fake_templates() {
    // 1. Style inference: Conventional ONLY when repo uses Conventional Commits.
    let conv = infer_commit_style(&[
        "feat(editor): add rope anchors".to_string(),
        "fix(git): handle empty staged diff".to_string(),
        "docs: update architecture".to_string(),
    ]);
    assert_eq!(conv.style, GitCommitStyle::Conventional);

    let freeform = infer_commit_style(&[
        "Add retry logic to HTTP client".to_string(),
        "Fix crash on empty workspace".to_string(),
        "Update README examples".to_string(),
    ]);
    assert_eq!(freeform.style, GitCommitStyle::Freeform);

    // 2. Sanitized diff: filters .dcaiignore, redacts secrets, enforces token budget.
    let ws = TempDir::new().expect("git repo");
    run_git_cmd(ws.path(), &["init", "-b", "main"]);
    fs::write(ws.path().join(".dcaiignore"), "ignored/**\n").expect("write ignore");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::create_dir_all(ws.path().join("ignored")).expect("mkdir ignored");
    fs::write(ws.path().join("src/app.ts"), "export const v = 1;\n").expect("write app");
    run_git_cmd(ws.path(), &["add", "."]);
    run_git_cmd(ws.path(), &["commit", "-m", "Initial workspace setup"]);
    fs::write(ws.path().join("src/app.ts"), "export const v = 2;\n").expect("update app");
    run_git_cmd(ws.path(), &["add", "src/app.ts"]);
    run_git_cmd(ws.path(), &["commit", "-m", "Bump initial app version"]);

    // Stage a real change + an ignored file + a secret token in src/app.ts.
    fs::write(
        ws.path().join("src/app.ts"),
        "export const v = 3;\nexport const apiKey = 'sk-proj-supersecret1234567890abcdef';\n",
    )
    .expect("stage app");
    fs::write(
        ws.path().join("ignored/private.txt"),
        "DO_NOT_SEND_IGNORED_DIFF_CONTENT\n",
    )
    .expect("stage ignored");
    run_git_cmd(ws.path(), &["add", "src/app.ts", "ignored/private.txt"]);

    // Verify token truncation directly.
    let huge_diff = format!(
        "diff --git a/src/big.ts b/src/big.ts\n+{}",
        "x".repeat(40_000)
    );
    let trunc = prepare_sanitized_git_diff(&huge_diff, None, 500);
    assert!(trunc.truncated);
    assert!(trunc.diff_text.contains("[diff truncated"));

    let (base_url, captured) = spawn_fake_llm(|_path, body| {
        if body.contains("Git commit messages") {
            openai_chat_json("Raise app version to 3 and wire config placeholder")
        } else if body.contains("Pull Request titles") {
            openai_chat_json(
                &json!({
                    "title": "Add multiply helper to calculator",
                    "description": "## Summary\nAdds `multiply` on feature branch."
                })
                .to_string(),
            )
        } else if body.contains("explain Git commits") {
            openai_chat_json(
                &json!({
                    "summary": "Introduces multiply helper and bumps app version.",
                    "keyChanges": ["Added multiply(a, b) in src/calc.ts"],
                    "risks": ["Verify zero multiplication edge cases"]
                })
                .to_string(),
            )
        } else if body.contains("3-way Git merge conflicts") {
            openai_chat_json(
                &json!({
                    "resolvedContent": "export const mode = 'hybrid';\nexport const retries = 3;",
                    "explanation": "Preserves both mode change and retries addition."
                })
                .to_string(),
            )
        } else {
            openai_chat_json(
                &json!([{
                    "filePath": "src/calc.ts",
                    "line": 1,
                    "category": "missingTest",
                    "severity": "medium",
                    "title": "Add unit test for multiply",
                    "message": "New multiply export has no unit test.",
                    "suggestedFix": "Add multiply(2, 3) === 6 test"
                }])
                .to_string(),
            )
        }
    })
    .await;

    let provider = local_provider(&base_url);
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    // 3. Commit Message from real staged diff (Freeform style detected, .dcaiignore filtered, secret redacted).
    let commit_res = generate_commit_message_live(
        ws.path(),
        &provider,
        "",
        None,
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &transport,
        &cancel,
    )
    .await
    .expect("commit message");
    assert_eq!(commit_res.style_detected, GitCommitStyle::Freeform);
    assert_eq!(
        commit_res.message,
        "Raise app version to 3 and wire config placeholder"
    );
    assert_eq!(commit_res.excluded_files, 1);
    assert!(commit_res.redacted_secrets >= 1);
    let commit_prompt = captured.lock().expect("lock")[0].body.clone();
    assert!(commit_prompt.contains("export const v = 3"));
    assert!(commit_prompt.contains("Do NOT prepend Conventional Commit prefixes"));
    assert!(!commit_prompt.contains("sk-proj-supersecret1234567890abcdef"));
    assert!(!commit_prompt.contains("DO_NOT_SEND_IGNORED_DIFF_CONTENT"));

    // Commit staged changes & create feature branch for PR / Explain / Review.
    run_git_cmd(ws.path(), &["commit", "-m", &commit_res.message]);
    run_git_cmd(ws.path(), &["checkout", "-b", "feature/multiply"]);
    fs::write(
        ws.path().join("src/calc.ts"),
        "export function multiply(a: number, b: number): number { return a * b; }\n",
    )
    .expect("write calc");
    run_git_cmd(ws.path(), &["add", "src/calc.ts"]);
    run_git_cmd(ws.path(), &["commit", "-m", "Add multiply helper"]);

    // 4. PR Title & Description from real branch diff.
    let pr_res = generate_pr_description_live(
        ws.path(),
        "main",
        Some("feature/multiply"),
        &provider,
        "",
        None,
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &transport,
        &cancel,
    )
    .await
    .expect("pr description");
    assert_eq!(pr_res.title, "Add multiply helper to calculator");
    assert!(pr_res.description.contains("multiply"));
    assert_eq!(pr_res.commit_count, 1);

    // 5. Explain Changes on commit range.
    let explain_res = explain_git_changes_live(
        ws.path(),
        "main..feature/multiply",
        &provider,
        "",
        None,
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &transport,
        &cancel,
    )
    .await
    .expect("explain changes");
    assert!(explain_res.summary.contains("multiply"));
    assert_eq!(explain_res.key_changes.len(), 1);

    // 6. Merge conflict suggestion (reviewable proposal only; does NOT touch disk).
    let merge_res = suggest_merge_conflict_resolution_live(
        Some(ws.path()),
        "src/config.ts",
        "export const mode = 'basic';",
        "export const mode = 'hybrid';",
        "export const mode = 'basic';\nexport const retries = 3;",
        &provider,
        "",
        None,
        &transport,
        &cancel,
    )
    .await
    .expect("merge suggestion");
    assert!(merge_res.resolved_content.contains("retries = 3"));
    assert!(!ws.path().join("src/config.ts").exists());

    // 7. Branch-Diff Code Review returns structured findings.
    let review_res = review_git_branch_diff_live(
        ws.path(),
        "main",
        Some("feature/multiply"),
        &provider,
        "",
        None,
        &[],
        DEFAULT_GIT_DIFF_MAX_TOKENS,
        &transport,
        &cancel,
    )
    .await
    .expect("branch review");
    assert_eq!(review_res.findings.len(), 1);
    assert_eq!(review_res.findings[0].file_path, "src/calc.ts");
    assert!(GitRepo::new(ws.path()).head_commit().is_ok());
}

#[tokio::test]
async fn terminal_explain_and_fix_redacts_secrets_classifies_risk_and_always_requires_confirmation()
{
    let (base_url, captured) = spawn_fake_llm(|_path, _body| {
        openai_chat_json(
            &json!({
                "explanation": "Port 1460 is occupied by a stale dev server.",
                "rootCause": "EADDRINUSE on 127.0.0.1:1460",
                "suggestedCommand": "rm -rf ./dist && pnpm start"
            })
            .to_string(),
        )
    })
    .await;

    let provider = local_provider(&base_url);
    let transport = AiHttpTransport::default();
    let cancel = CancellationHandle::new();

    let res = explain_and_fix_terminal_output_live(
        &provider,
        "",
        None,
        "Error: listen EADDRINUSE: address already in use 127.0.0.1:1460\nAPI_KEY=sk-proj-secret123456789012345",
        Some("pnpm start"),
        Some(1),
        "zsh",
        "macos",
        Some("/tmp/project"),
        &transport,
        &cancel,
    )
    .await
    .expect("terminal explain fix");

    assert!(res.requires_confirmation);
    assert_eq!(res.risk, CommandRiskLevel::Destructive);
    assert_eq!(
        res.suggested_command.as_deref(),
        Some("rm -rf ./dist && pnpm start")
    );
    assert!(res.redacted_secrets >= 1);
    let sent = captured.lock().expect("lock")[0].body.clone();
    assert!(!sent.contains("sk-proj-secret123456789012345"));
    assert!(
        Value::from(res.explanation)
            .as_str()
            .unwrap_or("")
            .contains("1460")
    );
}

#[tokio::test]
async fn local_fim_and_next_edit_refuse_ssrf_redirects_and_oversized_responses() {
    use dc_core::DcErrorCode;

    // 1. Loopback server returning HTTP 302 redirect (attempting SSRF to metadata IP)
    let redirect_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind redirect server");
    let redirect_addr = redirect_listener.local_addr().expect("redirect addr");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = redirect_listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf).await;
                let resp = "HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });
    let redirect_base = format!("http://{redirect_addr}");
    let transport = AiHttpTransport::default();

    // detect_local_fim_models must reject 302 with PermissionDenied (never follow redirect!)
    let detect_err = detect_local_fim_models(Some(&redirect_base), &transport)
        .await
        .expect_err("302 redirect must be rejected on detect_local_fim_models");
    assert_eq!(detect_err.code, DcErrorCode::PermissionDenied);

    // Inline completion local FIM must reject 302 with PermissionDenied
    let fim_coord = InlineCompletionCoordinator::default();
    let fim_req = InlineCompletionRequest {
        request_id: "ssrf-fim-1".to_string(),
        buffer_id: "buf-ssrf".to_string(),
        file_path: "src/a.ts".to_string(),
        language: "typescript".to_string(),
        prefix: "const x = ".to_string(),
        suffix: ";".to_string(),
        mode: InlineCompletionMode::LocalFim,
        multiline: false,
        max_candidates: 1,
        model: Some("qwen2.5-coder:1.5b".to_string()),
        provider_id: None,
        base_url: Some(redirect_base.clone()),
        workspace_root: None,
        open_tabs: Vec::new(),
        recent_edits: Vec::new(),
        imports: Vec::new(),
        index_signatures: Vec::new(),
    };
    let fim_err = fim_coord
        .complete(&fim_req, None, &transport)
        .await
        .expect_err("302 redirect must be rejected on local FIM");
    assert_eq!(fim_err.code, DcErrorCode::PermissionDenied);

    // Local Next-Edit must reject 302 with PermissionDenied
    let ne_coord = NextEditCoordinator::default();
    let ne_req = NextEditRequest {
        request_id: "ssrf-ne-1".to_string(),
        buffer_id: "buf-ssrf".to_string(),
        file_path: "src/a.ts".to_string(),
        language: "typescript".to_string(),
        document_version: 1,
        caret_line: 1,
        caret_column: 1,
        window_start_line: 1,
        document_window: "const x = 1;".to_string(),
        recent_edits: Vec::new(),
        open_files: Vec::new(),
        mode: NextEditMode::LocalEditModel,
        model: Some("qwen2.5-coder:1.5b".to_string()),
        provider_id: None,
        base_url: Some(redirect_base),
        workspace_root: None,
    };
    let ne_err = ne_coord
        .predict(&ne_req, None, &transport, |_| Some(1))
        .await
        .expect_err("302 redirect must be rejected on local Next-Edit");
    assert_eq!(ne_err.code, DcErrorCode::PermissionDenied);

    // 2. Loopback server streaming > 4 MiB without Content-Length (chunked) -> must abort cleanly!
    let huge_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind oversized server");
    let huge_addr = huge_listener.local_addr().expect("huge addr");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = huge_listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf).await;
                let header = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
                if stream.write_all(header.as_bytes()).await.is_err() {
                    return;
                }
                let chunk_payload = vec![b'a'; 256 * 1024]; // 256 KiB per chunk
                let chunk_head = format!("{:x}\r\n", chunk_payload.len());
                // Stream 20 chunks = 5 MiB (> 4 MiB limit)
                for _ in 0..20 {
                    if stream.write_all(chunk_head.as_bytes()).await.is_err()
                        || stream.write_all(&chunk_payload).await.is_err()
                        || stream.write_all(b"\r\n").await.is_err()
                    {
                        return;
                    }
                }
                let _ = stream.write_all(b"0\r\n\r\n").await;
            });
        }
    });
    let huge_base = format!("http://{huge_addr}");

    let huge_detect_err = detect_local_fim_models(Some(&huge_base), &transport)
        .await
        .expect_err("oversized local discovery response must fail");
    assert_eq!(huge_detect_err.code, DcErrorCode::InvalidInput);

    let mut huge_fim_req = fim_req.clone();
    huge_fim_req.request_id = "huge-fim-1".to_string();
    huge_fim_req.base_url = Some(huge_base.clone());
    let huge_fim_err = fim_coord
        .complete(&huge_fim_req, None, &transport)
        .await
        .expect_err("oversized local FIM response must fail");
    assert_eq!(huge_fim_err.code, DcErrorCode::InvalidInput);

    let mut huge_ne_req = ne_req.clone();
    huge_ne_req.request_id = "huge-ne-1".to_string();
    huge_ne_req.base_url = Some(huge_base);
    let huge_ne_err = ne_coord
        .predict(&huge_ne_req, None, &transport, |_| Some(1))
        .await
        .expect_err("oversized local Next-Edit response must fail");
    assert_eq!(huge_ne_err.code, DcErrorCode::InvalidInput);
}
