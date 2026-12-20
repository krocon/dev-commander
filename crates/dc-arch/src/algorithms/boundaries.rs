use crate::models::{ArchBoundaryRule, ArchBoundaryViolation, ArchEdge, ArchNode};
use dc_core::{DcError, DcErrorCode, DcResult};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

/// Workspace-relative location of declarative architecture boundary rules.
pub const ARCH_RULES_REL_PATH: &str = ".dev-commander/arch-rules.json";

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum ArchRulesFile {
    List(Vec<ArchBoundaryRule>),
    Wrapped { rules: Vec<ArchBoundaryRule> },
}

/// Loads declarative architecture boundary rules from `<root>/.dev-commander/arch-rules.json`.
///
/// Returns an empty vector if the rules file does not exist.
pub fn load_arch_rules(root: &Path) -> DcResult<Vec<ArchBoundaryRule>> {
    let rules_path = root.join(ARCH_RULES_REL_PATH);
    if !rules_path.exists() {
        return Ok(Vec::new());
    }
    let raw =
        std::fs::read_to_string(&rules_path).map_err(|err| DcError::from_io(err, &rules_path))?;
    let parsed: ArchRulesFile = serde_json::from_str(&raw).map_err(|err| {
        DcError::with_path(
            DcErrorCode::InvalidInput,
            format!("Invalid architecture rules JSON: {err}"),
            &rules_path,
        )
    })?;
    Ok(match parsed {
        ArchRulesFile::List(rules) => rules,
        ArchRulesFile::Wrapped { rules } => rules,
    })
}

/// Validates all graph edges against declarative boundary rules.
///
/// An edge matching a forbid rule (`allow == false`) produces a violation unless explicitly
/// exempted by a matching allow rule (`allow == true`).
pub fn validate_boundaries(
    nodes: &[ArchNode],
    edges: &[ArchEdge],
    rules: &[ArchBoundaryRule],
) -> Vec<ArchBoundaryViolation> {
    if rules.is_empty() || edges.is_empty() {
        return Vec::new();
    }

    let node_map: HashMap<&str, &ArchNode> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let allow_rules: Vec<&ArchBoundaryRule> = rules.iter().filter(|r| r.allow).collect();
    let forbid_rules: Vec<&ArchBoundaryRule> = rules.iter().filter(|r| !r.allow).collect();

    let mut violations = Vec::new();
    for edge in edges {
        let src_node = node_map.get(edge.source.as_str()).copied();
        let dst_node = node_map.get(edge.target.as_str()).copied();

        let is_explicitly_allowed = allow_rules.iter().any(|rule| {
            node_matches_pattern(&edge.source, src_node, &rule.from_pattern)
                && node_matches_pattern(&edge.target, dst_node, &rule.to_pattern)
        });
        if is_explicitly_allowed {
            continue;
        }

        for rule in &forbid_rules {
            if node_matches_pattern(&edge.source, src_node, &rule.from_pattern)
                && node_matches_pattern(&edge.target, dst_node, &rule.to_pattern)
            {
                let desc = rule
                    .description
                    .as_deref()
                    .filter(|d| !d.is_empty())
                    .map(|d| format!(" ({d})"))
                    .unwrap_or_default();
                violations.push(ArchBoundaryViolation {
                    rule_id: rule.id.clone(),
                    rule_name: rule.name.clone(),
                    severity: rule.severity.clone(),
                    source: edge.source.clone(),
                    target: edge.target.clone(),
                    source_file: edge.source_file.clone(),
                    line: edge.line,
                    message: format!(
                        "Boundary violation [{}]: `{}` must not depend on `{}`{desc}",
                        rule.name, edge.source, edge.target
                    ),
                });
            }
        }
    }

    violations.sort_by(|a, b| {
        a.source
            .cmp(&b.source)
            .then_with(|| a.target.cmp(&b.target))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
    });
    violations
}

fn node_matches_pattern(node_id: &str, node: Option<&ArchNode>, pattern: &str) -> bool {
    if matches_glob(pattern, node_id) {
        return true;
    }
    if let Some(n) = node {
        if matches_glob(pattern, &n.label) || matches_glob(pattern, &n.group) {
            return true;
        }
        if let Some(ref p) = n.path
            && matches_glob(pattern, p)
        {
            return true;
        }
    }
    false
}

/// Matches a glob pattern supporting `*` (single segment), `**` (any depth), and `?` (single char).
pub fn matches_glob(pattern: &str, candidate: &str) -> bool {
    let p_chars: Vec<char> = pattern.chars().collect();
    let c_chars: Vec<char> = candidate.chars().collect();
    glob_match_dp(&p_chars, &c_chars)
}

fn glob_match_dp(pat: &[char], text: &[char]) -> bool {
    let m = pat.len();
    let n = text.len();
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[0][0] = true;

    for i in 1..=m {
        if pat[i - 1] == '*' {
            dp[i][0] = dp[i - 1][0];
        } else if pat[i - 1] == '/' && i >= 3 && pat[i - 2] == '*' && pat[i - 3] == '*' {
            dp[i][0] = dp[i - 3][0];
        }
    }

    for i in 1..=m {
        let is_double_star = i >= 2 && pat[i - 1] == '*' && pat[i - 2] == '*';
        for j in 1..=n {
            if pat[i - 1] == '*' {
                if is_double_star {
                    // `**` matches zero or more of any character (including `/`).
                    dp[i][j] = dp[i - 2][j] || dp[i - 1][j] || dp[i][j - 1];
                } else if i < m && pat[i] == '*' {
                    // First `*` of a `**` pair; carry over smoothly.
                    dp[i][j] = dp[i - 1][j] || dp[i][j - 1];
                } else {
                    // Single `*` matches anything except `/`.
                    dp[i][j] = dp[i - 1][j] || (text[j - 1] != '/' && dp[i][j - 1]);
                }
            } else if pat[i - 1] == '?' {
                dp[i][j] = text[j - 1] != '/' && dp[i - 1][j - 1];
            } else {
                dp[i][j] = pat[i - 1] == text[j - 1] && dp[i - 1][j - 1];
            }
        }
    }

    dp[m][n]
}
