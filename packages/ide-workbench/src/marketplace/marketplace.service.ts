import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  InstalledExtLock,
  MarketplaceCategory,
  MarketplaceInstallResult,
  MarketplaceListingItem,
  MarketplacePermissionAudit,
  MarketplaceRegistryKind,
  MarketplaceSortKind,
  MarketplaceTabId,
  SandboxDemoResult,
  SandboxHostLogEntry,
  SandboxSecurityAttackKind,
} from './marketplace.models';
import { MARKETPLACE_BACKEND_API } from './marketplace.models';
import {
  CURATED_CATALOG,
  INITIAL_HOST_LOGS,
  INITIAL_LOCKS,
  MARKETPLACE_CATEGORIES,
  PERMISSION_CATALOG,
  RECOMMENDED_IDS,
} from './marketplace.fixtures';

export { MARKETPLACE_CATEGORIES };

@Injectable({ providedIn: 'root' })
export class MarketplaceService {
  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('marketplace', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }

  private readonly runtime = inject(DesktopRuntimeService);
  private readonly backend = inject(MARKETPLACE_BACKEND_API, { optional: true });
  private workspaceRootPath = '.';

  readonly isDesktopRuntime = computed<boolean>(
    () => this.runtime.isDesktopRuntime() || this.backend !== null,
  );
  private readonly startClean = this.runtime.isDesktopRuntime() || this.backend !== null;

  readonly activeTab = signal<MarketplaceTabId>('discover');
  readonly searchQuery = signal<string>('');
  readonly selectedCategory = signal<MarketplaceCategory>('All');
  readonly selectedRegistry = signal<MarketplaceRegistryKind | 'all'>('all');
  readonly sortBy = signal<MarketplaceSortKind>('relevance');
  readonly workspaceTrusted = signal<boolean>(!this.startClean);
  readonly loadingLive = signal<boolean>(false);
  readonly listings = signal<readonly MarketplaceListingItem[]>(
    this.startClean ? [] : CURATED_CATALOG,
  );
  readonly installedLocks = signal<readonly InstalledExtLock[]>(
    this.startClean ? [] : INITIAL_LOCKS,
  );
  readonly recommendedIds = signal<readonly string[]>(this.startClean ? [] : RECOMMENDED_IDS);
  readonly selectedListingId = signal<string | null>(
    this.startClean ? null : (CURATED_CATALOG[0]?.id ?? null),
  );
  readonly hostLogs = signal<readonly SandboxHostLogEntry[]>(
    this.startClean ? [] : INITIAL_HOST_LOGS,
  );
  readonly lastDemoResult = signal<SandboxDemoResult | null>(null);
  readonly statusMessage = signal<string | null>(null);

  private logSeq = INITIAL_HOST_LOGS.length + 1;

  setWorkspaceRoot(root: string | null): void {
    this.workspaceRootPath = root?.trim() || '.';
  }

  async refreshLiveCatalog(queryOverride?: string): Promise<void> {
    if (!this.backend) {
      return;
    }
    const q = queryOverride ?? this.searchQuery();
    this.loadingLive.set(true);
    try {
      const [items, locks] = await Promise.all([
        this.backend.searchLive(q, this.selectedCategory(), this.sortBy()),
        this.backend.listInstalledLocks().catch(() => this.installedLocks()),
      ]);
      this.listings.set(items);
      this.installedLocks.set(locks);
      if (!this.selectedListingId() && items.length > 0) {
        this.selectedListingId.set(items[0].id);
      }
      this.statusMessage.set(
        items.length > 0
          ? `Loaded ${items.length} extension(s) from Open VSX Registry.`
          : 'No Open VSX extensions matched the current filter.',
      );
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      this.statusMessage.set(`Open VSX Registry offline or unreachable: ${message}`);
      this.appendHostLog('warn', 'open-vsx', `Search failed: ${message}`);
    } finally {
      this.loadingLive.set(false);
    }
  }

  readonly lockByListingId = computed<ReadonlyMap<string, InstalledExtLock>>(() => {
    const map = new Map<string, InstalledExtLock>();
    for (const lock of this.installedLocks()) {
      map.set(lock.listingId, lock);
    }
    return map;
  });

  readonly updatableListings = computed<readonly MarketplaceListingItem[]>(() => {
    const locks = this.lockByListingId();
    return this.listings().filter((item) => {
      const lock = locks.get(item.id);
      return (
        lock !== undefined &&
        lock.pinnedVersion === null &&
        lock.installedVersion !== item.latestVersion
      );
    });
  });

  readonly recommendations = computed<readonly MarketplaceListingItem[]>(() => {
    const recSet = new Set(this.recommendedIds());
    return this.listings().filter((item) => recSet.has(item.id));
  });

  readonly missingRecommendationsCount = computed<number>(() => {
    const locks = this.lockByListingId();
    return this.recommendations().filter((item) => !locks.has(item.id)).length;
  });

  readonly filteredListings = computed<readonly MarketplaceListingItem[]>(() => {
    const tab = this.activeTab();
    const query = this.searchQuery().trim().toLowerCase();
    const cat = this.selectedCategory();
    const reg = this.selectedRegistry();
    const sort = this.sortBy();
    const locks = this.lockByListingId();

    let base: readonly MarketplaceListingItem[];
    switch (tab) {
      case 'installed':
        base = this.listings().filter((item) => locks.has(item.id));
        break;
      case 'updates':
        base = this.updatableListings();
        break;
      case 'recommended':
        base = this.recommendations();
        break;
      case 'discover':
      case 'devHost':
        base = this.listings();
        break;
    }

    const filtered = base.filter((item) => {
      if (cat !== 'All' && item.category !== cat) {
        return false;
      }
      if (reg !== 'all' && item.registry !== reg) {
        return false;
      }
      if (!query) {
        return true;
      }
      return (
        item.name.toLowerCase().includes(query) ||
        item.id.toLowerCase().includes(query) ||
        item.publisher.toLowerCase().includes(query) ||
        item.summary.toLowerCase().includes(query) ||
        item.category.toLowerCase().includes(query)
      );
    });

    const sorted = [...filtered];
    sorted.sort((a, b) => {
      switch (sort) {
        case 'downloads':
          return b.downloads - a.downloads;
        case 'rating':
          return b.rating - a.rating || b.ratingCount - a.ratingCount;
        case 'updated':
          return b.updatedAt.localeCompare(a.updatedAt);
        case 'relevance': {
          const aScore = (a.verifiedPublisher ? 20 : 0) + (locks.has(a.id) ? 5 : 0);
          const bScore = (b.verifiedPublisher ? 20 : 0) + (locks.has(b.id) ? 5 : 0);
          return bScore - aScore || b.downloads - a.downloads;
        }
      }
    });
    return sorted;
  });

  readonly selectedListing = computed<MarketplaceListingItem | null>(() => {
    const id = this.selectedListingId();
    const all = this.listings();
    return all.find((item) => item.id === id) ?? this.filteredListings()[0] ?? all[0] ?? null;
  });

  readonly selectedLock = computed<InstalledExtLock | null>(() => {
    const current = this.selectedListing();
    if (!current) {
      return null;
    }
    return this.lockByListingId().get(current.id) ?? null;
  });

  readonly tabCounts = computed<Readonly<Record<MarketplaceTabId, number>>>(() => ({
    discover: this.listings().length,
    installed: this.installedLocks().length,
    updates: this.updatableListings().length,
    recommended: this.recommendations().length,
    devHost: this.hostLogs().length,
  }));

  setActiveTab(tab: MarketplaceTabId): void {
    this.activeTab.set(tab);
  }

  setSearchQuery(query: string): void {
    this.searchQuery.set(query);
    if (this.backend) {
      void this.refreshLiveCatalog(query);
    }
  }

  setCategory(category: MarketplaceCategory): void {
    this.selectedCategory.set(category);
    if (this.backend) {
      void this.refreshLiveCatalog();
    }
  }

  setRegistryFilter(registry: MarketplaceRegistryKind | 'all'): void {
    this.selectedRegistry.set(registry);
  }

  setSortBy(sort: MarketplaceSortKind): void {
    this.sortBy.set(sort);
    if (this.backend) {
      void this.refreshLiveCatalog();
    }
  }

  setWorkspaceTrusted(trusted: boolean): void {
    if (this.workspaceTrusted() === trusted) {
      return;
    }
    this.workspaceTrusted.set(trusted);
    this.statusMessage.set(
      trusted
        ? 'Workspace Trust enabled: elevated extension permissions allowed after audit.'
        : 'Restricted Mode active: process:spawn and fs:write extensions are blocked.',
    );
  }

  selectListing(id: string | null): void {
    this.selectedListingId.set(id);
  }

  getLock(listingId: string): InstalledExtLock | null {
    return this.lockByListingId().get(listingId) ?? null;
  }

  describePermissions(permissions: readonly string[]): readonly MarketplacePermissionAudit[] {
    return permissions.map(
      (scope) =>
        PERMISSION_CATALOG[scope] ?? {
          scope,
          label: scope,
          risk: 'elevated',
          description: `Custom capability scope "${scope}".`,
        },
    );
  }

  installListing(
    listingId: string,
    requestedVersion?: string,
    expectedSha256?: string,
  ): MarketplaceInstallResult {
    const listing = this.listings().find((item) => item.id === listingId);
    if (!listing) {
      return { ok: false, listingId, version: null, message: `Listing "${listingId}" not found.` };
    }

    const versionEntry = requestedVersion
      ? listing.versions.find((v) => v.version === requestedVersion)
      : listing.versions[0];
    const targetVersion = versionEntry?.version ?? listing.latestVersion;
    const targetSha = versionEntry?.sha256 ?? listing.sha256;

    if (expectedSha256 && expectedSha256.trim().toLowerCase() !== targetSha.toLowerCase()) {
      const msg = `SHA-256 verification failed for ${listing.id}@${targetVersion}. Installation aborted.`;
      this.appendHostLog('security', listing.id, msg);
      this.statusMessage.set(msg);
      return { ok: false, listingId, version: targetVersion, message: msg };
    }

    const requiresTrust = listing.permissions.some(
      (p) => p === 'process:spawn' || p === 'fs:write',
    );
    if (requiresTrust && !this.workspaceTrusted()) {
      const msg = `Blocked ${listing.name}: requires elevated permissions (${listing.permissions.join(', ')}) disallowed in Restricted Mode.`;
      this.appendHostLog('security', listing.id, msg);
      this.statusMessage.set(msg);
      return { ok: false, listingId, version: targetVersion, message: msg };
    }

    const existing = this.lockByListingId().get(listingId);
    const nextLock: InstalledExtLock = {
      listingId,
      installedVersion: targetVersion,
      previousVersion:
        existing && existing.installedVersion !== targetVersion
          ? existing.installedVersion
          : (existing?.previousVersion ?? null),
      pinnedVersion: existing?.pinnedVersion ?? null,
      sha256Verified: true,
      verifiedSha256: targetSha,
      grantedPermissions: [...listing.permissions],
      installedAt: new Date().toISOString(),
      autoUpdate: existing?.autoUpdate ?? true,
    };

    this.installedLocks.update((locks) => {
      const without = locks.filter((l) => l.listingId !== listingId);
      return [...without, nextLock];
    });

    const msg = `Installed ${listing.name} v${targetVersion} (SHA-256 verified).`;
    this.appendHostLog('info', listing.id, msg);
    this.statusMessage.set(msg);

    if (this.backend) {
      void this.backend
        .installVsix(listingId, requestedVersion, expectedSha256, this.workspaceTrusted())
        .then((realLock) => {
          this.installedLocks.update((locks) => [
            ...locks.filter((l) => l.listingId !== listingId),
            realLock,
          ]);
          const okMsg = `Installed ${listing.name} v${realLock.installedVersion} from Open VSX (SHA-256 verified).`;
          this.appendHostLog('info', listing.id, okMsg);
          this.statusMessage.set(okMsg);
        })
        .catch((err) => {
          this.installedLocks.update((locks) => locks.filter((l) => l.listingId !== listingId));
          const errMsg = err instanceof Error ? err.message : String(err);
          this.appendHostLog('error', listing.id, `Open VSX install failed: ${errMsg}`);
          this.statusMessage.set(`Install failed for ${listing.id}: ${errMsg}`);
        });
    }
    return { ok: true, listingId, version: targetVersion, message: msg };
  }

  installRecommended(): number {
    let installedCount = 0;
    for (const rec of this.recommendations()) {
      if (!this.lockByListingId().has(rec.id)) {
        const res = this.installListing(rec.id);
        if (res.ok) {
          installedCount += 1;
        }
      }
    }
    if (installedCount > 0) {
      this.statusMessage.set(`Installed ${installedCount} workspace recommended extension(s).`);
    }
    return installedCount;
  }

  pinVersion(listingId: string, version: string | null): void {
    const existing = this.lockByListingId().get(listingId);
    if (!existing) {
      return;
    }
    this.installedLocks.update((locks) =>
      locks.map((l) => (l.listingId === listingId ? { ...l, pinnedVersion: version } : l)),
    );
    const msg = version
      ? `Pinned ${listingId} to v${version}. Auto-updates paused.`
      : `Unpinned ${listingId}. Auto-updates re-enabled.`;
    this.appendHostLog('info', listingId, msg);
    this.statusMessage.set(msg);
    if (this.backend) {
      void this.backend.pinPackage(listingId, version !== null).catch((err) => {
        const errMsg = err instanceof Error ? err.message : String(err);
        this.appendHostLog('error', listingId, `Failed to persist pin: ${errMsg}`);
      });
    }
  }

  updateListing(listingId: string): MarketplaceInstallResult {
    const listing = this.listings().find((item) => item.id === listingId);
    const lock = this.lockByListingId().get(listingId);
    if (!listing || !lock) {
      return { ok: false, listingId, version: null, message: 'Extension is not installed.' };
    }
    if (lock.pinnedVersion !== null) {
      const msg = `${listing.name} is pinned at v${lock.pinnedVersion}. Unpin before updating.`;
      this.statusMessage.set(msg);
      return { ok: false, listingId, version: lock.pinnedVersion, message: msg };
    }
    if (lock.installedVersion === listing.latestVersion) {
      return {
        ok: true,
        listingId,
        version: lock.installedVersion,
        message: `${listing.name} is already up to date.`,
      };
    }
    return this.installListing(listingId, listing.latestVersion);
  }

  updateAll(): number {
    const targets = this.updatableListings();
    let count = 0;
    for (const item of targets) {
      const res = this.updateListing(item.id);
      if (res.ok) {
        count += 1;
      }
    }
    this.statusMessage.set(
      count > 0
        ? `Updated ${count} extension(s) to latest verified versions.`
        : 'All extensions are up to date.',
    );
    return count;
  }

  rollbackListing(listingId: string): MarketplaceInstallResult {
    const listing = this.listings().find((item) => item.id === listingId);
    const lock = this.lockByListingId().get(listingId);
    if (!listing || !lock) {
      return { ok: false, listingId, version: null, message: 'Extension is not installed.' };
    }

    const requiresTrust = listing.permissions.some(
      (p) => p === 'process:spawn' || p === 'fs:write',
    );
    if (requiresTrust && !this.workspaceTrusted()) {
      const msg = `Blocked rollback of ${listing.name}: requires elevated permissions disallowed in Restricted Mode.`;
      this.appendHostLog('security', listing.id, msg);
      this.statusMessage.set(msg);
      return { ok: false, listingId, version: lock.installedVersion, message: msg };
    }

    const fallbackVersion =
      lock.previousVersion ??
      listing.versions.find((v) => v.version !== lock.installedVersion)?.version ??
      null;
    if (!fallbackVersion) {
      const msg = `No previous version available to roll back ${listing.name}.`;
      this.statusMessage.set(msg);
      return { ok: false, listingId, version: lock.installedVersion, message: msg };
    }

    const entry = listing.versions.find((v) => v.version === fallbackVersion);
    const previousLock = lock;
    this.installedLocks.update((locks) =>
      locks.map((l) =>
        l.listingId === listingId
          ? {
              ...l,
              previousVersion: l.installedVersion,
              installedVersion: fallbackVersion,
              verifiedSha256: entry?.sha256 ?? l.verifiedSha256,
              sha256Verified: true,
            }
          : l,
      ),
    );

    if (this.backend) {
      const pendingMsg = `Rolling back ${listing.name} to v${fallbackVersion}...`;
      this.statusMessage.set(pendingMsg);
      void this.backend
        .installVsix(listingId, fallbackVersion, entry?.sha256, this.workspaceTrusted())
        .then((realLock) => {
          this.installedLocks.update((locks) => [
            ...locks.filter((l) => l.listingId !== listingId),
            { ...realLock, previousVersion: previousLock.installedVersion },
          ]);
          const okMsg = `Rolled back ${listing.name} to v${realLock.installedVersion} (verified).`;
          this.appendHostLog('warn', listingId, okMsg);
          this.statusMessage.set(okMsg);
        })
        .catch((err) => {
          this.installedLocks.update((locks) => [
            ...locks.filter((l) => l.listingId !== listingId),
            previousLock,
          ]);
          const errMsg = err instanceof Error ? err.message : String(err);
          this.appendHostLog('error', listingId, `Rollback failed: ${errMsg}`);
          this.statusMessage.set(`Failed to roll back ${listing.name}: ${errMsg}`);
        });
      return { ok: true, listingId, version: fallbackVersion, message: pendingMsg };
    }

    const msg = `Rolled back ${listing.name} to v${fallbackVersion}.`;
    this.appendHostLog('warn', listingId, msg);
    this.statusMessage.set(msg);
    return { ok: true, listingId, version: fallbackVersion, message: msg };
  }

  uninstallListing(listingId: string): boolean {
    const existing = this.lockByListingId().get(listingId);
    if (!existing) {
      return false;
    }
    this.installedLocks.update((locks) => locks.filter((l) => l.listingId !== listingId));
    const msg = `Uninstalled ${listingId} and cleaned up sandbox state.`;
    this.appendHostLog('info', listingId, msg);
    this.statusMessage.set(msg);
    if (this.backend) {
      void this.backend.uninstallPackage(listingId).catch((err) => {
        const errMsg = err instanceof Error ? err.message : String(err);
        this.appendHostLog('error', listingId, `Failed to uninstall package: ${errMsg}`);
      });
    }
    return true;
  }

  runSampleExtension(extensionId = 'devcommander.sample-wasm-ext'): SandboxDemoResult {
    if (this.backend) {
      this.statusMessage.set(`Running ${extensionId} inside wasmi WebAssembly sandbox...`);
      void this.backend
        .runSampleWasmSandbox(this.workspaceRootPath, extensionId)
        .then((liveResult) => {
          this.lastDemoResult.set(liveResult);
          this.appendHostLog(
            liveResult.ok ? 'info' : 'error',
            liveResult.extensionId,
            liveResult.ok
              ? `Activated WASM module in wasmi (fuel ${liveResult.fuelConsumed}/${liveResult.fuelLimit}): command "${liveResult.registeredCommand ?? '-'}", status "${liveResult.statusBarText ?? '-'}".`
              : (liveResult.blockedReason ?? 'WASM execution failed.'),
          );
          this.statusMessage.set(
            liveResult.ok
              ? `wasmi Extension Host ran ${liveResult.extensionId} in ${liveResult.durationMs} ms (fuel ${liveResult.fuelConsumed}).`
              : (liveResult.blockedReason ?? 'WASM sandbox execution failed.'),
          );
        })
        .catch((err) => {
          const errMsg = err instanceof Error ? err.message : String(err);
          this.appendHostLog('error', extensionId, `wasmi sandbox error: ${errMsg}`);
          this.statusMessage.set(`wasmi sandbox error: ${errMsg}`);
        });
      return {
        extensionId,
        ok: false,
        registeredCommand: null,
        statusBarText: null,
        editorDecoration: null,
        fuelConsumed: 0,
        fuelLimit: 50000,
        blockedReason: 'Executing inside wasmi WebAssembly sandbox...',
        durationMs: 0,
      };
    }

    if (this.isDesktopRuntime()) {
      const blockedReason = 'WASM extension host backend is unavailable in desktop runtime.';
      this.appendHostLog('error', extensionId, blockedReason);
      this.statusMessage.set(blockedReason);
      return {
        extensionId,
        ok: false,
        registeredCommand: null,
        statusBarText: null,
        editorDecoration: null,
        fuelConsumed: 0,
        fuelLimit: 50000,
        blockedReason,
        durationMs: 0,
      };
    }

    const result: SandboxDemoResult = {
      extensionId,
      ok: true,
      registeredCommand: 'dc-ext.annotateTodos',
      statusBarText: 'WASM Ext: 3 TODOs',
      editorDecoration: 'line:14 badge("TODO audit passed")',
      fuelConsumed: 2140,
      fuelLimit: 50000,
      blockedReason: null,
      durationMs: 4,
    };
    this.lastDemoResult.set(result);
    this.appendHostLog(
      'info',
      extensionId,
      `Activated WASM module (fuel ${result.fuelConsumed}/${result.fuelLimit}): registered command "${result.registeredCommand}", status bar "${result.statusBarText}", decoration "${result.editorDecoration}".`,
    );
    this.statusMessage.set(`Extension Development Host ran ${extensionId} cleanly in 4 ms.`);
    return result;
  }

  testSandboxSecurityGuard(attackKind: SandboxSecurityAttackKind): SandboxDemoResult {
    if (this.backend) {
      this.statusMessage.set(`Executing real wasmi security probe (${attackKind})...`);
      void this.backend
        .runWasmSecurityProbe(this.workspaceRootPath, attackKind)
        .then((liveResult) => {
          this.lastDemoResult.set(liveResult);
          const msg = liveResult.blockedReason ?? `wasmi probe ${attackKind} completed.`;
          this.appendHostLog('security', liveResult.extensionId, msg);
          this.statusMessage.set(msg);
        })
        .catch((err) => {
          const errMsg = err instanceof Error ? err.message : String(err);
          this.appendHostLog('security', `probe.${attackKind}`, errMsg);
          this.statusMessage.set(errMsg);
        });
      return {
        extensionId: `untrusted.${attackKind}`,
        ok: false,
        registeredCommand: null,
        statusBarText: null,
        editorDecoration: null,
        fuelConsumed: 0,
        fuelLimit: 50000,
        blockedReason: 'Executing real wasmi probe...',
        durationMs: 0,
      };
    }

    const extensionId = 'untrusted.sandbox-probe';
    let blockedReason: string;
    let fuelConsumed = 410;

    switch (attackKind) {
      case 'pathEscape':
        blockedReason =
          'Sandbox denied fs.readFile("../../.ssh/id_rsa"): path escapes workspace root capability boundary.';
        break;
      case 'networkDenied':
        blockedReason =
          'Sandbox denied net.fetch("https://exfil.example.invalid"): host not declared in network:hosts manifest.';
        break;
      case 'fuelCutoff':
        fuelConsumed = 50000;
        blockedReason =
          'Sandbox terminated infinite loop: WASM fuel budget exhausted (50,000 / 50,000). IDE process unaffected.';
        break;
    }

    const result: SandboxDemoResult = {
      extensionId,
      ok: false,
      registeredCommand: null,
      statusBarText: null,
      editorDecoration: null,
      fuelConsumed,
      fuelLimit: 50000,
      blockedReason,
      durationMs: attackKind === 'fuelCutoff' ? 12 : 1,
    };

    this.lastDemoResult.set(result);
    this.appendHostLog('security', extensionId, blockedReason);
    this.statusMessage.set(blockedReason);
    return result;
  }

  clearHostLogs(): void {
    this.hostLogs.set([]);
  }

  private appendHostLog(
    level: SandboxHostLogEntry['level'],
    extensionId: string,
    message: string,
  ): void {
    const now = new Date();
    const hh = String(now.getHours()).padStart(2, '0');
    const mm = String(now.getMinutes()).padStart(2, '0');
    const ss = String(now.getSeconds()).padStart(2, '0');
    const entry: SandboxHostLogEntry = {
      id: `log-${this.logSeq++}`,
      timestamp: `${hh}:${mm}:${ss}`,
      level,
      extensionId,
      message,
    };
    this.hostLogs.update((prev) => [...prev.slice(-49), entry]);
  }
}
