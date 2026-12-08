import { Injectable, computed, inject, signal } from '@angular/core';
import { isRasterImagePath, isUnsupportedBinaryPath } from '@dev-commander/super-editor';
import { SettingsStoreService } from '../settings/settings-store.service';
import {
  DeleteResult,
  DirectoryMark,
  FileBadgeDescriptor,
  FileKind,
  FlatTreeRow,
  FsChangeEvent,
  GitFileStatus,
  HistoryAction,
  HistorySnapshot,
  ProjectMetadata,
  ProjectTreeNode,
  WORKSPACE_BACKEND_API,
  WorkspaceBackendApi,
  WorkspaceState,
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

function normalizePath(path: string): string {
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

function baseNameOf(path: string): string {
  const clean = normalizePath(path);
  const idx = clean.lastIndexOf('/');
  return idx >= 0 ? clean.slice(idx + 1) : clean;
}

function deriveMonogram(name: string): string {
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

interface FakeHistoryEntry {
  readonly snapshot: HistorySnapshot;
  readonly content: string;
}

/**
 * In-memory browser fallback backend so `pnpm start` and Vitest tests run without Tauri.
 */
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

@Injectable({ providedIn: 'root' })
export class ProjectExplorerService {
  private readonly injectedBackend = inject(WORKSPACE_BACKEND_API, { optional: true });
  private readonly fallbackBackend = new BrowserWorkspaceBackendFake();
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
    const gitMap = this.gitStatusMap();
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

  async applyFsChanges(events: readonly FsChangeEvent[]): Promise<void> {
    const dirsToRefresh = new Set<string>();
    const loaded = this.childrenMap();

    for (const event of events) {
      const clean = normalizePath(event.path);
      const parent = parentDirOf(clean);
      if (loaded.has(parent)) {
        dirsToRefresh.add(parent);
      }
      if (loaded.has(clean)) {
        dirsToRefresh.add(clean);
      }
    }

    for (const dir of dirsToRefresh) {
      const project = this.findProjectForPath(dir);
      if (project) {
        await this.reloadDirectory(project.id, dir);
      }
    }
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

  private resolveGitStatus(
    node: ProjectTreeNode,
    gitMap: ReadonlyMap<string, GitFileStatus>,
  ): GitFileStatus {
    const normPath = normalizePath(node.path);
    const normRel = normalizePath(node.relativePath);
    const direct =
      gitMap.get(node.path) ??
      gitMap.get(normPath) ??
      gitMap.get(node.relativePath) ??
      gitMap.get(normRel);
    if (direct) {
      return direct;
    }
    // If an entire directory is reported untracked (e.g. `new-dir/`), propagate to descendants.
    for (const [key, status] of gitMap) {
      if (status !== 'untracked') {
        continue;
      }
      const prefix = key.endsWith('/') ? key : `${key}/`;
      if (normPath.startsWith(prefix) || (normRel.length > 0 && normRel.startsWith(prefix))) {
        return 'untracked';
      }
    }
    if (node.isIgnored || node.isExcluded) {
      return 'ignored';
    }
    return 'clean';
  }

  private collectMatchingDescendants(
    project: ProjectMetadata,
    parentPath: string,
    depth: number,
    query: string,
    childrenByPath: ReadonlyMap<string, readonly ProjectTreeNode[]>,
    expanded: ReadonlySet<string>,
    loading: ReadonlySet<string>,
    gitMap: ReadonlyMap<string, GitFileStatus>,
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
