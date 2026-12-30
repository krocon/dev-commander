import { Component, computed, inject, input } from '@angular/core';
import { ThemeService } from '@dev-commander/ui-kit';
import {
  VCS_FILE_STATUS_COLORS,
  VcsFileStatusColorDescriptor,
  VcsFileStatusColorKey,
} from '../settings.models';
import { SettingsStoreService } from '../settings-store.service';
import { SettingsCloneDirectoryComponent } from './settings-clone-directory.component';
import { SettingsUpdateProjectComponent } from './settings-update-project.component';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';

export { SettingsLanguagesPageComponent } from './settings-languages-page.component';
export { SettingsToolsPageComponent } from './settings-tools-page.component';

@Component({
  selector: 'dc-settings-vcs-page',
  imports: [SettingsCloneDirectoryComponent, SettingsUpdateProjectComponent],
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Git &amp; Diff</h2>
        <div class="dc-row-inline" [class.dc-search-hit]="matches('diff side by side unified')">
          <label class="dc-label" for="dc-vcs-diff-mode">Default diff layout:</label>
          <select
            id="dc-vcs-diff-mode"
            class="dc-select dc-select-sm"
            [value]="draft().versionControl.defaultDiffMode"
            (change)="onDiffModeChange($event)"
          >
            <option
              value="sideBySide"
              [selected]="draft().versionControl.defaultDiffMode === 'sideBySide'"
            >
              Side-by-side
            </option>
            <option
              value="unified"
              [selected]="draft().versionControl.defaultDiffMode === 'unified'"
            >
              Unified
            </option>
          </select>
        </div>
        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('inline blame author')">
          <input
            id="dc-vcs-show-inline-blame"
            type="checkbox"
            [checked]="draft().versionControl.showInlineBlame"
            (change)="onBool('showInlineBlame', $event)"
          />
          <span>Show inline Git blame info in editor (author, age, commit message)</span>
        </label>
        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('gpg sign commits')">
          <input
            type="checkbox"
            [checked]="draft().versionControl.signCommits"
            (change)="onBool('signCommits', $event)"
          />
          <span>Sign Git commits with GPG / SSH key</span>
        </label>
        <dc-settings-update-project [searchQuery]="searchQuery()" />
        <dc-settings-clone-directory [searchQuery]="searchQuery()" />
      </div>

      <div
        class="dc-section"
        [class.dc-search-hit]="
          matches(
            'file status colors modified added unversioned untracked ignored conflict blue green red'
          )
        "
      >
        <div class="dc-vcs-header-row">
          <h2 class="dc-section-title">File Status Colors</h2>
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="!hasCustomFileColors()"
            (click)="store.resetVcsFileStatusColors()"
          >
            Reset All Colors
          </button>
        </div>
        <label class="dc-checkbox-label">
          <input
            id="dc-vcs-enable-file-colors"
            type="checkbox"
            [checked]="draft().versionControl.enableFileStatusColors"
            (change)="onBool('enableFileStatusColors', $event)"
          />
          <span>Show Git file status colors in Project Tree and Editor Tabs</span>
        </label>
        <p class="dc-help">
          Color-codes file names in the Project Explorer and Editor Tabs by Git status (Blue:
          Modified, Green: Added/Staged, Red: Unversioned/Conflicted, Grey-Brown: Ignored).
        </p>

        <div class="dc-vcs-color-list">
          @for (item of statusColors; track item.key) {
            <div class="dc-vcs-color-row">
              <div class="dc-vcs-color-meta">
                <label class="dc-vcs-color-label" [for]="'dc-vcs-color-' + item.key">
                  {{ item.label }}
                </label>
                <span class="dc-vcs-color-desc">{{ item.description }}</span>
              </div>
              <span
                class="dc-vcs-sample"
                [style.color]="
                  draft().versionControl.enableFileStatusColors
                    ? resolvedColor(item)
                    : 'var(--dc-text)'
                "
              >
                {{ item.sampleFile }}
              </span>
              <input
                [id]="'dc-vcs-color-' + item.key"
                type="color"
                class="dc-color-input"
                [attr.aria-label]="item.label + ' file status color'"
                [disabled]="!draft().versionControl.enableFileStatusColors"
                [value]="resolvedColor(item)"
                (input)="onColorPick(item.key, $event)"
              />
              <button
                type="button"
                class="dc-btn-subtle dc-btn-compact"
                [disabled]="!draft().versionControl.fileStatusColors[item.key]"
                (click)="store.setVcsFileStatusColor(item.key, null)"
              >
                Reset
              </button>
            </div>
          }
        </div>
      </div>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-vcs-header-row {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
      }

      .dc-vcs-color-list {
        display: flex;
        flex-direction: column;
        gap: 6px;
        margin-top: 4px;
      }

      .dc-vcs-color-row {
        display: grid;
        grid-template-columns: minmax(0, 1fr) minmax(100px, auto) auto auto;
        align-items: center;
        gap: 10px;
        padding: 6px 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface-alt);
      }

      .dc-vcs-color-meta {
        display: flex;
        flex-direction: column;
        gap: 1px;
        min-width: 0;
      }

      .dc-vcs-color-label {
        font-size: 12px;
        font-weight: 600;
        color: var(--dc-text);
      }

      .dc-vcs-color-desc {
        font-size: 11px;
        color: var(--dc-text-muted);
      }

      .dc-vcs-sample {
        font-family: var(--dc-font-mono);
        font-size: 12px;
        font-weight: 500;
        padding: 2px 8px;
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-surface);
        border: 1px solid var(--dc-border-subtle);
        white-space: nowrap;
      }
    `,
  ],
})
export class SettingsVcsPageComponent {
  private readonly themeService = inject(ThemeService);
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;
  readonly statusColors = VCS_FILE_STATUS_COLORS;

  readonly hasCustomFileColors = computed(
    () => Object.keys(this.draft().versionControl.fileStatusColors).length > 0,
  );

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  resolvedColor(item: VcsFileStatusColorDescriptor): string {
    const custom = this.draft().versionControl.fileStatusColors[item.key];
    if (custom) {
      return custom;
    }
    return this.themeService.activeIdeTheme().mode === 'dark'
      ? item.defaultDark
      : item.defaultLight;
  }

  onDiffModeChange(event: Event): void {
    this.store.patchVersionControl({
      defaultDiffMode: (event.target as HTMLSelectElement).value as 'sideBySide' | 'unified',
    });
  }

  onBool(key: 'signCommits' | 'showInlineBlame' | 'enableFileStatusColors', event: Event): void {
    this.store.patchVersionControl({ [key]: (event.target as HTMLInputElement).checked });
  }

  onColorPick(key: VcsFileStatusColorKey, event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.store.setVcsFileStatusColor(key, value);
  }
}

@Component({
  selector: 'dc-settings-directories-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Workspace Directories</h2>
        <div
          class="dc-field-stack"
          [class.dc-search-hit]="matches('excluded directories node_modules')"
        >
          <label class="dc-label" for="dc-dir-excluded">
            Excluded folders (semicolon-separated):
          </label>
          <input
            id="dc-dir-excluded"
            type="text"
            class="dc-input"
            [value]="draft().directories.excludedPatterns"
            (input)="onExcludedInput($event)"
          />
        </div>
        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('hide ignored files')">
          <input
            type="checkbox"
            [checked]="draft().directories.hideIgnoredFiles"
            (change)="onHideIgnoredChange($event)"
          />
          <span>Hide Git-ignored files in Project Explorer</span>
        </label>
        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('scroll to source always select opened file tab')"
        >
          <input
            id="dc-dir-select-opened-file"
            type="checkbox"
            [checked]="draft().directories.selectOpenedFile"
            (change)="onSelectOpenedFileChange($event)"
          />
          <span>Scroll to source: always select the opened file in Project Explorer</span>
        </label>
      </div>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsDirectoriesPageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onExcludedInput(event: Event): void {
    this.store.patchDirectories({
      excludedPatterns: (event.target as HTMLInputElement).value,
    });
  }

  onSelectOpenedFileChange(event: Event): void {
    this.store.patchDirectories({
      selectOpenedFile: (event.target as HTMLInputElement).checked,
    });
  }

  onHideIgnoredChange(event: Event): void {
    this.store.patchDirectories({
      hideIgnoredFiles: (event.target as HTMLInputElement).checked,
    });
  }
}

@Component({
  selector: 'dc-settings-build-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Build &amp; Run</h2>
        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('auto save before run')">
          <input
            type="checkbox"
            [checked]="draft().buildDeployment.autoSaveBeforeRun"
            (change)="onBool('autoSaveBeforeRun', $event)"
          />
          <span>Save all modified files before running scripts</span>
        </label>
        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('open run tool window start')"
        >
          <input
            type="checkbox"
            [checked]="draft().buildDeployment.openRunToolWindowOnStart"
            (change)="onBool('openRunToolWindowOnStart', $event)"
          />
          <span>Focus Terminal tool window when starting a script</span>
        </label>
      </div>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsBuildPageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onBool(key: 'autoSaveBeforeRun' | 'openRunToolWindowOnStart', event: Event): void {
    this.store.patchBuildDeployment({ [key]: (event.target as HTMLInputElement).checked });
  }
}
