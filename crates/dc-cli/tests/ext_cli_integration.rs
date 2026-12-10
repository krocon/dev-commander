//! Integration tests for `dc ext new|build|test|publish` CLI workflow (Prompt 027).

use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn dc_bin() -> &'static str {
    env!("CARGO_BIN_EXE_dc")
}

fn repo_root() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

#[test]
fn dc_ext_new_scaffolds_wit_wasm_language_pack_and_theme_templates() {
    let tmp = TempDir::new().expect("tempdir");

    for (tpl, name) in [
        ("wasm", "My Wit Plugin"),
        ("language-pack", "My Lang Pack"),
        ("theme", "My Dark Theme"),
    ] {
        let out_dir = tmp.path().join(tpl);
        let output = Command::new(dc_bin())
            .args([
                "ext",
                "new",
                name,
                "--template",
                tpl,
                "--dir",
                out_dir.to_str().expect("utf8"),
            ])
            .output()
            .expect("run dc ext new");
        assert!(
            output.status.success(),
            "dc ext new ({tpl}) failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(out_dir.join("dc-extension.toml").is_file());
        if tpl == "wasm" {
            assert!(out_dir.join("wit/dc-extension-v1.wit").is_file());
            assert!(out_dir.join("Cargo.toml").is_file());
            assert!(out_dir.join("src/lib.rs").is_file());
        }
    }
}

#[test]
fn dc_ext_test_and_publish_work_on_reference_extensions() {
    let tmp = TempDir::new().expect("tempdir");
    let registry_dir = tmp.path().join("registry");
    let todo_dir = repo_root().join("extensions").join("reference-todo-linter");
    let lang_dir = repo_root().join("extensions").join("reference-lang-pack");

    // `dc ext test` on WASM reference extension
    let test_wasm = Command::new(dc_bin())
        .args(["ext", "test", todo_dir.to_str().expect("utf8")])
        .output()
        .expect("run dc ext test wasm");
    assert!(
        test_wasm.status.success(),
        "dc ext test wasm failed: {}",
        String::from_utf8_lossy(&test_wasm.stderr)
    );
    let stdout = String::from_utf8_lossy(&test_wasm.stdout);
    assert!(stdout.contains("wasmActivated=true"), "stdout: {stdout}");
    assert!(stdout.contains("manifestValid=true"), "stdout: {stdout}");

    // `dc ext test` on Language Pack reference extension
    let test_lp = Command::new(dc_bin())
        .args(["ext", "test", lang_dir.to_str().expect("utf8")])
        .output()
        .expect("run dc ext test lang pack");
    assert!(
        test_lp.status.success(),
        "dc ext test lang-pack failed: {}",
        String::from_utf8_lossy(&test_lp.stderr)
    );

    // `dc ext publish` into static registry -> writes .dc-ext archive + index.json
    let publish = Command::new(dc_bin())
        .args([
            "ext",
            "publish",
            todo_dir.to_str().expect("utf8"),
            "--registry-dir",
            registry_dir.to_str().expect("utf8"),
        ])
        .output()
        .expect("run dc ext publish");
    assert!(
        publish.status.success(),
        "dc ext publish failed: {}",
        String::from_utf8_lossy(&publish.stderr)
    );
    assert!(registry_dir.join("index.json").is_file());
}
