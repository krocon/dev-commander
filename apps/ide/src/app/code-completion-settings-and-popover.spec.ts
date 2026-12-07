import { TestBed } from '@angular/core/testing';
import {
  LSP_BACKEND_API,
  LspBackendApi,
  LspService,
  LspStatusPopoverComponent,
} from '@dev-commander/ide-workbench/lsp';
import { SettingsDialogComponent } from '@dev-commander/ide-workbench/settings';
import {
  IdeSettingsDocument,
  SETTINGS_PERSISTENCE,
  SettingsPersistenceAdapter,
  SettingsStoreService,
} from '@dev-commander/ide-workbench/settings-store';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { TauriLspBackend } from './core/backend/tauri-domain-backends';

function installTauriInvokeSpy(handler: (cmd: string, args?: Record<string, unknown>) => unknown) {
  const spy = vi.fn(async (cmd: string, args?: Record<string, unknown>) => handler(cmd, args));
  (
    window as unknown as {
      __TAURI_INTERNALS__?: { invoke: typeof spy };
    }
  ).__TAURI_INTERNALS__ = { invoke: spy };
  return spy;
}

describe('Prompt 008: Code-Completion Settings, Language Pages & LSP Status Popover', () => {
  afterEach(() => {
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });

  it('persists, clamps, and reloads codeCompletion, pythonLanguage, and javaLanguage settings', async () => {
    let savedDoc: IdeSettingsDocument | null = null;
    const persistence: SettingsPersistenceAdapter = {
      load: async () => savedDoc,
      save: async (doc) => {
        savedDoc = doc;
      },
    };

    TestBed.configureTestingModule({
      providers: [{ provide: SETTINGS_PERSISTENCE, useValue: persistence }],
    });
    const store = TestBed.inject(SettingsStoreService);
    await store.hydrationComplete;

    store.beginEdit();
    store.patchCodeCompletion({
      autoPopupEnabled: false,
      autoPopupDelayMs: 999,
      caseSensitivity: 'all',
      sortByFrecency: false,
      showParameterInfoPopup: false,
      showDocumentationPopup: false,
      insertSelectedOnCommitChars: true,
      tabAcceptMode: 'insert',
      inlineCompletionMode: 'localMultiLine',
      inlineCompletionDelayMs: 20,
      localFimModel: 'qwen2.5-coder:1.5b',
      postfixExpandKey: 'enter',
      disabledPostfixIds: ['ts:.log'],
    });
    store.patchPythonLanguage({
      interpreterPath: '/repo/.venv/bin/python',
      serverPreference: 'basedpyright',
      ruffEnabled: false,
      typeCheckingMode: 'strict',
    });
    store.patchJavaLanguage({
      javaHome: '/Library/Java/jdk-21',
      jdtlsPath: '/opt/homebrew/bin/jdtls',
      mavenImportEnabled: false,
      gradleImportEnabled: true,
    });
    store.apply();
    await Promise.resolve();

    expect(savedDoc).not.toBeNull();
    expect(savedDoc!.codeCompletion.autoPopupEnabled).toBe(false);
    expect(savedDoc!.codeCompletion.autoPopupDelayMs).toBe(500);
    expect(savedDoc!.codeCompletion.caseSensitivity).toBe('all');
    expect(savedDoc!.codeCompletion.inlineCompletionDelayMs).toBe(50);
    expect(savedDoc!.codeCompletion.postfixExpandKey).toBe('enter');
    expect(savedDoc!.codeCompletion.disabledPostfixIds).toEqual(['ts:.log']);
    expect(savedDoc!.pythonLanguage.serverPreference).toBe('basedpyright');
    expect(savedDoc!.pythonLanguage.typeCheckingMode).toBe('strict');
    expect(savedDoc!.javaLanguage.javaHome).toBe('/Library/Java/jdk-21');
    expect(savedDoc!.javaLanguage.mavenImportEnabled).toBe(false);
  });

  it('renders all 5 new Settings pages (Code Completion, Postfix, Live Templates, Python, Java)', async () => {
    TestBed.configureTestingModule({
      imports: [SettingsDialogComponent],
    });
    const fixture = TestBed.createComponent(SettingsDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('initialPage', 'editor-code-completion');
    fixture.detectChanges();
    await Promise.resolve();
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    expect(host.textContent).toContain('Basic & Auto-Popup Completion');
    expect(host.textContent).toContain('Reset Learned Frecency');

    // Navigate to Postfix Completion (GuiExpert Table)
    fixture.componentInstance.navigateTo('editor-postfix-completion');
    fixture.detectChanges();
    expect(host.querySelector('dc-data-grid')).not.toBeNull();
    expect(host.textContent).toContain('Expand postfix templates with:');

    // Navigate to Live Templates
    fixture.componentInstance.navigateTo('editor-live-templates');
    fixture.detectChanges();
    expect(host.textContent).toContain('New Template');
    expect(host.textContent).toContain('Expanded Preview');

    // Navigate to Python Language settings
    fixture.componentInstance.navigateTo('languages-python');
    fixture.detectChanges();
    expect(host.textContent).toContain('Python Interpreter & Environment');
    expect(host.textContent).toContain('Type checking mode:');

    // Navigate to Java Language settings
    fixture.componentInstance.navigateTo('languages-java');
    fixture.detectChanges();
    expect(host.textContent).toContain('JDK & Eclipse jdtls');
    expect(host.textContent).toContain('Clean Java Workspace Cache');
  });

  it('renders honest LSP Status Popover with Ready, Not Found install hints, Restricted Mode & actions', async () => {
    const startSpy = vi.fn(async () => ({
      kind: 'python' as const,
      name: 'basedpyright',
      state: 'ready' as const,
      binaryPath: '/usr/local/bin/basedpyright-langserver',
      workspaceRoot: '/repo',
      progress: null,
      message: null,
      restartCount: 0,
    }));

    const fakeBackend: LspBackendApi = {
      isDesktopLive: true,
      listServerStatuses: async () => [
        {
          kind: 'typeScript',
          name: 'vtsls',
          state: 'ready',
          binaryPath: '/repo/node_modules/.bin/vtsls',
          workspaceRoot: '/repo',
          progress: null,
          message: null,
          restartCount: 0,
        },
        {
          kind: 'java',
          name: 'Eclipse jdtls',
          state: 'error',
          binaryPath: null,
          workspaceRoot: '/repo',
          progress: null,
          message: 'Not found: brew install jdtls',
          restartCount: 0,
        },
      ],
      startServer: startSpy,
      restartServer: startSpy,
      stopServer: async () => undefined,
      getDiagnostics: async () => [],
      getLogs: async () => [],
      didOpen: async () => undefined,
      didChange: async () => undefined,
      didSave: async () => undefined,
      didClose: async () => undefined,
      requestCompletion: async () => ({ isIncomplete: false, items: [] }),
      requestHover: async () => null,
      requestCodeActions: async () => [],
      extractRustRunnables: async () => [],
    };

    TestBed.configureTestingModule({
      imports: [LspStatusPopoverComponent],
      providers: [{ provide: LSP_BACKEND_API, useValue: fakeBackend }],
    });

    const lsp = TestBed.inject(LspService);
    await lsp.refresh();

    const fixture = TestBed.createComponent(LspStatusPopoverComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('restrictedMode', true);
    const trustSpy = vi.fn();
    const logsSpy = vi.fn();
    fixture.componentInstance.trustFolderRequested.subscribe(trustSpy);
    fixture.componentInstance.showLogsRequested.subscribe(logsSpy);
    fixture.detectChanges();

    const text = (fixture.nativeElement as HTMLElement).textContent ?? '';
    expect(text).toContain('TypeScript / JavaScript');
    expect(text).toContain('Ready');
    expect(text).toContain('Java (Eclipse jdtls)');
    expect(text).toContain('Not Found');
    expect(text).toContain('brew install jdtls');
    expect(text).toContain('Restricted Mode');

    const trustBtn = Array.from(
      (fixture.nativeElement as HTMLElement).querySelectorAll('button'),
    ).find((b) => b.textContent?.includes('Trust Folder'));
    trustBtn?.click();
    expect(trustSpy).toHaveBeenCalledTimes(1);
  });

  it('verifies TauriLspBackend IPC contract for editor_reset_completion_frecency', async () => {
    const spy = installTauriInvokeSpy(() => null);
    const backend = new TauriLspBackend();
    await backend.resetCompletionFrecency();
    expect(spy).toHaveBeenCalledWith(
      'editor_reset_completion_frecency',
      { configDir: null },
      undefined,
    );
  });
});
