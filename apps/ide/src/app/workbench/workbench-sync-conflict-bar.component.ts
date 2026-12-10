import { Component, inject } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-sync-conflict-bar',
  imports: [DcIconComponent],
  host: { style: 'display: contents' },
  template: `
    <div class="sync-conflict-diff-bar" role="region" data-testid="dc-sync-conflict-diff-bar">
      <span class="sync-conflict-diff-msg">
        <dc-icon name="warning" [size]="13" tone="warning" />
        <span>{{ wb.i18n.t('panel.diff.syncConflictBanner') }}</span>
      </span>
      <span class="sync-conflict-diff-actions">
        <button
          type="button"
          class="dc-banner-btn"
          data-testid="dc-diff-use-local-btn"
          (click)="wb.resolveSyncConflictFromDiff('useLocal')"
        >
          {{ wb.i18n.t('panel.diff.useLocal') }}
        </button>
        <button
          type="button"
          class="dc-banner-btn dc-banner-btn-primary"
          data-testid="dc-diff-use-remote-btn"
          (click)="wb.resolveSyncConflictFromDiff('useRemote')"
        >
          {{ wb.i18n.t('panel.diff.useRemote') }}
        </button>
        <button
          type="button"
          class="dc-banner-btn"
          data-testid="dc-diff-use-merged-btn"
          (click)="wb.resolveSyncConflictFromDiff('useMerged')"
        >
          {{ wb.i18n.t('panel.diff.useMerged') }}
        </button>
      </span>
    </div>
  `,
  styles: `
    .sync-conflict-diff-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      flex-wrap: wrap;
      gap: 8px;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-warning);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 12px;
    }
    .sync-conflict-diff-msg {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-inline-size: 0;
    }
    .sync-conflict-diff-actions {
      display: inline-flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 6px;
    }
    .dc-banner-btn {
      height: 22px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-elevated);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }
    .dc-banner-btn:hover {
      background: var(--dc-bg-hover);
    }
    .dc-banner-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }
    .dc-banner-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }
  `,
})
export class WorkbenchSyncConflictBarComponent {
  readonly wb = inject(IdeWorkbenchController);
}
