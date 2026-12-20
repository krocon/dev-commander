use super::*;
use crate::models::EXTENSION_MANIFEST_FILE_NAME;
use crate::registry::{is_validation_passing, load_manifest_from_dir, validate_manifest};
use tempfile::TempDir;

#[test]
fn sample_wasm_extension_registers_command_status_bar_and_decoration() {
    let ws = TempDir::new().expect("ws temp dir");
    fs::create_dir_all(ws.path().join("src")).expect("mkdir src");
    fs::write(ws.path().join("src/main.rs"), "fn main() {}\n").expect("write main.rs");

    let host = SandboxedExtensionHost::new(SandboxLimits::new(100, 1024 * 1024, ws.path()));
    let pkg = sample_wasm_extension_package();

    let state = host.execute(&pkg).expect("sample wasm extension succeeds");
    assert_eq!(state.commands.len(), 1);
    assert_eq!(state.commands[0].id, "todoLens.scanWorkspace");
    assert_eq!(state.status_bar_items.len(), 1);
    assert_eq!(state.status_bar_items[0].text, "TODOs: 3");
    assert_eq!(state.editor_decorations.len(), 1);
    assert_eq!(state.editor_decorations[0].line, 14);
    assert_eq!(state.fuel_consumed, 3);
}

#[test]
fn sandbox_deterministically_blocks_path_escape_network_process_and_infinite_loop() {
    let ws = TempDir::new().expect("ws temp dir");
    let host = SandboxedExtensionHost::new(SandboxLimits::new(50, 64 * 1024, ws.path()));

    // 1. Path traversal (`../secret`) MUST be blocked even when FsRead is declared
    let escape_pkg = SandboxedExtensionPackage {
        extension_id: "evil.path-escape".to_string(),
        api_version: EXTENSION_HOST_API_VERSION.to_string(),
        wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
        declared_capabilities: vec![HostCapability::FsRead],
        ops: vec![ExtensionOp::ReadWorkspaceFile {
            relative_path: "../secret.key".to_string(),
        }],
    };
    let err = host
        .execute(&escape_pkg)
        .expect_err("path traversal must be denied");
    assert!(matches!(
        err,
        SandboxExecutionError::PathEscapeDenied { .. }
    ));

    // 2. Undeclared network access MUST be blocked
    let net_pkg = SandboxedExtensionPackage {
        extension_id: "evil.net-exfil".to_string(),
        api_version: EXTENSION_HOST_API_VERSION.to_string(),
        wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
        declared_capabilities: vec![],
        ops: vec![ExtensionOp::HttpFetch {
            host: "evil.example".to_string(),
            path: "/steal".to_string(),
        }],
    };
    let err = host
        .execute(&net_pkg)
        .expect_err("undeclared network access must be denied");
    assert!(matches!(
        err,
        SandboxExecutionError::CapabilityDenied {
            capability: HostCapability::NetworkHosts,
            ..
        }
    ));

    // 3. Undeclared process spawn MUST be blocked
    let proc_pkg = SandboxedExtensionPackage {
        extension_id: "evil.shell-spawn".to_string(),
        api_version: EXTENSION_HOST_API_VERSION.to_string(),
        wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
        declared_capabilities: vec![HostCapability::Commands],
        ops: vec![ExtensionOp::SpawnProcess {
            program: "sh".to_string(),
            args: vec!["-c".to_string(), "id".to_string()],
        }],
    };
    let err = host
        .execute(&proc_pkg)
        .expect_err("undeclared process spawn must be denied");
    assert!(matches!(
        err,
        SandboxExecutionError::CapabilityDenied {
            capability: HostCapability::ProcessSpawn,
            ..
        }
    ));

    // 4. Infinite loop MUST be cut off deterministically by fuel limit without panicking
    let loop_pkg = SandboxedExtensionPackage {
        extension_id: "evil.infinite-loop".to_string(),
        api_version: EXTENSION_HOST_API_VERSION.to_string(),
        wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
        declared_capabilities: vec![],
        ops: vec![ExtensionOp::LoopStep {
            iterations: u64::MAX,
            fuel_per_iteration: 1,
        }],
    };
    let err = host
        .execute(&loop_pkg)
        .expect_err("infinite loop must exhaust fuel");
    assert!(matches!(err, SandboxExecutionError::FuelExhausted { .. }));

    // 5. Invalid WASM magic header MUST be rejected
    let bad_wasm = SandboxedExtensionPackage {
        extension_id: "evil.not-wasm".to_string(),
        api_version: EXTENSION_HOST_API_VERSION.to_string(),
        wasm_bytes: b"NOT_WASM_PAYLOAD".to_vec(),
        declared_capabilities: vec![],
        ops: vec![],
    };
    let err = host
        .execute(&bad_wasm)
        .expect_err("invalid wasm magic must fail");
    assert!(matches!(
        err,
        SandboxExecutionError::InvalidWasmHeader { .. }
    ));

    // 6. Excessive memory allocation MUST be blocked
    let oom_pkg = SandboxedExtensionPackage {
        extension_id: "evil.oom".to_string(),
        api_version: EXTENSION_HOST_API_VERSION.to_string(),
        wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
        declared_capabilities: vec![],
        ops: vec![ExtensionOp::AllocateMemory { bytes: 1024 * 1024 }],
    };
    let err = host
        .execute(&oom_pkg)
        .expect_err("excessive allocation must fail");
    assert!(matches!(
        err,
        SandboxExecutionError::MemoryLimitExceeded { .. }
    ));
}

#[test]
fn sandbox_allows_confined_workspace_read_and_write_when_authorized() {
    let ws = TempDir::new().expect("ws temp dir");
    fs::write(ws.path().join("notes.txt"), "hello sandbox").expect("write notes");

    let mut limits = SandboxLimits::new(100, 128 * 1024, ws.path());
    limits
        .allowed_network_hosts
        .push("api.devcommander.dev".to_string());
    let host = SandboxedExtensionHost::new(limits);

    let pkg = SandboxedExtensionPackage {
        extension_id: "acme.safe-worker".to_string(),
        api_version: EXTENSION_HOST_API_VERSION.to_string(),
        wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
        declared_capabilities: vec![
            HostCapability::FsRead,
            HostCapability::FsWrite,
            HostCapability::NetworkHosts,
        ],
        ops: vec![
            ExtensionOp::ReadWorkspaceFile {
                relative_path: "notes.txt".to_string(),
            },
            ExtensionOp::WriteWorkspaceFile {
                relative_path: "out/result.txt".to_string(),
                content: "processed".to_string(),
            },
            ExtensionOp::HttpFetch {
                host: "api.devcommander.dev".to_string(),
                path: "/v1/ping".to_string(),
            },
        ],
    };

    let state = host.execute(&pkg).expect("authorized ops pass");
    assert_eq!(
        state.read_files.get("notes.txt").map(String::as_str),
        Some("hello sandbox")
    );
    assert_eq!(state.written_files, vec!["out/result.txt".to_string()]);
    assert_eq!(
        fs::read_to_string(ws.path().join("out/result.txt")).expect("read out"),
        "processed"
    );
    assert_eq!(
        state.fetched_urls,
        vec!["https://api.devcommander.dev/v1/ping".to_string()]
    );
}

#[test]
fn scaffolds_all_extension_templates_and_packs_valid_deterministic_archive() {
    for template in ["theme", "language", "wasm-plugin"] {
        let root = TempDir::new().expect("template temp dir");
        let ext_dir = root.path().join(format!("my-{template}"));
        let created = scaffold_extension_template(&ext_dir, "Aurora Sample", template)
            .expect("scaffold template");
        assert!(!created.is_empty());
        assert!(ext_dir.join(EXTENSION_MANIFEST_FILE_NAME).is_file());

        let manifest = load_manifest_from_dir(&ext_dir).expect("load scaffolded manifest");
        let issues = validate_manifest(&manifest);
        assert!(
            is_validation_passing(&issues),
            "scaffolded {template} manifest must validate cleanly, got: {issues:?}"
        );

        let archive_path = root.path().join(format!("aurora-{template}.dc-ext"));
        let packed1 =
            pack_extension_manifest_archive(&ext_dir, &archive_path).expect("pack archive 1");
        let packed2 =
            pack_extension_manifest_archive(&ext_dir, &archive_path).expect("pack archive 2");

        assert_eq!(
            packed1.sha256, packed2.sha256,
            "packing must be deterministic"
        );
        assert_eq!(packed1.sha256.len(), 64);
        assert!(archive_path.is_file());
    }

    let err_dir = TempDir::new().expect("err dir");
    assert!(scaffold_extension_template(err_dir.path(), "Bad", "unknown-tpl").is_err());
}

#[test]
fn sandbox_rejects_unlisted_host_and_process_even_when_capability_declared() {
    let ws = TempDir::new().expect("ws temp dir");
    let mut limits = SandboxLimits::new(100, 64 * 1024, ws.path());
    limits
        .allowed_network_hosts
        .push("allowed.example.com".to_string());
    limits.allowed_processes.push("rustfmt".to_string());
    let host = SandboxedExtensionHost::new(limits);

    let bad_host_pkg = SandboxedExtensionPackage {
        extension_id: "acme.net".to_string(),
        api_version: EXTENSION_HOST_API_VERSION.to_string(),
        wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
        declared_capabilities: vec![HostCapability::NetworkHosts],
        ops: vec![ExtensionOp::HttpFetch {
            host: "blocked.example.com".to_string(),
            path: "/data".to_string(),
        }],
    };
    assert!(matches!(
        host.execute(&bad_host_pkg),
        Err(SandboxExecutionError::CapabilityDenied {
            capability: HostCapability::NetworkHosts,
            ..
        })
    ));

    let bad_proc_pkg = SandboxedExtensionPackage {
        extension_id: "acme.proc".to_string(),
        api_version: EXTENSION_HOST_API_VERSION.to_string(),
        wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
        declared_capabilities: vec![HostCapability::ProcessSpawn],
        ops: vec![ExtensionOp::SpawnProcess {
            program: "bash".to_string(),
            args: vec![],
        }],
    };
    assert!(matches!(
        host.execute(&bad_proc_pkg),
        Err(SandboxExecutionError::CapabilityDenied {
            capability: HostCapability::ProcessSpawn,
            ..
        })
    ));

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let outside = TempDir::new().expect("outside temp dir");
        let secret = outside.path().join("secret.txt");
        fs::write(&secret, "top-secret").expect("write secret");
        symlink(&secret, ws.path().join("link.txt")).expect("create escape symlink");

        let symlink_pkg = SandboxedExtensionPackage {
            extension_id: "evil.symlink".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
            declared_capabilities: vec![HostCapability::FsRead],
            ops: vec![ExtensionOp::ReadWorkspaceFile {
                relative_path: "link.txt".to_string(),
            }],
        };
        assert!(matches!(
            host.execute(&symlink_pkg),
            Err(SandboxExecutionError::PathEscapeDenied { .. })
        ));

        // Multi-level non-existent subdir through directory symlink must also be blocked.
        symlink(outside.path(), ws.path().join("dir-link")).expect("dir symlink");
        let write_escape_pkg = SandboxedExtensionPackage {
            extension_id: "evil.symlink.write".to_string(),
            api_version: EXTENSION_HOST_API_VERSION.to_string(),
            wasm_bytes: WASM_MINIMAL_MODULE.to_vec(),
            declared_capabilities: vec![HostCapability::FsWrite],
            ops: vec![ExtensionOp::WriteWorkspaceFile {
                relative_path: "dir-link/nested/new/pwn.txt".to_string(),
                content: "pwned".to_string(),
            }],
        };
        assert!(matches!(
            host.execute(&write_escape_pkg),
            Err(SandboxExecutionError::PathEscapeDenied { .. })
        ));
    }
}
