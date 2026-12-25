import { Component, ElementRef, computed, effect, input, output, viewChild } from '@angular/core';
import { DcIconComponent, ModalDialogComponent } from '@dev-commander/ui-kit';
import type { HistorySnapshot } from './project-explorer.models';

export interface ExplorerPendingDeleteTarget {
  readonly path: string;
  readonly name: string;
  readonly isDir: boolean;
}

export interface ExplorerPendingDeleteState extends ExplorerPendingDeleteTarget {
  readonly permanent: boolean;
  /** All entries when several are deleted at once; `path` and `name` are then the first one. */
  readonly targets?: readonly ExplorerPendingDeleteTarget[];
}

export interface ExplorerPendingMoveState {
  readonly sourcePath: string;
  readonly sourceName: string;
  readonly targetDirPath: string;
  readonly targetDirName: string;
}

@Component({
  selector: 'dc-project-explorer-overlays',
  imports: [DcIconComponent, ModalDialogComponent],
  host: { style: 'display: contents' },
  template: `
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
            (click)="closeHistory.emit()"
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
                (click)="selectSnapshot.emit(snap.id)"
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
              (click)="restoreSnapshot.emit()"
            >
              Restore Selected Snapshot
            </button>
          </footer>
        }
      </aside>
    }

    <dc-modal-dialog
      [open]="pendingMove() !== null"
      title="Move File or Folder?"
      width="440px"
      [lightDismiss]="false"
      (closed)="cancelMove.emit()"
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
        <button type="button" class="dc-prompt-btn" (click)="cancelMove.emit()">Cancel</button>
        <button type="button" class="dc-prompt-btn dc-prompt-confirm" (click)="confirmMove.emit()">
          Move
        </button>
      </div>
    </dc-modal-dialog>

    <dc-modal-dialog
      [open]="pendingDelete() !== null"
      [title]="deleteDialogTitle()"
      width="440px"
      [lightDismiss]="false"
      (closed)="cancelDelete.emit()"
    >
      @if (pendingDelete(); as target) {
        @if (target.targets; as targets) {
          <div class="dc-delete-confirm-body">
            <p class="dc-delete-confirm-text">
              @if (target.permanent) {
                Permanently delete
                <strong>{{ targets.length }} items</strong>, including everything inside the
                selected folders? This action cannot be undone.
              } @else {
                Move <strong>{{ targets.length }} items</strong> to the workspace trash?
              }
            </p>
            <div class="dc-delete-confirm-path dc-delete-confirm-list">
              @for (item of targets; track item.path) {
                <div>{{ item.path }}{{ item.isDir ? '/' : '' }}</div>
              }
            </div>
          </div>
        } @else {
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
      }
      @if (pendingDelete(); as target) {
        <div dcModalFooter class="dc-delete-confirm-actions">
          <button
            #deleteCancelBtn
            type="button"
            class="dc-prompt-btn"
            (click)="cancelDelete.emit()"
          >
            Cancel
          </button>
          <button
            type="button"
            class="dc-prompt-btn dc-prompt-confirm"
            (click)="confirmDelete.emit(false)"
          >
            Move to Trash
          </button>
          @if (target.permanent) {
            <button
              type="button"
              class="dc-prompt-btn dc-prompt-danger"
              (click)="confirmDelete.emit(true)"
            >
              Delete Permanently
            </button>
          }
        </div>
      }
    </dc-modal-dialog>
  `,
  styles: `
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

    .dc-delete-confirm-list {
      display: flex;
      flex-direction: column;
      gap: 2px;
      max-height: 180px;
      overflow-y: auto;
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
export class ProjectExplorerOverlaysComponent {
  readonly historyOpen = input<boolean>(false);
  readonly historyTargetPath = input<string | null>(null);
  readonly historyTargetName = input<string>('');
  readonly historySnapshots = input<readonly HistorySnapshot[]>([]);
  readonly selectedSnapshotId = input<string | null>(null);
  readonly historyPreviewContent = input<string | null>(null);
  readonly pendingMove = input<ExplorerPendingMoveState | null>(null);
  readonly pendingDelete = input<ExplorerPendingDeleteState | null>(null);

  readonly closeHistory = output<void>();
  readonly selectSnapshot = output<string>();
  readonly restoreSnapshot = output<void>();
  readonly cancelMove = output<void>();
  readonly confirmMove = output<void>();
  readonly cancelDelete = output<void>();
  readonly confirmDelete = output<boolean>();

  readonly deleteDialogTitle = computed(() => {
    const target = this.pendingDelete();
    const count = target?.targets?.length;
    if (count) {
      return target.permanent ? `Delete ${count} Items Permanently?` : `Delete ${count} Items?`;
    }
    return target?.permanent ? 'Delete Permanently?' : 'Delete Item?';
  });

  private readonly deleteCancelBtn = viewChild<ElementRef<HTMLButtonElement>>('deleteCancelBtn');

  constructor() {
    effect(() => {
      if (this.pendingDelete() !== null) {
        queueMicrotask(() => this.deleteCancelBtn()?.nativeElement.focus());
      }
    });
  }

  formatTimestamp(timestampMs: number): string {
    const date = new Date(timestampMs);
    const hh = String(date.getHours()).padStart(2, '0');
    const mm = String(date.getMinutes()).padStart(2, '0');
    const ss = String(date.getSeconds()).padStart(2, '0');
    return `${hh}:${mm}:${ss}`;
  }
}
