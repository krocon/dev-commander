import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import {
  CoverageReport,
  CoverageSummaryRow,
  DetectedTestFramework,
  FileCoverage,
  FlakyTestEntry,
  LineCoverageItem,
  LiveTestingPlan,
  TestCaseResult,
  TestDiscoveryResult,
  TestFramework,
  TestHistoryRecord,
  TestNode,
  TestRunExecutionResult,
  TestRunRequest,
  TestRunSummary,
  TestStability,
  TestStatus,
  TestStatusFilter,
} from './testing.models';

export type TestRunStreamEvent =
  | {
      readonly kind: 'runStarted';
      readonly runId: string;
      readonly framework: TestFramework;
      readonly totalPlanned?: number | null;
    }
  | {
      readonly kind: 'testStarted';
      readonly runId: string;
      readonly testId: string;
      readonly fullName: string;
      readonly filePath?: string | null;
      readonly line?: number | null;
    }
  | {
      readonly kind: 'testFinished';
      readonly runId: string;
      readonly testId: string;
      readonly fullName: string;
      readonly filePath?: string | null;
      readonly line?: number | null;
      readonly status: TestStatus;
      readonly durationMs: number;
      readonly failure?: TestCaseResult['failure'];
      readonly stdout?: string | null;
      readonly stderr?: string | null;
    }
  | {
      readonly kind: 'output';
      readonly runId: string;
      readonly stream: 'stdout' | 'stderr';
      readonly line: string;
    }
  | {
      readonly kind: 'coverageReady';
      readonly runId: string;
      readonly report: CoverageReport;
    }
  | {
      readonly kind: 'runFinished' | 'runCancelled';
      readonly runId: string;
      readonly summary: TestRunSummary;
    };

export interface TestBackendApi {
  readonly isBrowserFake?: boolean;
  discoverTests(workspaceRoot?: string): Promise<TestDiscoveryResult>;
  runTests(
    request: TestRunRequest,
    onEvent?: (event: TestRunStreamEvent) => void,
  ): Promise<TestRunExecutionResult>;
  cancelRun(runId: string): Promise<boolean>;
  loadCoverage(workspaceRoot?: string): Promise<CoverageReport>;
  planAffectedTests(
    changedFiles: readonly string[],
    workspaceRoot?: string,
    discoveredTests?: readonly TestNode[],
  ): Promise<LiveTestingPlan>;
  startLiveWatch?(
    workspaceRoot: string,
    onPlan: (plan: LiveTestingPlan) => void,
    debounceMs?: number,
  ): Promise<boolean>;
  stopLiveWatch?(): Promise<void>;
}

export const TEST_BACKEND_API = new InjectionToken<TestBackendApi>('DC_TEST_BACKEND_API');

export interface FlattenedTestTreeRow {
  readonly node: TestNode;
  readonly depth: number;
  readonly hasChildren: boolean;
  readonly expanded: boolean;
  readonly flaky: FlakyTestEntry | null;
}

export interface TestCountsSummary {
  readonly total: number;
  readonly passed: number;
  readonly failed: number;
  readonly skipped: number;
  readonly running: number;
  readonly pending: number;
  readonly slow: number;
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
  }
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

function roundPct(covered: number, total: number): number {
  if (total === 0) {
    return 100;
  }
  return Math.round((covered / total) * 10_000) / 100;
}

function buildFileCoverage(
  filePath: string,
  lines: readonly LineCoverageItem[],
  functionsCovered: number,
  functionsTotal: number,
): FileCoverage {
  const linesTotal = lines.length;
  const linesCovered = lines.filter((l) => l.status !== 'uncovered').length;
  const linesPartial = lines.filter((l) => l.status === 'partial').length;
  const branchesTotal = lines.reduce((acc, l) => acc + l.branchesTotal, 0);
  const branchesCovered = lines.reduce((acc, l) => acc + l.branchesCovered, 0);
  const uncoveredLines = lines.filter((l) => l.status === 'uncovered').map((l) => l.line);

  return {
    filePath,
    lines,
    branches: [],
    linesTotal,
    linesCovered,
    linesPartial,
    branchesTotal,
    branchesCovered,
    functionsTotal,
    functionsCovered,
    linePct: roundPct(linesCovered, linesTotal),
    branchPct: roundPct(branchesCovered, branchesTotal),
    functionPct: roundPct(functionsCovered, functionsTotal),
    uncoveredLines,
  };
}

function buildCoverageReport(files: readonly FileCoverage[]): CoverageReport {
  const summaryRows: CoverageSummaryRow[] = files.map((file) => ({
    filePath: file.filePath,
    linesCovered: file.linesCovered,
    linesTotal: file.linesTotal,
    linePct: file.linePct,
    branchesCovered: file.branchesCovered,
    branchesTotal: file.branchesTotal,
    branchPct: file.branchPct,
    functionsCovered: file.functionsCovered,
    functionsTotal: file.functionsTotal,
    functionPct: file.functionPct,
    uncoveredLines: file.uncoveredLines,
    firstUncoveredLine: file.uncoveredLines[0] ?? null,
  }));

  const totalLines = files.reduce((acc, f) => acc + f.linesTotal, 0);
  const coveredLines = files.reduce((acc, f) => acc + f.linesCovered, 0);
  const totalBranches = files.reduce((acc, f) => acc + f.branchesTotal, 0);
  const coveredBranches = files.reduce((acc, f) => acc + f.branchesCovered, 0);
  const totalFunctions = files.reduce((acc, f) => acc + f.functionsTotal, 0);
  const coveredFunctions = files.reduce((acc, f) => acc + f.functionsCovered, 0);

  return {
    format: 'lcov',
    files,
    summaryRows,
    totalLines,
    coveredLines,
    totalBranches,
    coveredBranches,
    totalFunctions,
    coveredFunctions,
    linePct: roundPct(coveredLines, totalLines),
    branchPct: roundPct(coveredBranches, totalBranches),
    functionPct: roundPct(coveredFunctions, totalFunctions),
  };
}

function createDemoTestTree(): readonly TestNode[] {
  return [
    {
      id: 'pkg:super-editor',
      label: 'packages/super-editor',
      fullName: 'packages/super-editor',
      kind: 'package',
      framework: 'vitest',
      filePath: 'packages/super-editor',
      line: null,
      column: null,
      status: 'failed',
      durationMs: 84,
      tags: ['angular', 'editor'],
      failure: null,
      children: [
        {
          id: 'file:packages/super-editor/src/super-editor.spec.ts',
          label: 'super-editor.spec.ts',
          fullName: 'packages/super-editor/src/super-editor.spec.ts',
          kind: 'file',
          framework: 'vitest',
          filePath: 'packages/super-editor/src/super-editor.spec.ts',
          line: 1,
          column: 1,
          status: 'failed',
          durationMs: 84,
          tags: [],
          failure: null,
          children: [
            {
              id: 'suite:super-editor:component',
              label: 'SuperEditorComponent',
              fullName: 'SuperEditorComponent',
              kind: 'suite',
              framework: 'vitest',
              filePath: 'packages/super-editor/src/super-editor.spec.ts',
              line: 12,
              column: 1,
              status: 'failed',
              durationMs: 84,
              tags: [],
              failure: null,
              children: [
                {
                  id: 'test:super-editor:viewport',
                  label: 'renders viewport frame slices cleanly',
                  fullName: 'SuperEditorComponent > renders viewport frame slices cleanly',
                  kind: 'test',
                  framework: 'vitest',
                  filePath: 'packages/super-editor/src/super-editor.spec.ts',
                  line: 18,
                  column: 3,
                  status: 'passed',
                  durationMs: 14,
                  tags: [],
                  failure: null,
                  children: [],
                },
                {
                  id: 'test:super-editor:multicursor',
                  label: 'applies multi-cursor edits atomically',
                  fullName: 'SuperEditorComponent > applies multi-cursor edits atomically',
                  kind: 'test',
                  framework: 'vitest',
                  filePath: 'packages/super-editor/src/super-editor.spec.ts',
                  line: 42,
                  column: 3,
                  status: 'passed',
                  durationMs: 28,
                  tags: [],
                  failure: null,
                  children: [],
                },
                {
                  id: 'test:super-editor:json-format',
                  label: 'formats JSON document with trailing newline',
                  fullName: 'SuperEditorComponent > formats JSON document with trailing newline',
                  kind: 'test',
                  framework: 'vitest',
                  filePath: 'packages/super-editor/src/super-editor.spec.ts',
                  line: 67,
                  column: 3,
                  status: 'failed',
                  durationMs: 42,
                  tags: ['json'],
                  failure: {
                    message: 'AssertionError: expected formatted JSON output to match snapshot',
                    diff: {
                      expected:
                        '{\n  "name": "dev-commander",\n  "strict": true,\n  "trailingNewline": true\n}\n',
                      actual:
                        '{\n  "name": "dev-commander",\n  "strict": true,\n  "trailingNewline": false\n}',
                      operator: 'strictEqual',
                    },
                    line: 74,
                    stackFrames: [
                      {
                        functionName: 'formatJsonDocument',
                        filePath: 'packages/super-editor/src/structured-modes.ts',
                        line: 214,
                        column: 11,
                        raw: 'at formatJsonDocument (packages/super-editor/src/structured-modes.ts:214:11)',
                      },
                      {
                        functionName: 'SuperEditorComponent.spec',
                        filePath: 'packages/super-editor/src/super-editor.spec.ts',
                        line: 74,
                        column: 19,
                        raw: 'at packages/super-editor/src/super-editor.spec.ts:74:19',
                      },
                    ],
                    rawTrace:
                      'AssertionError: expected formatted JSON output to match snapshot\n    at packages/super-editor/src/super-editor.spec.ts:74:19',
                  },
                  children: [],
                },
                {
                  id: 'test:super-editor:ssr-skip',
                  label: 'skips canvas measurement in headless SSR',
                  fullName: 'SuperEditorComponent > skips canvas measurement in headless SSR',
                  kind: 'test',
                  framework: 'vitest',
                  filePath: 'packages/super-editor/src/super-editor.spec.ts',
                  line: 92,
                  column: 3,
                  status: 'skipped',
                  durationMs: 0,
                  tags: ['skip'],
                  failure: null,
                  children: [],
                },
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'pkg:ide-workbench',
      label: 'packages/ide-workbench',
      fullName: 'packages/ide-workbench',
      kind: 'package',
      framework: 'vitest',
      filePath: 'packages/ide-workbench',
      line: null,
      column: null,
      status: 'passed',
      durationMs: 681,
      tags: ['workbench'],
      failure: null,
      children: [
        {
          id: 'file:packages/ide-workbench/src/search/search-replace.spec.ts',
          label: 'search-replace.spec.ts',
          fullName: 'packages/ide-workbench/src/search/search-replace.spec.ts',
          kind: 'file',
          framework: 'vitest',
          filePath: 'packages/ide-workbench/src/search/search-replace.spec.ts',
          line: 1,
          column: 1,
          status: 'passed',
          durationMs: 681,
          tags: [],
          failure: null,
          children: [
            {
              id: 'suite:workbench:search',
              label: 'SearchReplaceService',
              fullName: 'SearchReplaceService',
              kind: 'suite',
              framework: 'vitest',
              filePath: 'packages/ide-workbench/src/search/search-replace.spec.ts',
              line: 12,
              column: 1,
              status: 'passed',
              durationMs: 681,
              tags: [],
              failure: null,
              children: [
                {
                  id: 'test:workbench:masks',
                  label: 'filters matches with glob file masks',
                  fullName: 'SearchReplaceService > filters matches with glob file masks',
                  kind: 'test',
                  framework: 'vitest',
                  filePath: 'packages/ide-workbench/src/search/search-replace.spec.ts',
                  line: 14,
                  column: 3,
                  status: 'passed',
                  durationMs: 19,
                  tags: [],
                  failure: null,
                  children: [],
                },
                {
                  id: 'test:workbench:large-index',
                  label: 'replaces large workspace index within budget',
                  fullName: 'SearchReplaceService > replaces large workspace index within budget',
                  kind: 'test',
                  framework: 'vitest',
                  filePath: 'packages/ide-workbench/src/search/search-replace.spec.ts',
                  line: 35,
                  column: 3,
                  status: 'passed',
                  durationMs: 640,
                  tags: ['slow'],
                  failure: null,
                  children: [],
                },
                {
                  id: 'test:workbench:bookmarks-flaky',
                  label: 'preserves bookmark mnemonics across reload',
                  fullName: 'SearchReplaceService > preserves bookmark mnemonics across reload',
                  kind: 'test',
                  framework: 'vitest',
                  filePath: 'packages/ide-workbench/src/search/search-replace.spec.ts',
                  line: 82,
                  column: 3,
                  status: 'passed',
                  durationMs: 22,
                  tags: ['flaky'],
                  failure: null,
                  children: [],
                },
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'pkg:dc-debug',
      label: 'crates/dc-debug',
      fullName: 'crates/dc-debug',
      kind: 'package',
      framework: 'cargo',
      filePath: 'crates/dc-debug',
      line: null,
      column: null,
      status: 'failed',
      durationMs: 97,
      tags: ['rust', 'dap'],
      failure: null,
      children: [
        {
          id: 'file:crates/dc-debug/tests/dap_lifecycle.rs',
          label: 'dap_lifecycle.rs',
          fullName: 'crates/dc-debug/tests/dap_lifecycle.rs',
          kind: 'file',
          framework: 'cargo',
          filePath: 'crates/dc-debug/tests/dap_lifecycle.rs',
          line: 1,
          column: 1,
          status: 'failed',
          durationMs: 97,
          tags: [],
          failure: null,
          children: [
            {
              id: 'suite:dc-debug:lifecycle',
              label: 'dap_lifecycle',
              fullName: 'dap_lifecycle',
              kind: 'suite',
              framework: 'cargo',
              filePath: 'crates/dc-debug/tests/dap_lifecycle.rs',
              line: 8,
              column: 1,
              status: 'failed',
              durationMs: 97,
              tags: [],
              failure: null,
              children: [
                {
                  id: 'test:dc-debug:step-over',
                  label: 'handles_breakpoints_and_step_over',
                  fullName: 'dap_lifecycle::handles_breakpoints_and_step_over',
                  kind: 'test',
                  framework: 'cargo',
                  filePath: 'crates/dc-debug/tests/dap_lifecycle.rs',
                  line: 18,
                  column: 1,
                  status: 'passed',
                  durationMs: 31,
                  tags: [],
                  failure: null,
                  children: [],
                },
                {
                  id: 'test:dc-debug:logpoints',
                  label: 'interpolates_logpoint_expressions',
                  fullName: 'dap_lifecycle::interpolates_logpoint_expressions',
                  kind: 'test',
                  framework: 'cargo',
                  filePath: 'crates/dc-debug/tests/dap_lifecycle.rs',
                  line: 64,
                  column: 1,
                  status: 'passed',
                  durationMs: 12,
                  tags: [],
                  failure: null,
                  children: [],
                },
                {
                  id: 'test:dc-debug:launch-vars',
                  label: 'expands_vscode_launch_variables',
                  fullName: 'dap_lifecycle::expands_vscode_launch_variables',
                  kind: 'test',
                  framework: 'cargo',
                  filePath: 'crates/dc-debug/tests/dap_lifecycle.rs',
                  line: 109,
                  column: 1,
                  status: 'failed',
                  durationMs: 54,
                  tags: [],
                  failure: {
                    message: 'assertion `left == right` failed: env fallback mismatch',
                    diff: {
                      expected: '/workspace/dev-commander/src/checkout.ts',
                      actual: '${workspaceFolder}/src/checkout.ts',
                      operator: '==',
                    },
                    line: 121,
                    stackFrames: [
                      {
                        functionName: 'dc_debug::launch::expand_launch_variables',
                        filePath: 'crates/dc-debug/src/launch.rs',
                        line: 342,
                        column: 9,
                        raw: 'at crates/dc-debug/src/launch.rs:342:9',
                      },
                      {
                        functionName: 'dap_lifecycle::expands_vscode_launch_variables',
                        filePath: 'crates/dc-debug/tests/dap_lifecycle.rs',
                        line: 121,
                        column: 5,
                        raw: 'at crates/dc-debug/tests/dap_lifecycle.rs:121:5',
                      },
                    ],
                    rawTrace:
                      "thread 'expands_vscode_launch_variables' panicked at crates/dc-debug/tests/dap_lifecycle.rs:121:5:\nassertion `left == right` failed",
                  },
                  children: [],
                },
              ],
            },
          ],
        },
      ],
    },
    {
      id: 'pkg:dc-test',
      label: 'crates/dc-test',
      fullName: 'crates/dc-test',
      kind: 'package',
      framework: 'cargo',
      filePath: 'crates/dc-test',
      line: null,
      column: null,
      status: 'passed',
      durationMs: 589,
      tags: ['rust', 'coverage'],
      failure: null,
      children: [
        {
          id: 'file:crates/dc-test/src/coverage.rs',
          label: 'coverage.rs',
          fullName: 'crates/dc-test/src/coverage.rs',
          kind: 'file',
          framework: 'cargo',
          filePath: 'crates/dc-test/src/coverage.rs',
          line: 1,
          column: 1,
          status: 'passed',
          durationMs: 589,
          tags: [],
          failure: null,
          children: [
            {
              id: 'suite:dc-test:coverage',
              label: 'coverage::tests',
              fullName: 'coverage::tests',
              kind: 'suite',
              framework: 'cargo',
              filePath: 'crates/dc-test/src/coverage.rs',
              line: 420,
              column: 1,
              status: 'passed',
              durationMs: 589,
              tags: [],
              failure: null,
              children: [
                {
                  id: 'test:dc-test:lcov',
                  label: 'parses_lcov_and_branch_hits',
                  fullName: 'coverage::tests::parses_lcov_and_branch_hits',
                  kind: 'test',
                  framework: 'cargo',
                  filePath: 'crates/dc-test/src/coverage.rs',
                  line: 428,
                  column: 5,
                  status: 'passed',
                  durationMs: 9,
                  tags: [],
                  failure: null,
                  children: [],
                },
                {
                  id: 'test:dc-test:live-graph',
                  label: 'computes_live_impact_graph',
                  fullName: 'coverage::tests::computes_live_impact_graph',
                  kind: 'test',
                  framework: 'cargo',
                  filePath: 'crates/dc-test/src/coverage.rs',
                  line: 461,
                  column: 5,
                  status: 'passed',
                  durationMs: 580,
                  tags: ['slow'],
                  failure: null,
                  children: [],
                },
              ],
            },
          ],
        },
      ],
    },
  ];
}

function createDemoCoverageReport(): CoverageReport {
  const files: FileCoverage[] = [
    buildFileCoverage(
      'packages/super-editor/src/structured-modes.ts',
      [
        { line: 12, hits: 14, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 15, hits: 14, status: 'covered', branchesTotal: 0, branchesCovered: 0 },
        { line: 28, hits: 9, status: 'partial', branchesTotal: 2, branchesCovered: 1 },
        { line: 44, hits: 0, status: 'uncovered', branchesTotal: 2, branchesCovered: 0 },
        { line: 61, hits: 7, status: 'covered', branchesTotal: 0, branchesCovered: 0 },
        { line: 214, hits: 0, status: 'uncovered', branchesTotal: 2, branchesCovered: 0 },
        { line: 218, hits: 0, status: 'uncovered', branchesTotal: 0, branchesCovered: 0 },
      ],
      6,
      8,
    ),
    buildFileCoverage(
      'packages/ide-workbench/src/search/search-replace.service.ts',
      [
        { line: 10, hits: 24, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 24, hits: 18, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 52, hits: 12, status: 'partial', branchesTotal: 2, branchesCovered: 1 },
        { line: 78, hits: 12, status: 'covered', branchesTotal: 0, branchesCovered: 0 },
        { line: 109, hits: 0, status: 'uncovered', branchesTotal: 2, branchesCovered: 0 },
        { line: 142, hits: 8, status: 'covered', branchesTotal: 0, branchesCovered: 0 },
      ],
      11,
      12,
    ),
    buildFileCoverage(
      'packages/ide-workbench/src/debug/debug.service.ts',
      [
        { line: 18, hits: 10, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 41, hits: 10, status: 'covered', branchesTotal: 0, branchesCovered: 0 },
        { line: 87, hits: 6, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 120, hits: 5, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 164, hits: 4, status: 'partial', branchesTotal: 2, branchesCovered: 1 },
      ],
      9,
      9,
    ),
    buildFileCoverage(
      'crates/dc-debug/src/launch.rs',
      [
        { line: 42, hits: 19, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 89, hits: 11, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 175, hits: 6, status: 'partial', branchesTotal: 4, branchesCovered: 2 },
        { line: 342, hits: 0, status: 'uncovered', branchesTotal: 2, branchesCovered: 0 },
        { line: 356, hits: 0, status: 'uncovered', branchesTotal: 2, branchesCovered: 0 },
      ],
      7,
      9,
    ),
    buildFileCoverage(
      'crates/dc-debug/src/breakpoints.rs',
      [
        { line: 68, hits: 22, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 115, hits: 22, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 164, hits: 14, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 210, hits: 10, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
      ],
      12,
      12,
    ),
    buildFileCoverage(
      'crates/dc-test/src/coverage.rs',
      [
        { line: 35, hits: 31, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 92, hits: 27, status: 'covered', branchesTotal: 2, branchesCovered: 2 },
        { line: 148, hits: 19, status: 'covered', branchesTotal: 4, branchesCovered: 3 },
        { line: 204, hits: 0, status: 'uncovered', branchesTotal: 2, branchesCovered: 0 },
      ],
      10,
      11,
    ),
  ];

  return buildCoverageReport(files);
}

/**
 * Rich deterministic browser fallback for Prompt 026 (Test Explorer, Live Unit Testing & Code Coverage).
 */
export class BrowserTestBackendFake implements TestBackendApi {
  readonly isBrowserFake = true;
  private readonly discoveredRoots: readonly TestNode[] = createDemoTestTree();
  private readonly coverage: CoverageReport = createDemoCoverageReport();
  private readonly cancelledRunIds = new Set<string>();
  private readonly simulatedOverrides = new Map<string, TestStatus>();

  setSimulatedStatusOverride(testId: string, status: TestStatus): void {
    this.simulatedOverrides.set(testId, status);
  }

  async discoverTests(workspaceRoot = '/workspace/dev-commander'): Promise<TestDiscoveryResult> {
    const frameworks: DetectedTestFramework[] = [
      {
        framework: 'vitest',
        configPath: `${workspaceRoot}/apps/ide/angular.json`,
        rootDir: workspaceRoot,
      },
      {
        framework: 'cargo',
        configPath: `${workspaceRoot}/Cargo.toml`,
        rootDir: workspaceRoot,
      },
    ];
    const leafTests = collectLeafTests(this.discoveredRoots);
    return {
      workspaceRoot,
      frameworks,
      roots: this.discoveredRoots,
      totalFiles: 4,
      totalSuites: 4,
      totalTests: leafTests.length,
    };
  }

  async runTests(request: TestRunRequest): Promise<TestRunExecutionResult> {
    const allLeafs = collectLeafTests(this.discoveredRoots);
    let selected = allLeafs;

    if (request.framework) {
      selected = selected.filter((t) => t.framework === request.framework);
    }
    if (request.testIds && request.testIds.length > 0) {
      const idSet = new Set(request.testIds);
      selected = selected.filter((t) => idSet.has(t.id));
    } else if (request.targetFiles && request.targetFiles.length > 0) {
      const fileSet = new Set(request.targetFiles);
      selected = selected.filter(
        (t) => t.filePath !== null && t.filePath !== undefined && fileSet.has(t.filePath),
      );
    } else if (request.scope === 'failedOnly') {
      selected = selected.filter((t) => t.status === 'failed' || t.status === 'error');
    }

    const cancelled = this.cancelledRunIds.has(request.runId);
    const results: TestCaseResult[] = selected.map((node) => {
      const status = this.simulatedOverrides.get(node.id) ?? node.status;
      return {
        testId: node.id,
        fullName: node.fullName,
        filePath: node.filePath ?? null,
        line: node.line ?? null,
        status,
        durationMs: node.durationMs ?? 12,
        failure: status === 'failed' || status === 'error' ? (node.failure ?? null) : null,
        stdout: status === 'passed' ? `PASS ${node.fullName}` : null,
        stderr: status === 'failed' ? (node.failure?.message ?? 'Test failed') : null,
      };
    });

    const passed = results.filter((r) => r.status === 'passed').length;
    const failed = results.filter((r) => r.status === 'failed').length;
    const skipped = results.filter((r) => r.status === 'skipped').length;
    const errors = results.filter((r) => r.status === 'error').length;
    const durationMs = results.reduce((acc, r) => acc + r.durationMs, 0);

    const summary: TestRunSummary = {
      runId: request.runId,
      framework: request.framework ?? null,
      total: results.length,
      passed,
      failed,
      skipped,
      errors,
      durationMs,
      cancelled,
    };

    const outputLines = [
      `[dc-test] Run ${request.runId} (${request.scope}) executed ${results.length} test(s) in ${durationMs} ms.`,
      ...results
        .filter((r) => r.status === 'failed')
        .map((r) => `FAIL ${r.fullName}: ${r.failure?.message ?? 'Assertion failed'}`),
    ];

    return {
      summary,
      results,
      coverage: request.collectCoverage ? this.coverage : null,
      outputLines,
    };
  }

  async cancelRun(runId: string): Promise<boolean> {
    this.cancelledRunIds.add(runId);
    return true;
  }

  async loadCoverage(): Promise<CoverageReport> {
    return this.coverage;
  }

  async planAffectedTests(changedFiles: readonly string[]): Promise<LiveTestingPlan> {
    const allLeafs = collectLeafTests(this.discoveredRoots);
    const affectedIds = new Set<string>();
    const affectedFiles = new Set<string>();
    const frameworks = new Set<TestFramework>();

    for (const changed of changedFiles) {
      const lower = changed.toLowerCase();
      for (const leaf of allLeafs) {
        const testFile = leaf.filePath ?? '';
        const directMatch = testFile === changed;
        const packageMatch =
          (lower.includes('super-editor') && testFile.includes('super-editor')) ||
          (lower.includes('search-replace') && testFile.includes('search-replace')) ||
          (lower.includes('dc-debug') && testFile.includes('dc-debug')) ||
          (lower.includes('dc-test') && testFile.includes('dc-test'));
        if (directMatch || packageMatch) {
          affectedIds.add(leaf.id);
          if (testFile) {
            affectedFiles.add(testFile);
          }
          frameworks.add(leaf.framework);
        }
      }
    }

    const targets = Array.from(affectedFiles).map((testFile) => {
      const matching = allLeafs.filter((t) => t.filePath === testFile && affectedIds.has(t.id));
      return {
        testFile,
        framework: matching[0]?.framework ?? 'vitest',
        testIds: matching.map((m) => m.id),
        reason: 'importDependency' as const,
        triggeredBy: [...changedFiles],
      };
    });

    return {
      changedFiles: [...changedFiles],
      affectedFiles: Array.from(affectedFiles),
      affectedTestIds: Array.from(affectedIds),
      targets,
      frameworks: Array.from(frameworks),
      fullRerunRequired: targets.length === 0,
      debounceMs: 250,
    };
  }
}

function createInitialDemoHistory(): readonly TestHistoryRecord[] {
  return [
    {
      runId: 'hist-1',
      timestamp: '2026-12-04T21:10:00Z',
      framework: 'vitest',
      summary: {
        runId: 'hist-1',
        framework: 'vitest',
        total: 6,
        passed: 6,
        failed: 0,
        skipped: 1,
        errors: 0,
        durationMs: 730,
        cancelled: false,
      },
      results: [
        {
          testId: 'test:super-editor:json-format',
          fullName: 'SuperEditorComponent > formats JSON document with trailing newline',
          status: 'passed',
          durationMs: 39,
        },
        {
          testId: 'test:workbench:bookmarks-flaky',
          fullName: 'SearchReplaceService > preserves bookmark mnemonics across reload',
          status: 'passed',
          durationMs: 21,
        },
      ],
    },
    {
      runId: 'hist-2',
      timestamp: '2026-12-04T21:25:00Z',
      framework: 'vitest',
      summary: {
        runId: 'hist-2',
        framework: 'vitest',
        total: 6,
        passed: 5,
        failed: 1,
        skipped: 1,
        errors: 0,
        durationMs: 742,
        cancelled: false,
      },
      results: [
        {
          testId: 'test:super-editor:json-format',
          fullName: 'SuperEditorComponent > formats JSON document with trailing newline',
          status: 'passed',
          durationMs: 40,
        },
        {
          testId: 'test:workbench:bookmarks-flaky',
          fullName: 'SearchReplaceService > preserves bookmark mnemonics across reload',
          status: 'failed',
          durationMs: 29,
        },
      ],
    },
    {
      runId: 'hist-3',
      timestamp: '2026-12-04T21:40:00Z',
      framework: 'vitest',
      summary: {
        runId: 'hist-3',
        framework: 'vitest',
        total: 6,
        passed: 5,
        failed: 1,
        skipped: 1,
        errors: 0,
        durationMs: 765,
        cancelled: false,
      },
      results: [
        {
          testId: 'test:super-editor:json-format',
          fullName: 'SuperEditorComponent > formats JSON document with trailing newline',
          status: 'failed',
          durationMs: 42,
        },
        {
          testId: 'test:workbench:bookmarks-flaky',
          fullName: 'SearchReplaceService > preserves bookmark mnemonics across reload',
          status: 'passed',
          durationMs: 22,
        },
      ],
    },
  ];
}

@Injectable({ providedIn: 'root' })
export class TestRunnerService {
  private readonly injectedApi = inject(TEST_BACKEND_API, { optional: true });
  private readonly fallbackApi = new BrowserTestBackendFake();
  private readonly api: TestBackendApi = this.injectedApi ?? this.fallbackApi;

  private runCounter = 0;
  private initialized = false;
  private lastWorkspaceRoot: string | undefined = undefined;

  readonly usingBrowserFake = signal<boolean>(this.injectedApi === null);
  readonly loading = signal<boolean>(false);
  readonly isRunning = signal<boolean>(false);
  readonly activeRunId = signal<string | null>(null);
  readonly errorMessage = signal<string | null>(null);

  readonly detectedFrameworks = signal<readonly DetectedTestFramework[]>([]);
  readonly roots = signal<readonly TestNode[]>([]);
  readonly expandedNodeIds = signal<ReadonlySet<string>>(new Set());
  readonly selectedNodeId = signal<string | null>(null);

  readonly statusFilter = signal<TestStatusFilter>('all');
  readonly frameworkFilter = signal<TestFramework | 'all'>('all');
  readonly searchQuery = signal<string>('');
  readonly slowThresholdMs = signal<number>(500);

  readonly liveTestingEnabled = signal<boolean>(false);
  readonly liveTestingStatus = signal<'idle' | 'watching' | 'running'>('idle');
  readonly lastLivePlan = signal<LiveTestingPlan | null>(null);

  readonly lastSummary = signal<TestRunSummary | null>(null);
  readonly history = signal<readonly TestHistoryRecord[]>(
    this.injectedApi === null ? createInitialDemoHistory() : [],
  );
  readonly outputLog = signal<readonly string[]>([]);

  readonly coverageReport = signal<CoverageReport | null>(null);
  readonly coverageSearchQuery = signal<string>('');
  readonly selectedCoverageFilePath = signal<string | null>(null);

  readonly allLeafTests = computed<readonly TestNode[]>(() => collectLeafTests(this.roots()));

  readonly counts = computed<TestCountsSummary>(() => {
    const leafs = this.allLeafTests();
    const slowMs = this.slowThresholdMs();
    return {
      total: leafs.length,
      passed: leafs.filter((t) => t.status === 'passed').length,
      failed: leafs.filter((t) => t.status === 'failed' || t.status === 'error').length,
      skipped: leafs.filter((t) => t.status === 'skipped').length,
      running: leafs.filter((t) => t.status === 'running').length,
      pending: leafs.filter((t) => t.status === 'pending').length,
      slow: leafs.filter((t) => (t.durationMs ?? 0) >= slowMs).length,
    };
  });

  readonly flakyEntries = computed<readonly FlakyTestEntry[]>(() =>
    computeFlakyEntries(this.history()),
  );

  readonly flakyByTestId = computed<ReadonlyMap<string, FlakyTestEntry>>(() => {
    const map = new Map<string, FlakyTestEntry>();
    for (const entry of this.flakyEntries()) {
      map.set(entry.testId, entry);
    }
    return map;
  });

  readonly flakyCount = computed<number>(
    () => this.flakyEntries().filter((e) => e.stability === 'flaky').length,
  );

  readonly filteredRoots = computed<readonly TestNode[]>(() => {
    const status = this.statusFilter();
    const framework = this.frameworkFilter();
    const query = this.searchQuery().trim().toLowerCase();
    const slowMs = this.slowThresholdMs();

    const filterNode = (node: TestNode): TestNode | null => {
      if (framework !== 'all' && node.framework !== framework) {
        return null;
      }

      if (node.kind === 'test') {
        if (!this.matchesTestFilter(node, status, query, slowMs)) {
          return null;
        }
        return node;
      }

      const filteredChildren = (node.children ?? [])
        .map((child) => filterNode(child))
        .filter((child): child is TestNode => child !== null);

      if (filteredChildren.length === 0) {
        return null;
      }
      return { ...node, children: filteredChildren };
    };

    return this.roots()
      .map((root) => filterNode(root))
      .filter((root): root is TestNode => root !== null);
  });

  readonly flattenedVisibleNodes = computed<readonly FlattenedTestTreeRow[]>(() => {
    const expanded = this.expandedNodeIds();
    const flakyMap = this.flakyByTestId();
    const rows: FlattenedTestTreeRow[] = [];

    const visit = (node: TestNode, depth: number): void => {
      const children = node.children ?? [];
      const hasChildren = children.length > 0;
      const isExpanded = hasChildren && expanded.has(node.id);
      rows.push({
        node,
        depth,
        hasChildren,
        expanded: isExpanded,
        flaky: flakyMap.get(node.id) ?? null,
      });
      if (isExpanded) {
        for (const child of children) {
          visit(child, depth + 1);
        }
      }
    };

    for (const root of this.filteredRoots()) {
      visit(root, 0);
    }
    return rows;
  });

  readonly selectedNode = computed<TestNode | null>(() => {
    const id = this.selectedNodeId();
    if (!id) {
      return null;
    }
    return this.findNodeById(this.roots(), id);
  });

  readonly coverageRows = computed<readonly CoverageSummaryRow[]>(() => {
    const report = this.coverageReport();
    if (!report) {
      return [];
    }
    const query = this.coverageSearchQuery().trim().toLowerCase();
    if (!query) {
      return report.summaryRows;
    }
    return report.summaryRows.filter((row) => row.filePath.toLowerCase().includes(query));
  });

  readonly coverageByFile = computed<ReadonlyMap<string, readonly LineCoverageItem[]>>(() => {
    const map = new Map<string, readonly LineCoverageItem[]>();
    const report = this.coverageReport();
    if (!report) {
      return map;
    }
    for (const file of report.files) {
      map.set(file.filePath, file.lines);
    }
    return map;
  });

  readonly selectedCoverageRow = computed<CoverageSummaryRow | null>(() => {
    const path = this.selectedCoverageFilePath();
    const rows = this.coverageRows();
    if (!path) {
      return rows[0] ?? null;
    }
    return rows.find((row) => row.filePath === path) ?? rows[0] ?? null;
  });

  setWorkspaceRoot(workspaceRoot?: string): void {
    const normalized = workspaceRoot?.trim() || undefined;
    if (normalized !== this.lastWorkspaceRoot) {
      this.resetWorkspace();
      this.lastWorkspaceRoot = normalized;
    }
  }

  resetWorkspace(): void {
    this.initialized = false;
    this.lastWorkspaceRoot = undefined;
    this.roots.set([]);
    this.detectedFrameworks.set([]);
    this.expandedNodeIds.set(new Set());
    this.selectedNodeId.set(null);
    this.selectedCoverageFilePath.set(null);
    this.coverageReport.set(null);
    this.history.set([]);
    this.outputLog.set([]);
    this.lastSummary.set(null);
    this.lastLivePlan.set(null);
    this.errorMessage.set(null);
  }

  async initialize(workspaceRoot?: string): Promise<void> {
    const normalized = workspaceRoot?.trim() || undefined;
    if (this.initialized && normalized === this.lastWorkspaceRoot) {
      return;
    }
    if (normalized !== this.lastWorkspaceRoot) {
      this.resetWorkspace();
    }
    this.lastWorkspaceRoot = normalized;
    if (!normalized && this.api.isBrowserFake !== true) {
      return;
    }
    await Promise.all([this.discover(normalized), this.refreshCoverage()]);
    if (this.lastWorkspaceRoot === normalized) {
      this.initialized = true;
    }
  }

  async discover(workspaceRoot?: string): Promise<void> {
    this.loading.set(true);
    this.errorMessage.set(null);
    this.lastWorkspaceRoot = workspaceRoot;
    try {
      const result = await this.api.discoverTests(workspaceRoot);
      const normalizedRoots = (result.roots ?? []).map(normalizeTestNode);
      this.detectedFrameworks.set(result.frameworks ?? []);
      this.roots.set(normalizedRoots);

      // Expand container levels by default so users see tests immediately.
      const expanded = new Set<string>();
      const collectContainers = (nodes: readonly TestNode[]): void => {
        for (const node of nodes) {
          if (node.children.length > 0) {
            expanded.add(node.id);
            collectContainers(node.children);
          }
        }
      };
      collectContainers(normalizedRoots);
      this.expandedNodeIds.set(expanded);

      // Pre-select first failed test (if any) so Failure Inspector is immediately informative.
      if (!this.selectedNodeId()) {
        const firstFailed = collectLeafTests(normalizedRoots).find(
          (t) => t.status === 'failed' || t.status === 'error',
        );
        if (firstFailed) {
          this.selectedNodeId.set(firstFailed.id);
        }
      }
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Test discovery failed.');
    } finally {
      this.loading.set(false);
    }
  }

  async runAll(collectCoverage = false): Promise<TestRunSummary | null> {
    const selectedFramework = this.frameworkFilter();
    const fw = selectedFramework === 'all' ? null : selectedFramework;
    return this.executeRun({
      scope: 'all',
      framework: fw,
      collectCoverage,
    });
  }

  async runFailed(): Promise<TestRunSummary | null> {
    const failedIds = this.allLeafTests()
      .filter((t) => t.status === 'failed' || t.status === 'error')
      .map((t) => t.id);
    if (failedIds.length === 0) {
      return null;
    }
    return this.executeRun({
      scope: 'failedOnly',
      testIds: failedIds,
      collectCoverage: false,
    });
  }

  async runNode(nodeId: string, collectCoverage = false): Promise<TestRunSummary | null> {
    const node = this.findNodeById(this.roots(), nodeId);
    if (!node) {
      return null;
    }
    const targetTests = collectLeafTests([node]);
    const scope = node.kind === 'test' ? 'singleTest' : node.kind === 'suite' ? 'suite' : 'file';
    return this.executeRun({
      scope,
      framework: node.framework,
      testIds: targetTests.map((t) => t.id),
      targetFiles: node.filePath ? [node.filePath] : [],
      collectCoverage,
    });
  }

  async cancelActiveRun(): Promise<void> {
    const runId = this.activeRunId();
    if (!runId) {
      return;
    }
    await this.api.cancelRun(runId);
    this.isRunning.set(false);
    this.activeRunId.set(null);
    if (this.liveTestingEnabled()) {
      this.liveTestingStatus.set('watching');
    }
  }

  toggleLiveTesting(enabled?: boolean): void {
    const next = enabled !== undefined ? enabled : !this.liveTestingEnabled();
    this.liveTestingEnabled.set(next);
    this.liveTestingStatus.set(next ? 'watching' : 'idle');
    if (next && this.api.startLiveWatch && this.lastWorkspaceRoot) {
      void this.api
        .startLiveWatch(this.lastWorkspaceRoot, (plan) => {
          this.lastLivePlan.set(plan);
          if (plan.affectedTestIds.length > 0 || plan.fullRerunRequired) {
            void this.executeRun({
              scope: plan.fullRerunRequired ? 'all' : 'affected',
              testIds: plan.affectedTestIds,
              targetFiles: plan.affectedFiles,
              collectCoverage: true,
              watch: false,
            });
          }
        })
        .catch((err: unknown) => {
          this.errorMessage.set(
            err instanceof Error ? err.message : 'Failed to start Live Unit Testing watcher.',
          );
        });
    } else if (!next && this.api.stopLiveWatch) {
      void this.api.stopLiveWatch().catch(() => undefined);
    }
  }

  async notifyFilesChanged(changedFiles: readonly string[]): Promise<TestRunSummary | null> {
    if (!this.liveTestingEnabled() || changedFiles.length === 0) {
      return null;
    }
    this.liveTestingStatus.set('running');
    try {
      const plan = await this.api.planAffectedTests(
        changedFiles,
        this.lastWorkspaceRoot,
        this.roots(),
      );
      this.lastLivePlan.set(plan);
      if (plan.affectedTestIds.length === 0 && !plan.fullRerunRequired) {
        return null;
      }
      return await this.executeRun({
        scope: plan.fullRerunRequired ? 'all' : 'affected',
        testIds: plan.affectedTestIds,
        targetFiles: plan.affectedFiles,
        collectCoverage: true,
        watch: true,
      });
    } finally {
      this.liveTestingStatus.set(this.liveTestingEnabled() ? 'watching' : 'idle');
    }
  }

  async refreshCoverage(): Promise<void> {
    try {
      const report = await this.api.loadCoverage(this.lastWorkspaceRoot);
      this.coverageReport.set(report);
      if (!this.selectedCoverageFilePath() && report.summaryRows.length > 0) {
        this.selectedCoverageFilePath.set(report.summaryRows[0]?.filePath ?? null);
      }
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to load coverage report.');
    }
  }

  setStatusFilter(filter: TestStatusFilter): void {
    this.statusFilter.set(filter);
  }

  setFrameworkFilter(framework: TestFramework | 'all'): void {
    this.frameworkFilter.set(framework);
  }

  setSearchQuery(query: string): void {
    this.searchQuery.set(query);
  }

  setCoverageSearchQuery(query: string): void {
    this.coverageSearchQuery.set(query);
  }

  toggleNodeExpanded(nodeId: string): void {
    this.expandedNodeIds.update((prev) => {
      const next = new Set(prev);
      if (next.has(nodeId)) {
        next.delete(nodeId);
      } else {
        next.add(nodeId);
      }
      return next;
    });
  }

  expandAll(): void {
    const next = new Set<string>();
    const collect = (nodes: readonly TestNode[]): void => {
      for (const node of nodes) {
        if (node.children.length > 0) {
          next.add(node.id);
          collect(node.children);
        }
      }
    };
    collect(this.roots());
    this.expandedNodeIds.set(next);
  }

  collapseAll(): void {
    this.expandedNodeIds.set(new Set());
  }

  selectNode(nodeId: string | null): void {
    this.selectedNodeId.set(nodeId);
  }

  selectCoverageFile(filePath: string | null): void {
    this.selectedCoverageFilePath.set(filePath);
  }

  gutterCoverageForFile(filePath: string): readonly LineCoverageItem[] {
    return this.coverageByFile().get(filePath) ?? [];
  }

  testNodesForFile(filePath: string): readonly TestNode[] {
    const result: TestNode[] = [];
    const visit = (node: TestNode): void => {
      if ((node.kind === 'suite' || node.kind === 'test') && node.filePath === filePath) {
        result.push(node);
      }
      for (const child of node.children) {
        visit(child);
      }
    };
    for (const root of this.roots()) {
      visit(root);
    }
    return result;
  }

  private async executeRun(opts: {
    readonly scope: TestRunRequest['scope'];
    readonly framework?: TestFramework | null;
    readonly testIds?: readonly string[];
    readonly targetFiles?: readonly string[];
    readonly collectCoverage: boolean;
    readonly watch?: boolean;
  }): Promise<TestRunSummary | null> {
    this.runCounter += 1;
    const runId = `run-${this.runCounter}`;
    this.activeRunId.set(runId);
    this.isRunning.set(true);
    this.errorMessage.set(null);

    const affectedSet = opts.testIds && opts.testIds.length > 0 ? new Set(opts.testIds) : null;
    this.markNodesRunning(affectedSet, opts.framework ?? null);

    try {
      const workspaceRoot =
        this.lastWorkspaceRoot ??
        (this.api.isBrowserFake === true ? '/workspace/dev-commander' : '');
      if (!workspaceRoot && this.api.isBrowserFake !== true) {
        this.errorMessage.set('Open a project folder before running tests.');
        return null;
      }
      const resolvedFramework: TestFramework | null =
        opts.framework ??
        (this.api.isBrowserFake === true
          ? null
          : (this.detectedFrameworks()[0]?.framework ?? this.roots()[0]?.framework ?? 'vitest'));
      const request: TestRunRequest = {
        runId,
        workspaceRoot,
        framework: resolvedFramework,
        scope: opts.scope,
        targetFiles: opts.targetFiles ?? [],
        testIds: opts.testIds ?? [],
        collectCoverage: opts.collectCoverage,
        watch: opts.watch ?? false,
      };
      const execution = await this.api.runTests(request, (event) => {
        if (event.kind === 'output') {
          this.outputLog.update((prev) => [...prev.slice(-199), event.line]);
        } else if (event.kind === 'testFinished') {
          this.applyRunResults([
            {
              testId: event.testId,
              fullName: event.fullName,
              filePath: event.filePath ?? null,
              line: event.line ?? null,
              status: event.status,
              durationMs: event.durationMs,
              failure: event.failure ?? null,
              stdout: event.stdout ?? null,
              stderr: event.stderr ?? null,
            },
          ]);
        } else if (event.kind === 'coverageReady') {
          this.coverageReport.set(event.report);
        }
      });
      this.applyRunResults(execution.results);
      this.lastSummary.set(execution.summary);
      if (execution.coverage) {
        this.coverageReport.set(execution.coverage);
      }
      if (execution.outputLines.length > 0 && this.outputLog().length === 0) {
        this.outputLog.update((prev) => [...prev.slice(-100), ...execution.outputLines]);
      }

      const historyRecord: TestHistoryRecord = {
        runId,
        timestamp: new Date().toISOString(),
        framework: opts.framework ?? execution.summary.framework ?? 'vitest',
        summary: execution.summary,
        results: execution.results,
      };
      this.history.update((prev) => [...prev.slice(-19), historyRecord]);
      return execution.summary;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Test execution failed.');
      return null;
    } finally {
      this.isRunning.set(false);
      this.activeRunId.set(null);
    }
  }

  private markNodesRunning(
    testIds: ReadonlySet<string> | null,
    framework: TestFramework | null,
  ): void {
    const update = (node: TestNode): TestNode => {
      if (node.kind === 'test') {
        const matchesFw = framework === null || node.framework === framework;
        const matchesId = testIds === null || testIds.has(node.id);
        return matchesFw && matchesId ? { ...node, status: 'running' } : node;
      }
      const children = node.children.map(update);
      return { ...node, children, status: this.aggregateStatus(children, node.status) };
    };
    this.roots.update((prev) => prev.map(update));
  }

  private applyRunResults(results: readonly TestCaseResult[]): void {
    const byId = new Map<string, TestCaseResult>();
    const byFullName = new Map<string, TestCaseResult[]>();
    const normalizeName = (raw: string): string => raw.trim().replace(/\s+/g, ' ');
    const normalizePath = (raw?: string | null): string =>
      (raw ?? '').replace(/\\/g, '/').replace(/^\/+/, '');

    for (const res of results) {
      byId.set(res.testId, res);
      const normName = normalizeName(res.fullName);
      const bucket = byFullName.get(normName);
      if (bucket) {
        bucket.push(res);
      } else {
        byFullName.set(normName, [res]);
      }
    }

    const matchResult = (node: TestNode): TestCaseResult | undefined => {
      const exact = byId.get(node.id);
      if (exact) {
        return exact;
      }
      const candidates = byFullName.get(normalizeName(node.fullName));
      if (!candidates || candidates.length === 0) {
        return undefined;
      }
      if (candidates.length === 1 || !node.filePath) {
        return candidates[0];
      }
      const nodeRel = normalizePath(node.filePath);
      return (
        candidates.find((c) => {
          const candPath = normalizePath(c.filePath);
          return candPath === nodeRel || candPath.endsWith(`/${nodeRel}`);
        }) ?? candidates[0]
      );
    };

    const update = (node: TestNode): TestNode => {
      if (node.kind === 'test') {
        const res = matchResult(node);
        if (!res) {
          return node;
        }
        return {
          ...node,
          status: res.status,
          durationMs: res.durationMs,
          failure: res.failure ?? null,
        };
      }
      const children = (node.children ?? []).map(update);
      const totalDuration = children.reduce((acc, c) => acc + (c.durationMs ?? 0), 0);
      return {
        ...node,
        children,
        durationMs: totalDuration,
        status: this.aggregateStatus(children, node.status),
      };
    };
    this.roots.update((prev) => prev.map(update));
  }

  private aggregateStatus(children: readonly TestNode[], fallback: TestStatus): TestStatus {
    if (children.length === 0) {
      return fallback;
    }
    if (children.some((c) => c.status === 'running')) {
      return 'running';
    }
    if (children.some((c) => c.status === 'failed' || c.status === 'error')) {
      return 'failed';
    }
    if (children.every((c) => c.status === 'skipped')) {
      return 'skipped';
    }
    if (children.some((c) => c.status === 'passed')) {
      return 'passed';
    }
    return 'pending';
  }

  private matchesTestFilter(
    node: TestNode,
    status: TestStatusFilter,
    query: string,
    slowMs: number,
  ): boolean {
    if (status === 'failed' && node.status !== 'failed' && node.status !== 'error') {
      return false;
    }
    if (status === 'skipped' && node.status !== 'skipped') {
      return false;
    }
    if (status === 'slow' && (node.durationMs ?? 0) < slowMs) {
      return false;
    }
    if (query) {
      const hay = `${node.label} ${node.fullName} ${node.filePath ?? ''}`.toLowerCase();
      if (!hay.includes(query)) {
        return false;
      }
    }
    return true;
  }

  private findNodeById(nodes: readonly TestNode[], id: string): TestNode | null {
    for (const node of nodes) {
      if (node.id === id) {
        return node;
      }
      const nested = this.findNodeById(node.children, id);
      if (nested) {
        return nested;
      }
    }
    return null;
  }
}
