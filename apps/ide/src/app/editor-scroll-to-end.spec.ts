import { ComponentFixture, TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  CODE_LENS_ROW_PX,
  CreateBufferOptions,
  DefaultEditorIntelligenceProvider,
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorIntelligenceProvider,
  InMemoryEditorBackend,
  SuperEditorComponent,
  VIEWPORT_VERTICAL_PADDING_PX,
  computeFirstLineForBottom,
  computeLastFullyVisibleLine,
} from '@dev-commander/super-editor';

/**
 * Regression: a 114-line TypeScript file (`breadcrumbs.component.ts`) could not be scrolled to its
 * end when the editor was short (bottom panel open). The scroll limit used the number of rows the
 * editor *fetches* (viewport rows + 2 overscan rows, with a floor) instead of the rows that *fit*,
 * and ignored the extra height of inline CodeLens rows ("0 references"), so the last lines stayed
 * below the visible area for good.
 */
describe('Editor can scroll to the last line of a file', () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
    TestBed.resetTestingModule();
  });

  describe('computeFirstLineForBottom', () => {
    it('keeps exactly the rows that fit, not the fetched overscan rows', () => {
      // 20.5 rows of 20px fit: 20 whole rows -> lines 95..114.
      expect(computeFirstLineForBottom(114, 410, 20)).toBe(95);
    });

    it('accounts for the inline CodeLens row of a rendered line', () => {
      const heights = Array.from({ length: 30 }, (_, i) => {
        const lineNumber = 85 + i;
        return { lineNumber, heightPx: 20 + (lineNumber === 109 ? CODE_LENS_ROW_PX : 0) };
      });
      // 400px: 20 lines of 20px, minus the 18px lens row -> 19 lines (96..114).
      expect(computeFirstLineForBottom(114, 400, 20, heights)).toBe(96);
    });

    it('skips lines hidden by a fold inside the rendered range', () => {
      // Lines 101..110 are folded away and have no rendered row.
      const heights = Array.from({ length: 30 }, (_, i) => 85 + i)
        .filter((n) => n <= 100 || n > 110)
        .map((lineNumber) => ({ lineNumber, heightPx: 20 }));
      // 10 rows fit: 111..114 (4) + 95..100 (6).
      expect(computeFirstLineForBottom(114, 200, 20, heights)).toBe(95);
    });

    it('never goes above line 1 and always shows the bottom line itself', () => {
      expect(computeFirstLineForBottom(5, 1000, 20)).toBe(1);
      expect(computeFirstLineForBottom(50, 5, 20)).toBe(50);
    });

    it('computeLastFullyVisibleLine is the inverse for a given first line', () => {
      expect(computeLastFullyVisibleLine(95, 114, 410, 20)).toBe(114);
      expect(computeLastFullyVisibleLine(85, 114, 410, 20)).toBe(104);
    });
  });

  const BREADCRUMBS_TS = [
    ...Array.from({ length: 107 }, (_, i) => `// styles ${i + 1}`), // 1..107
    '})', // 108
    'export class BreadcrumbsComponent {', // 109 (gets a "0 references" CodeLens row)
    '  readonly i18n = inject(I18nService);', // 110
    '  readonly segments = input.required<readonly BreadcrumbSegment[]>();', // 111
    '  readonly segmentSelected = output<BreadcrumbSegment>();', // 112
    '}', // 113
    '', // 114
  ].join('\n');

  const BUFFER: CreateBufferOptions = {
    title: 'breadcrumbs.component.ts',
    path: '/workspace/breadcrumbs.component.ts',
    language: 'typeScript',
    text: BREADCRUMBS_TS,
  };

  async function settle(): Promise<void> {
    await vi.advanceTimersByTimeAsync(0);
  }

  async function mountShortEditor(): Promise<{
    fixture: ComponentFixture<SuperEditorComponent>;
    comp: SuperEditorComponent;
  }> {
    vi.useFakeTimers();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: new InMemoryEditorBackend() }],
    });
    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('initialBuffers', [BUFFER]);
    fixture.detectChanges();
    await comp.ready;
    await settle();
    // jsdom has no layout: apply what the ResizeObserver measures for a short editor
    // (bottom panel open) -- 20.5 text rows, fetched with the usual +2 overscan rows.
    await resizePrimary(fixture, comp, 20.5);
    await comp.buffersSvc.refreshPrimaryFrame();
    fixture.detectChanges();
    await settle();
    return { fixture, comp };
  }

  /** Applies what the ResizeObserver measures for a primary viewport of `rows` text rows. */
  async function resizePrimary(
    fixture: ComponentFixture<SuperEditorComponent>,
    comp: SuperEditorComponent,
    rows: number,
  ): Promise<void> {
    const lh = comp.lineHeightPx();
    const height = Math.round(rows * lh + VIEWPORT_VERTICAL_PADDING_PX);
    comp.viewportHeightPx.set(height);
    comp.measuredRows.set(Math.max(12, Math.ceil(height / lh) + 2));
    fixture.detectChanges();
    await settle();
    fixture.detectChanges();
    await settle();
    fixture.detectChanges();
  }

  /** Pixel height from the first rendered line through the last line of the file. */
  function renderedHeightToEnd(comp: SuperEditorComponent): number {
    const lh = comp.lineHeightPx();
    return comp
      .primaryLines()
      .reduce(
        (sum, l) =>
          sum +
          Math.max(1, l.wrapRows.length) * lh +
          (l.codeLenses.length > 0 ? CODE_LENS_ROW_PX : 0),
        0,
      );
  }

  function expectLastLineFullyVisible(comp: SuperEditorComponent): void {
    const lines = comp.primaryLines();
    expect(lines.at(-1)?.lineNumber).toBe(114);
    const contentPx = comp.viewportHeightPx() - VIEWPORT_VERTICAL_PADDING_PX;
    expect(renderedHeightToEnd(comp)).toBeLessThanOrEqual(contentPx);
  }

  it('mouse wheel reaches the end, including the CodeLens row height', async () => {
    const { fixture, comp } = await mountShortEditor();
    for (let i = 0; i < 60; i += 1) {
      comp.onViewportWheel(new WheelEvent('wheel', { deltaY: 120 }), 'primary');
      await settle();
      fixture.detectChanges();
    }
    expect(comp.primaryLines().find((l) => l.lineNumber === 109)?.codeLenses.length).toBe(1);
    expectLastLineFullyVisible(comp);
    // ... and no further than that: the line above the first one would no longer fit.
    const lh = comp.lineHeightPx();
    const contentPx = comp.viewportHeightPx() - VIEWPORT_VERTICAL_PADDING_PX;
    expect(renderedHeightToEnd(comp) + lh).toBeGreaterThan(contentPx);
  });

  it('dragging the vertical scrollbar to the bottom reaches the end', async () => {
    const { fixture, comp } = await mountShortEditor();
    const bar = fixture.nativeElement.querySelector('.se-vscroll') as HTMLElement;
    vi.spyOn(bar, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 10, 400));
    const drag = new MouseEvent('pointerdown', { clientY: 400 }) as unknown as PointerEvent;
    Object.defineProperty(drag, 'currentTarget', { value: bar });
    // A second move after the tail was rendered picks up the CodeLens row height.
    for (let i = 0; i < 3; i += 1) {
      comp.pointerSvc.scrollFromVBar(drag, 'primary');
      await settle();
      fixture.detectChanges();
    }
    expectLastLineFullyVisible(comp);
  });

  it('moving the caret to the last line scrolls it fully into view', async () => {
    const { fixture, comp } = await mountShortEditor();
    await comp.backend.setCaret(comp.activeBufferId()!, { line: 114, column: 1 });
    await comp.viewportSyncSvc.ensureCaretVisible(114, 1, 'primary');
    await settle();
    fixture.detectChanges();
    await comp.viewportSyncSvc.ensureCaretVisible(114, 1, 'primary');
    await settle();
    fixture.detectChanges();
    expectLastLineFullyVisible(comp);
  });

  it('fills the grown editor when the bottom panel is collapsed', async () => {
    const { fixture, comp } = await mountShortEditor();
    expect(comp.primaryLines().length).toBeLessThan(30);
    await resizePrimary(fixture, comp, 40.5);
    // All 40 rows that now fit are rendered, without scrolling or typing first.
    expect(comp.primaryLines().length).toBeGreaterThanOrEqual(40);
    expect(comp.primaryFirstLine()).toBe(1);
  });

  it('does not fetch an extra frame when the viewport shrinks (e.g. horizontal scrollbar appearing while typing)', async () => {
    const { fixture, comp } = await mountShortEditor();
    const getFrameSpy = vi.spyOn(comp.backend, 'getViewportFrame');
    getFrameSpy.mockClear();
    // Simulate `.se-hscroll` (10px) mounting mid-typing and shrinking the primary viewport.
    const nextHeight = comp.viewportHeightPx() - 10;
    comp.viewportHeightPx.set(nextHeight);
    comp.measuredRows.set(Math.max(12, Math.ceil(nextHeight / comp.lineHeightPx()) + 2));
    fixture.detectChanges();
    await settle();
    expect(getFrameSpy).not.toHaveBeenCalled();
  });

  it('does not fetch an extra frame when the viewport grows while the whole short file is already loaded', async () => {
    vi.useFakeTimers();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: new InMemoryEditorBackend() }],
    });
    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'short.ts',
        path: '/ws/short.ts',
        language: 'typeScript',
        text: 'export const answer = 42;\n',
      },
    ]);
    fixture.detectChanges();
    await comp.ready;
    await settle();
    await resizePrimary(fixture, comp, 20.5);
    await comp.buffersSvc.refreshPrimaryFrame();
    fixture.detectChanges();
    await settle();

    const getFrameSpy = vi.spyOn(comp.backend, 'getViewportFrame');
    getFrameSpy.mockClear();
    await resizePrimary(fixture, comp, 40.5);
    expect(getFrameSpy).not.toHaveBeenCalled();
  });

  it('skips a stale semantic-tokens frame refresh after a newer remote frame push arrives', async () => {
    vi.useFakeTimers();
    let resolveSemantic!: (updated: boolean) => void;
    const baseProvider = new DefaultEditorIntelligenceProvider();
    const semanticProvider: EditorIntelligenceProvider = Object.assign(
      Object.create(Object.getPrototypeOf(baseProvider) as object),
      baseProvider,
      {
        refreshSemanticTokens: () =>
          new Promise<boolean>((resolve) => {
            resolveSemantic = resolve;
          }),
      },
    );
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: new InMemoryEditorBackend() },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: semanticProvider },
      ],
    });
    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'shared.ts',
        path: '/ws/shared.ts',
        language: 'typeScript',
        text: 'export const answer = 42;\n',
      },
    ]);
    fixture.detectChanges();
    await comp.ready;
    await settle();
    fixture.detectChanges();

    const activeId = comp.activeBufferId()!;
    const currentFrame = comp.primaryFrame()!;
    const getFrameSpy = vi.spyOn(comp.backend, 'getViewportFrame');
    getFrameSpy.mockClear();

    // Simulate a live remote frame push advancing the document revision before semantic tokens return.
    comp.viewportSyncSvc.handleDerivedEvent({
      kind: 'frameUpdated',
      bufferId: activeId,
      frame: { ...currentFrame, documentRevision: (currentFrame.documentRevision ?? 1) + 1 },
    });
    resolveSemantic(true);
    await settle();
    expect(getFrameSpy).not.toHaveBeenCalled();
  });

  it('pulls the end of the file down when the editor grows while scrolled to the end', async () => {
    const { fixture, comp } = await mountShortEditor();
    for (let i = 0; i < 60; i += 1) {
      comp.onViewportWheel(new WheelEvent('wheel', { deltaY: 120 }), 'primary');
      await settle();
      fixture.detectChanges();
    }
    expectLastLineFullyVisible(comp);
    await resizePrimary(fixture, comp, 40.5);
    // No blank space below the last line: the first line moves up as far as the new height allows.
    expectLastLineFullyVisible(comp);
    const contentPx = comp.viewportHeightPx() - VIEWPORT_VERTICAL_PADDING_PX;
    expect(renderedHeightToEnd(comp) + comp.lineHeightPx()).toBeGreaterThan(contentPx);
  });

  describe('split pane (secondary)', () => {
    /** Split view with a secondary pane shorter than the primary one (12.5 text rows). */
    async function mountSplit(): Promise<{
      fixture: ComponentFixture<SuperEditorComponent>;
      comp: SuperEditorComponent;
    }> {
      const mounted = await mountShortEditor();
      const { fixture, comp } = mounted;
      await comp.toggleSplitView();
      fixture.detectChanges();
      await settle();
      const height = Math.round(12.5 * comp.lineHeightPx() + VIEWPORT_VERTICAL_PADDING_PX);
      comp.secondaryViewportHeightPx.set(height);
      fixture.detectChanges();
      return mounted;
    }

    function expectSecondaryLastLineFullyVisible(comp: SuperEditorComponent): void {
      const lh = comp.lineHeightPx();
      const lines = comp.secondaryLines();
      expect(lines.at(-1)?.lineNumber).toBe(114);
      const first = comp.secondaryFirstLine();
      const shown = lines
        .filter((l) => l.lineNumber >= first)
        .reduce((sum, l) => sum + Math.max(1, l.wrapRows.length) * lh, 0);
      const contentPx = comp.secondaryViewportHeightPx() - VIEWPORT_VERTICAL_PADDING_PX;
      expect(shown).toBeLessThanOrEqual(contentPx);
      // ... and no further: one more line above would no longer fit.
      expect(shown + lh).toBeGreaterThan(contentPx);
    }

    it('mouse wheel reaches the end of the secondary pane', async () => {
      const { fixture, comp } = await mountSplit();
      for (let i = 0; i < 60; i += 1) {
        comp.onViewportWheel(new WheelEvent('wheel', { deltaY: 120 }), 'secondary');
        await settle();
        fixture.detectChanges();
      }
      expectSecondaryLastLineFullyVisible(comp);
    });

    it('dragging the secondary scrollbar to the bottom reaches the end', async () => {
      const { fixture, comp } = await mountSplit();
      // `scrollFromVBar` only reads the bar's rect: a 300px tall track, pointer at its bottom.
      const target = document.createElement('div');
      vi.spyOn(target, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 10, 300));
      const drag = new MouseEvent('pointerdown', { clientY: 300 }) as unknown as PointerEvent;
      Object.defineProperty(drag, 'currentTarget', { value: target });
      comp.pointerSvc.scrollFromVBar(drag, 'secondary');
      await settle();
      fixture.detectChanges();
      expectSecondaryLastLineFullyVisible(comp);
    });

    it('caret follow shows the last line in full in the secondary pane', async () => {
      const { fixture, comp } = await mountSplit();
      await comp.viewportSyncSvc.ensureCaretVisible(114, 1, 'secondary');
      await settle();
      fixture.detectChanges();
      expectSecondaryLastLineFullyVisible(comp);
    });
  });
});
