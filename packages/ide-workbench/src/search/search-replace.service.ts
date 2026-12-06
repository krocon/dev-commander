import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';

export type SearchScope =
  | { readonly kind: 'project' }
  | { readonly kind: 'directory'; readonly value: string }
  | { readonly kind: 'openFiles'; readonly value: readonly string[] };

export type SearchScopeKind = SearchScope['kind'];

export interface WorkspaceSearchOptions {
  readonly query: string;
  readonly caseSensitive: boolean;
  readonly wholeWord: boolean;
  readonly regex: boolean;
  readonly fileMasks: readonly string[];
  readonly scope: SearchScope;
  readonly maxResults: number;
}

export interface WorkspaceSearchHit {
  readonly filePath: string;
  readonly relPath: string;
  readonly lineNumber: number;
  readonly column: number;
  readonly endColumn: number;
  readonly lineText: string;
  readonly matchedText: string;
}

export interface WorkspaceSearchStats {
  readonly totalHits: number;
  readonly filesSearched: number;
  readonly filesWithHits: number;
  readonly truncated: boolean;
  readonly cancelled: boolean;
}

export interface ReplacePreviewItem {
  readonly filePath: string;
  readonly relPath: string;
  readonly matchCount: number;
  readonly sampleBefore: string;
  readonly sampleAfter: string;
}

export interface ReplaceSummary {
  readonly filesModified: number;
  readonly totalReplacements: number;
  readonly skippedFiles: number;
  readonly cancelled: boolean;
  readonly historySnapshotIds: readonly string[];
  readonly items: readonly ReplacePreviewItem[];
}

export interface WorkspaceFileEntry {
  readonly filePath: string;
  readonly relPath: string;
  readonly fileName: string;
  readonly score: number;
}

export type SymbolKind =
  'class' | 'interface' | 'function' | 'method' | 'struct' | 'enum' | 'const' | 'component';

export interface WorkspaceSymbolEntry {
  readonly id: string;
  readonly name: string;
  readonly kind: SymbolKind;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly column: number;
  readonly containerName?: string;
}

export interface BookmarkEntry {
  readonly id: string;
  readonly filePath: string;
  readonly line: number;
  readonly mnemonic?: string;
  readonly description: string;
  readonly createdAtMs: number;
}

export interface NavigationLocation {
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly column: number;
  readonly label?: string;
  readonly timestampMs: number;
}

export interface RecentFileEntry {
  readonly filePath: string;
  readonly relPath: string;
  readonly fileName: string;
  readonly lastOpenedMs: number;
}

export interface FileContextSnippet {
  readonly filePath: string;
  readonly startLine: number;
  readonly lines: readonly {
    readonly lineNumber: number;
    readonly text: string;
  }[];
}

export interface WorkspaceSearchApi {
  readonly isBrowserFake?: boolean;
  searchWorkspace(
    rootPath: string,
    options: WorkspaceSearchOptions,
    onHit?: (hit: WorkspaceSearchHit) => void,
    signal?: AbortSignal,
  ): Promise<WorkspaceSearchStats>;
  previewReplaceInFiles(
    rootPath: string,
    options: WorkspaceSearchOptions,
    replacement: string,
  ): Promise<readonly ReplacePreviewItem[]>;
  replaceInFiles(
    rootPath: string,
    options: WorkspaceSearchOptions,
    replacement: string,
    selectedFiles?: readonly string[],
  ): Promise<ReplaceSummary>;
  listWorkspaceFiles(
    rootPath: string,
    query: string,
    limit?: number,
  ): Promise<readonly WorkspaceFileEntry[]>;
  listWorkspaceSymbols?(
    rootPath: string,
    query: string,
    limit?: number,
  ): Promise<readonly WorkspaceSymbolEntry[]>;
  readFileContext?(
    filePath: string,
    lineNumber: number,
    radius?: number,
  ): Promise<FileContextSnippet | null>;
  listBookmarks(): Promise<readonly BookmarkEntry[]>;
  toggleBookmark(
    filePath: string,
    line: number,
    description?: string,
  ): Promise<BookmarkEntry | null>;
  setBookmarkMnemonic(bookmarkId: string, mnemonic: string | null): Promise<BookmarkEntry>;
  removeBookmark(bookmarkId: string): Promise<boolean>;
}

export const WORKSPACE_SEARCH_API = new InjectionToken<WorkspaceSearchApi>(
  'DC_WORKSPACE_SEARCH_API',
);

const DEFAULT_ROOT = '/workspace/dev-commander';
const MAX_HISTORY_ENTRIES = 100;
const MAX_RECENT_FILES = 50;

export function parseFileMasks(raw: string): readonly string[] {
  return raw
    .split(/[,;]/)
    .map((part) => part.trim())
    .filter((part) => part.length > 0);
}

function normalizePath(path: string): string {
  return path.replace(/\\/g, '/').replace(/\/+$/, '') || '/';
}

function baseNameOf(path: string): string {
  const clean = normalizePath(path);
  const idx = clean.lastIndexOf('/');
  return idx >= 0 ? clean.slice(idx + 1) : clean;
}

function escapeRegExp(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function globToRegExp(glob: string): RegExp {
  const clean = glob.replace(/\\/g, '/');
  let pattern = '^';
  for (let i = 0; i < clean.length; i++) {
    const ch = clean[i];
    if (ch === '*') {
      if (clean[i + 1] === '*') {
        i++;
        if (clean[i + 1] === '/') {
          pattern += '(?:.*/)?';
          i++;
        } else {
          pattern += '.*';
        }
      } else {
        pattern += '[^/]*';
      }
    } else if (ch === '?') {
      pattern += '[^/]';
    } else if ('.+()|^${}[]\\'.includes(ch)) {
      pattern += `\\${ch}`;
    } else {
      pattern += ch;
    }
  }
  pattern += '$';
  return new RegExp(pattern, 'i');
}

function matchesFileMasks(relPath: string, masks: readonly string[]): boolean {
  const tokens = masks.flatMap((m) => parseFileMasks(m));
  if (tokens.length === 0) {
    return true;
  }
  const cleanRel = relPath.replace(/\\/g, '/');
  const fileName = baseNameOf(cleanRel);
  const includes: { readonly regex: RegExp; readonly fullPath: boolean }[] = [];
  const excludes: { readonly regex: RegExp; readonly fullPath: boolean }[] = [];

  for (const token of tokens) {
    const isExclude = token.startsWith('!');
    const glob = isExclude ? token.slice(1).trim() : token;
    if (!glob) {
      continue;
    }
    const entry = { regex: globToRegExp(glob), fullPath: glob.includes('/') };
    if (isExclude) {
      excludes.push(entry);
    } else {
      includes.push(entry);
    }
  }

  const testEntry = (entry: { readonly regex: RegExp; readonly fullPath: boolean }): boolean =>
    entry.fullPath
      ? entry.regex.test(cleanRel)
      : entry.regex.test(fileName) || entry.regex.test(cleanRel);

  if (excludes.some(testEntry)) {
    return false;
  }
  if (includes.length === 0) {
    return true;
  }
  return includes.some(testEntry);
}

function buildSearchRegExp(options: WorkspaceSearchOptions): RegExp {
  if (!options.query) {
    throw new Error('Search query must not be empty');
  }
  const base = options.regex ? options.query : escapeRegExp(options.query);
  const source = options.wholeWord ? `\\b(?:${base})\\b` : base;
  const flags = options.caseSensitive ? 'g' : 'gi';
  return new RegExp(source, flags);
}

function fuzzyMatchScore(query: string, primary: string, secondary: string): number {
  const q = query.trim().toLowerCase();
  if (!q) {
    return 1;
  }
  const p = primary.toLowerCase();
  const s = secondary.toLowerCase();
  if (p === q) return 10_000;
  if (p.startsWith(q)) return 6_000 - p.length;
  const pIdx = p.indexOf(q);
  if (pIdx >= 0) return 4_000 - pIdx * 10 - p.length;
  const sIdx = s.indexOf(q);
  if (sIdx >= 0) return 2_500 - sIdx * 5 - s.length;

  let qi = 0;
  let consecutive = 0;
  let score = 0;
  for (let i = 0; i < s.length && qi < q.length; i++) {
    if (s[i] === q[qi]) {
      qi++;
      consecutive++;
      score += 12 + consecutive * 6;
    } else {
      consecutive = 0;
    }
  }
  return qi === q.length ? score : 0;
}

function normalizeMnemonic(mnemonic: string | null): string | undefined {
  if (mnemonic === null) {
    return undefined;
  }
  const trimmed = mnemonic.trim().toUpperCase();
  if (trimmed.length === 0) {
    return undefined;
  }
  if (trimmed.length !== 1 || !/^[0-9A-Z]$/.test(trimmed)) {
    throw new Error(`Bookmark mnemonic must be 0-9 or A-Z, got '${mnemonic}'`);
  }
  return trimmed;
}

function sortBookmarks(entries: readonly BookmarkEntry[]): BookmarkEntry[] {
  return [...entries].sort((a, b) => {
    if (a.mnemonic && b.mnemonic) {
      return a.mnemonic.localeCompare(b.mnemonic);
    }
    if (a.mnemonic) return -1;
    if (b.mnemonic) return 1;
    const byPath = a.filePath.localeCompare(b.filePath);
    return byPath !== 0 ? byPath : a.line - b.line;
  });
}

/**
 * In-memory browser fallback backend so `pnpm start` and Vitest tests run without Tauri.
 */
export class BrowserWorkspaceSearchFake implements WorkspaceSearchApi {
  readonly isBrowserFake = true;
  private readonly files = new Map<string, string>();
  private readonly symbols: WorkspaceSymbolEntry[] = [];
  private bookmarks: BookmarkEntry[] = [];
  private bookmarkSeq = 1;
  private snapshotSeq = 1;

  constructor(private readonly rootPath = DEFAULT_ROOT) {
    const seedFiles: readonly [string, string][] = [
      [
        'apps/ide/src/app/app.ts',
        [
          "import { Component, signal } from '@angular/core';",
          '',
          '@Component({ selector: "dc-root" })',
          'export class App {',
          '  readonly title = signal("Dev Commander");',
          '  openFindInFiles(): void {',
          '    this.title.set("Find in Files");',
          '  }',
          '}',
        ].join('\n'),
      ],
      [
        'packages/ide-workbench/src/search/search-replace.service.ts',
        [
          "import { Injectable, signal } from '@angular/core';",
          '',
          '@Injectable({ providedIn: "root" })',
          'export class SearchReplaceService {',
          '  readonly query = signal("");',
          '  searchWorkspace(): void {}',
          '}',
        ].join('\n'),
      ],
      [
        'packages/ide-workbench/src/search/search-replace.spec.ts',
        [
          "import { SearchReplaceService } from './search-replace.service';",
          '',
          'describe("SearchReplaceService", () => {',
          '  it("searches workspace query", () => {});',
          '});',
        ].join('\n'),
      ],
      [
        'crates/dc-core/src/search.rs',
        [
          'pub struct WorkspaceSearchOptions {',
          '    pub query: String,',
          '}',
          '',
          'pub fn search_workspace() -> usize {',
          '    0',
          '}',
        ].join('\n'),
      ],
      [
        'crates/dc-core/src/bookmarks.rs',
        [
          'pub struct BookmarkStore {',
          '    pub file_name: String,',
          '}',
          '',
          'pub fn toggle_bookmark() -> bool {',
          '    true',
          '}',
        ].join('\n'),
      ],
    ];

    for (const [rel, content] of seedFiles) {
      this.files.set(`${this.rootPath}/${rel}`, content);
    }

    this.symbols.push(
      {
        id: 'sym-app',
        name: 'App',
        kind: 'component',
        filePath: `${this.rootPath}/apps/ide/src/app/app.ts`,
        relPath: 'apps/ide/src/app/app.ts',
        line: 4,
        column: 14,
      },
      {
        id: 'sym-open-find',
        name: 'openFindInFiles',
        kind: 'method',
        filePath: `${this.rootPath}/apps/ide/src/app/app.ts`,
        relPath: 'apps/ide/src/app/app.ts',
        line: 6,
        column: 3,
        containerName: 'App',
      },
      {
        id: 'sym-search-svc',
        name: 'SearchReplaceService',
        kind: 'class',
        filePath: `${this.rootPath}/packages/ide-workbench/src/search/search-replace.service.ts`,
        relPath: 'packages/ide-workbench/src/search/search-replace.service.ts',
        line: 4,
        column: 14,
      },
      {
        id: 'sym-search-rs',
        name: 'search_workspace',
        kind: 'function',
        filePath: `${this.rootPath}/crates/dc-core/src/search.rs`,
        relPath: 'crates/dc-core/src/search.rs',
        line: 5,
        column: 8,
      },
      {
        id: 'sym-bookmark-store',
        name: 'BookmarkStore',
        kind: 'struct',
        filePath: `${this.rootPath}/crates/dc-core/src/bookmarks.rs`,
        relPath: 'crates/dc-core/src/bookmarks.rs',
        line: 1,
        column: 12,
      },
    );

    const now = Date.now();
    this.bookmarks = [
      {
        id: 'bm-seed-1',
        filePath: `${this.rootPath}/apps/ide/src/app/app.ts`,
        line: 4,
        mnemonic: '1',
        description: 'IDE root component',
        createdAtMs: now - 120_000,
      },
      {
        id: 'bm-seed-2',
        filePath: `${this.rootPath}/crates/dc-core/src/search.rs`,
        line: 5,
        mnemonic: 'S',
        description: 'Workspace search entrypoint',
        createdAtMs: now - 60_000,
      },
      {
        id: 'bm-seed-3',
        filePath: `${this.rootPath}/crates/dc-core/src/bookmarks.rs`,
        line: 5,
        description: 'Bookmark toggle logic',
        createdAtMs: now - 30_000,
      },
    ];
  }

  setFileContent(relOrAbsPath: string, content: string): void {
    const abs = relOrAbsPath.startsWith('/')
      ? normalizePath(relOrAbsPath)
      : `${this.rootPath}/${relOrAbsPath.replace(/^\/+/, '')}`;
    this.files.set(abs, content);
  }

  getFileContent(relOrAbsPath: string): string | undefined {
    const abs = relOrAbsPath.startsWith('/')
      ? normalizePath(relOrAbsPath)
      : `${this.rootPath}/${relOrAbsPath.replace(/^\/+/, '')}`;
    return this.files.get(abs);
  }

  async searchWorkspace(
    rootPath: string,
    options: WorkspaceSearchOptions,
    onHit?: (hit: WorkspaceSearchHit) => void,
    abortSignal?: AbortSignal,
  ): Promise<WorkspaceSearchStats> {
    const cleanRoot = normalizePath(rootPath || this.rootPath);
    const regex = buildSearchRegExp(options);
    const maxResults = options.maxResults > 0 ? options.maxResults : 2_000;

    let totalHits = 0;
    let filesSearched = 0;
    let filesWithHits = 0;
    let truncated = false;
    let cancelled = false;

    for (const [filePath, content] of this.scopedFiles(cleanRoot, options.scope)) {
      if (abortSignal?.aborted) {
        cancelled = true;
        break;
      }
      const relPath = this.toRelPath(cleanRoot, filePath);
      if (!matchesFileMasks(relPath, options.fileMasks)) {
        continue;
      }
      filesSearched++;
      let fileMatched = false;
      const lines = content.split('\n');
      for (let lineIdx = 0; lineIdx < lines.length; lineIdx++) {
        if (abortSignal?.aborted) {
          cancelled = true;
          break;
        }
        const line = lines[lineIdx].replace(/\r$/, '');
        regex.lastIndex = 0;
        let match: RegExpExecArray | null = regex.exec(line);
        while (match !== null) {
          if (totalHits >= maxResults) {
            truncated = true;
            break;
          }
          const matchedText = match[0];
          const startCol = match.index + 1;
          const endCol = startCol + matchedText.length;
          if (!fileMatched) {
            fileMatched = true;
            filesWithHits++;
          }
          totalHits++;
          onHit?.({
            filePath,
            relPath,
            lineNumber: lineIdx + 1,
            column: startCol,
            endColumn: endCol,
            lineText: line,
            matchedText,
          });
          if (matchedText.length === 0) {
            regex.lastIndex++;
          }
          match = regex.exec(line);
        }
        if (truncated || cancelled) {
          break;
        }
      }
      if (truncated || cancelled) {
        break;
      }
    }

    return { totalHits, filesSearched, filesWithHits, truncated, cancelled };
  }

  async previewReplaceInFiles(
    rootPath: string,
    options: WorkspaceSearchOptions,
    replacement: string,
  ): Promise<readonly ReplacePreviewItem[]> {
    const cleanRoot = normalizePath(rootPath || this.rootPath);
    const regex = buildSearchRegExp(options);
    const items: ReplacePreviewItem[] = [];

    for (const [filePath, content] of this.scopedFiles(cleanRoot, options.scope)) {
      const relPath = this.toRelPath(cleanRoot, filePath);
      if (!matchesFileMasks(relPath, options.fileMasks)) {
        continue;
      }
      const preview = this.buildPreviewItem(
        filePath,
        relPath,
        content,
        regex,
        replacement,
        options.regex,
      );
      if (preview) {
        items.push(preview);
      }
    }
    return items;
  }

  async replaceInFiles(
    rootPath: string,
    options: WorkspaceSearchOptions,
    replacement: string,
    selectedFiles?: readonly string[],
  ): Promise<ReplaceSummary> {
    const cleanRoot = normalizePath(rootPath || this.rootPath);
    const regex = buildSearchRegExp(options);
    const selectedSet = selectedFiles ? new Set(selectedFiles.map((f) => normalizePath(f))) : null;

    let filesModified = 0;
    let totalReplacements = 0;
    let skippedFiles = 0;
    const historySnapshotIds: string[] = [];
    const items: ReplacePreviewItem[] = [];

    for (const [filePath, content] of this.scopedFiles(cleanRoot, options.scope)) {
      const relPath = this.toRelPath(cleanRoot, filePath);
      if (!matchesFileMasks(relPath, options.fileMasks)) {
        continue;
      }
      const preview = this.buildPreviewItem(
        filePath,
        relPath,
        content,
        regex,
        replacement,
        options.regex,
      );
      if (!preview) {
        continue;
      }
      if (selectedSet && !selectedSet.has(normalizePath(filePath)) && !selectedSet.has(relPath)) {
        skippedFiles++;
        continue;
      }

      const replaced = options.regex
        ? content.replace(regex, replacement)
        : content.replace(regex, () => replacement);
      if (replaced !== content) {
        this.files.set(filePath, replaced);
        filesModified++;
        totalReplacements += preview.matchCount;
        historySnapshotIds.push(`snap-batch-${this.snapshotSeq++}`);
        items.push(preview);
      }
    }

    return {
      filesModified,
      totalReplacements,
      skippedFiles,
      cancelled: false,
      historySnapshotIds,
      items,
    };
  }

  async listWorkspaceFiles(
    rootPath: string,
    query: string,
    limit = 200,
  ): Promise<readonly WorkspaceFileEntry[]> {
    const cleanRoot = normalizePath(rootPath || this.rootPath);
    const entries: WorkspaceFileEntry[] = [];
    for (const filePath of this.files.keys()) {
      const relPath = this.toRelPath(cleanRoot, filePath);
      const fileName = baseNameOf(filePath);
      const score = fuzzyMatchScore(query, fileName, relPath);
      if (score > 0) {
        entries.push({ filePath, relPath, fileName, score });
      }
    }
    entries.sort(
      (a, b) =>
        b.score - a.score ||
        a.relPath.length - b.relPath.length ||
        a.relPath.localeCompare(b.relPath),
    );
    return entries.slice(0, Math.max(1, limit));
  }

  async listWorkspaceSymbols(
    _rootPath: string,
    query: string,
    limit = 100,
  ): Promise<readonly WorkspaceSymbolEntry[]> {
    const ranked = this.symbols
      .map((sym) => ({
        sym,
        score: fuzzyMatchScore(query, sym.name, `${sym.containerName ?? ''} ${sym.relPath}`),
      }))
      .filter((item) => item.score > 0)
      .sort((a, b) => b.score - a.score || a.sym.name.localeCompare(b.sym.name));
    return ranked.slice(0, Math.max(1, limit)).map((item) => item.sym);
  }

  async readFileContext(
    filePath: string,
    lineNumber: number,
    radius = 3,
  ): Promise<FileContextSnippet | null> {
    const content = this.files.get(normalizePath(filePath));
    if (content === undefined) {
      return null;
    }
    const allLines = content.split('\n');
    const startLine = Math.max(1, lineNumber - radius);
    const endLine = Math.min(allLines.length, lineNumber + radius);
    const lines: { readonly lineNumber: number; readonly text: string }[] = [];
    for (let ln = startLine; ln <= endLine; ln++) {
      lines.push({ lineNumber: ln, text: (allLines[ln - 1] ?? '').replace(/\r$/, '') });
    }
    return { filePath, startLine, lines };
  }

  async listBookmarks(): Promise<readonly BookmarkEntry[]> {
    return sortBookmarks(this.bookmarks);
  }

  async toggleBookmark(
    filePath: string,
    line: number,
    description = '',
  ): Promise<BookmarkEntry | null> {
    const clean = normalizePath(filePath);
    const existingIdx = this.bookmarks.findIndex((b) => b.filePath === clean && b.line === line);
    if (existingIdx >= 0) {
      this.bookmarks = this.bookmarks.filter((_, idx) => idx !== existingIdx);
      return null;
    }
    const created: BookmarkEntry = {
      id: `bm-fake-${this.bookmarkSeq++}`,
      filePath: clean,
      line,
      description: description.trim(),
      createdAtMs: Date.now(),
    };
    this.bookmarks = sortBookmarks([...this.bookmarks, created]);
    return created;
  }

  async setBookmarkMnemonic(bookmarkId: string, mnemonic: string | null): Promise<BookmarkEntry> {
    const normalized = normalizeMnemonic(mnemonic);
    const target = this.bookmarks.find((b) => b.id === bookmarkId);
    if (!target) {
      throw new Error(`Bookmark not found: ${bookmarkId}`);
    }
    let updated: BookmarkEntry = target;
    this.bookmarks = sortBookmarks(
      this.bookmarks.map((b) => {
        if (b.id === bookmarkId) {
          updated = { ...b, mnemonic: normalized };
          return updated;
        }
        if (normalized && b.mnemonic === normalized) {
          return { ...b, mnemonic: undefined };
        }
        return b;
      }),
    );
    return updated;
  }

  async removeBookmark(bookmarkId: string): Promise<boolean> {
    const before = this.bookmarks.length;
    this.bookmarks = this.bookmarks.filter((b) => b.id !== bookmarkId);
    return this.bookmarks.length < before;
  }

  private scopedFiles(cleanRoot: string, scope: SearchScope): [string, string][] {
    const entries = [...this.files.entries()].sort(([a], [b]) => a.localeCompare(b));
    if (scope.kind === 'project') {
      return entries;
    }
    if (scope.kind === 'directory') {
      const target = scope.value.startsWith('/')
        ? normalizePath(scope.value)
        : normalizePath(`${cleanRoot}/${scope.value}`);
      return entries.filter(([path]) => path === target || path.startsWith(`${target}/`));
    }
    const openSet = new Set(
      scope.value.map((f) =>
        f.startsWith('/') ? normalizePath(f) : normalizePath(`${cleanRoot}/${f}`),
      ),
    );
    return entries.filter(([path]) => openSet.has(path));
  }

  private toRelPath(cleanRoot: string, filePath: string): string {
    const prefix = `${cleanRoot}/`;
    return filePath.startsWith(prefix) ? filePath.slice(prefix.length) : filePath;
  }

  private buildPreviewItem(
    filePath: string,
    relPath: string,
    content: string,
    regex: RegExp,
    replacement: string,
    useRegex: boolean,
  ): ReplacePreviewItem | null {
    let matchCount = 0;
    let sampleBefore = '';
    let sampleAfter = '';
    for (const rawLine of content.split('\n')) {
      const line = rawLine.replace(/\r$/, '');
      regex.lastIndex = 0;
      const matches = line.match(regex);
      if (matches && matches.length > 0) {
        if (matchCount === 0) {
          sampleBefore = line;
          sampleAfter = useRegex
            ? line.replace(regex, replacement)
            : line.replace(regex, () => replacement);
        }
        matchCount += matches.length;
      }
    }
    if (matchCount === 0) {
      return null;
    }
    return { filePath, relPath, matchCount, sampleBefore, sampleAfter };
  }
}

@Injectable({ providedIn: 'root' })
export class SearchReplaceService {
  private readonly injectedApi = inject(WORKSPACE_SEARCH_API, { optional: true });
  private readonly fallbackApi = new BrowserWorkspaceSearchFake();

  private get api(): WorkspaceSearchApi {
    return this.injectedApi ?? this.fallbackApi;
  }

  private activeAbortController: AbortController | null = null;

  // Search & Replace state
  readonly workspaceRoot = signal<string>(DEFAULT_ROOT);
  readonly query = signal<string>('');
  readonly replacement = signal<string>('');
  readonly caseSensitive = signal<boolean>(false);
  readonly wholeWord = signal<boolean>(false);
  readonly regex = signal<boolean>(false);
  readonly fileMaskInput = signal<string>('');
  readonly scopeKind = signal<SearchScopeKind>('project');
  readonly scopeDirectory = signal<string>('');
  readonly openFiles = signal<readonly string[]>([]);
  readonly maxResults = signal<number>(2_000);
  readonly focusQueryRequestSeq = signal<number>(0);

  requestQueryFocus(): void {
    this.focusQueryRequestSeq.update((seq) => seq + 1);
  }

  private readonly hitsSignal = signal<readonly WorkspaceSearchHit[]>([]);
  private readonly selectedHitIndexSignal = signal<number>(0);
  private readonly excludedFilesSignal = signal<ReadonlySet<string>>(new Set());
  private readonly searchingSignal = signal<boolean>(false);
  private readonly lastStatsSignal = signal<WorkspaceSearchStats | null>(null);
  private readonly lastReplaceSummarySignal = signal<ReplaceSummary | null>(null);
  private readonly errorMessageSignal = signal<string | null>(null);
  private readonly pinnedToFindWindowSignal = signal<boolean>(false);
  private readonly previewSnippetSignal = signal<FileContextSnippet | null>(null);

  // Navigation history state
  private readonly navHistorySignal = signal<readonly NavigationLocation[]>([]);
  private readonly navCursorSignal = signal<number>(-1);

  // Recent files state (seeded only when running on the browser fake)
  private readonly recentFilesSignal = signal<readonly RecentFileEntry[]>(
    this.api.isBrowserFake === true
      ? [
          {
            filePath: `${DEFAULT_ROOT}/apps/ide/src/app/app.ts`,
            relPath: 'apps/ide/src/app/app.ts',
            fileName: 'app.ts',
            lastOpenedMs: Date.now() - 60_000,
          },
          {
            filePath: `${DEFAULT_ROOT}/crates/dc-core/src/search.rs`,
            relPath: 'crates/dc-core/src/search.rs',
            fileName: 'search.rs',
            lastOpenedMs: Date.now() - 120_000,
          },
        ]
      : [],
  );

  // Bookmarks state
  private readonly bookmarksSignal = signal<readonly BookmarkEntry[]>([]);

  readonly hits = this.hitsSignal.asReadonly();
  readonly selectedHitIndex = this.selectedHitIndexSignal.asReadonly();
  readonly excludedFiles = this.excludedFilesSignal.asReadonly();
  readonly searching = this.searchingSignal.asReadonly();
  readonly lastStats = this.lastStatsSignal.asReadonly();
  readonly lastReplaceSummary = this.lastReplaceSummarySignal.asReadonly();
  readonly errorMessage = this.errorMessageSignal.asReadonly();
  readonly pinnedToFindWindow = this.pinnedToFindWindowSignal.asReadonly();
  readonly previewSnippet = this.previewSnippetSignal.asReadonly();
  readonly recentFiles = this.recentFilesSignal.asReadonly();
  readonly bookmarks = this.bookmarksSignal.asReadonly();

  readonly selectedHit = computed<WorkspaceSearchHit | null>(() => {
    const list = this.hitsSignal();
    const idx = this.selectedHitIndexSignal();
    return list[idx] ?? list[0] ?? null;
  });

  readonly matchedFilePaths = computed<readonly string[]>(() => {
    const seen = new Set<string>();
    const paths: string[] = [];
    for (const hit of this.hitsSignal()) {
      if (!seen.has(hit.filePath)) {
        seen.add(hit.filePath);
        paths.push(hit.filePath);
      }
    }
    return paths;
  });

  readonly selectedFilePathsForReplace = computed<readonly string[]>(() => {
    const excluded = this.excludedFilesSignal();
    return this.matchedFilePaths().filter((path) => !excluded.has(path));
  });

  readonly canGoBack = computed<boolean>(() => this.navCursorSignal() > 0);
  readonly canGoForward = computed<boolean>(
    () =>
      this.navCursorSignal() >= 0 && this.navCursorSignal() < this.navHistorySignal().length - 1,
  );
  readonly currentLocation = computed<NavigationLocation | null>(() => {
    const idx = this.navCursorSignal();
    return idx >= 0 ? (this.navHistorySignal()[idx] ?? null) : null;
  });

  readonly mnemonicBookmarks = computed<readonly BookmarkEntry[]>(() =>
    this.bookmarksSignal().filter((b) => Boolean(b.mnemonic)),
  );
  readonly anonymousBookmarks = computed<readonly BookmarkEntry[]>(() =>
    this.bookmarksSignal().filter((b) => !b.mnemonic),
  );

  constructor() {
    void this.loadBookmarks();
  }

  setWorkspaceRoot(root: string): void {
    const trimmed = root.trim();
    if (this.workspaceRoot() !== trimmed) {
      this.workspaceRoot.set(trimmed);
      this.resetWorkspace();
    }
  }

  resetWorkspace(): void {
    this.cancelSearch();
    this.hitsSignal.set([]);
    this.selectedHitIndexSignal.set(0);
    this.excludedFilesSignal.set(new Set());
    this.lastStatsSignal.set(null);
    this.lastReplaceSummarySignal.set(null);
    this.previewSnippetSignal.set(null);
    this.errorMessageSignal.set(null);
    this.scopeDirectory.set('');
    if (this.scopeKind() === 'directory') {
      this.scopeKind.set('project');
    }
  }

  buildCurrentOptions(): WorkspaceSearchOptions {
    const kind = this.scopeKind();
    let scope: SearchScope;
    if (kind === 'directory') {
      scope = { kind: 'directory', value: this.scopeDirectory().trim() };
    } else if (kind === 'openFiles') {
      scope = { kind: 'openFiles', value: this.openFiles() };
    } else {
      scope = { kind: 'project' };
    }
    return {
      query: this.query(),
      caseSensitive: this.caseSensitive(),
      wholeWord: this.wholeWord(),
      regex: this.regex(),
      fileMasks: parseFileMasks(this.fileMaskInput()),
      scope,
      maxResults: this.maxResults(),
    };
  }

  async search(rootPath = this.workspaceRoot()): Promise<WorkspaceSearchStats | null> {
    const options = this.buildCurrentOptions();
    if (!options.query.trim()) {
      this.hitsSignal.set([]);
      this.lastStatsSignal.set(null);
      this.errorMessageSignal.set(null);
      this.previewSnippetSignal.set(null);
      return null;
    }

    this.cancelSearch();
    const controller = new AbortController();
    this.activeAbortController = controller;

    this.searchingSignal.set(true);
    this.errorMessageSignal.set(null);
    this.lastReplaceSummarySignal.set(null);
    this.hitsSignal.set([]);
    this.excludedFilesSignal.set(new Set());
    this.selectedHitIndexSignal.set(0);

    const collected: WorkspaceSearchHit[] = [];
    try {
      const stats = await this.api.searchWorkspace(
        rootPath,
        options,
        (hit) => {
          collected.push(hit);
          this.hitsSignal.set([...collected]);
        },
        controller.signal,
      );
      if (this.activeAbortController === controller) {
        this.lastStatsSignal.set(stats);
        if (collected.length > 0) {
          await this.selectHitIndex(0);
        } else {
          this.previewSnippetSignal.set(null);
        }
      }
      return stats;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    } finally {
      if (this.activeAbortController === controller) {
        this.activeAbortController = null;
        this.searchingSignal.set(false);
      }
    }
  }

  cancelSearch(): void {
    if (this.activeAbortController) {
      this.activeAbortController.abort();
      this.activeAbortController = null;
      this.searchingSignal.set(false);
    }
  }

  async selectHitIndex(index: number): Promise<void> {
    const list = this.hitsSignal();
    if (list.length === 0) {
      this.selectedHitIndexSignal.set(0);
      this.previewSnippetSignal.set(null);
      return;
    }
    const clamped = Math.max(0, Math.min(index, list.length - 1));
    this.selectedHitIndexSignal.set(clamped);
    const hit = list[clamped];
    if (hit && this.api.readFileContext) {
      const snippet = await this.api.readFileContext(hit.filePath, hit.lineNumber, 3);
      this.previewSnippetSignal.set(snippet);
    } else if (hit) {
      this.previewSnippetSignal.set({
        filePath: hit.filePath,
        startLine: hit.lineNumber,
        lines: [{ lineNumber: hit.lineNumber, text: hit.lineText }],
      });
    }
  }

  toggleFileSelectionForReplace(filePath: string): void {
    this.excludedFilesSignal.update((current) => {
      const next = new Set(current);
      if (next.has(filePath)) {
        next.delete(filePath);
      } else {
        next.add(filePath);
      }
      return next;
    });
  }

  isFileSelectedForReplace(filePath: string): boolean {
    return !this.excludedFilesSignal().has(filePath);
  }

  async replaceSelected(rootPath = this.workspaceRoot()): Promise<ReplaceSummary | null> {
    const options = this.buildCurrentOptions();
    if (!options.query.trim()) {
      return null;
    }
    const selectedFiles = this.selectedFilePathsForReplace();
    if (selectedFiles.length === 0) {
      return null;
    }

    this.errorMessageSignal.set(null);
    try {
      const summary = await this.api.replaceInFiles(
        rootPath,
        options,
        this.replacement(),
        selectedFiles,
      );
      this.lastReplaceSummarySignal.set(summary);
      await this.search(rootPath);
      return summary;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  setPinnedToFindWindow(pinned: boolean): void {
    this.pinnedToFindWindowSignal.set(pinned);
  }

  async listFiles(
    query: string,
    limit = 100,
    rootPath = this.workspaceRoot(),
  ): Promise<readonly WorkspaceFileEntry[]> {
    return this.api.listWorkspaceFiles(rootPath, query, limit);
  }

  async listSymbols(query: string, limit = 100): Promise<readonly WorkspaceSymbolEntry[]> {
    if (!this.api.listWorkspaceSymbols) {
      return [];
    }
    return this.api.listWorkspaceSymbols(this.workspaceRoot(), query, limit);
  }

  // --- Navigation History & Recent Files ---

  recordLocation(location: Omit<NavigationLocation, 'timestampMs'>): void {
    const entry: NavigationLocation = { ...location, timestampMs: Date.now() };
    const current = this.currentLocation();
    if (
      current &&
      current.filePath === entry.filePath &&
      current.line === entry.line &&
      current.column === entry.column
    ) {
      return;
    }
    const cursor = this.navCursorSignal();
    const trimmed = this.navHistorySignal().slice(0, cursor + 1);
    const next = [...trimmed, entry].slice(-MAX_HISTORY_ENTRIES);
    this.navHistorySignal.set(next);
    this.navCursorSignal.set(next.length - 1);
    this.recordRecentFile(entry.filePath, entry.relPath);
  }

  back(): NavigationLocation | null {
    if (!this.canGoBack()) {
      return null;
    }
    const nextCursor = this.navCursorSignal() - 1;
    this.navCursorSignal.set(nextCursor);
    return this.navHistorySignal()[nextCursor] ?? null;
  }

  forward(): NavigationLocation | null {
    if (!this.canGoForward()) {
      return null;
    }
    const nextCursor = this.navCursorSignal() + 1;
    this.navCursorSignal.set(nextCursor);
    return this.navHistorySignal()[nextCursor] ?? null;
  }

  recordRecentFile(filePath: string, relPath?: string): void {
    const clean = normalizePath(filePath);
    const rootPrefix = `${normalizePath(this.workspaceRoot())}/`;
    const resolvedRel =
      relPath ?? (clean.startsWith(rootPrefix) ? clean.slice(rootPrefix.length) : clean);
    const entry: RecentFileEntry = {
      filePath: clean,
      relPath: resolvedRel,
      fileName: baseNameOf(clean),
      lastOpenedMs: Date.now(),
    };
    this.recentFilesSignal.update((existing) =>
      [entry, ...existing.filter((item) => item.filePath !== clean)].slice(0, MAX_RECENT_FILES),
    );
  }

  // --- Bookmarks ---

  async loadBookmarks(): Promise<readonly BookmarkEntry[]> {
    const list = await this.api.listBookmarks();
    this.bookmarksSignal.set(list);
    return list;
  }

  async toggleBookmark(
    filePath: string,
    line: number,
    description = '',
  ): Promise<BookmarkEntry | null> {
    const result = await this.api.toggleBookmark(filePath, line, description);
    await this.loadBookmarks();
    return result;
  }

  async setBookmarkMnemonic(bookmarkId: string, mnemonic: string | null): Promise<BookmarkEntry> {
    const updated = await this.api.setBookmarkMnemonic(bookmarkId, mnemonic);
    await this.loadBookmarks();
    return updated;
  }

  async removeBookmark(bookmarkId: string): Promise<boolean> {
    const removed = await this.api.removeBookmark(bookmarkId);
    await this.loadBookmarks();
    return removed;
  }

  findBookmarkByMnemonic(mnemonic: string): BookmarkEntry | null {
    const key = mnemonic.trim().toUpperCase();
    return this.bookmarksSignal().find((b) => b.mnemonic === key) ?? null;
  }
}
