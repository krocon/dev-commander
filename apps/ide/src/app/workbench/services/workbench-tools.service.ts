import {
  AnalysisLocationEvent,
  AnalysisPanelTab,
  ArchOpenLocationEvent,
  ArchRunAffectedTestsEvent,
  BuildTargetRow,
  CloneComparePayload,
  CollabFollowChangedEvent,
  CollabOpenLocationEvent,
  CollabOpenSharedBufferEvent,
  DeadCodeRow,
  DiagnosticsExportEvent,
  DockerComposeOpenFileEvent,
  DockerExecShellRequest,
  HttpCompareResponsesEvent,
  K8sPodShellRequest,
  K8sYamlDiffRequest,
  LspServerKind,
  ProductivityNavigationTarget,
  RecoveryBufferItem,
  RemoteFileCompareRequest,
  RemoteSshTerminalRequest,
  SecurityLocationEvent,
  SecurityPanelTab,
  SettingsPageId,
} from '@dev-commander/ide-workbench/tokens';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { Injectable } from '@angular/core';
import { WorkbenchHost } from './workbench-host.token';
import { basenameOf } from './workbench-helpers';

@Injectable({ providedIn: 'root' })
export class WorkbenchToolsService {
  private wb!: WorkbenchHost;

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    // --- Tools ---
    catalog.registerHandler('tools.openTerminal', () => this.wb.nav.selectBottomTool('terminal'));
    catalog.registerHandler('tools.dockerExplorer', () => this.wb.nav.selectLeftTool('docker'));
    catalog.registerHandler('tools.databaseStudio', () => this.wb.nav.selectRightTool('sql'));
    catalog.registerHandler('tools.compareFiles', () => this.wb.nav.ensureBottomTool('compare'));
    catalog.registerHandler('tools.httpClient', () => this.wb.nav.selectRightTool('http'));
    catalog.registerHandler('tools.extensions', () => this.wb.nav.selectLeftTool('extensions'));
    catalog.registerHandler('tools.powerTools', () => this.wb.nav.selectLeftTool('power-tools'));
    catalog.registerHandler('tools.notifications', () => {
      this.wb.run.openNotificationsCenter();
    });
    catalog.registerHandler('tools.securityCenter', () => this.wb.nav.selectLeftTool('security'));
    catalog.registerHandler('tools.codeAnalysis', () => this.wb.nav.selectLeftTool('analysis'));

    catalog.registerHandler('tools.webStudio', () => this.wb.nav.selectBottomTool('web-studio'));
    catalog.registerHandler('tools.profiler', () => this.wb.nav.selectBottomTool('profiler'));
    catalog.registerHandler('tools.marketplace', () => this.wb.nav.selectLeftTool('marketplace'));
    catalog.registerHandler('tools.remoteK8s', () => this.wb.nav.selectBottomTool('remote'));
    catalog.registerHandler('tools.architecture', () => this.wb.nav.selectLeftTool('arch'));
    catalog.registerHandler('tools.collab', () => this.wb.nav.selectRightTool('collab'));
    catalog.registerHandler('tools.externalTerminal', () => {
      const targetDir =
        this.wb.defaultExternalTerminalDir() || this.wb.computed.activeProjectRoot();
      void this.wb.projFiles.openInExternalTerminal(targetDir);
    });
    catalog.registerAction(
      {
        id: 'release.openUpdateDialog',
        title: 'Check for Updates / Release Notes...',
        category: 'Help',
        icon: 'download',
        when: 'global',
        shortcuts: {},
      },
      () => {
        this.wb.updateDialogOpen.set(true);
      },
    );
  }

  onHttpCompareResponses(ev: HttpCompareResponsesEvent): void {
    this.wb.git.openCustomDiff({
      leftLabel: ev.leftLabel,
      rightLabel: ev.rightLabel,
      leftContent: ev.left.responseBody,
      rightContent: ev.right.responseBody,
    });
  }

  onPowerToolsNavigate(target: ProductivityNavigationTarget): void {
    void this.wb.openFileInEditor(target.filePath, target.line, target.column ?? 1);
  }

  onDockerExecShell(req: DockerExecShellRequest): void {
    this.wb.nav.ensureBottomTool('terminal');
    const launch = () => {
      const shell = this.wb.shellRef();
      if (shell) {
        void shell.openCommandTab(
          `Docker: ${req.containerName}`,
          'docker',
          req.commandArgs,
          this.wb.computed.activeProjectRoot(),
        );
      }
    };
    if (this.wb.shellRef()) {
      launch();
    } else {
      setTimeout(launch, 80);
    }
    this.wb.lastRunMessage.set(`Container shell: docker ${req.commandArgs.join(' ')}`);
    this.wb.toastService.show(`Container shell: ${req.containerName}`, { severity: 'info' });
  }

  onDockerComposeFileOpen(ev: DockerComposeOpenFileEvent): void {
    void this.wb.openFileInEditor(ev.filePath, ev.lineNumber, 1);
  }

  dismissLspInstallOffer(serverId: string): void {
    this.wb.dismissedLspOfferIds.update((prev) => {
      const next = new Set(prev);
      next.add(serverId);
      return next;
    });
  }

  openLspPopoverForInstall(): void {
    this.wb.mcpStatusPopoverOpen.set(false);
    this.wb.lspStatusPopoverOpen.set(true);
    void this.wb.lspService.refreshRegistry(this.wb.computed.activeFileDisplayPath());
  }

  async enableSuggestedLanguagePack(packId: string): Promise<void> {
    await this.wb.lspService.setLanguagePackEnabled(packId, true);
    await this.wb.lspService.checkLanguagePackSuggestion(this.wb.computed.activeFileDisplayPath());
  }

  openLanguagePackSettings(): void {
    this.wb.nav.openSettings('languages-frameworks');
  }

  onLspStatusPillClick(): void {
    this.wb.mcpStatusPopoverOpen.set(false);
    const nextOpen = !this.wb.lspStatusPopoverOpen();
    this.wb.lspStatusPopoverOpen.set(nextOpen);
    if (nextOpen) {
      void this.wb.lspService.refresh();
      void this.wb.lspService.refreshRegistry(this.wb.computed.activeFileDisplayPath());
      const wsRoot = this.wb.lspService.workspaceRoot();
      if (wsRoot) {
        void this.wb.lspService.detectPythonEnvironment(
          wsRoot,
          this.wb.settingsStore.committed().pythonLanguage.interpreterPath || null,
        );
        void this.wb.lspService.detectJavaEnvironment(wsRoot);
      }
    }
  }

  onLspPopoverShowLogs(kind: LspServerKind): void {
    this.wb.lspStatusPopoverOpen.set(false);
    this.wb.nav.ensureBottomTool('problems');
    void this.wb.lspService.loadServerLogs(kind);
  }

  onLspPopoverTrustFolder(): void {
    this.wb.lspStatusPopoverOpen.set(false);
    const root =
      this.wb.lspService.workspaceRoot() ?? this.wb.securityService.currentWorkspacePath();
    if (root) {
      this.wb.securityService.trustFolder(root);
    }
    void this.wb.lspService.refresh();
  }

  onLspPopoverOpenSettings(page: SettingsPageId): void {
    this.wb.lspStatusPopoverOpen.set(false);
    this.wb.nav.openSettings(page);
  }

  openSecuritySection(tab: SecurityPanelTab): void {
    this.wb.securityInitialTab.set(tab);
    this.wb.nav.ensureLeftTool('security');
  }

  openAnalysisSection(tab: AnalysisPanelTab): void {
    this.wb.analysisInitialTab.set(tab);
    this.wb.nav.ensureLeftTool('analysis');
  }

  onResumeFollow(): void {
    this.wb.collabService.resumeFollow();
    const target = this.wb.collabService.followingParticipant();
    if (target) {
      void this.wb.openFileInEditor(target.activeFile, target.line, target.column);
      this.wb.toastService.show(`Resumed following ${target.name}`, { severity: 'info' });
    }
  }

  onEditorFollowPausedChange(paused: boolean): void {
    if (paused) {
      this.wb.collabService.pauseFollow();
    } else {
      this.wb.collabService.resumeFollow();
    }
  }

  onExtensionToggled(ev: {
    readonly extensionId: string;
    readonly enabled: boolean;
    readonly profileId: string;
  }): void {
    const verb = ev.enabled ? 'Enabled' : 'Disabled';
    this.wb.lastRunMessage.set(`${verb} extension ${ev.extensionId} (${ev.profileId})`);
    this.wb.toastService.show(`${verb} extension ${ev.extensionId}`, {
      detail: `Profile: ${ev.profileId}`,
      severity: 'info',
    });
  }

  onExtensionMigrationApplied(ev: {
    readonly extension: {
      readonly manifest: { readonly id: string; readonly name: string };
    };
    readonly report: {
      readonly keybindings: readonly {
        readonly actionId: string;
        readonly shortcut: string;
        readonly isRemoval: boolean;
        readonly mapped: boolean;
      }[];
      readonly themes: readonly {
        readonly id: string;
        readonly name: string;
        readonly allTokens?: Readonly<Record<string, string>>;
      }[];
      readonly snippets: readonly unknown[];
    };
  }): void {
    let appliedBindings = 0;
    for (const kb of ev.report.keybindings) {
      if (kb.mapped && kb.actionId) {
        this.wb.settingsStore.setKeymapOverride(
          kb.actionId,
          kb.isRemoval ? '' : kb.shortcut.trim(),
        );
        appliedBindings += 1;
      }
    }
    if (appliedBindings > 0 && !this.wb.settingsStore.editing()) {
      this.wb.settingsStore.apply();
    }
    if (typeof document !== 'undefined' && ev.report.themes[0]?.allTokens) {
      for (const [token, val] of Object.entries(ev.report.themes[0].allTokens)) {
        if (token.startsWith('--')) {
          document.documentElement.style.setProperty(token, val);
        }
      }
    }
    const summary = `Imported ${ev.report.themes.length} theme(s), ${ev.report.snippets.length} snippet(s), ${appliedBindings} keybinding(s)`;
    this.wb.lastRunMessage.set(`Migration applied (${ev.extension.manifest.name}): ${summary}`);
    this.wb.toastService.show(`Applied migration: ${ev.extension.manifest.name}`, {
      detail: summary,
      severity: 'success',
    });
  }

  onSecurityOpenLocation(loc: SecurityLocationEvent): void {
    void this.wb.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onSecurityCompareRecovery(item: RecoveryBufferItem): void {
    this.wb.git.openCustomDiff({
      leftLabel: `${item.displayName} (On Disk)`,
      rightLabel: `${item.displayName} (Recovered)`,
      leftContent: item.diskContent,
      rightContent: item.recoveredContent,
      leftPath: item.filePath,
    });
  }

  onSecurityRunBuildTarget(target: BuildTargetRow): void {
    this.wb.run.executeCommandInTerminal(target.command);
    this.wb.toastService.show(`Running ${target.buildSystem} target: ${target.name}`, {
      severity: 'info',
    });
  }

  onPowerToolsMacroPlayback(macro: {
    readonly name: string;
    readonly steps: readonly { readonly commandId: string; readonly label: string }[];
  }): void {
    const legacyAliases: Record<string, string> = {
      'editor.action.1': 'editor.formatDocument',
      'editor.action.2': 'editor.organizeImports',
    };
    let executed = 0;
    for (const step of macro.steps) {
      const resolvedId = legacyAliases[step.commandId] ?? step.commandId;
      if (this.wb.actionCatalog.execute(resolvedId)) {
        executed += 1;
      }
    }
    this.wb.lastRunMessage.set(
      `Played macro "${macro.name}" (${executed}/${macro.steps.length} actions executed)`,
    );
    this.wb.toastService.show(`Played macro: ${macro.name}`, {
      detail: `${executed}/${macro.steps.length} action(s) executed`,
      severity: executed > 0 ? 'success' : 'warning',
    });
  }

  onDiagnosticsExported(ev: DiagnosticsExportEvent): void {
    void this.wb.computed
      .exportFileSaver(ev.filename, ev.sanitizedJson, 'application/json;charset=utf-8')
      .then((savedTarget) => {
        this.wb.toastService.show(`Exported sanitized bundle: ${savedTarget ?? ev.filename}`, {
          detail: `${ev.sanitizedJson.length} bytes (secrets redacted)`,
          severity: 'success',
        });
      })
      .catch((err) => {
        this.wb.toastService.show(`Failed to export diagnostics bundle`, {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
      });
  }

  onAnalysisExportMetrics(ev: {
    readonly filename: string;
    readonly format: 'csv' | 'json';
    readonly content: string;
    readonly mimeType: string;
  }): void {
    void this.wb.computed
      .exportFileSaver(ev.filename, ev.content, ev.mimeType)
      .then((savedTarget) => {
        this.wb.toastService.show(
          `Exported ${ev.format.toUpperCase()} metrics: ${savedTarget ?? ev.filename}`,
          {
            detail: `${ev.content.length} bytes`,
            severity: 'success',
          },
        );
      })
      .catch((err) => {
        this.wb.toastService.show(`Failed to export ${ev.format.toUpperCase()} metrics`, {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
      });
  }

  onAnalysisInvalidateCaches(): void {
    this.wb.codeAnalysisService.invalidateCaches();
    this.wb.lastRunMessage.set('Invalidated workspace code-analysis index caches');
    this.wb.toastService.show('Invalidated workspace index caches', {
      detail: 'Rebuilding symbol and metrics index...',
      severity: 'info',
    });
  }

  onAnalysisOpenLocation(loc: AnalysisLocationEvent): void {
    void this.wb.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onAnalysisCompareClones(payload: CloneComparePayload): void {
    this.wb.git.openCustomDiff({
      leftLabel: `${basenameOf(payload.leftPath)}:${payload.leftStartLine}`,
      rightLabel: `${basenameOf(payload.rightPath)}:${payload.rightStartLine}`,
      leftContent: payload.leftContent,
      rightContent: payload.rightContent,
      leftPath: payload.leftPath,
      rightPath: payload.rightPath,
    });
  }

  onAnalysisSafeDelete(rows: readonly DeadCodeRow[]): void {
    void this.wb.actions.runSafeDeleteCheck(rows);
  }

  onMarketplaceInstalled(ev: { readonly id: string; readonly version: string }): void {
    this.wb.toastService.show(`Installed extension ${ev.id}@${ev.version}`, {
      severity: 'success',
    });
  }

  onMarketplaceSampleCommand(commandId: string): void {
    this.wb.toastService.show(`Registered sandboxed command: ${commandId}`, {
      severity: 'info',
    });
  }

  onRemoteSshTerminal(req: RemoteSshTerminalRequest): void {
    this.wb.run.executeCommandInTerminal(req.command);
    this.wb.toastService.show(`Opened SSH session: ${req.hostAlias}`, { severity: 'info' });
  }

  onRemotePodShell(req: K8sPodShellRequest): void {
    this.wb.run.executeCommandInTerminal(req.command);
    this.wb.toastService.show(`Attached shell to pod ${req.podName}`, {
      detail: `${req.context} / ${req.namespace}`,
      severity: 'info',
    });
  }

  onRemoteYamlDiff(req: K8sYamlDiffRequest): void {
    this.wb.git.openCustomDiff({
      leftLabel: `${req.resourceName} (Live Cluster)`,
      rightLabel: `${req.resourceName} (Dry-Run Proposed)`,
      leftContent: req.liveYaml,
      rightContent: req.proposedYaml,
    });
  }

  onRemoteFileCompare(req: RemoteFileCompareRequest): void {
    this.wb.git.openCustomDiff({
      leftLabel: `Local: ${basenameOf(req.localPath)}`,
      rightLabel: `${req.hostAlias}:${req.remotePath}`,
      leftContent: req.localContent,
      rightContent: req.remoteContent,
      leftPath: req.localPath,
    });
  }

  private remoteSessionInitialized = false;

  async initializeRemoteSession(): Promise<void> {
    if (this.remoteSessionInitialized || this.wb.destroyRef.destroyed) {
      return;
    }
    this.remoteSessionInitialized = true;
    const mod = await import('./workbench-remote.helper');
    if (this.wb.destroyRef.destroyed) {
      return;
    }
    await mod.initializeRemoteSessionRuntime(this.wb);
  }

  openRemoteFolderPicker(): void {
    this.wb.remoteFolderPickerOpen.set(true);
    void this.initializeRemoteSession();
  }

  onRemoteStatusPillClick(): void {
    if (this.wb.backendConnection.isDisconnected()) {
      this.wb.remoteReconnectDialogOpen.set(true);
      return;
    }
    this.openRemoteFolderPicker();
  }

  onArchOpenLocation(loc: ArchOpenLocationEvent): void {
    void this.wb.openFileInEditor(loc.filePath, loc.lineNumber, 1);
  }

  onArchRunAffectedTests(ev: ArchRunAffectedTestsEvent): void {
    this.wb.nav.ensureLeftTool('tests');
    if (ev.testFiles.length > 0) {
      void this.wb.testRunnerService.notifyFilesChanged(ev.testFiles);
      if (!this.wb.testRunnerService.liveTestingEnabled()) {
        void this.wb.testRunnerService.runAffectedForFiles(ev.testFiles);
      }
    } else {
      void this.wb.testRunnerService.runAll();
    }
    this.wb.toastService.show(
      `Running ${ev.testFiles.length} impacted test suite(s) for ${ev.targetNodeId}`,
      { severity: 'info' },
    );
  }

  onCollabOpenLocation(loc: CollabOpenLocationEvent): void {
    if (this.wb.collabService.isGuest()) {
      void this.wb.collabService.openSharedFile(loc.filePath).then((buf) => {
        if (buf) {
          this.onCollabOpenSharedBuffer({
            bufferId: buf.id,
            filePath: loc.filePath,
            lineNumber: loc.lineNumber,
          });
        }
      });
      return;
    }
    void this.wb.openFileInEditor(loc.filePath, loc.lineNumber, 1);
  }

  onCollabOpenSharedBuffer(ev: CollabOpenSharedBufferEvent): void {
    const editor = this.wb.editorRef();
    if (!editor) {
      return;
    }
    void editor.selectBuffer(ev.bufferId).then(() => {
      if (ev.lineNumber && ev.lineNumber > 1) {
        return editor.goToPosition(ev.lineNumber, 1);
      }
      return undefined;
    });
  }

  onCollabFollowChanged(ev: CollabFollowChangedEvent): void {
    if (ev.filePath && ev.lineNumber) {
      this.onCollabOpenLocation({ filePath: ev.filePath, lineNumber: ev.lineNumber });
    }
    if (ev.participantName) {
      this.wb.toastService.show(`Following ${ev.participantName}`, { severity: 'info' });
    }
  }

  onCollabRefreshAgentSessions(): void {
    void this.wb.agentSessionsService.refresh();
  }
}
