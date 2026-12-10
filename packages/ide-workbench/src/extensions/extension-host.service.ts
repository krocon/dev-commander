import { Injectable, computed, inject, signal } from '@angular/core';
import { ActionCatalogService, ToastService } from '@dev-commander/ui-kit';
import type {
  ExtensionPermission,
  ExtensionRegistryState,
  InstalledExtension,
} from './extensions.models';
import {
  EMPTY_EXTENSION_HOST_SNAPSHOT,
  EXTENSION_HOST_BACKEND_API,
  ExtensionBinaryDownloadResult,
  ExtensionChatResponseDto,
  ExtensionCodeActionDto,
  ExtensionCommandExecutionResult,
  ExtensionCompletionDto,
  ExtensionDiagnosticDto,
  ExtensionDocumentSnapshot,
  ExtensionHostBackendApi,
  ExtensionHostSnapshot,
  ExtensionHoverDto,
  ExtensionPositionDto,
  ExtensionRegistrySourceDto,
  PendingExtensionInstallApproval,
  StaticRegistryIndex,
  UnifiedExtensionInstallResult,
  VsixCompatibilityReport,
  WorkspaceExtensionRecommendations,
} from './extension-host.models';

/**
 * Pure browser/Vitest fallback backend used ONLY when running outside the Tauri desktop runtime.
 * Never used in desktop builds (where `TauriExtensionHostBackend` is provided).
 */
export class BrowserExtensionHostFake implements ExtensionHostBackendApi {
  private snapshot: ExtensionHostSnapshot = { ...EMPTY_EXTENSION_HOST_SNAPSHOT, restrictedMode: false };
  private registries: ExtensionRegistrySourceDto[] = [
    {
      id: 'open-vsx',
      name: 'Open VSX Registry (Declarative VSIX)',
      kind: 'openVsx',
      baseUrl: 'https://open-vsx.org/api',
      enabled: true,
      authKeyringKey: null,
    },
  ];
  private disabledByWorkspace: Record<string, string[]> = {};

  async installUnified(
    sourcePath: string,
    confirmed: boolean,
    approvedPermissions: readonly ExtensionPermission[],
  ): Promise<UnifiedExtensionInstallResult> {
    if (!confirmed) {
      throw new Error('Installing an extension requires explicit user confirmation');
    }
    const id = sourcePath.includes('reference-todo-linter')
      ? 'dev-commander.reference-todo-linter'
      : `local.ext-${Date.now()}`;
    const ext: InstalledExtension = {
      manifest: {
        id,
        name: sourcePath.split(/[\\/]/).pop() ?? id,
        version: '1.0.0',
        publisher: 'dev-commander',
        description: 'Browser-mode preview extension',
        license: 'MIT',
        categories: ['Tools'],
        engines: { devCommander: '>=0.1.0' },
        permissions: [...approvedPermissions],
        activationEvents: ['onStartup'],
        contributes: {
          themes: [],
          iconThemes: [],
          keymaps: [],
          snippets: [],
          liveTemplates: [],
          languages: [],
          languageServers: [],
          mcpServers: [],
          commands: [],
          panels: [],
        },
      },
      source: 'global',
      enabled: true,
      installDir: sourcePath,
      issues: [],
      valid: true,
    };
    return {
      extension: ext,
      sha256: '0'.repeat(64),
      approvedPermissions: [...approvedPermissions],
      installedLanguagePackIds: [],
      vsixReport: null,
    };
  }

  async setWorkspaceDisabled(
    workspaceRoot: string,
    extensionId: string,
    disabled: boolean,
  ): Promise<ExtensionRegistryState> {
    const existing = new Set(this.disabledByWorkspace[workspaceRoot] ?? []);
    if (disabled) {
      existing.add(extensionId);
    } else {
      existing.delete(extensionId);
    }
    this.disabledByWorkspace[workspaceRoot] = [...existing];
    return {
      schemaVersion: 2,
      activeProfileId: 'default',
      disabledByProfile: {},
      enabledByProfile: {},
      disabledByWorkspace: { ...this.disabledByWorkspace },
      localDevPaths: [],
    };
  }

  async getHostSnapshot(): Promise<ExtensionHostSnapshot> {
    return this.snapshot;
  }

  async activateEvent(): Promise<ExtensionHostSnapshot> {
    return this.snapshot;
  }

  async executeCommand(commandId: string): Promise<ExtensionCommandExecutionResult> {
    return {
      ok: true,
      message: `Executed '${commandId}' (browser preview)`,
      proposedEdits: [],
    };
  }

  async analyzeDocument(): Promise<readonly ExtensionDiagnosticDto[]> {
    return [];
  }

  async provideCompletions(): Promise<readonly ExtensionCompletionDto[]> {
    return [];
  }

  async provideHover(): Promise<readonly ExtensionHoverDto[]> {
    return [];
  }

  async provideCodeActions(): Promise<readonly ExtensionCodeActionDto[]> {
    return [];
  }

  async handleChatSlashCommand(name: string): Promise<ExtensionChatResponseDto> {
    return {
      markdown: `/${name}: no active WASM extension in browser preview.`,
      proposedEdits: [],
    };
  }

  async resolveChatContext(): Promise<string> {
    return '';
  }

  async downloadVerifiedBinary(
    extensionId: string,
    serverId: string,
    _url: string,
    expectedSha256: string,
    binaryName: string,
    confirmed: boolean,
  ): Promise<ExtensionBinaryDownloadResult> {
    if (!confirmed) {
      throw new Error('Downloading a binary requires explicit user confirmation');
    }
    return {
      extensionId,
      serverId,
      binaryPath: `/browser-preview/${binaryName}`,
      sha256: expectedSha256,
      bytesDownloaded: 0,
    };
  }

  async listRegistrySources(): Promise<readonly ExtensionRegistrySourceDto[]> {
    return this.registries;
  }

  async saveRegistrySources(
    sources: readonly ExtensionRegistrySourceDto[],
  ): Promise<readonly ExtensionRegistrySourceDto[]> {
    this.registries = [...sources];
    return this.registries;
  }

  async fetchStaticRegistryIndex(baseUrl: string): Promise<StaticRegistryIndex> {
    return {
      schemaVersion: 1,
      registryId: 'browser-preview',
      name: baseUrl,
      updatedAt: new Date().toISOString(),
      packages: [],
    };
  }

  async installFromStaticRegistry(
    baseUrl: string,
    packageId: string,
    _version: string | null,
    confirmed: boolean,
    approvedPermissions: readonly ExtensionPermission[],
  ): Promise<UnifiedExtensionInstallResult> {
    return this.installUnified(`${baseUrl}/${packageId}`, confirmed, approvedPermissions);
  }

  async getWorkspaceRecommendations(): Promise<WorkspaceExtensionRecommendations> {
    return { recommendations: [], unwantedRecommendations: [], sources: [] };
  }

  async auditVsixPath(packageId: string): Promise<VsixCompatibilityReport> {
    return {
      packageId,
      hasUnexecutedCode: false,
      adoptedDeclarative: [],
      ignoredCodeParts: [],
      summary: 'Browser preview mode: VSIX inspection requires Desktop runtime.',
    };
  }
}

@Injectable({ providedIn: 'root' })
export class ExtensionHostService {
  private readonly backend: ExtensionHostBackendApi =
    inject(EXTENSION_HOST_BACKEND_API, { optional: true }) ?? new BrowserExtensionHostFake();
  private readonly actionCatalog = inject(ActionCatalogService);
  private readonly toastService = inject(ToastService);

  private readonly snapshotSignal = signal<ExtensionHostSnapshot>(EMPTY_EXTENSION_HOST_SNAPSHOT);
  private readonly workspaceRootSignal = signal<string | null>(null);
  private readonly registrySourcesSignal = signal<readonly ExtensionRegistrySourceDto[]>([]);
  private readonly staticIndexSignal = signal<StaticRegistryIndex | null>(null);
  private readonly recommendationsSignal = signal<WorkspaceExtensionRecommendations>({
    recommendations: [],
    unwantedRecommendations: [],
    sources: [],
  });
  private readonly vsixAuditsSignal = signal<ReadonlyMap<string, VsixCompatibilityReport>>(
    new Map(),
  );
  private readonly pendingInstallSignal = signal<PendingExtensionInstallApproval | null>(null);
  private readonly busySignal = signal(false);
  private readonly lastErrorSignal = signal<string | null>(null);
  private readonly lastCommandMessageSignal = signal<string | null>(null);
  private readonly workspaceDisabledIdsSignal = signal<ReadonlySet<string>>(new Set());

  private readonly registeredDynamicActionIds = new Set<string>();
  private readonly seenNotificationKeys = new Set<string>();
  private activeDocumentProvider: (() => ExtensionDocumentSnapshot | null) | null = null;
  private onExtensionsChangedCallback: (() => Promise<void> | void) | null = null;

  readonly snapshot = this.snapshotSignal.asReadonly();
  readonly workspaceRoot = this.workspaceRootSignal.asReadonly();
  readonly restrictedMode = computed(() => this.snapshotSignal().restrictedMode);
  readonly loadedExtensions = computed(() => this.snapshotSignal().loadedExtensions);
  readonly commands = computed(() => this.snapshotSignal().commands);
  readonly statusBarItems = computed(() => this.snapshotSignal().statusBarItems);
  readonly diagnostics = computed(() => this.snapshotSignal().diagnostics);
  readonly notifications = computed(() => this.snapshotSignal().notifications);
  readonly serverConfigs = computed(() => this.snapshotSignal().serverConfigs);
  readonly chatSlashCommands = computed(() => this.snapshotSignal().chatSlashCommands);
  readonly chatContextProviders = computed(() => this.snapshotSignal().chatContextProviders);
  readonly logs = computed(() => this.snapshotSignal().logs);
  readonly registrySources = this.registrySourcesSignal.asReadonly();
  readonly staticIndex = this.staticIndexSignal.asReadonly();
  readonly workspaceRecommendations = this.recommendationsSignal.asReadonly();
  readonly vsixAudits = this.vsixAuditsSignal.asReadonly();
  readonly pendingInstallApproval = this.pendingInstallSignal.asReadonly();
  readonly busy = this.busySignal.asReadonly();
  readonly lastError = this.lastErrorSignal.asReadonly();
  readonly lastCommandMessage = this.lastCommandMessageSignal.asReadonly();
  readonly workspaceDisabledIds = this.workspaceDisabledIdsSignal.asReadonly();

  setActiveDocumentProvider(provider: (() => ExtensionDocumentSnapshot | null) | null): void {
    this.activeDocumentProvider = provider;
  }

  setOnExtensionsChangedCallback(cb: (() => Promise<void> | void) | null): void {
    this.onExtensionsChangedCallback = cb;
  }

  async syncWorkspaceContext(workspaceRoot: string | null, trusted: boolean): Promise<void> {
    this.workspaceRootSignal.set(workspaceRoot);
    await this.refreshRegistrySources();
    if (workspaceRoot) {
      void this.loadWorkspaceRecommendations(workspaceRoot);
    } else {
      this.recommendationsSignal.set({
        recommendations: [],
        unwantedRecommendations: [],
        sources: [],
      });
    }
    if (!trusted || !workspaceRoot) {
      await this.refreshSnapshot(workspaceRoot);
      return;
    }
    await this.activateEvent('onStartup', workspaceRoot);
  }

  async refreshSnapshot(workspaceRoot?: string | null): Promise<ExtensionHostSnapshot> {
    const ws = workspaceRoot !== undefined ? workspaceRoot : this.workspaceRootSignal();
    try {
      const snap = await this.backend.getHostSnapshot(ws);
      this.applySnapshot(snap);
      return snap;
    } catch (err) {
      this.lastErrorSignal.set(this.formatError(err));
      return this.snapshotSignal();
    }
  }

  async activateEvent(
    activationEvent: string,
    workspaceRoot?: string | null,
    profileId?: string | null,
  ): Promise<ExtensionHostSnapshot> {
    const ws = workspaceRoot !== undefined ? workspaceRoot : this.workspaceRootSignal();
    try {
      const snap = await this.backend.activateEvent(activationEvent, ws, profileId ?? null);
      this.applySnapshot(snap);
      this.lastErrorSignal.set(null);
      return snap;
    } catch (err) {
      const message = this.formatError(err);
      this.lastErrorSignal.set(message);
      if (message.toLowerCase().includes('restricted')) {
        this.applySnapshot(EMPTY_EXTENSION_HOST_SNAPSHOT);
      }
      return this.snapshotSignal();
    }
  }

  async executeCommand(
    commandId: string,
    argsJson?: string | null,
    activeDoc?: ExtensionDocumentSnapshot | null,
  ): Promise<ExtensionCommandExecutionResult | null> {
    const ws = this.workspaceRootSignal();
    const doc = activeDoc !== undefined ? activeDoc : (this.activeDocumentProvider?.() ?? null);
    try {
      const res = await this.backend.executeCommand(commandId, argsJson ?? '{}', doc, ws, null);
      this.lastCommandMessageSignal.set(res.message);
      this.lastErrorSignal.set(null);
      await this.refreshSnapshot(ws);
      if (res.message) {
        this.toastService.show(res.message, {
          severity: res.ok ? 'info' : 'warning',
        });
      }
      return res;
    } catch (err) {
      const message = this.formatError(err);
      this.lastErrorSignal.set(message);
      this.toastService.show(`Extension command failed: ${commandId}`, {
        detail: message,
        severity: 'error',
      });
      return null;
    }
  }

  async analyzeDocument(doc: ExtensionDocumentSnapshot): Promise<readonly ExtensionDiagnosticDto[]> {
    const ws = this.workspaceRootSignal();
    if (!ws || this.restrictedMode()) {
      return [];
    }
    try {
      const diags = await this.backend.analyzeDocument(doc, ws, null);
      await this.refreshSnapshot(ws);
      return diags;
    } catch {
      return [];
    }
  }

  async provideCompletions(
    doc: ExtensionDocumentSnapshot,
    position: ExtensionPositionDto,
  ): Promise<readonly ExtensionCompletionDto[]> {
    const ws = this.workspaceRootSignal();
    if (!ws || this.restrictedMode() || this.loadedExtensions().length === 0) {
      return [];
    }
    try {
      return await this.backend.provideCompletions(doc, position, ws);
    } catch {
      return [];
    }
  }

  async provideHover(
    doc: ExtensionDocumentSnapshot,
    position: ExtensionPositionDto,
  ): Promise<readonly ExtensionHoverDto[]> {
    const ws = this.workspaceRootSignal();
    if (!ws || this.restrictedMode() || this.loadedExtensions().length === 0) {
      return [];
    }
    try {
      return await this.backend.provideHover(doc, position, ws);
    } catch {
      return [];
    }
  }

  async provideCodeActions(
    doc: ExtensionDocumentSnapshot,
    line: number,
  ): Promise<readonly ExtensionCodeActionDto[]> {
    const ws = this.workspaceRootSignal();
    if (!ws || this.restrictedMode() || this.loadedExtensions().length === 0) {
      return [];
    }
    try {
      return await this.backend.provideCodeActions(doc, line, ws);
    } catch {
      return [];
    }
  }

  async handleChatSlashCommand(
    name: string,
    prompt: string,
    activeDoc?: ExtensionDocumentSnapshot | null,
  ): Promise<ExtensionChatResponseDto> {
    const ws = this.workspaceRootSignal();
    const doc = activeDoc !== undefined ? activeDoc : (this.activeDocumentProvider?.() ?? null);
    const response = await this.backend.handleChatSlashCommand(name, prompt, doc, ws, null);
    await this.refreshSnapshot(ws);
    return response;
  }

  async resolveChatContext(
    providerId: string,
    query: string,
    activeDoc?: ExtensionDocumentSnapshot | null,
  ): Promise<string> {
    const ws = this.workspaceRootSignal();
    const doc = activeDoc !== undefined ? activeDoc : (this.activeDocumentProvider?.() ?? null);
    return this.backend.resolveChatContext(providerId, query, doc, ws);
  }

  requestInstallApproval(approval: PendingExtensionInstallApproval): void {
    this.pendingInstallSignal.set(approval);
  }

  cancelInstallApproval(): void {
    this.pendingInstallSignal.set(null);
  }

  async confirmPendingInstall(
    approvedPermissions: readonly ExtensionPermission[],
  ): Promise<UnifiedExtensionInstallResult | null> {
    const pending = this.pendingInstallSignal();
    if (!pending) {
      return null;
    }
    this.busySignal.set(true);
    this.lastErrorSignal.set(null);
    const ws = this.workspaceRootSignal();
    try {
      let result: UnifiedExtensionInstallResult;
      if (pending.mode === 'staticRegistry' && pending.registryBaseUrl) {
        result = await this.backend.installFromStaticRegistry(
          pending.registryBaseUrl,
          pending.extensionId,
          pending.version,
          true,
          approvedPermissions,
          ws,
        );
      } else if (pending.sourcePath) {
        result = await this.backend.installUnified(
          pending.sourcePath,
          true,
          approvedPermissions,
          ws,
        );
      } else {
        throw new Error('Missing extension source path or registry URL');
      }
      this.pendingInstallSignal.set(null);
      await this.refreshSnapshot(ws);
      await this.onExtensionsChangedCallback?.();
      this.toastService.show(`Installed ${result.extension.manifest.name}`, {
        detail: `v${result.extension.manifest.version} · SHA-256 verified`,
        severity: 'success',
      });
      return result;
    } catch (err) {
      const msg = this.formatError(err);
      this.lastErrorSignal.set(msg);
      this.toastService.show(`Failed to install ${pending.title}`, {
        detail: msg,
        severity: 'error',
      });
      return null;
    } finally {
      this.busySignal.set(false);
    }
  }

  async installUnifiedDirect(
    sourcePath: string,
    approvedPermissions: readonly ExtensionPermission[],
    confirmed = true,
  ): Promise<UnifiedExtensionInstallResult> {
    const ws = this.workspaceRootSignal();
    const result = await this.backend.installUnified(sourcePath, confirmed, approvedPermissions, ws);
    await this.refreshSnapshot(ws);
    await this.onExtensionsChangedCallback?.();
    return result;
  }

  async setWorkspaceDisabled(extensionId: string, disabled: boolean): Promise<void> {
    const ws = this.workspaceRootSignal();
    if (!ws) {
      return;
    }
    this.busySignal.set(true);
    try {
      const state = await this.backend.setWorkspaceDisabled(ws, extensionId, disabled);
      const list = state.disabledByWorkspace?.[ws] ?? [];
      this.workspaceDisabledIdsSignal.set(new Set(list));
      await this.refreshSnapshot(ws);
      await this.onExtensionsChangedCallback?.();
    } catch (err) {
      this.lastErrorSignal.set(this.formatError(err));
    } finally {
      this.busySignal.set(false);
    }
  }

  async downloadVerifiedBinary(
    extensionId: string,
    serverId: string,
    url: string,
    expectedSha256: string,
    binaryName: string,
    confirmed: boolean,
  ): Promise<ExtensionBinaryDownloadResult> {
    return this.backend.downloadVerifiedBinary(
      extensionId,
      serverId,
      url,
      expectedSha256,
      binaryName,
      confirmed,
      this.workspaceRootSignal(),
    );
  }

  async refreshRegistrySources(): Promise<readonly ExtensionRegistrySourceDto[]> {
    try {
      const sources = await this.backend.listRegistrySources();
      this.registrySourcesSignal.set(sources);
      return sources;
    } catch {
      return this.registrySourcesSignal();
    }
  }

  async saveRegistrySources(
    sources: readonly ExtensionRegistrySourceDto[],
  ): Promise<readonly ExtensionRegistrySourceDto[]> {
    const saved = await this.backend.saveRegistrySources(sources, this.workspaceRootSignal());
    this.registrySourcesSignal.set(saved);
    return saved;
  }

  async fetchStaticRegistryIndex(baseUrl: string): Promise<StaticRegistryIndex | null> {
    this.busySignal.set(true);
    this.lastErrorSignal.set(null);
    try {
      const index = await this.backend.fetchStaticRegistryIndex(
        baseUrl,
        this.workspaceRootSignal(),
      );
      this.staticIndexSignal.set(index);
      return index;
    } catch (err) {
      this.lastErrorSignal.set(this.formatError(err));
      return null;
    } finally {
      this.busySignal.set(false);
    }
  }

  async loadWorkspaceRecommendations(
    workspaceRoot: string,
  ): Promise<WorkspaceExtensionRecommendations> {
    try {
      const recs = await this.backend.getWorkspaceRecommendations(workspaceRoot);
      this.recommendationsSignal.set(recs);
      return recs;
    } catch {
      return this.recommendationsSignal();
    }
  }

  async auditVsix(
    packageId: string,
    targetPath?: string | null,
  ): Promise<VsixCompatibilityReport | null> {
    try {
      const report = await this.backend.auditVsixPath(packageId, targetPath ?? null);
      this.vsixAuditsSignal.update((prev) => {
        const next = new Map(prev);
        next.set(packageId, report);
        return next;
      });
      return report;
    } catch {
      return null;
    }
  }

  private applySnapshot(snap: ExtensionHostSnapshot): void {
    this.snapshotSignal.set(snap);
    this.syncDynamicCommands(snap);
    this.surfaceNewNotifications(snap);
  }

  private syncDynamicCommands(snap: ExtensionHostSnapshot): void {
    const activeIds = new Set<string>();
    if (!snap.restrictedMode) {
      for (const cmd of snap.commands) {
        activeIds.add(cmd.id);
        this.registeredDynamicActionIds.add(cmd.id);
        this.actionCatalog.registerAction(
          {
            id: cmd.id,
            title: cmd.title,
            category: 'Tools',
            icon: 'puzzle',
            when: 'global',
            shortcuts: {},
          },
          () => {
            void this.executeCommand(cmd.id);
          },
        );
      }
    }

    for (const staleId of [...this.registeredDynamicActionIds]) {
      if (!activeIds.has(staleId)) {
        this.actionCatalog.unregisterAction(staleId);
        this.registeredDynamicActionIds.delete(staleId);
      }
    }
  }

  private surfaceNewNotifications(snap: ExtensionHostSnapshot): void {
    for (const note of snap.notifications) {
      const key = `${note.extensionId}|${note.level}|${note.title}|${note.detail ?? ''}`;
      if (this.seenNotificationKeys.has(key)) {
        continue;
      }
      this.seenNotificationKeys.add(key);
      const severity =
        note.level === 'error' ? 'error' : note.level === 'warning' ? 'warning' : 'info';
      this.toastService.show(note.title, {
        detail: note.detail ?? undefined,
        severity,
      });
    }
  }

  private formatError(err: unknown): string {
    if (err instanceof Error) {
      return err.message;
    }
    if (typeof err === 'object' && err !== null && 'message' in err) {
      return String((err as { message: unknown }).message);
    }
    return String(err);
  }
}
