import { Injectable, computed, inject, signal } from '@angular/core';
import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { getExtensionPermissionMeta } from './extension-permissions.meta';
import type { ExtensionHostService } from './extension-host.service';
import {
  EXTENSIONS_BACKEND_API,
  ExtensionContributes,
  ExtensionDetailTab,
  ExtensionFilterTab,
  ExtensionPermission,
  ExtensionsBackendApi,
  InstalledExtension,
  LocalFolderInstallPreview,
  MigrationImportReport,
  MigrationPasteKind,
  MigrationPreviewItem,
} from './extensions.models';
import { BrowserExtensionsFake } from './extensions.in-memory';

export type { ExtensionsBackendApi };
export {
  SAMPLE_MIGRATION_INPUTS,
  computeContrastRatio,
  convertVscodeKeybindingsJson,
  convertVscodeSnippetsJson,
  convertVscodeThemeJson,
  convertWebstormLiveTemplatesXml,
  stripJsonc,
} from './extensions-migration.converters';
export { BrowserExtensionsFake } from './extensions.in-memory';

export const DEFAULT_EXTENSION_PROFILES: readonly string[] = [
  'default',
  'rust-systems',
  'fullstack-ts',
];

export interface PermissionDescriptor {
  readonly permission: ExtensionPermission;
  readonly label: string;
  readonly risk: 'low' | 'elevated';
  readonly description: string;
}

export function getPermissionDescriptor(permission: ExtensionPermission): PermissionDescriptor {
  const meta = getExtensionPermissionMeta(permission);
  return {
    permission,
    label: meta.label,
    risk: meta.risk === 'low' ? 'low' : 'elevated',
    description: meta.description,
  };
}

export function countManifestContributions(contributes: ExtensionContributes): number {
  return (
    contributes.themes.length +
    contributes.iconThemes.length +
    contributes.keymaps.length +
    contributes.snippets.length +
    contributes.liveTemplates.length +
    contributes.languages.length +
    contributes.languageServers.length +
    contributes.mcpServers.length +
    contributes.commands.length +
    contributes.panels.length
  );
}

@Injectable({ providedIn: 'root' })
export class ExtensionsService {
  private readonly injectedApi = inject(EXTENSIONS_BACKEND_API, { optional: true });
  private readonly serviceRegistry = inject(WorkbenchServiceRegistry, { optional: true });
  private readonly api: ExtensionsBackendApi = this.injectedApi ?? new BrowserExtensionsFake();

  readonly usingBrowserFake = signal<boolean>(this.injectedApi === null);
  readonly availableProfiles = signal<readonly string[]>(DEFAULT_EXTENSION_PROFILES);
  readonly activeProfileId = signal<string>('default');
  readonly extensions = signal<readonly InstalledExtension[]>([]);
  readonly selectedExtensionId = signal<string | null>(null);
  readonly searchQuery = signal<string>('');
  readonly activeFilter = signal<ExtensionFilterTab>('all');
  readonly activeDetailTab = signal<ExtensionDetailTab>('overview');
  readonly loading = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  readonly statusMessage = signal<string | null>(null);

  readonly localInstallPreview = signal<LocalFolderInstallPreview | null>(null);
  readonly migrationPreviewItems = signal<readonly MigrationPreviewItem[]>([]);
  readonly migrationReport = signal<MigrationImportReport | null>(null);

  readonly filterCounts = computed<Readonly<Record<ExtensionFilterTab, number>>>(() => {
    const all = this.extensions();
    return {
      all: all.length,
      installed: all.filter((e) => e.source !== 'builtIn').length,
      builtIn: all.filter((e) => e.source === 'builtIn').length,
      disabled: all.filter((e) => !e.enabled).length,
    };
  });

  readonly filteredExtensions = computed<readonly InstalledExtension[]>(() => {
    const filter = this.activeFilter();
    const q = this.searchQuery().trim().toLowerCase();
    return this.extensions().filter((ext) => {
      if (filter === 'installed' && ext.source === 'builtIn') {
        return false;
      }
      if (filter === 'builtIn' && ext.source !== 'builtIn') {
        return false;
      }
      if (filter === 'disabled' && ext.enabled) {
        return false;
      }
      if (!q) {
        return true;
      }
      return (
        ext.manifest.name.toLowerCase().includes(q) ||
        ext.manifest.id.toLowerCase().includes(q) ||
        ext.manifest.publisher.toLowerCase().includes(q) ||
        ext.manifest.description.toLowerCase().includes(q) ||
        ext.manifest.categories.some((c) => c.toLowerCase().includes(q))
      );
    });
  });

  readonly selectedExtension = computed<InstalledExtension | null>(() => {
    const id = this.selectedExtensionId();
    const filtered = this.filteredExtensions();
    const all = this.extensions();
    return all.find((e) => e.manifest.id === id) ?? filtered[0] ?? all[0] ?? null;
  });

  readonly totalActiveContributions = computed<number>(() =>
    this.extensions()
      .filter((e) => e.enabled && e.valid)
      .reduce((sum, e) => sum + countManifestContributions(e.manifest.contributes), 0),
  );

  readonly workspaceRoot = signal<string | null>(null);

  setWorkspaceRoot(root?: string | null): void {
    const clean = root?.trim() || null;
    this.workspaceRoot.set(clean);
  }

  async initialize(profileId?: string, workspaceRoot?: string | null): Promise<void> {
    if (profileId) {
      this.activeProfileId.set(profileId);
    }
    if (workspaceRoot !== undefined) {
      this.workspaceRoot.set(workspaceRoot?.trim() || null);
    }
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const list = await this.api.listExtensions(this.activeProfileId(), this.workspaceRoot());
      this.extensions.set(list);
      this.ensureSelection(list);
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to load extensions');
    } finally {
      this.loading.set(false);
    }
  }

  async setProfile(profileId: string): Promise<void> {
    this.activeProfileId.set(profileId);
    this.statusMessage.set(`Switched to profile "${profileId}"`);
    await this.initialize(profileId);
  }

  setFilter(tab: ExtensionFilterTab): void {
    this.activeFilter.set(tab);
  }

  setSearchQuery(query: string): void {
    this.searchQuery.set(query);
  }

  selectExtension(extensionId: string): void {
    this.selectedExtensionId.set(extensionId);
  }

  setDetailTab(tab: ExtensionDetailTab): void {
    this.activeDetailTab.set(tab);
  }

  async toggleExtensionEnabled(extensionId: string): Promise<InstalledExtension | null> {
    const current = this.extensions().find((e) => e.manifest.id === extensionId);
    if (!current) {
      return null;
    }
    const nextEnabled = !current.enabled;
    this.errorMessage.set(null);
    try {
      const updated = await this.api.setExtensionEnabled(
        extensionId,
        nextEnabled,
        this.activeProfileId(),
      );
      this.extensions.set(updated);
      void this.serviceRegistry?.get<ExtensionHostService>('extensionHost')?.refreshSnapshot();
      const target = updated.find((e) => e.manifest.id === extensionId) ?? null;
      this.statusMessage.set(
        `${current.manifest.name} ${nextEnabled ? 'enabled' : 'disabled'} for profile "${this.activeProfileId()}".`,
      );
      return target;
    } catch (err) {
      this.errorMessage.set(
        err instanceof Error ? err.message : 'Failed to update extension state',
      );
      return null;
    }
  }

  async reload(): Promise<void> {
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const refreshed = await this.api.reloadExtensions(this.activeProfileId());
      this.extensions.set(refreshed);
      this.ensureSelection(refreshed);
      this.statusMessage.set(`Reloaded ${refreshed.length} extension(s).`);
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to reload extensions');
    } finally {
      this.loading.set(false);
    }
  }

  async previewLocalFolder(folderPath: string): Promise<LocalFolderInstallPreview | null> {
    this.errorMessage.set(null);
    try {
      const preview = await this.api.previewLocalFolderInstall(folderPath);
      this.localInstallPreview.set(preview);
      return preview;
    } catch (err) {
      this.errorMessage.set(
        err instanceof Error ? err.message : 'Failed to inspect extension folder',
      );
      return null;
    }
  }

  async confirmLocalInstall(): Promise<InstalledExtension | null> {
    const preview = this.localInstallPreview();
    if (!preview || !preview.valid) {
      return null;
    }
    this.errorMessage.set(null);
    try {
      const installed = await this.api.installFromFolder(
        preview.folderPath,
        this.activeProfileId(),
      );
      const list = await this.api.listExtensions(this.activeProfileId(), this.workspaceRoot());
      this.extensions.set(list);
      this.selectedExtensionId.set(installed.manifest.id);
      this.localInstallPreview.set(null);
      this.statusMessage.set(
        `Installed "${installed.manifest.name}" v${installed.manifest.version}.`,
      );
      return installed;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Local folder install failed');
      return null;
    }
  }

  clearLocalInstallPreview(): void {
    this.localInstallPreview.set(null);
  }

  async uninstallExtension(extensionId: string): Promise<boolean> {
    this.errorMessage.set(null);
    try {
      const list = await this.api.uninstallExtension(extensionId, this.activeProfileId());
      this.extensions.set(list);
      this.ensureSelection(list);
      void this.serviceRegistry?.get<ExtensionHostService>('extensionHost')?.refreshSnapshot();
      this.statusMessage.set(`Uninstalled extension "${extensionId}".`);
      return true;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Uninstall failed');
      return false;
    }
  }

  async previewMigrationFolder(sourceDir: string): Promise<readonly MigrationPreviewItem[]> {
    this.errorMessage.set(null);
    try {
      const items = await this.api.previewMigrationFromFolder(sourceDir);
      this.migrationPreviewItems.set(items);
      this.migrationReport.set(null);
      return items;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to scan migration folder');
      return [];
    }
  }

  toggleMigrationPreviewItem(itemId: string): void {
    this.migrationPreviewItems.update((items) =>
      items.map((item) => (item.id === itemId ? { ...item, selected: !item.selected } : item)),
    );
  }

  async runMigrationFolderImport(sourceDir: string): Promise<MigrationImportReport | null> {
    this.errorMessage.set(null);
    const selectedIds = this.migrationPreviewItems()
      .filter((item) => item.selected)
      .map((item) => item.id);
    if (selectedIds.length === 0) {
      this.errorMessage.set('Select at least one discovered item to preview.');
      return null;
    }
    try {
      const report = await this.api.runMigrationFromFolder(sourceDir, selectedIds);
      this.migrationReport.set(report);
      return report;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Migration preview failed');
      return null;
    }
  }

  async previewMigrationPaste(
    kind: MigrationPasteKind,
    content: string,
    sourceLabel?: string,
  ): Promise<MigrationImportReport | null> {
    this.errorMessage.set(null);
    try {
      const report = await this.api.previewMigrationFromText(kind, content, sourceLabel);
      this.migrationReport.set(report);
      return report;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to parse pasted config');
      return null;
    }
  }

  async applyCurrentMigration(): Promise<{
    readonly extension: InstalledExtension;
    readonly report: MigrationImportReport;
  } | null> {
    const report = this.migrationReport();
    if (!report) {
      return null;
    }
    this.errorMessage.set(null);
    try {
      const extension = await this.api.applyMigrationReport(report, this.activeProfileId());
      const list = await this.api.listExtensions(this.activeProfileId(), this.workspaceRoot());
      this.extensions.set(list);
      this.selectedExtensionId.set(extension.manifest.id);
      this.activeDetailTab.set('contributions');
      this.statusMessage.set(
        `Applied migration: ${report.themes.length} theme(s), ${report.snippets.length} snippet(s), ${report.keybindings.length} keybinding(s).`,
      );
      return { extension, report };
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to apply migration');
      return null;
    }
  }

  clearMigrationState(): void {
    this.migrationPreviewItems.set([]);
    this.migrationReport.set(null);
  }

  private ensureSelection(list: readonly InstalledExtension[]): void {
    const current = this.selectedExtensionId();
    if (!current || !list.some((e) => e.manifest.id === current)) {
      this.selectedExtensionId.set(list[0]?.manifest.id ?? null);
    }
  }
}
