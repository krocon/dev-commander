import type { DcIconName, DcIconTone } from '@dev-commander/ui-kit';
import type {
  FlakyTestEntry,
  LineCoverageItem,
  TestCaseResult,
  TestFramework,
  TestHistoryRecord,
  TestNode,
  TestRunnerDescriptor,
  TestStability,
  TestStatus,
} from './testing.models';

export const BUILTIN_WATCH_FRAMEWORKS: ReadonlySet<TestFramework> = new Set([
  'vitest',
  'jest',
  'node',
  'junitGradle',
  'dotnet',
]);

export const BUILTIN_NON_DEBUG_FRAMEWORKS: ReadonlySet<TestFramework> = new Set([
  'dotnet',
  'phpunit',
]);

export function frameworkSupportsDebug(
  framework: TestFramework | null | undefined,
  runners: readonly TestRunnerDescriptor[],
  runnerId?: string | null,
): boolean {
  if (runnerId) {
    const byId = runners.find((r) => r.id === runnerId);
    if (byId) {
      return byId.supportsDebug;
    }
  }
  if (!framework) {
    return false;
  }
  const desc = runners.find((r) => r.id === framework || r.framework === framework);
  if (desc) {
    return desc.supportsDebug;
  }
  return !BUILTIN_NON_DEBUG_FRAMEWORKS.has(framework);
}

export function formatTestFrameworkLabel(framework: TestFramework): string {
  switch (framework) {
    case 'vitest':
      return 'Vitest';
    case 'jest':
      return 'Jest';
    case 'playwright':
      return 'Playwright';
    case 'node':
      return 'Node Test';
    case 'cargo':
      return 'Cargo Test';
    case 'nextest':
      return 'Cargo Nextest';
    case 'pytest':
      return 'pytest';
    case 'unittest':
      return 'Python unittest';
    case 'junitMaven':
      return 'JUnit 5 (Maven)';
    case 'junitGradle':
      return 'JUnit 5 (Gradle)';
    case 'goTest':
      return 'Go Test';
    case 'dotnet':
      return '.NET Test';
    case 'phpunit':
      return 'PHPUnit';
  }
}

export function frameworkSupportsWatch(
  framework: TestFramework | null | undefined,
  runners: readonly TestRunnerDescriptor[],
): boolean {
  if (!framework) {
    return true;
  }
  const desc = runners.find((r) => r.framework === framework || r.id === framework);
  if (desc) {
    return desc.supportsWatch;
  }
  return BUILTIN_WATCH_FRAMEWORKS.has(framework);
}

export function formatTestDuration(durationMs?: number | null): string {
  if (durationMs === null || durationMs === undefined) {
    return '';
  }
  if (durationMs >= 1000) {
    return `${(durationMs / 1000).toFixed(2)}s`;
  }
  return `${Math.round(durationMs)} ms`;
}

export function formatUncoveredLinesSummary(lines: readonly number[]): string {
  if (lines.length === 0) {
    return 'None';
  }
  if (lines.length <= 6) {
    return lines.join(', ');
  }
  return `${lines.slice(0, 5).join(', ')} (+${lines.length - 5})`;
}

export function normalizeTestPath(raw?: string | null, workspaceRoot?: string): string {
  let clean = (raw ?? '').replace(/\\/g, '/').trim();
  if (!clean) {
    return '';
  }
  if (workspaceRoot) {
    const ws = workspaceRoot.replace(/\\/g, '/').replace(/\/+$/, '');
    if (ws && clean.startsWith(`${ws}/`)) {
      clean = clean.slice(ws.length + 1);
    }
  }
  return clean.replace(/^\.\//, '');
}

export function resolveCoverageForFile(
  byFile: ReadonlyMap<string, readonly LineCoverageItem[]>,
  filePath: string,
  workspaceRoot?: string,
): readonly LineCoverageItem[] {
  const direct = byFile.get(filePath);
  if (direct) {
    return direct;
  }
  const rel = normalizeTestPath(filePath, workspaceRoot);
  if (!rel) {
    return [];
  }
  const relHit = byFile.get(rel);
  if (relHit) {
    return relHit;
  }
  for (const [key, lines] of byFile.entries()) {
    const normKey = normalizeTestPath(key, workspaceRoot);
    if (normKey === rel || normKey.endsWith(`/${rel}`) || rel.endsWith(`/${normKey}`)) {
      return lines;
    }
  }
  return [];
}

export function normalizeTestNode(node: TestNode): TestNode {
  const rawChildren = Array.isArray(node.children) ? node.children : [];
  const rawTags = Array.isArray(node.tags) ? node.tags : [];
  return {
    ...node,
    tags: rawTags,
    children: rawChildren.map(normalizeTestNode),
  };
}

export function collectLeafTests(nodes: readonly TestNode[]): readonly TestNode[] {
  const result: TestNode[] = [];
  const visit = (node: TestNode): void => {
    if (node.kind === 'test') {
      result.push(node);
    }
    for (const child of node.children ?? []) {
      visit(child);
    }
  };
  for (const root of nodes) {
    visit(root);
  }
  return result;
}

export function deriveNodeRunPattern(node: TestNode): string | null {
  if (node.kind === 'file' || node.kind === 'package' || node.kind === 'workspace') {
    return null;
  }
  if (node.framework === 'pytest') {
    return node.fullName.includes('::') ? node.fullName : node.label;
  }
  if (node.framework === 'junitMaven' || node.framework === 'junitGradle') {
    return node.fullName.replace(/\(\)$/, '');
  }
  if (node.framework === 'goTest') {
    return node.fullName;
  }
  return node.label || node.fullName || null;
}

export function matchTestCaseResult(
  node: TestNode,
  byId: ReadonlyMap<string, TestCaseResult>,
  byFullName: ReadonlyMap<string, readonly TestCaseResult[]>,
  allResults: readonly TestCaseResult[],
  workspaceRoot?: string,
): TestCaseResult | undefined {
  const exact = byId.get(node.id);
  if (exact) {
    return exact;
  }
  const normalizeName = (raw: string): string =>
    raw.trim().replace(/\s+/g, ' ').replace(/\(\)$/, '');
  const nodeNormFull = normalizeName(node.fullName);
  const nodeNormLabel = normalizeName(node.label);
  const nodeRel = normalizeTestPath(node.filePath, workspaceRoot);

  const candidates = byFullName.get(nodeNormFull);
  if (candidates && candidates.length > 0) {
    if (candidates.length === 1 || !nodeRel) {
      return candidates[0];
    }
    return (
      candidates.find((c) => {
        const candPath = normalizeTestPath(c.filePath, workspaceRoot);
        return candPath === nodeRel || candPath.endsWith(`/${nodeRel}`);
      }) ?? candidates[0]
    );
  }

  // Fallback for JUnit XML / pytest / unittest / Go where runner prefixes class/module path differently.
  return allResults.find((res) => {
    const candPath = normalizeTestPath(res.filePath, workspaceRoot);
    const sameFile =
      !nodeRel || !candPath || candPath === nodeRel || candPath.endsWith(`/${nodeRel}`);
    if (!sameFile) {
      return false;
    }
    const resName = normalizeName(res.fullName);
    return (
      resName === nodeNormLabel ||
      resName.endsWith(`::${nodeNormLabel}`) ||
      resName.endsWith(`#${nodeNormLabel}`) ||
      resName.endsWith(`.${nodeNormLabel}`) ||
      resName.endsWith(`/${nodeNormLabel}`)
    );
  });
}

export function computeFlakyEntries(
  history: readonly TestHistoryRecord[],
): readonly FlakyTestEntry[] {
  const byTest = new Map<string, { fullName: string; statuses: TestStatus[] }>();

  for (const record of history) {
    for (const item of record.results) {
      if (item.status === 'skipped' || item.status === 'pending' || item.status === 'running') {
        continue;
      }
      const existing = byTest.get(item.testId);
      if (existing) {
        existing.statuses.push(item.status);
      } else {
        byTest.set(item.testId, {
          fullName: item.fullName,
          statuses: [item.status],
        });
      }
    }
  }

  const entries: FlakyTestEntry[] = [];
  for (const [testId, data] of byTest.entries()) {
    const statuses = data.statuses;
    const totalRuns = statuses.length;
    const passCount = statuses.filter((s) => s === 'passed').length;
    const failCount = statuses.filter((s) => s === 'failed' || s === 'error').length;
    let transitions = 0;
    for (let i = 1; i < statuses.length; i += 1) {
      const prevPass = statuses[i - 1] === 'passed';
      const currPass = statuses[i] === 'passed';
      if (prevPass !== currPass) {
        transitions += 1;
      }
    }

    const latestStatus = statuses[statuses.length - 1] ?? 'pending';
    let stability: TestStability;
    if (totalRuns === 0) {
      stability = 'unknown';
    } else if (failCount === 0) {
      stability = 'stablePass';
    } else if (passCount === 0) {
      stability = 'stableFail';
    } else if (transitions >= 2) {
      stability = 'flaky';
    } else if (latestStatus === 'failed' || latestStatus === 'error') {
      stability = 'regression';
    } else {
      stability = 'fixed';
    }

    const flakeRate =
      totalRuns <= 1 ? 0 : Math.round((transitions / (totalRuns - 1)) * 1000) / 1000;

    entries.push({
      testId,
      fullName: data.fullName,
      totalRuns,
      passCount,
      failCount,
      transitions,
      flakeRate,
      stability,
      latestStatus,
    });
  }

  return entries.sort(
    (a, b) => b.transitions - a.transitions || a.fullName.localeCompare(b.fullName),
  );
}

export function testStatusIconName(status: TestStatus): DcIconName {
  switch (status) {
    case 'passed':
      return 'test-pass';
    case 'failed':
      return 'test-fail';
    case 'skipped':
      return 'test-skip';
    case 'running':
      return 'spinner';
    case 'error':
      return 'error';
    case 'pending':
      return 'clock';
  }
}

export function testStatusIconTone(status: TestStatus): DcIconTone {
  switch (status) {
    case 'passed':
      return 'success';
    case 'failed':
    case 'error':
      return 'danger';
    case 'running':
      return 'accent';
    case 'skipped':
    case 'pending':
      return 'muted';
  }
}

export function coverageTierFromPct(pct: number): 'high' | 'mid' | 'low' {
  if (pct >= 80) {
    return 'high';
  }
  if (pct >= 60) {
    return 'mid';
  }
  return 'low';
}

export function moveToolbarFocus(event: KeyboardEvent): void {
  if (
    event.key !== 'ArrowRight' &&
    event.key !== 'ArrowLeft' &&
    event.key !== 'Home' &&
    event.key !== 'End'
  ) {
    return;
  }
  const button = event.currentTarget as HTMLButtonElement | null;
  const toolbar = button?.closest('[role="toolbar"]');
  if (!toolbar || !button) {
    return;
  }
  const buttons = Array.from(toolbar.querySelectorAll<HTMLButtonElement>('button:not(:disabled)'));
  const idx = buttons.indexOf(button);
  if (idx < 0 || buttons.length === 0) {
    return;
  }
  event.preventDefault();
  let next = idx;
  if (event.key === 'ArrowRight') {
    next = (idx + 1) % buttons.length;
  } else if (event.key === 'ArrowLeft') {
    next = (idx - 1 + buttons.length) % buttons.length;
  } else if (event.key === 'Home') {
    next = 0;
  } else if (event.key === 'End') {
    next = buttons.length - 1;
  }
  buttons[next]?.focus();
}

export function buildFixFailedTestPrompt(node: TestNode, affectedFiles: readonly string[]): string {
  const loc = node.filePath ? ` in \`${node.filePath}${node.line ? `:${node.line}` : ''}\`` : '';
  const parts: string[] = [
    `Fix failing ${formatTestFrameworkLabel(node.framework)} test \`${node.fullName}\`${loc}.`,
  ];
  if (node.failure?.message) {
    parts.push(`\nFailure message:\n${node.failure.message}`);
  }
  if (node.failure?.diff) {
    parts.push(
      `\nExpected vs Actual:\n- Expected: ${node.failure.diff.expected}\n- Actual: ${node.failure.diff.actual}`,
    );
  }
  if (node.failure?.stackFrames && node.failure.stackFrames.length > 0) {
    const topFrames = node.failure.stackFrames
      .slice(0, 6)
      .map((f) => `  at ${f.functionName ?? '<frame>'} (${f.filePath}:${f.line ?? 1})`)
      .join('\n');
    parts.push(`\nTruncated stack trace:\n${topFrames}`);
  }
  if (affectedFiles.length > 0) {
    parts.push(
      `\nAffected tests (via dc-arch): ${affectedFiles
        .slice(0, 10)
        .map((f) => `\`${f}\``)
        .join(', ')}`,
    );
  }
  parts.push(
    `\nVerification loop: After editing, call \`run_tests\` with \`{ "framework": "${node.framework}", "affected": true }\` to verify only affected tests via dc-arch before finishing.`,
  );
  return parts.join('\n');
}
