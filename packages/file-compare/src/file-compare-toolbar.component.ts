import { Component, inject } from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { FILE_COMPARE_HOST } from './file-compare.models';

@Component({
  selector: 'dc-file-compare-toolbar',
  imports: [DcIconComponent],
  host: { style: 'display: contents' },
  styleUrls: ['./file-compare-shared.css', './file-compare-toolbar.component.css'],
  template: `
    <!-- Primary Toolbar -->
    <header class="dc-fc-toolbar" [class.embedded]="fc.embedded()">
      @if (!fc.embedded()) {
        <div class="dc-fc-tabs" role="tablist" aria-label="Compare mode">
          <button
            type="button"
            role="tab"
            class="dc-fc-tab"
            [class.active]="fc.mode() === 'sideBySide'"
            [attr.aria-selected]="fc.mode() === 'sideBySide'"
            (click)="fc.setMode('sideBySide')"
          >
            <dc-icon name="split-horizontal" [size]="14" />
            <span>{{ i18n.t('panel.diff.sideBySide') }}</span>
          </button>
          <button
            type="button"
            role="tab"
            class="dc-fc-tab"
            [class.active]="fc.mode() === 'unified'"
            [attr.aria-selected]="fc.mode() === 'unified'"
            (click)="fc.setMode('unified')"
          >
            <dc-icon name="list-tree" [size]="14" />
            <span>{{ i18n.t('panel.diff.unified') }}</span>
          </button>
          <button
            type="button"
            role="tab"
            class="dc-fc-tab"
            [class.active]="fc.mode() === 'merge'"
            [attr.aria-selected]="fc.mode() === 'merge'"
            (click)="fc.setMode('merge')"
          >
            <dc-icon name="git-merge" [size]="14" />
            <span>3-Way</span>
          </button>
          <button
            type="button"
            role="tab"
            class="dc-fc-tab"
            [class.active]="fc.mode() === 'folder'"
            [attr.aria-selected]="fc.mode() === 'folder'"
            (click)="fc.setMode('folder')"
          >
            <dc-icon name="folder" [size]="14" />
            <span>Folder</span>
          </button>
        </div>
      }

      @if (fc.mode() === 'sideBySide' || fc.mode() === 'unified') {
        <div class="dc-fc-controls" [class.embedded-controls]="fc.embedded()">
          <div class="dc-fc-nav" role="group" aria-label="Difference navigation">
            <button
              type="button"
              class="dc-fc-btn"
              [disabled]="fc.hunkCount() === 0"
              title="Previous Difference (Shift+F7 / Shift+Alt+F5)"
              aria-label="Previous Difference"
              (click)="fc.prevDifference()"
            >
              <dc-icon name="arrow-up" [size]="13" />
            </button>
            <span class="dc-fc-counter" aria-live="polite">
              {{ fc.hunkCount() === 0 ? '0/0' : fc.activeHunkIndex() + 1 + '/' + fc.hunkCount() }}
            </span>
            <button
              type="button"
              class="dc-fc-btn"
              [disabled]="fc.hunkCount() === 0"
              title="Next Difference (F7 / Alt+F5)"
              aria-label="Next Difference"
              (click)="fc.nextDifference()"
            >
              <dc-icon name="arrow-down" [size]="13" />
            </button>
            <button
              type="button"
              class="dc-fc-btn"
              data-testid="fc-read-change-btn"
              [disabled]="fc.hunkCount() === 0"
              title="Read Current Change Aloud (Accessible Diff Navigator)"
              aria-label="Read current diff change"
              (click)="fc.announceCurrentDifference()"
            >
              <span>Read Change</span>
            </button>
          </div>
          <div
            id="dc-fc-a11y-live"
            class="dc-fc-sr-only"
            role="status"
            aria-live="polite"
            aria-atomic="true"
          >
            {{ fc.accessibleDiffAnnouncement() }}
          </div>

          <button
            type="button"
            class="dc-fc-btn"
            [class.active]="fc.collapseUnchanged()"
            [attr.aria-pressed]="fc.collapseUnchanged()"
            title="Collapse unchanged fragments"
            aria-label="Collapse unchanged fragments"
            (click)="fc.toggleCollapseUnchanged()"
          >
            <dc-icon [name]="fc.collapseUnchanged() ? 'expand-all' : 'collapse-all'" [size]="13" />
            <span>{{ fc.collapseUnchanged() ? 'Whole File' : 'Collapse Equal' }}</span>
          </button>

          @if (fc.mode() === 'sideBySide') {
            <button
              type="button"
              class="dc-fc-btn"
              data-testid="fc-sync-scroll-btn"
              [class.active]="fc.syncScrolling()"
              [attr.aria-pressed]="fc.syncScrolling()"
              [title]="i18n.t('compareClipboard.syncScroll')"
              [attr.aria-label]="i18n.t('compareClipboard.syncScroll')"
              (click)="fc.toggleSyncScrolling()"
            >
              <dc-icon name="sync-scroll" [size]="13" />
            </button>
          }

          @if (fc.showJumpToSource()) {
            <button
              type="button"
              class="dc-fc-btn"
              data-testid="fc-jump-to-source-btn"
              [title]="i18n.t('compareClipboard.jumpToSource')"
              [attr.aria-label]="i18n.t('compareClipboard.jumpToSource')"
              (click)="fc.requestJumpToSource()"
            >
              <dc-icon name="edit" [size]="13" />
            </button>
          }

          @if (!fc.embedded()) {
            <label class="dc-fc-field">
              <span class="dc-fc-sr">Algorithm</span>
              <select
                class="dc-fc-select"
                aria-label="Diff algorithm"
                [value]="fc.options().algorithm"
                (change)="fc.onAlgorithmChange($event)"
              >
                <option value="histogram">Histogram</option>
                <option value="patience">Patience</option>
                <option value="myers">Myers</option>
              </select>
            </label>
          }

          <label class="dc-fc-field">
            <span class="dc-fc-sr">Whitespace</span>
            <select
              class="dc-fc-select"
              aria-label="Whitespace handling"
              [value]="fc.options().whitespace"
              (change)="fc.onWhitespaceChange($event)"
            >
              <option value="exact">WS: Exact</option>
              <option value="ignoreTrim">WS: Trim</option>
              <option value="ignoreAll">WS: Ignore</option>
            </select>
          </label>

          <label class="dc-fc-check" title="Ignore Case">
            <input
              type="checkbox"
              [checked]="fc.options().ignoreCase"
              (change)="fc.toggleOption('ignoreCase')"
            />
            <span>Case</span>
          </label>

          @if (!fc.embedded()) {
            <label class="dc-fc-check" title="Ignore EOL">
              <input
                type="checkbox"
                [checked]="fc.options().ignoreEol"
                (change)="fc.toggleOption('ignoreEol')"
              />
              <span>EOL</span>
            </label>
          }

          @if (
            !fc.embedded() &&
            fc.mode() === 'sideBySide' &&
            (!fc.leftReadOnly() || !fc.rightReadOnly())
          ) {
            <button
              type="button"
              class="dc-fc-btn"
              [class.active]="fc.rawEditMode()"
              (click)="fc.toggleRawEditMode()"
            >
              <dc-icon [name]="fc.rawEditMode() ? 'git-diff' : 'edit'" [size]="13" />
              <span>{{ fc.rawEditMode() ? 'Diff View' : 'Edit Raw' }}</span>
            </button>
          }

          @if (!fc.leftReadOnly() || !fc.rightReadOnly()) {
            <button
              type="button"
              class="dc-fc-btn"
              aria-label="Undo last compare change"
              title="Undo (Cmd/Ctrl+Z)"
              [disabled]="fc.undoStack().length === 0"
              (click)="fc.undoChange()"
            >
              <dc-icon name="undo" [size]="13" />
              @if (!fc.embedded()) {
                <span>Undo</span>
              }
            </button>

            <button
              type="button"
              class="dc-fc-btn"
              aria-label="Redo compare change"
              title="Redo (Cmd/Ctrl+Shift+Z)"
              [disabled]="fc.redoStack().length === 0"
              (click)="fc.redoChange()"
            >
              <dc-icon name="redo" [size]="13" />
              @if (!fc.embedded()) {
                <span>Redo</span>
              }
            </button>
          }

          @if (!fc.embedded()) {
            <button
              type="button"
              class="dc-fc-btn"
              aria-label="Swap left and right sides"
              title="Swap left and right sides"
              (click)="fc.swapSides()"
            >
              <dc-icon name="arrow-swap" [size]="13" />
              <span>Swap</span>
            </button>
          }

          @if (fc.embedded()) {
            <span class="dc-fc-diff-summary" aria-live="polite">
              {{ fc.differenceCountLabel() }}
            </span>
            <div class="dc-fc-view-switch" role="tablist" aria-label="Diff viewer layout">
              <button
                type="button"
                role="tab"
                class="dc-fc-view-btn"
                [class.active]="fc.mode() === 'sideBySide'"
                [attr.aria-selected]="fc.mode() === 'sideBySide'"
                title="Side-by-Side Viewer"
                aria-label="Side-by-Side Viewer"
                (click)="fc.setMode('sideBySide')"
              >
                <dc-icon name="split-horizontal" [size]="13" />
              </button>
              <button
                type="button"
                role="tab"
                class="dc-fc-view-btn"
                [class.active]="fc.mode() === 'unified'"
                [attr.aria-selected]="fc.mode() === 'unified'"
                title="Unified Viewer"
                aria-label="Unified Viewer"
                (click)="fc.setMode('unified')"
              >
                <dc-icon name="list-tree" [size]="13" />
              </button>
            </div>
          }

          @if (fc.openedPairLabels()) {
            <button
              type="button"
              class="dc-fc-btn"
              aria-label="Close opened file comparison and return to Folder Compare"
              title="Close and return to Folder Compare"
              (click)="fc.closeOpenedFolderPair()"
            >
              <dc-icon name="close" [size]="13" />
              <span>Folder</span>
            </button>
          }
        </div>
      }
    </header>

    <!-- Stats & Status Sub-Bar for 2-Way Diff -->
    @if (!fc.embedded() && (fc.mode() === 'sideBySide' || fc.mode() === 'unified')) {
      <div class="dc-fc-stats" aria-live="polite">
        <span class="dc-fc-badge added">+{{ fc.diffResult().added }} added</span>
        <span class="dc-fc-badge removed">-{{ fc.diffResult().removed }} removed</span>
        <span class="dc-fc-badge modified">~{{ fc.diffResult().modified }} modified</span>
        <span class="dc-fc-badge neutral">{{ fc.diffResult().unchanged }} equal</span>
        @if (fc.statusBanner()) {
          <span class="dc-fc-badge modified">{{ fc.statusBanner() }}</span>
        }
        <span class="dc-fc-hint">
          Click any line in Side-by-Side to edit inline; F7 / Shift+F7 jumps differences.
        </span>
      </div>
    }

    @if ((fc.mode() === 'sideBySide' || fc.mode() === 'unified') && fc.isBinaryDiff()) {
      <div class="dc-fc-binary-view" role="status" aria-live="polite">
        <div class="dc-fc-binary-head">
          <dc-icon name="file" [size]="14" tone="warning" />
          <span>{{ fc.binarySummaryLabel() }}</span>
        </div>
        <div class="dc-fc-binary-grid">
          <div class="dc-fc-binary-pane">
            <div class="dc-fc-pane-header">
              <span class="dc-fc-pane-title">{{ fc.activeLeftLabel() }}</span>
            </div>
            <pre class="dc-fc-hex">{{ fc.leftHexPreview() }}</pre>
          </div>
          <div class="dc-fc-binary-pane">
            <div class="dc-fc-pane-header">
              <span class="dc-fc-pane-title">{{ fc.activeRightLabel() }}</span>
            </div>
            <pre class="dc-fc-hex">{{ fc.rightHexPreview() }}</pre>
          </div>
        </div>
      </div>
    }
  `,
})
export class FileCompareToolbarComponent {
  readonly fc = inject(FILE_COMPARE_HOST);
  readonly i18n = inject(I18nService);
}
