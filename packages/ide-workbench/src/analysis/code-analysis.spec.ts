import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import { CodeAnalysisPanelComponent } from './code-analysis-panel.component';
import { CodeAnalysisService } from './code-analysis.service';
import { CODE_ANALYSIS_BACKEND_API, CodeAnalysisBackendApi } from './analysis.models';

function createFakeAnalysisBackend(): {
  backend: CodeAnalysisBackendApi;
  invalidatedRoots: string[];
  reindexedRoots: string[];
} {
  const invalidatedRoots: string[] = [];
  const reindexedRoots: string[] = [];

  const backend: CodeAnalysisBackendApi = {
    startBackgroundIndex: async (_ws, onProgress) => {
      onProgress({
        phase: 'completed',
        processedFiles: 12,
        totalFiles: 12,
        currentPath: 'src/a.ts',
      });
      return 'idx-job-1';
    },
    cancelBackgroundIndex: async () => true,
    getIndexStats: async () => ({
      indexedFiles: 12,
      skippedFiles: 0,
      removedFiles: 0,
      totalSymbols: 84,
      totalImports: 21,
      totalCssVariables: 10,
      elapsedMs: 48,
      dbSizeBytes: 65_536,
    }),
    reindexWorkspace: async (ws) => {
      reindexedRoots.push(ws);
      return {
        indexedFiles: 14,
        skippedFiles: 0,
        removedFiles: 0,
        totalSymbols: 92,
        totalImports: 25,
        totalCssVariables: 10,
        elapsedMs: 52,
        dbSizeBytes: 70_000,
      };
    },
    invalidateCaches: async (ws) => {
      invalidatedRoots.push(ws);
      return {
        indexedFiles: 0,
        skippedFiles: 0,
        removedFiles: 0,
        totalSymbols: 0,
        totalImports: 0,
        totalCssVariables: 0,
        elapsedMs: 5,
        dbSizeBytes: 0,
      };
    },
    searchSymbols: async () => [
      {
        relPath: 'src/router.ts',
        name: 'resolveRoute',
        kind: 'function',
        signature: 'function resolveRoute(path: string)',
        line: 18,
        column: 1,
        exported: true,
        score: 98,
      },
    ],
    searchFulltext: async () => [],
    getWorkspaceMetrics: async () => [
      {
        id: 'm-complex',
        filePath: '/tmp/ws/src/parser.ts',
        symbolName: 'parseAst',
        language: 'typescript',
        line: 40,
        sloc: 120,
        totalLines: 140,
        cyclomaticComplexity: 18,
        cognitiveComplexity: 24,
        maxNestingDepth: 5,
        parameterCount: 4,
        maintainabilityIndex: 48,
      },
      {
        id: 'm-clean',
        filePath: '/tmp/ws/src/math.ts',
        symbolName: 'add',
        language: 'typescript',
        line: 3,
        sloc: 5,
        totalLines: 7,
        cyclomaticComplexity: 1,
        cognitiveComplexity: 0,
        maxNestingDepth: 1,
        parameterCount: 2,
        maintainabilityIndex: 96,
      },
    ],
    getCodeClones: async () => [
      {
        id: 'clone-1',
        cloneType: 'type-1',
        tokenCount: 48,
        lineCount: 9,
        similarityPct: 100,
        refactoringHint: 'Extract shared helper function',
        occurrences: [
          {
            filePath: '/tmp/ws/src/a.ts',
            startLine: 10,
            endLine: 18,
            snippet: 'export function a() { return 42; }',
          },
          {
            filePath: '/tmp/ws/src/b.ts',
            startLine: 20,
            endLine: 28,
            snippet: 'export function b() { return 42; }',
          },
        ],
      },
    ],
    getDeadCode: async () => [
      {
        id: 'dead-1',
        symbolName: 'unusedHelper',
        kind: 'unused-export',
        filePath: '/tmp/ws/src/legacy.ts',
        line: 12,
        reason: '0 references in workspace index',
        confidence: 'high',
        selected: true,
      },
    ],
  };

  return { backend, invalidatedRoots, reindexedRoots };
}

describe('Code Analysis, Metrics, Clones, Dead Code & Indexer (Backend-Driven Behavior)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('starts empty on Desktop without seeds, hydrates from backend, filters hotspots, and exports CSV/JSON', async () => {
    const { backend } = createFakeAnalysisBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: CODE_ANALYSIS_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(CodeAnalysisService);
    expect(service.metrics()).toEqual([]);
    expect(service.clones()).toEqual([]);
    expect(service.deadCodeItems()).toEqual([]);

    await service.hydrateWorkspace('/tmp/ws');
    expect(service.indexedFiles()).toBe(12);
    expect(service.metrics().length).toBe(2);

    service.setHotspotFilter('complex');
    expect(service.filteredMetrics().map((r) => r.symbolName)).toEqual(['parseAst']);

    service.setHotspotFilter('lowMaintainability');
    expect(service.filteredMetrics().map((r) => r.symbolName)).toEqual(['parseAst']);

    service.setHotspotFilter('all');
    const csv = service.exportMetricsCsv();
    expect(csv).toContain('File,Symbol,Language,Line,SLOC');
    expect(csv).toContain('parseAst');

    const json = service.exportMetricsJson();
    expect(json).toContain('"avgMaintainability"');
    expect(json).toContain('"parseAst"');
  });

  it('builds clone compare payload, executes dead-code removal, and delegates cache invalidation/reindex', async () => {
    const { backend, invalidatedRoots, reindexedRoots } = createFakeAnalysisBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: CODE_ANALYSIS_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(CodeAnalysisService);
    await service.hydrateWorkspace('/tmp/ws');

    const payload = service.compareClones('clone-1');
    expect(payload?.groupId).toBe('clone-1');
    expect(payload?.leftContent).toContain('return 42');
    expect(payload?.rightContent).toContain('return 42');

    expect(service.removeDeadCodeItems(['dead-1'])).toBe(1);
    expect(service.deadCodeItems().length).toBe(0);

    service.invalidateCaches();
    await Promise.resolve();
    expect(invalidatedRoots).toEqual(['/tmp/ws']);

    service.reindexWorkspace();
    await Promise.resolve();
    expect(reindexedRoots).toEqual(['/tmp/ws']);
  });

  it('renders <dc-code-analysis-panel> with hydrated backend metrics across tabs', async () => {
    const { backend } = createFakeAnalysisBackend();
    TestBed.configureTestingModule({
      imports: [CodeAnalysisPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: CODE_ANALYSIS_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(CodeAnalysisService);
    await service.hydrateWorkspace('/tmp/ws');

    const fixture = TestBed.createComponent(CodeAnalysisPanelComponent);
    fixture.detectChanges();

    expect(fixture.nativeElement.textContent).toContain('Code Analysis & Indexer');
    expect(fixture.nativeElement.textContent).toContain('Total SLOC');

    fixture.componentInstance.activeTab.set('indexer');
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('12');
  });
});
