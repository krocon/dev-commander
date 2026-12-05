use crate::models::{
    ComposeProject, ComposeService, ContainerInfo, ContainerState, ContainerStats, ImageInfo,
    NetworkInfo, RegistryRepository, RegistryTag, VolumeInfo,
};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

const COMPOSE_FILE_NAMES: &[&str] = &[
    "compose.yaml",
    "compose.yml",
    "docker-compose.yaml",
    "docker-compose.yml",
];

const SKIP_SCAN_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    ".angular",
    ".venv",
    "vendor",
];

/// Default maximum recursion depth when scanning a workspace for Compose files.
pub const DEFAULT_COMPOSE_SCAN_DEPTH: usize = 4;

/// Parses `docker ps --format json` (NDJSON lines or a JSON array) into `ContainerInfo` records.
pub fn parse_containers_json(input: &str) -> DcResult<Vec<ContainerInfo>> {
    let items = parse_json_objects(input)?;
    let mut containers = Vec::with_capacity(items.len());

    for obj in items {
        let id = get_str(&obj, &["ID", "Id", "id"]).unwrap_or_default();
        let raw_name = get_str(&obj, &["Names", "Name", "name"]).unwrap_or_default();
        let name = raw_name
            .split(',')
            .next()
            .unwrap_or(&raw_name)
            .trim()
            .trim_start_matches('/')
            .to_string();
        let image = get_str(&obj, &["Image", "image"]).unwrap_or_default();
        let status = get_str(&obj, &["Status", "status"]).unwrap_or_default();
        let state_raw = get_str(&obj, &["State", "state"]).unwrap_or_else(|| status.clone());
        let state = ContainerState::from_docker_str(&state_raw);
        let ports = parse_ports_field(&obj);
        let created_at =
            get_str(&obj, &["CreatedAt", "createdAt", "RunningFor", "Created"]).unwrap_or_default();

        let labels = parse_labels_field(&obj);
        let compose_project = labels.get("com.docker.compose.project").cloned();
        let compose_service = labels.get("com.docker.compose.service").cloned();
        let short_id = shorten_id(&id);

        containers.push(ContainerInfo {
            id,
            short_id,
            name,
            image,
            state,
            status,
            ports,
            created_at,
            compose_project,
            compose_service,
        });
    }

    Ok(containers)
}

/// Parses `docker images --format json` (NDJSON lines or JSON array) into `ImageInfo` records.
pub fn parse_images_json(input: &str) -> DcResult<Vec<ImageInfo>> {
    let items = parse_json_objects(input)?;
    let mut images = Vec::with_capacity(items.len());

    for obj in items {
        let id = get_str(&obj, &["ID", "Id", "id"]).unwrap_or_default();
        let repository = get_str(&obj, &["Repository", "repository"])
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "<none>".to_string());
        let tag = get_str(&obj, &["Tag", "tag"])
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "<none>".to_string());
        let size = get_str(&obj, &["Size", "size"]).unwrap_or_default();
        let created_since =
            get_str(&obj, &["CreatedSince", "createdSince", "CreatedAt"]).unwrap_or_default();
        let digest =
            get_str(&obj, &["Digest", "digest"]).filter(|d| !d.is_empty() && d != "<none>");

        images.push(ImageInfo {
            id,
            repository,
            tag,
            size,
            created_since,
            digest,
        });
    }

    Ok(images)
}

/// Parses `docker volume ls --format json` (NDJSON lines or JSON array) into `VolumeInfo` records.
pub fn parse_volumes_json(input: &str) -> DcResult<Vec<VolumeInfo>> {
    let items = parse_json_objects(input)?;
    let mut volumes = Vec::with_capacity(items.len());

    for obj in items {
        let name = get_str(&obj, &["Name", "name"]).unwrap_or_default();
        let driver = get_str(&obj, &["Driver", "driver"]).unwrap_or_else(|| "local".to_string());
        let mountpoint = get_str(&obj, &["Mountpoint", "mountpoint"]).unwrap_or_default();
        let scope = get_str(&obj, &["Scope", "scope"]).unwrap_or_else(|| "local".to_string());

        volumes.push(VolumeInfo {
            name,
            driver,
            mountpoint,
            scope,
        });
    }

    Ok(volumes)
}

/// Parses `docker network ls --format json` (NDJSON lines or JSON array) into `NetworkInfo` records.
pub fn parse_networks_json(input: &str) -> DcResult<Vec<NetworkInfo>> {
    let items = parse_json_objects(input)?;
    let mut networks = Vec::with_capacity(items.len());

    for obj in items {
        let id = get_str(&obj, &["ID", "Id", "id"]).unwrap_or_default();
        let name = get_str(&obj, &["Name", "name"]).unwrap_or_default();
        let driver = get_str(&obj, &["Driver", "driver"]).unwrap_or_default();
        let scope = get_str(&obj, &["Scope", "scope"]).unwrap_or_else(|| "local".to_string());
        let internal = get_bool(&obj, &["Internal", "internal"]).unwrap_or(false);

        networks.push(NetworkInfo {
            id,
            name,
            driver,
            scope,
            internal,
        });
    }

    Ok(networks)
}

/// Parses `docker stats --no-stream --format json` into `ContainerStats` records.
pub fn parse_stats_json(input: &str) -> DcResult<Vec<ContainerStats>> {
    let items = parse_json_objects(input)?;
    let mut stats = Vec::with_capacity(items.len());

    for obj in items {
        let container_id =
            get_str(&obj, &["Container", "ID", "Id", "containerId", "id"]).unwrap_or_default();
        let name = get_str(&obj, &["Name", "name"])
            .unwrap_or_default()
            .trim_start_matches('/')
            .to_string();
        let cpu_percent = get_percent(&obj, &["CPUPerc", "cpuPercent", "cpuPerc"]);
        let mem_usage = get_str(&obj, &["MemUsage", "memUsage"]).unwrap_or_default();
        let mem_percent = get_percent(&obj, &["MemPerc", "memPercent", "memPerc"]);
        let net_io = get_str(&obj, &["NetIO", "netIo", "netIO"]).unwrap_or_default();
        let block_io = get_str(&obj, &["BlockIO", "blockIo", "blockIO"]).unwrap_or_default();
        let pids = get_u64(&obj, &["PIDs", "pids", "Pids"]);

        stats.push(ContainerStats {
            container_id,
            name,
            cpu_percent,
            mem_usage,
            mem_percent,
            net_io,
            block_io,
            pids,
        });
    }

    Ok(stats)
}

/// Parses a `docker-compose.yml` or `compose.yaml` file using `yaml_serde` (full YAML 1.2:
/// anchors `&`, aliases `*`, merge keys `<<: *`, flow mappings, multi-line strings, and arbitrary
/// indentation) while preserving exact 1-based line numbers for editor gutter play icons.
pub fn parse_compose_yaml(file_path: &Path, content: &str) -> DcResult<ComposeProject> {
    let mut doc: yaml_serde::Value = yaml_serde::from_str(content).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Invalid Docker Compose YAML in '{}': {err}",
                file_path.display()
            ),
        )
    })?;
    let _ = doc.apply_merge();

    let service_lines = collect_compose_service_line_numbers(content);
    let root_map = doc.as_mapping();

    let explicit_project_name = root_map
        .and_then(|m| yaml_get_str(m, "name"))
        .filter(|s| !s.trim().is_empty());

    let mut services = Vec::new();
    if let Some(services_map) = root_map
        .and_then(|m| m.get(yaml_serde::Value::String("services".to_owned())))
        .and_then(yaml_serde::Value::as_mapping)
    {
        for (key_val, svc_val) in services_map {
            let Some(svc_name) = yaml_scalar_to_string(key_val) else {
                continue;
            };
            if svc_name.is_empty() {
                continue;
            }
            let svc_map = svc_val.as_mapping();
            let image = svc_map
                .and_then(|m| yaml_get_str(m, "image"))
                .filter(|s| !s.is_empty());
            let container_name = svc_map
                .and_then(|m| yaml_get_str(m, "container_name"))
                .filter(|s| !s.is_empty());

            let build_context = svc_map
                .and_then(|m| m.get(yaml_serde::Value::String("build".to_owned())))
                .and_then(|b| {
                    if let Some(s) = yaml_scalar_to_string(b) {
                        Some(s)
                    } else {
                        b.as_mapping().and_then(|bm| yaml_get_str(bm, "context"))
                    }
                })
                .filter(|s| !s.is_empty());

            let ports = svc_map
                .and_then(|m| m.get(yaml_serde::Value::String("ports".to_owned())))
                .map(extract_yaml_ports)
                .unwrap_or_default();

            let depends_on = svc_map
                .and_then(|m| m.get(yaml_serde::Value::String("depends_on".to_owned())))
                .map(extract_yaml_depends_on)
                .unwrap_or_default();

            let line_number = service_lines.get(&svc_name).copied().unwrap_or(1);

            services.push(ComposeService {
                name: svc_name,
                image,
                build_context,
                ports,
                line_number,
                container_name,
                depends_on,
            });
        }
    }

    let project_name = explicit_project_name.unwrap_or_else(|| {
        file_path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("compose")
            .to_string()
    });

    Ok(ComposeProject {
        name: project_name,
        file_path: file_path.to_string_lossy().into_owned(),
        services,
    })
}

/// Scans `workspace_root` recursively (up to `DEFAULT_COMPOSE_SCAN_DEPTH`) for all Docker Compose files.
pub fn discover_compose_projects(workspace_root: &Path) -> DcResult<Vec<ComposeProject>> {
    discover_compose_projects_with_depth(workspace_root, DEFAULT_COMPOSE_SCAN_DEPTH)
}

/// Scans `workspace_root` recursively up to `max_depth` directory levels for all Docker Compose files.
pub fn discover_compose_projects_with_depth(
    workspace_root: &Path,
    max_depth: usize,
) -> DcResult<Vec<ComposeProject>> {
    if !workspace_root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace directory does not exist",
            workspace_root,
        ));
    }

    let mut projects = Vec::new();
    discover_compose_recursive(workspace_root, 0, max_depth, &mut projects)?;
    Ok(projects)
}

fn discover_compose_recursive(
    dir: &Path,
    depth: usize,
    max_depth: usize,
    projects: &mut Vec<ComposeProject>,
) -> DcResult<()> {
    collect_compose_in_dir(dir, projects)?;
    if depth >= max_depth {
        return Ok(());
    }

    let entries = std::fs::read_dir(dir).map_err(|err| DcError::from_io(err, dir))?;
    let mut subdirs = Vec::new();
    for entry_res in entries {
        let entry = entry_res.map_err(|err| DcError::from_io(err, dir))?;
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() || file_type.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if SKIP_SCAN_DIRS.contains(&name.as_str()) {
            continue;
        }
        subdirs.push(path);
    }
    subdirs.sort();

    for subdir in subdirs {
        discover_compose_recursive(&subdir, depth + 1, max_depth, projects)?;
    }

    Ok(())
}

fn is_compose_filename(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if COMPOSE_FILE_NAMES.contains(&lower.as_str()) {
        return true;
    }
    let is_yaml = lower.ends_with(".yml") || lower.ends_with(".yaml");
    is_yaml && (lower.starts_with("compose.") || lower.starts_with("docker-compose."))
}

fn yaml_scalar_to_string(val: &yaml_serde::Value) -> Option<String> {
    match val {
        yaml_serde::Value::String(s) => Some(s.trim().to_owned()),
        yaml_serde::Value::Number(n) => Some(n.to_string()),
        yaml_serde::Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn yaml_get_str(map: &yaml_serde::Mapping, key: &str) -> Option<String> {
    map.get(yaml_serde::Value::String(key.to_owned()))
        .and_then(yaml_scalar_to_string)
}

fn extract_yaml_ports(val: &yaml_serde::Value) -> Vec<String> {
    let Some(seq) = val.as_sequence() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in seq {
        if let Some(s) = yaml_scalar_to_string(item) {
            if !s.is_empty() {
                out.push(s);
            }
        } else if let Some(map) = item.as_mapping() {
            let published = yaml_get_str(map, "published");
            let target = yaml_get_str(map, "target");
            match (published, target) {
                (Some(p), Some(t)) => out.push(format!("{p}:{t}")),
                (None, Some(t)) => out.push(t),
                (Some(p), None) => out.push(p),
                (None, None) => {}
            }
        }
    }
    out
}

fn extract_yaml_depends_on(val: &yaml_serde::Value) -> Vec<String> {
    if let Some(seq) = val.as_sequence() {
        return seq
            .iter()
            .filter_map(yaml_scalar_to_string)
            .filter(|s| !s.is_empty())
            .collect();
    }
    if let Some(map) = val.as_mapping() {
        return map
            .keys()
            .filter_map(yaml_scalar_to_string)
            .filter(|s| !s.is_empty())
            .collect();
    }
    Vec::new()
}

/// Scans source lines to map each service key under `services:` to its exact 1-based line number.
fn collect_compose_service_line_numbers(content: &str) -> BTreeMap<String, usize> {
    let mut map = BTreeMap::new();
    let mut in_services = false;
    let mut service_indent: Option<usize> = None;

    for (idx, raw_line) in content.lines().enumerate() {
        let cleaned = strip_yaml_comment(raw_line);
        let trimmed = cleaned.trim();
        if trimmed.is_empty() || trimmed == "---" || trimmed == "..." {
            continue;
        }
        let indent = measure_indent(cleaned);
        if indent == 0 {
            in_services = split_yaml_key_value(trimmed)
                .map(|(k, _)| unquote_yaml_scalar(k) == "services")
                .unwrap_or(false);
            service_indent = None;
            continue;
        }
        if !in_services {
            continue;
        }
        let target_indent = match service_indent {
            Some(lvl) => lvl,
            None => {
                service_indent = Some(indent);
                indent
            }
        };
        if indent == target_indent
            && !trimmed.starts_with('-')
            && let Some((k, _)) = split_yaml_key_value(trimmed)
        {
            let clean = unquote_yaml_scalar(k);
            if !clean.is_empty() {
                map.entry(clean).or_insert(idx + 1);
            }
        }
    }
    map
}

/// Parses an OCI/Docker Registry v2 `/v2/_catalog` or Docker Hub repositories JSON response.
pub fn parse_registry_catalog_json(
    registry_id: &str,
    registry_url: &str,
    input: &str,
) -> DcResult<Vec<RegistryRepository>> {
    let val: Value = serde_json::from_str(input.trim()).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid registry catalog JSON: {err}"),
        )
    })?;

    let host_prefix = extract_registry_host(registry_url);
    let mut repos = Vec::new();

    if let Some(arr) = val.get("repositories").and_then(Value::as_array) {
        for item in arr {
            if let Some(name) = item.as_str() {
                let clean = name.trim();
                if clean.is_empty() {
                    continue;
                }
                repos.push(RegistryRepository {
                    registry_id: registry_id.to_string(),
                    name: clean.to_string(),
                    full_name: format_full_repo_name(&host_prefix, clean),
                    tags: Vec::new(),
                });
            }
        }
        return Ok(repos);
    }

    if let Some(arr) = val.get("results").and_then(Value::as_array) {
        for item in arr {
            let Some(name) = item.get("name").and_then(Value::as_str) else {
                continue;
            };
            let namespace = item.get("namespace").and_then(Value::as_str);
            let repo_name = match namespace {
                Some(ns) if !ns.is_empty() && !name.contains('/') => format!("{ns}/{name}"),
                _ => name.to_string(),
            };
            repos.push(RegistryRepository {
                registry_id: registry_id.to_string(),
                full_name: format_full_repo_name(&host_prefix, &repo_name),
                name: repo_name,
                tags: Vec::new(),
            });
        }
        return Ok(repos);
    }

    Err(DcError::new(
        DcErrorCode::InvalidInput,
        "Registry catalog JSON missing 'repositories' or 'results' array",
    ))
}

/// Parses an OCI/Docker Registry v2 `/v2/<repo>/tags/list` or Docker Hub tags JSON response.
pub fn parse_registry_tags_json(input: &str) -> DcResult<(String, Vec<RegistryTag>)> {
    let val: Value = serde_json::from_str(input.trim()).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid registry tags JSON: {err}"),
        )
    })?;

    if let Some(tags_val) = val.get("tags") {
        let repo_name = val
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let mut tags = Vec::new();
        if let Some(arr) = tags_val.as_array() {
            for item in arr {
                if let Some(tag_name) = item.as_str() {
                    tags.push(RegistryTag {
                        name: tag_name.to_string(),
                        digest: None,
                        size_bytes: None,
                        pushed_at: None,
                    });
                }
            }
        }
        return Ok((repo_name, tags));
    }

    if let Some(results) = val.get("results").and_then(Value::as_array) {
        let repo_name = val
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let mut tags = Vec::with_capacity(results.len());
        for item in results {
            let Some(name) = item.get("name").and_then(Value::as_str) else {
                continue;
            };
            let digest = get_str(item, &["digest", "Digest"]).filter(|s| !s.is_empty());
            let size_bytes = item
                .get("full_size")
                .or_else(|| item.get("sizeBytes"))
                .or_else(|| item.get("size"))
                .and_then(Value::as_u64);
            let pushed_at = get_str(item, &["last_updated", "pushedAt", "tag_last_pushed"])
                .filter(|s| !s.is_empty());
            tags.push(RegistryTag {
                name: name.to_string(),
                digest,
                size_bytes,
                pushed_at,
            });
        }
        return Ok((repo_name, tags));
    }

    Err(DcError::new(
        DcErrorCode::InvalidInput,
        "Registry tags JSON missing 'tags' or 'results' field",
    ))
}

fn collect_compose_in_dir(dir: &Path, projects: &mut Vec<ComposeProject>) -> DcResult<()> {
    let entries = std::fs::read_dir(dir).map_err(|err| DcError::from_io(err, dir))?;
    let mut compose_files = Vec::new();
    for entry_res in entries {
        let entry = entry_res.map_err(|err| DcError::from_io(err, dir))?;
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_compose_filename(&name) {
            compose_files.push(entry.path());
        }
    }
    compose_files.sort();

    for candidate in compose_files {
        let content =
            std::fs::read_to_string(&candidate).map_err(|err| DcError::from_io(err, &candidate))?;
        if let Ok(parsed) = parse_compose_yaml(&candidate, &content) {
            projects.push(parsed);
        }
    }
    Ok(())
}

fn parse_json_objects(input: &str) -> DcResult<Vec<Value>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    if trimmed.starts_with('[') {
        let arr: Vec<Value> = serde_json::from_str(trimmed).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to parse Docker JSON array: {err}"),
            )
        })?;
        return Ok(arr);
    }

    let mut objects = Vec::new();
    for (idx, line) in trimmed.lines().enumerate() {
        let entry = line.trim();
        if entry.is_empty() {
            continue;
        }
        let val: Value = serde_json::from_str(entry).map_err(|err| {
            DcError::new(
                DcErrorCode::InvalidInput,
                format!("Failed to parse Docker JSON line {}: {err}", idx + 1),
            )
        })?;
        objects.push(val);
    }
    Ok(objects)
}

fn get_str(obj: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(s) = val.as_str() {
                return Some(s.to_string());
            }
            if val.is_number() || val.is_boolean() {
                return Some(val.to_string());
            }
        }
    }
    None
}

fn get_bool(obj: &Value, keys: &[&str]) -> Option<bool> {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(b) = val.as_bool() {
                return Some(b);
            }
            if let Some(s) = val.as_str() {
                let lower = s.trim().to_ascii_lowercase();
                if lower == "true" || lower == "1" {
                    return Some(true);
                }
                if lower == "false" || lower == "0" {
                    return Some(false);
                }
            }
        }
    }
    None
}

fn get_percent(obj: &Value, keys: &[&str]) -> f64 {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(n) = val.as_f64() {
                return n;
            }
            if let Some(s) = val.as_str() {
                let clean = s.trim().trim_end_matches('%').trim();
                if let Ok(parsed) = clean.parse::<f64>() {
                    return parsed;
                }
            }
        }
    }
    0.0
}

fn get_u64(obj: &Value, keys: &[&str]) -> u64 {
    for key in keys {
        if let Some(val) = obj.get(*key) {
            if let Some(n) = val.as_u64() {
                return n;
            }
            if let Some(s) = val.as_str()
                && let Ok(parsed) = s.trim().parse::<u64>()
            {
                return parsed;
            }
        }
    }
    0
}

fn parse_ports_field(obj: &Value) -> Vec<String> {
    if let Some(arr) = obj
        .get("ports")
        .or_else(|| obj.get("Ports"))
        .and_then(Value::as_array)
    {
        return arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect();
    }

    get_str(obj, &["Ports", "ports"])
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn parse_labels_field(obj: &Value) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let Some(val) = obj.get("Labels").or_else(|| obj.get("labels")) else {
        return map;
    };

    if let Some(obj_map) = val.as_object() {
        for (k, v) in obj_map {
            if let Some(s) = v.as_str() {
                map.insert(k.clone(), s.to_string());
            }
        }
        return map;
    }

    if let Some(raw) = val.as_str() {
        for pair in raw.split(',') {
            if let Some((k, v)) = pair.split_once('=') {
                let key = k.trim();
                if !key.is_empty() {
                    map.insert(key.to_string(), v.trim().to_string());
                }
            }
        }
    }

    map
}

fn shorten_id(id: &str) -> String {
    let clean = id.strip_prefix("sha256:").unwrap_or(id);
    clean.chars().take(12).collect()
}

fn measure_indent(line: &str) -> usize {
    let mut count = 0;
    for ch in line.chars() {
        match ch {
            ' ' => count += 1,
            '\t' => count += 2,
            _ => break,
        }
    }
    count
}

fn strip_yaml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    for (idx, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single
                && !in_double
                && (idx == 0 || line[..idx].ends_with(char::is_whitespace)) =>
            {
                return &line[..idx];
            }
            _ => {}
        }
    }
    line
}

fn split_yaml_key_value(trimmed: &str) -> Option<(&str, &str)> {
    let (key, rest) = trimmed.split_once(':')?;
    let clean_key = key.trim();
    if clean_key.is_empty() {
        return None;
    }
    Some((clean_key, rest.trim()))
}

fn unquote_yaml_scalar(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        return trimmed[1..trimmed.len() - 1].to_string();
    }
    trimmed.to_string()
}

fn extract_registry_host(registry_url: &str) -> String {
    let stripped = registry_url
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/');
    let host = stripped.split('/').next().unwrap_or_default();
    if host.is_empty()
        || host.eq_ignore_ascii_case("registry-1.docker.io")
        || host.eq_ignore_ascii_case("hub.docker.com")
    {
        String::new()
    } else {
        host.to_string()
    }
}

fn format_full_repo_name(host_prefix: &str, name: &str) -> String {
    if host_prefix.is_empty() {
        name.to_string()
    } else {
        format!("{host_prefix}/{name}")
    }
}
