//! Docker & Container Registry Explorer engine (`crates/dc-docker`).
//!
//! Pure, Tauri-free, cross-platform Rust backend providing daemon auto-detection,
//! CLI output parsers, Compose stack discovery with line numbers, safe command
//! builders for `dc-shell` exec integration, and atomic `registries.json` storage.

pub mod client;
pub mod models;
pub mod parser;
pub mod registry;

pub use client::{
    CliOutput, DockerClient, REGISTRIES_FILE_NAME, build_compose_args, build_container_action_args,
    build_dockerfile_build_args, build_exec_shell_args, build_run_container_args,
    default_registries_path, detect_daemon_status, detect_daemon_status_with_probe,
    infer_runtime_from_endpoint, load_registries, remove_registry, save_registries,
    upsert_registry,
};
pub use models::{
    ComposeAction, ComposeProject, ComposeService, ContainerAction, ContainerInfo,
    ContainerRunRequest, ContainerState, ContainerStats, DaemonRuntime, DaemonStatus,
    DockerStreamEvent, ImageInfo, NetworkInfo, RegistryConfig, RegistryKind, RegistryRepository,
    RegistryTag, VolumeInfo,
};
pub use parser::{
    DEFAULT_COMPOSE_SCAN_DEPTH, discover_compose_projects, discover_compose_projects_with_depth,
    parse_compose_yaml, parse_containers_json, parse_images_json, parse_networks_json,
    parse_registry_catalog_json, parse_registry_tags_json, parse_stats_json, parse_volumes_json,
};
pub use registry::{
    BearerChallenge, RegistryCredentials, RegistryHttpClient, lookup_docker_config_auth,
    parse_manifest_size_bytes, parse_www_authenticate_bearer, resolve_registry_credentials,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use tempfile::TempDir;

    #[test]
    fn parses_containers_ndjson_with_compose_labels_and_ports() {
        let ndjson = r#"
{"ID":"a1b2c3d4e5f67890abcdef123456","Names":"/dc-postgres","Image":"postgres:16-alpine","State":"running","Status":"Up 2 hours","Ports":"0.0.0.0:5432->5432/tcp, :::5432->5432/tcp","CreatedAt":"2026-12-04 10:00:00 +0100 CET","Labels":"com.docker.compose.project=dev-commander,com.docker.compose.service=postgres"}
{"ID":"ff00112233445566778899aabbcc","Names":"dc-worker","Image":"dev-commander/worker:dev","State":"exited","Status":"Exited (0) 14 minutes ago","Ports":"","CreatedAt":"2026-12-04 09:30:00 +0100 CET","Labels":""}
{"ID":"99887766554433221100ffeeddcc","Names":"dc-redis","Image":"redis:7-alpine","State":"paused","Status":"Up 1 hour (Paused)","Ports":"6379/tcp","CreatedAt":"2026-12-04 09:45:00 +0100 CET","Labels":"com.docker.compose.project=dev-commander,com.docker.compose.service=redis"}
"#;

        let list = parse_containers_json(ndjson).expect("parse containers");
        assert_eq!(list.len(), 3);

        assert_eq!(list[0].short_id, "a1b2c3d4e5f6");
        assert_eq!(list[0].name, "dc-postgres");
        assert_eq!(list[0].state, ContainerState::Running);
        assert_eq!(
            list[0].ports,
            vec!["0.0.0.0:5432->5432/tcp", ":::5432->5432/tcp"]
        );
        assert_eq!(list[0].compose_project.as_deref(), Some("dev-commander"));
        assert_eq!(list[0].compose_service.as_deref(), Some("postgres"));

        assert_eq!(list[1].name, "dc-worker");
        assert_eq!(list[1].state, ContainerState::Exited);
        assert!(list[1].ports.is_empty());
        assert!(list[1].compose_project.is_none());

        assert_eq!(list[2].state, ContainerState::Paused);
        assert_eq!(list[2].compose_service.as_deref(), Some("redis"));
    }

    #[test]
    fn parses_images_volumes_networks_and_stats_json() {
        let images_raw = r#"
{"ID":"sha256:112233445566","Repository":"postgres","Tag":"16-alpine","Size":"242MB","CreatedSince":"3 weeks ago","Digest":"sha256:abcdef"}
{"ID":"sha256:aabbccddeeff","Repository":"<none>","Tag":"<none>","Size":"18MB","CreatedSince":"2 days ago","Digest":"<none>"}
"#;
        let images = parse_images_json(images_raw).expect("parse images");
        assert_eq!(images.len(), 2);
        assert_eq!(images[0].repository, "postgres");
        assert_eq!(images[0].tag, "16-alpine");
        assert_eq!(images[0].digest.as_deref(), Some("sha256:abcdef"));
        assert!(images[1].digest.is_none());

        let volumes_raw = r#"{"Name":"dc_pgdata","Driver":"local","Mountpoint":"/var/lib/docker/volumes/dc_pgdata/_data","Scope":"local"}"#;
        let volumes = parse_volumes_json(volumes_raw).expect("parse volumes");
        assert_eq!(volumes.len(), 1);
        assert_eq!(volumes[0].name, "dc_pgdata");
        assert_eq!(volumes[0].driver, "local");

        let networks_raw = r#"[
            {"ID":"net1","Name":"bridge","Driver":"bridge","Scope":"local","Internal":"false"},
            {"ID":"net2","Name":"dc_internal","Driver":"bridge","Scope":"local","Internal":true}
        ]"#;
        let networks = parse_networks_json(networks_raw).expect("parse networks");
        assert_eq!(networks.len(), 2);
        assert!(!networks[0].internal);
        assert!(networks[1].internal);

        let stats_raw = r#"
{"Container":"a1b2c3d4e5f6","Name":"/dc-postgres","CPUPerc":"2.35%","MemUsage":"64.2MiB / 7.77GiB","MemPerc":"0.81%","NetIO":"1.2MB / 840kB","BlockIO":"12MB / 4.1MB","PIDs":"14"}
{"Container":"ff0011223344","Name":"dc-idle","CPUPerc":"--","MemUsage":"0B / 0B","MemPerc":"--","NetIO":"0B / 0B","BlockIO":"0B / 0B","PIDs":"--"}
"#;
        let stats = parse_stats_json(stats_raw).expect("parse stats");
        assert_eq!(stats.len(), 2);
        assert_eq!(stats[0].name, "dc-postgres");
        assert!((stats[0].cpu_percent - 2.35).abs() < 1e-6);
        assert!((stats[0].mem_percent - 0.81).abs() < 1e-6);
        assert_eq!(stats[0].pids, 14);
        assert_eq!(stats[1].pids, 0);
        assert!((stats[1].cpu_percent - 0.0).abs() < 1e-6);
    }

    #[test]
    fn parses_compose_yaml_with_exact_line_numbers() {
        let yaml = "\
# Local development stack
name: dev-commander

services:
  api:
    build:
      context: ./apps/api
      dockerfile: Dockerfile
    container_name: dc-api
    ports:
      - \"3000:3000\" # HTTP port
      - '9229:9229'
    depends_on:
      - postgres
      - redis
  postgres:
    image: postgres:16-alpine # DB engine
    ports:
      - 5432:5432
  worker:
    build: ./apps/worker
    depends_on:
      postgres:
        condition: service_healthy

volumes:
  pgdata:
";

        let project = parse_compose_yaml(Path::new("/workspace/compose.yaml"), yaml)
            .expect("parse compose yaml");
        assert_eq!(project.name, "dev-commander");
        assert_eq!(project.services.len(), 3);

        let api = &project.services[0];
        assert_eq!(api.name, "api");
        assert_eq!(api.line_number, 5);
        assert_eq!(api.build_context.as_deref(), Some("./apps/api"));
        assert_eq!(api.container_name.as_deref(), Some("dc-api"));
        assert_eq!(api.ports, vec!["3000:3000", "9229:9229"]);
        assert_eq!(api.depends_on, vec!["postgres", "redis"]);

        let pg = &project.services[1];
        assert_eq!(pg.name, "postgres");
        assert_eq!(pg.line_number, 16);
        assert_eq!(pg.image.as_deref(), Some("postgres:16-alpine"));
        assert_eq!(pg.ports, vec!["5432:5432"]);

        let worker = &project.services[2];
        assert_eq!(worker.name, "worker");
        assert_eq!(worker.line_number, 20);
        assert_eq!(worker.build_context.as_deref(), Some("./apps/worker"));
        assert_eq!(worker.depends_on, vec!["postgres"]);
    }

    #[test]
    fn discovers_compose_projects_in_workspace_skipping_ignored_dirs() {
        let dir = TempDir::new().expect("create temp workspace");
        fs::write(
            dir.path().join("docker-compose.yml"),
            "services:\n  web:\n    image: nginx:alpine\n",
        )
        .expect("write root compose");
        fs::create_dir_all(dir.path().join("backend")).expect("create backend dir");
        fs::write(
            dir.path().join("backend").join("compose.yaml"),
            "services:\n  db:\n    image: postgres:16\n",
        )
        .expect("write backend compose");
        fs::create_dir_all(dir.path().join("node_modules")).expect("create node_modules");
        fs::write(
            dir.path().join("node_modules").join("compose.yaml"),
            "services:\n  ignored:\n    image: busybox\n",
        )
        .expect("write ignored compose");

        let found = discover_compose_projects(dir.path()).expect("discover compose projects");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].services[0].name, "web");
        assert_eq!(found[1].name, "backend");
        assert_eq!(found[1].services[0].name, "db");
    }

    #[test]
    fn parses_registry_v2_catalog_and_tags_json() {
        let catalog_v2 = r#"{"repositories":["krocon/dev-commander","krocon/api"]}"#;
        let repos = parse_registry_catalog_json("reg-ghcr", "https://ghcr.io", catalog_v2)
            .expect("parse registry v2 catalog");
        assert_eq!(repos.len(), 2);
        assert_eq!(repos[0].full_name, "ghcr.io/krocon/dev-commander");
        assert_eq!(repos[1].name, "krocon/api");

        let tags_v2 = r#"{"name":"krocon/dev-commander","tags":["latest","0.1.0","0.2.0-rc1"]}"#;
        let (repo_name, tags) = parse_registry_tags_json(tags_v2).expect("parse v2 tags");
        assert_eq!(repo_name, "krocon/dev-commander");
        assert_eq!(tags.len(), 3);
        assert_eq!(tags[1].name, "0.1.0");

        let null_tags = r#"{"name":"krocon/empty","tags":null}"#;
        let (empty_repo, empty_tags) =
            parse_registry_tags_json(null_tags).expect("parse null tags");
        assert_eq!(empty_repo, "krocon/empty");
        assert!(empty_tags.is_empty());

        let hub_tags = r#"{"name":"library/postgres","results":[{"name":"16-alpine","digest":"sha256:999","full_size":89000000,"last_updated":"2026-12-01T12:00:00Z"}]}"#;
        let (_, rich_tags) = parse_registry_tags_json(hub_tags).expect("parse hub tags");
        assert_eq!(rich_tags.len(), 1);
        assert_eq!(rich_tags[0].size_bytes, Some(89_000_000));
        assert_eq!(rich_tags[0].digest.as_deref(), Some("sha256:999"));
    }

    #[test]
    fn detects_daemon_runtimes_and_handles_offline_gracefully() {
        let candidates = vec![
            (
                DaemonRuntime::OrbStack,
                "/Users/dev/.orbstack/run/docker.sock".to_string(),
            ),
            (
                DaemonRuntime::Colima,
                "/Users/dev/.colima/default/docker.sock".to_string(),
            ),
            (
                DaemonRuntime::NativeDocker,
                "/var/run/docker.sock".to_string(),
            ),
        ];

        let orb = detect_daemon_status_with_probe(None, &candidates, |ep| ep.contains("orbstack"));
        assert!(orb.available);
        assert_eq!(orb.runtime, DaemonRuntime::OrbStack);

        let offline = detect_daemon_status_with_probe(None, &candidates, |_| false);
        assert!(!offline.available);
        assert_eq!(offline.runtime, DaemonRuntime::Unavailable);
        assert!(offline.socket_path.is_none());
        assert!(offline.message.contains("Retry"));

        let missing_host = detect_daemon_status_with_probe(
            Some("unix:///tmp/missing-colima.sock"),
            &candidates,
            |_| false,
        );
        assert!(!missing_host.available);
        assert_eq!(missing_host.runtime, DaemonRuntime::Unavailable);

        let remote_host = detect_daemon_status_with_probe(
            Some("ssh://build@docker.internal"),
            &candidates,
            |_| false,
        );
        assert!(remote_host.available);
        assert_eq!(
            remote_host.socket_path.as_deref(),
            Some("ssh://build@docker.internal")
        );

        // Missing binary must return a typed error, never panic.
        let client = DockerClient::with_binary("dc-definitely-missing-docker-cli-binary");
        let err = client
            .list_containers(true)
            .expect_err("missing docker cli should return error");
        assert_eq!(err.code, dc_core::DcErrorCode::NotFound);
    }

    #[test]
    fn builds_safe_exec_shell_compose_and_build_args() {
        let default_exec =
            build_exec_shell_args("dc-postgres", None).expect("build default exec args");
        assert_eq!(default_exec, vec!["exec", "-it", "dc-postgres", "/bin/sh"]);

        let bash_exec =
            build_exec_shell_args("a1b2c3d4e5f6", Some("/bin/bash")).expect("build bash exec args");
        assert_eq!(bash_exec, vec!["exec", "-it", "a1b2c3d4e5f6", "/bin/bash"]);

        assert!(build_exec_shell_args("", None).is_err());
        assert!(build_exec_shell_args("--privileged", None).is_err());
        assert!(build_exec_shell_args("dc-api", Some("/bin/sh; rm -rf /")).is_err());

        let compose_up = build_compose_args(
            Path::new("/workspace/compose.yaml"),
            ComposeAction::Up,
            Some("api"),
            &[],
        )
        .expect("build compose up");
        assert_eq!(
            compose_up,
            vec![
                "compose",
                "-f",
                "/workspace/compose.yaml",
                "up",
                "-d",
                "api"
            ]
        );

        let build_args = build_dockerfile_build_args(
            Path::new("/workspace/Dockerfile"),
            Path::new("/workspace"),
            "dev-commander/api:latest",
        )
        .expect("build dockerfile args");
        assert_eq!(
            build_args,
            vec![
                "build",
                "-f",
                "/workspace/Dockerfile",
                "-t",
                "dev-commander/api:latest",
                "/workspace"
            ]
        );
    }

    #[test]
    fn persists_registries_atomically_in_temp_dir() {
        let dir = TempDir::new().expect("create temp dir");
        let path = dir.path().join("registries.json");

        assert!(load_registries(&path).expect("load missing").is_empty());

        let ghcr = RegistryConfig {
            id: "reg-ghcr".to_string(),
            name: "GitHub Container Registry".to_string(),
            kind: RegistryKind::Ghcr,
            url: "https://ghcr.io".to_string(),
            username: Some("krocon".to_string()),
            namespace: Some("krocon".to_string()),
            enabled: true,
        };
        let hub = RegistryConfig {
            id: "reg-hub".to_string(),
            name: "Docker Hub".to_string(),
            kind: RegistryKind::DockerHub,
            url: "https://registry-1.docker.io".to_string(),
            username: None,
            namespace: Some("library".to_string()),
            enabled: true,
        };

        let after_first = upsert_registry(&path, ghcr.clone()).expect("upsert ghcr");
        assert_eq!(after_first.len(), 1);

        let after_second = upsert_registry(&path, hub).expect("upsert hub");
        assert_eq!(after_second.len(), 2);

        // Update existing registry
        let mut updated_ghcr = ghcr;
        updated_ghcr.name = "GHCR Primary".to_string();
        let after_update = upsert_registry(&path, updated_ghcr).expect("update ghcr");
        assert_eq!(after_update.len(), 2);
        assert_eq!(after_update[0].name, "GHCR Primary");

        // Verify JSON uses camelCase matching Angular DTOs
        let raw_json = fs::read_to_string(&path).expect("read registries.json");
        assert!(raw_json.contains("\"kind\": \"ghcr\""));
        assert!(raw_json.contains("\"kind\": \"dockerHub\""));

        let after_remove = remove_registry(&path, "reg-hub").expect("remove hub");
        assert_eq!(after_remove.len(), 1);
        assert_eq!(after_remove[0].id, "reg-ghcr");
    }

    #[test]
    fn parses_compose_yaml_anchors_merge_keys_flow_mappings_and_deep_discovery() {
        let yaml = "\
x-common: &common_svc
    image: node:22-alpine
    ports:
        - published: 8080
          target: 3000

services:
    api:
        <<: *common_svc
        build: { context: ./apps/api, dockerfile: Dockerfile }
        command: |
            node server.js
            --port 3000
    worker:
        <<: *common_svc
        depends_on: [api]
";
        let project =
            parse_compose_yaml(Path::new("/repo/compose.yaml"), yaml).expect("parse yaml anchors");
        assert_eq!(project.services.len(), 2);
        let api = project
            .services
            .iter()
            .find(|s| s.name == "api")
            .expect("api svc");
        assert_eq!(api.image.as_deref(), Some("node:22-alpine"));
        assert_eq!(api.build_context.as_deref(), Some("./apps/api"));
        assert_eq!(api.ports, vec!["8080:3000"]);
        assert_eq!(api.line_number, 8);

        let worker = project
            .services
            .iter()
            .find(|s| s.name == "worker")
            .expect("worker svc");
        assert_eq!(worker.image.as_deref(), Some("node:22-alpine"));
        assert_eq!(worker.depends_on, vec!["api"]);
        assert_eq!(worker.line_number, 14);

        // Multi-file + nested depth-3 discovery
        let dir = TempDir::new().expect("temp dir");
        fs::write(
            dir.path().join("compose.yaml"),
            "services:\n  web:\n    image: nginx:alpine\n",
        )
        .expect("write root compose");
        fs::write(
            dir.path().join("docker-compose.override.yml"),
            "services:\n  web:\n    ports:\n      - '8080:80'\n",
        )
        .expect("write override compose");
        let deep = dir.path().join("services").join("payments");
        fs::create_dir_all(&deep).expect("mkdir deep");
        fs::write(
            deep.join("compose.yaml"),
            "services:\n  stripe:\n    image: stripe/stripe-cli\n",
        )
        .expect("write deep compose");

        let discovered = discover_compose_projects(dir.path()).expect("discover all");
        assert_eq!(discovered.len(), 3);
    }

    #[test]
    fn rejects_flag_injection_in_paths_and_extra_args_and_separates_stderr_from_stdout() {
        assert!(build_compose_args(Path::new("-rf"), ComposeAction::Up, None, &[],).is_err());
        assert!(
            build_compose_args(
                Path::new("/workspace/compose.yaml"),
                ComposeAction::Up,
                None,
                &["--privileged"],
            )
            .is_err()
        );
        assert!(
            build_compose_args(
                Path::new("/workspace/compose.yaml"),
                ComposeAction::Up,
                None,
                &["--remove-orphans"],
            )
            .is_ok()
        );
        assert!(
            build_dockerfile_build_args(
                Path::new("--network=host"),
                Path::new("/workspace"),
                "app:latest",
            )
            .is_err()
        );

        let run_args = build_run_container_args(&ContainerRunRequest {
            image: "postgres:16-alpine".to_owned(),
            name: Some("dc-pg".to_owned()),
            ports: vec!["5432:5432".to_owned()],
            env: vec!["POSTGRES_DB=dev".to_owned()],
            detach: true,
        })
        .expect("valid run args");
        assert_eq!(
            run_args,
            vec![
                "run",
                "-d",
                "--name",
                "dc-pg",
                "-p",
                "5432:5432",
                "-e",
                "POSTGRES_DB=dev",
                "postgres:16-alpine"
            ]
        );

        // Verify daemon_status respects custom socket_path and fails cleanly when unreachable.
        let custom = DockerClient::with_endpoint(
            "dc-missing-binary-for-test",
            Some("tcp://127.0.0.1:1".to_owned()),
        );
        let st = custom.daemon_status();
        assert!(!st.available);
        assert_eq!(st.socket_path.as_deref(), Some("tcp://127.0.0.1:1"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Fake docker binary that outputs a CLI warning to stderr and empty stdout (0 containers).
            let dir = TempDir::new().expect("temp dir");
            let fake_bin = dir.path().join("fake-docker.sh");
            fs::write(
                &fake_bin,
                "#!/bin/sh\necho 'WARNING: deprecated flag' >&2\nexit 0\n",
            )
            .expect("write script");
            let mut perms = fs::metadata(&fake_bin).expect("meta").permissions();
            perms.set_mode(0o755);
            fs::set_permissions(&fake_bin, perms).expect("chmod");

            let cli = DockerClient::with_binary(fake_bin.to_string_lossy().into_owned());
            let containers = cli
                .list_containers(true)
                .expect("empty stdout with stderr warning must parse as empty vec, not JSON error");
            assert!(containers.is_empty());
        }
    }

    #[test]
    fn parses_bearer_challenge_and_docker_config_auth() {
        let ch = parse_www_authenticate_bearer(
            r#"Bearer realm="https://auth.docker.io/token",service="registry.docker.io",scope="repository:library/postgres:pull""#,
        )
        .expect("parse bearer");
        assert_eq!(ch.realm, "https://auth.docker.io/token");
        assert_eq!(ch.service.as_deref(), Some("registry.docker.io"));
        assert_eq!(
            ch.scope.as_deref(),
            Some("repository:library/postgres:pull")
        );

        // base64("alice:s3cr3t") == "YWxpY2U6czNjcjN0"
        let cfg = r#"{"auths":{"https://ghcr.io":{"auth":"YWxpY2U6czNjcjN0"}}}"#;
        let creds = lookup_docker_config_auth(cfg, "https://ghcr.io").expect("lookup auth");
        assert_eq!(creds.username, "alice");
        assert_eq!(creds.password, "s3cr3t");
    }

    #[tokio::test]
    async fn live_oci_registry_client_performs_bearer_token_exchange_catalog_tags_and_manifest_size()
     {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind loopback");
        let port = listener.local_addr().expect("addr").port();
        let base_url = format!("http://127.0.0.1:{port}");
        let realm = format!("{base_url}/token");

        let server = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let realm_clone = realm.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let path = first_line.split_whitespace().nth(1).unwrap_or("/");
                    let has_bearer = req
                        .to_ascii_lowercase()
                        .contains("authorization: bearer tok-123");

                    let response = if path.starts_with("/token") {
                        let body = r#"{"token":"tok-123"}"#;
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        )
                    } else if !has_bearer {
                        format!(
                            "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer realm=\"{realm_clone}\",service=\"local-oci\",scope=\"registry:catalog:*\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                    } else if path.starts_with("/v2/_catalog") {
                        let body = r#"{"repositories":["acme/api"]}"#;
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        )
                    } else if path == "/v2/acme/api/tags/list" {
                        let body = r#"{"name":"acme/api","tags":["1.0.0"]}"#;
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        )
                    } else if path == "/v2/acme/api/manifests/1.0.0" {
                        let body =
                            r#"{"config":{"size":1024},"layers":[{"size":4096},{"size":2048}]}"#;
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/vnd.oci.image.manifest.v1+json\r\nDocker-Content-Digest: sha256:abc123\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        )
                    } else {
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                            .to_owned()
                    };
                    let _ = sock.write_all(response.as_bytes()).await;
                });
            }
        });

        let client = RegistryHttpClient::new();
        let reg = RegistryConfig {
            id: "local-oci".to_owned(),
            name: "Local OCI".to_owned(),
            kind: RegistryKind::Private,
            url: base_url,
            username: None,
            namespace: None,
            enabled: true,
        };

        let repos = client
            .list_repositories(&reg, None)
            .await
            .expect("list repos via bearer token exchange");
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].name, "acme/api");
        assert_eq!(repos[0].tags.len(), 1);
        assert_eq!(repos[0].tags[0].name, "1.0.0");
        assert_eq!(repos[0].tags[0].digest.as_deref(), Some("sha256:abc123"));
        assert_eq!(repos[0].tags[0].size_bytes, Some(7168));

        server.abort();
    }
}
