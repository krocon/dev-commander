import { TestBed } from '@angular/core/testing';
import {
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorCompletionItem,
  EditorIntelligenceProvider,
  InMemoryEditorBackend,
  SuperEditorComponent,
  analyzeExpectedTypeClient,
  enrichExpectedTypeFromSignatureHelp,
  resolveConfinedWorkspacePathsClient,
} from '@dev-commander/super-editor';
import {
  ActionCatalogService,
  KeyboardDispatcherService,
  KeymapProfileId,
} from '@dev-commander/ui-kit';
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

describe('Prompt 004: Smart Type-Matching, Complete Statement, Hippie & Path Completion', () => {
  afterEach(() => {
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });

  async function flushMicrotasks(): Promise<void> {
    for (let i = 0; i < 10; i += 1) {
      await Promise.resolve();
    }
  }

  function createEditorWithMock(
    buffers: readonly { readonly title: string; readonly path: string; readonly text: string }[],
    providerOverrides: Partial<EditorIntelligenceProvider> = {},
  ) {
    const backend = new InMemoryEditorBackend();
    const mockProvider: EditorIntelligenceProvider = {
      provideCompletions: async () => [],
      provideHover: async () => null,
      provideSignatureHelp: async () => null,
      provideCodeActions: async () => [],
      providePeekLocations: async () => [],
      provideInlayHints: () => [],
      provideCodeLenses: () => [],
      provideGhostCompletion: () => null,
      ...providerOverrides,
    };

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: backend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: mockProvider },
      ],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', buffers);
    fixture.detectChanges();
    return { fixture, comp: fixture.componentInstance, backend };
  }

  it('filters candidates by expected type on 1st Ctrl+Shift+Space, shows Smart badge, and broadens on 2nd press', async () => {
    const candidates: EditorCompletionItem[] = [
      {
        label: 'loadUser',
        kind: 'function',
        detail: '(): Promise<User>',
        insertText: 'loadUser()',
      },
      {
        label: 'currentUser',
        kind: 'variable',
        detail: 'const currentUser: User',
        insertText: 'currentUser',
      },
      {
        label: 'totalCount',
        kind: 'variable',
        detail: 'const totalCount: number',
        insertText: 'totalCount',
      },
      {
        label: 'formatTitle',
        kind: 'function',
        detail: '(): string',
        insertText: 'formatTitle()',
      },
    ];

    const src = 'const active: User = ';
    const { fixture, comp, backend } = createEditorWithMock(
      [{ title: 'users.ts', path: '/repo/src/users.ts', text: src }],
      { provideCompletions: async () => candidates },
    );
    await flushMicrotasks();
    const bufId = comp.activeBufferId()!;
    await backend.setCaret(bufId, { line: 1, column: src.length + 1 });
    comp.primaryFrame.set(await backend.getViewportFrame(bufId, 1, 40));
    fixture.detectChanges();

    // 1st Ctrl+Shift+Space: strict type-matching filter
    await comp.triggerSmartCompletions();
    await flushMicrotasks();
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(comp.completionOpen()).toBe(true);
    expect(comp.completionSmartMode()).toBe(true);
    expect(comp.completionExpectedTypeLabel()).toBe('User');
    expect(
      comp
        .completionItems()
        .map((i) => i.label)
        .sort(),
    ).toEqual(['currentUser', 'loadUser']);
    expect(comp.completionItems().every((i) => i.matchesExpectedType)).toBe(true);

    const smartBadge = fixture.nativeElement.querySelector('.ov-comp-smart-badge');
    expect(smartBadge?.textContent?.trim()).toBe('Smart');

    // 2nd Ctrl+Shift+Space: broadens to include all suggestions while keeping matches prioritized
    await comp.triggerSmartCompletions();
    await flushMicrotasks();
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(comp.completionItems()).toHaveLength(4);
    expect(comp.completionItems()[0]?.matchesExpectedType).toBe(true);
  });

  it('enriches CallArgument expected type from signatureHelp activeParameter', () => {
    const src = 'saveOrder(orderId, ';
    const rawHint = analyzeExpectedTypeClient(src, 'typeScript', {
      line: 1,
      column: src.length + 1,
    });
    expect(rawHint.contextKind).toBe('callArgument');
    expect(rawHint.argIndex).toBe(1);

    const enriched = enrichExpectedTypeFromSignatureHelp(rawHint, {
      signatures: [
        {
          label: 'saveOrder(id: string, payload: OrderPayload): Promise<void>',
          parameters: ['id: string', 'payload: OrderPayload'],
        },
      ],
      activeSignature: 0,
      activeParameter: 1,
    });
    expect(enriched.typeName).toBe('OrderPayload');
    expect(enriched.category).toBe('custom');
  });

  it('executes Complete Current Statement (Cmd/Ctrl+Shift+Enter) for TS/JS & Rust and positions caret accurately', async () => {
    // 1. TS control block: `  if (ready` -> `  if (ready) {\n    |\n  }`
    const { fixture, comp, backend } = createEditorWithMock([
      { title: 'flow.ts', path: '/repo/src/flow.ts', text: '  if (ready' },
    ]);
    await flushMicrotasks();
    const bufId = comp.activeBufferId()!;
    await backend.setCaret(bufId, { line: 1, column: 12 });
    comp.primaryFrame.set(await backend.getViewportFrame(bufId, 1, 40));
    fixture.detectChanges();

    const completedBlock = await comp.completeCurrentStatement();
    await flushMicrotasks();
    expect(completedBlock).toBe(true);
    expect(await backend.getBufferText(bufId)).toBe('  if (ready) {\n    \n  }');
    expect(comp.primaryFrame()?.caret).toEqual({ line: 2, column: 5 });

    // 2. Unclosed call: `foo(a, b` -> `foo(a, b);`
    const callBuf = await backend.createBuffer({
      title: 'call.ts',
      path: '/repo/src/call.ts',
      text: 'foo(a, b',
      language: 'typeScript',
    });
    await comp.selectBuffer(callBuf.id);
    await backend.setCaret(callBuf.id, { line: 1, column: 9 });
    comp.primaryFrame.set(await backend.getViewportFrame(callBuf.id, 1, 40));
    await comp.completeCurrentStatement();
    await flushMicrotasks();
    expect(await backend.getBufferText(callBuf.id)).toBe('foo(a, b);');
    expect(comp.primaryFrame()?.caret).toEqual({ line: 1, column: 11 });

    // 3. Rust `fn run(x: i32` with 4-space indent -> `fn run(x: i32) {\n    |\n}`
    const rsBuf = await backend.createBuffer({
      title: 'main.rs',
      path: '/repo/src/main.rs',
      text: 'fn run(x: i32',
      language: 'rust',
    });
    await backend.setIndentStyle(rsBuf.id, { useTabs: false, size: 4 });
    await comp.selectBuffer(rsBuf.id);
    await backend.setCaret(rsBuf.id, { line: 1, column: 14 });
    comp.primaryFrame.set(await backend.getViewportFrame(rsBuf.id, 1, 40));
    await comp.completeCurrentStatement();
    await flushMicrotasks();
    expect(await backend.getBufferText(rsBuf.id)).toBe('fn run(x: i32) {\n    \n}');
    expect(comp.primaryFrame()?.caret).toEqual({ line: 2, column: 5 });
  });

  it('cycles Hippie Completion forward (Alt+/) and backward (Alt+Shift+/), restores on single Undo, and resets on edit', async () => {
    const activeSrc = [
      'const orderFarAbove = 1;',
      'const orderNearAbove = 2;',
      'const current = ord',
      'const orderNearBelow = 3;',
    ].join('\n');
    const otherTabSrc = 'export function orderFromOtherTab() {}';

    const { fixture, comp, backend } = createEditorWithMock([
      { title: 'a.ts', path: '/repo/src/a.ts', text: activeSrc },
      { title: 'b.ts', path: '/repo/src/b.ts', text: otherTabSrc },
    ]);
    await flushMicrotasks();
    const bufId = comp.activeBufferId()!;
    await backend.setCaret(bufId, { line: 3, column: 20 });
    comp.primaryFrame.set(await backend.getViewportFrame(bufId, 1, 40));
    fixture.detectChanges();

    // 1st Alt+/ -> nearest above (`orderNearAbove`), without opening popup
    expect(await comp.triggerHippieCompletion(1)).toBe(true);
    expect(comp.completionOpen()).toBe(false);
    expect((await backend.getBufferText(bufId)).split('\n')[2]).toBe(
      'const current = orderNearAbove',
    );

    // 2nd Alt+/ -> nearest below (`orderNearBelow`)
    expect(await comp.triggerHippieCompletion(1)).toBe(true);
    expect((await backend.getBufferText(bufId)).split('\n')[2]).toBe(
      'const current = orderNearBelow',
    );

    // 3rd Alt+/ -> `orderFarAbove`
    expect(await comp.triggerHippieCompletion(1)).toBe(true);
    expect((await backend.getBufferText(bufId)).split('\n')[2]).toBe(
      'const current = orderFarAbove',
    );

    // 4th Alt+/ -> word from second open buffer (`orderFromOtherTab`)
    expect(await comp.triggerHippieCompletion(1)).toBe(true);
    expect((await backend.getBufferText(bufId)).split('\n')[2]).toBe(
      'const current = orderFromOtherTab',
    );

    // Alt+Shift+/ -> cycles backward to `orderFarAbove`
    expect(await comp.triggerHippieCompletion(-1)).toBe(true);
    expect((await backend.getBufferText(bufId)).split('\n')[2]).toBe(
      'const current = orderFarAbove',
    );

    // A single Undo restores the exact original prefix (`ord`)
    const undone = await backend.undo(bufId);
    comp.primaryFrame.set(undone);
    expect((await backend.getBufferText(bufId)).split('\n')[2]).toBe('const current = ord');

    // Any other edit cleanly resets the hippie session
    await (comp as unknown as { commitTextInput(text: string): Promise<void> }).commitTextInput(
      'e',
    );
    expect(comp.activeHippieSession()).toBeNull();
  });

  it('suggests confined workspace file paths, reopens popup after folder selection, and blocks path traversal', async () => {
    const workspaceRoot = '/repo';
    const workspaceFiles = [
      '/repo/src/app.ts',
      '/repo/src/utils.ts',
      '/repo/src/components/button.ts',
      '/repo/src/node_modules/pkg/index.js',
      '/repo/.git/HEAD',
      '/repo/target/debug/bin',
    ];

    // 1. Traversal `../../../../etc/passwd` strictly blocked
    const blocked = resolveConfinedWorkspacePathsClient(
      workspaceRoot,
      '/repo/src/app.ts',
      workspaceFiles,
      "import x from '../../../../etc/'",
      'typeScript',
      { line: 1, column: 32 },
    );
    expect(blocked).toHaveLength(0);

    // 2. Relative `./` suggests `components/` & `utils.ts`, filters ignored dirs
    const providerSpy = vi.fn(
      async (
        text: string,
        lang: 'typeScript',
        pos: { line: number; column: number },
        filePath?: string,
      ) =>
        resolveConfinedWorkspacePathsClient(
          workspaceRoot,
          filePath ?? '/repo/src/app.ts',
          workspaceFiles,
          text,
          lang,
          pos,
        ),
    );

    const { fixture, comp, backend } = createEditorWithMock(
      [{ title: 'app.ts', path: '/repo/src/app.ts', text: "import { x } from './'" }],
      { providePathCompletions: providerSpy },
    );
    await flushMicrotasks();
    const bufId = comp.activeBufferId()!;
    await backend.setCaret(bufId, { line: 1, column: 22 });
    comp.primaryFrame.set(await backend.getViewportFrame(bufId, 1, 40));
    fixture.detectChanges();

    await comp.triggerCompletions({ triggerKind: 2, triggerCharacter: '/' });
    await flushMicrotasks();
    fixture.detectChanges();

    const labels = comp.completionItems().map((i) => i.label);
    expect(labels).toEqual(['components/', 'app.ts', 'utils.ts']);
    expect(labels).not.toContain('node_modules/');
    expect(labels).not.toContain('.git/');
    expect(labels).not.toContain('target/');

    // 3. Accepting folder `components/` appends `/` and automatically reopens popup for next level (`button.ts`)
    const folderItem = comp.completionItems().find((i) => i.kind === 'folder')!;
    await comp.acceptCompletion(folderItem, 'insert');
    await flushMicrotasks();
    fixture.detectChanges();

    expect(await backend.getBufferText(bufId)).toBe("import { x } from './components/'");
    expect(comp.completionOpen()).toBe(true);
    expect(comp.completionItems().map((i) => i.label)).toEqual(['button.ts']);
  });

  it('registers all 4 new actions with zero keymap conflicts across all 3 presets', () => {
    localStorage.clear();
    TestBed.configureTestingModule({});
    const catalog = TestBed.inject(ActionCatalogService);
    const dispatcher = TestBed.inject(KeyboardDispatcherService);
    dispatcher.resetAllOverrides();

    const ids = new Set(catalog.actions().map((a) => a.id));
    for (const actionId of [
      'code.smartCompletion',
      'code.completeStatement',
      'code.hippieCompletion',
      'code.hippieCompletionBackward',
    ]) {
      expect(ids.has(actionId), `missing action ${actionId}`).toBe(true);
    }

    const profiles: readonly KeymapProfileId[] = ['webstorm-macos', 'webstorm-win-linux', 'vscode'];
    for (const profile of profiles) {
      dispatcher.setProfile(profile);
      expect(dispatcher.conflicts(), `expected 0 keymap conflicts for preset ${profile}`).toEqual(
        [],
      );
    }
  });

  it('verifies TauriLspBackend IPC contracts for expected_type, complete_statement, hippie_candidates, and path_completions', async () => {
    const spy = installTauriInvokeSpy((cmd) => {
      switch (cmd) {
        case 'editor_expected_type':
          return {
            typeName: 'User',
            category: 'custom',
            contextKind: 'declaration',
            isBooleanContext: false,
            isNumericContext: false,
            confidence: 0.95,
          };
        case 'editor_complete_statement':
          return {
            edits: [
              {
                start: { line: 1, column: 9 },
                end: { line: 1, column: 9 },
                newText: ');',
                utf16Columns: false,
              },
            ],
            nextCaret: { line: 1, column: 11 },
            description: 'Complete statement with semicolon',
            changed: true,
          };
        case 'editor_hippie_candidates':
          return {
            prefix: 'ord',
            replaceStart: { line: 3, column: 11 },
            replaceEnd: { line: 3, column: 14 },
            candidates: [{ word: 'orderNearAbove', lineDistance: 1, aboveCaret: true }],
          };
        case 'editor_path_completions':
          return [
            {
              label: 'utils.ts',
              insertText: 'utils',
              kind: 'file',
              detail: 'src/utils.ts',
              isDir: false,
              replaceStart: { line: 1, column: 22 },
              replaceEnd: { line: 1, column: 22 },
            },
          ];
        default:
          return null;
      }
    });

    const backend = new TauriLspBackend();

    const hint = await backend.analyzeExpectedType('const x: User = ', 'typeScript', {
      line: 1,
      column: 17,
    });
    expect(hint.typeName).toBe('User');
    expect(spy).toHaveBeenCalledWith(
      'editor_expected_type',
      { text: 'const x: User = ', language: 'typeScript', position: { line: 1, column: 17 } },
      undefined,
    );

    const stmt = await backend.completeStatement(
      'foo(a, b',
      'typeScript',
      { line: 1, column: 9 },
      { useTabs: false, size: 2 },
    );
    expect(stmt.changed).toBe(true);
    expect(stmt.nextCaret).toEqual({ line: 1, column: 11 });
    expect(spy).toHaveBeenCalledWith(
      'editor_complete_statement',
      {
        text: 'foo(a, b',
        language: 'typeScript',
        position: { line: 1, column: 9 },
        indentStyle: { useTabs: false, size: 2 },
      },
      undefined,
    );

    const hippie = await backend.hippieCandidates('const x = ord', { line: 1, column: 14 }, [], 64);
    expect(hippie.candidates[0]?.word).toBe('orderNearAbove');
    expect(spy).toHaveBeenCalledWith(
      'editor_hippie_candidates',
      {
        text: 'const x = ord',
        position: { line: 1, column: 14 },
        otherBuffers: [],
        maxCandidates: 64,
      },
      undefined,
    );

    const paths = await backend.pathCompletions(
      '/repo',
      '/repo/src/app.ts',
      "import x from './'",
      'typeScript',
      { line: 1, column: 18 },
    );
    expect(paths[0]?.insertText).toBe('utils');
    expect(spy).toHaveBeenCalledWith(
      'editor_path_completions',
      {
        workspaceRoot: '/repo',
        filePath: '/repo/src/app.ts',
        text: "import x from './'",
        language: 'typeScript',
        position: { line: 1, column: 18 },
      },
      undefined,
    );
  });
});
