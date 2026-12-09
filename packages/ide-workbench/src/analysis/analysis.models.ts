export type AnalysisPanelTab = 'metrics' | 'clones' | 'dead-code' | 'indexer';

export type MetricsHotspotFilter = 'all' | 'complex' | 'large' | 'lowMaintainability';

export type EmbeddingProviderKind = 'disabled' | 'ollama' | 'openAi' | 'gemini';

export type SemanticIndexMode = 'hybrid' | 'fts5Only';

export interface EmbeddingConfig {
  readonly provider: EmbeddingProviderKind;
  readonly endpoint: string;
  readonly model: string;
  readonly cloudEmbeddingsConsent: boolean;
  readonly batchSize: number;
}

export interface SemanticIndexStatus {
  readonly mode: SemanticIndexMode;
  readonly provider: EmbeddingProviderKind;
  readonly model: string;
  readonly cloudConsent: boolean;
  readonly totalChunks: number;
  readonly embeddedChunks: number;
  readonly pendingChunks: number;
  readonly vectorDimensions: number;
  readonly exactScanLimit: number;
  readonly reason: string;
}

export interface HybridSearchHit {
  readonly chunkId: string;
  readonly relPath: string;
  readonly symbolName?: string | null;
  readonly symbolKind?: string | null;
  readonly startLine: number;
  readonly endLine: number;
  readonly language: string;
  readonly snippet: string;
  readonly score: number;
  readonly ftsScore: number;
  readonly vectorScore?: number | null;
  readonly graphBoost: number;
  readonly matchReasons: readonly string[];
}

export interface HybridSearchResult {
  readonly query: string;
  readonly mode: SemanticIndexMode;
  readonly model: string;
  readonly hits: readonly HybridSearchHit[];
  readonly elapsedMs: number;
  readonly totalChunks: number;
  readonly embeddedChunks: number;
  readonly ignoredFiltered: number;
  readonly notice?: string | null;
}

export interface IndexStatusSummary {
  readonly indexedFiles: number;
  readonly totalFiles: number;
  readonly indexedSymbols: number;
  readonly indexedImports: number;
  readonly isIndexing: boolean;
  readonly paused: boolean;
  readonly cacheSizeMb: number;
  readonly cacheBudgetMb: number;
  readonly workerThreads: number;
  readonly lastIndexedAtIso: string;
  readonly statusMessage: string;
}

export interface CodeMetricRow {
  readonly id: string;
  readonly filePath: string;
  readonly symbolName: string;
  readonly language: string;
  readonly sloc: number;
  readonly totalLines: number;
  readonly cyclomaticComplexity: number;
  readonly cognitiveComplexity: number;
  readonly maxNestingDepth: number;
  readonly parameterCount: number;
  readonly maintainabilityIndex: number;
  readonly line: number;
}

export interface MetricsSummary {
  readonly totalSloc: number;
  readonly avgMaintainability: number;
  readonly maxCognitiveComplexity: number;
  readonly hotspotCount: number;
}

export type CloneType = 'type-1' | 'type-2';

export interface CloneOccurrence {
  readonly filePath: string;
  readonly startLine: number;
  readonly endLine: number;
  readonly snippet: string;
}

export interface CloneComparePayload {
  readonly groupId: string;
  readonly cloneType: CloneType;
  readonly leftPath: string;
  readonly leftStartLine: number;
  readonly leftContent: string;
  readonly rightPath: string;
  readonly rightStartLine: number;
  readonly rightContent: string;
}

export interface CloneGroupRow {
  readonly id: string;
  readonly cloneType: CloneType;
  readonly tokenCount: number;
  readonly lineCount: number;
  readonly similarityPct: number;
  readonly occurrences: readonly CloneOccurrence[];
  readonly refactoringHint: string;
}

export type DeadCodeKind =
  'unused-export' | 'unreachable-code' | 'orphan-file' | 'unused-dependency';

export interface DeadCodeRow {
  readonly id: string;
  readonly kind: DeadCodeKind;
  readonly symbolName: string;
  readonly filePath: string;
  readonly line: number;
  readonly reason: string;
  readonly confidence: 'high' | 'medium';
  readonly selected: boolean;
}

export interface MoveSymbolPreviewItem {
  readonly id: string;
  readonly symbolName: string;
  readonly symbolKind: 'function' | 'class' | 'type' | 'const' | 'interface';
  readonly sourceFile: string;
  readonly targetFile: string;
  readonly visibilityAdjustment: string;
  readonly updatedImportCount: number;
  readonly impactedFiles: readonly string[];
  readonly applied: boolean;
}

export interface AnalysisLocationEvent {
  readonly filePath: string;
  readonly line: number;
  readonly column?: number;
}
