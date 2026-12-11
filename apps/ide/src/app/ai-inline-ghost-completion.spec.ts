import { TestBed } from '@angular/core/testing';
import { AI_BACKEND_API, AiAssistantService } from '@dev-commander/ide-workbench';
import {
  DefaultEditorIntelligenceProvider,
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorCompletionItem,
  EditorInlineCompletion,
  EditorInlineCompletionRequest,
  EditorIntelligenceProvider,
  InMemoryEditorBackend,
  MAX_TEXT_CONTEXT_PART_CHARS,
  SuperEditorComponent,
  ViewportFrame,
  advancePositionByText,
  extractFirstInlineLine,
  extractImportLines,
  extractNextInlineWord,
  extractPrefixAndSuffixAtPosition,
  sliceInlineCandidatesOnTypedText,
  sliceTextContext,
  splitInlineGhostText,
  textContextFromFrame,
} from '@dev-commander/super-editor';
import { ActionCatalogService, KeyboardDispatcherService } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { LspEditorIntelligenceProvider } from './core/backend/lsp-intelligence.provider';
import { TauriAiBackend } from './core/backend/tauri-domain-backends';

interface MockTauriInternals {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void) => number;
}

const g = globalThis as unknown as { __TAURI_INTERNALS__?: MockTauriInternals };

function createAsyncGhostProvider(opts: {
  provideInlineCompletionsAsync: (
    request: EditorInlineCompletionRequest,
    abortSignal: AbortSignal,
  ) => Promise<readonly EditorInlineCompletion[]>;
  cancelInlineCompletion?: (requestId: string) => void;
  completionItems?: readonly EditorCompletionItem[];
}): EditorIntelligenceProvider {
  const items = opts.completionItems ?? [];
  return {
    async provideCompletions() {
      return items;
    },
    async provideCompletionList() {
      return { isIncomplete: false, items };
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
    provideInlineCompletionsAsync: opts.provideInlineCompletionsAsync,
    cancelInlineCompletion: opts.cancelInlineCompletion,
  };
}

describe('Prompt 007: Full-Line (Offline FIM) & AI Inline Ghost-Text Completion', () => {
  afterEach(() => {
    vi.useRealTimers();
    delete g.__TAURI_INTERNALS__;
    localStorage.clear();
    TestBed.resetTestingModule();
  });

  it('pure helpers split multi-line ghost text, extract next word/line, slice continuations, and bound prefix/suffix', () => {
    const split = splitInlineGhostText('return a + b;\n  console.log(a);\n}');
    expect(split.firstLine).toBe('return a + b;');
    expect(split.extraLines).toEqual(['  console.log(a);', '}']);

    const w1 = extractNextInlineWord(' total + count;');
    expect(w1).toEqual({ accepted: ' total', remaining: ' + count;' });
    const w2 = extractNextInlineWord(w1.remaining);
    expect(w2).toEqual({ accepted: ' +', remaining: ' count;' });
    const w3 = extractNextInlineWord(w2.remaining);
    expect(w3).toEqual({ accepted: ' count', remaining: ';' });

    const l1 = extractFirstInlineLine('firstLine();\n  secondLine();\n}');
    expect(l1).toEqual({ accepted: 'firstLine();', remaining: '\n  secondLine();\n}' });
    const l2 = extractFirstInlineLine(l1.remaining);
    expect(l2).toEqual({ accepted: '\n  secondLine();', remaining: '\n}' });

    const sliced = sliceInlineCandidatesOnTypedText(
      [
        { text: 'reduce((a, b) => a + b, 0);', displayText: 'reduce((a, b) => a + b, 0);' },
        { text: 'map((x) => x * 2);', displayText: 'map((x) => x * 2);' },
      ],
      'red',
    );
    expect(sliced).toHaveLength(1);
    expect(sliced[0]?.text).toBe('uce((a, b) => a + b, 0);');
    expect(sliced[0]?.fromCache).toBe(true);

    const ctx = extractPrefixAndSuffixAtPosition('line1\nconst x = \nline3', {
      line: 2,
      column: 11,
    });
    expect(ctx.prefix).toBe('line1\nconst x = ');
    expect(ctx.suffix).toBe('\nline3');

    expect(advancePositionByText({ line: 2, column: 5 }, 'abc\n  def')).toEqual({
      line: 3,
      column: 6,
    });
  });

  it('cuts bounded inline context from text or a ViewportFrame without splitting characters, and extracts import lines', () => {
    const text = 'import a from "a";\nuse b;\nconst s = "😀😀";\nlast';
    const all = { maxPrefixChars: 100, maxSuffixChars: 100, headLines: 2, headMaxChars: 100 };

    // Columns count Unicode scalars (as in Rust): column 13 sits between the two emoji.
    const ctx = sliceTextContext(text, { line: 3, column: 13 }, all);
    expect(ctx.prefix.endsWith('const s = "😀')).toBe(true);
    expect(ctx.suffix).toBe('😀";\nlast');
    expect(ctx.head).toBe('import a from "a";\nuse b;');
    expect(extractImportLines(ctx.head)).toEqual(['import a from "a";', 'use b;']);

    // A UTF-16 cut that lands inside a surrogate pair drops the broken half instead of emitting it.
    const tight = sliceTextContext(
      text,
      { line: 3, column: 13 },
      { maxPrefixChars: 1, maxSuffixChars: 1, headLines: 0, headMaxChars: 0 },
    );
    expect(tight).toEqual({ prefix: '', suffix: '', head: '' });

    // Every part is clamped to the hard cap, whatever the caller asks for.
    const huge = sliceTextContext(
      'x'.repeat(100_000),
      { line: 1, column: 50_001 },
      { maxPrefixChars: 1e9, maxSuffixChars: 1e9, headLines: 1e9, headMaxChars: 1e9 },
    );
    expect(huge.prefix.length).toBe(MAX_TEXT_CONTEXT_PART_CHARS);
    expect(huge.suffix.length).toBe(MAX_TEXT_CONTEXT_PART_CHARS);
    expect(huge.head.length).toBe(MAX_TEXT_CONTEXT_PART_CHARS);

    // Frame fallback for backends without getTextContext: lines 40..42 of a document.
    const frame = {
      firstLine: 40,
      firstCol: 0,
      lines: [
        { lineNumber: 40, text: 'function f() {' },
        { lineNumber: 41, text: '  return 1;' },
        { lineNumber: 42, text: '}' },
      ],
    } as unknown as ViewportFrame;
    expect(textContextFromFrame(frame, { line: 41, column: 3 }, all)).toEqual({
      prefix: 'function f() {\n  ',
      suffix: 'return 1;\n}',
      head: '',
    });
    expect(textContextFromFrame(frame, { line: 7, column: 1 }, all)).toBeNull();
    expect(
      textContextFromFrame({ ...frame, firstCol: 12 }, { line: 41, column: 3 }, all),
    ).toBeNull();
    expect(
      textContextFromFrame({ ...frame, foldedLineStarts: [40] }, { line: 41, column: 3 }, all),
    ).toBeNull();
    expect(
      textContextFromFrame({ ...frame, firstLine: 1 }, { line: 2, column: 3 }, all)?.head,
    ).toBe('function f() {\n  return 1;');
  });

  it('debounces async ghost requests, cancels stale requests via AbortSignal on new keystrokes, and avoids stale flicker', async () => {
    vi.useFakeTimers();
    const editorBackend = new InMemoryEditorBackend();
    const cancelledIds: string[] = [];
    const requests: { req: EditorInlineCompletionRequest; signal: AbortSignal }[] = [];
    const resolvers: ((items: readonly EditorInlineCompletion[]) => void)[] = [];

    const provider = createAsyncGhostProvider({
      provideInlineCompletionsAsync: (req, signal) => {
        requests.push({ req, signal });
        return new Promise((resolve) => {
          resolvers.push(resolve);
        });
      },
      cancelInlineCompletion: (id) => {
        cancelledIds.push(id);
      },
    });

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
      ],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('autoPopupEnabled', false);
    fixture.componentRef.setInput('inlineCompletionDelayMs', 120);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'calc.ts', path: '/repo/calc.ts', language: 'typeScript', text: 'const sum = ' },
    ]);
    fixture.detectChanges();
    await comp.ready;
    await editorBackend.setCaret(comp.activeBufferId()!, { line: 1, column: 13 });
    comp.editorFocused.set(true);

    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;

    // Type 'a' -> debounce starts, nothing requested before 120 ms.
    textarea.value = 'a';
    textarea.dispatchEvent(new Event('input'));
    await vi.advanceTimersByTimeAsync(80);
    expect(requests).toHaveLength(0);

    // Advance past 120 ms -> request 1 fires.
    await vi.advanceTimersByTimeAsync(60);
    expect(requests).toHaveLength(1);
    const firstReq = requests[0]!;
    expect(firstReq.signal.aborted).toBe(false);

    // Type ' + ' BEFORE request 1 resolves -> request 1 must abort immediately!
    textarea.value = ' + ';
    textarea.dispatchEvent(new Event('input'));
    await vi.advanceTimersByTimeAsync(10);
    expect(firstReq.signal.aborted).toBe(true);
    expect(cancelledIds).toContain(firstReq.req.requestId);

    // Stale resolution from request 1 must NOT render ghost text.
    resolvers[0]?.([{ text: 'STALE_GHOST' }]);
    await vi.advanceTimersByTimeAsync(10);
    expect(comp.activeGhostText()).toBeNull();

    // Advance debounce -> request 2 fires and resolves cleanly.
    await vi.advanceTimersByTimeAsync(130);
    expect(requests).toHaveLength(2);
    resolvers[1]?.([{ text: 'b;\nreturn sum;' }]);
    await vi.advanceTimersByTimeAsync(10);
    fixture.detectChanges();

    expect(comp.activeGhostText()).toBe('b;\nreturn sum;');
  });

  it('renders multi-line ghost text with hint chip and supports word accept, line accept, Alt+]/Alt+[ cycling, Tab full accept, and Escape dismiss', async () => {
    vi.useFakeTimers();
    const editorBackend = new InMemoryEditorBackend();
    const candidates: readonly EditorInlineCompletion[] = [
      { text: 'computeTotal(items) {\n  return items.length;\n}', model: 'qwen2.5-coder:1.5b' },
      { text: 'calculateSum(values) {\n  return 0;\n}', model: 'qwen2.5-coder:1.5b' },
    ];

    const provider = createAsyncGhostProvider({
      provideInlineCompletionsAsync: async () => candidates,
    });

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
      ],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('autoPopupEnabled', false);
    fixture.componentRef.setInput('inlineCompletionDelayMs', 40);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'sum.ts', path: '/repo/sum.ts', language: 'typeScript', text: 'function' },
    ]);
    fixture.detectChanges();
    await comp.ready;
    const bufId = comp.activeBufferId()!;
    await editorBackend.setCaret(bufId, { line: 1, column: 9 });
    comp.editorFocused.set(true);

    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;

    // Trigger inline completion by typing a space.
    textarea.value = ' ';
    textarea.dispatchEvent(new Event('input'));
    await vi.advanceTimersByTimeAsync(80);
    fixture.detectChanges();

    // Verify multi-line DOM rendering: line 1 inline + lines 2..N in .se-ghost-block + hint chip.
    const inlineEl = fixture.nativeElement.querySelector('.se-ghost-text') as HTMLElement | null;
    const blockLines = fixture.nativeElement.querySelectorAll('.se-ghost-block-line');
    const chipEl = fixture.nativeElement.querySelector('.se-ghost-hint-chip') as HTMLElement | null;
    expect(inlineEl?.textContent).toBe('computeTotal(items) {');
    expect(blockLines.length).toBe(2);
    expect(blockLines[0]?.textContent).toBe('  return items.length;');
    expect(chipEl?.textContent).toContain('Tab · Alt+→ word · Esc');
    expect(chipEl?.textContent).toContain('1/2');

    // Alt+] cycles to candidate 2; Alt+[ cycles back to candidate 1.
    textarea.dispatchEvent(
      new KeyboardEvent('keydown', { key: ']', code: 'BracketRight', altKey: true, bubbles: true }),
    );
    fixture.detectChanges();
    expect(comp.activeGhostText()).toBe('calculateSum(values) {\n  return 0;\n}');
    expect(comp.ghostHintLabel()).toContain('2/2');

    textarea.dispatchEvent(
      new KeyboardEvent('keydown', { key: '[', code: 'BracketLeft', altKey: true, bubbles: true }),
    );
    fixture.detectChanges();
    expect(comp.activeGhostText()).toBe('computeTotal(items) {\n  return items.length;\n}');

    // Alt+ArrowRight accepts next word ('computeTotal') and keeps remaining ghost text!
    textarea.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'ArrowRight', altKey: true, bubbles: true }),
    );
    await vi.advanceTimersByTimeAsync(20);
    fixture.detectChanges();
    expect(await editorBackend.getBufferText(bufId)).toBe('function computeTotal');
    expect(comp.activeGhostText()).toBe('(items) {\n  return items.length;\n}');

    // Alt+End accepts rest of line 1 ('(items) {') and keeps remaining lines 2..3!
    textarea.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'End', altKey: true, bubbles: true }),
    );
    await vi.advanceTimersByTimeAsync(20);
    fixture.detectChanges();
    expect(await editorBackend.getBufferText(bufId)).toBe('function computeTotal(items) {');
    expect(comp.activeGhostText()).toBe('\n  return items.length;\n}');

    // Tab accepts the remaining ghost text completely.
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    await vi.advanceTimersByTimeAsync(20);
    fixture.detectChanges();
    expect(await editorBackend.getBufferText(bufId)).toBe(
      'function computeTotal(items) {\n  return items.length;\n}',
    );
    expect(comp.activeGhostText()).toBeNull();

    // Trigger again and verify Escape dismisses ghost text cleanly.
    textarea.value = ' ';
    textarea.dispatchEvent(new Event('input'));
    await vi.advanceTimersByTimeAsync(80);
    fixture.detectChanges();
    expect(comp.activeGhostText()).not.toBeNull();

    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    fixture.detectChanges();
    expect(comp.activeGhostText()).toBeNull();
  });

  it('slices active ghost text in 0 ms when user types matching prefix characters without issuing a new request', async () => {
    vi.useFakeTimers();
    const editorBackend = new InMemoryEditorBackend();
    let callCount = 0;
    const provider = createAsyncGhostProvider({
      provideInlineCompletionsAsync: async () => {
        callCount += 1;
        return [{ text: 'reduce((a, b) => a + b, 0);' }];
      },
    });

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
      ],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('autoPopupEnabled', false);
    fixture.componentRef.setInput('inlineCompletionDelayMs', 40);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'cont.ts', path: '/repo/cont.ts', language: 'typeScript', text: 'items' },
    ]);
    fixture.detectChanges();
    await comp.ready;
    await editorBackend.setCaret(comp.activeBufferId()!, { line: 1, column: 6 });
    comp.editorFocused.set(true);

    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;

    // Type '.' to trigger initial completion.
    textarea.value = '.';
    textarea.dispatchEvent(new Event('input'));
    await vi.advanceTimersByTimeAsync(80);
    fixture.detectChanges();
    expect(callCount).toBe(1);
    expect(comp.activeGhostText()).toBe('reduce((a, b) => a + b, 0);');

    // Type 'r', 'e', 'd' matching the ghost prefix -> sliced immediately with ZERO extra requests!
    for (const ch of ['r', 'e', 'd']) {
      textarea.value = ch;
      textarea.dispatchEvent(new Event('input'));
      await vi.advanceTimersByTimeAsync(10);
    }
    await vi.advanceTimersByTimeAsync(80);
    fixture.detectChanges();
    expect(callCount).toBe(1);
    expect(comp.activeGhostText()).toBe('uce((a, b) => a + b, 0);');
  });

  it('enforces Tab priority: Completion Popup takes precedence over Ghost Text', async () => {
    vi.useFakeTimers();
    const editorBackend = new InMemoryEditorBackend();
    const provider = createAsyncGhostProvider({
      provideInlineCompletionsAsync: async () => [{ text: 'GhostSuggestion()' }],
      completionItems: [{ label: 'fetchData', kind: 'function', insertText: 'fetchData' }],
    });

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
      ],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('autoPopupEnabled', false);
    fixture.componentRef.setInput('inlineCompletionDelayMs', 20);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'prio.ts', path: '/repo/prio.ts', language: 'typeScript', text: 'fet' },
    ]);
    fixture.detectChanges();
    await comp.ready;
    const bufId = comp.activeBufferId()!;
    await editorBackend.setCaret(bufId, { line: 1, column: 4 });
    comp.editorFocused.set(true);

    // Open completion popup manually -> ghost text must be suppressed and Tab accepts popup item.
    await comp.triggerCompletions({ triggerKind: 1 });
    await vi.advanceTimersByTimeAsync(40);
    fixture.detectChanges();

    expect(comp.completionOpen()).toBe(true);
    expect(comp.activeGhostText()).toBeNull();

    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    await vi.advanceTimersByTimeAsync(20);

    expect(await editorBackend.getBufferText(bufId)).toBe('fetchData');
  });

  it('never returns hardcoded demo ghost strings when unconfigured or disabled', async () => {
    const def: EditorIntelligenceProvider = new DefaultEditorIntelligenceProvider();
    expect(
      def.provideGhostCompletion('export function', 'typeScript', { line: 1, column: 16 }),
    ).toBeNull();
    expect(def.provideGhostCompletion('if (', 'typeScript', { line: 1, column: 5 })).toBeNull();
    expect(def.provideGhostCompletion('pub fn', 'rust', { line: 1, column: 7 })).toBeNull();

    TestBed.configureTestingModule({});
    const ai = TestBed.inject(AiAssistantService);
    const lspIntel = TestBed.inject(LspEditorIntelligenceProvider);
    const lspProvider: EditorIntelligenceProvider = lspIntel;

    expect(
      lspProvider.provideGhostCompletion('export function', 'typeScript', { line: 1, column: 16 }),
    ).toBeNull();

    ai.setInlineCompletionMode('disabled');
    const controller = new AbortController();
    const disabledItems = await lspIntel.provideInlineCompletionsAsync(
      {
        requestId: 'req-disabled',
        bufferId: 'b1',
        filePath: 'src/a.ts',
        language: 'typeScript',
        prefix: 'export function',
        suffix: '',
        position: { line: 1, column: 16 },
        multiline: true,
        maxCandidates: 1,
      },
      controller.signal,
    );
    expect(disabledItems).toEqual([]);
  });

  it('wires TauriAiBackend IPC contracts for ai_inline_completion, ai_cancel_inline_completion, and ai_detect_local_fim_models', async () => {
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];

    g.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      invoke: async (cmd, args) => {
        calls.push({ cmd, args });
        if (cmd === 'ai_inline_completion') {
          return {
            requestId: 'req-ipc-1',
            candidates: [
              {
                text: 'return x * 2;',
                displayText: 'return x * 2;',
                providerLabel: 'Local FIM (Ollama)',
                model: 'qwen2.5-coder:1.5b',
                fromCache: false,
              },
            ],
            cancelled: false,
            fromCache: false,
            excludedByIgnore: false,
            redactedSecrets: 0,
            latencyMs: 18,
          };
        }
        if (cmd === 'ai_detect_local_fim_models') {
          return [
            {
              name: 'qwen2.5-coder:1.5b',
              family: 'qwen2',
              sizeBytes: 980_000_000,
              supportsNativeFim: true,
              recommended: true,
            },
          ];
        }
        return null;
      },
    };

    const backend = new TauriAiBackend();
    TestBed.configureTestingModule({
      providers: [{ provide: AI_BACKEND_API, useValue: backend }],
    });
    const ai = TestBed.inject(AiAssistantService);

    const models = await ai.detectLocalFimModels('http://127.0.0.1:11434');
    expect(models).toHaveLength(1);
    expect(models[0]?.name).toBe('qwen2.5-coder:1.5b');
    expect(calls.some((c) => c.cmd === 'ai_detect_local_fim_models')).toBe(true);

    const resp = await ai.requestInlineCompletion({
      requestId: 'req-ipc-1',
      bufferId: 'buf-1',
      filePath: 'src/math.ts',
      language: 'typeScript',
      prefix: 'function dbl(x: number) { ',
      suffix: ' }',
    });
    expect(resp.candidates).toHaveLength(1);
    expect(resp.candidates[0]?.text).toBe('return x * 2;');
    expect(calls.some((c) => c.cmd === 'ai_inline_completion')).toBe(true);

    await ai.cancelInlineCompletion('req-ipc-1');
    expect(
      calls.some(
        (c) => c.cmd === 'ai_cancel_inline_completion' && c.args?.['requestId'] === 'req-ipc-1',
      ),
    ).toBe(true);
  });

  it('registers all 4 inline completion actions in ActionCatalogService with zero keymap conflicts across all 3 presets', () => {
    TestBed.configureTestingModule({});
    const catalog = TestBed.inject(ActionCatalogService);
    const dispatcher = TestBed.inject(KeyboardDispatcherService);
    dispatcher.resetAllOverrides();

    const ids = new Set(catalog.actions().map((a) => a.id));
    for (const actionId of [
      'code.acceptInlineWord',
      'code.acceptInlineLine',
      'code.nextInlineCompletion',
      'code.prevInlineCompletion',
    ]) {
      expect(ids.has(actionId), `missing action ${actionId}`).toBe(true);
    }

    for (const profile of ['webstorm-macos', 'webstorm-win-linux', 'vscode'] as const) {
      dispatcher.setProfile(profile);
      const conflicts = dispatcher.conflicts();
      const inlineConflicts = conflicts.filter((c) =>
        c.actionIds.some((id) =>
          [
            'code.acceptInlineWord',
            'code.acceptInlineLine',
            'code.nextInlineCompletion',
            'code.prevInlineCompletion',
          ].includes(id),
        ),
      );
      expect(inlineConflicts, `keymap conflicts in ${profile}`).toEqual([]);
    }
  });
});
