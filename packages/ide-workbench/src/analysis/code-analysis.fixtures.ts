import {
  CloneGroupRow,
  CodeMetricRow,
  DeadCodeRow,
  IndexStatusSummary,
  MoveSymbolPreviewItem,
} from './analysis.models';

export const EMPTY_DESKTOP_INDEX_STATUS: IndexStatusSummary = {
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

export const INITIAL_INDEX_STATUS: IndexStatusSummary = {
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

export const INITIAL_METRICS: readonly CodeMetricRow[] = [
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

export const INITIAL_CLONES: readonly CloneGroupRow[] = [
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

export const INITIAL_DEAD_CODE: readonly DeadCodeRow[] = [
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

export const INITIAL_MOVE_SYMBOL_PREVIEWS: readonly MoveSymbolPreviewItem[] = [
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

export function escapeCsvCell(value: string | number): string {
  const text = String(value);
  if (text.includes(',') || text.includes('"') || text.includes('\n')) {
    return `"${text.replace(/"/g, '""')}"`;
  }
  return text;
}

export function isHotspotMetric(row: CodeMetricRow): boolean {
  return (
    row.cognitiveComplexity > 15 ||
    row.cyclomaticComplexity > 10 ||
    row.totalLines > 300 ||
    row.maintainabilityIndex < 65
  );
}
