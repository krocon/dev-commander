//! Core, Diff, Shell, Docker, LSP, SQL, Security, Productivity, and Workbench Services
//! part of the IPC contract export (`export_ipc_types`).

use super::{TypeCollector, ser};
use dev_commander_ide_lib::ipc_dtos::{StaticServerInfo, WorkspaceSsrMatch};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) fn register_types(c: &mut TypeCollector) {
    // 1. IdeBackendApi / Core / Settings / Layout / Keymap / Workspace / Search / Packages
    c.register::<dc_core::AppInfo>();
    c.register::<StaticServerInfo>();
    c.register::<dc_core::IgnoreFileKind>();
    c.register::<dc_core::IgnoreFileStatus>();
    c.register::<dc_core::CopyReferenceOption>();
    c.register::<dc_core::ExternalTerminalProfile>();
    c.register::<dc_core::ExternalTerminalCommandSpec>();
    c.register::<dc_core::FileTypeOverrides>();
    c.register::<dc_core::SafeDeleteUsage>();
    c.register::<dc_core::SafeDeleteReport>();
    c.register::<dc_core::ThemeDescriptor>();
    c.register::<dc_core::UserTheme>();
    c.register::<dc_core::UserThemeDraft>();
    c.register::<dc_core::theme_studio::messages::StudioMsg>();
    c.register::<dc_core::theme_studio::messages::StudioHostMsg>();
    c.register::<dc_core::theme_studio::messages::StudioRelayEvent>();
    c.register::<dc_core::WorkspaceLayout>();
    c.register::<dc_core::KeymapConfig>();
    c.register::<dc_core::KeymapConflict>();
    c.register::<dc_core::WorkspaceState>();
    c.register::<dc_core::WorkspaceSearchOptions>();
    c.register::<dc_core::WorkspaceSearchHit>();
    c.register::<dc_core::ReplaceSummary>();
    c.register::<dc_core::WorkspaceFileEntry>();
    c.register::<dc_core::BookmarkEntry>();
    c.register::<dc_core::WorkspacePackagesReport>();
    c.register::<dc_core::GeneratedFile>();
    c.register::<dc_core::HistorySnapshot>();
    c.register::<dc_core::EditorConfigProps>();
    c.register::<dc_core::ReleaseStatusSnapshot>();
    c.register::<dc_core::UpdateCheckOutcome>();
    c.register::<dc_core::UpdateStageResult>();
    c.register::<dc_core::UpdateInstallRequest>();
    c.register::<dc_core::UpdateInstallOutcome>();
    c.register::<dc_core::WebViewCrashInput>();
    c.register::<dc_core::CrashReportPreview>();
    c.register::<dc_core::CrashReportExportResult>();
    c.register::<dc_core::CrashReportSubmitResult>();

    // 3. File-Compare / Diff
    c.register::<dc_diff::FullDiffResult>();
    c.register::<dc_diff::MergeResult>();
    c.register::<dc_diff::DirDiffEntry>();

    // 5. Shell Console
    c.register::<dc_shell::ShellProfile>();
    c.register::<dc_shell::SpawnShellRequest>();
    c.register::<dc_shell::ShellSessionInfo>();
    c.register::<dc_shell::ShellOutputChunk>();

    // 6. Docker
    c.register::<dc_docker::DaemonStatus>();
    c.register::<dc_docker::ContainerInfo>();
    c.register::<dc_docker::ContainerRunRequest>();
    c.register::<dc_docker::ComposeProject>();
    c.register::<dc_docker::RegistryConfig>();

    // 7. LSP
    c.register::<dc_lsp::DetectedServer>();
    c.register::<dc_lsp::PositionEncoding>();
    c.register::<dc_lsp::LspServerStatus>();
    c.register::<dc_lsp::LspServerCapabilitiesSummary>();
    c.register::<dc_lsp::LspDiagnostic>();
    c.register::<dc_lsp::LspPullDiagnosticsResult>();
    c.register::<dc_lsp::LspWorkspaceDiagnosticsResult>();
    c.register::<dc_lsp::LspLocation>();
    c.register::<dc_lsp::LspCompletionList>();
    c.register::<dc_lsp::LspHover>();
    c.register::<dc_lsp::LspCodeAction>();
    c.register::<dc_lsp::LspInlayHint>();
    c.register::<dc_lsp::LspSignatureHelp>();
    c.register::<dc_lsp::LspPrepareRenameResult>();
    c.register::<dc_lsp::LspCodeLens>();
    c.register::<dc_lsp::LspDocumentSymbol>();
    c.register::<dc_lsp::LspSymbolInformation>();
    c.register::<dc_lsp::LspCallHierarchyResult>();
    c.register::<dc_lsp::LspTypeHierarchyResult>();
    c.register::<dc_lsp::LspLinkedEditingRanges>();
    c.register::<dc_lsp::LspDocumentHighlight>();
    c.register::<dc_lsp::LspFoldingRange>();
    c.register::<dc_lsp::LspSelectionRange>();
    c.register::<dc_lsp::LspDocumentLink>();
    c.register::<dc_lsp::LspDocumentChangeStep>();
    c.register::<dc_lsp::LspResourceOperationKind>();
    c.register::<dc_lsp::LspWorkspaceEdit>();
    c.register::<dc_lsp::LspWorkspaceEditPreview>();
    c.register::<dc_lsp::LspDecodedSemanticToken>();

    // 8. SQL / Database
    c.register::<dc_sql::ConnectionTestResult>();
    c.register::<dc_sql::DatabaseSchema>();
    c.register::<dc_sql::QueryResult>();

    // 14. Security Center & Diagnostics
    c.register::<dc_core::WorkspaceTrustState>();
    c.register::<dc_core::TrustDecision>();
    c.register::<dc_core::TrustPromptState>();
    c.register::<dc_core::SecretFinding>();
    c.register::<dc_core::DependencyVulnerability>();
    c.register::<dc_core::DependencyAuditReport>();
    c.register::<dc_core::ProcessResourceSnapshot>();
    c.register::<dc_core::LogEntry>();
    c.register::<dc_core::RecoveryBufferEntry>();
    c.register::<dc_core::BackupGenerationEntry>();
    c.register::<dc_core::EnvProfile>();
    c.register::<dc_core::DiscoveredBuildTarget>();

    // 17. Productivity
    c.register::<dc_core::ScratchFileEntry>();
    c.register::<dc_core::TodoEntry>();
    c.register::<WorkspaceSsrMatch>();
    c.register::<dc_core::SafeMovePreview>();

    // 18. Workbench Services
    c.register::<dc_core::WorkspaceTask>();
    c.register::<dc_core::ListeningPortInfo>();
    c.register::<dc_core::ProfileStoreState>();
}

pub(super) fn ide_backend_fixtures() -> Result<Value, String> {
    let app_info = dc_core::AppInfo {
        name: "Dev Commander".to_string(),
        version: "1.0.0".to_string(),
        os: "macos".to_string(),
        arch: "aarch64".to_string(),
        tauri_version: "2.13.0".to_string(),
    };
    let theme = dc_core::builtin_themes()
        .into_iter()
        .next()
        .ok_or_else(|| "builtin_themes() returned empty list".to_string())?;
    let layout = dc_core::WorkspaceLayout::default();
    let keymap = dc_core::KeymapConfig::with_profile(dc_core::KeymapProfileId::WebstormMacos);
    let ide_safe_delete = dc_core::SafeDeleteReport {
        target_path: "/workspace/src/legacy.ts".to_string(),
        can_safely_delete: false,
        usages: vec![dc_core::SafeDeleteUsage {
            file_path: "/workspace/src/app.ts".to_string(),
            rel_path: "src/app.ts".to_string(),
            line: 2,
            column: 10,
            line_text: "import { legacy } from './legacy';".to_string(),
            reference_kind: "import".to_string(),
        }],
    };
    let ide_create_gist_result = dc_git::CreateGistResult {
        id: "gist-1".to_string(),
        url: "https://gist.github.com/user/gist-1".to_string(),
        provider: dc_git::GistProvider::GitHubGist,
        visibility: dc_git::GistVisibility::Secret,
        file_name: "math.ts".to_string(),
        is_mock: false,
    };
    Ok(json!({
        "appInfo": ser(&app_info)?,
        "theme": ser(&theme)?,
        "layout": ser(&layout)?,
        "keymap": ser(&keymap)?,
        "safeDeleteReport": ser(&ide_safe_delete)?,
        "createGistResult": ser(&ide_create_gist_result)?,
    }))
}

pub(super) fn diff_fixtures() -> Result<Value, String> {
    let diff_result = dc_diff::compute_diff(
        "const a = 1;\nconst b = 2;\n",
        "const a = 1;\nconst b = 3;\n",
        &dc_diff::DiffOptions::default(),
    );
    let merge_result = dc_diff::merge_three_way("a\nb\n", "a\nleft\n", "a\nright\n");
    Ok(json!({
        "fullDiffResult": ser(&diff_result)?,
        "mergeResult": ser(&merge_result)?,
    }))
}

pub(super) fn git_status_fixtures() -> Result<Value, String> {
    let git_status = dc_git::GitStatusSummary {
        branch: Some("main".to_string()),
        head_hash: Some("abcdef1234567890".to_string()),
        detached: false,
        ahead: 1,
        behind: 0,
        files: vec![dc_git::WorkingTreeFile {
            path: "src/math.ts".to_string(),
            old_path: None,
            status: dc_git::FileStatusKind::Modified,
            staged: true,
            unstaged: false,
        }],
        has_conflicts: false,
    };
    Ok(json!({
        "status": ser(&git_status)?,
    }))
}

pub(super) fn shell_fixtures() -> Result<Value, String> {
    let shell_profile = dc_shell::ShellProfile {
        id: "zsh".to_string(),
        label: "Zsh".to_string(),
        kind: dc_shell::ShellKind::Shell,
        command: "/bin/zsh".to_string(),
        args: vec!["-l".to_string()],
        available: true,
        custom: false,
        env: None,
    };
    let shell_session = dc_shell::ShellSessionInfo {
        session_id: "sess-1".to_string(),
        profile_id: "zsh".to_string(),
        command: "/bin/zsh".to_string(),
        cwd: "/workspace".to_string(),
        cols: 120,
        rows: 32,
        pid: Some(4242),
    };
    Ok(json!({
        "profile": ser(&shell_profile)?,
        "sessionInfo": ser(&shell_session)?,
    }))
}

pub(super) fn workspace_fixtures() -> Result<(Value, Value, Value), String> {
    let workspace_state = dc_core::WorkspaceState {
        open_projects: vec![dc_core::ProjectMetadata {
            id: "proj-1".to_string(),
            name: "sample".to_string(),
            root_path: "/workspace/sample".to_string(),
            monogram: "SA".to_string(),
            accent_color: "#4a88ff".to_string(),
            marks: BTreeMap::new(),
        }],
        active_project_id: Some("proj-1".to_string()),
        recent_projects: Vec::new(),
    };
    let search_hit = dc_core::WorkspaceSearchHit {
        file_path: "/workspace/src/math.ts".to_string(),
        rel_path: "src/math.ts".to_string(),
        line_number: 3,
        column: 17,
        end_column: 20,
        line_text: "export function add(a: number, b: number): number {".to_string(),
        matched_text: "add".to_string(),
    };
    let packages_report = dc_core::WorkspacePackagesReport {
        package_manager: dc_core::PackageManagerKind::Pnpm,
        is_monorepo: true,
        workspace_globs: vec!["packages/*".to_string()],
        packages: Vec::new(),
    };
    Ok((
        json!({ "state": ser(&workspace_state)? }),
        json!({ "hit": ser(&search_hit)? }),
        json!({ "report": ser(&packages_report)? }),
    ))
}

pub(super) fn docker_fixtures() -> Result<Value, String> {
    let docker_daemon = dc_docker::DaemonStatus {
        available: true,
        runtime: dc_docker::DaemonRuntime::DockerDesktop,
        socket_path: Some("/var/run/docker.sock".to_string()),
        version: Some("27.1.0".to_string()),
        message: "Docker daemon ready".to_string(),
    };
    let docker_container = dc_docker::ContainerInfo {
        id: "abcdef1234567890".to_string(),
        short_id: "abcdef123456".to_string(),
        name: "pg-dev".to_string(),
        image: "postgres:16".to_string(),
        state: dc_docker::ContainerState::Running,
        status: "Up 2 minutes".to_string(),
        ports: vec!["5432/tcp".to_string()],
        created_at: "2026-12-08T12:00:00Z".to_string(),
        compose_project: Some("dev".to_string()),
        compose_service: Some("db".to_string()),
    };
    Ok(json!({
        "daemonStatus": ser(&docker_daemon)?,
        "container": ser(&docker_container)?,
    }))
}

pub(super) fn lsp_fixtures() -> Result<Value, String> {
    let lsp_status = dc_lsp::LspServerStatus {
        kind: dc_lsp::LspServerKind::RustAnalyzer,
        server_id: Some("rust-analyzer".to_string()),
        name: "rust-analyzer".to_string(),
        version: Some("0.3.2300".to_string()),
        state: dc_lsp::LspServerState::Ready,
        binary_path: Some("/usr/local/bin/rust-analyzer".to_string()),
        workspace_root: Some("/workspace".to_string()),
        position_encoding: dc_lsp::PositionEncoding::Utf8,
        progress: None,
        message: Some("Ready".to_string()),
        restart_count: 0,
    };
    let lsp_diagnostic = dc_lsp::LspDiagnostic {
        uri: "file:///workspace/src/lib.rs".to_string(),
        range: dc_lsp::LspRange {
            start: dc_lsp::LspPosition { line: 3, column: 5 },
            end: dc_lsp::LspPosition {
                line: 3,
                column: 13,
            },
        },
        severity: dc_lsp::DiagnosticSeverity::Error,
        code: Some("E0308".to_string()),
        source: Some("rustc".to_string()),
        server_kind: Some(dc_lsp::LspServerKind::RustAnalyzer),
        message: "mismatched types".to_string(),
        tags: Vec::new(),
    };
    Ok(json!({
        "status": ser(&lsp_status)?,
        "diagnostic": ser(&lsp_diagnostic)?,
    }))
}

pub(super) fn database_fixtures() -> Result<Value, String> {
    let sql_test = dc_sql::ConnectionTestResult {
        ok: true,
        dialect: dc_sql::SqlDialect::Sqlite,
        server_version: Some("3.46.0".to_string()),
        elapsed_ms: 4,
        message: "Connected".to_string(),
        warnings: Vec::new(),
    };
    let sql_query = dc_sql::QueryResult {
        columns: vec!["id".to_string(), "name".to_string()],
        rows: vec![vec![
            dc_sql::SqlCellValue::Integer(1),
            dc_sql::SqlCellValue::Text("alpha".to_string()),
        ]],
        total_rows_returned: 1,
        truncated: false,
        elapsed_ms: 2,
        affected_rows: 0,
    };
    Ok(json!({
        "testResult": ser(&sql_test)?,
        "queryResult": ser(&sql_query)?,
    }))
}

pub(super) fn security_center_fixtures() -> Result<Value, String> {
    let trust_state = dc_core::WorkspaceTrustState {
        trusted_folders: vec!["/workspace/trusted".to_string()],
        restricted_folders: vec!["/workspace/untrusted".to_string()],
        trust_all: false,
    };
    let secret_finding = dc_core::SecretFinding {
        file_path: "src/config.ts".to_string(),
        line: 5,
        column: 12,
        rule_id: "aws-access-key".to_string(),
        description: "AWS Access Key ID".to_string(),
        severity: dc_core::VulnerabilitySeverity::High,
        redacted_preview: "AKIA************MPLE".to_string(),
    };
    let dep_audit = dc_core::DependencyAuditReport {
        vulnerabilities: vec![dc_core::DependencyVulnerability {
            package_name: "demo-pkg".to_string(),
            installed_version: "1.0.0".to_string(),
            advisory_id: "GHSA-0000-0000-0000".to_string(),
            title: "Prototype pollution".to_string(),
            severity: dc_core::VulnerabilitySeverity::High,
            fixed_version: Some("1.0.1".to_string()),
            url: Some("https://github.com/advisories/GHSA-0000-0000-0000".to_string()),
            source: "pnpm-audit".to_string(),
            license: Some("MIT".to_string()),
        }],
        tools_executed: vec!["pnpm audit".to_string()],
        warnings: Vec::new(),
        offline_or_unavailable: false,
    };
    let process_snapshot = dc_core::ProcessResourceSnapshot {
        pid: 1234,
        name: "dev-commander-ide".to_string(),
        subsystem: "ide".to_string(),
        cpu_percent: 2.5,
        rss_kb: 131_072,
        uptime_secs: 60,
        command: "dev-commander-ide".to_string(),
    };
    let log_entry = dc_core::LogEntry {
        timestamp_ms: 1_733_500_000_000,
        level: dc_core::LogLevel::Info,
        subsystem: "security".to_string(),
        message: "Workspace trust verified".to_string(),
    };
    let recovery_entry = dc_core::RecoveryBufferEntry {
        buffer_id: "buf-rec-1".to_string(),
        file_path: Some("/workspace/src/app.ts".to_string()),
        title: "app.ts".to_string(),
        is_untitled: false,
        content: "export const recovered = true;\n".to_string(),
        encoding: "utf-8".to_string(),
        cursor_line: 1,
        cursor_col: 1,
        saved_at_ms: 1_733_500_000_000,
        content_sha256: "abcdef0123456789".to_string(),
    };
    let backup_entry = dc_core::BackupGenerationEntry {
        id: "bk-1".to_string(),
        created_at_ms: 1_733_500_000_000,
        label: "Pre-upgrade".to_string(),
        files: vec!["settings.json".to_string()],
        total_bytes: 2048,
        backup_dir: "/tmp/backups/bk-1".to_string(),
    };
    let env_profile = dc_core::EnvProfile {
        name: ".env.local".to_string(),
        source_file: Some("/workspace/.env.local".to_string()),
        entries: vec![dc_core::EnvVarEntry {
            key: "API_TOKEN".to_string(),
            value: "secret-value".to_string(),
            display_value: "******".to_string(),
            is_secret: true,
            line: 1,
            comment: None,
        }],
    };
    let build_target = dc_core::DiscoveredBuildTarget {
        id: "make:build".to_string(),
        name: "make build".to_string(),
        system: dc_core::BuildSystemKind::Make,
        command: "make".to_string(),
        args: vec!["build".to_string()],
        source_file: "Makefile".to_string(),
        line: 1,
        description: Some("Build workspace".to_string()),
        problem_matcher: "$gcc".to_string(),
    };
    Ok(json!({
        "trustState": ser(&trust_state)?,
        "secretFinding": ser(&secret_finding)?,
        "auditReport": ser(&dep_audit)?,
        "processSnapshot": ser(&process_snapshot)?,
        "logEntry": ser(&log_entry)?,
        "recoveryBuffer": ser(&recovery_entry)?,
        "backupGeneration": ser(&backup_entry)?,
        "envProfile": ser(&env_profile)?,
        "buildTarget": ser(&build_target)?,
    }))
}

pub(super) fn productivity_fixtures() -> Result<Value, String> {
    let scratch_entry = dc_core::ScratchFileEntry {
        name: "scratch-1.ts".to_string(),
        path: "/tmp/scratches/scratch-1.ts".to_string(),
        language: "typescript".to_string(),
        byte_len: 32,
        modified_ms: 1_733_500_000_000,
    };
    let todo_entry = dc_core::TodoEntry {
        file_path: "src/app.ts".to_string(),
        line: 9,
        end_line: 9,
        column: 3,
        tag: "TODO".to_string(),
        text: "Refactor helper".to_string(),
        continuation_lines: Vec::new(),
    };
    let ssr_match = WorkspaceSsrMatch {
        file_path: "/workspace/src/app.ts".to_string(),
        match_item: dc_editor_core::SsrMatch {
            file_path: Some("/workspace/src/app.ts".to_string()),
            line: 4,
            start_col: 3,
            end_col: 20,
            matched_text: "console.log(val)".to_string(),
            captures: BTreeMap::from([("ARG".to_string(), "val".to_string())]),
            replacement_preview: "logger.debug(val)".to_string(),
        },
    };
    let safe_move = dc_core::SafeMovePreview {
        old_path: "/workspace/src/old.ts".to_string(),
        new_path: "/workspace/src/new.ts".to_string(),
        edits: vec![dc_core::ImportUpdateEdit {
            file_path: "/workspace/src/app.ts".to_string(),
            rel_path: "src/app.ts".to_string(),
            line: 1,
            old_import: "./old".to_string(),
            new_import: "./new".to_string(),
            line_before: "import { x } from './old';".to_string(),
            line_after: "import { x } from './new';".to_string(),
        }],
        affected_files: 1,
        history_snapshot_ids: Vec::new(),
    };
    Ok(json!({
        "scratch": ser(&scratch_entry)?,
        "todo": ser(&todo_entry)?,
        "ssrMatch": ser(&ssr_match)?,
        "safeMove": ser(&safe_move)?,
    }))
}

pub(super) fn workbench_services_fixtures() -> Result<Value, String> {
    let keymap = dc_core::KeymapConfig::with_profile(dc_core::KeymapProfileId::WebstormMacos);
    let workspace_task = dc_core::WorkspaceTask {
        id: "task-build".to_string(),
        label: "Build".to_string(),
        command: "pnpm".to_string(),
        args: vec!["build".to_string()],
        cwd: Some("/workspace".to_string()),
        task_type: "shell".to_string(),
        group: Some("build".to_string()),
        is_background: false,
        depends_on: Vec::new(),
        problem_matcher: Vec::new(),
        source: "tasks.json".to_string(),
    };
    let listening_port = dc_core::ListeningPortInfo {
        port: 1460,
        protocol: "tcp".to_string(),
        address: "127.0.0.1".to_string(),
        pid: Some(4321),
        process_name: "node".to_string(),
        url: "http://127.0.0.1:1460".to_string(),
    };
    let profile_store = dc_core::ProfileStoreState::with_keymap_profile(keymap.active_profile);
    Ok(json!({
        "task": ser(&workspace_task)?,
        "port": ser(&listening_port)?,
        "profileStore": ser(&profile_store)?,
    }))
}
