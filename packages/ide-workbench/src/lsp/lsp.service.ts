import { createLazyBackendProxy } from '@dev-commander/ui-kit';
import type { BrowserLspBackendFake } from './lsp.in-memory';
import { Injectable, computed, inject, signal } from '@angular/core';
import {
  CustomLspServersSnapshot,
  InspectionHealth,
  JavaEnvironmentInfo,
  LSP_BACKEND_API,
  LanguagePackStatus,
  LanguagePackSuggestion,
  LspBackendApi,
  LspCodeAction,
  LspDiagnostic,
  LspEvent,
  LspInstallProgress,
  LspProgressStatus,
  LspPullDiagnosticsResult,
  LspRegistryServerStatus,
  LspServerKind,
  LspServerStatus,
  LspWorkspaceDiagnosticsResult,
  LspWorkspaceEdit,
  LspWorkspaceEditPreview,
  PendingApplyEditRequest,
  ProblemsScope,
  ProblemsSeverityFilter,
  PythonEnvDiscoveryResult,
} from './lsp.models';
import { LspRegistryBase } from './lsp-registry.base';
import {
  buildFallbackWorkspaceEditPreview,
  diagnosticKey,
  fileUriToPath,
  formatDiagnosticFileName,
  formatDiagnosticRelativePath,
  formatServerStateLabel,
  formatSeverityLabel,
  normalizeFsPath,
  parseFileLinkTarget,
  pathToFileUri,
  sameFsPath,
  serverInstanceKey,
  shortLspLabel,
} from './lsp-utils.helper';
export type { ParsedFileLinkTarget } from './lsp-utils.helper';
export {
  buildFallbackWorkspaceEditPreview,
  diagnosticKey,
  fileUriToPath,
  formatDiagnosticFileName,
  formatDiagnosticRelativePath,
  formatServerStateLabel,
  formatSeverityLabel,
  normalizeFsPath,
  parseFileLinkTarget,
  pathToFileUri,
  sameFsPath,
  shortLspLabel,
};

@Injectable({ providedIn: 'root' })
export class LspService extends LspRegistryBase {
  private readonly injectedBackend = inject(LSP_BACKEND_API, { optional: true });
  protected override readonly fallbackBackend = createLazyBackendProxy<
    BrowserLspBackendFake & { readonly isDesktopLive?: boolean }
  >(() => import('./lsp.in-memory').then((m) => new m.BrowserLspBackendFake()), {
    isDesktopLive: false,
  });

  protected override get backend(): LspBackendApi {
    return this.injectedBackend ?? this.fallbackBackend;
  }

  protected override readonly serversSignal = signal<readonly LspServerStatus[]>([]);
  protected override readonly diagnosticsSignal = signal<readonly LspDiagnostic[]>([]);
  private readonly activeFileUriSignal = signal<string | null>(
    this.injectedBackend === null
      ? 'file:///workspace/dev-commander/apps/ide/src/app/workbench.component.ts'
      : null,
  );
  protected override readonly workspaceRootSignal = signal<string>('');
  private readonly workspaceRevisionSignal = signal<number>(0);
  private readonly lastAppliedWorkspaceEditFilesSignal = signal<readonly string[]>([]);
  private readonly scopeSignal = signal<ProblemsScope>('project');
  private readonly severityFilterSignal = signal<ProblemsSeverityFilter>('all');
  private readonly searchQuerySignal = signal<string>('');
  private readonly selectedDiagnosticKeySignal = signal<string | null>(null);
  private readonly quickFixesSignal = signal<readonly LspCodeAction[]>([]);
  protected override readonly loadingSignal = signal<boolean>(false);
  protected override readonly pythonEnvironmentSignal = signal<PythonEnvDiscoveryResult | null>(
    null,
  );
  protected override readonly statusMessageSignal = signal<string | null>(null);
  protected override readonly errorMessageSignal = signal<string | null>(null);
  private readonly logsSignal = signal<Readonly<Partial<Record<LspServerKind, readonly string[]>>>>(
    {},
  );
  protected override readonly javaEnvironmentSignal = signal<JavaEnvironmentInfo | null>(null);
  protected override readonly registryServersSignal = signal<readonly LspRegistryServerStatus[]>(
    [],
  );
  protected override readonly languagePacksSignal = signal<readonly LanguagePackStatus[]>([]);
  protected override readonly customServersSignal = signal<CustomLspServersSnapshot>({
    userServers: [],
    projectServers: [],
    projectConfigPath: null,
    workspaceTrusted: false,
  });
  protected override readonly activeFileSuggestionSignal = signal<LanguagePackSuggestion | null>(
    null,
  );
  protected override readonly installingServerIdSignal = signal<string | null>(null);
  protected override readonly installProgressSignal = signal<LspInstallProgress | null>(null);
  protected override readonly installErrorSignal = signal<string | null>(null);
  private readonly pendingApplyEditSignal = signal<PendingApplyEditRequest | null>(null);
  private readonly pendingApplyEditQueue: PendingApplyEditRequest[] = [];
  private readonly activeProgressTokens = new Map<LspServerKind, Map<string, LspProgressStatus>>();
  private eventsSubscribed = false;

  readonly servers = this.serversSignal.asReadonly();
  readonly diagnostics = this.diagnosticsSignal.asReadonly();
  readonly activeFileUri = this.activeFileUriSignal.asReadonly();
  readonly scope = this.scopeSignal.asReadonly();
  readonly severityFilter = this.severityFilterSignal.asReadonly();
  readonly searchQuery = this.searchQuerySignal.asReadonly();
  readonly selectedDiagnosticKey = this.selectedDiagnosticKeySignal.asReadonly();
  readonly quickFixes = this.quickFixesSignal.asReadonly();
  readonly loading = this.loadingSignal.asReadonly();
  readonly pythonEnvironment = this.pythonEnvironmentSignal.asReadonly();
  readonly statusMessage = this.statusMessageSignal.asReadonly();
  readonly errorMessage = this.errorMessageSignal.asReadonly();
  readonly registryServers = this.registryServersSignal.asReadonly();
  readonly languagePacks = this.languagePacksSignal.asReadonly();
  readonly customServers = this.customServersSignal.asReadonly();
  readonly activeFileSuggestion = this.activeFileSuggestionSignal.asReadonly();
  readonly installingServerId = this.installingServerIdSignal.asReadonly();
  readonly installProgress = this.installProgressSignal.asReadonly();
  readonly installError = this.installErrorSignal.asReadonly();

  readonly activeFileRegistryServers = computed(() =>
    this.registryServersSignal().filter((s) => s.matchesActiveFile),
  );

  readonly missingActiveFileInstallableServer = computed(
    () =>
      this.registryServersSignal().find(
        (s) => s.matchesActiveFile && !s.installed && s.supportsAutoInstall,
      ) ?? null,
  );
  readonly serverLogs = this.logsSignal.asReadonly();
  readonly workspaceRoot = this.workspaceRootSignal.asReadonly();
  readonly workspaceRevision = this.workspaceRevisionSignal.asReadonly();
  readonly lastAppliedWorkspaceEditFiles = this.lastAppliedWorkspaceEditFilesSignal.asReadonly();
  readonly javaEnvironment = this.javaEnvironmentSignal.asReadonly();
  readonly pendingApplyEdit = this.pendingApplyEditSignal.asReadonly();

  readonly isDesktopLive = computed(() => Boolean(this.backend.isDesktopLive));

  readonly statusBarSummary = computed<{
    readonly label: string;
    readonly tooltip: string;
    readonly tone: 'ready' | 'indexing' | 'error' | 'idle';
    readonly primaryKind: LspServerKind | null;
  }>(() => {
    const installingId = this.installingServerIdSignal();
    if (installingId) {
      const prog = this.installProgressSignal();
      const pctStr =
        prog?.totalBytes && prog.totalBytes > 0
          ? ` ${Math.min(100, Math.round((prog.bytesDownloaded / prog.totalBytes) * 100))}%`
          : '';
      const regEntry = this.registryServersSignal().find((s) => s.id === installingId) ?? null;
      return {
        label: `Installing ${installingId}${pctStr}...`,
        tooltip: prog?.message ?? `Installing ${installingId} into isolated IDE directory...`,
        tone: 'indexing',
        primaryKind: regEntry?.serverKind ?? null,
      };
    }
    const list = this.serversSignal();
    const indexing = list.find((s) => s.state === 'indexing' || s.state === 'starting');
    if (indexing) {
      const pct = indexing.progress?.percentage;
      const pctStr = typeof pct === 'number' ? ` ${pct}%` : '';
      const title = indexing.progress?.title?.trim();
      return {
        label: `${shortLspLabel(indexing.kind)}: ${title || 'Indexing'}${pctStr}`,
        tooltip: indexing.message ?? `${indexing.name} indexing workspace`,
        tone: 'indexing',
        primaryKind: indexing.kind,
      };
    }
    const errored = list.find((s) => s.state === 'error');
    if (errored) {
      return {
        label: `${shortLspLabel(errored.kind)}: Error`,
        tooltip: errored.message ?? `${errored.name} encountered an error - click to restart`,
        tone: 'error',
        primaryKind: errored.kind,
      };
    }
    const ready = list.filter((s) => s.state === 'ready');
    if (ready.length > 0) {
      const primary = ready[0];
      const uniqueLabels = Array.from(new Set(ready.map((s) => shortLspLabel(s.kind))));
      return {
        label: `${uniqueLabels.join('/')}: Ready`,
        tooltip: ready
          .map((s) => {
            const enc = s.positionEncoding ? ` [${s.positionEncoding}]` : '';
            return `${s.name}${enc}: ${s.message ?? 'Ready'}`;
          })
          .join(' | '),
        tone: 'ready',
        primaryKind: primary.kind,
      };
    }
    const missing = list.find((s) => !s.binaryPath);
    if (missing) {
      return {
        label: 'LSP: Not Found',
        tooltip: missing.message ?? 'Install vtsls or rust-analyzer for live language intelligence',
        tone: 'idle',
        primaryKind: missing.kind,
      };
    }
    const detected = list[0];
    if (detected) {
      return {
        label: `${shortLspLabel(detected.kind)}: Idle`,
        tooltip: detected.message ?? `${detected.name} ready to start`,
        tone: 'idle',
        primaryKind: detected.kind,
      };
    }
    return {
      label: 'LSP: Idle',
      tooltip: 'Language servers idle',
      tone: 'idle',
      primaryKind: null,
    };
  });

  readonly scopedDiagnostics = computed<readonly LspDiagnostic[]>(() => {
    const all = this.diagnosticsSignal();
    if (this.scopeSignal() === 'project') {
      return all;
    }
    const activeUri = this.activeFileUriSignal();
    if (!activeUri) {
      return [];
    }
    return all.filter((d) => sameFsPath(d.uri, activeUri));
  });

  readonly errorCount = computed(
    () => this.scopedDiagnostics().filter((d) => d.severity === 'error').length,
  );

  readonly warningCount = computed(
    () => this.scopedDiagnostics().filter((d) => d.severity === 'warning').length,
  );

  readonly infoCount = computed(
    () =>
      this.scopedDiagnostics().filter((d) => d.severity === 'information' || d.severity === 'hint')
        .length,
  );

  readonly totalScopedCount = computed(() => this.scopedDiagnostics().length);

  readonly inspectionHealth = computed<InspectionHealth>(() => {
    if (this.errorCount() > 0) {
      return 'errors';
    }
    if (this.warningCount() > 0) {
      return 'warnings';
    }
    if (this.infoCount() > 0) {
      return 'info';
    }
    return 'clean';
  });

  readonly filteredDiagnostics = computed<readonly LspDiagnostic[]>(() => {
    const severity = this.severityFilterSignal();
    const query = this.searchQuerySignal().trim().toLowerCase();

    return this.scopedDiagnostics().filter((diag) => {
      if (severity === 'error' && diag.severity !== 'error') {
        return false;
      }
      if (severity === 'warning' && diag.severity !== 'warning') {
        return false;
      }
      if (severity === 'info' && diag.severity !== 'information' && diag.severity !== 'hint') {
        return false;
      }
      if (!query) {
        return true;
      }
      return (
        diag.message.toLowerCase().includes(query) ||
        diag.uri.toLowerCase().includes(query) ||
        (diag.code?.toLowerCase().includes(query) ?? false) ||
        (diag.source?.toLowerCase().includes(query) ?? false) ||
        (diag.serverKind?.toLowerCase().includes(query) ?? false)
      );
    });
  });

  readonly selectedDiagnostic = computed<LspDiagnostic | null>(() => {
    const key = this.selectedDiagnosticKeySignal();
    const items = this.filteredDiagnostics();
    if (!key) {
      return items[0] ?? null;
    }
    return items.find((d) => diagnosticKey(d) === key) ?? items[0] ?? null;
  });

  async initialize(): Promise<void> {
    if (!this.eventsSubscribed && this.backend.subscribeEvents) {
      this.eventsSubscribed = true;
      void this.backend.subscribeEvents((ev) => this.handleLiveEvent(ev));
    }
    await this.refresh();
  }

  setWorkspaceRoot(root: string): void {
    const trimmed = root.trim();
    if (!trimmed) {
      this.workspaceRootSignal.set('');
      this.backend.setWorkspaceRoot?.('');
      this.resetWorkspace();
      return;
    }
    const changed = this.workspaceRootSignal() !== trimmed;
    this.workspaceRootSignal.set(trimmed);
    if (changed) {
      this.capabilitiesCache.clear();
      this.activeProgressTokens.clear();
      this.logsSignal.set({});
      this.diagnosticsSignal.set([]);
      this.selectedDiagnosticKeySignal.set(null);
      this.quickFixesSignal.set([]);
      this.activeFileUriSignal.set(null);
      this.pendingApplyEditSignal.set(null);
      this.pendingApplyEditQueue.length = 0;
      this.workspaceRevisionSignal.update((rev) => rev + 1);
    }
    this.backend.setWorkspaceRoot?.(trimmed);
    void this.refresh();
  }

  resetWorkspace(): void {
    this.capabilitiesCache.clear();
    this.activeProgressTokens.clear();
    this.logsSignal.set({});
    this.activeFileUriSignal.set(null);
    this.selectedDiagnosticKeySignal.set(null);
    this.quickFixesSignal.set([]);
    this.statusMessageSignal.set(null);
    this.errorMessageSignal.set(null);
    this.pendingApplyEditSignal.set(null);
    this.pendingApplyEditQueue.length = 0;
    this.workspaceRevisionSignal.update((rev) => rev + 1);
    if (this.injectedBackend !== null) {
      this.diagnosticsSignal.set([]);
    }
  }

  async updateWorkspaceFolders(folders: readonly string[]): Promise<void> {
    if (!this.backend.updateWorkspaceFolders) {
      return;
    }
    try {
      await this.backend.updateWorkspaceFolders(folders);
    } catch {
      // Ignore if backend is shutting down.
    }
  }

  async setFormattingPriority(languageId: string, order: readonly LspServerKind[]): Promise<void> {
    if (!languageId.trim() || !this.backend.setFormattingPriority) {
      return;
    }
    try {
      await this.backend.setFormattingPriority(languageId.trim(), order);
    } catch {
      // Ignore if backend unavailable.
    }
  }

  async pullDiagnostics(filePath: string): Promise<LspPullDiagnosticsResult | null> {
    if (!filePath || !this.backend.pullDiagnostics) {
      return null;
    }
    const uri = pathToFileUri(filePath);
    try {
      const result = await this.backend.pullDiagnostics(uri);
      if (!result.unchanged) {
        this.diagnosticsSignal.update((current) => [
          ...current.filter((d) => !sameFsPath(d.uri, uri)),
          ...result.diagnostics,
        ]);
      }
      return result;
    } catch {
      return null;
    }
  }

  async pullWorkspaceDiagnostics(): Promise<LspWorkspaceDiagnosticsResult | null> {
    if (!this.backend.pullWorkspaceDiagnostics) {
      return null;
    }
    try {
      const result = await this.backend.pullWorkspaceDiagnostics();
      this.diagnosticsSignal.set(result.diagnostics);
      return result;
    } catch {
      return null;
    }
  }

  async previewWorkspaceEdit(
    edit: LspWorkspaceEdit,
    label?: string | null,
  ): Promise<LspWorkspaceEditPreview> {
    if (!this.backend.previewWorkspaceEdit) {
      return buildFallbackWorkspaceEditPreview(edit, label);
    }
    try {
      return await this.backend.previewWorkspaceEdit(edit, label);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      const fallback = buildFallbackWorkspaceEditPreview(edit, label);
      return {
        ...fallback,
        warnings: [...fallback.warnings, msg],
      };
    }
  }

  async applyWorkspaceEdit(edit: LspWorkspaceEdit): Promise<readonly string[]> {
    if (!this.backend.applyWorkspaceEdit) {
      return [];
    }
    return this.backend.applyWorkspaceEdit(edit);
  }

  async respondApplyEdit(
    editId: string,
    approved: boolean,
    edit?: LspWorkspaceEdit | null,
    failureReason?: string | null,
  ): Promise<readonly string[]> {
    if (!this.backend.respondApplyEdit) {
      return [];
    }
    return this.backend.respondApplyEdit(editId, approved, edit, failureReason);
  }

  /**
   * Opens the interactive workspace-edit preview modal for a client- or server-initiated
   * `LspWorkspaceEdit` (especially when `CreateFile` / `RenameFile` / `DeleteFile` resource
   * operations are involved).
   */
  async requestWorkspaceEditWithPreview(
    edit: LspWorkspaceEdit,
    label = 'Apply Workspace Edit',
    kind: LspServerKind | null = null,
    editId: string | null = null,
  ): Promise<void> {
    const preview = await this.previewWorkspaceEdit(edit, label);
    const req: PendingApplyEditRequest = {
      editId,
      kind,
      label: preview.label ?? label,
      edit,
      preview,
      applying: false,
      error: null,
    };
    if (this.pendingApplyEditSignal() !== null) {
      this.pendingApplyEditQueue.push(req);
    } else {
      this.pendingApplyEditSignal.set(req);
    }
  }

  async approvePendingApplyEdit(): Promise<readonly string[]> {
    const current = this.pendingApplyEditSignal();
    if (!current || current.applying) {
      return [];
    }
    this.pendingApplyEditSignal.set({ ...current, applying: true, error: null });
    try {
      const touched =
        current.editId !== null
          ? await this.respondApplyEdit(current.editId, true, current.edit, null)
          : await this.applyWorkspaceEdit(current.edit);
      const touchedPaths = touched.map((entry) => fileUriToPath(entry));
      this.lastAppliedWorkspaceEditFilesSignal.set(touchedPaths);
      this.statusMessageSignal.set(
        `Applied "${current.label}" (${touchedPaths.length} file${touchedPaths.length === 1 ? '' : 's'} updated)`,
      );
      this.errorMessageSignal.set(null);
      this.advancePendingApplyEditQueue();
      return touchedPaths;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.pendingApplyEditSignal.set({ ...current, applying: false, error: msg });
      this.errorMessageSignal.set(msg);
      return [];
    }
  }

  async rejectPendingApplyEdit(reason = 'Cancelled by user'): Promise<void> {
    const current = this.pendingApplyEditSignal();
    if (!current) {
      return;
    }
    if (current.editId !== null && this.backend.respondApplyEdit) {
      try {
        await this.backend.respondApplyEdit(current.editId, false, null, reason);
      } catch {
        // Best-effort rejection reply.
      }
    }
    this.statusMessageSignal.set(`Cancelled "${current.label}"`);
    this.advancePendingApplyEditQueue();
  }

  private advancePendingApplyEditQueue(): void {
    const next = this.pendingApplyEditQueue.shift() ?? null;
    this.pendingApplyEditSignal.set(next);
  }

  async loadServerLogs(kind: LspServerKind): Promise<readonly string[]> {
    if (!this.backend.getLogs) {
      return this.logsSignal()[kind] ?? [];
    }
    const fetched = await this.backend.getLogs(kind);
    this.logsSignal.update((prev) => ({ ...prev, [kind]: fetched }));
    return fetched;
  }

  private handleLiveEvent(event: LspEvent): void {
    switch (event.type) {
      case 'diagnostics':
        this.diagnosticsSignal.update((current) => [
          ...current.filter(
            (d) => !(sameFsPath(d.uri, event.uri) && (d.serverKind ?? null) === event.kind),
          ),
          ...event.diagnostics.map((d) => ({
            ...d,
            serverKind: d.serverKind ?? event.kind,
          })),
        ]);
        break;
      case 'statusChanged': {
        const key = serverInstanceKey(event.status);
        this.serversSignal.update((list) => {
          const exists = list.some((s) => serverInstanceKey(s) === key);
          return exists
            ? list.map((s) => (serverInstanceKey(s) === key ? event.status : s))
            : [...list, event.status];
        });
        break;
      }
      case 'progress': {
        let tokenMap = this.activeProgressTokens.get(event.kind);
        if (!tokenMap) {
          tokenMap = new Map<string, LspProgressStatus>();
          this.activeProgressTokens.set(event.kind, tokenMap);
        }
        if (event.progress.done) {
          tokenMap.delete(event.progress.token);
        } else {
          tokenMap.set(event.progress.token, event.progress);
        }
        const remaining = Array.from(tokenMap.values());
        const activeProgress = remaining[remaining.length - 1] ?? null;
        this.serversSignal.update((list) =>
          list.map((s) =>
            s.kind === event.kind
              ? {
                  ...s,
                  state: activeProgress ? 'indexing' : 'ready',
                  progress: activeProgress,
                  message: activeProgress
                    ? (activeProgress.message ?? activeProgress.title)
                    : 'Ready',
                }
              : s,
          ),
        );
        break;
      }
      case 'logMessage':
        this.logsSignal.update((prev) => {
          const existing = prev[event.kind] ?? [];
          const next = [...existing, event.message].slice(-200);
          return { ...prev, [event.kind]: next };
        });
        break;
      case 'applyEdit':
        void this.requestWorkspaceEditWithPreview(
          event.edit,
          event.label ?? `${shortLspLabel(event.kind)} Workspace Edit`,
          event.kind,
          event.editId,
        );
        break;
    }
  }

  override async refresh(): Promise<void> {
    this.loadingSignal.set(true);
    this.errorMessageSignal.set(null);
    try {
      const [servers, diagnostics] = await Promise.all([
        this.backend.listServerStatuses(),
        this.backend.getDiagnostics(),
      ]);
      this.serversSignal.set(servers);
      this.diagnosticsSignal.set(diagnostics);
      const first = this.selectedDiagnostic();
      if (first) {
        await this.loadQuickFixes(first);
      } else {
        this.quickFixesSignal.set([]);
      }
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.loadingSignal.set(false);
    }
  }

  async refreshWithPullDiagnostics(): Promise<void> {
    this.loadingSignal.set(true);
    this.errorMessageSignal.set(null);
    try {
      const [servers, pulled] = await Promise.all([
        this.backend.listServerStatuses(),
        this.backend.pullWorkspaceDiagnostics
          ? this.backend.pullWorkspaceDiagnostics().catch(() => null)
          : Promise.resolve(null),
      ]);
      this.serversSignal.set(servers);
      if (pulled) {
        this.diagnosticsSignal.set(pulled.diagnostics);
      } else {
        this.diagnosticsSignal.set(await this.backend.getDiagnostics());
      }
      const first = this.selectedDiagnostic();
      if (first) {
        await this.loadQuickFixes(first);
      } else {
        this.quickFixesSignal.set([]);
      }
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.loadingSignal.set(false);
    }
  }

  setScope(scope: ProblemsScope): void {
    this.scopeSignal.set(scope);
  }

  setSeverityFilter(filter: ProblemsSeverityFilter): void {
    this.severityFilterSignal.set(filter);
  }

  setActiveFileUri(uri: string | null): void {
    this.activeFileUriSignal.set(uri);
  }

  setSearchQuery(query: string): void {
    this.searchQuerySignal.set(query);
  }

  clearSearchQuery(): void {
    this.searchQuerySignal.set('');
  }

  async selectDiagnostic(diagnostic: LspDiagnostic | null): Promise<void> {
    this.selectedDiagnosticKeySignal.set(diagnostic ? diagnosticKey(diagnostic) : null);
    if (diagnostic) {
      await this.loadQuickFixes(diagnostic);
    } else {
      this.quickFixesSignal.set([]);
    }
  }

  async loadQuickFixes(diagnostic: LspDiagnostic): Promise<void> {
    try {
      const actions = await this.backend.requestCodeActions(diagnostic.uri, diagnostic.range, [
        diagnostic,
      ]);
      this.quickFixesSignal.set(actions);
    } catch {
      this.quickFixesSignal.set([]);
    }
  }

  async applyQuickFix(action: LspCodeAction): Promise<readonly string[]> {
    const target = this.selectedDiagnostic();
    if (action.edit) {
      const hasResourceOps = (action.edit.resourceOperations?.length ?? 0) > 0;
      if (hasResourceOps) {
        await this.requestWorkspaceEditWithPreview(
          action.edit,
          action.title,
          action.serverKind ?? null,
          null,
        );
        return [];
      }
      if (this.backend.applyWorkspaceEdit) {
        try {
          const modified = await this.backend.applyWorkspaceEdit(action.edit);
          const modifiedPaths = modified.map((entry) => fileUriToPath(entry));
          this.lastAppliedWorkspaceEditFilesSignal.set(modifiedPaths);
          if (target && this.injectedBackend === null) {
            this.fallbackBackend.removeDiagnostic(target);
          }
          const remaining = await this.backend.getDiagnostics();
          this.diagnosticsSignal.set(remaining);
          this.quickFixesSignal.set([]);
          this.errorMessageSignal.set(null);
          this.statusMessageSignal.set(
            `Applied quick fix: ${action.title} (${modifiedPaths.length} file${modifiedPaths.length === 1 ? '' : 's'} updated)`,
          );
          return modified;
        } catch (err) {
          const msg = err instanceof Error ? err.message : String(err);
          this.errorMessageSignal.set(`Failed to apply quick fix "${action.title}": ${msg}`);
          this.statusMessageSignal.set(null);
          return [];
        }
      }
      if (this.injectedBackend !== null) {
        this.errorMessageSignal.set(
          `Quick fix "${action.title}" cannot be applied: active backend does not support workspace edits.`,
        );
        this.statusMessageSignal.set(null);
        return [];
      }
    }
    if (target && this.injectedBackend === null) {
      this.fallbackBackend.removeDiagnostic(target);
      const remaining = await this.backend.getDiagnostics();
      this.diagnosticsSignal.set(remaining);
    }
    this.quickFixesSignal.set([]);
    this.statusMessageSignal.set(`Applied quick fix: ${action.title}`);
    return [];
  }

  override readonly tsServerMode = signal<'workspace' | 'bundled' | 'disabled'>('workspace');

  setTsServerMode(mode: 'workspace' | 'bundled' | 'disabled'): void {
    this.tsServerMode.set(mode);
    if (mode === 'disabled') {
      this.serversSignal.update((list) =>
        list.map((s) =>
          s.kind === 'typeScript' ? { ...s, state: 'stopped', message: 'Disabled in Settings' } : s,
        ),
      );
    }
  }
}
