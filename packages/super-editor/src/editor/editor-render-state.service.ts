import { Injectable, computed } from '@angular/core';
import { BreadcrumbSegment } from '@dev-commander/ui-kit';
import {
  BufferSummary,
  LargeFileProfile,
  evaluateLargeFileProfileClient,
} from '../editor-backend.models';
import { charColToVisualColMeasured } from '../editor-font-metrics';
import { analyzeHtmlTagTree, renderMarkdownGfm } from '../structured-modes';
import { measureMonospaceCharWidth } from '../editor-hit-test';
import {
  EditorCodeLens,
  EditorGitFileStatus,
  EditorInlayHint,
  EditorInlineCompletion,
} from '../editor-intelligence.models';
import { splitInlineGhostText } from '../inline-completion.helper';
import { ENCODING_LABELS, LINE_ENDING_LABELS, buildRenderedLines } from '../editor-render.helper';
import {
  EditorNextEditProposal,
  isNextEditProposalFresh,
  isNextEditSuppressed,
  resolveNextEditTabAction,
} from '../next-edit.helper';
import {
  CODE_LENS_ROW_PX,
  INLINE_HUNK_PEEK_PX,
  INLINE_PEEK_ZONE_PX,
  RenderedLineHeight,
  VIEWPORT_VERTICAL_PADDING_PX,
  computeFirstLineForBottom,
  computeLastFullyVisibleLine,
  computePositionPixelOffset,
} from '../editor-wrap-layout';
import {
  FoldRange,
  ScrollbarStripe,
  StickyLine,
  computeFoldRangesClient,
  computeStickyLinesClient,
  computeTabDisambiguators,
} from '../ide-features';
import { formatImageByteSize, imageFormatLabel, isRasterImagePath } from '../preview-images';
import { SuperEditorHost } from './editor-host.token';
import { STICKY_LINES_MAX } from '../viewport-structure.helper';

@Injectable()
export class EditorRenderStateService {
  private se!: SuperEditorHost;

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  readonly largeFileProfile = computed<LargeFileProfile>(() => {
    const id = this.se.activeBufferId();
    const frame = this.se.primaryFrame();
    const buf = this.activeBuffer();
    if (!id || !frame) {
      return evaluateLargeFileProfileClient(0, 0, 0);
    }
    // Single Source of Truth: always trust Rust's authoritative LargeFileProfile when present.
    const authoritative = frame.largeFileProfile ?? buf?.largeFileProfile;
    if (authoritative) {
      return authoritative;
    }
    const fallback = evaluateLargeFileProfileClient(
      frame.totalBytes ?? buf?.totalBytes ?? this.se.activeBufferFullText().length,
      frame.totalLines,
      frame.maxLineCols ?? 0,
    );
    const customLineThreshold = this.se.largeFileLineThreshold();
    if (!fallback.active && frame.totalLines > customLineThreshold) {
      return {
        ...fallback,
        tier: 'elevated',
        active: true,
        disableFullTextSync: true,
        viewportFoldsOnly: true,
        bannerMessage: `Elevated performance mode (${frame.totalLines} lines): folding, brackets, and sampled minimap stay active.`,
      };
    }
    return fallback;
  });

  readonly foldingDisabledByProfile = computed(() => this.largeFileProfile().disableFolding);

  readonly bracketsDisabledByProfile = computed(() => this.largeFileProfile().disableBrackets);

  readonly minimapDisabledByProfile = computed(() => this.largeFileProfile().disableMinimap);

  readonly fullTextSyncDisabledByProfile = computed(
    () => this.largeFileProfile().disableFullTextSync,
  );

  readonly wordWrapDisabledByProfile = computed(() => this.largeFileProfile().disableWordWrap);

  readonly lspDisabledByProfile = computed(() => this.largeFileProfile().disableLspSync);

  readonly effectiveScreenReaderMode = computed(
    () =>
      this.se.screenReaderMode() ||
      this.se.screenReaderPreference() === 'on' ||
      (this.se.screenReaderPreference() === 'auto' && this.se.systemScreenReaderDetected()),
  );

  readonly effectiveWordWrap = computed(
    () =>
      (this.se.wordWrap() || this.effectiveScreenReaderMode()) && !this.wordWrapDisabledByProfile(),
  );

  readonly activeTabSize = computed(() =>
    Math.max(
      1,
      Math.min(
        16,
        this.se.primaryFrame()?.tabSize ??
          this.se.primaryFrame()?.indentStyle.size ??
          this.se.defaultTabSize(),
      ),
    ),
  );

  readonly secondaryTabSize = computed(() =>
    Math.max(
      1,
      Math.min(
        16,
        this.se.secondaryFrame()?.tabSize ??
          this.se.secondaryFrame()?.indentStyle.size ??
          this.activeTabSize(),
      ),
    ),
  );

  readonly vimModeBadgeLabel = computed(() => {
    switch (this.se.vimStatus().mode) {
      case 'insert':
        return 'INSERT';
      case 'visual':
        return 'VISUAL';
      case 'visualLine':
        return 'V-LINE';
      case 'visualBlock':
        return 'V-BLOCK';
      case 'commandLine':
        return 'COMMAND';
      case 'replace':
        return 'REPLACE';
      default:
        return 'NORMAL';
    }
  });

  readonly activeCompletionOptionId = computed<string | null>(() =>
    this.se.completionOpen() && this.se.completionItems().length > 0
      ? `dc-comp-opt-${this.se.completionIndex()}`
      : null,
  );

  readonly pendingDirtyCloseBuffers = computed<readonly BufferSummary[]>(() => {
    const ids = new Set(this.se.pendingDirtyCloseIds());
    if (ids.size === 0) return [];
    return this.se.buffers().filter((b) => ids.has(b.id));
  });

  readonly activeSnippetChoices = computed<readonly string[]>(() => {
    const session = this.se.activeSnippetSession();
    if (!session) return [];
    return session.groups[session.activeGroupIdx]?.choices ?? [];
  });

  readonly lineHeightPx = computed(() =>
    Math.max(16, Math.round(this.se.fontSize() * 1.65 * 10) / 10),
  );

  readonly charWidthPx = computed(() =>
    measureMonospaceCharWidth(this.se.measuredMonoFont(), this.se.fontSize()),
  );

  readonly verticalRulerLeftPx = computed(() =>
    Math.round(this.se.gutterWidthPx() + 12 + this.se.verticalRulerColumn() * this.charWidthPx()),
  );

  readonly primaryVisibleCols = computed(() => {
    const codeW = Math.max(160, this.se.viewportWidthPx() - this.se.gutterWidthPx() - 24);
    return Math.max(20, Math.floor(codeW / Math.max(4, this.charWidthPx())));
  });

  readonly secondaryVisibleCols = computed(() => {
    const codeW = Math.max(160, this.se.secondaryViewportWidthPx() - this.se.gutterWidthPx() - 24);
    return Math.max(20, Math.floor(codeW / Math.max(4, this.charWidthPx())));
  });

  readonly frameRequestCols = computed(() =>
    this.effectiveWordWrap()
      ? 4096
      : Math.max(this.se.visibleCols(), this.primaryVisibleCols() + 16),
  );

  readonly minimapVisible = computed(
    () =>
      this.se.minimapEnabled() &&
      !this.effectiveScreenReaderMode() &&
      !this.minimapDisabledByProfile() &&
      this.se.viewportWidthPx() >= 380,
  );

  readonly isPeekAnchorVisible = computed(() => {
    const anchor = this.se.peekAnchorLine();
    if (anchor === null) return false;
    return this.primaryLines().some((l) => l.lineNumber === anchor);
  });

  readonly primaryCaretOffset = computed(() => {
    const frame = this.se.primaryFrame();
    if (!frame) return { leftPx: this.se.gutterWidthPx() + 12, topPx: 4 };
    const lines = this.primaryLines();
    const hunkLine = this.se.activeHunkPeek()?.startLine ?? null;
    const peekLine = this.se.peekLocations().length > 0 ? this.se.peekAnchorLine() : null;
    const off = computePositionPixelOffset(
      frame.caret,
      lines.map((l) => ({ lineNumber: l.lineNumber, text: l.rawText })),
      frame.firstCol,
      this.effectiveWordWrap(),
      this.primaryVisibleCols(),
      this.charWidthPx(),
      this.lineHeightPx(),
      this.se.gutterWidthPx() + 4,
      this.activeTabSize(),
      (ln) => {
        const l = lines.find((x) => x.lineNumber === ln);
        return l && l.codeLenses.length > 0 ? CODE_LENS_ROW_PX : 0;
      },
      (ln) => {
        let extra = 0;
        if (hunkLine === ln) extra += INLINE_HUNK_PEEK_PX;
        if (peekLine === ln) extra += INLINE_PEEK_ZONE_PX;
        return extra;
      },
    );
    return { leftPx: Math.round(off.leftPx), topPx: Math.round(4 + off.topPx) };
  });

  readonly imeTopPx = computed(() => this.primaryCaretOffset().topPx);

  readonly imeLeftPx = computed(() => this.primaryCaretOffset().leftPx);

  readonly secondaryCaretOffset = computed(() => {
    const frame = this.se.secondaryFrame();
    if (!frame) return { leftPx: this.se.gutterWidthPx() + 12, topPx: 4 };
    const lines = this.secondaryLines();
    const off = computePositionPixelOffset(
      frame.caret,
      lines.map((l) => ({ lineNumber: l.lineNumber, text: l.rawText })),
      frame.firstCol,
      this.effectiveWordWrap(),
      this.secondaryVisibleCols(),
      this.charWidthPx(),
      this.lineHeightPx(),
      this.se.gutterWidthPx() + 4,
      this.secondaryTabSize(),
    );
    return { leftPx: Math.round(off.leftPx), topPx: Math.round(4 + off.topPx) };
  });

  readonly secondaryImeTopPx = computed(() => this.secondaryCaretOffset().topPx);

  readonly secondaryImeLeftPx = computed(() => this.secondaryCaretOffset().leftPx);

  /**
   * Rows fetched per frame: what fits plus overscan (see `measuredRows`). Not the scroll limit:
   * use `primaryMaxFirstLine` / `primaryFitRows`, which count only what is actually visible.
   */
  readonly effectiveVisibleRows = computed(() =>
    Math.max(8, this.se.measuredRows() ?? this.se.visibleRows()),
  );

  /** Usable text height of the primary viewport (without its vertical padding). */
  readonly primaryViewportContentPx = computed(() =>
    Math.max(this.lineHeightPx(), this.se.viewportHeightPx() - VIEWPORT_VERTICAL_PADDING_PX),
  );

  /** Whole text rows that fit into the primary viewport. */
  readonly primaryFitRows = computed(() =>
    Math.max(1, Math.floor(this.primaryViewportContentPx() / this.lineHeightPx())),
  );

  /** Pixel height of every rendered primary line: wrap rows, CodeLens row and inline peeks. */
  readonly primaryRenderedLineHeights = computed<readonly RenderedLineHeight[]>(() => {
    const lh = this.lineHeightPx();
    const hunkLine = this.se.activeHunkPeek()?.startLine ?? null;
    const peekLine = this.se.peekLocations().length > 0 ? this.se.peekAnchorLine() : null;
    return this.primaryLines().map((l) => ({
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
      this.lineHeightPx(),
      this.primaryRenderedLineHeights(),
    ),
  );

  /** First line to scroll to so that `line` becomes the last fully visible primary line. */
  primaryFirstLineForBottom(line: number): number {
    return computeFirstLineForBottom(
      line,
      this.primaryViewportContentPx(),
      this.lineHeightPx(),
      this.primaryRenderedLineHeights(),
    );
  }

  /** Last fully visible primary line for the current scroll position. */
  primaryLastFullyVisibleLine(): number {
    return computeLastFullyVisibleLine(
      this.se.primaryFirstLine(),
      this.se.primaryFrame()?.totalLines ?? 1,
      this.primaryViewportContentPx(),
      this.lineHeightPx(),
      this.primaryRenderedLineHeights(),
    );
  }

  readonly activeBuffer = computed(
    () => this.se.buffers().find((b) => b.id === this.se.activeBufferId()) ?? null,
  );

  readonly isImageActiveBuffer = computed(() => {
    const buf = this.activeBuffer();
    return Boolean(buf && isRasterImagePath(buf.path ?? buf.title));
  });

  readonly secondaryBuffer = computed(() => {
    const id = this.se.secondaryBufferId() ?? this.se.activeBufferId();
    return this.se.buffers().find((b) => b.id === id) ?? null;
  });

  readonly isImageSecondaryBuffer = computed(() => {
    const buf = this.secondaryBuffer();
    return Boolean(buf && isRasterImagePath(buf.path ?? buf.title));
  });

  readonly activeImageFormatLabel = computed(() => {
    const buf = this.activeBuffer();
    return imageFormatLabel(buf?.path ?? buf?.title, this.se.activeImageMetrics()?.mime ?? null);
  });

  readonly activeImageDimensionsLabel = computed(() => {
    const img = this.se.activeImageMetrics();
    return img?.naturalWidth && img?.naturalHeight
      ? `${img.naturalWidth} x ${img.naturalHeight} px`
      : null;
  });

  readonly activeImageByteSizeLabel = computed(() => {
    const len = this.se.activeImageMetrics()?.byteLen ?? null;
    return len !== null && len > 0 ? formatImageByteSize(len) : null;
  });

  readonly isSvgActiveBuffer = computed(() => {
    const buf = this.activeBuffer();
    const target = (buf?.path ?? buf?.title ?? '').toLowerCase();
    return target.endsWith('.svg');
  });

  readonly isMarkdownActiveBuffer = computed(() => {
    const buf = this.activeBuffer();
    if (!buf) return false;
    if (buf.language === 'markdown') return true;
    const target = (buf.path ?? buf.title ?? '').toLowerCase();
    return target.endsWith('.md') || target.endsWith('.markdown') || target.endsWith('.mdx');
  });

  readonly markdownPreviewHtml = computed(() => {
    if (!this.isMarkdownActiveBuffer()) {
      return '';
    }
    return renderMarkdownGfm(this.se.activeBufferFullText()).html;
  });

  readonly fileTypePickerBuffer = computed(() => {
    const id = this.se.fileTypePickerBufferId();
    if (!id) return null;
    return this.se.buffers().find((b) => b.id === id) ?? null;
  });

  readonly activeBufferHasFileTypeOverride = computed(() => {
    const id = this.se.activeBufferId();
    return id !== null && this.se.buffersSvc.hasFileTypeOverride(id);
  });

  readonly secondaryBufferIsMoved = computed(() => {
    const secId = this.se.secondaryBufferId();
    return secId !== null && this.se.secondaryOnlyBufferIds().includes(secId);
  });

  readonly orderedBuffers = computed(() => {
    const pinned = new Set(this.se.pinnedTabIds());
    const moved = this.se.splitEnabled()
      ? new Set(this.se.secondaryOnlyBufferIds())
      : new Set<string>();
    const visible = this.se.buffers().filter((b) => !moved.has(b.id));
    const pool = visible.length > 0 ? visible : this.se.buffers();
    return [...pool.filter((b) => pinned.has(b.id)), ...pool.filter((b) => !pinned.has(b.id))];
  });

  readonly tabDisambiguators = computed(() => computeTabDisambiguators(this.orderedBuffers()));

  readonly secondaryBufferTitle = computed(() => {
    const id = this.se.secondaryBufferId() ?? this.se.activeBufferId();
    return this.se.buffers().find((b) => b.id === id)?.title ?? 'Split View';
  });

  readonly secondaryBufferGitStatus = computed<EditorGitFileStatus>(() => {
    const buf = this.secondaryBuffer();
    return buf ? this.se.buffersSvc.tabGitStatus(buf) : 'clean';
  });

  /**
   * Full text of the active buffer while `maintainsFullTextMirror()` keeps it in sync (Markdown /
   * SVG preview, backends without folds), otherwise `''`. `activeBufferFullText` itself can still
   * hold the last mirror for a moment after the predicate turned false, so derived render state
   * reads the document through this and falls back to the viewport or to backend-provided data
   * when there is no mirror.
   */
  readonly mirroredFullText = computed<string>(() => {
    const id = this.se.activeBufferId();
    return id !== null && this.se.viewportSyncSvc.maintainsFullTextMirror(id)
      ? this.se.activeBufferFullText()
      : '';
  });

  readonly foldRanges = computed<readonly FoldRange[]>(() => {
    const fromLsp = this.se.lspFoldRanges();
    if (fromLsp.length > 0) return fromLsp;
    const fromBackend = this.se.backendFoldRanges();
    if (fromBackend.length > 0) return fromBackend;
    const frame = this.se.primaryFrame();
    const text = this.mirroredFullText();
    if (!frame || !text) return [];
    return computeFoldRangesClient(text, frame.language);
  });

  /**
   * Sticky Scroll headers above the top visible line: computed from the mirrored text where one
   * is maintained, otherwise the headers the backend answered (`EditorViewportStructureService`).
   */
  readonly activeStickyLines = computed<readonly StickyLine[]>(() => {
    const frame = this.se.primaryFrame();
    const topLine = this.se.primaryFirstLine();
    if (!frame || topLine <= 1 || this.fullTextSyncDisabledByProfile()) {
      return [];
    }
    const text = this.mirroredFullText();
    if (text) {
      return computeStickyLinesClient(text, frame.language, topLine, STICKY_LINES_MAX);
    }
    // An answer for an earlier scroll position may still name headers that are visible again.
    return this.se.viewportStructureSvc.stickyLines().filter((l) => l.lineNumber < topLine);
  });

  readonly activeInlayHints = computed<readonly EditorInlayHint[]>(() => {
    const frame = this.se.primaryFrame();
    if (!frame || !this.se.showInlayHints() || this.fullTextSyncDisabledByProfile()) {
      return [];
    }
    const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;
    const text = this.mirroredFullText();
    if (text) {
      return this.se.intelligence.provideInlayHints(text, frame.language, filePath);
    }
    if (frame.firstCol !== 0 || frame.lines.length === 0) {
      return [];
    }
    const viewportText = frame.lines.map((l) => l.text).join('\n');
    const rawHints = this.se.intelligence.provideInlayHints(
      viewportText,
      frame.language,
      filePath,
      frame.lines.map((l) => l.lineNumber),
    );
    const mapped: EditorInlayHint[] = [];
    for (const hint of rawHints) {
      const actualLine = frame.lines[hint.lineNumber - 1]?.lineNumber;
      if (actualLine !== undefined) {
        mapped.push({ ...hint, lineNumber: actualLine });
      }
    }
    return mapped;
  });

  readonly activeCodeLenses = computed<readonly EditorCodeLens[]>(() => {
    const frame = this.se.primaryFrame();
    if (!frame || !this.se.showCodeLens() || this.fullTextSyncDisabledByProfile()) {
      return [];
    }
    const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;
    const text = this.mirroredFullText();
    if (text) {
      return this.se.intelligence.provideCodeLenses(text, frame.language, filePath);
    }
    if (frame.firstCol !== 0 || frame.lines.length === 0) {
      return [];
    }
    const viewportText = frame.lines.map((l) => l.text).join('\n');
    const rawLenses = this.se.intelligence.provideCodeLenses(
      viewportText,
      frame.language,
      filePath,
      frame.lines.map((l) => l.lineNumber),
    );
    const mapped: EditorCodeLens[] = [];
    for (const lens of rawLenses) {
      const actualLine = frame.lines[lens.lineNumber - 1]?.lineNumber;
      if (actualLine !== undefined) {
        mapped.push({ ...lens, lineNumber: actualLine });
      }
    }
    return mapped;
  });

  readonly activeGhostCandidate = computed<EditorInlineCompletion | null>(() => {
    if (
      !this.se.inlineCompletionEnabled() ||
      this.effectiveScreenReaderMode() ||
      this.se.largeFileMode() ||
      !this.se.editorFocused() ||
      this.se.readOnly() ||
      this.se.completionOpen() ||
      this.se.activeSnippetSession() !== null ||
      this.se.ghostDismissed()
    ) {
      return null;
    }
    const frame = this.se.primaryFrame();
    const bufId = this.se.activeBufferId();
    if (!frame || !bufId) {
      return null;
    }
    const asyncCandidates = this.se.ghostCandidates();
    const anchorBuf = this.se.ghostAnchorBufferId();
    const anchorPos = this.se.ghostAnchorPosition();
    if (
      asyncCandidates.length > 0 &&
      anchorBuf === bufId &&
      anchorPos?.line === frame.caret.line &&
      anchorPos?.column === frame.caret.column
    ) {
      const idx =
        ((this.se.ghostCandidateIndex() % asyncCandidates.length) + asyncCandidates.length) %
        asyncCandidates.length;
      return asyncCandidates[idx] ?? asyncCandidates[0] ?? null;
    }
    if (!this.se.intelligence.provideInlineCompletionsAsync) {
      // Synchronous providers complete from the text up to the caret, which the frame holds.
      const text = this.se.imeInputSvc.viewportIntelligenceText(frame);
      if (!text) return null;
      const syncGhost = this.se.intelligence.provideGhostCompletion(
        text,
        frame.language,
        frame.caret,
      );
      return syncGhost ? { text: syncGhost, displayText: syncGhost } : null;
    }
    return null;
  });

  readonly activeGhostText = computed<string | null>(
    () => this.activeGhostCandidate()?.text ?? null,
  );

  readonly activeGhostSplit = computed(() => {
    const ghost = this.activeGhostText();
    return ghost ? splitInlineGhostText(ghost) : null;
  });

  readonly activeGhostFirstLine = computed<string | null>(() => {
    const split = this.activeGhostSplit();
    return split && split.firstLine.length > 0 ? split.firstLine : null;
  });

  readonly activeGhostBlockLines = computed<readonly string[]>(
    () => this.activeGhostSplit()?.extraLines ?? [],
  );

  readonly ghostHintLabel = computed<string>(() => {
    const candidates = this.se.ghostCandidates();
    if (candidates.length > 1) {
      const activeIdx =
        (((this.se.ghostCandidateIndex() % candidates.length) + candidates.length) %
          candidates.length) +
        1;
      return `Tab · Alt+→ word · Esc · ${activeIdx}/${candidates.length} (Alt+])`;
    }
    return 'Tab · Alt+→ word · Esc';
  });

  readonly nextEditSuppressed = computed<boolean>(() =>
    isNextEditSuppressed({
      isComposing: this.se.isComposing(),
      hasActiveSnippet: this.se.activeSnippetSession() !== null,
      completionPopupOpen: this.se.completionOpen(),
      readOnly: this.se.readOnly(),
      largeFileMode: this.se.largeFileMode(),
      inlineEditOpen: this.se.inlineEditAnchor() !== null,
    }),
  );

  readonly activeNextEditProposal = computed<EditorNextEditProposal | null>(() => {
    if (this.nextEditSuppressed()) {
      return null;
    }
    const prop = this.se.nextEditProposal();
    const bufId = this.se.activeBufferId();
    if (!prop || !bufId) {
      return null;
    }
    const ver = this.se.searchA11ySvc.getBufferVersion(bufId);
    return isNextEditProposalFresh(prop, bufId, ver) ? prop : null;
  });

  readonly crossFileNextEditProposal = computed<EditorNextEditProposal | null>(() => {
    const prop = this.activeNextEditProposal();
    const bufId = this.se.activeBufferId();
    if (!prop || !bufId || prop.targetBufferId === bufId) {
      return null;
    }
    return prop;
  });

  readonly nextEditHintLabel = computed<string>(() => {
    const prop = this.activeNextEditProposal();
    const frame = this.se.primaryFrame();
    const bufId = this.se.activeBufferId();
    if (!prop || !frame || !bufId) {
      return '';
    }
    const action = resolveNextEditTabAction(prop, bufId, frame.caret, this.se.nextEditJumped());
    if (action === 'apply') {
      return 'Tab: Apply · Esc';
    }
    if (action === 'jump-cross-file') {
      return `Tab: Jump to ${prop.targetFilePath} · Esc`;
    }
    return `Tab: Jump L${prop.startLine} · Esc`;
  });

  readonly primaryTagTreeDepthMap = computed<ReadonlyMap<number, number>>(() => {
    const map = new Map<number, number>();
    if (!this.se.tagTreeHighlighting() || this.se.largeFileMode()) {
      return map;
    }
    const frame = this.se.primaryFrame();
    if (!frame || (frame.language !== 'html' && frame.language !== 'xml')) {
      return map;
    }
    const maxLevels = Math.max(1, Math.min(6, Math.round(this.se.tagTreeLevels())));
    const text = this.mirroredFullText();
    if (!text) {
      // No mirrored text (regular HTML/XML editing): depths per line answered by the backend.
      const snapshot = this.se.viewportStructureSvc.tagDepths();
      if (snapshot?.bufferId === this.se.activeBufferId()) {
        for (const [line, depth] of snapshot.depthByLine) {
          if (depth > 0) {
            map.set(line, Math.min(maxLevels, depth));
          }
        }
      }
      return map;
    }
    const spans = analyzeHtmlTagTree(text, maxLevels);
    for (const span of spans) {
      const clampedDepth = Math.min(maxLevels, Math.max(1, span.depth));
      for (let ln = span.startLine; ln <= span.endLine; ln += 1) {
        const existing = map.get(ln) ?? 0;
        if (clampedDepth > existing) {
          map.set(ln, clampedDepth);
        }
      }
    }
    return map;
  });

  readonly screenReaderStatus = computed<string>(() => {
    if (!this.effectiveScreenReaderMode()) {
      return '';
    }
    const buf = this.activeBuffer();
    const frame = this.se.primaryFrame();
    if (!buf || !frame) {
      return 'Editor empty';
    }
    const lineDiag = this.se.inlineDiagnostics().find((d) => d.lineNumber === frame.caret.line);
    const diagText = lineDiag ? ` - ${lineDiag.severity}: ${lineDiag.message}` : '';
    return `${buf.title}, line ${frame.caret.line}, column ${frame.caret.column}${diagText}`;
  });

  readonly primaryLines = computed(() => {
    this.se.fontMetrics.configure(
      this.se.measuredMonoFont(),
      this.se.fontSize(),
      this.charWidthPx(),
    );
    return buildRenderedLines(this.se.primaryFrame(), {
      lineNumberMode: this.se.lineNumberMode(),
      bracketColorization: this.se.bracketColorization() && !this.bracketsDisabledByProfile(),
      bracketSpans: this.se.primaryBracketSpans(),
      matchingBracket: this.bracketsDisabledByProfile() ? null : this.se.primaryMatchingBracket(),
      foldRanges: this.foldingDisabledByProfile() ? [] : this.foldRanges(),
      collapsedStarts: this.se.collapsedFoldStarts(),
      gitHunks: this.se.gitHunks(),
      breakpoints: this.se.breakpoints(),
      coverageLines: this.se.coverageLines(),
      testMarkers: this.se.testMarkers(),
      blameAnnotations: this.se.blameAnnotations(),
      inlineDebugValues: this.se.inlineDebugValues(),
      inlineDiagnostics: this.se.inlineDiagnostics(),
      remotePresences: this.se.remotePresences(),
      documentHighlights: this.lspDisabledByProfile() ? [] : this.se.documentHighlights(),
      linkedEditingRanges: this.lspDisabledByProfile() ? [] : this.se.linkedEditingRanges(),
      documentLinks: this.lspDisabledByProfile() ? [] : this.se.documentLinks(),
      activeDebugLine: this.se.activeDebugLine(),
      codeLenses: this.activeCodeLenses(),
      inlayHints: this.activeInlayHints(),
      showInlayHints: this.se.showInlayHints() && !this.fullTextSyncDisabledByProfile(),
      showCodeLens: this.se.showCodeLens() && !this.fullTextSyncDisabledByProfile(),
      showInlineBlame: this.se.showInlineBlame(),
      showWhitespace: this.se.showWhitespace(),
      wordWrap: this.effectiveWordWrap(),
      wrapCols: this.primaryVisibleCols(),
      charWidthPx: this.charWidthPx(),
      lineHeightPx: this.lineHeightPx(),
      fontMetrics: this.se.fontMetrics,
      spellIssues: this.se.spellcheckEnabled() ? this.se.activeSpellIssues() : [],
    });
  });

  readonly secondaryLines = computed(() => {
    this.se.fontMetrics.configure(
      this.se.measuredMonoFont(),
      this.se.fontSize(),
      this.charWidthPx(),
    );
    return buildRenderedLines(this.se.secondaryFrame(), {
      lineNumberMode: this.se.lineNumberMode(),
      bracketColorization: this.se.bracketColorization() && !this.bracketsDisabledByProfile(),
      bracketSpans: this.se.secondaryBracketSpans(),
      matchingBracket: this.bracketsDisabledByProfile() ? null : this.se.secondaryMatchingBracket(),
      foldRanges: [],
      collapsedStarts: new Set(),
      gitHunks: [],
      breakpoints: [],
      coverageLines: [],
      testMarkers: [],
      blameAnnotations: [],
      inlineDebugValues: [],
      inlineDiagnostics: [],
      remotePresences: [],
      activeDebugLine: null,
      codeLenses: [],
      inlayHints: [],
      showInlayHints: false,
      showCodeLens: false,
      showInlineBlame: false,
      showWhitespace: this.se.showWhitespace(),
      wordWrap: this.effectiveWordWrap(),
      wrapCols: this.secondaryVisibleCols(),
      charWidthPx: this.charWidthPx(),
      lineHeightPx: this.lineHeightPx(),
      fontMetrics: this.se.fontMetrics,
    });
  });

  readonly minimapSampleLines = computed(() => {
    const sliced = this.se.minimapLinesState();
    if (sliced.length > 0) return sliced;
    const text = this.mirroredFullText();
    if (text) {
      const all = text.split('\n');
      if (all.length <= 600) return all;
      const step = all.length / 600;
      const out: string[] = [];
      for (let i = 0; i < 600; i += 1) {
        out.push(all[Math.min(all.length - 1, Math.floor(i * step))] ?? '');
      }
      return out;
    }
    return (this.se.primaryFrame()?.lines ?? []).map((l) => l.text);
  });

  readonly overviewStripes = computed<readonly ScrollbarStripe[]>(() => {
    const frame = this.se.primaryFrame();
    if (!frame) return [];
    const total = Math.max(1, frame.totalLines);
    const stripes: ScrollbarStripe[] = [];
    for (const d of frame.decorations) {
      if (d.kind === 'error' || d.kind === 'warning' || d.kind === 'searchHit') {
        stripes.push({
          lineNumber: d.lineNumber,
          positionRatio: Math.min(1, Math.max(0, (d.lineNumber - 1) / total)),
          kind: d.kind,
          tooltip: d.message ?? null,
        });
      }
    }
    for (const h of this.se.gitHunks()) {
      stripes.push({
        lineNumber: h.startLine,
        positionRatio: Math.min(1, Math.max(0, (h.startLine - 1) / total)),
        kind: h.kind === 'added' ? 'vcsAdded' : h.kind === 'deleted' ? 'vcsDeleted' : 'vcsModified',
        tooltip: `Git ${h.kind} at line ${h.startLine}`,
      });
    }
    return stripes;
  });

  readonly vScrollTopPct = computed(() => {
    const frame = this.se.primaryFrame();
    const total = Math.max(1, frame?.totalVisibleLines ?? frame?.totalLines ?? 1);
    const heightPct = this.vScrollHeightPct();
    return Math.min(
      Math.max(0, 100 - heightPct),
      Math.max(0, ((this.se.primaryFirstLine() - 1) / total) * 100),
    );
  });

  readonly vScrollHeightPct = computed(() => {
    const frame = this.se.primaryFrame();
    const total = Math.max(1, frame?.totalVisibleLines ?? frame?.totalLines ?? 1);
    return Math.min(100, Math.max(8, (this.primaryFitRows() / total) * 100));
  });

  readonly secondaryVScrollTopPct = computed(() => {
    const total = Math.max(1, this.se.secondaryFrame()?.totalLines ?? 1);
    const heightPct = this.secondaryVScrollHeightPct();
    return Math.min(
      Math.max(0, 100 - heightPct),
      Math.max(0, ((this.se.secondaryFirstLine() - 1) / total) * 100),
    );
  });

  readonly secondaryVScrollHeightPct = computed(() => {
    const total = Math.max(1, this.se.secondaryFrame()?.totalLines ?? 1);
    return Math.min(100, Math.max(8, (this.effectiveVisibleRows() / total) * 100));
  });

  readonly primaryMaxFirstCol = computed(() => {
    if (this.effectiveWordWrap()) return 0;
    const frame = this.se.primaryFrame();
    if (!frame) return 0;
    const maxCols = Math.max(
      frame.maxLineCols ?? 0,
      ...frame.lines.map((l) => l.rawLength ?? l.text.length),
    );
    return Math.max(0, maxCols - this.primaryVisibleCols() + 8);
  });

  readonly hScrollWidthPct = computed(() => {
    const maxFirst = this.primaryMaxFirstCol();
    const vis = this.primaryVisibleCols();
    const total = Math.max(1, maxFirst + vis);
    return Math.min(100, Math.max(10, (vis / total) * 100));
  });

  readonly hScrollLeftPct = computed(() => {
    const maxFirst = Math.max(1, this.primaryMaxFirstCol());
    const widthPct = this.hScrollWidthPct();
    return Math.min(
      Math.max(0, 100 - widthPct),
      Math.max(0, (this.se.primaryFirstCol() / maxFirst) * (100 - widthPct)),
    );
  });

  readonly secondaryMaxFirstCol = computed(() => {
    if (this.effectiveWordWrap()) return 0;
    const frame = this.se.secondaryFrame();
    if (!frame) return 0;
    const maxCols = Math.max(
      frame.maxLineCols ?? 0,
      ...frame.lines.map((l) => l.rawLength ?? l.text.length),
    );
    return Math.max(0, maxCols - this.secondaryVisibleCols() + 8);
  });

  readonly secondaryHScrollWidthPct = computed(() => {
    const maxFirst = this.secondaryMaxFirstCol();
    const vis = this.secondaryVisibleCols();
    const total = Math.max(1, maxFirst + vis);
    return Math.min(100, Math.max(10, (vis / total) * 100));
  });

  readonly secondaryHScrollLeftPct = computed(() => {
    const maxFirst = Math.max(1, this.secondaryMaxFirstCol());
    const widthPct = this.secondaryHScrollWidthPct();
    return Math.min(
      Math.max(0, 100 - widthPct),
      Math.max(0, (this.se.secondaryFirstCol() / maxFirst) * (100 - widthPct)),
    );
  });

  readonly breadcrumbSegments = computed<readonly BreadcrumbSegment[]>(() => {
    const active = this.activeBuffer();
    if (!active) {
      return [];
    }
    const raw = (active.path ?? active.title).replace(/\\/g, '/');
    const parts = raw.split('/').filter(Boolean);
    return parts.map((label, idx) => ({
      id: parts.slice(0, idx + 1).join('/'),
      label,
      isFile: idx === parts.length - 1,
      isDir: idx < parts.length - 1,
      path: parts.slice(0, idx + 1).join('/'),
    }));
  });

  readonly caretLabel = computed(() => {
    const frame = this.se.primaryFrame();
    if (!frame) return 'Ln 1, Col 1';
    const lineObj = frame.lines.find((l) => l.lineNumber === frame.caret.line);
    const tabSize = this.activeTabSize();
    if (lineObj && lineObj.text.includes('\t')) {
      const col0 = Math.max(0, frame.caret.column - 1 - frame.firstCol);
      const visCol =
        Math.round(charColToVisualColMeasured(lineObj.text, col0, tabSize, this.se.fontMetrics)) +
        frame.firstCol +
        1;
      if (visCol !== frame.caret.column) {
        return `Ln ${frame.caret.line}, Col ${visCol}`;
      }
    }
    return `Ln ${frame.caret.line}, Col ${frame.caret.column}`;
  });

  readonly selectionLabel = computed<string | null>(() => {
    const frame = this.se.primaryFrame();
    if (!frame) return null;
    if (frame.carets.length > 1) return `${frame.carets.length} carets`;
    const first = frame.carets[0];
    if (!first) return null;
    if (first.anchor.line === first.head.line && first.anchor.column === first.head.column) {
      return null;
    }
    const lines = Math.abs(first.head.line - first.anchor.line) + 1;
    if (lines > 1) return `${lines} lines selected`;
    return `${Math.abs(first.head.column - first.anchor.column)} selected`;
  });

  readonly languageLabel = computed(() => this.se.primaryFrame()?.language ?? 'plainText');

  readonly encodingLabel = computed(
    () => ENCODING_LABELS[this.se.primaryFrame()?.encoding ?? 'utf8'],
  );

  readonly lineEndingLabel = computed(
    () => LINE_ENDING_LABELS[this.se.primaryFrame()?.lineEnding ?? 'lf'],
  );

  readonly indentLabel = computed(() => {
    const indent = this.se.primaryFrame()?.indentStyle ?? { useTabs: false, size: 2 };
    const tabSize = this.activeTabSize();
    if (indent.useTabs) {
      return `Tab Size: ${tabSize}`;
    }
    return tabSize !== indent.size
      ? `Spaces: ${indent.size} (Tab ${tabSize})`
      : `Spaces: ${tabSize}`;
  });

  readonly matchSummary = computed(() => {
    const query = this.se.searchQuery();
    if (!query) return '';
    const total = this.se.searchMatches().length;
    if (total === 0) return '0 matches';
    return `${this.se.activeMatchIndex() + 1} / ${total}`;
  });

  readonly hasUnsavedChanges = computed(() => this.se.buffers().some((b) => b.dirty));
}
