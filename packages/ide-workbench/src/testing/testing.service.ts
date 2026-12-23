import { Injectable, computed, inject, signal } from '@angular/core';
import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { BrowserTestBackendFake } from './testing-browser-fake';
import { createInitialDemoHistory } from './testing-demo.fixtures';
import {
  CoverageReport,
  CoverageSummaryRow,
  DetectedTestFramework,
  FlakyTestEntry,
  LineCoverageItem,
  LiveTestingPlan,
  TEST_BACKEND_API,
  TestBackendApi,
  TestCaseResult,
  TestFramework,
  TestHistoryRecord,
  TestNode,
  TestRunRequest,
  TestRunSummary,
  TestRunnerDescriptor,
  TestStatus,
  TestStatusFilter,
} from './testing.models';
import {
  buildFixFailedTestPrompt,
  collectLeafTests,
  computeFlakyEntries,
  deriveNodeRunPattern,
  formatTestDuration,
  formatTestFrameworkLabel,
  formatUncoveredLinesSummary,
  frameworkSupportsDebug,
  frameworkSupportsWatch,
  matchTestCaseResult,
  normalizeTestNode,
  normalizeTestPath,
  resolveCoverageForFile,
} from './testing-runners.helper';

export {
  BrowserTestBackendFake,
  buildFixFailedTestPrompt,
  collectLeafTests,
  computeFlakyEntries,
  formatTestDuration,
  formatTestFrameworkLabel,
  formatUncoveredLinesSummary,
  frameworkSupportsDebug,
  frameworkSupportsWatch,
  normalizeTestNode,
  normalizeTestPath,
};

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

@Injectable({ providedIn: 'root' })
export class TestRunnerService {
  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('testRunner', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }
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
  readonly registeredRunners = signal<readonly TestRunnerDescriptor[]>([]);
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

  readonly activeFramework = computed<TestFramework | null>(() => {
    const filter = this.frameworkFilter();
    if (filter !== 'all') {
      return filter;
    }
    return this.detectedFrameworks()[0]?.framework ?? this.roots()[0]?.framework ?? null;
  });

  readonly activeRunnerSupportsWatch = computed<boolean>(() =>
    frameworkSupportsWatch(this.activeFramework(), this.registeredRunners()),
  );

  runnerSupportsDebug(framework: TestFramework, runnerId?: string | null): boolean {
    return frameworkSupportsDebug(framework, this.registeredRunners(), runnerId);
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
    await Promise.all([
      this.loadRegisteredRunners(),
      this.discover(normalized),
      this.refreshCoverage(),
    ]);
    if (this.lastWorkspaceRoot === normalized) {
      this.initialized = true;
    }
  }

  async loadRegisteredRunners(): Promise<void> {
    if (!this.api.listRunners) {
      return;
    }
    try {
      this.registeredRunners.set(await this.api.listRunners());
    } catch {
      // Keep default capability fallback if IPC is unavailable in browser fake.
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

  async runAll(collectCoverage = false, watch = false): Promise<TestRunSummary | null> {
    const selectedFramework = this.frameworkFilter();
    const fw = selectedFramework === 'all' ? null : selectedFramework;
    return this.executeRun({
      scope: 'all',
      framework: fw,
      collectCoverage,
      watch,
    });
  }

  async runFailed(): Promise<TestRunSummary | null> {
    const failedTests = this.allLeafTests().filter(
      (t) => t.status === 'failed' || t.status === 'error',
    );
    if (failedTests.length === 0) {
      return null;
    }
    const targetFiles = Array.from(
      new Set(failedTests.map((t) => t.filePath).filter((p): p is string => Boolean(p))),
    );
    const frameworks = new Set(failedTests.map((t) => t.framework));
    return this.executeRun({
      scope: 'failedOnly',
      framework: frameworks.size === 1 ? (failedTests[0]?.framework ?? null) : null,
      testIds: failedTests.map((t) => t.id),
      targetFiles,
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
      runnerId: node.runnerId ?? null,
      testIds: targetTests.map((t) => t.id),
      targetFiles: node.filePath ? [node.filePath] : [],
      testNamePattern: deriveNodeRunPattern(node),
      collectCoverage,
    });
  }

  async runTestAtLocation(
    filePath: string,
    testName: string,
    testId?: string,
    framework?: TestFramework | null,
  ): Promise<TestRunSummary | null> {
    if (this.roots().length === 0 && this.lastWorkspaceRoot) {
      await this.discover(this.lastWorkspaceRoot);
    }
    if (testId) {
      const existing = this.findNodeById(this.roots(), testId);
      if (existing) {
        return this.runNode(existing.id);
      }
    }
    const rel = normalizeTestPath(filePath, this.lastWorkspaceRoot);
    const byLoc = this.testNodesForFile(filePath).find(
      (n) => n.label === testName || n.fullName === testName || n.fullName.endsWith(testName),
    );
    if (byLoc) {
      return this.runNode(byLoc.id);
    }
    return this.executeRun({
      scope: 'singleTest',
      framework: framework ?? this.activeFramework(),
      targetFiles: rel ? [rel] : [],
      testNamePattern: testName,
      collectCoverage: false,
    });
  }

  async planAffectedForFiles(changedFiles: readonly string[]): Promise<LiveTestingPlan> {
    if (this.roots().length === 0 && this.lastWorkspaceRoot) {
      await this.discover(this.lastWorkspaceRoot);
    }
    return this.api.planAffectedTests(changedFiles, this.lastWorkspaceRoot, this.roots());
  }

  async runAffectedForFiles(changedFiles: readonly string[]): Promise<TestRunSummary | null> {
    if (changedFiles.length === 0) {
      return null;
    }
    const plan = await this.planAffectedForFiles(changedFiles);
    this.lastLivePlan.set(plan);
    if (plan.affectedTestIds.length === 0 && !plan.fullRerunRequired) {
      return null;
    }
    return this.executeRun({
      scope: plan.fullRerunRequired ? 'all' : 'affected',
      framework: plan.frameworks[0] ?? this.activeFramework(),
      testIds: plan.affectedTestIds,
      targetFiles: plan.affectedFiles,
      collectCoverage: false,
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
              framework: plan.frameworks[0] ?? this.activeFramework(),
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
      const targetFw = plan.frameworks[0] ?? this.activeFramework();
      return await this.executeRun({
        scope: plan.fullRerunRequired ? 'all' : 'affected',
        framework: targetFw,
        testIds: plan.affectedTestIds,
        targetFiles: plan.affectedFiles,
        collectCoverage: true,
        watch: frameworkSupportsWatch(targetFw, this.registeredRunners()),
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
    return resolveCoverageForFile(this.coverageByFile(), filePath, this.lastWorkspaceRoot);
  }

  testNodesForFile(filePath: string): readonly TestNode[] {
    const targetRel = normalizeTestPath(filePath, this.lastWorkspaceRoot);
    if (!targetRel) {
      return [];
    }
    const result: TestNode[] = [];
    const visit = (node: TestNode): void => {
      const nodeRel = normalizeTestPath(node.filePath, this.lastWorkspaceRoot);
      if (
        (node.kind === 'suite' || node.kind === 'test') &&
        nodeRel &&
        (nodeRel === targetRel ||
          targetRel.endsWith(`/${nodeRel}`) ||
          nodeRel.endsWith(`/${targetRel}`))
      ) {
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
    readonly runnerId?: string | null;
    readonly testIds?: readonly string[];
    readonly targetFiles?: readonly string[];
    readonly testNamePattern?: string | null;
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
        runnerId: opts.runnerId ?? null,
        scope: opts.scope,
        targetFiles: opts.targetFiles ?? [],
        testNamePattern: opts.testNamePattern ?? null,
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
    const normalizeName = (raw: string): string =>
      raw.trim().replace(/\s+/g, ' ').replace(/\(\)$/, '');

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

    const update = (node: TestNode): TestNode => {
      if (node.kind === 'test') {
        const res = matchTestCaseResult(node, byId, byFullName, results, this.lastWorkspaceRoot);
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
    if (!this.selectedNode()?.failure) {
      const firstFailed = this.allLeafTests().find((t) => Boolean(t.failure));
      if (firstFailed) {
        this.selectedNodeId.set(firstFailed.id);
      }
    }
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
