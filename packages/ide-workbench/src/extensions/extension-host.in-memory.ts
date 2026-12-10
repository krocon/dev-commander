import type {
  ExtensionPermission,
  ExtensionRegistryState,
  InstalledExtension,
} from './extensions.models';
import {
  EMPTY_EXTENSION_HOST_SNAPSHOT,
  ExtensionBinaryDownloadResult,
  ExtensionChatResponseDto,
  ExtensionCodeActionDto,
  ExtensionCommandExecutionResult,
  ExtensionCompletionDto,
  ExtensionDiagnosticDto,
  ExtensionHostBackendApi,
  ExtensionHostSnapshot,
  ExtensionHoverDto,
  ExtensionRegistrySourceDto,
  StaticRegistryIndex,
  UnifiedExtensionInstallResult,
  VsixCompatibilityReport,
  WorkspaceExtensionRecommendations,
} from './extension-host.models';

/**
 * Pure browser/Vitest fallback backend used ONLY when running outside the Tauri desktop runtime.
 * Never bundled into the desktop initial chunk.
 */
export class BrowserExtensionHostFake implements ExtensionHostBackendApi {
  private snapshot: ExtensionHostSnapshot = {
    ...EMPTY_EXTENSION_HOST_SNAPSHOT,
    restrictedMode: false,
  };
  private registries: ExtensionRegistrySourceDto[] = [
    {
      id: 'open-vsx',
      name: 'Open VSX Registry (Declarative VSIX)',
      kind: 'openVsx',
      baseUrl: 'https://open-vsx.org/api',
      enabled: true,
      authKeyringKey: null,
    },
  ];
  private disabledByWorkspace: Record<string, string[]> = {};

  async installUnified(
    sourcePath: string,
    confirmed: boolean,
    approvedPermissions: readonly ExtensionPermission[],
  ): Promise<UnifiedExtensionInstallResult> {
    if (!confirmed) {
      throw new Error('Installing an extension requires explicit user confirmation');
    }
    const id = sourcePath.includes('reference-todo-linter')
      ? 'dev-commander.reference-todo-linter'
      : `local.ext-${Date.now()}`;
    const ext: InstalledExtension = {
      manifest: {
        id,
        name: sourcePath.split(/[\\/]/).pop() ?? id,
        version: '1.0.0',
        publisher: 'dev-commander',
        description: 'Browser-mode preview extension',
        license: 'MIT',
        categories: ['Tools'],
        engines: { devCommander: '>=0.1.0' },
        permissions: [...approvedPermissions],
        activationEvents: ['onStartup'],
        contributes: {
          themes: [],
          iconThemes: [],
          keymaps: [],
          snippets: [],
          liveTemplates: [],
          languages: [],
          languageServers: [],
          mcpServers: [],
          commands: [],
          panels: [],
        },
      },
      source: 'global',
      enabled: true,
      installDir: sourcePath,
      issues: [],
      valid: true,
    };
    return {
      extension: ext,
      sha256: '0'.repeat(64),
      approvedPermissions: [...approvedPermissions],
      installedLanguagePackIds: [],
      vsixReport: null,
    };
  }

  async setWorkspaceDisabled(
    workspaceRoot: string,
    extensionId: string,
    disabled: boolean,
  ): Promise<ExtensionRegistryState> {
    const existing = new Set(this.disabledByWorkspace[workspaceRoot] ?? []);
    if (disabled) {
      existing.add(extensionId);
    } else {
      existing.delete(extensionId);
    }
    this.disabledByWorkspace[workspaceRoot] = [...existing];
    this.snapshot = {
      ...this.snapshot,
      disabledForActiveWorkspace: [...existing],
    };
    return {
      schemaVersion: 2,
      activeProfileId: 'default',
      disabledByProfile: {},
      enabledByProfile: {},
      disabledByWorkspace: { ...this.disabledByWorkspace },
      localDevPaths: [],
    };
  }

  async getHostSnapshot(workspaceRoot?: string | null): Promise<ExtensionHostSnapshot> {
    const disabled = workspaceRoot ? (this.disabledByWorkspace[workspaceRoot] ?? []) : [];
    return {
      ...this.snapshot,
      disabledForActiveWorkspace: [...disabled],
    };
  }

  async activateEvent(): Promise<ExtensionHostSnapshot> {
    return this.snapshot;
  }

  async executeCommand(commandId: string): Promise<ExtensionCommandExecutionResult> {
    return {
      ok: true,
      message: `Executed '${commandId}' (browser preview)`,
      proposedEdits: [],
    };
  }

  async analyzeDocument(): Promise<readonly ExtensionDiagnosticDto[]> {
    return [];
  }

  async provideCompletions(): Promise<readonly ExtensionCompletionDto[]> {
    return [];
  }

  async provideHover(): Promise<readonly ExtensionHoverDto[]> {
    return [];
  }

  async provideCodeActions(): Promise<readonly ExtensionCodeActionDto[]> {
    return [];
  }

  async handleChatSlashCommand(name: string): Promise<ExtensionChatResponseDto> {
    return {
      markdown: `/${name}: no active WASM extension in browser preview.`,
      proposedEdits: [],
    };
  }

  async resolveChatContext(): Promise<string> {
    return '';
  }

  async downloadVerifiedBinary(
    extensionId: string,
    serverId: string,
    _url: string,
    expectedSha256: string,
    binaryName: string,
    confirmed: boolean,
  ): Promise<ExtensionBinaryDownloadResult> {
    if (!confirmed) {
      throw new Error('Downloading a binary requires explicit user confirmation');
    }
    return {
      extensionId,
      serverId,
      binaryPath: `/browser-preview/${binaryName}`,
      sha256: expectedSha256,
      bytesDownloaded: 0,
    };
  }

  async listRegistrySources(): Promise<readonly ExtensionRegistrySourceDto[]> {
    return this.registries;
  }

  async saveRegistrySources(
    sources: readonly ExtensionRegistrySourceDto[],
  ): Promise<readonly ExtensionRegistrySourceDto[]> {
    this.registries = [...sources];
    return this.registries;
  }

  async fetchStaticRegistryIndex(baseUrl: string): Promise<StaticRegistryIndex> {
    return {
      schemaVersion: 1,
      registryId: 'browser-preview',
      name: baseUrl,
      updatedAt: new Date().toISOString(),
      packages: [],
    };
  }

  async installFromStaticRegistry(
    baseUrl: string,
    packageId: string,
    _version: string | null,
    confirmed: boolean,
    approvedPermissions: readonly ExtensionPermission[],
  ): Promise<UnifiedExtensionInstallResult> {
    return this.installUnified(`${baseUrl}/${packageId}`, confirmed, approvedPermissions);
  }

  async getWorkspaceRecommendations(): Promise<WorkspaceExtensionRecommendations> {
    return { recommendations: [], unwantedRecommendations: [], sources: [] };
  }

  async auditVsixPath(packageId: string): Promise<VsixCompatibilityReport> {
    return {
      packageId,
      hasUnexecutedCode: false,
      adoptedDeclarative: [],
      ignoredCodeParts: [],
      summary: 'Browser preview mode: VSIX inspection requires Desktop runtime.',
    };
  }
}
