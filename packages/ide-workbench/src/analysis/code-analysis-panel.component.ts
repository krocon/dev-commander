import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import {
  DataGridComponent,
  DcIconComponent,
  DcIconName,
  handleRovingTablistKeydown,
} from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px180,
  px220,
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  AnalysisLocationEvent,
  AnalysisPanelTab,
  CloneComparePayload,
  CloneGroupRow,
  CloneType,
  CodeMetricRow,
  DeadCodeRow,
  EmbeddingConfig,
  EmbeddingProviderKind,
  MetricsHotspotFilter,
} from './analysis.models';
import { CodeAnalysisService } from './code-analysis.service';

interface AnalysisTabDescriptor {
  readonly id: AnalysisPanelTab;
  readonly label: string;
  readonly icon: DcIconName;
}

const ANALYSIS_TABS: readonly AnalysisTabDescriptor[] = [
  { id: 'metrics', label: 'Metrics', icon: 'gauge' },
  { id: 'clones', label: 'Clones', icon: 'copy' },
  { id: 'dead-code', label: 'Dead Code', icon: 'trash' },
  { id: 'indexer', label: 'Indexer', icon: 'cpu' },
];

interface HotspotOption {
  readonly id: MetricsHotspotFilter;
  readonly label: string;
}

const HOTSPOT_OPTIONS: readonly HotspotOption[] = [
  { id: 'all', label: 'All' },
  { id: 'complex', label: 'Complex' },
  { id: 'large', label: 'Large Files' },
  { id: 'lowMaintainability', label: 'Low Maintainability' },
];

const CLONE_FILTERS: readonly ('all' | CloneType)[] = ['all', 'type-1', 'type-2'];

export interface AnalysisExportEvent {
  readonly filename: string;
  readonly format: 'csv' | 'json';
  readonly content: string;
  readonly mimeType: string;
}

@Component({
  selector: 'dc-code-analysis-panel',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-an-panel-host',
  },
  template: `
    <section
      class="dc-an-panel"
      aria-label="Code Metrics, Duplicate Clones, Dead Code, and Indexer"
    >
      <header class="dc-an-header">
        <div class="dc-an-title">
          <dc-icon name="gauge" [size]="15" tone="accent" />
          <span>Code Analysis &amp; Indexer</span>
          <span class="dc-an-pill"> MI Avg {{ store.metricsSummary().avgMaintainability }} </span>
          <span class="dc-an-pill dc-an-pill-warn">
            {{ store.metricsSummary().hotspotCount }} hotspots
          </span>
          <span class="dc-an-pill">
            {{ store.indexedFiles() }} files / {{ store.indexedSymbols() }} symbols
          </span>
        </div>

        @if (exportNotice()) {
          <span class="dc-an-status" role="status" aria-live="polite">
            <dc-icon name="check" [size]="12" tone="success" />
            <span>{{ exportNotice() }}</span>
          </span>
        }
      </header>

      <div class="dc-an-tabs" role="tablist" aria-label="Code analysis sections">
        @for (tab of tabs; track tab.id) {
          <button
            type="button"
            role="tab"
            class="dc-an-tab"
            [id]="'dc-an-tab-' + tab.id"
            [class.active]="activeTab() === tab.id"
            [attr.aria-selected]="activeTab() === tab.id"
            [attr.tabindex]="activeTab() === tab.id ? 0 : -1"
            [attr.aria-controls]="'dc-an-panel-' + tab.id"
            (click)="activeTab.set(tab.id)"
            (keydown)="onTabsKeydown($event)"
          >
            <dc-icon [name]="tab.icon" [size]="13" />
            <span>{{ tab.label }}</span>
            <span class="dc-an-badge">{{ tabBadge(tab.id) }}</span>
          </button>
        }
      </div>

      <div
        class="dc-an-body"
        role="tabpanel"
        [id]="'dc-an-panel-' + activeTab()"
        [attr.aria-labelledby]="'dc-an-tab-' + activeTab()"
      >
        @switch (activeTab()) {
          @case ('metrics') {
            <div class="dc-an-summary-grid">
              <div class="dc-an-stat">
                <span class="dc-an-stat-label">Total SLOC</span>
                <span class="dc-an-stat-value">{{ store.metricsSummary().totalSloc }}</span>
              </div>
              <div class="dc-an-stat">
                <span class="dc-an-stat-label">Avg Maintainability</span>
                <span class="dc-an-stat-value">
                  {{ store.metricsSummary().avgMaintainability }}/100
                </span>
              </div>
              <div class="dc-an-stat">
                <span class="dc-an-stat-label">Max Cognitive</span>
                <span class="dc-an-stat-value">
                  {{ store.metricsSummary().maxCognitiveComplexity }}
                </span>
              </div>
              <div class="dc-an-stat">
                <span class="dc-an-stat-label">Hotspots</span>
                <span class="dc-an-stat-value">{{ store.metricsSummary().hotspotCount }}</span>
              </div>
            </div>

            <div class="dc-an-toolbar dc-an-wrap">
              <div class="dc-an-row" role="group" aria-label="Filter metrics by hotspot category">
                @for (opt of hotspotOptions; track opt.id) {
                  <button
                    type="button"
                    class="dc-an-chip"
                    [class.active]="store.hotspotFilter() === opt.id"
                    [attr.aria-pressed]="store.hotspotFilter() === opt.id"
                    (click)="onHotspotFilter(opt.id)"
                  >
                    {{ opt.label }}
                  </button>
                }
              </div>

              <input
                type="search"
                class="dc-an-input"
                placeholder="Filter file, symbol, or language..."
                aria-label="Filter code metrics"
                [value]="store.metricsSearchQuery()"
                (input)="onMetricsSearch($event)"
              />

              @if (selectedMetric(); as metric) {
                <button
                  type="button"
                  class="dc-an-btn"
                  (click)="openLocation.emit({ filePath: metric.filePath, line: metric.line })"
                >
                  <dc-icon name="file-code" [size]="12" />
                  <span>Open</span>
                </button>
              }
              <button type="button" class="dc-an-btn" (click)="exportMetrics('csv')">
                <dc-icon name="download" [size]="12" />
                <span>CSV</span>
              </button>
              <button type="button" class="dc-an-btn" (click)="exportMetrics('json')">
                <dc-icon name="download" [size]="12" />
                <span>JSON</span>
              </button>
            </div>

            <div class="dc-an-grid-wrap">
              <dc-data-grid
                [tableModel]="metricsTableModel()"
                [tableOptions]="metricsTableOptions"
                ariaLabel="Code complexity and maintainability metrics table"
              />
            </div>
          }

          @case ('clones') {
            <div class="dc-an-toolbar dc-an-wrap">
              <div class="dc-an-row" role="group" aria-label="Filter duplicate clones by type">
                @for (kind of cloneFilters; track kind) {
                  <button
                    type="button"
                    class="dc-an-chip"
                    [class.active]="store.cloneTypeFilter() === kind"
                    [attr.aria-pressed]="store.cloneTypeFilter() === kind"
                    (click)="onCloneFilter(kind)"
                  >
                    {{ kind === 'all' ? 'All Clones' : kind.toUpperCase() }}
                  </button>
                }
              </div>

              @if (selectedClone(); as cloneGroup) {
                <button
                  type="button"
                  class="dc-an-btn dc-an-btn-accent"
                  (click)="triggerCompareClones(cloneGroup)"
                >
                  <dc-icon name="git-diff" [size]="12" />
                  <span>Compare Clones</span>
                </button>
                @if (cloneGroup.occurrences[0]; as firstOcc) {
                  <button
                    type="button"
                    class="dc-an-btn"
                    (click)="
                      openLocation.emit({ filePath: firstOcc.filePath, line: firstOcc.startLine })
                    "
                  >
                    <dc-icon name="file-code" [size]="12" />
                    <span>Open First</span>
                  </button>
                }
              }
            </div>

            <div class="dc-an-grid-wrap">
              <dc-data-grid
                [tableModel]="clonesTableModel()"
                [tableOptions]="clonesTableOptions"
                ariaLabel="Duplicate code clone groups table"
              />
            </div>

            @if (selectedClone(); as cloneGroup) {
              <div class="dc-an-hint-bar">
                <dc-icon name="info" [size]="13" tone="accent" />
                <span>
                  <strong>Refactoring hint ({{ cloneGroup.cloneType.toUpperCase() }}):</strong>
                  {{ cloneGroup.refactoringHint }}
                </span>
              </div>
            }
          }

          @case ('dead-code') {
            <div class="dc-an-toolbar dc-an-wrap">
              <button type="button" class="dc-an-btn" (click)="store.selectAllDeadCode(true)">
                <dc-icon name="check-square" [size]="12" />
                <span>Select All</span>
              </button>
              <button type="button" class="dc-an-btn" (click)="store.selectAllDeadCode(false)">
                <span>Clear</span>
              </button>
              @if (selectedDeadCodeRow(); as deadItem) {
                <button
                  type="button"
                  class="dc-an-btn"
                  (click)="openLocation.emit({ filePath: deadItem.filePath, line: deadItem.line })"
                >
                  <dc-icon name="file-code" [size]="12" />
                  <span>Open</span>
                </button>
              }
              <button
                type="button"
                class="dc-an-btn dc-an-btn-danger dc-an-push-right"
                [disabled]="store.selectedDeadCodeItems().length === 0"
                (click)="triggerSafeDelete()"
              >
                <dc-icon name="trash" [size]="12" />
                <span>Safe Delete ({{ store.selectedDeadCodeItems().length }})</span>
              </button>
            </div>

            <div
              class="dc-an-dead-checks"
              role="group"
              aria-label="Select dead code items for safe delete"
            >
              @for (item of store.deadCodeItems(); track item.id) {
                <label class="dc-an-check-pill" [for]="'dead-chk-' + item.id">
                  <input
                    [id]="'dead-chk-' + item.id"
                    type="checkbox"
                    [checked]="item.selected"
                    (change)="store.toggleDeadCodeSelection(item.id)"
                  />
                  <span class="dc-an-mono">{{ item.symbolName }}</span>
                </label>
              }
            </div>

            <div class="dc-an-grid-wrap">
              <dc-data-grid
                [tableModel]="deadCodeTableModel()"
                [tableOptions]="deadCodeTableOptions"
                ariaLabel="Dead code and unused exports table"
              />
            </div>
          }

          @case ('indexer') {
            <div class="dc-an-scroll">
              <div class="dc-an-summary-grid">
                <div class="dc-an-stat">
                  <span class="dc-an-stat-label">Indexed Files</span>
                  <span class="dc-an-stat-value">
                    {{ store.indexedFiles() }} / {{ store.indexStatus().totalFiles }}
                  </span>
                </div>
                <div class="dc-an-stat">
                  <span class="dc-an-stat-label">AST Symbols</span>
                  <span class="dc-an-stat-value">{{ store.indexedSymbols() }}</span>
                </div>
                <div class="dc-an-stat">
                  <span class="dc-an-stat-label">Import Edges</span>
                  <span class="dc-an-stat-value">{{ store.indexedImports() }}</span>
                </div>
                <div class="dc-an-stat">
                  <span class="dc-an-stat-label">Cache Budget</span>
                  <span class="dc-an-stat-value">
                    {{ store.indexStatus().cacheSizeMb }} / {{ store.indexStatus().cacheBudgetMb }}
                    MB
                  </span>
                </div>
              </div>

              <div class="dc-an-card">
                <div class="dc-an-card-top">
                  <div class="dc-an-row">
                    <dc-icon
                      [name]="store.paused() ? 'pause' : 'cpu'"
                      [tone]="store.paused() ? 'warning' : 'accent'"
                      [size]="14"
                    />
                    <span class="dc-an-card-title">{{ store.indexStatus().statusMessage }}</span>
                  </div>
                  <div class="dc-an-row">
                    <button type="button" class="dc-an-btn" (click)="store.togglePause()">
                      <dc-icon [name]="store.paused() ? 'play' : 'pause'" [size]="12" />
                      <span>{{ store.paused() ? 'Resume' : 'Pause' }}</span>
                    </button>
                    <button type="button" class="dc-an-btn" (click)="store.reindexWorkspace()">
                      <dc-icon name="refresh" [size]="12" />
                      <span>Reindex</span>
                    </button>
                    <button
                      type="button"
                      class="dc-an-btn dc-an-btn-danger"
                      (click)="triggerInvalidateCaches()"
                    >
                      <dc-icon name="trash" [size]="12" />
                      <span>Invalidate Caches</span>
                    </button>
                  </div>
                </div>

                <div
                  class="dc-an-progress-track"
                  role="progressbar"
                  aria-label="Workspace background indexing progress"
                  [attr.aria-valuenow]="store.indexProgressPct()"
                  aria-valuemin="0"
                  aria-valuemax="100"
                >
                  <div class="dc-an-progress-fill" [style.width.%]="store.indexProgressPct()"></div>
                </div>
              </div>

              <!-- Semantic Index & Hybrid Retrieval (Prompt 016) -->
              <div class="dc-an-card" data-testid="semantic-index-card">
                <div class="dc-an-card-top">
                  <div class="dc-an-row">
                    <dc-icon
                      name="sparkles"
                      [tone]="store.semanticStatus().mode === 'hybrid' ? 'success' : 'accent'"
                      [size]="14"
                    />
                    <span class="dc-an-card-title">Semantic Index &amp; Hybrid Retrieval</span>
                    <span
                      class="dc-an-pill"
                      [class.dc-an-pill-ok]="store.semanticStatus().mode === 'hybrid'"
                      data-testid="semantic-index-mode"
                    >
                      {{
                        store.semanticStatus().mode === 'hybrid'
                          ? 'Hybrid (FTS5 + Vectors + Graph)'
                          : 'FTS5-only'
                      }}
                    </span>
                  </div>
                  <div class="dc-an-row">
                    <button type="button" class="dc-an-btn" (click)="store.refreshSemanticStatus()">
                      <dc-icon name="refresh" [size]="12" />
                      <span>Refresh Status</span>
                    </button>
                    <button
                      type="button"
                      class="dc-an-btn dc-an-btn-accent"
                      data-testid="rebuild-semantic-index-btn"
                      [disabled]="store.isRebuildingSemantic()"
                      (click)="onRebuildSemanticIndex()"
                    >
                      <dc-icon name="refresh" [size]="12" />
                      <span>
                        {{
                          store.isRebuildingSemantic()
                            ? 'Rebuilding...'
                            : 'Rebuild Index (Index neu aufbauen)'
                        }}
                      </span>
                    </button>
                  </div>
                </div>

                <div class="dc-an-summary-grid">
                  <div class="dc-an-stat">
                    <span class="dc-an-stat-label">Code Chunks</span>
                    <span class="dc-an-stat-value" data-testid="semantic-total-chunks">
                      {{ store.semanticStatus().totalChunks }}
                    </span>
                  </div>
                  <div class="dc-an-stat">
                    <span class="dc-an-stat-label">Embedded Chunks</span>
                    <span class="dc-an-stat-value" data-testid="semantic-embedded-chunks">
                      {{ store.semanticStatus().embeddedChunks }}
                    </span>
                  </div>
                  <div class="dc-an-stat">
                    <span class="dc-an-stat-label">Model</span>
                    <span class="dc-an-stat-value dc-an-mono">
                      {{ store.semanticStatus().model || 'None (FTS5)' }}
                    </span>
                  </div>
                  <div class="dc-an-stat">
                    <span class="dc-an-stat-label">Exact Scan Cap</span>
                    <span class="dc-an-stat-value">
                      {{ store.semanticStatus().exactScanLimit }}
                    </span>
                  </div>
                </div>

                <p class="dc-an-muted" data-testid="semantic-status-reason">
                  {{ store.semanticStatus().reason }}
                </p>

                @if (store.semanticError(); as semErr) {
                  <p class="dc-an-muted" role="alert">{{ semErr }}</p>
                }

                <div class="dc-an-semantic-form">
                  <label class="dc-an-field" for="dc-an-emb-provider">
                    <span class="dc-an-stat-label">Embedding Provider</span>
                    <select
                      id="dc-an-emb-provider"
                      class="dc-an-input"
                      [value]="draftEmbeddingProvider()"
                      (change)="onEmbeddingProviderChange($event)"
                    >
                      <option value="ollama">Local Ollama (Default)</option>
                      <option value="disabled">Disabled (FTS5-only)</option>
                      <option value="openAi">OpenAI Cloud (Requires Consent)</option>
                      <option value="gemini">Google Gemini Cloud (Requires Consent)</option>
                    </select>
                  </label>
                  <label class="dc-an-field" for="dc-an-emb-endpoint">
                    <span class="dc-an-stat-label">Endpoint</span>
                    <input
                      id="dc-an-emb-endpoint"
                      type="text"
                      class="dc-an-input dc-an-mono"
                      [value]="draftEmbeddingEndpoint()"
                      (input)="onEmbeddingEndpointInput($event)"
                    />
                  </label>
                  <label class="dc-an-field" for="dc-an-emb-model">
                    <span class="dc-an-stat-label">Model</span>
                    <input
                      id="dc-an-emb-model"
                      type="text"
                      class="dc-an-input dc-an-mono"
                      [value]="draftEmbeddingModel()"
                      (input)="onEmbeddingModelInput($event)"
                    />
                  </label>
                </div>

                @if (
                  draftEmbeddingProvider() === 'openAi' || draftEmbeddingProvider() === 'gemini'
                ) {
                  <label class="dc-an-check-pill" for="dc-an-emb-consent">
                    <input
                      id="dc-an-emb-consent"
                      type="checkbox"
                      [checked]="draftCloudConsent()"
                      (change)="onCloudConsentChange($event)"
                    />
                    <span>
                      Explicitly allow sending code chunks to
                      {{ draftEmbeddingProvider() }} cloud embeddings API
                    </span>
                  </label>
                }

                <div class="dc-an-row">
                  <button
                    type="button"
                    class="dc-an-btn"
                    data-testid="save-embedding-config-btn"
                    (click)="onSaveEmbeddingConfig()"
                  >
                    <dc-icon name="check" [size]="12" />
                    <span>Save Embedding Settings</span>
                  </button>
                </div>

                <!-- Interactive Semantic / Hybrid Search Test Bar (Prompt 016) -->
                <div class="dc-an-hybrid-search" data-testid="semantic-hybrid-search-box">
                  <label class="dc-an-stat-label" for="dc-an-hybrid-query">
                    Test Semantic / Hybrid Search
                  </label>
                  <div class="dc-an-row">
                    <input
                      id="dc-an-hybrid-query"
                      type="search"
                      class="dc-an-input"
                      data-testid="semantic-hybrid-query-input"
                      placeholder="Query code chunks (FTS5 + vectors + import graph)..."
                      [value]="hybridSearchQuery()"
                      (input)="onHybridQueryInput($event)"
                      (keydown.enter)="onRunHybridSearch()"
                    />
                    <button
                      type="button"
                      class="dc-an-btn dc-an-btn-accent"
                      data-testid="semantic-hybrid-search-btn"
                      [disabled]="!hybridSearchQuery().trim() || hybridSearchBusy()"
                      (click)="onRunHybridSearch()"
                    >
                      <dc-icon name="search" [size]="12" />
                      <span>{{ hybridSearchBusy() ? 'Searching...' : 'Search' }}</span>
                    </button>
                  </div>
                  @if (store.lastHybridSearch(); as res) {
                    <div class="dc-an-hybrid-results" data-testid="semantic-hybrid-results">
                      <span class="dc-an-muted">
                        Mode: <strong>{{ res.mode }}</strong> · {{ res.hits.length }} hit(s) in
                        {{ res.elapsedMs }} ms
                        @if (res.notice) {
                          · {{ res.notice }}
                        }
                      </span>
                      @for (hit of res.hits; track hit.chunkId) {
                        <button
                          type="button"
                          class="dc-an-hybrid-hit"
                          data-testid="semantic-hybrid-hit"
                          (click)="
                            openLocation.emit({ filePath: hit.relPath, line: hit.startLine })
                          "
                        >
                          <span class="dc-an-mono">
                            {{ hit.relPath }}:{{ hit.startLine }}-{{ hit.endLine }}
                            @if (hit.symbolName) {
                              ({{ hit.symbolName }})
                            }
                          </span>
                          <span class="dc-an-muted">
                            score={{ hit.score.toFixed(4) }}
                            @if (hit.ftsScore !== null && hit.ftsScore !== undefined) {
                              · fts={{ hit.ftsScore.toFixed(2) }}
                            }
                            @if (hit.vectorScore !== null && hit.vectorScore !== undefined) {
                              · vec={{ hit.vectorScore.toFixed(3) }}
                            }
                            @if (hit.graphBoost > 0) {
                              · graph=+{{ hit.graphBoost.toFixed(4) }}
                            }
                          </span>
                        </button>
                      }
                    </div>
                  }
                </div>
              </div>

              <div class="dc-an-section">
                <h2 class="dc-an-h2">Move Symbol Refactoring Preview</h2>
                @for (preview of store.moveSymbolPreviews(); track preview.id) {
                  <div class="dc-an-card">
                    <div class="dc-an-card-top">
                      <span class="dc-an-card-title">
                        {{ preview.symbolKind }} {{ preview.symbolName }}
                      </span>
                      @if (preview.applied) {
                        <span class="dc-an-pill dc-an-pill-ok">Applied</span>
                      } @else {
                        <button
                          type="button"
                          class="dc-an-btn dc-an-btn-accent"
                          (click)="store.applyMoveSymbolPreview(preview.id)"
                        >
                          <dc-icon name="check" [size]="12" />
                          <span>Apply Move ({{ preview.updatedImportCount }} imports)</span>
                        </button>
                      }
                    </div>
                    <span class="dc-an-mono dc-an-muted">
                      {{ preview.sourceFile }} -> {{ preview.targetFile }}
                    </span>
                    <span class="dc-an-muted">{{ preview.visibilityAdjustment }}</span>
                  </div>
                }
              </div>
            </div>
          }
        }
      </div>
    </section>
  `,
  styles: `
    :host {
      display: block;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-an-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
    }

    .dc-an-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: wrap;
      flex-shrink: 0;
    }

    .dc-an-title,
    .dc-an-row,
    .dc-an-status {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-an-title {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-an-status {
      font-size: 11px;
      color: var(--dc-success);
    }

    .dc-an-pill {
      display: inline-flex;
      align-items: center;
      padding: 1px 7px;
      border-radius: 999px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      font-weight: 600;
    }

    .dc-an-pill-ok {
      border-color: var(--dc-success);
      color: var(--dc-success);
    }

    .dc-an-pill-warn {
      border-color: var(--dc-warning);
      background: color-mix(in oklab, var(--dc-warning) 16%, var(--dc-bg-surface));
      color: var(--dc-warning);
    }

    .dc-an-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      padding: 4px 8px 0;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
      flex-shrink: 0;
    }

    .dc-an-tab {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 5px 9px;
      border: 1px solid transparent;
      border-bottom: 2px solid transparent;
      border-radius: var(--dc-radius-sm) var(--dc-radius-sm) 0 0;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-an-tab:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-an-tab.active {
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      border-color: var(--dc-border-subtle);
      border-bottom-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-an-badge {
      padding: 0 5px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-an-body {
      flex: 1;
      min-height: 0;
      display: flex;
      flex-direction: column;
      overflow: hidden;
    }

    .dc-an-summary-grid {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(120px, 1fr));
      gap: 6px;
      padding: 8px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-an-stat {
      display: flex;
      flex-direction: column;
      gap: 2px;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
    }

    .dc-an-stat-label {
      font-size: 10px;
      text-transform: uppercase;
      color: var(--dc-text-muted);
    }

    .dc-an-stat-value {
      font-family: var(--dc-font-mono);
      font-size: 13px;
      font-weight: 700;
    }

    .dc-an-toolbar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 5px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-an-wrap {
      flex-wrap: wrap;
    }

    .dc-an-push-right {
      margin-left: auto;
    }

    .dc-an-input {
      flex: 1;
      min-width: 140px;
      height: 24px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
    }

    .dc-an-btn,
    .dc-an-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      min-height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-an-chip {
      color: var(--dc-text-muted);
    }

    .dc-an-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-an-btn-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-an-btn-danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-an-btn:hover:not(:disabled),
    .dc-an-chip:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-an-btn-accent:hover:not(:disabled) {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      filter: brightness(1.06);
    }

    .dc-an-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-an-tab:focus-visible,
    .dc-an-btn:focus-visible,
    .dc-an-chip:focus-visible,
    .dc-an-input:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-an-grid-wrap {
      flex: 1;
      min-height: 120px;
      overflow: hidden;
    }

    .dc-an-hint-bar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 10px;
      border-top: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 11px;
      flex-shrink: 0;
    }

    .dc-an-dead-checks {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      flex-shrink: 0;
    }

    .dc-an-check-pill {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 2px 8px;
      border-radius: 999px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-an-scroll {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      padding: 8px 10px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-an-section {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-an-h2 {
      margin: 0;
      font-size: 11px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      color: var(--dc-text-muted);
    }

    .dc-an-card {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
    }

    .dc-an-card-top {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-an-card-title {
      font-size: 12px;
      font-weight: 600;
    }

    .dc-an-progress-track {
      height: 6px;
      border-radius: 999px;
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border-subtle);
      overflow: hidden;
    }

    .dc-an-progress-fill {
      height: 100%;
      background: var(--dc-accent);
      transition: width 180ms ease;
    }

    .dc-an-mono {
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-an-muted {
      color: var(--dc-text-muted);
      font-size: 11px;
      margin: 0;
    }

    .dc-an-semantic-form {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
      gap: 6px;
    }

    .dc-an-field {
      display: flex;
      flex-direction: column;
      gap: 3px;
    }

    .dc-an-hybrid-search {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding-top: 8px;
      border-top: 1px solid var(--dc-border-subtle);
    }

    .dc-an-hybrid-results {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-an-hybrid-hit {
      display: flex;
      flex-direction: column;
      align-items: flex-start;
      gap: 2px;
      width: 100%;
      padding: 5px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
    }

    .dc-an-hybrid-hit:hover {
      background: var(--dc-bg-hover);
      border-color: var(--dc-accent);
    }
  `,
})
export class CodeAnalysisPanelComponent {
  readonly store = inject(CodeAnalysisService);

  readonly initialTab = input<AnalysisPanelTab>('metrics');

  readonly openLocation = output<AnalysisLocationEvent>();
  readonly compareClonesRequested = output<CloneComparePayload>();
  readonly safeDeleteRequested = output<readonly DeadCodeRow[]>();
  readonly invalidateCachesRequested = output<void>();
  readonly exportMetricsRequested = output<AnalysisExportEvent>();

  readonly tabs = ANALYSIS_TABS;
  readonly hotspotOptions = HOTSPOT_OPTIONS;
  readonly cloneFilters = CLONE_FILTERS;

  readonly activeTab = signal<AnalysisPanelTab>('metrics');
  readonly selectedMetricIndex = signal<number>(0);
  readonly selectedCloneIndex = signal<number>(0);
  readonly selectedDeadCodeIndex = signal<number>(0);
  readonly exportNotice = signal<string | null>(null);
  readonly draftEmbeddingProvider = signal<EmbeddingProviderKind>('ollama');
  readonly draftEmbeddingEndpoint = signal<string>('http://127.0.0.1:11434');
  readonly draftEmbeddingModel = signal<string>('nomic-embed-text');
  readonly draftCloudConsent = signal<boolean>(false);
  readonly hybridSearchQuery = signal<string>('');
  readonly hybridSearchBusy = signal<boolean>(false);

  readonly selectedMetric = computed<CodeMetricRow | null>(() => {
    const list = this.store.filteredMetrics();
    return list[this.selectedMetricIndex()] ?? list[0] ?? null;
  });

  readonly selectedClone = computed<CloneGroupRow | null>(() => {
    const list = this.store.filteredClones();
    return list[this.selectedCloneIndex()] ?? list[0] ?? null;
  });

  readonly selectedDeadCodeRow = computed<DeadCodeRow | null>(() => {
    const list = this.store.deadCodeItems();
    return list[this.selectedDeadCodeIndex()] ?? list[0] ?? null;
  });

  readonly metricsTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((idx) => {
    this.selectedMetricIndex.set(idx);
  });

  readonly metricsTableModel = computed<TableModelIf>(() => {
    const rows = this.store.filteredMetrics().map((row) => ({
      symbol: row.symbolName,
      file: `${row.filePath.split('/').pop() ?? row.filePath}:${row.line}`,
      lang: row.language,
      sloc: String(row.sloc),
      cyclo: String(row.cyclomaticComplexity),
      cognitive: String(row.cognitiveComplexity),
      nesting: String(row.maxNestingDepth),
      mi: `${row.maintainabilityIndex}/100`,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'symbol', headerLabel: 'Symbol / Scope', width: px180 }),
        ColumnDef.create({ property: 'file', headerLabel: 'File:Line', width: px180 }),
        ColumnDef.create({ property: 'lang', headerLabel: 'Lang', width: px90 }),
        ColumnDef.create({ property: 'sloc', headerLabel: 'SLOC', width: px70 }),
        ColumnDef.create({ property: 'cyclo', headerLabel: 'Cyclo', width: px70 }),
        ColumnDef.create({ property: 'cognitive', headerLabel: 'Cognitive', width: px80 }),
        ColumnDef.create({ property: 'nesting', headerLabel: 'Nest', width: px70 }),
        ColumnDef.create({ property: 'mi', headerLabel: 'Maintainability', width: px100 }),
      ],
    });
  });

  readonly clonesTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((idx) => {
    this.selectedCloneIndex.set(idx);
  });

  readonly clonesTableModel = computed<TableModelIf>(() => {
    const rows = this.store.filteredClones().map((group) => ({
      id: group.id,
      type: group.cloneType.toUpperCase(),
      tokens: String(group.tokenCount),
      lines: String(group.lineCount),
      similarity: `${group.similarityPct}%`,
      locations: group.occurrences
        .map(
          (occ) =>
            `${occ.filePath.split('/').pop() ?? occ.filePath}:${occ.startLine}-${occ.endLine}`,
        )
        .join(' <-> '),
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'id', headerLabel: 'Group', width: px80 }),
        ColumnDef.create({ property: 'type', headerLabel: 'Clone Type', width: px90 }),
        ColumnDef.create({ property: 'tokens', headerLabel: 'Tokens', width: px70 }),
        ColumnDef.create({ property: 'lines', headerLabel: 'Lines', width: px70 }),
        ColumnDef.create({ property: 'similarity', headerLabel: 'Match', width: px80 }),
        ColumnDef.create({ property: 'locations', headerLabel: 'Occurrences', width: px220 }),
      ],
    });
  });

  readonly deadCodeTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((idx) => {
    this.selectedDeadCodeIndex.set(idx);
  });

  readonly deadCodeTableModel = computed<TableModelIf>(() => {
    const rows = this.store.deadCodeItems().map((item) => ({
      selected: item.selected ? '[x]' : '[ ]',
      kind: item.kind,
      symbol: item.symbolName,
      location: `${item.filePath.split('/').pop() ?? item.filePath}:${item.line}`,
      confidence: item.confidence.toUpperCase(),
      reason: item.reason,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'selected', headerLabel: 'Pick', width: px70 }),
        ColumnDef.create({ property: 'kind', headerLabel: 'Category', width: px120 }),
        ColumnDef.create({ property: 'symbol', headerLabel: 'Symbol / Item', width: px180 }),
        ColumnDef.create({ property: 'location', headerLabel: 'Location', width: px180 }),
        ColumnDef.create({ property: 'confidence', headerLabel: 'Conf.', width: px80 }),
        ColumnDef.create({ property: 'reason', headerLabel: 'Reason', width: px220 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      this.activeTab.set(this.initialTab());
    });
    effect(() => {
      const cfg = this.store.embeddingConfig();
      this.draftEmbeddingProvider.set(cfg.provider);
      this.draftEmbeddingEndpoint.set(cfg.endpoint);
      this.draftEmbeddingModel.set(cfg.model);
      this.draftCloudConsent.set(cfg.cloudEmbeddingsConsent);
    });
    effect(() => {
      if (this.activeTab() === 'indexer') {
        void this.store.refreshSemanticStatus();
      }
    });
  }

  tabBadge(tab: AnalysisPanelTab): number {
    switch (tab) {
      case 'metrics':
        return this.store.filteredMetrics().length;
      case 'clones':
        return this.store.filteredClones().length;
      case 'dead-code':
        return this.store.deadCodeItems().length;
      case 'indexer':
        return this.store.indexProgressPct();
    }
  }

  onTabsKeydown(event: KeyboardEvent): void {
    handleRovingTablistKeydown(
      event,
      this.tabs.map((t) => t.id),
      this.activeTab(),
      (nextTab) => this.activeTab.set(nextTab),
    );
  }

  onHotspotFilter(filter: MetricsHotspotFilter): void {
    this.store.setHotspotFilter(filter);
    this.selectedMetricIndex.set(0);
  }

  onMetricsSearch(event: Event): void {
    const el = event.target as HTMLInputElement;
    this.store.setMetricsSearchQuery(el.value);
    this.selectedMetricIndex.set(0);
  }

  onCloneFilter(filter: 'all' | CloneType): void {
    this.store.setCloneTypeFilter(filter);
    this.selectedCloneIndex.set(0);
  }

  exportMetrics(format: 'csv' | 'json'): void {
    const content =
      format === 'csv' ? this.store.exportMetricsCsv() : this.store.exportMetricsJson();
    const mimeType = format === 'csv' ? 'text/csv;charset=utf-8' : 'application/json;charset=utf-8';
    const filename = `dev-commander-metrics-${Date.now()}.${format}`;
    this.exportMetricsRequested.emit({ filename, format, content, mimeType });
    this.exportNotice.set(`Exported ${filename} (${content.length} bytes)`);
  }

  triggerCompareClones(group: CloneGroupRow): void {
    const payload = this.store.compareClones(group.id);
    if (payload) {
      this.compareClonesRequested.emit(payload);
    }
  }

  triggerSafeDelete(): void {
    const selected = this.store.selectedDeadCodeItems();
    if (selected.length === 0) {
      return;
    }
    this.safeDeleteRequested.emit(selected);
    this.selectedDeadCodeIndex.set(0);
  }

  triggerInvalidateCaches(): void {
    this.store.invalidateCaches();
    this.invalidateCachesRequested.emit();
  }

  onEmbeddingProviderChange(event: Event): void {
    const provider = (event.target as HTMLSelectElement).value as EmbeddingProviderKind;
    this.draftEmbeddingProvider.set(provider);
    if (provider === 'ollama') {
      this.draftEmbeddingEndpoint.set('http://127.0.0.1:11434');
      if (!this.draftEmbeddingModel() || this.draftEmbeddingModel().includes('embedding')) {
        this.draftEmbeddingModel.set('nomic-embed-text');
      }
    } else if (provider === 'openAi') {
      this.draftEmbeddingEndpoint.set('https://api.openai.com/v1/embeddings');
      this.draftEmbeddingModel.set('text-embedding-3-small');
    } else if (provider === 'gemini') {
      this.draftEmbeddingEndpoint.set('https://generativelanguage.googleapis.com/v1beta');
      this.draftEmbeddingModel.set('text-embedding-004');
    }
  }

  onEmbeddingEndpointInput(event: Event): void {
    this.draftEmbeddingEndpoint.set((event.target as HTMLInputElement).value);
  }

  onEmbeddingModelInput(event: Event): void {
    this.draftEmbeddingModel.set((event.target as HTMLInputElement).value);
  }

  onCloudConsentChange(event: Event): void {
    this.draftCloudConsent.set((event.target as HTMLInputElement).checked);
  }

  async onSaveEmbeddingConfig(): Promise<void> {
    const current = this.store.embeddingConfig();
    const next: EmbeddingConfig = {
      ...current,
      provider: this.draftEmbeddingProvider(),
      endpoint: this.draftEmbeddingEndpoint().trim(),
      model: this.draftEmbeddingModel().trim(),
      cloudEmbeddingsConsent: this.draftCloudConsent(),
    };
    await this.store.saveEmbeddingConfig(next);
    this.exportNotice.set(`Saved embedding settings (${next.provider})`);
  }

  async onRebuildSemanticIndex(): Promise<void> {
    try {
      const st = await this.store.rebuildSemanticIndex();
      this.exportNotice.set(
        `Index rebuilt: ${st.totalChunks} chunks (${st.embeddedChunks} embedded, ${st.mode})`,
      );
    } catch (err) {
      this.exportNotice.set(`Rebuild failed: ${err instanceof Error ? err.message : String(err)}`);
    }
  }

  onHybridQueryInput(event: Event): void {
    this.hybridSearchQuery.set((event.target as HTMLInputElement).value);
  }

  async onRunHybridSearch(): Promise<void> {
    const q = this.hybridSearchQuery().trim();
    if (!q) {
      return;
    }
    this.hybridSearchBusy.set(true);
    try {
      await this.store.runHybridSearch(q, 10);
    } finally {
      this.hybridSearchBusy.set(false);
    }
  }

  private createRowSelectionOptions(
    onRowSelected: (rowIndex: number) => void,
  ): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          onRowSelected(indices[0]);
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
