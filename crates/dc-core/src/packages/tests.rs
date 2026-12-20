use super::*;
use std::fs;
use tempfile::TempDir;

#[test]
fn detects_package_managers_from_lockfiles_and_manifest_field() {
    let pnpm_dir = TempDir::new().expect("pnpm temp dir");
    fs::write(
        pnpm_dir.path().join("pnpm-lock.yaml"),
        "lockfileVersion: '9.0'\n",
    )
    .expect("write pnpm lock");
    assert_eq!(
        detect_package_manager(pnpm_dir.path()),
        PackageManagerKind::Pnpm
    );

    let npm_dir = TempDir::new().expect("npm temp dir");
    fs::write(npm_dir.path().join("package-lock.json"), "{}").expect("write npm lock");
    assert_eq!(
        detect_package_manager(npm_dir.path()),
        PackageManagerKind::Npm
    );

    let yarn_dir = TempDir::new().expect("yarn temp dir");
    fs::write(yarn_dir.path().join("yarn.lock"), "# yarn").expect("write yarn lock");
    assert_eq!(
        detect_package_manager(yarn_dir.path()),
        PackageManagerKind::Yarn
    );

    let bun_dir = TempDir::new().expect("bun temp dir");
    fs::write(bun_dir.path().join("bun.lock"), "{}").expect("write bun lock");
    assert_eq!(
        detect_package_manager(bun_dir.path()),
        PackageManagerKind::Bun
    );

    let field_dir = TempDir::new().expect("packageManager field dir");
    fs::write(
        field_dir.path().join("package.json"),
        r#"{"name":"demo","packageManager":"pnpm@10.28.0"}"#,
    )
    .expect("write package.json");
    assert_eq!(
        detect_package_manager(field_dir.path()),
        PackageManagerKind::Pnpm
    );
}

#[test]
fn scans_pnpm_monorepo_detects_frameworks_and_extracts_exact_script_line_numbers() {
    let root = TempDir::new().expect("workspace temp dir");
    fs::write(
        root.path().join("pnpm-workspace.yaml"),
        "packages:\n  - 'apps/*'\n  - \"packages/*\"\n",
    )
    .expect("write pnpm-workspace.yaml");
    fs::write(
        root.path().join("package.json"),
        "{\n\
  \"name\": \"dev-commander\",\n\
  \"version\": \"0.1.0\",\n\
  \"scripts\": {\n\
\"start\": \"pnpm --filter web start\",\n\
\"build\": \"pnpm -r build\",\n\
\"check\": \"pnpm lint && pnpm test\"\n\
  },\n\
  \"dependencies\": {\n\
\"start\": \"1.0.0\"\n\
  }\n\
}\n",
    )
    .expect("write root package.json");

    // Angular app
    let ng_dir = root.path().join("apps").join("angular-app");
    fs::create_dir_all(&ng_dir).expect("create angular dir");
    fs::write(
        ng_dir.join("package.json"),
        r#"{"name":"@ws/angular-app","version":"1.0.0","dependencies":{"@angular/core":"^22.0.0"},"scripts":{"dev":"ng serve"}}"#,
    )
    .expect("write angular package.json");

    // NestJS API
    let nest_dir = root.path().join("apps").join("nest-api");
    fs::create_dir_all(&nest_dir).expect("create nest dir");
    fs::write(
        nest_dir.join("package.json"),
        r#"{"name":"@ws/nest-api","version":"1.0.0","dependencies":{"@nestjs/core":"^11.0.0"}}"#,
    )
    .expect("write nest package.json");

    // Vue app
    let vue_dir = root.path().join("packages").join("vue-widget");
    fs::create_dir_all(&vue_dir).expect("create vue dir");
    fs::write(
        vue_dir.join("package.json"),
        r#"{"name":"@ws/vue-widget","version":"1.0.0","dependencies":{"vue":"^3.5.0"}}"#,
    )
    .expect("write vue package.json");

    // React app
    let react_dir = root.path().join("packages").join("react-ui");
    fs::create_dir_all(&react_dir).expect("create react dir");
    fs::write(
        react_dir.join("package.json"),
        r#"{"name":"@ws/react-ui","version":"1.0.0","dependencies":{"react":"^19.0.0"}}"#,
    )
    .expect("write react package.json");

    // Ignored node_modules package must be skipped
    let ignored = root.path().join("node_modules").join("fake-pkg");
    fs::create_dir_all(&ignored).expect("create node_modules");
    fs::write(ignored.join("package.json"), r#"{"name":"should-skip"}"#)
        .expect("write skipped package.json");

    let report = scan_workspace_packages(root.path()).expect("scan workspace");
    assert_eq!(report.package_manager, PackageManagerKind::Pnpm);
    assert!(report.is_monorepo);
    assert_eq!(report.workspace_globs, vec!["apps/*", "packages/*"]);
    assert_eq!(report.packages.len(), 5);

    let root_pkg = &report.packages[0];
    assert_eq!(root_pkg.rel_dir, ".");
    assert_eq!(root_pkg.scripts.len(), 3);
    assert_eq!(root_pkg.scripts[0].name, "start");
    assert_eq!(root_pkg.scripts[0].line_number, 5);
    assert_eq!(root_pkg.scripts[1].name, "build");
    assert_eq!(root_pkg.scripts[1].line_number, 6);
    assert_eq!(root_pkg.scripts[2].name, "check");
    assert_eq!(root_pkg.scripts[2].line_number, 7);

    let find_pkg = |rel: &str| {
        report
            .packages
            .iter()
            .find(|p| p.rel_dir == rel)
            .expect("find package")
    };
    assert!(
        find_pkg("apps/angular-app")
            .frameworks
            .contains(&FrameworkKind::Angular)
    );
    assert!(
        find_pkg("apps/nest-api")
            .frameworks
            .contains(&FrameworkKind::NestJs)
    );
    assert!(
        find_pkg("packages/vue-widget")
            .frameworks
            .contains(&FrameworkKind::Vue)
    );
    assert!(
        find_pkg("packages/react-ui")
            .frameworks
            .contains(&FrameworkKind::React)
    );
}

#[test]
fn persists_and_loads_run_configurations_atomically() {
    let dir = TempDir::new().expect("temp dir");
    let cfg_path = dir.path().join(RUN_CONFIGS_FILE_NAME);

    let initial = load_run_configurations(&cfg_path).expect("load missing");
    assert!(initial.is_empty());

    let configs = vec![
        RunConfiguration {
            id: "run-web".to_string(),
            name: "IDE Dev".to_string(),
            kind: RunConfigKind::NpmScript,
            command: "start".to_string(),
            args: vec!["--port".to_string(), "1460".to_string()],
            cwd: ".".to_string(),
            package_manager: Some(PackageManagerKind::Pnpm),
            compound_ids: vec![],
        },
        RunConfiguration {
            id: "run-stack".to_string(),
            name: "Full Stack".to_string(),
            kind: RunConfigKind::Compound,
            command: String::new(),
            args: vec![],
            cwd: ".".to_string(),
            package_manager: None,
            compound_ids: vec!["run-web".to_string()],
        },
    ];

    save_run_configurations(&cfg_path, &configs).expect("save configs");
    let loaded = load_run_configurations(&cfg_path).expect("load configs");
    assert_eq!(loaded, configs);
}

#[test]
fn generates_angular_nest_vue_and_react_files_cleanly() {
    let ng = generate_framework_files(
        FrameworkGeneratorKind::AngularComponent,
        "UserProfile",
        "apps/ide/src/app/users",
    )
    .expect("generate angular component");
    assert_eq!(ng.len(), 2);
    assert_eq!(
        ng[0].rel_path,
        "apps/ide/src/app/users/user-profile.component.ts"
    );
    assert!(!ng[0].content.contains("standalone: true"));
    assert!(!ng[0].content.contains("ChangeDetectionStrategy"));
    assert!(ng[0].content.contains("signal<number>"));
    assert!(ng[0].content.contains("selector: 'dc-user-profile'"));

    let nest = generate_framework_files(
        FrameworkGeneratorKind::NestController,
        "billing-item",
        "apps/api/src/billing",
    )
    .expect("generate nest controller");
    assert_eq!(
        nest[0].rel_path,
        "apps/api/src/billing/billing-item.controller.ts"
    );
    assert!(nest[0].content.contains("@Controller('billing-item')"));

    let vue = generate_framework_files(
        FrameworkGeneratorKind::VueComponent,
        "status-badge",
        "packages/ui/src",
    )
    .expect("generate vue component");
    assert_eq!(vue[0].rel_path, "packages/ui/src/StatusBadge.vue");
    assert!(vue[0].content.contains("<script setup lang=\"ts\">"));

    let react = generate_framework_files(
        FrameworkGeneratorKind::ReactComponent,
        "data_card",
        "packages/web/src",
    )
    .expect("generate react component");
    assert_eq!(react[0].rel_path, "packages/web/src/DataCard.tsx");
    assert!(react[0].content.contains("export function DataCard"));

    let invalid = generate_framework_files(FrameworkGeneratorKind::ReactHook, "   ", "src");
    assert!(invalid.is_err());

    let traversal = generate_framework_files(
        FrameworkGeneratorKind::VueComposable,
        "counter",
        "../outside",
    );
    assert!(traversal.is_err());
}

#[test]
fn finds_linked_files_for_angular_and_nestjs() {
    let dir = TempDir::new().expect("linked files dir");

    // Angular component quad
    let ng_ts = dir.path().join("hero-card.component.ts");
    let ng_html = dir.path().join("hero-card.component.html");
    let ng_css = dir.path().join("hero-card.component.css");
    let ng_spec = dir.path().join("hero-card.component.spec.ts");
    fs::write(&ng_ts, "").expect("write ts");
    fs::write(&ng_html, "").expect("write html");
    fs::write(&ng_css, "").expect("write css");
    fs::write(&ng_spec, "").expect("write spec");

    let ng_linked = find_linked_files(&ng_ts);
    assert_eq!(ng_linked.len(), 3);
    assert!(
        ng_linked
            .iter()
            .any(|p| p.ends_with("hero-card.component.html"))
    );
    assert!(
        ng_linked
            .iter()
            .any(|p| p.ends_with("hero-card.component.css"))
    );
    assert!(
        ng_linked
            .iter()
            .any(|p| p.ends_with("hero-card.component.spec.ts"))
    );

    // NestJS controller <-> service <-> module
    let nest_ctrl = dir.path().join("orders.controller.ts");
    let nest_svc = dir.path().join("orders.service.ts");
    let nest_mod = dir.path().join("orders.module.ts");
    fs::write(&nest_ctrl, "").expect("write ctrl");
    fs::write(&nest_svc, "").expect("write svc");
    fs::write(&nest_mod, "").expect("write mod");

    let nest_linked = find_linked_files(&nest_ctrl);
    assert_eq!(nest_linked.len(), 2);
    assert!(nest_linked.iter().any(|p| p.ends_with("orders.service.ts")));
    assert!(nest_linked.iter().any(|p| p.ends_with("orders.module.ts")));
}

#[test]
fn writes_generated_files_atomically_and_refuses_overwrite() {
    let dir = TempDir::new().expect("write gen dir");
    let files =
        generate_framework_files(FrameworkGeneratorKind::AngularPipe, "trimText", "src/pipes")
            .expect("generate pipe");
    let written = write_generated_files(dir.path(), &files).expect("write files");
    assert_eq!(written.len(), 1);
    assert!(dir.path().join("src/pipes/trim-text.pipe.ts").is_file());

    let duplicate = write_generated_files(dir.path(), &files);
    assert!(duplicate.is_err());

    let drive_err = write_generated_files(
        dir.path(),
        &[GeneratedFile {
            rel_path: "C:\\Windows\\evil.ts".to_string(),
            content: "export {};".to_string(),
        }],
    );
    assert!(drive_err.is_err());
}
