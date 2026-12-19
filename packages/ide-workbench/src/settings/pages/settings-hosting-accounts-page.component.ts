import { Component, input, output } from '@angular/core';
import { HostingAccountsManagerComponent } from '@dev-commander/git-browser/hosting';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

/**
 * `Settings > Version Control > Hosting Accounts` (Prompt 035).
 * Embeds the shared `HostingAccountsManagerComponent` without duplicating account logic.
 */
@Component({
  selector: 'dc-settings-hosting-accounts-page',
  imports: [HostingAccountsManagerComponent],
  template: `
    <div class="dc-page" data-testid="settings-hosting-accounts-page">
      <dc-hosting-accounts-manager
        [restrictedMode]="restrictedMode()"
        (openExternalUrl)="openExternalUrlRequested.emit($event)"
      />
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsHostingAccountsPageComponent {
  readonly restrictedMode = input(false);
  readonly openExternalUrlRequested = output<string>();
}
