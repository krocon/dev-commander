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
  ApiProviderConfig,
  BackendAgentCheckpoint,
  BackendAgentEvent,
  BackendAiChangeSet,
  BookmarkEntry,
  BreakpointSpec,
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

export class TauriExtensionsBackend extends BrowserExtensionsFake implements ExtensionsBackendApi {
  override async listExtensions(profileId?: string): Promise<readonly InstalledExtension[]> {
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

  override async previewMigrationFromFolder(
    sourceDir: string,
  ): Promise<readonly MigrationPreviewItem[]> {
    try {
      return await invokeCommand<MigrationPreviewItem[]>('ext_preview_migration', {
        sourceDir,
      });
    } catch {
      return super.previewMigrationFromFolder(sourceDir);
    }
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
