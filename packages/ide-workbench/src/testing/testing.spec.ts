import { TestBed } from '@angular/core/testing';
import { TestExplorerComponent } from './test-explorer.component';
import { TestDiffRequestEvent, TestLocationEvent } from './testing.models';
import { BrowserTestBackendFake, TestRunnerService, computeFlakyEntries } from './testing.service';
import { TEST_BACKEND_API } from './testing.models';

describe('Test Explorer, Live Unit Testing & Code Coverage Frontend (Prompt 026)', () => {
  it('discovers Vitest + Cargo tests, filters by status, tracks flaky tests, and supports Live Unit Testing', async () => {
    const fake = new BrowserTestBackendFake();
    TestBed.configureTestingModule({
      providers: [{ provide: TEST_BACKEND_API, useValue: fake }],
    });
    const service = TestBed.inject(TestRunnerService);

    await service.initialize('/workspace/dev-commander');
    expect(service.detectedFrameworks().map((f) => f.framework)).toEqual(['vitest', 'cargo']);
    expect(service.counts().total).toBe(12);
    expect(service.counts().failed).toBe(2);
    expect(service.counts().skipped).toBe(1);
    expect(service.counts().slow).toBe(2);

    // Status filtering.
    service.setStatusFilter('failed');
    const failedLeafs = service.flattenedVisibleNodes().filter((row) => row.node.kind === 'test');
    expect(failedLeafs.length).toBe(2);

    service.setStatusFilter('slow');
    const slowLeafs = service.flattenedVisibleNodes().filter((row) => row.node.kind === 'test');
    expect(slowLeafs.length).toBe(2);

    service.setStatusFilter('all');

    // Run failed tests after fixing one in fake.
    fake.setSimulatedStatusOverride('test:super-editor:json-format', 'passed');
    const failedRun = await service.runFailed();
    expect(failedRun?.total).toBe(2);
    expect(failedRun?.passed).toBe(1);
    expect(failedRun?.failed).toBe(1);
    expect(service.counts().failed).toBe(1);

    // Live Unit Testing impact run on file change.
    expect(service.liveTestingEnabled()).toBe(false);
    const ignored = await service.notifyFilesChanged([
      'packages/super-editor/src/structured-modes.ts',
    ]);
    expect(ignored).toBeNull();

    service.toggleLiveTesting(true);
    expect(service.liveTestingEnabled()).toBe(true);
    const liveSummary = await service.notifyFilesChanged([
      'packages/super-editor/src/structured-modes.ts',
    ]);
    expect(liveSummary).not.toBeNull();
    expect(service.lastLivePlan()?.affectedFiles).toContain(
      'packages/super-editor/src/super-editor.spec.ts',
    );

    // Coverage rows and per-file gutter coverage.
    expect(service.coverageRows().length).toBeGreaterThanOrEqual(6);
    const gutterLines = service.gutterCoverageForFile(
      'packages/super-editor/src/structured-modes.ts',
    );
    expect(gutterLines.some((l) => l.status === 'uncovered')).toBe(true);
    expect(gutterLines.some((l) => l.status === 'partial')).toBe(true);

    // Flaky classification helper check.
    const flaky = computeFlakyEntries([
      {
        runId: 'r1',
        timestamp: '2026-12-04T00:00:00Z',
        framework: 'vitest',
        summary: {
          runId: 'r1',
          total: 1,
          passed: 1,
          failed: 0,
          skipped: 0,
          errors: 0,
          durationMs: 10,
          cancelled: false,
        },
        results: [{ testId: 't1', fullName: 'flaky test', status: 'passed', durationMs: 10 }],
      },
      {
        runId: 'r2',
        timestamp: '2026-12-04T00:01:00Z',
        framework: 'vitest',
        summary: {
          runId: 'r2',
          total: 1,
          passed: 0,
          failed: 1,
          skipped: 0,
          errors: 0,
          durationMs: 10,
          cancelled: false,
        },
        results: [{ testId: 't1', fullName: 'flaky test', status: 'failed', durationMs: 10 }],
      },
      {
        runId: 'r3',
        timestamp: '2026-12-04T00:02:00Z',
        framework: 'vitest',
        summary: {
          runId: 'r3',
          total: 1,
          passed: 1,
          failed: 0,
          skipped: 0,
          errors: 0,
          durationMs: 10,
          cancelled: false,
        },
        results: [{ testId: 't1', fullName: 'flaky test', status: 'passed', durationMs: 10 }],
      },
    ]);
    expect(flaky[0]?.stability).toBe('flaky');
    expect(flaky[0]?.transitions).toBe(2);
  });

  it('renders TestExplorerComponent and emits openDiffRequested and openLocation', async () => {
    const fake = new BrowserTestBackendFake();
    TestBed.configureTestingModule({
      imports: [TestExplorerComponent],
      providers: [{ provide: TEST_BACKEND_API, useValue: fake }],
    });

    const fixture = TestBed.createComponent(TestExplorerComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    const diffs: TestDiffRequestEvent[] = [];
    const locations: TestLocationEvent[] = [];
    comp.openDiffRequested.subscribe((ev) => diffs.push(ev));
    comp.openLocation.subscribe((ev) => locations.push(ev));

    const failedNode = comp.inspectedFailureNode();
    expect(failedNode).not.toBeNull();
    if (failedNode) {
      comp.openExpectedActualDiff(failedNode);
      comp.jumpToNode(failedNode);
    }

    expect(diffs.length).toBe(1);
    expect(diffs[0]?.expected).toContain('trailingNewline');
    expect(diffs[0]?.actual).toContain('trailingNewline');
    expect(locations.length).toBe(1);
    expect(locations[0]?.filePath).toBe('packages/super-editor/src/super-editor.spec.ts');

    // Switch to Coverage tab and verify grid model.
    comp.activeTab.set('coverage');
    fixture.detectChanges();
    expect(comp.coverageTableModel().getBodyModel().getRowCount()).toBeGreaterThanOrEqual(6);
  });
});
