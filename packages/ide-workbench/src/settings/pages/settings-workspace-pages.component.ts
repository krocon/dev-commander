import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import { ThemeService } from '@dev-commander/ui-kit';
import { UserRuleEntry } from '../../ai/ai.models';
import { AiAssistantService } from '../../ai/ai.service';
import {
  CustomLspServerSpec,
  LspRegistryServerStatus,
  ProjectLspServerEntry,
} from '../../lsp/lsp.models';
import { LspService } from '../../lsp/lsp.service';
import { SecurityCenterService } from '../../security/security-center.service';
import {
  AiProviderKind,
  DefaultShellKind,
  PackageManagerKind,
  SqlDialectKind,
  TerminalCursorShape,
  TsServerMode,
  VCS_FILE_STATUS_COLORS,
  VcsFileStatusColorDescriptor,
  VcsFileStatusColorKey,
} from '../settings.models';
import { SettingsStoreService } from '../settings-store.service';
import { SettingsCloneDirectoryComponent } from './settings-clone-directory.component';
import { SettingsCollabSectionComponent } from './settings-collab-section.component';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';

@Component({
  selector: 'dc-settings-vcs-page',
  imports: [SettingsCloneDirectoryComponent],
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

@Component({
  selector: 'dc-settings-languages-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Node.js &amp; Package Manager</h2>
        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('node pnpm npm yarn package manager')"
        >
          <label class="dc-label" for="dc-lt-pkg-mgr">Preferred package manager:</label>
          <select
            id="dc-lt-pkg-mgr"
            class="dc-select dc-select-sm"
            [value]="draft().languagesAndTools.packageManager"
            (change)="onPackageManagerChange($event)"
          >
            <option value="pnpm" [selected]="draft().languagesAndTools.packageManager === 'pnpm'">
              pnpm
            </option>
            <option value="npm" [selected]="draft().languagesAndTools.packageManager === 'npm'">
              npm
            </option>
            <option value="yarn" [selected]="draft().languagesAndTools.packageManager === 'yarn'">
              yarn
            </option>
          </select>
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">Language Servers &amp; SQL</h2>
        <div class="dc-row-inline" [class.dc-search-hit]="matches('typescript lsp server mode')">
          <label class="dc-label" for="dc-lt-ts-mode">TypeScript Server mode:</label>
          <select
            id="dc-lt-ts-mode"
            class="dc-select"
            [value]="draft().languagesAndTools.tsServerMode"
            (change)="onTsServerModeChange($event)"
          >
            <option
              value="workspace"
              [selected]="draft().languagesAndTools.tsServerMode === 'workspace'"
            >
              Use workspace TypeScript
            </option>
            <option
              value="bundled"
              [selected]="draft().languagesAndTools.tsServerMode === 'bundled'"
            >
              Use bundled TypeScript
            </option>
            <option
              value="disabled"
              [selected]="draft().languagesAndTools.tsServerMode === 'disabled'"
            >
              Disabled
            </option>
          </select>
        </div>

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('lsp formatter formatting priority eslint ruff')"
        >
          <label class="dc-label" for="dc-lt-fmt-priority">Formatter server priority:</label>
          <select
            id="dc-lt-fmt-priority"
            class="dc-select"
            [value]="draft().languagesAndTools.lspFormattingPriority ?? 'primaryFirst'"
            (change)="onFormattingPriorityChange($event)"
          >
            <option
              value="primaryFirst"
              [selected]="
                (draft().languagesAndTools.lspFormattingPriority ?? 'primaryFirst') ===
                'primaryFirst'
              "
            >
              Primary Language Server (TS / Pyright)
            </option>
            <option
              value="linterFirst"
              [selected]="draft().languagesAndTools.lspFormattingPriority === 'linterFirst'"
            >
              Linter Server First (ESLint / Ruff)
            </option>
          </select>
        </div>

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('sql dialect postgresql sqlite mysql')"
        >
          <label class="dc-label" for="dc-lt-sql-dialect">Default SQL dialect:</label>
          <select
            id="dc-lt-sql-dialect"
            class="dc-select dc-select-sm"
            [value]="draft().languagesAndTools.sqlDefaultDialect"
            (change)="onSqlDialectChange($event)"
          >
            <option
              value="postgresql"
              [selected]="draft().languagesAndTools.sqlDefaultDialect === 'postgresql'"
            >
              PostgreSQL
            </option>
            <option
              value="sqlite"
              [selected]="draft().languagesAndTools.sqlDefaultDialect === 'sqlite'"
            >
              SQLite
            </option>
            <option
              value="mysql"
              [selected]="draft().languagesAndTools.sqlDefaultDialect === 'mysql'"
            >
              MySQL
            </option>
          </select>
        </div>
      </div>

      <div
        class="dc-section"
        [class.dc-search-hit]="matches('language packs wasm grammar tree-sitter extensions')"
      >
        <h2 class="dc-section-title">Tree-sitter Language Packs &amp; Extensions</h2>
        <p class="dc-help">
          Bundled Native &amp; WASM grammars plus declarative extension packs installed via
          <code>dc-ext</code> (no VS Code runtime required).
        </p>
        <div class="dc-row-inline">
          <input
            type="search"
            class="dc-input"
            aria-label="Filter language packs"
            placeholder="Filter language packs (e.g. go, yaml, rust)..."
            [value]="packFilter()"
            (input)="onPackFilterInput($event)"
          />
          <button type="button" class="dc-btn-subtle" (click)="refreshAll()">Refresh</button>
        </div>
        <div class="dc-row-inline">
          <input
            type="text"
            class="dc-input"
            aria-label="Install language pack from directory or zip path"
            placeholder="Path to declarative language pack folder or .zip..."
            [value]="packInstallPath()"
            (input)="onPackInstallPathInput($event)"
          />
          <button
            type="button"
            class="dc-btn-primary"
            [disabled]="restrictedMode() || !packInstallPath().trim()"
            (click)="confirmInstallPack.set(true)"
          >
            Install Pack...
          </button>
        </div>
        @if (confirmInstallPack()) {
          <div
            class="dc-inline-confirm"
            role="alertdialog"
            aria-label="Confirm language pack installation"
          >
            <span
              >Install declarative language pack from <code>{{ packInstallPath() }}</code>?</span
            >
            <button type="button" class="dc-btn-primary" (click)="installLanguagePack()">
              Confirm Install
            </button>
            <button type="button" class="dc-btn-subtle" (click)="confirmInstallPack.set(false)">
              Cancel
            </button>
          </div>
        }
        <div class="dc-compact-list" role="list" aria-label="Installed language packs">
          @for (pack of filteredPacks(); track pack.manifest.id) {
            <div class="dc-compact-row" role="listitem">
              <div class="dc-compact-main">
                <strong>{{ pack.manifest.name }}</strong>
                <span class="dc-pill-meta">{{ pack.manifest.grammar.kind }}</span>
                <span class="dc-pill-meta">{{ pack.manifest.license }}</span>
                <span class="dc-compact-sub">
                  {{ pack.manifest.fileAssociations.extensions.join(', ') }}
                </span>
              </div>
              <div class="dc-compact-actions">
                <button
                  type="button"
                  class="dc-btn-subtle"
                  [disabled]="restrictedMode()"
                  (click)="togglePack(pack.manifest.id, !pack.manifest.enabled)"
                >
                  {{ pack.manifest.enabled ? 'Disable' : 'Enable' }}
                </button>
                @if (pack.manifest.source === 'extension') {
                  <button
                    type="button"
                    class="dc-btn-subtle"
                    [disabled]="restrictedMode()"
                    (click)="uninstallPack(pack.manifest.id)"
                  >
                    Uninstall
                  </button>
                }
              </div>
            </div>
          }
        </div>
      </div>

      <div
        class="dc-section"
        [class.dc-search-hit]="matches('lsp registry auto install gopls clangd taplo')"
      >
        <h2 class="dc-section-title">LSP Server Registry (Isolated Auto-Install)</h2>
        <p class="dc-help">
          Version-pinned language servers installed strictly into the IDE config directory after
          explicit confirmation. Blocked in Restricted Mode.
        </p>
        <div class="dc-row-inline">
          <input
            type="search"
            class="dc-input"
            aria-label="Filter LSP registry"
            placeholder="Filter LSP servers (e.g. gopls, clangd, yaml, eslint)..."
            [value]="lspFilter()"
            (input)="onLspFilterInput($event)"
          />
        </div>
        @if (pendingRegistryInstall(); as target) {
          <div class="dc-inline-confirm" role="alertdialog" aria-label="Confirm LSP server install">
            <span>
              Install <strong>{{ target.displayName }}</strong> v{{ target.version }} ({{
                target.installStrategy
              }}, {{ target.license }}) into IDE directory?
            </span>
            <button
              type="button"
              class="dc-btn-primary"
              [disabled]="restrictedMode() || lsp.installingServerId() !== null"
              (click)="confirmRegistryInstall(target)"
            >
              Confirm Install
            </button>
            <button type="button" class="dc-btn-subtle" (click)="pendingRegistryInstall.set(null)">
              Cancel
            </button>
          </div>
        }
        <div class="dc-compact-list" role="list" aria-label="LSP server registry">
          @for (srv of filteredRegistry(); track srv.id) {
            <div class="dc-compact-row" role="listitem">
              <div class="dc-compact-main">
                <strong>{{ srv.displayName }}</strong>
                <span class="dc-pill-meta">v{{ srv.installedVersion ?? srv.version }}</span>
                <span class="dc-pill-meta">{{
                  srv.installed ? 'Installed' : 'Not Installed'
                }}</span>
                @if (srv.updateAvailable) {
                  <span class="dc-pill-meta">Update v{{ srv.version }}</span>
                }
                <span class="dc-compact-sub"
                  >{{ srv.languages.join(', ') }} · {{ srv.license }}</span
                >
              </div>
              <div class="dc-compact-actions">
                @if ((!srv.installed || srv.updateAvailable) && srv.supportsAutoInstall) {
                  <button
                    type="button"
                    class="dc-btn-primary"
                    [disabled]="restrictedMode() || lsp.installingServerId() !== null"
                    (click)="pendingRegistryInstall.set(srv)"
                  >
                    {{ srv.updateAvailable ? 'Update' : 'Install' }}
                  </button>
                }
                @if (srv.managedByIde) {
                  <button
                    type="button"
                    class="dc-btn-subtle"
                    [disabled]="restrictedMode()"
                    (click)="lsp.uninstallRegistryServer(srv.id)"
                  >
                    Uninstall
                  </button>
                }
              </div>
            </div>
          }
        </div>
      </div>

      <div
        class="dc-section"
        [class.dc-search-hit]="matches('custom lsp servers lsp.json project')"
      >
        <h2 class="dc-section-title">Custom LSP Servers (User &amp; Project .dc/lsp.json)</h2>
        <div class="dc-row-inline">
          <input
            type="text"
            class="dc-input"
            aria-label="Custom server ID"
            data-testid="settings-custom-lsp-id"
            placeholder="id (e.g. my-lsp)"
            [value]="newServerId()"
            (input)="newServerId.set(readInput($event))"
          />
          <input
            type="text"
            class="dc-input"
            aria-label="Custom server command"
            data-testid="settings-custom-lsp-cmd"
            placeholder="command (e.g. /usr/local/bin/my-lsp)"
            [value]="newServerCmd()"
            (input)="newServerCmd.set(readInput($event))"
          />
          <input
            type="text"
            class="dc-input"
            aria-label="Custom server arguments"
            data-testid="settings-custom-lsp-args"
            placeholder="args (space-separated, e.g. --stdio --log-level info)"
            [value]="newServerArgs()"
            (input)="newServerArgs.set(readInput($event))"
          />
          <input
            type="text"
            class="dc-input"
            aria-label="Custom server languages"
            data-testid="settings-custom-lsp-langs"
            placeholder="languages (comma-separated, e.g. go,rust)"
            [value]="newServerLangs()"
            (input)="newServerLangs.set(readInput($event))"
          />
          <input
            type="text"
            class="dc-input"
            aria-label="Custom server file extensions"
            data-testid="settings-custom-lsp-exts"
            placeholder="file extensions (comma-separated, e.g. myext,foo)"
            [value]="newServerExtensions()"
            (input)="newServerExtensions.set(readInput($event))"
          />
          <input
            type="text"
            class="dc-input"
            aria-label="Custom server root markers"
            data-testid="settings-custom-lsp-markers"
            placeholder="root markers (comma-separated, e.g. go.mod,.git)"
            [value]="newServerRootMarkers()"
            (input)="newServerRootMarkers.set(readInput($event))"
          />
        </div>
        <div class="dc-row-inline">
          <textarea
            rows="2"
            class="dc-input dc-json-input"
            aria-label="Custom server initializationOptions JSON"
            data-testid="settings-custom-lsp-init-opts"
            placeholder='initializationOptions JSON (optional, e.g. {"staticcheck": true})'
            [value]="newServerInitOptions()"
            (input)="onCustomInitOptionsInput($event)"
          ></textarea>
          <button
            type="button"
            class="dc-btn-primary"
            data-testid="settings-custom-lsp-add"
            [disabled]="
              restrictedMode() ||
              !newServerId().trim() ||
              !newServerCmd().trim() ||
              (!newServerLangs().trim() && !newServerExtensions().trim())
            "
            (click)="addCustomUserServer()"
          >
            Add
          </button>
        </div>
        @if (customServerFormError(); as formErr) {
          <p class="dc-form-error" role="alert" data-testid="settings-custom-lsp-error">
            {{ formErr }}
          </p>
        }
        <div class="dc-compact-list" role="list" aria-label="User custom LSP servers">
          @for (srv of lsp.customServers().userServers; track srv.id) {
            <div class="dc-compact-row" role="listitem">
              <div class="dc-compact-main">
                <strong>{{ srv.name }}</strong>
                <span class="dc-compact-sub">
                  {{ srv.command }}{{ srv.args.length ? ' ' + srv.args.join(' ') : '' }}
                  @if (srv.languages.length > 0) {
                    · langs: {{ srv.languages.join(', ') }}
                  }
                  @if (srv.fileExtensions.length > 0) {
                    · exts: {{ srv.fileExtensions.join(', ') }}
                  }
                  @if (srv.rootMarkers.length > 0) {
                    · roots: {{ srv.rootMarkers.join(', ') }}
                  }
                </span>
              </div>
              <button
                type="button"
                class="dc-btn-subtle"
                [disabled]="restrictedMode()"
                (click)="removeCustomUserServer(srv.id)"
              >
                Remove
              </button>
            </div>
          }
        </div>
        @if (lsp.customServers().projectServers.length > 0) {
          <h3 class="dc-subsection-title">Project .dc/lsp.json Servers</h3>
          @if (pendingProjectApproval(); as target) {
            <div
              class="dc-inline-confirm dc-project-approve-dialog"
              role="alertdialog"
              aria-label="Confirm project custom LSP server approval"
              data-testid="settings-project-lsp-confirm"
            >
              <div class="dc-project-approve-details">
                <strong
                  >Approve project LSP server "{{ target.spec.name }}" ({{
                    target.spec.id
                  }})?</strong
                >
                <div class="dc-compact-sub">
                  Command: <code>{{ target.spec.command }}</code>
                  @if (target.spec.args.length > 0) {
                    <span>
                      · Args: <code>{{ target.spec.args.join(' ') }}</code></span
                    >
                  }
                </div>
                <div class="dc-compact-sub">
                  Env: <code>{{ formatEnvSummary(target.spec.env) }}</code>
                </div>
                <div class="dc-compact-sub">
                  SHA-256 spec hash: <code>{{ target.specHash }}</code>
                </div>
              </div>
              <div class="dc-compact-actions">
                <button
                  type="button"
                  class="dc-btn-primary"
                  data-testid="settings-project-lsp-confirm-btn"
                  [disabled]="restrictedMode()"
                  (click)="confirmProjectServerApproval(target)"
                >
                  Confirm Approval
                </button>
                <button
                  type="button"
                  class="dc-btn-subtle"
                  data-testid="settings-project-lsp-cancel-btn"
                  (click)="pendingProjectApproval.set(null)"
                >
                  Cancel
                </button>
              </div>
            </div>
          }
          <div class="dc-compact-list" role="list" aria-label="Project custom LSP servers">
            @for (entry of lsp.customServers().projectServers; track entry.spec.id) {
              <div class="dc-compact-row" role="listitem">
                <div class="dc-compact-main">
                  <strong>{{ entry.spec.name }}</strong>
                  <span class="dc-pill-meta">
                    {{
                      entry.blockedByRestrictedMode
                        ? 'Blocked (Restricted Mode)'
                        : entry.approved
                          ? 'Approved'
                          : 'Unapproved'
                    }}
                  </span>
                  <span class="dc-compact-sub">
                    {{ entry.spec.command }} · hash {{ entry.specHash.slice(0, 12) }}
                  </span>
                </div>
                @if (entry.approved) {
                  <button
                    type="button"
                    class="dc-btn-subtle"
                    [attr.data-testid]="'settings-project-lsp-revoke-' + entry.spec.id"
                    [disabled]="restrictedMode()"
                    (click)="revokeProjectServerApproval(entry)"
                  >
                    Revoke
                  </button>
                } @else {
                  <button
                    type="button"
                    class="dc-btn-subtle"
                    [attr.data-testid]="'settings-project-lsp-approve-' + entry.spec.id"
                    [disabled]="restrictedMode()"
                    (click)="requestProjectServerApproval(entry)"
                  >
                    Approve
                  </button>
                }
              </div>
            }
          </div>
        }
      </div>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-compact-list {
        display: flex;
        flex-direction: column;
        gap: 6px;
        max-height: 220px;
        overflow-y: auto;
        margin-top: 6px;
      }
      .dc-compact-row {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
        padding: 6px 8px;
        border: 1px solid var(--dc-border-subtle);
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-surface);
        font-size: 12px;
      }
      .dc-compact-main {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 6px;
        min-width: 0;
      }
      .dc-compact-sub {
        color: var(--dc-text-muted);
        font-family: var(--dc-font-mono);
        font-size: 11px;
      }
      .dc-pill-meta {
        font-size: 10px;
        padding: 1px 6px;
        border-radius: 999px;
        border: 1px solid var(--dc-border);
        color: var(--dc-text-muted);
      }
      .dc-compact-actions {
        display: inline-flex;
        gap: 4px;
        flex-shrink: 0;
      }
      .dc-inline-confirm {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 8px;
        padding: 8px 10px;
        margin-top: 6px;
        border: 1px solid var(--dc-accent);
        border-radius: var(--dc-radius-sm);
        background: color-mix(in oklab, var(--dc-accent) 10%, var(--dc-bg-surface));
        font-size: 12px;
      }
      .dc-subsection-title {
        margin: 10px 0 4px;
        font-size: 12px;
        font-weight: 600;
      }
      .dc-json-input {
        flex: 1;
        font-family: var(--dc-font-mono);
        font-size: 11px;
        min-height: 44px;
      }
      .dc-form-error {
        margin: 4px 0 0;
        font-size: 11px;
        color: var(--dc-danger);
      }
      .dc-project-approve-dialog {
        flex-direction: column;
        align-items: flex-start;
      }
      .dc-project-approve-details {
        display: flex;
        flex-direction: column;
        gap: 3px;
        word-break: break-all;
      }
    `,
  ],
})
export class SettingsLanguagesPageComponent implements OnInit {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly lsp = inject(LspService);
  private readonly security = inject(SecurityCenterService);
  readonly draft = this.store.draft;
  readonly restrictedMode = this.security.restrictedMode;

  readonly packFilter = signal('');
  readonly lspFilter = signal('');
  readonly packInstallPath = signal('');
  readonly confirmInstallPack = signal(false);
  readonly pendingRegistryInstall = signal<LspRegistryServerStatus | null>(null);
  readonly pendingProjectApproval = signal<ProjectLspServerEntry | null>(null);
  readonly newServerId = signal('');
  readonly newServerCmd = signal('');
  readonly newServerArgs = signal('');
  readonly newServerLangs = signal('');
  readonly newServerExtensions = signal('');
  readonly newServerRootMarkers = signal('');
  readonly newServerInitOptions = signal('');
  readonly customServerFormError = signal<string | null>(null);

  readonly filteredPacks = computed(() => {
    const q = this.packFilter().trim().toLowerCase();
    const list = this.lsp.languagePacks();
    if (!q) return list;
    return list.filter(
      (p) =>
        p.manifest.id.toLowerCase().includes(q) ||
        p.manifest.name.toLowerCase().includes(q) ||
        p.manifest.fileAssociations.extensions.some((e) => e.toLowerCase().includes(q)),
    );
  });

  readonly filteredRegistry = computed(() => {
    const q = this.lspFilter().trim().toLowerCase();
    const list = this.lsp.registryServers();
    if (!q) return list;
    return list.filter(
      (s) =>
        s.id.toLowerCase().includes(q) ||
        s.displayName.toLowerCase().includes(q) ||
        s.languages.some((l) => l.toLowerCase().includes(q)),
    );
  });

  ngOnInit(): void {
    void this.refreshAll();
  }

  async refreshAll(): Promise<void> {
    await Promise.all([
      this.lsp.refreshLanguagePacks(),
      this.lsp.refreshRegistry(),
      this.lsp.refreshCustomServers(),
    ]);
  }

  readInput(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  onPackFilterInput(event: Event): void {
    this.packFilter.set((event.target as HTMLInputElement).value);
  }

  onLspFilterInput(event: Event): void {
    this.lspFilter.set((event.target as HTMLInputElement).value);
  }

  onPackInstallPathInput(event: Event): void {
    this.packInstallPath.set((event.target as HTMLInputElement).value);
  }

  async togglePack(packId: string, enabled: boolean): Promise<void> {
    await this.lsp.setLanguagePackEnabled(packId, enabled);
  }

  async installLanguagePack(): Promise<void> {
    const path = this.packInstallPath().trim();
    this.confirmInstallPack.set(false);
    if (!path) return;
    await this.lsp.installLanguagePackExtension(path, true);
    this.packInstallPath.set('');
  }

  async uninstallPack(packId: string): Promise<void> {
    await this.lsp.uninstallLanguagePackExtension(packId);
  }

  async confirmRegistryInstall(server: LspRegistryServerStatus): Promise<void> {
    this.pendingRegistryInstall.set(null);
    await this.lsp.installRegistryServer(server.id, true);
  }

  onCustomInitOptionsInput(event: Event): void {
    this.newServerInitOptions.set((event.target as HTMLTextAreaElement).value);
    this.customServerFormError.set(null);
  }

  formatEnvSummary(env: Readonly<Record<string, string>>): string {
    const entries = Object.entries(env);
    if (entries.length === 0) {
      return '(none)';
    }
    return entries.map(([k, v]) => `${k}=${v}`).join(', ');
  }

  requestProjectServerApproval(entry: ProjectLspServerEntry): void {
    if (this.restrictedMode()) {
      return;
    }
    this.pendingProjectApproval.set(entry);
  }

  async confirmProjectServerApproval(entry: ProjectLspServerEntry): Promise<void> {
    if (this.restrictedMode()) {
      return;
    }
    this.pendingProjectApproval.set(null);
    await this.lsp.approveProjectServer(entry.spec.id, entry.specHash, true, true);
  }

  async revokeProjectServerApproval(entry: ProjectLspServerEntry): Promise<void> {
    if (this.restrictedMode()) {
      return;
    }
    if (this.pendingProjectApproval()?.spec.id === entry.spec.id) {
      this.pendingProjectApproval.set(null);
    }
    await this.lsp.approveProjectServer(entry.spec.id, entry.specHash, false, true);
  }

  async addCustomUserServer(): Promise<void> {
    this.customServerFormError.set(null);
    const id = this.newServerId().trim();
    const command = this.newServerCmd().trim();
    const args = this.newServerArgs()
      .split(/\s+/)
      .map((s) => s.trim())
      .filter(Boolean);
    const languages = this.newServerLangs()
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    const fileExtensions = this.newServerExtensions()
      .split(',')
      .map((s) => s.trim().replace(/^\./, ''))
      .filter(Boolean);
    const rootMarkers = this.newServerRootMarkers()
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    if (!id || !command || (languages.length === 0 && fileExtensions.length === 0)) {
      this.customServerFormError.set(
        'Provide an ID, command, and at least one language or file extension.',
      );
      return;
    }

    let initializationOptions: unknown = {};
    const rawJson = this.newServerInitOptions().trim();
    if (rawJson.length > 0) {
      try {
        initializationOptions = JSON.parse(rawJson);
      } catch (err) {
        this.customServerFormError.set(
          `Invalid initializationOptions JSON: ${err instanceof Error ? err.message : String(err)}`,
        );
        return;
      }
    }

    const next: CustomLspServerSpec[] = [
      ...this.lsp.customServers().userServers.filter((s) => s.id !== id),
      {
        id,
        name: id,
        command,
        args,
        languages,
        fileExtensions,
        rootMarkers,
        initializationOptions,
        env: {},
        enabled: true,
      },
    ];
    await this.lsp.saveUserCustomServers(next);
    this.newServerId.set('');
    this.newServerCmd.set('');
    this.newServerArgs.set('');
    this.newServerLangs.set('');
    this.newServerExtensions.set('');
    this.newServerRootMarkers.set('');
    this.newServerInitOptions.set('');
  }

  async removeCustomUserServer(serverId: string): Promise<void> {
    const next = this.lsp.customServers().userServers.filter((s) => s.id !== serverId);
    await this.lsp.saveUserCustomServers(next);
  }

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onPackageManagerChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      packageManager: (event.target as HTMLSelectElement).value as PackageManagerKind,
    });
  }

  onTsServerModeChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      tsServerMode: (event.target as HTMLSelectElement).value as TsServerMode,
    });
  }

  onFormattingPriorityChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      lspFormattingPriority: (event.target as HTMLSelectElement).value as
        'primaryFirst' | 'linterFirst',
    });
  }

  onSqlDialectChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      sqlDefaultDialect: (event.target as HTMLSelectElement).value as SqlDialectKind,
    });
  }
}

@Component({
  selector: 'dc-settings-tools-page',
  imports: [SettingsCollabSectionComponent],
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Terminal / Shell Console</h2>
        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('default shell zsh bash pwsh terminal')"
        >
          <label class="dc-label" for="dc-tools-shell">Default shell:</label>
          <select
            id="dc-tools-shell"
            class="dc-select dc-select-sm"
            [value]="draft().languagesAndTools.defaultShell"
            (change)="onShellChange($event)"
          >
            <option value="zsh" [selected]="draft().languagesAndTools.defaultShell === 'zsh'">
              zsh
            </option>
            <option value="bash" [selected]="draft().languagesAndTools.defaultShell === 'bash'">
              bash
            </option>
            <option value="pwsh" [selected]="draft().languagesAndTools.defaultShell === 'pwsh'">
              pwsh (PowerShell)
            </option>
          </select>
        </div>
        <div class="dc-row-inline">
          <label class="dc-label" for="dc-tools-cursor">Cursor shape:</label>
          <select
            id="dc-tools-cursor"
            class="dc-select dc-select-sm"
            [value]="draft().languagesAndTools.terminalCursorShape"
            (change)="onCursorChange($event)"
          >
            <option
              value="bar"
              [selected]="draft().languagesAndTools.terminalCursorShape === 'bar'"
            >
              Vertical Bar
            </option>
            <option
              value="block"
              [selected]="draft().languagesAndTools.terminalCursorShape === 'block'"
            >
              Block
            </option>
            <option
              value="underline"
              [selected]="draft().languagesAndTools.terminalCursorShape === 'underline'"
            >
              Underline
            </option>
          </select>
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">AI Assistant &amp; CLI Agents</h2>
        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('ai provider claude gemini codex')"
        >
          <label class="dc-label" for="dc-tools-ai-provider">Default AI provider:</label>
          <select
            id="dc-tools-ai-provider"
            class="dc-select"
            [value]="draft().languagesAndTools.aiDefaultProvider"
            (change)="onAiProviderChange($event)"
          >
            <option
              value="claude-code"
              [selected]="draft().languagesAndTools.aiDefaultProvider === 'claude-code'"
            >
              Claude Code
            </option>
            <option
              value="gemini-cli"
              [selected]="draft().languagesAndTools.aiDefaultProvider === 'gemini-cli'"
            >
              Gemini CLI
            </option>
            <option
              value="codex"
              [selected]="draft().languagesAndTools.aiDefaultProvider === 'codex'"
            >
              ChatGPT / Codex CLI
            </option>
          </select>
        </div>
        <label class="dc-checkbox-label">
          <input
            type="checkbox"
            [checked]="draft().languagesAndTools.aiInlineCompletionEnabled"
            (change)="onInlineAiChange($event)"
          />
          <span>Enable inline AI code suggestions</span>
        </label>

        @if (ai) {
          <div
            class="dc-row-inline"
            [class.dc-search-hit]="matches('claude login browser oauth keychain token api key')"
          >
            <span class="dc-label">Claude Code login:</span>
            <span class="dc-hint">
              @if (ai.claudeCodeLoggedIn()) {
                Connected{{
                  ai.claudeAuthStatus()?.accountLabel
                    ? ' (' + ai.claudeAuthStatus()?.accountLabel + ')'
                    : ''
                }}
              } @else if (ai.claudeCodeInstalled()) {
                Not signed in
              } @else {
                CLI not installed
              }
            </span>
            @if (ai.claudeAuthBusy()) {
              <button type="button" class="dc-btn" (click)="ai.cancelClaudeBrowserLogin()">
                Cancel Login
              </button>
            } @else if (ai.claudeCodeLoggedIn()) {
              <button type="button" class="dc-btn" (click)="ai.signOutClaude()">Sign Out</button>
            } @else if (ai.claudeCodeInstalled()) {
              <button type="button" class="dc-btn" (click)="ai.signInWithClaudeBrowser('claudeAi')">
                Sign in with Claude (Browser)
              </button>
            }
          </div>
          <p class="dc-hint">
            API keys for Anthropic, OpenAI, and Gemini can be saved securely in the OS Keychain
            directly from the AI Assistant panel.
          </p>

          <!-- User-Wide AI Rules (persisted in app_config_dir()/user_rules.json, Prompt 016) -->
          <div
            class="dc-user-rules-box"
            [class.dc-search-hit]="matches('user rules instructions agents cursor copilot prompt')"
            data-testid="settings-user-rules-section"
          >
            <h3 class="dc-subsection-title">User-Wide AI Rules (All Projects)</h3>
            <p class="dc-hint">
              Applied uniformly across AI Chat, Agent, Inline-Edit, and Code Review alongside
              project rule files (AGENTS.md, CLAUDE.md, GEMINI.md, .cursor/rules/*,
              .github/instructions/*).
            </p>
            @for (rule of ai.userRules(); track rule.id) {
              <div class="dc-row-inline" data-testid="settings-user-rule-item">
                <label class="dc-checkbox-label">
                  <input
                    type="checkbox"
                    [checked]="rule.enabled"
                    (change)="toggleUserRule(rule.id)"
                  />
                  <strong>{{ rule.title }}</strong>
                </label>
                @if (rule.globs.length > 0) {
                  <span class="dc-hint">globs: {{ rule.globs.join(', ') }}</span>
                }
                <button
                  type="button"
                  class="dc-btn"
                  [attr.aria-label]="'Delete user rule ' + rule.title"
                  (click)="deleteUserRule(rule.id)"
                >
                  Delete
                </button>
              </div>
            }
            @if (ai.userRules().length === 0) {
              <p class="dc-hint">No user-wide AI rules configured yet.</p>
            }
            <div class="dc-user-rule-form">
              <input
                type="text"
                class="dc-input"
                placeholder="Rule title (e.g. Strict TypeScript)"
                aria-label="New user AI rule title"
                data-testid="settings-user-rule-title"
                [value]="newRuleTitle()"
                (input)="onNewRuleTitle($event)"
              />
              <input
                type="text"
                class="dc-input"
                placeholder="Optional globs (comma-separated, e.g. **/*.ts, **/*.rs)"
                aria-label="New user AI rule globs"
                data-testid="settings-user-rule-globs"
                [value]="newRuleGlobs()"
                (input)="onNewRuleGlobs($event)"
              />
              <textarea
                rows="3"
                class="dc-input"
                placeholder="Rule instruction text..."
                aria-label="New user AI rule content"
                data-testid="settings-user-rule-content"
                [value]="newRuleContent()"
                (input)="onNewRuleContent($event)"
              ></textarea>
              <button
                type="button"
                class="dc-btn"
                data-testid="settings-user-rule-add"
                [disabled]="!newRuleTitle().trim() || !newRuleContent().trim()"
                (click)="addUserRule()"
              >
                Add User Rule
              </button>
            </div>
          </div>
        }
      </div>
      <dc-settings-collab-section [searchQuery]="searchQuery()" />
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-user-rules-box {
        display: flex;
        flex-direction: column;
        gap: 6px;
        margin-top: 8px;
        padding-top: 8px;
        border-top: 1px solid var(--dc-border-subtle);
      }
      .dc-subsection-title {
        margin: 0;
        font-size: 12px;
        font-weight: 600;
      }
      .dc-user-rule-form {
        display: flex;
        flex-direction: column;
        gap: 6px;
        max-width: 480px;
      }
    `,
  ],
})
export class SettingsToolsPageComponent implements OnInit {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  protected readonly ai = inject(AiAssistantService, { optional: true });
  readonly draft = this.store.draft;

  readonly newRuleTitle = signal<string>('');
  readonly newRuleGlobs = signal<string>('');
  readonly newRuleContent = signal<string>('');

  ngOnInit(): void {
    void this.ai?.loadUserRules();
  }

  onNewRuleTitle(event: Event): void {
    this.newRuleTitle.set((event.target as HTMLInputElement).value);
  }

  onNewRuleGlobs(event: Event): void {
    this.newRuleGlobs.set((event.target as HTMLInputElement).value);
  }

  onNewRuleContent(event: Event): void {
    this.newRuleContent.set((event.target as HTMLTextAreaElement).value);
  }

  async addUserRule(): Promise<void> {
    if (!this.ai) {
      return;
    }
    const title = this.newRuleTitle().trim();
    const content = this.newRuleContent().trim();
    if (!title || !content) {
      return;
    }
    const globs = this.newRuleGlobs()
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    const next: UserRuleEntry = {
      id: `user-rule-${Date.now()}`,
      title,
      content,
      globs,
      enabled: true,
    };
    await this.ai.saveUserRules([...this.ai.userRules(), next]);
    this.newRuleTitle.set('');
    this.newRuleGlobs.set('');
    this.newRuleContent.set('');
  }

  async toggleUserRule(ruleId: string): Promise<void> {
    if (!this.ai) {
      return;
    }
    const updated = this.ai
      .userRules()
      .map((r) => (r.id === ruleId ? { ...r, enabled: !r.enabled } : r));
    await this.ai.saveUserRules(updated);
  }

  async deleteUserRule(ruleId: string): Promise<void> {
    if (!this.ai) {
      return;
    }
    await this.ai.saveUserRules(this.ai.userRules().filter((r) => r.id !== ruleId));
  }

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onShellChange(event: Event): void {
    const defaultShell = (event.target as HTMLSelectElement).value as DefaultShellKind;
    this.store.patchLanguagesAndTools({ defaultShell });
  }
  onCursorChange(event: Event): void {
    const terminalCursorShape = (event.target as HTMLSelectElement).value as TerminalCursorShape;
    this.store.patchLanguagesAndTools({ terminalCursorShape });
  }
  onAiProviderChange(event: Event): void {
    const aiDefaultProvider = (event.target as HTMLSelectElement).value as AiProviderKind;
    this.store.patchLanguagesAndTools({ aiDefaultProvider });
  }
  onInlineAiChange(event: Event): void {
    const aiInlineCompletionEnabled = (event.target as HTMLInputElement).checked;
    this.store.patchLanguagesAndTools({ aiInlineCompletionEnabled });
  }
}
