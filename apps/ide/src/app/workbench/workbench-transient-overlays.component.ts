import { Component, inject } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-transient-overlays',
  imports: [DcIconComponent],
  host: { style: 'display: contents' },
  template: `
    @if (
      wb.productivityService.viewModes().screencastMode &&
        wb.productivityService.screencastEvents()[0];
      as hud
    ) {
      <div class="screencast-hud" role="status" aria-live="polite">
        <kbd>{{ hud.keys }}</kbd>
      </div>
    }

    @if (wb.osFileDropActive()) {
      <div class="workbench-drop-overlay" role="status" aria-live="polite">
        <div class="workbench-drop-card">
          <dc-icon name="folder-open" [size]="24" tone="accent" />
          <span>{{ wb.i18n.t('overlay.dropTitle') }}</span>
          <span class="workbench-drop-sub">{{ wb.i18n.t('overlay.dropSubtitle') }}</span>
        </div>
      </div>
    }
  `,
  styles: `
    .screencast-hud {
      position: fixed;
      right: 24px;
      bottom: 42px;
      z-index: 900;
      padding: 8px 14px;
      border-radius: var(--dc-radius-md);
      border: 1px solid var(--dc-accent);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      box-shadow: var(--dc-shadow);
      font-family: var(--dc-font-mono);
      font-size: 14px;
      font-weight: 700;
      pointer-events: none;
    }
    .workbench-drop-overlay {
      position: fixed;
      inset: 12px;
      z-index: 420;
      display: grid;
      place-items: center;
      border-radius: var(--dc-radius-lg);
      border: 2px dashed var(--dc-accent);
      background: color-mix(in oklab, var(--dc-bg-surface) 84%, transparent);
      -webkit-backdrop-filter: blur(4px);
      backdrop-filter: blur(4px);
      pointer-events: none;
    }
    .workbench-drop-card {
      display: flex;
      flex-direction: column;
      align-items: center;
      gap: 6px;
      padding: 18px 28px;
      border-radius: var(--dc-radius-md);
      border: 1px solid var(--dc-accent);
      background: var(--dc-bg-elevated);
      color: var(--dc-text);
      box-shadow: var(--dc-shadow-md);
      font-size: 13px;
      font-weight: 600;
    }
    .workbench-drop-sub {
      font-size: 11px;
      font-weight: 400;
      color: var(--dc-text-muted);
    }
  `,
})
export class WorkbenchTransientOverlaysComponent {
  readonly wb = inject(IdeWorkbenchController);
}
