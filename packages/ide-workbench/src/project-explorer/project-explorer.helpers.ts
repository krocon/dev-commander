import { isRasterImagePath, isUnsupportedBinaryPath } from '@dev-commander/super-editor/core';
import {
  DirectoryMark,
  FileBadgeDescriptor,
  FileKind,
  GitFileStatus,
  ProjectTreeNode,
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

/** Drops every path that lies inside another path of the list, keeping the list order. */
export function withoutNestedPaths(paths: readonly string[]): string[] {
  const clean = paths.map((path) => normalizePath(path));
  return paths.filter((_, index) => {
    const path = clean[index];
    return !clean.some((other) => other !== path && path.startsWith(`${other}/`));
  });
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
