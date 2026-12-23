import { DOCUMENT, Injectable, computed, effect, inject, signal } from '@angular/core';
import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { LspCallHierarchyResult, LspPosition, LspTypeHierarchyResult } from '../lsp/lsp.models';
import { LspService } from '../lsp/lsp.service';
import {
  CURATED_SSR_TEMPLATES,
  DEFAULT_ACTIONS_ON_SAVE,
  DEFAULT_SSR_CORPUS,
  DEFAULT_VIEW_MODES,
  INITIAL_MACROS,
  INITIAL_RECENT_LOCATIONS,
  INITIAL_SCRATCHES,
  INITIAL_SHORTCUT_HINTS,
  INITIAL_TIMELINE,
  INITIAL_TODOS,
  MAX_RECENT_LOCATIONS,
  buildCallHierarchyTree,
  buildTypeHierarchyTree,
} from './productivity.fixtures';
import {
  buildRecentLocationEntry,
  computeToggledViewMode,
  countTodosByTag,
  createEditorMacroEntry,
  createScratchEntry,
  createTimelineDiffRequest,
  createTimelineSnapshotEntry,
  evaluateScratchContent,
  filterRecentLocations,
  filterTimelineEntries,
  filterTodoItems,
  loadBackendScratchesWithContents,
  mergeActiveFileTodos,
  projectLspCallHierarchy,
  projectLspTypeHierarchy,
  resolveActiveViewModeLabel,
  resolvePrimaryViewModeAttribute,
  upsertShortcutHint,
} from './productivity.helpers';
import {
  applyActionsOnSaveTransform,
  applySsrMatchToCorpus,
  basenameOf,
  computeSafeMovePreview,
  executeLocalStructuralSearch,
} from './productivity-ssr.helper';
import {
  ActionsOnSaveConfig,
  ActionsOnSaveResult,
  CallHierarchyDirection,
  EditorMacro,
  HierarchyMode,
  HierarchyNode,
  KeystrokeHudEvent,
  MacroActionStep,
  PRODUCTIVITY_BACKEND_API,
  ProductivityHttpScratchRunner,
  ProductivitySsrFileWriter,
  RecentLocationEntry,
  RecordLocationInput,
  SafeDeleteCheckResult,
  SafeMovePreview,
  ScratchFileEntry,
  ScratchLanguage,
  ShortcutHint,
  SsrMatchEntry,
  SsrSourceDocument,
  SsrTemplate,
  TimelineDiffRequest,
  TimelineEntry,
  TimelineSource,
  TodoItem,
  TodoScopeFilter,
  TodoTag,
  TypeHierarchyDirection,
  ViewModeKey,
  ViewModeState,
} from './productivity.models';
import { scanTextTodos } from './todo-scanner.helper';

export { CURATED_SSR_TEMPLATES, MAX_RECENT_LOCATIONS };

@Injectable({ providedIn: 'root' })
export class ProductivityService {
  private readonly document = inject(DOCUMENT);
  private readonly backend = inject(PRODUCTIVITY_BACKEND_API, { optional: true });
  private readonly lspService = inject(LspService, { optional: true });
  private idCounter = 100;
  private ssrFileWriter: ProductivitySsrFileWriter | null = null;
  private httpScratchRunner: ProductivityHttpScratchRunner | null = null;
  private lastLspCallHierarchy: LspCallHierarchyResult | null = null;
  private lastLspTypeHierarchy: LspTypeHierarchyResult | null = null;

  setSsrFileWriter(writer: ProductivitySsrFileWriter | null): void {
    this.ssrFileWriter = writer;
  }

  setHttpScratchRunner(runner: ProductivityHttpScratchRunner | null): void {
    this.httpScratchRunner = runner;
  }

  readonly isDesktopBacked = this.backend !== null;
  readonly workspaceRoot = signal<string>('');
  readonly resolvedEditorConfig = signal<Readonly<Record<string, unknown>> | null>(null);

  // --- Active Context ---
  readonly activeFilePath = signal<string>(
    this.backend ? '' : '/workspace/dev-commander/apps/ide/src/app/app.ts',
  );

  // --- Recent Locations (max 40) ---
  readonly recentLocations = signal<readonly RecentLocationEntry[]>(
    this.backend ? [] : INITIAL_RECENT_LOCATIONS,
  );
  readonly recentLocationsChangedOnly = signal<boolean>(false);
  readonly recentLocationsFilter = signal<string>('');
  readonly filteredRecentLocations = computed<readonly RecentLocationEntry[]>(() =>
    filterRecentLocations(
      this.recentLocations(),
      this.recentLocationsChangedOnly(),
      this.recentLocationsFilter(),
    ),
  );

  // --- Scratch Files ---
  readonly scratches = signal<readonly ScratchFileEntry[]>(this.backend ? [] : INITIAL_SCRATCHES);
  readonly activeScratchId = signal<string | null>(
    this.backend ? null : (INITIAL_SCRATCHES[0]?.id ?? null),
  );
  readonly activeScratch = computed<ScratchFileEntry | null>(() => {
    const selectedId = this.activeScratchId();
    const list = this.scratches();
    return selectedId
      ? (list.find((s) => s.id === selectedId) ?? list[0] ?? null)
      : (list[0] ?? null);
  });

  // --- Structural Search & Replace (SSR) ---
  readonly ssrTemplates = signal<readonly SsrTemplate[]>(CURATED_SSR_TEMPLATES);
  readonly ssrCorpus = signal<readonly SsrSourceDocument[]>(this.backend ? [] : DEFAULT_SSR_CORPUS);
  readonly ssrSearchPattern = signal<string>(CURATED_SSR_TEMPLATES[0].searchPattern);
  readonly ssrReplaceTemplate = signal<string>(CURATED_SSR_TEMPLATES[0].replaceTemplate);
  readonly ssrMatches = signal<readonly SsrMatchEntry[]>([]);

  // --- TODO Explorer ---
  readonly todos = signal<readonly TodoItem[]>(this.backend ? [] : INITIAL_TODOS);
  readonly todoScopeFilter = signal<TodoScopeFilter>('project');
  readonly todoTagFilter = signal<'ALL' | TodoTag>('ALL');
  readonly todoSearchQuery = signal<string>('');
  readonly todoOpenFilePaths = signal<readonly string[]>([]);
  readonly todoChangedFilePaths = signal<ReadonlySet<string>>(new Set());

  readonly filteredTodos = computed<readonly TodoItem[]>(() =>
    filterTodoItems(
      this.todos(),
      this.todoScopeFilter(),
      this.todoTagFilter(),
      this.todoSearchQuery(),
      this.activeFilePath(),
      this.todoOpenFilePaths(),
      this.todoChangedFilePaths(),
    ),
  );

  readonly todoCountsByTag = computed<Readonly<Record<'ALL' | TodoTag, number>>>(() =>
    countTodosByTag(
      this.todos(),
      this.todoScopeFilter(),
      this.activeFilePath(),
      this.todoOpenFilePaths(),
      this.todoChangedFilePaths(),
    ),
  );

  // --- Call & Type Hierarchies (Prompt 029 & Prompt 018 live LSP) ---
  readonly requestedHierarchyMode = signal<HierarchyMode | null>(null);
  readonly requestedHierarchySeq = signal<number>(0);

  readonly callHierarchyDirection = signal<CallHierarchyDirection>('incoming');
  readonly callHierarchyTarget = signal<string>(this.backend ? '' : 'openWorkbenchTab');
  readonly callHierarchy = signal<readonly HierarchyNode[]>(
    this.backend ? [] : buildCallHierarchyTree('openWorkbenchTab', 'incoming'),
  );

  readonly typeHierarchyDirection = signal<TypeHierarchyDirection>('subtypes');
  readonly typeHierarchyTarget = signal<string>(this.backend ? '' : 'DockableToolWindow');
  readonly typeHierarchy = signal<readonly HierarchyNode[]>(
    this.backend ? [] : buildTypeHierarchyTree('DockableToolWindow', 'subtypes'),
  );

  // --- File Timeline (Prompt 024: Git + Local History) ---
  readonly timelineEntries = signal<readonly TimelineEntry[]>(this.backend ? [] : INITIAL_TIMELINE);
  readonly timelineSourceFilter = signal<'all' | TimelineSource>('all');
  readonly filteredTimelineEntries = computed<readonly TimelineEntry[]>(() =>
    filterTimelineEntries(
      this.timelineEntries(),
      this.timelineSourceFilter(),
      this.activeFilePath(),
    ),
  );

  // --- Editor Macros ---
  readonly macros = signal<readonly EditorMacro[]>(this.backend ? [] : INITIAL_MACROS);
  readonly recordingMacro = signal<boolean>(false);
  readonly recordedSteps = signal<readonly MacroActionStep[]>([]);
  readonly lastPlayedMacro = signal<EditorMacro | null>(null);

  // --- View Modes, Screencast HUD & Shortcut Trainer ---
  readonly viewModes = signal<ViewModeState>(DEFAULT_VIEW_MODES);
  readonly screencastEvents = signal<readonly KeystrokeHudEvent[]>([]);
  readonly shortcutHints = signal<readonly ShortcutHint[]>(
    this.backend ? [] : INITIAL_SHORTCUT_HINTS,
  );
  readonly totalMissedShortcuts = computed<number>(() =>
    this.shortcutHints().reduce((sum, hint) => sum + hint.mouseClicks, 0),
  );
  readonly activeViewModeLabel = computed<string>(() =>
    resolveActiveViewModeLabel(this.viewModes()),
  );

  // --- Prompt 029 Helpers: Actions on Save & Safe Move ---
  readonly actionsOnSave = signal<ActionsOnSaveConfig>(DEFAULT_ACTIONS_ON_SAVE);

  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('productivity', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
    if (!this.backend) {
      this.structuralSearch(this.ssrSearchPattern(), this.ssrReplaceTemplate());
    }

    effect(() => {
      const modes = this.viewModes();
      const root = this.document.documentElement;
      if (!root) {
        return;
      }
      root.setAttribute('data-dc-view-mode', resolvePrimaryViewModeAttribute(modes));
      root.setAttribute('data-dc-screencast', String(modes.screencastMode));
      root.setAttribute('data-dc-shortcut-trainer', String(modes.shortcutTrainerEnabled));
    });
  }

  resetWorkspace(): void {
    this.workspaceRoot.set('');
    this.activeFilePath.set('');
    if (this.backend) {
      this.todos.set([]);
      this.timelineEntries.set([]);
    }
  }

  /** Hydrates scratches and workspace TODOs from the Tauri Rust backend. */
  async hydrateWorkspace(workspaceRoot: string): Promise<void> {
    const clean = workspaceRoot.trim();
    if (!clean) {
      return;
    }
    this.workspaceRoot.set(clean);
    const backend = this.backend;
    if (!backend) {
      return;
    }

    const [scratchesRes, todosRes] = await Promise.allSettled([
      backend.listScratches(),
      backend.scanTodos(clean),
    ]);

    if (scratchesRes.status === 'fulfilled') {
      const withContents = await loadBackendScratchesWithContents(backend, scratchesRes.value);
      this.scratches.set(withContents);
      this.activeScratchId.set(withContents[0]?.id ?? null);
    }

    if (todosRes.status === 'fulfilled') {
      this.todos.set(todosRes.value);
    }
  }

  async refreshTodosFromBackend(): Promise<void> {
    const ws = this.workspaceRoot();
    if (!this.backend || !ws) {
      return;
    }
    this.todos.set(await this.backend.scanTodos(ws));
  }

  async runWorkspaceStructuralSearch(
    pattern: string,
    replacement: string,
  ): Promise<readonly SsrMatchEntry[]> {
    this.ssrSearchPattern.set(pattern);
    this.ssrReplaceTemplate.set(replacement);
    const ws = this.workspaceRoot();
    if (this.backend && ws) {
      const matches = await this.backend.workspaceStructuralSearch(
        ws,
        pattern,
        replacement || undefined,
      );
      this.ssrMatches.set(matches);
      return matches;
    }
    return this.structuralSearch(pattern, replacement);
  }

  async previewSafeMoveAsync(oldPath: string, newPath: string): Promise<SafeMovePreview> {
    const ws = this.workspaceRoot();
    return this.backend && ws
      ? this.backend.previewSafeMove(ws, oldPath, newPath)
      : this.previewSafeMove(oldPath, newPath);
  }

  async applySafeMoveAsync(oldPath: string, newPath: string): Promise<SafeMovePreview> {
    const ws = this.workspaceRoot();
    return this.backend && ws
      ? this.backend.applySafeMove(ws, oldPath, newPath)
      : this.applySafeMove(oldPath, newPath);
  }

  async checkSafeDeleteAsync(targetPath: string): Promise<SafeDeleteCheckResult> {
    const ws = this.workspaceRoot();
    if (this.backend && ws) {
      return this.backend.checkSafeDelete(ws, targetPath);
    }
    return { targetPath, canSafelyDelete: true, usages: [] };
  }

  setActiveFilePath(filePath: string): void {
    const normalized = filePath.trim();
    if (!normalized) {
      return;
    }
    this.activeFilePath.set(normalized);
    if (!this.backend) {
      return;
    }
    void this.backend
      .listLocalHistory(normalized)
      .then((entries) => this.timelineEntries.set(entries))
      .catch(() => {
        // Keep existing timeline entries on transient read failure.
      });
    void this.backend
      .resolveEditorConfig(normalized)
      .then((cfg) => this.resolvedEditorConfig.set(cfg))
      .catch(() => {
        // Ignore missing .editorconfig resolution errors.
      });
  }

  // --- Recent Locations API ---
  recordLocation(input: RecordLocationInput): RecentLocationEntry {
    const entry = buildRecentLocationEntry(input, this.nextId('loc'));
    this.recentLocations.update((prev) => {
      const deduped = prev.filter(
        (item) => !(item.filePath === entry.filePath && item.line === entry.line),
      );
      return [entry, ...deduped].slice(0, MAX_RECENT_LOCATIONS);
    });
    return entry;
  }

  setRecentLocationsChangedOnly(changedOnly: boolean): void {
    this.recentLocationsChangedOnly.set(changedOnly);
  }

  setRecentLocationsFilter(query: string): void {
    this.recentLocationsFilter.set(query);
  }

  removeRecentLocation(id: string): void {
    this.recentLocations.update((prev) => prev.filter((item) => item.id !== id));
  }

  clearRecentLocations(): void {
    this.recentLocations.set([]);
  }

  // --- Scratch Files API ---
  createScratch(
    language: ScratchLanguage,
    customName?: string,
    initialContent?: string,
  ): ScratchFileEntry {
    const entry = createScratchEntry(
      this.scratches(),
      this.nextId('scratch'),
      language,
      customName,
      initialContent,
    );
    this.scratches.update((prev) => [entry, ...prev]);
    this.activeScratchId.set(entry.id);
    if (this.backend) {
      void this.backend
        .createScratch(language, customName, entry.content)
        .then((real) => {
          const merged: ScratchFileEntry = { ...real, content: entry.content };
          this.scratches.update((prev) => [
            merged,
            ...prev.filter((item) => item.id !== entry.id && item.name !== real.name),
          ]);
          this.activeScratchId.set(merged.id);
        })
        .catch(() => {
          // Keep optimistic scratch entry if disk write fails.
        });
    }
    return entry;
  }

  selectScratch(id: string): void {
    this.activeScratchId.set(id);
  }

  updateScratchContent(id: string, content: string): void {
    const target = this.scratches().find((item) => item.id === id);
    this.scratches.update((prev) =>
      prev.map((item) =>
        item.id === id
          ? { ...item, content, byteLen: content.length, modifiedMs: Date.now() }
          : item,
      ),
    );
    if (this.backend && target) {
      void this.backend.saveScratch(target.name, content);
    }
  }

  deleteScratch(id: string): void {
    const target = this.scratches().find((item) => item.id === id);
    this.scratches.update((prev) => prev.filter((item) => item.id !== id));
    if (this.activeScratchId() === id) {
      this.activeScratchId.set(this.scratches()[0]?.id ?? null);
    }
    if (this.backend && target) {
      void this.backend.deleteScratch(target.name);
    }
  }

  runScratch(id: string): ScratchFileEntry | null {
    const target = this.scratches().find((item) => item.id === id);
    if (!target) {
      return null;
    }

    const evaluation = evaluateScratchContent(
      target,
      this.backend !== null,
      this.httpScratchRunner !== null,
    );

    if (evaluation.invokeHttpRunner && this.httpScratchRunner) {
      void this.httpScratchRunner(target.content)
        .then((res) => this.patchScratchRunResult(id, res.status, res.output))
        .catch((err) =>
          this.patchScratchRunResult(
            id,
            'error',
            `HTTP execution failed: ${err instanceof Error ? err.message : String(err)}`,
          ),
        );
    }

    return this.patchScratchRunResult(id, evaluation.status, evaluation.output);
  }

  // --- Structural Search & Replace (SSR) API ---
  registerSearchDocuments(documents: readonly SsrSourceDocument[]): void {
    this.ssrCorpus.set(documents);
  }

  applySsrTemplate(templateId: string): readonly SsrMatchEntry[] {
    const template = this.ssrTemplates().find((item) => item.id === templateId);
    return template
      ? this.structuralSearch(template.searchPattern, template.replaceTemplate)
      : this.ssrMatches();
  }

  structuralSearch(
    pattern: string,
    replacement: string,
    documents?: readonly SsrSourceDocument[],
  ): readonly SsrMatchEntry[] {
    this.ssrSearchPattern.set(pattern);
    this.ssrReplaceTemplate.set(replacement);

    const ws = this.workspaceRoot();
    if (this.backend && !documents && ws) {
      void this.runWorkspaceStructuralSearch(pattern, replacement);
      return this.ssrMatches();
    }

    const matches = executeLocalStructuralSearch(
      pattern,
      replacement,
      documents ?? this.ssrCorpus(),
      (prefix) => this.nextId(prefix),
    );
    this.ssrMatches.set(matches);
    return matches;
  }

  applySsrMatch(matchId: string): boolean {
    const target = this.ssrMatches().find((m) => m.id === matchId);
    if (!target || target.applied) {
      return false;
    }

    let updatedContent: string | undefined;
    this.ssrCorpus.update((docs) => {
      const res = applySsrMatchToCorpus(docs, target);
      updatedContent = res.updatedContent;
      return res.docs;
    });

    if (this.ssrFileWriter) {
      void Promise.resolve(
        this.ssrFileWriter({
          filePath: target.filePath,
          line: target.line,
          matchedText: target.matchedText,
          replacementText: target.replacementPreview,
          updatedContent,
        }),
      ).catch(() => {
        // Keep UI responsive; writer surfaces toast diagnostics on disk failure.
      });
    }

    this.ssrMatches.update((prev) =>
      prev.map((m) => (m.id === matchId ? { ...m, applied: true } : m)),
    );
    return true;
  }

  applyAllSsrMatches(): number {
    let appliedCount = 0;
    for (const match of this.ssrMatches().filter((m) => !m.applied)) {
      if (this.applySsrMatch(match.id)) {
        appliedCount += 1;
      }
    }
    return appliedCount;
  }

  // --- TODO Explorer API ---
  setTodoScopeFilter(scope: TodoScopeFilter): void {
    this.todoScopeFilter.set(scope);
  }

  setTodoTagFilter(tag: 'ALL' | TodoTag): void {
    this.todoTagFilter.set(tag);
  }

  setTodoSearchQuery(query: string): void {
    this.todoSearchQuery.set(query);
  }

  setTodos(items: readonly TodoItem[]): void {
    this.todos.set(items);
  }

  syncChangedFilePaths(paths: ReadonlySet<string>): void {
    this.todoChangedFilePaths.set(new Set(Array.from(paths, (p) => p.replace(/\\/g, '/'))));
  }

  syncOpenFilePaths(paths: readonly string[]): void {
    this.todoOpenFilePaths.set(paths.map((p) => p.replace(/\\/g, '/')));
  }

  syncActiveFileTodos(filePath: string, relPath: string, text: string): void {
    const normPath = filePath.replace(/\\/g, '/').trim();
    if (!normPath) {
      return;
    }
    const isChanged = this.todoChangedFilePaths().has(normPath);
    const liveItems = scanTextTodos(normPath, relPath || normPath, text, isChanged);
    this.todos.update((existing) => mergeActiveFileTodos(existing, normPath, liveItems));
  }

  // --- Call & Type Hierarchy API (Prompt 029 & Prompt 018 live LSP) ---
  async loadCallHierarchyAt(
    filePath: string,
    position: LspPosition,
    direction?: CallHierarchyDirection,
  ): Promise<void> {
    const nextDir = direction ?? this.callHierarchyDirection();
    this.callHierarchyDirection.set(nextDir);
    this.requestedHierarchyMode.set('call');
    this.requestedHierarchySeq.update((v) => v + 1);
    if (!filePath || !this.lspService?.isDesktopLive()) {
      this.loadCallHierarchy(this.callHierarchyTarget(), nextDir);
      return;
    }
    const result = await this.lspService.requestCallHierarchy(filePath, position);
    this.lastLspCallHierarchy = result;
    if (result.root) {
      this.callHierarchyTarget.set(result.root.name);
      this.callHierarchy.set(
        projectLspCallHierarchy(result, nextDir, this.lspService.workspaceRoot()),
      );
    } else {
      this.callHierarchy.set([]);
    }
  }

  async loadTypeHierarchyAt(
    filePath: string,
    position: LspPosition,
    direction?: TypeHierarchyDirection,
  ): Promise<void> {
    const nextDir = direction ?? this.typeHierarchyDirection();
    this.typeHierarchyDirection.set(nextDir);
    this.requestedHierarchyMode.set('type');
    this.requestedHierarchySeq.update((v) => v + 1);
    if (!filePath || !this.lspService?.isDesktopLive()) {
      this.loadTypeHierarchy(this.typeHierarchyTarget(), nextDir);
      return;
    }
    const result = await this.lspService.requestTypeHierarchy(filePath, position);
    this.lastLspTypeHierarchy = result;
    if (result.root) {
      this.typeHierarchyTarget.set(result.root.name);
      this.typeHierarchy.set(
        projectLspTypeHierarchy(result, nextDir, this.lspService.workspaceRoot()),
      );
    } else {
      this.typeHierarchy.set([]);
    }
  }

  loadCallHierarchy(symbolName: string, direction?: CallHierarchyDirection): void {
    const nextDir = direction ?? this.callHierarchyDirection();
    const cleaned = symbolName.trim() || this.callHierarchyTarget();
    this.callHierarchyTarget.set(cleaned);
    this.callHierarchyDirection.set(nextDir);
    if (this.backend) {
      this.callHierarchy.set(
        this.lastLspCallHierarchy?.root && this.lastLspCallHierarchy.root.name === cleaned
          ? projectLspCallHierarchy(
              this.lastLspCallHierarchy,
              nextDir,
              this.lspService?.workspaceRoot(),
            )
          : [],
      );
      return;
    }
    this.callHierarchy.set(buildCallHierarchyTree(cleaned, nextDir));
  }

  setCallHierarchyDirection(direction: CallHierarchyDirection): void {
    this.loadCallHierarchy(this.callHierarchyTarget(), direction);
  }

  loadTypeHierarchy(typeName: string, direction?: TypeHierarchyDirection): void {
    const nextDir = direction ?? this.typeHierarchyDirection();
    const cleaned = typeName.trim() || this.typeHierarchyTarget();
    this.typeHierarchyTarget.set(cleaned);
    this.typeHierarchyDirection.set(nextDir);
    if (this.backend) {
      this.typeHierarchy.set(
        this.lastLspTypeHierarchy?.root && this.lastLspTypeHierarchy.root.name === cleaned
          ? projectLspTypeHierarchy(
              this.lastLspTypeHierarchy,
              nextDir,
              this.lspService?.workspaceRoot(),
            )
          : [],
      );
      return;
    }
    this.typeHierarchy.set(buildTypeHierarchyTree(cleaned, nextDir));
  }

  setTypeHierarchyDirection(direction: TypeHierarchyDirection): void {
    this.loadTypeHierarchy(this.typeHierarchyTarget(), direction);
  }

  // --- File Timeline API (Prompt 024) ---
  setTimelineSourceFilter(source: 'all' | TimelineSource): void {
    this.timelineSourceFilter.set(source);
  }

  addLocalHistorySnapshot(
    filePath: string,
    title: string,
    snapshotContent: string,
    currentContent?: string,
  ): TimelineEntry {
    const entry = createTimelineSnapshotEntry(
      this.nextId('tl-lh'),
      filePath,
      title,
      snapshotContent,
      currentContent,
    );
    this.timelineEntries.update((prev) => [entry, ...prev]);
    if (this.backend?.putLocalHistoryLabel && filePath) {
      void this.backend.putLocalHistoryLabel(filePath, title, snapshotContent).catch(() => {
        // Keep local snapshot in memory if persistence fails.
      });
    }
    return entry;
  }

  buildTimelineDiffRequest(entry: TimelineEntry, currentBuffer?: string): TimelineDiffRequest {
    return createTimelineDiffRequest(entry, currentBuffer);
  }

  // --- Editor Macros API ---
  startMacroRecording(): void {
    this.recordedSteps.set([]);
    this.recordingMacro.set(true);
  }

  recordMacroStep(commandId: string, label: string, payload?: string): void {
    if (!this.recordingMacro()) {
      return;
    }
    const step: MacroActionStep = {
      id: this.nextId('step'),
      commandId,
      label,
      payload,
      timestampMs: Date.now(),
    };
    this.recordedSteps.update((prev) => [...prev, step]);
  }

  stopMacroRecording(saveAsName?: string): EditorMacro | null {
    this.recordingMacro.set(false);
    const steps = this.recordedSteps();
    const name = saveAsName?.trim();
    if (steps.length === 0 || !name) {
      return null;
    }
    return this.saveMacro(name, steps);
  }

  saveMacro(name: string, steps?: readonly MacroActionStep[], description?: string): EditorMacro {
    const macro = createEditorMacroEntry(
      this.nextId('macro'),
      name,
      this.macros().length + 1,
      steps ?? this.recordedSteps(),
      description,
    );
    this.macros.update((prev) => [macro, ...prev]);
    this.recordedSteps.set([]);
    this.recordingMacro.set(false);
    return macro;
  }

  playbackMacro(id: string): EditorMacro | null {
    let played: EditorMacro | null = null;
    this.macros.update((prev) =>
      prev.map((macro) => {
        if (macro.id !== id) {
          return macro;
        }
        played = { ...macro, runCount: macro.runCount + 1 };
        return played;
      }),
    );
    if (played) {
      this.lastPlayedMacro.set(played);
    }
    return played;
  }

  deleteMacro(id: string): void {
    this.macros.update((prev) => prev.filter((macro) => macro.id !== id));
    if (this.lastPlayedMacro()?.id === id) {
      this.lastPlayedMacro.set(null);
    }
  }

  // --- View Modes, Screencast HUD & Shortcut Trainer API ---
  toggleViewMode(mode: ViewModeKey): boolean {
    let nextValue = false;
    this.viewModes.update((prev) => {
      const toggled = computeToggledViewMode(prev, mode);
      nextValue = toggled.value;
      return toggled.next;
    });
    return nextValue;
  }

  setViewMode(mode: ViewModeKey, enabled: boolean): void {
    this.viewModes.update((prev) => ({ ...prev, [mode]: enabled }));
  }

  pushKeystroke(keys: string, commandLabel?: string): KeystrokeHudEvent | null {
    const clean = keys.trim();
    if (!this.viewModes().screencastMode || !clean) {
      return null;
    }
    const event: KeystrokeHudEvent = {
      id: this.nextId('hud'),
      keys: clean,
      commandLabel,
      timestampMs: Date.now(),
    };
    this.screencastEvents.update((prev) => [event, ...prev].slice(0, 8));
    return event;
  }

  clearKeystrokes(): void {
    this.screencastEvents.set([]);
  }

  recordMouseActionForTrainer(
    actionId: string,
    actionLabel: string,
    shortcut: string,
  ): ShortcutHint | null {
    if (!this.viewModes().shortcutTrainerEnabled) {
      return null;
    }
    let result: ShortcutHint | null = null;
    this.shortcutHints.update((prev) => {
      const updated = upsertShortcutHint(prev, actionId, actionLabel, shortcut, () =>
        this.nextId('hint'),
      );
      result = updated.entry;
      return updated.hints;
    });
    return result;
  }

  dismissShortcutHint(id: string): void {
    this.shortcutHints.update((prev) => prev.filter((item) => item.id !== id));
  }

  resetShortcutTrainer(): void {
    this.shortcutHints.set([]);
  }

  // --- Prompt 029 Helpers: Actions on Save & Safe Move ---
  updateActionsOnSave(patch: Partial<ActionsOnSaveConfig>): void {
    this.actionsOnSave.update((prev) => ({ ...prev, ...patch }));
  }

  runActionsOnSave(filePath: string, content: string): ActionsOnSaveResult {
    return applyActionsOnSaveTransform(this.actionsOnSave(), filePath, content);
  }

  previewSafeMove(sourcePath: string, targetPath: string): SafeMovePreview {
    return computeSafeMovePreview(this.ssrCorpus(), sourcePath, targetPath, this.nextId('lh-move'));
  }

  applySafeMove(sourcePath: string, targetPath: string): SafeMovePreview {
    const preview = this.previewSafeMove(sourcePath, targetPath);
    this.addLocalHistorySnapshot(
      sourcePath,
      `Safe Move backup -> ${basenameOf(targetPath)}`,
      `// Snapshot captured prior to moving ${sourcePath} to ${targetPath}\n`,
    );
    return preview;
  }

  private patchScratchRunResult(
    id: string,
    status: 'ok' | 'error',
    output: string,
  ): ScratchFileEntry | null {
    let updated: ScratchFileEntry | null = null;
    this.scratches.update((prev) =>
      prev.map((item) => {
        if (item.id !== id) {
          return item;
        }
        updated = { ...item, lastRunStatus: status, lastRunOutput: output };
        return updated;
      }),
    );
    return updated;
  }

  private nextId(prefix: string): string {
    this.idCounter += 1;
    return `${prefix}-${this.idCounter}`;
  }
}
