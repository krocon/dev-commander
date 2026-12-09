import { InjectionToken } from '@angular/core';
import { DcIconName, DcIconTone } from '@dev-commander/ui-kit';
import { AreaIdent, AreaModelIf, CellRendererIf, RendererCleanupFnType } from '@guiexpert/table';
import {
  BranchRef,
  BranchTreeNode,
  CommitGraphRow,
  FileStatusKind,
  GitBranchReviewFinding,
  GitStatusSummary,
  buildBranchTree,
} from './git-backend.api';
import type { DiffInlineReviewComment } from '@dev-commander/file-compare';
import type { GitBrowserComponent } from './git-browser.component';

export type GitBrowserHost = GitBrowserComponent;
export const GIT_BROWSER_HOST = new InjectionToken<GitBrowserHost>('GIT_BROWSER_HOST');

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

export interface FlatBranchTreeItem {
  readonly node: BranchTreeNode;
  readonly depth: number;
  readonly expanded: boolean;
}

export interface CommitGridRow {
  readonly graph: string;
  readonly subject: string;
  readonly author: string;
  readonly date: string;
  readonly shortHash: string;
  readonly graphRow: CommitGraphRow;
  readonly incomingLanes: ReadonlySet<number>;
  readonly isHead: boolean;
}

export interface ConfirmActionState {
  readonly title: string;
  readonly message: string;
  readonly confirmLabel: string;
  readonly run: () => Promise<void>;
}

export interface VcsOperationItem {
  readonly id: string;
  readonly icon: DcIconName;
  readonly label: string;
  readonly shortcut: string;
  readonly description: string;
  readonly run: () => void;
}

export const SVG_NS = 'http://www.w3.org/2000/svg';

export const LANE_COLORS: readonly string[] = [
  'var(--dc-accent)',
  'var(--dc-success)',
  'var(--term-ansi-5)',
  'var(--dc-warning)',
  'var(--term-ansi-6)',
  'var(--dc-danger)',
  'var(--term-ansi-4)',
  'var(--term-ansi-2)',
];

export const CONVENTIONAL_TEMPLATES: readonly {
  readonly prefix: string;
  readonly label: string;
}[] = [
  { prefix: 'feat: ', label: 'feat:' },
  { prefix: 'fix: ', label: 'fix:' },
  { prefix: 'refactor: ', label: 'refactor:' },
  { prefix: 'docs: ', label: 'docs:' },
  { prefix: 'test: ', label: 'test:' },
];

export function laneColor(index: number): string {
  return LANE_COLORS[index % LANE_COLORS.length] ?? 'var(--dc-accent)';
}

export function isCommitGridRow(value: unknown): value is CommitGridRow {
  return (
    typeof value === 'object' &&
    value !== null &&
    'graphRow' in value &&
    typeof (value as { graphRow?: unknown }).graphRow === 'object'
  );
}

export const GRAPH_LANE_STEP = 12;
export const GRAPH_PAD_X = 11;

/**
 * GuiExpert Table body cell renderer drawing the deterministic Metro branch graph using SVG
 * paths and theme CSS custom properties.
 */
export class MetroGraphCellRenderer implements CellRendererIf {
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
export class CommitSubjectCellRenderer implements CellRendererIf {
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

export function formatCompactTimestamp(iso: string): string {
  if (!iso) {
    return '';
  }
  return iso.replace('T', ' ').replace('Z', '').slice(0, 16);
}

export function statusBadgeLetter(status: FileStatusKind): string {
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

export function resolveBranchNodeIcon(node: BranchTreeNode, expanded: boolean): DcIconName {
  if (node.isFolder) {
    if (node.id === 'section:local') return 'git-branch';
    if (node.id === 'section:remote') return 'globe';
    if (node.id === 'section:tags') return 'tag';
    return expanded ? 'folder-open' : 'folder';
  }
  if (node.kind === 'tag') return 'tag';
  if (node.kind === 'remote') return 'globe';
  return 'git-branch';
}

export function resolveBranchNodeTone(node: BranchTreeNode): DcIconTone {
  if (node.isHead || node.id === 'section:local') return 'accent';
  if (node.kind === 'tag' || node.id === 'section:tags') return 'success';
  if (node.id === 'section:remote') return 'property';
  return 'muted';
}

export function resolveRefIcon(
  refName: string,
  tagNames: ReadonlySet<string>,
  remoteNames: ReadonlySet<string>,
): DcIconName {
  if (tagNames.has(refName) || refName.startsWith('tag:') || refName.startsWith('refs/tags/')) {
    return 'tag';
  }
  if (remoteNames.has(refName) || refName.startsWith('origin/') || refName.includes('/')) {
    return 'globe';
  }
  return 'git-branch';
}

export function buildVisibleBranchTree(
  branches: readonly BranchRef[],
  search: string,
  collapsed: ReadonlySet<string>,
): readonly FlatBranchTreeItem[] {
  const query = search.trim().toLowerCase();
  const filteredRefs = query
    ? branches.filter((b) => b.name.toLowerCase().includes(query))
    : branches;
  const tree = buildBranchTree(filteredRefs);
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
}

export function buildCommitGridRows(
  rows: readonly CommitGraphRow[],
  status: GitStatusSummary,
): readonly CommitGridRow[] {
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
}

export function computeGraphColumnWidthPx(rows: readonly CommitGraphRow[]): number {
  let maxLane = 0;
  for (const row of rows) {
    if (row.lane > maxLane) maxLane = row.lane;
    for (const active of row.activeLanes) {
      if (active > maxLane) maxLane = active;
    }
    for (const edge of row.edges) {
      if (edge.fromLane > maxLane) maxLane = edge.fromLane;
      if (edge.toLane > maxLane) maxLane = edge.toLane;
    }
  }
  return Math.min(180, Math.max(50, GRAPH_PAD_X * 2 + (maxLane + 1) * GRAPH_LANE_STEP + 4));
}

export function formatGitAiError(err: unknown, fallback: string): string {
  const raw = err instanceof Error ? err.message : String(err ?? '');
  const trimmed = raw.trim();
  if (!trimmed) return fallback;
  if (/restricted mode|not trusted|trust/i.test(trimmed)) {
    return 'Workspace is in Restricted Mode. Trust this folder to run AI Git actions.';
  }
  if (/missing api key|unauthorized|401|no .*provider|not configured/i.test(trimmed)) {
    return 'No AI provider is configured. Add an API key or CLI provider in Settings -> AI.';
  }
  return trimmed;
}

export function mapReviewCommentsForFile(
  findings: readonly GitBranchReviewFinding[],
  filePath: string | null | undefined,
): readonly DiffInlineReviewComment[] {
  const target = (filePath ?? '').replace(/\\/g, '/').trim();
  if (!target || findings.length === 0) return [];
  return findings
    .filter((f) => {
      const fPath = f.filePath.replace(/\\/g, '/').trim();
      return fPath === target || target.endsWith('/' + fPath) || fPath.endsWith('/' + target);
    })
    .map((f) => ({
      id: f.id,
      filePath: f.filePath,
      line: f.line,
      severity: f.severity,
      category: f.category,
      title: f.title,
      message: f.message,
      suggestedFix: f.suggestedFix,
    }));
}
