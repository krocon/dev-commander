import { TestBed } from '@angular/core/testing';
import {
  LSP_BACKEND_API,
  LspBackendApi,
  LspCompletionItem,
  LspEvent,
  LspServerStatus,
  LspService,
  LspWorkspaceEdit,
  fileUriToPath,
  pathToFileUri,
} from '@dev-commander/ide-workbench';
import {
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  InMemoryEditorBackend,
  SuperEditorComponent,
  buildPostfixCompletionItems,
} from '@dev-commander/super-editor';
import { LspEditorIntelligenceProvider } from './core/backend/lsp-intelligence.provider';

class MockLiveLspBackend implements LspBackendApi {
  readonly isDesktopLive = true;
  eventHandler: ((ev: LspEvent) => void) | null = null;
  statuses: LspServerStatus[] = [
    {
      kind: 'typeScript',
      name: 'TypeScript Language Server',
      state: 'ready',
      binaryPath: '/usr/local/bin/typescript-language-server',
      workspaceRoot: '/workspace/demo',
      progress: null,
      message: 'Ready',
      restartCount: 0,
    },
    {
      kind: 'rustAnalyzer',
      name: 'rust-analyzer',
      state: 'indexing',
      binaryPath: '/usr/local/bin/rust-analyzer',
      workspaceRoot: '/workspace/demo',
      progress: {
        token: 'rustAnalyzer/Roots Scanned',
        title: 'Indexing',
        message: 'crates',
        percentage: 42,
        done: false,
      },
      message: 'Indexing workspace',
      restartCount: 0,
    },
  ];
  appliedEdits: LspWorkspaceEdit[] = [];

  async listServerStatuses(): Promise<LspServerStatus[]> {
    return this.statuses;
  }

  async restartServer(kind: LspServerStatus['kind']): Promise<LspServerStatus> {
    const found = this.statuses.find((s) => s.kind === kind);
    return (
      found ?? {
        kind,
        name: kind,
        state: 'ready',
        binaryPath: null,
        workspaceRoot: '/workspace/demo',
        progress: null,
        message: null,
        restartCount: 1,
      }
    );
  }

  async getDiagnostics() {
    return [];
  }

  async requestCodeActions() {
    return [];
  }

  async extractRustRunnables() {
    return [];
  }

  async subscribeEvents(onEvent: (event: LspEvent) => void): Promise<void> {
    this.eventHandler = onEvent;
  }

  async requestCompletion(): Promise<readonly LspCompletionItem[]> {
    return [
      {
        label: 'calculateTotal',
        kind: 'function',
        detail: '(items: Item[]) => number',
        documentation: 'Sums item prices',
        insertText: 'calculateTotal($1)',
        insertTextFormat: 2,
        additionalTextEdits: [],
      },
    ];
  }

  async requestHover() {
    return {
      contents: '```ts\nconst answer: number\n```\nThe ultimate answer.',
      range: { start: { line: 0, character: 6 }, end: { line: 0, character: 12 } },
    };
  }

  async requestRename(_uri: string, _pos: { line: number; character: number }, newName: string) {
    return {
      changes: {
        'file:///workspace/demo/src/app.ts': [
          {
            range: { start: { line: 0, character: 6 }, end: { line: 0, character: 11 } },
            newText: newName,
          },
        ],
        'file:///workspace/demo/src/other.ts': [
          {
            range: { start: { line: 2, character: 10 }, end: { line: 2, character: 15 } },
            newText: newName,
          },
        ],
      },
    };
  }

  async requestFormatting() {
    return [
      {
        range: { start: { line: 0, character: 0 }, end: { line: 0, character: 15 } },
        newText: 'const x = 1;',
      },
    ];
  }

  async applyWorkspaceEdit(edit: LspWorkspaceEdit): Promise<string[]> {
    this.appliedEdits.push(edit);
    return Object.keys(edit.changes).map((u) => fileUriToPath(u));
  }
}

describe('Prompt 051: Tree-sitter, Live LSP & Super-Editor Intelligence', () => {
  it('encodes and decodes RFC-3986 file URIs symmetrically for spaces and hash characters', () => {
    const unixPath = '/Users/dev/my project/app#1.ts';
    const uri = pathToFileUri(unixPath);
    expect(uri).toBe('file:///Users/dev/my%20project/app%231.ts');
    expect(fileUriToPath(uri)).toBe(unixPath);
  });

  it('builds postfix completions that replace the full expression before the dot', () => {
    const items = buildPostfixCompletionItems('  user.name.lo', 'typeScript');
    const logItem = items.find((i) => i.label === '.log');
    expect(logItem).toBeDefined();
    expect(logItem?.insertText).toBe('console.log(user.name)');
    // "  " is 2 leading spaces -> expression starts at 1-based column 3
    expect(logItem?.replaceStartCol).toBe(3);

    const rustItems = buildPostfixCompletionItems('  result.ok', 'rust');
    const okItem = rustItems.find((i) => i.label === '.ok');
    expect(okItem?.insertText).toBe('Ok(result)');
    expect(okItem?.replaceStartCol).toBe(3);
  });

  it('streams live LSP events into LspService signals and formats status bar summary', async () => {
    const mockBackend = new MockLiveLspBackend();
    TestBed.configureTestingModule({
      providers: [{ provide: LSP_BACKEND_API, useValue: mockBackend }],
    });
    const lsp = TestBed.inject(LspService);
    lsp.setWorkspaceRoot('/workspace/demo');
    await lsp.initialize();

    expect(lsp.isDesktopLive()).toBe(true);
    // Indexing server takes precedence in status bar summary
    expect(lsp.statusBarSummary().label).toBe('Rust: Indexing 42%');

    // Emit progress done + diagnostics over live event stream
    mockBackend.eventHandler?.({
      type: 'progress',
      kind: 'rustAnalyzer',
      progress: {
        token: 'rustAnalyzer/Roots Scanned',
        title: 'Indexing',
        percentage: 100,
        done: true,
      },
    });
    mockBackend.eventHandler?.({
      type: 'statusChanged',
      status: {
        kind: 'rustAnalyzer',
        name: 'rust-analyzer',
        state: 'ready',
        binaryPath: '/usr/local/bin/rust-analyzer',
        workspaceRoot: '/workspace/demo',
        progress: null,
        message: 'Ready',
        restartCount: 0,
      },
    });
    mockBackend.eventHandler?.({
      type: 'diagnostics',
      kind: 'typeScript',
      uri: 'file:///workspace/demo/src/app.ts',
      diagnostics: [
        {
          uri: 'file:///workspace/demo/src/app.ts',
          range: { start: { line: 1, character: 0 }, end: { line: 1, character: 5 } },
          severity: 'error',
          code: 'TS2322',
          source: 'ts',
          message: 'Type string is not assignable to number',
          tags: [],
        },
      ],
    });

    expect(lsp.statusBarSummary().label).toBe('TS/Rust: Ready');
    expect(lsp.diagnostics().length).toBe(1);
    expect(lsp.diagnostics()[0]?.code).toBe('TS2322');
  });

  it('wires LspEditorIntelligenceProvider to merge live completions with postfix templates', async () => {
    const mockBackend = new MockLiveLspBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: LSP_BACKEND_API, useValue: mockBackend },
        LspEditorIntelligenceProvider,
      ],
    });
    const lsp = TestBed.inject(LspService);
    await lsp.initialize();
    const provider = TestBed.inject(LspEditorIntelligenceProvider);

    const completions = await provider.provideCompletions(
      'user.log',
      'typeScript',
      { line: 1, column: 9 },
      'user.log',
      '/workspace/demo/src/app.ts',
    );
    expect(
      completions.some((c) => c.label === '.log' && c.insertText === 'console.log(user)'),
    ).toBe(true);
    expect(completions.some((c) => c.label === 'calculateTotal')).toBe(true);

    const hover = await provider.provideHover(
      'const answer = 42;',
      'typeScript',
      { line: 1, column: 8 },
      '/workspace/demo/src/app.ts',
    );
    expect(hover?.documentation).toContain('The ultimate answer.');
  });

  it('executes postfix acceptance, extract-const, organize-imports, format, AI action, and cross-file LSP rename in SuperEditorComponent', async () => {
    const mockBackend = new MockLiveLspBackend();
    const editorBackend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: LSP_BACKEND_API, useValue: mockBackend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useClass: LspEditorIntelligenceProvider },
      ],
    });

    const lsp = TestBed.inject(LspService);
    await lsp.initialize();

    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    const emittedWorkspaceEdits: unknown[] = [];
    const emittedAiActions: unknown[] = [];
    comp.workspaceEditRequested.subscribe((e) => emittedWorkspaceEdits.push(e));
    comp.aiCodeActionRequested.subscribe((a) => emittedAiActions.push(a));

    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'app.ts',
        path: '/workspace/demo/src/app.ts',
        language: 'typeScript',
        text: 'import { z } from "z";\nimport { a } from "a";\n\nconst value = 42;\nuser.log\n',
      },
    ]);
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 25));
    fixture.detectChanges();

    // 1. Organize Imports action genuinely sorts imports
    await comp.applyCodeAction({
      id: 'source.organize-imports',
      title: 'Organize Imports',
      category: 'source',
    });
    const afterImports = await comp.getActiveBufferText();
    expect(afterImports.indexOf('from "a"')).toBeLessThan(afterImports.indexOf('from "z"'));

    // 2. Postfix completion acceptance replaces "user.log" with "console.log(user)" cleanly (NOT "user..log")
    const bufId = comp.activeBufferId()!;
    const frameAtPostfix = await editorBackend.setCaret(bufId, { line: 5, column: 9 });
    comp.primaryFrame.set(frameAtPostfix);
    await comp.acceptCompletion({
      label: '.log',
      kind: 'snippet',
      insertText: 'console.log(user)',
      replaceStartCol: 1,
    });
    const afterPostfix = await comp.getActiveBufferText();
    expect(afterPostfix).toContain('console.log(user)');
    expect(afterPostfix).not.toContain('user..log');

    // 3. Extract Constant action genuinely rewrites the expression
    const frameAtLine5 = await editorBackend.setCaret(bufId, { line: 5, column: 1 });
    comp.primaryFrame.set(frameAtLine5);
    await comp.applyCodeAction({
      id: 'refactor.extract-const',
      title: 'Extract to constant',
      category: 'refactor',
    });
    const afterExtract = await comp.getActiveBufferText();
    expect(afterExtract).toContain('const extractedValue = console.log(user);');

    // 4. AI code action emits real aiCodeActionRequested event
    await comp.applyCodeAction({
      id: 'ai.explain-or-fix',
      title: 'Explain / Fix with AI',
      category: 'ai',
    });
    expect(emittedAiActions.length).toBe(1);

    // 5. Inline rename delegates to LSP and emits cross-file edits via workspaceEditRequested
    const frameAtRename = await editorBackend.setCaret(bufId, { line: 1, column: 7 });
    comp.primaryFrame.set(frameAtRename);
    comp.inlineRenameDraft.set('renamedSymbol');
    await comp.commitInlineRename();
    expect(emittedWorkspaceEdits.length).toBe(1);
    const wsPayload = emittedWorkspaceEdits[0] as { changes: Record<string, unknown[]> };
    expect(Object.keys(wsPayload.changes)).toContain('/workspace/demo/src/other.ts');
  });

  it('flushes pending debounced didChange strictly before requesting LSP completions and discards stale responses', async () => {
    const callOrder: string[] = [];
    const deferred: {
      resolve: ((val: { isIncomplete: boolean; items: LspCompletionItem[] }) => void) | null;
      entered: (() => void) | null;
    } = { resolve: null, entered: null };
    const firstEntered = new Promise<void>((resolve) => {
      deferred.entered = resolve;
    });
    let completionCallIndex = 0;

    const trackingBackend: LspBackendApi = {
      isDesktopLive: true,
      listServerStatuses: async () => [],
      restartServer: async () => ({
        kind: 'typeScript',
        name: 'vtsls',
        state: 'ready',
        restartCount: 0,
      }),
      getDiagnostics: async () => [],
      extractRustRunnables: async () => [],
      didChange: async (_uri, _version, text) => {
        callOrder.push(`didChange:${text}`);
      },
      getServerCapabilities: async () => ({
        completionTriggerCharacters: ['.', '@'],
        completionCommitCharacters: ['('],
        completionResolveProvider: true,
        signatureHelpTriggerCharacters: ['('],
        signatureHelpRetriggerCharacters: [','],
        incrementalSync: true,
      }),
      requestCompletion: async (_uri, _pos, context) => {
        completionCallIndex += 1;
        callOrder.push(
          `completion#${completionCallIndex}:kind=${context?.triggerKind ?? 0}:char=${context?.triggerCharacter ?? ''}`,
        );
        if (completionCallIndex === 1) {
          deferred.entered?.();
          return new Promise((resolve) => {
            deferred.resolve = resolve;
          });
        }
        return {
          isIncomplete: false,
          items: [
            {
              label: 'freshItem',
              kind: 'method',
              additionalTextEdits: [],
            },
          ],
        };
      },
      requestHover: async () => null,
      requestCodeActions: async () => [],
    };

    TestBed.configureTestingModule({
      providers: [
        { provide: LSP_BACKEND_API, useValue: trackingBackend },
        LspEditorIntelligenceProvider,
      ],
    });
    const lsp = TestBed.inject(LspService);
    const provider = TestBed.inject(LspEditorIntelligenceProvider);

    let debounceFired = false;
    const pendingTimer = setTimeout(() => {
      debounceFired = true;
    }, 250);
    let flushed = false;
    lsp.registerDocumentSyncFlusher(async (filePath) => {
      if (!flushed) {
        clearTimeout(pendingTimer);
        flushed = true;
        await lsp.didChangeDocument(filePath, 'user.');
      }
    });

    const firstPromise = provider.provideCompletions(
      'user.',
      'typeScript',
      { line: 1, column: 6 },
      'user.',
      '/workspace/demo/src/app.ts',
    );
    await firstEntered;

    const secondItems = await provider.provideCompletions(
      'user.n',
      'typeScript',
      { line: 1, column: 7 },
      'user.n',
      '/workspace/demo/src/app.ts',
    );

    deferred.resolve?.({
      isIncomplete: false,
      items: [{ label: 'staleItem', kind: 'method', additionalTextEdits: [] }],
    });
    const firstItems = await firstPromise;

    expect(debounceFired).toBe(false);
    expect(callOrder[0]).toBe('didChange:user.');
    expect(callOrder[1]).toBe('completion#1:kind=2:char=.');
    expect(firstItems).toEqual([]);
    expect(secondItems.some((i) => i.label === 'freshItem')).toBe(true);
    lsp.registerDocumentSyncFlusher(null);
  });
});
