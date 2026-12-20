import {
  BreakpointGroup,
  BreakpointGroupSummary,
  BreakpointSpec,
  DebugAdapterKind,
  DebugConsoleEntry,
  DebugScope,
  DebugSessionSnapshot,
  DebugSessionTreeNode,
  DebugVariable,
  DebugWatchItem,
  ExceptionBreakpointFilter,
  LaunchConfiguration,
} from './debug.models';

export interface DebugScopeView {
  readonly scope: DebugScope;
  readonly variables: readonly DebugVariable[];
}

export interface BreakpointGroupView {
  readonly name: string;
  readonly isUngrouped: boolean;
  readonly enabled: boolean;
  readonly description: string | null;
  readonly activeCount: number;
  readonly breakpoints: readonly BreakpointSpec[];
}

export const DEFAULT_DEBUG_PROGRAM = '/workspace/src/checkout.ts';

export function formatDebugAdapterLabel(kind: DebugAdapterKind): string {
  switch (kind) {
    case 'node':
      return 'Node.js / TS';
    case 'browser':
      return 'Chrome / Browser';
    case 'python':
      return 'Python (debugpy)';
    case 'codeLldb':
      return 'CodeLLDB (Rust)';
    case 'lldbDap':
      return 'LLDB-DAP (Rust)';
    case 'gdb':
      return 'GDB DAP';
    case 'go':
      return 'Go (Delve)';
    case 'java':
      return 'Java (jdtls)';
    case 'mock':
      return 'Mock DAP';
  }
}

export function formatDebugFileName(filePath: string): string {
  const normalized = filePath.replace(/\\/g, '/');
  const idx = normalized.lastIndexOf('/');
  return idx >= 0 ? normalized.slice(idx + 1) : normalized;
}

export function formatVariableDisplayValue(variable: DebugVariable, format: 'dec' | 'hex'): string {
  if (format === 'hex' && /^-?\d+$/.test(variable.value.trim())) {
    const parsed = Number.parseInt(variable.value.trim(), 10);
    if (Number.isSafeInteger(parsed)) {
      const sign = parsed < 0 ? '-' : '';
      return `${sign}0x${Math.abs(parsed).toString(16)}`;
    }
  }
  return variable.value;
}

export function matchesHitConditionExpression(
  hitCount: number,
  condition?: string | null,
): boolean {
  const trimmed = condition?.trim() ?? '';
  if (!trimmed) {
    return true;
  }
  const match = /^(>=|<=|==|!=|>|<|%)?\s*(\d+)$/.exec(trimmed);
  if (!match) {
    return true;
  }
  const op = match[1] ?? '>=';
  const target = Number.parseInt(match[2] ?? '1', 10);
  if (target <= 0 && op === '%') {
    return false;
  }
  switch (op) {
    case '==':
      return hitCount === target;
    case '!=':
      return hitCount !== target;
    case '>':
      return hitCount > target;
    case '>=':
      return hitCount >= target;
    case '<':
      return hitCount < target;
    case '<=':
      return hitCount <= target;
    case '%':
      return hitCount % target === 0;
    default:
      return hitCount >= target;
  }
}

export function interpolateLogpointMessage(
  template: string,
  lookup: (expr: string) => string | null,
): string {
  return template.replace(/\{([^{}]+)\}/g, (_full, rawExpr: string) => {
    const expr = rawExpr.trim();
    const resolved = lookup(expr);
    return resolved ?? `<unresolved:${expr}>`;
  });
}

export function nowTimeString(): string {
  const d = new Date();
  const hh = String(d.getHours()).padStart(2, '0');
  const mm = String(d.getMinutes()).padStart(2, '0');
  const ss = String(d.getSeconds()).padStart(2, '0');
  return `${hh}:${mm}:${ss}`;
}

export function stripQuotes(raw: string): string {
  const t = raw.trim();
  if ((t.startsWith('"') && t.endsWith('"')) || (t.startsWith("'") && t.endsWith("'"))) {
    return t.slice(1, -1);
  }
  return t;
}

export function parseComparableLiteral(raw: string): string | number | boolean {
  const trimmed = raw.trim();
  if (trimmed === 'true') {
    return true;
  }
  if (trimmed === 'false') {
    return false;
  }
  if (/^-?\d+(?:\.\d+)?$/.test(trimmed)) {
    return Number(trimmed);
  }
  return stripQuotes(trimmed);
}

export const DEFAULT_BREAKPOINT_GROUPS: readonly BreakpointGroup[] = [
  {
    name: 'Checkout Flow',
    enabled: true,
    description: 'Core pricing, discount, and total calculations',
  },
  {
    name: 'Diagnostics & Logpoints',
    enabled: true,
    description: 'Non-stopping logpoints for tracing runtime inputs',
  },
];

export const DEFAULT_BREAKPOINTS: readonly BreakpointSpec[] = [
  {
    id: 'bp-1',
    filePath: DEFAULT_DEBUG_PROGRAM,
    line: 9,
    column: 3,
    condition: 'user.id === 42',
    hitCondition: null,
    logMessage: null,
    enabled: true,
    group: 'Checkout Flow',
    verified: true,
    message: null,
    adapterId: 1,
    hitCount: 0,
  },
  {
    id: 'bp-2',
    filePath: DEFAULT_DEBUG_PROGRAM,
    line: 2,
    column: 3,
    condition: null,
    hitCondition: '>= 1',
    logMessage: null,
    enabled: true,
    group: 'Checkout Flow',
    verified: true,
    message: null,
    adapterId: 2,
    hitCount: 0,
  },
  {
    id: 'bp-3',
    filePath: DEFAULT_DEBUG_PROGRAM,
    line: 10,
    column: 3,
    condition: null,
    hitCondition: null,
    logMessage: 'Discounted subtotal={discounted} for {user.name}',
    enabled: true,
    group: 'Diagnostics & Logpoints',
    verified: true,
    message: null,
    adapterId: 3,
    hitCount: 0,
  },
  {
    id: 'bp-4',
    filePath: DEFAULT_DEBUG_PROGRAM,
    line: 12,
    column: 3,
    condition: null,
    hitCondition: null,
    logMessage: null,
    enabled: true,
    group: null,
    verified: true,
    message: null,
    adapterId: 4,
    hitCount: 0,
  },
];

export const DEFAULT_EXCEPTION_FILTERS: readonly ExceptionBreakpointFilter[] = [
  {
    filter: 'uncaught',
    label: 'Uncaught Exceptions',
    description: 'Break when an unhandled exception is thrown',
    defaultEnabled: true,
    enabled: true,
    supportsCondition: false,
    condition: null,
  },
  {
    filter: 'all',
    label: 'All Exceptions',
    description: 'Break on all thrown exceptions, including caught ones',
    defaultEnabled: false,
    enabled: false,
    supportsCondition: false,
    condition: null,
  },
];

export const DEFAULT_BROWSER_WATCHES: readonly DebugWatchItem[] = [
  { id: 'watch-1', expression: 'subtotal', evaluation: null },
  { id: 'watch-2', expression: 'user.name', evaluation: null },
  { id: 'watch-3', expression: 'discounted + tax', evaluation: null },
];

export const DEFAULT_CONSOLE_ENTRIES: readonly DebugConsoleEntry[] = [
  {
    id: 'console-boot-1',
    timestamp: '00:00:00',
    kind: 'system',
    text: 'Debugger ready. Select a launch configuration and press Start (F5).',
    source: null,
    line: null,
  },
];

export function varPinKey(ref: number, name: string): string {
  return `${ref}:${name}`;
}

export function matchesVariableQuery(
  variable: DebugVariable,
  query: string,
  varsMap: ReadonlyMap<number, readonly DebugVariable[]>,
): boolean {
  if (
    variable.name.toLowerCase().includes(query) ||
    variable.value.toLowerCase().includes(query) ||
    (variable.varType?.toLowerCase().includes(query) ?? false)
  ) {
    return true;
  }
  if (variable.variablesReference > 0) {
    const children = varsMap.get(variable.variablesReference) ?? [];
    return children.some((child) => matchesVariableQuery(child, query, varsMap));
  }
  return false;
}

export function buildSessionTreeNodes(
  map: ReadonlyMap<string, DebugSessionSnapshot>,
): readonly DebugSessionTreeNode[] {
  const all = [...map.values()];
  if (all.length === 0) {
    return [];
  }
  const childrenByParent = new Map<string, DebugSessionSnapshot[]>();
  const roots: DebugSessionSnapshot[] = [];
  for (const snap of all) {
    const pid = snap.parentSessionId ?? null;
    if (pid && map.has(pid)) {
      const list = childrenByParent.get(pid) ?? [];
      list.push(snap);
      childrenByParent.set(pid, list);
    } else {
      roots.push(snap);
    }
  }
  roots.sort((a, b) => a.sessionId.localeCompare(b.sessionId));
  const ordered: DebugSessionTreeNode[] = [];
  const visited = new Set<string>();
  const visit = (snap: DebugSessionSnapshot, depth: number): void => {
    if (visited.has(snap.sessionId)) {
      return;
    }
    visited.add(snap.sessionId);
    ordered.push({ snapshot: snap, depth });
    const kids = (childrenByParent.get(snap.sessionId) ?? []).sort((a, b) =>
      a.sessionId.localeCompare(b.sessionId),
    );
    for (const kid of kids) {
      visit(kid, depth + 1);
    }
  };
  for (const root of roots) {
    visit(root, 0);
  }
  return ordered;
}

export function computeBreakpointGroupSummaries(
  bps: readonly BreakpointSpec[],
  groups: readonly BreakpointGroup[],
  muted: boolean,
): readonly BreakpointGroupSummary[] {
  return groups.map((group) => {
    const members = bps.filter((bp) => bp.group === group.name);
    const activeCount = muted || !group.enabled ? 0 : members.filter((bp) => bp.enabled).length;
    return {
      ...group,
      totalCount: members.length,
      activeCount,
    };
  });
}

export function computeBreakpointsByGroup(
  bps: readonly BreakpointSpec[],
  groups: readonly BreakpointGroup[],
  muted: boolean,
): readonly BreakpointGroupView[] {
  const views: BreakpointGroupView[] = groups.map((group) => {
    const members = bps.filter((bp) => bp.group === group.name);
    const activeCount = muted || !group.enabled ? 0 : members.filter((bp) => bp.enabled).length;
    return {
      name: group.name,
      isUngrouped: false,
      enabled: group.enabled,
      description: group.description ?? null,
      activeCount,
      breakpoints: members,
    };
  });

  const knownNames = new Set(groups.map((g) => g.name));
  const ungrouped = bps.filter((bp) => !bp.group || !knownNames.has(bp.group));
  if (ungrouped.length > 0 || views.length === 0) {
    views.push({
      name: 'Ungrouped',
      isUngrouped: true,
      enabled: true,
      description: null,
      activeCount: muted ? 0 : ungrouped.filter((bp) => bp.enabled).length,
      breakpoints: ungrouped,
    });
  }
  return views;
}

export function buildZeroConfigFileLaunch(
  trimmed: string,
  root: string,
): LaunchConfiguration | null {
  const lower = trimmed.toLowerCase();
  const baseName = formatDebugFileName(trimmed);
  if (
    lower.endsWith('.js') ||
    lower.endsWith('.mjs') ||
    lower.endsWith('.cjs') ||
    lower.endsWith('.ts') ||
    lower.endsWith('.tsx') ||
    lower.endsWith('.mts') ||
    lower.endsWith('.cts')
  ) {
    const isTs =
      lower.endsWith('.ts') ||
      lower.endsWith('.tsx') ||
      lower.endsWith('.mts') ||
      lower.endsWith('.cts');
    return {
      name: `Debug ${baseName}`,
      type: 'pwa-node',
      request: 'launch',
      program: trimmed,
      cwd: root || undefined,
      runtimeArgs: isTs ? ['--enable-source-maps'] : [],
      sourceMaps: true,
      console: 'integratedTerminal',
      extra: {
        autoAttachChildProcesses: true,
        skipFiles: ['<node_internals>/**', '**/node_modules/**'],
        ...(isTs && root ? { outFiles: [`${root}/**/*.js`, '!**/node_modules/**'] } : {}),
      },
    };
  }
  if (lower.endsWith('.py')) {
    return {
      name: `Debug ${baseName}`,
      type: 'debugpy',
      request: 'launch',
      program: trimmed,
      cwd: root || undefined,
      console: 'integratedTerminal',
      extra: { justMyCode: true },
    };
  }
  if (lower.endsWith('.rs')) {
    return {
      name: `Debug Cargo (${baseName})`,
      type: 'lldb',
      request: 'launch',
      cwd: root || undefined,
      cargo: { args: ['build'] },
    };
  }
  if (lower.endsWith('.go')) {
    const dir = trimmed.includes('/') ? trimmed.slice(0, trimmed.lastIndexOf('/')) : root || '.';
    return {
      name: `Debug ${baseName}`,
      type: 'go',
      request: 'launch',
      program: dir,
      cwd: root || undefined,
      extra: { mode: 'debug' },
    };
  }
  if (lower.endsWith('.java')) {
    const stem = baseName.replace(/\.java$/i, '');
    return {
      name: `Debug ${baseName}`,
      type: 'java',
      request: 'launch',
      cwd: root || undefined,
      extra: { mainClass: stem },
    };
  }
  return null;
}

export function buildZeroConfigNpmScriptLaunch(
  scriptName: string,
  cwd: string,
  root: string,
  packageManager?: string,
): LaunchConfiguration {
  return {
    name: `Debug script: ${scriptName}`,
    type: 'pwa-node',
    request: 'launch',
    runtimeExecutable: packageManager ?? 'npm',
    runtimeArgs: ['run', scriptName],
    cwd: cwd || root || undefined,
    sourceMaps: true,
    console: 'integratedTerminal',
    extra: {
      autoAttachChildProcesses: true,
      skipFiles: ['<node_internals>/**', '**/node_modules/**'],
    },
  };
}

export function buildZeroConfigTestLaunch(
  filePath: string,
  root: string,
  testName?: string,
  runnerHint?: string,
): LaunchConfiguration {
  const lower = filePath.toLowerCase();
  const runner = (runnerHint ?? '').toLowerCase();
  const label = testName?.trim() || formatDebugFileName(filePath) || 'test';

  if (runner === 'cargo' || lower.endsWith('.rs')) {
    const testArgs = testName?.trim() ? [testName.trim(), '--exact', '--nocapture'] : [];
    return {
      name: `Debug Cargo Test: ${label}`,
      type: 'lldb',
      request: 'launch',
      args: testArgs,
      cwd: root || undefined,
      cargo: { args: ['test', '--no-run'], test: label },
    };
  }
  if (runner === 'pytest' || lower.endsWith('.py')) {
    const args = [filePath, ...(testName?.trim() ? ['-k', testName.trim()] : [])];
    return {
      name: `Debug Pytest: ${label}`,
      type: 'debugpy',
      request: 'launch',
      args,
      cwd: root || undefined,
      console: 'integratedTerminal',
      extra: { module: 'pytest', justMyCode: true },
    };
  }
  if (runner === 'go' || lower.endsWith('.go')) {
    const dir = filePath.includes('/') ? filePath.slice(0, filePath.lastIndexOf('/')) : root || '.';
    return {
      name: `Debug Go Test: ${label}`,
      type: 'go',
      request: 'launch',
      program: dir,
      args: testName?.trim() ? ['-test.run', `^${testName.trim()}$`] : [],
      cwd: root || undefined,
      extra: { mode: 'test' },
    };
  }
  const rel =
    root && filePath.startsWith(root)
      ? filePath.slice(root.length).replace(/^[/\\]+/, '')
      : filePath;
  const runtimeArgs =
    runner === 'jest'
      ? ['exec', 'jest', '--runInBand', rel, ...(testName?.trim() ? ['-t', testName.trim()] : [])]
      : ['exec', 'vitest', 'run', rel, ...(testName?.trim() ? ['-t', testName.trim()] : [])];
  return {
    name: `Debug Test: ${label}`,
    type: 'pwa-node',
    request: 'launch',
    runtimeExecutable: 'pnpm',
    runtimeArgs,
    cwd: root || undefined,
    sourceMaps: true,
    console: 'integratedTerminal',
    extra: {
      autoAttachChildProcesses: true,
      skipFiles: ['<node_internals>/**', '**/node_modules/**'],
    },
  };
}

export function buildZeroConfigCargoLaunch(
  mode: 'run' | 'test',
  root: string,
  packageName?: string,
  testName?: string,
): LaunchConfiguration {
  const cargoArgs = mode === 'test' ? ['test', '--no-run'] : ['build'];
  if (packageName?.trim()) {
    cargoArgs.push('--package', packageName.trim());
  }
  return {
    name:
      mode === 'test'
        ? `Debug cargo test${packageName ? ` (${packageName})` : ''}`
        : `Debug cargo run${packageName ? ` (${packageName})` : ''}`,
    type: 'lldb',
    request: 'launch',
    args: testName?.trim() ? [testName.trim(), '--exact', '--nocapture'] : [],
    cwd: root || undefined,
    cargo: {
      args: cargoArgs,
      package: packageName?.trim() || null,
      bin: mode === 'run' ? packageName?.trim() || null : null,
      test: mode === 'test' ? testName?.trim() || 'unit' : null,
    },
  };
}
