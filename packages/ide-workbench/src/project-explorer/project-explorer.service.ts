import { Injectable, computed, inject, signal } from '@angular/core';
import { isRasterImagePath, isUnsupportedBinaryPath } from '@dev-commander/super-editor/core';
import { createLazyBackendProxy } from '@dev-commander/ui-kit';
import { SettingsStoreService } from '../settings/settings-store.service';
import { GitStatusLookup, GitWorkingTreeStore } from './project-explorer-git-index';
import { ExplorerFsRefresher } from './project-explorer-fs-refresh';
import {
  DeleteResult,
  DirectoryMark,
  FileBadgeDescriptor,
  FileKind,
  FlatTreeRow,
  FsChangeEvent,
  GitFileStatus,
  HistorySnapshot,
  ProjectMetadata,
  ProjectTreeNode,
  WORKSPACE_BACKEND_API,
  WorkspaceBackendApi,
  WorkspaceState,
  GitPathContext,
  GitRepoFacts,
  GitWorkingTreeEntry,
} from './project-explorer.models';

const README_NAME_PRIORITY: readonly string[] = [
  'readme.md',
  'readme.mdx',
  'readme.markdown',
  'readme.txt',
  'readme.rst',
  'readme.adoc',
  'readme',
];

const PREFERRED_ROOT_FILE_NAMES: readonly string[] = [
  'package.json',
  'cargo.toml',
  'pyproject.toml',
  'go.mod',
  'pom.xml',
  'build.gradle.kts',
  'build.gradle',
  'composer.json',
  'gemfile',
  'cmakelists.txt',
  'makefile',
  'index.html',
  'index.ts',
  'index.tsx',
  'index.js',
  'main.ts',
  'main.tsx',
  'main.rs',
  'main.py',
  'main.go',
  'app.ts',
  'app.tsx',
  'app.js',
  'agents.md',
  'claude.md',
  'gemini.md',
  'contributing.md',
  'changelog.md',
  'license.md',
  'license',
];

const LOCKFILE_OR_NOISE_NAMES = new Set<string>([
  '.ds_store',
  'thumbs.db',
  'package-lock.json',
  'pnpm-lock.yaml',
  'yarn.lock',
  'cargo.lock',
  'bun.lockb',
  'bun.lock',
  'composer.lock',
  'poetry.lock',
  'gemfile.lock',
  'flake.lock',
  'go.sum',
]);

/**
 * Ranks files in a project root directory by suitability as the default file to display
 * when a project is open with zero editor tabs:
 * 1. README files (`README.md`, `readme.md`, `README.txt`, ...)
 * 2. Common project manifests / entry points / overview docs (`package.json`, `Cargo.toml`, ...)
 * 3. Other visible non-lockfile text/code files in the root
 * 4. Remaining non-binary text files in the root (e.g. dotfiles if nothing else exists)
 *
 * Excludes directories, unsupported binary files, raster images, and OS metadata noise.
 */
export function rankDefaultRootFiles(
  entries: readonly ProjectTreeNode[],
): readonly ProjectTreeNode[] {
  const candidates = entries.filter((node) => {
    if (node.isDir) {
      return false;
    }
    const lower = node.name.toLowerCase();
    if (lower === '.ds_store' || lower === 'thumbs.db') {
      return false;
    }
    if (
      node.fileKind === 'binary' ||
      isUnsupportedBinaryPath(node.path) ||
      isRasterImagePath(node.path)
    ) {
      return false;
    }
    return true;
  });

  const scoreOf = (node: ProjectTreeNode): number => {
    const lower = node.name.toLowerCase();
    const readmeIdx = README_NAME_PRIORITY.indexOf(lower);
    if (readmeIdx >= 0) {
      return readmeIdx;
    }
    if (/^readme(\.[a-z0-9]+)?$/i.test(node.name)) {
      return 50;
    }
    const preferredIdx = PREFERRED_ROOT_FILE_NAMES.indexOf(lower);
    if (preferredIdx >= 0) {
      return 100 + preferredIdx;
    }
    const isLock = LOCKFILE_OR_NOISE_NAMES.has(lower) || lower.endsWith('.lock');
    if (!node.isHidden && !node.isIgnored && !isLock) {
      return 500;
    }
    if (!isLock) {
      return 700;
    }
    return 900;
  };

  return [...candidates].sort((a, b) => {
    const diff = scoreOf(a) - scoreOf(b);
    if (diff !== 0) {
      return diff;
    }
    return a.name.toLowerCase().localeCompare(b.name.toLowerCase());
  });
}

export function classifyFileKindFromName(name: string, isDir: boolean): FileKind {
  if (isDir) {
    return 'directory';
  }
  const lower = name.toLowerCase();
  if (lower === 'cargo.toml' || lower === 'cargo.lock') {
    return 'cargo';
  }
  if (
    lower === 'dockerfile' ||
    lower.startsWith('dockerfile.') ||
    lower.startsWith('docker-compose') ||
    lower === '.dockerignore'
  ) {
    return 'docker';
  }
  if (
    lower === '.gitignore' ||
    lower === '.gitattributes' ||
    lower === '.gitmodules' ||
    lower === '.gitkeep'
  ) {
    return 'git';
  }
  if (
    lower === 'angular.json' ||
    lower.endsWith('.component.ts') ||
    lower.endsWith('.service.ts') ||
    lower.endsWith('.directive.ts') ||
    lower.endsWith('.pipe.ts') ||
    lower.endsWith('.module.ts')
  ) {
    return 'angular';
  }
  const dot = lower.lastIndexOf('.');
  const ext = dot >= 0 ? lower.slice(dot + 1) : '';
  switch (ext) {
    case 'ts':
    case 'mts':
    case 'cts':
    case 'tsx':
      return 'typeScript';
    case 'js':
    case 'mjs':
    case 'cjs':
    case 'jsx':
      return 'javaScript';
    case 'rs':
      return 'rust';
    case 'sql':
      return 'sql';
    case 'json':
    case 'jsonc':
      return 'json';
    case 'xml':
    case 'svg':
      return 'xml';
    case 'html':
    case 'htm':
      return 'html';
    case 'css':
    case 'scss':
    case 'sass':
    case 'less':
      return 'css';
    case 'md':
    case 'mdx':
    case 'markdown':
      return 'markdown';
    case 'yml':
    case 'yaml':
      return 'yaml';
    case 'sh':
    case 'bash':
    case 'zsh':
    case 'ps1':
      return 'shell';
    case 'png':
    case 'jpg':
    case 'jpeg':
    case 'gif':
    case 'webp':
    case 'wasm':
    case 'pdf':
    case 'zip':
      return 'binary';
    default:
      return 'text';
  }
}

export function getFileBadge(node: ProjectTreeNode): FileBadgeDescriptor {
  if (node.isDir) {
    switch (node.directoryMark) {
      case 'sourcesRoot':
        return { label: 'SRC', variant: 'dir-sources' };
      case 'testSourcesRoot':
        return { label: 'TST', variant: 'dir-tests' };
      case 'resources':
        return { label: 'RES', variant: 'dir-resources' };
      case 'excluded':
        return { label: 'EXC', variant: 'dir-excluded' };
      case 'libraryRoot':
        return { label: 'LIB', variant: 'dir-library' };
      default:
        return { label: 'DIR', variant: 'dir' };
    }
  }

  switch (node.fileKind) {
    case 'typeScript':
      return { label: 'TS', variant: 'ts' };
    case 'javaScript':
      return { label: 'JS', variant: 'js' };
    case 'angular':
      return { label: 'NG', variant: 'ng' };
    case 'rust':
      return { label: 'RS', variant: 'rs' };
    case 'cargo':
      return { label: 'CRG', variant: 'rs' };
    case 'sql':
      return { label: 'SQL', variant: 'sql' };
    case 'json':
      return { label: 'JSON', variant: 'json' };
    case 'xml':
      return { label: 'XML', variant: 'xml' };
    case 'html':
      return { label: 'HTML', variant: 'html' };
    case 'css':
      return { label: 'CSS', variant: 'css' };
    case 'markdown':
      return { label: 'MD', variant: 'md' };
    case 'docker':
      return { label: 'DKR', variant: 'docker' };
    case 'git':
      return { label: 'GIT', variant: 'git' };
    case 'yaml':
      return { label: 'YML', variant: 'yaml' };
    case 'shell':
      return { label: 'SH', variant: 'shell' };
    case 'binary':
      return { label: 'BIN', variant: 'muted' };
    default:
      return { label: 'TXT', variant: 'text' };
  }
}

export function getGitStatusClass(status: GitFileStatus): string {
  switch (status) {
    case 'modified':
      return 'dc-git-modified';
    case 'added':
      return 'dc-git-added';
    case 'untracked':
      return 'dc-git-untracked';
    case 'ignored':
      return 'dc-git-ignored';
    case 'conflict':
      return 'dc-git-conflict';
    case 'deleted':
      return 'dc-git-deleted';
    case 'renamed':
      return 'dc-git-renamed';
    default:
      return 'dc-git-clean';
  }
}

export function getDirectoryMarkLabel(mark: DirectoryMark | null): string | null {
  switch (mark) {
    case 'sourcesRoot':
      return 'sources';
    case 'testSourcesRoot':
      return 'tests';
    case 'resources':
      return 'resources';
    case 'excluded':
      return 'excluded';
    case 'libraryRoot':
      return 'library';
    default:
      return null;
  }
}

export function normalizePath(path: string): string {
  return path.replace(/\\/g, '/').replace(/\/+$/, '') || '/';
}

export function parentDirOf(path: string): string {
  const trimmed = path.trim();
  if (!trimmed) {
    return '';
  }
  const normalized = trimmed.replace(/\\/g, '/').replace(/\/+$/, '');
  if (!normalized) {
    return '/';
  }
  // Windows drive roots (e.g. "C:", "C:/", "C:\\") have no parent directory.
  if (/^[A-Za-z]:$/.test(normalized)) {
    return '';
  }
  const idx = normalized.lastIndexOf('/');
  if (idx < 0) {
    return '';
  }
  if (idx === 0) {
    return '/';
  }
  const parent = normalized.slice(0, idx);
  if (/^[A-Za-z]:$/.test(parent)) {
    return `${parent}/`;
  }
  return parent;
}

export function baseNameOf(path: string): string {
  const clean = normalizePath(path);
  const idx = clean.lastIndexOf('/');
  return idx >= 0 ? clean.slice(idx + 1) : clean;
}

export function deriveMonogram(name: string): string {
  const parts = name
    .split(/[^a-zA-Z0-9]+/)
    .map((p) => p.trim())
    .filter(Boolean);
  if (parts.length >= 2) {
    return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
  }
  if (parts.length === 1) {
    return parts[0].slice(0, 2).toUpperCase();
  }
  return 'PR';
}

/** A request to scroll the tree so that the row of `path` is visible. */
export interface TreeScrollRequest {
  readonly path: string;
  readonly seq: number;
}

export interface FakeHistoryEntry {
  readonly snapshot: HistorySnapshot;
  readonly content: string;
}

@Injectable({ providedIn: 'root' })
export class ProjectExplorerService {
  private readonly injectedBackend = inject(WORKSPACE_BACKEND_API, { optional: true });
  private readonly fallbackBackend = createLazyBackendProxy<WorkspaceBackendApi>(
    () => import('./project-explorer.in-memory').then((m) => new m.BrowserWorkspaceBackendFake()),
    { isBrowserFake: true },
  );
  private readonly settingsStore = inject(SettingsStoreService, { optional: true });

  private get backend(): WorkspaceBackendApi {
    return this.injectedBackend ?? this.fallbackBackend;
  }

  private readonly stateSignal = signal<WorkspaceState>({
    openProjects: [],
    activeProjectId: null,
    recentProjects: [],
  });
  private readonly expandedSet = signal<ReadonlySet<string>>(new Set());
  private readonly pendingExpandedRestore = signal<readonly string[] | null>(null);
  /** True while directories of the previous session still wait to be re-expanded. */
  readonly expandedRestorePending = computed(() => this.pendingExpandedRestore() !== null);
  private readonly loadingSet = signal<ReadonlySet<string>>(new Set());
  private readonly childrenMap = signal<ReadonlyMap<string, readonly ProjectTreeNode[]>>(new Map());
  private readonly selectedPathSignal = signal<string | null>(null);
  private readonly scrollRequestSignal = signal<TreeScrollRequest | null>(null);
  private scrollRequestSeq = 0;
  private openedFileRevealSeq = 0;
  private readonly filterQuerySignal = signal<string>('');
  private readonly gitStatusMap = signal<ReadonlyMap<string, GitFileStatus>>(
    this.backend.isBrowserFake === true
      ? new Map([
          ['/workspace/dev-commander/apps/ide/src/app.component.ts', 'modified'],
          ['/workspace/dev-commander/crates/dc-core/src/workspace.rs', 'added'],
          ['/workspace/dev-commander/crates/dc-core/src/local_history.rs', 'untracked'],
          ['/workspace/dev-commander/dist', 'ignored'],
        ])
      : new Map(),
  );

  // Local History drawer state
  private readonly historyOpenSignal = signal<boolean>(false);
  private readonly historyTargetPathSignal = signal<string | null>(null);
  private readonly historySnapshotsSignal = signal<readonly HistorySnapshot[]>([]);
  private readonly selectedSnapshotIdSignal = signal<string | null>(null);
  private readonly historyPreviewContentSignal = signal<string | null>(null);
  private readonly statusMessageSignal = signal<string | null>(null);
  private readonly errorMessageSignal = signal<string | null>(null);

  readonly workspaceState = this.stateSignal.asReadonly();
  readonly openProjects = computed(() => this.stateSignal().openProjects);
  readonly recentProjects = computed(() => this.stateSignal().recentProjects);
  readonly activeProject = computed(() => {
    const state = this.stateSignal();
    return (
      state.openProjects.find((p) => p.id === state.activeProjectId) ??
      state.openProjects[0] ??
      null
    );
  });
  readonly expandedPaths = this.expandedSet.asReadonly();
  readonly loadingPaths = this.loadingSet.asReadonly();
  readonly selectedPath = this.selectedPathSignal.asReadonly();
  /** Latest request to bring a tree row into view without moving keyboard focus. */
  readonly scrollRequest = this.scrollRequestSignal.asReadonly();
  readonly filterQuery = this.filterQuerySignal.asReadonly();
  readonly gitStatuses = this.gitStatusMap.asReadonly();
  private readonly gitTrees = new GitWorkingTreeStore(this.gitStatusMap);
  readonly historyOpen = this.historyOpenSignal.asReadonly();
  readonly historyTargetPath = this.historyTargetPathSignal.asReadonly();
  readonly historySnapshots = this.historySnapshotsSignal.asReadonly();
  readonly selectedSnapshotId = this.selectedSnapshotIdSignal.asReadonly();
  readonly historyPreviewContent = this.historyPreviewContentSignal.asReadonly();
  readonly statusMessage = this.statusMessageSignal.asReadonly();
  readonly errorMessage = this.errorMessageSignal.asReadonly();

  /** Returns the currently cached tree entries for `dirPath` (or empty array if not yet loaded). */
  getDirectoryChildren(dirPath: string): readonly ProjectTreeNode[] {
    return this.childrenMap().get(dirPath) ?? [];
  }

  /**
   * Flattened visible tree rows ready for O(viewport) virtualized rendering across 100k+ files.
   */
  readonly visibleRows = computed<readonly FlatTreeRow[]>(() => {
    const projects = this.openProjects();
    const expanded = this.expandedSet();
    const loading = this.loadingSet();
    const childrenByPath = this.childrenMap();
    const gitMap = this.gitTrees.lookup();
    const query = this.filterQuerySignal().trim().toLowerCase();
    const dirSettings = this.settingsStore?.committed().directories;
    const hideIgnored = dirSettings?.hideIgnoredFiles ?? false;
    const extraExcluded = (dirSettings?.excludedPatterns ?? '')
      .split(/[,;\s]+/)
      .map((p) => p.trim())
      .filter((p) => p.length > 0);

    const rows: FlatTreeRow[] = [];

    const visitChildren = (project: ProjectMetadata, parentPath: string, depth: number): void => {
      const children = childrenByPath.get(parentPath) ?? [];
      for (const rawNode of children) {
        if (hideIgnored && rawNode.isIgnored) {
          continue;
        }
        const matchedExcluded =
          rawNode.isExcluded ||
          extraExcluded.some(
            (pat) =>
              rawNode.name === pat ||
              rawNode.relativePath === pat ||
              rawNode.relativePath.startsWith(`${pat}/`),
          );
        const node =
          matchedExcluded === rawNode.isExcluded ? rawNode : { ...rawNode, isExcluded: true };
        const isExpanded = node.isDir && expanded.has(node.path);
        const gitStatus = this.resolveGitStatus(node, gitMap);

        if (query.length > 0) {
          const matchesSelf =
            node.name.toLowerCase().includes(query) ||
            node.relativePath.toLowerCase().includes(query);
          const descendantRows: FlatTreeRow[] = [];
          if (node.isDir && childrenByPath.has(node.path)) {
            this.collectMatchingDescendants(
              project,
              node.path,
              depth + 1,
              query,
              childrenByPath,
              expanded,
              loading,
              gitMap,
              descendantRows,
            );
          }
          if (!matchesSelf && descendantRows.length === 0) {
            continue;
          }
          rows.push({
            id: `${project.id}::${node.path}`,
            projectId: project.id,
            projectRoot: project.rootPath,
            node,
            depth,
            expanded: isExpanded || descendantRows.length > 0,
            loading: loading.has(node.path),
            gitStatus,
            badge: getFileBadge(node),
          });
          rows.push(...descendantRows);
        } else {
          rows.push({
            id: `${project.id}::${node.path}`,
            projectId: project.id,
            projectRoot: project.rootPath,
            node,
            depth,
            expanded: isExpanded,
            loading: loading.has(node.path),
            gitStatus,
            badge: getFileBadge(node),
          });
          if (isExpanded) {
            visitChildren(project, node.path, depth + 1);
          }
        }
      }
    };

    for (const project of projects) {
      const rootNode: ProjectTreeNode = {
        name: project.name,
        path: project.rootPath,
        relativePath: '',
        isDir: true,
        isSymlink: false,
        size: 0,
        fileKind: 'directory',
        extension: null,
        isHidden: false,
        isIgnored: false,
        isExcluded: false,
        directoryMark: null,
        hasChildren: true,
      };
      const isExpanded = expanded.has(project.rootPath);
      rows.push({
        id: `${project.id}::root`,
        projectId: project.id,
        projectRoot: project.rootPath,
        node: rootNode,
        depth: 0,
        expanded: isExpanded || query.length > 0,
        loading: loading.has(project.rootPath),
        gitStatus: 'clean',
        badge: { label: project.monogram, variant: 'project' },
      });
      if (isExpanded || query.length > 0) {
        visitChildren(project, project.rootPath, 1);
      }
    }

    return rows;
  });

  private initializing: Promise<void> | null = null;

  /** Loads the open projects of the last session. Concurrent calls share one load. */
  initialize(): Promise<void> {
    this.initializing ??= this.loadInitialState().finally(() => {
      this.initializing = null;
    });
    return this.initializing;
  }

  private async loadInitialState(): Promise<void> {
    try {
      this.errorMessageSignal.set(null);
      const state = await this.backend.loadWorkspaceState();
      this.stateSignal.set(state);
      for (const project of state.openProjects) {
        await this.expandDirectory(project.id, project.rootPath);
      }
      await this.applyExpandedRestore();
    } catch (err) {
      this.reportError(err);
    }
  }

  /**
   * Re-expands the directories that were open in the previous session. Applied
   * right away when projects are loaded, otherwise at the end of `initialize()`.
   * Directories that no longer exist are skipped silently.
   */
  async restoreExpandedDirectories(paths: readonly string[]): Promise<void> {
    this.pendingExpandedRestore.set(paths);
    if (this.openProjects().length > 0) {
      await this.applyExpandedRestore();
    }
  }

  private async applyExpandedRestore(): Promise<void> {
    const paths = this.pendingExpandedRestore();
    if (!paths) {
      return;
    }
    try {
      // Parents first, so every restored directory has its parent loaded.
      const ordered = [...paths].sort((x, y) => x.length - y.length);
      for (const dirPath of ordered) {
        const project = this.openProjects().find((p) => isInsideRoot(p.rootPath, dirPath));
        if (!project || this.expandedSet().has(dirPath)) {
          continue;
        }
        try {
          if (!this.childrenMap().has(dirPath)) {
            const children = await this.backend.readDirectoryTreeNode(
              project.rootPath,
              dirPath,
              project.marks,
            );
            this.childrenMap.update((prev) => new Map(prev).set(dirPath, children));
          }
          this.expandedSet.update((prev) => new Set(prev).add(dirPath));
        } catch {
          // The directory was removed or renamed since the last session.
        }
      }
    } finally {
      this.pendingExpandedRestore.set(null);
    }
  }

  async openProject(rootPath: string): Promise<ProjectMetadata | null> {
    try {
      this.errorMessageSignal.set(null);
      const project = await this.backend.openProject(rootPath);
      const state = await this.backend.loadWorkspaceState();
      this.stateSignal.set(state);
      this.expandedSet.set(new Set());
      this.childrenMap.set(new Map());
      this.selectedPathSignal.set(null);
      this.gitStatusMap.set(new Map());
      this.gitTrees.clear();
      await this.expandDirectory(project.id, project.rootPath);
      return project;
    } catch (err) {
      this.reportError(err);
      return null;
    }
  }

  async attachProject(rootPath: string): Promise<ProjectMetadata | null> {
    try {
      this.errorMessageSignal.set(null);
      const project = await this.backend.attachProject(rootPath);
      const state = await this.backend.loadWorkspaceState();
      this.stateSignal.set(state);
      await this.expandDirectory(project.id, project.rootPath);
      return project;
    } catch (err) {
      this.reportError(err);
      return null;
    }
  }

  async setActiveProject(projectId: string): Promise<ProjectMetadata | null> {
    const existing = this.openProjects().find((p) => p.id === projectId);
    if (!existing) {
      return null;
    }
    this.errorMessageSignal.set(null);
    this.stateSignal.update((prev) => ({
      ...prev,
      activeProjectId: existing.id,
    }));
    try {
      await this.backend.attachProject(existing.rootPath);
      const state = await this.backend.loadWorkspaceState();
      this.stateSignal.set(state);
    } catch (err) {
      this.reportError(err);
    }
    await this.expandDirectory(existing.id, existing.rootPath);
    return existing;
  }

  async closeProject(projectId: string): Promise<void> {
    try {
      const closing = this.openProjects().find((p) => p.id === projectId);
      await this.backend.closeProject(projectId);
      const state = await this.backend.loadWorkspaceState();
      this.stateSignal.set(state);
      const selected = this.selectedPathSignal();
      if (
        selected &&
        closing &&
        (normalizePath(selected) === normalizePath(closing.rootPath) ||
          normalizePath(selected).startsWith(`${normalizePath(closing.rootPath)}/`))
      ) {
        this.selectedPathSignal.set(null);
      }
      if (state.openProjects.length === 0) {
        this.expandedSet.set(new Set());
        this.childrenMap.set(new Map());
        this.selectedPathSignal.set(null);
        this.gitStatusMap.set(new Map());
        this.gitTrees.clear();
      }
    } catch (err) {
      this.reportError(err);
    }
  }

  async closeOtherProjects(keepProjectId: string): Promise<void> {
    try {
      await this.backend.closeOtherProjects(keepProjectId);
      const state = await this.backend.loadWorkspaceState();
      this.stateSignal.set(state);
      const kept = state.openProjects.find((p) => p.id === keepProjectId);
      const selected = this.selectedPathSignal();
      if (
        selected &&
        (!kept ||
          (normalizePath(selected) !== normalizePath(kept.rootPath) &&
            !normalizePath(selected).startsWith(`${normalizePath(kept.rootPath)}/`)))
      ) {
        this.selectedPathSignal.set(null);
      }
    } catch (err) {
      this.reportError(err);
    }
  }

  async closeAllProjects(): Promise<void> {
    try {
      await this.backend.closeAllProjects();
      const state = await this.backend.loadWorkspaceState();
      this.stateSignal.set(state);
      this.expandedSet.set(new Set());
      this.childrenMap.set(new Map());
      this.selectedPathSignal.set(null);
      this.gitStatusMap.set(new Map());
      this.gitTrees.clear();
    } catch (err) {
      this.reportError(err);
    }
  }

  async renameProject(projectId: string, newName: string): Promise<void> {
    try {
      await this.backend.renameProject(projectId, newName);
      const state = await this.backend.loadWorkspaceState();
      this.stateSignal.set(state);
    } catch (err) {
      this.reportError(err);
    }
  }

  async markDirectory(
    projectId: string,
    relativeDir: string,
    mark: DirectoryMark | null,
  ): Promise<void> {
    try {
      const updated = await this.backend.markDirectory(projectId, relativeDir, mark);
      const state = await this.backend.loadWorkspaceState();
      this.stateSignal.set(state);
      // Reload parent directory so the updated DirectoryMark badge reflects immediately.
      const parentRel = relativeDir.includes('/')
        ? relativeDir.slice(0, relativeDir.lastIndexOf('/'))
        : '';
      const dirToReload = parentRel ? `${updated.rootPath}/${parentRel}` : updated.rootPath;
      await this.reloadDirectory(updated.id, dirToReload);
      this.statusMessageSignal.set(
        mark
          ? `Marked ${relativeDir} as ${getDirectoryMarkLabel(mark)}`
          : `Unmarked ${relativeDir}`,
      );
    } catch (err) {
      this.reportError(err);
    }
  }

  async toggleDirectory(projectId: string, dirPath: string): Promise<void> {
    if (this.expandedSet().has(dirPath)) {
      this.collapseDirectory(dirPath);
    } else {
      await this.expandDirectory(projectId, dirPath);
    }
  }

  async expandDirectory(projectId: string, dirPath: string): Promise<void> {
    const project = this.openProjects().find((p) => p.id === projectId);
    if (!project) {
      return;
    }
    this.expandedSet.update((prev) => {
      const next = new Set(prev);
      next.add(dirPath);
      return next;
    });

    if (!this.childrenMap().has(dirPath)) {
      await this.reloadDirectory(projectId, dirPath);
    }
  }

  collapseDirectory(dirPath: string): void {
    this.expandedSet.update((prev) => {
      const next = new Set(prev);
      next.delete(dirPath);
      return next;
    });
  }

  collapseAll(): void {
    const roots = new Set(this.openProjects().map((p) => p.rootPath));
    this.expandedSet.set(roots);
  }

  async reloadDirectory(projectId: string, dirPath: string): Promise<void> {
    const project = this.openProjects().find((p) => p.id === projectId);
    if (!project) {
      return;
    }

    this.loadingSet.update((prev) => {
      const next = new Set(prev);
      next.add(dirPath);
      return next;
    });

    try {
      const children = await this.backend.readDirectoryTreeNode(
        project.rootPath,
        dirPath,
        project.marks,
      );
      this.childrenMap.update((prev) => {
        const next = new Map(prev);
        next.set(dirPath, children);
        return next;
      });
    } catch (err) {
      this.reportError(err);
    } finally {
      this.loadingSet.update((prev) => {
        const next = new Set(prev);
        next.delete(dirPath);
        return next;
      });
    }
  }

  async reloadAll(): Promise<void> {
    const expanded = [...this.expandedSet()];
    for (const project of this.openProjects()) {
      const prefix = `${project.rootPath}/`;
      const dirsToReload = expanded.filter(
        (dir) => dir === project.rootPath || dir.startsWith(prefix),
      );
      for (const dir of dirsToReload) {
        await this.reloadDirectory(project.id, dir);
      }
    }
    this.statusMessageSignal.set('Reloaded workspace from disk');
  }

  private readonly fsRefresher = new ExplorerFsRefresher({
    children: this.childrenMap,
    expanded: this.expandedSet,
    rootOf: (dir) => this.findProjectForPath(dir)?.rootPath,
    read: async (dir) => {
      const project = this.findProjectForPath(dir)!;
      return this.backend.readDirectoryTreeNode(project.rootPath, dir, project.marks);
    },
  });

  /** Brings the loaded part of the tree in line with changes made outside the IDE. */
  applyFsChanges(events: readonly FsChangeEvent[]): Promise<void> {
    return this.fsRefresher.apply(events);
  }

  selectPath(path: string | null): void {
    this.selectedPathSignal.set(path);
  }

  setFilterQuery(query: string): void {
    this.filterQuerySignal.set(query);
  }

  clearFilter(): void {
    this.filterQuerySignal.set('');
  }

  setGitStatuses(statuses: ReadonlyMap<string, GitFileStatus>): void {
    this.gitStatusMap.set(new Map(statuses));
  }

  /** Stores the working tree of one project root; folders aggregate their descendants. */
  setWorkingTreeFiles(root: string, files: readonly GitWorkingTreeEntry[]): void {
    this.gitTrees.setTree(root, files);
  }

  /** Forgets the working tree of `root` (not a Git repository) or of every root. */
  clearWorkingTree(root?: string): void {
    this.gitTrees.clear(root);
  }

  /** Caches the stash, remote and hosting facts of a root for the `Git >` menu. */
  setRepoFacts(root: string, facts: Partial<Omit<GitRepoFacts, 'hasLocalChanges'>> | null): void {
    this.gitTrees.setFacts(root, facts);
  }

  gitContextFor(path: string): GitPathContext {
    return this.gitTrees.lookup().contextFor(path);
  }

  async createFile(parentDir: string, fileName: string, content = ''): Promise<string | null> {
    const trimmed = fileName.trim();
    if (!trimmed) {
      return null;
    }
    const targetPath = `${normalizePath(parentDir)}/${trimmed}`;
    try {
      await this.backend.createFile(targetPath, content);
      const project = this.findProjectForPath(parentDir);
      if (project) {
        await this.expandDirectory(project.id, parentDir);
        await this.reloadDirectory(project.id, parentDir);
      }
      this.selectedPathSignal.set(targetPath);
      this.statusMessageSignal.set(`Created ${trimmed}`);
      return targetPath;
    } catch (err) {
      this.reportError(err);
      return null;
    }
  }

  async readCurrentFileContent(filePath: string): Promise<string | null> {
    if (!this.backend.readCurrentFileContent) {
      return null;
    }
    return this.backend.readCurrentFileContent(filePath);
  }

  async writeFileContent(parentDir: string, fileName: string, content: string): Promise<boolean> {
    const trimmed = fileName.trim();
    if (!trimmed) {
      return false;
    }
    const targetPath = `${normalizePath(parentDir)}/${trimmed}`;
    try {
      if (this.backend.writeFile) {
        await this.backend.writeFile(targetPath, content);
      } else {
        await this.backend.createFile(targetPath, content);
      }
      const project = this.findProjectForPath(parentDir);
      if (project) {
        await this.reloadDirectory(project.id, parentDir);
      }
      return true;
    } catch (err) {
      this.reportError(err);
      return false;
    }
  }

  async createDirectory(parentDir: string, dirName: string): Promise<string | null> {
    const trimmed = dirName.trim();
    if (!trimmed) {
      return null;
    }
    const targetPath = `${normalizePath(parentDir)}/${trimmed}`;
    try {
      await this.backend.createDirectory(targetPath);
      const project = this.findProjectForPath(parentDir);
      if (project) {
        await this.expandDirectory(project.id, parentDir);
        await this.reloadDirectory(project.id, parentDir);
      }
      this.selectedPathSignal.set(targetPath);
      this.statusMessageSignal.set(`Created folder ${trimmed}`);
      return targetPath;
    } catch (err) {
      this.reportError(err);
      return null;
    }
  }

  async renameEntry(oldPath: string, newName: string): Promise<string | null> {
    const trimmed = newName.trim();
    if (!trimmed) {
      return null;
    }
    const parent = parentDirOf(oldPath);
    const nextPath = `${parent}/${trimmed}`;
    try {
      await this.backend.renameEntry(oldPath, nextPath);
      const project = this.findProjectForPath(parent);
      if (project) {
        await this.reloadDirectory(project.id, parent);
      }
      this.selectedPathSignal.set(nextPath);
      this.statusMessageSignal.set(`Renamed to ${trimmed}`);
      return nextPath;
    } catch (err) {
      this.reportError(err);
      return null;
    }
  }

  async moveEntryToDirectory(sourcePath: string, targetDirPath: string): Promise<string | null> {
    const cleanSource = normalizePath(sourcePath);
    const cleanTargetDir = normalizePath(targetDirPath);
    const fileName = baseNameOf(cleanSource);
    if (
      !fileName ||
      cleanSource === cleanTargetDir ||
      cleanTargetDir.startsWith(`${cleanSource}/`)
    ) {
      this.errorMessageSignal.set('Cannot move an item into itself or one of its subdirectories.');
      return null;
    }
    const oldParent = parentDirOf(cleanSource);
    const nextPath = `${cleanTargetDir}/${fileName}`;
    if (nextPath === cleanSource) {
      return null;
    }
    try {
      this.errorMessageSignal.set(null);
      await this.backend.moveEntry(cleanSource, nextPath);
      const oldProject = this.findProjectForPath(oldParent);
      if (oldProject) {
        await this.reloadDirectory(oldProject.id, oldParent);
      }
      const targetProject = this.findProjectForPath(cleanTargetDir);
      if (targetProject) {
        await this.expandDirectory(targetProject.id, cleanTargetDir);
        await this.reloadDirectory(targetProject.id, cleanTargetDir);
      }
      this.selectedPathSignal.set(nextPath);
      this.statusMessageSignal.set(`Moved ${fileName} to ${baseNameOf(cleanTargetDir)}`);
      return nextPath;
    } catch (err) {
      this.reportError(err);
      return null;
    }
  }

  async revealPath(targetPath: string): Promise<boolean> {
    const cleanTarget = normalizePath(targetPath);
    const project = this.findProjectForPath(cleanTarget) ?? this.activeProject();
    if (!project) {
      return false;
    }
    const root = normalizePath(project.rootPath);
    await this.expandDirectory(project.id, root);

    if (cleanTarget === root) {
      this.selectedPathSignal.set(root);
      return true;
    }

    const rel = cleanTarget.startsWith(`${root}/`) ? cleanTarget.slice(root.length + 1) : '';
    if (!rel) {
      const parts = cleanTarget.split('/').filter(Boolean);
      const rootName = baseNameOf(root);
      const rootIdx = parts.indexOf(rootName);
      const subParts = rootIdx >= 0 ? parts.slice(rootIdx + 1) : parts;
      let cursor = root;
      for (let i = 0; i < subParts.length - 1; i += 1) {
        cursor = `${cursor}/${subParts[i]}`;
        await this.expandDirectory(project.id, cursor);
      }
      const finalPath = subParts.length > 0 ? `${root}/${subParts.join('/')}` : root;
      this.selectedPathSignal.set(finalPath);
      return true;
    }

    const segments = rel.split('/').filter(Boolean);
    let cursor = root;
    for (let i = 0; i < segments.length - 1; i += 1) {
      cursor = `${cursor}/${segments[i]}`;
      await this.expandDirectory(project.id, cursor);
    }
    this.selectedPathSignal.set(cleanTarget);
    return true;
  }

  /**
   * Selects the file of the active editor tab in the tree ("scroll to source"):
   * expands its parent directories and asks the tree to scroll the row into view.
   * Does nothing, and reports nothing, for files outside the open projects,
   * files that no longer exist, or rows hidden by "hide ignored files".
   * Keyboard focus is left where it is.
   */
  async selectOpenedFile(filePath: string): Promise<boolean> {
    const seq = ++this.openedFileRevealSeq;
    const project = this.openProjects().find((p) => isInsideRoot(p.rootPath, filePath));
    if (!project) {
      return false;
    }
    const root = project.rootPath.replace(/[\\/]+$/, '') || project.rootPath;
    const segments = filePath
      .slice(root.length)
      .split(/[\\/]+/)
      .filter(Boolean);
    if (segments.length === 0) {
      return false;
    }
    const hideIgnored = this.settingsStore?.committed().directories.hideIgnoredFiles ?? false;

    // Resolve the row first, so a miss leaves the tree exactly as it was.
    const ancestors: string[] = [project.rootPath];
    let cursor = project.rootPath;
    let target: ProjectTreeNode | null = null;
    for (let i = 0; i < segments.length; i += 1) {
      let children = this.childrenMap().get(cursor);
      if (!children) {
        try {
          children = await this.backend.readDirectoryTreeNode(
            project.rootPath,
            cursor,
            project.marks,
          );
        } catch {
          return false;
        }
        if (seq !== this.openedFileRevealSeq) {
          return false;
        }
        const loaded = children;
        const loadedPath = cursor;
        this.childrenMap.update((prev) =>
          prev.has(loadedPath) ? prev : new Map(prev).set(loadedPath, loaded),
        );
      }
      const node = children.find((child) => child.name === segments[i]);
      if (!node || (hideIgnored && node.isIgnored)) {
        return false;
      }
      if (i === segments.length - 1) {
        target = node;
      } else if (!node.isDir) {
        return false;
      } else {
        cursor = node.path;
        ancestors.push(cursor);
      }
    }
    if (!target || seq !== this.openedFileRevealSeq) {
      return false;
    }

    if (ancestors.some((dir) => !this.expandedSet().has(dir))) {
      this.expandedSet.update((prev) => {
        const next = new Set(prev);
        for (const dir of ancestors) {
          next.add(dir);
        }
        return next;
      });
    }
    this.selectedPathSignal.set(target.path);
    this.scrollRequestSeq += 1;
    this.scrollRequestSignal.set({ path: target.path, seq: this.scrollRequestSeq });
    return true;
  }

  async deleteEntry(path: string, permanent: boolean): Promise<DeleteResult | null> {
    const parent = parentDirOf(path);
    try {
      const result = await this.backend.deleteEntry(path, permanent);
      const project = this.findProjectForPath(parent);
      if (project) {
        await this.reloadDirectory(project.id, parent);
      }
      if (this.selectedPathSignal() === path) {
        this.selectedPathSignal.set(null);
      }
      this.statusMessageSignal.set(
        permanent ? `Deleted ${baseNameOf(path)}` : `Moved ${baseNameOf(path)} to trash`,
      );
      return result;
    } catch (err) {
      this.reportError(err);
      return null;
    }
  }

  async copyPathReference(
    projectRoot: string,
    targetPath: string,
    line?: number,
  ): Promise<string | null> {
    try {
      const ref = await this.backend.copyPathReference(projectRoot, targetPath, line);
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(ref).catch(() => undefined);
      }
      this.statusMessageSignal.set(`Copied ${ref}`);
      return ref;
    } catch (err) {
      this.reportError(err);
      return null;
    }
  }

  async openLocalHistory(filePath: string): Promise<void> {
    try {
      this.errorMessageSignal.set(null);
      this.historyTargetPathSignal.set(filePath);
      this.historyOpenSignal.set(true);
      const snapshots = await this.backend.listHistorySnapshots(filePath);
      this.historySnapshotsSignal.set(snapshots);
      if (snapshots.length > 0) {
        await this.selectHistorySnapshot(snapshots[0].id);
      } else {
        this.selectedSnapshotIdSignal.set(null);
        this.historyPreviewContentSignal.set(null);
      }
    } catch (err) {
      this.reportError(err);
    }
  }

  closeLocalHistory(): void {
    this.historyOpenSignal.set(false);
  }

  async selectHistorySnapshot(snapshotId: string): Promise<void> {
    try {
      this.selectedSnapshotIdSignal.set(snapshotId);
      const content = await this.backend.readHistorySnapshotContent(snapshotId);
      this.historyPreviewContentSignal.set(content);
    } catch (err) {
      this.reportError(err);
    }
  }

  async restoreHistorySnapshot(
    snapshotId: string,
    targetPath: string,
  ): Promise<HistorySnapshot | null> {
    try {
      const restored = await this.backend.restoreHistorySnapshot(snapshotId, targetPath);
      const parent = parentDirOf(targetPath);
      const project = this.findProjectForPath(parent);
      if (project) {
        await this.reloadDirectory(project.id, parent);
      }
      this.statusMessageSignal.set(`Restored ${baseNameOf(targetPath)} from Local History`);
      return restored;
    } catch (err) {
      this.reportError(err);
      return null;
    }
  }

  private findProjectForPath(path: string): ProjectMetadata | undefined {
    const clean = normalizePath(path);
    return this.openProjects().find(
      (p) =>
        clean === normalizePath(p.rootPath) || clean.startsWith(`${normalizePath(p.rootPath)}/`),
    );
  }

  private resolveGitStatus(node: ProjectTreeNode, gitMap: GitStatusLookup): GitFileStatus {
    return gitMap.statusFor(node);
  }

  private collectMatchingDescendants(
    project: ProjectMetadata,
    parentPath: string,
    depth: number,
    query: string,
    childrenByPath: ReadonlyMap<string, readonly ProjectTreeNode[]>,
    expanded: ReadonlySet<string>,
    loading: ReadonlySet<string>,
    gitMap: GitStatusLookup,
    out: FlatTreeRow[],
  ): void {
    const children = childrenByPath.get(parentPath) ?? [];
    for (const node of children) {
      const matchesSelf =
        node.name.toLowerCase().includes(query) || node.relativePath.toLowerCase().includes(query);
      const nested: FlatTreeRow[] = [];
      if (node.isDir && childrenByPath.has(node.path)) {
        this.collectMatchingDescendants(
          project,
          node.path,
          depth + 1,
          query,
          childrenByPath,
          expanded,
          loading,
          gitMap,
          nested,
        );
      }
      if (matchesSelf || nested.length > 0) {
        out.push({
          id: `${project.id}::${node.path}`,
          projectId: project.id,
          projectRoot: project.rootPath,
          node,
          depth,
          expanded: node.isDir && (expanded.has(node.path) || nested.length > 0),
          loading: loading.has(node.path),
          gitStatus: this.resolveGitStatus(node, gitMap),
          badge: getFileBadge(node),
        });
        out.push(...nested);
      }
    }
  }

  private reportError(err: unknown): void {
    const message = err instanceof Error ? err.message : String(err);
    this.errorMessageSignal.set(message);
  }
}

function isInsideRoot(rootPath: string, candidate: string): boolean {
  const root = rootPath.replace(/[\\/]+$/, '');
  return (
    candidate === rootPath ||
    candidate === root ||
    candidate.startsWith(`${root}/`) ||
    candidate.startsWith(`${root}\\`)
  );
}
