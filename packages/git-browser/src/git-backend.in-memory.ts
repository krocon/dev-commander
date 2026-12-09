import type {
  BranchKind,
  BranchRef,
  BranchTreeNode,
  CommitEntry,
  GraphEdge,
  CommitGraphRow,
  CommitFilter,
  FileStatusKind,
  WorkingTreeFile,
  GitStatusSummary,
  ChangedFileEntry,
  CommitDetail,
  MergeBranchResult,
  WorktreeInfo,
  StashEntry,
  BlameLine,
  GutterDiffHunkKind,
  GutterDiffHunk,
  RemoteInfo,
  GitFileDiffPair,
  ResetMode,
  PrMergeStrategy,
  RebaseTodoAction,
  GitHunkPatchRequest,
  GitChangelistRecord,
  GitShelvedPatchRecord,
  GitChangelistState,
  GitRebasePlanItem,
  GitInteractiveRebaseResult,
  GitPullRequestSummary,
  GitPullRequestComment,
  GitPullRequestDetail,
  GitConflictThreeWayPayload,
  GitCommitStyle,
  GitCommitMessageResult,
  GitPrDescriptionResult,
  GitExplainChangesResult,
  GitMergeSuggestionResult,
  GitBranchReviewFinding,
  GitBranchReviewResult,
  GitFileHistoryOptions,
  GitFileRevisionDiffOptions,
  GitBackendApi,
} from './git-backend.api';

import { computeGraphRows } from './git-graph.helper';
export { buildBranchTree, computeGraphRows } from './git-graph.helper';
import {
  buildInitialBranches,
  buildInitialCommits,
  buildInitialWorkingFiles,
  makeHash,
  type StoredCommitRecord,
  type StoredWorkingFile,
} from './git-backend.fixtures';
import { InMemoryChangelistStore } from './git-changelist.helper';

/**
 * Complete browser-mode and unit-test fallback implementing every `GitBackendApi` operation
 * with realistic commit graphs, branches, working tree files, worktrees, stashes, and blame data.
 */
export class InMemoryGitBackend implements GitBackendApi {
  private commits: StoredCommitRecord[] = buildInitialCommits();
  private branches: BranchRef[] = buildInitialBranches(this.commits);
  private workingFiles: StoredWorkingFile[] = buildInitialWorkingFiles();
  private worktrees: WorktreeInfo[] = [
    {
      path: '/workspace/dev-commander',
      headHash: this.commits[0].commit.hash,
      branch: 'main',
      isBare: false,
      isMain: true,
      isDetached: false,
    },
    {
      path: '/workspace/dev-commander-wt-editor',
      headHash: this.commits[2].commit.hash,
      branch: 'feat/super-editor',
      isBare: false,
      isMain: false,
      isDetached: false,
    },
  ];
  private stashes: { entry: StashEntry; files: StoredWorkingFile[] }[] = [
    {
      entry: {
        index: 0,
        reference: 'stash@{0}',
        branch: 'main',
        message: 'WIP: experiment with commit graph bezier tension',
        timestamp: '2026-12-04T16:10:00Z',
      },
      files: [],
    },
    {
      entry: {
        index: 1,
        reference: 'stash@{1}',
        branch: 'feat/super-editor',
        message: 'WIP: prototype inline blame annotations',
        timestamp: '2026-12-03T14:22:00Z',
      },
      files: [],
    },
  ];
  private remotes: RemoteInfo[] = [
    {
      name: 'origin',
      fetchUrl: 'https://github.com/krocon/dev-commander.git',
      pushUrl: 'https://github.com/krocon/dev-commander.git',
    },
  ];
  private ahead = 1;
  private behind = 0;
  private nextCommitSeq = 2000;

  async getStatus(): Promise<GitStatusSummary> {
    const head = this.branches.find((b) => b.isHead);
    return {
      branch: head?.name,
      headHash: head?.targetHash ?? this.commits[0]?.commit.hash,
      detached: !head,
      ahead: this.ahead,
      behind: this.behind,
      files: this.workingFiles.map((f) => ({
        path: f.path,
        oldPath: f.oldPath,
        status: f.status,
        staged: f.staged,
        unstaged: f.unstaged,
      })),
      hasConflicts: this.workingFiles.some((f) => f.status === 'conflicted'),
    };
  }

  async logCommits(_repoPath: string, filter: CommitFilter): Promise<readonly CommitGraphRow[]> {
    let entries = this.commits.map((r) => r.commit);

    if (filter.branch && filter.branch.trim().length > 0) {
      const target = this.branches.find((b) => b.name === filter.branch);
      if (target) {
        const reachable = this.collectReachableHashes(target.targetHash);
        entries = entries.filter((c) => reachable.has(c.hash));
      }
    }

    if (filter.author && filter.author.trim().length > 0) {
      const needle = filter.author.trim().toLowerCase();
      entries = entries.filter((c) => c.author.toLowerCase().includes(needle));
    }

    if (filter.path && filter.path.trim().length > 0) {
      const pathNeedle = filter.path.trim();
      const matchingHashes = new Set(
        this.commits
          .filter((r) => r.changedFiles.some((f) => f.path.includes(pathNeedle)))
          .map((r) => r.commit.hash),
      );
      entries = entries.filter((c) => matchingHashes.has(c.hash));
    }

    if (filter.text && filter.text.trim().length > 0) {
      const query = filter.text.trim();
      if (filter.regex) {
        try {
          const flags = filter.caseSensitive ? '' : 'i';
          const re = new RegExp(query, flags);
          entries = entries.filter(
            (c) =>
              re.test(c.subject) ||
              re.test(c.hash) ||
              re.test(c.shortHash) ||
              re.test(c.author) ||
              c.refs.some((r) => re.test(r)),
          );
        } catch {
          return [];
        }
      } else if (filter.caseSensitive) {
        entries = entries.filter(
          (c) =>
            c.subject.includes(query) ||
            c.hash.includes(query) ||
            c.shortHash.includes(query) ||
            c.author.includes(query) ||
            c.refs.some((r) => r.includes(query)),
        );
      } else {
        const needle = query.toLowerCase();
        entries = entries.filter(
          (c) =>
            c.subject.toLowerCase().includes(needle) ||
            c.hash.toLowerCase().includes(needle) ||
            c.shortHash.toLowerCase().includes(needle) ||
            c.author.toLowerCase().includes(needle) ||
            c.refs.some((r) => r.toLowerCase().includes(needle)),
        );
      }
    }

    const offset = filter.offset ?? 0;
    const sliced =
      filter.limit !== undefined
        ? entries.slice(offset, offset + filter.limit)
        : entries.slice(offset);

    return computeGraphRows(sliced);
  }

  async getCommitDetail(_repoPath: string, hash: string): Promise<CommitDetail> {
    const record = this.commits.find((r) => r.commit.hash === hash || r.commit.shortHash === hash);
    if (!record) {
      throw new Error(`Commit not found: ${hash}`);
    }
    return {
      commit: record.commit,
      authorEmail: record.authorEmail,
      body: record.body,
      changedFiles: record.changedFiles,
    };
  }

  async getCommitFileDiff(
    _repoPath: string,
    hash: string,
    filePath: string,
  ): Promise<GitFileDiffPair> {
    const record = this.commits.find((r) => r.commit.hash === hash || r.commit.shortHash === hash);
    const diff = record?.fileDiffs[filePath];
    const short = record?.commit.shortHash ?? hash.slice(0, 7);
    return {
      path: filePath,
      leftLabel: `${filePath} (${short}^)`,
      rightLabel: `${filePath} (${short})`,
      leftContent: diff?.left ?? `// ${filePath} (parent)\n`,
      rightContent: diff?.right ?? `// ${filePath} (${short})\n`,
    };
  }

  async getWorkingTreeFileDiff(_repoPath: string, filePath: string): Promise<GitFileDiffPair> {
    const found = this.workingFiles.find((f) => f.path === filePath);
    return {
      path: filePath,
      leftLabel: `${filePath} (HEAD)`,
      rightLabel: `${filePath} (Working Tree)`,
      leftContent: found?.headContent ?? '',
      rightContent: found?.workContent ?? '',
    };
  }

  async listBranchesAndTags(): Promise<readonly BranchRef[]> {
    return [...this.branches];
  }

  async checkoutBranch(_repoPath: string, name: string): Promise<void> {
    const exists = this.branches.some((b) => b.name === name);
    if (!exists) {
      throw new Error(`Branch not found: ${name}`);
    }
    this.branches = this.branches.map((b) => ({
      ...b,
      isHead: b.kind === 'local' && b.name === name,
    }));
    const head = this.branches.find((b) => b.isHead);
    if (head && this.worktrees.length > 0) {
      this.worktrees = this.worktrees.map((wt, idx) =>
        idx === 0 ? { ...wt, branch: head.name, headHash: head.targetHash } : wt,
      );
    }
  }

  async createBranch(
    _repoPath: string,
    name: string,
    startPoint?: string,
    checkout = true,
  ): Promise<void> {
    const trimmed = name.trim();
    if (!trimmed) {
      throw new Error('Branch name must not be empty');
    }
    if (this.branches.some((b) => b.kind === 'local' && b.name === trimmed)) {
      throw new Error(`Branch already exists: ${trimmed}`);
    }
    const baseBranch = startPoint
      ? this.branches.find((b) => b.name === startPoint)
      : this.branches.find((b) => b.isHead);
    const targetHash = baseBranch?.targetHash ?? this.commits[0]?.commit.hash ?? makeHash(1032);

    const next = this.branches.map((b) => (checkout ? { ...b, isHead: false } : b));
    next.push({ name: trimmed, kind: 'local', isHead: checkout, targetHash });
    this.branches = next;

    this.commits = this.commits.map((r) =>
      r.commit.hash === targetHash
        ? { ...r, commit: { ...r.commit, refs: [...r.commit.refs, trimmed] } }
        : r,
    );
  }

  async deleteBranch(_repoPath: string, name: string): Promise<void> {
    const target = this.branches.find((b) => b.kind === 'local' && b.name === name);
    if (!target) {
      throw new Error(`Local branch not found: ${name}`);
    }
    if (target.isHead) {
      throw new Error(`Cannot delete checked-out branch: ${name}`);
    }
    this.branches = this.branches.filter((b) => !(b.kind === 'local' && b.name === name));
  }

  async mergeBranch(_repoPath: string, branch: string): Promise<MergeBranchResult> {
    const head = this.branches.find((b) => b.isHead);
    const source = this.branches.find((b) => b.name === branch);
    if (!head || !source) {
      throw new Error(`Branch not found: ${branch}`);
    }
    if (head.targetHash === source.targetHash) {
      return {
        merged: true,
        hasConflicts: false,
        conflictingFiles: [],
        output: 'Already up to date.',
      };
    }

    const hash = makeHash(++this.nextCommitSeq);
    const subject = `Merge branch '${branch}' into ${head.name}`;
    const newRecord: StoredCommitRecord = {
      commit: {
        hash,
        shortHash: hash.slice(0, 7),
        author: 'Marc Kronberg',
        timestamp: new Date().toISOString(),
        subject,
        parents: [head.targetHash, source.targetHash],
        refs: ['HEAD', head.name],
        lane: 0,
      },
      authorEmail: 'marc@dev-commander.dev',
      body: `Merged ${branch} cleanly into ${head.name}.`,
      changedFiles: [
        {
          path: 'packages/git-browser/src/git-browser.component.ts',
          status: 'modified',
          additions: 12,
          deletions: 3,
        },
      ],
      fileDiffs: {},
    };

    this.commits = [newRecord, ...this.commits];
    this.branches = this.branches.map((b) => (b.isHead ? { ...b, targetHash: hash } : b));
    this.ahead += 1;

    return {
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: `Merge made by the 'ort' strategy (${hash.slice(0, 7)}).`,
    };
  }

  async stageFile(_repoPath: string, filePath: string): Promise<void> {
    this.workingFiles = this.workingFiles.map((f) =>
      f.path === filePath
        ? {
            ...f,
            staged: true,
            unstaged: false,
            status: f.status === 'untracked' ? 'added' : f.status,
          }
        : f,
    );
  }

  async unstageFile(_repoPath: string, filePath: string): Promise<void> {
    this.workingFiles = this.workingFiles.map((f) =>
      f.path === filePath ? { ...f, staged: false, unstaged: true } : f,
    );
  }

  async commit(_repoPath: string, message: string, amend = false, _sign = false): Promise<string> {
    const trimmed = message.trim();
    if (!trimmed) {
      throw new Error('Commit message must not be empty');
    }
    const staged = this.workingFiles.filter((f) => f.staged);
    if (staged.length === 0 && !amend) {
      throw new Error('No staged changes to commit');
    }

    const head = this.branches.find((b) => b.isHead);
    const parentHash = head?.targetHash ?? this.commits[0]?.commit.hash;
    const hash = makeHash(++this.nextCommitSeq);
    const lines = trimmed.split('\n');
    const subject = lines[0];
    const body = lines.slice(1).join('\n').trim();

    const changedFiles: ChangedFileEntry[] = staged.map((f) => ({
      path: f.path,
      oldPath: f.oldPath,
      status: f.status,
      additions: Math.max(1, f.workContent.split('\n').length),
      deletions: f.headContent ? Math.max(1, Math.floor(f.headContent.split('\n').length / 2)) : 0,
    }));

    const fileDiffs: Record<string, { left: string; right: string }> = {};
    for (const f of staged) {
      fileDiffs[f.path] = { left: f.headContent, right: f.workContent };
    }

    const newRecord: StoredCommitRecord = {
      commit: {
        hash,
        shortHash: hash.slice(0, 7),
        author: 'Marc Kronberg',
        timestamp: new Date().toISOString(),
        subject,
        parents: amend ? (this.commits[0]?.commit.parents ?? []) : parentHash ? [parentHash] : [],
        refs: head ? ['HEAD', head.name] : ['HEAD'],
        lane: 0,
      },
      authorEmail: 'marc@dev-commander.dev',
      body: body || subject,
      changedFiles: changedFiles.length > 0 ? changedFiles : (this.commits[0]?.changedFiles ?? []),
      fileDiffs,
    };

    if (amend && this.commits.length > 0) {
      this.commits = [newRecord, ...this.commits.slice(1)];
    } else {
      this.commits = [
        newRecord,
        ...this.commits.map((r) => ({
          ...r,
          commit: {
            ...r.commit,
            refs: r.commit.refs.filter((ref) => ref !== 'HEAD' && ref !== head?.name),
          },
        })),
      ];
      this.ahead += 1;
    }

    this.workingFiles = this.workingFiles.filter((f) => !f.staged);
    this.branches = this.branches.map((b) => (b.isHead ? { ...b, targetHash: hash } : b));
    return hash;
  }

  async push(): Promise<string> {
    const head = this.branches.find((b) => b.isHead);
    const branchName = head?.name ?? 'main';
    const pushedCount = this.ahead;
    this.ahead = 0;
    if (head) {
      const remoteName = `origin/${head.name}`;
      const existing = this.branches.some((b) => b.name === remoteName);
      if (existing) {
        this.branches = this.branches.map((b) =>
          b.name === remoteName ? { ...b, targetHash: head.targetHash } : b,
        );
      } else {
        this.branches = [
          ...this.branches,
          { name: remoteName, kind: 'remote', isHead: false, targetHash: head.targetHash },
        ];
      }
    }
    return `Pushed ${pushedCount} commit(s) to origin/${branchName}.`;
  }

  async listWorktrees(): Promise<readonly WorktreeInfo[]> {
    return [...this.worktrees];
  }

  async addWorktree(
    _repoPath: string,
    worktreePath: string,
    branch: string,
    createBranch: boolean,
  ): Promise<WorktreeInfo> {
    const trimmedPath = worktreePath.trim();
    const trimmedBranch = branch.trim();
    if (!trimmedPath || !trimmedBranch) {
      throw new Error('Worktree path and branch are required');
    }
    if (createBranch && !this.branches.some((b) => b.name === trimmedBranch)) {
      await this.createBranch(_repoPath, trimmedBranch, undefined, false);
    }
    const target = this.branches.find((b) => b.name === trimmedBranch);
    const wt: WorktreeInfo = {
      path: trimmedPath,
      headHash: target?.targetHash ?? this.commits[0]?.commit.hash ?? makeHash(1032),
      branch: trimmedBranch,
      isBare: false,
      isMain: false,
      isDetached: false,
    };
    this.worktrees = [...this.worktrees, wt];
    return wt;
  }

  async removeWorktree(_repoPath: string, worktreePath: string): Promise<void> {
    const target = this.worktrees.find((w) => w.path === worktreePath);
    if (!target) {
      throw new Error(`Worktree not found: ${worktreePath}`);
    }
    if (target.isMain) {
      throw new Error('Cannot remove the main repository worktree');
    }
    this.worktrees = this.worktrees.filter((w) => w.path !== worktreePath);
  }

  async stashPush(_repoPath: string, message?: string, includeUntracked = false): Promise<void> {
    const toStash = this.workingFiles.filter((f) => includeUntracked || f.status !== 'untracked');
    if (toStash.length === 0) {
      throw new Error('No local changes to save');
    }
    const head = this.branches.find((b) => b.isHead);
    const branch = head?.name ?? 'main';
    const nextEntry: StashEntry = {
      index: 0,
      reference: 'stash@{0}',
      branch,
      message: message?.trim() || `WIP on ${branch}: ${this.commits[0]?.commit.subject ?? 'HEAD'}`,
      timestamp: new Date().toISOString(),
    };
    this.stashes = [
      { entry: nextEntry, files: toStash },
      ...this.stashes.map((item, idx) => ({
        ...item,
        entry: { ...item.entry, index: idx + 1, reference: `stash@{${idx + 1}}` },
      })),
    ];
    const stashedPaths = new Set(toStash.map((f) => f.path));
    this.workingFiles = this.workingFiles.filter((f) => !stashedPaths.has(f.path));
  }

  async stashList(): Promise<readonly StashEntry[]> {
    return this.stashes.map((s) => s.entry);
  }

  async stashPop(_repoPath: string, index: number): Promise<void> {
    const found = this.stashes[index];
    if (!found) {
      throw new Error(`Stash entry stash@{${index}} not found`);
    }
    if (found.files.length > 0) {
      const existingPaths = new Set(this.workingFiles.map((f) => f.path));
      const restored = found.files.filter((f) => !existingPaths.has(f.path));
      this.workingFiles = [...restored, ...this.workingFiles];
    }
    this.stashes = this.stashes
      .filter((_, idx) => idx !== index)
      .map((item, idx) => ({
        ...item,
        entry: { ...item.entry, index: idx, reference: `stash@{${idx}}` },
      }));
  }

  async createPatch(_repoPath: string, commitOrRange?: string): Promise<string> {
    if (commitOrRange) {
      const rec = this.commits.find(
        (c) => c.commit.hash === commitOrRange || c.commit.shortHash === commitOrRange,
      );
      if (rec) {
        const filesSummary = rec.changedFiles
          .map((f) => `--- a/${f.path}\n+++ b/${f.path}\n@@ -1,2 +1,3 @@\n+${rec.commit.subject}`)
          .join('\n');
        return [
          `From ${rec.commit.hash} Mon Sep 17 00:00:00 2001`,
          `From: ${rec.commit.author} <${rec.authorEmail}>`,
          `Date: ${rec.commit.timestamp}`,
          `Subject: [PATCH] ${rec.commit.subject}`,
          '',
          filesSummary,
        ].join('\n');
      }
    }

    if (this.workingFiles.length === 0) {
      return '# Working tree is clean (no diff hunks).';
    }

    return this.workingFiles
      .map(
        (f) =>
          `diff --git a/${f.path} b/${f.path}\n--- a/${f.path}\n+++ b/${f.path}\n@@ -1,2 +1,3 @@\n${f.workContent
            .split('\n')
            .slice(0, 4)
            .map((line) => `+${line}`)
            .join('\n')}`,
      )
      .join('\n\n');
  }

  async blameFile(_repoPath: string, filePath: string): Promise<readonly BlameLine[]> {
    const file = this.workingFiles.find((f) => f.path === filePath);
    const content =
      file?.workContent ??
      [
        `// Blame annotations for ${filePath}`,
        'export function runGitBrowser(): void {',
        '  console.log("Dev Commander Git-Browser");',
        '}',
      ].join('\n');

    return content.split('\n').map((line, idx) => {
      const commitRec = this.commits[idx % Math.min(5, this.commits.length)];
      return {
        lineNumber: idx + 1,
        commitHash: commitRec.commit.hash,
        shortHash: commitRec.commit.shortHash,
        author: commitRec.commit.author,
        timestamp: commitRec.commit.timestamp.slice(0, 10),
        summary: commitRec.commit.subject,
        content: line,
      };
    });
  }

  async fileHistory(
    repoPath: string,
    filePath: string,
    limit?: number,
    options?: GitFileHistoryOptions,
  ): Promise<readonly CommitGraphRow[]> {
    const branch = options?.branch && options.branch !== 'HEAD' ? options.branch : undefined;
    const rows = await this.logCommits(repoPath, { branch, path: filePath, limit });
    if (rows.length > 0) {
      return rows;
    }
    // In browser demo mode, synthesize deterministic file-scoped history from recent commits
    // when an arbitrary workspace file is inspected.
    const fallback = await this.logCommits(repoPath, { branch, limit: Math.min(limit ?? 12, 12) });
    return fallback;
  }

  async getFileRevisionsDiff(
    repoPath: string,
    filePath: string,
    options: GitFileRevisionDiffOptions,
  ): Promise<GitFileDiffPair> {
    const short = options.commitHash.slice(0, 8);
    if (options.compareWithLocal) {
      const pair = await this.getCommitFileDiff(repoPath, options.commitHash, filePath);
      const working = this.workingFiles.find((f) => f.path === filePath);
      return {
        path: filePath,
        leftLabel: `${short} ${filePath}`,
        rightLabel: `${filePath} (Current)`,
        leftContent: pair.rightContent,
        rightContent:
          working?.workContent ?? `${pair.rightContent}\n// Current working copy edit\n`,
      };
    }
    if (options.baseCommitHash) {
      const baseShort = options.baseCommitHash.slice(0, 8);
      const basePair = await this.getCommitFileDiff(repoPath, options.baseCommitHash, filePath);
      const headPair = await this.getCommitFileDiff(repoPath, options.commitHash, filePath);
      return {
        path: filePath,
        leftLabel: `${baseShort} ${filePath}`,
        rightLabel: `${short} ${filePath}`,
        leftContent: basePair.rightContent,
        rightContent: headPair.rightContent,
      };
    }
    return this.getCommitFileDiff(repoPath, options.commitHash, filePath);
  }

  async gutterDiffHunks(_repoPath: string, filePath: string): Promise<readonly GutterDiffHunk[]> {
    const file = this.workingFiles.find((f) => f.path === filePath);
    if (!file) {
      return [];
    }
    return [
      {
        startLine: 2,
        lineCount: 2,
        kind: file.status === 'untracked' ? 'added' : 'modified',
        oldStartLine: 2,
        oldLineCount: file.status === 'untracked' ? 0 : 1,
        originalLines: file.headContent ? [file.headContent.split('\n')[1] ?? ''] : [],
      },
    ];
  }

  async listRemotes(): Promise<readonly RemoteInfo[]> {
    return [...this.remotes];
  }

  async pull(): Promise<string> {
    this.behind = 0;
    return 'Already up to date.';
  }

  async fetch(): Promise<string> {
    return 'Fetched all remotes.';
  }

  async renameBranch(_repoPath: string, oldName: string, newName: string): Promise<void> {
    const idx = this.branches.findIndex((b) => b.name === oldName && b.kind === 'local');
    if (idx < 0) throw new Error(`Branch '${oldName}' not found`);
    const prev = this.branches[idx];
    this.branches[idx] = { ...prev, name: newName };
  }

  async rollbackFile(_repoPath: string, filePath: string): Promise<void> {
    this.workingFiles = this.workingFiles.filter((f) => f.path !== filePath);
  }

  async reset(_repoPath: string, target: string, mode: ResetMode): Promise<string> {
    return `HEAD is now at ${target} (${mode})`;
  }

  async rebase(_repoPath: string, upstream: string): Promise<MergeBranchResult> {
    return {
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: `Rebased onto ${upstream}`,
    };
  }

  async cherryPick(_repoPath: string, commit: string): Promise<MergeBranchResult> {
    return {
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: `Cherry-picked ${commit.slice(0, 7)}`,
    };
  }

  async revertCommit(_repoPath: string, commit: string): Promise<MergeBranchResult> {
    return {
      merged: true,
      hasConflicts: false,
      conflictingFiles: [],
      output: `Reverted ${commit.slice(0, 7)}`,
    };
  }

  async createTag(_repoPath: string, name: string, target?: string): Promise<void> {
    const hash = target || this.commits[0]?.commit.hash || '0000000';
    this.branches.push({ name, kind: 'tag', isHead: false, targetHash: hash });
  }

  async deleteTag(_repoPath: string, name: string): Promise<void> {
    this.branches = this.branches.filter((b) => !(b.kind === 'tag' && b.name === name));
  }

  async stashApply(_repoPath: string, index: number): Promise<void> {
    if (!this.stashes[index]) throw new Error(`stash@{${index}} not found`);
  }

  async stashDrop(_repoPath: string, index: number): Promise<void> {
    this.stashes = this.stashes.filter((_, idx) => idx !== index);
  }

  async diffFileUnified(_repoPath: string, filePath: string): Promise<string> {
    const file = this.workingFiles.find((f) => f.path === filePath);
    if (!file) return '';
    const oldLines = file.headContent.split('\n');
    const newLines = file.workContent.split('\n');
    const body: string[] = [];
    const maxLen = Math.max(oldLines.length, newLines.length);
    for (let i = 0; i < maxLen; i += 1) {
      if (oldLines[i] === newLines[i]) {
        if (oldLines[i] !== undefined) body.push(` ${oldLines[i]}`);
      } else {
        if (oldLines[i] !== undefined) body.push(`-${oldLines[i]}`);
        if (newLines[i] !== undefined) body.push(`+${newLines[i]}`);
      }
    }
    return `diff --git a/${file.path} b/${file.path}\n--- a/${file.path}\n+++ b/${file.path}\n@@ -1,${oldLines.length} +1,${newLines.length} @@\n${body.join('\n')}\n`;
  }

  async parseDiffHunks(unifiedDiff: string): Promise<readonly GitHunkPatchRequest[]> {
    const hunks: GitHunkPatchRequest[] = [];
    let currentFile = '';
    let cur: {
      filePath: string;
      oldStart: number;
      oldCount: number;
      newStart: number;
      newCount: number;
      lines: string[];
    } | null = null;
    for (const line of unifiedDiff.split('\n')) {
      if (line.startsWith('diff --git ')) {
        if (cur) {
          hunks.push(cur);
          cur = null;
        }
        const m = /\sb\/(.+)$/.exec(line);
        currentFile = m ? m[1].replace(/^"|"$/g, '') : '';
      } else if (line.startsWith('@@ ')) {
        if (cur) hunks.push(cur);
        const m = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(line);
        if (m && currentFile) {
          cur = {
            filePath: currentFile,
            oldStart: Number(m[1]),
            oldCount: m[2] ? Number(m[2]) : 1,
            newStart: Number(m[3]),
            newCount: m[4] ? Number(m[4]) : 1,
            lines: [],
          };
        }
      } else if (cur && (line.startsWith(' ') || line.startsWith('+') || line.startsWith('-'))) {
        cur.lines.push(line);
      }
    }
    if (cur) hunks.push(cur);
    return hunks;
  }

  async buildHunkPatch(req: GitHunkPatchRequest): Promise<string> {
    const selected = req.selectedLineIndices ? new Set(req.selectedLineIndices) : null;
    const filtered: string[] = [];
    let oldCount = 0;
    let newCount = 0;
    req.lines.forEach((line, idx) => {
      if (line.startsWith('+')) {
        if (!selected || selected.has(idx)) {
          filtered.push(line);
          newCount += 1;
        }
      } else if (line.startsWith('-')) {
        if (!selected || selected.has(idx)) {
          filtered.push(line);
          oldCount += 1;
        } else {
          filtered.push(` ${line.slice(1)}`);
          oldCount += 1;
          newCount += 1;
        }
      } else {
        filtered.push(line);
        oldCount += 1;
        newCount += 1;
      }
    });
    return `diff --git a/${req.filePath} b/${req.filePath}\n--- a/${req.filePath}\n+++ b/${req.filePath}\n@@ -${req.oldStart},${oldCount} +${req.newStart},${newCount} @@\n${filtered.join('\n')}\n`;
  }

  async stageHunkPatch(_repoPath: string, patch: string): Promise<void> {
    const m = /^diff --git a\/.+ b\/(.+)$/m.exec(patch);
    const file = m?.[1];
    if (file) {
      await this.stageFile(_repoPath, file);
    }
  }

  async unstageHunkPatch(_repoPath: string, patch: string): Promise<void> {
    const m = /^diff --git a\/.+ b\/(.+)$/m.exec(patch);
    const file = m?.[1];
    if (file) {
      await this.unstageFile(_repoPath, file);
    }
  }

  async revertHunkPatch(_repoPath: string, patch: string): Promise<void> {
    const m = /^diff --git a\/.+ b\/(.+)$/m.exec(patch);
    const file = m?.[1];
    if (file) {
      await this.rollbackFile(_repoPath, file);
    }
  }

  async getConflictVersions(
    _repoPath: string,
    filePath: string,
  ): Promise<GitConflictThreeWayPayload> {
    const file = this.workingFiles.find((f) => f.path === filePath);
    return {
      path: filePath,
      base: file?.headContent ?? '',
      left: file?.workContent ?? '',
      right: file?.headContent ?? '',
    };
  }

  private readonly changelists = new InMemoryChangelistStore();
  async loadChangelists(): Promise<GitChangelistState> {
    return this.changelists.load(this.workingFiles.map((f) => f.path));
  }
  async createChangelist(
    _repoPath: string,
    name: string,
    comment = '',
  ): Promise<GitChangelistState> {
    return this.changelists.create(name, comment);
  }
  async deleteChangelist(_repoPath: string, changelistId: string): Promise<GitChangelistState> {
    return this.changelists.delete(changelistId);
  }
  async assignChangelistFiles(
    _repoPath: string,
    changelistId: string,
    files: readonly string[],
  ): Promise<GitChangelistState> {
    return this.changelists.assign(changelistId, files);
  }
  async shelveChanges(
    _repoPath: string,
    name: string,
    files: readonly string[],
  ): Promise<GitChangelistState> {
    return this.changelists.shelve(name, files, this.commits[0]?.commit.hash ?? null);
  }
  async unshelvePatch(
    _repoPath: string,
    shelfId: string,
    selectedFiles?: readonly string[],
    removeAfterUnshelve = true,
  ): Promise<GitChangelistState> {
    return this.changelists.unshelve(shelfId, selectedFiles, removeAfterUnshelve);
  }
  async readShelvedPatch(_repoPath: string, shelfId: string): Promise<string> {
    return this.changelists.readPatch(shelfId);
  }

  async executeInteractiveRebase(
    _repoPath: string,
    _baseCommit: string,
    plan: readonly GitRebasePlanItem[],
  ): Promise<GitInteractiveRebaseResult> {
    const kept = plan.filter((p) => p.action !== 'drop').length;
    return {
      completed: true,
      hasConflicts: false,
      pausedForEdit: false,
      recoveryRef: `refs/dev-commander/rebase-backup/${Date.now()}`,
      recoveryCommit: this.commits[0]?.commit.hash ?? '0000000',
      output: `Rebased ${kept} commit(s) (${plan.length - kept} dropped).`,
    };
  }

  async abortRebase(): Promise<void> {
    return;
  }

  async continueRebase(): Promise<string> {
    return 'Rebase continued.';
  }

  async listPullRequests(): Promise<readonly GitPullRequestSummary[]> {
    return [];
  }

  async getPullRequestDetail(): Promise<GitPullRequestDetail | null> {
    return null;
  }

  async getPullRequestDiff(): Promise<string> {
    return '';
  }

  async checkoutPullRequest(_repoPath: string, number: number): Promise<string> {
    return `Checked out PR #${number}`;
  }

  async commentPullRequest(_repoPath: string, number: number): Promise<string> {
    return `Commented on PR #${number}`;
  }

  async approvePullRequest(_repoPath: string, number: number): Promise<string> {
    return `Approved PR #${number}`;
  }

  async mergePullRequest(_repoPath: string, number: number): Promise<string> {
    return `Merged PR #${number}`;
  }

  async suggestCommitMessage(
    _repoPath: string,
    stagedFiles: readonly WorkingTreeFile[],
  ): Promise<string> {
    if (stagedFiles.length === 0) {
      return 'chore: update workspace configuration';
    }
    const hasRust = stagedFiles.some((f) => f.path.endsWith('.rs'));
    const hasUi = stagedFiles.some((f) => f.path.endsWith('.ts'));
    const hasDocs = stagedFiles.every((f) => f.path.endsWith('.md'));

    if (hasDocs) {
      return `docs: update ${stagedFiles[0].path.split('/').pop() ?? 'documentation'}`;
    }
    const scope = hasRust && hasUi ? 'git-browser' : hasRust ? 'dc-git' : 'git-browser';
    const fileList = stagedFiles
      .slice(0, 3)
      .map((f) => f.path.split('/').pop() ?? f.path)
      .join(', ');
    return `feat(${scope}): update ${fileList}`;
  }

  private collectReachableHashes(startHash: string): Set<string> {
    const byHash = new Map(this.commits.map((r) => [r.commit.hash, r.commit]));
    const visited = new Set<string>();
    const stack = [startHash];
    while (stack.length > 0) {
      const current = stack.pop();
      if (!current || visited.has(current)) {
        continue;
      }
      visited.add(current);
      const entry = byHash.get(current);
      if (entry) {
        for (const parent of entry.parents) {
          stack.push(parent);
        }
      }
    }
    return visited;
  }
}
