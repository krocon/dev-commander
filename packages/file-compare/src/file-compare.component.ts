import {
  Component,
  computed,
  effect,
  forwardRef,
  inject,
  input,
  model,
  output,
  signal,
  viewChild,
} from '@angular/core';
import {
  ConflictResolution,
  DEFAULT_DIFF_OPTIONS,
  DIFF_BACKEND_API,
  DiffAlgorithm,
  DiffBackendApi,
  DiffHunk,
  DiffOptions,
  DirDiffEntry,
  DirDiffFilter,
  FileComparePair,
  FullDiffResult,
  InMemoryDiffBackend,
  MergeChunk,
  MergeResult,
  WhitespaceMode,
} from './diff-backend.api';
import { patchMergeOutputForChunk, tokenizeDiffSyntaxLine } from './diff-syntax.helper';
import { createBinaryDiffState } from './file-compare-binary.helper';
import { FileCompareDiffViewComponent } from './file-compare-diff-view.component';
import { FileCompareFolderViewComponent } from './file-compare-folder-view.component';
import { FileCompareMergeViewComponent } from './file-compare-merge-view.component';
import { FileCompareToolbarComponent } from './file-compare-toolbar.component';
import {
  CompareUndoSnapshot,
  CompareViewMode,
  DEFAULT_BASE_SAMPLE,
  DEFAULT_LEFT_SAMPLE,
  DEFAULT_MERGE_LEFT_SAMPLE,
  DEFAULT_MERGE_RIGHT_SAMPLE,
  DEFAULT_RIGHT_SAMPLE,
  DiffInlineReviewComment,
  DisplaySideBySideItem,
  DisplayUnifiedItem,
  EMPTY_DIFF_RESULT,
  EMPTY_MERGE_RESULT,
  FILE_COMPARE_HOST,
  FileCompareDiffState,
  FileComparePaneMeta,
  FOLDER_FILTER_CHIPS,
  FileCompareSaveEvent,
  GUTTER_WIDTH_PX,
  HunkConnectorGeometry,
  IndexedSideBySideRow,
  IndexedUnifiedLine,
  InlineEditState,
  ROW_HEIGHT_PX,
  buildDisplayedSideBySideRows,
  buildDisplayedUnifiedLines,
  buildVisibleSideBySideRows,
  buildVisibleUnifiedLines,
  checkboxStateForResolution,
  computeHunkConnectors,
  computeMaxSideLineWidthCh,
  computeMaxUnifiedLineWidthCh,
  computeVirtualWindow,
  findUnifiedRowIndexForHunk,
  formatDifferenceAnnouncement,
  groupInlineReviewCommentsByLine,
  replaceLineInDocument,
} from './file-compare.models';

export type { CompareViewMode, DiffInlineReviewComment, FileCompareSaveEvent };

@Component({
  selector: 'dc-file-compare',
  imports: [
    FileCompareDiffViewComponent,
    FileCompareFolderViewComponent,
    FileCompareMergeViewComponent,
    FileCompareToolbarComponent,
  ],
  providers: [
    {
      provide: FILE_COMPARE_HOST,
      useExisting: forwardRef(() => FileCompareComponent),
    },
  ],
  host: {
    '(keydown)': 'onHostKeydown($event)',
  },
  styleUrl: './file-compare.component.css',
  template: `
    <section class="dc-fc-root" aria-label="File Compare and Merge">
      <dc-file-compare-toolbar />
      @if ((mode() === 'sideBySide' || mode() === 'unified') && !isBinaryDiff()) {
        <dc-file-compare-diff-view />
      }
      @if (mode() === 'merge') {
        <dc-file-compare-merge-view />
      }
      @if (mode() === 'folder') {
        @defer (when mode() === 'folder') {
          <dc-file-compare-folder-view />
        } @placeholder {
          <div class="dc-fc-folder-loading">Loading Folder Compare...</div>
        }
      }
    </section>
  `,
})
export class FileCompareComponent {
  private readonly backend: DiffBackendApi =
    inject(DIFF_BACKEND_API, { optional: true }) ?? new InMemoryDiffBackend();
  private readonly diffViewRef = viewChild(FileCompareDiffViewComponent);

  readonly mode = model<CompareViewMode>('sideBySide');
  readonly embedded = input<boolean>(false);
  readonly leftReadOnly = input<boolean>(false);
  readonly rightReadOnly = input<boolean>(false);
  readonly showApplyButton = input<boolean>(false);
  readonly collapseUnchanged = model<boolean>(false);
  readonly leftLabel = input<string>('Left (Original)');
  readonly rightLabel = input<string>('Right (Modified)');
  readonly baseLabel = input<string>('Base (Ancestor)');
  readonly leftPath = model<string>('');
  readonly rightPath = model<string>('');
  readonly mergeTargetPath = model<string>('');
  readonly aiAvailable = input<boolean>(false);
  readonly aiDisabledHint = input<string>('Configure an AI provider in Settings');
  readonly inlineReviewComments = input<readonly DiffInlineReviewComment[]>([]);
  readonly paneMeta = input<FileComparePaneMeta | null>(null);
  readonly mergeAiSuggester = input<
    | ((req: {
        readonly filePath: string;
        readonly baseContent: string;
        readonly leftContent: string;
        readonly rightContent: string;
      }) => Promise<{
        readonly resolvedContent: string;
        readonly explanation: string;
        readonly model: string;
      }>)
    | null
  >(null);

  readonly mergeAiBusyChunkId = signal<number | null>(null);
  readonly mergeAiError = signal<string | null>(null);
  readonly mergeAiErrorChunkId = signal<number | null>(null);
  readonly mergeAiSuggestions = signal<
    Readonly<
      Record<
        number,
        { readonly resolvedContent: string; readonly explanation: string; readonly model: string }
      >
    >
  >({});

  readonly leftContent = model<string>(DEFAULT_LEFT_SAMPLE);
  readonly rightContent = model<string>(DEFAULT_RIGHT_SAMPLE);
  readonly baseContent = model<string>(DEFAULT_BASE_SAMPLE);
  readonly mergeLeftContent = model<string>(DEFAULT_MERGE_LEFT_SAMPLE);
  readonly mergeRightContent = model<string>(DEFAULT_MERGE_RIGHT_SAMPLE);

  readonly leftDir = model<string>('/workspace/main');
  readonly rightDir = model<string>('/workspace/feature-diff');

  readonly mergedOutput = output<string>();
  readonly mergeOutputChange = output<string>();
  readonly fileOpened = output<FileComparePair>();
  readonly saveFileRequested = output<FileCompareSaveEvent>();
  readonly rightApplyRequested = output<string>();
  readonly fixReviewCommentRequested = output<DiffInlineReviewComment>();

  readonly inlineReviewCommentsByLine = computed(() =>
    groupInlineReviewCommentsByLine(this.inlineReviewComments()),
  );

  inlineReviewCommentsForLine(line: number): readonly DiffInlineReviewComment[] {
    return this.inlineReviewCommentsByLine().get(line) ?? [];
  }

  private readonly expandedSkipStarts = signal<ReadonlySet<number>>(new Set());

  readonly rowHeightPx = ROW_HEIGHT_PX;
  readonly gutterWidthPx = GUTTER_WIDTH_PX;

  readonly filterChips = FOLDER_FILTER_CHIPS;

  readonly options = signal<DiffOptions>({ ...DEFAULT_DIFF_OPTIONS });
  readonly rawEditMode = signal<boolean>(false);
  readonly activeHunkIndex = signal<number>(0);
  readonly editingCell = signal<InlineEditState | null>(null);
  readonly openedPairLabels = signal<{ readonly left: string; readonly right: string } | null>(
    null,
  );

  readonly diffResult = signal<FullDiffResult>(EMPTY_DIFF_RESULT);
  readonly diffState = signal<FileCompareDiffState>({ status: 'pending' });
  readonly mergeResult = signal<MergeResult>(EMPTY_MERGE_RESULT);
  readonly mergeOutputText = signal<string>('');
  readonly showBasePane = signal<boolean>(false);
  readonly manualMergeEdited = signal<boolean>(false);
  readonly mergeOverwriteWarning = signal<{
    readonly chunkId: number;
    readonly resolution: ConflictResolution;
  } | null>(null);
  readonly leftDirty = signal<boolean>(false);
  readonly rightDirty = signal<boolean>(false);
  readonly statusBanner = signal<string | null>(null);
  readonly undoStack = signal<readonly CompareUndoSnapshot[]>([]);
  readonly redoStack = signal<readonly CompareUndoSnapshot[]>([]);

  readonly scrollTopPx = signal<number>(0);
  readonly unifiedScrollTopPx = signal<number>(0);
  readonly viewportHeightPx = signal<number>(640);

  readonly folderUseSha256 = signal<boolean>(true);
  readonly folderFilter = signal<DirDiffFilter>('all');
  readonly folderEntries = signal<readonly DirDiffEntry[]>([]);
  readonly selectedFolderEntry = signal<DirDiffEntry | null>(null);

  private diffRequestSeq = 0;

  readonly activeLeftLabel = computed(() => this.openedPairLabels()?.left ?? this.leftLabel());
  readonly activeRightLabel = computed(() => this.openedPairLabels()?.right ?? this.rightLabel());
  readonly hunkCount = computed(() => this.diffResult().hunks.length);
  readonly differenceCountLabel = computed(() => {
    const count = this.hunkCount();
    if (count === 0) {
      return 'No differences';
    }
    return count === 1 ? '1 difference' : `${count} differences`;
  });
  private readonly binary = createBinaryDiffState(this.leftContent, this.rightContent);
  readonly isBinaryDiff = this.binary.isBinaryDiff;
  readonly binarySummaryLabel = this.binary.binarySummaryLabel;
  readonly leftHexPreview = this.binary.leftHexPreview;
  readonly rightHexPreview = this.binary.rightHexPreview;

  readonly activeHunkId = computed<number | null>(() => {
    const hunks = this.diffResult().hunks;
    if (hunks.length === 0) {
      return null;
    }
    const idx = Math.min(Math.max(0, this.activeHunkIndex()), hunks.length - 1);
    return hunks[idx].id;
  });

  readonly displayedSideBySideRows = computed<readonly DisplaySideBySideItem[]>(() =>
    buildDisplayedSideBySideRows(
      this.diffResult(),
      this.collapseUnchanged(),
      this.expandedSkipStarts(),
    ),
  );

  readonly displayedUnifiedLines = computed<readonly DisplayUnifiedItem[]>(() =>
    buildDisplayedUnifiedLines(
      this.diffResult(),
      this.collapseUnchanged(),
      this.expandedSkipStarts(),
    ),
  );

  readonly totalContentHeightPx = computed(() =>
    Math.max(ROW_HEIGHT_PX, this.displayedSideBySideRows().length * ROW_HEIGHT_PX),
  );

  readonly totalUnifiedHeightPx = computed(() =>
    Math.max(ROW_HEIGHT_PX, this.displayedUnifiedLines().length * ROW_HEIGHT_PX),
  );

  readonly virtualWindow = computed(() =>
    computeVirtualWindow(
      this.displayedSideBySideRows().length,
      this.scrollTopPx(),
      this.viewportHeightPx(),
    ),
  );

  readonly virtualOffsetTopPx = computed(() => this.virtualWindow().start * ROW_HEIGHT_PX);

  readonly visibleSideBySideRows = computed<readonly IndexedSideBySideRow[]>(() => {
    const { start, end } = this.virtualWindow();
    return buildVisibleSideBySideRows(
      this.displayedSideBySideRows(),
      start,
      end,
      tokenizeDiffSyntaxLine,
    );
  });

  readonly unifiedVirtualWindow = computed(() =>
    computeVirtualWindow(
      this.displayedUnifiedLines().length,
      this.unifiedScrollTopPx(),
      this.viewportHeightPx(),
    ),
  );

  readonly unifiedVirtualOffsetTopPx = computed(
    () => this.unifiedVirtualWindow().start * ROW_HEIGHT_PX,
  );

  readonly maxSideLineWidthCh = computed(() => computeMaxSideLineWidthCh(this.diffResult().rows));

  readonly maxUnifiedLineWidthCh = computed(() =>
    computeMaxUnifiedLineWidthCh(this.diffResult().unifiedLines),
  );

  readonly visibleUnifiedLines = computed<readonly IndexedUnifiedLine[]>(() => {
    const { start, end } = this.unifiedVirtualWindow();
    return buildVisibleUnifiedLines(
      this.displayedUnifiedLines(),
      start,
      end,
      tokenizeDiffSyntaxLine,
    );
  });

  readonly hunkConnectors = computed<readonly HunkConnectorGeometry[]>(() =>
    computeHunkConnectors(this.diffResult(), this.displayedSideBySideRows()),
  );

  readonly visibleHunkConnectors = computed<readonly HunkConnectorGeometry[]>(() => {
    const { start, end } = this.virtualWindow();
    const minPx = Math.max(0, (start - 10) * ROW_HEIGHT_PX);
    const maxPx = (end + 10) * ROW_HEIGHT_PX;
    return this.hunkConnectors().filter((c) => c.buttonTopPx >= minPx && c.buttonTopPx <= maxPx);
  });

  readonly accessibleDiffAnnouncement = signal<string>('');

  private readonly conflictSideState = signal<
    Readonly<Record<number, { readonly left: boolean; readonly right: boolean }>>
  >({});

  constructor() {
    effect(() => {
      const left = this.leftContent();
      const right = this.rightContent();
      const opts = this.options();
      void this.recomputeDiff(left, right, opts);
    });

    effect(() => {
      const base = this.baseContent();
      const left = this.mergeLeftContent();
      const right = this.mergeRightContent();
      void this.computeMerge(base, left, right);
    });

    effect(() => {
      const lDir = this.leftDir();
      const rDir = this.rightDir();
      const sha = this.folderUseSha256();
      const filter = this.folderFilter();
      void this.loadFolderEntries(lDir, rDir, sha, filter);
    });
    effect(() => {
      const mergedText = this.mergeOutputText();
      if (this.mode() === 'merge') this.mergeOutputChange.emit(mergedText);
    });
  }

  setMode(next: CompareViewMode): void {
    this.mode.set(next);
  }

  onHostKeydown(event: KeyboardEvent): void {
    const mod = event.metaKey || event.ctrlKey;
    if (mod && event.key.toLowerCase() === 'z' && !this.isTargetEditable(event.target)) {
      event.preventDefault();
      if (event.shiftKey) {
        this.redoChange();
      } else {
        this.undoChange();
      }
      return;
    }
    if (event.key === 'F7' || (event.altKey && event.key === 'F5')) {
      event.preventDefault();
      if (event.shiftKey) {
        this.prevDifference();
      } else {
        this.nextDifference();
      }
    }
  }

  private isTargetEditable(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    return (
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target.isContentEditable
    );
  }

  onSidePathInput(side: 'left' | 'right', event: Event): void {
    const val = (event.target as HTMLInputElement).value;
    if (side === 'left') this.leftPath.set(val);
    else this.rightPath.set(val);
  }

  effectivePathForSide(side: 'left' | 'right'): string {
    const explicit = (side === 'left' ? this.leftPath() : this.rightPath()).trim();
    if (explicit) return explicit;
    const opened = this.openedPairLabels();
    if (opened) return side === 'left' ? opened.left : opened.right;
    return '';
  }

  async loadSideFromDisk(side: 'left' | 'right'): Promise<void> {
    const targetPath = (side === 'left' ? this.leftPath() : this.rightPath()).trim();
    if (!targetPath || !this.backend.readTextFile) return;
    try {
      const text = await this.backend.readTextFile(targetPath);
      if (side === 'left') {
        this.leftContent.set(text);
        this.leftDirty.set(false);
      } else {
        this.rightContent.set(text);
        this.rightDirty.set(false);
      }
      this.statusBanner.set(`Loaded ${targetPath}`);
    } catch (err) {
      this.statusBanner.set(err instanceof Error ? err.message : `Failed to open ${targetPath}`);
    }
  }

  async saveSideToDisk(side: 'left' | 'right'): Promise<void> {
    const path = this.effectivePathForSide(side);
    if (!path) return;
    const content = side === 'left' ? this.leftContent() : this.rightContent();
    try {
      if (this.backend.saveTextFile) {
        await this.backend.saveTextFile(path, content);
      }
      this.saveFileRequested.emit({ side, path, content });
      if (side === 'left') this.leftDirty.set(false);
      else this.rightDirty.set(false);
      this.statusBanner.set(`Saved ${path}`);
    } catch (err) {
      this.statusBanner.set(err instanceof Error ? err.message : `Failed to save ${path}`);
    }
  }

  private captureUndoSnapshot(): CompareUndoSnapshot {
    return {
      leftContent: this.leftContent(),
      rightContent: this.rightContent(),
      leftPath: this.leftPath(),
      rightPath: this.rightPath(),
      leftDirty: this.leftDirty(),
      rightDirty: this.rightDirty(),
      mergeResult: this.mergeResult(),
      mergeOutputText: this.mergeOutputText(),
      conflictSideState: this.conflictSideState(),
      manualMergeEdited: this.manualMergeEdited(),
    };
  }

  private applyUndoSnapshot(snap: CompareUndoSnapshot): void {
    this.leftContent.set(snap.leftContent);
    this.rightContent.set(snap.rightContent);
    this.leftPath.set(snap.leftPath);
    this.rightPath.set(snap.rightPath);
    this.leftDirty.set(snap.leftDirty);
    this.rightDirty.set(snap.rightDirty);
    this.mergeResult.set(snap.mergeResult);
    this.mergeOutputText.set(snap.mergeOutputText);
    this.conflictSideState.set(snap.conflictSideState);
    this.manualMergeEdited.set(snap.manualMergeEdited);
    this.mergeOverwriteWarning.set(null);
  }

  private pushUndoSnapshot(): void {
    this.undoStack.update((prev) => [...prev.slice(-49), this.captureUndoSnapshot()]);
    this.redoStack.set([]);
  }

  undoChange(): void {
    const stack = this.undoStack();
    if (stack.length === 0) return;
    const prev = stack[stack.length - 1];
    this.undoStack.set(stack.slice(0, -1));
    this.redoStack.update((r) => [...r, this.captureUndoSnapshot()]);
    this.applyUndoSnapshot(prev);
  }

  redoChange(): void {
    const stack = this.redoStack();
    if (stack.length === 0) return;
    const next = stack[stack.length - 1];
    this.redoStack.set(stack.slice(0, -1));
    this.undoStack.update((u) => [...u, this.captureUndoSnapshot()]);
    this.applyUndoSnapshot(next);
  }

  toggleBasePane(): void {
    this.showBasePane.update((v) => !v);
  }

  nextDifference(): void {
    const count = this.hunkCount();
    if (count === 0) {
      this.accessibleDiffAnnouncement.set('No differences in current comparison.');
      return;
    }
    this.revealDifference((this.activeHunkIndex() + 1) % count);
  }

  prevDifference(): void {
    const count = this.hunkCount();
    if (count === 0) {
      this.accessibleDiffAnnouncement.set('No differences in current comparison.');
      return;
    }
    this.revealDifference((this.activeHunkIndex() - 1 + count) % count);
  }

  /** Makes difference `index` active, scrolls it into view and announces it. */
  revealDifference(index: number): void {
    this.activeHunkIndex.set(index);
    this.scrollToHunk(index);
    this.announceCurrentDifference();
  }

  announceCurrentDifference(): void {
    this.accessibleDiffAnnouncement.set(
      formatDifferenceAnnouncement(this.diffResult(), this.activeHunkIndex()),
    );
  }

  onAlgorithmChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as DiffAlgorithm;
    this.options.update((prev) => ({ ...prev, algorithm: value }));
  }

  onWhitespaceChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as WhitespaceMode;
    this.options.update((prev) => ({ ...prev, whitespace: value }));
  }

  toggleCollapseUnchanged(): void {
    this.expandedSkipStarts.set(new Set());
    this.collapseUnchanged.update((v) => !v);
  }

  expandSkippedGap(rawStartIndex: number): void {
    this.expandedSkipStarts.update((prev) => {
      const next = new Set(prev);
      next.add(rawStartIndex);
      return next;
    });
  }

  emitRightApply(): void {
    const content = this.rightContent();
    this.rightDirty.set(false);
    this.rightApplyRequested.emit(content);
    const path = this.effectivePathForSide('right');
    if (path) {
      this.saveFileRequested.emit({ side: 'right', path, content });
    }
  }

  toggleOption(field: 'ignoreCase' | 'ignoreEol'): void {
    this.options.update((prev) => ({ ...prev, [field]: !prev[field] }));
  }

  toggleRawEditMode(): void {
    this.editingCell.set(null);
    this.rawEditMode.update((prev) => !prev);
  }

  swapSides(): void {
    this.pushUndoSnapshot();
    const currentLeft = this.leftContent();
    const currentRight = this.rightContent();
    const currentLeftPath = this.leftPath();
    const currentRightPath = this.rightPath();
    const currentLeftDirty = this.leftDirty();
    const currentRightDirty = this.rightDirty();
    this.leftContent.set(currentRight);
    this.rightContent.set(currentLeft);
    this.leftPath.set(currentRightPath);
    this.rightPath.set(currentLeftPath);
    this.leftDirty.set(currentRightDirty);
    this.rightDirty.set(currentLeftDirty);
    const labels = this.openedPairLabels();
    if (labels) {
      this.openedPairLabels.set({ left: labels.right, right: labels.left });
    } else {
      this.openedPairLabels.set({ left: this.rightLabel(), right: this.leftLabel() });
    }
  }

  closeOpenedFolderPair(): void {
    this.openedPairLabels.set(null);
    this.mode.set('folder');
  }

  onRawContentChange(side: 'left' | 'right', event: Event): void {
    const value = (event.target as HTMLTextAreaElement).value;
    const current = side === 'left' ? this.leftContent() : this.rightContent();
    if (value === current) {
      return;
    }
    this.pushUndoSnapshot();
    if (side === 'left') {
      this.leftContent.set(value);
      this.leftDirty.set(true);
    } else {
      this.rightContent.set(value);
      this.rightDirty.set(true);
    }
  }

  isEditing(side: 'left' | 'right', lineNumber: number): boolean {
    const active = this.editingCell();
    return active !== null && active.side === side && active.lineNumber === lineNumber;
  }

  beginInlineEdit(side: 'left' | 'right', lineNumber: number, text: string): void {
    if ((side === 'left' && this.leftReadOnly()) || (side === 'right' && this.rightReadOnly())) {
      return;
    }
    this.editingCell.set({ side, lineNumber, draft: text });
    this.diffViewRef()?.focusInlineEdit();
  }

  updateInlineDraft(event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.editingCell.update((prev) => (prev ? { ...prev, draft: value } : null));
  }

  cancelInlineEdit(): void {
    this.editingCell.set(null);
  }

  commitInlineEdit(): void {
    const active = this.editingCell();
    if (!active) {
      return;
    }
    this.editingCell.set(null);
    const current = active.side === 'left' ? this.leftContent() : this.rightContent();
    const next = replaceLineInDocument(current, active.lineNumber, active.draft);
    if (next === null) {
      return;
    }
    this.pushUndoSnapshot();
    if (active.side === 'left') {
      this.leftContent.set(next);
      this.leftDirty.set(true);
    } else {
      this.rightContent.set(next);
      this.rightDirty.set(true);
    }
  }

  async applyHunkToRight(hunk: DiffHunk): Promise<void> {
    if (this.rightReadOnly()) {
      return;
    }
    this.pushUndoSnapshot();
    const updated = await this.backend.applyHunkToRight(
      this.leftContent(),
      this.rightContent(),
      hunk,
    );
    this.rightContent.set(updated);
    this.rightDirty.set(true);
  }

  async applyHunkToLeft(hunk: DiffHunk): Promise<void> {
    if (this.leftReadOnly()) {
      return;
    }
    this.pushUndoSnapshot();
    const updated = await this.backend.applyHunkToLeft(
      this.leftContent(),
      this.rightContent(),
      hunk,
    );
    this.leftContent.set(updated);
    this.leftDirty.set(true);
  }

  async requestMergeAiSuggestion(chunk: MergeChunk): Promise<void> {
    if (!this.aiAvailable()) {
      this.mergeAiErrorChunkId.set(chunk.id);
      this.mergeAiError.set(this.aiDisabledHint());
      return;
    }
    const suggester = this.mergeAiSuggester();
    if (!suggester) {
      this.mergeAiErrorChunkId.set(chunk.id);
      this.mergeAiError.set(this.aiDisabledHint());
      return;
    }
    this.mergeAiBusyChunkId.set(chunk.id);
    this.mergeAiError.set(null);
    this.mergeAiErrorChunkId.set(null);
    try {
      const suggestion = await suggester({
        filePath: this.mergeTargetPath() || this.leftPath() || 'merge-conflict',
        baseContent: chunk.baseLines.join('\n'),
        leftContent: chunk.leftLines.join('\n'),
        rightContent: chunk.rightLines.join('\n'),
      });
      this.mergeAiSuggestions.update((map) => ({ ...map, [chunk.id]: suggestion }));
    } catch (err) {
      this.mergeAiErrorChunkId.set(chunk.id);
      this.mergeAiError.set(
        err instanceof Error ? err.message : 'Failed to generate AI merge suggestion.',
      );
    } finally {
      this.mergeAiBusyChunkId.set(null);
    }
  }

  async applyMergeAiSuggestion(chunkId: number): Promise<void> {
    const sug = this.mergeAiSuggestions()[chunkId];
    if (!sug) {
      return;
    }
    const lines = sug.resolvedContent.length > 0 ? sug.resolvedContent.split('\n') : [];
    await this.resolveMergeChunk(chunkId, { kind: 'custom', lines });
    this.dismissMergeAiSuggestion(chunkId);
  }

  dismissMergeAiSuggestion(chunkId: number): void {
    this.mergeAiSuggestions.update((map) => {
      const next = { ...map };
      delete next[chunkId];
      return next;
    });
  }

  async resolveMergeChunk(
    chunkId: number,
    resolution: ConflictResolution,
    forceReplaceManual = false,
  ): Promise<void> {
    const prevResult = this.mergeResult();
    const prevChunk = prevResult.chunks.find((c) => c.id === chunkId);
    const updated = await this.backend.resolveConflict(prevResult, chunkId, resolution);
    const nextChunk = updated.chunks.find((c) => c.id === chunkId);

    const nextCheckboxState = checkboxStateForResolution(resolution.kind);

    if (this.manualMergeEdited() && !forceReplaceManual && prevChunk && nextChunk) {
      const patched = patchMergeOutputForChunk(
        this.mergeOutputText(),
        prevChunk,
        nextChunk,
        updated,
      );
      if (patched === null) {
        this.mergeOverwriteWarning.set({ chunkId, resolution });
        return;
      }
      this.pushUndoSnapshot();
      this.mergeResult.set(updated);
      this.conflictSideState.update((all) => ({ ...all, [chunkId]: nextCheckboxState }));
      this.mergeOutputText.set(patched);
      this.mergeOverwriteWarning.set(null);
      return;
    }

    this.pushUndoSnapshot();
    this.mergeResult.set(updated);
    this.conflictSideState.update((all) => ({ ...all, [chunkId]: nextCheckboxState }));
    const rendered = await this.backend.applyNonConflicting(updated);
    this.mergeOutputText.set(rendered);
    if (forceReplaceManual) {
      this.manualMergeEdited.set(false);
    }
    this.mergeOverwriteWarning.set(null);
  }

  async confirmOverwriteMergeWarning(): Promise<void> {
    const warn = this.mergeOverwriteWarning();
    if (!warn) return;
    await this.resolveMergeChunk(warn.chunkId, warn.resolution, true);
  }

  async applyAllNonConflicting(): Promise<void> {
    this.pushUndoSnapshot();
    const rendered = await this.backend.applyNonConflicting(this.mergeResult());
    this.mergeOutputText.set(rendered);
    this.manualMergeEdited.set(false);
    this.mergeOverwriteWarning.set(null);
  }

  isConflictSideChecked(chunkId: number, side: 'left' | 'right'): boolean {
    const state = this.conflictSideState()[chunkId];
    return side === 'left' ? !!state?.left : !!state?.right;
  }

  toggleConflictSide(chunkId: number, side: 'left' | 'right'): void {
    const prev = this.conflictSideState()[chunkId] ?? { left: false, right: false };
    const next = {
      left: side === 'left' ? !prev.left : prev.left,
      right: side === 'right' ? !prev.right : prev.right,
    };
    const resolution: ConflictResolution =
      next.left && next.right
        ? { kind: 'acceptBoth' }
        : next.left
          ? { kind: 'acceptLeft' }
          : next.right
            ? { kind: 'acceptRight' }
            : { kind: 'acceptBase' };
    void this.resolveMergeChunk(chunkId, resolution);
  }

  async resolveAllConflicts(kind: 'acceptLeft' | 'acceptRight'): Promise<void> {
    const current = this.mergeResult();
    for (const chunk of current.chunks) {
      if (chunk.kind === 'conflict' && chunk.resolvedLines === null) {
        await this.resolveMergeChunk(chunk.id, { kind });
      }
    }
  }

  recomputeMerge(): void {
    this.manualMergeEdited.set(false);
    this.mergeOverwriteWarning.set(null);
    this.conflictSideState.set({});
    void this.computeMerge(this.baseContent(), this.mergeLeftContent(), this.mergeRightContent());
  }

  onMergeOutputInput(event: Event): void {
    this.manualMergeEdited.set(true);
    this.mergeOutputText.set((event.target as HTMLTextAreaElement).value);
  }

  async emitMergedOutput(): Promise<void> {
    const text = this.mergeOutputText();
    const targetPath = this.mergeTargetPath().trim();
    if (targetPath) {
      if (this.backend.saveTextFile) {
        await this.backend.saveTextFile(targetPath, text);
      }
      this.saveFileRequested.emit({ side: 'merged', path: targetPath, content: text });
      this.statusBanner.set(`Saved merged output to ${targetPath}`);
    }
    this.mergedOutput.emit(text);
  }

  onDirInput(side: 'left' | 'right', event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    if (side === 'left') {
      this.leftDir.set(value);
    } else {
      this.rightDir.set(value);
    }
  }

  toggleFolderSha256(): void {
    this.folderUseSha256.update((prev) => !prev);
  }

  setFolderFilter(filter: DirDiffFilter): void {
    this.folderFilter.set(filter);
  }

  refreshFolderCompare(): void {
    void this.loadFolderEntries(
      this.leftDir(),
      this.rightDir(),
      this.folderUseSha256(),
      this.folderFilter(),
    );
  }

  async openSelectedFolderEntry(): Promise<void> {
    const entry = this.selectedFolderEntry();
    if (!entry || entry.isDir) {
      return;
    }
    await this.openFolderEntryInSideBySide(entry);
  }

  async openFolderEntryInSideBySide(entry: DirDiffEntry): Promise<void> {
    const pair = await this.backend.readFilePair(this.leftDir(), this.rightDir(), entry.relPath);
    this.openedPairLabels.set({ left: pair.leftLabel, right: pair.rightLabel });
    this.leftPath.set(pair.leftLabel);
    this.rightPath.set(pair.rightLabel);
    this.leftContent.set(pair.leftContent);
    this.rightContent.set(pair.rightContent);
    this.leftDirty.set(false);
    this.rightDirty.set(false);
    this.activeHunkIndex.set(0);
    this.mode.set('sideBySide');
    this.fileOpened.emit(pair);
  }

  async syncSelectedEntry(direction: 'leftToRight' | 'rightToLeft'): Promise<void> {
    const entry = this.selectedFolderEntry();
    if (!entry) {
      return;
    }
    if (direction === 'leftToRight') {
      await this.backend.syncEntryLeftToRight(this.leftDir(), this.rightDir(), entry.relPath);
    } else {
      await this.backend.syncEntryRightToLeft(this.leftDir(), this.rightDir(), entry.relPath);
    }
    await this.loadFolderEntries(
      this.leftDir(),
      this.rightDir(),
      this.folderUseSha256(),
      this.folderFilter(),
    );
  }

  private async recomputeDiff(left: string, right: string, opts: DiffOptions): Promise<void> {
    const seq = ++this.diffRequestSeq;
    this.diffState.set({ status: 'pending' });
    const result = await this.backend.computeDiff(left, right, opts).catch((err: unknown) => {
      const message = err instanceof Error ? err.message : String(err);
      if (seq === this.diffRequestSeq) this.diffState.set({ status: 'error', message });
      return null;
    });
    if (seq !== this.diffRequestSeq || result === null) {
      return;
    }
    this.diffResult.set(result);
    this.diffState.set({ status: 'ready' });
    if (result.hunks.length === 0) {
      this.activeHunkIndex.set(0);
    } else if (this.activeHunkIndex() >= result.hunks.length) {
      this.activeHunkIndex.set(result.hunks.length - 1);
    }
  }

  private async computeMerge(base: string, left: string, right: string): Promise<void> {
    const merged = await this.backend.mergeThreeWay(base, left, right);
    this.mergeResult.set(merged);
    this.manualMergeEdited.set(false);
    this.mergeOverwriteWarning.set(null);
    this.conflictSideState.set({});
    const rendered = await this.backend.applyNonConflicting(merged);
    this.mergeOutputText.set(rendered);
  }

  private async loadFolderEntries(
    leftDir: string,
    rightDir: string,
    useSha256: boolean,
    filter: DirDiffFilter,
  ): Promise<void> {
    if (!leftDir.trim() || !rightDir.trim()) {
      this.folderEntries.set([]);
      this.selectedFolderEntry.set(null);
      return;
    }
    try {
      const entries = await this.backend.compareDirectories(leftDir, rightDir, useSha256, filter);
      this.folderEntries.set(entries);
      const current = this.selectedFolderEntry();
      if (current && !entries.some((e) => e.relPath === current.relPath)) {
        this.selectedFolderEntry.set(entries[0] ?? null);
      } else if (!current && entries.length > 0) {
        this.selectedFolderEntry.set(entries[0]);
      }
    } catch (err) {
      this.folderEntries.set([]);
      this.selectedFolderEntry.set(null);
      this.statusBanner.set(err instanceof Error ? err.message : 'Failed to compare directories.');
    }
  }

  private scrollToHunk(hunkIndex: number): void {
    const connectors = this.hunkConnectors();
    const target = connectors[hunkIndex];
    if (!target) {
      return;
    }
    const sideTop = Math.max(0, (target.startRowIndex - 2) * ROW_HEIGHT_PX);
    const unifiedRowIndex = findUnifiedRowIndexForHunk(
      this.displayedUnifiedLines(),
      connectors,
      hunkIndex,
    );
    const unifiedTop = Math.max(0, (unifiedRowIndex - 2) * ROW_HEIGHT_PX);

    this.scrollTopPx.set(sideTop);
    this.unifiedScrollTopPx.set(unifiedTop);
    this.diffViewRef()?.scrollToPositions(sideTop, unifiedTop);
  }
}
