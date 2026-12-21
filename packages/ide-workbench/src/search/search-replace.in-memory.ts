import { Injectable, signal } from '@angular/core';
import {
  BookmarkEntry,
  DEFAULT_ROOT,
  FileContextSnippet,
  ReplacePreviewItem,
  ReplaceSummary,
  SearchReplaceService,
  SearchScope,
  WorkspaceFileEntry,
  WorkspaceSearchApi,
  WorkspaceSearchHit,
  WorkspaceSearchOptions,
  WorkspaceSearchStats,
  WorkspaceSymbolEntry,
  searchBaseNameOf,
  buildSearchRegExp,
  fuzzyMatchScore,
  matchesFileMasks,
  normalizeMnemonic,
  searchNormalizePath,
  sortBookmarks,
} from './search-replace.service';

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
      ? searchNormalizePath(relOrAbsPath)
      : `${this.rootPath}/${relOrAbsPath.replace(/^\/+/, '')}`;
    this.files.set(abs, content);
  }

  getFileContent(relOrAbsPath: string): string | undefined {
    const abs = relOrAbsPath.startsWith('/')
      ? searchNormalizePath(relOrAbsPath)
      : `${this.rootPath}/${relOrAbsPath.replace(/^\/+/, '')}`;
    return this.files.get(abs);
  }

  async searchWorkspace(
    rootPath: string,
    options: WorkspaceSearchOptions,
    onHit?: (hit: WorkspaceSearchHit) => void,
    abortSignal?: AbortSignal,
  ): Promise<WorkspaceSearchStats> {
    const cleanRoot = searchNormalizePath(rootPath || this.rootPath);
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
    const cleanRoot = searchNormalizePath(rootPath || this.rootPath);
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
    const cleanRoot = searchNormalizePath(rootPath || this.rootPath);
    const regex = buildSearchRegExp(options);
    const selectedSet = selectedFiles
      ? new Set(selectedFiles.map((f) => searchNormalizePath(f)))
      : null;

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
      if (
        selectedSet &&
        !selectedSet.has(searchNormalizePath(filePath)) &&
        !selectedSet.has(relPath)
      ) {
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
    const cleanRoot = searchNormalizePath(rootPath || this.rootPath);
    const entries: WorkspaceFileEntry[] = [];
    for (const filePath of this.files.keys()) {
      const relPath = this.toRelPath(cleanRoot, filePath);
      const fileName = searchBaseNameOf(filePath);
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
    const content = this.files.get(searchNormalizePath(filePath));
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
    const clean = searchNormalizePath(filePath);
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

  async setLineBookmarkMnemonic(
    filePath: string,
    line: number,
    mnemonic: string,
    description = '',
  ): Promise<BookmarkEntry> {
    const normalized = normalizeMnemonic(mnemonic);
    if (!normalized) {
      throw new Error(`Bookmark mnemonic must be 0-9 or A-Z, got '${mnemonic}'`);
    }
    const clean = searchNormalizePath(filePath);
    const existing = this.bookmarks.find(
      (b) => searchNormalizePath(b.filePath) === clean && b.line === line,
    );
    if (existing) {
      return this.setBookmarkMnemonic(existing.id, normalized);
    }
    const created: BookmarkEntry = {
      id: `bm-fake-${this.bookmarkSeq++}`,
      filePath: clean,
      line,
      mnemonic: normalized,
      description: description.trim(),
      createdAtMs: Date.now(),
    };
    this.bookmarks = sortBookmarks([
      ...this.bookmarks.map((b) => (b.mnemonic === normalized ? { ...b, mnemonic: undefined } : b)),
      created,
    ]);
    return created;
  }

  async updateBookmarkDescription(bookmarkId: string, description: string): Promise<BookmarkEntry> {
    const target = this.bookmarks.find((b) => b.id === bookmarkId);
    if (!target) {
      throw new Error(`Bookmark not found: ${bookmarkId}`);
    }
    const updated: BookmarkEntry = { ...target, description: description.trim() };
    this.bookmarks = this.bookmarks.map((b) => (b.id === bookmarkId ? updated : b));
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
        ? searchNormalizePath(scope.value)
        : searchNormalizePath(`${cleanRoot}/${scope.value}`);
      return entries.filter(([path]) => path === target || path.startsWith(`${target}/`));
    }
    const openSet = new Set(
      scope.value.map((f) =>
        f.startsWith('/') ? searchNormalizePath(f) : searchNormalizePath(`${cleanRoot}/${f}`),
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
