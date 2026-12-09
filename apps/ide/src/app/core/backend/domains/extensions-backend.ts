import {
  ImportedSnippet,
  ImportedThemeTokens,
  LocalFolderInstallPreview,
  MigrationImportReport,
  MigrationPasteKind,
  BrowserExtensionsFake,
  ExtensionsBackendApi,
  InstalledExtension,
  MigrationPreviewItem,
} from '@dev-commander/ide-workbench/tokens';
import { invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriExtensionsBackend implements ExtensionsBackendApi {
  private lastWorkspaceRoot: string | null = null;

  async listExtensions(
    profileId?: string,
    workspaceRoot?: string | null,
  ): Promise<readonly InstalledExtension[]> {
    if (workspaceRoot !== undefined) {
      this.lastWorkspaceRoot = workspaceRoot?.trim() || null;
    }
    try {
      return await invokeCommand<InstalledExtension[]>('ext_discover_extensions', {
        workspaceRoot: this.lastWorkspaceRoot,
        profileId: profileId ?? 'default',
      });
    } catch {
      return [];
    }
  }

  async setExtensionEnabled(
    extensionId: string,
    enabled: boolean,
    profileId?: string,
  ): Promise<readonly InstalledExtension[]> {
    await invokeCommand<unknown>('ext_set_enabled', {
      profileId: profileId ?? 'default',
      extensionId,
      enabled,
    });
    return this.listExtensions(profileId);
  }

  async reloadExtensions(profileId?: string): Promise<readonly InstalledExtension[]> {
    return this.listExtensions(profileId);
  }

  async previewLocalFolderInstall(folderPath: string): Promise<LocalFolderInstallPreview> {
    const ext = await invokeCommand<InstalledExtension>('ext_preview_local_folder', {
      folderPath,
    });
    return {
      folderPath,
      manifest: ext.manifest,
      issues: ext.issues,
      valid: ext.valid,
    };
  }

  async installFromFolder(folderPath: string): Promise<InstalledExtension> {
    return invokeCommand<InstalledExtension>('ext_install_from_folder', {
      folderPath,
    });
  }

  async uninstallExtension(
    extensionId: string,
    profileId?: string,
  ): Promise<readonly InstalledExtension[]> {
    await invokeCommand<boolean>('ext_uninstall_extension', {
      extensionId,
    });
    return this.listExtensions(profileId);
  }

  async previewMigrationFromFolder(sourceDir: string): Promise<readonly MigrationPreviewItem[]> {
    return invokeCommand<MigrationPreviewItem[]>('ext_preview_migration', {
      sourceDir,
    });
  }

  async runMigrationFromFolder(
    sourceDir: string,
    selectedIds: readonly string[],
  ): Promise<MigrationImportReport> {
    return invokeCommand<MigrationImportReport>('ext_run_migration', {
      sourceDir,
      selectedIds: [...selectedIds],
    });
  }

  async previewMigrationFromText(
    kind: MigrationPasteKind,
    content: string,
    sourceLabel?: string,
  ): Promise<MigrationImportReport> {
    const label = sourceLabel ?? 'pasted';
    if (kind === 'vscodeTheme') {
      const theme = await invokeCommand<ImportedThemeTokens>('ext_import_vscode_theme', {
        jsonContent: content,
        fallbackName: label,
      });
      return {
        sourceDir: label,
        previewItems: [],
        themes: [theme],
        snippets: [],
        keybindings: [],
        keybindingConflicts: [],
        launchConfigs: [],
        taskConfigs: [],
        warnings: theme.wcagAaWarnings,
        errors: [],
      };
    }
    if (kind === 'vscodeSnippets') {
      const snippets = await invokeCommand<ImportedSnippet[]>('ext_import_vscode_snippets', {
        jsonContent: content,
        defaultLanguage: null,
      });
      return {
        sourceDir: label,
        previewItems: [],
        themes: [],
        snippets,
        keybindings: [],
        keybindingConflicts: [],
        launchConfigs: [],
        taskConfigs: [],
        warnings: [],
        errors: [],
      };
    }
    if (kind === 'webstormLiveTemplates') {
      const snippets = await invokeCommand<ImportedSnippet[]>('ext_import_webstorm_templates', {
        xmlContent: content,
        defaultLanguage: null,
      });
      return {
        sourceDir: label,
        previewItems: [],
        themes: [],
        snippets,
        keybindings: [],
        keybindingConflicts: [],
        launchConfigs: [],
        taskConfigs: [],
        warnings: [],
        errors: [],
      };
    }
    // vscodeKeybindings paste preview via direct parse fallback only when Rust has no standalone text command
    return {
      sourceDir: label,
      previewItems: [],
      themes: [],
      snippets: [],
      keybindings: [],
      keybindingConflicts: [],
      launchConfigs: [],
      taskConfigs: [],
      warnings: [
        'Import VS Code keybindings from a folder via ext_run_migration for full conflict checks.',
      ],
      errors: [],
    };
  }

  async applyMigrationReport(report: MigrationImportReport): Promise<InstalledExtension> {
    return {
      manifest: {
        id: `local.migrated-${Date.now()}`,
        name: `Migrated (${report.sourceDir})`,
        version: '0.1.0',
        publisher: 'local',
        description: `Imported ${report.themes.length} theme(s), ${report.snippets.length} snippet(s), ${report.keybindings.length} keybinding(s).`,
        license: 'MIT',
        categories: ['Themes', 'Snippets'],
        engines: { devCommander: '>=0.1.0' },
        permissions: [],
        contributes: {
          themes: report.themes.map((t) => ({
            id: t.id,
            label: t.name,
            mode: t.mode,
            tokens: t.allTokens,
          })),
          iconThemes: [],
          keymaps: [],
          snippets: report.snippets.map((s) => ({
            id: s.id,
            language: s.language,
            prefix: s.prefix,
            body: s.body,
            description: s.description,
            isPostfix: false,
            reformat: s.reformat,
          })),
          liveTemplates: [],
          languages: [],
          languageServers: [],
          mcpServers: [],
          commands: [],
          panels: [],
        },
      },
      source: 'localDev',
      enabled: true,
      issues: [],
      valid: true,
    };
  }
}

export function createExtensionsBackend(): ExtensionsBackendApi {
  return isDesktopRuntime() ? new TauriExtensionsBackend() : new BrowserExtensionsFake();
}

// ---------------------------------------------------------------------------
// Prompt 056: Security Center, Code Analysis/Indexer, Architecture Graph,
//             Productivity, and Services Panel Tauri IPC Backends
// ---------------------------------------------------------------------------
