use super::{DevContainerBuildSpec, DevContainerConfig, DevContainerTemplateKind};
use dc_core::{DcError, DcErrorCode, DcResult, strip_jsonc};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// Parses a `.devcontainer/devcontainer.json` JSONC document (stripping comments and trailing commas).
pub fn parse_devcontainer_json(
    raw: &str,
    source_path: Option<&Path>,
) -> DcResult<DevContainerConfig> {
    let clean = strip_jsonc(raw);
    let value: Value = serde_json::from_str(&clean).map_err(|err| {
        let message = format!("Invalid devcontainer.json JSONC syntax: {err}");
        match source_path {
            Some(path) => DcError::with_path(DcErrorCode::InvalidInput, message, path),
            None => DcError::new(DcErrorCode::InvalidInput, message),
        }
    })?;

    let Some(obj) = value.as_object() else {
        let message = "devcontainer.json root must be a JSON object";
        return Err(match source_path {
            Some(path) => DcError::with_path(DcErrorCode::InvalidInput, message, path),
            None => DcError::new(DcErrorCode::InvalidInput, message),
        });
    };

    let fallback_name = source_path
        .and_then(|p| p.parent())
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        .filter(|name| *name != ".devcontainer" && !name.is_empty())
        .unwrap_or("Dev Container");

    let name = obj
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name)
        .to_string();

    let image = obj
        .get("image")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);

    let build = parse_build_spec(obj);
    let docker_compose_file = parse_string_or_array(obj.get("dockerComposeFile"));
    let service = obj
        .get("service")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let workspace_folder = obj
        .get("workspaceFolder")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from);
    let forward_ports = parse_forward_ports(obj.get("forwardPorts"));
    let remote_env = parse_string_map(obj.get("remoteEnv"));
    let initialize_command = parse_lifecycle_command(obj.get("initializeCommand"));
    let on_create_command = parse_lifecycle_command(obj.get("onCreateCommand"));
    let update_content_command = parse_lifecycle_command(obj.get("updateContentCommand"));
    let post_create_command = parse_lifecycle_command(obj.get("postCreateCommand"));
    let post_start_command = parse_lifecycle_command(obj.get("postStartCommand"));
    let post_attach_command = parse_lifecycle_command(obj.get("postAttachCommand"));
    let features = parse_feature_keys(obj.get("features"));
    let run_args = parse_string_or_array(obj.get("runArgs"));
    let mounts = parse_mounts(obj.get("mounts"));

    Ok(DevContainerConfig {
        name,
        image,
        build,
        docker_compose_file,
        service,
        workspace_folder,
        forward_ports,
        remote_env,
        initialize_command,
        on_create_command,
        update_content_command,
        post_create_command,
        post_start_command,
        post_attach_command,
        features,
        run_args,
        mounts,
        source_path: source_path.map(|p| p.to_string_lossy().into_owned()),
    })
}

fn parse_feature_keys(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Object(map)) => map.keys().cloned().collect(),
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_build_spec(obj: &serde_json::Map<String, Value>) -> Option<DevContainerBuildSpec> {
    if let Some(build_val) = obj.get("build").and_then(Value::as_object) {
        let dockerfile = build_val
            .get("dockerfile")
            .and_then(Value::as_str)
            .map(String::from);
        let context = build_val
            .get("context")
            .and_then(Value::as_str)
            .map(String::from);
        let target = build_val
            .get("target")
            .and_then(Value::as_str)
            .map(String::from);
        let args = parse_string_map(build_val.get("args"));
        return Some(DevContainerBuildSpec {
            dockerfile,
            context,
            target,
            args,
        });
    }

    // Legacy top-level `dockerFile` / `context` fields supported by the Dev Container spec.
    let legacy_dockerfile = obj
        .get("dockerFile")
        .and_then(Value::as_str)
        .map(String::from);
    let legacy_context = obj.get("context").and_then(Value::as_str).map(String::from);
    if legacy_dockerfile.is_some() || legacy_context.is_some() {
        return Some(DevContainerBuildSpec {
            dockerfile: legacy_dockerfile,
            context: legacy_context,
            target: None,
            args: BTreeMap::new(),
        });
    }

    None
}

fn parse_string_or_array(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(single)) if !single.trim().is_empty() => vec![single.trim().to_string()],
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_forward_ports(value: Option<&Value>) -> Vec<u16> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut ports = Vec::new();
    for item in items {
        let parsed = match item {
            Value::Number(num) => num.as_u64().and_then(|n| u16::try_from(n).ok()),
            Value::String(text) => {
                let tail = text.rsplit(':').next().unwrap_or(text).trim();
                tail.parse::<u16>().ok()
            }
            _ => None,
        };
        if let Some(port) = parsed
            && port > 0
            && !ports.contains(&port)
        {
            ports.push(port);
        }
    }
    ports
}

fn parse_string_map(value: Option<&Value>) -> BTreeMap<String, String> {
    let Some(map) = value.and_then(Value::as_object) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (k, v) in map {
        if let Some(s) = v.as_str() {
            out.insert(k.clone(), s.to_string());
        } else if !v.is_null() {
            out.insert(k.clone(), v.to_string());
        }
    }
    out
}

fn parse_lifecycle_command(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(cmd)) => {
            let trimmed = cmd.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Some(Value::Array(args)) => {
            let parts: Vec<&str> = args
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            (!parts.is_empty()).then(|| parts.join(" "))
        }
        Some(Value::Object(named)) => {
            let mut entries: Vec<String> = Vec::new();
            for (label, cmd_val) in named {
                if let Some(sub) = parse_lifecycle_command(Some(cmd_val)) {
                    entries.push(format!("{label}: {sub}"));
                }
            }
            (!entries.is_empty()).then(|| entries.join(" && "))
        }
        _ => None,
    }
}

fn parse_mounts(value: Option<&Value>) -> Vec<String> {
    let Some(items) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut mounts = Vec::new();
    for item in items {
        match item {
            Value::String(s) if !s.trim().is_empty() => mounts.push(s.trim().to_string()),
            Value::Object(map) => {
                let mut parts = Vec::new();
                for key in ["type", "source", "target"] {
                    if let Some(val) = map.get(key).and_then(Value::as_str) {
                        parts.push(format!("{key}={val}"));
                    }
                }
                if !parts.is_empty() {
                    mounts.push(parts.join(","));
                }
            }
            _ => {}
        }
    }
    mounts
}

/// Discovers Dev Container configurations in `.devcontainer/devcontainer.json` and
/// `.devcontainer/*/devcontainer.json` under `workspace_root`.
pub fn discover_devcontainers(workspace_root: &Path) -> DcResult<Vec<DevContainerConfig>> {
    if !workspace_root.exists() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            workspace_root,
        ));
    }
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::InvalidPath,
            "Workspace root is not a directory",
            workspace_root,
        ));
    }

    let mut discovered = Vec::new();
    let devcontainer_dir = workspace_root.join(".devcontainer");
    if !devcontainer_dir.is_dir() {
        return Ok(discovered);
    }

    let primary = devcontainer_dir.join("devcontainer.json");
    if primary.is_file() {
        let raw =
            std::fs::read_to_string(&primary).map_err(|err| DcError::from_io(err, &primary))?;
        discovered.push(parse_devcontainer_json(&raw, Some(&primary))?);
    }

    let mut child_dirs = Vec::new();
    let entries = std::fs::read_dir(&devcontainer_dir)
        .map_err(|err| DcError::from_io(err, &devcontainer_dir))?;
    for entry in entries {
        let entry = entry.map_err(|err| DcError::from_io(err, &devcontainer_dir))?;
        let path = entry.path();
        if path.is_dir() {
            child_dirs.push(path);
        }
    }
    child_dirs.sort();

    for dir in child_dirs {
        let candidate = dir.join("devcontainer.json");
        if candidate.is_file() {
            let raw = std::fs::read_to_string(&candidate)
                .map_err(|err| DcError::from_io(err, &candidate))?;
            discovered.push(parse_devcontainer_json(&raw, Some(&candidate))?);
        }
    }

    Ok(discovered)
}

/// Generates a starter `.devcontainer/devcontainer.json` template for common stacks.
pub fn generate_devcontainer_template(kind: DevContainerTemplateKind) -> String {
    match kind {
        DevContainerTemplateKind::NodeTypeScript => r#"{
  "name": "Node.js & TypeScript",
  "image": "mcr.microsoft.com/devcontainers/typescript-node:22",
  "workspaceFolder": "/workspaces/app",
  "forwardPorts": [1460, 3000, 4200],
  "remoteEnv": {
    "NODE_ENV": "development"
  },
  "postCreateCommand": "pnpm install",
  "postStartCommand": "node -v"
}
"#
        .to_string(),
        DevContainerTemplateKind::Rust => r#"{
  "name": "Rust Development",
  "image": "mcr.microsoft.com/devcontainers/rust:1-bookworm",
  "workspaceFolder": "/workspaces/rust-app",
  "forwardPorts": [8080],
  "remoteEnv": {
    "RUST_BACKTRACE": "1"
  },
  "postCreateCommand": "cargo fetch",
  "postStartCommand": "rustc --version"
}
"#
        .to_string(),
        DevContainerTemplateKind::Fullstack => r#"{
  "name": "Fullstack (Rust + Node.js + Postgres)",
  "dockerComposeFile": ["docker-compose.yml"],
  "service": "app",
  "workspaceFolder": "/workspaces/fullstack",
  "forwardPorts": [1460, 5432, 8080],
  "remoteEnv": {
    "RUST_LOG": "info",
    "NODE_ENV": "development"
  },
  "postCreateCommand": "pnpm install && cargo fetch",
  "postStartCommand": "pnpm --version && cargo --version"
}
"#
        .to_string(),
    }
}
