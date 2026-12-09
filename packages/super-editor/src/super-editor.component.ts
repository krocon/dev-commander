import { NgTemplateOutlet } from '@angular/common';
import {
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  model,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import {
  BreadcrumbSegment,
  ContextMenuItem,
  ContextMenuService,
  DcFileIconComponent,
  DcIconComponent,
  DcIconName,
  KeyboardDispatcherService,
  ModalDialogComponent,
  SplitPaneComponent,
} from '@dev-commander/ui-kit';
import {
  ClientCompletionFrecencyScorer,
  CompletionCaseSensitivity,
  findSmartImportInsertLine,
} from './completion-ranking.helper';
import { ActiveHippieSession, collectHippieCandidatesClient } from './hippie-completion.helper';
import { detectPathCompletionContext } from './path-completion.helper';
import {
  analyzeExpectedTypeClient,
  applySmartTypeMatching,
  enrichExpectedTypeFromSignatureHelp,
} from './smart-completion.helper';
import { completeCurrentStatementClient } from './statement-complete.helper';
import {
  BatchTextEdit,
  BracketColorSpan,
  BufferSummary,
  CreateBufferOptions,
  EDITOR_BACKEND_API,
  ELEVATED_FILE_MAX_LINES,
  EditOperation,
  EditorDerivedEvent,
  EditorPosition,
  EditorViewId,
  FrameColorSwatch,
  LanguageId,
  LargeFileProfile,
  LineEnding,
  MatchingBracketPair,
  MoveDirection,
  MoveGranularity,
  SearchMatch,
  SearchOptions,
  SpellIssue,
  ViewportFrame,
  VimHostAction,
  VimKeyInput,
  VimStatusDto,
  detectLanguageFromPath,
  evaluateLargeFileProfileClient,
} from './editor-backend.api';
import {
  ScreenReaderTextareaState,
  buildAccessibleDiffAnnouncement,
  buildCompletionAnnouncement,
  buildLineContextAnnouncement,
  buildScreenReaderTextareaState,
  detectSystemScreenReaderPreference,
  extractTextareaInputDelta,
  textareaSelectionToEditorRange,
} from './editor-a11y.helper';
import { EditorAccessibilityHelpDialogComponent } from './editor-accessibility-help-dialog.component';
import { EditorFontMetricsCache, charColToVisualColMeasured } from './editor-font-metrics';
import { ClipboardHistoryEntry, EditorClipboardService } from './editor-clipboard.service';
import { analyzeHtmlTagTree } from './structured-modes';
import {
  ActiveColorPickerRequest,
  EditorColorPickerComponent,
} from './editor-color-picker.component';
import { buildEditorContextMenu, buildTabContextMenu } from './editor-context-menus.helper';
import {
  buildJsDocInsertionAtLine,
  computeJsDocEnterAction,
  isJsDocLanguage,
} from './jsdoc.helper';
import {
  compareEditorPos,
  expandPostfixClient,
  findMatchingBracketInLines,
  findWordBoundsAt,
  isPositionInsideSelection,
  measureMonospaceCharWidth,
} from './editor-hit-test';
import {
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorBlameAnnotation,
  EditorBreakpoint,
  EditorCodeActionItem,
  EditorCodeLens,
  EditorCompletionItem,
  EditorCompletionRequestOptions,
  EditorCoverageLine,
  EditorDocumentHighlight,
  EditorDocumentLink,
  EditorGitFileStatus,
  EditorGitHunk,
  EditorHoverCard,
  EditorInlineCompletion,
  EditorInlineCompletionRequest,
  EditorInlayHint,
  EditorInlineDebugValue,
  EditorInlineDiagnostic,
  EditorPeekLocation,
  EditorPeekMode,
  EditorRemotePresence,
  EditorSignatureHelp,
  EditorTabActionEvent,
  EditorTabActionKind,
  EditorTextEdit,
  EditorWorkspaceEditPayload,
} from './editor-intelligence.models';
import { EditorMinimapComponent } from './editor-minimap.component';
import {
  EditorClipboardPopupComponent,
  EditorCompletionPopupComponent,
  EditorFloatingOverlaysComponent,
  EditorHunkPeekComponent,
  EditorPeekZoneComponent,
  EditorSnippetChoicesPopupComponent,
} from './editor-overlays.component';
import { buildEmmetCompletionItems } from './emmet-completion.helper';
import {
  extractFirstInlineLine,
  extractNextInlineWord,
  extractPrefixAndSuffixAtPosition,
  sliceInlineCandidatesOnTypedText,
  splitInlineGhostText,
} from './inline-completion.helper';
import {
  ActiveSnippetSession,
  advancePositionByTextOffset,
  buildActiveSnippetSession,
  comparePositions,
  editActiveTabstopMirrored,
  isPositionInRange,
  parseSnippetClient,
  replaceActiveTabstopText,
} from './snippet-session.helper';
import {
  EditorBannersComponent,
  EditorEncodingPickerComponent,
  EditorFileTypePickerComponent,
  EditorFindBarComponent,
  EditorStickyBarComponent,
  EncodingSelectionEvent,
} from './editor-pickers.component';
import {
  ENCODING_LABELS,
  LINE_ENDING_LABELS,
  READ_ONLY_ALLOWED_OPS,
  RenderedLine,
  RenderedRemotePresence,
  RenderedSegment,
  RenderedWrapRow,
  buildRenderedLines,
  tabScopeColorToken,
} from './editor-render.helper';
import { EditorImageMetrics, EditorImageViewerComponent } from './editor-image-viewer.component';
import {
  EditorInlineEditZoneComponent,
  InlineEditApplyEvent,
  InlineEditMentionChip,
  InlineEditMentionOption,
  InlineEditSubmitEvent,
} from './editor-inline-edit-zone.component';
import { EditorNextEditBannerComponent } from './editor-next-edit-banner.component';
import {
  InlineEditAnchor,
  InlineEditHunk,
  InlineEditScopeMode,
  computeInlineEditHunks,
} from './inline-edit.helper';
import {
  EditorNextEditProposal,
  isCaretAtNextEditTarget,
  isNextEditProposalFresh,
  isNextEditSuppressed,
  resolveNextEditTabAction,
} from './next-edit.helper';
import { EditorSvgPreviewComponent, SvgPreviewMode } from './editor-svg-preview.component';
import { computePositionPixelOffset, wrappedOffsetToColumn } from './editor-wrap-layout';
import {
  FoldRange,
  LineNumberMode,
  ScrollbarStripe,
  StickyLine,
  computeFoldRangesClient,
  computeStickyLinesClient,
  computeTabDisambiguators,
} from './ide-features';
import {
  ImageAssetLoader,
  PreviewImageLoader,
  formatImageByteSize,
  imageFormatLabel,
  isRasterImagePath,
  isUnsupportedBinaryPath,
} from './preview-images';
import { DcSafeHtmlDirective } from './safe-html.directive';
import { renderMarkdownGfm } from './structured-modes';

export type { RenderedLine, RenderedRemotePresence, RenderedSegment, RenderedWrapRow };
export type MarkdownPreviewMode = 'source' | 'split' | 'preview';

interface ClosedTabRecord {
  readonly title: string;
  readonly path: string | null;
  readonly text: string;
  readonly language: ViewportFrame['language'];
}

const IS_JSDOM = typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent);
const IS_MAC =
  typeof navigator !== 'undefined' &&
  /mac|iphone|ipad/i.test(navigator.platform || navigator.userAgent);

@Component({
  selector: 'dc-super-editor',
  imports: [
    NgTemplateOutlet,
    SplitPaneComponent,
    DcIconComponent,
    DcFileIconComponent,
    EditorMinimapComponent,
    EditorColorPickerComponent,
    EditorCompletionPopupComponent,
    EditorSnippetChoicesPopupComponent,
    EditorFloatingOverlaysComponent,
    EditorHunkPeekComponent,
    EditorPeekZoneComponent,
    EditorInlineEditZoneComponent,
    EditorNextEditBannerComponent,
    EditorClipboardPopupComponent,
    EditorImageViewerComponent,
    EditorSvgPreviewComponent,
    DcSafeHtmlDirective,
    EditorFileTypePickerComponent,
    EditorEncodingPickerComponent,
    EditorBannersComponent,
    EditorFindBarComponent,
    EditorStickyBarComponent,
    EditorAccessibilityHelpDialogComponent,
    ModalDialogComponent,
  ],
  host: {
    class: 'dc-super-editor-host',
    '[style.--ed-font-size.px]': 'fontSize()',
    '[style.--ed-caret-blink-ms.ms]': 'caretBlinkMs()',
    '[style.--ed-tag-tree-opacity]': 'tagTreeOpacity()',
    '[style.--se-tab-size]': 'activeTabSize()',
    '[attr.data-show-line-numbers]': 'showLineNumbers()',
    '[attr.data-caret-blink]': 'caretBlinkEnabled() && !effectiveScreenReaderMode()',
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
  template: `
    <div class="se-shell">
      <!-- Multi-Tab Bar & Split / View Controls -->
      <div class="se-tabbar">
        <div class="se-tabs" role="region" aria-label="Open editor buffers">
          @for (tab of orderedBuffers(); track tab.id) {
            @let gitStatus = tabGitStatus(tab);
            <div
              class="se-tab"
              draggable="true"
              [attr.data-git-status]="gitStatus !== 'clean' ? gitStatus : null"
              [class.active]="tab.id === activeBufferId()"
              [class.pinned]="isTabPinned(tab.id)"
              [class.preview]="previewBufferId() === tab.id"
              [style.--se-tab-accent]="colorCodedTabs() ? tabAccent(tab.path) : null"
              (dragstart)="onTabDragStart($event, tab.id)"
              (dragover)="onTabDragOver($event)"
              (drop)="onTabDrop($event, tab.id)"
              (contextmenu)="onTabContextMenu($event, tab)"
            >
              <button
                type="button"
                class="se-tab-select"
                [attr.aria-current]="tab.id === activeBufferId() ? 'page' : null"
                [title]="tabTooltip(tab, gitStatus)"
                (click)="onTabSelect(tab.id)"
                (dblclick)="promotePreviewTab(tab.id)"
              >
                @if (isTabPinned(tab.id)) {
                  <dc-icon name="pin" [size]="11" tone="accent" />
                }
                <dc-file-icon [path]="tab.path ?? tab.title" [size]="14" />
                <span class="se-tab-title">{{ tab.title }}</span>
                @if (gitStatus !== 'clean') {
                  <span class="se-sr-only"> ({{ tabGitStatusLabel(gitStatus) }})</span>
                }
                @if (tabDisambiguators().get(tab.id); as disambig) {
                  <span class="se-tab-path">{{ disambig }}</span>
                }
                @if (tab.dirty) {
                  <span
                    class="se-dirty-dot"
                    aria-label="Unsaved changes"
                    title="Unsaved changes"
                  ></span>
                }
              </button>
              <button
                type="button"
                class="se-tab-close"
                [attr.aria-label]="'Close ' + tab.title"
                title="Close tab"
                (click)="closeTab(tab.id)"
              >
                <dc-icon name="close" [size]="11" />
              </button>
            </div>
          }
        </div>
        <button
          type="button"
          class="se-icon-btn se-new-tab-btn"
          aria-label="New untitled buffer"
          title="New buffer"
          (click)="createUntitledBuffer()"
        >
          <dc-icon name="plus" [size]="13" />
        </button>

        <div class="se-tab-actions" role="toolbar" aria-label="Editor view controls">
          @if (isSvgActiveBuffer()) {
            <div class="se-svg-mode-group" role="tablist" aria-label="SVG preview mode">
              @for (m of svgModes; track m.id) {
                <button
                  type="button"
                  role="tab"
                  class="se-action-btn"
                  [class.active]="svgViewMode() === m.id"
                  [attr.aria-selected]="svgViewMode() === m.id"
                  (click)="svgViewMode.set(m.id)"
                >
                  {{ m.label }}
                </button>
              }
            </div>
          }
          @if (isMarkdownActiveBuffer()) {
            <div class="se-md-mode-group" role="tablist" aria-label="Markdown preview mode">
              @for (m of markdownModes; track m.id) {
                <button
                  type="button"
                  role="tab"
                  class="se-icon-btn se-md-mode-btn"
                  [class.active]="markdownViewMode() === m.id"
                  [attr.aria-selected]="markdownViewMode() === m.id"
                  [attr.aria-label]="m.title"
                  [title]="m.title"
                  (click)="markdownViewMode.set(m.id)"
                >
                  <dc-icon [name]="m.icon" [size]="16" />
                </button>
              }
            </div>
          }
          @if (!isImageActiveBuffer() && (codeActionsOpen() || activeCodeActions().length > 0)) {
            <button
              type="button"
              class="se-lightbulb-btn"
              aria-label="Show Code Actions and Quick Fixes"
              title="Code Actions / Quick Fix (Cmd+. or Alt+Enter)"
              (click)="toggleCodeActions()"
            >
              <dc-icon name="lightbulb" [size]="15" tone="warning" />
            </button>
          }
          <ng-content select="[dcEditorBreadcrumbs]" />
          @if (!isImageActiveBuffer()) {
            <button
              type="button"
              class="se-action-btn"
              [class.active]="findOpen()"
              aria-label="Toggle Find and Replace"
              title="Find / Replace (Cmd+F)"
              (click)="openFind(false)"
            >
              <dc-icon name="search" [size]="16" />
              <span>Find</span>
            </button>
            <button
              type="button"
              class="se-icon-btn"
              [class.active]="wordWrap()"
              [attr.aria-pressed]="wordWrap()"
              aria-label="Toggle word wrap"
              title="Toggle Soft Word Wrap (Alt+Z)"
              (click)="wordWrap.set(!wordWrap())"
            >
              <dc-icon name="word-wrap" [size]="16" />
            </button>
            <button
              type="button"
              class="se-icon-btn"
              [class.active]="minimapEnabled()"
              [attr.aria-pressed]="minimapEnabled()"
              aria-label="Toggle code minimap"
              title="Toggle Minimap"
              (click)="minimapEnabled.set(!minimapEnabled())"
            >
              <dc-icon name="minimap" [size]="16" />
            </button>
          }
          <button
            type="button"
            class="se-action-btn"
            [class.active]="splitEnabled()"
            aria-label="Toggle split editor view"
            [attr.aria-pressed]="splitEnabled()"
            title="Split Editor Right"
            (click)="toggleSplitView()"
          >
            <dc-icon name="split-horizontal" [size]="16" />
            <span>Split</span>
          </button>
        </div>
      </div>

      <!-- Guardrail, Read-Only & Collaboration Banners (Prompts 035 & 044) -->
      <dc-editor-banners
        [largeFileMode]="isImageActiveBuffer() ? false : largeFileMode()"
        [largeFileTier]="isImageActiveBuffer() ? null : largeFileProfile().tier"
        [largeFileMessage]="
          isImageActiveBuffer() ? null : (largeFileProfile().bannerMessage ?? null)
        "
        [lineCount]="primaryFrame()?.totalLines ?? 0"
        [readOnlyHint]="isImageActiveBuffer() ? null : readOnlyHint()"
        [followingUser]="followingUser()"
        [followPaused]="followPaused()"
        (reenableFeatures)="reenableLargeFileFeatures()"
        (unlockRequested)="toggleReadOnly()"
        (resumeFollow)="onResumeFollow()"
      />

      <!-- Inline Find & Replace Bar -->
      @if (findOpen() && !isImageActiveBuffer()) {
        <dc-editor-find-bar
          [query]="searchQuery()"
          [replaceText]="replaceText()"
          [replaceOpen]="replaceOpen()"
          [options]="searchOptions()"
          [matchSummary]="matchSummary()"
          (queryChange)="onSearchQueryValue($event)"
          (replaceTextChange)="replaceText.set($event)"
          (replaceToggled)="replaceOpen.set(!replaceOpen())"
          (optionToggled)="toggleSearchOption($event)"
          (navigateMatch)="navigateMatch($event)"
          (replaceCurrent)="replaceCurrentMatch()"
          (replaceAll)="replaceAllMatches()"
          (closed)="closeFind()"
        />
      }

      <!-- Sticky Scroll Scope Header Bar (Prompt 022) -->
      @if (!isImageActiveBuffer() && stickyScrollEnabled() && activeStickyLines().length > 0) {
        <dc-editor-sticky-bar
          [lines]="activeStickyLines()"
          (lineSelected)="goToPosition($event, 1)"
        />
      }

      <!-- Main Editor Area (Single, Split, or SVG Split-Preview) -->
      <div class="se-workspace">
        <ng-template #primaryPaneTpl>
          <div class="se-pane-body">
            <div class="se-viewport-column">
              <div
                #primaryViewport
                id="se-primary-viewport"
                class="se-viewport"
                [class.se-pane-focused]="
                  splitEnabled() && activePane() === 'primary' && editorFocused()
                "
                [style.--se-line-height-px.px]="lineHeightPx()"
                role="presentation"
                (wheel)="onViewportWheel($event, 'primary')"
                (mousedown)="onViewportMouseDown($event, 'primary')"
                (click)="onViewportClick($event, 'primary')"
                (pointerdown)="onViewportPointerDown($event, 'primary')"
                (pointermove)="onViewportPointerMove($event, 'primary')"
                (pointerup)="onViewportPointerUp($event, 'primary')"
                (pointerleave)="onViewportPointerLeave()"
                (contextmenu)="onEditorContextMenu($event)"
              >
                <textarea
                  #imeInput
                  class="se-ime-capture"
                  data-dc-editor-surface="true"
                  role="textbox"
                  aria-multiline="true"
                  aria-roledescription="code editor"
                  aria-label="Code editor input"
                  [attr.aria-readonly]="readOnly()"
                  [attr.aria-expanded]="completionOpen()"
                  [attr.aria-controls]="completionOpen() ? 'dc-comp-listbox' : null"
                  [attr.aria-activedescendant]="activeCompletionOptionId()"
                  [style.top.px]="imeTopPx()"
                  [style.left.px]="imeLeftPx()"
                  autocomplete="off"
                  autocorrect="off"
                  autocapitalize="off"
                  writingsuggestions="false"
                  spellcheck="false"
                  (focus)="onImeFocus('primary')"
                  (blur)="onImeBlur('primary')"
                  (compositionstart)="onCompositionStart()"
                  (compositionend)="onCompositionEnd($event, 'primary')"
                  (input)="onImeInput($event, 'primary')"
                  (select)="onImeSelectionChange('primary')"
                  (paste)="onImePaste($event, 'primary')"
                  (copy)="onImeCopy($event, 'primary')"
                  (cut)="onImeCut($event, 'primary')"
                  (keydown)="onEditorKeydown($event, 'primary')"
                ></textarea>

                @if (showVerticalRuler()) {
                  <div
                    class="se-vertical-ruler"
                    [style.left.px]="verticalRulerLeftPx()"
                    aria-hidden="true"
                  ></div>
                }

                @if (crossFileNextEditProposal(); as cfProp) {
                  <dc-editor-next-edit-banner
                    [proposal]="cfProp"
                    (jumpRequested)="handleNextEditTab()"
                    (dismissRequested)="clearNextEditProposal()"
                  />
                }

                @for (line of primaryLines(); track line.lineNumber) {
                  @if (line.codeLenses.length > 0) {
                    <div class="se-codelens-row">
                      @for (lens of line.codeLenses; track lens.label) {
                        <button
                          type="button"
                          class="se-codelens-btn"
                          (click)="onCodeLensClick(lens)"
                        >
                          {{ lens.label }}
                        </button>
                      }
                    </div>
                  }
                  <div
                    class="se-row"
                    [attr.data-line]="line.lineNumber"
                    [class.active-line]="line.isActiveLine"
                    [class.debug-line]="line.isDebugLine"
                    [class.whole-line-deco]="line.hasWholeLineDeco"
                    [attr.data-tag-depth]="tagDepthForLine(line.lineNumber)"
                  >
                    <div
                      class="se-gutter"
                      (pointerdown)="onGutterPointerDown($event, line, 'primary')"
                    >
                      @if (line.coverage; as cov) {
                        <span
                          class="se-cov-bar"
                          [attr.data-cov]="cov.status"
                          [title]="'Coverage: ' + cov.status + ' (' + cov.hits + ' hits)'"
                        ></span>
                      }
                      @if (line.gitHunk; as hunk) {
                        <button
                          type="button"
                          class="se-git-bar"
                          [attr.data-kind]="hunk.kind"
                          [attr.aria-label]="
                            'Inspect git ' + hunk.kind + ' hunk at line ' + line.lineNumber
                          "
                          title="Click to peek Git diff hunk"
                          (click)="toggleHunkPeek($event, hunk)"
                        ></button>
                      }
                      <span class="se-linenum">{{ line.displayLineNumber }}</span>
                      <span class="se-gutter-actions">
                        @if (line.breakpoint; as bp) {
                          <span
                            class="se-bp-dot"
                            [class.logpoint]="bp.kind === 'logpoint'"
                            [class.disabled]="!bp.enabled"
                            [title]="bp.condition ?? bp.logMessage ?? 'Breakpoint'"
                          >
                            <dc-icon
                              [name]="bp.kind === 'logpoint' ? 'logpoint' : 'breakpoint'"
                              [size]="10"
                              [tone]="bp.kind === 'logpoint' ? 'warning' : 'danger'"
                            />
                          </span>
                        }
                        @for (swatch of line.colors; track swatch.startCol) {
                          <button
                            type="button"
                            class="se-color-swatch"
                            [style.background-color]="swatch.hex"
                            [attr.aria-label]="'Edit color ' + swatch.raw"
                            [title]="'Click to edit color ' + swatch.raw"
                            (pointerdown)="$event.stopPropagation()"
                            (click)="openColorPicker($event, swatch)"
                          ></button>
                        }
                        @if (line.runnableScript; as scriptName) {
                          <button
                            type="button"
                            class="se-run-btn"
                            [attr.aria-label]="'Run script ' + scriptName"
                            [title]="'Run ' + scriptName"
                            (click)="onRunScript($event, scriptName)"
                          >
                            <dc-icon name="play" [size]="15" tone="success" />
                          </button>
                          <button
                            type="button"
                            class="se-run-btn"
                            [attr.aria-label]="'Debug script ' + scriptName"
                            [title]="'Debug ' + scriptName"
                            (click)="onDebugScript($event, scriptName)"
                          >
                            <dc-icon name="debug" [size]="13" tone="accent" />
                          </button>
                        }
                        @if (!line.runnableScript && line.runnableTest; as testName) {
                          <button
                            type="button"
                            class="se-run-btn"
                            [attr.aria-label]="'Debug test ' + testName"
                            [title]="'Debug test: ' + testName"
                            (click)="onDebugTest($event, testName, line.lineNumber)"
                          >
                            <dc-icon name="debug" [size]="13" tone="accent" />
                          </button>
                        }
                        @if (
                          activeNextEditProposal()?.targetBufferId === activeBufferId() &&
                          activeNextEditProposal()?.startLine === line.lineNumber
                        ) {
                          <span
                            class="se-gutter-next-edit"
                            data-testid="next-edit-gutter-marker"
                            [title]="
                              'Next Edit: ' +
                              (activeNextEditProposal()?.rationale || 'Predicted edit') +
                              ' (Tab)'
                            "
                            aria-label="Next-Edit prediction marker"
                          >
                            <dc-icon name="sparkles" [size]="11" tone="accent" />
                          </span>
                        }
                        @if (line.gutterKind === 'error' || line.gutterKind === 'warning') {
                          <span class="se-gutter-badge" aria-hidden="true">
                            <dc-icon
                              [name]="line.gutterKind === 'error' ? 'error' : 'warning'"
                              [size]="12"
                              [tone]="line.gutterKind === 'error' ? 'danger' : 'warning'"
                            />
                          </span>
                        }
                        @if (line.foldRange) {
                          <button
                            type="button"
                            class="se-fold-btn"
                            [class.folded]="line.isFoldedHeader"
                            [attr.aria-label]="
                              (line.isFoldedHeader ? 'Unfold' : 'Fold') + ' line ' + line.lineNumber
                            "
                            (click)="toggleFold($event, line.lineNumber)"
                          >
                            <dc-icon
                              [name]="line.isFoldedHeader ? 'fold-right' : 'fold-down'"
                              [size]="12"
                              tone="muted"
                            />
                          </button>
                        }
                      </span>
                    </div>

                    <div
                      class="se-code-line"
                      [class.se-code-wrapped]="effectiveWordWrap()"
                      [class.se-line-rtl]="line.hasRtl"
                      [attr.dir]="line.hasRtl ? 'auto' : null"
                      [style.tab-size]="activeTabSize()"
                      [attr.data-line]="line.lineNumber"
                      aria-hidden="true"
                      (pointerdown)="onCodeLinePointerDown($event, line, 'primary')"
                    >
                      @for (rect of line.selectionRects; track $index) {
                        <span
                          class="se-sel-rect"
                          [style.top.px]="rect.topPx"
                          [style.height.px]="lineHeightPx()"
                          [style.left.px]="rect.startVisualCol * charWidthPx() + 12"
                          [style.width.px]="rect.widthVisualCols * charWidthPx()"
                          aria-hidden="true"
                        ></span>
                      }
                      @for (tabRect of snippetTabstopRectsForLine(line.lineNumber); track $index) {
                        <span
                          class="se-snippet-tabstop"
                          [class.active]="tabRect.active"
                          [style.height.px]="lineHeightPx()"
                          [style.left.px]="tabRect.startCol * charWidthPx() + 12"
                          [style.width.px]="Math.max(4, tabRect.widthCols * charWidthPx())"
                          aria-hidden="true"
                        ></span>
                      }
                      @for (rp of line.remotePresences; track rp.participantId) {
                        @if (rp.selectionStartCol !== null && rp.selectionWidthCols > 0) {
                          <span
                            class="se-remote-sel"
                            [style.--se-remote-color]="rp.colorToken"
                            [style.left.px]="rp.selectionStartCol * charWidthPx() + 12"
                            [style.width.px]="rp.selectionWidthCols * charWidthPx()"
                            aria-hidden="true"
                          ></span>
                        }
                      }
                      @for (
                        wrapRow of line.wrapRows;
                        track wrapRow.rowIndex;
                        let isLastWrap = $last
                      ) {
                        <span class="se-wrap-row">
                          @for (seg of wrapRow.segments; track seg.key) {
                            <span
                              [class]="
                                seg.tokenClass +
                                (seg.decoClass ? ' ' + seg.decoClass : '') +
                                (seg.bracketClass ? ' ' + seg.bracketClass : '')
                              "
                              [attr.title]="seg.tooltip"
                              >{{ seg.text }}</span
                            >
                          }
                          @if (wrapRow.segments.length === 0) {
                            <span class="se-empty-line">&nbsp;</span>
                          }
                          @if (isLastWrap) {
                            @if (line.isFoldedHeader) {
                              <button
                                type="button"
                                class="se-fold-chip"
                                (pointerdown)="$event.stopPropagation()"
                                (click)="toggleFold($event, line.lineNumber)"
                              >
                                ... ({{ line.foldedLineCount }} lines)
                              </button>
                            }
                            @for (hint of line.inlayHints; track hint.column + hint.label) {
                              <span class="se-inlay-hint" aria-hidden="true">{{ hint.label }}</span>
                            }
                            @if (activeNextEditProposal(); as neProp) {
                              @if (
                                neProp.targetBufferId === activeBufferId() &&
                                neProp.startLine === line.lineNumber
                              ) {
                                <span
                                  class="se-ne-preview"
                                  data-testid="next-edit-diff-preview"
                                  aria-live="polite"
                                >
                                  @if (neProp.originalText) {
                                    <span class="se-ne-del" data-testid="next-edit-del">{{
                                      neProp.originalText
                                    }}</span>
                                  }
                                  <span class="se-ne-add" data-testid="next-edit-add">{{
                                    neProp.replacementText
                                  }}</span>
                                  <span class="se-ne-chip" data-testid="next-edit-hint">{{
                                    nextEditHintLabel()
                                  }}</span>
                                </span>
                              }
                            }
                            @if (
                              line.isActiveLine && activeGhostText() && !effectiveScreenReaderMode()
                            ) {
                              @if (activeGhostFirstLine(); as ghostLine) {
                                <span class="se-ghost-text" aria-hidden="true">{{
                                  ghostLine
                                }}</span>
                              }
                              <span class="se-ghost-hint-chip" aria-hidden="true">{{
                                ghostHintLabel()
                              }}</span>
                            }
                            @for (
                              finding of line.safetyFindings;
                              track finding.startCol + finding.codePoint
                            ) {
                              <span
                                class="se-safety-badge"
                                [attr.data-safety-kind]="finding.kind"
                                [attr.title]="finding.message"
                              >
                                [{{ finding.codePoint }} {{ finding.label }}]
                              </span>
                            }
                            @if (line.inlineDebugValue; as dbgVal) {
                              <span
                                class="se-debug-inline"
                                [class.changed]="dbgVal.changed"
                                aria-hidden="true"
                              >
                                {{ dbgVal.label }}
                              </span>
                            }
                            @if (line.blame; as blame) {
                              <span class="se-blame-inline" aria-hidden="true">
                                {{ blame.author }}, {{ blame.relativeTime }} - {{ blame.summary }}
                              </span>
                            }
                            @if (showErrorLens() && line.inlineDiagnostic; as diag) {
                              <span
                                class="se-error-lens"
                                [attr.data-severity]="diag.severity"
                                aria-hidden="true"
                              >
                                {{ diag.message }}
                              </span>
                            }
                          }
                        </span>
                      }
                      @if (
                        !effectiveScreenReaderMode() &&
                        line.isActiveLine &&
                        activeGhostBlockLines().length > 0
                      ) {
                        <div class="se-ghost-block" aria-hidden="true">
                          @for (ghostExtra of activeGhostBlockLines(); track $index) {
                            <div class="se-ghost-block-line">{{ ghostExtra || ' ' }}</div>
                          }
                        </div>
                      }
                      @for (rp of line.remotePresences; track rp.participantId) {
                        <span
                          class="se-remote-caret"
                          [style.--se-remote-color]="rp.colorToken"
                          [style.left.px]="rp.caretVisualCol * charWidthPx() + 12"
                          aria-hidden="true"
                        >
                          <span class="se-remote-flag">{{ rp.name }}</span>
                        </span>
                      }
                      @for (coord of line.caretCoords; track $index) {
                        <span
                          class="se-caret"
                          [class.block]="blockCaret()"
                          [style.top.px]="coord.topPx + 1"
                          [style.height.px]="lineHeightPx() - 2"
                          [style.left.px]="coord.leftPx + 12"
                          aria-hidden="true"
                        ></span>
                      }
                    </div>
                  </div>

                  @if (
                    activeHunkPeek()?.startLine === line.lineNumber && activeHunkPeek();
                    as peekHunk
                  ) {
                    <dc-editor-hunk-peek
                      [hunk]="peekHunk"
                      (stageHunk)="stageGitHunk.emit($event)"
                      (revertHunk)="revertGitHunk.emit($event)"
                      (closed)="closeHunkPeek()"
                    />
                  }

                  @if (peekLocations().length > 0 && peekAnchorLine() === line.lineNumber) {
                    <dc-editor-peek-zone
                      [title]="peekTitle()"
                      [locations]="peekLocations()"
                      (openLocation)="onPeekOpenLocation($event)"
                      (closed)="peekLocations.set([])"
                    />
                  }

                  @if (inlineEditAnchor(); as ieAnchor) {
                    @if (
                      ieAnchor.bufferId === activeBufferId() && ieAnchor.endLine === line.lineNumber
                    ) {
                      <dc-editor-inline-edit-zone
                        #inlineEditZone
                        [anchor]="ieAnchor"
                        [originalCode]="inlineEditOriginalCode()"
                        [proposedCode]="inlineEditProposedCode()"
                        [hunks]="inlineEditHunks()"
                        [streaming]="inlineEditStreaming()"
                        [errorMessage]="inlineEditError()"
                        [activeRulesCount]="inlineEditActiveRulesCount()"
                        [modelLabel]="inlineEditModelLabel()"
                        [enclosingNodeKind]="inlineEditEnclosingBlock()?.nodeKind ?? null"
                        [hasEnclosingBlockOption]="inlineEditEnclosingBlock() !== null"
                        [mentionOptions]="inlineEditMentionOptions()"
                        (submitted)="onInlineEditSubmitted($event)"
                        (scopeModeChanged)="onInlineEditScopeModeChanged($event)"
                        (hunkDecision)="onInlineEditHunkDecision($event)"
                        (mentionQueryChanged)="inlineEditMentionQueryChanged.emit($event)"
                        (mentionRequested)="inlineEditMentionRequested.emit($event)"
                        (applied)="onInlineEditApplied($event)"
                        (stopRequested)="inlineEditStopRequested.emit()"
                        (closed)="closeInlineEdit()"
                      />
                    }
                  }
                }

                @if (peekLocations().length > 0 && !isPeekAnchorVisible()) {
                  <dc-editor-peek-zone
                    [title]="peekTitle()"
                    [locations]="peekLocations()"
                    (openLocation)="onPeekOpenLocation($event)"
                    (closed)="peekLocations.set([])"
                  />
                }
              </div>

              <!-- Virtual Horizontal Scrollbar (Prompt 049) -->
              @if (!effectiveWordWrap() && primaryMaxFirstCol() > 0) {
                <div
                  class="se-hscroll"
                  role="scrollbar"
                  aria-label="Horizontal editor scrollbar"
                  aria-controls="se-primary-viewport"
                  aria-orientation="horizontal"
                  [attr.aria-valuemin]="0"
                  [attr.aria-valuemax]="primaryMaxFirstCol()"
                  [attr.aria-valuenow]="primaryFirstCol()"
                  (pointerdown)="onHScrollPointerDown($event, 'primary')"
                  (pointermove)="onHScrollPointerMove($event, 'primary')"
                  (pointerup)="onHScrollPointerUp($event)"
                >
                  <div
                    class="se-hscroll-thumb"
                    [style.left.%]="hScrollLeftPct()"
                    [style.width.%]="hScrollWidthPct()"
                  ></div>
                </div>
              }
            </div>

            <!-- Virtual Vertical Scrollbar (Prompt 021) -->
            <div
              class="se-vscroll"
              role="scrollbar"
              aria-label="Vertical editor scrollbar"
              aria-controls="se-primary-viewport"
              aria-orientation="vertical"
              [attr.aria-valuemin]="1"
              [attr.aria-valuemax]="primaryFrame()?.totalLines ?? 1"
              [attr.aria-valuenow]="primaryFirstLine()"
              (pointerdown)="onVScrollPointerDown($event, 'primary')"
              (pointermove)="onVScrollPointerMove($event, 'primary')"
              (pointerup)="onVScrollPointerUp($event)"
            >
              <div
                class="se-vscroll-thumb"
                [style.top.%]="vScrollTopPct()"
                [style.height.%]="vScrollHeightPct()"
              ></div>
            </div>

            @if (minimapVisible()) {
              <dc-editor-minimap
                [lines]="minimapSampleLines()"
                [language]="primaryFrame()?.language ?? 'plainText'"
                [totalLines]="primaryFrame()?.totalLines ?? 1"
                [firstLine]="primaryFirstLine()"
                [visibleRows]="effectiveVisibleRows()"
                [stripes]="overviewStripes()"
                (scrollToLine)="scrollPrimaryToLine($event)"
              />
            }
          </div>
        </ng-template>

        @if (isImageActiveBuffer() && !splitEnabled()) {
          <div class="se-pane se-pane-primary">
            <dc-editor-image-viewer
              [filePath]="activeBuffer()?.path ?? null"
              [fileName]="activeBuffer()?.title ?? 'image'"
              [assetLoader]="imageAssetLoader"
              [previewLoader]="previewImageLoader"
              (metricsChange)="onActiveImageMetricsChange($event)"
            />
          </div>
        } @else if (isSvgActiveBuffer() && svgViewMode() === 'preview') {
          <div class="se-pane se-pane-primary">
            <dc-editor-svg-preview
              [source]="activeBufferFullText()"
              [fileName]="activeBuffer()?.title ?? 'graphic.svg'"
              [embedded]="true"
              (sourceChange)="replaceActiveBufferContent($event)"
            />
          </div>
        } @else if (isSvgActiveBuffer() && svgViewMode() === 'split') {
          <dc-split-pane
            direction="horizontal"
            [ratio]="splitRatio()"
            (ratioChange)="splitRatio.set($event)"
          >
            <div dcSplitFirst class="se-pane se-pane-primary">
              <ng-container [ngTemplateOutlet]="primaryPaneTpl" />
            </div>
            <div dcSplitSecond class="se-pane se-pane-secondary">
              <dc-editor-svg-preview
                [source]="activeBufferFullText()"
                [fileName]="activeBuffer()?.title ?? 'graphic.svg'"
                [embedded]="true"
                (sourceChange)="replaceActiveBufferContent($event)"
              />
            </div>
          </dc-split-pane>
        } @else if (isMarkdownActiveBuffer() && markdownViewMode() === 'preview') {
          <div class="se-pane se-pane-primary">
            <article
              class="se-md-preview-pane"
              aria-label="Markdown live preview"
              [dcSafeHtml]="markdownPreviewHtml()"
              [dcSafeHtmlBasePath]="activeBuffer()?.path ?? null"
              [dcSafeHtmlImageLoader]="previewImageLoader"
            ></article>
          </div>
        } @else if (isMarkdownActiveBuffer() && markdownViewMode() === 'split') {
          <dc-split-pane
            direction="horizontal"
            [ratio]="splitRatio()"
            (ratioChange)="splitRatio.set($event)"
          >
            <div dcSplitFirst class="se-pane se-pane-primary">
              <ng-container [ngTemplateOutlet]="primaryPaneTpl" />
            </div>
            <div dcSplitSecond class="se-pane se-pane-secondary">
              <article
                class="se-md-preview-pane"
                aria-label="Markdown live preview"
                [dcSafeHtml]="markdownPreviewHtml()"
                [dcSafeHtmlBasePath]="activeBuffer()?.path ?? null"
                [dcSafeHtmlImageLoader]="previewImageLoader"
              ></article>
            </div>
          </dc-split-pane>
        } @else if (splitEnabled()) {
          <dc-split-pane
            [direction]="splitDirection()"
            [ratio]="splitRatio()"
            (ratioChange)="splitRatio.set($event)"
          >
            <div dcSplitFirst class="se-pane se-pane-primary">
              @if (isImageActiveBuffer()) {
                <dc-editor-image-viewer
                  [filePath]="activeBuffer()?.path ?? null"
                  [fileName]="activeBuffer()?.title ?? 'image'"
                  [assetLoader]="imageAssetLoader"
                  [previewLoader]="previewImageLoader"
                  (metricsChange)="onActiveImageMetricsChange($event)"
                />
              } @else {
                <ng-container [ngTemplateOutlet]="primaryPaneTpl" />
              }
            </div>

            <div
              dcSplitSecond
              class="se-pane se-pane-secondary"
              [class.se-pane-dimmed]="dimInactivePane() && activePane() === 'primary'"
            >
              <div class="se-split-header">
                <span
                  class="se-split-title"
                  [attr.data-git-status]="
                    secondaryBufferGitStatus() !== 'clean' ? secondaryBufferGitStatus() : null
                  "
                >
                  {{ secondaryBufferTitle() }}
                  @if (!isImageSecondaryBuffer()) {
                    <span class="se-split-caret-meta">
                      Ln {{ secondaryFrame()?.caret?.line ?? 1 }}, Col
                      {{ secondaryFrame()?.caret?.column ?? 1 }}
                    </span>
                  }
                </span>
                <div class="se-split-header-actions">
                  @if (secondaryBufferIsMoved()) {
                    <button
                      type="button"
                      class="se-action-btn"
                      title="Move tab back to primary pane"
                      (click)="restoreMovedSecondaryBuffer()"
                    >
                      Move Back
                    </button>
                  }
                  <button
                    type="button"
                    class="se-icon-btn"
                    aria-label="Close split pane"
                    title="Close Split"
                    (click)="toggleSplitView()"
                  >
                    <dc-icon name="close" [size]="11" />
                  </button>
                </div>
              </div>
              <div class="se-pane-body">
                @if (isImageSecondaryBuffer()) {
                  <dc-editor-image-viewer
                    [filePath]="secondaryBuffer()?.path ?? null"
                    [fileName]="secondaryBuffer()?.title ?? 'image'"
                    [assetLoader]="imageAssetLoader"
                    [previewLoader]="previewImageLoader"
                  />
                } @else {
                  <div class="se-viewport-column">
                    <div
                      #secondaryViewport
                      id="se-secondary-viewport"
                      class="se-viewport"
                      [class.se-pane-focused]="
                        splitEnabled() && activePane() === 'secondary' && secondaryFocused()
                      "
                      [style.--se-line-height-px.px]="lineHeightPx()"
                      role="presentation"
                      (wheel)="onViewportWheel($event, 'secondary')"
                      (mousedown)="onViewportMouseDown($event, 'secondary')"
                      (click)="onViewportClick($event, 'secondary')"
                      (pointerdown)="onViewportPointerDown($event, 'secondary')"
                      (pointermove)="onViewportPointerMove($event, 'secondary')"
                      (pointerup)="onViewportPointerUp($event, 'secondary')"
                    >
                      <textarea
                        #secondaryImeInput
                        class="se-ime-capture"
                        data-dc-editor-surface="true"
                        role="textbox"
                        aria-multiline="true"
                        aria-roledescription="secondary code editor"
                        aria-label="Secondary split code editor input"
                        [attr.aria-readonly]="readOnly()"
                        [style.top.px]="secondaryImeTopPx()"
                        [style.left.px]="secondaryImeLeftPx()"
                        autocomplete="off"
                        autocorrect="off"
                        autocapitalize="off"
                        writingsuggestions="false"
                        spellcheck="false"
                        (focus)="onImeFocus('secondary')"
                        (blur)="onImeBlur('secondary')"
                        (compositionstart)="onCompositionStart()"
                        (compositionend)="onCompositionEnd($event, 'secondary')"
                        (input)="onImeInput($event, 'secondary')"
                        (select)="onImeSelectionChange('secondary')"
                        (paste)="onImePaste($event, 'secondary')"
                        (copy)="onImeCopy($event, 'secondary')"
                        (cut)="onImeCut($event, 'secondary')"
                        (keydown)="onEditorKeydown($event, 'secondary')"
                      ></textarea>

                      @for (line of secondaryLines(); track line.lineNumber) {
                        <div
                          class="se-row"
                          [attr.data-line]="line.lineNumber"
                          [class.active-line]="line.isActiveLine"
                        >
                          <div
                            class="se-gutter"
                            (pointerdown)="onGutterPointerDown($event, line, 'secondary')"
                          >
                            <span class="se-linenum">{{ line.displayLineNumber }}</span>
                          </div>
                          <div
                            class="se-code-line"
                            [class.se-code-wrapped]="effectiveWordWrap()"
                            [class.se-line-rtl]="line.hasRtl"
                            [attr.dir]="line.hasRtl ? 'auto' : null"
                            [style.tab-size]="secondaryTabSize()"
                            [attr.data-line]="line.lineNumber"
                            aria-hidden="true"
                            (pointerdown)="onCodeLinePointerDown($event, line, 'secondary')"
                          >
                            @for (rect of line.selectionRects; track $index) {
                              <span
                                class="se-sel-rect"
                                [style.top.px]="rect.topPx"
                                [style.height.px]="lineHeightPx()"
                                [style.left.px]="rect.startVisualCol * charWidthPx() + 12"
                                [style.width.px]="rect.widthVisualCols * charWidthPx()"
                                aria-hidden="true"
                              ></span>
                            }
                            @for (wrapRow of line.wrapRows; track wrapRow.rowIndex) {
                              <span class="se-wrap-row">
                                @for (seg of wrapRow.segments; track seg.key) {
                                  <span
                                    [class]="
                                      seg.tokenClass +
                                      (seg.decoClass ? ' ' + seg.decoClass : '') +
                                      (seg.bracketClass ? ' ' + seg.bracketClass : '')
                                    "
                                    >{{ seg.text }}</span
                                  >
                                }
                                @if (wrapRow.segments.length === 0) {
                                  <span class="se-empty-line">&nbsp;</span>
                                }
                                @if ($last) {
                                  @for (
                                    finding of line.safetyFindings;
                                    track finding.startCol + finding.codePoint
                                  ) {
                                    <span
                                      class="se-safety-badge"
                                      [attr.data-safety-kind]="finding.kind"
                                      [attr.title]="finding.message"
                                    >
                                      [{{ finding.codePoint }} {{ finding.label }}]
                                    </span>
                                  }
                                }
                              </span>
                            }
                            @for (coord of line.caretCoords; track $index) {
                              <span
                                class="se-caret"
                                [class.block]="blockCaret()"
                                [style.top.px]="coord.topPx + 1"
                                [style.height.px]="lineHeightPx() - 2"
                                [style.left.px]="coord.leftPx + 12"
                                aria-hidden="true"
                              ></span>
                            }
                          </div>
                        </div>
                      }
                    </div>

                    @if (!effectiveWordWrap() && secondaryMaxFirstCol() > 0) {
                      <div
                        class="se-hscroll"
                        role="scrollbar"
                        aria-label="Secondary horizontal editor scrollbar"
                        aria-controls="se-secondary-viewport"
                        aria-orientation="horizontal"
                        [attr.aria-valuemin]="0"
                        [attr.aria-valuemax]="secondaryMaxFirstCol()"
                        [attr.aria-valuenow]="secondaryFirstCol()"
                        (pointerdown)="onHScrollPointerDown($event, 'secondary')"
                        (pointermove)="onHScrollPointerMove($event, 'secondary')"
                        (pointerup)="onHScrollPointerUp($event)"
                      >
                        <div
                          class="se-hscroll-thumb"
                          [style.left.%]="secondaryHScrollLeftPct()"
                          [style.width.%]="secondaryHScrollWidthPct()"
                        ></div>
                      </div>
                    }
                  </div>

                  <div
                    class="se-vscroll"
                    role="scrollbar"
                    aria-label="Secondary vertical editor scrollbar"
                    aria-controls="se-secondary-viewport"
                    aria-orientation="vertical"
                    [attr.aria-valuemin]="1"
                    [attr.aria-valuemax]="secondaryFrame()?.totalLines ?? 1"
                    [attr.aria-valuenow]="secondaryFirstLine()"
                    (pointerdown)="onVScrollPointerDown($event, 'secondary')"
                    (pointermove)="onVScrollPointerMove($event, 'secondary')"
                    (pointerup)="onVScrollPointerUp($event)"
                  >
                    <div
                      class="se-vscroll-thumb"
                      [style.top.%]="secondaryVScrollTopPct()"
                      [style.height.%]="secondaryVScrollHeightPct()"
                    ></div>
                  </div>
                }
              </div>
            </div>
          </dc-split-pane>
        } @else {
          <div class="se-pane se-pane-primary">
            <ng-container [ngTemplateOutlet]="primaryPaneTpl" />
          </div>
        }

        <!-- Floating Editor Overlays (Caret/Mouse Anchored with Viewport Edge-Flipping) -->
        @if (completionOpen() && completionItems().length > 0) {
          <dc-editor-completion-popup
            [items]="completionItems()"
            [activeIndex]="completionIndex()"
            [showDocs]="completionDocsVisible()"
            [smartMode]="completionSmartMode()"
            [expectedTypeLabel]="completionExpectedTypeLabel()"
            [smartFallbackMessage]="completionSmartFallbackMessage()"
            [anchorLeft]="imeLeftPx()"
            [anchorTop]="imeTopPx()"
            [lineHeightPx]="lineHeightPx()"
            [containerWidth]="viewportWidthPx()"
            [containerHeight]="viewportHeightPx()"
            (activeIndexChange)="onCompletionIndexChange($event)"
            (accepted)="acceptCompletion($event, 'insert')"
            (toggleDocs)="toggleCompletionDocs()"
          />
        }

        @if (activeSnippetChoices().length > 0 && !completionOpen()) {
          <dc-editor-snippet-choices-popup
            [open]="true"
            [choices]="activeSnippetChoices()"
            [selectedIndex]="snippetChoiceIndex()"
            [anchorLeft]="imeLeftPx()"
            [anchorTop]="imeTopPx()"
            [lineHeightPx]="lineHeightPx()"
            [containerWidth]="viewportWidthPx()"
            [containerHeight]="viewportHeightPx()"
            (choiceSelected)="acceptSnippetChoice($event)"
          />
        }

        <dc-editor-floating-overlays
          [signatureHelp]="signatureHelp()"
          [hoverCard]="hoverCard()"
          [codeActionsOpen]="codeActionsOpen()"
          [codeActions]="activeCodeActions()"
          [inlineRenameOpen]="inlineRenameOpen()"
          [inlineRenameDraft]="inlineRenameDraft()"
          [anchorLeft]="imeLeftPx()"
          [anchorTop]="imeTopPx()"
          [hoverAnchorLeft]="hoverAnchorLeftPx()"
          [hoverAnchorTop]="hoverAnchorTopPx()"
          [lineHeightPx]="lineHeightPx()"
          [containerWidth]="viewportWidthPx()"
          [containerHeight]="viewportHeightPx()"
          (signatureClosed)="signatureHelp.set(null)"
          (hoverClosed)="hoverCard.set(null)"
          (peekRequested)="openPeekDefinition()"
          (renameRequested)="openInlineRename()"
          (codeActionSelected)="applyCodeAction($event)"
          (codeActionsClosed)="closeCodeActions()"
          (renameDraftChange)="inlineRenameDraft.set($event)"
          (renameCommitted)="commitInlineRename()"
          (renameCanceled)="cancelInlineRename()"
        />

        @if (activeColorPicker(); as colorReq) {
          <dc-editor-color-picker
            [request]="colorReq"
            [anchorLeft]="imeLeftPx()"
            [anchorTop]="imeTopPx()"
            [lineHeightPx]="lineHeightPx()"
            [containerWidth]="viewportWidthPx()"
            [containerHeight]="viewportHeightPx()"
            (applied)="applyColorPicker($event)"
            (closed)="closeColorPicker()"
          />
        }

        @if (clipboardHistoryOpen()) {
          <dc-editor-clipboard-popup
            [entries]="clipboard.history()"
            [anchorLeft]="imeLeftPx()"
            [anchorTop]="imeTopPx()"
            [lineHeightPx]="lineHeightPx()"
            [containerWidth]="viewportWidthPx()"
            [containerHeight]="viewportHeightPx()"
            (selected)="pasteFromHistory($event)"
            (closed)="closeClipboardHistory()"
          />
        }

        @if (fileTypePickerBuffer(); as targetBuf) {
          <dc-editor-file-type-picker
            [targetTitle]="targetBuf.title"
            [currentLanguage]="targetBuf.language"
            [hasOverride]="hasFileTypeOverride(targetBuf.id)"
            (languageSelected)="applyFileTypeOverride(targetBuf.id, $event)"
            (reverted)="revertFileTypeOverride(targetBuf.id)"
            (closed)="closeFileTypePicker()"
          />
        }

        @if (encodingPickerOpen()) {
          <dc-editor-encoding-picker
            [currentEncoding]="primaryFrame()?.encoding ?? 'utf8'"
            (encodingSelected)="applyEncodingChange($event)"
            (closed)="closeEncodingPicker()"
          />
        }
      </div>

      <!-- Always-mounted ARIA live regions for structured screen reader announcements -->
      <div
        id="se-live-polite"
        class="se-sr-only"
        role="status"
        aria-live="polite"
        aria-atomic="true"
      >
        {{ livePoliteMessage() }}
      </div>
      <div
        id="se-live-assertive"
        class="se-sr-only"
        role="alert"
        aria-live="assertive"
        aria-atomic="true"
      >
        {{ liveAssertiveMessage() }}
      </div>

      <!-- Vim Ex / Search Command-Line Bar (visible when Vim commandLine mode or status msg active) -->
      @if (vimEnabled() && (vimStatus().mode === 'commandLine' || vimStatus().statusMessage)) {
        <div class="se-vim-cmdline" data-testid="vim-command-line" role="status" aria-live="polite">
          @if (vimStatus().mode === 'commandLine') {
            <span class="se-vim-cmd-prefix">{{ vimStatus().commandPrefix }}</span>
            <span class="se-vim-cmd-text">{{ vimStatus().commandLine }}</span>
          } @else if (vimStatus().statusMessage; as msg) {
            <span class="se-vim-cmd-msg">{{ msg }}</span>
          }
        </div>
      }

      <dc-editor-accessibility-help-dialog
        [open]="accessibilityHelpOpen()"
        [screenReaderOptimized]="effectiveScreenReaderMode()"
        [tabFocusMode]="tabFocusMode()"
        [tabSize]="activeTabSize()"
        [vimEnabled]="vimEnabled()"
        [vimModeLabel]="vimModeBadgeLabel()"
        (closed)="closeAccessibilityHelp()"
        (toggleScreenReaderMode)="screenReaderModeToggleRequested.emit()"
        (toggleTabFocusMode)="toggleTabFocusMode()"
      />

      <!-- Clickable Status Strip (hidden when host IDE provides a unified status bar) -->
      @if (showStatusBar()) {
        <footer class="se-status" aria-label="Editor status bar">
          @if (isImageActiveBuffer()) {
            <div class="se-status-left">
              @if (activeImageDimensionsLabel(); as dims) {
                <span class="se-status-item">{{ dims }}</span>
              }
              @if (activeImageByteSizeLabel(); as bytes) {
                <span class="se-status-item">{{ bytes }}</span>
              }
            </div>
            <div class="se-status-right">
              @if (activeImageMetrics(); as img) {
                <span class="se-status-item">{{
                  img.fitMode ? 'Fit (' + img.zoomPct + '%)' : img.zoomPct + '%'
                }}</span>
              }
              <span class="se-status-item">{{ activeImageFormatLabel() }} Image</span>
            </div>
          } @else {
            <div class="se-status-left">
              @if (vimEnabled()) {
                <span
                  class="se-status-item se-vim-badge"
                  [attr.data-vim-mode]="vimStatus().mode"
                  data-testid="se-vim-mode-badge"
                >
                  -- {{ vimModeBadgeLabel() }} --
                  @if (vimStatus().pendingKeys) {
                    <span class="se-vim-pending">{{ vimStatus().pendingKeys }}</span>
                  }
                  @if (vimStatus().recordingRegister; as rec) {
                    <span class="se-vim-pending">recording &#64;{{ rec }}</span>
                  }
                </span>
              }
              <span class="se-status-item">{{ caretLabel() }}</span>
              @if (selectionLabel(); as selInfo) {
                <span class="se-status-item se-status-accent">{{ selInfo }}</span>
              }
              @if (tabFocusMode()) {
                <button
                  type="button"
                  class="se-status-btn active"
                  data-testid="se-tab-focus-badge"
                  aria-label="Tab Moves Focus active (click to restore Tab indent)"
                  (click)="toggleTabFocusMode()"
                >
                  Tab Moves Focus
                </button>
              }
            </div>
            <div class="se-status-right">
              <button
                type="button"
                class="se-status-btn se-lock-btn"
                [class.active]="readOnly()"
                [attr.aria-pressed]="readOnly()"
                [attr.aria-label]="readOnly() ? 'Disable read-only mode' : 'Enable read-only mode'"
                [title]="readOnly() ? 'Read-Only (click to unlock)' : 'Writable (click to lock)'"
                (click)="toggleReadOnly()"
              >
                <dc-icon
                  [name]="readOnly() ? 'lock' : 'unlock'"
                  [size]="11"
                  [tone]="readOnly() ? 'warning' : 'muted'"
                />
                <span>{{ readOnly() ? 'Read-Only' : 'RW' }}</span>
              </button>
              <button
                type="button"
                class="se-status-btn"
                aria-label="Cycle line number mode"
                title="Cycle Absolute / Relative / Hybrid line numbers"
                (click)="cycleLineNumberMode()"
              >
                Ln: {{ lineNumberMode() }}
              </button>
              <button
                type="button"
                class="se-status-btn"
                [class.active]="activeBufferHasFileTypeOverride()"
                aria-label="Override file type"
                title="Click to Override File Type"
                (click)="openActiveFileTypePicker()"
              >
                {{ languageLabel() }}
              </button>
              <button
                type="button"
                class="se-status-btn"
                [class.active]="encodingPickerOpen()"
                aria-label="Change file encoding"
                title="Reopen or Save with Encoding"
                (click)="toggleEncodingPicker()"
              >
                {{ encodingLabel() }}
              </button>
              <button
                type="button"
                class="se-status-btn"
                aria-label="Toggle line ending"
                title="Click to cycle LF / CRLF / CR"
                (click)="cycleLineEnding()"
              >
                {{ lineEndingLabel() }}
              </button>
              <button
                type="button"
                class="se-status-btn"
                aria-label="Toggle indentation style"
                title="Click to toggle spaces and tabs"
                (click)="toggleIndentStyle()"
              >
                {{ indentLabel() }}
              </button>
              <button
                type="button"
                class="se-status-btn"
                aria-label="Reset editor font size"
                title="Cmd/Ctrl+Wheel to zoom; click to reset"
                (click)="fontSize.set(13)"
              >
                {{ fontSize() }}px
              </button>
            </div>
          }
        </footer>
      }

      <dc-modal-dialog
        [open]="pendingDirtyCloseIds().length > 0"
        title="Unsaved Changes"
        width="440px"
        [lightDismiss]="false"
        (closed)="cancelPendingDirtyClose()"
      >
        <div class="se-dirty-modal-body">
          @if (pendingDirtyCloseBuffers().length === 1) {
            <p class="se-dirty-modal-desc">
              Save changes to <strong>{{ pendingDirtyCloseBuffers()[0].title }}</strong> before
              closing?
            </p>
          } @else {
            <p class="se-dirty-modal-desc">
              You have {{ pendingDirtyCloseBuffers().length }} unsaved tabs. Save changes before
              closing?
            </p>
            <ul class="se-dirty-modal-list">
              @for (buf of pendingDirtyCloseBuffers(); track buf.id) {
                <li>{{ buf.path || buf.title }}</li>
              }
            </ul>
          }
          <p class="se-dirty-modal-hint">Your changes will be lost if you close without saving.</p>
        </div>
        <div dcModalFooter class="se-dirty-modal-footer">
          <button type="button" class="se-dirty-btn danger" (click)="discardPendingDirtyClose()">
            Discard
          </button>
          <div class="se-dirty-modal-footer-right">
            <button
              type="button"
              class="se-dirty-btn"
              data-autofocus="true"
              (click)="cancelPendingDirtyClose()"
            >
              Cancel
            </button>
            <button
              type="button"
              class="se-dirty-btn primary"
              (click)="saveAndClosePendingDirtyClose()"
            >
              Save &amp; Close
            </button>
          </div>
        </div>
      </dc-modal-dialog>
    </div>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      color: var(--ed-text);
      background: var(--ed-bg);
      font-family: var(--dc-font-ui);
    }

    :host([hidden]) {
      display: none;
    }

    :host(.se-ligatures) .se-viewport {
      font-variant-ligatures: contextual common-ligatures;
    }

    :host(.se-word-wrap) .se-code-line {
      white-space: pre-wrap;
      overflow-wrap: anywhere;
    }

    :host(.se-dim-inactive) .se-pane-primary,
    .se-pane-dimmed {
      opacity: 0.72;
      transition: opacity 150ms ease;
    }

    .se-shell {
      position: relative;
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      border: none;
      border-radius: inherit;
      overflow: hidden;
      background: var(--ed-bg);
    }

    .se-tabbar {
      display: flex;
      align-items: stretch;
      justify-content: space-between;
      gap: 8px;
      padding: 0 8px 0 0;
      min-height: 36px;
      background: var(--dc-bg-tabwell);
      box-shadow: inset 0 -1px 0 var(--dc-border-subtle);
    }

    .se-tabs {
      display: flex;
      align-items: flex-end;
      flex: 1 1 auto;
      gap: 0;
      height: 36px;
      overflow-x: auto;
      overflow-y: hidden;
      scrollbar-width: none;
      min-width: 0;
      padding: 0;
      margin: 0;
    }

    .se-new-tab-btn {
      align-self: center;
      flex-shrink: 0;
    }

    .se-tabs::-webkit-scrollbar {
      display: none;
    }

    .se-tab {
      position: relative;
      display: inline-flex;
      align-items: center;
      height: 36px;
      box-sizing: border-box;
      border: 1px solid transparent;
      border-bottom: none;
      border-radius: 8px 8px 0 0;
      background: transparent;
      color: var(--dc-text-muted);
      flex-shrink: 0;
      transition:
        background-color 110ms ease,
        color 110ms ease,
        border-color 110ms ease;
    }

    .se-tab:hover:not(.active) {
      height: 35px;
      margin-bottom: 1px;
      background: var(--dc-bg-hover);
      color: var(--dc-text);
      border-radius: 8px 8px 0 0;
    }

    .se-tab.active {
      background: var(--ed-bg);
      color: var(--ed-text);
      font-weight: 600;
      z-index: 2;
      border: 1px solid var(--dc-border-subtle);
      border-bottom: none;
      border-radius: 8px 8px 0 0;
    }

    .se-tab.active:first-child {
      border-left-color: transparent;
      border-top-left-radius: 0;
    }

    .se-tab.preview .se-tab-title {
      font-style: italic;
    }

    .se-tab[data-git-status] .se-tab-title,
    .se-split-title[data-git-status] {
      color: var(--se-vcs-c);
    }
    [data-git-status='modified'] {
      --se-vcs-c: var(--dc-vcs-modified);
    }
    [data-git-status='added'] {
      --se-vcs-c: var(--dc-vcs-added);
    }
    [data-git-status='untracked'] {
      --se-vcs-c: var(--dc-vcs-untracked);
    }
    [data-git-status='conflict'] {
      --se-vcs-c: var(--dc-vcs-conflict);
    }
    [data-git-status='deleted'] {
      --se-vcs-c: var(--dc-vcs-deleted);
    }
    [data-git-status='ignored'] {
      --se-vcs-c: var(--dc-vcs-ignored);
    }
    [data-git-status='renamed'] {
      --se-vcs-c: var(--dc-vcs-renamed);
    }

    .se-tab-path {
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 400;
      opacity: 0.85;
      white-space: nowrap;
    }

    .se-tab-select {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      border: none;
      background: transparent;
      color: inherit;
      font-size: 12px;
      font-weight: inherit;
      padding: 4px 6px 4px 11px;
      cursor: pointer;
    }

    .se-tab-close {
      margin-right: 4px;
      opacity: 0;
      transition:
        opacity 110ms ease,
        background-color 110ms ease;
    }

    .se-tab.active .se-tab-close,
    .se-tab:hover .se-tab-close,
    .se-tab-close:focus-visible {
      opacity: 0.75;
    }

    .se-tab-close:hover {
      opacity: 1;
    }

    .se-tab-close,
    .se-icon-btn,
    .se-action-btn,
    .se-status-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 4px 7px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
    }

    .se-tab-close {
      padding: 3px;
      border-radius: 5px;
    }

    .se-tabs > .se-icon-btn {
      height: 28px;
      align-self: center;
      margin: 0 4px;
    }

    .se-tab-close:hover,
    .se-icon-btn:hover,
    .se-action-btn:hover,
    .se-status-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .se-action-btn.active,
    .se-icon-btn.active,
    .se-status-btn.active {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-weight: 600;
    }

    .se-dirty-dot {
      width: 6px;
      height: 6px;
      border-radius: 999px;
      background: var(--dc-accent);
      display: inline-block;
    }

    .se-tab-actions,
    .se-svg-mode-group,
    .se-md-mode-group,
    .se-split-header-actions {
      display: inline-flex;
      align-items: center;
      gap: 3px;
      flex-shrink: 0;
    }
    .se-md-mode-group {
      padding: 2px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-control);
      gap: 2px;
    }
    .se-md-mode-btn {
      padding: 3px 6px;
      border-radius: 5px;
    }
    .se-md-mode-btn.active {
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      box-shadow: var(--dc-shadow-sm);
    }
    .se-md-preview-pane {
      flex: 1 1 auto;
      min-width: 0;
      min-height: 0;
      overflow: auto;
      scrollbar-width: thin;
      scrollbar-color: var(--dc-scrollbar-thumb) transparent;
      padding: 20px 28px 36px;
      background: var(--ed-bg);
      color: var(--ed-text);
      font: 14px/1.65 var(--dc-font-ui);
    }

    @supports not (scrollbar-color: auto) {
      .se-md-preview-pane::-webkit-scrollbar {
        width: 8px;
        height: 8px;
      }
      .se-md-preview-pane::-webkit-scrollbar-thumb {
        background: var(--dc-scrollbar-thumb);
        border-radius: 999px;
      }
    }

    .se-tab-actions {
      align-self: center;
      padding-bottom: 0;
    }

    .se-breadcrumbs {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 6px 14px 4px;
      min-height: 26px;
      background: var(--ed-bg);
    }

    .se-breadcrumb-right {
      display: inline-flex;
      align-items: center;
      gap: 6px;
    }

    .se-lightbulb-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: none;
      background: transparent;
      cursor: pointer;
      padding: 2px 4px;
      border-radius: var(--dc-radius-sm);
    }

    .se-lightbulb-btn:hover {
      background: var(--dc-bg-hover);
    }

    .se-workspace {
      position: relative;
      flex: 1 1 auto;
      display: flex;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .se-pane {
      display: flex;
      flex-direction: column;
      flex: 1 1 auto;
      min-width: 0;
      min-height: 0;
      background: var(--ed-bg);
    }

    .se-pane-body {
      position: relative;
      flex: 1 1 auto;
      display: flex;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .se-viewport-column {
      flex: 1 1 auto;
      display: flex;
      flex-direction: column;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .se-split-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 4px 12px;
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--dc-bg-tabwell);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .se-split-title {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .se-split-caret-meta {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .se-pane-focused {
      box-shadow: inset 0 2px 0 var(--dc-accent);
    }

    .se-hscroll {
      position: relative;
      height: 10px;
      flex: 0 0 10px;
      background: transparent;
      border-top: 1px solid var(--dc-border-subtle);
      cursor: pointer;
      user-select: none;
    }

    .se-hscroll-thumb {
      position: absolute;
      top: 1px;
      bottom: 1px;
      min-width: 24px;
      border-radius: 999px;
      background: var(--dc-scrollbar-thumb);
    }

    .se-hscroll:hover .se-hscroll-thumb {
      background: var(--dc-scrollbar-thumb-hover);
    }

    .se-viewport {
      position: relative;
      flex: 1 1 auto;
      overflow: hidden;
      font-family: var(--dc-font-mono);
      font-size: var(--ed-font-size, var(--dc-font-size-code));
      font-weight: var(--ed-font-weight, 400);
      line-height: var(--ed-line-height, 1.65);
      letter-spacing: var(--ed-letter-spacing, 0px);
      font-variant-numeric: tabular-nums;
      text-rendering: optimizeLegibility;
      -webkit-font-smoothing: auto;
      background: var(--ed-bg);
      color: var(--ed-text);
      padding: 4px 0;
      cursor: text;
    }

    :host-context(:root[data-ed-scheme-mode='dark']) .se-viewport {
      -webkit-font-smoothing: antialiased;
      -moz-osx-font-smoothing: grayscale;
    }

    .se-vertical-ruler {
      position: absolute;
      top: 0;
      bottom: 0;
      width: 1px;
      background: var(--ed-ruler);
      pointer-events: none;
      z-index: 1;
    }

    .se-vscroll {
      position: relative;
      width: 10px;
      flex: 0 0 10px;
      background: transparent;
      cursor: pointer;
      user-select: none;
    }

    .se-vscroll-thumb {
      position: absolute;
      left: 1px;
      right: 1px;
      min-height: 20px;
      border-radius: 999px;
      background: var(--dc-scrollbar-thumb);
    }

    .se-vscroll:hover .se-vscroll-thumb {
      background: var(--dc-scrollbar-thumb-hover);
    }

    .se-ime-capture {
      position: absolute;
      top: 0;
      left: 0;
      width: 2px;
      height: 1.55em;
      min-height: 18px;
      font-family: inherit;
      font-size: inherit;
      line-height: inherit;
      opacity: 0;
      color: transparent;
      background: transparent;
      caret-color: transparent;
      padding: 0;
      margin: 0;
      border: 0;
      outline: none;
      resize: none;
      overflow: hidden;
      pointer-events: none;
      user-select: text;
      -webkit-user-select: text;
    }

    .se-codelens-row {
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 1px 12px 0 84px;
      font-family: var(--dc-font-ui);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .se-codelens-btn {
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 0 2px;
      cursor: pointer;
    }

    .se-codelens-btn:hover {
      color: var(--dc-accent);
      text-decoration: underline;
    }

    .se-row {
      display: flex;
      align-items: stretch;
      min-height: 1.55em;
      user-select: none;
      -webkit-user-select: none;
    }

    .se-row.active-line {
      background: var(--ed-line-highlight);
    }

    .se-row.debug-line {
      background: var(--ed-diff-modified);
    }

    .se-gutter {
      position: sticky;
      left: 0;
      z-index: 2;
      flex: 0 0 74px;
      display: inline-flex;
      align-items: flex-start;
      justify-content: flex-start;
      gap: 4px;
      padding: 0 6px 0 8px;
      background: var(--ed-gutter-bg);
      color: var(--ed-gutter-fg);
      border-right: 1px solid var(--dc-border-subtle);
      user-select: none;
      cursor: pointer;
    }

    .se-row.active-line .se-linenum {
      color: var(--dc-text);
      font-weight: 600;
    }

    .se-linenum {
      font-variant-numeric: tabular-nums;
      font-size: 0.9em;
      min-width: 26px;
      text-align: right;
    }

    .se-gutter-actions {
      display: inline-flex;
      align-items: center;
      justify-content: flex-start;
      gap: 2px;
      flex: 1 1 auto;
      min-width: 24px;
    }

    .se-bp-dot {
      display: inline-flex;
      align-items: center;
    }

    .se-bp-dot.disabled {
      opacity: 0.35;
    }

    .se-cov-bar {
      position: absolute;
      left: 0;
      top: 0;
      bottom: 0;
      width: 3px;
    }

    .se-cov-bar[data-cov='covered'] {
      background: var(--dc-success);
    }

    .se-cov-bar[data-cov='partial'] {
      background: var(--dc-warning);
    }

    .se-cov-bar[data-cov='uncovered'] {
      background: var(--dc-danger);
    }

    .se-git-bar {
      position: absolute;
      right: 0;
      top: 1px;
      bottom: 1px;
      width: 3px;
      padding: 0;
      border: none;
      cursor: pointer;
      background: var(--dc-accent);
    }

    .se-git-bar[data-kind='added'] {
      background: var(--dc-success);
    }

    .se-git-bar[data-kind='deleted'] {
      background: var(--dc-danger);
    }

    .se-run-btn,
    .se-fold-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: none;
      background: transparent;
      padding: 1px;
      border-radius: 3px;
      cursor: pointer;
    }

    .se-fold-btn {
      opacity: 0;
      margin-left: auto;
      transition: opacity 120ms ease;
    }

    .se-gutter:hover .se-fold-btn,
    .se-fold-btn:focus-visible,
    .se-fold-btn.folded {
      opacity: 1;
    }

    .se-run-btn:hover,
    .se-fold-btn:hover {
      background: var(--dc-bg-hover);
    }

    .se-gutter-badge {
      display: inline-flex;
      align-items: center;
    }

    .se-code-line {
      position: relative;
      flex: 1 1 auto;
      display: flex;
      flex-direction: column;
      align-items: stretch;
      color: inherit;
      font: inherit;
      text-align: left;
      white-space: pre;
      padding: 0 12px;
      margin: 0;
      cursor: text;
      min-width: 0;
    }

    .se-wrap-row {
      display: inline-flex;
      align-items: center;
      min-height: var(--se-line-height-px, 21.45px);
      height: var(--se-line-height-px, 21.45px);
      white-space: pre;
    }

    .se-sel-rect {
      position: absolute;
      background: var(--ed-selection);
      border-radius: 2px;
      pointer-events: none;
    }

    :host(.se-unfocused) .se-sel-rect {
      background: var(--ed-selection-inactive);
    }

    .se-snippet-tabstop {
      position: absolute;
      top: 0;
      border-radius: 2px;
      border: 1px dashed var(--ed-snippet-tabstop);
      background: color-mix(in srgb, var(--ed-snippet-tabstop) 18%, transparent);
      pointer-events: none;
    }

    .se-snippet-tabstop.active {
      border-style: solid;
      border-color: var(--ed-snippet-tabstop-active);
      background: color-mix(in srgb, var(--ed-snippet-tabstop-active) 24%, transparent);
    }

    .se-color-swatch {
      display: inline-block;
      width: 11px;
      height: 11px;
      padding: 0;
      border-radius: 2px;
      border: 1px solid var(--dc-border);
      margin-right: 4px;
      flex-shrink: 0;
      cursor: pointer;
    }

    .se-fold-chip {
      margin-left: 6px;
      padding: 1px 7px;
      border: none;
      border-radius: 999px;
      background: var(--ed-token-folded-bg, var(--dc-bg-control));
      color: var(--ed-token-folded, var(--dc-text-muted));
      font: 10px var(--dc-font-ui);
      cursor: pointer;
    }

    .se-inlay-hint,
    .se-ghost-text,
    .se-ghost-hint-chip,
    .se-ghost-block,
    .se-debug-inline,
    .se-blame-inline,
    .se-error-lens,
    .se-remote-sel,
    .se-remote-caret,
    .se-remote-flag {
      pointer-events: none;
      user-select: none;
    }

    .se-inlay-hint {
      margin-left: 5px;
      padding: 0 4px;
      border-radius: 3px;
      background: var(--ed-inlay-bg);
      color: var(--ed-inlay-fg);
      font-size: 0.85em;
    }

    .se-ghost-text {
      color: var(--ed-ghost-fg, var(--dc-text-muted));
      font-style: italic;
    }

    .se-gutter-next-edit {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 14px;
      height: 14px;
      border-radius: 999px;
      background: color-mix(in srgb, var(--dc-accent) 18%, transparent);
    }

    .se-ne-preview {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      margin-left: 10px;
      padding: 0 6px;
      border-radius: 3px;
      border: 1px solid color-mix(in srgb, var(--dc-accent) 45%, var(--dc-border));
      background: var(--dc-bg-elevated);
      font: 0.92em var(--dc-font-mono);
      pointer-events: none;
      user-select: none;
    }
    .se-ne-del,
    .se-ne-add {
      padding: 0 3px;
      border-radius: 2px;
    }
    .se-ne-del {
      color: var(--dc-danger);
      background: color-mix(in srgb, var(--dc-danger) 14%, transparent);
      text-decoration: line-through;
    }
    .se-ne-add {
      color: var(--dc-success);
      background: color-mix(in srgb, var(--dc-success) 16%, transparent);
    }
    .se-ne-chip {
      font: 600 10px var(--dc-font-ui);
      color: var(--dc-accent);
      white-space: nowrap;
    }

    .se-ghost-hint-chip {
      margin-left: 10px;
      padding: 1px 6px;
      border-radius: 3px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-elevated);
      color: var(--dc-text-muted);
      font: normal 10px/1.4 var(--dc-font-ui);
      opacity: 0.85;
      white-space: nowrap;
    }

    .se-ghost-block {
      position: absolute;
      top: 100%;
      left: 0;
      right: 0;
      z-index: 4;
      padding: 0 12px;
      color: var(--ed-ghost-fg, var(--dc-text-muted));
      background: color-mix(in srgb, var(--ed-bg) 92%, var(--dc-bg-elevated));
      border-left: 2px solid color-mix(in srgb, var(--dc-accent) 35%, transparent);
      font-style: italic;
      white-space: pre;
    }

    .se-ghost-block-line {
      min-height: var(--se-line-height-px, 21.45px);
      height: var(--se-line-height-px, 21.45px);
      display: flex;
      align-items: center;
    }

    .se-debug-inline {
      margin-left: 14px;
      padding: 0 6px;
      border-radius: 3px;
      background: var(--ed-inlay-bg);
      color: var(--dc-accent);
      font-size: 0.85em;
    }

    .se-debug-inline.changed {
      color: var(--dc-warning);
      font-weight: 600;
    }

    .se-blame-inline {
      margin-left: 18px;
      color: var(--dc-text-muted);
      font: 11px var(--dc-font-ui);
    }

    .se-error-lens {
      margin-left: 14px;
      padding: 0 7px;
      border-radius: 3px;
      font: 11px var(--dc-font-ui);
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      max-width: 420px;
      color: var(--dc-accent);
      background: color-mix(in srgb, var(--dc-accent) 12%, transparent);
    }
    .se-error-lens[data-severity='error'] {
      color: var(--ed-diag-error, var(--dc-danger));
      background: var(
        --ed-diag-error-bg,
        color-mix(in srgb, var(--ed-diag-error, var(--dc-danger)) 14%, transparent)
      );
    }
    .se-error-lens[data-severity='warning'] {
      color: var(--ed-diag-warning, var(--dc-warning));
      background: var(
        --ed-diag-warning-bg,
        color-mix(in srgb, var(--ed-diag-warning, var(--dc-warning)) 14%, transparent)
      );
    }

    .se-remote-sel,
    .se-remote-caret {
      position: absolute;
      inset: 0 auto 0 0;
    }
    .se-remote-sel {
      background: color-mix(in srgb, var(--se-remote-color, var(--dc-collab-1)) 24%, transparent);
      border-radius: 2px;
    }
    .se-remote-caret {
      width: 2px;
      background: var(--se-remote-color, var(--dc-collab-1));
      z-index: 4;
    }
    .se-remote-flag {
      position: absolute;
      left: 0;
      top: -13px;
      padding: 0 5px;
      border-radius: 3px 3px 3px 0;
      background: var(--se-remote-color, var(--dc-collab-1));
      color: var(--dc-accent-fg);
      font: 600 9px/13px var(--dc-font-ui);
      white-space: nowrap;
    }
    .se-caret {
      position: absolute;
      width: 2px;
      background: var(--ed-caret);
      pointer-events: none;
      animation: se-caret-blink var(--ed-caret-blink-ms, 1050ms) ease-in-out infinite;
    }
    :host([data-caret-blink='false']) .se-caret {
      animation: none;
    }
    :host([data-caret-full-height='true']) .se-caret {
      top: 0;
      bottom: 0;
    }
    :host([data-show-line-numbers='false']) .se-linenum,
    :host([data-show-color-previews='false']) .se-color-swatch {
      display: none;
    }
    :host(.se-unfocused) .se-caret {
      animation: none;
      opacity: 0.35;
    }
    .se-caret.block {
      width: 1ch;
      opacity: 0.45;
    }
    @keyframes se-caret-blink {
      0%,
      48%,
      100% {
        opacity: 1;
      }
      55%,
      95% {
        opacity: 0.15;
      }
    }
    [class*='se-bracket-d'] {
      font-weight: 600;
    }
    .se-bracket-d0 {
      color: var(--ed-bracket-1);
    }
    .se-bracket-d1 {
      color: var(--ed-bracket-2);
    }
    .se-bracket-d2 {
      color: var(--ed-bracket-3);
    }
    .se-bracket-d3 {
      color: var(--ed-bracket-4);
    }
    .se-bracket-d4 {
      color: var(--ed-bracket-5);
    }
    .se-bracket-d5 {
      color: var(--ed-bracket-6);
    }
    .se-bracket-unmatched {
      color: var(--dc-danger);
      text-decoration: underline wavy var(--dc-danger);
    }
    .se-bracket-match {
      background: color-mix(in srgb, var(--dc-accent) 20%, transparent);
      outline: 1px solid var(--dc-accent);
    }

    .syn-keyword {
      color: var(--syn-keyword);
      background: var(--syn-keyword-bg, transparent);
      font-weight: var(--syn-keyword-weight, 500);
      font-style: var(--syn-keyword-style, normal);
      text-decoration: var(--syn-keyword-deco, none);
    }
    .syn-string {
      color: var(--syn-string);
      background: var(--syn-string-bg, transparent);
      font-weight: var(--syn-string-weight, normal);
      font-style: var(--syn-string-style, normal);
      text-decoration: var(--syn-string-deco, none);
    }
    .syn-number {
      color: var(--syn-number);
      background: var(--syn-number-bg, transparent);
      font-weight: var(--syn-number-weight, normal);
      font-style: var(--syn-number-style, normal);
      text-decoration: var(--syn-number-deco, none);
    }
    .syn-type {
      color: var(--syn-type);
      background: var(--syn-type-bg, transparent);
      font-weight: var(--syn-type-weight, normal);
      font-style: var(--syn-type-style, normal);
      text-decoration: var(--syn-type-deco, none);
    }
    .syn-function {
      color: var(--syn-function);
      background: var(--syn-function-bg, transparent);
      font-weight: var(--syn-function-weight, normal);
      font-style: var(--syn-function-style, normal);
      text-decoration: var(--syn-function-deco, none);
    }
    .syn-property {
      color: var(--syn-property);
      background: var(--syn-property-bg, transparent);
      font-weight: var(--syn-property-weight, normal);
      font-style: var(--syn-property-style, normal);
      text-decoration: var(--syn-property-deco, none);
    }
    .syn-comment {
      color: var(--syn-comment);
      background: var(--syn-comment-bg, transparent);
      font-weight: var(--syn-comment-weight, normal);
      font-style: var(--syn-comment-style, italic);
      text-decoration: var(--syn-comment-deco, none);
    }
    .syn-todo {
      color: var(--ed-token-todo, var(--dc-accent));
      background: var(--ed-token-todo-bg, transparent);
      font-weight: var(--ed-token-todo-weight, 500);
      font-style: var(--ed-token-todo-style, italic);
      text-decoration: var(--ed-token-todo-deco, none);
    }
    .syn-operator {
      color: var(--syn-operator);
      background: var(--syn-operator-bg, transparent);
      font-weight: var(--syn-operator-weight, normal);
      font-style: var(--syn-operator-style, normal);
      text-decoration: var(--syn-operator-deco, none);
    }
    .syn-plain {
      color: var(--ed-text);
    }

    .syn-sem-namespace {
      color: var(--syn-sem-namespace, var(--syn-type));
    }
    .syn-sem-type {
      color: var(--syn-sem-type, var(--syn-type));
    }
    .syn-sem-class {
      color: var(--syn-sem-class, var(--syn-type));
    }
    .syn-sem-enum {
      color: var(--syn-sem-enum, var(--syn-type));
    }
    .syn-sem-interface {
      color: var(--syn-sem-interface, var(--syn-type));
      font-style: italic;
    }
    .syn-sem-struct {
      color: var(--syn-sem-struct, var(--syn-type));
    }
    .syn-sem-type-parameter {
      color: var(--syn-sem-type-parameter, var(--syn-type));
    }
    .syn-sem-parameter {
      color: var(--syn-sem-parameter, var(--syn-property));
    }
    .syn-sem-variable {
      color: var(--syn-sem-variable, var(--ed-text));
    }
    .syn-sem-property {
      color: var(--syn-sem-property, var(--syn-property));
    }
    .syn-sem-enum-member {
      color: var(--syn-sem-enum-member, var(--syn-number));
    }
    .syn-sem-event {
      color: var(--syn-sem-event, var(--syn-property));
    }
    .syn-sem-function {
      color: var(--syn-sem-function, var(--syn-function));
    }
    .syn-sem-method {
      color: var(--syn-sem-method, var(--syn-function));
    }
    .syn-sem-macro {
      color: var(--syn-sem-macro, var(--syn-keyword));
    }
    .syn-sem-decorator {
      color: var(--syn-sem-decorator, var(--syn-keyword));
    }
    .syn-mod-deprecated {
      text-decoration: line-through;
      color: var(--syn-sem-deprecated, var(--syn-comment));
      opacity: 0.78;
    }
    .syn-mod-readonly,
    .syn-mod-declaration {
      font-weight: 500;
    }
    .syn-mod-static,
    .syn-mod-abstract {
      font-style: italic;
    }
    .se-doc-hl-text,
    .se-doc-hl-read,
    .se-doc-hl-write,
    .se-linked-edit {
      border-radius: 2px;
    }
    .se-doc-hl-text {
      background: color-mix(in srgb, var(--dc-accent) 16%, transparent);
    }
    .se-doc-hl-read {
      background: color-mix(in srgb, var(--dc-accent) 22%, transparent);
    }
    .se-doc-hl-write {
      background: color-mix(in srgb, var(--dc-warning) 24%, transparent);
    }
    .se-linked-edit {
      background: color-mix(in srgb, var(--dc-accent) 14%, transparent);
      outline: 1px solid color-mix(in srgb, var(--dc-accent) 55%, transparent);
    }
    .se-doc-link {
      text-decoration: underline var(--dc-accent);
      cursor: pointer;
    }

    .deco-error {
      color: var(--ed-diag-error, inherit);
      background: var(--ed-diag-error-bg, transparent);
      text-decoration: var(
        --ed-diag-error-deco,
        underline wavy var(--ed-diag-error, var(--dc-danger))
      );
    }
    .deco-warning {
      color: var(--ed-diag-warning, inherit);
      background: var(--ed-diag-warning-bg, transparent);
      text-decoration: var(
        --ed-diag-warning-deco,
        underline wavy var(--ed-diag-warning, var(--dc-warning))
      );
    }
    .deco-info {
      color: var(--ed-diag-weak-warning, inherit);
      text-decoration: var(
        --ed-diag-weak-warning-deco,
        underline dotted var(--ed-diag-weak-warning, var(--dc-accent))
      );
    }
    .deco-hint {
      text-decoration: underline dotted var(--ed-diag-weak-warning, var(--dc-text-muted));
    }
    .deco-deprecated {
      color: var(--ed-token-deprecated, inherit);
      text-decoration: var(--ed-token-deprecated-deco, line-through);
    }
    .deco-unused {
      color: var(--ed-token-unused, inherit);
      opacity: 0.65;
    }
    .deco-search-hit {
      color: var(--ed-search-match, inherit);
      background: var(--ed-search-match-bg, var(--ed-selection));
      border-radius: 2px;
    }

    .se-row[data-tag-depth] .se-code-line {
      box-shadow: inset 3px 0 0
        color-mix(
          in srgb,
          var(--se-tag-c) calc(var(--ed-tag-tree-opacity, 0.25) * 100%),
          transparent
        );
    }
    .se-row[data-tag-depth='1'] {
      --se-tag-c: var(--ed-bracket-1);
    }
    .se-row[data-tag-depth='2'] {
      --se-tag-c: var(--ed-bracket-2);
    }
    .se-row[data-tag-depth='3'] {
      --se-tag-c: var(--ed-bracket-3);
    }
    .se-row[data-tag-depth='4'] {
      --se-tag-c: var(--ed-bracket-4);
    }
    .se-row[data-tag-depth='5'] {
      --se-tag-c: var(--ed-bracket-5);
    }
    .se-row[data-tag-depth='6'] {
      --se-tag-c: var(--ed-bracket-6);
    }

    :host([data-screen-reader='true']) * {
      animation: none !important;
      transition: none !important;
    }
    .se-line-rtl {
      unicode-bidi: plaintext;
    }
    .se-safety-bidi,
    .se-safety-invisible,
    .se-safety-confusable {
      border-radius: 2px;
      background: color-mix(in srgb, var(--dc-danger) 24%, transparent);
      outline: 1px solid var(--dc-danger);
    }
    .se-safety-badge {
      display: inline-flex;
      align-items: center;
      margin-left: 6px;
      padding: 0 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--se-sb-c, var(--dc-danger));
      background: color-mix(in srgb, var(--se-sb-c, var(--dc-danger)) 16%, var(--ed-bg));
      color: var(--se-sb-c, var(--dc-danger));
      font: 700 10px var(--dc-font-mono);
    }
    .se-safety-badge[data-safety-kind='invisibleChar'],
    .se-safety-badge[data-safety-kind='confusableHomoglyph'] {
      --se-sb-c: var(--dc-warning);
    }
    .se-spell-wave {
      text-decoration: underline dotted var(--dc-info, var(--dc-accent));
    }
    .se-vim-cmdline {
      display: flex;
      align-items: center;
      gap: 4px;
      padding: 2px 12px;
      border-top: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font: 12px var(--dc-font-mono);
    }
    .se-vim-cmd-prefix,
    .se-vim-badge {
      color: var(--dc-accent);
      font-weight: 700;
    }
    .se-vim-pending {
      margin-left: 6px;
      color: var(--dc-warning);
    }
    .se-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .se-status {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 2px 12px 3px;
      min-height: var(--dc-statusbar-h);
      font-size: 11px;
      color: var(--dc-text-muted);
      background: var(--ed-bg);
      white-space: nowrap;
      overflow-x: auto;
      scrollbar-width: none;
    }

    .se-status::-webkit-scrollbar {
      display: none;
    }

    .se-status-left,
    .se-status-right {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      flex-shrink: 0;
    }

    .se-status-accent {
      color: var(--dc-accent);
      font-weight: 600;
    }

    .se-status-btn {
      padding: 2px 6px;
    }

    .se-status-btn.active {
      font-weight: 600;
    }

    @media (forced-colors: active) {
      .se-shell {
        border: 1px solid CanvasText;
      }

      .se-tab.active {
        border: 1px solid CanvasText;
        border-bottom: 2px solid Highlight;
      }
    }

    @media (prefers-reduced-motion: reduce) {
      .se-tab,
      .se-tab-close {
        transition: none;
      }
    }

    .se-dirty-modal-body {
      display: flex;
      flex-direction: column;
      gap: 8px;
      font-size: var(--dc-font-size-ui);
      color: var(--dc-text);
    }
    .se-dirty-modal-desc,
    .se-dirty-modal-hint {
      margin: 0;
      line-height: 1.45;
    }
    .se-dirty-modal-hint,
    .se-dirty-modal-list {
      font-size: 11px;
      color: var(--dc-text-muted);
    }
    .se-dirty-modal-list {
      margin: 0;
      padding-left: 18px;
      max-height: 140px;
      overflow-y: auto;
      font-family: var(--dc-font-mono);
    }
    .se-dirty-modal-footer,
    .se-dirty-modal-footer-right {
      display: flex;
      align-items: center;
      gap: 8px;
    }
    .se-dirty-modal-footer {
      justify-content: space-between;
      width: 100%;
    }
    .se-dirty-btn {
      height: 28px;
      padding: 0 12px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-header);
      color: var(--dc-text);
      font: 12px var(--dc-font-ui);
      cursor: pointer;
    }
    .se-dirty-btn.primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }
    .se-dirty-btn.danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }
  `,
})
export class SuperEditorComponent {
  private readonly backend = inject(EDITOR_BACKEND_API);
  private readonly injector = inject(Injector);
  private readonly intelligence = inject(EDITOR_INTELLIGENCE_PROVIDER);
  readonly clipboard = inject(EditorClipboardService);
  private readonly contextMenu = inject(ContextMenuService);
  private readonly keyboardDispatcher = inject(KeyboardDispatcherService, { optional: true });
  private readonly destroyRef = inject(DestroyRef);

  readonly initialBuffers = input<readonly CreateBufferOptions[]>([]);
  readonly initialFilePaths = input<readonly string[]>([]);
  readonly allowEmpty = input<boolean>(false);
  readonly visibleRows = input<number>(40);
  readonly visibleCols = input<number>(160);
  readonly fontSize = model<number>(13);

  // External IDE data overlays (Git, Debugger, Test Coverage, Diagnostics, Collaboration)
  readonly gitFileStatuses = input<ReadonlyMap<string, EditorGitFileStatus>>(new Map());
  readonly gitHunks = input<readonly EditorGitHunk[]>([]);
  readonly blameAnnotations = input<readonly EditorBlameAnnotation[]>([]);
  readonly breakpoints = input<readonly EditorBreakpoint[]>([]);
  readonly inlineDebugValues = input<readonly EditorInlineDebugValue[]>([]);
  readonly activeDebugLine = input<number | null>(null);
  readonly coverageLines = input<readonly EditorCoverageLine[]>([]);
  readonly inlineDiagnostics = input<readonly EditorInlineDiagnostic[]>([]);
  readonly remotePresences = input<readonly EditorRemotePresence[]>([]);
  readonly followingUser = input<string | null>(null);
  readonly ignoredPaths = input<readonly string[]>([]);
  readonly unmodifiedPaths = input<readonly string[] | null>(null);
  readonly largeFileLineThreshold = input<number>(ELEVATED_FILE_MAX_LINES);

  // Visual & behavioral editor toggles
  readonly readOnly = model<boolean>(false);
  readonly showErrorLens = model<boolean>(true);
  readonly typewriterScroll = model<boolean>(false);
  readonly dimInactivePane = input<boolean>(false);
  readonly minimapEnabled = model<boolean>(true);
  readonly stickyScrollEnabled = model<boolean>(false);
  readonly wordWrap = model<boolean>(false);
  readonly bracketColorization = model<boolean>(true);
  readonly showInlayHints = model<boolean>(true);
  readonly showCodeLens = model<boolean>(true);
  readonly showInlineBlame = model<boolean>(true);
  readonly showWhitespace = model<boolean>(false);
  readonly showVerticalRuler = model<boolean>(true);
  readonly verticalRulerColumn = input<number>(100);
  readonly fontLigatures = model<boolean>(true);
  readonly blockCaret = model<boolean>(false);
  readonly colorCodedTabs = model<boolean>(true);
  readonly showStatusBar = input<boolean>(true);
  readonly showLineNumbers = model<boolean>(true);
  readonly caretBlinkEnabled = input<boolean>(true);
  readonly caretBlinkMs = input<number>(1050);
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
  readonly debugTest = output<{
    readonly filePath: string;
    readonly line: number;
    readonly testName: string;
  }>();
  readonly breadcrumbSelected = output<BreadcrumbSegment>();
  readonly breakpointToggled = output<number>();
  readonly stageGitHunk = output<EditorGitHunk>();
  readonly revertGitHunk = output<EditorGitHunk>();
  readonly codeLensActivated = output<EditorCodeLens>();
  readonly tabActionRequested = output<EditorTabActionEvent>();
  readonly resumeFollow = output<void>();
  readonly workspaceEditRequested = output<EditorWorkspaceEditPayload>();
  readonly documentLinkActivated = output<EditorDocumentLink>();
  readonly aiCodeActionRequested = output<{
    readonly filePath: string;
    readonly line: number;
    readonly selectedText: string;
    readonly language: LanguageId;
  }>();
  readonly compareWithClipboardRequested = output<{
    readonly title: string;
    readonly left: string;
    readonly right: string;
  }>();
  readonly newAgentTaskFromSelectionRequested = output<{
    readonly filePath: string;
    readonly line: number;
    readonly selection: string;
  }>();

  private readonly imeInput = viewChild<ElementRef<HTMLTextAreaElement>>('imeInput');
  private readonly secondaryImeInput =
    viewChild<ElementRef<HTMLTextAreaElement>>('secondaryImeInput');
  private readonly findBar = viewChild(EditorFindBarComponent);
  private readonly primaryViewport = viewChild<ElementRef<HTMLElement>>('primaryViewport');
  private readonly secondaryViewport = viewChild<ElementRef<HTMLElement>>('secondaryViewport');

  private resolveReady: () => void = () => undefined;
  /** Resolves once the initial buffers are loaded; open restored files only after it. */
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
  private caretIntelligenceTimer: ReturnType<typeof setTimeout> | null = null;
  private caretIntelligenceSeq = 0;
  private semanticRefreshSeq = 0;
  private selectionRangeHistory: {
    readonly bufferId: string;
    readonly anchor: EditorPosition;
    readonly head: EditorPosition;
  }[] = [];
  readonly hoverAnchorLeftPx = signal<number | null>(null);
  readonly hoverAnchorTopPx = signal<number | null>(null);
  readonly peekAnchorLine = signal<number | null>(null);

  // Tab management (Pinned, Preview, Reopen Closed, Reorder, Split-and-Move)
  readonly pinnedTabIds = signal<readonly string[]>([]);
  readonly previewBufferId = signal<string | null>(null);
  readonly secondaryOnlyBufferIds = signal<readonly string[]>([]);
  readonly fileTypePickerBufferId = signal<string | null>(null);
  readonly fileTypeOverrides = signal<Readonly<Record<string, LanguageId>>>({});
  readonly encodingPickerOpen = signal<boolean>(false);
  readonly ignoredInFiles = signal<Readonly<Record<string, readonly string[]>>>({});
  readonly largeFileMode = signal<boolean>(false);
  readonly largeFileProfile = computed<LargeFileProfile>(() => {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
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
      frame.totalBytes ?? buf?.totalBytes ?? this.activeBufferFullText().length,
      frame.totalLines,
      frame.maxLineCols ?? 0,
    );
    const customLineThreshold = this.largeFileLineThreshold();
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
  readonly systemScreenReaderDetected = signal<boolean>(detectSystemScreenReaderPreference());
  readonly effectiveScreenReaderMode = computed(
    () =>
      this.screenReaderMode() ||
      this.screenReaderPreference() === 'on' ||
      (this.screenReaderPreference() === 'auto' && this.systemScreenReaderDetected()),
  );
  readonly effectiveWordWrap = computed(
    () =>
      (this.wordWrap() || this.effectiveScreenReaderMode()) && !this.wordWrapDisabledByProfile(),
  );
  readonly activeTabSize = computed(() =>
    Math.max(
      1,
      Math.min(
        16,
        this.primaryFrame()?.tabSize ??
          this.primaryFrame()?.indentStyle.size ??
          this.defaultTabSize(),
      ),
    ),
  );
  readonly secondaryTabSize = computed(() =>
    Math.max(
      1,
      Math.min(
        16,
        this.secondaryFrame()?.tabSize ??
          this.secondaryFrame()?.indentStyle.size ??
          this.activeTabSize(),
      ),
    ),
  );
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
  readonly vimModeBadgeLabel = computed(() => {
    switch (this.vimStatus().mode) {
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
    this.completionOpen() && this.completionItems().length > 0
      ? `dc-comp-opt-${this.completionIndex()}`
      : null,
  );
  readonly fontMetrics = new EditorFontMetricsCache();
  private primaryTextareaState: ScreenReaderTextareaState = buildScreenReaderTextareaState(
    null,
    false,
  );
  private secondaryTextareaState: ScreenReaderTextareaState = buildScreenReaderTextareaState(
    null,
    false,
  );
  private isSyncingTextarea = false;
  private lastVimHandledKeyAt: number | null = null;
  private livePoliteTimer: ReturnType<typeof setTimeout> | null = null;
  private spellcheckTimer: ReturnType<typeof setTimeout> | null = null;
  private lastAnnouncedContextKey = '';
  private activeDiffHunkIndex = -1;
  readonly readOnlyHint = signal<string | null>(null);
  readonly pendingDirtyCloseIds = signal<readonly string[]>([]);
  readonly pendingDirtyCloseBuffers = computed<readonly BufferSummary[]>(() => {
    const ids = new Set(this.pendingDirtyCloseIds());
    if (ids.size === 0) return [];
    return this.buffers().filter((b) => ids.has(b.id));
  });
  private readonly bufferScrollPositions = new Map<
    string,
    { firstLine: number; firstCol: number }
  >();
  private readonly bufferReadOnlyOverrides = new Map<string, boolean>();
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
  private readonly closedTabStack: ClosedTabRecord[] = [];
  private readonly largeFileBannerDismissed = new Set<string>();
  private lastEffectiveWordWrap: boolean | null = null;
  private savedBeforeLargeFile: {
    readonly minimap: boolean;
    readonly wordWrap: boolean;
    readonly sticky: boolean;
    readonly inlay: boolean;
    readonly codeLens: boolean;
  } | null = null;
  private readOnlyHintTimer: ReturnType<typeof setTimeout> | null = null;
  private draggedTabId: string | null = null;

  // Folding & Full-Text Mirror (for AST/Sticky/Minimap/IntelliSense)
  readonly activeBufferFullText = signal<string>('');
  readonly collapsedFoldStarts = signal<ReadonlySet<number>>(new Set());

  // Find & Replace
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
  private lastCompositionEndAt: number | null = null;
  private lastCompositionEndPerfMs: number | null = null;
  private lastCommittedCompositionText = '';
  private lastHandledEnterAt: number | null = null;
  private lastHandledTabAt: number | null = null;
  private editChain: Promise<void> = Promise.resolve();
  private editInFlightCount = 0;
  private pendingCoalescedInput: {
    pane: EditorViewId;
    bufferId: string;
    text: string;
    resolvers: Array<() => void>;
  } | null = null;
  private pendingCoalescedScheduled = false;
  private isDrainingCoalesced = false;
  private caretNavSeq = 0;
  private derivedUnsubscribe: (() => void) | null = null;
  private derivedSubscribedBufferId: string | null = null;
  private derivedSubscribeSeq = 0;
  private metadataRefreshTimer: ReturnType<typeof setTimeout> | null = null;
  private hoverTimer: ReturnType<typeof setTimeout> | null = null;
  private dragAutoScrollTimer: ReturnType<typeof setInterval> | null = null;
  private pendingPointerMoveFrame: number | null = null;
  private latestDragPointerEvent: { event: PointerEvent; pane: EditorViewId } | null = null;

  // Overlays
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
  readonly activeSnippetChoices = computed<readonly string[]>(() => {
    const session = this.activeSnippetSession();
    if (!session) return [];
    return session.groups[session.activeGroupIdx]?.choices ?? [];
  });
  protected readonly Math = Math;
  private completionRawItems: readonly EditorCompletionItem[] = [];
  private completionIsIncomplete = false;
  private completionAnchorLine = -1;
  private completionAnchorCol = 1;
  private completionAnchorPrefixLen = 0;
  private completionQuerySeq = 0;
  private autoPopupTimer: ReturnType<typeof setTimeout> | null = null;
  private completionResolveTimer: ReturnType<typeof setTimeout> | null = null;
  readonly ghostCandidates = signal<readonly EditorInlineCompletion[]>([]);
  readonly ghostCandidateIndex = signal<number>(0);
  private readonly ghostAnchorBufferId = signal<string | null>(null);
  private readonly ghostAnchorPosition = signal<EditorPosition | null>(null);
  private readonly ghostDismissed = signal<boolean>(false);
  private ghostDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  private ghostAbortController: AbortController | null = null;
  private ghostActiveRequestId: string | null = null;
  private ghostRequestSeq = 0;
  private readonly clientFrecency = new ClientCompletionFrecencyScorer();
  readonly signatureHelp = signal<EditorSignatureHelp | null>(null);
  readonly hoverCard = signal<EditorHoverCard | null>(null);
  readonly codeActionsOpen = signal<boolean>(false);
  readonly activeCodeActions = signal<readonly EditorCodeActionItem[]>([]);
  readonly peekLocations = signal<readonly EditorPeekLocation[]>([]);
  readonly peekTitle = signal<string>('Peek Definition');
  readonly inlineRenameOpen = signal<boolean>(false);
  readonly inlineRenameDraft = signal<string>('');
  private inlineRenameOriginal = '';
  readonly activeColorPicker = signal<ActiveColorPickerRequest | null>(null);
  readonly clipboardHistoryOpen = signal<boolean>(false);
  readonly activeHunkPeek = signal<EditorGitHunk | null>(null);

  // Pointer drag selection state
  private dragMode:
    'none' | 'char' | 'word' | 'line' | 'block' | 'moveText' | 'vscroll' | 'hscroll' = 'none';
  private dragPane: EditorViewId = 'primary';
  private dragAnchor: EditorPosition | null = null;
  private dragCopyOnly = false;
  private lastClickTimeMs = 0;
  private lastClickLine = -1;
  private clickStreak = 0;

  readonly lineHeightPx = computed(() =>
    Math.max(16, Math.round(this.fontSize() * 1.65 * 10) / 10),
  );

  readonly charWidthPx = computed(() =>
    measureMonospaceCharWidth(this.measuredMonoFont(), this.fontSize()),
  );

  readonly verticalRulerLeftPx = computed(() =>
    Math.round(this.gutterWidthPx() + 12 + this.verticalRulerColumn() * this.charWidthPx()),
  );

  readonly primaryVisibleCols = computed(() => {
    const codeW = Math.max(160, this.viewportWidthPx() - this.gutterWidthPx() - 24);
    return Math.max(20, Math.floor(codeW / Math.max(4, this.charWidthPx())));
  });

  readonly secondaryVisibleCols = computed(() => {
    const codeW = Math.max(160, this.secondaryViewportWidthPx() - this.gutterWidthPx() - 24);
    return Math.max(20, Math.floor(codeW / Math.max(4, this.charWidthPx())));
  });

  readonly frameRequestCols = computed(() =>
    this.effectiveWordWrap() ? 4096 : Math.max(this.visibleCols(), this.primaryVisibleCols() + 16),
  );

  readonly minimapVisible = computed(
    () =>
      this.minimapEnabled() &&
      !this.effectiveScreenReaderMode() &&
      !this.minimapDisabledByProfile() &&
      this.viewportWidthPx() >= 380,
  );

  readonly isPeekAnchorVisible = computed(() => {
    const anchor = this.peekAnchorLine();
    if (anchor === null) return false;
    return this.primaryLines().some((l) => l.lineNumber === anchor);
  });

  private readonly primaryCaretOffset = computed(() => {
    const frame = this.primaryFrame();
    if (!frame) return { leftPx: this.gutterWidthPx() + 12, topPx: 4 };
    const lines = this.primaryLines();
    const hunkLine = this.activeHunkPeek()?.startLine ?? null;
    const peekLine = this.peekLocations().length > 0 ? this.peekAnchorLine() : null;
    const off = computePositionPixelOffset(
      frame.caret,
      lines.map((l) => ({ lineNumber: l.lineNumber, text: l.rawText })),
      frame.firstCol,
      this.effectiveWordWrap(),
      this.primaryVisibleCols(),
      this.charWidthPx(),
      this.lineHeightPx(),
      this.gutterWidthPx() + 4,
      this.activeTabSize(),
      (ln) => {
        const l = lines.find((x) => x.lineNumber === ln);
        return l && l.codeLenses.length > 0 ? 18 : 0;
      },
      (ln) => {
        let extra = 0;
        if (hunkLine === ln) extra += 86;
        if (peekLine === ln) extra += 196;
        return extra;
      },
    );
    return { leftPx: Math.round(off.leftPx), topPx: Math.round(4 + off.topPx) };
  });

  readonly imeTopPx = computed(() => this.primaryCaretOffset().topPx);
  readonly imeLeftPx = computed(() => this.primaryCaretOffset().leftPx);

  private readonly secondaryCaretOffset = computed(() => {
    const frame = this.secondaryFrame();
    if (!frame) return { leftPx: this.gutterWidthPx() + 12, topPx: 4 };
    const lines = this.secondaryLines();
    const off = computePositionPixelOffset(
      frame.caret,
      lines.map((l) => ({ lineNumber: l.lineNumber, text: l.rawText })),
      frame.firstCol,
      this.effectiveWordWrap(),
      this.secondaryVisibleCols(),
      this.charWidthPx(),
      this.lineHeightPx(),
      this.gutterWidthPx() + 4,
      this.secondaryTabSize(),
    );
    return { leftPx: Math.round(off.leftPx), topPx: Math.round(4 + off.topPx) };
  });

  readonly secondaryImeTopPx = computed(() => this.secondaryCaretOffset().topPx);
  readonly secondaryImeLeftPx = computed(() => this.secondaryCaretOffset().leftPx);

  readonly effectiveVisibleRows = computed(() =>
    Math.max(8, this.measuredRows() ?? this.visibleRows()),
  );

  readonly activeBuffer = computed(
    () => this.buffers().find((b) => b.id === this.activeBufferId()) ?? null,
  );

  readonly activeImageMetrics = signal<EditorImageMetrics | null>(null);
  readonly isImageActiveBuffer = computed(() => {
    const buf = this.activeBuffer();
    return Boolean(buf && isRasterImagePath(buf.path ?? buf.title));
  });

  readonly secondaryBuffer = computed(() => {
    const id = this.secondaryBufferId() ?? this.activeBufferId();
    return this.buffers().find((b) => b.id === id) ?? null;
  });

  readonly isImageSecondaryBuffer = computed(() => {
    const buf = this.secondaryBuffer();
    return Boolean(buf && isRasterImagePath(buf.path ?? buf.title));
  });

  readonly activeImageFormatLabel = computed(() => {
    const buf = this.activeBuffer();
    return imageFormatLabel(buf?.path ?? buf?.title, this.activeImageMetrics()?.mime ?? null);
  });

  readonly activeImageDimensionsLabel = computed(() => {
    const img = this.activeImageMetrics();
    return img?.naturalWidth && img?.naturalHeight
      ? `${img.naturalWidth} x ${img.naturalHeight} px`
      : null;
  });

  readonly activeImageByteSizeLabel = computed(() => {
    const len = this.activeImageMetrics()?.byteLen ?? null;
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

  /** Loads relative README images from disk when the backend supports it (desktop only). */
  readonly previewImageLoader: PreviewImageLoader | null = this.backend.readPreviewImage
    ? (path) => this.backend.readPreviewImage?.(path) ?? Promise.resolve(null)
    : null;

  /** Loads full image files with metadata for the dedicated image viewer. */
  readonly imageAssetLoader: ImageAssetLoader | null = this.backend.readImageAsset
    ? (path) => this.backend.readImageAsset!(path)
    : null;

  readonly markdownPreviewHtml = computed(() => {
    if (!this.isMarkdownActiveBuffer()) {
      return '';
    }
    return renderMarkdownGfm(this.activeBufferFullText()).html;
  });

  readonly fileTypePickerBuffer = computed(() => {
    const id = this.fileTypePickerBufferId();
    if (!id) return null;
    return this.buffers().find((b) => b.id === id) ?? null;
  });

  readonly activeBufferHasFileTypeOverride = computed(() => {
    const id = this.activeBufferId();
    return id !== null && this.hasFileTypeOverride(id);
  });

  readonly secondaryBufferIsMoved = computed(() => {
    const secId = this.secondaryBufferId();
    return secId !== null && this.secondaryOnlyBufferIds().includes(secId);
  });

  readonly orderedBuffers = computed(() => {
    const pinned = new Set(this.pinnedTabIds());
    const moved = this.splitEnabled() ? new Set(this.secondaryOnlyBufferIds()) : new Set<string>();
    const visible = this.buffers().filter((b) => !moved.has(b.id));
    const pool = visible.length > 0 ? visible : this.buffers();
    return [...pool.filter((b) => pinned.has(b.id)), ...pool.filter((b) => !pinned.has(b.id))];
  });

  readonly tabDisambiguators = computed(() => computeTabDisambiguators(this.orderedBuffers()));

  readonly secondaryBufferTitle = computed(() => {
    const id = this.secondaryBufferId() ?? this.activeBufferId();
    return this.buffers().find((b) => b.id === id)?.title ?? 'Split View';
  });

  readonly secondaryBufferGitStatus = computed<EditorGitFileStatus>(() => {
    const buf = this.secondaryBuffer();
    return buf ? this.tabGitStatus(buf) : 'clean';
  });

  readonly foldRanges = computed<readonly FoldRange[]>(() => {
    const fromLsp = this.lspFoldRanges();
    if (fromLsp.length > 0) return fromLsp;
    const fromBackend = this.backendFoldRanges();
    if (fromBackend.length > 0) return fromBackend;
    const frame = this.primaryFrame();
    const text = this.activeBufferFullText();
    if (!frame || !text) return [];
    return computeFoldRangesClient(text, frame.language);
  });

  readonly activeStickyLines = computed<readonly StickyLine[]>(() => {
    const frame = this.primaryFrame();
    const text = this.activeBufferFullText();
    if (!frame || !text || this.primaryFirstLine() <= 1 || this.fullTextSyncDisabledByProfile()) {
      return [];
    }
    return computeStickyLinesClient(text, frame.language, this.primaryFirstLine(), 4);
  });

  readonly activeInlayHints = computed<readonly EditorInlayHint[]>(() => {
    const frame = this.primaryFrame();
    if (!frame || !this.showInlayHints() || this.fullTextSyncDisabledByProfile()) {
      return [];
    }
    const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;
    const text = this.activeBufferFullText();
    if (text) {
      return this.intelligence.provideInlayHints(text, frame.language, filePath);
    }
    if (frame.firstCol !== 0 || frame.lines.length === 0) {
      return [];
    }
    const viewportText = frame.lines.map((l) => l.text).join('\n');
    const rawHints = this.intelligence.provideInlayHints(viewportText, frame.language, filePath);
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
    const frame = this.primaryFrame();
    if (!frame || !this.showCodeLens() || this.fullTextSyncDisabledByProfile()) {
      return [];
    }
    const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;
    const text = this.activeBufferFullText();
    if (text) {
      return this.intelligence.provideCodeLenses(text, frame.language, filePath);
    }
    if (frame.firstCol !== 0 || frame.lines.length === 0) {
      return [];
    }
    const viewportText = frame.lines.map((l) => l.text).join('\n');
    const rawLenses = this.intelligence.provideCodeLenses(viewportText, frame.language, filePath);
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
      !this.inlineCompletionEnabled() ||
      this.effectiveScreenReaderMode() ||
      this.largeFileMode() ||
      !this.editorFocused() ||
      this.readOnly() ||
      this.completionOpen() ||
      this.activeSnippetSession() !== null ||
      this.ghostDismissed()
    ) {
      return null;
    }
    const frame = this.primaryFrame();
    const bufId = this.activeBufferId();
    if (!frame || !bufId) {
      return null;
    }
    const asyncCandidates = this.ghostCandidates();
    const anchorBuf = this.ghostAnchorBufferId();
    const anchorPos = this.ghostAnchorPosition();
    if (
      asyncCandidates.length > 0 &&
      anchorBuf === bufId &&
      anchorPos?.line === frame.caret.line &&
      anchorPos?.column === frame.caret.column
    ) {
      const idx =
        ((this.ghostCandidateIndex() % asyncCandidates.length) + asyncCandidates.length) %
        asyncCandidates.length;
      return asyncCandidates[idx] ?? asyncCandidates[0] ?? null;
    }
    if (!this.intelligence.provideInlineCompletionsAsync) {
      const text = this.activeBufferFullText();
      if (!text) return null;
      const syncGhost = this.intelligence.provideGhostCompletion(text, frame.language, frame.caret);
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
    const candidates = this.ghostCandidates();
    if (candidates.length > 1) {
      const activeIdx =
        (((this.ghostCandidateIndex() % candidates.length) + candidates.length) %
          candidates.length) +
        1;
      return `Tab · Alt+→ word · Esc · ${activeIdx}/${candidates.length} (Alt+])`;
    }
    return 'Tab · Alt+→ word · Esc';
  });

  // --- Next-Edit Prediction state (Prompt 017 B) ---
  private readonly bufferVersions = new Map<string, number>();
  readonly nextEditProposal = signal<EditorNextEditProposal | null>(null);
  readonly nextEditJumped = signal<boolean>(false);
  private nextEditDebounceTimer: ReturnType<typeof setTimeout> | null = null;
  private nextEditAbortController: AbortController | null = null;
  private nextEditRequestSeq = 0;

  readonly nextEditSuppressed = computed<boolean>(() =>
    isNextEditSuppressed({
      isComposing: this.isComposing(),
      hasActiveSnippet: this.activeSnippetSession() !== null,
      completionPopupOpen: this.completionOpen(),
      readOnly: this.readOnly(),
      largeFileMode: this.largeFileMode(),
      inlineEditOpen: this.inlineEditAnchor() !== null,
    }),
  );

  readonly activeNextEditProposal = computed<EditorNextEditProposal | null>(() => {
    if (this.nextEditSuppressed()) {
      return null;
    }
    const prop = this.nextEditProposal();
    const bufId = this.activeBufferId();
    if (!prop || !bufId) {
      return null;
    }
    const ver = this.getBufferVersion(bufId);
    return isNextEditProposalFresh(prop, bufId, ver) ? prop : null;
  });

  readonly crossFileNextEditProposal = computed<EditorNextEditProposal | null>(() => {
    const prop = this.activeNextEditProposal();
    const bufId = this.activeBufferId();
    if (!prop || !bufId || prop.targetBufferId === bufId) {
      return null;
    }
    return prop;
  });

  readonly nextEditHintLabel = computed<string>(() => {
    const prop = this.activeNextEditProposal();
    const frame = this.primaryFrame();
    const bufId = this.activeBufferId();
    if (!prop || !frame || !bufId) {
      return '';
    }
    const action = resolveNextEditTabAction(prop, bufId, frame.caret, this.nextEditJumped());
    if (action === 'apply') {
      return 'Tab: Apply · Esc';
    }
    if (action === 'jump-cross-file') {
      return `Tab: Jump to ${prop.targetFilePath} · Esc`;
    }
    return `Tab: Jump L${prop.startLine} · Esc`;
  });

  // --- Streamed Inline-Edit state (Prompt 017 C, Rope-anchored, zero indexOf) ---
  private readonly inlineEditZoneRef = viewChild<EditorInlineEditZoneComponent>('inlineEditZone');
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
  private inlineEditCaretAnchor: InlineEditAnchor | null = null;

  readonly primaryTagTreeDepthMap = computed<ReadonlyMap<number, number>>(() => {
    const map = new Map<number, number>();
    if (!this.tagTreeHighlighting() || this.largeFileMode()) {
      return map;
    }
    const frame = this.primaryFrame();
    if (!frame || (frame.language !== 'html' && frame.language !== 'xml')) {
      return map;
    }
    const maxLevels = Math.max(1, Math.min(6, Math.round(this.tagTreeLevels())));
    const spans = analyzeHtmlTagTree(this.activeBufferFullText(), maxLevels);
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
    const frame = this.primaryFrame();
    if (!buf || !frame) {
      return 'Editor empty';
    }
    const lineDiag = this.inlineDiagnostics().find((d) => d.lineNumber === frame.caret.line);
    const diagText = lineDiag ? ` - ${lineDiag.severity}: ${lineDiag.message}` : '';
    return `${buf.title}, line ${frame.caret.line}, column ${frame.caret.column}${diagText}`;
  });

  tagDepthForLine(lineNumber: number): number | null {
    return this.primaryTagTreeDepthMap().get(lineNumber) ?? null;
  }

  readonly primaryLines = computed(() => {
    this.fontMetrics.configure(this.measuredMonoFont(), this.fontSize(), this.charWidthPx());
    return buildRenderedLines(this.primaryFrame(), {
      lineNumberMode: this.lineNumberMode(),
      bracketColorization: this.bracketColorization() && !this.bracketsDisabledByProfile(),
      bracketSpans: this.primaryBracketSpans(),
      matchingBracket: this.bracketsDisabledByProfile() ? null : this.primaryMatchingBracket(),
      foldRanges: this.foldingDisabledByProfile() ? [] : this.foldRanges(),
      collapsedStarts: this.collapsedFoldStarts(),
      gitHunks: this.gitHunks(),
      breakpoints: this.breakpoints(),
      coverageLines: this.coverageLines(),
      blameAnnotations: this.blameAnnotations(),
      inlineDebugValues: this.inlineDebugValues(),
      inlineDiagnostics: this.inlineDiagnostics(),
      remotePresences: this.remotePresences(),
      documentHighlights: this.lspDisabledByProfile() ? [] : this.documentHighlights(),
      linkedEditingRanges: this.lspDisabledByProfile() ? [] : this.linkedEditingRanges(),
      documentLinks: this.lspDisabledByProfile() ? [] : this.documentLinks(),
      activeDebugLine: this.activeDebugLine(),
      codeLenses: this.activeCodeLenses(),
      inlayHints: this.activeInlayHints(),
      showInlayHints: this.showInlayHints() && !this.fullTextSyncDisabledByProfile(),
      showCodeLens: this.showCodeLens() && !this.fullTextSyncDisabledByProfile(),
      showInlineBlame: this.showInlineBlame(),
      showWhitespace: this.showWhitespace(),
      wordWrap: this.effectiveWordWrap(),
      wrapCols: this.primaryVisibleCols(),
      charWidthPx: this.charWidthPx(),
      lineHeightPx: this.lineHeightPx(),
      fontMetrics: this.fontMetrics,
      spellIssues: this.spellcheckEnabled() ? this.activeSpellIssues() : [],
    });
  });

  readonly secondaryLines = computed(() => {
    this.fontMetrics.configure(this.measuredMonoFont(), this.fontSize(), this.charWidthPx());
    return buildRenderedLines(this.secondaryFrame(), {
      lineNumberMode: this.lineNumberMode(),
      bracketColorization: this.bracketColorization() && !this.bracketsDisabledByProfile(),
      bracketSpans: this.secondaryBracketSpans(),
      matchingBracket: this.bracketsDisabledByProfile() ? null : this.secondaryMatchingBracket(),
      foldRanges: [],
      collapsedStarts: new Set(),
      gitHunks: [],
      breakpoints: [],
      coverageLines: [],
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
      showWhitespace: this.showWhitespace(),
      wordWrap: this.effectiveWordWrap(),
      wrapCols: this.secondaryVisibleCols(),
      charWidthPx: this.charWidthPx(),
      lineHeightPx: this.lineHeightPx(),
      fontMetrics: this.fontMetrics,
    });
  });

  readonly minimapSampleLines = computed(() => {
    const sliced = this.minimapLinesState();
    if (sliced.length > 0) return sliced;
    const text = this.activeBufferFullText();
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
    return (this.primaryFrame()?.lines ?? []).map((l) => l.text);
  });

  readonly overviewStripes = computed<readonly ScrollbarStripe[]>(() => {
    const frame = this.primaryFrame();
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
    for (const h of this.gitHunks()) {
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
    const frame = this.primaryFrame();
    const total = Math.max(1, frame?.totalVisibleLines ?? frame?.totalLines ?? 1);
    const heightPct = this.vScrollHeightPct();
    return Math.min(
      Math.max(0, 100 - heightPct),
      Math.max(0, ((this.primaryFirstLine() - 1) / total) * 100),
    );
  });

  readonly vScrollHeightPct = computed(() => {
    const frame = this.primaryFrame();
    const total = Math.max(1, frame?.totalVisibleLines ?? frame?.totalLines ?? 1);
    return Math.min(100, Math.max(8, (this.effectiveVisibleRows() / total) * 100));
  });

  readonly secondaryVScrollTopPct = computed(() => {
    const total = Math.max(1, this.secondaryFrame()?.totalLines ?? 1);
    const heightPct = this.secondaryVScrollHeightPct();
    return Math.min(
      Math.max(0, 100 - heightPct),
      Math.max(0, ((this.secondaryFirstLine() - 1) / total) * 100),
    );
  });

  readonly secondaryVScrollHeightPct = computed(() => {
    const total = Math.max(1, this.secondaryFrame()?.totalLines ?? 1);
    return Math.min(100, Math.max(8, (this.effectiveVisibleRows() / total) * 100));
  });

  readonly primaryMaxFirstCol = computed(() => {
    if (this.effectiveWordWrap()) return 0;
    const frame = this.primaryFrame();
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
      Math.max(0, (this.primaryFirstCol() / maxFirst) * (100 - widthPct)),
    );
  });

  readonly secondaryMaxFirstCol = computed(() => {
    if (this.effectiveWordWrap()) return 0;
    const frame = this.secondaryFrame();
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
      Math.max(0, (this.secondaryFirstCol() / maxFirst) * (100 - widthPct)),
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
    const frame = this.primaryFrame();
    if (!frame) return 'Ln 1, Col 1';
    const lineObj = frame.lines.find((l) => l.lineNumber === frame.caret.line);
    const tabSize = this.activeTabSize();
    if (lineObj && lineObj.text.includes('\t')) {
      const col0 = Math.max(0, frame.caret.column - 1 - frame.firstCol);
      const visCol =
        Math.round(charColToVisualColMeasured(lineObj.text, col0, tabSize, this.fontMetrics)) +
        frame.firstCol +
        1;
      if (visCol !== frame.caret.column) {
        return `Ln ${frame.caret.line}, Col ${visCol}`;
      }
    }
    return `Ln ${frame.caret.line}, Col ${frame.caret.column}`;
  });

  readonly selectionLabel = computed<string | null>(() => {
    const frame = this.primaryFrame();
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

  readonly languageLabel = computed(() => this.primaryFrame()?.language ?? 'plainText');
  readonly encodingLabel = computed(() => ENCODING_LABELS[this.primaryFrame()?.encoding ?? 'utf8']);
  readonly lineEndingLabel = computed(
    () => LINE_ENDING_LABELS[this.primaryFrame()?.lineEnding ?? 'lf'],
  );
  readonly indentLabel = computed(() => {
    const indent = this.primaryFrame()?.indentStyle ?? { useTabs: false, size: 2 };
    const tabSize = this.activeTabSize();
    if (indent.useTabs) {
      return `Tab Size: ${tabSize}`;
    }
    return tabSize !== indent.size
      ? `Spaces: ${indent.size} (Tab ${tabSize})`
      : `Spaces: ${tabSize}`;
  });

  readonly matchSummary = computed(() => {
    const query = this.searchQuery();
    if (!query) return '';
    const total = this.searchMatches().length;
    if (total === 0) return '0 matches';
    return `${this.activeMatchIndex() + 1} / ${total}`;
  });

  readonly hasUnsavedChanges = computed(() => this.buffers().some((b) => b.dirty));

  private initialized = false;
  private defaultWelcomeOnly = false;
  private readonly openedInitialPaths = new Set<string>();
  private destroyed = false;

  constructor() {
    effect(() => {
      const seeds = this.initialBuffers();
      const filePaths = this.initialFilePaths();
      if (!this.initialized) {
        this.initialized = true;
        void this.bootstrapBuffers(seeds, filePaths).finally(() => this.resolveReady());
        return;
      }
      const pendingPaths = filePaths.filter((p) => p.trim() && !this.openedInitialPaths.has(p));
      if (pendingPaths.length > 0) {
        void this.openDeferredInitialPaths(pendingPaths);
      }
    });
    effect(() => {
      const frame = this.primaryFrame();
      const bufId = this.activeBufferId();
      if (frame && bufId && frame.documentRevision !== undefined) {
        this.syncBufferRevisionFromFrame(bufId, frame);
      }
      if (frame) {
        this.syncTextareaFromFrame('primary', frame);
        if (frame.vimState) {
          this.vimStatus.set(frame.vimState);
          this.vimStatusChange.emit(frame.vimState);
        }
      }
      this.activeFrameChange.emit(frame);
    });
    effect(() => {
      const secFrame = this.secondaryFrame();
      const secId = this.secondaryBufferId();
      if (secFrame && secId && secFrame.documentRevision !== undefined) {
        this.syncBufferRevisionFromFrame(secId, secFrame);
      }
      if (secFrame) {
        this.syncTextareaFromFrame('secondary', secFrame);
      }
    });
    effect(() => {
      // Re-sync hidden textarea window size when screen-reader mode toggles (±3 vs ±25 lines).
      const sr = this.effectiveScreenReaderMode();
      const frame = untracked(() => this.primaryFrame());
      if (frame) {
        this.syncTextareaFromFrame('primary', frame, sr);
      }
    });
    let lastDefaultTabConfig: string | null = null;
    effect(() => {
      // Sync global defaultTabSize / insertSpaces changes from Settings onto the active buffer.
      const tabSize = this.defaultTabSize();
      const spaces = this.insertSpaces();
      const key = `${tabSize}:${spaces}`;
      if (lastDefaultTabConfig === null) {
        lastDefaultTabConfig = key;
        return;
      }
      if (key === lastDefaultTabConfig) {
        return;
      }
      lastDefaultTabConfig = key;
      untracked(() => {
        void this.setActiveTabSize(tabSize, !spaces);
      });
    });
    effect(() => {
      // Sync Vim enabled flag onto active backend buffer.
      const enabled = this.vimEnabled();
      const id = this.activeBufferId();
      if (!id || !this.backend.setVimEnabled) {
        const next: VimStatusDto = {
          ...untracked(() => this.vimStatus()),
          enabled,
          mode: 'normal',
          pendingKeys: '',
          commandPrefix: '',
          commandLine: '',
        };
        this.vimStatus.set(next);
        this.vimStatusChange.emit(next);
        return;
      }
      void this.enqueueEdit(async () => {
        const f = await this.backend.setVimEnabled!(id, enabled);
        if (this.activeBufferId() !== id) {
          return;
        }
        this.setFrameForPane('primary', f);
        const status = f.vimState ?? {
          enabled,
          mode: 'normal',
          pendingKeys: '',
          commandPrefix: '',
          commandLine: '',
        };
        this.vimStatus.set(status);
        this.vimStatusChange.emit(status);
      }).catch(() => undefined);
    });
    effect(() => {
      // Structured, debounced aria-live announcements on caret line context changes.
      const frame = this.primaryFrame();
      if (!frame) return;
      const lineNum = frame.caret.line;
      const lineObj = frame.lines.find((l) => l.lineNumber === lineNum);
      const diag = this.inlineDiagnostics().find((d) => d.lineNumber === lineNum) ?? null;
      const safety = (frame.textSafetyFindings ?? []).filter((f) => f.lineNumber === lineNum);
      const fold = this.foldRanges().find((f) => f.startLine === lineNum) ?? null;
      const foldState = fold
        ? this.collapsedFoldStarts().has(lineNum)
          ? ('collapsed' as const)
          : ('expanded' as const)
        : null;
      const bp = this.breakpoints().find((b) => b.lineNumber === lineNum) ?? null;
      const hunk =
        this.gitHunks().find((h) => lineNum >= h.startLine && lineNum <= h.endLine) ?? null;
      const hasInline = Boolean(this.activeGhostText());
      const hasNextEdit = Boolean(this.activeNextEditProposal());

      const contextKey = [
        lineNum,
        diag ? `${diag.severity}:${diag.message}` : '',
        safety.map((s) => s.codePoint).join(','),
        foldState ?? '',
        bp ? `${bp.lineNumber}:${bp.condition ?? ''}:${bp.logMessage ?? ''}` : '',
        hunk ? `${hunk.kind}:${hunk.startLine}-${hunk.endLine}` : '',
        hasInline ? 'ghost' : '',
        hasNextEdit ? 'nextEdit' : '',
      ].join('|');

      if (contextKey === this.lastAnnouncedContextKey) {
        return;
      }
      this.lastAnnouncedContextKey = contextKey;

      const msg = buildLineContextAnnouncement({
        lineNumber: lineNum,
        column: frame.caret.column,
        lineText: lineObj?.text ?? '',
        includeLineText: false,
        diagnostic: diag,
        safetyFindings: safety,
        foldState,
        foldedLineCount: fold ? Math.max(0, fold.endLine - fold.startLine) : 0,
        breakpoint: bp,
        gitHunk: hunk,
        hasInlineSuggestion: hasInline,
        hasNextEdit,
      });
      if (msg) {
        this.announcePolite(msg, 120);
      }
    });
    effect(() => {
      // Announce active completion entry when completion popup is open.
      if (!this.completionOpen()) return;
      const items = this.completionItems();
      const idx = this.completionIndex();
      const msg = buildCompletionAnnouncement(items, idx);
      if (msg) {
        this.announcePolite(msg, 40);
      }
    });
    effect((onCleanup) => {
      // Optional debounced spellchecking (0 IPCs when disabled!).
      const enabled = this.spellcheckEnabled();
      const id = this.activeBufferId();
      const frame = this.primaryFrame();
      if (!enabled || !id || !frame || !this.backend.checkSpelling || this.lspDisabledByProfile()) {
        this.activeSpellIssues.set([]);
        return;
      }
      const firstLine = frame.firstLine;
      const lastLine =
        frame.lines.length > 0
          ? (frame.lines[frame.lines.length - 1]?.lineNumber ?? firstLine)
          : firstLine;
      const rev = frame.documentRevision ?? 0;
      void rev;
      if (this.spellcheckTimer) clearTimeout(this.spellcheckTimer);
      this.spellcheckTimer = setTimeout(() => {
        void this.backend
          .checkSpelling?.(id, firstLine, lastLine)
          .then((issues) => {
            if (this.activeBufferId() === id && this.spellcheckEnabled()) {
              this.activeSpellIssues.set(issues);
            }
          })
          .catch(() => undefined);
      }, 320);
      onCleanup(() => {
        if (this.spellcheckTimer) {
          clearTimeout(this.spellcheckTimer);
          this.spellcheckTimer = null;
        }
      });
    });
    effect(() => {
      if (!this.isImageActiveBuffer()) {
        this.activeImageMetrics.set(null);
        this.activeImageMetricsChange.emit(null);
      }
    });
    effect(() => {
      // Reset follow-paused banner whenever a new participant is followed
      this.followingUser();
      this.followPaused.set(false);
    });
    effect(() => {
      const id = this.activeBufferId();
      const frame = this.primaryFrame();
      const profile = this.largeFileProfile();
      if (!id || !frame) {
        this.largeFileMode.set(false);
        return;
      }
      if (profile.active && !this.largeFileBannerDismissed.has(id)) {
        if (!this.largeFileMode()) {
          this.savedBeforeLargeFile = {
            minimap: this.minimapEnabled(),
            wordWrap: this.wordWrap(),
            sticky: this.stickyScrollEnabled(),
            inlay: this.showInlayHints(),
            codeLens: this.showCodeLens(),
          };
          this.largeFileMode.set(true);
        }
      } else if (!profile.active && this.largeFileMode()) {
        this.largeFileMode.set(false);
      }
    });
    effect((onCleanup) => {
      const vp = this.primaryViewport()?.nativeElement;
      if (!vp) return;
      const syncMetrics = (): void => {
        const rect = vp.getBoundingClientRect();
        if (rect.height > 60) {
          this.viewportHeightPx.set(Math.round(rect.height));
          const linePx = this.lineHeightPx();
          this.measuredRows.set(Math.max(12, Math.ceil(rect.height / linePx) + 2));
        }
        if (rect.width > 80) {
          this.viewportWidthPx.set(Math.round(rect.width));
        }
        const gutter = vp.querySelector<HTMLElement>('.se-gutter');
        if (gutter) {
          const gw = Math.round(gutter.getBoundingClientRect().width);
          if (gw > 30) this.gutterWidthPx.set(gw);
        }
        if (typeof getComputedStyle === 'function') {
          const fontFamily = getComputedStyle(vp).fontFamily?.trim();
          if (fontFamily && fontFamily !== this.measuredMonoFont()) {
            this.measuredMonoFont.set(fontFamily);
          }
        }
      };
      syncMetrics();
      if (typeof ResizeObserver === 'undefined') return;
      const obs = new ResizeObserver(() => syncMetrics());
      obs.observe(vp);
      onCleanup(() => obs.disconnect());
    });
    effect((onCleanup) => {
      const svp = this.secondaryViewport()?.nativeElement;
      if (!svp || typeof ResizeObserver === 'undefined') return;
      const obs = new ResizeObserver((entries) => {
        const width = entries[0]?.contentRect.width ?? 0;
        if (width > 80) this.secondaryViewportWidthPx.set(Math.round(width));
      });
      obs.observe(svp);
      onCleanup(() => obs.disconnect());
    });
    effect(() => {
      // Switching effective Word Wrap resets horizontal offset to 0 and refreshes frame with full line slices.
      const wrapped = this.effectiveWordWrap();
      if (this.lastEffectiveWordWrap === null) {
        this.lastEffectiveWordWrap = wrapped;
        return;
      }
      if (wrapped === this.lastEffectiveWordWrap) {
        return;
      }
      this.lastEffectiveWordWrap = wrapped;
      untracked(() => {
        if (wrapped) {
          if (this.primaryFirstCol() !== 0) this.primaryFirstCol.set(0);
          if (this.secondaryFirstCol() !== 0) this.secondaryFirstCol.set(0);
        }
        if (this.activeBufferId()) {
          void this.refreshPrimaryFrame();
        }
        if (this.splitEnabled() && (this.secondaryBufferId() ?? this.activeBufferId())) {
          void this.refreshSecondaryFrame();
        }
      });
    });
    effect(() => {
      this.completionDocsVisible.set(this.showDocumentationPopup());
    });
    effect(() => {
      const open = this.completionOpen();
      const idx = this.completionIndex();
      if (!open) {
        if (this.completionResolveTimer !== null) {
          clearTimeout(this.completionResolveTimer);
          this.completionResolveTimer = null;
        }
        return;
      }
      this.scheduleCompletionItemResolve(idx);
    });
    effect(() => {
      const buf = this.activeBuffer();
      const frame = this.primaryFrame();
      if (!buf?.path || !frame || this.lspDisabledByProfile()) {
        this.documentHighlights.set([]);
        this.linkedEditingRanges.set([]);
        return;
      }
      this.scheduleCaretIntelligenceRefresh(buf.path, frame.caret);
    });
    this.destroyRef.onDestroy(() => {
      this.destroyed = true;
      this.detachDerivedSubscription();
      this.dragMode = 'none';
      this.stopDragAutoScroll();
      if (this.caretIntelligenceTimer !== null) {
        clearTimeout(this.caretIntelligenceTimer);
        this.caretIntelligenceTimer = null;
      }
      if (this.readOnlyHintTimer !== null) {
        clearTimeout(this.readOnlyHintTimer);
        this.readOnlyHintTimer = null;
      }
      if (this.metadataRefreshTimer !== null) {
        clearTimeout(this.metadataRefreshTimer);
        this.metadataRefreshTimer = null;
      }
      if (this.hoverTimer !== null) {
        clearTimeout(this.hoverTimer);
        this.hoverTimer = null;
      }
      if (this.autoPopupTimer !== null) {
        clearTimeout(this.autoPopupTimer);
        this.autoPopupTimer = null;
      }
      if (this.completionResolveTimer !== null) {
        clearTimeout(this.completionResolveTimer);
        this.completionResolveTimer = null;
      }
      this.cancelPendingInlineCompletion();
      if (this.pendingPointerMoveFrame !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(this.pendingPointerMoveFrame);
        this.pendingPointerMoveFrame = null;
      }
    });
  }

  tabAccent(path: string | null): string | null {
    return tabScopeColorToken(path);
  }

  tabGitStatus(tab: BufferSummary): EditorGitFileStatus {
    const rawPath = tab.path;
    if (!rawPath) {
      return 'clean';
    }
    const gitMap = this.gitFileStatuses();
    if (gitMap.size === 0) {
      return 'clean';
    }
    const norm = rawPath.replace(/\\/g, '/').replace(/\/+$/, '');
    const direct = gitMap.get(rawPath) ?? gitMap.get(norm);
    if (direct) {
      return direct;
    }
    for (const [key, status] of gitMap) {
      if (status !== 'untracked') {
        continue;
      }
      const prefix = key.endsWith('/') ? key : `${key}/`;
      if (norm.startsWith(prefix)) {
        return 'untracked';
      }
    }
    return 'clean';
  }

  tabGitStatusLabel(status: EditorGitFileStatus): string {
    switch (status) {
      case 'modified':
        return 'Modified in Git';
      case 'added':
        return 'Added in Git';
      case 'untracked':
        return 'Unversioned in Git';
      case 'conflict':
        return 'Git merge conflict';
      case 'deleted':
        return 'Deleted in Git';
      case 'ignored':
        return 'Ignored by Git';
      case 'renamed':
        return 'Renamed in Git';
      default:
        return '';
    }
  }

  tabTooltip(tab: BufferSummary, status: EditorGitFileStatus): string {
    const base = tab.path ?? tab.title;
    if (status === 'clean') {
      return base;
    }
    return `${base} (${this.tabGitStatusLabel(status)})`;
  }

  isTabPinned(bufferId: string): boolean {
    return this.pinnedTabIds().includes(bufferId);
  }

  pinTab(bufferId: string): void {
    this.pinnedTabIds.update((prev) =>
      prev.includes(bufferId) ? prev.filter((id) => id !== bufferId) : [...prev, bufferId],
    );
    if (this.previewBufferId() === bufferId) {
      this.previewBufferId.set(null);
    }
  }

  promotePreviewTab(bufferId: string): void {
    if (this.previewBufferId() === bufferId) {
      this.previewBufferId.set(null);
    }
  }

  async openPreviewFile(path: string, initialText = ''): Promise<BufferSummary> {
    const prevPreview = this.previewBufferId();
    const existing = this.buffers().find((b) => b.path === path);
    if (existing) {
      await this.selectBuffer(existing.id);
      return existing;
    }
    if (prevPreview && !this.isTabPinned(prevPreview)) {
      const prevBuf = this.buffers().find((b) => b.id === prevPreview);
      if (prevBuf && !prevBuf.dirty) {
        await this.backend.closeBuffer(prevPreview);
      }
    }
    const summary = await this.openBackendBuffer(path, initialText);
    this.previewBufferId.set(summary.id);
    await this.refreshBufferList();
    await this.selectBuffer(summary.id);
    return summary;
  }

  onActiveImageMetricsChange(metrics: EditorImageMetrics): void {
    if (!this.isImageActiveBuffer()) {
      return;
    }
    this.activeImageMetrics.set(metrics);
    this.activeImageMetricsChange.emit(metrics);
  }

  async reopenClosedTab(): Promise<void> {
    const rec = this.closedTabStack.pop();
    if (!rec) return;
    const summary =
      rec.path && isRasterImagePath(rec.path)
        ? await this.openBackendBuffer(rec.path, undefined, false)
        : await this.backend.createBuffer({
            title: rec.title,
            path: rec.path,
            text: rec.text,
            language: rec.language,
          });
    await this.refreshBufferList();
    await this.selectBuffer(summary.id);
  }

  private openBackendBuffer(
    path: string,
    initialText?: string,
    includeInitialText = true,
  ): Promise<BufferSummary> {
    if (!this.detectEditorConfig()) {
      return this.backend.openBuffer(path, initialText, false);
    }
    return includeInitialText
      ? this.backend.openBuffer(path, initialText)
      : this.backend.openBuffer(path);
  }

  async openBuffer(path: string, initialText = ''): Promise<void> {
    const summary = await this.openBackendBuffer(path, initialText);
    await this.refreshBufferList();
    await this.selectBuffer(summary.id);
  }

  async openFileAt(
    path: string,
    line = 1,
    column = 1,
    initialText?: string,
  ): Promise<BufferSummary> {
    const norm = path.replace(/\\/g, '/');
    const existing = this.buffers().find(
      (b) => (b.path ?? '').replace(/\\/g, '/') === norm || b.id === path,
    );
    let targetId: string;
    if (existing) {
      targetId = existing.id;
      await this.selectBuffer(targetId);
    } else {
      const summary = await this.openBackendBuffer(path, initialText);
      await this.refreshBufferList();
      targetId = summary.id;
      await this.selectBuffer(targetId);
    }
    if (line > 1 || column > 1) {
      await this.goToPosition(line, column);
    } else {
      queueMicrotask(() => this.focusImeInput());
    }
    return this.buffers().find((b) => b.id === targetId) ?? this.buffers()[0];
  }

  async goToPosition(line: number, column = 1): Promise<void> {
    const id = this.activeBufferId();
    if (!id) return;
    const targetLine = Math.max(1, Math.trunc(line));
    const targetCol = Math.max(1, Math.trunc(column));
    const visible = this.effectiveVisibleRows();
    const offset = this.typewriterScroll() ? Math.floor(visible / 2) : Math.floor(visible / 3);
    const firstLine = Math.max(1, targetLine - offset);
    this.primaryFirstLine.set(firstLine);
    await this.backend.setCaret(id, { line: targetLine, column: targetCol });
    await this.refreshPrimaryFrame();
    queueMicrotask(() => this.focusImeInput());
  }

  async scrollPrimaryToLine(line: number): Promise<void> {
    const total = this.primaryFrame()?.totalLines ?? 1;
    const next = Math.max(1, Math.min(total, Math.trunc(line)));
    if (next === this.primaryFirstLine()) return;
    this.primaryFirstLine.set(next);
    await this.refreshPrimaryFrame();
  }

  async openSplit(direction: 'horizontal' | 'vertical'): Promise<void> {
    this.splitDirection.set(direction);
    if (!this.splitEnabled()) {
      await this.toggleSplitView();
    }
  }

  async openFileInRightSplit(path: string, initialText?: string): Promise<BufferSummary> {
    const norm = path.replace(/\\/g, '/');
    const existing = this.buffers().find(
      (b) => (b.path ?? '').replace(/\\/g, '/') === norm || b.id === path,
    );
    let targetId: string;
    if (existing) {
      targetId = existing.id;
    } else {
      const summary = await this.openBackendBuffer(path, initialText);
      await this.refreshBufferList();
      targetId = summary.id;
    }
    if (!this.activeBufferId()) {
      await this.selectBuffer(targetId);
    }
    this.splitDirection.set('horizontal');
    this.splitEnabled.set(true);
    this.secondaryBufferId.set(targetId);
    await this.refreshSecondaryFrame();
    return this.buffers().find((b) => b.id === targetId) ?? this.buffers()[0];
  }

  async saveAllBuffers(): Promise<number> {
    const dirtyBuffers = this.buffers().filter((b) => b.dirty && !b.readOnly && !b.truncated);
    for (const buf of dirtyBuffers) {
      const saved = await this.backend.saveBuffer(buf.id);
      this.bufferSaved.emit(saved);
    }
    await this.refreshBufferList();
    await this.refreshPrimaryFrame();
    return dirtyBuffers.length;
  }

  async getActiveBufferText(): Promise<string> {
    const id = this.activeBufferId();
    if (!id) return '';
    return this.backend.getBufferText(id);
  }

  async createUntitledBuffer(): Promise<void> {
    const count = this.buffers().length + 1;
    const summary = await this.backend.createBuffer({
      title: `untitled-${count}.ts`,
      text: '',
      language: 'typeScript',
    });
    await this.refreshBufferList();
    await this.selectBuffer(summary.id);
    queueMicrotask(() => this.focusImeInput());
  }

  async onTabSelect(bufferId: string): Promise<void> {
    await this.selectBuffer(bufferId);
    queueMicrotask(() => this.focusImeInput());
  }

  async selectBuffer(bufferId: string): Promise<void> {
    if (this.pendingCoalescedInput !== null) {
      await this.flushCoalescedInputNow();
    }
    const prevId = this.activeBufferId();
    if (prevId && prevId !== bufferId) {
      this.bufferScrollPositions.set(prevId, {
        firstLine: this.primaryFirstLine(),
        firstCol: this.primaryFirstCol(),
      });
      const prevBuf = this.buffers().find((b) => b.id === prevId);
      const naturalPrevReadOnly = Boolean(prevBuf?.truncated || prevBuf?.readOnly);
      if (this.readOnly() !== naturalPrevReadOnly) {
        this.bufferReadOnlyOverrides.set(prevId, this.readOnly());
      }
    }
    this.detachDerivedSubscription();
    this.cancelAutoPopupTimer();
    this.cancelPendingInlineCompletion();
    this.clearNextEditProposal();
    if (this.caretIntelligenceTimer !== null) {
      clearTimeout(this.caretIntelligenceTimer);
      this.caretIntelligenceTimer = null;
    }
    this.activeBufferId.set(bufferId);
    this.activeBufferFullText.set('');
    const savedScroll = this.bufferScrollPositions.get(bufferId);
    this.primaryFirstLine.set(savedScroll?.firstLine ?? 1);
    this.primaryFirstCol.set(savedScroll?.firstCol ?? 0);
    this.collapsedFoldStarts.set(new Set());
    this.backendFoldRanges.set([]);
    this.lspFoldRanges.set([]);
    this.documentHighlights.set([]);
    this.linkedEditingRanges.set([]);
    this.documentLinks.set([]);
    this.selectionRangeHistory = [];
    this.primaryBracketSpans.set([]);
    this.primaryMatchingBracket.set(null);
    this.secondaryMatchingBracket.set(null);
    this.minimapLinesState.set([]);
    this.activeHunkPeek.set(null);
    this.peekLocations.set([]);
    this.peekAnchorLine.set(null);
    this.completionOpen.set(false);
    this.dismissSnippetSession();
    this.clearGhostCompletion(false);
    this.hoverCard.set(null);
    this.hoverAnchorLeftPx.set(null);
    this.hoverAnchorTopPx.set(null);
    this.signatureHelp.set(null);
    this.codeActionsOpen.set(false);
    this.activeCodeActions.set([]);
    await this.refreshBufferList();
    const targetBuf = this.buffers().find((b) => b.id === bufferId);
    const targetIsImage = Boolean(
      targetBuf && isRasterImagePath(targetBuf.path ?? targetBuf.title),
    );
    if (targetIsImage) {
      this.readOnly.set(true);
      this.readOnlyHint.set(null);
      this.findOpen.set(false);
      this.replaceOpen.set(false);
      this.searchMatches.set([]);
    } else if (targetBuf?.truncated || targetBuf?.readOnly) {
      this.readOnly.set(true);
      this.readOnlyHint.set(
        targetBuf.largeFileWarning ?? 'Buffer is opened in read-only mode to prevent data loss.',
      );
    } else {
      const manualOverride = this.bufferReadOnlyOverrides.get(bufferId) ?? false;
      this.readOnly.set(manualOverride);
      this.readOnlyHint.set(null);
    }
    await this.refreshPrimaryFrame();
    if (!targetIsImage) {
      await this.attachDerivedSubscription(bufferId);
    }
    await this.refreshDeferredMetadata();
    if (!this.destroyed) {
      this.activeBufferChange.emit(this.activeBuffer());
    }
    if (this.findOpen() && this.searchQuery()) {
      await this.runSearch();
    }
  }

  async closeTab(
    bufferId: string,
    options?: { readonly force?: boolean; readonly skipHistory?: boolean },
  ): Promise<boolean> {
    const closing = this.buffers().find((b) => b.id === bufferId);
    if (closing?.dirty && !options?.force) {
      this.pendingDirtyCloseIds.set([bufferId]);
      return false;
    }
    if (closing && !options?.skipHistory && !closing.largeFileProfile?.disableFullTextSync) {
      try {
        const text = await this.backend.getBufferText(bufferId);
        this.closedTabStack.push({
          title: closing.title,
          path: closing.path,
          text,
          language: closing.language,
        });
        if (this.closedTabStack.length > 20) this.closedTabStack.shift();
      } catch {
        // Ignore if already removed.
      }
    }
    if (this.derivedSubscribedBufferId === bufferId) {
      this.detachDerivedSubscription();
    }
    this.bufferScrollPositions.delete(bufferId);
    this.bufferReadOnlyOverrides.delete(bufferId);
    this.pendingDirtyCloseIds.update((prev) => prev.filter((id) => id !== bufferId));
    this.pinnedTabIds.update((prev) => prev.filter((id) => id !== bufferId));
    this.secondaryOnlyBufferIds.update((prev) => prev.filter((id) => id !== bufferId));
    this.fileTypeOverrides.update((prev) => {
      if (!Object.prototype.hasOwnProperty.call(prev, bufferId)) return prev;
      const copy = { ...prev };
      delete copy[bufferId];
      return copy;
    });
    if (this.previewBufferId() === bufferId) this.previewBufferId.set(null);

    await this.backend.closeBuffer(bufferId);
    const remaining = await this.backend.listBuffers();
    this.buffers.set(remaining);
    if (this.activeBufferId() === bufferId) {
      const moved = new Set(this.secondaryOnlyBufferIds());
      const next = remaining.find((b) => !moved.has(b.id)) ?? remaining[0] ?? null;
      this.activeBufferId.set(next?.id ?? null);
      if (next) {
        await this.selectBuffer(next.id);
      } else {
        this.resetEmptyEditorOverlays();
        this.activeBufferChange.emit(null);
      }
    }
    if (this.secondaryBufferId() === bufferId) {
      this.secondaryBufferId.set(remaining[1]?.id ?? remaining[0]?.id ?? null);
      await this.refreshSecondaryFrame();
    }
    return true;
  }

  cancelPendingDirtyClose(): void {
    this.pendingDirtyCloseIds.set([]);
  }

  async discardPendingDirtyClose(): Promise<void> {
    const ids = [...this.pendingDirtyCloseIds()];
    this.pendingDirtyCloseIds.set([]);
    for (const id of ids) {
      await this.closeTab(id, { force: true });
    }
  }

  async saveAndClosePendingDirtyClose(): Promise<void> {
    const ids = [...this.pendingDirtyCloseIds()];
    this.pendingDirtyCloseIds.set([]);
    for (const id of ids) {
      await this.saveBufferById(id);
      await this.closeTab(id, { force: true });
    }
  }

  async closeAllBuffers(
    includePinned = true,
    options?: { readonly force?: boolean; readonly clearHistory?: boolean },
  ): Promise<void> {
    const force = options?.force ?? true;
    const clearHistory = options?.clearHistory ?? true;
    const targets = includePinned
      ? [...this.buffers()]
      : this.orderedBuffers().filter((b) => !this.isTabPinned(b.id));
    await this.closeTargetBuffers(targets, { force, skipHistory: clearHistory });
    if (clearHistory) {
      this.closedTabStack.length = 0;
      this.bufferScrollPositions.clear();
      this.bufferReadOnlyOverrides.clear();
    }
    if (this.buffers().length === 0) {
      this.splitEnabled.set(false);
      this.activeBufferId.set(null);
      this.secondaryBufferId.set(null);
      this.secondaryFrame.set(null);
      this.resetEmptyEditorOverlays();
      this.activeBufferChange.emit(null);
    }
  }

  private async closeTargetBuffers(
    targets: readonly BufferSummary[],
    options?: { readonly force?: boolean; readonly skipHistory?: boolean },
  ): Promise<void> {
    const dirtyIds: string[] = [];
    for (const target of targets) {
      if (target.dirty && !options?.force) {
        dirtyIds.push(target.id);
      } else {
        await this.closeTab(target.id, { force: true, skipHistory: options?.skipHistory });
      }
    }
    if (dirtyIds.length > 0) {
      this.pendingDirtyCloseIds.set(dirtyIds);
    }
  }

  private resetEmptyEditorOverlays(): void {
    this.primaryFrame.set(null);
    this.activeBufferFullText.set('');
    this.primaryFirstLine.set(1);
    this.primaryFirstCol.set(0);
    this.minimapLinesState.set([]);
    this.collapsedFoldStarts.set(new Set());
    this.backendFoldRanges.set([]);
    this.lspFoldRanges.set([]);
    this.documentHighlights.set([]);
    this.linkedEditingRanges.set([]);
    this.documentLinks.set([]);
    this.selectionRangeHistory = [];
    this.primaryBracketSpans.set([]);
    this.searchMatches.set([]);
    this.activeHunkPeek.set(null);
    this.peekLocations.set([]);
    this.peekAnchorLine.set(null);
    this.hoverCard.set(null);
    this.hoverAnchorLeftPx.set(null);
    this.hoverAnchorTopPx.set(null);
    this.signatureHelp.set(null);
    this.codeActionsOpen.set(false);
    this.activeCodeActions.set([]);
    this.completionOpen.set(false);
    this.readOnly.set(false);
    this.readOnlyHint.set(null);
  }

  async toggleSplitView(): Promise<void> {
    const next = !this.splitEnabled();
    this.splitEnabled.set(next);
    if (next) {
      const list = this.buffers();
      const alt = list.find((b) => b.id !== this.activeBufferId()) ?? list[0] ?? null;
      this.secondaryBufferId.set(alt?.id ?? null);
      await this.refreshSecondaryFrame();
    } else {
      this.secondaryOnlyBufferIds.set([]);
    }
  }

  async splitAndMove(tab: BufferSummary, direction: 'horizontal' | 'vertical'): Promise<void> {
    this.splitDirection.set(direction);
    this.splitEnabled.set(true);
    this.secondaryBufferId.set(tab.id);
    const other = this.buffers().find((b) => b.id !== tab.id) ?? null;
    if (other) {
      this.secondaryOnlyBufferIds.update((prev) =>
        prev.includes(tab.id) ? prev : [...prev, tab.id],
      );
      if (this.activeBufferId() === tab.id) {
        await this.selectBuffer(other.id);
      }
    }
    await this.refreshSecondaryFrame();
  }

  async restoreMovedSecondaryBuffer(): Promise<void> {
    const secId = this.secondaryBufferId();
    if (!secId) return;
    this.secondaryOnlyBufferIds.update((prev) => prev.filter((id) => id !== secId));
    await this.selectBuffer(secId);
  }

  toggleReadOnly(): void {
    const active = this.activeBuffer();
    if (active && isRasterImagePath(active.path ?? active.title)) {
      this.readOnly.set(true);
      this.readOnlyHint.set(null);
      return;
    }
    if (active?.truncated) {
      this.readOnly.set(true);
      this.readOnlyHint.set(
        active.largeFileWarning ??
          'Truncated large-file preview is locked read-only to prevent overwriting the full file on disk.',
      );
      return;
    }
    const next = !this.readOnly();
    this.readOnly.set(next);
    if (!next) {
      this.readOnlyHint.set(null);
    }
    if (active) {
      this.bufferReadOnlyOverrides.set(active.id, next);
      void this.backend.setReadOnly?.(active.id, next).then((f) => {
        if (f) this.primaryFrame.set(f);
      });
      this.emitTabAction('toggleReadOnly', active, next ? 'readonly' : 'writable');
    }
  }

  reenableLargeFileFeatures(): void {
    const id = this.activeBufferId();
    if (id) {
      this.largeFileBannerDismissed.add(id);
    }
    this.largeFileMode.set(false);
    if (this.savedBeforeLargeFile) {
      this.minimapEnabled.set(this.savedBeforeLargeFile.minimap);
      this.wordWrap.set(this.savedBeforeLargeFile.wordWrap);
      this.stickyScrollEnabled.set(this.savedBeforeLargeFile.sticky);
      this.showInlayHints.set(this.savedBeforeLargeFile.inlay);
      this.showCodeLens.set(this.savedBeforeLargeFile.codeLens);
      this.savedBeforeLargeFile = null;
    }
  }

  onResumeFollow(): void {
    this.followPaused.set(false);
    this.resumeFollow.emit();
  }

  hasFileTypeOverride(bufferId: string): boolean {
    return Object.prototype.hasOwnProperty.call(this.fileTypeOverrides(), bufferId);
  }

  openActiveFileTypePicker(): void {
    const id = this.activeBufferId();
    if (!id) return;
    this.encodingPickerOpen.set(false);
    this.fileTypePickerBufferId.set(this.fileTypePickerBufferId() === id ? null : id);
  }

  openFileTypePicker(bufferId: string): void {
    this.encodingPickerOpen.set(false);
    this.fileTypePickerBufferId.set(bufferId);
  }

  async applyFileTypeOverride(bufferId: string, language: LanguageId): Promise<void> {
    this.fileTypePickerBufferId.set(null);
    this.fileTypeOverrides.update((prev) => ({ ...prev, [bufferId]: language }));
    const frame = await this.backend.setLanguage?.(bufferId, language);
    await this.refreshBufferList();
    if (bufferId === this.activeBufferId()) {
      if (frame) {
        this.primaryFrame.set(frame);
      } else {
        await this.refreshPrimaryFrame();
      }
    }
    if (bufferId === this.secondaryBufferId() && this.splitEnabled()) {
      await this.refreshSecondaryFrame();
    }
    const target = this.buffers().find((b) => b.id === bufferId);
    if (target) {
      this.emitTabAction('overrideFileType', target, language);
    }
  }

  async revertFileTypeOverride(bufferId: string): Promise<void> {
    this.fileTypePickerBufferId.set(null);
    const target = this.buffers().find((b) => b.id === bufferId);
    if (!target) return;
    const detected = detectLanguageFromPath(target.path ?? target.title);
    this.fileTypeOverrides.update((prev) => {
      const copy = { ...prev };
      delete copy[bufferId];
      return copy;
    });
    const frame = await this.backend.setLanguage?.(bufferId, detected);
    await this.refreshBufferList();
    if (bufferId === this.activeBufferId()) {
      if (frame) {
        this.primaryFrame.set(frame);
      } else {
        await this.refreshPrimaryFrame();
      }
    }
    this.emitTabAction('revertFileTypeOverride', target, detected);
  }

  toggleEncodingPicker(): void {
    this.fileTypePickerBufferId.set(null);
    this.encodingPickerOpen.update((open) => !open);
  }

  async applyEncodingChange(ev: EncodingSelectionEvent): Promise<void> {
    this.encodingPickerOpen.set(false);
    const id = this.activeBufferId();
    const active = this.activeBuffer();
    if (!id || !active) return;
    const frame = await this.backend.setEncoding?.(id, ev.encoding, ev.mode);
    await this.refreshBufferList();
    if (frame) {
      this.primaryFrame.set(frame);
    } else {
      await this.refreshPrimaryFrame();
    }
    this.emitTabAction(
      ev.mode === 'reopen' ? 'reopenWithEncoding' : 'saveWithEncoding',
      active,
      ev.encoding,
    );
  }

  async replaceActiveBufferContent(nextText: string): Promise<void> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return;
    let frame: ViewportFrame | undefined;
    if (this.backend.replaceAllText) {
      frame = await this.backend.replaceAllText(id, nextText);
    } else {
      const lines = this.activeBufferFullText().split('\n');
      const lastLine = Math.max(1, lines.length);
      const lastCol = (lines[lastLine - 1]?.length ?? 0) + 1;
      frame = await this.backend.replaceRange(
        id,
        { line: 1, column: 1 },
        { line: lastLine, column: lastCol },
        nextText,
      );
    }
    if (frame) {
      this.primaryFrame.set(frame);
    }
    this.promotePreviewTab(id);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
  }

  async saveActiveBuffer(targetPath?: string): Promise<BufferSummary | null> {
    const id = this.activeBufferId();
    if (!id) return null;
    return this.saveBufferById(id, targetPath);
  }

  async saveBufferById(bufferId: string, targetPath?: string): Promise<BufferSummary | null> {
    await this.flushCoalescedInputNow();
    const target = this.buffers().find((b) => b.id === bufferId);
    if (target && isRasterImagePath(target.path ?? target.title)) {
      return null;
    }
    const saved = await this.backend.saveBuffer(bufferId, targetPath);
    await this.refreshBufferList();
    if (this.activeBufferId() === bufferId) {
      await this.refreshPrimaryFrame();
      if (this.isMarkdownActiveBuffer() || this.isSvgActiveBuffer()) {
        await this.syncActiveBufferText();
      }
    }
    if (this.secondaryBufferId() === bufferId) {
      await this.refreshSecondaryFrame();
    }
    this.bufferSaved.emit(saved);
    return saved;
  }

  async reloadBufferContent(bufferId: string, diskText: string): Promise<BufferSummary | null> {
    if (!this.backend.reloadBuffer) {
      return null;
    }
    const updated = await this.backend.reloadBuffer(bufferId, diskText);
    await this.refreshBufferList();
    if (this.activeBufferId() === bufferId) {
      await this.refreshPrimaryFrame();
      await this.syncActiveBufferText();
    }
    if (this.secondaryBufferId() === bufferId) {
      await this.refreshSecondaryFrame();
    }
    return updated;
  }

  async getOpenBuffersSnapshot(): Promise<readonly BufferSummary[]> {
    return this.backend.listBuffers();
  }

  async getBufferText(bufferId: string): Promise<string> {
    return this.backend.getBufferText(bufferId);
  }

  async executeOperation(op: EditOperation, pane: EditorViewId = this.activePane()): Promise<void> {
    await this.enqueueEdit(async () => {
      const id = this.bufferIdForPane(pane);
      if (!id) return;
      if (op === 'expandWordSelection' && pane === 'primary') {
        const expanded = await this.expandSelection();
        if (expanded) {
          return;
        }
      }
      if (!READ_ONLY_ALLOWED_OPS.has(op) && !this.guardWritable()) return;
      const frame = await this.backend.runOperation(id, op, this.viewIdForPane(pane));
      if (READ_ONLY_ALLOWED_OPS.has(op)) {
        this.setFrameForPane(pane, frame);
      } else {
        this.applyMutatedFrame(pane, id, frame);
      }
    });
  }

  async deleteSelectionOrForwardChar(pane: EditorViewId = this.activePane()): Promise<void> {
    const id = this.bufferIdForPane(pane);
    if (!id || !this.guardWritable()) return;
    const viewId = this.viewIdForPane(pane);
    await this.enqueueEdit(async () => {
      const f = await this.backend.deleteForward(id, viewId);
      this.applyMutatedFrame(pane, id, f);
    });
  }

  async cycleLineEnding(): Promise<void> {
    const id = this.activeBufferId();
    const cur = this.primaryFrame()?.lineEnding ?? 'lf';
    if (!id) return;
    const next: LineEnding = cur === 'lf' ? 'crlf' : cur === 'crlf' ? 'cr' : 'lf';
    const frame = await this.backend.setLineEnding(id, next);
    this.primaryFrame.set(frame);
    await this.refreshBufferList();
  }

  async toggleIndentStyle(): Promise<void> {
    const id = this.activeBufferId();
    const cur = this.primaryFrame()?.indentStyle ?? { useTabs: false, size: 2 };
    if (!id) return;
    const nextSize = cur.size === 2 ? 4 : cur.size === 4 ? 8 : 2;
    const next = cur.useTabs
      ? { useTabs: false, size: nextSize }
      : { useTabs: true, size: cur.size };
    const frame = await this.backend.setIndentStyle(id, next, next.size);
    this.setFrameForPane('primary', frame);
    await this.refreshBufferList();
  }

  async setActiveTabSize(tabSize: number, useTabs?: boolean): Promise<void> {
    const id = this.activeBufferId();
    const cur = this.primaryFrame()?.indentStyle ?? {
      useTabs: !this.insertSpaces(),
      size: this.defaultTabSize(),
    };
    if (!id) return;
    const clamped = Math.max(1, Math.min(16, Math.round(tabSize)));
    const nextStyle = {
      useTabs: useTabs ?? cur.useTabs,
      size: clamped,
    };
    await this.enqueueEdit(async () => {
      const currentFrame = this.primaryFrame();
      if (
        this.activeBufferId() === id &&
        currentFrame?.tabSize === clamped &&
        currentFrame.indentStyle.useTabs === nextStyle.useTabs
      ) {
        return;
      }
      const frame = await this.backend.setIndentStyle(id, nextStyle, clamped);
      if (this.activeBufferId() === id) {
        this.setFrameForPane('primary', frame);
      }
    });
    await this.refreshBufferList();
  }

  announcePolite(message: string, debounceMs = 0): void {
    if (!message) return;
    if (this.livePoliteTimer) {
      clearTimeout(this.livePoliteTimer);
      this.livePoliteTimer = null;
    }
    const commit = (): void => {
      // Clear briefly if identical so screen readers re-announce repeated commands.
      if (this.livePoliteMessage() === message) {
        this.livePoliteMessage.set('');
        queueMicrotask(() => this.livePoliteMessage.set(message));
      } else {
        this.livePoliteMessage.set(message);
      }
    };
    if (debounceMs > 0) {
      this.livePoliteTimer = setTimeout(commit, debounceMs);
    } else {
      commit();
    }
  }

  announceAssertive(message: string): void {
    if (!message) return;
    if (this.liveAssertiveMessage() === message) {
      this.liveAssertiveMessage.set('');
      queueMicrotask(() => this.liveAssertiveMessage.set(message));
    } else {
      this.liveAssertiveMessage.set(message);
    }
  }

  toggleTabFocusMode(): boolean {
    const next = !this.tabFocusMode();
    this.tabFocusMode.set(next);
    this.announcePolite(
      next
        ? 'Tab moves focus enabled. Press Tab to move keyboard focus out of the editor.'
        : 'Tab moves focus disabled. Press Tab to indent code.',
    );
    return next;
  }

  readCurrentLineAloud(): string {
    const frame = this.primaryFrame();
    if (!frame) {
      const emptyMsg = 'Editor is empty.';
      this.announceAssertive(emptyMsg);
      return emptyMsg;
    }
    const lineNum = frame.caret.line;
    const lineObj = frame.lines.find((l) => l.lineNumber === lineNum);
    const diag = this.inlineDiagnostics().find((d) => d.lineNumber === lineNum) ?? null;
    const safety = (frame.textSafetyFindings ?? []).filter((f) => f.lineNumber === lineNum);
    const fold = this.foldRanges().find((f) => f.startLine === lineNum) ?? null;
    const foldState = fold
      ? this.collapsedFoldStarts().has(lineNum)
        ? ('collapsed' as const)
        : ('expanded' as const)
      : null;
    const bp = this.breakpoints().find((b) => b.lineNumber === lineNum) ?? null;
    const hunk =
      this.gitHunks().find((h) => lineNum >= h.startLine && lineNum <= h.endLine) ?? null;
    const msg = buildLineContextAnnouncement({
      lineNumber: lineNum,
      column: frame.caret.column,
      lineText: lineObj?.text ?? '',
      includeLineText: true,
      diagnostic: diag,
      safetyFindings: safety,
      foldState,
      foldedLineCount: fold ? Math.max(0, fold.endLine - fold.startLine) : 0,
      breakpoint: bp,
      gitHunk: hunk,
      hasInlineSuggestion: Boolean(this.activeGhostText()),
      hasNextEdit: Boolean(this.activeNextEditProposal()),
    });
    this.announceAssertive(msg);
    this.announcePolite(msg);
    return msg;
  }

  readCurrentLineDiagnosticsAloud(): string {
    const frame = this.primaryFrame();
    if (!frame) {
      const msg = 'No active file.';
      this.announceAssertive(msg);
      return msg;
    }
    const lineNum = frame.caret.line;
    const diags = this.inlineDiagnostics().filter((d) => d.lineNumber === lineNum);
    const safety = (frame.textSafetyFindings ?? []).filter((f) => f.lineNumber === lineNum);
    const spell = this.spellcheckEnabled()
      ? this.activeSpellIssues().filter((s) => s.lineNumber === lineNum)
      : [];
    const parts: string[] = [];
    for (const d of diags) {
      parts.push(`${d.severity} on line ${lineNum}: ${d.message}`);
    }
    for (const s of safety) {
      parts.push(`Safety warning on line ${lineNum}: ${s.message}`);
    }
    for (const sp of spell) {
      const sug = sp.suggestions.length > 0 ? ` (suggestions: ${sp.suggestions.join(', ')})` : '';
      parts.push(`Spelling on line ${lineNum}: ${sp.word}${sug}`);
    }
    const msg = parts.length > 0 ? parts.join('. ') : `No diagnostics on line ${lineNum}.`;
    this.announceAssertive(msg);
    this.announcePolite(msg);
    return msg;
  }

  openAccessibilityHelp(): void {
    this.accessibilityHelpOpen.set(true);
  }

  closeAccessibilityHelp(): void {
    this.accessibilityHelpOpen.set(false);
    queueMicrotask(() => this.focusImeInput());
  }

  async navigateAccessibleDiff(direction: 1 | -1): Promise<string> {
    const hunks = this.gitHunks();
    if (hunks.length === 0) {
      const msg = 'No diff changes in this file.';
      this.announcePolite(msg);
      return msg;
    }
    const nextIdx =
      this.activeDiffHunkIndex < 0
        ? direction > 0
          ? 0
          : hunks.length - 1
        : (this.activeDiffHunkIndex + direction + hunks.length) % hunks.length;
    this.activeDiffHunkIndex = nextIdx;
    const hunk = hunks[nextIdx];
    if (!hunk) return '';
    await this.goToPosition(hunk.startLine, 1);
    this.activeHunkPeek.set(hunk);
    const frame = this.primaryFrame();
    const currentLines = (frame?.lines ?? [])
      .filter((l) => l.lineNumber >= hunk.startLine && l.lineNumber <= hunk.endLine)
      .map((l) => l.text);
    const msg = buildAccessibleDiffAnnouncement(hunk, nextIdx, hunks.length, currentLines);
    this.announcePolite(msg);
    return msg;
  }

  getSynchronizedTextareaState(pane: EditorViewId = 'primary'): ScreenReaderTextareaState {
    return pane === 'secondary' ? this.secondaryTextareaState : this.primaryTextareaState;
  }

  private syncTextareaFromFrame(
    pane: EditorViewId,
    frame: ViewportFrame,
    srOverride?: boolean,
  ): void {
    if (this.isComposing()) return;
    const state = buildScreenReaderTextareaState(
      frame,
      srOverride ?? this.effectiveScreenReaderMode(),
    );
    if (pane === 'secondary') {
      this.secondaryTextareaState = state;
    } else {
      this.primaryTextareaState = state;
    }
    const el =
      pane === 'secondary'
        ? this.secondaryImeInput()?.nativeElement
        : this.imeInput()?.nativeElement;
    if (!el) return;
    this.isSyncingTextarea = true;
    try {
      if (el.value !== state.value) {
        el.value = state.value;
      }
      if (el.selectionStart !== state.selectionStart || el.selectionEnd !== state.selectionEnd) {
        el.setSelectionRange(state.selectionStart, state.selectionEnd);
      }
    } catch {
      // Detached or non-selectable textarea in jsdom fallback
    } finally {
      this.isSyncingTextarea = false;
    }
  }

  onImeSelectionChange(pane: EditorViewId = 'primary'): void {
    if (this.isSyncingTextarea || this.isComposing()) return;
    const el =
      pane === 'secondary'
        ? this.secondaryImeInput()?.nativeElement
        : this.imeInput()?.nativeElement;
    if (!el) return;
    if (typeof document !== 'undefined' && document.activeElement !== el) {
      return;
    }
    const state = pane === 'secondary' ? this.secondaryTextareaState : this.primaryTextareaState;
    if (el.selectionStart === state.selectionStart && el.selectionEnd === state.selectionEnd) {
      return;
    }
    const id = this.bufferIdForPane(pane);
    if (!id) return;
    const mapped = textareaSelectionToEditorRange(state, el.selectionStart, el.selectionEnd);
    if (!mapped) return;
    const viewId = this.viewIdForPane(pane);
    void this.enqueueEdit(async () => {
      const f =
        mapped.anchor.line === mapped.head.line && mapped.anchor.column === mapped.head.column
          ? await this.backend.setCaret(id, mapped.head, viewId)
          : await this.backend.setSelection(id, mapped.anchor, mapped.head, viewId);
      this.setFrameForPane(pane, f);
    });
  }

  cycleLineNumberMode(): void {
    const cur = this.lineNumberMode();
    this.lineNumberMode.set(
      cur === 'absolute' ? 'relative' : cur === 'relative' ? 'hybrid' : 'absolute',
    );
  }

  toggleFold(event: Event, startLine: number): void {
    event.stopPropagation();
    const next = new Set(this.collapsedFoldStarts());
    const willCollapse = !next.has(startLine);
    if (willCollapse) next.add(startLine);
    else next.delete(startLine);
    this.applyCollapsedFolds(next, startLine);
    const range = this.foldRanges().find((f) => f.startLine === startLine);
    const hiddenCount = range ? Math.max(0, range.endLine - range.startLine) : 0;
    this.announcePolite(
      willCollapse
        ? `Fold collapsed on line ${startLine}${hiddenCount > 0 ? `, ${hiddenCount} lines hidden` : ''}`
        : `Fold expanded on line ${startLine}`,
    );
  }

  foldAll(): void {
    const next = new Set(this.foldRanges().map((f) => f.startLine));
    this.applyCollapsedFolds(next, 0);
  }

  unfoldAll(): void {
    this.applyCollapsedFolds(new Set(), 0);
  }

  collapseFoldAtCaret(): boolean {
    const line = this.primaryFrame()?.caret.line ?? 1;
    const range = this.foldRanges()
      .filter((f) => f.startLine <= line && f.endLine >= line)
      .sort((a, b) => b.startLine - a.startLine)[0];
    if (!range) {
      return false;
    }
    const next = new Set(this.collapsedFoldStarts());
    next.add(range.startLine);
    this.applyCollapsedFolds(next, range.startLine);
    return true;
  }

  expandFoldAtCaret(): boolean {
    const line = this.primaryFrame()?.caret.line ?? 1;
    const collapsed = this.collapsedFoldStarts();
    const match = this.foldRanges()
      .filter((f) => collapsed.has(f.startLine) && f.startLine <= line && f.endLine >= line)
      .sort((a, b) => b.startLine - a.startLine)[0];
    if (match) {
      const next = new Set(collapsed);
      next.delete(match.startLine);
      this.applyCollapsedFolds(next, match.startLine);
      return true;
    }
    if (collapsed.size > 0) {
      this.unfoldAll();
      return true;
    }
    return false;
  }

  private applyCollapsedFolds(next: ReadonlySet<number>, startLine: number): void {
    this.collapsedFoldStarts.set(next);
    const id = this.activeBufferId();
    if (!id) return;
    if (this.backend.toggleFold) {
      void this.backend
        .toggleFold(id, startLine, Array.from(next))
        .then((f) => this.primaryFrame.set(f));
    }
  }

  async undoActive(): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const frame = await this.backend.undo(id);
    this.primaryFrame.set(frame);
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async redoActive(): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const frame = await this.backend.redo(id);
    this.primaryFrame.set(frame);
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async insertTextAtCaret(text: string): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !text || !this.guardWritable()) return false;
    const frame = await this.backend.pasteText(id, text, false);
    this.primaryFrame.set(frame);
    this.ensureCaretVisible(frame.caret.line);
    this.promotePreviewTab(id);
    this.pauseFollowIfActive();
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  /** Returns the active selection text or falls back to the current caret line. */
  async getSelectedTextOrCurrentLine(): Promise<string> {
    const id = this.activeBufferId();
    if (!id) return '';
    try {
      const selected = await this.backend.getSelectedText(id);
      if (selected.text.trim().length > 0) {
        return selected.text;
      }
    } catch {
      // Fall back to visible viewport caret line.
    }
    const frame = this.primaryFrame();
    const caretLine = frame?.lines.find((line) => line.lineNumber === frame.caret.line)?.text ?? '';
    return caretLine;
  }

  /**
   * Returns the authoritative document revision for `bufferId` synchronized from Rust
   * `ViewportFrame.documentRevision` (eliminating client-counter drift across undo/redo/reformat).
   */
  getBufferVersion(bufferId: string): number {
    if (bufferId === this.activeBufferId()) {
      const rev = this.primaryFrame()?.documentRevision;
      if (rev !== undefined) {
        return rev;
      }
    }
    if (bufferId === this.secondaryBufferId()) {
      const rev = this.secondaryFrame()?.documentRevision;
      if (rev !== undefined) {
        return rev;
      }
    }
    return this.bufferVersions.get(bufferId) ?? 0;
  }

  private syncBufferRevisionFromFrame(bufferId: string, frame: ViewportFrame): number {
    const prev = this.bufferVersions.get(bufferId) ?? 0;
    const rev = frame.documentRevision !== undefined ? frame.documentRevision : prev;
    this.bufferVersions.set(bufferId, rev);
    const activeNe = this.nextEditProposal();
    if (activeNe && activeNe.targetBufferId === bufferId && activeNe.expectedVersion !== rev) {
      this.clearNextEditProposal();
    }
    return rev;
  }

  /**
   * Sets a Next-Edit proposal directly (used by live prediction & unit tests), validating
   * suppression guards and version freshness.
   */
  setNextEditProposal(proposal: EditorNextEditProposal | null): void {
    if (!proposal || this.nextEditSuppressed()) {
      this.clearNextEditProposal();
      return;
    }
    const activeId = this.activeBufferId();
    if (
      activeId &&
      proposal.targetBufferId === activeId &&
      !isNextEditProposalFresh(proposal, activeId, this.getBufferVersion(activeId))
    ) {
      this.clearNextEditProposal();
      return;
    }
    this.nextEditProposal.set(proposal);
    const frame = this.primaryFrame();
    this.nextEditJumped.set(
      Boolean(frame && activeId && isCaretAtNextEditTarget(proposal, activeId, frame.caret)),
    );
  }

  clearNextEditProposal(): void {
    if (this.nextEditDebounceTimer !== null) {
      clearTimeout(this.nextEditDebounceTimer);
      this.nextEditDebounceTimer = null;
    }
    if (this.nextEditAbortController) {
      this.nextEditAbortController.abort();
      this.nextEditAbortController = null;
    }
    this.nextEditProposal.set(null);
    this.nextEditJumped.set(false);
  }

  private scheduleNextEditPrediction(): void {
    if (this.nextEditDebounceTimer !== null) {
      clearTimeout(this.nextEditDebounceTimer);
      this.nextEditDebounceTimer = null;
    }
    if (
      this.destroyed ||
      !this.nextEditEnabled() ||
      !this.intelligence.provideNextEditAsync ||
      this.nextEditSuppressed()
    ) {
      return;
    }
    this.nextEditDebounceTimer = setTimeout(() => {
      this.nextEditDebounceTimer = null;
      void this.fetchNextEditPrediction();
    }, 280);
  }

  private async fetchNextEditPrediction(): Promise<void> {
    if (
      this.destroyed ||
      !this.nextEditEnabled() ||
      !this.intelligence.provideNextEditAsync ||
      this.nextEditSuppressed()
    ) {
      return;
    }
    const buf = this.activeBuffer();
    const frame = this.primaryFrame();
    if (!buf || !frame) {
      return;
    }
    const versionAtStart = this.getBufferVersion(buf.id);
    const fullText = await this.ensureIntelligenceText(true);
    if (
      this.destroyed ||
      this.activeBufferId() !== buf.id ||
      this.getBufferVersion(buf.id) !== versionAtStart ||
      this.nextEditSuppressed()
    ) {
      return;
    }
    const allLines = fullText.split('\n');
    const winStart = Math.max(1, frame.caret.line - 60);
    const winEnd = Math.min(allLines.length, frame.caret.line + 60);
    const documentWindow = allLines.slice(winStart - 1, winEnd).join('\n');

    const openFiles: {
      readonly bufferId: string;
      readonly filePath: string;
      readonly language: string;
      readonly documentVersion: number;
      readonly startLine: number;
      readonly content: string;
    }[] = [];
    for (const other of this.buffers()
      .filter((b) => b.id !== buf.id && !b.truncated)
      .slice(0, 2)) {
      try {
        const text = await this.backend.getBufferText(other.id);
        openFiles.push({
          bufferId: other.id,
          filePath: other.path ?? other.title,
          language: other.language,
          documentVersion: this.getBufferVersion(other.id),
          startLine: 1,
          content: text.split('\n').slice(0, 60).join('\n'),
        });
      } catch {
        // Ignore unreadable open tab.
      }
    }

    if (this.nextEditAbortController) {
      this.nextEditAbortController.abort();
    }
    const controller = new AbortController();
    this.nextEditAbortController = controller;
    const reqId = `ne-${++this.nextEditRequestSeq}`;

    try {
      const proposal = await this.intelligence.provideNextEditAsync(
        {
          requestId: reqId,
          bufferId: buf.id,
          filePath: buf.path ?? buf.title,
          language: frame.language,
          documentVersion: versionAtStart,
          caretLine: frame.caret.line,
          caretColumn: frame.caret.column,
          windowStartLine: winStart,
          documentWindow,
          openFiles,
        },
        controller.signal,
      );
      if (controller.signal.aborted || this.destroyed || this.nextEditSuppressed() || !proposal) {
        return;
      }
      if (
        proposal.targetBufferId === buf.id &&
        this.getBufferVersion(buf.id) !== proposal.expectedVersion
      ) {
        return;
      }
      this.setNextEditProposal(proposal);
    } catch {
      // Never disrupt typing on failed Next-Edit prediction.
    }
  }

  /**
   * Handles `Tab` for an active Next-Edit proposal:
   * 1st Tab jumps to target line (or cross-file target), 2nd Tab applies atomically via Rope range.
   */
  async handleNextEditTab(): Promise<boolean> {
    const proposal = this.activeNextEditProposal();
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!proposal || !id || !frame || !this.guardWritable()) {
      return false;
    }
    const action = resolveNextEditTabAction(proposal, id, frame.caret, this.nextEditJumped());
    if (action === 'jump-cross-file') {
      this.nextEditCrossFileJumpRequested.emit(proposal);
      this.nextEditJumped.set(true);
      return true;
    }
    if (action === 'jump-in-file') {
      const moved = await this.backend.setCaret(
        id,
        { line: proposal.startLine, column: proposal.startColumn },
        'primary',
      );
      this.primaryFrame.set(moved);
      this.ensureCaretVisible(proposal.startLine, proposal.startColumn, 'primary');
      this.nextEditJumped.set(true);
      return true;
    }
    // Verify freshness right before atomic apply.
    if (!isNextEditProposalFresh(proposal, id, this.getBufferVersion(id))) {
      this.clearNextEditProposal();
      return false;
    }
    this.clearNextEditProposal();
    const appliedFrame = await this.backend.replaceRange(
      id,
      { line: proposal.startLine, column: proposal.startColumn },
      { line: proposal.endLine, column: proposal.endColumn },
      proposal.replacementText,
    );
    this.applyMutatedFrame('primary', id, appliedFrame);
    await this.syncActiveBufferText();
    return true;
  }

  /**
   * Opens the streamed Inline-Edit zone anchored directly inside `<dc-super-editor>` using
   * exact Rope positions (selection, Tree-sitter enclosing block, or insert at caret).
   */
  async openInlineEdit(): Promise<InlineEditAnchor | null> {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame || !this.guardWritable()) {
      return null;
    }
    this.clearGhostCompletion(false);
    this.clearNextEditProposal();
    const primary = frame.carets[0] ?? { anchor: frame.caret, head: frame.caret };
    const hasSelection =
      primary.anchor.line !== primary.head.line || primary.anchor.column !== primary.head.column;
    const version = this.getBufferVersion(id);
    const caretAnchor: InlineEditAnchor = {
      bufferId: id,
      bufferVersion: version,
      startLine: frame.caret.line,
      startColumn: frame.caret.column,
      endLine: frame.caret.line,
      endColumn: frame.caret.column,
      mode: 'insertAtCaret',
      nodeKind: null,
    };
    this.inlineEditCaretAnchor = caretAnchor;
    this.inlineEditProposedCode.set('');
    this.inlineEditHunks.set([]);
    this.inlineEditStreaming.set(false);
    this.inlineEditError.set(null);

    if (hasSelection) {
      const [start, end] =
        compareEditorPos(primary.anchor, primary.head) <= 0
          ? [primary.anchor, primary.head]
          : [primary.head, primary.anchor];
      const selected = await this.backend.getSelectedText(id);
      const anchor: InlineEditAnchor = {
        bufferId: id,
        bufferVersion: version,
        startLine: start.line,
        startColumn: start.column,
        endLine: end.line,
        endColumn: end.column,
        mode: 'selection',
        nodeKind: null,
      };
      this.inlineEditEnclosingBlock.set(null);
      this.inlineEditAnchor.set(anchor);
      this.inlineEditOriginalCode.set(selected.text);
      return anchor;
    }

    // No selection: probe Tree-sitter enclosing block via dc-editor-core, allowing toggle to Insert at Caret.
    const block = this.backend.getEnclosingBlock
      ? await this.backend.getEnclosingBlock(id, frame.caret).catch(() => null)
      : null;
    this.inlineEditEnclosingBlock.set(block);
    if (block) {
      const blockAnchor: InlineEditAnchor = {
        bufferId: id,
        bufferVersion: block.bufferVersion,
        startLine: block.startLine,
        startColumn: block.startColumn,
        endLine: block.endLine,
        endColumn: block.endColumn,
        startByte: block.startByte,
        endByte: block.endByte,
        mode: 'enclosingBlock',
        nodeKind: block.nodeKind,
      };
      this.inlineEditAnchor.set(blockAnchor);
      this.inlineEditOriginalCode.set(block.text);
      return blockAnchor;
    }

    this.inlineEditAnchor.set(caretAnchor);
    this.inlineEditOriginalCode.set('');
    return caretAnchor;
  }

  closeInlineEdit(): void {
    this.inlineEditStopRequested.emit();
    this.inlineEditAnchor.set(null);
    this.inlineEditEnclosingBlock.set(null);
    this.inlineEditOriginalCode.set('');
    this.inlineEditProposedCode.set('');
    this.inlineEditHunks.set([]);
    this.inlineEditStreaming.set(false);
    this.inlineEditError.set(null);
  }

  updateInlineEditStreamState(update: {
    readonly proposedCode?: string;
    readonly streaming?: boolean;
    readonly error?: string | null;
    readonly activeRulesCount?: number;
    readonly modelLabel?: string;
  }): void {
    if (update.streaming !== undefined) {
      this.inlineEditStreaming.set(update.streaming);
    }
    if (update.error !== undefined) {
      this.inlineEditError.set(update.error);
    }
    if (update.activeRulesCount !== undefined) {
      this.inlineEditActiveRulesCount.set(update.activeRulesCount);
    }
    if (update.modelLabel !== undefined) {
      this.inlineEditModelLabel.set(update.modelLabel);
    }
    if (update.proposedCode !== undefined) {
      this.inlineEditProposedCode.set(update.proposedCode);
      this.inlineEditHunks.set(
        computeInlineEditHunks(this.inlineEditOriginalCode(), update.proposedCode),
      );
    }
  }

  attachInlineEditMentionChip(chip: InlineEditMentionChip): void {
    this.inlineEditZoneRef()?.addResolvedMention(chip);
  }

  protected onInlineEditScopeModeChanged(mode: InlineEditScopeMode): void {
    const block = this.inlineEditEnclosingBlock();
    if (mode === 'enclosingBlock' && block) {
      this.inlineEditAnchor.set({
        bufferId: this.activeBufferId() ?? '',
        bufferVersion: block.bufferVersion,
        startLine: block.startLine,
        startColumn: block.startColumn,
        endLine: block.endLine,
        endColumn: block.endColumn,
        startByte: block.startByte,
        endByte: block.endByte,
        mode: 'enclosingBlock',
        nodeKind: block.nodeKind,
      });
      this.inlineEditOriginalCode.set(block.text);
      this.inlineEditProposedCode.set('');
      this.inlineEditHunks.set([]);
    } else if (mode === 'insertAtCaret' && this.inlineEditCaretAnchor) {
      this.inlineEditAnchor.set(this.inlineEditCaretAnchor);
      this.inlineEditOriginalCode.set('');
      this.inlineEditProposedCode.set('');
      this.inlineEditHunks.set([]);
    }
  }

  protected onInlineEditHunkDecision(ev: {
    readonly hunkId: string;
    readonly status: 'accepted' | 'rejected';
  }): void {
    this.inlineEditHunks.update((list) =>
      list.map((h) => (h.id === ev.hunkId ? { ...h, status: ev.status } : h)),
    );
  }

  protected async onInlineEditSubmitted(ev: InlineEditSubmitEvent): Promise<void> {
    const anchor = this.inlineEditAnchor();
    const buf = this.activeBuffer();
    const frame = this.primaryFrame();
    if (!anchor || !buf || !frame) {
      return;
    }
    const fullText = await this.ensureIntelligenceText(true);
    const { prefix, suffix } = extractPrefixAndSuffixAtPosition(fullText, {
      line: anchor.startLine,
      column: anchor.startColumn,
    });
    this.inlineEditStreaming.set(true);
    this.inlineEditError.set(null);
    this.inlineEditStreamRequested.emit({
      anchor,
      filePath: buf.path ?? buf.title,
      language: frame.language,
      originalCode: this.inlineEditOriginalCode(),
      surroundingPrefix: prefix.slice(-1_200),
      surroundingSuffix: suffix.slice(0, 800),
      instruction: ev.instruction,
      isFollowUp: ev.isFollowUp,
      mentions: ev.mentions,
    });
  }

  protected async onInlineEditApplied(ev: InlineEditApplyEvent): Promise<void> {
    const applied = await this.applyInlineAnchoredEdit(ev.anchor, ev.finalCode);
    if (applied) {
      this.closeInlineEdit();
    }
  }

  /**
   * Replaces the exact Rope-anchored span `(startLine, startColumn)..(endLine, endColumn)`
   * in a single atomic Undo step. Never searches full document text (`indexOf` removed).
   * Rejects stale anchors when the buffer revision changed since the inline edit was anchored.
   */
  async applyInlineAnchoredEdit(anchor: InlineEditAnchor, replacement: string): Promise<boolean> {
    const id = anchor.bufferId || this.activeBufferId();
    if (!id || !this.guardWritable()) {
      return false;
    }
    const currentVersion = this.getBufferVersion(id);
    if (anchor.bufferVersion !== currentVersion) {
      this.inlineEditError.set(
        `Buffer changed since this inline edit was anchored (expected rev ${anchor.bufferVersion}, current rev ${currentVersion}). Re-open inline edit to avoid overwriting shifted lines.`,
      );
      return false;
    }
    const frame = await this.backend.replaceRange(
      id,
      { line: anchor.startLine, column: anchor.startColumn },
      { line: anchor.endLine, column: anchor.endColumn },
      replacement,
    );
    this.applyMutatedFrame('primary', id, frame);
    await this.syncActiveBufferText();
    return true;
  }

  /**
   * Applies an inline AI edit using an explicit Rope anchor when available, or active selection,
   * or inserting at the caret (zero `indexOf` full-text search).
   */
  async applyInlineReplacement(
    _originalCode: string,
    replacement: string,
    anchor?: InlineEditAnchor | null,
  ): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    if (anchor) {
      return this.applyInlineAnchoredEdit(anchor, replacement);
    }
    const selected = await this.backend.getSelectedText(id);
    if (!selected.wholeLine && selected.text.length > 0) {
      return this.insertTextAtCaret(replacement);
    }
    return this.insertTextAtCaret(replacement);
  }

  async expandSelection(): Promise<boolean> {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    const filePath = this.activeBuffer()?.path ?? null;
    if (!id || !frame) return false;
    const primary = frame.carets[0] ?? { anchor: frame.caret, head: frame.caret };
    if (!filePath || !this.intelligence.provideSelectionRanges) {
      return false;
    }
    try {
      const root = await this.intelligence.provideSelectionRanges(filePath, frame.caret);
      if (!root) {
        return false;
      }
      const [curStart, curEnd] =
        compareEditorPos(primary.anchor, primary.head) <= 0
          ? [primary.anchor, primary.head]
          : [primary.head, primary.anchor];
      let node: typeof root | null | undefined = root;
      while (node) {
        const strictlyLarger =
          compareEditorPos(node.start, curStart) <= 0 &&
          compareEditorPos(node.end, curEnd) >= 0 &&
          (compareEditorPos(node.start, curStart) < 0 || compareEditorPos(node.end, curEnd) > 0);
        if (strictlyLarger) {
          this.selectionRangeHistory.push({
            bufferId: id,
            anchor: primary.anchor,
            head: primary.head,
          });
          const next = await this.backend.setSelection(id, node.start, node.end, 'primary');
          this.primaryFrame.set(next);
          return true;
        }
        node = node.parent;
      }
    } catch {
      // Fall back to local word expansion.
    }
    return false;
  }

  async shrinkSelection(): Promise<boolean> {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame) return false;
    while (this.selectionRangeHistory.length > 0) {
      const prev = this.selectionRangeHistory.pop()!;
      if (prev.bufferId !== id) continue;
      const collapsed =
        prev.anchor.line === prev.head.line && prev.anchor.column === prev.head.column;
      const next = collapsed
        ? await this.backend.setCaret(id, prev.head, 'primary')
        : await this.backend.setSelection(id, prev.anchor, prev.head, 'primary');
      this.primaryFrame.set(next);
      return true;
    }
    const next = await this.backend.setCaret(id, frame.caret);
    this.primaryFrame.set(next);
    return true;
  }

  async reformatActiveBuffer(): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const raw = await this.backend.getBufferText(id);
    const lang = this.primaryFrame()?.language ?? 'plainText';
    let formatted = raw;
    if (lang === 'json') {
      try {
        formatted = `${JSON.stringify(JSON.parse(raw), null, 2)}\n`;
      } catch {
        formatted = raw
          .split('\n')
          .map((l) => l.replace(/[ \t]+$/g, ''))
          .join('\n');
      }
    } else {
      formatted = raw
        .split('\n')
        .map((l) => l.replace(/[ \t]+$/g, ''))
        .join('\n');
      if (formatted.length > 0 && !formatted.endsWith('\n')) {
        formatted += '\n';
      }
    }
    if (formatted === raw) {
      return false;
    }
    const lineCount = Math.max(1, raw.split('\n').length);
    const lastLineLen = (raw.split('\n')[lineCount - 1] ?? '').length;
    const frame = await this.backend.replaceRange(
      id,
      { line: 1, column: 1 },
      { line: lineCount, column: lastLineLen + 1 },
      formatted,
    );
    this.primaryFrame.set(frame);
    this.promotePreviewTab(id);
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async optimizeImportsActiveBuffer(): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const raw = await this.backend.getBufferText(id);
    const lines = raw.split('\n');
    const importLines: string[] = [];
    const seen = new Set<string>();
    let firstImportIdx = -1;
    let lastImportIdx = -1;
    for (let i = 0; i < lines.length; i += 1) {
      const trimmed = lines[i].trim();
      if (/^(import\s|use\s)/.test(trimmed) && trimmed.endsWith(';')) {
        if (firstImportIdx < 0) firstImportIdx = i;
        lastImportIdx = i;
        if (!seen.has(lines[i])) {
          seen.add(lines[i]);
          importLines.push(lines[i]);
        }
      } else if (firstImportIdx >= 0 && trimmed.length > 0) {
        break;
      }
    }
    if (importLines.length <= 1 || firstImportIdx < 0) {
      return false;
    }
    const sorted = [...importLines].sort((a, b) => a.localeCompare(b));
    const nextLines = [
      ...lines.slice(0, firstImportIdx),
      ...sorted,
      ...lines.slice(lastImportIdx + 1),
    ];
    const nextText = nextLines.join('\n');
    if (nextText === raw) {
      return false;
    }
    const lastLineLen = (lines[lines.length - 1] ?? '').length;
    const frame = await this.backend.replaceRange(
      id,
      { line: 1, column: 1 },
      { line: lines.length, column: lastLineLen + 1 },
      nextText,
    );
    this.primaryFrame.set(frame);
    this.promotePreviewTab(id);
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async encodeXmlHtmlActiveSelection(): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const payload = await this.backend.getSelectedText(id);
    const source = payload.text;
    if (!source) return false;
    const encoded = source
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
    if (encoded === source) return false;
    const frame = await this.backend.pasteText(id, encoded, false);
    this.primaryFrame.set(frame);
    this.promotePreviewTab(id);
    await this.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async surroundActiveSelection(kind: 'try' | 'if' | 'block'): Promise<boolean> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return false;
    const payload = await this.backend.getSelectedText(id);
    const body = payload.text || '// ...';
    const indented = body
      .split('\n')
      .map((l: string) => `  ${l}`)
      .join('\n');
    const wrapped =
      kind === 'try'
        ? `try {\n${indented}\n} catch (error) {\n  throw error;\n}`
        : kind === 'if'
          ? `if (condition) {\n${indented}\n}`
          : `{\n${indented}\n}`;
    return this.insertTextAtCaret(wrapped);
  }

  applyPersistedFileTypeOverrides(overrides: Readonly<Record<string, string>>): void {
    const next: Record<string, LanguageId> = { ...this.fileTypeOverrides() };
    for (const [key, value] of Object.entries(overrides)) {
      if (value) {
        next[key] = value as LanguageId;
      }
    }
    this.fileTypeOverrides.set(next);
  }

  toggleHunkPeek(event: Event, hunk: EditorGitHunk): void {
    event.stopPropagation();
    const cur = this.activeHunkPeek();
    this.activeHunkPeek.set(cur && cur.startLine === hunk.startLine ? null : hunk);
  }

  openColorPicker(event: Event, swatch: FrameColorSwatch): void {
    event.stopPropagation();
    const vp = this.primaryViewport()?.nativeElement;
    const target = event.currentTarget as HTMLElement | null;
    let anchorLeftPx = this.imeLeftPx();
    let anchorTopPx = this.imeTopPx();
    if (vp && target) {
      const vpRect = vp.getBoundingClientRect();
      const tRect = target.getBoundingClientRect();
      anchorLeftPx = Math.max(8, Math.round(tRect.left - vpRect.left));
      anchorTopPx = Math.max(8, Math.round(tRect.top - vpRect.top));
    }
    this.activeColorPicker.set({
      lineNumber: swatch.lineNumber,
      startCol: swatch.startCol,
      endCol: swatch.endCol,
      hex: swatch.hex,
      raw: swatch.raw,
      anchorLeftPx,
      anchorTopPx,
    });
  }

  async applyColorPicker(ev: {
    readonly request: ActiveColorPickerRequest;
    readonly value: string;
  }): Promise<void> {
    const id = this.activeBufferId();
    if (!id || !this.guardWritable()) return;
    const firstCol = this.primaryFrame()?.firstCol ?? 0;
    const frame = await this.backend.replaceRange(
      id,
      { line: ev.request.lineNumber, column: ev.request.startCol + firstCol + 1 },
      { line: ev.request.lineNumber, column: ev.request.endCol + firstCol + 1 },
      ev.value,
    );
    this.primaryFrame.set(frame);
    this.activeColorPicker.set(null);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    this.focusImeInput();
  }

  closeColorPicker(): void {
    this.activeColorPicker.set(null);
    this.focusImeInput();
  }

  closeClipboardHistory(): void {
    this.clipboardHistoryOpen.set(false);
    this.focusImeInput();
  }

  closeCodeActions(): void {
    this.codeActionsOpen.set(false);
    this.focusImeInput();
  }

  cancelInlineRename(): void {
    this.inlineRenameOpen.set(false);
    this.focusImeInput();
  }

  closeHunkPeek(): void {
    this.activeHunkPeek.set(null);
    this.focusImeInput();
  }

  closeFileTypePicker(): void {
    this.fileTypePickerBufferId.set(null);
    this.focusImeInput();
  }

  closeEncodingPicker(): void {
    this.encodingPickerOpen.set(false);
    this.focusImeInput();
  }

  async openFind(withReplace: boolean): Promise<void> {
    if (this.isImageActiveBuffer()) {
      return;
    }
    const keepCurrentQuery = this.findOpen() && Boolean(this.findBar()?.hasFocus());
    this.findOpen.set(true);
    if (withReplace) this.replaceOpen.set(true);

    if (!keepCurrentQuery) {
      const selected = await this.readSingleLineSelection();
      if (selected !== null) {
        this.searchQuery.set(selected);
        await this.runSearch();
      } else if (this.searchQuery()) {
        await this.runSearch();
      }
    }

    this.scheduleFindInputFocus();
  }

  async closeFind(): Promise<void> {
    this.findOpen.set(false);
    this.replaceOpen.set(false);
    this.searchMatches.set([]);
    const id = this.activeBufferId();
    if (id) {
      const frame = await this.backend.setDecorations(id, 'search', []);
      this.primaryFrame.set(frame);
    }
    this.focusImeInput();
  }

  onSearchQueryValue(value: string): void {
    this.searchQuery.set(value);
    void this.runSearch();
  }

  onSearchQueryInput(event: Event): void {
    this.onSearchQueryValue((event.target as HTMLInputElement).value);
  }

  onReplaceInput(event: Event): void {
    this.replaceText.set((event.target as HTMLInputElement).value);
  }

  toggleSearchOption(key: keyof SearchOptions): void {
    this.searchOptions.update((prev) => ({ ...prev, [key]: !prev[key] }));
    void this.runSearch();
  }

  async navigateMatch(delta: number): Promise<void> {
    const matches = this.searchMatches();
    const id = this.activeBufferId();
    if (!id || matches.length === 0) return;
    const nextIdx = (this.activeMatchIndex() + delta + matches.length) % matches.length;
    this.activeMatchIndex.set(nextIdx);
    const target = matches[nextIdx];
    if (!target) return;
    const frame = await this.backend.setSelection(id, target.start, target.end);
    this.primaryFrame.set(frame);
    await this.ensureCaretVisible(frame.caret.line, frame.caret.column, 'primary');
  }

  async replaceCurrentMatch(): Promise<void> {
    const id = this.activeBufferId();
    const match = this.searchMatches()[this.activeMatchIndex()];
    if (!id || !match || !this.guardWritable()) return;
    const frame = await this.backend.replaceSingleMatch(
      id,
      match,
      this.replaceText(),
      this.searchOptions(),
    );
    this.primaryFrame.set(frame);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    await this.runSearch();
  }

  async replaceAllMatches(): Promise<void> {
    const id = this.activeBufferId();
    const query = this.searchQuery();
    if (!id || !query || !this.guardWritable()) return;
    const res = await this.backend.replaceAll(id, query, this.replaceText(), this.searchOptions());
    this.primaryFrame.set(res.frame);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    await this.runSearch();
  }

  // --- IntelliSense, Hover, Peek, Rename, Code Actions (Prompts 023, 051, Completion 002) ---

  closeCompletionPopup(): void {
    this.cancelAutoPopupTimer();
    if (this.completionResolveTimer !== null) {
      clearTimeout(this.completionResolveTimer);
      this.completionResolveTimer = null;
    }
    const wasOpen = this.completionOpen();
    this.completionOpen.set(false);
    this.completionSmartMode.set(false);
    this.completionExpectedTypeLabel.set(null);
    this.completionSmartFallbackMessage.set(null);
    this.completionRawItems = [];
    this.completionIsIncomplete = false;
    this.completionAnchorLine = -1;
    if (wasOpen && this.editorFocused()) {
      this.scheduleInlineCompletion();
    }
  }

  private cancelPendingInlineCompletion(): void {
    if (this.ghostDebounceTimer !== null) {
      clearTimeout(this.ghostDebounceTimer);
      this.ghostDebounceTimer = null;
    }
    if (this.ghostAbortController) {
      this.ghostAbortController.abort();
      this.ghostAbortController = null;
    }
    if (this.ghostActiveRequestId) {
      const reqId = this.ghostActiveRequestId;
      this.ghostActiveRequestId = null;
      void this.intelligence.cancelInlineCompletion?.(reqId);
    }
  }

  private clearGhostCompletion(markDismissed = false): void {
    this.cancelPendingInlineCompletion();
    this.ghostCandidates.set([]);
    this.ghostCandidateIndex.set(0);
    this.ghostAnchorBufferId.set(null);
    this.ghostAnchorPosition.set(null);
    this.ghostDismissed.set(markDismissed);
  }

  private scheduleInlineCompletion(): void {
    this.cancelPendingInlineCompletion();
    if (
      this.destroyed ||
      !this.intelligence.provideInlineCompletionsAsync ||
      !this.inlineCompletionEnabled() ||
      this.largeFileMode() ||
      this.readOnly() ||
      !this.editorFocused() ||
      this.completionOpen() ||
      this.activeSnippetSession() !== null
    ) {
      return;
    }
    this.ghostDismissed.set(false);
    const delay = Math.max(0, Math.min(2_000, this.inlineCompletionDelayMs()));
    this.ghostDebounceTimer = setTimeout(() => {
      this.ghostDebounceTimer = null;
      void this.fetchInlineCompletions();
    }, delay);
  }

  private async fetchInlineCompletions(): Promise<void> {
    if (
      this.destroyed ||
      !this.intelligence.provideInlineCompletionsAsync ||
      !this.inlineCompletionEnabled() ||
      this.largeFileMode() ||
      this.readOnly() ||
      !this.editorFocused() ||
      this.completionOpen() ||
      this.activeSnippetSession() !== null
    ) {
      return;
    }
    const buf = this.activeBuffer();
    const frame = this.primaryFrame();
    if (!buf || !frame) {
      return;
    }

    const caretAtStart: EditorPosition = {
      line: frame.caret.line,
      column: frame.caret.column,
    };
    const fullText = await this.ensureIntelligenceText(true);
    if (
      this.destroyed ||
      this.activeBufferId() !== buf.id ||
      this.completionOpen() ||
      this.activeSnippetSession() !== null ||
      this.ghostDismissed()
    ) {
      return;
    }

    const { prefix, suffix } = extractPrefixAndSuffixAtPosition(fullText, caretAtStart);
    const requestId = `inline-${++this.ghostRequestSeq}`;
    const controller = new AbortController();
    this.cancelPendingInlineCompletion();
    this.ghostAbortController = controller;
    this.ghostActiveRequestId = requestId;

    const openTabs: {
      readonly path: string;
      readonly language: string;
      readonly header: string;
    }[] = [];
    for (const other of this.buffers()
      .filter((o) => o.id !== buf.id && !o.truncated)
      .slice(0, 3)) {
      let header = other.title;
      try {
        const otherText = await this.backend.getBufferText(other.id);
        const snippet = otherText.split('\n').slice(0, 12).join('\n').slice(0, 400).trim();
        if (snippet.length > 0) {
          header = snippet;
        }
      } catch {
        // Keep title fallback.
      }
      openTabs.push({
        path: other.path ?? other.title,
        language: other.language,
        header,
      });
    }

    const imports = fullText
      .split('\n')
      .slice(0, 80)
      .map((l) => l.trim())
      .filter(
        (l) =>
          l.startsWith('import ') ||
          l.startsWith('use ') ||
          l.startsWith('pub use ') ||
          l.startsWith('from '),
      )
      .slice(0, 16);

    const req: EditorInlineCompletionRequest = {
      requestId,
      bufferId: buf.id,
      filePath: buf.path ?? buf.title,
      language: frame.language,
      text: fullText,
      prefix,
      suffix,
      position: caretAtStart,
      multiline: true,
      maxCandidates: 3,
      openTabs,
      imports,
    };

    try {
      const items = await this.intelligence.provideInlineCompletionsAsync(req, controller.signal);
      if (
        controller.signal.aborted ||
        this.destroyed ||
        this.ghostActiveRequestId !== requestId ||
        this.activeBufferId() !== buf.id ||
        this.completionOpen() ||
        this.activeSnippetSession() !== null ||
        this.ghostDismissed()
      ) {
        return;
      }
      const latestFrame = this.primaryFrame();
      if (
        !latestFrame ||
        latestFrame.caret.line !== caretAtStart.line ||
        latestFrame.caret.column !== caretAtStart.column
      ) {
        return;
      }
      const valid = items.filter((item) => item.text.trim().length > 0);
      this.ghostCandidates.set(valid);
      this.ghostCandidateIndex.set(0);
      this.ghostAnchorBufferId.set(valid.length > 0 ? buf.id : null);
      this.ghostAnchorPosition.set(valid.length > 0 ? caretAtStart : null);
    } catch {
      // Never disrupt typing when an inline completion request fails or aborts.
    } finally {
      if (this.ghostActiveRequestId === requestId) {
        this.ghostActiveRequestId = null;
        this.ghostAbortController = null;
      }
    }
  }

  private insertInlineGhostText(
    text: string,
    pane: EditorViewId = 'primary',
  ): Promise<ViewportFrame | null> {
    return new Promise((resolve) => {
      void this.enqueueEdit(async () => {
        const id = this.bufferIdForPane(pane);
        if (!id || !this.guardWritable()) {
          resolve(null);
          return;
        }
        const viewId = this.viewIdForPane(pane);
        const frame = await this.backend.insertText(id, text, viewId);
        this.applyMutatedFrame(pane, id, frame);
        if (pane === 'primary') {
          await this.syncActiveBufferText();
        }
        resolve(frame);
      });
    });
  }

  async acceptInlineCompletion(pane: EditorViewId = 'primary'): Promise<boolean> {
    const ghost = pane === 'primary' ? this.activeGhostText() : null;
    if (!ghost || !this.guardWritable()) {
      return false;
    }
    this.clearGhostCompletion(false);
    await this.insertInlineGhostText(ghost, pane);
    return true;
  }

  async acceptInlineWord(pane: EditorViewId = 'primary'): Promise<boolean> {
    const ghost = pane === 'primary' ? this.activeGhostText() : null;
    if (!ghost || !this.guardWritable()) {
      return false;
    }
    const { accepted, remaining } = extractNextInlineWord(ghost);
    if (!accepted) {
      return false;
    }
    const currentCandidates = this.ghostCandidates();
    const activeCandidate = this.activeGhostCandidate();
    this.cancelPendingInlineCompletion();

    const frame = await this.insertInlineGhostText(accepted, pane);
    if (!frame) {
      this.clearGhostCompletion(false);
      return false;
    }

    if (remaining.trim().length > 0) {
      const bufId = this.activeBufferId();
      const updated =
        currentCandidates.length > 0
          ? sliceInlineCandidatesOnTypedText(currentCandidates, accepted)
          : activeCandidate
            ? [{ ...activeCandidate, text: remaining, displayText: remaining, fromCache: true }]
            : [{ text: remaining, displayText: remaining, fromCache: true }];
      if (updated.length > 0 && bufId) {
        this.ghostCandidates.set(updated);
        this.ghostCandidateIndex.set(0);
        this.ghostAnchorBufferId.set(bufId);
        this.ghostAnchorPosition.set({ line: frame.caret.line, column: frame.caret.column });
        this.ghostDismissed.set(false);
      } else {
        this.clearGhostCompletion(false);
      }
    } else {
      this.clearGhostCompletion(false);
    }
    return true;
  }

  async acceptInlineLine(pane: EditorViewId = 'primary'): Promise<boolean> {
    const ghost = pane === 'primary' ? this.activeGhostText() : null;
    if (!ghost || !this.guardWritable()) {
      return false;
    }
    const { accepted, remaining } = extractFirstInlineLine(ghost);
    if (!accepted) {
      return false;
    }
    const currentCandidates = this.ghostCandidates();
    const activeCandidate = this.activeGhostCandidate();
    this.cancelPendingInlineCompletion();

    const frame = await this.insertInlineGhostText(accepted, pane);
    if (!frame) {
      this.clearGhostCompletion(false);
      return false;
    }

    if (remaining.trim().length > 0) {
      const bufId = this.activeBufferId();
      const updated =
        currentCandidates.length > 0
          ? sliceInlineCandidatesOnTypedText(currentCandidates, accepted)
          : activeCandidate
            ? [{ ...activeCandidate, text: remaining, displayText: remaining, fromCache: true }]
            : [{ text: remaining, displayText: remaining, fromCache: true }];
      if (updated.length > 0 && bufId) {
        this.ghostCandidates.set(updated);
        this.ghostCandidateIndex.set(0);
        this.ghostAnchorBufferId.set(bufId);
        this.ghostAnchorPosition.set({ line: frame.caret.line, column: frame.caret.column });
        this.ghostDismissed.set(false);
      } else {
        this.clearGhostCompletion(false);
      }
    } else {
      this.clearGhostCompletion(false);
    }
    return true;
  }

  nextInlineCompletion(): boolean {
    const candidates = this.ghostCandidates();
    if (candidates.length <= 1 || !this.activeGhostText()) {
      return false;
    }
    this.ghostCandidateIndex.update((i) => (i + 1) % candidates.length);
    return true;
  }

  prevInlineCompletion(): boolean {
    const candidates = this.ghostCandidates();
    if (candidates.length <= 1 || !this.activeGhostText()) {
      return false;
    }
    this.ghostCandidateIndex.update((i) => (i - 1 + candidates.length) % candidates.length);
    return true;
  }

  dismissInlineCompletion(): boolean {
    const hadGhost = Boolean(this.activeGhostText() || this.ghostActiveRequestId);
    this.clearGhostCompletion(true);
    return hadGhost;
  }

  resetHippieSession(): void {
    if (this.activeHippieSession() !== null) {
      this.activeHippieSession.set(null);
    }
  }

  toggleCompletionDocs(): void {
    this.completionDocsVisible.update((v) => !v);
  }

  onCompletionIndexChange(index: number): void {
    const len = this.completionItems().length;
    if (len === 0) return;
    this.completionIndex.set(Math.max(0, Math.min(len - 1, index)));
  }

  private cancelAutoPopupTimer(): void {
    if (this.autoPopupTimer !== null) {
      clearTimeout(this.autoPopupTimer);
      this.autoPopupTimer = null;
    }
  }

  private isInsideCommentOrString(frame: ViewportFrame, caret: EditorPosition): boolean {
    const rowIdx = frame.lines.findIndex((l) => l.lineNumber === caret.line);
    if (rowIdx < 0) return false;
    const spans = frame.spans[rowIdx] ?? [];
    const col0 = Math.max(0, caret.column - 2);
    for (const span of spans) {
      if (col0 >= span.startCol && col0 < span.endCol) {
        return span.tokenKind === 'comment' || span.tokenKind === 'string';
      }
    }
    return false;
  }

  private scheduleCompletionItemResolve(index: number): void {
    if (this.completionResolveTimer !== null) {
      clearTimeout(this.completionResolveTimer);
      this.completionResolveTimer = null;
    }
    const items = this.completionItems();
    const target = items[index];
    if (!target || !target.needsResolve || !this.intelligence.resolveCompletionItem) {
      return;
    }
    const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;
    const seq = this.completionQuerySeq;
    this.completionResolveTimer = setTimeout(() => {
      this.completionResolveTimer = null;
      void this.intelligence.resolveCompletionItem?.(target, filePath).then((resolved) => {
        if (this.destroyed || !this.completionOpen() || seq !== this.completionQuerySeq) {
          return;
        }
        this.completionRawItems = this.completionRawItems.map((it) =>
          it.label === target.label && it.kind === target.kind ? resolved : it,
        );
        this.completionItems.update((list) =>
          list.map((it) =>
            it.label === target.label && it.kind === target.kind
              ? { ...resolved, matchIndices: it.matchIndices }
              : it,
          ),
        );
      });
    }, 80);
  }

  private filterCompletionItemsLocally(
    language: LanguageId,
    wordPrefix: string,
    rawItems: readonly EditorCompletionItem[],
  ): readonly EditorCompletionItem[] {
    const disabledSet = new Set(this.disabledPostfixIds());
    const langPrefix =
      language === 'typeScript' || language === 'javaScript'
        ? 'ts'
        : language === 'rust'
          ? 'rust'
          : language === 'python'
            ? 'python'
            : language === 'java'
              ? 'java'
              : language;
    const enabledItems =
      disabledSet.size > 0
        ? rawItems.filter(
            (item) =>
              item.replaceStartCol === undefined || !disabledSet.has(`${langPrefix}:${item.label}`),
          )
        : rawItems;
    const hasPostfix = enabledItems.some((item) => item.replaceStartCol !== undefined);
    const ranked = this.clientFrecency.rankItems(language, wordPrefix, enabledItems, {
      caseSensitivity: this.completionCaseSensitivity(),
      sortByFrecency: this.sortByFrecency(),
      filterNonMatching: wordPrefix.length > 0 && !hasPostfix,
      limit: 120,
    });
    return ranked;
  }

  private refreshOpenCompletionAfterEdit(frame: ViewportFrame, deletedChar: boolean): void {
    if (!this.completionOpen()) {
      return;
    }
    if (frame.caret.line !== this.completionAnchorLine) {
      this.closeCompletionPopup();
      return;
    }
    const curRow = frame.lines.find((l) => l.lineNumber === frame.caret.line);
    const lineText = curRow?.text ?? '';
    const relCol = Math.max(0, frame.caret.column - 1 - frame.firstCol);
    const before = lineText.slice(0, relCol);
    const wordMatch = /([A-Za-z0-9_$]*)$/.exec(before);
    const wordPrefix = wordMatch?.[1] ?? '';

    if (frame.caret.column < this.completionAnchorCol) {
      if (deletedChar && wordPrefix.length > 0) {
        void this.triggerCompletions({ triggerKind: 3 });
      } else {
        this.closeCompletionPopup();
      }
      return;
    }

    if (deletedChar && wordPrefix.length === 0 && !before.endsWith('.') && !before.endsWith(':')) {
      this.closeCompletionPopup();
      return;
    }

    const filtered = this.filterCompletionItemsLocally(
      frame.language,
      wordPrefix,
      this.completionRawItems,
    );
    if (filtered.length === 0) {
      if (this.completionIsIncomplete) {
        void this.triggerCompletions({ triggerKind: 3 });
      } else {
        this.closeCompletionPopup();
      }
      return;
    }
    this.completionItems.set(filtered);
    this.completionIndex.set(0);

    if (
      this.completionIsIncomplete ||
      (deletedChar && wordPrefix.length < this.completionAnchorPrefixLen)
    ) {
      void this.triggerCompletions({ triggerKind: 3 });
    }
  }

  async triggerSmartCompletions(): Promise<void> {
    const secondInvocation = this.completionOpen() && this.completionSmartMode();
    await this.triggerCompletions({
      triggerKind: 1,
      smartMode: true,
      secondInvocation,
    });
  }

  async completeCurrentStatement(): Promise<boolean> {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame || !this.guardWritable()) return false;
    this.closeCompletionPopup();
    this.resetHippieSession();
    this.dismissSnippetSession();

    const text = await this.ensureIntelligenceText(true);
    const edit = this.intelligence.completeCurrentStatement
      ? await this.intelligence.completeCurrentStatement(
          text,
          frame.language,
          frame.caret,
          frame.indentStyle,
        )
      : completeCurrentStatementClient(text, frame.language, frame.caret, frame.indentStyle);
    if (!edit || !edit.changed || edit.edits.length === 0) {
      return false;
    }

    let nextFrame: ViewportFrame;
    if (this.backend.applyBatchEdits) {
      nextFrame = await this.backend.applyBatchEdits(id, edit.edits, edit.edits.length - 1);
    } else {
      const first = edit.edits[0]!;
      nextFrame = await this.backend.replaceRange(id, first.start, first.end, first.newText);
    }
    nextFrame = await this.backend.setCaret(id, edit.nextCaret);
    this.primaryFrame.set(nextFrame);
    this.promotePreviewTab(id);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    this.focusImeInput();
    return true;
  }

  async triggerHippieCompletion(direction: 1 | -1 = 1): Promise<boolean> {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame || !this.guardWritable()) return false;
    this.closeCompletionPopup();

    const existing = this.activeHippieSession();
    if (
      existing &&
      existing.bufferId === id &&
      existing.candidates.length > 0 &&
      existing.currentEnd.line === frame.caret.line &&
      existing.currentEnd.column === frame.caret.column
    ) {
      const len = existing.candidates.length;
      const nextIdx = (existing.activeIndex + direction + len) % len;
      const nextWord = existing.candidates[nextIdx]!.word;
      // Undo previous cycle insertion so a single Undo always restores the original prefix
      await this.backend.undo(id);
      const replaceEnd: EditorPosition = {
        line: existing.replaceStart.line,
        column: existing.replaceStart.column + existing.prefix.length,
      };
      let nextFrame = await this.backend.replaceRange(
        id,
        existing.replaceStart,
        replaceEnd,
        nextWord,
      );
      const nextCaret: EditorPosition = {
        line: existing.replaceStart.line,
        column: existing.replaceStart.column + nextWord.length,
      };
      nextFrame = await this.backend.setCaret(id, nextCaret);
      this.activeHippieSession.set({
        ...existing,
        currentEnd: nextCaret,
        activeIndex: nextIdx,
      });
      this.primaryFrame.set(nextFrame);
      await this.syncActiveBufferText();
      this.focusImeInput();
      return true;
    }

    const activeText = await this.ensureIntelligenceText(true);
    const otherBuffers: [string, string][] = [];
    for (const buf of this.buffers()) {
      if (buf.id === id) continue;
      try {
        const bufText = await this.backend.getBufferText(buf.id);
        if (bufText) {
          otherBuffers.push([buf.id, bufText]);
        }
      } catch {
        // Ignore unreadable/closed tab during hippie scan
      }
    }

    const result = this.intelligence.provideHippieCandidates
      ? await this.intelligence.provideHippieCandidates(activeText, frame.caret, otherBuffers)
      : collectHippieCandidatesClient(activeText, frame.caret, otherBuffers, 64);

    if (!result || result.candidates.length === 0) {
      this.resetHippieSession();
      return false;
    }

    const initialIdx = direction > 0 ? 0 : result.candidates.length - 1;
    const chosenWord = result.candidates[initialIdx]!.word;
    let nextFrame = await this.backend.replaceRange(
      id,
      result.replaceStart,
      result.replaceEnd,
      chosenWord,
    );
    const nextCaret: EditorPosition = {
      line: result.replaceStart.line,
      column: result.replaceStart.column + chosenWord.length,
    };
    nextFrame = await this.backend.setCaret(id, nextCaret);
    this.activeHippieSession.set({
      bufferId: id,
      prefix: result.prefix,
      replaceStart: result.replaceStart,
      currentEnd: nextCaret,
      candidates: result.candidates,
      activeIndex: initialIdx,
    });
    this.primaryFrame.set(nextFrame);
    this.promotePreviewTab(id);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    this.focusImeInput();
    return true;
  }

  async triggerCompletions(options?: EditorCompletionRequestOptions): Promise<void> {
    this.cancelAutoPopupTimer();
    this.resetHippieSession();
    const frame = this.primaryFrame();
    if (!frame) return;
    const reqSeq = ++this.completionQuerySeq;
    // For automatic typing popups when LSP/viewport context is available, derive line-aligned
    // text from the current ViewportFrame instead of issuing a full-document `editor_get_text` IPC.
    const canUseViewportContext =
      options?.triggerKind === 1 &&
      !options?.smartMode &&
      !this.activeBufferFullText() &&
      Boolean(this.intelligence.provideCompletionList) &&
      frame.firstCol === 0 &&
      (frame.foldedLineStarts?.length ?? 0) === 0 &&
      frame.lines.length > 0;
    const text = canUseViewportContext
      ? '\n'.repeat(Math.max(0, frame.firstLine - 1)) + frame.lines.map((l) => l.text).join('\n')
      : await this.ensureIntelligenceText(true);
    const curLine = text.split('\n')[frame.caret.line - 1] ?? '';
    const before = curLine.slice(0, frame.caret.column - 1);
    const prefixMatch = /([@A-Za-z0-9_$.]*)$/.exec(before);
    const prefix = prefixMatch?.[1] ?? '';
    const wordMatch = /([A-Za-z0-9_$]*)$/.exec(before);
    const wordPrefix = wordMatch?.[1] ?? '';
    const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;

    let rawItems: readonly EditorCompletionItem[];
    let isIncomplete = false;
    let smartMode = Boolean(options?.smartMode);
    let expectedTypeName: string | null = null;
    let smartFallbackMessage: string | null = null;
    let isPathCompletion = false;

    if (this.intelligence.provideCompletionList) {
      const result = await this.intelligence.provideCompletionList(
        text,
        frame.language,
        frame.caret,
        prefix,
        filePath,
        options,
      );
      rawItems = result.items;
      isIncomplete = result.isIncomplete;
      smartMode = result.smartMode ?? smartMode;
      expectedTypeName = result.expectedTypeName ?? null;
      smartFallbackMessage = result.smartFallbackMessage ?? null;
      isPathCompletion = Boolean(result.isPathCompletion);
    } else {
      const pathCtx = detectPathCompletionContext(text, frame.language, frame.caret);
      if (pathCtx && this.intelligence.providePathCompletions) {
        const pathItems = await this.intelligence.providePathCompletions(
          text,
          frame.language,
          frame.caret,
          filePath,
        );
        if (pathItems.length > 0) {
          rawItems = pathItems;
          isPathCompletion = true;
        } else {
          rawItems = await this.intelligence.provideCompletions(
            text,
            frame.language,
            frame.caret,
            prefix,
            filePath,
            options,
          );
        }
      } else {
        rawItems = await this.intelligence.provideCompletions(
          text,
          frame.language,
          frame.caret,
          prefix,
          filePath,
          options,
        );
      }

      if (smartMode && !isPathCompletion) {
        let hint = this.intelligence.analyzeExpectedType
          ? await this.intelligence.analyzeExpectedType(text, frame.language, frame.caret)
          : analyzeExpectedTypeClient(text, frame.language, frame.caret);
        if (hint && hint.contextKind === 'callArgument' && !hint.typeName) {
          const sig = await this.intelligence.provideSignatureHelp(
            text,
            frame.language,
            frame.caret,
            filePath,
          );
          hint = enrichExpectedTypeFromSignatureHelp(hint, sig);
        }
        if (hint) {
          expectedTypeName =
            hint.typeName ??
            (hint.isBooleanContext
              ? frame.language === 'rust'
                ? 'bool'
                : 'boolean'
              : hint.isNumericContext
                ? 'number'
                : null);
          const filteredSmart = applySmartTypeMatching(
            rawItems,
            hint,
            true,
            Boolean(options?.secondInvocation),
          );
          rawItems = filteredSmart.items;
          smartFallbackMessage = filteredSmart.fallbackMessage ?? null;
        }
      }
    }

    if (this.destroyed || reqSeq !== this.completionQuerySeq) {
      return;
    }

    this.completionRawItems = rawItems;
    this.completionIsIncomplete = isIncomplete;
    this.completionAnchorLine = frame.caret.line;
    this.completionAnchorCol = Math.max(1, frame.caret.column - wordPrefix.length);
    this.completionAnchorPrefixLen = wordPrefix.length;
    this.completionSmartMode.set(smartMode);
    this.completionExpectedTypeLabel.set(expectedTypeName);
    this.completionSmartFallbackMessage.set(smartFallbackMessage);

    const ranked = isPathCompletion
      ? rawItems
      : this.filterCompletionItemsLocally(frame.language, wordPrefix, rawItems);
    this.completionItems.set(ranked);
    this.completionIndex.set(0);
    if (ranked.length > 0) {
      this.cancelPendingInlineCompletion();
    }
    this.completionOpen.set(ranked.length > 0);
  }

  async acceptCompletion(
    item: EditorCompletionItem,
    mode: 'insert' | 'replace' = 'insert',
  ): Promise<void> {
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame || !this.guardWritable()) return;
    this.closeCompletionPopup();

    const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;
    let resolved = item;
    if (item.needsResolve && this.intelligence.resolveCompletionItem) {
      try {
        resolved = await Promise.race([
          this.intelligence.resolveCompletionItem(item, filePath),
          new Promise<EditorCompletionItem>((resolve) => setTimeout(() => resolve(item), 250)),
        ]);
      } catch {
        resolved = item;
      }
    }

    const fullText = await this.ensureIntelligenceText(true);
    const lines = fullText.split('\n');
    const curLine = lines[frame.caret.line - 1] ?? '';
    const lineScalars = Array.from(curLine);
    const col0 = Math.max(0, Math.min(frame.caret.column - 1, lineScalars.length));
    const before = lineScalars.slice(0, col0).join('');
    const after = lineScalars.slice(col0).join('');
    const leftWordLen = Array.from(/([A-Za-z0-9_$]*)$/.exec(before)?.[1] ?? '').length;
    const rightWordLen = Array.from(/^([A-Za-z0-9_$]*)/.exec(after)?.[1] ?? '').length;

    let primaryStart: EditorPosition;
    let primaryEnd: EditorPosition;
    let primaryText = resolved.insertText;
    let primaryUtf16 = false;

    if (resolved.textEdit) {
      primaryUtf16 = Boolean(resolved.textEdit.utf16Columns);
      primaryText = resolved.isSnippet ? resolved.insertText : resolved.textEdit.newText;
      if (resolved.textEdit.kind === 'insertReplace') {
        const chosenRange =
          mode === 'replace' ? resolved.textEdit.replace : resolved.textEdit.insert;
        primaryStart = chosenRange.start;
        primaryEnd = chosenRange.end;
      } else {
        primaryStart = resolved.textEdit.range.start;
        primaryEnd = resolved.textEdit.range.end;
        if (
          mode === 'replace' &&
          rightWordLen > 0 &&
          primaryEnd.line === frame.caret.line &&
          primaryEnd.column <= frame.caret.column
        ) {
          primaryEnd = {
            line: frame.caret.line,
            column: frame.caret.column + rightWordLen,
          };
          primaryUtf16 = false;
        }
      }
    } else if (resolved.replaceStartCol !== undefined) {
      primaryStart = { line: frame.caret.line, column: Math.max(1, resolved.replaceStartCol) };
      primaryEnd = frame.caret;
    } else {
      const startCol = Math.max(1, frame.caret.column - leftWordLen);
      const endCol = mode === 'replace' ? frame.caret.column + rightWordLen : frame.caret.column;
      primaryStart = { line: frame.caret.line, column: startCol };
      primaryEnd = { line: frame.caret.line, column: endCol };
    }

    const batchEdits: BatchTextEdit[] = [];

    if (resolved.additionalTextEdits && resolved.additionalTextEdits.length > 0) {
      for (const extra of resolved.additionalTextEdits) {
        batchEdits.push({
          start: extra.start,
          end: extra.end,
          newText: extra.newText,
          utf16Columns: extra.utf16Columns,
        });
      }
    } else if (resolved.autoImport && !fullText.includes(resolved.autoImport.trim())) {
      const importLine = resolved.autoImport.endsWith('\n')
        ? resolved.autoImport
        : `${resolved.autoImport}\n`;
      const insertLine = findSmartImportInsertLine(lines, frame.language);
      batchEdits.push({
        start: { line: insertLine, column: 1 },
        end: { line: insertLine, column: 1 },
        newText: importLine,
      });
    }

    const primaryIndex = batchEdits.length;
    const isSnippetInsert = Boolean(resolved.isSnippet);
    let parsedSnippet: ReturnType<typeof parseSnippetClient> | null = null;
    if (isSnippetInsert) {
      const startLineText = lines[primaryStart.line - 1] ?? '';
      const baseIndent = /^[\t ]*/.exec(startLineText)?.[0] ?? '';
      parsedSnippet = parseSnippetClient(
        primaryText,
        {
          baseIndent,
          filePath: filePath ?? null,
          currentLine: startLineText,
          selectedText: '',
        },
        frame.indentStyle,
      );
      primaryText = parsedSnippet.expandedText;
    }

    batchEdits.push({
      start: primaryStart,
      end: primaryEnd,
      newText: primaryText,
      utf16Columns: primaryUtf16,
    });

    // Compute shifted insert origin when additionalTextEdits (e.g. auto-imports) insert lines above primaryStart.
    let lineDeltaBeforePrimary = 0;
    for (let i = 0; i < primaryIndex; i += 1) {
      const extra = batchEdits[i]!;
      if (extra.end.line <= primaryStart.line) {
        const removedLines = Math.max(0, extra.end.line - extra.start.line);
        const addedLines = (extra.newText.match(/\n/g) ?? []).length;
        lineDeltaBeforePrimary += addedLines - removedLines;
      }
    }
    const effectiveInsertOrigin: EditorPosition = {
      line: Math.max(1, primaryStart.line + lineDeltaBeforePrimary),
      column: primaryStart.column,
    };

    let nextFrame = this.backend.applyBatchEdits
      ? await this.backend.applyBatchEdits(id, batchEdits, primaryIndex)
      : await this.backend.replaceRange(id, primaryStart, primaryEnd, primaryText);

    if (parsedSnippet) {
      const session = buildActiveSnippetSession(effectiveInsertOrigin, parsedSnippet);
      if (session) {
        this.activeSnippetSession.set(session);
        this.snippetChoiceIndex.set(0);
        const firstRange = session.groups[0]?.ranges[0];
        if (firstRange) {
          nextFrame =
            comparePositions(firstRange.start, firstRange.end) !== 0
              ? await this.backend.setSelection(id, firstRange.start, firstRange.end)
              : await this.backend.setCaret(id, firstRange.start);
        }
      } else {
        this.dismissSnippetSession();
        const finalStop = parsedSnippet.tabstops.find((t) => t.index === 0)?.ranges[0];
        if (finalStop) {
          const finalPos = advancePositionByTextOffset(
            effectiveInsertOrigin,
            parsedSnippet.expandedText,
            finalStop.startOffset,
          );
          nextFrame = await this.backend.setCaret(id, finalPos);
        }
      }
    } else {
      this.dismissSnippetSession();
    }

    this.clientFrecency.recordSelection(frame.language, resolved.label);
    this.intelligence.recordCompletionSelection?.(frame.language, resolved.label);

    this.primaryFrame.set(nextFrame);
    this.promotePreviewTab(id);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    this.focusImeInput();

    // Selecting a directory in File-Path Completion appends `/` and keeps popup open for the next level
    if (resolved.kind === 'folder' && primaryText.endsWith('/')) {
      void this.triggerCompletions({ triggerKind: 2, triggerCharacter: '/' });
    }
  }

  dismissSnippetSession(): void {
    this.activeSnippetSession.set(null);
    this.snippetChoiceIndex.set(0);
  }

  snippetTabstopRectsForLine(lineNumber: number): readonly {
    readonly startCol: number;
    readonly widthCols: number;
    readonly active: boolean;
  }[] {
    const session = this.activeSnippetSession();
    const frame = this.primaryFrame();
    if (!session || !frame) return [];
    const firstCol = frame.firstCol;
    const out: { startCol: number; widthCols: number; active: boolean }[] = [];
    for (let gIdx = 0; gIdx < session.groups.length; gIdx += 1) {
      const group = session.groups[gIdx]!;
      const isActive = gIdx === session.activeGroupIdx;
      if (group.index === 0 && !isActive) continue;
      for (const range of group.ranges) {
        if (lineNumber < range.start.line || lineNumber > range.end.line) continue;
        const startCol = Math.max(
          0,
          (lineNumber === range.start.line ? range.start.column - 1 : 0) - firstCol,
        );
        const endCol =
          lineNumber === range.end.line
            ? Math.max(startCol, range.end.column - 1 - firstCol)
            : startCol + 1;
        out.push({
          startCol,
          widthCols: Math.max(0.25, endCol - startCol),
          active: isActive,
        });
      }
    }
    return out;
  }

  async advanceSnippetTabstop(delta: 1 | -1): Promise<boolean> {
    const session = this.activeSnippetSession();
    const id = this.activeBufferId();
    if (!session || !id) return false;
    const nextIdx = session.activeGroupIdx + delta;
    if (nextIdx < 0) {
      return false;
    }
    if (nextIdx >= session.groups.length) {
      this.dismissSnippetSession();
      return false;
    }
    const targetGroup = session.groups[nextIdx]!;
    const targetRange = targetGroup.ranges[0];
    if (!targetRange) {
      this.dismissSnippetSession();
      return false;
    }

    const nextFrame =
      comparePositions(targetRange.start, targetRange.end) !== 0
        ? await this.backend.setSelection(id, targetRange.start, targetRange.end)
        : await this.backend.setCaret(id, targetRange.start);
    this.primaryFrame.set(nextFrame);
    this.ensureCaretVisible(nextFrame.caret.line, nextFrame.caret.column, 'primary');

    if (targetGroup.index === 0) {
      this.dismissSnippetSession();
    } else {
      this.activeSnippetSession.set({
        ...session,
        activeGroupIdx: nextIdx,
      });
      this.snippetChoiceIndex.set(0);
    }
    this.focusImeInput();
    return true;
  }

  async acceptSnippetChoice(choice: string): Promise<void> {
    const session = this.activeSnippetSession();
    const id = this.activeBufferId();
    if (!session || !id || !this.guardWritable()) return;
    const fullText = await this.ensureIntelligenceText(true);
    const replaced = replaceActiveTabstopText(session, fullText, choice);
    if (replaced.edits.length === 0) return;

    const frame = this.backend.applyBatchEdits
      ? await this.backend.applyBatchEdits(id, replaced.edits, replaced.primaryIndex)
      : await this.backend.replaceRange(
          id,
          replaced.edits[0]!.start,
          replaced.edits[0]!.end,
          replaced.edits[0]!.newText,
        );
    this.activeSnippetSession.set(replaced.nextSession);
    this.applyMutatedFrame('primary', id, frame);
    await this.syncActiveBufferText();
    await this.advanceSnippetTabstop(1);
  }

  async triggerHoverAtCaret(): Promise<void> {
    const frame = this.primaryFrame();
    if (!frame) return;
    const text = await this.ensureIntelligenceText();
    const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;
    const card = await this.intelligence.provideHover(text, frame.language, frame.caret, filePath);
    this.hoverCard.set(card);
  }

  async toggleCodeActions(): Promise<void> {
    if (this.codeActionsOpen()) {
      this.codeActionsOpen.set(false);
      return;
    }
    const frame = this.primaryFrame();
    if (!frame) return;
    const text = await this.ensureIntelligenceText();
    const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;
    const actions = await this.intelligence.provideCodeActions(
      text,
      frame.language,
      frame.caret,
      filePath,
    );
    const spellActions: EditorCodeActionItem[] = [];
    if (this.spellcheckEnabled()) {
      const issue = this.activeSpellIssues().find(
        (s) =>
          s.lineNumber === frame.caret.line &&
          frame.caret.column >= s.startCol &&
          frame.caret.column <= s.endCol,
      );
      if (issue) {
        for (const sug of issue.suggestions.slice(0, 4)) {
          spellActions.push({
            id: `spell.replace:${issue.word}:${sug}`,
            title: `Spelling: Replace "${issue.word}" with "${sug}"`,
            category: 'quickfix',
            replacement: {
              start: { line: issue.lineNumber, column: issue.startCol },
              end: { line: issue.lineNumber, column: issue.endCol },
              text: sug,
            },
          });
        }
        spellActions.push({
          id: `spell.add-word:${issue.word}`,
          title: `Spelling: Add "${issue.word}" to dictionary`,
          category: 'quickfix',
        });
        spellActions.push({
          id: `spell.ignore-word:${issue.word}`,
          title: `Spelling: Ignore "${issue.word}" in this buffer`,
          category: 'quickfix',
        });
      }
    }
    const merged = [...spellActions, ...actions];
    this.activeCodeActions.set(merged);
    this.codeActionsOpen.set(merged.length > 0);
  }

  async applyCodeAction(action: EditorCodeActionItem): Promise<void> {
    this.codeActionsOpen.set(false);
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    if (!id || !frame) return;

    if (action.workspaceEdit) {
      if (!this.guardWritable()) return;
      await this.applyWorkspaceEditPayload(id, action.workspaceEdit);
      return;
    }

    if (action.replacement) {
      if (!this.guardWritable()) return;
      let nextFrame = await this.backend.replaceRange(
        id,
        action.replacement.start,
        action.replacement.end,
        action.replacement.text,
      );
      if (action.id === 'source.create-jsdoc') {
        const firstLineIndent = /^[\t ]*/.exec(action.replacement.text)?.[0] ?? '';
        nextFrame = await this.backend.setCaret(id, {
          line: action.replacement.start.line + 1,
          column: firstLineIndent.length + 4,
        });
      }
      this.primaryFrame.set(nextFrame);
      this.promotePreviewTab(id);
      await this.refreshBufferList();
      await this.syncActiveBufferText();
      if (action.id === 'source.create-jsdoc') {
        this.focusImeInput();
      }
      return;
    }

    if (action.id.startsWith('spell.add-word:')) {
      const word = action.id.slice('spell.add-word:'.length);
      if (this.backend.addSpellWord) {
        await this.backend.addSpellWord(word);
      }
      this.activeSpellIssues.update((list) =>
        list.filter((i) => i.word.toLowerCase() !== word.toLowerCase()),
      );
      this.announcePolite(`Added ${word} to dictionary`);
      return;
    }

    if (action.id.startsWith('spell.ignore-word:')) {
      const word = action.id.slice('spell.ignore-word:'.length);
      if (this.backend.ignoreSpellWord) {
        await this.backend.ignoreSpellWord(id, word);
      }
      this.activeSpellIssues.update((list) =>
        list.filter((i) => i.word.toLowerCase() !== word.toLowerCase()),
      );
      this.announcePolite(`Ignored ${word} in current buffer`);
      return;
    }

    if (action.id === 'refactor.rename') {
      this.openInlineRename();
      return;
    }

    if (action.id === 'refactor.extract-const') {
      if (!this.guardWritable()) return;
      await this.extractSelectionToConstant(id, frame);
      return;
    }

    if (action.id === 'source.organize-imports') {
      if (!this.guardWritable()) return;
      await this.optimizeImportsActiveBuffer();
      return;
    }

    if (action.id === 'source.format') {
      if (!this.guardWritable()) return;
      const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? '';
      const fullText = await this.ensureIntelligenceText();
      const lspEdits = this.intelligence.provideFormatEdits
        ? await this.intelligence.provideFormatEdits(fullText, filePath, frame.language)
        : [];
      if (lspEdits.length > 0) {
        await this.applyTextEditsToActiveBuffer(id, lspEdits);
      } else {
        await this.reformatActiveBuffer();
      }
      return;
    }

    if (action.id === 'ai.explain-or-fix') {
      const sel = await this.backend.getSelectedText(id);
      const fullText = await this.ensureIntelligenceText();
      const fallbackLine = fullText.split('\n')[frame.caret.line - 1] ?? '';
      this.aiCodeActionRequested.emit({
        filePath: this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? 'untitled',
        line: frame.caret.line,
        selectedText: sel.text.trim() || fallbackLine.trim(),
        language: frame.language,
      });
    }
  }

  async openPeekDefinition(mode: EditorPeekMode = 'definition'): Promise<void> {
    const frame = this.primaryFrame();
    const buf = this.activeBuffer();
    if (!frame || !buf) return;
    const text = await this.ensureIntelligenceText();
    const locs = await this.intelligence.providePeekLocations(
      text,
      buf.path ?? buf.title,
      frame.caret,
      mode,
    );
    const title =
      mode === 'declaration'
        ? 'Peek Declaration'
        : mode === 'typeDefinition'
          ? 'Peek Type Definition'
          : mode === 'implementation'
            ? 'Peek Implementations'
            : mode === 'references'
              ? 'Peek References'
              : 'Peek Definition / References';
    this.peekTitle.set(title);
    this.peekAnchorLine.set(frame.caret.line);
    this.peekLocations.set(locs);
  }

  onPeekOpenLocation(loc: EditorPeekLocation): void {
    this.peekLocations.set([]);
    this.peekAnchorLine.set(null);
    const active = this.activeBuffer();
    const activePath = (active?.path ?? active?.title ?? '').replace(/\\/g, '/');
    const targetPath = (loc.filePath ?? '').replace(/\\/g, '/');
    if (targetPath && targetPath !== activePath) {
      void this.openFileAt(loc.filePath, loc.line, loc.column);
    } else {
      void this.goToPosition(loc.line, loc.column);
    }
  }

  onCodeLensClick(lens: EditorCodeLens): void {
    if (lens.commandId === 'editor.peekReferences') {
      void this.goToPosition(lens.lineNumber, 1).then(() => this.openPeekDefinition());
    } else {
      this.codeLensActivated.emit(lens);
    }
  }

  openInlineRename(): void {
    const frame = this.primaryFrame();
    if (!frame) return;
    const lineAt = (lineNumber: number): string => {
      const frameLine =
        frame.firstCol === 0
          ? frame.lines.find((l) => l.lineNumber === lineNumber)?.text
          : undefined;
      if (frameLine !== undefined) {
        return frameLine;
      }
      return this.activeBufferFullText().split('\n')[lineNumber - 1] ?? '';
    };
    const sliceScalars = (text: string, startCol1: number, endCol1: number): string => {
      const scalars = Array.from(text);
      const startIdx = Math.max(0, Math.min(startCol1 - 1, scalars.length));
      const endIdx = Math.max(startIdx, Math.min(endCol1 - 1, scalars.length));
      return scalars.slice(startIdx, endIdx).join('');
    };

    const caretLine = lineAt(frame.caret.line);
    const bounds = findWordBoundsAt(caretLine, frame.caret.column);
    const fallbackWord = sliceScalars(caretLine, bounds.startCol, bounds.endCol).trim();
    const filePath = this.activeBuffer()?.path ?? null;

    if (filePath && this.intelligence.prepareRename) {
      void this.intelligence
        .prepareRename(filePath, frame.caret)
        .then((prepared) => {
          if (this.destroyed) return;
          if (!prepared) {
            this.showEditorHint('Symbol cannot be renamed at the current cursor position.');
            return;
          }
          let initialName = prepared.placeholder?.trim() ?? '';
          if (
            !initialName &&
            prepared.range &&
            prepared.range.start.line > 0 &&
            prepared.range.start.line === prepared.range.end.line &&
            prepared.range.end.column > prepared.range.start.column
          ) {
            const rangeLine = lineAt(prepared.range.start.line);
            initialName = sliceScalars(
              rangeLine,
              prepared.range.start.column,
              prepared.range.end.column,
            ).trim();
          }
          if (!initialName && prepared.defaultBehavior) {
            initialName = fallbackWord;
          }
          if (!initialName) {
            this.showEditorHint('Symbol cannot be renamed at the current cursor position.');
            return;
          }
          this.inlineRenameOriginal = initialName;
          this.inlineRenameDraft.set(initialName);
          this.inlineRenameOpen.set(true);
        })
        .catch(() => {
          if (!this.destroyed && fallbackWord) {
            this.inlineRenameOriginal = fallbackWord;
            this.inlineRenameDraft.set(fallbackWord);
            this.inlineRenameOpen.set(true);
          }
        });
      return;
    }

    if (!fallbackWord) return;
    this.inlineRenameOriginal = fallbackWord;
    this.inlineRenameDraft.set(fallbackWord);
    this.inlineRenameOpen.set(true);
  }

  onInlineRenameInput(event: Event): void {
    this.inlineRenameDraft.set((event.target as HTMLInputElement).value);
  }

  async commitInlineRename(event?: Event): Promise<void> {
    event?.preventDefault();
    const id = this.activeBufferId();
    const frame = this.primaryFrame();
    const nextName = this.inlineRenameDraft().trim();
    this.inlineRenameOpen.set(false);
    if (
      !id ||
      !frame ||
      !nextName ||
      nextName === this.inlineRenameOriginal ||
      !this.guardWritable()
    ) {
      this.focusImeInput();
      return;
    }

    const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? '';
    if (this.intelligence.provideRenameEdit && filePath) {
      const fullText = await this.ensureIntelligenceText();
      const wsEdit = await this.intelligence.provideRenameEdit(
        fullText,
        filePath,
        frame.language,
        frame.caret,
        nextName,
      );
      if (
        wsEdit &&
        (Object.keys(wsEdit.changes).length > 0 || (wsEdit.resourceOperations?.length ?? 0) > 0)
      ) {
        await this.applyWorkspaceEditPayload(id, wsEdit);
        this.focusImeInput();
        return;
      }
    }

    const res = await this.backend.replaceAll(id, this.inlineRenameOriginal, nextName, {
      caseSensitive: true,
      wholeWord: true,
      regex: false,
    });
    this.primaryFrame.set(res.frame);
    this.promotePreviewTab(id);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
    this.focusImeInput();
  }

  private async applyTextEditsToActiveBuffer(
    bufferId: string,
    edits: readonly EditorTextEdit[],
  ): Promise<void> {
    if (edits.length === 0) return;
    const sorted = [...edits].sort((a, b) => {
      if (b.start.line !== a.start.line) return b.start.line - a.start.line;
      if (b.start.column !== a.start.column) return b.start.column - a.start.column;
      if (b.end.line !== a.end.line) return b.end.line - a.end.line;
      return b.end.column - a.end.column;
    });
    let latestFrame = this.primaryFrame();
    for (const edit of sorted) {
      latestFrame = await this.backend.replaceRange(bufferId, edit.start, edit.end, edit.newText);
    }
    if (latestFrame) {
      this.primaryFrame.set(latestFrame);
    }
    this.promotePreviewTab(bufferId);
    await this.refreshBufferList();
    await this.syncActiveBufferText();
  }

  private async applyWorkspaceEditPayload(
    activeBufferId: string,
    payload: EditorWorkspaceEditPayload,
  ): Promise<void> {
    const activePath = normalizeEditPath(
      this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? '',
    );
    const localEdits: EditorTextEdit[] = [];
    const remoteChanges: Record<string, readonly EditorTextEdit[]> = {};

    for (const [rawPath, edits] of Object.entries(payload.changes)) {
      if (edits.length === 0) continue;
      if (activePath && normalizeEditPath(rawPath) === activePath) {
        localEdits.push(...edits);
      } else {
        remoteChanges[rawPath] = edits;
      }
    }

    const hasResourceOps = (payload.resourceOperations?.length ?? 0) > 0;
    if (hasResourceOps) {
      this.workspaceEditRequested.emit(payload);
      return;
    }
    if (localEdits.length > 0) {
      await this.applyTextEditsToActiveBuffer(activeBufferId, localEdits);
    }
    if (Object.keys(remoteChanges).length > 0) {
      this.workspaceEditRequested.emit({ changes: remoteChanges, label: payload.label });
    }
  }

  private async extractSelectionToConstant(bufferId: string, frame: ViewportFrame): Promise<void> {
    const fullText = await this.ensureIntelligenceText(true);
    const lines = fullText.split('\n');
    const primaryCaret = frame.carets[0];
    const hasRange =
      primaryCaret &&
      (primaryCaret.anchor.line !== primaryCaret.head.line ||
        primaryCaret.anchor.column !== primaryCaret.head.column);
    const isRust = frame.language === 'rust';
    const declKeyword = isRust ? 'let' : 'const';
    const varName = 'extractedValue';

    if (hasRange && primaryCaret) {
      const [start, end] =
        compareEditorPos(primaryCaret.anchor, primaryCaret.head) <= 0
          ? [primaryCaret.anchor, primaryCaret.head]
          : [primaryCaret.head, primaryCaret.anchor];
      const sel = await this.backend.getSelectedText(bufferId);
      const expr = sel.text.trim();
      if (!expr) return;
      const lineText = lines[start.line - 1] ?? '';
      const indent = /^(\s*)/.exec(lineText)?.[1] ?? '';
      await this.applyTextEditsToActiveBuffer(bufferId, [
        { start, end, newText: varName },
        {
          start: { line: start.line, column: 1 },
          end: { line: start.line, column: 1 },
          newText: `${indent}${declKeyword} ${varName} = ${expr};\n`,
        },
      ]);
      return;
    }

    const lineIdx = Math.max(0, Math.min(lines.length - 1, frame.caret.line - 1));
    const curLine = lines[lineIdx] ?? '';
    const indent = /^(\s*)/.exec(curLine)?.[1] ?? '';
    const trimmed = curLine.trim();
    if (!trimmed) return;
    const rhsMatch = /^(?:return\s+)(.+?);?$/.exec(trimmed);
    const expr = rhsMatch ? rhsMatch[1].trim() : trimmed.replace(/;$/, '');
    const replacement = rhsMatch
      ? `${indent}${declKeyword} ${varName} = ${expr};\n${indent}return ${varName};`
      : `${indent}${declKeyword} ${varName} = ${expr};`;
    await this.applyTextEditsToActiveBuffer(bufferId, [
      {
        start: { line: lineIdx + 1, column: 1 },
        end: { line: lineIdx + 1, column: curLine.length + 1 },
        newText: replacement,
      },
    ]);
  }

  // --- Clipboard & Clipboard History (Prompt 021 & 049) ---

  private bufferIdForPane(pane: EditorViewId): string | null {
    return pane === 'secondary'
      ? (this.secondaryBufferId() ?? this.activeBufferId())
      : this.activeBufferId();
  }

  private viewIdForPane(pane: EditorViewId): EditorViewId {
    if (pane === 'secondary' && this.bufferIdForPane('secondary') === this.activeBufferId()) {
      return 'secondary';
    }
    return 'primary';
  }

  private frameForPane(pane: EditorViewId): ViewportFrame | null {
    return pane === 'secondary' ? this.secondaryFrame() : this.primaryFrame();
  }

  private setFrameForPane(pane: EditorViewId, frame: ViewportFrame): void {
    if (pane === 'secondary') {
      this.secondaryFrame.set(frame);
      if (frame.viewportBrackets !== undefined) {
        this.secondaryBracketSpans.set(frame.viewportBrackets);
      }
      this.secondaryMatchingBracket.set(frame.matchingBracket ?? null);
    } else {
      this.primaryFrame.set(frame);
      if (frame.viewportBrackets !== undefined) {
        this.primaryBracketSpans.set(frame.viewportBrackets);
      }
      this.primaryMatchingBracket.set(frame.matchingBracket ?? null);
      if (frame.vimState) {
        this.vimStatus.set(frame.vimState);
      }
    }
    this.syncTextareaFromFrame(pane, frame);
  }

  async copySelection(pane: EditorViewId = this.activePane()): Promise<void> {
    const id = this.bufferIdForPane(pane);
    if (!id) return;
    const payload = await this.backend.getSelectedText(id, this.viewIdForPane(pane));
    if (payload.text) {
      await this.clipboard.copyText(payload.text, payload.wholeLine);
    }
  }

  async cutSelection(pane: EditorViewId = this.activePane()): Promise<void> {
    await this.enqueueEdit(async () => {
      const id = this.bufferIdForPane(pane);
      if (!id || !this.guardWritable()) return;
      const res = await this.backend.cutSelection(id, this.viewIdForPane(pane));
      if (res.text) {
        await this.clipboard.copyText(res.text, res.wholeLine);
      }
      this.applyMutatedFrame(pane, id, res.frame);
    });
  }

  async pasteFromClipboard(pane: EditorViewId = this.activePane()): Promise<void> {
    await this.enqueueEdit(async () => {
      const id = this.bufferIdForPane(pane);
      if (!id || !this.guardWritable()) return;
      const { text, wholeLine } = await this.clipboard.readText();
      if (!text) return;
      const frame = await this.backend.pasteText(id, text, wholeLine, this.viewIdForPane(pane));
      this.applyMutatedFrame(pane, id, frame);
    });
  }

  async pasteFromHistory(entry: ClipboardHistoryEntry): Promise<void> {
    this.clipboardHistoryOpen.set(false);
    const pane = this.activePane();
    await this.enqueueEdit(async () => {
      const id = this.bufferIdForPane(pane);
      if (!id || !this.guardWritable()) return;
      const frame = await this.backend.pasteText(
        id,
        entry.text,
        entry.wholeLine,
        this.viewIdForPane(pane),
      );
      this.applyMutatedFrame(pane, id, frame);
    });
    this.focusImeInput(pane);
  }

  // --- Pointer / Mouse Selection, Drag Auto-Scroll & Hover (Prompt 021 & 049) ---

  focusImeInput(pane: EditorViewId = 'primary'): void {
    this.activePane.set(pane);
    const el =
      pane === 'secondary'
        ? this.secondaryImeInput()?.nativeElement
        : this.imeInput()?.nativeElement;
    if (!el) return;
    if (typeof document === 'undefined' || document.activeElement !== el) {
      try {
        el.focus({ preventScroll: true });
      } catch {
        el.focus();
      }
    }
    if (typeof document !== 'undefined' && document.activeElement === el) {
      if (pane === 'secondary') {
        this.secondaryFocused.set(true);
      } else {
        this.editorFocused.set(true);
      }
    }
  }

  onImeFocus(pane: EditorViewId = 'primary'): void {
    this.activePane.set(pane);
    if (pane === 'secondary') {
      this.secondaryFocused.set(true);
    } else {
      this.editorFocused.set(true);
    }
  }

  onImeBlur(pane: EditorViewId = 'primary'): void {
    if (pane === 'secondary') {
      this.secondaryFocused.set(false);
    } else {
      this.editorFocused.set(false);
      this.cancelPendingInlineCompletion();
    }
    this.isComposing.set(false);
    const el =
      pane === 'secondary'
        ? this.secondaryImeInput()?.nativeElement
        : this.imeInput()?.nativeElement;
    if (el && el.value) {
      el.value = '';
    }
  }

  private isInteractiveTarget(target: EventTarget | null): boolean {
    if (!(target instanceof Element)) return false;
    return Boolean(target.closest('button, input, textarea, select, a, [contenteditable="true"]'));
  }

  private captureViewportPointer(pane: EditorViewId, pointerId: number): void {
    const vp =
      pane === 'secondary'
        ? this.secondaryViewport()?.nativeElement
        : this.primaryViewport()?.nativeElement;
    if (vp && typeof vp.setPointerCapture === 'function') {
      try {
        vp.setPointerCapture(pointerId);
      } catch {
        // Ignore in synthetic jsdom tests without active pointer id.
      }
    }
  }

  onViewportMouseDown(event: MouseEvent, pane: EditorViewId = 'primary'): void {
    if (event.button !== 0 && event.button !== 1) return;
    if (this.isInteractiveTarget(event.target)) return;
    event.preventDefault();
    this.focusImeInput(pane);
  }

  onViewportClick(event: MouseEvent, pane: EditorViewId = 'primary'): void {
    if (event.button !== 0) return;
    if (this.isInteractiveTarget(event.target)) return;
    this.focusImeInput(pane);
  }

  onViewportPointerDown(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    if (event.button !== 0 && event.button !== 1) return;
    if (this.isInteractiveTarget(event.target)) return;
    this.focusImeInput(pane);
    this.clearHoverTimer();
    const target = event.target instanceof Element ? event.target : null;
    if (target && !target.closest('.se-row, .se-codelens-row, .ov-peek, .se-hunk-peek')) {
      const id = this.bufferIdForPane(pane);
      const lines = pane === 'secondary' ? this.secondaryLines() : this.primaryLines();
      const last = lines[lines.length - 1];
      if (id && last) {
        const endPos: EditorPosition = { line: last.lineNumber, column: last.rawLength + 1 };
        void this.backend
          .setCaret(id, endPos, this.viewIdForPane(pane))
          .then((f) => this.setFrameForPane(pane, f));
      }
    }
  }

  onGutterPointerDown(
    event: PointerEvent,
    line: RenderedLine,
    pane: EditorViewId = 'primary',
  ): void {
    event.stopPropagation();
    const target = event.target as HTMLElement;
    if (target.closest('button')) return;
    if (pane === 'primary' && (event.altKey || event.metaKey)) {
      const hadBp = this.breakpoints().some((b) => b.lineNumber === line.lineNumber);
      this.breakpointToggled.emit(line.lineNumber);
      this.announcePolite(
        hadBp
          ? `Breakpoint removed on line ${line.lineNumber}`
          : `Breakpoint set on line ${line.lineNumber}`,
      );
      return;
    }
    this.focusImeInput(pane);
    const id = this.bufferIdForPane(pane);
    if (!id) return;
    this.captureViewportPointer(pane, event.pointerId);
    const lineStart: EditorPosition = { line: line.lineNumber, column: 1 };
    const lineEnd: EditorPosition = { line: line.lineNumber, column: line.rawLength + 1 };
    this.dragMode = 'line';
    this.dragPane = pane;
    this.dragAnchor = lineStart;
    void this.backend
      .setSelection(id, lineStart, lineEnd, this.viewIdForPane(pane))
      .then((f) => this.setFrameForPane(pane, f));
  }

  onCodeLinePointerDown(
    event: PointerEvent,
    line: RenderedLine,
    pane: EditorViewId = 'primary',
  ): void {
    if (event.button !== 0 && event.button !== 1) return;
    event.stopPropagation();
    this.focusImeInput(pane);
    this.clearHoverTimer();
    this.completionOpen.set(false);
    this.codeActionsOpen.set(false);
    this.hoverCard.set(null);

    const id = this.bufferIdForPane(pane);
    const frame = this.frameForPane(pane);
    if (!id || !frame) return;
    const viewId = this.viewIdForPane(pane);
    const pos = this.hitTestCodeLine(event, line, pane);
    if (pane === 'primary') {
      const session = this.activeSnippetSession();
      if (session && !isPositionInRange(pos, session.bounds)) {
        this.dismissSnippetSession();
      }
    }

    // Cmd/Ctrl+Click -> Document Link or Go to / Peek definition
    if (
      pane === 'primary' &&
      (event.metaKey || event.ctrlKey) &&
      !event.altKey &&
      !event.shiftKey
    ) {
      const clickedLink = this.findDocumentLinkAt(pos);
      if (clickedLink) {
        this.documentLinkActivated.emit(clickedLink);
        return;
      }
      void this.backend.setCaret(id, pos, viewId).then((f) => {
        this.setFrameForPane(pane, f);
        return this.openPeekDefinition();
      });
      return;
    }

    // Track multi-click streak (double=word, triple=line, quad=all)
    const now = Date.now();
    if (now - this.lastClickTimeMs < 420 && this.lastClickLine === line.lineNumber) {
      this.clickStreak += 1;
    } else {
      this.clickStreak = 1;
    }
    this.lastClickTimeMs = now;
    this.lastClickLine = line.lineNumber;

    // Capture pointer on viewport BEFORE returning for ALL drag modes (word, line, char, block, moveText)
    this.captureViewportPointer(pane, event.pointerId);
    this.dragPane = pane;

    if (this.clickStreak >= 4) {
      this.dragMode = 'none';
      void this.executeOperation('selectAll', pane);
      return;
    }
    if (this.clickStreak === 3) {
      this.dragMode = 'line';
      this.dragAnchor = { line: line.lineNumber, column: 1 };
      void this.backend
        .setSelection(
          id,
          { line: line.lineNumber, column: 1 },
          { line: line.lineNumber, column: line.rawLength + 1 },
          viewId,
        )
        .then((f) => this.setFrameForPane(pane, f));
      return;
    }
    if (this.clickStreak === 2) {
      const bounds = findWordBoundsAt(line.rawText, pos.column - frame.firstCol);
      const anchor: EditorPosition = {
        line: line.lineNumber,
        column: bounds.startCol + frame.firstCol,
      };
      const head: EditorPosition = {
        line: line.lineNumber,
        column: bounds.endCol + frame.firstCol,
      };
      this.dragMode = 'word';
      this.dragAnchor = anchor;
      void this.backend
        .setSelection(id, anchor, head, viewId)
        .then((f) => this.setFrameForPane(pane, f));
      return;
    }

    // Alt+Shift+Drag or Middle-Button Drag -> Column / Block Selection
    if ((event.altKey && event.shiftKey) || event.button === 1) {
      this.dragMode = 'block';
      this.dragAnchor = pos;
      void this.backend
        .setBlockSelection(id, pos, pos, viewId)
        .then((f) => this.setFrameForPane(pane, f));
      return;
    }

    // Alt+Click -> Add / Toggle Multi-Caret at exact clicked column
    if (event.altKey) {
      this.dragMode = 'none';
      void this.backend.toggleCaret(id, pos, viewId).then((f) => this.setFrameForPane(pane, f));
      return;
    }

    // Shift+Click -> Extend selection from existing anchor
    if (event.shiftKey) {
      const anchor = frame.carets[0]?.anchor ?? frame.caret;
      this.dragMode = 'char';
      this.dragAnchor = anchor;
      void this.backend
        .setSelection(id, anchor, pos, viewId)
        .then((f) => this.setFrameForPane(pane, f));
      return;
    }

    // Clicking inside an existing selection starts Drag-and-Drop of selected text
    if (this.dragAndDropCode() && isPositionInsideSelection(pos, frame.carets)) {
      this.dragMode = 'moveText';
      this.dragAnchor = pos;
      this.dragCopyOnly = event.altKey || event.ctrlKey;
      return;
    }

    // Standard single click + potential drag selection
    this.dragMode = 'char';
    this.dragAnchor = pos;
    void this.backend.setCaret(id, pos, viewId).then((f) => this.setFrameForPane(pane, f));
  }

  onViewportPointerMove(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    if (this.dragMode === 'none' || !this.dragAnchor) {
      if (pane === 'primary' && event.buttons === 0) {
        this.scheduleMouseHover(event);
      }
      return;
    }
    if (event.buttons === 0) {
      this.dragMode = 'none';
      this.stopDragAutoScroll();
      return;
    }

    this.latestDragPointerEvent = { event, pane: this.dragPane };
    this.updateDragEdgeAutoScroll(event, this.dragPane);

    if (typeof requestAnimationFrame !== 'function') {
      this.flushDragPointerMove();
      return;
    }
    if (this.pendingPointerMoveFrame === null) {
      this.pendingPointerMoveFrame = requestAnimationFrame(() => {
        this.pendingPointerMoveFrame = null;
        this.flushDragPointerMove();
      });
    }
  }

  private flushDragPointerMove(): void {
    const latest = this.latestDragPointerEvent;
    if (!latest || this.dragMode === 'none' || !this.dragAnchor) return;
    const { event, pane } = latest;
    const id = this.bufferIdForPane(pane);
    const frame = this.frameForPane(pane);
    if (!id || !frame) return;
    const viewId = this.viewIdForPane(pane);

    const pos = this.hitTestViewport(event, pane);
    if (!pos) return;
    const lines = pane === 'secondary' ? this.secondaryLines() : this.primaryLines();

    if (this.dragMode === 'char') {
      void this.backend
        .setSelection(id, this.dragAnchor, pos, viewId)
        .then((f) => this.setFrameForPane(pane, f));
    } else if (this.dragMode === 'block') {
      void this.backend
        .setBlockSelection(id, this.dragAnchor, pos, viewId)
        .then((f) => this.setFrameForPane(pane, f));
    } else if (this.dragMode === 'line') {
      const lineObj = lines.find((l) => l.lineNumber === pos.line);
      const endCol = (lineObj?.rawLength ?? 0) + frame.firstCol + 1;
      const head: EditorPosition =
        pos.line >= this.dragAnchor.line
          ? { line: pos.line, column: endCol }
          : { line: pos.line, column: 1 };
      void this.backend
        .setSelection(id, this.dragAnchor, head, viewId)
        .then((f) => this.setFrameForPane(pane, f));
    } else if (this.dragMode === 'word') {
      const lineObj = lines.find((l) => l.lineNumber === pos.line);
      const bounds = findWordBoundsAt(lineObj?.rawText ?? '', pos.column - frame.firstCol);
      const headCol =
        compareEditorPos(pos, this.dragAnchor) >= 0
          ? bounds.endCol + frame.firstCol
          : bounds.startCol + frame.firstCol;
      void this.backend
        .setSelection(id, this.dragAnchor, { line: pos.line, column: headCol }, viewId)
        .then((f) => this.setFrameForPane(pane, f));
    }
  }

  private updateDragEdgeAutoScroll(event: PointerEvent, pane: EditorViewId): void {
    const vp =
      pane === 'secondary'
        ? this.secondaryViewport()?.nativeElement
        : this.primaryViewport()?.nativeElement;
    if (!vp) {
      this.stopDragAutoScroll();
      return;
    }
    const rect = vp.getBoundingClientRect();
    const edgePx = 22;
    const dy =
      event.clientY < rect.top + edgePx ? -2 : event.clientY > rect.bottom - edgePx ? 2 : 0;
    const dx =
      !this.effectiveWordWrap() && event.clientX < rect.left + this.gutterWidthPx() + 16
        ? -4
        : !this.effectiveWordWrap() && event.clientX > rect.right - edgePx
          ? 4
          : 0;
    if (dy === 0 && dx === 0) {
      this.stopDragAutoScroll();
      return;
    }
    if (this.dragAutoScrollTimer !== null) return;
    this.dragAutoScrollTimer = setInterval(() => {
      if (this.dragMode === 'none' || !this.latestDragPointerEvent) {
        this.stopDragAutoScroll();
        return;
      }
      const ev = this.latestDragPointerEvent.event;
      const curRect = vp.getBoundingClientRect();
      const stepY =
        ev.clientY < curRect.top + edgePx ? -2 : ev.clientY > curRect.bottom - edgePx ? 2 : 0;
      const stepX =
        !this.effectiveWordWrap() && ev.clientX < curRect.left + this.gutterWidthPx() + 16
          ? -4
          : !this.effectiveWordWrap() && ev.clientX > curRect.right - edgePx
            ? 4
            : 0;
      if (stepY === 0 && stepX === 0) {
        this.stopDragAutoScroll();
        return;
      }
      if (stepY !== 0) {
        const frame = this.frameForPane(pane);
        const maxFirst = Math.max(1, (frame?.totalLines ?? 1) - this.effectiveVisibleRows() + 1);
        const curLine = pane === 'secondary' ? this.secondaryFirstLine() : this.primaryFirstLine();
        const nextLine = Math.max(1, Math.min(maxFirst, curLine + stepY));
        if (nextLine !== curLine) {
          if (pane === 'secondary') {
            this.secondaryFirstLine.set(nextLine);
            void this.refreshSecondaryFrame().then(() => this.flushDragPointerMove());
          } else {
            this.primaryFirstLine.set(nextLine);
            void this.refreshPrimaryFrame().then(() => this.flushDragPointerMove());
          }
        }
      }
      if (stepX !== 0) {
        this.scrollHorizontalBy(pane, stepX);
        this.flushDragPointerMove();
      }
    }, 55);
  }

  private stopDragAutoScroll(): void {
    if (this.dragAutoScrollTimer !== null) {
      clearInterval(this.dragAutoScrollTimer);
      this.dragAutoScrollTimer = null;
    }
  }

  onViewportPointerLeave(): void {
    this.clearHoverTimer();
  }

  private clearHoverTimer(): void {
    if (this.hoverTimer !== null) {
      clearTimeout(this.hoverTimer);
      this.hoverTimer = null;
    }
  }

  private scheduleMouseHover(event: PointerEvent): void {
    this.clearHoverTimer();
    if (this.largeFileMode() || this.completionOpen() || this.inlineRenameOpen()) return;
    const target = event.target instanceof Element ? event.target : null;
    const codeLineEl = target?.closest<HTMLElement>('.se-code-line[data-line]');
    if (!codeLineEl) return;
    const vp = this.primaryViewport()?.nativeElement;
    if (!vp) return;
    const vpRect = vp.getBoundingClientRect();
    const anchorLeft = Math.max(8, Math.round(event.clientX - vpRect.left));
    const anchorTop = Math.max(4, Math.round(event.clientY - vpRect.top));
    const pos = this.hitTestViewport(event, 'primary');
    if (!pos) return;

    this.hoverTimer = setTimeout(() => {
      this.hoverTimer = null;
      const frame = this.primaryFrame();
      if (!frame || this.destroyed) return;
      void this.ensureIntelligenceText().then(async (text) => {
        if (!text || this.destroyed) return;
        const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;
        const card = await this.intelligence.provideHover(text, frame.language, pos, filePath);
        if (card) {
          this.hoverAnchorLeftPx.set(anchorLeft);
          this.hoverAnchorTopPx.set(anchorTop);
          this.hoverCard.set(card);
        }
      });
    }, 350);
  }

  onViewportPointerUp(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    const prevMode = this.dragMode;
    const prevAnchor = this.dragAnchor;
    const activeDragPane = this.dragPane;
    this.dragMode = 'none';
    this.dragAnchor = null;
    this.latestDragPointerEvent = null;
    this.stopDragAutoScroll();

    const vp =
      pane === 'secondary'
        ? this.secondaryViewport()?.nativeElement
        : this.primaryViewport()?.nativeElement;
    if (vp && typeof vp.releasePointerCapture === 'function') {
      try {
        vp.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore if not captured.
      }
    }

    if (prevMode === 'moveText' && prevAnchor) {
      const id = this.bufferIdForPane(activeDragPane);
      const target = this.hitTestViewport(event, activeDragPane);
      if (id && target) {
        const viewId = this.viewIdForPane(activeDragPane);
        if (target.line === prevAnchor.line && target.column === prevAnchor.column) {
          void this.backend
            .setCaret(id, target, viewId)
            .then((f) => this.setFrameForPane(activeDragPane, f));
        } else if (this.guardWritable()) {
          void this.enqueueEdit(async () => {
            const f = await this.backend.moveSelectedText(
              id,
              target,
              this.dragCopyOnly || event.altKey,
              viewId,
            );
            this.applyMutatedFrame(activeDragPane, id, f);
          });
        }
      }
    }
  }

  onVScrollPointerDown(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    const el = event.currentTarget as HTMLElement;
    if (typeof el.setPointerCapture === 'function') {
      try {
        el.setPointerCapture(event.pointerId);
      } catch {
        // Ignore in tests.
      }
    }
    this.dragMode = 'vscroll';
    this.dragPane = pane;
    this.scrollFromVBar(event, pane);
  }

  onVScrollPointerMove(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    if (this.dragMode !== 'vscroll') return;
    this.scrollFromVBar(event, pane);
  }

  onVScrollPointerUp(event: PointerEvent): void {
    if (this.dragMode !== 'vscroll') return;
    this.dragMode = 'none';
    const el = event.currentTarget as HTMLElement;
    if (typeof el.releasePointerCapture === 'function') {
      try {
        el.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore.
      }
    }
  }

  private scrollFromVBar(event: PointerEvent, pane: EditorViewId): void {
    const el = event.currentTarget as HTMLElement;
    const rect = el.getBoundingClientRect();
    if (rect.height <= 0) return;
    const ratio = Math.max(0, Math.min(1, (event.clientY - rect.top) / rect.height));
    const total = this.frameForPane(pane)?.totalLines ?? 1;
    const maxFirst = Math.max(1, total - this.effectiveVisibleRows() + 1);
    const target = Math.max(1, Math.min(maxFirst, Math.round(ratio * (maxFirst - 1)) + 1));
    if (pane === 'secondary') {
      if (target !== this.secondaryFirstLine()) {
        this.secondaryFirstLine.set(target);
        void this.refreshSecondaryFrame();
      }
    } else {
      void this.scrollPrimaryToLine(target);
    }
  }

  onHScrollPointerDown(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    const el = event.currentTarget as HTMLElement;
    if (typeof el.setPointerCapture === 'function') {
      try {
        el.setPointerCapture(event.pointerId);
      } catch {
        // Ignore in tests.
      }
    }
    this.dragMode = 'hscroll';
    this.dragPane = pane;
    this.scrollFromHBar(event, pane);
  }

  onHScrollPointerMove(event: PointerEvent, pane: EditorViewId = 'primary'): void {
    if (this.dragMode !== 'hscroll') return;
    this.scrollFromHBar(event, pane);
  }

  onHScrollPointerUp(event: PointerEvent): void {
    if (this.dragMode !== 'hscroll') return;
    this.dragMode = 'none';
    const el = event.currentTarget as HTMLElement;
    if (typeof el.releasePointerCapture === 'function') {
      try {
        el.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore.
      }
    }
  }

  private scrollFromHBar(event: PointerEvent, pane: EditorViewId): void {
    const el = event.currentTarget as HTMLElement;
    const rect = el.getBoundingClientRect();
    if (rect.width <= 0) return;
    const ratio = Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width));
    const maxFirst = pane === 'secondary' ? this.secondaryMaxFirstCol() : this.primaryMaxFirstCol();
    const targetCol = Math.max(0, Math.min(maxFirst, Math.round(ratio * maxFirst)));
    this.setHorizontalScroll(pane, targetCol);
  }

  private setHorizontalScroll(pane: EditorViewId, col: number): void {
    const maxFirst = pane === 'secondary' ? this.secondaryMaxFirstCol() : this.primaryMaxFirstCol();
    const clamped = Math.max(0, Math.min(maxFirst, col));
    if (pane === 'secondary') {
      if (clamped !== this.secondaryFirstCol()) {
        this.secondaryFirstCol.set(clamped);
        void this.refreshSecondaryFrame();
      }
    } else if (clamped !== this.primaryFirstCol()) {
      this.primaryFirstCol.set(clamped);
      void this.refreshPrimaryFrame();
    }
  }

  private scrollHorizontalBy(pane: EditorViewId, deltaCols: number): void {
    const current = pane === 'secondary' ? this.secondaryFirstCol() : this.primaryFirstCol();
    this.setHorizontalScroll(pane, current + deltaCols);
  }

  // --- Tab Drag-and-Drop & Context Menus (Prompt 023 & 024) ---

  onTabDragStart(event: DragEvent, bufferId: string): void {
    this.draggedTabId = bufferId;
    const tab = this.buffers().find((b) => b.id === bufferId);
    event.dataTransfer?.setData('text/plain', tab?.path ?? bufferId);
    if (tab?.path) {
      event.dataTransfer?.setData(
        'application/x-dc-context',
        JSON.stringify({
          kind: 'file',
          path: tab.path,
          label: `@file:${tab.title}`,
        }),
      );
    }
  }

  onTabDragOver(event: DragEvent): void {
    if (this.draggedTabId) event.preventDefault();
  }

  onTabDrop(event: DragEvent, targetId: string): void {
    event.preventDefault();
    const sourceId = this.draggedTabId;
    this.draggedTabId = null;
    if (!sourceId || sourceId === targetId) return;
    this.buffers.update((prev) => {
      const from = prev.findIndex((b) => b.id === sourceId);
      const to = prev.findIndex((b) => b.id === targetId);
      if (from < 0 || to < 0) return prev;
      const copy = [...prev];
      const [moved] = copy.splice(from, 1);
      if (moved) copy.splice(to, 0, moved);
      return copy;
    });
  }

  onTabContextMenu(event: MouseEvent, tab: BufferSummary): void {
    event.preventDefault();
    const items = this.buildTabContextMenuItems(tab);
    this.contextMenu.openAt(event.clientX, event.clientY, items, `Tab ${tab.title}`);
  }

  buildTabContextMenuItems(tab: BufferSummary): ContextMenuItem[] {
    return buildTabContextMenu(tab, {
      orderedBuffers: this.orderedBuffers(),
      hasClosedTabs: this.closedTabStack.length > 0,
      isReadOnly: this.readOnly(),
      showInlineBlame: this.showInlineBlame(),
      isTabPinned: (id) => this.isTabPinned(id),
      hasFileTypeOverride: (id) => this.hasFileTypeOverride(id),
      isTabIgnoredInFile: (t, file) => this.isTabIgnoredInFile(t, file),
      closeTab: (id) => void this.closeTab(id),
      closeOtherTabs: (id) => void this.closeOtherTabs(id),
      closeAllTabs: () => void this.closeAllTabs(),
      closeTabsToLeft: (id) => void this.closeTabsToLeft(id),
      closeTabsToRight: (id) => void this.closeTabsToRight(id),
      closeSavedTabs: () => void this.closeSavedTabs(),
      closeUnmodifiedTabs: (t) => void this.closeUnmodifiedTabs(t),
      closeIgnoredTabs: (t) => void this.closeIgnoredTabs(t),
      reopenClosedTab: () => void this.reopenClosedTab(),
      openSplitForTab: (id, dir) => void this.openSplitForTab(id, dir),
      splitAndMove: (t, dir) => void this.splitAndMove(t, dir),
      pinTab: (id) => this.pinTab(id),
      toggleReadOnly: () => this.toggleReadOnly(),
      openFileTypePicker: (id) => this.openFileTypePicker(id),
      revertFileTypeOverride: (id) => void this.revertFileTypeOverride(id),
      toggleInlineBlame: () => this.showInlineBlame.set(!this.showInlineBlame()),
      toggleIgnoreFileForTab: (t, file) => this.toggleIgnoreFileForTab(t, file),
      emitTabAction: (action, t, payload) => this.emitTabAction(action, t, payload),
    });
  }

  private async openSplitForTab(
    tabId: string,
    direction: 'horizontal' | 'vertical',
  ): Promise<void> {
    this.splitDirection.set(direction);
    this.splitEnabled.set(true);
    this.secondaryBufferId.set(tabId);
    await this.refreshSecondaryFrame();
  }

  private async closeOtherTabs(keepId: string): Promise<void> {
    const targets = this.orderedBuffers().filter((b) => b.id !== keepId && !this.isTabPinned(b.id));
    await this.closeTargetBuffers(targets);
  }

  private async closeAllTabs(): Promise<void> {
    const targets = this.orderedBuffers().filter((b) => !this.isTabPinned(b.id));
    await this.closeTargetBuffers(targets);
  }

  private async closeTabsToLeft(tabId: string): Promise<void> {
    const ordered = this.orderedBuffers();
    const idx = ordered.findIndex((b) => b.id === tabId);
    if (idx <= 0) return;
    const targets = ordered.slice(0, idx).filter((b) => !this.isTabPinned(b.id));
    await this.closeTargetBuffers(targets);
  }

  private async closeTabsToRight(tabId: string): Promise<void> {
    const ordered = this.orderedBuffers();
    const idx = ordered.findIndex((b) => b.id === tabId);
    if (idx < 0 || idx >= ordered.length - 1) return;
    const targets = ordered.slice(idx + 1).filter((b) => !this.isTabPinned(b.id));
    await this.closeTargetBuffers(targets);
  }

  private async closeSavedTabs(): Promise<void> {
    const targets = this.orderedBuffers().filter((b) => !b.dirty && !this.isTabPinned(b.id));
    await this.closeTargetBuffers(targets, { force: true });
  }

  private async closeUnmodifiedTabs(originTab: BufferSummary): Promise<void> {
    const unmodifiedSet = this.unmodifiedPaths()
      ? new Set(this.unmodifiedPaths()?.map((p) => p.replace(/\\/g, '/')) ?? [])
      : null;
    const targets = this.orderedBuffers().filter((b) => {
      if (b.dirty || this.isTabPinned(b.id)) return false;
      if (unmodifiedSet) {
        const norm = (b.path ?? b.title).replace(/\\/g, '/');
        return unmodifiedSet.has(norm);
      }
      return true;
    });
    await this.closeTargetBuffers(targets, { force: true });
    this.emitTabAction('closeUnmodifiedTabs', originTab);
  }

  private async closeIgnoredTabs(originTab: BufferSummary): Promise<void> {
    const ignoredSet = new Set(this.ignoredPaths().map((p) => p.replace(/\\/g, '/')));
    const targets = this.orderedBuffers().filter((b) => {
      if (this.isTabPinned(b.id)) return false;
      const norm = (b.path ?? b.title).replace(/\\/g, '/');
      if (ignoredSet.has(norm)) return true;
      const tracked = this.ignoredInFiles()[norm] ?? [];
      if (tracked.length > 0) return true;
      return (
        norm.includes('node_modules/') ||
        norm.includes('/dist/') ||
        norm.includes('/target/') ||
        norm.endsWith('.log')
      );
    });
    await this.closeTargetBuffers(targets);
    this.emitTabAction('closeIgnoredTabs', originTab);
  }

  private isTabIgnoredInFile(tab: BufferSummary, ignoreFile: string): boolean {
    const key = (tab.path ?? tab.title).replace(/\\/g, '/');
    return (this.ignoredInFiles()[key] ?? []).includes(ignoreFile);
  }

  private toggleIgnoreFileForTab(tab: BufferSummary, ignoreFile: string): void {
    const key = (tab.path ?? tab.title).replace(/\\/g, '/');
    const wasIgnored = (this.ignoredInFiles()[key] ?? []).includes(ignoreFile);
    this.ignoredInFiles.update((prev) => {
      const current = prev[key] ?? [];
      const nextList = wasIgnored
        ? current.filter((item) => item !== ignoreFile)
        : [...current, ignoreFile];
      return { ...prev, [key]: nextList };
    });
    this.emitTabAction(wasIgnored ? 'removeFromIgnoreFile' : 'addToIgnoreFile', tab, ignoreFile);
  }

  private emitTabAction(
    action: EditorTabActionKind,
    tab: BufferSummary,
    payload?: string,
    selectionRange?: { readonly startLine: number; readonly endLine: number } | null,
  ): void {
    const caret = this.primaryFrame()?.caret;
    this.tabActionRequested.emit({
      action,
      bufferId: tab.id,
      title: tab.title,
      path: tab.path,
      line: caret?.line,
      column: caret?.column,
      selectionStartLine: selectionRange?.startLine,
      selectionEndLine: selectionRange?.endLine,
      payload,
    });
  }

  getActiveSelectionLineRange(): { readonly startLine: number; readonly endLine: number } | null {
    const frame = this.primaryFrame();
    if (!frame) {
      return null;
    }
    const nonEmpty = frame.carets.find(
      (c) => c.anchor.line !== c.head.line || c.anchor.column !== c.head.column,
    );
    if (!nonEmpty) {
      return null;
    }
    const startIsAnchor =
      nonEmpty.anchor.line < nonEmpty.head.line ||
      (nonEmpty.anchor.line === nonEmpty.head.line &&
        nonEmpty.anchor.column <= nonEmpty.head.column);
    const start = startIsAnchor ? nonEmpty.anchor : nonEmpty.head;
    const end = startIsAnchor ? nonEmpty.head : nonEmpty.anchor;
    const endLine = end.line > start.line && end.column === 1 ? end.line - 1 : end.line;
    return {
      startLine: Math.max(1, start.line),
      endLine: Math.max(Math.max(1, start.line), endLine),
    };
  }

  /** Refreshes buffer metadata and active viewport frame from the live Rust Rope state. */
  async syncFromBackendState(): Promise<void> {
    await this.refreshBufferList();
    await this.refreshPrimaryFrame();
    await this.syncActiveBufferText();
  }

  private showEditorHint(message: string): void {
    this.readOnlyHint.set(message);
    if (this.readOnlyHintTimer !== null) {
      clearTimeout(this.readOnlyHintTimer);
    }
    this.readOnlyHintTimer = setTimeout(() => {
      this.readOnlyHintTimer = null;
      this.readOnlyHint.set(null);
    }, 3000);
  }

  private guardWritable(): boolean {
    if (!this.readOnly()) {
      return true;
    }
    this.showEditorHint('Buffer is read-only. Click the lock icon to enable editing.');
    return false;
  }

  private pauseFollowIfActive(): void {
    if (this.followingUser() !== null && !this.followPaused()) {
      this.followPaused.set(true);
    }
  }

  async createJsDocAtCaret(pane: EditorViewId = 'primary'): Promise<boolean> {
    const id = this.bufferIdForPane(pane);
    const frame = this.frameForPane(pane);
    if (!id || !frame || !this.guardWritable()) {
      return false;
    }
    const text = await this.backend.getBufferText(id);
    const insertion = buildJsDocInsertionAtLine(text, frame.language, frame.caret.line);
    if (!insertion) {
      return false;
    }
    const viewId = this.viewIdForPane(pane);
    await this.enqueueEdit(async () => {
      await this.backend.replaceRange(id, insertion.start, insertion.end, insertion.text, viewId);
      const positioned = await this.backend.setCaret(id, insertion.nextCaret, viewId);
      this.applyMutatedFrame(pane, id, positioned);
      await this.syncActiveBufferText();
    });
    this.focusImeInput(pane);
    return true;
  }

  private async handleEnterKey(pane: EditorViewId): Promise<void> {
    const id = this.bufferIdForPane(pane);
    const frame = this.frameForPane(pane);
    if (!id || !frame || !this.guardWritable()) return;
    const viewId = this.viewIdForPane(pane);
    const singleCollapsed =
      frame.carets.length === 1 &&
      frame.carets[0] !== undefined &&
      frame.carets[0].anchor.line === frame.carets[0].head.line &&
      frame.carets[0].anchor.column === frame.carets[0].head.column;

    const curLineText = frame.lines.find((l) => l.lineNumber === frame.caret.line)?.text ?? '';
    const mightBeJsDoc = curLineText.includes('/**') || curLineText.trimStart().startsWith('*');
    if (
      singleCollapsed &&
      mightBeJsDoc &&
      !this.fullTextSyncDisabledByProfile() &&
      !this.largeFileMode() &&
      isJsDocLanguage(frame.language)
    ) {
      const fullText = await this.backend.getBufferText(id);
      const jsDocEdit = computeJsDocEnterAction(
        fullText,
        frame.caret.line,
        frame.caret.column,
        frame.language,
      );
      if (jsDocEdit) {
        await this.backend.replaceRange(id, jsDocEdit.start, jsDocEdit.end, jsDocEdit.text, viewId);
        const positioned = await this.backend.setCaret(id, jsDocEdit.nextCaret, viewId);
        this.applyMutatedFrame(pane, id, positioned);
        return;
      }
    }

    const f = await this.backend.insertNewline(id, viewId);
    this.applyMutatedFrame(pane, id, f);
    if (pane === 'primary') {
      this.clearGhostCompletion(false);
      this.scheduleInlineCompletion();
    }
  }

  onEditorContextMenu(event: MouseEvent): void {
    event.preventDefault();
    const frame = this.primaryFrame();
    const activeTab = this.activeBuffer();
    const selectionRange = this.getActiveSelectionLineRange();
    const items = buildEditorContextMenu({
      openPeekDefinition: () => void this.openPeekDefinition(),
      openInlineRename: () => this.openInlineRename(),
      toggleCodeActions: () => void this.toggleCodeActions(),
      createJsDocComment:
        frame && isJsDocLanguage(frame.language)
          ? () => void this.createJsDocAtCaret('primary')
          : undefined,
      cutSelection: () => void this.cutSelection(),
      copySelection: () => void this.copySelection(),
      pasteFromClipboard: () => void this.pasteFromClipboard(),
      openClipboardHistory: () => this.clipboardHistoryOpen.set(true),
      hasSelection: selectionRange !== null,
      showInlineBlame: this.showInlineBlame(),
      onLocalHistoryShow: activeTab
        ? () => this.emitTabAction('localHistoryShow', activeTab)
        : undefined,
      onLocalHistoryShowSelection:
        activeTab && selectionRange
          ? () =>
              this.emitTabAction('localHistoryShowSelection', activeTab, undefined, selectionRange)
          : undefined,
      onLocalHistoryShowProject: activeTab
        ? () => this.emitTabAction('localHistoryShowProject', activeTab)
        : undefined,
      onLocalHistoryRecentChanges: activeTab
        ? () => this.emitTabAction('localHistoryRecentChanges', activeTab)
        : undefined,
      onLocalHistoryPutLabel: activeTab
        ? () => this.emitTabAction('localHistoryPutLabel', activeTab)
        : undefined,
      onGitShowHistory: activeTab
        ? () => this.emitTabAction('gitShowHistory', activeTab)
        : undefined,
      onGitShowHistorySelection:
        activeTab && selectionRange
          ? () =>
              this.emitTabAction('gitShowHistorySelection', activeTab, undefined, selectionRange)
          : undefined,
      onGitCompareWithHead: activeTab
        ? () => this.emitTabAction('gitCompareWithHead', activeTab)
        : undefined,
      onGitCommitFile: activeTab ? () => this.emitTabAction('gitCommitFile', activeTab) : undefined,
      onGitAddToGitignore:
        activeTab && activeTab.title.toLowerCase() !== '.gitignore'
          ? () => this.emitTabAction('addToIgnoreFile', activeTab, '.gitignore')
          : undefined,
      onGitAnnotateBlame: activeTab
        ? () => {
            this.showInlineBlame.set(!this.showInlineBlame());
            this.emitTabAction('gitAnnotateBlame', activeTab);
          }
        : undefined,
      compareWithClipboard: () => {
        void Promise.all([this.clipboard.readText(), this.getActiveBufferText()]).then(
          ([{ text }, left]) => {
            this.compareWithClipboardRequested.emit({
              title: this.activeBuffer()?.title ?? 'Active File',
              left,
              right: text,
            });
          },
        );
      },
      onNewAgentTaskFromSelection: activeTab
        ? () => {
            void this.getSelectedTextOrCurrentLine().then((sel: string) => {
              this.newAgentTaskFromSelectionRequested.emit({
                filePath: activeTab.path ?? activeTab.title,
                line: frame?.caret.line ?? 1,
                selection: sel,
              });
            });
          }
        : undefined,
      foldAll: () => this.foldAll(),
      unfoldAll: () => this.unfoldAll(),
    });
    this.contextMenu.openAt(event.clientX, event.clientY, items, 'Editor Actions');
  }

  // --- IME, Wheel & Full VS Code Keyboard Handling (Prompts 021, 022, 023 & 049) ---

  onCompositionStart(): void {
    this.isComposing.set(true);
    this.clearNextEditProposal();
  }

  onCompositionEnd(event: CompositionEvent, pane: EditorViewId = 'primary'): void {
    this.isComposing.set(false);
    this.lastCompositionEndAt = event.timeStamp;
    this.lastCompositionEndPerfMs = performance.now();
    const el =
      pane === 'secondary'
        ? this.secondaryImeInput()?.nativeElement
        : this.imeInput()?.nativeElement;
    const prevState =
      pane === 'secondary' ? this.secondaryTextareaState : this.primaryTextareaState;
    const text =
      event.data ||
      (el ? extractTextareaInputDelta(prevState, el.value, 'insertCompositionText').text : '');
    this.lastCommittedCompositionText = text;
    const curFrame = this.frameForPane(pane);
    if (curFrame) {
      this.syncTextareaFromFrame(pane, curFrame);
    } else if (el) {
      el.value = '';
    }
    if (text) void this.commitTextInput(text, pane);
  }

  onImeInput(event: Event, pane: EditorViewId = 'primary'): void {
    const inputEv = event as InputEvent;
    if (this.isSyncingTextarea || this.isComposing() || inputEv.isComposing) return;
    const el = event.target as HTMLTextAreaElement;
    const prevState =
      pane === 'secondary' ? this.secondaryTextareaState : this.primaryTextareaState;
    const delta = extractTextareaInputDelta(prevState, el.value, inputEv.inputType, inputEv.data);
    // Restore synchronized mirrored textarea state immediately until backend frame returns.
    const curFrame = this.frameForPane(pane);
    if (curFrame) {
      this.syncTextareaFromFrame(pane, curFrame);
    } else {
      el.value = '';
    }
    if (inputEv.inputType === 'insertFromPaste') return;
    if (
      this.vimEnabled() &&
      this.lastVimHandledKeyAt !== null &&
      performance.now() - this.lastVimHandledKeyAt < 80
    ) {
      return;
    }
    // WKWebView / Safari fires a duplicate `input` event right after `compositionend` with identical data.
    if (
      this.lastCompositionEndPerfMs !== null &&
      performance.now() - this.lastCompositionEndPerfMs < 60 &&
      delta.text &&
      delta.text === this.lastCommittedCompositionText
    ) {
      this.lastCommittedCompositionText = '';
      return;
    }
    if (
      delta.text === '\t' &&
      this.lastHandledTabAt !== null &&
      performance.now() - this.lastHandledTabAt < 80
    ) {
      return;
    }
    if (delta.kind === 'lineBreak') {
      if (this.lastHandledEnterAt !== null && performance.now() - this.lastHandledEnterAt < 80) {
        return;
      }
      void this.enqueueEdit(async () => {
        await this.handleEnterKey(pane);
      });
      return;
    }
    if (delta.kind === 'deleteBackward') {
      void this.enqueueEdit(async () => {
        const id = this.bufferIdForPane(pane);
        if (!id || !this.guardWritable()) return;
        const f = await this.backend.deleteBackward(id, this.viewIdForPane(pane));
        this.applyMutatedFrame(pane, id, f);
      });
      return;
    }
    if (delta.kind === 'deleteForward') {
      void this.enqueueEdit(async () => {
        const id = this.bufferIdForPane(pane);
        if (!id || !this.guardWritable()) return;
        const f = await this.backend.deleteForward(id, this.viewIdForPane(pane));
        this.applyMutatedFrame(pane, id, f);
      });
      return;
    }
    if (delta.kind === 'insert' && delta.text) {
      void this.commitTextInput(delta.text, pane);
    }
  }

  onImePaste(event: ClipboardEvent, pane: EditorViewId = 'primary'): void {
    event.preventDefault();
    const clipText = event.clipboardData?.getData('text/plain') ?? '';
    if (clipText) {
      void this.enqueueEdit(async () => {
        const id = this.bufferIdForPane(pane);
        if (!id || !this.guardWritable()) return;
        const frame = await this.backend.pasteText(id, clipText, false, this.viewIdForPane(pane));
        this.applyMutatedFrame(pane, id, frame);
      });
    } else {
      void this.pasteFromClipboard(pane);
    }
  }

  onImeCopy(event: ClipboardEvent, pane: EditorViewId = 'primary'): void {
    event.preventDefault();
    void this.copySelection(pane);
  }

  onImeCut(event: ClipboardEvent, pane: EditorViewId = 'primary'): void {
    event.preventDefault();
    void this.cutSelection(pane);
  }

  increaseFontSize(step = 1): number {
    const next = Math.max(9, Math.min(28, this.fontSize() + Math.abs(step)));
    this.fontSize.set(next);
    return next;
  }

  decreaseFontSize(step = 1): number {
    const next = Math.max(9, Math.min(28, this.fontSize() - Math.abs(step)));
    this.fontSize.set(next);
    return next;
  }

  resetFontSize(): number {
    this.fontSize.set(13);
    return 13;
  }

  onViewportWheel(event: WheelEvent, pane: 'primary' | 'secondary'): void {
    if (event.metaKey || event.ctrlKey) {
      if (!this.mouseWheelZoom()) {
        return;
      }
      event.preventDefault();
      if (event.deltaY < 0) {
        this.increaseFontSize();
      } else {
        this.decreaseFontSize();
      }
      return;
    }

    if (event.shiftKey || Math.abs(event.deltaX) > Math.abs(event.deltaY)) {
      if (this.effectiveWordWrap()) return;
      const colDelta = (event.deltaX || event.deltaY) > 0 ? 4 : -4;
      this.scrollHorizontalBy(pane, colDelta);
      return;
    }

    const lineStep = event.deltaY > 0 ? 3 : event.deltaY < 0 ? -3 : 0;
    if (lineStep === 0) return;
    const frame = pane === 'primary' ? this.primaryFrame() : this.secondaryFrame();
    if (!frame) return;
    const total = frame.totalVisibleLines ?? frame.totalLines;
    const maxFirst = Math.max(1, total - this.effectiveVisibleRows() + 1);
    const cur = pane === 'primary' ? this.primaryFirstLine() : this.secondaryFirstLine();
    const nextFirst = Math.max(1, Math.min(maxFirst, cur + lineStep));
    if (nextFirst === cur) return;
    if (pane === 'primary') {
      this.pauseFollowIfActive();
      this.primaryFirstLine.set(nextFirst);
      void this.refreshPrimaryFrame();
    } else {
      this.secondaryFirstLine.set(nextFirst);
      void this.refreshSecondaryFrame();
    }
  }

  onRunScript(event: MouseEvent, scriptName: string): void {
    event.stopPropagation();
    this.runScript.emit(scriptName);
  }

  onDebugScript(event: MouseEvent, scriptName: string): void {
    event.stopPropagation();
    this.debugScript.emit(scriptName);
  }

  onDebugTest(event: MouseEvent, testName: string, line: number): void {
    event.stopPropagation();
    const filePath = this.activeBuffer()?.path ?? '';
    if (filePath) {
      this.debugTest.emit({ filePath, line, testName });
    }
  }

  onEditorKeydown(event: KeyboardEvent, pane: EditorViewId = 'primary'): void {
    const id = this.bufferIdForPane(pane);
    const frame = this.frameForPane(pane);
    if (!id || !frame || this.isComposing() || event.isComposing || event.keyCode === 229) return;
    const viewId = this.viewIdForPane(pane);

    // Platform-accurate primary modifier: never hijack macOS Ctrl+A / Ctrl+D / Option+Z.
    const mod = IS_MAC
      ? event.metaKey && !event.ctrlKey
      : IS_JSDOM
        ? (event.metaKey || event.ctrlKey) && !(event.metaKey && event.ctrlKey)
        : event.ctrlKey && !event.metaKey;
    const wordMod = IS_MAC ? event.altKey && !event.metaKey : event.ctrlKey && !event.altKey;
    const lineEndMod = IS_MAC ? event.metaKey && !event.ctrlKey : false;
    const key = event.key;
    const lower = key.toLowerCase();

    // Completion popup keyboard navigation (primary pane)
    if (pane === 'primary' && this.completionOpen() && this.completionItems().length > 0) {
      const len = this.completionItems().length;
      if (key === 'ArrowDown') {
        event.preventDefault();
        this.completionIndex.update((i) => (i + 1) % len);
        return;
      }
      if (key === 'ArrowUp') {
        event.preventDefault();
        this.completionIndex.update((i) => (i - 1 + len) % len);
        return;
      }
      if (key === 'PageDown') {
        event.preventDefault();
        this.completionIndex.update((i) => Math.min(len - 1, i + 8));
        return;
      }
      if (key === 'PageUp') {
        event.preventDefault();
        this.completionIndex.update((i) => Math.max(0, i - 8));
        return;
      }
      if (key === 'Home') {
        event.preventDefault();
        this.completionIndex.set(0);
        return;
      }
      if (key === 'End') {
        event.preventDefault();
        this.completionIndex.set(len - 1);
        return;
      }
      if ((event.ctrlKey && lower === 'q') || key === 'F1') {
        event.preventDefault();
        this.toggleCompletionDocs();
        return;
      }
      if (key === 'Enter' && !mod && !event.shiftKey && !event.altKey) {
        event.preventDefault();
        this.lastHandledEnterAt = performance.now();
        const chosen = this.completionItems()[this.completionIndex()];
        if (chosen) void this.acceptCompletion(chosen, 'insert');
        return;
      }
      if (key === 'Tab') {
        event.preventDefault();
        this.lastHandledTabAt = performance.now();
        const chosen = this.completionItems()[this.completionIndex()];
        if (chosen) void this.acceptCompletion(chosen, this.tabAcceptMode());
        return;
      }
      if (
        key === 'Escape' &&
        !event.shiftKey &&
        !event.ctrlKey &&
        !event.altKey &&
        !event.metaKey
      ) {
        event.preventDefault();
        this.closeCompletionPopup();
        return;
      }
      if (key === 'ArrowLeft' || key === 'ArrowRight') {
        this.closeCompletionPopup();
      }
    }

    // Snippet choice popup & active snippet tabstop navigation (Priority 2 & 3)
    if (pane === 'primary' && this.activeSnippetSession() && !this.completionOpen()) {
      const choices = this.activeSnippetChoices();
      if (choices.length > 0) {
        if (key === 'ArrowDown') {
          event.preventDefault();
          this.snippetChoiceIndex.update((i) => (i + 1) % choices.length);
          return;
        }
        if (key === 'ArrowUp') {
          event.preventDefault();
          this.snippetChoiceIndex.update((i) => (i - 1 + choices.length) % choices.length);
          return;
        }
        if (key === 'Enter') {
          event.preventDefault();
          this.lastHandledEnterAt = performance.now();
          const chosen = choices[this.snippetChoiceIndex()] ?? choices[0];
          if (chosen !== undefined) {
            void this.enqueueEdit(() => this.acceptSnippetChoice(chosen));
          }
          return;
        }
      }
      if (key === 'Tab') {
        event.preventDefault();
        this.lastHandledTabAt = performance.now();
        void this.enqueueEdit(async () => {
          await this.advanceSnippetTabstop(event.shiftKey ? -1 : 1);
        });
        return;
      }
      if (
        key === 'Escape' &&
        !event.shiftKey &&
        !event.ctrlKey &&
        !event.altKey &&
        !event.metaKey
      ) {
        event.preventDefault();
        this.dismissSnippetSession();
        return;
      }
    }

    // Accessibility shortcuts inside editor (Ctrl+Shift+M Tab Focus, Alt+F1 Help, Alt+F5 Diff Nav, Read Line/Diag)
    if (event.ctrlKey && event.shiftKey && !event.altKey && !event.metaKey && lower === 'm') {
      event.preventDefault();
      this.toggleTabFocusMode();
      return;
    }
    if (event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey && key === 'F1') {
      event.preventDefault();
      this.openAccessibilityHelp();
      return;
    }
    if (event.altKey && !event.ctrlKey && !event.metaKey && key === 'F5') {
      event.preventDefault();
      void this.navigateAccessibleDiff(event.shiftKey ? -1 : 1);
      return;
    }
    if (event.altKey && event.shiftKey && !event.ctrlKey && !event.metaKey && lower === 'l') {
      event.preventDefault();
      this.readCurrentLineAloud();
      return;
    }
    if (event.altKey && event.shiftKey && !event.ctrlKey && !event.metaKey && lower === 'd') {
      event.preventDefault();
      this.readCurrentLineDiagnosticsAloud();
      return;
    }

    // Vim Modal Layer (runs after Completion & Snippet popups, before standard editor bindings)
    if (
      this.vimEnabled() &&
      this.backend.handleVimKey &&
      !this.isVimPassthroughEvent(event) &&
      key !== 'Shift' &&
      key !== 'Control' &&
      key !== 'Alt' &&
      key !== 'Meta'
    ) {
      if (key === 'Tab' && this.tabFocusMode()) {
        // Never trap Tab when Tab Moves Focus mode is enabled!
        return;
      }
      event.preventDefault();
      this.lastVimHandledKeyAt = performance.now();
      const vimInput: VimKeyInput = {
        key,
        ctrl: event.ctrlKey,
        alt: event.altKey,
        shift: event.shiftKey,
        meta: event.metaKey,
      };
      let pendingHostAction: VimHostAction | null = null;
      void this.enqueueEdit(async () => {
        const st = this.vimStatus();
        const wantsSystemClipboard =
          ((st.activeRegister === '+' || st.activeRegister === '*') &&
            (key === 'p' || key === 'P') &&
            !event.ctrlKey &&
            !event.altKey &&
            !event.metaKey) ||
          (st.mode === 'insert' && (key === '+' || key === '*') && st.pendingKeys.includes('C-r'));
        let clipboardText: string | undefined;
        if (wantsSystemClipboard) {
          try {
            const clip = await this.clipboard.readText();
            if (clip.text) {
              clipboardText = clip.text;
            }
          } catch {
            clipboardText = undefined;
          }
        }
        const effectiveInput: VimKeyInput =
          clipboardText !== undefined ? { ...vimInput, clipboardText } : vimInput;
        let res = await this.backend.handleVimKey!(id, effectiveInput, viewId);
        if (!res.status.enabled && this.vimEnabled() && this.backend.setVimEnabled) {
          await this.backend.setVimEnabled(id, true);
          res = await this.backend.handleVimKey!(id, effectiveInput, viewId);
        }
        const prevMode = this.vimStatus().mode;
        this.vimStatus.set(res.status);
        this.vimStatusChange.emit(res.status);
        if (res.status.mode !== prevMode) {
          this.announcePolite(`Vim mode: ${this.vimModeBadgeLabel()}`);
        }
        this.applyMutatedFrame(pane, id, res.frame);
        this.ensureCaretVisible(res.frame.caret.line, res.frame.caret.column, pane);
        if (res.clipboardWrite) {
          await this.clipboard.copyText(res.clipboardWrite, res.clipboardWrite.endsWith('\n'));
        }
        if (res.hostAction) {
          pendingHostAction = res.hostAction;
        }
      }).then(() => {
        if (pendingHostAction) {
          void this.handleVimHostAction(id, pendingHostAction);
        }
      });
      return;
    }

    // IntelliSense, Smart Completion, Complete Statement, Hippie Expand, Quick Fix, Peek, Rename
    const isHippieShortcut =
      event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      (key === '/' || key === '?' || event.code === 'Slash');
    if (isHippieShortcut) {
      event.preventDefault();
      void this.enqueueEdit(async () => {
        await this.triggerHippieCompletion(event.shiftKey ? -1 : 1);
      });
      return;
    }
    if (
      key !== 'Shift' &&
      key !== 'Alt' &&
      key !== 'Control' &&
      key !== 'Meta' &&
      this.activeHippieSession() !== null
    ) {
      this.resetHippieSession();
    }
    if (event.ctrlKey && event.shiftKey && !event.altKey && !event.metaKey && key === ' ') {
      event.preventDefault();
      void this.triggerSmartCompletions();
      return;
    }
    if (mod && event.shiftKey && !event.altKey && key === 'Enter') {
      event.preventDefault();
      this.lastHandledEnterAt = performance.now();
      void this.enqueueEdit(async () => {
        await this.completeCurrentStatement();
      });
      return;
    }
    if (event.ctrlKey && !event.shiftKey && key === ' ') {
      event.preventDefault();
      const secondInvocation = this.completionOpen() && !this.completionSmartMode();
      void this.triggerCompletions({ triggerKind: 1, secondInvocation });
      return;
    }
    if ((mod && key === '.') || (event.altKey && key === 'Enter')) {
      event.preventDefault();
      void this.toggleCodeActions();
      return;
    }
    if (event.altKey && event.shiftKey && key === 'F12') {
      event.preventDefault();
      void this.openPeekDefinition();
      return;
    }
    if (key === 'F2') {
      event.preventDefault();
      this.openInlineRename();
      return;
    }
    if (mod && event.shiftKey && lower === 't') {
      event.preventDefault();
      void this.reopenClosedTab();
      return;
    }

    // Clipboard & Clipboard History:
    // Let native browser/WKWebView `(paste)` fire on Cmd/Ctrl+V so real OS clipboard data
    // arrives without `navigator.clipboard.readText()` permission errors.
    if (mod && lower === 'c' && !event.shiftKey) {
      event.preventDefault();
      void this.copySelection(pane);
      return;
    }
    if (mod && lower === 'x' && !event.shiftKey) {
      event.preventDefault();
      void this.cutSelection(pane);
      return;
    }
    if (mod && event.shiftKey && lower === 'v') {
      event.preventDefault();
      this.clipboardHistoryOpen.set(!this.clipboardHistoryOpen());
      return;
    }
    if (mod && !event.shiftKey && lower === 'v') {
      return;
    }
    if (mod && !event.shiftKey && lower === 'a') {
      event.preventDefault();
      void this.executeOperation('selectAll', pane);
      return;
    }

    // Find & Replace & Save & Undo/Redo
    if (mod && !event.shiftKey && lower === 'f') {
      event.preventDefault();
      void this.openFind(false);
      return;
    }
    if (mod && !event.shiftKey && (lower === 'r' || lower === 'h')) {
      event.preventDefault();
      void this.openFind(true);
      return;
    }
    if (mod && !event.shiftKey && !event.altKey && lower === 's') {
      event.preventDefault();
      void this.saveBufferById(id);
      return;
    }
    if (mod && !event.shiftKey && !event.altKey && lower === 'w') {
      event.preventDefault();
      void this.closeTab(id);
      return;
    }
    if (event.shiftKey && !mod && !event.altKey && key === 'F4') {
      const tab = this.buffers().find((b) => b.id === id);
      if (tab) {
        event.preventDefault();
        this.emitTabAction('openInNewWindow', tab);
        return;
      }
    }
    if (mod && lower === 'z') {
      event.preventDefault();
      if (!this.guardWritable()) return;
      void this.enqueueEdit(async () => {
        const f = event.shiftKey
          ? await this.backend.redo(id, viewId)
          : await this.backend.undo(id, viewId);
        this.applyMutatedFrame(pane, id, f);
      });
      return;
    }
    if (mod && lower === 'y') {
      event.preventDefault();
      if (!this.guardWritable()) return;
      void this.enqueueEdit(async () => {
        const f = await this.backend.redo(id, viewId);
        this.applyMutatedFrame(pane, id, f);
      });
      return;
    }

    // VS Code / WebStorm Multi-Cursor & Line Power Commands (profile-aware to avoid ActionCatalog collisions)
    const isVscodeProfile = this.keyboardDispatcher?.activeProfile() === 'vscode';
    if (mod && event.shiftKey && lower === 'l') {
      event.preventDefault();
      void this.executeOperation('selectAllOccurrences', pane);
      return;
    }
    if (isVscodeProfile && mod && event.shiftKey && lower === 'k') {
      event.preventDefault();
      void this.executeOperation('deleteLines', pane);
      return;
    }
    if (isVscodeProfile && mod && event.shiftKey && !event.altKey && lower === 't') {
      event.preventDefault();
      void this.reopenClosedTab();
      return;
    }
    if (mod && !event.shiftKey && !event.altKey && lower === 'u') {
      event.preventDefault();
      void this.enqueueEdit(async () => {
        const f = await this.backend.undoCursor(id, viewId);
        this.setFrameForPane(pane, f);
      });
      return;
    }
    if (mod && !event.altKey && lower === 'd') {
      if (isVscodeProfile) {
        event.preventDefault();
        void this.executeOperation(event.shiftKey ? 'duplicateLine' : 'addNextOccurrence', pane);
        return;
      }
      if (!event.shiftKey && !this.keyboardDispatcher) {
        event.preventDefault();
        void this.executeOperation('duplicateLine', pane);
        return;
      }
      // In WebStorm profile with active KeyboardDispatcher, let ActionCatalog's edit.duplicateLine handle Cmd+D
      // and support Alt+Cmd+D / Shift+Cmd+D for addNextOccurrence.
      if (event.shiftKey) {
        event.preventDefault();
        void this.executeOperation('addNextOccurrence', pane);
        return;
      }
    }
    if (event.shiftKey && event.altKey && (event.code === 'KeyI' || lower === 'i')) {
      event.preventDefault();
      void this.executeOperation('addCursorsToLineEnds', pane);
      return;
    }
    if (mod && event.altKey && (key === 'ArrowUp' || key === 'ArrowDown')) {
      event.preventDefault();
      void this.executeOperation(key === 'ArrowUp' ? 'addCursorAbove' : 'addCursorBelow', pane);
      return;
    }
    if (
      isVscodeProfile &&
      event.altKey &&
      event.shiftKey &&
      (key === 'ArrowUp' || key === 'ArrowDown')
    ) {
      event.preventDefault();
      void this.executeOperation(key === 'ArrowUp' ? 'copyLinesUp' : 'copyLinesDown', pane);
      return;
    }
    if (event.altKey && !mod && !event.shiftKey && (key === 'ArrowUp' || key === 'ArrowDown')) {
      event.preventDefault();
      void this.executeOperation(key === 'ArrowUp' ? 'moveLinesUp' : 'moveLinesDown', pane);
      return;
    }
    // Alt+Z (macOS EN Option+Z emits 'Omega' \u03a9; macOS DE QWERTZ Option+Z emits \u201e)
    if (
      event.altKey &&
      !event.metaKey &&
      !event.ctrlKey &&
      (lower === 'z' ||
        key === '\u03a9' ||
        key === '\u201e' ||
        (event.code === 'KeyZ' && key !== '\u00a5'))
    ) {
      event.preventDefault();
      this.wordWrap.set(!this.wordWrap());
      return;
    }
    if (mod && key === 'Enter') {
      event.preventDefault();
      void this.executeOperation(event.shiftKey ? 'insertLineAbove' : 'insertLineBelow', pane);
      return;
    }
    if (mod && event.shiftKey && key === '\\') {
      event.preventDefault();
      void this.enqueueEdit(async () => {
        const curFrame = this.frameForPane(pane) ?? frame;
        let match =
          (pane === 'secondary'
            ? this.secondaryMatchingBracket()
            : this.primaryMatchingBracket()) ??
          curFrame.matchingBracket ??
          null;
        if (!match && !this.fullTextSyncDisabledByProfile()) {
          const fullText = await this.ensureIntelligenceText();
          match = findMatchingBracketInLines(fullText.split('\n'), curFrame.caret);
        }
        if (match) {
          const atOpen =
            match.open.line === curFrame.caret.line &&
            Math.abs(match.open.column - curFrame.caret.column) <= 1;
          const target = atOpen ? match.close : match.open;
          const f = await this.backend.setCaret(id, target, viewId);
          this.setFrameForPane(pane, f);
          this.ensureCaretVisible(f.caret.line, f.caret.column, pane);
        }
      });
      return;
    }
    if (mod && key === '/') {
      event.preventDefault();
      void this.executeOperation('toggleLineComment', pane);
      return;
    }
    if (wordMod && key === 'Backspace') {
      event.preventDefault();
      void this.executeOperation('deleteWordLeft', pane);
      return;
    }
    if (wordMod && key === 'Delete') {
      event.preventDefault();
      void this.executeOperation('deleteWordRight', pane);
      return;
    }

    if (key === 'Escape' && !event.shiftKey && !mod && !event.altKey) {
      event.preventDefault();
      if (this.fileTypePickerBufferId()) {
        this.closeFileTypePicker();
      } else if (this.encodingPickerOpen()) {
        this.closeEncodingPicker();
      } else if (this.activeColorPicker()) {
        this.closeColorPicker();
      } else if (this.clipboardHistoryOpen()) {
        this.closeClipboardHistory();
      } else if (this.inlineRenameOpen()) {
        this.cancelInlineRename();
      } else if (this.codeActionsOpen()) {
        this.closeCodeActions();
      } else if (this.signatureHelp()) {
        this.signatureHelp.set(null);
      } else if (this.hoverCard()) {
        this.hoverCard.set(null);
      } else if (this.activeHunkPeek()) {
        this.closeHunkPeek();
      } else if (this.peekLocations().length > 0) {
        this.peekLocations.set([]);
        this.peekAnchorLine.set(null);
      } else if (this.findOpen()) {
        void this.closeFind();
      } else if (pane === 'primary' && this.inlineEditAnchor()) {
        this.closeInlineEdit();
      } else if (pane === 'primary' && this.activeNextEditProposal()) {
        this.clearNextEditProposal();
      } else if (pane === 'primary' && this.activeGhostText()) {
        this.dismissInlineCompletion();
      } else {
        void this.backend
          .clearSecondaryCarets(id, viewId)
          .then((f) => this.setFrameForPane(pane, f));
      }
      return;
    }

    if (key === 'Enter') {
      event.preventDefault();
      if (
        this.lastCompositionEndAt !== null &&
        Math.abs(event.timeStamp - this.lastCompositionEndAt) < 50
      ) {
        return;
      }
      if (!this.guardWritable()) return;
      this.lastHandledEnterAt = performance.now();
      void this.enqueueEdit(async () => {
        await this.handleEnterKey(pane);
      });
      return;
    }
    if (key === 'Backspace') {
      event.preventDefault();
      if (!this.guardWritable()) return;
      void this.enqueueEdit(async () => {
        if (pane === 'primary' && this.activeSnippetSession()) {
          const curSession = this.activeSnippetSession()!;
          const curFrame = this.primaryFrame();
          const primaryCaret = curFrame?.carets[0];
          if (curFrame && primaryCaret) {
            const fullText = await this.ensureIntelligenceText(true);
            const mirrored = editActiveTabstopMirrored(
              curSession,
              fullText,
              primaryCaret.anchor,
              primaryCaret.head,
              'deleteBackward',
            );
            if (mirrored) {
              const edited = this.backend.applyBatchEdits
                ? await this.backend.applyBatchEdits(id, mirrored.edits, mirrored.primaryIndex)
                : await this.backend.replaceRange(
                    id,
                    mirrored.edits[0]!.start,
                    mirrored.edits[0]!.end,
                    mirrored.edits[0]!.newText,
                  );
              const positioned = await this.backend.setCaret(id, mirrored.nextCaret, viewId);
              this.activeSnippetSession.set(mirrored.nextSession);
              this.applyMutatedFrame(pane, id, positioned ?? edited);
              await this.syncActiveBufferText();
              return;
            }
            this.dismissSnippetSession();
          }
        }
        if (pane === 'primary' && !this.activeSnippetSession()) {
          const linkedApplied = await this.tryApplyLinkedEdit(id, 'deleteBackward', '', viewId);
          if (linkedApplied) {
            return;
          }
        }
        const f = await this.backend.deleteBackward(id, viewId);
        this.applyMutatedFrame(pane, id, f);
        if (pane === 'primary') {
          this.cancelAutoPopupTimer();
          this.clearGhostCompletion(false);
          if (this.completionOpen()) {
            this.refreshOpenCompletionAfterEdit(f, true);
          } else {
            this.scheduleInlineCompletion();
          }
        }
      });
      return;
    }
    if (key === 'Delete') {
      event.preventDefault();
      if (!this.guardWritable()) return;
      void this.enqueueEdit(async () => {
        if (pane === 'primary' && this.activeSnippetSession()) {
          const curSession = this.activeSnippetSession()!;
          const curFrame = this.primaryFrame();
          const primaryCaret = curFrame?.carets[0];
          if (curFrame && primaryCaret) {
            const fullText = await this.ensureIntelligenceText(true);
            const mirrored = editActiveTabstopMirrored(
              curSession,
              fullText,
              primaryCaret.anchor,
              primaryCaret.head,
              'deleteForward',
            );
            if (mirrored) {
              const edited = this.backend.applyBatchEdits
                ? await this.backend.applyBatchEdits(id, mirrored.edits, mirrored.primaryIndex)
                : await this.backend.replaceRange(
                    id,
                    mirrored.edits[0]!.start,
                    mirrored.edits[0]!.end,
                    mirrored.edits[0]!.newText,
                  );
              const positioned = await this.backend.setCaret(id, mirrored.nextCaret, viewId);
              this.activeSnippetSession.set(mirrored.nextSession);
              this.applyMutatedFrame(pane, id, positioned ?? edited);
              await this.syncActiveBufferText();
              return;
            }
            this.dismissSnippetSession();
          }
        }
        if (pane === 'primary' && !this.activeSnippetSession()) {
          const linkedApplied = await this.tryApplyLinkedEdit(id, 'deleteForward', '', viewId);
          if (linkedApplied) {
            return;
          }
        }
        const f = await this.backend.deleteForward(id, viewId);
        this.applyMutatedFrame(pane, id, f);
      });
      return;
    }
    if (key === 'Tab') {
      // Escape Tab trap when Tab Moves Focus mode is enabled (unless accepting completion/snippet above).
      if (this.tabFocusMode()) {
        return;
      }
      event.preventDefault();
      if (!this.guardWritable()) return;
      this.lastHandledTabAt = performance.now();
      if (!event.shiftKey && pane === 'primary' && this.activeNextEditProposal()) {
        void this.handleNextEditTab();
        return;
      }
      const ghost = pane === 'primary' ? this.activeGhostText() : null;
      if (!event.shiftKey && ghost) {
        void this.acceptInlineCompletion(pane);
        return;
      }
      if (!event.shiftKey) {
        const curRow = frame.lines.find((l) => l.lineNumber === frame.caret.line);
        const prefix = (curRow?.text ?? '').slice(
          0,
          Math.max(0, frame.caret.column - 1 - frame.firstCol),
        );
        if (expandPostfixClient(prefix, frame.language)) {
          void this.executeOperation('expandPostfix', pane);
          return;
        }
        if (pane === 'primary') {
          const currentText = this.activeBufferFullText();
          const emmetItems = buildEmmetCompletionItems(
            currentText || (curRow?.text ?? ''),
            frame.language,
            frame.caret,
          );
          if (emmetItems.length > 0 && emmetItems[0]) {
            void this.acceptCompletion(emmetItems[0], 'insert');
            return;
          }
        }
      }
      const hasSelection = frame.carets.some(
        (c) => c.anchor.line !== c.head.line || c.anchor.column !== c.head.column,
      );
      if (!event.shiftKey && !hasSelection) {
        const unit = frame.indentStyle.useTabs
          ? '\t'
          : ' '.repeat(Math.max(1, frame.indentStyle.size));
        void this.commitTextInput(unit, pane);
        return;
      }
      void this.executeOperation(event.shiftKey ? 'unindentLines' : 'indentLines', pane);
      return;
    }

    // Inline Ghost-Text Partial Accept & Candidate Cycling (Prompt 007)
    if (
      pane === 'primary' &&
      this.activeGhostText() &&
      !this.completionOpen() &&
      !this.activeSnippetSession()
    ) {
      if (
        event.altKey &&
        !event.metaKey &&
        !event.ctrlKey &&
        !event.shiftKey &&
        (key === ']' || event.code === 'BracketRight')
      ) {
        event.preventDefault();
        this.nextInlineCompletion();
        return;
      }
      if (
        event.altKey &&
        !event.metaKey &&
        !event.ctrlKey &&
        !event.shiftKey &&
        (key === '[' || event.code === 'BracketLeft')
      ) {
        event.preventDefault();
        this.prevInlineCompletion();
        return;
      }
      const acceptWordChord =
        key === 'ArrowRight' &&
        !event.shiftKey &&
        ((IS_MAC && event.metaKey && !event.altKey && !event.ctrlKey) ||
          (event.altKey && !event.metaKey && !event.ctrlKey) ||
          (!IS_MAC && event.ctrlKey && !event.altKey && !event.metaKey));
      if (acceptWordChord) {
        event.preventDefault();
        void this.acceptInlineWord(pane);
        return;
      }
      if (key === 'End' && !event.shiftKey && !event.metaKey && !event.ctrlKey) {
        event.preventDefault();
        void this.acceptInlineLine(pane);
        return;
      }
    }

    // Multi-Cursor-Preserving Navigation & Shift-Selection (Prompt 049)
    if (
      key === 'ArrowUp' ||
      key === 'ArrowDown' ||
      key === 'ArrowLeft' ||
      key === 'ArrowRight' ||
      key === 'Home' ||
      key === 'End' ||
      key === 'PageUp' ||
      key === 'PageDown'
    ) {
      event.preventDefault();
      this.clearHoverTimer();
      this.hoverCard.set(null);

      if (key === 'PageUp' || key === 'PageDown') {
        const shiftKey = event.shiftKey;
        const pageStep = Math.max(5, this.effectiveVisibleRows() - 2);
        const delta = key === 'PageUp' ? -pageStep : pageStep;
        void this.enqueueEdit(async () => {
          const curFrame = this.frameForPane(pane) ?? frame;
          const head = curFrame.caret;
          const targetLine = Math.max(1, Math.min(curFrame.totalLines, head.line + delta));
          const nextPos: EditorPosition = { line: targetLine, column: head.column };
          const primaryCaret = curFrame.carets[0];
          const f =
            shiftKey && primaryCaret
              ? await this.backend.setSelection(id, primaryCaret.anchor, nextPos, viewId)
              : await this.backend.setCaret(id, nextPos, viewId);
          this.setFrameForPane(pane, f);
          this.ensureCaretVisible(f.caret.line, f.caret.column, pane);
        });
        return;
      }

      let direction: MoveDirection = 'right';
      let granularity: MoveGranularity = 'char';

      if (key === 'ArrowUp') {
        direction = mod ? 'docStart' : 'up';
        granularity = mod ? 'document' : 'char';
      } else if (key === 'ArrowDown') {
        direction = mod ? 'docEnd' : 'down';
        granularity = mod ? 'document' : 'char';
      } else if (key === 'ArrowLeft') {
        if (lineEndMod) {
          direction = 'lineStart';
          granularity = 'line';
        } else if (wordMod) {
          direction = 'left';
          granularity = 'word';
        } else {
          direction = 'left';
          granularity = 'char';
        }
      } else if (key === 'ArrowRight') {
        if (lineEndMod) {
          direction = 'lineEnd';
          granularity = 'line';
        } else if (wordMod) {
          direction = 'right';
          granularity = 'word';
        } else {
          direction = 'right';
          granularity = 'char';
        }
      } else if (key === 'Home') {
        direction = mod ? 'docStart' : 'lineStart';
        granularity = mod ? 'document' : 'line';
      } else if (key === 'End') {
        direction = mod ? 'docEnd' : 'lineEnd';
        granularity = mod ? 'document' : 'line';
      }

      if (this.backend.moveCarets) {
        if (pane === 'primary') {
          this.clearGhostCompletion(false);
        }
        const navSeq = ++this.caretNavSeq;
        // Optimistic 0-ms caret update for simple single-caret navigation inside the current frame.
        const optimistic =
          !event.shiftKey &&
          !mod &&
          !wordMod &&
          !lineEndMod &&
          !this.effectiveWordWrap() &&
          this.collapsedFoldStarts().size === 0 &&
          this.pendingCoalescedInput === null &&
          frame.carets.length === 1
            ? this.computeOptimisticCaretPosition(frame, key)
            : null;
        if (optimistic) {
          this.setFrameForPane(pane, {
            ...frame,
            caret: optimistic.pos,
            carets: [
              {
                anchor: optimistic.pos,
                head: optimistic.pos,
                virtualCol: optimistic.virtualCol ?? null,
              },
            ],
          });
        }
        const backendMove = this.backend.moveCarets.bind(this.backend);
        void this.enqueueEdit(async () => {
          const f = await backendMove(id, direction, granularity, event.shiftKey, viewId);
          if (this.destroyed || this.bufferIdForPane(pane) !== id) return;
          if (navSeq === this.caretNavSeq) {
            this.setFrameForPane(pane, f);
            this.ensureCaretVisible(f.caret.line, f.caret.column, pane);
          }
          if (pane === 'primary') {
            const session = this.activeSnippetSession();
            if (session && !isPositionInRange(f.caret, session.bounds)) {
              this.dismissSnippetSession();
            }
          }
        });
      }
    }
  }

  private hitTestCodeLine(
    event: MouseEvent,
    line: RenderedLine,
    pane: EditorViewId = 'primary',
  ): EditorPosition {
    const frame = this.frameForPane(pane);
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const paddingLeft = 12;
    const offsetX = rect ? Math.max(0, event.clientX - rect.left - paddingLeft) : 0;
    const offsetY = rect ? Math.max(0, event.clientY - rect.top) : 0;
    const wrapCols = pane === 'secondary' ? this.secondaryVisibleCols() : this.primaryVisibleCols();
    const col = wrappedOffsetToColumn(
      offsetX,
      offsetY,
      line.rawText,
      frame?.firstCol ?? 0,
      this.effectiveWordWrap(),
      wrapCols,
      this.charWidthPx(),
      this.lineHeightPx(),
      frame?.tabSize ?? frame?.indentStyle.size ?? this.defaultTabSize(),
      false,
      this.fontMetrics,
    );
    return { line: line.lineNumber, column: col };
  }

  private isVimPassthroughEvent(event: KeyboardEvent): boolean {
    if (event.metaKey || event.altKey) {
      return true;
    }
    if (event.ctrlKey) {
      if (!this.vimUseCtrlKeys()) {
        return true;
      }
      const lowerKey = event.key.toLowerCase();
      const chord = event.shiftKey ? `ctrl+shift+${lowerKey}` : `ctrl+${lowerKey}`;
      const passthrough = this.vimPassthroughKeys();
      if (passthrough.some((p) => p.trim().toLowerCase().replace(/\s+/g, '') === chord)) {
        return true;
      }
      // Never intercept Ctrl+Shift+* IDE chords (e.g. Ctrl+Shift+F/R/V/C/W/M).
      if (event.shiftKey) {
        return true;
      }
      // Allow Ctrl+Space (completion) and standard non-Vim Ctrl chords to pass through.
      if (event.key === ' ') {
        return true;
      }
      const vimCtrlKeys = new Set(['r', 'v', 'd', 'u', 'f', 'b', 'a', 'x', '[', 'c', 'h', 'w']);
      if (!vimCtrlKeys.has(lowerKey)) {
        return true;
      }
    }
    return false;
  }

  private async handleVimHostAction(bufferId: string, action: VimHostAction): Promise<void> {
    switch (action.kind) {
      case 'save':
        await this.saveBufferById(bufferId);
        this.announcePolite('File saved');
        break;
      case 'close':
        this.vimCloseRequested.emit('close');
        await this.closeTab(bufferId);
        break;
      case 'saveAndClose':
        await this.saveBufferById(bufferId);
        this.vimCloseRequested.emit('saveAndClose');
        await this.closeTab(bufferId);
        break;
      case 'forceClose':
        this.vimCloseRequested.emit('forceClose');
        await this.closeTab(bufferId, { force: true });
        break;
      case 'setLineNumbers':
        this.showLineNumbers.set(action.enabled);
        if (action.enabled) {
          this.lineNumberMode.set(action.relative ? 'relative' : 'absolute');
        }
        break;
      case 'setWordWrap':
        this.wordWrap.set(action.enabled);
        break;
      case 'setTabSize':
        await this.setActiveTabSize(action.tabSize);
        break;
    }
  }

  private hitTestViewport(
    event: PointerEvent,
    pane: EditorViewId = 'primary',
  ): EditorPosition | null {
    const vp =
      pane === 'secondary'
        ? this.secondaryViewport()?.nativeElement
        : this.primaryViewport()?.nativeElement;
    const frame = this.frameForPane(pane);
    const lines = pane === 'secondary' ? this.secondaryLines() : this.primaryLines();
    if (!vp || !frame || lines.length === 0) return null;

    const codeEls = vp.querySelectorAll<HTMLElement>('.se-code-line[data-line]');
    let bestLine = lines[0];
    let bestRect: DOMRect | null = null;
    let bestDist = Number.POSITIVE_INFINITY;

    codeEls.forEach((el) => {
      const r = el.getBoundingClientRect();
      const ln = Number(el.dataset['line']);
      const matched = lines.find((l) => l.lineNumber === ln);
      if (!matched) return;
      if (event.clientY >= r.top && event.clientY <= r.bottom) {
        bestLine = matched;
        bestRect = r;
        bestDist = 0;
      } else {
        const dist = Math.min(Math.abs(event.clientY - r.top), Math.abs(event.clientY - r.bottom));
        if (dist < bestDist) {
          bestDist = dist;
          bestLine = matched;
          bestRect = r;
        }
      }
    });

    if (!bestLine) return null;
    const rect = bestRect as DOMRect | null;
    const offsetX = rect ? Math.max(0, event.clientX - rect.left - 12) : 0;
    const offsetY = rect ? Math.max(0, event.clientY - rect.top) : 0;
    const wrapCols = pane === 'secondary' ? this.secondaryVisibleCols() : this.primaryVisibleCols();
    const col = wrappedOffsetToColumn(
      offsetX,
      offsetY,
      bestLine.rawText,
      frame.firstCol,
      this.effectiveWordWrap(),
      wrapCols,
      this.charWidthPx(),
      this.lineHeightPx(),
      frame.tabSize ?? frame.indentStyle.size,
      false,
      this.fontMetrics,
    );
    return { line: bestLine.lineNumber, column: col };
  }

  private async ensureCaretVisible(
    lineNumber: number,
    column?: number,
    pane: EditorViewId = 'primary',
  ): Promise<void> {
    const first = pane === 'secondary' ? this.secondaryFirstLine() : this.primaryFirstLine();
    const visible = this.effectiveVisibleRows();
    let changed = false;

    if (pane === 'primary' && this.typewriterScroll()) {
      const centered = Math.max(1, lineNumber - Math.floor(visible / 2));
      if (centered !== first) {
        this.primaryFirstLine.set(centered);
        changed = true;
      }
    } else if (lineNumber < first) {
      if (pane === 'secondary') this.secondaryFirstLine.set(lineNumber);
      else this.primaryFirstLine.set(lineNumber);
      changed = true;
    } else if (lineNumber >= first + visible) {
      const targetFirst = Math.max(1, lineNumber - visible + 2);
      if (pane === 'secondary') this.secondaryFirstLine.set(targetFirst);
      else this.primaryFirstLine.set(targetFirst);
      changed = true;
    }

    // Horizontal ensureCaretVisible when word wrap is off
    if (!this.effectiveWordWrap() && column !== undefined) {
      const firstCol = pane === 'secondary' ? this.secondaryFirstCol() : this.primaryFirstCol();
      const visCols =
        pane === 'secondary' ? this.secondaryVisibleCols() : this.primaryVisibleCols();
      const col0 = Math.max(0, column - 1);
      const margin = Math.min(6, Math.floor(visCols / 5));
      let nextFirstCol = firstCol;
      if (col0 < firstCol + margin) {
        nextFirstCol = Math.max(0, col0 - margin);
      } else if (col0 >= firstCol + visCols - margin) {
        nextFirstCol = Math.max(0, col0 - visCols + margin + 4);
      }
      if (nextFirstCol !== firstCol) {
        if (pane === 'secondary') this.secondaryFirstCol.set(nextFirstCol);
        else this.primaryFirstCol.set(nextFirstCol);
        changed = true;
      }
    }

    if (changed) {
      if (pane === 'secondary') await this.refreshSecondaryFrame();
      else await this.refreshPrimaryFrame();
    }
  }

  private async bootstrapBuffers(
    seeds: readonly CreateBufferOptions[],
    filePaths: readonly string[] = [],
  ): Promise<void> {
    const existing = await this.backend.listBuffers();
    if (filePaths.length > 0) {
      for (const filePath of filePaths) {
        const trimmed = filePath.trim();
        if (!trimmed || this.openedInitialPaths.has(trimmed) || isUnsupportedBinaryPath(trimmed)) {
          continue;
        }
        this.openedInitialPaths.add(trimmed);
        try {
          await this.openBackendBuffer(trimmed, undefined, false);
        } catch {
          // Skip unreadable or binary files during initial bootstrap.
        }
      }
      this.defaultWelcomeOnly = false;
    } else if (existing.length === 0 && seeds.length > 0) {
      for (const seed of seeds) {
        await this.backend.createBuffer(seed);
      }
      this.defaultWelcomeOnly = seeds.length === 1 && seeds[0]?.title === 'welcome.ts';
    } else if (existing.length === 0 && !this.allowEmpty()) {
      await this.backend.createBuffer({
        title: 'welcome.ts',
        path: 'src/welcome.ts',
        language: 'typeScript',
        text: '// Dev Commander Super-Editor\nexport const greeting: string = "Hello, Dev Commander!";\n',
      });
      this.defaultWelcomeOnly = true;
    }
    const list = await this.backend.listBuffers();
    this.buffers.set(list);
    const first = list[0];
    if (first) await this.selectBuffer(first.id);
    if (
      !this.destroyed &&
      typeof document !== 'undefined' &&
      (!document.activeElement || document.activeElement === document.body)
    ) {
      queueMicrotask(() => this.focusImeInput('primary'));
    }
  }

  private async openDeferredInitialPaths(filePaths: readonly string[]): Promise<void> {
    let lastOpened: BufferSummary | null = null;
    const current = this.buffers();
    const canReplaceWelcome = this.defaultWelcomeOnly && current.length === 1 && !current[0].dirty;
    const welcomeId = canReplaceWelcome ? current[0].id : null;

    for (const filePath of filePaths) {
      const trimmed = filePath.trim();
      if (!trimmed || this.openedInitialPaths.has(trimmed) || isUnsupportedBinaryPath(trimmed)) {
        continue;
      }
      this.openedInitialPaths.add(trimmed);
      try {
        lastOpened = await this.openBackendBuffer(trimmed, undefined, false);
      } catch {
        // Skip unreadable or binary files passed via deferred paths.
      }
    }
    if (lastOpened && welcomeId) {
      await this.backend.closeBuffer(welcomeId);
      this.defaultWelcomeOnly = false;
    }
    await this.refreshBufferList();
    if (lastOpened) {
      await this.selectBuffer(lastOpened.id);
    }
  }

  private enqueueEdit(task: () => Promise<void>): Promise<void> {
    if (!this.isDrainingCoalesced && this.pendingCoalescedInput !== null) {
      this.drainCoalescedToEditChain();
    }
    const run = async (): Promise<void> => {
      this.editInFlightCount += 1;
      try {
        await task();
      } finally {
        this.editInFlightCount = Math.max(0, this.editInFlightCount - 1);
      }
    };
    const next = this.editChain.then(run, run);
    this.editChain = next.catch(() => {
      // Keep the edit queue healthy even if an individual operation fails.
    });
    return next;
  }

  private computeOptimisticCaretPosition(
    frame: ViewportFrame,
    key: string,
  ): { readonly pos: EditorPosition; readonly virtualCol?: number | null } | null {
    const caret = frame.carets[0];
    if (
      !caret ||
      caret.anchor.line !== caret.head.line ||
      caret.anchor.column !== caret.head.column
    ) {
      return null;
    }
    const curLineIdx = frame.lines.findIndex((l) => l.lineNumber === caret.head.line);
    if (curLineIdx < 0) return null;
    const curLine = frame.lines[curLineIdx];
    if (!curLine) return null;
    // Defer to Rust on non-ASCII/surrogate/combining lines to avoid UTF-16 vs. scalar mismatch.
    const isPlainAscii = (s: string): boolean => /^[\x20-\x7E\t]*$/.test(s);
    if (!isPlainAscii(curLine.text)) return null;
    const rawLen = curLine.rawLength ?? curLine.text.length;
    const visStartCol = frame.firstCol + 1;
    const visEndCol = frame.firstCol + curLine.text.length + 1;

    if (key === 'ArrowLeft') {
      if (caret.head.column > 1 && caret.head.column - 1 >= visStartCol) {
        return { pos: { line: caret.head.line, column: caret.head.column - 1 }, virtualCol: null };
      }
      return null;
    }
    if (key === 'ArrowRight') {
      if (caret.head.column <= rawLen && caret.head.column + 1 <= visEndCol) {
        return { pos: { line: caret.head.line, column: caret.head.column + 1 }, virtualCol: null };
      }
      return null;
    }
    if (key === 'ArrowUp') {
      const prevLine = frame.lines[curLineIdx - 1];
      if (
        !prevLine ||
        prevLine.lineNumber !== caret.head.line - 1 ||
        !isPlainAscii(prevLine.text)
      ) {
        return null;
      }
      const prevLen = prevLine.rawLength ?? prevLine.text.length;
      const desiredCol = caret.virtualCol ?? caret.head.column;
      const targetCol = Math.min(desiredCol, prevLen + 1);
      if (targetCol < visStartCol || targetCol > frame.firstCol + prevLine.text.length + 1) {
        return null;
      }
      return { pos: { line: prevLine.lineNumber, column: targetCol }, virtualCol: desiredCol };
    }
    if (key === 'ArrowDown') {
      const nextLine = frame.lines[curLineIdx + 1];
      if (
        !nextLine ||
        nextLine.lineNumber !== caret.head.line + 1 ||
        !isPlainAscii(nextLine.text)
      ) {
        return null;
      }
      const nextLen = nextLine.rawLength ?? nextLine.text.length;
      const desiredCol = caret.virtualCol ?? caret.head.column;
      const targetCol = Math.min(desiredCol, nextLen + 1);
      if (targetCol < visStartCol || targetCol > frame.firstCol + nextLine.text.length + 1) {
        return null;
      }
      return { pos: { line: nextLine.lineNumber, column: targetCol }, virtualCol: desiredCol };
    }
    if (key === 'Home') {
      if (frame.firstCol !== 0) return null;
      const leadingWs = /^[\t ]*/.exec(curLine.text)?.[0].length ?? 0;
      const indentCol = leadingWs + 1;
      return {
        pos: {
          line: caret.head.line,
          column: caret.head.column === indentCol ? 1 : indentCol,
        },
        virtualCol: null,
      };
    }
    if (key === 'End') {
      if (rawLen <= frame.firstCol + curLine.text.length) {
        return { pos: { line: caret.head.line, column: rawLen + 1 }, virtualCol: null };
      }
      return null;
    }
    return null;
  }

  private canCoalesceChar(text: string, pane: EditorViewId): boolean {
    if (text.length !== 1) return false;
    if (pane === 'primary') {
      if (
        this.completionOpen() ||
        this.activeSnippetSession() !== null ||
        this.linkedEditingRanges().length > 0
      ) {
        return false;
      }
    }
    // Keep auto-close partners, quotes, completion triggers, and control chars uncoalesced.
    return !/[()[\]{}"'`.:</@,\n\r\t]/.test(text);
  }

  private drainCoalescedToEditChain(): void {
    const batch = this.pendingCoalescedInput;
    if (!batch) return;
    this.pendingCoalescedInput = null;
    this.pendingCoalescedScheduled = false;
    this.isDrainingCoalesced = true;
    try {
      void this.enqueueEdit(async () => {
        try {
          await this.executeTextInsert(batch.text, batch.pane, batch.bufferId);
        } finally {
          for (const resolve of batch.resolvers) {
            resolve();
          }
        }
      });
    } finally {
      this.isDrainingCoalesced = false;
    }
  }

  private flushCoalescedInputNow(): Promise<void> {
    if (this.pendingCoalescedInput !== null) {
      this.drainCoalescedToEditChain();
    }
    return this.editChain;
  }

  private syncBufferSummaryFromFrame(bufferId: string, frame: ViewportFrame): void {
    const current = this.buffers();
    const idx = current.findIndex((b) => b.id === bufferId);
    if (idx < 0) return;
    const prev = current[idx];
    if (!prev) return;
    const nextBytes = frame.totalBytes ?? prev.totalBytes;
    const nextProfile = frame.largeFileProfile ?? prev.largeFileProfile;
    if (
      prev.dirty === frame.dirty &&
      prev.lineCount === frame.totalLines &&
      prev.totalBytes === nextBytes &&
      prev.lineEnding === frame.lineEnding &&
      prev.encoding === frame.encoding &&
      prev.language === frame.language &&
      prev.readOnly === frame.readOnly &&
      prev.indentStyle.useTabs === frame.indentStyle.useTabs &&
      prev.indentStyle.size === frame.indentStyle.size &&
      prev.largeFileProfile?.tier === nextProfile?.tier
    ) {
      return;
    }
    const updated: BufferSummary = {
      ...prev,
      dirty: frame.dirty,
      lineCount: frame.totalLines,
      totalBytes: nextBytes,
      lineEnding: frame.lineEnding,
      encoding: frame.encoding,
      language: frame.language,
      readOnly: frame.readOnly,
      indentStyle: frame.indentStyle,
      largeFileProfile: nextProfile,
    };
    const nextList = [...current];
    nextList[idx] = updated;
    this.buffers.set(nextList);
  }

  private detachDerivedSubscription(): void {
    this.derivedSubscribeSeq += 1;
    const unsub = this.derivedUnsubscribe;
    this.derivedUnsubscribe = null;
    this.derivedSubscribedBufferId = null;
    if (unsub) {
      try {
        unsub();
      } catch {
        // Ignore teardown races on destroyed channels.
      }
    }
  }

  private async attachDerivedSubscription(bufferId: string): Promise<void> {
    this.detachDerivedSubscription();
    if (!this.backend.subscribeDerivedEvents || this.destroyed) {
      return;
    }
    const seq = ++this.derivedSubscribeSeq;
    try {
      const unsub = await this.backend.subscribeDerivedEvents(
        bufferId,
        (event) => this.handleDerivedEvent(event),
        {
          firstLine: this.primaryFirstLine(),
          visibleRows: this.effectiveVisibleRows(),
          firstCol: this.effectiveWordWrap() ? 0 : this.primaryFirstCol(),
          visibleCols: this.frameRequestCols(),
        },
      );
      if (
        this.destroyed ||
        this.activeBufferId() !== bufferId ||
        seq !== this.derivedSubscribeSeq
      ) {
        try {
          unsub();
        } catch {
          // Ignore stale cleanup error.
        }
        return;
      }
      this.derivedUnsubscribe = unsub;
      this.derivedSubscribedBufferId = bufferId;
    } catch {
      // Fallback to lazy polling if channel subscription is unavailable.
    }
  }

  private handleDerivedEvent(event: EditorDerivedEvent): void {
    if (this.destroyed || event.bufferId !== this.activeBufferId()) {
      return;
    }
    switch (event.kind) {
      case 'foldsUpdated':
        if (!this.foldingDisabledByProfile()) {
          this.backendFoldRanges.set(event.folds);
        }
        break;
      case 'minimapUpdated':
        if (!this.minimapDisabledByProfile()) {
          this.minimapLinesState.set(event.lines);
        }
        break;
      case 'highlightsRefreshed': {
        const cur = this.primaryFrame();
        if (
          cur &&
          cur.documentRevision === event.documentRevision &&
          cur.firstLine === event.firstLine &&
          event.spans.length === cur.lines.length
        ) {
          this.primaryFrame.set({
            ...cur,
            spans: event.spans.map((row) => [...row]),
          });
        }
        break;
      }
    }
  }

  private applyMutatedFrame(pane: EditorViewId, bufferId: string, frame: ViewportFrame): void {
    this.caretNavSeq += 1;
    const nextVer =
      frame.documentRevision !== undefined
        ? frame.documentRevision
        : (this.bufferVersions.get(bufferId) ?? 0) + 1;
    this.bufferVersions.set(bufferId, nextVer);
    const activeNe = this.nextEditProposal();
    if (activeNe && activeNe.targetBufferId === bufferId && activeNe.expectedVersion !== nextVer) {
      this.clearNextEditProposal();
    }
    this.setFrameForPane(pane, frame);
    this.syncBufferSummaryFromFrame(bufferId, frame);
    this.ensureCaretVisible(frame.caret.line, frame.caret.column, pane);
    this.promotePreviewTab(bufferId);
    this.pauseFollowIfActive();
    // If both split panes display the same buffer, refresh the sibling pane live!
    if (this.splitEnabled() && this.bufferIdForPane('secondary') === this.activeBufferId()) {
      if (pane === 'secondary') void this.refreshPrimaryFrame();
      else void this.refreshSecondaryFrame();
    }
    // Only poll brackets if the backend did not already embed viewportBrackets in the frame.
    if (frame.viewportBrackets === undefined) {
      void this.refreshViewportBrackets(pane);
    }
    // When Rust pushes derived folds/minimap/highlights over the channel, avoid polling IPCs
    // during typing unless a Markdown/SVG preview needs live full-text sync.
    if (
      this.derivedSubscribedBufferId !== bufferId ||
      this.isMarkdownActiveBuffer() ||
      this.isSvgActiveBuffer()
    ) {
      this.scheduleMetadataRefresh();
    }
    if (pane === 'primary') {
      this.scheduleNextEditPrediction();
    }
  }

  private commitTextInput(text: string, pane: EditorViewId = 'primary'): Promise<void> {
    const id = this.bufferIdForPane(pane);
    if (!id || !this.guardWritable()) {
      return Promise.resolve();
    }
    if (this.canCoalesceChar(text, pane)) {
      return new Promise<void>((resolve) => {
        if (
          this.pendingCoalescedInput &&
          this.pendingCoalescedInput.pane === pane &&
          this.pendingCoalescedInput.bufferId === id
        ) {
          this.pendingCoalescedInput.text += text;
          this.pendingCoalescedInput.resolvers.push(resolve);
          return;
        }
        if (this.pendingCoalescedInput) {
          this.drainCoalescedToEditChain();
        }
        this.pendingCoalescedInput = {
          pane,
          bufferId: id,
          text,
          resolvers: [resolve],
        };
        if (!this.pendingCoalescedScheduled) {
          this.pendingCoalescedScheduled = true;
          const scheduleFlush = (): void => {
            if (this.destroyed) {
              const dropped = this.pendingCoalescedInput;
              this.pendingCoalescedInput = null;
              this.pendingCoalescedScheduled = false;
              dropped?.resolvers.forEach((r) => r());
              return;
            }
            if (this.pendingCoalescedInput !== null) {
              this.drainCoalescedToEditChain();
            } else {
              this.pendingCoalescedScheduled = false;
            }
          };
          if (this.editInFlightCount > 0) {
            void this.editChain.finally(() => queueMicrotask(scheduleFlush));
          } else {
            queueMicrotask(scheduleFlush);
          }
        }
      });
    }
    return this.enqueueEdit(async () => {
      await this.executeTextInsert(text, pane, id);
    });
  }

  private async executeTextInsert(
    text: string,
    pane: EditorViewId,
    expectedBufferId?: string,
  ): Promise<void> {
    const id = expectedBufferId ?? this.bufferIdForPane(pane);
    if (!id || this.bufferIdForPane(pane) !== id || !this.guardWritable()) return;
    const viewId = this.viewIdForPane(pane);
    if (pane === 'primary') {
      this.resetHippieSession();
    }

    // Optional commitCharacters auto-accept (WebStorm setting, off by default)
    if (
      pane === 'primary' &&
      text.length === 1 &&
      this.completionOpen() &&
      this.insertSelectedOnCommitChars()
    ) {
      const active = this.completionItems()[this.completionIndex()];
      if (active?.commitCharacters?.includes(text)) {
        await this.acceptCompletion(active, 'insert');
        const afterCommit = await this.backend.insertWithAutoClose(id, text, viewId);
        this.applyMutatedFrame(pane, id, afterCommit);
        return;
      }
    }

    // Mirrored snippet tabstop editing (keeps subsequent tabstops shifted & mirrors `$1` live)
    if (pane === 'primary' && this.activeSnippetSession()) {
      const curSession = this.activeSnippetSession()!;
      const curFrame = this.primaryFrame();
      const primaryCaret = curFrame?.carets[0];
      if (curFrame && primaryCaret) {
        const fullText = await this.ensureIntelligenceText(true);
        const mirrored = editActiveTabstopMirrored(
          curSession,
          fullText,
          primaryCaret.anchor,
          primaryCaret.head,
          'insert',
          text,
        );
        if (mirrored) {
          const edited = this.backend.applyBatchEdits
            ? await this.backend.applyBatchEdits(id, mirrored.edits, mirrored.primaryIndex)
            : await this.backend.replaceRange(
                id,
                mirrored.edits[0]!.start,
                mirrored.edits[0]!.end,
                mirrored.edits[0]!.newText,
              );
          const positioned = await this.backend.setCaret(id, mirrored.nextCaret, viewId);
          this.activeSnippetSession.set(mirrored.nextSession);
          this.applyMutatedFrame(pane, id, positioned ?? edited);
          await this.syncActiveBufferText();
          return;
        }
        this.dismissSnippetSession();
      }
    }

    if (pane === 'primary' && !this.activeSnippetSession()) {
      const linkedApplied = await this.tryApplyLinkedEdit(id, 'insert', text, viewId);
      if (linkedApplied) {
        return;
      }
    }

    // Check for 0 ms client-side ghost continuation slicing before inserting text.
    const prevGhostCandidates =
      pane === 'primary' && this.activeGhostText() ? this.ghostCandidates() : [];
    const continuationCandidates =
      prevGhostCandidates.length > 0
        ? sliceInlineCandidatesOnTypedText(prevGhostCandidates, text)
        : [];

    const frame =
      text.length === 1
        ? await this.backend.insertWithAutoClose(id, text, viewId)
        : await this.backend.insertText(id, text, viewId);
    this.applyMutatedFrame(pane, id, frame);

    if (pane === 'primary') {
      if (continuationCandidates.length > 0 && !this.completionOpen()) {
        this.cancelPendingInlineCompletion();
        this.ghostCandidates.set(continuationCandidates);
        this.ghostCandidateIndex.set(0);
        this.ghostAnchorBufferId.set(id);
        this.ghostAnchorPosition.set({ line: frame.caret.line, column: frame.caret.column });
        this.ghostDismissed.set(false);
      } else {
        this.clearGhostCompletion(false);
      }

      const lastChar = text.slice(-1);
      const isTriggerChar =
        text === '.' ||
        text === ':' ||
        text === '<' ||
        text === '/' ||
        (text === '@' && isJsDocLanguage(frame.language));
      const isIdentifierChar = lastChar.length === 1 && /^[\p{L}\p{N}_$]$/u.test(lastChar);

      if (isTriggerChar) {
        this.cancelAutoPopupTimer();
        if (text === '/') {
          const full = await this.ensureIntelligenceText(true);
          if (detectPathCompletionContext(full, frame.language, frame.caret)) {
            void this.triggerCompletions({ triggerKind: 2, triggerCharacter: '/' });
          } else if (this.completionOpen()) {
            this.closeCompletionPopup();
          }
        } else {
          void this.triggerCompletions({ triggerKind: 2, triggerCharacter: text });
        }
      } else if (isIdentifierChar) {
        if (this.completionOpen()) {
          this.refreshOpenCompletionAfterEdit(frame, false);
        } else if (
          this.autoPopupEnabled() &&
          !this.lspDisabledByProfile() &&
          !this.fullTextSyncDisabledByProfile() &&
          !this.isInsideCommentOrString(frame, frame.caret)
        ) {
          this.cancelAutoPopupTimer();
          const delay = Math.max(0, Math.min(500, this.autoPopupDelayMs()));
          this.autoPopupTimer = setTimeout(() => {
            this.autoPopupTimer = null;
            if (!this.destroyed && !this.completionOpen()) {
              void this.triggerCompletions({ triggerKind: 1 });
            }
          }, delay);
        }
      } else if (text === '(' || text === ',') {
        if (this.completionOpen()) {
          this.closeCompletionPopup();
        }
        if (this.showParameterInfoPopup() && !this.fullTextSyncDisabledByProfile()) {
          const full = await this.ensureIntelligenceText();
          const filePath = this.activeBuffer()?.path ?? this.activeBuffer()?.title ?? undefined;
          const sig = await this.intelligence.provideSignatureHelp(
            full,
            frame.language,
            frame.caret,
            filePath,
          );
          this.signatureHelp.set(sig);
        }
      } else {
        this.cancelAutoPopupTimer();
        if (this.completionOpen()) {
          this.closeCompletionPopup();
        }
      }

      if (
        continuationCandidates.length === 0 &&
        !this.completionOpen() &&
        !this.activeSnippetSession()
      ) {
        this.scheduleInlineCompletion();
      }
    }
  }

  private async ensureIntelligenceText(forceFresh = false): Promise<string> {
    const id = this.activeBufferId();
    if (!id || this.fullTextSyncDisabledByProfile()) return '';
    if (!forceFresh) {
      const cached = this.activeBufferFullText();
      if (cached) return cached;
    }
    const text = await this.backend.getBufferText(id);
    if (!this.destroyed && this.activeBufferId() === id) {
      this.activeBufferFullText.set(text);
    }
    return text;
  }

  private scheduleMetadataRefresh(): void {
    if (this.metadataRefreshTimer !== null) {
      clearTimeout(this.metadataRefreshTimer);
    }
    this.metadataRefreshTimer = setTimeout(() => {
      this.metadataRefreshTimer = null;
      if (!this.destroyed) {
        void this.refreshDeferredMetadata();
      }
    }, 180);
  }

  private async refreshDeferredMetadata(): Promise<void> {
    const id = this.activeBufferId();
    if (!id || this.destroyed || this.isImageActiveBuffer()) return;
    const isPushed = this.derivedSubscribedBufferId === id;
    if (!isPushed && this.backend.getMinimapSlice && this.minimapVisible()) {
      try {
        const slice = await this.backend.getMinimapSlice(id, 600);
        if (!this.destroyed && this.activeBufferId() === id) {
          this.minimapLinesState.set(slice);
        }
      } catch {
        // Ignore if buffer closed concurrently.
      }
    }
    if (!isPushed && !this.foldingDisabledByProfile() && this.backend.getBufferFolds) {
      try {
        const folds = await this.backend.getBufferFolds(id);
        if (!this.destroyed && this.activeBufferId() === id) {
          this.backendFoldRanges.set(folds);
        }
      } catch {
        // Ignore if buffer closed concurrently.
      }
    }
    const activePath = this.activeBuffer()?.path ?? null;
    if (activePath && !this.lspDisabledByProfile()) {
      if (this.intelligence.provideFoldingRanges && !this.foldingDisabledByProfile()) {
        void this.intelligence
          .provideFoldingRanges(activePath)
          .then((lspFolds) => {
            if (!this.destroyed && this.activeBufferId() === id) {
              this.lspFoldRanges.set(
                lspFolds.map((f) => ({
                  startLine: f.startLine,
                  endLine: f.endLine,
                  kind:
                    f.kind === 'comment'
                      ? 'comment'
                      : f.kind === 'imports'
                        ? 'imports'
                        : f.kind === 'region'
                          ? 'region'
                          : 'block',
                  label: f.kind ?? 'region',
                  collapsed: false,
                })),
              );
            }
          })
          .catch(() => undefined);
      }
      if (this.intelligence.provideDocumentLinks) {
        void this.intelligence
          .provideDocumentLinks(activePath)
          .then((links) => {
            if (!this.destroyed && this.activeBufferId() === id) {
              this.documentLinks.set(links);
            }
          })
          .catch(() => undefined);
      }
      if (
        this.intelligence.refreshSemanticTokens &&
        !this.largeFileProfile().disableSemanticTokens
      ) {
        const semSeq = ++this.semanticRefreshSeq;
        void this.intelligence
          .refreshSemanticTokens(activePath)
          .then((updated) => {
            if (
              updated &&
              !this.destroyed &&
              semSeq === this.semanticRefreshSeq &&
              this.activeBufferId() === id
            ) {
              void this.refreshPrimaryFrame();
            }
          })
          .catch(() => undefined);
      }
    }
    // Only materialize full text when Markdown/SVG preview needs it (never during normal code editing).
    const needsFullText =
      !this.fullTextSyncDisabledByProfile() &&
      (this.isMarkdownActiveBuffer() ||
        this.isSvgActiveBuffer() ||
        (!this.backend.getBufferFolds && !isPushed));
    if (needsFullText) {
      await this.syncActiveBufferText();
    }
  }

  private async refreshViewportBrackets(pane: EditorViewId): Promise<void> {
    if (
      !this.bracketColorization() ||
      this.bracketsDisabledByProfile() ||
      !this.backend.getBracketColors
    ) {
      return;
    }
    const id = this.bufferIdForPane(pane);
    const frame = this.frameForPane(pane);
    if (!id || !frame) return;
    try {
      const spans = await this.backend.getBracketColors(
        id,
        frame.firstLine,
        Math.max(frame.lines.length, this.effectiveVisibleRows()),
      );
      if (this.destroyed || this.bufferIdForPane(pane) !== id) return;
      if (pane === 'secondary') {
        this.secondaryBracketSpans.set(spans);
      } else {
        this.primaryBracketSpans.set(spans);
      }
    } catch {
      // Ignore if buffer closed concurrently.
    }
  }

  private async readSingleLineSelection(): Promise<string | null> {
    const id = this.activeBufferId();
    if (!id) return null;
    const payload = await this.backend.getSelectedText(id);
    if (payload.wholeLine) return null;
    const candidate = payload.segments.find((segment) => segment.length > 0) ?? payload.text;
    if (!candidate || candidate.includes('\n') || candidate.includes('\r')) {
      return null;
    }
    return candidate;
  }

  private scheduleFindInputFocus(): void {
    const focusNow = () => {
      const bar = this.findBar();
      if (!bar) return false;
      bar.focusInput(this.searchQuery());
      return true;
    };
    if (focusNow()) {
      queueMicrotask(() => {
        focusNow();
      });
      return;
    }
    afterNextRender(
      () => {
        focusNow();
      },
      { injector: this.injector },
    );
  }

  private resolveInitialMatchIndex(matches: readonly SearchMatch[]): number {
    if (matches.length === 0) return 0;
    const frame = this.primaryFrame();
    if (!frame) return 0;
    const primary = frame.carets[0];
    if (primary) {
      const [start, end] =
        primary.anchor.line < primary.head.line ||
        (primary.anchor.line === primary.head.line && primary.anchor.column <= primary.head.column)
          ? [primary.anchor, primary.head]
          : [primary.head, primary.anchor];
      const exactIdx = matches.findIndex(
        (m) =>
          m.start.line === start.line &&
          m.start.column === start.column &&
          m.end.line === end.line &&
          m.end.column === end.column,
      );
      if (exactIdx >= 0) return exactIdx;
    }
    const caret = frame.caret;
    const atOrAfterIdx = matches.findIndex(
      (m) =>
        m.start.line > caret.line ||
        (m.start.line === caret.line && m.start.column >= caret.column),
    );
    return atOrAfterIdx >= 0 ? atOrAfterIdx : 0;
  }

  private async runSearch(): Promise<void> {
    const id = this.activeBufferId();
    const query = this.searchQuery();
    if (!id) return;
    if (!query) {
      this.searchMatches.set([]);
      const frame = await this.backend.setDecorations(id, 'search', []);
      this.primaryFrame.set(frame);
      return;
    }
    try {
      const matches = await this.backend.search(id, query, this.searchOptions());
      this.searchMatches.set(matches);
      this.activeMatchIndex.set(this.resolveInitialMatchIndex(matches));
      const frame = await this.backend.setDecorations(
        id,
        'search',
        matches.map((m) => ({
          owner: 'search',
          kind: 'searchHit',
          startLine: m.start.line,
          startCol: m.start.column,
          endLine: m.end.line,
          endCol: m.end.column,
        })),
      );
      this.primaryFrame.set(frame);
    } catch {
      this.searchMatches.set([]);
    }
  }

  private scheduleCaretIntelligenceRefresh(filePath: string, pos: EditorPosition): void {
    if (
      !this.intelligence.provideDocumentHighlights &&
      !this.intelligence.provideLinkedEditingRanges
    ) {
      return;
    }
    if (this.caretIntelligenceTimer !== null) {
      clearTimeout(this.caretIntelligenceTimer);
    }
    const seq = ++this.caretIntelligenceSeq;
    this.caretIntelligenceTimer = setTimeout(() => {
      this.caretIntelligenceTimer = null;
      if (this.destroyed || seq !== this.caretIntelligenceSeq) return;
      if (this.intelligence.provideDocumentHighlights) {
        void this.intelligence
          .provideDocumentHighlights(filePath, pos)
          .then((items) => {
            if (!this.destroyed && seq === this.caretIntelligenceSeq) {
              this.documentHighlights.set(items);
            }
          })
          .catch(() => undefined);
      }
      if (this.intelligence.provideLinkedEditingRanges) {
        void this.intelligence
          .provideLinkedEditingRanges(filePath, pos)
          .then((res) => {
            if (!this.destroyed && seq === this.caretIntelligenceSeq) {
              this.linkedEditingRanges.set(res && res.ranges.length >= 2 ? res.ranges : []);
            }
          })
          .catch(() => undefined);
      }
    }, 240);
  }

  private findDocumentLinkAt(pos: EditorPosition): EditorDocumentLink | null {
    for (const link of this.documentLinks()) {
      const afterStart =
        pos.line > link.start.line ||
        (pos.line === link.start.line && pos.column >= link.start.column);
      const beforeEnd =
        pos.line < link.end.line || (pos.line === link.end.line && pos.column <= link.end.column);
      if (afterStart && beforeEnd) {
        return link;
      }
    }
    return null;
  }

  private async tryApplyLinkedEdit(
    bufferId: string,
    op: 'insert' | 'deleteBackward' | 'deleteForward',
    insertText: string,
    viewId: EditorViewId,
  ): Promise<boolean> {
    const ranges = this.linkedEditingRanges();
    if (ranges.length < 2 || !this.backend.applyBatchEdits) {
      return false;
    }
    if (op === 'insert' && (!insertText || /[\r\n\s]/.test(insertText))) {
      return false;
    }
    const frame = this.primaryFrame();
    const caret = frame?.carets[0];
    if (!frame || !caret || frame.carets.length !== 1) {
      return false;
    }
    const [selStart, selEnd] =
      compareEditorPos(caret.anchor, caret.head) <= 0
        ? [caret.anchor, caret.head]
        : [caret.head, caret.anchor];
    if (selStart.line !== selEnd.line) {
      return false;
    }
    const primaryIdx = ranges.findIndex(
      (r) =>
        r.start.line === r.end.line &&
        r.start.line === selStart.line &&
        selStart.column >= r.start.column &&
        selEnd.column <= r.end.column,
    );
    if (primaryIdx < 0) {
      return false;
    }
    const primary = ranges[primaryIdx]!;
    const relStart = selStart.column - primary.start.column;
    const relEnd = selEnd.column - primary.start.column;
    const primaryLen = primary.end.column - primary.start.column;

    let editRelStart = relStart;
    let editRelEnd = relEnd;
    let replacement = insertText;
    if (op === 'deleteBackward') {
      if (relStart === relEnd) {
        if (relStart <= 0) return false;
        editRelStart = relStart - 1;
        editRelEnd = relStart;
      }
      replacement = '';
    } else if (op === 'deleteForward') {
      if (relStart === relEnd) {
        if (relStart >= primaryLen) return false;
        editRelStart = relStart;
        editRelEnd = relStart + 1;
      }
      replacement = '';
    }

    const insertedCpLen = Array.from(replacement).length;
    const delta = insertedCpLen - (editRelEnd - editRelStart);
    const edits: BatchTextEdit[] = [];
    for (const r of ranges) {
      if (r.start.line !== r.end.line) return false;
      const rLen = r.end.column - r.start.column;
      if (editRelEnd > rLen) return false;
      edits.push({
        start: { line: r.start.line, column: r.start.column + editRelStart },
        end: { line: r.start.line, column: r.start.column + editRelEnd },
        newText: replacement,
      });
    }

    const updatedFrame = await this.backend.applyBatchEdits(bufferId, edits, primaryIdx, viewId);
    let sameLineShift = 0;
    const nextRanges = ranges.map((r) => {
      const priorShift = r.start.line === primary.start.line ? sameLineShift : 0;
      const shiftedStart = { line: r.start.line, column: r.start.column + priorShift };
      const shiftedEnd = {
        line: r.end.line,
        column: Math.max(shiftedStart.column, r.end.column + priorShift + delta),
      };
      if (r.start.line === primary.start.line) {
        sameLineShift += delta;
      }
      return { start: shiftedStart, end: shiftedEnd };
    });
    const nextPrimary = nextRanges[primaryIdx]!;
    const nextCaret: EditorPosition = {
      line: nextPrimary.start.line,
      column: nextPrimary.start.column + editRelStart + insertedCpLen,
    };
    const positioned = await this.backend.setCaret(bufferId, nextCaret, viewId);
    this.linkedEditingRanges.set(nextRanges);
    this.applyMutatedFrame('primary', bufferId, positioned ?? updatedFrame);
    await this.syncActiveBufferText();
    return true;
  }

  private async refreshBufferList(): Promise<void> {
    this.buffers.set(await this.backend.listBuffers());
  }

  private async syncActiveBufferText(): Promise<void> {
    const id = this.activeBufferId();
    if (!id || this.fullTextSyncDisabledByProfile()) {
      if (!id) this.activeBufferFullText.set('');
      return;
    }
    this.activeBufferFullText.set(await this.backend.getBufferText(id));
  }

  private async refreshPrimaryFrame(): Promise<void> {
    const id = this.activeBufferId();
    if (!id) return;
    const frame = await this.backend.getViewportFrame(
      id,
      this.primaryFirstLine(),
      this.effectiveVisibleRows(),
      this.effectiveWordWrap() ? 0 : this.primaryFirstCol(),
      this.frameRequestCols(),
      'primary',
    );
    this.setFrameForPane('primary', frame);
    if (frame.viewportBrackets === undefined) {
      void this.refreshViewportBrackets('primary');
    }
  }

  private async refreshSecondaryFrame(): Promise<void> {
    const id = this.secondaryBufferId() ?? this.activeBufferId();
    if (!id || !this.splitEnabled()) return;
    const frame = await this.backend.getViewportFrame(
      id,
      this.secondaryFirstLine(),
      this.effectiveVisibleRows(),
      this.effectiveWordWrap() ? 0 : this.secondaryFirstCol(),
      this.effectiveWordWrap()
        ? 4096
        : Math.max(this.visibleCols(), this.secondaryVisibleCols() + 16),
      this.viewIdForPane('secondary'),
    );
    this.setFrameForPane('secondary', frame);
    if (frame.viewportBrackets === undefined) {
      void this.refreshViewportBrackets('secondary');
    }
  }
}

function normalizeEditPath(pathOrUri: string): string {
  const withoutScheme = pathOrUri.startsWith('file://')
    ? decodeURIComponent(pathOrUri.slice('file://'.length))
    : pathOrUri;
  return withoutScheme.replace(/\\/g, '/').replace(/^\/([A-Za-z]:\/)/, '$1');
}
