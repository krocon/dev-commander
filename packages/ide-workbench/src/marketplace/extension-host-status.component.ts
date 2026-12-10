import { Component, inject, signal } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  ExtensionRegistrySourceDto,
  StaticRegistryPackage,
} from '../extensions/extension-host.models';
import { ExtensionHostService } from '../extensions/extension-host.service';
import { ExtensionsService } from '../extensions/extensions.service';

@Component({
  selector: 'dc-extension-host-status',
  imports: [DcIconComponent],
  template: `
    <div id="dc-extension-host-panel" class="host-root">
      @if (host.restrictedMode()) {
        <div id="dc-ext-restricted-banner" class="banner-warn" role="status">
          <dc-icon name="shield-alert" [size]="15" />
          <span>
            Restricted Mode active: WASM extension loading, activation, and installation are blocked
            (fail-closed) until this workspace is explicitly trusted.
          </span>
        </div>
      }

      <section class="card" aria-label="Install Unified Extension">
        <div class="card-head">
          <h3 class="card-title">Install Unified Extension (dc-extension.toml / .dc-ext)</h3>
          <button type="button" class="btn-sm" [disabled]="host.busy()" (click)="refreshAll()">
            <dc-icon name="refresh" [size]="12" />
            <span>Refresh Host</span>
          </button>
        </div>
        <div class="input-row">
          <input
            id="dc-ext-unified-path-input"
            type="text"
            class="text-input"
            placeholder="Path to extension folder or .dc-ext archive..."
            [value]="sourcePathDraft()"
            (input)="sourcePathDraft.set($any($event.target).value)"
          />
          <button
            id="dc-ext-unified-inspect-btn"
            type="button"
            class="btn-primary-sm"
            [disabled]="host.busy() || !sourcePathDraft().trim() || host.restrictedMode()"
            (click)="inspectAndRequestInstall()"
          >
            Review Permissions & Install
          </button>
        </div>
        @if (inspectError(); as err) {
          <p class="err-text" role="alert">{{ err }}</p>
        }
      </section>

      <section class="card" aria-label="Active WASM Component Extensions">
        <div class="card-head">
          <h3 class="card-title">
            Active WASM Component Host ({{ host.loadedExtensions().length }})
          </h3>
          <span class="meta-pill">WIT v1 · Fuel & Epoch Guarded</span>
        </div>
        @if (host.loadedExtensions().length === 0) {
          <p class="muted">No WASM extensions currently loaded in this workspace.</p>
        } @else {
          <div class="list-stack">
            @for (ext of host.loadedExtensions(); track ext.extensionId) {
              <div class="item-row" [attr.data-ext-id]="ext.extensionId">
                <div class="item-main">
                  <div class="item-title-row">
                    <span class="item-title">{{ ext.extensionId }}</span>
                    <span class="meta-pill">v{{ ext.version }}</span>
                    <span class="meta-pill" [class.pill-ok]="ext.active">
                      {{ ext.active ? 'Active' : 'Inactive' }}
                    </span>
                    <span class="meta-pill mono">Fuel: {{ ext.fuelConsumedTotal }}</span>
                  </div>
                  @if (ext.activationEvents.length > 0) {
                    <div class="muted small">Triggers: {{ ext.activationEvents.join(', ') }}</div>
                  }
                  @if (ext.lastError) {
                    <div class="err-text">{{ ext.lastError }}</div>
                  }
                </div>
                <div class="item-actions">
                  <button
                    type="button"
                    class="btn-sm"
                    [disabled]="host.busy() || !host.workspaceRoot()"
                    (click)="disableForProject(ext.extensionId)"
                  >
                    Disable for Project
                  </button>
                  <button
                    type="button"
                    class="btn-sm btn-danger"
                    [disabled]="host.busy()"
                    (click)="uninstallExtension(ext.extensionId)"
                  >
                    Uninstall
                  </button>
                </div>
              </div>
            }
          </div>
        }
      </section>

      @if (host.disabledForActiveWorkspace().length > 0) {
        <section class="card" aria-label="Extensions Disabled for This Project">
          <div class="card-head">
            <h3 class="card-title">
              Disabled for This Project ({{ host.disabledForActiveWorkspace().length }})
            </h3>
            <span class="meta-pill">Project Override</span>
          </div>
          <div class="list-stack">
            @for (extId of host.disabledForActiveWorkspace(); track extId) {
              <div class="item-row" [attr.data-disabled-ext-id]="extId">
                <div class="item-main">
                  <span class="item-title mono">{{ extId }}</span>
                  <span class="muted small">Disabled specifically for the active workspace</span>
                </div>
                <div class="item-actions">
                  <button
                    type="button"
                    class="btn-primary-sm"
                    [disabled]="host.busy() || !host.workspaceRoot() || host.restrictedMode()"
                    (click)="enableForProject(extId)"
                  >
                    Enable for Project
                  </button>
                </div>
              </div>
            }
          </div>
        </section>
      }

      <section class="card" aria-label="Live Extension Commands and Contributions">
        <h3 class="card-title">
          Live Contributions ({{ host.commands().length }} commands ·
          {{ host.statusBarItems().length }} status · {{ host.diagnostics().length }} diagnostics ·
          {{ host.chatSlashCommands().length }} chat)
        </h3>
        @if (host.commands().length > 0) {
          <div class="list-stack">
            @for (cmd of host.commands(); track cmd.id) {
              <div class="item-row">
                <div class="item-main">
                  <span class="item-title">{{ cmd.title }}</span>
                  <span class="muted small mono">{{ cmd.id }} ({{ cmd.extensionId }})</span>
                </div>
                <button
                  type="button"
                  class="btn-sm"
                  [disabled]="host.restrictedMode()"
                  (click)="runCommand(cmd.id)"
                >
                  Run
                </button>
              </div>
            }
          </div>
        } @else {
          <p class="muted">No dynamic commands registered by active WASM extensions.</p>
        }
      </section>

      <section class="card" aria-label="Static and Private Registries">
        <div class="card-head">
          <h3 class="card-title">Static & Private Extension Registries</h3>
        </div>
        <div class="input-row">
          <input
            type="text"
            class="text-input"
            placeholder="Static registry local path or https://.../index.json"
            [value]="registryUrlDraft()"
            (input)="registryUrlDraft.set($any($event.target).value)"
          />
          <button
            type="button"
            class="btn-sm"
            [disabled]="host.busy() || !registryUrlDraft().trim() || host.restrictedMode()"
            (click)="addAndLoadRegistry()"
          >
            Add & Load Index
          </button>
        </div>

        <div class="list-stack">
          @for (src of host.registrySources(); track src.id) {
            <div class="item-row">
              <div class="item-main">
                <span class="item-title">{{ src.name }}</span>
                <span class="muted small mono">{{ src.kind }} · {{ src.baseUrl }}</span>
              </div>
              @if (src.kind !== 'openVsx') {
                <button
                  type="button"
                  class="btn-sm"
                  [disabled]="host.busy() || host.restrictedMode()"
                  (click)="loadStaticIndex(src.baseUrl)"
                >
                  Browse
                </button>
              }
            </div>
          }
        </div>

        @if (host.staticIndex(); as idx) {
          <div class="sub-box">
            <div class="item-title">
              {{ idx.name }} ({{ idx.packages.length }} packages · SHA-256 verified)
            </div>
            @for (pkg of idx.packages; track pkg.id) {
              <div class="item-row">
                <div class="item-main">
                  <span class="item-title">{{ pkg.name }} v{{ pkg.latestVersion }}</span>
                  <span class="muted small">{{ pkg.description }}</span>
                </div>
                <button
                  type="button"
                  class="btn-primary-sm"
                  [disabled]="host.busy() || host.restrictedMode()"
                  (click)="requestStaticInstall(idx.registryId, pkg)"
                >
                  Install
                </button>
              </div>
            }
          </div>
        }
      </section>

      @if (host.workspaceRecommendations().recommendations.length > 0) {
        <section class="card" aria-label="Workspace Recommendations">
          <h3 class="card-title">
            Workspace Recommendations ({{ host.workspaceRecommendations().sources.join(', ') }})
          </h3>
          <div class="pill-wrap">
            @for (recId of host.workspaceRecommendations().recommendations; track recId) {
              <span class="meta-pill mono">{{ recId }}</span>
            }
          </div>
        </section>
      }
    </div>
  `,
  styles: [
    `
      .host-root {
        display: flex;
        flex-direction: column;
        gap: 10px;
        padding: 10px;
        color: var(--dc-text);
        font-family: var(--dc-font-ui);
      }
      .banner-warn {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 8px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-warning);
        background: var(--dc-bg-surface-alt);
        color: var(--dc-warning);
        font-size: 12px;
      }
      .card {
        display: flex;
        flex-direction: column;
        gap: 8px;
        padding: 10px 12px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface);
      }
      .card-head {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
      }
      .card-title {
        margin: 0;
        font-size: 12px;
        font-weight: 600;
        color: var(--dc-text);
      }
      .input-row {
        display: flex;
        gap: 6px;
        flex-wrap: wrap;
      }
      .text-input {
        flex: 1 1 220px;
        min-width: 0;
        padding: 5px 8px;
        font-size: 12px;
        font-family: var(--dc-font-mono);
        color: var(--dc-text);
        background: var(--dc-bg-surface-alt);
        border: 1px solid var(--dc-border);
        border-radius: var(--dc-radius-sm);
      }
      .text-input:focus-visible {
        outline: none;
        box-shadow: var(--dc-focus-ring);
      }
      .btn-sm,
      .btn-primary-sm {
        display: inline-flex;
        align-items: center;
        gap: 4px;
        padding: 4px 10px;
        font-size: 12px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        cursor: pointer;
      }
      .btn-sm {
        background: var(--dc-bg-control);
        color: var(--dc-text);
      }
      .btn-sm:hover:not(:disabled) {
        background: var(--dc-bg-control-hover);
      }
      .btn-primary-sm {
        background: var(--dc-accent);
        color: var(--dc-accent-fg);
        border-color: var(--dc-accent);
        font-weight: 600;
      }
      .btn-danger {
        color: var(--dc-danger);
      }
      .btn-sm:disabled,
      .btn-primary-sm:disabled {
        opacity: 0.55;
        cursor: not-allowed;
      }
      .list-stack {
        display: flex;
        flex-direction: column;
        gap: 6px;
      }
      .item-row {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
        padding: 6px 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface-alt);
      }
      .item-main {
        display: flex;
        flex-direction: column;
        gap: 2px;
        min-width: 0;
      }
      .item-title-row {
        display: flex;
        align-items: center;
        gap: 6px;
        flex-wrap: wrap;
      }
      .item-title {
        font-size: 12px;
        font-weight: 600;
        color: var(--dc-text);
      }
      .item-actions {
        display: flex;
        gap: 6px;
        flex-shrink: 0;
      }
      .meta-pill {
        font-size: 11px;
        padding: 1px 6px;
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-control);
        color: var(--dc-text-muted);
      }
      .pill-ok {
        color: var(--dc-success);
      }
      .pill-wrap {
        display: flex;
        flex-wrap: wrap;
        gap: 6px;
      }
      .sub-box {
        display: flex;
        flex-direction: column;
        gap: 6px;
        padding-top: 6px;
        border-top: 1px solid var(--dc-border-subtle);
      }
      .muted {
        margin: 0;
        font-size: 12px;
        color: var(--dc-text-muted);
      }
      .small {
        font-size: 11px;
      }
      .mono {
        font-family: var(--dc-font-mono);
      }
      .err-text {
        margin: 0;
        font-size: 12px;
        color: var(--dc-danger);
      }
    `,
  ],
})
export class ExtensionHostStatusComponent {
  protected readonly host = inject(ExtensionHostService);
  private readonly extensionsService = inject(ExtensionsService);

  protected readonly sourcePathDraft = signal('');
  protected readonly registryUrlDraft = signal('');
  protected readonly inspectError = signal<string | null>(null);
  private lastLoadedStaticUrl = '';

  protected async refreshAll(): Promise<void> {
    await this.host.refreshSnapshot();
    await this.host.refreshRegistrySources();
  }

  protected async inspectAndRequestInstall(): Promise<void> {
    const path = this.sourcePathDraft().trim();
    if (!path) {
      return;
    }
    this.inspectError.set(null);
    try {
      const preview = await this.extensionsService.previewLocalFolder(path);
      if (!preview) {
        this.inspectError.set('Unable to read dc-extension.toml / dc-extension.json at path.');
        return;
      }
      if (!preview.valid) {
        const details = preview.issues
          .map((i) => i.message)
          .filter(Boolean)
          .join('; ');
        this.inspectError.set(
          details || 'Invalid extension manifest or unsupported .dc-ext archive.',
        );
        return;
      }
      const m = preview.manifest;
      const summary: string[] = [];
      if (m.contributes.commands.length > 0)
        summary.push(`${m.contributes.commands.length} commands`);
      if (m.contributes.languagePacks?.length) {
        summary.push(`${m.contributes.languagePacks.length} language packs`);
      }
      if (m.contributes.languageServers.length > 0) {
        summary.push(`${m.contributes.languageServers.length} LSP servers`);
      }
      if (m.contributes.testRunners?.length) {
        summary.push(`${m.contributes.testRunners.length} test runners`);
      }
      if (m.contributes.chatSlashCommands?.length) {
        summary.push(`${m.contributes.chatSlashCommands.length} chat commands`);
      }
      this.host.requestInstallApproval({
        mode: 'local',
        title: m.name,
        extensionId: m.id,
        version: m.version,
        publisher: m.publisher,
        description: m.description,
        sourcePath: path,
        permissions: m.permissions,
        allowedNetworkHosts: m.allowedNetworkHosts ?? [],
        allowedProcesses: m.allowedProcesses ?? [],
        contributionsSummary: summary,
        hasWasm: Boolean(m.wasm),
        sha256: m.wasm?.sha256 ?? null,
        manifest: m,
      });
    } catch (err) {
      this.inspectError.set(err instanceof Error ? err.message : String(err));
    }
  }

  protected async runCommand(commandId: string): Promise<void> {
    await this.host.executeCommand(commandId);
  }

  protected async disableForProject(extensionId: string): Promise<void> {
    await this.host.setWorkspaceDisabled(extensionId, true);
  }

  protected async enableForProject(extensionId: string): Promise<void> {
    await this.host.setWorkspaceDisabled(extensionId, false);
  }

  protected async uninstallExtension(extensionId: string): Promise<void> {
    await this.extensionsService.uninstallExtension(extensionId);
    await this.host.refreshSnapshot();
  }

  protected async addAndLoadRegistry(): Promise<void> {
    const baseUrl = this.registryUrlDraft().trim();
    if (!baseUrl) {
      return;
    }
    const existing = this.host.registrySources();
    const id = `static-${Date.now()}`;
    const next: ExtensionRegistrySourceDto[] = [
      ...existing,
      {
        id,
        name: baseUrl.split('/').filter(Boolean).pop() ?? 'Custom Static Registry',
        kind: 'private',
        baseUrl,
        enabled: true,
        authKeyringKey: null,
      },
    ];
    await this.host.saveRegistrySources(next);
    this.registryUrlDraft.set('');
    await this.loadStaticIndex(baseUrl);
  }

  protected async loadStaticIndex(baseUrl: string): Promise<void> {
    this.lastLoadedStaticUrl = baseUrl;
    await this.host.fetchStaticRegistryIndex(baseUrl);
  }

  protected requestStaticInstall(_registryId: string, pkg: StaticRegistryPackage): void {
    const latest = pkg.releases.find((r) => r.version === pkg.latestVersion) ?? pkg.releases[0];
    this.host.requestInstallApproval({
      mode: 'staticRegistry',
      title: pkg.name,
      extensionId: pkg.id,
      version: pkg.latestVersion,
      publisher: pkg.publisher,
      description: pkg.description,
      registryBaseUrl: this.lastLoadedStaticUrl,
      permissions: pkg.permissions,
      allowedNetworkHosts: [],
      allowedProcesses: [],
      contributionsSummary: pkg.contributionsSummary,
      hasWasm: pkg.hasWasm,
      sha256: latest?.sha256 ?? null,
    });
  }
}
