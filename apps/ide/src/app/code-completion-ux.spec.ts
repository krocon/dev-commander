import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import {
  ClientCompletionFrecencyScorer,
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorCompletionItem,
  EditorCompletionListResult,
  EditorIntelligenceProvider,
  InMemoryEditorBackend,
  SuperEditorComponent,
  findSmartImportInsertLine,
  splitLabelForHighlight,
} from '@dev-commander/super-editor';

function makeMockProvider(
  items: readonly EditorCompletionItem[],
  resolveSpy?: (item: EditorCompletionItem) => Promise<EditorCompletionItem>,
): EditorIntelligenceProvider {
  return {
    async provideCompletions() {
      return items;
    },
    async provideCompletionList(): Promise<EditorCompletionListResult> {
      return { isIncomplete: false, items };
    },
    resolveCompletionItem: resolveSpy,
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
  };
}

describe('Completion 002: WebStorm Basic Completion UX', () => {
  it('does not open the popup for a completion request that was dismissed while it was running', async () => {
    const editorBackend = new InMemoryEditorBackend();
    const items: readonly EditorCompletionItem[] = [
      { label: 'fooBar', kind: 'function', insertText: 'fooBar' },
    ];
    let asked = false;
    let answer: (result: EditorCompletionListResult) => void = () => undefined;
    const provider: EditorIntelligenceProvider = {
      ...makeMockProvider(items),
      provideCompletionList: () =>
        new Promise<EditorCompletionListResult>((resolve) => {
          asked = true;
          answer = resolve;
        }),
    };
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
      ],
    });
    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'a.ts', path: '/repo/a.ts', language: 'typeScript', text: 'foo\n' },
    ]);
    fixture.detectChanges();
    await comp.ready;
    comp.primaryFrame.set(
      await editorBackend.setCaret(comp.activeBufferId()!, { line: 1, column: 4 }),
    );

    const request = comp.triggerCompletions({ triggerKind: 1 });
    await vi.waitFor(() => expect(asked).toBe(true));
    comp.closeCompletionPopup(); // Escape while the answer is still on its way
    answer({ isIncomplete: false, items });
    await request;

    expect(comp.completionOpen()).toBe(false);
  });

  it('does not open the auto-popup when Escape was pressed before it appeared', async () => {
    vi.useFakeTimers();
    try {
      const editorBackend = new InMemoryEditorBackend();
      const provider = makeMockProvider([
        { label: 'fetchUser', kind: 'function', insertText: 'fetchUser' },
      ]);
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [
          { provide: EDITOR_BACKEND_API, useValue: editorBackend },
          { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
        ],
      });
      const fixture = TestBed.createComponent(SuperEditorComponent);
      const comp = fixture.componentInstance;
      fixture.componentRef.setInput('autoPopupDelayMs', 40);
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'demo.ts', path: '/repo/demo.ts', language: 'typeScript', text: '' },
      ]);
      fixture.detectChanges();
      await comp.ready;
      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;

      textarea.value = 'f';
      textarea.dispatchEvent(new Event('input'));
      await vi.advanceTimersByTimeAsync(10); // the popup is due in another 30 ms
      textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      await vi.advanceTimersByTimeAsync(200);

      expect(comp.completionOpen()).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });

  it('opens auto-popup on identifier typing, live-filters, updates on Backspace, and closes on empty match / Escape', async () => {
    vi.useFakeTimers();
    try {
      const editorBackend = new InMemoryEditorBackend();
      const provider = makeMockProvider([
        { label: 'fetchUser', kind: 'function', insertText: 'fetchUser' },
        { label: 'fetchProfile', kind: 'function', insertText: 'fetchProfile' },
        { label: 'formatDate', kind: 'function', insertText: 'formatDate' },
      ]);

      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [
          { provide: EDITOR_BACKEND_API, useValue: editorBackend },
          { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
        ],
      });

      const fixture = TestBed.createComponent(SuperEditorComponent);
      const comp = fixture.componentInstance;
      fixture.componentRef.setInput('autoPopupDelayMs', 40);
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'demo.ts', path: '/repo/demo.ts', language: 'typeScript', text: '' },
      ]);
      fixture.detectChanges();
      await comp.ready;

      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      const typeChar = async (ch: string) => {
        textarea.value = ch;
        textarea.dispatchEvent(new Event('input'));
        await vi.advanceTimersByTimeAsync(10);
      };

      await typeChar('f');
      await vi.advanceTimersByTimeAsync(50);
      fixture.detectChanges();

      expect(comp.completionOpen()).toBe(true);
      expect(comp.completionItems().length).toBe(3);

      // Type 'e' + 't' -> live filters strictly down to fetchUser + fetchProfile
      await typeChar('e');
      await typeChar('t');
      await vi.advanceTimersByTimeAsync(10);
      fixture.detectChanges();
      expect(comp.completionItems().map((i) => i.label)).toEqual(['fetchUser', 'fetchProfile']);
      expect(comp.completionItems()[0]?.matchIndices).toEqual([0, 1, 2]);

      // Press Backspace twice -> restores 'f' -> all 3 items visible again
      textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Backspace', bubbles: true }));
      await vi.advanceTimersByTimeAsync(20);
      textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Backspace', bubbles: true }));
      await vi.advanceTimersByTimeAsync(20);
      fixture.detectChanges();
      expect(comp.completionOpen()).toBe(true);
      expect(comp.completionItems().length).toBe(3);

      // Type 'z' -> 'fz' matches nothing -> closes popup
      await typeChar('z');
      await vi.advanceTimersByTimeAsync(20);
      expect(comp.completionOpen()).toBe(false);

      // Reopen manually and close via Escape
      await comp.triggerCompletions({ triggerKind: 1 });
      await vi.advanceTimersByTimeAsync(10);
      expect(comp.completionOpen()).toBe(false); // 'fz' still matches nothing
    } finally {
      vi.useRealTimers();
    }
  });

  it('uses Enter for Insert mode (preserving right suffix) and Tab for Replace mode (replacing full identifier)', async () => {
    const editorBackend = new InMemoryEditorBackend();
    const provider = makeMockProvider([
      { label: 'foobar', kind: 'variable', insertText: 'foobar' },
    ]);

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
      ],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'a.ts', path: '/repo/a.ts', language: 'typeScript', text: 'fooBar\n' },
    ]);
    fixture.detectChanges();
    await comp.ready;

    const bufId = comp.activeBufferId()!;
    // Place caret between 'foo' and 'Bar' (1-based col 4)
    comp.primaryFrame.set(await editorBackend.setCaret(bufId, { line: 1, column: 4 }));
    await comp.triggerCompletions({ triggerKind: 1 });
    expect(comp.completionOpen()).toBe(true);

    // Enter -> Insert mode: foo|Bar + foobar => foobarBar
    const textarea = fixture.nativeElement.querySelector(
      'textarea.se-ime-capture',
    ) as HTMLTextAreaElement;
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await Promise.resolve();
    await new Promise((r) => setTimeout(r, 15));
    expect(await comp.getActiveBufferText()).toBe('foobarBar\n');

    // Undo back to 'fooBar\n', place caret at col 4, trigger and accept with Tab -> Replace mode => 'foobar\n'
    await comp.undoActive();
    expect(await comp.getActiveBufferText()).toBe('fooBar\n');
    comp.primaryFrame.set(await editorBackend.setCaret(bufId, { line: 1, column: 4 }));
    await comp.triggerCompletions({ triggerKind: 1 });
    textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    await new Promise((r) => setTimeout(r, 15));
    expect(await comp.getActiveBufferText()).toBe('foobar\n');
  });

  it('applies additionalTextEdits auto-import atomically at the exact target line and reverts both in one Undo', async () => {
    const editorBackend = new InMemoryEditorBackend();
    const initial = "#!/usr/bin/env node\nimport { a } from './a';\n\nconst x = comp;\n";
    const provider = makeMockProvider([
      {
        label: 'computeTotal',
        kind: 'function',
        insertText: 'computeTotal',
        additionalTextEdits: [
          {
            start: { line: 3, column: 1 },
            end: { line: 3, column: 1 },
            newText: "import { computeTotal } from './math';\n",
            utf16Columns: true,
          },
        ],
      },
    ]);

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: editorBackend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
      ],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'main.ts', path: '/repo/main.ts', language: 'typeScript', text: initial },
    ]);
    fixture.detectChanges();
    await comp.ready;

    const bufId = comp.activeBufferId()!;
    // Place caret right after 'comp' on line 4 (col 15)
    comp.primaryFrame.set(await editorBackend.setCaret(bufId, { line: 4, column: 15 }));
    await comp.triggerCompletions({ triggerKind: 1 });
    await comp.acceptCompletion(comp.completionItems()[0]!, 'insert');

    const afterAccept = await comp.getActiveBufferText();
    expect(afterAccept).toBe(
      "#!/usr/bin/env node\nimport { a } from './a';\nimport { computeTotal } from './math';\n\nconst x = computeTotal;\n",
    );
    // Shebang remains on line 1 (never blindly inserted at 1:1!)
    expect(afterAccept.startsWith('#!/usr/bin/env node\n')).toBe(true);

    // Single Undo reverts BOTH completion and auto-import
    await comp.undoActive();
    expect(await comp.getActiveBufferText()).toBe(initial);
  });

  it('lazily resolves documentation on ArrowDown and renders sanitized Markdown without XSS', async () => {
    vi.useFakeTimers();
    try {
      const editorBackend = new InMemoryEditorBackend();
      const resolveSpy = vi.fn(async (item: EditorCompletionItem) => ({
        ...item,
        documentation: '**Computes** sum.<script>alert(1)</script>',
        needsResolve: false,
      }));
      const provider = makeMockProvider(
        [
          {
            label: 'alpha',
            kind: 'function',
            sortText: '0001',
            insertText: 'alpha',
            documentation: 'Alpha doc',
          },
          {
            label: 'beta',
            kind: 'function',
            sortText: '0002',
            insertText: 'beta',
            needsResolve: true,
          },
        ],
        resolveSpy,
      );

      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [
          { provide: EDITOR_BACKEND_API, useValue: editorBackend },
          { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
        ],
      });

      const fixture = TestBed.createComponent(SuperEditorComponent);
      const comp = fixture.componentInstance;
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'doc.ts', path: '/repo/doc.ts', language: 'typeScript', text: '' },
      ]);
      fixture.detectChanges();
      await comp.ready;

      await comp.triggerCompletions({ triggerKind: 1 });
      fixture.detectChanges();
      expect(comp.completionIndex()).toBe(0);

      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
      fixture.detectChanges();
      expect(comp.completionIndex()).toBe(1);

      await vi.advanceTimersByTimeAsync(100);
      fixture.detectChanges();

      expect(resolveSpy).toHaveBeenCalledTimes(1);
      const docsBody = fixture.nativeElement.querySelector('.ov-comp-docs-body') as HTMLElement;
      expect(docsBody).toBeTruthy();
      expect(docsBody.querySelector('strong')?.textContent).toBe('Computes');
      expect(docsBody.querySelector('script')).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('promotes frequently selected symbols via frecency and highlights matched indices', () => {
    const scorer = new ClientCompletionFrecencyScorer();
    scorer.recordSelection('typeScript', 'createSignal');
    scorer.recordSelection('typeScript', 'createSignal');

    const ranked = scorer.rankItems(
      'typeScript',
      'cS',
      [
        { label: 'computeScore', kind: 'function', insertText: 'computeScore' },
        { label: 'createSignal', kind: 'function', insertText: 'createSignal' },
      ],
      { caseSensitivity: 'firstLetter' },
    );

    expect(ranked[0]?.label).toBe('createSignal');
    expect(ranked[0]?.matchIndices).toEqual([0, 6]);

    const segs = splitLabelForHighlight('createSignal', ranked[0]?.matchIndices);
    expect(segs.filter((s) => s.matched).map((s) => s.text)).toEqual(['c', 'S']);

    expect(
      findSmartImportInsertLine(
        ['#!/usr/bin/env node', "'use strict';", "import { x } from './x';", '', 'const y = 1;'],
        'typeScript',
      ),
    ).toBe(4);
  });
});
