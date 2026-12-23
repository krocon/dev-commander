import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DcIconComponent, DcIconName, ICON_REGISTRY } from '@dev-commander/ui-kit';
import {
  ExtensionDetailTab,
  ExtensionFilterTab,
  ExtensionSource,
  InstalledExtension,
  MigrationImportReport,
  MigrationPasteKind,
  SnippetContribution,
  ThemeContribution,
} from './extensions.models';
import {
  ExtensionsService,
  SAMPLE_MIGRATION_INPUTS,
  countManifestContributions,
  getPermissionDescriptor,
} from './extensions.service';

interface TokenSwatchEntry {
  readonly token: string;
  readonly value: string;
}

const FILTER_TABS: readonly { readonly id: ExtensionFilterTab; readonly label: string }[] = [
  { id: 'all', label: 'All' },
  { id: 'installed', label: 'Installed' },
  { id: 'builtIn', label: 'Built-in' },
  { id: 'disabled', label: 'Disabled' },
];

const DETAIL_TABS: readonly { readonly id: ExtensionDetailTab; readonly label: string }[] = [
  { id: 'overview', label: 'Overview' },
  { id: 'contributions', label: 'Contributions' },
  { id: 'permissions', label: 'Permissions' },
];

const PASTE_KINDS: readonly { readonly kind: MigrationPasteKind; readonly label: string }[] = [
  { kind: 'vscodeTheme', label: 'VS Code Theme JSON' },
  { kind: 'vscodeSnippets', label: 'VS Code Snippets JSON' },
  { kind: 'vscodeKeybindings', label: 'VS Code Keybindings JSON' },
  { kind: 'webstormLiveTemplates', label: 'WebStorm Live Templates XML' },
];

function resolveExtensionIcon(iconName?: string | null): DcIconName {
  if (iconName && Object.prototype.hasOwnProperty.call(ICON_REGISTRY, iconName)) {
    return iconName as DcIconName;
  }
  return 'puzzle';
}

@Component({
  selector: 'dc-extensions-panel',
  imports: [DcIconComponent],
  host: {
    class: 'dc-extensions-panel-host',
  },
  templateUrl: './extensions-panel.component.html',
  styleUrl: './extensions-panel.component.css',
})
export class ExtensionsPanelComponent {
  readonly extService = inject(ExtensionsService);

  readonly workspaceRoot = input<string>('');
  readonly autoInitialize = input<boolean>(true);
  readonly extensionToggled = output<{
    readonly extensionId: string;
    readonly enabled: boolean;
    readonly profileId: string;
  }>();
  readonly migrationApplied = output<{
    readonly extension: InstalledExtension;
    readonly report: MigrationImportReport;
  }>();

  readonly filterTabs = FILTER_TABS;
  readonly detailTabs = DETAIL_TABS;
  readonly pasteKinds = PASTE_KINDS;

  readonly installDrawerOpen = signal<boolean>(false);
  readonly localFolderPath = signal<string>('.dev-commander/extensions/team-conventions');
  readonly migrationDrawerOpen = signal<boolean>(false);
  readonly migrationMode = signal<'paste' | 'folder'>('paste');
  readonly pasteKind = signal<MigrationPasteKind>('vscodeTheme');
  readonly pasteContent = signal<string>(SAMPLE_MIGRATION_INPUTS.vscodeTheme);
  readonly migrationFolderPath = signal<string>('~/.vscode');

  readonly selectedContributionCount = computed<number>(() => {
    const ext = this.extService.selectedExtension();
    return ext ? countManifestContributions(ext.manifest.contributes) : 0;
  });

  constructor() {
    effect(() => {
      const root = this.workspaceRoot().trim() || null;
      if (this.autoInitialize()) {
        void this.extService.initialize(undefined, root);
      }
    });
  }

  extensionIcon(icon?: string | null): DcIconName {
    return resolveExtensionIcon(icon);
  }

  sourceLabel(source: ExtensionSource): string {
    switch (source) {
      case 'builtIn':
        return 'Built-in';
      case 'global':
        return 'Global';
      case 'workspace':
        return 'Workspace';
      case 'localDev':
        return 'Local Dev';
    }
  }

  contributionCount(ext: InstalledExtension): number {
    return countManifestContributions(ext.manifest.contributes);
  }

  detailTabCount(ext: InstalledExtension, tab: ExtensionDetailTab): string | null {
    switch (tab) {
      case 'overview':
        return ext.issues.length > 0 ? String(ext.issues.length) : null;
      case 'contributions':
        return String(countManifestContributions(ext.manifest.contributes));
      case 'permissions':
        return String(ext.manifest.permissions.length);
    }
  }

  permissionInfo(permission: InstalledExtension['manifest']['permissions'][number]) {
    return getPermissionDescriptor(permission);
  }

  allSnippets(ext: InstalledExtension) {
    return [...ext.manifest.contributes.snippets, ...ext.manifest.contributes.liveTemplates];
  }

  formatSnippetBody(snip: SnippetContribution): string {
    return snip.body.join('\n');
  }

  tokenEntries(tokens: Readonly<Record<string, string>>): readonly TokenSwatchEntry[] {
    return Object.entries(tokens)
      .slice(0, 14)
      .map(([token, value]) => ({ token, value }));
  }

  themePreviewSwatches(theme: ThemeContribution): readonly TokenSwatchEntry[] {
    return this.tokenEntries(theme.tokens);
  }

  toggleInstallDrawer(): void {
    this.migrationDrawerOpen.set(false);
    this.installDrawerOpen.update((v) => !v);
  }

  closeInstallDrawer(): void {
    this.installDrawerOpen.set(false);
    this.extService.clearLocalInstallPreview();
  }

  toggleMigrationDrawer(): void {
    this.installDrawerOpen.set(false);
    this.migrationDrawerOpen.update((v) => !v);
  }

  closeMigrationDrawer(): void {
    this.migrationDrawerOpen.set(false);
  }

  async onProfileChange(event: Event): Promise<void> {
    const profileId = (event.target as HTMLSelectElement).value;
    await this.extService.setProfile(profileId);
  }

  onSearchInput(event: Event): void {
    this.extService.setSearchQuery((event.target as HTMLInputElement).value);
  }

  onLocalFolderInput(event: Event): void {
    this.localFolderPath.set((event.target as HTMLInputElement).value);
  }

  async previewLocalFolder(): Promise<void> {
    await this.extService.previewLocalFolder(this.localFolderPath());
  }

  async confirmLocalInstall(): Promise<void> {
    const installed = await this.extService.confirmLocalInstall();
    if (installed) {
      this.installDrawerOpen.set(false);
    }
  }

  onPasteKindChange(event: Event): void {
    const kind = (event.target as HTMLSelectElement).value as MigrationPasteKind;
    this.pasteKind.set(kind);
    this.pasteContent.set(SAMPLE_MIGRATION_INPUTS[kind]);
    this.extService.clearMigrationState();
  }

  onPasteContentInput(event: Event): void {
    this.pasteContent.set((event.target as HTMLTextAreaElement).value);
  }

  loadMigrationSample(): void {
    this.pasteContent.set(SAMPLE_MIGRATION_INPUTS[this.pasteKind()]);
  }

  async previewPastedMigration(): Promise<void> {
    const kind = this.pasteKind();
    const label = PASTE_KINDS.find((k) => k.kind === kind)?.label ?? kind;
    await this.extService.previewMigrationPaste(kind, this.pasteContent(), label);
  }

  onMigrationFolderInput(event: Event): void {
    this.migrationFolderPath.set((event.target as HTMLInputElement).value);
  }

  async scanMigrationFolder(): Promise<void> {
    await this.extService.previewMigrationFolder(this.migrationFolderPath());
  }

  async runFolderMigrationPreview(): Promise<void> {
    await this.extService.runMigrationFolderImport(this.migrationFolderPath());
  }

  async applyMigration(): Promise<void> {
    const result = await this.extService.applyCurrentMigration();
    if (result) {
      this.migrationApplied.emit(result);
      this.migrationDrawerOpen.set(false);
    }
  }

  async onToggleExtension(extensionId: string): Promise<void> {
    const updated = await this.extService.toggleExtensionEnabled(extensionId);
    if (updated) {
      this.extensionToggled.emit({
        extensionId: updated.manifest.id,
        enabled: updated.enabled,
        profileId: this.extService.activeProfileId(),
      });
    }
  }
}
