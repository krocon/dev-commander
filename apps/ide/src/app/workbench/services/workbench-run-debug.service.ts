import {
  AttachProcessItem,
  DebugLocationEvent,
  HttpMethod,
  LaunchConfiguration,
  ListeningPortItem,
  ManifestOpenRequest,
  NotificationRecord,
  PackageInstallRequest,
  ProfilerLocationEvent,
  RunConfiguration,
  ScriptRunRequest,
  TestDiffRequestEvent,
  TestFramework,
  TestLocationEvent,
  TestNode,
  WebStudioHttpRequestEvent,
  WebStudioLocationEvent,
} from '@dev-commander/ide-workbench/tokens';
import type { ShellFileLinkEvent } from '@dev-commander/shell-console/backend';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { ShellConsoleHandle } from '../workbench.handles';
import { Injectable } from '@angular/core';
import { WorkbenchHost } from './workbench-host.token';
import {
  basenameOf,
  describeBackendError,
  isRestrictedModeError,
  resolvePath,
} from './workbench-helpers';

@Injectable({ providedIn: 'root' })
export class WorkbenchRunDebugService {
  private wb!: WorkbenchHost;

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    // --- Build ---
    catalog.registerHandler('build.workspace', () => {
      this.runScript('build');
    });
    catalog.registerHandler('build.check', () => {
      this.runScript('check');
    });

    // --- Run & Test ---
    catalog.registerHandler('run.runSelected', () => this.runScript(this.wb.activeRunConfig()));
    catalog.registerHandler('run.debugSelected', () => {
      this.wb.nav.ensureBottomTool('debug');
      const root = this.wb.computed.activeProjectRoot();
      const activeFile = this.wb.computed.activeFileDisplayPath() || null;
      void this.wb.debugService
        .initialize(root || undefined)
        .then(() => this.wb.debugService.start(undefined, activeFile));
    });
    catalog.registerHandler('debug.currentFile', () => {
      this.debugCurrentFile();
    });
    catalog.registerHandler('debug.cargoRun', () => {
      this.wb.nav.ensureBottomTool('debug');
      void this.wb.debugService.debugCargo(
        'run',
        undefined,
        undefined,
        this.wb.computed.activeProjectRoot(),
      );
      this.wb.lastRunMessage.set('Debugging cargo run');
    });
    catalog.registerHandler('debug.cargoTest', () => {
      this.wb.nav.ensureBottomTool('debug');
      void this.wb.debugService.debugCargo(
        'test',
        undefined,
        undefined,
        this.wb.computed.activeProjectRoot(),
      );
      this.wb.lastRunMessage.set('Debugging cargo test');
    });
    catalog.registerHandler('debug.continue', () => {
      this.wb.nav.ensureBottomTool('debug');
      if (this.wb.debugService.isPaused()) {
        void this.wb.debugService.continue();
      } else {
        const root = this.wb.computed.activeProjectRoot();
        const activeFile = this.wb.computed.activeFileDisplayPath() || null;
        void this.wb.debugService
          .initialize(root || undefined)
          .then(() => this.wb.debugService.start(undefined, activeFile));
      }
    });
    catalog.registerHandler('debug.stepOver', () => {
      if (this.wb.debugService.isPaused()) {
        void this.wb.debugService.stepOver();
      }
    });
    catalog.registerHandler('debug.stepInto', () => {
      if (this.wb.debugService.isPaused()) {
        void this.wb.debugService.stepInto();
      }
    });
    catalog.registerHandler('debug.stepOut', () => {
      if (this.wb.debugService.isPaused()) {
        void this.wb.debugService.stepOut();
      }
    });
    catalog.registerHandler('debug.stop', () => {
      if (this.wb.debugService.isRunning() || this.wb.debugService.isPaused()) {
        void this.wb.debugService.stop();
      }
    });
    catalog.registerHandler('test.runAll', () => {
      this.wb.nav.ensureLeftTool('tests');
      const root = this.wb.computed.activeProjectRoot();
      this.wb.testRunnerService.setWorkspaceRoot(root || undefined);
      void this.wb.testRunnerService.runAll();
    });
    catalog.registerHandler('test.toggleLiveTesting', () => {
      this.wb.testRunnerService.toggleLiveTesting();
      this.wb.toastService.show(
        this.wb.testRunnerService.liveTestingEnabled()
          ? 'Live Unit Testing enabled'
          : 'Live Unit Testing paused',
        { severity: 'info' },
      );
    });
  }

  onDebugOpenLocation(loc: DebugLocationEvent): void {
    void this.wb.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onTestOpenLocation(loc: TestLocationEvent): void {
    const resolved = resolvePath(this.wb.computed.activeProjectRoot(), loc.filePath);
    void this.wb.openFileInEditor(resolved, loc.line, loc.column ?? 1);
  }

  onTestOpenDiff(req: TestDiffRequestEvent): void {
    this.wb.git.openCustomDiff({
      leftLabel: `${req.testName} (Expected)`,
      rightLabel: `${req.testName} (Actual)`,
      leftContent: req.expected,
      rightContent: req.actual,
    });
  }

  onDebugTestNode(node: TestNode): void {
    this.wb.nav.ensureBottomTool('debug');
    const root = this.wb.computed.activeProjectRoot();
    const filePath = node.filePath ?? '';
    const useFullName =
      node.framework === 'pytest' ||
      node.framework === 'unittest' ||
      node.framework === 'junitMaven' ||
      node.framework === 'junitGradle' ||
      node.framework === 'goTest' ||
      node.framework === 'dotnet' ||
      node.framework === 'phpunit';
    const testName =
      node.kind === 'test' || (useFullName && node.kind === 'suite')
        ? useFullName
          ? node.fullName
          : node.label
        : undefined;
    void this.wb.debugService.debugTest(filePath, testName, node.framework, root);
    this.wb.lastRunMessage.set(`Debugging test: ${node.label}`);
  }

  openNotificationsCenter(): void {
    const bottom = this.wb.layoutService.bottomDock();
    if (
      bottom.open &&
      bottom.activeToolId === 'services' &&
      this.wb.servicesInitialTab() === 'notifications'
    ) {
      this.wb.nav.hideBottomPanel();
      return;
    }
    this.wb.servicesInitialTab.set('notifications');
    this.wb.nav.ensureBottomTool('services');
  }

  onServicePortOpenRequested(portItem: ListeningPortItem): void {
    if (/^https?:\/\//i.test(portItem.url)) {
      void this.wb.openExternalUrl(portItem.url);
      return;
    }
    const msg = `${portItem.url} is not an HTTP(S) browser URL`;
    this.wb.lastRunMessage.set(msg);
    this.wb.toastService.show(msg, { severity: 'info' });
  }

  onServiceNotificationAction(notification: NotificationRecord): void {
    const commandId = notification.actionCommandId?.trim() ?? '';
    if (commandId === 'release.openUpdateDialog') {
      this.wb.updateDialogOpen.set(true);
      return;
    }
    if (commandId.startsWith('agent-session-review:')) {
      const sid = commandId.slice('agent-session-review:'.length);
      this.wb.ai.openAgentSessionsCenter();
      void this.wb.agentSessionsService.selectSession(sid).then(() => {
        this.wb.agentSessionsService.activeSubView.set('review');
        void this.wb.agentSessionsService.loadReviewDiff(sid);
      });
      return;
    }
    if (commandId.startsWith('agent-session:')) {
      const sid = commandId.slice('agent-session:'.length);
      this.wb.ai.openAgentSessionsCenter();
      void this.wb.agentSessionsService.selectSession(sid).then((full) => {
        if (full) {
          this.wb.ai.onOpenManagedSessionInAgentPanel(full);
        }
      });
      return;
    }
    if (commandId.startsWith('services.openPort.')) {
      const port = Number.parseInt(commandId.slice('services.openPort.'.length), 10);
      if (Number.isFinite(port) && port > 0) {
        const knownPort = this.wb.servicesStore.ports().find((item) => item.port === port);
        const url =
          knownPort && /^https?:\/\//i.test(knownPort.url)
            ? knownPort.url
            : `http://localhost:${port}`;
        void this.wb.openExternalUrl(url);
        return;
      }
    }
    if (/^https?:\/\//i.test(commandId)) {
      void this.wb.openExternalUrl(commandId);
      return;
    }
    if (commandId) {
      void this.wb.actionCatalog.execute(commandId);
      return;
    }
    const urlMatch = /https?:\/\/[^\s)]+/i.exec(notification.message);
    if (urlMatch) {
      void this.wb.openExternalUrl(urlMatch[0]);
    }
  }

  async openExternalUrl(url: string): Promise<void> {
    try {
      await this.wb.backend.openExternalUrl(url);
      this.wb.lastRunMessage.set(`Opened ${url} in browser`);
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      this.wb.lastRunMessage.set(`Failed to open ${url}: ${detail}`);
      this.wb.toastService.show(`Failed to open ${url}`, {
        detail,
        severity: 'error',
      });
    }
  }

  startDebugSelected(): void {
    this.wb.nav.ensureBottomTool('debug');
    void this.wb.debugService.start();
  }

  onPackageScriptRun(req: ScriptRunRequest): void {
    const cwd = req.manifestPath ? this.wb.actions.parentDirectoryOf(req.manifestPath) : undefined;
    if (req.debug) {
      this.wb.nav.ensureBottomTool('debug');
      void this.wb.debugService.debugNpmScript(
        req.scriptName,
        cwd || this.wb.computed.activeProjectRoot(),
        req.packageManager,
      );
      this.wb.lastRunMessage.set(`Debugging script: ${req.scriptName}`);
      return;
    }
    this.executeCommandInTerminal(
      req.resolvedCommand,
      cwd || this.wb.computed.activeProjectRoot(),
      {
        announce: `Running ${req.resolvedCommand}`,
      },
    );
  }

  onPackageInstallRequested(req: PackageInstallRequest): void {
    const cwd = req.cwd || this.wb.computed.activeProjectRoot();
    this.executeCommandInTerminal(req.command, cwd);
    this.wb.toastService.show(`Installing dependencies (${req.packageManager})`, {
      detail: req.command,
      severity: 'info',
      durationMs: 2500,
    });
  }

  onRunConfigRequested(config: RunConfiguration): void {
    const root = this.wb.computed.activeProjectRoot();
    const resolveCwd = (cfgCwd: string): string => {
      if (!cfgCwd || cfgCwd === '.') {
        return root;
      }
      return resolvePath(root, cfgCwd);
    };
    if (config.kind === 'compound' && config.compoundIds.length > 0) {
      const all = this.wb.packagesService.runConfigurations();
      const parts = config.compoundIds
        .map((id) => all.find((item) => item.id === id))
        .filter((item): item is RunConfiguration => item !== undefined);
      if (parts.length > 0) {
        for (const sub of parts) {
          this.onRunConfigRequested(sub);
        }
        return;
      }
    }
    const baseCmd =
      config.kind === 'npmScript' && config.packageManager
        ? config.packageManager === 'npm'
          ? `npm run ${config.command}`
          : `${config.packageManager} ${config.command}`
        : config.command;
    const fullCommand = [baseCmd, ...config.args].filter((part) => part.length > 0).join(' ');
    if (!fullCommand.trim()) {
      return;
    }
    this.executeCommandInTerminal(fullCommand, resolveCwd(config.cwd), {
      announce: `Running ${config.name}`,
    });
  }

  onNpmManifestOpen(req: ManifestOpenRequest): void {
    void this.wb.openFileInEditor(req.manifestPath, req.lineNumber ?? 1, 1);
  }

  showNpmScriptsInLeftSplit(manifestPath?: string): void {
    const dock = this.wb.layoutService.leftDock();
    if (dock.primaryToolId === 'npm') {
      this.wb.layoutService.activateSideTool('left', 'npm');
    } else if (dock.secondaryToolId !== 'npm') {
      this.wb.layoutService.setSideSecondaryTool('left', 'npm');
    } else if (!dock.open) {
      this.wb.layoutService.activateSideTool('left', 'npm');
    }
    const targetDir = manifestPath
      ? this.wb.actions.parentDirectoryOf(manifestPath)
      : this.wb.computed.activeProjectRoot();
    void this.wb.packagesService.refresh(targetDir || this.wb.computed.activeProjectRoot());
    this.wb.lastRunMessage.set('Showing npm scripts panel');
  }

  async runHtmlFileInStaticServer(filePath: string, fileName: string): Promise<void> {
    const rootDir =
      this.wb.actions.parentDirectoryOf(filePath) || this.wb.computed.activeProjectRoot();
    try {
      const server = await this.wb.backend.startStaticWebServer(rootDir, fileName);
      this.wb.servicesStore.pushNotification({
        title: `HTML Server Ready (:${server.port})`,
        message: `Serving ${rootDir} at ${server.url}`,
        severity: 'success',
        source: 'Web Server',
        actionLabel: 'Open Browser',
        actionCommandId: server.url,
      });
      this.wb.lastRunMessage.set(`Serving ${fileName} at ${server.url}`);
      this.wb.toastService.show(`Serving ${fileName}`, {
        detail: server.url,
        severity: 'success',
      });
      await this.wb.openExternalUrl(server.url);
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      this.wb.lastRunMessage.set(`Failed to start web server for ${fileName}: ${detail}`);
      this.wb.toastService.show(`Failed to start web server`, {
        detail,
        severity: 'error',
      });
    }
  }

  onTerminalFileLink(link: ShellFileLinkEvent): void {
    const resolved = resolvePath(link.cwd || this.wb.computed.activeProjectRoot(), link.target);
    void this.wb.openFileInEditor(resolved, link.line ?? 1, link.column ?? 1);
    this.wb.lastRunMessage.set(`Jump to ${link.target}:${link.line ?? 1}`);
  }

  onWebStudioOpenLocation(loc: WebStudioLocationEvent): void {
    void this.wb.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onWebStudioOpenHttpRequest(req: WebStudioHttpRequestEvent): void {
    this.wb.nav.ensureRightTool('http');
    const normalizedMethod = req.method.toUpperCase() as HttpMethod;
    this.wb.httpClientService.setMethod(normalizedMethod);
    this.wb.httpClientService.setUrl(req.url);
    this.wb.httpClientService.setRequestName(req.sourceLabel);
    if (req.body !== undefined) {
      this.wb.httpClientService.setBody(req.body);
    }
    for (const header of req.headers ?? []) {
      this.wb.httpClientService.addHeader(header.name, header.value);
    }
    this.wb.lastRunMessage.set(`Loaded ${req.method} ${req.url} in HTTP Client`);
    this.wb.toastService.show(`Opened ${req.method} request in HTTP Client`, {
      detail: req.sourceLabel,
      severity: 'info',
    });
  }

  onProfilerOpenLocation(loc: ProfilerLocationEvent): void {
    void this.wb.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onProfilerAttachProcess(proc: AttachProcessItem): void {
    this.wb.nav.ensureBottomTool('debug');
    const attachConfig: LaunchConfiguration = {
      name: `Attach: ${proc.name} (PID ${proc.pid})`,
      type: proc.runtime.toLowerCase().includes('rust') ? 'lldb' : 'node',
      request: 'attach',
      port: proc.debugPort ?? undefined,
      cwd: this.wb.computed.activeProjectRoot(),
      extra: {
        processId: proc.pid,
        pid: proc.pid,
        ...(proc.debugPort !== null && proc.debugPort !== undefined
          ? { port: proc.debugPort }
          : {}),
      },
    };
    this.wb.profilerService.beginAttach(proc);
    void this.wb.debugService.start(attachConfig).then(() => {
      const err = this.wb.debugService.errorMessage();
      const failed = this.wb.debugService.sessionState() === 'error' || err !== null;
      if (failed) {
        const message = err ?? `Failed to attach debugger to ${proc.name} (PID ${proc.pid}).`;
        this.wb.profilerService.reportAttachOutcome(proc.pid, false, message);
        this.wb.toastService.show(`Failed to attach to ${proc.name} (PID ${proc.pid})`, {
          detail: message,
          severity: 'error',
        });
        return;
      }
      const message = `Attached DAP session to PID ${proc.pid} (${proc.name}${proc.debugPort ? ` :${proc.debugPort}` : ''}).`;
      this.wb.profilerService.reportAttachOutcome(proc.pid, true, message);
      this.wb.toastService.show(`Attached debugger to ${proc.name} (PID ${proc.pid})`, {
        detail: proc.runtime,
        severity: 'success',
      });
    });
  }

  openTerminalInDirectory(targetDir: string): void {
    this.wb.nav.ensureBottomTool('terminal');
    const dir = targetDir.trim() || this.wb.computed.activeProjectRoot();
    const run = (shell: ShellConsoleHandle) => {
      void shell.openNewTabInCwd(dir);
    };
    this.whenShellReady(run);
  }

  resolveDirectoryForPath(rawPath: string): string {
    const trimmed = rawPath.trim();
    if (!trimmed) {
      return this.wb.computed.activeProjectRoot();
    }
    const row = this.wb.explorerService.visibleRows().find((r) => r.node.path === trimmed);
    if (row) {
      return row.node.isDir ? row.node.path : this.wb.actions.parentDirectoryOf(row.node.path);
    }
    const base = basenameOf(trimmed);
    if (base.includes('.') && !base.startsWith('.')) {
      return this.wb.actions.parentDirectoryOf(trimmed) || this.wb.computed.activeProjectRoot();
    }
    return trimmed;
  }

  executeCommandInTerminal(
    command: string,
    cwd?: string,
    options?: { readonly announce?: string; readonly reveal?: boolean },
  ): void {
    if (options?.reveal !== false || !this.wb.shellRef()) {
      this.wb.nav.ensureBottomTool('terminal');
    }
    this.wb.lastRunMessage.set(`Starting: ${command}`);
    const targetCwd = cwd ?? this.wb.computed.activeProjectRoot();
    this.whenShellReady((shell) => {
      shell.runCommandInActiveTab(command, targetCwd).then(
        () => {
          this.wb.lastRunMessage.set(`Running: ${command}`);
          if (options?.announce) {
            this.wb.toastService.show(options.announce, {
              detail: options.announce.includes(command) ? undefined : command,
              severity: 'info',
              durationMs: 2500,
            });
          }
        },
        (err: unknown) => this.reportTerminalRunFailure(command, err),
      );
    });
  }

  whenShellReady(action: (shell: ShellConsoleHandle) => void): void {
    const current = this.wb.shellRef();
    if (current) {
      action(current);
      return;
    }
    const earlier = this.wb.runtime.pendingShellAction();
    this.wb.runtime.pendingShellAction.set(
      earlier
        ? (shell) => {
            earlier(shell);
            action(shell);
          }
        : action,
    );
  }

  reportTerminalRunFailure(command: string, err: unknown): void {
    const message = describeBackendError(err);
    if (isRestrictedModeError(err)) {
      this.wb.lastRunMessage.set(`Blocked by Restricted Mode: ${command}`);
      this.wb.toastService.show(`Restricted Mode: "${command}" was not started`, {
        detail: 'Trust this folder in the Security Center (now open on the left) to run scripts.',
        severity: 'warning',
        durationMs: 10000,
      });
      this.wb.tools.openSecuritySection('trust-security');
      return;
    }
    this.wb.lastRunMessage.set(`Failed to start: ${command}`);
    this.wb.toastService.show(`Could not start "${command}"`, {
      detail: message || 'The terminal session could not be started.',
      severity: 'error',
      durationMs: 10000,
    });
  }

  onRunConfigChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.wb.activeRunConfig.set(target.value);
  }

  runScriptFromEditor(scriptName: string): void {
    const path = this.wb.computed.activeFileDisplayPath();
    const isManifest = basenameOf(path) === 'package.json' && /[\\/]/.test(path);
    this.runScript(scriptName, isManifest ? this.wb.actions.parentDirectoryOf(path) : undefined);
  }

  debugScriptFromEditor(scriptName: string): void {
    const path = this.wb.computed.activeFileDisplayPath();
    const isManifest = basenameOf(path) === 'package.json' && /[\\/]/.test(path);
    const cwd =
      (isManifest ? this.wb.actions.parentDirectoryOf(path) : undefined) ||
      this.wb.computed.activeProjectRoot();
    this.wb.nav.ensureBottomTool('debug');
    void this.wb.debugService.debugNpmScript(
      scriptName,
      cwd,
      this.wb.packagesService.packageManager() || 'pnpm',
    );
    this.wb.lastRunMessage.set(`Debugging script: ${scriptName}`);
  }

  runTestFromEditor(ev: {
    readonly filePath: string;
    readonly line: number;
    readonly testName: string;
    readonly testId?: string;
    readonly framework?: string;
  }): void {
    this.wb.nav.ensureLeftTool('tests');
    const root = this.wb.computed.activeProjectRoot();
    this.wb.testRunnerService.setWorkspaceRoot(root || undefined);
    void this.wb.testRunnerService.runTestAtLocation(
      ev.filePath,
      ev.testName,
      ev.testId,
      (ev.framework as TestFramework | undefined) ?? null,
    );
    this.wb.lastRunMessage.set(`Running test: ${ev.testName}`);
  }

  debugTestFromEditor(ev: {
    readonly filePath: string;
    readonly line: number;
    readonly testName: string;
    readonly framework?: string;
  }): void {
    this.wb.nav.ensureBottomTool('debug');
    void this.wb.debugService.debugTest(
      ev.filePath,
      ev.testName,
      ev.framework,
      this.wb.computed.activeProjectRoot(),
    );
    this.wb.lastRunMessage.set(`Debugging test: ${ev.testName}`);
  }

  debugCurrentFile(): void {
    const filePath = this.wb.computed.activeFileDisplayPath();
    if (!filePath) {
      this.wb.toastService.show('Open a source file to debug.', { severity: 'warning' });
      return;
    }
    this.wb.nav.ensureBottomTool('debug');
    void this.wb.debugService.debugCurrentFile(filePath, this.wb.computed.activeProjectRoot());
    this.wb.lastRunMessage.set(`Debugging ${filePath}`);
  }

  runScript(scriptName: string, cwd?: string): void {
    const trimmed = scriptName.trim();
    if (!trimmed) {
      return;
    }
    const committed = this.wb.settingsStore.committed();
    if (committed.buildDeployment.autoSaveBeforeRun && this.wb.computed.hasDirtyBuffers()) {
      void this.wb.project.saveAllBuffers();
    }
    const pm =
      this.wb.packagesService.packages().length > 0
        ? this.wb.packagesService.packageManager()
        : committed.languagesAndTools.packageManager;
    const cmd = pm === 'npm' ? `npm run ${trimmed}` : `${pm} ${trimmed}`;
    this.executeCommandInTerminal(cmd, cwd || this.wb.computed.activeProjectRoot(), {
      announce: `Running ${cmd}`,
      reveal: committed.buildDeployment.openRunToolWindowOnStart,
    });
  }
}
