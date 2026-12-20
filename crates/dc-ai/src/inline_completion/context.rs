use super::{
    InlineCompletionMode, InlineCompletionRequest, InlineCompletionStatusDto,
    InlineCompletionStatusKind, InlineCompletionTelemetry, LocalFimModelInfo, MAX_IMPORT_LINES,
    MAX_INDEX_SIGNATURES, MAX_INDEX_SIGNATURES_CHARS, MAX_OPEN_TAB_CHARS, MAX_OPEN_TABS,
    MAX_PREFIX_CHARS, MAX_PREFIX_LINES, MAX_RECENT_EDIT_CHARS, MAX_RECENT_EDIT_CONTEXTS,
    MAX_SUFFIX_CHARS, MAX_SUFFIX_LINES,
};
use crate::agent::{AiIgnoreRules, redact_agent_secrets};
use crate::models::is_loopback_host;
use dc_core::{DcError, DcErrorCode, DcResult};
use dc_index::WorkspaceIndexStore;
use std::collections::BTreeSet;
use std::path::Path;

/// Returns `true` if `path` matches a hard-blocked sensitive secret/key filename
/// (`.env*`, `*.pem`, `*.key`, `id_rsa`, SSH keys, credential files).
pub fn is_sensitive_inline_path(path: &str) -> bool {
    let normalized = path.trim().replace('\\', "/");
    if normalized.is_empty() {
        return false;
    }
    let file_name = normalized
        .rsplit('/')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if file_name.is_empty() {
        return false;
    }

    if file_name == ".env" || file_name.starts_with(".env.") || file_name.ends_with(".env") {
        return true;
    }
    if file_name.ends_with(".pem")
        || file_name.ends_with(".key")
        || file_name.ends_with(".p12")
        || file_name.ends_with(".pfx")
        || file_name.ends_with(".jks")
    {
        return true;
    }
    if matches!(
        file_name.as_str(),
        "id_rsa"
            | "id_ed25519"
            | "id_ecdsa"
            | "id_dsa"
            | ".npmrc"
            | ".netrc"
            | ".pypirc"
            | "credentials.json"
            | "secrets.json"
            | "secrets.yaml"
            | "secrets.yml"
    ) {
        return true;
    }
    false
}

/// Returns `true` if `file_path` must be excluded due to sensitive filename rules or `.dcaiignore`.
pub fn is_inline_path_excluded(file_path: &str, ignore_rules: Option<&AiIgnoreRules>) -> bool {
    if is_sensitive_inline_path(file_path) {
        return true;
    }
    ignore_rules.is_some_and(|rules| rules.is_ignored(file_path))
}

/// Validates that a local FIM endpoint is strictly a loopback address (`localhost`, `127.0.0.1`, `[::1]`).
pub fn validate_local_fim_url(raw_url: &str) -> DcResult<String> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Local FIM base URL must be a valid URL",
        ));
    }
    let parsed = reqwest::Url::parse(trimmed).map_err(|err| {
        DcError::new(
            DcErrorCode::InvalidInput,
            format!("Invalid local FIM base URL '{trimmed}': {err}"),
        )
    })?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            format!(
                "Local FIM base URL must use http:// or https://, got '{}'",
                parsed.scheme()
            ),
        ));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(DcError::new(
            DcErrorCode::InvalidInput,
            "Local FIM base URL must not contain embedded credentials",
        ));
    }
    let host = parsed.host_str().ok_or_else(|| {
        DcError::new(
            DcErrorCode::InvalidInput,
            "Local FIM base URL must include a loopback host",
        )
    })?;
    if !is_loopback_host(host) {
        return Err(DcError::new(
            DcErrorCode::PermissionDenied,
            format!(
                "Local FIM mode only permits loopback hosts (localhost / 127.0.0.1 / [::1]); refused '{host}'"
            ),
        ));
    }
    Ok(trimmed.to_string())
}

/// Truncates `prefix` from the end, keeping at most `max_lines` lines and `max_chars` characters.
pub fn truncate_prefix_window(prefix: &str, max_chars: usize, max_lines: usize) -> String {
    if prefix.is_empty() || max_chars == 0 || max_lines == 0 {
        return String::new();
    }
    // Keep last `max_lines` lines without allocating a Vec of all lines.
    let mut line_start = 0usize;
    let mut newline_count = 0usize;
    for (idx, ch) in prefix.char_indices().rev() {
        if ch == '\n' {
            newline_count += 1;
            if newline_count >= max_lines {
                line_start = idx + 1;
                break;
            }
        }
    }
    let line_bounded = &prefix[line_start..];
    let total_chars = line_bounded.chars().count();
    if total_chars <= max_chars {
        return line_bounded.to_string();
    }
    let skip = total_chars - max_chars;
    let byte_start = line_bounded
        .char_indices()
        .nth(skip)
        .map_or(line_bounded.len(), |(idx, _)| idx);
    line_bounded[byte_start..].to_string()
}

/// Truncates `suffix` from the start, keeping at most `max_lines` lines and `max_chars` characters.
pub fn truncate_suffix_window(suffix: &str, max_chars: usize, max_lines: usize) -> String {
    if suffix.is_empty() || max_chars == 0 || max_lines == 0 {
        return String::new();
    }
    let mut line_end = suffix.len();
    let mut newline_count = 0usize;
    for (idx, ch) in suffix.char_indices() {
        if ch == '\n' {
            newline_count += 1;
            if newline_count >= max_lines {
                line_end = idx;
                break;
            }
        }
    }
    let line_bounded = &suffix[..line_end];
    if line_bounded.chars().count() <= max_chars {
        return line_bounded.to_string();
    }
    let byte_end = line_bounded
        .char_indices()
        .nth(max_chars)
        .map_or(line_bounded.len(), |(idx, _)| idx);
    line_bounded[..byte_end].to_string()
}

#[derive(Debug, Clone)]
pub(super) struct SanitizedFimContext {
    pub(super) prefix_with_tabs: String,
    pub(super) raw_prefix: String,
    pub(super) suffix: String,
    pub(super) redacted_secrets: usize,
}

pub(super) fn comment_prefix_for_language(language: &str) -> &'static str {
    match language.to_ascii_lowercase().as_str() {
        "python" | "shell" | "yaml" | "toml" | "dockerfile" => "#",
        "sql" => "--",
        _ => "//",
    }
}

pub(super) fn build_sanitized_context(
    request: &InlineCompletionRequest,
    ignore_rules: Option<&AiIgnoreRules>,
) -> Option<SanitizedFimContext> {
    if is_inline_path_excluded(&request.file_path, ignore_rules) {
        return None;
    }

    let mut redacted_secrets = 0usize;
    let bounded_prefix =
        truncate_prefix_window(&request.prefix, MAX_PREFIX_CHARS, MAX_PREFIX_LINES);
    let bounded_suffix =
        truncate_suffix_window(&request.suffix, MAX_SUFFIX_CHARS, MAX_SUFFIX_LINES);

    let (clean_prefix, prefix_redactions) = redact_agent_secrets(&bounded_prefix);
    redacted_secrets = redacted_secrets.saturating_add(prefix_redactions);

    let (clean_suffix, suffix_redactions) = redact_agent_secrets(&bounded_suffix);
    redacted_secrets = redacted_secrets.saturating_add(suffix_redactions);

    let mut header_preamble = String::new();
    let comment_sig = comment_prefix_for_language(&request.language);

    // 1. Imports from the current file (when outside the bounded prefix window).
    let mut included_imports = 0usize;
    for raw_imp in &request.imports {
        if included_imports >= MAX_IMPORT_LINES {
            break;
        }
        let trimmed_imp = raw_imp.trim();
        if trimmed_imp.is_empty() || clean_prefix.contains(trimmed_imp) {
            continue;
        }
        let (clean_imp, imp_red) = redact_agent_secrets(trimmed_imp);
        redacted_secrets = redacted_secrets.saturating_add(imp_red);
        header_preamble.push_str(&format!("{comment_sig} Import: {clean_imp}\n"));
        included_imports += 1;
    }

    // 2. Symbol signatures resolved from dc-index (already .dcaiignore-filtered, still redacted here).
    let mut sig_chars = 0usize;
    for sig in request.index_signatures.iter().take(MAX_INDEX_SIGNATURES) {
        let trimmed_sig = sig.trim();
        if trimmed_sig.is_empty() {
            continue;
        }
        let (clean_sig, sig_red) = redact_agent_secrets(trimmed_sig);
        redacted_secrets = redacted_secrets.saturating_add(sig_red);
        if sig_chars + clean_sig.len() > MAX_INDEX_SIGNATURES_CHARS {
            break;
        }
        header_preamble.push_str(&format!("{comment_sig} Symbol: {clean_sig}\n"));
        sig_chars += clean_sig.len();
    }

    // 3. Recently edited code locations (strictly .dcaiignore-filtered & secret-redacted).
    let mut included_edits = 0usize;
    for edit in &request.recent_edits {
        if included_edits >= MAX_RECENT_EDIT_CONTEXTS {
            break;
        }
        if edit.file_path.trim().is_empty()
            || is_inline_path_excluded(&edit.file_path, ignore_rules)
        {
            continue;
        }
        let clipped = truncate_suffix_window(&edit.snippet, MAX_RECENT_EDIT_CHARS, 6);
        let (clean_snip, edit_red) = redact_agent_secrets(&clipped);
        redacted_secrets = redacted_secrets.saturating_add(edit_red);
        let trimmed = clean_snip.trim();
        if trimmed.is_empty() {
            continue;
        }
        header_preamble.push_str(&format!(
            "{comment_sig} Recent edit: {}:{}\n",
            edit.file_path,
            edit.line.max(1)
        ));
        for line in trimmed.lines() {
            header_preamble.push_str(&format!("{comment_sig} {line}\n"));
        }
        included_edits += 1;
    }

    // 4. Open editor tabs.
    let mut included_tabs = 0usize;
    for tab in &request.open_tabs {
        if included_tabs >= MAX_OPEN_TABS {
            break;
        }
        if tab.path.trim().is_empty() || tab.path == request.file_path {
            continue;
        }
        if is_inline_path_excluded(&tab.path, ignore_rules) {
            continue;
        }
        let clipped_header = truncate_suffix_window(&tab.header, MAX_OPEN_TAB_CHARS, 12);
        let (clean_header, tab_redactions) = redact_agent_secrets(&clipped_header);
        redacted_secrets = redacted_secrets.saturating_add(tab_redactions);
        let trimmed = clean_header.trim();
        if trimmed.is_empty() {
            continue;
        }
        header_preamble.push_str(&format!("{comment_sig} Open tab: {}\n", tab.path));
        for line in trimmed.lines() {
            header_preamble.push_str(&format!("{comment_sig} {line}\n"));
        }
        included_tabs += 1;
    }

    let prefix_with_tabs = if header_preamble.is_empty() {
        clean_prefix.clone()
    } else {
        format!("{header_preamble}{clean_prefix}")
    };

    Some(SanitizedFimContext {
        prefix_with_tabs,
        raw_prefix: clean_prefix,
        suffix: clean_suffix,
        redacted_secrets,
    })
}

/// Extracts bounded import/use lines from a source file for extended inline-completion context.
pub fn extract_imports_from_source(source: &str, language: &str) -> Vec<String> {
    let lang = language.to_ascii_lowercase();
    let mut out = Vec::new();
    for line in source.lines().take(120) {
        let trimmed = line.trim();
        let is_import = match lang.as_str() {
            "rust" | "rs" => trimmed.starts_with("use ") || trimmed.starts_with("pub use "),
            "python" | "py" => trimmed.starts_with("import ") || trimmed.starts_with("from "),
            "java" => trimmed.starts_with("import "),
            _ => {
                trimmed.starts_with("import ")
                    || trimmed.starts_with("export ") && trimmed.contains(" from ")
                    || (trimmed.starts_with("const ") && trimmed.contains("require("))
            }
        };
        if is_import {
            out.push(trimmed.chars().take(160).collect());
            if out.len() >= MAX_IMPORT_LINES {
                break;
            }
        }
    }
    out
}

/// Queries `dc-index` for relevant symbol signatures referenced by `imports` or `prefix_tail`,
/// strictly filtering `.dcaiignore` / sensitive files and redacting any accidental secrets.
pub fn collect_index_signatures_for_completion(
    workspace_root: &Path,
    index_db_path: Option<&Path>,
    current_file_path: &str,
    imports: &[String],
    prefix_tail: &str,
    ignore_rules: Option<&AiIgnoreRules>,
) -> Vec<String> {
    if !workspace_root.is_dir() {
        return Vec::new();
    }
    let Some(db_path) = index_db_path else {
        return Vec::new();
    };
    if !db_path.is_file() {
        return Vec::new();
    }
    let Ok(store) = WorkspaceIndexStore::open(db_path) else {
        return Vec::new();
    };

    let mut terms: BTreeSet<String> = BTreeSet::new();
    for imp in imports {
        for tok in imp.split(|c: char| !c.is_alphanumeric() && c != '_') {
            if tok.len() >= 3
                && !matches!(
                    tok,
                    "import" | "from" | "export" | "type" | "const" | "use" | "crate" | "pub"
                )
            {
                terms.insert(tok.to_string());
            }
        }
    }
    for tok in prefix_tail
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .rev()
        .take(12)
    {
        if tok.len() >= 3 && tok.chars().next().is_some_and(char::is_alphabetic) {
            terms.insert(tok.to_string());
        }
    }

    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut signatures = Vec::new();
    let norm_current = current_file_path.replace('\\', "/");

    for term in terms.into_iter().take(6) {
        let Ok(hits) = store.search_symbols(&term, 4) else {
            continue;
        };
        for sym in hits {
            let norm_rel = sym.rel_path.replace('\\', "/");
            if norm_rel == norm_current
                || norm_current.ends_with(&format!("/{norm_rel}"))
                || is_inline_path_excluded(&norm_rel, ignore_rules)
            {
                continue;
            }
            let entry = format!("{:?} {} ({}:{})", sym.kind, sym.name, norm_rel, sym.line);
            let (clean, _) = redact_agent_secrets(&entry);
            if seen.insert(clean.clone()) {
                signatures.push(clean);
                if signatures.len() >= MAX_INDEX_SIGNATURES {
                    return signatures;
                }
            }
        }
    }
    signatures
}

/// Evaluates the honest 4-state inline completion status (`local` / `cloud` / `off` / `noModel`)
/// and whether an explicit opt-in Cloud-Completion onboarding prompt should be offered.
pub fn evaluate_inline_completion_status(
    configured_mode: InlineCompletionMode,
    cloud_opt_in_accepted: bool,
    local_models: &[LocalFimModelInfo],
    configured_local_model: Option<&str>,
    cloud_provider_label: Option<&str>,
    cloud_model: Option<&str>,
    telemetry: InlineCompletionTelemetry,
) -> InlineCompletionStatusDto {
    let cloud_available = cloud_provider_label.is_some();
    match configured_mode {
        InlineCompletionMode::Disabled => InlineCompletionStatusDto {
            state: InlineCompletionStatusKind::Off,
            configured_mode,
            active_model: None,
            active_provider_label: None,
            local_models_count: local_models.len(),
            cloud_provider_available: cloud_available,
            cloud_provider_label: cloud_provider_label.map(ToOwned::to_owned),
            cloud_opt_in_recommended: false,
            telemetry,
        },
        InlineCompletionMode::LocalFim => {
            if let Some(first) = local_models.first() {
                let model_name = configured_local_model
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| first.name.clone());
                InlineCompletionStatusDto {
                    state: InlineCompletionStatusKind::Local,
                    configured_mode,
                    active_model: Some(model_name),
                    active_provider_label: Some("Local FIM (Ollama)".to_string()),
                    local_models_count: local_models.len(),
                    cloud_provider_available: cloud_available,
                    cloud_provider_label: cloud_provider_label.map(ToOwned::to_owned),
                    cloud_opt_in_recommended: false,
                    telemetry,
                }
            } else {
                InlineCompletionStatusDto {
                    state: InlineCompletionStatusKind::NoModel,
                    configured_mode,
                    active_model: None,
                    active_provider_label: None,
                    local_models_count: 0,
                    cloud_provider_available: cloud_available,
                    cloud_provider_label: cloud_provider_label.map(ToOwned::to_owned),
                    // Offer opt-in ONLY when no local model runs, a cloud provider IS configured,
                    // and the user has not already consented.
                    cloud_opt_in_recommended: cloud_available && !cloud_opt_in_accepted,
                    telemetry,
                }
            }
        }
        InlineCompletionMode::CloudFim => {
            if cloud_available {
                InlineCompletionStatusDto {
                    state: InlineCompletionStatusKind::Cloud,
                    configured_mode,
                    active_model: cloud_model.map(ToOwned::to_owned),
                    active_provider_label: cloud_provider_label.map(ToOwned::to_owned),
                    local_models_count: local_models.len(),
                    cloud_provider_available: true,
                    cloud_provider_label: cloud_provider_label.map(ToOwned::to_owned),
                    cloud_opt_in_recommended: false,
                    telemetry,
                }
            } else {
                InlineCompletionStatusDto {
                    state: InlineCompletionStatusKind::NoModel,
                    configured_mode,
                    active_model: None,
                    active_provider_label: None,
                    local_models_count: local_models.len(),
                    cloud_provider_available: false,
                    cloud_provider_label: None,
                    cloud_opt_in_recommended: false,
                    telemetry,
                }
            }
        }
    }
}
