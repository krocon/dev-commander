import { Component, computed, inject, output } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { ExtensionHostStatusComponent } from './extension-host-status.component';
import {
  MARKETPLACE_PANEL_TABS,
  MARKETPLACE_REGISTRY_OPTIONS,
  MARKETPLACE_SORT_OPTIONS,
  MarketplaceListingItem,
  MarketplaceRegistryKind,
  MarketplaceSortKind,
} from './marketplace.models';
import { MARKETPLACE_CATEGORIES, MarketplaceService } from './marketplace.service';
import { VsixCompatibilityBannerComponent } from './vsix-compatibility-banner.component';

@Component({
  selector: 'dc-marketplace-panel',
  imports: [DcIconComponent, ExtensionHostStatusComponent, VsixCompatibilityBannerComponent],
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
            @defer (on immediate) {
              <dc-extension-host-status />
            }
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

                @if (item.registry === 'openVsx') {
                  <dc-vsix-compatibility-banner
                    [packageId]="item.id"
                    [installed]="isInstalled(item.id)"
                  />
                }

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
  styleUrl: './marketplace-panel.component.css',
})
export class MarketplacePanelComponent {
  readonly marketplace = inject(MarketplaceService);

  readonly extensionInstalled = output<{ readonly id: string; readonly version: string }>();
  readonly sampleCommandRegistered = output<string>();

  readonly tabs = MARKETPLACE_PANEL_TABS;
  readonly categories = MARKETPLACE_CATEGORIES;
  readonly sortOptions = MARKETPLACE_SORT_OPTIONS;
  readonly registryOptions = MARKETPLACE_REGISTRY_OPTIONS;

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
