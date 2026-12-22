import { InjectionToken } from '@angular/core';
import { LspDocumentSymbol } from '@dev-commander/ide-workbench/tokens';
import {
  LanguageId,
  StructureSymbol,
  SymbolKind,
  ViewportFrame,
} from '@dev-commander/super-editor/core';
import { IgnoreFileKindDto } from '../../core/backend/ide-backend.api';
import { BottomToolDescriptor, LeftToolDescriptor } from '../workbench.handles';

export interface PendingCreateIgnoreFile {
  readonly projectRoot: string;
  readonly projectId: string | null;
  readonly targetPath: string;
  readonly displayName: string;
  readonly isDir: boolean;
  readonly kind: IgnoreFileKindDto;
  readonly ignoreFileName: string;
  readonly ignoreFilePath: string;
  readonly relativeTarget: string;
}

export const LEFT_STRIPE_TOOLS: readonly LeftToolDescriptor[] = [
  {
    id: 'project',
    label: 'Project',
    ariaLabel: 'Project Explorer',
    tooltip: 'Project Explorer (Cmd+1)',
    icon: 'folder',
  },
  {
    id: 'commit',
    label: 'Commit',
    ariaLabel: 'Commit Changes',
    tooltip: 'Commit (Cmd+K)',
    icon: 'git-commit',
  },
  {
    id: 'structure',
    label: 'Outline',
    ariaLabel: 'Structure Outline',
    tooltip: 'Structure Outline (Cmd+7)',
    icon: 'structure',
  },
  {
    id: 'npm',
    label: 'pnpm',
    ariaLabel: 'npm and pnpm Scripts',
    tooltip: 'npm / pnpm Scripts',
    icon: 'npm',
  },
  {
    id: 'docker',
    label: 'Docker',
    ariaLabel: 'Docker and Registry Explorer',
    tooltip: 'Docker & Registry Explorer',
    icon: 'docker',
  },
  {
    id: 'tests',
    label: 'Tests',
    ariaLabel: 'Test Explorer and Coverage',
    tooltip: 'Test Explorer & Live Unit Testing (Cmd+4)',
    icon: 'flask',
  },
  {
    id: 'bookmarks',
    label: 'Marks',
    ariaLabel: 'Bookmarks',
    tooltip: 'Bookmarks',
    icon: 'bookmark',
  },
  {
    id: 'power-tools',
    label: 'Tools',
    ariaLabel: 'Power Tools (Scratches, SSR, TODOs, Timeline)',
    tooltip: 'Power Tools (Scratches, SSR, TODOs, Hierarchy, Timeline, Macros)',
    icon: 'layers',
  },
  {
    id: 'extensions',
    label: 'Ext',
    ariaLabel: 'Extensions and VS Code Importer',
    tooltip: 'Extensions & VS Code / WebStorm Importer (Cmd+Shift+X)',
    icon: 'puzzle',
  },
  {
    id: 'security',
    label: 'Security',
    ariaLabel: 'Security, Recovery and Diagnostics',
    tooltip: 'Security Center, Workspace Trust, Recovery & Diagnostics',
    icon: 'shield',
  },
  {
    id: 'analysis',
    label: 'Analysis',
    ariaLabel: 'Code Analysis, Metrics and Indexer',
    tooltip: 'Code Analysis, Complexity, Clones, Dead Code & Indexer',
    icon: 'activity',
  },
  {
    id: 'arch',
    label: 'Arch',
    ariaLabel: 'Architecture and Dependency Graph',
    tooltip: 'Architecture, Dependency Graph, Cycles & Impact Analysis',
    icon: 'network',
  },
  {
    id: 'marketplace',
    label: 'Market',
    ariaLabel: 'Plugin Marketplace and Extension Host',
    tooltip: 'Plugin Marketplace (Open VSX) & Sandboxed Extension Host',
    icon: 'store',
  },
];

export const BOTTOM_PRIMARY_TOOLS: readonly BottomToolDescriptor[] = [
  { id: 'git', label: 'Git', icon: 'git-branch' },
  { id: 'terminal', label: 'Terminal', icon: 'terminal' },
  { id: 'find', label: 'Find', icon: 'search' },
  { id: 'compare', label: 'Compare', icon: 'git-diff' },
  { id: 'problems', label: 'Problems', icon: 'warning' },
  { id: 'todo', label: 'TODO', icon: 'check-square' },
  { id: 'debug', label: 'Debug', icon: 'debug' },
  { id: 'services', label: 'Services', icon: 'server' },
  { id: 'agent-sessions', label: 'Agent Sessions', icon: 'layers' },
];

export const BOTTOM_OVERFLOW_TOOLS: readonly BottomToolDescriptor[] = [
  { id: 'web-studio', label: 'Web Studio', icon: 'globe' },
  { id: 'profiler', label: 'Profiler', icon: 'flame' },
  { id: 'remote', label: 'Remote / K8s', icon: 'cloud' },
];

export const EXPANDABLE_BOTTOM_PANELS = new Set<string>([
  'git',
  'compare',
  'agent-sessions',
  'web-studio',
  'profiler',
  'remote',
]);

export interface EditorFileTab {
  readonly id: string;
  readonly name: string;
  readonly path: string;
  readonly language: string;
  readonly lines: readonly { readonly text: string; readonly runnableScript?: string }[];
}

export const INITIAL_FILES: readonly EditorFileTab[] = [
  {
    id: 'package.json',
    name: 'package.json',
    path: 'dev-commander/package.json',
    language: 'JSON',
    lines: [
      { text: '{' },
      { text: '  "name": "dev-commander-mono",' },
      { text: '  "packageManager": "pnpm@10.25.0",' },
      { text: '  "scripts": {' },
      { text: '    "start": "pnpm --filter @dev-commander/ide start",', runnableScript: 'start' },
      {
        text: '    "tauri:dev": "pnpm --filter @dev-commander/ide tauri:dev",',
        runnableScript: 'tauri:dev',
      },
      { text: '    "build": "pnpm --filter @dev-commander/ide build",', runnableScript: 'build' },
      { text: '    "test": "pnpm --filter @dev-commander/ide test",', runnableScript: 'test' },
      {
        text: '    "rust:lint": "cargo clippy --workspace --all-targets -- -D warnings",',
        runnableScript: 'rust:lint',
      },
      {
        text: '    "check": "pnpm format:check && pnpm lint && pnpm test && pnpm build && pnpm rust:test"',
        runnableScript: 'check',
      },
      { text: '  }' },
      { text: '}' },
    ],
  },
  {
    id: 'Cargo.toml',
    name: 'Cargo.toml',
    path: 'dev-commander/Cargo.toml',
    language: 'TOML / Rust',
    lines: [
      { text: '[workspace]' },
      { text: 'members = [' },
      { text: '  "crates/dc-core",' },
      { text: '  "crates/dc-editor-core",' },
      { text: '  "crates/dc-diff",' },
      { text: '  "crates/dc-git",' },
      { text: '  "crates/dc-shell",' },
      { text: '  "apps/ide/src-tauri",' },
      { text: ']' },
      { text: 'resolver = "2"' },
    ],
  },
  {
    id: 'app.ts',
    name: 'app.ts',
    path: 'dev-commander/apps/ide/src/app/app.ts',
    language: 'TypeScript (Angular 22)',
    lines: [
      { text: "import { Component, computed, inject, signal } from '@angular/core';" },
      { text: "import { ThemeService, LayoutService } from '@dev-commander/ui-kit';" },
      { text: '' },
      { text: '// Zoneless Angular 22 + Tauri 2 + Rust Super-Editor workbench' },
      { text: 'export class App {' },
      { text: '  readonly themeService = inject(ThemeService);' },
      { text: '  readonly layoutService = inject(LayoutService);' },
      { text: '}' },
    ],
  },
  {
    id: 'query.sql',
    name: 'query.sql',
    path: 'dev-commander/sql/workspace_metrics.sql',
    language: 'SQL',
    lines: [
      { text: 'SELECT module_name, language, crate_name, standalone_ready' },
      { text: 'FROM workspace_modules' },
      { text: "WHERE phase = 'stage-1'" },
      { text: 'ORDER BY priority ASC;' },
    ],
  },
];

export const DEFAULT_SCRIPTS = [
  'start',
  'tauri:dev',
  'build',
  'test',
  'lint',
  'format:check',
  'rust:fmt',
  'rust:lint',
  'rust:test',
  'check',
] as const;

export const LANGUAGE_DISPLAY_LABELS: Readonly<Record<LanguageId, string>> = {
  plainText: 'Plain Text',
  javaScript: 'JavaScript',
  typeScript: 'TypeScript',
  java: 'Java',
  rust: 'Rust',
  python: 'Python',
  sql: 'SQL',
  json: 'JSON',
  xml: 'XML',
  html: 'HTML',
  css: 'CSS',
  markdown: 'Markdown',
  dockerfile: 'Dockerfile',
  toml: 'TOML',
  yaml: 'YAML',
  http: 'HTTP',
  shell: 'Shell',
  svelte: 'Svelte',
  go: 'Go',
  c: 'C',
  cpp: 'C++',
  cSharp: 'C#',
  php: 'PHP',
  ruby: 'Ruby',
  kotlin: 'Kotlin',
  swift: 'Swift',
  bash: 'Bash',
  vue: 'Vue',
  graphQl: 'GraphQL',
  lua: 'Lua',
  zig: 'Zig',
  hcl: 'Terraform / HCL',
  protobuf: 'Protobuf',
};

/** Extracts a readable message from a rejected backend call (`DcError` DTO, `Error`, or string). */
export function describeBackendError(err: unknown): string {
  if (typeof err === 'string') {
    return err;
  }
  if (err && typeof err === 'object' && 'message' in err) {
    const message = (err as { message?: unknown }).message;
    return typeof message === 'string' ? message : '';
  }
  return '';
}

/** True when the backend refused an action because the workspace folder is not trusted. */
export function isRestrictedModeError(err: unknown): boolean {
  return /restricted mode/i.test(describeBackendError(err));
}

/**
 * Short signature of a text (length plus 32-bit FNV-1a hash), to remember what a file held
 * without keeping its content.
 */
export function contentSignature(text: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    hash = Math.imul(hash ^ text.charCodeAt(i), 0x01000193);
  }
  return `${text.length}:${(hash >>> 0).toString(16)}`;
}

export function basenameOf(path: string): string {
  const norm = path.replace(/\\/g, '/').replace(/\/+$/, '');
  const idx = norm.lastIndexOf('/');
  return idx >= 0 ? norm.slice(idx + 1) : norm;
}

export function resolvePath(base: string, target: string): string {
  const normTarget = target.replace(/\\/g, '/');
  if (normTarget.startsWith('/') || /^[A-Za-z]:\//.test(normTarget)) {
    return target;
  }
  const cleanBase = base.replace(/\\/g, '/').replace(/\/+$/, '');
  return `${cleanBase}/${normTarget.replace(/^\.\//, '')}`;
}

export interface ExternalFileChangeSource {
  readDiskContent(path: string): Promise<string | null> | string | null;
  writeDiskContent?(path: string, content: string): Promise<void> | void;
  subscribe?(onChange: (paths: readonly string[]) => void): () => void;
}

/**
 * Optional DI source for external disk synchronization (defaults to `null` in production,
 * where real Tauri filesystem watcher events and `IdeBackendApi.readTextFile` are used).
 * Unit tests can provide a controlled fake via `TestBed` without any global window hooks.
 */
export const EXTERNAL_FILE_CHANGE_SOURCE = new InjectionToken<ExternalFileChangeSource | null>(
  'EXTERNAL_FILE_CHANGE_SOURCE',
  { providedIn: 'root', factory: () => null },
);

export function isPathInsideProjectRoot(
  rootPath: string | null | undefined,
  candidatePath: string | null | undefined,
): boolean {
  if (!rootPath || !candidatePath) {
    return false;
  }
  const normRoot = rootPath.replace(/\\/g, '/').replace(/\/+$/, '');
  const normCandidate = candidatePath.replace(/\\/g, '/');
  if (!normRoot || !normCandidate) {
    return false;
  }
  const isWinDrive = /^[a-zA-Z]:/.test(normRoot) || /^[a-zA-Z]:/.test(normCandidate);
  const rootCmp = isWinDrive ? normRoot.toLowerCase() : normRoot;
  const candCmp = isWinDrive ? normCandidate.toLowerCase() : normCandidate;
  return candCmp === rootCmp || candCmp.startsWith(`${rootCmp}/`);
}

export function sameProjectRoot(a: string, b: string): boolean {
  const normA = a.trim().replace(/\\/g, '/').replace(/\/+$/, '');
  const normB = b.trim().replace(/\\/g, '/').replace(/\/+$/, '');
  if (!normA || !normB) {
    return false;
  }
  const isWinDrive = /^[a-zA-Z]:/.test(normA) || /^[a-zA-Z]:/.test(normB);
  return isWinDrive ? normA.toLowerCase() === normB.toLowerCase() : normA === normB;
}

export function toRelativeRepoPath(
  rawPath: string | null | undefined,
  repoRoot: string | null | undefined,
): string | null {
  if (!rawPath) {
    return null;
  }
  const normPath = rawPath.replace(/\\/g, '/');
  const normRoot = (repoRoot ?? '').replace(/\\/g, '/').replace(/\/+$/, '');
  if (normRoot) {
    const isWindowsDrive = /^[a-zA-Z]:\//.test(normRoot) || /^[a-zA-Z]:\//.test(normPath);
    if (isWindowsDrive) {
      if (normPath.toLowerCase().startsWith(`${normRoot.toLowerCase()}/`)) {
        return normPath.slice(normRoot.length + 1);
      }
    } else if (normPath.startsWith(`${normRoot}/`)) {
      return normPath.slice(normRoot.length + 1);
    }
  }
  if (normPath.startsWith('/') || /^[a-zA-Z]:\//.test(normPath)) {
    return null;
  }
  return normPath;
}

export function quoteShellArg(arg: string): string {
  if (/^[A-Za-z0-9_./:@%+=,-]+$/.test(arg)) {
    return arg;
  }
  return `'${arg.replace(/'/g, `'\\''`)}'`;
}

export function buildRunFileCommand(
  filePath: string,
): { readonly command: string } | { readonly error: string } {
  const trimmed = filePath.trim();
  if (!trimmed) {
    return { error: 'Cannot run an empty file path.' };
  }
  const lower = trimmed.toLowerCase();
  const quoted = quoteShellArg(trimmed);
  if (lower.endsWith('.js') || lower.endsWith('.mjs') || lower.endsWith('.cjs')) {
    return { command: `node ${quoted}` };
  }
  if (lower.endsWith('.ts') || lower.endsWith('.mts') || lower.endsWith('.cts')) {
    return { command: `npx tsx ${quoted}` };
  }
  if (lower.endsWith('.sh') || lower.endsWith('.bash') || lower.endsWith('.zsh')) {
    return { command: `sh ${quoted}` };
  }
  if (lower.endsWith('.py')) {
    return { command: `python3 ${quoted}` };
  }
  if (lower.endsWith('.rs')) {
    return { command: 'cargo run' };
  }
  return { error: `No default runner configured for "${basenameOf(trimmed)}".` };
}

export function computeZoomAdjustedDockSize(
  startSizePx: number,
  pointerDeltaPx: number,
  uiZoomPercent: number,
): number {
  const zoomFactor = Number.isFinite(uiZoomPercent) && uiZoomPercent > 0 ? uiZoomPercent / 100 : 1;
  return Math.round(startSizePx + pointerDeltaPx / zoomFactor);
}

export function mapLspDocumentSymbolKind(kind: number): SymbolKind {
  switch (kind) {
    case 2:
    case 3:
      return 'module';
    case 5:
      return 'class';
    case 6:
    case 9:
      return 'method';
    case 7:
      return 'property';
    case 8:
      return 'field';
    case 10:
      return 'enum';
    case 11:
      return 'interface';
    case 12:
      return 'function';
    case 13:
      return 'variable';
    case 14:
      return 'constant';
    case 23:
      return 'struct';
    default:
      return 'function';
  }
}

export function mapLspDocSymbolToStructure(sym: LspDocumentSymbol): StructureSymbol {
  return {
    kind: mapLspDocumentSymbolKind(sym.kind),
    name: sym.name,
    signature: sym.detail ?? null,
    startLine: sym.range.start.line,
    endLine: sym.range.end.line,
    children: sym.children.map(mapLspDocSymbolToStructure),
  };
}

export function bind<T extends object, K extends keyof T>(target: T, key: K): T[K] {
  const fn = target[key] as unknown as (...args: never[]) => unknown;
  return fn.bind(target) as unknown as T[K];
}

export function isFocusInsideFindPanel(): boolean {
  if (typeof document === 'undefined') {
    return false;
  }
  const active = document.activeElement;
  return Boolean(active && active instanceof Element && active.closest('dc-find-in-files'));
}

export function buildFrameSelectionSignature(bufferId: string, frame: ViewportFrame): string {
  const ranges: string[] = [];
  for (const caret of frame.carets) {
    if (caret.anchor.line !== caret.head.line || caret.anchor.column !== caret.head.column) {
      ranges.push(
        `${caret.anchor.line}:${caret.anchor.column}-${caret.head.line}:${caret.head.column}`,
      );
    }
  }
  return ranges.length > 0 ? `${bufferId}|${ranges.join(',')}` : '';
}
