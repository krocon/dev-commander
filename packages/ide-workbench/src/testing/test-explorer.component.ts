import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import {
  DataGridComponent,
  DcFileIconComponent,
  DcIconComponent,
  DcIconName,
  DcIconTone,
} from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px120,
  px140,
  px180,
  px220,
} from '@guiexpert/table';
import {
  TestDiffRequestEvent,
  TestExplorerTabId,
  TestFramework,
  TestLocationEvent,
  TestNode,
  TestStatus,
  TestStatusFilter,
} from './testing.models';
import {
  coverageTierFromPct,
  moveToolbarFocus,
  testStatusIconName,
  testStatusIconTone,
} from './testing-runners.helper';
import {
  FlattenedTestTreeRow,
  TestRunnerService,
  formatTestDuration,
  formatTestFrameworkLabel,
  formatUncoveredLinesSummary,
} from './testing.service';

interface FilterChipDescriptor {
  readonly id: TestStatusFilter;
  readonly label: string;
}

const FILTER_CHIPS: readonly FilterChipDescriptor[] = [
  { id: 'all', label: 'All' },
  { id: 'failed', label: 'Failed' },
  { id: 'skipped', label: 'Skipped' },
  { id: 'slow', label: 'Slow' },
];

const TEST_EXPLORER_TABS: readonly { readonly id: TestExplorerTabId; readonly label: string }[] = [
  { id: 'tests', label: 'Tests' },
  { id: 'coverage', label: 'Coverage' },
];

@Component({
  selector: 'dc-test-explorer',
  imports: [DataGridComponent, DcIconComponent, DcFileIconComponent],
  host: {
    class: 'dc-test-explorer-host',
  },
  template: `
    <section class="dc-test-panel" aria-label="Test Explorer and Code Coverage">
      <header class="dc-test-header">
        <div class="dc-title-group">
          <dc-icon name="flask" [size]="15" tone="accent" />
          <span class="dc-title">Test Explorer</span>

          <div class="dc-summary-pills" aria-label="Test summary counts">
            <span class="dc-stat-pill dc-stat-pass">
              <dc-icon name="test-pass" [size]="12" tone="success" />
              <span>{{ runner.counts().passed }}</span>
            </span>
            <span class="dc-stat-pill dc-stat-fail">
              <dc-icon name="test-fail" [size]="12" tone="danger" />
              <span>{{ runner.counts().failed }}</span>
            </span>
            <span class="dc-stat-pill dc-stat-skip">
              <dc-icon name="test-skip" [size]="12" tone="muted" />
              <span>{{ runner.counts().skipped }}</span>
            </span>
            @if (runner.flakyCount() > 0) {
              <span class="dc-stat-pill dc-stat-flaky" title="Tests with pass/fail transitions">
                <dc-icon name="warning" [size]="12" tone="warning" />
                <span>{{ runner.flakyCount() }} flaky</span>
              </span>
            }
          </div>
        </div>

        <div class="dc-header-right">
          <label class="dc-sr-only" for="dc-test-fw-select">Filter by test framework</label>
          <select
            id="dc-test-fw-select"
            class="dc-fw-select"
            aria-label="Filter by test framework"
            [value]="runner.frameworkFilter()"
            (change)="onFrameworkFilterChange($event)"
          >
            <option value="all">All Frameworks</option>
            @for (fw of runner.detectedFrameworks(); track fw.framework) {
              <option [value]="fw.framework">{{ frameworkLabel(fw.framework) }}</option>
            }
          </select>
        </div>
      </header>

      <div class="dc-primary-toolbar" role="toolbar" aria-label="Test execution controls">
        <button
          type="button"
          class="dc-action-btn dc-action-accent"
          [disabled]="runner.isRunning()"
          (click)="runner.runAll()"
          (keydown)="onToolbarKeydown($event)"
        >
          <dc-icon name="play" [size]="12" />
          <span>Run All</span>
        </button>

        <button
          type="button"
          class="dc-action-btn"
          data-testid="test-run-coverage"
          [disabled]="runner.isRunning()"
          title="Run tests and collect line/branch coverage"
          (click)="runner.runAll(true)"
          (keydown)="onToolbarKeydown($event)"
        >
          <dc-icon name="flask" [size]="12" tone="accent" />
          <span>Coverage</span>
        </button>

        <button
          type="button"
          class="dc-action-btn"
          data-testid="test-run-watch"
          [disabled]="runner.isRunning() || !runner.activeRunnerSupportsWatch()"
          [title]="
            runner.activeRunnerSupportsWatch()
              ? 'Run active runner in native watch mode'
              : 'Active runner does not support native watch mode (use Live Unit Testing)'
          "
          (click)="runner.runAll(false, true)"
          (keydown)="onToolbarKeydown($event)"
        >
          <dc-icon name="clock" [size]="12" tone="muted" />
          <span>Watch</span>
        </button>

        <button
          type="button"
          class="dc-action-btn"
          [disabled]="runner.isRunning() || runner.counts().failed === 0"
          (click)="runner.runFailed()"
          (keydown)="onToolbarKeydown($event)"
        >
          <dc-icon name="refresh" [size]="12" tone="danger" />
          <span>Run Failed</span>
        </button>

        @if (runner.isRunning()) {
          <button
            type="button"
            class="dc-action-btn dc-action-danger"
            (click)="runner.cancelActiveRun()"
            (keydown)="onToolbarKeydown($event)"
          >
            <dc-icon name="stop" [size]="12" tone="danger" />
            <span>Stop</span>
          </button>
        }

        <button
          type="button"
          class="dc-live-pill"
          [attr.aria-pressed]="runner.liveTestingEnabled()"
          title="Continuously re-run affected tests when workspace files change"
          (click)="runner.toggleLiveTesting()"
          (keydown)="onToolbarKeydown($event)"
        >
          <dc-icon
            name="record"
            [size]="12"
            [tone]="runner.liveTestingEnabled() ? 'success' : 'muted'"
          />
          <span>Live Unit Testing</span>
        </button>

        <span class="dc-toolbar-sep" role="separator" aria-orientation="vertical"></span>

        <div class="dc-chip-group" role="group" aria-label="Filter tests by status">
          @for (chip of filterChips; track chip.id) {
            <button
              type="button"
              class="dc-filter-chip"
              [attr.aria-pressed]="runner.statusFilter() === chip.id"
              [attr.data-filter]="chip.id"
              (click)="runner.setStatusFilter(chip.id)"
              (keydown)="onToolbarKeydown($event)"
            >
              <span>{{ chip.label }}</span>
              <span class="dc-chip-count">{{ filterChipCount(chip.id) }}</span>
            </button>
          }
        </div>

        <div class="dc-search-box">
          <dc-icon name="search" [size]="12" tone="muted" />
          <input
            type="search"
            class="dc-search-input"
            placeholder="Search tests or files..."
            aria-label="Search tests or files"
            [value]="runner.searchQuery()"
            (input)="onSearchInput($event)"
            (keydown.escape)="runner.setSearchQuery('')"
          />
        </div>
      </div>

      @if (runner.errorMessage(); as err) {
        <div class="dc-error-banner" role="alert">{{ err }}</div>
      }

      <div class="dc-tab-strip" role="tablist" aria-label="Test Explorer views">
        @for (tab of tabs; track tab.id) {
          <button
            type="button"
            role="tab"
            class="dc-tab-btn"
            [id]="'dc-test-tab-' + tab.id"
            [attr.aria-selected]="activeTab() === tab.id"
            [attr.tabindex]="activeTab() === tab.id ? 0 : -1"
            (click)="activeTab.set(tab.id)"
            (keydown)="onTablistKeydown($event)"
          >
            <span>{{ tab.label }}</span>
            <span class="dc-tab-count">{{ tabCount(tab.id) }}</span>
          </button>
        }
      </div>

      <div
        class="dc-tab-body"
        role="tabpanel"
        [attr.aria-labelledby]="'dc-test-tab-' + activeTab()"
      >
        @switch (activeTab()) {
          @case ('tests') {
            <div class="dc-tree-toolbar">
              <span class="dc-tree-meta">
                {{ runner.flattenedVisibleNodes().length }} item(s) shown
              </span>
              <div class="dc-tree-actions">
                <button
                  type="button"
                  class="dc-micro-btn"
                  title="Expand all nodes"
                  aria-label="Expand all test nodes"
                  (click)="runner.expandAll()"
                >
                  <dc-icon name="expand-all" [size]="13" tone="muted" />
                </button>
                <button
                  type="button"
                  class="dc-micro-btn"
                  title="Collapse all nodes"
                  aria-label="Collapse all test nodes"
                  (click)="runner.collapseAll()"
                >
                  <dc-icon name="collapse-all" [size]="13" tone="muted" />
                </button>
                <button
                  type="button"
                  class="dc-micro-btn"
                  title="Re-discover workspace tests"
                  aria-label="Refresh test discovery"
                  [disabled]="runner.loading()"
                  (click)="runner.discover(workspaceRoot())"
                >
                  <dc-icon name="refresh" [size]="13" tone="muted" [spin]="runner.loading()" />
                </button>
              </div>
            </div>

            <div class="dc-tests-split">
              <div class="dc-tree-scroll" role="tree" aria-label="Workspace test hierarchy">
                @if (runner.flattenedVisibleNodes().length === 0) {
                  <div class="dc-empty-state">
                    No tests match the active status or search filters.
                  </div>
                } @else {
                  @for (row of runner.flattenedVisibleNodes(); track row.node.id) {
                    <div
                      class="dc-tree-row"
                      role="treeitem"
                      [attr.aria-level]="row.depth + 1"
                      [attr.aria-expanded]="row.hasChildren ? row.expanded : null"
                      [attr.aria-selected]="runner.selectedNodeId() === row.node.id"
                      [class.selected]="runner.selectedNodeId() === row.node.id"
                      [style.padding-inline-start.px]="8 + row.depth * 14"
                    >
                      @if (row.hasChildren) {
                        <button
                          type="button"
                          class="dc-chevron-btn"
                          [attr.aria-label]="
                            (row.expanded ? 'Collapse ' : 'Expand ') + row.node.label
                          "
                          (click)="runner.toggleNodeExpanded(row.node.id)"
                        >
                          <dc-icon
                            [name]="row.expanded ? 'chevron-down' : 'chevron-right'"
                            [size]="12"
                            tone="muted"
                          />
                        </button>
                      } @else {
                        <span class="dc-chevron-spacer" aria-hidden="true"></span>
                      }

                      <dc-icon
                        [name]="statusIconName(row.node.status)"
                        [size]="13"
                        [tone]="statusIconTone(row.node.status)"
                        [spin]="row.node.status === 'running'"
                      />

                      @if (row.node.kind === 'file' && row.node.filePath) {
                        <dc-file-icon [path]="row.node.filePath" [size]="13" />
                      }

                      <button
                        type="button"
                        class="dc-tree-label-btn"
                        [title]="row.node.fullName"
                        (click)="onSelectTreeRow(row)"
                        (dblclick)="jumpToNode(row.node)"
                      >
                        <span class="dc-tree-label">{{ row.node.label }}</span>
                      </button>

                      @if (row.node.kind === 'package') {
                        <span class="dc-fw-badge">{{ frameworkLabel(row.node.framework) }}</span>
                      }

                      @if (row.flaky; as flakyInfo) {
                        @if (flakyInfo.stability === 'flaky') {
                          <span
                            class="dc-flaky-badge"
                            [title]="
                              'Flaky: ' +
                              flakyInfo.transitions +
                              ' transitions across ' +
                              flakyInfo.totalRuns +
                              ' runs'
                            "
                          >
                            Flaky
                          </span>
                        } @else if (flakyInfo.stability === 'regression') {
                          <span class="dc-regression-badge">Regression</span>
                        }
                      }

                      @if (formatDuration(row.node.durationMs); as dur) {
                        <span class="dc-duration-badge" [class.slow]="isSlowNode(row.node)">
                          {{ dur }}
                        </span>
                      }

                      <div class="dc-row-actions">
                        <button
                          type="button"
                          class="dc-micro-btn"
                          [title]="'Run ' + row.node.label"
                          [attr.aria-label]="'Run ' + row.node.label"
                          [disabled]="runner.isRunning()"
                          (click)="runner.runNode(row.node.id)"
                        >
                          <dc-icon name="play" [size]="11" tone="success" />
                        </button>
                        @if (
                          (row.node.kind === 'test' || row.node.kind === 'suite') &&
                          runner.runnerSupportsDebug(row.node.framework, row.node.runnerId)
                        ) {
                          <button
                            type="button"
                            class="dc-micro-btn"
                            [title]="'Debug ' + row.node.label"
                            [attr.aria-label]="'Debug ' + row.node.label"
                            (click)="debugNodeRequested.emit(row.node)"
                          >
                            <dc-icon name="debug" [size]="11" tone="accent" />
                          </button>
                        }
                        @if (row.node.status === 'failed' || row.node.status === 'error') {
                          <button
                            type="button"
                            class="dc-micro-btn"
                            data-testid="test-fix-with-agent"
                            [title]="'Fix failed test with Agent: ' + row.node.label"
                            [attr.aria-label]="'Fix failed test with Agent: ' + row.node.label"
                            (click)="fixWithAgentRequested.emit(row.node)"
                          >
                            <dc-icon name="bot" [size]="11" tone="warning" />
                          </button>
                        }
                        @if (row.node.filePath) {
                          <button
                            type="button"
                            class="dc-micro-btn"
                            [title]="'Jump to ' + row.node.filePath"
                            [attr.aria-label]="'Open source for ' + row.node.label"
                            (click)="jumpToNode(row.node)"
                          >
                            <dc-icon name="locate" [size]="11" tone="muted" />
                          </button>
                        }
                      </div>
                    </div>
                  }
                }
              </div>

              @if (inspectedFailureNode(); as failedNode) {
                <aside class="dc-failure-inspector" aria-label="Failure inspector">
                  <div class="dc-failure-header">
                    <div class="dc-failure-title-group">
                      <dc-icon name="test-fail" [size]="14" tone="danger" />
                      <strong class="dc-failure-name">{{ failedNode.fullName }}</strong>
                    </div>

                    <div class="dc-failure-actions">
                      <button
                        type="button"
                        class="dc-action-btn"
                        data-testid="test-inspector-fix-with-agent"
                        (click)="fixWithAgentRequested.emit(failedNode)"
                      >
                        <dc-icon name="bot" [size]="12" tone="warning" />
                        <span>Fix with Agent</span>
                      </button>
                      @if (failedNode.failure?.diff) {
                        <button
                          type="button"
                          class="dc-action-btn dc-action-accent"
                          (click)="openExpectedActualDiff(failedNode)"
                        >
                          <dc-icon name="git-diff" [size]="12" />
                          <span>Open Expected vs Actual Diff</span>
                        </button>
                      }
                      @if (failedNode.filePath) {
                        <button
                          type="button"
                          class="dc-action-btn"
                          (click)="jumpToNode(failedNode)"
                        >
                          Go to Test
                        </button>
                      }
                    </div>
                  </div>

                  @if (failedNode.failure; as detail) {
                    <div class="dc-failure-message">{{ detail.message }}</div>

                    @if (detail.diff; as diff) {
                      <div class="dc-diff-preview">
                        <div class="dc-diff-box dc-diff-expected">
                          <span class="dc-diff-box-title">Expected</span>
                          <pre class="dc-diff-code">{{ diff.expected }}</pre>
                        </div>
                        <div class="dc-diff-box dc-diff-actual">
                          <span class="dc-diff-box-title">Actual</span>
                          <pre class="dc-diff-code">{{ diff.actual }}</pre>
                        </div>
                      </div>
                    }

                    @if (detail.stackFrames.length > 0) {
                      <div class="dc-stack-section">
                        <span class="dc-stack-title">Stack Trace</span>
                        <ul class="dc-stack-list">
                          @for (frame of detail.stackFrames; track frame.raw) {
                            <li>
                              <button
                                type="button"
                                class="dc-stack-link"
                                (click)="
                                  emitLocation(
                                    frame.filePath,
                                    frame.line ?? 1,
                                    frame.column ?? 1,
                                    frame.functionName ?? undefined
                                  )
                                "
                              >
                                <span class="dc-stack-fn">
                                  {{ frame.functionName ?? 'anonymous' }}
                                </span>
                                <span class="dc-stack-loc">
                                  {{ frame.filePath }}:{{ frame.line ?? 1 }}:{{ frame.column ?? 1 }}
                                </span>
                              </button>
                            </li>
                          }
                        </ul>
                      </div>
                    }
                  }
                </aside>
              }
            </div>
          }

          @case ('coverage') {
            <div class="dc-coverage-bar">
              @if (runner.coverageReport(); as cov) {
                <div class="dc-cov-kpis" aria-label="Overall code coverage metrics">
                  <span class="dc-cov-kpi" [attr.data-tier]="coverageTier(cov.linePct)">
                    Lines {{ cov.linePct.toFixed(1) }}%
                  </span>
                  <span class="dc-cov-kpi" [attr.data-tier]="coverageTier(cov.branchPct)">
                    Branches {{ cov.branchPct.toFixed(1) }}%
                  </span>
                  <span class="dc-cov-kpi" [attr.data-tier]="coverageTier(cov.functionPct)">
                    Functions {{ cov.functionPct.toFixed(1) }}%
                  </span>
                </div>
              }

              <div class="dc-search-box">
                <dc-icon name="search" [size]="12" tone="muted" />
                <input
                  type="search"
                  class="dc-search-input"
                  placeholder="Filter coverage files..."
                  aria-label="Filter coverage files"
                  [value]="runner.coverageSearchQuery()"
                  (input)="onCoverageSearchInput($event)"
                  (keydown.escape)="runner.setCoverageSearchQuery('')"
                />
              </div>

              <button type="button" class="dc-action-btn" (click)="runner.refreshCoverage()">
                <dc-icon name="refresh" [size]="12" />
                <span>Refresh</span>
              </button>
            </div>

            <div class="dc-grid-wrapper">
              @if (runner.coverageRows().length === 0) {
                <div class="dc-empty-state">
                  No coverage data available. Run tests with coverage enabled to populate this grid.
                </div>
              } @else {
                <dc-data-grid
                  [tableModel]="coverageTableModel()"
                  [tableOptions]="coverageTableOptions"
                  ariaLabel="Code coverage summary table"
                />
              }
            </div>

            @if (runner.selectedCoverageRow(); as selRow) {
              <aside class="dc-cov-detail" aria-label="Selected file uncovered lines">
                <div class="dc-cov-detail-file">
                  <dc-file-icon [path]="selRow.filePath" [size]="14" />
                  <span class="dc-cov-detail-path">{{ selRow.filePath }}</span>
                  <span class="dc-cov-detail-metric">
                    {{ selRow.linesCovered }}/{{ selRow.linesTotal }} lines
                  </span>
                </div>

                <div class="dc-cov-uncovered-actions">
                  @if (selRow.uncoveredLines.length === 0) {
                    <span class="dc-cov-all-covered">100% line coverage</span>
                  } @else {
                    <span class="dc-cov-label">Uncovered:</span>
                    @for (ln of selRow.uncoveredLines.slice(0, 8); track ln) {
                      <button
                        type="button"
                        class="dc-line-pill"
                        (click)="emitLocation(selRow.filePath, ln, 1, 'Uncovered line ' + ln)"
                      >
                        L{{ ln }}
                      </button>
                    }
                    <button
                      type="button"
                      class="dc-action-btn dc-action-accent"
                      (click)="
                        emitLocation(
                          selRow.filePath,
                          selRow.firstUncoveredLine ?? 1,
                          1,
                          'First uncovered line'
                        )
                      "
                    >
                      Jump to Uncovered
                    </button>
                  }
                </div>
              </aside>
            }
          }
        }
      </div>

      <footer class="dc-test-footer" role="status" aria-live="polite">
        <span>{{ footerStatusText() }}</span>
        @if (runner.liveTestingEnabled()) {
          <span class="dc-footer-live"> Live Watch: {{ runner.liveTestingStatus() }} </span>
        }
      </footer>
    </section>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
      border: 0;
    }

    .dc-test-panel,
    .dc-tab-body,
    .dc-tests-split {
      display: flex;
      flex-direction: column;
      min-height: 0;
      overflow: hidden;
    }

    .dc-test-panel {
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      container-type: inline-size;
    }

    .dc-tab-body,
    .dc-tests-split {
      flex: 1;
    }

    .dc-test-header,
    .dc-primary-toolbar,
    .dc-tree-toolbar,
    .dc-coverage-bar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 6px;
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-test-header {
      justify-content: space-between;
      padding: 6px 10px;
      background: var(--dc-bg-header);
    }

    .dc-primary-toolbar {
      padding: 6px 10px;
      background: var(--dc-bg-surface);
    }

    .dc-tree-toolbar,
    .dc-coverage-bar {
      justify-content: space-between;
      padding: 4px 10px;
      background: var(--dc-bg-surface);
    }

    .dc-title-group,
    .dc-summary-pills,
    .dc-header-right,
    .dc-chip-group,
    .dc-tree-actions,
    .dc-row-actions,
    .dc-failure-actions,
    .dc-cov-kpis {
      display: inline-flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 5px;
    }

    .dc-title {
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-stat-pill,
    .dc-cov-kpi {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 600;
    }

    .dc-stat-pass,
    .dc-cov-kpi[data-tier='high'],
    .dc-cov-all-covered,
    .dc-footer-live {
      color: var(--dc-success);
    }

    .dc-cov-kpi[data-tier='high'] {
      border-color: var(--dc-success);
    }

    .dc-stat-fail,
    .dc-cov-kpi[data-tier='low'],
    .dc-failure-name {
      color: var(--dc-danger);
    }

    .dc-cov-kpi[data-tier='low'] {
      border-color: var(--dc-danger);
    }

    .dc-stat-skip,
    .dc-tree-meta,
    .dc-cov-detail-metric,
    .dc-cov-label,
    .dc-duration-badge {
      color: var(--dc-text-muted);
    }

    .dc-stat-flaky,
    .dc-cov-kpi[data-tier='mid'] {
      color: var(--dc-warning);
      border-color: var(--dc-warning);
    }

    .dc-fw-select {
      min-height: 24px;
      padding: 2px 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
    }

    .dc-toolbar-sep {
      width: 1px;
      height: 16px;
      border-inline-start: 1px solid var(--dc-border);
    }

    .dc-action-btn,
    .dc-live-pill,
    .dc-filter-chip {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      min-height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-action-btn:hover:not(:disabled),
    .dc-live-pill:hover,
    .dc-filter-chip:hover {
      background: var(--dc-bg-hover);
    }

    .dc-action-btn:disabled,
    .dc-micro-btn:disabled {
      opacity: 0.42;
      cursor: not-allowed;
    }

    .dc-action-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-action-danger {
      color: var(--dc-danger);
      border-color: var(--dc-danger);
    }

    .dc-live-pill {
      border-radius: 999px;
    }

    .dc-live-pill[aria-pressed='true'] {
      border-color: var(--dc-success);
      background: color-mix(in oklab, var(--dc-success) 15%, var(--dc-bg-surface));
      color: var(--dc-success);
      font-weight: 600;
    }

    .dc-filter-chip[aria-pressed='true'] {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-filter-chip[data-filter='failed'][aria-pressed='true'] {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-chip-count,
    .dc-tab-count {
      padding: 0 4px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-header);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-search-box {
      display: flex;
      align-items: center;
      gap: 5px;
      flex: 1;
      min-width: 130px;
      min-height: 24px;
      padding: 0 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .dc-search-input {
      flex: 1;
      min-width: 0;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      outline: none;
    }

    .dc-error-banner {
      padding: 5px 10px;
      font-size: 11px;
      color: var(--dc-danger);
      background: var(--ed-diff-removed);
      border-bottom: 1px solid var(--dc-danger);
      flex-shrink: 0;
    }

    .dc-tab-strip {
      display: flex;
      align-items: center;
      gap: 2px;
      padding: 4px 8px 0;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
      flex-shrink: 0;
    }

    .dc-tab-btn {
      position: relative;
      display: inline-flex;
      align-items: center;
      gap: 5px;
      min-height: 26px;
      padding: 4px 10px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm) var(--dc-radius-sm) 0 0;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 12px;
      cursor: pointer;
      white-space: nowrap;
      flex: none;
    }

    .dc-tab-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-tab-btn[aria-selected='true'] {
      color: var(--dc-text);
      background: var(--dc-bg-surface);
    }

    .dc-tab-btn[aria-selected='true']::after {
      content: '';
      position: absolute;
      inset: auto 0 0;
      border-block-end: 2px solid var(--dc-accent);
    }

    .dc-tree-meta {
      font-size: 11px;
    }

    .dc-tree-scroll {
      flex: 1;
      min-height: 80px;
      overflow-y: auto;
    }

    .dc-empty-state {
      padding: 18px 14px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-tree-row {
      display: flex;
      align-items: center;
      gap: 5px;
      min-height: 26px;
      padding-inline-end: 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 12px;
    }

    .dc-tree-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-tree-row.selected {
      background: var(--dc-bg-selected);
    }

    .dc-chevron-btn,
    .dc-micro-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 24px;
      min-height: 24px;
      padding: 0;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      cursor: pointer;
      flex: none;
    }

    .dc-chevron-btn:hover,
    .dc-micro-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
      border-color: var(--dc-border-subtle);
    }

    .dc-chevron-spacer {
      width: 24px;
      flex: none;
    }

    .dc-tree-label-btn {
      display: inline-flex;
      align-items: center;
      flex: 1;
      min-width: 0;
      min-height: 24px;
      padding: 0 2px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
      overflow: hidden;
    }

    .dc-tree-label {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-fw-badge,
    .dc-flaky-badge,
    .dc-regression-badge,
    .dc-duration-badge {
      padding: 0 5px;
      border-radius: var(--dc-radius-sm);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      white-space: nowrap;
      flex: none;
    }

    .dc-fw-badge {
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
    }

    .dc-flaky-badge {
      border: 1px solid var(--dc-warning);
      color: var(--dc-warning);
    }

    .dc-regression-badge {
      border: 1px solid var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-duration-badge.slow {
      color: var(--dc-warning);
      font-weight: 600;
    }

    .dc-failure-inspector {
      display: flex;
      flex-direction: column;
      gap: 6px;
      min-height: 110px;
      max-height: 55%;
      overflow-y: auto;
      padding: 8px 10px;
      background: var(--dc-bg-surface-alt);
      border-top: 2px solid var(--dc-danger);
      flex-shrink: 0;
    }

    @container (max-width: 360px) {
      .dc-tree-row {
        gap: 3px;
        padding-inline-end: 4px;
      }

      .dc-chevron-btn,
      .dc-chevron-spacer {
        min-width: 18px;
        width: 18px;
      }

      .dc-fw-badge,
      .dc-duration-badge {
        display: none;
      }

      .dc-tree-row .dc-row-actions {
        display: none;
      }

      .dc-tree-row:hover .dc-row-actions,
      .dc-tree-row:focus-within .dc-row-actions,
      .dc-tree-row.selected .dc-row-actions {
        display: inline-flex;
        flex-wrap: nowrap;
        flex-shrink: 0;
      }

      .dc-failure-actions .dc-action-btn {
        white-space: normal;
        text-align: left;
        line-height: 1.25;
        padding: 3px 6px;
      }
    }

    .dc-failure-header {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
    }

    .dc-failure-title-group {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .dc-failure-name {
      font-size: 12px;
      word-break: break-word;
    }

    .dc-failure-message {
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--ed-diff-removed);
      border: 1px solid color-mix(in oklab, var(--dc-danger) 40%, transparent);
      color: var(--dc-danger);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      white-space: pre-wrap;
    }

    .dc-diff-preview {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
      gap: 6px;
    }

    .dc-diff-box {
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      overflow: hidden;
    }

    .dc-diff-expected {
      background: var(--ed-diff-added);
    }

    .dc-diff-actual {
      background: var(--ed-diff-removed);
    }

    .dc-diff-box-title {
      display: block;
      padding: 2px 8px;
      font-size: 10px;
      font-weight: 600;
      text-transform: uppercase;
      color: var(--dc-text-muted);
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-diff-code {
      margin: 0;
      padding: 6px 8px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--ed-text);
      overflow-x: auto;
      white-space: pre-wrap;
    }

    .dc-stack-section {
      display: flex;
      flex-direction: column;
      gap: 3px;
    }

    .dc-stack-title {
      font-size: 10px;
      font-weight: 600;
      text-transform: uppercase;
      color: var(--dc-text-muted);
    }

    .dc-stack-list {
      list-style: none;
      margin: 0;
      padding: 0;
    }

    .dc-stack-link {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      width: 100%;
      min-height: 24px;
      padding: 2px 6px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      text-align: left;
      cursor: pointer;
    }

    .dc-stack-link:hover {
      background: var(--dc-bg-hover);
    }

    .dc-stack-fn {
      color: var(--syn-function);
    }

    .dc-stack-loc {
      color: var(--dc-accent);
      font-size: 10px;
    }

    .dc-grid-wrapper {
      flex: 1;
      min-height: 140px;
      position: relative;
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-cov-detail {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-top: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-cov-detail-file,
    .dc-cov-uncovered-actions {
      display: inline-flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 5px;
    }

    .dc-cov-detail-path {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 600;
    }

    .dc-cov-detail-metric,
    .dc-cov-label,
    .dc-cov-all-covered {
      font-size: 11px;
    }

    .dc-cov-all-covered,
    .dc-footer-live {
      font-weight: 600;
    }

    .dc-line-pill {
      min-height: 24px;
      padding: 0 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-danger);
      background: var(--ed-diff-removed);
      color: var(--dc-danger);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      cursor: pointer;
    }

    .dc-line-pill:hover {
      background: var(--dc-bg-hover);
    }

    .dc-test-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 3px 10px;
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--dc-bg-header);
      border-top: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    button:focus-visible,
    select:focus-visible,
    input:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 1px;
    }
  `,
})
export class TestExplorerComponent {
  readonly runner = inject(TestRunnerService);

  readonly autoInitialize = input<boolean>(true);
  readonly workspaceRoot = input<string | undefined>(undefined);

  readonly openLocation = output<TestLocationEvent>();
  readonly openDiffRequested = output<TestDiffRequestEvent>();
  readonly debugNodeRequested = output<TestNode>();
  readonly fixWithAgentRequested = output<TestNode>();

  readonly filterChips = FILTER_CHIPS;
  readonly tabs = TEST_EXPLORER_TABS;
  readonly activeTab = signal<TestExplorerTabId>('tests');

  readonly inspectedFailureNode = computed<TestNode | null>(() => {
    const selected = this.runner.selectedNode();
    if (selected?.failure) {
      return selected;
    }
    return null;
  });

  readonly footerStatusText = computed<string>(() => {
    if (this.runner.isRunning()) {
      return 'Running tests...';
    }
    const summary = this.runner.lastSummary();
    if (summary) {
      return `Last run: ${summary.passed}/${summary.total} passed, ${summary.failed} failed, ${summary.skipped} skipped (${formatTestDuration(summary.durationMs)})`;
    }
    const c = this.runner.counts();
    return `${c.total} tests discovered (${c.passed} passed, ${c.failed} failed, ${c.skipped} skipped)`;
  });

  readonly coverageTableOptions: Partial<TableOptions> = this.createCoverageSelectionOptions();

  readonly coverageTableModel = computed<TableModelIf>(() => {
    const rows = this.runner.coverageRows().map((row) => ({
      file: row.filePath,
      lines: `${row.linePct.toFixed(1)}% (${row.linesCovered}/${row.linesTotal})`,
      branches: `${row.branchPct.toFixed(1)}% (${row.branchesCovered}/${row.branchesTotal})`,
      functions: `${row.functionPct.toFixed(1)}% (${row.functionsCovered}/${row.functionsTotal})`,
      uncovered: formatUncoveredLinesSummary(row.uncoveredLines),
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'file', headerLabel: 'File', width: px220 }),
        ColumnDef.create({ property: 'lines', headerLabel: 'Lines %', width: px120 }),
        ColumnDef.create({ property: 'branches', headerLabel: 'Branches %', width: px120 }),
        ColumnDef.create({ property: 'functions', headerLabel: 'Functions %', width: px140 }),
        ColumnDef.create({ property: 'uncovered', headerLabel: 'Uncovered', width: px180 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      const root = this.workspaceRoot();
      if (this.autoInitialize()) {
        void this.runner.initialize(root);
      }
    });
  }

  frameworkLabel(framework: TestFramework): string {
    return formatTestFrameworkLabel(framework);
  }

  onFrameworkFilterChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as TestFramework | 'all';
    this.runner.setFrameworkFilter(value);
  }

  onSearchInput(event: Event): void {
    this.runner.setSearchQuery((event.target as HTMLInputElement).value);
  }

  onCoverageSearchInput(event: Event): void {
    this.runner.setCoverageSearchQuery((event.target as HTMLInputElement).value);
  }

  filterChipCount(filter: TestStatusFilter): number {
    const c = this.runner.counts();
    switch (filter) {
      case 'all':
        return c.total;
      case 'failed':
        return c.failed;
      case 'skipped':
        return c.skipped;
      case 'slow':
        return c.slow;
    }
  }

  tabCount(tabId: TestExplorerTabId): number {
    if (tabId === 'tests') {
      return this.runner.counts().total;
    }
    return this.runner.coverageRows().length;
  }

  onTablistKeydown(event: KeyboardEvent): void {
    const ids = this.tabs.map((t) => t.id);
    const idx = ids.indexOf(this.activeTab());
    if (idx < 0) {
      return;
    }
    let nextIdx: number | null = null;
    if (event.key === 'ArrowRight') {
      nextIdx = (idx + 1) % ids.length;
    } else if (event.key === 'ArrowLeft') {
      nextIdx = (idx - 1 + ids.length) % ids.length;
    } else if (event.key === 'Home') {
      nextIdx = 0;
    } else if (event.key === 'End') {
      nextIdx = ids.length - 1;
    }
    if (nextIdx !== null) {
      event.preventDefault();
      const target = ids[nextIdx];
      if (target) {
        this.activeTab.set(target);
        const tablist = (event.currentTarget as HTMLElement | null)?.closest('[role="tablist"]');
        const nextBtn = tablist?.querySelector<HTMLButtonElement>(`#dc-test-tab-${target}`);
        nextBtn?.focus();
      }
    }
  }

  onToolbarKeydown(event: KeyboardEvent): void {
    moveToolbarFocus(event);
  }

  statusIconName(status: TestStatus): DcIconName {
    return testStatusIconName(status);
  }

  statusIconTone(status: TestStatus): DcIconTone {
    return testStatusIconTone(status);
  }

  formatDuration(durationMs?: number | null): string {
    return formatTestDuration(durationMs);
  }

  isSlowNode(node: TestNode): boolean {
    return node.kind === 'test' && (node.durationMs ?? 0) >= this.runner.slowThresholdMs();
  }

  onSelectTreeRow(row: FlattenedTestTreeRow): void {
    this.runner.selectNode(row.node.id);
  }

  jumpToNode(node: TestNode): void {
    if (!node.filePath) {
      return;
    }
    this.emitLocation(
      node.filePath,
      node.failure?.line ?? node.line ?? 1,
      node.column ?? 1,
      node.fullName,
    );
  }

  openExpectedActualDiff(node: TestNode): void {
    const diff = node.failure?.diff;
    if (!diff) {
      return;
    }
    this.openDiffRequested.emit({
      testId: node.id,
      testName: node.fullName,
      filePath: node.filePath ?? null,
      line: node.failure?.line ?? node.line ?? null,
      expected: diff.expected,
      actual: diff.actual,
      operator: diff.operator ?? null,
      expectedTitle: `Expected (${node.label})`,
      actualTitle: `Actual (${node.label})`,
    });
  }

  coverageTier(pct: number): 'high' | 'mid' | 'low' {
    return coverageTierFromPct(pct);
  }

  emitLocation(filePath: string, line: number, column = 1, label?: string): void {
    this.openLocation.emit({ filePath, line, column, label });
  }

  private createCoverageSelectionOptions(): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length === 0) {
          return;
        }
        const row = this.runner.coverageRows()[indices[0]];
        if (!row) {
          return;
        }
        this.runner.selectCoverageFile(row.filePath);
        this.emitLocation(
          row.filePath,
          row.firstUncoveredLine ?? 1,
          1,
          `${row.filePath} (${row.linePct.toFixed(1)}% covered)`,
        );
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
