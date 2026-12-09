import { Component, ElementRef, effect, input, output, viewChild } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';

/**
 * Accessible native `<dialog>` Help Dialog (`Alt+F1`) summarizing live editor accessibility
 * state and essential keyboard shortcuts for screen reader and keyboard-only users.
 *
 * Uses native `<dialog>.showModal()` (Modern Web Guidance) for top-layer rendering, inert
 * background, Escape dismissal, and automatic focus management without brittle focus traps.
 */
@Component({
  selector: 'dc-editor-accessibility-help-dialog',
  imports: [DcIconComponent],
  template: `
    <dialog
      #helpDialog
      id="dc-editor-a11y-help-dialog"
      class="a11y-help-dialog"
      aria-labelledby="dc-a11y-help-title"
      (close)="onNativeClose()"
    >
      <div class="a11y-help-surface">
        <header class="a11y-help-header">
          <div class="a11y-help-title-row">
            <dc-icon name="info" [size]="16" tone="accent" />
            <h1 id="dc-a11y-help-title" class="a11y-help-title">Editor Accessibility Help</h1>
          </div>
          <button
            #closeBtn
            type="button"
            class="a11y-help-close"
            aria-label="Close Accessibility Help"
            autofocus
            (click)="close()"
          >
            <dc-icon name="close" [size]="14" />
          </button>
        </header>

        <div class="a11y-help-body">
          <section class="a11y-help-section" aria-labelledby="dc-a11y-status-heading">
            <h2 id="dc-a11y-status-heading">Current Editor Status</h2>
            <dl class="a11y-status-grid">
              <dt>Screen Reader Optimized Mode</dt>
              <dd>
                <span>{{ screenReaderOptimized() ? 'Enabled' : 'Disabled' }}</span>
                <button
                  type="button"
                  class="a11y-toggle-btn"
                  data-testid="a11y-help-toggle-sr"
                  (click)="toggleScreenReaderMode.emit()"
                >
                  {{ screenReaderOptimized() ? 'Disable' : 'Enable' }}
                </button>
              </dd>
              <dt>Tab Key Behavior</dt>
              <dd>
                <span>{{ tabFocusMode() ? 'Tab Moves Focus' : 'Tab Indents Code' }}</span>
                <button
                  type="button"
                  class="a11y-toggle-btn"
                  data-testid="a11y-help-toggle-tab-focus"
                  (click)="toggleTabFocusMode.emit()"
                >
                  Toggle (Ctrl+Shift+M)
                </button>
              </dd>
              <dt>Tab Width</dt>
              <dd>{{ tabSize() }} columns</dd>
              <dt>Vim Modal Editing</dt>
              <dd>{{ vimEnabled() ? 'Enabled (' + vimModeLabel() + ')' : 'Disabled' }}</dd>
            </dl>
          </section>

          <section class="a11y-help-section" aria-labelledby="dc-a11y-shortcuts-heading">
            <h2 id="dc-a11y-shortcuts-heading">
              Essential Accessibility &amp; Navigation Shortcuts
            </h2>
            <table class="a11y-shortcuts-table">
              <thead>
                <tr>
                  <th scope="col">Action</th>
                  <th scope="col">Shortcut</th>
                </tr>
              </thead>
              <tbody>
                <tr>
                  <td>Open Accessibility Help</td>
                  <td><kbd>Alt+F1</kbd></td>
                </tr>
                <tr>
                  <td>Toggle Tab Moves Focus (Escape Tab Trap)</td>
                  <td><kbd>Ctrl+Shift+M</kbd></td>
                </tr>
                <tr>
                  <td>Read Current Line Aloud</td>
                  <td><kbd>Alt+Shift+L</kbd></td>
                </tr>
                <tr>
                  <td>Read Diagnostics on Current Line</td>
                  <td><kbd>Alt+Shift+D</kbd></td>
                </tr>
                <tr>
                  <td>Accessible Diff Navigator (Next / Previous Change)</td>
                  <td><kbd>Alt+F5</kbd> / <kbd>Shift+Alt+F5</kbd></td>
                </tr>
                <tr>
                  <td>Trigger Code Completion / Navigate Options</td>
                  <td>
                    <kbd>Ctrl+Space</kbd> / <kbd>Up</kbd> / <kbd>Down</kbd> / <kbd>Enter</kbd>
                  </td>
                </tr>
                <tr>
                  <td>Quick Fixes &amp; Code Actions (incl. Spellcheck)</td>
                  <td><kbd>Cmd/Ctrl+.</kbd> or <kbd>Alt+Enter</kbd></td>
                </tr>
                <tr>
                  <td>Toggle Word Wrap</td>
                  <td><kbd>Alt+Z</kbd></td>
                </tr>
                <tr>
                  <td>Cycle Workbench Focus Regions</td>
                  <td><kbd>F6</kbd></td>
                </tr>
              </tbody>
            </table>
          </section>
        </div>

        <footer class="a11y-help-footer">
          <span class="a11y-help-hint">Press Escape to close and return focus to the editor.</span>
          <button type="button" class="a11y-primary-btn" (click)="close()">Done</button>
        </footer>
      </div>
    </dialog>
  `,
  styles: `
    .a11y-help-dialog {
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-lg);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      padding: 0;
      width: min(640px, 92vw);
      max-height: 84dvh;
      box-shadow: var(--dc-shadow-lg, var(--dc-shadow));
      overscroll-behavior: contain;
    }

    .a11y-help-dialog::backdrop {
      background: color-mix(in srgb, var(--dc-bg-canvas) 68%, transparent);
      overflow: hidden;
      overscroll-behavior: contain;
    }

    .a11y-help-surface {
      display: flex;
      flex-direction: column;
      max-height: 84dvh;
    }

    .a11y-help-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 12px 16px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-header);
    }

    .a11y-help-title-row {
      display: inline-flex;
      align-items: center;
      gap: 8px;
    }

    .a11y-help-title {
      margin: 0;
      font-size: 14px;
      font-weight: 600;
      color: var(--dc-text);
    }

    .a11y-help-close {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 26px;
      height: 26px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
    }

    .a11y-help-close:hover,
    .a11y-help-close:focus-visible {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
      border-color: var(--dc-accent);
      outline: none;
    }

    .a11y-help-body {
      overflow-y: auto;
      padding: 14px 16px;
      display: flex;
      flex-direction: column;
      gap: 16px;
    }

    .a11y-help-section h2 {
      margin: 0 0 8px;
      font-size: 12px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      color: var(--dc-text-muted);
    }

    .a11y-status-grid {
      display: grid;
      grid-template-columns: minmax(180px, 1fr) minmax(0, 1.4fr);
      gap: 6px 12px;
      margin: 0;
      font-size: 12px;
    }

    .a11y-status-grid dt {
      color: var(--dc-text-muted);
      font-weight: 500;
      align-self: center;
    }

    .a11y-status-grid dd {
      margin: 0;
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      color: var(--dc-text);
    }

    .a11y-toggle-btn {
      padding: 2px 8px;
      font-size: 11px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      cursor: pointer;
    }

    .a11y-toggle-btn:hover,
    .a11y-toggle-btn:focus-visible {
      border-color: var(--dc-accent);
      background: var(--dc-bg-hover);
      outline: none;
    }

    .a11y-shortcuts-table {
      width: 100%;
      border-collapse: collapse;
      font-size: 12px;
    }

    .a11y-shortcuts-table th,
    .a11y-shortcuts-table td {
      padding: 6px 8px;
      text-align: left;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .a11y-shortcuts-table th {
      color: var(--dc-text-muted);
      font-weight: 600;
    }

    .a11y-shortcuts-table kbd {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      padding: 1px 5px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
    }

    .a11y-help-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 10px 16px;
      border-top: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
    }

    .a11y-help-hint {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .a11y-primary-btn {
      padding: 5px 14px;
      font-size: 12px;
      font-weight: 600;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-accent);
      background: var(--dc-accent);
      color: var(--dc-text-on-accent, var(--dc-bg-surface));
      cursor: pointer;
    }

    .a11y-primary-btn:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
    }
  `,
})
export class EditorAccessibilityHelpDialogComponent {
  readonly open = input<boolean>(false);
  readonly screenReaderOptimized = input<boolean>(false);
  readonly tabFocusMode = input<boolean>(false);
  readonly tabSize = input<number>(2);
  readonly vimEnabled = input<boolean>(false);
  readonly vimModeLabel = input<string>('NORMAL');

  readonly closed = output<void>();
  readonly toggleScreenReaderMode = output<void>();
  readonly toggleTabFocusMode = output<void>();

  private readonly dialogRef = viewChild<ElementRef<HTMLDialogElement>>('helpDialog');
  private readonly closeBtnRef = viewChild<ElementRef<HTMLButtonElement>>('closeBtn');

  constructor() {
    effect(() => {
      const shouldOpen = this.open();
      const dialog = this.dialogRef()?.nativeElement;
      if (!dialog) return;
      if (shouldOpen && !dialog.open) {
        if (typeof dialog.showModal === 'function') {
          dialog.showModal();
        } else {
          dialog.setAttribute('open', '');
        }
        queueMicrotask(() => this.closeBtnRef()?.nativeElement.focus());
      } else if (!shouldOpen && dialog.open) {
        dialog.close();
      }
    });
  }

  close(): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog?.open) {
      dialog.close();
    } else {
      this.closed.emit();
    }
  }

  onNativeClose(): void {
    if (this.open()) {
      this.closed.emit();
    }
  }
}
