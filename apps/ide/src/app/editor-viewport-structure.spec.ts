import { ComponentFixture, TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  CreateBufferOptions,
  EDITOR_BACKEND_API,
  InMemoryEditorBackend,
  STICKY_LINES_MAX,
  StickyLine,
  SuperEditorComponent,
  VIEWPORT_STRUCTURE_EDIT_DELAY_MS,
  VIEWPORT_STRUCTURE_REFRESH_DELAY_MS,
  VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS,
  ViewportFrame,
  tagDepthRequestLines,
} from '@dev-commander/super-editor';

/**
 * Sticky Scroll headers and HTML/XML tag-tree depths depend on text above the viewport. For
 * buffers without a full-text mirror (everything except Markdown/SVG previews) the editor asks
 * the backend for exactly that: a few scope headers, one depth per visible line. The document
 * itself never crosses the backend boundary for them, neither on open nor on scroll nor on edit.
 */
describe('Sticky Scroll and tag-tree depths from the backend (no full-text transfer)', () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    TestBed.resetTestingModule();
  });

  const SERVICE_TS = [
    "import { compute } from './compute';", // 1
    '', // 2
    'export class WorkspaceService {', // 3
    '  private readonly items: string[] = [];', // 4
    '', // 5
    '  loadProject(path: string): string[] {', // 6
    ...Array.from({ length: 90 }, (_, i) => `    this.items.push(compute(path, ${i}));`), // 7..96
    '    return this.items;', // 97
    '  }', // 98
    '', // 99
    '  reset(): void {', // 100
    ...Array.from({ length: 60 }, (_, i) => `    this.items.splice(${i}, 1);`), // 101..160
    '  }', // 161
    '}', // 162
    '',
    ...Array.from({ length: 60 }, (_, i) => `export const tail${i} = ${i};`),
  ].join('\n');

  const CLASS_HEADER = { lineNumber: 3, text: 'export class WorkspaceService {' };
  const LOAD_HEADER = { lineNumber: 6, text: '  loadProject(path: string): string[] {' };
  const RESET_HEADER = { lineNumber: 100, text: '  reset(): void {' };

  const PAGE_HTML = [
    '<!DOCTYPE html>', // 1 -> 0
    '<html>', // 2 -> 1
    '  <body>', // 3 -> 2
    '    <main>', // 4 -> 3
    '      <p>one</p>', // 5 -> 4
    '      <br>', // 6 -> 4
    '    </main>', // 7 -> 3
    '  </body>', // 8 -> 2
    '</html>', // 9 -> 1
  ].join('\n');

  async function settle(): Promise<void> {
    await vi.advanceTimersByTimeAsync(0);
  }

  async function mountEditor(
    backend: InMemoryEditorBackend,
    buffer: CreateBufferOptions,
    inputs: Record<string, unknown> = {},
  ): Promise<{
    fixture: ComponentFixture<SuperEditorComponent>;
    comp: SuperEditorComponent;
    id: string;
  }> {
    vi.useFakeTimers();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    for (const [name, value] of Object.entries(inputs)) {
      fixture.componentRef.setInput(name, value);
    }
    fixture.componentRef.setInput('initialBuffers', [buffer]);
    fixture.detectChanges();
    await comp.ready;
    await settle();
    fixture.detectChanges();
    await settle();
    return { fixture, comp, id: comp.activeBufferId()! };
  }

  const SERVICE_BUFFER: CreateBufferOptions = {
    title: 'service.ts',
    path: '/workspace/service.ts',
    language: 'typeScript',
    text: SERVICE_TS,
  };

  const headers = (lines: readonly StickyLine[]) =>
    lines.map((l) => ({ lineNumber: l.lineNumber, text: l.text }));

  it('shows sticky scope headers of a TypeScript file after opening and scrolling, without getBufferText', async () => {
    const backend = new InMemoryEditorBackend();
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');
    const stickySpy = vi.spyOn(backend, 'getBufferStickyLines');
    const tagSpy = vi.spyOn(backend, 'getTagDepths');

    const { fixture, comp, id } = await mountEditor(backend, SERVICE_BUFFER, {
      stickyScrollEnabled: true,
    });
    const scrollTo = async (line: number) => {
      await comp.scrollPrimaryToLine(line);
      fixture.detectChanges();
    };

    // Opened at the top: nothing is scrolled past, so there is nothing to ask for.
    expect(comp.activeStickyLines()).toEqual([]);
    expect(stickySpy).not.toHaveBeenCalled();

    // Scroll into `loadProject`: one debounced request, answered with class + method header.
    await scrollTo(40);
    expect(stickySpy).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_DELAY_MS - 1);
    expect(stickySpy).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(1);
    expect(stickySpy).toHaveBeenCalledTimes(1);
    expect(stickySpy).toHaveBeenLastCalledWith(id, 40, STICKY_LINES_MAX);
    expect(headers(comp.activeStickyLines())).toEqual([CLASS_HEADER, LOAD_HEADER]);

    // A burst of scroll steps inside the quiet time collapses into one request for the last one.
    for (const line of [60, 80, 110, 120]) {
      await scrollTo(line);
      await vi.advanceTimersByTimeAsync(20);
    }
    expect(stickySpy).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_DELAY_MS);
    expect(stickySpy).toHaveBeenCalledTimes(2);
    expect(stickySpy).toHaveBeenLastCalledWith(id, 120, STICKY_LINES_MAX);
    expect(headers(comp.activeStickyLines())).toEqual([CLASS_HEADER, RESET_HEADER]);

    // A long continuous scroll is not starved: a request goes out at the latest after MAX_WAIT.
    stickySpy.mockClear();
    let line = 120;
    for (let elapsed = 0; elapsed < VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS; elapsed += 30) {
      line += 1;
      await scrollTo(line);
      await vi.advanceTimersByTimeAsync(30);
    }
    expect(stickySpy).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_DELAY_MS);
    expect(stickySpy).toHaveBeenLastCalledWith(id, line, STICKY_LINES_MAX);

    // A caret move inside the same viewport (new frame, same revision and top line) asks nothing.
    stickySpy.mockClear();
    comp.primaryFrame.set(await backend.setCaret(id, { line: line + 3, column: 2 }));
    fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS);
    expect(comp.primaryFrame()!.caret.line).toBe(line + 3);
    expect(stickySpy).not.toHaveBeenCalled();

    // Back at the top the headers disappear at once, without a request.
    await scrollTo(1);
    expect(comp.activeStickyLines()).toEqual([]);
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS);
    expect(stickySpy).not.toHaveBeenCalled();

    // A TypeScript buffer never asks for tag depths, and nothing ever pulled the document.
    expect(tagSpy).not.toHaveBeenCalled();
    expect(fullTextSpy).not.toHaveBeenCalled();
    expect(comp.activeBufferFullText()).toBe('');
  });

  it('follows edits with one debounced sticky request and drops answers that arrive out of order', async () => {
    const backend = new InMemoryEditorBackend();
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');
    const stickySpy = vi.spyOn(backend, 'getBufferStickyLines');
    const { fixture, comp, id } = await mountEditor(backend, SERVICE_BUFFER, {
      stickyScrollEnabled: true,
    });
    await comp.scrollPrimaryToLine(40);
    fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_DELAY_MS);
    expect(headers(comp.activeStickyLines())).toEqual([CLASS_HEADER, LOAD_HEADER]);

    // Three characters typed into the method header above the viewport: the pinned text follows
    // after the quiet time, with a single request for the whole burst.
    stickySpy.mockClear();
    await backend.setCaret(id, { line: 6, column: 3 });
    for (const ch of ['r', 'e', '_']) {
      comp.primaryFrame.set(await backend.insertText(id, ch));
      fixture.detectChanges();
      await vi.advanceTimersByTimeAsync(20);
    }
    // Typing faster than the edit quiet time keeps postponing the request ...
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_EDIT_DELAY_MS - 21);
    expect(stickySpy).not.toHaveBeenCalled();
    // ... and one millisecond later, a full quiet time after the last keystroke, it goes out.
    await vi.advanceTimersByTimeAsync(1);
    expect(stickySpy).toHaveBeenCalledTimes(1);
    expect(headers(comp.activeStickyLines())).toEqual([
      CLASS_HEADER,
      { lineNumber: 6, text: '  re_loadProject(path: string): string[] {' },
    ]);

    // Two requests in flight, answered in reverse order: the older answer must not win.
    const pending: { topLine: number; resolve: (lines: StickyLine[]) => void }[] = [];
    stickySpy.mockImplementation(
      (_bufferId: string, topLine: number) =>
        new Promise<StickyLine[]>((resolve) => pending.push({ topLine, resolve })),
    );
    await comp.scrollPrimaryToLine(50);
    fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_DELAY_MS);
    await comp.scrollPrimaryToLine(130);
    fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_DELAY_MS);
    expect(pending.map((p) => p.topLine)).toEqual([50, 130]);

    const answer = (lineNumber: number, text: string): StickyLine[] => [
      { lineNumber, text, kind: 'method', depth: 0 },
    ];
    pending[1]!.resolve(answer(100, 'newer'));
    await settle();
    pending[0]!.resolve(answer(6, 'older'));
    await settle();
    expect(headers(comp.activeStickyLines())).toEqual([{ lineNumber: 100, text: 'newer' }]);

    expect(fullTextSpy).not.toHaveBeenCalled();
  });

  it('asks for nothing while Sticky Scroll is off, and uses the mirrored text for Markdown', async () => {
    const plain = new InMemoryEditorBackend();
    const plainStickySpy = vi.spyOn(plain, 'getBufferStickyLines');
    const plainTagSpy = vi.spyOn(plain, 'getTagDepths');
    const off = await mountEditor(plain, SERVICE_BUFFER);
    await off.comp.scrollPrimaryToLine(40);
    off.fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS);
    expect(off.comp.activeStickyLines()).toEqual([]);
    expect(plainStickySpy).not.toHaveBeenCalled();
    expect(plainTagSpy).not.toHaveBeenCalled();
    TestBed.resetTestingModule();

    // Markdown keeps its full-text mirror for the preview: sticky headings are computed from it.
    const markdown = ['# Guide', '', ...Array.from({ length: 80 }, (_, i) => `Line ${i}.`)].join(
      '\n',
    );
    const mdBackend = new InMemoryEditorBackend();
    const mdStickySpy = vi.spyOn(mdBackend, 'getBufferStickyLines');
    const md = await mountEditor(
      mdBackend,
      { title: 'guide.md', path: '/workspace/guide.md', language: 'markdown', text: markdown },
      { stickyScrollEnabled: true },
    );
    await vi.advanceTimersByTimeAsync(400);
    await md.comp.scrollPrimaryToLine(30);
    md.fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS);
    expect(md.comp.activeBufferFullText()).toBe(markdown);
    expect(headers(md.comp.activeStickyLines())).toEqual([{ lineNumber: 1, text: '# Guide' }]);
    expect(mdStickySpy).not.toHaveBeenCalled();
  });

  it('keeps HTML tag-tree depths correct after opening and after an edit, without getBufferText', async () => {
    const backend = new InMemoryEditorBackend();
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');
    const tagSpy = vi.spyOn(backend, 'getTagDepths');
    const stickySpy = vi.spyOn(backend, 'getBufferStickyLines');

    const { fixture, comp, id } = await mountEditor(
      backend,
      { title: 'page.html', path: '/workspace/page.html', language: 'html', text: PAGE_HTML },
      { tagTreeLevels: 6 },
    );
    const depths = (lines: number) =>
      Array.from({ length: lines }, (_, i) => comp.tagDepthForLine(i + 1));
    const renderedDepths = () => {
      fixture.detectChanges();
      const rows = fixture.nativeElement.querySelectorAll('.se-row') as NodeListOf<HTMLElement>;
      return Array.from(rows, (row) => row.getAttribute('data-tag-depth'));
    };

    // Right after opening: one request for the visible lines, answered without any delay.
    expect(tagSpy).toHaveBeenCalledTimes(1);
    expect(tagSpy).toHaveBeenLastCalledWith(id, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    expect(depths(9)).toEqual([null, 1, 2, 3, 4, 4, 3, 2, 1]);
    expect(renderedDepths()).toEqual([null, '1', '2', '3', '4', '4', '3', '2', '1']);

    // Edit: wrap `<p>` and `<br>` into a new `<div>` (two inserted lines).
    await backend.setCaret(id, { line: 5, column: 1 });
    comp.primaryFrame.set(await backend.insertText(id, '<div>\n'));
    await backend.setCaret(id, { line: 8, column: 1 });
    comp.primaryFrame.set(await backend.insertText(id, '</div>\n'));
    fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_EDIT_DELAY_MS - 1);
    expect(tagSpy).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(tagSpy).toHaveBeenCalledTimes(2);
    expect(tagSpy).toHaveBeenLastCalledWith(id, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
    expect(depths(11)).toEqual([null, 1, 2, 3, 4, 5, 5, 4, 3, 2, 1]);
    expect(renderedDepths()).toEqual([null, '1', '2', '3', '4', '5', '5', '4', '3', '2', '1']);

    // The configured level count clamps the depth without another request.
    fixture.componentRef.setInput('tagTreeLevels', 3);
    expect(depths(11)).toEqual([null, 1, 2, 3, 3, 3, 3, 3, 3, 2, 1]);

    // A caret move asks for nothing; switching the highlighting off clears the stripes.
    comp.primaryFrame.set(await backend.setCaret(id, { line: 3, column: 2 }));
    fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS);
    fixture.componentRef.setInput('tagTreeHighlighting', false);
    fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS);
    expect(tagSpy).toHaveBeenCalledTimes(2);
    expect(depths(11)).toEqual(Array.from({ length: 11 }, () => null));

    expect(stickySpy).not.toHaveBeenCalled();
    expect(fullTextSpy).not.toHaveBeenCalled();
    expect(comp.activeBufferFullText()).toBe('');
  });

  it('answers short scrolls in a long XML file from the overscan margin and refetches beyond it', async () => {
    const xml = [
      '<catalog>',
      ...Array.from({ length: 300 }, (_, i) => `  <item id="${i}"><name>n${i}</name></item>`),
      '</catalog>',
    ].join('\n');
    const backend = new InMemoryEditorBackend();
    const fullTextSpy = vi.spyOn(backend, 'getBufferText');
    const tagSpy = vi.spyOn(backend, 'getTagDepths');
    const { fixture, comp } = await mountEditor(
      backend,
      { title: 'catalog.xml', path: '/workspace/catalog.xml', language: 'xml', text: xml },
      { tagTreeLevels: 6 },
    );
    const rows = comp.primaryFrame()!.lines.length;
    expect(tagSpy).toHaveBeenCalledTimes(1);
    expect(tagSpy.mock.calls[0]![1]).toHaveLength(rows + 40);
    expect(comp.tagDepthForLine(1)).toBe(1);
    expect(comp.tagDepthForLine(rows)).toBe(3);

    // A few rows down: every newly visible line was part of the first answer.
    await comp.scrollPrimaryToLine(20);
    fixture.detectChanges();
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_MAX_WAIT_MS);
    expect(tagSpy).toHaveBeenCalledTimes(1);
    expect(comp.tagDepthForLine(20 + rows - 1)).toBe(3);

    // Far away: one debounced request around the new viewport.
    await comp.scrollPrimaryToLine(200);
    fixture.detectChanges();
    expect(tagSpy).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(VIEWPORT_STRUCTURE_REFRESH_DELAY_MS);
    expect(tagSpy).toHaveBeenCalledTimes(2);
    const requested = tagSpy.mock.calls[1]![1];
    expect(requested[0]).toBe(160);
    expect(requested.at(-1)).toBe(200 + rows - 1 + 40);
    expect(comp.tagDepthForLine(200)).toBe(3);
    expect(comp.tagDepthForLine(302)).toBeNull();

    expect(fullTextSpy).not.toHaveBeenCalled();
  });

  it('requests exactly the visible lines of a folded viewport plus a bounded margin', () => {
    const frame = {
      totalLines: 5_000,
      lines: [1, 2, 3, 4_000, 4_001].map((lineNumber) => ({ lineNumber })),
    } as unknown as ViewportFrame;
    const lines = tagDepthRequestLines(frame);
    expect(lines.slice(0, 5)).toEqual([1, 2, 3, 4_000, 4_001]);
    expect(lines.at(-1)).toBe(4_041);
    expect(lines).toHaveLength(45);

    const bottom = {
      totalLines: 12,
      lines: [10, 11, 12].map((lineNumber) => ({ lineNumber })),
    } as unknown as ViewportFrame;
    expect(tagDepthRequestLines(bottom)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
    expect(tagDepthRequestLines({ totalLines: 0, lines: [] } as unknown as ViewportFrame)).toEqual(
      [],
    );
  });
});
