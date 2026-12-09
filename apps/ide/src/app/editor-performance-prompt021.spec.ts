import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import {
  EDITOR_BACKEND_API,
  EditorDerivedEvent,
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
  });
});
