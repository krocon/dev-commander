import type { FileStatusKind, GitRollbackResult } from './git-backend.api';
import { isWithinAnyGitPath } from './git-path-scope.helper';

interface PathFile {
  readonly path: string;
  readonly status: FileStatusKind;
  readonly staged: boolean;
  readonly unstaged: boolean;
}

/** Browser-fake counterpart of `GitRepo::rollback_paths` over an in-memory working tree. */
export function rollbackInMemoryPaths<T extends PathFile>(
  files: readonly T[],
  paths: readonly string[],
  deleteUntracked: boolean,
): { readonly remaining: T[]; readonly result: GitRollbackResult } {
  const hits = files.filter((f) => isWithinAnyGitPath(f.path, paths));
  const notInHead = (f: PathFile) => f.status === 'untracked' || f.status === 'added';
  const gone = new Set(hits.filter((f) => !notInHead(f) || deleteUntracked).map((f) => f.path));
  const remaining = files
    .filter((f) => !gone.has(f.path))
    .map((f) =>
      f.status === 'added' && isWithinAnyGitPath(f.path, paths)
        ? { ...f, status: 'untracked' as const, staged: false, unstaged: true }
        : f,
    );
  return {
    remaining,
    result: {
      revertedFiles: hits.filter((f) => !notInHead(f)).map((f) => f.path),
      unstagedFiles: hits.filter((f) => f.status === 'added').map((f) => f.path),
      deletedUntracked: deleteUntracked ? hits.filter(notInHead).map((f) => f.path) : [],
    },
  };
}
