import { Component, effect, inject, untracked } from '@angular/core';
import { DcIconComponent, ModalDialogComponent } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';
import { WorkspaceTrustPromptService } from './workspace-trust-prompt.service';

@Component({
  selector: 'dc-workspace-trust-prompt',
  imports: [DcIconComponent, ModalDialogComponent],
  host: { style: 'display: contents' },
  template: `
    <dc-modal-dialog
      [open]="prompt.pendingRoot() !== null"
      title="Do you trust the authors of this folder?"
      width="640px"
      [lightDismiss]="false"
      (closed)="prompt.decideLater()"
    >
      <div class="trust-prompt">
        <div class="trust-prompt-lead">
          <dc-icon name="shield-alert" [size]="36" tone="warning" />
          <p>
            This folder is open in <strong>Restricted Mode</strong>. Until you trust it, Dev
            Commander will not run anything from it.
          </p>
        </div>
        <code class="trust-prompt-path">{{ prompt.pendingRoot() }}</code>
        <div class="trust-prompt-columns">
          <section>
            <h3>Restricted Mode</h3>
            <ul>
              <li>Browsing and reading files works.</li>
              <li>The terminal and run buttons for scripts are blocked.</li>
              <li>
                Saving and creating files, Git push, language servers, and extensions are blocked.
              </li>
            </ul>
          </section>
          <section>
            <h3>Trusted</h3>
            <ul>
              <li>All features are enabled.</li>
              <li>Scripts and tools from this folder can run code on your computer.</li>
              <li>Choose this only if you know where the code comes from.</li>
            </ul>
          </section>
        </div>
        <p class="trust-prompt-hint">
          You can change this at any time via the shield in the status bar.
        </p>
      </div>
      <div dcModalFooter class="trust-prompt-actions">
        <button
          type="button"
          class="trust-prompt-btn"
          [disabled]="prompt.busy()"
          (click)="prompt.stayRestricted()"
        >
          Stay in Restricted Mode
        </button>
        <button
          type="button"
          class="trust-prompt-btn trust-prompt-btn-primary"
          data-autofocus="true"
          [disabled]="prompt.busy()"
          (click)="prompt.trust()"
        >
          <dc-icon name="shield" [size]="14" />
          <span>Trust Folder</span>
        </button>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .trust-prompt {
      display: flex;
      flex-direction: column;
      gap: 14px;
      color: var(--dc-text);
      font-size: 13px;
      line-height: 1.5;
    }

    .trust-prompt-lead {
      display: flex;
      align-items: center;
      gap: 14px;
    }

    .trust-prompt-lead p {
      margin: 0;
      font-size: 14px;
    }

    .trust-prompt-path {
      padding: 6px 10px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-control);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 12px;
      overflow-wrap: anywhere;
    }

    .trust-prompt-columns {
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 12px;
    }

    .trust-prompt-columns section {
      padding: 10px 12px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .trust-prompt-columns h3 {
      margin: 0 0 6px;
      font-size: 13px;
      font-weight: 600;
    }

    .trust-prompt-columns ul {
      margin: 0;
      padding-left: 18px;
      color: var(--dc-text-muted);
    }

    .trust-prompt-hint {
      margin: 0;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .trust-prompt-actions {
      display: flex;
      justify-content: flex-end;
      gap: 8px;
    }

    .trust-prompt-btn {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-height: 30px;
      padding: 0 14px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 13px;
      cursor: pointer;
    }

    .trust-prompt-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .trust-prompt-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .trust-prompt-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .trust-prompt-btn-primary {
      border-color: var(--dc-accent);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .trust-prompt-btn-primary:hover:not(:disabled) {
      filter: brightness(1.06);
    }
  `,
})
export class WorkspaceTrustPromptComponent {
  readonly prompt = inject(WorkspaceTrustPromptService);
  private readonly wb = inject(IdeWorkbenchController);

  constructor() {
    effect(() => {
      const root = this.wb.activeProjectRoot();
      untracked(() => void this.prompt.evaluate(root));
    });
  }
}
