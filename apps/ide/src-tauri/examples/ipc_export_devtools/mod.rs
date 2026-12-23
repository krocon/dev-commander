//! Debug, Test Runner, HTTP Client, Extensions/Marketplace, Language Packs & LSP Registry,
//! Code Analysis, Architecture, Web Studio/DevTools, Profiler, and Request DTO fixtures
//! for `export_ipc_types`.

use super::{TypeCollector, ser};
use dev_commander_ide_lib::ipc_dtos::{ArchRulesCheckResult, WasmSecurityProbeResult};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(super) fn register_types(c: &mut TypeCollector) {
    // 10. Debug
    c.register::<dc_debug::AdapterTransportKind>();
    c.register::<dc_debug::DapCapabilities>();
    c.register::<dc_debug::DetectedDebugAdapter>();
    c.register::<dc_debug::DebugAdapterArchiveKind>();
    c.register::<dc_debug::DebugAdapterManifestArtifact>();
    c.register::<dc_debug::DebugAdapterManifestEntry>();
    c.register::<dc_debug::DebugAdapterRegistryStatus>();
    c.register::<dc_debug::DebugAdapterInstallStage>();
    c.register::<dc_debug::DebugAdapterInstallProgress>();
    c.register::<dc_debug::DebugAdapterInstallResult>();
    c.register::<dc_debug::LaunchConfiguration>();
    c.register::<dc_debug::ZeroConfigLaunchRequest>();
    c.register::<dc_debug::BreakpointSpec>();
    c.register::<dc_debug::DebugSessionSnapshot>();
    c.register::<dc_debug::DebugVariable>();
    c.register::<dc_debug::OsProcessInfo>();

    // 11. Test Runner (Prompt 025 polyglot runners + structured agent test loop)
    c.register::<dc_test::TestDiscoveryResult>();
    c.register::<dc_test::TestRunRequest>();
    c.register::<dc_test::TestRunSummary>();
    c.register::<dc_test::CoverageReport>();
    c.register::<dc_test::TestRunnerDescriptor>();
    c.register::<dc_test::StructuredTestRunReport>();

    // 12. HTTP Client & API Explorer
    c.register::<dc_http::HttpDocument>();
    c.register::<dc_http::HttpResponseData>();
    c.register::<dc_http::HttpHistoryEntry>();
    c.register::<dc_http::ApiExplorerTree>();

    // 13. Extensions & Marketplace
    c.register::<dc_ext::InstalledExtension>();
    c.register::<dc_ext::MarketplaceListing>();
    c.register::<dc_ext::MarketplaceSearchResult>();
    c.register::<dc_ext::InstalledPackageLock>();
    c.register::<dc_ext::InstalledVsixResult>();
    c.register::<dc_ext::InstalledLanguagePackResult>();
    c.register::<dc_ext::SandboxHostState>();
    c.register::<WasmSecurityProbeResult>();

    // 13b. Language Packs & LSP Registry / Custom Servers (Prompt 019)
    c.register::<dc_editor_core::GrammarRuntimeKind>();
    c.register::<dc_editor_core::LanguagePackSource>();
    c.register::<dc_editor_core::LanguageFileAssociations>();
    c.register::<dc_editor_core::LanguageGrammarSpec>();
    c.register::<dc_editor_core::LanguageQueryPaths>();
    c.register::<dc_editor_core::LanguageEditorConfig>();
    c.register::<dc_editor_core::LanguagePackManifest>();
    c.register::<dc_editor_core::LanguagePackStatus>();
    c.register::<dc_editor_core::LanguagePackSuggestion>();
    c.register::<dc_lsp::LspArchiveKind>();
    c.register::<dc_lsp::LspInstallStrategy>();
    c.register::<dc_lsp::LspRegistryArtifact>();
    c.register::<dc_lsp::LspRegistryEntry>();
    c.register::<dc_lsp::InstalledLspServerLock>();
    c.register::<dc_lsp::LspRegistryServerStatus>();
    c.register::<dc_lsp::LspInstallStage>();
    c.register::<dc_lsp::LspInstallProgress>();
    c.register::<dc_lsp::LspInstallResult>();
    c.register::<dc_lsp::CustomLspServerSpec>();
    c.register::<dc_lsp::ProjectLspServerEntry>();
    c.register::<dc_lsp::CustomLspServersSnapshot>();

    // 15. Code Analysis & Indexer
    c.register::<dc_index::IndexStats>();
    c.register::<dc_index::IndexProgressEvent>();
    c.register::<dc_index::SymbolQueryHit>();
    c.register::<dc_index::FullTextQueryHit>();
    c.register::<dc_index::FileMetricsSummary>();
    c.register::<dc_index::CodeCloneGroup>();
    c.register::<dc_index::DeadCodeIssue>();
    c.register::<dc_index::CodeChunkRecord>();
    c.register::<dc_index::EmbeddingProviderKind>();
    c.register::<dc_index::EmbeddingConfig>();
    c.register::<dc_index::SemanticIndexMode>();
    c.register::<dc_index::SemanticIndexStatus>();
    c.register::<dc_index::HybridSearchHit>();
    c.register::<dc_index::HybridSearchResult>();

    // 16. Architecture
    c.register::<dc_arch::ArchGraphReport>();
    c.register::<dc_arch::ImpactAnalysisReport>();
    c.register::<ArchRulesCheckResult>();

    // 19. Web Studio / DevTools
    c.register::<dc_devtools::DevToolsSnapshot>();
    c.register::<dc_devtools::DomNodeSnapshot>();
    c.register::<dc_devtools::CdpStreamMessage>();
    c.register::<dc_devtools::CdpTargetInfo>();
    c.register::<dc_devtools::CdpEvalResult>();

    // 20. Profiler
    c.register::<dc_profile::HeapSnapshotDeltaRow>();
    c.register::<dc_profile::IdeSelfProfileReport>();
}

fn debug_breakpoint_fixture() -> dc_debug::BreakpointSpec {
    dc_debug::BreakpointSpec {
        id: "bp-1".to_string(),
        file_path: "/workspace/scripts/debug-target.mjs".to_string(),
        line: 2,
        column: None,
        condition: None,
        hit_condition: None,
        log_message: None,
        enabled: true,
        group: None,
        verified: true,
        message: None,
        adapter_id: Some(1),
        hit_count: 0,
    }
}

pub(super) fn debug_fixtures() -> Result<Value, String> {
    let debug_adapter = dc_debug::DetectedDebugAdapter {
        kind: dc_debug::DebugAdapterKind::Node,
        name: "vscode-js-debug".to_string(),
        command: PathBuf::from("/usr/local/bin/node"),
        args: vec![
            "dapDebugServer.js".to_string(),
            "0".to_string(),
            "127.0.0.1".to_string(),
        ],
        source: dc_debug::AdapterDiscoverySource::IdeManaged,
        transport: dc_debug::AdapterTransportKind::TcpServer,
        env: BTreeMap::new(),
        available: true,
        adapter_id: Some("vscode-js-debug".to_string()),
        version: Some("1.140.1".to_string()),
        description: Some("Node.js / TypeScript TCP DAP adapter".to_string()),
    };
    let debug_registry_status = dc_debug::DebugAdapterRegistryStatus {
        id: "vscode-js-debug".to_string(),
        display_name: "JavaScript / TypeScript Debugger (vscode-js-debug)".to_string(),
        adapter_kinds: vec![
            dc_debug::DebugAdapterKind::Node,
            dc_debug::DebugAdapterKind::Browser,
        ],
        languages: vec!["javascript".to_string(), "typescript".to_string()],
        version: "1.140.1".to_string(),
        installed_version: Some("1.140.1".to_string()),
        license: "MIT".to_string(),
        homepage: "https://github.com/microsoft/vscode-js-debug".to_string(),
        description: "Microsoft official DAP server".to_string(),
        transport: dc_debug::AdapterTransportKind::TcpServer,
        installed: true,
        managed_by_ide: true,
        supports_auto_install: true,
        download_url: Some(
            "https://github.com/microsoft/vscode-js-debug/releases/download/v1.140.1/js-debug-dap-v1.140.1.tar.gz"
                .to_string(),
        ),
        download_sha256: Some(
            "c72fab31bcbfdce6ad1f42adfd28eff8d4681dd3b03b5e2e6f9e72e6f9927faf".to_string(),
        ),
        requires_runtime: Some("node".to_string()),
        runtime_available: true,
        source: Some(dc_debug::AdapterDiscoverySource::IdeManaged),
        resolved_command: Some("/usr/local/bin/node dapDebugServer.js 0 127.0.0.1".to_string()),
        install_hint: "Install via Dev Commander Adapter Registry.".to_string(),
    };
    let debug_breakpoint = debug_breakpoint_fixture();
    let debug_session_snapshot = dc_debug::DebugSessionSnapshot {
        session_id: "dbg-1".to_string(),
        parent_session_id: None,
        child_session_ids: vec!["dbg-2".to_string()],
        name: "Node Debug Target".to_string(),
        adapter_kind: dc_debug::DebugAdapterKind::Node,
        state: dc_debug::DebugSessionState::Paused,
        active_thread_id: Some(1),
        active_frame_id: Some(1),
        stop_reason: Some("breakpoint".to_string()),
        active_file: Some("/workspace/scripts/debug-target.mjs".to_string()),
        active_line: Some(2),
        threads: Vec::new(),
        stack_frames: Vec::new(),
        scopes: Vec::new(),
        breakpoints: vec![debug_breakpoint],
        breakpoints_muted: false,
        exception_filters: Vec::new(),
        inline_values: Vec::new(),
        capabilities: dc_debug::DapCapabilities::default(),
    };
    Ok(json!({
        "adapter": ser(&debug_adapter)?,
        "registryStatus": ser(&debug_registry_status)?,
        "sessionSnapshot": ser(&debug_session_snapshot)?,
    }))
}

pub(super) fn test_fixtures() -> Result<Value, String> {
    let test_discovery = dc_test::TestDiscoveryResult {
        workspace_root: "/workspace".to_string(),
        frameworks: vec![dc_test::DetectedFramework {
            framework: dc_test::TestFramework::Vitest,
            runner_id: None,
            config_path: "vitest.config.ts".to_string(),
            root_dir: "/workspace".to_string(),
        }],
        roots: Vec::new(),
        total_files: 1,
        total_suites: 1,
        total_tests: 2,
    };
    let test_summary = dc_test::TestRunSummary {
        run_id: "run-1".to_string(),
        framework: Some(dc_test::TestFramework::Vitest),
        total: 2,
        passed: 2,
        failed: 0,
        skipped: 0,
        errors: 0,
        duration_ms: 145,
        cancelled: false,
    };
    Ok(json!({
        "discovery": ser(&test_discovery)?,
        "summary": ser(&test_summary)?,
    }))
}

pub(super) fn http_client_fixtures() -> Result<Value, String> {
    let http_doc = dc_http::parse_http_document(
        "### Health\nGET http://127.0.0.1:8080/health\nAccept: application/json\n",
    );
    Ok(json!({
        "document": ser(&http_doc)?,
    }))
}

pub(super) fn extensions_fixtures() -> Result<Value, String> {
    let ext_installed = dc_ext::InstalledExtension {
        manifest: dc_ext::ExtensionManifest {
            id: "acme.lang-pack".to_string(),
            name: "Lang Pack".to_string(),
            version: "1.0.0".to_string(),
            publisher: "acme".to_string(),
            description: "Language support".to_string(),
            license: "MIT".to_string(),
            icon: None,
            readme_path: None,
            categories: vec!["Programming Languages".to_string()],
            engines: dc_ext::ExtensionEngines {
                dev_commander: ">=1.0.0".to_string(),
            },
            permissions: vec![dc_ext::ExtensionPermission::WorkspaceRead],
            ..dc_ext::ExtensionManifest::default()
        },
        source: dc_ext::ExtensionSource::BuiltIn,
        enabled: true,
        install_dir: Some("/extensions/acme.lang-pack".to_string()),
        readme_markdown: None,
        issues: Vec::new(),
        valid: true,
    };
    Ok(json!({
        "installed": ser(&ext_installed)?,
    }))
}

pub(super) fn code_analysis_fixtures() -> Result<Value, String> {
    let file_metrics = dc_index::FileMetricsSummary {
        rel_path: "src/math.ts".to_string(),
        language: "typescript".to_string(),
        total_lines: 20,
        sloc: 16,
        comment_lines: 2,
        blank_lines: 2,
        class_count: 0,
        function_count: 1,
        avg_cyclomatic: 1.0,
        max_cyclomatic: 3,
        avg_cognitive: 0.5,
        max_cognitive: 2,
        maintainability_index: 84.5,
        functions: vec![dc_index::FunctionComplexityMetric {
            name: "add".to_string(),
            kind: "function".to_string(),
            start_line: 1,
            end_line: 5,
            line_count: 5,
            param_count: 2,
            max_nesting: 1,
            cyclomatic_complexity: 1,
            cognitive_complexity: 0,
        }],
    };
    let code_clone = dc_index::CodeCloneGroup {
        id: "clone-1".to_string(),
        clone_type: "Type-1".to_string(),
        token_count: 42,
        line_count: 6,
        similarity: 0.98,
        instances: vec![dc_index::CodeCloneInstance {
            rel_path: "src/a.ts".to_string(),
            start_line: 1,
            end_line: 6,
            snippet: "return a + b;".to_string(),
        }],
    };
    let dead_code = dc_index::DeadCodeIssue {
        kind: dc_index::DeadCodeIssueKind::UnusedExport,
        rel_path: "src/unused.ts".to_string(),
        symbol: Some("legacyHelper".to_string()),
        line: 8,
        message: "Exported symbol has no callers".to_string(),
        confidence: 0.9,
    };
    let index_progress = dc_index::IndexProgressEvent {
        phase: "scanning".to_string(),
        processed_files: 5,
        total_files: 10,
        current_file: Some("src/math.ts".to_string()),
        elapsed_ms: 42,
    };
    Ok(json!({
        "fileMetrics": ser(&file_metrics)?,
        "cloneGroup": ser(&code_clone)?,
        "deadCode": ser(&dead_code)?,
        "indexProgress": ser(&index_progress)?,
    }))
}

pub(super) fn architecture_fixtures() -> Result<Value, String> {
    let arch_report = dc_arch::ArchGraphReport {
        level: dc_arch::ArchGraphLevel::Workspace,
        layout: dc_arch::LayoutMode::Layered,
        nodes: vec![dc_arch::ArchNode {
            id: "pkg:ui-kit".to_string(),
            label: "@dev-commander/ui-kit".to_string(),
            kind: dc_arch::ArchNodeKind::WorkspacePackage,
            group: "packages".to_string(),
            path: Some("packages/ui-kit/package.json".to_string()),
            line: Some(1),
            language: Some("typescript".to_string()),
            is_external: false,
            is_test: false,
            in_cycle: false,
            x: 10.0,
            y: 20.0,
            layer: 0,
            metadata: BTreeMap::new(),
        }],
        edges: Vec::new(),
        cycles: Vec::new(),
        coupling: Vec::new(),
        violations: Vec::new(),
    };
    Ok(json!({
        "graphReport": ser(&arch_report)?,
    }))
}

pub(super) fn web_studio_fixtures() -> Result<Value, String> {
    let dom_node = dc_devtools::DomNodeSnapshot {
        node_id: 1,
        node_type: 1,
        node_name: "DIV".to_string(),
        local_name: "div".to_string(),
        attributes: BTreeMap::from([("class".to_string(), "app".to_string())]),
        node_value: String::new(),
        children: Vec::new(),
    };
    let devtools_snapshot = dc_devtools::DevToolsSnapshot {
        console_logs: vec![dc_devtools::ConsoleLogEntry {
            id: "c-1".to_string(),
            level: dc_devtools::ConsoleEntryLevel::Log,
            text: "Booted".to_string(),
            args: vec!["Booted".to_string()],
            timestamp_ms: 1_733_500_000_000.0,
            source_url: Some("http://127.0.0.1:41730/main.js".to_string()),
            line_number: Some(12),
            stack_trace: Vec::new(),
        }],
        network_requests: Vec::new(),
        dom_document: Some(dom_node.clone()),
        css_inspections: BTreeMap::new(),
    };
    let cdp_stream = dc_devtools::CdpStreamMessage {
        kind: "event".to_string(),
        method: "Runtime.consoleAPICalled".to_string(),
        snapshot: devtools_snapshot.clone(),
    };
    let api_tree = dc_http::ApiExplorerTree {
        kind: dc_http::ApiSpecKind::OpenApi3,
        title: "Sample API".to_string(),
        version: Some("1.0.0".to_string()),
        base_url: Some("http://127.0.0.1:8080".to_string()),
        security_schemes: BTreeMap::new(),
        endpoints: vec![dc_http::ApiEndpointNode {
            id: "get-health".to_string(),
            method: "GET".to_string(),
            path: "/health".to_string(),
            operation_id: Some("getHealth".to_string()),
            summary: Some("Health check".to_string()),
            tags: vec!["system".to_string()],
            parameters: Vec::new(),
            request_body_content_type: None,
            request_body_example: None,
            graphql_operation: None,
            security_schemes: Vec::new(),
        }],
    };
    Ok(json!({
        "domNode": ser(&dom_node)?,
        "snapshot": ser(&devtools_snapshot)?,
        "cdpStream": ser(&cdp_stream)?,
        "apiTree": ser(&api_tree)?,
    }))
}

pub(super) fn profiler_fixtures() -> Result<Value, String> {
    let heap_delta = dc_profile::HeapSnapshotDeltaRow {
        constructor_name: "Array".to_string(),
        delta_objects: 50,
        delta_shallow_bytes: 4096,
        delta_retained_bytes: 8192,
        is_suspected_leak: true,
    };
    let os_process = dc_debug::OsProcessInfo {
        pid: 8888,
        name: "node".to_string(),
        command_line: "node src/debug-target.mjs".to_string(),
        debug_port: Some(9229),
        runtime: "node".to_string(),
    };
    Ok(json!({
        "heapDelta": ser(&heap_delta)?,
        "osProcess": ser(&os_process)?,
    }))
}

pub(super) fn marketplace_fixtures() -> Result<Value, String> {
    let marketplace_listing = dc_ext::MarketplaceListing {
        id: "rust-lang.rust-analyzer".to_string(),
        name: "rust-analyzer".to_string(),
        publisher: "rust-lang".to_string(),
        verified_publisher: true,
        version: "0.3.2000".to_string(),
        available_versions: vec!["0.3.2000".to_string()],
        description: "Rust language support".to_string(),
        readme_markdown: "# rust-analyzer".to_string(),
        changelog_markdown: String::new(),
        categories: vec![dc_ext::MarketplaceCategory::Languages],
        registry: dc_ext::RegistryKind::OpenVsx,
        downloads: 1_000_000,
        rating: 4.9,
        updated_at: "2026-12-01".to_string(),
        engine_requirement: ">=1.0.0".to_string(),
        sha256: "0123456789abcdef".to_string(),
        permissions: vec![dc_ext::ExtensionPermission::WorkspaceRead],
    };
    let marketplace_search = dc_ext::MarketplaceSearchResult {
        items: vec![marketplace_listing.clone()],
        total_count: 1,
        page: 1,
        page_size: 20,
        has_more: false,
    };
    let package_lock = dc_ext::InstalledPackageLock {
        id: "rust-lang.rust-analyzer".to_string(),
        version: "0.3.2000".to_string(),
        pinned: false,
        sha256: "0123456789abcdef".to_string(),
        previous_version: None,
        previous_sha256: None,
        approved_permissions: vec![dc_ext::ExtensionPermission::WorkspaceRead],
    };
    let vsix_result = dc_ext::InstalledVsixResult {
        lock: package_lock.clone(),
        install_dir: "/tmp/ext/rust-analyzer".to_string(),
        extracted_files: vec!["package.json".to_string()],
        bytes_downloaded: 1024,
    };
    let sandbox_host = dc_ext::SandboxHostState {
        extension_id: "acme.wasm".to_string(),
        commands: vec![dc_ext::RegisteredHostCommand {
            id: "acme.hello".to_string(),
            title: "Hello".to_string(),
        }],
        status_bar_items: vec![dc_ext::StatusBarItemState {
            id: "acme.status".to_string(),
            text: "OK".to_string(),
            tooltip: Some("Extension healthy".to_string()),
        }],
        editor_decorations: vec![dc_ext::EditorDecorationState {
            file_path: "src/app.ts".to_string(),
            line: 1,
            message: "hint".to_string(),
            severity: "info".to_string(),
        }],
        read_files: BTreeMap::new(),
        written_files: Vec::new(),
        fetched_urls: Vec::new(),
        spawned_processes: Vec::new(),
        fuel_consumed: 120,
        memory_used_bytes: 65_536,
        diagnostics_log: Vec::new(),
    };
    let wasm_probe = WasmSecurityProbeResult {
        extension_id: "acme.wasm".to_string(),
        ok: false,
        blocked_reason: Some("fuel exhausted".to_string()),
        fuel_consumed: 500_000,
        fuel_limit: 500_000,
        duration_ms: 4,
    };
    Ok(json!({
        "listing": ser(&marketplace_listing)?,
        "searchResult": ser(&marketplace_search)?,
        "packageLock": ser(&package_lock)?,
        "vsixResult": ser(&vsix_result)?,
        "sandboxHost": ser(&sandbox_host)?,
        "wasmProbe": ser(&wasm_probe)?,
    }))
}

pub(super) fn language_packs_lsp_fixtures() -> Result<Value, String> {
    Ok(json!({
        "languagePackStatus": ser(&dc_editor_core::LanguagePackStatus {
            manifest: dc_editor_core::LanguagePackManifest {
                id: "go".to_string(),
                name: "Go".to_string(),
                version: "2.0.4".to_string(),
                license: "MIT".to_string(),
                upstream: "https://github.com/tree-sitter/tree-sitter-go".to_string(),
                file_associations: dc_editor_core::LanguageFileAssociations {
                    extensions: vec!["go".to_string()],
                    filenames: vec!["go.mod".to_string()],
                    shebangs: Vec::new(),
                },
                grammar: dc_editor_core::LanguageGrammarSpec {
                    kind: dc_editor_core::GrammarRuntimeKind::Wasm,
                    symbol_name: "go".to_string(),
                    wasm_path: Some("tree-sitter-go.wasm.gz".to_string()),
                    sha256: Some("a".repeat(64)),
                },
                queries: dc_editor_core::LanguageQueryPaths {
                    highlights: Some("highlights.scm".to_string()),
                    folds: Some("folds.scm".to_string()),
                    indents: Some("indents.scm".to_string()),
                    injections: Some("injections.scm".to_string()),
                    outline: Some("outline.scm".to_string()),
                    textobjects: None,
                },
                editor_config: dc_editor_core::LanguageEditorConfig::default(),
                lsp_server_ids: vec!["gopls".to_string()],
                test_runners: Vec::new(),
                source: dc_editor_core::LanguagePackSource::BuiltInWasm,
                enabled: true,
            },
            loaded: true,
            has_highlights_query: true,
            has_folds_query: true,
            has_outline_query: true,
            install_dir: None,
        })?,
        "languagePackSuggestion": ser(&dc_editor_core::LanguagePackSuggestion {
            file_path: "/workspace/main.ex".to_string(),
            extension: Some("ex".to_string()),
            active_pack_id: None,
            disabled_pack_id: None,
            suggested_pack_name: Some("Elixir".to_string()),
            can_install_via_extensions: true,
            message: "No language pack is installed for '.ex' (Elixir).".to_string(),
        })?,
        "lspRegistryStatus": ser(&dc_lsp::LspRegistryServerStatus {
            id: "gopls".to_string(),
            display_name: "gopls (Go Language Server)".to_string(),
            server_kind: dc_lsp::LspServerKind::Go,
            languages: vec!["go".to_string()],
            file_extensions: vec!["go".to_string()],
            root_markers: vec!["go.mod".to_string()],
            version: "0.18.1".to_string(),
            installed_version: None,
            update_available: false,
            license: "BSD-3-Clause".to_string(),
            homepage: "https://pkg.go.dev/golang.org/x/tools/gopls".to_string(),
            description: "Official Go language server.".to_string(),
            install_strategy: dc_lsp::LspInstallStrategy::GoInstall,
            installed: false,
            managed_by_ide: false,
            supports_auto_install: true,
            matches_active_file: true,
            requires_runtime: Some("go".to_string()),
            runtime_available: true,
            source: None,
            resolved_command: None,
            install_hint: "go install golang.org/x/tools/gopls@v0.18.1".to_string(),
        })?,
        "customServersSnapshot": ser(&dc_lsp::CustomLspServersSnapshot {
            user_servers: vec![dc_lsp::CustomLspServerSpec {
                id: "custom-go".to_string(),
                name: "Custom Go Server".to_string(),
                command: "/usr/local/bin/gopls".to_string(),
                args: vec!["serve".to_string()],
                languages: vec!["go".to_string()],
                file_extensions: vec!["go".to_string()],
                root_markers: vec!["go.mod".to_string()],
                initialization_options: json!({}),
                env: BTreeMap::new(),
                enabled: true,
            }],
            project_servers: Vec::new(),
            project_config_path: None,
            workspace_trusted: true,
        })?,
    }))
}

pub(super) fn requests_fixtures() -> Result<Value, String> {
    let req_launch_config = dc_debug::LaunchConfiguration {
        name: "Node Debug Target".to_string(),
        r#type: "node".to_string(),
        request: dc_debug::LaunchRequestKind::Launch,
        program: Some("/workspace/scripts/debug-target.mjs".to_string()),
        args: vec!["--flag".to_string()],
        cwd: Some("/workspace".to_string()),
        env: BTreeMap::from([("NODE_ENV".to_string(), "test".to_string())]),
        stop_on_entry: Some(false),
        ..dc_debug::LaunchConfiguration::default()
    };
    let debug_breakpoint = debug_breakpoint_fixture();
    let req_spawn_shell = dc_shell::SpawnShellRequest {
        profile_id: Some("zsh".to_string()),
        command: None,
        args: Vec::new(),
        cwd: Some("/workspace".to_string()),
        cols: 120,
        rows: 32,
        env: BTreeMap::new(),
        env_remove: None,
    };
    let req_test_run = dc_test::TestRunRequest {
        run_id: "run-1".to_string(),
        workspace_root: "/workspace".to_string(),
        framework: dc_test::TestFramework::Vitest,
        runner_id: None,
        scope: dc_test::TestRunScope::All,
        target_files: Vec::new(),
        test_name_pattern: None,
        test_ids: Vec::new(),
        collect_coverage: false,
        watch: false,
        extra_args: Vec::new(),
    };
    let req_container_run = dc_docker::ContainerRunRequest {
        image: "alpine:3.20".to_string(),
        name: Some("dev-alpine".to_string()),
        ports: vec!["8080:80".to_string()],
        env: vec!["ENV=dev".to_string()],
        detach: true,
    };
    let req_workspace_search = dc_core::WorkspaceSearchOptions {
        query: "add".to_string(),
        case_sensitive: true,
        whole_word: false,
        regex: false,
        file_masks: Vec::new(),
        scope: dc_core::SearchScope::Project,
        max_results: 100,
    };
    let req_create_gist = dc_git::CreateGistRequest {
        provider: dc_git::GistProvider::GitHubGist,
        file_name: "math.ts".to_string(),
        content: "export const x = 1;\n".to_string(),
        description: "Sample snippet".to_string(),
        visibility: dc_git::GistVisibility::Secret,
        open_in_browser: false,
        copy_url: true,
    };
    let req_thinking_config = dc_ai::ThinkingConfig {
        enabled: true,
        effort: dc_ai::ThinkingEffort::High,
        budget_tokens: None,
    };
    let req_acp_start = dc_acp::AcpStartSessionRequest {
        agent_id: "claude-code".to_string(),
        workspace_root: "/workspace".to_string(),
        resume_acp_session_id: None,
        extra_env: BTreeMap::new(),
    };
    let req_create_agent_session = dc_ai::CreateAgentSessionRequest {
        workspace_root: "/workspace".to_string(),
        title: "Add multiply helper".to_string(),
        prompt: "Implement multiply".to_string(),
        agent_kind: dc_ai::AgentSessionKind::BuiltIn,
        agent_id: "builtin".to_string(),
        agent_label: Some("Built-in".to_string()),
        provider_id: None,
        model: None,
        isolation: dc_ai::SessionIsolationMode::Worktree,
        worktree_base_policy: dc_ai::WorktreeBasePolicy::CleanHead,
        mode: dc_ai::AgentMode::Execute,
        approval_policy: dc_ai::AgentApprovalPolicy::Ask,
        budget: None,
        setup_command_override: None,
        copy_ignored_files_override: None,
        gate_config: None,
        comparison_group_id: None,
        entry_source: Some("sessionsCenter".to_string()),
        auto_start: true,
    };
    Ok(json!({
        "launchConfiguration": ser(&req_launch_config)?,
        "breakpoint": ser(&debug_breakpoint)?,
        "spawnShell": ser(&req_spawn_shell)?,
        "testRun": ser(&req_test_run)?,
        "containerRun": ser(&req_container_run)?,
        "workspaceSearch": ser(&req_workspace_search)?,
        "createGist": ser(&req_create_gist)?,
        "thinkingConfig": ser(&req_thinking_config)?,
        "acpStartSession": ser(&req_acp_start)?,
        "createAgentSession": ser(&req_create_agent_session)?,
    }))
}
