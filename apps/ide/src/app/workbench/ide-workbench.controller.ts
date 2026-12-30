import {
  DestroyRef,
  ElementRef,
  EnvironmentInjector,
  Injectable,
  computed,
  inject,
  signal,
} from '@angular/core';
import type { CompareViewMode } from '@dev-commander/file-compare';
import { GIT_BACKEND_API } from '@dev-commander/git-browser/token';
import type { QuickNavMode } from '@dev-commander/ide-workbench/search';
import {
  AiAgentPanelTab,
  AnalysisPanelTab,
  CopyReferenceOption,
  ExtensionStatusBarItemDto,
  LocalHistoryDialogMode,
  LocalHistorySelectionRange,
  LspService,
  PowerToolsTab,
  ProjectExplorerService,
  SearchReplaceService,
  SecurityPanelTab,
  ServicesPanelTab,
  SettingsPageId,
  SettingsStoreService,
  SyncConflictPayloadDto,
  SyncConflictResolutionDto,
  WORKSPACE_BACKEND_API,
  WorkspaceFileEntry,
  WorkspacePackagesService,
} from '@dev-commander/ide-workbench/tokens';
import type { TerminalAiCommandGenerator } from '@dev-commander/shell-console/ai-agent';
import {
  BufferSummary,
  CreateBufferOptions,
  EditorBlameAnnotation,
  EditorGitHunk,
  EditorImageMetrics,
  InlineEditMentionOption,
  ViewportFrame,
  VimStatusDto,
} from '@dev-commander/super-editor/core';
import type { SuperEditorComponent } from '@dev-commander/super-editor/core';
import {
  ActionCatalogService,
  CommandHistoryService,
  ContextMenuService,
  I18nService,
  IconThemeService,
  KeymapProfileId,
  KeyboardDispatcherService,
  LayoutService,
  PaletteItemKind,
  ThemeService,
  ToastService,
} from '@dev-commander/ui-kit';
import { AppInfo, IdeBackendApi, ShellProfile } from '../core/backend/ide-backend.api';
import { BackendConnectionService } from '../core/backend/backend-connection.service';
import {
  EditorWorkspacePanelKind,
  FileCompareHandle,
  GitBrowserHandle,
  GitCommitSidebarHandle,
  ShellConsoleHandle,
} from './workbench.handles';
import { WorkbenchComputedService } from './services/workbench-computed.service';
import { registerWorkbenchEffects } from './services/workbench-effects.helper';
import { WorkbenchRuntimeState } from './services/workbench-runtime.state';
import { WorkbenchProjectService } from './services/workbench-project.service';
import { WorkbenchRecentProjectsService } from './services/workbench-recent-projects';
import { WorkbenchProjectFilesService } from './services/workbench-project-files.service';
import { WorkbenchEditorTabsService } from './services/workbench-editor-tabs.service';
import { WorkbenchEditorActionsService } from './services/workbench-editor-actions.service';
import { WorkbenchNavigationService } from './services/workbench-navigation.service';
import { WorkbenchBookmarksService } from './services/workbench-bookmarks.service';
import { WorkbenchClipboardCompareService } from './services/workbench-clipboard-compare.service';
import { WorkbenchCloneService } from './services/workbench-clone.service';
import { WorkbenchGitContextActionsService } from './services/workbench-git-context-actions.service';
import { WorkbenchGitService } from './services/workbench-git.service';
import { WorkbenchGitWorkingCopy } from './services/workbench-git-working-copy';
import { WorkbenchRunDebugService } from './services/workbench-run-debug.service';
import { WorkbenchThemeStudioService } from './services/workbench-theme-studio.service';
import { WorkbenchToolsService } from './services/workbench-tools.service';
import { LazyWorkbenchServices } from './services/lazy-workbench-services';
import { WorkbenchAiService } from './services/workbench-ai.service';
import { WorkspaceTrustPromptService } from './workspace-trust-prompt.service';
import {
  BOTTOM_OVERFLOW_TOOLS,
  BOTTOM_PRIMARY_TOOLS,
  DEFAULT_SCRIPTS,
  EXTERNAL_FILE_CHANGE_SOURCE,
  EditorFileTab,
  ExternalFileChangeSource,
  INITIAL_FILES,
  LEFT_STRIPE_TOOLS,
  PendingCreateIgnoreFile,
  bind,
} from './services/workbench-helpers';

export type {
  BottomToolDescriptor,
  EditorWorkspacePanelKind,
  LeftToolDescriptor,
} from './workbench.handles';
export type { ExternalFileChangeSource, PendingCreateIgnoreFile };
export {
  buildRunFileCommand,
  computeZoomAdjustedDockSize,
  describeBackendError,
  EXTERNAL_FILE_CHANGE_SOURCE,
  isRestrictedModeError,
  toRelativeRepoPath,
} from './services/workbench-helpers';
export const WORKBENCH_DOMAIN_SERVICES = [
  WorkbenchComputedService,
  WorkbenchProjectService,
  WorkbenchRecentProjectsService,
  WorkbenchProjectFilesService,
  WorkbenchEditorTabsService,
  WorkbenchEditorActionsService,
  WorkbenchNavigationService,
  WorkbenchBookmarksService,
  WorkbenchGitService,
  WorkbenchGitContextActionsService,
  WorkbenchRunDebugService,
  WorkbenchToolsService,
  WorkbenchAiService,
] as const;

@Injectable()
export class IdeWorkbenchController {
  readonly runtime = new WorkbenchRuntimeState();
  readonly lazyServices = inject(LazyWorkbenchServices);
  readonly computed = inject(WorkbenchComputedService);
  readonly project = inject(WorkbenchProjectService);
  readonly recentProjects = inject(WorkbenchRecentProjectsService);
  readonly projFiles = inject(WorkbenchProjectFilesService);
  readonly tabs = inject(WorkbenchEditorTabsService);
  readonly actions = inject(WorkbenchEditorActionsService);
  readonly nav = inject(WorkbenchNavigationService);
  readonly bookmarks = inject(WorkbenchBookmarksService);
  readonly git = inject(WorkbenchGitService);
  readonly gitActions = inject(WorkbenchGitContextActionsService);
  readonly cloneService = inject(WorkbenchCloneService);
  readonly clipboardCompare = inject(WorkbenchClipboardCompareService);
  readonly themeStudio = inject(WorkbenchThemeStudioService);
  readonly run = inject(WorkbenchRunDebugService);
  readonly tools = inject(WorkbenchToolsService);
  readonly ai = inject(WorkbenchAiService);

  readonly themeService = inject(ThemeService);
  readonly i18n = inject(I18nService);
  readonly trustPrompt = inject(WorkspaceTrustPromptService);
  readonly iconThemeService = inject(IconThemeService);
  readonly layoutService = inject(LayoutService);
  readonly actionCatalog = inject(ActionCatalogService);
  readonly keyboardDispatcher = inject(KeyboardDispatcherService);
  readonly settingsStore = inject(SettingsStoreService);
  readonly httpClientService = this.lazyServices.httpClientService;
  readonly searchService = inject(SearchReplaceService);
  readonly lspService = inject(LspService);
  readonly explorerService = inject(ProjectExplorerService);
  readonly packagesService = inject(WorkspacePackagesService);
  readonly debugService = this.lazyServices.debugService;
  readonly testRunnerService = this.lazyServices.testRunnerService;
  readonly productivityService = this.lazyServices.productivityService;
  readonly servicesStore = this.lazyServices.servicesStore;
  readonly securityService = this.lazyServices.securityService;
  readonly codeAnalysisService = this.lazyServices.codeAnalysisService;
  readonly aiAgentService = this.lazyServices.aiAgentService;
  readonly agentSessionsService = this.lazyServices.agentSessionsService;
  readonly aiAssistantService = this.lazyServices.aiAssistantService;
  readonly webStudioService = this.lazyServices.webStudioService;
  readonly profilerService = this.lazyServices.profilerService;
  readonly marketplaceService = this.lazyServices.marketplaceService;
  readonly extensionHostService = this.lazyServices.extensionHostService;
  readonly remoteService = this.lazyServices.remoteService;
  readonly backendConnection = inject(BackendConnectionService);
  readonly remoteFolderPickerOpen = signal<boolean>(false);
  readonly remoteReconnectDialogOpen = signal<boolean>(false);
  readonly onboardingOpen = signal<boolean>(false);
  readonly welcomeShowAllRecent = signal<boolean>(false);
  readonly activeSyncConflict = signal<SyncConflictPayloadDto | null>(null);
  readonly remoteStatusBarLabel = computed<string>(() => this.backendConnection.statusLabel());
  readonly architectureService = this.lazyServices.architectureService;
  readonly collabService = this.lazyServices.collabService;
  readonly commandHistory = inject(CommandHistoryService);
  readonly gitBackend = inject(GIT_BACKEND_API);
  readonly workspaceBackend = inject(WORKSPACE_BACKEND_API, { optional: true });
  readonly contextMenu = inject(ContextMenuService);
  readonly toastService = inject(ToastService);
  readonly backend = inject(IdeBackendApi);
  readonly destroyRef = inject(DestroyRef);
  readonly envInjector = inject(EnvironmentInjector);
  readonly editorRef = signal<SuperEditorComponent | null>(null);
  readonly shellRef = signal<ShellConsoleHandle | null>(null);
  readonly gitBrowserRef = signal<GitBrowserHandle | null>(null);
  readonly commitSidebarRef = signal<GitCommitSidebarHandle | null>(null);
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
  readonly updateDialogOpen = signal<boolean>(false);
  readonly updateDirtyBufferSummaries = computed(() =>
    this.computed.dirtyBuffers().map((b) => ({ id: b.id, label: b.path || b.title })),
  );
  readonly saveAllEditorBuffers = async (): Promise<void> => {
    await this.editorRef()?.saveAllBuffers();
  };
  /** Git panel hook: saves unsaved editor files with a path before Git reads or commits. */
  readonly saveEditorFilesForGit = async (): Promise<number> =>
    (await this.editorRef()?.saveAllBuffers({ withPathOnly: true })) ?? 0;
  /** Shared working-copy host (033) for Git Browser & sync dialogs. */
  readonly gitWorkingCopy = new WorkbenchGitWorkingCopy(this, this.i18n);
  readonly commandPaletteOpen = signal<boolean>(false);
  readonly commandPaletteInitialScope = signal<'all' | PaletteItemKind>('all');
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
  readonly folderModalOpen = signal<boolean>(false);
  readonly folderModalAttach = signal<boolean>(false);
  readonly folderPathDraft = signal<string>('');
  readonly externalFileConflict = signal<{
    readonly bufferId: string;
    readonly title: string;
    readonly path: string;
    readonly diskContent: string;
  } | null>(null);
  readonly externalFileSource = inject(EXTERNAL_FILE_CHANGE_SOURCE, { optional: true });
  readonly activeEditorBuffer = signal<BufferSummary | null>(null);
  readonly activeEditorFrame = signal<ViewportFrame | null>(null);
  readonly activeImageMetrics = signal<EditorImageMetrics | null>(null);
  readonly activeBufferText = signal<string>(
    this.backend.isDesktop ? '' : INITIAL_FILES[0].lines.map((l) => l.text).join('\n'),
  );
  readonly activeEditorGitHunks = signal<readonly EditorGitHunk[]>([]);
  readonly activeEditorBlameAnnotations = signal<readonly EditorBlameAnnotation[]>([]);
  readonly gitBranchLabel = signal<string>(this.backend.isDesktop ? '' : 'main');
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
  readonly compareMergedContent = signal<string>('');
  readonly hasCustomCompare = signal<boolean>(false);
  readonly activeProject = this.explorerService.activeProject;
  readonly npmScripts = DEFAULT_SCRIPTS;
  readonly paletteWorkspaceFiles = signal<readonly WorkspaceFileEntry[]>([]);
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
  readonly activeEditorWorkspacePanel = signal<EditorWorkspacePanelKind | null>(null);
  readonly unsavedCloseModalOpen = signal<boolean>(false);
  readonly unsavedCancelBtn = signal<ElementRef<HTMLButtonElement> | null>(null);
  readonly lspStatusPopoverOpen = signal(false);
  readonly mcpStatusPopoverOpen = signal(false);
  readonly inlineCompletionPopoverOpen = signal(false);
  readonly branchPopupOpen = signal(false);
  readonly branchPopupTrigger = signal<HTMLElement | null>(null);

  toggleBranchPopup(triggerEl: HTMLElement | null): void {
    const next = !this.branchPopupOpen();
    this.branchPopupTrigger.set(next ? triggerEl : null);
    this.branchPopupOpen.set(next);
  }
  readonly inlineEditMentionOptions = signal<readonly InlineEditMentionOption[]>([]);
  readonly dismissedLspOfferIds = signal<ReadonlySet<string>>(new Set());
  readonly terminalAiGenerator: TerminalAiCommandGenerator = (goal, shellId, cwd) =>
    this.backend.suggestTerminalCommand(
      goal,
      shellId,
      cwd,
      this.aiAssistantService.resolvedActiveProviderId(),
      this.aiAssistantService.resolvedActiveModel(),
    );
  readonly activeFocusRegionIndex = signal<number>(0);

  readonly activeBufferIsImage = this.computed.activeBufferIsImage;
  readonly effectiveCompareMode = this.computed.effectiveCompareMode;
  readonly activeProjectName = this.computed.activeProjectName;
  readonly activeProjectMonogram = this.computed.activeProjectMonogram;
  readonly activeProjectRoot = this.computed.activeProjectRoot;
  readonly availableScripts = this.computed.availableScripts;
  readonly activeFile = this.computed.activeFile;
  readonly activeFileDisplayPath = this.computed.activeFileDisplayPath;
  readonly activeFileDisplayName = this.computed.activeFileDisplayName;
  readonly activeFileDisplayLanguage = this.computed.activeFileDisplayLanguage;
  readonly statusImageDimensionsLabel = this.computed.statusImageDimensionsLabel;
  readonly statusImageSizeLabel = this.computed.statusImageSizeLabel;
  readonly statusImageZoomLabel = this.computed.statusImageZoomLabel;
  readonly statusCaretLabel = this.computed.statusCaretLabel;
  readonly isScreenReaderModeActive = this.computed.isScreenReaderModeActive;
  readonly statusVimLabel = this.computed.statusVimLabel;
  readonly statusLineEndingLabel = this.computed.statusLineEndingLabel;
  readonly statusEncodingLabel = this.computed.statusEncodingLabel;
  readonly statusIndentLabel = this.computed.statusIndentLabel;
  readonly breadcrumbSegments = this.computed.breadcrumbSegments;
  readonly paletteExtraItems = this.computed.paletteExtraItems;
  readonly aiAgents = this.computed.aiAgents;
  readonly pinnedLeftToolItems = this.computed.pinnedLeftToolItems;
  readonly leftStripeSeparatorBefore = this.computed.leftStripeSeparatorBefore;
  readonly overflowLeftToolItems = this.computed.overflowLeftToolItems;
  readonly isOverflowLeftToolActive = this.computed.isOverflowLeftToolActive;
  readonly activeOverflowBottomTool = this.computed.activeOverflowBottomTool;
  readonly canOpenActiveBottomInEditorTab = this.computed.canOpenActiveBottomInEditorTab;
  readonly activeEditorWorkspacePanelMeta = this.computed.activeEditorWorkspacePanelMeta;
  readonly isMacPlatform = this.computed.isMacPlatform;
  readonly showInAppMenuBar = this.computed.showInAppMenuBar;
  readonly openEditorBufferCount = this.computed.openEditorBufferCount;
  readonly openTabPaths = this.computed.openTabPaths;
  readonly showWelcomeScreen = this.computed.showWelcomeScreen;
  readonly totalRecentProjectsCount = this.computed.totalRecentProjectsCount;
  readonly recentWelcomeProjects = this.computed.recentWelcomeProjects;
  readonly activeOutlineSymbols = this.computed.activeOutlineSymbols;
  readonly activeEditorBookmarks = this.computed.activeEditorBookmarks;
  readonly activeEditorBreakpoints = this.computed.activeEditorBreakpoints;
  readonly activeEditorInlineDebugValues = this.computed.activeEditorInlineDebugValues;
  readonly activeEditorDebugLine = this.computed.activeEditorDebugLine;
  readonly activeEditorCoverageLines = this.computed.activeEditorCoverageLines;
  readonly activeEditorTestMarkers = this.computed.activeEditorTestMarkers;
  readonly activeEditorInlineDiagnostics = this.computed.activeEditorInlineDiagnostics;
  readonly followingUserName = this.computed.followingUserName;
  readonly availableCollabTerminals = this.computed.availableCollabTerminals;
  readonly availableCollabAgentSessions = this.computed.availableCollabAgentSessions;
  readonly activeTerminalSharedMode = this.computed.activeTerminalSharedMode;
  readonly activeBottomToolLabel = this.computed.activeBottomToolLabel;
  readonly switcherOpenTabs = this.computed.switcherOpenTabs;
  readonly activeSwitcherTabId = this.computed.activeSwitcherTabId;
  readonly pendingUnsavedActionKind = this.computed.pendingUnsavedActionKind;
  readonly nextEditActive = this.computed.nextEditActive;
  readonly inlineCompletionStatusBarState = this.computed.inlineCompletionStatusBarState;
  readonly inlineCompletionStatusBarLabel = this.computed.inlineCompletionStatusBarLabel;
  readonly inlineCompletionStatusBarTooltip = this.computed.inlineCompletionStatusBarTooltip;
  readonly showCloudCompletionOnboarding = this.computed.showCloudCompletionOnboarding;
  readonly mcpStatusBarLabel = this.computed.mcpStatusBarLabel;
  readonly mcpStatusBarTooltip = this.computed.mcpStatusBarTooltip;
  readonly dirtyBuffers = this.computed.dirtyBuffers;
  readonly hasDirtyBuffers = this.computed.hasDirtyBuffers;
  readonly todoPreviewReader = this.computed.todoPreviewReader;
  readonly lspInstallOfferForActiveFile = this.computed.lspInstallOfferForActiveFile;
  readonly terminalErrorFixExplainer = this.computed.terminalErrorFixExplainer;
  readonly mergeAiSuggester = this.computed.mergeAiSuggester;
  readonly submitCreateGist = this.computed.submitCreateGist;
  readonly defaultGeneratorTargetDir = this.computed.defaultGeneratorTargetDir;
  readonly activeEditorSelectionOrLine = this.computed.activeEditorSelectionOrLine;
  readonly activeEditorFirstDiagnosticText = this.computed.activeEditorFirstDiagnosticText;
  get exportFileSaver() {
    return this.computed.exportFileSaver;
  }
  set exportFileSaver(v) {
    this.computed.exportFileSaver = v;
  }

  constructor() {
    this.computed.attach(this);
    this.project.attach(this);
    this.recentProjects.attach(this);
    this.projFiles.attach(this);
    this.tabs.attach(this);
    this.actions.attach(this);
    this.nav.attach(this);
    this.bookmarks.attach(this);
    this.git.attach(this);
    this.gitActions.attach(this);
    this.cloneService.attach(this);
    this.clipboardCompare.attach(this);
    this.run.attach(this);
    this.tools.attach(this);
    this.ai.attach(this);
    registerWorkbenchEffects(this);
  }

  registerAllDomainActions(): void {
    this.project.registerActions(this.actionCatalog);
    this.tabs.registerActions(this.actionCatalog);
    this.nav.registerActions(this.actionCatalog);
    this.bookmarks.registerActions(this.actionCatalog);
    this.git.registerActions(this.actionCatalog);
    this.gitActions.registerActions(this.actionCatalog);
    this.cloneService.registerActions(this.actionCatalog);
    this.clipboardCompare.registerActions(this.actionCatalog);
    this.themeStudio.registerActions(this.actionCatalog);
    this.run.registerActions(this.actionCatalog);
    this.tools.registerActions(this.actionCatalog);
    this.ai.registerActions(this.actionCatalog);
  }

  readonly init = bind(this.project, 'init');
  readonly onGitBrowserStatusChanged = bind(this.git, 'onGitBrowserStatusChanged');
  readonly onQuickNavNavigate = bind(this.nav, 'onQuickNavNavigate');
  readonly onRenameFileInput = bind(this.projFiles, 'onRenameFileInput');
  readonly submitRenameFileModal = bind(this.projFiles, 'submitRenameFileModal');
  readonly onWorkbenchDragOver = bind(this.projFiles, 'onWorkbenchDragOver');
  readonly onWorkbenchDragLeave = bind(this.projFiles, 'onWorkbenchDragLeave');
  readonly onWorkbenchDrop = bind(this.projFiles, 'onWorkbenchDrop');
  readonly openProjectFolder = bind(this.project, 'openProjectFolder');
  readonly submitFolderModal = bind(this.project, 'submitFolderModal');
  readonly onFolderPathInput = bind(this.project, 'onFolderPathInput');
  readonly loadProjectAtPath = bind(this.project, 'loadProjectAtPath');
  readonly removeRecentProject = bind(this.recentProjects, 'removeRecentProject');
  readonly clearRecentProjects = bind(this.recentProjects, 'clearRecentProjects');
  readonly pruneMissingRecentProjects = bind(this.recentProjects, 'pruneMissingRecentProjects');
  readonly onWelcomeRecentKeydown = bind(this.recentProjects, 'onWelcomeRecentKeydown');
  readonly openRecentProjectContextMenu = bind(this.recentProjects, 'openRecentProjectContextMenu');
  readonly toggleWelcomeShowAllRecent = bind(this.recentProjects, 'toggleWelcomeShowAllRecent');
  readonly openProjectMenu = bind(this.project, 'openProjectMenu');
  readonly openFileInEditor = bind(this.tabs, 'openFileInEditor');
  readonly switchToOpenProject = bind(this.project, 'switchToOpenProject');
  readonly closeActiveProject = bind(this.project, 'closeActiveProject');
  readonly closeOtherProjects = bind(this.project, 'closeOtherProjects');
  readonly closeAllProjects = bind(this.project, 'closeAllProjects');
  readonly onEditorBufferSaved = bind(this.tabs, 'onEditorBufferSaved');
  readonly onWorkbenchWindowFocus = bind(this.projFiles, 'onWorkbenchWindowFocus');
  readonly onDocumentVisibilityChange = bind(this.projFiles, 'onDocumentVisibilityChange');
  readonly syncOpenFilesWithDisk = bind(this.projFiles, 'syncOpenFilesWithDisk');
  readonly resolveExternalFileConflict = bind(this.projFiles, 'resolveExternalFileConflict');
  readonly onEditorBreakpointToggled = bind(this.tabs, 'onEditorBreakpointToggled');
  readonly openCustomDiff = bind(this.git, 'openCustomDiff');
  readonly onDebugOpenLocation = bind(this.run, 'onDebugOpenLocation');
  readonly onTestOpenLocation = bind(this.run, 'onTestOpenLocation');
  readonly onTestOpenDiff = bind(this.run, 'onTestOpenDiff');
  readonly onDebugTestNode = bind(this.run, 'onDebugTestNode');
  readonly onHttpCompareResponses = bind(this.tools, 'onHttpCompareResponses');
  readonly onPowerToolsNavigate = bind(this.tools, 'onPowerToolsNavigate');
  readonly onTimelineDiffRequested = bind(this.actions, 'onTimelineDiffRequested');
  readonly onScratchOpened = bind(this.actions, 'onScratchOpened');
  readonly onSwitcherToolSelected = bind(this.nav, 'onSwitcherToolSelected');
  readonly onSwitcherTabSelected = bind(this.nav, 'onSwitcherTabSelected');
  readonly onSwitcherTabClosed = bind(this.nav, 'onSwitcherTabClosed');
  readonly onRecentLocationSelected = bind(this.nav, 'onRecentLocationSelected');
  readonly openNotificationsCenter = bind(this.run, 'openNotificationsCenter');
  readonly onServicePortOpenRequested = bind(this.run, 'onServicePortOpenRequested');
  readonly onServiceNotificationAction = bind(this.run, 'onServiceNotificationAction');
  readonly openExternalUrl = bind(this.run, 'openExternalUrl');
  readonly startDebugSelected = bind(this.run, 'startDebugSelected');
  readonly onWorkbenchKeydown = bind(this.nav, 'onWorkbenchKeydown');
  readonly openCommandPalette = bind(this.nav, 'openCommandPalette');
  readonly closeCommandPalette = bind(this.nav, 'closeCommandPalette');
  readonly onCommandPaletteQueryChange = bind(this.nav, 'onCommandPaletteQueryChange');
  readonly refreshPaletteWorkspaceFiles = bind(this.nav, 'refreshPaletteWorkspaceFiles');
  readonly onSymbolSelected = bind(this.nav, 'onSymbolSelected');
  readonly onSearchHitOpened = bind(this.nav, 'onSearchHitOpened');
  readonly onFindInFilesPinToggled = bind(this.nav, 'onFindInFilesPinToggled');
  readonly onBookmarkSelected = bind(this.nav, 'onBookmarkSelected');
  readonly onDockerExecShell = bind(this.tools, 'onDockerExecShell');
  readonly onDockerComposeFileOpen = bind(this.tools, 'onDockerComposeFileOpen');
  readonly onPackageScriptRun = bind(this.run, 'onPackageScriptRun');
  readonly onPackageInstallRequested = bind(this.run, 'onPackageInstallRequested');
  readonly onRunConfigRequested = bind(this.run, 'onRunConfigRequested');
  readonly onNpmManifestOpen = bind(this.run, 'onNpmManifestOpen');
  readonly onDiagnosticSelected = bind(this.actions, 'onDiagnosticSelected');
  readonly onFilesGenerated = bind(this.actions, 'onFilesGenerated');
  readonly onAiLaunchCli = bind(this.ai, 'onAiLaunchCli');
  readonly onAiApplyDiff = bind(this.ai, 'onAiApplyDiff');
  readonly onAiInsertCodeAtCaret = bind(this.ai, 'onAiInsertCodeAtCaret');
  readonly onInlineAiAccepted = bind(this.ai, 'onInlineAiAccepted');
  readonly onExplorerFileOpened = bind(this.tabs, 'onExplorerFileOpened');
  readonly onExplorerAction = bind(this.actions, 'onExplorerAction');
  readonly openFileInRightSplit = bind(this.actions, 'openFileInRightSplit');
  readonly showNpmScriptsInLeftSplit = bind(this.run, 'showNpmScriptsInLeftSplit');
  readonly onActiveImageMetricsChange = bind(this.tabs, 'onActiveImageMetricsChange');
  readonly onActiveEditorBufferChange = bind(this.tabs, 'onActiveEditorBufferChange');
  readonly onActiveEditorFrameChange = bind(this.tabs, 'onActiveEditorFrameChange');
  readonly onEditorDocumentLinkActivated = bind(this.tabs, 'onEditorDocumentLinkActivated');
  readonly dismissLspInstallOffer = bind(this.tools, 'dismissLspInstallOffer');
  readonly openLspPopoverForInstall = bind(this.tools, 'openLspPopoverForInstall');
  readonly enableSuggestedLanguagePack = bind(this.tools, 'enableSuggestedLanguagePack');
  readonly openLanguagePackSettings = bind(this.tools, 'openLanguagePackSettings');
  readonly onLspStatusPillClick = bind(this.tools, 'onLspStatusPillClick');
  readonly onMcpStatusPillClick = bind(this.ai, 'onMcpStatusPillClick');
  readonly onLspPopoverShowLogs = bind(this.tools, 'onLspPopoverShowLogs');
  readonly onLspPopoverTrustFolder = bind(this.tools, 'onLspPopoverTrustFolder');
  readonly onLspPopoverOpenSettings = bind(this.tools, 'onLspPopoverOpenSettings');
  readonly onEditorWorkspaceEdit = bind(this.tabs, 'onEditorWorkspaceEdit');
  readonly onInlineCompletionPillClick = bind(this.ai, 'onInlineCompletionPillClick');
  readonly setInlineCompletionModeFromStatusBar = bind(
    this.ai,
    'setInlineCompletionModeFromStatusBar',
  );
  readonly acceptCloudCompletionOptIn = bind(this.ai, 'acceptCloudCompletionOptIn');
  readonly dismissCloudCompletionOnboarding = bind(this.ai, 'dismissCloudCompletionOnboarding');
  readonly onInlineEditStopRequested = bind(this.ai, 'onInlineEditStopRequested');
  readonly onInlineEditStreamRequested = bind(this.ai, 'onInlineEditStreamRequested');
  readonly onInlineEditMentionQueryChanged = bind(this.ai, 'onInlineEditMentionQueryChanged');
  readonly onInlineEditMentionRequested = bind(this.ai, 'onInlineEditMentionRequested');
  readonly onNextEditCrossFileJump = bind(this.ai, 'onNextEditCrossFileJump');
  readonly onEditorAiCodeAction = bind(this.ai, 'onEditorAiCodeAction');
  readonly onTerminalFileLink = bind(this.run, 'onTerminalFileLink');
  readonly selectFile = bind(this.tabs, 'selectFile');
  readonly openLeftToolMoreMenu = bind(this.nav, 'openLeftToolMoreMenu');
  readonly onLeftStripeContextMenu = bind(this.nav, 'onLeftStripeContextMenu');
  readonly openBottomOverflowMenu = bind(this.nav, 'openBottomOverflowMenu');
  readonly openPanelInEditorTab = bind(this.nav, 'openPanelInEditorTab');
  readonly openActiveBottomInEditorTab = bind(this.nav, 'openActiveBottomInEditorTab');
  readonly closeEditorWorkspacePanel = bind(this.nav, 'closeEditorWorkspacePanel');
  readonly dockEditorWorkspacePanelBack = bind(this.nav, 'dockEditorWorkspacePanelBack');
  readonly openWelcomeNewScratch = bind(this.tabs, 'openWelcomeNewScratch');
  readonly cycleEditorLineEnding = bind(this.tabs, 'cycleEditorLineEnding');
  readonly toggleEditorEncoding = bind(this.tabs, 'toggleEditorEncoding');
  readonly toggleEditorIndentStyle = bind(this.tabs, 'toggleEditorIndentStyle');
  readonly toggleScreenReaderMode = bind(this.tabs, 'toggleScreenReaderMode');
  readonly toggleTabFocusMode = bind(this.tabs, 'toggleTabFocusMode');
  readonly toggleVimMode = bind(this.tabs, 'toggleVimMode');
  readonly onVimStatusChange = bind(this.tabs, 'onVimStatusChange');
  readonly onVimCloseRequested = bind(this.tabs, 'onVimCloseRequested');
  readonly openEditorFileTypePicker = bind(this.tabs, 'openEditorFileTypePicker');
  readonly selectLeftTool = bind(this.nav, 'selectLeftTool');
  readonly toggleLeftDock = bind(this.nav, 'toggleLeftDock');
  readonly selectRightTool = bind(this.nav, 'selectRightTool');
  readonly toggleRightDock = bind(this.nav, 'toggleRightDock');
  readonly selectBottomTool = bind(this.nav, 'selectBottomTool');
  readonly activateBottomTool = bind(this.nav, 'activateBottomTool');
  readonly toggleBottomPanel = bind(this.nav, 'toggleBottomPanel');
  readonly hideBottomPanel = bind(this.nav, 'hideBottomPanel');
  readonly ensureRightTool = bind(this.nav, 'ensureRightTool');
  readonly openSecuritySection = bind(this.tools, 'openSecuritySection');
  readonly openAnalysisSection = bind(this.tools, 'openAnalysisSection');
  readonly onLocalHistoryReverted = bind(this.actions, 'onLocalHistoryReverted');
  readonly onLocalHistoryDialogLabelCreated = bind(
    this.actions,
    'onLocalHistoryDialogLabelCreated',
  );
  readonly onCopyPathCopied = bind(this.actions, 'onCopyPathCopied');
  readonly onGistCreated = bind(this.git, 'onGistCreated');
  readonly onSaveAsPathInput = bind(this.actions, 'onSaveAsPathInput');
  readonly submitSaveAsModal = bind(this.actions, 'submitSaveAsModal');
  readonly refreshActiveEditorVcsOverlays = bind(this.git, 'refreshActiveEditorVcsOverlays');
  readonly onEditorMinimapChange = bind(this.tabs, 'onEditorMinimapChange');
  readonly onEditorMarkdownViewModeChange = bind(this.tabs, 'onEditorMarkdownViewModeChange');
  readonly onEditorWordWrapChange = bind(this.tabs, 'onEditorWordWrapChange');
  readonly onShowInlineBlameChange = bind(this.git, 'onShowInlineBlameChange');
  readonly onStageEditorGitHunk = bind(this.git, 'onStageEditorGitHunk');
  readonly onRevertEditorGitHunk = bind(this.git, 'onRevertEditorGitHunk');
  readonly onGitResolveConflict = bind(this.git, 'onGitResolveConflict');
  readonly onFileCompareSave = bind(this.git, 'onFileCompareSave');
  readonly onFileCompareMergedOutput = bind(this.git, 'onFileCompareMergedOutput');
  readonly onFileComparePairOpened = bind(this.git, 'onFileComparePairOpened');
  readonly onLocalHistoryLabelCreated = bind(this.actions, 'onLocalHistoryLabelCreated');
  readonly requestAddToIgnoreFile = bind(this.projFiles, 'requestAddToIgnoreFile');
  readonly cancelCreateIgnoreFile = bind(this.projFiles, 'cancelCreateIgnoreFile');
  readonly confirmCreateIgnoreFile = bind(this.projFiles, 'confirmCreateIgnoreFile');
  readonly onEditorTabAction = bind(this.actions, 'onEditorTabAction');
  readonly onResumeFollow = bind(this.tools, 'onResumeFollow');
  readonly onEditorFollowPausedChange = bind(this.tools, 'onEditorFollowPausedChange');
  readonly onExtensionToggled = bind(this.tools, 'onExtensionToggled');
  readonly onExtensionMigrationApplied = bind(this.tools, 'onExtensionMigrationApplied');
  readonly onShellExplainError = bind(this.ai, 'onShellExplainError');
  readonly onSecurityOpenLocation = bind(this.tools, 'onSecurityOpenLocation');
  readonly onSecurityCompareRecovery = bind(this.tools, 'onSecurityCompareRecovery');
  readonly onSecurityRunBuildTarget = bind(this.tools, 'onSecurityRunBuildTarget');
  readonly onPowerToolsMacroPlayback = bind(this.tools, 'onPowerToolsMacroPlayback');
  readonly onDiagnosticsExported = bind(this.tools, 'onDiagnosticsExported');
  readonly onAnalysisExportMetrics = bind(this.tools, 'onAnalysisExportMetrics');
  readonly onAnalysisInvalidateCaches = bind(this.tools, 'onAnalysisInvalidateCaches');
  readonly onAnalysisOpenLocation = bind(this.tools, 'onAnalysisOpenLocation');
  readonly onAnalysisCompareClones = bind(this.tools, 'onAnalysisCompareClones');
  readonly onAnalysisSafeDelete = bind(this.tools, 'onAnalysisSafeDelete');
  readonly onAiAgentOpenLocation = bind(this.ai, 'onAiAgentOpenLocation');
  readonly onAiAgentFilesModified = bind(this.ai, 'onAiAgentFilesModified');
  readonly onAiAgentDiffReview = bind(this.ai, 'onAiAgentDiffReview');
  readonly onNewAgentTaskFromEditorSelection = bind(this.ai, 'onNewAgentTaskFromEditorSelection');
  readonly onFixProblemWithAgent = bind(this.ai, 'onFixProblemWithAgent');
  readonly onFixFailedTestWithAgent = bind(this.ai, 'onFixFailedTestWithAgent');
  readonly onFixReviewFindingWithAgent = bind(this.ai, 'onFixReviewFindingWithAgent');
  readonly onFixPrCommentWithAgent = bind(this.ai, 'onFixPrCommentWithAgent');
  readonly onDelegateTodoToAgent = bind(this.ai, 'onDelegateTodoToAgent');
  readonly onOpenManagedSessionInAgentPanel = bind(this.ai, 'onOpenManagedSessionInAgentPanel');
  readonly onAgentSessionConflictResolve = bind(this.ai, 'onAgentSessionConflictResolve');
  readonly onAgentSessionGitChanged = bind(this.ai, 'onAgentSessionGitChanged');
  readonly onWebStudioOpenLocation = bind(this.run, 'onWebStudioOpenLocation');
  readonly onWebStudioOpenHttpRequest = bind(this.run, 'onWebStudioOpenHttpRequest');
  readonly onProfilerOpenLocation = bind(this.run, 'onProfilerOpenLocation');
  readonly onProfilerAttachProcess = bind(this.run, 'onProfilerAttachProcess');
  readonly onMarketplaceInstalled = bind(this.tools, 'onMarketplaceInstalled');
  readonly onMarketplaceSampleCommand = bind(this.tools, 'onMarketplaceSampleCommand');
  readonly onRemoteSshTerminal = bind(this.tools, 'onRemoteSshTerminal');
  readonly onRemotePodShell = bind(this.tools, 'onRemotePodShell');
  readonly onRemoteYamlDiff = bind(this.tools, 'onRemoteYamlDiff');
  readonly onRemoteFileCompare = bind(this.tools, 'onRemoteFileCompare');
  readonly openRemoteFolderPicker = bind(this.tools, 'openRemoteFolderPicker');
  readonly onRemoteStatusPillClick = bind(this.tools, 'onRemoteStatusPillClick');
  readonly onArchOpenLocation = bind(this.tools, 'onArchOpenLocation');
  readonly onArchRunAffectedTests = bind(this.tools, 'onArchRunAffectedTests');
  readonly onCollabOpenLocation = bind(this.tools, 'onCollabOpenLocation');
  readonly onCollabOpenSharedBuffer = bind(this.tools, 'onCollabOpenSharedBuffer');
  readonly onCollabFollowChanged = bind(this.tools, 'onCollabFollowChanged');
  readonly onCollabRefreshAgentSessions = bind(this.tools, 'onCollabRefreshAgentSessions');
  readonly startDockResize = bind(this.nav, 'startDockResize');
  readonly onDockSashKeydown = bind(this.nav, 'onDockSashKeydown');
  readonly onBreadcrumbSelect = bind(this.tabs, 'onBreadcrumbSelect');
  readonly loadBreadcrumbEntries = bind(this.tabs, 'loadBreadcrumbEntries');
  readonly onBreadcrumbEntryActivated = bind(this.tabs, 'onBreadcrumbEntryActivated');
  readonly onRunConfigChange = bind(this.run, 'onRunConfigChange');
  readonly runScriptFromEditor = bind(this.run, 'runScriptFromEditor');
  readonly debugScriptFromEditor = bind(this.run, 'debugScriptFromEditor');
  readonly runTestFromEditor = bind(this.run, 'runTestFromEditor');
  readonly debugTestFromEditor = bind(this.run, 'debugTestFromEditor');
  readonly runScript = bind(this.run, 'runScript');
  readonly onIdeThemeChange = bind(this.nav, 'onIdeThemeChange');
  readonly cycleWorkbenchFocus = bind(this.nav, 'cycleWorkbenchFocus');
  readonly openSettings = bind(this.nav, 'openSettings');
  readonly onSettingsApplied = bind(this.nav, 'onSettingsApplied');
  readonly closeSettings = bind(this.nav, 'closeSettings');
  readonly cancelCloseWindow = bind(this.projFiles, 'cancelCloseWindow');
  readonly saveAllAndCloseWindow = bind(this.projFiles, 'saveAllAndCloseWindow');
  readonly discardChangesAndCloseWindow = bind(this.projFiles, 'discardChangesAndCloseWindow');

  openOnboarding(): void {
    this.settingsOpen.set(false);
    this.onboardingOpen.set(true);
  }

  openSettingsSync(): void {
    this.openSettings('settings-sync');
  }

  onOnboardingCompleted(ev: { locale: string; keymapProfile: KeymapProfileId }): void {
    this.themeService.setOnboardingCompleted(true);
    this.keyboardDispatcher.setProfile(ev.keymapProfile);
    this.onboardingOpen.set(false);
    void this.onExternalProfileApplied();
  }

  async onExternalProfileApplied(): Promise<void> {
    const m = await import('./services/workbench-sync-onboarding.helper');
    await m.reloadLiveWorkbenchProfile(this);
  }

  openSyncConflictInDiff(conflict: SyncConflictPayloadDto): void {
    this.settingsOpen.set(false);
    this.activeSyncConflict.set(conflict);
    this.compareMergeTargetPath.set('');
    this.compareMergedContent.set('');
    this.compareBaseContent.set(conflict.baseJson ?? '');
    this.compareMergeLeftContent.set(conflict.localJson);
    this.compareMergeRightContent.set(conflict.remoteJson);
    this.git.openCustomDiff({
      leftLabel: 'Local Profile (settings-sync)',
      rightLabel: conflict.remoteLabel || 'Remote Profile (settings-sync)',
      leftContent: conflict.localJson,
      rightContent: conflict.remoteJson,
      mode: conflict.baseJson ? 'merge' : 'sideBySide',
    });
  }

  async resolveSyncConflictFromDiff(resolution: SyncConflictResolutionDto): Promise<void> {
    const m = await import('./services/workbench-sync-onboarding.helper');
    await m.runResolveSyncConflictFromDiff(this, resolution);
  }

  async onSyncPickFolder(onPicked: (path: string) => void): Promise<void> {
    const m = await import('./services/workbench-sync-onboarding.helper');
    await m.runSyncPickFolder(this, onPicked);
  }

  async onSyncExportFile(deviceLabel: string | null): Promise<void> {
    const m = await import('./services/workbench-sync-onboarding.helper');
    await m.runSyncExportFile(this, deviceLabel);
  }

  async onSyncImportFile(): Promise<void> {
    const m = await import('./services/workbench-sync-onboarding.helper');
    await m.runSyncImportFile(this);
  }

  readonly hasAnyModalOpen = computed(
    () =>
      this.inlineAiOpen() ||
      this.trustPrompt.pendingRoot() !== null ||
      this.lspService.pendingApplyEdit() !== null ||
      this.aiAssistantService.pendingIdeMcpApproval() !== null ||
      this.aiAssistantService.pendingMcpElicitation() !== null ||
      this.unsavedCloseModalOpen() ||
      this.externalFileConflict() !== null ||
      this.folderModalOpen() ||
      this.saveAsModalOpen() ||
      this.renameFileModalOpen() ||
      this.pendingCreateIgnoreFile() !== null ||
      this.cloneService.confirmCloseOnboardingOpen() ||
      this.settingsOpen() ||
      this.onboardingOpen() ||
      this.updateDialogOpen() ||
      this.remoteFolderPickerOpen() ||
      this.remoteReconnectDialogOpen() ||
      this.extensionHostService.pendingInstallApproval() !== null ||
      this.generatorOpen() ||
      this.commandPaletteOpen() ||
      this.quickNavOpen() ||
      this.bookmarks.mnemonicPickerOpen() ||
      this.bookmarks.bookmarksOverviewOpen() ||
      this.switcherOpen() ||
      this.recentLocationsOpen() ||
      this.copyPathDialogOpen() ||
      this.createGistDialogOpen() ||
      this.gitActions.rollbackRequest() !== null ||
      this.gitActions.compareRequest() !== null ||
      this.gitActions.syncRequest() !== null ||
      this.cloneService.request() !== null ||
      this.clipboardCompare.request() !== null ||
      this.historyLabelDialogOpen() ||
      this.localHistoryDialogOpen() ||
      this.osFileDropActive() ||
      (this.productivityService.viewModes().screencastMode &&
        this.productivityService.screencastEvents().length > 0) ||
      this.branchPopupOpen(),
  );

  onExtensionStatusBarClick(item: ExtensionStatusBarItemDto): void {
    if (item.commandId) {
      void this.extensionHostService.executeCommand(item.commandId);
    }
  }
}
