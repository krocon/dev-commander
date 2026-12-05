import {
  ConflictResolution,
  DEFAULT_DIR_COMPARE_OPTIONS,
  DiffBackendApi,
  DiffHunk,
  DiffOptions,
  DirCompareOptions,
  DirDiffEntry,
  DirDiffFilter,
  FileComparePair,
  FullDiffResult,
  InMemoryDiffBackend,
  MergeResult,
} from '@dev-commander/file-compare';
import {
  BlameLine,
  BranchRef,
  CommitDetail,
  CommitFilter,
  CommitGraphRow,
  GitBackendApi,
  GitChangelistState,
  GitConflictThreeWayPayload,
  GitFileDiffPair,
  GitHunkPatchRequest,
  GitInteractiveRebaseResult,
  GitPullRequestDetail,
  GitPullRequestSummary,
  GitRebasePlanItem,
  GitStatusSummary,
  GutterDiffHunk,
  InMemoryGitBackend,
  MergeBranchResult,
  PrMergeStrategy,
  RemoteInfo,
  ResetMode,
  StashEntry,
  WorkingTreeFile,
  WorktreeInfo,
} from '@dev-commander/git-browser';
import {
  AgentApprovalPolicy,
  AiAgentBackendApi,
  AiBackendApi,
  AiReviewFindingItem,
  AiReviewScope,
  AiSendChatRequest,
  AiStreamChunk,
  ApiExplorerEndpoint,
  ApiProviderConfig,
  ArchLevel,
  ArchitectureBackendApi,
  AttachProcessItem,
  BackendAgentCheckpoint,
  BackendAgentEvent,
  BackendAiChangeSet,
  BackendArchGraphReport,
  BackendArchImpactReport,
  BackendArchRulesCheckResult,
  BackendCdpEvalResult,
  BackendCpuProfileReport,
  BackendDevToolsSnapshot,
  BackendDiffFlameNode,
  BackendFullTextQueryHit,
  BackendHeapSnapshotReport,
  BackendIdeSelfProfileReport,
  BackendIndexProgressEvent,
  BackendIndexStats,
  BackendNativeProfilerTool,
  BackendProfileStoreState,
  BackendSymbolQueryHit,
  BackupGenerationItem,
  BookmarkEntry,
  BreakpointSpec,
  BuildSystemKind,
  BuildTargetRow,
  CdpTargetDescriptor,
  CloneGroupRow,
  CodeAnalysisBackendApi,
  CodeMetricRow,
  CollabBackendApi,
  CollabBackendEvent,
  CollabBackendSnapshot,
  CollabChatEntry,
  CollabColorToken,
  CollabParticipant,
  CollabPendingRequest,
  CollabRole,
  DeadCodeRow,
  DependencyAuditBackendResult,
  DevContainerItem,
  DevContainerTemplateKind,
  DevToolsConsoleLevel,
  DevToolsConsoleRow,
  DevToolsDomNode,
  DevToolsNetworkRow,
  DiscoveredEnvProfileBackend,
  HelmReleaseRow,
  HeapDeltaEntry,
  IdeProfileItem,
  ImportedSnippet,
  ImportedThemeTokens,
  InstalledExtLock,
  K8sPortForwardEntry,
  K8sSecretRow,
  K8sWorkloadRow,
  KubeContextOption,
  LayoutPresetItem,
  ListeningPortItem,
  LocalFolderInstallPreview,
  LogEntryItem,
  LogLevel,
  LogSubsystem,
  MarketplaceBackendApi,
  MarketplaceCategory,
  MarketplaceListingItem,
  MarketplaceSortKind,
  MigrationImportReport,
  MigrationPasteKind,
  PreviewServerHandle,
  ProcessSnapshotRow,
  ProcessSubsystem,
  ProductivityBackendApi,
  ProfilerBackendApi,
  RecoveryBufferItem,
  RemoteK8sBackendApi,
  SafeDeleteCheckResult,
  SafeMovePreview,
  SandboxDemoResult,
  SandboxSecurityAttackKind,
  ScratchFileEntry,
  ScratchLanguage,
  SecretAlertItem,
  SecurityCenterBackendApi,
  SecuritySeverity,
  SftpRemoteEntry,
  SshHostItem,
  SshTunnelItem,
  SsrMatchEntry,
  TimelineEntry,
  TodoItem,
  TodoTag,
  VulnerabilityRow,
  WebStudioBackendApi,
  WorkbenchServicesBackendApi,
  WorkspaceTaskGroup,
  WorkspaceTaskItem,
  WorkspaceTaskSource,
  BrowserAiBackendFake,
  BrowserDatabaseBackendFake,
  BrowserDebugBackendFake,
  BrowserDockerBackendFake,
  BrowserExtensionsFake,
  BrowserHttpClientFake,
  BrowserLspBackendFake,
  BrowserTestBackendFake,
  BrowserWorkspaceBackendFake,
  BrowserWorkspacePackagesApiFake,
  BrowserWorkspaceSearchFake,
  buildEffectiveHeaders,
  CliAgentProfile,
  CodeSnippetLanguage,
  ComposeAction,
  ComposeProject,
  ConnectionConfig,
  ConnectionTestResult,
  ContainerAction,
  ContainerInfo,
  ContainerRunRequest,
  ContainerStats,
  ContextBundle,
  CoverageReport,
  createEmptyAuthConfig,
  DaemonStatus,
  DatabaseBackendApi,
  DatabaseSchema,
  DebugBackendApi,
  DebugConsoleEntry,
  DebugControlAction,
  DebugEvaluateContext,
  DebugEvent,
  DebugScope,
  DebugSessionSnapshot,
  DebugVariable,
  DeleteResult,
  DetectedDebugAdapter,
  DirectoryMark,
  DockerBackendApi,
  DockerStreamEvent,
  ExplainPlanResult,
  ExportFormat,
  ExtensionsBackendApi,
  FileContextSnippet,
  FrameworkGeneratorKind,
  GeneratedFile,
  HistorySnapshot,
  HttpBodyMode,
  HttpClientBackendApi,
  HttpDocument,
  HttpEnvConfig,
  HttpEnvironment,
  HttpExecutionOptions,
  HttpHistoryEntry,
  HttpRequestBlock,
  HttpRequestDraft,
  HttpResponseData,
  ImageInfo,
  InlineCodeProposal,
  InlineCodeRequest,
  InlineDebugValue,
  InlineUpdatePreview,
  InstalledExtension,
  LaunchConfiguration,
  LiveAgentRunResult,
  LiveTestingPlan,
  LspBackendApi,
  LspCodeAction,
  LspCodeLens,
  LspCompletionItem,
  LspDecodedSemanticToken,
  LspDiagnostic,
  LspEvent,
  LspHover,
  LspInlayHint,
  LspLocation,
  LspPosition,
  LspPrepareRenameResult,
  LspRange,
  LspServerKind,
  LspServerStatus,
  LspSignatureHelp,
  LspTextEdit,
  LspWorkspaceEdit,
  McpIdeToolDescriptor,
  McpResourceContent,
  McpResourceInfo,
  McpServerConfig,
  McpServerStatus,
  McpToolCallResult,
  McpToolInfo,
  MigrationPreviewItem,
  NetworkInfo,
  ProjectMetadata,
  ProjectTreeNode,
  QueryResult,
  RegistryConfig,
  RegistryRepository,
  RegistryTag,
  ReplacePreviewItem,
  ReplaceSummary,
  RunConfiguration,
  RustRunnableTarget,
  SqlCellValue,
  SqlDialect,
  SqlQueryOptions,
  TestBackendApi,
  TestDiscoveryResult,
  TestNode,
  TestRunExecutionResult,
  TestRunRequest,
  TestRunStreamEvent,
  VolumeInfo,
  WatchEvaluationResult,
  WorkspaceBackendApi,
  WorkspaceFileEntry,
  WorkspaceLaunchConfigs,
  WorkspacePackagesApi,
  WorkspacePackagesReport,
  WorkspaceSearchApi,
  WorkspaceSearchHit,
  WorkspaceSearchOptions,
  WorkspaceSearchStats,
  WorkspaceState,
} from '@dev-commander/ide-workbench';
import {
  CustomProfileSpec,
  InMemoryShellBackend,
  ShellBackendApi,
  ShellOutputChunk,
  ShellProfile,
  ShellSessionInfo,
  ShellSignal,
  SpawnShellRequest,
} from '@dev-commander/shell-console';
import {
  BracketColorSpan,
  BufferSummary,
  CreateBufferOptions,
  DecorationItem,
  EditOperation,
  EditorBackendApi,
  EditorPosition,
  EditorViewId,
  EncodingKind,
  FoldRange,
  InMemoryEditorBackend,
  IndentStyle,
  LanguageId,
  LineEnding,
  MoveDirection,
  MoveGranularity,
  SearchMatch,
  SearchOptions,
  SelectionCopyPayload,
  StickyLine,
  StructureSymbol,
  ViewportFrame,
} from '@dev-commander/super-editor';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from './ipc';

function normalizeSlashes(path: string): string {
  return path.replace(/\\/g, '/');
}

function joinPath(base: string, rel: string): string {
  const cleanBase = normalizeSlashes(base).replace(/\/+$/, '');
  const cleanRel = normalizeSlashes(rel).replace(/^\/+/, '');
  return `${cleanBase}/${cleanRel}`;
}

class TauriWorkspaceBackend implements WorkspaceBackendApi {
  private lastActiveRoot = '';

  async loadWorkspaceState(): Promise<WorkspaceState> {
    const state = await invokeCommand<WorkspaceState>('load_workspace_state');
    const active =
      state.openProjects.find((p) => p.id === state.activeProjectId) ?? state.openProjects[0];
    if (active) {
      this.lastActiveRoot = active.rootPath;
    }
    return state;
  }

  async openProject(rootPath: string): Promise<ProjectMetadata> {
    const state = await invokeCommand<WorkspaceState>('open_project', {
      rootPath,
      attach: false,
    });
    const active =
      state.openProjects.find((p) => p.id === state.activeProjectId) ?? state.openProjects[0];
    if (!active) {
      throw new Error(`Failed to open project at ${rootPath}`);
    }
    this.lastActiveRoot = active.rootPath;
    return active;
  }

  async attachProject(rootPath: string): Promise<ProjectMetadata> {
    const state = await invokeCommand<WorkspaceState>('open_project', {
      rootPath,
      attach: true,
    });
    const match =
      state.openProjects.find((p) => normalizeSlashes(p.rootPath) === normalizeSlashes(rootPath)) ??
      state.openProjects[state.openProjects.length - 1];
    if (!match) {
      throw new Error(`Failed to attach project at ${rootPath}`);
    }
    this.lastActiveRoot = match.rootPath;
    return match;
  }

  async closeProject(projectId: string): Promise<boolean> {
    await invokeCommand<WorkspaceState>('close_project', { projectId });
    return true;
  }

  async closeOtherProjects(keepProjectId: string): Promise<number> {
    const before = await this.loadWorkspaceState();
    await invokeCommand<WorkspaceState>('close_other_projects', { keepProjectId });
    return Math.max(0, before.openProjects.length - 1);
  }

  async closeAllProjects(): Promise<number> {
    const before = await this.loadWorkspaceState();
    await invokeCommand<WorkspaceState>('close_all_projects');
    return before.openProjects.length;
  }

  async renameProject(projectId: string, newName: string): Promise<ProjectMetadata> {
    const state = await invokeCommand<WorkspaceState>('rename_project', { projectId, newName });
    const found = state.openProjects.find((p) => p.id === projectId) ?? state.openProjects[0];
    if (!found) {
      throw new Error(`Project ${projectId} not found`);
    }
    return found;
  }

  async markDirectory(
    projectId: string,
    relativeDir: string,
    mark: DirectoryMark | null,
  ): Promise<ProjectMetadata> {
    const state = await invokeCommand<WorkspaceState>('mark_directory', {
      projectId,
      relPath: relativeDir,
      mark,
    });
    const found = state.openProjects.find((p) => p.id === projectId) ?? state.openProjects[0];
    if (!found) {
      throw new Error(`Project ${projectId} not found`);
    }
    return found;
  }

  async readDirectoryTreeNode(
    projectRoot: string,
    dirPath: string,
    marks: Readonly<Record<string, DirectoryMark>>,
  ): Promise<readonly ProjectTreeNode[]> {
    this.lastActiveRoot = projectRoot;
    return invokeCommand<ProjectTreeNode[]>('read_directory_tree', {
      projectRoot,
      dirPath,
      marks,
    });
  }

  async createFile(path: string, content?: string): Promise<void> {
    await invokeCommand<void>('create_fs_entry', { path, isDir: false });
    if (content && content.length > 0) {
      await invokeCommand<void>('write_text_file', { path, content });
    }
  }

  async createDirectory(path: string): Promise<void> {
    await invokeCommand<void>('create_fs_entry', { path, isDir: true });
  }

  async renameEntry(from: string, to: string): Promise<void> {
    await invokeCommand<void>('rename_fs_entry', { from, to });
  }

  async copyEntry(from: string, to: string): Promise<void> {
    await invokeCommand<void>('copy_fs_entry', { from, to });
  }

  async moveEntry(from: string, to: string): Promise<void> {
    await invokeCommand<void>('move_fs_entry', { from, to });
  }

  async deleteEntry(path: string, permanent: boolean): Promise<DeleteResult> {
    return invokeCommand<DeleteResult>('delete_fs_entry', {
      path,
      workspaceRoot: this.lastActiveRoot || path,
      permanent,
    });
  }

  async copyPathReference(projectRoot: string, targetPath: string, line?: number): Promise<string> {
    const normRoot = normalizeSlashes(projectRoot).replace(/\/+$/, '');
    const normTarget = normalizeSlashes(targetPath);
    const rel = normTarget.startsWith(`${normRoot}/`)
      ? normTarget.slice(normRoot.length + 1)
      : normTarget;
    return line ? `${rel}:${line}` : rel;
  }

  async listHistorySnapshots(filePath: string): Promise<readonly HistorySnapshot[]> {
    return invokeCommand<HistorySnapshot[]>('list_local_history', { filePath });
  }

  async readHistorySnapshotContent(snapshotId: string): Promise<string> {
    return invokeCommand<string>('read_history_snapshot', { snapshotId });
  }

  async restoreHistorySnapshot(snapshotId: string, targetPath: string): Promise<HistorySnapshot> {
    return invokeCommand<HistorySnapshot>('restore_local_history', { snapshotId, targetPath });
  }
}

interface FrameWindowPayload {
  readonly firstLine: number;
  readonly visibleRows: number;
  readonly firstCol: number;
  readonly visibleCols: number;
  readonly viewId: EditorViewId;
}

/**
 * Direct Tauri IPC implementation of `EditorBackendApi` backed by Rust `crates/dc-editor-core`
 * (`ropey` Rope buffers, incremental syntax lexing, folding, multi-caret ops, and atomic saves).
 * Never transfers full documents on keystrokes — only bounded `O(visibleRows * visibleCols)` frames.
 */
export class TauriEditorBackend implements EditorBackendApi {
  private readonly windows = new Map<string, FrameWindowPayload>();

  private windowKey(bufferId: string, viewId: EditorViewId): string {
    return `${bufferId}::${viewId}`;
  }

  private getWindow(bufferId: string, viewId: EditorViewId = 'primary'): FrameWindowPayload {
    return (
      this.windows.get(this.windowKey(bufferId, viewId)) ?? {
        firstLine: 1,
        visibleRows: 60,
        firstCol: 0,
        visibleCols: 240,
        viewId,
      }
    );
  }

  async listBuffers(): Promise<BufferSummary[]> {
    return invokeCommand<BufferSummary[]>('editor_list_buffers');
  }

  async createBuffer(options: CreateBufferOptions): Promise<BufferSummary> {
    return invokeCommand<BufferSummary>('editor_create_buffer', {
      title: options.title,
      path: options.path ?? null,
      text: options.text ?? '',
      language: options.language ?? null,
      readOnly: options.readOnly ?? false,
    });
  }

  async openBuffer(path: string, initialText?: string): Promise<BufferSummary> {
    return invokeCommand<BufferSummary>('editor_open_file', {
      path,
      initialText: initialText ?? null,
    });
  }

  async closeBuffer(bufferId: string): Promise<void> {
    this.windows.delete(this.windowKey(bufferId, 'primary'));
    this.windows.delete(this.windowKey(bufferId, 'secondary'));
    await invokeCommand<void>('editor_close_buffer', { bufferId });
  }

  async saveBuffer(bufferId: string, targetPath?: string): Promise<BufferSummary> {
    return invokeCommand<BufferSummary>('editor_save_file', {
      bufferId,
      targetPath: targetPath ?? null,
      configDir: null,
    });
  }

  async reloadBuffer(bufferId: string, diskText?: string): Promise<BufferSummary> {
    return invokeCommand<BufferSummary>('editor_reload_buffer', {
      bufferId,
      diskText: diskText ?? null,
    });
  }

  async getBufferText(bufferId: string): Promise<string> {
    return invokeCommand<string>('editor_get_text', { bufferId });
  }

  async getViewportFrame(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
    firstCol = 0,
    visibleCols = 240,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const window: FrameWindowPayload = {
      firstLine: Math.max(1, firstLine),
      visibleRows: Math.max(1, visibleRows),
      firstCol: Math.max(0, firstCol),
      visibleCols: Math.max(16, visibleCols),
      viewId,
    };
    this.windows.set(this.windowKey(bufferId, viewId), window);
    return invokeCommand<ViewportFrame>('editor_get_frame', {
      bufferId,
      firstLine: window.firstLine,
      visibleRows: window.visibleRows,
      firstCol: window.firstCol,
      visibleCols: window.visibleCols,
      viewId,
    });
  }

  async insertText(
    bufferId: string,
    text: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'insertText', text },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async insertWithAutoClose(
    bufferId: string,
    ch: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'insertWithAutoClose', ch },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async insertNewline(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'insertNewline' },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async deleteBackward(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'deleteBackward' },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async deleteForward(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'deleteForward' },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async setCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_caret', {
      bufferId,
      position,
      window: this.getWindow(bufferId, viewId),
    });
  }

  async addCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'addCaret', position },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async toggleCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'toggleCaret', position },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async setSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'setSelection', anchor, head },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async setBlockSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'setBlockSelection', anchor, head },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async clearSecondaryCarets(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'clearSecondaryCarets' },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async undoCursor(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'undoCursor' },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async moveCarets(
    bufferId: string,
    direction: MoveDirection,
    granularity: MoveGranularity,
    extend = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'moveCarets', direction, granularity, extend },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async getSelectedText(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<SelectionCopyPayload> {
    return invokeCommand<SelectionCopyPayload>('editor_get_selected_text', {
      bufferId,
      viewId,
    });
  }

  async cutSelection(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<SelectionCopyPayload & { readonly frame: ViewportFrame }> {
    return invokeCommand<SelectionCopyPayload & { readonly frame: ViewportFrame }>(
      'editor_cut_selection',
      {
        bufferId,
        window: this.getWindow(bufferId, viewId),
      },
    );
  }

  async pasteText(
    bufferId: string,
    text: string,
    wholeLine = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'pasteText', text, wholeLine },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async moveSelectedText(
    bufferId: string,
    targetPos: EditorPosition,
    copyOnly = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'moveSelectedText', target: targetPos, copyOnly },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async replaceRange(
    bufferId: string,
    start: EditorPosition,
    end: EditorPosition,
    text: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'replaceRange', start, end, text },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async replaceSingleMatch(
    bufferId: string,
    match: SearchMatch,
    replacement: string,
    options: SearchOptions,
  ): Promise<ViewportFrame> {
    const res = await invokeCommand<{ replaced: number; frame: ViewportFrame }>(
      'editor_replace_matches',
      {
        bufferId,
        query: null,
        singleMatch: match,
        replacement,
        options: {
          caseSensitive: options.caseSensitive,
          wholeWord: options.wholeWord,
          regex: options.regex,
        },
        window: this.getWindow(bufferId, 'primary'),
      },
    );
    return res.frame;
  }

  async undo(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_undo', {
      bufferId,
      window: this.getWindow(bufferId, viewId),
    });
  }

  async redo(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_redo', {
      bufferId,
      window: this.getWindow(bufferId, viewId),
    });
  }

  async runOperation(
    bufferId: string,
    operation: EditOperation,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_multi_edit', {
      bufferId,
      operation,
      window: this.getWindow(bufferId, viewId),
    });
  }

  async search(bufferId: string, query: string, options: SearchOptions): Promise<SearchMatch[]> {
    return invokeCommand<SearchMatch[]>('editor_search', {
      bufferId,
      query,
      options: {
        caseSensitive: options.caseSensitive,
        wholeWord: options.wholeWord,
        regex: options.regex,
      },
    });
  }

  async replaceAll(
    bufferId: string,
    query: string,
    replacement: string,
    options: SearchOptions,
  ): Promise<{ replaced: number; frame: ViewportFrame }> {
    return invokeCommand<{ replaced: number; frame: ViewportFrame }>('editor_replace_matches', {
      bufferId,
      query,
      singleMatch: null,
      replacement,
      options: {
        caseSensitive: options.caseSensitive,
        wholeWord: options.wholeWord,
        regex: options.regex,
      },
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setLineEnding(bufferId: string, lineEnding: LineEnding): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_eol', {
      bufferId,
      lineEnding,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setIndentStyle(bufferId: string, indentStyle: IndentStyle): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_indent_style', {
      bufferId,
      indentStyle,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setLanguage(bufferId: string, language: LanguageId): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_language', {
      bufferId,
      language,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setEncoding(
    bufferId: string,
    encoding: EncodingKind,
    mode: 'reopen' | 'save' = 'save',
  ): Promise<ViewportFrame> {
    const command = mode === 'reopen' ? 'editor_reopen_with_encoding' : 'editor_set_save_encoding';
    return invokeCommand<ViewportFrame>(command, {
      bufferId,
      encoding,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setReadOnly(bufferId: string, readOnly: boolean): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_read_only', {
      bufferId,
      readOnly,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async toggleFold(
    bufferId: string,
    startLine: number,
    collapsedStarts?: readonly number[],
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_toggle_fold', {
      bufferId,
      startLine,
      collapsedStarts: collapsedStarts ? Array.from(collapsedStarts) : null,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async getMinimapSlice(bufferId: string, maxSamples = 600): Promise<string[]> {
    return invokeCommand<string[]>('editor_get_minimap_slice', {
      bufferId,
      maxSamples,
    });
  }

  async getBracketColors(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
  ): Promise<BracketColorSpan[]> {
    return invokeCommand<BracketColorSpan[]>('editor_get_viewport_brackets', {
      bufferId,
      firstLine,
      visibleRows,
    });
  }

  async getBufferOutline(bufferId: string): Promise<StructureSymbol[]> {
    return invokeCommand<StructureSymbol[]>('editor_get_buffer_outline', { bufferId });
  }

  async getBufferFolds(bufferId: string): Promise<FoldRange[]> {
    return invokeCommand<FoldRange[]>('editor_get_buffer_folds', { bufferId });
  }

  async getBufferStickyLines(
    bufferId: string,
    topLine: number,
    maxSticky = 5,
  ): Promise<StickyLine[]> {
    return invokeCommand<StickyLine[]>('editor_get_buffer_sticky_lines', {
      bufferId,
      topLine,
      maxSticky,
    });
  }

  async replaceAllText(bufferId: string, text: string): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'replaceAllText', text },
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setDecorations(
    bufferId: string,
    owner: string,
    items: readonly DecorationItem[],
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_decorations', {
      bufferId,
      owner,
      items: items.map((item) => ({
        kind: item.kind,
        startLine: item.startLine,
        startCol: item.startCol,
        endLine: item.endLine,
        endCol: item.endCol,
        message: item.message ?? null,
        gutter: item.gutter ?? null,
        wholeLine: Boolean(item.wholeLine),
      })),
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async completeWords(bufferId: string, prefix: string, limit = 12): Promise<string[]> {
    return invokeCommand<string[]>('editor_complete_words', {
      bufferId,
      prefix,
      limit,
    });
  }
}

export class TauriGitBackend implements GitBackendApi {
  readonly isDesktopLive = true;

  async getStatus(repoPath: string): Promise<GitStatusSummary> {
    return invokeCommand<GitStatusSummary>('git_status', { repoPath });
  }

  async logCommits(repoPath: string, filter: CommitFilter): Promise<readonly CommitGraphRow[]> {
    return invokeCommand<CommitGraphRow[]>('git_log_graph', { repoPath, filter });
  }

  async getCommitDetail(repoPath: string, hash: string): Promise<CommitDetail> {
    return invokeCommand<CommitDetail>('git_commit_detail', { repoPath, hash });
  }

  async getCommitFileDiff(
    repoPath: string,
    hash: string,
    filePath: string,
  ): Promise<GitFileDiffPair> {
    return invokeCommand<GitFileDiffPair>('git_file_diff_pair', {
      repoPath,
      filePath,
      commitHash: hash,
    });
  }

  async getWorkingTreeFileDiff(repoPath: string, filePath: string): Promise<GitFileDiffPair> {
    return invokeCommand<GitFileDiffPair>('git_file_diff_pair', {
      repoPath,
      filePath,
      commitHash: null,
    });
  }

  async listBranchesAndTags(repoPath: string): Promise<readonly BranchRef[]> {
    return invokeCommand<BranchRef[]>('git_branches', { repoPath });
  }

  async checkoutBranch(repoPath: string, name: string): Promise<void> {
    await invokeCommand<void>('git_checkout_branch', { repoPath, name });
  }

  async createBranch(
    repoPath: string,
    name: string,
    startPoint?: string,
    checkout?: boolean,
  ): Promise<void> {
    await invokeCommand<void>('git_create_branch', {
      repoPath,
      name,
      startPoint: startPoint ?? null,
      checkout: checkout ?? true,
    });
  }

  async renameBranch(repoPath: string, oldName: string, newName: string): Promise<void> {
    await invokeCommand<void>('git_rename_branch', { repoPath, oldName, newName });
  }

  async deleteBranch(repoPath: string, name: string, force?: boolean): Promise<void> {
    await invokeCommand<void>('git_delete_branch', { repoPath, name, force: force ?? false });
  }

  async mergeBranch(repoPath: string, branch: string): Promise<MergeBranchResult> {
    return invokeCommand<MergeBranchResult>('git_merge_branch', { repoPath, branch });
  }

  async stageFile(repoPath: string, filePath: string): Promise<void> {
    await invokeCommand<void>('git_stage_file', { repoPath, filePath });
  }

  async unstageFile(repoPath: string, filePath: string): Promise<void> {
    await invokeCommand<void>('git_unstage_file', { repoPath, filePath });
  }

  async rollbackFile(repoPath: string, filePath: string): Promise<void> {
    await invokeCommand<void>('git_rollback_file', { repoPath, filePath });
  }

  async commit(repoPath: string, message: string, amend?: boolean): Promise<string> {
    return invokeCommand<string>('git_commit', { repoPath, message, amend: amend ?? false });
  }

  async push(
    repoPath: string,
    options?: {
      readonly remote?: string;
      readonly branch?: string;
      readonly setUpstream?: boolean;
      readonly forceWithLease?: boolean;
    },
  ): Promise<string> {
    return invokeCommand<string>('git_push', {
      repoPath,
      remote: options?.remote ?? null,
      branch: options?.branch ?? null,
      setUpstream: options?.setUpstream ?? false,
      forceWithLease: options?.forceWithLease ?? false,
    });
  }

  async pull(
    repoPath: string,
    options?: { readonly remote?: string; readonly branch?: string; readonly rebase?: boolean },
  ): Promise<string> {
    return invokeCommand<string>('git_pull', {
      repoPath,
      remote: options?.remote ?? null,
      branch: options?.branch ?? null,
      rebase: options?.rebase ?? false,
    });
  }

  async fetch(repoPath: string, remote?: string, prune = true): Promise<string> {
    return invokeCommand<string>('git_fetch', {
      repoPath,
      remote: remote ?? null,
      prune,
    });
  }

  async cloneRepo(
    url: string,
    destination: string,
    onProgress?: (line: string) => void,
  ): Promise<string> {
    const channel = createIpcChannel<string>((line) => onProgress?.(line));
    return invokeCommand<string>('git_clone', { url, destination, onProgress: channel });
  }

  async reset(repoPath: string, target: string, mode: ResetMode): Promise<string> {
    return invokeCommand<string>('git_reset', { repoPath, target, mode });
  }

  async rebase(repoPath: string, upstream: string): Promise<MergeBranchResult> {
    return invokeCommand<MergeBranchResult>('git_rebase', { repoPath, upstream });
  }

  async cherryPick(repoPath: string, commit: string): Promise<MergeBranchResult> {
    return invokeCommand<MergeBranchResult>('git_cherry_pick', { repoPath, commit });
  }

  async revertCommit(repoPath: string, commit: string): Promise<MergeBranchResult> {
    return invokeCommand<MergeBranchResult>('git_revert_commit', { repoPath, commit });
  }

  async createTag(
    repoPath: string,
    name: string,
    target?: string,
    message?: string,
  ): Promise<void> {
    await invokeCommand<void>('git_create_tag', {
      repoPath,
      name,
      target: target ?? null,
      message: message ?? null,
    });
  }

  async deleteTag(repoPath: string, name: string): Promise<void> {
    await invokeCommand<void>('git_delete_tag', { repoPath, name });
  }

  async addRemote(repoPath: string, name: string, url: string): Promise<void> {
    await invokeCommand<void>('git_add_remote', { repoPath, name, url });
  }

  async removeRemote(repoPath: string, name: string): Promise<void> {
    await invokeCommand<void>('git_remove_remote', { repoPath, name });
  }

  async applyPatch(repoPath: string, patch: string, checkOnly = false): Promise<string> {
    return invokeCommand<string>('git_apply_patch', { repoPath, patch, checkOnly });
  }

  async listWorktrees(repoPath: string): Promise<readonly WorktreeInfo[]> {
    return invokeCommand<WorktreeInfo[]>('git_worktrees', { repoPath });
  }

  async addWorktree(
    repoPath: string,
    worktreePath: string,
    branch: string,
    createBranch: boolean,
  ): Promise<WorktreeInfo> {
    return invokeCommand<WorktreeInfo>('git_add_worktree', {
      repoPath,
      worktreePath,
      branch,
      createBranch,
    });
  }

  async removeWorktree(repoPath: string, worktreePath: string, force?: boolean): Promise<void> {
    await invokeCommand<void>('git_remove_worktree', {
      repoPath,
      worktreePath,
      force: force ?? false,
    });
  }

  async stashPush(repoPath: string, message?: string, includeUntracked?: boolean): Promise<void> {
    await invokeCommand<void>('git_stash_push', {
      repoPath,
      message: message ?? null,
      includeUntracked: includeUntracked ?? false,
    });
  }

  async stashList(repoPath: string): Promise<readonly StashEntry[]> {
    return invokeCommand<StashEntry[]>('git_stash_list', { repoPath });
  }

  async stashPop(repoPath: string, index: number): Promise<void> {
    await invokeCommand<void>('git_stash_pop', { repoPath, index });
  }

  async stashApply(repoPath: string, index: number): Promise<void> {
    await invokeCommand<void>('git_stash_apply', { repoPath, index });
  }

  async stashDrop(repoPath: string, index: number): Promise<void> {
    await invokeCommand<void>('git_stash_drop', { repoPath, index });
  }

  async createPatch(repoPath: string, commitOrRange?: string): Promise<string> {
    return invokeCommand<string>('git_create_patch', {
      repoPath,
      commitOrRange: commitOrRange ?? null,
    });
  }

  async blameFile(
    repoPath: string,
    filePath: string,
    revision?: string,
  ): Promise<readonly BlameLine[]> {
    return invokeCommand<BlameLine[]>('git_blame_file', {
      repoPath,
      filePath,
      revision: revision ?? null,
    });
  }

  async fileHistory(
    repoPath: string,
    filePath: string,
    limit?: number,
  ): Promise<readonly CommitGraphRow[]> {
    return invokeCommand<CommitGraphRow[]>('git_file_history', {
      repoPath,
      filePath,
      limit: limit ?? 100,
    });
  }

  async gutterDiffHunks(repoPath: string, filePath: string): Promise<readonly GutterDiffHunk[]> {
    return invokeCommand<GutterDiffHunk[]>('git_gutter_diff_hunks', { repoPath, filePath });
  }

  async listRemotes(repoPath: string): Promise<readonly RemoteInfo[]> {
    return invokeCommand<RemoteInfo[]>('git_list_remotes', { repoPath });
  }

  async suggestCommitMessage(
    _repoPath: string,
    stagedFiles: readonly WorkingTreeFile[],
  ): Promise<string> {
    if (stagedFiles.length === 0) {
      return 'chore: update workspace files';
    }
    const paths = stagedFiles.map((f) => f.path);
    const scopes = await invokeCommand<string[]>('git_suggest_conventional_scopes', {
      changedPaths: paths,
    }).catch(() => []);
    const scope = scopes[0] ?? (paths[0].includes('/') ? paths[0].split('/')[0] : 'core');
    const allDocs = paths.every((p) => p.endsWith('.md') || p.startsWith('docs/'));
    const allTests = paths.every((p) => p.includes('.spec.') || p.includes('test'));
    const prefix = allDocs ? 'docs' : allTests ? 'test' : 'feat';
    const summary =
      stagedFiles.length === 1
        ? `update ${paths[0].split('/').pop() ?? paths[0]}`
        : `update ${stagedFiles.length} files`;
    return `${prefix}(${scope}): ${summary}`;
  }

  async diffFileUnified(repoPath: string, filePath: string, cached = false): Promise<string> {
    return invokeCommand<string>('git_diff_file_unified', { repoPath, filePath, cached });
  }

  async parseDiffHunks(unifiedDiff: string): Promise<readonly GitHunkPatchRequest[]> {
    return invokeCommand<GitHunkPatchRequest[]>('git_parse_diff_hunks', { unifiedDiff });
  }

  async buildHunkPatch(request: GitHunkPatchRequest): Promise<string> {
    return invokeCommand<string>('git_build_hunk_patch', { request });
  }

  async stageHunkPatch(repoPath: string, patch: string): Promise<void> {
    await invokeCommand<void>('git_stage_hunk_patch', { repoPath, patch });
  }

  async unstageHunkPatch(repoPath: string, patch: string): Promise<void> {
    await invokeCommand<void>('git_unstage_hunk_patch', { repoPath, patch });
  }

  async revertHunkPatch(repoPath: string, patch: string): Promise<void> {
    await invokeCommand<void>('git_revert_hunk_patch', { repoPath, patch });
  }

  async getConflictVersions(
    repoPath: string,
    filePath: string,
  ): Promise<GitConflictThreeWayPayload> {
    return invokeCommand<GitConflictThreeWayPayload>('git_conflict_versions', {
      repoPath,
      filePath,
    });
  }

  async loadChangelists(repoPath: string): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_load_changelists', { repoPath });
  }

  async createChangelist(
    repoPath: string,
    name: string,
    comment?: string,
  ): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_create_changelist', {
      repoPath,
      name,
      comment: comment ?? null,
    });
  }

  async deleteChangelist(repoPath: string, changelistId: string): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_delete_changelist', { repoPath, changelistId });
  }

  async assignChangelistFiles(
    repoPath: string,
    changelistId: string,
    files: readonly string[],
  ): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_assign_changelist_files', {
      repoPath,
      changelistId,
      files: [...files],
    });
  }

  async shelveChanges(
    repoPath: string,
    name: string,
    files: readonly string[],
    revertAfterShelve = true,
  ): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_shelve_changes', {
      repoPath,
      name,
      files: [...files],
      revertAfterShelve,
    });
  }

  async unshelvePatch(
    repoPath: string,
    shelfId: string,
    selectedFiles?: readonly string[],
    removeAfterUnshelve = true,
  ): Promise<GitChangelistState> {
    return invokeCommand<GitChangelistState>('git_unshelve_patch', {
      repoPath,
      shelfId,
      selectedFiles: selectedFiles ? [...selectedFiles] : null,
      removeAfterUnshelve,
    });
  }

  async readShelvedPatch(repoPath: string, shelfId: string): Promise<string> {
    return invokeCommand<string>('git_read_shelved_patch', { repoPath, shelfId });
  }

  async executeInteractiveRebase(
    repoPath: string,
    baseCommit: string,
    plan: readonly GitRebasePlanItem[],
  ): Promise<GitInteractiveRebaseResult> {
    return invokeCommand<GitInteractiveRebaseResult>('git_execute_interactive_rebase', {
      repoPath,
      baseCommit,
      plan: [...plan],
    });
  }

  async abortRebase(repoPath: string): Promise<void> {
    await invokeCommand<void>('git_abort_rebase', { repoPath });
  }

  async continueRebase(repoPath: string): Promise<string> {
    return invokeCommand<string>('git_continue_rebase', { repoPath });
  }

  async listPullRequests(repoPath: string): Promise<readonly GitPullRequestSummary[]> {
    return invokeCommand<GitPullRequestSummary[]>('git_list_pull_requests', { repoPath });
  }

  async getPullRequestDetail(
    repoPath: string,
    number: number,
  ): Promise<GitPullRequestDetail | null> {
    return invokeCommand<GitPullRequestDetail | null>('git_pr_detail', { repoPath, number });
  }

  async getPullRequestDiff(repoPath: string, number: number): Promise<string> {
    return invokeCommand<string>('git_pr_diff', { repoPath, number });
  }

  async checkoutPullRequest(repoPath: string, number: number): Promise<string> {
    return invokeCommand<string>('git_pr_checkout', { repoPath, number });
  }

  async commentPullRequest(repoPath: string, number: number, body: string): Promise<string> {
    return invokeCommand<string>('git_pr_comment', { repoPath, number, body });
  }

  async approvePullRequest(repoPath: string, number: number, body?: string): Promise<string> {
    return invokeCommand<string>('git_pr_approve', { repoPath, number, body: body ?? null });
  }

  async mergePullRequest(
    repoPath: string,
    number: number,
    strategy: PrMergeStrategy = 'merge',
  ): Promise<string> {
    return invokeCommand<string>('git_pr_merge', { repoPath, number, strategy });
  }
}

class TauriShellBackend implements ShellBackendApi {
  async detectProfiles(
    customProfiles?: readonly CustomProfileSpec[],
    workspaceRoot?: string,
  ): Promise<ShellProfile[]> {
    return invokeCommand<ShellProfile[]>('detect_shell_profiles', {
      customProfiles: customProfiles && customProfiles.length > 0 ? customProfiles : null,
      workspaceRoot: workspaceRoot?.trim() ? workspaceRoot : null,
    });
  }

  async spawnSession(
    request: SpawnShellRequest,
    onChunk: (chunk: ShellOutputChunk) => void,
  ): Promise<ShellSessionInfo> {
    const channel = createIpcChannel<ShellOutputChunk>(onChunk);
    return invokeCommand<ShellSessionInfo>('shell_spawn_session', {
      request,
      onChunk: channel,
    });
  }

  async writeInput(sessionId: string, data: string): Promise<void> {
    await invokeCommand<void>('shell_write_input', { sessionId, data });
  }

  async resizeSession(sessionId: string, cols: number, rows: number): Promise<void> {
    await invokeCommand<void>('shell_resize', { sessionId, cols, rows });
  }

  async sendSignal(sessionId: string, signal: ShellSignal): Promise<void> {
    await invokeCommand<void>('shell_signal', { sessionId, signal });
  }

  async closeSession(sessionId: string): Promise<number | null> {
    return invokeCommand<number | null>('shell_close_session', { sessionId });
  }
}

export class TauriDiffBackend implements DiffBackendApi {
  readonly isDesktopLive = true;

  async computeDiff(left: string, right: string, options: DiffOptions): Promise<FullDiffResult> {
    return invokeCommand<FullDiffResult>('diff_compute', { left, right, options });
  }

  async applyHunkToLeft(left: string, right: string, hunk: DiffHunk): Promise<string> {
    return invokeCommand<string>('diff_apply_hunk_to_left', { left, right, hunk });
  }

  async applyHunkToRight(left: string, right: string, hunk: DiffHunk): Promise<string> {
    return invokeCommand<string>('diff_apply_hunk_to_right', { left, right, hunk });
  }

  async mergeThreeWay(base: string, left: string, right: string): Promise<MergeResult> {
    return invokeCommand<MergeResult>('diff_merge_three_way', { base, left, right });
  }

  async resolveConflict(
    result: MergeResult,
    chunkId: number,
    resolution: ConflictResolution,
  ): Promise<MergeResult> {
    return invokeCommand<MergeResult>('diff_resolve_conflict', { result, chunkId, resolution });
  }

  async applyNonConflicting(result: MergeResult): Promise<string> {
    return invokeCommand<string>('diff_apply_non_conflicting', { result });
  }

  async compareDirectories(
    leftDir: string,
    rightDir: string,
    useSha256: boolean,
    filter: DirDiffFilter,
    options: DirCompareOptions = DEFAULT_DIR_COMPARE_OPTIONS,
  ): Promise<DirDiffEntry[]> {
    return invokeCommand<DirDiffEntry[]>('diff_compare_directories_with_options', {
      leftDir,
      rightDir,
      useSha256,
      filter,
      options,
    });
  }

  async syncEntryLeftToRight(
    leftDir: string,
    rightDir: string,
    relPath: string,
    deleteStale = false,
  ): Promise<void> {
    await invokeCommand<void>('diff_sync_entry_with_options', {
      leftDir,
      rightDir,
      relPath,
      leftToRight: true,
      deleteStale,
    });
  }

  async syncEntryRightToLeft(
    leftDir: string,
    rightDir: string,
    relPath: string,
    deleteStale = false,
  ): Promise<void> {
    await invokeCommand<void>('diff_sync_entry_with_options', {
      leftDir,
      rightDir,
      relPath,
      leftToRight: false,
      deleteStale,
    });
  }

  async readFilePair(leftDir: string, rightDir: string, relPath: string): Promise<FileComparePair> {
    const leftPath = joinPath(leftDir, relPath);
    const rightPath = joinPath(rightDir, relPath);
    const [leftContent, rightContent] = await Promise.all([
      invokeCommand<string>('read_text_file', { path: leftPath }).catch(() => ''),
      invokeCommand<string>('read_text_file', { path: rightPath }).catch(() => ''),
    ]);
    return {
      relPath,
      leftLabel: leftPath,
      rightLabel: rightPath,
      leftContent,
      rightContent,
    };
  }

  async readTextFile(path: string): Promise<string> {
    return invokeCommand<string>('read_text_file', { path });
  }

  async saveTextFile(path: string, content: string): Promise<void> {
    await invokeCommand<void>('diff_save_text_file', { path, content });
  }
}

class TauriWorkspaceSearchBackend implements WorkspaceSearchApi {
  async searchWorkspace(
    rootPath: string,
    options: WorkspaceSearchOptions,
    onHit?: (hit: WorkspaceSearchHit) => void,
    signal?: AbortSignal,
  ): Promise<WorkspaceSearchStats> {
    const files = new Set<string>();
    let count = 0;
    const channel = createIpcChannel<WorkspaceSearchHit>((hit) => {
      if (signal?.aborted) {
        return;
      }
      count += 1;
      files.add(hit.filePath);
      onHit?.(hit);
    });
    const total = await invokeCommand<number>('workspace_search', {
      root: rootPath,
      options,
      onHit: channel,
    });
    return {
      totalHits: total,
      filesSearched: Math.max(files.size, count > 0 ? files.size : 0),
      filesWithHits: files.size,
      truncated: total >= options.maxResults,
      cancelled: Boolean(signal?.aborted),
    };
  }

  async previewReplaceInFiles(
    rootPath: string,
    options: WorkspaceSearchOptions,
    replacement: string,
  ): Promise<readonly ReplacePreviewItem[]> {
    const hitsByFile = new Map<string, WorkspaceSearchHit[]>();
    await this.searchWorkspace(rootPath, options, (hit) => {
      const list = hitsByFile.get(hit.filePath) ?? [];
      list.push(hit);
      hitsByFile.set(hit.filePath, list);
    });
    return Array.from(hitsByFile.entries()).map(([filePath, list]) => {
      const first = list[0];
      const before = first.lineText;
      const after = before.replace(first.matchedText, replacement);
      return {
        filePath,
        relPath: first.relPath,
        matchCount: list.length,
        sampleBefore: before,
        sampleAfter: after,
      };
    });
  }

  async replaceInFiles(
    rootPath: string,
    options: WorkspaceSearchOptions,
    replacement: string,
    selectedFiles?: readonly string[],
  ): Promise<ReplaceSummary> {
    return invokeCommand<ReplaceSummary>('workspace_replace_in_files', {
      root: rootPath,
      options,
      replacement,
      selectedFiles: selectedFiles ?? null,
    });
  }

  async listWorkspaceFiles(
    rootPath: string,
    query: string,
    limit?: number,
  ): Promise<readonly WorkspaceFileEntry[]> {
    return invokeCommand<WorkspaceFileEntry[]>('list_workspace_files', {
      root: rootPath,
      query,
      limit: limit ?? 100,
    });
  }

  async readFileContext(
    filePath: string,
    lineNumber: number,
    radius = 4,
  ): Promise<FileContextSnippet | null> {
    try {
      const text = await invokeCommand<string>('read_text_file', { path: filePath });
      const lines = text.split(/\r?\n/);
      const startLine = Math.max(1, lineNumber - radius);
      const endLine = Math.min(lines.length, lineNumber + radius);
      return {
        filePath,
        startLine,
        lines: lines.slice(startLine - 1, endLine).map((content, idx) => ({
          lineNumber: startLine + idx,
          text: content,
        })),
      };
    } catch {
      return null;
    }
  }

  async listBookmarks(): Promise<readonly BookmarkEntry[]> {
    return invokeCommand<BookmarkEntry[]>('list_bookmarks');
  }

  async toggleBookmark(
    filePath: string,
    line: number,
    description?: string,
  ): Promise<BookmarkEntry | null> {
    return invokeCommand<BookmarkEntry | null>('toggle_bookmark', {
      filePath,
      line,
      description: description ?? null,
    });
  }

  async setBookmarkMnemonic(bookmarkId: string, mnemonic: string | null): Promise<BookmarkEntry> {
    return invokeCommand<BookmarkEntry>('set_bookmark_mnemonic', { bookmarkId, mnemonic });
  }

  async removeBookmark(bookmarkId: string): Promise<boolean> {
    return invokeCommand<boolean>('remove_bookmark', { bookmarkId });
  }
}

class TauriWorkspacePackagesBackend implements WorkspacePackagesApi {
  async scanWorkspacePackages(workspaceRoot: string): Promise<WorkspacePackagesReport> {
    return invokeCommand<WorkspacePackagesReport>('workspace_scan_packages', { workspaceRoot });
  }

  async loadRunConfigurations(workspaceRoot: string): Promise<readonly RunConfiguration[]> {
    return invokeCommand<RunConfiguration[]>('workspace_load_run_configs', { workspaceRoot });
  }

  async saveRunConfigurations(
    workspaceRoot: string,
    configs: readonly RunConfiguration[],
  ): Promise<void> {
    await invokeCommand<void>('workspace_save_run_configs', { workspaceRoot, configs });
  }

  async previewFrameworkFiles(
    kind: FrameworkGeneratorKind,
    name: string,
    targetDir: string,
  ): Promise<readonly GeneratedFile[]> {
    return invokeCommand<GeneratedFile[]>('framework_generate_preview', {
      kind,
      name,
      targetDir,
    });
  }

  async generateFrameworkFiles(
    workspaceRoot: string,
    kind: FrameworkGeneratorKind,
    name: string,
    targetDir: string,
  ): Promise<readonly GeneratedFile[]> {
    return invokeCommand<GeneratedFile[]>('framework_write_generated_files', {
      workspaceRoot,
      kind,
      name,
      targetDir,
    });
  }

  async findLinkedFiles(filePath: string): Promise<readonly string[]> {
    return invokeCommand<string[]>('workspace_find_linked_files', { filePath });
  }
}

/**
 * Direct Tauri IPC implementation of `DockerBackendApi` backed by Rust `crates/dc-docker`
 * (live Docker/Podman CLI, streaming logs/stats/pull/build channels, and real OCI/Docker Hub/GHCR HTTP registries).
 * Never extends `BrowserDockerBackendFake` and never silently mutates fake in-memory arrays.
 */
export class TauriDockerBackend implements DockerBackendApi {
  readonly isBrowserFake = false;
  private cachedRegistries: RegistryConfig[] = [];

  async getDaemonStatus(): Promise<DaemonStatus> {
    return invokeCommand<DaemonStatus>('docker_daemon_status');
  }

  async listContainers(includeAll = true): Promise<readonly ContainerInfo[]> {
    return invokeCommand<ContainerInfo[]>('docker_list_containers', { includeAll }).catch(() => []);
  }

  async performContainerAction(
    containerId: string,
    action: ContainerAction,
    force = false,
  ): Promise<string> {
    return invokeCommand<string>('docker_container_action', { containerId, action, force });
  }

  async getContainerLogs(containerId: string, tail = 200): Promise<string> {
    return invokeCommand<string>('docker_container_logs', { containerId, tail });
  }

  async streamContainerLogs(
    containerId: string,
    tail: number,
    follow: boolean,
    streamId: string,
    onEvent: (event: DockerStreamEvent) => void,
  ): Promise<void> {
    const onEventChannel = createIpcChannel<DockerStreamEvent>(onEvent);
    await invokeCommand<void>('docker_stream_logs', {
      containerId,
      tail,
      follow,
      streamId,
      onEvent: onEventChannel,
    });
  }

  async getContainerStats(): Promise<readonly ContainerStats[]> {
    return invokeCommand<ContainerStats[]>('docker_container_stats').catch(() => []);
  }

  async streamContainerStats(
    intervalMs: number,
    streamId: string,
    onStats: (stats: readonly ContainerStats[]) => void,
  ): Promise<void> {
    const onStatsChannel = createIpcChannel<ContainerStats[]>(onStats);
    await invokeCommand<void>('docker_stream_stats', {
      intervalMs,
      streamId,
      onStats: onStatsChannel,
    });
  }

  async cancelStream(streamId: string): Promise<boolean> {
    return invokeCommand<boolean>('docker_cancel_stream', { streamId });
  }

  async buildExecShellArgs(containerId: string, shell = '/bin/sh'): Promise<readonly string[]> {
    return invokeCommand<string[]>('docker_build_exec_shell_args', {
      containerId,
      shell,
    });
  }

  async runContainer(request: ContainerRunRequest): Promise<string> {
    return invokeCommand<string>('docker_run_container', { request });
  }

  async listImages(): Promise<readonly ImageInfo[]> {
    return invokeCommand<ImageInfo[]>('docker_list_images').catch(() => []);
  }

  async pullImage(imageRef: string, onEvent?: (event: DockerStreamEvent) => void): Promise<string> {
    const onEventChannel = createIpcChannel<DockerStreamEvent>((ev) => {
      onEvent?.(ev);
    });
    return invokeCommand<string>('docker_pull_image', {
      imageRef,
      streamId: `pull-${Date.now()}`,
      onEvent: onEventChannel,
    });
  }

  async buildImage(
    dockerfilePath: string,
    contextDir: string,
    tag: string,
    onEvent?: (event: DockerStreamEvent) => void,
  ): Promise<string> {
    const onEventChannel = createIpcChannel<DockerStreamEvent>((ev) => {
      onEvent?.(ev);
    });
    return invokeCommand<string>('docker_build_image', {
      dockerfilePath,
      contextDir,
      tag,
      streamId: `build-${Date.now()}`,
      onEvent: onEventChannel,
    });
  }

  async removeImage(imageId: string, force = false): Promise<string> {
    return invokeCommand<string>('docker_remove_image', { imageId, force });
  }

  async pruneImages(): Promise<string> {
    return invokeCommand<string>('docker_prune_images');
  }

  async listVolumes(): Promise<readonly VolumeInfo[]> {
    return invokeCommand<VolumeInfo[]>('docker_list_volumes').catch(() => []);
  }

  async removeVolume(name: string): Promise<string> {
    return invokeCommand<string>('docker_remove_volume', { name });
  }

  async listNetworks(): Promise<readonly NetworkInfo[]> {
    return invokeCommand<NetworkInfo[]>('docker_list_networks').catch(() => []);
  }

  async removeNetwork(idOrName: string): Promise<string> {
    return invokeCommand<string>('docker_remove_network', { idOrName });
  }

  async listComposeProjects(workspaceRoot?: string): Promise<readonly ComposeProject[]> {
    if (!workspaceRoot) {
      return [];
    }
    return invokeCommand<ComposeProject[]>('docker_discover_compose', { workspaceRoot }).catch(
      () => [],
    );
  }

  async runComposeAction(
    filePath: string,
    action: ComposeAction,
    service?: string,
  ): Promise<string> {
    return invokeCommand<string>('docker_compose_action', {
      filePath,
      action,
      service: service ?? null,
    });
  }

  async listRegistries(): Promise<readonly RegistryConfig[]> {
    const loaded = await invokeCommand<RegistryConfig[]>('docker_load_registries').catch(() => []);
    this.cachedRegistries = [...loaded];
    return loaded;
  }

  async saveRegistry(registry: RegistryConfig): Promise<readonly RegistryConfig[]> {
    const existing = await this.listRegistries();
    const next = [...existing.filter((r) => r.id !== registry.id), registry];
    await invokeCommand<void>('docker_save_registries', { registries: next });
    this.cachedRegistries = next;
    return next;
  }

  async removeRegistry(registryId: string): Promise<readonly RegistryConfig[]> {
    const existing = await this.listRegistries();
    const next = existing.filter((r) => r.id !== registryId);
    await invokeCommand<void>('docker_save_registries', { registries: next });
    this.cachedRegistries = next;
    return next;
  }

  async browseRegistryRepositories(
    registryId: string,
    query?: string,
  ): Promise<readonly RegistryRepository[]> {
    let registry = this.cachedRegistries.find((r) => r.id === registryId);
    if (!registry) {
      await this.listRegistries();
      registry = this.cachedRegistries.find((r) => r.id === registryId);
    }
    if (!registry) {
      return [];
    }
    return invokeCommand<RegistryRepository[]>('docker_registry_list_repos', {
      registry,
      query: query ?? null,
    });
  }

  async listRegistryTags(registryId: string, repository: string): Promise<readonly RegistryTag[]> {
    let registry = this.cachedRegistries.find((r) => r.id === registryId);
    if (!registry) {
      await this.listRegistries();
      registry = this.cachedRegistries.find((r) => r.id === registryId);
    }
    if (!registry) {
      return [];
    }
    return invokeCommand<RegistryTag[]>('docker_registry_list_tags', {
      registry,
      repository,
    });
  }
}

class TauriLspBackend implements LspBackendApi {
  readonly isDesktopLive = true;
  private workspaceRoot = '.';

  setWorkspaceRoot(root: string): void {
    const trimmed = root.trim();
    if (trimmed) {
      this.workspaceRoot = trimmed;
    }
  }

  async listServerStatuses(): Promise<readonly LspServerStatus[]> {
    return invokeCommand<LspServerStatus[]>('lsp_list_statuses', {
      workspaceRoot: this.workspaceRoot,
    });
  }

  async startServer(kind: LspServerKind, workspaceRoot?: string): Promise<LspServerStatus> {
    const root = workspaceRoot?.trim() || this.workspaceRoot;
    this.workspaceRoot = root;
    return invokeCommand<LspServerStatus>('lsp_start_server', {
      workspaceRoot: root,
      kind,
    });
  }

  async stopServer(kind: LspServerKind): Promise<void> {
    await invokeCommand<void>('lsp_stop_server', { kind });
  }

  async restartServer(kind: LspServerKind, workspaceRoot?: string): Promise<LspServerStatus> {
    const root = workspaceRoot?.trim() || this.workspaceRoot;
    this.workspaceRoot = root;
    return invokeCommand<LspServerStatus>('lsp_restart_server', {
      workspaceRoot: root,
      kind,
    });
  }

  async subscribeEvents(onEvent: (event: LspEvent) => void): Promise<void> {
    const channel = createIpcChannel<LspEvent>(onEvent);
    await invokeCommand<void>('lsp_subscribe_events', { onEvent: channel });
  }

  async getLogs(kind: LspServerKind): Promise<readonly string[]> {
    return invokeCommand<string[]>('lsp_get_logs', { kind });
  }

  async didOpen(uri: string, languageId: string, version: number, text: string): Promise<void> {
    await invokeCommand<void>('lsp_did_open', {
      uri,
      languageId,
      version,
      text,
      workspaceRoot: this.workspaceRoot,
    });
  }

  async didChange(uri: string, version: number, text: string): Promise<void> {
    await invokeCommand<void>('lsp_did_change', {
      uri,
      version,
      changes: [{ text }],
    });
  }

  async didSave(uri: string, text?: string): Promise<void> {
    await invokeCommand<void>('lsp_did_save', {
      uri,
      text: text ?? null,
    });
  }

  async didClose(uri: string): Promise<void> {
    await invokeCommand<void>('lsp_did_close', { uri });
  }

  async getDiagnostics(uri?: string): Promise<readonly LspDiagnostic[]> {
    return invokeCommand<LspDiagnostic[]>('lsp_get_diagnostics', {
      uri: uri ?? null,
    });
  }

  async requestCompletion(
    uri: string,
    position: LspPosition,
  ): Promise<readonly LspCompletionItem[]> {
    return invokeCommand<LspCompletionItem[]>('lsp_completion', { uri, position });
  }

  async requestHover(uri: string, position: LspPosition): Promise<LspHover | null> {
    return invokeCommand<LspHover | null>('lsp_hover', { uri, position });
  }

  async requestSignatureHelp(uri: string, position: LspPosition): Promise<LspSignatureHelp | null> {
    return invokeCommand<LspSignatureHelp | null>('lsp_signature_help', { uri, position });
  }

  async requestDefinition(uri: string, position: LspPosition): Promise<readonly LspLocation[]> {
    return invokeCommand<LspLocation[]>('lsp_definition', { uri, position });
  }

  async requestDeclaration(uri: string, position: LspPosition): Promise<readonly LspLocation[]> {
    return invokeCommand<LspLocation[]>('lsp_declaration', { uri, position });
  }

  async requestTypeDefinition(uri: string, position: LspPosition): Promise<readonly LspLocation[]> {
    return invokeCommand<LspLocation[]>('lsp_type_definition', { uri, position });
  }

  async requestReferences(
    uri: string,
    position: LspPosition,
    includeDeclaration = true,
  ): Promise<readonly LspLocation[]> {
    return invokeCommand<LspLocation[]>('lsp_references', {
      uri,
      position,
      includeDeclaration,
    });
  }

  async requestPrepareRename(
    uri: string,
    position: LspPosition,
  ): Promise<LspPrepareRenameResult | null> {
    return invokeCommand<LspPrepareRenameResult | null>('lsp_prepare_rename', { uri, position });
  }

  async requestRename(
    uri: string,
    position: LspPosition,
    newName: string,
  ): Promise<LspWorkspaceEdit | null> {
    return invokeCommand<LspWorkspaceEdit | null>('lsp_rename', { uri, position, newName });
  }

  async requestCodeActions(
    uri: string,
    range: LspRange,
    diagnostics: readonly LspDiagnostic[],
  ): Promise<readonly LspCodeAction[]> {
    return invokeCommand<LspCodeAction[]>('lsp_code_action', { uri, range, diagnostics });
  }

  async requestInlayHints(uri: string, range: LspRange): Promise<readonly LspInlayHint[]> {
    return invokeCommand<LspInlayHint[]>('lsp_inlay_hints', { uri, range });
  }

  async requestFormatting(
    uri: string,
    tabSize = 2,
    insertSpaces = true,
  ): Promise<readonly LspTextEdit[]> {
    return invokeCommand<LspTextEdit[]>('lsp_formatting', { uri, tabSize, insertSpaces });
  }

  async requestSemanticTokens(uri: string): Promise<readonly LspDecodedSemanticToken[]> {
    return invokeCommand<LspDecodedSemanticToken[]>('lsp_semantic_tokens', { uri });
  }

  async requestCodeLens(uri: string): Promise<readonly LspCodeLens[]> {
    return invokeCommand<LspCodeLens[]>('lsp_code_lens', { uri });
  }

  async applyWorkspaceEdit(edit: LspWorkspaceEdit): Promise<readonly string[]> {
    return invokeCommand<string[]>('lsp_apply_workspace_edit', {
      workspaceRoot: this.workspaceRoot,
      edit,
    });
  }

  async extractRustRunnables(text: string): Promise<readonly RustRunnableTarget[]> {
    return invokeCommand<RustRunnableTarget[]>('lsp_extract_rust_runnables', { source: text });
  }
}

/**
 * Direct Tauri IPC implementation of `DatabaseBackendApi` backed by Rust `crates/dc-sql`
 * (live SQLite, PostgreSQL, and MySQL drivers with TLS/SSL, cancellation, timeouts,
 * server-side LIMIT/OFFSET pagination, EXPLAIN, and dialect-aware exports).
 * Never extends `BrowserDatabaseBackendFake`.
 */
export class TauriDatabaseBackend implements DatabaseBackendApi {
  private cachedConnections: ConnectionConfig[] = [];

  private async resolveConnectionConfig(connectionId: string): Promise<ConnectionConfig> {
    let config = this.cachedConnections.find((c) => c.id === connectionId);
    if (!config) {
      await this.listConnections();
      config = this.cachedConnections.find((c) => c.id === connectionId);
    }
    if (!config) {
      throw new Error(`Database connection '${connectionId}' not found.`);
    }
    return config;
  }

  async listConnections(): Promise<readonly ConnectionConfig[]> {
    try {
      const loaded = await invokeCommand<ConnectionConfig[]>('sql_load_connections');
      this.cachedConnections = [...loaded];
      return loaded;
    } catch {
      return [];
    }
  }

  async saveConnection(connection: ConnectionConfig): Promise<readonly ConnectionConfig[]> {
    const existing = await this.listConnections();
    const next = [...existing.filter((c) => c.id !== connection.id), connection];
    await invokeCommand<void>('sql_save_connections', { connections: next });
    this.cachedConnections = next;
    return next;
  }

  async removeConnection(connectionId: string): Promise<readonly ConnectionConfig[]> {
    const existing = await this.listConnections();
    const next = existing.filter((c) => c.id !== connectionId);
    await invokeCommand<void>('sql_save_connections', { connections: next });
    this.cachedConnections = next;
    return next;
  }

  async testConnection(config: ConnectionConfig): Promise<ConnectionTestResult> {
    return invokeCommand<ConnectionTestResult>('sql_test_connection', { config });
  }

  async introspectSchema(connectionId: string): Promise<DatabaseSchema> {
    const config = await this.resolveConnectionConfig(connectionId);
    return invokeCommand<DatabaseSchema>('sql_introspect_schema', { config });
  }

  async executeQuery(
    connectionId: string,
    sql: string,
    limit?: number,
    offset?: number,
    options?: Partial<SqlQueryOptions>,
  ): Promise<QueryResult> {
    const config = await this.resolveConnectionConfig(connectionId);
    return invokeCommand<QueryResult>('sql_execute_query', {
      config,
      sql,
      limit: limit ?? null,
      offset: offset ?? null,
      queryId: options?.queryId ?? null,
      timeoutMs: options?.timeoutMs ?? config.queryTimeoutMs ?? null,
      readOnly: options?.readOnly ?? config.readOnly ?? false,
    });
  }

  async cancelQuery(queryId: string): Promise<boolean> {
    return invokeCommand<boolean>('sql_cancel_query', { queryId });
  }

  async explainQuery(
    connectionId: string,
    sql: string,
    queryId?: string,
  ): Promise<ExplainPlanResult> {
    const config = await this.resolveConnectionConfig(connectionId);
    return invokeCommand<ExplainPlanResult>('sql_explain_query', {
      config,
      sql,
      queryId: queryId ?? null,
    });
  }

  async previewCellUpdate(
    dialect: SqlDialect,
    tableName: string,
    columnName: string,
    newValue: SqlCellValue,
    pkFilters: readonly (readonly [string, SqlCellValue])[],
  ): Promise<InlineUpdatePreview> {
    return invokeCommand<InlineUpdatePreview>('sql_preview_cell_update', {
      dialect,
      tableName,
      columnName,
      newValue,
      pkFilters: pkFilters.map(([k, v]) => [k, v]),
    });
  }

  async formatSql(sql: string): Promise<string> {
    return invokeCommand<string>('sql_format', { sql });
  }

  async exportResult(
    result: QueryResult,
    tableName: string,
    format: ExportFormat,
    dialect?: SqlDialect,
  ): Promise<string> {
    return invokeCommand<string>('sql_export_result', {
      result,
      tableName,
      format,
      dialect: dialect ?? 'sqlite',
    });
  }
}

/**
 * Direct Tauri IPC implementation of `AiBackendApi` backed by Rust `crates/dc-ai`
 * (real `reqwest` SSE streaming + real async MCP JSON-RPC 2.0 client runtime).
 * Never extends `BrowserAiBackendFake` and never falls back to mock replies on desktop.
 */
export class TauriAiBackend implements AiBackendApi {
  private streamSeq = 0;

  async listProviders(): Promise<readonly ApiProviderConfig[]> {
    try {
      return await invokeCommand<ApiProviderConfig[]>('ai_list_providers');
    } catch {
      return [];
    }
  }

  async saveProviders(
    providers: readonly ApiProviderConfig[],
  ): Promise<readonly ApiProviderConfig[]> {
    return invokeCommand<ApiProviderConfig[]>('ai_save_providers', { providers });
  }

  async detectCliAgents(): Promise<readonly CliAgentProfile[]> {
    try {
      return await invokeCommand<CliAgentProfile[]>('ai_detect_cli_agents');
    } catch {
      return [];
    }
  }

  async collectProjectRules(workspaceRoot: string): Promise<ContextBundle> {
    return invokeCommand<ContextBundle>('ai_collect_project_rules', { workspaceRoot });
  }

  async streamChat(
    request: AiSendChatRequest,
    onChunk: (chunk: AiStreamChunk) => void,
    signal?: AbortSignal,
  ): Promise<void> {
    this.streamSeq += 1;
    const streamId = `ai-stream-${Date.now()}-${this.streamSeq}`;
    const channel = createIpcChannel<AiStreamChunk>((chunk) => onChunk(chunk));

    const onAbort = (): void => {
      void invokeCommand<boolean>('ai_cancel_stream', { streamId }).catch(() => undefined);
    };
    if (signal) {
      if (signal.aborted) {
        onChunk({ deltaText: '', done: true, finishReason: 'cancelled', usageTokens: null });
        return;
      }
      signal.addEventListener('abort', onAbort, { once: true });
    }

    try {
      await invokeCommand<unknown>('ai_stream_chat', {
        streamId,
        providerId: request.providerId,
        model: request.model,
        messages: request.messages,
        context: request.context,
        workspaceRoot: request.workspaceRoot ?? null,
        onChunk: channel,
      });
    } finally {
      signal?.removeEventListener('abort', onAbort);
    }
  }

  async generateInlineCode(request: InlineCodeRequest): Promise<InlineCodeProposal> {
    return invokeCommand<InlineCodeProposal>('ai_generate_inline_code', {
      providerId: request.providerId,
      model: request.model,
      filePath: request.filePath,
      language: request.language,
      originalCode: request.originalCode,
      prompt: request.prompt,
      previousProposal: request.previousProposal ?? null,
      workspaceRoot: request.workspaceRoot ?? null,
    });
  }

  async loadMcpServers(): Promise<readonly McpServerConfig[]> {
    try {
      return await invokeCommand<McpServerConfig[]>('ai_load_mcp_servers');
    } catch {
      return [];
    }
  }

  async saveMcpServers(servers: readonly McpServerConfig[]): Promise<readonly McpServerConfig[]> {
    await invokeCommand<void>('ai_save_mcp_servers', { servers });
    return servers;
  }

  async listExposedIdeTools(optIn: boolean): Promise<readonly McpIdeToolDescriptor[]> {
    try {
      return await invokeCommand<McpIdeToolDescriptor[]>('ai_list_exposed_mcp_tools', { optIn });
    } catch {
      return [];
    }
  }

  async startMcpServer(serverId: string, workspaceRoot: string): Promise<McpServerStatus> {
    return invokeCommand<McpServerStatus>('mcp_start_server', { serverId, workspaceRoot });
  }

  async stopMcpServer(serverId: string): Promise<void> {
    await invokeCommand<void>('mcp_stop_server', { serverId });
  }

  async listMcpStatuses(): Promise<readonly McpServerStatus[]> {
    try {
      return await invokeCommand<McpServerStatus[]>('mcp_server_statuses');
    } catch {
      return [];
    }
  }

  async listMcpTools(serverId: string): Promise<readonly McpToolInfo[]> {
    return invokeCommand<McpToolInfo[]>('mcp_list_tools', { serverId });
  }

  async callMcpTool(
    serverId: string,
    toolName: string,
    args: Record<string, unknown>,
    workspaceRoot: string,
  ): Promise<McpToolCallResult> {
    return invokeCommand<McpToolCallResult>('mcp_call_tool', {
      serverId,
      toolName,
      arguments: args,
      workspaceRoot,
    });
  }

  async listMcpResources(serverId: string): Promise<readonly McpResourceInfo[]> {
    return invokeCommand<McpResourceInfo[]>('mcp_list_resources', { serverId });
  }

  async readMcpResource(
    serverId: string,
    uri: string,
    workspaceRoot: string,
  ): Promise<McpResourceContent> {
    return invokeCommand<McpResourceContent>('mcp_read_resource', {
      serverId,
      uri,
      workspaceRoot,
    });
  }
}

interface RawCodeReviewFinding {
  readonly id: string;
  readonly filePath: string;
  readonly line: number;
  readonly category: AiReviewFindingItem['category'];
  readonly severity: AiReviewFindingItem['severity'];
  readonly title: string;
  readonly message: string;
  readonly suggestedFix?: string | null;
  readonly dismissed: boolean;
}

/**
 * Direct Tauri IPC implementation of `AiAgentBackendApi` backed by Rust `crates/dc-ai`
 * (live multi-step tool-calling agent, atomic checkpoint apply/rollback, live Code Review,
 * and `dc-index`-grounded Codebase Q&A).
 */
export class TauriAiAgentBackend implements AiAgentBackendApi {
  async listProviders(): Promise<readonly ApiProviderConfig[]> {
    try {
      return await invokeCommand<ApiProviderConfig[]>('ai_list_providers');
    } catch {
      return [];
    }
  }

  async runAgent(
    request: {
      readonly sessionId: string;
      readonly workspaceRoot: string;
      readonly goal: string;
      readonly providerId?: string | null;
      readonly model?: string | null;
      readonly approvalPolicy: AgentApprovalPolicy;
      readonly maxTokens?: number;
    },
    onEvent: (event: BackendAgentEvent) => void,
  ): Promise<LiveAgentRunResult> {
    const channel = createIpcChannel<BackendAgentEvent>((ev) => onEvent(ev));
    return invokeCommand<LiveAgentRunResult>('ai_agent_run', {
      sessionId: request.sessionId,
      workspaceRoot: request.workspaceRoot,
      goal: request.goal,
      providerId: request.providerId ?? null,
      model: request.model ?? null,
      approvalPolicy: request.approvalPolicy,
      maxTokens: request.maxTokens ?? null,
      onEvent: channel,
    });
  }

  async respondApproval(sessionId: string, callId: string, approved: boolean): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_approval', { sessionId, callId, approved });
  }

  async cancelAgent(sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_cancel', { sessionId });
  }

  async applyChangeSet(
    workspaceRoot: string,
    changeSet: BackendAiChangeSet,
    checkpointLabel?: string | null,
  ): Promise<BackendAgentCheckpoint> {
    return invokeCommand<BackendAgentCheckpoint>('ai_agent_apply_changeset', {
      workspaceRoot,
      changeSet,
      checkpointLabel: checkpointLabel ?? null,
    });
  }

  async restoreCheckpoint(workspaceRoot: string, checkpointId: string): Promise<number> {
    return invokeCommand<number>('ai_agent_restore_checkpoint', { workspaceRoot, checkpointId });
  }

  async runCodeReview(request: {
    readonly workspaceRoot: string;
    readonly scope: AiReviewScope;
    readonly filePath?: string | null;
    readonly diffOrCode?: string | null;
    readonly providerId?: string | null;
    readonly model?: string | null;
  }): Promise<readonly AiReviewFindingItem[]> {
    const raw = await invokeCommand<RawCodeReviewFinding[]>('ai_code_review_live', {
      workspaceRoot: request.workspaceRoot,
      scope: request.scope,
      filePath: request.filePath ?? null,
      diffOrCode: request.diffOrCode ?? null,
      providerId: request.providerId ?? null,
      model: request.model ?? null,
    });
    const base = request.workspaceRoot.replace(/\/$/, '');
    return raw.map((item) => ({
      id: item.id,
      filePath: item.filePath.startsWith('/') ? item.filePath : `${base}/${item.filePath}`,
      relPath: item.filePath,
      line: item.line,
      category: item.category,
      severity: item.severity,
      title: item.title,
      description: item.message,
      suggestedFix: item.suggestedFix ?? '',
      status: item.dismissed ? 'dismissed' : 'open',
    }));
  }

  async askCodebase(request: {
    readonly workspaceRoot: string;
    readonly question: string;
    readonly maxTokens?: number;
    readonly providerId?: string | null;
    readonly model?: string | null;
  }): Promise<{
    readonly question: string;
    readonly answer: string;
    readonly citations: readonly {
      readonly filePath: string;
      readonly line: number;
      readonly snippet: string;
    }[];
    readonly budget: {
      readonly usedTokens: number;
      readonly maxTokens: number;
      readonly excludedByIgnore: number;
      readonly redactedSecrets: number;
    };
  }> {
    return invokeCommand('ai_codebase_qa_live', {
      workspaceRoot: request.workspaceRoot,
      question: request.question,
      maxTokens: request.maxTokens ?? null,
      providerId: request.providerId ?? null,
      model: request.model ?? null,
    });
  }
}

export function createAiAgentBackend(): AiAgentBackendApi | null {
  return isDesktopRuntime() ? new TauriAiAgentBackend() : null;
}

export function createWorkspaceBackend(): WorkspaceBackendApi {
  return isDesktopRuntime() ? new TauriWorkspaceBackend() : new BrowserWorkspaceBackendFake();
}

export function createEditorBackend(): EditorBackendApi {
  return isDesktopRuntime() ? new TauriEditorBackend() : new InMemoryEditorBackend();
}

export function createGitBackend(): GitBackendApi {
  return isDesktopRuntime() ? new TauriGitBackend() : new InMemoryGitBackend();
}

export function createShellBackend(): ShellBackendApi {
  return isDesktopRuntime() ? new TauriShellBackend() : new InMemoryShellBackend();
}

export function createDiffBackend(): DiffBackendApi {
  return isDesktopRuntime() ? new TauriDiffBackend() : new InMemoryDiffBackend();
}

export function createWorkspaceSearchBackend(): WorkspaceSearchApi {
  return isDesktopRuntime() ? new TauriWorkspaceSearchBackend() : new BrowserWorkspaceSearchFake();
}

export function createWorkspacePackagesBackend(): WorkspacePackagesApi {
  return isDesktopRuntime()
    ? new TauriWorkspacePackagesBackend()
    : new BrowserWorkspacePackagesApiFake();
}

export function createDockerBackend(): DockerBackendApi {
  return isDesktopRuntime() ? new TauriDockerBackend() : new BrowserDockerBackendFake();
}

export function createLspBackend(): LspBackendApi {
  return isDesktopRuntime() ? new TauriLspBackend() : new BrowserLspBackendFake();
}

export function createDatabaseBackend(): DatabaseBackendApi {
  return isDesktopRuntime() ? new TauriDatabaseBackend() : new BrowserDatabaseBackendFake();
}

export function createAiBackend(): AiBackendApi {
  return isDesktopRuntime() ? new TauriAiBackend() : new BrowserAiBackendFake();
}

/**
 * Direct Tauri IPC implementation of `DebugBackendApi` backed by Rust `crates/dc-debug`
 * (real DAP 1.60 client over stdio/TCP + `Channel<DebugEvent>` streaming).
 * Never extends `BrowserDebugBackendFake` and never simulates fake stepping or variables.
 */
export class TauriDebugBackend implements DebugBackendApi {
  async detectAdapters(workspaceRoot?: string): Promise<readonly DetectedDebugAdapter[]> {
    return invokeCommand<DetectedDebugAdapter[]>('debug_detect_adapters', {
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async loadLaunchConfigs(workspaceRoot?: string): Promise<WorkspaceLaunchConfigs> {
    if (!workspaceRoot?.trim()) {
      return { entries: [], compounds: [], devCommanderPath: null, vscodePath: null };
    }
    return invokeCommand<WorkspaceLaunchConfigs>('debug_load_launch_configs', {
      workspaceRoot,
    });
  }

  async startSession(
    config: LaunchConfiguration,
    breakpoints: readonly BreakpointSpec[],
    workspaceRoot?: string,
    onEvent?: (event: DebugEvent) => void,
  ): Promise<DebugSessionSnapshot> {
    const onEventChannel = createIpcChannel<DebugEvent>((ev) => {
      onEvent?.(ev);
    });
    return invokeCommand<DebugSessionSnapshot>('debug_start_session', {
      config,
      breakpoints: [...breakpoints],
      workspaceRoot: workspaceRoot ?? null,
      onEvent: onEventChannel,
    });
  }

  async controlSession(
    sessionId: string,
    action: DebugControlAction,
    threadId?: number,
  ): Promise<DebugSessionSnapshot> {
    return invokeCommand<DebugSessionSnapshot>('debug_control_session', {
      sessionId,
      action,
      threadId: threadId ?? null,
    });
  }

  async syncBreakpoints(
    sessionId: string | null,
    filePath: string,
    breakpoints: readonly BreakpointSpec[],
  ): Promise<readonly BreakpointSpec[]> {
    return invokeCommand<BreakpointSpec[]>('debug_sync_breakpoints', {
      sessionId: sessionId ?? null,
      filePath,
      breakpoints: [...breakpoints],
    });
  }

  async getScopes(sessionId: string, frameId: number): Promise<readonly DebugScope[]> {
    return invokeCommand<DebugScope[]>('debug_get_scopes', { sessionId, frameId });
  }

  async getVariables(
    sessionId: string,
    variablesReference: number,
  ): Promise<readonly DebugVariable[]> {
    return invokeCommand<DebugVariable[]>('debug_get_variables', {
      sessionId,
      variablesReference,
    });
  }

  async setVariable(
    sessionId: string,
    variablesReference: number,
    name: string,
    value: string,
  ): Promise<DebugVariable> {
    return invokeCommand<DebugVariable>('debug_set_variable', {
      sessionId,
      variablesReference,
      name,
      value,
    });
  }

  async evaluate(
    sessionId: string,
    expression: string,
    frameId?: number,
    context?: DebugEvaluateContext,
  ): Promise<WatchEvaluationResult> {
    return invokeCommand<WatchEvaluationResult>('debug_evaluate', {
      sessionId,
      expression,
      frameId: frameId ?? null,
      context: context ?? 'repl',
    });
  }

  async getInlineValues(
    sessionId: string,
    filePath: string,
    activeLine: number,
  ): Promise<readonly InlineDebugValue[]> {
    return invokeCommand<InlineDebugValue[]>('debug_get_inline_values', {
      sessionId,
      filePath,
      activeLine,
    });
  }

  async drainConsoleEntries(sessionId: string): Promise<readonly DebugConsoleEntry[]> {
    return invokeCommand<DebugConsoleEntry[]>('debug_drain_console', { sessionId });
  }

  async disassemble(
    sessionId: string,
    memoryReference: string,
    instructionCount?: number,
  ): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_disassemble', {
      sessionId,
      memoryReference,
      offset: 0,
      instructionOffset: 0,
      instructionCount: instructionCount ?? 32,
    });
  }

  async readMemory(
    sessionId: string,
    memoryReference: string,
    count?: number,
  ): Promise<Record<string, unknown>> {
    return invokeCommand<Record<string, unknown>>('debug_read_memory', {
      sessionId,
      memoryReference,
      offset: 0,
      count: count ?? 256,
    });
  }

  async writeMemory(
    sessionId: string,
    memoryReference: string,
    bytes: readonly number[],
  ): Promise<number> {
    return invokeCommand<number>('debug_write_memory', {
      sessionId,
      memoryReference,
      offset: 0,
      bytes: [...bytes],
    });
  }

  async loadedSources(sessionId: string): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_loaded_sources', { sessionId });
  }
}

const EMPTY_COVERAGE_REPORT: CoverageReport = {
  format: 'lcov',
  files: [],
  summaryRows: [],
  totalLines: 0,
  coveredLines: 0,
  totalBranches: 0,
  coveredBranches: 0,
  totalFunctions: 0,
  coveredFunctions: 0,
  linePct: 0,
  branchPct: 0,
  functionPct: 0,
};

/**
 * Direct Tauri IPC implementation of `TestBackendApi` backed by Rust `crates/dc-test`
 * (real Vitest/Jest/Playwright/Node/Cargo/Nextest process-group execution, live streaming
 * `Channel<TestRunEvent>`, `notify` Live Unit Testing watcher, and workspace coverage discovery).
 * Never extends `BrowserTestBackendFake`.
 */
export class TauriTestBackend implements TestBackendApi {
  async discoverTests(workspaceRoot?: string): Promise<TestDiscoveryResult> {
    if (!workspaceRoot?.trim()) {
      return {
        workspaceRoot: '',
        frameworks: [],
        roots: [],
        totalFiles: 0,
        totalSuites: 0,
        totalTests: 0,
      };
    }
    try {
      return await invokeCommand<TestDiscoveryResult>('test_discover_workspace', {
        workspaceRoot,
      });
    } catch {
      return {
        workspaceRoot,
        frameworks: [],
        roots: [],
        totalFiles: 0,
        totalSuites: 0,
        totalTests: 0,
      };
    }
  }

  async runTests(
    request: TestRunRequest,
    onEvent?: (event: TestRunStreamEvent) => void,
  ): Promise<TestRunExecutionResult> {
    const onEventChannel = createIpcChannel<TestRunStreamEvent>((ev) => {
      onEvent?.(ev);
    });
    return invokeCommand<TestRunExecutionResult>('test_run_suite', {
      request,
      onEvent: onEventChannel,
    });
  }

  async cancelRun(runId: string): Promise<boolean> {
    return invokeCommand<boolean>('test_cancel_run', { runId });
  }

  async loadCoverage(workspaceRoot?: string): Promise<CoverageReport> {
    if (!workspaceRoot?.trim()) {
      return EMPTY_COVERAGE_REPORT;
    }
    const report = await invokeCommand<CoverageReport | null>('test_load_workspace_coverage', {
      workspaceRoot,
    });
    return report ?? EMPTY_COVERAGE_REPORT;
  }

  async planAffectedTests(
    changedFiles: readonly string[],
    workspaceRoot?: string,
    discoveredTests?: readonly TestNode[],
  ): Promise<LiveTestingPlan> {
    if (!workspaceRoot?.trim()) {
      return {
        changedFiles: [...changedFiles],
        affectedFiles: [],
        affectedTestIds: [],
        targets: [],
        frameworks: [],
        fullRerunRequired: false,
        debounceMs: 200,
      };
    }
    return invokeCommand<LiveTestingPlan>('test_plan_live_affected', {
      changedFiles: [...changedFiles],
      workspaceRoot,
      discoveredTests: [...(discoveredTests ?? [])],
    });
  }

  async startLiveWatch(
    workspaceRoot: string,
    onPlan: (plan: LiveTestingPlan) => void,
    debounceMs = 200,
  ): Promise<boolean> {
    const onPlanChannel = createIpcChannel<LiveTestingPlan>((plan) => {
      onPlan(plan);
    });
    return invokeCommand<boolean>('test_start_live_watch', {
      workspaceRoot,
      debounceMs,
      onPlan: onPlanChannel,
    });
  }

  async stopLiveWatch(): Promise<void> {
    await invokeCommand<void>('test_stop_live_watch');
  }
}

/**
 * Direct Tauri IPC implementation of `HttpClientBackendApi` backed by Rust `crates/dc-http`
 * (native `reqwest` + `rustls` TLS, persistent cookie jar, HTTP/2, streaming size caps,
 * lossless binary `>> ./file` writes, and real `.http` / cURL / snippet engines).
 * Never extends `BrowserHttpClientFake` and never fabricates `200 OK` responses on failure.
 */
export class TauriHttpClientBackend implements HttpClientBackendApi {
  private draftToRequestBlock(
    draft: HttpRequestDraft,
    options?: Partial<HttpExecutionOptions>,
  ): HttpRequestBlock {
    let url = draft.url.trim();
    if (
      draft.auth.kind === 'apiKey' &&
      draft.auth.apiKeyIn === 'query' &&
      draft.auth.apiKeyName.trim() &&
      draft.auth.apiKeyValue.trim()
    ) {
      const sep = url.includes('?') ? '&' : '?';
      url = `${url}${sep}${encodeURIComponent(draft.auth.apiKeyName.trim())}=${encodeURIComponent(draft.auth.apiKeyValue.trim())}`;
    }

    const headers = buildEffectiveHeaders(draft).map((h) => ({
      name: h.name.trim(),
      value: h.value,
      enabled: true,
    }));
    const queryParams = draft.queryParams
      .filter((p) => p.enabled && p.key.trim().length > 0)
      .map((p) => ({
        key: p.key.trim(),
        value: p.value,
        enabled: true,
      }));

    return {
      index: 0,
      name: draft.name || null,
      title: draft.title || null,
      method: draft.method,
      url,
      httpVersion: null,
      headers,
      queryParams,
      body: draft.bodyMode === 'none' ? null : draft.body || null,
      graphqlVariables: draft.graphqlVariables || null,
      bodyFile: null,
      bodyFileInterpolate: false,
      outputFile: null,
      outputOverwrite: false,
      noRedirect: draft.noRedirect,
      timeoutMs: draft.timeoutMs ?? options?.timeoutMs ?? null,
      assertions: [...draft.assertions],
      startLine: 1,
      endLine: 1,
    };
  }

  private blockToDraft(block: HttpRequestBlock): HttpRequestDraft {
    const contentType = block.headers
      .find((h) => h.name.toLowerCase() === 'content-type')
      ?.value.toLowerCase();
    const body = block.body ?? '';
    let bodyMode: HttpBodyMode = 'none';
    if (block.method === 'GRAPHQL') {
      bodyMode = 'graphql';
    } else if (body.length > 0) {
      if (
        contentType?.includes('json') ||
        body.trim().startsWith('{') ||
        body.trim().startsWith('[')
      ) {
        bodyMode = 'json';
      } else if (contentType?.includes('x-www-form-urlencoded')) {
        bodyMode = 'form';
      } else {
        bodyMode = 'raw';
      }
    }

    return {
      id: `curl-${Date.now()}`,
      name: block.name ?? null,
      title: block.title ?? 'Imported from cURL',
      method: block.method,
      url: block.url,
      queryParams: block.queryParams.map((p) => ({
        key: p.key,
        value: p.value,
        enabled: p.enabled ?? true,
      })),
      headers: block.headers.map((h) => ({
        name: h.name,
        value: h.value,
        enabled: h.enabled ?? true,
      })),
      auth: createEmptyAuthConfig(),
      bodyMode,
      body,
      graphqlVariables: block.graphqlVariables ?? '',
      assertions: [...block.assertions],
      noRedirect: block.noRedirect,
      timeoutMs: block.timeoutMs ?? null,
    };
  }

  async parseDocument(content: string): Promise<HttpDocument> {
    return invokeCommand<HttpDocument>('http_parse_document', { source: content });
  }

  async listEnvironments(baseDir?: string | null): Promise<readonly HttpEnvironment[]> {
    try {
      const cfg = await invokeCommand<HttpEnvConfig>('http_list_environments', {
        baseDir: baseDir ?? null,
      });
      const envNames = Object.keys(cfg.environments ?? {});
      if (envNames.length === 0) {
        const sharedKeys = Object.keys(cfg.shared ?? {});
        if (sharedKeys.length === 0) {
          return [];
        }
        return [
          {
            name: 'shared',
            variables: { ...cfg.shared },
            secretKeys: [...(cfg.secretKeys ?? [])],
          },
        ];
      }
      return envNames.map((name) => ({
        name,
        variables: {
          ...(cfg.shared ?? {}),
          ...(cfg.environments[name] ?? {}),
        },
        secretKeys: [...(cfg.secretKeys ?? [])],
      }));
    } catch {
      return [];
    }
  }

  async executeRequest(
    draft: HttpRequestDraft,
    options?: Partial<HttpExecutionOptions>,
  ): Promise<HttpResponseData> {
    const trimmedUrl = draft.url.trim();
    const zeroTiming = {
      dnsMs: 0,
      connectMs: 0,
      tlsMs: 0,
      ttfbMs: 0,
      transferMs: 0,
      totalMs: 0,
    };
    if (!/^https?:\/\//i.test(trimmedUrl) && !trimmedUrl.includes('{{')) {
      const errBody = JSON.stringify({
        error: 'URL must begin with http:// or https://',
        url: trimmedUrl,
      });
      return {
        status: 0,
        statusText: 'Invalid URL',
        httpVersion: 'HTTP/1.1',
        finalUrl: trimmedUrl,
        headers: [],
        cookies: [],
        body: errBody,
        contentType: 'application/json',
        isJson: true,
        headersSizeBytes: 0,
        bodySizeBytes: errBody.length,
        totalSizeBytes: errBody.length,
        redirectCount: 0,
        timing: zeroTiming,
        assertions: [],
      };
    }

    const request = this.draftToRequestBlock(draft, options);
    try {
      return await invokeCommand<HttpResponseData>('http_execute_request', {
        request,
        options: options ?? null,
      });
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      const errBody = JSON.stringify({ error: detail, url: trimmedUrl }, null, 2);
      return {
        status: 0,
        statusText: 'Request Failed',
        httpVersion: 'HTTP/1.1',
        finalUrl: trimmedUrl,
        headers: [],
        cookies: [],
        body: errBody,
        contentType: 'application/json',
        isJson: true,
        headersSizeBytes: 0,
        bodySizeBytes: errBody.length,
        totalSizeBytes: errBody.length,
        redirectCount: 0,
        timing: zeroTiming,
        assertions: [],
      };
    }
  }

  async importCurl(curlCommand: string): Promise<HttpRequestDraft> {
    const block = await invokeCommand<HttpRequestBlock>('http_import_curl', { curlCommand });
    return this.blockToDraft(block);
  }

  async generateSnippet(draft: HttpRequestDraft, language: CodeSnippetLanguage): Promise<string> {
    const request = this.draftToRequestBlock(draft);
    return invokeCommand<string>('http_generate_snippet', { request, language });
  }

  async listHistory(): Promise<readonly HttpHistoryEntry[]> {
    try {
      return await invokeCommand<HttpHistoryEntry[]>('http_load_history', {
        configDir: null,
      });
    } catch {
      return [];
    }
  }

  async clearHistory(): Promise<void> {
    await invokeCommand<void>('http_clear_history', {
      configDir: null,
    });
  }
}

export class TauriExtensionsBackend implements ExtensionsBackendApi {
  async listExtensions(profileId?: string): Promise<readonly InstalledExtension[]> {
    try {
      return await invokeCommand<InstalledExtension[]>('ext_discover_extensions', {
        workspaceRoot: null,
        profileId: profileId ?? 'default',
        configDir: null,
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
      configDir: null,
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
      configDir: null,
    });
  }

  async uninstallExtension(
    extensionId: string,
    profileId?: string,
  ): Promise<readonly InstalledExtension[]> {
    await invokeCommand<boolean>('ext_uninstall_extension', {
      extensionId,
      configDir: null,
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

export function createDebugBackend(): DebugBackendApi {
  return isDesktopRuntime() ? new TauriDebugBackend() : new BrowserDebugBackendFake();
}

export function createTestBackend(): TestBackendApi {
  return isDesktopRuntime() ? new TauriTestBackend() : new BrowserTestBackendFake();
}

export function createHttpClientBackend(): HttpClientBackendApi {
  return isDesktopRuntime() ? new TauriHttpClientBackend() : new BrowserHttpClientFake();
}

export function createExtensionsBackend(): ExtensionsBackendApi {
  return isDesktopRuntime() ? new TauriExtensionsBackend() : new BrowserExtensionsFake();
}

// ---------------------------------------------------------------------------
// Prompt 056: Security Center, Code Analysis/Indexer, Architecture Graph,
//             Productivity, and Services Panel Tauri IPC Backends
// ---------------------------------------------------------------------------

interface RustWorkspaceTrustState {
  readonly trustedFolders: readonly string[];
  readonly restrictedFolders: readonly string[];
  readonly trustAll: boolean;
}

interface RustSecretFinding {
  readonly filePath: string;
  readonly line: number;
  readonly column: number;
  readonly ruleId: string;
  readonly description: string;
  readonly severity: string;
  readonly redactedPreview: string;
}

interface RustDependencyVulnerability {
  readonly packageName: string;
  readonly installedVersion: string;
  readonly advisoryId: string;
  readonly title: string;
  readonly severity: string;
  readonly fixedVersion?: string | null;
  readonly url?: string | null;
  readonly source: string;
  readonly license?: string | null;
}

interface RustDependencyAuditReport {
  readonly vulnerabilities: readonly RustDependencyVulnerability[];
  readonly toolsExecuted: readonly string[];
  readonly warnings: readonly string[];
  readonly offlineOrUnavailable: boolean;
}

interface RustProcessSnapshot {
  readonly pid: number;
  readonly name: string;
  readonly subsystem: string;
  readonly cpuPercent: number;
  readonly rssKb: number;
  readonly uptimeSecs: number;
  readonly command: string;
}

interface RustLogEntry {
  readonly timestampMs: number;
  readonly level: string;
  readonly subsystem: string;
  readonly message: string;
}

interface RustRecoveryBufferEntry {
  readonly bufferId: string;
  readonly filePath?: string | null;
  readonly title: string;
  readonly isUntitled: boolean;
  readonly content: string;
  readonly savedAtMs: number;
}

interface RustBackupGenerationEntry {
  readonly id: string;
  readonly createdAtMs: number;
  readonly label: string;
  readonly files: readonly string[];
  readonly totalBytes: number;
  readonly backupDir: string;
}

interface RustEnvProfile {
  readonly name: string;
  readonly sourceFile?: string | null;
  readonly entries: readonly {
    readonly key: string;
    readonly value: string;
    readonly isSecret: boolean;
  }[];
}

interface RustDiscoveredBuildTarget {
  readonly id: string;
  readonly name: string;
  readonly system: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly sourceFile: string;
  readonly line: number;
  readonly description?: string | null;
}

function mapSecuritySeverity(raw: string): SecuritySeverity {
  const lower = raw.toLowerCase();
  if (lower === 'critical') return 'critical';
  if (lower === 'high') return 'high';
  if (lower === 'low' || lower === 'info') return 'low';
  return 'moderate';
}

function mapProcessSubsystem(raw: string): ProcessSubsystem {
  const lower = raw.toLowerCase();
  if (lower.includes('lsp')) return 'lsp';
  if (lower.includes('dap') || lower.includes('debug')) return 'dap';
  if (lower.includes('pty') || lower.includes('shell')) return 'pty';
  if (lower.includes('index')) return 'indexer';
  if (lower.includes('task') || lower.includes('build')) return 'task';
  if (lower.includes('editor')) return 'editor-buffer';
  return 'ide-shell';
}

function mapLogLevel(raw: string): LogLevel {
  const upper = raw.toUpperCase();
  if (upper === 'ERROR') return 'ERROR';
  if (upper === 'WARN') return 'WARN';
  if (upper === 'DEBUG') return 'DEBUG';
  return 'INFO';
}

function mapLogSubsystem(raw: string): LogSubsystem {
  const lower = raw.toLowerCase();
  if (
    lower === 'editor' ||
    lower === 'lsp' ||
    lower === 'git' ||
    lower === 'debug' ||
    lower === 'ai' ||
    lower === 'ext'
  ) {
    return lower;
  }
  return 'core';
}

function mapBuildSystemKind(raw: string): BuildSystemKind {
  const lower = raw.toLowerCase();
  if (lower === 'cmake') return 'CMake';
  if (lower === 'gradle') return 'Gradle';
  if (lower === 'maven') return 'Maven';
  if (lower === 'just') return 'Just';
  return 'Make';
}

export class TauriSecurityCenterBackend implements SecurityCenterBackendApi {
  async loadTrust(): Promise<{ readonly trustedFolders: readonly string[] }> {
    const state = await invokeCommand<RustWorkspaceTrustState>('security_load_trust', {
      configDir: null,
    });
    return { trustedFolders: state.trustedFolders };
  }

  async trustFolder(folderPath: string): Promise<{ readonly trustedFolders: readonly string[] }> {
    const state = await invokeCommand<RustWorkspaceTrustState>('security_trust_folder', {
      folderPath,
      configDir: null,
    });
    return { trustedFolders: state.trustedFolders };
  }

  async revokeTrust(folderPath: string): Promise<{ readonly trustedFolders: readonly string[] }> {
    const state = await invokeCommand<RustWorkspaceTrustState>('security_revoke_trust', {
      folderPath,
      configDir: null,
    });
    return { trustedFolders: state.trustedFolders };
  }

  async scanWorkspaceSecrets(workspaceRoot: string): Promise<readonly SecretAlertItem[]> {
    const rows = await invokeCommand<RustSecretFinding[]>('security_scan_workspace_secrets', {
      workspaceRoot,
    });
    return rows.map((f, idx) => ({
      id: `sec-live-${idx + 1}`,
      ruleId: f.ruleId,
      kind: f.description,
      severity: mapSecuritySeverity(f.severity),
      filePath: f.filePath,
      line: f.line,
      column: f.column,
      redactedPreview: f.redactedPreview,
      source: 'editor',
      ignored: false,
    }));
  }

  async scanSecretsText(filePath: string, text: string): Promise<readonly SecretAlertItem[]> {
    const rows = await invokeCommand<RustSecretFinding[]>('security_scan_secrets', {
      filePath,
      text,
    });
    return rows.map((f, idx) => ({
      id: `sec-txt-${idx + 1}`,
      ruleId: f.ruleId,
      kind: f.description,
      severity: mapSecuritySeverity(f.severity),
      filePath: f.filePath,
      line: f.line,
      column: f.column,
      redactedPreview: f.redactedPreview,
      source: 'editor',
      ignored: false,
    }));
  }

  async runDependencyAudit(workspaceRoot: string): Promise<DependencyAuditBackendResult> {
    const report = await invokeCommand<RustDependencyAuditReport>('security_run_dependency_audit', {
      workspaceRoot,
      configDir: null,
    });
    const vulnerabilities: VulnerabilityRow[] = report.vulnerabilities.map((v, idx) => {
      const src = v.source.toLowerCase();
      const ecosystem: 'pnpm' | 'npm' | 'cargo' = src.includes('cargo')
        ? 'cargo'
        : src.includes('npm') && !src.includes('pnpm')
          ? 'npm'
          : 'pnpm';
      return {
        id: `vuln-live-${idx + 1}`,
        packageName: v.packageName,
        installedVersion: v.installedVersion,
        advisoryId: v.advisoryId,
        severity: mapSecuritySeverity(v.severity),
        ecosystem,
        license: v.license ?? 'Unknown',
        fixVersion: v.fixedVersion ?? null,
        manifestPath:
          ecosystem === 'cargo' ? `${workspaceRoot}/Cargo.toml` : `${workspaceRoot}/package.json`,
        manifestLine: 1,
        summary: v.title,
      };
    });
    return {
      vulnerabilities,
      notes: report.warnings,
      offline: report.offlineOrUnavailable,
      toolsExecuted: report.toolsExecuted,
    };
  }

  async listProcesses(): Promise<readonly ProcessSnapshotRow[]> {
    const rows = await invokeCommand<RustProcessSnapshot[]>('diagnostics_list_processes');
    return rows.map((p) => ({
      id: `proc-${p.pid}`,
      pid: p.pid,
      name: p.name,
      subsystem: mapProcessSubsystem(p.subsystem),
      status: 'running',
      cpuPct: Math.round(p.cpuPercent * 10) / 10,
      ramMb: Math.round((p.rssKb / 1024) * 10) / 10,
      uptimeSec: p.uptimeSecs,
      restartable: false,
    }));
  }

  async listLogs(opts?: {
    readonly level?: LogLevel;
    readonly subsystem?: string;
    readonly text?: string;
    readonly limit?: number;
  }): Promise<readonly LogEntryItem[]> {
    const levelArg = opts?.level ? opts.level.toLowerCase() : null;
    const rows = await invokeCommand<RustLogEntry[]>('security_list_logs', {
      level: levelArg,
      subsystem: opts?.subsystem ?? null,
      text: opts?.text ?? null,
      limit: opts?.limit ?? 500,
      configDir: null,
    });
    return rows.map((e, idx) => ({
      id: `log-live-${e.timestampMs}-${idx}`,
      timestampIso: new Date(e.timestampMs).toISOString(),
      level: mapLogLevel(e.level),
      subsystem: mapLogSubsystem(e.subsystem),
      message: e.message,
    }));
  }

  async listRecoveryBuffers(workspaceRoot: string): Promise<readonly RecoveryBufferItem[]> {
    const rows = await invokeCommand<RustRecoveryBufferEntry[]>('recovery_list_buffers', {
      workspaceRoot,
      configDir: null,
    });
    return rows.map((b) => ({
      id: b.bufferId,
      filePath: b.filePath ?? `untitled:${b.title}`,
      displayName: b.title,
      isUntitled: b.isUntitled,
      modifiedAtIso: new Date(b.savedAtMs || Date.now()).toISOString(),
      sizeBytes: b.content.length,
      lineCount: b.content.split(/\r?\n/).length,
      recoveredContent: b.content,
      diskContent: '',
      selected: true,
    }));
  }

  async discardRecovery(workspaceRoot: string, bufferId?: string): Promise<number> {
    return invokeCommand<number>('recovery_discard', {
      workspaceRoot,
      bufferId: bufferId ?? null,
      configDir: null,
    });
  }

  async listBackups(workspaceRoot: string): Promise<readonly BackupGenerationItem[]> {
    const rows = await invokeCommand<RustBackupGenerationEntry[]>('recovery_list_backups', {
      workspaceRoot,
      configDir: null,
    });
    return rows.map((b) => ({
      id: b.id,
      label: b.label,
      scope: 'settings',
      createdAtIso: new Date(b.createdAtMs || Date.now()).toISOString(),
      sizeKb: Math.max(1, Math.round(b.totalBytes / 1024)),
      itemCount: b.files.length,
    }));
  }

  async createBackup(
    workspaceRoot: string,
    label: string,
    maxGenerations = 10,
  ): Promise<BackupGenerationItem> {
    const b = await invokeCommand<RustBackupGenerationEntry>('recovery_create_backup', {
      workspaceRoot,
      label,
      maxGenerations,
      configDir: null,
    });
    return {
      id: b.id,
      label: b.label,
      scope: 'settings',
      createdAtIso: new Date(b.createdAtMs || Date.now()).toISOString(),
      sizeKb: Math.max(1, Math.round(b.totalBytes / 1024)),
      itemCount: b.files.length,
    };
  }

  async restoreBackup(workspaceRoot: string, backupId: string): Promise<BackupGenerationItem> {
    const b = await invokeCommand<RustBackupGenerationEntry>('recovery_restore_backup', {
      workspaceRoot,
      backupId,
      configDir: null,
    });
    return {
      id: b.id,
      label: b.label,
      scope: 'settings',
      createdAtIso: new Date(b.createdAtMs || Date.now()).toISOString(),
      sizeKb: Math.max(1, Math.round(b.totalBytes / 1024)),
      itemCount: b.files.length,
    };
  }

  async discoverEnvFiles(workspaceRoot: string): Promise<readonly DiscoveredEnvProfileBackend[]> {
    const profiles = await invokeCommand<RustEnvProfile[]>('workspace_discover_env_files', {
      workspaceRoot,
    });
    return profiles.map((p) => {
      const sourceFile = p.sourceFile ?? '.env';
      return {
        name: p.name,
        sourceFile,
        entries: p.entries.map((entry, idx) => ({
          id: `env-live-${sourceFile}-${idx + 1}`,
          key: entry.key,
          value: entry.value,
          profile: p.name,
          sourceFile,
          sensitive: entry.isSecret,
          revealed: !entry.isSecret,
        })),
      };
    });
  }

  async discoverBuildSystems(workspaceRoot: string): Promise<readonly BuildTargetRow[]> {
    const rows = await invokeCommand<RustDiscoveredBuildTarget[]>(
      'workspace_discover_build_systems',
      { workspaceRoot },
    );
    return rows.map((t) => ({
      id: t.id,
      buildSystem: mapBuildSystemKind(t.system),
      name: t.name,
      command: [t.command, ...t.args].join(' ').trim(),
      sourceFile: t.sourceFile,
      line: t.line,
      description: t.description ?? `${t.system} target`,
    }));
  }

  async exportDiagnosticsBundle(
    outputPath: string,
  ): Promise<{ readonly outputPath: string; readonly includedFiles: readonly string[] }> {
    return invokeCommand<{
      readonly outputPath: string;
      readonly includedFiles: readonly string[];
    }>('diagnostics_export_bundle', { outputPath, configDir: null });
  }
}

interface RustFileMetricsSummary {
  readonly relPath: string;
  readonly language: string;
  readonly totalLines: number;
  readonly sloc: number;
  readonly maxCyclomatic: number;
  readonly maxCognitive: number;
  readonly maintainabilityIndex: number;
  readonly functions: readonly {
    readonly name: string;
    readonly startLine: number;
    readonly lineCount: number;
    readonly paramCount: number;
    readonly maxNesting: number;
    readonly cyclomaticComplexity: number;
    readonly cognitiveComplexity: number;
  }[];
}

interface RustCodeCloneGroup {
  readonly id: string;
  readonly cloneType: string;
  readonly tokenCount: number;
  readonly lineCount: number;
  readonly similarity: number;
  readonly instances: readonly {
    readonly relPath: string;
    readonly startLine: number;
    readonly endLine: number;
    readonly snippet: string;
  }[];
}

interface RustDeadCodeIssue {
  readonly kind: string;
  readonly relPath: string;
  readonly symbol?: string | null;
  readonly line: number;
  readonly message: string;
  readonly confidence: number;
}

interface RustIndexProgressEvent {
  readonly phase: string;
  readonly processedFiles: number;
  readonly totalFiles: number;
  readonly currentFile?: string | null;
}

export class TauriCodeAnalysisBackend implements CodeAnalysisBackendApi {
  async startBackgroundIndex(
    workspaceRoot: string,
    onProgress: (event: BackendIndexProgressEvent) => void,
  ): Promise<string> {
    const onProgressChannel = createIpcChannel<RustIndexProgressEvent>((ev) => {
      onProgress({
        phase: ev.phase,
        processedFiles: ev.processedFiles,
        totalFiles: ev.totalFiles,
        currentPath: ev.currentFile ?? null,
      });
    });
    return invokeCommand<string>('index_start_background', {
      workspaceRoot,
      configDir: null,
      onProgress: onProgressChannel,
    });
  }

  async cancelBackgroundIndex(workspaceRoot: string): Promise<boolean> {
    return invokeCommand<boolean>('index_cancel_background', { workspaceRoot });
  }

  async getIndexStats(workspaceRoot: string): Promise<BackendIndexStats> {
    return invokeCommand<BackendIndexStats>('index_stats', { workspaceRoot, configDir: null });
  }

  async reindexWorkspace(workspaceRoot: string): Promise<BackendIndexStats> {
    return invokeCommand<BackendIndexStats>('index_workspace_summary', {
      workspaceRoot,
      configDir: null,
    });
  }

  async invalidateCaches(workspaceRoot: string): Promise<BackendIndexStats> {
    return invokeCommand<BackendIndexStats>('index_invalidate_caches', {
      workspaceRoot,
      configDir: null,
    });
  }

  async searchSymbols(
    workspaceRoot: string,
    query: string,
    limit: number,
  ): Promise<readonly BackendSymbolQueryHit[]> {
    return invokeCommand<BackendSymbolQueryHit[]>('index_search_symbols', {
      workspaceRoot,
      query,
      limit,
      configDir: null,
    });
  }

  async searchFulltext(
    workspaceRoot: string,
    query: string,
    limit: number,
  ): Promise<readonly BackendFullTextQueryHit[]> {
    return invokeCommand<BackendFullTextQueryHit[]>('index_search_fulltext', {
      workspaceRoot,
      query,
      limit,
      configDir: null,
    });
  }

  async getWorkspaceMetrics(workspaceRoot: string): Promise<readonly CodeMetricRow[]> {
    const files = await invokeCommand<RustFileMetricsSummary[]>('analysis_workspace_metrics', {
      workspaceRoot,
    });
    const rows: CodeMetricRow[] = [];
    for (const file of files) {
      if (file.functions.length === 0) {
        rows.push({
          id: `met-${file.relPath}`,
          filePath: file.relPath,
          symbolName: file.relPath.split('/').pop() ?? file.relPath,
          language: file.language,
          sloc: file.sloc,
          totalLines: file.totalLines,
          cyclomaticComplexity: file.maxCyclomatic,
          cognitiveComplexity: file.maxCognitive,
          maxNestingDepth: 0,
          parameterCount: 0,
          maintainabilityIndex: Math.round(file.maintainabilityIndex),
          line: 1,
        });
      } else {
        for (const fn of file.functions) {
          rows.push({
            id: `met-${file.relPath}:${fn.startLine}:${fn.name}`,
            filePath: file.relPath,
            symbolName: fn.name,
            language: file.language,
            sloc: fn.lineCount,
            totalLines: file.totalLines,
            cyclomaticComplexity: fn.cyclomaticComplexity,
            cognitiveComplexity: fn.cognitiveComplexity,
            maxNestingDepth: fn.maxNesting,
            parameterCount: fn.paramCount,
            maintainabilityIndex: Math.round(file.maintainabilityIndex),
            line: fn.startLine,
          });
        }
      }
    }
    return rows;
  }

  async getCodeClones(workspaceRoot: string, minTokens = 25): Promise<readonly CloneGroupRow[]> {
    const groups = await invokeCommand<RustCodeCloneGroup[]>('analysis_code_clones', {
      workspaceRoot,
      minTokens,
    });
    return groups.map((g) => ({
      id: g.id,
      cloneType: g.cloneType === 'type1' ? 'type-1' : 'type-2',
      tokenCount: g.tokenCount,
      lineCount: g.lineCount,
      similarityPct: Math.round(g.similarity * 100),
      refactoringHint: `Extract shared helper (${g.instances.length} occurrences, ${g.tokenCount} tokens)`,
      occurrences: g.instances.map((i) => ({
        filePath: i.relPath,
        startLine: i.startLine,
        endLine: i.endLine,
        snippet: i.snippet,
      })),
    }));
  }

  async getDeadCode(workspaceRoot: string): Promise<readonly DeadCodeRow[]> {
    const issues = await invokeCommand<RustDeadCodeIssue[]>('analysis_dead_code', {
      workspaceRoot,
    });
    return issues.map((item, idx) => {
      const kindMap: Record<string, DeadCodeRow['kind']> = {
        unreachableCode: 'unreachable-code',
        unusedExport: 'unused-export',
        orphanFile: 'orphan-file',
        unusedDependency: 'unused-dependency',
      };
      return {
        id: `dead-live-${idx + 1}`,
        kind: kindMap[item.kind] ?? 'unused-export',
        symbolName: item.symbol ?? item.relPath.split('/').pop() ?? item.relPath,
        filePath: item.relPath,
        line: item.line,
        reason: item.message,
        confidence: item.confidence >= 0.8 ? 'high' : 'medium',
        selected: false,
      };
    });
  }
}

export class TauriArchitectureBackend implements ArchitectureBackendApi {
  async extractGraph(workspaceRoot: string, level: ArchLevel): Promise<BackendArchGraphReport> {
    switch (level) {
      case 'fileImports':
        return invokeCommand<BackendArchGraphReport>('arch_file_import_graph', { workspaceRoot });
      case 'typeComponent':
        return invokeCommand<BackendArchGraphReport>('arch_type_di_graph', { workspaceRoot });
      case 'externalDeps':
        return invokeCommand<BackendArchGraphReport>('arch_lockfile_graph', { workspaceRoot });
      case 'workspace':
      default:
        return invokeCommand<BackendArchGraphReport>('arch_extract_workspace_graph', {
          workspaceRoot,
        });
    }
  }

  async computeImpact(
    workspaceRoot: string,
    level: ArchLevel,
    nodeId: string,
  ): Promise<BackendArchImpactReport> {
    return invokeCommand<BackendArchImpactReport>('arch_impact_analysis', {
      workspaceRoot,
      level,
      nodeId,
    });
  }

  async checkRules(workspaceRoot: string, level: ArchLevel): Promise<BackendArchRulesCheckResult> {
    return invokeCommand<BackendArchRulesCheckResult>('arch_check_rules', {
      workspaceRoot,
      level,
    });
  }

  async exportGraph(report: BackendArchGraphReport, format: 'mermaid' | 'svg'): Promise<string> {
    return invokeCommand<string>('arch_export_graph', { report, format });
  }
}

interface RustScratchFileEntry {
  readonly name: string;
  readonly path: string;
  readonly language: string;
  readonly byteLen: number;
  readonly modifiedMs: number;
}

interface RustTodoEntry {
  readonly filePath: string;
  readonly line: number;
  readonly column: number;
  readonly tag: string;
  readonly text: string;
}

interface RustWorkspaceSsrMatch {
  readonly filePath: string;
  readonly matchItem: {
    readonly line: number;
    readonly startCol: number;
    readonly matchedText: string;
    readonly replacementPreview: string;
    readonly captures: Readonly<Record<string, string>>;
  };
}

interface RustSafeMovePreview {
  readonly oldPath: string;
  readonly newPath: string;
  readonly edits: readonly {
    readonly filePath: string;
    readonly relPath: string;
    readonly line: number;
    readonly oldImport: string;
    readonly newImport: string;
  }[];
  readonly historySnapshotIds: readonly string[];
}

function mapScratchLang(raw: string): ScratchLanguage {
  const lower = raw.toLowerCase();
  if (
    lower === 'json' ||
    lower === 'sql' ||
    lower === 'http' ||
    lower === 'rust' ||
    lower === 'markdown'
  ) {
    return lower;
  }
  return 'typescript';
}

function mapTodoTag(raw: string): TodoTag {
  const upper = raw.toUpperCase();
  if (upper === 'FIXME' || upper === 'HACK' || upper === 'NOTE' || upper === 'BUG') {
    return upper;
  }
  return 'TODO';
}

export class TauriProductivityBackend implements ProductivityBackendApi {
  async listScratches(): Promise<readonly ScratchFileEntry[]> {
    const entries = await invokeCommand<RustScratchFileEntry[]>('core_list_scratches', {
      configDir: null,
    });
    return entries.map((s) => ({
      id: `scratch-${s.name}`,
      name: s.name,
      path: s.path,
      language: mapScratchLang(s.language),
      content: '',
      byteLen: s.byteLen,
      modifiedMs: s.modifiedMs,
      lastRunStatus: 'idle',
    }));
  }

  async createScratch(
    language: ScratchLanguage,
    name?: string,
    initialContent = '',
  ): Promise<ScratchFileEntry> {
    const s = await invokeCommand<RustScratchFileEntry>('core_create_scratch', {
      name: name ?? null,
      language,
      initialContent,
      configDir: null,
    });
    return {
      id: `scratch-${s.name}`,
      name: s.name,
      path: s.path,
      language: mapScratchLang(s.language),
      content: initialContent,
      byteLen: s.byteLen,
      modifiedMs: s.modifiedMs,
      lastRunStatus: 'idle',
    };
  }

  async readScratch(name: string): Promise<string> {
    return invokeCommand<string>('core_read_scratch', { name, configDir: null });
  }

  async saveScratch(name: string, content: string): Promise<ScratchFileEntry> {
    const s = await invokeCommand<RustScratchFileEntry>('core_save_scratch', {
      name,
      content,
      configDir: null,
    });
    return {
      id: `scratch-${s.name}`,
      name: s.name,
      path: s.path,
      language: mapScratchLang(s.language),
      content,
      byteLen: s.byteLen,
      modifiedMs: s.modifiedMs,
      lastRunStatus: 'idle',
    };
  }

  async deleteScratch(name: string): Promise<void> {
    await invokeCommand<void>('core_delete_scratch', { name, configDir: null });
  }

  async scanTodos(workspaceRoot: string, tags?: readonly string[]): Promise<readonly TodoItem[]> {
    const rows = await invokeCommand<RustTodoEntry[]>('core_scan_todos', {
      workspaceRoot,
      tags: tags ? [...tags] : null,
    });
    const normRoot = normalizeSlashes(workspaceRoot).replace(/\/+$/, '');
    return rows.map((t, idx) => {
      const normPath = normalizeSlashes(t.filePath);
      const relPath = normPath.startsWith(`${normRoot}/`)
        ? normPath.slice(normRoot.length + 1)
        : normPath;
      return {
        id: `todo-live-${idx + 1}`,
        filePath: normPath,
        relPath,
        line: t.line,
        column: t.column,
        tag: mapTodoTag(t.tag),
        text: t.text,
      };
    });
  }

  async workspaceStructuralSearch(
    workspaceRoot: string,
    pattern: string,
    replacement?: string,
  ): Promise<readonly SsrMatchEntry[]> {
    const rows = await invokeCommand<RustWorkspaceSsrMatch[]>('core_workspace_structural_search', {
      workspaceRoot,
      pattern,
      replacement: replacement ?? null,
      maxMatches: 200,
    });
    return rows.map((row, idx) => ({
      id: `ssr-live-${idx + 1}`,
      filePath: `${normalizeSlashes(workspaceRoot).replace(/\/+$/, '')}/${row.filePath}`,
      relPath: row.filePath,
      line: row.matchItem.line,
      column: row.matchItem.startCol + 1,
      matchedText: row.matchItem.matchedText,
      replacementPreview: row.matchItem.replacementPreview,
      captures: row.matchItem.captures,
      applied: false,
    }));
  }

  async resolveEditorConfig(filePath: string): Promise<Readonly<Record<string, unknown>>> {
    return invokeCommand<Record<string, unknown>>('core_resolve_editorconfig', { filePath });
  }

  async previewSafeMove(
    workspaceRoot: string,
    oldPath: string,
    newPath: string,
  ): Promise<SafeMovePreview> {
    const preview = await invokeCommand<RustSafeMovePreview>('core_preview_safe_move', {
      workspaceRoot,
      oldPath,
      newPath,
    });
    return {
      sourcePath: preview.oldPath,
      targetPath: preview.newPath,
      impacts: preview.edits.map((e) => ({
        filePath: e.filePath,
        relPath: e.relPath,
        line: e.line,
        oldSpecifier: e.oldImport,
        newSpecifier: e.newImport,
      })),
      backupSnapshotId: preview.historySnapshotIds[0] ?? 'preview-only',
    };
  }

  async applySafeMove(
    workspaceRoot: string,
    oldPath: string,
    newPath: string,
  ): Promise<SafeMovePreview> {
    const preview = await invokeCommand<RustSafeMovePreview>('core_apply_safe_move', {
      workspaceRoot,
      oldPath,
      newPath,
      configDir: null,
    });
    return {
      sourcePath: preview.oldPath,
      targetPath: preview.newPath,
      impacts: preview.edits.map((e) => ({
        filePath: e.filePath,
        relPath: e.relPath,
        line: e.line,
        oldSpecifier: e.oldImport,
        newSpecifier: e.newImport,
      })),
      backupSnapshotId: preview.historySnapshotIds[0] ?? 'applied',
    };
  }

  async checkSafeDelete(workspaceRoot: string, targetPath: string): Promise<SafeDeleteCheckResult> {
    return invokeCommand<SafeDeleteCheckResult>('core_check_safe_delete', {
      workspaceRoot,
      targetPath,
    });
  }

  async listLocalHistory(filePath: string): Promise<readonly TimelineEntry[]> {
    const snaps = await invokeCommand<HistorySnapshot[]>('list_local_history', { filePath });
    return snaps.map((snap) => ({
      id: `lh-${snap.id}`,
      source: 'localHistory',
      filePath: snap.filePath,
      title: snap.label ?? snap.action,
      author: 'Local History',
      timestampMs: snap.timestampMs,
      relativeTime: new Date(snap.timestampMs).toLocaleTimeString(),
      refId: snap.id,
      snapshotContent: '',
    }));
  }
}

interface RustWorkspaceTask {
  readonly id: string;
  readonly label: string;
  readonly command: string;
  readonly args: readonly string[];
  readonly cwd?: string | null;
  readonly group?: string | null;
  readonly isBackground: boolean;
  readonly source: string;
}

interface RustListeningPortInfo {
  readonly port: number;
  readonly protocol: string;
  readonly address: string;
  readonly pid?: number | null;
  readonly processName: string;
  readonly url: string;
}

interface RustProfileStoreState {
  readonly activeProfileId: string;
  readonly activeLayoutId: string;
  readonly profiles: readonly {
    readonly id: string;
    readonly name: string;
    readonly description: string;
    readonly builtin: boolean;
    readonly ideThemeId: string;
    readonly editorSchemeId: string;
    readonly iconThemeId: string;
    readonly keymapProfile: string;
    readonly layoutPresetId: string;
    readonly activeToolWindows: readonly string[];
    readonly formatOnSave: boolean;
  }[];
  readonly layouts: readonly {
    readonly id: string;
    readonly name: string;
    readonly description: string;
    readonly builtin: boolean;
    readonly layout: {
      readonly left?: { readonly open?: boolean; readonly activeTool?: string };
      readonly right?: { readonly open?: boolean; readonly activeTool?: string };
      readonly bottom?: { readonly open?: boolean; readonly activeTool?: string };
    };
  }[];
  readonly projectProfiles?: Readonly<Record<string, string>>;
}

function mapTaskGroup(raw?: string | null): WorkspaceTaskGroup {
  const lower = (raw ?? '').toLowerCase();
  if (lower.includes('build')) return 'build';
  if (lower.includes('test')) return 'test';
  if (lower.includes('service')) return 'service';
  if (lower.includes('dev')) return 'dev';
  return 'other';
}

function mapTaskSource(raw: string): WorkspaceTaskSource {
  if (
    raw === '.dev-commander/tasks.json' ||
    raw === '.vscode/tasks.json' ||
    raw === 'service' ||
    raw === 'npm' ||
    raw === 'cargo'
  ) {
    return raw;
  }
  return '.dev-commander/tasks.json';
}

export class TauriWorkbenchServicesBackend implements WorkbenchServicesBackendApi {
  private lastRawProfileStore: RustProfileStoreState | null = null;

  async loadTasks(workspaceRoot: string): Promise<readonly WorkspaceTaskItem[]> {
    const rows = await invokeCommand<RustWorkspaceTask[]>('core_load_tasks', { workspaceRoot });
    return rows.map((t) => ({
      id: t.id,
      label: t.label,
      command: t.command,
      args: t.args,
      cwd: t.cwd ?? undefined,
      group: mapTaskGroup(t.group),
      source: mapTaskSource(t.source),
      isBackground: t.isBackground,
      status: 'stopped',
      logs: [],
    }));
  }

  async detectListeningPorts(): Promise<readonly ListeningPortItem[]> {
    const rows = await invokeCommand<RustListeningPortInfo[]>('core_detect_listening_ports');
    return rows.map((p) => ({
      port: p.port,
      protocol: p.protocol.toUpperCase() === 'UDP' ? 'UDP' : 'TCP',
      address: p.address,
      pid: p.pid ?? null,
      processName: p.processName,
      url: p.url,
      state: 'listening',
    }));
  }

  async loadProfiles(): Promise<BackendProfileStoreState> {
    const raw = await invokeCommand<RustProfileStoreState>('core_load_profiles', {
      configDir: null,
    });
    this.lastRawProfileStore = raw;
    return this.toFrontendProfileStore(raw);
  }

  async saveProfiles(state: BackendProfileStoreState): Promise<BackendProfileStoreState> {
    const baseLayouts = new Map(
      (this.lastRawProfileStore?.layouts ?? []).map((l) => [l.id, l.layout]),
    );
    const payload = {
      activeProfileId: state.activeProfileId,
      activeLayoutId: state.activeLayoutId,
      profiles: state.profiles.map((p) => ({
        id: p.id,
        name: p.name,
        description: p.description,
        builtin: p.builtin,
        ideThemeId: p.ideThemeId,
        editorSchemeId: p.editorSchemeId,
        iconThemeId: p.iconThemeId,
        keymapProfile: p.keymapProfile,
        layoutPresetId: p.layoutPresetId,
        activeToolWindows: [...p.activeToolWindows],
        formatOnSave: p.formatOnSave,
        editorOptions: {},
      })),
      layouts: state.layouts.map((l) => ({
        id: l.id,
        name: l.name,
        description: l.description,
        builtin: l.builtin,
        layout: baseLayouts.get(l.id) ?? {
          left: { open: l.leftDockOpen, width: 260, activeTool: l.leftToolId },
          right: { open: l.rightDockOpen, width: 300, activeTool: l.rightToolId },
          bottom: { open: l.bottomDockOpen, height: 240, activeTool: l.bottomToolId },
        },
      })),
      projectProfiles: this.lastRawProfileStore?.projectProfiles ?? {},
    };
    const saved = await invokeCommand<RustProfileStoreState>('core_save_profiles', {
      state: payload,
      configDir: null,
    });
    this.lastRawProfileStore = saved;
    return this.toFrontendProfileStore(saved);
  }

  private toFrontendProfileStore(raw: RustProfileStoreState): BackendProfileStoreState {
    const profiles: IdeProfileItem[] = raw.profiles.map((p) => ({
      id: p.id,
      name: p.name,
      description: p.description,
      builtin: p.builtin,
      ideThemeId: p.ideThemeId,
      editorSchemeId: p.editorSchemeId,
      iconThemeId: p.iconThemeId,
      keymapProfile: p.keymapProfile,
      layoutPresetId: p.layoutPresetId,
      formatOnSave: p.formatOnSave,
      activeToolWindows: p.activeToolWindows,
    }));
    const layouts: LayoutPresetItem[] = raw.layouts.map((l) => ({
      id: l.id,
      name: l.name,
      description: l.description,
      builtin: l.builtin,
      leftDockOpen: l.layout.left?.open ?? true,
      leftToolId: l.layout.left?.activeTool ?? 'project',
      rightDockOpen: l.layout.right?.open ?? false,
      rightToolId: l.layout.right?.activeTool ?? 'ai',
      bottomDockOpen: l.layout.bottom?.open ?? true,
      bottomToolId: l.layout.bottom?.activeTool ?? 'terminal',
      editorSplits: 1,
    }));
    return {
      activeProfileId: raw.activeProfileId,
      activeLayoutId: raw.activeLayoutId,
      profiles,
      layouts,
    };
  }
}

export function createSecurityCenterBackend(): SecurityCenterBackendApi | null {
  return isDesktopRuntime() ? new TauriSecurityCenterBackend() : null;
}

export function createCodeAnalysisBackend(): CodeAnalysisBackendApi | null {
  return isDesktopRuntime() ? new TauriCodeAnalysisBackend() : null;
}

export function createArchitectureBackend(): ArchitectureBackendApi | null {
  return isDesktopRuntime() ? new TauriArchitectureBackend() : null;
}

export function createProductivityBackend(): ProductivityBackendApi | null {
  return isDesktopRuntime() ? new TauriProductivityBackend() : null;
}

export function createWorkbenchServicesBackend(): WorkbenchServicesBackendApi | null {
  return isDesktopRuntime() ? new TauriWorkbenchServicesBackend() : null;
}

// ---------------------------------------------------------------------------
// Prompt 057: Real Web Studio (SSE Live Reload & CDP WebSocket) + Live Profiler
// ---------------------------------------------------------------------------

interface RustDevToolsSnapshot {
  readonly consoleLogs: readonly {
    readonly id: string;
    readonly level: string;
    readonly text: string;
    readonly timestampMs: number;
    readonly sourceUrl?: string | null;
    readonly lineNumber?: number | null;
    readonly stackTrace?: readonly {
      readonly functionName: string;
      readonly url: string;
      readonly lineNumber: number;
      readonly columnNumber: number;
      readonly sourceFile?: string | null;
      readonly sourceLine?: number | null;
      readonly sourceColumn?: number | null;
    }[];
  }[];
  readonly networkRequests: readonly {
    readonly requestId: string;
    readonly method: string;
    readonly url: string;
    readonly status: number;
    readonly statusText: string;
    readonly resourceType: string;
    readonly sizeBytes: number;
    readonly durationMs: number;
    readonly startTimestampMs: number;
    readonly requestHeaders: Readonly<Record<string, string>>;
    readonly responseHeaders: Readonly<Record<string, string>>;
    readonly requestBody?: string | null;
    readonly responseBody?: string | null;
  }[];
  readonly domDocument?: RustDomNode | null;
  readonly cssInspections?: Readonly<
    Record<
      string,
      {
        readonly nodeId: number;
        readonly matchedRules: readonly {
          readonly selector: string;
          readonly sourceUrl?: string | null;
          readonly lineNumber?: number | null;
          readonly specificity: readonly number[];
          readonly properties: readonly {
            readonly name: string;
            readonly value: string;
            readonly overridden: boolean;
            readonly variableRef?: string | null;
          }[];
        }[];
        readonly boxModel: {
          readonly contentWidth: number;
          readonly contentHeight: number;
          readonly margin: {
            readonly top: number;
            readonly right: number;
            readonly bottom: number;
            readonly left: number;
          };
          readonly border: { readonly top: number };
          readonly padding: { readonly top: number; readonly left: number };
        };
      }
    >
  >;
}

interface RustDomNode {
  readonly nodeId: number;
  readonly nodeType: number;
  readonly nodeName: string;
  readonly localName: string;
  readonly attributes?: Readonly<Record<string, string>>;
  readonly children?: readonly RustDomNode[];
}

interface RustCdpStreamMessage {
  readonly kind: string;
  readonly method: string;
  readonly snapshot: RustDevToolsSnapshot;
}

interface RustApiExplorerTree {
  readonly kind: string;
  readonly title: string;
  readonly endpoints: readonly {
    readonly id: string;
    readonly method: string;
    readonly path: string;
    readonly summary?: string | null;
    readonly tags?: readonly string[];
    readonly requestBodyExample?: string | null;
    readonly securitySchemes?: readonly string[];
  }[];
}

function mapConsoleLevel(raw: string): DevToolsConsoleLevel {
  const lower = raw.toLowerCase();
  if (lower === 'error') return 'error';
  if (lower === 'warn' || lower === 'warning') return 'warn';
  if (lower === 'info') return 'info';
  return 'log';
}

function mapNetworkMethod(raw: string): DevToolsNetworkRow['method'] {
  const upper = raw.toUpperCase();
  if (
    upper === 'POST' ||
    upper === 'PUT' ||
    upper === 'PATCH' ||
    upper === 'DELETE' ||
    upper === 'WS'
  ) {
    return upper;
  }
  return 'GET';
}

function mapNetworkResourceType(raw: string): DevToolsNetworkRow['resourceType'] {
  const lower = raw.toLowerCase();
  if (lower.includes('xhr')) return 'xhr';
  if (lower.includes('doc')) return 'document';
  if (lower.includes('script')) return 'script';
  if (lower.includes('style')) return 'stylesheet';
  if (lower.includes('ws') || lower.includes('websocket')) return 'ws';
  return 'fetch';
}

function mapRustDevToolsSnapshot(snap: RustDevToolsSnapshot): BackendDevToolsSnapshot {
  const consoleRows: DevToolsConsoleRow[] = (snap.consoleLogs ?? []).map((log) => ({
    id: log.id,
    level: mapConsoleLevel(log.level),
    timestamp: new Date(log.timestampMs || Date.now()).toLocaleTimeString(),
    message: log.text,
    sourceOrigin: log.sourceUrl ? `${log.sourceUrl}:${log.lineNumber ?? 1}` : 'cdp:console',
    stackFrames: (log.stackTrace ?? []).map((f) => ({
      functionName: f.functionName || '(anonymous)',
      filePath: f.sourceFile ?? f.url,
      relPath: f.sourceFile ?? f.url,
      line: f.sourceLine ?? f.lineNumber ?? 1,
      column: f.sourceColumn ?? f.columnNumber ?? 1,
    })),
  }));

  const firstTs = snap.networkRequests?.[0]?.startTimestampMs ?? 0;
  const networkRows: DevToolsNetworkRow[] = (snap.networkRequests ?? []).map((r) => {
    let path = r.url;
    try {
      const parsed = new URL(r.url);
      path = `${parsed.pathname}${parsed.search}`;
    } catch {
      // Keep raw path when relative.
    }
    return {
      id: r.requestId,
      method: mapNetworkMethod(r.method),
      url: r.url,
      path,
      status: r.status || 0,
      statusText: r.statusText || '',
      resourceType: mapNetworkResourceType(r.resourceType),
      sizeBytes: r.sizeBytes,
      durationMs: Math.round(r.durationMs),
      startOffsetMs: Math.max(0, Math.round(r.startTimestampMs - firstTs)),
      requestHeaders: Object.entries(r.requestHeaders ?? {}).map(([name, value]) => ({
        name,
        value,
      })),
      responseHeaders: Object.entries(r.responseHeaders ?? {}).map(([name, value]) => ({
        name,
        value,
      })),
      requestBody: r.requestBody ?? undefined,
      responsePreview: r.responseBody ?? '',
    };
  });

  const domNodes: DevToolsDomNode[] = [];
  const cssMap = snap.cssInspections ?? {};
  const flattenDom = (node: RustDomNode, depth: number): void => {
    const css = cssMap[String(node.nodeId)];
    const classAttr = node.attributes?.['class'] ?? '';
    const attributes = Object.entries(node.attributes ?? {}).map(([name, value]) => ({
      name,
      value,
    }));
    domNodes.push({
      id: `dom-${node.nodeId}`,
      tag: node.localName || node.nodeName.toLowerCase(),
      idAttr: node.attributes?.['id'],
      classes: classAttr.split(/\s+/).filter(Boolean),
      attributes,
      depth,
      sourceFile: '',
      relPath: '',
      sourceLine: 1,
      boxModel: css
        ? {
            marginTop: Math.round(css.boxModel.margin.top),
            marginRight: Math.round(css.boxModel.margin.right),
            marginBottom: Math.round(css.boxModel.margin.bottom),
            marginLeft: Math.round(css.boxModel.margin.left),
            borderTop: Math.round(css.boxModel.border.top),
            borderRight: Math.round(css.boxModel.border.top),
            borderBottom: Math.round(css.boxModel.border.top),
            borderLeft: Math.round(css.boxModel.border.top),
            paddingTop: Math.round(css.boxModel.padding.top),
            paddingRight: Math.round(css.boxModel.padding.left),
            paddingBottom: Math.round(css.boxModel.padding.top),
            paddingLeft: Math.round(css.boxModel.padding.left),
            contentWidth: Math.round(css.boxModel.contentWidth),
            contentHeight: Math.round(css.boxModel.contentHeight),
          }
        : {
            marginTop: 0,
            marginRight: 0,
            marginBottom: 0,
            marginLeft: 0,
            borderTop: 0,
            borderRight: 0,
            borderBottom: 0,
            borderLeft: 0,
            paddingTop: 0,
            paddingRight: 0,
            paddingBottom: 0,
            paddingLeft: 0,
            contentWidth: 0,
            contentHeight: 0,
          },
      matchedRules: (css?.matchedRules ?? []).map((rule, idx) => ({
        id: `rule-${node.nodeId}-${idx}`,
        selector: rule.selector,
        specificity: `(${rule.specificity.join(',')})`,
        sourceFile: rule.sourceUrl ?? '',
        relPath: rule.sourceUrl ?? '',
        sourceLine: rule.lineNumber ?? 1,
        declarations: rule.properties.map((p) => ({
          property: p.name,
          value: p.value,
          resolvedValue: p.variableRef ?? undefined,
          enabled: true,
          overridden: p.overridden,
        })),
      })),
    });
    for (const child of node.children ?? []) {
      if (domNodes.length < 250) {
        flattenDom(child, depth + 1);
      }
    }
  };
  if (snap.domDocument) {
    flattenDom(snap.domDocument, 0);
  }

  return { consoleRows, networkRows, domNodes };
}

export class TauriWebStudioBackend implements WebStudioBackendApi {
  async startPreviewServer(
    rootDir: string,
    port = 0,
    injectLiveReload = true,
  ): Promise<PreviewServerHandle> {
    return invokeCommand<PreviewServerHandle>('devtools_start_preview_server', {
      rootDir,
      port,
      injectLiveReload,
    });
  }

  async stopPreviewServer(serverId: string): Promise<boolean> {
    return invokeCommand<boolean>('devtools_stop_preview_server', { serverId });
  }

  async listPreviewServers(): Promise<readonly PreviewServerHandle[]> {
    return invokeCommand<PreviewServerHandle[]>('devtools_list_preview_servers');
  }

  async discoverCdpTargets(port: number): Promise<readonly CdpTargetDescriptor[]> {
    return invokeCommand<CdpTargetDescriptor[]>('devtools_discover_cdp_targets', { port });
  }

  async connectCdp(
    wsUrl: string,
    onUpdate: (snapshot: BackendDevToolsSnapshot) => void,
  ): Promise<BackendDevToolsSnapshot> {
    const onEvent = createIpcChannel<RustCdpStreamMessage>((msg) => {
      onUpdate(mapRustDevToolsSnapshot(msg.snapshot));
    });
    const raw = await invokeCommand<RustDevToolsSnapshot>('devtools_cdp_connect', {
      wsUrl,
      onEvent,
    });
    return mapRustDevToolsSnapshot(raw);
  }

  async disconnectCdp(): Promise<boolean> {
    return invokeCommand<boolean>('devtools_cdp_disconnect');
  }

  async evaluateCdp(expression: string): Promise<BackendCdpEvalResult> {
    return invokeCommand<BackendCdpEvalResult>('devtools_cdp_evaluate', { expression });
  }

  async getDom(depth = 4): Promise<BackendDevToolsSnapshot> {
    const raw = await invokeCommand<RustDevToolsSnapshot>('devtools_cdp_get_dom', { depth });
    return mapRustDevToolsSnapshot(raw);
  }

  async inspectNode(nodeId: number): Promise<BackendDevToolsSnapshot> {
    const raw = await invokeCommand<RustDevToolsSnapshot>('devtools_cdp_inspect_node', { nodeId });
    return mapRustDevToolsSnapshot(raw);
  }

  async reloadCdp(ignoreCache = false): Promise<void> {
    await invokeCommand<void>('devtools_cdp_reload', { ignoreCache });
  }

  async parseApiSpec(spec: string, isGraphql: boolean): Promise<readonly ApiExplorerEndpoint[]> {
    const tree = await invokeCommand<RustApiExplorerTree>('http_parse_api_spec', {
      spec,
      isGraphql,
    });
    return (tree.endpoints ?? []).map((ep) => {
      const upper = ep.method.toUpperCase();
      const method: ApiExplorerEndpoint['method'] =
        upper === 'POST' ||
        upper === 'PUT' ||
        upper === 'PATCH' ||
        upper === 'DELETE' ||
        upper === 'QUERY' ||
        upper === 'MUTATION'
          ? upper
          : isGraphql
            ? 'QUERY'
            : 'GET';
      return {
        id: ep.id,
        protocol: isGraphql ? 'graphql' : 'openapi3',
        group: ep.tags?.[0] ?? tree.title ?? 'API',
        method,
        path: ep.path,
        summary: ep.summary ?? `${ep.method} ${ep.path}`,
        authRequired: (ep.securitySchemes?.length ?? 0) > 0,
        requestSchema: '{}',
        responseSchema: '{}',
        sampleBody: ep.requestBodyExample ?? undefined,
        sourceFile: '',
        relPath: isGraphql ? 'schema.graphql' : 'openapi.json',
        sourceLine: 1,
      };
    });
  }
}

interface RustHeapSnapshotDeltaRow {
  readonly constructorName: string;
  readonly deltaObjects: number;
  readonly deltaShallowBytes: number;
  readonly deltaRetainedBytes: number;
  readonly isSuspectedLeak: boolean;
}

interface RustOsProcessInfo {
  readonly pid: number;
  readonly name: string;
  readonly commandLine: string;
  readonly debugPort?: number | null;
  readonly runtime: string;
}

function mapProcessRuntime(raw: string): AttachProcessItem['runtime'] {
  const lower = raw.toLowerCase();
  if (lower.includes('node') || lower.includes('bun')) return 'Node';
  if (lower.includes('deno')) return 'Deno';
  if (lower.includes('chrome') || lower.includes('chromium') || lower.includes('edge')) {
    return 'Chromium';
  }
  if (lower.includes('python')) return 'Python';
  return 'Rust';
}

export class TauriProfilerBackend implements ProfilerBackendApi {
  async loadCpuProfileFile(filePath: string): Promise<BackendCpuProfileReport> {
    return invokeCommand<BackendCpuProfileReport>('profile_load_cpu_file', { filePath });
  }

  async compareCpuProfileFiles(
    beforePath: string,
    afterPath: string,
    normalized: boolean,
  ): Promise<readonly BackendDiffFlameNode[]> {
    return invokeCommand<BackendDiffFlameNode[]>('profile_compare_cpu_files', {
      beforePath,
      afterPath,
      normalized,
    });
  }

  async loadHeapSnapshotFile(filePath: string): Promise<BackendHeapSnapshotReport> {
    return invokeCommand<BackendHeapSnapshotReport>('profile_load_heap_file', { filePath });
  }

  async compareHeapSnapshotFiles(
    beforePath: string,
    afterPath: string,
  ): Promise<readonly HeapDeltaEntry[]> {
    const rows = await invokeCommand<RustHeapSnapshotDeltaRow[]>('profile_compare_heap_files', {
      beforePath,
      afterPath,
    });
    return rows.map((r, idx) => ({
      id: `heap-delta-${idx + 1}`,
      constructorName: r.constructorName,
      category: r.isSuspectedLeak ? 'Leak Suspect' : 'Heap Delta',
      snapshotACount: 0,
      snapshotBCount: Math.max(0, r.deltaObjects),
      countDelta: r.deltaObjects,
      shallowSizeKb: Math.round(r.deltaShallowBytes / 1024),
      retainedSizeKb: Math.round(r.deltaRetainedBytes / 1024),
      retainedDeltaKb: Math.round(r.deltaRetainedBytes / 1024),
      leakSuspect: r.isSuspectedLeak,
      filePath: afterPath,
      relPath: afterPath.split('/').pop() ?? afterPath,
      line: 1,
    }));
  }

  async captureV8CpuProfile(wsUrl: string, durationMs = 3_000): Promise<BackendCpuProfileReport> {
    return invokeCommand<BackendCpuProfileReport>('profile_capture_v8_cpu', {
      wsUrl,
      durationMs,
    });
  }

  async captureV8HeapSnapshot(wsUrl: string): Promise<BackendHeapSnapshotReport> {
    return invokeCommand<BackendHeapSnapshotReport>('profile_capture_v8_heap', { wsUrl });
  }

  async detectNativeProfilers(): Promise<readonly BackendNativeProfilerTool[]> {
    return invokeCommand<BackendNativeProfilerTool[]>('profile_detect_native_profilers');
  }

  async listAttachableProcesses(): Promise<readonly AttachProcessItem[]> {
    const rows = await invokeCommand<RustOsProcessInfo[]>('debug_list_attachable_processes');
    return rows.map((p) => {
      const runtime = mapProcessRuntime(p.runtime);
      return {
        pid: p.pid,
        name: p.name,
        runtime,
        commandLine: p.commandLine,
        debugPort: p.debugPort ?? null,
        cpuPct: 0,
        memoryMb: 0,
        requiresElevatedPermission: runtime === 'Rust',
      };
    });
  }

  async getIdeSelfProfile(): Promise<BackendIdeSelfProfileReport> {
    return invokeCommand<BackendIdeSelfProfileReport>('profile_ide_self');
  }

  async recordEditorFrame(frameMs: number): Promise<void> {
    await invokeCommand<void>('profile_record_editor_frame', { frameMs });
  }

  async resetIdeSelfProfile(): Promise<BackendIdeSelfProfileReport> {
    return invokeCommand<BackendIdeSelfProfileReport>('profile_reset_ide_self');
  }

  async pickFile(title: string, extensions: readonly string[]): Promise<string | null> {
    return invokeCommand<string | null>('pick_file_dialog', {
      title,
      extensions: [...extensions],
    });
  }
}

export function createWebStudioBackend(): WebStudioBackendApi | null {
  return isDesktopRuntime() ? new TauriWebStudioBackend() : null;
}

export function createProfilerBackend(): ProfilerBackendApi | null {
  return isDesktopRuntime() ? new TauriProfilerBackend() : null;
}

// ---------------------------------------------------------------------------
// Prompt 058: Real Open VSX Marketplace, WASM Sandbox, Remote SSH/K8s & Live Share
// ---------------------------------------------------------------------------

interface RustMarketplaceListing {
  readonly id: string;
  readonly name: string;
  readonly publisher: string;
  readonly verifiedPublisher: boolean;
  readonly version: string;
  readonly availableVersions: readonly string[];
  readonly description: string;
  readonly readmeMarkdown: string;
  readonly changelogMarkdown: string;
  readonly categories: readonly string[];
  readonly registry: 'openVsx' | 'devCommander' | 'private';
  readonly downloads: number;
  readonly rating: number;
  readonly updatedAt: string;
  readonly engineRequirement: string;
  readonly sha256: string;
  readonly permissions: readonly string[];
}

interface RustMarketplaceSearchResult {
  readonly items: readonly RustMarketplaceListing[];
  readonly totalCount: number;
}

interface RustInstalledPackageLock {
  readonly id: string;
  readonly version: string;
  readonly pinned: boolean;
  readonly sha256: string;
  readonly previousVersion?: string | null;
  readonly approvedPermissions: readonly string[];
}

interface RustInstalledVsixResult {
  readonly lock: RustInstalledPackageLock;
  readonly installDir: string;
  readonly extractedFiles: readonly string[];
  readonly bytesDownloaded: number;
}

interface RustSandboxHostState {
  readonly extensionId: string;
  readonly commands: readonly { readonly id: string; readonly title: string }[];
  readonly statusBarItems: readonly { readonly id: string; readonly text: string }[];
  readonly editorDecorations: readonly {
    readonly filePath: string;
    readonly line: number;
    readonly message: string;
  }[];
  readonly fuelConsumed: number;
  readonly memoryUsedBytes: number;
}

interface RustWasmSecurityProbeResult {
  readonly extensionId: string;
  readonly ok: boolean;
  readonly blockedReason?: string | null;
  readonly fuelConsumed: number;
  readonly fuelLimit: number;
  readonly durationMs: number;
}

function mapMarketplaceCategoryToRust(cat: MarketplaceCategory): string | null {
  switch (cat) {
    case 'All':
      return null;
    case 'Themes':
      return 'themes';
    case 'Icons':
      return 'icons';
    case 'Languages':
      return 'languages';
    case 'LSP':
      return 'lsp';
    case 'Linters & Formatters':
      return 'lintersAndFormatters';
    case 'Snippets':
      return 'snippets';
    case 'Git':
      return 'git';
    case 'AI & MCP':
      return 'aiAndMcp';
    case 'Tools':
      return 'tools';
    case 'Keymaps':
      return 'keymaps';
  }
}

function mapRustCategoryToUi(raw: string | undefined): Exclude<MarketplaceCategory, 'All'> {
  switch (raw) {
    case 'themes':
      return 'Themes';
    case 'icons':
      return 'Icons';
    case 'languages':
      return 'Languages';
    case 'lsp':
      return 'LSP';
    case 'lintersAndFormatters':
      return 'Linters & Formatters';
    case 'snippets':
      return 'Snippets';
    case 'git':
      return 'Git';
    case 'aiAndMcp':
      return 'AI & MCP';
    case 'keymaps':
      return 'Keymaps';
    default:
      return 'Tools';
  }
}

function mapRustLockToUi(lock: RustInstalledPackageLock): InstalledExtLock {
  return {
    listingId: lock.id,
    installedVersion: lock.version,
    previousVersion: lock.previousVersion ?? null,
    pinnedVersion: lock.pinned ? lock.version : null,
    sha256Verified: lock.sha256.length === 64,
    verifiedSha256: lock.sha256,
    grantedPermissions: [...lock.approvedPermissions],
    installedAt: new Date().toISOString(),
    autoUpdate: !lock.pinned,
  };
}

export class TauriMarketplaceBackend implements MarketplaceBackendApi {
  async searchLive(
    query: string,
    category: MarketplaceCategory,
    sortBy: MarketplaceSortKind,
  ): Promise<readonly MarketplaceListingItem[]> {
    const sortMap: Record<MarketplaceSortKind, string> = {
      relevance: 'relevance',
      downloads: 'downloads',
      rating: 'rating',
      updated: 'recentlyUpdated',
    };
    const res = await invokeCommand<RustMarketplaceSearchResult>('marketplace_search_live', {
      query: {
        query,
        category: mapMarketplaceCategoryToRust(category),
        registry: null,
        sortBy: sortMap[sortBy],
        page: 1,
        pageSize: 30,
      },
      baseUrl: null,
    });
    return res.items.map((item) => ({
      id: item.id,
      name: item.name,
      publisher: item.publisher,
      verifiedPublisher: item.verifiedPublisher,
      registry: item.registry,
      category: mapRustCategoryToUi(item.categories[0]),
      summary: item.description,
      readmeMarkdown: item.readmeMarkdown,
      latestVersion: item.version,
      downloads: item.downloads,
      rating: item.rating,
      ratingCount: 0,
      updatedAt: item.updatedAt,
      license: 'Open VSX',
      minEngine: item.engineRequirement,
      sha256: item.sha256,
      signedEd25519: item.verifiedPublisher,
      icon: 'store',
      permissions: [...item.permissions],
      contributions: [],
      versions: (item.availableVersions.length > 0 ? item.availableVersions : [item.version]).map(
        (v) => ({
          version: v,
          releasedAt: item.updatedAt,
          sha256: item.sha256,
          changelog: item.changelogMarkdown,
          minEngine: item.engineRequirement,
        }),
      ),
    }));
  }

  async listInstalledLocks(): Promise<readonly InstalledExtLock[]> {
    const locks = await invokeCommand<RustInstalledPackageLock[]>(
      'marketplace_list_installed_locks',
      { configDir: null },
    );
    return locks.map(mapRustLockToUi);
  }

  async installVsix(
    packageId: string,
    version: string | undefined,
    expectedSha256: string | undefined,
    workspaceTrusted: boolean,
  ): Promise<InstalledExtLock> {
    const result = await invokeCommand<RustInstalledVsixResult>('marketplace_install_vsix', {
      request: {
        packageId,
        version: version ?? null,
        downloadUrl: null,
        expectedSha256: expectedSha256 ?? null,
        workspaceTrusted,
        approvedPermissions: [],
      },
      baseUrl: null,
      configDir: null,
    });
    return mapRustLockToUi(result.lock);
  }

  async pinPackage(packageId: string, pinned: boolean): Promise<InstalledExtLock> {
    const lock = await invokeCommand<RustInstalledPackageLock>('marketplace_pin_package', {
      packageId,
      pinned,
      configDir: null,
    });
    return mapRustLockToUi(lock);
  }

  async uninstallPackage(packageId: string): Promise<void> {
    await invokeCommand<RustInstalledPackageLock>('marketplace_uninstall_package', {
      packageId,
      configDir: null,
    });
  }

  async runSampleWasmSandbox(
    workspaceRoot: string,
    extensionId?: string,
  ): Promise<SandboxDemoResult> {
    const start = performance.now();
    const state = await invokeCommand<RustSandboxHostState>('marketplace_run_wasm_sandbox', {
      workspaceRoot,
      extensionId: extensionId ?? null,
      wasmWatOrBase64: null,
      capabilities: null,
      maxFuel: 50_000,
    });
    const dec = state.editorDecorations[0];
    return {
      extensionId: state.extensionId,
      ok: true,
      registeredCommand: state.commands[0]?.id ?? null,
      statusBarText: state.statusBarItems[0]?.text ?? null,
      editorDecoration: dec ? `${dec.filePath}:${dec.line} ${dec.message}` : null,
      fuelConsumed: state.fuelConsumed,
      fuelLimit: 50_000,
      blockedReason: null,
      durationMs: Math.max(1, Math.round(performance.now() - start)),
    };
  }

  async runWasmSecurityProbe(
    workspaceRoot: string,
    attackKind: SandboxSecurityAttackKind,
  ): Promise<SandboxDemoResult> {
    const res = await invokeCommand<RustWasmSecurityProbeResult>(
      'marketplace_run_wasm_security_probe',
      { workspaceRoot, attackKind },
    );
    return {
      extensionId: res.extensionId,
      ok: res.ok,
      registeredCommand: null,
      statusBarText: null,
      editorDecoration: null,
      fuelConsumed: res.fuelConsumed,
      fuelLimit: res.fuelLimit,
      blockedReason: res.blockedReason ?? null,
      durationMs: res.durationMs,
    };
  }
}

interface RustSshHostConfig {
  readonly alias: string;
  readonly hostName?: string | null;
  readonly user?: string | null;
  readonly port?: number | null;
  readonly identityFile?: string | null;
  readonly proxyJump?: string | null;
  readonly forwardAgent: boolean;
  readonly localForwards: readonly string[];
  readonly remoteForwards: readonly string[];
}

interface RustSftpEntry {
  readonly name: string;
  readonly path: string;
  readonly isDir: boolean;
  readonly sizeBytes: number;
  readonly permissions: string;
  readonly modifiedMs: number;
}

interface RustActiveSshTunnelInfo {
  readonly id: string;
  readonly hostAlias: string;
  readonly kind: 'local' | 'remote' | 'dynamicSocks';
  readonly localPort: number;
  readonly remoteTarget: string;
  readonly active: boolean;
}

interface RustDevContainerConfig {
  readonly name: string;
  readonly image?: string | null;
  readonly dockerComposeFile: readonly string[];
  readonly service?: string | null;
  readonly workspaceFolder?: string | null;
  readonly forwardPorts: readonly number[];
  readonly postCreateCommand?: string | null;
  readonly sourcePath?: string | null;
}

interface RustKubeConfigSummary {
  readonly currentContext?: string | null;
  readonly contexts: readonly {
    readonly name: string;
    readonly cluster: string;
    readonly namespace: string;
    readonly user: string;
    readonly isProduction: boolean;
  }[];
  readonly clusters: readonly { readonly name: string; readonly server: string }[];
}

interface RustK8sPodInfo {
  readonly name: string;
  readonly namespace: string;
  readonly status: string;
  readonly ready: string;
  readonly restarts: number;
  readonly cpu: string;
  readonly memory: string;
  readonly age: string;
  readonly node: string;
  readonly containers: readonly string[];
}

interface RustK8sWorkloadInfo {
  readonly kind: string;
  readonly name: string;
  readonly namespace: string;
  readonly desiredReplicas: number;
  readonly readyReplicas: number;
  readonly image: string;
  readonly age: string;
}

interface RustK8sServiceInfo {
  readonly name: string;
  readonly namespace: string;
  readonly serviceType: string;
  readonly clusterIp: string;
  readonly ports: readonly string[];
}

interface RustK8sSecretEntry {
  readonly name: string;
  readonly namespace: string;
  readonly secretType: string;
  readonly data: Readonly<Record<string, string>>;
  readonly masked: boolean;
  readonly age: string;
}

interface RustHelmReleaseInfo {
  readonly name: string;
  readonly namespace: string;
  readonly chart: string;
  readonly appVersion: string;
  readonly revision: number;
  readonly status: string;
  readonly updated: string;
}

function mapUiHostToRust(host: SshHostItem): RustSshHostConfig {
  return {
    alias: host.alias,
    hostName: host.hostName || null,
    user: host.user || null,
    port: host.port || null,
    identityFile: host.identityFile || null,
    proxyJump: host.proxyJump,
    forwardAgent: host.authMethod === 'ssh-agent',
    localForwards: [],
    remoteForwards: [],
  };
}

function mapUiTunnelToRust(tunnel: SshTunnelItem) {
  const [rHost, rPortRaw] = tunnel.remoteTarget.split(':');
  const rPort = Number.parseInt(rPortRaw ?? '', 10);
  return {
    id: tunnel.id,
    kind: tunnel.kind === 'dynamic' ? 'dynamicSocks' : tunnel.kind,
    bindAddress: '127.0.0.1',
    localPort: tunnel.localPort,
    remoteHost: tunnel.kind === 'dynamic' ? null : rHost || '127.0.0.1',
    remotePort:
      tunnel.kind === 'dynamic' ? null : Number.isFinite(rPort) ? rPort : tunnel.localPort,
    label: tunnel.hostAlias,
  };
}

export class TauriRemoteK8sBackend implements RemoteK8sBackendApi {
  async listSshHosts(): Promise<readonly SshHostItem[]> {
    const rows = await invokeCommand<RustSshHostConfig[]>('remote_list_ssh_hosts_live');
    return rows.map((h) => ({
      id: `ssh-${h.alias}`,
      alias: h.alias,
      hostName: h.hostName ?? h.alias,
      user: h.user ?? 'root',
      port: h.port ?? 22,
      identityFile: h.identityFile ?? '~/.ssh/id_ed25519',
      proxyJump: h.proxyJump ?? null,
      authMethod: h.forwardAgent ? 'ssh-agent' : h.identityFile ? 'key-file' : 'interactive',
      remoteWorkspacePath: '/',
      status: 'disconnected',
    }));
  }

  async listSftpDir(hostAlias: string, path: string): Promise<readonly SftpRemoteEntry[]> {
    const entries = await invokeCommand<RustSftpEntry[]>('remote_list_sftp_dir_live', {
      hostAlias,
      path,
    });
    return entries.map((e) => ({
      path: e.path,
      name: e.isDir ? `${e.name}/` : e.name,
      kind: e.isDir ? 'dir' : 'file',
      sizeBytes: e.sizeBytes,
      permissions: e.permissions,
      modifiedAt: e.modifiedMs > 0 ? new Date(e.modifiedMs).toISOString().slice(0, 16) : '-',
      localMirrorPath: e.name,
    }));
  }

  async buildSshCommand(
    host: SshHostItem,
    tunnels: readonly SshTunnelItem[],
  ): Promise<readonly string[]> {
    return invokeCommand<string[]>('remote_build_ssh_command', {
      host: mapUiHostToRust(host),
      tunnels: tunnels.map(mapUiTunnelToRust),
    });
  }

  async startSshTunnel(host: SshHostItem, tunnel: SshTunnelItem): Promise<SshTunnelItem> {
    const started = await invokeCommand<RustActiveSshTunnelInfo>('remote_start_ssh_tunnel', {
      host: mapUiHostToRust(host),
      tunnel: mapUiTunnelToRust(tunnel),
    });
    return {
      id: started.id,
      hostAlias: started.hostAlias,
      kind: started.kind === 'dynamicSocks' ? 'dynamic' : started.kind,
      localPort: started.localPort,
      remoteTarget: started.remoteTarget,
      active: started.active,
    };
  }

  async stopSshTunnel(tunnelId: string): Promise<boolean> {
    return invokeCommand<boolean>('remote_stop_ssh_tunnel', { tunnelId });
  }

  async listSshTunnels(): Promise<readonly SshTunnelItem[]> {
    const list = await invokeCommand<RustActiveSshTunnelInfo[]>('remote_list_ssh_tunnels');
    return list.map((t) => ({
      id: t.id,
      hostAlias: t.hostAlias,
      kind: t.kind === 'dynamicSocks' ? 'dynamic' : t.kind,
      localPort: t.localPort,
      remoteTarget: t.remoteTarget,
      active: t.active,
    }));
  }

  async discoverDevContainers(workspaceRoot: string): Promise<readonly DevContainerItem[]> {
    const configs = await invokeCommand<RustDevContainerConfig[]>('remote_discover_devcontainers', {
      workspaceRoot,
    });
    return configs.map((c, idx) => ({
      id: `dc-${idx + 1}-${c.name.toLowerCase().replace(/[^a-z0-9]+/g, '-')}`,
      name: c.name,
      configPath: c.sourcePath ?? '.devcontainer/devcontainer.json',
      sourceKind: c.dockerComposeFile.length > 0 ? 'compose' : c.image ? 'image' : 'dockerfile',
      imageOrService:
        c.image ??
        (c.dockerComposeFile.length > 0
          ? `${c.dockerComposeFile[0]} (${c.service ?? 'app'})`
          : 'Dockerfile'),
      workspaceFolder: c.workspaceFolder ?? '/workspaces/project',
      forwardPorts: [...c.forwardPorts],
      postCreateCommand: c.postCreateCommand ?? null,
      status: 'stopped',
    }));
  }

  async startDevContainer(
    workspaceRoot: string,
    item: DevContainerItem,
    workspaceTrusted: boolean,
    onLog: (line: string) => void,
  ): Promise<{ readonly started: boolean; readonly containerId: string | null }> {
    const channel = createIpcChannel<string>(onLog);
    const res = await invokeCommand<{
      readonly started: boolean;
      readonly containerId?: string | null;
    }>('remote_start_devcontainer_live', {
      workspaceRoot,
      config: {
        name: item.name,
        image: item.sourceKind === 'image' ? item.imageOrService : null,
        build: null,
        dockerComposeFile: item.sourceKind === 'compose' ? ['docker-compose.yml'] : [],
        service: null,
        workspaceFolder: item.workspaceFolder,
        forwardPorts: [...item.forwardPorts],
        remoteEnv: {},
        initializeCommand: null,
        onCreateCommand: null,
        updateContentCommand: null,
        postCreateCommand: item.postCreateCommand,
        postStartCommand: null,
        postAttachCommand: null,
        features: [],
        runArgs: [],
        mounts: [],
        sourcePath: item.configPath,
      },
      workspaceTrusted,
      configDir: null,
      onLog: channel,
    });
    return { started: res.started, containerId: res.containerId ?? null };
  }

  async generateDevContainerTemplate(kind: DevContainerTemplateKind): Promise<string> {
    const rustKind = kind === 'node-ts' ? 'nodeTypeScript' : kind === 'rust' ? 'rust' : 'fullstack';
    return invokeCommand<string>('remote_generate_devcontainer_template', { kind: rustKind });
  }

  async loadKubeConfig(): Promise<{
    readonly currentContext: string | null;
    readonly contexts: readonly KubeContextOption[];
  }> {
    const summary = await invokeCommand<RustKubeConfigSummary>('k8s_load_kubeconfig', {
      extraProdPatterns: null,
    });
    const clusterServers = new Map(summary.clusters.map((c) => [c.name, c.server]));
    return {
      currentContext: summary.currentContext ?? null,
      contexts: summary.contexts.map((c) => ({
        name: c.name,
        cluster: c.cluster,
        user: c.user,
        defaultNamespace: c.namespace || 'default',
        namespaces: [c.namespace || 'default'],
        isProduction: c.isProduction,
        serverUrl: clusterServers.get(c.cluster) ?? '',
      })),
    };
  }

  async listNamespaces(context: string | null): Promise<readonly string[]> {
    return invokeCommand<string[]>('k8s_list_namespaces_live', { context });
  }

  async listWorkloadsAndPods(
    context: string | null,
    namespace: string,
  ): Promise<readonly K8sWorkloadRow[]> {
    const [pods, workloads, services] = await Promise.all([
      invokeCommand<RustK8sPodInfo[]>('k8s_list_pods_live', { context, namespace }),
      invokeCommand<RustK8sWorkloadInfo[]>('k8s_list_workloads_live', { context, namespace }).catch(
        () => [],
      ),
      invokeCommand<RustK8sServiceInfo[]>('k8s_list_services_live', { context, namespace }).catch(
        () => [],
      ),
    ]);

    const rows: K8sWorkloadRow[] = [];
    for (const p of pods) {
      const status =
        p.status === 'Running' ||
        p.status === 'Pending' ||
        p.status === 'CrashLoopBackOff' ||
        p.status === 'Active' ||
        p.status === 'Degraded'
          ? p.status
          : 'Pending';
      rows.push({
        id: `pod-${p.namespace}-${p.name}`,
        name: p.name,
        kind: 'Pod',
        namespace: p.namespace,
        status,
        ready: p.ready,
        restarts: p.restarts,
        cpu: p.cpu,
        memory: p.memory,
        age: p.age,
        node: p.node,
        replicas: 1,
        containers: [...p.containers],
        ports: [8080],
      });
    }
    for (const w of workloads) {
      const kind = w.kind === 'statefulSet' ? 'StatefulSet' : 'Deployment';
      rows.push({
        id: `wl-${w.namespace}-${w.name}`,
        name: w.name,
        kind,
        namespace: w.namespace,
        status: w.readyReplicas >= w.desiredReplicas ? 'Running' : 'Degraded',
        ready: `${w.readyReplicas}/${w.desiredReplicas}`,
        restarts: 0,
        cpu: '-',
        memory: '-',
        age: w.age,
        node: 'cluster-wide',
        replicas: w.desiredReplicas,
        containers: [w.image],
        ports: [8080],
      });
    }
    for (const s of services) {
      const parsedPorts = s.ports
        .map((p) => Number.parseInt(p.split(':')[0] ?? '', 10))
        .filter((n) => Number.isFinite(n));
      rows.push({
        id: `svc-${s.namespace}-${s.name}`,
        name: s.name,
        kind: 'Service',
        namespace: s.namespace,
        status: 'Active',
        ready: s.clusterIp,
        restarts: 0,
        cpu: '-',
        memory: '-',
        age: '-',
        node: s.serviceType,
        replicas: 1,
        containers: [],
        ports: parsedPorts,
      });
    }
    return rows;
  }

  async listSecretsMasked(
    context: string | null,
    namespace: string,
  ): Promise<readonly K8sSecretRow[]> {
    const entries = await invokeCommand<RustK8sSecretEntry[]>('k8s_list_secrets_live', {
      context,
      namespace,
    });
    const rows: K8sSecretRow[] = [];
    for (const entry of entries) {
      for (const [key, masked] of Object.entries(entry.data)) {
        rows.push({
          id: `sec-${entry.namespace}-${entry.name}-${key}`,
          name: entry.name,
          namespace: entry.namespace,
          secretType: entry.secretType,
          key,
          maskedValue: masked,
          decodedPreview: masked,
          revealed: false,
          age: entry.age,
        });
      }
    }
    return rows;
  }

  async listHelmReleases(
    context: string | null,
    namespace: string,
  ): Promise<readonly HelmReleaseRow[]> {
    const rows = await invokeCommand<RustHelmReleaseInfo[]>('k8s_list_helm_releases_live', {
      context,
      namespace,
    });
    return rows.map((r) => ({
      name: r.name,
      namespace: r.namespace,
      chart: r.chart,
      chartVersion: r.chart.split('-').pop() ?? '',
      appVersion: r.appVersion,
      revision: r.revision,
      status:
        r.status === 'deployed' || r.status === 'pending-upgrade' || r.status === 'failed'
          ? r.status
          : 'deployed',
      updatedAt: r.updated,
    }));
  }

  async scaleWorkload(
    context: string | null,
    workload: K8sWorkloadRow,
    replicas: number,
    isProduction: boolean,
    confirmedProd: boolean,
  ): Promise<{
    readonly applied: boolean;
    readonly requiresProdConfirmation: boolean;
    readonly message: string;
  }> {
    const kind = workload.kind === 'StatefulSet' ? 'statefulSet' : 'deployment';
    return invokeCommand('k8s_scale_workload_live', {
      context,
      namespace: workload.namespace,
      kind,
      name: workload.name,
      replicas,
      isProduction,
      confirmedProd,
    });
  }

  async restartWorkload(
    context: string | null,
    workload: K8sWorkloadRow,
    isProduction: boolean,
    confirmedProd: boolean,
  ): Promise<{
    readonly applied: boolean;
    readonly requiresProdConfirmation: boolean;
    readonly message: string;
  }> {
    const kind = workload.kind === 'StatefulSet' ? 'statefulSet' : 'deployment';
    return invokeCommand('k8s_restart_workload_live', {
      context,
      namespace: workload.namespace,
      kind,
      name: workload.name,
      isProduction,
      confirmedProd,
    });
  }

  async buildPodExecCommand(
    context: string | null,
    workload: K8sWorkloadRow,
  ): Promise<readonly string[]> {
    return invokeCommand<string[]>('k8s_build_pod_exec_command', {
      context,
      namespace: workload.namespace,
      pod: workload.name,
      container: workload.containers[0] ?? null,
      shell: '/bin/sh',
    });
  }

  async startPodLogsStream(
    streamId: string,
    context: string | null,
    workload: K8sWorkloadRow,
    previous: boolean,
    onLine: (line: string) => void,
  ): Promise<string> {
    const channel = createIpcChannel<string>(onLine);
    return invokeCommand<string>('k8s_start_pod_logs_stream', {
      streamId,
      context,
      namespace: workload.namespace,
      pod: workload.name,
      container: workload.containers[0] ?? null,
      previous,
      follow: !previous,
      tailLines: 200,
      onLine: channel,
    });
  }

  async stopPodLogsStream(streamId: string): Promise<boolean> {
    return invokeCommand<boolean>('k8s_stop_pod_logs_stream', { streamId });
  }

  async startPortForward(entry: K8sPortForwardEntry): Promise<K8sPortForwardEntry> {
    const started = await invokeCommand<{
      readonly id: string;
      readonly context: string;
      readonly namespace: string;
      readonly resourceName: string;
      readonly localPort: number;
      readonly targetPort: number;
      readonly active: boolean;
    }>('k8s_start_port_forward', {
      id: entry.id,
      context: entry.context || null,
      namespace: entry.namespace,
      resourceName: entry.resourceName,
      localPort: entry.localPort,
      targetPort: entry.targetPort,
    });
    return { ...started };
  }

  async stopPortForward(id: string): Promise<boolean> {
    return invokeCommand<boolean>('k8s_stop_port_forward', { id });
  }

  async dryRunYamlDiff(
    originalYaml: string,
    modifiedYaml: string,
  ): Promise<{
    readonly hasChanges: boolean;
    readonly addedLines: number;
    readonly removedLines: number;
    readonly unifiedDiff: string;
  }> {
    return invokeCommand('k8s_dry_run_yaml_diff', { originalYaml, modifiedYaml });
  }

  async applyYaml(
    context: string | null,
    namespace: string,
    yaml: string,
    dryRun: boolean,
    isProduction: boolean,
    confirmedProd: boolean,
  ): Promise<{
    readonly applied: boolean;
    readonly requiresProdConfirmation: boolean;
    readonly message: string;
  }> {
    return invokeCommand('k8s_apply_yaml_live', {
      context,
      namespace,
      yaml,
      dryRun,
      isProduction,
      confirmedProd,
    });
  }
}

interface RustCollabParticipant {
  readonly id: string;
  readonly siteId: number;
  readonly name: string;
  readonly role: 'host' | 'readWrite' | 'readOnly';
  readonly permissions: {
    readonly canEdit: boolean;
    readonly canRunTerminal: boolean;
    readonly canControlDebugger: boolean;
  };
  readonly colorToken: string;
  readonly fingerprint: string;
}

interface RustCollabPresence {
  readonly participantId: string;
  readonly filePath: string;
  readonly line: number;
  readonly column: number;
  readonly selectionEndCol?: number | null;
}

interface RustCollabChatMessage {
  readonly id: string;
  readonly senderId: string;
  readonly senderName: string;
  readonly text: string;
  readonly codeRef?: string | null;
  readonly timestampMs: number;
}

interface RustCollabSnapshot {
  readonly sessionId: string;
  readonly inviteToken: string;
  readonly active: boolean;
  readonly participants: readonly RustCollabParticipant[];
  readonly pendingRequests: readonly {
    readonly requestId: string;
    readonly guestName: string;
    readonly fingerprint: string;
    readonly requestedRole: 'host' | 'readWrite' | 'readOnly';
    readonly requestedAtMs: number;
  }[];
  readonly presences: readonly RustCollabPresence[];
  readonly chat: readonly RustCollabChatMessage[];
}

function mapRustCollabRole(role: 'host' | 'readWrite' | 'readOnly'): CollabRole {
  return role;
}

function mapUiCollabRoleToRust(role: Exclude<CollabRole, 'host'>): 'readWrite' | 'readOnly' {
  return role === 'readOnly' ? 'readOnly' : 'readWrite';
}

function toColorToken(raw: string): CollabColorToken {
  const valid: readonly CollabColorToken[] = [
    '--dc-collab-1',
    '--dc-collab-2',
    '--dc-collab-3',
    '--dc-collab-4',
    '--dc-collab-5',
    '--dc-collab-6',
    '--dc-collab-7',
    '--dc-collab-8',
  ];
  return valid.find((t) => t === raw) ?? '--dc-collab-1';
}

function mapRustCollabParticipant(
  p: RustCollabParticipant,
  presences: readonly RustCollabPresence[],
): CollabParticipant {
  const pres = presences.find((item) => item.participantId === p.id);
  return {
    id: p.id === 'host' ? 'local-host' : p.id,
    name: p.name,
    email: `${p.id}@live.local`,
    role: mapRustCollabRole(p.role),
    isLocal: p.id === 'host',
    colorToken: toColorToken(p.colorToken),
    activeFile: pres?.filePath ?? '',
    line: pres?.line ?? 1,
    column: pres?.column ?? 1,
    selectionEndCol: pres?.selectionEndCol ?? undefined,
    canRunTerminal: p.permissions.canRunTerminal,
    canControlDebugger: p.permissions.canControlDebugger,
    online: true,
    fingerprint: p.fingerprint,
  };
}

function mapRustCollabChat(msg: RustCollabChatMessage): CollabChatEntry {
  const refParts = msg.codeRef?.split(':');
  const lineNum = refParts?.[1] ? Number.parseInt(refParts[1], 10) : Number.NaN;
  const ts = msg.timestampMs > 0 ? new Date(msg.timestampMs) : new Date();
  return {
    id: msg.id,
    senderId: msg.senderId === 'host' ? 'local-host' : msg.senderId,
    senderName: msg.senderName,
    colorToken: msg.senderId === 'host' ? '--dc-collab-1' : '--dc-collab-2',
    timestamp: `${String(ts.getHours()).padStart(2, '0')}:${String(ts.getMinutes()).padStart(2, '0')}`,
    text: msg.text,
    codeRef:
      refParts?.[0] && Number.isFinite(lineNum)
        ? { filePath: refParts[0], lineNumber: lineNum }
        : null,
  };
}

function mapRustCollabSnapshot(snap: RustCollabSnapshot): CollabBackendSnapshot {
  const pending: CollabPendingRequest[] = snap.pendingRequests.map((r) => ({
    id: r.requestId,
    name: r.guestName,
    email: `${r.guestName.toLowerCase().replace(/\s+/g, '.')}@live.local`,
    fingerprint: r.fingerprint,
    requestedAt: 'Just now',
    requestedRole: r.requestedRole === 'readOnly' ? 'readOnly' : 'readWrite',
  }));
  return {
    sessionId: snap.sessionId,
    inviteToken: snap.inviteToken,
    active: snap.active,
    participants: snap.participants.map((p) => mapRustCollabParticipant(p, snap.presences)),
    pendingRequests: pending,
    chat: snap.chat.map(mapRustCollabChat),
  };
}

interface RustCollabLiveEvent {
  readonly event: 'snapshot' | 'ops' | 'presence' | 'chat' | 'spotlight' | 'error' | 'ended';
  readonly snapshot?: RustCollabSnapshot;
  readonly message?: RustCollabChatMessage | string;
  readonly reason?: string;
}

function mapRustCollabEvent(raw: RustCollabLiveEvent): CollabBackendEvent {
  if (raw.event === 'snapshot' && raw.snapshot) {
    return { event: 'snapshot', snapshot: mapRustCollabSnapshot(raw.snapshot) };
  }
  if (raw.event === 'chat' && raw.message && typeof raw.message === 'object') {
    return { event: 'chat', message: mapRustCollabChat(raw.message) };
  }
  if (raw.event === 'error') {
    return {
      event: 'error',
      errorText: typeof raw.message === 'string' ? raw.message : 'Live Share error',
    };
  }
  if (raw.event === 'ended') {
    return { event: 'ended', reason: raw.reason ?? 'Session ended' };
  }
  return { event: raw.event };
}

export class TauriCollabBackend implements CollabBackendApi {
  async startHost(
    hostName: string,
    ignorePatterns: readonly string[],
    onEvent: (evt: CollabBackendEvent) => void,
  ): Promise<{ readonly wsUrl: string; readonly snapshot: CollabBackendSnapshot }> {
    const channel = createIpcChannel<RustCollabLiveEvent>((evt) =>
      onEvent(mapRustCollabEvent(evt)),
    );
    const res = await invokeCommand<{
      readonly wsUrl: string;
      readonly snapshot: RustCollabSnapshot;
    }>('collab_host_start', {
      hostName,
      bindAddr: null,
      ignorePatterns: [...ignorePatterns],
      onEvent: channel,
    });
    return {
      wsUrl: res.wsUrl,
      snapshot: mapRustCollabSnapshot(res.snapshot),
    };
  }

  async stopHost(): Promise<void> {
    await invokeCommand<void>('collab_host_stop');
  }

  async getSnapshot(): Promise<CollabBackendSnapshot | null> {
    const snap = await invokeCommand<RustCollabSnapshot | null>('collab_get_snapshot');
    return snap ? mapRustCollabSnapshot(snap) : null;
  }

  async shareFile(relPath: string, content: string): Promise<void> {
    await invokeCommand<void>('collab_share_file', { relPath, content });
  }

  async approveGuest(
    requestId: string,
    role: Exclude<CollabRole, 'host'>,
  ): Promise<CollabParticipant> {
    const p = await invokeCommand<RustCollabParticipant>('collab_approve_guest', {
      requestId,
      role: mapUiCollabRoleToRust(role),
    });
    return mapRustCollabParticipant(p, []);
  }

  async rejectGuest(requestId: string, reason?: string): Promise<void> {
    await invokeCommand<void>('collab_reject_guest', {
      requestId,
      reason: reason ?? null,
    });
  }

  async setParticipantRole(
    participantId: string,
    role: Exclude<CollabRole, 'host'>,
  ): Promise<CollabParticipant> {
    const p = await invokeCommand<RustCollabParticipant>('collab_set_participant_role', {
      participantId,
      role: mapUiCollabRoleToRust(role),
    });
    return mapRustCollabParticipant(p, []);
  }

  async kickParticipant(participantId: string): Promise<void> {
    await invokeCommand<RustCollabParticipant>('collab_kick_participant', { participantId });
  }

  async sendChat(text: string, codeRef?: string | null): Promise<CollabChatEntry> {
    const msg = await invokeCommand<RustCollabChatMessage>('collab_send_chat', {
      text,
      codeRef: codeRef ?? null,
    });
    return mapRustCollabChat(msg);
  }

  async updatePresence(
    filePath: string,
    line: number,
    column: number,
    selectionEndCol?: number,
  ): Promise<void> {
    await invokeCommand<void>('collab_update_presence', {
      filePath,
      line,
      column,
      selectionEndLine: null,
      selectionEndCol: selectionEndCol ?? null,
    });
  }

  async spotlightAll(filePath: string, line: number, column: number): Promise<void> {
    await invokeCommand<unknown>('collab_spotlight_all', { filePath, line, column });
  }

  async updateIgnorePattern(pattern: string, remove: boolean): Promise<void> {
    await invokeCommand<void>('collab_update_ignore_pattern', { pattern, remove });
  }

  async checkFileAllowed(relPath: string, extraPatterns: readonly string[]): Promise<boolean> {
    return invokeCommand<boolean>('collab_check_file_allowed', {
      relPath,
      extraPatterns: [...extraPatterns],
    });
  }

  async joinAsGuest(
    wsUrl: string,
    inviteToken: string,
    guestName: string,
    role: Exclude<CollabRole, 'host'>,
    onEvent: (evt: CollabBackendEvent) => void,
  ): Promise<string> {
    const channel = createIpcChannel<RustCollabLiveEvent>((evt) =>
      onEvent(mapRustCollabEvent(evt)),
    );
    return invokeCommand<string>('collab_guest_join', {
      wsUrl,
      inviteToken,
      guestName,
      fingerprint: null,
      requestedRole: mapUiCollabRoleToRust(role),
      onEvent: channel,
    });
  }

  async leaveGuest(): Promise<void> {
    await invokeCommand<void>('collab_guest_leave');
  }
}

export function createMarketplaceBackend(): MarketplaceBackendApi | null {
  return isDesktopRuntime() ? new TauriMarketplaceBackend() : null;
}

export function createRemoteK8sBackend(): RemoteK8sBackendApi | null {
  return isDesktopRuntime() ? new TauriRemoteK8sBackend() : null;
}

export function createCollabBackend(): CollabBackendApi | null {
  return isDesktopRuntime() ? new TauriCollabBackend() : null;
}
