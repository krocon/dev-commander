use super::*;
use crate::models::{ArchEdgeKind, ArchGraphLevel, ArchNodeKind};
use tempfile::TempDir;

#[test]
fn extracts_workspace_graph_from_js_and_cargo_monorepo() {
    let tmp = TempDir::new().expect("create tempdir");
    std::fs::write(
        tmp.path().join("pnpm-workspace.yaml"),
        "packages:\n  - 'packages/*'\n  - 'apps/*'\n",
    )
    .expect("write pnpm-workspace");
    std::fs::create_dir_all(tmp.path().join("packages/ui-kit")).expect("mkdir ui-kit");
    std::fs::create_dir_all(tmp.path().join("apps/ide")).expect("mkdir ide");
    std::fs::write(
        tmp.path().join("packages/ui-kit/package.json"),
        r#"{"name":"@dc/ui-kit","version":"0.1.0","dependencies":{"lucide":"^1.0.0"}}"#,
    )
    .expect("write ui-kit pkg");
    std::fs::write(
        tmp.path().join("apps/ide/package.json"),
        r#"{"name":"@dc/ide","version":"0.1.0","dependencies":{"@dc/ui-kit":"workspace:*"}}"#,
    )
    .expect("write ide pkg");

    std::fs::write(
        tmp.path().join("Cargo.toml"),
        "[workspace]\nmembers = [\n  \"crates/core\",\n  \"crates/engine\"\n]\n",
    )
    .expect("write root Cargo.toml");
    std::fs::create_dir_all(tmp.path().join("crates/core")).expect("mkdir core");
    std::fs::create_dir_all(tmp.path().join("crates/engine")).expect("mkdir engine");
    std::fs::write(
        tmp.path().join("crates/core/Cargo.toml"),
        "[package]\nname = \"demo-core\"\nversion = \"0.1.0\"\n[dependencies]\nserde = \"1.0\"\n",
    )
    .expect("write core Cargo.toml");
    std::fs::write(
            tmp.path().join("crates/engine/Cargo.toml"),
            "[package]\nname = \"demo-engine\"\nversion = \"0.1.0\"\n[dependencies]\ndemo-core = { path = \"../core\" }\n",
        )
        .expect("write engine Cargo.toml");

    let report = extract_workspace_graph(tmp.path()).expect("extract workspace graph");
    assert_eq!(report.level, ArchGraphLevel::Workspace);
    assert!(report.nodes.iter().any(|n| n.id == "packages/ui-kit"));
    assert!(report.nodes.iter().any(|n| n.id == "apps/ide"));
    assert!(report.nodes.iter().any(|n| n.id == "crates/core"));
    assert!(report.nodes.iter().any(|n| n.id == "crates/engine"));
    assert!(
        report
            .edges
            .iter()
            .any(|e| e.source == "apps/ide" && e.target == "packages/ui-kit")
    );
    assert!(
        report
            .edges
            .iter()
            .any(|e| e.source == "crates/engine" && e.target == "crates/core")
    );
}

#[test]
fn extracts_file_import_graph_with_tsconfig_paths_and_rust_mods() {
    let tmp = TempDir::new().expect("create tempdir");
    std::fs::create_dir_all(tmp.path().join("src/core")).expect("mkdir core");
    std::fs::create_dir_all(tmp.path().join("src/features")).expect("mkdir features");
    std::fs::create_dir_all(tmp.path().join("crates/app/src")).expect("mkdir rust src");

    std::fs::write(
        tmp.path().join("tsconfig.json"),
        r#"{
  // JSONC comment supported
  "compilerOptions": {
    "baseUrl": ".",
    "paths": {
      "@core/*": ["src/core/*"]
    }
  }
}"#,
    )
    .expect("write tsconfig");

    std::fs::write(
        tmp.path().join("src/core/config.ts"),
        "export const API_URL = '/api';\n",
    )
    .expect("write config.ts");
    std::fs::write(
        tmp.path().join("src/features/dashboard.ts"),
        "import { API_URL } from '@core/config';\nexport const endpoint = API_URL;\n",
    )
    .expect("write dashboard.ts");
    std::fs::write(
        tmp.path().join("src/features/dashboard.spec.ts"),
        "import { endpoint } from './dashboard';\nexport const ok = Boolean(endpoint);\n",
    )
    .expect("write dashboard.spec.ts");

    std::fs::write(
        tmp.path().join("crates/app/src/lib.rs"),
        "pub mod helper;\nuse crate::helper::run;\n",
    )
    .expect("write lib.rs");
    std::fs::write(
        tmp.path().join("crates/app/src/helper.rs"),
        "pub fn run() {}\n",
    )
    .expect("write helper.rs");

    let report = extract_file_import_graph(tmp.path()).expect("extract file imports");
    assert!(
        report.edges.iter().any(|e| {
            e.source == "src/features/dashboard.ts" && e.target == "src/core/config.ts"
        })
    );
    assert!(report.edges.iter().any(|e| {
        e.source == "src/features/dashboard.spec.ts" && e.target == "src/features/dashboard.ts"
    }));
    assert!(report.edges.iter().any(|e| {
        e.source == "crates/app/src/lib.rs" && e.target == "crates/app/src/helper.rs"
    }));
    let spec_node = report
        .nodes
        .iter()
        .find(|n| n.id == "src/features/dashboard.spec.ts")
        .expect("spec node");
    assert!(spec_node.is_test);
}

#[test]
fn extracts_type_component_graph_for_angular_and_rust() {
    let files = vec![
        (
            "src/auth.service.ts".to_string(),
            r#"
export interface AuthProvider {
    token(): string;
}

@Injectable({ providedIn: 'root' })
export class AuthService implements AuthProvider {
    token(): string { return 'ok'; }
}
"#
            .to_string(),
        ),
        (
            "src/login.component.ts".to_string(),
            r#"
@Component({
    selector: 'dc-login',
    template: ''
})
export class LoginComponent {
    private readonly auth = inject(AuthService);
}
"#
            .to_string(),
        ),
        (
            "crates/core/src/store.rs".to_string(),
            r#"
pub trait Storage {}
pub struct MemoryCache;
pub struct DiskStore {
    pub cache: MemoryCache,
}
impl Storage for DiskStore {}
"#
            .to_string(),
        ),
    ];

    let report = extract_type_component_graph(&files);
    assert_eq!(report.level, ArchGraphLevel::TypeComponent);
    assert!(
        report
            .nodes
            .iter()
            .any(|n| n.label == "LoginComponent" && n.kind == ArchNodeKind::Component)
    );
    assert!(
        report
            .nodes
            .iter()
            .any(|n| n.label == "AuthService" && n.kind == ArchNodeKind::Service)
    );
    assert!(report.edges.iter().any(|e| {
        e.source.ends_with("::LoginComponent")
            && e.target.ends_with("::AuthService")
            && e.kind == ArchEdgeKind::InjectDi
    }));
    assert!(report.edges.iter().any(|e| {
        e.source.ends_with("::AuthService")
            && e.target.ends_with("::AuthProvider")
            && e.kind == ArchEdgeKind::Implements
    }));
    assert!(report.edges.iter().any(|e| {
        e.source.ends_with("::DiskStore")
            && e.target.ends_with("::Storage")
            && e.kind == ArchEdgeKind::Implements
    }));
    assert!(report.edges.iter().any(|e| {
        e.source.ends_with("::DiskStore")
            && e.target.ends_with("::MemoryCache")
            && e.kind == ArchEdgeKind::Composition
    }));
}

#[test]
fn extracts_external_lockfile_graph_from_cargo_and_pnpm_locks() {
    let tmp = TempDir::new().expect("create tempdir");
    std::fs::write(
        tmp.path().join("package.json"),
        r#"{"name":"demo","dependencies":{"angular-core":"^22.0.0"}}"#,
    )
    .expect("write package.json");
    std::fs::write(
        tmp.path().join("pnpm-lock.yaml"),
        r#"lockfileVersion: '9.0'
snapshots:
  angular-core@22.0.0:
    dependencies:
      rxjs: 7.8.1
"#,
    )
    .expect("write pnpm-lock");
    std::fs::write(
        tmp.path().join("Cargo.lock"),
        r#"version = 3

[[package]]
name = "serde"
version = "1.0.210"
dependencies = [
 "serde_derive",
]

[[package]]
name = "serde_derive"
version = "1.0.210"
"#,
    )
    .expect("write Cargo.lock");

    let report = extract_external_lockfile_graph(tmp.path()).expect("extract lockfiles");
    assert_eq!(report.level, ArchGraphLevel::ExternalDeps);
    assert!(report.edges.iter().any(|e| {
        e.source == "npm:angular-core"
            && e.target == "npm:rxjs"
            && e.kind == ArchEdgeKind::ExternalTransitive
    }));
    assert!(report.edges.iter().any(|e| {
        e.source == "cargo:serde"
            && e.target == "cargo:serde_derive"
            && e.kind == ArchEdgeKind::ExternalTransitive
    }));
}
