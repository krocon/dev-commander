import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  CustomLspServerSpec,
  LspRegistryServerStatus,
  ProjectLspServerEntry,
} from '../../lsp/lsp.models';
import { LspService } from '../../lsp/lsp.service';
import { SecurityCenterService } from '../../security/security-center.service';
import { PackageManagerKind, SqlDialectKind, TsServerMode } from '../settings.models';
import { SettingsStoreService } from '../settings-store.service';
import {
  SETTINGS_LANGUAGES_PAGE_STYLES,
  SettingsLspInstallFeedbackComponent,
} from './settings-lsp-install-feedback.component';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';

@Component({
  selector: 'dc-settings-languages-page',
  imports: [DcIconComponent, SettingsLspInstallFeedbackComponent],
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
        <dc-settings-lsp-install-feedback />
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
                    class="dc-btn-primary dc-btn-inline-spinner"
                    [disabled]="restrictedMode() || lsp.installingServerId() !== null"
                    [attr.aria-busy]="lsp.installingServerId() === srv.id ? 'true' : null"
                    [title]="registryInstallTitle(srv.id)"
                    (click)="pendingRegistryInstall.set(srv)"
                  >
                    @if (lsp.installingServerId() === srv.id) {
                      <dc-icon name="spinner" [size]="12" [spin]="true" />
                      <span>Installing...</span>
                    } @else {
                      <span>{{ srv.updateAvailable ? 'Update' : 'Install' }}</span>
                    }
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
  styles: [SETTINGS_PAGE_STYLES, SETTINGS_LANGUAGES_PAGE_STYLES],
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

  registryInstallTitle(serverId: string): string {
    if (this.restrictedMode()) return 'Disabled in Restricted Mode';
    const active = this.lsp.installingServerId();
    if (active === serverId) return `Installing ${serverId}...`;
    return active !== null
      ? `Wait until ${active} finishes installing`
      : 'Install into isolated IDE directory';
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
