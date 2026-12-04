import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { FileCompareComponent } from '@dev-commander/file-compare';
import { GitBrowserComponent } from '@dev-commander/git-browser';
import {
  AiAssistantPanelComponent,
  AiCodeApplyRequest,
  BookmarkEntry,
  BookmarksPanelComponent,
  CliAgentLaunchRequest,
  DatabaseStudioComponent,
  DockerComposeOpenFileEvent,
  DockerExecShellRequest,
  DockerExplorerComponent,
  FindInFilesComponent,
  FrameworkGeneratorComponent,
  GeneratedFile,
  InlineAiAcceptEvent,
  InlineAiPromptComponent,
  LspDiagnostic,
  LspService,
  NpmScriptsPanelComponent,
  ProblemsPanelComponent,
  ProjectExplorerActionEvent,
  ProjectExplorerComponent,
  ProjectTreeNode,
  ScriptRunRequest,
  SettingsDialogComponent,
  StructurePanelComponent,
  WorkspaceSearchHit,
} from '@dev-commander/ide-workbench';
import { ShellConsoleComponent, ShellFileLinkEvent } from '@dev-commander/shell-console';
import {
  BufferSummary,
  CreateBufferOptions,
  StructureSymbol,
  SuperEditorComponent,
  detectLanguageFromPath,
  extractOutlineClient,
} from '@dev-commander/super-editor';
import {
  ActionCatalogService,
  BreadcrumbSegment,
  BreadcrumbsComponent,
  CommandPaletteComponent,
  ContextMenuComponent,
  ContextMenuService,
  KeyboardDispatcherService,
  LayoutService,
  MenuBarComponent,
  PaletteExtraItem,
  SplitPaneComponent,
  ThemeService,
  ToastHostComponent,
  ToastService,
  TooltipDirective,
} from '@dev-commander/ui-kit';
import { AppInfo, IdeBackendApi, ShellProfile } from './core/backend/ide-backend.api';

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

@Component({
  selector: 'dc-root',
  imports: [
    AiAssistantPanelComponent,
    BookmarksPanelComponent,
    BreadcrumbsComponent,
    CommandPaletteComponent,
    ContextMenuComponent,
    DatabaseStudioComponent,
    DockerExplorerComponent,
    FileCompareComponent,
    FindInFilesComponent,
    FrameworkGeneratorComponent,
    GitBrowserComponent,
    InlineAiPromptComponent,
    MenuBarComponent,
    NpmScriptsPanelComponent,
    ProblemsPanelComponent,
    ProjectExplorerComponent,
    SettingsDialogComponent,
    ShellConsoleComponent,
    SplitPaneComponent,
    StructurePanelComponent,
    SuperEditorComponent,
    ToastHostComponent,
    TooltipDirective,
  ],
  templateUrl: './app.html',
  styleUrl: './app.css',
  host: {
    '(window:keydown.f6)': 'cycleWorkbenchFocus($event)',
  },
})
export class App implements OnInit {
  readonly themeService = inject(ThemeService);
  readonly layoutService = inject(LayoutService);
  readonly actionCatalog = inject(ActionCatalogService);
  readonly keyboardDispatcher = inject(KeyboardDispatcherService);
  readonly lspService = inject(LspService);
  private readonly contextMenu = inject(ContextMenuService);
  private readonly toastService = inject(ToastService);
  private readonly backend = inject(IdeBackendApi);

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

  readonly paletteExtraItems = computed<readonly PaletteExtraItem[]>(() => [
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

  readonly activeFile = computed(
    () => this.files().find((f) => f.id === this.activeFileId()) ?? this.files()[0],
  );

  readonly breadcrumbSegments = computed<readonly BreadcrumbSegment[]>(() =>
    this.activeFile()
      .path.split('/')
      .map((label, idx) => ({ id: `${idx}-${label}`, label })),
  );

  readonly aiAgents = computed(() =>
    this.shellProfiles().filter((profile) => profile.kind === 'aiAgent'),
  );

  readonly npmScripts = [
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

  readonly monorepoProducts = [
    { name: 'Super-Editor', crate: 'dc-editor-core', scope: 'Source, JSON, XML, HTML, MD' },
    { name: 'File-Compare', crate: 'dc-diff', scope: '2-Way / 3-Way Diff & Dir Compare' },
    { name: 'Git-Browser', crate: 'dc-git', scope: 'Graph, Branches, Worktrees, Blame' },
    { name: 'Shell-Console', crate: 'dc-shell', scope: 'Multi-Tab PTY + AI CLI Agents' },
  ] as const;

  async ngOnInit(): Promise<void> {
    this.registerCoreActionHandlers();
    const [info, profiles] = await Promise.all([
      this.backend.getAppInfo(),
      this.backend.detectShellProfiles(),
    ]);
    this.appInfo.set(info);
    this.shellProfiles.set(profiles);
  }

  private registerCoreActionHandlers(): void {
    this.actionCatalog.registerHandler('view.commandPalette', () =>
      this.commandPaletteOpen.set(true),
    );
    this.actionCatalog.registerHandler('view.searchEverywhere', () =>
      this.commandPaletteOpen.set(true),
    );
    this.actionCatalog.registerHandler('file.settings', () => this.openSettings());
    this.actionCatalog.registerHandler('file.saveAll', () =>
      this.toastService.show('Saved all modified buffers', { severity: 'success' }),
    );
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
      this.toastService.show('Split editor pane right', { severity: 'info' });
    });
    this.actionCatalog.registerHandler('view.splitDown', () => {
      this.layoutService.splitPane(this.layoutService.activePaneId(), 'vertical');
      this.toastService.show('Split editor pane down', { severity: 'info' });
    });
    this.actionCatalog.registerHandler('code.generateWithAi', () => this.inlineAiOpen.set(true));
    this.actionCatalog.registerHandler('run.runSelected', () =>
      this.runScript(this.activeRunConfig()),
    );
    this.actionCatalog.registerHandler('tools.openTerminal', () =>
      this.selectBottomTool('terminal'),
    );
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
  }

  openCommandPalette(): void {
    this.commandPaletteOpen.set(true);
  }

  closeCommandPalette(): void {
    this.commandPaletteOpen.set(false);
  }

  readonly initialEditorBuffers: readonly CreateBufferOptions[] = INITIAL_FILES.map((file) => ({
    title: file.name,
    path: file.path,
    text: file.lines.map((l) => l.text).join('\n'),
  }));

  readonly activeEditorBuffer = signal<BufferSummary | null>(null);

  readonly activeOutlineSymbols = computed<readonly StructureSymbol[]>(() => {
    const file = this.activeFile();
    const text = file.lines.map((l) => l.text).join('\n');
    const lang = detectLanguageFromPath(file.path);
    return extractOutlineClient(text, lang);
  });

  onSymbolSelected(symbol: StructureSymbol): void {
    this.toastService.show(`Jump to ${symbol.name} (line ${symbol.startLine})`, {
      severity: 'info',
    });
  }

  onSearchHitOpened(hit: WorkspaceSearchHit): void {
    this.toastService.show(`Opened search match ${hit.relPath}:${hit.lineNumber}`, {
      severity: 'info',
    });
  }

  onBookmarkSelected(bookmark: BookmarkEntry): void {
    this.toastService.show(`Jump to bookmark ${bookmark.filePath}:${bookmark.line}`, {
      severity: 'info',
    });
  }

  onDockerExecShell(req: DockerExecShellRequest): void {
    if (
      !this.layoutService.bottomDock().open ||
      this.layoutService.bottomDock().activeToolId !== 'terminal'
    ) {
      this.layoutService.toggleBottomDock('terminal');
    }
    this.lastRunMessage.set(`docker exec -it ${req.containerName} ${req.shell}`);
    this.toastService.show(`Container shell requested: ${req.containerName}`, { severity: 'info' });
  }

  onDockerComposeFileOpen(ev: DockerComposeOpenFileEvent): void {
    this.toastService.show(`Compose service ${ev.serviceName} (${ev.filePath}:${ev.lineNumber})`, {
      severity: 'info',
    });
  }

  onPackageScriptRun(req: ScriptRunRequest): void {
    this.runScript(req.scriptName);
  }

  onDiagnosticSelected(diag: LspDiagnostic): void {
    this.toastService.show(`${diag.severity.toUpperCase()}: ${diag.message}`, {
      detail: `${diag.uri}:${diag.range.start.line + 1}`,
      severity: diag.severity === 'error' ? 'error' : 'warning',
    });
  }

  onFilesGenerated(files: readonly GeneratedFile[]): void {
    this.generatorOpen.set(false);
    this.toastService.show(`Generated ${files.length} framework file(s)`, { severity: 'success' });
  }

  onAiLaunchCli(req: CliAgentLaunchRequest): void {
    if (
      !this.layoutService.bottomDock().open ||
      this.layoutService.bottomDock().activeToolId !== 'terminal'
    ) {
      this.layoutService.toggleBottomDock('terminal');
    }
    this.lastRunMessage.set(`AI CLI launched: ${req.profile.label} (${req.program})`);
  }

  onAiApplyDiff(req: AiCodeApplyRequest): void {
    if (
      !this.layoutService.bottomDock().open ||
      this.layoutService.bottomDock().activeToolId !== 'compare'
    ) {
      this.layoutService.toggleBottomDock('compare');
    }
    this.toastService.show(`Reviewing AI diff (${req.language})`, { severity: 'info' });
  }

  onInlineAiAccepted(ev: InlineAiAcceptEvent): void {
    this.inlineAiOpen.set(false);
    this.toastService.show(`Applied AI change to ${ev.filePath}`, { severity: 'success' });
  }

  onExplorerFileOpened(node: ProjectTreeNode): void {
    const match = this.files().find((f) => f.name === node.name || node.path.endsWith(f.name));
    if (match) {
      this.selectFile(match.id);
    }
    this.toastService.show(`Opened ${node.name}`, { detail: node.path, severity: 'info' });
  }

  onExplorerAction(event: ProjectExplorerActionEvent): void {
    this.toastService.show(`Explorer action: ${event.kind}`, {
      detail: event.node.path,
      severity: 'info',
    });
  }

  onActiveEditorBufferChange(buffer: BufferSummary | null): void {
    this.activeEditorBuffer.set(buffer);
  }

  onTerminalFileLink(link: ShellFileLinkEvent): void {
    this.toastService.show(`Jump to ${link.target}:${link.line ?? 1}`, { severity: 'info' });
  }

  selectFile(fileId: string): void {
    this.activeFileId.set(fileId);
    this.layoutService.openTabInPane(this.layoutService.activePaneId(), fileId);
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
    if (
      !this.layoutService.bottomDock().open ||
      this.layoutService.bottomDock().activeToolId !== 'terminal'
    ) {
      this.layoutService.toggleBottomDock('terminal');
    }
    this.lastRunMessage.set(`Queued: pnpm ${scriptName}`);
    this.toastService.show(`Running pnpm ${scriptName}`, { severity: 'info', durationMs: 2500 });
  }

  launchAiAgent(profile: ShellProfile): void {
    if (
      !this.layoutService.bottomDock().open ||
      this.layoutService.bottomDock().activeToolId !== 'terminal'
    ) {
      this.layoutService.toggleBottomDock('terminal');
    }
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
