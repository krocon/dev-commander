import { TestBed } from '@angular/core/testing';
import { vi } from 'vitest';
import {
  ActiveColorPickerRequest,
  ClipboardHistoryEntry,
  EditorClipboardPopupComponent,
  EditorColorPickerComponent,
  EditorMinimapComponent,
  InMemoryEditorBackend,
  StructuredEditorComponent,
  SuperEditorComponent,
  charColToVisualCol,
  clampOverlayPosition,
  codePointLength,
  computeWrapSegments,
  computeWrappedLineSelectionRects,
  findWordBoundsAt,
  logicalColToWrappedCaret,
  pixelOffsetToColumn,
  wrappedOffsetToColumn,
} from '@dev-commander/super-editor';
import { TauriEditorBackend } from './core/backend/tauri-domain-backends';

const invokeMock = vi.fn();

describe('Prompt 049: Super-Editor Rust Rope IPC & VS Code Usability', () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  afterEach(() => {
    delete (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'];
  });

  it('TauriEditorBackend delegates directly to Rust dc-editor-core IPC without extending InMemoryEditorBackend', async () => {
    (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'] = {
      invoke: (...args: unknown[]) => invokeMock(...args),
    };
    const backend = new TauriEditorBackend();
    expect(backend instanceof InMemoryEditorBackend).toBe(false);

    const mockFrame = {
      totalLines: 100,
      totalVisibleLines: 100,
      firstLine: 1,
      firstCol: 0,
      maxLineCols: 350,
      lineEnding: 'lf' as const,
      encoding: 'utf8' as const,
      dirty: true,
      readOnly: false,
      language: 'rust' as const,
      indentStyle: { useTabs: false, size: 4 },
      caret: { line: 1, column: 6 },
      carets: [{ anchor: { line: 1, column: 6 }, head: { line: 1, column: 6 } }],
      lines: [{ lineNumber: 1, text: 'hello', displayWidth: 5, rawLength: 5 }],
      spans: [[]],
      decorations: [],
      colors: [],
      foldedLineStarts: [1],
    };

    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === 'editor_open_file') {
        return {
          id: 'buf-1',
          title: 'main.rs',
          path: '/repo/src/main.rs',
          language: 'rust',
          dirty: false,
          lineCount: 100,
          lineEnding: 'lf',
          encoding: 'utf8',
          indentStyle: { useTabs: false, size: 4 },
        };
      }
      if (cmd === 'editor_get_minimap_slice') return ['fn main() {}'];
      if (cmd === 'editor_get_viewport_brackets') return [];
      if (cmd === 'editor_save_file') {
        return {
          id: 'buf-1',
          title: 'main.rs',
          path: '/repo/src/main.rs',
          language: 'rust',
          dirty: false,
          lineCount: 100,
          lineEnding: 'lf',
          encoding: 'utf8',
          indentStyle: { useTabs: false, size: 4 },
        };
      }
      return mockFrame;
    });

    await backend.openBuffer('/repo/src/main.rs');
    await backend.getViewportFrame('buf-1', 1, 40, 0, 240, 'primary');
    await backend.insertText('buf-1', 'hello', 'primary');
    await backend.moveCarets('buf-1', 'right', 'word', false, 'secondary');
    await backend.undo('buf-1', 'primary');
    await backend.toggleFold('buf-1', 1, [1]);
    await backend.getMinimapSlice('buf-1', 600);
    await backend.getBracketColors('buf-1', 1, 40);
    await backend.setEncoding('buf-1', 'shiftJis', 'reopen');
    await backend.saveBuffer('buf-1');

    const calledCommands = invokeMock.mock.calls.map((c) => c[0]);
    expect(calledCommands).toEqual([
      'editor_open_file',
      'editor_get_frame',
      'editor_apply_edit',
      'editor_set_selections',
      'editor_undo',
      'editor_toggle_fold',
      'editor_get_minimap_slice',
      'editor_get_viewport_brackets',
      'editor_reopen_with_encoding',
      'editor_save_file',
    ]);
    expect(calledCommands).not.toContain('read_text_file_safe');
    expect(calledCommands).not.toContain('write_text_file');
  });

  it('aligns Unicode scalar columns (emojis/surrogate pairs) and word wrap layout/hit-testing accurately', () => {
    const emojiLine = 'let 🚀 = 42;';
    expect(emojiLine.length).toBe(12); // UTF-16 code units (surrogate pair for 🚀)
    expect(codePointLength(emojiLine)).toBe(11); // Rust chars().count() == 11
    // 'let ' = 4 visual cols, '🚀' = 2 visual cols -> col after 🚀 is visual 6, code-point col 6 (1-based)
    expect(charColToVisualCol(emojiLine, 5)).toBe(6);
    expect(pixelOffsetToColumn(6 * 8, emojiLine, 0, 8)).toBe(6);
    const bounds = findWordBoundsAt(emojiLine, 2);
    expect(bounds).toEqual({ startCol: 1, endCol: 4 });

    const longLine = 'a'.repeat(320);
    const segs = computeWrapSegments(longLine, true, 80);
    expect(segs.length).toBe(4);
    expect(segs[3]?.startCp).toBe(240);
    expect(segs[3]?.endCp).toBe(320);

    const caretCoords = logicalColToWrappedCaret(255, longLine, 0, true, 80, 8, 20);
    expect(caretCoords.rowIndex).toBe(3);
    expect(caretCoords.visualCol).toBe(14);
    expect(caretCoords.topPx).toBe(60);

    // Clicking on wrap row 3 (y=65) at x=14*8 maps back to logical col 255
    const hitCol = wrappedOffsetToColumn(14 * 8, 65, longLine, 0, true, 80, 8, 20);
    expect(hitCol).toBe(255);

    const rects = computeWrappedLineSelectionRects(
      1,
      longLine,
      0,
      [{ anchor: { line: 1, column: 70 }, head: { line: 1, column: 170 } }],
      true,
      80,
      20,
    );
    expect(rects.length).toBe(3);
    expect(rects[0]?.rowIndex).toBe(0);
    expect(rects[1]?.rowIndex).toBe(1);
    expect(rects[2]?.rowIndex).toBe(2);

    // Overlay clamping flips above anchor near bottom viewport edge
    const clamped = clampOverlayPosition(700, 460, 20, 300, 180, 800, 500);
    expect(clamped.flippedAbove).toBe(true);
    expect(clamped.leftPx + 300).toBeLessThanOrEqual(800);
    expect(clamped.topPx).toBeLessThan(460);
  });

  it('supports word-boundary undo coalescing, multi-cursor navigation, gap-free folding, document-consistent brackets, and 5,000-line minimap', async () => {
    const backend = new InMemoryEditorBackend();
    const buf = await backend.createBuffer({
      title: 'sample.ts',
      language: 'typeScript',
      text: '',
    });

    // Type "hello world" char-by-char -> coalesces into word/space/word groups
    for (const ch of 'hello world') {
      await backend.insertWithAutoClose(buf.id, ch);
    }
    expect(await backend.getBufferText(buf.id)).toBe('hello world');

    await backend.undo(buf.id);
    expect(await backend.getBufferText(buf.id)).toBe('hello ');
    await backend.undo(buf.id);
    expect(await backend.getBufferText(buf.id)).toBe('hello');
    await backend.undo(buf.id);
    expect(await backend.getBufferText(buf.id)).toBe('');

    // Multi-cursor ArrowRight moves ALL carets without collapsing secondary carets
    const mcBuf = await backend.createBuffer({
      title: 'multi.ts',
      language: 'typeScript',
      text: 'alpha\nbeta\ngamma',
    });
    await backend.setCaret(mcBuf.id, { line: 1, column: 1 });
    await backend.addCaret(mcBuf.id, { line: 2, column: 1 });
    await backend.addCaret(mcBuf.id, { line: 3, column: 1 });
    const moved = await backend.moveCarets(mcBuf.id, 'right', 'char', false);
    expect(moved.carets.length).toBe(3);
    expect(moved.carets.map((c) => `${c.head.line}:${c.head.column}`)).toEqual([
      '1:2',
      '2:2',
      '3:2',
    ]);

    // Gap-free folding + document-consistent bracket colorization + 5,000-line proportional minimap
    const bigLines = ['function outer() {'];
    for (let i = 0; i < 5005; i += 1) {
      bigLines.push(`  const v${i} = ${i};`);
    }
    bigLines.push('}');
    bigLines.push('const after = true;');
    const bigBuf = await backend.createBuffer({
      title: 'big.ts',
      language: 'typeScript',
      text: bigLines.join('\n'),
    });

    // Minimap slice covers start to near-end of 5,000+ line file
    const minimap = await backend.getMinimapSlice(bigBuf.id, 600);
    expect(minimap.length).toBe(600);
    expect(minimap[0]).toContain('function outer()');
    expect(minimap[minimap.length - 1]).toContain('const v499');

    // Bracket colorization on scrolled closing '}' line is depth 0 and NOT unmatched!
    const closingLine = bigLines.length - 1;
    const brackets = await backend.getBracketColors(bigBuf.id, closingLine - 2, 10);
    const closingBrace = brackets.find((b) => b.lineNumber === closingLine && b.ch === '}');
    expect(closingBrace).toBeDefined();
    expect(closingBrace?.unmatched).toBe(false);
    expect(closingBrace?.depth).toBe(0);

    // Folding fills requested visibleRows without empty gap
    const folded = await backend.toggleFold(bigBuf.id, 1, [1]);
    expect(folded.lines.some((l) => l.lineNumber === bigLines.length)).toBe(true);
    expect(folded.lines.some((l) => l.lineNumber === 2)).toBe(false);

    // Long lines > 300 cols are NOT truncated at 160 cols
    const wideBuf = await backend.createBuffer({
      title: 'wide.ts',
      language: 'typeScript',
      text: `const s = "${'x'.repeat(340)}";`,
    });
    const wideFrame = await backend.getViewportFrame(wideBuf.id, 1, 10, 0, 4096);
    expect(wideFrame.lines[0]?.text.length).toBeGreaterThan(340);
    expect(wideFrame.maxLineCols).toBeGreaterThan(340);
  });

  it('renders editable secondary split pane, gutter-placed color swatches, horizontal scrollbar, color picker reset, clipboard popup keyboard nav, and SuperEditor in StructuredEditorComponent', async () => {
    // 1. SuperEditorComponent: editable split pane + gutter swatch + horizontal scrollbar
    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'theme.css',
        path: 'src/theme.css',
        language: 'css',
        text: `.btn { color: #3574f0; /* ${'z'.repeat(320)} */ }\n.card { background: #1e1f22; }\n`,
      },
    ]);
    const comp = fixture.componentInstance;
    fixture.detectChanges();
    // The editor backend is imported lazily, which `whenStable()` does not track.
    await comp.ready;
    fixture.detectChanges();

    // Color swatch sits inside .se-gutter, NEVER inside .se-code-line (zero horizontal text drift!)
    const gutterSwatches = fixture.nativeElement.querySelectorAll('.se-gutter .se-color-swatch');
    const codeSwatches = fixture.nativeElement.querySelectorAll('.se-code-line .se-color-swatch');
    expect(gutterSwatches.length).toBeGreaterThan(0);
    expect(codeSwatches.length).toBe(0);

    // Horizontal scrollbar appears for >300-col line and hides when Word Wrap (Alt+Z) is toggled
    expect(fixture.nativeElement.querySelector('.se-hscroll')).not.toBeNull();
    comp.onEditorKeydown(
      new KeyboardEvent('keydown', { key: 'Ω', code: 'KeyZ', altKey: true, cancelable: true }),
    );
    fixture.detectChanges();
    expect(comp.wordWrap()).toBe(true);
    expect(fixture.nativeElement.querySelector('.se-hscroll')).toBeNull();

    // Open Split View -> secondary pane has editable textarea & updates shared buffer
    await comp.toggleSplitView();
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();
    const secIme = fixture.nativeElement.querySelector(
      '#se-secondary-viewport textarea.se-ime-capture',
    ) as HTMLTextAreaElement | null;
    expect(secIme).not.toBeNull();
    comp.onImeFocus('secondary');
    expect(comp.activePane()).toBe('secondary');
    secIme!.value = '/*sec*/';
    secIme!.dispatchEvent(new InputEvent('input', { bubbles: true, data: '/*sec*/' }));
    await vi.waitFor(async () => {
      expect(await comp.getActiveBufferText()).toContain('/*sec*/');
    });
    fixture.destroy();

    // 2. EditorColorPickerComponent resets customHex whenever request changes
    const cpFixture = TestBed.createComponent(EditorColorPickerComponent);
    const req1: ActiveColorPickerRequest = {
      lineNumber: 1,
      startCol: 14,
      endCol: 21,
      hex: '#3574f0',
      raw: '#3574f0',
    };
    cpFixture.componentRef.setInput('request', req1);
    cpFixture.detectChanges();
    cpFixture.componentInstance.customHex.set('#ff0000');
    expect(cpFixture.componentInstance.draftHex()).toBe('#ff0000');
    cpFixture.componentRef.setInput('request', {
      lineNumber: 2,
      startCol: 20,
      endCol: 27,
      hex: '#1e1f22',
      raw: '#1e1f22',
    });
    cpFixture.detectChanges();
    expect(cpFixture.componentInstance.customHex()).toBeNull();
    expect(cpFixture.componentInstance.draftHex()).toBe('#1e1f22');
    cpFixture.destroy();

    // 3. EditorClipboardPopupComponent keyboard navigation (ArrowDown + Enter selects 2nd entry)
    const clipFixture = TestBed.createComponent(EditorClipboardPopupComponent);
    const entries: ClipboardHistoryEntry[] = [
      { id: '1', text: 'first', preview: 'first', wholeLine: false, lineCount: 1, copiedAtMs: 1 },
      { id: '2', text: 'second', preview: 'second', wholeLine: false, lineCount: 1, copiedAtMs: 2 },
    ];
    clipFixture.componentRef.setInput('entries', entries);
    clipFixture.detectChanges();
    const picked: ClipboardHistoryEntry[] = [];
    clipFixture.componentInstance.selected.subscribe((e) => {
      picked.push(e);
    });
    clipFixture.componentInstance.onKeydown(new KeyboardEvent('keydown', { key: 'ArrowDown' }));
    clipFixture.componentInstance.onKeydown(new KeyboardEvent('keydown', { key: 'Enter' }));
    expect(picked[0]?.id).toBe('2');
    clipFixture.destroy();

    // 4. EditorMinimapComponent handles 5,000+ lines cleanly
    const mmFixture = TestBed.createComponent(EditorMinimapComponent);
    mmFixture.componentRef.setInput(
      'lines',
      Array.from({ length: 5000 }, (_, i) => `const line_${i} = ${i};`),
    );
    mmFixture.componentRef.setInput('totalLines', 5000);
    mmFixture.componentRef.setInput('firstLine', 4950);
    mmFixture.detectChanges();
    expect(mmFixture.componentInstance.sliderTopPct()).toBeGreaterThan(90);
    mmFixture.destroy();

    // 5. StructuredEditorComponent uses <dc-super-editor> instead of raw <textarea>
    const structFixture = TestBed.createComponent(StructuredEditorComponent);
    structFixture.componentRef.setInput('fileName', 'config.json');
    structFixture.componentInstance.content.set('{\n  "name": "dev-commander"\n}');
    structFixture.detectChanges();
    expect(structFixture.nativeElement.querySelector('dc-super-editor')).not.toBeNull();
    expect(structFixture.nativeElement.querySelector('.se-source-textarea')).toBeNull();
    structFixture.destroy();
  });
});
