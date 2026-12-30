import { Component, inject, input } from '@angular/core';
import { I18nService } from '@dev-commander/ui-kit';
import { SettingsStoreService } from '../settings-store.service';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';

/**
 * `Settings > Version Control > Update Project` (Design 043): the stored method and whether the
 * dialog asks; the way back from "Don't show again".
 */
@Component({
  selector: 'dc-settings-update-project',
  template: `
    <div
      class="dc-row-inline"
      [class.dc-search-hit]="matches('update project pull merge rebase method')"
    >
      <label class="dc-label" for="dc-vcs-update-method">{{
        i18n.t('settings.vcs.updateMethod')
      }}</label>
      <select
        id="dc-vcs-update-method"
        class="dc-select"
        data-testid="settings-update-method"
        (change)="setMethod($event)"
      >
        <option value="merge" [selected]="method() === 'merge'">
          {{ i18n.t('git.pull.merge') }}
        </option>
        <option value="rebase" [selected]="method() === 'rebase'">
          {{ i18n.t('git.pull.rebase') }}
        </option>
      </select>
    </div>
    <label
      class="dc-checkbox-label"
      [class.dc-search-hit]="matches('update project dialog ask show again')"
    >
      <input
        type="checkbox"
        data-testid="settings-update-dialog"
        [checked]="store.draft().versionControl.showUpdateProjectDialog"
        (change)="setShowDialog($event)"
      />
      <span>{{ i18n.t('settings.vcs.updateDialog') }}</span>
    </label>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsUpdateProjectComponent {
  readonly i18n = inject(I18nService);
  readonly store = inject(SettingsStoreService);
  readonly searchQuery = input('');

  method(): string {
    return this.store.draft().versionControl.updateProjectMethod;
  }

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  setMethod(event: Event): void {
    const rebase = (event.target as HTMLSelectElement).value === 'rebase';
    this.store.patchVersionControl({ updateProjectMethod: rebase ? 'rebase' : 'merge' });
  }

  setShowDialog(event: Event): void {
    this.store.patchVersionControl({
      showUpdateProjectDialog: (event.target as HTMLInputElement).checked,
    });
  }
}
