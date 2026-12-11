import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorBackendApi,
  EditorCompletionListResult,
  EditorIntelligenceProvider,
  EditorNextEditRequest,
  InMemoryEditorBackend,
  MAX_TEXT_CONTEXT_PART_CHARS,
  NEXT_EDIT_CONTEXT_LIMITS,
  NEXT_EDIT_TAB_HEAD_LIMITS,
  NEXT_EDIT_WINDOW_LINES,
  SuperEditorComponent,
  lineWindowFromTextContext,
  sliceTextContext,
  wholeLinesOfHead,
} from '@dev-commander/super-editor';

interface ListCall {
  readonly triggerKind: number | undefined;
  readonly triggerCharacter: string | undefined;
  readonly caretLineText: string;
}

/** Provider that records what the editor hands to completion and Next-Edit requests. */
function makeProvider(overrides: Partial<EditorIntelligenceProvider> = {}): {
  readonly provider: EditorIntelligenceProvider;
  readonly listCalls: ListCall[];
} {
  const listCalls: ListCall[] = [];
  const provider: EditorIntelligenceProvider = {
    async provideCompletions() {
      return [];
    },
    async provideCompletionList(
      text,
      _language,
      pos,
      _prefix,
      _filePath,
      options,
    ): Promise<EditorCompletionListResult> {
      listCalls.push({
        triggerKind: options?.triggerKind,
        triggerCharacter: options?.triggerCharacter,
        caretLineText: text.split('\n')[pos.line - 1] ?? '',
      });
      return { isIncomplete: false, items: [] };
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
    ...overrides,
  };
  return { provider, listCalls };
}

interface InitialBuffer {
  readonly title: string;
  readonly path: string;
  readonly language: string;
  readonly text: string;
}

async function mountEditor(
  backend: EditorBackendApi,
  provider: EditorIntelligenceProvider | null,
  buffers: readonly InitialBuffer[],
  inputs: Readonly<Record<string, unknown>> = {},
) {
  TestBed.configureTestingModule({
    imports: [SuperEditorComponent],
    providers: [
      { provide: EDITOR_BACKEND_API, useValue: backend },
      ...(provider ? [{ provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider }] : []),
    ],
  });
  const fixture = TestBed.createComponent(SuperEditorComponent);
  const comp = fixture.componentInstance;
  for (const [name, value] of Object.entries(inputs)) {
    fixture.componentRef.setInput(name, value);
  }
  fixture.componentRef.setInput('initialBuffers', buffers);
  fixture.detectChanges();
  await comp.ready;
  // Markdown/SVG buffers render their own pane layout once the buffer is known.
  fixture.detectChanges();
  const textarea = (): HTMLTextAreaElement =>
    fixture.nativeElement.querySelector('textarea.se-ime-capture') as HTMLTextAreaElement;
  // A real `insertText` InputEvent (as in the desktop E2E): unambiguous for the textarea delta
  // detection even when the caret sits in front of existing text.
  const typeChar = async (ch: string, pauseMs: number) => {
    const input = textarea();
    input.value = ch;
    input.dispatchEvent(new InputEvent('input', { inputType: 'insertText', data: ch }));
    await vi.advanceTimersByTimeAsync(pauseMs);
  };
  /** Places the caret through the editor, so the next frame and the viewport follow it. */
  const placeCaret = async (line: number, column: number) => {
    await comp.goToPosition(line, column);
    await vi.advanceTimersByTimeAsync(0);
  };
  return { fixture, comp, textarea, typeChar, placeCaret };
}

/** 400-line TypeScript document: far larger than one viewport, so a full read would show. */
function longTypeScript(head: readonly string[] = []): string {
  return [
    ...head,
    ...Array.from({ length: 400 }, (_, i) => `export const value${i} = compute(${i});`),
  ].join('\n');
}

describe('Typing stays off the full document: trigger characters, Next-Edit and discrete edits', () => {
  afterEach(() => {
    vi.useRealTimers();
    TestBed.resetTestingModule();
  });

  it('typing `.`, `:`, `<`, `@` and `/` requests completions from the viewport without getBufferText', async () => {
    vi.useFakeTimers();
    const backend = new InMemoryEditorBackend();
    // Next-Edit is on as well: every pause below is long enough for its 280 ms debounce.
    const nextEditRequests: EditorNextEditRequest[] = [];
    const { provider, listCalls } = makeProvider({
      async provideNextEditAsync(request) {
        nextEditRequests.push(request);
        return null;
      },
    });
    const { comp, typeChar, placeCaret } = await mountEditor(
      backend,
      provider,
      [
        {
          title: 'triggers.ts',
          path: '/workspace/triggers.ts',
          language: 'typeScript',
          text: longTypeScript(["import { compute } from '.';", 'const obj = { key: 1 };', 'obj']),
        },
      ],
      { autoPopupDelayMs: 60, nextEditEnabled: true },
    );
    comp.editorFocused.set(true);
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');

    // Each trigger character is followed by a pause that lets every debounced consumer run.
    await placeCaret(3, 4);
    for (const ch of ['.', ':', '<', '@']) {
      await typeChar(ch, 400);
    }
    expect(listCalls.map((c) => [c.triggerKind, c.triggerCharacter])).toEqual([
      [2, '.'],
      [2, ':'],
      [2, '<'],
      [2, '@'],
    ]);
    // The provider saw the line as it is after the keystroke, taken from the edit's frame.
    expect(listCalls[0]?.caretLineText).toBe('obj.');
    expect(listCalls[3]?.caretLineText.startsWith('obj.:<@')).toBe(true);

    // `/` outside a path: only the path detection runs, and it reads the viewport as well.
    listCalls.length = 0;
    await typeChar('/', 400);
    expect(listCalls).toEqual([]);

    // `/` inside an import path opens path completion.
    await placeCaret(1, "import { compute } from '.".length + 1);
    await typeChar('/', 400);
    expect(listCalls).toEqual([
      { triggerKind: 2, triggerCharacter: '/', caretLineText: "import { compute } from './';" },
    ]);

    // One Next-Edit request per keystroke-and-pause, each with a window of whole lines.
    expect(nextEditRequests).toHaveLength(6);
    expect(nextEditRequests.at(-1)).toMatchObject({ caretLine: 1, windowStartLine: 1 });
    expect(nextEditRequests.at(-1)?.documentWindow.split('\n')[0]).toBe(
      "import { compute } from './';",
    );

    expect(fullTextSpy).not.toHaveBeenCalled();
    expect(comp.activeBufferFullText()).toBe('');
  });

  it('does not read the document for a typing-driven popup in a buffer with a maintained mirror', async () => {
    vi.useFakeTimers();
    const backend = new InMemoryEditorBackend();
    const { provider, listCalls } = makeProvider();
    const { comp, typeChar, placeCaret } = await mountEditor(backend, provider, [
      {
        title: 'notes.md',
        path: '/workspace/notes.md',
        language: 'markdown',
        text: ['# Notes', '', 'See item', ...Array.from({ length: 300 }, (_, i) => `- ${i}`)].join(
          '\n',
        ),
      },
    ]);
    await vi.advanceTimersByTimeAsync(400);
    expect(comp.viewportSyncSvc.maintainsFullTextMirror(comp.activeBufferId()!)).toBe(true);
    expect(comp.activeBufferFullText()).toContain('# Notes');

    const fullTextSpy = vi.spyOn(backend, 'getBufferText');
    await placeCaret(3, 9);
    // The popup request goes out with the keystroke; the mirror is refreshed 180 ms later and
    // would still lack the typed character at this point.
    await typeChar('.', 100);
    expect(listCalls).toEqual([
      { triggerKind: 2, triggerCharacter: '.', caretLineText: 'See item.' },
    ]);
    expect(fullTextSpy).not.toHaveBeenCalled();
    expect(comp.activeBufferFullText()).not.toContain('See item.');

    // The Markdown preview still gets its mirror: one deferred sync for the edit.
    await vi.advanceTimersByTimeAsync(300);
    expect(fullTextSpy).toHaveBeenCalledTimes(1);
    expect(comp.activeBufferFullText()).toContain('See item.');
  });

  it('typing with pauses >= 280 ms and Next-Edit enabled reads one bounded excerpt per pause and no full document', async () => {
    vi.useFakeTimers();
    const backend = new InMemoryEditorBackend();
    const requests: EditorNextEditRequest[] = [];
    const { provider } = makeProvider({
      async provideNextEditAsync(request) {
        requests.push(request);
        return null;
      },
    });
    const activeText = longTypeScript();
    const utilText = Array.from({ length: 100 }, (_, i) => `// util line ${i + 1}`).join('\n');
    const { comp, typeChar } = await mountEditor(
      backend,
      provider,
      [
        {
          title: 'paced.ts',
          path: '/workspace/paced.ts',
          language: 'typeScript',
          text: activeText,
        },
        { title: 'util.ts', path: '/workspace/util.ts', language: 'typeScript', text: utilText },
        { title: 'tiny.ts', path: '/workspace/tiny.ts', language: 'typeScript', text: 'a\nb' },
        { title: 'more.ts', path: '/workspace/more.ts', language: 'typeScript', text: 'unused' },
      ],
      { nextEditEnabled: true, autoPopupDelayMs: 60 },
    );
    const byTitle = (title: string) => comp.buffers().find((b) => b.title === title)!;
    const activeId = byTitle('paced.ts').id;
    await comp.selectBuffer(activeId);
    await backend.setCaret(activeId, { line: 204, column: 1 });
    comp.editorFocused.set(true);

    const fullTextSpy = vi.spyOn(backend, 'getBufferText');
    const contextSpy = vi.spyOn(backend, 'getTextContext');
    for (const ch of ['q', 'w', 'e', 'r', 't']) {
      await typeChar(ch, 300);
    }

    expect(fullTextSpy).not.toHaveBeenCalled();
    expect(comp.activeBufferFullText()).toBe('');
    expect(requests).toHaveLength(5);

    // The request is what the full-document slicing produced before: +/- 60 whole lines around
    // the caret line and the first 60 lines of up to two other tabs.
    const lines = activeText.split('\n');
    lines[203] = `qwert${lines[203]}`;
    const last = requests[4]!;
    expect(last).toMatchObject({
      bufferId: activeId,
      filePath: '/workspace/paced.ts',
      language: 'typeScript',
      documentVersion: comp.getBufferVersion(activeId),
      caretLine: 204,
      caretColumn: 6,
      windowStartLine: 144,
    });
    expect(last.documentWindow).toBe(lines.slice(143, 264).join('\n'));
    expect(last.openFiles).toEqual([
      {
        bufferId: byTitle('util.ts').id,
        filePath: '/workspace/util.ts',
        language: 'typeScript',
        documentVersion: comp.getBufferVersion(byTitle('util.ts').id),
        startLine: 1,
        content: utilText.split('\n').slice(0, 60).join('\n'),
      },
      {
        bufferId: byTitle('tiny.ts').id,
        filePath: '/workspace/tiny.ts',
        language: 'typeScript',
        documentVersion: comp.getBufferVersion(byTitle('tiny.ts').id),
        startLine: 1,
        content: 'a\nb',
      },
    ]);

    // One bounded excerpt of the active buffer per pause; the other tabs' first lines are read
    // once and then served from the per-revision cache.
    const nextEditCalls = contextSpy.mock.calls.filter(
      (call) => call[2] === NEXT_EDIT_CONTEXT_LIMITS,
    );
    expect(nextEditCalls).toHaveLength(5);
    expect(nextEditCalls[4]).toEqual([
      activeId,
      { line: 204, column: 6 },
      NEXT_EDIT_CONTEXT_LIMITS,
    ]);
    const headCalls = contextSpy.mock.calls.filter((call) => call[2] === NEXT_EDIT_TAB_HEAD_LIMITS);
    expect(headCalls.map((call) => [call[0], call[1]])).toEqual([
      [byTitle('util.ts').id, null],
      [byTitle('tiny.ts').id, null],
    ]);
  });

  it('builds the Next-Edit window from the frame when the backend has no getTextContext', async () => {
    vi.useFakeTimers();
    const backend = new InMemoryEditorBackend();
    (backend as { getTextContext?: unknown }).getTextContext = undefined;
    const requests: EditorNextEditRequest[] = [];
    const { provider } = makeProvider({
      async provideNextEditAsync(request) {
        requests.push(request);
        return null;
      },
    });
    const { comp, typeChar, placeCaret } = await mountEditor(
      backend,
      provider,
      [
        {
          title: 'frame.ts',
          path: '/workspace/frame.ts',
          language: 'typeScript',
          text: longTypeScript(),
        },
        { title: 'other.ts', path: '/workspace/other.ts', language: 'typeScript', text: 'other' },
      ],
      { nextEditEnabled: true },
    );
    await comp.selectBuffer(comp.buffers().find((b) => b.title === 'frame.ts')!.id);
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');

    await placeCaret(5, 1);
    await typeChar('x', 300);

    expect(fullTextSpy).not.toHaveBeenCalled();
    expect(requests).toHaveLength(1);
    const frame = comp.primaryFrame()!;
    expect(frame.firstLine).toBe(1);
    expect(requests[0]).toMatchObject({ caretLine: 5, caretColumn: 2, windowStartLine: 1 });
    // Coarser than the backend excerpt: the visible lines only, and no other tabs.
    expect(requests[0]?.documentWindow).toBe(frame.lines.map((l) => l.text).join('\n'));
    expect(requests[0]?.documentWindow.split('\n')[4]).toBe('xexport const value4 = compute(4);');
    expect(requests[0]?.openFiles).toEqual([]);
  });

  it('syncActiveBufferText only reads the document for a maintained mirror and empties the signal otherwise', async () => {
    vi.useFakeTimers();
    const backend = new InMemoryEditorBackend();
    const { comp } = await mountEditor(backend, null, [
      {
        title: 'code.ts',
        path: '/workspace/code.ts',
        language: 'typeScript',
        text: longTypeScript(),
      },
      { title: 'doc.md', path: '/workspace/doc.md', language: 'markdown', text: '# Title\nBody\n' },
    ]);
    const codeId = comp.buffers().find((b) => b.title === 'code.ts')!.id;
    const docId = comp.buffers().find((b) => b.title === 'doc.md')!.id;
    await comp.selectBuffer(codeId);
    await vi.advanceTimersByTimeAsync(400);
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');

    // Code buffer: neither the sync itself nor discrete edit actions that end in it transfer
    // the document.
    expect(comp.viewportSyncSvc.maintainsFullTextMirror(codeId)).toBe(false);
    await comp.buffersSvc.syncActiveBufferText();
    await comp.executeOperation('duplicateLine');
    await comp.insertTextAtCaret('// inserted\n');
    await vi.advanceTimersByTimeAsync(400);
    expect(fullTextSpy).not.toHaveBeenCalled();
    expect(comp.activeBufferFullText()).toBe('');

    // Markdown buffer: the preview mirror is still filled.
    await comp.selectBuffer(docId);
    await vi.advanceTimersByTimeAsync(400);
    expect(comp.activeBufferFullText()).toBe('# Title\nBody\n');
    fullTextSpy.mockClear();
    await comp.buffersSvc.syncActiveBufferText();
    expect(fullTextSpy).toHaveBeenCalledTimes(1);

    // Back on the code buffer nothing of the mirror is left behind.
    await comp.selectBuffer(codeId);
    await comp.buffersSvc.syncActiveBufferText();
    expect(comp.activeBufferFullText()).toBe('');
  });

  it('expands Emmet on Tab from the viewport on a line below the first, without a full-text snapshot', async () => {
    vi.useFakeTimers();
    const backend = new InMemoryEditorBackend();
    const { comp, textarea, typeChar, placeCaret } = await mountEditor(backend, null, [
      {
        title: 'page.html',
        path: '/workspace/page.html',
        language: 'html',
        text: '<main>\n</main>\n\n',
      },
    ]);
    const id = comp.activeBufferId()!;
    await placeCaret(3, 1);
    for (const ch of 'ul>li') {
      await typeChar(ch, 20);
    }
    comp.closeCompletionPopup();
    expect(comp.activeBufferFullText()).toBe('');

    textarea().dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    await vi.advanceTimersByTimeAsync(50);

    const lines = (await backend.getBufferText(id)).split('\n');
    expect(lines[2]).toContain('<ul>');
    expect(lines.join('\n')).toContain('<li>');
    expect(lines.join('\n')).not.toContain('ul>li');
  });

  it('shows a synchronous ghost completion from the viewport text', async () => {
    vi.useFakeTimers();
    const backend = new InMemoryEditorBackend();
    const ghostTexts: string[] = [];
    const { provider } = makeProvider({
      provideGhostCompletion(text, _language, pos) {
        ghostTexts.push(text);
        const before = (text.split('\n')[pos.line - 1] ?? '').slice(0, pos.column - 1);
        return before.endsWith('retu') ? 'rn value0;' : null;
      },
    });
    const { comp, typeChar, placeCaret } = await mountEditor(backend, provider, [
      {
        title: 'ghost.ts',
        path: '/workspace/ghost.ts',
        language: 'typeScript',
        text: longTypeScript(['// head', '']),
      },
    ]);
    comp.editorFocused.set(true);
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');

    await placeCaret(2, 1);
    for (const ch of 'retu') {
      await typeChar(ch, 20);
    }
    comp.closeCompletionPopup();

    expect(comp.activeGhostText()).toBe('rn value0;');
    // The provider got the visible lines, aligned to document lines, and never the document.
    expect(ghostTexts.at(-1)?.split('\n')[1]).toBe('retu');
    expect(ghostTexts.at(-1)?.split('\n').length).toBeLessThan(200);
    expect(fullTextSpy).not.toHaveBeenCalled();
  });

  it('opens inline rename with an on-demand read when the frame does not show the caret line text', async () => {
    vi.useFakeTimers();
    const backend = new InMemoryEditorBackend();
    const { comp, placeCaret } = await mountEditor(backend, null, [
      {
        title: 'rename.ts',
        path: '/workspace/rename.ts',
        language: 'typeScript',
        text: 'const first = 1;\nconst renameTarget = first + 1;\n',
      },
    ]);
    await placeCaret(2, 9);
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');

    // Caret line visible: no read at all.
    comp.openInlineRename();
    expect(comp.inlineRenameOpen()).toBe(true);
    expect(comp.inlineRenameDraft()).toBe('renameTarget');
    expect(fullTextSpy).not.toHaveBeenCalled();
    comp.inlineRenameOpen.set(false);

    // Horizontally scrolled frame: its line texts are clipped, so the line is read on demand.
    const frame = comp.primaryFrame()!;
    comp.primaryFrame.set({
      ...frame,
      firstCol: 6,
      lines: frame.lines.map((l) => ({ ...l, text: l.text.slice(6) })),
    });
    comp.openInlineRename();
    expect(comp.inlineRenameOpen()).toBe(false);
    await vi.advanceTimersByTimeAsync(0);
    expect(comp.inlineRenameOpen()).toBe(true);
    expect(comp.inlineRenameDraft()).toBe('renameTarget');
    expect(fullTextSpy).toHaveBeenCalledTimes(1);
    expect(comp.activeBufferFullText()).toBe('');
  });

  it('replaces the whole buffer through a backend without replaceAllText by reading its end on demand', async () => {
    vi.useFakeTimers();
    const backend = new InMemoryEditorBackend();
    (backend as { replaceAllText?: unknown }).replaceAllText = undefined;
    const { comp } = await mountEditor(backend, null, [
      {
        title: 'whole.ts',
        path: '/workspace/whole.ts',
        language: 'typeScript',
        text: 'line one\nline two\nlast line without break',
      },
    ]);
    const id = comp.activeBufferId()!;
    expect(comp.activeBufferFullText()).toBe('');

    await comp.replaceActiveBufferContent('replaced\ncontent');

    expect(await backend.getBufferText(id)).toBe('replaced\ncontent');
  });
});

describe('lineWindowFromTextContext / wholeLinesOfHead', () => {
  const limits = NEXT_EDIT_CONTEXT_LIMITS;

  /** The slicing Next-Edit did on the full document before it moved to bounded excerpts. */
  function fullDocumentWindow(text: string, caretLine: number, around: number) {
    const all = text.split('\n');
    const start = Math.max(1, caretLine - around);
    const end = Math.min(all.length, caretLine + around);
    return { startLine: start, text: all.slice(start - 1, end).join('\n') };
  }

  it('matches the full-document line window at the start, in the middle and at the end of a file', () => {
    const cases: readonly string[] = [
      Array.from({ length: 300 }, (_, i) => `line ${i + 1} of the document`).join('\n'),
      Array.from({ length: 300 }, (_, i) => `line ${i + 1}`).join('\n') + '\n',
      Array.from({ length: 150 }, (_, i) => `crlf ${i + 1}`).join('\r\n'),
      'single line',
      '',
    ];
    for (const text of cases) {
      const lineCount = text.split('\n').length;
      for (const line of [1, 2, 59, 60, 61, 62, 150, lineCount - 61, lineCount - 1, lineCount]) {
        if (line < 1 || line > lineCount) continue;
        for (const column of [1, 4, 10_000]) {
          const slice = sliceTextContext(text, { line, column }, limits);
          expect(lineWindowFromTextContext(slice, line, NEXT_EDIT_WINDOW_LINES, limits)).toEqual(
            fullDocumentWindow(text, line, NEXT_EDIT_WINDOW_LINES),
          );
        }
      }
    }
  });

  it('keeps only whole lines when the character limit cuts the excerpt', () => {
    // 500 chars per line: 60 lines do not fit into one excerpt part.
    const longLines = Array.from({ length: 200 }, (_, i) => `${i + 1}:`.padEnd(500, 'x'));
    const text = longLines.join('\n');
    const caret = { line: 100, column: 11 };
    const slice = sliceTextContext(text, caret, limits);
    expect(slice.prefix.length).toBe(MAX_TEXT_CONTEXT_PART_CHARS);

    const window = lineWindowFromTextContext(slice, caret.line, NEXT_EDIT_WINDOW_LINES, limits)!;
    const windowLines = window.text.split('\n');
    expect(window.startLine).toBeGreaterThan(100 - NEXT_EDIT_WINDOW_LINES);
    expect(window.startLine).toBeLessThan(100);
    // Every line of the window is a complete document line at its stated line number.
    windowLines.forEach((line, index) => {
      expect(line).toBe(longLines[window.startLine - 1 + index]);
    });
    expect(windowLines.length).toBeGreaterThan(60);
    expect(window.startLine + windowLines.length - 1).toBeGreaterThan(100);

    // A caret line that alone exceeds the excerpt cannot be represented by whole lines.
    const minified = `${'a'.repeat(40_000)}\nnext`;
    const inside = { line: 1, column: 20_000 };
    expect(
      lineWindowFromTextContext(sliceTextContext(minified, inside, limits), 1, 60, limits),
    ).toBeNull();
  });

  it('drops a last head line that the character limit cut', () => {
    const headLimits = { headMaxChars: 20 };
    expect(wholeLinesOfHead('short head', headLimits)).toBe('short head');
    expect(wholeLinesOfHead('first line\nsecond li', headLimits)).toBe('first line');
    expect(wholeLinesOfHead('x'.repeat(20), headLimits)).toBe('');
    // The first 60 lines of a tab with long lines, as Next-Edit reads them.
    const text = Array.from({ length: 80 }, (_, i) => `${i + 1}:`.padEnd(400, 'y')).join('\n');
    const head = sliceTextContext(text, null, NEXT_EDIT_TAB_HEAD_LIMITS).head;
    const whole = wholeLinesOfHead(head, NEXT_EDIT_TAB_HEAD_LIMITS);
    expect(head.length).toBe(MAX_TEXT_CONTEXT_PART_CHARS);
    expect(whole.split('\n').every((line) => line.length === 400)).toBe(true);
    expect(whole.split('\n').length).toBe(40);
  });
});
