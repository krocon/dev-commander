use super::*;

/// Approval policy controlling when the autonomous IDE agent requires explicit user confirmation.
///
/// - `Ask` (default): requires explicit user approval before every edit and command.
/// - `Allowlist`: auto-approves safe edits and shell commands matching explicit non-shell prefixes,
///   **only when an OS sandbox is active**.
/// - `Auto`: auto-approves edits and shell commands inside the workspace, **only when an OS sandbox
///   is active**; automatically downgrades to `Ask` whenever the sandbox is unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, ts_rs::TS)]
pub enum AgentApprovalPolicy {
    #[default]
    #[serde(
        rename = "ask",
        alias = "askEvery",
        alias = "askBeforeEveryEditAndCommand"
    )]
    Ask,
    #[serde(
        rename = "allowlist",
        alias = "autoSafeAskCommands",
        alias = "autoApproveSafeAskCommands"
    )]
    Allowlist,
    #[serde(
        rename = "auto",
        alias = "supervisedWorkspace",
        alias = "supervisedWorkspaceOnly"
    )]
    Auto,
}

/// Default read-only / test / lint command prefixes permitted under [`AgentApprovalPolicy::Allowlist`]
/// when the host OS sandbox is active.
pub const DEFAULT_COMMAND_ALLOWLIST_PREFIXES: &[&str] = &[
    "cargo test",
    "cargo check",
    "cargo clippy",
    "pnpm test",
    "pnpm lint",
    "pnpm build",
    "git status",
    "git diff",
    "git log",
];

pub(super) const FORBIDDEN_ALLOWLIST_INTERPRETERS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "fish",
    "ksh",
    "csh",
    "tcsh",
    "ash",
    "cmd",
    "powershell",
    "pwsh",
    "osascript",
    "eval",
    "exec",
    "env",
    "sudo",
    "su",
    "doas",
    "xargs",
    "python",
    "python3",
    "node",
    "perl",
    "ruby",
];

pub(super) fn normalize_program_basename(program: &str) -> String {
    let base = Path::new(program.trim())
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(program.trim())
        .to_ascii_lowercase();
    for suffix in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(stripped) = base.strip_suffix(suffix) {
            return stripped.to_string();
        }
    }
    base
}

pub(super) fn contains_shell_metacharacters(token: &str) -> bool {
    token.contains(';')
        || token.contains('|')
        || token.contains('&')
        || token.contains('`')
        || token.contains("$(")
        || token.contains('>')
        || token.contains('<')
        || token.contains('\n')
        || token.contains('\r')
        || token.contains('\0')
}

/// Returns `true` iff `(program, args)` matches one of `allowlist_prefixes` on token boundaries,
/// does not invoke a shell/script interpreter, and contains no shell chaining metacharacters.
pub fn command_matches_allowlist(
    program: &str,
    args: &[String],
    allowlist_prefixes: &[String],
) -> bool {
    let prog_trimmed = program.trim();
    if prog_trimmed.is_empty()
        || prog_trimmed.contains('/')
        || prog_trimmed.contains('\\')
        || contains_shell_metacharacters(prog_trimmed)
    {
        return false;
    }
    let prog_base = normalize_program_basename(prog_trimmed);
    if prog_base.is_empty() || FORBIDDEN_ALLOWLIST_INTERPRETERS.contains(&prog_base.as_str()) {
        return false;
    }
    if args.iter().any(|a| contains_shell_metacharacters(a)) {
        return false;
    }

    let mut tokens = Vec::with_capacity(1 + args.len());
    tokens.push(prog_base);
    for arg in args {
        tokens.push(arg.trim().to_ascii_lowercase());
    }

    for entry in allowlist_prefixes {
        let prefix_tokens: Vec<String> = entry
            .split_whitespace()
            .map(|t| t.to_ascii_lowercase())
            .collect();
        if prefix_tokens.is_empty() {
            continue;
        }
        if FORBIDDEN_ALLOWLIST_INTERPRETERS.contains(&prefix_tokens[0].as_str()) {
            continue;
        }
        if tokens.len() >= prefix_tokens.len() && tokens[..prefix_tokens.len()] == prefix_tokens[..]
        {
            return true;
        }
    }
    false
}

/// Curated IDE tools available to the autonomous agent loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentToolKind {
    ReadFile,
    SearchWorkspace,
    ListSymbols,
    GetDiagnostics,
    ProposeEdit,
    EditFile,
    WriteFile,
    Grep,
    Glob,
    FindReferences,
    GoToDefinition,
    RenameSymbol,
    GitStatus,
    GitDiff,
    RunTests,
    RunShellCommand,
    GetCommandOutput,
    StopCommand,
    SubagentTask,
    SubmitPlan,
    ProposeMemory,
    McpTool,
}

impl AgentToolKind {
    /// Returns `true` for inspection-only tools that never mutate files or execute external commands.
    pub fn is_read_only(self) -> bool {
        matches!(
            self,
            Self::ReadFile
                | Self::SearchWorkspace
                | Self::ListSymbols
                | Self::GetDiagnostics
                | Self::Grep
                | Self::Glob
                | Self::FindReferences
                | Self::GoToDefinition
                | Self::GitStatus
                | Self::GitDiff
                | Self::GetCommandOutput
                | Self::SubagentTask
                | Self::SubmitPlan
                | Self::ProposeMemory
        )
    }

    /// Returns `true` if this tool modifies files/review queue or runs commands.
    pub fn is_mutating_or_exec(self) -> bool {
        !self.is_read_only()
    }

    /// Returns `true` if this tool executes shell commands, git subprocesses, tests, LSP rename,
    /// or external MCP tools and is therefore forbidden when the workspace is in Restricted Mode.
    pub fn requires_workspace_trust(self) -> bool {
        matches!(
            self,
            Self::RunShellCommand
                | Self::StopCommand
                | Self::McpTool
                | Self::RunTests
                | Self::GitStatus
                | Self::GitDiff
                | Self::RenameSymbol
        )
    }
}

/// Execution status of a single step in an agent plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum AgentStepStatus {
    Pending,
    InProgress,
    Completed,
    Skipped,
    Failed,
    Cancelled,
}

/// Visible step in the autonomous agent's execution plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentPlanStep {
    pub id: String,
    pub title: String,
    pub status: AgentStepStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub tool: Option<AgentToolKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub detail: Option<String>,
}

/// Structured record of a single IDE tool invocation issued by the agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AgentToolCall {
    pub id: String,
    pub tool: AgentToolKind,
    pub arguments: Value,
    pub approved: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub blocked_reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub output_preview: Option<String>,
    /// Concrete command string or unified diff preview presented in the UI approval gate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub approval_preview: Option<String>,
}

/// Summary of token usage, `.dcaiignore` exclusions, and secret redactions before a prompt call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TokenBudgetSummary {
    pub used_tokens: usize,
    pub max_tokens: usize,
    pub excluded_by_ignore: usize,
    pub redacted_secrets: usize,
}

/// Deterministic token count estimate (roughly 4 UTF-8 bytes per token).
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        0
    } else {
        text.len().div_ceil(4)
    }
}

/// Computes a transparent [`TokenBudgetSummary`] over context items after applying `.dcaiignore`
/// exclusions and secret redaction.
pub fn estimate_token_budget(
    items: &[ContextItem],
    ignore_rules: &AiIgnoreRules,
    max_tokens: usize,
) -> TokenBudgetSummary {
    let mut used_tokens = 0usize;
    let mut excluded_by_ignore = 0usize;
    let mut redacted_secrets = 0usize;

    for item in items {
        if !item.included {
            continue;
        }
        if let Some(path) = &item.path
            && ignore_rules.is_ignored(path)
        {
            excluded_by_ignore = excluded_by_ignore.saturating_add(1);
            continue;
        }
        let (clean, redactions) = redact_agent_secrets(&item.content);
        redacted_secrets = redacted_secrets.saturating_add(redactions);
        used_tokens = used_tokens.saturating_add(estimate_tokens(&clean));
    }

    TokenBudgetSummary {
        used_tokens,
        max_tokens,
        excluded_by_ignore,
        redacted_secrets,
    }
}

/// Risk classification badge for terminal commands generated or analyzed by the AI agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub enum CommandRiskLevel {
    ReadOnly,
    ModifiesFiles,
    Destructive,
}

/// Platform- and shell-aware terminal command suggestion with mandatory safety metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalAiSuggestion {
    pub command: String,
    pub explanation: String,
    pub risk: CommandRiskLevel,
    pub requires_confirmation: bool,
    pub shell: String,
    pub os: String,
}

/// Classifies a shell command as `ReadOnly`, `ModifiesFiles`, or `Destructive`.
pub fn classify_terminal_command_risk(command: &str) -> CommandRiskLevel {
    let lower = command.to_ascii_lowercase();
    let normalized = lower.split_whitespace().collect::<Vec<_>>().join(" ");

    const DESTRUCTIVE_PATTERNS: &[&str] = &[
        "rm -rf",
        "rm -fr",
        "rm -r -f",
        "rm -f -r",
        "remove-item -recurse -force",
        "del /s /q",
        "rmdir /s /q",
        "git reset --hard",
        "git push --force",
        "git push -f",
        "git push origin --force",
        "git clean -fd",
        "git clean -fdx",
        "drop table",
        "drop database",
        "truncate table",
        "mkfs",
        "dd if=",
        "chmod -r 777",
        "shutdown",
        "reboot",
    ];
    if DESTRUCTIVE_PATTERNS
        .iter()
        .any(|pat| normalized.contains(pat))
    {
        return CommandRiskLevel::Destructive;
    }

    const MODIFYING_PATTERNS: &[&str] = &[
        "git reset --soft",
        "git commit",
        "git checkout",
        "git merge",
        "git rebase",
        "git stash",
        "rm ",
        "mv ",
        "cp ",
        "mkdir ",
        "touch ",
        "chmod ",
        "chown ",
        "pnpm install",
        "npm install",
        "cargo fmt",
        "cargo fix",
        "sed -i",
        "remove-item ",
        "set-content ",
        " > ",
        " >> ",
    ];
    if MODIFYING_PATTERNS
        .iter()
        .any(|pat| normalized.contains(pat))
    {
        return CommandRiskLevel::ModifiesFiles;
    }

    CommandRiskLevel::ReadOnly
}
