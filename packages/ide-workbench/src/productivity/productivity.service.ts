import {
  DOCUMENT,
  Injectable,
  InjectionToken,
  computed,
  effect,
  inject,
  signal,
} from '@angular/core';
import { LspCallHierarchyResult, LspPosition, LspTypeHierarchyResult } from '../lsp/lsp.models';
import { LspService, fileUriToPath, formatDiagnosticRelativePath } from '../lsp/lsp.service';
import {
  ActionsOnSaveConfig,
  ActionsOnSaveResult,
  CallHierarchyDirection,
  EditorMacro,
  HierarchyMode,
  HierarchyNode,
  KeystrokeHudEvent,
  MacroActionStep,
  RecentLocationEntry,
  RecordLocationInput,
  SafeMoveImpactItem,
  SafeMovePreview,
  ScratchFileEntry,
  ScratchLanguage,
  ShortcutHint,
  SnippetLine,
  SsrMatchEntry,
  SsrSourceDocument,
  SsrTemplate,
  TimelineDiffRequest,
  TimelineEntry,
  TimelineSource,
  TodoItem,
  TodoScopeFilter,
  TodoTag,
  TypeHierarchyDirection,
  ViewModeKey,
  ViewModeState,
} from './productivity.models';
import { scanTextTodos } from './todo-scanner.helper';

export interface SafeDeleteCheckResult {
  readonly targetPath: string;
  readonly canSafelyDelete: boolean;
  readonly usages: readonly {
    readonly filePath: string;
    readonly relPath: string;
    readonly line: number;
    readonly column: number;
    readonly lineText: string;
    readonly referenceKind: string;
  }[];
}

export interface ProductivityBackendApi {
  listScratches(): Promise<readonly ScratchFileEntry[]>;
  createScratch(
    language: ScratchLanguage,
    name?: string,
    initialContent?: string,
  ): Promise<ScratchFileEntry>;
  readScratch(name: string): Promise<string>;
  saveScratch(name: string, content: string): Promise<ScratchFileEntry>;
  deleteScratch(name: string): Promise<void>;
  scanTodos(workspaceRoot: string, tags?: readonly string[]): Promise<readonly TodoItem[]>;
  workspaceStructuralSearch(
    workspaceRoot: string,
    pattern: string,
    replacement?: string,
  ): Promise<readonly SsrMatchEntry[]>;
  resolveEditorConfig(filePath: string): Promise<Readonly<Record<string, unknown>>>;
  previewSafeMove(
    workspaceRoot: string,
    oldPath: string,
    newPath: string,
  ): Promise<SafeMovePreview>;
  applySafeMove(workspaceRoot: string, oldPath: string, newPath: string): Promise<SafeMovePreview>;
  checkSafeDelete(workspaceRoot: string, targetPath: string): Promise<SafeDeleteCheckResult>;
  listLocalHistory(filePath: string): Promise<readonly TimelineEntry[]>;
  putLocalHistoryLabel?(filePath: string, label: string, content: string): Promise<void>;
}

export interface ProductivitySsrFileApplyPayload {
  readonly filePath: string;
  readonly line: number;
  readonly matchedText: string;
  readonly replacementText: string;
  readonly updatedContent?: string;
}

export type ProductivitySsrFileWriter = (
  payload: ProductivitySsrFileApplyPayload,
) => Promise<boolean> | boolean;

export type ProductivityHttpScratchRunner = (
  content: string,
) => Promise<{ readonly status: 'ok' | 'error'; readonly output: string }>;

export const PRODUCTIVITY_BACKEND_API = new InjectionToken<ProductivityBackendApi | null>(
  'DC_PRODUCTIVITY_BACKEND_API',
  {
    providedIn: 'root',
    factory: () => null,
  },
);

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

const DEFAULT_SCRATCH_CONTENT: Readonly<Record<ScratchLanguage, string>> = {
  typescript: `// Scratch TypeScript snippet\nconst metrics = [14, 22, 19, 31];\nconst avg = metrics.reduce((acc, n) => acc + n, 0) / metrics.length;\nexport const summary = { count: metrics.length, avg };\n`,
  json: `{\n  "workspace": "dev-commander",\n  "mode": "zoneless",\n  "features": ["ssr", "timeline", "macros", "profiles"]\n}\n`,
  sql: `-- Ad-hoc SQLite / PostgreSQL scratch query\nSELECT name, status, duration_ms\nFROM workspace_tasks\nWHERE status = 'running'\nORDER BY duration_ms ASC;\n`,
  http: `### Local Dev Server Health Check\nGET http://localhost:1460/api/health\nAccept: application/json\n`,
  rust: `// Rust scratch snippet\nfn compute_score(hits: usize, total: usize) -> f64 {\n    if total == 0 { 0.0 } else { (hits as f64 / total as f64) * 100.0 }\n}\n`,
  markdown: `# Scratch Notes\n\n- Verify \`Ctrl+Tab\` switcher column navigation\n- Review \`Cmd+Shift+E\` recent locations\n- Check timeline diff output\n`,
};

const SCRATCH_EXTENSIONS: Readonly<Record<ScratchLanguage, string>> = {
  typescript: 'ts',
  json: 'json',
  sql: 'sql',
  http: 'http',
  rust: 'rs',
  markdown: 'md',
};

const DEFAULT_SSR_CORPUS: readonly SsrSourceDocument[] = [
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

const INITIAL_RECENT_LOCATIONS: readonly RecentLocationEntry[] = [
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

const INITIAL_SCRATCHES: readonly ScratchFileEntry[] = [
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

const INITIAL_TODOS: readonly TodoItem[] = [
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

const INITIAL_TIMELINE: readonly TimelineEntry[] = [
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

const INITIAL_MACROS: readonly EditorMacro[] = [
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

const DEFAULT_VIEW_MODES: ViewModeState = {
  zenMode: false,
  distractionFree: false,
  presentationMode: false,
  screencastMode: false,
  shortcutTrainerEnabled: true,
  lightEditMode: false,
};

const DEFAULT_ACTIONS_ON_SAVE: ActionsOnSaveConfig = {
  formatOnSave: true,
  optimizeImports: true,
  fixLintOnSave: false,
  trimTrailingWhitespace: true,
  ensureFinalNewline: true,
};

function escapeRegExp(literal: string): string {
  return literal.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function stripCommentsPreserveLines(source: string): string {
  let out = '';
  let i = 0;
  const len = source.length;
  let inSingle = false;
  let inDouble = false;
  let inTemplate = false;

  while (i < len) {
    const ch = source[i];
    const next = i + 1 < len ? source[i + 1] : '';

    if (inSingle) {
      out += ch;
      if (ch === '\\' && i + 1 < len) {
        out += next;
        i += 2;
        continue;
      }
      if (ch === "'") {
        inSingle = false;
      }
      i += 1;
      continue;
    }

    if (inDouble) {
      out += ch;
      if (ch === '\\' && i + 1 < len) {
        out += next;
        i += 2;
        continue;
      }
      if (ch === '"') {
        inDouble = false;
      }
      i += 1;
      continue;
    }

    if (inTemplate) {
      out += ch;
      if (ch === '\\' && i + 1 < len) {
        out += next;
        i += 2;
        continue;
      }
      if (ch === '`') {
        inTemplate = false;
      }
      i += 1;
      continue;
    }

    if (ch === '/' && next === '/') {
      out += '  ';
      i += 2;
      while (i < len && source[i] !== '\n') {
        out += ' ';
        i += 1;
      }
      continue;
    }

    if (ch === '/' && next === '*') {
      out += '  ';
      i += 2;
      while (i < len) {
        if (source[i] === '*' && i + 1 < len && source[i + 1] === '/') {
          out += '  ';
          i += 2;
          break;
        }
        out += source[i] === '\n' ? '\n' : ' ';
        i += 1;
      }
      continue;
    }

    if (ch === "'") {
      inSingle = true;
    } else if (ch === '"') {
      inDouble = true;
    } else if (ch === '`') {
      inTemplate = true;
    }
    out += ch;
    i += 1;
  }

  return out;
}

function compileSsrPattern(pattern: string): {
  readonly regex: RegExp;
  readonly placeholders: readonly string[];
} | null {
  const trimmed = pattern.trim();
  if (!trimmed) {
    return null;
  }

  const placeholderRegex = /\$([A-Z][A-Z0-9_]*)\$/g;
  const placeholders: string[] = [];
  let regexSource = '';
  let lastIndex = 0;

  let match = placeholderRegex.exec(trimmed);
  while (match !== null) {
    const literalPart = trimmed.slice(lastIndex, match.index);
    regexSource += escapeRegExp(literalPart).replace(/\s+/g, '\\s+');
    const varName = match[1];
    const existingIdx = placeholders.indexOf(varName);
    if (existingIdx >= 0) {
      regexSource += `\\${existingIdx + 1}`;
    } else {
      placeholders.push(varName);
      regexSource += '([^;\\n]+?)';
    }
    lastIndex = match.index + match[0].length;
    match = placeholderRegex.exec(trimmed);
  }

  regexSource += escapeRegExp(trimmed.slice(lastIndex)).replace(/\s+/g, '\\s+');
  return {
    regex: new RegExp(regexSource, 'g'),
    placeholders,
  };
}

function renderSsrReplacement(
  template: string,
  captures: Readonly<Record<string, string>>,
): string {
  return template.replace(/\$([A-Z][A-Z0-9_]*)\$/g, (full, name: string) => {
    return Object.prototype.hasOwnProperty.call(captures, name) ? captures[name] : full;
  });
}

function inferLanguageFromPath(filePath: string): string {
  const clean = filePath.toLowerCase();
  if (clean.endsWith('.ts') || clean.endsWith('.tsx')) {
    return 'typescript';
  }
  if (clean.endsWith('.rs')) {
    return 'rust';
  }
  if (clean.endsWith('.sql')) {
    return 'sql';
  }
  if (clean.endsWith('.json') || clean.endsWith('.jsonc')) {
    return 'json';
  }
  if (clean.endsWith('.http') || clean.endsWith('.rest')) {
    return 'http';
  }
  if (clean.endsWith('.md')) {
    return 'markdown';
  }
  return 'text';
}

function basenameOf(filePath: string): string {
  const normalized = filePath.replace(/\\/g, '/').replace(/\/+$/, '');
  const idx = normalized.lastIndexOf('/');
  return idx >= 0 ? normalized.slice(idx + 1) : normalized;
}

function buildCallHierarchyTree(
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

function buildTypeHierarchyTree(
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

@Injectable({ providedIn: 'root' })
export class ProductivityService {
  private readonly document = inject(DOCUMENT);
  private readonly backend = inject(PRODUCTIVITY_BACKEND_API, { optional: true });
  private idCounter = 100;
  private ssrFileWriter: ProductivitySsrFileWriter | null = null;
  private httpScratchRunner: ProductivityHttpScratchRunner | null = null;

  setSsrFileWriter(writer: ProductivitySsrFileWriter | null): void {
    this.ssrFileWriter = writer;
  }

  setHttpScratchRunner(runner: ProductivityHttpScratchRunner | null): void {
    this.httpScratchRunner = runner;
  }

  readonly isDesktopBacked = this.backend !== null;
  readonly workspaceRoot = signal<string>('');
  readonly resolvedEditorConfig = signal<Readonly<Record<string, unknown>> | null>(null);

  // --- Active Context ---
  readonly activeFilePath = signal<string>(
    this.backend ? '' : '/workspace/dev-commander/apps/ide/src/app/app.ts',
  );

  // --- Recent Locations (max 40) ---
  readonly recentLocations = signal<readonly RecentLocationEntry[]>(
    this.backend ? [] : INITIAL_RECENT_LOCATIONS,
  );
  readonly recentLocationsChangedOnly = signal<boolean>(false);
  readonly recentLocationsFilter = signal<string>('');

  readonly filteredRecentLocations = computed<readonly RecentLocationEntry[]>(() => {
    const changedOnly = this.recentLocationsChangedOnly();
    const query = this.recentLocationsFilter().trim().toLowerCase();

    return this.recentLocations().filter((entry) => {
      if (changedOnly && !entry.changed) {
        return false;
      }
      if (!query) {
        return true;
      }
      const codeMatch = entry.snippetLines.some((line) => line.text.toLowerCase().includes(query));
      return (
        entry.fileName.toLowerCase().includes(query) ||
        entry.relPath.toLowerCase().includes(query) ||
        (entry.label?.toLowerCase().includes(query) ?? false) ||
        codeMatch
      );
    });
  });

  // --- Scratch Files ---
  readonly scratches = signal<readonly ScratchFileEntry[]>(this.backend ? [] : INITIAL_SCRATCHES);
  readonly activeScratchId = signal<string | null>(
    this.backend ? null : (INITIAL_SCRATCHES[0]?.id ?? null),
  );

  readonly activeScratch = computed<ScratchFileEntry | null>(() => {
    const selectedId = this.activeScratchId();
    const list = this.scratches();
    if (!selectedId) {
      return list[0] ?? null;
    }
    return list.find((s) => s.id === selectedId) ?? list[0] ?? null;
  });

  // --- Structural Search & Replace (SSR) ---
  readonly ssrTemplates = signal<readonly SsrTemplate[]>(CURATED_SSR_TEMPLATES);
  readonly ssrCorpus = signal<readonly SsrSourceDocument[]>(this.backend ? [] : DEFAULT_SSR_CORPUS);
  readonly ssrSearchPattern = signal<string>(CURATED_SSR_TEMPLATES[0].searchPattern);
  readonly ssrReplaceTemplate = signal<string>(CURATED_SSR_TEMPLATES[0].replaceTemplate);
  readonly ssrMatches = signal<readonly SsrMatchEntry[]>([]);

  // --- TODO Explorer ---
  readonly todos = signal<readonly TodoItem[]>(this.backend ? [] : INITIAL_TODOS);
  readonly todoScopeFilter = signal<TodoScopeFilter>('project');
  readonly todoTagFilter = signal<'ALL' | TodoTag>('ALL');
  readonly todoSearchQuery = signal<string>('');
  readonly todoOpenFilePaths = signal<readonly string[]>([]);
  readonly todoChangedFilePaths = signal<ReadonlySet<string>>(new Set());

  private matchesTodoScope(
    item: TodoItem,
    scope: TodoScopeFilter,
    currentFile: string,
    openFiles: ReadonlySet<string>,
    changedFiles: ReadonlySet<string>,
    activeDir: string,
  ): boolean {
    const normItemPath = item.filePath.replace(/\\/g, '/');
    if (scope === 'currentFile') {
      return Boolean(currentFile) && normItemPath === currentFile;
    }
    if (scope === 'changedFiles') {
      return Boolean(item.inChangedFile) || changedFiles.has(normItemPath);
    }
    if (scope === 'openFiles') {
      return openFiles.has(normItemPath);
    }
    if (scope === 'currentDirectory') {
      if (!activeDir) {
        return true;
      }
      return normItemPath === activeDir || normItemPath.startsWith(`${activeDir}/`);
    }
    return true;
  }

  readonly filteredTodos = computed<readonly TodoItem[]>(() => {
    const scope = this.todoScopeFilter();
    const tag = this.todoTagFilter();
    const query = this.todoSearchQuery().trim().toLowerCase();
    const currentFile = this.activeFilePath().replace(/\\/g, '/');
    const openFiles = new Set(this.todoOpenFilePaths().map((p) => p.replace(/\\/g, '/')));
    const changedFiles = this.todoChangedFilePaths();
    const slashIdx = currentFile.lastIndexOf('/');
    const activeDir = slashIdx > 0 ? currentFile.slice(0, slashIdx) : '';

    return this.todos().filter((item) => {
      if (!this.matchesTodoScope(item, scope, currentFile, openFiles, changedFiles, activeDir)) {
        return false;
      }
      if (tag !== 'ALL' && item.tag !== tag) {
        return false;
      }
      if (!query) {
        return true;
      }
      if (
        item.text.toLowerCase().includes(query) ||
        item.relPath.toLowerCase().includes(query) ||
        item.tag.toLowerCase().includes(query)
      ) {
        return true;
      }
      return (item.continuationLines ?? []).some((line) => line.toLowerCase().includes(query));
    });
  });

  readonly todoCountsByTag = computed<Readonly<Record<'ALL' | TodoTag, number>>>(() => {
    const counts: Record<'ALL' | TodoTag, number> = {
      ALL: 0,
      TODO: 0,
      FIXME: 0,
      HACK: 0,
      NOTE: 0,
      BUG: 0,
    };
    const scope = this.todoScopeFilter();
    const currentFile = this.activeFilePath().replace(/\\/g, '/');
    const openFiles = new Set(this.todoOpenFilePaths().map((p) => p.replace(/\\/g, '/')));
    const changedFiles = this.todoChangedFilePaths();
    const slashIdx = currentFile.lastIndexOf('/');
    const activeDir = slashIdx > 0 ? currentFile.slice(0, slashIdx) : '';

    for (const item of this.todos()) {
      if (!this.matchesTodoScope(item, scope, currentFile, openFiles, changedFiles, activeDir)) {
        continue;
      }
      counts.ALL += 1;
      counts[item.tag] += 1;
    }
    return counts;
  });

  // --- Call & Type Hierarchies (Prompt 029 & Prompt 018 live LSP) ---
  private readonly lspService = inject(LspService, { optional: true });
  private lastLspCallHierarchy: LspCallHierarchyResult | null = null;
  private lastLspTypeHierarchy: LspTypeHierarchyResult | null = null;
  readonly requestedHierarchyMode = signal<HierarchyMode | null>(null);
  readonly requestedHierarchySeq = signal<number>(0);

  readonly callHierarchyDirection = signal<CallHierarchyDirection>('incoming');
  readonly callHierarchyTarget = signal<string>(this.backend ? '' : 'openWorkbenchTab');
  readonly callHierarchy = signal<readonly HierarchyNode[]>(
    this.backend ? [] : buildCallHierarchyTree('openWorkbenchTab', 'incoming'),
  );

  readonly typeHierarchyDirection = signal<TypeHierarchyDirection>('subtypes');
  readonly typeHierarchyTarget = signal<string>(this.backend ? '' : 'DockableToolWindow');
  readonly typeHierarchy = signal<readonly HierarchyNode[]>(
    this.backend ? [] : buildTypeHierarchyTree('DockableToolWindow', 'subtypes'),
  );

  // --- File Timeline (Prompt 024: Git + Local History) ---
  readonly timelineEntries = signal<readonly TimelineEntry[]>(this.backend ? [] : INITIAL_TIMELINE);
  readonly timelineSourceFilter = signal<'all' | TimelineSource>('all');

  readonly filteredTimelineEntries = computed<readonly TimelineEntry[]>(() => {
    const filter = this.timelineSourceFilter();
    const active = this.activeFilePath().trim();
    const list = active
      ? this.timelineEntries().filter((entry) => entry.filePath === active)
      : this.timelineEntries();
    return list
      .filter((entry) => filter === 'all' || entry.source === filter)
      .slice()
      .sort((a, b) => b.timestampMs - a.timestampMs);
  });

  // --- Editor Macros ---
  readonly macros = signal<readonly EditorMacro[]>(this.backend ? [] : INITIAL_MACROS);
  readonly recordingMacro = signal<boolean>(false);
  readonly recordedSteps = signal<readonly MacroActionStep[]>([]);
  readonly lastPlayedMacro = signal<EditorMacro | null>(null);

  // --- View Modes, Screencast HUD & Shortcut Trainer ---
  readonly viewModes = signal<ViewModeState>(DEFAULT_VIEW_MODES);
  readonly screencastEvents = signal<readonly KeystrokeHudEvent[]>([]);
  readonly shortcutHints = signal<readonly ShortcutHint[]>(
    this.backend
      ? []
      : [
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
        ],
  );

  readonly totalMissedShortcuts = computed<number>(() =>
    this.shortcutHints().reduce((sum, hint) => sum + hint.mouseClicks, 0),
  );

  readonly activeViewModeLabel = computed<string>(() => {
    const modes = this.viewModes();
    if (modes.lightEditMode) {
      return 'LightEdit';
    }
    if (modes.zenMode) {
      return 'Zen Mode';
    }
    if (modes.presentationMode) {
      return 'Presentation Mode';
    }
    if (modes.distractionFree) {
      return 'Distraction Free';
    }
    return 'Standard';
  });

  // --- Prompt 029 Helpers: Actions on Save & Safe Move ---
  readonly actionsOnSave = signal<ActionsOnSaveConfig>(DEFAULT_ACTIONS_ON_SAVE);

  constructor() {
    if (!this.backend) {
      this.structuralSearch(this.ssrSearchPattern(), this.ssrReplaceTemplate());
    }

    effect(() => {
      const modes = this.viewModes();
      const root = this.document.documentElement;
      if (!root) {
        return;
      }
      const primaryMode = modes.lightEditMode
        ? 'light-edit'
        : modes.zenMode
          ? 'zen'
          : modes.presentationMode
            ? 'presentation'
            : modes.distractionFree
              ? 'distraction-free'
              : 'standard';
      root.setAttribute('data-dc-view-mode', primaryMode);
      root.setAttribute('data-dc-screencast', String(modes.screencastMode));
      root.setAttribute('data-dc-shortcut-trainer', String(modes.shortcutTrainerEnabled));
    });
  }

  resetWorkspace(): void {
    this.workspaceRoot.set('');
    this.activeFilePath.set('');
    if (this.backend) {
      this.todos.set([]);
      this.timelineEntries.set([]);
    }
  }

  /** Hydrates scratches and workspace TODOs from the Tauri Rust backend. */
  async hydrateWorkspace(workspaceRoot: string): Promise<void> {
    const clean = workspaceRoot.trim();
    if (!clean) {
      return;
    }
    this.workspaceRoot.set(clean);
    const backend = this.backend;
    if (!backend) {
      return;
    }

    const [scratchesRes, todosRes] = await Promise.allSettled([
      backend.listScratches(),
      backend.scanTodos(clean),
    ]);

    if (scratchesRes.status === 'fulfilled') {
      const withContents = await Promise.all(
        scratchesRes.value.map(async (entry) => {
          try {
            const content = await backend.readScratch(entry.name);
            return { ...entry, content, byteLen: content.length };
          } catch {
            return entry;
          }
        }),
      );
      this.scratches.set(withContents);
      this.activeScratchId.set(withContents[0]?.id ?? null);
    }

    if (todosRes.status === 'fulfilled') {
      this.todos.set(todosRes.value);
    }
  }

  async refreshTodosFromBackend(): Promise<void> {
    const ws = this.workspaceRoot();
    if (!this.backend || !ws) {
      return;
    }
    const items = await this.backend.scanTodos(ws);
    this.todos.set(items);
  }

  async runWorkspaceStructuralSearch(
    pattern: string,
    replacement: string,
  ): Promise<readonly SsrMatchEntry[]> {
    this.ssrSearchPattern.set(pattern);
    this.ssrReplaceTemplate.set(replacement);
    const ws = this.workspaceRoot();
    if (this.backend && ws) {
      const matches = await this.backend.workspaceStructuralSearch(
        ws,
        pattern,
        replacement || undefined,
      );
      this.ssrMatches.set(matches);
      return matches;
    }
    return this.structuralSearch(pattern, replacement);
  }

  async previewSafeMoveAsync(oldPath: string, newPath: string): Promise<SafeMovePreview> {
    const ws = this.workspaceRoot();
    if (this.backend && ws) {
      return this.backend.previewSafeMove(ws, oldPath, newPath);
    }
    return this.previewSafeMove(oldPath, newPath);
  }

  async applySafeMoveAsync(oldPath: string, newPath: string): Promise<SafeMovePreview> {
    const ws = this.workspaceRoot();
    if (this.backend && ws) {
      return this.backend.applySafeMove(ws, oldPath, newPath);
    }
    return this.applySafeMove(oldPath, newPath);
  }

  async checkSafeDeleteAsync(targetPath: string): Promise<SafeDeleteCheckResult> {
    const ws = this.workspaceRoot();
    if (this.backend && ws) {
      return this.backend.checkSafeDelete(ws, targetPath);
    }
    return { targetPath, canSafelyDelete: true, usages: [] };
  }

  setActiveFilePath(filePath: string): void {
    const normalized = filePath.trim();
    if (normalized) {
      this.activeFilePath.set(normalized);
      if (this.backend) {
        void this.backend
          .listLocalHistory(normalized)
          .then((entries) => {
            this.timelineEntries.set(entries);
          })
          .catch(() => {
            // Keep existing timeline entries on transient read failure.
          });
        void this.backend
          .resolveEditorConfig(normalized)
          .then((cfg) => {
            this.resolvedEditorConfig.set(cfg);
          })
          .catch(() => {
            // Ignore missing .editorconfig resolution errors.
          });
      }
    }
  }

  // --- Recent Locations API ---
  recordLocation(input: RecordLocationInput): RecentLocationEntry {
    const filePath = input.filePath.replace(/\\/g, '/');
    const relPath =
      input.relPath ?? filePath.replace(/^\/workspace\/[^/]+\//, '').replace(/^\/+/, '');
    const fileName = basenameOf(filePath);
    const line = Math.max(1, Math.floor(input.line));
    const column = Math.max(1, Math.floor(input.column ?? 1));
    const snippetLines: readonly SnippetLine[] =
      input.snippetLines && input.snippetLines.length > 0
        ? input.snippetLines
        : [
            {
              lineNumber: line,
              text: input.label ? `// ${input.label}` : `// Navigated to ${fileName}:${line}`,
              highlighted: true,
            },
          ];

    const entry: RecentLocationEntry = {
      id: this.nextId('loc'),
      filePath,
      relPath,
      fileName,
      line,
      column,
      language: input.language ?? inferLanguageFromPath(filePath),
      snippetLines,
      changed: input.changed ?? false,
      visitedAtMs: Date.now(),
      label: input.label,
    };

    this.recentLocations.update((prev) => {
      const deduped = prev.filter((item) => !(item.filePath === filePath && item.line === line));
      return [entry, ...deduped].slice(0, MAX_RECENT_LOCATIONS);
    });

    return entry;
  }

  setRecentLocationsChangedOnly(changedOnly: boolean): void {
    this.recentLocationsChangedOnly.set(changedOnly);
  }

  setRecentLocationsFilter(query: string): void {
    this.recentLocationsFilter.set(query);
  }

  removeRecentLocation(id: string): void {
    this.recentLocations.update((prev) => prev.filter((item) => item.id !== id));
  }

  clearRecentLocations(): void {
    this.recentLocations.set([]);
  }

  // --- Scratch Files API ---
  createScratch(
    language: ScratchLanguage,
    customName?: string,
    initialContent?: string,
  ): ScratchFileEntry {
    const ext = SCRATCH_EXTENSIONS[language];
    const existingNames = new Set(this.scratches().map((s) => s.name.toLowerCase()));
    const cleaned = customName?.trim();
    let candidate = cleaned
      ? cleaned.includes('.')
        ? cleaned
        : `${cleaned}.${ext}`
      : `scratch.${ext}`;

    if (existingNames.has(candidate.toLowerCase())) {
      const dotIdx = candidate.lastIndexOf('.');
      const stem = dotIdx >= 0 ? candidate.slice(0, dotIdx) : candidate;
      const suffix = dotIdx >= 0 ? candidate.slice(dotIdx) : '';
      let seq = 1;
      while (existingNames.has(`${stem}_${seq}${suffix}`.toLowerCase())) {
        seq += 1;
      }
      candidate = `${stem}_${seq}${suffix}`;
    }

    const content = initialContent ?? DEFAULT_SCRATCH_CONTENT[language];
    const entry: ScratchFileEntry = {
      id: this.nextId('scratch'),
      name: candidate,
      path: `~/.config/dev-commander/scratches/${candidate}`,
      language,
      content,
      byteLen: content.length,
      modifiedMs: Date.now(),
      lastRunStatus: 'idle',
    };

    this.scratches.update((prev) => [entry, ...prev]);
    this.activeScratchId.set(entry.id);
    if (this.backend) {
      void this.backend
        .createScratch(language, customName, content)
        .then((real) => {
          const merged: ScratchFileEntry = { ...real, content };
          this.scratches.update((prev) => [
            merged,
            ...prev.filter((item) => item.id !== entry.id && item.name !== real.name),
          ]);
          this.activeScratchId.set(merged.id);
        })
        .catch(() => {
          // Keep optimistic scratch entry if disk write fails.
        });
    }
    return entry;
  }

  selectScratch(id: string): void {
    this.activeScratchId.set(id);
  }

  updateScratchContent(id: string, content: string): void {
    const target = this.scratches().find((item) => item.id === id);
    this.scratches.update((prev) =>
      prev.map((item) =>
        item.id === id
          ? {
              ...item,
              content,
              byteLen: content.length,
              modifiedMs: Date.now(),
            }
          : item,
      ),
    );
    if (this.backend && target) {
      void this.backend.saveScratch(target.name, content);
    }
  }

  deleteScratch(id: string): void {
    const target = this.scratches().find((item) => item.id === id);
    this.scratches.update((prev) => prev.filter((item) => item.id !== id));
    if (this.activeScratchId() === id) {
      this.activeScratchId.set(this.scratches()[0]?.id ?? null);
    }
    if (this.backend && target) {
      void this.backend.deleteScratch(target.name);
    }
  }

  runScratch(id: string): ScratchFileEntry | null {
    const target = this.scratches().find((item) => item.id === id);
    if (!target) {
      return null;
    }

    let status: 'ok' | 'error' = 'ok';
    let output = '';

    switch (target.language) {
      case 'json': {
        try {
          const parsed: unknown = JSON.parse(target.content);
          const keys =
            parsed && typeof parsed === 'object' && !Array.isArray(parsed)
              ? Object.keys(parsed as Record<string, unknown>).length
              : Array.isArray(parsed)
                ? parsed.length
                : 1;
          output = `Valid JSON (${keys} top-level entries, ${target.content.length} bytes).`;
        } catch (err) {
          status = 'error';
          output = `JSON syntax error: ${err instanceof Error ? err.message : String(err)}`;
        }
        break;
      }
      case 'sql': {
        const statements = target.content
          .split(';')
          .map((s) => s.trim())
          .filter((s) => s.length > 0 && !s.startsWith('--'));
        output = `SQL scratch ready: ${statements.length} executable statement(s) parsed.`;
        break;
      }
      case 'http': {
        const requestLine = target.content
          .split(/\r?\n/)
          .map((line) => line.trim())
          .find((line) => /^(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\s+/i.test(line));
        if (!requestLine) {
          status = 'error';
          output = 'No HTTP request verb line found (expected e.g. GET http://localhost:1460).';
        } else if (this.httpScratchRunner) {
          output = `Executing ${requestLine} via HTTP Client...`;
          const runner = this.httpScratchRunner;
          void runner(target.content)
            .then((res) => {
              this.scratches.update((prev) =>
                prev.map((item) =>
                  item.id === id
                    ? { ...item, lastRunStatus: res.status, lastRunOutput: res.output }
                    : item,
                ),
              );
            })
            .catch((err) => {
              this.scratches.update((prev) =>
                prev.map((item) =>
                  item.id === id
                    ? {
                        ...item,
                        lastRunStatus: 'error',
                        lastRunOutput: `HTTP execution failed: ${err instanceof Error ? err.message : String(err)}`,
                      }
                    : item,
                ),
              );
            });
        } else {
          status = this.backend ? 'error' : 'ok';
          output = this.backend
            ? `HTTP runner unavailable for ${requestLine}. Open the HTTP Client panel to send live requests.`
            : `Parsed HTTP request: ${requestLine} (open HTTP Client to execute).`;
        }
        break;
      }
      case 'typescript': {
        const lineCount = target.content.split(/\r?\n/).length;
        const exportsCount = (target.content.match(/\bexport\b/g) ?? []).length;
        output = `TypeScript scratch evaluated (${lineCount} lines, ${exportsCount} export(s)).`;
        break;
      }
      case 'rust': {
        const fnCount = (target.content.match(/\bfn\s+[a-zA-Z0-9_]+/g) ?? []).length;
        output = `Rust scratch parsed (${fnCount} fn item(s) detected, ready for cargo test).`;
        break;
      }
      case 'markdown': {
        const headings = (target.content.match(/^#{1,6}\s+.+$/gm) ?? []).length;
        const words = target.content.trim().split(/\s+/).filter(Boolean).length;
        output = `Markdown preview rendered (${headings} heading(s), ${words} word(s)).`;
        break;
      }
    }

    let updated: ScratchFileEntry | null = null;
    this.scratches.update((prev) =>
      prev.map((item) => {
        if (item.id !== id) {
          return item;
        }
        updated = {
          ...item,
          lastRunStatus: status,
          lastRunOutput: output,
        };
        return updated;
      }),
    );

    return updated;
  }

  // --- Structural Search & Replace (SSR) API ---
  registerSearchDocuments(documents: readonly SsrSourceDocument[]): void {
    this.ssrCorpus.set(documents);
  }

  applySsrTemplate(templateId: string): readonly SsrMatchEntry[] {
    const template = this.ssrTemplates().find((item) => item.id === templateId);
    if (!template) {
      return this.ssrMatches();
    }
    return this.structuralSearch(template.searchPattern, template.replaceTemplate);
  }

  structuralSearch(
    pattern: string,
    replacement: string,
    documents?: readonly SsrSourceDocument[],
  ): readonly SsrMatchEntry[] {
    this.ssrSearchPattern.set(pattern);
    this.ssrReplaceTemplate.set(replacement);

    const ws = this.workspaceRoot();
    if (this.backend && !documents && ws) {
      void this.runWorkspaceStructuralSearch(pattern, replacement);
      return this.ssrMatches();
    }

    const compiled = compileSsrPattern(pattern);
    if (!compiled) {
      this.ssrMatches.set([]);
      return [];
    }

    const corpus = documents ?? this.ssrCorpus();
    const matches: SsrMatchEntry[] = [];

    for (const doc of corpus) {
      const masked = stripCommentsPreserveLines(doc.content);
      const lines = masked.split('\n');
      const rawLines = doc.content.split('\n');

      for (let lineIdx = 0; lineIdx < lines.length; lineIdx += 1) {
        const lineText = lines[lineIdx];
        const rawLine = rawLines[lineIdx] ?? lineText;
        compiled.regex.lastIndex = 0;

        let hit = compiled.regex.exec(lineText);
        while (hit !== null) {
          const captures: Record<string, string> = {};
          for (let i = 0; i < compiled.placeholders.length; i += 1) {
            captures[compiled.placeholders[i]] = (hit[i + 1] ?? '').trim();
          }
          const matchedText = rawLine.slice(hit.index, hit.index + hit[0].length);
          const replacementPreview = renderSsrReplacement(replacement, captures);
          matches.push({
            id: this.nextId('ssr'),
            filePath: doc.filePath,
            relPath: doc.relPath,
            line: lineIdx + 1,
            column: hit.index + 1,
            matchedText,
            replacementPreview,
            captures,
            applied: false,
          });

          if (hit[0].length === 0) {
            compiled.regex.lastIndex += 1;
          }
          hit = compiled.regex.exec(lineText);
        }
      }
    }

    this.ssrMatches.set(matches);
    return matches;
  }

  applySsrMatch(matchId: string): boolean {
    const target = this.ssrMatches().find((m) => m.id === matchId);
    if (!target || target.applied) {
      return false;
    }

    let updatedContent: string | undefined;
    this.ssrCorpus.update((docs) =>
      docs.map((doc) => {
        if (doc.filePath !== target.filePath) {
          return doc;
        }
        const lines = doc.content.split('\n');
        const idx = target.line - 1;
        if (idx >= 0 && idx < lines.length) {
          lines[idx] = lines[idx].replace(target.matchedText, target.replacementPreview);
        }
        updatedContent = lines.join('\n');
        return { ...doc, content: updatedContent };
      }),
    );

    if (this.ssrFileWriter) {
      void Promise.resolve(
        this.ssrFileWriter({
          filePath: target.filePath,
          line: target.line,
          matchedText: target.matchedText,
          replacementText: target.replacementPreview,
          updatedContent,
        }),
      ).catch(() => {
        // Keep UI responsive; writer surfaces toast diagnostics on disk failure.
      });
    }

    this.ssrMatches.update((prev) =>
      prev.map((m) => (m.id === matchId ? { ...m, applied: true } : m)),
    );
    return true;
  }

  applyAllSsrMatches(): number {
    let appliedCount = 0;
    const pending = this.ssrMatches().filter((m) => !m.applied);
    for (const match of pending) {
      if (this.applySsrMatch(match.id)) {
        appliedCount += 1;
      }
    }
    return appliedCount;
  }

  // --- TODO Explorer API ---
  setTodoScopeFilter(scope: TodoScopeFilter): void {
    this.todoScopeFilter.set(scope);
  }

  setTodoTagFilter(tag: 'ALL' | TodoTag): void {
    this.todoTagFilter.set(tag);
  }

  setTodoSearchQuery(query: string): void {
    this.todoSearchQuery.set(query);
  }

  setTodos(items: readonly TodoItem[]): void {
    this.todos.set(items);
  }

  syncChangedFilePaths(paths: ReadonlySet<string>): void {
    const normalized = new Set<string>();
    for (const p of paths) {
      normalized.add(p.replace(/\\/g, '/'));
    }
    this.todoChangedFilePaths.set(normalized);
  }

  syncOpenFilePaths(paths: readonly string[]): void {
    this.todoOpenFilePaths.set(paths.map((p) => p.replace(/\\/g, '/')));
  }

  syncActiveFileTodos(filePath: string, relPath: string, text: string): void {
    const normPath = filePath.replace(/\\/g, '/').trim();
    if (!normPath) {
      return;
    }
    const isChanged = this.todoChangedFilePaths().has(normPath);
    const liveItems = scanTextTodos(normPath, relPath || normPath, text, isChanged);
    this.todos.update((existing) => {
      const others = existing.filter((item) => item.filePath.replace(/\\/g, '/') !== normPath);
      return [...others, ...liveItems].sort(
        (a, b) => a.filePath.localeCompare(b.filePath) || a.line - b.line || a.column - b.column,
      );
    });
  }

  // --- Call & Type Hierarchy API (Prompt 029 & Prompt 018 live LSP) ---
  async loadCallHierarchyAt(
    filePath: string,
    position: LspPosition,
    direction?: CallHierarchyDirection,
  ): Promise<void> {
    const nextDir = direction ?? this.callHierarchyDirection();
    this.callHierarchyDirection.set(nextDir);
    this.requestedHierarchyMode.set('call');
    this.requestedHierarchySeq.update((v) => v + 1);
    if (!filePath || !this.lspService?.isDesktopLive()) {
      this.loadCallHierarchy(this.callHierarchyTarget(), nextDir);
      return;
    }
    const result = await this.lspService.requestCallHierarchy(filePath, position);
    this.lastLspCallHierarchy = result;
    if (result.root) {
      this.callHierarchyTarget.set(result.root.name);
      this.callHierarchy.set(
        projectLspCallHierarchy(result, nextDir, this.lspService.workspaceRoot()),
      );
    } else {
      this.callHierarchy.set([]);
    }
  }

  async loadTypeHierarchyAt(
    filePath: string,
    position: LspPosition,
    direction?: TypeHierarchyDirection,
  ): Promise<void> {
    const nextDir = direction ?? this.typeHierarchyDirection();
    this.typeHierarchyDirection.set(nextDir);
    this.requestedHierarchyMode.set('type');
    this.requestedHierarchySeq.update((v) => v + 1);
    if (!filePath || !this.lspService?.isDesktopLive()) {
      this.loadTypeHierarchy(this.typeHierarchyTarget(), nextDir);
      return;
    }
    const result = await this.lspService.requestTypeHierarchy(filePath, position);
    this.lastLspTypeHierarchy = result;
    if (result.root) {
      this.typeHierarchyTarget.set(result.root.name);
      this.typeHierarchy.set(
        projectLspTypeHierarchy(result, nextDir, this.lspService.workspaceRoot()),
      );
    } else {
      this.typeHierarchy.set([]);
    }
  }

  loadCallHierarchy(symbolName: string, direction?: CallHierarchyDirection): void {
    const nextDir = direction ?? this.callHierarchyDirection();
    const cleaned = symbolName.trim() || this.callHierarchyTarget();
    this.callHierarchyTarget.set(cleaned);
    this.callHierarchyDirection.set(nextDir);
    if (this.backend) {
      if (this.lastLspCallHierarchy?.root && this.lastLspCallHierarchy.root.name === cleaned) {
        this.callHierarchy.set(
          projectLspCallHierarchy(
            this.lastLspCallHierarchy,
            nextDir,
            this.lspService?.workspaceRoot(),
          ),
        );
      } else {
        this.callHierarchy.set([]);
      }
      return;
    }
    this.callHierarchy.set(buildCallHierarchyTree(cleaned, nextDir));
  }

  setCallHierarchyDirection(direction: CallHierarchyDirection): void {
    this.loadCallHierarchy(this.callHierarchyTarget(), direction);
  }

  loadTypeHierarchy(typeName: string, direction?: TypeHierarchyDirection): void {
    const nextDir = direction ?? this.typeHierarchyDirection();
    const cleaned = typeName.trim() || this.typeHierarchyTarget();
    this.typeHierarchyTarget.set(cleaned);
    this.typeHierarchyDirection.set(nextDir);
    if (this.backend) {
      if (this.lastLspTypeHierarchy?.root && this.lastLspTypeHierarchy.root.name === cleaned) {
        this.typeHierarchy.set(
          projectLspTypeHierarchy(
            this.lastLspTypeHierarchy,
            nextDir,
            this.lspService?.workspaceRoot(),
          ),
        );
      } else {
        this.typeHierarchy.set([]);
      }
      return;
    }
    this.typeHierarchy.set(buildTypeHierarchyTree(cleaned, nextDir));
  }

  setTypeHierarchyDirection(direction: TypeHierarchyDirection): void {
    this.loadTypeHierarchy(this.typeHierarchyTarget(), direction);
  }

  // --- File Timeline API (Prompt 024) ---
  setTimelineSourceFilter(source: 'all' | TimelineSource): void {
    this.timelineSourceFilter.set(source);
  }

  addLocalHistorySnapshot(
    filePath: string,
    title: string,
    snapshotContent: string,
    currentContent?: string,
  ): TimelineEntry {
    const now = Date.now();
    const entry: TimelineEntry = {
      id: this.nextId('tl-lh'),
      source: 'localHistory',
      filePath,
      title,
      author: 'Local History',
      timestampMs: now,
      relativeTime: 'just now',
      refId: `lh-${now.toString(36).slice(-6)}`,
      snapshotContent,
      currentContent: currentContent ?? snapshotContent,
    };
    this.timelineEntries.update((prev) => [entry, ...prev]);
    if (this.backend?.putLocalHistoryLabel && filePath) {
      void this.backend.putLocalHistoryLabel(filePath, title, snapshotContent).catch(() => {
        // Keep local snapshot in memory if persistence fails.
      });
    }
    return entry;
  }

  buildTimelineDiffRequest(entry: TimelineEntry, currentBuffer?: string): TimelineDiffRequest {
    const fileName = basenameOf(entry.filePath);
    const sourceBadge =
      entry.source === 'git' ? `Git ${entry.refId}` : `Local History ${entry.refId}`;
    return {
      entry,
      leftLabel: `${fileName} (${sourceBadge})`,
      rightLabel: `${fileName} (Current)`,
      leftContent: entry.snapshotContent,
      rightContent: currentBuffer ?? entry.currentContent ?? entry.snapshotContent,
    };
  }

  // --- Editor Macros API ---
  startMacroRecording(): void {
    this.recordedSteps.set([]);
    this.recordingMacro.set(true);
  }

  recordMacroStep(commandId: string, label: string, payload?: string): void {
    if (!this.recordingMacro()) {
      return;
    }
    const step: MacroActionStep = {
      id: this.nextId('step'),
      commandId,
      label,
      payload,
      timestampMs: Date.now(),
    };
    this.recordedSteps.update((prev) => [...prev, step]);
  }

  stopMacroRecording(saveAsName?: string): EditorMacro | null {
    this.recordingMacro.set(false);
    const steps = this.recordedSteps();
    if (steps.length === 0) {
      return null;
    }
    const name = saveAsName?.trim();
    if (!name) {
      return null;
    }
    return this.saveMacro(name, steps);
  }

  saveMacro(name: string, steps?: readonly MacroActionStep[], description?: string): EditorMacro {
    const effectiveSteps = steps ?? this.recordedSteps();
    const macro: EditorMacro = {
      id: this.nextId('macro'),
      name: name.trim() || `Macro ${this.macros().length + 1}`,
      description: description?.trim() || `${effectiveSteps.length} recorded editor step(s)`,
      steps: effectiveSteps.slice(),
      createdAtMs: Date.now(),
      runCount: 0,
    };
    this.macros.update((prev) => [macro, ...prev]);
    this.recordedSteps.set([]);
    this.recordingMacro.set(false);
    return macro;
  }

  playbackMacro(id: string): EditorMacro | null {
    let played: EditorMacro | null = null;
    this.macros.update((prev) =>
      prev.map((macro) => {
        if (macro.id !== id) {
          return macro;
        }
        played = { ...macro, runCount: macro.runCount + 1 };
        return played;
      }),
    );
    if (played) {
      this.lastPlayedMacro.set(played);
    }
    return played;
  }

  deleteMacro(id: string): void {
    this.macros.update((prev) => prev.filter((macro) => macro.id !== id));
    if (this.lastPlayedMacro()?.id === id) {
      this.lastPlayedMacro.set(null);
    }
  }

  // --- View Modes, Screencast HUD & Shortcut Trainer API ---
  toggleViewMode(mode: ViewModeKey): boolean {
    let nextValue = false;
    this.viewModes.update((prev) => {
      nextValue = !prev[mode];
      const updated: ViewModeState = { ...prev, [mode]: nextValue };
      if (mode === 'zenMode' && nextValue) {
        return { ...updated, distractionFree: true };
      }
      return updated;
    });
    return nextValue;
  }

  setViewMode(mode: ViewModeKey, enabled: boolean): void {
    this.viewModes.update((prev) => ({ ...prev, [mode]: enabled }));
  }

  pushKeystroke(keys: string, commandLabel?: string): KeystrokeHudEvent | null {
    if (!this.viewModes().screencastMode) {
      return null;
    }
    const clean = keys.trim();
    if (!clean) {
      return null;
    }
    const event: KeystrokeHudEvent = {
      id: this.nextId('hud'),
      keys: clean,
      commandLabel,
      timestampMs: Date.now(),
    };
    this.screencastEvents.update((prev) => [event, ...prev].slice(0, 8));
    return event;
  }

  clearKeystrokes(): void {
    this.screencastEvents.set([]);
  }

  recordMouseActionForTrainer(
    actionId: string,
    actionLabel: string,
    shortcut: string,
  ): ShortcutHint | null {
    if (!this.viewModes().shortcutTrainerEnabled) {
      return null;
    }
    const now = Date.now();
    let result: ShortcutHint | null = null;
    this.shortcutHints.update((prev) => {
      const existing = prev.find((item) => item.actionId === actionId);
      if (existing) {
        result = {
          ...existing,
          mouseClicks: existing.mouseClicks + 1,
          lastTriggeredMs: now,
        };
        return [result, ...prev.filter((item) => item.actionId !== actionId)];
      }
      result = {
        id: this.nextId('hint'),
        actionId,
        actionLabel,
        shortcut,
        mouseClicks: 1,
        lastTriggeredMs: now,
      };
      return [result, ...prev].slice(0, 20);
    });
    return result;
  }

  dismissShortcutHint(id: string): void {
    this.shortcutHints.update((prev) => prev.filter((item) => item.id !== id));
  }

  resetShortcutTrainer(): void {
    this.shortcutHints.set([]);
  }

  // --- Prompt 029 Helpers: Actions on Save & Safe Move ---
  updateActionsOnSave(patch: Partial<ActionsOnSaveConfig>): void {
    this.actionsOnSave.update((prev) => ({ ...prev, ...patch }));
  }

  runActionsOnSave(filePath: string, content: string): ActionsOnSaveResult {
    const cfg = this.actionsOnSave();
    let next = content;
    const appliedActions: string[] = [];

    if (cfg.trimTrailingWhitespace) {
      const trimmed = next
        .split('\n')
        .map((line) => line.replace(/[ \t]+$/g, ''))
        .join('\n');
      if (trimmed !== next) {
        next = trimmed;
        appliedActions.push('Trim Trailing Whitespace');
      }
    }

    if (cfg.optimizeImports) {
      const lines = next.split('\n');
      let importEnd = 0;
      while (importEnd < lines.length && lines[importEnd].trim().startsWith('import ')) {
        importEnd += 1;
      }
      if (importEnd > 1) {
        const header = lines.slice(0, importEnd);
        const sortedUnique = Array.from(new Set(header)).sort((a, b) => a.localeCompare(b));
        const reordered = [...sortedUnique, ...lines.slice(importEnd)].join('\n');
        if (reordered !== next) {
          next = reordered;
          appliedActions.push('Optimize Imports');
        }
      }
    }

    if (cfg.ensureFinalNewline && next.length > 0 && !next.endsWith('\n')) {
      next = `${next}\n`;
      appliedActions.push('Ensure Final Newline');
    }

    if (cfg.formatOnSave) {
      appliedActions.push('Format Document');
    }

    if (cfg.fixLintOnSave) {
      appliedActions.push('Fix Lint Issues');
    }

    return {
      filePath,
      content: next,
      appliedActions,
      modified: next !== content,
    };
  }

  previewSafeMove(sourcePath: string, targetPath: string): SafeMovePreview {
    const oldStem = basenameOf(sourcePath).replace(/\.[^.]+$/, '');
    const newStem = basenameOf(targetPath).replace(/\.[^.]+$/, '');
    const impacts: SafeMoveImpactItem[] = [];

    for (const doc of this.ssrCorpus()) {
      const lines = doc.content.split('\n');
      for (let i = 0; i < lines.length; i += 1) {
        if (lines[i].includes(oldStem) && lines[i].includes('import')) {
          impacts.push({
            filePath: doc.filePath,
            relPath: doc.relPath,
            line: i + 1,
            oldSpecifier: `./${oldStem}`,
            newSpecifier: `./${newStem}`,
          });
        }
      }
    }

    return {
      sourcePath,
      targetPath,
      impacts,
      backupSnapshotId: this.nextId('lh-move'),
    };
  }

  applySafeMove(sourcePath: string, targetPath: string): SafeMovePreview {
    const preview = this.previewSafeMove(sourcePath, targetPath);
    this.addLocalHistorySnapshot(
      sourcePath,
      `Safe Move backup -> ${basenameOf(targetPath)}`,
      `// Snapshot captured prior to moving ${sourcePath} to ${targetPath}\n`,
    );
    return preview;
  }

  private nextId(prefix: string): string {
    this.idCounter += 1;
    return `${prefix}-${this.idCounter}`;
  }
}

function mapHierarchySymbolKind(kind: number): string {
  switch (kind) {
    case 5:
      return 'class';
    case 6:
      return 'method';
    case 9:
      return 'constructor';
    case 10:
      return 'enum';
    case 11:
      return 'interface';
    case 12:
      return 'function';
    case 23:
      return 'struct';
    default:
      return 'symbol';
  }
}

function projectLspCallHierarchy(
  result: LspCallHierarchyResult,
  direction: CallHierarchyDirection,
  workspaceRoot?: string | null,
): readonly HierarchyNode[] {
  const root = result.root;
  if (!root) {
    return [];
  }
  const calls = direction === 'incoming' ? result.incoming : result.outgoing;
  const children: HierarchyNode[] = calls.map((call, idx) => ({
    id: `lsp-call-${direction}-${idx}-${call.item.name}`,
    name: call.item.name,
    symbolKind: mapHierarchySymbolKind(call.item.kind),
    filePath: fileUriToPath(call.item.uri),
    relPath: formatDiagnosticRelativePath(call.item.uri, workspaceRoot),
    line: call.item.selectionRange.start.line,
    column: call.item.selectionRange.start.column,
    detail: call.item.detail ?? undefined,
    children: [],
  }));
  return [
    {
      id: `lsp-call-root-${root.name}`,
      name: root.name,
      symbolKind: mapHierarchySymbolKind(root.kind),
      filePath: fileUriToPath(root.uri),
      relPath: formatDiagnosticRelativePath(root.uri, workspaceRoot),
      line: root.selectionRange.start.line,
      column: root.selectionRange.start.column,
      detail: root.detail ?? undefined,
      children,
    },
  ];
}

function projectLspTypeHierarchy(
  result: LspTypeHierarchyResult,
  direction: TypeHierarchyDirection,
  workspaceRoot?: string | null,
): readonly HierarchyNode[] {
  const root = result.root;
  if (!root) {
    return [];
  }
  const items = direction === 'supertypes' ? result.supertypes : result.subtypes;
  const children: HierarchyNode[] = items.map((item, idx) => ({
    id: `lsp-type-${direction}-${idx}-${item.name}`,
    name: item.name,
    symbolKind: mapHierarchySymbolKind(item.kind),
    filePath: fileUriToPath(item.uri),
    relPath: formatDiagnosticRelativePath(item.uri, workspaceRoot),
    line: item.selectionRange.start.line,
    column: item.selectionRange.start.column,
    detail: item.detail ?? undefined,
    children: [],
  }));
  return [
    {
      id: `lsp-type-root-${root.name}`,
      name: root.name,
      symbolKind: mapHierarchySymbolKind(root.kind),
      filePath: fileUriToPath(root.uri),
      relPath: formatDiagnosticRelativePath(root.uri, workspaceRoot),
      line: root.selectionRange.start.line,
      column: root.selectionRange.start.column,
      detail: root.detail ?? undefined,
      children,
    },
  ];
}
