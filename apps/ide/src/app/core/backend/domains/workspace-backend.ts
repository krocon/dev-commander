import type { WorkspaceSearchOptions as RustWorkspaceSearchOptions } from '@dev-commander/tauri-adapters/ipc-types';
import {
  BookmarkEntry,
  DeleteResult,
  DirectoryMark,
  FileContextSnippet,
  FrameworkGeneratorKind,
  GeneratedFile,
  HistoryAction,
  HistorySnapshot,
  ProjectMetadata,
  ProjectTreeNode,
  ReplacePreviewItem,
  ReplaceSummary,
  RunConfiguration,
  WorkspaceBackendApi,
  WorkspaceFileEntry,
  WorkspacePackagesApi,
  WorkspacePackagesReport,
  WorkspaceSearchApi,
  WorkspaceSearchHit,
  WorkspaceSearchOptions,
  WorkspaceSearchStats,
  WorkspaceState,
} from '@dev-commander/ide-workbench/tokens';
import { createLazyBackendProxy } from '@dev-commander/ui-kit';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';
import { normalizeSlashes } from './backend-helpers';

export class TauriWorkspaceBackend implements WorkspaceBackendApi {
  readonly isBrowserFake = false;
  private lastActiveRoot = '';

  async loadWorkspaceState(): Promise<WorkspaceState> {
    const state = await invokeCommand<WorkspaceState>('load_workspace_state');
    const active =
      state.openProjects.find((p) => p.id === state.activeProjectId) ?? state.openProjects[0];
    if (active) {
      this.lastActiveRoot = active.rootPath;
    }
    return state;
  }

  async openProject(rootPath: string): Promise<ProjectMetadata> {
    const state = await invokeCommand<WorkspaceState>('open_project', {
      rootPath,
      attach: false,
    });
    const active =
      state.openProjects.find((p) => p.id === state.activeProjectId) ?? state.openProjects[0];
    if (!active) {
      throw new Error(`Failed to open project at ${rootPath}`);
    }
    this.lastActiveRoot = active.rootPath;
    return active;
  }

  async attachProject(rootPath: string): Promise<ProjectMetadata> {
    const state = await invokeCommand<WorkspaceState>('open_project', {
      rootPath,
      attach: true,
    });
    const match =
      state.openProjects.find((p) => normalizeSlashes(p.rootPath) === normalizeSlashes(rootPath)) ??
      state.openProjects[state.openProjects.length - 1];
    if (!match) {
      throw new Error(`Failed to attach project at ${rootPath}`);
    }
    this.lastActiveRoot = match.rootPath;
    return match;
  }

  async closeProject(projectId: string): Promise<boolean> {
    await invokeCommand<WorkspaceState>('close_project', { projectId });
    return true;
  }

  async closeOtherProjects(keepProjectId: string): Promise<number> {
    const before = await this.loadWorkspaceState();
    await invokeCommand<WorkspaceState>('close_other_projects', { keepProjectId });
    return Math.max(0, before.openProjects.length - 1);
  }

  async closeAllProjects(): Promise<number> {
    const before = await this.loadWorkspaceState();
    await invokeCommand<WorkspaceState>('close_all_projects');
    return before.openProjects.length;
  }

  async renameProject(projectId: string, newName: string): Promise<ProjectMetadata> {
    const state = await invokeCommand<WorkspaceState>('rename_project', { projectId, newName });
    const found = state.openProjects.find((p) => p.id === projectId) ?? state.openProjects[0];
    if (!found) {
      throw new Error(`Project ${projectId} not found`);
    }
    return found;
  }

  async removeRecentProject(projectId: string): Promise<WorkspaceState> {
    return invokeCommand<WorkspaceState>('remove_recent_project', { projectId });
  }

  async clearRecentProjects(): Promise<WorkspaceState> {
    return invokeCommand<WorkspaceState>('clear_recent_projects');
  }

  async pruneMissingRecentProjects(): Promise<WorkspaceState> {
    return invokeCommand<WorkspaceState>('prune_missing_recent_projects');
  }

  async markDirectory(
    projectId: string,
    relativeDir: string,
    mark: DirectoryMark | null,
  ): Promise<ProjectMetadata> {
    const state = await invokeCommand<WorkspaceState>('mark_directory', {
      projectId,
      relPath: relativeDir,
      mark,
    });
    const found = state.openProjects.find((p) => p.id === projectId) ?? state.openProjects[0];
    if (!found) {
      throw new Error(`Project ${projectId} not found`);
    }
    return found;
  }

  async readDirectoryTreeNode(
    projectRoot: string,
    dirPath: string,
    marks: Readonly<Record<string, DirectoryMark>>,
  ): Promise<readonly ProjectTreeNode[]> {
    this.lastActiveRoot = projectRoot;
    return invokeCommand<ProjectTreeNode[]>('read_directory_tree', {
      projectRoot,
      dirPath,
      marks,
    });
  }

  async createFile(path: string, content?: string): Promise<void> {
    await invokeCommand<void>('create_fs_entry', { path, isDir: false });
    if (content && content.length > 0) {
      await invokeCommand<void>('write_text_file', { path, content });
    }
  }

  async createDirectory(path: string): Promise<void> {
    await invokeCommand<void>('create_fs_entry', { path, isDir: true });
  }

  async renameEntry(from: string, to: string): Promise<void> {
    await invokeCommand<void>('rename_fs_entry', { from, to });
  }

  async copyEntry(from: string, to: string): Promise<void> {
    await invokeCommand<void>('copy_fs_entry', { from, to });
  }

  async moveEntry(from: string, to: string): Promise<void> {
    await invokeCommand<void>('move_fs_entry', { from, to });
  }

  async deleteEntry(path: string, permanent: boolean): Promise<DeleteResult> {
    return invokeCommand<DeleteResult>('delete_fs_entry', {
      path,
      workspaceRoot: this.lastActiveRoot || path,
      permanent,
    });
  }

  async copyPathReference(projectRoot: string, targetPath: string, line?: number): Promise<string> {
    const normRoot = normalizeSlashes(projectRoot).replace(/\/+$/, '');
    const normTarget = normalizeSlashes(targetPath);
    const rel = normTarget.startsWith(`${normRoot}/`)
      ? normTarget.slice(normRoot.length + 1)
      : normTarget;
    return line ? `${rel}:${line}` : rel;
  }

  async listHistorySnapshots(filePath: string): Promise<readonly HistorySnapshot[]> {
    return invokeCommand<HistorySnapshot[]>('list_local_history', { filePath });
  }

  async listProjectHistorySnapshots(
    projectRoot: string,
    limit = 500,
  ): Promise<readonly HistorySnapshot[]> {
    return invokeCommand<HistorySnapshot[]>('list_project_local_history', {
      projectRoot,
      limit,
    });
  }

  async searchHistorySnapshots(
    scopePath: string,
    query: string,
    isProjectScope: boolean,
    limit = 500,
  ): Promise<readonly HistorySnapshot[]> {
    return invokeCommand<HistorySnapshot[]>('search_local_history', {
      scopePath,
      query,
      isProjectScope,
      limit,
    });
  }

  async recordHistorySnapshot(
    filePath: string,
    content: string,
    action: HistoryAction = 'save',
    label?: string,
  ): Promise<HistorySnapshot> {
    return invokeCommand<HistorySnapshot>('record_local_history_snapshot', {
      filePath,
      content,
      action,
      label: label ?? null,
    });
  }

  async putHistoryLabel(
    filePath: string,
    content: string,
    label: string,
  ): Promise<HistorySnapshot> {
    return invokeCommand<HistorySnapshot>('local_history_put_label', {
      filePath,
      content,
      label,
    });
  }

  async readHistorySnapshotContent(snapshotId: string): Promise<string> {
    return invokeCommand<string>('read_history_snapshot', { snapshotId });
  }

  async restoreHistorySnapshot(snapshotId: string, targetPath: string): Promise<HistorySnapshot> {
    return invokeCommand<HistorySnapshot>('restore_local_history', { snapshotId, targetPath });
  }

  async readCurrentFileContent(filePath: string): Promise<string | null> {
    try {
      return await invokeCommand<string>('read_text_file', { path: filePath });
    } catch {
      return null;
    }
  }
}

export class TauriWorkspaceSearchBackend implements WorkspaceSearchApi {
  readonly isBrowserFake = false;

  async searchWorkspace(
    rootPath: string,
    options: WorkspaceSearchOptions,
    onHit?: (hit: WorkspaceSearchHit) => void,
    signal?: AbortSignal,
  ): Promise<WorkspaceSearchStats> {
    const files = new Set<string>();
    let count = 0;
    const channel = createIpcChannel<WorkspaceSearchHit>((hit) => {
      if (signal?.aborted) {
        return;
      }
      count += 1;
      files.add(hit.filePath);
      onHit?.(hit);
    });
    const wireOptions: RustWorkspaceSearchOptions = {
      query: options.query,
      caseSensitive: options.caseSensitive,
      wholeWord: options.wholeWord,
      regex: options.regex,
      fileMasks: [...options.fileMasks],
      scope:
        options.scope.kind === 'openFiles'
          ? { kind: 'openFiles', value: [...options.scope.value] }
          : options.scope,
      maxResults: options.maxResults,
    };
    const total = await invokeCommand<number>('workspace_search', {
      root: rootPath,
      options: wireOptions,
      onHit: channel,
    });
    return {
      totalHits: total,
      filesSearched: Math.max(files.size, count > 0 ? files.size : 0),
      filesWithHits: files.size,
      truncated: total >= options.maxResults,
      cancelled: Boolean(signal?.aborted),
    };
  }

  async previewReplaceInFiles(
    rootPath: string,
    options: WorkspaceSearchOptions,
    replacement: string,
  ): Promise<readonly ReplacePreviewItem[]> {
    const hitsByFile = new Map<string, WorkspaceSearchHit[]>();
    await this.searchWorkspace(rootPath, options, (hit) => {
      const list = hitsByFile.get(hit.filePath) ?? [];
      list.push(hit);
      hitsByFile.set(hit.filePath, list);
    });
    return Array.from(hitsByFile.entries()).map(([filePath, list]) => {
      const first = list[0];
      const before = first.lineText;
      const after = before.replace(first.matchedText, replacement);
      return {
        filePath,
        relPath: first.relPath,
        matchCount: list.length,
        sampleBefore: before,
        sampleAfter: after,
      };
    });
  }

  async replaceInFiles(
    rootPath: string,
    options: WorkspaceSearchOptions,
    replacement: string,
    selectedFiles?: readonly string[],
  ): Promise<ReplaceSummary> {
    return invokeCommand<ReplaceSummary>('workspace_replace_in_files', {
      root: rootPath,
      options,
      replacement,
      selectedFiles: selectedFiles ?? null,
    });
  }

  async listWorkspaceFiles(
    rootPath: string,
    query: string,
    limit?: number,
  ): Promise<readonly WorkspaceFileEntry[]> {
    return invokeCommand<WorkspaceFileEntry[]>('list_workspace_files', {
      root: rootPath,
      query,
      limit: limit ?? 100,
    });
  }

  async readFileContext(
    filePath: string,
    lineNumber: number,
    radius = 4,
  ): Promise<FileContextSnippet | null> {
    try {
      const text = await invokeCommand<string>('read_text_file', { path: filePath });
      const lines = text.split(/\r?\n/);
      const startLine = Math.max(1, lineNumber - radius);
      const endLine = Math.min(lines.length, lineNumber + radius);
      return {
        filePath,
        startLine,
        lines: lines.slice(startLine - 1, endLine).map((content, idx) => ({
          lineNumber: startLine + idx,
          text: content,
        })),
      };
    } catch {
      return null;
    }
  }

  async listBookmarks(): Promise<readonly BookmarkEntry[]> {
    return invokeCommand<BookmarkEntry[]>('list_bookmarks');
  }

  async toggleBookmark(
    filePath: string,
    line: number,
    description?: string,
  ): Promise<BookmarkEntry | null> {
    return invokeCommand<BookmarkEntry | null>('toggle_bookmark', {
      filePath,
      line,
      description: description ?? null,
    });
  }

  async setBookmarkMnemonic(bookmarkId: string, mnemonic: string | null): Promise<BookmarkEntry> {
    return invokeCommand<BookmarkEntry>('set_bookmark_mnemonic', { bookmarkId, mnemonic });
  }

  async setLineBookmarkMnemonic(
    filePath: string,
    line: number,
    mnemonic: string,
    description?: string,
  ): Promise<BookmarkEntry> {
    return invokeCommand<BookmarkEntry>('set_line_bookmark_mnemonic', {
      filePath,
      line,
      mnemonic,
      description: description ?? null,
    });
  }

  async updateBookmarkDescription(bookmarkId: string, description: string): Promise<BookmarkEntry> {
    return invokeCommand<BookmarkEntry>('update_bookmark_description', {
      bookmarkId,
      description,
    });
  }

  async removeBookmark(bookmarkId: string): Promise<boolean> {
    return invokeCommand<boolean>('remove_bookmark', { bookmarkId });
  }
}

export class TauriWorkspacePackagesBackend implements WorkspacePackagesApi {
  readonly isBrowserFake = false;
  async scanWorkspacePackages(workspaceRoot: string): Promise<WorkspacePackagesReport> {
    return invokeCommand<WorkspacePackagesReport>('workspace_scan_packages', { workspaceRoot });
  }

  async loadRunConfigurations(workspaceRoot: string): Promise<readonly RunConfiguration[]> {
    return invokeCommand<RunConfiguration[]>('workspace_load_run_configs', { workspaceRoot });
  }

  async saveRunConfigurations(
    workspaceRoot: string,
    configs: readonly RunConfiguration[],
  ): Promise<void> {
    await invokeCommand<void>('workspace_save_run_configs', { workspaceRoot, configs });
  }

  async previewFrameworkFiles(
    kind: FrameworkGeneratorKind,
    name: string,
    targetDir: string,
  ): Promise<readonly GeneratedFile[]> {
    return invokeCommand<GeneratedFile[]>('framework_generate_preview', {
      kind,
      name,
      targetDir,
    });
  }

  async generateFrameworkFiles(
    workspaceRoot: string,
    kind: FrameworkGeneratorKind,
    name: string,
    targetDir: string,
  ): Promise<readonly GeneratedFile[]> {
    return invokeCommand<GeneratedFile[]>('framework_write_generated_files', {
      workspaceRoot,
      kind,
      name,
      targetDir,
    });
  }

  async findLinkedFiles(filePath: string): Promise<readonly string[]> {
    return invokeCommand<string[]>('workspace_find_linked_files', { filePath });
  }
}

/**
 * Direct Tauri IPC implementation of `DockerBackendApi` backed by Rust `crates/dc-docker`
 * (live Docker/Podman CLI, streaming logs/stats/pull/build channels, and real OCI/Docker Hub/GHCR HTTP registries).
 * Never extends `BrowserDockerBackendFake` and never silently mutates fake in-memory arrays.
 */

export function createWorkspaceBackend(): WorkspaceBackendApi {
  return isDesktopRuntime()
    ? new TauriWorkspaceBackend()
    : createLazyBackendProxy<WorkspaceBackendApi>(
        () =>
          import('@dev-commander/ide-workbench/project-explorer-in-memory').then(
            (m) => new m.BrowserWorkspaceBackendFake(),
          ),
        { isBrowserFake: true },
      );
}

export function createWorkspaceSearchBackend(): WorkspaceSearchApi {
  return isDesktopRuntime()
    ? new TauriWorkspaceSearchBackend()
    : createLazyBackendProxy<WorkspaceSearchApi>(
        () =>
          import('@dev-commander/ide-workbench/search-in-memory').then(
            (m) => new m.BrowserWorkspaceSearchFake(),
          ),
        { isBrowserFake: true },
      );
}

export function createWorkspacePackagesBackend(): WorkspacePackagesApi {
  return isDesktopRuntime()
    ? new TauriWorkspacePackagesBackend()
    : createLazyBackendProxy<WorkspacePackagesApi>(
        () =>
          import('@dev-commander/ide-workbench/frameworks-in-memory').then(
            (m) => new m.BrowserWorkspacePackagesApiFake(),
          ),
        { isBrowserFake: true },
      );
}
