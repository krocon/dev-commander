use super::VulnerabilitySeverity;
use crate::error::{DcError, DcErrorCode, DcResult};
use serde::{Deserialize, Serialize};
use std::path::Path;

// ---------------------------------------------------------------------------
// Dependency Vulnerability Scanner
// ---------------------------------------------------------------------------

/// Single dependency vulnerability parsed from `pnpm audit`, `npm audit`, or `cargo audit`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DependencyVulnerability {
    pub package_name: String,
    pub installed_version: String,
    pub advisory_id: String,
    pub title: String,
    pub severity: VulnerabilitySeverity,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub fixed_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub url: Option<String>,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub license: Option<String>,
}

/// Parses `pnpm audit --json` output into normalized `DependencyVulnerability` records.
pub fn parse_pnpm_audit_json(raw: &str) -> DcResult<Vec<DependencyVulnerability>> {
    let root: serde_json::Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid pnpm audit JSON: {err}"),
        )
    })?;

    if let Some(advisories) = root
        .get("advisories")
        .and_then(serde_json::Value::as_object)
    {
        return Ok(parse_advisories_map(advisories, "pnpm-audit"));
    }
    if let Some(vulns) = root
        .get("vulnerabilities")
        .and_then(serde_json::Value::as_object)
    {
        return Ok(parse_npm_v2_vulnerabilities_map(vulns, "pnpm-audit"));
    }

    Ok(Vec::new())
}

/// Parses `npm audit --json` output (v2 `vulnerabilities` or v1 `advisories`) into normalized rows.
pub fn parse_npm_audit_json(raw: &str) -> DcResult<Vec<DependencyVulnerability>> {
    let root: serde_json::Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid npm audit JSON: {err}"),
        )
    })?;

    if let Some(vulns) = root
        .get("vulnerabilities")
        .and_then(serde_json::Value::as_object)
    {
        return Ok(parse_npm_v2_vulnerabilities_map(vulns, "npm-audit"));
    }
    if let Some(advisories) = root
        .get("advisories")
        .and_then(serde_json::Value::as_object)
    {
        return Ok(parse_advisories_map(advisories, "npm-audit"));
    }

    Ok(Vec::new())
}

/// Parses `cargo audit --json` output into normalized `DependencyVulnerability` records.
pub fn parse_cargo_audit_json(raw: &str) -> DcResult<Vec<DependencyVulnerability>> {
    let root: serde_json::Value = serde_json::from_str(raw).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid cargo audit JSON: {err}"),
        )
    })?;

    let Some(list) = root
        .get("vulnerabilities")
        .and_then(|v| v.get("list"))
        .and_then(serde_json::Value::as_array)
    else {
        return Ok(Vec::new());
    };

    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let advisory = item.get("advisory");
        let pkg = item.get("package");
        let package_name = pkg
            .and_then(|p| p.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let installed_version = pkg
            .and_then(|p| p.get("version"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let advisory_id = advisory
            .and_then(|a| a.get("id"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("RUSTSEC-UNKNOWN")
            .to_string();
        let title = advisory
            .and_then(|a| a.get("title"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Cargo security advisory")
            .to_string();
        let url = advisory
            .and_then(|a| a.get("url"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let fixed_version = item
            .get("versions")
            .and_then(|v| v.get("patched"))
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);
        let severity = parse_cargo_severity(advisory);

        out.push(DependencyVulnerability {
            package_name,
            installed_version,
            advisory_id,
            title,
            severity,
            fixed_version,
            url,
            source: "cargo-audit".to_string(),
            license: None,
        });
    }

    sort_vulnerabilities(&mut out);
    Ok(out)
}

/// Deterministic mock dependency vulnerability list for unit tests only.
#[cfg(test)]
pub fn mock_dependency_vulnerabilities() -> Vec<DependencyVulnerability> {
    vec![
        DependencyVulnerability {
            package_name: "lodash".to_string(),
            installed_version: "4.17.20".to_string(),
            advisory_id: "GHSA-35jh-r3h4-6jhm".to_string(),
            title: "Command Injection in lodash template".to_string(),
            severity: VulnerabilitySeverity::Critical,
            fixed_version: Some(">=4.17.21".to_string()),
            url: Some("https://github.com/advisories/GHSA-35jh-r3h4-6jhm".to_string()),
            source: "mock".to_string(),
            license: Some("MIT".to_string()),
        },
        DependencyVulnerability {
            package_name: "semver".to_string(),
            installed_version: "7.3.8".to_string(),
            advisory_id: "GHSA-c2qf-rxjj-qqgw".to_string(),
            title: "semver vulnerable to Regular Expression Denial of Service".to_string(),
            severity: VulnerabilitySeverity::High,
            fixed_version: Some(">=7.5.2".to_string()),
            url: Some("https://github.com/advisories/GHSA-c2qf-rxjj-qqgw".to_string()),
            source: "mock".to_string(),
            license: Some("ISC".to_string()),
        },
        DependencyVulnerability {
            package_name: "time".to_string(),
            installed_version: "0.1.45".to_string(),
            advisory_id: "RUSTSEC-2020-0071".to_string(),
            title: "Potential segfault in localtime_r invocations".to_string(),
            severity: VulnerabilitySeverity::Moderate,
            fixed_version: Some(">=0.2.23".to_string()),
            url: Some("https://rustsec.org/advisories/RUSTSEC-2020-0071".to_string()),
            source: "mock".to_string(),
            license: Some("MIT OR Apache-2.0".to_string()),
        },
        DependencyVulnerability {
            package_name: "cookie".to_string(),
            installed_version: "0.6.0".to_string(),
            advisory_id: "GHSA-pxg6-pf52-xh8x".to_string(),
            title: "cookie accepts cookie name, path, and domain with out of bounds characters"
                .to_string(),
            severity: VulnerabilitySeverity::Low,
            fixed_version: Some(">=0.7.0".to_string()),
            url: Some("https://github.com/advisories/GHSA-pxg6-pf52-xh8x".to_string()),
            source: "mock".to_string(),
            license: Some("MIT".to_string()),
        },
    ]
}

fn parse_advisories_map(
    advisories: &serde_json::Map<String, serde_json::Value>,
    source: &str,
) -> Vec<DependencyVulnerability> {
    let mut out = Vec::with_capacity(advisories.len());
    for (id, adv) in advisories {
        let package_name = adv
            .get("module_name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let installed_version = adv
            .get("findings")
            .and_then(serde_json::Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|f| f.get("version"))
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                adv.get("vulnerable_versions")
                    .and_then(serde_json::Value::as_str)
            })
            .unwrap_or("unknown")
            .to_string();
        let advisory_id = adv
            .get("github_advisory_id")
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                adv.get("cves")
                    .and_then(serde_json::Value::as_array)
                    .and_then(|c| c.first())
                    .and_then(serde_json::Value::as_str)
            })
            .unwrap_or(id.as_str())
            .to_string();
        let title = adv
            .get("title")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("Security advisory")
            .to_string();
        let severity = parse_severity_str(
            adv.get("severity")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("moderate"),
        );
        let fixed_version = adv
            .get("patched_versions")
            .and_then(serde_json::Value::as_str)
            .filter(|s| !s.is_empty() && *s != "<0.0.0")
            .map(str::to_string);
        let url = adv
            .get("url")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string);

        out.push(DependencyVulnerability {
            package_name,
            installed_version,
            advisory_id,
            title,
            severity,
            fixed_version,
            url,
            source: source.to_string(),
            license: None,
        });
    }
    sort_vulnerabilities(&mut out);
    out
}

fn parse_npm_v2_vulnerabilities_map(
    vulns: &serde_json::Map<String, serde_json::Value>,
    source: &str,
) -> Vec<DependencyVulnerability> {
    let mut out = Vec::new();
    for (pkg_key, entry) in vulns {
        let package_name = entry
            .get("name")
            .and_then(serde_json::Value::as_str)
            .unwrap_or(pkg_key.as_str())
            .to_string();
        let installed_version = entry
            .get("range")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let entry_severity = parse_severity_str(
            entry
                .get("severity")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("moderate"),
        );
        let fixed_version = match entry.get("fixAvailable") {
            Some(serde_json::Value::Object(obj)) => obj
                .get("version")
                .and_then(serde_json::Value::as_str)
                .map(|v| format!(">={v}")),
            Some(serde_json::Value::Bool(true)) => Some("fix available".to_string()),
            _ => None,
        };

        let mut emitted_detailed = false;
        if let Some(via_arr) = entry.get("via").and_then(serde_json::Value::as_array) {
            for via in via_arr {
                let Some(obj) = via.as_object() else {
                    continue;
                };
                emitted_detailed = true;
                let advisory_id = obj
                    .get("source")
                    .and_then(serde_json::Value::as_u64)
                    .map(|n| format!("NPM-{n}"))
                    .or_else(|| {
                        obj.get("url")
                            .and_then(serde_json::Value::as_str)
                            .and_then(|u| u.rsplit('/').next())
                            .map(str::to_string)
                    })
                    .unwrap_or_else(|| format!("NPM-{package_name}"));
                let title = obj
                    .get("title")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("Dependency vulnerability")
                    .to_string();
                let severity = obj
                    .get("severity")
                    .and_then(serde_json::Value::as_str)
                    .map(parse_severity_str)
                    .unwrap_or(entry_severity);
                let url = obj
                    .get("url")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_string);

                out.push(DependencyVulnerability {
                    package_name: package_name.clone(),
                    installed_version: installed_version.clone(),
                    advisory_id,
                    title,
                    severity,
                    fixed_version: fixed_version.clone(),
                    url,
                    source: source.to_string(),
                    license: None,
                });
            }
        }

        if !emitted_detailed {
            out.push(DependencyVulnerability {
                package_name: package_name.clone(),
                installed_version,
                advisory_id: format!("NPM-{package_name}"),
                title: format!("Transitive vulnerability in {package_name}"),
                severity: entry_severity,
                fixed_version,
                url: None,
                source: source.to_string(),
                license: None,
            });
        }
    }

    sort_vulnerabilities(&mut out);
    out
}

fn parse_severity_str(raw: &str) -> VulnerabilitySeverity {
    match raw.trim().to_ascii_lowercase().as_str() {
        "critical" => VulnerabilitySeverity::Critical,
        "high" => VulnerabilitySeverity::High,
        "low" | "info" => VulnerabilitySeverity::Low,
        _ => VulnerabilitySeverity::Moderate,
    }
}

fn parse_cargo_severity(advisory: Option<&serde_json::Value>) -> VulnerabilitySeverity {
    let Some(adv) = advisory else {
        return VulnerabilitySeverity::High;
    };
    if let Some(sev) = adv.get("severity").and_then(serde_json::Value::as_str) {
        return parse_severity_str(sev);
    }
    if let Some(score) = adv.get("cvss_score").and_then(serde_json::Value::as_f64) {
        return if score >= 9.0 {
            VulnerabilitySeverity::Critical
        } else if score >= 7.0 {
            VulnerabilitySeverity::High
        } else if score >= 4.0 {
            VulnerabilitySeverity::Moderate
        } else {
            VulnerabilitySeverity::Low
        };
    }
    if let Some(cvss) = adv.get("cvss").and_then(serde_json::Value::as_str) {
        if cvss.contains("/C:H/I:H/A:H") {
            return VulnerabilitySeverity::Critical;
        }
        if cvss.contains(":H") {
            return VulnerabilitySeverity::High;
        }
        return VulnerabilitySeverity::Moderate;
    }
    VulnerabilitySeverity::High
}

/// Structured result of running live dependency vulnerability audits (`pnpm`, `npm`, `cargo`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct DependencyAuditReport {
    pub vulnerabilities: Vec<DependencyVulnerability>,
    pub tools_executed: Vec<String>,
    pub warnings: Vec<String>,
    pub offline_or_unavailable: bool,
}

/// Runs real `pnpm audit --json`, `npm audit --json`, and/or `cargo audit --json` in `workspace_root`.
///
/// Enforces Workspace Trust (`workspace_trusted == true`) and a bounded timeout per tool so
/// untrusted workspaces never spawn external package manager processes and offline runs fail cleanly.
pub fn run_dependency_audit(
    workspace_root: &Path,
    workspace_trusted: bool,
) -> DcResult<DependencyAuditReport> {
    if !workspace_trusted {
        return Err(DcError::with_path(
            DcErrorCode::PermissionDenied,
            "Refusing to run dependency audit tools in Restricted Mode; trust the workspace first.",
            workspace_root,
        ));
    }
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root does not exist",
            workspace_root,
        ));
    }

    let mut report = DependencyAuditReport::default();
    let timeout = std::time::Duration::from_secs(30);

    // 1. JS/TS lockfiles: pnpm audit or npm audit
    if workspace_root.join("pnpm-lock.yaml").is_file() {
        run_audit_tool(
            workspace_root,
            "pnpm",
            &["audit", "--json"],
            timeout,
            &mut report,
            parse_pnpm_audit_json,
        );
    } else if workspace_root.join("package-lock.json").is_file() {
        run_audit_tool(
            workspace_root,
            "npm",
            &["audit", "--json"],
            timeout,
            &mut report,
            parse_npm_audit_json,
        );
    }

    // 2. Rust lockfile: cargo audit --json
    if workspace_root.join("Cargo.lock").is_file() {
        run_audit_tool(
            workspace_root,
            "cargo",
            &["audit", "--json"],
            timeout,
            &mut report,
            parse_cargo_audit_json,
        );
    }

    sort_vulnerabilities(&mut report.vulnerabilities);
    Ok(report)
}

fn run_audit_tool<F>(
    workspace_root: &Path,
    program: &str,
    args: &[&str],
    timeout: std::time::Duration,
    report: &mut DependencyAuditReport,
    parser: F,
) where
    F: Fn(&str) -> DcResult<Vec<DependencyVulnerability>>,
{
    use std::process::{Command, Stdio};

    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(workspace_root)
        .env("npm_config_yes", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            report.offline_or_unavailable = true;
            report
                .warnings
                .push(format!("{program} audit unavailable: {err}"));
            return;
        }
    };

    let started = std::time::Instant::now();
    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();

    let stdout_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut pipe) = stdout_pipe {
            let _ = std::io::Read::read_to_string(&mut pipe, &mut buf);
        }
        buf
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = String::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = std::io::Read::read_to_string(&mut pipe, &mut buf);
        }
        buf
    });

    let mut timed_out = false;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(_) => break,
        }
    }

    let stdout = stdout_handle.join().unwrap_or_default();
    let stderr = stderr_handle.join().unwrap_or_default();

    if timed_out {
        report.offline_or_unavailable = true;
        report.warnings.push(format!(
            "{program} audit timed out after {}s",
            timeout.as_secs()
        ));
        return;
    }

    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        let err_hint = stderr.trim();
        report.offline_or_unavailable = true;
        report.warnings.push(if err_hint.is_empty() {
            format!("{program} audit returned no output (offline or subcommand not installed)")
        } else {
            format!(
                "{program} audit failed: {}",
                err_hint.chars().take(200).collect::<String>()
            )
        });
        return;
    }

    // Some CLIs print warnings before JSON; locate first `{`.
    let json_slice = trimmed
        .find('{')
        .map(|idx| &trimmed[idx..])
        .unwrap_or(trimmed);

    match parser(json_slice) {
        Ok(vulns) => {
            report.tools_executed.push(format!("{program} audit"));
            report.vulnerabilities.extend(vulns);
        }
        Err(err) => {
            report.offline_or_unavailable = true;
            report.warnings.push(format!(
                "Could not parse {program} audit output ({})",
                err.message
            ));
        }
    }
}

fn sort_vulnerabilities(items: &mut [DependencyVulnerability]) {
    items.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| a.package_name.cmp(&b.package_name))
            .then_with(|| a.advisory_id.cmp(&b.advisory_id))
    });
}
