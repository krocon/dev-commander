import { Injectable, computed, inject, signal } from '@angular/core';
import { ActionCatalogService, ToastService } from '@dev-commander/ui-kit';
import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import type { ExtensionPermission } from './extensions.models';
import { BrowserExtensionHostFake } from './extension-host.in-memory';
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
  ExtensionTextEditDto,
  PendingExtensionInstallApproval,
  StaticRegistryIndex,
  UnifiedExtensionInstallResult,
  VsixCompatibilityReport,
  WorkspaceExtensionRecommendations,
} from './extension-host.models';

@Injectable({ providedIn: 'root' })
export class ExtensionHostService {
  private readonly backend: ExtensionHostBackendApi =
    inject(EXTENSION_HOST_BACKEND_API, { optional: true }) ?? new BrowserExtensionHostFake();
  private readonly actionCatalog = inject(ActionCatalogService);
  private readonly toastService = inject(ToastService);
  private readonly serviceRegistry = inject(WorkbenchServiceRegistry, { optional: true });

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
  private readonly vsixAuditErrorsSignal = signal<ReadonlyMap<string, string>>(new Map());
  private readonly pendingInstallSignal = signal<PendingExtensionInstallApproval | null>(null);
  private readonly busySignal = signal(false);
  private readonly lastErrorSignal = signal<string | null>(null);
  private readonly lastCommandMessageSignal = signal<string | null>(null);

  private readonly registeredDynamicActionIds = new Set<string>();
  private readonly seenNotificationKeys = new Set<string>();
  private activeDocumentProvider:
    (() => ExtensionDocumentSnapshot | null | Promise<ExtensionDocumentSnapshot | null>) | null =
    null;
  private proposedEditsApplier:
    ((label: string, edits: readonly ExtensionTextEditDto[]) => Promise<void> | void) | null = null;
  private onExtensionsChangedCallback: (() => Promise<void> | void) | null = null;

  readonly snapshot = this.snapshotSignal.asReadonly();
  readonly workspaceRoot = this.workspaceRootSignal.asReadonly();
  readonly restrictedMode = computed(() => this.snapshotSignal().restrictedMode);
  readonly loadedExtensions = computed(() => this.snapshotSignal().loadedExtensions);
  readonly hasWasmExtensions = computed(
    () =>
      !this.restrictedMode() &&
      (this.loadedExtensions().length > 0 ||
        Boolean(this.snapshotSignal().hasInstalledWasmExtensions)),
  );
  readonly disabledForActiveWorkspace = computed(
    () => this.snapshotSignal().disabledForActiveWorkspace ?? [],
  );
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
  readonly vsixAuditErrors = this.vsixAuditErrorsSignal.asReadonly();
  readonly pendingInstallApproval = this.pendingInstallSignal.asReadonly();
  readonly busy = this.busySignal.asReadonly();
  readonly lastError = this.lastErrorSignal.asReadonly();
  readonly lastCommandMessage = this.lastCommandMessageSignal.asReadonly();
  readonly workspaceDisabledIds = computed(
    (): ReadonlySet<string> => new Set(this.disabledForActiveWorkspace()),
  );

  constructor() {
    this.serviceRegistry?.register('extensionHost', this);
  }

  setActiveDocumentProvider(
    provider:
      (() => ExtensionDocumentSnapshot | null | Promise<ExtensionDocumentSnapshot | null>) | null,
  ): void {
    this.activeDocumentProvider = provider;
  }

  setProposedEditsApplier(
    applier:
      ((label: string, edits: readonly ExtensionTextEditDto[]) => Promise<void> | void) | null,
  ): void {
    this.proposedEditsApplier = applier;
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
    const doc =
      activeDoc !== undefined ? activeDoc : ((await this.activeDocumentProvider?.()) ?? null);
    try {
      const res = await this.backend.executeCommand(commandId, argsJson ?? '{}', doc, ws, null);
      this.lastCommandMessageSignal.set(res.message);
      this.lastErrorSignal.set(null);
      if (res.proposedEdits.length > 0 && this.proposedEditsApplier) {
        await this.proposedEditsApplier(res.message || commandId, res.proposedEdits);
      }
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

  async analyzeDocument(
    doc: ExtensionDocumentSnapshot,
  ): Promise<readonly ExtensionDiagnosticDto[]> {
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
    if (!ws || !this.hasWasmExtensions()) {
      return [];
    }
    try {
      const items = await this.backend.provideCompletions(doc, position, ws);
      if (this.loadedExtensions().length === 0 && items.length > 0) {
        void this.refreshSnapshot(ws);
      }
      return items;
    } catch {
      return [];
    }
  }

  async provideHover(
    doc: ExtensionDocumentSnapshot,
    position: ExtensionPositionDto,
  ): Promise<readonly ExtensionHoverDto[]> {
    const ws = this.workspaceRootSignal();
    if (!ws || !this.hasWasmExtensions()) {
      return [];
    }
    try {
      const hovers = await this.backend.provideHover(doc, position, ws);
      if (this.loadedExtensions().length === 0 && hovers.length > 0) {
        void this.refreshSnapshot(ws);
      }
      return hovers;
    } catch {
      return [];
    }
  }

  async provideCodeActions(
    doc: ExtensionDocumentSnapshot,
    line: number,
  ): Promise<readonly ExtensionCodeActionDto[]> {
    const ws = this.workspaceRootSignal();
    if (!ws || !this.hasWasmExtensions()) {
      return [];
    }
    try {
      const actions = await this.backend.provideCodeActions(doc, line, ws);
      if (this.loadedExtensions().length === 0 && actions.length > 0) {
        void this.refreshSnapshot(ws);
      }
      return actions;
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
    const doc =
      activeDoc !== undefined ? activeDoc : ((await this.activeDocumentProvider?.()) ?? null);
    const response = await this.backend.handleChatSlashCommand(name, prompt, doc, ws, null);
    if (response.proposedEdits.length > 0 && this.proposedEditsApplier) {
      await this.proposedEditsApplier(`/${name}`, response.proposedEdits);
    }
    await this.refreshSnapshot(ws);
    return response;
  }

  async resolveChatContext(
    providerId: string,
    query: string,
    activeDoc?: ExtensionDocumentSnapshot | null,
  ): Promise<string> {
    const ws = this.workspaceRootSignal();
    const doc =
      activeDoc !== undefined ? activeDoc : ((await this.activeDocumentProvider?.()) ?? null);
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
    const result = await this.backend.installUnified(
      sourcePath,
      confirmed,
      approvedPermissions,
      ws,
    );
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
      await this.backend.setWorkspaceDisabled(ws, extensionId, disabled);
      if (!disabled && !this.restrictedMode()) {
        await this.activateEvent('onStartup', ws);
      } else {
        await this.refreshSnapshot(ws);
      }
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
      this.vsixAuditErrorsSignal.update((prev) => {
        if (!prev.has(packageId)) return prev;
        const next = new Map(prev);
        next.delete(packageId);
        return next;
      });
      return report;
    } catch (err) {
      const msg = this.formatError(err);
      this.lastErrorSignal.set(msg);
      this.vsixAuditErrorsSignal.update((prev) => {
        const next = new Map(prev);
        next.set(packageId, msg);
        return next;
      });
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
