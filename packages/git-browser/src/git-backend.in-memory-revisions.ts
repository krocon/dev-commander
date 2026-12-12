import type { ChangedFileEntry, GitFileAtRevision } from './git-backend.api';
import type { StoredCommitRecord, StoredWorkingFile } from './git-backend.fixtures';
import { isWithinGitPath, normalizeGitRelPath } from './git-path-scope.helper';

/** Error shape of the desktop backend for a file or revision that does not exist. */
function notFound(message: string): Error {
  return Object.assign(new Error(message), { code: 'notFound' });
}

/** A NUL character within the first 8 KiB marks content as binary, like the Rust backend. */
function looksBinary(content: string): boolean {
  return content.slice(0, 8192).includes('\u0000');
}

/**
 * Browser-fake counterpart of `GitRepo::read_file_at_revision`. `HEAD` is answered from the
 * working tree fixtures, any other revision from the commit that recorded the file.
 */
export function readFakeFileAtRevision(
  commits: readonly StoredCommitRecord[],
  workingFiles: readonly StoredWorkingFile[],
  revision: string,
  filePath: string,
): GitFileAtRevision {
  const path = normalizeGitRelPath(filePath);
  const rev = revision.trim();
  const isHead = rev === 'HEAD';
  const record = isHead
    ? commits[0]
    : commits.find((r) => r.commit.hash === rev || r.commit.shortHash === rev);
  if (!record) {
    throw notFound(`unknown Git revision: ${rev}`);
  }
  const working = isHead ? workingFiles.find((f) => f.path === path) : undefined;
  const tracked = working && working.status !== 'untracked' && working.status !== 'added';
  const stored = tracked
    ? working.headContent
    : (record.fileDiffs[path]?.right ??
      (isHead ? commits.find((r) => r.fileDiffs[path])?.fileDiffs[path]?.right : undefined));
  if (stored === undefined) {
    throw notFound(`${path} does not exist in ${rev}`);
  }
  const isBinary = looksBinary(stored);
  return {
    path,
    revision: rev,
    resolvedShortHash: record.commit.shortHash,
    content: isBinary ? '' : stored,
    isBinary,
    byteLen: new TextEncoder().encode(stored).length,
  };
}

/**
 * Browser-fake counterpart of `GitRepo::diff_path_against_rev`: the fake only knows the working
 * tree relative to `HEAD`, so every revision is answered with the local changes below `path`.
 */
export function diffFakePathAgainstRev(
  workingFiles: readonly StoredWorkingFile[],
  path: string,
  includeUntracked: boolean,
): ChangedFileEntry[] {
  return workingFiles
    .filter((file) => isWithinGitPath(file.path, path))
    .filter((file) => includeUntracked || file.status !== 'untracked')
    .map((file) => ({
      path: file.path,
      oldPath: file.oldPath,
      status: file.status,
      additions: file.status === 'untracked' ? 0 : file.workContent.split('\n').length,
      deletions: file.status === 'untracked' ? 0 : file.headContent.split('\n').length,
    }))
    .sort((a, b) => a.path.localeCompare(b.path));
}
