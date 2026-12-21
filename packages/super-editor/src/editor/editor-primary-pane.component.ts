import { Component, ElementRef, ViewEncapsulation, inject, viewChild } from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { EditorBookmarkMarker } from '../editor-intelligence.models';
import { EditorInlineEditZoneComponent } from '../editor-inline-edit-zone.component';
import { EditorMinimapComponent } from '../editor-minimap.component';
import { EditorNextEditBannerComponent } from '../editor-next-edit-banner.component';
import { EditorHunkPeekComponent } from '../editor-deferred-overlays.component';
import { EditorPeekZoneComponent } from '../editor-overlays.component';
import { EditorInlineEditZoneHandle, SUPER_EDITOR_HOST } from './editor-host.token';

@Component({
  selector: 'dc-editor-primary-pane',
  imports: [
    DcIconComponent,
    EditorHunkPeekComponent,
    EditorInlineEditZoneComponent,
    EditorMinimapComponent,
    EditorNextEditBannerComponent,
    EditorPeekZoneComponent,
  ],
  host: { style: 'display: contents' },
  encapsulation: ViewEncapsulation.None,
  styleUrls: ['./editor-pane-core.css', './editor-pane-decorations.css'],
  template: `
    <div class="se-pane-body">
      <div class="se-viewport-column">
        <div
          #primaryViewport
          id="se-primary-viewport"
          class="se-viewport"
          [class.se-nav-modifier]="se.navModifierActive()"
          [class.se-viewport-unfocused]="!se.editorFocused()"
          [class.se-pane-focused]="
            se.splitEnabled() && se.activePane() === 'primary' && se.editorFocused()
          "
          [style.--se-line-height-px.px]="se.lineHeightPx()"
          role="presentation"
          (wheel)="se.onViewportWheel($event, 'primary')"
          (mousedown)="se.onViewportMouseDown($event, 'primary')"
          (click)="se.onViewportClick($event, 'primary')"
          (pointerdown)="se.onViewportPointerDown($event, 'primary')"
          (pointermove)="se.onViewportPointerMove($event, 'primary')"
          (pointerup)="se.onViewportPointerUp($event, 'primary')"
          (pointercancel)="se.onViewportPointerUp($event, 'primary')"
          (pointerleave)="se.onViewportPointerLeave()"
          (contextmenu)="se.onEditorContextMenu($event)"
        >
          <textarea
            #imeInput
            class="se-ime-capture"
            data-dc-editor-surface="true"
            [attr.role]="se.completionOpen() ? 'combobox' : 'textbox'"
            [attr.aria-multiline]="se.completionOpen() ? null : 'true'"
            aria-roledescription="code editor"
            aria-label="Code editor input"
            [attr.aria-readonly]="se.readOnly()"
            [attr.aria-expanded]="se.completionOpen() ? 'true' : null"
            [attr.aria-controls]="se.completionOpen() ? 'dc-comp-listbox' : null"
            [attr.aria-activedescendant]="se.activeCompletionOptionId()"
            [style.top.px]="se.imeTopPx()"
            [style.left.px]="se.imeLeftPx()"
            autocomplete="off"
            autocorrect="off"
            autocapitalize="off"
            writingsuggestions="false"
            spellcheck="false"
            (focus)="se.onImeFocus('primary')"
            (blur)="se.onImeBlur('primary')"
            (compositionstart)="se.onCompositionStart()"
            (compositionend)="se.onCompositionEnd($event, 'primary')"
            (input)="se.onImeInput($event, 'primary')"
            (select)="se.onImeSelectionChange('primary')"
            (paste)="se.onImePaste($event, 'primary')"
            (copy)="se.onImeCopy($event, 'primary')"
            (cut)="se.onImeCut($event, 'primary')"
            (keydown)="se.onEditorKeydown($event, 'primary')"
            (keyup)="!($event.metaKey || $event.ctrlKey) && se.navModifierActive.set(false)"
          ></textarea>

          @if (se.showVerticalRuler()) {
            <div
              class="se-vertical-ruler"
              [style.left.px]="se.verticalRulerLeftPx()"
              aria-hidden="true"
            ></div>
          }

          @if (se.crossFileNextEditProposal(); as cfProp) {
            @defer (when se.crossFileNextEditProposal() !== null) {
              <dc-editor-next-edit-banner
                [proposal]="cfProp"
                (jumpRequested)="se.handleNextEditTab()"
                (dismissRequested)="se.clearNextEditProposal()"
              />
            }
          }

          @for (line of se.primaryLines(); track line.lineNumber) {
            @if (line.codeLenses.length > 0) {
              <div class="se-codelens-row">
                @for (lens of line.codeLenses; track lens.label) {
                  <button type="button" class="se-codelens-btn" (click)="se.onCodeLensClick(lens)">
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
              [attr.data-tag-depth]="se.tagDepthForLine(line.lineNumber)"
            >
              <div
                class="se-gutter"
                (pointerdown)="se.onGutterPointerDown($event, line, 'primary')"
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
                    (click)="se.toggleHunkPeek($event, hunk)"
                  ></button>
                }
                <span class="se-linenum">{{ line.displayLineNumber }}</span>
                <span class="se-gutter-actions">
                  @if (line.bookmark; as bm) {
                    <button
                      type="button"
                      class="se-bm-badge"
                      [class.mnemonic]="!!bm.mnemonic"
                      data-testid="editor-gutter-bookmark"
                      [attr.data-mnemonic]="bm.mnemonic ?? null"
                      [attr.data-anonymous]="bm.mnemonic ? null : 'true'"
                      [attr.aria-label]="bookmarkAriaLabel(bm)"
                      [title]="bookmarkTooltip(bm)"
                      (pointerdown)="$event.stopPropagation()"
                      (click)="onGutterBookmarkClick($event, bm.lineNumber)"
                    >
                      @if (bm.mnemonic) {
                        {{ bm.mnemonic }}
                      } @else {
                        <dc-icon name="bookmark" [size]="10" tone="accent" />
                      }
                    </button>
                  }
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
                      (click)="se.openColorPicker($event, swatch)"
                    ></button>
                  }
                  @if (line.runnableScript; as scriptName) {
                    <button
                      type="button"
                      class="se-run-btn"
                      [attr.aria-label]="'Run script ' + scriptName"
                      [title]="'Run ' + scriptName"
                      (click)="se.onRunScript($event, scriptName)"
                    >
                      <dc-icon name="play" [size]="15" tone="success" />
                    </button>
                    <button
                      type="button"
                      class="se-run-btn"
                      [attr.aria-label]="'Debug script ' + scriptName"
                      [title]="'Debug ' + scriptName"
                      (click)="se.onDebugScript($event, scriptName)"
                    >
                      <dc-icon name="debug" [size]="13" tone="accent" />
                    </button>
                  }
                  @if (!line.runnableScript && line.runnableTest; as testName) {
                    <button
                      type="button"
                      class="se-run-btn"
                      data-testid="editor-gutter-run-test"
                      [attr.data-test-status]="line.testMarker?.status ?? 'pending'"
                      [attr.aria-label]="'Run test ' + testName"
                      [title]="'Run test: ' + testName"
                      (click)="runGutterTest($event, line, testName)"
                    >
                      <dc-icon
                        [name]="testIcon(line.testMarker?.status)"
                        [size]="13"
                        [tone]="testTone(line.testMarker?.status)"
                        [spin]="line.testMarker?.status === 'running'"
                      />
                    </button>
                    @if (canDebugGutterTest(line.testMarker)) {
                      <button
                        type="button"
                        class="se-run-btn"
                        data-testid="editor-gutter-debug-test"
                        [attr.aria-label]="'Debug test ' + testName"
                        [title]="'Debug test: ' + testName"
                        (click)="debugGutterTest($event, line, testName)"
                      >
                        <dc-icon name="debug" [size]="12" tone="accent" />
                      </button>
                    }
                  }
                  @if (
                    se.activeNextEditProposal()?.targetBufferId === se.activeBufferId() &&
                    se.activeNextEditProposal()?.startLine === line.lineNumber
                  ) {
                    <span
                      class="se-gutter-next-edit"
                      data-testid="next-edit-gutter-marker"
                      [title]="
                        'Next Edit: ' +
                        (se.activeNextEditProposal()?.rationale || 'Predicted edit') +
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
                      (click)="se.toggleFold($event, line.lineNumber)"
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
                [class.se-code-wrapped]="se.effectiveWordWrap()"
                [class.se-line-rtl]="line.hasRtl"
                [attr.dir]="line.hasRtl ? 'auto' : null"
                [style.tab-size]="se.activeTabSize()"
                [attr.data-line]="line.lineNumber"
                aria-hidden="true"
                (pointerdown)="se.onCodeLinePointerDown($event, line, 'primary')"
              >
                @for (rect of line.selectionRects; track $index) {
                  <span
                    class="se-sel-rect"
                    [style.top.px]="rect.topPx"
                    [style.height.px]="se.lineHeightPx()"
                    [style.left.px]="rect.startVisualCol * se.charWidthPx() + 12"
                    [style.width.px]="rect.widthVisualCols * se.charWidthPx()"
                    aria-hidden="true"
                  ></span>
                }
                @for (tabRect of se.snippetTabstopRectsForLine(line.lineNumber); track $index) {
                  <span
                    class="se-snippet-tabstop"
                    [class.active]="tabRect.active"
                    [style.height.px]="se.lineHeightPx()"
                    [style.left.px]="tabRect.startCol * se.charWidthPx() + 12"
                    [style.width.px]="se.Math.max(4, tabRect.widthCols * se.charWidthPx())"
                    aria-hidden="true"
                  ></span>
                }
                @for (rp of line.remotePresences; track rp.participantId) {
                  @if (rp.selectionStartCol !== null && rp.selectionWidthCols > 0) {
                    <span
                      class="se-remote-sel"
                      [style.--se-remote-color]="rp.colorToken"
                      [style.left.px]="rp.selectionStartCol * se.charWidthPx() + 12"
                      [style.width.px]="rp.selectionWidthCols * se.charWidthPx()"
                      aria-hidden="true"
                    ></span>
                  }
                }
                @for (wrapRow of line.wrapRows; track wrapRow.rowIndex; let isLastWrap = $last) {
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
                          (click)="se.toggleFold($event, line.lineNumber)"
                        >
                          ... ({{ line.foldedLineCount }} lines)
                        </button>
                      }
                      @for (hint of line.inlayHints; track hint.column + hint.label) {
                        <span class="se-inlay-hint" aria-hidden="true">{{ hint.label }}</span>
                      }
                      @if (se.activeNextEditProposal(); as neProp) {
                        @if (
                          neProp.targetBufferId === se.activeBufferId() &&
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
                              se.nextEditHintLabel()
                            }}</span>
                          </span>
                        }
                      }
                      @if (
                        line.isActiveLine && se.activeGhostText() && !se.effectiveScreenReaderMode()
                      ) {
                        @if (se.activeGhostFirstLine(); as ghostLine) {
                          <span class="se-ghost-text" aria-hidden="true">{{ ghostLine }}</span>
                        }
                        <span class="se-ghost-hint-chip" aria-hidden="true">{{
                          se.ghostHintLabel()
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
                      @if (se.showErrorLens() && line.inlineDiagnostic; as diag) {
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
                  !se.effectiveScreenReaderMode() &&
                  line.isActiveLine &&
                  se.activeGhostBlockLines().length > 0
                ) {
                  <div class="se-ghost-block" aria-hidden="true">
                    @for (ghostExtra of se.activeGhostBlockLines(); track $index) {
                      <div class="se-ghost-block-line">{{ ghostExtra || ' ' }}</div>
                    }
                  </div>
                }
                @for (rp of line.remotePresences; track rp.participantId) {
                  @if (rp.caretVisualCol >= 0) {
                    <span
                      class="se-remote-caret"
                      [style.--se-remote-color]="rp.colorToken"
                      [style.left.px]="rp.caretVisualCol * se.charWidthPx() + 12"
                      aria-hidden="true"
                    >
                      <span class="se-remote-flag">{{ rp.name }}</span>
                    </span>
                  }
                }
                @for (coord of line.caretCoords; track $index) {
                  <span
                    class="se-caret"
                    [class.block]="se.blockCaret()"
                    [style.top.px]="coord.topPx + 1"
                    [style.height.px]="se.lineHeightPx() - 2"
                    [style.left.px]="coord.leftPx + 12"
                    aria-hidden="true"
                  ></span>
                }
              </div>
            </div>

            @if (
              se.activeHunkPeek()?.startLine === line.lineNumber && se.activeHunkPeek();
              as peekHunk
            ) {
              @defer (when se.activeHunkPeek() !== null) {
                <dc-editor-hunk-peek
                  [hunk]="peekHunk"
                  (stageHunk)="se.stageGitHunk.emit($event)"
                  (revertHunk)="se.revertGitHunk.emit($event)"
                  (closed)="se.closeHunkPeek()"
                />
              }
            }

            @if (se.peekLocations().length > 0 && se.peekAnchorLine() === line.lineNumber) {
              @defer (when se.peekLocations().length > 0) {
                <dc-editor-peek-zone
                  [title]="se.peekTitle()"
                  [locations]="se.peekLocations()"
                  (openLocation)="se.onPeekOpenLocation($event)"
                  (closed)="se.peekLocations.set([])"
                />
              }
            }

            @if (se.inlineEditAnchor(); as ieAnchor) {
              @if (
                ieAnchor.bufferId === se.activeBufferId() && ieAnchor.endLine === line.lineNumber
              ) {
                @defer (when se.inlineEditAnchor() !== null) {
                  <dc-editor-inline-edit-zone
                    #inlineEditZone
                    [anchor]="ieAnchor"
                    [originalCode]="se.inlineEditOriginalCode()"
                    [proposedCode]="se.inlineEditProposedCode()"
                    [hunks]="se.inlineEditHunks()"
                    [streaming]="se.inlineEditStreaming()"
                    [errorMessage]="se.inlineEditError()"
                    [activeRulesCount]="se.inlineEditActiveRulesCount()"
                    [modelLabel]="se.inlineEditModelLabel()"
                    [enclosingNodeKind]="se.inlineEditEnclosingBlock()?.nodeKind ?? null"
                    [hasEnclosingBlockOption]="se.inlineEditEnclosingBlock() !== null"
                    [mentionOptions]="se.inlineEditMentionOptions()"
                    (submitted)="se.onInlineEditSubmitted($event)"
                    (scopeModeChanged)="se.onInlineEditScopeModeChanged($event)"
                    (hunkDecision)="se.onInlineEditHunkDecision($event)"
                    (mentionQueryChanged)="se.inlineEditMentionQueryChanged.emit($event)"
                    (mentionRequested)="se.inlineEditMentionRequested.emit($event)"
                    (applied)="se.onInlineEditApplied($event)"
                    (stopRequested)="se.inlineEditStopRequested.emit()"
                    (closed)="se.closeInlineEdit()"
                  />
                }
              }
            }
          }

          @if (se.peekLocations().length > 0 && !se.isPeekAnchorVisible()) {
            @defer (when se.peekLocations().length > 0) {
              <dc-editor-peek-zone
                [title]="se.peekTitle()"
                [locations]="se.peekLocations()"
                (openLocation)="se.onPeekOpenLocation($event)"
                (closed)="se.peekLocations.set([])"
              />
            }
          }
        </div>

        <!-- Virtual Horizontal Scrollbar (Prompt 049) -->
        @if (!se.effectiveWordWrap() && se.primaryMaxFirstCol() > 0) {
          <div
            class="se-hscroll"
            role="scrollbar"
            aria-label="Horizontal editor scrollbar"
            aria-controls="se-primary-viewport"
            aria-orientation="horizontal"
            [attr.aria-valuemin]="0"
            [attr.aria-valuemax]="se.primaryMaxFirstCol()"
            [attr.aria-valuenow]="se.primaryFirstCol()"
            (pointerdown)="se.onHScrollPointerDown($event, 'primary')"
            (pointermove)="se.onHScrollPointerMove($event, 'primary')"
            (pointerup)="se.onHScrollPointerUp($event)"
          >
            <div
              class="se-hscroll-thumb"
              [style.left.%]="se.hScrollLeftPct()"
              [style.width.%]="se.hScrollWidthPct()"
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
        [attr.aria-valuemax]="se.primaryFrame()?.totalLines ?? 1"
        [attr.aria-valuenow]="se.primaryFirstLine()"
        (pointerdown)="se.onVScrollPointerDown($event, 'primary')"
        (pointermove)="se.onVScrollPointerMove($event, 'primary')"
        (pointerup)="se.onVScrollPointerUp($event)"
      >
        <div
          class="se-vscroll-thumb"
          [style.top.%]="se.vScrollTopPct()"
          [style.height.%]="se.vScrollHeightPct()"
        ></div>
      </div>

      @if (se.minimapVisible()) {
        @defer (when se.minimapVisible()) {
          <dc-editor-minimap
            [lines]="se.minimapSampleLines()"
            [language]="se.primaryFrame()?.language ?? 'plainText'"
            [totalLines]="se.primaryFrame()?.totalLines ?? 1"
            [firstLine]="se.primaryFirstLine()"
            [visibleRows]="se.scrollRange.primaryFitRows()"
            [stripes]="se.overviewStripes()"
            (scrollToLine)="se.scrollPrimaryToLine($event)"
          />
        }
      }
    </div>
  `,
})
export class EditorPrimaryPaneComponent {
  readonly se = inject(SUPER_EDITOR_HOST);
  private readonly i18n = inject(I18nService);
  readonly imeInput = viewChild<ElementRef<HTMLTextAreaElement>>('imeInput');
  readonly primaryViewport = viewChild<ElementRef<HTMLElement>>('primaryViewport');
  readonly inlineEditZoneRef = viewChild<EditorInlineEditZoneHandle>('inlineEditZone');

  bookmarkAriaLabel(bm: EditorBookmarkMarker): string {
    return bm.mnemonic
      ? this.i18n.t('bookmarks.gutter.badgeMnemonicAria', {
          mnemonic: bm.mnemonic,
          line: bm.lineNumber,
        })
      : this.i18n.t('bookmarks.gutter.badgeAnonymousAria', { line: bm.lineNumber });
  }

  bookmarkTooltip(bm: EditorBookmarkMarker): string {
    const label = this.bookmarkAriaLabel(bm);
    return bm.description ? `${label} - ${bm.description}` : label;
  }

  onGutterBookmarkClick(event: MouseEvent, lineNumber: number): void {
    event.stopPropagation();
    if (event.shiftKey) {
      this.se.bookmarkToggled.emit(lineNumber);
    } else {
      this.se.bookmarkMnemonicRequested.emit(lineNumber);
    }
  }

  testIcon(status?: string): 'test-pass' | 'test-fail' | 'test-skip' | 'spinner' | 'play' {
    if (status === 'passed') return 'test-pass';
    if (status === 'failed' || status === 'error') return 'test-fail';
    if (status === 'skipped') return 'test-skip';
    return status === 'running' ? 'spinner' : 'play';
  }

  testTone(status?: string): 'success' | 'danger' | 'accent' | 'muted' {
    if (status === 'failed' || status === 'error') return 'danger';
    if (status === 'running') return 'accent';
    return status === 'skipped' ? 'muted' : 'success';
  }

  runGutterTest(
    ev: MouseEvent,
    line: {
      readonly lineNumber: number;
      readonly testMarker: {
        readonly fullName: string;
        readonly testId: string;
        readonly framework?: string;
      } | null;
    },
    fallbackName: string,
  ): void {
    this.se.onRunTest(
      ev,
      line.testMarker?.fullName ?? fallbackName,
      line.lineNumber,
      line.testMarker?.testId,
      line.testMarker?.framework,
    );
  }

  canDebugGutterTest(marker: { readonly supportsDebug?: boolean } | null): boolean {
    if (marker) {
      return marker.supportsDebug !== false;
    }
    const filePath = this.se.activeBuffer()?.path ?? '';
    return !/\.(?:cs|fs|php)$/i.test(filePath);
  }

  debugGutterTest(
    ev: MouseEvent,
    line: {
      readonly lineNumber: number;
      readonly testMarker: { readonly fullName: string; readonly framework?: string } | null;
    },
    fallbackName: string,
  ): void {
    this.se.onDebugTest(
      ev,
      line.testMarker?.fullName ?? fallbackName,
      line.lineNumber,
      line.testMarker?.framework,
    );
  }
}
