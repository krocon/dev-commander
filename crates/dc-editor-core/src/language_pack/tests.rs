
use super::*;
use std::time::Instant;

const FIXTURES: &[(&str, &str)] = &[
    (
        "go",
        "package main\n\nimport \"fmt\"\n\ntype Config struct {\n\tPort int\n}\n\nfunc Serve(cfg Config) string {\n\t// start server\n\tfmt.Println(cfg.Port)\n\treturn \"ok\"\n}\n",
    ),
    (
        "c",
        "#include <stdio.h>\n\nstruct Point {\n    int x;\n    int y;\n};\n\nint add(int a, int b) {\n    /* sum */\n    return a + b;\n}\n",
    ),
    (
        "cpp",
        "namespace demo {\nclass Greeter {\npublic:\n    int count = 42;\n    void hello() {\n        // greet\n    }\n};\n}\n",
    ),
    (
        "csharp",
        "namespace DemoApp {\n    public class Worker {\n        public int Run(string label) {\n            // execute\n            return 42;\n        }\n    }\n}\n",
    ),
    (
        "php",
        "<?php\nnamespace App;\nclass Service {\n    public function compute(int $x): int {\n        // comment\n        return $x + 1;\n    }\n}\n",
    ),
    (
        "ruby",
        "module Billing\n  class Invoice\n    def total(amount)\n      # compute\n      amount * 2\n    end\n  end\nend\n",
    ),
    (
        "kotlin",
        "package demo\n\nclass Engine {\n    fun start(port: Int): String {\n        // boot\n        return \"ready\"\n    }\n}\n",
    ),
    (
        "swift",
        "protocol Runnable {\n    func run()\n}\n\nclass Runner: Runnable {\n    func run() {\n        let msg = \"ok\"\n        print(msg)\n    }\n}\n",
    ),
    (
        "bash",
        "#!/usr/bin/env bash\nAPP_NAME=\"demo\"\ndeploy() {\n  # deploy app\n  echo \"$APP_NAME\"\n}\n",
    ),
    (
        "yaml",
        "# service config\nservice:\n  name: api\n  replicas: 3\n  enabled: true\n",
    ),
    (
        "toml",
        "# package manifest\n[package]\nname = \"dev-commander\"\nversion = \"1.0.0\"\nport = 1460\n",
    ),
    (
        "dockerfile",
        "# syntax=docker/dockerfile:1\nFROM rust:1.88-slim AS builder\nARG PROFILE=release\nENV RUST_LOG=info\nWORKDIR /app\nRUN cargo build --release\n",
    ),
    (
        "vue",
        "<template>\n  <div class=\"card\" @click=\"save\">{{ title }}</div>\n</template>\n<script setup>\nconst title = 'hello';\n</script>\n<style scoped>\n.card { color: red; }\n</style>\n",
    ),
    (
        "svelte",
        "<script>\n  let count = 0;\n</script>\n<section class=\"box\">\n  <h1>Hello</h1>\n</section>\n<style>\n  .box { padding: 8px; }\n</style>\n",
    ),
    (
        "graphql",
        "type User {\n  id: ID!\n  name: String!\n}\n\nquery GetUser {\n  user {\n    id\n  }\n}\n",
    ),
    (
        "lua",
        "-- helper\nlocal function greet(name)\n  return \"hi \" .. name\nend\n",
    ),
    (
        "zig",
        "const std = @import(\"std\");\n\npub fn add(a: i32, b: i32) i32 {\n    // sum\n    return a + b;\n}\n",
    ),
    (
        "hcl",
        "# infra\nresource \"aws_s3_bucket\" \"assets\" {\n  bucket = \"my-assets\"\n  force_destroy = true\n}\n",
    ),
    (
        "protobuf",
        "syntax = \"proto3\";\npackage acme.v1;\n\nmessage User {\n  string id = 1;\n}\n\nservice UserService {\n  rpc GetUser (User) returns (User);\n}\n",
    ),
];

#[test]
fn all_19_bundled_wasm_packs_load_parse_compile_queries_and_highlight() {
    assert_eq!(FIXTURES.len(), 19);
    assert_eq!(BUNDLED_WASM_PACK_IDS.len(), 19);

    let mut registry = LanguagePackRegistry::with_builtins();
    for &(pack_id, fixture) in FIXTURES {
        let pack = registry
            .get_or_load_wasm(pack_id)
            .unwrap_or_else(|err| panic!("failed to load WASM pack '{pack_id}': {err}"))
            .unwrap_or_else(|| panic!("WASM pack '{pack_id}' missing from registry"));

        assert!(
            pack.language.is_wasm(),
            "pack '{pack_id}' must be a real WASM language"
        );
        assert!(
            pack.highlights.is_some(),
            "pack '{pack_id}' must compile highlights.scm"
        );
        assert!(
            pack.folds.is_some(),
            "pack '{pack_id}' must compile folds.scm"
        );
        assert!(
            pack.outline.is_some(),
            "pack '{pack_id}' must compile outline.scm"
        );

        let tree = with_wasm_parser(&pack.language, |parser| parser.parse(fixture, None))
            .unwrap_or_else(|err| panic!("parser setup failed for '{pack_id}': {err}"))
            .unwrap_or_else(|| panic!("parser returned None for '{pack_id}'"));

        assert!(
            !tree.root_node().has_error(),
            "fixture for '{pack_id}' parsed with AST errors: {}",
            tree.root_node().to_sexp()
        );

        let mut total_spans = 0_usize;
        let mut byte_offset = 0_usize;
        for line in fixture.split_inclusive('\n') {
            let clean = line.trim_end_matches(['\r', '\n']);
            let spans =
                highlight_line_str_with_pack_query(&pack, &tree, fixture, byte_offset, clean);
            total_spans += spans.len();
            byte_offset += line.len();
        }
        assert!(
            total_spans > 0,
            "pack '{pack_id}' must produce non-empty highlight spans"
        );

        let outline = extract_outline_symbols_with_pack_query(&pack, &tree, fixture);
        assert!(
            !outline.is_empty(),
            "pack '{pack_id}' must extract non-empty outline symbols via outline.scm"
        );
    }
}

#[test]
fn editor_session_highlights_yaml_toml_dockerfile_and_go_via_real_wasm_ast() {
    let cases = [
        (
            "config.yaml",
            LanguageId::Yaml,
            "yaml",
            "# svc\nservice:\n  port: 8080\n  enabled: true\n",
        ),
        (
            "Cargo.toml",
            LanguageId::Toml,
            "toml",
            "# manifest\n[package]\nname = \"demo\"\nversion = \"1.0.0\"\n",
        ),
        (
            "Dockerfile",
            LanguageId::Dockerfile,
            "dockerfile",
            "# build\nFROM rust:1.88 AS builder\nWORKDIR /app\nRUN cargo build\n",
        ),
        (
            "main.go",
            LanguageId::Go,
            "go",
            "package main\n\nfunc main() {\n\tprintln(\"hi\")\n}\n",
        ),
    ];

    for (file, expected_lang, expected_pack, source) in cases {
        let doc = crate::document::Document::from_text(source).with_path(file);
        let mut session = crate::session::EditorSession::from_document(doc);
        let frame = session.viewport_frame(1, 20, 0, 120);
        assert_eq!(frame.language, expected_lang, "file={file}");
        assert_eq!(
            frame.language_pack_id.as_deref(),
            Some(expected_pack),
            "file={file}"
        );
        let total_spans: usize = frame.spans.iter().map(Vec::len).sum();
        assert!(
            total_spans >= 4,
            "expected rich WASM AST highlight spans for {file}, got {total_spans}"
        );
        assert!(
            session
                .ts_state
                .compiled_pack()
                .is_some_and(|p| p.language.is_wasm()),
            "session for {file} must hold a real WASM CompiledLanguagePack"
        );
        let _ = session.fold_ranges();
    }
}

#[test]
fn suggest_for_path_reports_active_disabled_and_unknown_types() {
    let mut reg = LanguagePackRegistry::with_builtins();
    let go_active = reg.suggest_for_path(Path::new("main.go"));
    assert_eq!(go_active.active_pack_id.as_deref(), Some("go"));
    assert!(!go_active.can_install_via_extensions);

    reg.set_enabled("go", false).expect("disable go");
    let go_disabled = reg.suggest_for_path(Path::new("main.go"));
    assert_eq!(go_disabled.active_pack_id, None);
    assert_eq!(go_disabled.disabled_pack_id.as_deref(), Some("go"));
    assert!(go_disabled.can_install_via_extensions);

    let unknown = reg.suggest_for_path(Path::new("module.ex"));
    assert_eq!(unknown.active_pack_id, None);
    assert_eq!(unknown.suggested_pack_name.as_deref(), Some("Elixir"));
    assert!(unknown.can_install_via_extensions);
}

/// Real benchmark comparing WASM grammar (Go & YAML) load time (cold vs warm) and
/// highlight throughput (lines/sec & ms per 50-line frame) against native compiled-in
/// Rust & TypeScript grammars.
///
/// Run: `cargo test -p dc-editor-core --release -- --ignored measure_wasm_grammar --nocapture`
#[test]
#[ignore]
fn measure_wasm_grammar_load_and_highlight_vs_native() {
    // Generate 2,000-line realistic Go and Rust fixtures
    let mut go_src = String::from("package bench\n\nimport \"fmt\"\n\n");
    let mut rust_src = String::from("use std::fmt::Write;\n\n");
    for i in 0..400 {
        go_src.push_str(&format!(
                "// Worker {i}\nfunc Compute{i}(x int, label string) int {{\n\tif x > {i} {{\n\t\tfmt.Println(label)\n\t\treturn x + {i}\n\t}}\n\treturn x * 2\n}}\n"
            ));
        rust_src.push_str(&format!(
                "// Worker {i}\npub fn compute_{i}(x: i64, label: &str) -> i64 {{\n    if x > {i} {{\n        let _ = label;\n        return x + {i};\n    }}\n    x * 2\n}}\n"
            ));
    }
    let go_lines: Vec<&str> = go_src.lines().collect();
    let rust_lines: Vec<&str> = rust_src.lines().collect();

    // 1. Cold WASM load (fresh registry + fresh Engine compile)
    let mut reg = LanguagePackRegistry::with_builtins();
    let t_cold_go = Instant::now();
    let go_pack = reg
        .get_or_load_wasm("go")
        .expect("load go")
        .expect("go pack");
    let cold_go_ms = t_cold_go.elapsed().as_secs_f64() * 1000.0;

    let t_cold_yaml = Instant::now();
    let _yaml_pack = reg
        .get_or_load_wasm("yaml")
        .expect("load yaml")
        .expect("yaml pack");
    let cold_yaml_ms = t_cold_yaml.elapsed().as_secs_f64() * 1000.0;

    // 2. Warm/cached WASM load
    let t_warm_go = Instant::now();
    for _ in 0..1000 {
        let _ = reg.get_or_load_wasm("go").expect("warm go");
    }
    let warm_go_us = t_warm_go.elapsed().as_secs_f64() * 1_000_000.0 / 1000.0;

    // 3. Parse + Highlight throughput: WASM Go vs Native Rust
    let t_parse_go = Instant::now();
    let go_tree = with_wasm_parser(&go_pack.language, |p| p.parse(&go_src, None))
        .expect("parse go")
        .expect("go tree");
    let go_parse_ms = t_parse_go.elapsed().as_secs_f64() * 1000.0;

    let t_hi_go = Instant::now();
    let mut go_spans = 0_usize;
    let mut off = 0_usize;
    for line in go_src.split_inclusive('\n') {
        let clean = line.trim_end_matches(['\r', '\n']);
        go_spans +=
            highlight_line_str_with_pack_query(&go_pack, &go_tree, &go_src, off, clean).len();
        off += line.len();
    }
    let go_hi_secs = t_hi_go.elapsed().as_secs_f64();
    let go_lines_per_sec = go_lines.len() as f64 / go_hi_secs.max(1e-9);
    let go_ms_per_50_line_frame = (go_hi_secs * 1000.0) * (50.0 / go_lines.len() as f64);

    // Native Rust parse + highlight
    let t_parse_rs = Instant::now();
    let rs_tree = crate::treesitter::parse_with_tree_sitter(&rust_src, LanguageId::Rust, None)
        .expect("rust tree");
    let rs_parse_ms = t_parse_rs.elapsed().as_secs_f64() * 1000.0;

    let t_hi_rs = Instant::now();
    let mut rs_spans = 0_usize;
    for (idx, line) in rust_lines.iter().enumerate() {
        rs_spans +=
            crate::treesitter::ts_highlight_line(&rs_tree, line, idx, LanguageId::Rust).len();
    }
    let rs_hi_secs = t_hi_rs.elapsed().as_secs_f64();
    let rs_lines_per_sec = rust_lines.len() as f64 / rs_hi_secs.max(1e-9);
    let rs_ms_per_50_line_frame = (rs_hi_secs * 1000.0) * (50.0 / rust_lines.len() as f64);

    println!("=== Prompt 019 WASM vs Native Tree-sitter Benchmark ===");
    println!("WASM Go cold load:      {cold_go_ms:.2} ms");
    println!("WASM YAML cold load:    {cold_yaml_ms:.2} ms");
    println!("WASM Go warm lookup:    {warm_go_us:.3} us");
    println!(
        "WASM Go ({} lines): parse={go_parse_ms:.2} ms, highlight={:.2} ms ({go_lines_per_sec:.0} lines/s, {go_ms_per_50_line_frame:.3} ms / 50-line frame, spans={go_spans})",
        go_lines.len(),
        go_hi_secs * 1000.0
    );
    println!(
        "Native Rust ({} lines): parse={rs_parse_ms:.2} ms, highlight={:.2} ms ({rs_lines_per_sec:.0} lines/s, {rs_ms_per_50_line_frame:.3} ms / 50-line frame, spans={rs_spans})",
        rust_lines.len(),
        rs_hi_secs * 1000.0
    );
    assert!(go_spans > 1000);
    assert!(rs_spans > 1000);
}
