import { TestBed } from '@angular/core/testing';
import { ActionCatalogService, ToastService } from '@dev-commander/ui-kit';
import { describe, expect, it, vi } from 'vitest';
import {
  EMPTY_EXTENSION_HOST_SNAPSHOT,
  EXTENSION_HOST_BACKEND_API,
  ExtensionHostBackendApi,
  ExtensionHostSnapshot,
} from './extension-host.models';
import { BrowserExtensionHostFake } from './extension-host.in-memory';
import { ExtensionHostService } from './extension-host.service';

function makeActiveSnapshot(overrides: Partial<ExtensionHostSnapshot> = {}): ExtensionHostSnapshot {
  return {
    restrictedMode: false,
    loadedExtensions: [
      {
        extensionId: 'dev-commander.reference-todo-linter',
        version: '1.0.0',
        active: true,
        fuelConsumedTotal: 24930,
        activationEvents: ['onStartup'],
        lastError: null,
      },
    ],
    commands: [
      {
        extensionId: 'dev-commander.reference-todo-linter',
        id: 'referenceTodo.scanSummary',
        title: 'TODO Linter: Summarize Open TODOs',
        category: 'TODO Linter',
      },
    ],
    statusBarItems: [
      {
        extensionId: 'dev-commander.reference-todo-linter',
        id: 'referenceTodo.counter',
        text: 'TODOs: 2',
        tooltip: 'Click to summarize',
        commandId: 'referenceTodo.scanSummary',
      },
    ],
    notifications: [
      {
        extensionId: 'dev-commander.reference-todo-linter',
        level: 'info',
        title: 'TODO Linter Ready',
        detail: 'Activated via onStartup',
      },
    ],
    diagnostics: [
      {
        extensionId: 'dev-commander.reference-todo-linter',
        filePath: 'src/app.rs',
        range: { start: { line: 2, column: 5 }, end: { line: 2, column: 9 } },
        severity: 'warning',
        code: 'TODO001',
        source: 'reference-todo-linter',
        message: 'Open TODO marker',
      },
    ],
    serverConfigs: [],
    chatSlashCommands: [
      {
        extensionId: 'dev-commander.reference-todo-linter',
        name: 'todo-audit',
        description: 'Summarize open TODOs',
        argumentHint: '[filter]',
      },
    ],
    chatContextProviders: [
      {
        extensionId: 'dev-commander.reference-todo-linter',
        id: 'todo-list',
        label: 'Active File TODOs',
        description: 'Provides open TODO items',
      },
    ],
    logs: ['[INFO] Activated reference-todo-linter'],
    ...overrides,
  };
}

describe('ExtensionHostService (Prompt 027)', () => {
  it('registers WASM commands in ActionCatalogService, runs them, and cleanly unregisters on uninstall or Restricted Mode', async () => {
    let currentSnapshot = makeActiveSnapshot();
    const executeSpy = vi.fn(async () => ({
      ok: true,
      message: 'Found 2 TODOs',
      proposedEdits: [],
    }));
    const fake = new BrowserExtensionHostFake();
    const backend: ExtensionHostBackendApi = {
      ...fake,
      getHostSnapshot: async () => currentSnapshot,
      activateEvent: async () => currentSnapshot,
      executeCommand: executeSpy,
      installUnified: fake.installUnified.bind(fake),
      setWorkspaceDisabled: fake.setWorkspaceDisabled.bind(fake),
      analyzeDocument: fake.analyzeDocument.bind(fake),
      provideCompletions: fake.provideCompletions.bind(fake),
      provideHover: fake.provideHover.bind(fake),
      provideCodeActions: fake.provideCodeActions.bind(fake),
      handleChatSlashCommand: fake.handleChatSlashCommand.bind(fake),
      resolveChatContext: fake.resolveChatContext.bind(fake),
      downloadVerifiedBinary: fake.downloadVerifiedBinary.bind(fake),
      listRegistrySources: fake.listRegistrySources.bind(fake),
      saveRegistrySources: fake.saveRegistrySources.bind(fake),
      fetchStaticRegistryIndex: fake.fetchStaticRegistryIndex.bind(fake),
      installFromStaticRegistry: fake.installFromStaticRegistry.bind(fake),
      getWorkspaceRecommendations: fake.getWorkspaceRecommendations.bind(fake),
      auditVsixPath: fake.auditVsixPath.bind(fake),
    };

    TestBed.configureTestingModule({
      providers: [{ provide: EXTENSION_HOST_BACKEND_API, useValue: backend }],
    });

    const service = TestBed.inject(ExtensionHostService);
    const catalog = TestBed.inject(ActionCatalogService);
    const toasts = TestBed.inject(ToastService);

    await service.syncWorkspaceContext('/workspace/trusted', true);

    // Command is registered and executable in the Command Palette catalog.
    expect(catalog.actions().some((a) => a.id === 'referenceTodo.scanSummary')).toBe(true);
    expect(catalog.isRegistered('referenceTodo.scanSummary')).toBe(true);
    expect(service.statusBarItems()[0]?.text).toBe('TODOs: 2');
    expect(service.diagnostics()).toHaveLength(1);
    expect(toasts.toasts().some((t) => t.title === 'TODO Linter Ready')).toBe(true);

    expect(catalog.execute('referenceTodo.scanSummary')).toBe(true);
    await vi.waitFor(() => {
      expect(executeSpy).toHaveBeenCalledTimes(1);
    });

    // Entering Restricted Mode or uninstalling removes commands immediately from Command Palette.
    currentSnapshot = { ...EMPTY_EXTENSION_HOST_SNAPSHOT, restrictedMode: true };
    await service.syncWorkspaceContext('/workspace/untrusted', false);
    expect(service.restrictedMode()).toBe(true);
    expect(catalog.actions().some((a) => a.id === 'referenceTodo.scanSummary')).toBe(false);
    expect(catalog.isRegistered('referenceTodo.scanSummary')).toBe(false);
    expect(service.statusBarItems()).toHaveLength(0);
    expect(service.diagnostics()).toHaveLength(0);
  });

  it('requires explicit permission approval confirmation before calling installUnified', async () => {
    const fake = new BrowserExtensionHostFake();
    const installSpy = vi.spyOn(fake, 'installUnified');

    TestBed.configureTestingModule({
      providers: [{ provide: EXTENSION_HOST_BACKEND_API, useValue: fake }],
    });

    const service = TestBed.inject(ExtensionHostService);
    service.requestInstallApproval({
      mode: 'local',
      title: 'Reference TODO Linter',
      extensionId: 'dev-commander.reference-todo-linter',
      version: '1.0.0',
      publisher: 'dev-commander',
      description: 'WASM component',
      sourcePath: '/repo/extensions/reference-todo-linter',
      permissions: ['workspaceRead', 'wasmExecution', 'editorIntelligence', 'chatProvider'],
      allowedNetworkHosts: [],
      allowedProcesses: [],
      contributionsSummary: ['1 command'],
      hasWasm: true,
    });

    expect(service.pendingInstallApproval()?.extensionId).toBe(
      'dev-commander.reference-todo-linter',
    );
    expect(installSpy).not.toHaveBeenCalled();

    const res = await service.confirmPendingInstall([
      'workspaceRead',
      'wasmExecution',
      'editorIntelligence',
      'chatProvider',
    ]);
    expect(res?.extension.manifest.id).toBe('dev-commander.reference-todo-linter');
    expect(installSpy).toHaveBeenCalledWith(
      '/repo/extensions/reference-todo-linter',
      true,
      ['workspaceRead', 'wasmExecution', 'editorIntelligence', 'chatProvider'],
      null,
    );
    expect(service.pendingInstallApproval()).toBeNull();
  });

  it('activates lazy onLanguage WASM extensions via hasWasmExtensions even when loadedExtensions is empty', async () => {
    const hoverSpy = vi.fn(async () => [
      {
        extensionId: 'dev-commander.lazy-toml',
        contentsMarkdown: 'Lazy TOML hover',
        range: null,
      },
    ]);
    const fake = new BrowserExtensionHostFake();
    const backend: ExtensionHostBackendApi = {
      ...fake,
      getHostSnapshot: async () => ({
        ...EMPTY_EXTENSION_HOST_SNAPSHOT,
        restrictedMode: false,
        hasInstalledWasmExtensions: true,
        loadedExtensions: [],
      }),
      activateEvent: async () => ({
        ...EMPTY_EXTENSION_HOST_SNAPSHOT,
        restrictedMode: false,
        hasInstalledWasmExtensions: true,
        loadedExtensions: [],
      }),
      provideHover: hoverSpy,
      installUnified: fake.installUnified.bind(fake),
      setWorkspaceDisabled: fake.setWorkspaceDisabled.bind(fake),
      executeCommand: fake.executeCommand.bind(fake),
      analyzeDocument: fake.analyzeDocument.bind(fake),
      provideCompletions: fake.provideCompletions.bind(fake),
      provideCodeActions: fake.provideCodeActions.bind(fake),
      handleChatSlashCommand: fake.handleChatSlashCommand.bind(fake),
      resolveChatContext: fake.resolveChatContext.bind(fake),
      downloadVerifiedBinary: fake.downloadVerifiedBinary.bind(fake),
      listRegistrySources: fake.listRegistrySources.bind(fake),
      saveRegistrySources: fake.saveRegistrySources.bind(fake),
      fetchStaticRegistryIndex: fake.fetchStaticRegistryIndex.bind(fake),
      installFromStaticRegistry: fake.installFromStaticRegistry.bind(fake),
      getWorkspaceRecommendations: fake.getWorkspaceRecommendations.bind(fake),
      auditVsixPath: fake.auditVsixPath.bind(fake),
    };

    TestBed.configureTestingModule({
      providers: [{ provide: EXTENSION_HOST_BACKEND_API, useValue: backend }],
    });
    const service = TestBed.inject(ExtensionHostService);
    await service.syncWorkspaceContext('/workspace/trusted', true);

    expect(service.loadedExtensions()).toHaveLength(0);
    expect(service.hasWasmExtensions()).toBe(true);

    const hovers = await service.provideHover(
      { filePath: 'Cargo.toml', languageId: 'toml', text: '[package]' },
      { line: 1, column: 2 },
    );
    expect(hoverSpy).toHaveBeenCalledTimes(1);
    expect(hovers[0]?.contentsMarkdown).toBe('Lazy TOML hover');
  });

  it('forwards proposedEdits from executeCommand and handleChatSlashCommand to the edits applier', async () => {
    const sampleEdit = {
      filePath: 'src/app.rs',
      range: { start: { line: 1, column: 1 }, end: { line: 1, column: 5 } },
      newText: '// DONE',
    };
    const fake = new BrowserExtensionHostFake();
    const backend: ExtensionHostBackendApi = {
      ...fake,
      getHostSnapshot: async () => makeActiveSnapshot(),
      activateEvent: async () => makeActiveSnapshot(),
      executeCommand: async () => ({
        ok: true,
        message: 'Applied fix',
        proposedEdits: [sampleEdit],
      }),
      handleChatSlashCommand: async () => ({
        extensionId: 'dev-commander.reference-todo-linter',
        markdown: 'Proposed 1 edit',
        proposedEdits: [sampleEdit],
      }),
      installUnified: fake.installUnified.bind(fake),
      setWorkspaceDisabled: fake.setWorkspaceDisabled.bind(fake),
      analyzeDocument: fake.analyzeDocument.bind(fake),
      provideCompletions: fake.provideCompletions.bind(fake),
      provideHover: fake.provideHover.bind(fake),
      provideCodeActions: fake.provideCodeActions.bind(fake),
      resolveChatContext: fake.resolveChatContext.bind(fake),
      downloadVerifiedBinary: fake.downloadVerifiedBinary.bind(fake),
      listRegistrySources: fake.listRegistrySources.bind(fake),
      saveRegistrySources: fake.saveRegistrySources.bind(fake),
      fetchStaticRegistryIndex: fake.fetchStaticRegistryIndex.bind(fake),
      installFromStaticRegistry: fake.installFromStaticRegistry.bind(fake),
      getWorkspaceRecommendations: fake.getWorkspaceRecommendations.bind(fake),
      auditVsixPath: fake.auditVsixPath.bind(fake),
    };

    TestBed.configureTestingModule({
      providers: [{ provide: EXTENSION_HOST_BACKEND_API, useValue: backend }],
    });
    const service = TestBed.inject(ExtensionHostService);
    const applier = vi.fn(async () => undefined);
    service.setProposedEditsApplier(applier);
    await service.syncWorkspaceContext('/workspace/trusted', true);

    await service.executeCommand('referenceTodo.scanSummary');
    await service.handleChatSlashCommand('todo-audit', 'fix');

    expect(applier).toHaveBeenCalledTimes(2);
    expect(applier).toHaveBeenNthCalledWith(1, 'Applied fix', [sampleEdit]);
    expect(applier).toHaveBeenNthCalledWith(2, '/todo-audit', [sampleEdit]);
  });

  it('surfaces VSIX audit errors and supports project disable -> re-enable lifecycle via snapshot', async () => {
    const fake = new BrowserExtensionHostFake();
    const backend: ExtensionHostBackendApi = {
      ...fake,
      getHostSnapshot: fake.getHostSnapshot.bind(fake),
      activateEvent: fake.activateEvent.bind(fake),
      setWorkspaceDisabled: fake.setWorkspaceDisabled.bind(fake),
      installUnified: fake.installUnified.bind(fake),
      executeCommand: fake.executeCommand.bind(fake),
      analyzeDocument: fake.analyzeDocument.bind(fake),
      provideCompletions: fake.provideCompletions.bind(fake),
      provideHover: fake.provideHover.bind(fake),
      provideCodeActions: fake.provideCodeActions.bind(fake),
      handleChatSlashCommand: fake.handleChatSlashCommand.bind(fake),
      resolveChatContext: fake.resolveChatContext.bind(fake),
      downloadVerifiedBinary: fake.downloadVerifiedBinary.bind(fake),
      listRegistrySources: fake.listRegistrySources.bind(fake),
      saveRegistrySources: fake.saveRegistrySources.bind(fake),
      fetchStaticRegistryIndex: fake.fetchStaticRegistryIndex.bind(fake),
      installFromStaticRegistry: fake.installFromStaticRegistry.bind(fake),
      getWorkspaceRecommendations: fake.getWorkspaceRecommendations.bind(fake),
      auditVsixPath: async () => {
        throw new Error('VSIX package directory not found');
      },
    };

    TestBed.configureTestingModule({
      providers: [{ provide: EXTENSION_HOST_BACKEND_API, useValue: backend }],
    });
    const service = TestBed.inject(ExtensionHostService);
    await service.syncWorkspaceContext('/workspace/trusted', true);

    const res = await service.auditVsix('acme.missing-vsix');
    expect(res).toBeNull();
    expect(service.vsixAuditErrors().get('acme.missing-vsix')).toContain(
      'VSIX package directory not found',
    );

    await service.setWorkspaceDisabled('dev-commander.reference-todo-linter', true);
    expect(service.disabledForActiveWorkspace()).toContain('dev-commander.reference-todo-linter');

    await service.setWorkspaceDisabled('dev-commander.reference-todo-linter', false);
    expect(service.disabledForActiveWorkspace()).not.toContain(
      'dev-commander.reference-todo-linter',
    );
  });
});
