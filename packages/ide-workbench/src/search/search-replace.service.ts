import { DestroyRef, Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import { createLazyBackendProxy } from '@dev-commander/ui-kit';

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
  setLineBookmarkMnemonic?(
    filePath: string,
    line: number,
    mnemonic: string,
    description?: string,
  ): Promise<BookmarkEntry>;
  updateBookmarkDescription?(bookmarkId: string, description: string): Promise<BookmarkEntry>;
  removeBookmark(bookmarkId: string): Promise<boolean>;
}

export const WORKSPACE_SEARCH_API = new InjectionToken<WorkspaceSearchApi>(
  'DC_WORKSPACE_SEARCH_API',
);

export const DEFAULT_ROOT = '/workspace/dev-commander';
const MAX_HISTORY_ENTRIES = 100;
const MAX_RECENT_FILES = 50;

export function parseFileMasks(raw: string): readonly string[] {
  return raw
    .split(/[,;]/)
    .map((part) => part.trim())
    .filter((part) => part.length > 0);
}

export function searchNormalizePath(path: string): string {
  return path.replace(/\\/g, '/').replace(/\/+$/, '') || '/';
}

export function searchBaseNameOf(path: string): string {
  const clean = searchNormalizePath(path);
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

export function matchesFileMasks(relPath: string, masks: readonly string[]): boolean {
  const tokens = masks.flatMap((m) => parseFileMasks(m));
  if (tokens.length === 0) {
    return true;
  }
  const cleanRel = relPath.replace(/\\/g, '/');
  const fileName = searchBaseNameOf(cleanRel);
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

export function buildSearchRegExp(options: WorkspaceSearchOptions): RegExp {
  if (!options.query) {
    throw new Error('Search query must not be empty');
  }
  const base = options.regex ? options.query : escapeRegExp(options.query);
  const source = options.wholeWord ? `\\b(?:${base})\\b` : base;
  const flags = options.caseSensitive ? 'g' : 'gi';
  return new RegExp(source, flags);
}

export function fuzzyMatchScore(query: string, primary: string, secondary: string): number {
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

export function normalizeMnemonic(mnemonic: string | null): string | undefined {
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

export function sortBookmarks(entries: readonly BookmarkEntry[]): BookmarkEntry[] {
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

@Injectable({ providedIn: 'root' })
export class SearchReplaceService {
  private readonly destroyRef = inject(DestroyRef);
  private readonly injectedApi = inject(WORKSPACE_SEARCH_API, { optional: true });
  private readonly fallbackApi = createLazyBackendProxy<WorkspaceSearchApi>(
    () => import('./search-replace.in-memory').then((m) => new m.BrowserWorkspaceSearchFake()),
    { isBrowserFake: true },
  );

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

  private selectionOrderTick = 0;
  private lastSelectionChangedTick = 0;
  private lastManualQueryTick = 0;
  private lastSelectionSignature = '';

  requestQueryFocus(): void {
    this.focusQueryRequestSeq.update((seq) => seq + 1);
  }

  /** Tracks manual edits in the Find-in-Files query field so switching bottom tabs does not clobber them. */
  setQueryFromUserInput(value: string): void {
    this.query.set(value);
    this.lastManualQueryTick = ++this.selectionOrderTick;
  }

  /** Records a non-empty editor selection signature (zero IPC, derived from ViewportFrame carets). */
  notifyEditorSelectionChanged(signature: string): void {
    if (!signature) {
      this.lastSelectionSignature = '';
      return;
    }
    if (signature !== this.lastSelectionSignature) {
      this.lastSelectionSignature = signature;
      this.lastSelectionChangedTick = ++this.selectionOrderTick;
    }
  }

  /**
   * Whether opening/switching to the Find bottom tab should prefill from the active editor
   * selection: allowed when the query is empty, was never manually typed, or the user created
   * a newer selection in the editor after their last manual query edit.
   */
  shouldPrefillOnTabSwitch(): boolean {
    if (this.query().trim().length === 0 || this.lastManualQueryTick === 0) {
      return true;
    }
    return this.lastSelectionChangedTick > this.lastManualQueryTick;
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
    const clean = searchNormalizePath(filePath);
    const rootPrefix = `${searchNormalizePath(this.workspaceRoot())}/`;
    const resolvedRel =
      relPath ?? (clean.startsWith(rootPrefix) ? clean.slice(rootPrefix.length) : clean);
    const entry: RecentFileEntry = {
      filePath: clean,
      relPath: resolvedRel,
      fileName: searchBaseNameOf(clean),
      lastOpenedMs: Date.now(),
    };
    this.recentFilesSignal.update((existing) =>
      [entry, ...existing.filter((item) => item.filePath !== clean)].slice(0, MAX_RECENT_FILES),
    );
  }

  // --- Bookmarks ---

  async loadBookmarks(): Promise<readonly BookmarkEntry[]> {
    if (this.destroyRef.destroyed) {
      return [];
    }
    try {
      const list = await this.api.listBookmarks();
      if (!this.destroyRef.destroyed) {
        this.bookmarksSignal.set(list);
      }
      return list;
    } catch {
      return [];
    }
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
    if (this.api.setLineBookmarkMnemonic) {
      const updated = await this.api.setLineBookmarkMnemonic(
        filePath,
        line,
        normalized,
        description,
      );
      await this.loadBookmarks();
      return updated;
    }
    const existing = this.findBookmarkAt(filePath, line);
    if (existing) {
      return this.setBookmarkMnemonic(existing.id, normalized);
    }
    const created = await this.api.toggleBookmark(filePath, line, description);
    if (!created) {
      await this.loadBookmarks();
      const reloaded = this.findBookmarkAt(filePath, line);
      if (reloaded) {
        return this.setBookmarkMnemonic(reloaded.id, normalized);
      }
      throw new Error(`Failed to create bookmark at ${filePath}:${line}`);
    }
    const updated = await this.api.setBookmarkMnemonic(created.id, normalized);
    await this.loadBookmarks();
    return updated;
  }

  async updateBookmarkDescription(bookmarkId: string, description: string): Promise<BookmarkEntry> {
    if (this.api.updateBookmarkDescription) {
      const updated = await this.api.updateBookmarkDescription(bookmarkId, description);
      await this.loadBookmarks();
      return updated;
    }
    const trimmed = description.trim();
    const existing = this.bookmarksSignal().find((b) => b.id === bookmarkId);
    if (!existing) {
      throw new Error(`Bookmark not found: ${bookmarkId}`);
    }
    const updated: BookmarkEntry = { ...existing, description: trimmed };
    this.bookmarksSignal.update((list) => list.map((b) => (b.id === bookmarkId ? updated : b)));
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

  findBookmarkAt(filePath: string, line: number): BookmarkEntry | null {
    const clean = searchNormalizePath(filePath);
    return (
      this.bookmarksSignal().find(
        (b) => searchNormalizePath(b.filePath) === clean && b.line === line,
      ) ?? null
    );
  }

  bookmarksForFile(filePath: string): readonly BookmarkEntry[] {
    const clean = searchNormalizePath(filePath);
    if (!clean || clean === '/') {
      return [];
    }
    return this.bookmarksSignal().filter((b) => searchNormalizePath(b.filePath) === clean);
  }

  /**
   * Applies live in-memory tracked bookmark line shifts reported by `ViewportFrame.trackedBookmarks`
   * (0 extra IPCs per keystroke). No-op when all lines already match so reactive signals stay quiet.
   */
  applyTrackedBookmarkLines(
    filePath: string,
    tracked: readonly { readonly id: string; readonly line: number }[],
  ): boolean {
    if (!filePath || tracked.length === 0) {
      return false;
    }
    const clean = searchNormalizePath(filePath);
    const isWindowsDrive = clean.length >= 2 && clean[1] === ':';
    const cleanCmp = isWindowsDrive ? clean.toLowerCase() : clean;
    const byId = new Map<string, number>();
    for (const item of tracked) {
      if (item.line >= 1) {
        byId.set(item.id, Math.trunc(item.line));
      }
    }
    if (byId.size === 0) {
      return false;
    }
    const current = this.bookmarksSignal();
    let changed = false;
    const next = current.map((entry) => {
      const shifted = byId.get(entry.id);
      const entryNorm = searchNormalizePath(entry.filePath);
      const entryCmp = isWindowsDrive ? entryNorm.toLowerCase() : entryNorm;
      if (shifted !== undefined && shifted !== entry.line && entryCmp === cleanCmp) {
        changed = true;
        return { ...entry, line: shifted };
      }
      return entry;
    });
    if (changed) {
      this.bookmarksSignal.set(next);
    }
    return changed;
  }

  async readFileContext(
    filePath: string,
    lineNumber: number,
    radius = 2,
  ): Promise<FileContextSnippet | null> {
    if (!this.api.readFileContext) {
      return null;
    }
    try {
      return await this.api.readFileContext(filePath, lineNumber, radius);
    } catch {
      return null;
    }
  }
}
