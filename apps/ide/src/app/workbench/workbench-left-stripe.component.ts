import { Component, inject } from '@angular/core';
import { DcIconComponent, TooltipDirective } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-left-stripe',
  imports: [DcIconComponent, TooltipDirective],
  host: { style: 'display: contents' },
  template: `
    <nav class="tool-stripe" aria-label="Left Tool Windows">
      @for (tool of wb.pinnedLeftToolItems(); track tool.id) {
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
            [size]="19"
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
        <dc-icon name="more-horizontal" [size]="19" />
        <span class="stripe-label">More</span>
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
          [size]="19"
        />
        <span class="stripe-label">{{
          wb.layoutService.bottomDock().open ? 'Panel' : 'Open'
        }}</span>
      </button>
    </nav>
  `,
})
export class WorkbenchLeftStripeComponent {
  readonly wb = inject(IdeWorkbenchController);
}
