import { TestBed } from '@angular/core/testing';
import {
  LSP_BACKEND_API,
  LspBackendApi,
  LspEvent,
  LspService,
  LspStatusPopoverComponent,
  LspWorkspaceEdit,
  WorkspaceEditPreviewModalComponent,
  diagnosticKey,
  fileUriToPath,
  parseFileLinkTarget,
} from '@dev-commander/ide-workbench/lsp';
import { ProductivityService } from '@dev-commander/ide-workbench/productivity';
import { QuickNavComponent } from '@dev-commander/ide-workbench/search';
import {
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  InMemoryEditorBackend,
  SuperEditorComponent,
  ViewportFrame,
  buildRenderedLines,
} from '@dev-commander/super-editor';
import { LspEditorIntelligenceProvider } from './core/backend/lsp-intelligence.provider';

function createBaseLspBackend(overrides: Partial<LspBackendApi> = {}): LspBackendApi {
  return {
    isDesktopLive: true,
    listServerStatuses: async () => [],
    restartServer: async (kind) => ({
      kind,
      name: kind,
      state: 'ready',
      positionEncoding: 'utf-8',
      restartCount: 0,
    }),
    getDiagnostics: async () => [],
    requestCompletion: async () => ({ isIncomplete: false, items: [] }),
    requestHover: async () => null,
    requestCodeActions: async () => [],
    extractRustRunnables: async () => [],
    ...overrides,
  };
}

describe('Prompt 018: LSP Correctness, Multi-Server, Semantic Frames & Full 3.17 UI', () => {
  it('isolates multi-server diagnostics on the same file, tracks multi-root instances, and keeps indexing until all concurrent progress tokens complete', async () => {
    const events: { emit: ((ev: LspEvent) => void) | null } = { emit: null };
    const backend = createBaseLspBackend({
      subscribeEvents: async (cb) => {
        events.emit = cb;
      },
      listServerStatuses: async () => [
        {
          kind: 'typeScript',
          name: 'vtsls (pkg-a)',
          state: 'ready',
          workspaceRoot: '/repo/pkg-a',
          positionEncoding: 'utf-8',
          restartCount: 0,
        },
        {
          kind: 'typeScript',
          name: 'vtsls (pkg-b)',
          state: 'ready',
          workspaceRoot: '/repo/pkg-b',
          positionEncoding: 'utf-16',
          restartCount: 0,
        },
      ],
    });

    TestBed.configureTestingModule({
      providers: [{ provide: LSP_BACKEND_API, useValue: backend }],
    });
    const lsp = TestBed.inject(LspService);
    await lsp.initialize();

    expect(lsp.servers().length).toBe(2);

    // Emit statusChanged for pkg-b -> pkg-a stays intact (multi-root keyed by kind + workspaceRoot)
    events.emit?.({
      type: 'statusChanged',
      status: {
        kind: 'typeScript',
        name: 'vtsls (pkg-b)',
        state: 'ready',
        workspaceRoot: '/repo/pkg-b',
        positionEncoding: 'utf-8',
        message: 'Updated',
        restartCount: 1,
      },
    });
    expect(lsp.servers().length).toBe(2);
    expect(lsp.servers().find((s) => s.workspaceRoot === '/repo/pkg-b')?.restartCount).toBe(1);

    // Multi-server diagnostics on same file: typeScript + eslint
    const sharedUri = 'file:///repo/pkg-a/src/app.ts';
    events.emit?.({
      type: 'diagnostics',
      kind: 'typeScript',
      uri: sharedUri,
      diagnostics: [
        {
          uri: sharedUri,
          range: { start: { line: 3, column: 11 }, end: { line: 3, column: 20 } },
          severity: 'error',
          code: 'TS2345',
          source: 'ts',
          message: 'Type mismatch',
          tags: [],
        },
      ],
    });
    events.emit?.({
      type: 'diagnostics',
      kind: 'eslint',
      uri: sharedUri,
      diagnostics: [
        {
          uri: sharedUri,
          range: { start: { line: 3, column: 11 }, end: { line: 3, column: 20 } },
          severity: 'warning',
          code: 'no-console',
          source: 'eslint',
          message: 'Unexpected console statement',
          tags: [],
        },
      ],
    });
    expect(lsp.diagnostics().length).toBe(2);
    expect(diagnosticKey(lsp.diagnostics()[0]!)).not.toBe(diagnosticKey(lsp.diagnostics()[1]!));

    // Clearing typeScript diagnostics MUST NOT wipe eslint diagnostics on the same file
    events.emit?.({
      type: 'diagnostics',
      kind: 'typeScript',
      uri: sharedUri,
      diagnostics: [],
    });
    expect(lsp.diagnostics().length).toBe(1);
    expect(lsp.diagnostics()[0]?.serverKind).toBe('eslint');

    // Concurrent multi-token $/progress: server stays indexing until BOTH tokens finish
    events.emit?.({
      type: 'progress',
      kind: 'typeScript',
      progress: { token: 't1', title: 'Indexing', percentage: 30, done: false },
    });
    events.emit?.({
      type: 'progress',
      kind: 'typeScript',
      progress: { token: 't2', title: 'Checking', percentage: 60, done: false },
    });
    expect(lsp.statusBarSummary().tone).toBe('indexing');
    events.emit?.({
      type: 'progress',
      kind: 'typeScript',
      progress: { token: 't1', title: 'Indexing', percentage: 100, done: true },
    });
    expect(lsp.statusBarSummary().tone).toBe('indexing');
    events.emit?.({
      type: 'progress',
      kind: 'typeScript',
      progress: { token: 't2', title: 'Checking', percentage: 100, done: true },
    });
    expect(lsp.statusBarSummary().tone).toBe('ready');
  });

  it('renders semantic token FrameSpans, modifiers, document highlights, linked ranges, and links cleanly on Emoji lines', () => {
    const lineText = 'const 🚀 = oldFn(param);';
    const frame: ViewportFrame = {
      totalLines: 1,
      firstLine: 1,
      firstCol: 0,
      lineEnding: 'lf',
      encoding: 'utf8',
      dirty: false,
      language: 'typeScript',
      indentStyle: { useTabs: false, size: 2 },
      caret: { line: 1, column: 1 },
      carets: [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }],
      lines: [{ lineNumber: 1, text: lineText, displayWidth: Array.from(lineText).length }],
      spans: [
        [
          { startCol: 0, endCol: 5, tokenKind: 'keyword' },
          {
            startCol: 10,
            endCol: 15,
            tokenKind: 'function',
            semanticType: 'function',
            semanticModifiers: ['deprecated', 'readonly'],
          },
          {
            startCol: 16,
            endCol: 21,
            tokenKind: 'plain',
            semanticType: 'parameter',
            semanticModifiers: [],
          },
        ],
      ],
      decorations: [],
      colors: [],
    };

    const rendered = buildRenderedLines(frame, {
      lineNumberMode: 'absolute',
      bracketColorization: false,
      foldRanges: [],
      collapsedStarts: new Set(),
      gitHunks: [],
      breakpoints: [],
      coverageLines: [],
      blameAnnotations: [],
      inlineDebugValues: [],
      inlineDiagnostics: [],
      remotePresences: [],
      documentHighlights: [
        { start: { line: 1, column: 11 }, end: { line: 1, column: 16 }, kind: 'write' },
      ],
      linkedEditingRanges: [{ start: { line: 1, column: 17 }, end: { line: 1, column: 22 } }],
      documentLinks: [
        {
          start: { line: 1, column: 7 },
          end: { line: 1, column: 8 },
          target: 'https://example.test/rocket',
          tooltip: 'Rocket link',
        },
      ],
      activeDebugLine: null,
      codeLenses: [],
      inlayHints: [],
      showInlayHints: false,
      showCodeLens: false,
      showInlineBlame: false,
      showWhitespace: false,
      wordWrap: false,
      wrapCols: 120,
      charWidthPx: 8,
      lineHeightPx: 20,
    });

    const segs = rendered[0]?.segments ?? [];
    const fnSeg = segs.find((s) => s.text === 'oldFn');
    expect(fnSeg?.tokenClass).toBe('syn-sem-function syn-mod-deprecated syn-mod-readonly');
    expect(fnSeg?.decoClass).toContain('se-doc-hl-write');

    const paramSeg = segs.find((s) => s.text === 'param');
    expect(paramSeg?.tokenClass).toBe('syn-sem-parameter');
    expect(paramSeg?.decoClass).toContain('se-linked-edit');

    const emojiLinkSeg = segs.find((s) => s.text === '🚀');
    expect(emojiLinkSeg?.decoClass).toContain('se-doc-link');
    expect(emojiLinkSeg?.tooltip).toBe('Rocket link');
  });

  it('previews server-initiated workspace/applyEdit (Create/Rename/Delete) in native dialog modal without silent auto-apply', async () => {
    const events: { emit: ((ev: LspEvent) => void) | null } = { emit: null };
    const applySpy = vi.fn().mockResolvedValue([]);
    const respondSpy = vi.fn().mockResolvedValue(['/repo/src/created.ts']);

    const backend = createBaseLspBackend({
      subscribeEvents: async (cb) => {
        events.emit = cb;
      },
      applyWorkspaceEdit: applySpy,
      respondApplyEdit: respondSpy,
      previewWorkspaceEdit: async (edit, label) => ({
        label: label ?? 'Refactor Files',
        fileEdits: [
          {
            uri: 'file:///repo/src/a.ts',
            path: '/repo/src/a.ts',
            editCount: 1,
            beforeSnippet: 'const oldVal = 1;',
            afterSnippet: 'const newVal = 1;',
          },
        ],
        resourceOperations: [
          {
            kind: 'createFile',
            path: '/repo/src/created.ts',
            targetPath: null,
            detail: 'Create file',
          },
          {
            kind: 'renameFile',
            path: '/repo/src/old.ts',
            targetPath: '/repo/src/renamed.ts',
            detail: 'Rename',
          },
          { kind: 'deleteFile', path: '/repo/src/obsolete.ts', targetPath: null, detail: 'Delete' },
        ],
        warnings: ['Review deletion before applying.'],
      }),
    });

    TestBed.configureTestingModule({
      imports: [WorkspaceEditPreviewModalComponent],
      providers: [{ provide: LSP_BACKEND_API, useValue: backend }],
    });

    const lsp = TestBed.inject(LspService);
    await lsp.initialize();

    const fixture = TestBed.createComponent(WorkspaceEditPreviewModalComponent);
    fixture.detectChanges();

    const serverEdit: LspWorkspaceEdit = {
      changes: {
        'file:///repo/src/a.ts': [
          {
            range: { start: { line: 1, column: 7 }, end: { line: 1, column: 13 } },
            newText: 'newVal',
          },
        ],
      },
      resourceOperations: [
        {
          kind: 'createFile',
          uri: 'file:///repo/src/created.ts',
          overwrite: false,
          ignoreIfExists: false,
        },
        {
          kind: 'renameFile',
          oldUri: 'file:///repo/src/old.ts',
          newUri: 'file:///repo/src/renamed.ts',
          overwrite: false,
          ignoreIfExists: false,
        },
        {
          kind: 'deleteFile',
          uri: 'file:///repo/src/obsolete.ts',
          recursive: false,
          ignoreIfNotExists: true,
        },
      ],
    };

    events.emit?.({
      type: 'applyEdit',
      editId: 'srv-edit-42',
      kind: 'typeScript',
      label: 'Move Symbol & Clean Up',
      edit: serverEdit,
    });
    await new Promise((r) => setTimeout(r, 15));
    fixture.detectChanges();

    // MUST NEVER auto-apply silently!
    expect(applySpy).not.toHaveBeenCalled();
    expect(lsp.pendingApplyEdit()?.editId).toBe('srv-edit-42');

    const rootEl = fixture.nativeElement as HTMLElement;
    expect(rootEl.querySelector('dialog')).not.toBeNull();
    expect(rootEl.textContent).toContain('Move Symbol & Clean Up');
    expect(rootEl.textContent).toContain('Create');
    expect(rootEl.textContent).toContain('Rename');
    expect(rootEl.textContent).toContain('Delete');
    expect(rootEl.textContent).toContain('Review deletion before applying.');
    expect(fixture.componentInstance.hasDestructiveOp()).toBe(true);

    // Approve applies through respondApplyEdit
    fixture.componentInstance.approve();
    await new Promise((r) => setTimeout(r, 15));
    expect(respondSpy).toHaveBeenCalledWith('srv-edit-42', true, serverEdit, null);
    expect(lsp.pendingApplyEdit()).toBeNull();

    // Test user cancellation replies approved=false
    events.emit?.({
      type: 'applyEdit',
      editId: 'srv-edit-43',
      kind: 'typeScript',
      label: 'Second Edit',
      edit: serverEdit,
    });
    await new Promise((r) => setTimeout(r, 15));
    fixture.componentInstance.reject();
    await new Promise((r) => setTimeout(r, 15));
    expect(respondSpy).toHaveBeenCalledWith('srv-edit-43', false, null, 'Cancelled by user');
  });

  it('wires prepareRename, typeDefinition/implementation, selectionRange expand/shrink, linked editing, hierarchy & QuickNav workspace symbols', async () => {
    const typeDefSpy = vi.fn().mockResolvedValue([
      {
        uri: 'file:///repo/src/types.ts',
        range: { start: { line: 4, column: 18 }, end: { line: 4, column: 28 } },
      },
    ]);
    const implSpy = vi.fn().mockResolvedValue([
      {
        uri: 'file:///repo/src/impl.ts',
        range: { start: { line: 8, column: 14 }, end: { line: 8, column: 24 } },
      },
    ]);

    const backend = createBaseLspBackend({
      requestTypeDefinition: typeDefSpy,
      requestImplementation: implSpy,
      requestPrepareRename: async () => ({
        range: { start: { line: 1, column: 11 }, end: { line: 1, column: 17 } },
        placeholder: 'rocketFn',
      }),
      requestSelectionRanges: async () => [
        {
          range: { start: { line: 1, column: 11 }, end: { line: 1, column: 19 } },
          parent: {
            range: { start: { line: 1, column: 1 }, end: { line: 1, column: 24 } },
            parent: null,
          },
        },
      ],
      requestLinkedEditingRange: async () => ({
        ranges: [
          { start: { line: 1, column: 2 }, end: { line: 1, column: 5 } },
          { start: { line: 1, column: 8 }, end: { line: 1, column: 11 } },
        ],
        wordPattern: null,
      }),
      requestCallHierarchy: async () => ({
        root: {
          name: 'computeScore',
          kind: 12,
          uri: 'file:///repo/src/math.ts',
          range: { start: { line: 5, column: 1 }, end: { line: 7, column: 2 } },
          selectionRange: { start: { line: 5, column: 17 }, end: { line: 5, column: 29 } },
          detail: 'src/math.ts',
        },
        incoming: [
          {
            item: {
              name: 'mainCaller',
              kind: 12,
              uri: 'file:///repo/src/app.ts',
              range: { start: { line: 2, column: 1 }, end: { line: 4, column: 2 } },
              selectionRange: { start: { line: 2, column: 10 }, end: { line: 2, column: 20 } },
              detail: 'src/app.ts',
            },
            fromRanges: [],
          },
        ],
        outgoing: [
          {
            item: {
              name: 'helperFn',
              kind: 12,
              uri: 'file:///repo/src/util.ts',
              range: { start: { line: 1, column: 1 }, end: { line: 2, column: 2 } },
              selectionRange: { start: { line: 1, column: 17 }, end: { line: 1, column: 25 } },
              detail: 'src/util.ts',
            },
            fromRanges: [],
          },
        ],
      }),
      requestTypeHierarchy: async () => ({
        root: {
          name: 'DerivedService',
          kind: 5,
          uri: 'file:///repo/src/service.ts',
          range: { start: { line: 3, column: 1 }, end: { line: 9, column: 2 } },
          selectionRange: { start: { line: 3, column: 14 }, end: { line: 3, column: 28 } },
        },
        supertypes: [
          {
            name: 'BaseService',
            kind: 5,
            uri: 'file:///repo/src/base.ts',
            range: { start: { line: 1, column: 1 }, end: { line: 2, column: 2 } },
            selectionRange: { start: { line: 1, column: 14 }, end: { line: 1, column: 25 } },
          },
        ],
        subtypes: [],
      }),
      requestWorkspaceSymbols: async () => [
        {
          name: 'RocketLauncher',
          kind: 5,
          location: {
            uri: 'file:///repo/src/rocket.ts',
            range: { start: { line: 12, column: 14 }, end: { line: 12, column: 28 } },
          },
          containerName: 'launch',
        },
      ],
    });

    const editorBackend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent, QuickNavComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: LSP_BACKEND_API, useValue: backend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useClass: LspEditorIntelligenceProvider },
      ],
    });

    const lsp = TestBed.inject(LspService);
    lsp.setWorkspaceRoot('/repo');
    await lsp.initialize();

    // 1. SuperEditor prepareRename, typeDefinition, implementation, selectionRange expand/shrink
    const editorFixture = TestBed.createComponent(SuperEditorComponent);
    const editor = editorFixture.componentInstance;
    editorFixture.componentRef.setInput('initialBuffers', [
      {
        title: 'caller.ts',
        path: '/repo/src/caller.ts',
        language: 'typeScript',
        text: 'const 🚀 = rocketFn(42);\n',
      },
    ]);
    editorFixture.detectChanges();
    await editor.ready;
    await new Promise((r) => setTimeout(r, 25));

    const bufId = editor.activeBufferId()!;
    const caretFrame = await editorBackend.setCaret(bufId, { line: 1, column: 13 });
    editor.primaryFrame.set(caretFrame);

    await editor.openPeekDefinition('typeDefinition');
    expect(typeDefSpy).toHaveBeenCalledWith('file:///repo/src/caller.ts', { line: 1, column: 13 });
    expect(editor.peekLocations()[0]?.line).toBe(4);
    expect(editor.peekLocations()[0]?.column).toBe(18);

    await editor.openPeekDefinition('implementation');
    expect(implSpy).toHaveBeenCalledWith('file:///repo/src/caller.ts', { line: 1, column: 13 });
    expect(editor.peekLocations()[0]?.filePath).toBe('/repo/src/impl.ts');

    editor.openInlineRename();
    await new Promise((r) => setTimeout(r, 20));
    expect(editor.inlineRenameOpen()).toBe(true);
    expect(editor.inlineRenameDraft()).toBe('rocketFn');

    // Expand Selection twice (walks SelectionRange -> parent) and Shrink back
    expect(await editor.expandSelection()).toBe(true);
    expect(editor.primaryFrame()?.carets[0]?.anchor).toEqual({ line: 1, column: 11 });
    expect(editor.primaryFrame()?.carets[0]?.head).toEqual({ line: 1, column: 19 });
    expect(await editor.expandSelection()).toBe(true);
    expect(editor.primaryFrame()?.carets[0]?.anchor).toEqual({ line: 1, column: 1 });
    expect(editor.primaryFrame()?.carets[0]?.head).toEqual({ line: 1, column: 24 });
    expect(await editor.shrinkSelection()).toBe(true);
    expect(editor.primaryFrame()?.carets[0]?.anchor).toEqual({ line: 1, column: 11 });
    expect(editor.primaryFrame()?.carets[0]?.head).toEqual({ line: 1, column: 19 });

    // 2. Live Linked Editing mirrors typing across both ranges atomically
    await editor.openFileAt('/repo/src/tag.html', 1, 5, '<div></div>');
    await new Promise((r) => setTimeout(r, 20));
    editor.linkedEditingRanges.set([
      { start: { line: 1, column: 2 }, end: { line: 1, column: 5 } },
      { start: { line: 1, column: 8 }, end: { line: 1, column: 11 } },
    ]);
    const tagBufId = editor.activeBufferId()!;
    editor.primaryFrame.set(await editorBackend.setCaret(tagBufId, { line: 1, column: 5 }));
    await (
      editor as unknown as {
        tryApplyLinkedEdit: (
          id: string,
          op: 'insert' | 'deleteBackward' | 'deleteForward',
          txt: string,
          viewId: 'primary',
        ) => Promise<boolean>;
      }
    ).tryApplyLinkedEdit(tagBufId, 'insert', 'x', 'primary');
    expect(await editor.getActiveBufferText()).toBe('<divx></divx>');

    // 3. Call & Type Hierarchy live LSP projection in ProductivityService
    const prod = TestBed.inject(ProductivityService);
    await prod.loadCallHierarchyAt('/repo/src/math.ts', { line: 5, column: 17 }, 'incoming');
    expect(prod.callHierarchy()[0]?.name).toBe('computeScore');
    expect(prod.callHierarchy()[0]?.children[0]?.name).toBe('mainCaller');
    await prod.loadCallHierarchyAt('/repo/src/math.ts', { line: 5, column: 17 }, 'outgoing');
    expect(prod.callHierarchy()[0]?.children[0]?.name).toBe('helperFn');

    await prod.loadTypeHierarchyAt('/repo/src/service.ts', { line: 3, column: 14 }, 'supertypes');
    expect(prod.typeHierarchy()[0]?.name).toBe('DerivedService');
    expect(prod.typeHierarchy()[0]?.children[0]?.name).toBe('BaseService');

    // 4. QuickNav Go to Symbol merges live LSP workspace/symbol results
    const navFixture = TestBed.createComponent(QuickNavComponent);
    navFixture.componentRef.setInput('open', true);
    navFixture.componentInstance.setMode('symbol');
    navFixture.componentInstance.query.set('Rocket');
    navFixture.detectChanges();
    // The browser search backend behind the symbol list is imported lazily.
    await vi.waitFor(() => {
      navFixture.detectChanges();
      expect(
        navFixture.componentInstance.rows().some((r) => r.title.includes('RocketLauncher')),
      ).toBe(true);
    });
  });

  it('uses Unicode scalar slicing after Emoji in rename & completion, rejects null prepareRename, handles resourceOp-only rename, wires declaration, and sets full inlay hint end column', async () => {
    let prepareMode: 'null' | 'rangeOnly' = 'null';
    const declSpy = vi.fn().mockResolvedValue([
      {
        uri: 'file:///repo/src/decl.d.ts',
        range: { start: { line: 2, column: 18 }, end: { line: 2, column: 26 } },
      },
    ]);
    const inlaySpy = vi.fn().mockResolvedValue([]);
    const renameSpy = vi.fn().mockResolvedValue({
      changes: {},
      resourceOperations: [
        {
          kind: 'renameFile' as const,
          oldUri: 'file:///repo/src/caller.ts',
          newUri: 'file:///repo/src/renamed.ts',
          overwrite: false,
          ignoreIfExists: false,
        },
      ],
    });

    const backend = createBaseLspBackend({
      requestDeclaration: declSpy,
      requestInlayHints: inlaySpy,
      requestPrepareRename: async () =>
        prepareMode === 'null'
          ? null
          : {
              // On "const 🚀 = rocketFn(42);", scalar cols 11..19 = "rocketFn" (UTF-16 would slice "ocketFn(")
              range: { start: { line: 1, column: 11 }, end: { line: 1, column: 19 } },
              placeholder: null,
            },
      requestRename: renameSpy,
    });

    const editorBackend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: LSP_BACKEND_API, useValue: backend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useClass: LspEditorIntelligenceProvider },
      ],
    });

    const lsp = TestBed.inject(LspService);
    lsp.setWorkspaceRoot('/repo');
    await lsp.initialize();

    const editorFixture = TestBed.createComponent(SuperEditorComponent);
    const editor = editorFixture.componentInstance;
    const emittedWorkspaceEdits: unknown[] = [];
    editor.workspaceEditRequested.subscribe((ev) => emittedWorkspaceEdits.push(ev));

    editorFixture.componentRef.setInput('initialBuffers', [
      {
        title: 'caller.ts',
        path: '/repo/src/caller.ts',
        language: 'typeScript',
        text: 'const 🚀 = rocketFn(42);\n',
      },
    ]);
    editorFixture.detectChanges();
    await editor.ready;
    await new Promise((r) => setTimeout(r, 25));

    const bufId = editor.activeBufferId()!;
    editor.primaryFrame.set(await editorBackend.setCaret(bufId, { line: 1, column: 14 }));

    // 1. Go to Declaration calls lsp_declaration
    await editor.openPeekDefinition('declaration');
    expect(declSpy).toHaveBeenCalledWith('file:///repo/src/caller.ts', { line: 1, column: 14 });
    expect(editor.peekTitle()).toBe('Peek Declaration');
    expect(editor.peekLocations()[0]?.filePath).toBe('/repo/src/decl.d.ts');

    // 2. prepareRename returning null MUST NOT open inline rename dialog and must show hint
    prepareMode = 'null';
    editor.openInlineRename();
    await new Promise((r) => setTimeout(r, 20));
    expect(editor.inlineRenameOpen()).toBe(false);
    expect(editor.readOnlyHint()).toContain('cannot be renamed');

    // 3. prepareRename returning { range } without placeholder extracts exact scalar slice after Emoji 🚀
    prepareMode = 'rangeOnly';
    editor.openInlineRename();
    await new Promise((r) => setTimeout(r, 20));
    expect(editor.inlineRenameOpen()).toBe(true);
    expect(editor.inlineRenameDraft()).toBe('rocketFn');

    // 4. commitInlineRename with resourceOperations-only edit emits workspaceEditRequested (never replaceAll!)
    editor.inlineRenameDraft.set('renamedFn');
    await editor.commitInlineRename();
    expect(renameSpy).toHaveBeenCalled();
    expect(emittedWorkspaceEdits.length).toBe(1);
    expect(await editor.getActiveBufferText()).toBe('const 🚀 = rocketFn(42);\n');

    // 5. Inlay hints requests full end-of-line column (1_000_000, not 1)
    const provider = TestBed.inject(EDITOR_INTELLIGENCE_PROVIDER);
    provider.provideInlayHints('const a = 1;\nconst b = 2;', 'typeScript', '/repo/src/caller.ts');
    await new Promise((r) => setTimeout(r, 15));
    expect(inlaySpy).toHaveBeenCalledWith('file:///repo/src/caller.ts', {
      start: { line: 1, column: 1 },
      end: { line: 2, column: 1_000_000 },
    });
  });

  it('renders every multi-root server instance + framework servers in LspStatusPopoverComponent and parses file link fragments', async () => {
    const restartSpy = vi.fn().mockResolvedValue({
      kind: 'typeScript',
      name: 'TypeScript',
      state: 'ready',
      workspaceRoot: '/repo/apps/admin',
      positionEncoding: 'utf-8',
      restartCount: 1,
    });
    const backend = createBaseLspBackend({
      restartServer: restartSpy,
      listServerStatuses: async () => [
        {
          kind: 'typeScript',
          name: 'TypeScript',
          state: 'ready',
          workspaceRoot: '/repo/apps/web',
          positionEncoding: 'utf-16',
          restartCount: 0,
        },
        {
          kind: 'typeScript',
          name: 'TypeScript',
          state: 'indexing',
          workspaceRoot: '/repo/apps/admin',
          positionEncoding: 'utf-8',
          progress: { token: 't1', title: 'Indexing', percentage: 40, done: false },
          restartCount: 0,
        },
        {
          kind: 'angular',
          name: 'Angular Language Service',
          state: 'ready',
          workspaceRoot: '/repo/apps/web',
          positionEncoding: 'utf-16',
          restartCount: 0,
        },
      ],
    });

    TestBed.configureTestingModule({
      imports: [LspStatusPopoverComponent],
      providers: [{ provide: LSP_BACKEND_API, useValue: backend }],
    });

    const lsp = TestBed.inject(LspService);
    lsp.setWorkspaceRoot('/repo');
    await lsp.initialize();

    const fixture = TestBed.createComponent(LspStatusPopoverComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();

    const rows = fixture.componentInstance.rows();
    const tsRows = rows.filter((r) => r.kind === 'typeScript');
    expect(tsRows.length).toBe(2);
    expect(tsRows.map((r) => r.label)).toEqual([
      'TypeScript / JavaScript (web)',
      'TypeScript / JavaScript (admin)',
    ]);
    expect(rows.some((r) => r.kind === 'angular' && r.badgeLabel === 'Ready')).toBe(true);

    // Clicking Restart on a specific multi-root instance forwards its workspaceRoot!
    await fixture.componentInstance.restartServer(
      tsRows[1]!.kind,
      tsRows[1]!.status?.workspaceRoot ?? undefined,
    );
    expect(restartSpy).toHaveBeenCalledWith('typeScript', '/repo/apps/admin');

    // fileUriToPath & parseFileLinkTarget strip #fragment/?query and extract target line/column
    expect(fileUriToPath('file:///repo/src/foo.ts#L12')).toBe('/repo/src/foo.ts');
    expect(fileUriToPath('file:///repo/src/foo.ts?v=2#15')).toBe('/repo/src/foo.ts');
    expect(parseFileLinkTarget('file:///repo/src/foo.ts#L12C5')).toEqual({
      path: '/repo/src/foo.ts',
      line: 12,
      column: 5,
    });
    expect(parseFileLinkTarget('file:///repo/src/foo.ts#42')).toEqual({
      path: '/repo/src/foo.ts',
      line: 42,
      column: 1,
    });
  });
});
