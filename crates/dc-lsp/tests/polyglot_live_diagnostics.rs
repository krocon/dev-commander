//! Live Polyglot LSP Open-to-First-Diagnostic Integration Suite (Folge-034).
//!
//! Marked `#[ignore]` so `cargo test --workspace` stays fast and deterministic offline.
//! Run individual languages or the full 5-language matrix explicitly against REAL installed
//! language servers:
//!
//! ```sh
//! cargo test -p dc-lsp --test polyglot_live_diagnostics measure_open_to_first_diagnostic_typescript -- --ignored --nocapture
//! DC_POLYGLOT_REQUIRE_ALL=1 cargo test -p dc-lsp --test polyglot_live_diagnostics measure_polyglot_open_to_first_diagnostic_matrix -- --ignored --nocapture
//! ```
//!
//! When `DC_POLYGLOT_REQUIRE_ALL=1` is set (as in Nightly/Polyglot CI), any missing or
//! non-functional language server FAILS the test instead of skipping.

use dc_lsp::{
    DetectedServer, LspClient, LspDiagnostic, LspEvent, LspServerKind, clean_java_workspace_cache,
    detect_language_servers_for_trust, detect_python_environment, normalize_uri_key,
    path_to_file_uri,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PolyglotDiagnosticMetric {
    language: String,
    status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    server_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    discovery_source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    initialize_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    open_to_first_diagnostic_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_startup_to_diagnostic_ms: Option<u64>,
    diagnostic_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    matched_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    matched_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    matched_line: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

struct LanguageProbeSpec {
    language: &'static str,
    lsp_language_id: &'static str,
    candidate_kinds: &'static [LspServerKind],
    allow_repo_node_modules_fallback: bool,
    diagnostic_timeout: Duration,
    cleanup_java_cache: bool,
    setup_fixture: fn(&Path) -> (PathBuf, String),
    matches_expected_error: fn(&LspDiagnostic) -> bool,
}

fn require_all_servers() -> bool {
    matches!(
        std::env::var("DC_POLYGLOT_REQUIRE_ALL")
            .ok()
            .as_deref()
            .map(str::trim),
        Some("1" | "true" | "TRUE" | "yes" | "YES")
    )
}

fn repo_root_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root two levels above dc-lsp")
        .to_path_buf()
}

fn discover_server_for_probe(
    workspace_root: &Path,
    spec: &LanguageProbeSpec,
) -> Option<DetectedServer> {
    let local_servers = detect_language_servers_for_trust(workspace_root, true);
    for kind in spec.candidate_kinds {
        if let Some(found) = local_servers.iter().find(|s| s.kind == *kind) {
            return Some(found.clone());
        }
    }

    // For TypeScript probes in isolated temp directories, fall back to the repository's
    // installed `node_modules/.bin/typescript-language-server` via dc-lsp's public discovery API.
    if spec.allow_repo_node_modules_fallback {
        let repo_root = repo_root_dir();
        let repo_servers = detect_language_servers_for_trust(&repo_root, true);
        for kind in spec.candidate_kinds {
            if let Some(found) = repo_servers.iter().find(|s| s.kind == *kind) {
                return Some(found.clone());
            }
        }
    }

    None
}

fn diagnostic_matches_any(
    diags: &[LspDiagnostic],
    predicate: fn(&LspDiagnostic) -> bool,
) -> Option<LspDiagnostic> {
    diags.iter().find(|d| predicate(d)).cloned()
}

fn emit_metric(metric: &PolyglotDiagnosticMetric) {
    let json = serde_json::to_string(metric).expect("serialize polyglot metric");
    println!("POLYGLOT_LSP_METRIC {json}");
}

async fn run_live_language_probe(spec: &LanguageProbeSpec) -> PolyglotDiagnosticMetric {
    let temp = tempfile::Builder::new()
        .prefix(&format!("dc-polyglot-lsp-{}-", spec.language))
        .tempdir()
        .expect("create temp workspace");
    let canonical_root =
        dc_core::canonicalize(temp.path()).unwrap_or_else(|_| temp.path().to_path_buf());
    let (file_path, source) = (spec.setup_fixture)(&canonical_root);

    let Some(server) = discover_server_for_probe(&canonical_root, spec) else {
        let metric = PolyglotDiagnosticMetric {
            language: spec.language.to_owned(),
            status: "skipped_missing_server".to_owned(),
            server_name: None,
            command: None,
            discovery_source: None,
            initialize_ms: None,
            open_to_first_diagnostic_ms: None,
            total_startup_to_diagnostic_ms: None,
            diagnostic_count: 0,
            matched_message: None,
            matched_code: None,
            matched_line: None,
            reason: Some(format!(
                "No runnable LSP server detected for {} (candidates: {:?})",
                spec.language, spec.candidate_kinds
            )),
        };
        emit_metric(&metric);
        return metric;
    };

    let total_started = Instant::now();
    let spawn_res = LspClient::spawn_with_trust(&server, &canonical_root, 0, true);
    let client = match spawn_res {
        Ok(c) => c,
        Err(err) => {
            let metric = PolyglotDiagnosticMetric {
                language: spec.language.to_owned(),
                status: "failed".to_owned(),
                server_name: Some(server.name.clone()),
                command: Some(server.command.to_string_lossy().into_owned()),
                discovery_source: Some(format!("{:?}", server.source)),
                initialize_ms: None,
                open_to_first_diagnostic_ms: None,
                total_startup_to_diagnostic_ms: None,
                diagnostic_count: 0,
                matched_message: None,
                matched_code: None,
                matched_line: None,
                reason: Some(format!("Failed to spawn server: {err}")),
            };
            emit_metric(&metric);
            return metric;
        }
    };

    if server.kind == LspServerKind::Python {
        let py_env = detect_python_environment(&canonical_root, None, true);
        client.set_python_path(py_env.selected.map(|env| env.python_path));
    }

    let init_started = Instant::now();
    if let Err(err) = client.initialize(&canonical_root).await {
        let logs = client.recent_logs();
        let _ = client.shutdown().await;
        if spec.cleanup_java_cache {
            let _ = clean_java_workspace_cache(&canonical_root, None);
        }
        let metric = PolyglotDiagnosticMetric {
            language: spec.language.to_owned(),
            status: "failed".to_owned(),
            server_name: Some(server.name.clone()),
            command: Some(server.command.to_string_lossy().into_owned()),
            discovery_source: Some(format!("{:?}", server.source)),
            initialize_ms: None,
            open_to_first_diagnostic_ms: None,
            total_startup_to_diagnostic_ms: None,
            diagnostic_count: 0,
            matched_message: None,
            matched_code: None,
            matched_line: None,
            reason: Some(format!("initialize failed: {err}; logs={logs:?}")),
        };
        emit_metric(&metric);
        return metric;
    }
    let initialize_ms = u64::try_from(init_started.elapsed().as_millis()).unwrap_or(u64::MAX);

    let canonical_file = dc_core::canonicalize(&file_path).unwrap_or(file_path);
    let uri = path_to_file_uri(&canonical_file);
    let expected_uri_key = normalize_uri_key(&uri);

    let mut events = client.subscribe();
    let did_open_started = Instant::now();
    if let Err(err) = client.did_open(&uri, spec.lsp_language_id, 1, &source) {
        let _ = client.shutdown().await;
        if spec.cleanup_java_cache {
            let _ = clean_java_workspace_cache(&canonical_root, None);
        }
        let metric = PolyglotDiagnosticMetric {
            language: spec.language.to_owned(),
            status: "failed".to_owned(),
            server_name: Some(server.name.clone()),
            command: Some(server.command.to_string_lossy().into_owned()),
            discovery_source: Some(format!("{:?}", server.source)),
            initialize_ms: Some(initialize_ms),
            open_to_first_diagnostic_ms: None,
            total_startup_to_diagnostic_ms: None,
            diagnostic_count: 0,
            matched_message: None,
            matched_code: None,
            matched_line: None,
            reason: Some(format!("didOpen failed: {err}")),
        };
        emit_metric(&metric);
        return metric;
    }

    // Also emit didSave once so servers that trigger flycheck/build checks on save (e.g. rust-analyzer)
    // do not stall waiting for a save notification.
    let _ = client.did_save(&uri, Some(&source));

    let deadline = tokio::time::Instant::now() + spec.diagnostic_timeout;
    let mut last_pull_at = tokio::time::Instant::now();
    let mut last_nudge_at = tokio::time::Instant::now();
    let mut matched: Option<(LspDiagnostic, usize)> = None;

    while tokio::time::Instant::now() < deadline {
        let current = client.diagnostics_for_uri(&uri);
        if let Some(hit) = diagnostic_matches_any(&current, spec.matches_expected_error) {
            matched = Some((hit, current.len()));
            break;
        }

        // Wait briefly for pushed Diagnostics events.
        let recv_wait = tokio::time::timeout(Duration::from_millis(120), events.recv()).await;
        if let Ok(Ok(LspEvent::Diagnostics {
            uri: ev_uri,
            diagnostics,
            ..
        })) = recv_wait
            && normalize_uri_key(&ev_uri) == expected_uri_key
            && let Some(hit) = diagnostic_matches_any(&diagnostics, spec.matches_expected_error)
        {
            matched = Some((hit, diagnostics.len()));
            break;
        }

        // Periodically try LSP 3.17 pull diagnostics for servers that prefer pull over push.
        if last_pull_at.elapsed() >= Duration::from_millis(750) {
            last_pull_at = tokio::time::Instant::now();
            if let Ok(pulled) = client.request_document_diagnostics(&uri).await
                && let Some(hit) =
                    diagnostic_matches_any(&pulled.diagnostics, spec.matches_expected_error)
            {
                matched = Some((hit, pulled.diagnostics.len()));
                break;
            }
        }

        // Periodically nudge slow-booting servers (e.g. rust-analyzer / jdtls) after workspace load.
        if last_nudge_at.elapsed() >= Duration::from_secs(5) {
            last_nudge_at = tokio::time::Instant::now();
            let _ = client.did_save(&uri, Some(&source));
        }
    }

    let open_to_first_ms =
        u64::try_from(did_open_started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let total_ms = u64::try_from(total_started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let observed_all = client.diagnostics_for_uri(&uri);
    let recent_logs = client.recent_logs();
    let _ = client.shutdown().await;
    if spec.cleanup_java_cache {
        let _ = clean_java_workspace_cache(&canonical_root, None);
    }

    let metric = if let Some((diag, count)) = matched {
        PolyglotDiagnosticMetric {
            language: spec.language.to_owned(),
            status: "passed".to_owned(),
            server_name: Some(server.name),
            command: Some(server.command.to_string_lossy().into_owned()),
            discovery_source: Some(format!("{:?}", server.source)),
            initialize_ms: Some(initialize_ms),
            open_to_first_diagnostic_ms: Some(open_to_first_ms),
            total_startup_to_diagnostic_ms: Some(total_ms),
            diagnostic_count: count,
            matched_message: Some(diag.message),
            matched_code: diag.code,
            matched_line: Some(diag.range.start.line),
            reason: None,
        }
    } else {
        PolyglotDiagnosticMetric {
            language: spec.language.to_owned(),
            status: "failed".to_owned(),
            server_name: Some(server.name),
            command: Some(server.command.to_string_lossy().into_owned()),
            discovery_source: Some(format!("{:?}", server.source)),
            initialize_ms: Some(initialize_ms),
            open_to_first_diagnostic_ms: None,
            total_startup_to_diagnostic_ms: None,
            diagnostic_count: observed_all.len(),
            matched_message: None,
            matched_code: None,
            matched_line: None,
            reason: Some(format!(
                "Timed out after {}ms waiting for expected {} diagnostic; observed={observed_all:?}; recent_logs={recent_logs:?}",
                spec.diagnostic_timeout.as_millis(),
                spec.language
            )),
        }
    };
    emit_metric(&metric);
    metric
}

fn assert_probe_outcome(metric: &PolyglotDiagnosticMetric) {
    match metric.status.as_str() {
        "passed" => {}
        "skipped_missing_server" => {
            if require_all_servers() {
                panic!(
                    "DC_POLYGLOT_REQUIRE_ALL=1 requires {} LSP server to be installed and runnable: {}",
                    metric.language,
                    metric.reason.as_deref().unwrap_or("missing server")
                );
            }
            eprintln!(
                "[polyglot-lsp] SKIPPED {} (set DC_POLYGLOT_REQUIRE_ALL=1 to require): {}",
                metric.language,
                metric.reason.as_deref().unwrap_or("missing server")
            );
        }
        other => {
            panic!(
                "Live {} LSP diagnostic probe {other}: {}",
                metric.language,
                metric.reason.as_deref().unwrap_or("unknown failure")
            );
        }
    }
}

fn setup_typescript_fixture(root: &Path) -> (PathBuf, String) {
    let src_dir = root.join("src");
    std::fs::create_dir_all(&src_dir).expect("mkdir ts src");
    std::fs::write(
        root.join("package.json"),
        r#"{"name":"dc-polyglot-ts","private":true,"version":"1.0.0"}"#,
    )
    .expect("write package.json");
    // Link workspace-root `node_modules/typescript` into the temp fixture so
    // `typescript-language-server` resolves `tsserver.js` deterministically even when
    // installed globally without NODE_PATH propagation.
    let repo_ts = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("node_modules")
        .join("typescript");
    if repo_ts.is_dir() {
        let nm = root.join("node_modules");
        let _ = std::fs::create_dir_all(&nm);
        let target = nm.join("typescript");
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(&repo_ts, &target);
        #[cfg(windows)]
        let _ = std::os::windows::fs::symlink_dir(&repo_ts, &target);
    }
    std::fs::write(
        root.join("tsconfig.json"),
        r#"{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ESNext",
    "moduleResolution": "bundler",
    "strict": true,
    "noEmit": true
  },
  "include": ["src/**/*.ts"]
}
"#,
    )
    .expect("write tsconfig.json");
    let source = "export const x: number = \"oops\";\n".to_owned();
    let file = src_dir.join("probe.ts");
    std::fs::write(&file, &source).expect("write probe.ts");
    (file, source)
}

fn matches_typescript_error(diag: &LspDiagnostic) -> bool {
    let msg = diag.message.to_ascii_lowercase();
    let code = diag.code.as_deref().unwrap_or("").to_ascii_lowercase();
    code.contains("2322")
        || (msg.contains("string") && msg.contains("number"))
        || msg.contains("not assignable")
}

fn setup_rust_fixture(root: &Path) -> (PathBuf, String) {
    let src_dir = root.join("src");
    std::fs::create_dir_all(&src_dir).expect("mkdir rust src");
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"dc_polyglot_rust\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");
    let source = "pub fn broken() -> u32 {\n    let x: u32 = \"oops\";\n    x\n}\n".to_owned();
    let file = src_dir.join("lib.rs");
    std::fs::write(&file, &source).expect("write lib.rs");
    (file, source)
}

fn matches_rust_error(diag: &LspDiagnostic) -> bool {
    let msg = diag.message.to_ascii_lowercase();
    let code = diag.code.as_deref().unwrap_or("").to_ascii_lowercase();
    code.contains("e0308")
        || code.contains("type-mismatch")
        || msg.contains("mismatched types")
        || (msg.contains("expected") && (msg.contains("u32") || msg.contains("str")))
}

fn setup_python_fixture(root: &Path) -> (PathBuf, String) {
    let src_dir = root.join("src");
    std::fs::create_dir_all(&src_dir).expect("mkdir py src");
    std::fs::write(
        root.join("pyproject.toml"),
        "[project]\nname = \"dc-polyglot-py\"\nversion = \"0.1.0\"\nrequires-python = \">=3.10\"\n\n[tool.basedpyright]\ntypeCheckingMode = \"standard\"\n\n[tool.ruff.lint]\nselect = [\"E\", \"F\"]\n",
    )
    .expect("write pyproject.toml");
    // Contains both a deliberate type error (basedpyright/pyright) and an unused variable (ruff fallback).
    let source =
        "def f(x: int) -> int:\n    unused_probe = x + 1\n    return \"oops\"\n".to_owned();
    let file = src_dir.join("probe.py");
    std::fs::write(&file, &source).expect("write probe.py");
    (file, source)
}

fn matches_python_error(diag: &LspDiagnostic) -> bool {
    let msg = diag.message.to_ascii_lowercase();
    let code = diag.code.as_deref().unwrap_or("").to_ascii_lowercase();
    code.contains("reportreturntype")
        || code.contains("f841")
        || msg.contains("not assignable")
        || msg.contains("cannot be assigned")
        || (msg.contains("str") && msg.contains("int"))
        || msg.contains("return type")
        || msg.contains("never used")
}

fn setup_go_fixture(root: &Path) -> (PathBuf, String) {
    std::fs::write(
        root.join("go.mod"),
        "module example.com/dcpolyglotprobe\n\ngo 1.22\n",
    )
    .expect("write go.mod");
    let source =
        "package main\n\nfunc broken() int {\n\tvar x int = \"oops\"\n\treturn x\n}\n".to_owned();
    let file = root.join("main.go");
    std::fs::write(&file, &source).expect("write main.go");
    (file, source)
}

fn matches_go_error(diag: &LspDiagnostic) -> bool {
    let msg = diag.message.to_ascii_lowercase();
    msg.contains("cannot use")
        || (msg.contains("string") && msg.contains("int"))
        || msg.contains("oops")
}

fn setup_java_fixture(root: &Path) -> (PathBuf, String) {
    let src_dir = root.join("src");
    std::fs::create_dir_all(&src_dir).expect("mkdir java src");
    let source = concat!(
        "public class Probe {\n",
        "    public static int broken() {\n",
        "        int x = \"oops\";\n",
        "        return x;\n",
        "    }\n",
        "}\n",
    )
    .to_owned();
    let file = src_dir.join("Probe.java");
    std::fs::write(&file, &source).expect("write Probe.java");
    (file, source)
}

fn matches_java_error(diag: &LspDiagnostic) -> bool {
    let msg = diag.message.to_ascii_lowercase();
    msg.contains("type mismatch")
        || msg.contains("cannot convert")
        || (msg.contains("string") && msg.contains("int"))
}

const TS_SPEC: LanguageProbeSpec = LanguageProbeSpec {
    language: "typescript",
    lsp_language_id: "typescript",
    candidate_kinds: &[LspServerKind::TypeScript],
    allow_repo_node_modules_fallback: true,
    diagnostic_timeout: Duration::from_secs(30),
    cleanup_java_cache: false,
    setup_fixture: setup_typescript_fixture,
    matches_expected_error: matches_typescript_error,
};

const RUST_SPEC: LanguageProbeSpec = LanguageProbeSpec {
    language: "rust",
    lsp_language_id: "rust",
    candidate_kinds: &[LspServerKind::RustAnalyzer],
    allow_repo_node_modules_fallback: false,
    diagnostic_timeout: Duration::from_secs(60),
    cleanup_java_cache: false,
    setup_fixture: setup_rust_fixture,
    matches_expected_error: matches_rust_error,
};

const PYTHON_SPEC: LanguageProbeSpec = LanguageProbeSpec {
    language: "python",
    lsp_language_id: "python",
    candidate_kinds: &[LspServerKind::Python, LspServerKind::PythonRuff],
    allow_repo_node_modules_fallback: false,
    diagnostic_timeout: Duration::from_secs(30),
    cleanup_java_cache: false,
    setup_fixture: setup_python_fixture,
    matches_expected_error: matches_python_error,
};

const GO_SPEC: LanguageProbeSpec = LanguageProbeSpec {
    language: "go",
    lsp_language_id: "go",
    candidate_kinds: &[LspServerKind::Go],
    allow_repo_node_modules_fallback: false,
    diagnostic_timeout: Duration::from_secs(45),
    cleanup_java_cache: false,
    setup_fixture: setup_go_fixture,
    matches_expected_error: matches_go_error,
};

const JAVA_SPEC: LanguageProbeSpec = LanguageProbeSpec {
    language: "java",
    lsp_language_id: "java",
    candidate_kinds: &[LspServerKind::Java],
    allow_repo_node_modules_fallback: false,
    diagnostic_timeout: Duration::from_secs(90),
    cleanup_java_cache: true,
    setup_fixture: setup_java_fixture,
    matches_expected_error: matches_java_error,
};

#[tokio::test]
#[ignore = "Live TypeScript LSP diagnostic probe (Folge-034): run with --ignored --nocapture"]
async fn measure_open_to_first_diagnostic_typescript() {
    let metric = run_live_language_probe(&TS_SPEC).await;
    assert_probe_outcome(&metric);
}

#[tokio::test]
#[ignore = "Live Rust (rust-analyzer) LSP diagnostic probe (Folge-034): run with --ignored --nocapture"]
async fn measure_open_to_first_diagnostic_rust() {
    let metric = run_live_language_probe(&RUST_SPEC).await;
    assert_probe_outcome(&metric);
}

#[tokio::test]
#[ignore = "Live Python (basedpyright/ruff) LSP diagnostic probe (Folge-034): run with --ignored --nocapture"]
async fn measure_open_to_first_diagnostic_python() {
    let metric = run_live_language_probe(&PYTHON_SPEC).await;
    assert_probe_outcome(&metric);
}

#[tokio::test]
#[ignore = "Live Go (gopls) LSP diagnostic probe (Folge-034): run with --ignored --nocapture"]
async fn measure_open_to_first_diagnostic_go() {
    let metric = run_live_language_probe(&GO_SPEC).await;
    assert_probe_outcome(&metric);
}

#[tokio::test]
#[ignore = "Live Java (jdtls) LSP diagnostic probe (Folge-034): run with --ignored --nocapture"]
async fn measure_open_to_first_diagnostic_java() {
    let metric = run_live_language_probe(&JAVA_SPEC).await;
    assert_probe_outcome(&metric);
}

#[tokio::test]
#[ignore = "Live 5-language polyglot LSP matrix (Folge-034): run with --ignored --nocapture"]
async fn measure_polyglot_open_to_first_diagnostic_matrix() {
    let specs = [&TS_SPEC, &RUST_SPEC, &PYTHON_SPEC, &GO_SPEC, &JAVA_SPEC];
    let mut results = Vec::with_capacity(specs.len());
    for spec in specs {
        results.push(run_live_language_probe(spec).await);
    }

    let passed = results.iter().filter(|r| r.status == "passed").count();
    let skipped = results
        .iter()
        .filter(|r| r.status == "skipped_missing_server")
        .count();
    let failed = results.iter().filter(|r| r.status == "failed").count();

    let summary = serde_json::json!({
        "requireAll": require_all_servers(),
        "total": results.len(),
        "passed": passed,
        "skipped": skipped,
        "failed": failed,
        "results": results,
    });
    println!("POLYGLOT_LSP_MATRIX_SUMMARY {summary}");

    if let Ok(report_path) = std::env::var("DC_POLYGLOT_REPORT_PATH")
        && !report_path.trim().is_empty()
    {
        let out = PathBuf::from(report_path);
        if let Some(parent) = out.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).expect("create polyglot report parent dir");
        }
        std::fs::write(
            &out,
            serde_json::to_string_pretty(&summary).expect("pretty polyglot summary"),
        )
        .expect("write polyglot report json");
    }

    for metric in &results {
        assert_probe_outcome(metric);
    }
}
