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
  WhitespaceMode,
} from './diff-backend.api';
import { tokenizeDiffSyntaxLine } from './diff-syntax.helper';
import { createBinaryDiffState } from './file-compare-binary.helper';
import { FileCompareDiffViewComponent } from './file-compare-diff-view.component';
import { FileCompareFolderController } from './file-compare-folder.controller';
import { FileCompareFolderViewComponent } from './file-compare-folder-view.component';
import { FileCompareMergeController, MergeAiSuggester } from './file-compare-merge.controller';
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
  readonly showJumpToSource = input<boolean>(false);
  readonly syncScrolling = model<boolean>(true);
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
  readonly mergeAiSuggester = input<MergeAiSuggester | null>(null);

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
  readonly jumpToSourceRequested = output<number>();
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
  readonly focusedRightLine = signal<number | null>(null);
  readonly rightScrollTopPx = signal<number>(0);
  readonly editingCell = signal<InlineEditState | null>(null);
  readonly openedPairLabels = signal<{ readonly left: string; readonly right: string } | null>(
    null,
  );

  readonly diffResult = signal<FullDiffResult>(EMPTY_DIFF_RESULT);
  readonly diffState = signal<FileCompareDiffState>({ status: 'pending' });
  readonly leftDirty = signal<boolean>(false);
  readonly rightDirty = signal<boolean>(false);
  readonly statusBanner = signal<string | null>(null);
  readonly undoStack = signal<readonly CompareUndoSnapshot[]>([]);
  readonly redoStack = signal<readonly CompareUndoSnapshot[]>([]);

  readonly scrollTopPx = signal<number>(0);
  readonly unifiedScrollTopPx = signal<number>(0);
  readonly viewportHeightPx = signal<number>(640);

  private readonly mergeCtrl = new FileCompareMergeController({
    backend: this.backend,
    aiAvailable: () => this.aiAvailable(),
    aiDisabledHint: () => this.aiDisabledHint(),
    mergeAiSuggester: () => this.mergeAiSuggester(),
    mergeTargetPath: () => this.mergeTargetPath(),
    leftPath: () => this.leftPath(),
    baseContent: () => this.baseContent(),
    mergeLeftContent: () => this.mergeLeftContent(),
    mergeRightContent: () => this.mergeRightContent(),
    pushUndoSnapshot: () => this.pushUndoSnapshot(),
    setStatusBanner: (msg) => this.statusBanner.set(msg),
    emitSaveFile: (ev) => this.saveFileRequested.emit(ev),
    emitMergedOutput: (text) => this.mergedOutput.emit(text),
  });

  readonly mergeAiBusyChunkId = this.mergeCtrl.mergeAiBusyChunkId;
  readonly mergeAiError = this.mergeCtrl.mergeAiError;
  readonly mergeAiErrorChunkId = this.mergeCtrl.mergeAiErrorChunkId;
  readonly mergeAiSuggestions = this.mergeCtrl.mergeAiSuggestions;
  readonly mergeResult = this.mergeCtrl.mergeResult;
  readonly mergeOutputText = this.mergeCtrl.mergeOutputText;
  readonly showBasePane = this.mergeCtrl.showBasePane;
  readonly manualMergeEdited = this.mergeCtrl.manualMergeEdited;
  readonly mergeOverwriteWarning = this.mergeCtrl.mergeOverwriteWarning;

  private readonly folderCtrl = new FileCompareFolderController({
    backend: this.backend,
    leftDir: () => this.leftDir(),
    rightDir: () => this.rightDir(),
    setLeftDir: (value) => this.leftDir.set(value),
    setRightDir: (value) => this.rightDir.set(value),
    setStatusBanner: (msg) => this.statusBanner.set(msg),
    openPairInSideBySide: (pair) => {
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
    },
  });

  readonly folderUseSha256 = this.folderCtrl.folderUseSha256;
  readonly folderFilter = this.folderCtrl.folderFilter;
  readonly folderEntries = this.folderCtrl.folderEntries;
  readonly selectedFolderEntry = this.folderCtrl.selectedFolderEntry;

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

  readonly effectiveRightScrollTopPx = computed(() =>
    this.syncScrolling() ? this.scrollTopPx() : this.rightScrollTopPx(),
  );

  readonly rightVirtualWindow = computed(() =>
    computeVirtualWindow(
      this.displayedSideBySideRows().length,
      this.effectiveRightScrollTopPx(),
      this.viewportHeightPx(),
    ),
  );

  readonly rightVirtualOffsetTopPx = computed(
    () => this.rightVirtualWindow().start * ROW_HEIGHT_PX,
  );

  readonly visibleRightSideBySideRows = computed<readonly IndexedSideBySideRow[]>(() => {
    const lw = this.virtualWindow();
    const rw = this.rightVirtualWindow();
    if (lw.start === rw.start && lw.end === rw.end) {
      return this.visibleSideBySideRows();
    }
    return buildVisibleSideBySideRows(
      this.displayedSideBySideRows(),
      rw.start,
      rw.end,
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
      void this.mergeCtrl.computeMerge(base, left, right);
    });

    effect(() => {
      const lDir = this.leftDir();
      const rDir = this.rightDir();
      const sha = this.folderUseSha256();
      const filter = this.folderFilter();
      void this.folderCtrl.loadFolderEntries(lDir, rDir, sha, filter);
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
    if (event.key === 'F4' && this.showJumpToSource()) {
      event.preventDefault();
      this.requestJumpToSource();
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

  toggleSyncScrolling(): void {
    const next = !this.syncScrolling();
    this.syncScrolling.set(next);
    if (next) {
      this.rightScrollTopPx.set(this.scrollTopPx());
      this.diffViewRef()?.syncRightToLeftScroll();
    }
  }

  setFocusedRightLine(line: number | null): void {
    this.focusedRightLine.set(line);
  }

  /** 1-based document line for Jump to Source (focused editor line, active hunk, or start line). */
  currentJumpDocumentLine(): number {
    const offset = this.paneMeta()?.right?.lineNumberOffset ?? 0;
    const focused = this.focusedRightLine();
    if (focused !== null && focused > 0) {
      return focused + offset;
    }
    const hunks = this.diffResult().hunks;
    if (hunks.length > 0) {
      const idx = Math.min(Math.max(0, this.activeHunkIndex()), hunks.length - 1);
      const hunk = hunks[idx];
      const rawLine = hunk.rightStart > 0 ? hunk.rightStart : Math.max(1, hunk.leftStart);
      return rawLine + offset;
    }
    return 1 + offset;
  }

  requestJumpToSource(): void {
    if (!this.showJumpToSource()) return;
    if (this.editingCell()) {
      this.commitInlineEdit();
    }
    this.jumpToSourceRequested.emit(this.currentJumpDocumentLine());
  }

  /** Replaces the right working copy and clears dirty + undo/redo state (after Apply or Refresh). */
  resetWorkingCopy(nextRightText: string): void {
    this.editingCell.set(null);
    this.focusedRightLine.set(null);
    this.rightContent.set(nextRightText);
    this.rightDirty.set(false);
    this.undoStack.set([]);
    this.redoStack.set([]);
  }

  usesDoubleChevronApply(): boolean {
    return this.paneMeta()?.applyHunkToRightLabel !== undefined;
  }

  applyHunkToRightLabelFor(index: number): string {
    return this.paneMeta()?.applyHunkToRightLabel?.(index) ?? `Apply left hunk ${index} to right`;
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
      conflictSideState: this.mergeCtrl.conflictSideState(),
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
    this.mergeCtrl.conflictSideState.set(snap.conflictSideState);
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
    this.focusedRightLine.set(null);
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
    const currentRight = this.rightContent();
    const updated = await this.backend.applyHunkToRight(this.leftContent(), currentRight, hunk);
    if (updated === currentRight) {
      return;
    }
    this.pushUndoSnapshot();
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

  // --- 3-Way Merge delegation ---
  toggleBasePane(): void {
    this.mergeCtrl.toggleBasePane();
  }
  requestMergeAiSuggestion(chunk: MergeChunk): Promise<void> {
    return this.mergeCtrl.requestMergeAiSuggestion(chunk);
  }
  applyMergeAiSuggestion(chunkId: number): Promise<void> {
    return this.mergeCtrl.applyMergeAiSuggestion(chunkId);
  }
  dismissMergeAiSuggestion(chunkId: number): void {
    this.mergeCtrl.dismissMergeAiSuggestion(chunkId);
  }
  resolveMergeChunk(
    chunkId: number,
    resolution: ConflictResolution,
    forceReplaceManual = false,
  ): Promise<void> {
    return this.mergeCtrl.resolveMergeChunk(chunkId, resolution, forceReplaceManual);
  }
  confirmOverwriteMergeWarning(): Promise<void> {
    return this.mergeCtrl.confirmOverwriteMergeWarning();
  }
  applyAllNonConflicting(): Promise<void> {
    return this.mergeCtrl.applyAllNonConflicting();
  }
  isConflictSideChecked(chunkId: number, side: 'left' | 'right'): boolean {
    return this.mergeCtrl.isConflictSideChecked(chunkId, side);
  }
  toggleConflictSide(chunkId: number, side: 'left' | 'right'): void {
    this.mergeCtrl.toggleConflictSide(chunkId, side);
  }
  resolveAllConflicts(kind: 'acceptLeft' | 'acceptRight'): Promise<void> {
    return this.mergeCtrl.resolveAllConflicts(kind);
  }
  recomputeMerge(): void {
    this.mergeCtrl.recomputeMerge();
  }
  onMergeOutputInput(event: Event): void {
    this.mergeCtrl.onMergeOutputInput(event);
  }
  emitMergedOutput(): Promise<void> {
    return this.mergeCtrl.emitMergedOutput();
  }

  // --- Folder Compare delegation ---
  onDirInput(side: 'left' | 'right', event: Event): void {
    this.folderCtrl.onDirInput(side, event);
  }
  toggleFolderSha256(): void {
    this.folderCtrl.toggleFolderSha256();
  }
  setFolderFilter(filter: DirDiffFilter): void {
    this.folderCtrl.setFolderFilter(filter);
  }
  refreshFolderCompare(): void {
    this.folderCtrl.refreshFolderCompare();
  }
  openSelectedFolderEntry(): Promise<void> {
    return this.folderCtrl.openSelectedFolderEntry();
  }
  openFolderEntryInSideBySide(entry: DirDiffEntry): Promise<void> {
    return this.folderCtrl.openFolderEntryInSideBySide(entry);
  }
  syncSelectedEntry(direction: 'leftToRight' | 'rightToLeft'): Promise<void> {
    return this.folderCtrl.syncSelectedEntry(direction);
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
    this.rightScrollTopPx.set(sideTop);
    this.unifiedScrollTopPx.set(unifiedTop);
    this.diffViewRef()?.scrollToPositions(sideTop, unifiedTop);
  }
}
