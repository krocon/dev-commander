import { InjectionToken } from '@angular/core';

export type DirectoryMark =
  'sourcesRoot' | 'testSourcesRoot' | 'resources' | 'excluded' | 'libraryRoot';

export type FileKind =
  | 'directory'
  | 'typeScript'
  | 'javaScript'
  | 'angular'
  | 'rust'
  | 'cargo'
  | 'sql'
  | 'json'
  | 'xml'
  | 'html'
  | 'css'
  | 'markdown'
  | 'docker'
  | 'git'
  | 'yaml'
  | 'shell'
  | 'binary'
  | 'text';

export type GitFileStatus =
  'clean' | 'modified' | 'added' | 'untracked' | 'ignored' | 'conflict' | 'deleted' | 'renamed';

/** One changed file of a repository working tree (repository-relative path). */
export interface GitWorkingTreeEntry {
  readonly path: string;
  readonly status: Exclude<GitFileStatus, 'conflict' | 'clean' | 'ignored'> | 'conflicted';
  readonly staged: boolean;
  readonly unstaged: boolean;
}

/** Git status of a file, or the aggregate of everything below a folder. */
export interface GitPathSummary {
  readonly status: GitFileStatus;
  readonly hasStagedChanges: boolean;
  readonly hasUnstagedChanges: boolean;
  readonly hasUntrackedChanges: boolean;
}

/** Git facts about one absolute path, as needed by the Git context menu and its actions. */
export interface GitPathContext extends GitPathSummary {
  readonly isGitRepo: boolean;
  readonly isRepoRoot: boolean;
  /** Path relative to the repository root, empty for the root itself. */
  readonly relativePath: string;
  /** Changed files at or below the path (repository-relative). */
  readonly affectedPaths: readonly string[];
  /** Repository facts (stash, remotes, hosting) cached from the last context summary. */
  readonly repo: GitRepoFacts;
}

/** Repository-wide facts for the `Git >` menu, cached per project root. */
export interface GitRepoFacts {
  readonly stashCount: number;
  readonly remoteCount: number;
  readonly hostingProvider: 'github' | 'gitlab' | null;
  /** `HEAD` points at a commit (false in a repository without commits). */
  readonly hasCommits: boolean;
  /** An open editor buffer inside the repository has unsaved changes. */
  readonly hasDirtyBuffers: boolean;
  /** Any local change in the repository: working tree changes or unsaved editor buffers. */
  readonly hasLocalChanges: boolean;
}

export type HistoryAction =
  | 'save'
  | 'rename'
  | 'delete'
  | 'batchReplace'
  | 'label'
  | 'externalChange'
  | 'revert'
  | 'create'
  | 'vcsUpdate';

export type FsChangeKind = 'created' | 'modified' | 'removed' | 'renamed';

export interface ProjectMetadata {
  readonly id: string;
  readonly name: string;
  readonly rootPath: string;
  readonly monogram: string;
  readonly accentColor: string;
  readonly marks: Readonly<Record<string, DirectoryMark>>;
}

export interface WorkspaceState {
  readonly openProjects: readonly ProjectMetadata[];
  readonly activeProjectId: string | null;
  readonly recentProjects: readonly ProjectMetadata[];
}

export interface ProjectTreeNode {
  readonly name: string;
  readonly path: string;
  readonly relativePath: string;
  readonly isDir: boolean;
  readonly isSymlink: boolean;
  readonly size: number;
  readonly fileKind: FileKind;
  readonly extension: string | null;
  readonly isHidden: boolean;
  readonly isIgnored: boolean;
  readonly isExcluded: boolean;
  readonly directoryMark: DirectoryMark | null;
  readonly hasChildren: boolean;
}

export interface DeleteResult {
  readonly deletedPath: string;
  readonly permanent: boolean;
  readonly trashPath?: string;
}

export interface FsChangeEvent {
  readonly path: string;
  readonly kind: FsChangeKind;
}

export interface HistorySnapshot {
  readonly id: string;
  readonly filePath: string;
  readonly timestampMs: number;
  readonly action: HistoryAction;
  readonly label?: string;
  readonly sha256: string;
  readonly byteLen: number;
}

export interface FileBadgeDescriptor {
  readonly label: string;
  readonly variant: string;
}

export interface FlatTreeRow {
  readonly id: string;
  readonly projectId: string;
  readonly projectRoot: string;
  readonly node: ProjectTreeNode;
  readonly depth: number;
  readonly expanded: boolean;
  readonly loading: boolean;
  readonly gitStatus: GitFileStatus;
  readonly badge: FileBadgeDescriptor;
}

export type ProjectExplorerActionKind =
  | 'findInFiles'
  | 'compareWith'
  | 'copyPath'
  | 'openInFinder'
  | 'openInAssociatedApp'
  | 'openPathPopup'
  | 'openInTerminal'
  | 'openInExternalTerminal'
  | 'openInRightSplit'
  | 'openInNewWindow'
  | 'openInBrowser'
  | 'runFile'
  | 'runHtmlServer'
  | 'showNpmScripts'
  | 'gitHistory'
  | 'gitAdd'
  | 'gitCommit'
  | 'gitBlame'
  | 'gitShowDiff'
  | 'gitCompareWithRevision'
  | 'gitCompareWithBranch'
  | 'gitShowCurrentRevision'
  | 'gitRollback'
  | 'gitAddToGitignore'
  | 'gitRemoveFromGitignore'
  /** A command of the `Git >` groups 3 to 7; the command name travels as `payload`. */
  | 'gitCommand'
  | 'localHistoryShow'
  | 'localHistoryProject'
  | 'localHistoryRecentChanges'
  | 'localHistoryPutLabel'
  | 'closeProject'
  | 'closeOtherProjects'
  | 'closeAllProjects';

export interface ProjectExplorerActionEvent {
  readonly kind: ProjectExplorerActionKind;
  readonly projectId: string;
  readonly node: ProjectTreeNode;
  readonly payload?: string;
}

export interface WorkspaceBackendApi {
  readonly isBrowserFake?: boolean;
  loadWorkspaceState(): Promise<WorkspaceState>;
  openProject(rootPath: string): Promise<ProjectMetadata>;
  attachProject(rootPath: string): Promise<ProjectMetadata>;
  closeProject(projectId: string): Promise<boolean>;
  closeOtherProjects(keepProjectId: string): Promise<number>;
  closeAllProjects(): Promise<number>;
  renameProject(projectId: string, newName: string): Promise<ProjectMetadata>;
  removeRecentProject(projectId: string): Promise<WorkspaceState>;
  clearRecentProjects(): Promise<WorkspaceState>;
  pruneMissingRecentProjects(): Promise<WorkspaceState>;
  markDirectory(
    projectId: string,
    relativeDir: string,
    mark: DirectoryMark | null,
  ): Promise<ProjectMetadata>;
  readDirectoryTreeNode(
    projectRoot: string,
    dirPath: string,
    marks: Readonly<Record<string, DirectoryMark>>,
  ): Promise<readonly ProjectTreeNode[]>;
  createFile(path: string, content?: string): Promise<void>;
  writeFile?(path: string, content: string): Promise<void>;
  createDirectory(path: string): Promise<void>;
  renameEntry(from: string, to: string): Promise<void>;
  copyEntry(from: string, to: string): Promise<void>;
  moveEntry(from: string, to: string): Promise<void>;
  deleteEntry(path: string, permanent: boolean): Promise<DeleteResult>;
  copyPathReference(projectRoot: string, targetPath: string, line?: number): Promise<string>;
  listHistorySnapshots(filePath: string): Promise<readonly HistorySnapshot[]>;
  listProjectHistorySnapshots?(
    projectRoot: string,
    limit?: number,
  ): Promise<readonly HistorySnapshot[]>;
  searchHistorySnapshots?(
    scopePath: string,
    query: string,
    isProjectScope: boolean,
    limit?: number,
  ): Promise<readonly HistorySnapshot[]>;
  recordHistorySnapshot?(
    filePath: string,
    content: string,
    action?: HistoryAction,
    label?: string,
  ): Promise<HistorySnapshot>;
  putHistoryLabel?(filePath: string, content: string, label: string): Promise<HistorySnapshot>;
  readHistorySnapshotContent(snapshotId: string): Promise<string>;
  restoreHistorySnapshot(snapshotId: string, targetPath: string): Promise<HistorySnapshot>;
  readCurrentFileContent?(filePath: string): Promise<string | null>;
}

export const WORKSPACE_BACKEND_API = new InjectionToken<WorkspaceBackendApi>(
  'DC_WORKSPACE_BACKEND_API',
);
