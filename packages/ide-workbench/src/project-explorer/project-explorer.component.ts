import {
  Component,
  ElementRef,
  OnInit,
  afterRenderEffect,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import {
  ContextMenuItem,
  ContextMenuService,
  DcFileIconComponent,
  DcIconComponent,
  ModalDialogComponent,
} from '@dev-commander/ui-kit';
import {
  DirectoryMark,
  FlatTreeRow,
  HistorySnapshot,
  ProjectExplorerActionEvent,
  ProjectTreeNode,
} from './project-explorer.models';
import {
  ProjectExplorerService,
  getDirectoryMarkLabel,
  getGitStatusClass,
} from './project-explorer.service';
import { SettingsStoreService } from '../settings/settings-store.service';

const ROW_HEIGHT_PX = 24;
const VIRTUAL_OVERSCAN = 8;

/**
 * Scroll offset that brings a row into view, or null when it is fully visible.
 * A row outside the viewport is centered, so its neighbours stay readable.
 */
export function scrollTopToRevealRow(
  rowIndex: number,
  scrollTop: number,
  viewportHeight: number,
): number | null {
  const rowTop = rowIndex * ROW_HEIGHT_PX;
  const rowBottom = rowTop + ROW_HEIGHT_PX;
  if (rowTop >= scrollTop && rowBottom <= scrollTop + viewportHeight) {
    return null;
  }
  return Math.max(0, Math.round(rowTop - (viewportHeight - ROW_HEIGHT_PX) / 2));
}

type PromptMode = 'newFile' | 'newFolder' | 'rename' | 'renameProject';

interface InlinePromptState {
  readonly mode: PromptMode;
  readonly targetPath: string;
  readonly projectId: string;
  readonly title: string;
  readonly value: string;
}

interface PendingDeleteState {
  readonly path: string;
  readonly name: string;
  readonly isDir: boolean;
  readonly permanent: boolean;
}

interface PendingMoveState {
  readonly sourcePath: string;
  readonly sourceName: string;
  readonly targetDirPath: string;
  readonly targetDirName: string;
}

@Component({
  selector: 'dc-project-explorer',
  imports: [DcIconComponent, DcFileIconComponent, ModalDialogComponent],
  host: {
    class: 'dc-project-explorer-host',
  },
  template: `
    <section class="dc-explorer" aria-label="Project Explorer">
      <header class="dc-explorer-header">
        <div class="dc-explorer-title-group">
          @if (activeProject(); as project) {
            <span class="dc-project-badge" aria-hidden="true">{{ project.monogram }}</span>
            <span class="dc-explorer-title" [title]="project.rootPath">{{ project.name }}</span>
          } @else {
            <span class="dc-explorer-title">Project</span>
          }
        </div>
        <div class="dc-explorer-actions" role="toolbar" aria-label="Explorer actions">
          <button
            type="button"
            class="dc-icon-btn"
            title="New File"
            aria-label="New File"
            (click)="startCreateInSelection('newFile')"
          >
            <dc-icon name="file-plus" [size]="14" />
          </button>
          <button
            type="button"
            class="dc-icon-btn"
            title="New Folder"
            aria-label="New Folder"
            (click)="startCreateInSelection('newFolder')"
          >
            <dc-icon name="folder-plus" [size]="14" />
          </button>
          <button
            type="button"
            class="dc-icon-btn"
            title="More Explorer Actions"
            aria-label="More Explorer Actions"
            (click)="openHeaderOverflowMenu($event)"
          >
            <dc-icon name="more-horizontal" [size]="14" />
          </button>
        </div>
      </header>

      <div class="dc-filter-bar">
        <input
          type="search"
          class="dc-filter-input"
          placeholder="Type to filter files..."
          aria-label="Filter project files"
          [value]="filterQuery()"
          (input)="onFilterInput($event)"
          (keydown.escape)="explorer.clearFilter()"
        />
        @if (filterQuery()) {
          <button
            type="button"
            class="dc-filter-clear"
            aria-label="Clear filter"
            (click)="explorer.clearFilter()"
          >
            <dc-icon name="close" [size]="12" />
          </button>
        }
        <span class="dc-filter-count" aria-live="polite">{{ totalRowCount() }}</span>
      </div>

      @if (inlinePrompt(); as prompt) {
        <form
          class="dc-inline-prompt"
          (submit)="submitInlinePrompt($event)"
          aria-label="Explorer input prompt"
        >
          <label class="dc-prompt-label" for="dc-explorer-prompt-input">{{ prompt.title }}</label>
          <div class="dc-prompt-row">
            <input
              #promptInput
              id="dc-explorer-prompt-input"
              type="text"
              class="dc-prompt-input"
              [value]="prompt.value"
              (input)="updatePromptValue($event)"
              (keydown.escape)="cancelInlinePrompt()"
            />
            <button type="submit" class="dc-prompt-btn dc-prompt-confirm">OK</button>
            <button type="button" class="dc-prompt-btn" (click)="cancelInlinePrompt()">
              Cancel
            </button>
          </div>
        </form>
      }

      @if (errorMessage(); as err) {
        <div class="dc-explorer-banner dc-banner-error" role="alert">{{ err }}</div>
      }

      <div
        #treeViewport
        class="dc-tree-viewport"
        role="tree"
        aria-label="Project files"
        (scroll)="onViewportScroll($event)"
      >
        @if (totalRowCount() === 0) {
          <div class="dc-tree-empty">
            @if (filterQuery()) {
              No files matching "{{ filterQuery() }}"
            } @else {
              <p>No open project.</p>
              <button
                type="button"
                class="dc-prompt-btn dc-prompt-confirm"
                (click)="openFolderRequested.emit()"
              >
                Open Folder...
              </button>
            }
          </div>
        } @else {
          <div class="dc-tree-spacer" [style.height.px]="totalHeightPx()">
            <div class="dc-tree-window" [style.transform]="windowTransform()">
              @for (row of virtualRows(); track row.id) {
                <div
                  role="treeitem"
                  class="dc-tree-row"
                  [attr.data-row-path]="row.node.path"
                  [attr.draggable]="row.depth > 0 ? 'true' : null"
                  [class.selected]="selectedPath() === row.node.path"
                  [class.drop-target]="dropTargetPath() === row.node.path"
                  [class.excluded]="row.node.isExcluded"
                  [class.ignored]="row.node.isIgnored"
                  [class.dc-git-modified]="row.gitStatus === 'modified'"
                  [class.dc-git-added]="row.gitStatus === 'added'"
                  [class.dc-git-untracked]="row.gitStatus === 'untracked'"
                  [class.dc-git-ignored]="row.gitStatus === 'ignored'"
                  [class.dc-git-conflict]="row.gitStatus === 'conflict'"
                  [class.dc-git-deleted]="row.gitStatus === 'deleted'"
                  [class.dc-git-renamed]="row.gitStatus === 'renamed'"
                  [attr.aria-level]="row.depth + 1"
                  [attr.aria-selected]="selectedPath() === row.node.path"
                  [attr.aria-expanded]="row.node.isDir ? row.expanded : null"
                  [attr.tabindex]="isRowFocusable(row) ? 0 : -1"
                  [style.height.px]="rowHeightPx"
                  [style.padding-left]="
                    'calc(' + row.depth + ' * var(--dc-tree-indent-px, 14px) + 8px)'
                  "
                  (click)="onRowClick(row)"
                  (dblclick)="onRowDoubleClick(row)"
                  (contextmenu)="onRowContextMenu($event, row)"
                  (keydown)="onRowKeydown($event, row)"
                  (dragstart)="onRowDragStart($event, row)"
                  (dragover)="onRowDragOver($event, row)"
                  (dragleave)="onRowDragLeave(row)"
                  (drop)="onRowDrop($event, row)"
                  (dragend)="onRowDragEnd()"
                >
                  @if (row.depth > 0) {
                    <span
                      class="pe-indent-guide"
                      aria-hidden="true"
                      [style.left]="
                        'calc(' + (row.depth - 1) + ' * var(--dc-tree-indent-px, 14px) + 15px)'
                      "
                    ></span>
                  }
                  <span class="dc-tree-chevron" aria-hidden="true">
                    @if (row.node.isDir) {
                      @if (row.loading) {
                        <dc-icon name="spinner" [size]="12" [spin]="true" tone="muted" />
                      } @else if (row.expanded) {
                        <dc-icon name="chevron-down" [size]="12" tone="muted" />
                      } @else {
                        <dc-icon name="chevron-right" [size]="12" tone="muted" />
                      }
                    }
                  </span>

                  <dc-file-icon
                    [path]="row.node.path"
                    [isDir]="row.node.isDir"
                    [expanded]="row.expanded"
                    [directoryMark]="row.node.directoryMark"
                    [size]="15"
                  />

                  <span class="dc-tree-name" [title]="row.node.path">{{ row.node.name }}</span>

                  @if (directoryMarkLabel(row.node.directoryMark); as markLabel) {
                    <span class="dc-mark-pill" [attr.data-mark]="row.node.directoryMark">
                      {{ markLabel }}
                    </span>
                  }

                  @if (row.gitStatus !== 'clean' && row.gitStatus !== 'ignored') {
                    <span class="dc-git-pill" [attr.aria-label]="'Git status: ' + row.gitStatus">
                      {{ gitStatusCode(row.gitStatus) }}
                    </span>
                  }
                </div>
              }
            </div>
          </div>
        }
      </div>

      @if (historyOpen()) {
        <aside class="dc-history-drawer" aria-label="Local History">
          <header class="dc-history-header">
            <div class="dc-history-title-wrap">
              <span class="dc-history-title">Local History</span>
              <span class="dc-history-path" [title]="historyTargetPath() ?? ''">
                {{ historyTargetName() }}
              </span>
            </div>
            <button
              type="button"
              class="dc-icon-btn"
              aria-label="Close Local History"
              title="Close"
              (click)="explorer.closeLocalHistory()"
            >
              <dc-icon name="close" [size]="13" />
            </button>
          </header>

          @if (historySnapshots().length === 0) {
            <div class="dc-history-empty">No local history snapshots recorded for this file.</div>
          } @else {
            <div class="dc-history-list" role="listbox" aria-label="History snapshots">
              @for (snap of historySnapshots(); track snap.id) {
                <button
                  type="button"
                  role="option"
                  class="dc-history-item"
                  [class.selected]="selectedSnapshotId() === snap.id"
                  [attr.aria-selected]="selectedSnapshotId() === snap.id"
                  (click)="explorer.selectHistorySnapshot(snap.id)"
                >
                  <span class="dc-history-item-top">
                    <span class="dc-history-action">{{ snap.action }}</span>
                    <span class="dc-history-time">{{ formatTimestamp(snap.timestampMs) }}</span>
                  </span>
                  <span class="dc-history-item-meta">
                    <span>{{ snap.label ?? snap.sha256.slice(0, 8) }}</span>
                    <span>{{ snap.byteLen }} B</span>
                  </span>
                </button>
              }
            </div>

            @if (historyPreviewContent() !== null) {
              <pre class="dc-history-preview">{{ historyPreviewContent() }}</pre>
            }

            <footer class="dc-history-footer">
              <button
                type="button"
                class="dc-prompt-btn dc-prompt-confirm"
                [disabled]="!selectedSnapshotId()"
                (click)="restoreSelectedSnapshot()"
              >
                Restore Selected Snapshot
              </button>
            </footer>
          }
        </aside>
      }

      @if (statusMessage(); as status) {
        <footer class="dc-explorer-status" aria-live="polite">{{ status }}</footer>
      }

      <dc-modal-dialog
        [open]="pendingMove() !== null"
        title="Move File or Folder?"
        width="440px"
        [lightDismiss]="false"
        (closed)="cancelPendingMove()"
      >
        @if (pendingMove(); as moveReq) {
          <div class="dc-delete-confirm-body">
            <p class="dc-delete-confirm-text">
              Move <strong>{{ moveReq.sourceName }}</strong> into
              <strong>{{ moveReq.targetDirName }}</strong>?
            </p>
            <div class="dc-delete-confirm-path">
              {{ moveReq.sourcePath }} -> {{ moveReq.targetDirPath }}/{{ moveReq.sourceName }}
            </div>
          </div>
        }
        <div dcModalFooter class="dc-delete-confirm-actions">
          <button type="button" class="dc-prompt-btn" (click)="cancelPendingMove()">Cancel</button>
          <button
            type="button"
            class="dc-prompt-btn dc-prompt-confirm"
            (click)="confirmPendingMove()"
          >
            Move
          </button>
        </div>
      </dc-modal-dialog>

      <dc-modal-dialog
        [open]="pendingDelete() !== null"
        [title]="pendingDelete()?.permanent ? 'Delete Permanently?' : 'Delete Item?'"
        width="440px"
        [lightDismiss]="false"
        (closed)="cancelDeleteConfirmation()"
      >
        @if (pendingDelete(); as target) {
          <div class="dc-delete-confirm-body">
            <p class="dc-delete-confirm-text">
              @if (target.permanent) {
                Permanently delete
                <strong>{{ target.name }}</strong>
                {{ target.isDir ? 'and all files inside this folder' : '' }}? This action cannot be
                undone.
              } @else {
                Move <strong>{{ target.name }}</strong> {{ target.isDir ? '(folder)' : '' }} to the
                workspace trash?
              }
            </p>
            <div class="dc-delete-confirm-path">{{ target.path }}</div>
          </div>
        }
        @if (pendingDelete(); as target) {
          <div dcModalFooter class="dc-delete-confirm-actions">
            <button
              #deleteCancelBtn
              type="button"
              class="dc-prompt-btn"
              (click)="cancelDeleteConfirmation()"
            >
              Cancel
            </button>
            <button
              type="button"
              class="dc-prompt-btn dc-prompt-confirm"
              (click)="confirmPendingDelete(false)"
            >
              Move to Trash
            </button>
            @if (target.permanent) {
              <button
                type="button"
                class="dc-prompt-btn dc-prompt-danger"
                (click)="confirmPendingDelete(true)"
              >
                Delete Permanently
              </button>
            }
          </div>
        }
      </dc-modal-dialog>
    </section>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-explorer {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
    }

    .dc-explorer-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 8px 8px 4px 10px;
      background: transparent;
      flex-shrink: 0;
    }

    .dc-explorer-title-group {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .dc-project-badge {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 20px;
      height: 20px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-project-accent);
      color: var(--dc-accent-fg);
      font-size: 10px;
      font-weight: 700;
      flex-shrink: 0;
    }

    .dc-explorer-title {
      font-weight: 600;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dc-explorer-actions {
      display: flex;
      align-items: center;
      gap: 2px;
      flex-shrink: 0;
    }

    .dc-icon-btn {
      min-width: 24px;
      height: 24px;
      padding: 0 5px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-icon-btn:hover {
      background: var(--dc-bg-control);
      color: var(--dc-text);
    }

    .dc-filter-bar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 8px 8px;
      background: transparent;
      flex-shrink: 0;
    }

    .dc-filter-input {
      flex: 1;
      min-width: 0;
      height: 28px;
      padding: 2px 10px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-control);
      color: var(--dc-text);
      font-size: 12px;
      transition: background-color 120ms ease;
    }

    .dc-filter-input:focus {
      outline: none;
      background: var(--dc-bg-surface);
      box-shadow: var(--dc-focus-ring);
    }

    .dc-filter-clear {
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      padding: 0 4px;
      font-family: var(--dc-font-mono);
    }

    .dc-filter-count {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-inline-prompt {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 6px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-prompt-label {
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
    }

    .dc-prompt-row {
      display: flex;
      gap: 4px;
    }

    .dc-prompt-input {
      flex: 1;
      min-width: 0;
      height: 24px;
      padding: 2px 6px;
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-prompt-btn {
      height: 24px;
      padding: 0 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-prompt-confirm {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .dc-prompt-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-explorer-banner {
      padding: 4px 8px;
      font-size: 12px;
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-banner-error {
      color: var(--dc-danger);
      background: var(--ed-diff-removed);
    }

    .dc-tree-viewport {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      overflow-x: hidden;
      overscroll-behavior: contain;
      position: relative;
    }

    .dc-tree-empty {
      padding: 16px 12px;
      color: var(--dc-text-muted);
      font-size: 12px;
      text-align: center;
    }

    .dc-tree-spacer {
      position: relative;
      width: 100%;
    }

    .dc-tree-window {
      position: absolute;
      top: 0;
      left: 0;
      right: 0;
      will-change: transform;
    }

    .dc-tree-row {
      position: relative;
      display: flex;
      align-items: center;
      gap: 6px;
      margin: 0 6px;
      padding-right: 8px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      user-select: none;
      white-space: nowrap;
      overflow: hidden;
    }

    .pe-indent-guide {
      position: absolute;
      top: 0;
      bottom: 0;
      width: 1px;
      background: var(--dc-border-subtle);
      pointer-events: none;
    }

    .dc-tree-row.drop-target {
      outline: 2px solid var(--dc-accent);
      outline-offset: -2px;
      background: var(--dc-bg-selected);
    }

    .dc-tree-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-tree-row.selected {
      background: var(--dc-bg-selected);
      font-weight: 500;
    }

    .dc-tree-row:focus-visible {
      outline: none;
      box-shadow: inset var(--dc-focus-ring);
    }

    .dc-tree-row.excluded,
    .dc-tree-row.ignored {
      color: var(--dc-text-muted);
      font-style: italic;
    }

    .dc-tree-chevron {
      width: 12px;
      text-align: center;
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-file-badge {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      min-width: 28px;
      height: 16px;
      padding: 0 3px;
      border-radius: 3px;
      font-family: var(--dc-font-mono);
      font-size: 9px;
      font-weight: 700;
      letter-spacing: 0.02em;
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-file-badge[data-variant='project'] {
      background: var(--dc-project-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-project-accent);
    }

    .dc-file-badge[data-variant='ts'],
    .dc-file-badge[data-variant='dir-sources'] {
      color: var(--dc-accent);
      border-color: var(--dc-accent);
    }

    .dc-file-badge[data-variant='ng'],
    .dc-file-badge[data-variant='html'] {
      color: var(--dc-danger);
      border-color: var(--dc-danger);
    }

    .dc-file-badge[data-variant='rs'],
    .dc-file-badge[data-variant='js'],
    .dc-file-badge[data-variant='json'],
    .dc-file-badge[data-variant='dir-excluded'] {
      color: var(--dc-warning);
      border-color: var(--dc-warning);
    }

    .dc-file-badge[data-variant='sql'],
    .dc-file-badge[data-variant='css'],
    .dc-file-badge[data-variant='xml'] {
      color: var(--syn-property);
      border-color: var(--syn-property);
    }

    .dc-file-badge[data-variant='md'],
    .dc-file-badge[data-variant='docker'],
    .dc-file-badge[data-variant='dir-tests'] {
      color: var(--dc-success);
      border-color: var(--dc-success);
    }

    .dc-file-badge[data-variant='git'],
    .dc-file-badge[data-variant='dir-library'],
    .dc-file-badge[data-variant='dir-resources'] {
      color: var(--syn-type);
      border-color: var(--syn-type);
    }

    .dc-tree-name {
      flex: 1;
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dc-git-modified .dc-tree-name,
    .dc-git-modified .dc-git-pill {
      color: var(--dc-vcs-modified);
    }

    .dc-git-added .dc-tree-name,
    .dc-git-added .dc-git-pill {
      color: var(--dc-vcs-added);
    }

    .dc-git-untracked .dc-tree-name,
    .dc-git-untracked .dc-git-pill {
      color: var(--dc-vcs-untracked);
    }

    .dc-git-conflict .dc-tree-name,
    .dc-git-conflict .dc-git-pill {
      color: var(--dc-vcs-conflict);
    }

    .dc-git-deleted .dc-tree-name,
    .dc-git-deleted .dc-git-pill {
      color: var(--dc-vcs-deleted);
    }

    .dc-git-ignored .dc-tree-name {
      color: var(--dc-vcs-ignored);
    }

    .dc-git-renamed .dc-tree-name,
    .dc-git-renamed .dc-git-pill {
      color: var(--dc-vcs-renamed);
    }

    .dc-mark-pill {
      padding: 1px 6px;
      border-radius: 4px;
      font-size: 10px;
      background: var(--dc-bg-control);
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-git-pill {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      font-weight: 700;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-history-drawer {
      display: flex;
      flex-direction: column;
      max-height: 45%;
      margin: 6px;
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-surface);
      box-shadow: var(--dc-shadow);
      overflow: hidden;
      flex-shrink: 0;
    }

    .dc-history-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
    }

    .dc-history-title-wrap {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .dc-history-title {
      font-weight: 600;
      font-size: 12px;
      flex-shrink: 0;
    }

    .dc-history-path {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-history-empty {
      padding: 12px;
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .dc-history-list {
      display: flex;
      flex-direction: column;
      max-height: 120px;
      overflow: auto;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-history-item {
      display: flex;
      flex-direction: column;
      gap: 2px;
      padding: 5px 8px;
      border: none;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
    }

    .dc-history-item:hover {
      background: var(--dc-bg-hover);
    }

    .dc-history-item.selected {
      background: var(--dc-bg-selected);
    }

    .dc-history-item-top,
    .dc-history-item-meta {
      display: flex;
      justify-content: space-between;
      gap: 8px;
      font-size: 11px;
    }

    .dc-history-action {
      font-weight: 600;
      text-transform: uppercase;
      color: var(--dc-accent);
    }

    .dc-history-time,
    .dc-history-item-meta {
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
    }

    .dc-history-preview {
      margin: 0;
      padding: 6px 8px;
      max-height: 96px;
      overflow: auto;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-history-footer {
      display: flex;
      justify-content: flex-end;
      padding: 6px 8px;
      background: var(--dc-bg-surface-alt);
    }

    .dc-explorer-status {
      padding: 3px 8px;
      font-size: 11px;
      color: var(--dc-text-muted);
      border-top: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
      flex-shrink: 0;
    }

    .dc-delete-confirm-body {
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-delete-confirm-text {
      margin: 0;
      font-size: 13px;
      line-height: 1.45;
      color: var(--dc-text);
    }

    .dc-delete-confirm-path {
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      word-break: break-all;
    }

    .dc-delete-confirm-actions {
      display: flex;
      align-items: center;
      justify-content: flex-end;
      gap: 8px;
    }

    .dc-prompt-danger {
      background: var(--dc-danger);
      border-color: var(--dc-danger);
      color: var(--dc-accent-fg);
    }
  `,
})
export class ProjectExplorerComponent implements OnInit {
  readonly explorer = inject(ProjectExplorerService);
  private readonly contextMenu = inject(ContextMenuService);
  private readonly settingsStore = inject(SettingsStoreService, { optional: true });

  readonly dropTargetPath = signal<string | null>(null);
  readonly pendingMove = signal<PendingMoveState | null>(null);
  private draggedRow: FlatTreeRow | null = null;

  readonly autoInitialize = input<boolean>(true);
  readonly viewportHeightPx = input<number>(480);

  readonly fileOpened = output<ProjectTreeNode>();
  readonly openFolderRequested = output<void>();
  readonly actionRequested = output<ProjectExplorerActionEvent>();
  readonly historyRestored = output<{
    readonly snapshot: HistorySnapshot;
    readonly targetPath: string;
  }>();

  private readonly treeViewportRef = viewChild<ElementRef<HTMLElement>>('treeViewport');
  private readonly promptInputRef = viewChild<ElementRef<HTMLInputElement>>('promptInput');
  private hadOpenInlinePrompt = false;
  private handledScrollSeq = 0;

  constructor() {
    effect(() => {
      const prompt = this.inlinePrompt();
      if (prompt) {
        this.hadOpenInlinePrompt = true;
        queueMicrotask(() => {
          const inputEl = this.promptInputRef()?.nativeElement;
          if (!inputEl) {
            return;
          }
          inputEl.focus();
          if (prompt.mode === 'rename') {
            const dotIdx = prompt.value.lastIndexOf('.');
            inputEl.setSelectionRange(0, dotIdx > 0 ? dotIdx : prompt.value.length);
          } else {
            inputEl.select();
          }
        });
      } else if (this.hadOpenInlinePrompt) {
        this.hadOpenInlinePrompt = false;
        this.focusSelectedTreeRow();
      }
    });

    // "Scroll to source": bring the row of the active editor tab into view.
    // Only scrolls; keyboard focus stays in the editor. Runs after rendering,
    // so the scroll range already covers directories that were just expanded.
    afterRenderEffect(() => {
      const request = this.explorer.scrollRequest();
      const viewport = this.treeViewportRef()?.nativeElement;
      if (!request || !viewport || request.seq === this.handledScrollSeq) {
        return;
      }
      const rowIndex = this.visibleRows().findIndex((row) => row.node.path === request.path);
      if (rowIndex < 0) {
        return;
      }
      this.handledScrollSeq = request.seq;
      // The real panel height: the virtualization height may be larger than it.
      const viewHeight =
        viewport.clientHeight > 0
          ? viewport.clientHeight
          : untracked(() => this.effectiveViewportHeight());
      const nextScroll = scrollTopToRevealRow(rowIndex, viewport.scrollTop, viewHeight);
      if (nextScroll !== null) {
        viewport.scrollTop = nextScroll;
        this.scrollTopPx.set(nextScroll);
      }
    });

    effect((onCleanup) => {
      const el = this.treeViewportRef()?.nativeElement;
      if (!el) {
        return;
      }
      if (el.clientHeight > 0) {
        this.measuredViewportHeight.set(el.clientHeight);
      }
      if (typeof ResizeObserver === 'undefined') {
        return;
      }
      const observer = new ResizeObserver((entries) => {
        const height = entries[0]?.contentRect.height ?? el.clientHeight;
        if (height > 0) {
          this.measuredViewportHeight.set(Math.ceil(height));
        }
      });
      observer.observe(el);
      onCleanup(() => observer.disconnect());
    });
  }

  readonly rowHeightPx = ROW_HEIGHT_PX;

  private readonly scrollTopPx = signal<number>(0);
  private readonly measuredViewportHeight = signal<number>(0);
  readonly inlinePrompt = signal<InlinePromptState | null>(null);

  readonly activeProject = this.explorer.activeProject;
  readonly visibleRows = this.explorer.visibleRows;
  readonly selectedPath = this.explorer.selectedPath;
  readonly filterQuery = this.explorer.filterQuery;
  readonly historyOpen = this.explorer.historyOpen;
  readonly historyTargetPath = this.explorer.historyTargetPath;
  readonly historySnapshots = this.explorer.historySnapshots;
  readonly selectedSnapshotId = this.explorer.selectedSnapshotId;
  readonly historyPreviewContent = this.explorer.historyPreviewContent;
  readonly statusMessage = this.explorer.statusMessage;
  readonly errorMessage = this.explorer.errorMessage;

  readonly totalRowCount = computed(() => this.visibleRows().length);
  readonly totalHeightPx = computed(() => this.totalRowCount() * ROW_HEIGHT_PX);

  readonly effectiveViewportHeight = computed(() =>
    Math.max(this.measuredViewportHeight(), this.viewportHeightPx(), ROW_HEIGHT_PX * 4),
  );

  readonly virtualRange = computed(() => {
    const total = this.totalRowCount();
    const scrollTop = this.scrollTopPx();
    const viewHeight = this.effectiveViewportHeight();
    const start = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT_PX) - VIRTUAL_OVERSCAN);
    const visibleCount = Math.ceil(viewHeight / ROW_HEIGHT_PX) + VIRTUAL_OVERSCAN * 2;
    const end = Math.min(total, start + visibleCount);
    return { start, end };
  });

  readonly virtualRows = computed(() => {
    const rows = this.visibleRows();
    const { start, end } = this.virtualRange();
    return rows.slice(start, end);
  });

  readonly windowTransform = computed(
    () => `translateY(${this.virtualRange().start * ROW_HEIGHT_PX}px)`,
  );

  readonly historyTargetName = computed(() => {
    const path = this.historyTargetPath();
    if (!path) {
      return '';
    }
    const idx = path.lastIndexOf('/');
    return idx >= 0 ? path.slice(idx + 1) : path;
  });

  ngOnInit(): void {
    if (this.autoInitialize() && this.explorer.openProjects().length === 0) {
      void this.explorer.initialize();
    }
  }

  onViewportScroll(event: Event): void {
    const el = event.target as HTMLElement | null;
    if (!el) {
      return;
    }
    this.scrollTopPx.set(el.scrollTop);
    if (el.clientHeight > 0) {
      this.measuredViewportHeight.set(el.clientHeight);
    }
  }

  onFilterInput(event: Event): void {
    const target = event.target as HTMLInputElement | null;
    this.explorer.setFilterQuery(target?.value ?? '');
    this.scrollTopPx.set(0);
  }

  rowGitClass(row: FlatTreeRow): string {
    return getGitStatusClass(row.gitStatus);
  }

  directoryMarkLabel(mark: DirectoryMark | null): string | null {
    return getDirectoryMarkLabel(mark);
  }

  gitStatusCode(status: FlatTreeRow['gitStatus']): string {
    switch (status) {
      case 'modified':
        return 'M';
      case 'added':
        return 'A';
      case 'untracked':
        return 'U';
      case 'conflict':
        return '!';
      case 'deleted':
        return 'D';
      case 'renamed':
        return 'R';
      default:
        return '';
    }
  }

  isRowFocusable(row: FlatTreeRow): boolean {
    const selected = this.selectedPath();
    if (selected) {
      return selected === row.node.path;
    }
    return this.virtualRows()[0]?.id === row.id;
  }

  onRowClick(row: FlatTreeRow): void {
    this.explorer.selectPath(row.node.path);
    if (row.node.isDir) {
      void this.explorer.toggleDirectory(row.projectId, row.node.path);
    }
  }

  onRowDoubleClick(row: FlatTreeRow): void {
    this.explorer.selectPath(row.node.path);
    if (!row.node.isDir) {
      this.fileOpened.emit(row.node);
    }
  }

  onRowKeydown(event: KeyboardEvent, row: FlatTreeRow): void {
    const rows = this.visibleRows();
    const selected = this.selectedPath();
    const selectedIdx = selected ? rows.findIndex((r) => r.node.path === selected) : -1;
    const index = selectedIdx >= 0 ? selectedIdx : rows.findIndex((r) => r.id === row.id);
    if (index < 0) {
      return;
    }
    const activeRow = rows[index] ?? row;

    switch (event.key) {
      case 'ArrowDown': {
        event.preventDefault();
        const nextIdx = Math.min(rows.length - 1, index + 1);
        const next = rows[nextIdx];
        if (next) {
          this.selectAndFocusRow(next, nextIdx);
        }
        break;
      }
      case 'ArrowUp': {
        event.preventDefault();
        const prevIdx = Math.max(0, index - 1);
        const prev = rows[prevIdx];
        if (prev) {
          this.selectAndFocusRow(prev, prevIdx);
        }
        break;
      }
      case 'Home': {
        event.preventDefault();
        const first = rows[0];
        if (first) {
          this.selectAndFocusRow(first, 0);
        }
        break;
      }
      case 'End': {
        event.preventDefault();
        const lastIdx = rows.length - 1;
        const last = rows[lastIdx];
        if (last) {
          this.selectAndFocusRow(last, lastIdx);
        }
        break;
      }
      case 'ArrowRight': {
        event.preventDefault();
        if (activeRow.node.isDir && !activeRow.expanded) {
          void this.explorer.expandDirectory(activeRow.projectId, activeRow.node.path);
        } else if (activeRow.node.isDir && activeRow.expanded) {
          const firstChild = rows[index + 1];
          if (firstChild && firstChild.depth > activeRow.depth) {
            this.selectAndFocusRow(firstChild, index + 1);
          }
        }
        break;
      }
      case 'ArrowLeft': {
        event.preventDefault();
        if (activeRow.node.isDir && activeRow.expanded) {
          this.explorer.collapseDirectory(activeRow.node.path);
        } else if (activeRow.depth > 0) {
          for (let i = index - 1; i >= 0; i -= 1) {
            if (rows[i].depth < activeRow.depth) {
              this.selectAndFocusRow(rows[i], i);
              break;
            }
          }
        }
        break;
      }
      case 'Enter': {
        event.preventDefault();
        if (activeRow.node.isDir) {
          void this.explorer.toggleDirectory(activeRow.projectId, activeRow.node.path);
        } else {
          this.fileOpened.emit(activeRow.node);
        }
        break;
      }
      case ' ': {
        event.preventDefault();
        if (activeRow.node.isDir) {
          void this.explorer.toggleDirectory(activeRow.projectId, activeRow.node.path);
        } else {
          this.explorer.selectPath(activeRow.node.path);
        }
        break;
      }
      case 'F2': {
        event.preventDefault();
        this.openRenamePrompt(activeRow);
        break;
      }
      case 'F6': {
        if (event.shiftKey) {
          event.preventDefault();
          this.openRenamePrompt(activeRow);
        }
        break;
      }
      case 'Delete': {
        event.preventDefault();
        if (activeRow.depth > 0) {
          this.requestDeleteConfirmation(activeRow, false);
        }
        break;
      }
      default:
        break;
    }
  }

  private selectAndFocusRow(row: FlatTreeRow, rowIndex: number): void {
    this.explorer.selectPath(row.node.path);
    const viewport = this.treeViewportRef()?.nativeElement;
    if (viewport) {
      const rowTop = rowIndex * ROW_HEIGHT_PX;
      const rowBottom = rowTop + ROW_HEIGHT_PX;
      const viewHeight = this.effectiveViewportHeight();
      const curScroll = viewport.scrollTop;
      if (rowTop < curScroll) {
        viewport.scrollTop = rowTop;
        this.scrollTopPx.set(rowTop);
      } else if (rowBottom > curScroll + viewHeight) {
        const nextScroll = Math.max(0, rowBottom - viewHeight);
        viewport.scrollTop = nextScroll;
        this.scrollTopPx.set(nextScroll);
      }
    }
    this.focusTreeRowByPath(row.node.path);
  }

  private focusSelectedTreeRow(): void {
    const selected = this.selectedPath();
    if (selected) {
      this.focusTreeRowByPath(selected);
    }
  }

  private focusTreeRowByPath(path: string): void {
    const attemptFocus = (): boolean => {
      const viewport = this.treeViewportRef()?.nativeElement;
      if (!viewport) {
        return false;
      }
      const items = viewport.querySelectorAll<HTMLElement>('[role="treeitem"][data-row-path]');
      for (const el of Array.from(items)) {
        if (el.getAttribute('data-row-path') === path) {
          el.focus();
          return true;
        }
      }
      return false;
    };
    if (attemptFocus()) {
      return;
    }
    queueMicrotask(() => {
      if (!attemptFocus() && typeof requestAnimationFrame === 'function') {
        requestAnimationFrame(() => {
          attemptFocus();
        });
      }
    });
  }

  openHeaderOverflowMenu(event: MouseEvent): void {
    event.stopPropagation();
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const openProjects = this.explorer.openProjects();
    const activeProject = this.explorer.activeProject();
    const items: ContextMenuItem[] = [
      {
        id: 'explorer.openFolder',
        label: 'Open Project Folder...',
        icon: 'folder-open',
        action: () => this.openFolderRequested.emit(),
      },
      {
        id: 'explorer.collapseAll',
        label: 'Collapse All',
        icon: 'collapse-all',
        action: () => this.explorer.collapseAll(),
      },
      {
        id: 'explorer.reloadAll',
        label: 'Reload from Disk',
        icon: 'refresh',
        action: () => void this.explorer.reloadAll(),
      },
    ];
    if (activeProject) {
      const rootNode: ProjectTreeNode = {
        name: activeProject.name,
        path: activeProject.rootPath,
        relativePath: '',
        isDir: true,
        isSymlink: false,
        size: 0,
        fileKind: 'directory',
        extension: null,
        isHidden: false,
        isIgnored: false,
        isExcluded: false,
        directoryMark: null,
        hasChildren: true,
      };
      items.push({
        id: 'explorer.header.closeProject',
        label:
          openProjects.length > 1
            ? `Close Project (${activeProject.name})`
            : 'Close Project / Folder',
        icon: 'close',
        separatorBefore: true,
        action: () =>
          this.actionRequested.emit({
            kind: 'closeProject',
            projectId: activeProject.id,
            node: rootNode,
          }),
      });
      if (openProjects.length > 1) {
        items.push({
          id: 'explorer.header.closeAllProjects',
          label: 'Close All Projects',
          icon: 'close',
          action: () =>
            this.actionRequested.emit({
              kind: 'closeAllProjects',
              projectId: activeProject.id,
              node: rootNode,
            }),
        });
      }
    }
    this.contextMenu.openAt(
      rect ? rect.left : event.clientX,
      rect ? rect.bottom + 4 : event.clientY,
      items,
      'Explorer Actions',
    );
  }

  onRowContextMenu(event: MouseEvent, row: FlatTreeRow): void {
    event.preventDefault();
    this.explorer.selectPath(row.node.path);
    const items = this.buildContextMenuItems(row);
    this.contextMenu.openAt(event.clientX, event.clientY, items, `Actions for ${row.node.name}`);
  }

  buildContextMenuItems(row: FlatTreeRow): ContextMenuItem[] {
    const parentDir = row.node.isDir ? row.node.path : this.parentDirectory(row.node.path);
    const items: ContextMenuItem[] = [
      {
        id: 'explorer.newFile',
        label: 'New File...',
        icon: '+',
        action: () =>
          this.inlinePrompt.set({
            mode: 'newFile',
            targetPath: parentDir,
            projectId: row.projectId,
            title: `New file in ${row.node.isDir ? row.node.name : 'folder'}`,
            value: '',
          }),
      },
      {
        id: 'explorer.newFolder',
        label: 'New Folder...',
        icon: '+',
        action: () =>
          this.inlinePrompt.set({
            mode: 'newFolder',
            targetPath: parentDir,
            projectId: row.projectId,
            title: `New folder in ${row.node.isDir ? row.node.name : 'folder'}`,
            value: '',
          }),
      },
      {
        id: 'explorer.rename',
        label: row.depth === 0 ? 'Rename Project...' : 'Rename...',
        shortcut: 'Shift+F6',
        separatorBefore: true,
        action: () => this.openRenamePrompt(row),
      },
      {
        id: 'explorer.deleteTrash',
        label: 'Delete (Move to Trash)',
        shortcut: 'Del',
        danger: true,
        disabled: row.depth === 0,
        action: () => this.requestDeleteConfirmation(row, false),
      },
      {
        id: 'explorer.deletePermanent',
        label: 'Delete Permanently',
        danger: true,
        disabled: row.depth === 0,
        action: () => this.requestDeleteConfirmation(row, true),
      },
      {
        id: 'explorer.copyPath',
        label: 'Copy Path / Reference',
        shortcut: 'Cmd+Shift+C',
        separatorBefore: true,
        action: () => {
          void this.explorer.copyPathReference(row.projectRoot, row.node.path).then((ref) => {
            if (ref) {
              this.actionRequested.emit({
                kind: 'copyPath',
                projectId: row.projectId,
                node: row.node,
                payload: ref,
              });
            }
          });
        },
      },
      {
        id: 'explorer.findInFiles',
        label: 'Find in Files...',
        shortcut: 'Cmd+Shift+F',
        action: () =>
          this.actionRequested.emit({
            kind: 'findInFiles',
            projectId: row.projectId,
            node: row.node,
          }),
      },
      {
        id: 'explorer.compareWith',
        label: 'Compare With...',
        disabled: row.node.isDir,
        action: () =>
          this.actionRequested.emit({
            kind: 'compareWith',
            projectId: row.projectId,
            node: row.node,
          }),
      },
      {
        id: 'explorer.openInRightSplit',
        label: 'Open in Right Split',
        icon: 'split-horizontal',
        separatorBefore: true,
        disabled: row.node.isDir,
        action: () =>
          this.actionRequested.emit({
            kind: 'openInRightSplit',
            projectId: row.projectId,
            node: row.node,
          }),
      },
      {
        id: 'explorer.openIn',
        label: 'Open In',
        icon: 'external-link',
        children: [
          {
            id: 'explorer.openInFinder',
            label: this.osFileManagerLabel(),
            icon: 'folder-open',
            action: () =>
              this.actionRequested.emit({
                kind: 'openInFinder',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.openIn.associatedApp',
            label: 'Open in Associated Application',
            icon: 'external-link',
            action: () =>
              this.actionRequested.emit({
                kind: 'openInAssociatedApp',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.openIn.pathPopup',
            label: 'Path Popup...',
            shortcut: 'Cmd+Alt+F12',
            icon: 'copy',
            action: () =>
              this.actionRequested.emit({
                kind: 'openPathPopup',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.openIn.terminal',
            label: 'Terminal',
            icon: 'terminal',
            separatorBefore: true,
            action: () =>
              this.actionRequested.emit({
                kind: 'openInTerminal',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.openIn.externalTerminal',
            label: 'External Terminal',
            icon: 'terminal',
            action: () =>
              this.actionRequested.emit({
                kind: 'openInExternalTerminal',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.openIn.newWindow',
            label: 'New Window',
            icon: 'external-link',
            separatorBefore: true,
            disabled: row.node.isDir,
            action: () =>
              this.actionRequested.emit({
                kind: 'openInNewWindow',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.openIn.gitLog',
            label: 'Git Log',
            icon: 'git-branch',
            action: () =>
              this.actionRequested.emit({
                kind: 'gitHistory',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.openIn.browser',
            label: 'View in Browser',
            icon: 'globe',
            disabled: row.node.isDir,
            action: () =>
              this.actionRequested.emit({
                kind: 'openInBrowser',
                projectId: row.projectId,
                node: row.node,
              }),
          },
        ],
      },
      {
        id: 'explorer.localHistory',
        label: 'Local History',
        icon: 'history',
        separatorBefore: true,
        children: [
          {
            id: 'explorer.localHistory.show',
            label: 'Show History...',
            icon: 'history',
            action: () =>
              this.actionRequested.emit({
                kind: 'localHistoryShow',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.localHistory.showProject',
            label: 'Show Project History...',
            icon: 'folder-open',
            separatorBefore: true,
            action: () =>
              this.actionRequested.emit({
                kind: 'localHistoryProject',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.localHistory.recentChanges',
            label: 'Recent Changes',
            shortcut: 'Alt+Shift+C',
            icon: 'history',
            action: () =>
              this.actionRequested.emit({
                kind: 'localHistoryRecentChanges',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.localHistory.putLabel',
            label: 'Put Label...',
            icon: 'tag',
            disabled: row.node.isDir,
            action: () =>
              this.actionRequested.emit({
                kind: 'localHistoryPutLabel',
                projectId: row.projectId,
                node: row.node,
              }),
          },
        ],
      },
      {
        id: 'explorer.git',
        label: 'Git',
        icon: 'git-branch',
        children: [
          {
            id: 'explorer.gitAddToGitignore',
            label: 'Add to .gitignore',
            icon: 'eye-off',
            disabled: row.depth === 0 || row.node.name === '.gitignore',
            action: () =>
              this.actionRequested.emit({
                kind: 'gitAddToGitignore',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.gitHistory',
            label: 'Show History',
            icon: 'history',
            separatorBefore: true,
            action: () =>
              this.actionRequested.emit({
                kind: 'gitHistory',
                projectId: row.projectId,
                node: row.node,
              }),
          },
          {
            id: 'explorer.gitCompareHead',
            label: 'Compare with HEAD',
            icon: 'git-diff',
            disabled: row.node.isDir,
            action: () =>
              this.actionRequested.emit({
                kind: 'gitCompareWithHead',
                projectId: row.projectId,
                node: row.node,
              }),
          },
        ],
      },
      {
        id: 'explorer.reload',
        label: 'Reload from Disk',
        action: () => void this.explorer.reloadDirectory(row.projectId, parentDir),
      },
    ];

    if (row.depth === 0) {
      const multiRoot = this.explorer.openProjects().length > 1;
      items.push({
        id: 'explorer.closeProject',
        label: multiRoot ? 'Close Project (Remove from Workspace)' : 'Close Project / Folder',
        icon: 'close',
        separatorBefore: true,
        action: () =>
          this.actionRequested.emit({
            kind: 'closeProject',
            projectId: row.projectId,
            node: row.node,
          }),
      });
      if (multiRoot) {
        items.push({
          id: 'explorer.closeOtherProjects',
          label: 'Close Other Projects',
          action: () =>
            this.actionRequested.emit({
              kind: 'closeOtherProjects',
              projectId: row.projectId,
              node: row.node,
            }),
        });
      }
    }

    if (row.node.isDir && row.depth > 0) {
      items.push(
        {
          id: 'explorer.mark.sources',
          label: 'Mark Directory As: Sources Root',
          separatorBefore: true,
          action: () =>
            void this.explorer.markDirectory(row.projectId, row.node.relativePath, 'sourcesRoot'),
        },
        {
          id: 'explorer.mark.tests',
          label: 'Mark Directory As: Test Sources Root',
          action: () =>
            void this.explorer.markDirectory(
              row.projectId,
              row.node.relativePath,
              'testSourcesRoot',
            ),
        },
        {
          id: 'explorer.mark.resources',
          label: 'Mark Directory As: Resources',
          action: () =>
            void this.explorer.markDirectory(row.projectId, row.node.relativePath, 'resources'),
        },
        {
          id: 'explorer.mark.excluded',
          label: 'Mark Directory As: Excluded',
          action: () =>
            void this.explorer.markDirectory(row.projectId, row.node.relativePath, 'excluded'),
        },
        {
          id: 'explorer.mark.library',
          label: 'Mark Directory As: Library Root',
          action: () =>
            void this.explorer.markDirectory(row.projectId, row.node.relativePath, 'libraryRoot'),
        },
        {
          id: 'explorer.mark.clear',
          label: 'Unmark Directory',
          disabled: row.node.directoryMark === null,
          action: () =>
            void this.explorer.markDirectory(row.projectId, row.node.relativePath, null),
        },
      );
    }

    if (!row.node.isDir) {
      const lowerName = row.node.name.toLowerCase();
      if (
        lowerName.endsWith('.js') ||
        lowerName.endsWith('.mjs') ||
        lowerName.endsWith('.cjs') ||
        lowerName.endsWith('.ts') ||
        lowerName.endsWith('.mts') ||
        lowerName.endsWith('.cts') ||
        lowerName.endsWith('.sh') ||
        lowerName.endsWith('.py') ||
        lowerName.endsWith('.rs')
      ) {
        items.push({
          id: 'explorer.runFile',
          label: `Run '${row.node.name}'`,
          icon: 'play',
          separatorBefore: true,
          action: () =>
            this.actionRequested.emit({
              kind: 'runFile',
              projectId: row.projectId,
              node: row.node,
            }),
        });
      }
      if (lowerName.endsWith('.html') || lowerName.endsWith('.htm')) {
        items.push({
          id: 'explorer.runHtmlServer',
          label: `Run '${row.node.name}'`,
          shortcut: 'Ctrl+Shift+R',
          separatorBefore: true,
          action: () =>
            this.actionRequested.emit({
              kind: 'runHtmlServer',
              projectId: row.projectId,
              node: row.node,
            }),
        });
      }
      if (lowerName === 'package.json') {
        items.push({
          id: 'explorer.showNpmScripts',
          label: 'Show npm Scripts',
          separatorBefore: true,
          action: () =>
            this.actionRequested.emit({
              kind: 'showNpmScripts',
              projectId: row.projectId,
              node: row.node,
            }),
        });
      }
    }

    return items;
  }

  startCreateInSelection(mode: 'newFile' | 'newFolder'): void {
    const project = this.activeProject();
    if (!project) {
      return;
    }
    const selected = this.selectedPath();
    const row = selected ? this.visibleRows().find((r) => r.node.path === selected) : undefined;
    const targetDir = row
      ? row.node.isDir
        ? row.node.path
        : this.parentDirectory(row.node.path)
      : project.rootPath;

    this.inlinePrompt.set({
      mode,
      targetPath: targetDir,
      projectId: row?.projectId ?? project.id,
      title: mode === 'newFile' ? 'New file name' : 'New folder name',
      value: '',
    });
  }

  openRenamePrompt(row: FlatTreeRow): void {
    this.inlinePrompt.set({
      mode: row.depth === 0 ? 'renameProject' : 'rename',
      targetPath: row.node.path,
      projectId: row.projectId,
      title: row.depth === 0 ? 'Rename project' : `Rename ${row.node.name}`,
      value: row.node.name,
    });
  }

  updatePromptValue(event: Event): void {
    const target = event.target as HTMLInputElement | null;
    const value = target?.value ?? '';
    this.inlinePrompt.update((prev) => (prev ? { ...prev, value } : null));
  }

  cancelInlinePrompt(): void {
    this.inlinePrompt.set(null);
  }

  async submitInlinePrompt(event: Event): Promise<void> {
    event.preventDefault();
    const prompt = this.inlinePrompt();
    if (!prompt) {
      return;
    }
    const value = prompt.value.trim();
    if (!value) {
      return;
    }

    this.inlinePrompt.set(null);
    switch (prompt.mode) {
      case 'newFile':
        await this.explorer.createFile(prompt.targetPath, value);
        break;
      case 'newFolder':
        await this.explorer.createDirectory(prompt.targetPath, value);
        break;
      case 'rename':
        await this.explorer.renameEntry(prompt.targetPath, value);
        break;
      case 'renameProject':
        await this.explorer.renameProject(prompt.projectId, value);
        break;
    }
  }

  async restoreSelectedSnapshot(): Promise<void> {
    const snapshotId = this.selectedSnapshotId();
    const targetPath = this.historyTargetPath();
    if (!snapshotId || !targetPath) {
      return;
    }
    const restored = await this.explorer.restoreHistorySnapshot(snapshotId, targetPath);
    if (restored) {
      this.historyRestored.emit({ snapshot: restored, targetPath });
    }
  }

  formatTimestamp(timestampMs: number): string {
    const date = new Date(timestampMs);
    const hh = String(date.getHours()).padStart(2, '0');
    const mm = String(date.getMinutes()).padStart(2, '0');
    const ss = String(date.getSeconds()).padStart(2, '0');
    return `${hh}:${mm}:${ss}`;
  }

  readonly pendingDelete = signal<PendingDeleteState | null>(null);
  private readonly deleteCancelBtn = viewChild<ElementRef<HTMLButtonElement>>('deleteCancelBtn');

  requestDeleteConfirmation(row: FlatTreeRow, permanent: boolean): void {
    this.pendingDelete.set({
      path: row.node.path,
      name: row.node.name,
      isDir: row.node.isDir,
      permanent,
    });
    queueMicrotask(() => this.deleteCancelBtn()?.nativeElement.focus());
  }

  cancelDeleteConfirmation(): void {
    this.pendingDelete.set(null);
  }

  async confirmPendingDelete(permanent: boolean): Promise<void> {
    const target = this.pendingDelete();
    if (!target) {
      return;
    }
    this.pendingDelete.set(null);
    await this.explorer.deleteEntry(target.path, permanent);
  }

  onRowDragStart(event: DragEvent, row: FlatTreeRow): void {
    if (row.depth === 0) {
      event.preventDefault();
      return;
    }
    const requireAlt = this.settingsStore?.committed().appearance.dragDropWithAltOnly ?? false;
    if (requireAlt && !event.altKey) {
      event.preventDefault();
      return;
    }
    this.draggedRow = row;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'copyMove';
      event.dataTransfer.setData('text/plain', row.node.path);
      event.dataTransfer.setData(
        'application/x-dc-context',
        JSON.stringify({
          kind: row.node.isDir ? 'folder' : 'file',
          path: row.node.path,
          label: `${row.node.isDir ? '@folder' : '@file'}:${row.node.name}`,
        }),
      );
    }
  }

  onRowDragOver(event: DragEvent, row: FlatTreeRow): void {
    if (!this.draggedRow) {
      return;
    }
    const targetDir = row.node.isDir ? row.node.path : this.parentDirectory(row.node.path);
    if (
      targetDir === this.draggedRow.node.path ||
      targetDir.startsWith(`${this.draggedRow.node.path}/`) ||
      targetDir === this.parentDirectory(this.draggedRow.node.path)
    ) {
      return;
    }
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'move';
    }
    this.dropTargetPath.set(row.node.path);
  }

  onRowDragLeave(row: FlatTreeRow): void {
    if (this.dropTargetPath() === row.node.path) {
      this.dropTargetPath.set(null);
    }
  }

  onRowDrop(event: DragEvent, row: FlatTreeRow): void {
    event.preventDefault();
    event.stopPropagation();
    const dragged = this.draggedRow;
    this.draggedRow = null;
    this.dropTargetPath.set(null);
    if (!dragged) {
      return;
    }
    const targetDirPath = row.node.isDir ? row.node.path : this.parentDirectory(row.node.path);
    const targetDirName = row.node.isDir
      ? row.node.name
      : targetDirPath.slice(targetDirPath.lastIndexOf('/') + 1) || targetDirPath;
    if (
      targetDirPath === dragged.node.path ||
      targetDirPath.startsWith(`${dragged.node.path}/`) ||
      targetDirPath === this.parentDirectory(dragged.node.path)
    ) {
      return;
    }
    this.pendingMove.set({
      sourcePath: dragged.node.path,
      sourceName: dragged.node.name,
      targetDirPath,
      targetDirName,
    });
  }

  onRowDragEnd(): void {
    this.draggedRow = null;
    this.dropTargetPath.set(null);
  }

  cancelPendingMove(): void {
    this.pendingMove.set(null);
  }

  async confirmPendingMove(): Promise<void> {
    const req = this.pendingMove();
    if (!req) {
      return;
    }
    this.pendingMove.set(null);
    await this.explorer.moveEntryToDirectory(req.sourcePath, req.targetDirPath);
  }

  private osFileManagerLabel(): string {
    if (typeof navigator === 'undefined') {
      return 'File Manager';
    }
    const ua = `${navigator.platform ?? ''} ${navigator.userAgent ?? ''}`.toLowerCase();
    if (ua.includes('mac')) {
      return 'Finder';
    }
    if (ua.includes('win')) {
      return 'Explorer';
    }
    return 'File Manager';
  }

  private parentDirectory(path: string): string {
    const clean = path.replace(/\\/g, '/').replace(/\/+$/, '');
    const idx = clean.lastIndexOf('/');
    return idx > 0 ? clean.slice(0, idx) : '/';
  }
}
