import { Component, OnInit, computed, inject, signal } from '@angular/core';
import { ThemeService } from '@dev-commander/ui-kit';
import { TableSignalComponent } from '@guiexpert/angular-table';
import {
  ColumnDef,
  TableApi,
  TableFactory,
  TableOptions,
  px120,
  px160,
  px80,
} from '@guiexpert/table';
import { AppInfo, IdeBackendApi, ShellProfile } from './core/backend/ide-backend.api';

interface EditorFileTab {
  readonly id: string;
  readonly name: string;
  readonly path: string;
  readonly language: string;
  readonly lines: readonly { readonly text: string; readonly runnableScript?: string }[];
}

interface GitCommitRow {
  readonly hash: string;
  readonly branch: string;
  readonly subject: string;
  readonly author: string;
  readonly date: string;
}

type LeftTool = 'project' | 'structure' | 'npm' | 'docker';
type BottomTool = 'git' | 'terminal' | 'problems';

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
      { text: "import { ThemeService } from '@dev-commander/ui-kit';" },
      { text: "import { TableSignalComponent } from '@guiexpert/angular-table';" },
      { text: '' },
      { text: '// Zoneless Angular 22 + Tauri 2 + Rust Super-Editor workbench' },
      { text: 'export class App {' },
      { text: '  readonly themeService = inject(ThemeService);' },
      { text: "  readonly activeBranch = signal('main');" },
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

const SAMPLE_COMMITS: GitCommitRow[] = [
  {
    hash: '000init',
    branch: 'HEAD -> main',
    subject: 'feat(init): scaffold pnpm + Cargo monorepo, AI rules, prompts & 21 themes',
    author: 'Marc Kronberg',
    date: '2026-12-04 19:40',
  },
  {
    hash: 'eeea90d',
    branch: 'origin/main',
    subject: 'init',
    author: 'guiexpert',
    date: '2026-12-04 19:27',
  },
];

@Component({
  selector: 'dc-root',
  imports: [TableSignalComponent],
  templateUrl: './app.html',
  styleUrl: './app.css',
  host: {
    '(window:keydown.escape)': 'closeSettings()',
  },
})
export class App implements OnInit {
  readonly themeService = inject(ThemeService);
  private readonly backend = inject(IdeBackendApi);

  readonly appInfo = signal<AppInfo | null>(null);
  readonly shellProfiles = signal<ShellProfile[]>([]);

  readonly files = signal<readonly EditorFileTab[]>(INITIAL_FILES);
  readonly activeFileId = signal<string>('package.json');
  readonly activeLeftTool = signal<LeftTool>('project');
  readonly activeBottomTool = signal<BottomTool>('git');
  readonly activeRunConfig = signal<string>('tauri:dev');
  readonly lastRunMessage = signal<string>('Ready - Dev Commander Islands Workbench');
  readonly settingsOpen = signal<boolean>(false);

  readonly activeFile = computed(
    () => this.files().find((f) => f.id === this.activeFileId()) ?? this.files()[0],
  );

  readonly breadcrumbs = computed(() => this.activeFile().path.split('/'));

  readonly aiAgents = computed(() =>
    this.shellProfiles().filter((profile) => profile.kind === 'aiAgent'),
  );

  readonly gitTableApi = signal<TableApi | undefined>(undefined);
  readonly gitTableModel = TableFactory.createTableModel({
    rows: SAMPLE_COMMITS,
    columnDefs: [
      ColumnDef.create({ property: 'hash', headerLabel: 'Hash', width: px80 }),
      ColumnDef.create({ property: 'branch', headerLabel: 'Ref', width: px120 }),
      ColumnDef.create({ property: 'subject', headerLabel: 'Commit Message', width: px160 }),
      ColumnDef.create({ property: 'author', headerLabel: 'Author', width: px120 }),
      ColumnDef.create({ property: 'date', headerLabel: 'Date', width: px120 }),
    ],
  });
  readonly gitTableOptions: TableOptions = {
    ...new TableOptions(),
    hoverColumnVisible: false,
    defaultRowHeights: {
      header: 28,
      body: 26,
      footer: 0,
    },
  };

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
    const [info, profiles] = await Promise.all([
      this.backend.getAppInfo(),
      this.backend.detectShellProfiles(),
    ]);
    this.appInfo.set(info);
    this.shellProfiles.set(profiles);
  }

  selectFile(fileId: string): void {
    this.activeFileId.set(fileId);
  }

  selectLeftTool(tool: LeftTool): void {
    this.activeLeftTool.set(tool);
  }

  selectBottomTool(tool: BottomTool): void {
    this.activeBottomTool.set(tool);
  }

  onRunConfigChange(event: Event): void {
    const target = event.target as HTMLSelectElement;
    this.activeRunConfig.set(target.value);
  }

  runScript(scriptName: string): void {
    this.activeBottomTool.set('terminal');
    this.lastRunMessage.set(`Queued: pnpm ${scriptName}`);
  }

  launchAiAgent(profile: ShellProfile): void {
    this.activeBottomTool.set('terminal');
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
    const target = event.target as HTMLInputElement;
    this.themeService.setSyncWithOs(target.checked);
  }

  onLinkThemeToggle(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.themeService.setLinkEditorToIdeTheme(target.checked);
  }

  onCompactToggle(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.themeService.setCompactMode(target.checked);
  }

  onCvdToggle(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.themeService.setColorVisionDeficiency(target.checked);
  }

  openSettings(): void {
    this.settingsOpen.set(true);
  }

  closeSettings(): void {
    this.settingsOpen.set(false);
  }
}
