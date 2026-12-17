import { Injectable, computed } from '@angular/core';
import { EditorViewId } from '../editor-backend.models';
import {
  CODE_LENS_ROW_PX,
  INLINE_HUNK_PEEK_PX,
  INLINE_PEEK_ZONE_PX,
  RenderedLineHeight,
  VIEWPORT_VERTICAL_PADDING_PX,
  computeFirstLineForBottom,
  computeLastFullyVisibleLine,
} from '../editor-wrap-layout';
import { SuperEditorHost } from './editor-host.token';

/**
 * Vertical scroll range of both panes. Counts the rows that actually fit into the measured
 * viewport (CodeLens rows, wrap rows, inline peeks and folds included), not the rows fetched per
 * frame (`effectiveVisibleRows`, which adds overscan), so the last line can always be shown in full.
 */
@Injectable()
export class EditorScrollRangeService {
  private se!: SuperEditorHost;

  private readonly resizeSync: Record<EditorViewId, { running: boolean; again: boolean }> = {
    primary: { running: false, again: false },
    secondary: { running: false, again: false },
  };

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  /**
   * After the viewport of `pane` changed its height (bottom panel collapsed, window resized):
   * fetch a frame with the new row count and, if the pane was scrolled past its new limit, pull
   * the end of the file down. Calls during a running sync coalesce into one more pass.
   */
  async syncAfterResize(pane: EditorViewId): Promise<void> {
    const state = this.resizeSync[pane];
    if (state.running) {
      state.again = true;
      return;
    }
    state.running = true;
    try {
      do {
        state.again = false;
        if (!this.needsFrameAfterResize(pane)) {
          continue;
        }
        await this.refreshPane(pane);
        const max = this.maxFirstLine(pane);
        const first =
          pane === 'secondary' ? this.se.secondaryFirstLine() : this.se.primaryFirstLine();
        if (first > max) {
          if (pane === 'secondary') this.se.secondaryFirstLine.set(max);
          else this.se.primaryFirstLine.set(max);
          await this.refreshPane(pane);
        }
      } while (state.again);
    } finally {
      state.running = false;
    }
  }

  /**
   * Skips a redundant `editor_get_frame` IPC after a viewport resize when the current frame
   * already starts at the pane's scroll offset, stays within the scroll limit, and either holds
   * enough rows for the new height or already reaches the end of the document.
   */
  private needsFrameAfterResize(pane: EditorViewId): boolean {
    const frame = pane === 'secondary' ? this.se.secondaryFrame() : this.se.primaryFrame();
    if (!frame) return true;
    const first = pane === 'secondary' ? this.se.secondaryFirstLine() : this.se.primaryFirstLine();
    if (first > this.maxFirstLine(pane)) return true;
    if (frame.firstLine !== first) return true;
    const neededRows =
      pane === 'secondary'
        ? Math.max(this.se.render.effectiveVisibleRows(), this.secondaryFitRows() + 2)
        : this.se.render.effectiveVisibleRows();
    if (frame.lines.length >= neededRows) return false;
    const lastLoadedLine = frame.lines[frame.lines.length - 1]?.lineNumber ?? 0;
    return lastLoadedLine < frame.totalLines;
  }

  private refreshPane(pane: EditorViewId): Promise<void> {
    return pane === 'secondary'
      ? this.se.viewportSyncSvc.refreshSecondaryFrame()
      : this.se.buffersSvc.refreshPrimaryFrame();
  }

  /** Usable text height of the primary viewport (without its vertical padding). */
  readonly primaryViewportContentPx = computed(() =>
    Math.max(
      this.se.render.lineHeightPx(),
      this.se.viewportHeightPx() - VIEWPORT_VERTICAL_PADDING_PX,
    ),
  );

  /** Whole text rows that fit into the primary viewport. */
  readonly primaryFitRows = computed(() =>
    Math.max(1, Math.floor(this.primaryViewportContentPx() / this.se.render.lineHeightPx())),
  );

  /** Pixel height of every rendered primary line: wrap rows, CodeLens row and inline peeks. */
  readonly primaryRenderedLineHeights = computed<readonly RenderedLineHeight[]>(() => {
    const lh = this.se.render.lineHeightPx();
    const hunkLine = this.se.activeHunkPeek()?.startLine ?? null;
    const peekLine = this.se.peekLocations().length > 0 ? this.se.peekAnchorLine() : null;
    return this.se.render.primaryLines().map((l) => ({
      lineNumber: l.lineNumber,
      heightPx:
        Math.max(1, l.wrapRows.length) * lh +
        (l.codeLenses.length > 0 ? CODE_LENS_ROW_PX : 0) +
        (hunkLine === l.lineNumber ? INLINE_HUNK_PEEK_PX : 0) +
        (peekLine === l.lineNumber ? INLINE_PEEK_ZONE_PX : 0),
    }));
  });

  /** Scroll limit of the primary pane: the first line that still shows the last line in full. */
  readonly primaryMaxFirstLine = computed(() =>
    computeFirstLineForBottom(
      this.se.primaryFrame()?.totalLines ?? 1,
      this.primaryViewportContentPx(),
      this.se.render.lineHeightPx(),
      this.primaryRenderedLineHeights(),
    ),
  );

  /** Usable text height of the secondary (split) viewport (without its vertical padding). */
  readonly secondaryViewportContentPx = computed(() =>
    Math.max(
      this.se.render.lineHeightPx(),
      this.se.secondaryViewportHeightPx() - VIEWPORT_VERTICAL_PADDING_PX,
    ),
  );

  /** Whole text rows that fit into the secondary viewport. */
  readonly secondaryFitRows = computed(() =>
    Math.max(1, Math.floor(this.secondaryViewportContentPx() / this.se.render.lineHeightPx())),
  );

  /** Pixel height of every rendered secondary line (wrap rows; no CodeLens or peeks there). */
  readonly secondaryRenderedLineHeights = computed<readonly RenderedLineHeight[]>(() => {
    const lh = this.se.render.lineHeightPx();
    return this.se.render.secondaryLines().map((l) => ({
      lineNumber: l.lineNumber,
      heightPx: Math.max(1, l.wrapRows.length) * lh,
    }));
  });

  /** Scroll limit of the secondary pane, as `primaryMaxFirstLine`. */
  readonly secondaryMaxFirstLine = computed(() =>
    computeFirstLineForBottom(
      this.se.secondaryFrame()?.totalLines ?? 1,
      this.secondaryViewportContentPx(),
      this.se.render.lineHeightPx(),
      this.secondaryRenderedLineHeights(),
    ),
  );

  /** Highest first line `pane` may scroll to: its last line then shows in full. */
  maxFirstLine(pane: EditorViewId): number {
    return pane === 'secondary' ? this.secondaryMaxFirstLine() : this.primaryMaxFirstLine();
  }

  /** First line to scroll `pane` to so that `line` becomes its last fully visible line. */
  firstLineForBottom(line: number, pane: EditorViewId): number {
    const secondary = pane === 'secondary';
    return computeFirstLineForBottom(
      line,
      secondary ? this.secondaryViewportContentPx() : this.primaryViewportContentPx(),
      this.se.render.lineHeightPx(),
      secondary ? this.secondaryRenderedLineHeights() : this.primaryRenderedLineHeights(),
    );
  }

  /** Last fully visible line of `pane` for its current scroll position. */
  lastFullyVisibleLine(pane: EditorViewId): number {
    const secondary = pane === 'secondary';
    return computeLastFullyVisibleLine(
      secondary ? this.se.secondaryFirstLine() : this.se.primaryFirstLine(),
      (secondary ? this.se.secondaryFrame() : this.se.primaryFrame())?.totalLines ?? 1,
      secondary ? this.secondaryViewportContentPx() : this.primaryViewportContentPx(),
      this.se.render.lineHeightPx(),
      secondary ? this.secondaryRenderedLineHeights() : this.primaryRenderedLineHeights(),
    );
  }
}
