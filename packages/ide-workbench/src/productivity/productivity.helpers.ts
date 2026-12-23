import { LspCallHierarchyResult, LspTypeHierarchyResult } from '../lsp/lsp.models';
import { fileUriToPath, formatDiagnosticRelativePath } from '../lsp/lsp.service';
import { DEFAULT_SCRATCH_CONTENT, SCRATCH_EXTENSIONS } from './productivity.fixtures';
import {
  CallHierarchyDirection,
  EditorMacro,
  HierarchyNode,
  MacroActionStep,
  ProductivityBackendApi,
  RecentLocationEntry,
  RecordLocationInput,
  ScratchFileEntry,
  ScratchLanguage,
  ShortcutHint,
  SnippetLine,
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
import { basenameOf } from './productivity-ssr.helper';

export function inferLanguageFromPath(filePath: string): string {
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

export function filterRecentLocations(
  entries: readonly RecentLocationEntry[],
  changedOnly: boolean,
  rawQuery: string,
): readonly RecentLocationEntry[] {
  const query = rawQuery.trim().toLowerCase();
  return entries.filter((entry) => {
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
}

export function buildRecentLocationEntry(
  input: RecordLocationInput,
  id: string,
): RecentLocationEntry {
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

  return {
    id,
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
}

export function resolveUniqueScratchName(
  existingScratches: readonly ScratchFileEntry[],
  language: ScratchLanguage,
  customName?: string,
): string {
  const ext = SCRATCH_EXTENSIONS[language];
  const existingNames = new Set(existingScratches.map((s) => s.name.toLowerCase()));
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
  return candidate;
}

export function createScratchEntry(
  existingScratches: readonly ScratchFileEntry[],
  id: string,
  language: ScratchLanguage,
  customName?: string,
  initialContent?: string,
): ScratchFileEntry {
  const candidate = resolveUniqueScratchName(existingScratches, language, customName);
  const content = initialContent ?? DEFAULT_SCRATCH_CONTENT[language];
  return {
    id,
    name: candidate,
    path: `~/.config/dev-commander/scratches/${candidate}`,
    language,
    content,
    byteLen: content.length,
    modifiedMs: Date.now(),
    lastRunStatus: 'idle',
  };
}

export async function loadBackendScratchesWithContents(
  backend: ProductivityBackendApi,
  entries: readonly ScratchFileEntry[],
): Promise<readonly ScratchFileEntry[]> {
  return Promise.all(
    entries.map(async (entry) => {
      try {
        const content = await backend.readScratch(entry.name);
        return { ...entry, content, byteLen: content.length };
      } catch {
        return entry;
      }
    }),
  );
}

export interface ScratchEvaluationResult {
  readonly status: 'ok' | 'error';
  readonly output: string;
  readonly invokeHttpRunner: boolean;
}

export function evaluateScratchContent(
  target: ScratchFileEntry,
  hasBackend: boolean,
  hasHttpRunner: boolean,
): ScratchEvaluationResult {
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
        return {
          status: 'ok',
          output: `Valid JSON (${keys} top-level entries, ${target.content.length} bytes).`,
          invokeHttpRunner: false,
        };
      } catch (err) {
        return {
          status: 'error',
          output: `JSON syntax error: ${err instanceof Error ? err.message : String(err)}`,
          invokeHttpRunner: false,
        };
      }
    }
    case 'sql': {
      const statements = target.content
        .split(';')
        .map((s) => s.trim())
        .filter((s) => s.length > 0 && !s.startsWith('--'));
      return {
        status: 'ok',
        output: `SQL scratch ready: ${statements.length} executable statement(s) parsed.`,
        invokeHttpRunner: false,
      };
    }
    case 'http': {
      const requestLine = target.content
        .split(/\r?\n/)
        .map((line) => line.trim())
        .find((line) => /^(GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS)\s+/i.test(line));
      if (!requestLine) {
        return {
          status: 'error',
          output: 'No HTTP request verb line found (expected e.g. GET http://localhost:1460).',
          invokeHttpRunner: false,
        };
      }
      if (hasHttpRunner) {
        return {
          status: 'ok',
          output: `Executing ${requestLine} via HTTP Client...`,
          invokeHttpRunner: true,
        };
      }
      return {
        status: hasBackend ? 'error' : 'ok',
        output: hasBackend
          ? `HTTP runner unavailable for ${requestLine}. Open the HTTP Client panel to send live requests.`
          : `Parsed HTTP request: ${requestLine} (open HTTP Client to execute).`,
        invokeHttpRunner: false,
      };
    }
    case 'typescript': {
      const lineCount = target.content.split(/\r?\n/).length;
      const exportsCount = (target.content.match(/\bexport\b/g) ?? []).length;
      return {
        status: 'ok',
        output: `TypeScript scratch evaluated (${lineCount} lines, ${exportsCount} export(s)).`,
        invokeHttpRunner: false,
      };
    }
    case 'rust': {
      const fnCount = (target.content.match(/\bfn\s+[a-zA-Z0-9_]+/g) ?? []).length;
      return {
        status: 'ok',
        output: `Rust scratch parsed (${fnCount} fn item(s) detected, ready for cargo test).`,
        invokeHttpRunner: false,
      };
    }
    case 'markdown': {
      const headings = (target.content.match(/^#{1,6}\s+.+$/gm) ?? []).length;
      const words = target.content.trim().split(/\s+/).filter(Boolean).length;
      return {
        status: 'ok',
        output: `Markdown preview rendered (${headings} heading(s), ${words} word(s)).`,
        invokeHttpRunner: false,
      };
    }
  }
}

export function matchesTodoScope(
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

export function filterTodoItems(
  todos: readonly TodoItem[],
  scope: TodoScopeFilter,
  tag: 'ALL' | TodoTag,
  query: string,
  activeFilePath: string,
  openFilePaths: readonly string[],
  changedFiles: ReadonlySet<string>,
): readonly TodoItem[] {
  const cleanQuery = query.trim().toLowerCase();
  const currentFile = activeFilePath.replace(/\\/g, '/');
  const openFiles = new Set(openFilePaths.map((p) => p.replace(/\\/g, '/')));
  const slashIdx = currentFile.lastIndexOf('/');
  const activeDir = slashIdx > 0 ? currentFile.slice(0, slashIdx) : '';

  return todos.filter((item) => {
    if (!matchesTodoScope(item, scope, currentFile, openFiles, changedFiles, activeDir)) {
      return false;
    }
    if (tag !== 'ALL' && item.tag !== tag) {
      return false;
    }
    if (!cleanQuery) {
      return true;
    }
    if (
      item.text.toLowerCase().includes(cleanQuery) ||
      item.relPath.toLowerCase().includes(cleanQuery) ||
      item.tag.toLowerCase().includes(cleanQuery)
    ) {
      return true;
    }
    return (item.continuationLines ?? []).some((line) => line.toLowerCase().includes(cleanQuery));
  });
}

export function countTodosByTag(
  todos: readonly TodoItem[],
  scope: TodoScopeFilter,
  activeFilePath: string,
  openFilePaths: readonly string[],
  changedFiles: ReadonlySet<string>,
): Readonly<Record<'ALL' | TodoTag, number>> {
  const counts: Record<'ALL' | TodoTag, number> = {
    ALL: 0,
    TODO: 0,
    FIXME: 0,
    HACK: 0,
    NOTE: 0,
    BUG: 0,
  };
  const currentFile = activeFilePath.replace(/\\/g, '/');
  const openFiles = new Set(openFilePaths.map((p) => p.replace(/\\/g, '/')));
  const slashIdx = currentFile.lastIndexOf('/');
  const activeDir = slashIdx > 0 ? currentFile.slice(0, slashIdx) : '';

  for (const item of todos) {
    if (!matchesTodoScope(item, scope, currentFile, openFiles, changedFiles, activeDir)) {
      continue;
    }
    counts.ALL += 1;
    counts[item.tag] += 1;
  }
  return counts;
}

export function mergeActiveFileTodos(
  existing: readonly TodoItem[],
  normPath: string,
  liveItems: readonly TodoItem[],
): readonly TodoItem[] {
  const others = existing.filter((item) => item.filePath.replace(/\\/g, '/') !== normPath);
  return [...others, ...liveItems].sort(
    (a, b) => a.filePath.localeCompare(b.filePath) || a.line - b.line || a.column - b.column,
  );
}

export function filterTimelineEntries(
  entries: readonly TimelineEntry[],
  filter: 'all' | TimelineSource,
  activeFilePath: string,
): readonly TimelineEntry[] {
  const active = activeFilePath.trim();
  const list = active ? entries.filter((entry) => entry.filePath === active) : entries;
  return list
    .filter((entry) => filter === 'all' || entry.source === filter)
    .slice()
    .sort((a, b) => b.timestampMs - a.timestampMs);
}

export function createTimelineSnapshotEntry(
  id: string,
  filePath: string,
  title: string,
  snapshotContent: string,
  currentContent?: string,
): TimelineEntry {
  const now = Date.now();
  return {
    id,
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
}

export function createTimelineDiffRequest(
  entry: TimelineEntry,
  currentBuffer?: string,
): TimelineDiffRequest {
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

export function createEditorMacroEntry(
  id: string,
  name: string,
  fallbackIndex: number,
  steps: readonly MacroActionStep[],
  description?: string,
): EditorMacro {
  return {
    id,
    name: name.trim() || `Macro ${fallbackIndex}`,
    description: description?.trim() || `${steps.length} recorded editor step(s)`,
    steps: steps.slice(),
    createdAtMs: Date.now(),
    runCount: 0,
  };
}

export function resolveActiveViewModeLabel(modes: ViewModeState): string {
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
}

export function resolvePrimaryViewModeAttribute(modes: ViewModeState): string {
  if (modes.lightEditMode) {
    return 'light-edit';
  }
  if (modes.zenMode) {
    return 'zen';
  }
  if (modes.presentationMode) {
    return 'presentation';
  }
  if (modes.distractionFree) {
    return 'distraction-free';
  }
  return 'standard';
}

export function computeToggledViewMode(
  prev: ViewModeState,
  mode: ViewModeKey,
): { readonly next: ViewModeState; readonly value: boolean } {
  const value = !prev[mode];
  const updated: ViewModeState = { ...prev, [mode]: value };
  const next = mode === 'zenMode' && value ? { ...updated, distractionFree: true } : updated;
  return { next, value };
}

export function upsertShortcutHint(
  prev: readonly ShortcutHint[],
  actionId: string,
  actionLabel: string,
  shortcut: string,
  nextId: () => string,
): { readonly hints: readonly ShortcutHint[]; readonly entry: ShortcutHint } {
  const now = Date.now();
  const existing = prev.find((item) => item.actionId === actionId);
  if (existing) {
    const entry: ShortcutHint = {
      ...existing,
      mouseClicks: existing.mouseClicks + 1,
      lastTriggeredMs: now,
    };
    return {
      entry,
      hints: [entry, ...prev.filter((item) => item.actionId !== actionId)],
    };
  }
  const entry: ShortcutHint = {
    id: nextId(),
    actionId,
    actionLabel,
    shortcut,
    mouseClicks: 1,
    lastTriggeredMs: now,
  };
  return { entry, hints: [entry, ...prev].slice(0, 20) };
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

export function projectLspCallHierarchy(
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

export function projectLspTypeHierarchy(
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
