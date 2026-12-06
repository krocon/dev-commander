import { Component, computed, effect, input, output, signal } from '@angular/core';
import { DcIconComponent, ModalDialogComponent } from '@dev-commander/ui-kit';
import {
  CopyPathCopiedEvent,
  CopyReferenceOption,
  buildCopyReferenceOptions,
} from './tab-actions.models';

@Component({
  selector: 'dc-copy-path-dialog',
  imports: [ModalDialogComponent, DcIconComponent],
  host: {
    '(keydown)': 'onKeydown($event)',
  },
  template: `
    <dc-modal-dialog
      [open]="open()"
      title="Copy Path/Reference..."
      width="620px"
      (closed)="close()"
    >
      <div class="dc-cpr">
        <p class="dc-cpr-subtitle">
          Choose a path or reference format to copy to clipboard. Press keys <kbd>1</kbd>-<kbd
            >6</kbd
          >
          for instant selection.
        </p>

        <div class="dc-cpr-list" role="listbox" aria-label="Copy path and reference formats">
          @for (option of resolvedOptions(); track option.id; let idx = $index) {
            <button
              type="button"
              role="option"
              class="dc-cpr-row"
              [class.selected]="selectedIndex() === idx"
              [class.unavailable]="!option.available"
              [disabled]="!option.available"
              [attr.aria-selected]="selectedIndex() === idx"
              (mouseenter)="selectIndex(idx)"
              (click)="copyOption(option)"
            >
              <span class="dc-cpr-key" aria-hidden="true">{{ option.keyIndex }}</span>
              <span class="dc-cpr-copy">
                <span class="dc-cpr-head">
                  <span class="dc-cpr-label">{{ option.label }}</span>
                  <span class="dc-cpr-desc">{{ option.description }}</span>
                </span>
                <code class="dc-cpr-preview">{{ option.value }}</code>
              </span>
              <span class="dc-cpr-action">
                @if (lastCopiedId() === option.id) {
                  <dc-icon name="check" [size]="14" tone="success" />
                } @else {
                  <dc-icon name="copy" [size]="14" tone="muted" />
                }
              </span>
            </button>
          }
        </div>

        @if (statusMessage()) {
          <div class="dc-cpr-status" role="status" aria-live="polite">
            <dc-icon name="check-circle" [size]="14" tone="success" />
            <span>{{ statusMessage() }}</span>
          </div>
        }

        <footer class="dc-cpr-hints">
          <span><kbd>1-6</kbd> Quick copy</span>
          <span><kbd>Up/Down</kbd> Navigate</span>
          <span><kbd>Enter</kbd> Copy selected</span>
          <span><kbd>Esc</kbd> Close</span>
        </footer>
      </div>

      <div dcModalFooter class="dc-cpr-footer">
        <button type="button" class="dc-cpr-btn" (click)="close()">Close</button>
        <button
          type="button"
          class="dc-cpr-btn dc-cpr-btn-primary"
          [disabled]="!activeOption()?.available"
          (click)="copyActiveOption()"
        >
          <dc-icon name="copy" [size]="13" />
          <span>Copy Selected</span>
        </button>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-cpr {
      display: flex;
      flex-direction: column;
      gap: 10px;
      font-family: var(--dc-font-ui);
      color: var(--dc-text);
    }

    .dc-cpr-subtitle {
      margin: 0;
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .dc-cpr-list {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-cpr-row {
      display: flex;
      align-items: center;
      gap: 10px;
      width: 100%;
      min-height: 44px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
    }

    .dc-cpr-row:hover:not(:disabled) {
      background: var(--dc-bg-hover);
      border-color: var(--dc-border);
    }

    .dc-cpr-row.selected {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-cpr-row.unavailable,
    .dc-cpr-row:disabled {
      opacity: 0.52;
      cursor: not-allowed;
    }

    .dc-cpr-row:focus-visible,
    .dc-cpr-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-cpr-key {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 22px;
      height: 22px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-accent);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 700;
      flex-shrink: 0;
    }

    .dc-cpr-copy {
      flex: 1;
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 3px;
    }

    .dc-cpr-head {
      display: flex;
      align-items: baseline;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-cpr-label {
      font-size: 12px;
      font-weight: 600;
    }

    .dc-cpr-desc {
      font-size: 11px;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .dc-cpr-preview {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-cpr-row.selected .dc-cpr-preview {
      color: var(--dc-text);
    }

    .dc-cpr-action {
      display: inline-flex;
      align-items: center;
      flex-shrink: 0;
    }

    .dc-cpr-status {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-success);
      background: color-mix(in oklab, var(--dc-success) 12%, var(--dc-bg-surface));
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-cpr-hints {
      display: flex;
      flex-wrap: wrap;
      gap: 12px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-cpr kbd {
      padding: 1px 5px;
      border-radius: 3px;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-cpr-footer {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    .dc-cpr-btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      min-height: 28px;
      padding: 0 12px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      cursor: pointer;
    }

    .dc-cpr-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-cpr-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-cpr-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-cpr-btn-primary:hover:not(:disabled) {
      background: var(--dc-accent);
      filter: brightness(1.06);
    }
  `,
})
export class CopyPathDialogComponent {
  readonly open = input<boolean>(false);
  readonly filePath = input<string>('/workspace/dev-commander/apps/ide/package.json');
  readonly workspaceRoot = input<string | null>('/workspace/dev-commander');
  readonly repoRoot = input<string | null>('/workspace/dev-commander');
  readonly line = input<number | null>(14);
  readonly column = input<number | null>(5);
  readonly remoteRepoUrl = input<string | null>(null);
  readonly branchOrCommit = input<string | null>(null);
  readonly options = input<readonly CopyReferenceOption[] | null>(null);

  readonly copied = output<CopyPathCopiedEvent>();
  readonly closed = output<void>();

  readonly selectedIndex = signal<number>(0);
  readonly lastCopiedId = signal<string | null>(null);
  readonly statusMessage = signal<string | null>(null);

  readonly resolvedOptions = computed<readonly CopyReferenceOption[]>(() => {
    const provided = this.options();
    if (provided && provided.length > 0) {
      return provided;
    }
    return buildCopyReferenceOptions({
      filePath: this.filePath(),
      workspaceRoot: this.workspaceRoot(),
      repoRoot: this.repoRoot(),
      line: this.line(),
      column: this.column(),
      remoteRepoUrl: this.remoteRepoUrl(),
      branchOrCommit: this.branchOrCommit(),
    });
  });

  readonly activeOption = computed<CopyReferenceOption | null>(() => {
    const list = this.resolvedOptions();
    return list[this.selectedIndex()] ?? list[0] ?? null;
  });

  constructor() {
    effect(() => {
      if (this.open()) {
        this.selectedIndex.set(0);
        this.lastCopiedId.set(null);
        this.statusMessage.set(null);
      }
    });
  }

  selectIndex(index: number): void {
    const list = this.resolvedOptions();
    if (index >= 0 && index < list.length) {
      this.selectedIndex.set(index);
    }
  }

  onKeydown(event: KeyboardEvent): void {
    if (!this.open()) {
      return;
    }
    const list = this.resolvedOptions();
    if (list.length === 0) {
      return;
    }

    if (event.key >= '1' && event.key <= '6' && !event.ctrlKey && !event.metaKey && !event.altKey) {
      const targetIndex = Number(event.key) - 1;
      const option = list[targetIndex];
      if (option && option.available) {
        event.preventDefault();
        this.selectedIndex.set(targetIndex);
        void this.copyOption(option);
      }
      return;
    }

    if (event.key === 'ArrowDown') {
      event.preventDefault();
      this.selectedIndex.update((idx) => (idx + 1) % list.length);
      return;
    }

    if (event.key === 'ArrowUp') {
      event.preventDefault();
      this.selectedIndex.update((idx) => (idx - 1 + list.length) % list.length);
      return;
    }

    if (event.key === 'Enter') {
      const target = event.target;
      if (target instanceof HTMLElement && target.closest('button:not([role="option"])')) {
        return;
      }
      const active = this.activeOption();
      if (active?.available) {
        event.preventDefault();
        void this.copyOption(active);
      }
    }
  }

  copyActiveOption(): void {
    const active = this.activeOption();
    if (active?.available) {
      void this.copyOption(active);
    }
  }

  async copyOption(option: CopyReferenceOption): Promise<void> {
    if (!option.available) {
      return;
    }

    let clipboardSuccess = false;
    try {
      const clipboard = globalThis.navigator?.clipboard;
      if (clipboard && typeof clipboard.writeText === 'function') {
        await clipboard.writeText(option.value);
        clipboardSuccess = true;
      }
    } catch {
      clipboardSuccess = false;
    }

    this.lastCopiedId.set(option.id);
    this.statusMessage.set(`Copied ${option.label}: ${option.value}`);
    this.copied.emit({ option, clipboardSuccess });
  }

  close(): void {
    this.closed.emit();
  }
}
