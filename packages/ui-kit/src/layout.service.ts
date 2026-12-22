import {
  DOCUMENT,
  Injectable,
  InjectionToken,
  computed,
  effect,
  inject,
  signal,
} from '@angular/core';

const LAYOUT_STORAGE_KEY = 'dev-commander.workspace-layout.v1';

export type SplitDirection = 'horizontal' | 'vertical';

export interface SplitLeafNode {
  readonly kind: 'leaf';
  readonly id: string;
  readonly tabs: readonly string[];
  readonly activeTabId: string | null;
}

export interface SplitBranchNode {
  readonly kind: 'split';
  readonly id: string;
  readonly direction: SplitDirection;
  readonly ratio: number;
  readonly first: SplitPaneNode;
  readonly second: SplitPaneNode;
}

export type SplitPaneNode = SplitLeafNode | SplitBranchNode;

export interface SideDockState {
  readonly open: boolean;
  readonly sizePx: number;
  readonly primaryToolId: string;
  readonly secondaryToolId: string | null;
  readonly splitRatio: number;
}

export interface BottomDockState {
  readonly open: boolean;
  readonly heightPx: number;
  readonly activeToolId: string;
}

const LEGACY_DEFAULT_PINNED_LEFT_TOOLS: readonly string[] = [
  'project',
  'structure',
  'npm',
  'docker',
  'tests',
  'bookmarks',
];

export const DEFAULT_PINNED_LEFT_TOOLS: readonly string[] = [
  'project',
  'commit',
  'structure',
  'npm',
  'docker',
  'tests',
  'bookmarks',
];

export type SideToolPlacement = 'top' | 'bottom';

/**
 * Left tool windows that dock into the lower half of the left dock by default
 * (WebStorm-style: Project on top, npm / Structure below).
 */
export const DEFAULT_BOTTOM_LEFT_TOOLS: readonly string[] = ['npm', 'structure'];

/**
 * Per-project editor tabs and expanded directory state restored when switching
 * back to or reopening a project. Mirrors `ProjectSession` in `crates/dc-core/src/layout.rs`.
 */
export interface ProjectSession {
  /** Paths of the files open in editor tabs for this project, in tab order. */
  readonly openFiles: readonly string[];
  readonly activeFile: string | null;
  /** Expanded directories of this project's tree. */
  readonly expandedPaths: readonly string[];
}

export const DEFAULT_PROJECT_SESSION: ProjectSession = {
  openFiles: [],
  activeFile: null,
  expandedPaths: [],
};

const MAX_STORED_PROJECT_SESSIONS = 30;

/**
 * Normalizes a project root path into a stable lookup key for per-project sessions.
 */
export function normalizeSessionProjectRoot(rootPath: string): string {
  const trimmed = rootPath.trim().replace(/\\/g, '/').replace(/\/+$/, '');
  if (!trimmed) {
    return rootPath.trim().startsWith('/') ? '/' : '';
  }
  return /^[a-zA-Z]:$/.test(trimmed) || /^[a-zA-Z]:\//.test(trimmed)
    ? trimmed.toLowerCase()
    : trimmed;
}

export type MarkdownViewMode = 'source' | 'split' | 'preview';

/**
 * Workbench state of the last session that is restored on the next start.
 * Mirrors `WorkbenchSession` in `crates/dc-core/src/layout.rs`.
 */
export interface WorkbenchSession {
  /** Paths of the files open in editor tabs, in tab order. */
  readonly openFiles: readonly string[];
  readonly activeFile: string | null;
  readonly minimapEnabled: boolean;
  /** Remembered Markdown editor view mode (source / split / preview). */
  readonly markdownViewMode?: MarkdownViewMode;
  /** Expanded directories of the project tree. */
  readonly expandedPaths: readonly string[];
  /** Saved tabs and expanded directories keyed by normalized project root path. */
  readonly projectSessions?: Readonly<Record<string, ProjectSession>>;
}

export const DEFAULT_WORKBENCH_SESSION: WorkbenchSession = {
  openFiles: [],
  activeFile: null,
  minimapEnabled: true,
  markdownViewMode: 'split',
  expandedPaths: [],
};

export interface WorkspaceLayout {
  readonly leftDock: SideDockState;
  readonly rightDock: SideDockState;
  readonly bottomDock: BottomDockState;
  readonly editorTree: SplitPaneNode;
  readonly activePaneId: string;
  readonly pinnedLeftTools?: readonly string[];
  readonly leftToolPlacement?: Readonly<Record<string, SideToolPlacement>>;
  readonly session?: WorkbenchSession;
}

export interface LayoutPersistenceAdapter {
  load(): Promise<WorkspaceLayout | null>;
  save(layout: WorkspaceLayout): Promise<void>;
}

export const LAYOUT_PERSISTENCE = new InjectionToken<LayoutPersistenceAdapter>(
  'DC_LAYOUT_PERSISTENCE',
);

export const DEFAULT_WORKSPACE_LAYOUT: WorkspaceLayout = {
  leftDock: {
    open: true,
    sizePx: 260,
    primaryToolId: 'project',
    secondaryToolId: null,
    splitRatio: 0.58,
  },
  rightDock: {
    open: false,
    sizePx: 300,
    primaryToolId: 'ai',
    secondaryToolId: null,
    splitRatio: 0.55,
  },
  bottomDock: {
    open: true,
    heightPx: 230,
    activeToolId: 'git',
  },
  editorTree: {
    kind: 'leaf',
    id: 'pane-main',
    tabs: ['package.json', 'Cargo.toml', 'app.ts', 'query.sql'],
    activeTabId: 'package.json',
  },
  activePaneId: 'pane-main',
  pinnedLeftTools: DEFAULT_PINNED_LEFT_TOOLS,
};

let paneSequence = 1;

@Injectable({ providedIn: 'root' })
export class LayoutService {
  private readonly document = inject(DOCUMENT);
  private readonly persistence = inject(LAYOUT_PERSISTENCE, { optional: true });

  private readonly state = signal<WorkspaceLayout>(this.loadLocal());

  readonly layout = computed(() => this.state());
  readonly leftDock = computed(() => this.state().leftDock);
  readonly rightDock = computed(() => this.state().rightDock);
  readonly bottomDock = computed(() => this.state().bottomDock);
  readonly editorTree = computed(() => this.state().editorTree);
  readonly activePaneId = computed(() => this.state().activePaneId);
  readonly pinnedLeftTools = computed<readonly string[]>(() => {
    const raw = this.state().pinnedLeftTools;
    return raw && raw.length > 0 ? raw : DEFAULT_PINNED_LEFT_TOOLS;
  });

  readonly session = computed<WorkbenchSession>(() => sanitizeSession(this.state().session));

  private readonly hydrated = signal(false);

  /**
   * Resolves once the layout stored by the desktop backend has been applied.
   * Anything that restores state from the layout has to wait for it.
   */
  readonly whenHydrated: Promise<void>;

  constructor() {
    this.whenHydrated = this.hydrateFromPersistence().finally(() => this.hydrated.set(true));

    effect(() => {
      const current = this.state();
      this.saveLocal(current);
      // Never write before the stored layout is loaded: the first save would
      // otherwise race the load and could replace the last session with defaults.
      if (this.persistence && this.hydrated()) {
        void this.persistence.save(current).catch(() => {
          // The local copy stays authoritative until the backend is reachable again.
        });
      }
    });
  }

  /** Records session state (open files, editor toggles, ...) for the next start. */
  updateSession(patch: Partial<WorkbenchSession>): void {
    this.state.update((prev) => {
      const current = sanitizeSession(prev.session);
      const next = sanitizeSession({ ...current, ...patch });
      return sessionsEqual(current, next) && prev.session ? prev : { ...prev, session: next };
    });
  }

  /** Returns the persisted tab/tree session for `projectRoot`, or `null` if none exists yet. */
  projectSession(projectRoot: string): ProjectSession | null {
    const key = normalizeSessionProjectRoot(projectRoot);
    if (!key) {
      return null;
    }
    const stored = this.session().projectSessions?.[key];
    return stored ?? null;
  }

  /** Records tab/tree session state scoped to a single project root. */
  updateProjectSession(projectRoot: string, patch: Partial<ProjectSession>): void {
    const key = normalizeSessionProjectRoot(projectRoot);
    if (!key) {
      return;
    }
    this.state.update((prev) => {
      const current = sanitizeSession(prev.session);
      const existingMap = current.projectSessions ?? {};
      const existingEntry = existingMap[key] ?? DEFAULT_PROJECT_SESSION;
      const nextEntry = sanitizeProjectSession({ ...existingEntry, ...patch });
      if (existingMap[key] && projectSessionsEqual(existingEntry, nextEntry)) {
        return prev;
      }
      const nextMap: Record<string, ProjectSession> = {};
      for (const [k, v] of Object.entries(existingMap)) {
        if (k !== key) {
          nextMap[k] = v;
        }
      }
      nextMap[key] = nextEntry;
      const keys = Object.keys(nextMap);
      if (keys.length > MAX_STORED_PROJECT_SESSIONS) {
        for (const staleKey of keys.slice(0, keys.length - MAX_STORED_PROJECT_SESSIONS)) {
          delete nextMap[staleKey];
        }
      }
      const nextSession = sanitizeSession({ ...current, projectSessions: nextMap });
      return { ...prev, session: nextSession };
    });
  }

  toggleSideDock(side: 'left' | 'right', toolId?: string): void {
    this.state.update((prev) => {
      const dock = sanitizeSideDock(side === 'left' ? prev.leftDock : prev.rightDock);
      let nextDock: SideDockState;
      if (!toolId) {
        nextDock = { ...dock, open: !dock.open };
      } else if (dock.open && dock.primaryToolId === toolId) {
        if (dock.secondaryToolId !== null) {
          nextDock = {
            ...dock,
            open: true,
            primaryToolId: dock.secondaryToolId,
            secondaryToolId: null,
          };
        } else {
          nextDock = { ...dock, open: false };
        }
      } else if (dock.open && dock.secondaryToolId === toolId) {
        nextDock = { ...dock, open: true, secondaryToolId: null };
      } else {
        nextDock = {
          ...dock,
          open: true,
          primaryToolId: toolId,
          secondaryToolId: dock.secondaryToolId === toolId ? null : dock.secondaryToolId,
        };
      }
      const clean = sanitizeSideDock(nextDock);
      return side === 'left' ? { ...prev, leftDock: clean } : { ...prev, rightDock: clean };
    });
  }

  activateSideTool(side: 'left' | 'right', toolId: string): void {
    this.state.update((prev) => {
      const dock = sanitizeSideDock(side === 'left' ? prev.leftDock : prev.rightDock);
      if (dock.open && (dock.primaryToolId === toolId || dock.secondaryToolId === toolId)) {
        return prev;
      }
      const nextDock = sanitizeSideDock({
        ...dock,
        open: true,
        primaryToolId: toolId,
        secondaryToolId: dock.secondaryToolId === toolId ? null : dock.secondaryToolId,
      });
      return side === 'left' ? { ...prev, leftDock: nextDock } : { ...prev, rightDock: nextDock };
    });
  }

  setSideSecondaryTool(side: 'left' | 'right', toolId: string | null): void {
    this.state.update((prev) => {
      const dock = sanitizeSideDock(side === 'left' ? prev.leftDock : prev.rightDock);
      if (toolId === null) {
        const nextDock = { ...dock, secondaryToolId: null };
        return side === 'left' ? { ...prev, leftDock: nextDock } : { ...prev, rightDock: nextDock };
      }
      if (dock.primaryToolId === toolId) {
        const nextDock = sanitizeSideDock({
          ...dock,
          open: true,
          secondaryToolId: dock.secondaryToolId === toolId ? null : dock.secondaryToolId,
        });
        return side === 'left' ? { ...prev, leftDock: nextDock } : { ...prev, rightDock: nextDock };
      }
      const nextDock = sanitizeSideDock({
        ...dock,
        open: true,
        secondaryToolId: dock.secondaryToolId === toolId ? null : toolId,
      });
      return side === 'left' ? { ...prev, leftDock: nextDock } : { ...prev, rightDock: nextDock };
    });
  }

  leftToolPlacement(toolId: string): SideToolPlacement {
    return resolveLeftToolPlacement(this.state().leftToolPlacement, toolId);
  }

  /**
   * Stripe click for a left tool window. Each tool has a fixed slot (top or bottom);
   * opening it only replaces the tool in its own slot, so e.g. pnpm docks below Project.
   * Clicking a visible tool closes just that tool.
   */
  toggleLeftTool(toolId: string): void {
    this.state.update((prev) => {
      const dock = sanitizeSideDock(prev.leftDock);
      let nextDock: SideDockState;
      if (dock.open && dock.primaryToolId === toolId) {
        nextDock =
          dock.secondaryToolId !== null
            ? { ...dock, primaryToolId: dock.secondaryToolId, secondaryToolId: null }
            : { ...dock, open: false };
      } else if (dock.open && dock.secondaryToolId === toolId) {
        nextDock = { ...dock, secondaryToolId: null };
      } else {
        nextDock = placeLeftTool(dock, toolId, prev.leftToolPlacement);
      }
      return { ...prev, leftDock: sanitizeSideDock(nextDock) };
    });
  }

  /** Reveals a left tool in its slot without ever toggling it off. */
  activateLeftTool(toolId: string): void {
    this.state.update((prev) => {
      const dock = sanitizeSideDock(prev.leftDock);
      if (dock.open && (dock.primaryToolId === toolId || dock.secondaryToolId === toolId)) {
        return prev;
      }
      const nextDock = sanitizeSideDock(placeLeftTool(dock, toolId, prev.leftToolPlacement));
      return { ...prev, leftDock: nextDock };
    });
  }

  setLeftToolPlacement(toolId: string, placement: SideToolPlacement): void {
    this.state.update((prev) => {
      const leftToolPlacement = { ...(prev.leftToolPlacement ?? {}), [toolId]: placement };
      const dock = sanitizeSideDock(prev.leftDock);
      const inWrongSlot =
        dock.secondaryToolId !== null &&
        ((placement === 'bottom' && dock.primaryToolId === toolId) ||
          (placement === 'top' && dock.secondaryToolId === toolId));
      const leftDock = inWrongSlot
        ? {
            ...dock,
            primaryToolId: dock.secondaryToolId as string,
            secondaryToolId: dock.primaryToolId,
          }
        : dock;
      return { ...prev, leftToolPlacement, leftDock };
    });
  }

  resizeSideDock(side: 'left' | 'right', sizePx: number): void {
    const clamped = Math.min(800, Math.max(160, Math.round(sizePx)));
    this.state.update((prev) =>
      side === 'left'
        ? { ...prev, leftDock: { ...prev.leftDock, sizePx: clamped } }
        : { ...prev, rightDock: { ...prev.rightDock, sizePx: clamped } },
    );
  }

  setSideSplitRatio(side: 'left' | 'right', ratio: number): void {
    const clamped = Math.min(0.85, Math.max(0.15, Number(ratio.toFixed(3))));
    this.state.update((prev) =>
      side === 'left'
        ? { ...prev, leftDock: { ...prev.leftDock, splitRatio: clamped } }
        : { ...prev, rightDock: { ...prev.rightDock, splitRatio: clamped } },
    );
  }

  toggleBottomDock(toolId?: string): void {
    this.state.update((prev) => {
      const dock = prev.bottomDock;
      if (!toolId) {
        return { ...prev, bottomDock: { ...dock, open: !dock.open } };
      }
      if (dock.open && dock.activeToolId === toolId) {
        return { ...prev, bottomDock: { ...dock, open: false } };
      }
      return { ...prev, bottomDock: { ...dock, open: true, activeToolId: toolId } };
    });
  }

  setBottomDockOpen(open: boolean): void {
    this.state.update((prev) =>
      prev.bottomDock.open === open ? prev : { ...prev, bottomDock: { ...prev.bottomDock, open } },
    );
  }

  activateBottomTool(toolId: string): void {
    this.state.update((prev) => ({
      ...prev,
      bottomDock: { ...prev.bottomDock, open: true, activeToolId: toolId },
    }));
  }

  resizeBottomDock(heightPx: number): void {
    const clamped = Math.min(900, Math.max(120, Math.round(heightPx)));
    this.state.update((prev) => ({
      ...prev,
      bottomDock: { ...prev.bottomDock, heightPx: clamped },
    }));
  }

  splitPane(paneId: string, direction: SplitDirection): string {
    const seq = paneSequence++;
    const splitId = `split-${seq}`;
    const newLeafId = `pane-${seq + 1}`;
    this.state.update((prev) => ({
      ...prev,
      editorTree: splitTreeNode(prev.editorTree, paneId, splitId, newLeafId, direction),
      activePaneId: newLeafId,
    }));
    return newLeafId;
  }

  closePane(paneId: string): void {
    this.state.update((prev) => {
      const nextTree = closeTreeNode(prev.editorTree, paneId);
      if (!nextTree) {
        return prev;
      }
      const nextActive = firstLeafId(nextTree);
      return {
        ...prev,
        editorTree: nextTree,
        activePaneId: prev.activePaneId === paneId ? nextActive : prev.activePaneId,
      };
    });
  }

  updateSplitRatio(splitId: string, ratio: number): void {
    const clamped = Math.min(0.85, Math.max(0.15, ratio));
    this.state.update((prev) => ({
      ...prev,
      editorTree: updateRatioNode(prev.editorTree, splitId, clamped),
    }));
  }

  setActivePane(paneId: string): void {
    this.state.update((prev) => ({ ...prev, activePaneId: paneId }));
  }

  openTabInPane(paneId: string, tabId: string): void {
    this.state.update((prev) => ({
      ...prev,
      activePaneId: paneId,
      editorTree: updateLeafNode(prev.editorTree, paneId, (leaf) => ({
        ...leaf,
        tabs: leaf.tabs.includes(tabId) ? leaf.tabs : [...leaf.tabs, tabId],
        activeTabId: tabId,
      })),
    }));
  }

  isLeftToolPinned(toolId: string): boolean {
    return this.pinnedLeftTools().includes(toolId);
  }

  togglePinLeftTool(toolId: string): void {
    this.state.update((prev) => {
      const current =
        prev.pinnedLeftTools && prev.pinnedLeftTools.length > 0
          ? [...prev.pinnedLeftTools]
          : [...DEFAULT_PINNED_LEFT_TOOLS];
      const idx = current.indexOf(toolId);
      if (idx >= 0) {
        if (current.length <= 1) {
          return prev;
        }
        current.splice(idx, 1);
      } else {
        current.push(toolId);
      }
      return { ...prev, pinnedLeftTools: current };
    });
  }

  resetLayout(): void {
    // Resetting the layout must not forget which files are open.
    this.state.update((prev) => ({ ...DEFAULT_WORKSPACE_LAYOUT, session: prev.session }));
  }

  private async hydrateFromPersistence(): Promise<void> {
    if (!this.persistence) {
      return;
    }
    try {
      const remote = await this.persistence.load();
      if (remote) {
        // Keys the backend file does not hold yet (written by an older version)
        // keep the locally stored value instead of being dropped.
        this.state.update((local) => sanitizeWorkspaceLayout(mergeStoredLayout(local, remote)));
      }
    } catch {
      // Keep local layout when backend is unavailable.
    }
  }

  private loadLocal(): WorkspaceLayout {
    try {
      const raw = this.document.defaultView?.localStorage?.getItem(LAYOUT_STORAGE_KEY);
      if (!raw) {
        return DEFAULT_WORKSPACE_LAYOUT;
      }
      return sanitizeWorkspaceLayout({
        ...DEFAULT_WORKSPACE_LAYOUT,
        ...(JSON.parse(raw) as Partial<WorkspaceLayout>),
      });
    } catch {
      return DEFAULT_WORKSPACE_LAYOUT;
    }
  }

  private saveLocal(layout: WorkspaceLayout): void {
    try {
      this.document.defaultView?.localStorage?.setItem(LAYOUT_STORAGE_KEY, JSON.stringify(layout));
    } catch {
      // Ignore storage failures in headless environments.
    }
  }
}

function splitTreeNode(
  node: SplitPaneNode,
  targetPaneId: string,
  splitId: string,
  newLeafId: string,
  direction: SplitDirection,
): SplitPaneNode {
  if (node.kind === 'leaf') {
    if (node.id !== targetPaneId) {
      return node;
    }
    const duplicatedTabs = node.activeTabId ? [node.activeTabId] : [];
    return {
      kind: 'split',
      id: splitId,
      direction,
      ratio: 0.5,
      first: node,
      second: {
        kind: 'leaf',
        id: newLeafId,
        tabs: duplicatedTabs,
        activeTabId: node.activeTabId,
      },
    };
  }
  return {
    ...node,
    first: splitTreeNode(node.first, targetPaneId, splitId, newLeafId, direction),
    second: splitTreeNode(node.second, targetPaneId, splitId, newLeafId, direction),
  };
}

function closeTreeNode(node: SplitPaneNode, targetPaneId: string): SplitPaneNode | null {
  if (node.kind === 'leaf') {
    return node.id === targetPaneId ? null : node;
  }
  const nextFirst = closeTreeNode(node.first, targetPaneId);
  const nextSecond = closeTreeNode(node.second, targetPaneId);
  if (nextFirst && nextSecond) {
    return { ...node, first: nextFirst, second: nextSecond };
  }
  return nextFirst ?? nextSecond;
}

function updateRatioNode(node: SplitPaneNode, splitId: string, ratio: number): SplitPaneNode {
  if (node.kind === 'leaf') {
    return node;
  }
  if (node.id === splitId) {
    return { ...node, ratio };
  }
  return {
    ...node,
    first: updateRatioNode(node.first, splitId, ratio),
    second: updateRatioNode(node.second, splitId, ratio),
  };
}

function updateLeafNode(
  node: SplitPaneNode,
  paneId: string,
  updater: (leaf: SplitLeafNode) => SplitLeafNode,
): SplitPaneNode {
  if (node.kind === 'leaf') {
    return node.id === paneId ? updater(node) : node;
  }
  return {
    ...node,
    first: updateLeafNode(node.first, paneId, updater),
    second: updateLeafNode(node.second, paneId, updater),
  };
}

function firstLeafId(node: SplitPaneNode): string {
  return node.kind === 'leaf' ? node.id : firstLeafId(node.first);
}

function resolveLeftToolPlacement(
  placements: Readonly<Record<string, SideToolPlacement>> | undefined,
  toolId: string,
): SideToolPlacement {
  const stored = placements?.[toolId];
  if (stored === 'top' || stored === 'bottom') {
    return stored;
  }
  return DEFAULT_BOTTOM_LEFT_TOOLS.includes(toolId) ? 'bottom' : 'top';
}

/** Opens `toolId` in its slot, keeping the tool that occupies the other slot. */
function placeLeftTool(
  dock: SideDockState,
  toolId: string,
  placements: Readonly<Record<string, SideToolPlacement>> | undefined,
): SideDockState {
  if (!dock.open) {
    return { ...dock, open: true, primaryToolId: toolId, secondaryToolId: null };
  }
  let top: string | null;
  let bottom: string | null;
  if (dock.secondaryToolId !== null) {
    top = dock.primaryToolId;
    bottom = dock.secondaryToolId;
  } else if (resolveLeftToolPlacement(placements, dock.primaryToolId) === 'bottom') {
    top = null;
    bottom = dock.primaryToolId;
  } else {
    top = dock.primaryToolId;
    bottom = null;
  }
  if (resolveLeftToolPlacement(placements, toolId) === 'bottom') {
    bottom = toolId;
  } else {
    top = toolId;
  }
  return top !== null && bottom !== null
    ? { ...dock, open: true, primaryToolId: top, secondaryToolId: bottom }
    : { ...dock, open: true, primaryToolId: (top ?? bottom) as string, secondaryToolId: null };
}

function sanitizeSideDock(dock: SideDockState): SideDockState {
  const sizePx = Number.isFinite(dock.sizePx)
    ? Math.min(800, Math.max(160, Math.round(dock.sizePx)))
    : 260;
  const splitRatio = Number.isFinite(dock.splitRatio)
    ? Math.min(0.85, Math.max(0.15, Number(dock.splitRatio.toFixed(3))))
    : 0.58;
  const secondaryToolId =
    dock.secondaryToolId && dock.secondaryToolId !== dock.primaryToolId
      ? dock.secondaryToolId
      : null;
  if (
    dock.sizePx === sizePx &&
    dock.splitRatio === splitRatio &&
    dock.secondaryToolId === secondaryToolId
  ) {
    return dock;
  }
  return {
    ...dock,
    sizePx,
    splitRatio,
    secondaryToolId,
  };
}

function mergeStoredLayout(local: WorkspaceLayout, remote: WorkspaceLayout): WorkspaceLayout {
  const mergedSession =
    remote.session && local.session?.projectSessions && !remote.session.projectSessions
      ? { ...remote.session, projectSessions: local.session.projectSessions }
      : (remote.session ?? local.session);
  return {
    ...local,
    ...remote,
    pinnedLeftTools: remote.pinnedLeftTools ?? local.pinnedLeftTools,
    leftToolPlacement: remote.leftToolPlacement ?? local.leftToolPlacement,
    session: mergedSession,
  };
}

function sanitizeStringList(value: unknown): readonly string[] {
  if (!Array.isArray(value)) {
    return [];
  }
  const seen = new Set<string>();
  for (const item of value) {
    if (typeof item === 'string' && item.length > 0) {
      seen.add(item);
    }
  }
  return [...seen];
}

function sanitizeProjectSession(
  session: Partial<ProjectSession> | null | undefined,
): ProjectSession {
  if (!session || typeof session !== 'object') {
    return DEFAULT_PROJECT_SESSION;
  }
  const openFiles = sanitizeStringList(session.openFiles);
  const activeFile =
    typeof session.activeFile === 'string' && openFiles.includes(session.activeFile)
      ? session.activeFile
      : null;
  return {
    openFiles,
    activeFile,
    expandedPaths: sanitizeStringList(session.expandedPaths),
  };
}

function sanitizeProjectSessionsMap(
  raw: unknown,
): Readonly<Record<string, ProjectSession>> | undefined {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) {
    return undefined;
  }
  const result: Record<string, ProjectSession> = {};
  let count = 0;
  for (const [rawKey, value] of Object.entries(raw as Record<string, unknown>)) {
    const key = normalizeSessionProjectRoot(rawKey);
    if (!key || !value || typeof value !== 'object') {
      continue;
    }
    result[key] = sanitizeProjectSession(value as Partial<ProjectSession>);
    count += 1;
  }
  return count > 0 ? result : undefined;
}

function sanitizeMarkdownViewMode(raw: unknown): MarkdownViewMode {
  return raw === 'source' || raw === 'split' || raw === 'preview' ? raw : 'split';
}

function sanitizeSession(session: Partial<WorkbenchSession> | null | undefined): WorkbenchSession {
  if (!session || typeof session !== 'object') {
    return DEFAULT_WORKBENCH_SESSION;
  }
  const openFiles = sanitizeStringList(session.openFiles);
  const activeFile =
    typeof session.activeFile === 'string' && openFiles.includes(session.activeFile)
      ? session.activeFile
      : null;
  const projectSessions = sanitizeProjectSessionsMap(session.projectSessions);
  const base: WorkbenchSession = {
    openFiles,
    activeFile,
    minimapEnabled:
      typeof session.minimapEnabled === 'boolean'
        ? session.minimapEnabled
        : DEFAULT_WORKBENCH_SESSION.minimapEnabled,
    markdownViewMode: sanitizeMarkdownViewMode(session.markdownViewMode),
    expandedPaths: sanitizeStringList(session.expandedPaths),
  };
  return projectSessions ? { ...base, projectSessions } : base;
}

function sameList(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((item, i) => item === b[i]);
}

function projectSessionsEqual(a: ProjectSession, b: ProjectSession): boolean {
  return (
    a.activeFile === b.activeFile &&
    sameList(a.openFiles, b.openFiles) &&
    sameList(a.expandedPaths, b.expandedPaths)
  );
}

function projectSessionsMapsEqual(
  a: Readonly<Record<string, ProjectSession>> | undefined,
  b: Readonly<Record<string, ProjectSession>> | undefined,
): boolean {
  if (a === b) {
    return true;
  }
  if (!a || !b) {
    return false;
  }
  const aKeys = Object.keys(a);
  const bKeys = Object.keys(b);
  if (aKeys.length !== bKeys.length) {
    return false;
  }
  return aKeys.every((k) => Boolean(b[k]) && projectSessionsEqual(a[k], b[k]));
}

function sessionsEqual(a: WorkbenchSession, b: WorkbenchSession): boolean {
  return (
    a.activeFile === b.activeFile &&
    a.minimapEnabled === b.minimapEnabled &&
    (a.markdownViewMode ?? 'split') === (b.markdownViewMode ?? 'split') &&
    sameList(a.openFiles, b.openFiles) &&
    sameList(a.expandedPaths, b.expandedPaths) &&
    projectSessionsMapsEqual(a.projectSessions, b.projectSessions)
  );
}

function sanitizeWorkspaceLayout(layout: WorkspaceLayout): WorkspaceLayout {
  const pinnedLeftTools =
    layout.pinnedLeftTools && sameList(layout.pinnedLeftTools, LEGACY_DEFAULT_PINNED_LEFT_TOOLS)
      ? DEFAULT_PINNED_LEFT_TOOLS
      : layout.pinnedLeftTools;
  return {
    ...layout,
    pinnedLeftTools,
    leftDock: sanitizeSideDock({ ...DEFAULT_WORKSPACE_LAYOUT.leftDock, ...layout.leftDock }),
    rightDock: sanitizeSideDock({ ...DEFAULT_WORKSPACE_LAYOUT.rightDock, ...layout.rightDock }),
  };
}
