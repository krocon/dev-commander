import { Component, inject, input } from '@angular/core';
import { GIT_BACKEND_API } from '@dev-commander/git-browser/token';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { SettingsStoreService } from '../settings-store.service';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';

/**
 * `Settings > Version Control > Default clone directory` (Prompt 034): text field plus folder
 * button. The folder dialog is the clone folder dialog, so the picked folder is also released
 * for cloning in this session.
 */
@Component({
  selector: 'dc-settings-clone-directory',
  imports: [DcIconComponent],
  template: `
    <div
      class="dc-row-inline"
      [class.dc-search-hit]="matches('clone directory folder repository default')"
    >
      <label class="dc-label" for="dc-vcs-clone-directory">{{
        i18n.t('settings.vcs.cloneDirectory')
      }}</label>
      <input
        id="dc-vcs-clone-directory"
        type="text"
        class="dc-input dc-input-grow"
        spellcheck="false"
        data-testid="settings-clone-directory"
        [placeholder]="i18n.t('settings.vcs.cloneDirectoryPlaceholder')"
        [value]="store.draft().versionControl.defaultCloneDirectory"
        (input)="setDirectory(valueOf($event))"
      />
      <button
        type="button"
        class="dc-btn-subtle dc-btn-compact"
        data-testid="settings-clone-directory-pick"
        [attr.aria-label]="i18n.t('settings.vcs.cloneDirectoryPick')"
        [title]="i18n.t('settings.vcs.cloneDirectoryPick')"
        (click)="pick()"
      >
        <dc-icon name="folder-open" [size]="13" />
      </button>
    </div>
    <div
      class="dc-row-inline"
      [class.dc-search-hit]="matches('clone protocol https ssh default repository')"
    >
      <label class="dc-label" for="dc-vcs-clone-protocol">{{
        i18n.t('settings.vcs.cloneProtocol')
      }}</label>
      <select
        id="dc-vcs-clone-protocol"
        class="dc-select"
        data-testid="settings-clone-protocol"
        [attr.aria-label]="i18n.t('settings.vcs.cloneProtocolAria')"
        [value]="store.draft().versionControl.defaultCloneProtocol"
        (change)="setProtocol(valueOf($event))"
      >
        <option value="https">{{ i18n.t('clone.hosting.protocolHttps') }}</option>
        <option value="ssh">{{ i18n.t('clone.hosting.protocolSsh') }}</option>
      </select>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsCloneDirectoryComponent {
  readonly i18n = inject(I18nService);
  readonly store = inject(SettingsStoreService);
  private readonly git = inject(GIT_BACKEND_API, { optional: true });
  readonly searchQuery = input('');

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  valueOf(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  setDirectory(value: string): void {
    this.store.patchVersionControl({ defaultCloneDirectory: value });
  }

  setProtocol(value: string): void {
    this.store.patchVersionControl({
      defaultCloneProtocol: value === 'ssh' ? 'ssh' : 'https',
    });
  }

  async pick(): Promise<void> {
    if (!this.git) {
      return;
    }
    const current = this.store.draft().versionControl.defaultCloneDirectory;
    const start = current || (await this.git.defaultCloneDirectory().catch(() => ''));
    const picked = await this.git.pickCloneDirectory(start || null);
    if (picked) {
      this.setDirectory(picked);
    }
  }
}
