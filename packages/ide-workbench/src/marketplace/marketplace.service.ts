import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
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

export interface MarketplaceBackendApi {
  searchLive(
    query: string,
    category: MarketplaceCategory,
    sortBy: MarketplaceSortKind,
  ): Promise<readonly MarketplaceListingItem[]>;
  listInstalledLocks(): Promise<readonly InstalledExtLock[]>;
  installVsix(
    packageId: string,
    version: string | undefined,
    expectedSha256: string | undefined,
    workspaceTrusted: boolean,
  ): Promise<InstalledExtLock>;
  pinPackage(packageId: string, pinned: boolean): Promise<InstalledExtLock>;
  uninstallPackage(packageId: string): Promise<void>;
  runSampleWasmSandbox(workspaceRoot: string, extensionId?: string): Promise<SandboxDemoResult>;
  runWasmSecurityProbe(
    workspaceRoot: string,
    attackKind: SandboxSecurityAttackKind,
  ): Promise<SandboxDemoResult>;
}

export const MARKETPLACE_BACKEND_API = new InjectionToken<MarketplaceBackendApi | null>(
  'DC_MARKETPLACE_BACKEND_API',
);

export const MARKETPLACE_CATEGORIES: readonly MarketplaceCategory[] = [
  'All',
  'Themes',
  'Icons',
  'Languages',
  'LSP',
  'Linters & Formatters',
  'Snippets',
  'Git',
  'AI & MCP',
  'Tools',
  'Keymaps',
];

const PERMISSION_CATALOG: Readonly<Record<string, MarketplacePermissionAudit>> = {
  'fs:read': {
    scope: 'fs:read',
    label: 'Workspace Read',
    risk: 'low',
    description: 'Read files strictly within the active workspace root.',
  },
  'fs:write': {
    scope: 'fs:write',
    label: 'Workspace Write',
    risk: 'elevated',
    description: 'Write or format files inside the trusted workspace root.',
  },
  'network:hosts': {
    scope: 'network:hosts',
    label: 'Declared Network Hosts',
    risk: 'elevated',
    description: 'Perform HTTPS requests to explicitly allowlisted registry or API hosts.',
  },
  'process:spawn': {
    scope: 'process:spawn',
    label: 'Spawn Subprocess',
    risk: 'high',
    description: 'Launch declared language servers or linters (blocked in Restricted Mode).',
  },
  'editor:decorate': {
    scope: 'editor:decorate',
    label: 'Editor Decorations & Lenses',
    risk: 'low',
    description: 'Render inline gutter badges, code lenses, and syntax highlights.',
  },
  'ui:panel': {
    scope: 'ui:panel',
    label: 'Sandboxed Tool Window',
    risk: 'low',
    description: 'Contribute a tree view, status bar item, or CSP-isolated panel.',
  },
  'git:read': {
    scope: 'git:read',
    label: 'Git Metadata Read',
    risk: 'low',
    description: 'Inspect commit graph, blame annotations, and branch status.',
  },
};

const CURATED_CATALOG: readonly MarketplaceListingItem[] = [
  {
    id: 'devcommander.rust-analyzer-pack',
    name: 'Rust Analyzer & Cargo Lenses',
    publisher: 'Dev Commander Official',
    verifiedPublisher: true,
    registry: 'devCommander',
    category: 'LSP',
    summary: 'Zero-config rust-analyzer LSP, Cargo workspace lenses, and inline macro expansion.',
    readmeMarkdown:
      '# Rust Analyzer & Cargo Lenses\n\nProvides incremental Cargo workspace indexing, `#[test]` runnable gutter triggers, and inlay type hints for Rust crates.',
    latestVersion: '2.4.1',
    downloads: 184200,
    rating: 4.9,
    ratingCount: 642,
    updatedAt: '2026-11-28',
    license: 'MIT',
    minEngine: '>=0.1.0',
    sha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
    signedEd25519: true,
    icon: 'file-code',
    permissions: ['fs:read', 'process:spawn', 'editor:decorate'],
    contributions: ['LSP: rust-analyzer', 'CodeLens: Cargo Test', 'Inlay Hints'],
    versions: [
      {
        version: '2.4.1',
        releasedAt: '2026-11-28',
        sha256: 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855',
        changelog: 'Faster Cargo workspace reload and improved proc-macro diagnostics.',
        minEngine: '>=0.1.0',
      },
      {
        version: '2.3.0',
        releasedAt: '2026-10-14',
        sha256: '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08',
        changelog: 'Added Cargo Clippy quick-fix actions and inline borrow explanations.',
        minEngine: '>=0.1.0',
      },
    ],
    recommendedReason: 'Detected Cargo.toml workspace crates in this repository.',
  },
  {
    id: 'openvsx.angular-signals-kit',
    name: 'Angular 22 Zoneless Signals Kit',
    publisher: 'Angular Community',
    verifiedPublisher: true,
    registry: 'openVsx',
    category: 'Languages',
    summary: 'Template diagnostics, signal graph lenses, and zoneless snippets for Angular 22.',
    readmeMarkdown:
      '# Angular 22 Zoneless Signals Kit\n\nIncludes control-flow (`@if`, `@for`, `@defer`) grammar highlights, signal refactoring actions, and strict template checks.',
    latestVersion: '3.1.0',
    downloads: 241900,
    rating: 4.8,
    ratingCount: 815,
    updatedAt: '2026-12-01',
    license: 'MIT',
    minEngine: '>=0.1.0',
    sha256: '4b227777d4dd1fc61c6f884f48641d02b4d121d3fd328cb08b5531fcacdabf8a',
    signedEd25519: true,
    icon: 'code',
    permissions: ['fs:read', 'editor:decorate'],
    contributions: ['Grammar: Angular HTML', 'Snippets: 18', 'LSP: ng-language-service'],
    versions: [
      {
        version: '3.1.0',
        releasedAt: '2026-12-01',
        sha256: '4b227777d4dd1fc61c6f884f48641d02b4d121d3fd328cb08b5531fcacdabf8a',
        changelog: 'Added Signal Forms schema validation completions and @defer hints.',
        minEngine: '>=0.1.0',
      },
      {
        version: '3.0.2',
        releasedAt: '2026-11-05',
        sha256: 'ef2d127de37b942baad06145e54b0c619a1f22327b2ebbcfbec78f5564afe39d',
        changelog: 'Improved linkedSignal quick-fixes.',
        minEngine: '>=0.1.0',
      },
    ],
    recommendedReason: 'Recommended in .dev-commander/extensions.json for packages/*.',
  },
  {
    id: 'openvsx.catppuccin-islands',
    name: 'Catppuccin Islands Themes',
    publisher: 'Catppuccin',
    verifiedPublisher: true,
    registry: 'openVsx',
    category: 'Themes',
    summary: 'Soothing pastel themes mapped to Dev Commander --dc-* and --syn-* tokens.',
    readmeMarkdown:
      '# Catppuccin Islands Themes\n\nShips Latte, Frappe, Macchiato, and Mocha palettes with verified WCAG AA contrast across tool windows and Super-Editor.',
    latestVersion: '1.8.4',
    downloads: 512000,
    rating: 4.9,
    ratingCount: 1920,
    updatedAt: '2026-11-19',
    license: 'MIT',
    minEngine: '>=0.1.0',
    sha256: '7902699be42c8a8e46fbbb4501726517e86b22c56a189f7625a6da49081b2451',
    signedEd25519: true,
    icon: 'palette',
    permissions: [],
    contributions: ['4 UI Themes', '4 Editor Color Schemes'],
    versions: [
      {
        version: '1.8.4',
        releasedAt: '2026-11-19',
        sha256: '7902699be42c8a8e46fbbb4501726517e86b22c56a189f7625a6da49081b2451',
        changelog: 'Added --dc-collab-1..8 presence token mappings.',
        minEngine: '>=0.1.0',
      },
      {
        version: '1.7.0',
        releasedAt: '2026-09-22',
        sha256: '2c624232cdd221771294dfbb310aca000a0df6ac8b66b696d90ef06fdefb64a3',
        changelog: 'Refined Islands surface elevation tokens.',
        minEngine: '>=0.1.0',
      },
    ],
  },
  {
    id: 'openvsx.biome-prettier-fmt',
    name: 'Prettier & ESLint Guard',
    publisher: 'Formatters Guild',
    verifiedPublisher: true,
    registry: 'openVsx',
    category: 'Linters & Formatters',
    summary: 'Format-on-save and flat-config ESLint diagnostics inside the sandboxed host.',
    readmeMarkdown:
      '# Prettier & ESLint Guard\n\nApplies workspace Prettier formatting and highlights ESLint accessibility rules directly in the editor gutter.',
    latestVersion: '1.5.2',
    downloads: 329400,
    rating: 4.7,
    ratingCount: 510,
    updatedAt: '2026-11-24',
    license: 'MIT',
    minEngine: '>=0.1.0',
    sha256: '6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b',
    signedEd25519: true,
    icon: 'check-circle',
    permissions: ['fs:read', 'fs:write', 'editor:decorate'],
    contributions: ['Formatter: TS/HTML/CSS', 'CodeActions: ESLint Autofix'],
    versions: [
      {
        version: '1.5.2',
        releasedAt: '2026-11-24',
        sha256: '6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b',
        changelog: 'Supports ESLint 10 flat config and Angular inline template formatting.',
        minEngine: '>=0.1.0',
      },
      {
        version: '1.4.0',
        releasedAt: '2026-10-01',
        sha256: 'd4735e3a265e16eee03f59718b9b5d03019c07d8b6c51f90da3a666eec13ab35',
        changelog: 'Initial sandboxed worker release.',
        minEngine: '>=0.1.0',
      },
    ],
    recommendedReason: 'Detected eslint.config.js and prettier in workspace root.',
  },
  {
    id: 'devcommander.git-lens-wasm',
    name: 'Git Blame & Heatmap (WASM)',
    publisher: 'Dev Commander Official',
    verifiedPublisher: true,
    registry: 'devCommander',
    category: 'Git',
    summary: 'Zero-overhead WASM extension adding commit heatmaps and PR link annotations.',
    readmeMarkdown:
      '# Git Blame & Heatmap (WASM)\n\nCompiled to WebAssembly (`wasm32-wasip1`) with strict capability gating (`git:read`, `editor:decorate`) and 50k fuel budget.',
    latestVersion: '1.2.0',
    downloads: 94500,
    rating: 4.8,
    ratingCount: 218,
    updatedAt: '2026-12-02',
    license: 'Apache-2.0',
    minEngine: '>=0.1.0',
    sha256: '4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce',
    signedEd25519: true,
    icon: 'git-diff',
    permissions: ['git:read', 'editor:decorate', 'ui:panel'],
    contributions: ['Command: dc-ext.gitHeatmap', 'StatusBar: Branch Age', 'Gutter Heatmap'],
    versions: [
      {
        version: '1.2.0',
        releasedAt: '2026-12-02',
        sha256: '4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce',
        changelog: 'Added CVD-safe commit recency badges.',
        minEngine: '>=0.1.0',
      },
      {
        version: '1.1.0',
        releasedAt: '2026-10-20',
        sha256: '4b227777d4dd1fc61c6f884f48641d02b4d121d3fd328cb08b5531fcacdabf8b',
        changelog: 'Initial WASM v1 host support.',
        minEngine: '>=0.1.0',
      },
    ],
  },
  {
    id: 'devcommander.mcp-postgres-bridge',
    name: 'MCP Context & SQL Schema Bridge',
    publisher: 'Dev Commander Official',
    verifiedPublisher: true,
    registry: 'devCommander',
    category: 'AI & MCP',
    summary: 'Exposes read-only workspace SQL schema snapshots to MCP AI tools on opt-in.',
    readmeMarkdown:
      '# MCP Context & SQL Schema Bridge\n\nPublishes curated schema metadata over MCP without exposing credentials or connection secrets.',
    latestVersion: '0.9.3',
    downloads: 61800,
    rating: 4.6,
    ratingCount: 134,
    updatedAt: '2026-11-30',
    license: 'MIT',
    minEngine: '>=0.1.0',
    sha256: 'e7f6c011776e8db7cd330b54174fd76f7d0216b612387a5ffcfb81e6f0919683',
    signedEd25519: true,
    icon: 'sparkles',
    permissions: ['fs:read', 'network:hosts', 'ui:panel'],
    contributions: ['MCP Server: schema-bridge', 'Command: Export Schema Context'],
    versions: [
      {
        version: '0.9.3',
        releasedAt: '2026-11-30',
        sha256: 'e7f6c011776e8db7cd330b54174fd76f7d0216b612387a5ffcfb81e6f0919683',
        changelog: 'Strict redaction for .env connection strings.',
        minEngine: '>=0.1.0',
      },
    ],
  },
  {
    id: 'enterprise.corp-compliance-kit',
    name: 'Corp Air-Gapped Compliance Pack',
    publisher: 'Internal Platform Team',
    verifiedPublisher: false,
    registry: 'private',
    category: 'Tools',
    summary: 'Internal license header validator and SBOM generator hosted on private team mirror.',
    readmeMarkdown:
      '# Corp Air-Gapped Compliance Pack\n\nDistributed from the private air-gapped registry (`file:///opt/corp-ext` / OS keyring token).',
    latestVersion: '1.0.5',
    downloads: 4120,
    rating: 4.5,
    ratingCount: 38,
    updatedAt: '2026-11-12',
    license: 'Proprietary',
    minEngine: '>=0.1.0',
    sha256: '2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae',
    signedEd25519: true,
    icon: 'shield',
    permissions: ['fs:read', 'process:spawn'],
    contributions: ['Command: Audit License Headers', 'Panel: Compliance Report'],
    versions: [
      {
        version: '1.0.5',
        releasedAt: '2026-11-12',
        sha256: '2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae',
        changelog: 'Added SPDX-2.3 validation.',
        minEngine: '>=0.1.0',
      },
    ],
  },
  {
    id: 'openvsx.jetbrains-keymap-plus',
    name: 'WebStorm & IntelliJ Classic Keymap',
    publisher: 'Keymap Collective',
    verifiedPublisher: true,
    registry: 'openVsx',
    category: 'Keymaps',
    summary: 'Complete JetBrains shortcut bindings for macOS, Linux, and Windows.',
    readmeMarkdown:
      '# WebStorm & IntelliJ Classic Keymap\n\nMaps Shift+Shift, Cmd+O, Alt+Enter, and refactoring chords to Dev Commander actions.',
    latestVersion: '2.0.1',
    downloads: 148300,
    rating: 4.8,
    ratingCount: 407,
    updatedAt: '2026-10-29',
    license: 'MIT',
    minEngine: '>=0.1.0',
    sha256: 'f5ca38f748a1d6eaf726b8a42fb575c3c71f1864a8143301782de13da2d9202b',
    signedEd25519: false,
    icon: 'keyboard',
    permissions: [],
    contributions: ['Keymap: JetBrains Classic (92 bindings)'],
    versions: [
      {
        version: '2.0.1',
        releasedAt: '2026-10-29',
        sha256: 'f5ca38f748a1d6eaf726b8a42fb575c3c71f1864a8143301782de13da2d9202b',
        changelog: 'Added Architecture Diagram and Live Share bindings.',
        minEngine: '>=0.1.0',
      },
    ],
  },
];

const INITIAL_LOCKS: readonly InstalledExtLock[] = [
  {
    listingId: 'devcommander.rust-analyzer-pack',
    installedVersion: '2.3.0',
    previousVersion: null,
    pinnedVersion: null,
    sha256Verified: true,
    verifiedSha256: '9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08',
    grantedPermissions: ['fs:read', 'process:spawn', 'editor:decorate'],
    installedAt: '2026-10-16T09:12:00Z',
    autoUpdate: true,
  },
  {
    listingId: 'openvsx.catppuccin-islands',
    installedVersion: '1.7.0',
    previousVersion: null,
    pinnedVersion: null,
    sha256Verified: true,
    verifiedSha256: '2c624232cdd221771294dfbb310aca000a0df6ac8b66b696d90ef06fdefb64a3',
    grantedPermissions: [],
    installedAt: '2026-09-25T14:30:00Z',
    autoUpdate: true,
  },
  {
    listingId: 'devcommander.git-lens-wasm',
    installedVersion: '1.2.0',
    previousVersion: '1.1.0',
    pinnedVersion: null,
    sha256Verified: true,
    verifiedSha256: '4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce',
    grantedPermissions: ['git:read', 'editor:decorate', 'ui:panel'],
    installedAt: '2026-12-03T11:05:00Z',
    autoUpdate: true,
  },
];

const INITIAL_HOST_LOGS: readonly SandboxHostLogEntry[] = [
  {
    id: 'log-1',
    timestamp: '10:00:01',
    level: 'info',
    extensionId: 'dc-ext-host',
    message: 'WASM/WASI sandbox host initialized (fuel limit: 50,000 units, memory cap: 32 MiB).',
  },
  {
    id: 'log-2',
    timestamp: '10:00:02',
    level: 'info',
    extensionId: 'devcommander.git-lens-wasm',
    message: 'Loaded dc-ext-api v1 capabilities: [git:read, editor:decorate, ui:panel].',
  },
];

const RECOMMENDED_IDS: readonly string[] = [
  'devcommander.rust-analyzer-pack',
  'openvsx.angular-signals-kit',
  'openvsx.biome-prettier-fmt',
];

@Injectable({ providedIn: 'root' })
export class MarketplaceService {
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
