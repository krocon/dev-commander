mod audit;
mod secrets;
#[cfg(test)]
mod tests;
mod trust;

#[cfg(test)]
pub use audit::mock_dependency_vulnerabilities;
pub use audit::{
    DependencyAuditReport, DependencyVulnerability, parse_cargo_audit_json, parse_npm_audit_json,
    parse_pnpm_audit_json, run_dependency_audit,
};
pub use secrets::{
    SecretFinding, VulnerabilitySeverity, redact_secrets_in_text, scan_text_for_secrets,
};
pub(crate) use trust::normalize_trust_path;
pub use trust::{
    TrustCapability, TrustDecision, TrustPromptState, WORKSPACE_TRUST_FILE_NAME,
    WorkspaceTrustState, app_trust_config_dir, canonical_display_path, is_capability_allowed,
    is_path_trusted, is_workspace_capability_allowed, load_workspace_trust,
    normalize_trust_path_str, require_trusted_workspace, require_trusted_workspace_in,
    revoke_trust, save_workspace_trust, trust_folder, workspace_trust_decision,
    workspace_trust_prompt_state,
};
