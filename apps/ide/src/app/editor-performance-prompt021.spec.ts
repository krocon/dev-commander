import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import {
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorCompletionListResult,
  EditorDerivedEvent,
  EditorIntelligenceProvider,
  InMemoryEditorBackend,
  SuperEditorComponent,
  ViewportFrame,
  evaluateLargeFileProfileClient,
} from '@dev-commander/super-editor';

async function flushMicrotasks(rounds = 6): Promise<void> {
  for (let i = 0; i < rounds; i += 1) {
    await Promise.resolve();
  }
}

describe('Prompt 021: Editor Performance, 1-IPC Edit Path, Coalescing, Optimistic Caret & Large-File Tiers', () => {
  it('enforces 1-IPC-per-keystroke with zero follow-up listBuffers, getBracketColors, or getBufferText calls', async () => {
    const backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'app.ts',
        path: '/workspace/app.ts',
        text: 'function demo() {\n  return 1;\n}\n',
      },
    ]);
    fixture.detectChanges();
    await fixture.componentInstance.ready;
    await flushMicrotasks();

    const listSpy = vi.spyOn(backend, 'listBuffers');
    const bracketSpy = vi.spyOn(backend, 'getBracketColors');
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');
    const insertAutoSpy = vi.spyOn(backend, 'insertWithAutoClose');
    const insertTextSpy = vi.spyOn(backend, 'insertText');

    // Type a single character via IME textarea input
    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;
    expect(textarea).toBeTruthy();
    textarea.value = 'x';
    textarea.dispatchEvent(new Event('input'));
    await flushMicrotasks(10);

    // Exactly 1 edit IPC, 0 follow-up IPCs for buffer list, brackets, or full text
    expect(insertAutoSpy.mock.calls.length + insertTextSpy.mock.calls.length).toBe(1);
    expect(listSpy).not.toHaveBeenCalled();
    expect(bracketSpy).not.toHaveBeenCalled();
    expect(fullTextSpy).not.toHaveBeenCalled();

    // Buffer summary dirty flag & matching/viewport brackets are updated in-place from the ViewportFrame
    expect(fixture.componentInstance.activeBuffer()?.dirty).toBe(true);
    expect(fixture.componentInstance.primaryBracketSpans().length).toBeGreaterThan(0);
  });

  it('coalesces rapid printable keystrokes into a single insertText IPC and preserves FIFO order before Enter', async () => {
    const backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'fast.ts', path: '/workspace/fast.ts', text: '' },
    ]);
    fixture.detectChanges();
    await fixture.componentInstance.ready;
    await flushMicrotasks();

    const insertTextSpy = vi.spyOn(backend, 'insertText');
    const insertAutoSpy = vi.spyOn(backend, 'insertWithAutoClose');

    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;

    // Dispatch 5 printable characters synchronously in the same JS turn
    for (const ch of ['h', 'e', 'l', 'l', 'o']) {
      textarea.value = ch;
      textarea.dispatchEvent(new Event('input'));
    }
    await flushMicrotasks(10);

    expect(insertTextSpy).toHaveBeenCalledTimes(1);
    expect(insertAutoSpy).not.toHaveBeenCalled();
    expect(insertTextSpy.mock.calls[0]?.[1]).toBe('hello');
    expect(await backend.getBufferText(fixture.componentInstance.activeBufferId()!)).toBe('hello');

    // Now type 'ab' and press Enter in the same tick -> strict FIFO order ('helloab\n')
    insertTextSpy.mockClear();
    for (const ch of ['a', 'b']) {
      textarea.value = ch;
      textarea.dispatchEvent(new Event('input'));
    }
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', cancelable: true }));
    await flushMicrotasks(12);

    expect(await backend.getBufferText(fixture.componentInstance.activeBufferId()!)).toBe(
      'helloab\n',
    );
  });

  it('moves caret optimistically on ArrowRight/ArrowDown before backend resolves and reconciles cleanly', async () => {
    const backend = new InMemoryEditorBackend();
    let resolveMove!: (frame: ViewportFrame) => void;
    const origMove = backend.moveCarets.bind(backend);
    vi.spyOn(backend, 'moveCarets').mockImplementation(
      (id, dir, gran, extend, viewId) =>
        new Promise<ViewportFrame>((resolve) => {
          resolveMove = resolve;
          void origMove(id, dir, gran, extend, viewId).then((f) => {
            // Keep deferred until test triggers resolution
            (resolveMove as unknown as { computed?: ViewportFrame }).computed = f;
          });
        }),
    );

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'nav.ts', path: '/workspace/nav.ts', text: 'abcdef\n123456' },
    ]);
    fixture.detectChanges();
    await fixture.componentInstance.ready;
    await flushMicrotasks();

    const comp = fixture.componentInstance;
    expect(comp.primaryFrame()?.caret).toEqual({ line: 1, column: 1 });

    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', cancelable: true }));

    // Synchronously updated BEFORE moveCarets Promise resolves!
    expect(comp.primaryFrame()?.caret).toEqual({ line: 1, column: 2 });

    await flushMicrotasks(4);
    const computed = (resolveMove as unknown as { computed?: ViewportFrame }).computed;
    expect(computed?.caret).toEqual({ line: 1, column: 2 });
    resolveMove(computed!);
    await flushMicrotasks(6);
    expect(comp.primaryFrame()?.caret).toEqual({ line: 1, column: 2 });
  });

  it('applies incremental derived push events (folds, minimap, async Tree-sitter highlights) and ignores stale revisions', async () => {
    const backend = new InMemoryEditorBackend();
    let emitDerived!: (ev: EditorDerivedEvent) => void;
    vi.spyOn(backend, 'subscribeDerivedEvents').mockImplementation(async (_bufId, cb) => {
      emitDerived = cb;
      return () => undefined;
    });

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'push.ts', path: '/workspace/push.ts', text: 'const x = 1;\nconst y = 2;' },
    ]);
    fixture.detectChanges();
    await fixture.componentInstance.ready;
    await flushMicrotasks();

    const comp = fixture.componentInstance;
    const bufId = comp.activeBufferId()!;
    const frame = comp.primaryFrame()!;

    emitDerived({
      kind: 'foldsUpdated',
      bufferId: bufId,
      documentRevision: frame.documentRevision ?? 0,
      folds: [{ startLine: 1, endLine: 2, kind: 'block', label: 'block', collapsed: false }],
    });
    expect(comp.backendFoldRanges()).toHaveLength(1);

    emitDerived({
      kind: 'minimapUpdated',
      bufferId: bufId,
      documentRevision: frame.documentRevision ?? 0,
      lines: ['const x = 1;', 'const y = 2;'],
    });
    expect(comp.minimapLinesState()).toEqual(['const x = 1;', 'const y = 2;']);

    // Fresh highlightsRefreshed updates spans in-place
    emitDerived({
      kind: 'highlightsRefreshed',
      bufferId: bufId,
      documentRevision: frame.documentRevision ?? 0,
      firstLine: frame.firstLine,
      spans: [
        [{ startCol: 0, endCol: 5, tokenKind: 'keyword' }],
        [{ startCol: 0, endCol: 5, tokenKind: 'keyword' }],
      ],
    });
    expect(comp.primaryFrame()?.spans[0]?.[0]?.tokenKind).toBe('keyword');

    // Stale documentRevision is ignored
    emitDerived({
      kind: 'highlightsRefreshed',
      bufferId: bufId,
      documentRevision: (frame.documentRevision ?? 0) + 999,
      firstLine: frame.firstLine,
      spans: [[{ startCol: 0, endCol: 5, tokenKind: 'comment' }], []],
    });
    expect(comp.primaryFrame()?.spans[0]?.[0]?.tokenKind).toBe('keyword');
  });

  it('keeps folding, brackets, and minimap active on 20k-line Elevated TS files while gating Extreme files and disabling wrap on ultra-long lines', async () => {
    const backend = new InMemoryEditorBackend();
    const elevatedProfile = evaluateLargeFileProfileClient(1_850_000, 20_000, 120);
    const extremeProfile = evaluateLargeFileProfileClient(105_000_000, 920_000, 140);
    const longLineProfile = evaluateLargeFileProfileClient(52_428_800, 1, 52_428_800);

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'med.ts', path: '/workspace/med.ts', text: 'function f() {\n  return 1;\n}\n' },
    ]);
    fixture.detectChanges();
    await fixture.componentInstance.ready;
    await flushMicrotasks();

    const comp = fixture.componentInstance;
    const baseFrame = comp.primaryFrame()!;

    // 20,000-line TS (Elevated): folding, brackets, and minimap stay ON; fullTextSync is OFF
    comp.primaryFrame.set({
      ...baseFrame,
      totalLines: 20_000,
      totalBytes: 1_850_000,
      largeFileProfile: elevatedProfile,
    });
    expect(comp.largeFileProfile().tier).toBe('elevated');
    expect(comp.foldingDisabledByProfile()).toBe(false);
    expect(comp.bracketsDisabledByProfile()).toBe(false);
    expect(comp.minimapDisabledByProfile()).toBe(false);
    expect(comp.fullTextSyncDisabledByProfile()).toBe(true);

    // 100 MB log (Extreme): heavy features disabled
    comp.primaryFrame.set({
      ...baseFrame,
      totalLines: 920_000,
      totalBytes: 105_000_000,
      largeFileProfile: extremeProfile,
    });
    expect(comp.largeFileProfile().tier).toBe('extreme');
    expect(comp.foldingDisabledByProfile()).toBe(true);
    expect(comp.bracketsDisabledByProfile()).toBe(true);
    expect(comp.minimapDisabledByProfile()).toBe(true);
    expect(comp.wordWrapDisabledByProfile()).toBe(true);

    // 50 MB single line: effectiveWordWrap forced OFF even when user wordWrap=true; horizontal scrollbar active
    comp.wordWrap.set(true);
    comp.primaryFrame.set({
      ...baseFrame,
      totalLines: 1,
      totalBytes: 52_428_800,
      maxLineCols: 52_428_800,
      largeFileProfile: longLineProfile,
    });
    expect(comp.effectiveWordWrap()).toBe(false);
    expect(comp.frameRequestCols()).toBeLessThan(500);
    expect(comp.primaryMaxFirstCol()).toBeGreaterThan(50_000_000);

    // Medium 11: Dismissing the large-file banner hides the banner without forging Rust's LargeFileProfile
    comp.largeFileMode.set(true);
    comp.reenableLargeFileFeatures();
    expect(comp.largeFileMode()).toBe(false);
    expect(comp.largeFileProfile().tier).toBe('large');
    expect(comp.wordWrapDisabledByProfile()).toBe(true);
  });

  it('computes Inlay Hints & CodeLens from viewport lines without getBufferText and clears activeBufferFullText on Markdown -> TS switch', async () => {
    const backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'README.md',
        path: '/workspace/README.md',
        language: 'markdown',
        text: '# Secret Markdown Header\nBody paragraph\n',
      },
      {
        title: 'service.ts',
        path: '/workspace/service.ts',
        language: 'typeScript',
        text: 'export function computeTotal(a: number, b: number) {\n  const total = 42;\n  return total + a + b;\n}\ncomputeTotal(1, 2);\n',
      },
    ]);
    fixture.detectChanges();
    await fixture.componentInstance.ready;
    await flushMicrotasks(8);

    const comp = fixture.componentInstance;
    expect(comp.activeBufferFullText()).toContain('Secret Markdown Header');

    const fullTextSpy = vi.spyOn(backend, 'getBufferText');
    const tsBuf = comp.buffers().find((b) => b.title === 'service.ts')!;
    await comp.selectBuffer(tsBuf.id);
    await flushMicrotasks(8);

    // Zero getBufferText calls for TS buffer & stale Markdown full text is cleared
    expect(fullTextSpy).not.toHaveBeenCalled();
    expect(comp.activeBufferFullText()).toBe('');
    // CodeLens & Inlay Hints still populate from primaryFrame().lines without full-text IPC
    expect(comp.activeCodeLenses().length).toBeGreaterThan(0);
    expect(comp.activeInlayHints().length).toBeGreaterThan(0);
  });

  it('keeps typing-driven completion popups on viewport context (zero getBufferText) after a typing pause cached the full text', async () => {
    vi.useFakeTimers();
    try {
      const backend = new InMemoryEditorBackend();
      const listCalls: { triggerKind: number | undefined; caretLineText: string }[] = [];
      const provider: EditorIntelligenceProvider = {
        async provideCompletions() {
          return [];
        },
        async provideCompletionList(
          text,
          _language,
          pos,
          prefix,
          _filePath,
          options,
        ): Promise<EditorCompletionListResult> {
          listCalls.push({
            triggerKind: options?.triggerKind,
            caretLineText: text.split('\n')[pos.line - 1] ?? '',
          });
          // No match for the first identifier char (popup stays closed, so the inline-completion
          // debounce runs), then an incomplete LSP-style list that must be re-queried per keystroke.
          return prefix.startsWith('za')
            ? {
                isIncomplete: true,
                items: [
                  { label: 'zalpha', kind: 'function', insertText: 'zalpha' },
                  { label: 'zalto', kind: 'function', insertText: 'zalto' },
                ],
              }
            : { isIncomplete: false, items: [] };
        },
        async provideHover() {
          return null;
        },
        async provideSignatureHelp() {
          return null;
        },
        async provideCodeActions() {
          return [];
        },
        async providePeekLocations() {
          return [];
        },
        provideInlayHints() {
          return [];
        },
        provideCodeLenses() {
          return [];
        },
        provideGhostCompletion() {
          return null;
        },
        async provideInlineCompletionsAsync() {
          return [];
        },
      };

      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [
          { provide: EDITOR_BACKEND_API, useValue: backend },
          { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
        ],
      });

      const fixture = TestBed.createComponent(SuperEditorComponent);
      const comp = fixture.componentInstance;
      fixture.componentRef.setInput('autoPopupDelayMs', 60);
      fixture.componentRef.setInput('inlineCompletionDelayMs', 140);
      fixture.componentRef.setInput('initialBuffers', [
        {
          title: 'paced.ts',
          path: '/workspace/paced.ts',
          language: 'typeScript',
          text: '\nexport function demo(): number {\n  return 1;\n}\n',
        },
      ]);
      fixture.detectChanges();
      await comp.ready;
      comp.editorFocused.set(true);

      const fullTextSpy = vi.spyOn(backend, 'getBufferText');
      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      const typeChar = async (ch: string, pauseMs: number) => {
        textarea.value = ch;
        textarea.dispatchEvent(new Event('input'));
        await vi.advanceTimersByTimeAsync(pauseMs);
      };

      // 1. First keystroke followed by a typing pause >= inlineCompletionDelayMs: the auto-popup
      //    (60 ms) uses the viewport, the inline-completion consumer (140 ms) then fetches the full
      //    document once and leaves it behind in `activeBufferFullText`.
      await typeChar('z', 200);
      expect(listCalls.map((c) => c.triggerKind)).toEqual([1]);
      expect(fullTextSpy).toHaveBeenCalled();
      expect(comp.activeBufferFullText()).toContain('export function demo');
      expect(comp.viewportSyncSvc.maintainsFullTextMirror(comp.activeBufferId()!)).toBe(false);

      // 2. Human-paced typing (gap > autoPopupDelayMs, < inlineCompletionDelayMs): the auto-popup
      //    (triggerKind 1) and the incomplete-list re-query on the next keystroke (triggerKind 3)
      //    must both stay on the ViewportFrame and never transfer the full document again.
      fullTextSpy.mockClear();
      listCalls.length = 0;
      await typeChar('a', 90);
      expect(comp.completionOpen()).toBe(true);
      await typeChar('l', 90);

      expect(listCalls.map((c) => c.triggerKind)).toEqual([1, 3]);
      expect(listCalls.map((c) => c.caretLineText)).toEqual(['za', 'zal']);
      expect(fullTextSpy).not.toHaveBeenCalled();
      expect(
        comp
          .completionItems()
          .map((i) => i.label)
          .sort(),
      ).toEqual(['zalpha', 'zalto']);
    } finally {
      vi.useRealTimers();
    }
  });

  it('keeps strict FIFO ordering between coalesced keystrokes and executeOperation(deleteWordLeft)', async () => {
    const backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'fifo.ts', path: '/workspace/fifo.ts', text: 'prefix ' },
    ]);
    fixture.detectChanges();
    await fixture.componentInstance.ready;
    await flushMicrotasks();

    const comp = fixture.componentInstance;
    const bufId = comp.activeBufferId()!;
    await backend.setCaret(bufId, { line: 1, column: 8 });
    await comp.selectBuffer(bufId);
    await flushMicrotasks();

    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;

    // Buffer 'abc' in pendingCoalescedInput, then immediately invoke executeOperation('deleteWordLeft')
    for (const ch of ['a', 'b', 'c']) {
      textarea.value = ch;
      textarea.dispatchEvent(new Event('input'));
    }
    const opPromise = comp.executeOperation('deleteWordLeft');
    await opPromise;
    await flushMicrotasks(10);

    // 'abc' must be inserted BEFORE deleteWordLeft runs -> leaves 'prefix ', NOT 'abc'
    expect(await backend.getBufferText(bufId)).toBe('prefix ');
  });

  it('highlights matchingBracket, clears it when moving away, and jumps via Cmd+Shift+\\ without getBufferText', async () => {
    const backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'brackets.ts', path: '/workspace/brackets.ts', text: 'foo(bar) baz' },
    ]);
    fixture.detectChanges();
    await fixture.componentInstance.ready;
    await flushMicrotasks();

    const comp = fixture.componentInstance;
    const bufId = comp.activeBufferId()!;
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');

    // Move caret right onto '(' (col 4)
    const onOpen = await backend.setCaret(bufId, { line: 1, column: 4 });
    comp.primaryFrame.set(onOpen);
    comp.primaryMatchingBracket.set(onOpen.matchingBracket ?? null);
    expect(comp.primaryMatchingBracket()).toEqual({
      open: { line: 1, column: 4 },
      close: { line: 1, column: 8 },
    });

    // Rendered segments include .se-bracket-match on both '(' and ')'
    const matchSegments = comp
      .primaryLines()[0]!
      .segments.filter((seg) => seg.decoClass.includes('se-bracket-match'));
    expect(matchSegments.map((s) => s.text)).toEqual(['(', ')']);

    // Trigger Cmd+Shift+\ -> jumps to closing ')' with ZERO getBufferText IPCs!
    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;
    textarea.dispatchEvent(
      new KeyboardEvent('keydown', { key: '\\', metaKey: true, shiftKey: true, cancelable: true }),
    );
    await flushMicrotasks(10);
    expect(fullTextSpy).not.toHaveBeenCalled();
    expect(comp.primaryFrame()?.caret).toEqual({ line: 1, column: 8 });

    // Move away onto 'baz' (col 11) -> matchingBracket clears to null immediately!
    const offBracket = await backend.setCaret(bufId, { line: 1, column: 11 });
    expect(offBracket.matchingBracket ?? null).toBeNull();
    // Simulate frame application via keyboard ArrowRight from col 10 -> col 11
    await backend.setCaret(bufId, { line: 1, column: 10 });
    const f10 = await backend.getViewportFrame(bufId, 1, 20);
    comp.primaryFrame.set(f10);
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', cancelable: true }));
    await flushMicrotasks(10);
    expect(comp.primaryMatchingBracket()).toBeNull();
  });

  it('preserves virtualCol during optimistic vertical movement and skips optimistic jump on Emoji/non-ASCII lines', async () => {
    const backend = new InMemoryEditorBackend();
    const pendingResolvers: (() => void)[] = [];
    const origMove = backend.moveCarets.bind(backend);
    vi.spyOn(backend, 'moveCarets').mockImplementation(
      (id, dir, gran, extend, viewId) =>
        new Promise<ViewportFrame>((resolve) => {
          void origMove(id, dir, gran, extend, viewId).then((f) => {
            pendingResolvers.push(() => resolve(f));
          });
        }),
    );

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'vcol.ts',
        path: '/workspace/vcol.ts',
        text: 'abcdefghij\nxy\n0123456789\n😀😀hello',
      },
    ]);
    fixture.detectChanges();
    await fixture.componentInstance.ready;
    await flushMicrotasks();

    const comp = fixture.componentInstance;
    const bufId = comp.activeBufferId()!;
    const fStart = await backend.setCaret(bufId, { line: 1, column: 8 });
    comp.primaryFrame.set(fStart);

    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;

    // ArrowDown onto short line 'xy' -> clamps column to 3 but preserves virtualCol=8
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', cancelable: true }));
    expect(comp.primaryFrame()?.caret).toEqual({ line: 2, column: 3 });
    expect(comp.primaryFrame()?.carets[0]?.virtualCol).toBe(8);

    // Second ArrowDown onto long line '0123456789' -> restores sticky column 8!
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', cancelable: true }));
    expect(comp.primaryFrame()?.caret).toEqual({ line: 3, column: 8 });
    expect(comp.primaryFrame()?.carets[0]?.virtualCol).toBe(8);

    // ArrowDown onto non-ASCII Emoji line -> skips optimistic jump (stays at line 3 until Rust replies)
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', cancelable: true }));
    expect(comp.primaryFrame()?.caret).toEqual({ line: 3, column: 8 });

    // Drain all 3 sequential queued moveCarets promises so backend settles cleanly
    for (let step = 0; step < 3; step += 1) {
      await flushMicrotasks(8);
      pendingResolvers.shift()?.();
    }
    await flushMicrotasks(8);
    expect(comp.primaryFrame()?.caret.line).toBe(4);
  });

  it('does not double-fetch minimap or folds on selectBuffer when subscribeDerivedEvents is available', async () => {
    const backend = new InMemoryEditorBackend();
    const minimapSpy = vi.spyOn(backend, 'getMinimapSlice');
    const foldsSpy = vi.spyOn(backend, 'getBufferFolds');

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'a.ts', path: '/workspace/a.ts', text: 'function a() {\n  return 1;\n}\n' },
      { title: 'b.ts', path: '/workspace/b.ts', text: 'function b() {\n  return 2;\n}\n' },
    ]);
    fixture.detectChanges();
    await fixture.componentInstance.ready;
    await flushMicrotasks(8);

    minimapSpy.mockClear();
    foldsSpy.mockClear();

    const bBuf = fixture.componentInstance.buffers().find((b) => b.title === 'b.ts')!;
    await fixture.componentInstance.selectBuffer(bBuf.id);
    await flushMicrotasks(8);

    // Derived subscription already delivers folds/minimap -> 0 redundant polling IPCs
    expect(minimapSpy).not.toHaveBeenCalled();
    expect(foldsSpy).not.toHaveBeenCalled();
  });
});
