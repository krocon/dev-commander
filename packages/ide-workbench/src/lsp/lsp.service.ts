import { Injectable, computed, inject, signal } from '@angular/core';
import {
  CustomLspServerSpec,
  CustomLspServersSnapshot,
  DiagnosticSeverity,
  InspectionHealth,
  InstalledLanguagePackResult,
  JavaEnvironmentInfo,
  LSP_BACKEND_API,
  LanguagePackStatus,
  LanguagePackSuggestion,
  LspBackendApi,
  LspCallHierarchyResult,
  LspCodeAction,
  LspCodeLens,
  LspCompletionCaseSensitivity,
  LspCompletionContext,
  LspCompletionItem,
  LspCompletionList,
  LspCompletionRankCandidate,
  LspDecodedSemanticToken,
  LspDiagnostic,
  LspDocumentHighlight,
  LspDocumentLink,
  LspDocumentSymbol,
  LspEditorPos1Based,
  LspEvent,
  LspExpectedTypeHint,
  LspFoldingRange,
  LspHippieCompletionResult,
  LspHover,
  LspInlayHint,
  LspInstallProgress,
  LspInstallResult,
  LspLinkedEditingRanges,
  LspLiveTemplateEntry,
  LspLocation,
  LspParsedSnippet,
  LspPathCompletionItem,
  LspPosition,
  LspPrepareRenameResult,
  LspProgressStatus,
  LspPullDiagnosticsResult,
  LspRange,
  LspRegistryServerStatus,
  LspResourceOperationPreview,
  LspScoredCompletion,
  LspSelectionRange,
  LspServerCapabilitiesSummary,
  LspServerKind,
  LspServerState,
  LspServerStatus,
  LspSignatureHelp,
  LspSnippetContext,
  LspStatementCompletionEdit,
  LspSymbolInformation,
  LspTextEdit,
  LspTypeHierarchyResult,
  LspWorkspaceDiagnosticsResult,
  LspWorkspaceEdit,
  LspWorkspaceEditPreview,
  PendingApplyEditRequest,
  ProblemsScope,
  ProblemsSeverityFilter,
  PythonEnvDiscoveryResult,
  RustRunnableTarget,
} from './lsp.models';

export function pathToFileUri(filePath: string): string {
  const trimmed = filePath.trim();
  if (!trimmed) {
    return '';
  }
  if (/^file:\/\//i.test(trimmed)) {
    return trimmed;
  }
  const normalized = trimmed.replace(/\\/g, '/');
  const encoded = normalized
    .split('/')
    .map((seg, idx) => {
      if (idx === 0 && /^[A-Za-z]:$/.test(seg)) {
        return seg;
      }
      return encodeURIComponent(seg);
    })
    .join('/');
  return encoded.startsWith('/') ? `file://${encoded}` : `file:///${encoded}`;
}

export function fileUriToPath(uri: string): string {
  const withoutFragmentOrQuery = uri.split(/[?#]/, 1)[0] ?? uri;
  const stripped = withoutFragmentOrQuery
    .replace(/^file:\/\/localhost/i, '')
    .replace(/^file:\/\//i, '');
  let decoded = stripped;
  try {
    decoded = decodeURIComponent(stripped);
  } catch {
    decoded = stripped;
  }
  if (/^\/[A-Za-z]:\//.test(decoded)) {
    return decoded.slice(1);
  }
  return decoded;
}

export interface ParsedFileLinkTarget {
  readonly path: string;
  readonly line: number;
  readonly column: number;
}

/**
 * Parses a local `file://` URI or filesystem path with optional `#L12`, `#L12C5`, `#L12-L20`,
 * `#12`, `#12,5`, or `:12:5` line/column targets.
 */
export function parseFileLinkTarget(rawTarget: string): ParsedFileLinkTarget {
  const trimmed = rawTarget.trim();
  let line = 1;
  let column = 1;

  const hashIdx = trimmed.indexOf('#');
  const fragment = hashIdx >= 0 ? trimmed.slice(hashIdx + 1) : '';
  const beforeHash = hashIdx >= 0 ? trimmed.slice(0, hashIdx) : trimmed;

  if (fragment) {
    const lineColMatch = /^L?(\d+)(?:(?:C|,|:)(\d+))?/i.exec(fragment);
    if (lineColMatch) {
      line = Math.max(1, Number.parseInt(lineColMatch[1], 10) || 1);
      if (lineColMatch[2]) {
        column = Math.max(1, Number.parseInt(lineColMatch[2], 10) || 1);
      }
    }
  }

  let pathPart = /^file:\/\//i.test(beforeHash)
    ? fileUriToPath(beforeHash)
    : (beforeHash.split('?', 1)[0] ?? beforeHash);

  if (!fragment) {
    const colonMatch = /^(.*):(\d+)(?::(\d+))?$/.exec(pathPart);
    if (colonMatch && colonMatch[1] && !/^[A-Za-z]$/.test(colonMatch[1])) {
      pathPart = colonMatch[1];
      line = Math.max(1, Number.parseInt(colonMatch[2], 10) || 1);
      if (colonMatch[3]) {
        column = Math.max(1, Number.parseInt(colonMatch[3], 10) || 1);
      }
    }
  }

  return { path: pathPart, line, column };
}

export function normalizeFsPath(rawPath: string): string {
  const trimmed = rawPath.trim();
  if (!trimmed) {
    return '';
  }
  const asPath = /^file:\/\//i.test(trimmed) ? fileUriToPath(trimmed) : trimmed;
  const slashes = asPath.replace(/\\/g, '/');
  const stripped =
    slashes.length > 1 && !/^[A-Za-z]:\/$/.test(slashes) ? slashes.replace(/\/+$/, '') : slashes;
  return /^[A-Za-z]:\//.test(stripped)
    ? `${stripped[0].toLowerCase()}${stripped.slice(1)}`
    : stripped;
}

export function sameFsPath(a: string | null | undefined, b: string | null | undefined): boolean {
  if (!a || !b) {
    return false;
  }
  const na = normalizeFsPath(a);
  const nb = normalizeFsPath(b);
  if (!na || !nb) {
    return false;
  }
  if (na === nb) {
    return true;
  }
  if (/^[a-z]:\//.test(na) && /^[a-z]:\//.test(nb)) {
    return na.toLowerCase() === nb.toLowerCase();
  }
  return false;
}

export function diagnosticKey(diag: LspDiagnostic): string {
  const serverTag = diag.serverKind ?? diag.source ?? '';
  return `${diag.uri}:${serverTag}:${diag.range.start.line}:${diag.range.start.column}:${diag.code ?? ''}:${diag.message}`;
}

export function formatDiagnosticFileName(uri: string): string {
  const clean = normalizeFsPath(uri);
  const idx = clean.lastIndexOf('/');
  return idx >= 0 ? clean.slice(idx + 1) : clean;
}

export function formatDiagnosticRelativePath(uri: string, workspaceRoot?: string | null): string {
  const clean = normalizeFsPath(uri);
  const normalizedRoot = workspaceRoot ? normalizeFsPath(workspaceRoot) : '';
  if (normalizedRoot && clean.startsWith(`${normalizedRoot}/`)) {
    return clean.slice(normalizedRoot.length + 1);
  }
  if (clean.startsWith('/workspace/dev-commander/')) {
    return clean.slice('/workspace/dev-commander/'.length);
  }
  return clean;
}

export function formatSeverityLabel(severity: DiagnosticSeverity): string {
  switch (severity) {
    case 'error':
      return 'Error';
    case 'warning':
      return 'Warning';
    case 'information':
      return 'Info';
    case 'hint':
      return 'Hint';
  }
}

export function formatServerStateLabel(state: LspServerState): string {
  switch (state) {
    case 'ready':
      return 'Ready';
    case 'indexing':
      return 'Indexing';
    case 'starting':
      return 'Starting';
    case 'stopped':
      return 'Stopped';
    case 'error':
      return 'Error';
  }
}

function buildFallbackWorkspaceEditPreview(
  edit: LspWorkspaceEdit,
  label?: string | null,
): LspWorkspaceEditPreview {
  const fileEdits = Object.entries(edit.changes).map(([uri, edits]) => ({
    uri,
    path: fileUriToPath(uri),
    editCount: edits.length,
    beforeSnippet: '',
    afterSnippet: edits.map((e) => e.newText).join('\n'),
  }));
  const resourceOperations: LspResourceOperationPreview[] = (edit.resourceOperations ?? []).map(
    (op) => {
      switch (op.kind) {
        case 'createFile':
          return {
            kind: 'createFile' as const,
            path: fileUriToPath(op.uri),
            targetPath: null,
            detail: op.overwrite ? 'Create file (overwrite)' : 'Create file',
          };
        case 'renameFile':
          return {
            kind: 'renameFile' as const,
            path: fileUriToPath(op.oldUri),
            targetPath: fileUriToPath(op.newUri),
            detail: `Rename to ${fileUriToPath(op.newUri)}`,
          };
        case 'deleteFile':
          return {
            kind: 'deleteFile' as const,
            path: fileUriToPath(op.uri),
            targetPath: null,
            detail: op.recursive ? 'Delete recursively' : 'Delete file',
          };
      }
    },
  );
  return {
    label: label ?? null,
    fileEdits,
    resourceOperations,
    warnings: [],
  };
}

/**
 * Deterministic browser fallback backend so `pnpm start` and Vitest run without a Tauri runtime.
 */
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

function serverInstanceKey(status: {
  readonly kind: LspServerKind;
  readonly workspaceRoot?: string | null;
}): string {
  return `${status.kind}::${normalizeFsPath(status.workspaceRoot ?? '')}`;
}

@Injectable({ providedIn: 'root' })
export class LspService {
  private readonly injectedBackend = inject(LSP_BACKEND_API, { optional: true });
  private readonly fallbackBackend = new BrowserLspBackendFake();

  private get backend(): LspBackendApi {
    return this.injectedBackend ?? this.fallbackBackend;
  }

  private readonly serversSignal = signal<readonly LspServerStatus[]>([]);
  private readonly diagnosticsSignal = signal<readonly LspDiagnostic[]>([]);
  private readonly activeFileUriSignal = signal<string | null>(
    this.injectedBackend === null
      ? 'file:///workspace/dev-commander/apps/ide/src/app/workbench.component.ts'
      : null,
  );
  private readonly workspaceRootSignal = signal<string>('');
  private readonly workspaceRevisionSignal = signal<number>(0);
  private readonly lastAppliedWorkspaceEditFilesSignal = signal<readonly string[]>([]);
  private readonly scopeSignal = signal<ProblemsScope>('project');
  private readonly severityFilterSignal = signal<ProblemsSeverityFilter>('all');
  private readonly searchQuerySignal = signal<string>('');
  private readonly selectedDiagnosticKeySignal = signal<string | null>(null);
  private readonly quickFixesSignal = signal<readonly LspCodeAction[]>([]);
  private readonly loadingSignal = signal<boolean>(false);
  private readonly pythonEnvironmentSignal = signal<PythonEnvDiscoveryResult | null>(null);
  private readonly statusMessageSignal = signal<string | null>(null);
  private readonly errorMessageSignal = signal<string | null>(null);
  private readonly logsSignal = signal<Readonly<Partial<Record<LspServerKind, readonly string[]>>>>(
    {},
  );
  private readonly javaEnvironmentSignal = signal<JavaEnvironmentInfo | null>(null);
  private readonly registryServersSignal = signal<readonly LspRegistryServerStatus[]>([]);
  private readonly languagePacksSignal = signal<readonly LanguagePackStatus[]>([]);
  private readonly customServersSignal = signal<CustomLspServersSnapshot>({
    userServers: [],
    projectServers: [],
    projectConfigPath: null,
    workspaceTrusted: false,
  });
  private readonly activeFileSuggestionSignal = signal<LanguagePackSuggestion | null>(null);
  private readonly installingServerIdSignal = signal<string | null>(null);
  private readonly installProgressSignal = signal<LspInstallProgress | null>(null);
  private readonly installErrorSignal = signal<string | null>(null);
  private readonly pendingApplyEditSignal = signal<PendingApplyEditRequest | null>(null);
  private readonly pendingApplyEditQueue: PendingApplyEditRequest[] = [];
  private readonly activeProgressTokens = new Map<LspServerKind, Map<string, LspProgressStatus>>();
  private readonly capabilitiesCache = new Map<string, LspServerCapabilitiesSummary | null>();
  private eventsSubscribed = false;

  readonly servers = this.serversSignal.asReadonly();
  readonly diagnostics = this.diagnosticsSignal.asReadonly();
  readonly activeFileUri = this.activeFileUriSignal.asReadonly();
  readonly scope = this.scopeSignal.asReadonly();
  readonly severityFilter = this.severityFilterSignal.asReadonly();
  readonly searchQuery = this.searchQuerySignal.asReadonly();
  readonly selectedDiagnosticKey = this.selectedDiagnosticKeySignal.asReadonly();
  readonly quickFixes = this.quickFixesSignal.asReadonly();
  readonly loading = this.loadingSignal.asReadonly();
  readonly pythonEnvironment = this.pythonEnvironmentSignal.asReadonly();
  readonly statusMessage = this.statusMessageSignal.asReadonly();
  readonly errorMessage = this.errorMessageSignal.asReadonly();
  readonly registryServers = this.registryServersSignal.asReadonly();
  readonly languagePacks = this.languagePacksSignal.asReadonly();
  readonly customServers = this.customServersSignal.asReadonly();
  readonly activeFileSuggestion = this.activeFileSuggestionSignal.asReadonly();
  readonly installingServerId = this.installingServerIdSignal.asReadonly();
  readonly installProgress = this.installProgressSignal.asReadonly();
  readonly installError = this.installErrorSignal.asReadonly();

  readonly activeFileRegistryServers = computed(() =>
    this.registryServersSignal().filter((s) => s.matchesActiveFile),
  );

  readonly missingActiveFileInstallableServer = computed(
    () =>
      this.registryServersSignal().find(
        (s) => s.matchesActiveFile && !s.installed && s.supportsAutoInstall,
      ) ?? null,
  );
  readonly serverLogs = this.logsSignal.asReadonly();
  readonly workspaceRoot = this.workspaceRootSignal.asReadonly();
  readonly workspaceRevision = this.workspaceRevisionSignal.asReadonly();
  readonly lastAppliedWorkspaceEditFiles = this.lastAppliedWorkspaceEditFilesSignal.asReadonly();
  readonly javaEnvironment = this.javaEnvironmentSignal.asReadonly();
  readonly pendingApplyEdit = this.pendingApplyEditSignal.asReadonly();

  readonly isDesktopLive = computed(() => Boolean(this.backend.isDesktopLive));

  readonly statusBarSummary = computed<{
    readonly label: string;
    readonly tooltip: string;
    readonly tone: 'ready' | 'indexing' | 'error' | 'idle';
    readonly primaryKind: LspServerKind | null;
  }>(() => {
    const list = this.serversSignal();
    const indexing = list.find((s) => s.state === 'indexing' || s.state === 'starting');
    if (indexing) {
      const pct = indexing.progress?.percentage;
      const pctStr = typeof pct === 'number' ? ` ${pct}%` : '';
      const title = indexing.progress?.title?.trim();
      return {
        label: `${shortLspLabel(indexing.kind)}: ${title || 'Indexing'}${pctStr}`,
        tooltip: indexing.message ?? `${indexing.name} indexing workspace`,
        tone: 'indexing',
        primaryKind: indexing.kind,
      };
    }
    const errored = list.find((s) => s.state === 'error');
    if (errored) {
      return {
        label: `${shortLspLabel(errored.kind)}: Error`,
        tooltip: errored.message ?? `${errored.name} encountered an error - click to restart`,
        tone: 'error',
        primaryKind: errored.kind,
      };
    }
    const ready = list.filter((s) => s.state === 'ready');
    if (ready.length > 0) {
      const primary = ready[0];
      const uniqueLabels = Array.from(new Set(ready.map((s) => shortLspLabel(s.kind))));
      return {
        label: `${uniqueLabels.join('/')}: Ready`,
        tooltip: ready
          .map((s) => {
            const enc = s.positionEncoding ? ` [${s.positionEncoding}]` : '';
            return `${s.name}${enc}: ${s.message ?? 'Ready'}`;
          })
          .join(' | '),
        tone: 'ready',
        primaryKind: primary.kind,
      };
    }
    const missing = list.find((s) => !s.binaryPath);
    if (missing) {
      return {
        label: 'LSP: Not Found',
        tooltip: missing.message ?? 'Install vtsls or rust-analyzer for live language intelligence',
        tone: 'idle',
        primaryKind: missing.kind,
      };
    }
    const detected = list[0];
    if (detected) {
      return {
        label: `${shortLspLabel(detected.kind)}: Idle`,
        tooltip: detected.message ?? `${detected.name} ready to start`,
        tone: 'idle',
        primaryKind: detected.kind,
      };
    }
    return {
      label: 'LSP: Idle',
      tooltip: 'Language servers idle',
      tone: 'idle',
      primaryKind: null,
    };
  });

  readonly scopedDiagnostics = computed<readonly LspDiagnostic[]>(() => {
    const all = this.diagnosticsSignal();
    if (this.scopeSignal() === 'project') {
      return all;
    }
    const activeUri = this.activeFileUriSignal();
    if (!activeUri) {
      return [];
    }
    return all.filter((d) => sameFsPath(d.uri, activeUri));
  });

  readonly errorCount = computed(
    () => this.scopedDiagnostics().filter((d) => d.severity === 'error').length,
  );

  readonly warningCount = computed(
    () => this.scopedDiagnostics().filter((d) => d.severity === 'warning').length,
  );

  readonly infoCount = computed(
    () =>
      this.scopedDiagnostics().filter((d) => d.severity === 'information' || d.severity === 'hint')
        .length,
  );

  readonly totalScopedCount = computed(() => this.scopedDiagnostics().length);

  readonly inspectionHealth = computed<InspectionHealth>(() => {
    if (this.errorCount() > 0) {
      return 'errors';
    }
    if (this.warningCount() > 0) {
      return 'warnings';
    }
    if (this.infoCount() > 0) {
      return 'info';
    }
    return 'clean';
  });

  readonly filteredDiagnostics = computed<readonly LspDiagnostic[]>(() => {
    const severity = this.severityFilterSignal();
    const query = this.searchQuerySignal().trim().toLowerCase();

    return this.scopedDiagnostics().filter((diag) => {
      if (severity === 'error' && diag.severity !== 'error') {
        return false;
      }
      if (severity === 'warning' && diag.severity !== 'warning') {
        return false;
      }
      if (severity === 'info' && diag.severity !== 'information' && diag.severity !== 'hint') {
        return false;
      }
      if (!query) {
        return true;
      }
      return (
        diag.message.toLowerCase().includes(query) ||
        diag.uri.toLowerCase().includes(query) ||
        (diag.code?.toLowerCase().includes(query) ?? false) ||
        (diag.source?.toLowerCase().includes(query) ?? false) ||
        (diag.serverKind?.toLowerCase().includes(query) ?? false)
      );
    });
  });

  readonly selectedDiagnostic = computed<LspDiagnostic | null>(() => {
    const key = this.selectedDiagnosticKeySignal();
    const items = this.filteredDiagnostics();
    if (!key) {
      return items[0] ?? null;
    }
    return items.find((d) => diagnosticKey(d) === key) ?? items[0] ?? null;
  });

  async initialize(): Promise<void> {
    if (!this.eventsSubscribed && this.backend.subscribeEvents) {
      this.eventsSubscribed = true;
      void this.backend.subscribeEvents((ev) => this.handleLiveEvent(ev));
    }
    await this.refresh();
  }

  setWorkspaceRoot(root: string): void {
    const trimmed = root.trim();
    if (!trimmed) {
      this.workspaceRootSignal.set('');
      this.backend.setWorkspaceRoot?.('');
      this.resetWorkspace();
      return;
    }
    const changed = this.workspaceRootSignal() !== trimmed;
    this.workspaceRootSignal.set(trimmed);
    if (changed) {
      this.capabilitiesCache.clear();
      this.activeProgressTokens.clear();
      this.logsSignal.set({});
      this.diagnosticsSignal.set([]);
      this.selectedDiagnosticKeySignal.set(null);
      this.quickFixesSignal.set([]);
      this.activeFileUriSignal.set(null);
      this.pendingApplyEditSignal.set(null);
      this.pendingApplyEditQueue.length = 0;
      this.workspaceRevisionSignal.update((rev) => rev + 1);
    }
    this.backend.setWorkspaceRoot?.(trimmed);
    void this.refresh();
  }

  resetWorkspace(): void {
    this.capabilitiesCache.clear();
    this.activeProgressTokens.clear();
    this.logsSignal.set({});
    this.activeFileUriSignal.set(null);
    this.selectedDiagnosticKeySignal.set(null);
    this.quickFixesSignal.set([]);
    this.statusMessageSignal.set(null);
    this.errorMessageSignal.set(null);
    this.pendingApplyEditSignal.set(null);
    this.pendingApplyEditQueue.length = 0;
    this.workspaceRevisionSignal.update((rev) => rev + 1);
    if (this.injectedBackend !== null) {
      this.diagnosticsSignal.set([]);
    }
  }

  async updateWorkspaceFolders(folders: readonly string[]): Promise<void> {
    if (!this.backend.updateWorkspaceFolders) {
      return;
    }
    try {
      await this.backend.updateWorkspaceFolders(folders);
    } catch {
      // Ignore if backend is shutting down.
    }
  }

  async setFormattingPriority(languageId: string, order: readonly LspServerKind[]): Promise<void> {
    if (!languageId.trim() || !this.backend.setFormattingPriority) {
      return;
    }
    try {
      await this.backend.setFormattingPriority(languageId.trim(), order);
    } catch {
      // Ignore if backend unavailable.
    }
  }

  async pullDiagnostics(filePath: string): Promise<LspPullDiagnosticsResult | null> {
    if (!filePath || !this.backend.pullDiagnostics) {
      return null;
    }
    const uri = pathToFileUri(filePath);
    try {
      const result = await this.backend.pullDiagnostics(uri);
      if (!result.unchanged) {
        this.diagnosticsSignal.update((current) => [
          ...current.filter((d) => !sameFsPath(d.uri, uri)),
          ...result.diagnostics,
        ]);
      }
      return result;
    } catch {
      return null;
    }
  }

  async pullWorkspaceDiagnostics(): Promise<LspWorkspaceDiagnosticsResult | null> {
    if (!this.backend.pullWorkspaceDiagnostics) {
      return null;
    }
    try {
      const result = await this.backend.pullWorkspaceDiagnostics();
      this.diagnosticsSignal.set(result.diagnostics);
      return result;
    } catch {
      return null;
    }
  }

  async requestCompletion(
    filePath: string,
    position: LspPosition,
    context?: LspCompletionContext,
  ): Promise<LspCompletionList> {
    const raw = await this.backend.requestCompletion(pathToFileUri(filePath), position, context);
    if (Array.isArray(raw)) {
      return { isIncomplete: false, items: raw };
    }
    return raw as LspCompletionList;
  }

  async resolveCompletionItem(
    filePath: string,
    item: LspCompletionItem,
  ): Promise<LspCompletionItem> {
    if (!this.backend.resolveCompletionItem) {
      return item;
    }
    return this.backend.resolveCompletionItem(pathToFileUri(filePath), item);
  }

  async getServerCapabilities(filePath: string): Promise<LspServerCapabilitiesSummary | null> {
    if (!filePath || !this.backend.getServerCapabilities) {
      return null;
    }
    const uri = pathToFileUri(filePath);
    if (this.capabilitiesCache.has(uri)) {
      return this.capabilitiesCache.get(uri) ?? null;
    }
    try {
      const caps = await this.backend.getServerCapabilities(uri);
      if (caps !== null) {
        this.capabilitiesCache.set(uri, caps);
      }
      return caps;
    } catch {
      return null;
    }
  }

  async rankCompletions(
    language: string,
    prefix: string,
    candidates: readonly LspCompletionRankCandidate[],
    caseSensitivity: LspCompletionCaseSensitivity = 'firstLetter',
    filterNonMatching = true,
  ): Promise<readonly LspScoredCompletion[] | null> {
    if (!this.backend.rankCompletions) {
      return null;
    }
    try {
      return await this.backend.rankCompletions(
        language,
        prefix,
        candidates,
        caseSensitivity,
        filterNonMatching,
      );
    } catch {
      return null;
    }
  }

  async recordCompletionSelection(language: string, symbol: string): Promise<void> {
    if (!language || !symbol || !this.backend.recordCompletionSelection) {
      return;
    }
    try {
      await this.backend.recordCompletionSelection(language, symbol);
    } catch {
      // Non-critical telemetry/frecency update
    }
  }

  async resetCompletionFrecency(): Promise<void> {
    if (!this.backend.resetCompletionFrecency) {
      return;
    }
    await this.backend.resetCompletionFrecency();
  }

  async parseSnippet(
    body: string,
    context: LspSnippetContext,
    indentStyle?: { readonly useTabs: boolean; readonly size: number },
  ): Promise<LspParsedSnippet | null> {
    if (!this.backend.parseSnippet) {
      return null;
    }
    try {
      return await this.backend.parseSnippet(body, context, indentStyle);
    } catch {
      return null;
    }
  }

  async loadLiveTemplates(): Promise<readonly LspLiveTemplateEntry[]> {
    if (!this.backend.loadLiveTemplates) {
      return [];
    }
    try {
      return await this.backend.loadLiveTemplates();
    } catch {
      return [];
    }
  }

  async saveLiveTemplates(templates: readonly LspLiveTemplateEntry[]): Promise<void> {
    if (!this.backend.saveLiveTemplates) {
      return;
    }
    await this.backend.saveLiveTemplates(templates);
  }

  async analyzeExpectedType(
    text: string,
    language: string,
    position: LspEditorPos1Based,
  ): Promise<LspExpectedTypeHint | null> {
    if (!this.backend.analyzeExpectedType) {
      return null;
    }
    try {
      return await this.backend.analyzeExpectedType(text, language, position);
    } catch {
      return null;
    }
  }

  async completeStatement(
    text: string,
    language: string,
    position: LspEditorPos1Based,
    indentStyle?: { readonly useTabs: boolean; readonly size: number },
  ): Promise<LspStatementCompletionEdit | null> {
    if (!this.backend.completeStatement) {
      return null;
    }
    try {
      return await this.backend.completeStatement(text, language, position, indentStyle);
    } catch {
      return null;
    }
  }

  async hippieCandidates(
    text: string,
    position: LspEditorPos1Based,
    otherBuffers?: readonly (readonly [string, string])[],
    maxCandidates = 64,
  ): Promise<LspHippieCompletionResult | null> {
    if (!this.backend.hippieCandidates) {
      return null;
    }
    try {
      return await this.backend.hippieCandidates(text, position, otherBuffers, maxCandidates);
    } catch {
      return null;
    }
  }

  async pathCompletions(
    filePath: string,
    text: string,
    language: string,
    position: LspEditorPos1Based,
  ): Promise<readonly LspPathCompletionItem[]> {
    const wsRoot = this.workspaceRootSignal();
    if (!wsRoot || !filePath || !this.backend.pathCompletions) {
      return [];
    }
    try {
      return await this.backend.pathCompletions(wsRoot, filePath, text, language, position);
    } catch {
      return [];
    }
  }

  async requestHover(filePath: string, position: LspPosition): Promise<LspHover | null> {
    return this.backend.requestHover(pathToFileUri(filePath), position);
  }

  async requestSignatureHelp(
    filePath: string,
    position: LspPosition,
  ): Promise<LspSignatureHelp | null> {
    if (!this.backend.requestSignatureHelp) {
      return null;
    }
    return this.backend.requestSignatureHelp(pathToFileUri(filePath), position);
  }

  async requestDefinition(
    filePath: string,
    position: LspPosition,
  ): Promise<readonly LspLocation[]> {
    if (!this.backend.requestDefinition) {
      return [];
    }
    return this.backend.requestDefinition(pathToFileUri(filePath), position);
  }

  async requestTypeDefinition(
    filePath: string,
    position: LspPosition,
  ): Promise<readonly LspLocation[]> {
    if (!this.backend.requestTypeDefinition) {
      return [];
    }
    return this.backend.requestTypeDefinition(pathToFileUri(filePath), position);
  }

  async requestDeclaration(
    filePath: string,
    position: LspPosition,
  ): Promise<readonly LspLocation[]> {
    if (!this.backend.requestDeclaration) {
      return [];
    }
    return this.backend.requestDeclaration(pathToFileUri(filePath), position);
  }

  async requestImplementation(
    filePath: string,
    position: LspPosition,
  ): Promise<readonly LspLocation[]> {
    if (!this.backend.requestImplementation) {
      return [];
    }
    return this.backend.requestImplementation(pathToFileUri(filePath), position);
  }

  async requestReferences(
    filePath: string,
    position: LspPosition,
    includeDeclaration = true,
  ): Promise<readonly LspLocation[]> {
    if (!this.backend.requestReferences) {
      return [];
    }
    return this.backend.requestReferences(pathToFileUri(filePath), position, includeDeclaration);
  }

  async requestPrepareRename(
    filePath: string,
    position: LspPosition,
  ): Promise<LspPrepareRenameResult | null> {
    if (!this.backend.requestPrepareRename) {
      return null;
    }
    return this.backend.requestPrepareRename(pathToFileUri(filePath), position);
  }

  async requestRename(
    filePath: string,
    position: LspPosition,
    newName: string,
  ): Promise<LspWorkspaceEdit | null> {
    if (!this.backend.requestRename) {
      return null;
    }
    return this.backend.requestRename(pathToFileUri(filePath), position, newName);
  }

  async requestCodeActionsAt(filePath: string, range: LspRange): Promise<readonly LspCodeAction[]> {
    const uri = pathToFileUri(filePath);
    const matching = this.diagnosticsSignal().filter(
      (d) =>
        sameFsPath(d.uri, uri) &&
        d.range.start.line <= range.end.line &&
        d.range.end.line >= range.start.line,
    );
    return this.backend.requestCodeActions(uri, range, matching);
  }

  async requestInlayHints(filePath: string, range: LspRange): Promise<readonly LspInlayHint[]> {
    if (!this.backend.requestInlayHints) {
      return [];
    }
    return this.backend.requestInlayHints(pathToFileUri(filePath), range);
  }

  async requestFormatting(
    filePath: string,
    tabSize = 2,
    insertSpaces = true,
  ): Promise<readonly LspTextEdit[]> {
    if (!this.backend.requestFormatting) {
      return [];
    }
    return this.backend.requestFormatting(pathToFileUri(filePath), tabSize, insertSpaces);
  }

  async requestSemanticTokens(filePath: string): Promise<readonly LspDecodedSemanticToken[]> {
    if (!this.backend.requestSemanticTokens) {
      return [];
    }
    return this.backend.requestSemanticTokens(pathToFileUri(filePath));
  }

  async requestCodeLens(filePath: string): Promise<readonly LspCodeLens[]> {
    if (!this.backend.requestCodeLens) {
      return [];
    }
    return this.backend.requestCodeLens(pathToFileUri(filePath));
  }

  async requestDocumentSymbols(filePath: string): Promise<readonly LspDocumentSymbol[]> {
    if (!filePath || !this.backend.requestDocumentSymbols) {
      return [];
    }
    try {
      return await this.backend.requestDocumentSymbols(pathToFileUri(filePath));
    } catch {
      return [];
    }
  }

  async requestWorkspaceSymbols(
    query: string,
    kind?: LspServerKind,
  ): Promise<readonly LspSymbolInformation[]> {
    if (!this.backend.requestWorkspaceSymbols) {
      return [];
    }
    try {
      return await this.backend.requestWorkspaceSymbols(query, kind);
    } catch {
      return [];
    }
  }

  async requestCallHierarchy(
    filePath: string,
    position: LspPosition,
  ): Promise<LspCallHierarchyResult> {
    if (!filePath || !this.backend.requestCallHierarchy) {
      return { root: null, incoming: [], outgoing: [] };
    }
    try {
      return await this.backend.requestCallHierarchy(pathToFileUri(filePath), position);
    } catch {
      return { root: null, incoming: [], outgoing: [] };
    }
  }

  async requestTypeHierarchy(
    filePath: string,
    position: LspPosition,
  ): Promise<LspTypeHierarchyResult> {
    if (!filePath || !this.backend.requestTypeHierarchy) {
      return { root: null, supertypes: [], subtypes: [] };
    }
    try {
      return await this.backend.requestTypeHierarchy(pathToFileUri(filePath), position);
    } catch {
      return { root: null, supertypes: [], subtypes: [] };
    }
  }

  async requestLinkedEditingRange(
    filePath: string,
    position: LspPosition,
  ): Promise<LspLinkedEditingRanges | null> {
    if (!filePath || !this.backend.requestLinkedEditingRange) {
      return null;
    }
    try {
      return await this.backend.requestLinkedEditingRange(pathToFileUri(filePath), position);
    } catch {
      return null;
    }
  }

  async requestDocumentHighlights(
    filePath: string,
    position: LspPosition,
  ): Promise<readonly LspDocumentHighlight[]> {
    if (!filePath || !this.backend.requestDocumentHighlights) {
      return [];
    }
    try {
      return await this.backend.requestDocumentHighlights(pathToFileUri(filePath), position);
    } catch {
      return [];
    }
  }

  async requestFoldingRanges(filePath: string): Promise<readonly LspFoldingRange[]> {
    if (!filePath || !this.backend.requestFoldingRanges) {
      return [];
    }
    try {
      return await this.backend.requestFoldingRanges(pathToFileUri(filePath));
    } catch {
      return [];
    }
  }

  async requestSelectionRanges(
    filePath: string,
    positions: readonly LspPosition[],
  ): Promise<readonly LspSelectionRange[]> {
    if (!filePath || positions.length === 0 || !this.backend.requestSelectionRanges) {
      return [];
    }
    try {
      return await this.backend.requestSelectionRanges(pathToFileUri(filePath), positions);
    } catch {
      return [];
    }
  }

  async requestDocumentLinks(filePath: string): Promise<readonly LspDocumentLink[]> {
    if (!filePath || !this.backend.requestDocumentLinks) {
      return [];
    }
    try {
      return await this.backend.requestDocumentLinks(pathToFileUri(filePath));
    } catch {
      return [];
    }
  }

  async previewWorkspaceEdit(
    edit: LspWorkspaceEdit,
    label?: string | null,
  ): Promise<LspWorkspaceEditPreview> {
    if (!this.backend.previewWorkspaceEdit) {
      return buildFallbackWorkspaceEditPreview(edit, label);
    }
    try {
      return await this.backend.previewWorkspaceEdit(edit, label);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      const fallback = buildFallbackWorkspaceEditPreview(edit, label);
      return {
        ...fallback,
        warnings: [...fallback.warnings, msg],
      };
    }
  }

  async applyWorkspaceEdit(edit: LspWorkspaceEdit): Promise<readonly string[]> {
    if (!this.backend.applyWorkspaceEdit) {
      return [];
    }
    return this.backend.applyWorkspaceEdit(edit);
  }

  async respondApplyEdit(
    editId: string,
    approved: boolean,
    edit?: LspWorkspaceEdit | null,
    failureReason?: string | null,
  ): Promise<readonly string[]> {
    if (!this.backend.respondApplyEdit) {
      return [];
    }
    return this.backend.respondApplyEdit(editId, approved, edit, failureReason);
  }

  /**
   * Opens the interactive workspace-edit preview modal for a client- or server-initiated
   * `LspWorkspaceEdit` (especially when `CreateFile` / `RenameFile` / `DeleteFile` resource
   * operations are involved).
   */
  async requestWorkspaceEditWithPreview(
    edit: LspWorkspaceEdit,
    label = 'Apply Workspace Edit',
    kind: LspServerKind | null = null,
    editId: string | null = null,
  ): Promise<void> {
    const preview = await this.previewWorkspaceEdit(edit, label);
    const req: PendingApplyEditRequest = {
      editId,
      kind,
      label: preview.label ?? label,
      edit,
      preview,
      applying: false,
      error: null,
    };
    if (this.pendingApplyEditSignal() !== null) {
      this.pendingApplyEditQueue.push(req);
    } else {
      this.pendingApplyEditSignal.set(req);
    }
  }

  async approvePendingApplyEdit(): Promise<readonly string[]> {
    const current = this.pendingApplyEditSignal();
    if (!current || current.applying) {
      return [];
    }
    this.pendingApplyEditSignal.set({ ...current, applying: true, error: null });
    try {
      const touched =
        current.editId !== null
          ? await this.respondApplyEdit(current.editId, true, current.edit, null)
          : await this.applyWorkspaceEdit(current.edit);
      const touchedPaths = touched.map((entry) => fileUriToPath(entry));
      this.lastAppliedWorkspaceEditFilesSignal.set(touchedPaths);
      this.statusMessageSignal.set(
        `Applied "${current.label}" (${touchedPaths.length} file${touchedPaths.length === 1 ? '' : 's'} updated)`,
      );
      this.errorMessageSignal.set(null);
      this.advancePendingApplyEditQueue();
      return touchedPaths;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.pendingApplyEditSignal.set({ ...current, applying: false, error: msg });
      this.errorMessageSignal.set(msg);
      return [];
    }
  }

  async rejectPendingApplyEdit(reason = 'Cancelled by user'): Promise<void> {
    const current = this.pendingApplyEditSignal();
    if (!current) {
      return;
    }
    if (current.editId !== null && this.backend.respondApplyEdit) {
      try {
        await this.backend.respondApplyEdit(current.editId, false, null, reason);
      } catch {
        // Best-effort rejection reply.
      }
    }
    this.statusMessageSignal.set(`Cancelled "${current.label}"`);
    this.advancePendingApplyEditQueue();
  }

  private advancePendingApplyEditQueue(): void {
    const next = this.pendingApplyEditQueue.shift() ?? null;
    this.pendingApplyEditSignal.set(next);
  }

  async loadServerLogs(kind: LspServerKind): Promise<readonly string[]> {
    if (!this.backend.getLogs) {
      return this.logsSignal()[kind] ?? [];
    }
    const fetched = await this.backend.getLogs(kind);
    this.logsSignal.update((prev) => ({ ...prev, [kind]: fetched }));
    return fetched;
  }

  private handleLiveEvent(event: LspEvent): void {
    switch (event.type) {
      case 'diagnostics':
        this.diagnosticsSignal.update((current) => [
          ...current.filter(
            (d) => !(sameFsPath(d.uri, event.uri) && (d.serverKind ?? null) === event.kind),
          ),
          ...event.diagnostics.map((d) => ({
            ...d,
            serverKind: d.serverKind ?? event.kind,
          })),
        ]);
        break;
      case 'statusChanged': {
        const key = serverInstanceKey(event.status);
        this.serversSignal.update((list) => {
          const exists = list.some((s) => serverInstanceKey(s) === key);
          return exists
            ? list.map((s) => (serverInstanceKey(s) === key ? event.status : s))
            : [...list, event.status];
        });
        break;
      }
      case 'progress': {
        let tokenMap = this.activeProgressTokens.get(event.kind);
        if (!tokenMap) {
          tokenMap = new Map<string, LspProgressStatus>();
          this.activeProgressTokens.set(event.kind, tokenMap);
        }
        if (event.progress.done) {
          tokenMap.delete(event.progress.token);
        } else {
          tokenMap.set(event.progress.token, event.progress);
        }
        const remaining = Array.from(tokenMap.values());
        const activeProgress = remaining[remaining.length - 1] ?? null;
        this.serversSignal.update((list) =>
          list.map((s) =>
            s.kind === event.kind
              ? {
                  ...s,
                  state: activeProgress ? 'indexing' : 'ready',
                  progress: activeProgress,
                  message: activeProgress
                    ? (activeProgress.message ?? activeProgress.title)
                    : 'Ready',
                }
              : s,
          ),
        );
        break;
      }
      case 'logMessage':
        this.logsSignal.update((prev) => {
          const existing = prev[event.kind] ?? [];
          const next = [...existing, event.message].slice(-200);
          return { ...prev, [event.kind]: next };
        });
        break;
      case 'applyEdit':
        void this.requestWorkspaceEditWithPreview(
          event.edit,
          event.label ?? `${shortLspLabel(event.kind)} Workspace Edit`,
          event.kind,
          event.editId,
        );
        break;
    }
  }

  async refresh(): Promise<void> {
    this.loadingSignal.set(true);
    this.errorMessageSignal.set(null);
    try {
      const [servers, diagnostics] = await Promise.all([
        this.backend.listServerStatuses(),
        this.backend.getDiagnostics(),
      ]);
      this.serversSignal.set(servers);
      this.diagnosticsSignal.set(diagnostics);
      const first = this.selectedDiagnostic();
      if (first) {
        await this.loadQuickFixes(first);
      } else {
        this.quickFixesSignal.set([]);
      }
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.loadingSignal.set(false);
    }
  }

  async refreshWithPullDiagnostics(): Promise<void> {
    this.loadingSignal.set(true);
    this.errorMessageSignal.set(null);
    try {
      const [servers, pulled] = await Promise.all([
        this.backend.listServerStatuses(),
        this.backend.pullWorkspaceDiagnostics
          ? this.backend.pullWorkspaceDiagnostics().catch(() => null)
          : Promise.resolve(null),
      ]);
      this.serversSignal.set(servers);
      if (pulled) {
        this.diagnosticsSignal.set(pulled.diagnostics);
      } else {
        this.diagnosticsSignal.set(await this.backend.getDiagnostics());
      }
      const first = this.selectedDiagnostic();
      if (first) {
        await this.loadQuickFixes(first);
      } else {
        this.quickFixesSignal.set([]);
      }
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.loadingSignal.set(false);
    }
  }

  setScope(scope: ProblemsScope): void {
    this.scopeSignal.set(scope);
  }

  setSeverityFilter(filter: ProblemsSeverityFilter): void {
    this.severityFilterSignal.set(filter);
  }

  setActiveFileUri(uri: string | null): void {
    this.activeFileUriSignal.set(uri);
  }

  setSearchQuery(query: string): void {
    this.searchQuerySignal.set(query);
  }

  clearSearchQuery(): void {
    this.searchQuerySignal.set('');
  }

  async selectDiagnostic(diagnostic: LspDiagnostic | null): Promise<void> {
    this.selectedDiagnosticKeySignal.set(diagnostic ? diagnosticKey(diagnostic) : null);
    if (diagnostic) {
      await this.loadQuickFixes(diagnostic);
    } else {
      this.quickFixesSignal.set([]);
    }
  }

  async loadQuickFixes(diagnostic: LspDiagnostic): Promise<void> {
    try {
      const actions = await this.backend.requestCodeActions(diagnostic.uri, diagnostic.range, [
        diagnostic,
      ]);
      this.quickFixesSignal.set(actions);
    } catch {
      this.quickFixesSignal.set([]);
    }
  }

  async applyQuickFix(action: LspCodeAction): Promise<readonly string[]> {
    const target = this.selectedDiagnostic();
    if (action.edit) {
      const hasResourceOps = (action.edit.resourceOperations?.length ?? 0) > 0;
      if (hasResourceOps) {
        await this.requestWorkspaceEditWithPreview(
          action.edit,
          action.title,
          action.serverKind ?? null,
          null,
        );
        return [];
      }
      if (this.backend.applyWorkspaceEdit) {
        try {
          const modified = await this.backend.applyWorkspaceEdit(action.edit);
          const modifiedPaths = modified.map((entry) => fileUriToPath(entry));
          this.lastAppliedWorkspaceEditFilesSignal.set(modifiedPaths);
          if (target && this.injectedBackend === null) {
            this.fallbackBackend.removeDiagnostic(target);
          }
          const remaining = await this.backend.getDiagnostics();
          this.diagnosticsSignal.set(remaining);
          this.quickFixesSignal.set([]);
          this.errorMessageSignal.set(null);
          this.statusMessageSignal.set(
            `Applied quick fix: ${action.title} (${modifiedPaths.length} file${modifiedPaths.length === 1 ? '' : 's'} updated)`,
          );
          return modified;
        } catch (err) {
          const msg = err instanceof Error ? err.message : String(err);
          this.errorMessageSignal.set(`Failed to apply quick fix "${action.title}": ${msg}`);
          this.statusMessageSignal.set(null);
          return [];
        }
      }
      if (this.injectedBackend !== null) {
        this.errorMessageSignal.set(
          `Quick fix "${action.title}" cannot be applied: active backend does not support workspace edits.`,
        );
        this.statusMessageSignal.set(null);
        return [];
      }
    }
    if (target && this.injectedBackend === null) {
      this.fallbackBackend.removeDiagnostic(target);
      const remaining = await this.backend.getDiagnostics();
      this.diagnosticsSignal.set(remaining);
    }
    this.quickFixesSignal.set([]);
    this.statusMessageSignal.set(`Applied quick fix: ${action.title}`);
    return [];
  }

  readonly tsServerMode = signal<'workspace' | 'bundled' | 'disabled'>('workspace');

  setTsServerMode(mode: 'workspace' | 'bundled' | 'disabled'): void {
    this.tsServerMode.set(mode);
    if (mode === 'disabled') {
      this.serversSignal.update((list) =>
        list.map((s) =>
          s.kind === 'typeScript' ? { ...s, state: 'stopped', message: 'Disabled in Settings' } : s,
        ),
      );
    }
  }

  async detectPythonEnvironment(
    workspaceRoot?: string,
    explicitPythonPath?: string | null,
  ): Promise<PythonEnvDiscoveryResult> {
    const root = workspaceRoot?.trim() || this.workspaceRootSignal();
    const res = this.backend.detectPythonEnvironment
      ? await this.backend.detectPythonEnvironment(root, explicitPythonPath)
      : await this.fallbackBackend.detectPythonEnvironment(root, explicitPythonPath);
    this.pythonEnvironmentSignal.set(res);
    return res;
  }

  async restartServer(kind: LspServerKind, workspaceRoot?: string): Promise<void> {
    if (kind === 'typeScript' && this.tsServerMode() === 'disabled') {
      this.statusMessageSignal.set('TypeScript language server is disabled in Settings.');
      return;
    }
    this.loadingSignal.set(true);
    this.errorMessageSignal.set(null);
    try {
      const updated = await this.backend.restartServer(kind, workspaceRoot);
      const key = serverInstanceKey(updated);
      this.capabilitiesCache.clear();
      this.serversSignal.update((list) => {
        const exists = list.some((s) => serverInstanceKey(s) === key);
        return exists
          ? list.map((s) => (serverInstanceKey(s) === key ? updated : s))
          : [...list, updated];
      });
      this.statusMessageSignal.set(`Restarted ${updated.name}`);
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.loadingSignal.set(false);
    }
  }

  async detectJavaEnvironment(workspaceRoot?: string): Promise<JavaEnvironmentInfo | null> {
    const root = workspaceRoot?.trim() || this.workspaceRootSignal() || '.';
    if (!this.backend.detectJavaEnvironment) {
      return null;
    }
    try {
      const info = await this.backend.detectJavaEnvironment(root);
      this.javaEnvironmentSignal.set(info);
      return info;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async cleanJavaWorkspaceCache(workspaceRoot?: string): Promise<boolean> {
    const root = workspaceRoot?.trim() || this.workspaceRootSignal() || '.';
    if (!this.backend.cleanJavaWorkspaceCache) {
      return false;
    }
    try {
      const removed = await this.backend.cleanJavaWorkspaceCache(root);
      this.statusMessageSignal.set(
        removed
          ? 'Cleared Eclipse jdtls workspace cache.'
          : 'Java workspace cache was already clean.',
      );
      return removed;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  async requestJavaClassfileContents(uri: string): Promise<string | null> {
    if (!uri.trim().startsWith('jdt://') || !this.backend.requestJavaClassfileContents) {
      return null;
    }
    try {
      return await this.backend.requestJavaClassfileContents(uri.trim());
    } catch {
      return null;
    }
  }

  async refreshRegistry(
    activeFilePath?: string | null,
  ): Promise<readonly LspRegistryServerStatus[]> {
    if (!this.backend.listLspRegistry) {
      return [];
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      const list = await this.backend.listLspRegistry(root, activeFilePath ?? null);
      this.registryServersSignal.set(list);
      return list;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return [];
    }
  }

  async installRegistryServer(
    serverId: string,
    confirmed: boolean,
    activeFilePath?: string | null,
  ): Promise<LspInstallResult | null> {
    if (!confirmed) {
      this.installErrorSignal.set(
        `Explicit user confirmation is required before installing '${serverId}'.`,
      );
      return null;
    }
    if (!this.backend.installLspServer) {
      return null;
    }
    const root = this.workspaceRootSignal() || '.';
    this.installingServerIdSignal.set(serverId);
    this.installErrorSignal.set(null);
    this.installProgressSignal.set({
      serverId,
      stage: 'downloading',
      bytesDownloaded: 0,
      totalBytes: null,
      message: `Starting isolated install of ${serverId}...`,
    });
    try {
      const res = await this.backend.installLspServer(
        serverId,
        true,
        (progress) => this.installProgressSignal.set(progress),
        root,
      );
      this.statusMessageSignal.set(`Installed ${res.serverId} v${res.version} into IDE directory.`);
      await this.refreshRegistry(activeFilePath);
      await this.refresh();
      return res;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.installErrorSignal.set(msg);
      this.errorMessageSignal.set(msg);
      return null;
    } finally {
      this.installingServerIdSignal.set(null);
    }
  }

  async uninstallRegistryServer(
    serverId: string,
    activeFilePath?: string | null,
  ): Promise<boolean> {
    if (!this.backend.uninstallLspServer) {
      return false;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      await this.backend.uninstallLspServer(serverId, root);
      this.statusMessageSignal.set(`Uninstalled IDE-managed LSP server '${serverId}'.`);
      await this.refreshRegistry(activeFilePath);
      await this.refresh();
      return true;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  async refreshLanguagePacks(): Promise<readonly LanguagePackStatus[]> {
    if (!this.backend.listLanguagePacks) {
      return [];
    }
    try {
      const packs = await this.backend.listLanguagePacks();
      this.languagePacksSignal.set(packs);
      return packs;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return [];
    }
  }

  async checkLanguagePackSuggestion(
    filePath: string | null,
  ): Promise<LanguagePackSuggestion | null> {
    if (!filePath || !this.backend.suggestLanguagePackForPath) {
      this.activeFileSuggestionSignal.set(null);
      return null;
    }
    try {
      const suggestion = await this.backend.suggestLanguagePackForPath(filePath);
      this.activeFileSuggestionSignal.set(suggestion.activePackId ? null : suggestion);
      return suggestion;
    } catch {
      this.activeFileSuggestionSignal.set(null);
      return null;
    }
  }

  dismissLanguagePackSuggestion(): void {
    this.activeFileSuggestionSignal.set(null);
  }

  async setLanguagePackEnabled(
    packId: string,
    enabled: boolean,
  ): Promise<LanguagePackStatus | null> {
    if (!this.backend.setLanguagePackEnabled) {
      return null;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      const updated = await this.backend.setLanguagePackEnabled(packId, enabled, root);
      await this.refreshLanguagePacks();
      return updated;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async installLanguagePackExtension(
    sourcePath: string,
    confirmed: boolean,
  ): Promise<InstalledLanguagePackResult | null> {
    if (!this.backend.installLanguagePackExtension) {
      return null;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      const res = await this.backend.installLanguagePackExtension(sourcePath, confirmed, root);
      this.statusMessageSignal.set(`Installed language pack '${res.packId}' v${res.version}.`);
      await this.refreshLanguagePacks();
      return res;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async uninstallLanguagePackExtension(packId: string): Promise<boolean> {
    if (!this.backend.uninstallLanguagePackExtension) {
      return false;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      await this.backend.uninstallLanguagePackExtension(packId, root);
      this.statusMessageSignal.set(`Uninstalled extension language pack '${packId}'.`);
      await this.refreshLanguagePacks();
      return true;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  async refreshCustomServers(): Promise<CustomLspServersSnapshot> {
    if (!this.backend.loadCustomLspServers) {
      return this.customServersSignal();
    }
    const root = this.workspaceRootSignal() || undefined;
    try {
      const snap = await this.backend.loadCustomLspServers(root);
      this.customServersSignal.set(snap);
      return snap;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return this.customServersSignal();
    }
  }

  async saveUserCustomServers(
    servers: readonly CustomLspServerSpec[],
  ): Promise<readonly CustomLspServerSpec[] | null> {
    if (!this.backend.saveUserCustomLspServers) {
      return null;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      const saved = await this.backend.saveUserCustomLspServers(servers, root);
      await this.refreshCustomServers();
      return saved;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async approveProjectServer(
    serverId: string,
    specHash: string,
    approved: boolean,
    confirmed: boolean,
  ): Promise<CustomLspServersSnapshot | null> {
    if (!this.backend.approveProjectLspServer) {
      return null;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      const snap = await this.backend.approveProjectLspServer(
        root,
        serverId,
        specHash,
        approved,
        confirmed,
      );
      this.customServersSignal.set(snap);
      return snap;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }
}

export function shortLspLabel(kind: LspServerKind): string {
  switch (kind) {
    case 'typeScript':
      return 'TS';
    case 'eslint':
      return 'ESLint';
    case 'angular':
      return 'Angular';
    case 'vue':
      return 'Vue';
    case 'rustAnalyzer':
      return 'Rust';
    case 'java':
      return 'Java';
    case 'html':
      return 'HTML';
    case 'css':
      return 'CSS';
    case 'json':
      return 'JSON';
    case 'tailwind':
      return 'Tailwind';
    case 'svelte':
      return 'Svelte';
    case 'sql':
      return 'SQL';
    case 'python':
      return 'Python';
    case 'pythonRuff':
      return 'Ruff';
    case 'go':
      return 'Go';
    case 'clangd':
      return 'C/C++';
    case 'cSharp':
      return 'C#';
    case 'php':
      return 'PHP';
    case 'ruby':
      return 'Ruby';
    case 'kotlin':
      return 'Kotlin';
    case 'swift':
      return 'Swift';
    case 'bash':
      return 'Bash';
    case 'yaml':
      return 'YAML';
    case 'toml':
      return 'TOML';
    case 'dockerfile':
      return 'Docker';
    case 'lua':
      return 'Lua';
    case 'zig':
      return 'Zig';
    case 'terraform':
      return 'HCL';
    case 'graphQl':
      return 'GraphQL';
    case 'protobuf':
      return 'Proto';
    case 'custom':
      return 'Custom';
  }
}
