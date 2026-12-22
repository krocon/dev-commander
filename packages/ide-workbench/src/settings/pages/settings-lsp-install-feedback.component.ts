import { Component, computed, inject } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { LspService } from '../../lsp/lsp.service';

@Component({
  selector: 'dc-settings-lsp-install-feedback',
  imports: [DcIconComponent],
  template: `
    @if (lsp.installProgress(); as prog) {
      @if (lsp.installingServerId()) {
        <div class="dc-lsp-progress" role="status" aria-live="polite">
          <div class="dc-lsp-progress-head">
            <dc-icon name="spinner" [size]="13" [spin]="true" tone="accent" />
            <span>Installing {{ prog.serverId }} ({{ prog.stage }}): {{ prog.message }}</span>
          </div>
          <div
            class="dc-lsp-progress-bar"
            [class.dc-lsp-progress-bar-indeterminate]="progressPercent() === null"
            role="progressbar"
            [attr.aria-valuenow]="progressPercent()"
            aria-valuemin="0"
            aria-valuemax="100"
            [attr.aria-label]="'Installing ' + prog.serverId"
          >
            <div class="dc-lsp-progress-fill" [style.width.%]="progressPercent() ?? 35"></div>
          </div>
        </div>
      }
    }
    @if (lsp.installError(); as err) {
      <div class="dc-lsp-error" role="alert">
        <span>{{ err }}</span>
        <button type="button" class="dc-lsp-dismiss-btn" (click)="lsp.clearInstallError()">
          Dismiss
        </button>
      </div>
    }
  `,
  styles: `
    .dc-lsp-progress {
      display: flex;
      flex-direction: column;
      gap: 6px;
      margin-top: 6px;
      padding: 8px 10px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: color-mix(in oklab, var(--dc-accent) 8%, var(--dc-bg-surface));
      color: var(--dc-accent);
      font-size: 12px;
    }
    .dc-lsp-progress-head {
      display: flex;
      align-items: center;
      gap: 6px;
    }
    .dc-lsp-progress-bar {
      position: relative;
      height: 4px;
      overflow: hidden;
      border-radius: 999px;
      background: color-mix(in oklab, var(--dc-accent) 20%, var(--dc-border-subtle));
    }
    .dc-lsp-progress-fill {
      height: 100%;
      border-radius: 999px;
      background: var(--dc-accent);
      transition: width 120ms linear;
    }
    .dc-lsp-progress-bar-indeterminate .dc-lsp-progress-fill {
      animation: dc-settings-lsp-indeterminate 1.2s ease-in-out infinite;
    }
    @keyframes dc-settings-lsp-indeterminate {
      0% {
        transform: translateX(-100%);
      }
      100% {
        transform: translateX(300%);
      }
    }
    @media (prefers-reduced-motion: reduce) {
      .dc-lsp-progress-bar-indeterminate .dc-lsp-progress-fill {
        animation: none;
      }
    }
    .dc-lsp-error {
      display: flex;
      align-items: flex-start;
      justify-content: space-between;
      gap: 8px;
      margin-top: 6px;
      padding: 8px 10px;
      border: 1px solid color-mix(in oklab, var(--dc-danger) 40%, var(--dc-border-subtle));
      border-radius: var(--dc-radius-sm);
      background: color-mix(in oklab, var(--dc-danger) 10%, var(--dc-bg-surface));
      color: var(--dc-danger);
      font-size: 12px;
      overflow-wrap: anywhere;
    }
    .dc-lsp-dismiss-btn {
      flex-shrink: 0;
      height: 24px;
      padding: 0 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }
    .dc-lsp-dismiss-btn:hover {
      background: var(--dc-bg-hover);
    }
  `,
})
export class SettingsLspInstallFeedbackComponent {
  readonly lsp = inject(LspService);

  readonly progressPercent = computed<number | null>(() => {
    const prog = this.lsp.installProgress();
    if (!prog || !prog.totalBytes || prog.totalBytes <= 0) {
      return null;
    }
    return Math.min(100, Math.max(0, Math.round((prog.bytesDownloaded / prog.totalBytes) * 100)));
  });
}

export const SETTINGS_LANGUAGES_PAGE_STYLES = `
  .dc-compact-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 220px;
    overflow-y: auto;
    margin-top: 6px;
  }
  .dc-compact-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px;
    border: 1px solid var(--dc-border-subtle);
    border-radius: var(--dc-radius-sm);
    background: var(--dc-bg-surface);
    font-size: 12px;
  }
  .dc-compact-main {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .dc-compact-sub {
    color: var(--dc-text-muted);
    font-family: var(--dc-font-mono);
    font-size: 11px;
  }
  .dc-pill-meta {
    font-size: 10px;
    padding: 1px 6px;
    border-radius: 999px;
    border: 1px solid var(--dc-border);
    color: var(--dc-text-muted);
  }
  .dc-compact-actions {
    display: inline-flex;
    gap: 4px;
    flex-shrink: 0;
  }
  .dc-inline-confirm {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    margin-top: 6px;
    border: 1px solid var(--dc-accent);
    border-radius: var(--dc-radius-sm);
    background: color-mix(in oklab, var(--dc-accent) 10%, var(--dc-bg-surface));
    font-size: 12px;
  }
  .dc-btn-inline-spinner {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .dc-subsection-title {
    margin: 10px 0 4px;
    font-size: 12px;
    font-weight: 600;
  }
  .dc-json-input {
    flex: 1;
    font-family: var(--dc-font-mono);
    font-size: 11px;
    min-height: 44px;
  }
  .dc-form-error {
    margin: 4px 0 0;
    font-size: 11px;
    color: var(--dc-danger);
  }
  .dc-project-approve-dialog {
    flex-direction: column;
    align-items: flex-start;
  }
  .dc-project-approve-details {
    display: flex;
    flex-direction: column;
    gap: 3px;
    word-break: break-all;
  }
`;
