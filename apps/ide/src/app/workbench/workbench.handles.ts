import type { GitBrowserTab } from '@dev-commander/git-browser';
import type { GitStatusSummary } from '@dev-commander/git-browser/backend';
import type { DcIconName } from '@dev-commander/ui-kit';

export type GitBrowserTabKind = GitBrowserTab;

export interface ShellConsoleTabRef {
  readonly id: string;
  readonly title: string;
  readonly primary: { readonly sessionId: string };
  readonly secondary?: { readonly sessionId: string };
}

export interface ShellConsoleHandle {
  readonly tabs?: () => readonly ShellConsoleTabRef[];
  completeTrustRequest(trusted: boolean): Promise<boolean>;
  retryBlockedStart(): Promise<boolean>;
  openCommandTab(
    label: string,
    command: string,
    args?: readonly string[],
    cwd?: string,
  ): Promise<void>;
  openNewTabInCwd(cwd: string): Promise<void>;
  launchProfileById(profileId: string, cwd?: string): Promise<void>;
  runCommandInActiveTab(command: string, cwd?: string): Promise<void>;
}

export interface GitBrowserHandle {
  setTab(tab: GitBrowserTabKind): void;
  setWorkingPreviewMode(mode: 'diff' | 'blame'): Promise<void>;
  openNewBranchFlow(): void;
  focusBranchesPane(): void;
  openCreateTagDialog(targetHash?: string): void;
  openMergeDialog(): void;
  openResetHeadDialog(): void;
  filterByFilePath(filePath: string): void;
  openFileHistory(
    filePath: string,
    options?: { readonly startLine?: number; readonly endLine?: number },
  ): void;
  openManageRemotesDialog(): Promise<void>;
  /** Opens the commit view narrowed to a file or folder and focuses the commit message. */
  openCommitForPath(relativePath: string, isDir: boolean): void;
  /** Opens the changes of a folder with its first changed file in the diff preview. */
  openChangesForPath(relativePath: string, isDir: boolean): void;
  reloadStatus(): Promise<void>;
  /** Pushes an already-fetched Git status into the open Git Browser without re-querying. */
  applyExternalStatus?(repoPath: string, status: GitStatusSummary): void;
}

export interface GitCommitSidebarHandle {
  reloadStatus(): Promise<void>;
  applyExternalStatus(repoPath: string, status: GitStatusSummary): void;
  focusCommitMessage(): void;
}

export interface FileCompareHandle {
  nextDifference(): void;
  prevDifference(): void;
  announceCurrentDifference(): void;
}

export interface LeftToolDescriptor {
  readonly id: string;
  readonly label: string;
  readonly ariaLabel: string;
  readonly tooltip: string;
  readonly icon: DcIconName;
}

export interface BottomToolDescriptor {
  readonly id: string;
  readonly label: string;
  readonly icon: DcIconName;
}

export type EditorWorkspacePanelKind =
  'git' | 'compare' | 'web-studio' | 'profiler' | 'remote' | 'arch' | 'agent-sessions';
