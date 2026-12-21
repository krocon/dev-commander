import { EditorGitContextResolver } from './editor-context-menus.helper';
import {
  Component,
  DestroyRef,
  Injector,
  forwardRef,
  inject,
  input,
  model,
  output,
  signal,
  viewChild,
} from '@angular/core';
import {
  BreadcrumbSegment,
  ContextMenuService,
  DcIconName,
  KeyboardDispatcherService,
  SplitPaneComponent,
} from '@dev-commander/ui-kit';
import { ModalDialogComponent } from '@dev-commander/ui-kit/modal-dialog';
import {
  ClientCompletionFrecencyScorer,
  CompletionCaseSensitivity,
} from './completion-ranking.helper';
import { ActiveHippieSession } from './hippie-completion.helper';
import { EDITOR_BACKEND_API } from './editor-backend.token';
import {
  BracketColorSpan,
  BufferSummary,
  CreateBufferOptions,
  ELEVATED_FILE_MAX_LINES,
  EditorPosition,
  EditorViewId,
  LanguageId,
  MatchingBracketPair,
  SearchMatch,
  SearchOptions,
  SpellIssue,
  ViewportFrame,
  VimStatusDto,
} from './editor-backend.models';
import {
  ScreenReaderTextareaState,
  buildScreenReaderTextareaState,
  detectSystemScreenReaderPreference,
} from './editor-a11y.helper';
import { EditorAccessibilityHelpDialogComponent } from './editor-accessibility-help-dialog.component';
import { EditorFontMetricsCache } from './editor-font-metrics';
import { EditorClipboardService } from './editor-clipboard.service';
import type { CompareWithClipboardOutcome } from './editor-compare-clipboard.models';
import { EditorColorPickerComponent } from './editor-color-picker.component';
import type { ActiveColorPickerRequest } from './editor-color-picker.component';
import {
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorBlameAnnotation,
  EditorBookmarkMarker,
  EditorBreakpoint,
  EditorCodeActionItem,
  EditorCodeLens,
  EditorCompletionItem,
  EditorCoverageLine,
  EditorTestGutterMarker,
  EditorDocumentHighlight,
  EditorDocumentLink,
  EditorGitFileStatus,
  EditorGitHunk,
  EditorHoverCard,
  EditorInlineCompletion,
  EditorInlineDebugValue,
  EditorInlineDiagnostic,
  EditorPeekLocation,
  EditorRemotePresence,
  EditorSignatureHelp,
  EditorTabActionEvent,
  EditorWorkspaceEditPayload,
} from './editor-intelligence.models';
import { EditorClipboardPopupComponent } from './editor-deferred-overlays.component';
import {
  EditorCompletionPopupComponent,
  EditorFloatingOverlaysComponent,
  EditorSnippetChoicesPopupComponent,
} from './editor-overlays.component';
import { ActiveSnippetSession } from './snippet-session.helper';
import { EditorFindBarComponent } from './editor-find-bar.component';
import {
  EditorBannersComponent,
  EditorEncodingPickerComponent,
  EditorFileTypePickerComponent,
  EditorStickyBarComponent,
} from './editor-pickers.component';
import { EditorImageViewerComponent } from './editor-image-viewer.component';
import type { EditorImageMetrics } from './editor-image-viewer.component';
import type {
  InlineEditMentionChip,
  InlineEditMentionOption,
} from './editor-inline-edit-zone.component';
import { InlineEditAnchor, InlineEditHunk } from './inline-edit.helper';
import { EditorNextEditProposal } from './next-edit.helper';
import { EditorSvgPreviewComponent } from './editor-svg-preview.component';
import type { SvgPreviewMode } from './editor-svg-preview.component';
import { FoldRange, LineNumberMode } from './ide-features';
import { ImageAssetLoader, PreviewImageLoader } from './preview-images';
import { EditorMarkdownPreviewComponent } from './editor-markdown-preview.component';
import { NotebookEditorComponent } from './notebook/notebook-editor.component';
import { registerSuperEditorEffects } from './editor/editor-effects.helper';
import {
  ClosedTabRecord,
  MarkdownPreviewMode,
  EditorSecondaryPaneHandle,
  SUPER_EDITOR_HOST,
} from './editor/editor-host.token';
import { EditorPrimaryPaneComponent } from './editor/editor-primary-pane.component';
import { EditorRenderStateService } from './editor/editor-render-state.service';
import { EditorScrollRangeService } from './editor/editor-scroll-range.service';
import { EditorSecondaryPaneComponent } from './editor/editor-secondary-pane.component';
import { EditorStatusStripComponent } from './editor/editor-status-strip.component';
import { EditorTabBarComponent } from './editor/editor-tab-bar.component';
import { EditorBuffersService } from './editor/editor-buffers.service';
import { EditorSearchA11yService } from './editor/editor-search-a11y.service';
import { EditorAiInlineService } from './editor/editor-ai-inline.service';
import { EditorCompletionService } from './editor/editor-completion.service';
import { EditorIntellisenseService } from './editor/editor-intellisense.service';
import { EditorPointerService } from './editor/editor-pointer.service';
import { EditorMenusTabsService } from './editor/editor-menus-tabs.service';
import { EditorKeyboardService } from './editor/editor-keyboard.service';
import { EditorImeInputService } from './editor/editor-ime-input.service';
import { EditorViewportStructureService } from './editor/editor-viewport-structure.service';
import { EditorViewportSyncService } from './editor/editor-viewport-sync.service';

export type { MarkdownPreviewMode };

@Component({
  selector: 'dc-super-editor',
  imports: [
    EditorPrimaryPaneComponent,
    EditorSecondaryPaneComponent,
    EditorStatusStripComponent,
    EditorTabBarComponent,
    SplitPaneComponent,
    EditorColorPickerComponent,
    EditorCompletionPopupComponent,
    EditorSnippetChoicesPopupComponent,
    EditorFloatingOverlaysComponent,
    EditorClipboardPopupComponent,
    EditorImageViewerComponent,
    EditorMarkdownPreviewComponent,
    NotebookEditorComponent,
    EditorSvgPreviewComponent,
    EditorFileTypePickerComponent,
    EditorEncodingPickerComponent,
    EditorBannersComponent,
    EditorFindBarComponent,
    EditorStickyBarComponent,
    EditorAccessibilityHelpDialogComponent,
    ModalDialogComponent,
  ],
  providers: [
    EditorRenderStateService,
    EditorScrollRangeService,
    EditorBuffersService,
    EditorSearchA11yService,
    EditorAiInlineService,
    EditorCompletionService,
    EditorIntellisenseService,
    EditorPointerService,
    EditorMenusTabsService,
    EditorKeyboardService,
    EditorImeInputService,
    EditorViewportSyncService,
    EditorViewportStructureService,
    { provide: SUPER_EDITOR_HOST, useExisting: forwardRef(() => SuperEditorComponent) },
  ],
  templateUrl: './super-editor.component.html',
  styleUrl: './super-editor.component.css',
  host: {
    class: 'dc-super-editor-host',
    '[style.--ed-font-size.px]': 'fontSize()',
    '[style.--ed-caret-blink-ms.ms]': 'caretBlinkMs()',
    '[style.--ed-tag-tree-opacity]': 'tagTreeOpacity()',
    '[style.--se-tab-size]': 'activeTabSize()',
    '[attr.data-show-line-numbers]': 'showLineNumbers()',
    '[attr.data-caret-blink]': 'caretBlinkEnabled() && !effectiveScreenReaderMode()',
    '[attr.data-caret-smooth-blink]': 'smoothCaretBlinking()',
    '[attr.data-caret-full-height]': 'fullLineHeightCaret()',
    '[attr.data-show-color-previews]': 'showColorPreviews()',
    '[attr.data-screen-reader]': 'effectiveScreenReaderMode()',
    '[attr.data-vim-mode]': 'vimEnabled() ? vimStatus().mode : null',
    '[attr.data-tag-tree]': 'tagTreeHighlighting()',
    '[class.se-ligatures]': 'fontLigatures()',
    '[class.se-word-wrap]': 'effectiveWordWrap()',
    '[class.se-unfocused]': '!editorFocused()',
    '[class.se-dim-inactive]': 'dimInactivePane() && !editorFocused()',
    '[class.se-readonly]': 'readOnly()',
  },
})
export class SuperEditorComponent {
  readonly render = inject(EditorRenderStateService);
  readonly scrollRange = inject(EditorScrollRangeService);
  readonly buffersSvc = inject(EditorBuffersService);
  readonly searchA11ySvc = inject(EditorSearchA11yService);
  readonly aiInlineSvc = inject(EditorAiInlineService);
  readonly completionSvc = inject(EditorCompletionService);
  readonly intellisenseSvc = inject(EditorIntellisenseService);
  readonly pointerSvc = inject(EditorPointerService);
  readonly menusTabsSvc = inject(EditorMenusTabsService);
  readonly keyboardSvc = inject(EditorKeyboardService);
  readonly imeInputSvc = inject(EditorImeInputService);
  readonly viewportSyncSvc = inject(EditorViewportSyncService);
  readonly viewportStructureSvc = inject(EditorViewportStructureService);
  private readonly primaryPaneRef = viewChild(EditorPrimaryPaneComponent);
  private readonly secondaryPaneRef = viewChild<EditorSecondaryPaneHandle>('secondaryPane');

  imeInput = () => this.primaryPaneRef()?.imeInput();
  secondaryImeInput = () => this.secondaryPaneRef()?.secondaryImeInput();
  primaryViewport = () => this.primaryPaneRef()?.primaryViewport();
  secondaryViewport = () => this.secondaryPaneRef()?.secondaryViewport();
  inlineEditZoneRef = () => this.primaryPaneRef()?.inlineEditZoneRef();

  readonly backend = inject(EDITOR_BACKEND_API);
  readonly injector = inject(Injector);
  readonly intelligence = inject(EDITOR_INTELLIGENCE_PROVIDER);
  readonly clipboard = inject(EditorClipboardService);
  readonly contextMenu = inject(ContextMenuService);
  readonly keyboardDispatcher = inject(KeyboardDispatcherService, { optional: true });
  readonly destroyRef = inject(DestroyRef);
  readonly initialBuffers = input<readonly CreateBufferOptions[]>([]);
  readonly initialFilePaths = input<readonly string[]>([]);
  readonly allowEmpty = input<boolean>(false);
  readonly visibleRows = input<number>(40);
  readonly visibleCols = input<number>(160);
  readonly fontSize = model<number>(13);
  readonly gitFileStatuses = input<ReadonlyMap<string, EditorGitFileStatus>>(new Map());
  /** Git facts per file path for the `Git >` menus; without it repository commands are off. */
  readonly gitContextResolver = input<EditorGitContextResolver | null>(null);
  readonly gitHunks = input<readonly EditorGitHunk[]>([]);
  readonly blameAnnotations = input<readonly EditorBlameAnnotation[]>([]);
  readonly bookmarks = input<readonly EditorBookmarkMarker[]>([]);
  readonly breakpoints = input<readonly EditorBreakpoint[]>([]);
  readonly inlineDebugValues = input<readonly EditorInlineDebugValue[]>([]);
  readonly activeDebugLine = input<number | null>(null);
  readonly coverageLines = input<readonly EditorCoverageLine[]>([]);
  readonly testMarkers = input<readonly EditorTestGutterMarker[]>([]);
  readonly inlineDiagnostics = input<readonly EditorInlineDiagnostic[]>([]);
  readonly remotePresences = input<readonly EditorRemotePresence[]>([]);
  readonly followingUser = input<string | null>(null);
  readonly followPausedExternal = input<boolean | null>(null);
  readonly ignoredPaths = input<readonly string[]>([]);
  readonly unmodifiedPaths = input<readonly string[] | null>(null);
  readonly largeFileLineThreshold = input<number>(ELEVATED_FILE_MAX_LINES);
  readonly readOnly = model<boolean>(false);
  readonly showErrorLens = model<boolean>(true);
  readonly typewriterScroll = model<boolean>(false);
  readonly dimInactivePane = input<boolean>(false);
  /** Shows `Compare with Clipboard` in the editor context menu (only hosts that handle it). */
  readonly compareWithClipboardEnabled = input<boolean>(false);
  readonly minimapEnabled = model<boolean>(true);
  readonly stickyScrollEnabled = model<boolean>(false);
  readonly wordWrap = model<boolean>(false);
  readonly bracketColorization = model<boolean>(true);
  readonly showInlayHints = model<boolean>(true);
  readonly showCodeLens = model<boolean>(true);
  readonly showInlineBlame = model<boolean>(false);
  readonly showWhitespace = model<boolean>(false);
  readonly showVerticalRuler = model<boolean>(true);
  readonly verticalRulerColumn = input<number>(100);
  readonly fontLigatures = model<boolean>(true);
  readonly blockCaret = model<boolean>(false);
  readonly colorCodedTabs = model<boolean>(true);
  readonly showStatusBar = input<boolean>(true);
  readonly showLineNumbers = model<boolean>(true);
  readonly caretBlinkEnabled = input<boolean>(true);
  /** Half-cycle blink interval in ms (e.g. 500ms visible + 500ms hidden = 1000ms full cycle). */
  readonly caretBlinkMs = input<number>(500);
  readonly smoothCaretBlinking = input<boolean>(false);
  readonly fullLineHeightCaret = input<boolean>(false);
  readonly showColorPreviews = input<boolean>(true);
  readonly mouseWheelZoom = input<boolean>(true);
  readonly dragAndDropCode = input<boolean>(true);
  readonly inlineCompletionEnabled = input<boolean>(true);
  readonly inlineCompletionDelayMs = input<number>(250);
  readonly nextEditEnabled = input<boolean>(false);
  readonly inlineEditMentionOptions = input<readonly InlineEditMentionOption[]>([]);
  readonly nextEditCrossFileJumpRequested = output<EditorNextEditProposal>();
  readonly inlineEditStreamRequested = output<{
    readonly anchor: InlineEditAnchor;
    readonly filePath: string;
    readonly language: LanguageId;
    readonly originalCode: string;
    readonly surroundingPrefix: string;
    readonly surroundingSuffix: string;
    readonly instruction: string;
    readonly isFollowUp: boolean;
    readonly mentions: readonly InlineEditMentionChip[];
  }>();
  readonly inlineEditStopRequested = output<void>();
  readonly inlineEditMentionQueryChanged = output<string>();
  readonly inlineEditMentionRequested = output<InlineEditMentionOption>();
  readonly screenReaderMode = input<boolean>(false);
  readonly screenReaderPreference = input<'auto' | 'on' | 'off'>('off');
  readonly tabFocusMode = model<boolean>(false);
  readonly defaultTabSize = input<number>(2);
  readonly insertSpaces = input<boolean>(true);
  readonly detectEditorConfig = input<boolean>(true);
  readonly spellcheckEnabled = input<boolean>(false);
  readonly vimEnabled = input<boolean>(false);
  readonly vimUseCtrlKeys = input<boolean>(true);
  readonly vimPassthroughKeys = input<readonly string[]>([]);
  readonly vimStatusChange = output<VimStatusDto>();
  readonly vimCloseRequested = output<'close' | 'saveAndClose' | 'forceClose'>();
  readonly screenReaderModeToggleRequested = output<void>();
  readonly tagTreeHighlighting = input<boolean>(true);
  readonly tagTreeLevels = input<number>(4);
  readonly tagTreeOpacity = input<number>(0.25);
  readonly autoPopupEnabled = input<boolean>(true);
  readonly autoPopupDelayMs = input<number>(60);
  readonly completionCaseSensitivity = input<CompletionCaseSensitivity>('firstLetter');
  readonly sortByFrecency = input<boolean>(true);
  readonly showDocumentationPopup = input<boolean>(true);
  readonly showParameterInfoPopup = input<boolean>(true);
  readonly insertSelectedOnCommitChars = input<boolean>(false);
  readonly tabAcceptMode = input<'replace' | 'insert'>('replace');
  readonly postfixExpandKey = input<'tab' | 'enter' | 'space'>('tab');
  readonly disabledPostfixIds = input<readonly string[]>([]);
  readonly lineNumberMode = model<LineNumberMode>('absolute');
  readonly activeBufferChange = output<BufferSummary | null>();
  readonly activeFrameChange = output<ViewportFrame | null>();
  readonly activeImageMetricsChange = output<EditorImageMetrics | null>();
  readonly bufferSaved = output<BufferSummary>();
  readonly runScript = output<string>();
  readonly debugScript = output<string>();
  readonly runTest = output<{
    readonly filePath: string;
    readonly line: number;
    readonly testName: string;
    readonly testId?: string;
    readonly framework?: string;
  }>();
  readonly debugTest = output<{
    readonly filePath: string;
    readonly line: number;
    readonly testName: string;
    readonly framework?: string;
  }>();
  readonly breadcrumbSelected = output<BreadcrumbSegment>();
  readonly breakpointToggled = output<number>();
  readonly bookmarkToggled = output<number>();
  readonly bookmarkMnemonicRequested = output<number>();
  readonly bookmarksOverviewRequested = output<void>();
  readonly stageGitHunk = output<EditorGitHunk>();
  readonly revertGitHunk = output<EditorGitHunk>();
  readonly codeLensActivated = output<EditorCodeLens>();
  readonly tabActionRequested = output<EditorTabActionEvent>();
  readonly resumeFollow = output<void>();
  readonly followPausedChange = output<boolean>();
  readonly workspaceEditRequested = output<EditorWorkspaceEditPayload>();
  readonly documentLinkActivated = output<EditorDocumentLink>();
  readonly aiCodeActionRequested = output<{
    readonly filePath: string;
    readonly line: number;
    readonly selectedText: string;
    readonly language: LanguageId;
  }>();
  /** Outcome of `Compare with Clipboard` (Prompt 036); see `compareWithClipboardEnabled`. */
  readonly compareWithClipboardRequested = output<CompareWithClipboardOutcome>();
  /** `true` while snapshot and clipboard read of `Compare with Clipboard` run. */
  readonly compareWithClipboardBusy = output<boolean>();
  readonly newAgentTaskFromSelectionRequested = output<{
    readonly filePath: string;
    readonly line: number;
    readonly selection: string;
  }>();
  readonly findBar = viewChild<{ hasFocus(): boolean; focusInput(query?: string): void }>(
    'findBar',
  );
  resolveReady: () => void = () => undefined;
  readonly ready = new Promise<void>((resolve) => {
    this.resolveReady = resolve;
  });
  readonly buffers = signal<BufferSummary[]>([]);
  readonly activeBufferId = signal<string | null>(null);
  readonly secondaryBufferId = signal<string | null>(null);
  readonly primaryFrame = signal<ViewportFrame | null>(null);
  readonly secondaryFrame = signal<ViewportFrame | null>(null);
  readonly primaryFirstLine = signal<number>(1);
  readonly primaryFirstCol = signal<number>(0);
  readonly secondaryFirstLine = signal<number>(1);
  readonly secondaryFirstCol = signal<number>(0);
  readonly splitEnabled = signal<boolean>(false);
  readonly splitDirection = signal<'horizontal' | 'vertical'>('horizontal');
  readonly splitRatio = signal<number>(0.5);
  readonly activePane = signal<EditorViewId>('primary');
  readonly editorFocused = signal<boolean>(false);
  readonly secondaryFocused = signal<boolean>(false);
  readonly measuredRows = signal<number | null>(null);
  readonly viewportWidthPx = signal<number>(800);
  readonly viewportHeightPx = signal<number>(500);
  readonly secondaryViewportWidthPx = signal<number>(500);
  readonly secondaryViewportHeightPx = signal<number>(500);
  readonly measuredMonoFont = signal<string>('JetBrains Mono, Menlo, monospace');
  readonly gutterWidthPx = signal<number>(74);
  readonly primaryBracketSpans = signal<readonly BracketColorSpan[]>([]);
  readonly secondaryBracketSpans = signal<readonly BracketColorSpan[]>([]);
  readonly primaryMatchingBracket = signal<MatchingBracketPair | null>(null);
  readonly secondaryMatchingBracket = signal<MatchingBracketPair | null>(null);
  readonly minimapLinesState = signal<readonly string[]>([]);
  readonly backendFoldRanges = signal<readonly FoldRange[]>([]);
  readonly lspFoldRanges = signal<readonly FoldRange[]>([]);
  readonly documentHighlights = signal<readonly EditorDocumentHighlight[]>([]);
  readonly linkedEditingRanges = signal<
    readonly { readonly start: EditorPosition; readonly end: EditorPosition }[]
  >([]);
  readonly documentLinks = signal<readonly EditorDocumentLink[]>([]);
  caretIntelligenceTimer: ReturnType<typeof setTimeout> | null = null;
  caretIntelligenceSeq = 0;
  semanticRefreshSeq = 0;
  selectionRangeHistory: {
    readonly bufferId: string;
    readonly anchor: EditorPosition;
    readonly head: EditorPosition;
  }[] = [];
  readonly hoverAnchorLeftPx = signal<number | null>(null);
  readonly hoverAnchorTopPx = signal<number | null>(null);
  readonly peekAnchorLine = signal<number | null>(null);
  readonly pinnedTabIds = signal<readonly string[]>([]);
  readonly previewBufferId = signal<string | null>(null);
  readonly secondaryOnlyBufferIds = signal<readonly string[]>([]);
  readonly fileTypePickerBufferId = signal<string | null>(null);
  readonly fileTypeOverrides = signal<Readonly<Record<string, LanguageId>>>({});
  readonly encodingPickerOpen = signal<boolean>(false);
  readonly ignoredInFiles = signal<Readonly<Record<string, readonly string[]>>>({});
  readonly largeFileMode = signal<boolean>(false);
  readonly systemScreenReaderDetected = signal<boolean>(detectSystemScreenReaderPreference());
  readonly accessibilityHelpOpen = signal<boolean>(false);
  readonly livePoliteMessage = signal<string>('');
  readonly liveAssertiveMessage = signal<string>('');
  readonly activeSpellIssues = signal<readonly SpellIssue[]>([]);
  readonly vimStatus = signal<VimStatusDto>({
    enabled: false,
    mode: 'normal',
    pendingKeys: '',
    commandPrefix: '',
    commandLine: '',
    recordingRegister: null,
    activeRegister: null,
    searchPattern: null,
    statusMessage: null,
  });
  readonly fontMetrics = new EditorFontMetricsCache();
  primaryTextareaState: ScreenReaderTextareaState = buildScreenReaderTextareaState(null, false);
  secondaryTextareaState: ScreenReaderTextareaState = buildScreenReaderTextareaState(null, false);
  isSyncingTextarea = false;
  livePoliteTimer: ReturnType<typeof setTimeout> | null = null;
  spellcheckTimer: ReturnType<typeof setTimeout> | null = null;
  lastAnnouncedContextKey = '';
  activeDiffHunkIndex = -1;
  readonly readOnlyHint = signal<string | null>(null);
  readonly pendingDirtyCloseIds = signal<readonly string[]>([]);
  readonly bufferScrollPositions = new Map<string, { firstLine: number; firstCol: number }>();
  readonly bufferReadOnlyOverrides = new Map<string, boolean>();
  /** Locked read-only snapshot tabs (buffer id -> banner text), see `openReadOnlySnapshot`. */
  readonly lockedSnapshotHints = new Map<string, string>();
  readonly followPaused = signal<boolean>(false);
  readonly svgViewMode = signal<SvgPreviewMode>('split');
  readonly svgModes: readonly { readonly id: SvgPreviewMode; readonly label: string }[] = [
    { id: 'source', label: 'Source' },
    { id: 'split', label: 'Split' },
    { id: 'preview', label: 'Preview' },
  ];
  readonly markdownViewMode = model<MarkdownPreviewMode>('split');
  readonly markdownModes: readonly {
    readonly id: MarkdownPreviewMode;
    readonly icon: DcIconName;
    readonly title: string;
  }[] = [
    { id: 'source', icon: 'file-text', title: 'Editor Only' },
    { id: 'split', icon: 'split-horizontal', title: 'Editor and Preview (Split)' },
    { id: 'preview', icon: 'file-image', title: 'Preview Only' },
  ];
  readonly closedTabStack: ClosedTabRecord[] = [];
  readonly largeFileBannerDismissed = new Set<string>();
  lastEffectiveWordWrap: boolean | null = null;
  savedBeforeLargeFile: {
    readonly minimap: boolean;
    readonly wordWrap: boolean;
    readonly sticky: boolean;
    readonly inlay: boolean;
    readonly codeLens: boolean;
  } | null = null;
  readOnlyHintTimer: ReturnType<typeof setTimeout> | null = null;
  draggedTabId: string | null = null;
  readonly activeBufferFullText = signal<string>('');
  readonly collapsedFoldStarts = signal<ReadonlySet<number>>(new Set());
  readonly findOpen = signal<boolean>(false);
  readonly replaceOpen = signal<boolean>(false);
  readonly searchQuery = signal<string>('');
  readonly replaceText = signal<string>('');
  readonly searchOptions = signal<SearchOptions>({
    caseSensitive: false,
    wholeWord: false,
    regex: false,
    preserveCase: false,
    inSelection: false,
  });
  readonly searchMatches = signal<SearchMatch[]>([]);
  readonly activeMatchIndex = signal<number>(0);
  readonly isComposing = signal<boolean>(false);
  lastCompositionEndAt: number | null = null;
  editChain: Promise<void> = Promise.resolve();
  editInFlightCount = 0;
  pendingCoalescedInput: {
    pane: EditorViewId;
    bufferId: string;
    text: string;
    resolvers: Array<() => void>;
  } | null = null;
  pendingCoalescedScheduled = false;
  isDrainingCoalesced = false;
  caretNavSeq = 0;
  derivedUnsubscribe: (() => void) | null = null;
  derivedSubscribedBufferId: string | null = null;
  derivedSubscribeSeq = 0;
  metadataRefreshTimer: ReturnType<typeof setTimeout> | null = null;
  hoverTimer: ReturnType<typeof setTimeout> | null = null;
  dragAutoScrollTimer: ReturnType<typeof setInterval> | null = null;
  pendingPointerMoveFrame: number | null = null;
  latestDragPointerEvent: { event: PointerEvent; pane: EditorViewId } | null = null;
  readonly completionOpen = signal<boolean>(false);
  readonly completionItems = signal<readonly EditorCompletionItem[]>([]);
  readonly completionIndex = signal<number>(0);
  readonly completionDocsVisible = signal<boolean>(true);
  readonly completionSmartMode = signal<boolean>(false);
  readonly completionExpectedTypeLabel = signal<string | null>(null);
  readonly completionSmartFallbackMessage = signal<string | null>(null);
  readonly activeHippieSession = signal<ActiveHippieSession | null>(null);
  readonly activeSnippetSession = signal<ActiveSnippetSession | null>(null);
  readonly snippetChoiceIndex = signal<number>(0);
  readonly Math = Math;
  completionRawItems: readonly EditorCompletionItem[] = [];
  completionIsIncomplete = false;
  completionAnchorLine = -1;
  completionAnchorCol = 1;
  completionAnchorPrefixLen = 0;
  completionQuerySeq = 0;
  autoPopupTimer: ReturnType<typeof setTimeout> | null = null;
  completionResolveTimer: ReturnType<typeof setTimeout> | null = null;
  readonly ghostCandidates = signal<readonly EditorInlineCompletion[]>([]);
  readonly ghostCandidateIndex = signal<number>(0);
  readonly ghostAnchorBufferId = signal<string | null>(null);
  readonly ghostAnchorPosition = signal<EditorPosition | null>(null);
  readonly ghostDismissed = signal<boolean>(false);
  ghostDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  ghostAbortController: AbortController | null = null;
  ghostActiveRequestId: string | null = null;
  ghostRequestSeq = 0;
  readonly clientFrecency = new ClientCompletionFrecencyScorer();
  readonly signatureHelp = signal<EditorSignatureHelp | null>(null);
  readonly hoverCard = signal<EditorHoverCard | null>(null);
  readonly codeActionsOpen = signal<boolean>(false);
  readonly activeCodeActions = signal<readonly EditorCodeActionItem[]>([]);
  readonly peekLocations = signal<readonly EditorPeekLocation[]>([]);
  readonly peekTitle = signal<string>('Peek Definition');
  readonly inlineRenameOpen = signal<boolean>(false);
  readonly inlineRenameDraft = signal<string>('');
  inlineRenameOriginal = '';
  readonly activeColorPicker = signal<ActiveColorPickerRequest | null>(null);
  readonly clipboardHistoryOpen = signal<boolean>(false);
  readonly activeHunkPeek = signal<EditorGitHunk | null>(null);
  dragMode: 'none' | 'char' | 'word' | 'line' | 'block' | 'moveText' | 'vscroll' | 'hscroll' =
    'none';
  dragPane: EditorViewId = 'primary';
  dragAnchor: EditorPosition | null = null;
  dragCopyOnly = false;
  lastClickTimeMs = 0;
  lastClickLine = -1;
  clickStreak = 0;
  suppressCtrlContextMenuUntilMs = 0;
  readonly navModifierActive = signal<boolean>(false);
  readonly activeImageMetrics = signal<EditorImageMetrics | null>(null);
  readonly previewImageLoader: PreviewImageLoader | null = this.backend.readPreviewImage
    ? (path) => this.backend.readPreviewImage?.(path) ?? Promise.resolve(null)
    : null;
  readonly imageAssetLoader: ImageAssetLoader | null = this.backend.readImageAsset
    ? (path) => this.backend.readImageAsset!(path)
    : null;
  readonly bufferVersions = new Map<string, number>();
  readonly nextEditProposal = signal<EditorNextEditProposal | null>(null);
  readonly nextEditJumped = signal<boolean>(false);
  nextEditDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  nextEditAbortController: AbortController | null = null;
  nextEditRequestSeq = 0;
  readonly inlineEditAnchor = signal<InlineEditAnchor | null>(null);
  readonly inlineEditEnclosingBlock = signal<{
    readonly nodeKind: string;
    readonly startLine: number;
    readonly startColumn: number;
    readonly endLine: number;
    readonly endColumn: number;
    readonly startByte: number;
    readonly endByte: number;
    readonly text: string;
    readonly bufferVersion: number;
  } | null>(null);
  readonly inlineEditOriginalCode = signal<string>('');
  readonly inlineEditProposedCode = signal<string>('');
  readonly inlineEditHunks = signal<readonly InlineEditHunk[]>([]);
  readonly inlineEditStreaming = signal<boolean>(false);
  readonly inlineEditError = signal<string | null>(null);
  readonly inlineEditActiveRulesCount = signal<number>(0);
  readonly inlineEditModelLabel = signal<string>('');
  inlineEditCaretAnchor: InlineEditAnchor | null = null;
  tagDepthForLine(lineNumber: number): number | null {
    return this.render.primaryTagTreeDepthMap().get(lineNumber) ?? null;
  }
  initialized = false;
  defaultWelcomeOnly = false;
  readonly openedInitialPaths = new Set<string>();
  destroyed = false;

  readonly largeFileProfile = this.render.largeFileProfile;
  readonly foldingDisabledByProfile = this.render.foldingDisabledByProfile;
  readonly bracketsDisabledByProfile = this.render.bracketsDisabledByProfile;
  readonly minimapDisabledByProfile = this.render.minimapDisabledByProfile;
  readonly fullTextSyncDisabledByProfile = this.render.fullTextSyncDisabledByProfile;
  readonly wordWrapDisabledByProfile = this.render.wordWrapDisabledByProfile;
  readonly lspDisabledByProfile = this.render.lspDisabledByProfile;
  readonly effectiveScreenReaderMode = this.render.effectiveScreenReaderMode;
  readonly effectiveWordWrap = this.render.effectiveWordWrap;
  readonly activeTabSize = this.render.activeTabSize;
  readonly secondaryTabSize = this.render.secondaryTabSize;
  readonly vimModeBadgeLabel = this.render.vimModeBadgeLabel;
  readonly activeCompletionOptionId = this.render.activeCompletionOptionId;
  readonly pendingDirtyCloseBuffers = this.render.pendingDirtyCloseBuffers;
  readonly activeSnippetChoices = this.render.activeSnippetChoices;
  readonly lineHeightPx = this.render.lineHeightPx;
  readonly charWidthPx = this.render.charWidthPx;
  readonly verticalRulerLeftPx = this.render.verticalRulerLeftPx;
  readonly primaryVisibleCols = this.render.primaryVisibleCols;
  readonly secondaryVisibleCols = this.render.secondaryVisibleCols;
  readonly frameRequestCols = this.render.frameRequestCols;
  readonly minimapVisible = this.render.minimapVisible;
  readonly isPeekAnchorVisible = this.render.isPeekAnchorVisible;
  readonly imeTopPx = this.render.imeTopPx;
  readonly imeLeftPx = this.render.imeLeftPx;
  readonly secondaryImeTopPx = this.render.secondaryImeTopPx;
  readonly secondaryImeLeftPx = this.render.secondaryImeLeftPx;
  readonly effectiveVisibleRows = this.render.effectiveVisibleRows;
  readonly activeBuffer = this.render.activeBuffer;
  readonly isImageActiveBuffer = this.render.isImageActiveBuffer;
  readonly secondaryBuffer = this.render.secondaryBuffer;
  readonly isImageSecondaryBuffer = this.render.isImageSecondaryBuffer;
  readonly activeImageFormatLabel = this.render.activeImageFormatLabel;
  readonly activeImageDimensionsLabel = this.render.activeImageDimensionsLabel;
  readonly activeImageByteSizeLabel = this.render.activeImageByteSizeLabel;
  readonly isSvgActiveBuffer = this.render.isSvgActiveBuffer;
  readonly isMarkdownActiveBuffer = this.render.isMarkdownActiveBuffer;
  readonly isNotebookActiveBuffer = this.render.isNotebookActiveBuffer;
  readonly workspaceRoot = input<string>('');
  readonly workspaceTrusted = input<boolean>(true);
  readonly notebookViewMode = signal<'notebook' | 'source'>('notebook');
  toggleNotebookViewMode(): void {
    this.notebookViewMode.update((m) => (m === 'notebook' ? 'source' : 'notebook'));
  }
  readonly fileTypePickerBuffer = this.render.fileTypePickerBuffer;
  readonly activeBufferHasFileTypeOverride = this.render.activeBufferHasFileTypeOverride;
  readonly secondaryBufferIsMoved = this.render.secondaryBufferIsMoved;
  readonly orderedBuffers = this.render.orderedBuffers;
  readonly tabDisambiguators = this.render.tabDisambiguators;
  readonly secondaryBufferTitle = this.render.secondaryBufferTitle;
  readonly secondaryBufferGitStatus = this.render.secondaryBufferGitStatus;
  readonly foldRanges = this.render.foldRanges;
  readonly activeStickyLines = this.render.activeStickyLines;
  readonly activeInlayHints = this.render.activeInlayHints;
  readonly activeCodeLenses = this.render.activeCodeLenses;
  readonly activeGhostCandidate = this.render.activeGhostCandidate;
  readonly activeGhostText = this.render.activeGhostText;
  readonly activeGhostSplit = this.render.activeGhostSplit;
  readonly activeGhostFirstLine = this.render.activeGhostFirstLine;
  readonly activeGhostBlockLines = this.render.activeGhostBlockLines;
  readonly ghostHintLabel = this.render.ghostHintLabel;
  readonly nextEditSuppressed = this.render.nextEditSuppressed;
  readonly activeNextEditProposal = this.render.activeNextEditProposal;
  readonly crossFileNextEditProposal = this.render.crossFileNextEditProposal;
  readonly nextEditHintLabel = this.render.nextEditHintLabel;
  readonly primaryTagTreeDepthMap = this.render.primaryTagTreeDepthMap;
  readonly screenReaderStatus = this.render.screenReaderStatus;
  readonly primaryLines = this.render.primaryLines;
  readonly secondaryLines = this.render.secondaryLines;
  readonly minimapSampleLines = this.render.minimapSampleLines;
  readonly overviewStripes = this.render.overviewStripes;
  readonly vScrollTopPct = this.render.vScrollTopPct;
  readonly vScrollHeightPct = this.render.vScrollHeightPct;
  readonly secondaryVScrollTopPct = this.render.secondaryVScrollTopPct;
  readonly secondaryVScrollHeightPct = this.render.secondaryVScrollHeightPct;
  readonly primaryMaxFirstCol = this.render.primaryMaxFirstCol;
  readonly hScrollWidthPct = this.render.hScrollWidthPct;
  readonly hScrollLeftPct = this.render.hScrollLeftPct;
  readonly secondaryMaxFirstCol = this.render.secondaryMaxFirstCol;
  readonly secondaryHScrollWidthPct = this.render.secondaryHScrollWidthPct;
  readonly secondaryHScrollLeftPct = this.render.secondaryHScrollLeftPct;
  readonly breadcrumbSegments = this.render.breadcrumbSegments;
  readonly caretLabel = this.render.caretLabel;
  readonly selectionLabel = this.render.selectionLabel;
  readonly languageLabel = this.render.languageLabel;
  readonly encodingLabel = this.render.encodingLabel;
  readonly lineEndingLabel = this.render.lineEndingLabel;
  readonly indentLabel = this.render.indentLabel;
  readonly matchSummary = this.render.matchSummary;
  readonly hasUnsavedChanges = this.render.hasUnsavedChanges;

  constructor() {
    this.render.attach(this);
    this.scrollRange.attach(this);
    this.buffersSvc.attach(this);
    this.searchA11ySvc.attach(this);
    this.aiInlineSvc.attach(this);
    this.completionSvc.attach(this);
    this.intellisenseSvc.attach(this);
    this.pointerSvc.attach(this);
    this.menusTabsSvc.attach(this);
    this.keyboardSvc.attach(this);
    this.imeInputSvc.attach(this);
    this.viewportSyncSvc.attach(this);
    this.viewportStructureSvc.attach(this);
    registerSuperEditorEffects(this);
  }

  readonly tabAccent = this.menusTabsSvc.tabAccent.bind(this.menusTabsSvc);
  readonly tabGitStatus = this.buffersSvc.tabGitStatus.bind(this.buffersSvc);
  readonly tabGitStatusLabel = this.buffersSvc.tabGitStatusLabel.bind(this.buffersSvc);
  readonly tabTooltip = this.buffersSvc.tabTooltip.bind(this.buffersSvc);
  readonly isTabPinned = this.buffersSvc.isTabPinned.bind(this.buffersSvc);
  readonly pinTab = this.buffersSvc.pinTab.bind(this.buffersSvc);
  readonly promotePreviewTab = this.buffersSvc.promotePreviewTab.bind(this.buffersSvc);
  readonly openPreviewFile = this.buffersSvc.openPreviewFile.bind(this.buffersSvc);
  readonly onActiveImageMetricsChange = this.buffersSvc.onActiveImageMetricsChange.bind(
    this.buffersSvc,
  );
  readonly reopenClosedTab = this.buffersSvc.reopenClosedTab.bind(this.buffersSvc);
  readonly openBuffer = this.buffersSvc.openBuffer.bind(this.buffersSvc);
  readonly openFileAt = this.buffersSvc.openFileAt.bind(this.buffersSvc);
  readonly openReadOnlySnapshot = this.buffersSvc.openReadOnlySnapshot.bind(this.buffersSvc);
  readonly openFallbackFile = this.buffersSvc.openFallbackFile.bind(this.buffersSvc);
  readonly goToPosition = this.buffersSvc.goToPosition.bind(this.buffersSvc);
  readonly scrollPrimaryToLine = this.buffersSvc.scrollPrimaryToLine.bind(this.buffersSvc);
  readonly openSplit = this.buffersSvc.openSplit.bind(this.buffersSvc);
  readonly openFileInRightSplit = this.buffersSvc.openFileInRightSplit.bind(this.buffersSvc);
  readonly saveAllBuffers = this.buffersSvc.saveAllBuffers.bind(this.buffersSvc);
  readonly getActiveBufferText = this.buffersSvc.getActiveBufferText.bind(this.buffersSvc);
  readonly createUntitledBuffer = this.buffersSvc.createUntitledBuffer.bind(this.buffersSvc);
  readonly onTabSelect = this.buffersSvc.onTabSelect.bind(this.buffersSvc);
  readonly selectBuffer = this.buffersSvc.selectBuffer.bind(this.buffersSvc);
  readonly closeTab = this.buffersSvc.closeTab.bind(this.buffersSvc);
  readonly cancelPendingDirtyClose = this.buffersSvc.cancelPendingDirtyClose.bind(this.buffersSvc);
  readonly discardPendingDirtyClose = this.buffersSvc.discardPendingDirtyClose.bind(
    this.buffersSvc,
  );
  readonly saveAndClosePendingDirtyClose = this.buffersSvc.saveAndClosePendingDirtyClose.bind(
    this.buffersSvc,
  );
  readonly closeAllBuffers = this.buffersSvc.closeAllBuffers.bind(this.buffersSvc);
  readonly toggleSplitView = this.buffersSvc.toggleSplitView.bind(this.buffersSvc);
  readonly splitAndMove = this.buffersSvc.splitAndMove.bind(this.buffersSvc);
  readonly restoreMovedSecondaryBuffer = this.buffersSvc.restoreMovedSecondaryBuffer.bind(
    this.buffersSvc,
  );
  readonly toggleReadOnly = this.buffersSvc.toggleReadOnly.bind(this.buffersSvc);
  readonly reenableLargeFileFeatures = this.buffersSvc.reenableLargeFileFeatures.bind(
    this.buffersSvc,
  );
  readonly onResumeFollow = this.buffersSvc.onResumeFollow.bind(this.buffersSvc);
  readonly hasFileTypeOverride = this.buffersSvc.hasFileTypeOverride.bind(this.buffersSvc);
  readonly openActiveFileTypePicker = this.buffersSvc.openActiveFileTypePicker.bind(
    this.buffersSvc,
  );
  readonly openFileTypePicker = this.buffersSvc.openFileTypePicker.bind(this.buffersSvc);
  readonly applyFileTypeOverride = this.buffersSvc.applyFileTypeOverride.bind(this.buffersSvc);
  readonly revertFileTypeOverride = this.buffersSvc.revertFileTypeOverride.bind(this.buffersSvc);
  readonly toggleEncodingPicker = this.buffersSvc.toggleEncodingPicker.bind(this.buffersSvc);
  readonly applyEncodingChange = this.buffersSvc.applyEncodingChange.bind(this.buffersSvc);
  readonly replaceActiveBufferContent = this.buffersSvc.replaceActiveBufferContent.bind(
    this.buffersSvc,
  );
  readonly saveActiveBuffer = this.buffersSvc.saveActiveBuffer.bind(this.buffersSvc);
  readonly saveBufferById = this.buffersSvc.saveBufferById.bind(this.buffersSvc);
  readonly reloadBufferContent = this.buffersSvc.reloadBufferContent.bind(this.buffersSvc);
  onNotebookSaved(serializedJson: string): void {
    const id = this.activeBufferId();
    if (!id) return;
    void this.reloadBufferContent(id, serializedJson);
  }
  readonly reloadBufferContentIfClean = this.buffersSvc.reloadBufferContentIfClean.bind(
    this.buffersSvc,
  );
  readonly getOpenBuffersSnapshot = this.buffersSvc.getOpenBuffersSnapshot.bind(this.buffersSvc);
  readonly getBufferText = this.buffersSvc.getBufferText.bind(this.buffersSvc);
  readonly executeOperation = this.buffersSvc.executeOperation.bind(this.buffersSvc);
  readonly deleteSelectionOrForwardChar = this.buffersSvc.deleteSelectionOrForwardChar.bind(
    this.buffersSvc,
  );
  readonly cycleLineEnding = this.buffersSvc.cycleLineEnding.bind(this.buffersSvc);
  readonly toggleIndentStyle = this.buffersSvc.toggleIndentStyle.bind(this.buffersSvc);
  readonly setActiveTabSize = this.buffersSvc.setActiveTabSize.bind(this.buffersSvc);
  readonly announcePolite = this.searchA11ySvc.announcePolite.bind(this.searchA11ySvc);
  readonly announceAssertive = this.searchA11ySvc.announceAssertive.bind(this.searchA11ySvc);
  readonly toggleTabFocusMode = this.searchA11ySvc.toggleTabFocusMode.bind(this.searchA11ySvc);
  readonly readCurrentLineAloud = this.searchA11ySvc.readCurrentLineAloud.bind(this.searchA11ySvc);
  readonly readCurrentLineDiagnosticsAloud =
    this.searchA11ySvc.readCurrentLineDiagnosticsAloud.bind(this.searchA11ySvc);
  readonly openAccessibilityHelp = this.searchA11ySvc.openAccessibilityHelp.bind(
    this.searchA11ySvc,
  );
  readonly closeAccessibilityHelp = this.searchA11ySvc.closeAccessibilityHelp.bind(
    this.searchA11ySvc,
  );
  readonly navigateAccessibleDiff = this.searchA11ySvc.navigateAccessibleDiff.bind(
    this.searchA11ySvc,
  );
  readonly getSynchronizedTextareaState = this.searchA11ySvc.getSynchronizedTextareaState.bind(
    this.searchA11ySvc,
  );
  readonly onImeSelectionChange = this.imeInputSvc.onImeSelectionChange.bind(this.imeInputSvc);
  readonly cycleLineNumberMode = this.searchA11ySvc.cycleLineNumberMode.bind(this.searchA11ySvc);
  readonly toggleFold = this.searchA11ySvc.toggleFold.bind(this.searchA11ySvc);
  readonly foldAll = this.searchA11ySvc.foldAll.bind(this.searchA11ySvc);
  readonly unfoldAll = this.searchA11ySvc.unfoldAll.bind(this.searchA11ySvc);
  readonly collapseFoldAtCaret = this.searchA11ySvc.collapseFoldAtCaret.bind(this.searchA11ySvc);
  readonly expandFoldAtCaret = this.searchA11ySvc.expandFoldAtCaret.bind(this.searchA11ySvc);
  readonly undoActive = this.searchA11ySvc.undoActive.bind(this.searchA11ySvc);
  readonly redoActive = this.searchA11ySvc.redoActive.bind(this.searchA11ySvc);
  readonly insertTextAtCaret = this.searchA11ySvc.insertTextAtCaret.bind(this.searchA11ySvc);
  readonly getSelectedTextOrCurrentLine = this.searchA11ySvc.getSelectedTextOrCurrentLine.bind(
    this.searchA11ySvc,
  );
  readonly getBufferVersion = this.searchA11ySvc.getBufferVersion.bind(this.searchA11ySvc);
  readonly setNextEditProposal = this.searchA11ySvc.setNextEditProposal.bind(this.searchA11ySvc);
  readonly clearNextEditProposal = this.aiInlineSvc.clearNextEditProposal.bind(this.aiInlineSvc);
  readonly handleNextEditTab = this.aiInlineSvc.handleNextEditTab.bind(this.aiInlineSvc);
  readonly openInlineEdit = this.aiInlineSvc.openInlineEdit.bind(this.aiInlineSvc);
  readonly closeInlineEdit = this.aiInlineSvc.closeInlineEdit.bind(this.aiInlineSvc);
  readonly updateInlineEditStreamState = this.aiInlineSvc.updateInlineEditStreamState.bind(
    this.aiInlineSvc,
  );
  readonly attachInlineEditMentionChip = this.aiInlineSvc.attachInlineEditMentionChip.bind(
    this.aiInlineSvc,
  );
  readonly onInlineEditScopeModeChanged = this.aiInlineSvc.onInlineEditScopeModeChanged.bind(
    this.aiInlineSvc,
  );
  readonly onInlineEditHunkDecision = this.aiInlineSvc.onInlineEditHunkDecision.bind(
    this.aiInlineSvc,
  );
  readonly onInlineEditSubmitted = this.aiInlineSvc.onInlineEditSubmitted.bind(this.aiInlineSvc);
  readonly onInlineEditApplied = this.aiInlineSvc.onInlineEditApplied.bind(this.aiInlineSvc);
  readonly applyInlineAnchoredEdit = this.aiInlineSvc.applyInlineAnchoredEdit.bind(
    this.aiInlineSvc,
  );
  readonly applyInlineReplacement = this.aiInlineSvc.applyInlineReplacement.bind(this.aiInlineSvc);
  readonly expandSelection = this.intellisenseSvc.expandSelection.bind(this.intellisenseSvc);
  readonly shrinkSelection = this.intellisenseSvc.shrinkSelection.bind(this.intellisenseSvc);
  readonly reformatActiveBuffer = this.intellisenseSvc.reformatActiveBuffer.bind(
    this.intellisenseSvc,
  );
  readonly optimizeImportsActiveBuffer = this.intellisenseSvc.optimizeImportsActiveBuffer.bind(
    this.intellisenseSvc,
  );
  readonly encodeXmlHtmlActiveSelection = this.intellisenseSvc.encodeXmlHtmlActiveSelection.bind(
    this.intellisenseSvc,
  );
  readonly surroundActiveSelection = this.intellisenseSvc.surroundActiveSelection.bind(
    this.intellisenseSvc,
  );
  readonly applyPersistedFileTypeOverrides =
    this.intellisenseSvc.applyPersistedFileTypeOverrides.bind(this.intellisenseSvc);
  readonly toggleHunkPeek = this.intellisenseSvc.toggleHunkPeek.bind(this.intellisenseSvc);
  readonly openColorPicker = this.intellisenseSvc.openColorPicker.bind(this.intellisenseSvc);
  readonly applyColorPicker = this.intellisenseSvc.applyColorPicker.bind(this.intellisenseSvc);
  readonly closeColorPicker = this.intellisenseSvc.closeColorPicker.bind(this.intellisenseSvc);
  readonly closeClipboardHistory = this.intellisenseSvc.closeClipboardHistory.bind(
    this.intellisenseSvc,
  );
  readonly closeCodeActions = this.searchA11ySvc.closeCodeActions.bind(this.searchA11ySvc);
  readonly cancelInlineRename = this.searchA11ySvc.cancelInlineRename.bind(this.searchA11ySvc);
  readonly closeHunkPeek = this.searchA11ySvc.closeHunkPeek.bind(this.searchA11ySvc);
  readonly closeFileTypePicker = this.searchA11ySvc.closeFileTypePicker.bind(this.searchA11ySvc);
  readonly closeEncodingPicker = this.searchA11ySvc.closeEncodingPicker.bind(this.searchA11ySvc);
  readonly openFind = this.searchA11ySvc.openFind.bind(this.searchA11ySvc);
  readonly closeFind = this.searchA11ySvc.closeFind.bind(this.searchA11ySvc);
  readonly onSearchQueryValue = this.searchA11ySvc.onSearchQueryValue.bind(this.searchA11ySvc);
  readonly onSearchQueryInput = this.searchA11ySvc.onSearchQueryInput.bind(this.searchA11ySvc);
  readonly onReplaceInput = this.searchA11ySvc.onReplaceInput.bind(this.searchA11ySvc);
  readonly toggleSearchOption = this.searchA11ySvc.toggleSearchOption.bind(this.searchA11ySvc);
  readonly navigateMatch = this.searchA11ySvc.navigateMatch.bind(this.searchA11ySvc);
  readonly replaceCurrentMatch = this.searchA11ySvc.replaceCurrentMatch.bind(this.searchA11ySvc);
  readonly replaceAllMatches = this.searchA11ySvc.replaceAllMatches.bind(this.searchA11ySvc);
  readonly closeCompletionPopup = this.aiInlineSvc.closeCompletionPopup.bind(this.aiInlineSvc);
  readonly acceptInlineCompletion = this.aiInlineSvc.acceptInlineCompletion.bind(this.aiInlineSvc);
  readonly acceptInlineWord = this.aiInlineSvc.acceptInlineWord.bind(this.aiInlineSvc);
  readonly acceptInlineLine = this.aiInlineSvc.acceptInlineLine.bind(this.aiInlineSvc);
  readonly nextInlineCompletion = this.aiInlineSvc.nextInlineCompletion.bind(this.aiInlineSvc);
  readonly prevInlineCompletion = this.aiInlineSvc.prevInlineCompletion.bind(this.aiInlineSvc);
  readonly dismissInlineCompletion = this.aiInlineSvc.dismissInlineCompletion.bind(
    this.aiInlineSvc,
  );
  readonly resetHippieSession = this.aiInlineSvc.resetHippieSession.bind(this.aiInlineSvc);
  readonly toggleCompletionDocs = this.aiInlineSvc.toggleCompletionDocs.bind(this.aiInlineSvc);
  readonly onCompletionIndexChange = this.aiInlineSvc.onCompletionIndexChange.bind(
    this.aiInlineSvc,
  );
  readonly triggerSmartCompletions = this.completionSvc.triggerSmartCompletions.bind(
    this.completionSvc,
  );
  readonly completeCurrentStatement = this.completionSvc.completeCurrentStatement.bind(
    this.completionSvc,
  );
  readonly triggerHippieCompletion = this.completionSvc.triggerHippieCompletion.bind(
    this.completionSvc,
  );
  readonly triggerCompletions = this.completionSvc.triggerCompletions.bind(this.completionSvc);
  readonly acceptCompletion = this.completionSvc.acceptCompletion.bind(this.completionSvc);
  readonly dismissSnippetSession = this.completionSvc.dismissSnippetSession.bind(
    this.completionSvc,
  );
  readonly snippetTabstopRectsForLine = this.completionSvc.snippetTabstopRectsForLine.bind(
    this.completionSvc,
  );
  readonly advanceSnippetTabstop = this.completionSvc.advanceSnippetTabstop.bind(
    this.completionSvc,
  );
  readonly acceptSnippetChoice = this.completionSvc.acceptSnippetChoice.bind(this.completionSvc);
  readonly triggerHoverAtCaret = this.completionSvc.triggerHoverAtCaret.bind(this.completionSvc);
  readonly toggleCodeActions = this.intellisenseSvc.toggleCodeActions.bind(this.intellisenseSvc);
  readonly applyCodeAction = this.intellisenseSvc.applyCodeAction.bind(this.intellisenseSvc);
  readonly openPeekDefinition = this.intellisenseSvc.openPeekDefinition.bind(this.intellisenseSvc);
  readonly goToDefinition = this.intellisenseSvc.goToDefinition.bind(this.intellisenseSvc);
  readonly onPeekOpenLocation = this.intellisenseSvc.onPeekOpenLocation.bind(this.intellisenseSvc);
  readonly onCodeLensClick = this.intellisenseSvc.onCodeLensClick.bind(this.intellisenseSvc);
  readonly openInlineRename = this.intellisenseSvc.openInlineRename.bind(this.intellisenseSvc);
  readonly onInlineRenameInput = this.intellisenseSvc.onInlineRenameInput.bind(
    this.intellisenseSvc,
  );
  readonly commitInlineRename = this.intellisenseSvc.commitInlineRename.bind(this.intellisenseSvc);
  readonly copySelection = this.pointerSvc.copySelection.bind(this.pointerSvc);
  readonly cutSelection = this.pointerSvc.cutSelection.bind(this.pointerSvc);
  readonly pasteFromClipboard = this.pointerSvc.pasteFromClipboard.bind(this.pointerSvc);
  readonly pasteFromHistory = this.pointerSvc.pasteFromHistory.bind(this.pointerSvc);
  readonly focusImeInput = this.pointerSvc.focusImeInput.bind(this.pointerSvc);
  readonly compareWithClipboard = this.menusTabsSvc.compareWithClipboard.bind(this.menusTabsSvc);
  readonly applyCompareResult = this.menusTabsSvc.applyCompareResult.bind(this.menusTabsSvc);
  readonly jumpToCompareSource = this.menusTabsSvc.jumpToCompareSource.bind(this.menusTabsSvc);
  readonly onImeFocus = this.pointerSvc.onImeFocus.bind(this.pointerSvc);
  readonly onImeBlur = this.pointerSvc.onImeBlur.bind(this.pointerSvc);
  readonly onViewportMouseDown = this.pointerSvc.onViewportMouseDown.bind(this.pointerSvc);
  readonly onViewportClick = this.pointerSvc.onViewportClick.bind(this.pointerSvc);
  readonly onViewportPointerDown = this.pointerSvc.onViewportPointerDown.bind(this.pointerSvc);
  readonly onGutterPointerDown = this.pointerSvc.onGutterPointerDown.bind(this.pointerSvc);
  readonly onCodeLinePointerDown = this.pointerSvc.onCodeLinePointerDown.bind(this.pointerSvc);
  readonly onViewportPointerMove = this.pointerSvc.onViewportPointerMove.bind(this.pointerSvc);
  readonly onViewportPointerLeave = this.pointerSvc.onViewportPointerLeave.bind(this.pointerSvc);
  readonly onViewportPointerUp = this.pointerSvc.onViewportPointerUp.bind(this.pointerSvc);
  readonly onVScrollPointerDown = this.pointerSvc.onVScrollPointerDown.bind(this.pointerSvc);
  readonly onVScrollPointerMove = this.pointerSvc.onVScrollPointerMove.bind(this.pointerSvc);
  readonly onVScrollPointerUp = this.pointerSvc.onVScrollPointerUp.bind(this.pointerSvc);
  readonly onHScrollPointerDown = this.pointerSvc.onHScrollPointerDown.bind(this.pointerSvc);
  readonly onHScrollPointerMove = this.pointerSvc.onHScrollPointerMove.bind(this.pointerSvc);
  readonly onHScrollPointerUp = this.pointerSvc.onHScrollPointerUp.bind(this.pointerSvc);
  readonly onTabDragStart = this.menusTabsSvc.onTabDragStart.bind(this.menusTabsSvc);
  readonly onTabDragOver = this.menusTabsSvc.onTabDragOver.bind(this.menusTabsSvc);
  readonly onTabDrop = this.menusTabsSvc.onTabDrop.bind(this.menusTabsSvc);
  readonly onTabContextMenu = this.menusTabsSvc.onTabContextMenu.bind(this.menusTabsSvc);
  readonly buildTabContextMenuItems = this.menusTabsSvc.buildTabContextMenuItems.bind(
    this.menusTabsSvc,
  );
  readonly getActiveSelectionLineRange = this.menusTabsSvc.getActiveSelectionLineRange.bind(
    this.menusTabsSvc,
  );
  readonly syncFromBackendState = this.menusTabsSvc.syncFromBackendState.bind(this.menusTabsSvc);
  readonly createJsDocAtCaret = this.menusTabsSvc.createJsDocAtCaret.bind(this.menusTabsSvc);
  readonly onEditorContextMenu = this.menusTabsSvc.onEditorContextMenu.bind(this.menusTabsSvc);
  readonly onCompositionStart = this.imeInputSvc.onCompositionStart.bind(this.imeInputSvc);
  readonly onCompositionEnd = this.imeInputSvc.onCompositionEnd.bind(this.imeInputSvc);
  readonly onImeInput = this.imeInputSvc.onImeInput.bind(this.imeInputSvc);
  readonly onImePaste = this.imeInputSvc.onImePaste.bind(this.imeInputSvc);
  readonly onImeCopy = this.imeInputSvc.onImeCopy.bind(this.imeInputSvc);
  readonly onImeCut = this.imeInputSvc.onImeCut.bind(this.imeInputSvc);
  readonly increaseFontSize = this.imeInputSvc.increaseFontSize.bind(this.imeInputSvc);
  readonly decreaseFontSize = this.imeInputSvc.decreaseFontSize.bind(this.imeInputSvc);
  readonly resetFontSize = this.imeInputSvc.resetFontSize.bind(this.imeInputSvc);
  readonly onViewportWheel = this.pointerSvc.onViewportWheel.bind(this.pointerSvc);
  readonly onRunScript = this.pointerSvc.onRunScript.bind(this.pointerSvc);
  readonly onDebugScript = this.pointerSvc.onDebugScript.bind(this.pointerSvc);
  readonly onRunTest = this.pointerSvc.onRunTest.bind(this.pointerSvc);
  readonly onDebugTest = this.pointerSvc.onDebugTest.bind(this.pointerSvc);
  readonly onEditorKeydown = this.keyboardSvc.onEditorKeydown.bind(this.keyboardSvc);
  readonly commitTextInput = this.imeInputSvc.commitTextInput.bind(this.imeInputSvc);
  readonly tryApplyLinkedEdit = this.intellisenseSvc.tryApplyLinkedEdit.bind(this.intellisenseSvc);
}
