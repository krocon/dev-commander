import type { TestRunRequest as RustTestRunRequest } from '@dev-commander/tauri-adapters/ipc-types';
import { BrowserTestBackendFake } from '@dev-commander/ide-workbench/testing-service';
import {
  CoverageReport,
  LiveTestingPlan,
  TestBackendApi,
  TestDiscoveryResult,
  TestNode,
  TestRunExecutionResult,
  TestRunRequest,
  TestRunStreamEvent,
  TestRunnerDescriptor,
} from '@dev-commander/ide-workbench/tokens';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';

const EMPTY_COVERAGE_REPORT: CoverageReport = {
  format: 'lcov',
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

/**
 * Direct Tauri IPC implementation of `TestBackendApi` backed by Rust `crates/dc-test`
 * (real Vitest/Jest/Playwright/Node/Cargo/Nextest process-group execution, live streaming
 * `Channel<TestRunEvent>`, `notify` Live Unit Testing watcher, and workspace coverage discovery).
 * Never extends `BrowserTestBackendFake`.
 */
function normalizeDiscoveredTestNode(node: TestNode): TestNode {
  const rawChildren = Array.isArray(node.children) ? node.children : [];
  const rawTags = Array.isArray(node.tags) ? node.tags : [];
  return {
    ...node,
    tags: rawTags,
    children: rawChildren.map(normalizeDiscoveredTestNode),
  };
}

export class TauriTestBackend implements TestBackendApi {
  readonly isBrowserFake = false;
  async discoverTests(workspaceRoot?: string): Promise<TestDiscoveryResult> {
    if (!workspaceRoot?.trim()) {
      return {
        workspaceRoot: '',
        frameworks: [],
        roots: [],
        totalFiles: 0,
        totalSuites: 0,
        totalTests: 0,
      };
    }
    try {
      const result = await invokeCommand<TestDiscoveryResult>('test_discover_workspace', {
        workspaceRoot,
      });
      return {
        ...result,
        frameworks: Array.isArray(result.frameworks) ? result.frameworks : [],
        roots: Array.isArray(result.roots) ? result.roots.map(normalizeDiscoveredTestNode) : [],
      };
    } catch {
      return {
        workspaceRoot,
        frameworks: [],
        roots: [],
        totalFiles: 0,
        totalSuites: 0,
        totalTests: 0,
      };
    }
  }

  async runTests(
    request: TestRunRequest,
    onEvent?: (event: TestRunStreamEvent) => void,
  ): Promise<TestRunExecutionResult> {
    const onEventChannel = createIpcChannel<TestRunStreamEvent>((ev) => {
      onEvent?.(ev);
    });
    const wireRequest: RustTestRunRequest = {
      runId: request.runId,
      workspaceRoot: request.workspaceRoot,
      framework: request.framework ?? 'vitest',
      runnerId: request.runnerId ?? null,
      scope: request.scope,
      targetFiles: request.targetFiles ? [...request.targetFiles] : [],
      testNamePattern: request.testNamePattern ?? null,
      testIds: request.testIds ? [...request.testIds] : [],
      collectCoverage: request.collectCoverage,
      watch: request.watch,
      extraArgs: request.extraArgs ? [...request.extraArgs] : [],
    };
    return invokeCommand<TestRunExecutionResult>('test_run_suite', {
      request: wireRequest,
      onEvent: onEventChannel,
    });
  }

  async cancelRun(runId: string): Promise<boolean> {
    return invokeCommand<boolean>('test_cancel_run', { runId });
  }

  async loadCoverage(workspaceRoot?: string): Promise<CoverageReport> {
    if (!workspaceRoot?.trim()) {
      return EMPTY_COVERAGE_REPORT;
    }
    const report = await invokeCommand<CoverageReport | null>('test_load_workspace_coverage', {
      workspaceRoot,
    });
    return report ?? EMPTY_COVERAGE_REPORT;
  }

  async planAffectedTests(
    changedFiles: readonly string[],
    workspaceRoot?: string,
    discoveredTests?: readonly TestNode[],
  ): Promise<LiveTestingPlan> {
    if (!workspaceRoot?.trim()) {
      return {
        changedFiles: [...changedFiles],
        affectedFiles: [],
        affectedTestIds: [],
        targets: [],
        frameworks: [],
        fullRerunRequired: false,
        debounceMs: 200,
      };
    }
    return invokeCommand<LiveTestingPlan>('test_plan_live_affected', {
      changedFiles: [...changedFiles],
      workspaceRoot,
      discoveredTests: [...(discoveredTests ?? [])],
    });
  }

  async listRunners(): Promise<readonly TestRunnerDescriptor[]> {
    return invokeCommand<TestRunnerDescriptor[]>('test_list_runners');
  }

  async startLiveWatch(
    workspaceRoot: string,
    onPlan: (plan: LiveTestingPlan) => void,
    debounceMs = 200,
  ): Promise<boolean> {
    const onPlanChannel = createIpcChannel<LiveTestingPlan>((plan) => {
      onPlan(plan);
    });
    return invokeCommand<boolean>('test_start_live_watch', {
      workspaceRoot,
      debounceMs,
      onPlan: onPlanChannel,
    });
  }

  async stopLiveWatch(): Promise<void> {
    await invokeCommand<void>('test_stop_live_watch');
  }
}

/**
 * Direct Tauri IPC implementation of `HttpClientBackendApi` backed by Rust `crates/dc-http`
 * (native `reqwest` + `rustls` TLS, persistent cookie jar, HTTP/2, streaming size caps,
 * lossless binary `>> ./file` writes, and real `.http` / cURL / snippet engines).
 * Never extends `BrowserHttpClientFake` and never fabricates `200 OK` responses on failure.
 */

export function createTestBackend(): TestBackendApi {
  return isDesktopRuntime() ? new TauriTestBackend() : new BrowserTestBackendFake();
}
