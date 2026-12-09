import { Component, input, output } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { EditorNextEditProposal } from './next-edit.helper';

@Component({
  selector: 'dc-editor-next-edit-banner',
  imports: [DcIconComponent],
  template: `
    @if (proposal(); as cfProp) {
      <div
        class="se-ne-cross-file-banner"
        data-testid="next-edit-cross-file-banner"
        role="status"
        aria-live="polite"
      >
        <div class="se-ne-cf-head">
          <dc-icon name="sparkles" [size]="12" tone="accent" />
          <span class="se-ne-cf-title">
            Next Edit in <code>{{ cfProp.targetFilePath }}:{{ cfProp.startLine }}</code>
          </span>
          @if (cfProp.rationale) {
            <span class="se-ne-cf-rationale">{{ cfProp.rationale }}</span>
          }
          <span class="se-ne-cf-hint">
            Tab: Jump to {{ cfProp.targetFilePath }}:{{ cfProp.startLine }} · Esc: Dismiss
          </span>
          <button
            type="button"
            class="se-ne-cf-btn primary"
            data-testid="next-edit-cross-file-jump-btn"
            (click)="jumpRequested.emit()"
          >
            Jump
          </button>
          <button
            type="button"
            class="se-ne-cf-btn"
            data-testid="next-edit-cross-file-dismiss-btn"
            (click)="dismissRequested.emit()"
          >
            Dismiss
          </button>
        </div>
        <div class="se-ne-cf-diff">
          @if (cfProp.originalText) {
            <span class="se-ne-cf-del">{{ cfProp.originalText }}</span>
          }
          <span class="se-ne-cf-add">{{ cfProp.replacementText }}</span>
        </div>
      </div>
    }
  `,
  styles: `
    .se-ne-cross-file-banner {
      position: sticky;
      top: 4px;
      z-index: 12;
      margin: 4px 12px 6px;
      padding: 6px 10px;
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-elevated, var(--dc-bg-surface));
      color: var(--dc-text);
      display: flex;
      flex-direction: column;
      gap: 4px;
      font-family: var(--dc-font-ui);
      font-size: 12px;
      box-shadow: var(--dc-shadow-popup, var(--dc-shadow));
    }

    .se-ne-cf-head {
      display: flex;
      align-items: center;
      gap: 8px;
      flex-wrap: wrap;
    }

    .se-ne-cf-title {
      font-weight: 600;
      color: var(--dc-text);
    }

    .se-ne-cf-rationale,
    .se-ne-cf-hint {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .se-ne-cf-btn {
      height: 22px;
      padding: 0 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .se-ne-cf-btn.primary {
      border-color: var(--dc-accent);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .se-ne-cf-diff {
      display: flex;
      gap: 8px;
      flex-wrap: wrap;
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .se-ne-cf-del {
      text-decoration: line-through;
      color: var(--dc-danger);
    }

    .se-ne-cf-add {
      color: var(--dc-success, var(--dc-accent));
    }
  `,
})
export class EditorNextEditBannerComponent {
  readonly proposal = input<EditorNextEditProposal | null>(null);
  readonly jumpRequested = output<void>();
  readonly dismissRequested = output<void>();
}
