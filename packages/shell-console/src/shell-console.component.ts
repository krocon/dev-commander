import {
  Component,
  DestroyRef,
  ElementRef,
  OnInit,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
  viewChildren,
} from '@angular/core';
import { DcIconComponent, onGlobalPointerDownOutside } from '@dev-commander/ui-kit';
import {
  TerminalAiCommandGenerator,
  TerminalErrorFixExplainer,
  TerminalExplainErrorEvent,
  TerminalSharedMode,
} from './shell-ai-agent';
import { ShellAiPromptBarComponent } from './shell-ai-prompt-bar.component';
import {
  CustomProfileSpec,
  SHELL_BACKEND_API,
  ShellFileLinkEvent,
  ShellKind,
  ShellOutputChunk,
  ShellProfile,
  ShellSessionInfo,
} from './shell-backend.api';
import {
  TerminalPaneState,
  TerminalStartError,
  TerminalTabState,
  applyChunkToTabs,
  buildAdHocCommandProfile,
  buildCustomProfileSpec,
  buildFallbackExplainErrorEvent,
  buildFocusedPaneError,
  buildShellTabHeaderItem,
  buildSpawnShellRequest,
  classifyHostKeyAction,
  clearTabSessionBuffers,
  closeAllBackendSessions,
  closeTabBackendSessions,
  computeNewTabTitle,
  createPaneStateFromSession,
  deliverRawChunkToViewport,
  describeTerminalStartError,
  flushPendingRawChunks,
  formatStartErrorAnnouncement,
  formatStartErrorTitle,
  getActivePaneOfTab,
  normalizePathForCompare,
  performViewportSearch,
  refitTabViewports,
  resolvePreferredShellProfile,
  resolveProfileById,
  trackPaneLineInput,
  updatePaneInTabs,
  updateTabById,
} from './shell-console.helper';
import { ShellTabBarComponent, ShellTabHeaderItem } from './shell-tab-bar.component';
import {
  TerminalPaneViewportComponent,
  TerminalSearchStatus,
  TerminalViewportSize,
} from './terminal-pane-viewport.component';

export {
  describeTerminalStartError,
  type TerminalSplitMode,
  type TerminalStartError,
} from './shell-console.helper';

let nextTabSeq = 1;

@Component({
  selector: 'dc-shell-console',
  imports: [
    DcIconComponent,
    ShellTabBarComponent,
    ShellAiPromptBarComponent,
    TerminalPaneViewportComponent,
  ],
  host: { '(keydown)': 'onHostKeydown($event)' },
  templateUrl: './shell-console.component.html',
  styleUrl: './shell-console.component.css',
})
export class ShellConsoleComponent implements OnInit {
  private readonly backend = inject(SHELL_BACKEND_API);
  private readonly destroyRef = inject(DestroyRef);
  private readonly aiPromptBar = viewChild(ShellAiPromptBarComponent);
  private readonly searchInput = viewChild<ElementRef<HTMLInputElement>>('searchInput');
  private readonly paneViewports = viewChildren(TerminalPaneViewportComponent);

  readonly initialCwd = input<string>('/workspace/dev-commander');
  readonly consoleFont = input<string>('var(--dc-font-mono)');
  readonly consoleFontSize = input<number>(13);
  readonly cursorStyle = input<'block' | 'bar' | 'underline'>('bar');
  readonly defaultProfileId = input<string>('');
  readonly autoStart = input<boolean>(true);
  readonly sharedMode = input<TerminalSharedMode>('none');
  readonly aiAvailable = input<boolean>(true);
  readonly isDesktop = input<boolean>(false);
  readonly aiDisabledHint = input<string>('Configure an AI provider in Settings');
  readonly aiCommandGenerator = input<TerminalAiCommandGenerator | null>(null);
  readonly errorFixExplainer = input<TerminalErrorFixExplainer | null>(null);

  readonly fileLinkClicked = output<ShellFileLinkEvent>();
  readonly urlLinkClicked = output<string>();
  readonly activeCwdChanged = output<string>();
  readonly explainErrorRequested = output<TerminalExplainErrorEvent>();
  /** Emits the blocked working directory when the user asks to trust it from the terminal. */
  readonly trustFolderRequested = output<string>();
  readonly securityCenterRequested = output<void>();

  readonly profiles = signal<readonly ShellProfile[]>([]);
  readonly customProfiles = signal<readonly CustomProfileSpec[]>([]);
  readonly tabs = signal<readonly TerminalTabState[]>([]);
  readonly activeTabId = signal<string | null>(null);

  readonly profileMenuOpen = signal<boolean>(false);
  readonly aiMenuOpen = signal<boolean>(false);
  readonly aiPromptOpen = signal<boolean>(false);
  readonly errorBannerDismissed = signal<boolean>(false);
  readonly renamingTabId = signal<string | null>(null);
  readonly renameDraft = signal<string>('');

  readonly searchOpen = signal<boolean>(false);
  readonly searchQuery = signal<string>('');
  readonly searchResultIndex = signal<number>(0);
  readonly searchResultCount = signal<number>(0);
  readonly liveStatusMessage = signal<string>('');
  /** Last failed attempt to start a shell; rendered instead of failing silently. */
  readonly startError = signal<TerminalStartError | null>(null);
  readonly starting = signal<boolean>(false);
  readonly trustPending = signal<boolean>(false);

  readonly customFormOpen = signal<boolean>(false);
  readonly customKind = signal<ShellKind>('shell');
  readonly customLabel = signal<string>('');
  readonly customCommand = signal<string>('');
  readonly customArgs = signal<string>('');

  readonly shellProfiles = computed(() => this.profiles().filter((p) => p.kind === 'shell'));
  readonly aiAgentProfiles = computed(() => this.profiles().filter((p) => p.kind === 'aiAgent'));
  readonly tabHeaders = computed<readonly ShellTabHeaderItem[]>(() =>
    this.tabs().map(buildShellTabHeaderItem),
  );
  readonly activeTab = computed(
    () => this.tabs().find((tab) => tab.id === this.activeTabId()) ?? null,
  );
  readonly activeTabHeader = computed<ShellTabHeaderItem | null>(() => {
    const tab = this.activeTab();
    return tab ? buildShellTabHeaderItem(tab) : null;
  });
  readonly activeCwd = computed(() => {
    const tab = this.activeTab();
    return tab ? getActivePaneOfTab(tab).cwd : this.initialCwd();
  });
  readonly focusedPaneState = computed(() => {
    const tab = this.activeTab();
    return tab ? getActivePaneOfTab(tab) : null;
  });
  readonly focusedPaneError = computed<TerminalExplainErrorEvent | null>(() =>
    buildFocusedPaneError(this.focusedPaneState(), this.errorBannerDismissed()),
  );

  private readonly pendingRawBySession = new Map<string, string[]>();
  private readonly lineInputTrackers = new Map<string, string>();
  private defaultCols = 120;
  private defaultRows = 32;
  private lastKnownInitialCwd: string | null = null;
  private profileDetectSeq = 0;
  private pendingSpawns = 0;
  private initialized = false;
  private pendingAutoStartForCwd = false;
  private readyResolve!: () => void;
  private readonly ready: Promise<void> = new Promise<void>((resolve) => {
    this.readyResolve = resolve;
  });

  constructor() {
    onGlobalPointerDownOutside('.shell-menu-anchor', () => this.onDocumentPointerDown());
    effect(() => {
      const nextCwd = this.initialCwd().trim();
      if (this.lastKnownInitialCwd === null) {
        this.lastKnownInitialCwd = nextCwd;
        return;
      }
      if (!nextCwd || nextCwd === this.lastKnownInitialCwd) {
        return;
      }
      this.lastKnownInitialCwd = nextCwd;
      const shouldRetryStart =
        this.initialized &&
        this.autoStart() &&
        this.tabs().length === 0 &&
        !this.starting() &&
        (this.pendingAutoStartForCwd || this.startError() !== null);
      if (shouldRetryStart) {
        this.pendingAutoStartForCwd = false;
        this.startError.set(null);
      }
      void this.refreshProfilesForCwd(nextCwd)
        .catch(() => {
          // Profile detection is best effort; the backend still resolves a default shell.
        })
        .then(() => {
          if (shouldRetryStart && this.tabs().length === 0 && !this.starting()) {
            return this.startTerminalFromUi();
          }
          return undefined;
        });
    });

    effect(() => {
      this.activeCwdChanged.emit(this.activeCwd());
    });

    effect(() => {
      // Flush any raw chunks that arrived while a viewport component was initializing.
      flushPendingRawChunks(this.pendingRawBySession, this.paneViewports());
    });

    this.destroyRef.onDestroy(() => {
      this.pendingRawBySession.clear();
      this.lineInputTrackers.clear();
      closeAllBackendSessions(this.backend, this.tabs());
    });
  }

  ngOnInit(): void {
    if (this.initialized) {
      return;
    }
    this.initialized = true;
    void this.initialize().finally(() => this.readyResolve());
  }

  async openDefaultTab(): Promise<void> {
    await this.spawnNewTab(this.resolveDefaultShellProfile());
  }

  /** Button / menu entry point: a failed start is shown in the panel, never thrown. */
  async startTerminalFromUi(): Promise<boolean> {
    return this.settleUiStart(this.openDefaultTab());
  }

  async launchProfileFromUi(profile: ShellProfile): Promise<boolean> {
    return this.settleUiStart(this.launchProfile(profile));
  }

  async splitActiveTabFromUi(mode: 'right' | 'down'): Promise<boolean> {
    return this.settleUiStart(this.splitActiveTab(mode));
  }

  /**
   * Called by the host once the folder was trusted (or the request failed), so the
   * terminal can start right away instead of asking for a second click.
   */
  async completeTrustRequest(trusted: boolean): Promise<boolean> {
    this.trustPending.set(false);
    return trusted ? this.retryBlockedStart() : false;
  }

  /**
   * Starts the terminal again after trust was granted anywhere in the IDE. Does nothing
   * unless the last start was refused by Restricted Mode.
   */
  async retryBlockedStart(): Promise<boolean> {
    if (this.startError()?.kind !== 'restricted') {
      return false;
    }
    if (this.tabs().length > 0) {
      this.startError.set(null);
      return true;
    }
    return this.starting() ? false : this.startTerminalFromUi();
  }

  requestTrustFolder(): void {
    const err = this.startError();
    if (!err || this.trustPending()) {
      return;
    }
    this.trustPending.set(true);
    this.trustFolderRequested.emit(err.cwd);
  }

  dismissStartError(): void {
    this.startError.set(null);
  }

  startErrorTitle(err: TerminalStartError): string {
    return formatStartErrorTitle(err);
  }

  private async settleUiStart(attempt: Promise<void>): Promise<boolean> {
    try {
      await attempt;
      return true;
    } catch {
      // createPaneSession already recorded the failure in startError.
      return false;
    }
  }

  async openNewTabInCwd(cwd: string): Promise<void> {
    await this.spawnNewTab(this.resolveDefaultShellProfile(), cwd);
  }

  private resolveDefaultShellProfile(): ShellProfile | undefined {
    return resolvePreferredShellProfile(
      this.profiles(),
      this.shellProfiles(),
      this.defaultProfileId(),
    );
  }

  async launchProfile(profile: ShellProfile): Promise<void> {
    this.profileMenuOpen.set(false);
    this.aiMenuOpen.set(false);
    await this.spawnNewTab(profile);
  }

  async launchProfileById(profileId: string, cwd?: string): Promise<void> {
    await this.spawnNewTab(
      resolveProfileById(this.profiles(), this.shellProfiles(), profileId),
      cwd,
    );
  }

  /**
   * Opens a dedicated interactive PTY tab executing an explicit command + arguments
   * (e.g., `docker exec -it <container> /bin/sh` or `ssh host`).
   */
  async openCommandTab(
    label: string,
    command: string,
    args: readonly string[] = [],
    cwd?: string,
  ): Promise<void> {
    await this.spawnNewTab(buildAdHocCommandProfile(label, command, args), cwd);
  }

  async runCommandInActiveTab(command: string, cwd?: string): Promise<void> {
    // Wait for profile detection and the auto-started tab so a command that arrives
    // while the console is still mounting does not open a second tab.
    await this.ready;
    const requestedCwd = cwd?.trim() || undefined;
    const currentPane = this.focusedPaneState();
    const cwdMismatch =
      Boolean(requestedCwd) &&
      (!currentPane ||
        normalizePathForCompare(currentPane.cwd) !== normalizePathForCompare(requestedCwd!));

    if (this.tabs().length === 0 || cwdMismatch) {
      await this.spawnNewTab(this.resolveDefaultShellProfile(), requestedCwd);
    }
    const tab = this.activeTab();
    if (!tab) {
      return;
    }
    const pane = getActivePaneOfTab(tab);
    this.errorBannerDismissed.set(false);
    this.updatePane(tab.id, tab.focusedPane, (p) => ({
      ...p,
      lastCommand: command,
      lastExitCode: undefined,
    }));
    await this.backend.writeInput(pane.sessionId, `${command}\r`);
  }

  toggleAiPrompt(): void {
    const next = !this.aiPromptOpen();
    this.aiPromptOpen.set(next);
    if (next) {
      queueMicrotask(() => this.aiPromptBar()?.focusGoalInput());
    }
  }

  async runAiCommand(command: string): Promise<void> {
    this.aiPromptOpen.set(false);
    await this.runCommandInActiveTab(command);
  }

  insertAiCommand(command: string): void {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    const pane = getActivePaneOfTab(current);
    this.updatePane(current.id, current.focusedPane, (p) => ({ ...p, inputDraft: command }));
    this.aiPromptOpen.set(false);
    if (!pane.exited && command.length > 0) {
      void this.backend.writeInput(pane.sessionId, command);
      this.findViewport(pane.sessionId)?.focus();
    }
  }

  reportCommandExit(exitCode: number, command?: string): void {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    this.errorBannerDismissed.set(false);
    this.updatePane(current.id, current.focusedPane, (pane) => ({
      ...pane,
      lastCommand: command ?? pane.lastCommand,
      lastExitCode: exitCode,
    }));
  }

  requestExplainError(event: TerminalExplainErrorEvent): void {
    this.explainErrorRequested.emit(event);
  }

  explainOrFixSelection(explicitError?: TerminalExplainErrorEvent): void {
    if (!this.aiAvailable()) {
      return;
    }
    const pane = this.focusedPaneState();
    const viewport = pane ? this.findViewport(pane.sessionId) : null;
    const selectedText = viewport?.getSelectionText().trim() ?? '';
    const recentLines = explicitError?.recentOutput ?? pane?.recentPlainLines.slice(-40) ?? [];
    const outputToExplain = selectedText || recentLines.join('\n').trim();

    if (this.errorFixExplainer()) {
      this.aiPromptOpen.set(true);
      queueMicrotask(() => {
        void this.aiPromptBar()?.explainSelectedOutput(
          outputToExplain || 'No terminal output selected.',
          explicitError?.command ?? pane?.lastCommand ?? null,
          explicitError?.exitCode ?? pane?.lastExitCode ?? null,
        );
      });
      return;
    }

    if (explicitError) {
      this.explainErrorRequested.emit(explicitError);
    } else if (pane) {
      this.explainErrorRequested.emit(
        buildFallbackExplainErrorEvent(pane, selectedText, recentLines),
      );
    }
  }

  dismissPaneError(): void {
    this.errorBannerDismissed.set(true);
  }

  async splitActiveTab(mode: 'right' | 'down'): Promise<void> {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    if (current.secondary) {
      this.updateTab(current.id, (tab) => ({ ...tab, splitMode: mode }));
      queueMicrotask(() => refitTabViewports(this.activeTab(), this.paneViewports()));
      return;
    }
    const pane = await this.createPaneSession(this.resolveDefaultShellProfile(), this.activeCwd());
    this.updateTab(current.id, (tab) => ({
      ...tab,
      splitMode: mode,
      secondary: pane,
      focusedPane: 'secondary',
    }));
    queueMicrotask(() => {
      refitTabViewports(this.activeTab(), this.paneViewports());
      this.findViewport(pane.sessionId)?.focus();
    });
  }

  async closeSplitPane(): Promise<void> {
    const current = this.activeTab();
    if (!current?.secondary) {
      return;
    }
    const closingSessionId = current.secondary.sessionId;
    this.pendingRawBySession.delete(closingSessionId);
    this.lineInputTrackers.delete(closingSessionId);
    this.updateTab(current.id, (tab) => ({
      ...tab,
      splitMode: 'none',
      secondary: undefined,
      focusedPane: 'primary',
    }));
    await this.backend.closeSession(closingSessionId);
    queueMicrotask(() => {
      refitTabViewports(this.activeTab(), this.paneViewports());
      this.findViewport(current.primary.sessionId)?.focus();
    });
  }

  selectTab(tabId: string): void {
    this.activeTabId.set(tabId);
    this.searchResultIndex.set(0);
    this.searchResultCount.set(0);
    queueMicrotask(() => {
      refitTabViewports(this.activeTab(), this.paneViewports());
      const pane = this.focusedPaneState();
      if (pane) {
        this.findViewport(pane.sessionId)?.focus();
      }
    });
  }

  focusPane(which: 'primary' | 'secondary'): void {
    const current = this.activeTab();
    if (current) {
      this.updateTab(current.id, (tab) => ({ ...tab, focusedPane: which }));
    }
  }

  async closeTab(tabId: string): Promise<void> {
    const existing = this.tabs().find((t) => t.id === tabId);
    if (!existing) {
      return;
    }
    clearTabSessionBuffers(this.pendingRawBySession, this.lineInputTrackers, existing);
    this.tabs.update((list) => list.filter((t) => t.id !== tabId));
    if (this.activeTabId() === tabId) {
      const remaining = this.tabs();
      this.activeTabId.set(remaining.length > 0 ? remaining[remaining.length - 1].id : null);
    }
    await closeTabBackendSessions(this.backend, existing);
  }

  startRename(tab: TerminalTabState): void {
    this.renamingTabId.set(tab.id);
    this.renameDraft.set(tab.title);
  }

  startRenameById(tabId: string): void {
    const found = this.tabs().find((t) => t.id === tabId);
    if (found) {
      this.startRename(found);
    }
  }

  commitRename(tabId: string): void {
    if (this.renamingTabId() !== tabId) {
      return;
    }
    const trimmed = this.renameDraft().trim();
    if (trimmed) {
      this.updateTab(tabId, (tab) => ({ ...tab, title: trimmed, customTitle: true }));
    }
    this.renamingTabId.set(null);
  }

  cancelRename(): void {
    this.renamingTabId.set(null);
  }

  toggleProfileMenu(): void {
    this.aiMenuOpen.set(false);
    this.profileMenuOpen.update((open) => !open);
  }

  toggleAiMenu(): void {
    this.profileMenuOpen.set(false);
    this.aiMenuOpen.update((open) => !open);
  }

  openCustomProfileForm(kind: ShellKind): void {
    this.profileMenuOpen.set(false);
    this.aiMenuOpen.set(false);
    this.customKind.set(kind);
    this.customLabel.set('');
    this.customCommand.set('');
    this.customArgs.set('');
    this.customFormOpen.set(true);
  }

  async saveCustomProfile(): Promise<void> {
    const spec = buildCustomProfileSpec(
      this.customKind(),
      this.customLabel(),
      this.customCommand(),
      this.customArgs(),
    );
    if (!spec) {
      return;
    }
    const nextCustom = [...this.customProfiles().filter((c) => c.id !== spec.id), spec];
    this.customProfiles.set(nextCustom);
    const updated = await this.backend.detectProfiles(nextCustom, this.initialCwd());
    this.profiles.set(updated);
    this.customFormOpen.set(false);
    const created = updated.find((p) => p.id === spec.id);
    if (created) {
      await this.launchProfileFromUi(created);
    }
  }

  toggleSearch(): void {
    if (this.searchOpen()) {
      this.closeSearch();
    } else {
      this.openSearchBar();
    }
  }

  closeSearch(): void {
    this.searchOpen.set(false);
    this.searchResultIndex.set(0);
    this.searchResultCount.set(0);
    const pane = this.focusedPaneState();
    if (pane) {
      const viewport = this.findViewport(pane.sessionId);
      viewport?.clearSearch();
      viewport?.focus();
    }
  }

  onSearchQueryInput(event: Event): void {
    const query = this.inputValue(event);
    this.searchQuery.set(query);
    this.executeViewportSearch(query, 'next');
  }

  onSearchEnter(event: Event): void {
    if ((event as KeyboardEvent).shiftKey) {
      this.prevSearchMatch();
    } else {
      this.nextSearchMatch();
    }
  }

  nextSearchMatch(): void {
    this.executeViewportSearch(this.searchQuery(), 'next');
  }

  prevSearchMatch(): void {
    this.executeViewportSearch(this.searchQuery(), 'prev');
  }

  onViewportSearchResults(sessionId: string, status: TerminalSearchStatus): void {
    if (this.focusedPaneState()?.sessionId === sessionId) {
      this.searchResultCount.set(Math.max(0, status.resultCount));
      this.searchResultIndex.set(Math.max(0, status.resultIndex));
    }
  }

  clearFocusedPane(): void {
    const current = this.activeTab();
    if (!current) {
      return;
    }
    this.findViewport(getActivePaneOfTab(current).sessionId)?.clear();
    this.clearPaneContext(current.id, current.focusedPane);
  }

  clearPaneContext(tabId: string, which: 'primary' | 'secondary'): void {
    this.updatePane(tabId, which, (pane) => ({ ...pane, recentPlainLines: [] }));
  }

  async interruptFocusedPane(): Promise<void> {
    const pane = this.focusedPaneState();
    if (pane && !pane.exited) {
      await this.backend.sendSignal(pane.sessionId, 'interrupt');
    }
  }

  onPaneTerminalData(
    tabId: string,
    which: 'primary' | 'secondary',
    sessionId: string,
    data: string,
  ): void {
    const submitted = trackPaneLineInput(this.lineInputTrackers, sessionId, data);
    if (submitted) {
      this.errorBannerDismissed.set(false);
      this.updatePane(tabId, which, (p) => ({
        ...p,
        lastCommand: submitted,
        lastExitCode: undefined,
      }));
    }
    void this.backend.writeInput(sessionId, data);
  }

  onPaneResized(
    tabId: string,
    which: 'primary' | 'secondary',
    sessionId: string,
    size: TerminalViewportSize,
  ): void {
    this.defaultCols = size.cols;
    this.defaultRows = size.rows;
    this.updatePane(tabId, which, (pane) => ({ ...pane, cols: size.cols, rows: size.rows }));
    void this.backend.resizeSession(sessionId, size.cols, size.rows);
  }

  onDocumentPointerDown(): void {
    if (this.profileMenuOpen()) {
      this.profileMenuOpen.set(false);
    }
    if (this.aiMenuOpen()) {
      this.aiMenuOpen.set(false);
    }
  }

  onHostKeydown(event: KeyboardEvent): void {
    const pane = this.focusedPaneState();
    const action = classifyHostKeyAction(
      event,
      pane ? this.findViewport(pane.sessionId) : undefined,
    );
    if (action === 'toggleAi') {
      event.preventDefault();
      this.toggleAiPrompt();
    } else if (action === 'openSearch') {
      event.preventDefault();
      this.openSearchBar();
    } else if (action === 'escape') {
      this.profileMenuOpen.set(false);
      this.aiMenuOpen.set(false);
      this.customFormOpen.set(false);
      this.aiPromptOpen.set(false);
      if (this.searchOpen()) {
        this.closeSearch();
      }
    }
  }

  inputValue(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  private openSearchBar(): void {
    this.searchOpen.set(true);
    queueMicrotask(() => {
      const inputEl = this.searchInput()?.nativeElement;
      inputEl?.focus();
      inputEl?.select();
    });
  }

  private async initialize(): Promise<void> {
    const cwd = this.initialCwd().trim();
    if (!cwd) {
      this.pendingAutoStartForCwd = this.autoStart();
      return;
    }
    try {
      await this.refreshProfilesForCwd(cwd);
    } catch {
      // Profile detection is best effort; the backend still resolves a default shell.
    }
    if (this.autoStart() && this.tabs().length === 0) {
      await this.startTerminalFromUi();
    }
  }

  private async refreshProfilesForCwd(cwd: string): Promise<void> {
    const seq = ++this.profileDetectSeq;
    const detected = await this.backend.detectProfiles(this.customProfiles(), cwd);
    if (seq === this.profileDetectSeq) {
      this.profiles.set(detected);
    }
  }

  private async spawnNewTab(profile?: ShellProfile, cwdOverride?: string): Promise<void> {
    const cwd = cwdOverride?.trim() || this.initialCwd().trim() || this.activeCwd();
    const pane = await this.createPaneSession(profile, cwd);
    const id = `term-tab-${nextTabSeq++}`;
    const { title, customTitle } = computeNewTabTitle(profile, this.tabs());
    const tab: TerminalTabState = {
      id,
      title,
      customTitle,
      kind: profile?.kind ?? 'shell',
      primary: pane,
      splitMode: 'none',
      focusedPane: 'primary',
    };
    this.tabs.update((list) => [...list, tab]);
    this.activeTabId.set(id);
    queueMicrotask(() => this.findViewport(pane.sessionId)?.focus());
  }

  private async createPaneSession(
    profile: ShellProfile | undefined,
    cwd: string,
  ): Promise<TerminalPaneState> {
    const bufferedChunks: ShellOutputChunk[] = [];
    let registeredSessionId: string | null = null;
    let info: ShellSessionInfo;
    this.pendingSpawns += 1;
    this.starting.set(true);
    try {
      const req = buildSpawnShellRequest(profile, cwd, this.defaultCols, this.defaultRows);
      info = await this.backend.spawnSession(req, (chunk) => {
        if (!registeredSessionId) {
          bufferedChunks.push(chunk);
          return;
        }
        this.applyChunkToSession(chunk);
      });
    } catch (error) {
      const startError = describeTerminalStartError(error, cwd);
      this.startError.set(startError);
      this.liveStatusMessage.set(formatStartErrorAnnouncement(startError));
      // Callers such as runCommandInActiveTab rely on the rejection to report it themselves.
      throw error;
    } finally {
      this.pendingSpawns -= 1;
      this.starting.set(this.pendingSpawns > 0);
    }
    this.startError.set(null);
    registeredSessionId = info.sessionId;
    return createPaneStateFromSession(info, bufferedChunks);
  }

  private applyChunkToSession(chunk: ShellOutputChunk): void {
    if (chunk.exitCode !== undefined && chunk.exitCode !== 0) {
      this.errorBannerDismissed.set(false);
    }
    deliverRawChunkToViewport(
      this.pendingRawBySession,
      chunk.sessionId,
      chunk.raw,
      this.findViewport(chunk.sessionId),
    );
    this.tabs.update((list) => applyChunkToTabs(list, chunk));
  }

  private executeViewportSearch(query: string, direction: 'next' | 'prev'): void {
    const pane = this.focusedPaneState();
    const viewport = pane ? this.findViewport(pane.sessionId) : undefined;
    const result = performViewportSearch(
      pane,
      viewport,
      query,
      direction,
      this.searchResultIndex(),
    );
    if (result) {
      this.searchResultCount.set(result.count);
      this.searchResultIndex.set(result.index);
    }
  }

  private findViewport(sessionId: string): TerminalPaneViewportComponent | undefined {
    return this.paneViewports().find((vp) => vp.sessionId() === sessionId);
  }

  private updateTab(tabId: string, updater: (tab: TerminalTabState) => TerminalTabState): void {
    this.tabs.update((list) => updateTabById(list, tabId, updater));
  }

  private updatePane(
    tabId: string,
    which: 'primary' | 'secondary',
    updater: (pane: TerminalPaneState) => TerminalPaneState,
  ): void {
    this.tabs.update((list) => updatePaneInTabs(list, tabId, which, updater));
  }
}
