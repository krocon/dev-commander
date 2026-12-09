use super::*;
use tempfile::TempDir;

#[test]
fn redacts_aws_github_openai_anthropic_and_pem_secrets_with_zero_leak() {
    let aws_key = "AKIAIOSFODNN7EXAMPLE";
    let aws_secret = "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY";
    let gh_token = "ghp_1234567890abcdefghijklmnopqrstuv";
    let openai_key = "sk-proj-OpenAiSecretValue987654321";
    let anthropic_key = "sk-ant-api03-AnthropicSecretValue999";
    let pem_body = "MIIEowIBAAKCAQEA7fakeKeyMaterialLine123456789";

    let raw = format!(
        "aws={aws_key}\nAWS_SECRET_ACCESS_KEY={aws_secret}\ngh={gh_token}\n\
             openai={openai_key}\nanthropic={anthropic_key}\n\
             -----BEGIN RSA PRIVATE KEY-----\n{pem_body}\n-----END RSA PRIVATE KEY-----\n\
             safe_line=hello"
    );

    let (redacted, count) = redact_agent_secrets(&raw);
    assert!(count >= 6, "expected at least 6 redactions, got {count}");
    for leaked in [
        aws_key,
        aws_secret,
        gh_token,
        openai_key,
        anthropic_key,
        pem_body,
    ] {
        assert!(
            !redacted.contains(leaked),
            "secret leaked after redaction: {leaked}"
        );
    }
    assert!(redacted.contains("[REDACTED]"));
    assert!(redacted.contains("[REDACTED_PEM_KEY]"));
    assert!(redacted.contains("safe_line=hello"));
}

#[test]
fn workspace_trust_blocks_shell_and_mcp_in_restricted_mode() {
    let ws = TempDir::new().expect("ws temp dir");
    let hist = TempDir::new().expect("hist temp dir");
    fs::write(ws.path().join("app.rs"), "pub fn run() {}\n").expect("write app.rs");

    // Even with Auto and user_approved=true, Restricted Mode MUST block shell & MCP!
    let mut engine =
        AgentSessionEngine::new(ws.path(), hist.path(), false, AgentApprovalPolicy::Auto)
            .expect("init untrusted engine");

    assert!(
        engine
            .authorize_tool(AgentToolKind::ReadFile, false)
            .is_ok()
    );
    assert!(
        engine
            .authorize_tool(AgentToolKind::RunShellCommand, true)
            .is_err()
    );
    assert!(engine.authorize_tool(AgentToolKind::McpTool, true).is_err());

    let result = engine
        .run_mock_agent_session("Add docs", &["app.rs".to_string()], true, false, 8_000)
        .expect("run mock session");

    assert!(
        result
            .blocked_tools
            .contains(&AgentToolKind::RunShellCommand)
    );
    assert!(result.blocked_tools.contains(&AgentToolKind::McpTool));
    assert!(result.events.iter().any(|e| matches!(
        e,
        AgentEvent::ToolCallBlocked {
            tool: AgentToolKind::RunShellCommand,
            ..
        }
    )));
}

#[test]
fn dcaiignore_and_secret_redaction_prevent_leaks_in_prompt_and_session() {
    let ws = TempDir::new().expect("ws temp dir");
    let hist = TempDir::new().expect("hist temp dir");
    fs::write(
        ws.path().join(DCAIIGNORE_FILE_NAME),
        "# Sensitive exclusions\n.env\nsecrets/\n*.pem\n",
    )
    .expect("write .dcaiignore");
    fs::create_dir_all(ws.path().join("secrets")).expect("mkdir secrets");
    fs::write(ws.path().join(".env"), "SECRET=super-secret-env").expect("write .env");
    fs::write(
        ws.path().join("secrets/prod.txt"),
        "prod_password=do-not-read",
    )
    .expect("write secrets/prod.txt");
    fs::write(
        ws.path().join("src.rs"),
        "const KEY: &str = \"sk-ant-api03-neverleakme\";\npub fn ok() {}\n",
    )
    .expect("write src.rs");

    let mut engine =
        AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Allowlist)
            .expect("init engine");

    assert!(engine.is_path_ignored(".env"));
    assert!(engine.is_path_ignored("secrets/prod.txt"));
    assert!(engine.is_path_ignored("certs/server.pem"));
    assert!(!engine.is_path_ignored("src.rs"));

    let err = engine
        .read_workspace_file_sanitized(".env")
        .expect_err(".env must be blocked by .dcaiignore");
    assert_eq!(err.code, DcErrorCode::PermissionDenied);

    let (sanitized, redactions) = engine
        .read_workspace_file_sanitized("src.rs")
        .expect("read src.rs");
    assert_eq!(redactions, 1);
    assert!(!sanitized.contains("sk-ant-api03-neverleakme"));

    let res = engine
        .run_mock_agent_session(
            "Audit module",
            &[
                ".env".to_string(),
                "secrets/prod.txt".to_string(),
                "src.rs".to_string(),
            ],
            true,
            false,
            4096,
        )
        .expect("run mock session");

    assert_eq!(res.budget.excluded_by_ignore, 2);
    assert!(res.budget.redacted_secrets >= 1);
    let events_json = serde_json::to_string(&res.events).expect("serialize events");
    assert!(!events_json.contains("super-secret-env"));
    assert!(!events_json.contains("do-not-read"));
    assert!(!events_json.contains("sk-ant-api03-neverleakme"));
}

#[test]
fn multi_file_changeset_checkpoint_and_restore_roundtrip() {
    let ws = TempDir::new().expect("ws temp dir");
    let hist = TempDir::new().expect("hist temp dir");
    let file_a = ws.path().join("src/a.ts");
    let file_b = ws.path().join("src/b.ts");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::write(&file_a, "export const a = 1;\n").expect("write a.ts");
    fs::write(&file_b, "export const b = 2;\n").expect("write b.ts");

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
        .expect("init engine");

    let mut change_set = AiChangeSet::new(
        "Refactor constants",
        "Update a.ts, keep b.ts rejected, add c.ts",
        vec![
            AiFilePatch::from_contents(
                "src/a.ts",
                "export const a = 1;\n",
                "export const a = 10;\n",
            ),
            AiFilePatch::from_contents(
                "src/b.ts",
                "export const b = 2;\n",
                "export const b = 20;\n",
            ),
            AiFilePatch::from_contents("src/c.ts", "", "export const c = 30;\n"),
        ],
    );

    assert!(change_set.set_file_status("src/a.ts", PatchReviewStatus::Accepted));
    assert!(change_set.set_file_status("src/b.ts", PatchReviewStatus::Rejected));
    assert!(change_set.set_file_status("src/c.ts", PatchReviewStatus::Accepted));

    let checkpoint = engine
        .apply_change_set(&mut change_set, Some("Before refactor"))
        .expect("apply change set");

    assert_eq!(
        change_set.checkpoint_id.as_deref(),
        Some(checkpoint.id.as_str())
    );
    assert_eq!(
        fs::read_to_string(&file_a).expect("read a"),
        "export const a = 10;\n"
    );
    assert_eq!(
        fs::read_to_string(&file_b).expect("read b"),
        "export const b = 2;\n"
    );
    assert_eq!(
        fs::read_to_string(ws.path().join("src/c.ts")).expect("read c"),
        "export const c = 30;\n"
    );

    let restored = engine
        .restore_checkpoint(&checkpoint.id)
        .expect("restore checkpoint");
    assert_eq!(restored, 2);
    assert_eq!(
        fs::read_to_string(&file_a).expect("read a restored"),
        "export const a = 1;\n"
    );
    assert!(
        !ws.path().join("src/c.ts").exists(),
        "newly created file must be removed on restore"
    );
}

#[test]
fn cancellation_stops_agent_session_and_blocks_apply() {
    let ws = TempDir::new().expect("ws temp dir");
    let hist = TempDir::new().expect("hist temp dir");
    fs::write(ws.path().join("demo.rs"), "fn main() {}\n").expect("write demo.rs");

    let mut engine =
        AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
            .expect("init engine");

    engine.cancel();
    let res = engine
        .run_mock_agent_session("Edit demo", &["demo.rs".to_string()], true, true, 4096)
        .expect("cancelled mock session");
    assert!(res.cancelled);
    assert!(res.change_set.is_none());

    let mut cs = AiChangeSet::new(
        "Should cancel",
        "desc",
        vec![AiFilePatch::from_contents(
            "demo.rs",
            "fn main() {}\n",
            "fn main() { println!(); }\n",
        )],
    );
    cs.accept_all();
    let err = engine
        .apply_change_set(&mut cs, None)
        .expect_err("apply must fail when cancelled");
    assert_eq!(err.code, DcErrorCode::Cancelled);
}

#[test]
fn ai_code_review_detects_security_bugs_perf_maintainability_and_missing_tests() {
    let rust_diff = concat!(
        "@@ -1,2 +1,7 @@\n",
        "+pub fn query_user(id: &str) -> String {\n",
        "+    let token = \"AKIAIOSFODNN7EXAMPLE\";\n",
        "+    let sql = format!(\"SELECT * FROM users WHERE id = '{}'\", id);\n",
        "+    for item in [1, 2] {\n",
        "+        let _ = sql.clone();\n",
        "+    }\n",
        "+    std::env::var(\"X\").unwrap()\n",
        "+}\n"
    );

    let findings = run_ai_code_review(rust_diff, "crates/dc-ai/src/demo.rs");
    assert!(
        findings
            .iter()
            .any(|f| f.category == ReviewCategory::Security
                && f.severity == ReviewSeverity::Critical)
    );
    assert!(findings.iter().any(|f| f.category == ReviewCategory::Bug));
    assert!(
        findings
            .iter()
            .any(|f| f.category == ReviewCategory::Performance)
    );
    assert!(
        findings
            .iter()
            .any(|f| f.category == ReviewCategory::MissingTest)
    );
    // Must never leak raw secret inside findings
    let serialized = serde_json::to_string(&findings).expect("serialize findings");
    assert!(!serialized.contains("AKIAIOSFODNN7EXAMPLE"));
}

#[test]
fn generates_rustdoc_tsdoc_and_jsdoc_comments() {
    let rust_doc = generate_doc_comment(
        "pub fn apply_discount(amount: f64, rate: f64) -> DcResult<f64> {",
        "rust",
        "apply_discount",
    );
    assert!(rust_doc.contains("/// # Arguments"));
    assert!(rust_doc.contains("`amount`"));
    assert!(rust_doc.contains("/// # Errors"));

    let ts_doc = generate_doc_comment(
        "export function formatPrice(cents: number, currency: string): string {",
        "ts",
        "formatPrice",
    );
    assert!(ts_doc.contains("@param cents"));
    assert!(ts_doc.contains("@returns Value of type `string`"));

    let js_doc = generate_doc_comment("function sum(a, b) {", "js", "sum");
    assert!(js_doc.contains("@param {*} a"));
    assert!(js_doc.contains("@returns"));
}

#[test]
fn terminal_ai_classifies_destructive_commands_and_always_requires_confirmation() {
    for destructive_goal in [
        "run rm -rf on build output",
        "git reset --hard last commit",
        "git push --force to origin",
        "DROP TABLE users",
    ] {
        let suggestion = suggest_terminal_command(destructive_goal, "zsh", "macos");
        assert_eq!(
            suggestion.risk,
            CommandRiskLevel::Destructive,
            "goal '{destructive_goal}' must be Destructive (got {:?} for '{}')",
            suggestion.risk,
            suggestion.command
        );
        assert!(
            suggestion.requires_confirmation,
            "Destructive command must ALWAYS require confirmation"
        );
    }

    let pwsh_find = suggest_terminal_command("find all large files over 10 MB", "pwsh", "windows");
    assert_eq!(pwsh_find.risk, CommandRiskLevel::ReadOnly);
    assert!(pwsh_find.command.contains("Get-ChildItem"));
    assert!(pwsh_find.requires_confirmation);

    let mac_find = suggest_terminal_command("find all large files over 10 MB", "zsh", "macos");
    assert_eq!(mac_find.risk, CommandRiskLevel::ReadOnly);
    assert!(mac_find.command.contains("find ."));
}

#[test]
fn codebase_qa_returns_verified_citations_and_honors_ignore_and_budget() {
    let ws = TempDir::new().expect("ws temp dir");
    fs::write(ws.path().join(DCAIIGNORE_FILE_NAME), "secret.env\n").expect("write ignore");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::write(
        ws.path().join("src/keymap.rs"),
        "// Keymap conflict resolver\npub fn detect_keymap_conflicts() {}\n",
    )
    .expect("write keymap.rs");
    fs::write(
        ws.path().join("secret.env"),
        "detect_keymap_conflicts=sk-proj-ShouldNeverBeCited",
    )
    .expect("write secret.env");

    let answer =
        answer_codebase_question_mock(ws.path(), "Where are keymap conflicts detected?", 16_000)
            .expect("answer codebase qa");

    assert!(!answer.citations.is_empty());
    assert_eq!(answer.citations[0].file_path, "src/keymap.rs");
    assert!(answer.citations[0].line >= 1);
    assert_eq!(answer.budget.excluded_by_ignore, 1);
    assert!(answer.budget.used_tokens > 0);
    assert_eq!(answer.budget.max_tokens, 16_000);
    assert!(!answer.answer.contains("secret.env"));

    let items = vec![
        ContextItem::new(
            "1",
            crate::models::ContextItemKind::OpenFile,
            "a.rs",
            Some("src/keymap.rs".to_string()),
            "token=ghp_abc1234567890",
            true,
        ),
        ContextItem::new(
            "2",
            crate::models::ContextItemKind::OpenFile,
            "secret.env",
            Some("secret.env".to_string()),
            "ignored",
            true,
        ),
    ];
    let rules = AiIgnoreRules::parse("secret.env\n");
    let budget = estimate_token_budget(&items, &rules, 8_192);
    assert_eq!(budget.excluded_by_ignore, 1);
    assert_eq!(budget.redacted_secrets, 1);
    assert!(budget.used_tokens > 0);
}

#[test]
fn selective_hunk_accept_and_reject_materializes_exact_partial_edit() {
    let original = "line1\nkeep1\nkeep2\nline4\n";
    let proposed = "line1_updated\nkeep1\nkeep2\nline4_updated\n";
    let mut patch = AiFilePatch::from_contents("src/sample.txt", original, proposed);

    assert_eq!(patch.hunks.len(), 2);
    let h1 = patch.hunks[0].id.clone();
    let h2 = patch.hunks[1].id.clone();

    assert!(patch.set_hunk_status(&h1, PatchReviewStatus::Accepted));
    assert!(patch.set_hunk_status(&h2, PatchReviewStatus::Rejected));
    assert_eq!(patch.status, PatchReviewStatus::Edited);

    let materialized = patch.materialize_accepted_content();
    assert_eq!(materialized, "line1_updated\nkeep1\nkeep2\nline4\n");
}

#[test]
fn approval_policies_and_path_traversal_guards_enforce_boundaries() {
    let ws = TempDir::new().expect("ws temp dir");
    let hist = TempDir::new().expect("hist temp dir");

    let strict = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("strict engine");
    assert_eq!(AgentApprovalPolicy::default(), AgentApprovalPolicy::Ask);
    assert!(
        strict
            .authorize_tool(AgentToolKind::ReadFile, false)
            .is_ok()
    );
    assert!(
        strict
            .authorize_tool(AgentToolKind::ProposeEdit, false)
            .is_err()
    );
    assert!(
        strict
            .authorize_tool(AgentToolKind::ProposeEdit, true)
            .is_ok()
    );
    assert!(
        strict
            .authorize_tool(AgentToolKind::RunShellCommand, false)
            .is_err()
    );
    assert!(
        strict
            .authorize_tool(AgentToolKind::RunShellCommand, true)
            .is_ok()
    );

    let sandbox_ok = SandboxStatus {
        available: true,
        backend: crate::sandbox::SandboxBackendKind::MacOsSeatbelt,
        label: "Test Sandbox".to_string(),
        isolates_filesystem: true,
        isolates_network: true,
        detail: "active".to_string(),
    };
    let sandbox_off = SandboxStatus::unavailable("no sandbox");

    let allowlist_active =
        AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Allowlist)
            .expect("allowlist engine")
            .with_sandbox_status(sandbox_ok.clone());
    assert!(
        allowlist_active
            .authorize_tool(AgentToolKind::ProposeEdit, false)
            .is_ok()
    );
    assert!(
        allowlist_active
            .authorize_tool(AgentToolKind::RunShellCommand, false)
            .is_err()
    );
    // Allowlisted non-shell prefix succeeds ONLY with active sandbox
    assert!(
        allowlist_active
            .authorize_command("cargo", &["test".to_string()], false)
            .is_ok()
    );
    // Path-qualified executables (e.g. ./git or /tmp/evil/git) MUST NEVER match bare allowlist names
    assert!(
        allowlist_active
            .authorize_command("./git", &["status".to_string()], false)
            .is_err()
    );
    assert!(
        allowlist_active
            .authorize_command(r"..\cargo", &["test".to_string()], false)
            .is_err()
    );
    // Shell interpreters and metacharacters are NEVER allowlisted
    assert!(
        allowlist_active
            .authorize_command("sh", &["-c".to_string(), "cargo test".to_string()], false)
            .is_err()
    );
    assert!(
        allowlist_active
            .authorize_command("cargo", &["test; rm -rf /".to_string()], false)
            .is_err()
    );

    // Without active sandbox, NEITHER allowlist NOR auto may auto-approve shell commands!
    let allowlist_no_sb =
        AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Allowlist)
            .expect("allowlist no sandbox")
            .with_sandbox_status(sandbox_off.clone());
    assert!(
        allowlist_no_sb
            .authorize_command("cargo", &["test".to_string()], false)
            .is_err()
    );

    let auto_no_sb =
        AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
            .expect("auto no sandbox")
            .with_sandbox_status(sandbox_off);
    assert_eq!(
        auto_no_sb.effective_approval_policy(),
        AgentApprovalPolicy::Ask
    );
    assert!(
        auto_no_sb
            .authorize_tool(AgentToolKind::RunShellCommand, false)
            .is_err()
    );
    assert!(
        auto_no_sb
            .authorize_command("cargo", &["test".to_string()], false)
            .is_err()
    );

    let auto_active =
        AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
            .expect("auto active sandbox")
            .with_sandbox_status(sandbox_ok);
    assert_eq!(
        auto_active.effective_approval_policy(),
        AgentApprovalPolicy::Auto
    );
    assert!(
        auto_active
            .authorize_command("cargo", &["test".to_string()], false)
            .is_ok()
    );

    let escape_err = strict
        .read_workspace_file_sanitized("../outside.txt")
        .expect_err("path traversal must fail");
    assert_eq!(escape_err.code, DcErrorCode::PermissionDenied);

    // ReDoS regression: pathological nested `**` glob must finish in milliseconds.
    let started = std::time::Instant::now();
    let pathological = "**/**/**/**/**/**/**/needle.txt";
    let haystack = format!("{}/nope.rs", "a/".repeat(40));
    assert!(!glob_match(pathological, &haystack));
    assert!(
        started.elapsed().as_millis() < 200,
        "glob_match took too long: {:?}",
        started.elapsed()
    );
}

#[test]
fn atomic_multi_file_apply_rolls_back_all_prior_writes_on_partial_failure() {
    let ws = TempDir::new().expect("ws temp dir");
    let hist = TempDir::new().expect("hist temp dir");
    let src_dir = ws.path().join("src");
    fs::create_dir_all(&src_dir).expect("mkdir src");
    let file1 = src_dir.join("first.rs");
    fs::write(&file1, "pub const V: u32 = 1;\n").expect("write first");
    // Make target #3 a directory so writing a file at that path fails deterministically on all OSes!
    let colliding_dir = src_dir.join("third_is_dir");
    fs::create_dir_all(&colliding_dir).expect("mkdir colliding_dir");

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Auto)
        .expect("init engine");

    let mut cs = AiChangeSet::new(
        "Atomic batch",
        "Should roll back file 1 and remove file 2 when file 3 fails",
        vec![
            AiFilePatch::from_contents(
                "src/first.rs",
                "pub const V: u32 = 1;\n",
                "pub const V: u32 = 99;\n",
            ),
            AiFilePatch::from_contents("src/second_new.rs", "", "pub fn created() {}\n"),
            AiFilePatch::from_contents("src/third_is_dir", "", "cannot overwrite directory\n"),
        ],
    );
    cs.accept_all();

    let err = engine
        .apply_change_set(&mut cs, Some("Before atomic batch"))
        .expect_err("write to directory target must fail");
    assert!(
        err.message.contains("rolled back"),
        "error should report rollback: {}",
        err.message
    );
    // File #1 MUST have its original content restored!
    assert_eq!(
        fs::read_to_string(&file1).expect("read first after rollback"),
        "pub const V: u32 = 1;\n"
    );
    // Newly created file #2 MUST have been removed during rollback!
    assert!(
        !src_dir.join("second_new.rs").exists(),
        "newly created second file must be removed on rollback"
    );
}

#[test]
fn pre_applied_acp_patch_reject_reverts_disk_partial_hunk_merges_and_checkpoint_restores_pre_write_state()
 {
    let ws = TempDir::new().expect("ws");
    let hist = TempDir::new().expect("hist");
    let src_dir = ws.path().join("src");
    fs::create_dir_all(&src_dir).expect("mkdir");

    // Multi-hunk file where an ACP agent already wrote both hunks to disk
    let original = "line1\nline2\nline3\nline4\nline5\nline6\nline7\nline8\nline9\nline10\n";
    let acp_written =
        "line1_EDITED\nline2\nline3\nline4\nline5\nline6\nline7\nline8\nline9\nline10_EDITED\n";
    let existing_file = src_dir.join("multi.txt");
    let new_file = src_dir.join("created_by_acp.txt");
    fs::write(&existing_file, acp_written).expect("write post-acp existing");
    fs::write(&new_file, "brand new content\n").expect("write post-acp new");

    let engine = AgentSessionEngine::new(ws.path(), hist.path(), true, AgentApprovalPolicy::Ask)
        .expect("engine");

    // 1. Partial hunk accept on pre_applied_on_disk file + reject newly created file
    let mut p1 = AiFilePatch::from_contents("src/multi.txt", original, acp_written);
    assert!(
        p1.hunks.len() >= 2,
        "expected at least 2 granular hunks, got {}",
        p1.hunks.len()
    );
    p1.pre_applied_on_disk = true;
    p1.existed_before = Some(true);
    let first_hunk_id = p1.hunks[0].id.clone();
    let second_hunk_id = p1.hunks[1].id.clone();
    p1.set_hunk_status(&first_hunk_id, PatchReviewStatus::Accepted);
    p1.set_hunk_status(&second_hunk_id, PatchReviewStatus::Rejected);

    let mut p2 = AiFilePatch::from_contents("src/created_by_acp.txt", "", "brand new content\n");
    p2.pre_applied_on_disk = true;
    p2.existed_before = Some(false);
    p2.set_all_status(PatchReviewStatus::Rejected);

    let mut cs = AiChangeSet::new("ACP Review", "ACP multi-hunk test", vec![p1, p2]);
    let cp = engine
        .apply_change_set(&mut cs, Some("ACP Partial Apply"))
        .expect("apply_change_set");

    // Disk reflects ONLY hunk 1 accepted (hunk 2 reverted), and rejected new file is deleted!
    let after_partial = fs::read_to_string(&existing_file).expect("read multi");
    assert!(after_partial.starts_with("line1_EDITED\n"));
    assert!(after_partial.ends_with("line10\n"));
    assert!(
        !new_file.exists(),
        "rejected newly created ACP file must be removed from disk"
    );

    // 2. Restoring the checkpoint MUST restore the PRE-ACP original content!
    let restored = engine
        .restore_checkpoint(&cp.id)
        .expect("restore_checkpoint");
    assert!(restored >= 1);
    assert_eq!(
        fs::read_to_string(&existing_file).expect("read after restore"),
        original
    );

    // 3. Full reject on a pre_applied_on_disk existing file restores original content on disk
    fs::write(&existing_file, acp_written).expect("rewrite post-acp");
    let mut p_rej = AiFilePatch::from_contents("src/multi.txt", original, acp_written);
    p_rej.pre_applied_on_disk = true;
    p_rej.existed_before = Some(true);
    p_rej.set_all_status(PatchReviewStatus::Rejected);
    let mut cs_rej = AiChangeSet::new("ACP Reject", "Revert all", vec![p_rej]);
    engine
        .apply_change_set(&mut cs_rej, Some("ACP Revert All"))
        .expect("apply reject");
    assert_eq!(
        fs::read_to_string(&existing_file).expect("read after full reject"),
        original
    );
}
