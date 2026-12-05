import { Component, inject } from '@angular/core';
import { DcIconComponent, TooltipDirective } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-right-stripe',
  imports: [DcIconComponent, TooltipDirective],
  host: { style: 'display: contents' },
  template: `
    <aside class="tool-stripe right-stripe" aria-label="Right Tool Windows">
      <button
        type="button"
        class="stripe-btn"
        aria-label="AI Assistant"
        dcTooltip="AI Assistant (Claude / Gemini / Codex)"
        [class.active]="
          wb.layoutService.rightDock().open && wb.layoutService.rightDock().primaryToolId === 'ai'
        "
        (click)="wb.selectRightTool('ai')"
      >
        <dc-icon name="sparkles" [size]="20" />
        <span class="stripe-label">AI</span>
      </button>
      <button
        type="button"
        class="stripe-btn"
        aria-label="AI Agent Mode and Code Review"
        dcTooltip="Autonomous AI Agent, Multi-File Diff & Code Review"
        [class.active]="
          wb.layoutService.rightDock().open &&
          wb.layoutService.rightDock().primaryToolId === 'ai-agent'
        "
        (click)="wb.selectRightTool('ai-agent')"
      >
        <dc-icon name="bot" [size]="20" />
        <span class="stripe-label">Agent</span>
      </button>
      <button
        type="button"
        class="stripe-btn"
        aria-label="Live Share Collaboration"
        dcTooltip="Real-Time Collaborative Editing & Live Share"
        [class.active]="
          wb.layoutService.rightDock().open &&
          wb.layoutService.rightDock().primaryToolId === 'collab'
        "
        (click)="wb.selectRightTool('collab')"
      >
        <dc-icon name="users" [size]="20" />
        <span class="stripe-label">Live</span>
      </button>
      <button
        type="button"
        class="stripe-btn"
        aria-label="Database and SQL Studio"
        dcTooltip="Database / SQL Studio"
        [class.active]="
          wb.layoutService.rightDock().open && wb.layoutService.rightDock().primaryToolId === 'sql'
        "
        (click)="wb.selectRightTool('sql')"
      >
        <dc-icon name="database" [size]="20" />
        <span class="stripe-label">SQL</span>
      </button>
      <button
        type="button"
        class="stripe-btn"
        aria-label="HTTP, REST and GraphQL Client"
        dcTooltip="HTTP / REST / GraphQL Client"
        [class.active]="
          wb.layoutService.rightDock().open && wb.layoutService.rightDock().primaryToolId === 'http'
        "
        (click)="wb.selectRightTool('http')"
      >
        <dc-icon name="globe" [size]="20" />
        <span class="stripe-label">HTTP</span>
      </button>
      <button
        type="button"
        class="stripe-btn"
        aria-label="Notifications Center"
        dcTooltip="Notifications & Activity Log"
        [class.active]="
          wb.layoutService.bottomDock().open &&
          wb.layoutService.bottomDock().activeToolId === 'services' &&
          wb.servicesInitialTab() === 'notifications'
        "
        (click)="wb.openNotificationsCenter()"
      >
        <dc-icon name="bell" [size]="20" />
        <span class="stripe-label">
          Alerts{{
            wb.servicesStore.unreadCount() > 0 ? ' (' + wb.servicesStore.unreadCount() + ')' : ''
          }}
        </span>
      </button>
      <button
        type="button"
        class="stripe-btn"
        aria-label="Themes and Appearance Settings"
        dcTooltip="Themes & Appearance"
        (click)="wb.openSettings()"
      >
        <dc-icon name="palette" [size]="20" />
        <span class="stripe-label">Themes</span>
      </button>
    </aside>
  `,
})
export class WorkbenchRightStripeComponent {
  readonly wb = inject(IdeWorkbenchController);
}
