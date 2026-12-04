import {
  Component,
  DestroyRef,
  OnInit,
  computed,
  effect,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { FileCompareComponent } from '@dev-commander/file-compare';
import { GIT_BACKEND_API, GitBrowserComponent } from '@dev-commander/git-browser';
import {
  AiAssistantPanelComponent,
  AiCodeApplyRequest,
  BookmarkEntry,
  BookmarksPanelComponent,
  CliAgentLaunchRequest,
  DatabaseStudioComponent,
  DebugLocationEvent,
  DebugPanelComponent,
  DebugService,
  DockerComposeOpenFileEvent,
  DockerExecShellRequest,
  DockerExplorerComponent,
  ExtensionsPanelComponent,
  FindInFilesComponent,
  FrameworkGeneratorComponent,
  GeneratedFile,
  HttpClientPanelComponent,
  HttpCompareResponsesEvent,
  InlineAiAcceptEvent,
  InlineAiPromptComponent,
  LspDiagnostic,
  LspService,
  ManifestOpenRequest,
  NpmScriptsPanelComponent,
  PowerToolsPanelComponent,
  ProblemsPanelComponent,
  ProductivityNavigationTarget,
  ProductivityService,
  ProjectExplorerActionEvent,
  ProjectExplorerComponent,
  ProjectExplorerService,
  ProjectTreeNode,
  RecentLocationEntry,
  RecentLocationsComponent,
  ScratchFileEntry,
  ScriptRunRequest,
  ServicesPanelComponent,
  ServicesPanelTab,
  SettingsDialogComponent,
  StructurePanelComponent,
  SwitcherModalComponent,
  SwitcherOpenTabItem,
  SwitcherToolWindowItem,
  TestDiffRequestEvent,
  TestExplorerComponent,
  TestLocationEvent,
  TestNode,
  TestRunnerService,
  TimelineDiffRequest,
  WorkbenchServicesStore,
  WorkspacePackagesService,
  WorkspaceSearchHit,
} from '@dev-commander/ide-workbench';
import { ShellConsoleComponent, ShellFileLinkEvent } from '@dev-commander/shell-console';
import {
  BufferSummary,
  CreateBufferOptions,
  EditorBreakpoint,
  EditorCoverageLine,
  EditorInlineDebugValue,
  StructureSymbol,
  SuperEditorComponent,
  ViewportFrame,
  detectLanguageFromPath,
  extractOutlineClient,
} from '@dev-commander/super-editor';
import {
  ActionCatalogService,
  BreadcrumbSegment,
  BreadcrumbsComponent,
  CommandPaletteComponent,
  ContextMenuComponent,
  ContextMenuItem,
  ContextMenuService,
  DcFileIconComponent,
  DcIconComponent,
  IconThemeService,
  KeyboardDispatcherService,
  LayoutService,
  MenuBarComponent,
  ModalDialogComponent,
  PaletteExtraItem,
  SplitPaneComponent,
  ThemeService,
  ToastHostComponent,
  ToastService,
  TooltipDirective,
} from '@dev-commander/ui-kit';
import { AppInfo, IdeBackendApi, ShellProfile } from './core/backend/ide-backend.api';
import { listenDesktopEvent } from './core/backend/ipc';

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

@Component({
  selector: 'dc-root',
  imports: [
    AiAssistantPanelComponent,
    BookmarksPanelComponent,
    BreadcrumbsComponent,
    CommandPaletteComponent,
    ContextMenuComponent,
    DatabaseStudioComponent,
    DcFileIconComponent,
    DcIconComponent,
    DebugPanelComponent,
    DockerExplorerComponent,
    ExtensionsPanelComponent,
    FileCompareComponent,
    FindInFilesComponent,
    FrameworkGeneratorComponent,
    GitBrowserComponent,
    HttpClientPanelComponent,
    InlineAiPromptComponent,
    MenuBarComponent,
    ModalDialogComponent,
    NpmScriptsPanelComponent,
    PowerToolsPanelComponent,
    ProblemsPanelComponent,
    ProjectExplorerComponent,
    RecentLocationsComponent,
    ServicesPanelComponent,
    SettingsDialogComponent,
    ShellConsoleComponent,
    SplitPaneComponent,
    StructurePanelComponent,
    SuperEditorComponent,
    SwitcherModalComponent,
    TestExplorerComponent,
    ToastHostComponent,
    TooltipDirective,
  ],
  templateUrl: './app.html',
  styleUrl: './app.css',
  host: {
    '(window:keydown.f6)': 'cycleWorkbenchFocus($event)',
    '(window:keydown)': 'onWorkbenchKeydown($event)',
  },
})
export class App implements OnInit {
  readonly themeService = inject(ThemeService);
  readonly iconThemeService = inject(IconThemeService);
  readonly layoutService = inject(LayoutService);
  readonly actionCatalog = inject(ActionCatalogService);
  readonly keyboardDispatcher = inject(KeyboardDispatcherService);
  readonly lspService = inject(LspService);
  readonly explorerService = inject(ProjectExplorerService);
  readonly packagesService = inject(WorkspacePackagesService);
  readonly debugService = inject(DebugService);
  readonly testRunnerService = inject(TestRunnerService);
  readonly productivityService = inject(ProductivityService);
  readonly servicesStore = inject(WorkbenchServicesStore);
  private readonly gitBackend = inject(GIT_BACKEND_API);
  private readonly contextMenu = inject(ContextMenuService);
  private readonly toastService = inject(ToastService);
  private readonly backend = inject(IdeBackendApi);
  private readonly destroyRef = inject(DestroyRef);

  private readonly editorRef = viewChild(SuperEditorComponent);
  private readonly shellRef = viewChild(ShellConsoleComponent);

  readonly appInfo = signal<AppInfo | null>(null);
  readonly shellProfiles = signal<ShellProfile[]>([]);

  readonly files = signal<readonly EditorFileTab[]>(INITIAL_FILES);
  readonly activeFileId = signal<string>('package.json');
  readonly activeRunConfig = signal<string>('tauri:dev');
  readonly lastRunMessage = signal<string>('Ready - Dev Commander Islands Workbench');
  readonly settingsOpen = signal<boolean>(false);
  readonly commandPaletteOpen = signal<boolean>(false);
  readonly generatorOpen = signal<boolean>(false);
  readonly inlineAiOpen = signal<boolean>(false);
  readonly switcherOpen = signal<boolean>(false);
  readonly recentLocationsOpen = signal<boolean>(false);
  readonly servicesInitialTab = signal<ServicesPanelTab>('tasks');

  // Browser fallback modal for opening a folder path when running without Tauri desktop dialog
  readonly folderModalOpen = signal<boolean>(false);
  readonly folderModalAttach = signal<boolean>(false);
  readonly folderPathDraft = signal<string>('');

  readonly activeEditorBuffer = signal<BufferSummary | null>(null);
  readonly activeEditorFrame = signal<ViewportFrame | null>(null);
  readonly activeBufferText = signal<string>(INITIAL_FILES[0].lines.map((l) => l.text).join('\n'));
  readonly gitBranchLabel = signal<string>('main');

  // Compare panel live override when comparing from Explorer or AI diff
  readonly compareLeftLabel = signal<string>('Original');
  readonly compareRightLabel = signal<string>('Modified');
  readonly compareLeftContent = signal<string>('');
  readonly compareRightContent = signal<string>('');
  readonly hasCustomCompare = signal<boolean>(false);

  readonly activeProject = this.explorerService.activeProject;
  readonly activeProjectName = computed(() => this.activeProject()?.name ?? 'dev-commander');
  readonly activeProjectMonogram = computed(() => this.activeProject()?.monogram ?? 'DC');
  readonly activeProjectRoot = computed(
    () => this.activeProject()?.rootPath ?? '/workspace/dev-commander',
  );

  readonly availableScripts = computed<readonly string[]>(() => {
    const rootPkg = this.packagesService.packages()[0];
    if (rootPkg && rootPkg.scripts.length > 0) {
      return rootPkg.scripts.map((s) => s.name);
    }
    return DEFAULT_SCRIPTS;
  });

  readonly npmScripts = DEFAULT_SCRIPTS;

  readonly activeFile = computed(
    () => this.files().find((f) => f.id === this.activeFileId()) ?? this.files()[0],
  );

  readonly activeFileDisplayPath = computed(
    () =>
      this.activeEditorBuffer()?.path ?? this.activeEditorBuffer()?.title ?? this.activeFile().path,
  );

  readonly activeFileDisplayName = computed(
    () => this.activeEditorBuffer()?.title ?? this.activeFile().name,
  );

  readonly activeFileDisplayLanguage = computed(() => {
    const frameLang = this.activeEditorFrame()?.language;
    if (frameLang) {
      return frameLang;
    }
    return this.activeFile().language;
  });

  readonly statusCaretLabel = computed(() => {
    const caret = this.activeEditorFrame()?.caret;
    return caret ? `Ln ${caret.line}, Col ${caret.column}` : 'Ln 1, Col 1';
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
    const indent = this.activeEditorFrame()?.indentStyle ?? { useTabs: false, size: 2 };
    return indent.useTabs ? `Tabs: ${indent.size}` : `${indent.size} spaces`;
  });

  readonly breadcrumbSegments = computed<readonly BreadcrumbSegment[]>(() =>
    this.activeFileDisplayPath()
      .replace(/\\/g, '/')
      .split('/')
      .filter(Boolean)
      .map((label, idx) => ({ id: `${idx}-${label}`, label })),
  );

  readonly paletteExtraItems = computed<readonly PaletteExtraItem[]>(() => [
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
    ...this.files().map((file) => ({
      id: file.id,
      title: file.name,
      detail: file.path,
      kind: 'file' as const,
      run: () => this.selectFile(file.id),
    })),
    {
      id: 'appearance',
      title: 'Appearance & Color Schemes',
      detail: 'Settings > Appearance & Behavior',
      kind: 'setting' as const,
      run: () => this.openSettings(),
    },
  ]);

  readonly aiAgents = computed(() =>
    this.shellProfiles().filter((profile) => profile.kind === 'aiAgent'),
  );

  readonly initialEditorBuffers: readonly CreateBufferOptions[] = INITIAL_FILES.map((file) => ({
    title: file.name,
    path: file.path,
    text: file.lines.map((l) => l.text).join('\n'),
  }));

  readonly activeOutlineSymbols = computed<readonly StructureSymbol[]>(() => {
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
    if (activeDebugFile === current || basenameOf(activeDebugFile) === basenameOf(current)) {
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

  readonly switcherOpenTabs = computed<readonly SwitcherOpenTabItem[]>(() =>
    this.files().map((file) => ({
      id: file.id,
      title: file.name,
      filePath: file.path,
      relPath: file.path,
    })),
  );

  constructor() {
    effect(() => {
      const root = this.activeProjectRoot();
      if (!root) {
        return;
      }
      void this.refreshProjectContext(root);
    });
  }

  async ngOnInit(): Promise<void> {
    this.registerCoreActionHandlers();
    const unlistenMenu = await listenDesktopEvent<string>('dc://menu-action', (actionId) => {
      void this.actionCatalog.execute(actionId);
    });
    this.destroyRef.onDestroy(() => unlistenMenu());
    const [info, profiles] = await Promise.all([
      this.backend.getAppInfo(),
      this.backend.detectShellProfiles(),
    ]);
    this.appInfo.set(info);
    this.shellProfiles.set(profiles);
  }

  private async refreshProjectContext(root: string): Promise<void> {
    try {
      const status = await this.gitBackend.getStatus(root);
      const branch = status.branch ?? (status.detached ? 'detached' : 'no-git');
      this.gitBranchLabel.set(branch);
    } catch {
      this.gitBranchLabel.set('no-git');
    }

    try {
      await this.packagesService.refresh(root);
      const scripts = this.availableScripts();
      if (scripts.length > 0 && !scripts.includes(this.activeRunConfig())) {
        this.activeRunConfig.set(scripts[0]);
      }
    } catch {
      // Non-JS project without package.json is normal.
    }
  }

  private registerCoreActionHandlers(): void {
    this.actionCatalog.registerHandler('view.commandPalette', () =>
      this.commandPaletteOpen.set(true),
    );
    this.actionCatalog.registerHandler('view.searchEverywhere', () =>
      this.commandPaletteOpen.set(true),
    );
    this.actionCatalog.registerHandler('file.open', () => void this.openProjectFolder(false));
    this.actionCatalog.registerHandler(
      'file.attachProject',
      () => void this.openProjectFolder(true),
    );
    this.actionCatalog.registerHandler('file.new', () => {
      void this.editorRef()?.createUntitledBuffer();
    });
    this.actionCatalog.registerHandler('file.settings', () => this.openSettings());
    this.actionCatalog.registerHandler('file.saveAll', () => {
      void this.saveAllBuffers();
    });
    this.actionCatalog.registerHandler('file.reloadAllFromDisk', () => {
      void this.explorerService.reloadAll();
      this.toastService.show('Reloaded workspace from disk', { severity: 'info' });
    });
    this.actionCatalog.registerHandler('file.closeProject', () => {
      const proj = this.activeProject();
      if (proj) {
        void this.explorerService.closeProject(proj.id);
        this.toastService.show(`Closed project ${proj.name}`, { severity: 'info' });
      }
    });
    this.actionCatalog.registerHandler('file.closeOtherProjects', () => {
      const proj = this.activeProject();
      if (proj) {
        void this.explorerService.closeOtherProjects(proj.id);
      }
    });
    this.actionCatalog.registerHandler('file.closeAllProjects', () => {
      void this.explorerService.closeAllProjects();
    });
    this.actionCatalog.registerHandler('view.toggleProject', () => this.selectLeftTool('project'));
    this.actionCatalog.registerHandler('view.toggleStructure', () =>
      this.selectLeftTool('structure'),
    );
    this.actionCatalog.registerHandler('view.toggleGit', () => this.selectBottomTool('git'));
    this.actionCatalog.registerHandler('view.toggleTerminal', () =>
      this.selectBottomTool('terminal'),
    );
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
    this.actionCatalog.registerHandler('code.generateWithAi', () => this.inlineAiOpen.set(true));
    this.actionCatalog.registerHandler('run.runSelected', () =>
      this.runScript(this.activeRunConfig()),
    );
    this.actionCatalog.registerHandler('tools.openTerminal', () =>
      this.selectBottomTool('terminal'),
    );
    this.actionCatalog.registerHandler('tools.dockerExplorer', () => this.selectLeftTool('docker'));
    this.actionCatalog.registerHandler('tools.databaseStudio', () => this.selectRightTool('sql'));
    this.actionCatalog.registerHandler('edit.find', () => this.editorRef()?.openFind(false));
    this.actionCatalog.registerHandler('edit.replace', () => this.editorRef()?.openFind(true));
    this.actionCatalog.registerHandler('edit.findInFiles', () => this.ensureBottomTool('find'));
    this.actionCatalog.registerHandler('edit.replaceInFiles', () => this.ensureBottomTool('find'));
    this.actionCatalog.registerHandler('git.showLog', () => this.selectBottomTool('git'));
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
    this.actionCatalog.registerHandler('view.toggleDebug', () => this.selectBottomTool('debug'));
    this.actionCatalog.registerHandler('view.toggleTests', () => this.selectLeftTool('tests'));
    this.actionCatalog.registerHandler('view.toggleServices', () => {
      this.servicesInitialTab.set('tasks');
      this.selectBottomTool('services');
    });
    this.actionCatalog.registerHandler('navigate.recentLocations', () =>
      this.recentLocationsOpen.set(true),
    );
    this.actionCatalog.registerHandler('navigate.switcher', () => this.switcherOpen.set(true));
    this.actionCatalog.registerHandler('run.debugSelected', () => {
      this.ensureBottomTool('debug');
      void this.debugService.start();
    });
    this.actionCatalog.registerHandler('test.runAll', () => {
      if (
        !this.layoutService.leftDock().open ||
        this.layoutService.leftDock().primaryToolId !== 'tests'
      ) {
        this.selectLeftTool('tests');
      }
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
    this.actionCatalog.registerHandler('tools.httpClient', () => this.selectRightTool('http'));
    this.actionCatalog.registerHandler('tools.extensions', () => this.selectLeftTool('extensions'));
    this.actionCatalog.registerHandler('tools.powerTools', () =>
      this.selectLeftTool('power-tools'),
    );
    this.actionCatalog.registerHandler('tools.notifications', () => {
      this.servicesInitialTab.set('notifications');
      this.ensureBottomTool('services');
    });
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

  private async loadProjectAtPath(path: string, attach: boolean): Promise<void> {
    const project = attach
      ? await this.explorerService.attachProject(path)
      : await this.explorerService.openProject(path);
    if (project) {
      this.lastRunMessage.set(`Workspace: ${project.name} (${project.rootPath})`);
      this.toastService.show(`${attach ? 'Attached' : 'Opened'} project ${project.name}`, {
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
          label: `${proj.id === this.activeProject()?.id ? '● ' : ''}${proj.name}`,
          separatorBefore: idx === 0,
          action: () => void this.loadProjectAtPath(proj.rootPath, false),
        });
      });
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

  private async openFileInEditor(path: string, line = 1, column = 1): Promise<void> {
    const editor = this.editorRef();
    if (editor) {
      await editor.openFileAt(path, line, column);
      const text = await editor.getActiveBufferText();
      this.activeBufferText.set(text);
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

  onEditorBufferSaved(buffer: BufferSummary): void {
    this.toastService.show(`Saved ${buffer.title}`, {
      detail: buffer.path ?? undefined,
      severity: 'success',
    });
    if (buffer.path && this.testRunnerService.liveTestingEnabled()) {
      void this.testRunnerService.notifyFilesChanged([buffer.path]);
    }
    void this.refreshProjectContext(this.activeProjectRoot());
  }

  onEditorBreakpointToggled(line: number): void {
    const filePath = this.activeFileDisplayPath();
    void this.debugService.toggleBreakpoint(filePath, line);
    this.toastService.show(`Toggled breakpoint at ${basenameOf(filePath)}:${line}`, {
      severity: 'info',
      durationMs: 1800,
    });
  }

  onCompareWithClipboard(req: {
    readonly title: string;
    readonly left: string;
    readonly right: string;
  }): void {
    this.compareLeftLabel.set(`${req.title} (Editor)`);
    this.compareRightLabel.set('Clipboard');
    this.compareLeftContent.set(req.left);
    this.compareRightContent.set(req.right);
    this.hasCustomCompare.set(true);
    this.ensureBottomTool('compare');
  }

  onDebugOpenLocation(loc: DebugLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onTestOpenLocation(loc: TestLocationEvent): void {
    void this.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1);
  }

  onTestOpenDiff(req: TestDiffRequestEvent): void {
    this.compareLeftLabel.set(`${req.testName} (Expected)`);
    this.compareRightLabel.set(`${req.testName} (Actual)`);
    this.compareLeftContent.set(req.expected);
    this.compareRightContent.set(req.actual);
    this.hasCustomCompare.set(true);
    this.ensureBottomTool('compare');
  }

  onDebugTestNode(node: TestNode): void {
    this.ensureBottomTool('debug');
    void this.debugService.start();
    this.lastRunMessage.set(`Debugging test: ${node.label}`);
  }

  onHttpCompareResponses(ev: HttpCompareResponsesEvent): void {
    this.compareLeftLabel.set(ev.leftLabel);
    this.compareRightLabel.set(ev.rightLabel);
    this.compareLeftContent.set(ev.left.responseBody);
    this.compareRightContent.set(ev.right.responseBody);
    this.hasCustomCompare.set(true);
    this.ensureBottomTool('compare');
  }

  onPowerToolsNavigate(target: ProductivityNavigationTarget): void {
    void this.openFileInEditor(target.filePath, target.line, target.column ?? 1);
  }

  onTimelineDiffRequested(req: TimelineDiffRequest): void {
    this.compareLeftLabel.set(req.leftLabel);
    this.compareRightLabel.set(req.rightLabel);
    this.compareLeftContent.set(req.leftContent);
    this.compareRightContent.set(req.rightContent);
    this.hasCustomCompare.set(true);
    this.ensureBottomTool('compare');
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
        this.selectLeftTool(item.id);
        break;
      case 'git':
      case 'terminal':
      case 'find':
      case 'compare':
      case 'problems':
      case 'debug':
      case 'services':
        this.ensureBottomTool(item.id);
        break;
      case 'search':
        this.ensureBottomTool('find');
        break;
      case 'database':
        this.selectRightTool('sql');
        break;
      case 'ai':
      case 'http':
        this.selectRightTool(item.id);
        break;
      default:
        break;
    }
  }

  onSwitcherTabSelected(tab: SwitcherOpenTabItem): void {
    this.switcherOpen.set(false);
    void this.openFileInEditor(tab.filePath, 1, 1);
  }

  onRecentLocationSelected(loc: RecentLocationEntry): void {
    this.recentLocationsOpen.set(false);
    void this.openFileInEditor(loc.filePath, loc.line, loc.column);
  }

  openNotificationsCenter(): void {
    this.servicesInitialTab.set('notifications');
    this.ensureBottomTool('services');
  }

  startDebugSelected(): void {
    this.ensureBottomTool('debug');
    void this.debugService.start();
  }

  onWorkbenchKeydown(event: KeyboardEvent): void {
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
    if (event.ctrlKey && event.key === 'Tab') {
      event.preventDefault();
      this.switcherOpen.set(true);
    } else if (
      (event.metaKey || event.ctrlKey) &&
      event.shiftKey &&
      event.key.toLowerCase() === 'e'
    ) {
      event.preventDefault();
      this.recentLocationsOpen.set(true);
    }
  }

  openCommandPalette(): void {
    this.commandPaletteOpen.set(true);
  }

  closeCommandPalette(): void {
    this.commandPaletteOpen.set(false);
  }

  onSymbolSelected(symbol: StructureSymbol): void {
    void this.editorRef()?.goToPosition(symbol.startLine, 1);
    this.lastRunMessage.set(`Navigated to ${symbol.name} (line ${symbol.startLine})`);
  }

  onSearchHitOpened(hit: WorkspaceSearchHit): void {
    void this.openFileInEditor(hit.filePath, hit.lineNumber, hit.column);
    this.lastRunMessage.set(`Opened ${hit.relPath}:${hit.lineNumber}`);
  }

  onBookmarkSelected(bookmark: BookmarkEntry): void {
    void this.openFileInEditor(bookmark.filePath, bookmark.line, 1);
    this.lastRunMessage.set(`Bookmark ${basenameOf(bookmark.filePath)}:${bookmark.line}`);
  }

  onDockerExecShell(req: DockerExecShellRequest): void {
    const cmd = `docker ${req.commandArgs.join(' ')}`;
    this.executeCommandInTerminal(cmd);
    this.toastService.show(`Container shell: ${req.containerName}`, { severity: 'info' });
  }

  onDockerComposeFileOpen(ev: DockerComposeOpenFileEvent): void {
    void this.openFileInEditor(ev.filePath, ev.lineNumber, 1);
  }

  onPackageScriptRun(req: ScriptRunRequest): void {
    this.executeCommandInTerminal(req.resolvedCommand);
  }

  onNpmManifestOpen(req: ManifestOpenRequest): void {
    void this.openFileInEditor(req.manifestPath, req.lineNumber ?? 1, 1);
  }

  onDiagnosticSelected(diag: LspDiagnostic): void {
    const filePath = diag.uri.replace(/^file:\/\//, '');
    void this.openFileInEditor(filePath, diag.range.start.line + 1, diag.range.start.character + 1);
    this.toastService.show(`${diag.severity.toUpperCase()}: ${diag.message}`, {
      detail: `${basenameOf(filePath)}:${diag.range.start.line + 1}`,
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

  onAiApplyDiff(req: AiCodeApplyRequest): void {
    this.compareLeftLabel.set(`${this.activeFileDisplayName()} (Current)`);
    this.compareRightLabel.set(`${this.activeFileDisplayName()} (AI Proposal)`);
    this.compareLeftContent.set(this.activeBufferText());
    this.compareRightContent.set(req.code);
    this.hasCustomCompare.set(true);
    this.ensureBottomTool('compare');
    this.toastService.show(`Reviewing AI diff (${req.language})`, { severity: 'info' });
  }

  onInlineAiAccepted(ev: InlineAiAcceptEvent): void {
    this.inlineAiOpen.set(false);
    this.toastService.show(`Applied AI change to ${ev.filePath}`, { severity: 'success' });
  }

  onExplorerFileOpened(node: ProjectTreeNode): void {
    void this.openFileInEditor(node.path, 1, 1);
    this.lastRunMessage.set(`Opened ${node.relativePath || node.name}`);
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
      case 'copyPath':
        if (typeof navigator !== 'undefined' && navigator.clipboard) {
          void navigator.clipboard.writeText(event.payload ?? event.node.path);
        }
        this.toastService.show('Copied path to clipboard', {
          detail: event.payload ?? event.node.path,
          severity: 'success',
        });
        break;
      case 'findInFiles':
        this.ensureBottomTool('find');
        break;
      case 'gitHistory':
        this.ensureBottomTool('git');
        break;
      case 'compareWith':
        this.compareLeftLabel.set(event.node.name);
        this.compareRightLabel.set(this.activeFileDisplayName());
        this.compareLeftContent.set(this.activeBufferText());
        this.compareRightContent.set(this.activeBufferText());
        this.hasCustomCompare.set(true);
        this.ensureBottomTool('compare');
        break;
      case 'runFile':
        this.executeCommandInTerminal(`node "${event.node.path}"`);
        break;
    }
  }

  onActiveEditorBufferChange(buffer: BufferSummary | null): void {
    this.activeEditorBuffer.set(buffer);
    if (buffer) {
      void this.editorRef()
        ?.getActiveBufferText()
        .then((text) => {
          this.activeBufferText.set(text);
        });
    }
  }

  onActiveEditorFrameChange(frame: ViewportFrame | null): void {
    this.activeEditorFrame.set(frame);
  }

  onTerminalFileLink(link: ShellFileLinkEvent): void {
    const resolved = resolvePath(link.cwd || this.activeProjectRoot(), link.target);
    void this.openFileInEditor(resolved, link.line ?? 1, link.column ?? 1);
    this.lastRunMessage.set(`Jump to ${link.target}:${link.line ?? 1}`);
  }

  selectFile(fileId: string): void {
    this.activeFileId.set(fileId);
    this.layoutService.openTabInPane(this.layoutService.activePaneId(), fileId);
    const tab = this.files().find((f) => f.id === fileId);
    if (tab) {
      void this.editorRef()?.openFileAt(tab.path, 1, 1, tab.lines.map((l) => l.text).join('\n'));
    }
  }

  selectLeftTool(tool: string): void {
    this.layoutService.toggleSideDock('left', tool);
  }

  toggleLeftSecondary(tool: string): void {
    this.layoutService.setSideSecondaryTool('left', tool);
  }

  selectRightTool(tool: string): void {
    this.layoutService.toggleSideDock('right', tool);
  }

  selectBottomTool(tool: string): void {
    this.layoutService.toggleBottomDock(tool);
  }

  private ensureBottomTool(tool: string): void {
    if (
      !this.layoutService.bottomDock().open ||
      this.layoutService.bottomDock().activeToolId !== tool
    ) {
      this.layoutService.toggleBottomDock(tool);
    }
  }

  private executeCommandInTerminal(command: string): void {
    this.ensureBottomTool('terminal');
    this.lastRunMessage.set(`Running: ${command}`);
    const runNow = () => {
      const shell = this.shellRef();
      if (shell) {
        void shell.runCommandInActiveTab(command, this.activeProjectRoot());
      }
    };
    if (this.shellRef()) {
      runNow();
    } else {
      setTimeout(runNow, 80);
    }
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

    const onMove = (moveEvent: PointerEvent) => {
      if (target === 'left') {
        this.layoutService.resizeSideDock('left', startSize + (moveEvent.clientX - startX));
      } else if (target === 'right') {
        this.layoutService.resizeSideDock('right', startSize - (moveEvent.clientX - startX));
      } else {
        this.layoutService.resizeBottomDock(startSize - (moveEvent.clientY - startY));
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
          action: () =>
            this.toastService.show('Copied path', { detail: file.path, severity: 'success' }),
        },
      ],
      `Actions for ${file.name}`,
    );
  }

  onBreadcrumbSelect(segment: BreadcrumbSegment): void {
    this.toastService.show(`Navigated to ${segment.label}`, { severity: 'info' });
  }

  onRunConfigChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.activeRunConfig.set(target.value);
  }

  runScript(scriptName: string): void {
    const pm = this.packagesService.packageManager();
    const cmd = pm === 'npm' ? `npm run ${scriptName}` : `${pm} ${scriptName}`;
    this.executeCommandInTerminal(cmd);
    this.lastRunMessage.set(`Queued: ${cmd}`);
    this.toastService.show(`Running ${cmd}`, { severity: 'info', durationMs: 2500 });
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
    this.themeService.setIdeTheme(target.value);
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
    const regions = Array.from(
      document.querySelectorAll<HTMLElement>(
        'header[role="banner"], aside[aria-label="Explorer Sidebar"], main, aside[aria-label="Right Tool Window"], footer[role="contentinfo"]',
      ),
    );
    if (regions.length === 0) {
      return;
    }
    const nextIdx = (this.activeFocusRegionIndex() + 1) % regions.length;
    this.activeFocusRegionIndex.set(nextIdx);
    const target = regions[nextIdx];
    const focusable = target.querySelector<HTMLElement>(
      'button:not(:disabled), input:not(:disabled), select:not(:disabled), [tabindex="0"]',
    );
    (focusable ?? target).focus();
  }

  openSettings(): void {
    this.settingsOpen.set(true);
  }

  closeSettings(): void {
    this.settingsOpen.set(false);
  }
}
