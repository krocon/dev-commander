import { Injectable, computed, inject, signal } from '@angular/core';
import {
  DiagnosticSeverity,
  InspectionHealth,
  JavaEnvironmentInfo,
  LSP_BACKEND_API,
  LspBackendApi,
  LspCodeAction,
  LspCodeLens,
  LspCompletionCaseSensitivity,
  LspCompletionContext,
  LspCompletionItem,
  LspCompletionList,
  LspCompletionRankCandidate,
  LspDiagnostic,
  LspEditorPos1Based,
  LspEvent,
  LspExpectedTypeHint,
  LspHippieCompletionResult,
  LspHover,
  LspInlayHint,
  LspLiveTemplateEntry,
  LspLocation,
  LspParsedSnippet,
  LspPathCompletionItem,
  LspPosition,
  LspRange,
  LspScoredCompletion,
  LspServerCapabilitiesSummary,
  LspServerKind,
  LspServerState,
  LspServerStatus,
  LspSignatureHelp,
  LspSnippetContext,
  LspStatementCompletionEdit,
  LspTextEdit,
  LspWorkspaceEdit,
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
  const stripped = uri.replace(/^file:\/\/localhost/i, '').replace(/^file:\/\//i, '');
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
  return `${diag.uri}:${diag.range.start.line}:${diag.range.start.character}:${diag.code ?? ''}:${diag.message}`;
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
        start: { line: 41, character: 14 },
        end: { line: 41, character: 29 },
      },
      severity: 'error',
      code: 'TS2322',
      source: 'ts',
      message: "Type 'string | undefined' is not assignable to type 'string'.",
      tags: [],
    },
    {
      uri: 'file:///workspace/dev-commander/apps/ide/src/app/workbench.component.ts',
      range: {
        start: { line: 12, character: 9 },
        end: { line: 12, character: 23 },
      },
      severity: 'warning',
      code: 'TS6133',
      source: 'ts',
      message: "'legacyLayoutId' is declared but its value is never read.",
      tags: ['unnecessary'],
    },
    {
      uri: 'file:///workspace/dev-commander/crates/dc-lsp/src/client.rs',
      range: {
        start: { line: 118, character: 8 },
        end: { line: 118, character: 24 },
      },
      severity: 'error',
      code: 'E0382',
      source: 'rustc',
      message: 'borrow of moved value: `workspace_root`',
      tags: [],
    },
    {
      uri: 'file:///workspace/dev-commander/crates/dc-lsp/src/discovery.rs',
      range: {
        start: { line: 64, character: 4 },
        end: { line: 64, character: 21 },
      },
      severity: 'warning',
      code: 'clippy::needless_borrow',
      source: 'clippy',
      message:
        'this expression creates a reference which is immediately dereferenced by the compiler',
      tags: [],
    },
    {
      uri: 'file:///workspace/dev-commander/packages/super-editor/src/editor.component.ts',
      range: {
        start: { line: 87, character: 2 },
        end: { line: 87, character: 18 },
      },
      severity: 'information',
      code: 'NG8107',
      source: 'angular',
      message: 'The left side of this optional chain operation does not include null or undefined.',
      tags: [],
    },
    {
      uri: 'file:///workspace/dev-commander/crates/dc-editor-core/src/frame.rs',
      range: {
        start: { line: 29, character: 12 },
        end: { line: 29, character: 28 },
      },
      severity: 'hint',
      code: 'rust-analyzer',
      source: 'rust-analyzer',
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
          progress: null,
          message: 'Started',
          restartCount: 1,
        };

    this.servers = existing
      ? this.servers.map((s) => (s.kind === kind ? updated : s))
      : [...this.servers, updated];
    return updated;
  }

  async getDiagnostics(uri?: string): Promise<readonly LspDiagnostic[]> {
    if (!uri) {
      return [...this.diagnostics];
    }
    return this.diagnostics.filter((d) => d.uri === uri);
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
      completionTriggerCharacters: ['.', ':', '@', '/'],
      completionCommitCharacters: ['(', '.'],
      completionResolveProvider: true,
      signatureHelpTriggerCharacters: ['(', ','],
      signatureHelpRetriggerCharacters: [','],
      incrementalSync: true,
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
  private readonly docVersions = new Map<string, number>();
  private readonly capabilitiesCache = new Map<string, LspServerCapabilitiesSummary | null>();
  private documentSyncFlusher: ((filePath: string) => Promise<void>) | null = null;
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
  readonly serverLogs = this.logsSignal.asReadonly();
  readonly workspaceRoot = this.workspaceRootSignal.asReadonly();
  readonly workspaceRevision = this.workspaceRevisionSignal.asReadonly();
  readonly lastAppliedWorkspaceEditFiles = this.lastAppliedWorkspaceEditFilesSignal.asReadonly();
  readonly javaEnvironment = this.javaEnvironmentSignal.asReadonly();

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
      return {
        label: `${shortLspLabel(indexing.kind)}: Indexing${pctStr}`,
        tooltip: indexing.message ?? `${indexing.name} indexing workspace`,
        tone: 'indexing',
        primaryKind: indexing.kind,
      };
    }
    const errored = list.find((s) => s.state === 'error');
    if (errored) {
      return {
        label: `${shortLspLabel(errored.kind)}: Error`,
        tooltip: errored.message ?? `${errored.name} encountered an error — click to restart`,
        tone: 'error',
        primaryKind: errored.kind,
      };
    }
    const ready = list.filter((s) => s.state === 'ready');
    if (ready.length > 0) {
      const primary = ready[0];
      const names = ready.map((s) => shortLspLabel(s.kind)).join('/');
      return {
        label: `${names}: Ready`,
        tooltip: ready.map((s) => `${s.name}: ${s.message ?? 'Ready'}`).join(' | '),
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
        (diag.source?.toLowerCase().includes(query) ?? false)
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
      this.docVersions.clear();
      this.capabilitiesCache.clear();
      this.logsSignal.set({});
      this.diagnosticsSignal.set([]);
      this.selectedDiagnosticKeySignal.set(null);
      this.quickFixesSignal.set([]);
      this.activeFileUriSignal.set(null);
      this.workspaceRevisionSignal.update((rev) => rev + 1);
    }
    this.backend.setWorkspaceRoot?.(trimmed);
    void this.refresh();
  }

  resetWorkspace(): void {
    this.docVersions.clear();
    this.capabilitiesCache.clear();
    this.logsSignal.set({});
    this.activeFileUriSignal.set(null);
    this.selectedDiagnosticKeySignal.set(null);
    this.quickFixesSignal.set([]);
    this.statusMessageSignal.set(null);
    this.errorMessageSignal.set(null);
    this.workspaceRevisionSignal.update((rev) => rev + 1);
    if (this.injectedBackend !== null) {
      this.diagnosticsSignal.set([]);
    }
  }

  async didOpenDocument(filePath: string, languageId: string, text: string): Promise<void> {
    if (!filePath || !this.backend.didOpen) {
      return;
    }
    const uri = pathToFileUri(filePath);
    const nextVersion = (this.docVersions.get(uri) ?? 0) + 1;
    this.docVersions.set(uri, nextVersion);
    this.activeFileUriSignal.set(uri);
    try {
      await this.backend.didOpen(uri, languageId, nextVersion, text);
    } catch {
      // Ignore if no server handles this language.
    }
  }

  async didChangeDocument(filePath: string, text: string): Promise<void> {
    if (!filePath || !this.backend.didChange) {
      return;
    }
    const uri = pathToFileUri(filePath);
    const nextVersion = (this.docVersions.get(uri) ?? 0) + 1;
    this.docVersions.set(uri, nextVersion);
    try {
      await this.backend.didChange(uri, nextVersion, text);
    } catch {
      // Ignore if no server handles this language.
    }
  }

  async didSaveDocument(filePath: string, text?: string): Promise<void> {
    if (!filePath || !this.backend.didSave) {
      return;
    }
    try {
      await this.backend.didSave(pathToFileUri(filePath), text);
    } catch {
      // Ignore if no server handles this language.
    }
  }

  async didCloseDocument(filePath: string): Promise<void> {
    if (!filePath || !this.backend.didClose) {
      return;
    }
    const uri = pathToFileUri(filePath);
    this.docVersions.delete(uri);
    try {
      await this.backend.didClose(uri);
    } catch {
      // Ignore if no server handles this language.
    }
  }

  /**
   * Registers the workbench document-sync flusher so completion / hover requests can
   * synchronously flush any pending debounced `didChange` before querying the language server.
   */
  registerDocumentSyncFlusher(flusher: ((filePath: string) => Promise<void>) | null): void {
    this.documentSyncFlusher = flusher;
  }

  /**
   * Immediately flushes any pending debounced document edits for `filePath` to the language server.
   */
  async flushDocumentSync(filePath: string): Promise<void> {
    if (!filePath || !this.documentSyncFlusher) {
      return;
    }
    await this.documentSyncFlusher(filePath);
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
      this.capabilitiesCache.set(uri, caps);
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
        d.uri === uri &&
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

  async requestCodeLens(filePath: string): Promise<readonly LspCodeLens[]> {
    if (!this.backend.requestCodeLens) {
      return [];
    }
    return this.backend.requestCodeLens(pathToFileUri(filePath));
  }

  async applyWorkspaceEdit(edit: LspWorkspaceEdit): Promise<readonly string[]> {
    if (!this.backend.applyWorkspaceEdit) {
      return [];
    }
    return this.backend.applyWorkspaceEdit(edit);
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
          ...current.filter((d) => d.uri !== event.uri),
          ...event.diagnostics,
        ]);
        break;
      case 'statusChanged':
        this.serversSignal.update((list) => {
          const exists = list.some((s) => s.kind === event.status.kind);
          return exists
            ? list.map((s) => (s.kind === event.status.kind ? event.status : s))
            : [...list, event.status];
        });
        break;
      case 'progress':
        this.serversSignal.update((list) =>
          list.map((s) =>
            s.kind === event.kind
              ? {
                  ...s,
                  state: event.progress.done ? 'ready' : 'indexing',
                  progress: event.progress.done ? null : event.progress,
                  message: event.progress.done
                    ? 'Ready'
                    : (event.progress.message ?? event.progress.title),
                }
              : s,
          ),
        );
        break;
      case 'logMessage':
        this.logsSignal.update((prev) => {
          const existing = prev[event.kind] ?? [];
          const next = [...existing, event.message].slice(-200);
          return { ...prev, [event.kind]: next };
        });
        break;
      case 'applyEdit':
        if (this.backend.applyWorkspaceEdit) {
          void this.backend.applyWorkspaceEdit(event.edit);
        }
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
      this.serversSignal.update((list) => {
        const exists = list.some((s) => s.kind === updated.kind);
        return exists
          ? list.map((s) => (s.kind === updated.kind ? updated : s))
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
}

function shortLspLabel(kind: LspServerKind): string {
  switch (kind) {
    case 'typeScript':
      return 'TS';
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
  }
}
