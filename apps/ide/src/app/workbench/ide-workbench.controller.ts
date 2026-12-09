import {
  DestroyRef,
  ElementRef,
  Injectable,
  InjectionToken,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import type { CompareViewMode, FileCompareSaveEvent } from '@dev-commander/file-compare';
import type { FileComparePair } from '@dev-commander/file-compare/backend';
import {
  GIT_BACKEND_API,
  GitBranchReviewFinding,
  GitConflictThreeWayPayload,
  GitStatusSummary,
  WorkingTreeFile,
} from '@dev-commander/git-browser/backend';
import type { QuickNavMode, QuickNavTarget } from '@dev-commander/ide-workbench/search';
import {
  AgentSessionConflictEvent,
  AgentSessionsService,
  AiAgentLocationEvent,
  AiAgentPanelTab,
  AiAgentService,
  ManagedAgentSession,
  TodoItem,
  AiAssistantService,
  AiCodeApplyRequest,
  AiDiffReviewRequest,
  AiDiskFileSyncEvent,
  AnalysisLocationEvent,
  AnalysisPanelTab,
  ArchOpenLocationEvent,
  ArchRunAffectedTestsEvent,
  ArchitectureGraphService,
  AttachProcessItem,
  BookmarkEntry,
  BuildTargetRow,
  CliAgentLaunchRequest,
  CloneComparePayload,
  CodeAnalysisService,
  CollabFollowChangedEvent,
  CollabOpenLocationEvent,
  CollabService,
  CopyPathCopiedEvent,
  CopyReferenceFormatId,
  CopyReferenceOption,
  CreateGistDraft,
  CreateGistResult,
  DeadCodeRow,
  DebugLocationEvent,
  DebugService,
  DiagnosticsExportEvent,
  DockerComposeOpenFileEvent,
  DockerExecShellRequest,
  GeneratedFile,
  GitFileStatus,
  HttpClientService,
  HttpCompareResponsesEvent,
  HttpMethod,
  IdeSettingsDocument,
  InlineAiAcceptEvent,
  InlineCompletionStatusKind,
  InlineEditTurn,
  K8sPodShellRequest,
  MentionKind,
  K8sYamlDiffRequest,
  LaunchConfiguration,
  ListeningPortItem,
  LocalHistoryDialogMode,
  LocalHistoryLabelCreatedEvent,
  LocalHistoryLabelEvent,
  LocalHistoryRevertEvent,
  LocalHistorySelectionRange,
  LspDiagnostic,
  LspDocumentSymbol,
  LspServerKind,
  LspService,
  LspWorkspaceEdit,
  ManifestOpenRequest,
  MarketplaceService,
  NotificationRecord,
  PackageInstallRequest,
  PowerToolsTab,
  ProductivityNavigationTarget,
  ProductivityService,
  ProfilerLocationEvent,
  ProfilerService,
  ProjectExplorerActionEvent,
  ProjectExplorerService,
  ProjectTreeNode,
  RecentLocationEntry,
  RecoveryBufferItem,
  RemoteFileCompareRequest,
  RemoteSshTerminalRequest,
  RemoteWorkspaceService,
  RunConfiguration,
  ScratchFileEntry,
  ScriptRunRequest,
  SearchReplaceService,
  SecurityCenterService,
  SecurityLocationEvent,
  SecurityPanelTab,
  ServicesPanelTab,
  SettingsPageId,
  SettingsStoreService,
  SwitcherOpenTabItem,
  SwitcherToolWindowItem,
  TestDiffRequestEvent,
  TestLocationEvent,
  TestNode,
  TestRunnerService,
  TimelineDiffRequest,
  WORKSPACE_BACKEND_API,
  WebStudioHttpRequestEvent,
  WebStudioLocationEvent,
  WebStudioService,
  WorkbenchServicesStore,
  WorkspaceFileEntry,
  WorkspacePackagesService,
  WorkspaceSearchHit,
  fileUriToPath,
  parseFileLinkTarget,
  pathToFileUri,
  rankDefaultRootFiles,
  sameFsPath,
} from '@dev-commander/ide-workbench/tokens';
import type {
  TerminalAiCommandGenerator,
  TerminalErrorFixExplainer,
  TerminalExplainErrorEvent,
  TerminalSharedMode,
} from '@dev-commander/shell-console/ai-agent';
import type { ShellFileLinkEvent } from '@dev-commander/shell-console/backend';
import {
  BufferSummary,
  CreateBufferOptions,
  EditorBlameAnnotation,
  EditorBreakpoint,
  EditorCoverageLine,
  EditorDocumentLink,
  EditorGitHunk,
  EditorImageMetrics,
  EditorInlineDebugValue,
  EditorInlineDiagnostic,
  EditorNextEditProposal,
  EditorTabActionEvent,
  EditorWorkspaceEditPayload,
  InlineEditAnchor,
  InlineEditMentionChip,
  InlineEditMentionOption,
  LanguageId,
  StructureSymbol,
  SymbolKind,
  ViewportFrame,
  VimStatusDto,
  binaryFileCategoryLabel,
  detectSystemScreenReaderPreference,
  detectLanguageFromPath,
  extractBinaryErrorMessage,
  extractOutlineClient,
  formatImageByteSize,
  imageFormatLabel,
  isRasterImagePath,
  isUnsupportedBinaryError,
  isUnsupportedBinaryPath,
} from '@dev-commander/super-editor';
import type { SuperEditorComponent } from '@dev-commander/super-editor';
import {
  ActionCatalogService,
  BreadcrumbSegment,
  CommandHistoryService,
  ContextMenuItem,
  ContextMenuService,
  DcIconName,
  IconThemeService,
  KeyboardDispatcherService,
  LayoutService,
  MarkdownViewMode,
  PaletteExtraItem,
  ThemeService,
  ToastService,
} from '@dev-commander/ui-kit';
import {
  AppInfo,
  BackendCopyReferenceOption,
  IdeBackendApi,
  IgnoreFileKindDto,
  ShellProfile,
} from '../core/backend/ide-backend.api';
import { listenDesktopEvent, listenDragDropEvent } from '../core/backend/ipc';
import {
  BottomToolDescriptor,
  EditorWorkspacePanelKind,
  FileCompareHandle,
  GitBrowserHandle,
  GitBrowserTabKind,
  LeftToolDescriptor,
  ShellConsoleHandle,
} from './workbench.handles';

export type { BottomToolDescriptor, EditorWorkspacePanelKind, LeftToolDescriptor };

export interface PendingCreateIgnoreFile {
  readonly projectRoot: string;
  readonly projectId: string | null;
  readonly targetPath: string;
  readonly displayName: string;
  readonly isDir: boolean;
  readonly kind: IgnoreFileKindDto;
  readonly ignoreFileName: string;
  readonly ignoreFilePath: string;
  readonly relativeTarget: string;
}

const LEFT_STRIPE_TOOLS: readonly LeftToolDescriptor[] = [
  {
    id: 'project',
    label: 'Project',
    ariaLabel: 'Project Explorer',
    tooltip: 'Project Explorer (Cmd+1)',
    icon: 'folder',
  },
  {
    id: 'structure',
    label: 'Outline',
    ariaLabel: 'Structure Outline',
    tooltip: 'Structure Outline (Cmd+7)',
    icon: 'structure',
  },
  {
    id: 'npm',
    label: 'pnpm',
    ariaLabel: 'npm and pnpm Scripts',
    tooltip: 'npm / pnpm Scripts',
    icon: 'package',
  },
  {
    id: 'docker',
    label: 'Docker',
    ariaLabel: 'Docker and Registry Explorer',
    tooltip: 'Docker & Registry Explorer',
    icon: 'docker',
  },
  {
    id: 'tests',
    label: 'Tests',
    ariaLabel: 'Test Explorer and Coverage',
    tooltip: 'Test Explorer & Live Unit Testing (Cmd+4)',
    icon: 'flask',
  },
  {
    id: 'bookmarks',
    label: 'Marks',
    ariaLabel: 'Bookmarks',
    tooltip: 'Bookmarks',
    icon: 'bookmark',
  },
  {
    id: 'power-tools',
    label: 'Tools',
    ariaLabel: 'Power Tools (Scratches, SSR, TODOs, Timeline)',
    tooltip: 'Power Tools (Scratches, SSR, TODOs, Hierarchy, Timeline, Macros)',
    icon: 'layers',
  },
  {
    id: 'extensions',
    label: 'Ext',
    ariaLabel: 'Extensions and VS Code Importer',
    tooltip: 'Extensions & VS Code / WebStorm Importer (Cmd+Shift+X)',
    icon: 'puzzle',
  },
  {
    id: 'security',
    label: 'Security',
    ariaLabel: 'Security, Recovery and Diagnostics',
    tooltip: 'Security Center, Workspace Trust, Recovery & Diagnostics',
    icon: 'shield',
  },
  {
    id: 'analysis',
    label: 'Analysis',
    ariaLabel: 'Code Analysis, Metrics and Indexer',
    tooltip: 'Code Analysis, Complexity, Clones, Dead Code & Indexer',
    icon: 'activity',
  },
  {
    id: 'arch',
    label: 'Arch',
    ariaLabel: 'Architecture and Dependency Graph',
    tooltip: 'Architecture, Dependency Graph, Cycles & Impact Analysis',
    icon: 'network',
  },
  {
    id: 'marketplace',
    label: 'Market',
    ariaLabel: 'Plugin Marketplace and Extension Host',
    tooltip: 'Plugin Marketplace (Open VSX) & Sandboxed Extension Host',
    icon: 'store',
  },
];

const BOTTOM_PRIMARY_TOOLS: readonly BottomToolDescriptor[] = [
  { id: 'git', label: 'Git', icon: 'git-branch' },
  { id: 'terminal', label: 'Terminal', icon: 'terminal' },
  { id: 'find', label: 'Find', icon: 'search' },
  { id: 'compare', label: 'Compare', icon: 'git-diff' },
  { id: 'problems', label: 'Problems', icon: 'warning' },
  { id: 'todo', label: 'TODO', icon: 'check-square' },
  { id: 'debug', label: 'Debug', icon: 'debug' },
  { id: 'services', label: 'Services', icon: 'server' },
  { id: 'agent-sessions', label: 'Agent Sessions', icon: 'layers' },
];

const BOTTOM_OVERFLOW_TOOLS: readonly BottomToolDescriptor[] = [
  { id: 'web-studio', label: 'Web Studio', icon: 'globe' },
  { id: 'profiler', label: 'Profiler', icon: 'flame' },
  { id: 'remote', label: 'Remote / K8s', icon: 'cloud' },
];

const EXPANDABLE_BOTTOM_PANELS = new Set<string>([
  'git',
  'compare',
  'agent-sessions',
  'web-studio',
  'profiler',
  'remote',
]);

interface EditorFileTab {
  readonly id: string;
  readonly name: string;
  readonly path: string;
  readonly language: string;
  readonly lines: readonly { readonly text: string; readonly runnableScript?: string }[];
}

const INITIAL_FILES: readonly EditorFileTab[] = [
  {
    id: 'package.json',
    name: 'package.json',
    path: 'dev-commander/package.json',
    language: 'JSON',
    lines: [
      { text: '{' },
      { text: '  "name": "dev-commander-mono",' },
      { text: '  "packageManager": "pnpm@10.25.0",' },
      { text: '  "scripts": {' },
      { text: '    "start": "pnpm --filter @dev-commander/ide start",', runnableScript: 'start' },
      {
        text: '    "tauri:dev": "pnpm --filter @dev-commander/ide tauri:dev",',
        runnableScript: 'tauri:dev',
      },
      { text: '    "build": "pnpm --filter @dev-commander/ide build",', runnableScript: 'build' },
      { text: '    "test": "pnpm --filter @dev-commander/ide test",', runnableScript: 'test' },
      {
        text: '    "rust:lint": "cargo clippy --workspace --all-targets -- -D warnings",',
        runnableScript: 'rust:lint',
      },
      {
        text: '    "check": "pnpm format:check && pnpm lint && pnpm test && pnpm build && pnpm rust:test"',
        runnableScript: 'check',
      },
      { text: '  }' },
      { text: '}' },
    ],
  },
  {
    id: 'Cargo.toml',
    name: 'Cargo.toml',
    path: 'dev-commander/Cargo.toml',
    language: 'TOML / Rust',
    lines: [
      { text: '[workspace]' },
      { text: 'members = [' },
      { text: '  "crates/dc-core",' },
      { text: '  "crates/dc-editor-core",' },
      { text: '  "crates/dc-diff",' },
      { text: '  "crates/dc-git",' },
      { text: '  "crates/dc-shell",' },
      { text: '  "apps/ide/src-tauri",' },
      { text: ']' },
      { text: 'resolver = "2"' },
    ],
  },
  {
    id: 'app.ts',
    name: 'app.ts',
    path: 'dev-commander/apps/ide/src/app/app.ts',
    language: 'TypeScript (Angular 22)',
    lines: [
      { text: "import { Component, computed, inject, signal } from '@angular/core';" },
      { text: "import { ThemeService, LayoutService } from '@dev-commander/ui-kit';" },
      { text: '' },
      { text: '// Zoneless Angular 22 + Tauri 2 + Rust Super-Editor workbench' },
      { text: 'export class App {' },
      { text: '  readonly themeService = inject(ThemeService);' },
      { text: '  readonly layoutService = inject(LayoutService);' },
      { text: '}' },
    ],
  },
  {
    id: 'query.sql',
    name: 'query.sql',
    path: 'dev-commander/sql/workspace_metrics.sql',
    language: 'SQL',
    lines: [
      { text: 'SELECT module_name, language, crate_name, standalone_ready' },
      { text: 'FROM workspace_modules' },
      { text: "WHERE phase = 'stage-1'" },
      { text: 'ORDER BY priority ASC;' },
    ],
  },
];

const DEFAULT_SCRIPTS = [
  'start',
  'tauri:dev',
  'build',
  'test',
  'lint',
  'format:check',
  'rust:fmt',
  'rust:lint',
  'rust:test',
  'check',
] as const;

const LANGUAGE_DISPLAY_LABELS: Readonly<Record<LanguageId, string>> = {
  plainText: 'Plain Text',
  javaScript: 'JavaScript',
  typeScript: 'TypeScript',
  java: 'Java',
  rust: 'Rust',
  python: 'Python',
  sql: 'SQL',
  json: 'JSON',
  xml: 'XML',
  html: 'HTML',
  css: 'CSS',
  markdown: 'Markdown',
  dockerfile: 'Dockerfile',
  toml: 'TOML',
  yaml: 'YAML',
  http: 'HTTP',
  shell: 'Shell',
  svelte: 'Svelte',
  go: 'Go',
  c: 'C',
  cpp: 'C++',
  cSharp: 'C#',
  php: 'PHP',
  ruby: 'Ruby',
  kotlin: 'Kotlin',
  swift: 'Swift',
  bash: 'Bash',
  vue: 'Vue',
  graphQl: 'GraphQL',
  lua: 'Lua',
  zig: 'Zig',
  hcl: 'Terraform / HCL',
  protobuf: 'Protobuf',
};

/** Extracts a readable message from a rejected backend call (`DcError` DTO, `Error`, or string). */
export function describeBackendError(err: unknown): string {
  if (typeof err === 'string') {
    return err;
  }
  if (err && typeof err === 'object' && 'message' in err) {
    const message = (err as { message?: unknown }).message;
    return typeof message === 'string' ? message : '';
  }
  return '';
}

/** True when the backend refused an action because the workspace folder is not trusted. */
export function isRestrictedModeError(err: unknown): boolean {
  return /restricted mode/i.test(describeBackendError(err));
}

function basenameOf(path: string): string {
  const norm = path.replace(/\\/g, '/').replace(/\/+$/, '');
  const idx = norm.lastIndexOf('/');
  return idx >= 0 ? norm.slice(idx + 1) : norm;
}

function resolvePath(base: string, target: string): string {
  const normTarget = target.replace(/\\/g, '/');
  if (normTarget.startsWith('/') || /^[A-Za-z]:\//.test(normTarget)) {
    return target;
  }
  const cleanBase = base.replace(/\\/g, '/').replace(/\/+$/, '');
  return `${cleanBase}/${normTarget.replace(/^\.\//, '')}`;
}

export interface ExternalFileChangeSource {
  readDiskContent(path: string): Promise<string | null> | string | null;
  writeDiskContent?(path: string, content: string): Promise<void> | void;
  subscribe?(onChange: (paths: readonly string[]) => void): () => void;
}

/**
 * Optional DI source for external disk synchronization (defaults to `null` in production,
 * where real Tauri filesystem watcher events and `IdeBackendApi.readTextFile` are used).
 * Unit tests can provide a controlled fake via `TestBed` without any global window hooks.
 */
export const EXTERNAL_FILE_CHANGE_SOURCE = new InjectionToken<ExternalFileChangeSource | null>(
  'EXTERNAL_FILE_CHANGE_SOURCE',
  { providedIn: 'root', factory: () => null },
);

export function isPathInsideProjectRoot(
  rootPath: string | null | undefined,
  candidatePath: string | null | undefined,
): boolean {
  if (!rootPath || !candidatePath) {
    return false;
  }
  const normRoot = rootPath.replace(/\\/g, '/').replace(/\/+$/, '');
  const normCandidate = candidatePath.replace(/\\/g, '/');
  if (!normRoot || !normCandidate) {
    return false;
  }
  const isWinDrive = /^[a-zA-Z]:/.test(normRoot) || /^[a-zA-Z]:/.test(normCandidate);
  const rootCmp = isWinDrive ? normRoot.toLowerCase() : normRoot;
  const candCmp = isWinDrive ? normCandidate.toLowerCase() : normCandidate;
  return candCmp === rootCmp || candCmp.startsWith(`${rootCmp}/`);
}

function sameProjectRoot(a: string, b: string): boolean {
  const normA = a.trim().replace(/\\/g, '/').replace(/\/+$/, '');
  const normB = b.trim().replace(/\\/g, '/').replace(/\/+$/, '');
  if (!normA || !normB) {
    return false;
  }
  const isWinDrive = /^[a-zA-Z]:/.test(normA) || /^[a-zA-Z]:/.test(normB);
  return isWinDrive ? normA.toLowerCase() === normB.toLowerCase() : normA === normB;
}

export function toRelativeRepoPath(
  rawPath: string | null | undefined,
  repoRoot: string | null | undefined,
): string | null {
  if (!rawPath) {
    return null;
  }
  const normPath = rawPath.replace(/\\/g, '/');
  const normRoot = (repoRoot ?? '').replace(/\\/g, '/').replace(/\/+$/, '');
  if (normRoot) {
    const isWindowsDrive = /^[a-zA-Z]:\//.test(normRoot) || /^[a-zA-Z]:\//.test(normPath);
    if (isWindowsDrive) {
      if (normPath.toLowerCase().startsWith(`${normRoot.toLowerCase()}/`)) {
        return normPath.slice(normRoot.length + 1);
      }
    } else if (normPath.startsWith(`${normRoot}/`)) {
      return normPath.slice(normRoot.length + 1);
    }
  }
  if (normPath.startsWith('/') || /^[a-zA-Z]:\//.test(normPath)) {
    return null;
  }
  return normPath;
}

@Injectable()
export class IdeWorkbenchController {
  readonly themeService = inject(ThemeService);
  readonly iconThemeService = inject(IconThemeService);
  readonly layoutService = inject(LayoutService);
  readonly actionCatalog = inject(ActionCatalogService);
  readonly keyboardDispatcher = inject(KeyboardDispatcherService);
  readonly settingsStore = inject(SettingsStoreService);
  readonly httpClientService = inject(HttpClientService);
  readonly searchService = inject(SearchReplaceService);
  readonly lspService = inject(LspService);
  readonly explorerService = inject(ProjectExplorerService);
  readonly packagesService = inject(WorkspacePackagesService);
  readonly debugService = inject(DebugService);
  readonly testRunnerService = inject(TestRunnerService);
  readonly productivityService = inject(ProductivityService);
  readonly servicesStore = inject(WorkbenchServicesStore);
  readonly securityService = inject(SecurityCenterService);
  readonly codeAnalysisService = inject(CodeAnalysisService);
  readonly aiAgentService = inject(AiAgentService);
  readonly agentSessionsService = inject(AgentSessionsService);
  readonly aiAssistantService = inject(AiAssistantService);
  readonly webStudioService = inject(WebStudioService);
  readonly profilerService = inject(ProfilerService);
  readonly marketplaceService = inject(MarketplaceService);
  readonly remoteService = inject(RemoteWorkspaceService);
  readonly architectureService = inject(ArchitectureGraphService);
  readonly collabService = inject(CollabService);
  readonly commandHistory = inject(CommandHistoryService);
  private readonly gitBackend = inject(GIT_BACKEND_API);
  private readonly workspaceBackend = inject(WORKSPACE_BACKEND_API, { optional: true });
  private readonly contextMenu = inject(ContextMenuService);
  private readonly toastService = inject(ToastService);
  private readonly backend = inject(IdeBackendApi);
  private readonly destroyRef = inject(DestroyRef);

  readonly editorRef = signal<SuperEditorComponent | null>(null);

  /** True once the previous session is restored; only then is the session recorded again. */
  private readonly sessionRestoreDone = signal(false);
  /** Suppresses reactive session writes while transitioning between projects. */
  private readonly switchingProjectSession = signal(false);
  private sessionRestore: Promise<void> = Promise.resolve();
  private vcsOverlayGeneration = 0;
  private resolveEditorMounted: (editor: SuperEditorComponent) => void = () => undefined;
  private readonly editorMounted = new Promise<SuperEditorComponent>((resolve) => {
    this.resolveEditorMounted = resolve;
  });
  readonly shellRef = signal<ShellConsoleHandle | null>(null);
  private readonly pendingShellAction = signal<((shell: ShellConsoleHandle) => void) | null>(null);
  readonly gitBrowserRef = signal<GitBrowserHandle | null>(null);
  private readonly pendingGitBrowserAction = signal<((git: GitBrowserHandle) => void) | null>(null);
  readonly fileCompareRef = signal<FileCompareHandle | null>(null);
  readonly editorTabFocusMode = signal<boolean>(false);
  readonly activeVimStatus = signal<VimStatusDto | null>(null);

  readonly appInfo = signal<AppInfo | null>(null);
  readonly shellProfiles = signal<ShellProfile[]>([]);

  readonly files = signal<readonly EditorFileTab[]>(this.backend.isDesktop ? [] : INITIAL_FILES);
  readonly activeFileId = signal<string>(this.backend.isDesktop ? '' : 'package.json');
  readonly editorFontSize = signal<number>(13);
  readonly activeRunConfig = signal<string>(this.backend.isDesktop ? '' : 'tauri:dev');
  readonly lastRunMessage = signal<string>('Ready - Dev Commander Islands Workbench');
  readonly settingsOpen = signal<boolean>(false);
  readonly settingsInitialPage = signal<SettingsPageId>('appearance');
  readonly commandPaletteOpen = signal<boolean>(false);
  readonly generatorOpen = signal<boolean>(false);
  readonly inlineAiOpen = signal<boolean>(false);
  readonly inlineAiOriginalCode = signal<string>('');
  readonly switcherOpen = signal<boolean>(false);
  readonly recentLocationsOpen = signal<boolean>(false);
  readonly quickNavOpen = signal<boolean>(false);
  readonly quickNavMode = signal<QuickNavMode>('file');
  readonly saveAsModalOpen = signal<boolean>(false);
  readonly saveAsPathDraft = signal<string>('');
  readonly renameFileModalOpen = signal<boolean>(false);
  readonly renameFileTargetPath = signal<string>('');
  readonly renameFileDraft = signal<string>('');
  readonly pendingCreateIgnoreFile = signal<PendingCreateIgnoreFile | null>(null);
  readonly osFileDropActive = signal<boolean>(false);
  readonly powerSaveMode = signal<boolean>(false);
  readonly findInFilesReplaceMode = signal<boolean>(false);
  readonly powerToolsInitialTab = signal<PowerToolsTab>('scratches');
  readonly servicesInitialTab = signal<ServicesPanelTab>('tasks');
  readonly securityInitialTab = signal<SecurityPanelTab>('trust-security');
  readonly analysisInitialTab = signal<AnalysisPanelTab>('metrics');
  readonly aiAgentInitialTab = signal<AiAgentPanelTab>('agent');
  readonly activeGitRemoteUrl = signal<string | null>(null);

  // Prompt 034 modals: Copy Path/Reference, Create Gist, Local History Put Label
  readonly copyPathDialogOpen = signal<boolean>(false);
  readonly copyPathTarget = signal<string>('');
  readonly copyPathLine = signal<number | null>(1);
  readonly copyPathColumn = signal<number | null>(1);
  readonly copyPathOptions = signal<readonly CopyReferenceOption[] | null>(null);
  readonly createGistDialogOpen = signal<boolean>(false);
  readonly gistTargetFileName = signal<string>('snippet.ts');
  readonly gistTargetContent = signal<string>('');
  readonly historyLabelDialogOpen = signal<boolean>(false);
  readonly historyLabelTargetPath = signal<string>('');
  readonly localHistoryDialogOpen = signal<boolean>(false);
  readonly localHistoryMode = signal<LocalHistoryDialogMode>('file');
  readonly localHistoryTargetPath = signal<string>('');
  readonly localHistorySelectionRange = signal<LocalHistorySelectionRange | null>(null);
  readonly localHistoryCurrentContent = signal<string | null>(null);
  readonly defaultExternalTerminalDir = signal<string>('');

  // Browser fallback modal for opening a folder path when running without Tauri desktop dialog
  readonly folderModalOpen = signal<boolean>(false);
  readonly folderModalAttach = signal<boolean>(false);
  readonly folderPathDraft = signal<string>('');

  // External file change conflict dialog state (when a dirty open buffer is modified on disk)
  readonly externalFileConflict = signal<{
    readonly bufferId: string;
    readonly title: string;
    readonly path: string;
    readonly diskContent: string;
  } | null>(null);
  private readonly recentSelfSaves = new Map<string, number>();
  private readonly dismissedConflictContent = new Map<string, string>();
  private readonly externalFileSource = inject(EXTERNAL_FILE_CHANGE_SOURCE, { optional: true });
  private externalSyncInFlight = false;
  private gitStatusRefreshTimer: ReturnType<typeof setTimeout> | null = null;
  private gitStatusRefreshInFlight = false;

  readonly activeEditorBuffer = signal<BufferSummary | null>(null);
  readonly activeEditorFrame = signal<ViewportFrame | null>(null);
  readonly activeImageMetrics = signal<EditorImageMetrics | null>(null);
  readonly activeBufferIsImage = computed(() => {
    const buf = this.activeEditorBuffer();
    return Boolean(buf && isRasterImagePath(buf.path ?? buf.title));
  });
  readonly activeBufferText = signal<string>(
    this.backend.isDesktop ? '' : INITIAL_FILES[0].lines.map((l) => l.text).join('\n'),
  );
  private pendingActiveBufferTextFetch: {
    readonly bufferId: string;
    readonly promise: Promise<string>;
  } | null = null;
  readonly activeEditorGitHunks = signal<readonly EditorGitHunk[]>([]);
  readonly activeEditorBlameAnnotations = signal<readonly EditorBlameAnnotation[]>([]);
  readonly gitBranchLabel = signal<string>(this.backend.isDesktop ? '' : 'main');

  // Compare panel live override when comparing from Explorer, Git conflicts, or AI diff
  readonly compareModeOverride = signal<CompareViewMode | null>(null);
  readonly compareLeftLabel = signal<string>('Original');
  readonly compareRightLabel = signal<string>('Modified');
  readonly compareLeftPath = signal<string>('');
  readonly compareRightPath = signal<string>('');
  readonly compareMergeTargetPath = signal<string>('');
  readonly compareLeftContent = signal<string>('');
  readonly compareRightContent = signal<string>('');
  readonly compareBaseContent = signal<string>('');
  readonly compareMergeLeftContent = signal<string>('');
  readonly compareMergeRightContent = signal<string>('');
  readonly hasCustomCompare = signal<boolean>(false);
  readonly effectiveCompareMode = computed<CompareViewMode>(
    () =>
      this.compareModeOverride() ?? this.settingsStore.committed().versionControl.defaultDiffMode,
  );

  readonly activeProject = this.explorerService.activeProject;
  readonly activeProjectName = computed(
    () => this.activeProject()?.name ?? (this.backend.isDesktop ? 'No Project' : 'dev-commander'),
  );
  readonly activeProjectMonogram = computed(() => this.activeProject()?.monogram ?? 'DC');
  readonly activeProjectRoot = computed(
    () =>
      this.activeProject()?.rootPath ?? (this.backend.isDesktop ? '' : '/workspace/dev-commander'),
  );

  readonly availableScripts = computed<readonly string[]>(() => {
    const rootPkg = this.packagesService.packages()[0];
    if (rootPkg && rootPkg.scripts.length > 0) {
      return rootPkg.scripts.map((s) => s.name);
    }
    if (this.backend.isDesktop || !this.activeProject()) {
      return [];
    }
    return this.packagesService.report() ? [] : DEFAULT_SCRIPTS;
  });

  readonly npmScripts = DEFAULT_SCRIPTS;

  readonly activeFile = computed<EditorFileTab | null>(
    () => this.files().find((f) => f.id === this.activeFileId()) ?? this.files()[0] ?? null,
  );

  readonly activeFileDisplayPath = computed(() => {
    const buf = this.activeEditorBuffer();
    if (buf) {
      return buf.path ?? buf.title;
    }
    if (this.openEditorBufferCount() === 0) {
      return '';
    }
    return this.activeFile()?.path ?? '';
  });

  readonly activeFileDisplayName = computed(() => {
    const buf = this.activeEditorBuffer();
    if (buf) {
      return buf.title;
    }
    if (this.openEditorBufferCount() === 0) {
      return '';
    }
    return this.activeFile()?.name ?? '';
  });

  readonly activeFileDisplayLanguage = computed(() => {
    const buf = this.activeEditorBuffer();
    if (buf && isRasterImagePath(buf.path ?? buf.title)) {
      return `${imageFormatLabel(buf.path ?? buf.title, this.activeImageMetrics()?.mime ?? null)} Image`;
    }
    const frameLang = this.activeEditorFrame()?.language;
    if (frameLang) {
      return LANGUAGE_DISPLAY_LABELS[frameLang] ?? frameLang;
    }
    if (this.openEditorBufferCount() === 0) {
      return '';
    }
    return this.activeFile()?.language ?? '';
  });

  readonly statusImageDimensionsLabel = computed(() => {
    const img = this.activeImageMetrics();
    return img?.naturalWidth && img?.naturalHeight
      ? `${img.naturalWidth} x ${img.naturalHeight} px`
      : '';
  });

  readonly statusImageSizeLabel = computed(() => {
    const len = this.activeImageMetrics()?.byteLen ?? null;
    return len !== null && len > 0 ? formatImageByteSize(len) : '';
  });

  readonly statusImageZoomLabel = computed(() => {
    const img = this.activeImageMetrics();
    if (!img) {
      return '';
    }
    return img.fitMode ? `Fit (${img.zoomPct}%)` : `${img.zoomPct}%`;
  });

  readonly statusCaretLabel = computed(() => {
    const frame = this.activeEditorFrame();
    const caret = frame?.caret;
    if (!caret) {
      return 'Ln 1, Col 1';
    }
    const lineText = frame?.lines.find((l) => l.lineNumber === caret.line)?.text ?? '';
    if (lineText.includes('\t')) {
      const tabSize = Math.max(1, frame?.tabSize ?? frame?.indentStyle.size ?? 2);
      let visual = 0;
      let idx = 0;
      for (const ch of lineText) {
        if (idx >= caret.column - 1) {
          break;
        }
        visual = ch === '\t' ? visual + (tabSize - (visual % tabSize)) : visual + 1;
        idx += 1;
      }
      return `Ln ${caret.line}, Col ${visual + 1}`;
    }
    return `Ln ${caret.line}, Col ${caret.column}`;
  });

  readonly isScreenReaderModeActive = computed(() => {
    const app = this.settingsStore.committed().appearance;
    return (
      app.supportScreenReaders ||
      app.screenReaderMode === 'on' ||
      (app.screenReaderMode === 'auto' && detectSystemScreenReaderPreference())
    );
  });

  readonly statusVimLabel = computed(() => {
    const st = this.activeVimStatus();
    const mode = st?.mode ?? 'normal';
    const modeLabel =
      mode === 'insert'
        ? 'INSERT'
        : mode === 'visual'
          ? 'VISUAL'
          : mode === 'visualLine'
            ? 'V-LINE'
            : mode === 'visualBlock'
              ? 'V-BLOCK'
              : mode === 'replace'
                ? 'REPLACE'
                : mode === 'commandLine'
                  ? 'COMMAND'
                  : 'NORMAL';
    const parts = [`VIM ${modeLabel}`];
    if (st?.pendingKeys) {
      parts.push(st.pendingKeys);
    }
    if (st?.recordingRegister) {
      parts.push(`@${st.recordingRegister}`);
    }
    return parts.join(' ');
  });

  readonly statusLineEndingLabel = computed(() => {
    const eol = this.activeEditorFrame()?.lineEnding ?? 'lf';
    return eol.toUpperCase();
  });

  readonly statusEncodingLabel = computed(() => {
    const enc = this.activeEditorFrame()?.encoding ?? 'utf8';
    switch (enc) {
      case 'utf8Bom':
        return 'UTF-8 BOM';
      case 'utf16Le':
        return 'UTF-16 LE';
      case 'utf16Be':
        return 'UTF-16 BE';
      case 'windows1252':
        return 'Windows-1252';
      case 'latin1':
        return 'ISO-8859-1';
      default:
        return 'UTF-8';
    }
  });

  readonly statusIndentLabel = computed(() => {
    const frame = this.activeEditorFrame();
    const indent = frame?.indentStyle ?? { useTabs: false, size: 2 };
    const tabSize = frame?.tabSize ?? indent.size;
    return indent.useTabs ? `Tabs: ${tabSize}` : `${tabSize} spaces`;
  });

  readonly breadcrumbSegments = computed<readonly BreadcrumbSegment[]>(() => {
    if (this.showWelcomeScreen()) {
      return [];
    }
    return this.activeFileDisplayPath()
      .replace(/\\/g, '/')
      .split('/')
      .filter(Boolean)
      .map((label, idx) => ({ id: `${idx}-${label}`, label }));
  });

  readonly paletteWorkspaceFiles = signal<readonly WorkspaceFileEntry[]>([]);

  readonly paletteExtraItems = computed<readonly PaletteExtraItem[]>(() => {
    const items: PaletteExtraItem[] = [
      {
        id: 'open-folder',
        title: 'Open Project Folder...',
        detail: 'File > Open... (Cmd+O)',
        kind: 'action' as const,
        run: () => void this.openProjectFolder(false),
      },
      {
        id: 'attach-folder',
        title: 'Attach Project Folder to Workspace...',
        detail: 'File > Attach Project...',
        kind: 'action' as const,
        run: () => void this.openProjectFolder(true),
      },
    ];

    const seenPaths = new Set<string>();
    const normalizeKey = (p: string): string => p.replace(/\\/g, '/');

    for (const entry of this.paletteWorkspaceFiles()) {
      const key = normalizeKey(entry.filePath);
      if (seenPaths.has(key)) {
        continue;
      }
      seenPaths.add(key);
      items.push({
        id: `ws-file:${key}`,
        title: entry.fileName,
        detail: entry.relPath,
        kind: 'file' as const,
        run: () => void this.openFileInEditor(entry.filePath, 1, 1),
      });
    }

    for (const buf of this.editorRef()?.buffers() ?? []) {
      const targetPath = buf.path ?? buf.title;
      const key = normalizeKey(targetPath);
      if (seenPaths.has(key)) {
        continue;
      }
      seenPaths.add(key);
      items.push({
        id: `open-buf:${buf.id}`,
        title: buf.title,
        detail: buf.path ?? 'Open Buffer',
        kind: 'file' as const,
        run: () => {
          void this.editorRef()?.selectBuffer(buf.id);
        },
      });
    }

    if (!this.backend.isDesktop) {
      for (const file of this.files()) {
        const key = normalizeKey(file.path);
        if (seenPaths.has(key)) {
          continue;
        }
        seenPaths.add(key);
        items.push({
          id: file.id,
          title: file.name,
          detail: file.path,
          kind: 'file' as const,
          run: () => this.selectFile(file.id),
        });
      }
    }

    items.push({
      id: 'appearance',
      title: 'Appearance & Color Schemes',
      detail: 'Settings > Appearance & Behavior',
      kind: 'setting' as const,
      run: () => this.openSettings(),
    });

    return items;
  });

  readonly aiAgents = computed(() =>
    this.shellProfiles().filter((profile) => profile.kind === 'aiAgent'),
  );

  get isDesktop(): boolean {
    return this.backend.isDesktop;
  }

  readonly allowEmptyEditor: boolean = this.backend.isDesktop;

  readonly initialEditorBuffers: readonly CreateBufferOptions[] = this.backend.isDesktop
    ? []
    : INITIAL_FILES.map((file) => ({
        title: file.name,
        path: file.path,
        text: file.lines.map((l) => l.text).join('\n'),
      }));

  readonly leftStripeCatalog = LEFT_STRIPE_TOOLS;
  readonly bottomPrimaryTools = BOTTOM_PRIMARY_TOOLS;
  readonly bottomOverflowTools = BOTTOM_OVERFLOW_TOOLS;

  readonly pinnedLeftToolItems = computed<readonly LeftToolDescriptor[]>(() => {
    const pinnedIds = this.layoutService.pinnedLeftTools();
    return pinnedIds
      .map((id) => LEFT_STRIPE_TOOLS.find((t) => t.id === id))
      .filter((t): t is LeftToolDescriptor => t !== undefined);
  });

  readonly overflowLeftToolItems = computed<readonly LeftToolDescriptor[]>(() => {
    const pinnedSet = new Set(this.layoutService.pinnedLeftTools());
    return LEFT_STRIPE_TOOLS.filter((t) => !pinnedSet.has(t.id));
  });

  readonly isOverflowLeftToolActive = computed<boolean>(() => {
    const dock = this.layoutService.leftDock();
    if (!dock.open) {
      return false;
    }
    return this.overflowLeftToolItems().some(
      (t) => t.id === dock.primaryToolId || t.id === dock.secondaryToolId,
    );
  });

  readonly activeOverflowBottomTool = computed<BottomToolDescriptor | null>(() => {
    const activeId = this.layoutService.bottomDock().activeToolId;
    return BOTTOM_OVERFLOW_TOOLS.find((t) => t.id === activeId) ?? null;
  });

  readonly canOpenActiveBottomInEditorTab = computed<boolean>(() =>
    EXPANDABLE_BOTTOM_PANELS.has(this.layoutService.bottomDock().activeToolId),
  );

  readonly activeEditorWorkspacePanel = signal<EditorWorkspacePanelKind | null>(null);

  readonly activeEditorWorkspacePanelMeta = computed<{
    readonly title: string;
    readonly icon: DcIconName;
  } | null>(() => {
    switch (this.activeEditorWorkspacePanel()) {
      case 'git':
        return { title: 'Git Log & Changes', icon: 'git-branch' };
      case 'compare':
        return { title: 'File Compare & Merge', icon: 'git-diff' };
      case 'web-studio':
        return { title: 'Web Studio', icon: 'globe' };
      case 'profiler':
        return { title: 'Performance Profiler', icon: 'flame' };
      case 'remote':
        return { title: 'Remote & Kubernetes', icon: 'cloud' };
      case 'arch':
        return { title: 'Architecture & Dependency Graph', icon: 'network' };
      case 'agent-sessions':
        return { title: 'Agent Sessions Center', icon: 'layers' };
      default:
        return null;
    }
  });

  readonly isMacPlatform = computed<boolean>(() => {
    const infoOs = this.appInfo()?.os?.toLowerCase() ?? '';
    if (infoOs.includes('mac') || infoOs.includes('darwin')) {
      return true;
    }
    return (
      typeof navigator !== 'undefined' && /mac/i.test(navigator.platform || navigator.userAgent)
    );
  });

  /** On macOS Desktop, hide the duplicate HTML menu bar since native macOS menu bar is installed. */
  readonly showInAppMenuBar = computed<boolean>(
    () => !this.backend.isDesktop || !this.isMacPlatform(),
  );

  readonly openEditorBufferCount = computed<number>(() => {
    const editor = this.editorRef();
    return editor && typeof editor.buffers === 'function'
      ? editor.buffers().length
      : this.initialEditorBuffers.length;
  });

  readonly openTabPaths = computed<readonly string[]>(() => {
    const editor = this.editorRef();
    if (editor && typeof editor.buffers === 'function') {
      return editor
        .buffers()
        .map((buf) => buf.path ?? buf.title)
        .filter((p): p is string => Boolean(p && p.trim().length > 0));
    }
    return this.files()
      .map((f) => f.path)
      .filter((p) => p.trim().length > 0);
  });

  readonly showWelcomeScreen = computed<boolean>(
    () => this.activeEditorWorkspacePanel() === null && this.openEditorBufferCount() === 0,
  );

  readonly recentWelcomeProjects = computed(() =>
    this.explorerService.recentProjects().slice(0, 5),
  );

  private readonly lspOutlineSymbols = signal<readonly StructureSymbol[]>([]);
  private lspOutlineSeq = 0;

  readonly activeOutlineSymbols = computed<readonly StructureSymbol[]>(() => {
    const fromLsp = this.lspOutlineSymbols();
    if (fromLsp.length > 0) {
      return fromLsp;
    }
    const text = this.activeBufferText();
    const lang = detectLanguageFromPath(this.activeFileDisplayPath());
    return extractOutlineClient(text, lang);
  });

  readonly activeEditorBreakpoints = computed<readonly EditorBreakpoint[]>(() => {
    const path = this.activeFileDisplayPath();
    return this.debugService.breakpointsForFile(path).map((bp) => ({
      lineNumber: bp.line,
      kind: bp.logMessage ? 'logpoint' : bp.condition ? 'conditional' : 'line',
      condition: bp.condition ?? undefined,
      hitCondition: bp.hitCondition ?? undefined,
      logMessage: bp.logMessage ?? undefined,
      enabled: bp.enabled && !this.debugService.breakpointsMuted(),
    }));
  });

  readonly activeEditorInlineDebugValues = computed<readonly EditorInlineDebugValue[]>(() => {
    const path = this.activeFileDisplayPath();
    return this.debugService.inlineValuesForFile(path).map((item) => ({
      lineNumber: item.line,
      label: `${item.name} = ${item.value}`,
      changed: item.changed,
    }));
  });

  readonly activeEditorDebugLine = computed<number | null>(() => {
    const activeDebugFile = this.debugService.activeFile();
    if (!activeDebugFile) {
      return null;
    }
    const current = this.activeFileDisplayPath();
    if (sameFsPath(activeDebugFile, current)) {
      return this.debugService.activeLine();
    }
    return null;
  });

  readonly activeEditorCoverageLines = computed<readonly EditorCoverageLine[]>(() => {
    const path = this.activeFileDisplayPath();
    return this.testRunnerService.gutterCoverageForFile(path).map((item) => ({
      lineNumber: item.line,
      status: item.status,
      hits: item.hits,
    }));
  });

  readonly activeEditorInlineDiagnostics = computed<readonly EditorInlineDiagnostic[]>(() => {
    const current = this.activeFileDisplayPath();
    if (!current) {
      return [];
    }
    return this.lspService
      .diagnostics()
      .filter((diag) => sameFsPath(diag.uri, current))
      .map((diag) => ({
        lineNumber: diag.range.start.line,
        severity: diag.severity === 'information' ? 'info' : diag.severity,
        message: diag.message,
        source: diag.source ?? undefined,
        code: diag.code ?? undefined,
      }));
  });

  readonly followingUserName = computed<string | null>(
    () => this.collabService.followingParticipant()?.name ?? null,
  );

  readonly activeTerminalSharedMode = computed<TerminalSharedMode>(() => {
    if (!this.collabService.sessionActive()) {
      return 'none';
    }
    const sharedTerm = this.collabService
      .sharedResources()
      .find((item) => item.kind === 'terminal' && item.shared);
    if (!sharedTerm) {
      return 'none';
    }
    return sharedTerm.access === 'readWrite' ? 'readWrite' : 'readOnly';
  });

  readonly activeBottomToolLabel = computed(() => {
    switch (this.layoutService.bottomDock().activeToolId) {
      case 'git':
        return 'Git Log';
      case 'terminal':
        return 'Terminal';
      case 'find':
        return 'Find';
      case 'compare':
        return 'Compare';
      case 'problems':
        return 'Problems';
      case 'debug':
        return 'Debug';
      case 'services':
        return 'Services';
      case 'web-studio':
        return 'Web Studio';
      case 'profiler':
        return 'Profiler';
      case 'remote':
        return 'Remote / K8s';
      default:
        return 'Panel';
    }
  });

  readonly switcherOpenTabs = computed<readonly SwitcherOpenTabItem[]>(() => {
    const editor = this.editorRef();
    if (!editor) {
      return [];
    }
    const root = this.activeProjectRoot().replace(/\\/g, '/').replace(/\/+$/, '');
    const prefix = root ? `${root}/` : '';
    return editor.buffers().map((buf) => {
      const filePath = buf.path ?? buf.title;
      const norm = filePath.replace(/\\/g, '/');
      const relPath = prefix && norm.startsWith(prefix) ? norm.slice(prefix.length) : norm;
      return {
        id: buf.id,
        title: buf.title,
        filePath,
        relPath,
        dirty: buf.dirty,
      };
    });
  });

  readonly activeSwitcherTabId = computed<string>(
    () => this.activeEditorBuffer()?.id ?? this.editorRef()?.activeBufferId() ?? '',
  );

  readonly unsavedCloseModalOpen = signal<boolean>(false);
  private readonly pendingUnsavedAction = signal<
    | { readonly kind: 'closeWindow' }
    | { readonly kind: 'switchProject'; readonly path: string }
    | null
  >(null);
  readonly pendingUnsavedActionKind = computed<'closeWindow' | 'switchProject'>(
    () => this.pendingUnsavedAction()?.kind ?? 'closeWindow',
  );
  readonly unsavedCancelBtn = signal<ElementRef<HTMLButtonElement> | null>(null);
  readonly lspStatusPopoverOpen = signal(false);
  readonly mcpStatusPopoverOpen = signal(false);
  readonly inlineCompletionPopoverOpen = signal(false);
  readonly inlineEditMentionOptions = signal<readonly InlineEditMentionOption[]>([]);
  private inlineEditAbortController: AbortController | null = null;
  private inlineEditHistory: InlineEditTurn[] = [];
  readonly nextEditActive = computed<boolean>(
    () => this.settingsStore.committed().codeCompletion.nextEditMode !== 'off',
  );
  readonly inlineCompletionStatusBarState = computed<InlineCompletionStatusKind>(() => {
    const cc = this.settingsStore.committed().codeCompletion;
    const lt = this.settingsStore.committed().languagesAndTools;
    if (cc.inlineCompletionMode === 'off' || !lt.aiInlineCompletionEnabled) {
      return 'off';
    }
    const backendStatus = this.aiAssistantService.inlineCompletionStatus();
    if (backendStatus) {
      return backendStatus.state;
    }
    if (cc.inlineCompletionMode === 'cloud') {
      return cc.cloudCompletionConsent && this.aiAssistantService.hasConfiguredProvider()
        ? 'cloud'
        : 'noModel';
    }
    return 'noModel';
  });
  readonly inlineCompletionStatusBarLabel = computed<string>(() => {
    switch (this.inlineCompletionStatusBarState()) {
      case 'local':
        return 'AI: Local';
      case 'cloud':
        return 'AI: Cloud';
      case 'off':
        return 'AI: Off';
      case 'noModel':
      default:
        return 'AI: No Model';
    }
  });
  readonly inlineCompletionStatusBarTooltip = computed<string>(() => {
    const st = this.aiAssistantService.inlineCompletionStatus();
    if (st) {
      const targetMs =
        st.state === 'cloud' ? st.telemetry.targetCloudMs : st.telemetry.targetLocalMs;
      const lat =
        st.telemetry.sampleCount > 0 && st.telemetry.p50LatencyMs != null
          ? ` | p50 ${st.telemetry.p50LatencyMs}ms (target < ${targetMs}ms)`
          : ` | target < ${targetMs}ms`;
      const desc =
        st.state === 'local'
          ? `Local FIM (${st.activeModel ?? 'Ollama'})`
          : st.state === 'cloud'
            ? `Cloud FIM (${st.activeProviderLabel ?? st.cloudProviderLabel ?? 'Cloud'})`
            : st.state === 'off'
              ? 'Inline completion is turned off'
              : st.cloudOptInRecommended
                ? 'No local Ollama model running; Cloud opt-in available'
                : 'No inline completion model available';
      return `${desc}${lat}`;
    }
    return 'Inline completion status. Click to switch Local / Cloud / Off or configure a model.';
  });
  readonly showCloudCompletionOnboarding = computed<boolean>(() => {
    const cc = this.settingsStore.committed().codeCompletion;
    if (cc.cloudOnboardingDismissed || cc.cloudCompletionConsent) {
      return false;
    }
    const st = this.aiAssistantService.inlineCompletionStatus();
    return Boolean(st?.cloudOptInRecommended);
  });
  readonly mcpStatusBarLabel = computed<string>(() => {
    const st = this.aiAssistantService.ideMcpStatus();
    if (!st.running) {
      return 'MCP: Off';
    }
    const clients = st.connectedClients.length;
    const portPart = st.port ? `:${st.port}` : 'On';
    return clients > 0 ? `MCP ${portPart} (${clients})` : `MCP ${portPart}`;
  });
  readonly mcpStatusBarTooltip = computed<string>(() => {
    const st = this.aiAssistantService.ideMcpStatus();
    if (!st.running) {
      return 'IDE MCP Server is stopped. Click to start or inspect.';
    }
    return `IDE MCP Server listening on ${st.url ?? '127.0.0.1'} (${st.exposedToolCount} tools, ${st.connectedClients.length} client(s))`;
  });
  readonly dirtyBuffers = computed(() =>
    (this.editorRef()?.buffers() ?? []).filter((b) => b.dirty),
  );
  readonly hasDirtyBuffers = computed(() => this.dirtyBuffers().length > 0);
  private syncedTrustWorkspace: string | null = null;
  private syncingTrustFromBackend = false;
  private trustSyncGeneration = 0;
  private lastBackendTrustState: { readonly root: string; readonly trusted: boolean } | null = null;
  private hasHadWorkspaceRoot = false;
  private lastRecordedLocation: {
    readonly filePath: string;
    readonly line: number;
    readonly changed: boolean;
  } | null = null;
  private paletteSearchTimer: ReturnType<typeof setTimeout> | null = null;
  private paletteFileQuerySeq = 0;

  constructor() {
    this.destroyRef.onDestroy(() => {
      if (this.paletteSearchTimer !== null) {
        clearTimeout(this.paletteSearchTimer);
        this.paletteSearchTimer = null;
      }
    });

    // Hydrate IDE MCP Server live status + event channel immediately at startup so the status bar
    // pill, approval dialog, elicitation dialog, and `ide_open_file`/`ide_show_diff` tools work
    // even before the user opens the AI Assistant panel.
    void this.aiAssistantService
      .ensureMcpEventSubscriptions()
      .then(() => this.aiAssistantService.refreshIdeMcpState());

    let lastHandledMcpOpenSeq = 0;
    effect(() => {
      const ev = this.aiAssistantService.ideMcpOpenFileEvent();
      if (!ev || ev.seq <= lastHandledMcpOpenSeq) {
        return;
      }
      lastHandledMcpOpenSeq = ev.seq;
      void this.sessionRestore
        .then(() => this.editorMounted)
        .then(() => this.openFileInEditor(ev.path, ev.line ?? 1, ev.column ?? 1));
    });

    let lastHandledMcpDiffSeq = 0;
    effect(() => {
      const ev = this.aiAssistantService.ideMcpShowDiffEvent();
      if (!ev || ev.seq <= lastHandledMcpDiffSeq) {
        return;
      }
      lastHandledMcpDiffSeq = ev.seq;
      this.openCustomDiff({
        leftLabel: ev.leftLabel,
        rightLabel: ev.rightLabel,
        leftContent: ev.leftContent,
        rightContent: ev.rightContent,
        leftPath: ev.filePath ?? undefined,
      });
    });

    effect(() => {
      const editor = this.editorRef();
      if (editor) {
        this.resolveEditorMounted(editor);
      }
    });

    effect(() => {
      const activePath = this.activeFileDisplayPath();
      if (activePath && !this.showWelcomeScreen()) {
        void this.lspService.refreshRegistry(activePath);
        void this.lspService.checkLanguagePackSuggestion(activePath);
      } else {
        this.lspService.dismissLanguagePackSuggestion();
      }
    });

    // Live-sync Code Completion inline FIM & Next-Edit settings into AiAssistantService (zero dead options).
    effect(() => {
      const _root = this.activeProjectRoot();
      void _root;
      const cc = this.settingsStore.committed().codeCompletion;
      const lt = this.settingsStore.committed().languagesAndTools;
      const _providers = this.aiAssistantService.providers();
      void _providers;
      const mappedMode =
        cc.inlineCompletionMode === 'off' || !lt.aiInlineCompletionEnabled
          ? 'disabled'
          : cc.inlineCompletionMode === 'cloud'
            ? cc.cloudCompletionConsent
              ? 'cloudFim'
              : 'disabled'
            : 'localFim';
      this.aiAssistantService.setInlineCompletionMode(mappedMode);
      if (cc.localFimBaseUrl) {
        this.aiAssistantService.setLocalFimBaseUrl(cc.localFimBaseUrl);
      }
      if (cc.localFimModel) {
        this.aiAssistantService.setLocalFimModel(cc.localFimModel);
      }
      const mappedNextEditMode =
        cc.nextEditMode === 'local'
          ? 'localEditModel'
          : cc.nextEditMode === 'cloud'
            ? 'cloudFastModel'
            : 'disabled';
      this.aiAssistantService.setNextEditConfig(
        mappedNextEditMode,
        cc.nextEditModel,
        cc.nextEditBaseUrl || cc.localFimBaseUrl,
      );
      const statusQueryMode =
        cc.inlineCompletionMode === 'off' || !lt.aiInlineCompletionEnabled
          ? 'disabled'
          : cc.inlineCompletionMode === 'cloud'
            ? 'cloudFim'
            : 'localFim';
      untracked(() => {
        void this.aiAssistantService.refreshInlineCompletionStatus(
          statusQueryMode,
          cc.cloudCompletionConsent,
          cc.localFimBaseUrl,
          cc.localFimModel || null,
        );
      });
    });

    // Record open editor tabs and the expanded project tree for the next start.
    effect(() => {
      const editor = this.editorRef();
      if (!editor || !this.sessionRestoreDone() || this.switchingProjectSession()) {
        return;
      }
      const buffers = editor.buffers();
      const activeId = editor.activeBufferId();
      const openProjects = this.explorerService.openProjects();
      const openFiles = buffers.map((b) => b.path).filter((p): p is string => !!p);
      const activeFile = buffers.find((b) => b.id === activeId)?.path ?? null;
      untracked(() => {
        this.layoutService.updateSession({ openFiles, activeFile });
        for (const proj of openProjects) {
          const projFiles = openFiles.filter((p) => isPathInsideProjectRoot(proj.rootPath, p));
          const projActive =
            activeFile && projFiles.includes(activeFile)
              ? activeFile
              : (projFiles[projFiles.length - 1] ?? null);
          this.layoutService.updateProjectSession(proj.rootPath, {
            openFiles: projFiles,
            activeFile: projActive,
          });
        }
      });
    });
    effect(() => {
      const openProjects = this.explorerService.openProjects();
      if (
        !this.sessionRestoreDone() ||
        this.switchingProjectSession() ||
        this.explorerService.expandedRestorePending() ||
        openProjects.length === 0
      ) {
        return;
      }
      const expandedPaths = [...this.explorerService.expandedPaths()];
      untracked(() => {
        this.layoutService.updateSession({ expandedPaths });
        for (const proj of openProjects) {
          const projExpanded = expandedPaths.filter((p) =>
            isPathInsideProjectRoot(proj.rootPath, p),
          );
          this.layoutService.updateProjectSession(proj.rootPath, {
            expandedPaths: projExpanded,
          });
        }
      });
    });

    // "Scroll to source": keep the Project tree selection on the active editor tab.
    // Covers every way the active tab changes (click, keyboard, closing a tab,
    // session restore) and catches up when the Project panel is shown again.
    const activeEditorFilePath = computed(() => this.activeEditorBuffer()?.path ?? null);
    effect(() => {
      const filePath = activeEditorFilePath();
      const enabled = this.settingsStore.committed().directories.selectOpenedFile;
      const dock = this.layoutService.leftDock();
      const projectPanelShown =
        dock.open && (dock.primaryToolId === 'project' || dock.secondaryToolId === 'project');
      const hasProjects = this.explorerService.openProjects().length > 0;
      if (!filePath || !enabled || !projectPanelShown || !hasProjects) {
        return;
      }
      untracked(() => void this.explorerService.selectOpenedFile(filePath));
    });

    effect(() => {
      const shell = this.shellRef();
      const pending = this.pendingShellAction();
      if (shell && pending) {
        this.pendingShellAction.set(null);
        pending(shell);
      }
    });

    effect(() => {
      const git = this.gitBrowserRef();
      const pending = this.pendingGitBrowserAction();
      if (git && pending) {
        this.pendingGitBrowserAction.set(null);
        pending(git);
      }
    });

    effect(() => {
      const activeProj = this.activeProject();
      const root = this.activeProjectRoot();
      untracked(() => {
        if (!root || (this.hasHadWorkspaceRoot && !activeProj)) {
          if (this.hasHadWorkspaceRoot || this.backend.isDesktop) {
            this.resetWorkspaceState();
          } else {
            this.paletteWorkspaceFiles.set([]);
          }
          return;
        }
        this.hasHadWorkspaceRoot = true;
        this.securityService.setCurrentWorkspace(root);
        this.lspService.setWorkspaceRoot(root);
        this.searchService.setWorkspaceRoot(root);
        this.aiAgentService.setWorkspaceRoot(root);
        this.testRunnerService.setWorkspaceRoot(root);
        this.paletteWorkspaceFiles.set([]);
        void this.lspService.initialize();
        void this.debugService.initialize(root);
        void this.aiAssistantService.initialize(root);
        void this.backend.watchWorkspaceFiles(root);
        void this.refreshProjectContext(root);
        if (this.backend.isDesktop && this.syncedTrustWorkspace !== root) {
          this.syncedTrustWorkspace = root;
          this.syncingTrustFromBackend = true;
          this.lastBackendTrustState = null;
          const syncGen = ++this.trustSyncGeneration;
          void this.codeAnalysisService.hydrateWorkspace(root);
          void this.architectureService.hydrateWorkspace(root);
          void this.productivityService.hydrateWorkspace(root);
          void this.servicesStore.hydrateWorkspace(root);
          void this.webStudioService.hydrateWorkspace(root);
          void this.profilerService.hydrateDesktop();
          this.marketplaceService.setWorkspaceRoot(root);
          void this.marketplaceService.refreshLiveCatalog();
          void this.remoteService.hydrateWorkspace(root);
          void this.backend
            .checkWorkspaceTrusted(root)
            .then((backendTrusted) => {
              if (syncGen !== this.trustSyncGeneration || this.activeProjectRoot() !== root) {
                return;
              }
              if (backendTrusted === true || backendTrusted === false) {
                this.lastBackendTrustState = { root, trusted: backendTrusted };
                this.securityService.syncTrustFromBackend(root, backendTrusted);
              }
            })
            .catch(() => {
              // Keep existing trust state if backend query fails.
            })
            .finally(() => {
              if (syncGen === this.trustSyncGeneration) {
                this.syncingTrustFromBackend = false;
              }
            });
        }
      });
    });

    effect(() => {
      const trusted = this.securityService.workspaceTrusted();
      const root = this.activeProjectRoot();
      this.aiAgentService.setWorkspaceTrusted(trusted);
      this.remoteService.setWorkspaceTrusted(trusted);
      this.marketplaceService.setWorkspaceTrusted(trusted);
      if (this.backend.isDesktop && root && !this.syncingTrustFromBackend) {
        if (
          this.lastBackendTrustState &&
          this.lastBackendTrustState.root === root &&
          this.lastBackendTrustState.trusted === trusted
        ) {
          return;
        }
        this.lastBackendTrustState = { root, trusted };
        void (
          trusted
            ? this.backend.trustWorkspaceFolder(root)
            : this.backend.revokeWorkspaceTrust(root)
        ).catch(() => {
          // Non-fatal persistence error; backend trust check enforces state on next call.
        });
      }
    });

    effect(() => {
      const dirty = this.hasDirtyBuffers();
      void this.backend.setUnsavedChangesState(dirty).catch(() => {
        // Ignore when running outside Tauri desktop runtime.
      });
    });

    effect(() => {
      const modified = this.lspService.lastAppliedWorkspaceEditFiles();
      if (modified.length > 0) {
        if (this.backend.isDesktop) {
          void this.editorRef()?.syncFromBackendState();
        } else {
          void this.syncOpenFilesWithDisk(modified);
        }
      }
    });

    effect(() => {
      const editor = this.editorRef();
      const paths = (editor?.buffers() ?? [])
        .map((buf) => buf.path?.trim() ?? '')
        .filter((p) => p.length > 0);
      this.searchService.openFiles.set(paths);
    });

    effect(() => {
      if (this.unsavedCloseModalOpen()) {
        queueMicrotask(() => this.unsavedCancelBtn()?.nativeElement.focus());
      }
    });

    effect(() => {
      const sizePx = this.editorFontSize();
      if (typeof document !== 'undefined') {
        document.documentElement.style.setProperty('--dc-font-size-code', `${sizePx}px`);
      }
    });

    effect(() => {
      const bufferPath = activeEditorFilePath();
      const root = this.activeProjectRoot();
      const showBlame = this.settingsStore.committed().versionControl.showInlineBlame;
      const skipHeavyOverlays = Boolean(
        this.activeEditorBuffer()?.largeFileProfile?.disableLspSync,
      );
      if (bufferPath) {
        this.productivityService.setActiveFilePath(bufferPath);
      }
      if (root && bufferPath && !skipHeavyOverlays) {
        void this.refreshActiveEditorVcsOverlays(bufferPath, showBlame);
      } else {
        this.activeEditorGitHunks.set([]);
        this.activeEditorBlameAnnotations.set([]);
      }
    });

    effect(() => {
      const bufferPath = activeEditorFilePath();
      const caretLine = this.activeEditorFrame()?.caret?.line ?? 1;
      if (bufferPath) {
        this.collabService.setActiveEditorLocation(bufferPath, caretLine);
      }
    });

    effect(() => {
      const editor = this.editorRef();
      const openPaths = (editor?.buffers() ?? [])
        .map((b) => b.path)
        .filter((p): p is string => Boolean(p));
      this.productivityService.syncOpenFilePaths(openPaths);
    });

    effect(() => {
      const bufferPath = this.activeEditorBuffer()?.path ?? '';
      const text = this.activeBufferText();
      if (!bufferPath || (this.backend.isDesktop && !text)) {
        return;
      }
      const normRoot = this.activeProjectRoot().replace(/\\/g, '/').replace(/\/+$/, '');
      const normPath = bufferPath.replace(/\\/g, '/');
      const relPath =
        normRoot && normPath.startsWith(`${normRoot}/`)
          ? normPath.slice(normRoot.length + 1)
          : normPath;
      this.productivityService.syncActiveFileTodos(normPath, relPath, text);
    });

    const unregisterMacroListener = this.actionCatalog.addExecutionListener((actionId, label) => {
      if (this.productivityService.recordingMacro() && !actionId.startsWith('macro.')) {
        this.productivityService.recordMacroStep(actionId, label);
      }
    });
    this.destroyRef.onDestroy(() => {
      unregisterMacroListener();
      this.productivityService.setSsrFileWriter(null);
      this.productivityService.setHttpScratchRunner(null);
      this.servicesStore.setTaskExecutionDelegate(null);
      this.servicesStore.setPortStopDelegate(null);
      this.securityService.setVulnerabilityFixRunner(null);
      this.remoteService.setWorkspaceFileDelegate(null);
    });

    this.productivityService.setSsrFileWriter(async (payload) => {
      const filePath = payload.filePath;
      if (!filePath) {
        return false;
      }
      if (this.backend.isDesktop) {
        try {
          const diskText = await this.backend.readTextFile(filePath);
          const lines = diskText.split('\n');
          const idx = payload.line - 1;
          if (idx < 0 || idx >= lines.length || !lines[idx].includes(payload.matchedText)) {
            return false;
          }
          lines[idx] = lines[idx].replace(payload.matchedText, payload.replacementText);
          const nextText = lines.join('\n');
          await this.backend.writeTextFile(filePath, nextText);
          const activeBuf = this.activeEditorBuffer();
          if (activeBuf?.path === filePath) {
            await this.editorRef()?.reloadBufferContent(activeBuf.id, nextText);
            this.activeBufferText.set(nextText);
          }
          return true;
        } catch (err) {
          this.toastService.show('Failed to apply SSR replacement to disk', {
            detail: err instanceof Error ? err.message : String(err),
            severity: 'error',
          });
          return false;
        }
      }
      return true;
    });

    this.productivityService.setHttpScratchRunner(async (content) => {
      const doc = await this.httpClientService.parseHttpText(content);
      const firstBlock = doc.requests[0];
      if (!firstBlock) {
        return {
          status: 'error',
          output: 'No valid HTTP request block found in scratch file.',
        };
      }
      this.httpClientService.loadRequestBlock(firstBlock);
      const response = await this.httpClientService.sendRequest();
      if (!response) {
        return {
          status: 'error',
          output: this.httpClientService.errorMessage() ?? 'HTTP request execution failed.',
        };
      }
      const ok = response.status >= 200 && response.status < 400;
      return {
        status: ok ? 'ok' : 'error',
        output: `${firstBlock.method} ${firstBlock.url} -> ${response.status} ${response.statusText} (${response.timing.totalMs} ms, ${response.bodySizeBytes} B)`,
      };
    });

    this.servicesStore.setTaskExecutionDelegate((action, task) => {
      const cmdLine = [task.command, ...task.args].join(' ').trim();
      const cwd = task.cwd?.trim() || this.activeProjectRoot();
      if (action === 'start' || action === 'restart') {
        if (cmdLine) {
          this.executeCommandInTerminal(cmdLine, cwd);
        }
      }
    });

    this.servicesStore.setPortStopDelegate((portItem) => {
      if (portItem.pid !== null && portItem.pid > 0) {
        const isWin =
          typeof navigator !== 'undefined' && navigator.platform.toLowerCase().includes('win');
        const cmd = isWin
          ? `Stop-Process -Id ${portItem.pid} -Force`
          : `kill -TERM ${portItem.pid}`;
        this.executeCommandInTerminal(cmd, this.activeProjectRoot());
      }
    });

    this.securityService.setVulnerabilityFixRunner((vuln) => {
      if (!vuln.fixVersion) {
        return;
      }
      const pm = this.packagesService.packageManager();
      const cmd =
        vuln.ecosystem === 'cargo'
          ? `cargo update -p ${vuln.packageName}`
          : pm === 'pnpm'
            ? `pnpm up ${vuln.packageName}@${vuln.fixVersion}`
            : `npm install ${vuln.packageName}@${vuln.fixVersion}`;
      this.executeCommandInTerminal(cmd, this.activeProjectRoot());
    });

    this.remoteService.setWorkspaceFileDelegate({
      readFile: async (path: string) => {
        if (!this.backend.isDesktop) {
          return null;
        }
        try {
          return await this.backend.readTextFile(path);
        } catch {
          return null;
        }
      },
      writeFile: async (path: string, content: string) => {
        if (this.backend.isDesktop) {
          await this.backend.writeTextFile(path, content);
        }
      },
    });

    let lastSyncedAiProvider: 'claude-code' | 'gemini-cli' | 'codex' | null = null;
    let lastSyncedFmtPriority: 'primaryFirst' | 'linterFirst' | null = null;
    effect(() => {
      const lt = this.settingsStore.committed().languagesAndTools;
      this.lspService.setTsServerMode(lt.tsServerMode);
      const fmtPriority = lt.lspFormattingPriority ?? 'primaryFirst';
      if (fmtPriority !== lastSyncedFmtPriority) {
        lastSyncedFmtPriority = fmtPriority;
        const tsOrder: readonly LspServerKind[] =
          fmtPriority === 'linterFirst' ? ['eslint', 'typeScript'] : ['typeScript', 'eslint'];
        const pyOrder: readonly LspServerKind[] =
          fmtPriority === 'linterFirst' ? ['pythonRuff', 'python'] : ['python', 'pythonRuff'];
        void this.lspService.setFormattingPriority('typescript', tsOrder);
        void this.lspService.setFormattingPriority('typescriptreact', tsOrder);
        void this.lspService.setFormattingPriority('javascript', tsOrder);
        void this.lspService.setFormattingPriority('javascriptreact', tsOrder);
        void this.lspService.setFormattingPriority('python', pyOrder);
      }
      if (lt.aiDefaultProvider !== lastSyncedAiProvider) {
        lastSyncedAiProvider = lt.aiDefaultProvider;
        this.aiAssistantService.applyDefaultProviderSetting(lt.aiDefaultProvider);
      }
    });

    effect(() => {
      const eg = this.settingsStore.committed().editorGeneral;
      const key = `${eg.tabSize}:${eg.insertSpaces}`;
      if (this.lastSyncedTabConfig === null) {
        this.lastSyncedTabConfig = key;
        return;
      }
      if (key === this.lastSyncedTabConfig) {
        return;
      }
      this.lastSyncedTabConfig = key;
      untracked(() => {
        void this.editorRef()?.setActiveTabSize(eg.tabSize, !eg.insertSpaces);
      });
    });

    // Multi-root LSP workspace folder synchronization.
    let lastSyncedWorkspaceFoldersKey = '';
    effect(() => {
      const folders = this.explorerService.openProjects().map((p) => p.rootPath);
      const key = folders.join('\n');
      if (key === lastSyncedWorkspaceFoldersKey) {
        return;
      }
      lastSyncedWorkspaceFoldersKey = key;
      untracked(() => {
        if (folders.length > 0 && this.lspService.isDesktopLive()) {
          void this.lspService.updateWorkspaceFolders(folders);
        }
      });
    });
  }

  private registerCleanup(cleanup: () => void): boolean {
    if (this.destroyRef.destroyed) {
      cleanup();
      return false;
    }
    this.destroyRef.onDestroy(cleanup);
    return true;
  }

  async init(): Promise<void> {
    this.registerCoreActionHandlers();
    this.registerCleanup(() => {
      if (this.gitStatusRefreshTimer !== null) {
        clearTimeout(this.gitStatusRefreshTimer);
        this.gitStatusRefreshTimer = null;
      }
    });
    const unlistenMenu = await listenDesktopEvent<string>('dc://menu-action', (actionId) => {
      void this.actionCatalog.execute(actionId);
    });
    if (!this.registerCleanup(() => unlistenMenu())) {
      return;
    }
    const unlistenCloseReq = await listenDesktopEvent<unknown>('dc://close-requested', () => {
      if (this.hasDirtyBuffers()) {
        this.pendingUnsavedAction.set({ kind: 'closeWindow' });
        this.unsavedCloseModalOpen.set(true);
      } else {
        void this.backend.confirmCloseWindow();
      }
    });
    if (!this.registerCleanup(() => unlistenCloseReq())) {
      return;
    }
    const unlistenFsWatch = await listenDesktopEvent<
      readonly { readonly path: string; readonly kind: string }[]
    >('dc://file-changed', (events) => {
      const paths = events.map((ev) => ev.path).filter((p) => p.length > 0);
      if (paths.length > 0) {
        void this.syncOpenFilesWithDisk(paths);
        this.scheduleGitStatusRefresh(250);
      }
    });
    if (!this.registerCleanup(() => unlistenFsWatch())) {
      return;
    }
    const unlistenDragDrop = await listenDragDropEvent((payload) => {
      if (payload.type === 'enter') {
        this.osFileDropActive.set(true);
      } else if (payload.type === 'leave') {
        this.osFileDropActive.set(false);
      } else if (payload.type === 'drop') {
        this.osFileDropActive.set(false);
        void this.handleDroppedPaths(payload.paths);
      }
    });
    if (!this.registerCleanup(() => unlistenDragDrop())) {
      return;
    }
    if (typeof window !== 'undefined') {
      const onBeforeUnload = (event: BeforeUnloadEvent): void => {
        if (this.hasDirtyBuffers()) {
          event.preventDefault();
          event.returnValue = '';
        }
      };
      window.addEventListener('beforeunload', onBeforeUnload);
      if (
        !this.registerCleanup(() => {
          window.removeEventListener('beforeunload', onBeforeUnload);
        })
      ) {
        return;
      }
    }
    if (this.externalFileSource?.subscribe) {
      const unsubscribeExternal = this.externalFileSource.subscribe((paths) => {
        void this.syncOpenFilesWithDisk(paths);
      });
      this.registerCleanup(() => {
        unsubscribeExternal();
      });
    }
    const [info, profiles, persistedOverrides] = await Promise.all([
      this.backend.getAppInfo(),
      this.backend.detectShellProfiles(),
      this.backend.loadFileTypeOverrides().catch(() => null),
    ]);
    this.appInfo.set(info);
    this.shellProfiles.set(profiles);
    if (persistedOverrides?.overrides) {
      this.editorRef()?.applyPersistedFileTypeOverrides(persistedOverrides.overrides);
    }
    // Runs in the background: it has to wait for the editor to be rendered.
    this.sessionRestore = this.restoreSession();
    if (typeof window !== 'undefined' && window.location?.search) {
      const params = new URLSearchParams(window.location.search);
      const openFileParam = params.get('openFile')?.trim();
      if (openFileParam) {
        void this.sessionRestore.then(() => this.openFileInEditor(openFileParam, 1, 1));
      }
    }
    await this.hydrateIdeCliLaunch();
  }

  /**
   * Reopens the editor tabs and project tree directories of the previous
   * session for the currently open project(s). Desktop only: the browser
   * preview starts from its demo buffers. Files outside the open projects or
   * files that no longer exist are skipped.
   */
  private async restoreSession(): Promise<void> {
    if (!this.backend.isDesktop) {
      return;
    }
    try {
      await this.layoutService.whenHydrated;
      // The project explorer only loads the workspace while its panel is shown;
      // load it here so a start with that panel hidden still has its project.
      if (this.explorerService.openProjects().length === 0) {
        await this.explorerService.initialize();
      }
      const editor = await this.editorMounted;
      await editor.ready;
      const openProjects = this.explorerService.openProjects();
      const session = this.collectSessionForProjects(openProjects);
      void this.explorerService.restoreExpandedDirectories(session.expandedPaths);
      const restored: string[] = [];
      for (const path of session.openFiles) {
        try {
          await editor.openFileAt(path);
          restored.push(path);
        } catch {
          // Deleted or moved since the last session.
        }
      }
      const active =
        session.activeFile && restored.includes(session.activeFile)
          ? session.activeFile
          : restored[restored.length - 1];
      if (active) {
        await this.openFileInEditor(active, 1, 1);
      } else if (openProjects.length > 0 && editor.buffers().length === 0) {
        const primary = this.explorerService.activeProject() ?? openProjects[0];
        if (primary) {
          await this.openDefaultProjectRootFile(primary);
        }
      }
    } catch {
      // A failed restore must never block the workbench from starting.
    } finally {
      this.sessionRestoreDone.set(true);
    }
  }

  /**
   * Opens a sensible default file from `project.rootPath` (preferring `README.md`, then common
   * project manifests / entry files, then other readable root text files) when a project is open
   * with zero open editor tabs, so the user sees real project content instead of the Welcome card.
   */
  private async openDefaultProjectRootFile(project: {
    readonly id: string;
    readonly rootPath: string;
  }): Promise<string | null> {
    const editor = this.editorRef();
    if (!editor) {
      return null;
    }
    await editor.ready;
    if (editor.buffers().length > 0) {
      return null;
    }
    let entries = this.explorerService.getDirectoryChildren(project.rootPath);
    if (entries.length === 0) {
      await this.explorerService.reloadDirectory(project.id, project.rootPath);
      entries = this.explorerService.getDirectoryChildren(project.rootPath);
    }
    const candidates = rankDefaultRootFiles(entries).slice(0, 5);
    for (const candidate of candidates) {
      try {
        await editor.openFileAt(candidate.path, 1, 1);
        await this.openFileInEditor(candidate.path, 1, 1);
        return candidate.path;
      } catch {
        // Unreadable or binary file: silently try the next root candidate.
      }
    }
    return null;
  }

  private collectSessionForProjects(projects: readonly { readonly rootPath: string }[]): {
    readonly openFiles: readonly string[];
    readonly activeFile: string | null;
    readonly expandedPaths: readonly string[];
  } {
    if (projects.length === 0) {
      return { openFiles: [], activeFile: null, expandedPaths: [] };
    }
    const legacy = this.layoutService.session();
    const openFiles: string[] = [];
    const seenFiles = new Set<string>();
    const expandedPaths: string[] = [];
    const seenDirs = new Set<string>();
    const activeCandidates: string[] = [];

    for (const proj of projects) {
      const saved = this.layoutService.projectSession(proj.rootPath);
      const projFiles = (saved ? saved.openFiles : legacy.openFiles).filter((p) =>
        isPathInsideProjectRoot(proj.rootPath, p),
      );
      for (const file of projFiles) {
        if (!seenFiles.has(file)) {
          seenFiles.add(file);
          openFiles.push(file);
        }
      }
      const projActive = saved ? saved.activeFile : legacy.activeFile;
      if (projActive && isPathInsideProjectRoot(proj.rootPath, projActive)) {
        activeCandidates.push(projActive);
      }
      const projDirs = (saved ? saved.expandedPaths : legacy.expandedPaths).filter((d) =>
        isPathInsideProjectRoot(proj.rootPath, d),
      );
      for (const dir of projDirs) {
        if (!seenDirs.has(dir)) {
          seenDirs.add(dir);
          expandedPaths.push(dir);
        }
      }
    }

    const activeRoot = this.activeProject()?.rootPath;
    const activeProjSaved = activeRoot ? this.layoutService.projectSession(activeRoot) : null;
    const activeFile =
      activeProjSaved?.activeFile && seenFiles.has(activeProjSaved.activeFile)
        ? activeProjSaved.activeFile
        : legacy.activeFile && seenFiles.has(legacy.activeFile)
          ? legacy.activeFile
          : (activeCandidates.find((c) => seenFiles.has(c)) ?? null);

    return { openFiles, activeFile, expandedPaths };
  }

  private persistProjectSessionsFor(projects: readonly { readonly rootPath: string }[]): void {
    if (projects.length === 0) {
      return;
    }
    const editor = this.editorRef();
    const buffers = editor?.buffers() ?? [];
    const activeId = editor?.activeBufferId() ?? null;
    const openFiles = buffers.map((b) => b.path).filter((p): p is string => !!p);
    const activeFile = buffers.find((b) => b.id === activeId)?.path ?? null;
    const expandedPaths = [...this.explorerService.expandedPaths()];

    for (const proj of projects) {
      const projFiles = openFiles.filter((p) => isPathInsideProjectRoot(proj.rootPath, p));
      const projActive =
        activeFile && projFiles.includes(activeFile)
          ? activeFile
          : (projFiles[projFiles.length - 1] ?? null);
      const projExpanded = expandedPaths.filter((d) => isPathInsideProjectRoot(proj.rootPath, d));
      this.layoutService.updateProjectSession(proj.rootPath, {
        openFiles: projFiles,
        activeFile: projActive,
        expandedPaths: projExpanded,
      });
    }
  }

  private async closeBuffersBelongingToRoots(
    closedRoots: readonly string[],
    remainingProjects: readonly { readonly rootPath: string }[],
  ): Promise<void> {
    const editor = this.editorRef();
    if (!editor || closedRoots.length === 0) {
      return;
    }
    const targets = editor.buffers().filter((buf) => {
      if (!buf.path) {
        return false;
      }
      const inClosed = closedRoots.some((root) => isPathInsideProjectRoot(root, buf.path));
      if (!inClosed) {
        return false;
      }
      return !remainingProjects.some((proj) => isPathInsideProjectRoot(proj.rootPath, buf.path));
    });
    for (const target of targets) {
      await editor.closeTab(target.id, { force: true, skipHistory: true });
    }
    if (editor.buffers().length === 0) {
      this.activeEditorBuffer.set(null);
      this.activeEditorFrame.set(null);
      this.activeBufferText.set('');
      this.activeEditorGitHunks.set([]);
      this.activeEditorBlameAnnotations.set([]);
      this.vcsOverlayGeneration++;
    }
  }

  private syncCurrentSessionSnapshot(): void {
    const editor = this.editorRef();
    const buffers = editor?.buffers() ?? [];
    const activeId = editor?.activeBufferId() ?? null;
    const openFiles = buffers.map((b) => b.path).filter((p): p is string => !!p);
    const activeFile = buffers.find((b) => b.id === activeId)?.path ?? null;
    const openProjects = this.explorerService.openProjects();
    const expandedPaths = openProjects.length > 0 ? [...this.explorerService.expandedPaths()] : [];
    this.layoutService.updateSession({ openFiles, activeFile, expandedPaths });
    this.persistProjectSessionsFor(openProjects);
  }

  private async hydrateIdeCliLaunch(): Promise<void> {
    try {
      const cli = await this.backend.getCliLaunchContext();
      if (!cli) {
        return;
      }
      // Files named on the command line open after, and on top of, the restored tabs.
      await this.sessionRestore;
      const action = cli.action;
      if (action.kind === 'openWorkspace' && action.path) {
        await this.loadProjectAtPath(action.path, false);
      } else if (action.kind === 'openFile' && action.path) {
        await this.openFileInEditor(action.path, action.line ?? 1, action.column ?? 1);
      } else if (action.kind === 'lightEdit' && action.path) {
        this.layoutService.toggleSideDock('left');
        await this.openFileInEditor(action.path, 1, 1);
      } else if (action.kind === 'openDiff' && action.left && action.right) {
        const [leftContent, rightContent] = await Promise.all([
          this.backend.readTextFile(action.left).catch(() => ''),
          this.backend.readTextFile(action.right).catch(() => ''),
        ]);
        this.compareLeftLabel.set(action.left);
        this.compareRightLabel.set(action.right);
        this.compareLeftPath.set(action.left);
        this.compareRightPath.set(action.right);
        this.compareLeftContent.set(leftContent);
        this.compareRightContent.set(rightContent);
        this.hasCustomCompare.set(true);
        this.compareModeOverride.set('sideBySide');
        this.ensureBottomTool('compare');
      } else if (action.kind === 'openMerge' && action.base && action.left && action.right) {
        const [baseContent, leftContent, rightContent] = await Promise.all([
          this.backend.readTextFile(action.base).catch(() => ''),
          this.backend.readTextFile(action.left).catch(() => ''),
          this.backend.readTextFile(action.right).catch(() => ''),
        ]);
        this.compareBaseContent.set(baseContent);
        this.compareMergeLeftContent.set(leftContent);
        this.compareMergeRightContent.set(rightContent);
        this.compareMergeTargetPath.set(action.output ?? action.left);
        this.hasCustomCompare.set(true);
        this.compareModeOverride.set('merge');
        this.ensureBottomTool('compare');
      }
      if (cli.files.length > 1) {
        for (const extra of cli.files.slice(1)) {
          await this.openFileInEditor(extra.path, extra.line ?? 1, extra.column ?? 1);
        }
      }
    } catch {
      // Ignore CLI context errors outside desktop launch.
    }
  }

  private applyGitStatusSummary(root: string, status: GitStatusSummary): void {
    const branch = status.branch ?? (status.detached ? 'detached' : 'no-git');
    this.gitBranchLabel.set(branch);
    const normRoot = root.replace(/\\/g, '/').replace(/\/+$/, '');
    const statusMap = new Map<string, GitFileStatus>();
    for (const file of status.files) {
      const mapped = this.mapGitFileStatus(file.status);
      const normRel = file.path.replace(/\\/g, '/').replace(/^\/+/, '');
      if (normRel) {
        statusMap.set(normRel, mapped);
        if (normRoot) {
          statusMap.set(`${normRoot}/${normRel}`, mapped);
        }
      }
    }
    this.explorerService.setGitStatuses(statusMap);
    const changedPaths = new Set<string>();
    for (const [pathKey, gitStatus] of statusMap.entries()) {
      if (gitStatus !== 'clean' && gitStatus !== 'ignored') {
        changedPaths.add(pathKey);
      }
    }
    this.productivityService.syncChangedFilePaths(changedPaths);
  }

  onGitBrowserStatusChanged(status: GitStatusSummary): void {
    const root = this.activeProjectRoot();
    if (!root) {
      return;
    }
    this.applyGitStatusSummary(root, status);
  }

  private scheduleGitStatusRefresh(delayMs = 250): void {
    if (this.destroyRef.destroyed || !this.activeProjectRoot()) {
      return;
    }
    if (this.gitStatusRefreshTimer !== null) {
      clearTimeout(this.gitStatusRefreshTimer);
      this.gitStatusRefreshTimer = null;
    }
    if (delayMs <= 0) {
      void this.refreshGitStatusesOnly(this.activeProjectRoot());
      return;
    }
    this.gitStatusRefreshTimer = setTimeout(() => {
      this.gitStatusRefreshTimer = null;
      if (!this.destroyRef.destroyed) {
        void this.refreshGitStatusesOnly(this.activeProjectRoot());
      }
    }, delayMs);
  }

  private async refreshGitStatusesOnly(root: string): Promise<void> {
    if (!root || this.gitStatusRefreshInFlight) {
      return;
    }
    this.gitStatusRefreshInFlight = true;
    try {
      const status = await this.gitBackend.getStatus(root);
      if (this.activeProjectRoot() !== root) {
        return;
      }
      this.applyGitStatusSummary(root, status);
    } catch {
      // Keep existing status map on transient git command failures (e.g. index.lock contention).
    } finally {
      this.gitStatusRefreshInFlight = false;
    }
  }

  private async refreshProjectContext(root: string): Promise<void> {
    if (!root) {
      return;
    }
    try {
      const status = await this.gitBackend.getStatus(root);
      if (this.activeProjectRoot() !== root) {
        return;
      }
      this.applyGitStatusSummary(root, status);
      try {
        const remotes = await this.gitBackend.listRemotes(root);
        if (this.activeProjectRoot() === root) {
          const origin = remotes.find((r) => r.name === 'origin') ?? remotes[0] ?? null;
          const rawUrl = origin?.fetchUrl?.trim() || origin?.pushUrl?.trim() || '';
          const normalizedRemote = rawUrl
            ? rawUrl.replace(/^git@([^:]+):(.+)$/, 'https://$1/$2').replace(/\.git$/i, '')
            : null;
          this.activeGitRemoteUrl.set(normalizedRemote);
        }
      } catch {
        if (this.activeProjectRoot() === root) {
          this.activeGitRemoteUrl.set(null);
        }
      }
    } catch {
      if (this.activeProjectRoot() !== root) {
        return;
      }
      this.gitBranchLabel.set('no-git');
      this.activeGitRemoteUrl.set(null);
      this.explorerService.setGitStatuses(new Map());
    }

    try {
      await this.packagesService.refresh(root);
      if (this.activeProjectRoot() !== root) {
        return;
      }
      const scripts = this.availableScripts();
      if (scripts.length === 0) {
        this.activeRunConfig.set('');
      } else if (!scripts.includes(this.activeRunConfig())) {
        this.activeRunConfig.set(scripts[0]);
      }
    } catch {
      if (this.activeProjectRoot() === root) {
        this.activeRunConfig.set('');
      }
    }
  }

  private mapGitFileStatus(status: WorkingTreeFile['status']): GitFileStatus {
    return status === 'conflicted' ? 'conflict' : status;
  }

  private registerCoreActionHandlers(): void {
    // --- File ---
    this.actionCatalog.registerHandler('file.new', () => {
      void this.editorRef()?.createUntitledBuffer();
    });
    this.actionCatalog.registerHandler('file.open', () => void this.openProjectFolder(false));
    this.actionCatalog.registerHandler(
      'file.attachProject',
      () => void this.openProjectFolder(true),
    );
    this.actionCatalog.registerHandler('file.recentProjects', () => this.openQuickNav('recent'));
    this.actionCatalog.registerHandler('file.saveAll', () => {
      void this.saveAllBuffers();
    });
    this.actionCatalog.registerHandler('file.saveAs', () => {
      this.openSaveAsModal();
    });
    this.actionCatalog.registerHandler('file.reloadAllFromDisk', () => {
      void this.explorerService.reloadAll();
      void this.syncOpenFilesWithDisk();
      this.scheduleGitStatusRefresh(0);
      this.toastService.show('Reloaded workspace from disk', { severity: 'info' });
    });
    this.actionCatalog.registerHandler('file.closeProject', () => {
      const proj = this.activeProject();
      if (proj) {
        void this.closeActiveProject(proj.id, proj.name);
      } else {
        this.toastService.show('No open project to close', { severity: 'info' });
      }
    });
    this.actionCatalog.registerHandler('file.closeOtherProjects', () => {
      const proj = this.activeProject();
      if (!proj) {
        this.toastService.show('No open project', { severity: 'info' });
        return;
      }
      if (this.explorerService.openProjects().length <= 1) {
        this.toastService.show('No other open projects to close', { severity: 'info' });
        return;
      }
      void this.closeOtherProjects(proj.id, proj.name);
    });
    this.actionCatalog.registerHandler('file.closeAllProjects', () => {
      void this.closeAllProjects();
    });
    this.actionCatalog.registerHandler('file.renameProject', () => {
      const proj = this.activeProject();
      if (proj) {
        this.openRenameFileModal(proj.rootPath, proj.name);
      } else {
        this.openRenameFileModal(this.activeFileDisplayPath(), this.activeFileDisplayName());
      }
    });
    this.actionCatalog.registerHandler('file.properties', () => {
      this.editorRef()?.toggleEncodingPicker();
    });
    this.actionCatalog.registerHandler('file.localHistory', () => {
      this.openLocalHistoryDialog({ mode: 'file', path: this.activeFileDisplayPath() });
    });
    this.actionCatalog.registerHandler('file.localHistorySelection', () => {
      this.openLocalHistoryDialog({ mode: 'selection', path: this.activeFileDisplayPath() });
    });
    this.actionCatalog.registerHandler('file.localHistoryProject', () => {
      this.openLocalHistoryDialog({ mode: 'project', path: this.activeProjectRoot() });
    });
    this.actionCatalog.registerHandler('file.recentChanges', () => {
      this.openLocalHistoryDialog({ mode: 'recentChanges', path: this.activeProjectRoot() });
    });
    this.actionCatalog.registerHandler('file.localHistoryPutLabel', () => {
      this.openHistoryLabelModal(this.activeFileDisplayPath());
    });
    this.actionCatalog.registerHandler('file.repairIde', () => {
      this.openSecuritySection('processes-logs');
    });
    this.actionCatalog.registerHandler('file.openWorkspaceFile', () => {
      this.openSecuritySection('env-workspaces');
    });
    this.actionCatalog.registerHandler('file.createGist', () => {
      this.openCreateGistModal(this.activeFileDisplayName(), this.activeBufferText());
    });
    this.actionCatalog.registerHandler('file.manageSettings', () => this.openSettings());
    this.actionCatalog.registerHandler('file.powerSaveMode', () => {
      const next = !this.powerSaveMode();
      this.powerSaveMode.set(next);
      if (next && this.testRunnerService.liveTestingEnabled()) {
        this.testRunnerService.toggleLiveTesting();
      }
      this.toastService.show(
        next
          ? 'Power Save Mode enabled (background live checks paused)'
          : 'Power Save Mode disabled',
        { severity: 'info' },
      );
    });
    this.actionCatalog.registerHandler('file.settings', () => this.openSettings());

    // --- Edit ---
    this.actionCatalog.registerHandler('edit.undo', () => {
      void this.editorRef()?.undoActive();
    });
    this.actionCatalog.registerHandler('edit.redo', () => {
      void this.editorRef()?.redoActive();
    });
    this.actionCatalog.registerHandler('edit.cut', () => {
      void this.editorRef()?.cutSelection();
    });
    this.actionCatalog.registerHandler('edit.copy', () => {
      void this.editorRef()?.copySelection();
    });
    this.actionCatalog.registerHandler('edit.copyPlain', () => {
      void this.editorRef()?.copySelection();
    });
    this.actionCatalog.registerHandler('edit.copyPathReference', () => {
      this.openCopyPathModal(this.activeFileDisplayPath());
    });
    this.actionCatalog.registerHandler('edit.paste', () => {
      void this.editorRef()?.pasteFromClipboard();
    });
    this.actionCatalog.registerHandler('edit.delete', () => {
      void this.editorRef()?.deleteSelectionOrForwardChar();
    });
    this.actionCatalog.registerHandler('edit.find', () => {
      void this.editorRef()?.openFind(false);
    });
    this.actionCatalog.registerHandler('edit.replace', () => {
      void this.editorRef()?.openFind(true);
    });
    this.actionCatalog.registerHandler('edit.findInFiles', () => {
      this.findInFilesReplaceMode.set(false);
      this.ensureBottomTool('find');
      this.searchService.focusQueryRequestSeq.update((n) => n + 1);
    });
    this.actionCatalog.registerHandler('edit.replaceInFiles', () => {
      this.findInFilesReplaceMode.set(true);
      this.ensureBottomTool('find');
      this.searchService.focusQueryRequestSeq.update((n) => n + 1);
    });
    this.actionCatalog.registerHandler('edit.findUsages', () => {
      const symbol = this.extractWordAtCaret();
      this.findInFilesReplaceMode.set(false);
      this.ensureBottomTool('find');
      if (symbol) {
        this.searchService.query.set(symbol);
        void this.searchService.search();
      } else {
        this.searchService.focusQueryRequestSeq.update((n) => n + 1);
      }
    });
    this.actionCatalog.registerHandler('edit.searchInSelection', () => {
      const editor = this.editorRef();
      if (!editor) {
        return;
      }
      void editor.openFind(false);
      if (!editor.searchOptions().inSelection) {
        editor.toggleSearchOption('inSelection');
      }
    });
    this.actionCatalog.registerHandler('edit.selectAll', () => {
      void this.editorRef()?.executeOperation('selectAll');
    });
    this.actionCatalog.registerHandler('edit.addCaretsToLineEnds', () => {
      void this.editorRef()?.executeOperation('addCursorsToLineEnds');
    });
    this.actionCatalog.registerHandler('edit.extendSelection', () => {
      void this.editorRef()?.executeOperation('expandWordSelection');
    });
    this.actionCatalog.registerHandler('edit.shrinkSelection', () => {
      void this.editorRef()?.shrinkSelection();
    });
    this.actionCatalog.registerHandler('edit.toggleCase', () => {
      void this.editorRef()?.executeOperation('toggleCase');
    });
    this.actionCatalog.registerHandler('edit.joinLines', () => {
      void this.editorRef()?.executeOperation('joinLines');
    });
    this.actionCatalog.registerHandler('edit.duplicateLine', () => {
      void this.editorRef()?.executeOperation('duplicateLine');
    });
    this.actionCatalog.registerHandler('edit.sortLines', () => {
      void this.editorRef()?.executeOperation('sortLinesAsc');
    });
    this.actionCatalog.registerHandler('edit.reverseLines', () => {
      void this.editorRef()?.executeOperation('reverseLines');
    });
    this.actionCatalog.registerHandler('edit.transposeLines', () => {
      void this.editorRef()?.executeOperation('transposeLines');
    });
    this.actionCatalog.registerHandler('edit.indent', () => {
      void this.editorRef()?.executeOperation('indentLines');
    });
    this.actionCatalog.registerHandler('edit.unindent', () => {
      void this.editorRef()?.executeOperation('unindentLines');
    });
    this.actionCatalog.registerHandler('edit.convertIndents', () => {
      void this.editorRef()?.toggleIndentStyle();
    });
    this.actionCatalog.registerHandler('edit.bookmarks', () => {
      const path = this.activeFileDisplayPath();
      const line = this.activeEditorFrame()?.caret?.line ?? 1;
      void this.searchService.toggleBookmark(path, line, `${this.activeFileDisplayName()}:${line}`);
      this.toastService.show(`Toggled bookmark at ${this.activeFileDisplayName()}:${line}`, {
        severity: 'info',
      });
    });
    this.actionCatalog.registerHandler('edit.encodeXmlHtml', () => {
      void this.editorRef()?.encodeXmlHtmlActiveSelection();
    });

    // --- View ---
    this.actionCatalog.registerHandler('view.commandPalette', () => this.openCommandPalette());
    this.actionCatalog.registerHandler('view.searchEverywhere', () => this.openCommandPalette());
    this.actionCatalog.registerHandler('navigate.searchEverywhere', () =>
      this.openCommandPalette(),
    );
    this.actionCatalog.registerHandler('view.toggleProject', () => this.selectLeftTool('project'));
    this.actionCatalog.registerHandler('view.toggleStructure', () =>
      this.selectLeftTool('structure'),
    );
    this.actionCatalog.registerHandler('view.toggleGit', () => this.selectBottomTool('git'));
    this.actionCatalog.registerHandler('view.toggleTerminal', () =>
      this.selectBottomTool('terminal'),
    );
    this.actionCatalog.registerHandler('view.toggleBottomPanel', () => this.toggleBottomPanel());
    this.actionCatalog.registerHandler('view.splitRight', () => {
      this.layoutService.splitPane(this.layoutService.activePaneId(), 'horizontal');
      void this.editorRef()?.openSplit('horizontal');
      this.toastService.show('Split editor pane right', { severity: 'info' });
    });
    this.actionCatalog.registerHandler('view.splitDown', () => {
      this.layoutService.splitPane(this.layoutService.activePaneId(), 'vertical');
      void this.editorRef()?.openSplit('vertical');
      this.toastService.show('Split editor pane down', { severity: 'info' });
    });
    this.actionCatalog.registerHandler('view.zenMode', () => {
      this.productivityService.toggleViewMode('zenMode');
      this.toastService.show(
        this.productivityService.viewModes().zenMode ? 'Zen Mode enabled' : 'Zen Mode exited',
        { severity: 'info' },
      );
    });
    this.actionCatalog.registerHandler('view.presentationMode', () => {
      this.productivityService.toggleViewMode('presentationMode');
    });
    this.actionCatalog.registerHandler('view.screencastMode', () => {
      this.productivityService.toggleViewMode('screencastMode');
    });
    this.actionCatalog.registerHandler('view.increaseFontSize', () => {
      this.increaseEditorFontSize();
    });
    this.actionCatalog.registerHandler('view.decreaseFontSize', () => {
      this.decreaseEditorFontSize();
    });
    this.actionCatalog.registerHandler('view.resetFontSize', () => {
      this.resetEditorFontSize();
    });
    this.actionCatalog.registerHandler('view.toggleDebug', () => this.selectBottomTool('debug'));
    this.actionCatalog.registerHandler('view.toggleTests', () => this.selectLeftTool('tests'));
    this.actionCatalog.registerHandler('view.toggleServices', () => {
      this.servicesInitialTab.set('tasks');
      this.selectBottomTool('services');
    });
    this.actionCatalog.registerHandler('view.toggleTodo', () => {
      this.selectBottomTool('todo');
      void this.productivityService.refreshTodosFromBackend();
    });

    // --- Navigate ---
    this.actionCatalog.registerHandler('navigate.goToFile', () => this.openQuickNav('file'));
    this.actionCatalog.registerHandler('navigate.goToSymbol', () => this.openQuickNav('symbol'));
    this.actionCatalog.registerHandler('navigate.goToLine', () => this.openQuickNav('line'));
    this.actionCatalog.registerHandler('navigate.recentFiles', () => this.openQuickNav('recent'));
    this.actionCatalog.registerHandler('navigate.recentLocations', () => {
      if (this.recentLocationsOpen()) {
        this.productivityService.setRecentLocationsChangedOnly(
          !this.productivityService.recentLocationsChangedOnly(),
        );
      } else {
        this.recentLocationsOpen.set(true);
      }
    });
    this.actionCatalog.registerHandler('navigate.switcher', () => this.switcherOpen.set(true));
    this.actionCatalog.registerHandler('navigate.goToDeclaration', () => {
      void this.editorRef()?.openPeekDefinition('declaration');
    });
    this.actionCatalog.registerHandler('navigate.goToTypeDefinition', () => {
      void this.editorRef()?.openPeekDefinition('typeDefinition');
    });
    this.actionCatalog.registerHandler('navigate.goToImplementation', () => {
      void this.editorRef()?.openPeekDefinition('implementation');
    });
    this.actionCatalog.registerHandler('navigate.callHierarchy', () => {
      const path = this.activeEditorBuffer()?.path ?? '';
      const caret = this.activeEditorFrame()?.caret ?? { line: 1, column: 1 };
      this.selectLeftTool('power-tools');
      void this.productivityService.loadCallHierarchyAt(path, caret);
    });
    this.actionCatalog.registerHandler('navigate.typeHierarchy', () => {
      const path = this.activeEditorBuffer()?.path ?? '';
      const caret = this.activeEditorFrame()?.caret ?? { line: 1, column: 1 };
      this.selectLeftTool('power-tools');
      void this.productivityService.loadTypeHierarchyAt(path, caret);
    });
    this.actionCatalog.registerHandler('navigate.goToRelatedFile', () => {
      void this.openRelatedFile();
    });
    this.actionCatalog.registerHandler('navigate.repeatLastCommand', () => {
      const ok = this.commandHistory.repeatLastCommand();
      if (!ok) {
        this.toastService.show('No recent command in Command Palette history', {
          severity: 'info',
        });
      }
    });

    // --- Code ---
    this.actionCatalog.registerHandler('code.overrideMethods', () => {
      void this.editorRef()?.toggleCodeActions();
    });
    this.actionCatalog.registerHandler('code.implementMethods', () => {
      void this.editorRef()?.toggleCodeActions();
    });
    this.actionCatalog.registerHandler('code.generate', () => {
      this.generatorOpen.set(true);
    });
    this.actionCatalog.registerHandler('code.createJsDoc', () => {
      void this.editorRef()
        ?.createJsDocAtCaret()
        .then((inserted) => {
          if (inserted) {
            this.toastService.show('Created JSDoc comment', { severity: 'success' });
          } else {
            this.toastService.show(
              'Place the caret on a JavaScript or TypeScript declaration to create a JSDoc comment',
              { severity: 'info' },
            );
          }
        });
    });
    this.actionCatalog.registerHandler('code.generateWithAi', () => {
      void this.openInlineAiPrompt();
    });
    this.actionCatalog.registerHandler('code.completion', () => {
      void this.editorRef()?.triggerCompletions();
    });
    this.actionCatalog.registerHandler('code.smartCompletion', () => {
      void this.editorRef()?.triggerSmartCompletions();
    });
    this.actionCatalog.registerHandler('code.completeStatement', () => {
      void this.editorRef()?.completeCurrentStatement();
    });
    this.actionCatalog.registerHandler('code.hippieCompletion', () => {
      void this.editorRef()?.triggerHippieCompletion(1);
    });
    this.actionCatalog.registerHandler('code.hippieCompletionBackward', () => {
      void this.editorRef()?.triggerHippieCompletion(-1);
    });
    this.actionCatalog.registerHandler('code.acceptInlineWord', () => {
      void this.editorRef()?.acceptInlineWord();
    });
    this.actionCatalog.registerHandler('code.acceptInlineLine', () => {
      void this.editorRef()?.acceptInlineLine();
    });
    this.actionCatalog.registerHandler('code.nextInlineCompletion', () => {
      this.editorRef()?.nextInlineCompletion();
    });
    this.actionCatalog.registerHandler('code.prevInlineCompletion', () => {
      this.editorRef()?.prevInlineCompletion();
    });
    this.actionCatalog.registerHandler('code.inspectCode', () => {
      this.openAnalysisSection('metrics');
      this.ensureBottomTool('problems');
    });
    this.actionCatalog.registerHandler('code.cleanup', () => {
      void this.editorRef()
        ?.optimizeImportsActiveBuffer()
        .then(() => this.editorRef()?.reformatActiveBuffer());
      this.toastService.show('Cleaned up imports and formatting in active file', {
        severity: 'success',
      });
    });
    this.actionCatalog.registerHandler('code.liveTemplate', () => {
      void this.editorRef()?.triggerCompletions();
    });
    this.actionCatalog.registerHandler('code.surroundWith', () => {
      void this.editorRef()?.surroundActiveSelection('try');
    });
    this.actionCatalog.registerHandler('code.folding.collapse', () => {
      this.editorRef()?.collapseFoldAtCaret();
    });
    this.actionCatalog.registerHandler('code.folding.expand', () => {
      this.editorRef()?.expandFoldAtCaret();
    });
    this.actionCatalog.registerHandler('code.lineComment', () => {
      void this.editorRef()?.executeOperation('toggleLineComment');
    });
    this.actionCatalog.registerHandler('code.blockComment', () => {
      void this.editorRef()?.executeOperation('toggleBlockComment');
    });
    this.actionCatalog.registerHandler('code.reformat', () => {
      void this.editorRef()?.reformatActiveBuffer();
    });
    this.actionCatalog.registerHandler('code.autoIndent', () => {
      void this.editorRef()?.reformatActiveBuffer();
    });
    this.actionCatalog.registerHandler('code.optimizeImports', () => {
      void this.editorRef()?.optimizeImportsActiveBuffer();
    });
    this.actionCatalog.registerHandler('code.moveStatementUp', () => {
      void this.editorRef()?.executeOperation('moveLinesUp');
    });
    this.actionCatalog.registerHandler('code.moveStatementDown', () => {
      void this.editorRef()?.executeOperation('moveLinesDown');
    });
    this.actionCatalog.registerHandler('code.moveLineUp', () => {
      void this.editorRef()?.executeOperation('moveLinesUp');
    });
    this.actionCatalog.registerHandler('code.moveLineDown', () => {
      void this.editorRef()?.executeOperation('moveLinesDown');
    });

    // --- Refactor ---
    this.actionCatalog.registerHandler('refactor.rename', () => {
      this.editorRef()?.openInlineRename();
    });
    this.actionCatalog.registerHandler('refactor.extractMethod', () => {
      void this.editorRef()?.toggleCodeActions();
    });
    this.actionCatalog.registerHandler('refactor.moveSymbol', () => {
      this.analysisInitialTab.set('metrics');
      this.ensureLeftTool('analysis');
    });

    // --- Build ---
    this.actionCatalog.registerHandler('build.workspace', () => {
      this.runScript('build');
    });
    this.actionCatalog.registerHandler('build.check', () => {
      this.runScript('check');
    });

    // --- Run & Test ---
    this.actionCatalog.registerHandler('run.runSelected', () =>
      this.runScript(this.activeRunConfig()),
    );
    this.actionCatalog.registerHandler('run.debugSelected', () => {
      this.ensureBottomTool('debug');
      const root = this.activeProjectRoot();
      const activeFile = this.activeFileDisplayPath() || null;
      void this.debugService
        .initialize(root || undefined)
        .then(() => this.debugService.start(undefined, activeFile));
    });
    this.actionCatalog.registerHandler('debug.currentFile', () => {
      this.debugCurrentFile();
    });
    this.actionCatalog.registerHandler('debug.cargoRun', () => {
      this.ensureBottomTool('debug');
      void this.debugService.debugCargo('run', undefined, undefined, this.activeProjectRoot());
      this.lastRunMessage.set('Debugging cargo run');
    });
    this.actionCatalog.registerHandler('debug.cargoTest', () => {
      this.ensureBottomTool('debug');
      void this.debugService.debugCargo('test', undefined, undefined, this.activeProjectRoot());
      this.lastRunMessage.set('Debugging cargo test');
    });
    this.actionCatalog.registerHandler('debug.continue', () => {
      this.ensureBottomTool('debug');
      if (this.debugService.isPaused()) {
        void this.debugService.continue();
      } else {
        const root = this.activeProjectRoot();
        const activeFile = this.activeFileDisplayPath() || null;
        void this.debugService
          .initialize(root || undefined)
          .then(() => this.debugService.start(undefined, activeFile));
      }
    });
    this.actionCatalog.registerHandler('debug.stepOver', () => {
      if (this.debugService.isPaused()) {
        void this.debugService.stepOver();
      }
    });
    this.actionCatalog.registerHandler('debug.stepInto', () => {
      if (this.debugService.isPaused()) {
        void this.debugService.stepInto();
      }
    });
    this.actionCatalog.registerHandler('debug.stepOut', () => {
      if (this.debugService.isPaused()) {
        void this.debugService.stepOut();
      }
    });
    this.actionCatalog.registerHandler('debug.stop', () => {
      if (this.debugService.isRunning() || this.debugService.isPaused()) {
        void this.debugService.stop();
      }
    });
    this.actionCatalog.registerHandler('test.runAll', () => {
      this.ensureLeftTool('tests');
      const root = this.activeProjectRoot();
      this.testRunnerService.setWorkspaceRoot(root || undefined);
      void this.testRunnerService.runAll();
    });
    this.actionCatalog.registerHandler('test.toggleLiveTesting', () => {
      this.testRunnerService.toggleLiveTesting();
      this.toastService.show(
        this.testRunnerService.liveTestingEnabled()
          ? 'Live Unit Testing enabled'
          : 'Live Unit Testing paused',
        { severity: 'info' },
      );
    });

    // --- Tools ---
    this.actionCatalog.registerHandler('tools.openTerminal', () =>
      this.selectBottomTool('terminal'),
    );
    this.actionCatalog.registerHandler('tools.dockerExplorer', () => this.selectLeftTool('docker'));
    this.actionCatalog.registerHandler('tools.databaseStudio', () => this.selectRightTool('sql'));
    this.actionCatalog.registerHandler('tools.compareFiles', () =>
      this.ensureBottomTool('compare'),
    );
    this.actionCatalog.registerHandler('tools.httpClient', () => this.selectRightTool('http'));
    this.actionCatalog.registerHandler('tools.extensions', () => this.selectLeftTool('extensions'));
    this.actionCatalog.registerHandler('tools.powerTools', () =>
      this.selectLeftTool('power-tools'),
    );
    this.actionCatalog.registerHandler('tools.notifications', () => {
      this.openNotificationsCenter();
    });
    this.actionCatalog.registerHandler('tools.securityCenter', () =>
      this.selectLeftTool('security'),
    );
    this.actionCatalog.registerHandler('tools.codeAnalysis', () => this.selectLeftTool('analysis'));
    this.actionCatalog.registerHandler('tools.aiAgent', () => this.selectRightTool('ai-agent'));
    this.actionCatalog.registerHandler('tools.agentSessions', () => this.openAgentSessionsCenter());
    this.actionCatalog.registerHandler('ai.newAgentTask', () => {
      this.openAgentSessionsCenter();
      this.agentSessionsService.openNewTaskComposer({
        title: '',
        prompt: '',
        entrySource: 'sessionsCenter',
      });
    });
    this.actionCatalog.registerHandler('ai.newAgentTaskFromSelection', () => {
      this.onNewAgentTaskFromEditorSelection({
        filePath: this.activeFileDisplayPath(),
        line: this.activeEditorFrame()?.caret?.line ?? 1,
        selection: this.activeEditorSelectionOrLine(),
      });
    });
    this.actionCatalog.registerHandler('tools.webStudio', () =>
      this.selectBottomTool('web-studio'),
    );
    this.actionCatalog.registerHandler('tools.profiler', () => this.selectBottomTool('profiler'));
    this.actionCatalog.registerHandler('tools.marketplace', () =>
      this.selectLeftTool('marketplace'),
    );
    this.actionCatalog.registerHandler('tools.remoteK8s', () => this.selectBottomTool('remote'));
    this.actionCatalog.registerHandler('tools.architecture', () => this.selectLeftTool('arch'));
    this.actionCatalog.registerHandler('tools.collab', () => this.selectRightTool('collab'));
    this.actionCatalog.registerHandler('tools.externalTerminal', () => {
      const targetDir = this.defaultExternalTerminalDir() || this.activeProjectRoot();
      void this.openInExternalTerminal(targetDir);
    });

    // --- Git ---
    this.actionCatalog.registerHandler('git.commit', () => this.openGitSection('commit'));
    this.actionCatalog.registerHandler('git.push', () => {
      void this.runQuickGitRemoteOp('push');
    });
    this.actionCatalog.registerHandler('git.updateProject', () => {
      void this.runQuickGitRemoteOp('pullRebase');
    });
    this.actionCatalog.registerHandler('git.pull', () => {
      void this.runQuickGitRemoteOp('pull');
    });
    this.actionCatalog.registerHandler('git.fetch', () => {
      void this.runQuickGitRemoteOp('fetch');
    });
    this.actionCatalog.registerHandler('git.merge', () =>
      this.openGitSection('log', false, (git) => git.openMergeDialog()),
    );
    this.actionCatalog.registerHandler('git.rebase', () => this.openGitSection('rebase'));
    this.actionCatalog.registerHandler('git.branches', () =>
      this.openGitSection('log', false, (git) => git.focusBranchesPane()),
    );
    this.actionCatalog.registerHandler('git.newBranch', () =>
      this.openGitSection('log', false, (git) => git.openNewBranchFlow()),
    );
    this.actionCatalog.registerHandler('git.newTag', () =>
      this.openGitSection('log', false, (git) => git.openCreateTagDialog()),
    );
    this.actionCatalog.registerHandler('git.resetHead', () =>
      this.openGitSection('log', false, (git) => git.openResetHeadDialog()),
    );
    this.actionCatalog.registerHandler('git.newWorktree', () => this.openGitSection('worktrees'));
    this.actionCatalog.registerHandler('git.worktrees', () => this.openGitSection('worktrees'));
    this.actionCatalog.registerHandler('git.showLog', () => this.openGitSection('log'));
    this.actionCatalog.registerHandler('git.createPatch', () => this.openGitSection('changelists'));
    this.actionCatalog.registerHandler('git.applyPatch', () => this.openGitSection('changelists'));
    this.actionCatalog.registerHandler('git.stash', () => this.openGitSection('stash'));
    this.actionCatalog.registerHandler('git.rollback', () => this.openGitSection('commit'));
    this.actionCatalog.registerHandler('git.fileHistory', () => {
      this.openGitFileHistoryTab(this.activeFileDisplayPath());
    });
    this.actionCatalog.registerHandler('git.fileHistorySelection', () => {
      this.openGitFileHistoryTab(
        this.activeFileDisplayPath(),
        this.editorRef()?.getActiveSelectionLineRange() ?? undefined,
      );
    });
    this.actionCatalog.registerHandler('git.blame', () => {
      this.openGitSection('commit', true);
    });
    this.actionCatalog.registerHandler('git.compareWithRevision', () => {
      void this.compareFileWithHead(this.activeFileDisplayPath());
    });
    this.actionCatalog.registerHandler('git.addToGitignore', () => {
      const selectedPath = this.explorerService.selectedPath();
      const selectedRow = selectedPath
        ? this.explorerService.visibleRows().find((r) => r.node.path === selectedPath)
        : undefined;
      if (selectedRow && selectedRow.depth > 0 && selectedRow.node.name !== '.gitignore') {
        void this.requestAddToIgnoreFile(
          selectedRow.node.path,
          selectedRow.node.name,
          'gitIgnore',
          { projectId: selectedRow.projectId, isDir: selectedRow.node.isDir },
        );
        return;
      }
      const activePath = this.activeFileDisplayPath();
      const activeName = this.activeFileDisplayName();
      if (activePath && activeName.toLowerCase() !== '.gitignore') {
        void this.requestAddToIgnoreFile(activePath, activeName, 'gitIgnore');
      } else {
        this.toastService.show('Select a file or folder to add to .gitignore', {
          severity: 'info',
        });
      }
    });
    this.actionCatalog.registerHandler('git.manageRemotes', () =>
      this.openGitSection('log', false, (git) => {
        void git.openManageRemotesDialog();
      }),
    );
    this.actionCatalog.registerHandler('git.clone', () => this.openWelcomeClone());
    this.actionCatalog.registerHandler('git.vcsOperationsPopup', () => {
      this.openVcsOperationsPopup();
    });

    // --- Accessibility & Modal Editing ---
    this.actionCatalog.registerHandler('editor.toggleScreenReaderMode', () => {
      this.toggleScreenReaderMode();
    });
    this.actionCatalog.registerHandler('editor.toggleTabFocusMode', () => {
      this.toggleTabFocusMode();
    });
    this.actionCatalog.registerHandler('editor.readCurrentLine', () => {
      this.editorRef()?.readCurrentLineAloud();
    });
    this.actionCatalog.registerHandler('editor.readLineDiagnostics', () => {
      this.editorRef()?.readCurrentLineDiagnosticsAloud();
    });
    this.actionCatalog.registerHandler('diff.accessibleNextChange', () => {
      this.navigateAccessibleDiff(1);
    });
    this.actionCatalog.registerHandler('diff.accessiblePrevChange', () => {
      this.navigateAccessibleDiff(-1);
    });
    this.actionCatalog.registerHandler('editor.toggleVimMode', () => {
      this.toggleVimMode();
    });
    this.actionCatalog.registerHandler('help.accessibilityHelp', () => {
      this.editorRef()?.openAccessibilityHelp();
    });

    // --- Window & Help ---
    this.actionCatalog.registerHandler('window.resetLayout', () => {
      this.layoutService.resetLayout();
      this.toastService.show('Restored default workspace layout', { severity: 'info' });
    });
    this.actionCatalog.registerHandler('help.about', () =>
      this.toastService.show('Dev Commander', {
        detail: 'Cross-platform IDE (Tauri 2 + Angular 22 + Rust Super-Editor)',
        severity: 'info',
      }),
    );
  }

  openQuickNav(mode: QuickNavMode): void {
    this.quickNavMode.set(mode);
    this.quickNavOpen.set(true);
  }

  onQuickNavNavigate(target: QuickNavTarget): void {
    this.quickNavOpen.set(false);
    void this.openFileInEditor(target.filePath, target.line, target.column);
    this.lastRunMessage.set(`Navigated to ${target.relPath}:${target.line}`);
  }

  private openGitSection(
    tab: GitBrowserTabKind,
    enableBlame = false,
    afterReady?: (git: GitBrowserHandle) => void,
  ): void {
    this.ensureBottomTool('git');
    const apply = (git: GitBrowserHandle) => {
      git.setTab(tab);
      if (enableBlame) {
        void git.setWorkingPreviewMode('blame');
      }
      afterReady?.(git);
    };
    const current = this.gitBrowserRef();
    if (current) {
      apply(current);
    } else {
      this.pendingGitBrowserAction.set(apply);
    }
  }

  private openVcsOperationsPopup(): void {
    const x = typeof window !== 'undefined' ? Math.round(window.innerWidth / 2 - 140) : 200;
    const y = 96;
    this.contextMenu.openAt(
      x,
      y,
      [
        {
          id: 'vcs.commit',
          label: 'Commit...',
          shortcut: 'Cmd+K',
          action: () => this.openGitSection('commit'),
        },
        {
          id: 'vcs.push',
          label: 'Push...',
          shortcut: 'Shift+Cmd+K',
          action: () => void this.actionCatalog.execute('git.push'),
        },
        {
          id: 'vcs.pull',
          label: 'Pull / Update Project',
          shortcut: 'Cmd+T',
          action: () => void this.actionCatalog.execute('git.updateProject'),
        },
        {
          id: 'vcs.log',
          label: 'Show Git Log',
          separatorBefore: true,
          action: () => this.openGitSection('log'),
        },
        {
          id: 'vcs.stash',
          label: 'Stash Changes...',
          action: () => this.openGitSection('stash'),
        },
        {
          id: 'vcs.worktrees',
          label: 'Manage Worktrees...',
          action: () => this.openGitSection('worktrees'),
        },
        {
          id: 'vcs.blame',
          label: 'Annotate Current File with Git Blame',
          separatorBefore: true,
          action: () => this.openGitSection('commit', true),
        },
      ],
      'VCS Operations',
    );
  }

  async openRelatedFile(): Promise<void> {
    const currentPath = this.activeFileDisplayPath();
    if (!currentPath) {
      return;
    }
    try {
      let linked = await this.backend.findLinkedFiles(currentPath);
      if (linked.length === 0) {
        linked = this.findBrowserRelatedFiles(currentPath);
      }
      const next = linked.find((p) => p !== currentPath);
      if (next) {
        await this.openFileInEditor(next, 1, 1);
        this.lastRunMessage.set(`Switched to related file: ${basenameOf(next)}`);
        return;
      }
      this.toastService.show(`No related file found for ${basenameOf(currentPath)}`, {
        severity: 'info',
      });
    } catch (err) {
      this.toastService.show('Failed to locate related files', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  private findBrowserRelatedFiles(currentPath: string): string[] {
    const normalized = currentPath.replace(/\\/g, '/');
    const baseName = basenameOf(normalized);
    const stem = baseName
      .replace(/\.spec\.(ts|js|tsx|jsx)$/, '')
      .replace(/\.test\.(ts|js|tsx|jsx)$/, '')
      .replace(/\.component\.(ts|html|css|scss)$/, '')
      .replace(/\.[^.]+$/, '');
    const candidates = new Set<string>();
    for (const file of this.files()) {
      if (file.path !== currentPath && basenameOf(file.path).startsWith(stem)) {
        candidates.add(file.path);
      }
    }
    for (const row of this.explorerService.visibleRows()) {
      if (
        !row.node.isDir &&
        row.node.path !== currentPath &&
        basenameOf(row.node.path).startsWith(stem)
      ) {
        candidates.add(row.node.path);
      }
    }
    return [...candidates];
  }

  async openInExternalTerminal(targetPath: string, profileId?: string): Promise<void> {
    const dir = targetPath || this.defaultExternalTerminalDir() || this.activeProjectRoot();
    if (!this.backend.isDesktop) {
      this.ensureBottomTool('terminal');
      this.lastRunMessage.set(`Built-in Terminal active for ${dir}`);
      this.toastService.show(
        'External OS terminal requires desktop app; opened built-in terminal',
        {
          detail: dir,
          severity: 'info',
        },
      );
      return;
    }
    try {
      const spec = await this.backend.openExternalTerminal(dir, profileId ?? null);
      this.lastRunMessage.set(`Opened External Terminal in ${spec?.workingDir ?? dir}`);
      this.toastService.show('Opened External Terminal', {
        detail: spec?.workingDir ?? dir,
        severity: 'success',
      });
    } catch (err) {
      this.toastService.show('Failed to launch External Terminal', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  openRenameFileModal(filePath: string, currentTitle: string): void {
    this.renameFileTargetPath.set(filePath);
    this.renameFileDraft.set(currentTitle || basenameOf(filePath));
    this.renameFileModalOpen.set(true);
  }

  onRenameFileInput(event: Event): void {
    this.renameFileDraft.set((event.target as HTMLInputElement).value);
  }

  async submitRenameFileModal(event: Event): Promise<void> {
    event.preventDefault();
    const targetPath = this.renameFileTargetPath().trim();
    const nextName = this.renameFileDraft().trim();
    this.renameFileModalOpen.set(false);
    if (!targetPath || !nextName) {
      return;
    }
    const renamedPath = await this.explorerService.renameEntry(targetPath, nextName);
    if (renamedPath) {
      this.toastService.show(`Renamed to ${nextName}`, {
        detail: renamedPath,
        severity: 'success',
      });
    } else if (this.explorerService.errorMessage()) {
      this.toastService.show('Rename failed', {
        detail: this.explorerService.errorMessage() ?? undefined,
        severity: 'error',
      });
    }
  }

  onWorkbenchDragOver(event: DragEvent): void {
    const dt = event.dataTransfer;
    if (!dt) {
      return;
    }
    const hasFiles = Array.from(dt.types ?? []).includes('Files');
    if (hasFiles) {
      event.preventDefault();
      dt.dropEffect = 'copy';
      this.osFileDropActive.set(true);
    }
  }

  onWorkbenchDragLeave(event: DragEvent): void {
    if (event.relatedTarget === null) {
      this.osFileDropActive.set(false);
    }
  }

  async onWorkbenchDrop(event: DragEvent): Promise<void> {
    this.osFileDropActive.set(false);
    const dt = event.dataTransfer;
    if (!dt || !dt.files || dt.files.length === 0) {
      return;
    }
    event.preventDefault();
    for (const file of Array.from(dt.files)) {
      const desktopPath = (file as File & { readonly path?: string }).path;
      if (desktopPath && this.backend.isDesktop) {
        await this.handleDroppedPaths([desktopPath]);
        continue;
      }
      if (isUnsupportedBinaryPath(file.name)) {
        this.notifyUnsupportedBinaryFile(file.name);
        continue;
      }
      try {
        const text = await file.text();
        await this.editorRef()?.openFileAt(file.name, 1, 1, text);
        this.activeBufferText.set(text);
        this.lastRunMessage.set(`Opened dropped file: ${file.name}`);
      } catch (err: unknown) {
        if (isUnsupportedBinaryError(err)) {
          this.notifyUnsupportedBinaryFile(file.name, extractBinaryErrorMessage(err));
        } else {
          this.toastService.show(`Could not read dropped file ${file.name}`, { severity: 'error' });
        }
      }
    }
  }

  async handleDroppedPaths(paths: readonly string[]): Promise<void> {
    for (const rawPath of paths) {
      const trimmed = rawPath.trim();
      if (!trimmed) {
        continue;
      }
      if (isUnsupportedBinaryPath(trimmed)) {
        this.notifyUnsupportedBinaryFile(trimmed);
        continue;
      }
      if (isRasterImagePath(trimmed)) {
        await this.openFileInEditor(trimmed, 1, 1);
        this.lastRunMessage.set(`Opened dropped file: ${basenameOf(trimmed)}`);
        continue;
      }
      try {
        // Attempt reading as text file first; if it fails (e.g. directory), open as project folder.
        await this.backend.readTextFile(trimmed);
        await this.openFileInEditor(trimmed, 1, 1);
        this.lastRunMessage.set(`Opened dropped file: ${basenameOf(trimmed)}`);
      } catch (err: unknown) {
        const msg = extractBinaryErrorMessage(err);
        if (/exceeds 16 MB/i.test(msg)) {
          // Large file (not a directory): let the streaming editor check binary/text directly.
          await this.openFileInEditor(trimmed, 1, 1);
          continue;
        }
        await this.loadProjectAtPath(trimmed, false);
      }
    }
  }

  async openProjectFolder(attach = false): Promise<void> {
    if (this.backend.isDesktop) {
      const picked = await this.backend.pickFolderDialog(
        attach ? 'Attach Folder to Workspace' : 'Open Project Folder',
        this.activeProject()?.rootPath,
      );
      if (!picked) {
        return;
      }
      await this.loadProjectAtPath(picked, attach);
      return;
    }

    this.folderModalAttach.set(attach);
    this.folderPathDraft.set(this.activeProjectRoot());
    this.folderModalOpen.set(true);
  }

  async openSingleFile(): Promise<void> {
    if (!this.backend.isDesktop) {
      this.toastService.show('Select any file in the Project Explorer to open it', {
        severity: 'info',
      });
      return;
    }
    const picked = await this.backend.pickFileDialog('Open File', this.activeProject()?.rootPath);
    if (!picked) {
      return;
    }
    await this.openFileInEditor(picked, 1, 1);
  }

  async submitFolderModal(event: Event): Promise<void> {
    event.preventDefault();
    const path = this.folderPathDraft().trim();
    if (!path) {
      return;
    }
    this.folderModalOpen.set(false);
    await this.loadProjectAtPath(path, this.folderModalAttach());
  }

  onFolderPathInput(event: Event): void {
    this.folderPathDraft.set((event.target as HTMLInputElement).value);
  }

  async loadProjectAtPath(path: string, attach: boolean): Promise<void> {
    if (attach) {
      const project = await this.explorerService.attachProject(path);
      if (project) {
        if ((this.editorRef()?.buffers().length ?? 0) === 0) {
          await this.openDefaultProjectRootFile(project);
        }
        this.lastRunMessage.set(`Workspace: ${project.name} (${project.rootPath})`);
        this.toastService.show(`Attached project ${project.name}`, {
          detail: project.rootPath,
          severity: 'success',
        });
        if (!this.layoutService.leftDock().open) {
          this.layoutService.toggleSideDock('left', 'project');
        }
      } else if (this.explorerService.errorMessage()) {
        this.toastService.show('Could not open folder', {
          detail: this.explorerService.errorMessage() ?? undefined,
          severity: 'error',
        });
      }
      return;
    }

    const prevProjects = this.explorerService.openProjects();
    if (prevProjects.length === 1 && sameProjectRoot(prevProjects[0].rootPath, path)) {
      const current = prevProjects[0];
      if ((this.editorRef()?.buffers().length ?? 0) === 0) {
        await this.openDefaultProjectRootFile(current);
      }
      this.lastRunMessage.set(`Workspace: ${current.name} (${current.rootPath})`);
      if (!this.layoutService.leftDock().open) {
        this.layoutService.toggleSideDock('left', 'project');
      }
      return;
    }

    if (this.hasDirtyBuffers()) {
      this.pendingUnsavedAction.set({ kind: 'switchProject', path });
      this.unsavedCloseModalOpen.set(true);
      return;
    }

    await this.performProjectSwitch(path);
  }

  private async performProjectSwitch(path: string): Promise<void> {
    const prevProjects = this.explorerService.openProjects();
    this.persistProjectSessionsFor(prevProjects);

    this.switchingProjectSession.set(true);
    try {
      const project = await this.explorerService.openProject(path);
      if (!project) {
        if (this.explorerService.errorMessage()) {
          this.toastService.show('Could not open folder', {
            detail: this.explorerService.errorMessage() ?? undefined,
            severity: 'error',
          });
        }
        return;
      }

      const editor = this.editorRef();
      if (editor) {
        await editor.ready;
        await editor.closeAllBuffers(true, { force: true, clearHistory: true });
      }
      this.activeEditorBuffer.set(null);
      this.activeEditorFrame.set(null);
      this.activeBufferText.set('');
      this.activeEditorWorkspacePanel.set(null);
      this.activeEditorGitHunks.set([]);
      this.activeEditorBlameAnnotations.set([]);
      this.vcsOverlayGeneration++;

      const savedSession = this.collectSessionForProjects([project]);
      if (savedSession.expandedPaths.length > 0) {
        await this.explorerService.restoreExpandedDirectories(savedSession.expandedPaths);
      }
      let restoredCount = 0;
      if (editor && savedSession.openFiles.length > 0) {
        const restored: string[] = [];
        for (const filePath of savedSession.openFiles) {
          try {
            await editor.openFileAt(filePath);
            restored.push(filePath);
          } catch {
            // Deleted or moved since the project was last open.
          }
        }
        restoredCount = restored.length;
        const activeTarget =
          savedSession.activeFile && restored.includes(savedSession.activeFile)
            ? savedSession.activeFile
            : restored[restored.length - 1];
        if (activeTarget) {
          await this.openFileInEditor(activeTarget, 1, 1);
        }
      }
      if (editor && restoredCount === 0) {
        await this.openDefaultProjectRootFile(project);
      }

      this.syncCurrentSessionSnapshot();

      this.lastRunMessage.set(`Workspace: ${project.name} (${project.rootPath})`);
      this.toastService.show(`Opened project ${project.name}`, {
        detail: project.rootPath,
        severity: 'success',
      });
      if (!this.layoutService.leftDock().open) {
        this.layoutService.toggleSideDock('left', 'project');
      }
    } finally {
      this.switchingProjectSession.set(false);
    }
  }

  openProjectMenu(event: MouseEvent): void {
    event.preventDefault();
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const x = rect ? rect.left : event.clientX;
    const y = rect ? rect.bottom + 4 : event.clientY;

    const items: ContextMenuItem[] = [
      {
        id: 'project.openFolder',
        label: 'Open Folder...',
        shortcut: 'Cmd+O',
        action: () => void this.openProjectFolder(false),
      },
      {
        id: 'project.attachFolder',
        label: 'Attach Folder to Workspace...',
        action: () => void this.openProjectFolder(true),
      },
      {
        id: 'project.openFile',
        label: 'Open File...',
        action: () => void this.openSingleFile(),
      },
    ];

    const openProjects = this.explorerService.openProjects();
    if (openProjects.length > 0) {
      openProjects.forEach((proj, idx) => {
        items.push({
          id: `project.switch.${proj.id}`,
          label: `${proj.id === this.activeProject()?.id ? '* ' : ''}${proj.name}`,
          separatorBefore: idx === 0,
          action: () => void this.switchToOpenProject(proj.id),
        });
      });
      const activeProj = this.activeProject() ?? openProjects[0];
      items.push({
        id: 'project.closeActive',
        label:
          openProjects.length > 1 ? `Close Project (${activeProj.name})` : 'Close Project / Folder',
        icon: 'close',
        separatorBefore: true,
        action: () => void this.closeActiveProject(activeProj.id, activeProj.name),
      });
      if (openProjects.length > 1) {
        items.push({
          id: 'project.closeAll',
          label: 'Close All Projects',
          icon: 'close',
          action: () => void this.closeAllProjects(),
        });
      }
    }

    const recent = this.explorerService
      .recentProjects()
      .filter((r) => !openProjects.some((o) => o.rootPath === r.rootPath));
    if (recent.length > 0) {
      recent.slice(0, 6).forEach((proj, idx) => {
        items.push({
          id: `project.recent.${proj.id}`,
          label: `Recent: ${proj.name}`,
          separatorBefore: idx === 0,
          action: () => void this.loadProjectAtPath(proj.rootPath, false),
        });
      });
    }

    this.contextMenu.openAt(x, y, items, 'Workspace Projects');
  }

  private notifyUnsupportedBinaryFile(path: string, backendReason?: string): void {
    const name = basenameOf(path) || path;
    const category = binaryFileCategoryLabel(path);
    const reason =
      backendReason && backendReason.trim().length > 0
        ? backendReason.trim()
        : `${category} - use right-click -> Open In -> Open in Associated Application`;
    this.lastRunMessage.set(
      `Skipped binary file ${name} (${category}) - not displayable in editor`,
    );
    this.toastService.show(`Binary file '${name}' cannot be displayed in the editor`, {
      detail: reason,
      severity: 'info',
    });
  }

  private async openFileInEditor(path: string, line = 1, column = 1): Promise<void> {
    if (isUnsupportedBinaryPath(path)) {
      this.notifyUnsupportedBinaryFile(path);
      return;
    }
    const editor = this.editorRef();
    if (editor) {
      try {
        await editor.openFileAt(path, line, column);
      } catch (err: unknown) {
        if (isUnsupportedBinaryError(err)) {
          this.notifyUnsupportedBinaryFile(path, extractBinaryErrorMessage(err));
          return;
        }
        const detail = extractBinaryErrorMessage(err);
        this.toastService.show(`Failed to open ${basenameOf(path) || path}`, {
          detail: detail || undefined,
          severity: 'error',
        });
        return;
      }
      this.activeEditorWorkspacePanel.set(null);
      const activeBuf =
        this.activeEditorBuffer() ??
        editor.buffers().find((b) => b.id === editor.activeBufferId()) ??
        null;
      const isImage = isRasterImagePath(path);
      const skipFullText =
        isImage ||
        Boolean(activeBuf?.largeFileProfile?.disableFullTextSync) ||
        this.backend.isDesktop;
      let text = '';
      if (!skipFullText) {
        if (activeBuf && this.pendingActiveBufferTextFetch?.bufferId === activeBuf.id) {
          text = await this.pendingActiveBufferTextFetch.promise;
        } else {
          text = await editor.getActiveBufferText();
        }
      }
      this.activeBufferText.set(text);
      this.recordEditorRecentLocation(
        activeBuf ?? {
          title: basenameOf(path),
          path,
        },
        this.activeEditorFrame(),
        false,
        { line, column, fullText: text },
      );
    } else {
      this.activeEditorWorkspacePanel.set(null);
    }
    const match = this.files().find((f) => f.path === path || f.name === basenameOf(path));
    if (match) {
      this.activeFileId.set(match.id);
    }
  }

  private async saveAllBuffers(): Promise<void> {
    const editor = this.editorRef();
    if (!editor) {
      return;
    }
    const count = await editor.saveAllBuffers();
    this.toastService.show(
      count > 0 ? `Saved ${count} modified file(s)` : 'All open buffers are already saved',
      { severity: 'success' },
    );
    await this.refreshProjectContext(this.activeProjectRoot());
  }

  async switchToOpenProject(projectId: string): Promise<void> {
    const switched = await this.explorerService.setActiveProject(projectId);
    if (switched) {
      this.lastRunMessage.set(`Active workspace: ${switched.name} (${switched.rootPath})`);
      this.toastService.show(`Switched active project to ${switched.name}`, {
        detail: switched.rootPath,
        severity: 'info',
      });
    }
  }

  async closeActiveProject(projectId: string, projectName: string): Promise<void> {
    const closingProject = this.explorerService.openProjects().find((p) => p.id === projectId);
    if (closingProject) {
      this.persistProjectSessionsFor([closingProject]);
    }
    this.switchingProjectSession.set(true);
    try {
      await this.explorerService.closeProject(projectId);
      const remainingProjects = this.explorerService.openProjects();
      if (remainingProjects.length === 0) {
        await this.editorRef()?.closeAllBuffers(true, { force: true, clearHistory: true });
        this.activeEditorBuffer.set(null);
        this.activeEditorFrame.set(null);
        this.activeBufferText.set('');
        this.resetWorkspaceState();
      } else if (closingProject) {
        await this.closeBuffersBelongingToRoots([closingProject.rootPath], remainingProjects);
      }
      this.syncCurrentSessionSnapshot();
    } finally {
      this.switchingProjectSession.set(false);
    }
    this.toastService.show(`Closed project ${projectName}`, { severity: 'info' });
  }

  async closeOtherProjects(keepProjectId: string, keepProjectName: string): Promise<void> {
    const closingProjects = this.explorerService
      .openProjects()
      .filter((p) => p.id !== keepProjectId);
    this.persistProjectSessionsFor(closingProjects);
    this.switchingProjectSession.set(true);
    try {
      await this.explorerService.closeOtherProjects(keepProjectId);
      await this.closeBuffersBelongingToRoots(
        closingProjects.map((p) => p.rootPath),
        this.explorerService.openProjects(),
      );
      this.syncCurrentSessionSnapshot();
    } finally {
      this.switchingProjectSession.set(false);
    }
    this.toastService.show(`Closed all projects except ${keepProjectName}`, { severity: 'info' });
  }

  resetWorkspaceState(): void {
    this.syncedTrustWorkspace = null;
    this.syncingTrustFromBackend = false;
    this.lastBackendTrustState = null;
    this.trustSyncGeneration++;
    this.vcsOverlayGeneration++;
    this.gitBranchLabel.set('');
    this.activeGitRemoteUrl.set(null);
    this.activeRunConfig.set('');
    this.activeEditorGitHunks.set([]);
    this.activeEditorBlameAnnotations.set([]);
    this.defaultExternalTerminalDir.set('');
    this.paletteWorkspaceFiles.set([]);
    this.externalFileConflict.set(null);
    this.activeEditorWorkspacePanel.set(null);
    this.lspOutlineSymbols.set([]);
    this.lastRecordedLocation = null;
    this.packagesService.reset();
    this.lspService.resetWorkspace();
    this.searchService.resetWorkspace();
    this.debugService.resetWorkspace();
    this.testRunnerService.resetWorkspace();
    this.securityService.clearCurrentWorkspace();
    this.codeAnalysisService.resetWorkspace();
    this.architectureService.resetWorkspace();
    this.productivityService.resetWorkspace();
    this.servicesStore.resetWorkspace();
    this.webStudioService.resetWorkspace();
    this.marketplaceService.setWorkspaceRoot('');
    this.remoteService.resetWorkspace();
    this.aiAgentService.setWorkspaceRoot('');
  }

  async closeAllProjects(): Promise<void> {
    this.persistProjectSessionsFor(this.explorerService.openProjects());
    this.switchingProjectSession.set(true);
    try {
      await this.explorerService.closeAllProjects();
      await this.editorRef()?.closeAllBuffers(true, { force: true, clearHistory: true });
      this.activeEditorBuffer.set(null);
      this.activeEditorFrame.set(null);
      this.activeBufferText.set('');
      this.resetWorkspaceState();
      this.syncCurrentSessionSnapshot();
    } finally {
      this.switchingProjectSession.set(false);
    }
    this.lastRunMessage.set('Closed all projects and open files');
    this.toastService.show('Closed all projects', { severity: 'info' });
  }

  onEditorBufferSaved(buffer: BufferSummary): void {
    if (buffer.path) {
      const normPath = buffer.path.replace(/\\/g, '/');
      this.recentSelfSaves.set(normPath, Date.now());
      this.dismissedConflictContent.delete(normPath);
    }
    this.toastService.show(`Saved ${buffer.title}`, {
      detail: buffer.path ?? undefined,
      severity: 'success',
    });
    if (buffer.path && this.testRunnerService.liveTestingEnabled()) {
      void this.testRunnerService.notifyFilesChanged([buffer.path]);
    }
    if (buffer.path) {
      const savedPath = buffer.path;
      const skipFullText = Boolean(buffer.largeFileProfile?.disableFullTextSync);
      const skipLsp = Boolean(buffer.largeFileProfile?.disableLspSync);
      if (skipFullText) {
        this.recordEditorRecentLocation(buffer, this.activeEditorFrame(), true, {
          fullText: '',
        });
      } else {
        void this.editorRef()
          ?.getActiveBufferText()
          .then((text) => {
            this.recordEditorRecentLocation(buffer, this.activeEditorFrame(), true, {
              fullText: text,
            });
            if (!this.backend.isDesktop && this.workspaceBackend?.recordHistorySnapshot) {
              void this.workspaceBackend.recordHistorySnapshot(savedPath, text, 'save');
            }
          });
      }
      if (!skipLsp) {
        void this.lspService.pullDiagnostics(savedPath);
        void this.refreshLspOutlineSymbols(savedPath);
        void this.productivityService.refreshTodosFromBackend();
        void this.refreshActiveEditorVcsOverlays(
          savedPath,
          this.settingsStore.committed().versionControl.showInlineBlame,
        );
      }
    }
    void this.refreshProjectContext(this.activeProjectRoot());
  }

  onWorkbenchWindowFocus(): void {
    void this.syncOpenFilesWithDisk();
    this.scheduleGitStatusRefresh(0);
  }

  onDocumentVisibilityChange(): void {
    if (typeof document !== 'undefined' && document.visibilityState === 'visible') {
      void this.syncOpenFilesWithDisk();
      this.scheduleGitStatusRefresh(0);
    }
  }

  async syncOpenFilesWithDisk(changedPaths?: readonly string[]): Promise<void> {
    if (this.externalSyncInFlight) {
      return;
    }
    const editor = this.editorRef();
    if (!editor) {
      return;
    }
    this.externalSyncInFlight = true;
    try {
      const openBuffers = await editor.getOpenBuffersSnapshot();
      const filterSet =
        changedPaths && changedPaths.length > 0
          ? new Set(changedPaths.map((p) => p.replace(/\\/g, '/')))
          : null;
      const now = Date.now();

      for (const buf of openBuffers) {
        if (!buf.path || buf.largeFileProfile?.disableFullTextSync) {
          continue;
        }
        const normPath = buf.path.replace(/\\/g, '/');
        if (filterSet && !filterSet.has(normPath)) {
          continue;
        }
        const lastSelfSave = this.recentSelfSaves.get(normPath);
        if (lastSelfSave !== undefined && now - lastSelfSave < 1200) {
          continue;
        }

        const diskContent = await this.readDiskContentForWatch(buf.path, normPath);
        if (diskContent === null) {
          continue;
        }

        const currentText = await editor.getBufferText(buf.id);
        const normalizedDisk = diskContent.replace(/\r\n/g, '\n');
        const normalizedCurrent = currentText.replace(/\r\n/g, '\n');
        if (normalizedDisk === normalizedCurrent) {
          continue;
        }

        if (!buf.dirty) {
          await editor.reloadBufferContent(buf.id, diskContent);
          if (this.activeEditorBuffer()?.id === buf.id) {
            this.activeBufferText.set(diskContent);
          }
          this.dismissedConflictContent.delete(normPath);
          this.lastRunMessage.set(`Reloaded ${buf.title} from disk`);
          this.toastService.show(`Reloaded ${buf.title} from disk`, {
            detail: buf.path,
            severity: 'info',
          });
        } else {
          if (this.dismissedConflictContent.get(normPath) === normalizedDisk) {
            continue;
          }
          const existingConflict = this.externalFileConflict();
          if (!existingConflict || existingConflict.bufferId === buf.id) {
            this.externalFileConflict.set({
              bufferId: buf.id,
              title: buf.title,
              path: buf.path,
              diskContent,
            });
          }
        }
      }
    } finally {
      this.externalSyncInFlight = false;
    }
  }

  async resolveExternalFileConflict(choice: 'reload' | 'overwrite' | 'keep'): Promise<void> {
    const conflict = this.externalFileConflict();
    if (!conflict) {
      return;
    }
    const editor = this.editorRef();
    const normPath = conflict.path.replace(/\\/g, '/');
    this.externalFileConflict.set(null);

    if (choice === 'reload') {
      if (editor) {
        await editor.reloadBufferContent(conflict.bufferId, conflict.diskContent);
      }
      if (this.activeEditorBuffer()?.id === conflict.bufferId) {
        this.activeBufferText.set(conflict.diskContent);
      }
      this.dismissedConflictContent.delete(normPath);
      this.lastRunMessage.set(`Loaded disk version of ${conflict.title}`);
      this.toastService.show(`Loaded disk version of ${conflict.title}`, {
        detail: conflict.path,
        severity: 'info',
      });
    } else if (choice === 'overwrite') {
      this.recentSelfSaves.set(normPath, Date.now());
      this.dismissedConflictContent.delete(normPath);
      if (editor) {
        const memoryText = await editor.getBufferText(conflict.bufferId);
        await this.externalFileSource?.writeDiskContent?.(normPath, memoryText);
        await editor.saveBufferById(conflict.bufferId);
      }
      this.lastRunMessage.set(`Overwrote ${conflict.title} on disk`);
    } else {
      this.dismissedConflictContent.set(normPath, conflict.diskContent.replace(/\r\n/g, '\n'));
      this.lastRunMessage.set(`Kept in-memory changes for ${conflict.title}`);
    }
  }

  private async readDiskContentForWatch(rawPath: string, normPath: string): Promise<string | null> {
    if (this.externalFileSource) {
      return await this.externalFileSource.readDiskContent(normPath);
    }
    if (!this.backend.isDesktop) {
      return null;
    }
    if (!rawPath.startsWith('/') && !/^[A-Za-z]:[\\/]/.test(rawPath)) {
      return null;
    }
    try {
      return await this.backend.readTextFile(rawPath);
    } catch {
      return null;
    }
  }

  onEditorBreakpointToggled(line: number): void {
    const filePath = this.activeFileDisplayPath();
    void this.debugService.toggleBreakpoint(filePath, line);
    this.toastService.show(`Toggled breakpoint at ${basenameOf(filePath)}:${line}`, {
      severity: 'info',
      durationMs: 1800,
    });
  }

  openCustomDiff(opts: {
    readonly leftLabel: string;
    readonly rightLabel: string;
    readonly leftContent: string;
    readonly rightContent: string;
    readonly leftPath?: string;
    readonly rightPath?: string;
    readonly mode?: CompareViewMode;
  }): void {
    this.compareLeftLabel.set(opts.leftLabel);
    this.compareRightLabel.set(opts.rightLabel);
    this.compareLeftContent.set(opts.leftContent);
    this.compareRightContent.set(opts.rightContent);
    this.compareLeftPath.set(opts.leftPath ?? '');
    this.compareRightPath.set(opts.rightPath ?? '');
    this.compareMergeTargetPath.set('');
    this.compareModeOverride.set(opts.mode ?? 'sideBySide');
    this.hasCustomCompare.set(true);
    this.ensureBottomTool('compare');
  }

  onCompareWithClipboard(req: {
    readonly title: string;
    readonly left: string;
    readonly right: string;
  }): void {
    this.openCustomDiff({
      leftLabel: `${req.title} (Editor)`,
      rightLabel: 'Clipboard',
      leftContent: req.left,
      rightContent: req.right,
    });
  }

  onDebugOpenLocation(loc: DebugLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onTestOpenLocation(loc: TestLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onTestOpenDiff(req: TestDiffRequestEvent): void {
    this.openCustomDiff({
      leftLabel: `${req.testName} (Expected)`,
      rightLabel: `${req.testName} (Actual)`,
      leftContent: req.expected,
      rightContent: req.actual,
    });
  }

  onDebugTestNode(node: TestNode): void {
    this.ensureBottomTool('debug');
    const filePath = node.filePath ?? '';
    const testName = node.kind === 'test' ? node.label : undefined;
    void this.debugService.debugTest(filePath, testName, node.framework, this.activeProjectRoot());
    this.lastRunMessage.set(`Debugging test: ${node.label}`);
  }

  onHttpCompareResponses(ev: HttpCompareResponsesEvent): void {
    this.openCustomDiff({
      leftLabel: ev.leftLabel,
      rightLabel: ev.rightLabel,
      leftContent: ev.left.responseBody,
      rightContent: ev.right.responseBody,
    });
  }

  readonly todoPreviewReader = async (filePath: string): Promise<string | null> => {
    if (!this.backend.isDesktop || !filePath.trim()) {
      return null;
    }
    try {
      return await this.backend.readTextFile(filePath);
    } catch {
      return null;
    }
  };

  onPowerToolsNavigate(target: ProductivityNavigationTarget): void {
    void this.openFileInEditor(target.filePath, target.line, target.column ?? 1);
  }

  onTimelineDiffRequested(req: TimelineDiffRequest): void {
    this.openCustomDiff({
      leftLabel: req.leftLabel,
      rightLabel: req.rightLabel,
      leftContent: req.leftContent,
      rightContent: req.rightContent,
    });
  }

  onScratchOpened(scratch: ScratchFileEntry): void {
    void this.editorRef()?.openFileAt(scratch.path, 1, 1, scratch.content);
    this.lastRunMessage.set(`Opened scratch: ${scratch.name}`);
  }

  onSwitcherToolSelected(item: SwitcherToolWindowItem): void {
    this.switcherOpen.set(false);
    switch (item.id) {
      case 'project':
      case 'structure':
      case 'npm':
      case 'docker':
      case 'bookmarks':
      case 'tests':
      case 'power-tools':
      case 'extensions':
      case 'security':
      case 'analysis':
      case 'arch':
      case 'marketplace':
        this.selectLeftTool(item.id);
        break;
      case 'git':
      case 'terminal':
      case 'find':
      case 'compare':
      case 'problems':
      case 'debug':
      case 'services':
      case 'web-studio':
      case 'profiler':
      case 'remote':
        this.ensureBottomTool(item.id);
        break;
      case 'search':
        this.ensureBottomTool('find');
        break;
      case 'database':
        this.selectRightTool('sql');
        break;
      case 'ai':
      case 'ai-agent':
      case 'http':
      case 'collab':
        this.selectRightTool(item.id);
        break;
      default:
        break;
    }
  }

  onSwitcherTabSelected(tab: SwitcherOpenTabItem): void {
    this.switcherOpen.set(false);
    this.activeEditorWorkspacePanel.set(null);
    const editor = this.editorRef();
    if (editor && editor.buffers().some((b) => b.id === tab.id)) {
      void editor.selectBuffer(tab.id);
      return;
    }
    void this.openFileInEditor(tab.filePath, 1, 1);
  }

  onSwitcherTabClosed(tab: SwitcherOpenTabItem): void {
    const editor = this.editorRef();
    if (editor && editor.buffers().some((b) => b.id === tab.id)) {
      void editor.closeTab(tab.id);
    }
  }

  onRecentLocationSelected(loc: RecentLocationEntry): void {
    this.recentLocationsOpen.set(false);
    void this.openFileInEditor(loc.filePath, loc.line, loc.column);
  }

  openNotificationsCenter(): void {
    const bottom = this.layoutService.bottomDock();
    if (
      bottom.open &&
      bottom.activeToolId === 'services' &&
      this.servicesInitialTab() === 'notifications'
    ) {
      this.hideBottomPanel();
      return;
    }
    this.servicesInitialTab.set('notifications');
    this.ensureBottomTool('services');
  }

  onServicePortOpenRequested(portItem: ListeningPortItem): void {
    if (/^https?:\/\//i.test(portItem.url)) {
      void this.openExternalUrl(portItem.url);
      return;
    }
    const msg = `${portItem.url} is not an HTTP(S) browser URL`;
    this.lastRunMessage.set(msg);
    this.toastService.show(msg, { severity: 'info' });
  }

  onServiceNotificationAction(notification: NotificationRecord): void {
    const commandId = notification.actionCommandId?.trim() ?? '';
    if (commandId.startsWith('agent-session-review:')) {
      const sid = commandId.slice('agent-session-review:'.length);
      this.openAgentSessionsCenter();
      void this.agentSessionsService.selectSession(sid).then(() => {
        this.agentSessionsService.activeSubView.set('review');
        void this.agentSessionsService.loadReviewDiff(sid);
      });
      return;
    }
    if (commandId.startsWith('agent-session:')) {
      const sid = commandId.slice('agent-session:'.length);
      this.openAgentSessionsCenter();
      void this.agentSessionsService.selectSession(sid).then((full) => {
        if (full) {
          this.onOpenManagedSessionInAgentPanel(full);
        }
      });
      return;
    }
    if (commandId.startsWith('services.openPort.')) {
      const port = Number.parseInt(commandId.slice('services.openPort.'.length), 10);
      if (Number.isFinite(port) && port > 0) {
        const knownPort = this.servicesStore.ports().find((item) => item.port === port);
        const url =
          knownPort && /^https?:\/\//i.test(knownPort.url)
            ? knownPort.url
            : `http://localhost:${port}`;
        void this.openExternalUrl(url);
        return;
      }
    }
    if (/^https?:\/\//i.test(commandId)) {
      void this.openExternalUrl(commandId);
      return;
    }
    if (commandId) {
      void this.actionCatalog.execute(commandId);
      return;
    }
    const urlMatch = /https?:\/\/[^\s)]+/i.exec(notification.message);
    if (urlMatch) {
      void this.openExternalUrl(urlMatch[0]);
    }
  }

  async openExternalUrl(url: string): Promise<void> {
    try {
      await this.backend.openExternalUrl(url);
      this.lastRunMessage.set(`Opened ${url} in browser`);
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      this.lastRunMessage.set(`Failed to open ${url}: ${detail}`);
      this.toastService.show(`Failed to open ${url}`, {
        detail,
        severity: 'error',
      });
    }
  }

  startDebugSelected(): void {
    this.ensureBottomTool('debug');
    void this.debugService.start();
  }

  onWorkbenchKeydown(event: KeyboardEvent): void {
    if (event.isComposing || event.keyCode === 229) {
      return;
    }
    if (this.productivityService.viewModes().screencastMode) {
      const parts: string[] = [];
      if (event.metaKey) parts.push('Cmd');
      if (event.ctrlKey) parts.push('Ctrl');
      if (event.altKey) parts.push('Alt');
      if (event.shiftKey) parts.push('Shift');
      if (!['Meta', 'Control', 'Alt', 'Shift'].includes(event.key)) {
        parts.push(event.key.length === 1 ? event.key.toUpperCase() : event.key);
      }
      if (parts.length > 0) {
        this.productivityService.pushKeystroke(parts.join('+'));
      }
    }
    const target = event.target as HTMLElement | null;
    if (target) {
      const tag = target.tagName;
      const isEditorSurface =
        target.classList.contains('se-ime-capture') ||
        target.classList.contains('se-ime-input') ||
        target.dataset['dcEditorSurface'] === 'true';
      const isEditable =
        (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || target.isContentEditable) &&
        !isEditorSurface;
      if (isEditable) {
        return;
      }
    }
    if (event.defaultPrevented) {
      return;
    }
    if (event.ctrlKey && event.key === 'Tab') {
      event.preventDefault();
      this.switcherOpen.set(true);
    } else if ((event.metaKey || event.ctrlKey) && !event.altKey) {
      if (event.key === '+' || event.key === '=' || event.code === 'NumpadAdd') {
        event.preventDefault();
        this.increaseEditorFontSize();
      } else if (event.key === '-' || event.key === '_' || event.code === 'NumpadSubtract') {
        event.preventDefault();
        this.decreaseEditorFontSize();
      } else if (!event.shiftKey && (event.key === '0' || event.code === 'Numpad0')) {
        event.preventDefault();
        this.resetEditorFontSize();
      }
    }
  }

  increaseEditorFontSize(step = 1): number {
    const next = Math.max(9, Math.min(28, this.editorFontSize() + Math.abs(step)));
    this.applyEditorFontSize(next);
    this.lastRunMessage.set(`Font size: ${next}px`);
    return next;
  }

  decreaseEditorFontSize(step = 1): number {
    const next = Math.max(9, Math.min(28, this.editorFontSize() - Math.abs(step)));
    this.applyEditorFontSize(next);
    this.lastRunMessage.set(`Font size: ${next}px`);
    return next;
  }

  resetEditorFontSize(): number {
    this.applyEditorFontSize(13);
    this.lastRunMessage.set('Font size: 13px (reset)');
    return 13;
  }

  private applyEditorFontSize(sizePx: number): void {
    this.editorFontSize.set(sizePx);
    if (typeof document !== 'undefined') {
      document.documentElement.style.setProperty('--dc-font-size-code', `${sizePx}px`);
    }
  }

  openCommandPalette(): void {
    this.commandPaletteOpen.set(true);
    void this.refreshPaletteWorkspaceFiles('', 200);
  }

  closeCommandPalette(): void {
    this.commandPaletteOpen.set(false);
    if (this.paletteSearchTimer !== null) {
      clearTimeout(this.paletteSearchTimer);
      this.paletteSearchTimer = null;
    }
  }

  onCommandPaletteQueryChange(query: string): void {
    if (!this.commandPaletteOpen()) {
      return;
    }
    if (this.paletteSearchTimer !== null) {
      clearTimeout(this.paletteSearchTimer);
      this.paletteSearchTimer = null;
    }
    const trimmed = query.trim();
    if (!trimmed) {
      void this.refreshPaletteWorkspaceFiles('', 200);
      return;
    }
    this.paletteSearchTimer = setTimeout(() => {
      this.paletteSearchTimer = null;
      void this.refreshPaletteWorkspaceFiles(trimmed, 80);
    }, 30);
  }

  async refreshPaletteWorkspaceFiles(query: string, limit = 80): Promise<void> {
    const projects = this.explorerService.openProjects();
    const targets: readonly { readonly name: string; readonly rootPath: string }[] =
      projects.length > 0
        ? projects.filter((p) => p.rootPath.trim().length > 0)
        : this.activeProjectRoot()
          ? [{ name: this.activeProjectName(), rootPath: this.activeProjectRoot() }]
          : [];
    if (targets.length === 0) {
      this.paletteWorkspaceFiles.set([]);
      return;
    }
    const seq = ++this.paletteFileQuerySeq;
    const multiRoot = targets.length > 1;
    const settled = await Promise.allSettled(
      targets.map(async (proj) => {
        const list = await this.searchService.listFiles(query, limit, proj.rootPath);
        if (!multiRoot) {
          return list;
        }
        return list.map((entry) => ({
          ...entry,
          relPath: `${proj.name}/${entry.relPath}`,
        }));
      }),
    );
    if (seq !== this.paletteFileQuerySeq) {
      return;
    }
    const merged: WorkspaceFileEntry[] = [];
    const seen = new Set<string>();
    for (const res of settled) {
      if (res.status !== 'fulfilled') {
        continue;
      }
      for (const entry of res.value) {
        const key = entry.filePath.replace(/\\/g, '/');
        if (seen.has(key)) {
          continue;
        }
        seen.add(key);
        merged.push(entry);
      }
    }
    merged.sort(
      (a, b) =>
        b.score - a.score ||
        a.relPath.length - b.relPath.length ||
        a.relPath.localeCompare(b.relPath),
    );
    this.paletteWorkspaceFiles.set(merged.slice(0, Math.max(limit, 80)));
  }

  onSymbolSelected(symbol: StructureSymbol): void {
    void this.editorRef()?.goToPosition(symbol.startLine, 1);
    this.lastRunMessage.set(`Navigated to ${symbol.name} (line ${symbol.startLine})`);
  }

  onSearchHitOpened(hit: WorkspaceSearchHit): void {
    void this.openFileInEditor(hit.filePath, hit.lineNumber, hit.column);
    this.lastRunMessage.set(`Opened ${hit.relPath}:${hit.lineNumber}`);
  }

  onFindInFilesPinToggled(pinned: boolean): void {
    if (pinned) {
      this.ensureBottomTool('find');
      this.toastService.show('Pinned search results in Find tool window', { severity: 'info' });
    } else {
      this.toastService.show('Unpinned Find tool window', { severity: 'info' });
    }
  }

  onBookmarkSelected(bookmark: BookmarkEntry): void {
    void this.openFileInEditor(bookmark.filePath, bookmark.line, 1);
    this.lastRunMessage.set(`Bookmark ${basenameOf(bookmark.filePath)}:${bookmark.line}`);
  }

  onDockerExecShell(req: DockerExecShellRequest): void {
    this.ensureBottomTool('terminal');
    const launch = () => {
      const shell = this.shellRef();
      if (shell) {
        void shell.openCommandTab(
          `Docker: ${req.containerName}`,
          'docker',
          req.commandArgs,
          this.activeProjectRoot(),
        );
      }
    };
    if (this.shellRef()) {
      launch();
    } else {
      setTimeout(launch, 80);
    }
    this.lastRunMessage.set(`Container shell: docker ${req.commandArgs.join(' ')}`);
    this.toastService.show(`Container shell: ${req.containerName}`, { severity: 'info' });
  }

  onDockerComposeFileOpen(ev: DockerComposeOpenFileEvent): void {
    void this.openFileInEditor(ev.filePath, ev.lineNumber, 1);
  }

  onPackageScriptRun(req: ScriptRunRequest): void {
    const cwd = req.manifestPath ? this.parentDirectoryOf(req.manifestPath) : undefined;
    if (req.debug) {
      this.ensureBottomTool('debug');
      void this.debugService.debugNpmScript(
        req.scriptName,
        cwd || this.activeProjectRoot(),
        req.packageManager,
      );
      this.lastRunMessage.set(`Debugging script: ${req.scriptName}`);
      return;
    }
    this.executeCommandInTerminal(req.resolvedCommand, cwd || this.activeProjectRoot(), {
      announce: `Running ${req.resolvedCommand}`,
    });
  }

  onPackageInstallRequested(req: PackageInstallRequest): void {
    const cwd = req.cwd || this.activeProjectRoot();
    this.executeCommandInTerminal(req.command, cwd);
    this.toastService.show(`Installing dependencies (${req.packageManager})`, {
      detail: req.command,
      severity: 'info',
      durationMs: 2500,
    });
  }

  onRunConfigRequested(config: RunConfiguration): void {
    const root = this.activeProjectRoot();
    const resolveCwd = (cfgCwd: string): string => {
      if (!cfgCwd || cfgCwd === '.') {
        return root;
      }
      return resolvePath(root, cfgCwd);
    };
    if (config.kind === 'compound' && config.compoundIds.length > 0) {
      const all = this.packagesService.runConfigurations();
      const parts = config.compoundIds
        .map((id) => all.find((item) => item.id === id))
        .filter((item): item is RunConfiguration => item !== undefined);
      if (parts.length > 0) {
        for (const sub of parts) {
          this.onRunConfigRequested(sub);
        }
        return;
      }
    }
    const baseCmd =
      config.kind === 'npmScript' && config.packageManager
        ? config.packageManager === 'npm'
          ? `npm run ${config.command}`
          : `${config.packageManager} ${config.command}`
        : config.command;
    const fullCommand = [baseCmd, ...config.args].filter((part) => part.length > 0).join(' ');
    if (!fullCommand.trim()) {
      return;
    }
    this.executeCommandInTerminal(fullCommand, resolveCwd(config.cwd), {
      announce: `Running ${config.name}`,
    });
  }

  onNpmManifestOpen(req: ManifestOpenRequest): void {
    void this.openFileInEditor(req.manifestPath, req.lineNumber ?? 1, 1);
  }

  onDiagnosticSelected(diag: LspDiagnostic): void {
    const filePath = fileUriToPath(diag.uri);
    void this.openFileInEditor(filePath, diag.range.start.line, diag.range.start.column);
    this.toastService.show(`${diag.severity.toUpperCase()}: ${diag.message}`, {
      detail: `${basenameOf(filePath)}:${diag.range.start.line}:${diag.range.start.column}`,
      severity: diag.severity === 'error' ? 'error' : 'warning',
    });
  }

  onFilesGenerated(files: readonly GeneratedFile[]): void {
    this.generatorOpen.set(false);
    void this.explorerService.reloadAll();
    this.toastService.show(`Generated ${files.length} framework file(s)`, { severity: 'success' });
  }

  onAiLaunchCli(req: CliAgentLaunchRequest): void {
    this.ensureBottomTool('terminal');
    setTimeout(() => {
      void this.shellRef()?.launchProfileById(req.profile.id, this.activeProjectRoot());
    }, 50);
    this.lastRunMessage.set(`AI CLI launched: ${req.profile.label} (${req.program})`);
  }

  private async resolveActiveBufferTextOnDemand(): Promise<string> {
    const cached = this.activeBufferText();
    if (cached) {
      return cached;
    }
    const editor = this.editorRef();
    if (!editor || typeof editor.getActiveBufferText !== 'function') {
      return '';
    }
    try {
      return await editor.getActiveBufferText();
    } catch {
      return '';
    }
  }

  onAiApplyDiff(req: AiCodeApplyRequest): void {
    const cached = this.activeBufferText();
    const openDiff = (leftContent: string): void => {
      this.openCustomDiff({
        leftLabel: `${this.activeFileDisplayName()} (Current)`,
        rightLabel: `${this.activeFileDisplayName()} (AI Proposal)`,
        leftContent,
        rightContent: req.code,
      });
      this.toastService.show(`Reviewing AI diff (${req.language})`, { severity: 'info' });
    };
    if (!cached && this.backend.isDesktop) {
      void this.resolveActiveBufferTextOnDemand().then(openDiff);
      return;
    }
    openDiff(cached);
  }

  onAiInsertCodeAtCaret(code: string): void {
    void this.editorRef()
      ?.insertTextAtCaret(code)
      .then((applied) => {
        if (applied) {
          void this.editorRef()
            ?.getActiveBufferText()
            .then((text) => this.activeBufferText.set(text));
          this.toastService.show('Inserted AI code at caret', { severity: 'success' });
        }
      });
  }

  onInlineAiAccepted(ev: InlineAiAcceptEvent): void {
    this.inlineAiOpen.set(false);
    const editor = this.editorRef();
    const applyPromise = editor?.applyInlineReplacement
      ? editor.applyInlineReplacement(ev.originalCode, ev.acceptedCode)
      : editor?.insertTextAtCaret(ev.acceptedCode);
    void applyPromise?.then((applied) => {
      if (applied) {
        void editor?.getActiveBufferText().then((text) => this.activeBufferText.set(text));
      }
    });
    this.lastRunMessage.set(`Applied AI change to ${ev.filePath}`);
    this.toastService.show(`Applied AI change to ${ev.filePath}`, { severity: 'success' });
  }

  onExplorerFileOpened(node: ProjectTreeNode): void {
    if (isUnsupportedBinaryPath(node.path)) {
      this.notifyUnsupportedBinaryFile(node.path);
      return;
    }
    this.lastRunMessage.set(`Opened ${node.relativePath || node.name}`);
    void this.openFileInEditor(node.path, 1, 1);
  }

  onExplorerAction(event: ProjectExplorerActionEvent): void {
    switch (event.kind) {
      case 'openInFinder':
        void this.backend.revealInOsFileManager(event.node.path);
        this.toastService.show(`Revealed ${event.node.name}`, {
          detail: event.node.path,
          severity: 'info',
        });
        break;
      case 'openInAssociatedApp':
        void this.openPathInAssociatedApp(event.node.path, event.node.name);
        break;
      case 'openPathPopup':
        this.openCopyPathModal(event.node.path);
        break;
      case 'openInTerminal': {
        const targetDir = event.node.isDir
          ? event.node.path
          : this.parentDirectoryOf(event.node.path) || this.activeProjectRoot();
        this.openTerminalInDirectory(targetDir);
        this.lastRunMessage.set(`Built-in Terminal opened at ${targetDir}`);
        break;
      }
      case 'openInExternalTerminal': {
        const targetDir = event.node.isDir
          ? event.node.path
          : this.parentDirectoryOf(event.node.path) || this.activeProjectRoot();
        void this.openInExternalTerminal(targetDir);
        break;
      }
      case 'openInRightSplit':
        if (!event.node.isDir) {
          void this.openFileInRightSplit(event.node.path, event.node.name);
        }
        break;
      case 'openInNewWindow':
        if (!event.node.isDir) {
          void this.openPathInNewWindow(event.node.path, event.node.name);
        }
        break;
      case 'openInBrowser':
        if (!event.node.isDir) {
          void this.openFileInBrowser(event.node.path, event.node.name);
        }
        break;
      case 'copyPath':
        if (typeof navigator !== 'undefined' && navigator.clipboard) {
          void navigator.clipboard.writeText(event.payload ?? event.node.path);
        }
        this.toastService.show('Copied path to clipboard', {
          detail: event.payload ?? event.node.path,
          severity: 'success',
        });
        break;
      case 'findInFiles': {
        const targetDir = event.node.isDir
          ? event.node.path
          : this.parentDirectoryOf(event.node.path) || this.activeProjectRoot();
        this.searchService.scopeKind.set('directory');
        this.searchService.scopeDirectory.set(targetDir);
        this.ensureBottomTool('find');
        this.searchService.requestQueryFocus();
        break;
      }
      case 'gitHistory':
        this.openGitFileHistoryTab(event.node.path);
        break;
      case 'gitCompareWithHead':
        void this.compareFileWithHead(event.node.path);
        break;
      case 'gitAddToGitignore':
        void this.requestAddToIgnoreFile(event.node.path, event.node.name, 'gitIgnore', {
          projectId: event.projectId,
          isDir: event.node.isDir,
        });
        break;
      case 'localHistoryShow':
        this.openLocalHistoryDialog({
          mode: event.node.isDir ? 'project' : 'file',
          path: event.node.path,
        });
        break;
      case 'localHistoryProject':
        this.openLocalHistoryDialog({
          mode: 'project',
          path: this.activeProjectRoot(),
        });
        break;
      case 'localHistoryRecentChanges':
        this.openLocalHistoryDialog({
          mode: 'recentChanges',
          path: this.activeProjectRoot(),
        });
        break;
      case 'localHistoryPutLabel':
        this.openHistoryLabelModal(event.node.path);
        break;
      case 'compareWith':
        void this.compareNodeWithActiveFile(event.node);
        break;
      case 'runFile': {
        const resolved = buildRunFileCommand(event.node.path);
        if ('error' in resolved) {
          this.toastService.show(resolved.error, {
            detail: event.node.path,
            severity: 'warning',
          });
          break;
        }
        const cwd = this.parentDirectoryOf(event.node.path) || this.activeProjectRoot();
        this.executeCommandInTerminal(resolved.command, cwd);
        break;
      }
      case 'showNpmScripts':
        this.showNpmScriptsInLeftSplit(event.node.path);
        break;
      case 'runHtmlServer':
        void this.runHtmlFileInStaticServer(event.node.path, event.node.name);
        break;
      case 'closeProject':
        void this.closeActiveProject(event.projectId, event.node.name);
        break;
      case 'closeOtherProjects':
        void this.closeOtherProjects(event.projectId, event.node.name);
        break;
      case 'closeAllProjects':
        void this.closeAllProjects();
        break;
    }
  }

  async openPathInAssociatedApp(path: string, displayName: string): Promise<void> {
    if (!this.backend.isDesktop) {
      this.toastService.show(
        `Open in Associated Application requires desktop app (${displayName})`,
        { detail: path, severity: 'info' },
      );
      return;
    }
    try {
      await this.backend.openInAssociatedApp(path);
      this.lastRunMessage.set(`Opened ${displayName} in associated application`);
      this.toastService.show(`Opened ${displayName} in associated application`, {
        detail: path,
        severity: 'info',
      });
    } catch (err: unknown) {
      const detail = err instanceof Error ? err.message : String(err);
      this.toastService.show(`Failed to open ${displayName}`, {
        detail,
        severity: 'error',
      });
    }
  }

  async openFileInRightSplit(filePath: string, displayName: string): Promise<void> {
    if (isUnsupportedBinaryPath(filePath)) {
      this.notifyUnsupportedBinaryFile(filePath);
      return;
    }
    const editor = this.editorRef();
    if (!editor) {
      return;
    }
    try {
      await editor.openFileInRightSplit(filePath);
      this.activeEditorWorkspacePanel.set(null);
      this.lastRunMessage.set(`Opened ${displayName} in right split`);
    } catch (err: unknown) {
      if (isUnsupportedBinaryError(err)) {
        this.notifyUnsupportedBinaryFile(filePath, extractBinaryErrorMessage(err));
        return;
      }
      this.toastService.show(`Failed to open ${displayName} in right split`, {
        detail: extractBinaryErrorMessage(err),
        severity: 'error',
      });
    }
  }

  async openPathInNewWindow(filePath: string, title: string): Promise<void> {
    if (isUnsupportedBinaryPath(filePath)) {
      this.notifyUnsupportedBinaryFile(filePath);
      return;
    }
    if (this.backend.isDesktop) {
      try {
        await this.backend.openFileInNewWindow(filePath, title);
        this.toastService.show(`Opened ${title} in new window`, {
          detail: filePath,
          severity: 'success',
        });
      } catch (err: unknown) {
        this.toastService.show('Failed to open new window', {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
      }
    } else {
      await this.openFileInRightSplit(filePath, title);
      this.toastService.show(`Opened ${title} in side-by-side split pane`, {
        detail: filePath,
        severity: 'info',
      });
    }
  }

  buildRemoteFileWebUrl(filePath: string): string | null {
    const remote = this.activeGitRemoteUrl()?.trim();
    if (!remote || !/^https?:\/\//i.test(remote)) {
      return null;
    }
    const rel = this.toRelativeRepoPath(filePath);
    if (!rel) {
      return null;
    }
    const rawBranch = this.gitBranchLabel().trim();
    const branch = rawBranch && rawBranch !== 'no-git' && rawBranch !== 'HEAD' ? rawBranch : 'main';
    const cleanRemote = remote.replace(/\/+$/, '');
    const encodedRel = rel
      .split('/')
      .map((seg) => encodeURIComponent(seg))
      .join('/');
    if (cleanRemote.toLowerCase().includes('gitlab')) {
      return `${cleanRemote}/-/blob/${encodeURIComponent(branch)}/${encodedRel}`;
    }
    if (cleanRemote.toLowerCase().includes('bitbucket')) {
      return `${cleanRemote}/src/${encodeURIComponent(branch)}/${encodedRel}`;
    }
    return `${cleanRemote}/blob/${encodeURIComponent(branch)}/${encodedRel}`;
  }

  async openFileInBrowser(filePath: string, displayName: string): Promise<void> {
    const trimmed = filePath.trim();
    if (!trimmed) {
      return;
    }
    if (/^https?:\/\//i.test(trimmed)) {
      await this.openExternalUrl(trimmed);
      return;
    }
    if (/\.html?$/i.test(trimmed)) {
      await this.runHtmlFileInStaticServer(trimmed, displayName || basenameOf(trimmed));
      return;
    }
    const remoteUrl = this.buildRemoteFileWebUrl(trimmed);
    if (remoteUrl) {
      await this.openExternalUrl(remoteUrl);
      this.toastService.show(`Opened ${displayName} in browser`, {
        detail: remoteUrl,
        severity: 'info',
      });
      return;
    }
    await this.runHtmlFileInStaticServer(trimmed, displayName || basenameOf(trimmed));
  }

  showNpmScriptsInLeftSplit(manifestPath?: string): void {
    const dock = this.layoutService.leftDock();
    if (dock.primaryToolId === 'npm') {
      this.layoutService.activateSideTool('left', 'npm');
    } else if (dock.secondaryToolId !== 'npm') {
      this.layoutService.setSideSecondaryTool('left', 'npm');
    } else if (!dock.open) {
      this.layoutService.activateSideTool('left', 'npm');
    }
    const targetDir = manifestPath
      ? this.parentDirectoryOf(manifestPath)
      : this.activeProjectRoot();
    void this.packagesService.refresh(targetDir || this.activeProjectRoot());
    this.lastRunMessage.set('Showing npm scripts panel');
  }

  async runHtmlFileInStaticServer(filePath: string, fileName: string): Promise<void> {
    const rootDir = this.parentDirectoryOf(filePath) || this.activeProjectRoot();
    try {
      const server = await this.backend.startStaticWebServer(rootDir, fileName);
      this.servicesStore.pushNotification({
        title: `HTML Server Ready (:${server.port})`,
        message: `Serving ${rootDir} at ${server.url}`,
        severity: 'success',
        source: 'Web Server',
        actionLabel: 'Open Browser',
        actionCommandId: server.url,
      });
      this.lastRunMessage.set(`Serving ${fileName} at ${server.url}`);
      this.toastService.show(`Serving ${fileName}`, {
        detail: server.url,
        severity: 'success',
      });
      await this.openExternalUrl(server.url);
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      this.lastRunMessage.set(`Failed to start web server for ${fileName}: ${detail}`);
      this.toastService.show(`Failed to start web server`, {
        detail,
        severity: 'error',
      });
    }
  }

  private parentDirectoryOf(path: string): string {
    const normalized = path.replace(/\\/g, '/');
    const idx = normalized.lastIndexOf('/');
    return idx > 0 ? normalized.slice(0, idx) : normalized;
  }

  private async compareNodeWithActiveFile(node: ProjectTreeNode): Promise<void> {
    let leftText: string | null = null;
    if (this.backend.isDesktop) {
      try {
        leftText = await this.backend.readTextFile(node.path);
      } catch (err) {
        this.toastService.show(`Could not read ${node.name} for comparison`, {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
        return;
      }
    } else {
      const editor = this.editorRef();
      if (editor) {
        const openBuffers = await editor.getOpenBuffersSnapshot();
        const matchBuf = openBuffers.find((b) => b.path === node.path || b.title === node.name);
        if (matchBuf) {
          leftText = await editor.getBufferText(matchBuf.id);
        }
      }
      if (leftText === null) {
        const initMatch = this.files().find((f) => f.path === node.path || f.name === node.name);
        leftText = initMatch
          ? initMatch.lines.map((l) => l.text).join('\n')
          : `// ${node.path}\n// Open this file or run in desktop mode to compare disk contents.\n`;
      }
    }
    const rightContent =
      this.activeBufferText() ||
      (this.backend.isDesktop ? await this.resolveActiveBufferTextOnDemand() : '');
    this.openCustomDiff({
      leftLabel: node.name,
      rightLabel: this.activeFileDisplayName(),
      leftContent: leftText,
      rightContent,
      leftPath: node.path,
      rightPath: this.activeFileDisplayPath(),
    });
  }

  onActiveImageMetricsChange(metrics: EditorImageMetrics | null): void {
    this.activeImageMetrics.set(metrics);
  }

  onActiveEditorBufferChange(buffer: BufferSummary | null): void {
    this.activeEditorBuffer.set(buffer);
    if (!buffer || !isRasterImagePath(buffer.path ?? buffer.title)) {
      this.activeImageMetrics.set(null);
    }
    if (buffer) {
      const path = buffer.path ?? buffer.title;
      const caretLine = this.activeEditorFrame()?.caret?.line ?? 1;
      const caretCol = this.activeEditorFrame()?.caret?.column ?? 1;
      this.searchService.recordLocation({
        filePath: path,
        relPath: path,
        line: caretLine,
        column: caretCol,
        label: buffer.title,
      });
      if (isRasterImagePath(path)) {
        this.activeBufferText.set('');
        this.recordEditorRecentLocation(buffer, null, false, {
          line: 1,
          column: 1,
          fullText: '',
        });
        return;
      }
      if (buffer.largeFileProfile?.disableFullTextSync || this.backend.isDesktop) {
        this.pendingActiveBufferTextFetch = null;
        this.activeBufferText.set('');
        this.recordEditorRecentLocation(buffer, this.activeEditorFrame(), buffer.dirty, {
          line: caretLine,
          column: caretCol,
          fullText: '',
        });
      } else {
        const editor = this.editorRef();
        if (editor) {
          const promise = editor.getActiveBufferText();
          this.pendingActiveBufferTextFetch = { bufferId: buffer.id, promise };
          void promise.then((text) => {
            if (this.pendingActiveBufferTextFetch?.promise === promise) {
              this.pendingActiveBufferTextFetch = null;
            }
            if (this.activeEditorBuffer()?.id !== buffer.id) {
              return;
            }
            this.activeBufferText.set(text);
            this.recordEditorRecentLocation(buffer, this.activeEditorFrame(), buffer.dirty, {
              line: caretLine,
              column: caretCol,
              fullText: text,
            });
          });
        }
      }
      if (
        buffer.path &&
        !isRasterImagePath(buffer.path) &&
        !isUnsupportedBinaryPath(buffer.path) &&
        !buffer.largeFileProfile?.disableLspSync
      ) {
        this.lspService.setActiveFileUri(pathToFileUri(buffer.path));
        void this.lspService.pullDiagnostics(buffer.path);
        void this.refreshLspOutlineSymbols(buffer.path);
      } else {
        this.lspOutlineSymbols.set([]);
      }
    }
  }

  onActiveEditorFrameChange(frame: ViewportFrame | null): void {
    this.activeEditorFrame.set(frame);
    const buffer = this.activeEditorBuffer();
    if (!frame || !buffer) {
      return;
    }
    const filePath = buffer.path ?? buffer.title;
    const prev = this.lastRecordedLocation;
    const lineDelta =
      prev && prev.filePath === filePath ? Math.abs(prev.line - frame.caret.line) : 99;
    const becameChanged = frame.dirty && (!prev || prev.filePath !== filePath || !prev.changed);
    if (!prev || prev.filePath !== filePath || lineDelta >= 3 || becameChanged) {
      this.recordEditorRecentLocation(buffer, frame, frame.dirty);
    }
  }

  private async refreshLspOutlineSymbols(filePath: string): Promise<void> {
    if (!filePath || !this.lspService.isDesktopLive()) {
      this.lspOutlineSymbols.set([]);
      return;
    }
    const seq = ++this.lspOutlineSeq;
    const symbols = await this.lspService.requestDocumentSymbols(filePath);
    if (seq !== this.lspOutlineSeq || !sameFsPath(this.activeEditorBuffer()?.path, filePath)) {
      return;
    }
    this.lspOutlineSymbols.set(symbols.map(mapLspDocSymbolToStructure));
  }

  onEditorDocumentLinkActivated(link: EditorDocumentLink): void {
    const target = link.target?.trim();
    if (!target) {
      return;
    }
    if (/^https?:\/\//i.test(target)) {
      void this.openExternalUrl(target);
      return;
    }
    const parsed = parseFileLinkTarget(target);
    if (!parsed.path) {
      return;
    }
    void this.openFileInEditor(parsed.path, parsed.line, parsed.column);
  }

  readonly dismissedLspOfferIds = signal<ReadonlySet<string>>(new Set());

  readonly lspInstallOfferForActiveFile = computed(() => {
    const srv = this.lspService.missingActiveFileInstallableServer();
    if (!srv) {
      return null;
    }
    return this.dismissedLspOfferIds().has(srv.id) ? null : srv;
  });

  dismissLspInstallOffer(serverId: string): void {
    this.dismissedLspOfferIds.update((prev) => {
      const next = new Set(prev);
      next.add(serverId);
      return next;
    });
  }

  openLspPopoverForInstall(): void {
    this.mcpStatusPopoverOpen.set(false);
    this.lspStatusPopoverOpen.set(true);
    void this.lspService.refreshRegistry(this.activeFileDisplayPath());
  }

  async enableSuggestedLanguagePack(packId: string): Promise<void> {
    await this.lspService.setLanguagePackEnabled(packId, true);
    await this.lspService.checkLanguagePackSuggestion(this.activeFileDisplayPath());
  }

  openLanguagePackSettings(): void {
    this.openSettings('languages-frameworks');
  }

  onLspStatusPillClick(): void {
    this.mcpStatusPopoverOpen.set(false);
    const nextOpen = !this.lspStatusPopoverOpen();
    this.lspStatusPopoverOpen.set(nextOpen);
    if (nextOpen) {
      void this.lspService.refresh();
      void this.lspService.refreshRegistry(this.activeFileDisplayPath());
      const wsRoot = this.lspService.workspaceRoot();
      if (wsRoot) {
        void this.lspService.detectPythonEnvironment(
          wsRoot,
          this.settingsStore.committed().pythonLanguage.interpreterPath || null,
        );
        void this.lspService.detectJavaEnvironment(wsRoot);
      }
    }
  }

  onMcpStatusPillClick(): void {
    this.lspStatusPopoverOpen.set(false);
    const nextOpen = !this.mcpStatusPopoverOpen();
    this.mcpStatusPopoverOpen.set(nextOpen);
    if (nextOpen) {
      void this.aiAssistantService.refreshIdeMcpState();
    }
  }

  onLspPopoverShowLogs(kind: LspServerKind): void {
    this.lspStatusPopoverOpen.set(false);
    this.ensureBottomTool('problems');
    void this.lspService.loadServerLogs(kind);
  }

  onLspPopoverTrustFolder(): void {
    this.lspStatusPopoverOpen.set(false);
    const root = this.lspService.workspaceRoot() ?? this.securityService.currentWorkspacePath();
    if (root) {
      this.securityService.trustFolder(root);
    }
    void this.lspService.refresh();
  }

  onLspPopoverOpenSettings(page: SettingsPageId): void {
    this.lspStatusPopoverOpen.set(false);
    this.openSettings(page);
  }

  async onEditorWorkspaceEdit(payload: EditorWorkspaceEditPayload): Promise<void> {
    const changes: Record<
      string,
      {
        range: {
          start: { line: number; column: number };
          end: { line: number; column: number };
        };
        newText: string;
      }[]
    > = {};
    for (const [filePath, edits] of Object.entries(payload.changes)) {
      const uri = filePath.startsWith('file://') ? filePath : pathToFileUri(filePath);
      changes[uri] = edits.map((e) => ({
        range: {
          start: { line: e.start.line, column: e.start.column },
          end: { line: e.end.line, column: e.end.column },
        },
        newText: e.newText,
      }));
    }
    const wsEdit: LspWorkspaceEdit = {
      changes,
      resourceOperations: payload.resourceOperations,
      orderedOperations: payload.orderedOperations as LspWorkspaceEdit['orderedOperations'],
    };
    if ((payload.resourceOperations?.length ?? 0) > 0) {
      await this.lspService.requestWorkspaceEditWithPreview(
        wsEdit,
        payload.label ?? 'Apply Workspace Edit',
      );
      return;
    }
    const touched = await this.lspService.applyWorkspaceEdit(wsEdit);
    if (touched.length > 0) {
      if (this.backend.isDesktop) {
        await this.editorRef()?.syncFromBackendState();
      } else {
        await this.syncOpenFilesWithDisk(touched);
      }
      this.toastService.show(`Applied workspace edit to ${touched.length} file(s)`, {
        severity: 'success',
      });
    }
  }

  onInlineCompletionPillClick(): void {
    const next = !this.inlineCompletionPopoverOpen();
    this.inlineCompletionPopoverOpen.set(next);
    if (next) {
      this.lspStatusPopoverOpen.set(false);
      this.mcpStatusPopoverOpen.set(false);
      const cc = this.settingsStore.committed().codeCompletion;
      const lt = this.settingsStore.committed().languagesAndTools;
      const mode =
        cc.inlineCompletionMode === 'off' || !lt.aiInlineCompletionEnabled
          ? 'disabled'
          : cc.inlineCompletionMode === 'cloud'
            ? 'cloudFim'
            : 'localFim';
      void this.aiAssistantService.refreshInlineCompletionStatus(
        mode,
        cc.cloudCompletionConsent,
        cc.localFimBaseUrl,
        cc.localFimModel || null,
      );
    }
  }

  setInlineCompletionModeFromStatusBar(mode: 'local' | 'cloud' | 'off'): void {
    const cc = this.settingsStore.committed().codeCompletion;
    if (mode === 'cloud' && !cc.cloudCompletionConsent) {
      // Never silently enable Cloud Completion without explicit opt-in consent.
      this.toastService.show('Explicit opt-in required for Cloud Completion', {
        detail: 'Confirm the privacy notice in the Inline Completion popover to enable Cloud FIM.',
        severity: 'warning',
      });
      return;
    }
    this.settingsStore.patchCodeCompletion({
      inlineCompletionMode: mode === 'local' ? 'localMultiLine' : mode,
    });
    if (
      mode !== 'off' &&
      !this.settingsStore.committed().languagesAndTools.aiInlineCompletionEnabled
    ) {
      this.settingsStore.patchLanguagesAndTools({ aiInlineCompletionEnabled: true });
    }
    if (!this.settingsStore.editing()) {
      this.settingsStore.apply();
    }
    this.lastRunMessage.set(`Inline completion mode: ${mode}`);
  }

  acceptCloudCompletionOptIn(): void {
    this.settingsStore.patchCodeCompletion({
      cloudCompletionConsent: true,
      cloudOnboardingDismissed: true,
      inlineCompletionMode: 'cloud',
    });
    if (!this.settingsStore.committed().languagesAndTools.aiInlineCompletionEnabled) {
      this.settingsStore.patchLanguagesAndTools({ aiInlineCompletionEnabled: true });
    }
    if (!this.settingsStore.editing()) {
      this.settingsStore.apply();
    }
    this.toastService.show('Cloud Inline Completion enabled', {
      detail:
        'Code context around the caret will be sent to your configured cloud provider (.dcaiignore respected).',
      severity: 'info',
    });
  }

  dismissCloudCompletionOnboarding(): void {
    this.settingsStore.patchCodeCompletion({ cloudOnboardingDismissed: true });
    if (!this.settingsStore.editing()) {
      this.settingsStore.apply();
    }
  }

  async openInlineAiPrompt(explicitOriginalCode?: string): Promise<void> {
    const editor = this.editorRef();
    if (editor && !this.showWelcomeScreen() && this.activeEditorWorkspacePanel() === null) {
      this.inlineEditHistory = [];
      const anchor = await editor.openInlineEdit();
      if (anchor) {
        return;
      }
    }
    if (explicitOriginalCode !== undefined && explicitOriginalCode.trim().length > 0) {
      this.inlineAiOriginalCode.set(explicitOriginalCode);
    } else {
      const selected = editor ? await editor.getSelectedTextOrCurrentLine() : '';
      if (selected.trim().length > 0) {
        this.inlineAiOriginalCode.set(selected);
      } else {
        const frame = this.activeEditorFrame();
        const caretLine = frame?.lines.find((l) => l.lineNumber === frame.caret.line)?.text ?? '';
        this.inlineAiOriginalCode.set(caretLine || this.activeBufferText().slice(0, 600));
      }
    }
    this.inlineAiOpen.set(true);
  }

  onInlineEditStopRequested(): void {
    if (this.inlineEditAbortController) {
      this.inlineEditAbortController.abort();
      this.inlineEditAbortController = null;
    }
    this.editorRef()?.updateInlineEditStreamState({ streaming: false });
  }

  async onInlineEditStreamRequested(ev: {
    readonly anchor: InlineEditAnchor;
    readonly filePath: string;
    readonly language: LanguageId;
    readonly originalCode: string;
    readonly surroundingPrefix: string;
    readonly surroundingSuffix: string;
    readonly instruction: string;
    readonly isFollowUp: boolean;
    readonly mentions: readonly InlineEditMentionChip[];
  }): Promise<void> {
    const editor = this.editorRef();
    if (!editor) {
      return;
    }
    if (this.inlineEditAbortController) {
      this.inlineEditAbortController.abort();
    }
    const controller = new AbortController();
    this.inlineEditAbortController = controller;

    if (!ev.isFollowUp) {
      this.inlineEditHistory = [];
    }
    const extraContext =
      ev.mentions.length > 0
        ? {
            items: ev.mentions.map((m) => ({
              id: m.id,
              kind: 'openFile' as const,
              label: m.label,
              path: m.path ?? null,
              content: m.content,
              byteLen: m.content.length,
              included: true,
              pinned: true,
              tokenEstimate: m.tokenEstimate,
            })),
            totalTokens: ev.mentions.reduce((sum, m) => sum + m.tokenEstimate, 0),
            totalBytes: ev.mentions.reduce((sum, m) => sum + m.content.length, 0),
          }
        : null;
    let latestProposed = '';

    try {
      const proposal = await this.aiAssistantService.streamInlineEdit(
        {
          filePath: ev.filePath,
          language: ev.language,
          originalCode: ev.originalCode,
          prompt: ev.instruction,
          scopeMode: ev.anchor.mode,
          enclosingNodeKind: ev.anchor.nodeKind ?? null,
          surroundingPrefix: ev.surroundingPrefix,
          surroundingSuffix: ev.surroundingSuffix,
          extraContext,
          conversationHistory: this.inlineEditHistory,
          workspaceRoot: this.activeProjectRoot() || null,
        },
        (streamEv) => {
          if (controller.signal.aborted) {
            return;
          }
          latestProposed = streamEv.fullText;
          editor.updateInlineEditStreamState({
            proposedCode: streamEv.fullText,
            streaming: !streamEv.done,
            activeRulesCount: streamEv.activeRulesCount,
            modelLabel: `${streamEv.providerLabel} / ${streamEv.model}`,
          });
        },
        controller.signal,
      );
      if (controller.signal.aborted) {
        return;
      }
      const finalCode = proposal.proposedCode || latestProposed;
      this.inlineEditHistory = [
        ...this.inlineEditHistory,
        { instruction: ev.instruction, proposedCode: finalCode },
      ];
      editor.updateInlineEditStreamState({
        proposedCode: finalCode,
        streaming: false,
        error: null,
        modelLabel: `${proposal.providerLabel} / ${proposal.model}`,
      });
    } catch (err) {
      if (controller.signal.aborted) {
        editor.updateInlineEditStreamState({ streaming: false });
        return;
      }
      editor.updateInlineEditStreamState({
        streaming: false,
        error: err instanceof Error ? err.message : 'Inline edit failed.',
      });
    } finally {
      if (this.inlineEditAbortController === controller) {
        this.inlineEditAbortController = null;
      }
    }
  }

  async onInlineEditMentionQueryChanged(rawQuery: string): Promise<void> {
    const trimmed = rawQuery.trim();
    let kind: MentionKind = 'file';
    let query = trimmed;
    const colonIdx = trimmed.indexOf(':');
    if (colonIdx > 0) {
      const prefix = trimmed.slice(0, colonIdx).toLowerCase();
      if (
        prefix === 'file' ||
        prefix === 'symbol' ||
        prefix === 'folder' ||
        prefix === 'problems' ||
        prefix === 'commit' ||
        prefix === 'terminal'
      ) {
        kind = prefix;
        query = trimmed.slice(colonIdx + 1);
      } else if (prefix === 'git') {
        kind = 'gitDiff';
        query = trimmed.slice(colonIdx + 1);
      }
    }
    const candidates = await this.aiAssistantService.listMentionCandidates(kind, query, 8);
    this.inlineEditMentionOptions.set(
      candidates.map((c) => ({
        kind: c.kind,
        label: c.label,
        target: c.target,
        detail: c.detail ?? null,
      })),
    );
  }

  async onInlineEditMentionRequested(option: InlineEditMentionOption): Promise<void> {
    const editor = this.editorRef();
    if (!editor) {
      return;
    }
    const kind = option.kind as MentionKind;
    const resolved = await this.aiAssistantService.resolveMentionOnly({
      kind,
      target: option.target,
    });
    if (resolved) {
      editor.attachInlineEditMentionChip({
        id: resolved.id,
        kind: option.kind,
        label: resolved.label,
        path: resolved.path ?? null,
        content: resolved.content,
        tokenEstimate: resolved.tokenEstimate ?? Math.ceil(resolved.content.length / 4),
      });
    }
  }

  async onNextEditCrossFileJump(proposal: EditorNextEditProposal): Promise<void> {
    if (!proposal.targetFilePath) {
      return;
    }
    await this.openFileInEditor(proposal.targetFilePath, proposal.startLine, proposal.startColumn);
    const editor = this.editorRef();
    const activeBufId = editor?.activeBufferId();
    if (editor && activeBufId) {
      editor.setNextEditProposal({
        ...proposal,
        targetBufferId: activeBufId,
      });
    }
  }

  onEditorAiCodeAction(req: {
    readonly filePath: string;
    readonly line: number;
    readonly selectedText: string;
    readonly language: LanguageId;
  }): void {
    void this.openInlineAiPrompt(req.selectedText);
    this.lastRunMessage.set(`AI Quick Action at ${req.filePath}:${req.line}`);
  }

  private recordEditorRecentLocation(
    buffer: Pick<BufferSummary, 'title' | 'path'>,
    frame: ViewportFrame | null,
    changed: boolean,
    override?: { readonly line?: number; readonly column?: number; readonly fullText?: string },
  ): void {
    const filePath = (buffer.path ?? buffer.title).replace(/\\/g, '/');
    if (!filePath) {
      return;
    }
    const line = Math.max(1, Math.floor(override?.line ?? frame?.caret?.line ?? 1));
    const column = Math.max(1, Math.floor(override?.column ?? frame?.caret?.column ?? 1));
    const root = this.activeProjectRoot().replace(/\\/g, '/').replace(/\/+$/, '');
    const prefix = root ? `${root}/` : '';
    const relPath =
      prefix && filePath.startsWith(prefix) ? filePath.slice(prefix.length) : filePath;

    const snippetLines: {
      readonly lineNumber: number;
      readonly text: string;
      readonly highlighted?: boolean;
    }[] = [];

    if (frame && frame.lines.length > 0) {
      for (const fl of frame.lines) {
        if (fl.lineNumber >= line - 2 && fl.lineNumber <= line + 2) {
          snippetLines.push({
            lineNumber: fl.lineNumber,
            text: fl.text,
            highlighted: fl.lineNumber === line,
          });
        }
      }
    }
    if (snippetLines.length === 0 && override?.fullText) {
      const allLines = override.fullText.split(/\r?\n/);
      const start = Math.max(1, line - 2);
      const end = Math.min(allLines.length, line + 2);
      for (let ln = start; ln <= end; ln++) {
        snippetLines.push({
          lineNumber: ln,
          text: allLines[ln - 1] ?? '',
          highlighted: ln === line,
        });
      }
    }

    this.lastRecordedLocation = { filePath, line, changed };
    this.productivityService.recordLocation({
      filePath,
      relPath,
      line,
      column,
      changed,
      label: buffer.title,
      snippetLines: snippetLines.length > 0 ? snippetLines : undefined,
    });
  }

  readonly terminalAiGenerator: TerminalAiCommandGenerator = (goal, shellId, cwd) =>
    this.backend.suggestTerminalCommand(goal, shellId, cwd);

  readonly terminalErrorFixExplainer: TerminalErrorFixExplainer = async (req) => {
    const res = await this.aiAssistantService.explainAndFixTerminalOutput({
      selectedOutput: req.selectedOutput,
      lastCommand: req.lastCommand ?? null,
      exitCode: req.exitCode ?? null,
      shell: req.shell,
      os: this.isMacPlatform() ? 'macOS' : 'Linux',
      cwd: req.cwd || this.activeProjectRoot() || null,
    });
    return {
      explanation: res.explanation,
      rootCause: res.rootCause,
      suggestedCommand: res.suggestedCommand ?? null,
      risk: res.risk,
      requiresConfirmation: res.requiresConfirmation,
      shell: res.shell || req.shell,
      providerLabel: res.providerLabel,
      model: res.model,
    };
  };

  readonly mergeAiSuggester = async (req: {
    readonly filePath: string;
    readonly baseContent: string;
    readonly leftContent: string;
    readonly rightContent: string;
  }): Promise<{
    readonly resolvedContent: string;
    readonly explanation: string;
    readonly providerLabel: string;
    readonly model: string;
  }> => {
    if (!this.gitBackend.suggestMergeResolutionAi) {
      throw new Error('AI merge conflict resolution backend is unavailable.');
    }
    const res = await this.gitBackend.suggestMergeResolutionAi(
      this.activeProjectRoot() || null,
      req.filePath,
      req.baseContent,
      req.leftContent,
      req.rightContent,
    );
    return {
      resolvedContent: res.resolvedContent,
      explanation: res.explanation,
      providerLabel: res.providerLabel,
      model: res.model,
    };
  };

  onTerminalFileLink(link: ShellFileLinkEvent): void {
    const resolved = resolvePath(link.cwd || this.activeProjectRoot(), link.target);
    void this.openFileInEditor(resolved, link.line ?? 1, link.column ?? 1);
    this.lastRunMessage.set(`Jump to ${link.target}:${link.line ?? 1}`);
  }

  selectFile(fileId: string): void {
    this.activeEditorWorkspacePanel.set(null);
    this.activeFileId.set(fileId);
    this.layoutService.openTabInPane(this.layoutService.activePaneId(), fileId);
    const tab = this.files().find((f) => f.id === fileId);
    if (tab) {
      void this.editorRef()?.openFileAt(tab.path, 1, 1, tab.lines.map((l) => l.text).join('\n'));
    }
  }

  openLeftToolMoreMenu(event: MouseEvent): void {
    event.stopPropagation();
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const overflow = this.overflowLeftToolItems();
    const items: ContextMenuItem[] = [
      ...overflow.map((tool) => ({
        id: `left-more.${tool.id}`,
        label: tool.label,
        icon: tool.icon,
        action: () => this.selectLeftTool(tool.id),
      })),
      ...overflow.map((tool, index) => ({
        id: `left-pin.${tool.id}`,
        label: `Pin ${tool.label} to Stripe`,
        icon: 'pin' as DcIconName,
        separatorBefore: index === 0,
        action: () => this.layoutService.togglePinLeftTool(tool.id),
      })),
      {
        id: 'left-more.split',
        label: (() => {
          const dock = this.layoutService.leftDock();
          if (dock.secondaryToolId) {
            const secLabel =
              LEFT_STRIPE_TOOLS.find((t) => t.id === dock.secondaryToolId)?.label ??
              dock.secondaryToolId;
            return `Close Split (${secLabel})`;
          }
          return dock.primaryToolId === 'structure'
            ? 'Split Sidebar (pnpm)'
            : 'Split Sidebar (Outline)';
        })(),
        icon: 'split-vertical',
        separatorBefore: true,
        action: () => {
          const dock = this.layoutService.leftDock();
          if (dock.secondaryToolId) {
            this.layoutService.setSideSecondaryTool('left', null);
          } else {
            const target = dock.primaryToolId === 'structure' ? 'npm' : 'structure';
            this.toggleLeftSecondary(target);
          }
        },
      },
    ];
    this.contextMenu.openAt(
      rect ? rect.right + 4 : event.clientX,
      rect ? rect.top : event.clientY,
      items,
      'More Tool Windows',
    );
  }

  onLeftStripeContextMenu(event: MouseEvent, tool: LeftToolDescriptor): void {
    event.preventDefault();
    event.stopPropagation();
    const pinned = this.layoutService.isLeftToolPinned(tool.id);
    const dock = this.layoutService.leftDock();
    const isVisible =
      dock.open && (dock.primaryToolId === tool.id || dock.secondaryToolId === tool.id);
    const isSecondary = dock.open && dock.secondaryToolId === tool.id;
    const canOpenInSplit = dock.open && dock.primaryToolId !== tool.id && !isSecondary;
    const items: ContextMenuItem[] = [
      {
        id: `stripe.open.${tool.id}`,
        label: isVisible ? `Close ${tool.label}` : `Open ${tool.label}`,
        icon: tool.icon,
        action: () => this.selectLeftTool(tool.id),
      },
    ];
    if (isSecondary) {
      items.push({
        id: `stripe.closeSplit.${tool.id}`,
        label: `Close Split (${tool.label})`,
        icon: 'split-vertical',
        action: () => this.layoutService.setSideSecondaryTool('left', null),
      });
    } else if (canOpenInSplit) {
      items.push({
        id: `stripe.split.${tool.id}`,
        label: `Open ${tool.label} in Split View`,
        icon: 'split-vertical',
        action: () => this.toggleLeftSecondary(tool.id),
      });
    }
    const placement = this.layoutService.leftToolPlacement(tool.id);
    items.push({
      id: `stripe.move.${tool.id}`,
      label: placement === 'bottom' ? `Move ${tool.label} to Top` : `Move ${tool.label} to Bottom`,
      icon: placement === 'bottom' ? 'chevron-up' : 'panel-bottom',
      separatorBefore: true,
      action: () =>
        this.layoutService.setLeftToolPlacement(tool.id, placement === 'bottom' ? 'top' : 'bottom'),
    });
    items.push({
      id: `stripe.pin.${tool.id}`,
      label: pinned ? `Unpin ${tool.label} from Stripe` : `Pin ${tool.label} to Stripe`,
      icon: 'pin',
      separatorBefore: true,
      action: () => this.layoutService.togglePinLeftTool(tool.id),
    });
    this.contextMenu.openAt(event.clientX, event.clientY, items, tool.label);
  }

  openBottomOverflowMenu(event: MouseEvent): void {
    event.stopPropagation();
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const items: ContextMenuItem[] = this.bottomOverflowTools.map((tool) => ({
      id: `bottom-more.${tool.id}`,
      label: tool.label,
      icon: tool.icon,
      action: () => this.activateBottomTool(tool.id),
    }));
    this.contextMenu.openAt(
      rect ? rect.left : event.clientX,
      rect ? Math.max(12, rect.top - 110) : event.clientY,
      items,
      'More Bottom Tool Windows',
    );
  }

  openPanelInEditorTab(panel: EditorWorkspacePanelKind): void {
    this.activeEditorWorkspacePanel.set(panel);
  }

  openActiveBottomInEditorTab(): void {
    const active = this.layoutService.bottomDock().activeToolId;
    if (EXPANDABLE_BOTTOM_PANELS.has(active)) {
      this.activeEditorWorkspacePanel.set(active as EditorWorkspacePanelKind);
    }
  }

  closeEditorWorkspacePanel(): void {
    this.activeEditorWorkspacePanel.set(null);
  }

  dockEditorWorkspacePanelBack(): void {
    const panel = this.activeEditorWorkspacePanel();
    this.activeEditorWorkspacePanel.set(null);
    if (!panel) {
      return;
    }
    if (panel === 'arch') {
      this.ensureLeftTool('arch');
    } else {
      this.ensureBottomTool(panel);
    }
  }

  openWelcomeNewScratch(): void {
    this.activeEditorWorkspacePanel.set(null);
    void this.editorRef()?.createUntitledBuffer();
  }

  openWelcomeClone(): void {
    this.ensureBottomTool('terminal');
    this.toastService.show('Run `git clone <url>` in the Terminal to clone a repository', {
      severity: 'info',
    });
  }

  cycleEditorLineEnding(): void {
    void this.editorRef()?.cycleLineEnding();
  }

  toggleEditorEncoding(): void {
    this.editorRef()?.toggleEncodingPicker();
  }

  toggleEditorIndentStyle(): void {
    void this.editorRef()?.toggleIndentStyle();
  }

  toggleScreenReaderMode(): void {
    const next = !this.isScreenReaderModeActive();
    this.settingsStore.patchAppearance({
      screenReaderMode: next ? 'on' : 'off',
      supportScreenReaders: next,
    });
    if (!this.settingsStore.editing()) {
      this.settingsStore.apply();
    }
    this.toastService.show(
      next ? 'Screen Reader Optimized Mode enabled' : 'Screen Reader Optimized Mode disabled',
      { severity: 'info' },
    );
  }

  toggleTabFocusMode(): void {
    const editor = this.editorRef();
    const next = editor ? editor.toggleTabFocusMode() : !this.editorTabFocusMode();
    this.editorTabFocusMode.set(next);
    this.toastService.show(
      next
        ? 'Tab Moves Focus enabled (Tab moves focus instead of indenting)'
        : 'Tab Moves Focus disabled (Tab indents in editor)',
      { severity: 'info' },
    );
  }

  toggleVimMode(): void {
    const next = !this.settingsStore.committed().editorGeneral.vimModeEnabled;
    this.settingsStore.patchEditorGeneral({ vimModeEnabled: next });
    if (!this.settingsStore.editing()) {
      this.settingsStore.apply();
    }
    this.toastService.show(next ? 'Vim Mode enabled' : 'Vim Mode disabled', {
      severity: 'info',
    });
  }

  onVimStatusChange(status: VimStatusDto): void {
    this.activeVimStatus.set(status);
  }

  onVimCloseRequested(action: 'close' | 'saveAndClose' | 'forceClose'): void {
    const editor = this.editorRef();
    const activeId = editor?.activeBufferId();
    if (!editor || !activeId) {
      return;
    }
    if (action === 'saveAndClose') {
      void editor.saveActiveBuffer().then(() => editor.closeTab(activeId));
    } else if (action === 'forceClose') {
      void editor.closeTab(activeId, { force: true });
    } else {
      void editor.closeTab(activeId);
    }
  }

  navigateAccessibleDiff(direction: 1 | -1): void {
    const compare = this.fileCompareRef();
    const compareVisible =
      this.activeEditorWorkspacePanel() === 'compare' ||
      (this.layoutService.bottomDock().open &&
        this.layoutService.bottomDock().activeToolId === 'compare');
    if (compare && compareVisible) {
      if (direction > 0) {
        compare.nextDifference();
      } else {
        compare.prevDifference();
      }
      return;
    }
    void this.editorRef()?.navigateAccessibleDiff(direction);
  }

  openEditorFileTypePicker(): void {
    this.editorRef()?.openActiveFileTypePicker();
  }

  selectLeftTool(tool: string): void {
    this.layoutService.toggleLeftTool(tool);
  }

  toggleLeftDock(): void {
    this.layoutService.toggleSideDock('left');
  }

  toggleLeftSecondary(tool: string): void {
    this.layoutService.setSideSecondaryTool('left', tool);
  }

  selectRightTool(tool: string): void {
    this.layoutService.toggleSideDock('right', tool);
  }

  toggleRightDock(): void {
    this.layoutService.toggleSideDock('right');
  }

  selectBottomTool(tool: string): void {
    this.layoutService.toggleBottomDock(tool);
  }

  activateBottomTool(tool: string): void {
    this.layoutService.activateBottomTool(tool);
  }

  toggleBottomPanel(): void {
    this.layoutService.toggleBottomDock();
  }

  hideBottomPanel(): void {
    this.layoutService.setBottomDockOpen(false);
    queueMicrotask(() => this.editorRef()?.focusImeInput());
  }

  private ensureLeftTool(tool: string): void {
    this.layoutService.activateLeftTool(tool);
  }

  ensureRightTool(tool: string): void {
    this.layoutService.activateSideTool('right', tool);
  }

  private ensureBottomTool(tool: string): void {
    if (
      !this.layoutService.bottomDock().open ||
      this.layoutService.bottomDock().activeToolId !== tool
    ) {
      this.layoutService.toggleBottomDock(tool);
    }
  }

  openSecuritySection(tab: SecurityPanelTab): void {
    this.securityInitialTab.set(tab);
    this.ensureLeftTool('security');
  }

  openAnalysisSection(tab: AnalysisPanelTab): void {
    this.analysisInitialTab.set(tab);
    this.ensureLeftTool('analysis');
  }

  openCopyPathModal(path: string, line?: number, column?: number): void {
    const targetPath = path || this.activeFileDisplayPath();
    const targetLine = line ?? this.activeEditorFrame()?.caret?.line ?? 1;
    const targetCol = column ?? this.activeEditorFrame()?.caret?.column ?? 1;
    this.copyPathTarget.set(targetPath);
    this.copyPathLine.set(targetLine);
    this.copyPathColumn.set(targetCol);
    this.copyPathOptions.set(null);
    this.copyPathDialogOpen.set(true);
    if (this.backend.isDesktop) {
      void this.backend
        .buildCopyPathReferences({
          filePath: targetPath,
          contentRoot: this.activeProjectRoot(),
          repoRoot: this.activeProjectRoot(),
          line: targetLine,
          column: targetCol,
          gitRef: this.gitBranchLabel(),
        })
        .then((backendOpts) => {
          if (backendOpts && backendOpts.length > 0) {
            this.copyPathOptions.set(backendOpts.map((opt) => this.mapBackendCopyRef(opt)));
          }
        })
        .catch(() => {
          // Falls back cleanly to client-side copy path calculation in CopyPathDialogComponent.
        });
    }
  }

  private mapBackendCopyRef(opt: BackendCopyReferenceOption): CopyReferenceOption {
    const idMap: Readonly<Record<BackendCopyReferenceOption['format'], CopyReferenceFormatId>> = {
      absolutePath: 'absolutePath',
      fileName: 'fileName',
      fromContentRoot: 'contentRootPath',
      fromRepoRoot: 'repoRootPath',
      withLineColumn: 'pathWithLineCol',
      remotePermalink: 'remotePermalink',
    };
    return {
      id: idMap[opt.format],
      keyIndex: opt.shortcutKey,
      label: opt.label,
      description: opt.label,
      value: opt.value,
      available: opt.available,
    };
  }

  openCreateGistModal(fileName: string, content: string): void {
    const targetName = fileName || this.activeFileDisplayName();
    const initialContent = content || this.activeBufferText();
    this.gistTargetFileName.set(targetName);
    this.gistTargetContent.set(initialContent);
    this.createGistDialogOpen.set(true);
    if (!initialContent && this.backend.isDesktop) {
      void this.resolveActiveBufferTextOnDemand().then((live) => {
        if (
          this.createGistDialogOpen() &&
          this.gistTargetFileName() === targetName &&
          !this.gistTargetContent()
        ) {
          this.gistTargetContent.set(live);
        }
      });
    }
  }

  openHistoryLabelModal(path: string): void {
    this.historyLabelTargetPath.set(path || this.activeFileDisplayPath());
    this.historyLabelDialogOpen.set(true);
  }

  openLocalHistoryDialog(options: {
    readonly mode: LocalHistoryDialogMode;
    readonly path?: string;
    readonly selectionRange?: LocalHistorySelectionRange | null;
  }): void {
    const root = this.activeProjectRoot();
    const targetPath =
      options.mode === 'project' || options.mode === 'recentChanges'
        ? options.path || root
        : options.path || this.activeFileDisplayPath() || root;
    const editor = this.editorRef();
    const range =
      options.mode === 'selection'
        ? (options.selectionRange ??
          (editor && typeof editor.getActiveSelectionLineRange === 'function'
            ? editor.getActiveSelectionLineRange()
            : null))
        : null;
    this.localHistoryMode.set(options.mode);
    this.localHistoryTargetPath.set(targetPath);
    this.localHistorySelectionRange.set(range);
    const activePath = this.activeFileDisplayPath();
    if (
      (options.mode === 'file' || options.mode === 'selection') &&
      targetPath &&
      sameFsPath(targetPath, activePath)
    ) {
      this.localHistoryCurrentContent.set(this.activeBufferText());
      if (editor && typeof editor.getActiveBufferText === 'function') {
        void editor
          .getActiveBufferText()
          .then((live) => {
            if (
              this.localHistoryDialogOpen() &&
              sameFsPath(this.localHistoryTargetPath(), targetPath)
            ) {
              this.localHistoryCurrentContent.set(live);
            }
          })
          .catch(() => undefined);
      }
    } else {
      this.localHistoryCurrentContent.set(null);
    }
    if (targetPath && (options.mode === 'file' || options.mode === 'selection')) {
      this.productivityService.setActiveFilePath(targetPath);
    }
    this.localHistoryDialogOpen.set(true);
    this.lastRunMessage.set(
      options.mode === 'project'
        ? `Local History: ${basenameOf(targetPath || 'Project')}`
        : options.mode === 'recentChanges'
          ? 'Local History: Recent Changes'
          : `Local History: ${basenameOf(targetPath || 'File')}`,
    );
  }

  openGitFileHistoryTab(
    rawPath: string,
    options?: { readonly startLine?: number; readonly endLine?: number },
  ): void {
    const rel = this.toRelativeRepoPath(rawPath) ?? rawPath.trim();
    this.openGitSection('log', false, (git) => {
      if (rel) {
        git.openFileHistory(rel, options);
      }
    });
    const suffix =
      options?.startLine && options?.endLine
        ? ` (lines ${options.startLine}-${options.endLine})`
        : '';
    this.lastRunMessage.set(`Git History: ${basenameOf(rel || rawPath)}${suffix}`);
  }

  async compareFileWithHead(rawPath: string): Promise<void> {
    const repo = this.activeProjectRoot();
    const rel = this.toRelativeRepoPath(rawPath) ?? rawPath.trim();
    if (!repo || !rel) {
      this.ensureBottomTool('compare');
      return;
    }
    try {
      const pair = await this.gitBackend.getWorkingTreeFileDiff(repo, rel);
      const absPath = resolvePath(repo, rel);
      this.openCustomDiff({
        leftLabel: pair.leftLabel || `HEAD: ${basenameOf(rel)}`,
        rightLabel: pair.rightLabel || `Local: ${basenameOf(rel)}`,
        leftContent: pair.leftContent,
        rightContent: pair.rightContent,
        rightPath: absPath,
        mode: 'sideBySide',
      });
      this.lastRunMessage.set(`Compare with HEAD: ${basenameOf(rel)}`);
    } catch (err: unknown) {
      this.toastService.show('Compare with HEAD failed', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  async onLocalHistoryReverted(ev: LocalHistoryRevertEvent): Promise<void> {
    const normPath = ev.filePath.replace(/\\/g, '/');
    this.recentSelfSaves.set(normPath, Date.now());
    try {
      if (this.backend.isDesktop) {
        await this.backend.writeTextFile(ev.filePath, ev.content);
      }
      const editor = this.editorRef();
      if (editor) {
        const openBuffers = await editor.getOpenBuffersSnapshot();
        for (const buf of openBuffers) {
          if (buf.path && sameFsPath(buf.path, ev.filePath)) {
            await editor.reloadBufferContent(buf.id, ev.content);
            if (this.activeEditorBuffer()?.id === buf.id) {
              this.activeBufferText.set(ev.content);
            }
          }
        }
      }
      if (sameFsPath(this.localHistoryTargetPath(), ev.filePath)) {
        this.localHistoryCurrentContent.set(ev.content);
      }
      this.lastRunMessage.set(`Reverted ${basenameOf(ev.filePath)} (${ev.label})`);
      this.toastService.show(`Reverted ${basenameOf(ev.filePath)}`, {
        detail: ev.label,
        severity: 'success',
      });
      void this.refreshProjectContext(this.activeProjectRoot());
    } catch (err: unknown) {
      this.toastService.show('Failed to apply Local History revert', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  onLocalHistoryDialogLabelCreated(ev: LocalHistoryLabelCreatedEvent): void {
    this.toastService.show(`Saved Local History label "${ev.label}"`, {
      detail: ev.filePath,
      severity: 'success',
    });
  }

  onCopyPathCopied(ev: CopyPathCopiedEvent): void {
    this.toastService.show(`Copied ${ev.option.label}`, {
      detail: ev.option.value,
      severity: 'success',
    });
  }

  onGistCreated(result: CreateGistResult): void {
    this.lastRunMessage.set(`Created ${result.visibility} gist: ${result.url}`);
    this.toastService.show(`Created ${result.visibility} ${result.provider} gist`, {
      detail: result.url,
      severity: 'success',
    });
  }

  readonly submitCreateGist = async (draft: CreateGistDraft): Promise<CreateGistResult> => {
    const res = await this.backend.createGist({
      provider: draft.provider === 'github' ? 'gitHubGist' : 'gitLabSnippet',
      fileName: draft.fileName,
      content: draft.content,
      description: draft.description,
      visibility: draft.visibility,
      openInBrowser: draft.openInBrowser,
      copyUrl: draft.copyUrlToClipboard,
    });
    if (draft.openInBrowser && res.url) {
      this.openExternalUrl(res.url);
    }
    return {
      id: res.id,
      provider: res.provider === 'gitHubGist' ? 'github' : 'gitlab',
      visibility: res.visibility,
      fileName: res.fileName,
      description: draft.description,
      url: res.url,
      createdAtIso: new Date().toISOString(),
      openInBrowser: draft.openInBrowser,
      copiedUrl: draft.copyUrlToClipboard,
    };
  };

  readonly defaultGeneratorTargetDir = computed<string>(() => {
    const activeRel = toRelativeRepoPath(this.activeFileDisplayPath(), this.activeProjectRoot());
    if (activeRel && activeRel.includes('/')) {
      return activeRel.slice(0, activeRel.lastIndexOf('/'));
    }
    const pkg = this.packagesService.packages()[0];
    if (pkg?.relDir && pkg.relDir !== '.') {
      return `${pkg.relDir.replace(/\\/g, '/').replace(/\/+$/, '')}/src`;
    }
    return 'src/app';
  });

  openSaveAsModal(): void {
    const currentPath =
      this.activeEditorBuffer()?.path ??
      (this.activeProjectRoot()
        ? `${this.activeProjectRoot().replace(/[\\/]+$/, '')}/${this.activeFileDisplayName() || 'untitled.txt'}`
        : this.activeFileDisplayName() || 'untitled.txt');
    this.saveAsPathDraft.set(currentPath);
    this.saveAsModalOpen.set(true);
  }

  onSaveAsPathInput(event: Event): void {
    this.saveAsPathDraft.set((event.target as HTMLInputElement).value);
  }

  async submitSaveAsModal(event: Event): Promise<void> {
    event.preventDefault();
    const targetPath = this.saveAsPathDraft().trim();
    if (!targetPath) {
      return;
    }
    this.saveAsModalOpen.set(false);
    try {
      const saved = await this.editorRef()?.saveActiveBuffer(targetPath);
      if (!saved && this.backend.isDesktop) {
        await this.backend.writeTextFile(targetPath, this.activeBufferText());
      }
      this.lastRunMessage.set(`Saved file as ${targetPath}`);
      this.toastService.show(`Saved as ${basenameOf(targetPath)}`, {
        detail: targetPath,
        severity: 'success',
      });
    } catch (err: unknown) {
      this.toastService.show('Save As failed', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  private extractWordAtCaret(): string {
    const frame = this.activeEditorFrame();
    if (!frame) {
      return '';
    }
    const fullText = this.activeBufferText();
    let lineText: string;
    let col = Math.max(0, frame.caret.column - 1);
    if (fullText) {
      const lines = fullText.split('\n');
      lineText = lines[Math.max(0, frame.caret.line - 1)] ?? '';
      col = Math.min(lineText.length, col);
    } else {
      const frameLine = frame.lines.find((l) => l.lineNumber === frame.caret.line);
      if (!frameLine) return '';
      lineText = frameLine.text;
      col = Math.max(0, Math.min(lineText.length, frame.caret.column - 1 - frame.firstCol));
    }
    const isWord = (ch: string) => /[A-Za-z0-9_$]/.test(ch);
    let start = col;
    let end = col;
    if (start > 0 && !isWord(lineText[start] ?? '') && isWord(lineText[start - 1] ?? '')) {
      start -= 1;
      end = start;
    }
    while (start > 0 && isWord(lineText[start - 1] ?? '')) {
      start -= 1;
    }
    while (end < lineText.length && isWord(lineText[end] ?? '')) {
      end += 1;
    }
    return lineText.slice(start, end).trim();
  }

  private async resolveContentForTab(bufferId?: string, filePath?: string | null): Promise<string> {
    const editor = this.editorRef();
    if (editor && bufferId) {
      try {
        return await editor.getBufferText(bufferId);
      } catch {
        // Fall through to path lookup.
      }
    }
    if (filePath && this.backend.isDesktop) {
      try {
        return await this.backend.readTextFile(filePath);
      } catch {
        // Fall through to active buffer text.
      }
    }
    return this.activeBufferText();
  }

  private toRelativeRepoPath(rawPath: string | null | undefined): string | null {
    return toRelativeRepoPath(rawPath, this.activeProjectRoot());
  }

  private formatRelativeBlameTime(timestamp: string): string {
    const trimmed = timestamp.trim();
    const numeric = /^\d+$/.test(trimmed) ? Number(trimmed) : Number.NaN;
    const parsed = Number.isFinite(numeric)
      ? numeric < 1_000_000_000_000
        ? numeric * 1000
        : numeric
      : Date.parse(trimmed);
    if (!Number.isFinite(parsed)) {
      return timestamp;
    }
    const diffMs = Math.max(0, Date.now() - parsed);
    const mins = Math.floor(diffMs / 60_000);
    if (mins < 60) {
      return `${Math.max(1, mins)}m ago`;
    }
    const hours = Math.floor(mins / 60);
    if (hours < 24) {
      return `${hours}h ago`;
    }
    const days = Math.floor(hours / 24);
    if (days < 30) {
      return `${days}d ago`;
    }
    const months = Math.floor(days / 30);
    if (months < 12) {
      return `${months}mo ago`;
    }
    return `${Math.floor(months / 12)}y ago`;
  }

  async refreshActiveEditorVcsOverlays(
    filePath: string | null,
    showInlineBlame: boolean,
  ): Promise<void> {
    const gen = ++this.vcsOverlayGeneration;
    const relPath = this.toRelativeRepoPath(filePath);
    const root = this.activeProjectRoot();
    if (!relPath || !root || isRasterImagePath(filePath)) {
      this.activeEditorGitHunks.set([]);
      this.activeEditorBlameAnnotations.set([]);
      return;
    }
    try {
      const rawHunks = await this.gitBackend.gutterDiffHunks(root, relPath);
      if (gen !== this.vcsOverlayGeneration) {
        return;
      }
      const mappedHunks: EditorGitHunk[] = rawHunks.map((h) => ({
        startLine: Math.max(1, h.startLine),
        endLine: Math.max(Math.max(1, h.startLine), h.startLine + Math.max(h.lineCount, 1) - 1),
        kind: h.kind,
        originalLines: h.originalLines,
      }));
      this.activeEditorGitHunks.set(mappedHunks);
    } catch {
      if (gen !== this.vcsOverlayGeneration) {
        return;
      }
      this.activeEditorGitHunks.set([]);
    }

    if (!showInlineBlame) {
      this.activeEditorBlameAnnotations.set([]);
      return;
    }
    try {
      const blameLines = await this.gitBackend.blameFile(root, relPath);
      if (gen !== this.vcsOverlayGeneration) {
        return;
      }
      const mappedBlame: EditorBlameAnnotation[] = blameLines.map((b) => ({
        lineNumber: b.lineNumber,
        author: b.author,
        relativeTime: this.formatRelativeBlameTime(b.timestamp),
        summary: b.summary,
        commitHash: b.shortHash || b.commitHash.slice(0, 7),
      }));
      this.activeEditorBlameAnnotations.set(mappedBlame);
    } catch {
      if (gen !== this.vcsOverlayGeneration) {
        return;
      }
      this.activeEditorBlameAnnotations.set([]);
    }
  }

  /** Toolbar minimap toggle: remembered with the session so it survives a restart. */
  onEditorMinimapChange(enabled: boolean): void {
    this.layoutService.updateSession({ minimapEnabled: enabled });
  }

  /** Toolbar Markdown preview toggle: remembered with the session so it survives a restart. */
  onEditorMarkdownViewModeChange(mode: MarkdownViewMode): void {
    this.layoutService.updateSession({ markdownViewMode: mode });
  }

  /** Toolbar word-wrap toggle: written back to Settings > Editor > General. */
  onEditorWordWrapChange(enabled: boolean): void {
    if (this.settingsStore.committed().editorGeneral.softWrapsEnabled === enabled) {
      return;
    }
    this.settingsStore.patchEditorGeneral({ softWrapsEnabled: enabled });
    if (!this.settingsStore.editing()) {
      this.settingsStore.apply();
    }
  }

  onShowInlineBlameChange(enabled: boolean): void {
    const current = this.settingsStore.committed().versionControl.showInlineBlame;
    if (current !== enabled) {
      this.settingsStore.patchVersionControl({ showInlineBlame: enabled });
      if (!this.settingsStore.editing()) {
        this.settingsStore.apply();
      }
    }
    const bufferPath = this.activeEditorBuffer()?.path ?? null;
    if (this.activeProjectRoot() && bufferPath) {
      void this.refreshActiveEditorVcsOverlays(bufferPath, enabled);
    } else if (!enabled) {
      this.activeEditorBlameAnnotations.set([]);
    }
  }

  async onStageEditorGitHunk(hunk: EditorGitHunk): Promise<void> {
    const relPath = this.toRelativeRepoPath(this.activeEditorBuffer()?.path);
    const root = this.activeProjectRoot();
    if (!relPath || !root) {
      return;
    }
    try {
      if (
        !this.gitBackend.diffFileUnified ||
        !this.gitBackend.parseDiffHunks ||
        !this.gitBackend.buildHunkPatch ||
        !this.gitBackend.stageHunkPatch
      ) {
        await this.gitBackend.stageFile(root, relPath);
      } else {
        const unified = await this.gitBackend.diffFileUnified(root, relPath, false);
        const parsed = await this.gitBackend.parseDiffHunks(unified);
        const match = parsed.find((candidate) => {
          const end = candidate.newStart + Math.max(candidate.newCount, 1) - 1;
          return hunk.startLine <= end && hunk.endLine >= candidate.newStart;
        });
        if (!match) {
          this.toastService.show('Hunk no longer matches working tree', { severity: 'warning' });
          await this.refreshActiveEditorVcsOverlays(
            this.activeEditorBuffer()?.path ?? null,
            this.settingsStore.committed().versionControl.showInlineBlame,
          );
          return;
        }
        const patch = await this.gitBackend.buildHunkPatch(match);
        await this.gitBackend.stageHunkPatch(root, patch);
      }
      this.toastService.show(`Staged hunk in ${relPath}`, { severity: 'success' });
      await this.refreshActiveEditorVcsOverlays(
        this.activeEditorBuffer()?.path ?? null,
        this.settingsStore.committed().versionControl.showInlineBlame,
      );
      await this.refreshProjectContext(root);
    } catch (err: unknown) {
      this.toastService.show('Failed to stage Git hunk', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  async onRevertEditorGitHunk(hunk: EditorGitHunk): Promise<void> {
    const buffer = this.activeEditorBuffer();
    const relPath = this.toRelativeRepoPath(buffer?.path);
    const root = this.activeProjectRoot();
    if (!relPath || !root) {
      return;
    }
    try {
      if (
        !this.gitBackend.diffFileUnified ||
        !this.gitBackend.parseDiffHunks ||
        !this.gitBackend.buildHunkPatch ||
        !this.gitBackend.revertHunkPatch
      ) {
        if (this.gitBackend.rollbackFile) {
          await this.gitBackend.rollbackFile(root, relPath);
        }
      } else {
        const unified = await this.gitBackend.diffFileUnified(root, relPath, false);
        const parsed = await this.gitBackend.parseDiffHunks(unified);
        const match = parsed.find((candidate) => {
          const end = candidate.newStart + Math.max(candidate.newCount, 1) - 1;
          return hunk.startLine <= end && hunk.endLine >= candidate.newStart;
        });
        if (!match) {
          this.toastService.show('Hunk no longer matches working tree', { severity: 'warning' });
          return;
        }
        const patch = await this.gitBackend.buildHunkPatch(match);
        await this.gitBackend.revertHunkPatch(root, patch);
      }
      if (buffer?.path) {
        await this.syncOpenFilesWithDisk([buffer.path]);
      }
      this.toastService.show(`Reverted hunk in ${relPath}`, { severity: 'info' });
      await this.refreshActiveEditorVcsOverlays(
        buffer?.path ?? null,
        this.settingsStore.committed().versionControl.showInlineBlame,
      );
      await this.refreshProjectContext(root);
    } catch (err: unknown) {
      this.toastService.show('Failed to revert Git hunk', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  onGitResolveConflict(payload: GitConflictThreeWayPayload): void {
    const normRoot = this.activeProjectRoot().replace(/\\/g, '/').replace(/\/+$/, '');
    const fullPath =
      payload.path.startsWith('/') || /^[A-Za-z]:[\\/]/.test(payload.path)
        ? payload.path
        : `${normRoot}/${payload.path}`;
    this.compareLeftLabel.set(`${payload.path} (Current / HEAD)`);
    this.compareRightLabel.set(`${payload.path} (Incoming)`);
    this.compareLeftPath.set('');
    this.compareRightPath.set('');
    this.compareMergeTargetPath.set(fullPath);
    this.compareBaseContent.set(payload.base);
    this.compareMergeLeftContent.set(payload.left);
    this.compareMergeRightContent.set(payload.right);
    this.compareModeOverride.set('merge');
    this.hasCustomCompare.set(true);
    this.ensureBottomTool('compare');
  }

  onFileCompareSave(ev: FileCompareSaveEvent): void {
    this.lastRunMessage.set(`Saved ${ev.side} file: ${ev.path}`);
    this.toastService.show(`Saved ${ev.side} compare file`, {
      detail: ev.path,
      severity: 'success',
    });
    if (!this.backend.isDesktop && ev.path) {
      void this.editorRef()
        ?.getOpenBuffersSnapshot()
        .then(async (buffers) => {
          const editor = this.editorRef();
          if (!editor) {
            return;
          }
          for (const buf of buffers) {
            if (buf.path && sameFsPath(buf.path, ev.path)) {
              await editor.reloadBufferContent(buf.id, ev.content);
              if (this.activeEditorBuffer()?.id === buf.id) {
                this.activeBufferText.set(ev.content);
              }
            }
          }
        });
      if (this.workspaceBackend?.recordHistorySnapshot) {
        void this.workspaceBackend.recordHistorySnapshot(ev.path, ev.content, 'save');
      }
    }
    void this.syncOpenFilesWithDisk([ev.path]);
    void this.refreshProjectContext(this.activeProjectRoot());
  }

  onFileCompareMergedOutput(merged: string): void {
    const target = this.compareMergeTargetPath();
    this.lastRunMessage.set(
      target
        ? `Applied 3-way merge output (${merged.length} chars) to ${target}`
        : `Applied 3-way merge output (${merged.length} chars)`,
    );
    if (target) {
      void this.syncOpenFilesWithDisk([target]);
      void this.refreshProjectContext(this.activeProjectRoot());
    }
  }

  onFileComparePairOpened(pair: FileComparePair): void {
    this.compareLeftLabel.set(pair.leftLabel);
    this.compareRightLabel.set(pair.rightLabel);
    this.compareLeftPath.set('');
    this.compareRightPath.set('');
    this.compareLeftContent.set(pair.leftContent);
    this.compareRightContent.set(pair.rightContent);
    this.compareModeOverride.set('sideBySide');
    this.hasCustomCompare.set(true);
  }

  private async runQuickGitRemoteOp(op: 'fetch' | 'pull' | 'pullRebase' | 'push'): Promise<void> {
    const root = this.activeProjectRoot();
    if (!root) {
      return;
    }
    try {
      if (op === 'fetch') {
        const out = this.gitBackend.fetch ? await this.gitBackend.fetch(root) : '';
        this.toastService.show('Git Fetch completed', {
          detail: out || 'Fetched remotes and pruned stale refs',
          severity: 'success',
        });
      } else if (op === 'pull' || op === 'pullRebase') {
        const out = this.gitBackend.pull
          ? await this.gitBackend.pull(root, { rebase: op === 'pullRebase' })
          : '';
        this.toastService.show(
          op === 'pullRebase' ? 'Git Pull --rebase completed' : 'Git Pull completed',
          {
            detail: out || 'Working tree up to date',
            severity: 'success',
          },
        );
      } else {
        const out = await this.gitBackend.push(root);
        this.toastService.show('Git Push completed', {
          detail: out || 'Pushed commits to remote',
          severity: 'success',
        });
      }
      await this.refreshProjectContext(root);
    } catch (err: unknown) {
      this.toastService.show(`Git ${op} failed`, {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  onLocalHistoryLabelCreated(ev: LocalHistoryLabelEvent): void {
    this.historyLabelDialogOpen.set(false);
    void this.resolveContentForTab(undefined, ev.filePath).then((content) => {
      if (this.backend.isDesktop) {
        void this.backend
          .putLocalHistoryLabel(ev.filePath, content, ev.label)
          .then(() => {
            this.toastService.show(`Saved Local History label "${ev.label}"`, {
              detail: ev.filePath,
              severity: 'success',
            });
          })
          .catch((err: unknown) => {
            this.toastService.show('Failed to save Local History label', {
              detail: err instanceof Error ? err.message : String(err),
              severity: 'error',
            });
          });
        return;
      }
      this.productivityService.addLocalHistorySnapshot(ev.filePath, ev.label, content, content);
      if (this.workspaceBackend?.putHistoryLabel) {
        void this.workspaceBackend.putHistoryLabel(ev.filePath, content, ev.label);
      }
      this.toastService.show(`Saved Local History label "${ev.label}"`, {
        detail: ev.filePath,
        severity: 'success',
      });
    });
  }

  private ignoreFileNameForKind(kind: IgnoreFileKindDto): string {
    switch (kind) {
      case 'gitInfoExclude':
        return '.git/info/exclude';
      case 'prettierIgnore':
        return '.prettierignore';
      case 'dockerIgnore':
        return '.dockerignore';
      case 'eslintIgnore':
        return '.eslintignore';
      case 'gitIgnore':
      default:
        return '.gitignore';
    }
  }

  private computeRelativeIgnoreTarget(
    projectRoot: string,
    targetPath: string,
    isDir: boolean,
  ): string {
    const normRoot = projectRoot.replace(/\\/g, '/').replace(/\/+$/, '');
    const normTarget = targetPath.replace(/\\/g, '/').replace(/\/+$/, '');
    let rel = normTarget;
    if (normRoot && normTarget.startsWith(`${normRoot}/`)) {
      rel = normTarget.slice(normRoot.length + 1);
    }
    rel = rel.replace(/^\/+/, '');
    if (isDir && rel && !rel.endsWith('/')) {
      rel = `${rel}/`;
    }
    return rel;
  }

  async requestAddToIgnoreFile(
    targetPath: string,
    displayName: string,
    kind: IgnoreFileKindDto = 'gitIgnore',
    options?: { projectId?: string; isDir?: boolean },
  ): Promise<void> {
    const openProjects = this.explorerService.openProjects();
    const normTarget = targetPath.replace(/\\/g, '/');
    const matchedProject =
      (options?.projectId ? openProjects.find((p) => p.id === options.projectId) : undefined) ??
      openProjects.find((p) => {
        const normRoot = p.rootPath.replace(/\\/g, '/').replace(/\/+$/, '');
        return normTarget === normRoot || normTarget.startsWith(`${normRoot}/`);
      }) ??
      openProjects[0];

    const projectRoot = matchedProject?.rootPath ?? this.activeProjectRoot();
    const projectId = matchedProject?.id ?? null;
    const isDir = options?.isDir ?? false;
    const ignoreFileName = this.ignoreFileNameForKind(kind);

    if (!projectRoot || !targetPath) {
      this.toastService.show(`No target file selected for ${ignoreFileName}`, {
        severity: 'warning',
      });
      return;
    }

    const relativeTarget = this.computeRelativeIgnoreTarget(projectRoot, targetPath, isDir);
    if (!relativeTarget || relativeTarget === ignoreFileName) {
      this.toastService.show(`Cannot add '${displayName}' to ${ignoreFileName}`, {
        severity: 'info',
      });
      return;
    }

    const ignoreFilePath = `${projectRoot.replace(/\/+$/, '')}/${ignoreFileName}`;
    const baseRequest: PendingCreateIgnoreFile = {
      projectRoot,
      projectId,
      targetPath,
      displayName,
      isDir,
      kind,
      ignoreFileName,
      ignoreFilePath,
      relativeTarget,
    };

    if (this.backend.isDesktop) {
      try {
        const statuses = await this.backend.inspectIgnoreStatus(projectRoot, targetPath);
        const status = statuses.find((s) => s.kind === kind);
        if (status) {
          if (status.state === 'directEntry') {
            this.toastService.show(`'${displayName}' is already in ${status.relativeFileName}`, {
              severity: 'info',
            });
            return;
          }
          if (!status.fileExists) {
            const relFromStatus =
              isDir && !status.relativeTarget.endsWith('/')
                ? `${status.relativeTarget}/`
                : status.relativeTarget;
            this.pendingCreateIgnoreFile.set({
              ...baseRequest,
              ignoreFileName: status.relativeFileName,
              ignoreFilePath: status.ignoreFilePath,
              relativeTarget: relFromStatus || relativeTarget,
            });
            return;
          }
        }
      } catch {
        // Fall through to commitAddToIgnoreFile which surfaces any backend error.
      }
      await this.commitAddToIgnoreFile(baseRequest, false);
      return;
    }

    const existingContent = await this.explorerService.readCurrentFileContent(ignoreFilePath);

    if (existingContent === null) {
      this.pendingCreateIgnoreFile.set(baseRequest);
      return;
    }

    const trimmedRel = relativeTarget.replace(/^\/+/, '');
    const alreadyPresent = existingContent.split(/\r?\n/).some((line) => {
      const cleaned = line.trim().replace(/^\/+/, '');
      if (!cleaned || cleaned.startsWith('#') || cleaned.startsWith('!')) {
        return false;
      }
      return cleaned === trimmedRel || (isDir && `${cleaned}/` === trimmedRel);
    });
    if (alreadyPresent) {
      this.toastService.show(`'${displayName}' is already in ${ignoreFileName}`, {
        severity: 'info',
      });
      return;
    }

    await this.commitAddToIgnoreFile(baseRequest, false, existingContent);
  }

  cancelCreateIgnoreFile(): void {
    this.pendingCreateIgnoreFile.set(null);
  }

  async confirmCreateIgnoreFile(): Promise<void> {
    const pending = this.pendingCreateIgnoreFile();
    if (!pending) {
      return;
    }
    this.pendingCreateIgnoreFile.set(null);
    await this.commitAddToIgnoreFile(pending, true, '');
  }

  private async commitAddToIgnoreFile(
    req: PendingCreateIgnoreFile,
    createdNew: boolean,
    existingBrowserContent = '',
  ): Promise<void> {
    if (this.backend.isDesktop) {
      try {
        const status = await this.backend.addIgnoreEntry(req.projectRoot, req.targetPath, req.kind);
        const fileName = status?.relativeFileName ?? req.ignoreFileName;
        if (req.projectId) {
          void this.explorerService.reloadDirectory(req.projectId, req.projectRoot);
        }
        void this.refreshGitStatusesOnly(req.projectRoot);
        this.toastService.show(
          createdNew
            ? `Created ${fileName} and added ${req.displayName}`
            : `Added ${req.displayName} to ${fileName}`,
          { severity: 'success' },
        );
      } catch (err: unknown) {
        this.toastService.show('Failed to update ignore file', {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
      }
      return;
    }

    try {
      const normalized = existingBrowserContent.replace(/\r\n/g, '\n');
      const prefix =
        normalized.length === 0 ? '' : normalized.endsWith('\n') ? normalized : `${normalized}\n`;
      const nextContent = `${prefix}${req.relativeTarget}\n`;
      await this.explorerService.writeFileContent(req.projectRoot, req.ignoreFileName, nextContent);
      this.toastService.show(
        createdNew
          ? `Created ${req.ignoreFileName} and added ${req.displayName}`
          : `Added ${req.displayName} to ${req.ignoreFileName}`,
        { severity: 'success' },
      );
    } catch (err: unknown) {
      this.toastService.show('Failed to update ignore file', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  private mapIgnoreFileKind(payload?: string): IgnoreFileKindDto {
    const normalized = (payload ?? '.gitignore').trim().toLowerCase();
    if (normalized.includes('info/exclude') || normalized.includes('gitinfoexclude')) {
      return 'gitInfoExclude';
    }
    if (normalized.includes('prettier')) {
      return 'prettierIgnore';
    }
    if (normalized.includes('docker')) {
      return 'dockerIgnore';
    }
    if (normalized.includes('eslint')) {
      return 'eslintIgnore';
    }
    return 'gitIgnore';
  }

  onEditorTabAction(ev: EditorTabActionEvent): void {
    const filePath = ev.path ?? this.activeFileDisplayPath();
    switch (ev.action) {
      case 'copyPathReference':
        this.openCopyPathModal(filePath, ev.line, ev.column);
        break;
      case 'createGist':
        this.openCreateGistModal(ev.title, this.activeBufferText());
        void this.resolveContentForTab(ev.bufferId, filePath).then((content) => {
          if (this.createGistDialogOpen()) {
            this.gistTargetContent.set(content);
          }
        });
        break;
      case 'localHistoryPutLabel':
        this.openHistoryLabelModal(filePath);
        break;
      case 'localHistoryShow':
        this.openLocalHistoryDialog({ mode: 'file', path: filePath });
        break;
      case 'localHistoryShowSelection':
        this.openLocalHistoryDialog({
          mode: 'selection',
          path: filePath,
          selectionRange:
            ev.selectionStartLine && ev.selectionEndLine
              ? { startLine: ev.selectionStartLine, endLine: ev.selectionEndLine }
              : null,
        });
        break;
      case 'localHistoryShowProject':
        this.openLocalHistoryDialog({ mode: 'project', path: this.activeProjectRoot() });
        break;
      case 'localHistoryRecentChanges':
        this.openLocalHistoryDialog({ mode: 'recentChanges', path: this.activeProjectRoot() });
        break;
      case 'configureEditorTabs':
        this.openSettings('editor-tabs');
        this.toastService.show('Opened Settings > Editor Tabs', { severity: 'info' });
        break;
      case 'openInNewWindow':
        if (this.backend.isDesktop) {
          void this.backend
            .openFileInNewWindow(filePath, ev.title)
            .then(() => {
              this.toastService.show(`Opened ${ev.title} in new window`, {
                detail: filePath,
                severity: 'success',
              });
            })
            .catch((err: unknown) => {
              this.toastService.show('Failed to open new window', {
                detail: err instanceof Error ? err.message : String(err),
                severity: 'error',
              });
            });
        } else {
          void this.editorRef()?.openSplit('horizontal');
          this.toastService.show(`Opened ${ev.title} in side-by-side split pane`, {
            detail: filePath,
            severity: 'info',
          });
        }
        break;
      case 'toggleFileBookmark': {
        const line = ev.line ?? 1;
        void this.searchService.toggleBookmark(filePath, line, ev.title);
        this.ensureLeftTool('bookmarks');
        this.toastService.show(`Toggled bookmark for ${ev.title}:${line}`, { severity: 'info' });
        break;
      }
      case 'showBookmarks':
        this.ensureLeftTool('bookmarks');
        break;
      case 'openInExternalTerminal':
      case 'openInExternalTerminalSub':
        void this.openInExternalTerminal(filePath, ev.payload);
        break;
      case 'setDefaultExternalTerminalDir': {
        const parentDir = this.resolveDirectoryForPath(filePath);
        this.defaultExternalTerminalDir.set(parentDir);
        this.toastService.show('Updated default External Terminal directory', {
          detail: parentDir,
          severity: 'success',
        });
        break;
      }
      case 'openInFileManager':
        void this.backend.revealInOsFileManager(filePath);
        this.toastService.show(`Revealed ${ev.title} in OS file manager`, {
          detail: filePath,
          severity: 'info',
        });
        break;
      case 'openInBuiltInTerminal': {
        const targetDir = this.resolveDirectoryForPath(filePath);
        this.openTerminalInDirectory(targetDir);
        this.lastRunMessage.set(`Built-in Terminal opened at ${targetDir}`);
        break;
      }
      case 'openInProjectView':
        this.ensureLeftTool('project');
        void this.explorerService.revealPath(filePath);
        break;
      case 'openInStructureView':
        this.ensureLeftTool('structure');
        break;
      case 'openInGitLog':
        this.openGitSection('log');
        this.lastRunMessage.set(`Git log for ${ev.title}`);
        break;
      case 'gitShowHistory':
        this.openGitFileHistoryTab(filePath);
        break;
      case 'gitShowHistorySelection':
        this.openGitFileHistoryTab(
          filePath,
          ev.selectionStartLine && ev.selectionEndLine
            ? { startLine: ev.selectionStartLine, endLine: ev.selectionEndLine }
            : undefined,
        );
        break;
      case 'gitCompareWithHead':
        void this.compareFileWithHead(filePath);
        break;
      case 'gitCommitFile':
        this.openGitSection('commit');
        this.lastRunMessage.set(`Git commit staging for ${ev.title}`);
        break;
      case 'gitAnnotateBlame':
        this.openGitSection('commit', true);
        this.lastRunMessage.set(`Git blame for ${ev.title}`);
        break;
      case 'openInDefaultBrowser':
        if (filePath) {
          void this.openFileInBrowser(filePath, ev.title);
        }
        break;
      case 'showNpmScripts':
        this.ensureLeftTool('npm');
        break;
      case 'runPackageInstall':
        this.executeCommandInTerminal(`${this.packagesService.packageManager()} install`);
        break;
      case 'addToIgnoreFile': {
        const kind = this.mapIgnoreFileKind(ev.payload);
        void this.requestAddToIgnoreFile(filePath, ev.title, kind);
        break;
      }
      case 'removeFromIgnoreFile': {
        const kind = this.mapIgnoreFileKind(ev.payload);
        if (this.backend.isDesktop) {
          void this.backend
            .removeIgnoreEntry(this.activeProjectRoot(), filePath, kind)
            .then((status) => {
              this.toastService.show(
                `Removed ${ev.title} from ${status?.relativeFileName ?? ev.payload ?? '.gitignore'}`,
                { severity: 'success' },
              );
            })
            .catch((err: unknown) => {
              this.toastService.show('Failed to remove ignore entry', {
                detail: err instanceof Error ? err.message : String(err),
                severity: 'error',
              });
            });
        } else {
          this.toastService.show(`Removed ${ev.title} from ${ev.payload ?? '.gitignore'}`, {
            severity: 'success',
          });
        }
        break;
      }
      case 'renameFile':
        this.openRenameFileModal(filePath, ev.title);
        break;
      case 'overrideFileType':
        if (this.backend.isDesktop && ev.payload) {
          void this.backend.setFileTypeOverride(filePath, ev.payload).catch(() => undefined);
        }
        this.lastRunMessage.set(`Overrode file type for ${ev.title}`);
        break;
      case 'closeUnmodifiedTabs':
      case 'closeIgnoredTabs':
      case 'revertFileTypeOverride':
      case 'reopenWithEncoding':
      case 'saveWithEncoding':
      case 'toggleReadOnly':
        this.lastRunMessage.set(`Tab action ${ev.action}: ${ev.title}`);
        break;
    }
  }

  onResumeFollow(): void {
    this.collabService.resumeFollow();
    const target = this.collabService.followingParticipant();
    if (target) {
      void this.openFileInEditor(target.activeFile, target.line, target.column);
      this.toastService.show(`Resumed following ${target.name}`, { severity: 'info' });
    }
  }

  readonly activeEditorSelectionOrLine = computed<string>(() => {
    const frame = this.activeEditorFrame();
    if (!frame) {
      return '';
    }
    const fullText = this.activeBufferText();
    if (fullText) {
      const lines = fullText.split('\n');
      const caretLine = lines[Math.max(0, frame.caret.line - 1)] ?? '';
      return caretLine;
    }
    const primary = frame.carets[0];
    if (
      primary &&
      (primary.anchor.line !== primary.head.line || primary.anchor.column !== primary.head.column)
    ) {
      const forward =
        primary.anchor.line < primary.head.line ||
        (primary.anchor.line === primary.head.line && primary.anchor.column <= primary.head.column);
      const start = forward ? primary.anchor : primary.head;
      const end = forward ? primary.head : primary.anchor;
      const selected: string[] = [];
      for (const fl of frame.lines) {
        if (fl.lineNumber < start.line || fl.lineNumber > end.line) continue;
        const sCol =
          fl.lineNumber === start.line ? Math.max(0, start.column - 1 - frame.firstCol) : 0;
        const eCol =
          fl.lineNumber === end.line
            ? Math.max(sCol, end.column - 1 - frame.firstCol)
            : fl.text.length;
        selected.push(fl.text.slice(sCol, eCol));
      }
      if (selected.length > 0) {
        return selected.join('\n');
      }
    }
    return frame.lines.find((l) => l.lineNumber === frame.caret.line)?.text ?? '';
  });

  readonly activeEditorFirstDiagnosticText = computed<string | null>(() => {
    const diags = this.activeEditorInlineDiagnostics();
    const first = diags[0];
    if (!first) {
      return null;
    }
    return `Line ${first.lineNumber} [${first.severity}]: ${first.message}`;
  });

  onExtensionToggled(ev: {
    readonly extensionId: string;
    readonly enabled: boolean;
    readonly profileId: string;
  }): void {
    const verb = ev.enabled ? 'Enabled' : 'Disabled';
    this.lastRunMessage.set(`${verb} extension ${ev.extensionId} (${ev.profileId})`);
    this.toastService.show(`${verb} extension ${ev.extensionId}`, {
      detail: `Profile: ${ev.profileId}`,
      severity: 'info',
    });
  }

  onExtensionMigrationApplied(ev: {
    readonly extension: {
      readonly manifest: { readonly id: string; readonly name: string };
    };
    readonly report: {
      readonly keybindings: readonly {
        readonly actionId: string;
        readonly shortcut: string;
        readonly isRemoval: boolean;
        readonly mapped: boolean;
      }[];
      readonly themes: readonly {
        readonly id: string;
        readonly name: string;
        readonly allTokens?: Readonly<Record<string, string>>;
      }[];
      readonly snippets: readonly unknown[];
    };
  }): void {
    let appliedBindings = 0;
    for (const kb of ev.report.keybindings) {
      if (kb.mapped && kb.actionId) {
        this.settingsStore.setKeymapOverride(kb.actionId, kb.isRemoval ? '' : kb.shortcut.trim());
        appliedBindings += 1;
      }
    }
    if (appliedBindings > 0 && !this.settingsStore.editing()) {
      this.settingsStore.apply();
    }
    if (typeof document !== 'undefined' && ev.report.themes[0]?.allTokens) {
      for (const [token, val] of Object.entries(ev.report.themes[0].allTokens)) {
        if (token.startsWith('--')) {
          document.documentElement.style.setProperty(token, val);
        }
      }
    }
    const summary = `Imported ${ev.report.themes.length} theme(s), ${ev.report.snippets.length} snippet(s), ${appliedBindings} keybinding(s)`;
    this.lastRunMessage.set(`Migration applied (${ev.extension.manifest.name}): ${summary}`);
    this.toastService.show(`Applied migration: ${ev.extension.manifest.name}`, {
      detail: summary,
      severity: 'success',
    });
  }

  onShellExplainError(ev: TerminalExplainErrorEvent): void {
    const effectiveRoot = ev.cwd?.trim() || this.activeProjectRoot();
    if (effectiveRoot) {
      this.aiAgentService.setWorkspaceRoot(effectiveRoot);
    }
    this.aiAgentInitialTab.set('agent');
    this.ensureRightTool('ai-agent');
    const outputSummary = ev.recentOutput.join('\n');
    const terminalContext = `Command: ${ev.command}\nExit code: ${ev.exitCode}\nWorking dir: ${ev.cwd}\n\nOutput:\n${outputSummary}`;
    this.aiAssistantService.addContextItem(
      'terminalError',
      `@terminal (exit ${ev.exitCode})`,
      terminalContext,
      ev.cwd || null,
      true,
    );
    const goal = `Explain terminal failure (exit ${ev.exitCode}) for "${ev.command}" in ${ev.cwd}:\n${outputSummary}`;
    this.aiAgentService.runGoal(goal);
    this.lastRunMessage.set(`AI explaining exit code ${ev.exitCode} for: ${ev.command}`);
    this.toastService.show(`Sent terminal error (exit ${ev.exitCode}) to AI Agent`, {
      detail: ev.command,
      severity: 'info',
    });
  }

  onSecurityOpenLocation(loc: SecurityLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onSecurityCompareRecovery(item: RecoveryBufferItem): void {
    this.openCustomDiff({
      leftLabel: `${item.displayName} (On Disk)`,
      rightLabel: `${item.displayName} (Recovered)`,
      leftContent: item.diskContent,
      rightContent: item.recoveredContent,
      leftPath: item.filePath,
    });
  }

  onSecurityRunBuildTarget(target: BuildTargetRow): void {
    this.executeCommandInTerminal(target.command);
    this.toastService.show(`Running ${target.buildSystem} target: ${target.name}`, {
      severity: 'info',
    });
  }

  exportFileSaver: (filename: string, content: string, mimeType: string) => Promise<string | null> =
    async (filename, content, mimeType) => {
      const cleanName = filename.replace(/[^a-zA-Z0-9._-]/g, '_');
      if (this.backend.isDesktop) {
        const root = this.activeProjectRoot().replace(/[\\/]+$/, '');
        if (root) {
          const targetPath = `${root}/.dev-commander/${cleanName}`;
          await this.backend.writeTextFile(targetPath, content);
          return targetPath;
        }
      }
      if (typeof document !== 'undefined' && typeof URL !== 'undefined' && URL.createObjectURL) {
        const blob = new Blob([content], { type: mimeType });
        const objectUrl = URL.createObjectURL(blob);
        const anchor = document.createElement('a');
        anchor.href = objectUrl;
        anchor.download = cleanName;
        anchor.style.display = 'none';
        document.body.appendChild(anchor);
        anchor.click();
        anchor.remove();
        setTimeout(() => URL.revokeObjectURL(objectUrl), 1000);
        return cleanName;
      }
      return cleanName;
    };

  onPowerToolsMacroPlayback(macro: {
    readonly name: string;
    readonly steps: readonly { readonly commandId: string; readonly label: string }[];
  }): void {
    const legacyAliases: Record<string, string> = {
      'editor.action.1': 'editor.formatDocument',
      'editor.action.2': 'editor.organizeImports',
    };
    let executed = 0;
    for (const step of macro.steps) {
      const resolvedId = legacyAliases[step.commandId] ?? step.commandId;
      if (this.actionCatalog.execute(resolvedId)) {
        executed += 1;
      }
    }
    this.lastRunMessage.set(
      `Played macro "${macro.name}" (${executed}/${macro.steps.length} actions executed)`,
    );
    this.toastService.show(`Played macro: ${macro.name}`, {
      detail: `${executed}/${macro.steps.length} action(s) executed`,
      severity: executed > 0 ? 'success' : 'warning',
    });
  }

  onDiagnosticsExported(ev: DiagnosticsExportEvent): void {
    void this.exportFileSaver(ev.filename, ev.sanitizedJson, 'application/json;charset=utf-8')
      .then((savedTarget) => {
        this.toastService.show(`Exported sanitized bundle: ${savedTarget ?? ev.filename}`, {
          detail: `${ev.sanitizedJson.length} bytes (secrets redacted)`,
          severity: 'success',
        });
      })
      .catch((err) => {
        this.toastService.show(`Failed to export diagnostics bundle`, {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
      });
  }

  onAnalysisExportMetrics(ev: {
    readonly filename: string;
    readonly format: 'csv' | 'json';
    readonly content: string;
    readonly mimeType: string;
  }): void {
    void this.exportFileSaver(ev.filename, ev.content, ev.mimeType)
      .then((savedTarget) => {
        this.toastService.show(
          `Exported ${ev.format.toUpperCase()} metrics: ${savedTarget ?? ev.filename}`,
          {
            detail: `${ev.content.length} bytes`,
            severity: 'success',
          },
        );
      })
      .catch((err) => {
        this.toastService.show(`Failed to export ${ev.format.toUpperCase()} metrics`, {
          detail: err instanceof Error ? err.message : String(err),
          severity: 'error',
        });
      });
  }

  onAnalysisInvalidateCaches(): void {
    this.codeAnalysisService.invalidateCaches();
    this.lastRunMessage.set('Invalidated workspace code-analysis index caches');
    this.toastService.show('Invalidated workspace index caches', {
      detail: 'Rebuilding symbol and metrics index...',
      severity: 'info',
    });
  }

  onAnalysisOpenLocation(loc: AnalysisLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onAnalysisCompareClones(payload: CloneComparePayload): void {
    this.openCustomDiff({
      leftLabel: `${basenameOf(payload.leftPath)}:${payload.leftStartLine}`,
      rightLabel: `${basenameOf(payload.rightPath)}:${payload.rightStartLine}`,
      leftContent: payload.leftContent,
      rightContent: payload.rightContent,
      leftPath: payload.leftPath,
      rightPath: payload.rightPath,
    });
  }

  onAnalysisSafeDelete(rows: readonly DeadCodeRow[]): void {
    void this.runSafeDeleteCheck(rows);
  }

  private async runSafeDeleteCheck(rows: readonly DeadCodeRow[]): Promise<void> {
    if (rows.length === 0) {
      return;
    }
    const root = this.activeProjectRoot();
    const { removedIds, blockedIds } = await this.codeAnalysisService.safeDeleteItems(
      rows,
      async (row) => {
        if (this.backend.isDesktop) {
          try {
            const report = await this.backend.checkSafeDelete(root, row.filePath);
            if (report && !report.canSafelyDelete && report.usages.length > 0) {
              return false;
            }
            if (row.line > 0) {
              const diskText = await this.backend.readTextFile(row.filePath);
              const lines = diskText.split('\n');
              const idx = row.line - 1;
              if (idx >= 0 && idx < lines.length && lines[idx].includes(row.symbolName)) {
                lines.splice(idx, 1);
                const nextText = lines.join('\n');
                await this.backend.writeTextFile(row.filePath, nextText);
                const activeBuf = this.activeEditorBuffer();
                if (activeBuf?.path === row.filePath) {
                  await this.editorRef()?.reloadBufferContent(activeBuf.id, nextText);
                  this.activeBufferText.set(nextText);
                }
              }
            }
          } catch {
            // If safe-delete check cannot inspect a non-file symbol path, defer to dead-code result.
          }
        }
        return true;
      },
    );

    if (blockedIds.length > 0) {
      this.toastService.show(
        `Removed ${removedIds.length} safe dead-code item(s); ${blockedIds.length} blocked by active references`,
        { severity: 'warning' },
      );
    } else {
      this.toastService.show(`Safely removed ${removedIds.length} unused item(s)`, {
        severity: 'success',
      });
    }
  }

  onAiAgentOpenLocation(loc: AiAgentLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1).then(async () => {
      await this.refreshOpenEditorBuffersForPaths([{ filePath: loc.filePath }]);
    });
  }

  onAiAgentFilesModified(events: readonly AiDiskFileSyncEvent[]): void {
    void this.refreshOpenEditorBuffersForPaths(events);
  }

  private async refreshOpenEditorBuffersForPaths(
    events: readonly AiDiskFileSyncEvent[],
  ): Promise<void> {
    const editor = this.editorRef();
    if (!editor || events.length === 0) {
      return;
    }
    const openBuffers = editor.buffers();
    if (openBuffers.length === 0) {
      return;
    }
    for (const ev of events) {
      const targetNorm = ev.filePath.replace(/\\/g, '/');
      const relNorm = ev.relPath ? ev.relPath.replace(/\\/g, '/') : '';
      const matching = openBuffers.filter((b) => {
        const bp = (b.path ?? '').replace(/\\/g, '/');
        if (!bp) return false;
        return (
          bp === targetNorm ||
          (relNorm.length > 0 && (bp.endsWith(`/${relNorm}`) || bp === relNorm)) ||
          targetNorm.endsWith(`/${bp}`)
        );
      });
      if (matching.length === 0) {
        continue;
      }
      let nextText = ev.content;
      if (nextText === undefined) {
        try {
          nextText = await this.backend.readTextFile(matching[0].path ?? ev.filePath);
        } catch {
          continue;
        }
      }
      for (const buf of matching) {
        await editor.reloadBufferContent(buf.id, nextText);
        if (this.activeEditorBuffer()?.id === buf.id) {
          this.activeBufferText.set(nextText);
        }
      }
    }
  }

  onAiAgentDiffReview(req: AiDiffReviewRequest): void {
    this.openCustomDiff({
      leftLabel: req.leftLabel,
      rightLabel: req.rightLabel,
      leftContent: req.originalContent,
      rightContent: req.proposedContent,
    });
  }

  openAgentSessionsCenter(): void {
    this.ensureBottomTool('agent-sessions');
    const root = this.activeProjectRoot().trim();
    if (root) {
      void this.agentSessionsService.bindWorkspace(root);
    }
  }

  onNewAgentTaskFromEditorSelection(ev: {
    readonly filePath: string;
    readonly line: number;
    readonly selection: string;
  }): void {
    this.openAgentSessionsCenter();
    const snippet = ev.selection.trim();
    this.agentSessionsService.openNewTaskComposer({
      title: `Edit ${ev.filePath.split('/').pop() ?? ev.filePath}:${ev.line}`,
      prompt: snippet
        ? `Update selection in \`${ev.filePath}\` around line ${ev.line}:\n\n\`\`\`\n${snippet}\n\`\`\``
        : `Inspect and improve \`${ev.filePath}\` around line ${ev.line}.`,
      entrySource: 'editorSelection',
    });
  }

  onFixProblemWithAgent(diag: LspDiagnostic): void {
    this.openAgentSessionsCenter();
    const fileLabel = diag.uri.replace(/^file:\/\//i, '');
    const line = diag.range.start.line;
    const codeTag = diag.code ? ` (${diag.code})` : '';
    this.agentSessionsService.openNewTaskComposer({
      title: `Fix ${diag.severity}${codeTag}: ${fileLabel.split('/').pop() ?? fileLabel}:${line}`,
      prompt: `Fix this ${diag.severity} diagnostic${codeTag} in \`${fileLabel}\` at line ${line}:\n${diag.message}`,
      entrySource: 'problems',
    });
  }

  onFixFailedTestWithAgent(node: TestNode): void {
    this.openAgentSessionsCenter();
    const fileInfo = node.filePath ? ` in \`${node.filePath}\`` : '';
    const failureDetail = node.failure?.message
      ? `\n\nFailure output:\n${node.failure.message}`
      : '';
    this.agentSessionsService.openNewTaskComposer({
      title: `Fix failing test: ${node.label}`,
      prompt: `Fix failing test \`${node.fullName}\`${fileInfo}.${failureDetail}`,
      entrySource: 'testExplorer',
    });
  }

  onFixReviewFindingWithAgent(finding: GitBranchReviewFinding): void {
    this.openAgentSessionsCenter();
    const fixNote = finding.suggestedFix ? `\n\nSuggested fix:\n${finding.suggestedFix}` : '';
    this.agentSessionsService.openNewTaskComposer({
      title: `Fix ${finding.severity} ${finding.category}: ${finding.title}`,
      prompt: `Fix code review finding in \`${finding.filePath}:${finding.line}\` (${finding.severity} / ${finding.category}):\n\n${finding.title}\n${finding.message}${fixNote}`,
      entrySource: 'prComment',
    });
  }

  onFixPrCommentWithAgent(ev: {
    readonly prNumber: number;
    readonly prTitle: string;
    readonly comment: {
      readonly id: string;
      readonly author: string;
      readonly body: string;
      readonly filePath?: string | null;
      readonly line?: number | null;
    };
  }): void {
    this.openAgentSessionsCenter();
    const loc = ev.comment.filePath ? ` on \`${ev.comment.filePath}:${ev.comment.line ?? 1}\`` : '';
    this.agentSessionsService.openNewTaskComposer({
      title: `Address PR #${ev.prNumber} comment`,
      prompt: `Address PR #${ev.prNumber} (${ev.prTitle}) review comment by ${ev.comment.author}${loc}:\n\n${ev.comment.body}`,
      entrySource: 'prComment',
    });
  }

  onDelegateTodoToAgent(todo: TodoItem): void {
    this.openAgentSessionsCenter();
    this.agentSessionsService.openNewTaskComposer({
      title: `${todo.tag}: ${todo.text.slice(0, 40) || todo.filePath}`,
      prompt: `Implement ${todo.tag} in \`${todo.filePath}\` at line ${todo.line}:\n${todo.text}`,
      entrySource: 'todoExplorer',
    });
  }

  onOpenManagedSessionInAgentPanel(session: ManagedAgentSession): void {
    this.aiAgentService.openManagedSession(session);
    this.aiAgentInitialTab.set('agent');
    this.ensureRightTool('ai-agent');
  }

  onAgentSessionConflictResolve(ev: AgentSessionConflictEvent): void {
    const firstFile = ev.conflictingFiles[0];
    if (!firstFile) {
      return;
    }
    const repoRoot = ev.workspaceRoot || this.activeProjectRoot();
    if (this.gitBackend.getConflictVersions) {
      void this.gitBackend
        .getConflictVersions(repoRoot, firstFile)
        .then((payload) => {
          this.onGitResolveConflict(payload);
        })
        .catch(() => {
          this.onGitResolveConflict({
            path: firstFile,
            base: '',
            left: '',
            right: '',
          });
        });
    } else {
      this.onGitResolveConflict({
        path: firstFile,
        base: '',
        left: '',
        right: '',
      });
    }
  }

  onAgentSessionGitChanged(): void {
    this.toastService.show('Agent session changes integrated into working branch.', {
      severity: 'success',
    });
  }

  onWebStudioOpenLocation(loc: WebStudioLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onWebStudioOpenHttpRequest(req: WebStudioHttpRequestEvent): void {
    this.ensureRightTool('http');
    const normalizedMethod = req.method.toUpperCase() as HttpMethod;
    this.httpClientService.setMethod(normalizedMethod);
    this.httpClientService.setUrl(req.url);
    this.httpClientService.setRequestName(req.sourceLabel);
    if (req.body !== undefined) {
      this.httpClientService.setBody(req.body);
    }
    for (const header of req.headers ?? []) {
      this.httpClientService.addHeader(header.name, header.value);
    }
    this.lastRunMessage.set(`Loaded ${req.method} ${req.url} in HTTP Client`);
    this.toastService.show(`Opened ${req.method} request in HTTP Client`, {
      detail: req.sourceLabel,
      severity: 'info',
    });
  }

  onProfilerOpenLocation(loc: ProfilerLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onProfilerAttachProcess(proc: AttachProcessItem): void {
    this.ensureBottomTool('debug');
    const attachConfig: LaunchConfiguration = {
      name: `Attach: ${proc.name} (PID ${proc.pid})`,
      type: proc.runtime.toLowerCase().includes('rust') ? 'lldb' : 'node',
      request: 'attach',
      port: proc.debugPort ?? undefined,
      cwd: this.activeProjectRoot(),
      extra: {
        processId: proc.pid,
        pid: proc.pid,
        ...(proc.debugPort !== null && proc.debugPort !== undefined
          ? { port: proc.debugPort }
          : {}),
      },
    };
    this.profilerService.beginAttach(proc);
    void this.debugService.start(attachConfig).then(() => {
      const err = this.debugService.errorMessage();
      const failed = this.debugService.sessionState() === 'error' || err !== null;
      if (failed) {
        const message = err ?? `Failed to attach debugger to ${proc.name} (PID ${proc.pid}).`;
        this.profilerService.reportAttachOutcome(proc.pid, false, message);
        this.toastService.show(`Failed to attach to ${proc.name} (PID ${proc.pid})`, {
          detail: message,
          severity: 'error',
        });
        return;
      }
      const message = `Attached DAP session to PID ${proc.pid} (${proc.name}${proc.debugPort ? ` :${proc.debugPort}` : ''}).`;
      this.profilerService.reportAttachOutcome(proc.pid, true, message);
      this.toastService.show(`Attached debugger to ${proc.name} (PID ${proc.pid})`, {
        detail: proc.runtime,
        severity: 'success',
      });
    });
  }

  onMarketplaceInstalled(ev: { readonly id: string; readonly version: string }): void {
    this.toastService.show(`Installed extension ${ev.id}@${ev.version}`, {
      severity: 'success',
    });
  }

  onMarketplaceSampleCommand(commandId: string): void {
    this.toastService.show(`Registered sandboxed command: ${commandId}`, {
      severity: 'info',
    });
  }

  onRemoteSshTerminal(req: RemoteSshTerminalRequest): void {
    this.executeCommandInTerminal(req.command);
    this.toastService.show(`Opened SSH session: ${req.hostAlias}`, { severity: 'info' });
  }

  onRemotePodShell(req: K8sPodShellRequest): void {
    this.executeCommandInTerminal(req.command);
    this.toastService.show(`Attached shell to pod ${req.podName}`, {
      detail: `${req.context} / ${req.namespace}`,
      severity: 'info',
    });
  }

  onRemoteYamlDiff(req: K8sYamlDiffRequest): void {
    this.openCustomDiff({
      leftLabel: `${req.resourceName} (Live Cluster)`,
      rightLabel: `${req.resourceName} (Dry-Run Proposed)`,
      leftContent: req.liveYaml,
      rightContent: req.proposedYaml,
    });
  }

  onRemoteFileCompare(req: RemoteFileCompareRequest): void {
    this.openCustomDiff({
      leftLabel: `Local: ${basenameOf(req.localPath)}`,
      rightLabel: `${req.hostAlias}:${req.remotePath}`,
      leftContent: req.localContent,
      rightContent: req.remoteContent,
      leftPath: req.localPath,
    });
  }

  onArchOpenLocation(loc: ArchOpenLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.lineNumber, 1);
  }

  onArchRunAffectedTests(ev: ArchRunAffectedTestsEvent): void {
    this.ensureLeftTool('tests');
    if (ev.testFiles.length > 0) {
      void this.testRunnerService.notifyFilesChanged(ev.testFiles);
    } else {
      void this.testRunnerService.runAll();
    }
    this.toastService.show(
      `Running ${ev.testFiles.length} impacted test suite(s) for ${ev.targetNodeId}`,
      { severity: 'info' },
    );
  }

  onCollabOpenLocation(loc: CollabOpenLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.lineNumber, 1);
  }

  onCollabFollowChanged(ev: CollabFollowChangedEvent): void {
    if (ev.filePath && ev.lineNumber) {
      void this.openFileInEditor(ev.filePath, ev.lineNumber, 1);
    }
    if (ev.participantName) {
      this.toastService.show(`Following ${ev.participantName}`, { severity: 'info' });
    }
  }

  private openTerminalInDirectory(targetDir: string): void {
    this.ensureBottomTool('terminal');
    const dir = targetDir.trim() || this.activeProjectRoot();
    const run = (shell: ShellConsoleHandle) => {
      void shell.openNewTabInCwd(dir);
    };
    this.whenShellReady(run);
  }

  private resolveDirectoryForPath(rawPath: string): string {
    const trimmed = rawPath.trim();
    if (!trimmed) {
      return this.activeProjectRoot();
    }
    const row = this.explorerService.visibleRows().find((r) => r.node.path === trimmed);
    if (row) {
      return row.node.isDir ? row.node.path : this.parentDirectoryOf(row.node.path);
    }
    const base = basenameOf(trimmed);
    if (base.includes('.') && !base.startsWith('.')) {
      return this.parentDirectoryOf(trimmed) || this.activeProjectRoot();
    }
    return trimmed;
  }

  /**
   * Runs `command` in the terminal tool window. The success toast is only shown once the
   * command has really been handed to a shell session; a rejected spawn (for example in
   * Restricted Mode) is reported instead of being swallowed.
   */
  private executeCommandInTerminal(
    command: string,
    cwd?: string,
    options?: { readonly announce?: string; readonly reveal?: boolean },
  ): void {
    if (options?.reveal !== false || !this.shellRef()) {
      this.ensureBottomTool('terminal');
    }
    this.lastRunMessage.set(`Starting: ${command}`);
    const targetCwd = cwd ?? this.activeProjectRoot();
    this.whenShellReady((shell) => {
      shell.runCommandInActiveTab(command, targetCwd).then(
        () => {
          this.lastRunMessage.set(`Running: ${command}`);
          if (options?.announce) {
            this.toastService.show(options.announce, {
              detail: options.announce.includes(command) ? undefined : command,
              severity: 'info',
              durationMs: 2500,
            });
          }
        },
        (err: unknown) => this.reportTerminalRunFailure(command, err),
      );
    });
  }

  /** Runs `action` with the shell console, waiting for the lazily loaded terminal if needed. */
  private whenShellReady(action: (shell: ShellConsoleHandle) => void): void {
    const current = this.shellRef();
    if (current) {
      action(current);
      return;
    }
    const earlier = this.pendingShellAction();
    this.pendingShellAction.set(
      earlier
        ? (shell) => {
            earlier(shell);
            action(shell);
          }
        : action,
    );
  }

  private reportTerminalRunFailure(command: string, err: unknown): void {
    const message = describeBackendError(err);
    if (isRestrictedModeError(err)) {
      this.lastRunMessage.set(`Blocked by Restricted Mode: ${command}`);
      this.toastService.show(`Restricted Mode: "${command}" was not started`, {
        detail: 'Trust this folder in the Security Center (now open on the left) to run scripts.',
        severity: 'warning',
        durationMs: 10000,
      });
      this.openSecuritySection('trust-security');
      return;
    }
    this.lastRunMessage.set(`Failed to start: ${command}`);
    this.toastService.show(`Could not start "${command}"`, {
      detail: message || 'The terminal session could not be started.',
      severity: 'error',
      durationMs: 10000,
    });
  }

  startDockResize(event: PointerEvent, target: 'left' | 'right' | 'bottom'): void {
    event.preventDefault();
    const sash = event.currentTarget as HTMLElement | null;
    sash?.classList.add('dragging');
    const startX = event.clientX;
    const startY = event.clientY;
    const startSize =
      target === 'left'
        ? this.layoutService.leftDock().sizePx
        : target === 'right'
          ? this.layoutService.rightDock().sizePx
          : this.layoutService.bottomDock().heightPx;
    const prevUserSelect = document.body.style.userSelect;
    const prevCursor = document.body.style.cursor;
    document.body.style.userSelect = 'none';
    document.body.style.cursor = target === 'bottom' ? 'row-resize' : 'col-resize';

    const uiZoom = this.themeService.uiZoom();
    const onMove = (moveEvent: PointerEvent) => {
      if (target === 'left') {
        this.layoutService.resizeSideDock(
          'left',
          computeZoomAdjustedDockSize(startSize, moveEvent.clientX - startX, uiZoom),
        );
      } else if (target === 'right') {
        this.layoutService.resizeSideDock(
          'right',
          computeZoomAdjustedDockSize(startSize, startX - moveEvent.clientX, uiZoom),
        );
      } else {
        this.layoutService.resizeBottomDock(
          computeZoomAdjustedDockSize(startSize, startY - moveEvent.clientY, uiZoom),
        );
      }
    };

    const onUp = () => {
      sash?.classList.remove('dragging');
      document.body.style.userSelect = prevUserSelect;
      document.body.style.cursor = prevCursor;
      window.removeEventListener('pointermove', onMove);
      window.removeEventListener('pointerup', onUp);
      window.removeEventListener('pointercancel', onUp);
    };

    window.addEventListener('pointermove', onMove);
    window.addEventListener('pointerup', onUp);
    window.addEventListener('pointercancel', onUp);
  }

  onDockSashKeydown(event: KeyboardEvent, target: 'left' | 'right' | 'bottom'): void {
    const step = event.shiftKey ? 40 : 16;
    if (target === 'left') {
      if (event.key === 'ArrowLeft') {
        event.preventDefault();
        this.layoutService.resizeSideDock('left', this.layoutService.leftDock().sizePx - step);
      } else if (event.key === 'ArrowRight') {
        event.preventDefault();
        this.layoutService.resizeSideDock('left', this.layoutService.leftDock().sizePx + step);
      }
    } else if (target === 'right') {
      if (event.key === 'ArrowLeft') {
        event.preventDefault();
        this.layoutService.resizeSideDock('right', this.layoutService.rightDock().sizePx + step);
      } else if (event.key === 'ArrowRight') {
        event.preventDefault();
        this.layoutService.resizeSideDock('right', this.layoutService.rightDock().sizePx - step);
      }
    } else {
      if (event.key === 'ArrowUp') {
        event.preventDefault();
        this.layoutService.resizeBottomDock(this.layoutService.bottomDock().heightPx + step);
      } else if (event.key === 'ArrowDown') {
        event.preventDefault();
        this.layoutService.resizeBottomDock(this.layoutService.bottomDock().heightPx - step);
      }
    }
  }

  onFileContextMenu(event: MouseEvent, file: EditorFileTab): void {
    event.preventDefault();
    this.contextMenu.openAt(
      event.clientX,
      event.clientY,
      [
        { id: 'open', label: 'Open in Editor', action: () => this.selectFile(file.id) },
        {
          id: 'split',
          label: 'Split Right',
          shortcut: 'Cmd+\\',
          action: () => {
            this.layoutService.splitPane(this.layoutService.activePaneId(), 'horizontal');
            void this.editorRef()?.openSplit('horizontal');
            this.toastService.show(`Split editor pane for ${file.name}`, { severity: 'info' });
          },
        },
        {
          id: 'copy-path',
          label: 'Copy Path',
          shortcut: 'Shift+Cmd+C',
          separatorBefore: true,
          action: () => {
            if (typeof navigator !== 'undefined' && navigator.clipboard) {
              void navigator.clipboard.writeText(file.path);
            }
            this.toastService.show('Copied path', { detail: file.path, severity: 'success' });
          },
        },
      ],
      `Actions for ${file.name}`,
    );
  }

  onBreadcrumbSelect(segment: BreadcrumbSegment): void {
    const segments = this.breadcrumbSegments();
    const idx = segments.findIndex((s) => s.id === segment.id);
    if (idx >= 0) {
      const prefix = segments
        .slice(0, idx + 1)
        .map((s) => s.label)
        .join('/');
      const raw = this.activeFileDisplayPath();
      const targetPath = raw.startsWith('/') ? `/${prefix}` : prefix;
      this.ensureLeftTool('project');
      void this.explorerService.revealPath(targetPath);
      this.lastRunMessage.set(`Revealed ${segment.label} in Project Explorer`);
      return;
    }
    this.ensureLeftTool('project');
  }

  onRunConfigChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.activeRunConfig.set(target.value);
  }

  /** Editor gutter run button: runs the script next to the `package.json` being edited. */
  runScriptFromEditor(scriptName: string): void {
    const path = this.activeFileDisplayPath();
    const isManifest = basenameOf(path) === 'package.json' && /[\\/]/.test(path);
    this.runScript(scriptName, isManifest ? this.parentDirectoryOf(path) : undefined);
  }

  debugScriptFromEditor(scriptName: string): void {
    const path = this.activeFileDisplayPath();
    const isManifest = basenameOf(path) === 'package.json' && /[\\/]/.test(path);
    const cwd = (isManifest ? this.parentDirectoryOf(path) : undefined) || this.activeProjectRoot();
    this.ensureBottomTool('debug');
    void this.debugService.debugNpmScript(
      scriptName,
      cwd,
      this.packagesService.packageManager() || 'pnpm',
    );
    this.lastRunMessage.set(`Debugging script: ${scriptName}`);
  }

  debugTestFromEditor(ev: {
    readonly filePath: string;
    readonly line: number;
    readonly testName: string;
  }): void {
    this.ensureBottomTool('debug');
    void this.debugService.debugTest(ev.filePath, ev.testName, undefined, this.activeProjectRoot());
    this.lastRunMessage.set(`Debugging test: ${ev.testName}`);
  }

  debugCurrentFile(): void {
    const filePath = this.activeFileDisplayPath();
    if (!filePath) {
      this.toastService.show('Open a source file to debug.', { severity: 'warning' });
      return;
    }
    this.ensureBottomTool('debug');
    void this.debugService.debugCurrentFile(filePath, this.activeProjectRoot());
    this.lastRunMessage.set(`Debugging ${filePath}`);
  }

  runScript(scriptName: string, cwd?: string): void {
    const trimmed = scriptName.trim();
    if (!trimmed) {
      return;
    }
    const committed = this.settingsStore.committed();
    if (committed.buildDeployment.autoSaveBeforeRun && this.hasDirtyBuffers()) {
      void this.saveAllBuffers();
    }
    const pm =
      this.packagesService.packages().length > 0
        ? this.packagesService.packageManager()
        : committed.languagesAndTools.packageManager;
    const cmd = pm === 'npm' ? `npm run ${trimmed}` : `${pm} ${trimmed}`;
    this.executeCommandInTerminal(cmd, cwd || this.activeProjectRoot(), {
      announce: `Running ${cmd}`,
      reveal: committed.buildDeployment.openRunToolWindowOnStart,
    });
  }

  launchAiAgent(profile: ShellProfile): void {
    this.ensureBottomTool('terminal');
    setTimeout(() => {
      void this.shellRef()?.launchProfileById(profile.id, this.activeProjectRoot());
    }, 50);
    this.lastRunMessage.set(`AI Agent profile selected: ${profile.label} (${profile.command})`);
  }

  onIdeThemeChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.themeService.setIdeTheme(target.value, { linkEditor: true });
  }

  onEditorSchemeChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.themeService.setEditorScheme(target.value);
  }

  onSyncOsToggle(event: Event): void {
    this.themeService.setSyncWithOs((event.target as HTMLInputElement).checked);
  }

  onLinkThemeToggle(event: Event): void {
    this.themeService.setLinkEditorToIdeTheme((event.target as HTMLInputElement).checked);
  }

  onCompactToggle(event: Event): void {
    this.themeService.setCompactMode((event.target as HTMLInputElement).checked);
  }

  onZoomChange(event: Event): void {
    this.themeService.setUiZoom(Number((event.target as HTMLInputElement).value));
  }

  onFontSizeChange(event: Event): void {
    this.themeService.setCustomUiFontSize(Number((event.target as HTMLInputElement).value));
  }

  onAltToolWindowToggle(event: Event): void {
    this.themeService.setDifferentToolWindowBackground((event.target as HTMLInputElement).checked);
  }

  onProjectToolbarToggle(event: Event): void {
    this.themeService.setUseProjectColorsInMainToolbar((event.target as HTMLInputElement).checked);
  }

  onContrastScrollbarsToggle(event: Event): void {
    this.themeService.setUseContrastScrollbars((event.target as HTMLInputElement).checked);
  }

  onCvdToggle(event: Event): void {
    this.themeService.setColorVisionDeficiency((event.target as HTMLInputElement).checked);
  }

  readonly activeFocusRegionIndex = signal<number>(0);

  cycleWorkbenchFocus(event: Event): void {
    event.preventDefault();
    const candidates = Array.from(
      document.querySelectorAll<HTMLElement>(
        'header[role="banner"], dc-workbench-left-dock, main, dc-workbench-bottom-dock, dc-workbench-right-dock, footer[role="contentinfo"]',
      ),
    );
    const regions = candidates.filter((el) => {
      if (el.hidden || el.getAttribute('aria-hidden') === 'true') {
        return false;
      }
      const focusable = el.querySelector<HTMLElement>(
        'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex="0"], [role="tab"]',
      );
      return focusable !== null;
    });
    if (regions.length === 0) {
      return;
    }
    const activeEl = document.activeElement;
    const currentIdx = regions.findIndex((r) => activeEl !== null && r.contains(activeEl));
    const nextIdx =
      currentIdx >= 0
        ? (currentIdx + 1) % regions.length
        : (this.activeFocusRegionIndex() + 1) % regions.length;
    this.activeFocusRegionIndex.set(nextIdx);
    const target = regions[nextIdx];
    const focusable = target.querySelector<HTMLElement>(
      'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex="0"], [role="tab"]',
    );
    (focusable ?? target).focus();
  }

  private lastSyncedTabConfig: string | null = null;

  openSettings(page: SettingsPageId = 'appearance'): void {
    this.settingsInitialPage.set(page);
    this.settingsOpen.set(true);
  }

  onSettingsApplied(doc: IdeSettingsDocument): void {
    const eg = doc.editorGeneral;
    const key = `${eg.tabSize}:${eg.insertSpaces}`;
    if (this.lastSyncedTabConfig !== key) {
      this.lastSyncedTabConfig = key;
      void this.editorRef()?.setActiveTabSize(eg.tabSize, !eg.insertSpaces);
    }
  }

  closeSettings(): void {
    this.settingsOpen.set(false);
  }

  cancelCloseWindow(): void {
    this.pendingUnsavedAction.set(null);
    this.unsavedCloseModalOpen.set(false);
  }

  async saveAllAndCloseWindow(): Promise<void> {
    const pending = this.pendingUnsavedAction() ?? { kind: 'closeWindow' as const };
    try {
      await this.editorRef()?.saveAllBuffers();
      this.pendingUnsavedAction.set(null);
      this.unsavedCloseModalOpen.set(false);
      await this.backend.setUnsavedChangesState(false);
      if (pending.kind === 'switchProject') {
        await this.performProjectSwitch(pending.path);
      } else {
        await this.backend.confirmCloseWindow();
      }
    } catch (err) {
      this.toastService.show('Failed to save all modified files', {
        detail: err instanceof Error ? err.message : String(err),
        severity: 'error',
      });
    }
  }

  async discardChangesAndCloseWindow(): Promise<void> {
    const pending = this.pendingUnsavedAction() ?? { kind: 'closeWindow' as const };
    this.pendingUnsavedAction.set(null);
    this.unsavedCloseModalOpen.set(false);
    await this.backend.setUnsavedChangesState(false);
    if (pending.kind === 'switchProject') {
      await this.performProjectSwitch(pending.path);
    } else {
      await this.backend.confirmCloseWindow();
    }
  }
}

export function quoteShellArg(arg: string): string {
  if (/^[A-Za-z0-9_./:@%+=,-]+$/.test(arg)) {
    return arg;
  }
  return `'${arg.replace(/'/g, `'\\''`)}'`;
}

export function buildRunFileCommand(
  filePath: string,
): { readonly command: string } | { readonly error: string } {
  const trimmed = filePath.trim();
  if (!trimmed) {
    return { error: 'Cannot run an empty file path.' };
  }
  const lower = trimmed.toLowerCase();
  const quoted = quoteShellArg(trimmed);
  if (lower.endsWith('.js') || lower.endsWith('.mjs') || lower.endsWith('.cjs')) {
    return { command: `node ${quoted}` };
  }
  if (lower.endsWith('.ts') || lower.endsWith('.mts') || lower.endsWith('.cts')) {
    return { command: `npx tsx ${quoted}` };
  }
  if (lower.endsWith('.sh') || lower.endsWith('.bash') || lower.endsWith('.zsh')) {
    return { command: `sh ${quoted}` };
  }
  if (lower.endsWith('.py')) {
    return { command: `python3 ${quoted}` };
  }
  if (lower.endsWith('.rs')) {
    return { command: 'cargo run' };
  }
  return { error: `No default runner configured for "${basenameOf(trimmed)}".` };
}

export function computeZoomAdjustedDockSize(
  startSizePx: number,
  pointerDeltaPx: number,
  uiZoomPercent: number,
): number {
  const zoomFactor = Number.isFinite(uiZoomPercent) && uiZoomPercent > 0 ? uiZoomPercent / 100 : 1;
  return Math.round(startSizePx + pointerDeltaPx / zoomFactor);
}

function mapLspDocumentSymbolKind(kind: number): SymbolKind {
  switch (kind) {
    case 2:
    case 3:
      return 'module';
    case 5:
      return 'class';
    case 6:
    case 9:
      return 'method';
    case 7:
      return 'property';
    case 8:
      return 'field';
    case 10:
      return 'enum';
    case 11:
      return 'interface';
    case 12:
      return 'function';
    case 13:
      return 'variable';
    case 14:
      return 'constant';
    case 23:
      return 'struct';
    default:
      return 'function';
  }
}

function mapLspDocSymbolToStructure(sym: LspDocumentSymbol): StructureSymbol {
  return {
    kind: mapLspDocumentSymbolKind(sym.kind),
    name: sym.name,
    signature: sym.detail ?? null,
    startLine: sym.range.start.line,
    endLine: sym.range.end.line,
    children: sym.children.map(mapLspDocSymbolToStructure),
  };
}
