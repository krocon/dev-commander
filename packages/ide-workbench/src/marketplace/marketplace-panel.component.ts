import { Component, computed, inject, output } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  MarketplaceListingItem,
  MarketplaceRegistryKind,
  MarketplaceSortKind,
  MarketplaceTabId,
} from './marketplace.models';
import { MARKETPLACE_CATEGORIES, MarketplaceService } from './marketplace.service';

const MARKETPLACE_TABS: readonly { readonly id: MarketplaceTabId; readonly label: string }[] = [
  { id: 'discover', label: 'Discover' },
  { id: 'installed', label: 'Installed' },
  { id: 'updates', label: 'Updates' },
  { id: 'recommended', label: 'Recommended' },
  { id: 'devHost', label: 'Dev Host' },
];

const SORT_OPTIONS: readonly { readonly id: MarketplaceSortKind; readonly label: string }[] = [
  { id: 'relevance', label: 'Relevance' },
  { id: 'downloads', label: 'Downloads' },
  { id: 'rating', label: 'Rating' },
  { id: 'updated', label: 'Recently Updated' },
];

const REGISTRY_OPTIONS: readonly {
  readonly id: MarketplaceRegistryKind | 'all';
  readonly label: string;
}[] = [
  { id: 'all', label: 'All Registries' },
  { id: 'openVsx', label: 'Open VSX' },
  { id: 'devCommander', label: 'Dev Commander' },
  { id: 'private', label: 'Private' },
];

@Component({
  selector: 'dc-marketplace-panel',
  imports: [DcIconComponent],
  host: {
    class: 'dc-marketplace-panel-host',
  },
  template: `
    <section class="dc-mp-panel" aria-label="Extension Marketplace and Sandbox Host">
      <header class="dc-mp-header">
        <div class="dc-mp-title-group">
          <dc-icon name="store" [size]="15" tone="accent" />
          <span class="dc-mp-title">Marketplace</span>
          <span class="dc-pill">{{ marketplace.installedLocks().length }} installed</span>
        </div>

        <div class="dc-mp-actions" role="toolbar" aria-label="Marketplace controls">
          @if (marketplace.isDesktopRuntime()) {
            <span
              class="dc-trust-badge"
              [attr.title]="
                marketplace.workspaceTrusted()
                  ? 'Workspace is trusted in Security Center'
                  : 'Workspace is in Restricted Mode (manage trust in Security Center)'
              "
            >
              <dc-icon
                [name]="marketplace.workspaceTrusted() ? 'shield' : 'shield-alert'"
                [size]="13"
                [tone]="marketplace.workspaceTrusted() ? 'success' : 'warning'"
              />
              <span>{{ marketplace.workspaceTrusted() ? 'Trusted' : 'Restricted' }}</span>
            </span>
          } @else {
            <button
              type="button"
              class="dc-btn"
              [attr.aria-pressed]="marketplace.workspaceTrusted()"
              (click)="marketplace.setWorkspaceTrusted(!marketplace.workspaceTrusted())"
            >
              <dc-icon
                [name]="marketplace.workspaceTrusted() ? 'shield' : 'shield-alert'"
                [size]="13"
                [tone]="marketplace.workspaceTrusted() ? 'success' : 'warning'"
              />
              <span>{{ marketplace.workspaceTrusted() ? 'Trusted' : 'Restricted' }}</span>
            </button>
          }

          @if (marketplace.updatableListings().length > 0) {
            <button type="button" class="dc-btn-primary" (click)="marketplace.updateAll()">
              <dc-icon name="download" [size]="13" />
              <span>Update All ({{ marketplace.updatableListings().length }})</span>
            </button>
          }
        </div>
      </header>

      <nav class="dc-tabs" role="tablist" aria-label="Marketplace views">
        @for (tab of tabs; track tab.id) {
          <button
            type="button"
            role="tab"
            class="dc-tab"
            [id]="'dc-mp-tab-' + tab.id"
            [class.active]="marketplace.activeTab() === tab.id"
            [attr.aria-selected]="marketplace.activeTab() === tab.id"
            [attr.aria-controls]="'dc-mp-panel-' + tab.id"
            (click)="marketplace.setActiveTab(tab.id)"
          >
            <span>{{ tab.label }}</span>
            <span class="dc-tab-count">{{ marketplace.tabCounts()[tab.id] }}</span>
          </button>
        }
      </nav>

      @if (marketplace.statusMessage(); as msg) {
        <div class="dc-status-banner" role="status" aria-live="polite">
          <dc-icon name="info" [size]="13" tone="accent" />
          <span>{{ msg }}</span>
        </div>
      }

      <div
        class="dc-mp-body"
        role="tabpanel"
        [id]="'dc-mp-panel-' + marketplace.activeTab()"
        [attr.aria-labelledby]="'dc-mp-tab-' + marketplace.activeTab()"
      >
        @if (marketplace.activeTab() === 'devHost') {
          <div class="dc-devhost">
            <div class="dc-devhost-bar" role="toolbar" aria-label="Extension sandbox test actions">
              <button type="button" class="dc-btn-primary" (click)="runSampleExtension()">
                <dc-icon name="play" [size]="13" />
                <span>Run Sample WASM Extension</span>
              </button>
              <button
                type="button"
                class="dc-btn"
                (click)="marketplace.testSandboxSecurityGuard('pathEscape')"
              >
                <dc-icon name="shield-alert" [size]="13" tone="warning" />
                <span>Test Path Escape</span>
              </button>
              <button
                type="button"
                class="dc-btn"
                (click)="marketplace.testSandboxSecurityGuard('networkDenied')"
              >
                <dc-icon name="lock" [size]="13" tone="warning" />
                <span>Test Network Guard</span>
              </button>
              <button
                type="button"
                class="dc-btn"
                (click)="marketplace.testSandboxSecurityGuard('fuelCutoff')"
              >
                <dc-icon name="warning" [size]="13" tone="danger" />
                <span>Test Fuel Cutoff</span>
              </button>
              <button type="button" class="dc-btn" (click)="marketplace.clearHostLogs()">
                <dc-icon name="trash" [size]="13" />
                <span>Clear Logs</span>
              </button>
            </div>

            @if (marketplace.lastDemoResult(); as demo) {
              <div class="dc-card" [attr.data-tone]="demo.ok ? 'success' : 'danger'">
                <div class="dc-card-head">
                  <dc-icon
                    [name]="demo.ok ? 'check' : 'shield-alert'"
                    [size]="14"
                    [tone]="demo.ok ? 'success' : 'danger'"
                  />
                  <strong>{{ demo.extensionId }}</strong>
                  <span class="dc-pill">
                    Fuel: {{ demo.fuelConsumed }} / {{ demo.fuelLimit }} ({{ demo.durationMs }} ms)
                  </span>
                </div>
                @if (demo.ok) {
                  <div class="dc-kv-grid">
                    <span>Command:</span>
                    <code>{{ demo.registeredCommand }}</code>
                    <span>Status Bar:</span>
                    <code>{{ demo.statusBarText }}</code>
                    <span>Decoration:</span>
                    <code>{{ demo.editorDecoration }}</code>
                  </div>
                } @else {
                  <p class="dc-danger-copy">{{ demo.blockedReason }}</p>
                }
              </div>
            }

            <div class="dc-log-box" aria-label="Extension Host logs">
              @if (marketplace.hostLogs().length === 0) {
                <div class="dc-empty">No Extension Host log entries yet.</div>
              } @else {
                @for (entry of marketplace.hostLogs(); track entry.id) {
                  <div class="dc-log-line" [attr.data-level]="entry.level">
                    <span class="dc-log-time">{{ entry.timestamp }}</span>
                    <span class="dc-log-level">{{ entry.level.toUpperCase() }}</span>
                    <span class="dc-log-ext">{{ entry.extensionId }}</span>
                    <span class="dc-log-msg">{{ entry.message }}</span>
                  </div>
                }
              }
            </div>
          </div>
        } @else {
          <div class="dc-filter-controls">
            <div class="dc-search-row">
              <div class="dc-search-wrap">
                <dc-icon name="search" [size]="13" tone="muted" />
                <label class="dc-sr-only" for="dc-mp-search">Search marketplace</label>
                <input
                  id="dc-mp-search"
                  type="search"
                  class="dc-input"
                  placeholder="Search Open VSX, Dev Commander, Private..."
                  [value]="marketplace.searchQuery()"
                  (input)="onSearchInput($event)"
                />
              </div>

              <label class="dc-sr-only" for="dc-mp-registry">Registry filter</label>
              <select
                id="dc-mp-registry"
                class="dc-select"
                [value]="marketplace.selectedRegistry()"
                (change)="onRegistryChange($event)"
              >
                @for (opt of registryOptions; track opt.id) {
                  <option [value]="opt.id">{{ opt.label }}</option>
                }
              </select>

              <label class="dc-sr-only" for="dc-mp-sort">Sort listings</label>
              <select
                id="dc-mp-sort"
                class="dc-select"
                [value]="marketplace.sortBy()"
                (change)="onSortChange($event)"
              >
                @for (opt of sortOptions; track opt.id) {
                  <option [value]="opt.id">{{ opt.label }}</option>
                }
              </select>
            </div>

            <div class="dc-cat-strip" role="group" aria-label="Category filters">
              @for (cat of categories; track cat) {
                <button
                  type="button"
                  class="dc-chip"
                  [class.active]="marketplace.selectedCategory() === cat"
                  [attr.aria-pressed]="marketplace.selectedCategory() === cat"
                  (click)="marketplace.setCategory(cat)"
                >
                  {{ cat }}
                </button>
              }
            </div>

            @if (
              marketplace.activeTab() === 'recommended' &&
              marketplace.missingRecommendationsCount() > 0
            ) {
              <div class="dc-rec-banner">
                <span>
                  {{ marketplace.missingRecommendationsCount() }} workspace recommended extension(s)
                  not installed.
                </span>
                <button
                  type="button"
                  class="dc-btn-primary"
                  (click)="marketplace.installRecommended()"
                >
                  Install Recommended
                </button>
              </div>
            }
          </div>

          <div class="dc-split">
            <aside class="dc-list" role="listbox" aria-label="Marketplace extensions">
              @if (marketplace.filteredListings().length === 0) {
                <div class="dc-empty">No extensions match the current filter.</div>
              } @else {
                @for (item of marketplace.filteredListings(); track item.id) {
                  <button
                    type="button"
                    role="option"
                    class="dc-list-row"
                    [class.selected]="marketplace.selectedListing()?.id === item.id"
                    [attr.aria-selected]="marketplace.selectedListing()?.id === item.id"
                    (click)="marketplace.selectListing(item.id)"
                  >
                    <span class="dc-row-icon">
                      <dc-icon [name]="item.icon" [size]="16" tone="accent" />
                    </span>
                    <span class="dc-row-main">
                      <span class="dc-row-top">
                        <span class="dc-row-name">{{ item.name }}</span>
                        <span class="dc-pill">v{{ item.latestVersion }}</span>
                      </span>
                      <span class="dc-row-sub">
                        <span>{{ item.publisher }}</span>
                        @if (item.verifiedPublisher) {
                          <dc-icon name="shield" [size]="11" tone="success" />
                        }
                        <span class="dc-registry-tag">{{ registryLabel(item.registry) }}</span>
                      </span>
                      <span class="dc-row-metrics">
                        <span>{{ formatDownloads(item.downloads) }}</span>
                        <span>Rating {{ item.rating.toFixed(1) }}</span>
                        @if (isInstalled(item.id)) {
                          <span class="dc-installed-tag">Installed</span>
                        }
                      </span>
                    </span>
                  </button>
                }
              }
            </aside>

            <main class="dc-detail" aria-label="Extension audit and details">
              @if (marketplace.selectedListing(); as item) {
                <div class="dc-detail-head">
                  <div class="dc-detail-id">
                    <dc-icon [name]="item.icon" [size]="20" tone="accent" />
                    <div>
                      <h3 class="dc-detail-title">{{ item.name }}</h3>
                      <div class="dc-detail-sub">
                        <span>{{ item.publisher }}</span>
                        @if (item.verifiedPublisher) {
                          <span class="dc-verified-badge">
                            <dc-icon name="shield" [size]="11" tone="success" />
                            <span>Verified Publisher</span>
                          </span>
                        } @else {
                          <span class="dc-warn-badge">
                            <dc-icon name="warning" [size]="11" tone="warning" />
                            <span>Unverified Publisher</span>
                          </span>
                        }
                        <span class="dc-pill">{{ registryLabel(item.registry) }}</span>
                        <span class="dc-pill">{{ item.license }}</span>
                      </div>
                    </div>
                  </div>

                  <div class="dc-detail-actions">
                    @if (marketplace.selectedLock(); as lock) {
                      @if (
                        lock.pinnedVersion === null && lock.installedVersion !== item.latestVersion
                      ) {
                        <button type="button" class="dc-btn-primary" (click)="onUpdate(item.id)">
                          <dc-icon name="download" [size]="13" />
                          <span>Update to v{{ item.latestVersion }}</span>
                        </button>
                      }
                      <button
                        type="button"
                        class="dc-btn"
                        (click)="
                          marketplace.pinVersion(
                            item.id,
                            lock.pinnedVersion ? null : lock.installedVersion
                          )
                        "
                      >
                        <dc-icon name="lock" [size]="13" />
                        <span>{{
                          lock.pinnedVersion ? 'Unpin v' + lock.pinnedVersion : 'Pin Version'
                        }}</span>
                      </button>
                      <button
                        type="button"
                        class="dc-btn"
                        (click)="marketplace.rollbackListing(item.id)"
                      >
                        <dc-icon name="refresh" [size]="13" />
                        <span>Rollback</span>
                      </button>
                      <button
                        type="button"
                        class="dc-btn dc-btn-danger"
                        (click)="marketplace.uninstallListing(item.id)"
                      >
                        <dc-icon name="trash" [size]="13" />
                        <span>Uninstall</span>
                      </button>
                    } @else {
                      <button type="button" class="dc-btn-primary" (click)="onInstall(item)">
                        <dc-icon name="download" [size]="13" />
                        <span>Install v{{ item.latestVersion }}</span>
                      </button>
                    }
                  </div>
                </div>

                <p class="dc-summary">{{ item.summary }}</p>

                @if (item.recommendedReason) {
                  <div class="dc-meta-note">
                    <dc-icon name="info" [size]="13" tone="accent" />
                    <span>{{ item.recommendedReason }}</span>
                  </div>
                }

                <section class="dc-audit-card" aria-label="Integrity and permissions audit">
                  <div class="dc-audit-head">
                    <dc-icon name="shield" [size]="14" tone="accent" />
                    <strong>Integrity &amp; Permissions Audit</strong>
                    <span class="dc-pill">
                      {{ item.signedEd25519 ? 'Ed25519 Signed' : 'Unsigned' }}
                    </span>
                    <span class="dc-pill">Engine {{ item.minEngine }}</span>
                  </div>
                  <div class="dc-sha-row">
                    <span class="dc-muted">SHA-256:</span>
                    <code class="dc-sha-code">{{ item.sha256 }}</code>
                  </div>

                  @if (selectedPermissions().length === 0) {
                    <div class="dc-perm-safe">
                      <dc-icon name="check" [size]="13" tone="success" />
                      <span>Declarative only - requests zero host capabilities.</span>
                    </div>
                  } @else {
                    <div class="dc-perm-list">
                      @for (perm of selectedPermissions(); track perm.scope) {
                        <div class="dc-perm-row" [attr.data-risk]="perm.risk">
                          <code class="dc-perm-scope">{{ perm.scope }}</code>
                          <span class="dc-perm-label">{{ perm.label }}</span>
                          <span class="dc-perm-desc">{{ perm.description }}</span>
                        </div>
                      }
                    </div>
                  }
                </section>

                <section class="dc-contrib-box" aria-label="Contributions and versions">
                  <div class="dc-section-label">Contributions</div>
                  <div class="dc-chip-row">
                    @for (c of item.contributions; track c) {
                      <span class="dc-pill">{{ c }}</span>
                    }
                  </div>
                  <div class="dc-section-label">Version History</div>
                  @for (v of item.versions; track v.version) {
                    <div class="dc-ver-row">
                      <strong>v{{ v.version }}</strong>
                      <span class="dc-muted">{{ v.releasedAt }}</span>
                      <span>{{ v.changelog }}</span>
                    </div>
                  }
                </section>
              }
            </main>
          </div>
        }
      </div>
    </section>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .dc-mp-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-mp-header {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 6px 8px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-mp-title-group,
    .dc-mp-actions {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .dc-mp-title {
      font-weight: 600;
    }

    .dc-tabs {
      display: flex;
      gap: 2px;
      padding: 4px 8px 0;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
      flex-shrink: 0;
    }

    .dc-tab {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 5px 9px;
      min-block-size: 26px;
      border: none;
      border-bottom: 2px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      font: inherit;
      font-size: 12px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-tab.active {
      color: var(--dc-text);
      border-bottom-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-tab-count,
    .dc-pill {
      display: inline-flex;
      align-items: center;
      padding: 1px 6px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
      font-size: 11px;
    }

    .dc-trust-badge {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
      font-size: 12px;
      white-space: nowrap;
    }

    .dc-status-banner,
    .dc-rec-banner,
    .dc-meta-note {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 5px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 12px;
      flex-shrink: 0;
    }

    .dc-mp-body {
      flex: 1;
      display: flex;
      flex-direction: column;
      min-height: 0;
      overflow: hidden;
    }

    .dc-filter-controls {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      flex-shrink: 0;
    }

    .dc-search-row {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-search-wrap {
      flex: 1;
      min-width: 160px;
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 3px 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .dc-input {
      flex: 1;
      min-width: 0;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
      outline: none;
    }

    .dc-select,
    .dc-btn,
    .dc-btn-primary,
    .dc-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      min-block-size: 24px;
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
      cursor: pointer;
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

    .dc-cat-strip {
      display: flex;
      gap: 4px;
      overflow-x: auto;
      padding-bottom: 2px;
    }

    .dc-chip {
      font-size: 11px;
      border-radius: 999px;
      white-space: nowrap;
    }

    .dc-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-split {
      flex: 1;
      display: grid;
      grid-template-columns: minmax(220px, 38%) minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      min-height: 0;
      overflow: hidden;
    }

    @container (max-width: 520px) {
      .dc-split {
        grid-template-columns: minmax(0, 1fr);
        grid-template-rows: minmax(120px, 38%) minmax(0, 1fr);
      }

      .dc-list {
        border-right: none;
        border-bottom: 1px solid var(--dc-border-subtle);
      }

      .dc-search-wrap {
        min-width: 0;
      }

      .dc-log-line {
        grid-template-columns: auto auto minmax(0, 1fr);
      }

      .dc-log-line .dc-log-msg {
        grid-column: 1 / -1;
      }
    }

    .dc-list {
      border-right: 1px solid var(--dc-border-subtle);
      overflow-y: auto;
      padding: 4px;
      display: flex;
      flex-direction: column;
      gap: 3px;
    }

    .dc-list-row {
      display: flex;
      align-items: flex-start;
      gap: 8px;
      width: 100%;
      padding: 7px 8px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      font: inherit;
      cursor: pointer;
    }

    .dc-list-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-list-row.selected {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-row-icon {
      padding-top: 2px;
      flex-shrink: 0;
    }

    .dc-row-main {
      flex: 1;
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-row-top,
    .dc-row-sub,
    .dc-row-metrics {
      display: flex;
      align-items: center;
      gap: 5px;
      flex-wrap: wrap;
    }

    .dc-row-name {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-row-sub,
    .dc-row-metrics,
    .dc-muted {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-registry-tag {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      padding: 0 4px;
      border-radius: 4px;
      background: var(--dc-bg-surface-alt);
    }

    .dc-installed-tag {
      color: var(--dc-success);
      font-weight: 600;
    }

    .dc-detail {
      overflow-y: auto;
      padding: 12px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-detail-head {
      display: flex;
      align-items: flex-start;
      justify-content: space-between;
      gap: 10px;
      flex-wrap: wrap;
    }

    .dc-detail-id {
      display: flex;
      align-items: flex-start;
      gap: 8px;
    }

    .dc-detail-title {
      margin: 0;
      font-size: 14px;
      font-weight: 600;
    }

    .dc-detail-sub,
    .dc-detail-actions,
    .dc-chip-row {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
      margin-top: 3px;
    }

    .dc-verified-badge {
      display: inline-flex;
      align-items: center;
      gap: 3px;
      font-size: 11px;
      color: var(--dc-success);
      font-weight: 600;
    }

    .dc-warn-badge {
      display: inline-flex;
      align-items: center;
      gap: 3px;
      font-size: 11px;
      color: var(--dc-warning);
      font-weight: 600;
    }

    .dc-summary {
      margin: 0;
      color: var(--dc-text);
      line-height: 1.45;
    }

    .dc-audit-card,
    .dc-contrib-box,
    .dc-card {
      padding: 9px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-audit-head,
    .dc-card-head {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-sha-row {
      display: flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
      overflow: hidden;
    }

    .dc-sha-code {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dc-perm-safe {
      display: flex;
      align-items: center;
      gap: 5px;
      color: var(--dc-success);
      font-size: 12px;
    }

    .dc-perm-list {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-perm-row {
      display: grid;
      grid-template-columns: auto auto 1fr;
      gap: 6px;
      align-items: baseline;
      padding: 4px 6px;
      border-radius: 4px;
      background: var(--dc-bg-surface);
      border-left: 3px solid var(--dc-border);
      font-size: 11px;
    }

    .dc-perm-row[data-risk='elevated'] {
      border-left-color: var(--dc-warning);
    }

    .dc-perm-row[data-risk='high'] {
      border-left-color: var(--dc-danger);
    }

    .dc-perm-scope {
      font-family: var(--dc-font-mono);
      font-weight: 600;
    }

    .dc-perm-label {
      font-weight: 600;
    }

    .dc-perm-desc {
      color: var(--dc-text-muted);
    }

    .dc-section-label {
      font-size: 11px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      color: var(--dc-text-muted);
    }

    .dc-ver-row {
      display: flex;
      gap: 8px;
      font-size: 12px;
      flex-wrap: wrap;
    }

    .dc-devhost {
      flex: 1;
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 10px;
      min-height: 0;
      overflow: hidden;
    }

    .dc-devhost-bar {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
    }

    .dc-kv-grid {
      display: grid;
      grid-template-columns: auto 1fr;
      gap: 4px 10px;
      font-size: 12px;
    }

    .dc-danger-copy {
      margin: 0;
      color: var(--dc-danger);
      font-size: 12px;
      font-weight: 500;
    }

    .dc-log-box {
      flex: 1;
      overflow-y: auto;
      padding: 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-log-line {
      display: grid;
      grid-template-columns: 60px 64px 160px 1fr;
      gap: 6px;
    }

    .dc-log-line[data-level='security'] .dc-log-level {
      color: var(--dc-danger);
      font-weight: 700;
    }

    .dc-log-line[data-level='warn'] .dc-log-level {
      color: var(--dc-warning);
      font-weight: 700;
    }

    .dc-log-line[data-level='info'] .dc-log-level {
      color: var(--dc-accent);
    }

    .dc-log-time,
    .dc-log-ext {
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-empty {
      padding: 18px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    button:focus-visible,
    select:focus-visible,
    input:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
    }
  `,
})
export class MarketplacePanelComponent {
  readonly marketplace = inject(MarketplaceService);

  readonly extensionInstalled = output<{ readonly id: string; readonly version: string }>();
  readonly sampleCommandRegistered = output<string>();

  readonly tabs = MARKETPLACE_TABS;
  readonly categories = MARKETPLACE_CATEGORIES;
  readonly sortOptions = SORT_OPTIONS;
  readonly registryOptions = REGISTRY_OPTIONS;

  readonly selectedPermissions = computed(() => {
    const item = this.marketplace.selectedListing();
    return item ? this.marketplace.describePermissions(item.permissions) : [];
  });

  isInstalled(listingId: string): boolean {
    return this.marketplace.getLock(listingId) !== null;
  }

  registryLabel(kind: MarketplaceRegistryKind): string {
    switch (kind) {
      case 'openVsx':
        return 'Open VSX';
      case 'devCommander':
        return 'Dev Commander';
      case 'private':
        return 'Private';
    }
  }

  formatDownloads(count: number): string {
    if (count >= 1000) {
      return `${(count / 1000).toFixed(1)}k installs`;
    }
    return `${count} installs`;
  }

  onSearchInput(event: Event): void {
    this.marketplace.setSearchQuery((event.target as HTMLInputElement).value);
  }

  onRegistryChange(event: Event): void {
    this.marketplace.setRegistryFilter(
      (event.target as HTMLSelectElement).value as MarketplaceRegistryKind | 'all',
    );
  }

  onSortChange(event: Event): void {
    this.marketplace.setSortBy((event.target as HTMLSelectElement).value as MarketplaceSortKind);
  }

  onInstall(item: MarketplaceListingItem): void {
    const res = this.marketplace.installListing(item.id);
    if (res.ok && res.version) {
      this.extensionInstalled.emit({ id: item.id, version: res.version });
    }
  }

  onUpdate(listingId: string): void {
    const res = this.marketplace.updateListing(listingId);
    if (res.ok && res.version) {
      this.extensionInstalled.emit({ id: listingId, version: res.version });
    }
  }

  runSampleExtension(): void {
    const res = this.marketplace.runSampleExtension();
    if (res.registeredCommand) {
      this.sampleCommandRegistered.emit(res.registeredCommand);
    }
  }
}
