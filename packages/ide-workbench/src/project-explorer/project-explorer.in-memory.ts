import {
  DeleteResult,
  DirectoryMark,
  HistoryAction,
  HistorySnapshot,
  ProjectMetadata,
  ProjectTreeNode,
  WorkspaceBackendApi,
  WorkspaceState,
} from './project-explorer.models';
import {
  FakeHistoryEntry,
  baseNameOf,
  classifyFileKindFromName,
  deriveMonogram,
  normalizePath,
  parentDirOf,
} from './project-explorer.service';

export class BrowserWorkspaceBackendFake implements WorkspaceBackendApi {
  readonly isBrowserFake = true;
  private readonly directories = new Set<string>();
  private readonly files = new Map<string, string>();
  private readonly history: FakeHistoryEntry[] = [];
  private snapshotSeq = 1;
  private state: WorkspaceState;

  constructor() {
    const root = '/workspace/dev-commander';
    const project: ProjectMetadata = {
      id: 'proj-dev-commander',
      name: 'dev-commander',
      rootPath: root,
      monogram: 'DC',
      accentColor: '#2563eb',
      marks: {
        'apps/ide/src': 'sourcesRoot',
        'crates/dc-core/src': 'sourcesRoot',
        dist: 'excluded',
        node_modules: 'libraryRoot',
      },
    };
    this.state = {
      openProjects: [project],
      activeProjectId: project.id,
      recentProjects: [project],
    };

    const seedDirs = [
      root,
      `${root}/apps`,
      `${root}/apps/ide`,
      `${root}/apps/ide/src`,
      `${root}/crates`,
      `${root}/crates/dc-core`,
      `${root}/crates/dc-core/src`,
      `${root}/packages`,
      `${root}/packages/ide-workbench`,
      `${root}/packages/ide-workbench/src`,
      `${root}/dist`,
      `${root}/node_modules`,
    ];
    for (const dir of seedDirs) {
      this.directories.add(dir);
    }

    const seedFiles: readonly [string, string][] = [
      [`${root}/.gitignore`, 'node_modules/\ndist/\ntarget/\n*.log\n'],
      [`${root}/Cargo.toml`, '[workspace]\nmembers = ["crates/dc-core"]\n'],
      [`${root}/Dockerfile`, 'FROM node:22-alpine\nWORKDIR /app\n'],
      [`${root}/README.md`, '# Dev Commander\n\nCross-platform IDE.\n'],
      [`${root}/package.json`, '{\n  "name": "dev-commander-mono"\n}\n'],
      [`${root}/schema.sql`, 'SELECT id, name FROM projects;\n'],
      [`${root}/config.xml`, '<workspace name="dev-commander" />\n'],
      [`${root}/apps/ide/src/app.component.ts`, 'export class AppComponent {}\n'],
      [`${root}/apps/ide/src/index.html`, '<!doctype html><html></html>\n'],
      [`${root}/apps/ide/src/styles.css`, ':root { color-scheme: light dark; }\n'],
      [`${root}/crates/dc-core/src/workspace.rs`, 'pub struct WorkspaceState {}\n'],
      [`${root}/crates/dc-core/src/local_history.rs`, 'pub struct LocalHistoryStore {}\n'],
      [`${root}/packages/ide-workbench/src/index.ts`, "export * from './project-explorer';\n"],
      [`${root}/dist/bundle.js`, '// compiled output\n'],
    ];

    for (const [path, content] of seedFiles) {
      this.files.set(path, content);
    }

    this.pushHistory(
      `${root}/apps/ide/src/app.component.ts`,
      'export class AppComponent {\n  readonly title = "Dev Commander v1";\n}\n',
      'save',
      'Initial shell scaffold',
      Date.now() - 300_000,
    );
    this.pushHistory(
      `${root}/apps/ide/src/app.component.ts`,
      'export class AppComponent {\n  readonly title = "Dev Commander v2";\n}\n',
      'save',
      'Added Project Explorer',
      Date.now() - 60_000,
    );
    this.pushHistory(
      `${root}/package.json`,
      '{\n  "name": "dev-commander-mono",\n  "version": "0.0.1",\n  "scripts": {\n    "start": "pnpm --filter @dev-commander/ide start"\n  }\n}\n',
      'externalChange',
      'External change',
      Date.now() - 7_200_000,
    );
    this.pushHistory(
      `${root}/package.json`,
      '{\n  "name": "dev-commander-mono",\n  "version": "0.1.0",\n  "scripts": {\n    "start": "pnpm --filter @dev-commander/ide start",\n    "test": "pnpm --filter @dev-commander/ide test"\n  }\n}\n',
      'save',
      'Commit changes: feat(ide): add test script',
      Date.now() - 3_600_000,
    );
    this.pushHistory(
      `${root}/package.json`,
      '{\n  "name": "dev-commander-mono",\n  "version": "0.1.0",\n  "scripts": {\n    "start": "pnpm --filter @dev-commander/ide start",\n    "test": "pnpm --filter @dev-commander/ide test",\n    "check": "pnpm lint && pnpm test"\n  }\n}\n',
      'vcsUpdate',
      'Update from VCS',
      Date.now() - 1_200_000,
    );
  }

  async loadWorkspaceState(): Promise<WorkspaceState> {
    return this.state;
  }

  async openProject(rootPath: string): Promise<ProjectMetadata> {
    const clean = normalizePath(rootPath);
    this.directories.add(clean);
    const name = baseNameOf(clean) || 'Project';
    const existing = this.state.recentProjects.find((p) => p.rootPath === clean);
    const project: ProjectMetadata = existing ?? {
      id: `proj-${name.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`,
      name,
      rootPath: clean,
      monogram: deriveMonogram(name),
      accentColor: '#2563eb',
      marks: {},
    };
    this.state = {
      openProjects: [project],
      activeProjectId: project.id,
      recentProjects: [
        project,
        ...this.state.recentProjects.filter((p) => p.id !== project.id),
      ].slice(0, 20),
    };
    return project;
  }

  async attachProject(rootPath: string): Promise<ProjectMetadata> {
    const clean = normalizePath(rootPath);
    this.directories.add(clean);
    const existing = this.state.openProjects.find((p) => p.rootPath === clean);
    if (existing) {
      this.state = { ...this.state, activeProjectId: existing.id };
      return existing;
    }
    const name = baseNameOf(clean) || 'Project';
    const project: ProjectMetadata = {
      id: `proj-${name.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`,
      name,
      rootPath: clean,
      monogram: deriveMonogram(name),
      accentColor: '#0891b2',
      marks: {},
    };
    this.state = {
      openProjects: [...this.state.openProjects, project],
      activeProjectId: project.id,
      recentProjects: [
        project,
        ...this.state.recentProjects.filter((p) => p.id !== project.id),
      ].slice(0, 20),
    };
    return project;
  }

  async closeProject(projectId: string): Promise<boolean> {
    const nextOpen = this.state.openProjects.filter((p) => p.id !== projectId);
    const removed = nextOpen.length < this.state.openProjects.length;
    this.state = {
      ...this.state,
      openProjects: nextOpen,
      activeProjectId:
        this.state.activeProjectId === projectId
          ? (nextOpen[0]?.id ?? null)
          : this.state.activeProjectId,
    };
    return removed;
  }

  async closeOtherProjects(keepProjectId: string): Promise<number> {
    const kept = this.state.openProjects.filter((p) => p.id === keepProjectId);
    const removed = this.state.openProjects.length - kept.length;
    this.state = {
      ...this.state,
      openProjects: kept,
      activeProjectId: kept[0]?.id ?? null,
    };
    return removed;
  }

  async closeAllProjects(): Promise<number> {
    const count = this.state.openProjects.length;
    this.state = { ...this.state, openProjects: [], activeProjectId: null };
    return count;
  }

  async renameProject(projectId: string, newName: string): Promise<ProjectMetadata> {
    const trimmed = newName.trim();
    if (!trimmed) {
      throw new Error('Project name must not be empty');
    }
    const monogram = deriveMonogram(trimmed);
    let updated: ProjectMetadata | null = null;
    const mapProject = (p: ProjectMetadata): ProjectMetadata => {
      if (p.id !== projectId) {
        return p;
      }
      updated = { ...p, name: trimmed, monogram };
      return updated;
    };
    this.state = {
      ...this.state,
      openProjects: this.state.openProjects.map(mapProject),
      recentProjects: this.state.recentProjects.map(mapProject),
    };
    if (!updated) {
      throw new Error(`Project not found: ${projectId}`);
    }
    return updated;
  }

  async removeRecentProject(projectId: string): Promise<WorkspaceState> {
    const trimmed = projectId.trim();
    if (!trimmed) {
      return this.state;
    }
    const nextRecent = this.state.recentProjects.filter((p) => p.id !== trimmed);
    if (nextRecent.length !== this.state.recentProjects.length) {
      this.state = {
        ...this.state,
        recentProjects: nextRecent,
      };
    }
    return this.state;
  }

  async clearRecentProjects(): Promise<WorkspaceState> {
    if (this.state.recentProjects.length > 0) {
      this.state = {
        ...this.state,
        recentProjects: [],
      };
    }
    return this.state;
  }

  async pruneMissingRecentProjects(): Promise<WorkspaceState> {
    const nextRecent = this.state.recentProjects.filter((p) =>
      this.directories.has(normalizePath(p.rootPath)),
    );
    if (nextRecent.length !== this.state.recentProjects.length) {
      this.state = {
        ...this.state,
        recentProjects: nextRecent,
      };
    }
    return this.state;
  }

  async markDirectory(
    projectId: string,
    relativeDir: string,
    mark: DirectoryMark | null,
  ): Promise<ProjectMetadata> {
    const cleanRel = relativeDir.replace(/\\/g, '/').replace(/^\/+|\/+$/g, '');
    let updated: ProjectMetadata | null = null;
    const mapProject = (p: ProjectMetadata): ProjectMetadata => {
      if (p.id !== projectId) {
        return p;
      }
      const nextMarks: Record<string, DirectoryMark> = { ...p.marks };
      if (mark === null) {
        delete nextMarks[cleanRel];
      } else {
        nextMarks[cleanRel] = mark;
      }
      updated = { ...p, marks: nextMarks };
      return updated;
    };
    this.state = {
      ...this.state,
      openProjects: this.state.openProjects.map(mapProject),
      recentProjects: this.state.recentProjects.map(mapProject),
    };
    if (!updated) {
      throw new Error(`Project not found: ${projectId}`);
    }
    return updated;
  }

  async readDirectoryTreeNode(
    projectRoot: string,
    dirPath: string,
    marks: Readonly<Record<string, DirectoryMark>>,
  ): Promise<readonly ProjectTreeNode[]> {
    const cleanRoot = normalizePath(projectRoot);
    const cleanDir = normalizePath(dirPath);
    const nodes: ProjectTreeNode[] = [];

    for (const dir of this.directories) {
      if (dir !== cleanDir && parentDirOf(dir) === cleanDir) {
        const name = baseNameOf(dir);
        const rel = dir.startsWith(`${cleanRoot}/`) ? dir.slice(cleanRoot.length + 1) : name;
        const mark =
          marks[rel] ??
          (name === 'node_modules' || name === 'target'
            ? 'libraryRoot'
            : name === 'dist'
              ? 'excluded'
              : null);
        const hasChildren =
          [...this.directories].some((d) => d !== dir && parentDirOf(d) === dir) ||
          [...this.files.keys()].some((f) => parentDirOf(f) === dir);
        nodes.push({
          name,
          path: dir,
          relativePath: rel,
          isDir: true,
          isSymlink: false,
          size: 0,
          fileKind: 'directory',
          extension: null,
          isHidden: name.startsWith('.'),
          isIgnored: name === '.git' || name === 'node_modules',
          isExcluded: mark === 'excluded',
          directoryMark: mark,
          hasChildren,
        });
      }
    }

    for (const [filePath, content] of this.files.entries()) {
      if (parentDirOf(filePath) === cleanDir) {
        const name = baseNameOf(filePath);
        const rel = filePath.startsWith(`${cleanRoot}/`)
          ? filePath.slice(cleanRoot.length + 1)
          : name;
        const dot = name.lastIndexOf('.');
        const extension = dot > 0 ? name.slice(dot + 1).toLowerCase() : null;
        nodes.push({
          name,
          path: filePath,
          relativePath: rel,
          isDir: false,
          isSymlink: false,
          size: content.length,
          fileKind: classifyFileKindFromName(name, false),
          extension,
          isHidden: name.startsWith('.'),
          isIgnored: false,
          isExcluded: false,
          directoryMark: null,
          hasChildren: false,
        });
      }
    }

    nodes.sort((a, b) => {
      if (a.isDir !== b.isDir) {
        return a.isDir ? -1 : 1;
      }
      return a.name.toLowerCase().localeCompare(b.name.toLowerCase());
    });
    return nodes;
  }

  async createFile(path: string, content = ''): Promise<void> {
    const clean = normalizePath(path);
    if (this.files.has(clean) || this.directories.has(clean)) {
      throw new Error(`Path already exists: ${clean}`);
    }
    this.ensureParents(parentDirOf(clean));
    this.files.set(clean, content);
    this.pushHistory(clean, content, 'save', 'Created file');
  }

  async writeFile(path: string, content: string): Promise<void> {
    const clean = normalizePath(path);
    this.ensureParents(parentDirOf(clean));
    this.files.set(clean, content);
    this.pushHistory(clean, content, 'save', 'Updated file');
  }

  async createDirectory(path: string): Promise<void> {
    const clean = normalizePath(path);
    if (this.files.has(clean) || this.directories.has(clean)) {
      throw new Error(`Path already exists: ${clean}`);
    }
    this.ensureParents(clean);
  }

  async renameEntry(from: string, to: string): Promise<void> {
    const cleanFrom = normalizePath(from);
    const cleanTo = normalizePath(to);
    if (this.files.has(cleanFrom)) {
      const content = this.files.get(cleanFrom) ?? '';
      this.files.delete(cleanFrom);
      this.files.set(cleanTo, content);
      this.pushHistory(cleanTo, content, 'rename', `Renamed from ${baseNameOf(cleanFrom)}`);
      return;
    }
    if (this.directories.has(cleanFrom)) {
      const prefix = `${cleanFrom}/`;
      const dirsToMove = [...this.directories].filter(
        (d) => d === cleanFrom || d.startsWith(prefix),
      );
      for (const d of dirsToMove) {
        this.directories.delete(d);
        this.directories.add(cleanTo + d.slice(cleanFrom.length));
      }
      const filesToMove = [...this.files.entries()].filter(([f]) => f.startsWith(prefix));
      for (const [f, content] of filesToMove) {
        this.files.delete(f);
        this.files.set(cleanTo + f.slice(cleanFrom.length), content);
      }
      return;
    }
    throw new Error(`Path not found: ${cleanFrom}`);
  }

  async copyEntry(from: string, to: string): Promise<void> {
    const cleanFrom = normalizePath(from);
    const cleanTo = normalizePath(to);
    if (this.files.has(cleanFrom)) {
      this.files.set(cleanTo, this.files.get(cleanFrom) ?? '');
      return;
    }
    if (this.directories.has(cleanFrom)) {
      const prefix = `${cleanFrom}/`;
      for (const d of [...this.directories]) {
        if (d === cleanFrom || d.startsWith(prefix)) {
          this.directories.add(cleanTo + d.slice(cleanFrom.length));
        }
      }
      for (const [f, content] of [...this.files.entries()]) {
        if (f.startsWith(prefix)) {
          this.files.set(cleanTo + f.slice(cleanFrom.length), content);
        }
      }
      return;
    }
    throw new Error(`Path not found: ${cleanFrom}`);
  }

  async moveEntry(from: string, to: string): Promise<void> {
    await this.renameEntry(from, to);
  }

  async deleteEntry(path: string, permanent: boolean): Promise<DeleteResult> {
    const clean = normalizePath(path);
    if (this.files.has(clean)) {
      const content = this.files.get(clean) ?? '';
      this.pushHistory(clean, content, 'delete', permanent ? 'Permanent delete' : 'Moved to trash');
      this.files.delete(clean);
      return {
        deletedPath: clean,
        permanent,
        trashPath: permanent ? undefined : `${parentDirOf(clean)}/.dc-trash/${baseNameOf(clean)}`,
      };
    }
    if (this.directories.has(clean)) {
      const prefix = `${clean}/`;
      for (const d of [...this.directories]) {
        if (d === clean || d.startsWith(prefix)) {
          this.directories.delete(d);
        }
      }
      for (const f of [...this.files.keys()]) {
        if (f.startsWith(prefix)) {
          this.files.delete(f);
        }
      }
      return {
        deletedPath: clean,
        permanent,
        trashPath: permanent ? undefined : `${parentDirOf(clean)}/.dc-trash/${baseNameOf(clean)}`,
      };
    }
    throw new Error(`Path not found: ${clean}`);
  }

  async copyPathReference(projectRoot: string, targetPath: string, line?: number): Promise<string> {
    const cleanRoot = normalizePath(projectRoot);
    const cleanTarget = normalizePath(targetPath);
    const rel = cleanTarget.startsWith(`${cleanRoot}/`)
      ? cleanTarget.slice(cleanRoot.length + 1)
      : cleanTarget;
    return line && line > 0 ? `${rel}:${line}` : rel;
  }

  async listHistorySnapshots(filePath: string): Promise<readonly HistorySnapshot[]> {
    const clean = normalizePath(filePath);
    return this.history
      .filter((entry) => entry.snapshot.filePath === clean)
      .map((entry) => entry.snapshot)
      .sort((a, b) => b.timestampMs - a.timestampMs);
  }

  async listProjectHistorySnapshots(
    projectRoot: string,
    limit = 500,
  ): Promise<readonly HistorySnapshot[]> {
    const cleanRoot = normalizePath(projectRoot).replace(/\/+$/, '');
    const prefix = cleanRoot ? `${cleanRoot}/` : '/';
    return this.history
      .filter(
        (entry) =>
          entry.snapshot.filePath === cleanRoot || entry.snapshot.filePath.startsWith(prefix),
      )
      .map((entry) => entry.snapshot)
      .sort((a, b) => b.timestampMs - a.timestampMs)
      .slice(0, limit);
  }

  async searchHistorySnapshots(
    scopePath: string,
    query: string,
    isProjectScope: boolean,
    limit = 500,
  ): Promise<readonly HistorySnapshot[]> {
    const cleanScope = normalizePath(scopePath).replace(/\/+$/, '');
    const prefix = cleanScope ? `${cleanScope}/` : '/';
    const needle = query.trim().toLowerCase();
    return this.history
      .filter((entry) => {
        const inScope = isProjectScope
          ? entry.snapshot.filePath === cleanScope || entry.snapshot.filePath.startsWith(prefix)
          : entry.snapshot.filePath === cleanScope;
        if (!inScope) {
          return false;
        }
        if (!needle) {
          return true;
        }
        return (
          (entry.snapshot.label?.toLowerCase().includes(needle) ?? false) ||
          entry.snapshot.filePath.toLowerCase().includes(needle) ||
          entry.snapshot.action.toLowerCase().includes(needle) ||
          entry.content.toLowerCase().includes(needle)
        );
      })
      .map((entry) => entry.snapshot)
      .sort((a, b) => b.timestampMs - a.timestampMs)
      .slice(0, limit);
  }

  async recordHistorySnapshot(
    filePath: string,
    content: string,
    action: HistoryAction = 'save',
    label?: string,
  ): Promise<HistorySnapshot> {
    this.pushHistory(filePath, content, action, label, Date.now());
    return this.history[this.history.length - 1].snapshot;
  }

  async putHistoryLabel(
    filePath: string,
    content: string,
    label: string,
  ): Promise<HistorySnapshot> {
    const cleanLabel = label.trim();
    if (!cleanLabel) {
      throw new Error('Local history label must not be empty');
    }
    return this.recordHistorySnapshot(filePath, content, 'label', cleanLabel);
  }

  async readHistorySnapshotContent(snapshotId: string): Promise<string> {
    const entry = this.history.find((item) => item.snapshot.id === snapshotId);
    if (!entry) {
      throw new Error(`Snapshot not found: ${snapshotId}`);
    }
    return entry.content;
  }

  async restoreHistorySnapshot(snapshotId: string, targetPath: string): Promise<HistorySnapshot> {
    const entry = this.history.find((item) => item.snapshot.id === snapshotId);
    if (!entry) {
      throw new Error(`Snapshot not found: ${snapshotId}`);
    }
    const cleanTarget = normalizePath(targetPath);
    const prevContent = this.files.get(cleanTarget);
    if (prevContent !== undefined && prevContent !== entry.content) {
      this.pushHistory(cleanTarget, prevContent, 'revert', 'Before revert', Date.now() - 1);
    }
    this.ensureParents(parentDirOf(cleanTarget));
    this.files.set(cleanTarget, entry.content);
    this.pushHistory(cleanTarget, entry.content, 'revert', 'Restored from Local History');
    return entry.snapshot;
  }

  async readCurrentFileContent(filePath: string): Promise<string | null> {
    const clean = normalizePath(filePath);
    return this.files.get(clean) ?? null;
  }

  private ensureParents(dir: string): void {
    if (!dir.trim()) {
      return;
    }
    const normalized = normalizePath(dir);
    const isWindowsDrive = /^[A-Za-z]:/.test(normalized);
    const parts = normalized.split('/').filter(Boolean);
    let current = '';
    for (let i = 0; i < parts.length; i += 1) {
      const part = parts[i];
      current = i === 0 && isWindowsDrive ? part : `${current}/${part}`;
      this.directories.add(current);
    }
  }

  private pushHistory(
    filePath: string,
    content: string,
    action: HistoryAction,
    label?: string,
    timestampMs = Date.now(),
  ): void {
    const clean = normalizePath(filePath);
    const seq = this.snapshotSeq++;
    const digest = `${seq.toString(16).padStart(8, '0')}${content.length
      .toString(16)
      .padStart(8, '0')}`.padEnd(64, '0');
    this.history.push({
      snapshot: {
        id: `snap-${timestampMs}-${seq}`,
        filePath: clean,
        timestampMs,
        action,
        label,
        sha256: digest,
        byteLen: content.length,
      },
      content,
    });
  }
}
