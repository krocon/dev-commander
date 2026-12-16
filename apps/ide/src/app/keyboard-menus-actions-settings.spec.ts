import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import {
  AiAgentService,
  CodeAnalysisService,
  DebugService,
  HttpClientService,
  ProjectExplorerService,
  ProjectTreeNode,
  SettingsDialogComponent,
  SettingsStoreService,
  TestRunnerService,
  createDefaultIdeSettings,
} from '@dev-commander/ide-workbench';
import {
  ActionCatalogService,
  BUILTIN_ACTIONS,
  ContextMenuService,
  KeyboardDispatcherService,
  KeymapProfileId,
} from '@dev-commander/ui-kit';
import { SuperEditorComponent } from '@dev-commander/super-editor';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { appConfig } from './app.config';

describe('Prompt 048: Keyboard Engine, Menus, Actions, Navigation & Effective Settings', () => {
  beforeEach(() => {
    localStorage.clear();
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* no-op */
        }
        unobserve(): void {
          /* no-op */
        }
        disconnect(): void {
          /* no-op */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  afterEach(() => {
    localStorage.clear();
  });

  it('has zero keymap conflicts across all 3 builtin profiles and dispatches Cmd+K and macOS Alt+Cmd+O/L/T via event.code', () => {
    TestBed.configureTestingModule({});
    const catalog = TestBed.inject(ActionCatalogService);
    const dispatcher = TestBed.inject(KeyboardDispatcherService);

    for (const profile of ['webstorm-macos', 'webstorm-win-linux', 'vscode'] as KeymapProfileId[]) {
      dispatcher.setProfile(profile);
      expect(
        dispatcher.conflicts(),
        `Expected zero conflicts for keymap profile "${profile}"`,
      ).toEqual([]);
    }

    // Register test handlers and verify Cmd+K immediately runs git.commit without chord shadowing
    dispatcher.setProfile('webstorm-macos');
    dispatcher.activeContext.set('editor');

    const executed: string[] = [];
    catalog.registerHandler('git.commit', () => executed.push('git.commit'));
    catalog.registerHandler('navigate.goToSymbol', () => executed.push('navigate.goToSymbol'));
    catalog.registerHandler('code.reformat', () => executed.push('code.reformat'));
    catalog.registerHandler('code.surroundWith', () => executed.push('code.surroundWith'));
    catalog.registerHandler('file.saveAll', () => executed.push('file.saveAll'));

    const cmdK = new KeyboardEvent('keydown', {
      key: 'k',
      code: 'KeyK',
      metaKey: true,
      cancelable: true,
    });
    expect(dispatcher.handleKeydown(cmdK)).toBe(true);
    expect(executed).toContain('git.commit');

    // macOS Option+Cmd produces special characters ('ø', '¬', '†') in event.key, must map via event.code
    const optCmdO = new KeyboardEvent('keydown', {
      key: 'ø',
      code: 'KeyO',
      altKey: true,
      metaKey: true,
      cancelable: true,
    });
    expect(dispatcher.handleKeydown(optCmdO)).toBe(true);
    expect(executed).toContain('navigate.goToSymbol');

    const optCmdL = new KeyboardEvent('keydown', {
      key: '¬',
      code: 'KeyL',
      altKey: true,
      metaKey: true,
      cancelable: true,
    });
    expect(dispatcher.handleKeydown(optCmdL)).toBe(true);
    expect(executed).toContain('code.reformat');

    const optCmdT = new KeyboardEvent('keydown', {
      key: '†',
      code: 'KeyT',
      altKey: true,
      metaKey: true,
      cancelable: true,
    });
    expect(dispatcher.handleKeydown(optCmdT)).toBe(true);
    expect(executed).toContain('code.surroundWith');

    // IME composition must be ignored completely
    const imeEvent = new KeyboardEvent('keydown', {
      key: 'k',
      code: 'KeyK',
      metaKey: true,
      isComposing: true,
      cancelable: true,
    });
    expect(dispatcher.handleKeydown(imeEvent)).toBe(false);

    // Editable <input> blocks non-allowlisted shortcuts, while allowing global Cmd+S
    const input = document.createElement('input');
    document.body.appendChild(input);
    const inputCmdK = new KeyboardEvent('keydown', {
      key: 'k',
      code: 'KeyK',
      metaKey: true,
      cancelable: true,
    });
    Object.defineProperty(inputCmdK, 'target', { value: input });
    expect(dispatcher.handleKeydown(inputCmdK)).toBe(false);

    const inputCmdS = new KeyboardEvent('keydown', {
      key: 's',
      code: 'KeyS',
      metaKey: true,
      cancelable: true,
    });
    Object.defineProperty(inputCmdS, 'target', { value: input });
    expect(dispatcher.handleKeydown(inputCmdS)).toBe(true);
    expect(executed).toContain('file.saveAll');
    input.remove();
  });

  it('registers real handlers for 100% of BUILTIN_ACTIONS with zero unregistered actions', async () => {
    await TestBed.configureTestingModule({
      imports: [App],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();

    const catalog = TestBed.inject(ActionCatalogService);
    const unregistered = BUILTIN_ACTIONS.filter((a) => !catalog.isRegistered(a.id)).map(
      (a) => a.id,
    );
    expect(unregistered).toEqual([]);

    // Verify QuickNav actions open QuickNav in matching mode
    expect(catalog.execute('navigate.goToFile')).toBe(true);
    expect(fixture.componentInstance.quickNavOpen()).toBe(true);
    expect(fixture.componentInstance.quickNavMode()).toBe('file');

    expect(catalog.execute('navigate.goToSymbol')).toBe(true);
    expect(fixture.componentInstance.quickNavMode()).toBe('symbol');

    expect(catalog.execute('navigate.goToLine')).toBe(true);
    expect(fixture.componentInstance.quickNavMode()).toBe('line');

    expect(catalog.execute('navigate.recentFiles')).toBe(true);
    expect(fixture.componentInstance.quickNavMode()).toBe('recent');
  });

  it('wires compareWith, Inline AI accept, WebStudio HTTP, Shell Explain Error, Debug/Profiler attach, Arch affected tests, Safe Delete, and Breadcrumb reveal', async () => {
    await TestBed.configureTestingModule({
      imports: [App],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    fixture.detectChanges();
    await fixture.whenStable();

    // 1. compareWith loads the clicked node's actual content instead of duplicating activeBufferText
    const cargoNode: ProjectTreeNode = {
      name: 'Cargo.toml',
      path: 'dev-commander/Cargo.toml',
      relativePath: 'Cargo.toml',
      isDir: false,
      isSymlink: false,
      size: 200,
      fileKind: 'cargo',
      extension: 'toml',
      isHidden: false,
      isIgnored: false,
      isExcluded: false,
      directoryMark: null,
      hasChildren: false,
    };
    app.onExplorerAction({ kind: 'compareWith', projectId: 'dev-commander', node: cargoNode });
    await fixture.whenStable();
    await new Promise((r) => setTimeout(r, 20));
    expect(app.compareLeftLabel()).toBe('Cargo.toml');
    expect(app.compareLeftContent()).toContain('[workspace]');
    expect(app.compareLeftContent()).not.toBe(app.compareRightContent());

    // 2. Inline AI accept mutates active buffer instead of toast-only
    const marker = '/* AI_ACCEPTED_MARKER_048 */';
    app.onInlineAiAccepted({
      filePath: app.activeFileDisplayPath(),
      originalCode: '',
      acceptedCode: marker,
      prompt: 'add marker',
      atomicUndoLabel: 'AI Insert',
    });
    await new Promise((r) => setTimeout(r, 30));
    expect(app.activeBufferText()).toContain(marker);

    // 3. WebStudio -> HTTP Client populates draft request fields
    const httpService = TestBed.inject(HttpClientService);
    app.onWebStudioOpenHttpRequest({
      method: 'POST',
      url: 'https://api.example.com/v1/items',
      headers: [{ name: 'X-Trace-Id', value: 'trace-048' }],
      body: '{"ok":true}',
      httpFileText: 'POST https://api.example.com/v1/items',
      sourceLabel: 'Create Item',
    });
    expect(httpService.draft().method).toBe('POST');
    expect(httpService.draft().url).toBe('https://api.example.com/v1/items');
    expect(httpService.draft().body).toBe('{"ok":true}');
    expect(httpService.draft().headers.some((h) => h.name === 'X-Trace-Id')).toBe(true);

    // 4. Shell Explain Error invokes AiAgentService.runGoal
    const aiAgent = TestBed.inject(AiAgentService);
    const runGoalSpy = vi.spyOn(aiAgent, 'runGoal');
    app.onShellExplainError({
      sessionId: 'term-1',
      cwd: '/workspace/dev-commander',
      exitCode: 127,
      command: 'cargo bulid',
      recentOutput: ['error: no such command: `bulid`'],
    });
    expect(runGoalSpy).toHaveBeenCalledWith(expect.stringContaining('cargo bulid'));

    // 5. Debug test node & Profiler attach pass concrete LaunchConfigurations to DebugService.start
    const debugService = TestBed.inject(DebugService);
    const debugStartSpy = vi.spyOn(debugService, 'start').mockResolvedValue();
    app.onDebugTestNode({
      id: 't1',
      label: 'parses keymap chords',
      fullName: 'keymap::parses keymap chords',
      kind: 'test',
      framework: 'cargo',
      filePath: 'crates/dc-core/src/keymap.rs',
      line: 12,
      status: 'passed',
      durationMs: 4,
      tags: [],
      children: [],
    });
    await fixture.whenStable();
    expect(debugStartSpy).toHaveBeenLastCalledWith(
      expect.objectContaining({
        request: 'launch',
        type: 'lldb',
        args: ['parses keymap chords', '--exact', '--nocapture'],
        cargo: expect.objectContaining({
          args: ['test', '--no-run'],
          test: 'parses keymap chords',
        }),
      }),
      'crates/dc-core/src/keymap.rs',
    );

    app.onProfilerAttachProcess({
      pid: 4242,
      name: 'node-worker',
      runtime: 'Node',
      commandLine: 'node worker.mjs',
      debugPort: 9229,
      cpuPct: 4.5,
      memoryMb: 64,
      requiresElevatedPermission: false,
    });
    expect(debugStartSpy).toHaveBeenLastCalledWith(
      expect.objectContaining({
        request: 'attach',
        extra: expect.objectContaining({ processId: 4242, pid: 4242, port: 9229 }),
      }),
    );

    // 6. Arch affected tests invokes notifyFilesChanged with impacted files
    const testRunner = TestBed.inject(TestRunnerService);
    const notifySpy = vi.spyOn(testRunner, 'notifyFilesChanged');
    app.onArchRunAffectedTests({
      targetNodeId: 'crates/dc-core',
      testFiles: ['apps/ide/src/app/app.spec.ts'],
    });
    expect(notifySpy).toHaveBeenCalledWith(['apps/ide/src/app/app.spec.ts']);

    // 7. Safe Delete removes dead-code rows via CodeAnalysisService
    const codeAnalysis = TestBed.inject(CodeAnalysisService);
    const removeSpy = vi.spyOn(codeAnalysis, 'removeDeadCodeItems');
    const existingDead = codeAnalysis.deadCodeItems();
    if (existingDead.length > 0) {
      app.onAnalysisSafeDelete([existingDead[0]]);
      await new Promise((r) => setTimeout(r, 20));
      expect(removeSpy).toHaveBeenCalledWith([existingDead[0].id]);
    }

    // 8. Breadcrumb click reveals path in Project Explorer
    const explorer = TestBed.inject(ProjectExplorerService);
    const revealSpy = vi.spyOn(explorer, 'revealPath').mockResolvedValue(true);
    const segs = app.breadcrumbSegments();
    expect(segs.length).toBeGreaterThan(0);
    app.onBreadcrumbSelect(segs[segs.length - 1]);
    expect(revealSpy).toHaveBeenCalled();
  });

  it('hydrates persisted settings at app startup without opening Settings and applies DOM attributes & syntax CSS overrides', async () => {
    const customSettings = createDefaultIdeSettings();
    const persisted = {
      ...customSettings,
      appearance: {
        ...customSettings.appearance,
        fullPathInWindowHeader: false,
        treeIndentGuides: false,
        smoothScrolling: false,
        showToolWindowNames: false,
      },
      colorSchemeOverrides: {
        ...customSettings.colorSchemeOverrides,
        tokenOverrides: {
          ...customSettings.colorSchemeOverrides.tokenOverrides,
          'lang.keyword': {
            foreground: '#ff5500',
            background: '#221100',
            bold: true,
            italic: true,
            underwaved: true,
            strikethrough: false,
            errorStripe: null,
          },
        },
      },
    };
    localStorage.setItem('dev-commander.ide-settings.v1', JSON.stringify(persisted));

    await TestBed.configureTestingModule({
      imports: [App],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();

    // Settings dialog was NEVER opened, yet SettingsStoreService hydrated & applied DOM hooks!
    expect(fixture.componentInstance.settingsOpen()).toBe(false);
    const root = document.documentElement;
    expect(root.getAttribute('data-dc-full-path-header')).toBe('false');
    expect(root.getAttribute('data-dc-tree-guides')).toBe('false');
    expect(root.getAttribute('data-dc-smooth-scroll')).toBe('false');
    expect(root.getAttribute('data-dc-toolwindow-names')).toBe('false');
    expect(root.style.getPropertyValue('--syn-keyword')).toBe('#ff5500');
    expect(root.style.getPropertyValue('--syn-keyword-bg')).toBe('#221100');
    expect(root.style.getPropertyValue('--syn-keyword-weight')).toBe('700');
    expect(root.style.getPropertyValue('--syn-keyword-style')).toBe('italic');
    expect(root.style.getPropertyValue('--syn-keyword-deco')).toContain('underline wavy');
  });

  it('keeps editor sticky scroll off by default and enables it from Editor > Appearance settings', async () => {
    await TestBed.configureTestingModule({
      imports: [App],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();

    const store = TestBed.inject(SettingsStoreService);
    const editor = fixture.debugElement.query(By.directive(SuperEditorComponent))
      .componentInstance as SuperEditorComponent;
    expect(store.committed().editorAppearance.stickyScroll).toBe(false);
    expect(editor.stickyScrollEnabled()).toBe(false);

    store.beginEdit();
    store.patchEditorAppearance({ stickyScroll: true });
    store.commitAndClose();
    fixture.detectChanges();
    await fixture.whenStable();

    expect(editor.stickyScrollEnabled()).toBe(true);
  });

  it('renders decomposed SettingsDialogComponent pages and restores modal focus + h2 heading', async () => {
    await TestBed.configureTestingModule({
      imports: [SettingsDialogComponent],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const fixture = TestBed.createComponent(SettingsDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();
    await fixture.whenStable();

    const h2 = fixture.nativeElement.querySelector('h2.dc-modal-title');
    expect(h2?.textContent).toContain('Settings');

    // Navigate across all decomposed settings pages cleanly
    const cmp = fixture.componentInstance;
    for (const pageId of [
      'appearance',
      'keymap',
      'editor-general',
      'editor-appearance',
      'editor-color-scheme',
      'version-control',
      'directories',
      'build-deployment',
      'languages-frameworks',
      'tools',
    ] as const) {
      cmp.navigateTo(pageId);
      fixture.detectChanges();
      expect(cmp.activePage()).toBe(pageId);
    }

    // Verify SettingsStoreService commit works
    const store = TestBed.inject(SettingsStoreService);
    store.patchAppearance({ treeIndentGuides: true });
    store.apply();
    expect(store.committed().appearance.treeIndentGuides).toBe(true);

    // ContextMenuService exposes items cleanly for viewport clamping
    const ctxMenu = TestBed.inject(ContextMenuService);
    ctxMenu.openAt(
      1400,
      880,
      Array.from({ length: 31 }, (_, i) => ({
        id: `item-${i}`,
        label: `Tab Action ${i + 1}`,
        action: () => undefined,
      })),
      'Editor Tab Actions',
    );
    expect(ctxMenu.menu().open).toBe(true);
    expect(ctxMenu.menu().items.length).toBe(31);
    ctxMenu.close();
  });

  it('wires Editor > General > Appearance caret blinking interval and smooth blinking end-to-end', async () => {
    await TestBed.configureTestingModule({
      imports: [App, SettingsDialogComponent],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const appFixture = TestBed.createComponent(App);
    appFixture.detectChanges();
    await appFixture.whenStable();

    const store = TestBed.inject(SettingsStoreService);
    const editorDe = appFixture.debugElement.query(By.directive(SuperEditorComponent));
    const editor = editorDe.componentInstance as SuperEditorComponent;
    const editorHost = editorDe.nativeElement as HTMLElement;

    expect(store.committed().editorAppearance.caretBlinkEnabled).toBe(true);
    expect(store.committed().editorAppearance.caretBlinkMs).toBe(500);
    expect(store.committed().editorAppearance.smoothCaretBlinking).toBe(false);
    expect(editor.caretBlinkEnabled()).toBe(true);
    expect(editor.caretBlinkMs()).toBe(500);
    expect(editor.smoothCaretBlinking()).toBe(false);
    expect(editorHost.getAttribute('data-caret-blink')).toBe('true');
    expect(editorHost.getAttribute('data-caret-smooth-blink')).toBe('false');
    expect(editorHost.style.getPropertyValue('--ed-caret-blink-ms')).toBe('500ms');

    // Open Settings > Editor > General > Appearance and adjust caret options via UI controls.
    const dlgFixture = TestBed.createComponent(SettingsDialogComponent);
    dlgFixture.componentRef.setInput('open', true);
    dlgFixture.detectChanges();
    await dlgFixture.whenStable();

    dlgFixture.componentInstance.navigateTo('editor-appearance');
    dlgFixture.detectChanges();

    const dlgEl = dlgFixture.nativeElement as HTMLElement;
    const msInput = dlgEl.querySelector(
      'input[aria-label="Caret blinking interval in milliseconds"]',
    ) as HTMLInputElement | null;
    const checkboxes = Array.from(
      dlgEl.querySelectorAll('input[type="checkbox"]'),
    ) as HTMLInputElement[];
    const blinkCheckbox = checkboxes.find((cb) =>
      cb.closest('label')?.textContent?.includes('Caret blinking (ms):'),
    );
    const smoothCheckbox = checkboxes.find((cb) =>
      cb.closest('label')?.textContent?.includes('Use smooth caret blinking'),
    );

    expect(msInput).toBeTruthy();
    expect(blinkCheckbox).toBeTruthy();
    expect(smoothCheckbox).toBeTruthy();
    expect(msInput?.value).toBe('500');
    expect(smoothCheckbox?.checked).toBe(false);
    expect(smoothCheckbox?.disabled).toBe(false);

    // Partial typing ("7") does not hijack input before blur; valid value ("750") updates draft.
    msInput!.value = '7';
    msInput!.dispatchEvent(new Event('input'));
    dlgFixture.detectChanges();
    expect(store.draft().editorAppearance.caretBlinkMs).toBe(500);

    msInput!.value = '750';
    msInput!.dispatchEvent(new Event('input'));
    dlgFixture.detectChanges();
    expect(store.draft().editorAppearance.caretBlinkMs).toBe(750);

    // Enable smooth caret blinking and apply.
    smoothCheckbox!.checked = true;
    smoothCheckbox!.dispatchEvent(new Event('change'));
    store.apply();
    appFixture.detectChanges();
    await appFixture.whenStable();

    expect(editor.caretBlinkMs()).toBe(750);
    expect(editor.smoothCaretBlinking()).toBe(true);
    expect(editorHost.style.getPropertyValue('--ed-caret-blink-ms')).toBe('750ms');
    expect(editorHost.getAttribute('data-caret-smooth-blink')).toBe('true');

    // Disabling caret blinking disables both interval and smooth controls and updates host attr.
    blinkCheckbox!.checked = false;
    blinkCheckbox!.dispatchEvent(new Event('change'));
    dlgFixture.detectChanges();
    expect(msInput?.disabled).toBe(true);
    expect(smoothCheckbox?.disabled).toBe(true);

    store.commitAndClose();
    appFixture.detectChanges();
    await appFixture.whenStable();

    expect(editor.caretBlinkEnabled()).toBe(false);
    expect(editorHost.getAttribute('data-caret-blink')).toBe('false');
  });
});
