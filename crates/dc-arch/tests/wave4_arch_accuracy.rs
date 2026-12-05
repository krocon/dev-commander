use dc_arch::{
    ArchEdgeKind, extract_external_lockfile_graph, extract_file_import_graph,
    extract_type_component_graph, extract_workspace_graph,
};
use std::fs;
use std::path::Path;
use tempfile::TempDir;

#[test]
fn parses_complex_cargo_toml_tsconfig_extends_rust_2018_multiline_di_and_multi_version_lockfiles() {
    let ws = TempDir::new().expect("ws");

    // 1. Complex Cargo.toml with `[dependencies.foo]`, `[target.'cfg(...)'.dependencies]`, `workspace = true`, `#` in string
    fs::write(
        ws.path().join("Cargo.toml"),
        r#"
[workspace]
members = ["crates/**"]
exclude = ["crates/ignored-crate"]

[workspace.dependencies]
dc-a = { path = "crates/dc-a" }
"#,
    )
    .expect("root cargo");
    fs::create_dir_all(ws.path().join("crates/dc-a/src/nested")).expect("mkdir dc-a");
    fs::create_dir_all(ws.path().join("crates/dc-b/src")).expect("mkdir dc-b");
    fs::create_dir_all(ws.path().join("crates/ignored-crate/src")).expect("mkdir ignored");

    fs::write(
        ws.path().join("crates/dc-a/Cargo.toml"),
        r#"
[package]
name = "dc-a"
version = "0.1.0"
description = "Uses # hash inside description safely"
"#,
    )
    .expect("dc-a cargo");
    fs::write(
        ws.path().join("crates/dc-b/Cargo.toml"),
        r#"
[package]
name = "dc-b"
version = "0.1.0"

[dependencies.dc-a]
workspace = true

[target.'cfg(unix)'.dependencies]
libc = "0.2"
"#,
    )
    .expect("dc-b cargo");
    fs::write(
        ws.path().join("crates/ignored-crate/Cargo.toml"),
        "[package]\nname = \"ignored-crate\"\nversion = \"0.1.0\"\n",
    )
    .expect("ignored cargo");

    // 2. Rust 2018 submodules (`nested.rs` -> `nested/leaf.rs`) & cross-crate imports + brace imports
    fs::write(
        ws.path().join("crates/dc-a/src/lib.rs"),
        "pub mod nested;\n",
    )
    .expect("dc-a lib");
    fs::write(
        ws.path().join("crates/dc-a/src/nested.rs"),
        "pub mod leaf;\npub use self::leaf::Leaf;\n",
    )
    .expect("nested.rs");
    fs::write(
        ws.path().join("crates/dc-a/src/nested/leaf.rs"),
        "pub struct Leaf;\n",
    )
    .expect("leaf.rs");
    fs::write(
        ws.path().join("crates/dc-b/src/lib.rs"),
        "use dc_a::nested::leaf::Leaf;\npub fn make() -> Leaf { Leaf }\n",
    )
    .expect("dc-b lib");

    // 3. tsconfig extends chain + package.json exports subpath
    fs::write(
        ws.path().join("tsconfig.base.json"),
        r#"{ "compilerOptions": { "baseUrl": ".", "paths": { "@core/*": ["packages/core/src/*"] } } }"#,
    )
    .expect("tsconfig.base");
    fs::write(
        ws.path().join("tsconfig.json"),
        r#"{ "extends": "./tsconfig.base.json", "compilerOptions": { "paths": { "@app/*": ["apps/web/src/*"] } } }"#,
    )
    .expect("tsconfig");
    fs::write(
        ws.path().join("pnpm-workspace.yaml"),
        "packages:\n  - 'packages/*'\n  - 'apps/*'\n  - '!packages/excluded'\n",
    )
    .expect("pnpm-ws");

    fs::create_dir_all(ws.path().join("packages/core/src")).expect("mkdir core");
    fs::create_dir_all(ws.path().join("packages/excluded/src")).expect("mkdir excluded");
    fs::create_dir_all(ws.path().join("apps/web/src")).expect("mkdir web");
    fs::write(
        ws.path().join("packages/core/package.json"),
        r#"{ "name": "@demo/core", "exports": { ".": "./src/index.ts", "./util": { "import": "./src/util.ts" } } }"#,
    )
    .expect("core pkg");
    fs::write(
        ws.path().join("packages/core/src/index.ts"),
        "export * from './util';\n",
    )
    .expect("idx");
    fs::write(
        ws.path().join("packages/core/src/util.ts"),
        "export const U = 1;\n",
    )
    .expect("util");
    fs::write(
        ws.path().join("packages/excluded/package.json"),
        r#"{ "name": "@demo/excluded" }"#,
    )
    .expect("excl");
    fs::write(
        ws.path().join("apps/web/package.json"),
        r#"{ "name": "@demo/web", "dependencies": { "@demo/core": "workspace:*" } }"#,
    )
    .expect("web pkg");
    fs::write(
        ws.path().join("apps/web/src/main.ts"),
        "import { U } from '@demo/core/util';\nconsole.log(U);\n",
    )
    .expect("web main");

    // 4. Multi-version Cargo.lock (`syn` 1.0.109 AND 2.0.90!)
    fs::write(
        ws.path().join("Cargo.lock"),
        r#"
[[package]]
name = "syn"
version = "1.0.109"
dependencies = ["proc-macro2 1.0.80"]

[[package]]
name = "syn"
version = "2.0.90"
dependencies = ["proc-macro2 1.0.80"]

[[package]]
name = "proc-macro2"
version = "1.0.80"

[[package]]
name = "user-a"
version = "0.1.0"
dependencies = ["syn 1.0.109"]

[[package]]
name = "user-b"
version = "0.1.0"
dependencies = ["syn 2.0.90"]
"#,
    )
    .expect("cargo lock");

    let ws_graph = extract_workspace_graph(ws.path()).expect("workspace graph");
    assert!(ws_graph.nodes.iter().any(|n| n.label == "dc-a"));
    assert!(ws_graph.nodes.iter().any(|n| n.label == "dc-b"));
    assert!(!ws_graph.nodes.iter().any(|n| n.label == "ignored-crate"));
    assert!(!ws_graph.nodes.iter().any(|n| n.label == "@demo/excluded"));
    assert!(
        ws_graph
            .edges
            .iter()
            .any(|e| e.source.contains("dc-b") && e.target.contains("dc-a")),
        "expected dc-b -> dc-a edge from [dependencies.dc-a] workspace=true"
    );

    let file_graph = extract_file_import_graph(ws.path()).expect("file graph");
    assert!(
        file_graph.edges.iter().any(|e| {
            e.source == "crates/dc-a/src/nested.rs" && e.target == "crates/dc-a/src/nested/leaf.rs"
        }),
        "Rust 2018 submodule nested.rs -> nested/leaf.rs must resolve"
    );
    assert!(
        file_graph.edges.iter().any(|e| {
            e.source == "crates/dc-b/src/lib.rs" && e.target == "crates/dc-a/src/nested/leaf.rs"
        }),
        "Cross-crate Rust use dc_a::nested::leaf::Leaf must resolve"
    );
    assert!(
        file_graph.edges.iter().any(|e| {
            e.source == "apps/web/src/main.ts" && e.target == "packages/core/src/util.ts"
        }),
        "package.json exports subpath @demo/core/util must resolve"
    );

    let lock_graph = extract_external_lockfile_graph(ws.path()).expect("lock graph");
    assert!(lock_graph.nodes.iter().any(|n| n.id == "cargo:syn@1.0.109"));
    assert!(lock_graph.nodes.iter().any(|n| n.id == "cargo:syn@2.0.90"));
    assert!(
        lock_graph
            .edges
            .iter()
            .any(|e| e.source == "cargo:user-a" && e.target == "cargo:syn@1.0.109")
    );
    assert!(
        lock_graph
            .edges
            .iter()
            .any(|e| e.source == "cargo:user-b" && e.target == "cargo:syn@2.0.90")
    );

    // 5. Multi-line TypeScript constructor Angular DI + qualified Config disambiguation!
    let type_graph = extract_type_component_graph(&[
        (
            "packages/a/service.ts".to_string(),
            "@Injectable()\nexport class AuthService {}\nexport interface Config { a: number; }\n"
                .to_string(),
        ),
        (
            "packages/b/other.ts".to_string(),
            "export interface Config { b: string; }\n".to_string(),
        ),
        (
            "packages/a/login.component.ts".to_string(),
            r#"
@Component({ selector: 'app-login' })
export class LoginComponent {
  constructor(
    private readonly auth: AuthService,
    private readonly cfg: Config,
  ) {}
}
"#
            .to_string(),
        ),
    ]);
    assert!(
        type_graph.edges.iter().any(|e| {
            e.source == "packages/a/login.component.ts::LoginComponent"
                && e.target == "packages/a/service.ts::AuthService"
                && e.kind == ArchEdgeKind::InjectDi
        }),
        "multi-line TS constructor must emit InjectDi edge: {:?}",
        type_graph.edges
    );
    // `Config` inside `packages/a` resolves to `packages/a/service.ts::Config`, NOT `packages/b/other.ts::Config`!
    assert!(type_graph.edges.iter().any(|e| {
        e.source == "packages/a/login.component.ts::LoginComponent"
            && e.target == "packages/a/service.ts::Config"
    }));
}

#[test]
fn extracts_real_dev_commander_workspace_architecture_graph() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .expect("repo root");
    let graph = extract_workspace_graph(repo_root).expect("dev-commander workspace graph");
    assert!(graph.nodes.iter().any(|n| n.label == "dc-core"));
    assert!(graph.nodes.iter().any(|n| n.label == "dc-ai"));
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.label == "@dev-commander/ui-kit")
    );
    assert!(
        graph
            .nodes
            .iter()
            .any(|n| n.label == "@dev-commander/ide-workbench")
    );
    assert!(
        graph
            .edges
            .iter()
            .any(|e| e.source.contains("dc-ai") && e.target.contains("dc-core"))
    );
}
