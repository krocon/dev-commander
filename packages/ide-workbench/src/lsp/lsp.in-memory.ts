import {
  CustomLspServerSpec,
  CustomLspServersSnapshot,
  InstalledLanguagePackResult,
  JavaEnvironmentInfo,
  LanguagePackStatus,
  LanguagePackSuggestion,
  LspBackendApi,
  LspCodeAction,
  LspCompletionItem,
  LspCompletionList,
  LspDiagnostic,
  LspHover,
  LspInstallResult,
  LspPullDiagnosticsResult,
  LspRange,
  LspRegistryServerStatus,
  LspServerCapabilitiesSummary,
  LspServerKind,
  LspServerStatus,
  LspWorkspaceDiagnosticsResult,
  LspWorkspaceEdit,
  LspWorkspaceEditPreview,
  PythonEnvDiscoveryResult,
  RustRunnableTarget,
} from './lsp.models';
import {
  buildFallbackWorkspaceEditPreview,
  diagnosticKey,
  fileUriToPath,
  sameFsPath,
} from './lsp.service';

export class BrowserLspBackendFake implements LspBackendApi {
  private servers: LspServerStatus[] = [
    {
      kind: 'typeScript',
      name: 'vtsls (TypeScript / JS)',
      state: 'ready',
      binaryPath: '/workspace/dev-commander/node_modules/.bin/vtsls',
      workspaceRoot: '/workspace/dev-commander',
      positionEncoding: 'utf-8',
      progress: null,
      message: 'Ready',
      restartCount: 0,
    },
    {
      kind: 'angular',
      name: 'Angular Language Server',
      state: 'ready',
      binaryPath: '/workspace/dev-commander/node_modules/.bin/ngserver',
      workspaceRoot: '/workspace/dev-commander',
      positionEncoding: 'utf-16',
      progress: null,
      message: 'Ready',
      restartCount: 0,
    },
    {
      kind: 'rustAnalyzer',
      name: 'rust-analyzer',
      state: 'indexing',
      binaryPath: '~/.cargo/bin/rust-analyzer',
      workspaceRoot: '/workspace/dev-commander',
      positionEncoding: 'utf-8',
      progress: {
        token: 'cargo-check',
        title: 'Indexing crates',
        message: 'crates/dc-lsp',
        percentage: 84,
        done: false,
      },
      message: 'Indexing crates (84%)',
      restartCount: 0,
    },
  ];

  private diagnostics: LspDiagnostic[] = [
    {
      uri: 'file:///workspace/dev-commander/apps/ide/src/app/workbench.component.ts',
      range: {
        start: { line: 42, column: 15 },
        end: { line: 42, column: 30 },
      },
      severity: 'error',
      code: 'TS2322',
      source: 'ts',
      serverKind: 'typeScript',
      message: "Type 'string | undefined' is not assignable to type 'string'.",
      tags: [],
    },
    {
      uri: 'file:///workspace/dev-commander/apps/ide/src/app/workbench.component.ts',
      range: {
        start: { line: 13, column: 10 },
        end: { line: 13, column: 24 },
      },
      severity: 'warning',
      code: 'TS6133',
      source: 'ts',
      serverKind: 'typeScript',
      message: "'legacyLayoutId' is declared but its value is never read.",
      tags: ['unnecessary'],
    },
    {
      uri: 'file:///workspace/dev-commander/crates/dc-lsp/src/client.rs',
      range: {
        start: { line: 119, column: 9 },
        end: { line: 119, column: 25 },
      },
      severity: 'error',
      code: 'E0382',
      source: 'rustc',
      serverKind: 'rustAnalyzer',
      message: 'borrow of moved value: `workspace_root`',
      tags: [],
    },
    {
      uri: 'file:///workspace/dev-commander/crates/dc-lsp/src/discovery.rs',
      range: {
        start: { line: 65, column: 5 },
        end: { line: 65, column: 22 },
      },
      severity: 'warning',
      code: 'clippy::needless_borrow',
      source: 'clippy',
      serverKind: 'rustAnalyzer',
      message:
        'this expression creates a reference which is immediately dereferenced by the compiler',
      tags: [],
    },
    {
      uri: 'file:///workspace/dev-commander/packages/super-editor/src/editor.component.ts',
      range: {
        start: { line: 88, column: 3 },
        end: { line: 88, column: 19 },
      },
      severity: 'information',
      code: 'NG8107',
      source: 'angular',
      serverKind: 'angular',
      message: 'The left side of this optional chain operation does not include null or undefined.',
      tags: [],
    },
    {
      uri: 'file:///workspace/dev-commander/crates/dc-editor-core/src/frame.rs',
      range: {
        start: { line: 30, column: 13 },
        end: { line: 30, column: 29 },
      },
      severity: 'hint',
      code: 'rust-analyzer',
      source: 'rust-analyzer',
      serverKind: 'rustAnalyzer',
      message: 'Consider adding an explicit inline type annotation for clarity.',
      tags: [],
    },
  ];

  async listServerStatuses(): Promise<readonly LspServerStatus[]> {
    return [...this.servers];
  }

  async restartServer(kind: LspServerKind): Promise<LspServerStatus> {
    const existing = this.servers.find((s) => s.kind === kind);
    const updated: LspServerStatus = existing
      ? {
          ...existing,
          state: 'ready',
          progress: null,
          message: 'Restarted and ready',
          restartCount: existing.restartCount + 1,
        }
      : {
          kind,
          name: kind,
          state: 'ready',
          binaryPath: null,
          workspaceRoot: '/workspace/dev-commander',
          positionEncoding: 'utf-8',
          progress: null,
          message: 'Started',
          restartCount: 1,
        };

    this.servers = existing
      ? this.servers.map((s) => (s.kind === kind ? updated : s))
      : [...this.servers, updated];
    return updated;
  }

  async updateWorkspaceFolders(): Promise<void> {
    // Browser fallback no-op.
  }

  async setFormattingPriority(): Promise<void> {
    // Browser fallback no-op.
  }

  async getDiagnostics(uri?: string): Promise<readonly LspDiagnostic[]> {
    if (!uri) {
      return [...this.diagnostics];
    }
    return this.diagnostics.filter((d) => sameFsPath(d.uri, uri));
  }

  async pullDiagnostics(uri: string): Promise<LspPullDiagnosticsResult> {
    const diagnostics = this.diagnostics.filter((d) => sameFsPath(d.uri, uri));
    return {
      uri,
      resultId: 'browser-fake',
      unchanged: false,
      usedPullProtocol: false,
      diagnostics,
    };
  }

  async pullWorkspaceDiagnostics(): Promise<LspWorkspaceDiagnosticsResult> {
    return {
      usedPullProtocol: false,
      documents: [],
      diagnostics: [...this.diagnostics],
    };
  }

  async requestCompletion(): Promise<LspCompletionList> {
    return {
      isIncomplete: false,
      items: [
        {
          label: 'detect_language_servers',
          kind: 'function',
          labelDetails: {
            detail: '(workspace_root: &Path)',
            description: 'dc_lsp::discovery',
          },
          detail: 'fn(workspace_root: &Path) -> Vec<DetectedServer>',
          documentation: 'Detects JS/TS and Rust language servers in workspace and PATH.',
          insertText: 'detect_language_servers($1)',
          insertTextFormat: 2,
          additionalTextEdits: [],
          commitCharacters: ['('],
          serverKind: 'rustAnalyzer',
          sourceLabel: 'Rust',
        },
        {
          label: 'LspOrchestrator',
          kind: 'struct',
          labelDetails: {
            description: 'dc_lsp',
          },
          detail: 'struct dc_lsp::LspOrchestrator',
          documentation: 'Coordinates multiple active language servers per workspace.',
          insertText: 'LspOrchestrator',
          insertTextFormat: 1,
          additionalTextEdits: [],
          serverKind: 'rustAnalyzer',
          sourceLabel: 'Rust',
        },
      ],
    };
  }

  async resolveCompletionItem(_uri: string, item: LspCompletionItem): Promise<LspCompletionItem> {
    return {
      ...item,
      documentation:
        item.documentation ?? `Resolved documentation for \`${item.label}\` (${item.kind}).`,
    };
  }

  async getServerCapabilities(): Promise<LspServerCapabilitiesSummary | null> {
    return {
      positionEncoding: 'utf-8',
      completionTriggerCharacters: ['.', ':', '@', '/'],
      completionCommitCharacters: ['(', '.'],
      completionResolveProvider: true,
      signatureHelpTriggerCharacters: ['(', ','],
      signatureHelpRetriggerCharacters: [','],
      incrementalSync: true,
      saveIncludeText: false,
      supportsPullDiagnostics: true,
      supportsWorkspacePullDiagnostics: true,
      supportsFormatting: true,
      supportsSemanticTokensDelta: true,
      supportsImplementation: true,
      supportsTypeDefinition: true,
      supportsDocumentHighlight: true,
      supportsFoldingRange: true,
      supportsSelectionRange: true,
      supportsDocumentLink: true,
      supportsLinkedEditing: true,
      supportsCallHierarchy: true,
      supportsTypeHierarchy: true,
      supportsPrepareRename: true,
      supportsWorkspaceFoldersChange: true,
    };
  }

  async requestHover(): Promise<LspHover | null> {
    return {
      contents: '```ts\nfunction resolveWorkspaceRoot(path: string): string\n```',
      range: null,
    };
  }

  async requestCodeActions(
    uri: string,
    range: LspRange,
    diagnostics: readonly LspDiagnostic[],
  ): Promise<readonly LspCodeAction[]> {
    const first = diagnostics[0];
    if (!first) {
      return [];
    }

    if (first.code === 'TS2322') {
      return [
        {
          title: "Fallback to empty string (`?? ''`)",
          kind: 'quickfix',
          isPreferred: true,
          serverKind: 'typeScript',
          edit: {
            changes: {
              [uri]: [{ range, newText: "value ?? ''" }],
            },
          },
        },
        {
          title: 'Add non-null assertion (`!`)',
          kind: 'quickfix',
          isPreferred: false,
          serverKind: 'typeScript',
          edit: {
            changes: {
              [uri]: [{ range, newText: 'value!' }],
            },
          },
        },
      ];
    }

    if (first.code === 'TS6133') {
      return [
        {
          title: 'Remove unused declaration',
          kind: 'quickfix',
          isPreferred: true,
          serverKind: 'typeScript',
          edit: {
            changes: {
              [uri]: [{ range, newText: '' }],
            },
          },
        },
      ];
    }

    if (first.code === 'E0382') {
      return [
        {
          title: 'Borrow `&workspace_root` instead of moving',
          kind: 'quickfix',
          isPreferred: true,
          serverKind: 'rustAnalyzer',
          edit: {
            changes: {
              [uri]: [{ range, newText: '&workspace_root' }],
            },
          },
        },
      ];
    }

    return [
      {
        title: `Suppress diagnostic ${first.code ?? ''}`.trim(),
        kind: 'quickfix',
        isPreferred: false,
        edit: null,
      },
    ];
  }

  async previewWorkspaceEdit(
    edit: LspWorkspaceEdit,
    label?: string | null,
  ): Promise<LspWorkspaceEditPreview> {
    return buildFallbackWorkspaceEditPreview(edit, label);
  }

  async respondApplyEdit(
    _editId: string,
    approved: boolean,
    edit?: LspWorkspaceEdit | null,
  ): Promise<readonly string[]> {
    if (!approved || !edit) {
      return [];
    }
    return Object.keys(edit.changes).map((uri) => fileUriToPath(uri));
  }

  async extractRustRunnables(text: string): Promise<readonly RustRunnableTarget[]> {
    const targets: RustRunnableTarget[] = [];
    const lines = text.split(/\r?\n/);
    let pendingKind: 'test' | 'asyncTest' | null = null;
    lines.forEach((line, index) => {
      const trimmed = line.trim();
      if (trimmed.startsWith('#[tokio::test')) {
        pendingKind = 'asyncTest';
      } else if (trimmed === '#[test]') {
        pendingKind = 'test';
      } else {
        const match = /^(?:pub\s+)?(?:async\s+)?fn\s+([A-Za-z0-9_]+)\s*\(/.exec(trimmed);
        if (match) {
          const name = match[1];
          if (pendingKind) {
            targets.push({
              kind: pendingKind,
              name,
              line: index + 1,
              command: `cargo test ${name}`,
              args: ['test', name],
            });
            pendingKind = null;
          } else if (name === 'main') {
            targets.push({
              kind: 'main',
              name,
              line: index + 1,
              command: 'cargo run',
              args: ['run'],
            });
          }
        }
      }
    });
    return targets;
  }

  async detectPythonEnvironment(
    workspaceRoot?: string,
    explicitPythonPath?: string | null,
  ): Promise<PythonEnvDiscoveryResult> {
    const selectedPath = explicitPythonPath?.trim() || '/usr/bin/python3';
    const isExplicit = Boolean(explicitPythonPath?.trim());
    const env = {
      pythonPath: selectedPath,
      envName: isExplicit ? 'explicit' : 'system',
      source: isExplicit ? ('explicitSetting' as const) : ('systemPath' as const),
      version: '3.12.0',
      isVirtualEnv: false,
      workspaceLocal: false,
      trusted: true,
      sitePackages: null,
    };
    return {
      selected: workspaceRoot === '' ? null : env,
      candidates: [env],
      workspaceTrusted: true,
      restrictedSkippedLocalVenvs: [],
    };
  }

  async detectJavaEnvironment(
    workspaceRoot = '/workspace/dev-commander',
  ): Promise<JavaEnvironmentInfo> {
    return {
      workspaceRoot,
      workspaceTrusted: true,
      jdk: {
        javaHome: '/Library/Java/JavaVirtualMachines/temurin-21.jdk/Contents/Home',
        javaBinary: '/Library/Java/JavaVirtualMachines/temurin-21.jdk/Contents/Home/bin/java',
        majorVersion: 21,
        versionString: '21.0.4',
        source: 'browser-fake',
        supported: true,
      },
      jdkVersionValid: true,
      jdtls: {
        mode: 'wrapperScript',
        command: '/opt/homebrew/bin/jdtls',
        launcherJar: null,
        configDir: null,
        source: 'browser-fake',
      },
      buildTool: 'maven',
      mavenImportEnabled: true,
      gradleImportEnabled: false,
      dataDir: '/tmp/dev-commander/jdtls/browser-fake',
      ready: true,
      installHint:
        'brew install jdtls  # or download Eclipse JDT Language Server (requires JDK 17+)',
      warnings: [],
    };
  }

  async cleanJavaWorkspaceCache(): Promise<boolean> {
    return true;
  }

  async requestJavaClassfileContents(uri: string): Promise<string | null> {
    if (!uri.startsWith('jdt://')) {
      return null;
    }
    return `// Read-only decompiled JDK source (${uri})\npackage java.lang;\npublic final class String {}\n`;
  }

  removeDiagnostic(target: LspDiagnostic): void {
    const key = diagnosticKey(target);
    this.diagnostics = this.diagnostics.filter((d) => diagnosticKey(d) !== key);
  }

  async listLanguagePacks(): Promise<readonly LanguagePackStatus[]> {
    return [];
  }

  async suggestLanguagePackForPath(path: string): Promise<LanguagePackSuggestion> {
    const ext = path.split('.').pop()?.toLowerCase() ?? null;
    return {
      filePath: path,
      extension: ext,
      activePackId: null,
      disabledPackId: null,
      suggestedPackName: null,
      canInstallViaExtensions: true,
      message: `Browser preview: install a declarative language pack in desktop mode for '${path}'.`,
    };
  }

  async setLanguagePackEnabled(packId: string, enabled: boolean): Promise<LanguagePackStatus> {
    return {
      manifest: {
        id: packId,
        name: packId,
        version: '0.0.0',
        license: 'MIT',
        upstream: '',
        fileAssociations: { extensions: [], filenames: [], shebangs: [] },
        grammar: { kind: 'wasm', symbolName: packId },
        queries: {},
        editorConfig: { brackets: [], autoClosingPairs: [], tabSize: 4, useTabs: false },
        lspServerIds: [],
        source: 'builtInWasm',
        enabled,
      },
      loaded: false,
      hasHighlightsQuery: true,
      hasFoldsQuery: true,
      hasOutlineQuery: true,
    };
  }

  async installLanguagePackExtension(
    _sourcePath: string,
    confirmed: boolean,
  ): Promise<InstalledLanguagePackResult> {
    if (!confirmed) {
      throw new Error('Installing a language pack requires explicit user confirmation.');
    }
    throw new Error('Language pack extension installation requires the desktop runtime.');
  }

  async uninstallLanguagePackExtension(): Promise<void> {
    return;
  }

  async listLspRegistry(
    _workspaceRoot?: string,
    activeFilePath?: string | null,
  ): Promise<readonly LspRegistryServerStatus[]> {
    const isGo = Boolean(activeFilePath?.toLowerCase().endsWith('.go'));
    return [
      {
        id: 'gopls',
        displayName: 'gopls (Go Language Server)',
        serverKind: 'go',
        languages: ['go'],
        fileExtensions: ['go'],
        rootMarkers: ['go.work', 'go.mod'],
        version: '0.18.1',
        installedVersion: null,
        updateAvailable: false,
        license: 'BSD-3-Clause',
        homepage: 'https://pkg.go.dev/golang.org/x/tools/gopls',
        description: 'Official Go language server by the Go team.',
        installStrategy: 'goInstall',
        installed: false,
        managedByIde: false,
        supportsAutoInstall: true,
        matchesActiveFile: isGo,
        requiresRuntime: 'go',
        runtimeAvailable: true,
        source: null,
        resolvedCommand: null,
        installHint: 'go install golang.org/x/tools/gopls@v0.18.1',
      },
    ];
  }

  async installLspServer(serverId: string, confirmed: boolean): Promise<LspInstallResult> {
    if (!confirmed) {
      throw new Error(`Installing '${serverId}' requires explicit user confirmation.`);
    }
    throw new Error('LSP server installation requires the desktop runtime.');
  }

  async uninstallLspServer(): Promise<void> {
    return;
  }

  async loadCustomLspServers(): Promise<CustomLspServersSnapshot> {
    return {
      userServers: [],
      projectServers: [],
      projectConfigPath: null,
      workspaceTrusted: false,
    };
  }

  async saveUserCustomLspServers(
    servers: readonly CustomLspServerSpec[],
  ): Promise<readonly CustomLspServerSpec[]> {
    return [...servers];
  }

  async approveProjectLspServer(): Promise<CustomLspServersSnapshot> {
    return {
      userServers: [],
      projectServers: [],
      projectConfigPath: null,
      workspaceTrusted: false,
    };
  }
}
