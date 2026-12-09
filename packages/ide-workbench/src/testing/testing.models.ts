import { InjectionToken } from '@angular/core';
export type TestFramework =
  | 'vitest'
  | 'jest'
  | 'playwright'
  | 'node'
  | 'cargo'
  | 'nextest'
  | 'pytest'
  | 'unittest'
  | 'junitMaven'
  | 'junitGradle'
  | 'goTest'
  | 'dotnet'
  | 'phpunit';

export type TestRunnerSource = 'builtIn' | 'languagePack';

export type TestOutputFormat =
  | 'vitestJson'
  | 'jestJson'
  | 'playwrightJson'
  | 'nodeTap'
  | 'cargoText'
  | 'nextestText'
  | 'junitXml'
  | 'pytestText'
  | 'unittestText'
  | 'goTestJson'
  | 'dotnetTrx'
  | 'genericLine';

export interface DeclarativeRunnerCommands {
  readonly program: string;
  readonly runArgs: readonly string[];
  readonly discoverArgs: readonly string[];
  readonly singleTestArgs: readonly string[];
  readonly failedOnlyArgs: readonly string[];
  readonly watchArgs: readonly string[];
  readonly coverageArgs: readonly string[];
  readonly testFnRegex?: string | null;
}

export interface TestRunnerDescriptor {
  readonly id: string;
  readonly displayName: string;
  readonly language: string;
  readonly framework?: TestFramework | null;
  readonly configMarkers: readonly string[];
  readonly filePatterns: readonly string[];
  readonly supportsWatch: boolean;
  readonly supportsCoverage: boolean;
  readonly supportsDebug: boolean;
  readonly supportsSingleTest: boolean;
  readonly supportsFailedOnly: boolean;
  readonly debugAdapterId?: string | null;
  readonly outputFormat: TestOutputFormat;
  readonly coverageFormats: readonly CoverageFormat[];
  readonly source: TestRunnerSource;
  readonly languagePackId?: string | null;
  readonly commands?: DeclarativeRunnerCommands | null;
}

export interface StructuredTestFailure {
  readonly testId: string;
  readonly name: string;
  readonly filePath?: string | null;
  readonly line?: number | null;
  readonly status: TestStatus;
  readonly durationMs: number;
  readonly message: string;
  readonly diff?: AssertionDiff | null;
  readonly stackTrace: readonly TestStackFrame[];
  readonly stackTraceTruncated: boolean;
  readonly omittedFrames: number;
  readonly excerpt?: string | null;
}

export interface StructuredTestRunReport {
  readonly runId: string;
  readonly framework: TestFramework;
  readonly scope: TestRunScope;
  readonly passed: boolean;
  readonly summary: TestRunSummary;
  readonly affectedFiles: readonly string[];
  readonly failures: readonly StructuredTestFailure[];
  readonly omittedFailures: number;
}

export type TestNodeKind = 'workspace' | 'package' | 'file' | 'suite' | 'test';

export type TestStatus = 'pending' | 'running' | 'passed' | 'failed' | 'skipped' | 'error';

export interface TestStackFrame {
  readonly functionName?: string | null;
  readonly filePath: string;
  readonly line?: number | null;
  readonly column?: number | null;
  readonly raw: string;
}

export interface AssertionDiff {
  readonly expected: string;
  readonly actual: string;
  readonly operator?: string | null;
}

export interface TestFailureDetail {
  readonly message: string;
  readonly diff?: AssertionDiff | null;
  readonly stackFrames: readonly TestStackFrame[];
  readonly line?: number | null;
  readonly rawTrace?: string | null;
}

export interface TestNode {
  readonly id: string;
  readonly label: string;
  readonly fullName: string;
  readonly kind: TestNodeKind;
  readonly framework: TestFramework;
  readonly runnerId?: string | null;
  readonly filePath?: string | null;
  /** 1-based line number. */
  readonly line?: number | null;
  /** 1-based column number. */
  readonly column?: number | null;
  readonly status: TestStatus;
  readonly durationMs?: number | null;
  readonly tags: readonly string[];
  readonly failure?: TestFailureDetail | null;
  readonly children: readonly TestNode[];
}

export interface DetectedTestFramework {
  readonly framework: TestFramework;
  readonly runnerId?: string | null;
  readonly configPath: string;
  readonly rootDir: string;
}

export interface TestDiscoveryResult {
  readonly workspaceRoot: string;
  readonly frameworks: readonly DetectedTestFramework[];
  readonly roots: readonly TestNode[];
  readonly totalFiles: number;
  readonly totalSuites: number;
  readonly totalTests: number;
}

export type TestRunScope = 'all' | 'file' | 'suite' | 'singleTest' | 'failedOnly' | 'affected';

export interface TestRunRequest {
  readonly runId: string;
  readonly workspaceRoot: string;
  readonly framework?: TestFramework | null;
  readonly runnerId?: string | null;
  readonly scope: TestRunScope;
  readonly targetFiles?: readonly string[];
  readonly testNamePattern?: string | null;
  readonly testIds?: readonly string[];
  readonly collectCoverage: boolean;
  readonly watch: boolean;
  readonly extraArgs?: readonly string[];
}

export type TestOutputStream = 'stdout' | 'stderr';

export interface TestRunSummary {
  readonly runId: string;
  readonly framework?: TestFramework | null;
  readonly total: number;
  readonly passed: number;
  readonly failed: number;
  readonly skipped: number;
  readonly errors: number;
  readonly durationMs: number;
  readonly cancelled: boolean;
}

export interface TestCaseResult {
  readonly testId: string;
  readonly fullName: string;
  readonly filePath?: string | null;
  readonly line?: number | null;
  readonly status: TestStatus;
  readonly durationMs: number;
  readonly failure?: TestFailureDetail | null;
  readonly stdout?: string | null;
  readonly stderr?: string | null;
}

export interface TestHistoryRecord {
  readonly runId: string;
  readonly timestamp: string;
  readonly framework: TestFramework;
  readonly summary: TestRunSummary;
  readonly results: readonly TestCaseResult[];
}

export type TestStability =
  'stablePass' | 'stableFail' | 'regression' | 'fixed' | 'flaky' | 'unknown';

export interface FlakyTestEntry {
  readonly testId: string;
  readonly fullName: string;
  readonly totalRuns: number;
  readonly passCount: number;
  readonly failCount: number;
  readonly transitions: number;
  readonly flakeRate: number;
  readonly stability: TestStability;
  readonly latestStatus: TestStatus;
}

export type LineCoverageStatus = 'covered' | 'partial' | 'uncovered';

export interface LineCoverageItem {
  /** 1-based source line number. */
  readonly line: number;
  readonly hits: number;
  readonly status: LineCoverageStatus;
  readonly branchesTotal: number;
  readonly branchesCovered: number;
}

export interface BranchCoverageHit {
  readonly line: number;
  readonly block: number;
  readonly branch: number;
  readonly hits: number;
}

export interface FileCoverage {
  readonly filePath: string;
  readonly lines: readonly LineCoverageItem[];
  readonly branches: readonly BranchCoverageHit[];
  readonly linesTotal: number;
  readonly linesCovered: number;
  readonly linesPartial: number;
  readonly branchesTotal: number;
  readonly branchesCovered: number;
  readonly functionsTotal: number;
  readonly functionsCovered: number;
  readonly linePct: number;
  readonly branchPct: number;
  readonly functionPct: number;
  readonly uncoveredLines: readonly number[];
}

export interface CoverageSummaryRow {
  readonly filePath: string;
  readonly linesCovered: number;
  readonly linesTotal: number;
  readonly linePct: number;
  readonly branchesCovered: number;
  readonly branchesTotal: number;
  readonly branchPct: number;
  readonly functionsCovered: number;
  readonly functionsTotal: number;
  readonly functionPct: number;
  readonly uncoveredLines: readonly number[];
  readonly firstUncoveredLine?: number | null;
}

export type CoverageFormat =
  | 'lcov'
  | 'istanbulJson'
  | 'llvmCovJson'
  | 'coveragePyJson'
  | 'coberturaXml'
  | 'jacocoXml'
  | 'goCoverProfile';

export interface CoverageReport {
  readonly format: CoverageFormat;
  readonly files: readonly FileCoverage[];
  readonly summaryRows: readonly CoverageSummaryRow[];
  readonly totalLines: number;
  readonly coveredLines: number;
  readonly totalBranches: number;
  readonly coveredBranches: number;
  readonly totalFunctions: number;
  readonly coveredFunctions: number;
  readonly linePct: number;
  readonly branchPct: number;
  readonly functionPct: number;
}

export type ImpactReason =
  | 'testFileModified'
  | 'namingConvention'
  | 'importDependency'
  | 'archImportGraph'
  | 'rustModuleOwnership'
  | 'rustCrateMembership'
  | 'configFallback';

export interface AffectedTestTarget {
  readonly testFile: string;
  readonly framework: TestFramework;
  readonly testIds: readonly string[];
  readonly reason: ImpactReason;
  readonly triggeredBy: readonly string[];
}

export interface LiveTestingPlan {
  readonly changedFiles: readonly string[];
  readonly affectedFiles: readonly string[];
  readonly affectedTestIds: readonly string[];
  readonly targets: readonly AffectedTestTarget[];
  readonly frameworks: readonly TestFramework[];
  readonly fullRerunRequired: boolean;
  readonly debounceMs: number;
}

export type TestStatusFilter = 'all' | 'failed' | 'skipped' | 'slow';

export type TestExplorerTabId = 'tests' | 'coverage';

export interface TestLocationEvent {
  readonly filePath: string;
  readonly line: number;
  readonly column?: number;
  readonly label?: string;
}

export interface TestDiffRequestEvent {
  readonly testId: string;
  readonly testName: string;
  readonly filePath?: string | null;
  readonly line?: number | null;
  readonly expected: string;
  readonly actual: string;
  readonly operator?: string | null;
  readonly expectedTitle: string;
  readonly actualTitle: string;
}

export interface TestRunExecutionResult {
  readonly summary: TestRunSummary;
  readonly results: readonly TestCaseResult[];
  readonly coverage?: CoverageReport | null;
  readonly outputLines: readonly string[];
}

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
  listRunners?(): Promise<readonly TestRunnerDescriptor[]>;
  startLiveWatch?(
    workspaceRoot: string,
    onPlan: (plan: LiveTestingPlan) => void,
    debounceMs?: number,
  ): Promise<boolean>;
  stopLiveWatch?(): Promise<void>;
}

export const TEST_BACKEND_API = new InjectionToken<TestBackendApi>('DC_TEST_BACKEND_API');
