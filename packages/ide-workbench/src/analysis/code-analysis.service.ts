import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import {
  CloneComparePayload,
  CloneGroupRow,
  CloneType,
  CodeMetricRow,
  DeadCodeRow,
  EmbeddingConfig,
  HybridSearchResult,
  IndexStatusSummary,
  MetricsHotspotFilter,
  MetricsSummary,
  MoveSymbolPreviewItem,
  SemanticIndexStatus,
} from './analysis.models';

export interface BackendIndexProgressEvent {
  readonly phase: string;
  readonly processedFiles: number;
  readonly totalFiles: number;
  readonly currentPath?: string | null;
}

export interface BackendIndexStats {
  readonly indexedFiles: number;
  readonly skippedFiles: number;
  readonly removedFiles: number;
  readonly totalSymbols: number;
  readonly totalImports: number;
  readonly totalCssVariables: number;
  readonly elapsedMs: number;
  readonly dbSizeBytes: number;
}

export interface BackendSymbolQueryHit {
  readonly relPath: string;
  readonly name: string;
  readonly kind: string;
  readonly container?: string | null;
  readonly signature: string;
  readonly line: number;
  readonly column: number;
  readonly exported: boolean;
  readonly score: number;
}

export interface BackendFullTextQueryHit {
  readonly relPath: string;
  readonly language: string;
  readonly line: number;
  readonly snippet: string;
  readonly score: number;
}

export interface CodeAnalysisBackendApi {
  startBackgroundIndex(
    workspaceRoot: string,
    onProgress: (event: BackendIndexProgressEvent) => void,
  ): Promise<string>;
  cancelBackgroundIndex(workspaceRoot: string): Promise<boolean>;
  getIndexStats(workspaceRoot: string): Promise<BackendIndexStats>;
  reindexWorkspace(workspaceRoot: string): Promise<BackendIndexStats>;
  invalidateCaches(workspaceRoot: string): Promise<BackendIndexStats>;
  searchSymbols(
    workspaceRoot: string,
    query: string,
    limit: number,
  ): Promise<readonly BackendSymbolQueryHit[]>;
  searchFulltext(
    workspaceRoot: string,
    query: string,
    limit: number,
  ): Promise<readonly BackendFullTextQueryHit[]>;
  getWorkspaceMetrics(workspaceRoot: string): Promise<readonly CodeMetricRow[]>;
  getCodeClones(workspaceRoot: string, minTokens?: number): Promise<readonly CloneGroupRow[]>;
  getDeadCode(workspaceRoot: string): Promise<readonly DeadCodeRow[]>;
  // Semantic Index, Embeddings & Hybrid Retrieval (Prompt 016)
  getSemanticIndexStatus?(workspaceRoot: string): Promise<SemanticIndexStatus>;
  loadEmbeddingConfig?(): Promise<EmbeddingConfig>;
  saveEmbeddingConfig?(config: EmbeddingConfig): Promise<EmbeddingConfig>;
  rebuildSemanticIndex?(
    workspaceRoot: string,
    onProgress: (event: BackendIndexProgressEvent) => void,
  ): Promise<SemanticIndexStatus>;
  hybridSearch?(
    workspaceRoot: string,
    query: string,
    limit?: number,
    pathPrefix?: string | null,
    contextFiles?: readonly string[],
  ): Promise<HybridSearchResult>;
}

export const CODE_ANALYSIS_BACKEND_API = new InjectionToken<CodeAnalysisBackendApi | null>(
  'DC_CODE_ANALYSIS_BACKEND_API',
  {
    providedIn: 'root',
    factory: () => null,
  },
);

const EMPTY_DESKTOP_INDEX_STATUS: IndexStatusSummary = {
  indexedFiles: 0,
  totalFiles: 0,
  indexedSymbols: 0,
  indexedImports: 0,
  isIndexing: false,
  paused: false,
  cacheSizeMb: 0,
  cacheBudgetMb: 256,
  workerThreads: 4,
  lastIndexedAtIso: '',
  statusMessage: 'Idle - open a workspace to start background indexing',
};

const INITIAL_INDEX_STATUS: IndexStatusSummary = {
  indexedFiles: 2_412,
  totalFiles: 2_412,
  indexedSymbols: 38_940,
  indexedImports: 14_215,
  isIndexing: false,
  paused: false,
  cacheSizeMb: 68,
  cacheBudgetMb: 256,
  workerThreads: 6,
  lastIndexedAtIso: '2026-12-04T22:22:10Z',
  statusMessage: 'Index up to date (SQLite WAL + FTS5)',
};

const INITIAL_METRICS: readonly CodeMetricRow[] = [
  {
    id: 'met-1',
    filePath: '/workspace/dev-commander/crates/dc-editor-core/src/frame.rs',
    symbolName: 'build_viewport_frame',
    language: 'Rust',
    sloc: 184,
    totalLines: 226,
    cyclomaticComplexity: 18,
    cognitiveComplexity: 24,
    maxNestingDepth: 5,
    parameterCount: 6,
    maintainabilityIndex: 52,
    line: 142,
  },
  {
    id: 'met-2',
    filePath: '/workspace/dev-commander/packages/super-editor/src/super-editor.component.ts',
    symbolName: 'handlePointerSelection',
    language: 'TypeScript',
    sloc: 128,
    totalLines: 158,
    cyclomaticComplexity: 13,
    cognitiveComplexity: 19,
    maxNestingDepth: 4,
    parameterCount: 4,
    maintainabilityIndex: 59,
    line: 318,
  },
  {
    id: 'met-3',
    filePath: '/workspace/dev-commander/crates/dc-core/src/packages.rs',
    symbolName: 'scan_workspace_manifests',
    language: 'Rust',
    sloc: 342,
    totalLines: 418,
    cyclomaticComplexity: 11,
    cognitiveComplexity: 14,
    maxNestingDepth: 3,
    parameterCount: 3,
    maintainabilityIndex: 63,
    line: 88,
  },
  {
    id: 'met-4',
    filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    symbolName: 'WorkspaceShellComponent',
    language: 'TypeScript',
    sloc: 396,
    totalLines: 462,
    cyclomaticComplexity: 14,
    cognitiveComplexity: 17,
    maxNestingDepth: 3,
    parameterCount: 2,
    maintainabilityIndex: 61,
    line: 45,
  },
  {
    id: 'met-5',
    filePath: '/workspace/dev-commander/crates/dc-diff/src/merge.rs',
    symbolName: 'resolve_three_way_hunks',
    language: 'Rust',
    sloc: 94,
    totalLines: 112,
    cyclomaticComplexity: 8,
    cognitiveComplexity: 9,
    maxNestingDepth: 2,
    parameterCount: 4,
    maintainabilityIndex: 78,
    line: 61,
  },
  {
    id: 'met-6',
    filePath: '/workspace/dev-commander/packages/ui-kit/src/theme.service.ts',
    symbolName: 'applySnapshot',
    language: 'TypeScript',
    sloc: 42,
    totalLines: 54,
    cyclomaticComplexity: 4,
    cognitiveComplexity: 3,
    maxNestingDepth: 1,
    parameterCount: 1,
    maintainabilityIndex: 89,
    line: 240,
  },
];

const INITIAL_CLONES: readonly CloneGroupRow[] = [
  {
    id: 'clone-1',
    cloneType: 'type-1',
    tokenCount: 86,
    lineCount: 18,
    similarityPct: 100,
    refactoringHint: 'Extract shared createRowSelectionOptions() helper into @dev-commander/ui-kit',
    occurrences: [
      {
        filePath:
          '/workspace/dev-commander/packages/ide-workbench/src/services-panel/services-panel.component.ts',
        startLine: 1143,
        endLine: 1158,
        snippet:
          "private createRowSelectionOptions(onRowSelected: (rowIndex: number) => void) {\n  const selectionModel = new SelectionModel('row', 'single');\n  selectionModel.addEventSelectionChangedListener({ onSelectionChanged: () => { ... } });\n  return { getSelectionModel: () => selectionModel };\n}",
      },
      {
        filePath:
          '/workspace/dev-commander/packages/ide-workbench/src/productivity/power-tools-panel.component.ts',
        startLine: 1598,
        endLine: 1614,
        snippet:
          "private createRowSelectionOptions(onRowSelected: (rowIndex: number) => void) {\n  const selectionModel = new SelectionModel('row', 'single');\n  selectionModel.addEventSelectionChangedListener({ onSelectionChanged: () => { ... } });\n  return { getSelectionModel: () => selectionModel };\n}",
      },
    ],
  },
  {
    id: 'clone-2',
    cloneType: 'type-2',
    tokenCount: 114,
    lineCount: 24,
    similarityPct: 94,
    refactoringHint: 'Unify normalized path comparison utility across workspace crates',
    occurrences: [
      {
        filePath: '/workspace/dev-commander/crates/dc-core/src/fs_ops.rs',
        startLine: 210,
        endLine: 233,
        snippet:
          'fn normalize_rel_path(root: &Path, target: &Path) -> Result<String, FsError> {\n  let rel = target.strip_prefix(root)?;\n  Ok(rel.to_string_lossy().replace(\'\\\\\', "/"))\n}',
      },
      {
        filePath: '/workspace/dev-commander/crates/dc-git/src/status.rs',
        startLine: 145,
        endLine: 168,
        snippet:
          'fn to_repo_posix_path(repo_dir: &Path, file: &Path) -> Result<String, GitError> {\n  let relative = file.strip_prefix(repo_dir)?;\n  Ok(relative.to_string_lossy().replace(\'\\\\\', "/"))\n}',
      },
    ],
  },
  {
    id: 'clone-3',
    cloneType: 'type-2',
    tokenCount: 64,
    lineCount: 14,
    similarityPct: 92,
    refactoringHint: 'Extract shared keyboard arrow tab navigation directive',
    occurrences: [
      {
        filePath:
          '/workspace/dev-commander/packages/ide-workbench/src/debug/debug-panel.component.ts',
        startLine: 412,
        endLine: 425,
        snippet:
          'onTabKeydown(ev: KeyboardEvent): void {\n  if (ev.key === "ArrowRight") { /* focus next tab */ }\n  if (ev.key === "ArrowLeft") { /* focus prev tab */ }\n}',
      },
      {
        filePath:
          '/workspace/dev-commander/packages/ide-workbench/src/testing/test-explorer.component.ts',
        startLine: 368,
        endLine: 381,
        snippet:
          'onSectionKeydown(event: KeyboardEvent): void {\n  if (event.key === "ArrowRight") { /* focus next section */ }\n  if (event.key === "ArrowLeft") { /* focus prev section */ }\n}',
      },
    ],
  },
];

const INITIAL_DEAD_CODE: readonly DeadCodeRow[] = [
  {
    id: 'dead-1',
    kind: 'unused-export',
    symbolName: 'formatLegacyBreadcrumbPath',
    filePath: '/workspace/dev-commander/packages/ide-workbench/src/search/quick-nav.component.ts',
    line: 84,
    reason: 'Exported function has 0 incoming references across indexed workspace modules',
    confidence: 'high',
    selected: true,
  },
  {
    id: 'dead-2',
    kind: 'unreachable-code',
    symbolName: 'fallbackLegacyParserBranch',
    filePath: '/workspace/dev-commander/crates/dc-core/src/search.rs',
    line: 412,
    reason: 'Statements appear after unconditional return in match arm',
    confidence: 'high',
    selected: true,
  },
  {
    id: 'dead-3',
    kind: 'orphan-file',
    symbolName: 'deprecated-theme-shim.ts',
    filePath: '/workspace/dev-commander/packages/ui-kit/src/deprecated-theme-shim.ts',
    line: 1,
    reason: 'File is not referenced by any barrel export, entry point, or spec file',
    confidence: 'medium',
    selected: false,
  },
  {
    id: 'dead-4',
    kind: 'unused-dependency',
    symbolName: 'left-pad-compat',
    filePath: '/workspace/dev-commander/package.json',
    line: 42,
    reason: 'Dependency declared in package.json with 0 workspace import edges',
    confidence: 'high',
    selected: false,
  },
];

const INITIAL_MOVE_SYMBOL_PREVIEWS: readonly MoveSymbolPreviewItem[] = [
  {
    id: 'move-1',
    symbolName: 'tokenizeSnippetLine',
    symbolKind: 'function',
    sourceFile: 'packages/ide-workbench/src/productivity/recent-locations.component.ts',
    targetFile: 'packages/ide-workbench/src/productivity/snippet-tokenizer.ts',
    visibilityAdjustment: 'Keep exported (public ESM symbol)',
    updatedImportCount: 3,
    impactedFiles: [
      'packages/ide-workbench/src/productivity/recent-locations.component.ts',
      'packages/ide-workbench/src/productivity/productivity.spec.ts',
      'packages/ide-workbench/src/index.ts',
    ],
    applied: false,
  },
];

function escapeCsvCell(value: string | number): string {
  const text = String(value);
  if (text.includes(',') || text.includes('"') || text.includes('\n')) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

function isHotspotMetric(row: CodeMetricRow): boolean {
  return (
    row.cognitiveComplexity > 15 ||
    row.cyclomaticComplexity > 10 ||
    row.totalLines > 300 ||
    row.maintainabilityIndex < 65
  );
}

@Injectable({ providedIn: 'root' })
export class CodeAnalysisService {
  private readonly backend = inject(CODE_ANALYSIS_BACKEND_API, { optional: true });
  private seq = 300;

  /** True when a real native Tauri backend is injected (desktop mode). */
  readonly isDesktopBacked = this.backend !== null;
  readonly workspaceRoot = signal<string>('');
  readonly symbolSearchResults = signal<readonly BackendSymbolQueryHit[]>([]);

  // --- Background Indexer ---
  /** Only true once real Rust dc-index stats have been hydrated for an active workspace. */
  readonly hasLiveIndex = signal<boolean>(false);
  readonly indexStatus = signal<IndexStatusSummary>(
    this.backend ? EMPTY_DESKTOP_INDEX_STATUS : INITIAL_INDEX_STATUS,
  );

  readonly indexedFiles = computed<number>(() => this.indexStatus().indexedFiles);
  readonly indexedSymbols = computed<number>(() => this.indexStatus().indexedSymbols);
  readonly indexedImports = computed<number>(() => this.indexStatus().indexedImports);
  readonly isIndexing = computed<boolean>(() => this.indexStatus().isIndexing);
  readonly paused = computed<boolean>(() => this.indexStatus().paused);

  readonly indexProgressPct = computed<number>(() => {
    const status = this.indexStatus();
    if (status.totalFiles <= 0) {
      return status.isIndexing ? 0 : 100;
    }
    return Math.min(100, Math.round((status.indexedFiles / status.totalFiles) * 100));
  });

  // --- Code Metrics ---
  readonly metrics = signal<readonly CodeMetricRow[]>(this.backend ? [] : INITIAL_METRICS);
  readonly hotspotFilter = signal<MetricsHotspotFilter>('all');
  readonly metricsSearchQuery = signal<string>('');

  readonly filteredMetrics = computed<readonly CodeMetricRow[]>(() => {
    const filter = this.hotspotFilter();
    const query = this.metricsSearchQuery().trim().toLowerCase();
    return this.metrics().filter((row) => {
      if (
        filter === 'complex' &&
        !(row.cognitiveComplexity > 15 || row.cyclomaticComplexity > 10)
      ) {
        return false;
      }
      if (filter === 'large' && !(row.totalLines > 300 || row.sloc > 220)) {
        return false;
      }
      if (filter === 'lowMaintainability' && row.maintainabilityIndex >= 65) {
        return false;
      }
      if (
        query &&
        !row.symbolName.toLowerCase().includes(query) &&
        !row.filePath.toLowerCase().includes(query) &&
        !row.language.toLowerCase().includes(query)
      ) {
        return false;
      }
      return true;
    });
  });

  readonly metricsSummary = computed<MetricsSummary>(() => {
    const list = this.metrics();
    if (list.length === 0) {
      return {
        totalSloc: 0,
        avgMaintainability: 100,
        maxCognitiveComplexity: 0,
        hotspotCount: 0,
      };
    }
    const totalSloc = list.reduce((sum, item) => sum + item.sloc, 0);
    const avgMaintainability = Math.round(
      list.reduce((sum, item) => sum + item.maintainabilityIndex, 0) / list.length,
    );
    const maxCognitiveComplexity = list.reduce(
      (max, item) => Math.max(max, item.cognitiveComplexity),
      0,
    );
    const hotspotCount = list.filter((item) => isHotspotMetric(item)).length;
    return {
      totalSloc,
      avgMaintainability,
      maxCognitiveComplexity,
      hotspotCount,
    };
  });

  // --- Duplicate Code Clones ---
  readonly clones = signal<readonly CloneGroupRow[]>(this.backend ? [] : INITIAL_CLONES);
  readonly cloneTypeFilter = signal<'all' | CloneType>('all');

  readonly filteredClones = computed<readonly CloneGroupRow[]>(() => {
    const filter = this.cloneTypeFilter();
    const list = this.clones();
    return filter === 'all' ? list : list.filter((group) => group.cloneType === filter);
  });

  // --- Dead Code & Unused Exports ---
  readonly deadCodeItems = signal<readonly DeadCodeRow[]>(this.backend ? [] : INITIAL_DEAD_CODE);

  readonly selectedDeadCodeItems = computed<readonly DeadCodeRow[]>(() =>
    this.deadCodeItems().filter((item) => item.selected),
  );

  // --- Move Symbol Preview State ---
  readonly moveSymbolPreviews = signal<readonly MoveSymbolPreviewItem[]>(
    this.backend ? [] : INITIAL_MOVE_SYMBOL_PREVIEWS,
  );
  readonly semanticStatus = signal<SemanticIndexStatus>({
    mode: 'fts5Only',
    provider: 'ollama',
    model: 'nomic-embed-text',
    cloudConsent: false,
    totalChunks: 0,
    embeddedChunks: 0,
    pendingChunks: 0,
    vectorDimensions: 0,
    exactScanLimit: 50_000,
    reason: this.backend
      ? 'Open a workspace and run Rebuild Index to populate semantic chunks.'
      : 'Browser preview mode: FTS5 + symbol + import-graph active (no local Ollama).',
  });
  readonly embeddingConfig = signal<EmbeddingConfig>({
    provider: 'ollama',
    endpoint: 'http://127.0.0.1:11434',
    model: 'nomic-embed-text',
    cloudEmbeddingsConsent: false,
    batchSize: 32,
  });
  readonly isRebuildingSemantic = signal<boolean>(false);
  readonly semanticError = signal<string | null>(null);
  readonly lastHybridSearch = signal<HybridSearchResult | null>(null);

  resetWorkspace(): void {
    const prevRoot = this.workspaceRoot();
    if (this.backend && prevRoot) {
      void this.backend.cancelBackgroundIndex(prevRoot);
    }
    this.workspaceRoot.set('');
    this.symbolSearchResults.set([]);
    if (this.backend) {
      this.hasLiveIndex.set(false);
      this.indexStatus.set(EMPTY_DESKTOP_INDEX_STATUS);
      this.metrics.set([]);
      this.clones.set([]);
      this.deadCodeItems.set([]);
      this.moveSymbolPreviews.set([]);
    }
  }

  /** Starts background indexing + live watcher and hydrates real metrics, clones, and dead code. */
  async hydrateWorkspace(workspaceRoot: string): Promise<void> {
    const trimmed = workspaceRoot.trim();
    if (!trimmed) {
      this.resetWorkspace();
      return;
    }
    const prevRoot = this.workspaceRoot();
    const switchedWorkspace = prevRoot !== '' && prevRoot !== trimmed;
    if (switchedWorkspace && this.backend) {
      void this.backend.cancelBackgroundIndex(prevRoot);
    }
    this.workspaceRoot.set(trimmed);
    const backend = this.backend;
    if (!backend) {
      return;
    }

    if (switchedWorkspace) {
      this.hasLiveIndex.set(false);
      this.metrics.set([]);
      this.clones.set([]);
      this.deadCodeItems.set([]);
      this.symbolSearchResults.set([]);
      this.moveSymbolPreviews.set([]);
      this.indexStatus.set({
        ...EMPTY_DESKTOP_INDEX_STATUS,
        isIndexing: true,
        paused: false,
        statusMessage: 'Starting background workspace indexer...',
      });
    } else {
      this.indexStatus.update((prev) => ({
        ...prev,
        isIndexing: true,
        paused: false,
        statusMessage: 'Starting background workspace indexer...',
      }));
    }

    try {
      await backend.startBackgroundIndex(trimmed, (event) => {
        this.applyProgressEvent(trimmed, event);
      });
    } catch (err) {
      if (this.workspaceRoot() === trimmed) {
        this.indexStatus.update((prev) => ({
          ...prev,
          isIndexing: false,
          statusMessage: `Background indexer error: ${err instanceof Error ? err.message : String(err)}`,
        }));
      }
    }

    if (this.workspaceRoot() === trimmed) {
      await this.refreshAnalysisFromBackend(trimmed);
    }
  }

  async refreshAnalysisFromBackend(workspaceRoot = this.workspaceRoot()): Promise<void> {
    const backend = this.backend;
    if (!backend || !workspaceRoot) {
      return;
    }

    const [statsRes, metricsRes, clonesRes, deadRes] = await Promise.allSettled([
      backend.getIndexStats(workspaceRoot),
      backend.getWorkspaceMetrics(workspaceRoot),
      backend.getCodeClones(workspaceRoot),
      backend.getDeadCode(workspaceRoot),
    ]);

    if (this.workspaceRoot() !== workspaceRoot) {
      return;
    }
    if (statsRes.status === 'fulfilled') {
      this.applyIndexStats(statsRes.value, 'Index up to date (SQLite WAL + FTS5)', workspaceRoot);
    }
    void this.refreshSemanticStatus(workspaceRoot);
    if (metricsRes.status === 'fulfilled') {
      this.metrics.set(metricsRes.value);
    }
    if (clonesRes.status === 'fulfilled') {
      this.clones.set(clonesRes.value);
    }
    if (deadRes.status === 'fulfilled') {
      this.deadCodeItems.set(deadRes.value);
    }
  }

  async searchWorkspaceSymbols(
    query: string,
    limit = 50,
  ): Promise<readonly BackendSymbolQueryHit[]> {
    const backend = this.backend;
    const ws = this.workspaceRoot();
    if (!backend || !ws) {
      return [];
    }
    const hits = await backend.searchSymbols(ws, query, limit);
    this.symbolSearchResults.set(hits);
    return hits;
  }

  // --- Indexer Actions ---
  togglePause(): boolean {
    let nextPaused = false;
    this.indexStatus.update((prev) => {
      nextPaused = !prev.paused;
      return {
        ...prev,
        paused: nextPaused,
        isIndexing: nextPaused ? false : prev.isIndexing,
        statusMessage: nextPaused
          ? 'Background indexing paused by user'
          : 'Background indexer active (SQLite WAL + FTS5)',
      };
    });
    const ws = this.workspaceRoot();
    if (this.backend && ws) {
      if (nextPaused) {
        void this.backend.cancelBackgroundIndex(ws);
      } else {
        void this.backend.startBackgroundIndex(ws, (event) => this.applyProgressEvent(ws, event));
      }
    }
    return nextPaused;
  }

  reindexWorkspace(): IndexStatusSummary {
    const ws = this.workspaceRoot();
    if (this.backend && ws) {
      this.indexStatus.update((prev) => ({
        ...prev,
        paused: false,
        isIndexing: true,
        statusMessage: 'Reindexing workspace via Rust dc-index...',
      }));
      void this.backend
        .reindexWorkspace(ws)
        .then((stats) => {
          this.applyIndexStats(stats, `Reindexed ${stats.indexedFiles} files incrementally`);
          void this.refreshAnalysisFromBackend(ws);
        })
        .catch((err) => {
          this.indexStatus.update((prev) => ({
            ...prev,
            isIndexing: false,
            statusMessage: `Reindex failed: ${err instanceof Error ? err.message : String(err)}`,
          }));
        });
      return this.indexStatus();
    }

    let updated: IndexStatusSummary = this.indexStatus();
    this.indexStatus.update((prev) => {
      updated = {
        ...prev,
        paused: false,
        isIndexing: false,
        indexedFiles: prev.totalFiles,
        indexedSymbols: prev.indexedSymbols + 24,
        indexedImports: prev.indexedImports + 11,
        cacheSizeMb: Math.min(prev.cacheBudgetMb, Math.max(48, prev.cacheSizeMb + 2)),
        lastIndexedAtIso: new Date().toISOString(),
        statusMessage: `Reindexed ${prev.totalFiles} files incrementally`,
      };
      return updated;
    });
    return updated;
  }

  invalidateCaches(): IndexStatusSummary {
    const ws = this.workspaceRoot();
    let updated: IndexStatusSummary = this.indexStatus();
    this.indexStatus.update((prev) => {
      updated = {
        ...prev,
        indexedFiles: 0,
        indexedSymbols: 0,
        indexedImports: 0,
        isIndexing: true,
        paused: false,
        cacheSizeMb: 0,
        lastIndexedAtIso: new Date().toISOString(),
        statusMessage: 'Caches invalidated - rebuilding SQLite FTS5 & AST symbol caches...',
      };
      return updated;
    });
    if (this.backend && ws) {
      void this.backend
        .invalidateCaches(ws)
        .then(() =>
          this.backend?.startBackgroundIndex(ws, (event) => this.applyProgressEvent(ws, event)),
        )
        .catch(() => {
          this.indexStatus.update((prev) => ({ ...prev, isIndexing: false }));
        });
    }
    return updated;
  }

  private applyProgressEvent(workspaceRoot: string, event: BackendIndexProgressEvent): void {
    if (workspaceRoot !== this.workspaceRoot()) {
      return;
    }
    const phase = event.phase.toLowerCase();
    const active = phase === 'scanning' || phase === 'indexing';
    this.indexStatus.update((prev) => ({
      ...prev,
      indexedFiles: event.processedFiles,
      totalFiles: Math.max(event.totalFiles, event.processedFiles),
      isIndexing: active,
      lastIndexedAtIso: new Date().toISOString(),
      statusMessage:
        phase === 'watching'
          ? `Watching ${event.processedFiles} indexed files (SQLite WAL + FTS5)`
          : phase === 'reindexed'
            ? `Incrementally reindexed ${event.currentPath ?? 'workspace'}`
            : `Indexing (${event.processedFiles}/${event.totalFiles}): ${event.currentPath ?? ''}`,
    }));
    if (phase === 'done' || phase === 'watching' || phase === 'reindexed') {
      this.hasLiveIndex.set(true);
      if (this.backend) {
        void this.backend
          .getIndexStats(workspaceRoot)
          .then((stats) =>
            this.applyIndexStats(
              stats,
              phase === 'watching'
                ? `Watching ${stats.indexedFiles} indexed files (SQLite WAL + FTS5)`
                : `Indexed ${stats.indexedFiles} files (${stats.totalSymbols} symbols)`,
              workspaceRoot,
            ),
          )
          .catch(() => {
            // Keep progress counts if stats read fails transiently.
          });
      }
    }
  }

  private applyIndexStats(
    stats: BackendIndexStats,
    message: string,
    workspaceRoot = this.workspaceRoot(),
  ): void {
    if (workspaceRoot !== this.workspaceRoot()) {
      return;
    }
    this.hasLiveIndex.set(true);
    this.indexStatus.update((prev) => ({
      ...prev,
      indexedFiles: stats.indexedFiles,
      totalFiles: stats.indexedFiles,
      indexedSymbols: stats.totalSymbols,
      indexedImports: stats.totalImports,
      isIndexing: false,
      cacheSizeMb: Math.round((stats.dbSizeBytes / (1024 * 1024)) * 10) / 10,
      lastIndexedAtIso: new Date().toISOString(),
      statusMessage: message,
    }));
  }

  // --- Code Metrics Actions ---
  setHotspotFilter(filter: MetricsHotspotFilter): void {
    this.hotspotFilter.set(filter);
  }

  setMetricsSearchQuery(query: string): void {
    this.metricsSearchQuery.set(query);
  }

  exportMetricsCsv(): string {
    const header = [
      'File',
      'Symbol',
      'Language',
      'Line',
      'SLOC',
      'TotalLines',
      'Cyclomatic',
      'Cognitive',
      'MaxNesting',
      'Params',
      'Maintainability',
    ].join(',');
    const lines = this.filteredMetrics().map((row) =>
      [
        row.filePath,
        row.symbolName,
        row.language,
        row.line,
        row.sloc,
        row.totalLines,
        row.cyclomaticComplexity,
        row.cognitiveComplexity,
        row.maxNestingDepth,
        row.parameterCount,
        row.maintainabilityIndex,
      ]
        .map(escapeCsvCell)
        .join(','),
    );
    return [header, ...lines].join('\n');
  }

  exportMetricsJson(): string {
    return JSON.stringify(
      {
        exportedAtIso: new Date().toISOString(),
        hotspotFilter: this.hotspotFilter(),
        summary: this.metricsSummary(),
        metrics: this.filteredMetrics(),
      },
      null,
      2,
    );
  }

  // --- Clone Detection Actions ---
  setCloneTypeFilter(filter: 'all' | CloneType): void {
    this.cloneTypeFilter.set(filter);
  }

  compareClones(groupId: string): CloneComparePayload | null {
    const group = this.clones().find((item) => item.id === groupId);
    if (!group || group.occurrences.length < 2) {
      return null;
    }
    const [left, right] = group.occurrences;
    return {
      groupId: group.id,
      cloneType: group.cloneType,
      leftPath: left.filePath,
      leftStartLine: left.startLine,
      leftContent: left.snippet,
      rightPath: right.filePath,
      rightStartLine: right.startLine,
      rightContent: right.snippet,
    };
  }

  // --- Dead Code Actions ---
  toggleDeadCodeSelection(id: string): void {
    this.deadCodeItems.update((prev) =>
      prev.map((item) => (item.id === id ? { ...item, selected: !item.selected } : item)),
    );
  }

  selectAllDeadCode(selected: boolean): void {
    this.deadCodeItems.update((prev) => prev.map((item) => ({ ...item, selected })));
  }

  removeDeadCodeItems(ids: readonly string[]): number {
    if (ids.length === 0) {
      return 0;
    }
    const idSet = new Set(ids);
    const before = this.deadCodeItems().length;
    this.deadCodeItems.update((prev) => prev.filter((item) => !idSet.has(item.id)));
    return before - this.deadCodeItems().length;
  }

  async safeDeleteItems(
    rows: readonly DeadCodeRow[],
    verifyCanDelete: (row: DeadCodeRow) => Promise<boolean> | boolean,
  ): Promise<{ readonly removedIds: readonly string[]; readonly blockedIds: readonly string[] }> {
    const removedIds: string[] = [];
    const blockedIds: string[] = [];
    for (const row of rows) {
      const canDelete = await Promise.resolve(verifyCanDelete(row));
      if (canDelete) {
        removedIds.push(row.id);
      } else {
        blockedIds.push(row.id);
      }
    }
    if (removedIds.length > 0) {
      this.removeDeadCodeItems(removedIds);
    }
    return { removedIds, blockedIds };
  }

  // --- Move Symbol Preview Actions ---
  createMoveSymbolPreview(
    symbolName: string,
    symbolKind: MoveSymbolPreviewItem['symbolKind'],
    sourceFile: string,
    targetFile: string,
    impactedFiles: readonly string[],
  ): MoveSymbolPreviewItem {
    const item: MoveSymbolPreviewItem = {
      id: this.nextId('move'),
      symbolName: symbolName.trim(),
      symbolKind,
      sourceFile,
      targetFile,
      visibilityAdjustment: 'Ensure export / pub visibility and rewrite workspace imports',
      updatedImportCount: impactedFiles.length,
      impactedFiles,
      applied: false,
    };
    this.moveSymbolPreviews.update((prev) => [item, ...prev]);
    return item;
  }

  applyMoveSymbolPreview(id: string): MoveSymbolPreviewItem | null {
    let appliedItem: MoveSymbolPreviewItem | null = null;
    this.moveSymbolPreviews.update((prev) =>
      prev.map((item) => {
        if (item.id !== id) {
          return item;
        }
        appliedItem = { ...item, applied: true };
        return appliedItem;
      }),
    );
    return appliedItem;
  }

  private nextId(prefix: string): string {
    this.seq += 1;
    return `${prefix}-${this.seq}`;
  }

  // --- Semantic Index, Embeddings & Hybrid Search (Prompt 016) ---
  async refreshSemanticStatus(workspaceRoot?: string): Promise<SemanticIndexStatus> {
    const root = (workspaceRoot ?? this.workspaceRoot()).trim();
    if (this.backend?.loadEmbeddingConfig) {
      try {
        const cfg = await this.backend.loadEmbeddingConfig();
        this.embeddingConfig.set(cfg);
      } catch {
        // Keep current config if unavailable.
      }
    }
    if (!this.backend?.getSemanticIndexStatus || !root) {
      return this.semanticStatus();
    }
    try {
      const status = await this.backend.getSemanticIndexStatus(root);
      this.semanticStatus.set(status);
      this.semanticError.set(null);
      return status;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.semanticError.set(msg);
      return this.semanticStatus();
    }
  }

  async saveEmbeddingConfig(config: EmbeddingConfig): Promise<EmbeddingConfig> {
    this.semanticError.set(null);
    if (!this.backend?.saveEmbeddingConfig) {
      this.embeddingConfig.set(config);
      this.semanticStatus.update((prev) => ({
        ...prev,
        provider: config.provider,
        model: config.model,
        cloudConsent: config.cloudEmbeddingsConsent,
        mode:
          config.provider === 'disabled' ||
          ((config.provider === 'openAi' || config.provider === 'gemini') &&
            !config.cloudEmbeddingsConsent)
            ? 'fts5Only'
            : prev.mode,
        reason:
          config.provider === 'disabled'
            ? 'Embeddings disabled - using FTS5 + symbol + import-graph retrieval.'
            : (config.provider === 'openAi' || config.provider === 'gemini') &&
                !config.cloudEmbeddingsConsent
              ? 'Cloud embeddings require explicit consent; using FTS5-only mode.'
              : prev.reason,
      }));
      return config;
    }
    const saved = await this.backend.saveEmbeddingConfig(config);
    this.embeddingConfig.set(saved);
    await this.refreshSemanticStatus();
    return saved;
  }

  async rebuildSemanticIndex(workspaceRoot?: string): Promise<SemanticIndexStatus> {
    const root = (workspaceRoot ?? this.workspaceRoot()).trim();
    this.isRebuildingSemantic.set(true);
    this.semanticError.set(null);
    try {
      if (!this.backend?.rebuildSemanticIndex || !root) {
        const cfg = this.embeddingConfig();
        if (this.isDesktopBacked) {
          const msg = !root
            ? 'Open a workspace first to rebuild the semantic index.'
            : 'Semantic index rebuild backend is unavailable.';
          this.semanticError.set(msg);
          const empty: SemanticIndexStatus = {
            mode: 'fts5Only',
            provider: cfg.provider,
            model: cfg.model,
            cloudConsent: cfg.cloudEmbeddingsConsent,
            totalChunks: 0,
            embeddedChunks: 0,
            pendingChunks: 0,
            vectorDimensions: 0,
            exactScanLimit: 50_000,
            reason: msg,
          };
          this.semanticStatus.set(empty);
          return empty;
        }
        const simulated: SemanticIndexStatus = {
          mode: 'fts5Only',
          provider: cfg.provider,
          model: cfg.model,
          cloudConsent: cfg.cloudEmbeddingsConsent,
          totalChunks: Math.max(this.indexedSymbols(), 12),
          embeddedChunks: 0,
          pendingChunks: Math.max(this.indexedSymbols(), 12),
          vectorDimensions: 0,
          exactScanLimit: 50_000,
          reason: 'Browser preview mode: FTS5 + symbol + import-graph active (no local Ollama).',
        };
        this.semanticStatus.set(simulated);
        return simulated;
      }
      const status = await this.backend.rebuildSemanticIndex(root, (ev) => {
        this.indexStatus.update((prev) => ({
          ...prev,
          isIndexing: ev.phase !== 'complete',
          indexedFiles: ev.processedFiles,
          totalFiles: Math.max(ev.totalFiles, ev.processedFiles),
          statusMessage:
            ev.phase === 'embedding'
              ? `Embedding chunks (${ev.processedFiles}) with ${ev.currentPath ?? this.embeddingConfig().model}...`
              : `Rebuilding index (${ev.phase}): ${ev.processedFiles}/${ev.totalFiles}`,
        }));
      });
      this.semanticStatus.set(status);
      if (this.backend.getIndexStats && root) {
        const st = await this.backend.getIndexStats(root);
        this.indexStatus.update((prev) => ({
          ...prev,
          indexedFiles: st.indexedFiles,
          totalFiles: Math.max(prev.totalFiles, st.indexedFiles),
          indexedSymbols: st.totalSymbols,
          indexedImports: st.totalImports,
          isIndexing: false,
          statusMessage: status.reason,
        }));
      }
      return status;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.semanticError.set(msg);
      throw err;
    } finally {
      this.isRebuildingSemantic.set(false);
    }
  }

  async runHybridSearch(
    query: string,
    limit = 10,
    pathPrefix?: string | null,
    contextFiles?: readonly string[],
  ): Promise<HybridSearchResult> {
    const root = this.workspaceRoot().trim();
    if (!this.backend?.hybridSearch || !root) {
      const empty: HybridSearchResult = {
        query,
        mode: 'fts5Only',
        model: this.embeddingConfig().model,
        hits: [],
        elapsedMs: 1,
        totalChunks: this.semanticStatus().totalChunks,
        embeddedChunks: this.semanticStatus().embeddedChunks,
        ignoredFiltered: 0,
        notice: 'Hybrid search requires an indexed workspace.',
      };
      this.lastHybridSearch.set(empty);
      return empty;
    }
    const res = await this.backend.hybridSearch(root, query, limit, pathPrefix, contextFiles);
    this.lastHybridSearch.set(res);
    return res;
  }
}
