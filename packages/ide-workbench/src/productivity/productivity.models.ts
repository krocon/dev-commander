import { InjectionToken } from '@angular/core';
import { DcIconName, DcIconTone } from '@dev-commander/ui-kit';

export interface SnippetLine {
  readonly lineNumber: number;
  readonly text: string;
  readonly highlighted?: boolean;
}

export interface RecentLocationEntry {
  readonly id: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly fileName: string;
  readonly line: number;
  readonly column: number;
  readonly language: string;
  readonly snippetLines: readonly SnippetLine[];
  readonly changed: boolean;
  readonly visitedAtMs: number;
  readonly label?: string;
}

export interface RecordLocationInput {
  readonly filePath: string;
  readonly relPath?: string;
  readonly line: number;
  readonly column?: number;
  readonly language?: string;
  readonly snippetLines?: readonly SnippetLine[];
  readonly changed?: boolean;
  readonly label?: string;
}

export type ScratchLanguage = 'typescript' | 'json' | 'sql' | 'http' | 'rust' | 'markdown';

export interface ScratchFileEntry {
  readonly id: string;
  readonly name: string;
  readonly path: string;
  readonly language: ScratchLanguage;
  readonly content: string;
  readonly byteLen: number;
  readonly modifiedMs: number;
  readonly lastRunOutput?: string;
  readonly lastRunStatus?: 'idle' | 'ok' | 'error';
}

export interface SsrTemplate {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly language: 'typescript' | 'rust' | 'any';
  readonly searchPattern: string;
  readonly replaceTemplate: string;
}

export interface SsrMatchEntry {
  readonly id: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly column: number;
  readonly matchedText: string;
  readonly replacementPreview: string;
  readonly captures: Readonly<Record<string, string>>;
  readonly applied?: boolean;
}

export interface SsrSourceDocument {
  readonly filePath: string;
  readonly relPath: string;
  readonly content: string;
}

export type TodoTag = 'TODO' | 'FIXME' | 'HACK' | 'NOTE' | 'BUG';

export type TodoScopeFilter =
  'project' | 'currentFile' | 'changedFiles' | 'openFiles' | 'currentDirectory';

export interface TodoItem {
  readonly id: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly endLine?: number;
  readonly column: number;
  readonly tag: TodoTag;
  readonly text: string;
  readonly continuationLines?: readonly string[];
  readonly inChangedFile?: boolean;
}

export type HierarchyMode = 'call' | 'type';

export type CallHierarchyDirection = 'incoming' | 'outgoing';

export type TypeHierarchyDirection = 'supertypes' | 'subtypes';

export interface HierarchyNode {
  readonly id: string;
  readonly name: string;
  readonly containerName?: string;
  readonly symbolKind: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly column: number;
  readonly detail?: string;
  readonly children: readonly HierarchyNode[];
}

export type TimelineSource = 'git' | 'localHistory';

export interface TimelineEntry {
  readonly id: string;
  readonly source: TimelineSource;
  readonly filePath: string;
  readonly title: string;
  readonly author: string;
  readonly timestampMs: number;
  readonly relativeTime: string;
  readonly refId: string;
  readonly linesAdded?: number;
  readonly linesRemoved?: number;
  readonly snapshotContent: string;
  readonly currentContent?: string;
}

export interface TimelineDiffRequest {
  readonly entry: TimelineEntry;
  readonly leftLabel: string;
  readonly rightLabel: string;
  readonly leftContent: string;
  readonly rightContent: string;
}

export interface MacroActionStep {
  readonly id: string;
  readonly commandId: string;
  readonly label: string;
  readonly payload?: string;
  readonly timestampMs: number;
}

export interface EditorMacro {
  readonly id: string;
  readonly name: string;
  readonly description?: string;
  readonly steps: readonly MacroActionStep[];
  readonly createdAtMs: number;
  readonly runCount: number;
}

export interface ShortcutHint {
  readonly id: string;
  readonly actionId: string;
  readonly actionLabel: string;
  readonly shortcut: string;
  readonly mouseClicks: number;
  readonly lastTriggeredMs: number;
}

export interface KeystrokeHudEvent {
  readonly id: string;
  readonly keys: string;
  readonly commandLabel?: string;
  readonly timestampMs: number;
}

export interface ViewModeState {
  readonly zenMode: boolean;
  readonly distractionFree: boolean;
  readonly presentationMode: boolean;
  readonly screencastMode: boolean;
  readonly shortcutTrainerEnabled: boolean;
  readonly lightEditMode: boolean;
}

export type ViewModeKey = keyof ViewModeState;

export interface ActionsOnSaveConfig {
  readonly formatOnSave: boolean;
  readonly optimizeImports: boolean;
  readonly fixLintOnSave: boolean;
  readonly trimTrailingWhitespace: boolean;
  readonly ensureFinalNewline: boolean;
}

export interface ActionsOnSaveResult {
  readonly filePath: string;
  readonly content: string;
  readonly appliedActions: readonly string[];
  readonly modified: boolean;
}

export interface SafeMoveImpactItem {
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly oldSpecifier: string;
  readonly newSpecifier: string;
}

export interface SafeMovePreview {
  readonly sourcePath: string;
  readonly targetPath: string;
  readonly impacts: readonly SafeMoveImpactItem[];
  readonly backupSnapshotId: string;
}

export interface SwitcherToolWindowItem {
  readonly id: string;
  readonly label: string;
  readonly icon: DcIconName;
  readonly tone?: DcIconTone;
  readonly shortcut?: string;
  readonly badge?: string;
}

export interface SwitcherOpenTabItem {
  readonly id: string;
  readonly title: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly dirty?: boolean;
  readonly pinned?: boolean;
  readonly preview?: boolean;
}

export interface ProductivityNavigationTarget {
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly column: number;
  readonly reason: 'recentLocation' | 'ssr' | 'todo' | 'hierarchy' | 'scratch';
}

export type PowerToolsTab = 'scratches' | 'ssr' | 'todos' | 'hierarchy' | 'timeline' | 'macros';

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
