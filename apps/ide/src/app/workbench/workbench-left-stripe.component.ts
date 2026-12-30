import { Component, inject } from '@angular/core';
import { DcIconComponent, TooltipDirective } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-left-stripe',
  imports: [DcIconComponent, TooltipDirective],
  host: { style: 'display: contents' },
  template: `
    <nav class="tool-stripe" [attr.aria-label]="wb.i18n.t('dock.leftStripeAria')">
      @for (tool of wb.pinnedLeftToolItems(); track tool.id) {
        @if (tool.id === wb.leftStripeSeparatorBefore()) {
          <div class="stripe-separator" role="separator"></div>
        }
        <button
          type="button"
          class="stripe-btn"
          [attr.aria-label]="tool.ariaLabel"
          [dcTooltip]="tool.tooltip + ' (Right-click to pin/unpin)'"
          [class.active]="
            wb.layoutService.leftDock().open &&
            (wb.layoutService.leftDock().primaryToolId === tool.id ||
              wb.layoutService.leftDock().secondaryToolId === tool.id)
          "
          [attr.aria-pressed]="
            wb.layoutService.leftDock().open &&
            (wb.layoutService.leftDock().primaryToolId === tool.id ||
              wb.layoutService.leftDock().secondaryToolId === tool.id)
          "
          (click)="wb.selectLeftTool(tool.id)"
          (contextmenu)="wb.onLeftStripeContextMenu($event, tool)"
        >
          <dc-icon
            [name]="
              tool.id === 'security' && wb.securityService.restrictedMode()
                ? 'shield-alert'
                : tool.icon
            "
            [size]="20"
            [tone]="
              tool.id === 'security' && wb.securityService.restrictedMode() ? 'warning' : 'default'
            "
          />
          <span class="stripe-label">{{ tool.label }}</span>
        </button>
      }

      <button
        type="button"
        class="stripe-btn"
        aria-label="More Tool Windows"
        aria-haspopup="menu"
        dcTooltip="More Tool Windows (Security, Analysis, Architecture, Marketplace, Power Tools, Extensions)"
        [class.active]="wb.isOverflowLeftToolActive()"
        (click)="wb.openLeftToolMoreMenu($event)"
      >
        <dc-icon name="more-horizontal" [size]="20" />
        <span class="stripe-label">More</span>
      </button>

      <div class="stripe-bottom-group" role="group" aria-label="Bottom Tool Window Shortcuts">
        <button
          type="button"
          class="stripe-btn"
          aria-label="Terminal Console"
          dcTooltip="Terminal / Console (Alt+F12)"
          [class.active]="
            wb.layoutService.bottomDock().open &&
            wb.layoutService.bottomDock().activeToolId === 'terminal'
          "
          [attr.aria-pressed]="
            wb.layoutService.bottomDock().open &&
            wb.layoutService.bottomDock().activeToolId === 'terminal'
          "
          (click)="wb.selectBottomTool('terminal')"
        >
          <dc-icon name="terminal" [size]="20" />
          <span class="stripe-label">Console</span>
        </button>

        <button
          type="button"
          class="stripe-btn"
          aria-label="Problems"
          dcTooltip="Problems & Diagnostics"
          [class.active]="
            wb.layoutService.bottomDock().open &&
            wb.layoutService.bottomDock().activeToolId === 'problems'
          "
          [attr.aria-pressed]="
            wb.layoutService.bottomDock().open &&
            wb.layoutService.bottomDock().activeToolId === 'problems'
          "
          (click)="wb.selectBottomTool('problems')"
        >
          <dc-icon name="warning" [size]="20" />
          <span class="stripe-label">Problems</span>
        </button>

        <button
          type="button"
          class="stripe-btn"
          aria-label="Git"
          dcTooltip="Git (Cmd+9)"
          [class.active]="
            wb.layoutService.bottomDock().open &&
            wb.layoutService.bottomDock().activeToolId === 'git'
          "
          [attr.aria-pressed]="
            wb.layoutService.bottomDock().open &&
            wb.layoutService.bottomDock().activeToolId === 'git'
          "
          (click)="wb.selectBottomTool('git')"
        >
          <dc-icon name="git-branch" [size]="20" />
          <span class="stripe-label">Git</span>
        </button>

        <button
          type="button"
          class="stripe-btn stripe-btn-bottom"
          aria-label="Collapse or expand bottom panel"
          [attr.aria-expanded]="wb.layoutService.bottomDock().open"
          [dcTooltip]="
            wb.layoutService.bottomDock().open
              ? 'Collapse Bottom Panel (Shift+Esc)'
              : 'Expand Bottom Panel (Shift+Esc)'
          "
          [class.active]="wb.layoutService.bottomDock().open"
          (click)="wb.toggleBottomPanel()"
        >
          <dc-icon
            [name]="wb.layoutService.bottomDock().open ? 'panel-bottom' : 'chevron-up'"
            [size]="20"
          />
          <span class="stripe-label">{{
            wb.layoutService.bottomDock().open ? 'Panel' : 'Open'
          }}</span>
        </button>
      </div>
    </nav>
  `,
})
export class WorkbenchLeftStripeComponent {
  readonly wb = inject(IdeWorkbenchController);
}
