import type {
  InstalledPackageLock as RustInstalledPackageLock,
  InstalledVsixResult as RustInstalledVsixResult,
  MarketplaceListing as RustMarketplaceListing,
  MarketplaceSearchResult as RustMarketplaceSearchResult,
  SandboxHostState as RustSandboxHostState,
  WasmSecurityProbeResult as RustWasmSecurityProbeResult,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  InstalledExtLock,
  MarketplaceBackendApi,
  MarketplaceCategory,
  MarketplaceListingItem,
  MarketplaceSortKind,
  SandboxDemoResult,
  SandboxSecurityAttackKind,
} from '@dev-commander/ide-workbench/tokens';
import { invokeCommand, isDesktopRuntime } from '../ipc';

function mapMarketplaceCategoryToRust(cat: MarketplaceCategory): string | null {
  switch (cat) {
    case 'All':
      return null;
    case 'Themes':
      return 'themes';
    case 'Icons':
      return 'icons';
    case 'Languages':
      return 'languages';
    case 'LSP':
      return 'lsp';
    case 'Linters & Formatters':
      return 'lintersAndFormatters';
    case 'Snippets':
      return 'snippets';
    case 'Git':
      return 'git';
    case 'AI & MCP':
      return 'aiAndMcp';
    case 'Tools':
      return 'tools';
    case 'Keymaps':
      return 'keymaps';
  }
}

function mapRustCategoryToUi(raw: string | undefined): Exclude<MarketplaceCategory, 'All'> {
  switch (raw) {
    case 'themes':
      return 'Themes';
    case 'icons':
      return 'Icons';
    case 'languages':
      return 'Languages';
    case 'lsp':
      return 'LSP';
    case 'lintersAndFormatters':
      return 'Linters & Formatters';
    case 'snippets':
      return 'Snippets';
    case 'git':
      return 'Git';
    case 'aiAndMcp':
      return 'AI & MCP';
    case 'keymaps':
      return 'Keymaps';
    default:
      return 'Tools';
  }
}

function mapRustLockToUi(lock: RustInstalledPackageLock): InstalledExtLock {
  return {
    listingId: lock.id,
    installedVersion: lock.version,
    previousVersion: lock.previousVersion ?? null,
    pinnedVersion: lock.pinned ? lock.version : null,
    sha256Verified: lock.sha256.length === 64,
    verifiedSha256: lock.sha256,
    grantedPermissions: [...lock.approvedPermissions],
    installedAt: new Date().toISOString(),
    autoUpdate: !lock.pinned,
  };
}

export class TauriMarketplaceBackend implements MarketplaceBackendApi {
  async searchLive(
    query: string,
    category: MarketplaceCategory,
    sortBy: MarketplaceSortKind,
  ): Promise<readonly MarketplaceListingItem[]> {
    const sortMap: Record<MarketplaceSortKind, string> = {
      relevance: 'relevance',
      downloads: 'downloads',
      rating: 'rating',
      updated: 'recentlyUpdated',
    };
    const res = await invokeCommand<RustMarketplaceSearchResult>('marketplace_search_live', {
      query: {
        query,
        category: mapMarketplaceCategoryToRust(category),
        registry: null,
        sortBy: sortMap[sortBy],
        page: 1,
        pageSize: 30,
      },
      baseUrl: null,
    });
    return res.items.map((item) => ({
      id: item.id,
      name: item.name,
      publisher: item.publisher,
      verifiedPublisher: item.verifiedPublisher,
      registry: item.registry,
      category: mapRustCategoryToUi(item.categories[0]),
      summary: item.description,
      readmeMarkdown: item.readmeMarkdown,
      latestVersion: item.version,
      downloads: item.downloads,
      rating: item.rating,
      ratingCount: 0,
      updatedAt: item.updatedAt,
      license: 'Open VSX',
      minEngine: item.engineRequirement,
      sha256: item.sha256,
      signedEd25519: item.verifiedPublisher,
      icon: 'store',
      permissions: [...item.permissions],
      contributions: [],
      versions: (item.availableVersions.length > 0 ? item.availableVersions : [item.version]).map(
        (v) => ({
          version: v,
          releasedAt: item.updatedAt,
          sha256: item.sha256,
          changelog: item.changelogMarkdown,
          minEngine: item.engineRequirement,
        }),
      ),
    }));
  }

  async listInstalledLocks(): Promise<readonly InstalledExtLock[]> {
    const locks = await invokeCommand<RustInstalledPackageLock[]>(
      'marketplace_list_installed_locks',
      {},
    );
    return locks.map(mapRustLockToUi);
  }

  async installVsix(
    packageId: string,
    version: string | undefined,
    expectedSha256: string | undefined,
    workspaceTrusted: boolean,
  ): Promise<InstalledExtLock> {
    const result = await invokeCommand<RustInstalledVsixResult>('marketplace_install_vsix', {
      request: {
        packageId,
        version: version ?? null,
        downloadUrl: null,
        expectedSha256: expectedSha256 ?? null,
        workspaceTrusted,
        approvedPermissions: [],
      },
      baseUrl: null,
    });
    return mapRustLockToUi(result.lock);
  }

  async pinPackage(packageId: string, pinned: boolean): Promise<InstalledExtLock> {
    const lock = await invokeCommand<RustInstalledPackageLock>('marketplace_pin_package', {
      packageId,
      pinned,
    });
    return mapRustLockToUi(lock);
  }

  async uninstallPackage(packageId: string): Promise<void> {
    await invokeCommand<RustInstalledPackageLock>('marketplace_uninstall_package', {
      packageId,
    });
  }

  async runSampleWasmSandbox(
    workspaceRoot: string,
    extensionId?: string,
  ): Promise<SandboxDemoResult> {
    const start = performance.now();
    const state = await invokeCommand<RustSandboxHostState>('marketplace_run_wasm_sandbox', {
      workspaceRoot,
      extensionId: extensionId ?? null,
      wasmWatOrBase64: null,
      capabilities: null,
      maxFuel: 50_000,
    });
    const dec = state.editorDecorations[0];
    return {
      extensionId: state.extensionId,
      ok: true,
      registeredCommand: state.commands[0]?.id ?? null,
      statusBarText: state.statusBarItems[0]?.text ?? null,
      editorDecoration: dec ? `${dec.filePath}:${dec.line} ${dec.message}` : null,
      fuelConsumed: state.fuelConsumed,
      fuelLimit: 50_000,
      blockedReason: null,
      durationMs: Math.max(1, Math.round(performance.now() - start)),
    };
  }

  async runWasmSecurityProbe(
    workspaceRoot: string,
    attackKind: SandboxSecurityAttackKind,
  ): Promise<SandboxDemoResult> {
    const res = await invokeCommand<RustWasmSecurityProbeResult>(
      'marketplace_run_wasm_security_probe',
      { workspaceRoot, attackKind },
    );
    return {
      extensionId: res.extensionId,
      ok: res.ok,
      registeredCommand: null,
      statusBarText: null,
      editorDecoration: null,
      fuelConsumed: res.fuelConsumed,
      fuelLimit: res.fuelLimit,
      blockedReason: res.blockedReason ?? null,
      durationMs: res.durationMs,
    };
  }

  async getExtensionDetails(
    namespace: string,
    name: string,
    version?: string | null,
  ): Promise<MarketplaceListingItem | null> {
    const details = await invokeCommand<{
      readonly listing: RustMarketplaceListing;
      readonly license?: string | null;
    } | null>('marketplace_get_extension_details', {
      namespace,
      name,
      version: version ?? null,
      baseUrl: null,
    });
    if (!details) return null;
    const item = details.listing;
    return {
      id: item.id,
      name: item.name,
      publisher: item.publisher,
      verifiedPublisher: item.verifiedPublisher,
      registry: item.registry,
      category: mapRustCategoryToUi(item.categories[0]),
      summary: item.description,
      readmeMarkdown: item.readmeMarkdown,
      latestVersion: item.version,
      downloads: item.downloads,
      rating: item.rating,
      ratingCount: 0,
      updatedAt: item.updatedAt,
      license: details.license ?? 'Open VSX',
      minEngine: item.engineRequirement,
      sha256: item.sha256,
      signedEd25519: item.verifiedPublisher,
      icon: 'store',
      permissions: [...item.permissions],
      contributions: [],
      versions: (item.availableVersions.length > 0 ? item.availableVersions : [item.version]).map(
        (v) => ({
          version: v,
          releasedAt: item.updatedAt,
          sha256: item.sha256,
          changelog: item.changelogMarkdown,
          minEngine: item.engineRequirement,
        }),
      ),
    };
  }
}

export function createMarketplaceBackend(): MarketplaceBackendApi | null {
  return isDesktopRuntime() ? new TauriMarketplaceBackend() : null;
}
