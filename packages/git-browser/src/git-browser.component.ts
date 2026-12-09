import {
  Component,
  DestroyRef,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import {
  DIFF_BACKEND_API,
  DiffInlineReviewComment,
  FileCompareComponent,
  FileCompareSaveEvent,
} from '@dev-commander/file-compare';
import {
  DataGridComponent,
  DcFileIconComponent,
  DcIconComponent,
  DcIconName,
  DcIconTone,
  ModalDialogComponent,
} from '@dev-commander/ui-kit';
import {
  AreaIdent,
  AreaModelIf,
  CellRendererIf,
  ColumnDef,
  GeMouseEvent,
  RendererCleanupFnType,
  Size,
  TableApi,
  TableFactory,
  TableModelIf,
  px120,
  px130,
  px400,
  px80,
} from '@guiexpert/table';
import {
  BlameLine,
  BranchRef,
  BranchTreeNode,
  ChangedFileEntry,
  CommitDetail,
  CommitFilter,
  CommitGraphRow,
  FileStatusKind,
  GIT_BACKEND_API,
  GitBranchReviewFinding,
  GitBranchReviewResult,
  GitConflictThreeWayPayload,
  GitExplainChangesResult,
  GitFileDiffPair,
  GitHunkPatchRequest,
  GitPrDescriptionResult,
  GitStatusSummary,
  RemoteInfo,
  ResetMode,
  StashEntry,
  WorkingTreeFile,
  WorktreeInfo,
  buildBranchTree,
} from './git-backend.api';
import { GitAdvancedPanelsComponent } from './git-advanced-panels.component';
import {
  GitFileHistoryTabComponent,
  GitHistoryRestoreEvent,
} from './git-file-history-tab.component';

export interface GitFileHistoryTabEntry {
  readonly id: string;
  readonly filePath: string;
  readonly title: string;
  readonly startLine: number | null;
  readonly endLine: number | null;
}

export type GitBrowserTab =
  'log' | 'commit' | 'worktrees' | 'stash' | 'changelists' | 'rebase' | 'prs';

export type WorkingPreviewMode = 'diff' | 'hunks' | 'blame';

interface FlatBranchTreeItem {
  readonly node: BranchTreeNode;
  readonly depth: number;
  readonly expanded: boolean;
}

interface CommitGridRow {
  readonly graph: string;
  readonly subject: string;
  readonly author: string;
  readonly date: string;
  readonly shortHash: string;
  readonly graphRow: CommitGraphRow;
  readonly incomingLanes: ReadonlySet<number>;
  readonly isHead: boolean;
}

interface ConfirmActionState {
  readonly title: string;
  readonly message: string;
  readonly confirmLabel: string;
  readonly run: () => Promise<void>;
}

interface VcsOperationItem {
  readonly id: string;
  readonly icon: DcIconName;
  readonly label: string;
  readonly shortcut: string;
  readonly description: string;
  readonly run: () => void;
}

const SVG_NS = 'http://www.w3.org/2000/svg';

const LANE_COLORS: readonly string[] = [
  'var(--dc-accent)',
  'var(--dc-success)',
  'var(--term-ansi-5)',
  'var(--dc-warning)',
  'var(--term-ansi-6)',
  'var(--dc-danger)',
  'var(--term-ansi-4)',
  'var(--term-ansi-2)',
];

const CONVENTIONAL_TEMPLATES: readonly { readonly prefix: string; readonly label: string }[] = [
  { prefix: 'feat: ', label: 'feat:' },
  { prefix: 'fix: ', label: 'fix:' },
  { prefix: 'refactor: ', label: 'refactor:' },
  { prefix: 'docs: ', label: 'docs:' },
  { prefix: 'test: ', label: 'test:' },
];

function laneColor(index: number): string {
  return LANE_COLORS[index % LANE_COLORS.length] ?? 'var(--dc-accent)';
}

function isCommitGridRow(value: unknown): value is CommitGridRow {
  return (
    typeof value === 'object' &&
    value !== null &&
    'graphRow' in value &&
    typeof (value as { graphRow?: unknown }).graphRow === 'object'
  );
}

const GRAPH_LANE_STEP = 12;
const GRAPH_PAD_X = 11;

/**
 * GuiExpert Table body cell renderer drawing the deterministic Metro branch graph using SVG
 * paths and theme CSS custom properties.
 */
class MetroGraphCellRenderer implements CellRendererIf {
  render(
    cellDiv: HTMLDivElement,
    rowIndex: number,
    _columnIndex: number,
    _areaIdent: AreaIdent,
    areaModel: AreaModelIf,
  ): RendererCleanupFnType | undefined {
    const rawRow: unknown = areaModel.getRowByIndex(rowIndex);
    if (!isCommitGridRow(rawRow)) {
      return undefined;
    }

    const row = rawRow.graphRow;
    const laneStep = GRAPH_LANE_STEP;
    const padX = GRAPH_PAD_X;
    const measuredRowH = areaModel.getRowHeight(rowIndex);
    const rowH = measuredRowH > 0 ? measuredRowH : 26;
    const midY = rowH / 2;
    const bleed = 0.5;

    let maxLane = row.lane;
    for (const active of row.activeLanes) {
      if (active > maxLane) {
        maxLane = active;
      }
    }
    for (const edge of row.edges) {
      if (edge.fromLane > maxLane) {
        maxLane = edge.fromLane;
      }
      if (edge.toLane > maxLane) {
        maxLane = edge.toLane;
      }
    }

    const width = Math.max(40, padX * 2 + (maxLane + 1) * laneStep);
    const svg = document.createElementNS(SVG_NS, 'svg');
    svg.classList.add('dc-gb-graph-svg');
    svg.setAttribute('width', String(width));
    svg.setAttribute('height', String(rowH));
    svg.setAttribute('viewBox', `0 0 ${width} ${rowH}`);
    svg.setAttribute('aria-hidden', 'true');
    svg.style.display = 'block';
    svg.style.height = '100%';
    svg.style.overflow = 'visible';

    // Track pass-through rails drawn in a single unbroken vertical segment from top to bottom.
    const drawnPassThroughLanes = new Set<number>();

    // Top half incoming rails ONLY for lanes connected from the previous row's outgoing edges
    // (prevents hanging top rails on branch heads below row 0).
    for (const activeLane of row.activeLanes) {
      if (!rawRow.incomingLanes.has(activeLane)) {
        continue;
      }
      const x = padX + activeLane * laneStep;
      const matchingEdge = row.edges.find(
        (e) => e.fromLane === activeLane && e.toLane === activeLane,
      );
      const color =
        activeLane === row.lane
          ? laneColor(row.colorIndex)
          : laneColor(matchingEdge?.colorIndex ?? activeLane);

      const isPassThrough = activeLane !== row.lane && matchingEdge !== undefined;
      if (isPassThrough) {
        drawnPassThroughLanes.add(activeLane);
      }

      const line = document.createElementNS(SVG_NS, 'line');
      line.setAttribute('x1', String(x));
      line.setAttribute('y1', String(-bleed));
      line.setAttribute('x2', String(x));
      line.setAttribute('y2', String(isPassThrough ? rowH + bleed : midY));
      line.setAttribute('stroke', color);
      line.setAttribute('stroke-width', '2');
      svg.appendChild(line);
    }

    // Outgoing downward rails & Bezier merge/fork connections.
    for (const edge of row.edges) {
      if (edge.fromLane === edge.toLane && drawnPassThroughLanes.has(edge.fromLane)) {
        continue;
      }
      const x1 = padX + edge.fromLane * laneStep;
      const x2 = padX + edge.toLane * laneStep;
      const color = laneColor(edge.colorIndex);

      if (edge.fromLane === edge.toLane) {
        const line = document.createElementNS(SVG_NS, 'line');
        line.setAttribute('x1', String(x1));
        line.setAttribute('y1', String(midY));
        line.setAttribute('x2', String(x2));
        line.setAttribute('y2', String(rowH + bleed));
        line.setAttribute('stroke', color);
        line.setAttribute('stroke-width', '2');
        svg.appendChild(line);
      } else {
        const path = document.createElementNS(SVG_NS, 'path');
        const d = `M ${x1} ${midY} C ${x1} ${rowH}, ${x2} ${midY}, ${x2} ${rowH} L ${x2} ${rowH + bleed}`;
        path.setAttribute('d', d);
        path.setAttribute('fill', 'none');
        path.setAttribute('stroke', color);
        path.setAttribute('stroke-width', '2');
        svg.appendChild(path);
      }
    }

    // Commit node dot (checked-out HEAD commit gets a concentric outer ring like WebStorm).
    const cx = padX + row.lane * laneStep;
    const nodeColor = laneColor(row.colorIndex);
    const isMerge = row.commit.parents.length > 1;
    if (rawRow.isHead) {
      const outerRing = document.createElementNS(SVG_NS, 'circle');
      outerRing.classList.add('dc-gb-head-ring');
      outerRing.setAttribute('cx', String(cx));
      outerRing.setAttribute('cy', String(midY));
      outerRing.setAttribute('r', '5.8');
      outerRing.setAttribute('fill', 'var(--dc-bg-surface)');
      outerRing.setAttribute('stroke', nodeColor);
      outerRing.setAttribute('stroke-width', '1.6');
      svg.appendChild(outerRing);

      const innerDot = document.createElementNS(SVG_NS, 'circle');
      innerDot.classList.add('dc-gb-head-dot');
      innerDot.setAttribute('cx', String(cx));
      innerDot.setAttribute('cy', String(midY));
      innerDot.setAttribute('r', '2.9');
      innerDot.setAttribute('fill', nodeColor);
      svg.appendChild(innerDot);
    } else {
      const circle = document.createElementNS(SVG_NS, 'circle');
      circle.setAttribute('cx', String(cx));
      circle.setAttribute('cy', String(midY));
      circle.setAttribute('r', isMerge ? '4.2' : '3.6');
      circle.setAttribute('fill', isMerge ? 'var(--dc-bg-surface)' : nodeColor);
      circle.setAttribute('stroke', nodeColor);
      circle.setAttribute('stroke-width', isMerge ? '2' : '1.4');
      svg.appendChild(circle);
    }

    cellDiv.replaceChildren(svg);
    return undefined;
  }
}

/**
 * GuiExpert Table body cell renderer showing Branch/Tag pills inline alongside the commit subject.
 */
class CommitSubjectCellRenderer implements CellRendererIf {
  constructor(
    private readonly getTagNames: () => ReadonlySet<string>,
    private readonly getRemoteNames: () => ReadonlySet<string>,
  ) {}

  render(
    cellDiv: HTMLDivElement,
    rowIndex: number,
    _columnIndex: number,
    _areaIdent: AreaIdent,
    areaModel: AreaModelIf,
    cellValue: unknown,
  ): RendererCleanupFnType | undefined {
    const rawRow: unknown = areaModel.getRowByIndex(rowIndex);
    const wrap = document.createElement('div');
    wrap.style.display = 'flex';
    wrap.style.alignItems = 'center';
    wrap.style.gap = '5px';
    wrap.style.padding = '0 6px 0 2px';
    wrap.style.height = '100%';
    wrap.style.overflow = 'hidden';
    wrap.style.whiteSpace = 'nowrap';

    const tagNames = this.getTagNames();
    const remoteNames = this.getRemoteNames();

    if (isCommitGridRow(rawRow) && rawRow.graphRow.commit.refs.length > 0) {
      const refs = rawRow.graphRow.commit.refs;
      const visibleRefs = refs.slice(0, 2);
      const hiddenRefs = refs.slice(2);
      for (const refName of visibleRefs) {
        const pill = document.createElement('span');
        pill.textContent = refName;
        pill.title = refName;
        pill.style.fontSize = '12px';
        pill.style.lineHeight = '17px';
        pill.style.padding = '0 5px';
        pill.style.borderRadius = '4px';
        pill.style.fontWeight = '600';
        pill.style.flexShrink = '0';
        pill.style.maxWidth = '104px';
        pill.style.overflow = 'hidden';
        pill.style.textOverflow = 'ellipsis';
        pill.style.border = '1px solid var(--dc-border)';

        if (refName === 'HEAD') {
          pill.style.background = 'var(--dc-accent)';
          pill.style.color = 'var(--dc-accent-fg)';
          pill.style.borderColor = 'var(--dc-accent)';
        } else if (remoteNames.has(refName)) {
          pill.style.background = 'var(--ed-diff-modified)';
          pill.style.color = 'var(--dc-text)';
        } else if (tagNames.has(refName)) {
          pill.style.background = 'var(--ed-diff-added)';
          pill.style.color = 'var(--dc-text)';
        } else {
          pill.style.background = 'var(--dc-bg-selected)';
          pill.style.color = 'var(--dc-text)';
        }
        wrap.appendChild(pill);
      }
      if (hiddenRefs.length > 0) {
        const more = document.createElement('span');
        more.textContent = `+${hiddenRefs.length}`;
        more.title = hiddenRefs.join(', ');
        more.style.fontSize = '11px';
        more.style.lineHeight = '17px';
        more.style.padding = '0 4px';
        more.style.borderRadius = '4px';
        more.style.fontWeight = '600';
        more.style.flexShrink = '0';
        more.style.background = 'var(--dc-bg-surface-alt)';
        more.style.color = 'var(--dc-text-muted)';
        more.style.border = '1px solid var(--dc-border-subtle)';
        wrap.appendChild(more);
      }
    }

    const subject = document.createElement('span');
    subject.textContent = typeof cellValue === 'string' ? cellValue : String(cellValue ?? '');
    subject.title = subject.textContent;
    subject.style.minWidth = '140px';
    subject.style.flex = '1 1 140px';
    subject.style.overflow = 'hidden';
    subject.style.textOverflow = 'ellipsis';
    subject.style.color = 'var(--dc-text)';
    wrap.appendChild(subject);

    cellDiv.replaceChildren(wrap);
    return undefined;
  }
}

function formatCompactTimestamp(iso: string): string {
  if (!iso) {
    return '';
  }
  return iso.replace('T', ' ').replace('Z', '').slice(0, 16);
}

function statusBadgeLetter(status: FileStatusKind): string {
  switch (status) {
    case 'added':
      return 'A';
    case 'deleted':
      return 'D';
    case 'renamed':
      return 'R';
    case 'untracked':
      return 'U';
    case 'conflicted':
      return 'C';
    case 'modified':
      return 'M';
  }
}

@Component({
  selector: 'dc-git-browser',
  imports: [
    DataGridComponent,
    DcFileIconComponent,
    DcIconComponent,
    FileCompareComponent,
    GitAdvancedPanelsComponent,
    GitFileHistoryTabComponent,
    ModalDialogComponent,
  ],
  host: {
    '(keydown)': 'onHostKeydown($event)',
  },
  template: `
    <section class="dc-gb-shell" aria-label="Git Browser">
      <!-- Top Bar: Mode Tabs + Active Branch + VCS Actions -->
      <header class="dc-gb-topbar">
        <div class="dc-gb-tabs" role="tablist" aria-label="Git Browser views">
          <button
            type="button"
            role="tab"
            class="dc-gb-tab"
            [class.active]="!activeHistoryTabId() && activeTab() === 'log'"
            [attr.aria-selected]="!activeHistoryTabId() && activeTab() === 'log'"
            (click)="setTab('log')"
          >
            <dc-icon name="history" [size]="14" />
            <span>Log</span>
          </button>
          <button
            type="button"
            role="tab"
            class="dc-gb-tab"
            [class.active]="!activeHistoryTabId() && activeTab() === 'commit'"
            [attr.aria-selected]="!activeHistoryTabId() && activeTab() === 'commit'"
            (click)="setTab('commit')"
          >
            <dc-icon name="git-commit" [size]="14" />
            <span>Changes</span>
            @if (dirtyCount() > 0) {
              <span class="dc-gb-badge">{{ dirtyCount() }}</span>
            }
          </button>
          <button
            type="button"
            role="tab"
            class="dc-gb-tab"
            [class.active]="!activeHistoryTabId() && activeTab() === 'worktrees'"
            [attr.aria-selected]="!activeHistoryTabId() && activeTab() === 'worktrees'"
            (click)="setTab('worktrees')"
          >
            <dc-icon name="layers" [size]="14" />
            <span>Worktrees</span>
            <span class="dc-gb-badge muted">{{ worktrees().length }}</span>
          </button>
          <button
            type="button"
            role="tab"
            class="dc-gb-tab"
            [class.active]="!activeHistoryTabId() && activeTab() === 'stash'"
            [attr.aria-selected]="!activeHistoryTabId() && activeTab() === 'stash'"
            (click)="setTab('stash')"
          >
            <dc-icon name="stash" [size]="14" />
            <span>Stash</span>
            @if (stashes().length > 0) {
              <span class="dc-gb-badge muted">{{ stashes().length }}</span>
            }
          </button>
          <button
            type="button"
            role="tab"
            class="dc-gb-tab"
            [class.active]="!activeHistoryTabId() && activeTab() === 'changelists'"
            [attr.aria-selected]="!activeHistoryTabId() && activeTab() === 'changelists'"
            (click)="setTab('changelists')"
          >
            <dc-icon name="layers" [size]="14" />
            <span>Shelf</span>
          </button>
          <button
            type="button"
            role="tab"
            class="dc-gb-tab"
            [class.active]="!activeHistoryTabId() && activeTab() === 'rebase'"
            [attr.aria-selected]="!activeHistoryTabId() && activeTab() === 'rebase'"
            (click)="setTab('rebase')"
          >
            <dc-icon name="git-merge" [size]="14" />
            <span>Rebase</span>
          </button>
          <button
            type="button"
            role="tab"
            class="dc-gb-tab"
            [class.active]="!activeHistoryTabId() && activeTab() === 'prs'"
            [attr.aria-selected]="!activeHistoryTabId() && activeTab() === 'prs'"
            (click)="setTab('prs')"
          >
            <dc-icon name="git-pull-request" [size]="14" />
            <span>PRs</span>
          </button>
          @for (histTab of fileHistoryTabs(); track histTab.id) {
            <div
              class="dc-gb-history-tab-wrap"
              [class.active]="activeHistoryTabId() === histTab.id"
            >
              <button
                type="button"
                role="tab"
                class="dc-gb-tab dc-gb-history-tab-btn"
                [class.active]="activeHistoryTabId() === histTab.id"
                [attr.aria-selected]="activeHistoryTabId() === histTab.id"
                [title]="'Git File History: ' + histTab.filePath"
                (click)="selectFileHistoryTab(histTab.id)"
              >
                <dc-icon name="history" [size]="13" />
                <span>{{ histTab.title }}</span>
              </button>
              <button
                type="button"
                class="dc-gb-tab-close"
                [attr.aria-label]="'Close ' + histTab.title"
                title="Close History Tab"
                (click)="closeFileHistoryTab(histTab.id)"
              >
                <dc-icon name="close" [size]="11" />
              </button>
            </div>
          }
        </div>

        <div class="dc-gb-top-actions">
          <span class="dc-gb-head-pill" title="Current checked-out branch">
            <dc-icon name="git-branch" [size]="13" [tone]="isGitRepo() ? 'accent' : 'muted'" />
            @if (isGitRepo()) {
              <span>HEAD: {{ status().branch ?? 'detached' }}</span>
            } @else {
              <span>No Git repo</span>
            }
          </span>
          @if (status().ahead > 0 || status().behind > 0) {
            <span class="dc-gb-sync-pill" title="Commits ahead / behind upstream">
              <dc-icon name="arrow-up" [size]="11" />
              <span>{{ status().ahead }}</span>
              <dc-icon name="arrow-down" [size]="11" />
              <span>{{ status().behind }}</span>
            </span>
          }
          @if (status().hasConflicts) {
            <span class="dc-gb-conflict-pill">
              <dc-icon name="warning" [size]="13" tone="danger" />
              <span>Conflicts</span>
            </span>
          }
          <button
            type="button"
            class="dc-gb-btn"
            (click)="fetchRemotes()"
            aria-label="Fetch remotes"
            title="Fetch --all --prune"
          >
            <dc-icon name="download" [size]="13" />
            <span>Fetch</span>
          </button>
          <button
            type="button"
            class="dc-gb-btn"
            (click)="pullChanges(false)"
            aria-label="Pull changes"
            title="Git Pull"
          >
            <dc-icon name="arrow-down" [size]="13" />
            <span>Pull</span>
          </button>
          <button
            type="button"
            class="dc-gb-btn"
            (click)="pushChanges(false)"
            aria-label="Push commits"
            title="Git Push"
          >
            <dc-icon name="upload" [size]="13" />
            <span>Push</span>
          </button>
          <button
            type="button"
            class="dc-gb-btn"
            (click)="refreshAll()"
            aria-label="Refresh Git repository"
            title="Refresh Git repository"
          >
            <dc-icon name="refresh" [size]="13" />
            <span>Refresh</span>
          </button>
          <button
            type="button"
            class="dc-gb-btn"
            data-testid="git-ai-pr-btn"
            [disabled]="!aiAvailable() || !isGitRepo() || aiBusy()"
            [title]="
              aiAvailable()
                ? 'Generate PR title and description from current branch diff'
                : aiDisabledHint()
            "
            (click)="generateAiPrDescription()"
          >
            <dc-icon name="sparkles" [size]="13" [tone]="aiAvailable() ? 'accent' : 'muted'" />
            <span>AI PR</span>
          </button>
          <button
            type="button"
            class="dc-gb-btn"
            data-testid="git-ai-review-btn"
            [disabled]="!aiAvailable() || !isGitRepo() || aiBusy()"
            [title]="aiAvailable() ? 'Run AI Code Review on current branch diff' : aiDisabledHint()"
            (click)="runAiBranchReview()"
          >
            <dc-icon name="sparkles" [size]="13" [tone]="aiAvailable() ? 'accent' : 'muted'" />
            <span>AI Review</span>
          </button>
          <button
            type="button"
            class="dc-gb-btn primary"
            (click)="openVcsPopup()"
            title="Open VCS Operations Popup (Ctrl+V)"
          >
            <dc-icon name="command" [size]="13" />
            <span>VCS Ops (Ctrl+V)</span>
          </button>
        </div>
      </header>

      @if (aiPanelMode(); as panelMode) {
        <section
          class="dc-gb-ai-panel"
          data-testid="git-ai-panel"
          aria-label="AI Git workflow output"
        >
          <div class="dc-gb-ai-panel-head">
            <span class="dc-gb-ai-panel-title">
              <dc-icon name="sparkles" [size]="13" tone="accent" />
              @if (panelMode === 'pr') {
                <span>AI Pull Request Description</span>
              } @else if (panelMode === 'explain') {
                <span>AI Explain Changes</span>
              } @else {
                <span>AI Branch Code Review</span>
              }
            </span>
            <div class="dc-gb-ai-panel-controls">
              @if (panelMode === 'pr' || panelMode === 'review') {
                <label class="dc-gb-ai-inline-field">
                  <span>Base:</span>
                  <input
                    type="text"
                    class="dc-gb-input compact"
                    [value]="aiBaseBranch()"
                    (input)="onAiBaseBranchInput($event)"
                    aria-label="Base branch for AI diff"
                  />
                </label>
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  [disabled]="!aiAvailable() || aiBusy()"
                  (click)="panelMode === 'pr' ? generateAiPrDescription() : runAiBranchReview()"
                >
                  <span>{{ aiBusy() ? 'Running...' : 'Re-run' }}</span>
                </button>
              } @else if (panelMode === 'explain') {
                <label class="dc-gb-ai-inline-field">
                  <span>Target:</span>
                  <input
                    type="text"
                    class="dc-gb-input compact"
                    [value]="aiExplainTarget()"
                    (input)="onAiExplainTargetInput($event)"
                    placeholder="HEAD or base..head"
                    aria-label="Commit or range to explain"
                  />
                </label>
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  [disabled]="!aiAvailable() || aiBusy() || !aiExplainTarget().trim()"
                  (click)="explainChangesWithAi(aiExplainTarget())"
                >
                  <span>{{ aiBusy() ? 'Explaining...' : 'Explain' }}</span>
                </button>
              }
              <button
                type="button"
                class="dc-gb-icon-btn"
                aria-label="Close AI Git panel"
                (click)="closeAiPanel()"
              >
                <dc-icon name="close" [size]="13" />
              </button>
            </div>
          </div>

          @if (aiBusy()) {
            <div class="dc-gb-ai-panel-body">
              <span class="dc-gb-ai-meta">Querying configured AI provider...</span>
            </div>
          } @else if (panelMode === 'pr' && aiPrResult(); as pr) {
            <div class="dc-gb-ai-panel-body">
              <div class="dc-gb-ai-meta">
                <span
                  >{{ pr.baseBranch }} -> {{ pr.headBranch }} ({{ pr.commitCount }} commits)</span
                >
                <span>{{ pr.providerLabel }} / {{ pr.model }}</span>
                @if (pr.excludedFiles > 0 || pr.redactedSecrets > 0) {
                  <span
                    >Filtered: {{ pr.excludedFiles }} files, {{ pr.redactedSecrets }} secrets</span
                  >
                }
              </div>
              <div class="dc-gb-ai-pr-title">{{ pr.title }}</div>
              <pre class="dc-gb-ai-pre">{{ pr.description }}</pre>
              <div class="dc-gb-ai-panel-actions">
                <button type="button" class="dc-gb-btn compact" (click)="copyAiPrText()">
                  <dc-icon name="copy" [size]="12" />
                  <span>Copy Title & Description</span>
                </button>
              </div>
            </div>
          } @else if (panelMode === 'explain' && aiExplainResult(); as exp) {
            <div class="dc-gb-ai-panel-body">
              <div class="dc-gb-ai-meta">
                <span>Target: {{ exp.target }}</span>
                <span>{{ exp.providerLabel }} / {{ exp.model }}</span>
              </div>
              <p class="dc-gb-ai-summary">{{ exp.summary }}</p>
              @if (exp.keyChanges.length > 0) {
                <div class="dc-gb-ai-list-label">Key Changes</div>
                <ul class="dc-gb-ai-list">
                  @for (item of exp.keyChanges; track item) {
                    <li>{{ item }}</li>
                  }
                </ul>
              }
              @if (exp.risks.length > 0) {
                <div class="dc-gb-ai-list-label">Risks / Review Notes</div>
                <ul class="dc-gb-ai-list">
                  @for (risk of exp.risks; track risk) {
                    <li>{{ risk }}</li>
                  }
                </ul>
              }
            </div>
          } @else if (panelMode === 'review' && aiReviewResult(); as rev) {
            <div class="dc-gb-ai-panel-body">
              <div class="dc-gb-ai-meta">
                <span>{{ rev.baseBranch }} -> {{ rev.headBranch }}</span>
                <span>{{ rev.findings.length }} findings</span>
                <span>{{ rev.providerLabel }} / {{ rev.model }}</span>
              </div>
              @if (rev.findings.length === 0) {
                <p class="dc-gb-ai-summary">No issues reported for this branch diff.</p>
              } @else {
                <div class="dc-gb-ai-findings">
                  @for (finding of rev.findings; track finding.id) {
                    <article class="dc-gb-ai-finding" data-testid="git-ai-review-finding">
                      <div class="dc-gb-ai-finding-head">
                        <span class="dc-gb-ai-sev" [attr.data-sev]="finding.severity">
                          {{ finding.severity }}
                        </span>
                        <span class="dc-gb-ai-cat">{{ finding.category }}</span>
                        <button
                          type="button"
                          class="dc-gb-link-btn"
                          (click)="openFileRequested.emit(finding.filePath)"
                        >
                          {{ finding.filePath }}:{{ finding.line }}
                        </button>
                        <button
                          type="button"
                          class="dc-gb-btn compact primary"
                          data-testid="git-ai-fix-with-agent-btn"
                          (click)="fixReviewFindingWithAgent(finding)"
                        >
                          <dc-icon name="sparkles" [size]="12" />
                          <span>Fix with Agent</span>
                        </button>
                      </div>
                      <div class="dc-gb-ai-finding-title">{{ finding.title }}</div>
                      <p class="dc-gb-ai-finding-msg">{{ finding.message }}</p>
                      @if (finding.suggestedFix) {
                        <pre class="dc-gb-ai-pre compact">{{ finding.suggestedFix }}</pre>
                      }
                    </article>
                  }
                </div>
              }
            </div>
          }
        </section>
      }

      @if (feedbackMessage()) {
        <div class="dc-gb-banner" [class.error]="feedbackError()" role="status" aria-live="polite">
          <span class="dc-gb-banner-text">
            <dc-icon
              [name]="feedbackError() ? 'error' : 'info'"
              [size]="14"
              [tone]="feedbackError() ? 'danger' : 'accent'"
            />
            <span>{{ feedbackMessage() }}</span>
          </span>
          <button
            type="button"
            class="dc-gb-icon-btn"
            aria-label="Dismiss notification"
            title="Dismiss notification"
            (click)="clearFeedback()"
          >
            <dc-icon name="close" [size]="13" />
          </button>
        </div>
      }

      @if (!isGitRepo()) {
        <div class="dc-gb-non-git-empty" role="status" aria-live="polite">
          <dc-icon name="git-branch" [size]="28" tone="muted" />
          <h3>Not a Git repository</h3>
          <p class="dc-gb-non-git-detail">
            {{
              nonGitReason() ||
                'The active folder does not contain a Git repository. Open a Git repository or initialize one from the terminal ("git init").'
            }}
          </p>
          @if (repoPath().trim()) {
            <button type="button" class="dc-gb-btn" (click)="refreshAll()">
              <dc-icon name="refresh" [size]="13" />
              <span>Retry</span>
            </button>
          }
        </div>
      }

      <!-- TAB 1: 3-COLUMN GIT LOG (img_git.png) -->
      @if (isGitRepo() && !activeHistoryTabId() && activeTab() === 'log') {
        <div
          class="dc-gb-log-layout"
          [style.--dc-gb-branch-w.px]="branchPaneWidth()"
          [style.--dc-gb-detail-w.px]="detailPaneWidth()"
        >
          <!-- Column 1: Searchable Branch / Tag Tree -->
          <aside class="dc-gb-branch-pane" aria-label="Branches and Tags">
            <div class="dc-gb-pane-header">
              <div class="dc-gb-search-box">
                <dc-icon name="search" [size]="13" tone="muted" />
                <input
                  #branchSearchInput
                  type="search"
                  class="dc-gb-input"
                  aria-label="Filter branches and tags"
                  placeholder="Search branches..."
                  [value]="branchSearch()"
                  (input)="onBranchSearchInput($event)"
                />
              </div>
              <button
                type="button"
                class="dc-gb-btn compact icon-only"
                aria-label="Create new branch"
                title="Create new branch"
                (click)="toggleNewBranchForm()"
              >
                <dc-icon name="plus" [size]="13" />
              </button>
            </div>

            @if (showNewBranchForm()) {
              <div class="dc-gb-inline-form">
                <input
                  #newBranchInput
                  type="text"
                  class="dc-gb-input"
                  aria-label="New branch name"
                  placeholder="feat/my-branch"
                  [value]="newBranchName()"
                  (input)="onNewBranchInput($event)"
                  (keydown.enter)="createNewBranch()"
                  (keydown.escape)="showNewBranchForm.set(false)"
                />
                <div class="dc-gb-inline-actions">
                  <button
                    type="button"
                    class="dc-gb-btn primary compact"
                    (click)="createNewBranch()"
                  >
                    <dc-icon name="check" [size]="12" />
                    <span>Create</span>
                  </button>
                  <button type="button" class="dc-gb-btn compact" (click)="toggleNewBranchForm()">
                    <dc-icon name="close" [size]="12" />
                    <span>Cancel</span>
                  </button>
                </div>
              </div>
            }

            <div class="dc-gb-branch-tree" role="tree" aria-label="Branch hierarchy">
              <div
                class="dc-gb-tree-item"
                role="treeitem"
                [attr.aria-selected]="selectedBranchFilter() === ''"
              >
                <button
                  type="button"
                  class="dc-gb-tree-row"
                  [class.selected]="selectedBranchFilter() === ''"
                  (click)="selectBranchFilter('')"
                >
                  <dc-icon name="git-branch" [size]="14" tone="muted" />
                  <span class="dc-gb-tree-label">All Branches</span>
                  <span class="dc-gb-tree-meta">{{ branches().length }}</span>
                </button>
              </div>

              @for (item of visibleBranchTree(); track item.node.id) {
                <div
                  class="dc-gb-tree-item"
                  role="treeitem"
                  [attr.aria-selected]="
                    !item.node.isFolder && selectedBranchFilter() === (item.node.fullName ?? '')
                  "
                  [attr.aria-expanded]="item.node.isFolder ? item.expanded : null"
                  [style.padding-left.px]="4 + item.depth * 12"
                >
                  @if (item.node.isFolder) {
                    <button
                      type="button"
                      class="dc-gb-tree-row folder"
                      (click)="toggleBranchFolder(item.node.id)"
                    >
                      <dc-icon
                        [name]="item.expanded ? 'chevron-down' : 'chevron-right'"
                        [size]="13"
                        tone="muted"
                      />
                      <dc-icon
                        [name]="branchNodeIcon(item.node, item.expanded)"
                        [size]="14"
                        [tone]="branchNodeTone(item.node)"
                      />
                      <span class="dc-gb-tree-label">{{ item.node.label }}</span>
                      <span class="dc-gb-tree-meta">{{ item.node.children.length }}</span>
                    </button>
                  } @else {
                    <button
                      type="button"
                      class="dc-gb-tree-row leaf"
                      [class.selected]="selectedBranchFilter() === (item.node.fullName ?? '')"
                      [class.head]="item.node.isHead"
                      (click)="selectBranchFilter(item.node.fullName ?? '')"
                    >
                      @if (item.node.isHead) {
                        <span
                          class="dc-gb-head-circle"
                          aria-hidden="true"
                          title="Checked-out branch (HEAD)"
                        ></span>
                      }
                      <dc-icon
                        [name]="branchNodeIcon(item.node, false)"
                        [size]="14"
                        [tone]="branchNodeTone(item.node)"
                      />
                      <span class="dc-gb-tree-label">{{ item.node.label }}</span>
                    </button>
                    @if (item.node.kind === 'local' && !item.node.isHead && item.node.fullName) {
                      <div class="dc-gb-tree-actions" role="group" aria-label="Branch actions">
                        <button
                          type="button"
                          class="dc-gb-tree-action"
                          title="Checkout {{ item.node.fullName }}"
                          (click)="checkoutBranch(item.node.fullName)"
                        >
                          Checkout
                        </button>
                        <button
                          type="button"
                          class="dc-gb-tree-action"
                          title="Merge {{ item.node.fullName }} into HEAD"
                          (click)="mergeSelectedBranch(item.node.fullName)"
                        >
                          Merge
                        </button>
                        <button
                          type="button"
                          class="dc-gb-tree-action"
                          title="Delete branch {{ item.node.fullName }}"
                          (click)="requestDeleteBranch(item.node.fullName)"
                        >
                          Del
                        </button>
                      </div>
                    }
                    @if (item.node.kind === 'tag' && item.node.fullName) {
                      <div class="dc-gb-tree-actions" role="group" aria-label="Tag actions">
                        <button
                          type="button"
                          class="dc-gb-tree-action"
                          title="Delete tag {{ item.node.fullName }}"
                          (click)="deleteTag(item.node.fullName)"
                        >
                          Del
                        </button>
                      </div>
                    }
                  }
                </div>
              }
            </div>
          </aside>

          <div
            class="dc-gb-sash dc-gb-sash-branch"
            role="separator"
            tabindex="0"
            aria-label="Resize branches pane"
            aria-orientation="vertical"
            [attr.aria-valuenow]="branchPaneWidth()"
            aria-valuemin="140"
            aria-valuemax="520"
            (pointerdown)="startPaneResize($event, 'branch')"
            (dblclick)="branchPaneWidth.set(230)"
            (keydown)="onPaneSashKeydown($event, 'branch')"
          ></div>

          <!-- Column 2: Filter Bar + Virtualized GuiExpert Table Commit Graph -->
          <div class="dc-gb-center-pane">
            <div class="dc-gb-filter-bar" role="search" aria-label="Filter commits">
              <div class="dc-gb-search-box filter-text">
                <dc-icon name="search" [size]="13" tone="muted" />
                <input
                  type="search"
                  class="dc-gb-input"
                  aria-label="Filter commits by text or hash"
                  placeholder="Text or hash"
                  [value]="filterText()"
                  (input)="onFilterTextInput($event)"
                />
              </div>
              <button
                type="button"
                class="dc-gb-toggle-btn"
                [class.active]="filterRegex()"
                [attr.aria-pressed]="filterRegex()"
                aria-label="Use regular expression"
                title="Use regular expression"
                (click)="toggleFilterRegex()"
              >
                <dc-icon name="regex" [size]="13" />
              </button>
              <button
                type="button"
                class="dc-gb-toggle-btn"
                [class.active]="filterCaseSensitive()"
                [attr.aria-pressed]="filterCaseSensitive()"
                aria-label="Match case"
                title="Match case"
                (click)="toggleFilterCase()"
              >
                <dc-icon name="case-sensitive" [size]="13" />
              </button>

              <select
                class="dc-gb-select"
                aria-label="Filter by branch"
                [value]="selectedBranchFilter()"
                (change)="onBranchSelectChange($event)"
              >
                <option value="">Branch: All</option>
                @for (br of branches(); track br.kind + ':' + br.name) {
                  <option [value]="br.name">{{ br.name }}</option>
                }
              </select>

              <select
                class="dc-gb-select"
                aria-label="Filter by author"
                [value]="filterAuthor()"
                (change)="onAuthorSelectChange($event)"
              >
                <option value="">User: All</option>
                @for (author of uniqueAuthors(); track author) {
                  <option [value]="author">{{ author }}</option>
                }
              </select>

              @if (filterFilePath()) {
                <span class="dc-gb-file-filter-chip" title="Filtered by file history">
                  <span>File: {{ filterFilePath() }}</span>
                  <button
                    type="button"
                    class="dc-gb-chip-clear"
                    aria-label="Clear file history filter"
                    (click)="filterFilePath.set('')"
                  >
                    <dc-icon name="close" [size]="11" />
                  </button>
                </span>
              }

              @if (hasActiveFilters()) {
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  title="Clear commit filters"
                  (click)="clearFilters()"
                >
                  <dc-icon name="close" [size]="12" />
                  <span>Clear</span>
                </button>
              }

              <span class="dc-gb-count">{{ commitRows().length }} commits</span>
              @if (hasMoreCommits()) {
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  title="Load 500 more commits"
                  (click)="loadMoreCommits()"
                >
                  <span>Load More</span>
                </button>
              }
            </div>

            <div class="dc-gb-grid-host">
              <dc-data-grid
                [tableModel]="commitTableModel()"
                [tableOptions]="commitTableOptions"
                ariaLabel="Git commit log with Metro branch graph"
                [(tableApi)]="commitTableApi"
              />
            </div>
          </div>

          <div
            class="dc-gb-sash dc-gb-sash-detail"
            role="separator"
            tabindex="0"
            aria-label="Resize commit details pane"
            aria-orientation="vertical"
            [attr.aria-valuenow]="detailPaneWidth()"
            aria-valuemin="200"
            aria-valuemax="680"
            (pointerdown)="startPaneResize($event, 'detail')"
            (dblclick)="detailPaneWidth.set(360)"
            (keydown)="onPaneSashKeydown($event, 'detail')"
          ></div>

          <!-- Column 3: Commit Details + Changed Files + Inline File Compare -->
          <aside class="dc-gb-detail-pane" aria-label="Commit details">
            @if (selectedDetail(); as detail) {
              <div
                class="dc-gb-detail-header"
                draggable="true"
                data-testid="git-commit-drag-context"
                title="Drag commit into AI Chat or Agent to attach as @commit context"
                (dragstart)="onCommitDragStart($event, detail.commit.hash, detail.commit.subject)"
              >
                <div class="dc-gb-detail-subject">{{ detail.commit.subject }}</div>
                @if (detail.body && detail.body !== detail.commit.subject) {
                  <p class="dc-gb-detail-body">{{ detail.body }}</p>
                }
                <div class="dc-gb-detail-meta">
                  <div class="dc-gb-meta-row">
                    <span class="dc-gb-meta-key">Hash</span>
                    <code class="dc-gb-hash">{{ detail.commit.shortHash }}</code>
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      title="Copy full commit hash"
                      (click)="copyHash(detail.commit.hash)"
                    >
                      <dc-icon
                        [name]="copiedHash() === detail.commit.hash ? 'check' : 'copy'"
                        [size]="12"
                      />
                      <span>{{ copiedHash() === detail.commit.hash ? 'Copied' : 'Copy' }}</span>
                    </button>
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      title="Generate patch from commit"
                      (click)="createPatchForCommit(detail.commit.hash)"
                    >
                      <dc-icon name="git-diff" [size]="12" />
                      <span>Patch</span>
                    </button>
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      title="Cherry-pick commit onto HEAD"
                      (click)="cherryPickCommit(detail.commit.hash)"
                    >
                      <span>Cherry-Pick</span>
                    </button>
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      title="Revert commit"
                      (click)="revertCommitAction(detail.commit.hash)"
                    >
                      <span>Revert</span>
                    </button>
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      title="Reset branch to this commit (mixed)"
                      (click)="requestResetToCommit(detail.commit.hash, 'mixed')"
                    >
                      <span>Reset</span>
                    </button>
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      title="Create tag on this commit"
                      (click)="openTagDialog(detail.commit.hash)"
                    >
                      <dc-icon name="tag" [size]="12" />
                      <span>Tag</span>
                    </button>
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      data-testid="git-ai-explain-btn"
                      [disabled]="!aiAvailable() || aiBusy()"
                      [title]="
                        aiAvailable() ? 'Explain changes in this commit using AI' : aiDisabledHint()
                      "
                      (click)="explainChangesWithAi(detail.commit.hash)"
                    >
                      <dc-icon
                        name="sparkles"
                        [size]="12"
                        [tone]="aiAvailable() ? 'accent' : 'muted'"
                      />
                      <span>Explain Changes</span>
                    </button>
                  </div>
                  <div class="dc-gb-meta-row">
                    <span class="dc-gb-meta-key">Author</span>
                    <span>{{ detail.commit.author }} &lt;{{ detail.authorEmail }}&gt;</span>
                  </div>
                  <div class="dc-gb-meta-row">
                    <span class="dc-gb-meta-key">Date</span>
                    <span>{{ formatTimestamp(detail.commit.timestamp) }}</span>
                  </div>
                  @if (detail.commit.refs.length > 0) {
                    <div class="dc-gb-ref-pills">
                      @for (refName of detail.commit.refs; track refName) {
                        <span class="dc-gb-ref-pill" [class.head]="refName === 'HEAD'">
                          <dc-icon [name]="refIcon(refName)" [size]="11" />
                          <span>{{ refName }}</span>
                        </span>
                      }
                    </div>
                  }
                </div>
              </div>

              <div class="dc-gb-files-section">
                <div class="dc-gb-section-title">
                  <dc-icon name="git-diff" [size]="12" tone="muted" />
                  <span>Changed Files ({{ detail.changedFiles.length }})</span>
                </div>
                <div class="dc-gb-file-list" role="list">
                  @for (file of detail.changedFiles; track file.path) {
                    <div role="listitem">
                      <button
                        type="button"
                        class="dc-gb-file-row"
                        [class.selected]="activeLogDiff()?.path === file.path"
                        (click)="openCommitFileDiff(detail.commit.hash, file)"
                      >
                        <span class="dc-gb-status-chip" [attr.data-status]="file.status">
                          {{ statusLetter(file.status) }}
                        </span>
                        <dc-file-icon [path]="file.path" [size]="14" />
                        <span class="dc-gb-file-path" [title]="file.path">{{ file.path }}</span>
                        <span class="dc-gb-diffstat">
                          <span class="add">+{{ file.additions }}</span>
                          <span class="del">-{{ file.deletions }}</span>
                        </span>
                      </button>
                    </div>
                  }
                </div>
              </div>

              @if (activeLogDiff(); as diffPair) {
                <div class="dc-gb-inline-diff">
                  <div class="dc-gb-inline-diff-bar">
                    <span class="dc-gb-section-title">
                      <dc-icon name="git-diff" [size]="12" tone="accent" />
                      <span>Diff: {{ diffPair.path }}</span>
                    </span>
                    <div class="dc-gb-inline-actions">
                      <button
                        type="button"
                        class="dc-gb-btn compact"
                        title="Open file in Super-Editor"
                        (click)="openFileRequested.emit(diffPair.path)"
                      >
                        <dc-icon name="file" [size]="12" />
                        <span>Open File</span>
                      </button>
                      <button
                        type="button"
                        class="dc-gb-btn compact"
                        aria-label="Close file diff"
                        title="Close Diff"
                        (click)="closeCommitFileDiff()"
                      >
                        <dc-icon name="close" [size]="12" />
                        <span>Close Diff</span>
                      </button>
                    </div>
                  </div>
                  <div class="dc-gb-compare-wrap">
                    <dc-file-compare
                      [mode]="'unified'"
                      [leftLabel]="diffPair.leftLabel"
                      [rightLabel]="diffPair.rightLabel"
                      [leftContent]="diffPair.leftContent"
                      [rightContent]="diffPair.rightContent"
                      [inlineReviewComments]="reviewCommentsForFile(diffPair.path)"
                      (fixReviewCommentRequested)="onInlineDiffReviewFixWithAgent($event)"
                    />
                  </div>
                </div>
              }
            } @else {
              <div class="dc-gb-empty">
                Select a commit in the log to inspect details and diffs.
              </div>
            }
          </aside>
        </div>
      }

      <!-- TAB 2: COMMIT / UNCOMMITTED CHANGES PANEL -->
      @if (isGitRepo() && !activeHistoryTabId() && activeTab() === 'commit') {
        <div class="dc-gb-commit-layout" [style.--dc-gb-staging-w.px]="stagingPaneWidth()">
          <div class="dc-gb-staging-pane">
            <div class="dc-gb-section-bar">
              <span class="dc-gb-section-title">
                <dc-icon name="git-diff" [size]="12" tone="muted" />
                <span>Changes ({{ status().files.length }} total, {{ stagedCount() }} staged)</span>
              </span>
              <div class="dc-gb-inline-actions">
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  title="Stage all modified files"
                  (click)="stageAll()"
                >
                  <dc-icon name="plus" [size]="12" />
                  <span>Stage All</span>
                </button>
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  title="Unstage all staged files"
                  (click)="unstageAll()"
                >
                  <dc-icon name="minus" [size]="12" />
                  <span>Unstage All</span>
                </button>
              </div>
            </div>

            <div class="dc-gb-staging-list">
              @if (status().files.length === 0) {
                <div class="dc-gb-empty">Working tree is clean.</div>
              } @else {
                @for (file of status().files; track file.path) {
                  <div
                    class="dc-gb-stage-row"
                    [class.selected]="activeWorkingDiff()?.path === file.path"
                  >
                    <input
                      type="checkbox"
                      [checked]="file.staged"
                      [attr.aria-label]="'Stage ' + file.path"
                      (change)="toggleFileStage(file)"
                    />
                    <button
                      type="button"
                      class="dc-gb-stage-file-btn"
                      (click)="inspectWorkingFile(file.path)"
                    >
                      <span class="dc-gb-status-chip" [attr.data-status]="file.status">
                        {{ statusLetter(file.status) }}
                      </span>
                      <dc-file-icon [path]="file.path" [size]="14" />
                      <span class="dc-gb-file-path">{{ file.path }}</span>
                      <span class="dc-gb-stage-tag">
                        {{ file.staged ? 'Staged' : 'Unstaged' }}
                      </span>
                    </button>
                    @if (file.status === 'conflicted') {
                      <button
                        type="button"
                        class="dc-gb-btn compact primary"
                        title="Resolve merge conflicts in 3-way merge"
                        (click)="openConflictMerge(file.path)"
                      >
                        <span>Resolve</span>
                      </button>
                    } @else {
                      <button
                        type="button"
                        class="dc-gb-icon-btn"
                        [attr.aria-label]="'Discard changes in ' + file.path"
                        title="Discard changes (Rollback)"
                        (click)="requestRollbackFile(file.path)"
                      >
                        <dc-icon name="undo" [size]="12" tone="danger" />
                      </button>
                    }
                    <button
                      type="button"
                      class="dc-gb-icon-btn"
                      [attr.aria-label]="(file.staged ? 'Unstage ' : 'Stage ') + file.path"
                      [title]="file.staged ? 'Unstage file' : 'Stage file'"
                      (click)="toggleFileStage(file)"
                    >
                      <dc-icon
                        [name]="file.staged ? 'minus' : 'plus'"
                        [size]="12"
                        [tone]="file.staged ? 'warning' : 'success'"
                      />
                    </button>
                  </div>
                }
              }
            </div>

            <!-- Conventional Commit Templates & Message Composer -->
            <div class="dc-gb-composer">
              <div class="dc-gb-templates" role="group" aria-label="Conventional commit templates">
                @for (tpl of conventionalTemplates; track tpl.prefix) {
                  <button
                    type="button"
                    class="dc-gb-chip-btn"
                    (click)="applyConventionalTemplate(tpl.prefix)"
                  >
                    {{ tpl.label }}
                  </button>
                }
                <button
                  type="button"
                  class="dc-gb-chip-btn ai"
                  data-testid="git-ai-commit-btn"
                  [disabled]="!aiAvailable() || aiBusy()"
                  [title]="
                    aiAvailable()
                      ? 'Generate commit message from staged diff using configured AI provider'
                      : aiDisabledHint()
                  "
                  (click)="generateAiCommitMessage()"
                >
                  <dc-icon
                    name="sparkles"
                    [size]="12"
                    [tone]="aiAvailable() ? 'accent' : 'muted'"
                  />
                  <span>{{ aiBusy() ? 'Generating...' : 'AI Commit Message' }}</span>
                </button>
              </div>
              @if (!aiAvailable()) {
                <div class="dc-gb-ai-disabled-hint" data-testid="git-ai-disabled-hint" role="note">
                  {{ aiDisabledHint() }}
                </div>
              }

              <textarea
                class="dc-gb-textarea"
                rows="4"
                aria-label="Commit message"
                placeholder="Write a commit message (e.g. feat(git): add Metro graph)..."
                [value]="commitMessage()"
                (input)="onCommitMessageInput($event)"
              ></textarea>

              <div class="dc-gb-composer-footer">
                <label class="dc-gb-checkbox-label">
                  <input
                    type="checkbox"
                    [checked]="amendCommit()"
                    (change)="onAmendChange($event)"
                  />
                  Amend
                </label>

                <div class="dc-gb-inline-actions">
                  <button
                    type="button"
                    class="dc-gb-btn primary"
                    [disabled]="!canCommit()"
                    (click)="submitCommit(false)"
                  >
                    <dc-icon name="git-commit" [size]="13" />
                    <span>Commit</span>
                  </button>
                  <button
                    type="button"
                    class="dc-gb-btn"
                    [disabled]="!canCommit()"
                    (click)="submitCommit(true)"
                  >
                    <dc-icon name="upload" [size]="13" />
                    <span>Commit and Push</span>
                  </button>
                </div>
              </div>
            </div>
          </div>

          <div
            class="dc-gb-sash"
            role="separator"
            tabindex="0"
            aria-label="Resize staging pane"
            aria-orientation="vertical"
            [attr.aria-valuenow]="stagingPaneWidth()"
            aria-valuemin="240"
            aria-valuemax="680"
            (pointerdown)="startPaneResize($event, 'staging')"
            (dblclick)="stagingPaneWidth.set(380)"
            (keydown)="onPaneSashKeydown($event, 'staging')"
          ></div>

          <!-- Right Preview: Working Tree Diff, Hunk/Line Staging, or Blame -->
          <div class="dc-gb-working-preview">
            <div class="dc-gb-section-bar">
              <span class="dc-gb-section-title">
                <dc-icon
                  [name]="workingPreviewMode() === 'blame' ? 'history' : 'git-diff'"
                  [size]="12"
                  tone="accent"
                />
                <span>
                  {{
                    activeWorkingDiff()
                      ? (workingPreviewMode() === 'blame'
                          ? 'Blame: '
                          : workingPreviewMode() === 'hunks'
                            ? 'Hunks: '
                            : 'Diff: ') + activeWorkingDiff()?.path
                      : 'Select a modified file to preview diff, stage hunks, or blame'
                  }}
                </span>
              </span>
              @if (activeWorkingDiff(); as pair) {
                <div class="dc-gb-inline-actions">
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    [class.primary]="workingPreviewMode() === 'diff'"
                    (click)="setWorkingPreviewMode('diff')"
                  >
                    <span>Diff</span>
                  </button>
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    [class.primary]="workingPreviewMode() === 'hunks'"
                    (click)="setWorkingPreviewMode('hunks')"
                  >
                    <span>Hunks &amp; Lines</span>
                  </button>
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    [class.primary]="workingPreviewMode() === 'blame'"
                    (click)="setWorkingPreviewMode('blame')"
                  >
                    <span>Blame</span>
                  </button>
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    title="Open file in Super-Editor"
                    (click)="openFileRequested.emit(pair.path)"
                  >
                    <dc-icon name="file" [size]="12" />
                    <span>Open</span>
                  </button>
                </div>
              }
            </div>

            @if (activeWorkingDiff(); as pair) {
              @if (workingPreviewMode() === 'blame') {
                <div class="dc-gb-blame-table" role="region" aria-label="Git blame annotations">
                  @for (line of blameLines(); track line.lineNumber) {
                    <div class="dc-gb-blame-row">
                      <span class="dc-gb-blame-hash">{{ line.shortHash }}</span>
                      <span class="dc-gb-blame-author">{{ line.author }}</span>
                      <span class="dc-gb-blame-date">{{ line.timestamp }}</span>
                      <span class="dc-gb-blame-ln">{{ line.lineNumber }}</span>
                      <code class="dc-gb-blame-code">{{ line.content }}</code>
                    </div>
                  }
                </div>
              } @else if (workingPreviewMode() === 'hunks') {
                <div class="dc-gb-hunk-panel" role="region" aria-label="Hunk and line staging">
                  @for (hunk of activeWorkingHunks(); track $index; let hIdx = $index) {
                    <div class="dc-gb-hunk-card">
                      <div class="dc-gb-hunk-header">
                        <code class="dc-gb-hash">
                          @@ -{{ hunk.oldStart }},{{ hunk.oldCount }} +{{ hunk.newStart }},{{
                            hunk.newCount
                          }}
                          @@
                        </code>
                        <div class="dc-gb-inline-actions">
                          <button
                            type="button"
                            class="dc-gb-btn compact primary"
                            (click)="stageHunk(hunk, false)"
                          >
                            <span>Stage Hunk</span>
                          </button>
                          @if (selectedLineCountForHunk(hIdx) > 0) {
                            <button
                              type="button"
                              class="dc-gb-btn compact"
                              (click)="stageHunk(hunk, true, hIdx)"
                            >
                              <span>Stage {{ selectedLineCountForHunk(hIdx) }} Line(s)</span>
                            </button>
                          }
                          <button
                            type="button"
                            class="dc-gb-btn compact"
                            (click)="unstageHunk(hunk)"
                          >
                            <span>Unstage Hunk</span>
                          </button>
                          <button
                            type="button"
                            class="dc-gb-btn compact danger"
                            (click)="revertHunk(hunk)"
                          >
                            <span>Revert Hunk</span>
                          </button>
                        </div>
                      </div>
                      <div class="dc-gb-hunk-lines">
                        @for (line of hunk.lines; track $index; let lIdx = $index) {
                          <div
                            class="dc-gb-hunk-line"
                            [class.add]="line.startsWith('+')"
                            [class.del]="line.startsWith('-')"
                          >
                            @if (line.startsWith('+') || line.startsWith('-')) {
                              <input
                                type="checkbox"
                                [checked]="isHunkLineSelected(hIdx, lIdx)"
                                [attr.aria-label]="'Select diff line ' + (lIdx + 1)"
                                (change)="toggleHunkLineSelection(hIdx, lIdx)"
                              />
                            } @else {
                              <span class="dc-gb-hunk-spacer"></span>
                            }
                            <code>{{ line }}</code>
                          </div>
                        }
                      </div>
                    </div>
                  } @empty {
                    <div class="dc-gb-empty">
                      No unstaged unified hunks for this file (it may be untracked or fully staged).
                    </div>
                  }
                </div>
              } @else {
                <div class="dc-gb-compare-wrap full">
                  <dc-file-compare
                    [mode]="'sideBySide'"
                    [leftLabel]="pair.leftLabel"
                    [rightLabel]="pair.rightLabel"
                    [rightPath]="resolveWorkingFileFullPath(pair.path)"
                    [leftContent]="pair.leftContent"
                    [rightContent]="pair.rightContent"
                    [inlineReviewComments]="reviewCommentsForFile(pair.path)"
                    (leftContentChange)="onWorkingCompareLeftChange($event)"
                    (rightContentChange)="onWorkingCompareRightChange($event)"
                    (saveFileRequested)="onWorkingCompareSave($event)"
                    (fixReviewCommentRequested)="onInlineDiffReviewFixWithAgent($event)"
                  />
                </div>
              }
            } @else {
              <div class="dc-gb-empty">
                Click any changed file on the left to inspect its inline diff, stage hunks/lines, or
                view blame annotations.
              </div>
            }
          </div>
        </div>
      }

      <!-- TAB 3: WORKTREES PANEL -->
      @if (isGitRepo() && !activeHistoryTabId() && activeTab() === 'worktrees') {
        <div class="dc-gb-panel-scroll">
          <div class="dc-gb-card">
            <h2 class="dc-gb-card-title">
              <dc-icon name="layers" [size]="14" tone="accent" />
              <span>Add Linked Worktree</span>
            </h2>
            <div class="dc-gb-form-grid">
              <label class="dc-gb-field">
                <span>Worktree Directory Path</span>
                <input
                  type="text"
                  class="dc-gb-input"
                  placeholder="../dev-commander-wt-feature"
                  [value]="newWorktreePath()"
                  (input)="onWorktreePathInput($event)"
                />
              </label>
              <label class="dc-gb-field">
                <span>Branch Name</span>
                <input
                  type="text"
                  class="dc-gb-input"
                  placeholder="feat/new-worktree"
                  [value]="newWorktreeBranch()"
                  (input)="onWorktreeBranchInput($event)"
                />
              </label>
              <label class="dc-gb-checkbox-label align-end">
                <input
                  type="checkbox"
                  [checked]="newWorktreeCreateBranch()"
                  (change)="onWorktreeCreateBranchChange($event)"
                />
                Create new branch
              </label>
              <div class="dc-gb-inline-actions align-end">
                <button type="button" class="dc-gb-btn primary" (click)="addWorktree()">
                  <dc-icon name="plus" [size]="13" />
                  <span>Add Worktree</span>
                </button>
              </div>
            </div>
          </div>

          <div class="dc-gb-card">
            <h2 class="dc-gb-card-title">
              <dc-icon name="layers" [size]="14" tone="muted" />
              <span>Active Worktrees ({{ worktrees().length }})</span>
            </h2>
            <div class="dc-gb-list">
              @for (wt of worktrees(); track wt.path) {
                <div class="dc-gb-list-row">
                  <div class="dc-gb-list-main">
                    <div class="dc-gb-list-title">
                      <span class="dc-gb-ref-pill" [class.head]="wt.isMain">
                        <dc-icon name="git-branch" [size]="11" />
                        <span>{{ wt.isMain ? 'Main' : 'Linked' }}</span>
                      </span>
                      <strong>{{ wt.branch ?? '(detached)' }}</strong>
                      <code class="dc-gb-hash">{{ wt.headHash.slice(0, 7) }}</code>
                    </div>
                    <div class="dc-gb-list-sub">{{ wt.path }}</div>
                  </div>
                  <button
                    type="button"
                    class="dc-gb-btn danger compact"
                    [disabled]="wt.isMain"
                    (click)="removeWorktree(wt.path)"
                  >
                    <dc-icon name="trash" [size]="12" />
                    <span>Remove</span>
                  </button>
                </div>
              }
            </div>
          </div>
        </div>
      }

      <!-- TAB 4: STASH & PATCH PANEL -->
      @if (isGitRepo() && !activeHistoryTabId() && activeTab() === 'stash') {
        <div class="dc-gb-panel-scroll">
          <div class="dc-gb-card">
            <h2 class="dc-gb-card-title">
              <dc-icon name="stash" [size]="14" tone="accent" />
              <span>Stash Working Tree Changes</span>
            </h2>
            <div class="dc-gb-form-grid">
              <label class="dc-gb-field grow">
                <span>Stash Message (optional)</span>
                <input
                  type="text"
                  class="dc-gb-input"
                  placeholder="WIP: description of stashed work"
                  [value]="stashMessage()"
                  (input)="onStashMessageInput($event)"
                />
              </label>
              <label class="dc-gb-checkbox-label align-end">
                <input
                  type="checkbox"
                  [checked]="stashIncludeUntracked()"
                  (change)="onStashUntrackedChange($event)"
                />
                Include untracked
              </label>
              <div class="dc-gb-inline-actions align-end">
                <button type="button" class="dc-gb-btn primary" (click)="pushStash()">
                  <dc-icon name="stash" [size]="13" />
                  <span>Stash Changes</span>
                </button>
                <button type="button" class="dc-gb-btn" (click)="createWorkingTreePatch()">
                  <dc-icon name="git-diff" [size]="13" />
                  <span>Create Patch</span>
                </button>
              </div>
            </div>
          </div>

          <div class="dc-gb-card">
            <h2 class="dc-gb-card-title">
              <dc-icon name="stash" [size]="14" tone="muted" />
              <span>Stash Stack ({{ stashes().length }})</span>
            </h2>
            @if (stashes().length === 0) {
              <div class="dc-gb-empty">No stashes saved.</div>
            } @else {
              <div class="dc-gb-list">
                @for (entry of stashes(); track entry.reference) {
                  <div class="dc-gb-list-row">
                    <div class="dc-gb-list-main">
                      <div class="dc-gb-list-title">
                        <code class="dc-gb-hash">{{ entry.reference }}</code>
                        <span class="dc-gb-ref-pill">
                          <dc-icon name="git-branch" [size]="11" />
                          <span>{{ entry.branch }}</span>
                        </span>
                        <span>{{ entry.message }}</span>
                      </div>
                      <div class="dc-gb-list-sub">{{ formatTimestamp(entry.timestamp) }}</div>
                    </div>
                    <div class="dc-gb-inline-actions">
                      <button
                        type="button"
                        class="dc-gb-btn compact"
                        title="Apply stash without dropping"
                        (click)="applyStash(entry.index)"
                      >
                        <span>Apply</span>
                      </button>
                      <button
                        type="button"
                        class="dc-gb-btn compact"
                        title="Pop stash"
                        (click)="popStash(entry.index)"
                      >
                        <dc-icon name="undo" [size]="12" />
                        <span>Pop</span>
                      </button>
                      <button
                        type="button"
                        class="dc-gb-btn compact danger"
                        title="Drop stash"
                        (click)="dropStash(entry.index)"
                      >
                        <dc-icon name="trash" [size]="12" />
                        <span>Drop</span>
                      </button>
                    </div>
                  </div>
                }
              </div>
            }
          </div>

          @if (generatedPatch()) {
            <div class="dc-gb-card">
              <div class="dc-gb-section-bar">
                <h2 class="dc-gb-card-title">
                  <dc-icon name="git-diff" [size]="14" tone="accent" />
                  <span>Generated Patch</span>
                </h2>
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  title="Clear generated patch"
                  (click)="clearPatch()"
                >
                  <dc-icon name="close" [size]="12" />
                  <span>Clear</span>
                </button>
              </div>
              <pre class="dc-gb-patch-pre">{{ generatedPatch() }}</pre>
            </div>
          }
        </div>
      }

      <!-- TAB 5-7: CHANGELISTS/SHELF, INTERACTIVE REBASE & PULL REQUESTS (Prompts 031 & 052) -->
      @if (
        isGitRepo() &&
        !activeHistoryTabId() &&
        (activeTab() === 'changelists' || activeTab() === 'rebase' || activeTab() === 'prs')
      ) {
        <dc-git-advanced-panels
          [panel]="
            activeTab() === 'changelists'
              ? 'changelists'
              : activeTab() === 'rebase'
                ? 'rebase'
                : 'prs'
          "
          [repoPath]="repoPath()"
          [recentCommits]="commitRows()"
          [workingFiles]="status().files"
          (checkoutPrBranch)="checkoutBranch($event)"
          (openFileRequested)="openFileRequested.emit($event)"
          (rebaseExecuted)="onRebaseExecuted()"
          (stateChanged)="refreshAll()"
          (fixPrCommentWithAgentRequested)="fixPrCommentWithAgentRequested.emit($event)"
        />
      }

      <!-- DYNAMIC FILE HISTORY TABS (WebStorm "History: <file>") -->
      @if (isGitRepo() && activeHistoryTab(); as histTab) {
        <dc-git-file-history-tab
          [repoPath]="repoPath()"
          [filePath]="histTab.filePath"
          [startLine]="histTab.startLine"
          [endLine]="histTab.endLine"
          (openFileRequested)="openFileRequested.emit($event)"
          (restoreContentRequested)="onHistoryRestoreRequested($event)"
        />
      }

      <!-- Destructive Confirmation Modal (Discard / Reset / Delete Branch) -->
      <dc-modal-dialog
        [open]="pendingConfirm() !== null"
        [title]="pendingConfirm()?.title ?? 'Confirm Action'"
        width="440px"
        (closed)="pendingConfirm.set(null)"
      >
        @if (pendingConfirm(); as confirm) {
          <div class="dc-gb-confirm-body">
            <p>{{ confirm.message }}</p>
            <div class="dc-gb-inline-actions">
              <button
                type="button"
                class="dc-gb-btn"
                data-autofocus="true"
                (click)="pendingConfirm.set(null)"
              >
                Cancel
              </button>
              <button type="button" class="dc-gb-btn danger" (click)="runConfirmedAction()">
                {{ confirm.confirmLabel }}
              </button>
            </div>
          </div>
        }
      </dc-modal-dialog>

      <!-- Create Tag Modal -->
      <dc-modal-dialog
        [open]="tagModalTarget() !== null"
        title="Create Git Tag"
        width="420px"
        (closed)="tagModalTarget.set(null)"
      >
        <div class="dc-gb-confirm-body">
          <label class="dc-gb-field">
            <span>Tag Name</span>
            <input
              #tagNameInput
              type="text"
              class="dc-gb-input"
              data-autofocus="true"
              aria-label="Tag name"
              placeholder="v1.0.0"
              [value]="newTagName()"
              (input)="onNewTagNameInput($event)"
              (keydown.enter)="submitCreateTag()"
            />
          </label>
          <label class="dc-gb-field">
            <span>Annotation Message (optional)</span>
            <input
              type="text"
              class="dc-gb-input"
              placeholder="Release notes..."
              [value]="newTagMessage()"
              (input)="onNewTagMessageInput($event)"
              (keydown.enter)="submitCreateTag()"
            />
          </label>
          <div class="dc-gb-inline-actions">
            <button type="button" class="dc-gb-btn" (click)="tagModalTarget.set(null)">
              Cancel
            </button>
            <button type="button" class="dc-gb-btn primary" (click)="submitCreateTag()">
              Create Tag
            </button>
          </div>
        </div>
      </dc-modal-dialog>

      <!-- Merge Branch Modal -->
      <dc-modal-dialog
        [open]="mergeModalOpen()"
        title="Merge Branch into HEAD"
        width="420px"
        (closed)="mergeModalOpen.set(false)"
      >
        <div class="dc-gb-confirm-body">
          <label class="dc-gb-field">
            <span>Branch to merge into {{ status().branch ?? 'HEAD' }}</span>
            <select
              #mergeBranchSelect
              class="dc-gb-select"
              data-autofocus="true"
              aria-label="Branch to merge"
              [value]="mergeTargetBranch()"
              (change)="onMergeTargetChange($event)"
            >
              @for (br of mergeableBranches(); track br.kind + ':' + br.name) {
                <option [value]="br.name">{{ br.name }}</option>
              } @empty {
                <option value="">No other branches available</option>
              }
            </select>
          </label>
          <div class="dc-gb-inline-actions">
            <button type="button" class="dc-gb-btn" (click)="mergeModalOpen.set(false)">
              Cancel
            </button>
            <button
              type="button"
              class="dc-gb-btn primary"
              [disabled]="!mergeTargetBranch()"
              (click)="submitMergeDialog()"
            >
              Merge
            </button>
          </div>
        </div>
      </dc-modal-dialog>

      <!-- Reset HEAD Modal -->
      <dc-modal-dialog
        [open]="resetModalOpen()"
        title="Reset Current Branch to Here"
        width="440px"
        (closed)="resetModalOpen.set(false)"
      >
        <div class="dc-gb-confirm-body">
          <label class="dc-gb-field">
            <span>Target Commit / Reference</span>
            <input
              #resetTargetInput
              type="text"
              class="dc-gb-input"
              data-autofocus="true"
              aria-label="Reset target reference"
              placeholder="HEAD~1"
              [value]="resetTargetRef()"
              (input)="onResetTargetInput($event)"
              (keydown.enter)="submitResetDialog()"
            />
          </label>
          <label class="dc-gb-field">
            <span>Reset Mode</span>
            <select
              class="dc-gb-select"
              aria-label="Git reset mode"
              [value]="resetMode()"
              (change)="onResetModeChange($event)"
            >
              <option value="soft">Soft (keep changes staged)</option>
              <option value="mixed">Mixed (keep changes unstaged)</option>
              <option value="hard">Hard (discard all local changes)</option>
            </select>
          </label>
          <div class="dc-gb-inline-actions">
            <button type="button" class="dc-gb-btn" (click)="resetModalOpen.set(false)">
              Cancel
            </button>
            <button
              type="button"
              class="dc-gb-btn danger"
              [disabled]="!resetTargetRef().trim()"
              (click)="submitResetDialog()"
            >
              Reset (--{{ resetMode() }})
            </button>
          </div>
        </div>
      </dc-modal-dialog>

      <!-- Manage Remotes Modal -->
      <dc-modal-dialog
        [open]="remotesModalOpen()"
        title="Manage Git Remotes"
        width="500px"
        (closed)="remotesModalOpen.set(false)"
      >
        <div class="dc-gb-confirm-body">
          <div class="dc-gb-list">
            @for (remote of remotes(); track remote.name) {
              <div class="dc-gb-list-row">
                <div class="dc-gb-vcs-item-main">
                  <span class="dc-gb-vcs-label">{{ remote.name }}</span>
                  <span class="dc-gb-vcs-desc">{{ remote.fetchUrl }}</span>
                </div>
                <button
                  type="button"
                  class="dc-gb-btn compact danger"
                  (click)="removeGitRemote(remote.name)"
                >
                  Remove
                </button>
              </div>
            } @empty {
              <div class="dc-gb-empty">No Git remotes configured.</div>
            }
          </div>
          <div class="dc-gb-form-grid">
            <label class="dc-gb-field">
              <span>Remote Name</span>
              <input
                #newRemoteNameInput
                type="text"
                class="dc-gb-input"
                aria-label="Remote name"
                placeholder="upstream"
                [value]="newRemoteName()"
                (input)="onNewRemoteNameInput($event)"
              />
            </label>
            <label class="dc-gb-field grow">
              <span>Remote URL</span>
              <input
                type="text"
                class="dc-gb-input"
                aria-label="Remote URL"
                placeholder="https://github.com/org/repo.git"
                [value]="newRemoteUrl()"
                (input)="onNewRemoteUrlInput($event)"
                (keydown.enter)="addGitRemote()"
              />
            </label>
          </div>
          <div class="dc-gb-inline-actions">
            <button type="button" class="dc-gb-btn" (click)="remotesModalOpen.set(false)">
              Close
            </button>
            <button
              type="button"
              class="dc-gb-btn primary"
              [disabled]="!newRemoteName().trim() || !newRemoteUrl().trim()"
              (click)="addGitRemote()"
            >
              Add Remote
            </button>
          </div>
        </div>
      </dc-modal-dialog>

      <!-- VCS OPERATIONS POPUP (Ctrl+V) -->
      <dc-modal-dialog
        [open]="vcsPopupOpen()"
        title="VCS Operations Popup"
        width="480px"
        (closed)="closeVcsPopup()"
      >
        <div class="dc-gb-vcs-popup" (keydown)="onVcsPopupKeydown($event)">
          <div class="dc-gb-search-box">
            <dc-icon name="search" [size]="13" tone="muted" />
            <input
              #vcsQueryInput
              type="search"
              class="dc-gb-input"
              aria-label="Filter VCS operations"
              placeholder="Search Git operation..."
              [value]="vcsQuery()"
              (input)="onVcsQueryInput($event)"
            />
          </div>

          <div class="dc-gb-vcs-list" role="menu" aria-label="Git VCS operations">
            @for (op of filteredVcsOperations(); track op.id; let idx = $index) {
              <button
                type="button"
                role="menuitem"
                class="dc-gb-vcs-item"
                [class.active]="idx === vcsActiveIndex()"
                (mouseenter)="vcsActiveIndex.set(idx)"
                (click)="executeVcsOperation(op)"
              >
                <div class="dc-gb-vcs-item-lead">
                  <dc-icon [name]="op.icon" [size]="15" tone="accent" />
                  <div class="dc-gb-vcs-item-main">
                    <span class="dc-gb-vcs-label">{{ op.label }}</span>
                    <span class="dc-gb-vcs-desc">{{ op.description }}</span>
                  </div>
                </div>
                @if (op.shortcut) {
                  <kbd class="dc-gb-kbd">{{ op.shortcut }}</kbd>
                }
              </button>
            }
          </div>
        </div>
      </dc-modal-dialog>
    </section>
  `,
  styles: `
    :host {
      --dc-gb-font-size: calc(var(--dc-font-size-ui) + 0.5px);
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-height: 0;
      color: var(--dc-text);
      background: var(--dc-bg-toolwindow);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-gb-font-size);
    }

    .dc-gb-shell {
      display: flex;
      flex-direction: column;
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-gb-topbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 2px 6px;
      min-height: 30px;
      background: var(--dc-bg-surface);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
      flex-wrap: nowrap;
      overflow: hidden;
    }

    .dc-gb-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      flex: 1 1 auto;
      min-width: 0;
      overflow-x: auto;
      scrollbar-width: none;
    }

    .dc-gb-tabs::-webkit-scrollbar,
    .dc-gb-filter-bar::-webkit-scrollbar {
      display: none;
    }

    .dc-gb-tab {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 3px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font: inherit;
      font-size: 13px;
      font-weight: 500;
      white-space: nowrap;
      flex-shrink: 0;
      cursor: pointer;
    }

    .dc-gb-tab:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-gb-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-gb-tab:focus-visible,
    .dc-gb-btn:focus-visible,
    .dc-gb-icon-btn:focus-visible,
    .dc-gb-toggle-btn:focus-visible,
    .dc-gb-chip-btn:focus-visible,
    .dc-gb-tree-row:focus-visible,
    .dc-gb-file-row:focus-visible,
    .dc-gb-vcs-item:focus-visible,
    .dc-gb-input:focus-visible,
    .dc-gb-select:focus-visible,
    .dc-gb-textarea:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-gb-badge {
      padding: 0 6px;
      border-radius: 999px;
      font-size: 11px;
      font-weight: 600;
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-gb-badge.muted {
      background: var(--dc-bg-hover);
      color: var(--dc-text-muted);
    }

    .dc-gb-top-actions {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
      flex-wrap: nowrap;
    }

    .dc-gb-head-pill,
    .dc-gb-sync-pill,
    .dc-gb-conflict-pill {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      font-size: 13px;
      font-weight: 600;
      border: none;
    }

    .dc-gb-head-pill {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
    }

    .dc-gb-sync-pill {
      background: var(--dc-bg-control);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
    }

    .dc-gb-conflict-pill {
      background: var(--ed-diff-removed);
      color: var(--dc-danger);
    }

    .dc-gb-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 5px;
      padding: 4px 9px;
      border-radius: var(--dc-radius-sm);
      border: none;
      background: var(--dc-bg-control);
      color: var(--dc-text);
      font: inherit;
      font-size: 13px;
      font-weight: 500;
      cursor: pointer;
    }

    .dc-gb-btn:hover:not(:disabled) {
      background: var(--dc-bg-control-hover);
    }

    .dc-gb-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-gb-btn.primary {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-gb-btn.primary:hover:not(:disabled) {
      background: var(--dc-accent);
      opacity: 0.92;
    }

    .dc-gb-btn.danger {
      background: var(--ed-diff-removed);
      color: var(--dc-danger);
    }

    .dc-gb-btn.compact {
      padding: 2px 7px;
      font-size: 12px;
    }

    .dc-gb-btn.compact.icon-only {
      width: 24px;
      height: 24px;
      padding: 0;
      flex-shrink: 0;
    }

    .dc-gb-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: 0;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: inherit;
      cursor: pointer;
      padding: 4px;
      font: inherit;
      flex-shrink: 0;
    }

    .dc-gb-icon-btn:hover {
      background: var(--dc-bg-hover);
    }

    .dc-gb-banner-text {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .dc-gb-banner {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 6px 12px;
      background: var(--ed-diff-added);
      color: var(--dc-text);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 12px;
      flex-shrink: 0;
    }

    .dc-gb-banner.error {
      background: var(--ed-diff-removed);
      color: var(--dc-danger);
    }

    /* 3-Column Git Log Layout */
    .dc-gb-log-layout {
      display: grid;
      grid-template-columns: var(--dc-gb-branch-w, 224px) 5px minmax(0, 1fr) 5px var(
          --dc-gb-detail-w,
          350px
        );
      grid-template-rows: minmax(0, 1fr);
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
    }

    @container (max-width: 860px) {
      .dc-gb-log-layout {
        grid-template-columns: minmax(150px, 28%) 5px minmax(0, 1fr);
        grid-template-rows: minmax(0, 1fr) minmax(110px, 38%);
      }

      .dc-gb-sash-detail {
        display: none;
      }

      .dc-gb-detail-pane {
        grid-column: 1 / -1;
        grid-row: 2;
        border-top: 1px solid var(--dc-border);
      }
    }

    @container (max-width: 560px) {
      .dc-gb-log-layout {
        grid-template-columns: minmax(0, 1fr);
        grid-template-rows: minmax(90px, 26%) minmax(0, 1fr) minmax(100px, 32%);
      }

      .dc-gb-sash-branch {
        display: none;
      }

      .dc-gb-detail-pane {
        grid-column: 1;
        grid-row: 3;
      }
    }

    .dc-gb-sash {
      position: relative;
      cursor: col-resize;
      touch-action: none;
      user-select: none;
      background: transparent;
    }

    .dc-gb-sash::before {
      content: '';
      position: absolute;
      top: 0;
      bottom: 0;
      left: 2px;
      width: 1px;
      background: var(--dc-border-subtle);
    }

    .dc-gb-sash::after {
      content: '';
      position: absolute;
      top: 0;
      bottom: 0;
      left: 1px;
      right: 1px;
      border-radius: 999px;
      background: transparent;
      transition: background 120ms ease;
    }

    .dc-gb-sash:hover::after,
    .dc-gb-sash:focus-visible::after,
    .dc-gb-sash.dragging::after {
      background: var(--dc-accent);
    }

    .dc-gb-branch-pane,
    .dc-gb-detail-pane {
      display: flex;
      flex-direction: column;
      min-height: 0;
      min-width: 0;
      background: var(--dc-bg-surface-alt);
      overflow: hidden;
    }

    .dc-gb-center-pane {
      display: flex;
      flex-direction: column;
      min-height: 0;
      min-width: 0;
      background: var(--dc-bg-surface);
    }

    .dc-gb-pane-header,
    .dc-gb-filter-bar {
      display: flex;
      align-items: center;
      gap: 4px;
      padding: 3px 6px;
      min-height: 30px;
      background: transparent;
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-gb-filter-bar {
      flex-wrap: nowrap;
      overflow-x: auto;
      scrollbar-width: none;
    }

    .dc-gb-input,
    .dc-gb-select,
    .dc-gb-textarea {
      border: none;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-control);
      color: var(--dc-text);
      font: inherit;
      font-size: 13px;
      padding: 3px 7px;
    }

    .dc-gb-search-box {
      display: flex;
      align-items: center;
      gap: 5px;
      min-width: 0;
      flex: 1 1 auto;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-control);
      padding: 0 7px;
    }

    .dc-gb-search-box:focus-within {
      box-shadow: var(--dc-focus-ring);
    }

    .dc-gb-search-box.filter-text {
      min-width: 140px;
    }

    .dc-gb-search-box .dc-gb-input {
      border: 0;
      background: transparent;
      padding: 3px 0;
    }

    .dc-gb-search-box .dc-gb-input:focus-visible {
      box-shadow: none;
    }

    .dc-gb-input {
      min-width: 0;
      flex: 1 1 auto;
    }

    .dc-gb-toggle-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 24px;
      height: 24px;
      padding: 0;
      border-radius: var(--dc-radius-sm);
      border: none;
      background: var(--dc-bg-control);
      color: var(--dc-text-muted);
      cursor: pointer;
      flex-shrink: 0;
    }

    .dc-gb-toggle-btn.active {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .dc-gb-count {
      margin-left: auto;
      font-size: 12px;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .dc-gb-inline-form {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
    }

    .dc-gb-inline-actions {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-gb-branch-tree {
      flex: 1 1 auto;
      min-height: 0;
      overflow: auto;
      padding: 3px 4px;
    }

    .dc-gb-tree-item {
      position: relative;
      display: flex;
      align-items: center;
      gap: 2px;
      padding-right: 4px;
      min-width: 0;
      overflow: hidden;
    }

    .dc-gb-tree-actions {
      position: absolute;
      right: 4px;
      top: 50%;
      transform: translateY(-50%);
      display: none;
      align-items: center;
      gap: 3px;
      padding-left: 6px;
      background: var(--dc-bg-surface-alt);
      box-shadow: -8px 0 8px var(--dc-bg-surface-alt);
    }

    .dc-gb-tree-item:hover .dc-gb-tree-actions,
    .dc-gb-tree-item:focus-within .dc-gb-tree-actions {
      display: inline-flex;
    }

    .dc-gb-non-git-empty {
      flex: 1 1 auto;
      display: flex;
      flex-direction: column;
      align-items: center;
      justify-content: center;
      gap: 8px;
      padding: 24px;
      text-align: center;
      color: var(--dc-text);
    }

    .dc-gb-non-git-empty h3 {
      margin: 0;
      font-size: 14px;
      font-weight: 600;
    }

    .dc-gb-non-git-detail {
      margin: 0;
      max-width: 420px;
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .dc-gb-file-filter-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 2px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-size: 11px;
      white-space: nowrap;
      flex-shrink: 0;
    }

    .dc-gb-chip-clear {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: 0;
      background: transparent;
      color: inherit;
      cursor: pointer;
      padding: 1px;
    }

    .dc-gb-tree-row {
      display: flex;
      align-items: center;
      gap: 5px;
      flex: 1 1 auto;
      min-width: 0;
      min-height: 24px;
      padding: 2px 6px;
      border: 0;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font: inherit;
      font-size: var(--dc-gb-font-size);
      line-height: 1.3;
      text-align: left;
      cursor: pointer;
    }

    .dc-gb-tree-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-gb-tree-row.selected {
      background: var(--dc-bg-selected);
      font-weight: 600;
    }

    .dc-gb-tree-row.head {
      font-weight: 600;
    }

    .dc-gb-head-circle {
      position: relative;
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 11px;
      height: 11px;
      border-radius: 50%;
      border: 1.6px solid var(--dc-accent);
      background: var(--dc-bg-surface);
      flex-shrink: 0;
    }

    .dc-gb-head-circle::after {
      content: '';
      width: 5px;
      height: 5px;
      border-radius: 50%;
      background: var(--dc-accent);
    }

    .dc-gb-tree-row.folder {
      font-weight: 500;
      color: var(--dc-text);
    }

    .dc-gb-tree-label {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      flex: 1 1 auto;
    }

    .dc-gb-tree-meta {
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .dc-gb-tree-action {
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 2px 6px;
      cursor: pointer;
      flex-shrink: 0;
    }

    .dc-gb-tree-action:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-gb-grid-host {
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
    }

    /* Commit Details Pane */
    .dc-gb-detail-header {
      padding: 8px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      flex-shrink: 0;
    }

    .dc-gb-detail-subject {
      font-weight: 600;
      font-size: 14px;
      margin-bottom: 4px;
    }

    .dc-gb-detail-body {
      margin: 4px 0 8px;
      font-size: 13px;
      color: var(--dc-text-muted);
      white-space: pre-wrap;
    }

    .dc-gb-detail-meta {
      display: flex;
      flex-direction: column;
      gap: 4px;
      font-size: 13px;
    }

    .dc-gb-meta-row {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-gb-meta-key {
      color: var(--dc-text-muted);
      min-width: 48px;
    }

    .dc-gb-hash {
      font-family: var(--dc-font-mono);
      font-size: 12px;
      padding: 1px 5px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
    }

    .dc-gb-ref-pills {
      display: flex;
      flex-wrap: wrap;
      gap: 4px;
      margin-top: 4px;
    }

    .dc-gb-ref-pill {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 1px 6px;
      border-radius: 4px;
      font-size: 12px;
      font-weight: 600;
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
    }

    .dc-gb-ref-pill.head {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .dc-gb-files-section {
      display: flex;
      flex-direction: column;
      min-height: 0;
      flex: 0 1 42%;
      overflow: hidden;
    }

    .dc-gb-section-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      color: var(--dc-text-muted);
      padding: 6px 10px;
    }

    .dc-gb-section-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 4px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-gb-file-list {
      flex: 1 1 auto;
      min-height: 0;
      overflow: auto;
      padding: 4px;
    }

    .dc-gb-file-row {
      display: flex;
      align-items: center;
      gap: 6px;
      width: 100%;
      padding: 4px 6px;
      border: 0;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font: inherit;
      font-size: 13px;
      text-align: left;
      cursor: pointer;
    }

    .dc-gb-file-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-gb-file-row.selected {
      background: var(--dc-bg-selected);
    }

    .dc-gb-status-chip {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 18px;
      height: 18px;
      border-radius: 4px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 700;
      flex-shrink: 0;
      background: var(--ed-diff-modified);
      color: var(--dc-accent);
    }

    .dc-gb-status-chip[data-status='added'],
    .dc-gb-status-chip[data-status='untracked'] {
      background: var(--ed-diff-added);
      color: var(--dc-success);
    }

    .dc-gb-status-chip[data-status='deleted'],
    .dc-gb-status-chip[data-status='conflicted'] {
      background: var(--ed-diff-removed);
      color: var(--dc-danger);
    }

    .dc-gb-file-path {
      flex: 1 1 auto;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      font-family: var(--dc-font-mono);
      font-size: 12px;
    }

    .dc-gb-diffstat {
      display: inline-flex;
      gap: 4px;
      font-family: var(--dc-font-mono);
      font-size: 12px;
      flex-shrink: 0;
    }

    .dc-gb-diffstat .add {
      color: var(--dc-success);
    }

    .dc-gb-diffstat .del {
      color: var(--dc-danger);
    }

    .dc-gb-inline-diff {
      display: flex;
      flex-direction: column;
      flex: 1 1 58%;
      min-height: 0;
      border-top: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      overflow: hidden;
    }

    .dc-gb-inline-diff-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 3px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-gb-compare-wrap {
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
    }

    .dc-gb-compare-wrap.full {
      min-height: 0;
    }

    /* Commit / Changes Panel */
    .dc-gb-commit-layout {
      display: grid;
      grid-template-columns: var(--dc-gb-staging-w, 380px) 6px minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      flex: 1 1 auto;
      min-height: 0;
      overflow: hidden;
    }

    .dc-gb-staging-pane {
      display: flex;
      flex-direction: column;
      min-height: 0;
      min-width: 0;
      background: var(--dc-bg-surface-alt);
      overflow-y: auto;
      overflow-x: hidden;
    }

    .dc-gb-staging-list {
      flex: 0 0 auto;
      min-height: 0;
      padding: 4px 6px;
    }

    .dc-gb-stage-row {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 6px;
      border-radius: var(--dc-radius-sm);
    }

    .dc-gb-stage-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-gb-stage-row.selected {
      background: var(--dc-bg-selected);
    }

    .dc-gb-stage-file-btn {
      display: flex;
      align-items: center;
      gap: 6px;
      flex: 1 1 auto;
      min-width: 0;
      border: 0;
      background: transparent;
      color: var(--dc-text);
      font: inherit;
      text-align: left;
      cursor: pointer;
      padding: 2px 0;
    }

    .dc-gb-stage-tag {
      font-size: 10px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-gb-composer {
      display: flex;
      flex-direction: column;
      gap: 5px;
      padding: 6px 8px;
      border-top: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      flex-shrink: 0;
    }

    .dc-gb-templates {
      display: flex;
      flex-wrap: wrap;
      gap: 4px;
    }

    .dc-gb-chip-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 2px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-gb-chip-btn:hover {
      background: var(--dc-bg-hover);
    }

    .dc-gb-chip-btn.ai {
      font-family: var(--dc-font-ui);
      font-weight: 600;
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      border-color: var(--dc-accent);
    }

    .dc-gb-textarea {
      resize: vertical;
      min-height: 48px;
      font-family: var(--dc-font-mono);
    }

    .dc-gb-composer-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-gb-checkbox-label {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
      color: var(--dc-text);
      cursor: pointer;
    }

    .dc-gb-working-preview {
      display: flex;
      flex-direction: column;
      min-height: 0;
      min-width: 0;
      background: var(--dc-bg-surface);
      overflow: hidden;
    }

    .dc-gb-blame-table {
      flex: 1 1 auto;
      min-height: 0;
      overflow: auto;
      font-family: var(--dc-font-mono);
      font-size: var(--dc-font-size-code);
      background: var(--ed-bg);
      color: var(--ed-text);
    }

    .dc-gb-blame-row {
      display: grid;
      grid-template-columns: 70px 130px 90px 44px minmax(0, 1fr);
      gap: 8px;
      padding: 2px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      align-items: center;
    }

    .dc-gb-blame-hash {
      color: var(--dc-accent);
    }

    .dc-gb-blame-author,
    .dc-gb-blame-date,
    .dc-gb-blame-ln {
      color: var(--ed-gutter-fg);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-gb-blame-ln {
      text-align: right;
    }

    .dc-gb-blame-code {
      white-space: pre;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    /* Worktrees & Stash Panels */
    .dc-gb-panel-scroll {
      flex: 1 1 auto;
      min-height: 0;
      overflow: auto;
      padding: 12px;
      display: flex;
      flex-direction: column;
      gap: 12px;
    }

    .dc-gb-card {
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      padding: 12px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-gb-card-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      margin: 0;
      font-size: 13px;
      font-weight: 600;
    }

    .dc-gb-form-grid {
      display: flex;
      flex-wrap: wrap;
      gap: 10px;
      align-items: flex-end;
    }

    .dc-gb-field {
      display: flex;
      flex-direction: column;
      gap: 4px;
      font-size: 12px;
      color: var(--dc-text-muted);
      min-width: 200px;
    }

    .dc-gb-field.grow {
      flex: 1 1 280px;
    }

    .align-end {
      align-self: flex-end;
      padding-bottom: 3px;
    }

    .dc-gb-list {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-gb-list-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
    }

    .dc-gb-list-main {
      display: flex;
      flex-direction: column;
      gap: 3px;
      min-width: 0;
    }

    .dc-gb-list-title {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
      font-size: 12px;
    }

    .dc-gb-list-sub {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dc-gb-patch-pre {
      margin: 0;
      padding: 10px;
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--ed-text);
      border: 1px solid var(--dc-border-subtle);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow: auto;
      max-height: 260px;
    }

    .dc-gb-empty {
      padding: 20px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    /* VCS Operations Popup */
    .dc-gb-vcs-popup {
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-gb-vcs-list {
      display: flex;
      flex-direction: column;
      gap: 4px;
      max-height: 360px;
      overflow: auto;
    }

    .dc-gb-vcs-item {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      width: 100%;
      padding: 8px 10px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font: inherit;
      text-align: left;
      cursor: pointer;
    }

    .dc-gb-vcs-item:hover,
    .dc-gb-vcs-item.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-gb-vcs-item-lead {
      display: flex;
      align-items: center;
      gap: 8px;
      min-width: 0;
    }

    .dc-gb-vcs-item-main {
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-gb-vcs-label {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-gb-vcs-desc {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-gb-kbd {
      padding: 2px 6px;
      border-radius: 4px;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-gb-hunk-panel {
      flex: 1 1 auto;
      overflow: auto;
      padding: 8px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-gb-hunk-card {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      overflow: hidden;
    }

    .dc-gb-hunk-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 5px 8px;
      background: var(--dc-bg-tabwell);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: wrap;
    }

    .dc-gb-hunk-lines {
      font-family: var(--dc-font-mono);
      font-size: 12px;
      line-height: 1.45;
      overflow-x: auto;
    }

    .dc-gb-hunk-line {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 0 8px;
      white-space: pre;
    }

    .dc-gb-hunk-line.add {
      background: var(--ed-diff-added);
    }

    .dc-gb-hunk-line.del {
      background: var(--ed-diff-removed);
    }

    .dc-gb-hunk-spacer {
      display: inline-block;
      width: 14px;
      flex-shrink: 0;
    }

    .dc-gb-confirm-body {
      display: flex;
      flex-direction: column;
      gap: 10px;
      font-size: 12px;
      color: var(--dc-text);
    }

    .dc-gb-history-tab-wrap {
      display: inline-flex;
      align-items: center;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      padding-right: 2px;
    }

    .dc-gb-history-tab-wrap.active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
    }

    .dc-gb-history-tab-btn {
      border: 0;
      background: transparent;
      padding-right: 4px;
    }

    .dc-gb-tab-close {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 18px;
      height: 18px;
      padding: 0;
      border: 0;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
    }

    .dc-gb-tab-close:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-gb-tab-close:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-gb-ai-disabled-hint {
      font-size: 11px;
      color: var(--dc-text-muted);
      padding: 2px 2px 4px;
    }

    .dc-gb-ai-panel {
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-elevated, var(--dc-bg-surface));
      padding: 8px 12px;
      max-height: 260px;
      overflow-y: auto;
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-gb-ai-panel-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-gb-ai-panel-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-weight: 600;
      font-size: 12px;
      color: var(--dc-text);
    }

    .dc-gb-ai-panel-controls {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-gb-ai-inline-field {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-gb-ai-panel-body {
      display: flex;
      flex-direction: column;
      gap: 6px;
      font-size: 12px;
    }

    .dc-gb-ai-meta {
      display: flex;
      gap: 10px;
      flex-wrap: wrap;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-gb-ai-pr-title {
      font-weight: 600;
      font-size: 13px;
      color: var(--dc-text);
    }

    .dc-gb-ai-summary {
      margin: 0;
      color: var(--dc-text);
      line-height: 1.45;
    }

    .dc-gb-ai-list-label {
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
      text-transform: uppercase;
    }

    .dc-gb-ai-list {
      margin: 0;
      padding-left: 18px;
      color: var(--dc-text);
    }

    .dc-gb-ai-pre {
      margin: 0;
      padding: 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      white-space: pre-wrap;
      word-break: break-word;
    }

    .dc-gb-ai-pre.compact {
      padding: 4px 6px;
    }

    .dc-gb-ai-panel-actions {
      display: flex;
      gap: 6px;
    }

    .dc-gb-ai-findings {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-gb-ai-finding {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      padding: 6px 8px;
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-gb-ai-finding-head {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-gb-ai-sev {
      font-size: 10px;
      font-weight: 700;
      text-transform: uppercase;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-gb-ai-sev[data-sev='critical'],
    .dc-gb-ai-sev[data-sev='high'] {
      background: var(--dc-danger-bg, var(--dc-bg-hover));
      color: var(--dc-danger, var(--dc-text));
    }

    .dc-gb-ai-cat {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-gb-ai-finding-title {
      font-weight: 600;
      color: var(--dc-text);
    }

    .dc-gb-ai-finding-msg {
      margin: 0;
      color: var(--dc-text-muted);
      line-height: 1.4;
    }

    .dc-gb-link-btn {
      border: 0;
      background: transparent;
      color: var(--dc-accent);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
      padding: 0;
      text-decoration: underline;
    }
  `,
})
export class GitBrowserComponent {
  private readonly backend = inject(GIT_BACKEND_API);
  private readonly diffBackend = inject(DIFF_BACKEND_API);
  private readonly destroyRef = inject(DestroyRef);

  readonly repoPath = input<string>('/workspace/dev-commander');
  readonly signCommits = input<boolean>(false);
  readonly aiAvailable = input<boolean>(true);
  readonly aiDisabledHint = input<string>(
    'Configure an AI provider in Settings to enable AI Git workflows.',
  );

  readonly commitSelected = output<CommitDetail>();
  readonly branchChanged = output<string>();
  readonly statusChanged = output<GitStatusSummary>();
  readonly openFileRequested = output<string>();
  readonly resolveConflictRequested = output<GitConflictThreeWayPayload>();
  readonly saveFileRequested = output<FileCompareSaveEvent>();
  readonly fixReviewFindingWithAgentRequested = output<GitBranchReviewFinding>();
  readonly fixPrCommentWithAgentRequested = output<{
    readonly prNumber: number;
    readonly prTitle: string;
    readonly comment: {
      readonly id: string;
      readonly author: string;
      readonly body: string;
      readonly filePath?: string | null;
      readonly line?: number | null;
    };
  }>();

  private readonly branchSearchInputRef =
    viewChild<ElementRef<HTMLInputElement>>('branchSearchInput');
  private readonly newBranchInputRef = viewChild<ElementRef<HTMLInputElement>>('newBranchInput');
  private readonly tagNameInputRef = viewChild<ElementRef<HTMLInputElement>>('tagNameInput');
  private readonly vcsQueryInputRef = viewChild<ElementRef<HTMLInputElement>>('vcsQueryInput');
  private readonly mergeBranchSelectRef =
    viewChild<ElementRef<HTMLSelectElement>>('mergeBranchSelect');
  private readonly resetTargetInputRef =
    viewChild<ElementRef<HTMLInputElement>>('resetTargetInput');
  private readonly newRemoteNameInputRef =
    viewChild<ElementRef<HTMLInputElement>>('newRemoteNameInput');

  readonly activeTab = signal<GitBrowserTab>('log');
  readonly fileHistoryTabs = signal<readonly GitFileHistoryTabEntry[]>([]);
  readonly activeHistoryTabId = signal<string | null>(null);
  readonly activeHistoryTab = computed<GitFileHistoryTabEntry | null>(() => {
    const id = this.activeHistoryTabId();
    if (!id) return null;
    return this.fileHistoryTabs().find((t) => t.id === id) ?? null;
  });
  readonly branchPaneWidth = signal<number>(185);
  readonly detailPaneWidth = signal<number>(280);
  readonly stagingPaneWidth = signal<number>(340);

  private activeResizeCleanup: (() => void) | null = null;

  startPaneResize(event: PointerEvent, pane: 'branch' | 'detail' | 'staging'): void {
    event.preventDefault();
    this.activeResizeCleanup?.();
    const sash = event.currentTarget as HTMLElement | null;
    sash?.classList.add('dragging');
    const startX = event.clientX;
    const startWidth =
      pane === 'branch'
        ? this.branchPaneWidth()
        : pane === 'detail'
          ? this.detailPaneWidth()
          : this.stagingPaneWidth();
    const prevUserSelect = document.body.style.userSelect;
    const prevCursor = document.body.style.cursor;
    document.body.style.userSelect = 'none';
    document.body.style.cursor = 'col-resize';

    const onMove = (moveEvent: PointerEvent) => {
      const dx = moveEvent.clientX - startX;
      if (pane === 'branch') {
        this.branchPaneWidth.set(Math.min(520, Math.max(140, Math.round(startWidth + dx))));
      } else if (pane === 'detail') {
        this.detailPaneWidth.set(Math.min(680, Math.max(200, Math.round(startWidth - dx))));
      } else {
        this.stagingPaneWidth.set(Math.min(680, Math.max(240, Math.round(startWidth + dx))));
      }
      this.commitTableApi()?.repaintHard();
    };

    const cleanup = () => {
      sash?.classList.remove('dragging');
      document.body.style.userSelect = prevUserSelect;
      document.body.style.cursor = prevCursor;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', cleanup);
      window.removeEventListener('pointercancel', cleanup);
      this.activeResizeCleanup = null;
      this.commitTableApi()?.repaintHard();
    };

    this.activeResizeCleanup = cleanup;
    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', cleanup);
    window.addEventListener('pointercancel', cleanup);
  }

  onPaneSashKeydown(event: KeyboardEvent, pane: 'branch' | 'detail' | 'staging'): void {
    if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') {
      return;
    }
    event.preventDefault();
    const step = (event.shiftKey ? 40 : 16) * (event.key === 'ArrowRight' ? 1 : -1);
    if (pane === 'branch') {
      this.branchPaneWidth.set(Math.min(520, Math.max(140, this.branchPaneWidth() + step)));
    } else if (pane === 'detail') {
      this.detailPaneWidth.set(Math.min(680, Math.max(200, this.detailPaneWidth() - step)));
    } else {
      this.stagingPaneWidth.set(Math.min(680, Math.max(240, this.stagingPaneWidth() + step)));
    }
    this.commitTableApi()?.repaintHard();
  }
  readonly isGitRepo = signal<boolean>(true);
  readonly nonGitReason = signal<string | null>(null);
  readonly status = signal<GitStatusSummary>({
    branch: undefined,
    detached: false,
    ahead: 0,
    behind: 0,
    files: [],
    hasConflicts: false,
  });
  readonly branches = signal<readonly BranchRef[]>([]);
  readonly commitRows = signal<readonly CommitGraphRow[]>([]);
  readonly selectedDetail = signal<CommitDetail | null>(null);
  readonly activeLogDiff = signal<GitFileDiffPair | null>(null);

  readonly branchSearch = signal<string>('');
  readonly collapsedFolders = signal<ReadonlySet<string>>(new Set());
  readonly showNewBranchForm = signal<boolean>(false);
  readonly newBranchName = signal<string>('');

  readonly filterText = signal<string>('');
  readonly filterRegex = signal<boolean>(false);
  readonly filterCaseSensitive = signal<boolean>(false);
  readonly selectedBranchFilter = signal<string>('');
  readonly filterAuthor = signal<string>('');
  readonly filterFilePath = signal<string>('');

  readonly commitTableApi = signal<TableApi | undefined>(undefined);
  readonly copiedHash = signal<string | null>(null);

  // Commit / Changes panel state
  readonly commitMessage = signal<string>('');
  readonly amendCommit = signal<boolean>(false);
  readonly activeWorkingDiff = signal<GitFileDiffPair | null>(null);
  readonly workingPreviewMode = signal<WorkingPreviewMode>('diff');
  readonly showBlame = computed(() => this.workingPreviewMode() === 'blame');
  readonly blameLines = signal<readonly BlameLine[]>([]);
  readonly activeWorkingHunks = signal<readonly GitHunkPatchRequest[]>([]);
  readonly selectedHunkLines = signal<Readonly<Record<number, ReadonlySet<number>>>>({});
  readonly logLimit = signal<number>(500);
  readonly knownAuthors = signal<readonly string[]>([]);
  readonly pendingConfirm = signal<ConfirmActionState | null>(null);
  readonly tagModalTarget = signal<string | null>(null);
  readonly newTagName = signal<string>('');
  readonly newTagMessage = signal<string>('');
  readonly mergeModalOpen = signal<boolean>(false);
  readonly mergeTargetBranch = signal<string>('');
  readonly resetModalOpen = signal<boolean>(false);
  readonly resetTargetRef = signal<string>('HEAD');
  readonly resetMode = signal<ResetMode>('mixed');
  readonly remotesModalOpen = signal<boolean>(false);
  readonly remotes = signal<readonly RemoteInfo[]>([]);
  readonly newRemoteName = signal<string>('');
  readonly newRemoteUrl = signal<string>('');

  // Worktrees & Stash state
  readonly worktrees = signal<readonly WorktreeInfo[]>([]);
  readonly newWorktreePath = signal<string>('');
  readonly newWorktreeBranch = signal<string>('');
  readonly newWorktreeCreateBranch = signal<boolean>(true);

  readonly stashes = signal<readonly StashEntry[]>([]);
  readonly stashMessage = signal<string>('');
  readonly stashIncludeUntracked = signal<boolean>(false);
  readonly generatedPatch = signal<string>('');

  // VCS Operations Popup (Ctrl+V)
  readonly vcsPopupOpen = signal<boolean>(false);
  readonly vcsQuery = signal<string>('');
  readonly vcsActiveIndex = signal<number>(0);

  private lastLoadedRepo: string | null = null;
  private repoLoadSeq = 0;
  private logLoadSeq = 0;

  readonly feedbackMessage = signal<string>('');
  readonly feedbackError = signal<boolean>(false);

  readonly conventionalTemplates = CONVENTIONAL_TEMPLATES;

  readonly commitTableOptions = {
    defaultRowHeights: {
      header: 26,
      body: 26,
      footer: 0,
    },
    horizontalBorderVisible: false,
    verticalBorderVisible: false,
  };

  readonly tagNameSet = computed(
    () =>
      new Set(
        this.branches()
          .filter((b) => b.kind === 'tag')
          .map((b) => b.name),
      ),
  );

  readonly remoteNameSet = computed(
    () =>
      new Set(
        this.branches()
          .filter((b) => b.kind === 'remote')
          .map((b) => b.name),
      ),
  );

  private readonly metroGraphRenderer = new MetroGraphCellRenderer();
  private readonly subjectRenderer = new CommitSubjectCellRenderer(
    () => this.tagNameSet(),
    () => this.remoteNameSet(),
  );

  readonly dirtyCount = computed(() => this.status().files.length);
  readonly stagedCount = computed(() => this.status().files.filter((f) => f.staged).length);
  readonly canCommit = computed(
    () => this.commitMessage().trim().length > 0 && (this.stagedCount() > 0 || this.amendCommit()),
  );
  readonly hasMoreCommits = computed(() => this.commitRows().length >= this.logLimit());

  readonly hasActiveFilters = computed(
    () =>
      this.filterText().trim().length > 0 ||
      this.selectedBranchFilter().length > 0 ||
      this.filterAuthor().length > 0 ||
      this.filterFilePath().length > 0,
  );

  readonly mergeableBranches = computed<readonly BranchRef[]>(() => {
    const current = this.status().branch;
    return this.branches().filter(
      (b) => (b.kind === 'local' || b.kind === 'remote') && !b.isHead && b.name !== current,
    );
  });

  readonly uniqueAuthors = computed<readonly string[]>(() => {
    const names = new Set<string>(this.knownAuthors());
    for (const row of this.commitRows()) {
      names.add(row.commit.author);
    }
    return [...names].sort((a, b) => a.localeCompare(b));
  });

  readonly visibleBranchTree = computed<readonly FlatBranchTreeItem[]>(() => {
    const query = this.branchSearch().trim().toLowerCase();
    const filteredRefs = query
      ? this.branches().filter((b) => b.name.toLowerCase().includes(query))
      : this.branches();
    const tree = buildBranchTree(filteredRefs);
    const collapsed = this.collapsedFolders();
    const items: FlatBranchTreeItem[] = [];

    const visit = (nodes: readonly BranchTreeNode[], depth: number): void => {
      for (const node of nodes) {
        const expanded = query.length > 0 || !collapsed.has(node.id);
        items.push({ node, depth, expanded });
        if (node.isFolder && expanded && node.children.length > 0) {
          visit(node.children, depth + 1);
        }
      }
    };

    visit(tree, 0);
    return items;
  });

  readonly commitGridRows = computed<readonly CommitGridRow[]>(() => {
    const rows = this.commitRows();
    const status = this.status();
    const headHash = status.headHash?.trim() ?? '';
    const headBranch = !status.detached ? (status.branch?.trim() ?? '') : '';
    return rows.map((graphRow, idx) => {
      const incoming = new Set<number>();
      if (idx > 0) {
        for (const edge of rows[idx - 1].edges) {
          incoming.add(edge.toLane);
        }
      }
      const commit = graphRow.commit;
      const isHead =
        (headHash.length > 0 &&
          (commit.hash === headHash ||
            headHash.startsWith(commit.hash) ||
            commit.hash.startsWith(headHash) ||
            commit.shortHash === headHash)) ||
        commit.refs.includes('HEAD') ||
        (headBranch.length > 0 && commit.refs.includes(headBranch));
      return {
        graph: '',
        subject: commit.subject,
        author: commit.author,
        date: formatCompactTimestamp(commit.timestamp),
        shortHash: commit.shortHash,
        graphRow,
        incomingLanes: incoming,
        isHead,
      };
    });
  });

  readonly graphColumnWidthPx = computed<number>(() => {
    let maxLane = 0;
    for (const row of this.commitRows()) {
      if (row.lane > maxLane) {
        maxLane = row.lane;
      }
      for (const active of row.activeLanes) {
        if (active > maxLane) {
          maxLane = active;
        }
      }
      for (const edge of row.edges) {
        if (edge.fromLane > maxLane) {
          maxLane = edge.fromLane;
        }
        if (edge.toLane > maxLane) {
          maxLane = edge.toLane;
        }
      }
    }
    return Math.min(180, Math.max(50, GRAPH_PAD_X * 2 + (maxLane + 1) * GRAPH_LANE_STEP + 4));
  });

  readonly commitTableModel = computed<TableModelIf>(() =>
    TableFactory.createTableModel({
      rows: [...this.commitGridRows()],
      defaultRowHeights: this.commitTableOptions.defaultRowHeights,
      columnDefs: [
        ColumnDef.create({
          property: 'graph',
          headerLabel: 'Graph',
          width: new Size(this.graphColumnWidthPx(), 'px'),
          bodyRenderer: this.metroGraphRenderer,
        }),
        ColumnDef.create({
          property: 'subject',
          headerLabel: 'Commit Message',
          width: px400,
          bodyRenderer: this.subjectRenderer,
        }),
        ColumnDef.create({
          property: 'author',
          headerLabel: 'Author',
          width: px120,
        }),
        ColumnDef.create({
          property: 'date',
          headerLabel: 'Date',
          width: px130,
        }),
        ColumnDef.create({
          property: 'shortHash',
          headerLabel: 'Hash',
          width: px80,
        }),
      ],
    }),
  );

  readonly vcsOperations = computed<readonly VcsOperationItem[]>(() => [
    {
      id: 'fetch',
      icon: 'download',
      label: 'Fetch All Remotes (--prune)',
      shortcut: '',
      description: 'Fetch latest refs from all remotes and prune deleted branches',
      run: () => void this.fetchRemotes(),
    },
    {
      id: 'pull-merge',
      icon: 'arrow-down',
      label: 'Pull (Merge)',
      shortcut: '',
      description: 'Pull upstream commits into the current branch',
      run: () => void this.pullChanges(false),
    },
    {
      id: 'pull-rebase',
      icon: 'git-merge',
      label: 'Pull (--rebase)',
      shortcut: '',
      description: 'Pull upstream commits and rebase local branch onto upstream',
      run: () => void this.pullChanges(true),
    },
    {
      id: 'push',
      icon: 'upload',
      label: 'Push Current Branch',
      shortcut: '',
      description: 'Push committed changes to remote',
      run: () => void this.pushChanges(false),
    },
    {
      id: 'push-lease',
      icon: 'upload',
      label: 'Push (--force-with-lease)',
      shortcut: '',
      description: 'Safely force-push rewritten history after interactive rebase',
      run: () => void this.pushChanges(true),
    },
    {
      id: 'commit',
      icon: 'git-commit',
      label: 'Commit Changes...',
      shortcut: 'Cmd+K',
      description: 'Open Commit & Staging panel to review changes and commit',
      run: () => this.setTab('commit'),
    },
    {
      id: 'new-branch',
      icon: 'git-branch',
      label: 'New Branch...',
      shortcut: 'Opt+Cmd+N',
      description: 'Create and checkout a new branch from HEAD',
      run: () => {
        this.setTab('log');
        this.showNewBranchForm.set(true);
      },
    },
    {
      id: 'merge-selected',
      icon: 'git-merge',
      label: 'Merge Filtered Branch into HEAD',
      shortcut: '',
      description: this.selectedBranchFilter()
        ? `Merge ${this.selectedBranchFilter()} into ${this.status().branch ?? 'HEAD'}`
        : 'Select a branch in the tree first to merge it into HEAD',
      run: () => {
        const target = this.selectedBranchFilter();
        if (target) {
          void this.mergeSelectedBranch(target);
        } else {
          this.notify('Select a target branch in the branch tree to merge.', true);
        }
      },
    },
    {
      id: 'stash',
      icon: 'stash',
      label: 'Stash Changes...',
      shortcut: '',
      description: 'Switch to Stash panel to save or pop working tree changes',
      run: () => this.setTab('stash'),
    },
    {
      id: 'worktrees',
      icon: 'layers',
      label: 'Manage Worktrees...',
      shortcut: '',
      description: 'List, add, or remove linked Git worktrees',
      run: () => this.setTab('worktrees'),
    },
    {
      id: 'patch',
      icon: 'git-diff',
      label: 'Create Working Tree Patch',
      shortcut: '',
      description: 'Generate a unified diff patch from uncommitted changes',
      run: () => {
        this.setTab('stash');
        void this.createWorkingTreePatch();
      },
    },
    {
      id: 'refresh',
      icon: 'refresh',
      label: 'Refresh Repository',
      shortcut: '',
      description: 'Reload status, branches, commit graph, worktrees, and stashes',
      run: () => {
        void this.refreshAll();
      },
    },
  ]);

  readonly filteredVcsOperations = computed<readonly VcsOperationItem[]>(() => {
    const query = this.vcsQuery().trim().toLowerCase();
    if (!query) {
      return this.vcsOperations();
    }
    return this.vcsOperations().filter(
      (op) =>
        op.label.toLowerCase().includes(query) || op.description.toLowerCase().includes(query),
    );
  });

  constructor() {
    this.destroyRef.onDestroy(() => {
      this.activeResizeCleanup?.();
    });

    effect(() => {
      const repo = this.repoPath().trim();
      if (!repo) {
        this.lastLoadedRepo = '';
        this.resetRepositoryState();
        this.isGitRepo.set(false);
        this.nonGitReason.set('Open a folder with a Git repository to view commits and changes.');
        return;
      }
      if (this.lastLoadedRepo !== null && this.lastLoadedRepo !== repo) {
        this.resetRepositoryState();
      }
      this.lastLoadedRepo = repo;
      this.logLimit.set(500);
      void this.loadRepositoryState(repo);
    });

    effect(() => {
      const repo = this.repoPath().trim();
      const filter = this.currentCommitFilter();
      if (!repo || !this.isGitRepo()) {
        return;
      }
      void this.loadCommitLog(repo, filter);
    });

    effect(() => {
      if (this.showNewBranchForm()) {
        queueMicrotask(() => this.newBranchInputRef()?.nativeElement.focus());
      }
    });

    effect(() => {
      if (this.tagModalTarget() !== null) {
        queueMicrotask(() => {
          const el = this.tagNameInputRef()?.nativeElement;
          el?.focus();
          el?.select();
        });
      }
    });

    effect(() => {
      if (this.vcsPopupOpen()) {
        this.vcsActiveIndex.set(0);
        queueMicrotask(() => {
          const el = this.vcsQueryInputRef()?.nativeElement;
          el?.focus();
          el?.select();
        });
      }
    });

    effect(() => {
      if (this.mergeModalOpen()) {
        queueMicrotask(() => this.mergeBranchSelectRef()?.nativeElement.focus());
      }
    });

    effect(() => {
      if (this.resetModalOpen()) {
        queueMicrotask(() => {
          const el = this.resetTargetInputRef()?.nativeElement;
          el?.focus();
          el?.select();
        });
      }
    });

    effect(() => {
      if (this.remotesModalOpen()) {
        queueMicrotask(() => this.newRemoteNameInputRef()?.nativeElement.focus());
      }
    });

    effect((onCleanup) => {
      const api = this.commitTableApi();
      if (!api) {
        return;
      }
      const unsubscribe = api.subscribe({
        onMouseClicked: (evt: GeMouseEvent) => {
          if (evt.areaIdent !== 'body' || evt.rowIndex < 0) {
            return;
          }
          const rows = this.commitGridRows();
          const row = rows[evt.rowIndex];
          if (!row) {
            return;
          }
          void this.selectCommit(row.graphRow.commit.hash);
        },
      });
      onCleanup(() => unsubscribe());
    });
  }

  onHostKeydown(event: KeyboardEvent): void {
    if (event.ctrlKey && !event.metaKey && !event.altKey && event.key.toLowerCase() === 'v') {
      const target = event.target as HTMLElement | null;
      const isEditable =
        target instanceof HTMLInputElement ||
        target instanceof HTMLTextAreaElement ||
        target?.isContentEditable === true;
      if (!isEditable) {
        event.preventDefault();
        this.openVcsPopup();
      }
    }
  }

  setTab(tab: GitBrowserTab): void {
    this.activeHistoryTabId.set(null);
    this.activeTab.set(tab);
  }

  openFileHistory(
    filePath: string,
    options?: { readonly startLine?: number; readonly endLine?: number },
  ): void {
    const normalized = filePath.trim().replace(/\\/g, '/').replace(/^\/+/, '');
    if (!normalized) {
      return;
    }
    const startLine =
      options?.startLine && options.startLine >= 1 ? Math.floor(options.startLine) : null;
    const endLine =
      options?.endLine && startLine !== null && options.endLine >= startLine
        ? Math.floor(options.endLine)
        : null;
    const baseName = normalized.includes('/')
      ? normalized.slice(normalized.lastIndexOf('/') + 1)
      : normalized;
    const id =
      startLine !== null && endLine !== null
        ? `hist:${normalized}:${startLine}-${endLine}`
        : `hist:${normalized}`;
    const title =
      startLine !== null && endLine !== null
        ? `History: ${baseName} (L${startLine}-${endLine})`
        : `History: ${baseName}`;

    const existing = this.fileHistoryTabs().find((t) => t.id === id);
    if (!existing) {
      this.fileHistoryTabs.update((tabs) => [
        ...tabs,
        { id, filePath: normalized, title, startLine, endLine },
      ]);
    }
    this.activeHistoryTabId.set(id);
  }

  selectFileHistoryTab(id: string): void {
    if (this.fileHistoryTabs().some((t) => t.id === id)) {
      this.activeHistoryTabId.set(id);
    }
  }

  closeFileHistoryTab(id: string): void {
    const remaining = this.fileHistoryTabs().filter((t) => t.id !== id);
    this.fileHistoryTabs.set(remaining);
    if (this.activeHistoryTabId() === id) {
      this.activeHistoryTabId.set(remaining[remaining.length - 1]?.id ?? null);
    }
  }

  async onHistoryRestoreRequested(ev: GitHistoryRestoreEvent): Promise<void> {
    const repo = this.repoPath().trim().replace(/\\/g, '/').replace(/\/+$/, '');
    const normalizedRel = ev.path.replace(/\\/g, '/').replace(/^\/+/, '');
    const isAbs = ev.path.startsWith('/') || /^[A-Za-z]:[\\/]/.test(ev.path);
    const absPath =
      repo && !isAbs && !normalizedRel.startsWith(repo) ? `${repo}/${normalizedRel}` : ev.path;
    try {
      if (this.diffBackend.saveTextFile) {
        await this.diffBackend.saveTextFile(absPath, ev.content);
      }
      this.saveFileRequested.emit({
        side: 'right',
        path: absPath,
        content: ev.content,
      });
      this.notify(`Restored ${ev.path} from commit ${ev.commitShortHash}.`, false);
    } catch (err: unknown) {
      this.notify(err instanceof Error ? err.message : `Failed to restore ${ev.path}`, true);
    }
  }

  formatTimestamp(iso: string): string {
    return formatCompactTimestamp(iso);
  }

  statusLetter(status: FileStatusKind): string {
    return statusBadgeLetter(status);
  }

  branchNodeIcon(node: BranchTreeNode, expanded: boolean): DcIconName {
    if (node.isFolder) {
      if (node.id === 'section:local') {
        return 'git-branch';
      }
      if (node.id === 'section:remote') {
        return 'globe';
      }
      if (node.id === 'section:tags') {
        return 'tag';
      }
      return expanded ? 'folder-open' : 'folder';
    }
    if (node.kind === 'tag') {
      return 'tag';
    }
    if (node.kind === 'remote') {
      return 'globe';
    }
    return 'git-branch';
  }

  branchNodeTone(node: BranchTreeNode): DcIconTone {
    if (node.isHead || node.id === 'section:local') {
      return 'accent';
    }
    if (node.kind === 'tag' || node.id === 'section:tags') {
      return 'success';
    }
    if (node.id === 'section:remote') {
      return 'property';
    }
    return 'muted';
  }

  refIcon(refName: string): DcIconName {
    if (this.remoteNameSet().has(refName)) {
      return 'globe';
    }
    if (this.tagNameSet().has(refName)) {
      return 'tag';
    }
    return 'git-branch';
  }

  resetRepositoryState(): void {
    this.status.set({
      branch: undefined,
      headHash: undefined,
      detached: false,
      ahead: 0,
      behind: 0,
      files: [],
      hasConflicts: false,
    });
    this.branches.set([]);
    this.commitRows.set([]);
    this.selectedDetail.set(null);
    this.activeLogDiff.set(null);
    this.branchSearch.set('');
    this.showNewBranchForm.set(false);
    this.newBranchName.set('');
    this.filterText.set('');
    this.filterRegex.set(false);
    this.filterCaseSensitive.set(false);
    this.selectedBranchFilter.set('');
    this.filterAuthor.set('');
    this.filterFilePath.set('');
    this.knownAuthors.set([]);
    this.logLimit.set(500);
    this.activeWorkingDiff.set(null);
    this.blameLines.set([]);
    this.activeWorkingHunks.set([]);
    this.selectedHunkLines.set({});
    this.commitMessage.set('');
    this.amendCommit.set(false);
    this.generatedPatch.set('');
    this.worktrees.set([]);
    this.stashes.set([]);
    this.remotes.set([]);
    this.pendingConfirm.set(null);
    this.tagModalTarget.set(null);
    this.mergeModalOpen.set(false);
    this.resetModalOpen.set(false);
    this.remotesModalOpen.set(false);
    this.vcsPopupOpen.set(false);
    this.nonGitReason.set(null);
    this.clearFeedback();
  }

  openNewBranchFlow(): void {
    this.setTab('log');
    this.showNewBranchForm.set(true);
    queueMicrotask(() => this.newBranchInputRef()?.nativeElement.focus());
  }

  focusBranchesPane(): void {
    this.setTab('log');
    queueMicrotask(() => this.branchSearchInputRef()?.nativeElement.focus());
  }

  openCreateTagDialog(targetHash?: string): void {
    this.setTab('log');
    const resolved =
      targetHash?.trim() ||
      this.selectedDetail()?.commit.hash ||
      this.status().headHash ||
      this.commitRows()[0]?.commit.hash ||
      'HEAD';
    this.openTagDialog(resolved);
  }

  openMergeDialog(): void {
    this.setTab('log');
    const first = this.selectedBranchFilter() || this.mergeableBranches()[0]?.name || '';
    this.mergeTargetBranch.set(first);
    this.mergeModalOpen.set(true);
  }

  onMergeTargetChange(event: Event): void {
    this.mergeTargetBranch.set((event.target as HTMLSelectElement).value);
  }

  async submitMergeDialog(): Promise<void> {
    const branch = this.mergeTargetBranch().trim();
    if (!branch) return;
    this.mergeModalOpen.set(false);
    await this.mergeSelectedBranch(branch);
  }

  openResetHeadDialog(): void {
    this.setTab('log');
    const target = this.selectedDetail()?.commit.shortHash || this.status().headHash || 'HEAD';
    this.resetTargetRef.set(target);
    this.resetMode.set('mixed');
    this.resetModalOpen.set(true);
  }

  onResetTargetInput(event: Event): void {
    this.resetTargetRef.set((event.target as HTMLInputElement).value);
  }

  onResetModeChange(event: Event): void {
    this.resetMode.set((event.target as HTMLSelectElement).value as ResetMode);
  }

  submitResetDialog(): void {
    const target = this.resetTargetRef().trim();
    if (!target) return;
    const mode = this.resetMode();
    this.resetModalOpen.set(false);
    this.requestResetToCommit(target, mode);
  }

  filterByFilePath(filePath: string): void {
    this.setTab('log');
    this.filterFilePath.set(filePath.trim());
  }

  async openManageRemotesDialog(): Promise<void> {
    this.setTab('log');
    this.newRemoteName.set('');
    this.newRemoteUrl.set('');
    this.remotesModalOpen.set(true);
    const repo = this.repoPath().trim();
    if (!repo) return;
    try {
      const list = await this.backend.listRemotes(repo);
      this.remotes.set(list);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to load remotes', true);
    }
  }

  onNewRemoteNameInput(event: Event): void {
    this.newRemoteName.set((event.target as HTMLInputElement).value);
  }

  onNewRemoteUrlInput(event: Event): void {
    this.newRemoteUrl.set((event.target as HTMLInputElement).value);
  }

  async addGitRemote(): Promise<void> {
    const name = this.newRemoteName().trim();
    const url = this.newRemoteUrl().trim();
    if (!name || !url || !this.backend.addRemote) return;
    try {
      await this.backend.addRemote(this.repoPath(), name, url);
      this.newRemoteName.set('');
      this.newRemoteUrl.set('');
      this.remotes.set(await this.backend.listRemotes(this.repoPath()));
      this.notify(`Added remote '${name}'.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to add remote', true);
    }
  }

  async removeGitRemote(name: string): Promise<void> {
    if (!this.backend.removeRemote) return;
    try {
      await this.backend.removeRemote(this.repoPath(), name);
      this.remotes.set(await this.backend.listRemotes(this.repoPath()));
      this.notify(`Removed remote '${name}'.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to remove remote', true);
    }
  }

  private currentCommitFilter(): CommitFilter {
    return {
      text: this.filterText().trim() || undefined,
      regex: this.filterRegex(),
      caseSensitive: this.filterCaseSensitive(),
      branch: this.selectedBranchFilter() || undefined,
      author: this.filterAuthor() || undefined,
      path: this.filterFilePath() || undefined,
      limit: this.logLimit(),
    };
  }

  clearFeedback(): void {
    this.feedbackMessage.set('');
    this.feedbackError.set(false);
  }

  async refreshAll(): Promise<void> {
    await this.loadRepositoryState(this.repoPath());
    await this.loadCommitLog(this.repoPath(), this.currentCommitFilter());
    this.notify('Repository refreshed.', false);
  }

  loadMoreCommits(): void {
    this.logLimit.update((cur) => cur + 500);
  }

  async fetchRemotes(): Promise<void> {
    if (!this.backend.fetch) return;
    try {
      const out = await this.backend.fetch(this.repoPath(), undefined, true);
      await this.refreshAll();
      this.notify(out || 'Fetched all remotes.', false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Fetch failed', true);
    }
  }

  async pullChanges(rebase: boolean): Promise<void> {
    if (!this.backend.pull) return;
    try {
      const out = await this.backend.pull(this.repoPath(), { rebase });
      await this.refreshAll();
      this.notify(out || (rebase ? 'Pulled with rebase.' : 'Pulled upstream changes.'), false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Pull failed', true);
    }
  }

  async pushChanges(forceWithLease: boolean): Promise<void> {
    try {
      const branch = this.status().branch ?? undefined;
      const out = await this.backend.push(this.repoPath(), {
        branch,
        forceWithLease,
      });
      await this.loadRepositoryState(this.repoPath());
      this.notify(out || 'Pushed successfully.', false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Push failed', true);
    }
  }

  requestDeleteBranch(name: string): void {
    this.pendingConfirm.set({
      title: 'Delete Branch',
      message: `Delete local branch "${name}"?`,
      confirmLabel: 'Delete Branch',
      run: async () => {
        await this.backend.deleteBranch(this.repoPath(), name, false);
        await this.refreshAll();
        this.notify(`Deleted branch '${name}'.`, false);
      },
    });
  }

  async deleteTag(name: string): Promise<void> {
    if (!this.backend.deleteTag) return;
    try {
      await this.backend.deleteTag(this.repoPath(), name);
      await this.refreshAll();
      this.notify(`Deleted tag '${name}'.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to delete tag', true);
    }
  }

  openTagDialog(commitHash: string): void {
    this.newTagName.set('');
    this.newTagMessage.set('');
    this.tagModalTarget.set(commitHash);
  }

  onNewTagNameInput(event: Event): void {
    this.newTagName.set((event.target as HTMLInputElement).value);
  }

  onNewTagMessageInput(event: Event): void {
    this.newTagMessage.set((event.target as HTMLInputElement).value);
  }

  async submitCreateTag(): Promise<void> {
    const target = this.tagModalTarget();
    const name = this.newTagName().trim();
    if (!target || !name || !this.backend.createTag) return;
    try {
      await this.backend.createTag(
        this.repoPath(),
        name,
        target,
        this.newTagMessage().trim() || undefined,
      );
      this.tagModalTarget.set(null);
      await this.refreshAll();
      this.notify(`Created tag '${name}' at ${target.slice(0, 7)}.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to create tag', true);
    }
  }

  async cherryPickCommit(hash: string): Promise<void> {
    if (!this.backend.cherryPick) return;
    try {
      const res = await this.backend.cherryPick(this.repoPath(), hash);
      await this.refreshAll();
      this.notify(
        res.hasConflicts
          ? `Cherry-pick conflicts in: ${res.conflictingFiles.join(', ')}`
          : res.output || `Cherry-picked ${hash.slice(0, 7)}.`,
        res.hasConflicts,
      );
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Cherry-pick failed', true);
    }
  }

  async revertCommitAction(hash: string): Promise<void> {
    if (!this.backend.revertCommit) return;
    try {
      const res = await this.backend.revertCommit(this.repoPath(), hash);
      await this.refreshAll();
      this.notify(
        res.hasConflicts
          ? `Revert conflicts in: ${res.conflictingFiles.join(', ')}`
          : res.output || `Reverted ${hash.slice(0, 7)}.`,
        res.hasConflicts,
      );
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Revert failed', true);
    }
  }

  requestResetToCommit(hash: string, mode: ResetMode): void {
    this.pendingConfirm.set({
      title: `Git Reset (--${mode})`,
      message: `Reset current branch to commit ${hash.slice(0, 7)} using --${mode} mode?`,
      confirmLabel: `Reset --${mode}`,
      run: async () => {
        if (!this.backend.reset) return;
        const out = await this.backend.reset(this.repoPath(), hash, mode);
        await this.refreshAll();
        this.notify(out || `Reset HEAD to ${hash.slice(0, 7)} (--${mode}).`, false);
      },
    });
  }

  requestRollbackFile(filePath: string): void {
    this.pendingConfirm.set({
      title: 'Discard Changes',
      message: `Discard all uncommitted changes in "${filePath}"? This cannot be undone.`,
      confirmLabel: 'Discard Changes',
      run: async () => {
        if (!this.backend.rollbackFile) return;
        await this.backend.rollbackFile(this.repoPath(), filePath);
        if (this.activeWorkingDiff()?.path === filePath) {
          this.activeWorkingDiff.set(null);
          this.activeWorkingHunks.set([]);
        }
        await this.reloadStatus();
        this.notify(`Discarded changes in '${filePath}'.`, false);
      },
    });
  }

  async runConfirmedAction(): Promise<void> {
    const action = this.pendingConfirm();
    this.pendingConfirm.set(null);
    if (!action) return;
    try {
      await action.run();
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Operation failed', true);
    }
  }

  async openConflictMerge(filePath: string): Promise<void> {
    if (!this.backend.getConflictVersions) {
      this.openFileRequested.emit(filePath);
      return;
    }
    try {
      const payload = await this.backend.getConflictVersions(this.repoPath(), filePath);
      this.resolveConflictRequested.emit(payload);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to load conflict versions', true);
    }
  }

  onRebaseExecuted(): void {
    void this.refreshAll();
  }

  // Branch tree handlers
  onBranchSearchInput(event: Event): void {
    this.branchSearch.set((event.target as HTMLInputElement).value);
  }

  toggleBranchFolder(folderId: string): void {
    this.collapsedFolders.update((prev) => {
      const next = new Set(prev);
      if (next.has(folderId)) {
        next.delete(folderId);
      } else {
        next.add(folderId);
      }
      return next;
    });
  }

  selectBranchFilter(branchName: string): void {
    this.selectedBranchFilter.set(branchName);
  }

  toggleNewBranchForm(): void {
    this.showNewBranchForm.update((open) => !open);
    this.newBranchName.set('');
  }

  onNewBranchInput(event: Event): void {
    this.newBranchName.set((event.target as HTMLInputElement).value);
  }

  async createNewBranch(): Promise<void> {
    const name = this.newBranchName().trim();
    if (!name) {
      return;
    }
    try {
      await this.backend.createBranch(this.repoPath(), name, undefined, true);
      this.showNewBranchForm.set(false);
      this.newBranchName.set('');
      await this.loadRepositoryState(this.repoPath());
      this.branchChanged.emit(name);
      this.notify(`Created and checked out branch '${name}'.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to create branch', true);
    }
  }

  async checkoutBranch(name: string): Promise<void> {
    try {
      await this.backend.checkoutBranch(this.repoPath(), name);
      await this.loadRepositoryState(this.repoPath());
      this.branchChanged.emit(name);
      this.notify(`Checked out '${name}'.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Checkout failed', true);
    }
  }

  async mergeSelectedBranch(branch: string): Promise<void> {
    try {
      const res = await this.backend.mergeBranch(this.repoPath(), branch);
      await this.refreshAll();
      if (res.hasConflicts) {
        this.notify(
          `Merge conflicts in: ${res.conflictingFiles.join(', ')}. Open File-Compare to resolve.`,
          true,
        );
      } else {
        this.notify(res.output || `Merged '${branch}'.`, false);
      }
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Merge failed', true);
    }
  }

  // Filter bar handlers
  onFilterTextInput(event: Event): void {
    this.filterText.set((event.target as HTMLInputElement).value);
  }

  toggleFilterRegex(): void {
    this.filterRegex.update((v) => !v);
  }

  toggleFilterCase(): void {
    this.filterCaseSensitive.update((v) => !v);
  }

  onBranchSelectChange(event: Event): void {
    this.selectedBranchFilter.set((event.target as HTMLSelectElement).value);
  }

  onAuthorSelectChange(event: Event): void {
    this.filterAuthor.set((event.target as HTMLSelectElement).value);
  }

  clearFilters(): void {
    this.filterText.set('');
    this.filterRegex.set(false);
    this.filterCaseSensitive.set(false);
    this.selectedBranchFilter.set('');
    this.filterAuthor.set('');
    this.filterFilePath.set('');
  }

  // Commit detail & diff handlers
  async selectCommit(hash: string): Promise<void> {
    try {
      const detail = await this.backend.getCommitDetail(this.repoPath(), hash);
      this.selectedDetail.set(detail);
      this.activeLogDiff.set(null);
      this.commitSelected.emit(detail);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to load commit details', true);
    }
  }

  async openCommitFileDiff(hash: string, file: ChangedFileEntry): Promise<void> {
    try {
      const pair = await this.backend.getCommitFileDiff(this.repoPath(), hash, file.path);
      this.activeLogDiff.set(pair);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to load file diff', true);
    }
  }

  closeCommitFileDiff(): void {
    this.activeLogDiff.set(null);
  }

  copyHash(hash: string): void {
    if (typeof navigator !== 'undefined' && navigator.clipboard) {
      void navigator.clipboard.writeText(hash);
    }
    this.copiedHash.set(hash);
    this.notify(`Copied commit hash ${hash.slice(0, 7)}.`, false);
  }

  onCommitDragStart(event: DragEvent, hash: string, subject: string): void {
    if (!event.dataTransfer) {
      return;
    }
    event.dataTransfer.effectAllowed = 'copy';
    event.dataTransfer.setData('text/plain', hash);
    event.dataTransfer.setData(
      'application/x-dc-context',
      JSON.stringify({
        kind: 'commit',
        hash,
        subject,
        label: `@commit:${hash.slice(0, 7)}`,
      }),
    );
  }

  async createPatchForCommit(hash: string): Promise<void> {
    try {
      const patch = await this.backend.createPatch(this.repoPath(), hash);
      this.generatedPatch.set(patch);
      this.setTab('stash');
      this.notify(`Generated patch for ${hash.slice(0, 7)}.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to create patch', true);
    }
  }

  // Staging & Commit handlers
  async toggleFileStage(file: WorkingTreeFile): Promise<void> {
    try {
      if (file.staged) {
        await this.backend.unstageFile(this.repoPath(), file.path);
      } else {
        await this.backend.stageFile(this.repoPath(), file.path);
      }
      await this.reloadStatus();
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Stage update failed', true);
    }
  }

  async stageAll(): Promise<void> {
    try {
      for (const file of this.status().files) {
        if (!file.staged) {
          await this.backend.stageFile(this.repoPath(), file.path);
        }
      }
      await this.reloadStatus();
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Stage all failed', true);
    }
  }

  async unstageAll(): Promise<void> {
    try {
      for (const file of this.status().files) {
        if (file.staged) {
          await this.backend.unstageFile(this.repoPath(), file.path);
        }
      }
      await this.reloadStatus();
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Unstage all failed', true);
    }
  }

  async inspectWorkingFile(filePath: string): Promise<void> {
    try {
      const pair = await this.backend.getWorkingTreeFileDiff(this.repoPath(), filePath);
      this.activeWorkingDiff.set(pair);
      this.selectedHunkLines.set({});
      if (this.workingPreviewMode() === 'blame') {
        const blame = await this.backend.blameFile(this.repoPath(), filePath);
        this.blameLines.set(blame);
      } else if (this.workingPreviewMode() === 'hunks') {
        await this.reloadWorkingHunks(filePath);
      }
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to load diff', true);
    }
  }

  async setWorkingPreviewMode(mode: WorkingPreviewMode): Promise<void> {
    this.workingPreviewMode.set(mode);
    const current = this.activeWorkingDiff();
    if (!current) return;
    try {
      if (mode === 'blame') {
        const blame = await this.backend.blameFile(this.repoPath(), current.path);
        this.blameLines.set(blame);
      } else if (mode === 'hunks') {
        await this.reloadWorkingHunks(current.path);
      }
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to switch preview mode', true);
    }
  }

  async toggleBlameView(): Promise<void> {
    await this.setWorkingPreviewMode(this.showBlame() ? 'diff' : 'blame');
  }

  private async reloadWorkingHunks(filePath: string): Promise<void> {
    if (!this.backend.diffFileUnified || !this.backend.parseDiffHunks) {
      this.activeWorkingHunks.set([]);
      return;
    }
    const rawDiff = await this.backend.diffFileUnified(this.repoPath(), filePath, false);
    const parsed = rawDiff.trim() ? await this.backend.parseDiffHunks(rawDiff) : [];
    this.activeWorkingHunks.set(parsed);
    this.selectedHunkLines.set({});
  }

  isHunkLineSelected(hunkIndex: number, lineIndex: number): boolean {
    return this.selectedHunkLines()[hunkIndex]?.has(lineIndex) ?? false;
  }

  selectedLineCountForHunk(hunkIndex: number): number {
    return this.selectedHunkLines()[hunkIndex]?.size ?? 0;
  }

  toggleHunkLineSelection(hunkIndex: number, lineIndex: number): void {
    this.selectedHunkLines.update((prev) => {
      const nextSet = new Set(prev[hunkIndex] ?? []);
      if (nextSet.has(lineIndex)) nextSet.delete(lineIndex);
      else nextSet.add(lineIndex);
      return { ...prev, [hunkIndex]: nextSet };
    });
  }

  async stageHunk(
    hunk: GitHunkPatchRequest,
    selectedOnly: boolean,
    hunkIndex?: number,
  ): Promise<void> {
    if (!this.backend.buildHunkPatch || !this.backend.stageHunkPatch) return;
    try {
      const indices =
        selectedOnly && hunkIndex !== undefined
          ? Array.from(this.selectedHunkLines()[hunkIndex] ?? [])
          : undefined;
      const patch = await this.backend.buildHunkPatch({
        ...hunk,
        selectedLineIndices: indices,
        reverse: false,
      });
      await this.backend.stageHunkPatch(this.repoPath(), patch);
      await this.reloadStatus();
      await this.reloadWorkingHunks(hunk.filePath);
      this.notify(
        selectedOnly ? 'Staged selected diff lines.' : `Staged hunk in ${hunk.filePath}.`,
        false,
      );
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to stage hunk', true);
    }
  }

  async unstageHunk(hunk: GitHunkPatchRequest): Promise<void> {
    if (!this.backend.buildHunkPatch || !this.backend.unstageHunkPatch) return;
    try {
      const patch = await this.backend.buildHunkPatch({ ...hunk, reverse: true });
      await this.backend.unstageHunkPatch(this.repoPath(), patch);
      await this.reloadStatus();
      await this.reloadWorkingHunks(hunk.filePath);
      this.notify(`Unstaged hunk in ${hunk.filePath}.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to unstage hunk', true);
    }
  }

  async revertHunk(hunk: GitHunkPatchRequest): Promise<void> {
    if (!this.backend.buildHunkPatch || !this.backend.revertHunkPatch) return;
    try {
      const patch = await this.backend.buildHunkPatch(hunk);
      await this.backend.revertHunkPatch(this.repoPath(), patch);
      await this.reloadStatus();
      await this.reloadWorkingHunks(hunk.filePath);
      this.notify(`Reverted hunk in ${hunk.filePath}.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to revert hunk', true);
    }
  }

  onWorkingCompareLeftChange(nextLeft: string): void {
    const cur = this.activeWorkingDiff();
    if (cur) this.activeWorkingDiff.set({ ...cur, leftContent: nextLeft });
  }

  onWorkingCompareRightChange(nextRight: string): void {
    const cur = this.activeWorkingDiff();
    if (cur) this.activeWorkingDiff.set({ ...cur, rightContent: nextRight });
  }

  resolveWorkingFileFullPath(relPath: string): string {
    const trimmed = relPath.trim();
    if (!trimmed) {
      return '';
    }
    if (trimmed.startsWith('/') || /^[A-Za-z]:[\\/]/.test(trimmed)) {
      return trimmed;
    }
    const base = this.repoPath()
      .trim()
      .replace(/[\\/]+$/, '');
    return base ? `${base}/${trimmed}` : trimmed;
  }

  onWorkingCompareSave(event: FileCompareSaveEvent): void {
    this.saveFileRequested.emit(event);
    const cur = this.activeWorkingDiff();
    if (cur) {
      void this.reloadStatus();
      if (this.workingPreviewMode() === 'hunks') {
        void this.reloadWorkingHunks(cur.path);
      }
    }
    this.notify(`Saved changes to ${event.path}.`, false);
  }

  applyConventionalTemplate(prefix: string): void {
    const current = this.commitMessage().trim();
    const stripped = current.replace(/^(feat|fix|refactor|docs|test|chore)(\([^)]*\))?:\s*/i, '');
    this.commitMessage.set(`${prefix}${stripped}`);
  }

  readonly aiBusy = signal<boolean>(false);
  readonly aiPanelMode = signal<'pr' | 'explain' | 'review' | null>(null);
  readonly aiBaseBranch = signal<string>('main');
  readonly aiExplainTarget = signal<string>('HEAD');
  readonly aiPrResult = signal<GitPrDescriptionResult | null>(null);
  readonly aiExplainResult = signal<GitExplainChangesResult | null>(null);
  readonly aiReviewResult = signal<GitBranchReviewResult | null>(null);

  async generateAiCommitMessage(): Promise<void> {
    if (!this.aiAvailable()) {
      this.notify(this.aiDisabledHint(), true);
      return;
    }
    this.aiBusy.set(true);
    try {
      if (this.backend.generateCommitMessageAi) {
        const result = await this.backend.generateCommitMessageAi(this.repoPath());
        this.commitMessage.set(result.message);
        const notes: string[] = [
          `style=${result.styleDetected}`,
          `${result.providerLabel}/${result.model}`,
        ];
        if (result.excludedFiles > 0) {
          notes.push(`${result.excludedFiles} ignored`);
        }
        if (result.redactedSecrets > 0) {
          notes.push(`${result.redactedSecrets} redacted`);
        }
        this.notify(`Generated AI commit message (${notes.join(', ')}).`, false);
      } else {
        const staged = this.status().files.filter((f) => f.staged);
        const suggestion = await this.backend.suggestCommitMessage(this.repoPath(), staged);
        this.commitMessage.set(suggestion);
        this.notify('Generated commit message from staged diff.', false);
      }
    } catch (err) {
      this.notify(this.formatAiError(err, 'AI commit message failed.'), true);
    } finally {
      this.aiBusy.set(false);
    }
  }

  async generateAiPrDescription(): Promise<void> {
    if (!this.aiAvailable()) {
      this.notify(this.aiDisabledHint(), true);
      return;
    }
    if (!this.backend.generatePrDescriptionAi) {
      this.notify('AI PR description backend is unavailable.', true);
      return;
    }
    this.aiPanelMode.set('pr');
    this.aiBusy.set(true);
    try {
      const base = this.aiBaseBranch().trim() || 'main';
      const result = await this.backend.generatePrDescriptionAi(
        this.repoPath(),
        base,
        this.status().branch ?? 'HEAD',
      );
      this.aiPrResult.set(result);
    } catch (err) {
      this.notify(this.formatAiError(err, 'AI PR description failed.'), true);
    } finally {
      this.aiBusy.set(false);
    }
  }

  async explainChangesWithAi(commitOrRange: string): Promise<void> {
    if (!this.aiAvailable()) {
      this.notify(this.aiDisabledHint(), true);
      return;
    }
    if (!this.backend.explainChangesAi) {
      this.notify('AI Explain Changes backend is unavailable.', true);
      return;
    }
    const target = commitOrRange.trim();
    if (!target) {
      return;
    }
    this.aiExplainTarget.set(target);
    this.aiPanelMode.set('explain');
    this.aiBusy.set(true);
    try {
      const result = await this.backend.explainChangesAi(this.repoPath(), target);
      this.aiExplainResult.set(result);
    } catch (err) {
      this.notify(this.formatAiError(err, 'AI explain changes failed.'), true);
    } finally {
      this.aiBusy.set(false);
    }
  }

  async runAiBranchReview(): Promise<void> {
    if (!this.aiAvailable()) {
      this.notify(this.aiDisabledHint(), true);
      return;
    }
    if (!this.backend.reviewBranchDiffAi) {
      this.notify('AI branch review backend is unavailable.', true);
      return;
    }
    this.aiPanelMode.set('review');
    this.aiBusy.set(true);
    try {
      const base = this.aiBaseBranch().trim() || 'main';
      const result = await this.backend.reviewBranchDiffAi(
        this.repoPath(),
        base,
        this.status().branch ?? 'HEAD',
      );
      this.aiReviewResult.set(result);
    } catch (err) {
      this.notify(this.formatAiError(err, 'AI branch review failed.'), true);
    } finally {
      this.aiBusy.set(false);
    }
  }

  private formatAiError(err: unknown, fallback: string): string {
    if (err instanceof Error && err.message) {
      return err.message;
    }
    if (typeof err === 'object' && err !== null && 'message' in err) {
      const msg = (err as { message?: unknown }).message;
      if (typeof msg === 'string' && msg.trim()) {
        return msg.trim();
      }
    }
    if (typeof err === 'string' && err.trim()) {
      return err.trim();
    }
    return fallback;
  }

  fixReviewFindingWithAgent(finding: GitBranchReviewFinding): void {
    this.fixReviewFindingWithAgentRequested.emit(finding);
  }

  reviewCommentsForFile(filePath: string | null | undefined): readonly DiffInlineReviewComment[] {
    const rev = this.aiReviewResult();
    if (!rev || !filePath) {
      return [];
    }
    const target = filePath.replace(/\\/g, '/').replace(/^\.\//, '');
    return rev.findings.filter((f) => {
      const fNorm = f.filePath.replace(/\\/g, '/').replace(/^\.\//, '');
      return fNorm === target || target.endsWith(`/${fNorm}`) || fNorm.endsWith(`/${target}`);
    });
  }

  onInlineDiffReviewFixWithAgent(comment: DiffInlineReviewComment): void {
    const match = this.aiReviewResult()?.findings.find((f) => f.id === comment.id);
    if (match) {
      this.fixReviewFindingWithAgent(match);
      return;
    }
    this.fixReviewFindingWithAgent({
      id: comment.id,
      filePath: comment.filePath,
      line: comment.line,
      category:
        comment.category === 'bug' ||
        comment.category === 'security' ||
        comment.category === 'performance' ||
        comment.category === 'maintainability' ||
        comment.category === 'missingTest'
          ? comment.category
          : 'bug',
      severity: comment.severity,
      title: comment.title,
      message: comment.message,
      suggestedFix: comment.suggestedFix ?? null,
    });
  }

  onAiBaseBranchInput(event: Event): void {
    this.aiBaseBranch.set((event.target as HTMLInputElement).value);
  }

  onAiExplainTargetInput(event: Event): void {
    this.aiExplainTarget.set((event.target as HTMLInputElement).value);
  }

  closeAiPanel(): void {
    this.aiPanelMode.set(null);
  }

  copyAiPrText(): void {
    const pr = this.aiPrResult();
    if (!pr || typeof navigator === 'undefined' || !navigator.clipboard) {
      return;
    }
    void navigator.clipboard.writeText(`${pr.title}\n\n${pr.description}`);
    this.notify('Copied PR title and description to clipboard.', false);
  }

  onCommitMessageInput(event: Event): void {
    this.commitMessage.set((event.target as HTMLTextAreaElement).value);
  }

  onAmendChange(event: Event): void {
    this.amendCommit.set((event.target as HTMLInputElement).checked);
  }

  async submitCommit(andPush: boolean): Promise<void> {
    const msg = this.commitMessage().trim();
    if (!msg) {
      return;
    }
    try {
      const hash = await this.backend.commit(
        this.repoPath(),
        msg,
        this.amendCommit(),
        this.signCommits(),
      );
      this.commitMessage.set('');
      this.amendCommit.set(false);
      this.activeWorkingDiff.set(null);

      let extra = '';
      if (andPush) {
        const pushResult = await this.backend.push(this.repoPath());
        extra = ` ${pushResult}`;
      }
      await this.loadRepositoryState(this.repoPath());
      await this.loadCommitLog(this.repoPath(), this.currentCommitFilter());
      this.notify(`Committed ${hash.slice(0, 7)}.${extra}`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Commit failed', true);
    }
  }

  // Worktrees handlers
  onWorktreePathInput(event: Event): void {
    this.newWorktreePath.set((event.target as HTMLInputElement).value);
  }

  onWorktreeBranchInput(event: Event): void {
    this.newWorktreeBranch.set((event.target as HTMLInputElement).value);
  }

  onWorktreeCreateBranchChange(event: Event): void {
    this.newWorktreeCreateBranch.set((event.target as HTMLInputElement).checked);
  }

  async addWorktree(): Promise<void> {
    const path = this.newWorktreePath().trim();
    const branch = this.newWorktreeBranch().trim();
    if (!path || !branch) {
      this.notify('Enter both worktree path and branch name.', true);
      return;
    }
    try {
      await this.backend.addWorktree(this.repoPath(), path, branch, this.newWorktreeCreateBranch());
      this.newWorktreePath.set('');
      this.newWorktreeBranch.set('');
      await this.loadRepositoryState(this.repoPath());
      this.notify(`Added worktree at '${path}' on '${branch}'.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to add worktree', true);
    }
  }

  async removeWorktree(worktreePath: string): Promise<void> {
    try {
      await this.backend.removeWorktree(this.repoPath(), worktreePath, false);
      await this.loadRepositoryState(this.repoPath());
      this.notify(`Removed worktree '${worktreePath}'.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to remove worktree', true);
    }
  }

  // Stash & Patch handlers
  onStashMessageInput(event: Event): void {
    this.stashMessage.set((event.target as HTMLInputElement).value);
  }

  onStashUntrackedChange(event: Event): void {
    this.stashIncludeUntracked.set((event.target as HTMLInputElement).checked);
  }

  async pushStash(): Promise<void> {
    try {
      await this.backend.stashPush(
        this.repoPath(),
        this.stashMessage().trim() || undefined,
        this.stashIncludeUntracked(),
      );
      this.stashMessage.set('');
      await this.loadRepositoryState(this.repoPath());
      this.notify('Working tree changes stashed.', false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to push stash', true);
    }
  }

  async popStash(index: number): Promise<void> {
    try {
      await this.backend.stashPop(this.repoPath(), index);
      await this.loadRepositoryState(this.repoPath());
      this.notify(`Popped stash@{${index}}.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to pop stash', true);
    }
  }

  async applyStash(index: number): Promise<void> {
    if (!this.backend.stashApply) return;
    try {
      await this.backend.stashApply(this.repoPath(), index);
      await this.loadRepositoryState(this.repoPath());
      this.notify(`Applied stash@{${index}}.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to apply stash', true);
    }
  }

  async dropStash(index: number): Promise<void> {
    if (!this.backend.stashDrop) return;
    try {
      await this.backend.stashDrop(this.repoPath(), index);
      await this.loadRepositoryState(this.repoPath());
      this.notify(`Dropped stash@{${index}}.`, false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to drop stash', true);
    }
  }

  async createWorkingTreePatch(): Promise<void> {
    try {
      const patch = await this.backend.createPatch(this.repoPath());
      this.generatedPatch.set(patch);
      this.notify('Generated patch from working tree.', false);
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to generate patch', true);
    }
  }

  clearPatch(): void {
    this.generatedPatch.set('');
  }

  // VCS Operations Popup handlers
  openVcsPopup(): void {
    this.vcsQuery.set('');
    this.vcsActiveIndex.set(0);
    this.vcsPopupOpen.set(true);
  }

  closeVcsPopup(): void {
    this.vcsPopupOpen.set(false);
  }

  onVcsQueryInput(event: Event): void {
    this.vcsQuery.set((event.target as HTMLInputElement).value);
    this.vcsActiveIndex.set(0);
  }

  onVcsPopupKeydown(event: KeyboardEvent): void {
    const ops = this.filteredVcsOperations();
    if (ops.length === 0) {
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      this.vcsActiveIndex.update((i) => (i + 1) % ops.length);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      this.vcsActiveIndex.update((i) => (i - 1 + ops.length) % ops.length);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const chosen = ops[Math.min(this.vcsActiveIndex(), ops.length - 1)];
      if (chosen) {
        this.executeVcsOperation(chosen);
      }
    }
  }

  executeVcsOperation(op: VcsOperationItem): void {
    this.closeVcsPopup();
    op.run();
  }

  private async loadRepositoryState(repo: string): Promise<void> {
    const trimmed = repo.trim();
    if (!trimmed) {
      this.resetRepositoryState();
      this.isGitRepo.set(false);
      this.nonGitReason.set('Open a folder with a Git repository to view commits and changes.');
      return;
    }
    const seq = ++this.repoLoadSeq;
    try {
      const [status, branches, worktrees, stashes] = await Promise.all([
        this.backend.getStatus(trimmed),
        this.backend.listBranchesAndTags(trimmed),
        this.backend.listWorktrees(trimmed),
        this.backend.stashList(trimmed),
      ]);
      if (seq !== this.repoLoadSeq || this.repoPath().trim() !== trimmed) {
        return;
      }
      this.isGitRepo.set(true);
      this.nonGitReason.set(null);
      this.status.set(status);
      this.statusChanged.emit(status);
      this.branches.set(branches);
      this.worktrees.set(worktrees);
      this.stashes.set(stashes);
    } catch (err) {
      if (seq !== this.repoLoadSeq) {
        return;
      }
      this.resetRepositoryState();
      this.isGitRepo.set(false);
      this.nonGitReason.set(err instanceof Error ? err.message : 'Folder is not a Git repository.');
    }
  }

  private async reloadStatus(): Promise<void> {
    const trimmed = this.repoPath().trim();
    if (!trimmed) {
      return;
    }
    try {
      const next = await this.backend.getStatus(trimmed);
      if (this.repoPath().trim() === trimmed) {
        this.status.set(next);
        this.statusChanged.emit(next);
      }
    } catch (err) {
      this.notify(err instanceof Error ? err.message : 'Failed to refresh Git status', true);
    }
  }

  private async loadCommitLog(repo: string, filter: CommitFilter): Promise<void> {
    const trimmed = repo.trim();
    if (!trimmed) {
      this.commitRows.set([]);
      this.selectedDetail.set(null);
      this.activeLogDiff.set(null);
      return;
    }
    const seq = ++this.logLoadSeq;
    try {
      const rows = await this.backend.logCommits(trimmed, filter);
      if (seq !== this.logLoadSeq || this.repoPath().trim() !== trimmed) {
        return;
      }
      this.commitRows.set(rows);
      if (!filter.author) {
        const nextAuthors = new Set<string>(this.knownAuthors());
        for (const r of rows) {
          nextAuthors.add(r.commit.author);
        }
        this.knownAuthors.set([...nextAuthors].sort((a, b) => a.localeCompare(b)));
      }
      if (rows.length > 0) {
        const current = this.selectedDetail();
        const stillPresent = current && rows.some((r) => r.commit.hash === current.commit.hash);
        if (!stillPresent) {
          await this.selectCommit(rows[0].commit.hash);
        }
      } else {
        this.selectedDetail.set(null);
        this.activeLogDiff.set(null);
      }
    } catch (err) {
      if (seq !== this.logLoadSeq) {
        return;
      }
      this.commitRows.set([]);
      this.selectedDetail.set(null);
      this.activeLogDiff.set(null);
      if (this.isGitRepo()) {
        this.notify(err instanceof Error ? err.message : 'Failed to load Git log', true);
      }
    }
  }

  private notify(message: string, isError: boolean): void {
    this.feedbackMessage.set(message);
    this.feedbackError.set(isError);
  }
}
