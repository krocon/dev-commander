export type TerminalCommandRisk = 'readOnly' | 'modifiesFiles' | 'destructive';

export type TerminalSharedMode = 'none' | 'readOnly' | 'readWrite';

export interface TerminalAiSuggestion {
  readonly command: string;
  readonly explanation: string;
  readonly risk: TerminalCommandRisk;
  readonly shell: string;
}

export interface TerminalExplainErrorEvent {
  readonly sessionId: string;
  readonly cwd: string;
  readonly exitCode: number;
  readonly command: string;
  readonly recentOutput: readonly string[];
}

export type TerminalAiCommandGenerator = (
  goal: string,
  shellId: string,
  cwd: string,
) => Promise<TerminalAiSuggestion> | TerminalAiSuggestion;

export interface TerminalErrorFixSuggestion {
  readonly explanation: string;
  readonly rootCause: string;
  readonly suggestedCommand?: string | null;
  readonly risk: TerminalCommandRisk;
  readonly requiresConfirmation: boolean;
  readonly shell: string;
  readonly providerLabel?: string;
  readonly model?: string;
}

export type TerminalErrorFixExplainer = (req: {
  readonly selectedOutput: string;
  readonly lastCommand?: string | null;
  readonly exitCode?: number | null;
  readonly shell: string;
  readonly cwd: string;
}) => Promise<TerminalErrorFixSuggestion>;

const DESTRUCTIVE_PATTERNS: readonly RegExp[] = [
  /\brm\s+-[^\s]*r/i,
  /\brm\s+-[^\s]*f/i,
  /\bRemove-Item\b.*-Recurse/i,
  /\bgit\s+reset\s+--hard\b/i,
  /\bgit\s+push\b.*(?:--force|-f\b|--force-with-lease)/i,
  /\bgit\s+clean\b.*-[^\s]*f/i,
  /\bgit\s+branch\s+-D\b/,
  /\bdrop\s+(?:table|database|schema)\b/i,
  /\btruncate\s+table\b/i,
  /\b(?:mkfs|fdisk|diskutil\s+erase|dd\s+if=)\b/i,
  /\bkill\s+-9\b/i,
  /\bchmod\s+-R\s+777\b/i,
  /\bdocker\s+system\s+prune\b.*-a/i,
];

const MODIFIES_FILES_PATTERNS: readonly RegExp[] = [
  /\bgit\s+(?:reset\s+--soft|commit|checkout|switch|merge|rebase|stash|add|cherry-pick|revert)\b/i,
  /\b(?:pnpm|npm|yarn|bun)\s+(?:install|add|remove|update|upgrade|i)\b/i,
  /\bcargo\s+(?:fmt|fix|add|update|clean)\b/i,
  /\b(?:mkdir|touch|mv|cp|rm|chmod|chown|ln|tee|sed\s+-i|prettier\s+--write)\b/i,
  /\b(?:New-Item|Move-Item|Copy-Item|Set-Content|Remove-Item)\b/i,
  />\s*\S+/,
];

const SECRET_REDACTION_PATTERNS: readonly RegExp[] = [
  /\b(?:sk|pk|rk)_(?:live|test)_[A-Za-z0-9]{12,}\b/g,
  /\bsk-[A-Za-z0-9_-]{20,}\b/g,
  /\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}\b/g,
  /\bAKIA[0-9A-Z]{16}\b/g,
  /\bAIza[0-9A-Za-z_-]{30,}\b/g,
  /(Bearer\s+)[A-Za-z0-9._~+/-]+=*/gi,
  /((?:API_KEY|TOKEN|SECRET|PASSWORD)\s*=\s*)['"]?[^\s'"]+['"]?/gi,
];

export function classifyTerminalCommandRisk(command: string): TerminalCommandRisk {
  const trimmed = command.trim();
  if (!trimmed) {
    return 'readOnly';
  }
  for (const pattern of DESTRUCTIVE_PATTERNS) {
    if (pattern.test(trimmed)) {
      return 'destructive';
    }
  }
  for (const pattern of MODIFIES_FILES_PATTERNS) {
    if (pattern.test(trimmed)) {
      return 'modifiesFiles';
    }
  }
  return 'readOnly';
}

export function redactTerminalSecrets(lines: readonly string[]): readonly string[] {
  return lines.map((line) => {
    let out = line;
    for (const pattern of SECRET_REDACTION_PATTERNS) {
      out = out.replace(pattern, (match, prefix: string | undefined) =>
        typeof prefix === 'string' && prefix.length > 0 && match.startsWith(prefix)
          ? `${prefix}[REDACTED]`
          : '[REDACTED]',
      );
    }
    return out;
  });
}

function isPowerShell(shellId: string): boolean {
  const lower = shellId.toLowerCase();
  return lower.includes('pwsh') || lower.includes('powershell');
}

/**
 * Generates an OS/shell-appropriate command with risk classification and concise explanation.
 * Used as the built-in deterministic synthesizer and browser fallback for the Terminal AI Agent.
 */
export function synthesizeTerminalCommand(
  goal: string,
  shellId: string,
  cwd: string,
): TerminalAiSuggestion {
  const trimmed = goal.trim();
  const lower = trimmed.toLowerCase();
  const pwsh = isPowerShell(shellId);
  const shellLabel = pwsh ? 'pwsh' : shellId || 'zsh';

  let command: string;
  let explanation: string;

  if (
    (lower.includes('large') || lower.includes('bigger') || lower.includes('groess')) &&
    (lower.includes('file') || lower.includes('datei') || lower.includes('mb'))
  ) {
    const sizeMatch = /(\d+)\s*mb/i.exec(lower);
    const sizeMb = sizeMatch?.[1] ?? '10';
    command = pwsh
      ? `Get-ChildItem -Recurse -File | Where-Object { $_.FullName -notmatch 'node_modules' -and $_.Length -gt ${sizeMb}MB } | Select-Object FullName, Length`
      : `find . -path ./node_modules -prune -o -type f -size +${sizeMb}M -print`;
    explanation = `Lists files larger than ${sizeMb} MB under ${cwd} while skipping node_modules.`;
  } else if (lower.includes('soft') && lower.includes('reset')) {
    command = 'git reset --soft HEAD~1';
    explanation = 'Moves HEAD back one commit while keeping all changes staged.';
  } else if (lower.includes('hard') && lower.includes('reset')) {
    command = 'git reset --hard HEAD~1';
    explanation = 'Resets HEAD and permanently discards uncommitted working tree changes.';
  } else if (
    (lower.includes('delete') || lower.includes('remove') || lower.includes('clean')) &&
    (lower.includes('node_modules') || lower.includes('build') || lower.includes('dist'))
  ) {
    const target = lower.includes('node_modules')
      ? 'node_modules'
      : lower.includes('dist')
        ? 'dist'
        : 'target';
    command = pwsh ? `Remove-Item -Recurse -Force ./${target}` : `rm -rf ./${target}`;
    explanation = `Permanently removes the ./${target} directory from disk.`;
  } else if (lower.includes('port') || lower.includes('listening')) {
    command = pwsh
      ? 'Get-NetTCPConnection -State Listen | Select-Object LocalPort, OwningProcess'
      : 'lsof -iTCP -sTCP:LISTEN -nP';
    explanation = 'Shows processes listening on local TCP ports.';
  } else if (lower.includes('git') && (lower.includes('log') || lower.includes('history'))) {
    command = 'git log --oneline --graph --decorate -n 20';
    explanation = 'Displays the last 20 commits as a compact ASCII branch graph.';
  } else if (lower.includes('git') && lower.includes('status')) {
    command = 'git status --short --branch';
    explanation = 'Shows current branch and modified/untracked files compactly.';
  } else if (lower.includes('test') && lower.includes('rust')) {
    command = 'cargo test --workspace';
    explanation = 'Runs all unit and integration tests across the Cargo workspace.';
  } else if (lower.includes('test')) {
    command = 'pnpm test';
    explanation = 'Runs the workspace Vitest test suite.';
  } else if (lower.includes('install') && lower.includes('dep')) {
    command = 'pnpm install';
    explanation = 'Installs workspace dependencies using pnpm.';
  } else if (lower.includes('disk') || lower.includes('size')) {
    command = pwsh
      ? 'Get-ChildItem | Sort-Object Length -Descending | Select-Object -First 15'
      : 'du -sh * | sort -hr | head -n 15';
    explanation = 'Shows the 15 largest top-level entries in the current directory.';
  } else if (lower.includes('search') || lower.includes('grep') || lower.includes('find')) {
    const quoted = /["']([^"']+)["']/.exec(trimmed)?.[1] ?? 'TODO';
    command = pwsh
      ? `Select-String -Path .\\* -Pattern "${quoted}" -SimpleMatch`
      : `rg --line-number "${quoted}" .`;
    explanation = `Searches workspace files for "${quoted}" with line numbers.`;
  } else {
    const safeEcho = trimmed.replace(/"/g, '\\"') || 'status';
    command = `git status --short && echo "Goal: ${safeEcho}"`;
    explanation = `Inspects repository state in ${cwd} before acting on your goal.`;
  }

  return {
    command,
    explanation,
    risk: classifyTerminalCommandRisk(command),
    shell: shellLabel,
  };
}
