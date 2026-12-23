import {
  CoverageReport,
  DetectedTestFramework,
  LiveTestingPlan,
  TestBackendApi,
  TestCaseResult,
  TestDiscoveryResult,
  TestFramework,
  TestNode,
  TestRunExecutionResult,
  TestRunRequest,
  TestRunSummary,
  TestStatus,
} from './testing.models';
import { createDemoCoverageReport, createDemoTestTree } from './testing-demo.fixtures';
import { collectLeafTests } from './testing-runners.helper';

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
