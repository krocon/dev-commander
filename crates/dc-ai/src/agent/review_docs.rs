use super::*;

/// Category of an AI Code Review finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum ReviewCategory {
    Bug,
    Security,
    Performance,
    Maintainability,
    MissingTest,
}

/// Severity of an AI Code Review finding.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS,
)]
#[serde(rename_all = "camelCase")]
pub enum ReviewSeverity {
    Critical,
    High,
    Medium,
    Low,
}

/// Structured inline/table finding produced by code-review workflows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AiCodeReviewFinding {
    pub id: String,
    pub file_path: String,
    pub line: u32,
    pub category: ReviewCategory,
    pub severity: ReviewSeverity,
    pub title: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub suggested_fix: Option<String>,
    pub dismissed: bool,
}

/// Deterministic heuristic code-review helper for unit tests only.
#[cfg(test)]
pub fn run_ai_code_review(diff_or_code: &str, file_path: &str) -> Vec<AiCodeReviewFinding> {
    let normalized_path = normalize_rel_path_str(file_path);
    let is_diff = diff_or_code
        .lines()
        .any(|l| l.starts_with("@@ ") || l.starts_with("+++ "));
    let is_rust = normalized_path.ends_with(".rs");
    let is_ts_or_js = normalized_path.ends_with(".ts")
        || normalized_path.ends_with(".tsx")
        || normalized_path.ends_with(".js")
        || normalized_path.ends_with(".jsx");
    let is_test_file = normalized_path.contains("test")
        || normalized_path.contains(".spec.")
        || normalized_path.contains("_test.");

    let mut findings: Vec<AiCodeReviewFinding> = Vec::new();
    let mut current_line: u32 = 0;
    let mut in_rust_test_mod = false;
    let mut loop_depth: usize = 0;
    let mut has_exported_symbol = false;
    let mut has_test_assertion = false;
    let mut exported_line: u32 = 1;

    for raw_line in diff_or_code.lines() {
        let code_line = if is_diff {
            if let Some(hunk_line) = parse_unified_diff_new_start(raw_line) {
                current_line = hunk_line.saturating_sub(1);
                continue;
            }
            if raw_line.starts_with("+++")
                || raw_line.starts_with("---")
                || raw_line.starts_with('-')
            {
                continue;
            }
            current_line = current_line.saturating_add(1);
            if let Some(added) = raw_line.strip_prefix('+') {
                added
            } else {
                continue;
            }
        } else {
            current_line = current_line.saturating_add(1);
            raw_line
        };

        let trimmed = code_line.trim();
        if trimmed.contains("#[cfg(test)]") {
            in_rust_test_mod = true;
        }
        if trimmed.starts_with("for ")
            || trimmed.starts_with("while ")
            || trimmed.starts_with("loop ")
        {
            loop_depth = loop_depth.saturating_add(1);
        }

        if (trimmed.starts_with("pub fn ")
            || trimmed.starts_with("export function ")
            || trimmed.starts_with("export class "))
            && !has_exported_symbol
        {
            has_exported_symbol = true;
            exported_line = current_line;
        }
        if trimmed.contains("#[test]")
            || trimmed.contains("it(")
            || trimmed.contains("test(")
            || trimmed.contains("expect(")
            || trimmed.contains("assert")
        {
            has_test_assertion = true;
        }

        // Security: hardcoded secrets / keys
        let (_, secret_hits) = redact_agent_secrets(code_line);
        if secret_hits > 0 {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Security,
                severity: ReviewSeverity::Critical,
                title: "Hardcoded secret or private key detected".to_string(),
                message: "Potential credential or private key literal found in source; move secrets to OS keyring or environment variables.".to_string(),
                suggested_fix: Some("std::env::var(\"API_KEY\")".to_string()),
                dismissed: false,
            });
        }

        // Security: dangerous eval / XSS / SQL string concatenation
        if trimmed.contains("eval(")
            || trimmed.contains("innerHTML")
            || trimmed.contains("dangerouslySetInnerHTML")
        {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Security,
                severity: ReviewSeverity::High,
                title: "Unsafe dynamic code or HTML injection sink".to_string(),
                message: "Avoid eval(), innerHTML, or unsanitized HTML injection sinks; use textContent or parameterized rendering.".to_string(),
                suggested_fix: Some("element.textContent = value;".to_string()),
                dismissed: false,
            });
        }

        let upper = trimmed.to_ascii_uppercase();
        if (upper.contains("SELECT ")
            || upper.contains("DELETE FROM ")
            || upper.contains("UPDATE "))
            && (trimmed.contains("format!(") || trimmed.contains("${") || trimmed.contains(" + "))
        {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Security,
                severity: ReviewSeverity::Critical,
                title: "Potential SQL injection via string interpolation".to_string(),
                message: "Constructing SQL queries with string interpolation or concatenation risks SQL injection; use bound parameters.".to_string(),
                suggested_fix: Some("Use parameterized query placeholders ($1 / ?)".to_string()),
                dismissed: false,
            });
        }

        // Bug: Rust .unwrap() / .expect() outside tests
        if is_rust
            && !in_rust_test_mod
            && !is_test_file
            && (trimmed.contains(".unwrap()") || trimmed.contains(".expect("))
            && !trimmed.starts_with("//")
        {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Bug,
                severity: ReviewSeverity::High,
                title: "Panic-prone .unwrap()/.expect() in non-test Rust code".to_string(),
                message: "Propagate errors with `?` or return a typed `DcResult` instead of panicking in production code.".to_string(),
                suggested_fix: Some("Replace `.unwrap()` with `?` or `.ok_or_else(...)`".to_string()),
                dismissed: false,
            });
        }

        // Bug: Rust todo!() / unimplemented!()
        if is_rust && (trimmed.contains("todo!(") || trimmed.contains("unimplemented!(")) {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Bug,
                severity: ReviewSeverity::High,
                title: "Unfinished placeholder macro can panic at runtime".to_string(),
                message: "Remove `todo!()` / `unimplemented!()` before merging.".to_string(),
                suggested_fix: None,
                dismissed: false,
            });
        }

        // Bug: swallowed catch block in TS/JS
        if is_ts_or_js && (trimmed.contains("catch {}") || trimmed.contains("catch (e) {}")) {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Bug,
                severity: ReviewSeverity::Medium,
                title: "Empty catch block silently swallows errors".to_string(),
                message: "Log or rethrow caught exceptions so failures remain observable."
                    .to_string(),
                suggested_fix: None,
                dismissed: false,
            });
        }

        // Performance: clone inside loop or JSON deep-clone idiom
        if loop_depth > 0 && trimmed.contains(".clone()") {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Performance,
                severity: ReviewSeverity::Medium,
                title: "Allocation via .clone() inside a loop".to_string(),
                message: "Consider borrowing (`&T` / `&str`) or hoisting the allocation outside the loop.".to_string(),
                suggested_fix: None,
                dismissed: false,
            });
        }
        if trimmed.contains("JSON.parse(JSON.stringify(") {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Performance,
                severity: ReviewSeverity::Medium,
                title: "Expensive JSON roundtrip clone".to_string(),
                message: "Use `structuredClone(...)` or targeted shallow copies instead of `JSON.parse(JSON.stringify(...))`.".to_string(),
                suggested_fix: Some("structuredClone(value)".to_string()),
                dismissed: false,
            });
        }

        // Maintainability: `any` in TypeScript or leftover `console.log`
        if normalized_path.ends_with(".ts")
            && (trimmed.contains(": any") || trimmed.contains("<any>"))
        {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Maintainability,
                severity: ReviewSeverity::Low,
                title: "Explicit `any` weakens TypeScript type safety".to_string(),
                message: "Prefer `unknown` with type narrowing or an explicit interface."
                    .to_string(),
                suggested_fix: Some("Replace `: any` with `: unknown`".to_string()),
                dismissed: false,
            });
        }
        if is_ts_or_js && trimmed.contains("console.log(") {
            findings.push(AiCodeReviewFinding {
                id: next_id("review"),
                file_path: normalized_path.clone(),
                line: current_line,
                category: ReviewCategory::Maintainability,
                severity: ReviewSeverity::Low,
                title: "Debug console.log statement left in source".to_string(),
                message:
                    "Remove ad-hoc `console.log` calls or route through the structured logger."
                        .to_string(),
                suggested_fix: None,
                dismissed: false,
            });
        }

        if trimmed == "}" && loop_depth > 0 {
            loop_depth = loop_depth.saturating_sub(1);
        }
    }

    if has_exported_symbol && !has_test_assertion && !is_test_file {
        findings.push(AiCodeReviewFinding {
            id: next_id("review"),
            file_path: normalized_path,
            line: exported_line,
            category: ReviewCategory::MissingTest,
            severity: ReviewSeverity::Medium,
            title: "New public symbol has no accompanying unit test".to_string(),
            message: "Add targeted unit tests covering happy paths and edge cases for the new public API.".to_string(),
            suggested_fix: None,
            dismissed: false,
        });
    }

    findings
}

#[cfg(test)]
pub(super) fn parse_unified_diff_new_start(line: &str) -> Option<u32> {
    let rest = line.strip_prefix("@@ ")?;
    let plus_pos = rest.find('+')?;
    let after_plus = &rest[plus_pos + 1..];
    let end = after_plus.find([',', ' ']).unwrap_or(after_plus.len());
    after_plus[..end].parse::<u32>().ok()
}

/// Deterministic doc-comment helper for unit tests only.
#[cfg(test)]
pub fn generate_doc_comment(code: &str, language: &str, symbol_name: &str) -> String {
    let lang = language.trim().to_ascii_lowercase();
    let sig_line = code
        .lines()
        .find(|line| line.contains(symbol_name))
        .unwrap_or("")
        .trim();
    let params = extract_signature_params(sig_line);
    let has_result_or_error = sig_line.contains("Result<")
        || sig_line.contains("DcResult<")
        || code.contains("throw new ");
    let return_type = extract_return_type(sig_line);

    match lang.as_str() {
        "rust" | "rs" => {
            let mut out = format!("/// Executes `{symbol_name}`.\n");
            if !params.is_empty() {
                out.push_str("///\n/// # Arguments\n///\n");
                for (name, ty) in &params {
                    if let Some(ty) = ty {
                        out.push_str(&format!("/// * `{name}` (`{ty}`) - Input parameter.\n"));
                    } else {
                        out.push_str(&format!("/// * `{name}` - Input parameter.\n"));
                    }
                }
            }
            if let Some(ret) = &return_type {
                out.push_str(&format!("///\n/// # Returns\n///\n/// Returns `{ret}`.\n"));
            }
            if has_result_or_error {
                out.push_str(
                    "///\n/// # Errors\n///\n/// Returns an error if validation or I/O fails.\n",
                );
            }
            out.push_str("///\n/// # Examples\n///\n/// ```no_run\n");
            let arg_list: Vec<String> = params.iter().map(|(n, _)| n.clone()).collect();
            out.push_str(&format!(
                "/// let _ = {symbol_name}({});\n/// ```",
                arg_list.join(", ")
            ));
            out
        }
        "js" | "javascript" | "jsx" => {
            let mut out = format!("/**\n * Executes `{symbol_name}`.\n *\n");
            for (name, ty) in &params {
                let js_ty = ty.as_deref().unwrap_or("*");
                out.push_str(&format!(
                    " * @param {{{js_ty}}} {name} - Input parameter.\n"
                ));
            }
            let js_ret = return_type.as_deref().unwrap_or("*");
            out.push_str(&format!(" * @returns {{{js_ret}}} Computed result.\n"));
            if has_result_or_error {
                out.push_str(" * @throws {Error} When input validation fails.\n");
            }
            out.push_str(" */");
            out
        }
        _ => {
            // TSDoc default (TypeScript / TSX / fallback)
            let mut out = format!("/**\n * Executes `{symbol_name}`.\n *\n");
            for (name, ty) in &params {
                if let Some(ty) = ty {
                    out.push_str(&format!(" * @param {name} - Input value of type `{ty}`.\n"));
                } else {
                    out.push_str(&format!(" * @param {name} - Input parameter.\n"));
                }
            }
            if let Some(ret) = &return_type {
                out.push_str(&format!(" * @returns Value of type `{ret}`.\n"));
            } else {
                out.push_str(" * @returns Computed result.\n");
            }
            if has_result_or_error {
                out.push_str(" * @throws Error when preconditions fail.\n");
            }
            let arg_list: Vec<String> = params.iter().map(|(n, _)| n.clone()).collect();
            out.push_str(&format!(
                " * @example\n * ```ts\n * {symbol_name}({});\n * ```\n */",
                arg_list.join(", ")
            ));
            out
        }
    }
}

#[cfg(test)]
pub(super) fn extract_signature_params(sig_line: &str) -> Vec<(String, Option<String>)> {
    let Some(open) = sig_line.find('(') else {
        return Vec::new();
    };
    let rest = &sig_line[open + 1..];
    let Some(close) = rest.find(')') else {
        return Vec::new();
    };
    let inside = rest[..close].trim();
    if inside.is_empty() {
        return Vec::new();
    }

    let mut params = Vec::new();
    for part in inside.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty()
            || trimmed == "self"
            || trimmed == "&self"
            || trimmed == "&mut self"
            || trimmed == "mut self"
        {
            continue;
        }
        if let Some((lhs, rhs)) = trimmed.split_once(':') {
            let clean_name = lhs
                .trim()
                .trim_start_matches("mut ")
                .trim_end_matches('?')
                .to_string();
            let clean_ty = rhs.split('=').next().unwrap_or(rhs).trim().to_string();
            if !clean_name.is_empty() {
                params.push((clean_name, (!clean_ty.is_empty()).then_some(clean_ty)));
            }
        } else {
            let clean_name = trimmed
                .split('=')
                .next()
                .unwrap_or(trimmed)
                .trim()
                .trim_end_matches('?')
                .to_string();
            if !clean_name.is_empty() {
                params.push((clean_name, None));
            }
        }
    }
    params
}

#[cfg(test)]
pub(super) fn extract_return_type(sig_line: &str) -> Option<String> {
    if let Some(arrow_pos) = sig_line.find("->") {
        let after = &sig_line[arrow_pos + 2..];
        let end = after.find('{').unwrap_or(after.len());
        let ty = after[..end].trim();
        if !ty.is_empty() {
            return Some(ty.to_string());
        }
    }
    if let Some(close_paren) = sig_line.rfind(')') {
        let after = sig_line[close_paren + 1..].trim();
        if let Some(after_colon) = after.strip_prefix(':') {
            let end = after_colon.find('{').unwrap_or(after_colon.len());
            let ty = after_colon[..end].trim();
            if !ty.is_empty() {
                return Some(ty.to_string());
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Terminal AI Agent
// ---------------------------------------------------------------------------

#[cfg(test)]
pub fn suggest_terminal_command(goal: &str, shell: &str, os: &str) -> TerminalAiSuggestion {
    let shell_norm = shell.trim().to_ascii_lowercase();
    let os_norm = os.trim().to_ascii_lowercase();
    let goal_lower = goal.trim().to_ascii_lowercase();
    let is_pwsh = shell_norm.contains("pwsh")
        || shell_norm.contains("powershell")
        || os_norm.contains("windows");

    let (command, explanation) = if goal_lower.contains("rm -rf")
        || ((goal_lower.contains("delete") || goal_lower.contains("remove"))
            && (goal_lower.contains("force")
                || goal_lower.contains("recursively")
                || goal_lower.contains("all files")))
    {
        if is_pwsh {
            (
                "Remove-Item -Recurse -Force ./target".to_string(),
                "Recursively and forcefully deletes the target directory and all contents."
                    .to_string(),
            )
        } else {
            (
                "rm -rf ./target".to_string(),
                "Recursively and forcefully deletes the target directory without prompts."
                    .to_string(),
            )
        }
    } else if goal_lower.contains("reset --hard")
        || (goal_lower.contains("hard") && goal_lower.contains("reset"))
    {
        (
            "git reset --hard HEAD~1".to_string(),
            "Discards uncommitted changes and resets the branch pointer to the previous commit."
                .to_string(),
        )
    } else if goal_lower.contains("force push")
        || goal_lower.contains("push --force")
        || goal_lower.contains("push -f")
    {
        (
            "git push --force origin HEAD".to_string(),
            "Overwrites remote branch history with the current local HEAD.".to_string(),
        )
    } else if goal_lower.contains("drop table") || goal_lower.contains("drop database") {
        (
            "psql -c \"DROP TABLE users;\"".to_string(),
            "Permanently drops the specified SQL table and all of its rows.".to_string(),
        )
    } else if goal_lower.contains("soft") && goal_lower.contains("reset") {
        (
            "git reset --soft HEAD~1".to_string(),
            "Moves HEAD back one commit while keeping all changes staged in the index.".to_string(),
        )
    } else if (goal_lower.contains("10 mb")
        || goal_lower.contains("large")
        || goal_lower.contains("groesser"))
        && goal_lower.contains("file")
    {
        if is_pwsh {
            (
                "Get-ChildItem -Recurse -File | Where-Object { $_.FullName -notmatch 'node_modules' -and $_.Length -gt 10MB } | Select-Object FullName, Length".to_string(),
                "Lists files larger than 10 MB while excluding node_modules.".to_string(),
            )
        } else {
            (
                "find . -path '*/node_modules' -prune -o -type f -size +10M -print".to_string(),
                "Finds all files larger than 10 MB while pruning node_modules.".to_string(),
            )
        }
    } else if goal_lower.contains("port")
        && (goal_lower.contains("listen") || goal_lower.contains("open"))
    {
        if is_pwsh {
            (
                "Get-NetTCPConnection -State Listen | Select-Object LocalAddress, LocalPort, OwningProcess".to_string(),
                "Lists local listening TCP ports and their owning PIDs.".to_string(),
            )
        } else if os_norm.contains("mac") || os_norm.contains("darwin") {
            (
                "lsof -iTCP -sTCP:LISTEN -n -P".to_string(),
                "Lists all TCP listening sockets and owning processes on macOS.".to_string(),
            )
        } else {
            (
                "ss -tulnp".to_string(),
                "Lists all listening TCP/UDP sockets and processes on Linux.".to_string(),
            )
        }
    } else if goal_lower.contains("test") && goal_lower.contains("rust") {
        (
            "cargo test --workspace".to_string(),
            "Runs all unit and integration tests across the Cargo workspace.".to_string(),
        )
    } else if goal_lower.contains("status") || goal_lower.contains("git") {
        (
            "git status --short --branch".to_string(),
            "Displays compact branch tracking info and working tree status.".to_string(),
        )
    } else if goal_lower.contains("disk") || goal_lower.contains("size") {
        if is_pwsh {
            (
                "Get-ChildItem | Select-Object Name, Length".to_string(),
                "Inspects file sizes in the current directory.".to_string(),
            )
        } else {
            (
                "du -sh *".to_string(),
                "Summarizes disk usage for each entry in the current directory.".to_string(),
            )
        }
    } else {
        let trimmed_goal = goal.trim();
        let raw_risk = classify_terminal_command_risk(trimmed_goal);
        if raw_risk == CommandRiskLevel::Destructive {
            (
                trimmed_goal.to_string(),
                "Destructive command detected; review carefully before confirming execution."
                    .to_string(),
            )
        } else if is_pwsh {
            (
                "Get-ChildItem".to_string(),
                format!("Safe read-only starting command for goal: {trimmed_goal}"),
            )
        } else {
            (
                "ls -la".to_string(),
                format!("Safe read-only starting command for goal: {trimmed_goal}"),
            )
        }
    };

    let risk = classify_terminal_command_risk(&command);
    // Destructive commands ALWAYS require confirmation; Dev Commander never auto-executes commands.
    let requires_confirmation = true;

    TerminalAiSuggestion {
        command,
        explanation,
        risk,
        requires_confirmation,
        shell: shell.to_string(),
        os: os.to_string(),
    }
}

// ---------------------------------------------------------------------------
// Codebase Q&A with Verified Citations
// ---------------------------------------------------------------------------

/// Verified clickable `file:line` citation returned by Codebase Q&A.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeCitation {
    pub file_path: String,
    pub line: u32,
    pub snippet: String,
}

/// Answer to a codebase-wide question with verified citations and transparent budget stats.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodebaseQaAnswer {
    pub question: String,
    pub answer: String,
    pub citations: Vec<CodeCitation>,
    pub budget: TokenBudgetSummary,
}

/// Answers a codebase architecture question deterministically in unit tests.
#[cfg(test)]
pub fn answer_codebase_question_mock(
    workspace_root: &Path,
    question: &str,
    max_tokens: usize,
) -> DcResult<CodebaseQaAnswer> {
    if !workspace_root.is_dir() {
        return Err(DcError::with_path(
            DcErrorCode::NotFound,
            "Workspace root directory does not exist",
            workspace_root,
        ));
    }

    let ignore_rules = AiIgnoreRules::load_from_workspace(workspace_root)?;
    let keywords = extract_question_keywords(question);

    let mut excluded_by_ignore = 0usize;
    let mut redacted_secrets = 0usize;
    let mut used_tokens = 0usize;
    let mut scored_hits: Vec<(usize, CodeCitation)> = Vec::new();

    let mut files = Vec::new();
    collect_workspace_files_bounded(workspace_root, &mut files)?;

    for abs_path in files {
        let Ok(rel) = abs_path.strip_prefix(workspace_root) else {
            continue;
        };
        let rel_str = normalize_rel_path_str(&rel.to_string_lossy());
        if ignore_rules.is_ignored(&rel_str) {
            excluded_by_ignore = excluded_by_ignore.saturating_add(1);
            continue;
        }

        let Ok(meta) = fs::metadata(&abs_path) else {
            continue;
        };
        if meta.len() as usize > MAX_QA_FILE_BYTES {
            continue;
        }
        let Ok(bytes) = fs::read(&abs_path) else {
            continue;
        };
        if bytes.iter().take(4096).any(|&b| b == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        let (clean_text, redactions) = redact_agent_secrets(&text);
        redacted_secrets = redacted_secrets.saturating_add(redactions);
        used_tokens = used_tokens.saturating_add(estimate_tokens(&clean_text));

        for (idx, line) in clean_text.lines().enumerate() {
            let line_lower = line.to_ascii_lowercase();
            let score = keywords
                .iter()
                .filter(|kw| line_lower.contains(kw.as_str()))
                .count();
            if score > 0 {
                let snippet: String = line.trim().chars().take(160).collect();
                scored_hits.push((
                    score,
                    CodeCitation {
                        file_path: rel_str.clone(),
                        line: (idx + 1) as u32,
                        snippet,
                    },
                ));
            }
        }
    }

    scored_hits.sort_by(|(score_a, cit_a), (score_b, cit_b)| {
        score_b
            .cmp(score_a)
            .then_with(|| cit_a.file_path.cmp(&cit_b.file_path))
            .then_with(|| cit_a.line.cmp(&cit_b.line))
    });

    let citations: Vec<CodeCitation> = scored_hits
        .into_iter()
        .take(MAX_QA_CITATIONS)
        .map(|(_, c)| c)
        .collect();

    let answer = if citations.is_empty() {
        format!(
            "No direct matches found in indexed workspace files for: \"{}\".",
            question.trim()
        )
    } else {
        let refs: Vec<String> = citations
            .iter()
            .map(|c| format!("{}:{}", c.file_path, c.line))
            .collect();
        format!(
            "Found {} relevant references for \"{}\": {}.",
            citations.len(),
            question.trim(),
            refs.join(", ")
        )
    };

    Ok(CodebaseQaAnswer {
        question: question.to_string(),
        answer,
        citations,
        budget: TokenBudgetSummary {
            used_tokens,
            max_tokens,
            excluded_by_ignore,
            redacted_secrets,
        },
    })
}

#[cfg(test)]
pub(super) fn collect_workspace_files_bounded(
    current: &Path,
    out: &mut Vec<PathBuf>,
) -> DcResult<()> {
    if out.len() >= MAX_QA_FILES {
        return Ok(());
    }
    let entries = fs::read_dir(current).map_err(|err| DcError::from_io(err, current))?;
    let mut paths: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|err| DcError::from_io(err, current))?;
        paths.push(entry.path());
    }
    paths.sort();

    for path in paths {
        if out.len() >= MAX_QA_FILES {
            break;
        }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if matches!(name, ".git" | "node_modules" | "target" | "dist") {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_workspace_files_bounded(&path, out)?;
        } else if meta.is_file() {
            out.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn extract_question_keywords(question: &str) -> Vec<String> {
    const STOP_WORDS: &[&str] = &[
        "where", "what", "when", "which", "does", "from", "into", "with", "this", "that", "have",
        "about", "werden", "wird", "fliesst", "wie", "wo", "ein", "eine", "und", "der", "die",
        "das", "for", "are", "the", "and", "how",
    ];
    let mut keywords: Vec<String> = question
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .map(|tok| tok.to_ascii_lowercase())
        .filter(|tok| tok.len() >= 3 && !STOP_WORDS.contains(&tok.as_str()))
        .collect();
    keywords.sort();
    keywords.dedup();
    keywords
}
