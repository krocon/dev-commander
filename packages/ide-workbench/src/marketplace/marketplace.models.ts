import { InjectionToken } from '@angular/core';
import type { DcIconName } from '@dev-commander/ui-kit';

export type MarketplaceTabId = 'discover' | 'installed' | 'updates' | 'recommended' | 'devHost';

export type MarketplaceRegistryKind = 'openVsx' | 'devCommander' | 'private';

export type MarketplaceSortKind = 'relevance' | 'downloads' | 'rating' | 'updated';

export type MarketplaceCategory =
  | 'All'
  | 'Themes'
  | 'Icons'
  | 'Languages'
  | 'LSP'
  | 'Linters & Formatters'
  | 'Snippets'
  | 'Git'
  | 'AI & MCP'
  | 'Tools'
  | 'Keymaps';

export type MarketplacePermissionRisk = 'low' | 'elevated' | 'high';

export interface MarketplacePermissionAudit {
  readonly scope: string;
  readonly label: string;
  readonly risk: MarketplacePermissionRisk;
  readonly description: string;
}

export interface MarketplaceVersionEntry {
  readonly version: string;
  readonly releasedAt: string;
  readonly sha256: string;
  readonly changelog: string;
  readonly minEngine: string;
}

export interface MarketplaceListingItem {
  readonly id: string;
  readonly name: string;
  readonly publisher: string;
  readonly verifiedPublisher: boolean;
  readonly registry: MarketplaceRegistryKind;
  readonly category: Exclude<MarketplaceCategory, 'All'>;
  readonly summary: string;
  readonly readmeMarkdown: string;
  readonly latestVersion: string;
  readonly downloads: number;
  readonly rating: number;
  readonly ratingCount: number;
  readonly updatedAt: string;
  readonly license: string;
  readonly minEngine: string;
  readonly sha256: string;
  readonly signedEd25519: boolean;
  readonly icon: DcIconName;
  readonly permissions: readonly string[];
  readonly contributions: readonly string[];
  readonly versions: readonly MarketplaceVersionEntry[];
  readonly recommendedReason?: string;
}

export interface InstalledExtLock {
  readonly listingId: string;
  readonly installedVersion: string;
  readonly previousVersion: string | null;
  readonly pinnedVersion: string | null;
  readonly sha256Verified: boolean;
  readonly verifiedSha256: string;
  readonly grantedPermissions: readonly string[];
  readonly installedAt: string;
  readonly autoUpdate: boolean;
}

export interface SandboxHostLogEntry {
  readonly id: string;
  readonly timestamp: string;
  readonly level: 'info' | 'warn' | 'error' | 'security';
  readonly extensionId: string;
  readonly message: string;
}

export interface SandboxDemoResult {
  readonly extensionId: string;
  readonly ok: boolean;
  readonly registeredCommand: string | null;
  readonly statusBarText: string | null;
  readonly editorDecoration: string | null;
  readonly fuelConsumed: number;
  readonly fuelLimit: number;
  readonly blockedReason: string | null;
  readonly durationMs: number;
}

export type SandboxSecurityAttackKind = 'pathEscape' | 'networkDenied' | 'fuelCutoff';

export interface MarketplaceInstallResult {
  readonly ok: boolean;
  readonly listingId: string;
  readonly version: string | null;
  readonly message: string;
}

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
