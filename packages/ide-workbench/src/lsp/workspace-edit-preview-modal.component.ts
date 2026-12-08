import { Component, ElementRef, computed, effect, inject, viewChild } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { LspResourceOperationKind } from './lsp.models';
import { LspService } from './lsp.service';

/**
 * Accessible native `<dialog>` confirmation modal for `workspace/applyEdit` requests
 * (including `CreateFile`, `RenameFile`, `DeleteFile` resource operations and multi-file edits).
 */
@Component({
  selector: 'dc-workspace-edit-preview-modal',
  imports: [DcIconComponent],
  template: `
    <dialog
      #previewDialog
      class="dc-ws-edit-dialog"
      aria-labelledby="dc-ws-edit-title"
      (cancel)="onDialogCancel($event)"
      (close)="onDialogClose()"
    >
      @if (pending(); as req) {
        <header class="dc-ws-edit-header">
          <div class="dc-ws-edit-heading">
            <dc-icon name="git-diff" [size]="15" tone="accent" />
            <h1 id="dc-ws-edit-title" class="dc-ws-edit-title">{{ req.label }}</h1>
          </div>
          <button
            type="button"
            class="dc-ws-edit-icon-btn"
            aria-label="Cancel workspace edit"
            [disabled]="req.applying"
            (click)="reject()"
          >
            <dc-icon name="close" [size]="12" />
          </button>
        </header>

        <div class="dc-ws-edit-body">
          @if (req.error) {
            <div class="dc-ws-edit-alert dc-ws-edit-alert-error" role="alert">
              {{ req.error }}
            </div>
          }

          @if (req.preview.warnings.length > 0) {
            <div class="dc-ws-edit-alert dc-ws-edit-alert-warn" role="status">
              @for (warn of req.preview.warnings; track $index) {
                <div>{{ warn }}</div>
              }
            </div>
          }

          @if (req.preview.resourceOperations.length > 0) {
            <section class="dc-ws-edit-section" aria-label="File operations">
              <h2 class="dc-ws-edit-section-title">
                File Operations ({{ req.preview.resourceOperations.length }})
              </h2>
              <ul class="dc-ws-edit-op-list">
                @for (
                  op of req.preview.resourceOperations;
                  track op.kind + ':' + op.path + ':' + $index
                ) {
                  <li class="dc-ws-edit-op-row">
                    <span class="dc-ws-edit-op-badge" [attr.data-kind]="op.kind">
                      {{ formatOpKind(op.kind) }}
                    </span>
                    <span class="dc-ws-edit-op-path" [title]="op.path">
                      {{ op.path }}
                      @if (op.targetPath) {
                        <span> -> {{ op.targetPath }}</span>
                      }
                    </span>
                    <span class="dc-ws-edit-op-detail">{{ op.detail }}</span>
                  </li>
                }
              </ul>
            </section>
          }

          @if (req.preview.fileEdits.length > 0) {
            <section class="dc-ws-edit-section" aria-label="Text edits">
              <h2 class="dc-ws-edit-section-title">
                Modified Files ({{ req.preview.fileEdits.length }})
              </h2>
              <div class="dc-ws-edit-files">
                @for (file of req.preview.fileEdits; track file.uri) {
                  <article class="dc-ws-edit-file-card">
                    <div class="dc-ws-edit-file-head">
                      <span class="dc-ws-edit-file-path" [title]="file.path">{{ file.path }}</span>
                      <span class="dc-ws-edit-file-count">
                        {{ file.editCount }} edit{{ file.editCount === 1 ? '' : 's' }}
                      </span>
                    </div>
                    <div class="dc-ws-edit-diff-grid">
                      @if (file.beforeSnippet) {
                        <pre class="dc-ws-edit-snippet dc-ws-edit-before">{{
                          file.beforeSnippet
                        }}</pre>
                      }
                      <pre class="dc-ws-edit-snippet dc-ws-edit-after">{{ file.afterSnippet }}</pre>
                    </div>
                  </article>
                }
              </div>
            </section>
          }

          @if (req.preview.resourceOperations.length === 0 && req.preview.fileEdits.length === 0) {
            <p class="dc-ws-edit-empty">No file edits or resource operations in this request.</p>
          }
        </div>

        <footer class="dc-ws-edit-footer">
          <button
            type="button"
            class="dc-ws-edit-btn"
            [attr.autofocus]="hasDestructiveOp() ? '' : null"
            [disabled]="req.applying"
            (click)="reject()"
          >
            Cancel
          </button>
          <button
            type="button"
            class="dc-ws-edit-btn dc-ws-edit-btn-primary"
            [class.dc-ws-edit-btn-danger]="hasDestructiveOp()"
            [attr.autofocus]="hasDestructiveOp() ? null : ''"
            [disabled]="req.applying"
            (click)="approve()"
          >
            {{ req.applying ? 'Applying...' : 'Apply Changes' }}
          </button>
        </footer>
      }
    </dialog>
  `,
  styles: `
    .dc-ws-edit-dialog {
      width: min(680px, calc(100vw - 32px));
      max-height: min(82vh, 680px);
      padding: 0;
      margin: auto;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-lg, var(--dc-radius-md));
      background: var(--dc-bg-elevated, var(--dc-bg-surface));
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      box-shadow: var(--dc-shadow-lg, var(--dc-shadow-md));
      overflow: hidden;
    }

    .dc-ws-edit-dialog[open] {
      display: flex;
      flex-direction: column;
    }

    .dc-ws-edit-dialog:modal {
      overscroll-behavior: contain;
    }

    .dc-ws-edit-dialog::backdrop {
      background: var(--dc-backdrop, color-mix(in srgb, var(--dc-bg-base) 65%, transparent));
      overflow: hidden;
      overscroll-behavior: contain;
    }

    .dc-ws-edit-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 10px 14px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-ws-edit-heading {
      display: flex;
      align-items: center;
      gap: 8px;
      min-width: 0;
    }

    .dc-ws-edit-title {
      margin: 0;
      font-size: 13px;
      font-weight: 600;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-ws-edit-body {
      flex: 1;
      overflow-y: auto;
      padding: 12px 14px;
      display: flex;
      flex-direction: column;
      gap: 12px;
      overscroll-behavior: contain;
    }

    .dc-ws-edit-alert {
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      font-size: 11.5px;
    }

    .dc-ws-edit-alert-error {
      border-color: var(--dc-danger);
      background: var(--ed-diff-removed);
      color: var(--dc-danger);
    }

    .dc-ws-edit-alert-warn {
      border-color: var(--dc-warning);
      background: color-mix(in srgb, var(--dc-warning) 12%, var(--dc-bg-surface));
      color: var(--dc-text);
    }

    .dc-ws-edit-section {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-ws-edit-section-title {
      margin: 0;
      font-size: 11px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.03em;
      color: var(--dc-text-muted);
    }

    .dc-ws-edit-op-list {
      margin: 0;
      padding: 0;
      list-style: none;
      display: flex;
      flex-direction: column;
      gap: 5px;
    }

    .dc-ws-edit-op-row {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 6px 8px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      font-size: 11.5px;
    }

    .dc-ws-edit-op-badge {
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      font-weight: 600;
      text-transform: uppercase;
      flex-shrink: 0;
    }

    .dc-ws-edit-op-badge[data-kind='createFile'] {
      border-color: var(--dc-success);
      color: var(--dc-success);
    }

    .dc-ws-edit-op-badge[data-kind='renameFile'] {
      border-color: var(--dc-accent);
      color: var(--dc-accent);
    }

    .dc-ws-edit-op-badge[data-kind='deleteFile'] {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-ws-edit-op-path {
      flex: 1;
      font-family: var(--dc-font-mono);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-ws-edit-op-detail {
      font-size: 11px;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .dc-ws-edit-files {
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-ws-edit-file-card {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-ws-edit-file-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 5px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
    }

    .dc-ws-edit-file-path {
      font-family: var(--dc-font-mono);
      font-weight: 600;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-ws-edit-file-count {
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .dc-ws-edit-diff-grid {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
      gap: 1px;
      background: var(--dc-border-subtle);
    }

    .dc-ws-edit-snippet {
      margin: 0;
      padding: 6px 8px;
      max-height: 140px;
      overflow: auto;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      line-height: 1.45;
      white-space: pre;
    }

    .dc-ws-edit-before {
      background: var(--ed-diff-removed);
      color: var(--dc-text);
    }

    .dc-ws-edit-after {
      background: var(--ed-diff-added);
      color: var(--dc-text);
    }

    .dc-ws-edit-empty {
      margin: 0;
      color: var(--dc-text-muted);
      font-size: 12px;
      text-align: center;
      padding: 16px 0;
    }

    .dc-ws-edit-footer {
      display: flex;
      align-items: center;
      justify-content: flex-end;
      gap: 8px;
      padding: 10px 14px;
      background: var(--dc-bg-header);
      border-top: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-ws-edit-btn,
    .dc-ws-edit-icon-btn {
      height: 28px;
      padding: 0 12px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 12px;
      font-weight: 500;
      cursor: pointer;
    }

    .dc-ws-edit-icon-btn {
      height: 24px;
      width: 24px;
      padding: 0;
      display: inline-flex;
      align-items: center;
      justify-content: center;
    }

    .dc-ws-edit-btn:hover:not(:disabled),
    .dc-ws-edit-icon-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-ws-edit-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-ws-edit-btn-danger {
      background: var(--dc-danger);
      border-color: var(--dc-danger);
      color: var(--dc-accent-fg);
    }

    .dc-ws-edit-btn:disabled,
    .dc-ws-edit-icon-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-ws-edit-btn:focus-visible,
    .dc-ws-edit-icon-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }
  `,
})
export class WorkspaceEditPreviewModalComponent {
  readonly lsp = inject(LspService);
  readonly pending = this.lsp.pendingApplyEdit;

  private readonly dialogRef = viewChild<ElementRef<HTMLDialogElement>>('previewDialog');

  readonly hasDestructiveOp = computed(() => {
    const req = this.pending();
    if (!req) {
      return false;
    }
    return req.preview.resourceOperations.some((op) => op.kind === 'deleteFile');
  });

  constructor() {
    effect(() => {
      const req = this.pending();
      const dialog = this.dialogRef()?.nativeElement;
      if (!dialog) {
        return;
      }
      if (req !== null) {
        if (!dialog.open) {
          if (typeof dialog.showModal === 'function') {
            dialog.showModal();
          } else {
            dialog.setAttribute('open', '');
          }
        }
      } else if (dialog.open) {
        if (typeof dialog.close === 'function') {
          dialog.close('');
        } else {
          dialog.removeAttribute('open');
        }
      }
    });
  }

  formatOpKind(kind: LspResourceOperationKind): string {
    switch (kind) {
      case 'createFile':
        return 'Create';
      case 'renameFile':
        return 'Rename';
      case 'deleteFile':
        return 'Delete';
    }
  }

  approve(): void {
    void this.lsp.approvePendingApplyEdit();
  }

  reject(): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog && dialog.open && typeof dialog.close === 'function') {
      dialog.close('cancel');
      return;
    }
    void this.lsp.rejectPendingApplyEdit();
  }

  onDialogCancel(event: Event): void {
    event.preventDefault();
    void this.lsp.rejectPendingApplyEdit();
  }

  onDialogClose(): void {
    const dialog = this.dialogRef()?.nativeElement;
    const ret = dialog?.returnValue ?? '';
    if (dialog) {
      dialog.returnValue = '';
    }
    if (ret !== 'approved' && this.pending() !== null) {
      void this.lsp.rejectPendingApplyEdit();
    }
  }
}
