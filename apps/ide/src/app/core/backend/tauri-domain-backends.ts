export { TauriDiffBackend, createDiffBackend } from '@dev-commander/tauri-adapters/diff';
export { TauriEditorBackend, createEditorBackend } from '@dev-commander/tauri-adapters/editor';
export { TauriGitBackend, createGitBackend } from '@dev-commander/tauri-adapters/git';
export { TauriShellBackend, createShellBackend } from '@dev-commander/tauri-adapters/shell';
import type {
  ActiveSshTunnelInfo as RustActiveSshTunnelInfo,
  AiCodeReviewFinding as RawCodeReviewFinding,
  ApiExplorerTree as RustApiExplorerTree,
  BackupGenerationEntry as RustBackupGenerationEntry,
  BreakpointSpec as RustBreakpointSpec,
  CdpStreamMessage as RustCdpStreamMessage,
  CodeCloneGroup as RustCodeCloneGroup,
  CollabChatMessage as RustCollabChatMessage,
  CollabLiveEvent as RustCollabLiveEvent,
  CollabParticipant as RustCollabParticipant,
  CollabSessionSnapshot as RustCollabSnapshot,
  ContainerRunRequest as RustContainerRunRequest,
  DeadCodeIssue as RustDeadCodeIssue,
  DependencyAuditReport as RustDependencyAuditReport,
  DevContainerConfig as RustDevContainerConfig,
  DevToolsSnapshot as RustDevToolsSnapshot,
  DiscoveredBuildTarget as RustDiscoveredBuildTarget,
  DomNodeSnapshot as RustDomNode,
  EnvProfile as RustEnvProfile,
  FileMetricsSummary as RustFileMetricsSummary,
  HeapSnapshotDeltaRow as RustHeapSnapshotDeltaRow,
  HelmReleaseInfo as RustHelmReleaseInfo,
  IndexProgressEvent as RustIndexProgressEvent,
  InstalledPackageLock as RustInstalledPackageLock,
  InstalledVsixResult as RustInstalledVsixResult,
  K8sPodInfo as RustK8sPodInfo,
  K8sSecretEntry as RustK8sSecretEntry,
  K8sServiceInfo as RustK8sServiceInfo,
  K8sWorkloadInfo as RustK8sWorkloadInfo,
  KubeConfigSummary as RustKubeConfigSummary,
  LaunchConfiguration as RustLaunchConfiguration,
  ListeningPortInfo as RustListeningPortInfo,
  LogEntry as RustLogEntry,
  MarketplaceListing as RustMarketplaceListing,
  MarketplaceSearchResult as RustMarketplaceSearchResult,
  OsProcessInfo as RustOsProcessInfo,
  ProcessResourceSnapshot as RustProcessSnapshot,
  ProfileStoreState as RustProfileStoreState,
  RecoveryBufferEntry as RustRecoveryBufferEntry,
  RemotePresence as RustCollabPresence,
  SafeMovePreview as RustSafeMovePreview,
  SandboxHostState as RustSandboxHostState,
  ScratchFileEntry as RustScratchFileEntry,
  SecretFinding as RustSecretFinding,
  SftpEntry as RustSftpEntry,
  SshHostConfig as RustSshHostConfig,
  TestRunRequest as RustTestRunRequest,
  TodoEntry as RustTodoEntry,
  WasmSecurityProbeResult as RustWasmSecurityProbeResult,
  WorkspaceSearchOptions as RustWorkspaceSearchOptions,
  WorkspaceSsrMatch as RustWorkspaceSsrMatch,
  WorkspaceTask as RustWorkspaceTask,
  WorkspaceTrustState as RustWorkspaceTrustState,
} from '@dev-commander/tauri-adapters/ipc-types';
import {
  AcpAgentDescriptor,
  AcpConfigOption,
  AcpEvent,
  AcpPromptAttachment,
  AcpPromptTurnResult,
  AcpRegistrySettings,
  AcpSessionInfo,
  AcpStartSessionRequest,
  AgentApprovalPolicy,
  AgentBudgetConfig,
  AgentMode,
  AgentRollbackResult,
  AgentSessionGlobalSettings,
  AgentSessionHubEvent,
  AgentSessionSummary,
  AgentSessionsBackendApi,
  AiAgentBackendApi,
  CreateAgentSessionRequest,
  CreatePullRequestResult,
  InlineReviewCommentRequest,
  ManagedAgentSession,
  ManagedSessionSummary,
  SessionCreatePrRequest,
  SessionGateConfig,
  SessionGateSuiteResult,
  SessionIntegrationResult,
  SessionIntegrationStrategy,
  SessionReviewDiff,
  StartMultiAgentRequest,
  WorktreeDeletionReport,
  AiBackendApi,
  ChatSearchHit,
  ContextItem,
  EmbeddingConfig,
  HybridSearchResult,
  MentionCandidate,
  MentionKind,
  PersistedChatSession,
  PersistedChatSessionSummary,
  ProjectMemoryNote,
  ResolveMentionRequest,
  ResolvedRulesReport,
  SaveProjectMemoryRequest,
  SemanticIndexStatus,
  UserRuleEntry,
  SandboxStatusDto,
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
  BackendAgentPlanStep,
  BackendAiChangeSet,
  PersistedAgentSession,
  ThinkingConfig,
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
  DiscoveredModelsResult,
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
  ClaudeLoginMode,
  CliAgentProfile,
  CliAuthStatus,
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
  DebugAdapterInstallProgress,
  DebugAdapterInstallResult,
  DebugAdapterRegistryStatus,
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
  StartDebugSessionOptions,
  DirectoryMark,
  DockerBackendApi,
  DockerStreamEvent,
  ExplainPlanResult,
  ExportFormat,
  ExtensionsBackendApi,
  FileContextSnippet,
  FrameworkGeneratorKind,
  GeneratedFile,
  HistoryAction,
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
  InlineCompletionMode,
  InlineCompletionRequest,
  InlineCompletionResponse,
  InlineCompletionStatusDto,
  InlineDebugValue,
  InlineEditStreamEvent,
  InlineUpdatePreview,
  InstalledExtension,
  LaunchConfiguration,
  LiveAgentRunResult,
  LiveTestingPlan,
  LocalFimModelInfo,
  CustomLspServerSpec,
  CustomLspServersSnapshot,
  InstalledLanguagePackResult,
  LanguagePackStatus,
  LanguagePackSuggestion,
  LspBackendApi,
  LspInstallProgress,
  LspInstallResult,
  LspRegistryServerStatus,
  NextEditRequest,
  NextEditResponse,
  StreamInlineEditRequest,
  TerminalErrorFixResult,
  JavaEnvironmentInfo,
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
  LspLinkedEditingRanges,
  LspLiveTemplateEntry,
  LspLocation,
  LspParsedSnippet,
  LspPathCompletionItem,
  LspPosition,
  LspPrepareRenameResult,
  LspPullDiagnosticsResult,
  LspRange,
  LspScoredCompletion,
  LspSelectionRange,
  LspServerCapabilitiesSummary,
  LspServerKind,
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
  ExternalMcpImportCandidate,
  IdeMcpCallLogEntry,
  IdeMcpClientConfigSnippet,
  IdeMcpServerConfig,
  IdeMcpServerEvent,
  IdeMcpServerStatus,
  McpClientEvent,
  McpClientSnippetKind,
  McpElicitationResponse,
  McpIdeToolDescriptor,
  McpOAuthStartResult,
  McpPromptGetResult,
  McpPromptInfo,
  McpResourceContent,
  McpResourceInfo,
  McpServerConfig,
  McpServerStatus,
  McpToolCallResult,
  McpToolInfo,
  ProjectMcpServerEntry,
  MigrationPreviewItem,
  NetworkInfo,
  ProjectMetadata,
  ProjectTreeNode,
  PythonEnvDiscoveryResult,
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
  ZeroConfigLaunchRequest,
} from '@dev-commander/ide-workbench/tokens';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from './ipc';

function normalizeSlashes(path: string): string {
  return path.replace(/\\/g, '/');
}

export class TauriWorkspaceBackend implements WorkspaceBackendApi {
  readonly isBrowserFake = false;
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

  async listProjectHistorySnapshots(
    projectRoot: string,
    limit = 500,
  ): Promise<readonly HistorySnapshot[]> {
    return invokeCommand<HistorySnapshot[]>('list_project_local_history', {
      projectRoot,
      limit,
    });
  }

  async searchHistorySnapshots(
    scopePath: string,
    query: string,
    isProjectScope: boolean,
    limit = 500,
  ): Promise<readonly HistorySnapshot[]> {
    return invokeCommand<HistorySnapshot[]>('search_local_history', {
      scopePath,
      query,
      isProjectScope,
      limit,
    });
  }

  async recordHistorySnapshot(
    filePath: string,
    content: string,
    action: HistoryAction = 'save',
    label?: string,
  ): Promise<HistorySnapshot> {
    return invokeCommand<HistorySnapshot>('record_local_history_snapshot', {
      filePath,
      content,
      action,
      label: label ?? null,
    });
  }

  async putHistoryLabel(
    filePath: string,
    content: string,
    label: string,
  ): Promise<HistorySnapshot> {
    return invokeCommand<HistorySnapshot>('local_history_put_label', {
      filePath,
      content,
      label,
    });
  }

  async readHistorySnapshotContent(snapshotId: string): Promise<string> {
    return invokeCommand<string>('read_history_snapshot', { snapshotId });
  }

  async restoreHistorySnapshot(snapshotId: string, targetPath: string): Promise<HistorySnapshot> {
    return invokeCommand<HistorySnapshot>('restore_local_history', { snapshotId, targetPath });
  }

  async readCurrentFileContent(filePath: string): Promise<string | null> {
    try {
      return await invokeCommand<string>('read_text_file', { path: filePath });
    } catch {
      return null;
    }
  }
}

export class TauriWorkspaceSearchBackend implements WorkspaceSearchApi {
  readonly isBrowserFake = false;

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
    const wireOptions: RustWorkspaceSearchOptions = {
      query: options.query,
      caseSensitive: options.caseSensitive,
      wholeWord: options.wholeWord,
      regex: options.regex,
      fileMasks: [...options.fileMasks],
      scope:
        options.scope.kind === 'openFiles'
          ? { kind: 'openFiles', value: [...options.scope.value] }
          : options.scope,
      maxResults: options.maxResults,
    };
    const total = await invokeCommand<number>('workspace_search', {
      root: rootPath,
      options: wireOptions,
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

export class TauriWorkspacePackagesBackend implements WorkspacePackagesApi {
  readonly isBrowserFake = false;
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
    const wireRequest: RustContainerRunRequest = {
      image: request.image,
      name: request.name ?? null,
      ports: request.ports ? [...request.ports] : [],
      env: request.env ? [...request.env] : [],
      detach: request.detach ?? true,
    };
    return invokeCommand<string>('docker_run_container', { request: wireRequest });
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

export class TauriLspBackend implements LspBackendApi {
  readonly isDesktopLive = true;
  private workspaceRoot = '.';

  setWorkspaceRoot(root: string): void {
    this.workspaceRoot = root.trim();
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
    if (!this.workspaceRoot && root) {
      this.workspaceRoot = root;
    }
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

  async updateWorkspaceFolders(folders: readonly string[]): Promise<void> {
    await invokeCommand<void>('lsp_update_workspace_folders', { folders: [...folders] });
  }

  async setFormattingPriority(languageId: string, order: readonly LspServerKind[]): Promise<void> {
    await invokeCommand<void>('lsp_set_formatting_priority', {
      languageId,
      order: [...order],
    });
  }

  async getDiagnostics(uri?: string): Promise<readonly LspDiagnostic[]> {
    return invokeCommand<LspDiagnostic[]>('lsp_get_diagnostics', {
      uri: uri ?? null,
    });
  }

  async pullDiagnostics(uri: string): Promise<LspPullDiagnosticsResult> {
    return invokeCommand<LspPullDiagnosticsResult>('lsp_pull_diagnostics', { uri });
  }

  async pullWorkspaceDiagnostics(): Promise<LspWorkspaceDiagnosticsResult> {
    return invokeCommand<LspWorkspaceDiagnosticsResult>('lsp_pull_workspace_diagnostics', {});
  }

  async requestCompletion(
    uri: string,
    position: LspPosition,
    context?: LspCompletionContext,
  ): Promise<LspCompletionList> {
    return invokeCommand<LspCompletionList>('lsp_completion', {
      uri,
      position,
      context: context ?? null,
    });
  }

  async resolveCompletionItem(uri: string, item: LspCompletionItem): Promise<LspCompletionItem> {
    return invokeCommand<LspCompletionItem>('lsp_completion_resolve', { uri, item });
  }

  async getServerCapabilities(uri: string): Promise<LspServerCapabilitiesSummary | null> {
    return invokeCommand<LspServerCapabilitiesSummary | null>('lsp_server_capabilities', { uri });
  }

  async rankCompletions(
    language: string,
    prefix: string,
    candidates: readonly LspCompletionRankCandidate[],
    caseSensitivity: LspCompletionCaseSensitivity = 'firstLetter',
    filterNonMatching = true,
  ): Promise<readonly LspScoredCompletion[]> {
    return invokeCommand<LspScoredCompletion[]>('editor_rank_completions', {
      language,
      prefix,
      candidates,
      caseSensitivity,
      filterNonMatching,
    });
  }

  async recordCompletionSelection(language: string, symbol: string): Promise<void> {
    await invokeCommand<void>('editor_record_completion_selection', {
      language,
      symbol,
    });
  }

  async resetCompletionFrecency(): Promise<void> {
    await invokeCommand<void>('editor_reset_completion_frecency', {});
  }

  async parseSnippet(
    body: string,
    context: LspSnippetContext,
    indentStyle?: { readonly useTabs: boolean; readonly size: number },
  ): Promise<LspParsedSnippet> {
    return invokeCommand<LspParsedSnippet>('editor_parse_snippet', {
      body,
      context,
      indentStyle: indentStyle ?? null,
    });
  }

  async loadLiveTemplates(): Promise<readonly LspLiveTemplateEntry[]> {
    return invokeCommand<LspLiveTemplateEntry[]>('editor_load_live_templates', {});
  }

  async saveLiveTemplates(templates: readonly LspLiveTemplateEntry[]): Promise<void> {
    await invokeCommand<void>('editor_save_live_templates', {
      templates,
    });
  }

  async analyzeExpectedType(
    text: string,
    language: string,
    position: LspEditorPos1Based,
  ): Promise<LspExpectedTypeHint> {
    return invokeCommand<LspExpectedTypeHint>('editor_expected_type', {
      text,
      language,
      position,
    });
  }

  async completeStatement(
    text: string,
    language: string,
    position: LspEditorPos1Based,
    indentStyle?: { readonly useTabs: boolean; readonly size: number },
  ): Promise<LspStatementCompletionEdit> {
    return invokeCommand<LspStatementCompletionEdit>('editor_complete_statement', {
      text,
      language,
      position,
      indentStyle: indentStyle ?? null,
    });
  }

  async hippieCandidates(
    text: string,
    position: LspEditorPos1Based,
    otherBuffers?: readonly (readonly [string, string])[],
    maxCandidates = 64,
  ): Promise<LspHippieCompletionResult> {
    return invokeCommand<LspHippieCompletionResult>('editor_hippie_candidates', {
      text,
      position,
      otherBuffers: otherBuffers ?? null,
      maxCandidates,
    });
  }

  async pathCompletions(
    workspaceRoot: string,
    filePath: string,
    text: string,
    language: string,
    position: LspEditorPos1Based,
  ): Promise<readonly LspPathCompletionItem[]> {
    return invokeCommand<LspPathCompletionItem[]>('editor_path_completions', {
      workspaceRoot,
      filePath,
      text,
      language,
      position,
    });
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

  async requestImplementation(uri: string, position: LspPosition): Promise<readonly LspLocation[]> {
    return invokeCommand<LspLocation[]>('lsp_implementation', { uri, position });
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

  async previewWorkspaceEdit(
    edit: LspWorkspaceEdit,
    label?: string | null,
  ): Promise<LspWorkspaceEditPreview> {
    return invokeCommand<LspWorkspaceEditPreview>('lsp_preview_workspace_edit', {
      workspaceRoot: this.workspaceRoot,
      edit: {
        changes: edit.changes,
        resourceOperations: edit.resourceOperations ? [...edit.resourceOperations] : [],
        orderedOperations: edit.orderedOperations ? [...edit.orderedOperations] : [],
      },
      label: label ?? null,
    });
  }

  async applyWorkspaceEdit(edit: LspWorkspaceEdit): Promise<readonly string[]> {
    return invokeCommand<string[]>('lsp_apply_workspace_edit', {
      workspaceRoot: this.workspaceRoot,
      edit: {
        changes: edit.changes,
        resourceOperations: edit.resourceOperations ? [...edit.resourceOperations] : [],
        orderedOperations: edit.orderedOperations ? [...edit.orderedOperations] : [],
      },
    });
  }

  async respondApplyEdit(
    editId: string,
    approved: boolean,
    edit?: LspWorkspaceEdit | null,
    failureReason?: string | null,
  ): Promise<readonly string[]> {
    return invokeCommand<string[]>('lsp_respond_apply_edit', {
      workspaceRoot: this.workspaceRoot,
      editId,
      approved,
      edit: edit
        ? {
            changes: edit.changes,
            resourceOperations: edit.resourceOperations ? [...edit.resourceOperations] : [],
            orderedOperations: edit.orderedOperations ? [...edit.orderedOperations] : [],
          }
        : null,
      failureReason: failureReason ?? null,
    });
  }

  async extractRustRunnables(text: string): Promise<readonly RustRunnableTarget[]> {
    return invokeCommand<RustRunnableTarget[]>('lsp_extract_rust_runnables', { source: text });
  }

  async detectServers(workspaceRoot: string): Promise<readonly LspServerStatus[]> {
    return invokeCommand<LspServerStatus[]>('lsp_detect_servers', {
      workspaceRoot,
    });
  }

  async requestDocumentSymbols(uri: string): Promise<readonly LspDocumentSymbol[]> {
    return invokeCommand<LspDocumentSymbol[]>('lsp_document_symbol', { uri });
  }

  async requestWorkspaceSymbols(
    query: string,
    kind?: LspServerKind,
  ): Promise<readonly LspSymbolInformation[]> {
    return invokeCommand<LspSymbolInformation[]>('lsp_workspace_symbol', {
      query,
      kind: kind ?? null,
    });
  }

  async requestCallHierarchy(uri: string, position: LspPosition): Promise<LspCallHierarchyResult> {
    return invokeCommand<LspCallHierarchyResult>('lsp_call_hierarchy', { uri, position });
  }

  async requestTypeHierarchy(uri: string, position: LspPosition): Promise<LspTypeHierarchyResult> {
    return invokeCommand<LspTypeHierarchyResult>('lsp_type_hierarchy', { uri, position });
  }

  async requestLinkedEditingRange(
    uri: string,
    position: LspPosition,
  ): Promise<LspLinkedEditingRanges | null> {
    return invokeCommand<LspLinkedEditingRanges | null>('lsp_linked_editing_range', {
      uri,
      position,
    });
  }

  async requestDocumentHighlights(
    uri: string,
    position: LspPosition,
  ): Promise<readonly LspDocumentHighlight[]> {
    return invokeCommand<LspDocumentHighlight[]>('lsp_document_highlight', { uri, position });
  }

  async requestFoldingRanges(uri: string): Promise<readonly LspFoldingRange[]> {
    return invokeCommand<LspFoldingRange[]>('lsp_folding_ranges', { uri });
  }

  async requestSelectionRanges(
    uri: string,
    positions: readonly LspPosition[],
  ): Promise<readonly LspSelectionRange[]> {
    return invokeCommand<LspSelectionRange[]>('lsp_selection_ranges', {
      uri,
      positions: [...positions],
    });
  }

  async requestDocumentLinks(uri: string): Promise<readonly LspDocumentLink[]> {
    return invokeCommand<LspDocumentLink[]>('lsp_document_links', { uri });
  }

  async detectPythonEnvironment(
    workspaceRoot?: string,
    explicitPythonPath?: string | null,
  ): Promise<PythonEnvDiscoveryResult> {
    const root = workspaceRoot?.trim() || this.workspaceRoot;
    return invokeCommand<PythonEnvDiscoveryResult>('lsp_detect_python_env', {
      workspaceRoot: root,
      explicitPythonPath: explicitPythonPath ?? null,
    });
  }
  async detectJavaEnvironment(workspaceRoot?: string): Promise<JavaEnvironmentInfo> {
    const root = workspaceRoot?.trim() || this.workspaceRoot;
    return invokeCommand<JavaEnvironmentInfo>('lsp_detect_java_env', {
      workspaceRoot: root,
    });
  }

  async cleanJavaWorkspaceCache(workspaceRoot?: string): Promise<boolean> {
    const root = workspaceRoot?.trim() || this.workspaceRoot;
    return invokeCommand<boolean>('lsp_clean_java_workspace_cache', {
      workspaceRoot: root,
    });
  }

  async requestJavaClassfileContents(uri: string): Promise<string | null> {
    return invokeCommand<string | null>('lsp_java_classfile_contents', { uri });
  }

  async listLanguagePacks(): Promise<readonly LanguagePackStatus[]> {
    return invokeCommand<LanguagePackStatus[]>('language_pack_list');
  }

  async suggestLanguagePackForPath(path: string): Promise<LanguagePackSuggestion> {
    return invokeCommand<LanguagePackSuggestion>('language_pack_suggest_for_path', { path });
  }

  async setLanguagePackEnabled(
    packId: string,
    enabled: boolean,
    workspaceRoot?: string,
  ): Promise<LanguagePackStatus> {
    return invokeCommand<LanguagePackStatus>('language_pack_set_enabled', {
      packId,
      enabled,
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async installLanguagePackExtension(
    sourcePath: string,
    confirmed: boolean,
    workspaceRoot?: string,
  ): Promise<InstalledLanguagePackResult> {
    return invokeCommand<InstalledLanguagePackResult>('language_pack_install_extension', {
      sourcePath,
      confirmed,
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async uninstallLanguagePackExtension(packId: string, workspaceRoot?: string): Promise<void> {
    await invokeCommand<void>('language_pack_uninstall_extension', {
      packId,
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async listLspRegistry(
    workspaceRoot?: string,
    activeFilePath?: string | null,
  ): Promise<readonly LspRegistryServerStatus[]> {
    const root = workspaceRoot?.trim() || this.workspaceRoot || null;
    return invokeCommand<LspRegistryServerStatus[]>('lsp_registry_list', {
      workspaceRoot: root,
      activeFilePath: activeFilePath?.trim() || null,
    });
  }

  async installLspServer(
    serverId: string,
    confirmed: boolean,
    onProgress: (progress: LspInstallProgress) => void,
    workspaceRoot?: string,
  ): Promise<LspInstallResult> {
    const onProgressChannel = createIpcChannel<LspInstallProgress>((progress) => {
      onProgress(progress);
    });
    return invokeCommand<LspInstallResult>('lsp_install_server', {
      serverId,
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
      confirmed,
      onProgress: onProgressChannel,
    });
  }

  async uninstallLspServer(serverId: string, workspaceRoot?: string): Promise<void> {
    await invokeCommand<void>('lsp_uninstall_server', {
      serverId,
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async loadCustomLspServers(workspaceRoot?: string): Promise<CustomLspServersSnapshot> {
    return invokeCommand<CustomLspServersSnapshot>('lsp_load_custom_servers', {
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async saveUserCustomLspServers(
    servers: readonly CustomLspServerSpec[],
    workspaceRoot?: string,
  ): Promise<readonly CustomLspServerSpec[]> {
    return invokeCommand<CustomLspServerSpec[]>('lsp_save_user_custom_servers', {
      servers: [...servers],
      workspaceRoot: workspaceRoot?.trim() || this.workspaceRoot || null,
    });
  }

  async approveProjectLspServer(
    workspaceRoot: string,
    serverId: string,
    specHash: string,
    approved: boolean,
    confirmed: boolean,
  ): Promise<CustomLspServersSnapshot> {
    return invokeCommand<CustomLspServersSnapshot>('lsp_approve_project_server', {
      workspaceRoot,
      serverId,
      specHash,
      approved,
      confirmed,
    });
  }
}

/**
 * Direct Tauri IPC implementation of `DatabaseBackendApi` backed by Rust `crates/dc-sql`
 * (live SQLite, PostgreSQL, and MySQL drivers with TLS/SSL, cancellation, timeouts,
 * server-side LIMIT/OFFSET pagination, EXPLAIN, and dialect-aware exports).
 * Never extends `BrowserDatabaseBackendFake`.
 */
export class TauriDatabaseBackend implements DatabaseBackendApi {
  readonly isBrowserFake = false;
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

  async splitStatements(
    sql: string,
    dialect: SqlDialect = 'sqlite',
  ): Promise<
    readonly { readonly sql: string; readonly startOffset: number; readonly endOffset: number }[]
  > {
    return invokeCommand('sql_split_statements', { sql, dialect });
  }

  async exportResultForDialect(
    result: QueryResult,
    tableName: string,
    format: ExportFormat,
    dialect: SqlDialect,
  ): Promise<string> {
    return invokeCommand<string>('sql_export_result_dialect', {
      result,
      tableName,
      format,
      dialect,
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

  async discoverModels(
    providerId: string,
    forceRefresh = false,
  ): Promise<DiscoveredModelsResult | null> {
    try {
      const result = await invokeCommand<DiscoveredModelsResult | null>('ai_discover_models', {
        providerId,
        forceRefresh,
      });
      if (result && typeof result === 'object' && Array.isArray(result.models)) {
        return result;
      }
      return null;
    } catch {
      return null;
    }
  }

  async saveProviders(
    providers: readonly ApiProviderConfig[],
  ): Promise<readonly ApiProviderConfig[]> {
    return invokeCommand<ApiProviderConfig[]>('ai_save_providers', { providers });
  }

  async setProviderApiKey(
    providerId: string,
    apiKey: string,
  ): Promise<readonly ApiProviderConfig[]> {
    return invokeCommand<ApiProviderConfig[]>('ai_set_provider_api_key', {
      providerId,
      apiKey,
    });
  }

  async deleteProviderApiKey(providerId: string): Promise<readonly ApiProviderConfig[]> {
    return invokeCommand<ApiProviderConfig[]>('ai_delete_provider_api_key', { providerId });
  }

  async getClaudeAuthStatus(): Promise<CliAuthStatus> {
    return invokeCommand<CliAuthStatus>('ai_claude_auth_status');
  }

  async loginClaudeAuth(mode: ClaudeLoginMode = 'claudeAi'): Promise<CliAuthStatus> {
    return invokeCommand<CliAuthStatus>('ai_claude_auth_login', { mode });
  }

  async cancelClaudeAuthLogin(): Promise<boolean> {
    return invokeCommand<boolean>('ai_claude_auth_cancel');
  }

  async logoutClaudeAuth(): Promise<CliAuthStatus> {
    return invokeCommand<CliAuthStatus>('ai_claude_auth_logout');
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
        systemPrompt: request.systemPrompt ?? null,
        thinking: request.thinking ?? null,
        enableReadTools: request.enableReadTools ?? true,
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

  async requestInlineCompletion(
    request: InlineCompletionRequest,
    signal?: AbortSignal,
  ): Promise<InlineCompletionResponse> {
    if (signal?.aborted) {
      return {
        requestId: request.requestId,
        candidates: [],
        cancelled: true,
        fromCache: false,
        excludedByIgnore: false,
        redactedSecrets: 0,
        latencyMs: 0,
      };
    }

    const onAbort = (): void => {
      void this.cancelInlineCompletion(request.requestId);
    };
    signal?.addEventListener('abort', onAbort, { once: true });

    try {
      return await invokeCommand<InlineCompletionResponse>('ai_inline_completion', {
        request: {
          requestId: request.requestId,
          bufferId: request.bufferId ?? request.filePath,
          filePath: request.filePath,
          language: request.language,
          prefix: request.prefix,
          suffix: request.suffix,
          mode: request.mode ?? 'localFim',
          multiline: request.multiline ?? true,
          maxCandidates: request.maxCandidates ?? 1,
          model: request.model ?? null,
          providerId: request.providerId ?? null,
          baseUrl: request.baseUrl ?? null,
          workspaceRoot: request.workspaceRoot ?? null,
          openTabs: request.openTabs ?? [],
          recentEdits: request.recentEdits ?? [],
          imports: request.imports ?? [],
          indexSignatures: request.indexSignatures ?? [],
        },
      });
    } finally {
      signal?.removeEventListener('abort', onAbort);
    }
  }

  async cancelInlineCompletion(requestId: string): Promise<void> {
    await invokeCommand<void>('ai_cancel_inline_completion', { requestId });
  }

  async detectLocalFimModels(baseUrl?: string | null): Promise<readonly LocalFimModelInfo[]> {
    try {
      return await invokeCommand<LocalFimModelInfo[]>('ai_detect_local_fim_models', {
        baseUrl: baseUrl ?? null,
      });
    } catch {
      return [];
    }
  }

  async getInlineCompletionStatus(
    configuredMode: InlineCompletionMode,
    cloudOptInAccepted: boolean,
    localBaseUrl?: string | null,
    configuredLocalModel?: string | null,
  ): Promise<InlineCompletionStatusDto> {
    return invokeCommand<InlineCompletionStatusDto>('ai_inline_completion_status', {
      configuredMode,
      cloudOptInAccepted,
      localBaseUrl: localBaseUrl ?? null,
      configuredLocalModel: configuredLocalModel ?? null,
    });
  }

  async predictNextEdit(request: NextEditRequest): Promise<NextEditResponse> {
    return invokeCommand<NextEditResponse>('ai_next_edit_predict', {
      request: {
        requestId: request.requestId,
        bufferId: request.bufferId,
        filePath: request.filePath,
        language: request.language,
        documentVersion: request.documentVersion,
        caretLine: request.caretLine,
        caretColumn: request.caretColumn,
        windowStartLine: request.windowStartLine ?? 1,
        documentWindow: request.documentWindow,
        recentEdits: request.recentEdits ?? [],
        openFiles: request.openFiles ?? [],
        mode: request.mode ?? 'disabled',
        model: request.model ?? null,
        providerId: request.providerId ?? null,
        baseUrl: request.baseUrl ?? null,
        workspaceRoot: request.workspaceRoot ?? null,
      },
    });
  }

  async streamInlineEdit(
    request: StreamInlineEditRequest,
    onEvent: (event: InlineEditStreamEvent) => void,
    signal?: AbortSignal,
  ): Promise<InlineCodeProposal> {
    const streamId =
      request.streamId ?? `inline-edit-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
    const channel = createIpcChannel<InlineEditStreamEvent>((ev) => {
      onEvent(ev);
    });
    const onAbort = (): void => {
      void invokeCommand<boolean>('ai_cancel_stream', { streamId }).catch(() => undefined);
    };
    signal?.addEventListener('abort', onAbort, { once: true });
    try {
      return await invokeCommand<InlineCodeProposal>('ai_stream_inline_edit', {
        streamId,
        providerId: request.providerId ?? null,
        model: request.model ?? null,
        filePath: request.filePath,
        language: request.language,
        originalCode: request.originalCode,
        prompt: request.prompt,
        scopeMode: request.scopeMode ?? 'selection',
        enclosingNodeKind: request.enclosingNodeKind ?? null,
        surroundingPrefix: request.surroundingPrefix ?? null,
        surroundingSuffix: request.surroundingSuffix ?? null,
        conversationHistory: request.conversationHistory ?? [],
        extraContext: request.extraContext ?? null,
        workspaceRoot: request.workspaceRoot ?? null,
        onEvent: channel,
      });
    } finally {
      signal?.removeEventListener('abort', onAbort);
    }
  }

  async explainAndFixTerminalOutput(request: {
    readonly selectedOutput: string;
    readonly lastCommand?: string | null;
    readonly exitCode?: number | null;
    readonly shell: string;
    readonly os: string;
    readonly cwd?: string | null;
    readonly providerId?: string | null;
    readonly model?: string | null;
  }): Promise<TerminalErrorFixResult> {
    return invokeCommand<TerminalErrorFixResult>('ai_terminal_explain_and_fix', {
      selectedOutput: request.selectedOutput,
      lastCommand: request.lastCommand ?? null,
      exitCode: request.exitCode ?? null,
      shell: request.shell,
      os: request.os,
      cwd: request.cwd ?? null,
      providerId: request.providerId ?? null,
      model: request.model ?? null,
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

  async listMcpPrompts(serverId: string): Promise<readonly McpPromptInfo[]> {
    return invokeCommand<McpPromptInfo[]>('mcp_list_prompts', { serverId });
  }

  async getMcpPrompt(
    serverId: string,
    name: string,
    args: Record<string, unknown>,
    workspaceRoot: string,
  ): Promise<McpPromptGetResult> {
    return invokeCommand<McpPromptGetResult>('mcp_get_prompt', {
      serverId,
      name,
      arguments: args,
      workspaceRoot,
    });
  }

  async subscribeMcpClientEvents(onEvent: (event: McpClientEvent) => void): Promise<void> {
    const channel = createIpcChannel<McpClientEvent>((event) => onEvent(event));
    await invokeCommand<void>('mcp_subscribe_client_events', { onEvent: channel });
  }

  async respondMcpElicitation(
    requestId: string,
    response: McpElicitationResponse,
  ): Promise<boolean> {
    return invokeCommand<boolean>('mcp_respond_elicitation', { requestId, response });
  }

  async startMcpOAuth(serverId: string, workspaceRoot: string): Promise<McpOAuthStartResult> {
    return invokeCommand<McpOAuthStartResult>('mcp_oauth_start', { serverId, workspaceRoot });
  }

  async logoutMcpOAuth(serverId: string): Promise<boolean> {
    return invokeCommand<boolean>('mcp_oauth_logout', { serverId });
  }

  async discoverProjectMcpServers(
    workspaceRoot: string,
  ): Promise<readonly ProjectMcpServerEntry[]> {
    return invokeCommand<ProjectMcpServerEntry[]>('mcp_discover_project_servers', {
      workspaceRoot,
    });
  }

  async approveProjectMcpServer(
    workspaceRoot: string,
    serverId: string,
    signatureSha256: string,
  ): Promise<boolean> {
    return invokeCommand<boolean>('mcp_approve_project_server', {
      workspaceRoot,
      serverId,
      signatureSha256,
    });
  }

  async scanExternalMcpImports(): Promise<readonly ExternalMcpImportCandidate[]> {
    return invokeCommand<ExternalMcpImportCandidate[]>('mcp_scan_external_imports');
  }

  async importExternalMcpServers(
    candidates: readonly McpServerConfig[],
  ): Promise<readonly McpServerConfig[]> {
    return invokeCommand<McpServerConfig[]>('mcp_import_external_servers', { candidates });
  }

  async getIdeMcpServerStatus(): Promise<IdeMcpServerStatus> {
    return invokeCommand<IdeMcpServerStatus>('mcp_ide_server_status');
  }

  async startIdeMcpServer(config?: IdeMcpServerConfig): Promise<IdeMcpServerStatus> {
    return invokeCommand<IdeMcpServerStatus>('mcp_ide_server_start', { config: config ?? null });
  }

  async stopIdeMcpServer(): Promise<IdeMcpServerStatus> {
    return invokeCommand<IdeMcpServerStatus>('mcp_ide_server_stop');
  }

  async setIdeMcpServerWriteTools(enabled: boolean): Promise<IdeMcpServerStatus> {
    return invokeCommand<IdeMcpServerStatus>('mcp_ide_server_set_write_tools', { enabled });
  }

  async subscribeIdeMcpServerEvents(
    onEvent: (event: IdeMcpServerEvent) => void,
  ): Promise<IdeMcpServerStatus> {
    const channel = createIpcChannel<IdeMcpServerEvent>((event) => onEvent(event));
    return invokeCommand<IdeMcpServerStatus>('mcp_ide_server_subscribe', { onEvent: channel });
  }

  async getIdeMcpServerCallLog(): Promise<readonly IdeMcpCallLogEntry[]> {
    return invokeCommand<IdeMcpCallLogEntry[]>('mcp_ide_server_call_log');
  }

  async respondIdeMcpApproval(requestId: string, approved: boolean): Promise<boolean> {
    return invokeCommand<boolean>('mcp_ide_server_respond_approval', { requestId, approved });
  }

  async getIdeMcpClientConfigSnippet(
    clientKind: McpClientSnippetKind,
  ): Promise<IdeMcpClientConfigSnippet> {
    return invokeCommand<IdeMcpClientConfigSnippet>('mcp_ide_server_client_config', {
      clientKind,
    });
  }

  async resolveMention(
    workspaceRoot: string | null,
    request: ResolveMentionRequest,
  ): Promise<ContextItem> {
    return invokeCommand<ContextItem>('ai_resolve_mention', {
      workspaceRoot,
      request,
    });
  }

  async listMentionCandidates(
    workspaceRoot: string | null,
    kind: MentionKind,
    query: string,
    limit = 20,
  ): Promise<readonly MentionCandidate[]> {
    return invokeCommand<MentionCandidate[]>('ai_list_mention_candidates', {
      workspaceRoot,
      kind,
      query,
      limit,
    });
  }

  async resolveEffectiveRules(
    workspaceRoot: string | null,
    referencedPaths: readonly string[],
  ): Promise<ResolvedRulesReport> {
    return invokeCommand<ResolvedRulesReport>('ai_resolve_effective_rules', {
      workspaceRoot,
      referencedPaths,
    });
  }

  async loadUserRules(): Promise<readonly UserRuleEntry[]> {
    return invokeCommand<UserRuleEntry[]>('ai_load_user_rules');
  }

  async saveUserRules(rules: readonly UserRuleEntry[]): Promise<readonly UserRuleEntry[]> {
    return invokeCommand<UserRuleEntry[]>('ai_save_user_rules', { rules });
  }

  async listChatSessions(
    workspaceRoot: string | null,
    limit = 100,
  ): Promise<readonly PersistedChatSessionSummary[]> {
    return invokeCommand<PersistedChatSessionSummary[]>('ai_chat_list_sessions', {
      workspaceRoot,
      limit,
    });
  }

  async loadChatSession(
    workspaceRoot: string | null,
    sessionId: string,
  ): Promise<PersistedChatSession | null> {
    return invokeCommand<PersistedChatSession | null>('ai_chat_load_session', {
      workspaceRoot,
      sessionId,
    });
  }

  async saveChatSession(
    workspaceRoot: string | null,
    session: PersistedChatSession,
  ): Promise<PersistedChatSessionSummary> {
    return invokeCommand<PersistedChatSessionSummary>('ai_chat_save_session', {
      workspaceRoot,
      session,
    });
  }

  async deleteChatSession(workspaceRoot: string | null, sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('ai_chat_delete_session', {
      workspaceRoot,
      sessionId,
    });
  }

  async searchChatSessions(
    workspaceRoot: string | null,
    query: string,
    limit = 30,
  ): Promise<readonly ChatSearchHit[]> {
    return invokeCommand<ChatSearchHit[]>('ai_chat_search_sessions', {
      workspaceRoot,
      query,
      limit,
    });
  }

  async listProjectMemories(workspaceRoot: string): Promise<readonly ProjectMemoryNote[]> {
    return invokeCommand<ProjectMemoryNote[]>('ai_memory_list', { workspaceRoot });
  }

  async saveProjectMemory(
    workspaceRoot: string,
    request: SaveProjectMemoryRequest,
  ): Promise<ProjectMemoryNote> {
    return invokeCommand<ProjectMemoryNote>('ai_memory_save', { workspaceRoot, request });
  }

  async deleteProjectMemory(workspaceRoot: string, slug: string): Promise<boolean> {
    return invokeCommand<boolean>('ai_memory_delete', { workspaceRoot, slug });
  }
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

  async discoverModels(
    providerId: string,
    forceRefresh = false,
  ): Promise<DiscoveredModelsResult | null> {
    try {
      const result = await invokeCommand<DiscoveredModelsResult | null>('ai_discover_models', {
        providerId,
        forceRefresh,
      });
      if (result && typeof result === 'object' && Array.isArray(result.models)) {
        return result;
      }
      return null;
    } catch {
      return null;
    }
  }

  async getSandboxStatus(): Promise<SandboxStatusDto | null> {
    try {
      const result = await invokeCommand<SandboxStatusDto>('ai_sandbox_status', {});
      if (result && typeof result === 'object' && typeof result.available === 'boolean') {
        return result;
      }
      return null;
    } catch {
      return null;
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
      readonly commandAllowlist?: readonly string[];
      readonly maxTokens?: number;
      readonly mode?: AgentMode;
      readonly resumeSessionId?: string | null;
      readonly budget?: AgentBudgetConfig | null;
      readonly thinking?: ThinkingConfig | null;
      readonly extraContext?: ContextBundle | null;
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
      commandAllowlist: request.commandAllowlist ?? null,
      maxTokens: request.maxTokens ?? null,
      mode: request.mode ?? null,
      resumeSessionId: request.resumeSessionId ?? null,
      budget: request.budget ?? null,
      thinking: request.thinking ?? null,
      extraContext: request.extraContext ?? null,
      onEvent: channel,
    });
  }

  async respondApproval(sessionId: string, callId: string, approved: boolean): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_approval', { sessionId, callId, approved });
  }

  async respondPlan(
    sessionId: string,
    action: 'approve' | 'revise' | 'reject',
    feedback?: string | null,
    modifiedSteps?: readonly BackendAgentPlanStep[] | null,
  ): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_plan', {
      sessionId,
      action,
      feedback: feedback ?? null,
      modifiedSteps: modifiedSteps ?? null,
    });
  }

  async respondBudget(
    sessionId: string,
    continueRun: boolean,
    addTokens?: number | null,
    addCostUsd?: number | null,
    addDurationSecs?: number | null,
  ): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_budget', {
      sessionId,
      continueRun,
      addTokens: addTokens ?? null,
      addCostUsd: addCostUsd ?? null,
      addDurationSecs: addDurationSecs ?? null,
    });
  }

  async cancelAgent(sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_cancel', { sessionId });
  }

  async applyChangeSet(
    workspaceRoot: string,
    changeSet: BackendAiChangeSet,
    checkpointLabel?: string | null,
    sessionId?: string | null,
    messageId?: string | null,
  ): Promise<BackendAgentCheckpoint> {
    return invokeCommand<BackendAgentCheckpoint>('ai_agent_apply_changeset', {
      workspaceRoot,
      changeSet,
      checkpointLabel: checkpointLabel ?? null,
      sessionId: sessionId ?? null,
      messageId: messageId ?? null,
    });
  }

  async restoreCheckpoint(workspaceRoot: string, checkpointId: string): Promise<number> {
    return invokeCommand<number>('ai_agent_restore_checkpoint', { workspaceRoot, checkpointId });
  }

  async listSessions(workspaceRoot: string): Promise<readonly AgentSessionSummary[]> {
    return invokeCommand<AgentSessionSummary[]>('ai_agent_list_sessions', { workspaceRoot });
  }

  async loadSession(workspaceRoot: string, sessionId: string): Promise<PersistedAgentSession> {
    return invokeCommand<PersistedAgentSession>('ai_agent_load_session', {
      workspaceRoot,
      sessionId,
    });
  }

  async deleteSession(workspaceRoot: string, sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_delete_session', { workspaceRoot, sessionId });
  }

  async rollbackToCheckpoint(
    workspaceRoot: string,
    checkpointId: string,
    sessionId?: string | null,
  ): Promise<AgentRollbackResult> {
    return invokeCommand<AgentRollbackResult>('ai_agent_rollback_to_checkpoint', {
      workspaceRoot,
      checkpointId,
      sessionId: sessionId ?? null,
    });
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

  async generateDocsLive(request: {
    readonly code: string;
    readonly language: string;
    readonly symbolName: string;
    readonly providerId?: string | null;
    readonly model?: string | null;
    readonly workspaceRoot?: string | null;
  }): Promise<string> {
    return invokeCommand<string>('ai_generate_docs_live', {
      code: request.code,
      language: request.language,
      symbolName: request.symbolName,
      providerId: request.providerId ?? null,
      model: request.model ?? null,
      workspaceRoot: request.workspaceRoot ?? null,
    });
  }

  async listAcpAgents(workspaceRoot?: string | null): Promise<readonly AcpAgentDescriptor[]> {
    return invokeCommand<AcpAgentDescriptor[]>('acp_list_agents', {
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async loadAcpRegistrySettings(): Promise<AcpRegistrySettings> {
    return invokeCommand<AcpRegistrySettings>('acp_load_registry_settings', {});
  }

  async saveAcpRegistrySettings(settings: AcpRegistrySettings): Promise<AcpRegistrySettings> {
    return invokeCommand<AcpRegistrySettings>('acp_save_registry_settings', { settings });
  }

  async fetchAcpPublicRegistry(
    registryUrl?: string | null,
    workspaceRoot?: string | null,
  ): Promise<readonly AcpAgentDescriptor[]> {
    return invokeCommand<AcpAgentDescriptor[]>('acp_fetch_public_registry', {
      registryUrl: registryUrl ?? null,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async startAcpSession(
    sessionId: string,
    request: AcpStartSessionRequest,
    onEvent: (event: AcpEvent) => void,
  ): Promise<AcpSessionInfo> {
    const channel = createIpcChannel<AcpEvent>((ev) => onEvent(ev));
    return invokeCommand<AcpSessionInfo>('acp_start_session', {
      sessionId,
      request,
      onEvent: channel,
    });
  }

  async sendAcpPrompt(
    sessionId: string,
    prompt: string,
    attachments?: readonly AcpPromptAttachment[] | null,
  ): Promise<AcpPromptTurnResult> {
    return invokeCommand<AcpPromptTurnResult>('acp_send_prompt', {
      sessionId,
      prompt,
      attachments: attachments ?? null,
    });
  }

  async cancelAcpPrompt(sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('acp_cancel_prompt', { sessionId });
  }

  async respondAcpPermission(
    sessionId: string,
    requestId: string,
    optionId: string | null,
    cancelled: boolean,
  ): Promise<boolean> {
    return invokeCommand<boolean>('acp_respond_permission', {
      sessionId,
      requestId,
      optionId,
      cancelled,
    });
  }

  async setAcpMode(sessionId: string, modeId: string): Promise<AcpSessionInfo> {
    return invokeCommand<AcpSessionInfo>('acp_set_mode', { sessionId, modeId });
  }

  async setAcpConfigOption(
    sessionId: string,
    configId: string,
    value: string,
    isBoolean?: boolean | null,
  ): Promise<readonly AcpConfigOption[]> {
    return invokeCommand<AcpConfigOption[]>('acp_set_config_option', {
      sessionId,
      configId,
      value,
      isBoolean: isBoolean ?? null,
    });
  }

  async stopAcpSession(sessionId: string): Promise<boolean> {
    return invokeCommand<boolean>('acp_stop_session', { sessionId });
  }

  async restartAcpSession(
    sessionId: string,
    onEvent: (event: AcpEvent) => void,
  ): Promise<AcpSessionInfo> {
    const channel = createIpcChannel<AcpEvent>((ev) => onEvent(ev));
    return invokeCommand<AcpSessionInfo>('acp_restart_session', {
      sessionId,
      onEvent: channel,
    });
  }
}

export function createAiAgentBackend(): AiAgentBackendApi | null {
  return isDesktopRuntime() ? new TauriAiAgentBackend() : null;
}

export class TauriAgentSessionsBackend implements AgentSessionsBackendApi {
  async getSettings(): Promise<AgentSessionGlobalSettings> {
    return invokeCommand<AgentSessionGlobalSettings>('agent_session_get_settings', {});
  }

  async saveSettings(settings: AgentSessionGlobalSettings): Promise<AgentSessionGlobalSettings> {
    return invokeCommand<AgentSessionGlobalSettings>('agent_session_save_settings', { settings });
  }

  async listSessions(
    workspaceRoot: string,
    includeArchived = false,
  ): Promise<readonly ManagedSessionSummary[]> {
    return invokeCommand<ManagedSessionSummary[]>('agent_session_list', {
      workspaceRoot,
      includeArchived,
    });
  }

  async getSession(workspaceRoot: string, sessionId: string): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_get', { workspaceRoot, sessionId });
  }

  async subscribeEvents(onEvent: (event: AgentSessionHubEvent) => void): Promise<void> {
    const channel = createIpcChannel<AgentSessionHubEvent>((ev) => onEvent(ev));
    await invokeCommand<void>('agent_session_subscribe_events', { onEvent: channel });
  }

  async createAndStart(request: CreateAgentSessionRequest): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_create_and_start', { request });
  }

  async startMultiAgent(request: StartMultiAgentRequest): Promise<readonly ManagedAgentSession[]> {
    return invokeCommand<ManagedAgentSession[]>('agent_session_start_multi', { request });
  }

  async sendPrompt(
    workspaceRoot: string,
    sessionId: string,
    prompt: string,
  ): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_send_prompt', {
      workspaceRoot,
      sessionId,
      prompt,
    });
  }

  async stopSession(workspaceRoot: string, sessionId: string): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_stop', { workspaceRoot, sessionId });
  }

  async resumeSession(
    workspaceRoot: string,
    sessionId: string,
    prompt?: string | null,
  ): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_resume', {
      workspaceRoot,
      sessionId,
      prompt: prompt ?? null,
    });
  }

  async duplicateSession(
    workspaceRoot: string,
    sessionId: string,
    autoStart = false,
  ): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_duplicate', {
      workspaceRoot,
      sessionId,
      autoStart,
    });
  }

  async archiveSession(
    workspaceRoot: string,
    sessionId: string,
    archived: boolean,
  ): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_archive', {
      workspaceRoot,
      sessionId,
      archived,
    });
  }

  async deleteWorktree(
    workspaceRoot: string,
    sessionId: string,
    deleteBranch: boolean,
    force: boolean,
  ): Promise<WorktreeDeletionReport> {
    return invokeCommand<WorktreeDeletionReport>('agent_session_delete_worktree', {
      workspaceRoot,
      sessionId,
      deleteBranch,
      force,
    });
  }

  async getReviewDiff(workspaceRoot: string, sessionId: string): Promise<SessionReviewDiff> {
    return invokeCommand<SessionReviewDiff>('agent_session_get_review_diff', {
      workspaceRoot,
      sessionId,
    });
  }

  async applyReviewDecision(
    workspaceRoot: string,
    sessionId: string,
    filePath: string,
    hunkId: string | null,
    decision: 'accept' | 'reject',
  ): Promise<SessionReviewDiff> {
    return invokeCommand<SessionReviewDiff>('agent_session_apply_review_decision', {
      workspaceRoot,
      sessionId,
      filePath,
      hunkId,
      decision,
    });
  }

  async sendInlineComment(request: InlineReviewCommentRequest): Promise<ManagedAgentSession> {
    return invokeCommand<ManagedAgentSession>('agent_session_send_inline_comment', { request });
  }

  async runGates(
    workspaceRoot: string,
    sessionId: string,
    gates: SessionGateConfig,
  ): Promise<SessionGateSuiteResult> {
    return invokeCommand<SessionGateSuiteResult>('agent_session_run_gates', {
      workspaceRoot,
      sessionId,
      gates,
    });
  }

  async integrate(
    workspaceRoot: string,
    sessionId: string,
    strategy: SessionIntegrationStrategy,
    commitMessage?: string | null,
  ): Promise<SessionIntegrationResult> {
    return invokeCommand<SessionIntegrationResult>('agent_session_integrate', {
      workspaceRoot,
      sessionId,
      strategy,
      commitMessage: commitMessage ?? null,
    });
  }

  async createPullRequest(request: SessionCreatePrRequest): Promise<CreatePullRequestResult> {
    return invokeCommand<CreatePullRequestResult>('agent_session_create_pr', { request });
  }

  async respondToolApproval(
    sessionId: string,
    callId: string,
    approved: boolean,
  ): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_approval', {
      sessionId,
      callId,
      approved,
    });
  }

  async respondPlanApproval(
    sessionId: string,
    action: 'approve' | 'revise' | 'reject',
    feedback?: string | null,
  ): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_plan', {
      sessionId,
      action,
      feedback: feedback ?? null,
      modifiedSteps: null,
    });
  }

  async respondBudgetApproval(sessionId: string, continueRun: boolean): Promise<boolean> {
    return invokeCommand<boolean>('ai_agent_respond_budget', {
      sessionId,
      continueRun,
      addTokens: null,
      addCostUsd: null,
      addDurationSecs: null,
    });
  }

  async respondAcpPermission(
    sessionId: string,
    requestId: string,
    optionId: string | null,
    cancelled: boolean,
  ): Promise<boolean> {
    return invokeCommand<boolean>('acp_respond_permission', {
      sessionId,
      requestId,
      optionId,
      cancelled,
    });
  }
}

export function createAgentSessionsBackend(): AgentSessionsBackendApi | null {
  return isDesktopRuntime() ? new TauriAgentSessionsBackend() : null;
}

export function createWorkspaceBackend(): WorkspaceBackendApi {
  return isDesktopRuntime() ? new TauriWorkspaceBackend() : new BrowserWorkspaceBackendFake();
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

const KNOWN_LAUNCH_CONFIG_KEYS = new Set<string>([
  'name',
  'type',
  'request',
  'program',
  'args',
  'cwd',
  'env',
  'runtimeExecutable',
  'runtimeArgs',
  'port',
  'host',
  'sourceMaps',
  'stopOnEntry',
  'preLaunchTask',
  'console',
  'cargo',
  'extra',
]);

/**
 * Direct Tauri IPC implementation of `DebugBackendApi` backed by Rust `crates/dc-debug`
 * (real DAP 1.60 client over stdio/TCP + `Channel<DebugEvent>` streaming).
 * Never extends `BrowserDebugBackendFake` and never simulates fake stepping or variables.
 */
export class TauriDebugBackend implements DebugBackendApi {
  readonly isBrowserFake = false;
  async detectAdapters(workspaceRoot?: string): Promise<readonly DetectedDebugAdapter[]> {
    return invokeCommand<DetectedDebugAdapter[]>('debug_detect_adapters', {
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async listAdapterRegistry(
    workspaceRoot?: string,
  ): Promise<readonly DebugAdapterRegistryStatus[]> {
    return invokeCommand<DebugAdapterRegistryStatus[]>('debug_list_adapter_registry', {
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  async installAdapter(
    adapterId: string,
    confirmed: boolean,
    workspaceRoot?: string,
    onProgress?: (progress: DebugAdapterInstallProgress) => void,
  ): Promise<DebugAdapterInstallResult> {
    const onProgressChannel = createIpcChannel<DebugAdapterInstallProgress>((progress) => {
      onProgress?.(progress);
    });
    return invokeCommand<DebugAdapterInstallResult>('debug_install_adapter', {
      adapterId,
      confirmed,
      workspaceRoot: workspaceRoot ?? null,
      onProgress: onProgressChannel,
    });
  }

  async uninstallAdapter(adapterId: string, workspaceRoot?: string): Promise<boolean> {
    return invokeCommand<boolean>('debug_uninstall_adapter', {
      adapterId,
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
    options?: StartDebugSessionOptions,
  ): Promise<DebugSessionSnapshot> {
    const onEventChannel = createIpcChannel<DebugEvent>((ev) => {
      onEvent?.(ev);
    });
    const topLevelExtras: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(config as unknown as Record<string, unknown>)) {
      if (!KNOWN_LAUNCH_CONFIG_KEYS.has(key) && value !== undefined) {
        topLevelExtras[key] = value;
      }
    }
    const wireConfig: RustLaunchConfiguration & Record<string, unknown> = {
      ...topLevelExtras,
      ...(config.extra ?? {}),
      name: config.name,
      type: config.type,
      request: config.request,
      program: config.program ?? null,
      args: config.args ? [...config.args] : [],
      cwd: config.cwd ?? null,
      env: config.env ? { ...config.env } : {},
      runtimeExecutable: config.runtimeExecutable ?? null,
      runtimeArgs: config.runtimeArgs ? [...config.runtimeArgs] : [],
      port: config.port ?? null,
      host: config.host ?? null,
      sourceMaps: config.sourceMaps ?? null,
      stopOnEntry: config.stopOnEntry ?? null,
      preLaunchTask: config.preLaunchTask ?? null,
      console: config.console ?? null,
      cargo: config.cargo
        ? {
            args: config.cargo.args ? [...config.cargo.args] : [],
            package: config.cargo.package ?? null,
            bin: config.cargo.bin ?? null,
            test: config.cargo.test ?? null,
          }
        : null,
    };
    const wireBreakpoints: RustBreakpointSpec[] = breakpoints.map((bp) => ({ ...bp }));
    return invokeCommand<DebugSessionSnapshot>('debug_start_session', {
      config: wireConfig,
      breakpoints: wireBreakpoints,
      workspaceRoot: workspaceRoot ?? null,
      activeFile: options?.activeFile ?? null,
      exceptionFilters: options?.exceptionFilters ? [...options.exceptionFilters] : null,
      onEvent: onEventChannel,
    });
  }

  async listSessions(): Promise<readonly DebugSessionSnapshot[]> {
    return invokeCommand<DebugSessionSnapshot[]>('debug_list_sessions');
  }

  async getSessionSnapshot(sessionId: string, threadId?: number): Promise<DebugSessionSnapshot> {
    return invokeCommand<DebugSessionSnapshot>('debug_get_session_snapshot', {
      sessionId,
      threadId: threadId ?? null,
    });
  }

  async buildZeroConfigLaunch(request: ZeroConfigLaunchRequest): Promise<LaunchConfiguration> {
    return invokeCommand<LaunchConfiguration>('debug_build_zero_config_launch', { request });
  }

  async setExceptionBreakpoints(sessionId: string, filters: readonly string[]): Promise<void> {
    await invokeCommand<void>('debug_set_exception_breakpoints', {
      sessionId,
      filters: [...filters],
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

  async saveLaunchConfigs(
    workspaceRoot: string,
    configFile: {
      readonly version: string;
      readonly configurations: readonly LaunchConfiguration[];
    },
  ): Promise<string> {
    return invokeCommand<string>('debug_save_launch_configs', {
      workspaceRoot,
      configFile,
    });
  }

  async setFunctionBreakpoints(
    sessionId: string,
    breakpoints: readonly {
      readonly name: string;
      readonly condition?: string | null;
      readonly hitCondition?: string | null;
    }[],
  ): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_set_function_breakpoints', {
      sessionId,
      breakpoints: [...breakpoints],
    });
  }

  async dataBreakpointInfo(
    sessionId: string,
    name: string,
    variablesReference?: number,
    frameId?: number,
  ): Promise<Record<string, unknown>> {
    return invokeCommand<Record<string, unknown>>('debug_data_breakpoint_info', {
      sessionId,
      variablesReference: variablesReference ?? null,
      name,
      frameId: frameId ?? null,
    });
  }

  async setDataBreakpoints(
    sessionId: string,
    breakpoints: readonly { readonly dataId: string; readonly accessType?: string }[],
  ): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_set_data_breakpoints', {
      sessionId,
      breakpoints: [...breakpoints],
    });
  }

  async stepInTargets(
    sessionId: string,
    frameId: number,
  ): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_step_in_targets', {
      sessionId,
      frameId,
    });
  }

  async gotoTargets(
    sessionId: string,
    sourcePath: string,
    line: number,
    column?: number,
  ): Promise<readonly Record<string, unknown>[]> {
    return invokeCommand<Record<string, unknown>[]>('debug_goto_targets', {
      sessionId,
      sourcePath,
      line,
      column: column ?? null,
    });
  }

  async gotoTarget(sessionId: string, threadId: number, targetId: number): Promise<void> {
    await invokeCommand<void>('debug_goto', { sessionId, threadId, targetId });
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
function normalizeDiscoveredTestNode(node: TestNode): TestNode {
  const rawChildren = Array.isArray(node.children) ? node.children : [];
  const rawTags = Array.isArray(node.tags) ? node.tags : [];
  return {
    ...node,
    tags: rawTags,
    children: rawChildren.map(normalizeDiscoveredTestNode),
  };
}

export class TauriTestBackend implements TestBackendApi {
  readonly isBrowserFake = false;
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
      const result = await invokeCommand<TestDiscoveryResult>('test_discover_workspace', {
        workspaceRoot,
      });
      return {
        ...result,
        frameworks: Array.isArray(result.frameworks) ? result.frameworks : [],
        roots: Array.isArray(result.roots) ? result.roots.map(normalizeDiscoveredTestNode) : [],
      };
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
    const wireRequest: RustTestRunRequest = {
      runId: request.runId,
      workspaceRoot: request.workspaceRoot,
      framework: request.framework ?? 'vitest',
      scope: request.scope,
      targetFiles: request.targetFiles ? [...request.targetFiles] : [],
      testNamePattern: request.testNamePattern ?? null,
      testIds: request.testIds ? [...request.testIds] : [],
      collectCoverage: request.collectCoverage,
      watch: request.watch,
      extraArgs: request.extraArgs ? [...request.extraArgs] : [],
    };
    return invokeCommand<TestRunExecutionResult>('test_run_suite', {
      request: wireRequest,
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
  readonly isBrowserFake = false;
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
      const detail =
        err instanceof Error
          ? err.message
          : typeof err === 'object' &&
              err !== null &&
              'message' in err &&
              typeof (err as { readonly message?: unknown }).message === 'string'
            ? (err as { readonly message: string }).message
            : String(err);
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
      return await invokeCommand<HttpHistoryEntry[]>('http_load_history', {});
    } catch {
      return [];
    }
  }

  async clearHistory(): Promise<void> {
    await invokeCommand<void>('http_clear_history', {});
  }
}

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

function mapSecuritySeverity(raw: string): SecuritySeverity {
  const lower = raw.toLowerCase();
  if (lower === 'critical') return 'critical';
  if (lower === 'high') return 'high';
  if (lower === 'low' || lower === 'info') return 'low';
  return 'moderate';
}

function mapProcessSubsystem(raw: string): ProcessSubsystem {
  const lower = raw.toLowerCase();
  if (lower === 'ide-shell' || lower.includes('ide-shell')) return 'ide-shell';
  if (lower.includes('lsp')) return 'lsp';
  if (lower.includes('dap') || lower.includes('debug')) return 'dap';
  if (lower.includes('pty') || lower.includes('terminal') || lower.includes('shell')) return 'pty';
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
    const state = await invokeCommand<RustWorkspaceTrustState>('security_load_trust', {});
    return { trustedFolders: state.trustedFolders };
  }

  async trustFolder(folderPath: string): Promise<{ readonly trustedFolders: readonly string[] }> {
    const state = await invokeCommand<RustWorkspaceTrustState>('security_trust_folder', {
      folderPath,
    });
    return { trustedFolders: state.trustedFolders };
  }

  async revokeTrust(folderPath: string): Promise<{ readonly trustedFolders: readonly string[] }> {
    const state = await invokeCommand<RustWorkspaceTrustState>('security_revoke_trust', {
      folderPath,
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
    });
  }

  async listBackups(workspaceRoot: string): Promise<readonly BackupGenerationItem[]> {
    const rows = await invokeCommand<RustBackupGenerationEntry[]>('recovery_list_backups', {
      workspaceRoot,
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
    }>('diagnostics_export_bundle', { outputPath });
  }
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
      onProgress: onProgressChannel,
    });
  }

  async cancelBackgroundIndex(workspaceRoot: string): Promise<boolean> {
    return invokeCommand<boolean>('index_cancel_background', { workspaceRoot });
  }

  async getIndexStats(workspaceRoot: string): Promise<BackendIndexStats> {
    return invokeCommand<BackendIndexStats>('index_stats', { workspaceRoot });
  }

  async reindexWorkspace(workspaceRoot: string): Promise<BackendIndexStats> {
    return invokeCommand<BackendIndexStats>('index_workspace_summary', {
      workspaceRoot,
    });
  }

  async invalidateCaches(workspaceRoot: string): Promise<BackendIndexStats> {
    return invokeCommand<BackendIndexStats>('index_invalidate_caches', {
      workspaceRoot,
    });
  }

  async getSemanticIndexStatus(workspaceRoot: string): Promise<SemanticIndexStatus> {
    return invokeCommand<SemanticIndexStatus>('index_semantic_status', { workspaceRoot });
  }

  async loadEmbeddingConfig(): Promise<EmbeddingConfig> {
    return invokeCommand<EmbeddingConfig>('index_load_embedding_config');
  }

  async saveEmbeddingConfig(config: EmbeddingConfig): Promise<EmbeddingConfig> {
    return invokeCommand<EmbeddingConfig>('index_save_embedding_config', { config });
  }

  async rebuildSemanticIndex(
    workspaceRoot: string,
    onProgress: (event: BackendIndexProgressEvent) => void,
  ): Promise<SemanticIndexStatus> {
    const onProgressChannel = createIpcChannel<RustIndexProgressEvent>((ev) => {
      onProgress({
        phase: ev.phase,
        processedFiles: ev.processedFiles,
        totalFiles: ev.totalFiles,
        currentPath: ev.currentFile ?? null,
      });
    });
    return invokeCommand<SemanticIndexStatus>('index_rebuild_semantic', {
      workspaceRoot,
      onProgress: onProgressChannel,
    });
  }

  async hybridSearch(
    workspaceRoot: string,
    query: string,
    limit = 10,
    pathPrefix?: string | null,
    contextFiles?: readonly string[],
  ): Promise<HybridSearchResult> {
    return invokeCommand<HybridSearchResult>('index_hybrid_search', {
      workspaceRoot,
      query,
      limit,
      pathPrefix: pathPrefix ?? null,
      contextFiles: contextFiles ?? null,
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
    const entries = await invokeCommand<RustScratchFileEntry[]>('core_list_scratches', {});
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
    return invokeCommand<string>('core_read_scratch', { name });
  }

  async saveScratch(name: string, content: string): Promise<ScratchFileEntry> {
    const s = await invokeCommand<RustScratchFileEntry>('core_save_scratch', {
      name,
      content,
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
    await invokeCommand<void>('core_delete_scratch', { name });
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
        endLine: t.endLine && t.endLine >= t.line ? t.endLine : t.line,
        column: t.column,
        tag: mapTodoTag(t.tag),
        text: t.text,
        continuationLines:
          t.continuationLines && t.continuationLines.length > 0 ? t.continuationLines : undefined,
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

  async putLocalHistoryLabel(filePath: string, label: string, content: string): Promise<void> {
    await invokeCommand('local_history_put_label', {
      filePath,
      content,
      label,
    });
  }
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
    const raw = await invokeCommand<RustProfileStoreState>('core_load_profiles', {});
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
          leftDock: {
            open: l.leftDockOpen,
            sizePx: 260,
            primaryToolId: l.leftToolId,
            secondaryToolId: null,
            splitRatio: 0.5,
          },
          rightDock: {
            open: l.rightDockOpen,
            sizePx: 300,
            primaryToolId: l.rightToolId,
            secondaryToolId: null,
            splitRatio: 0.5,
          },
          bottomDock: {
            open: l.bottomDockOpen,
            heightPx: 240,
            activeToolId: l.bottomToolId,
          },
          editorTree: { kind: 'leaf', paneId: 'pane-main' },
          activePaneId: 'pane-main',
          pinnedLeftTools: null,
          leftToolPlacement: null,
          session: null,
        },
      })),
      projectProfiles: this.lastRawProfileStore?.projectProfiles ?? {},
    };
    const saved = await invokeCommand<RustProfileStoreState>('core_save_profiles', {
      state: payload,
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
      leftDockOpen: l.layout.leftDock.open,
      leftToolId: l.layout.leftDock.primaryToolId,
      rightDockOpen: l.layout.rightDock.open,
      rightToolId: l.layout.rightDock.primaryToolId,
      bottomDockOpen: l.layout.bottomDock.open,
      bottomToolId: l.layout.bottomDock.activeToolId,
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
    const css = cssMap[node.nodeId];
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

  async getCdpSnapshot(): Promise<BackendDevToolsSnapshot> {
    const raw = await invokeCommand<RustDevToolsSnapshot>('devtools_cdp_snapshot');
    return mapRustDevToolsSnapshot(raw);
  }
}

export function extractCrossPlatformBasename(filePath: string): string {
  const parts = filePath.split(/[\\/]/).filter((p) => p.length > 0);
  return parts[parts.length - 1] ?? filePath;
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
      relPath: extractCrossPlatformBasename(afterPath),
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

  async recordIpcMetric(command: string, durationMs: number): Promise<void> {
    await invokeCommand<void>('profile_record_ipc_metric', { command, durationMs });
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
      {},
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
    });
    return mapRustLockToUi(result.lock);
  }

  async pinPackage(packageId: string, pinned: boolean): Promise<InstalledExtLock> {
    const lock = await invokeCommand<RustInstalledPackageLock>('marketplace_pin_package', {
      packageId,
      pinned,
    });
    return mapRustLockToUi(lock);
  }

  async uninstallPackage(packageId: string): Promise<void> {
    await invokeCommand<RustInstalledPackageLock>('marketplace_uninstall_package', {
      packageId,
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

  async getExtensionDetails(
    namespace: string,
    name: string,
    version?: string | null,
  ): Promise<MarketplaceListingItem | null> {
    const details = await invokeCommand<{
      readonly listing: RustMarketplaceListing;
      readonly license?: string | null;
    } | null>('marketplace_get_extension_details', {
      namespace,
      name,
      version: version ?? null,
      baseUrl: null,
    });
    if (!details) return null;
    const item = details.listing;
    return {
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
      license: details.license ?? 'Open VSX',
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
    };
  }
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
    return configs.map((c, idx) => {
      const normalizedSource = (c.sourcePath ?? '').replace(/\\/g, '/');
      const slashIdx = normalizedSource.lastIndexOf('/');
      const configDir = slashIdx > 0 ? normalizedSource.slice(0, slashIdx) : null;
      return {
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
        dockerComposeFiles: [...c.dockerComposeFile],
        serviceName: c.service ?? null,
        configDir,
      };
    });
  }

  async startDevContainer(
    workspaceRoot: string,
    item: DevContainerItem,
    workspaceTrusted: boolean,
    onLog: (line: string) => void,
  ): Promise<{ readonly started: boolean; readonly containerId: string | null }> {
    const channel = createIpcChannel<string>(onLog);
    const composeFiles =
      item.dockerComposeFiles && item.dockerComposeFiles.length > 0
        ? [...item.dockerComposeFiles]
        : item.sourceKind === 'compose'
          ? ['docker-compose.yml']
          : [];
    const res = await invokeCommand<{
      readonly started: boolean;
      readonly containerId?: string | null;
    }>('remote_start_devcontainer_live', {
      workspaceRoot,
      config: {
        name: item.name,
        image: item.sourceKind === 'image' ? item.imageOrService : null,
        build: null,
        dockerComposeFile: composeFiles,
        service: item.serviceName ?? null,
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
        ports: [...(p.ports ?? [])],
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
        ports: [...(w.ports ?? [])],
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

  async getResourceYaml(
    context: string | null,
    namespace: string,
    kind: string,
    name: string,
  ): Promise<string> {
    const rustKind =
      kind === 'Pod' || kind === 'pod'
        ? 'pod'
        : kind === 'StatefulSet' || kind === 'statefulSet'
          ? 'statefulSet'
          : kind === 'Service' || kind === 'service'
            ? 'service'
            : kind === 'Ingress' || kind === 'ingress'
              ? 'ingress'
              : 'deployment';
    return invokeCommand<string>('k8s_get_resource_yaml_live', {
      context,
      namespace,
      kind: rustKind,
      name,
    });
  }

  async listPortForwards(): Promise<readonly K8sPortForwardEntry[]> {
    const rows = await invokeCommand<
      {
        readonly id: string;
        readonly context: string;
        readonly namespace: string;
        readonly resourceName: string;
        readonly localPort: number;
        readonly targetPort: number;
        readonly active: boolean;
      }[]
    >('k8s_list_port_forwards');
    return rows.map((r) => ({ ...r }));
  }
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

export function parseCollabCodeRef(
  raw: string | null | undefined,
): { readonly filePath: string; readonly lineNumber: number } | null {
  const trimmed = raw?.trim();
  if (!trimmed) {
    return null;
  }
  const lastColon = trimmed.lastIndexOf(':');
  if (lastColon <= 0 || lastColon === trimmed.length - 1) {
    return null;
  }
  const filePath = trimmed.slice(0, lastColon);
  const lineStr = trimmed.slice(lastColon + 1);
  if (!/^\d+$/.test(lineStr)) {
    return null;
  }
  const lineNumber = Number.parseInt(lineStr, 10);
  if (!filePath || !Number.isFinite(lineNumber) || lineNumber < 1) {
    return null;
  }
  return { filePath, lineNumber };
}

function mapRustCollabChat(msg: RustCollabChatMessage): CollabChatEntry {
  const parsedRef = parseCollabCodeRef(msg.codeRef);
  const ts = msg.timestampMs > 0 ? new Date(msg.timestampMs) : new Date();
  return {
    id: msg.id,
    senderId: msg.senderId === 'host' ? 'local-host' : msg.senderId,
    senderName: msg.senderName,
    colorToken: msg.senderId === 'host' ? '--dc-collab-1' : '--dc-collab-2',
    timestamp: `${String(ts.getHours()).padStart(2, '0')}:${String(ts.getMinutes()).padStart(2, '0')}`,
    text: msg.text,
    codeRef: parsedRef,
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

  async sendOps(filePath: string, ops: readonly unknown[]): Promise<void> {
    await invokeCommand<void>('collab_send_ops', { filePath, ops: [...ops] });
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
