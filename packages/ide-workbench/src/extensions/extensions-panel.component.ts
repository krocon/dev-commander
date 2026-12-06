import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DcIconComponent, DcIconName, ICON_REGISTRY } from '@dev-commander/ui-kit';
import {
  ExtensionDetailTab,
  ExtensionFilterTab,
  ExtensionSource,
  InstalledExtension,
  MigrationImportReport,
  MigrationPasteKind,
  ThemeContribution,
} from './extensions.models';
import {
  ExtensionsService,
  SAMPLE_MIGRATION_INPUTS,
  countManifestContributions,
  getPermissionDescriptor,
} from './extensions.service';

interface TokenSwatchEntry {
  readonly token: string;
  readonly value: string;
}

const FILTER_TABS: readonly { readonly id: ExtensionFilterTab; readonly label: string }[] = [
  { id: 'all', label: 'All' },
  { id: 'installed', label: 'Installed' },
  { id: 'builtIn', label: 'Built-in' },
  { id: 'disabled', label: 'Disabled' },
];

const DETAIL_TABS: readonly { readonly id: ExtensionDetailTab; readonly label: string }[] = [
  { id: 'overview', label: 'Overview' },
  { id: 'contributions', label: 'Contributions' },
  { id: 'permissions', label: 'Permissions' },
];

const PASTE_KINDS: readonly { readonly kind: MigrationPasteKind; readonly label: string }[] = [
  { kind: 'vscodeTheme', label: 'VS Code Theme JSON' },
  { kind: 'vscodeSnippets', label: 'VS Code Snippets JSON' },
  { kind: 'vscodeKeybindings', label: 'VS Code Keybindings JSON' },
  { kind: 'webstormLiveTemplates', label: 'WebStorm Live Templates XML' },
];

function resolveExtensionIcon(iconName?: string | null): DcIconName {
  if (iconName && Object.prototype.hasOwnProperty.call(ICON_REGISTRY, iconName)) {
    return iconName as DcIconName;
  }
  return 'puzzle';
}

@Component({
  selector: 'dc-extensions-panel',
  imports: [DcIconComponent],
  host: {
    class: 'dc-extensions-panel-host',
  },
  template: `
    <section class="dc-ext-panel" aria-label="Extensions and Plugins Manager">
      <header class="dc-ext-header">
        <div class="dc-ext-title-group">
          <span class="dc-ext-title">
            <dc-icon name="puzzle" [size]="15" tone="accent" />
            <span>Extensions &amp; Plugins</span>
          </span>
          <span class="dc-count-pill">
            {{ extService.totalActiveContributions() }} active contributions
          </span>
        </div>

        <div class="dc-ext-toolbar" role="toolbar" aria-label="Extensions actions">
          <label class="dc-sr-only" for="dc-ext-profile">Active IDE profile</label>
          <span class="dc-muted-label">Profile</span>
          <select
            id="dc-ext-profile"
            class="dc-select"
            [value]="extService.activeProfileId()"
            (change)="onProfileChange($event)"
          >
            @for (profile of extService.availableProfiles(); track profile) {
              <option [value]="profile">{{ profile }}</option>
            }
          </select>

          <button
            type="button"
            class="dc-btn"
            [class.active]="installDrawerOpen()"
            [attr.aria-expanded]="installDrawerOpen()"
            aria-controls="dc-ext-install-drawer"
            (click)="toggleInstallDrawer()"
          >
            <dc-icon name="folder-open" [size]="13" />
            <span>Install from Folder</span>
          </button>

          <button
            type="button"
            class="dc-btn-primary"
            [class.active]="migrationDrawerOpen()"
            [attr.aria-expanded]="migrationDrawerOpen()"
            aria-controls="dc-ext-migration-drawer"
            (click)="toggleMigrationDrawer()"
          >
            <dc-icon name="wand" [size]="13" />
            <span>Import from VS Code / WebStorm</span>
          </button>

          <button
            type="button"
            class="dc-icon-btn"
            title="Reload extensions"
            aria-label="Reload extensions"
            [disabled]="extService.loading()"
            (click)="extService.reload()"
          >
            <dc-icon name="refresh" [size]="14" [spin]="extService.loading()" />
          </button>
        </div>
      </header>

      @if (extService.errorMessage(); as err) {
        <div class="dc-error-banner" role="alert">{{ err }}</div>
      }

      @if (extService.statusMessage(); as status) {
        <div class="dc-status-banner" role="status">
          <dc-icon name="check-circle" [size]="13" tone="success" />
          <span>{{ status }}</span>
        </div>
      }

      @if (installDrawerOpen()) {
        <section
          id="dc-ext-install-drawer"
          class="dc-drawer"
          aria-label="Install local extension from folder"
        >
          <div class="dc-drawer-head">
            <span class="dc-drawer-title">
              <dc-icon name="folder-open" [size]="14" tone="accent" />
              <span>Install Extension from Local Folder (dc-extension.json)</span>
            </span>
            <button
              type="button"
              class="dc-icon-btn"
              aria-label="Close local folder installer"
              (click)="closeInstallDrawer()"
            >
              <dc-icon name="close" [size]="13" />
            </button>
          </div>

          <div class="dc-inline-row">
            <label class="dc-sr-only" for="dc-local-ext-path">Local extension folder path</label>
            <input
              id="dc-local-ext-path"
              type="text"
              class="dc-input dc-grow"
              placeholder="/path/to/my-team-extension"
              [value]="localFolderPath()"
              (input)="onLocalFolderInput($event)"
            />
            <button type="button" class="dc-btn" (click)="previewLocalFolder()">
              Preview Manifest
            </button>
          </div>

          @if (extService.localInstallPreview(); as preview) {
            <div class="dc-preview-card">
              <div class="dc-preview-head">
                <strong>{{ preview.manifest.name }}</strong>
                <code class="dc-code-pill"
                  >{{ preview.manifest.id }}@{{ preview.manifest.version }}</code
                >
                <span class="dc-badge" [attr.data-tone]="preview.valid ? 'success' : 'danger'">
                  {{ preview.valid ? 'Valid Manifest' : 'Validation Failed' }}
                </span>
              </div>
              <p class="dc-muted-copy">{{ preview.manifest.description }}</p>

              @if (preview.issues.length > 0) {
                <div class="dc-issues-list">
                  @for (issue of preview.issues; track $index) {
                    <div class="dc-issue-row" [attr.data-severity]="issue.severity">
                      <dc-icon
                        [name]="issue.severity === 'error' ? 'error' : 'warning'"
                        [size]="13"
                        [tone]="issue.severity === 'error' ? 'danger' : 'warning'"
                      />
                      <span>{{ issue.message }}</span>
                    </div>
                  }
                </div>
              }

              <div class="dc-drawer-actions">
                <button
                  type="button"
                  class="dc-btn-primary"
                  [disabled]="!preview.valid"
                  (click)="confirmLocalInstall()"
                >
                  <dc-icon name="download" [size]="13" />
                  <span>Install Extension</span>
                </button>
                <button
                  type="button"
                  class="dc-btn"
                  (click)="extService.clearLocalInstallPreview()"
                >
                  Cancel
                </button>
              </div>
            </div>
          }
        </section>
      }

      @if (migrationDrawerOpen()) {
        <section
          id="dc-ext-migration-drawer"
          class="dc-drawer dc-migration-drawer"
          aria-label="Import from VS Code or WebStorm"
        >
          <div class="dc-drawer-head">
            <span class="dc-drawer-title">
              <dc-icon name="wand" [size]="14" tone="accent" />
              <span>Import from VS Code / WebStorm</span>
            </span>
            <div class="dc-mode-pills" role="group" aria-label="Migration input mode">
              <button
                type="button"
                class="dc-chip-btn"
                [class.active]="migrationMode() === 'paste'"
                (click)="migrationMode.set('paste')"
              >
                Paste JSON / XML
              </button>
              <button
                type="button"
                class="dc-chip-btn"
                [class.active]="migrationMode() === 'folder'"
                (click)="migrationMode.set('folder')"
              >
                Pick Folder
              </button>
              <button
                type="button"
                class="dc-icon-btn"
                aria-label="Close migration drawer"
                (click)="closeMigrationDrawer()"
              >
                <dc-icon name="close" [size]="13" />
              </button>
            </div>
          </div>

          @if (migrationMode() === 'paste') {
            <div class="dc-inline-row">
              <label class="dc-sr-only" for="dc-migration-paste-kind">Configuration format</label>
              <select
                id="dc-migration-paste-kind"
                class="dc-select"
                [value]="pasteKind()"
                (change)="onPasteKindChange($event)"
              >
                @for (item of pasteKinds; track item.kind) {
                  <option [value]="item.kind">{{ item.label }}</option>
                }
              </select>

              <button type="button" class="dc-btn" (click)="loadMigrationSample()">
                Load Sample
              </button>
              <button
                type="button"
                class="dc-btn-primary"
                [disabled]="!pasteContent().trim()"
                (click)="previewPastedMigration()"
              >
                Preview Conversion
              </button>
            </div>

            <label class="dc-sr-only" for="dc-migration-paste-text">
              Pasted VS Code or WebStorm configuration
            </label>
            <textarea
              id="dc-migration-paste-text"
              rows="5"
              class="dc-code-textarea"
              spellcheck="false"
              placeholder="Paste VS Code theme JSON, .code-snippets JSON, keybindings.json, or WebStorm Live Templates XML..."
              [value]="pasteContent()"
              (input)="onPasteContentInput($event)"
            ></textarea>
          } @else {
            <div class="dc-inline-row">
              <label class="dc-sr-only" for="dc-migration-folder-path">
                Source IDE configuration directory
              </label>
              <input
                id="dc-migration-folder-path"
                type="text"
                class="dc-input dc-grow"
                placeholder="/Users/dev/.vscode or /Users/dev/Library/Application Support/JetBrains/WebStorm"
                [value]="migrationFolderPath()"
                (input)="onMigrationFolderInput($event)"
              />
              <button type="button" class="dc-btn" (click)="scanMigrationFolder()">
                Scan Folder
              </button>
            </div>

            @if (extService.migrationPreviewItems().length > 0) {
              <div class="dc-checklist">
                @for (item of extService.migrationPreviewItems(); track item.id) {
                  <label class="dc-check-item">
                    <input
                      type="checkbox"
                      [checked]="item.selected"
                      (change)="extService.toggleMigrationPreviewItem(item.id)"
                    />
                    <span class="dc-check-label">{{ item.label }}</span>
                    <span class="dc-code-pill">{{ item.itemCount }} item(s)</span>
                  </label>
                }
              </div>
              <div class="dc-drawer-actions">
                <button type="button" class="dc-btn-primary" (click)="runFolderMigrationPreview()">
                  Preview Selected Items
                </button>
              </div>
            }
          }

          @if (extService.migrationReport(); as report) {
            <div class="dc-preview-card">
              <div class="dc-preview-head">
                <strong>Import Preview</strong>
                <span class="dc-code-pill">{{ report.themes.length }} theme(s)</span>
                <span class="dc-code-pill">{{ report.snippets.length }} snippet(s)</span>
                <span class="dc-code-pill">{{ report.keybindings.length }} keybinding(s)</span>
                @if (report.launchConfigs.length > 0 || report.taskConfigs.length > 0) {
                  <span class="dc-code-pill">
                    {{ report.launchConfigs.length }} launch / {{ report.taskConfigs.length }} task
                  </span>
                }
              </div>

              @for (theme of report.themes; track theme.id) {
                <div class="dc-sub-preview">
                  <div class="dc-sub-preview-head">
                    <dc-icon name="palette" [size]="13" tone="accent" />
                    <strong>{{ theme.name }}</strong>
                    <span class="dc-badge">{{ theme.mode }}</span>
                    <span class="dc-muted-label">
                      {{ tokenEntries(theme.allTokens).length }} CSS tokens mapped
                    </span>
                  </div>
                  <div class="dc-swatch-grid">
                    @for (entry of tokenEntries(theme.allTokens); track entry.token) {
                      <span class="dc-swatch-chip" [title]="entry.token + ': ' + entry.value">
                        <span class="dc-swatch-dot" [style.background-color]="entry.value"></span>
                        <code>{{ entry.token }}</code>
                      </span>
                    }
                  </div>
                  @if (theme.contrastChecks.length > 0) {
                    <div class="dc-contrast-strip">
                      @for (check of theme.contrastChecks; track check.pairLabel) {
                        <span
                          class="dc-badge"
                          [attr.data-tone]="check.passesWcagAa ? 'success' : 'warning'"
                        >
                          {{ check.pairLabel }}: {{ check.ratio }}:1
                          {{ check.passesWcagAa ? 'AA' : 'Low' }}
                        </span>
                      }
                    </div>
                  }
                </div>
              }

              @if (report.snippets.length > 0) {
                <div class="dc-sub-preview">
                  <div class="dc-sub-preview-head">
                    <dc-icon name="braces" [size]="13" tone="function" />
                    <strong>Snippets &amp; Live Templates ({{ report.snippets.length }})</strong>
                  </div>
                  @for (snip of report.snippets; track snip.id) {
                    <div class="dc-snippet-row">
                      <code class="dc-code-pill">{{ snip.prefix }}</code>
                      <span class="dc-badge">{{ snip.language }}</span>
                      <span class="dc-muted-copy">{{ snip.description }}</span>
                    </div>
                  }
                </div>
              }

              @if (report.keybindings.length > 0) {
                <div class="dc-sub-preview">
                  <div class="dc-sub-preview-head">
                    <dc-icon name="keyboard" [size]="13" tone="keyword" />
                    <strong>Keybindings ({{ report.keybindings.length }})</strong>
                    @if (report.keybindingConflicts.length > 0) {
                      <span class="dc-badge" data-tone="warning">
                        {{ report.keybindingConflicts.length }} conflict(s)
                      </span>
                    }
                  </div>
                  @for (kb of report.keybindings; track $index) {
                    <div class="dc-snippet-row">
                      <code class="dc-code-pill">{{ kb.shortcut }}</code>
                      <span>{{ kb.actionId }}</span>
                      <span class="dc-muted-label">({{ kb.sourceCommand }})</span>
                    </div>
                  }
                </div>
              }

              @if (report.warnings.length > 0) {
                <div class="dc-issues-list">
                  @for (warn of report.warnings; track $index) {
                    <div class="dc-issue-row" data-severity="warning">
                      <dc-icon name="warning" [size]="13" tone="warning" />
                      <span>{{ warn }}</span>
                    </div>
                  }
                </div>
              }

              <div class="dc-drawer-actions">
                <button type="button" class="dc-btn-primary" (click)="applyMigration()">
                  <dc-icon name="check" [size]="13" />
                  <span>Apply Imported Items</span>
                </button>
                <button type="button" class="dc-btn" (click)="extService.clearMigrationState()">
                  Reset Preview
                </button>
              </div>
            </div>
          }
        </section>
      }

      <div class="dc-ext-split">
        <aside class="dc-ext-sidebar" aria-label="Installed extensions list">
          <div class="dc-search-box">
            <dc-icon name="search" [size]="13" tone="muted" />
            <label class="dc-sr-only" for="dc-ext-search">Search extensions</label>
            <input
              id="dc-ext-search"
              type="text"
              class="dc-search-input"
              placeholder="Search extensions, themes, LSPs..."
              [value]="extService.searchQuery()"
              (input)="onSearchInput($event)"
            />
            @if (extService.searchQuery()) {
              <button
                type="button"
                class="dc-icon-btn"
                aria-label="Clear search"
                (click)="extService.setSearchQuery('')"
              >
                <dc-icon name="close" [size]="12" />
              </button>
            }
          </div>

          <div class="dc-filter-tabs" role="tablist" aria-label="Extension category filters">
            @for (tab of filterTabs; track tab.id) {
              <button
                type="button"
                role="tab"
                class="dc-filter-tab"
                [class.active]="extService.activeFilter() === tab.id"
                [attr.aria-selected]="extService.activeFilter() === tab.id"
                (click)="extService.setFilter(tab.id)"
              >
                <span>{{ tab.label }}</span>
                <span class="dc-tab-count">{{ extService.filterCounts()[tab.id] }}</span>
              </button>
            }
          </div>

          <div class="dc-ext-list" role="list" aria-label="Extensions">
            @if (extService.filteredExtensions().length === 0) {
              <div class="dc-empty-state">No extensions match the current filter.</div>
            } @else {
              @for (ext of extService.filteredExtensions(); track ext.manifest.id) {
                <div
                  class="dc-ext-row"
                  role="listitem"
                  [class.selected]="
                    extService.selectedExtension()?.manifest?.id === ext.manifest.id
                  "
                  [class.disabled-ext]="!ext.enabled"
                >
                  <button
                    type="button"
                    class="dc-ext-select-btn"
                    [attr.aria-current]="
                      extService.selectedExtension()?.manifest?.id === ext.manifest.id
                        ? 'true'
                        : null
                    "
                    (click)="extService.selectExtension(ext.manifest.id)"
                  >
                    <span class="dc-ext-icon-box">
                      <dc-icon
                        [name]="extensionIcon(ext.manifest.icon)"
                        [size]="16"
                        [tone]="ext.enabled ? 'accent' : 'muted'"
                      />
                    </span>

                    <span class="dc-ext-row-meta">
                      <span class="dc-ext-row-top">
                        <span class="dc-ext-name">{{ ext.manifest.name }}</span>
                        <span class="dc-ext-version">v{{ ext.manifest.version }}</span>
                      </span>
                      <span class="dc-ext-row-sub">
                        <span>{{ ext.manifest.publisher }}</span>
                        <span class="dc-source-tag">{{ sourceLabel(ext.source) }}</span>
                      </span>
                    </span>
                  </button>

                  <button
                    type="button"
                    role="switch"
                    class="dc-toggle-btn"
                    [class.on]="ext.enabled"
                    [attr.aria-checked]="ext.enabled"
                    [attr.aria-label]="(ext.enabled ? 'Disable ' : 'Enable ') + ext.manifest.name"
                    (click)="onToggleExtension(ext.manifest.id)"
                  >
                    <span class="dc-toggle-knob"></span>
                  </button>
                </div>
              }
            }
          </div>
        </aside>

        <main class="dc-ext-detail" aria-label="Selected extension details">
          @if (extService.selectedExtension(); as ext) {
            <header class="dc-detail-header">
              <div class="dc-detail-identity">
                <span class="dc-detail-icon">
                  <dc-icon
                    [name]="extensionIcon(ext.manifest.icon)"
                    [size]="22"
                    [tone]="ext.enabled ? 'accent' : 'muted'"
                  />
                </span>
                <div class="dc-detail-titles">
                  <div class="dc-detail-title-row">
                    <h2 class="dc-detail-name">{{ ext.manifest.name }}</h2>
                    <span class="dc-code-pill">v{{ ext.manifest.version }}</span>
                    <span class="dc-badge">{{ sourceLabel(ext.source) }}</span>
                    @if (!ext.enabled) {
                      <span class="dc-badge" data-tone="warning">Disabled</span>
                    }
                  </div>
                  <div class="dc-detail-sub">
                    <code>{{ ext.manifest.id }}</code>
                    <span>by {{ ext.manifest.publisher }}</span>
                    <span>{{ ext.manifest.license }}</span>
                    <span>Engine {{ ext.manifest.engines.devCommander }}</span>
                  </div>
                </div>
              </div>

              <div class="dc-detail-actions">
                <button
                  type="button"
                  class="dc-btn-primary"
                  (click)="onToggleExtension(ext.manifest.id)"
                >
                  {{ ext.enabled ? 'Disable' : 'Enable' }}
                </button>
                @if (ext.source !== 'builtIn') {
                  <button
                    type="button"
                    class="dc-btn dc-btn-danger"
                    (click)="extService.uninstallExtension(ext.manifest.id)"
                  >
                    <dc-icon name="trash" [size]="13" />
                    <span>Uninstall</span>
                  </button>
                }
              </div>
            </header>

            <div class="dc-detail-tabs" role="tablist" aria-label="Extension detail tabs">
              @for (tab of detailTabs; track tab.id) {
                <button
                  type="button"
                  role="tab"
                  class="dc-tab-btn"
                  [id]="'dc-ext-tab-' + tab.id"
                  [class.active]="extService.activeDetailTab() === tab.id"
                  [attr.aria-selected]="extService.activeDetailTab() === tab.id"
                  [attr.aria-controls]="'dc-ext-tabpanel-' + tab.id"
                  (click)="extService.setDetailTab(tab.id)"
                >
                  <span>{{ tab.label }}</span>
                  @if (detailTabCount(ext, tab.id); as count) {
                    <span class="dc-tab-count">{{ count }}</span>
                  }
                </button>
              }
            </div>

            <div
              class="dc-detail-body"
              role="tabpanel"
              [id]="'dc-ext-tabpanel-' + extService.activeDetailTab()"
              [attr.aria-labelledby]="'dc-ext-tab-' + extService.activeDetailTab()"
            >
              @switch (extService.activeDetailTab()) {
                @case ('overview') {
                  <p class="dc-overview-desc">{{ ext.manifest.description }}</p>

                  @if (ext.manifest.categories.length > 0) {
                    <div class="dc-tag-row">
                      @for (cat of ext.manifest.categories; track cat) {
                        <span class="dc-badge">{{ cat }}</span>
                      }
                    </div>
                  }

                  @if (ext.installDir) {
                    <div class="dc-meta-line">
                      <span class="dc-muted-label">Location:</span>
                      <code>{{ ext.installDir }}</code>
                    </div>
                  }

                  @if (ext.issues.length > 0) {
                    <div class="dc-issues-list">
                      @for (issue of ext.issues; track $index) {
                        <div class="dc-issue-row" [attr.data-severity]="issue.severity">
                          <dc-icon
                            [name]="issue.severity === 'error' ? 'error' : 'warning'"
                            [size]="13"
                            [tone]="issue.severity === 'error' ? 'danger' : 'warning'"
                          />
                          <span>{{ issue.message }}</span>
                        </div>
                      }
                    </div>
                  }

                  @if (ext.readmeMarkdown) {
                    <div class="dc-readme-box">
                      <div class="dc-section-heading">README</div>
                      <pre class="dc-readme-pre">{{ ext.readmeMarkdown }}</pre>
                    </div>
                  }
                }

                @case ('contributions') {
                  @if (contributionCount(ext) === 0) {
                    <div class="dc-empty-state">
                      This extension declares no static contribution points.
                    </div>
                  } @else {
                    <div class="dc-contrib-stack">
                      @if (ext.manifest.contributes.themes.length > 0) {
                        <section class="dc-contrib-card">
                          <h3 class="dc-section-heading">
                            <dc-icon name="palette" [size]="13" tone="accent" />
                            <span>Themes ({{ ext.manifest.contributes.themes.length }})</span>
                          </h3>
                          @for (theme of ext.manifest.contributes.themes; track theme.id) {
                            <div class="dc-contrib-item">
                              <div class="dc-sub-preview-head">
                                <strong>{{ theme.label }}</strong>
                                <span class="dc-badge">{{ theme.mode }}</span>
                                <code class="dc-code-pill">{{ theme.id }}</code>
                              </div>
                              <div class="dc-swatch-grid">
                                @for (sw of themePreviewSwatches(theme); track sw.token) {
                                  <span class="dc-swatch-chip" [title]="sw.token + ': ' + sw.value">
                                    <span
                                      class="dc-swatch-dot"
                                      [style.background-color]="sw.value"
                                    ></span>
                                    <code>{{ sw.token }}</code>
                                  </span>
                                }
                              </div>
                            </div>
                          }
                        </section>
                      }

                      @if (ext.manifest.contributes.languages.length > 0) {
                        <section class="dc-contrib-card">
                          <h3 class="dc-section-heading">
                            <dc-icon name="file-code" [size]="13" tone="type" />
                            <span>Languages ({{ ext.manifest.contributes.languages.length }})</span>
                          </h3>
                          @for (lang of ext.manifest.contributes.languages; track lang.id) {
                            <div class="dc-contrib-item">
                              <div class="dc-sub-preview-head">
                                <strong>{{ lang.id }}</strong>
                                <span class="dc-code-pill">{{ lang.extensions.join(', ') }}</span>
                                @if (lang.grammarFormat) {
                                  <span class="dc-badge">{{ lang.grammarFormat }}</span>
                                }
                              </div>
                              <span class="dc-muted-copy">
                                Aliases: {{ lang.aliases.join(', ') || '-' }}
                                @if (lang.lineComment) {
                                  | Comment: {{ lang.lineComment }}
                                }
                              </span>
                            </div>
                          }
                        </section>
                      }

                      @if (
                        ext.manifest.contributes.snippets.length > 0 ||
                        ext.manifest.contributes.liveTemplates.length > 0
                      ) {
                        <section class="dc-contrib-card">
                          <h3 class="dc-section-heading">
                            <dc-icon name="braces" [size]="13" tone="function" />
                            <span>
                              Snippets &amp; Live Templates ({{
                                ext.manifest.contributes.snippets.length +
                                  ext.manifest.contributes.liveTemplates.length
                              }})
                            </span>
                          </h3>
                          @for (snip of allSnippets(ext); track snip.id) {
                            <div class="dc-contrib-item">
                              <div class="dc-sub-preview-head">
                                <code class="dc-code-pill">{{ snip.prefix }}</code>
                                <span class="dc-badge">{{ snip.language }}</span>
                                <span class="dc-muted-copy">{{ snip.description }}</span>
                              </div>
                              <pre class="dc-snippet-code">{{
                                snip.body.join(
                                  '
'
                                )
                              }}</pre>
                            </div>
                          }
                        </section>
                      }

                      @if (ext.manifest.contributes.languageServers.length > 0) {
                        <section class="dc-contrib-card">
                          <h3 class="dc-section-heading">
                            <dc-icon name="code" [size]="13" tone="keyword" />
                            <span>
                              Language Servers / LSP ({{
                                ext.manifest.contributes.languageServers.length
                              }})
                            </span>
                          </h3>
                          @for (lsp of ext.manifest.contributes.languageServers; track lsp.id) {
                            <div class="dc-contrib-item">
                              <div class="dc-sub-preview-head">
                                <strong>{{ lsp.name }}</strong>
                                <span class="dc-badge">{{ lsp.languages.join(', ') }}</span>
                              </div>
                              <code class="dc-code-pill">
                                {{ lsp.command }} {{ lsp.args.join(' ') }}
                              </code>
                            </div>
                          }
                        </section>
                      }

                      @if (ext.manifest.contributes.mcpServers.length > 0) {
                        <section class="dc-contrib-card">
                          <h3 class="dc-section-heading">
                            <dc-icon name="server" [size]="13" tone="success" />
                            <span
                              >MCP Servers ({{ ext.manifest.contributes.mcpServers.length }})</span
                            >
                          </h3>
                          @for (mcp of ext.manifest.contributes.mcpServers; track mcp.id) {
                            <div class="dc-contrib-item">
                              <div class="dc-sub-preview-head">
                                <strong>{{ mcp.name }}</strong>
                                @if (mcp.exposeIdeContextOptIn) {
                                  <span class="dc-badge" data-tone="warning"
                                    >IDE Context Opt-In</span
                                  >
                                }
                              </div>
                              <code class="dc-code-pill">
                                {{ mcp.command }} {{ mcp.args.join(' ') }}
                              </code>
                              @if (mcp.description) {
                                <span class="dc-muted-copy">{{ mcp.description }}</span>
                              }
                            </div>
                          }
                        </section>
                      }

                      @if (ext.manifest.contributes.keymaps.length > 0) {
                        <section class="dc-contrib-card">
                          <h3 class="dc-section-heading">
                            <dc-icon name="keyboard" [size]="13" tone="accent" />
                            <span>Keymaps ({{ ext.manifest.contributes.keymaps.length }})</span>
                          </h3>
                          @for (km of ext.manifest.contributes.keymaps; track km.id) {
                            <div class="dc-contrib-item">
                              <strong>{{ km.label }}</strong>
                              @for (b of km.bindings; track $index) {
                                <div class="dc-snippet-row">
                                  <code class="dc-code-pill">{{ b.shortcut }}</code>
                                  <span>{{ b.actionId }}</span>
                                </div>
                              }
                            </div>
                          }
                        </section>
                      }

                      @if (ext.manifest.contributes.commands.length > 0) {
                        <section class="dc-contrib-card">
                          <h3 class="dc-section-heading">
                            <dc-icon name="command" [size]="13" tone="property" />
                            <span>Commands ({{ ext.manifest.contributes.commands.length }})</span>
                          </h3>
                          @for (cmd of ext.manifest.contributes.commands; track cmd.id) {
                            <div class="dc-snippet-row">
                              <strong>{{ cmd.title }}</strong>
                              <code class="dc-code-pill">{{ cmd.id }}</code>
                            </div>
                          }
                        </section>
                      }

                      @if (
                        ext.manifest.contributes.iconThemes.length > 0 ||
                        ext.manifest.contributes.panels.length > 0
                      ) {
                        <section class="dc-contrib-card">
                          <h3 class="dc-section-heading">
                            <dc-icon name="layers" [size]="13" tone="accent" />
                            <span>Icon Themes &amp; Sandboxed Panels</span>
                          </h3>
                          @for (
                            iconTheme of ext.manifest.contributes.iconThemes;
                            track iconTheme.id
                          ) {
                            <div class="dc-snippet-row">
                              <strong>{{ iconTheme.label }}</strong>
                              <code class="dc-code-pill">{{ iconTheme.path }}</code>
                            </div>
                          }
                          @for (panel of ext.manifest.contributes.panels; track panel.id) {
                            <div class="dc-contrib-item">
                              <div class="dc-sub-preview-head">
                                <strong>{{ panel.title }}</strong>
                                <span class="dc-badge">{{ panel.location }}</span>
                              </div>
                              <code class="dc-code-pill">CSP: {{ panel.csp }}</code>
                            </div>
                          }
                        </section>
                      }
                    </div>
                  }
                }

                @case ('permissions') {
                  @if (ext.manifest.permissions.length === 0) {
                    <div class="dc-safe-card">
                      <dc-icon name="check-circle" [size]="16" tone="success" />
                      <div>
                        <strong>Zero Elevated Permissions</strong>
                        <p class="dc-muted-copy">
                          This extension contributes purely declarative assets (themes, languages,
                          snippets, or commands) and cannot spawn processes or access the network.
                        </p>
                      </div>
                    </div>
                  } @else {
                    <div class="dc-contrib-stack">
                      @for (perm of ext.manifest.permissions; track perm) {
                        @let info = permissionInfo(perm);
                        <div class="dc-perm-card">
                          <dc-icon
                            [name]="info.risk === 'elevated' ? 'lock' : 'info'"
                            [size]="15"
                            [tone]="info.risk === 'elevated' ? 'warning' : 'accent'"
                          />
                          <div class="dc-perm-copy">
                            <div class="dc-sub-preview-head">
                              <strong>{{ info.label }}</strong>
                              <code class="dc-code-pill">{{ info.permission }}</code>
                              <span
                                class="dc-badge"
                                [attr.data-tone]="info.risk === 'elevated' ? 'warning' : 'success'"
                              >
                                {{ info.risk === 'elevated' ? 'Elevated' : 'Standard' }}
                              </span>
                            </div>
                            <p class="dc-muted-copy">{{ info.description }}</p>
                          </div>
                        </div>
                      }
                    </div>
                  }
                }
              }
            </div>
          } @else {
            <div class="dc-empty-state">
              Select an extension from the left column to inspect it.
            </div>
          }
        </main>
      </div>
    </section>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-height: 0;
      overflow: hidden;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
    }

    .dc-ext-panel {
      display: flex;
      flex-direction: column;
      flex: 1;
      min-height: 0;
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-ext-header {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-ext-title-group,
    .dc-ext-toolbar,
    .dc-mode-pills,
    .dc-inline-row,
    .dc-drawer-actions,
    .dc-preview-head,
    .dc-sub-preview-head,
    .dc-tag-row,
    .dc-contrast-strip,
    .dc-detail-actions {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-ext-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-weight: 600;
      font-size: 13px;
    }

    .dc-count-pill,
    .dc-code-pill,
    .dc-badge,
    .dc-source-tag,
    .dc-tab-count {
      display: inline-flex;
      align-items: center;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
      font-size: 10px;
      font-family: var(--dc-font-mono);
    }

    .dc-badge[data-tone='success'] {
      color: var(--dc-success);
      border-color: var(--dc-success);
      background: var(--ed-diff-added);
    }

    .dc-badge[data-tone='warning'] {
      color: var(--dc-warning);
      border-color: var(--dc-warning);
    }

    .dc-badge[data-tone='danger'] {
      color: var(--dc-danger);
      border-color: var(--dc-danger);
      background: var(--ed-diff-removed);
    }

    .dc-muted-label,
    .dc-muted-copy {
      margin: 0;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-select,
    .dc-input {
      height: 26px;
      padding: 0 7px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      min-width: 0;
    }

    .dc-grow {
      flex: 1 1 220px;
    }

    .dc-btn,
    .dc-btn-primary,
    .dc-chip-btn,
    .dc-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 5px;
      height: 26px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-btn:hover:not(:disabled),
    .dc-chip-btn:hover:not(:disabled),
    .dc-icon-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-btn.active,
    .dc-chip-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-btn-danger {
      color: var(--dc-danger);
      border-color: var(--dc-danger);
    }

    .dc-btn:disabled,
    .dc-btn-primary:disabled,
    .dc-icon-btn:disabled {
      opacity: 0.55;
      cursor: not-allowed;
    }

    .dc-chip-btn {
      height: 22px;
      padding: 0 7px;
    }

    .dc-icon-btn {
      width: 24px;
      height: 24px;
      padding: 0;
      border-color: transparent;
      background: transparent;
    }

    .dc-select:focus-visible,
    .dc-input:focus-visible,
    .dc-btn:focus-visible,
    .dc-btn-primary:focus-visible,
    .dc-chip-btn:focus-visible,
    .dc-icon-btn:focus-visible,
    .dc-tab-btn:focus-visible,
    .dc-filter-tab:focus-visible,
    .dc-toggle-btn:focus-visible,
    .dc-ext-select-btn:focus-visible,
    .dc-code-textarea:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-error-banner,
    .dc-status-banner {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 5px 10px;
      font-size: 12px;
      flex-shrink: 0;
    }

    .dc-error-banner {
      background: var(--ed-diff-removed);
      border-bottom: 1px solid var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-status-banner {
      background: var(--ed-diff-added);
      border-bottom: 1px solid var(--dc-success);
      color: var(--dc-text);
    }

    .dc-drawer {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 9px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 2px solid var(--dc-border);
      max-height: 52%;
      overflow-y: auto;
      flex-shrink: 0;
    }

    .dc-drawer-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-drawer-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-weight: 600;
      font-size: 12px;
    }

    .dc-code-textarea,
    .dc-readme-pre,
    .dc-snippet-code {
      margin: 0;
      padding: 7px 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      line-height: 1.45;
      white-space: pre-wrap;
      word-break: break-word;
    }

    .dc-code-textarea {
      width: 100%;
      box-sizing: border-box;
      resize: vertical;
    }

    .dc-preview-card,
    .dc-contrib-card,
    .dc-perm-card,
    .dc-safe-card {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
    }

    .dc-perm-card,
    .dc-safe-card {
      flex-direction: row;
      align-items: flex-start;
      gap: 8px;
    }

    .dc-safe-card {
      border-color: var(--dc-success);
      background: var(--ed-diff-added);
    }

    .dc-sub-preview,
    .dc-contrib-item,
    .dc-checklist,
    .dc-issues-list,
    .dc-contrib-stack,
    .dc-perm-copy {
      display: flex;
      flex-direction: column;
      gap: 5px;
    }

    .dc-check-item,
    .dc-snippet-row,
    .dc-issue-row,
    .dc-meta-line {
      display: flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
      flex-wrap: wrap;
    }

    .dc-check-label {
      font-weight: 500;
    }

    .dc-swatch-grid {
      display: flex;
      flex-wrap: wrap;
      gap: 4px;
    }

    .dc-swatch-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 2px 5px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 10px;
    }

    .dc-swatch-dot {
      width: 10px;
      height: 10px;
      border-radius: 3px;
      border: 1px solid var(--dc-border);
      flex: none;
    }

    .dc-ext-split {
      display: grid;
      grid-template-columns: minmax(230px, 310px) minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    @container (max-width: 520px) {
      .dc-ext-split {
        grid-template-columns: minmax(0, 1fr);
        grid-template-rows: minmax(120px, 38%) minmax(0, 1fr);
      }

      .dc-ext-sidebar {
        border-right: none;
        border-bottom: 1px solid var(--dc-border);
      }

      .dc-detail-tabs {
        overflow-x: auto;
        scrollbar-width: none;
        padding: 0 6px;
      }

      .dc-detail-tabs::-webkit-scrollbar {
        display: none;
      }

      .dc-tab-btn {
        flex-shrink: 0;
        padding: 6px 8px;
        white-space: nowrap;
      }
    }

    .dc-ext-sidebar {
      display: flex;
      flex-direction: column;
      min-height: 0;
      border-right: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      overflow: hidden;
    }

    .dc-search-box {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      flex-shrink: 0;
    }

    .dc-search-input {
      flex: 1;
      min-width: 0;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      outline: none;
    }

    .dc-filter-tabs {
      display: flex;
      gap: 2px;
      padding: 4px 6px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-header);
      overflow-x: auto;
      flex-shrink: 0;
    }

    .dc-filter-tab {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 3px 6px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-filter-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-ext-list {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
    }

    .dc-ext-row {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 8px 4px 4px;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-ext-select-btn {
      display: flex;
      align-items: center;
      gap: 8px;
      flex: 1;
      min-width: 0;
      padding: 4px 5px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: inherit;
      text-align: left;
      cursor: pointer;
    }

    .dc-ext-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-ext-row.selected {
      background: var(--dc-bg-selected);
    }

    .dc-ext-row.disabled-ext .dc-ext-name {
      color: var(--dc-text-muted);
    }

    .dc-ext-icon-box,
    .dc-detail-icon {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      flex: none;
    }

    .dc-ext-icon-box {
      width: 28px;
      height: 28px;
    }

    .dc-detail-icon {
      width: 40px;
      height: 40px;
    }

    .dc-ext-row-meta {
      display: flex;
      flex-direction: column;
      gap: 2px;
      flex: 1;
      min-width: 0;
    }

    .dc-ext-row-top,
    .dc-ext-row-sub {
      display: flex;
      align-items: center;
      gap: 5px;
      min-width: 0;
    }

    .dc-ext-name {
      font-weight: 600;
      font-size: 12px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-ext-version {
      font-size: 10px;
      font-family: var(--dc-font-mono);
      color: var(--dc-text-muted);
    }

    .dc-ext-row-sub {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-toggle-btn {
      position: relative;
      width: 30px;
      height: 16px;
      padding: 0;
      border-radius: 999px;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-hover);
      cursor: pointer;
      flex: none;
    }

    .dc-toggle-btn.on {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
    }

    .dc-toggle-knob {
      position: absolute;
      top: 1px;
      left: 1px;
      width: 12px;
      height: 12px;
      border-radius: 50%;
      background: var(--dc-bg-surface);
      transition: transform 0.14s ease;
    }

    .dc-toggle-btn.on .dc-toggle-knob {
      transform: translateX(14px);
    }

    .dc-ext-detail {
      display: flex;
      flex-direction: column;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-detail-header {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 10px 12px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      flex-shrink: 0;
    }

    .dc-detail-identity {
      display: flex;
      align-items: center;
      gap: 10px;
      min-width: 0;
    }

    .dc-detail-titles {
      display: flex;
      flex-direction: column;
      gap: 3px;
      min-width: 0;
    }

    .dc-detail-title-row,
    .dc-detail-sub {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-detail-name {
      margin: 0;
      font-size: 14px;
      font-weight: 700;
    }

    .dc-detail-sub {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-detail-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      padding: 0 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-tab-btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 7px 10px;
      border: none;
      border-bottom: 2px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 600;
      cursor: pointer;
    }

    .dc-tab-btn.active {
      color: var(--dc-text);
      border-bottom-color: var(--dc-accent);
    }

    .dc-detail-body {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      padding: 12px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-overview-desc {
      margin: 0;
      line-height: 1.5;
    }

    .dc-section-heading {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      margin: 0;
      font-size: 12px;
      font-weight: 600;
    }

    .dc-readme-box {
      display: flex;
      flex-direction: column;
      gap: 5px;
    }

    .dc-empty-state {
      padding: 20px 12px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip: rect(0, 0, 0, 0);
      white-space: nowrap;
      border: 0;
    }
  `,
})
export class ExtensionsPanelComponent {
  readonly extService = inject(ExtensionsService);

  readonly workspaceRoot = input<string>('');
  readonly autoInitialize = input<boolean>(true);
  readonly extensionToggled = output<{
    readonly extensionId: string;
    readonly enabled: boolean;
    readonly profileId: string;
  }>();
  readonly migrationApplied = output<{
    readonly extension: InstalledExtension;
    readonly report: MigrationImportReport;
  }>();

  readonly filterTabs = FILTER_TABS;
  readonly detailTabs = DETAIL_TABS;
  readonly pasteKinds = PASTE_KINDS;

  readonly installDrawerOpen = signal<boolean>(false);
  readonly localFolderPath = signal<string>('.dev-commander/extensions/team-conventions');
  readonly migrationDrawerOpen = signal<boolean>(false);
  readonly migrationMode = signal<'paste' | 'folder'>('paste');
  readonly pasteKind = signal<MigrationPasteKind>('vscodeTheme');
  readonly pasteContent = signal<string>(SAMPLE_MIGRATION_INPUTS.vscodeTheme);
  readonly migrationFolderPath = signal<string>('~/.vscode');

  readonly selectedContributionCount = computed<number>(() => {
    const ext = this.extService.selectedExtension();
    return ext ? countManifestContributions(ext.manifest.contributes) : 0;
  });

  constructor() {
    effect(() => {
      const root = this.workspaceRoot().trim() || null;
      if (this.autoInitialize()) {
        void this.extService.initialize(undefined, root);
      }
    });
  }

  extensionIcon(icon?: string | null): DcIconName {
    return resolveExtensionIcon(icon);
  }

  sourceLabel(source: ExtensionSource): string {
    switch (source) {
      case 'builtIn':
        return 'Built-in';
      case 'global':
        return 'Global';
      case 'workspace':
        return 'Workspace';
      case 'localDev':
        return 'Local Dev';
    }
  }

  contributionCount(ext: InstalledExtension): number {
    return countManifestContributions(ext.manifest.contributes);
  }

  detailTabCount(ext: InstalledExtension, tab: ExtensionDetailTab): string | null {
    switch (tab) {
      case 'overview':
        return ext.issues.length > 0 ? String(ext.issues.length) : null;
      case 'contributions':
        return String(countManifestContributions(ext.manifest.contributes));
      case 'permissions':
        return String(ext.manifest.permissions.length);
    }
  }

  permissionInfo(permission: InstalledExtension['manifest']['permissions'][number]) {
    return getPermissionDescriptor(permission);
  }

  allSnippets(ext: InstalledExtension) {
    return [...ext.manifest.contributes.snippets, ...ext.manifest.contributes.liveTemplates];
  }

  tokenEntries(tokens: Readonly<Record<string, string>>): readonly TokenSwatchEntry[] {
    return Object.entries(tokens)
      .slice(0, 14)
      .map(([token, value]) => ({ token, value }));
  }

  themePreviewSwatches(theme: ThemeContribution): readonly TokenSwatchEntry[] {
    return this.tokenEntries(theme.tokens);
  }

  toggleInstallDrawer(): void {
    this.migrationDrawerOpen.set(false);
    this.installDrawerOpen.update((v) => !v);
  }

  closeInstallDrawer(): void {
    this.installDrawerOpen.set(false);
    this.extService.clearLocalInstallPreview();
  }

  toggleMigrationDrawer(): void {
    this.installDrawerOpen.set(false);
    this.migrationDrawerOpen.update((v) => !v);
  }

  closeMigrationDrawer(): void {
    this.migrationDrawerOpen.set(false);
  }

  async onProfileChange(event: Event): Promise<void> {
    const profileId = (event.target as HTMLSelectElement).value;
    await this.extService.setProfile(profileId);
  }

  onSearchInput(event: Event): void {
    this.extService.setSearchQuery((event.target as HTMLInputElement).value);
  }

  onLocalFolderInput(event: Event): void {
    this.localFolderPath.set((event.target as HTMLInputElement).value);
  }

  async previewLocalFolder(): Promise<void> {
    await this.extService.previewLocalFolder(this.localFolderPath());
  }

  async confirmLocalInstall(): Promise<void> {
    const installed = await this.extService.confirmLocalInstall();
    if (installed) {
      this.installDrawerOpen.set(false);
    }
  }

  onPasteKindChange(event: Event): void {
    const kind = (event.target as HTMLSelectElement).value as MigrationPasteKind;
    this.pasteKind.set(kind);
    this.pasteContent.set(SAMPLE_MIGRATION_INPUTS[kind]);
    this.extService.clearMigrationState();
  }

  onPasteContentInput(event: Event): void {
    this.pasteContent.set((event.target as HTMLTextAreaElement).value);
  }

  loadMigrationSample(): void {
    this.pasteContent.set(SAMPLE_MIGRATION_INPUTS[this.pasteKind()]);
  }

  async previewPastedMigration(): Promise<void> {
    const kind = this.pasteKind();
    const label = PASTE_KINDS.find((k) => k.kind === kind)?.label ?? kind;
    await this.extService.previewMigrationPaste(kind, this.pasteContent(), label);
  }

  onMigrationFolderInput(event: Event): void {
    this.migrationFolderPath.set((event.target as HTMLInputElement).value);
  }

  async scanMigrationFolder(): Promise<void> {
    await this.extService.previewMigrationFolder(this.migrationFolderPath());
  }

  async runFolderMigrationPreview(): Promise<void> {
    await this.extService.runMigrationFolderImport(this.migrationFolderPath());
  }

  async applyMigration(): Promise<void> {
    const result = await this.extService.applyCurrentMigration();
    if (result) {
      this.migrationApplied.emit(result);
      this.migrationDrawerOpen.set(false);
    }
  }

  async onToggleExtension(extensionId: string): Promise<void> {
    const updated = await this.extService.toggleExtensionEnabled(extensionId);
    if (updated) {
      this.extensionToggled.emit({
        extensionId: updated.manifest.id,
        enabled: updated.enabled,
        profileId: this.extService.activeProfileId(),
      });
    }
  }
}
