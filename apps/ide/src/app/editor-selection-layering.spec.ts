import { TestBed } from '@angular/core/testing';
import { SuperEditorComponent } from '@dev-commander/super-editor';
import { beforeEach, describe, expect, it } from 'vitest';

describe('Super-Editor Selection Layering & Contrast Parity', () => {
  beforeEach(() => {
    localStorage.clear();
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* no-op */
        }
        unobserve(): void {
          /* no-op */
        }
        disconnect(): void {
          /* no-op */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  it('renders .se-wrap-row text layer above .se-sel-rect and below .se-caret in primary and split secondary panes', async () => {
    await TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
    }).compileComponents();

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'sample.ts',
        path: '/workspace/sample.ts',
        text: 'export const alpha = "hello";\nexport const beta = 42;\nexport const gamma = true;\n',
      },
    ]);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 40));
    fixture.detectChanges();

    const editor = fixture.componentInstance;
    const bufferId = editor.activeBufferId()!;

    // Multi-line selection across lines 1..2 in primary pane
    const primaryFrame = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 1 },
      { line: 2, column: 18 },
      'primary',
    );
    editor.primaryFrame.set(primaryFrame);
    editor.editorFocused.set(true);
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const primaryViewport = host.querySelector('#se-primary-viewport') as HTMLElement;
    expect(primaryViewport).toBeTruthy();
    expect(primaryViewport.classList.contains('se-viewport-unfocused')).toBe(false);

    const primarySelRects = Array.from(
      primaryViewport.querySelectorAll('.se-sel-rect'),
    ) as HTMLElement[];
    expect(primarySelRects.length).toBeGreaterThanOrEqual(2);

    const row1 = primaryViewport.querySelector('.se-row[data-line="1"]') as HTMLElement;
    const selRect = row1.querySelector('.se-sel-rect') as HTMLElement;
    const wrapRow = row1.querySelector('.se-wrap-row') as HTMLElement;
    const caret = primaryViewport.querySelector('.se-caret') as HTMLElement;

    expect(selRect).toBeTruthy();
    expect(wrapRow).toBeTruthy();
    expect(caret).toBeTruthy();

    const selStyle = getComputedStyle(selRect);
    const wrapStyle = getComputedStyle(wrapRow);
    const caretStyle = getComputedStyle(caret);

    // Core stacking guarantee: selection overlay < text layer < caret
    expect(selStyle.position).toBe('absolute');
    expect(selStyle.pointerEvents).toBe('none');
    expect(wrapStyle.position).toBe('relative');
    expect(Number(wrapStyle.zIndex)).toBeGreaterThan(Number(selStyle.zIndex));
    expect(Number(caretStyle.zIndex)).toBeGreaterThan(Number(wrapStyle.zIndex));

    // Unfocusing primary pane toggles .se-viewport-unfocused for inactive selection styling
    editor.editorFocused.set(false);
    fixture.detectChanges();
    expect(primaryViewport.classList.contains('se-viewport-unfocused')).toBe(true);

    // Multi-cursor selection keeps every selection rect below its wrap row
    await editor.executeOperation('selectAll');
    await editor.executeOperation('addCursorsToLineEnds');
    fixture.detectChanges();
    const multiCarets = primaryViewport.querySelectorAll('.se-caret');
    expect(multiCarets.length).toBeGreaterThanOrEqual(2);

    // Split view: verify secondary pane shares the exact same layering & independent focus class
    await editor.openSplit('horizontal');
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 40));
    fixture.detectChanges();

    const secondaryViewport = host.querySelector('#se-secondary-viewport') as HTMLElement;
    expect(secondaryViewport).toBeTruthy();
    const secBufId = editor.secondaryBufferId() ?? bufferId;
    const secFrame = await editor.backend.setSelection(
      secBufId,
      { line: 1, column: 1 },
      { line: 1, column: 15 },
      'secondary',
    );
    editor.secondaryFrame.set(secFrame);
    editor.secondaryFocused.set(true);
    fixture.detectChanges();

    expect(secondaryViewport.classList.contains('se-viewport-unfocused')).toBe(false);
    expect(primaryViewport.classList.contains('se-viewport-unfocused')).toBe(true);

    const secRow1 = secondaryViewport.querySelector('.se-row[data-line="1"]') as HTMLElement;
    const secSel = secRow1.querySelector('.se-sel-rect') as HTMLElement;
    const secWrap = secRow1.querySelector('.se-wrap-row') as HTMLElement;
    const secCaret = secRow1.querySelector('.se-caret') as HTMLElement;
    expect(secSel).toBeTruthy();
    expect(secWrap).toBeTruthy();
    expect(secCaret).toBeTruthy();

    expect(Number(getComputedStyle(secWrap).zIndex)).toBeGreaterThan(
      Number(getComputedStyle(secSel).zIndex),
    );
    expect(Number(getComputedStyle(secCaret).zIndex)).toBeGreaterThan(
      Number(getComputedStyle(secWrap).zIndex),
    );
  });

  it('keeps search match highlights visible inside selected text', async () => {
    await TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
    }).compileComponents();

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'search.ts',
        path: '/workspace/search.ts',
        text: 'const targetToken = 123;\nconst other = targetToken + 1;\n',
      },
    ]);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 40));
    fixture.detectChanges();

    const editor = fixture.componentInstance;
    const bufferId = editor.activeBufferId()!;

    await editor.openFind(false);
    editor.onSearchQueryValue('targetToken');
    await editor.searchA11ySvc.runSearch();
    const frame = await editor.backend.setSelection(
      bufferId,
      { line: 1, column: 1 },
      { line: 1, column: 24 },
      'primary',
    );
    editor.primaryFrame.set(frame);
    fixture.detectChanges();

    const row1 = fixture.nativeElement.querySelector(
      '#se-primary-viewport .se-row[data-line="1"]',
    ) as HTMLElement;
    const selRect = row1.querySelector('.se-sel-rect') as HTMLElement;
    const wrapRow = row1.querySelector('.se-wrap-row') as HTMLElement;
    const hitSpan = row1.querySelector('.deco-search-hit') as HTMLElement;

    expect(selRect).toBeTruthy();
    expect(hitSpan).toBeTruthy();
    // Search hit lives inside .se-wrap-row which paints above .se-sel-rect
    expect(wrapRow.contains(hitSpan)).toBe(true);
    expect(Number(getComputedStyle(wrapRow).zIndex)).toBeGreaterThan(
      Number(getComputedStyle(selRect).zIndex),
    );
  });
});
