import type {
  CodeCloneGroup as RustCodeCloneGroup,
  DeadCodeIssue as RustDeadCodeIssue,
  FileMetricsSummary as RustFileMetricsSummary,
  IndexProgressEvent as RustIndexProgressEvent,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  EmbeddingConfig,
  HybridSearchResult,
  SemanticIndexStatus,
  ArchLevel,
  ArchitectureBackendApi,
  BackendArchGraphReport,
  BackendArchImpactReport,
  BackendArchRulesCheckResult,
  BackendFullTextQueryHit,
  BackendIndexProgressEvent,
  BackendIndexStats,
  BackendSymbolQueryHit,
  CloneGroupRow,
  CodeAnalysisBackendApi,
  CodeMetricRow,
  DeadCodeRow,
} from '@dev-commander/ide-workbench/tokens';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriCodeAnalysisBackend implements CodeAnalysisBackendApi {
  async startBackgroundIndex(
    workspaceRoot: string,
    onProgress: (event: BackendIndexProgressEvent) => void,
  ): Promise<string> {
    const onProgressChannel = createIpcChannel<RustIndexProgressEvent>((ev) => {
      onProgress({
        phase: ev.phase,
        processedFiles: ev.processedFiles,
        totalFiles: ev.totalFiles,
        currentPath: ev.currentFile ?? null,
      });
    });
    return invokeCommand<string>('index_start_background', {
      workspaceRoot,
      onProgress: onProgressChannel,
    });
  }

  async cancelBackgroundIndex(workspaceRoot: string): Promise<boolean> {
    return invokeCommand<boolean>('index_cancel_background', { workspaceRoot });
  }

  async getIndexStats(workspaceRoot: string): Promise<BackendIndexStats> {
    return invokeCommand<BackendIndexStats>('index_stats', { workspaceRoot });
  }

  async reindexWorkspace(workspaceRoot: string): Promise<BackendIndexStats> {
    return invokeCommand<BackendIndexStats>('index_workspace_summary', {
      workspaceRoot,
    });
  }

  async invalidateCaches(workspaceRoot: string): Promise<BackendIndexStats> {
    return invokeCommand<BackendIndexStats>('index_invalidate_caches', {
      workspaceRoot,
    });
  }

  async getSemanticIndexStatus(workspaceRoot: string): Promise<SemanticIndexStatus> {
    return invokeCommand<SemanticIndexStatus>('index_semantic_status', { workspaceRoot });
  }

  async loadEmbeddingConfig(): Promise<EmbeddingConfig> {
    return invokeCommand<EmbeddingConfig>('index_load_embedding_config');
  }

  async saveEmbeddingConfig(config: EmbeddingConfig): Promise<EmbeddingConfig> {
    return invokeCommand<EmbeddingConfig>('index_save_embedding_config', { config });
  }

  async rebuildSemanticIndex(
    workspaceRoot: string,
    onProgress: (event: BackendIndexProgressEvent) => void,
  ): Promise<SemanticIndexStatus> {
    const onProgressChannel = createIpcChannel<RustIndexProgressEvent>((ev) => {
      onProgress({
        phase: ev.phase,
        processedFiles: ev.processedFiles,
        totalFiles: ev.totalFiles,
        currentPath: ev.currentFile ?? null,
      });
    });
    return invokeCommand<SemanticIndexStatus>('index_rebuild_semantic', {
      workspaceRoot,
      onProgress: onProgressChannel,
    });
  }

  async hybridSearch(
    workspaceRoot: string,
    query: string,
    limit = 10,
    pathPrefix?: string | null,
    contextFiles?: readonly string[],
  ): Promise<HybridSearchResult> {
    return invokeCommand<HybridSearchResult>('index_hybrid_search', {
      workspaceRoot,
      query,
      limit,
      pathPrefix: pathPrefix ?? null,
      contextFiles: contextFiles ?? null,
    });
  }

  async searchSymbols(
    workspaceRoot: string,
    query: string,
    limit: number,
  ): Promise<readonly BackendSymbolQueryHit[]> {
    return invokeCommand<BackendSymbolQueryHit[]>('index_search_symbols', {
      workspaceRoot,
      query,
      limit,
    });
  }

  async searchFulltext(
    workspaceRoot: string,
    query: string,
    limit: number,
  ): Promise<readonly BackendFullTextQueryHit[]> {
    return invokeCommand<BackendFullTextQueryHit[]>('index_search_fulltext', {
      workspaceRoot,
      query,
      limit,
    });
  }

  async getWorkspaceMetrics(workspaceRoot: string): Promise<readonly CodeMetricRow[]> {
    const files = await invokeCommand<RustFileMetricsSummary[]>('analysis_workspace_metrics', {
      workspaceRoot,
    });
    const rows: CodeMetricRow[] = [];
    for (const file of files) {
      if (file.functions.length === 0) {
        rows.push({
          id: `met-${file.relPath}`,
          filePath: file.relPath,
          symbolName: file.relPath.split('/').pop() ?? file.relPath,
          language: file.language,
          sloc: file.sloc,
          totalLines: file.totalLines,
          cyclomaticComplexity: file.maxCyclomatic,
          cognitiveComplexity: file.maxCognitive,
          maxNestingDepth: 0,
          parameterCount: 0,
          maintainabilityIndex: Math.round(file.maintainabilityIndex),
          line: 1,
        });
      } else {
        for (const fn of file.functions) {
          rows.push({
            id: `met-${file.relPath}:${fn.startLine}:${fn.name}`,
            filePath: file.relPath,
            symbolName: fn.name,
            language: file.language,
            sloc: fn.lineCount,
            totalLines: file.totalLines,
            cyclomaticComplexity: fn.cyclomaticComplexity,
            cognitiveComplexity: fn.cognitiveComplexity,
            maxNestingDepth: fn.maxNesting,
            parameterCount: fn.paramCount,
            maintainabilityIndex: Math.round(file.maintainabilityIndex),
            line: fn.startLine,
          });
        }
      }
    }
    return rows;
  }

  async getCodeClones(workspaceRoot: string, minTokens = 25): Promise<readonly CloneGroupRow[]> {
    const groups = await invokeCommand<RustCodeCloneGroup[]>('analysis_code_clones', {
      workspaceRoot,
      minTokens,
    });
    return groups.map((g) => ({
      id: g.id,
      cloneType: g.cloneType === 'type1' ? 'type-1' : 'type-2',
      tokenCount: g.tokenCount,
      lineCount: g.lineCount,
      similarityPct: Math.round(g.similarity * 100),
      refactoringHint: `Extract shared helper (${g.instances.length} occurrences, ${g.tokenCount} tokens)`,
      occurrences: g.instances.map((i) => ({
        filePath: i.relPath,
        startLine: i.startLine,
        endLine: i.endLine,
        snippet: i.snippet,
      })),
    }));
  }

  async getDeadCode(workspaceRoot: string): Promise<readonly DeadCodeRow[]> {
    const issues = await invokeCommand<RustDeadCodeIssue[]>('analysis_dead_code', {
      workspaceRoot,
    });
    return issues.map((item, idx) => {
      const kindMap: Record<string, DeadCodeRow['kind']> = {
        unreachableCode: 'unreachable-code',
        unusedExport: 'unused-export',
        orphanFile: 'orphan-file',
        unusedDependency: 'unused-dependency',
      };
      return {
        id: `dead-live-${idx + 1}`,
        kind: kindMap[item.kind] ?? 'unused-export',
        symbolName: item.symbol ?? item.relPath.split('/').pop() ?? item.relPath,
        filePath: item.relPath,
        line: item.line,
        reason: item.message,
        confidence: item.confidence >= 0.8 ? 'high' : 'medium',
        selected: false,
      };
    });
  }
}

export class TauriArchitectureBackend implements ArchitectureBackendApi {
  async extractGraph(workspaceRoot: string, level: ArchLevel): Promise<BackendArchGraphReport> {
    switch (level) {
      case 'fileImports':
        return invokeCommand<BackendArchGraphReport>('arch_file_import_graph', { workspaceRoot });
      case 'typeComponent':
        return invokeCommand<BackendArchGraphReport>('arch_type_di_graph', { workspaceRoot });
      case 'externalDeps':
        return invokeCommand<BackendArchGraphReport>('arch_lockfile_graph', { workspaceRoot });
      case 'workspace':
      default:
        return invokeCommand<BackendArchGraphReport>('arch_extract_workspace_graph', {
          workspaceRoot,
        });
    }
  }

  async computeImpact(
    workspaceRoot: string,
    level: ArchLevel,
    nodeId: string,
  ): Promise<BackendArchImpactReport> {
    return invokeCommand<BackendArchImpactReport>('arch_impact_analysis', {
      workspaceRoot,
      level,
      nodeId,
    });
  }

  async checkRules(workspaceRoot: string, level: ArchLevel): Promise<BackendArchRulesCheckResult> {
    return invokeCommand<BackendArchRulesCheckResult>('arch_check_rules', {
      workspaceRoot,
      level,
    });
  }

  async exportGraph(report: BackendArchGraphReport, format: 'mermaid' | 'svg'): Promise<string> {
    return invokeCommand<string>('arch_export_graph', { report, format });
  }
}

export function createCodeAnalysisBackend(): CodeAnalysisBackendApi | null {
  return isDesktopRuntime() ? new TauriCodeAnalysisBackend() : null;
}

export function createArchitectureBackend(): ArchitectureBackendApi | null {
  return isDesktopRuntime() ? new TauriArchitectureBackend() : null;
}
