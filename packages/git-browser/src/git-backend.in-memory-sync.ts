import type {
  BranchRef,
  GitPushPreview,
  GitRemoteWebLink,
  GitRemoteWebUrlRequest,
  GitRepoContextSummary,
  MergeBranchResult,
  RemoteInfo,
  StashEntry,
} from './git-backend.api';
import type { StoredCommitRecord, StoredWorkingFile } from './git-backend.fixtures';

/** One stash of the browser fake: its list entry plus the working files it holds. */
export interface FakeStash {
  readonly entry: StashEntry;
  readonly files: StoredWorkingFile[];
}

function renumber(stashes: readonly FakeStash[]): FakeStash[] {
  return stashes.map((item, idx) => ({
    ...item,
    entry: { ...item.entry, index: idx, reference: `stash@{${idx}}` },
  }));
}

/** Browser-fake `git stash push [-u] [--keep-index]`. */
export function pushFakeStash(
  stashes: readonly FakeStash[],
  workingFiles: readonly StoredWorkingFile[],
  branch: string,
  headSubject: string,
  options: { message?: string; includeUntracked: boolean; keepIndex: boolean },
): { stashes: FakeStash[]; workingFiles: StoredWorkingFile[] } {
  const toStash = workingFiles.filter(
    (f) =>
      (options.includeUntracked || f.status !== 'untracked') &&
      !(options.keepIndex && f.staged && !f.unstaged),
  );
  if (toStash.length === 0) {
    throw new Error('No local changes to save');
  }
  const entry: StashEntry = {
    index: 0,
    reference: 'stash@{0}',
    branch,
    message: options.message?.trim() || `WIP on ${branch}: ${headSubject}`,
    timestamp: new Date().toISOString(),
  };
  const stashed = new Set(toStash.map((f) => f.path));
  return {
    stashes: renumber([{ entry, files: toStash }, ...stashes]),
    workingFiles: workingFiles.filter((f) => !stashed.has(f.path)),
  };
}

/** Browser-fake `git stash pop`: restores the files and removes the entry. */
export function popFakeStash(
  stashes: readonly FakeStash[],
  workingFiles: readonly StoredWorkingFile[],
  index: number,
): { stashes: FakeStash[]; workingFiles: StoredWorkingFile[] } {
  const found = stashes[index];
  if (!found) {
    throw new Error(`Stash entry stash@{${index}} not found`);
  }
  const existing = new Set(workingFiles.map((f) => f.path));
  const restored = found.files.filter((f) => !existing.has(f.path));
  return {
    stashes: renumber(stashes.filter((_, idx) => idx !== index)),
    workingFiles: [...restored, ...workingFiles],
  };
}

/** Unified patch of a fake stash entry, built from the stored head and working contents. */
export function fakeStashPatch(stashes: readonly FakeStash[], index: number): string {
  const found = stashes[index];
  if (!found) {
    throw Object.assign(new Error(`stash@{${index}} does not exist`), { code: 'notFound' });
  }
  if (found.files.length === 0) {
    return `stash@{${index}}: ${found.entry.message}\n`;
  }
  return found.files
    .map((f) => {
      const old = f.status === 'untracked' || f.status === 'added' ? [] : f.headContent.split('\n');
      const now = f.status === 'deleted' ? [] : f.workContent.split('\n');
      return [
        `diff --git a/${f.path} b/${f.path}`,
        `--- ${old.length ? `a/${f.path}` : '/dev/null'}`,
        `+++ ${now.length ? `b/${f.path}` : '/dev/null'}`,
        `@@ -1,${old.length} +1,${now.length} @@`,
        ...old.map((l) => `-${l}`),
        ...now.map((l) => `+${l}`),
      ].join('\n');
    })
    .join('\n');
}

/** Browser-fake push preview: the `ahead` newest commits are outgoing to `origin`. */
export function fakePushPreview(
  branches: readonly BranchRef[],
  commits: readonly StoredCommitRecord[],
  remotes: readonly RemoteInfo[],
  ahead: number,
  options?: { readonly remote?: string; readonly branch?: string; readonly limit?: number },
): GitPushPreview {
  const head = branches.find((b) => b.isHead && b.kind === 'local');
  const remote = options?.remote || remotes[0]?.name || null;
  const remoteBranch = options?.branch || head?.name || null;
  const exists = branches.some(
    (b) => b.kind === 'remote' && b.name === `${remote}/${remoteBranch}`,
  );
  const limit = options?.limit ?? 200;
  const outgoing = remote ? commits.slice(0, exists ? ahead : commits.length) : [];
  return {
    branch: head?.name ?? null,
    detached: !head,
    hasCommits: commits.length > 0,
    remote,
    remoteBranch,
    hasUpstream: exists,
    remoteBranchExists: exists,
    commits: outgoing.slice(0, limit).map((r) => r.commit),
    truncated: outgoing.length > limit,
  };
}

/** Browser-fake repository facts for the `Git >` menu. */
export function fakeContextSummary(
  branches: readonly BranchRef[],
  commits: readonly StoredCommitRecord[],
  remotes: readonly RemoteInfo[],
  stashCount: number,
  hasLocalChanges: boolean,
): GitRepoContextSummary {
  const url = remotes[0]?.fetchUrl ?? '';
  return {
    isGitRepo: true,
    branch: branches.find((b) => b.isHead && b.kind === 'local')?.name ?? null,
    headShortHash: commits[0]?.commit.shortHash ?? null,
    stashCount,
    remoteCount: remotes.length,
    hostingProvider: /github/i.test(url) ? 'gitHub' : /gitlab/i.test(url) ? 'gitLab' : null,
    hasLocalChanges,
    operationInProgress: null,
  };
}

/** Browser-fake web link: the same URL shapes as the Rust builder for an `https` remote. */
export function fakeRemoteWebUrl(
  remotes: readonly RemoteInfo[],
  headHash: string,
  upstreamBranch: string | null,
  request: GitRemoteWebUrlRequest,
): GitRemoteWebLink {
  const remote = remotes.find((r) => /github|gitlab/i.test(r.fetchUrl));
  const match = remote?.fetchUrl.match(/^https:\/\/([^/]+)\/(.+?)(?:\.git)?\/?$/);
  if (!remote || !match) {
    throw Object.assign(new Error('No GitHub or GitLab remote is configured for this repository'), {
      code: 'invalidInput',
    });
  }
  const provider = /gitlab/i.test(match[1]) ? 'gitLab' : 'gitHub';
  const repoUrl = `https://${match[1]}/${match[2]}`;
  const useBranch = !request.preferCommitSha && !!upstreamBranch;
  const gitRef = useBranch && upstreamBranch ? upstreamBranch : headHash;
  const enc = (p: string): string =>
    p
      .split('/')
      .filter(Boolean)
      .map((s) => encodeURIComponent(s))
      .join('/');
  const path = (request.relPath ?? '').replace(/^\.\/?/, '');
  const isFile = !!path && !request.isDir;
  let url = `${repoUrl}${provider === 'gitLab' ? '/-/' : '/'}${isFile ? 'blob' : 'tree'}/${enc(gitRef)}`;
  if (path) {
    url += `/${enc(path)}`;
  }
  if (isFile && request.startLine) {
    const end = request.endLine ?? request.startLine;
    url += `#L${request.startLine}`;
    if (end > request.startLine) {
      url += provider === 'gitLab' ? `-${end}` : `-L${end}`;
    }
  }
  return {
    url,
    repoUrl,
    provider,
    remote: remote.name,
    gitRef,
    refIsCommit: !useBranch,
    upstreamBranch,
  };
}

/** A merge, rebase or cherry-pick of the browser fake that went through. */
export function fakeMerged(output: string): MergeBranchResult {
  return { merged: true, hasConflicts: false, conflictingFiles: [], output };
}
