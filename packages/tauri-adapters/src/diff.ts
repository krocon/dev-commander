import {
  ConflictResolution,
  DEFAULT_DIR_COMPARE_OPTIONS,
  DiffBackendApi,
  DiffHunk,
  DiffOptions,
  DirCompareOptions,
  DirDiffEntry,
  DirDiffFilter,
  FileComparePair,
  FullDiffResult,
  InMemoryDiffBackend,
  MergeResult,
} from '@dev-commander/file-compare/backend';
import { invokeCommand, isDesktopRuntime } from './ipc';

function joinPath(base: string, rel: string): string {
  const cleanBase = base.replace(/\\/g, '/').replace(/\/+$/, '');
  const cleanRel = rel.replace(/\\/g, '/').replace(/^\/+/, '');
  return `${cleanBase}/${cleanRel}`;
}

export class TauriDiffBackend implements DiffBackendApi {
  readonly isDesktopLive = true;

  async computeDiff(left: string, right: string, options: DiffOptions): Promise<FullDiffResult> {
    return invokeCommand<FullDiffResult>('diff_compute', { left, right, options });
  }

  async applyHunkToLeft(left: string, right: string, hunk: DiffHunk): Promise<string> {
    return invokeCommand<string>('diff_apply_hunk_to_left', { left, right, hunk });
  }

  async applyHunkToRight(left: string, right: string, hunk: DiffHunk): Promise<string> {
    return invokeCommand<string>('diff_apply_hunk_to_right', { left, right, hunk });
  }

  async mergeThreeWay(base: string, left: string, right: string): Promise<MergeResult> {
    return invokeCommand<MergeResult>('diff_merge_three_way', { base, left, right });
  }

  async resolveConflict(
    result: MergeResult,
    chunkId: number,
    resolution: ConflictResolution,
  ): Promise<MergeResult> {
    return invokeCommand<MergeResult>('diff_resolve_conflict', { result, chunkId, resolution });
  }

  async applyNonConflicting(result: MergeResult): Promise<string> {
    return invokeCommand<string>('diff_apply_non_conflicting', { result });
  }

  async compareDirectories(
    leftDir: string,
    rightDir: string,
    useSha256: boolean,
    filter: DirDiffFilter,
    options: DirCompareOptions = DEFAULT_DIR_COMPARE_OPTIONS,
  ): Promise<DirDiffEntry[]> {
    return invokeCommand<DirDiffEntry[]>('diff_compare_directories_with_options', {
      leftDir,
      rightDir,
      useSha256,
      filter,
      options,
    });
  }

  async syncEntryLeftToRight(
    leftDir: string,
    rightDir: string,
    relPath: string,
    deleteStale = false,
  ): Promise<void> {
    await invokeCommand<void>('diff_sync_entry_with_options', {
      leftDir,
      rightDir,
      relPath,
      leftToRight: true,
      deleteStale,
    });
  }

  async syncEntryRightToLeft(
    leftDir: string,
    rightDir: string,
    relPath: string,
    deleteStale = false,
  ): Promise<void> {
    await invokeCommand<void>('diff_sync_entry_with_options', {
      leftDir,
      rightDir,
      relPath,
      leftToRight: false,
      deleteStale,
    });
  }

  async readFilePair(leftDir: string, rightDir: string, relPath: string): Promise<FileComparePair> {
    const leftPath = joinPath(leftDir, relPath);
    const rightPath = joinPath(rightDir, relPath);
    const [leftContent, rightContent] = await Promise.all([
      invokeCommand<string>('read_text_file', { path: leftPath }).catch(() => ''),
      invokeCommand<string>('read_text_file', { path: rightPath }).catch(() => ''),
    ]);
    return {
      relPath,
      leftLabel: leftPath,
      rightLabel: rightPath,
      leftContent,
      rightContent,
    };
  }

  async readTextFile(path: string): Promise<string> {
    return invokeCommand<string>('read_text_file', { path });
  }

  async saveTextFile(path: string, content: string): Promise<void> {
    await invokeCommand<void>('diff_save_text_file', { path, content });
  }
}

export function createDiffBackend(): DiffBackendApi {
  return isDesktopRuntime() ? new TauriDiffBackend() : new InMemoryDiffBackend();
}
