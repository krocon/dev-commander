import { Component, ElementRef, ViewEncapsulation, inject, viewChild } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { EditorImageViewerComponent } from '../editor-image-viewer.component';
import { SUPER_EDITOR_HOST } from './editor-host.token';

@Component({
  selector: 'dc-editor-secondary-pane',
  imports: [DcIconComponent, EditorImageViewerComponent],
  host: { style: 'display: contents' },
  encapsulation: ViewEncapsulation.None,
  styleUrl: './editor-secondary-pane.component.css',
  template: `
    <div class="se-split-header">
      <span
        class="se-split-title"
        [attr.data-git-status]="
          se.secondaryBufferGitStatus() !== 'clean' ? se.secondaryBufferGitStatus() : null
        "
      >
        {{ se.secondaryBufferTitle() }}
        @if (!se.isImageSecondaryBuffer()) {
          <span class="se-split-caret-meta">
            Ln {{ se.secondaryFrame()?.caret?.line ?? 1 }}, Col
            {{ se.secondaryFrame()?.caret?.column ?? 1 }}
          </span>
        }
      </span>
      <div class="se-split-header-actions">
        @if (se.secondaryBufferIsMoved()) {
          <button
            type="button"
            class="se-action-btn"
            title="Move tab back to primary pane"
            (click)="se.restoreMovedSecondaryBuffer()"
          >
            Move Back
          </button>
        }
        <button
          type="button"
          class="se-icon-btn"
          aria-label="Close split pane"
          title="Close Split"
          (click)="se.toggleSplitView()"
        >
          <dc-icon name="close" [size]="11" />
        </button>
      </div>
    </div>
    <div class="se-pane-body">
      @if (se.isImageSecondaryBuffer()) {
        @defer (on immediate) {
          <dc-editor-image-viewer
            [filePath]="se.secondaryBuffer()?.path ?? null"
            [fileName]="se.secondaryBuffer()?.title ?? 'image'"
            [assetLoader]="se.imageAssetLoader"
            [previewLoader]="se.previewImageLoader"
          />
        }
      } @else {
        <div class="se-viewport-column">
          <div
            #secondaryViewport
            id="se-secondary-viewport"
            class="se-viewport"
            [class.se-viewport-unfocused]="!se.secondaryFocused()"
            [class.se-pane-focused]="
              se.splitEnabled() && se.activePane() === 'secondary' && se.secondaryFocused()
            "
            [style.--se-line-height-px.px]="se.lineHeightPx()"
            role="presentation"
            (wheel)="se.onViewportWheel($event, 'secondary')"
            (mousedown)="se.onViewportMouseDown($event, 'secondary')"
            (click)="se.onViewportClick($event, 'secondary')"
            (pointerdown)="se.onViewportPointerDown($event, 'secondary')"
            (pointermove)="se.onViewportPointerMove($event, 'secondary')"
            (pointerup)="se.onViewportPointerUp($event, 'secondary')"
            (pointercancel)="se.onViewportPointerUp($event, 'secondary')"
          >
            <textarea
              #secondaryImeInput
              class="se-ime-capture"
              data-dc-editor-surface="true"
              role="textbox"
              aria-multiline="true"
              aria-roledescription="secondary code editor"
              aria-label="Secondary split code editor input"
              [attr.aria-readonly]="se.readOnly()"
              [style.top.px]="se.secondaryImeTopPx()"
              [style.left.px]="se.secondaryImeLeftPx()"
              autocomplete="off"
              autocorrect="off"
              autocapitalize="off"
              writingsuggestions="false"
              spellcheck="false"
              (focus)="se.onImeFocus('secondary')"
              (blur)="se.onImeBlur('secondary')"
              (compositionstart)="se.onCompositionStart()"
              (compositionend)="se.onCompositionEnd($event, 'secondary')"
              (input)="se.onImeInput($event, 'secondary')"
              (select)="se.onImeSelectionChange('secondary')"
              (paste)="se.onImePaste($event, 'secondary')"
              (copy)="se.onImeCopy($event, 'secondary')"
              (cut)="se.onImeCut($event, 'secondary')"
              (keydown)="se.onEditorKeydown($event, 'secondary')"
            ></textarea>

            @for (line of se.secondaryLines(); track line.lineNumber) {
              <div
                class="se-row"
                [attr.data-line]="line.lineNumber"
                [class.active-line]="line.isActiveLine"
              >
                <div
                  class="se-gutter"
                  (pointerdown)="se.onGutterPointerDown($event, line, 'secondary')"
                >
                  <span class="se-linenum">{{ line.displayLineNumber }}</span>
                </div>
                <div
                  class="se-code-line"
                  [class.se-code-wrapped]="se.effectiveWordWrap()"
                  [class.se-line-rtl]="line.hasRtl"
                  [attr.dir]="line.hasRtl ? 'auto' : null"
                  [style.tab-size]="se.secondaryTabSize()"
                  [attr.data-line]="line.lineNumber"
                  aria-hidden="true"
                  (pointerdown)="se.onCodeLinePointerDown($event, line, 'secondary')"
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
                      [class.block]="se.blockCaret()"
                      [style.top.px]="coord.topPx + 1"
                      [style.height.px]="se.lineHeightPx() - 2"
                      [style.left.px]="coord.leftPx + 12"
                      aria-hidden="true"
                    ></span>
                  }
                </div>
              </div>
            }
          </div>

          @if (!se.effectiveWordWrap() && se.secondaryMaxFirstCol() > 0) {
            <div
              class="se-hscroll"
              role="scrollbar"
              aria-label="Secondary horizontal editor scrollbar"
              aria-controls="se-secondary-viewport"
              aria-orientation="horizontal"
              [attr.aria-valuemin]="0"
              [attr.aria-valuemax]="se.secondaryMaxFirstCol()"
              [attr.aria-valuenow]="se.secondaryFirstCol()"
              (pointerdown)="se.onHScrollPointerDown($event, 'secondary')"
              (pointermove)="se.onHScrollPointerMove($event, 'secondary')"
              (pointerup)="se.onHScrollPointerUp($event)"
            >
              <div
                class="se-hscroll-thumb"
                [style.left.%]="se.secondaryHScrollLeftPct()"
                [style.width.%]="se.secondaryHScrollWidthPct()"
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
          [attr.aria-valuemax]="se.secondaryFrame()?.totalLines ?? 1"
          [attr.aria-valuenow]="se.secondaryFirstLine()"
          (pointerdown)="se.onVScrollPointerDown($event, 'secondary')"
          (pointermove)="se.onVScrollPointerMove($event, 'secondary')"
          (pointerup)="se.onVScrollPointerUp($event)"
        >
          <div
            class="se-vscroll-thumb"
            [style.top.%]="se.secondaryVScrollTopPct()"
            [style.height.%]="se.secondaryVScrollHeightPct()"
          ></div>
        </div>
      }
    </div>
  `,
})
export class EditorSecondaryPaneComponent {
  readonly se = inject(SUPER_EDITOR_HOST);
  readonly secondaryImeInput = viewChild<ElementRef<HTMLTextAreaElement>>('secondaryImeInput');
  readonly secondaryViewport = viewChild<ElementRef<HTMLElement>>('secondaryViewport');
}
