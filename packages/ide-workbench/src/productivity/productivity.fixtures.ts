import {
  ActionsOnSaveConfig,
  CallHierarchyDirection,
  EditorMacro,
  HierarchyNode,
  RecentLocationEntry,
  ScratchFileEntry,
  ScratchLanguage,
  ShortcutHint,
  SsrSourceDocument,
  SsrTemplate,
  TimelineEntry,
  TodoItem,
  TypeHierarchyDirection,
  ViewModeState,
} from './productivity.models';

export const MAX_RECENT_LOCATIONS = 40;

export const CURATED_SSR_TEMPLATES: readonly SsrTemplate[] = [
  {
    id: 'ssr-console-log',
    name: 'Replace console.log with logger.debug',
    description: 'Migrate debug console statements to structured logger calls.',
    language: 'typescript',
    searchPattern: 'console.log($ARG$)',
    replaceTemplate: 'logger.debug($ARG$)',
  },
  {
    id: 'ssr-rust-unwrap',
    name: 'Replace .unwrap() with .expect("msg")',
    description: 'Eliminate bare Rust unwrap() calls with explicit panic diagnostics.',
    language: 'rust',
    searchPattern: '$X$.unwrap()',
    replaceTemplate: '$X$.expect("msg")',
  },
  {
    id: 'ssr-foreach-to-for-of',
    name: 'Convert .forEach() to for...of',
    description: 'Rewrite array.forEach callbacks into idiomatic for...of loops.',
    language: 'typescript',
    searchPattern: '$A$.forEach($FN$)',
    replaceTemplate: 'for (const item of $A$) { ($FN$)(item); }',
  },
  {
    id: 'ssr-settimeout-zero',
    name: 'Replace setTimeout(fn, 0) with queueMicrotask',
    description: 'Avoid macrotask timer jitter for immediate deferred callbacks.',
    language: 'typescript',
    searchPattern: 'setTimeout($FN$, 0)',
    replaceTemplate: 'queueMicrotask($FN$)',
  },
];

export const DEFAULT_SCRATCH_CONTENT: Readonly<Record<ScratchLanguage, string>> = {
  typescript: `// Scratch TypeScript snippet\nconst metrics = [14, 22, 19, 31];\nconst avg = metrics.reduce((acc, n) => acc + n, 0) / metrics.length;\nexport const summary = { count: metrics.length, avg };\n`,
  json: `{\n  "workspace": "dev-commander",\n  "mode": "zoneless",\n  "features": ["ssr", "timeline", "macros", "profiles"]\n}\n`,
  sql: `-- Ad-hoc SQLite / PostgreSQL scratch query\nSELECT name, status, duration_ms\nFROM workspace_tasks\nWHERE status = 'running'\nORDER BY duration_ms ASC;\n`,
  http: `### Local Dev Server Health Check\nGET http://localhost:1460/api/health\nAccept: application/json\n`,
  rust: `// Rust scratch snippet\nfn compute_score(hits: usize, total: usize) -> f64 {\n    if total == 0 { 0.0 } else { (hits as f64 / total as f64) * 100.0 }\n}\n`,
  markdown: `# Scratch Notes\n\n- Verify \`Ctrl+Tab\` switcher column navigation\n- Review \`Cmd+Shift+E\` recent locations\n- Check timeline diff output\n`,
};

export const SCRATCH_EXTENSIONS: Readonly<Record<ScratchLanguage, string>> = {
  typescript: 'ts',
  json: 'json',
  sql: 'sql',
  http: 'http',
  rust: 'rs',
  markdown: 'md',
};

export const DEFAULT_SSR_CORPUS: readonly SsrSourceDocument[] = [
  {
    filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    relPath: 'apps/ide/src/app/app.ts',
    content: [
      'export class App {',
      '  onBootstrap(): void {',
      '    // console.log("ignored comment line")',
      '    console.log("Dev Commander workbench initialized");',
      '    this.tabs.forEach(tab => this.warmTab(tab));',
      '    setTimeout(this.focusEditor, 0);',
      '  }',
      '}',
    ].join('\n'),
  },
  {
    filePath:
      '/workspace/dev-commander/packages/ide-workbench/src/search/search-replace.service.ts',
    relPath: 'packages/ide-workbench/src/search/search-replace.service.ts',
    content: [
      'export function inspectMatches(items: string[]): void {',
      '  console.log(items.length);',
      '  items.forEach(handleItem);',
      '}',
    ].join('\n'),
  },
  {
    filePath: '/workspace/dev-commander/crates/dc-core/src/workspace.rs',
    relPath: 'crates/dc-core/src/workspace.rs',
    content: [
      'pub fn load_root(raw: Option<String>) -> String {',
      '    /* raw.unwrap() inside block comment should be ignored */',
      '    let path = raw.unwrap();',
      '    let canonical = std::fs::canonicalize(&path).unwrap();',
      '    canonical.to_string_lossy().into_owned()',
      '}',
    ].join('\n'),
  },
];

export const INITIAL_RECENT_LOCATIONS: readonly RecentLocationEntry[] = [
  {
    id: 'loc-1',
    filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    relPath: 'apps/ide/src/app/app.ts',
    fileName: 'app.ts',
    line: 84,
    column: 12,
    language: 'typescript',
    changed: true,
    visitedAtMs: Date.now() - 120_000,
    label: 'openWorkbenchTab()',
    snippetLines: [
      { lineNumber: 82, text: '  openWorkbenchTab(path: string, preview = false): void {' },
      { lineNumber: 83, text: '    const normalized = this.normalizePath(path);' },
      {
        lineNumber: 84,
        text: '    this.editorGroups.openTab(normalized, { preview, focus: true });',
        highlighted: true,
      },
      {
        lineNumber: 85,
        text: '    this.productivity.recordLocation({ filePath: normalized, line: 1 });',
      },
      { lineNumber: 86, text: '  }' },
    ],
  },
  {
    id: 'loc-2',
    filePath: '/workspace/dev-commander/crates/dc-core/src/scratches.rs',
    relPath: 'crates/dc-core/src/scratches.rs',
    fileName: 'scratches.rs',
    line: 67,
    column: 5,
    language: 'rust',
    changed: true,
    visitedAtMs: Date.now() - 420_000,
    label: 'create_scratch_file()',
    snippetLines: [
      { lineNumber: 66, text: '/// Creates a new scratch file using atomic_write_bytes.' },
      {
        lineNumber: 67,
        text: 'pub fn create_scratch_file(config_dir: &Path, language: &str) -> DcResult<ScratchFileEntry> {',
        highlighted: true,
      },
      { lineNumber: 68, text: '    let dir = scratches_dir(config_dir);' },
      {
        lineNumber: 69,
        text: '    std::fs::create_dir_all(&dir).map_err(|err| DcError::from_io(err, &dir))?;',
      },
    ],
  },
  {
    id: 'loc-3',
    filePath: '/workspace/dev-commander/packages/super-editor/src/super-editor.component.ts',
    relPath: 'packages/super-editor/src/super-editor.component.ts',
    fileName: 'super-editor.component.ts',
    line: 142,
    column: 9,
    language: 'typescript',
    changed: false,
    visitedAtMs: Date.now() - 960_000,
    label: 'applyFrameViewport()',
    snippetLines: [
      {
        lineNumber: 140,
        text: '  private applyFrameViewport(startLine: number, count: number): void {',
      },
      { lineNumber: 141, text: '    const frame = this.session.sliceFrame(startLine, count);' },
      { lineNumber: 142, text: '    this.visibleLines.set(frame.lines);', highlighted: true },
      { lineNumber: 143, text: '    this.gutterMarks.set(frame.gitHunks);' },
    ],
  },
  {
    id: 'loc-4',
    filePath: '/workspace/dev-commander/crates/dc-core/src/tasks.rs',
    relPath: 'crates/dc-core/src/tasks.rs',
    fileName: 'tasks.rs',
    line: 46,
    column: 1,
    language: 'rust',
    changed: false,
    visitedAtMs: Date.now() - 1_800_000,
    label: 'load_workspace_tasks()',
    snippetLines: [
      {
        lineNumber: 45,
        text: '// Loads tasks from .dev-commander/tasks.json and .vscode/tasks.json',
      },
      {
        lineNumber: 46,
        text: 'pub fn load_workspace_tasks(root: &Path) -> DcResult<Vec<WorkspaceTask>> {',
        highlighted: true,
      },
      { lineNumber: 47, text: '    let sources = [root.join(".dev-commander/tasks.json")];' },
    ],
  },
];

export const INITIAL_SCRATCHES: readonly ScratchFileEntry[] = [
  {
    id: 'scratch-1',
    name: 'scratch_metrics.ts',
    path: '~/.config/dev-commander/scratches/scratch_metrics.ts',
    language: 'typescript',
    content: DEFAULT_SCRATCH_CONTENT.typescript,
    byteLen: DEFAULT_SCRATCH_CONTENT.typescript.length,
    modifiedMs: Date.now() - 300_000,
    lastRunStatus: 'ok',
    lastRunOutput: 'TypeScript check passed: 4 lines, 1 export (summary)',
  },
  {
    id: 'scratch-2',
    name: 'scratch_tasks.sql',
    path: '~/.config/dev-commander/scratches/scratch_tasks.sql',
    language: 'sql',
    content: DEFAULT_SCRATCH_CONTENT.sql,
    byteLen: DEFAULT_SCRATCH_CONTENT.sql.length,
    modifiedMs: Date.now() - 1_500_000,
    lastRunStatus: 'idle',
  },
  {
    id: 'scratch-3',
    name: 'health_check.http',
    path: '~/.config/dev-commander/scratches/health_check.http',
    language: 'http',
    content: DEFAULT_SCRATCH_CONTENT.http,
    byteLen: DEFAULT_SCRATCH_CONTENT.http.length,
    modifiedMs: Date.now() - 3_600_000,
    lastRunStatus: 'idle',
  },
];

export const INITIAL_TODOS: readonly TodoItem[] = [
  {
    id: 'todo-1',
    filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    relPath: 'apps/ide/src/app/app.ts',
    line: 118,
    column: 7,
    tag: 'TODO',
    text: 'Wire Cmd+Shift+E shortcut directly to RecentLocationsComponent overlay',
    inChangedFile: true,
  },
  {
    id: 'todo-2',
    filePath: '/workspace/dev-commander/crates/dc-core/src/tasks.rs',
    relPath: 'crates/dc-core/src/tasks.rs',
    line: 214,
    column: 9,
    tag: 'FIXME',
    text: 'Handle IPv6 bracketed addresses when parsing lsof listening port output',
    inChangedFile: true,
  },
  {
    id: 'todo-3',
    filePath: '/workspace/dev-commander/packages/super-editor/src/super-editor.component.ts',
    relPath: 'packages/super-editor/src/super-editor.component.ts',
    line: 309,
    column: 5,
    tag: 'HACK',
    text: 'Debounce minimap canvas redraw until ResizeObserver settles',
    inChangedFile: false,
  },
  {
    id: 'todo-4',
    filePath: '/workspace/dev-commander/crates/dc-core/src/refactor.rs',
    relPath: 'crates/dc-core/src/refactor.rs',
    line: 88,
    column: 5,
    tag: 'NOTE',
    text: 'Always capture Local History snapshot before rewriting relative imports',
    inChangedFile: true,
  },
  {
    id: 'todo-5',
    filePath: '/workspace/dev-commander/packages/ide-workbench/src/database/database.service.ts',
    relPath: 'packages/ide-workbench/src/database/database.service.ts',
    line: 402,
    column: 5,
    tag: 'BUG',
    text: 'Cancel pending EXPLAIN query when switching database connection mid-flight',
    inChangedFile: false,
  },
];

export const INITIAL_TIMELINE: readonly TimelineEntry[] = [
  {
    id: 'tl-lh-1',
    source: 'localHistory',
    filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    title: 'Auto-save before Actions on Save',
    author: 'Local History',
    timestampMs: Date.now() - 180_000,
    relativeTime: '3m ago',
    refId: 'lh-20261204-2314',
    linesAdded: 14,
    linesRemoved: 3,
    snapshotContent: `export class App {\n  readonly title = 'Dev Commander';\n  // Pre-action snapshot\n}\n`,
    currentContent: `export class App {\n  readonly title = 'Dev Commander';\n  readonly viewModes = inject(ProductivityService).viewModes;\n}\n`,
  },
  {
    id: 'tl-git-1',
    source: 'git',
    filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    title: 'feat(ide): wire wave2 svg icons and editor groups',
    author: 'Marc Kronberg',
    timestampMs: Date.now() - 2_700_000,
    relativeTime: '45m ago',
    refId: '8f3a19c',
    linesAdded: 62,
    linesRemoved: 18,
    snapshotContent: `export class App {\n  readonly title = 'Dev Commander';\n  readonly layout = inject(LayoutService);\n}\n`,
    currentContent: `export class App {\n  readonly title = 'Dev Commander';\n  readonly layout = inject(LayoutService);\n  readonly viewModes = inject(ProductivityService).viewModes;\n}\n`,
  },
  {
    id: 'tl-lh-2',
    source: 'localHistory',
    filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    title: 'Before Safe Move refactoring',
    author: 'Local History',
    timestampMs: Date.now() - 5_400_000,
    relativeTime: '1h ago',
    refId: 'lh-20261204-2145',
    linesAdded: 8,
    linesRemoved: 8,
    snapshotContent: `import { QuickNavComponent } from '@dev-commander/ide-workbench';\nexport class App {}\n`,
    currentContent: `import { QuickNavComponent, SwitcherModalComponent } from '@dev-commander/ide-workbench';\nexport class App {}\n`,
  },
  {
    id: 'tl-git-2',
    source: 'git',
    filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
    title: 'feat(workbench): add problems panel and lsp diagnostics',
    author: 'Marc Kronberg',
    timestampMs: Date.now() - 18_000_000,
    relativeTime: '5h ago',
    refId: '4c21e0b',
    linesAdded: 120,
    linesRemoved: 12,
    snapshotContent: `export class App {\n  readonly title = 'Dev Commander IDE';\n}\n`,
    currentContent: `export class App {\n  readonly title = 'Dev Commander';\n  readonly viewModes = inject(ProductivityService).viewModes;\n}\n`,
  },
];

export const INITIAL_MACROS: readonly EditorMacro[] = [
  {
    id: 'macro-1',
    name: 'Format + Sort Imports + Save',
    description: 'Formats active buffer, organizes imports, and commits to disk.',
    createdAtMs: Date.now() - 86_400_000,
    runCount: 12,
    steps: [
      {
        id: 'step-1',
        commandId: 'editor.formatDocument',
        label: 'Format Document',
        timestampMs: Date.now() - 86_400_000,
      },
      {
        id: 'step-2',
        commandId: 'editor.organizeImports',
        label: 'Optimize Imports',
        timestampMs: Date.now() - 86_399_000,
      },
      {
        id: 'step-3',
        commandId: 'file.save',
        label: 'Save File',
        timestampMs: Date.now() - 86_398_000,
      },
    ],
  },
  {
    id: 'macro-2',
    name: 'Duplicate Line & Comment Original',
    description: 'Clones active statement and toggles line comment above.',
    createdAtMs: Date.now() - 43_200_000,
    runCount: 5,
    steps: [
      {
        id: 'step-4',
        commandId: 'editor.duplicateLine',
        label: 'Duplicate Line',
        timestampMs: Date.now() - 43_200_000,
      },
      {
        id: 'step-5',
        commandId: 'editor.cursorUp',
        label: 'Move Caret Up',
        timestampMs: Date.now() - 43_199_000,
      },
      {
        id: 'step-6',
        commandId: 'editor.toggleLineComment',
        label: 'Toggle Line Comment',
        timestampMs: Date.now() - 43_198_000,
      },
    ],
  },
];

export const INITIAL_SHORTCUT_HINTS: readonly ShortcutHint[] = [
  {
    id: 'hint-1',
    actionId: 'workbench.switcher',
    actionLabel: 'Open Switcher',
    shortcut: 'Ctrl+Tab',
    mouseClicks: 3,
    lastTriggeredMs: Date.now() - 600_000,
  },
  {
    id: 'hint-2',
    actionId: 'workbench.recentLocations',
    actionLabel: 'Recent Locations',
    shortcut: 'Cmd+Shift+E',
    mouseClicks: 2,
    lastTriggeredMs: Date.now() - 1_200_000,
  },
];

export const DEFAULT_VIEW_MODES: ViewModeState = {
  zenMode: false,
  distractionFree: false,
  presentationMode: false,
  screencastMode: false,
  shortcutTrainerEnabled: true,
  lightEditMode: false,
};

export const DEFAULT_ACTIONS_ON_SAVE: ActionsOnSaveConfig = {
  formatOnSave: true,
  optimizeImports: true,
  fixLintOnSave: false,
  trimTrailingWhitespace: true,
  ensureFinalNewline: true,
};

export function buildCallHierarchyTree(
  symbolName: string,
  direction: CallHierarchyDirection,
): readonly HierarchyNode[] {
  const target = symbolName.trim() || 'ProductivityService';
  if (direction === 'incoming') {
    return [
      {
        id: `call-in-root-${target}`,
        name: target,
        containerName: 'ide-workbench',
        symbolKind: 'method',
        filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
        relPath: 'apps/ide/src/app/app.ts',
        line: 84,
        column: 5,
        detail: 'Incoming callers',
        children: [
          {
            id: `call-in-1-${target}`,
            name: 'App.handleCommandAction',
            containerName: 'App',
            symbolKind: 'method',
            filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
            relPath: 'apps/ide/src/app/app.ts',
            line: 214,
            column: 9,
            detail: 'Command palette & keymap dispatch',
            children: [
              {
                id: `call-in-1a-${target}`,
                name: 'KeyboardDispatcherService.dispatch',
                containerName: 'KeyboardDispatcherService',
                symbolKind: 'method',
                filePath:
                  '/workspace/dev-commander/packages/ui-kit/src/actions/keyboard-dispatcher.service.ts',
                relPath: 'packages/ui-kit/src/actions/keyboard-dispatcher.service.ts',
                line: 92,
                column: 7,
                detail: 'Global shortcut listener',
                children: [],
              },
            ],
          },
          {
            id: `call-in-2-${target}`,
            name: 'PowerToolsPanelComponent.onExecute',
            containerName: 'PowerToolsPanelComponent',
            symbolKind: 'method',
            filePath:
              '/workspace/dev-commander/packages/ide-workbench/src/productivity/power-tools-panel.component.ts',
            relPath: 'packages/ide-workbench/src/productivity/power-tools-panel.component.ts',
            line: 52,
            column: 5,
            detail: 'Workbench tool window trigger',
            children: [],
          },
        ],
      },
    ];
  }

  return [
    {
      id: `call-out-root-${target}`,
      name: target,
      containerName: 'ide-workbench',
      symbolKind: 'method',
      filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
      relPath: 'apps/ide/src/app/app.ts',
      line: 84,
      column: 5,
      detail: 'Outgoing callees',
      children: [
        {
          id: `call-out-1-${target}`,
          name: 'recordLocation',
          containerName: 'ProductivityService',
          symbolKind: 'method',
          filePath:
            '/workspace/dev-commander/packages/ide-workbench/src/productivity/productivity.service.ts',
          relPath: 'packages/ide-workbench/src/productivity/productivity.service.ts',
          line: 145,
          column: 3,
          detail: 'Appends bounded recent location ring buffer',
          children: [],
        },
        {
          id: `call-out-2-${target}`,
          name: 'structuralSearch',
          containerName: 'ProductivityService',
          symbolKind: 'method',
          filePath:
            '/workspace/dev-commander/packages/ide-workbench/src/productivity/productivity.service.ts',
          relPath: 'packages/ide-workbench/src/productivity/productivity.service.ts',
          line: 210,
          column: 3,
          detail: 'Executes token-aware $VAR$ pattern search',
          children: [
            {
              id: `call-out-2a-${target}`,
              name: 'stripCommentsPreserveLines',
              containerName: 'ssr',
              symbolKind: 'function',
              filePath:
                '/workspace/dev-commander/packages/ide-workbench/src/productivity/productivity.service.ts',
              relPath: 'packages/ide-workbench/src/productivity/productivity.service.ts',
              line: 300,
              column: 1,
              detail: 'Skips // and /* */ comments while keeping line indices',
              children: [],
            },
          ],
        },
      ],
    },
  ];
}

export function buildTypeHierarchyTree(
  typeName: string,
  direction: TypeHierarchyDirection,
): readonly HierarchyNode[] {
  const target = typeName.trim() || 'WorkbenchPanelBase';
  if (direction === 'supertypes') {
    return [
      {
        id: `type-super-root-${target}`,
        name: target,
        symbolKind: 'class',
        filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
        relPath: 'apps/ide/src/app/app.ts',
        line: 32,
        column: 1,
        detail: 'Inspecting supertypes',
        children: [
          {
            id: `type-super-1-${target}`,
            name: 'DockableToolWindow',
            symbolKind: 'interface',
            filePath: '/workspace/dev-commander/packages/ui-kit/src/layout.service.ts',
            relPath: 'packages/ui-kit/src/layout.service.ts',
            line: 33,
            column: 1,
            detail: 'Base docking contract',
            children: [
              {
                id: `type-super-2-${target}`,
                name: 'DisposableResource',
                symbolKind: 'interface',
                filePath: '/workspace/dev-commander/packages/ui-kit/src/index.ts',
                relPath: 'packages/ui-kit/src/index.ts',
                line: 1,
                column: 1,
                detail: 'Lifecycle cleanup interface',
                children: [],
              },
            ],
          },
        ],
      },
    ];
  }

  return [
    {
      id: `type-sub-root-${target}`,
      name: target,
      symbolKind: 'interface',
      filePath: '/workspace/dev-commander/packages/ui-kit/src/layout.service.ts',
      relPath: 'packages/ui-kit/src/layout.service.ts',
      line: 33,
      column: 1,
      detail: 'Known implementations / subtypes',
      children: [
        {
          id: `type-sub-1-${target}`,
          name: 'PowerToolsPanelComponent',
          symbolKind: 'class',
          filePath:
            '/workspace/dev-commander/packages/ide-workbench/src/productivity/power-tools-panel.component.ts',
          relPath: 'packages/ide-workbench/src/productivity/power-tools-panel.component.ts',
          line: 40,
          column: 1,
          detail: 'Scratches, SSR, TODOs, Hierarchy, Timeline, Macros',
          children: [],
        },
        {
          id: `type-sub-2-${target}`,
          name: 'ServicesPanelComponent',
          symbolKind: 'class',
          filePath:
            '/workspace/dev-commander/packages/ide-workbench/src/services-panel/services-panel.component.ts',
          relPath: 'packages/ide-workbench/src/services-panel/services-panel.component.ts',
          line: 36,
          column: 1,
          detail: 'Services, Tasks, Ports, Profiles, Notifications',
          children: [],
        },
        {
          id: `type-sub-3-${target}`,
          name: 'ProblemsPanelComponent',
          symbolKind: 'class',
          filePath:
            '/workspace/dev-commander/packages/ide-workbench/src/lsp/problems-panel.component.ts',
          relPath: 'packages/ide-workbench/src/lsp/problems-panel.component.ts',
          line: 45,
          column: 1,
          detail: 'LSP diagnostics & quick fixes',
          children: [],
        },
      ],
    },
  ];
}
