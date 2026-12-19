import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import {
  DIFF_BACKEND_API,
  FileCompareComponent,
  InMemoryDiffBackend,
} from '@dev-commander/file-compare';
import {
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorFontMetricsCache,
  EditorIntelligenceProvider,
  InMemoryEditorBackend,
  SuperEditorComponent,
  ViewportFrame,
  buildAccessibleDiffAnnouncement,
  buildCompletionAnnouncement,
  buildLineContextAnnouncement,
  buildScreenReaderTextareaState,
  charColToVisualColMeasured,
  extractTextareaInputDelta,
  pixelOffsetToColumn,
  pixelOffsetToColumnMeasured,
  textareaSelectionToEditorRange,
} from '@dev-commander/super-editor';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { SettingsStoreService } from '@dev-commander/ide-workbench/settings';

async function flushMicrotasks(rounds = 8): Promise<void> {
  for (let i = 0; i < rounds; i += 1) {
    await Promise.resolve();
  }
}

async function waitMs(ms = 35): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, ms));
}

describe('Prompt 022: Editor Accessibility, Bidi/Text Correctness, Font Metrics, Spellcheck & Vim Mode', () => {
  describe('A. Screenreader Support, Synchronized Textarea, Live Regions & Popup ARIA', () => {
    it('mirrors a synchronized caret window into hidden <textarea> with exact UTF-16 selectionStart/selectionEnd and expands window in Screen Reader Mode', async () => {
      const lines = Array.from(
        { length: 60 },
        (_, idx) => `const line${idx + 1} = "val${idx + 1}";`,
      );
      lines[9] = 'const emoji😀 = "ok";';
      const text = lines.join('\n');

      const backend = new InMemoryEditorBackend();
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });

      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'sample.ts', path: '/workspace/sample.ts', text },
      ]);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      await flushMicrotasks();

      const editor = fixture.componentInstance;
      const bufId = editor.activeBufferId()!;

      // Move caret to line 10, column 13 (right after emoji 😀 which is 2 UTF-16 code units)
      const movedFrame = await backend.setCaret(bufId, { line: 10, column: 13 });
      editor.primaryFrame.set(movedFrame);
      fixture.detectChanges();
      await flushMicrotasks();

      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      expect(textarea).toBeTruthy();
      expect(textarea.getAttribute('role')).toBe('textbox');
      expect(textarea.getAttribute('aria-multiline')).toBe('true');

      // Normal mode: ±3 lines around line 10 => lines 7..13 (7 lines)
      const normalLines = textarea.value.split('\n');
      expect(normalLines.length).toBe(7);
      expect(normalLines[0]).toBe(lines[6]);
      expect(normalLines[3]).toBe(lines[9]);

      // Verify exact UTF-16 offset after surrogate pair 😀:
      // 'const emoji' (11) + '😀' (2 UTF-16 units) = 13 within line 10
      const prefixBeforeLine10 = normalLines.slice(0, 3).join('\n').length + 1;
      expect(textarea.selectionStart).toBe(prefixBeforeLine10 + 13);
      expect(textarea.selectionEnd).toBe(prefixBeforeLine10 + 13);

      // Select "ok" on line 10 (columns 17..19 -> UTF-16 indices 18..20 because of emoji)
      const selFrame = await backend.setSelection(
        bufId,
        { line: 10, column: 17 },
        { line: 10, column: 19 },
      );
      editor.primaryFrame.set(selFrame);
      fixture.detectChanges();
      await flushMicrotasks();
      expect(textarea.value.slice(textarea.selectionStart, textarea.selectionEnd)).toBe('ok');

      // Switch to Screen Reader Optimized Mode -> window expands to ±25 lines, word wrap on, minimap hidden
      fixture.componentRef.setInput('screenReaderPreference', 'on');
      fixture.componentRef.setInput('minimapEnabled', true);
      fixture.detectChanges();
      await flushMicrotasks();

      expect(editor.effectiveScreenReaderMode()).toBe(true);
      expect(editor.effectiveWordWrap()).toBe(true);
      expect(editor.minimapVisible()).toBe(false);
      expect((fixture.nativeElement as HTMLElement).getAttribute('data-screen-reader')).toBe(
        'true',
      );

      // Expanded window covers far more than 7 lines (lines 1..35 within viewport)
      const srLines = textarea.value.split('\n');
      expect(srLines.length).toBeGreaterThan(15);
    });

    it('extracts clean input deltas and maps textarea selection back to editor positions', () => {
      const frame: ViewportFrame = {
        firstLine: 1,
        firstCol: 0,
        totalLines: 3,
        caret: { line: 2, column: 6 },
        carets: [{ anchor: { line: 2, column: 6 }, head: { line: 2, column: 6 } }],
        dirty: false,
        language: 'typeScript',
        lineEnding: 'lf',
        encoding: 'utf8',
        indentStyle: { useTabs: false, size: 2 },
        tabSize: 2,
        readOnly: false,
        lines: [
          { lineNumber: 1, text: 'alpha', displayWidth: 5 },
          { lineNumber: 2, text: 'hello world', displayWidth: 11 },
          { lineNumber: 3, text: 'omega', displayWidth: 5 },
        ],
        spans: [[], [], []],
        decorations: [],
        colors: [],
      };
      const state = buildScreenReaderTextareaState(frame, false);
      expect(state.value).toBe('alpha\nhello world\nomega');
      expect(state.selectionStart).toBe(11);
      expect(state.selectionEnd).toBe(11);

      const deltaInsert = extractTextareaInputDelta(
        state,
        'alpha\nhello! world\nomega',
        'insertText',
        '!',
      );
      expect(deltaInsert).toEqual({ kind: 'insert', text: '!' });

      // Chromium/Blink emits `{ inputType: 'insertText', data: null }` for `\n` inside
      // multi-line `Input.insertText` after the textarea value was restored.
      const deltaBlinkNewline = extractTextareaInputDelta(state, state.value, 'insertText', null);
      expect(deltaBlinkNewline).toEqual({ kind: 'insert', text: '\n' });

      const deltaDelete = extractTextareaInputDelta(
        state,
        'alpha\nhell world\nomega',
        'deleteContentBackward',
        null,
      );
      expect(deltaDelete).toEqual({ kind: 'deleteBackward', text: '' });

      // Map selection "world" (UTF-16 offsets 12..17) back to line 2 cols 7..12
      const mapped = textareaSelectionToEditorRange(state, 12, 17);
      expect(mapped).toEqual({
        anchor: { line: 2, column: 7 },
        head: { line: 2, column: 12 },
      });
    });

    it('announces diagnostics, fold toggles, breakpoints, git hunks, completion items, and inline suggestions via aria-live', async () => {
      const ctxMsg = buildLineContextAnnouncement({
        lineNumber: 12,
        column: 3,
        lineText: 'const x = foo;',
        includeLineText: true,
        diagnostic: { lineNumber: 12, severity: 'error', message: 'Cannot find name foo' },
        foldState: 'collapsed',
        foldedLineCount: 8,
        breakpoint: { lineNumber: 12, kind: 'line', enabled: true },
        gitHunk: { startLine: 12, endLine: 12, kind: 'modified', originalLines: ['const x = 0;'] },
        hasInlineSuggestion: true,
        hasNextEdit: true,
      });
      expect(ctxMsg).toContain('Line 12');
      expect(ctxMsg).toContain('error on line 12: Cannot find name foo');
      expect(ctxMsg).toContain('Fold collapsed on line 12, 8 lines hidden');
      expect(ctxMsg).toContain('Breakpoint on line 12');
      expect(ctxMsg).toContain('Git modified hunk');
      expect(ctxMsg).toContain('Inline suggestion available');
      expect(ctxMsg).toContain('Next edit prediction available');

      const compMsg = buildCompletionAnnouncement(
        [
          { label: 'map', kind: 'method', detail: '(fn) => T[]', insertText: 'map' },
          { label: 'filter', kind: 'method', detail: '(fn) => T[]', insertText: 'filter' },
        ],
        0,
      );
      expect(compMsg).toContain('map');
      expect(compMsg).toContain('method');
      expect(compMsg).toContain('1 of 2');

      const backend = new InMemoryEditorBackend();
      const mockIntel: Partial<EditorIntelligenceProvider> = {
        provideCompletions: vi.fn(async () => [
          { label: 'console', kind: 'variable' as const, detail: 'Console', insertText: 'console' },
          { label: 'const', kind: 'keyword' as const, detail: 'keyword', insertText: 'const' },
        ]),
        provideHover: vi.fn(async () => ({
          symbol: 'console',
          signature: 'var console: Console',
          documentation: 'Standard output',
          lineNumber: 1,
          column: 1,
        })),
        provideSignatureHelp: vi.fn(async () => ({
          activeSignature: 0,
          activeParameter: 0,
          signatures: [
            {
              label: 'log(msg: string): void',
              parameters: ['msg: string'],
            },
          ],
        })),
        provideCodeActions: vi.fn(async () => []),
        provideCodeLenses: vi.fn(() => []),
        provideInlayHints: vi.fn(() => []),
        provideGhostCompletion: vi.fn(() => null),
        providePeekLocations: vi.fn(async () => [
          {
            filePath: '/workspace/lib.ts',
            line: 4,
            column: 1,
            previewLine: 'export function demo() {}',
            symbolName: 'demo',
            snippetLines: [{ lineNumber: 4, text: 'export function demo() {}' }],
          },
        ]),
      };

      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [
          { provide: EDITOR_BACKEND_API, useValue: backend },
          { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: mockIntel },
        ],
      });

      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        {
          title: 'a11y.ts',
          path: '/workspace/a11y.ts',
          text: 'function demo() {\n  console.log("hi");\n}\n',
        },
      ]);
      fixture.componentRef.setInput('inlineDiagnostics', [
        { lineNumber: 2, severity: 'error', message: 'Unexpected console statement' },
      ]);
      fixture.componentRef.setInput('breakpoints', [
        { lineNumber: 2, kind: 'line', enabled: true },
      ]);
      fixture.componentRef.setInput('gitHunks', [
        { startLine: 2, endLine: 2, kind: 'modified', originalLines: ['  console.log("old");'] },
      ]);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      await flushMicrotasks();

      const editor = fixture.componentInstance;
      const bufId = editor.activeBufferId()!;
      const f2 = await backend.setCaret(bufId, { line: 2, column: 3 });
      editor.primaryFrame.set(f2);
      fixture.detectChanges();

      // Explicit Read Current Line & Read Diagnostics commands
      const spokenLine = editor.readCurrentLineAloud();
      expect(spokenLine).toContain('Line 2');
      expect(spokenLine).toContain('console.log');
      expect(spokenLine).toContain('Breakpoint');
      expect(spokenLine).toContain('Git modified');

      const spokenDiag = editor.readCurrentLineDiagnosticsAloud();
      expect(spokenDiag).toContain('Unexpected console statement');

      // Fold toggle announcement
      editor.toggleFold(new MouseEvent('click'), 1);
      fixture.detectChanges();
      const livePolite = fixture.nativeElement.querySelector('#se-live-polite') as HTMLElement;
      expect(livePolite.textContent).toContain('Fold collapsed on line 1');

      // Popup ARIA: completion listbox + aria-activedescendant
      await editor.triggerCompletions();
      fixture.detectChanges();
      await fixture.whenStable();
      await waitMs(110);
      fixture.detectChanges();
      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      const listbox = fixture.nativeElement.querySelector('#dc-comp-listbox');
      expect(listbox?.getAttribute('role')).toBe('listbox');
      expect(textarea.getAttribute('aria-controls')).toBe('dc-comp-listbox');
      expect(textarea.getAttribute('aria-activedescendant')).toBe('dc-comp-opt-0');
      expect(livePolite.textContent).toContain('1 of 2');

      // Hover & Signature Help tooltips + Peek dialog
      editor.hoverCard.set({
        symbol: 'console',
        signature: 'var console: Console',
        documentation: 'Standard output',
        lineNumber: 2,
        column: 3,
      });
      editor.signatureHelp.set({
        activeSignature: 0,
        activeParameter: 0,
        signatures: [{ label: 'log(msg: string)', parameters: ['msg: string'] }],
      });
      await editor.openPeekDefinition('definition');
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      expect(fixture.nativeElement.querySelector('.se-hover-card')?.getAttribute('role')).toBe(
        'tooltip',
      );
      expect(
        fixture.nativeElement.querySelector('#dc-sig-help-tooltip')?.getAttribute('role'),
      ).toBe('tooltip');
      const peekZone = fixture.nativeElement.querySelector('.ov-peek');
      expect(peekZone?.getAttribute('role')).toBe('dialog');
      expect(peekZone?.getAttribute('aria-labelledby')).toBe('dc-peek-title');
      const peekList = fixture.nativeElement.querySelector('.ov-peek-refs');
      expect(peekList?.getAttribute('role')).toBe('listbox');
      expect(peekList?.getAttribute('aria-activedescendant')).toBe('dc-peek-ref-0');
    });

    it('toggles Tab Moves Focus (avoiding keyboard trap) and opens native Accessibility Help Dialog on Alt+F1', async () => {
      const backend = new InMemoryEditorBackend();
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });

      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'tab.ts', path: '/workspace/tab.ts', text: 'const x = 1;\n' },
      ]);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      await flushMicrotasks();

      const editor = fixture.componentInstance;
      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;

      // Default: Tab is captured by editor to indent
      const tabIndentEv = new KeyboardEvent('keydown', { key: 'Tab', cancelable: true });
      textarea.dispatchEvent(tabIndentEv);
      expect(tabIndentEv.defaultPrevented).toBe(true);

      // Ctrl+Shift+M toggles Tab Moves Focus on
      const toggleEv = new KeyboardEvent('keydown', {
        key: 'M',
        ctrlKey: true,
        shiftKey: true,
        cancelable: true,
      });
      textarea.dispatchEvent(toggleEv);
      fixture.detectChanges();
      expect(editor.tabFocusMode()).toBe(true);
      expect(
        fixture.nativeElement.querySelector('[data-testid="se-tab-focus-badge"]'),
      ).toBeTruthy();

      // Now Tab is NOT prevented so focus leaves the editor cleanly
      const tabFocusEv = new KeyboardEvent('keydown', { key: 'Tab', cancelable: true });
      textarea.dispatchEvent(tabFocusEv);
      expect(tabFocusEv.defaultPrevented).toBe(false);

      // Alt+F1 opens native <dialog> Accessibility Help Dialog
      const helpEv = new KeyboardEvent('keydown', { key: 'F1', altKey: true, cancelable: true });
      textarea.dispatchEvent(helpEv);
      fixture.detectChanges();
      expect(editor.accessibilityHelpOpen()).toBe(true);
      // The dialog loads through @defer.
      await fixture.whenStable();
      fixture.detectChanges();
      const helpDialog = fixture.nativeElement.querySelector('#dc-editor-a11y-help-dialog');
      expect(helpDialog).toBeTruthy();
      expect(helpDialog.textContent).toContain('Tab Moves Focus');
      expect(helpDialog.textContent).toContain('Alt+F5');
    });

    it('provides Accessible Diff Navigator (Alt+F5 / Shift+Alt+F5) in both FileCompareComponent and SuperEditorComponent', async () => {
      const diffBackend = new InMemoryDiffBackend();
      TestBed.configureTestingModule({
        imports: [FileCompareComponent],
        providers: [{ provide: DIFF_BACKEND_API, useValue: diffBackend }],
      });

      const cmpFixture = TestBed.createComponent(FileCompareComponent);
      cmpFixture.componentRef.setInput('leftContent', 'line 1\nold value\nline 3\n');
      cmpFixture.componentRef.setInput('rightContent', 'line 1\nnew value\nline 3\nadded line\n');
      cmpFixture.detectChanges();
      await waitMs(40);
      cmpFixture.detectChanges();

      const cmp = cmpFixture.componentInstance;
      cmp.nextDifference();
      cmpFixture.detectChanges();
      const liveRegion = cmpFixture.nativeElement.querySelector('#dc-fc-a11y-live') as HTMLElement;
      expect(liveRegion).toBeTruthy();
      expect(liveRegion.textContent).toContain('Change ');
      expect(liveRegion.textContent).toContain('of 2');

      const editorMsg = buildAccessibleDiffAnnouncement(
        { startLine: 5, endLine: 6, kind: 'modified', originalLines: ['const a = 0;'] },
        0,
        2,
        ['const a = 42;'],
      );
      expect(editorMsg).toContain('Change 1 of 2');
      expect(editorMsg).toContain('modified');
      expect(editorMsg).toContain('const a = 42;');
    });
  });

  describe('B. Configurable Tab Width (2/4/8), Bidi & Trojan Source, Font Metrics & Spellcheck', () => {
    it('applies configurable tab widths 2, 4, and 8 consistently across visual columns, hit-testing, and DOM rendering', async () => {
      const line = '\t\tfoo';
      // Visual column after two tabs:
      expect(charColToVisualColMeasured(line, 2, 2)).toBe(4);
      expect(charColToVisualColMeasured(line, 2, 4)).toBe(8);
      expect(charColToVisualColMeasured(line, 2, 8)).toBe(16);

      // Hit-testing with 8px per character cell at x=28px (3.5 visual cells):
      // At tabSize=2, tabs span [0..16] and [16..32] (midpoint 24px), so 28px snaps to col 3 ('f')
      // At tabSize=4, first tab spans [0..32] (midpoint 16px), so 28px snaps to col 2 (second tab)
      // At tabSize=8, first tab spans [0..64] (midpoint 32px), so 28px stays in first half -> col 1
      expect(pixelOffsetToColumn(28, line, 0, 8, 2)).toBe(3);
      expect(pixelOffsetToColumn(28, line, 0, 8, 4)).toBe(2);
      expect(pixelOffsetToColumn(28, line, 0, 8, 8)).toBe(1);

      const backend = new InMemoryEditorBackend();
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });
      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'tabs.ts', path: '/workspace/tabs.ts', text: '\tconst a = 1;\n' },
      ]);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      await flushMicrotasks();

      const editor = fixture.componentInstance;
      await editor.setActiveTabSize(8, true);
      fixture.detectChanges();
      await flushMicrotasks();

      expect(editor.activeTabSize()).toBe(8);
      const codeLine = fixture.nativeElement.querySelector('.se-code-line') as HTMLElement;
      expect(codeLine.style.tabSize).toBe('8');
    });

    it('renders Bidi dir="auto" / .se-line-rtl and visible Trojan-Source / invisible / homoglyph warning badges', async () => {
      const backend = new InMemoryEditorBackend();
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });
      const fixture = TestBed.createComponent(SuperEditorComponent);
      const rtlAndTrojan = 'const msg = "مرحبا";\nconst role = "user\u202E";\n';
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'bidi.ts', path: '/workspace/bidi.ts', text: rtlAndTrojan },
      ]);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      await flushMicrotasks();

      const editor = fixture.componentInstance;
      const baseFrame = editor.primaryFrame()!;
      editor.primaryFrame.set({
        ...baseFrame,
        lines: baseFrame.lines.map((l) => (l.lineNumber === 1 ? { ...l, hasRtl: true } : l)),
        textSafetyFindings: [
          {
            lineNumber: 2,
            startCol: 19,
            endCol: 20,
            codePoint: 'U+202E',
            kind: 'bidiControl',
            label: 'RLO (U+202E)',
            message: 'Trojan Source bidirectional override character U+202E',
          },
        ],
      });
      fixture.detectChanges();

      const row1Code = fixture.nativeElement.querySelector(
        '.se-code-line[data-line="1"]',
      ) as HTMLElement;
      expect(row1Code.classList.contains('se-line-rtl')).toBe(true);
      expect(row1Code.getAttribute('dir')).toBe('auto');

      const badge = fixture.nativeElement.querySelector('.se-safety-badge') as HTMLElement;
      expect(badge).toBeTruthy();
      expect(badge.getAttribute('data-safety-kind')).toBe('bidiControl');
      expect(badge.textContent).toContain('U+202E');
    });

    it('uses real font-metric measurement (Canvas measureText) to reconcile Emoji, CJK, and combining mark widths', () => {
      const cache = new EditorFontMetricsCache();
      // Inject deterministic browser-like Canvas measureText widths (8px ASCII, 16px CJK, 19px ZWJ Emoji, 8px base+combining)
      const fakeCtx = {
        font: '',
        measureText: (text: string) => {
          if (text === 'M') return { width: 8 };
          if (text === '漢') return { width: 16 };
          if (text === '👨‍👩‍👧‍👦') return { width: 19 };
          if (text === 'e\u0301') return { width: 8 };
          return { width: text.length * 8 };
        },
      };
      (cache as unknown as { ctx: typeof fakeCtx }).ctx = fakeCtx;
      cache.configure('JetBrains Mono', 13, 8);

      const line = 'a漢e\u0301👨‍👩‍👧‍👦z';
      // Visual cols: 'a' (1) + '漢' (2) + 'e\u0301' (1) + '👨‍👩‍👧‍👦' (19/8 = 2.375) = 6.375 before 'z'
      const visBeforeZ = charColToVisualColMeasured(line, 11, 2, cache);
      expect(visBeforeZ).toBeCloseTo(6.375, 2);

      // Click at x=53px (after 6.375 * 8 = 51px) maps cleanly to 'z' (1-based codepoint col 12)
      const colAtZ = pixelOffsetToColumnMeasured(53, line, 0, 8, 2, false, cache);
      expect(colAtZ).toBe(12);
    });

    it('runs optional spellcheck only when enabled and offers quick-fix replacements, add-to-dictionary, and ignore', async () => {
      const backend = new InMemoryEditorBackend();
      const spellSpy = vi.spyOn(backend, 'checkSpelling');
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });

      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        {
          title: 'doc.ts',
          path: '/workspace/doc.ts',
          text: '// funtion comment\nconst funtionIdent = 1;\n',
        },
      ]);
      fixture.componentRef.setInput('spellcheckEnabled', false);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      await waitMs(400);

      // Disabled by default -> 0 spellcheck calls
      expect(spellSpy).not.toHaveBeenCalled();

      // Enable spellcheck
      fixture.componentRef.setInput('spellcheckEnabled', true);
      fixture.detectChanges();
      await waitMs(420);
      fixture.detectChanges();

      expect(spellSpy).toHaveBeenCalled();
      const editor = fixture.componentInstance;
      const issues = editor.activeSpellIssues();
      // Line 1 comment flagged; line 2 code identifier NOT flagged
      expect(issues.some((i) => i.lineNumber === 1 && i.word === 'funtion')).toBe(true);
      expect(issues.some((i) => i.lineNumber === 2)).toBe(false);

      // Caret on misspelled word -> quick-fix actions appear in Code Actions menu
      const bufId = editor.activeBufferId()!;
      const f = await backend.setCaret(bufId, { line: 1, column: 5 });
      editor.primaryFrame.set(f);
      await editor.toggleCodeActions();
      const actions = editor.activeCodeActions();
      expect(actions.some((a) => a.id.startsWith('spell.add-word:funtion'))).toBe(true);
      expect(actions.some((a) => a.id.startsWith('spell.ignore-word:funtion'))).toBe(true);
    });
  });

  describe('C. Vim Mode UI Integration, Shortcut Passthrough & Action Catalog', () => {
    it('routes keys through Rust/backend Vim engine, displays mode badge & Ex command line, and respects vimPassthroughKeys', async () => {
      const backend = new InMemoryEditorBackend();
      const vimKeySpy = vi.spyOn(backend, 'handleVimKey');
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });

      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'vim.ts', path: '/workspace/vim.ts', text: 'const a = 1;\n' },
      ]);
      fixture.componentRef.setInput('vimEnabled', true);
      fixture.componentRef.setInput('vimUseCtrlKeys', true);
      fixture.componentRef.setInput('vimPassthroughKeys', ['Ctrl+p']);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      await flushMicrotasks();

      const editor = fixture.componentInstance;
      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;

      // Status badge shows NORMAL
      const badge = fixture.nativeElement.querySelector(
        '[data-testid="se-vim-mode-badge"]',
      ) as HTMLElement;
      expect(badge).toBeTruthy();
      expect(badge.textContent).toContain('NORMAL');

      // Passthrough chord Ctrl+P is NOT intercepted by Vim
      const passEv = new KeyboardEvent('keydown', { key: 'p', ctrlKey: true, cancelable: true });
      textarea.dispatchEvent(passEv);
      expect(vimKeySpy).not.toHaveBeenCalled();

      // Enter Insert mode with 'i', type 'x', return to Normal with Escape
      textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'i', cancelable: true }));
      await flushMicrotasks();
      fixture.detectChanges();
      expect(editor.vimStatus().mode).toBe('insert');
      expect(badge.textContent).toContain('INSERT');

      // Escape back to Normal, open Ex command line with ':', type 'w' + Enter
      textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
      await flushMicrotasks();
      textarea.dispatchEvent(new KeyboardEvent('keydown', { key: ':', cancelable: true }));
      await flushMicrotasks();
      fixture.detectChanges();
      expect(fixture.nativeElement.querySelector('[data-testid="vim-command-line"]')).toBeTruthy();

      const saveSpy = vi.spyOn(backend, 'saveBuffer');
      textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'w', cancelable: true }));
      await flushMicrotasks();
      textarea.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', cancelable: true }));
      await flushMicrotasks(12);
      expect(saveSpy).toHaveBeenCalled();
    });

    it('registers all Prompt 022 actions and persists tabSize, screenReaderMode, spellcheckEnabled, and vimModeEnabled in SettingsStore', () => {
      TestBed.configureTestingModule({});
      const catalog = TestBed.inject(ActionCatalogService);
      const settings = TestBed.inject(SettingsStoreService);

      const ids = new Set(catalog.actions().map((a) => a.id));
      for (const expected of [
        'editor.toggleScreenReaderMode',
        'editor.toggleTabFocusMode',
        'editor.readCurrentLine',
        'editor.readLineDiagnostics',
        'diff.accessibleNextChange',
        'diff.accessiblePrevChange',
        'editor.toggleVimMode',
        'help.accessibilityHelp',
      ]) {
        expect(ids.has(expected), `Missing action ${expected}`).toBe(true);
      }

      settings.patchEditorGeneral({
        tabSize: 8,
        insertSpaces: false,
        spellcheckEnabled: true,
        vimModeEnabled: true,
        vimUseCtrlKeys: false,
        vimPassthroughKeys: ['Ctrl+F', 'Ctrl+P'],
      });
      settings.patchAppearance({ screenReaderMode: 'on', supportScreenReaders: true });
      const committed = settings.apply();
      expect(committed.editorGeneral.tabSize).toBe(8);
      expect(committed.editorGeneral.insertSpaces).toBe(false);
      expect(committed.editorGeneral.spellcheckEnabled).toBe(true);
      expect(committed.editorGeneral.vimModeEnabled).toBe(true);
      expect(committed.editorGeneral.vimUseCtrlKeys).toBe(false);
      expect(committed.editorGeneral.vimPassthroughKeys).toEqual(['Ctrl+F', 'Ctrl+P']);
      expect(committed.appearance.screenReaderMode).toBe('on');
      expect(committed.appearance.supportScreenReaders).toBe(true);
    });

    it('propagates tabSize and vimModeEnabled from SettingsStore through App/IdeWorkbenchController to active SuperEditor', async () => {
      localStorage.clear();
      const { App } = await import('./app');
      const backend = new InMemoryEditorBackend();
      const indentSpy = vi.spyOn(backend, 'setIndentStyle');
      const vimSpy = vi.spyOn(backend, 'setVimEnabled');

      TestBed.configureTestingModule({
        imports: [App],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });
      const fixture = TestBed.createComponent(App);
      fixture.detectChanges();
      await flushMicrotasks(12);
      const editor = fixture.componentInstance.wb.editorRef();
      expect(editor).toBeTruthy();
      await editor!.ready;
      fixture.detectChanges();
      await flushMicrotasks(12);

      indentSpy.mockClear();
      vimSpy.mockClear();

      const settings = fixture.componentInstance.settingsStore;
      settings.beginEdit();
      settings.patchEditorGeneral({ tabSize: 6, vimModeEnabled: true });
      settings.commitAndClose();
      fixture.detectChanges();
      await flushMicrotasks(12);

      expect(editor!.vimEnabled()).toBe(true);
      expect(editor!.defaultTabSize()).toBe(6);
      expect(vimSpy).toHaveBeenCalled();
      expect(indentSpy).toHaveBeenCalled();
      expect(editor!.activeTabSize()).toBe(6);
    });

    it('forwards detectEditorConfig=false to backend.openBuffer when disabled', async () => {
      const backend = new InMemoryEditorBackend();
      const openSpy = vi.spyOn(backend, 'openBuffer');
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });
      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('allowEmpty', true);
      fixture.componentRef.setInput('detectEditorConfig', false);
      fixture.detectChanges();
      await fixture.componentInstance.ready;

      await fixture.componentInstance.openBuffer('/workspace/sample.ts', 'const a = 1;\n');
      expect(openSpy).toHaveBeenCalledWith('/workspace/sample.ts', 'const a = 1;\n', false);

      fixture.componentRef.setInput('detectEditorConfig', true);
      fixture.detectChanges();
      await fixture.componentInstance.openBuffer('/workspace/other.ts', 'const b = 2;\n');
      expect(openSpy).toHaveBeenCalledWith('/workspace/other.ts', 'const b = 2;\n');
    });

    it('never intercepts Ctrl+Shift+* IDE shortcuts in Vim mode while keeping plain Vim Ctrl chords', async () => {
      const backend = new InMemoryEditorBackend();
      const vimKeySpy = vi.spyOn(backend, 'handleVimKey');
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });
      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'vim.ts', text: 'const x = 1;\n', language: 'typescript' },
      ]);
      fixture.componentRef.setInput('vimEnabled', true);
      fixture.componentRef.setInput('vimUseCtrlKeys', true);
      fixture.componentRef.setInput('vimPassthroughKeys', ['Ctrl+F', 'Ctrl+Shift+F']);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      fixture.detectChanges();
      await flushMicrotasks(8);
      vimKeySpy.mockClear();

      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;

      // Ctrl+Shift+F/R/V/C/W must ALL pass through to IDE and never call handleVimKey.
      for (const ch of ['F', 'R', 'V', 'C', 'W']) {
        textarea.dispatchEvent(
          new KeyboardEvent('keydown', {
            key: ch,
            ctrlKey: true,
            shiftKey: true,
            bubbles: true,
            cancelable: true,
          }),
        );
      }
      // Configured Ctrl+F passthrough must also bypass Vim.
      textarea.dispatchEvent(
        new KeyboardEvent('keydown', {
          key: 'f',
          ctrlKey: true,
          bubbles: true,
          cancelable: true,
        }),
      );
      await flushMicrotasks(8);
      expect(vimKeySpy).not.toHaveBeenCalled();

      // Plain Ctrl+V (Visual Block) without Shift MUST still be handled by Vim.
      textarea.dispatchEvent(
        new KeyboardEvent('keydown', {
          key: 'v',
          ctrlKey: true,
          bubbles: true,
          cancelable: true,
        }),
      );
      await flushMicrotasks(8);
      expect(vimKeySpy).toHaveBeenCalledTimes(1);
      expect(vimKeySpy.mock.calls[0]?.[1]).toMatchObject({ key: 'v', ctrl: true, shift: false });
    });

    it('reads OS clipboard text and passes VimKeyInput.clipboardText for "+p paste', async () => {
      const backend = new InMemoryEditorBackend();
      const vimKeySpy = vi.spyOn(backend, 'handleVimKey');
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });
      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'clip.ts', text: 'hello ', language: 'typescript' },
      ]);
      fixture.componentRef.setInput('vimEnabled', true);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      await flushMicrotasks(8);

      await fixture.componentInstance.clipboard.copyText('FROM_CLIPBOARD');
      vimKeySpy.mockClear();

      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      for (const key of ['"', '+', 'p']) {
        textarea.dispatchEvent(
          new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }),
        );
        await flushMicrotasks(6);
      }
      await flushMicrotasks(8);

      const pasteCall = vimKeySpy.mock.calls.find((c) => c[1].key === 'p');
      expect(pasteCall).toBeTruthy();
      expect(pasteCall?.[1].clipboardText).toBe('FROM_CLIPBOARD');
      const id = fixture.componentInstance.activeBufferId()!;
      expect(await backend.getBufferText(id)).toContain('FROM_CLIPBOARD');
    });

    it('supports Ex :set nonu / :set rnu and suppresses ghost text in Screen Reader Mode', async () => {
      const backend = new InMemoryEditorBackend();
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });
      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        { title: 'ex.ts', text: 'const a = 1;\nconst b = 2;\n', language: 'typescript' },
      ]);
      fixture.componentRef.setInput('vimEnabled', true);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      await flushMicrotasks(8);

      const textarea = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      for (const key of [':', 's', 'e', 't', ' ', 'n', 'o', 'n', 'u', 'Enter']) {
        textarea.dispatchEvent(
          new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }),
        );
        await flushMicrotasks(4);
      }
      await flushMicrotasks(8);
      expect(fixture.componentInstance.showLineNumbers()).toBe(false);

      for (const key of [':', 's', 'e', 't', ' ', 'r', 'n', 'u', 'Enter']) {
        textarea.dispatchEvent(
          new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }),
        );
        await flushMicrotasks(4);
      }
      await flushMicrotasks(8);
      expect(fixture.componentInstance.showLineNumbers()).toBe(true);
      expect(fixture.componentInstance.lineNumberMode()).toBe('relative');

      // Screen Reader Mode suppresses activeGhostCandidate (single-line and multi-line ghost blocks).
      fixture.componentInstance.editorFocused.set(true);
      fixture.componentRef.setInput('screenReaderMode', true);
      fixture.detectChanges();
      expect(fixture.componentInstance.activeGhostCandidate()).toBeNull();
    });
  });
});
