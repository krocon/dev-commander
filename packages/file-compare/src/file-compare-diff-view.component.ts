import {
  Component,
  DestroyRef,
  ElementRef,
  Injector,
  afterNextRender,
  inject,
  viewChild,
} from '@angular/core';
import { DcFileIconComponent, DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { FILE_COMPARE_HOST } from './file-compare.models';

@Component({
  selector: 'dc-file-compare-diff-view',
  imports: [DcFileIconComponent, DcIconComponent],
  host: { style: 'display: contents' },
  styleUrls: ['./file-compare-shared.css', './file-compare-diff-view.component.css'],
  template: `
    <!-- SIDE-BY-SIDE VIEW -->
    @if (fc.mode() === 'sideBySide' && !fc.isBinaryDiff()) {
      @if (fc.rawEditMode()) {
        <div class="dc-fc-raw-split">
          <div class="dc-fc-raw-pane">
            <div class="dc-fc-pane-header">
              <dc-file-icon [path]="fc.activeLeftLabel()" [size]="14" />
              <span class="dc-fc-pane-title">{{ fc.activeLeftLabel() }}</span>
            </div>
            <textarea
              class="dc-fc-textarea"
              aria-label="Left file content"
              [readOnly]="fc.leftReadOnly()"
              [value]="fc.leftContent()"
              (input)="fc.onRawContentChange('left', $event)"
            ></textarea>
          </div>
          <div class="dc-fc-raw-pane">
            <div class="dc-fc-pane-header">
              <dc-file-icon [path]="fc.activeRightLabel()" [size]="14" />
              <span class="dc-fc-pane-title">{{ fc.activeRightLabel() }}</span>
            </div>
            <textarea
              class="dc-fc-textarea"
              aria-label="Right file content"
              [readOnly]="fc.rightReadOnly()"
              [value]="fc.rightContent()"
              (input)="fc.onRawContentChange('right', $event)"
            ></textarea>
          </div>
        </div>
      } @else {
        <div class="dc-fc-sbs-headers">
          <div class="dc-fc-pane-header">
            @if (fc.leftReadOnly()) {
              <dc-icon name="lock" [size]="12" tone="muted" />
            }
            <dc-file-icon
              [path]="fc.paneMeta()?.left?.iconPath ?? fc.activeLeftLabel()"
              [size]="14"
            />
            @if (fc.embedded()) {
              <span class="dc-fc-pane-heading">
                <span
                  class="dc-fc-pane-title"
                  data-testid="fc-left-title"
                  [title]="fc.paneMeta()?.left?.tooltip ?? fc.activeLeftLabel()"
                  >{{ fc.activeLeftLabel() }}</span
                >
                @if (fc.paneMeta()?.left?.info; as info) {
                  <span class="dc-fc-pane-info" data-testid="fc-left-info">{{ info }}</span>
                }
              </span>
            } @else {
              <input
                type="text"
                class="dc-fc-path-input"
                aria-label="Left file path"
                [placeholder]="fc.activeLeftLabel()"
                [value]="fc.leftPath()"
                (input)="fc.onSidePathInput('left', $event)"
                (keydown.enter)="fc.loadSideFromDisk('left')"
              />
              <button
                type="button"
                class="dc-fc-mini-btn"
                title="Load left file from disk"
                [disabled]="!fc.leftPath().trim()"
                (click)="fc.loadSideFromDisk('left')"
              >
                Open
              </button>
              <button
                type="button"
                class="dc-fc-mini-btn"
                title="Save left file to disk"
                [disabled]="!fc.effectivePathForSide('left')"
                (click)="fc.saveSideToDisk('left')"
              >
                Save{{ fc.leftDirty() ? '*' : '' }}
              </button>
            }
          </div>
          <div class="dc-fc-gutter-header" aria-hidden="true">
            {{ fc.embedded() ? '' : 'Hunks' }}
          </div>
          <div class="dc-fc-pane-header">
            @if (fc.rightReadOnly()) {
              <dc-icon name="lock" [size]="12" tone="muted" />
            }
            <dc-file-icon
              [path]="fc.paneMeta()?.right?.iconPath ?? fc.activeRightLabel()"
              [size]="14"
            />
            @if (fc.embedded()) {
              <span class="dc-fc-pane-heading">
                <span
                  class="dc-fc-pane-title"
                  data-testid="fc-right-title"
                  [title]="fc.paneMeta()?.right?.tooltip ?? fc.activeRightLabel()"
                  >{{ fc.activeRightLabel() }}</span
                >
                @if (fc.paneMeta()?.right?.info; as info) {
                  <span class="dc-fc-pane-info" data-testid="fc-right-info">{{ info }}</span>
                }
              </span>
              @if (fc.rightDirty() && !fc.rightReadOnly() && !fc.showApplyButton()) {
                <span class="dc-fc-modified-badge" data-testid="fc-right-modified">
                  {{ fc.paneMeta()?.right?.dirtyLabel ?? i18n.t('compareClipboard.modified') }}
                </span>
              }
              @if (fc.showJumpToSource()) {
                <button
                  type="button"
                  class="dc-fc-header-jump-btn"
                  data-testid="fc-header-jump-to-source-btn"
                  [title]="i18n.t('compareClipboard.jumpToSource')"
                  [attr.aria-label]="i18n.t('compareClipboard.jumpToSource')"
                  (click)="fc.requestJumpToSource()"
                >
                  <dc-icon name="edit" [size]="12" />
                </button>
              }
              @if (fc.showApplyButton() && fc.rightDirty() && !fc.rightReadOnly()) {
                <button
                  type="button"
                  class="dc-fc-mini-btn dc-fc-apply-btn"
                  title="Apply modified right content to file"
                  (click)="fc.emitRightApply()"
                >
                  <dc-icon name="check" [size]="11" />
                  <span>Apply Changes</span>
                </button>
              }
            } @else {
              <input
                type="text"
                class="dc-fc-path-input"
                aria-label="Right file path"
                [placeholder]="fc.activeRightLabel()"
                [value]="fc.rightPath()"
                (input)="fc.onSidePathInput('right', $event)"
                (keydown.enter)="fc.loadSideFromDisk('right')"
              />
              <button
                type="button"
                class="dc-fc-mini-btn"
                title="Load right file from disk"
                [disabled]="!fc.rightPath().trim()"
                (click)="fc.loadSideFromDisk('right')"
              >
                Open
              </button>
              <button
                type="button"
                class="dc-fc-mini-btn"
                title="Save right file to disk"
                [disabled]="!fc.effectivePathForSide('right')"
                (click)="fc.saveSideToDisk('right')"
              >
                Save{{ fc.rightDirty() ? '*' : '' }}
              </button>
            }
          </div>
        </div>

        <div class="dc-fc-sbs-body">
          <!-- Left Pane (Virtualized Viewport Windowing for 50k+ Lines) -->
          <div
            #leftPane
            class="dc-fc-pane"
            role="region"
            tabindex="0"
            aria-label="Left diff pane"
            (scroll)="onPaneScroll('left', $event)"
          >
            <div
              class="dc-fc-rows"
              [style.height.px]="fc.totalContentHeightPx()"
              [style.min-width.ch]="fc.maxSideLineWidthCh()"
            >
              <div
                class="dc-fc-vslice"
                [style.transform]="'translateY(' + fc.virtualOffsetTopPx() + 'px)'"
              >
                @for (item of fc.visibleSideBySideRows(); track item.index) {
                  @if (item.skipCount !== null) {
                    <div class="dc-fc-row dc-fc-skip-row" [style.height.px]="fc.rowHeightPx">
                      <span class="dc-fc-lnum">...</span>
                      <button
                        type="button"
                        class="dc-fc-skip-btn"
                        (click)="fc.expandSkippedGap(item.rawStartIndex)"
                      >
                        ... {{ item.skipCount }} equal lines (click to expand) ...
                      </button>
                    </div>
                  } @else if (item.row; as row) {
                    <div
                      class="dc-fc-row"
                      [class.kind-added]="row.kind === 'added'"
                      [class.kind-removed]="row.kind === 'removed'"
                      [class.kind-modified]="row.kind === 'modified'"
                      [class.active-hunk]="row.hunkId !== null && row.hunkId === fc.activeHunkId()"
                      [style.height.px]="fc.rowHeightPx"
                    >
                      <span class="dc-fc-lnum">{{ leftNum(row.leftLine) }}</span>
                      <div class="dc-fc-code">
                        @if (row.leftLine !== null) {
                          @if (!fc.leftReadOnly() && fc.isEditing('left', row.leftLine)) {
                            <input
                              #inlineEditInput
                              type="text"
                              class="dc-fc-inline-input"
                              aria-label="Edit left line"
                              [value]="fc.editingCell()?.draft ?? ''"
                              (input)="fc.updateInlineDraft($event)"
                              (keydown.enter)="fc.commitInlineEdit()"
                              (keydown.escape)="
                                $event.preventDefault();
                                $event.stopPropagation();
                                fc.cancelInlineEdit()
                              "
                              (blur)="fc.commitInlineEdit()"
                            />
                          } @else if (fc.leftReadOnly()) {
                            <span class="dc-fc-readonly-line">
                              @if (row.leftSegments.length > 0) {
                                @for (seg of row.leftSegments; track $index) {
                                  <span [class.dc-fc-seg-emph]="seg.emphasized">{{
                                    seg.text
                                  }}</span>
                                }
                              } @else {
                                @for (tok of item.leftSyntax; track $index) {
                                  <span [class]="'fc-syn-' + tok.kind">{{ tok.text }}</span>
                                }
                              }
                            </span>
                          } @else {
                            <button
                              type="button"
                              class="dc-fc-line-btn"
                              [attr.aria-label]="'Edit left line ' + row.leftLine"
                              (click)="fc.beginInlineEdit('left', row.leftLine, row.leftText ?? '')"
                            >
                              @if (row.leftSegments.length > 0) {
                                @for (seg of row.leftSegments; track $index) {
                                  <span [class.dc-fc-seg-emph]="seg.emphasized">{{
                                    seg.text
                                  }}</span>
                                }
                              } @else {
                                @for (tok of item.leftSyntax; track $index) {
                                  <span [class]="'fc-syn-' + tok.kind">{{ tok.text }}</span>
                                }
                              }
                            </button>
                          }
                        } @else {
                          <span class="dc-fc-filler" aria-hidden="true"></span>
                        }
                      </div>
                    </div>
                    @if (row.rightLine !== null) {
                      @for (
                        comment of fc.inlineReviewCommentsForLine(row.rightLine);
                        track comment.id
                      ) {
                        <div
                          class="dc-fc-inline-review-comment"
                          data-testid="git-diff-inline-review-comment"
                          [attr.data-line]="comment.line"
                          [attr.data-severity]="comment.severity"
                          role="note"
                        >
                          <div class="dc-fc-irc-head">
                            <span class="dc-fc-irc-sev" [attr.data-severity]="comment.severity">{{
                              comment.severity
                            }}</span>
                            <span class="dc-fc-irc-cat">{{ comment.category }}</span>
                            <strong class="dc-fc-irc-title">{{ comment.title }}</strong>
                            <button
                              type="button"
                              class="dc-fc-mini-btn ai"
                              data-testid="git-diff-inline-fix-agent-btn"
                              (click)="fc.fixReviewCommentRequested.emit(comment)"
                            >
                              <dc-icon name="sparkles" [size]="11" tone="accent" />
                              <span>Fix with Agent</span>
                            </button>
                          </div>
                          <p class="dc-fc-irc-msg">{{ comment.message }}</p>
                          @if (comment.suggestedFix) {
                            <pre class="dc-fc-irc-fix">{{ comment.suggestedFix }}</pre>
                          }
                        </div>
                      }
                    }
                  }
                }
              </div>
            </div>
          </div>

          <!-- Center SVG Bezier Connector Gutter & One-Click Hunk Apply (Windowed) -->
          <div
            #gutterPane
            class="dc-fc-center-gutter"
            role="group"
            aria-label="Diff hunk connectors"
          >
            <div class="dc-fc-gutter-canvas" [style.height.px]="fc.totalContentHeightPx()">
              <svg
                class="dc-fc-bezier-svg"
                [attr.width]="fc.gutterWidthPx"
                [attr.height]="fc.totalContentHeightPx()"
                aria-hidden="true"
              >
                @for (conn of fc.visibleHunkConnectors(); track conn.hunk.id) {
                  <path
                    [attr.d]="conn.pathData"
                    class="dc-fc-connector"
                    [class.kind-added]="conn.kind === 'added'"
                    [class.kind-removed]="conn.kind === 'removed'"
                    [class.kind-modified]="conn.kind === 'modified'"
                    [class.active]="conn.hunk.id === fc.activeHunkId()"
                  />
                }
              </svg>

              @if (!fc.leftReadOnly() || !fc.rightReadOnly()) {
                @for (conn of fc.visibleHunkConnectors(); track conn.hunk.id) {
                  <div
                    class="dc-fc-hunk-actions"
                    [class.single-action]="fc.leftReadOnly() || fc.rightReadOnly()"
                    [style.top.px]="conn.buttonTopPx"
                  >
                    @if (!fc.rightReadOnly()) {
                      <button
                        type="button"
                        class="dc-fc-hunk-btn"
                        data-testid="fc-apply-hunk-right"
                        [attr.data-hunk-id]="conn.hunk.id"
                        [title]="
                          fc.usesDoubleChevronApply()
                            ? fc.applyHunkToRightLabelFor(conn.hunk.id + 1)
                            : fc.leftReadOnly()
                              ? 'Revert hunk (apply left to right)'
                              : 'Apply left hunk to right'
                        "
                        [attr.aria-label]="fc.applyHunkToRightLabelFor(conn.hunk.id + 1)"
                        (click)="fc.applyHunkToRight(conn.hunk)"
                      >
                        <dc-icon
                          [name]="fc.usesDoubleChevronApply() ? 'chevrons-right' : 'arrow-right'"
                          [size]="12"
                        />
                      </button>
                    }
                    @if (!fc.leftReadOnly()) {
                      <button
                        type="button"
                        class="dc-fc-hunk-btn"
                        title="Apply right hunk to left"
                        [attr.aria-label]="'Apply right hunk ' + (conn.hunk.id + 1) + ' to left'"
                        (click)="fc.applyHunkToLeft(conn.hunk)"
                      >
                        <dc-icon name="arrow-left" [size]="11" />
                      </button>
                    }
                  </div>
                }
              }
            </div>
          </div>

          <!-- Right Pane (Virtualized Viewport Windowing for 50k+ Lines) -->
          <div
            #rightPane
            class="dc-fc-pane"
            role="region"
            tabindex="0"
            aria-label="Right diff pane"
            (scroll)="onPaneScroll('right', $event)"
          >
            <div
              class="dc-fc-rows"
              [style.height.px]="fc.totalContentHeightPx()"
              [style.min-width.ch]="fc.maxSideLineWidthCh()"
            >
              <div
                class="dc-fc-vslice"
                [style.transform]="'translateY(' + fc.rightVirtualOffsetTopPx() + 'px)'"
              >
                @for (item of fc.visibleRightSideBySideRows(); track item.index) {
                  @if (item.skipCount !== null) {
                    <div class="dc-fc-row dc-fc-skip-row" [style.height.px]="fc.rowHeightPx">
                      <span class="dc-fc-lnum">...</span>
                      <button
                        type="button"
                        class="dc-fc-skip-btn"
                        (click)="fc.expandSkippedGap(item.rawStartIndex)"
                      >
                        ... {{ item.skipCount }} equal lines (click to expand) ...
                      </button>
                    </div>
                  } @else if (item.row; as row) {
                    <div
                      class="dc-fc-row"
                      [class.kind-added]="row.kind === 'added'"
                      [class.kind-removed]="row.kind === 'removed'"
                      [class.kind-modified]="row.kind === 'modified'"
                      [class.active-hunk]="row.hunkId !== null && row.hunkId === fc.activeHunkId()"
                      [style.height.px]="fc.rowHeightPx"
                    >
                      <span class="dc-fc-lnum">{{ rightNum(row.rightLine) }}</span>
                      <div class="dc-fc-code">
                        @if (row.rightLine !== null) {
                          @if (!fc.rightReadOnly() && fc.isEditing('right', row.rightLine)) {
                            <input
                              #inlineEditInput
                              type="text"
                              class="dc-fc-inline-input"
                              aria-label="Edit right line"
                              [value]="fc.editingCell()?.draft ?? ''"
                              (input)="fc.updateInlineDraft($event)"
                              (keydown.enter)="fc.commitInlineEdit()"
                              (keydown.escape)="
                                $event.preventDefault();
                                $event.stopPropagation();
                                fc.cancelInlineEdit()
                              "
                              (blur)="fc.commitInlineEdit()"
                            />
                          } @else if (fc.rightReadOnly()) {
                            <span
                              class="dc-fc-readonly-line"
                              (pointerdown)="fc.setFocusedRightLine(row.rightLine)"
                            >
                              @if (row.rightSegments.length > 0) {
                                @for (seg of row.rightSegments; track $index) {
                                  <span [class.dc-fc-seg-emph]="seg.emphasized">{{
                                    seg.text
                                  }}</span>
                                }
                              } @else {
                                @for (tok of item.rightSyntax; track $index) {
                                  <span [class]="'fc-syn-' + tok.kind">{{ tok.text }}</span>
                                }
                              }
                            </span>
                          } @else {
                            <button
                              type="button"
                              class="dc-fc-line-btn"
                              [attr.aria-label]="'Edit right line ' + row.rightLine"
                              (focus)="fc.setFocusedRightLine(row.rightLine)"
                              (click)="
                                fc.setFocusedRightLine(row.rightLine);
                                fc.beginInlineEdit('right', row.rightLine, row.rightText ?? '')
                              "
                            >
                              @if (row.rightSegments.length > 0) {
                                @for (seg of row.rightSegments; track $index) {
                                  <span [class.dc-fc-seg-emph]="seg.emphasized">{{
                                    seg.text
                                  }}</span>
                                }
                              } @else {
                                @for (tok of item.rightSyntax; track $index) {
                                  <span [class]="'fc-syn-' + tok.kind">{{ tok.text }}</span>
                                }
                              }
                            </button>
                          }
                        } @else {
                          <span class="dc-fc-filler" aria-hidden="true"></span>
                        }
                      </div>
                    </div>
                    @if (row.rightLine !== null) {
                      @for (
                        comment of fc.inlineReviewCommentsForLine(row.rightLine);
                        track comment.id
                      ) {
                        <div
                          class="dc-fc-inline-review-comment"
                          data-testid="git-diff-inline-review-comment"
                          [attr.data-line]="comment.line"
                          [attr.data-severity]="comment.severity"
                          role="note"
                        >
                          <div class="dc-fc-irc-head">
                            <span class="dc-fc-irc-sev" [attr.data-severity]="comment.severity">{{
                              comment.severity
                            }}</span>
                            <span class="dc-fc-irc-cat">{{ comment.category }}</span>
                            <strong class="dc-fc-irc-title">{{ comment.title }}</strong>
                            <button
                              type="button"
                              class="dc-fc-mini-btn ai"
                              data-testid="git-diff-inline-fix-agent-btn"
                              (click)="fc.fixReviewCommentRequested.emit(comment)"
                            >
                              <dc-icon name="sparkles" [size]="11" tone="accent" />
                              <span>Fix with Agent</span>
                            </button>
                          </div>
                          <p class="dc-fc-irc-msg">{{ comment.message }}</p>
                          @if (comment.suggestedFix) {
                            <pre class="dc-fc-irc-fix">{{ comment.suggestedFix }}</pre>
                          }
                        </div>
                      }
                    }
                  }
                }
              </div>
            </div>
          </div>
        </div>
      }
    }

    <!-- UNIFIED DIFF VIEW (Virtualized) -->
    @if (fc.mode() === 'unified' && !fc.isBinaryDiff()) {
      @if (fc.embedded()) {
        <div class="dc-fc-unified-revs">
          <div class="dc-fc-rev-line">
            <dc-icon name="lock" [size]="11" tone="muted" />
            <span
              class="dc-fc-rev-label"
              [title]="fc.paneMeta()?.left?.tooltip ?? fc.activeLeftLabel()"
              >{{ fc.activeLeftLabel() }}</span
            >
            @if (fc.paneMeta()?.left?.info; as info) {
              <span class="dc-fc-pane-info">{{ info }}</span>
            }
          </div>
          <div class="dc-fc-rev-line">
            <dc-icon [name]="fc.rightReadOnly() ? 'lock' : 'edit'" [size]="11" tone="muted" />
            <span
              class="dc-fc-rev-label"
              [title]="fc.paneMeta()?.right?.tooltip ?? fc.activeRightLabel()"
              >{{ fc.activeRightLabel() }}</span
            >
            @if (fc.paneMeta()?.right?.info; as info) {
              <span class="dc-fc-pane-info">{{ info }}</span>
            }
            @if (fc.rightDirty() && !fc.rightReadOnly()) {
              <span class="dc-fc-modified-badge" data-testid="fc-right-modified">
                {{ fc.paneMeta()?.right?.dirtyLabel ?? i18n.t('compareClipboard.modified') }}
              </span>
            }
          </div>
        </div>
      }
      <div
        #unifiedPane
        class="dc-fc-unified"
        aria-label="Unified diff view"
        (scroll)="onUnifiedScroll($event)"
      >
        <div
          class="dc-fc-rows"
          [style.height.px]="fc.totalUnifiedHeightPx()"
          [style.min-width.ch]="fc.maxUnifiedLineWidthCh()"
        >
          <div
            class="dc-fc-vslice"
            [style.transform]="'translateY(' + fc.unifiedVirtualOffsetTopPx() + 'px)'"
          >
            @for (item of fc.visibleUnifiedLines(); track item.index) {
              @if (item.skipCount !== null) {
                <div class="dc-fc-row unified dc-fc-skip-row" [style.height.px]="fc.rowHeightPx">
                  <span class="dc-fc-lnum">...</span>
                  <span class="dc-fc-lnum">...</span>
                  <button
                    type="button"
                    class="dc-fc-skip-btn"
                    (click)="fc.expandSkippedGap(item.rawStartIndex)"
                  >
                    ... {{ item.skipCount }} equal lines (click to expand) ...
                  </button>
                </div>
              } @else if (item.line; as line) {
                <div
                  class="dc-fc-row unified"
                  [class.kind-added]="line.kind === 'added'"
                  [class.kind-removed]="line.kind === 'removed'"
                  [style.height.px]="fc.rowHeightPx"
                  (pointerdown)="line.rightLine !== null && fc.setFocusedRightLine(line.rightLine)"
                >
                  <span class="dc-fc-lnum">{{ leftNum(line.leftLine) }}</span>
                  <span class="dc-fc-lnum">{{ rightNum(line.rightLine) }}</span>
                  <span class="dc-fc-prefix">
                    {{ line.kind === 'added' ? '+' : line.kind === 'removed' ? '-' : ' ' }}
                  </span>
                  <span class="dc-fc-unified-text">
                    @for (tok of item.syntax; track $index) {
                      <span [class]="'fc-syn-' + tok.kind">{{ tok.text }}</span>
                    }
                  </span>
                </div>
                @if (line.rightLine !== null) {
                  @for (
                    comment of fc.inlineReviewCommentsForLine(line.rightLine);
                    track comment.id
                  ) {
                    <div
                      class="dc-fc-inline-review-comment"
                      data-testid="git-diff-inline-review-comment"
                      [attr.data-line]="comment.line"
                      [attr.data-severity]="comment.severity"
                      role="note"
                    >
                      <div class="dc-fc-irc-head">
                        <span class="dc-fc-irc-sev" [attr.data-severity]="comment.severity">{{
                          comment.severity
                        }}</span>
                        <span class="dc-fc-irc-cat">{{ comment.category }}</span>
                        <strong class="dc-fc-irc-title">{{ comment.title }}</strong>
                        <button
                          type="button"
                          class="dc-fc-mini-btn ai"
                          data-testid="git-diff-inline-fix-agent-btn"
                          (click)="fc.fixReviewCommentRequested.emit(comment)"
                        >
                          <dc-icon name="sparkles" [size]="11" tone="accent" />
                          <span>Fix with Agent</span>
                        </button>
                      </div>
                      <p class="dc-fc-irc-msg">{{ comment.message }}</p>
                      @if (comment.suggestedFix) {
                        <pre class="dc-fc-irc-fix">{{ comment.suggestedFix }}</pre>
                      }
                    </div>
                  }
                }
              }
            }
          </div>
        </div>
      </div>
    }
  `,
})
export class FileCompareDiffViewComponent {
  readonly fc = inject(FILE_COMPARE_HOST);
  readonly i18n = inject(I18nService);
  private readonly injector = inject(Injector);
  private readonly destroyRef = inject(DestroyRef);

  private readonly leftPaneRef = viewChild<ElementRef<HTMLDivElement>>('leftPane');
  private readonly rightPaneRef = viewChild<ElementRef<HTMLDivElement>>('rightPane');
  private readonly gutterPaneRef = viewChild<ElementRef<HTMLDivElement>>('gutterPane');
  private readonly unifiedPaneRef = viewChild<ElementRef<HTMLDivElement>>('unifiedPane');
  private readonly inlineEditInputRef = viewChild<ElementRef<HTMLInputElement>>('inlineEditInput');

  private syncingScroll = false;
  private scrollUnlockFrame: number | null = null;

  constructor() {
    this.destroyRef.onDestroy(() => {
      if (this.scrollUnlockFrame !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(this.scrollUnlockFrame);
        this.scrollUnlockFrame = null;
      }
    });
  }

  onPaneScroll(source: 'left' | 'right', event: Event): void {
    const el = event.target as HTMLDivElement;
    if (el.clientHeight > 0 && el.clientHeight !== this.fc.viewportHeightPx()) {
      this.fc.viewportHeightPx.set(el.clientHeight);
    }
    if (!this.fc.syncScrolling()) {
      if (source === 'left') {
        this.fc.scrollTopPx.set(el.scrollTop);
        const gutter = this.gutterPaneRef()?.nativeElement;
        if (gutter) {
          gutter.scrollTop = el.scrollTop;
        }
      } else {
        this.fc.rightScrollTopPx.set(el.scrollTop);
      }
      return;
    }
    this.fc.scrollTopPx.set(el.scrollTop);
    this.fc.rightScrollTopPx.set(el.scrollTop);
    if (this.syncingScroll) {
      return;
    }
    this.syncingScroll = true;
    const other =
      source === 'left' ? this.rightPaneRef()?.nativeElement : this.leftPaneRef()?.nativeElement;
    if (other) {
      other.scrollTop = el.scrollTop;
      other.scrollLeft = el.scrollLeft;
    }
    const gutter = this.gutterPaneRef()?.nativeElement;
    if (gutter) {
      gutter.scrollTop = el.scrollTop;
    }
    const release = () => {
      this.syncingScroll = false;
      this.scrollUnlockFrame = null;
    };
    if (typeof requestAnimationFrame === 'function') {
      if (this.scrollUnlockFrame !== null) {
        cancelAnimationFrame(this.scrollUnlockFrame);
      }
      this.scrollUnlockFrame = requestAnimationFrame(release);
    } else {
      setTimeout(release, 0);
    }
  }

  syncRightToLeftScroll(): void {
    const left = this.leftPaneRef()?.nativeElement;
    const right = this.rightPaneRef()?.nativeElement;
    const gutter = this.gutterPaneRef()?.nativeElement;
    if (!left) return;
    if (right) {
      right.scrollTop = left.scrollTop;
      right.scrollLeft = left.scrollLeft;
    }
    if (gutter) {
      gutter.scrollTop = left.scrollTop;
    }
  }

  onUnifiedScroll(event: Event): void {
    const el = event.target as HTMLDivElement;
    if (el.clientHeight > 0 && el.clientHeight !== this.fc.viewportHeightPx()) {
      this.fc.viewportHeightPx.set(el.clientHeight);
    }
    this.fc.unifiedScrollTopPx.set(el.scrollTop);
  }

  focusInlineEdit(): void {
    afterNextRender(
      () => {
        const inputEl = this.inlineEditInputRef()?.nativeElement;
        if (inputEl) {
          inputEl.focus();
          inputEl.select();
        }
      },
      { injector: this.injector },
    );
  }

  /** Displayed left line number: raw line plus the display-only offset (Prompt 036). */
  leftNum(line: number | null): string {
    return line === null ? '' : String(line + (this.fc.paneMeta()?.left?.lineNumberOffset ?? 0));
  }

  /** Displayed right line number: raw line plus the display-only offset (Prompt 036). */
  rightNum(line: number | null): string {
    return line === null ? '' : String(line + (this.fc.paneMeta()?.right?.lineNumberOffset ?? 0));
  }

  scrollToPositions(sideTop: number, unifiedTop: number): void {
    const left = this.leftPaneRef()?.nativeElement;
    const right = this.rightPaneRef()?.nativeElement;
    const gutter = this.gutterPaneRef()?.nativeElement;
    if (left) left.scrollTop = sideTop;
    if (right) right.scrollTop = sideTop;
    if (gutter) gutter.scrollTop = sideTop;
    const unified = this.unifiedPaneRef()?.nativeElement;
    if (unified) unified.scrollTop = unifiedTop;
  }
}
