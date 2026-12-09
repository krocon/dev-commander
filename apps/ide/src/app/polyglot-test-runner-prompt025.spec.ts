import { TestBed } from '@angular/core/testing';
import {
  AGENT_SESSIONS_BACKEND_API,
  AgentSessionsBackendApi,
  CoverageReport,
  LiveTestingPlan,
  ManagedAgentSession,
  TEST_BACKEND_API,
  TestBackendApi,
  TestDiscoveryResult,
  TestNode,
  TestRunExecutionResult,
  TestRunRequest,
  TestRunnerDescriptor,
} from '@dev-commander/ide-workbench/tokens';
import { TestExplorerComponent } from '@dev-commander/ide-workbench/testing';
import {
  TestRunnerService,
  buildFixFailedTestPrompt,
  formatTestFrameworkLabel,
  frameworkSupportsDebug,
  frameworkSupportsWatch,
} from '@dev-commander/ide-workbench/testing-service';
import { AgentSessionsPanelComponent } from '@dev-commander/ide-workbench/ai-agent';
import { formatGateTestFailurePreview } from '@dev-commander/ide-workbench/ai-agent-service';
import {
  buildRenderedLines,
  detectRunnableTestName,
  EditorTestGutterMarker,
  ViewportFrame,
} from '@dev-commander/super-editor';
import { LazyWorkbenchServices } from './workbench/services/lazy-workbench-services';

function emptyCoverageReport(): CoverageReport {
  return {
    format: 'coveragePyJson',
    files: [],
    summaryRows: [],
    totalLines: 0,
    coveredLines: 0,
    totalBranches: 0,
    coveredBranches: 0,
    totalFunctions: 0,
    coveredFunctions: 0,
    linePct: 0,
    branchPct: 0,
    functionPct: 0,
  };
}

function makePytestDiscovery(workspaceRoot = '/ws/py-demo'): TestDiscoveryResult {
  const testAdd: TestNode = {
    id: 'pytest:tests/test_calc.py::test_add',
    label: 'test_add',
    fullName: 'tests/test_calc.py::test_add',
    kind: 'test',
    framework: 'pytest',
    filePath: 'tests/test_calc.py',
    line: 4,
    column: 1,
    status: 'pending',
    tags: [],
    children: [],
  };
  const testSub: TestNode = {
    id: 'pytest:tests/test_calc.py::test_sub',
    label: 'test_sub',
    fullName: 'tests/test_calc.py::test_sub',
    kind: 'test',
    framework: 'pytest',
    filePath: 'tests/test_calc.py',
    line: 7,
    column: 1,
    status: 'failed',
    tags: [],
    failure: {
      message: 'assert 4 == 5',
      diff: { expected: '5', actual: '4', operator: '==' },
      stackFrames: [
        {
          functionName: 'test_sub',
          filePath: 'tests/test_calc.py',
          line: 8,
          column: 5,
          raw: 'tests/test_calc.py:8: AssertionError',
        },
      ],
      line: 8,
    },
    children: [],
  };
  return {
    workspaceRoot,
    frameworks: [{ framework: 'pytest', configPath: 'pytest.ini', rootDir: '' }],
    roots: [
      {
        id: 'pkg:pytest',
        label: 'py-demo',
        fullName: 'py-demo',
        kind: 'package',
        framework: 'pytest',
        status: 'failed',
        tags: [],
        children: [
          {
            id: 'file:tests/test_calc.py',
            label: 'test_calc.py',
            fullName: 'tests/test_calc.py',
            kind: 'file',
            framework: 'pytest',
            filePath: 'tests/test_calc.py',
            line: 1,
            column: 1,
            status: 'failed',
            tags: [],
            children: [testAdd, testSub],
          },
        ],
      },
    ],
    totalFiles: 1,
    totalSuites: 0,
    totalTests: 2,
  };
}

describe('Prompt 025: Polyglot Test Runner, Gutter Play/Status, Coverage & Agent Loop', () => {
  it('formats labels and watch capabilities for all 13 built-in runners', () => {
    expect(formatTestFrameworkLabel('pytest')).toBe('pytest');
    expect(formatTestFrameworkLabel('unittest')).toBe('Python unittest');
    expect(formatTestFrameworkLabel('junitMaven')).toBe('JUnit 5 (Maven)');
    expect(formatTestFrameworkLabel('junitGradle')).toBe('JUnit 5 (Gradle)');
    expect(formatTestFrameworkLabel('goTest')).toBe('Go Test');
    expect(formatTestFrameworkLabel('dotnet')).toBe('.NET Test');
    expect(formatTestFrameworkLabel('phpunit')).toBe('PHPUnit');

    const descriptors: TestRunnerDescriptor[] = [
      {
        id: 'pytest',
        displayName: 'pytest',
        language: 'python',
        framework: 'pytest',
        configMarkers: ['pytest.ini'],
        filePatterns: ['test_*.py'],
        supportsWatch: false,
        supportsCoverage: true,
        supportsDebug: true,
        supportsSingleTest: true,
        supportsFailedOnly: true,
        outputFormat: 'junitXml',
        coverageFormats: ['coveragePyJson'],
        source: 'builtIn',
      },
      {
        id: 'junitGradle',
        displayName: 'JUnit 5 (Gradle)',
        language: 'java',
        framework: 'junitGradle',
        configMarkers: ['build.gradle'],
        filePatterns: ['*Test.java'],
        supportsWatch: true,
        supportsCoverage: true,
        supportsDebug: true,
        supportsSingleTest: true,
        supportsFailedOnly: true,
        outputFormat: 'junitXml',
        coverageFormats: ['jacocoXml'],
        source: 'builtIn',
      },
    ];
    expect(frameworkSupportsWatch('pytest', descriptors)).toBe(false);
    expect(frameworkSupportsWatch('junitGradle', descriptors)).toBe(true);
    expect(frameworkSupportsWatch('goTest', [])).toBe(false);
    expect(frameworkSupportsWatch('vitest', [])).toBe(true);
  });

  it('passes testNamePattern on single-test runs, normalizes coverage/test paths, and runs dc-arch affected tests', async () => {
    const capturedRequests: TestRunRequest[] = [];
    const coverageReport: CoverageReport = {
      format: 'coveragePyJson',
      files: [
        {
          filePath: 'pkg/calc.py',
          lines: [
            { line: 1, hits: 1, status: 'covered', branchesTotal: 0, branchesCovered: 0 },
            { line: 4, hits: 0, status: 'uncovered', branchesTotal: 0, branchesCovered: 0 },
          ],
          branches: [],
          linesTotal: 2,
          linesCovered: 1,
          linesPartial: 0,
          branchesTotal: 0,
          branchesCovered: 0,
          functionsTotal: 0,
          functionsCovered: 0,
          linePct: 50,
          branchPct: 100,
          functionPct: 100,
          uncoveredLines: [4],
        },
      ],
      summaryRows: [
        {
          filePath: 'pkg/calc.py',
          linesCovered: 1,
          linesTotal: 2,
          linePct: 50,
          branchesCovered: 0,
          branchesTotal: 0,
          branchPct: 100,
          functionsCovered: 0,
          functionsTotal: 0,
          functionPct: 100,
          uncoveredLines: [4],
          firstUncoveredLine: 4,
        },
      ],
      totalLines: 2,
      coveredLines: 1,
      totalBranches: 0,
      coveredBranches: 0,
      totalFunctions: 0,
      coveredFunctions: 0,
      linePct: 50,
      branchPct: 100,
      functionPct: 100,
    };

    const fakeApi: TestBackendApi = {
      isBrowserFake: false,
      discoverTests: async () => makePytestDiscovery('/ws/py-demo'),
      runTests: async (req): Promise<TestRunExecutionResult> => {
        capturedRequests.push(req);
        return {
          summary: {
            runId: req.runId,
            framework: req.framework ?? 'pytest',
            total: 1,
            passed: 1,
            failed: 0,
            skipped: 0,
            errors: 0,
            durationMs: 12,
            cancelled: false,
          },
          results: [
            {
              // Simulate JUnit XML id differing from static pytest id to test fallback matcher!
              testId: 'junit:tests.test_calc::test_add',
              fullName: 'tests.test_calc::test_add',
              filePath: 'tests/test_calc.py',
              line: 4,
              status: 'passed',
              durationMs: 12,
            },
          ],
          coverage: coverageReport,
          outputLines: [],
        };
      },
      cancelRun: async () => true,
      loadCoverage: async () => coverageReport,
      planAffectedTests: async (changed): Promise<LiveTestingPlan> => ({
        changedFiles: changed,
        affectedFiles: ['tests/test_calc.py'],
        affectedTestIds: [
          'pytest:tests/test_calc.py::test_add',
          'pytest:tests/test_calc.py::test_sub',
        ],
        targets: [
          {
            testFile: 'tests/test_calc.py',
            framework: 'pytest',
            testIds: ['pytest:tests/test_calc.py::test_add'],
            reason: 'archImportGraph',
            triggeredBy: changed,
          },
        ],
        frameworks: ['pytest'],
        fullRerunRequired: false,
        debounceMs: 200,
      }),
    };

    TestBed.configureTestingModule({
      providers: [{ provide: TEST_BACKEND_API, useValue: fakeApi }],
    });
    const svc = TestBed.inject(TestRunnerService);
    await svc.initialize('/ws/py-demo');

    // 1. Coverage & test-node path normalization works for absolute editor paths!
    expect(svc.gutterCoverageForFile('/ws/py-demo/pkg/calc.py')).toHaveLength(2);
    expect(svc.testNodesForFile('/ws/py-demo/tests/test_calc.py')).toHaveLength(2);

    // 2. Single-test run passes testNamePattern + targetFiles and reconciles JUnit XML result ID
    await svc.runNode('pytest:tests/test_calc.py::test_add');
    expect(capturedRequests[0]?.scope).toBe('singleTest');
    expect(capturedRequests[0]?.framework).toBe('pytest');
    expect(capturedRequests[0]?.testNamePattern).toBe('tests/test_calc.py::test_add');
    expect(capturedRequests[0]?.targetFiles).toEqual(['tests/test_calc.py']);
    const updatedAdd = svc.allLeafTests().find((t) => t.label === 'test_add');
    expect(updatedAdd?.status).toBe('passed');

    // 3. Run Failed passes failedOnly + targetFiles + framework
    await svc.runFailed();
    expect(capturedRequests[1]?.scope).toBe('failedOnly');
    expect(capturedRequests[1]?.framework).toBe('pytest');
    expect(capturedRequests[1]?.targetFiles).toEqual(['tests/test_calc.py']);

    // 4. Explicit Run Affected Tests runs even when Live Unit Testing is OFF
    expect(svc.liveTestingEnabled()).toBe(false);
    await svc.runAffectedForFiles(['pkg/calc.py']);
    expect(capturedRequests[2]?.scope).toBe('affected');
    expect(capturedRequests[2]?.targetFiles).toEqual(['tests/test_calc.py']);
  });

  it('detects runnable test lines across Python, Go, Java, PHP, Rust, JS/TS and merges gutter test markers', () => {
    expect(detectRunnableTestName('def test_calculate():')).toBe('test_calculate');
    expect(detectRunnableTestName('class TestCalculator:')).toBe('TestCalculator');
    expect(detectRunnableTestName('func TestMath(t *testing.T) {')).toBe('TestMath');
    expect(detectRunnableTestName('func BenchmarkMath(b *testing.B) {')).toBe('BenchmarkMath');
    expect(detectRunnableTestName('    public void testAdd() {')).toBe('testAdd');
    expect(detectRunnableTestName('    public function testSub(): void {')).toBe('testSub');
    expect(detectRunnableTestName('fn test_rope_edit() {')).toBe('test_rope_edit');
    expect(detectRunnableTestName("  it('handles edge cases', () => {")).toBe('handles edge cases');

    const frame: ViewportFrame = {
      language: 'python',
      firstLine: 1,
      totalLines: 2,
      firstCol: 0,
      lines: [
        { lineNumber: 1, text: 'def test_add():', displayWidth: 15 },
        { lineNumber: 2, text: '    assert 2 + 3 == 5', displayWidth: 21 },
      ],
      spans: [[], []],
      decorations: [],
      colors: [],
      caret: { line: 1, column: 1 },
      carets: [],
      dirty: false,
      readOnly: false,
      encoding: 'utf8',
      lineEnding: 'lf',
      indentStyle: { useTabs: false, size: 4 },
      tabSize: 4,
      totalBytes: 38,
    };
    const markers: EditorTestGutterMarker[] = [
      {
        lineNumber: 1,
        testId: 'pytest:tests/test_calc.py::test_add',
        testName: 'test_add',
        fullName: 'tests/test_calc.py::test_add',
        framework: 'pytest',
        status: 'passed',
      },
    ];
    const rendered = buildRenderedLines(frame, {
      lineNumberMode: 'absolute',
      bracketColorization: false,
      foldRanges: [],
      collapsedStarts: new Set(),
      gitHunks: [],
      breakpoints: [],
      coverageLines: [],
      testMarkers: markers,
      blameAnnotations: [],
      inlineDebugValues: [],
      inlineDiagnostics: [],
      remotePresences: [],
      activeDebugLine: null,
      codeLenses: [],
      inlayHints: [],
      showInlayHints: false,
      showCodeLens: false,
      showInlineBlame: false,
      showWhitespace: false,
      wordWrap: false,
      wrapCols: 120,
      charWidthPx: 8,
      lineHeightPx: 20,
      spellIssues: [],
    });
    expect(rendered[0]?.runnableTest).toBe('test_add');
    expect(rendered[0]?.testMarker?.status).toBe('passed');
    expect(rendered[1]?.testMarker).toBeNull();
  });

  it('builds structured Agent fix prompts with diff, truncated stacktrace, and dc-arch affected tests, and formats gate previews', () => {
    const failedNode = makePytestDiscovery().roots[0]!.children[0]!.children[1]!;
    const prompt = buildFixFailedTestPrompt(failedNode, ['tests/test_calc.py']);
    expect(prompt).toContain('Expected: 5');
    expect(prompt).toContain('Actual: 4');
    expect(prompt).toContain('tests/test_calc.py:8');
    expect(prompt).toContain('"affected": true');
    expect(prompt).toContain('dc-arch');

    const preview = formatGateTestFailurePreview({
      kind: 'tests',
      enabled: true,
      status: 'failed',
      durationMs: 42,
      summary: 'pytest: 1 passed, 1 failed (total 2)',
      outputTail: '',
      ranAtMs: 123456,
      testReport: {
        runId: 'gate-1',
        framework: 'pytest',
        scope: 'all',
        passed: false,
        summary: {
          runId: 'gate-1',
          framework: 'pytest',
          total: 2,
          passed: 1,
          failed: 1,
          skipped: 0,
          errors: 0,
          durationMs: 42,
          cancelled: false,
        },
        affectedFiles: ['tests/test_calc.py'],
        failures: [
          {
            testId: 'pytest:tests/test_calc.py::test_sub',
            name: 'tests/test_calc.py::test_sub',
            filePath: 'tests/test_calc.py',
            line: 8,
            status: 'failed',
            durationMs: 10,
            message: 'assert 4 == 5',
            diff: { expected: '5', actual: '4', operator: '==' },
            stackTrace: [],
            stackTraceTruncated: false,
            omittedFrames: 0,
          },
        ],
        omittedFailures: 0,
      },
    });
    expect(preview).toContain('tests/test_calc.py::test_sub');
    expect(preview).toContain('[expected=5, actual=4]');

    // [Hoch-1] Passing Tests-Gate with omitted `failures` key must NOT throw TypeError!
    const passingPreviewOmitted = formatGateTestFailurePreview({
      kind: 'tests',
      enabled: true,
      status: 'passed',
      durationMs: 12,
      summary: 'vitest: 2 passed, 0 failed (total 2)',
      outputTail: '',
      ranAtMs: 123456,
      testReport: {
        runId: 'gate-pass',
        framework: 'vitest',
        scope: 'all',
        passed: true,
        summary: {
          runId: 'gate-pass',
          framework: 'vitest',
          total: 2,
          passed: 2,
          failed: 0,
          skipped: 0,
          errors: 0,
          durationMs: 12,
          cancelled: false,
        },
        omittedFailures: 0,
      } as unknown as NonNullable<Parameters<typeof formatGateTestFailurePreview>[0]['testReport']>,
    });
    expect(passingPreviewOmitted).toBeNull();
  });

  it('[Hoch-1] renders AgentSessionsPanel Tests/Lint/Build gate pills without TypeError when passing testReport omits failures', async () => {
    const passingSession: ManagedAgentSession = {
      id: 'sess-pass-1',
      title: 'Passing Gate Session',
      initialPrompt: 'Fix math',
      workspaceRoot: '/ws/demo',
      effectiveRoot: '/ws/demo-wt',
      agentKind: 'builtIn',
      agentId: 'builtIn',
      agentLabel: 'Built-in Agent',
      isolation: 'worktree',
      worktreeBasePolicy: 'cleanHead',
      branchName: 'agent/passing-gate',
      worktreePath: '/ws/demo-wt',
      status: 'completed',
      mode: 'execute',
      approvalPolicy: 'ask',
      budgetConfig: {
        maxTokens: 100_000,
        maxCostUsd: 2,
      },
      gateConfig: {
        runTests: true,
        runLint: true,
        runBuild: true,
      },
      createdAtMs: 1000,
      updatedAtMs: 2000,
      durationMs: 1000,
      usedTokens: 500,
      usedCostUsd: 0,
      costKnown: false,
      archived: false,
      changedFilesCount: 1,
      additions: 3,
      deletions: 1,
      transcript: [],
      copiedIgnoredFiles: [],
      gates: {
        allEnabledPassed: true,
        tests: {
          kind: 'tests',
          enabled: true,
          status: 'passed',
          durationMs: 25,
          summary: 'vitest: 2 passed, 0 failed',
          outputTail: '',
          ranAtMs: 2000,
          testReport: {
            runId: 'gate-ok',
            framework: 'vitest',
            scope: 'all',
            passed: true,
            summary: {
              runId: 'gate-ok',
              framework: 'vitest',
              total: 2,
              passed: 2,
              failed: 0,
              skipped: 0,
              errors: 0,
              durationMs: 25,
              cancelled: false,
            },
            omittedFailures: 0,
          } as unknown as NonNullable<ManagedAgentSession['gates']['tests']['testReport']>,
        },
        lint: {
          kind: 'lint',
          enabled: true,
          status: 'passed',
          durationMs: 12,
          summary: 'Lint passed',
          outputTail: '',
          ranAtMs: 2012,
        },
        build: {
          kind: 'build',
          enabled: true,
          status: 'passed',
          durationMs: 40,
          summary: 'Build passed',
          outputTail: '',
          ranAtMs: 2052,
        },
      },
    };

    const fakeSettings = {
      maxConcurrentSessions: 4,
      globalBudgetUsd: 10,
      globalBudgetTokens: 1_000_000,
      worktreeBaseDir: null,
      defaultIsolation: 'worktree' as const,
      defaultWorktreeBasePolicy: 'cleanHead' as const,
      setupCommand: null,
      copyIgnoredFiles: [],
      defaultGates: {
        runTests: true,
        runLint: true,
        runBuild: true,
      },
    };

    const emptyReviewDiff = {
      sessionId: passingSession.id,
      effectiveRoot: '/ws/demo-wt',
      branchName: 'agent/passing-gate',
      baseCommit: 'HEAD',
      files: [],
      totalAdditions: 0,
      totalDeletions: 0,
    };

    const fakeSessionsBackend: AgentSessionsBackendApi = {
      getSettings: async () => fakeSettings,
      saveSettings: async (s) => s,
      listSessions: async () => [passingSession],
      getSession: async () => passingSession,
      subscribeEvents: async () => undefined,
      createAndStart: async () => passingSession,
      startMultiAgent: async () => [passingSession],
      sendPrompt: async () => passingSession,
      stopSession: async () => passingSession,
      resumeSession: async () => passingSession,
      duplicateSession: async () => passingSession,
      archiveSession: async () => passingSession,
      deleteWorktree: async () => ({
        removed: true,
        requiresForce: false,
        unmergedCommits: 0,
        dirtyFiles: 0,
        branchDeleted: true,
        worktreePath: '/ws/demo-wt',
        message: 'ok',
      }),
      getReviewDiff: async () => emptyReviewDiff,
      applyReviewDecision: async () => emptyReviewDiff,
      sendInlineComment: async () => passingSession,
      runGates: async () => passingSession.gates,
      integrate: async () => ({
        integrated: true,
        strategy: 'merge',
        hasConflicts: false,
        conflictingFiles: [],
        commitHash: null,
        output: 'ok',
      }),
      createPullRequest: async () => ({
        provider: 'gitHub',
        url: 'https://example.invalid/pr/1',
        headBranch: 'agent/passing-gate',
        baseBranch: 'main',
        output: 'ok',
      }),
    };

    TestBed.configureTestingModule({
      imports: [AgentSessionsPanelComponent],
      providers: [{ provide: AGENT_SESSIONS_BACKEND_API, useValue: fakeSessionsBackend }],
    });

    const fixture = TestBed.createComponent(AgentSessionsPanelComponent);
    fixture.componentRef.setInput('workspaceRoot', '/ws/demo');
    fixture.detectChanges();
    await fixture.whenStable();

    const comp = fixture.componentInstance;
    await comp.sessionsSvc.selectSession(passingSession.id);
    comp.switchSubView('review');
    fixture.detectChanges();
    await fixture.whenStable();

    const gateBox = fixture.nativeElement.querySelector(
      '#dc-as-gate-results',
    ) as HTMLElement | null;
    expect(gateBox).not.toBeNull();
    const txt = gateBox?.textContent ?? '';
    expect(txt).toContain('Tests:');
    expect(txt).toContain('Lint:');
    expect(txt).toContain('Build:');
  });

  it('[Mittel-1] propagates workspaceRoot lazily and auto-discovers on gutter Run Test & Run Affected before Test Explorer opens', async () => {
    const discoveredRoots: string[] = [];
    const executedRequests: TestRunRequest[] = [];
    const fakeBackend: TestBackendApi = {
      isBrowserFake: false,
      discoverTests: async (ws) => {
        discoveredRoots.push(ws ?? '');
        return makePytestDiscovery(ws ?? '/ws/py-lazy');
      },
      runTests: async (req) => {
        executedRequests.push(req);
        return {
          summary: {
            runId: req.runId,
            framework: req.framework ?? 'pytest',
            total: 1,
            passed: 1,
            failed: 0,
            skipped: 0,
            errors: 0,
            durationMs: 5,
            cancelled: false,
          },
          results: [],
          outputLines: [],
        };
      },
      cancelRun: async () => true,
      loadCoverage: async () => emptyCoverageReport(),
      planAffectedTests: async (changed): Promise<LiveTestingPlan> => ({
        changedFiles: changed,
        affectedFiles: ['tests/test_calc.py'],
        affectedTestIds: ['pytest:tests/test_calc.py::test_add'],
        targets: [],
        frameworks: ['pytest'],
        fullRerunRequired: false,
        debounceMs: 200,
      }),
    };

    TestBed.configureTestingModule({
      providers: [{ provide: TEST_BACKEND_API, useValue: fakeBackend }],
    });

    const lazy = TestBed.inject(LazyWorkbenchServices);
    // Test Explorer was NEVER opened; set workspace root on the lazy facade first.
    lazy.testRunnerService.setWorkspaceRoot('/ws/py-lazy');

    // 1. Gutter Run Test triggers lazy load -> workspaceRoot propagation -> auto-discover -> pytest run!
    await lazy.testRunnerService.runTestAtLocation('/ws/py-lazy/tests/test_calc.py', 'test_add');
    expect(discoveredRoots).toEqual(['/ws/py-lazy']);
    expect(executedRequests[0]?.workspaceRoot).toBe('/ws/py-lazy');
    expect(executedRequests[0]?.framework).toBe('pytest');
    expect(executedRequests[0]?.testNamePattern).toBe('tests/test_calc.py::test_add');

    // 2. Live notifyFilesChanged uses runner framework and honest `watch: false` for pytest!
    const svc = TestBed.inject(TestRunnerService);
    svc.toggleLiveTesting(true);
    await svc.notifyFilesChanged(['pkg/calc.py']);
    expect(executedRequests[1]?.framework).toBe('pytest');
    expect(executedRequests[1]?.watch).toBe(false);

    // 3. Fresh lazy TestBed: `dc-arch` Run Affected Tests before Test Explorer was ever opened!
    TestBed.resetTestingModule();
    discoveredRoots.length = 0;
    executedRequests.length = 0;
    TestBed.configureTestingModule({
      providers: [{ provide: TEST_BACKEND_API, useValue: fakeBackend }],
    });
    const lazyArch = TestBed.inject(LazyWorkbenchServices);
    lazyArch.testRunnerService.setWorkspaceRoot('/ws/py-arch');
    await lazyArch.testRunnerService.runAffectedForFiles(['pkg/calc.py']);
    expect(discoveredRoots).toEqual(['/ws/py-arch']);
    expect(executedRequests[0]?.workspaceRoot).toBe('/ws/py-arch');
    expect(executedRequests[0]?.framework).toBe('pytest');
  });

  it('[Mittel-5] hides Debug button in Test Explorer for dotnet and phpunit while showing it for pytest and goTest', async () => {
    const multiDiscovery: TestDiscoveryResult = {
      workspaceRoot: '/ws/poly',
      frameworks: [
        { framework: 'pytest', configPath: 'pytest.ini', rootDir: '' },
        { framework: 'goTest', configPath: 'go.mod', rootDir: '' },
        { framework: 'dotnet', configPath: 'App.Tests.csproj', rootDir: '' },
        { framework: 'phpunit', configPath: 'phpunit.xml', rootDir: '' },
      ],
      roots: [
        {
          id: 'pkg:poly',
          label: 'poly',
          fullName: 'poly',
          kind: 'package',
          framework: 'pytest',
          status: 'pending',
          tags: [],
          children: [
            {
              id: 'pytest:tests/test_a.py::test_py_ok',
              label: 'test_py_ok',
              fullName: 'tests/test_a.py::test_py_ok',
              kind: 'test',
              framework: 'pytest',
              filePath: 'tests/test_a.py',
              line: 2,
              status: 'pending',
              tags: [],
              children: [],
            },
            {
              id: 'go:calc:TestGoOk',
              label: 'TestGoOk',
              fullName: 'TestGoOk',
              kind: 'test',
              framework: 'goTest',
              filePath: 'calc/calc_test.go',
              line: 5,
              status: 'pending',
              tags: [],
              children: [],
            },
            {
              id: 'dotnet:CalcTests.TestCs',
              label: 'TestCs',
              fullName: 'CalcTests.TestCs',
              kind: 'test',
              framework: 'dotnet',
              filePath: 'Tests/CalcTests.cs',
              line: 9,
              status: 'pending',
              tags: [],
              children: [],
            },
            {
              id: 'phpunit:CalcTest::testPhp',
              label: 'testPhp',
              fullName: 'CalcTest::testPhp',
              kind: 'test',
              framework: 'phpunit',
              filePath: 'tests/CalcTest.php',
              line: 12,
              status: 'pending',
              tags: [],
              children: [],
            },
          ],
        },
      ],
      totalFiles: 4,
      totalSuites: 0,
      totalTests: 4,
    };

    const fakeBackend: TestBackendApi = {
      isBrowserFake: false,
      discoverTests: async () => multiDiscovery,
      runTests: async (req) => ({
        summary: {
          runId: req.runId,
          framework: req.framework ?? 'pytest',
          total: 0,
          passed: 0,
          failed: 0,
          skipped: 0,
          errors: 0,
          durationMs: 0,
          cancelled: false,
        },
        results: [],
        outputLines: [],
      }),
      cancelRun: async () => true,
      loadCoverage: async () => emptyCoverageReport(),
      planAffectedTests: async () => ({
        changedFiles: [],
        affectedFiles: [],
        affectedTestIds: [],
        targets: [],
        frameworks: [],
        fullRerunRequired: false,
        debounceMs: 200,
      }),
    };

    expect(frameworkSupportsDebug('pytest', [])).toBe(true);
    expect(frameworkSupportsDebug('goTest', [])).toBe(true);
    expect(frameworkSupportsDebug('dotnet', [])).toBe(false);
    expect(frameworkSupportsDebug('phpunit', [])).toBe(false);

    TestBed.configureTestingModule({
      imports: [TestExplorerComponent],
      providers: [{ provide: TEST_BACKEND_API, useValue: fakeBackend }],
    });

    const fixture = TestBed.createComponent(TestExplorerComponent);
    fixture.componentRef.setInput('workspaceRoot', '/ws/poly');
    fixture.detectChanges();
    await fixture.whenStable();
    const svc = TestBed.inject(TestRunnerService);
    svc.expandAll();
    fixture.detectChanges();
    await fixture.whenStable();

    const host = fixture.nativeElement as HTMLElement;
    expect(host.querySelector('button[aria-label="Debug test_py_ok"]')).not.toBeNull();
    expect(host.querySelector('button[aria-label="Debug TestGoOk"]')).not.toBeNull();
    expect(host.querySelector('button[aria-label="Debug TestCs"]')).toBeNull();
    expect(host.querySelector('button[aria-label="Debug testPhp"]')).toBeNull();
  });
});
