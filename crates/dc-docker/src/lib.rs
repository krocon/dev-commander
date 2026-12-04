//! Docker & Container Registry Explorer engine (`crates/dc-docker`).
//!
//! Pure, Tauri-free, cross-platform Rust backend providing daemon auto-detection,
//! CLI output parsers, Compose stack discovery with line numbers, safe command
//! builders for `dc-shell` exec integration, and atomic `registries.json` storage.

pub mod client;
pub mod models;
pub mod parser;

pub use client::{
    DockerClient, REGISTRIES_FILE_NAME, build_compose_args, build_container_action_args,
    build_dockerfile_build_args, build_exec_shell_args, default_registries_path,
    detect_daemon_status, detect_daemon_status_with_probe, infer_runtime_from_endpoint,
    load_registries, remove_registry, save_registries, upsert_registry,
};
pub use models::{
    ComposeAction, ComposeProject, ComposeService, ContainerAction, ContainerInfo, ContainerState,
    ContainerStats, DaemonRuntime, DaemonStatus, ImageInfo, NetworkInfo, RegistryConfig,
    RegistryKind, RegistryRepository, RegistryTag, VolumeInfo,
};
pub use parser::{
    discover_compose_projects, parse_compose_yaml, parse_containers_json, parse_images_json,
    parse_networks_json, parse_registry_catalog_json, parse_registry_tags_json, parse_stats_json,
    parse_volumes_json,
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
}
