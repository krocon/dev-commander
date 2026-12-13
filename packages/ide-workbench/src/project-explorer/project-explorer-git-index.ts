import { Signal, computed, signal } from '@angular/core';
import {
  GitFileStatus,
  GitPathContext,
  GitPathSummary,
  GitRepoFacts,
  GitWorkingTreeEntry,
} from './project-explorer.models';

/** Facts of a repository whose context summary has not arrived yet. */
const NO_REPO_FACTS: GitRepoFacts = {
  stashCount: 0,
  remoteCount: 0,
  hostingProvider: null,
  // Unknown until the first summary: do not disable anything for it.
  hasCommits: true,
  hasDirtyBuffers: false,
  hasLocalChanges: false,
};

/** Stash, remote and hosting facts per root, as reported by `git_repo_context_summary`. */
export type GitRepoFactsByRoot = ReadonlyMap<string, Omit<GitRepoFacts, 'hasLocalChanges'>>;

/** Folder status priority: the first status found among the descendants wins. */
const DIR_STATUS_PRIORITY: readonly GitFileStatus[] = [
  'conflict',
  'modified',
  'deleted',
  'renamed',
  'added',
  'untracked',
];

const CLEAN_SUMMARY: GitPathSummary = {
  status: 'clean',
  hasStagedChanges: false,
  hasUnstagedChanges: false,
  hasUntrackedChanges: false,
};

function normalizeKey(path: string): string {
  return path
    .replace(/\\/g, '/')
    .replace(/^(?:\.\/)+/, '')
    .replace(/\/+$/, '');
}

function parentKey(key: string): string | null {
  if (!key) {
    return null;
  }
  const idx = key.lastIndexOf('/');
  return idx <= 0 ? '' : key.slice(0, idx);
}

function rank(status: GitFileStatus): number {
  const idx = DIR_STATUS_PRIORITY.indexOf(status);
  return idx < 0 ? DIR_STATUS_PRIORITY.length : idx;
}

/**
 * Pre-indexed working tree of one repository: exact file entries plus the aggregated status of
 * every ancestor folder, built in one pass so tree rows only need map lookups while scrolling.
 */
export class GitStatusIndex {
  private readonly files = new Map<string, GitPathSummary>();
  private readonly dirs = new Map<string, GitPathSummary>();

  static fromEntries(entries: readonly GitWorkingTreeEntry[]): GitStatusIndex {
    const index = new GitStatusIndex();
    for (const entry of entries) {
      const status: GitFileStatus = entry.status === 'conflicted' ? 'conflict' : entry.status;
      index.add(entry.path, {
        status,
        hasStagedChanges: entry.staged,
        hasUnstagedChanges: entry.unstaged && status !== 'untracked',
        hasUntrackedChanges: status === 'untracked',
      });
    }
    return index;
  }

  /** Builds an index from a plain status map (no staged/unstaged detail available). */
  static fromStatusMap(statuses: ReadonlyMap<string, GitFileStatus>): GitStatusIndex {
    const index = new GitStatusIndex();
    for (const [path, status] of statuses) {
      const changed = status !== 'clean' && status !== 'ignored';
      index.add(path, {
        status,
        hasStagedChanges: status === 'added',
        hasUnstagedChanges: changed && status !== 'added' && status !== 'untracked',
        hasUntrackedChanges: status === 'untracked',
      });
    }
    return index;
  }

  private add(path: string, summary: GitPathSummary): void {
    const key = normalizeKey(path);
    if (!key) {
      return;
    }
    this.files.set(key, summary);
    if (summary.status === 'clean' || summary.status === 'ignored') {
      return;
    }
    for (let dir = parentKey(key); dir !== null; dir = parentKey(dir)) {
      const prev = this.dirs.get(dir);
      this.dirs.set(dir, {
        status: prev && rank(prev.status) <= rank(summary.status) ? prev.status : summary.status,
        hasStagedChanges: (prev?.hasStagedChanges ?? false) || summary.hasStagedChanges,
        hasUnstagedChanges: (prev?.hasUnstagedChanges ?? false) || summary.hasUnstagedChanges,
        hasUntrackedChanges: (prev?.hasUntrackedChanges ?? false) || summary.hasUntrackedChanges,
      });
    }
  }

  /** Status of a file entry, or the aggregate of everything below a folder (`''` = root). */
  summary(path: string): GitPathSummary | null {
    const key = normalizeKey(path);
    return this.files.get(key) ?? this.dirs.get(key) ?? null;
  }

  /** True when an ancestor folder itself is reported as untracked (e.g. `new-dir/`). */
  hasUntrackedAncestor(path: string): boolean {
    for (let dir = parentKey(normalizeKey(path)); dir; dir = parentKey(dir)) {
      if (this.files.get(dir)?.status === 'untracked') {
        return true;
      }
    }
    return false;
  }

  /** Changed files at or below `path` in status order. Linear; call it on demand only. */
  affectedPaths(path: string): readonly string[] {
    const key = normalizeKey(path);
    const result: string[] = [];
    for (const [file, summary] of this.files) {
      if (summary.status === 'clean' || summary.status === 'ignored') {
        continue;
      }
      if (!key || file === key || file.startsWith(`${key}/`)) {
        result.push(file);
      }
    }
    return result;
  }
}

interface StatusNode {
  readonly path: string;
  readonly relativePath: string;
  readonly isIgnored: boolean;
  readonly isExcluded: boolean;
}

/** Read side over all known working trees (one per project root) plus the legacy status map. */
export class GitStatusLookup {
  private readonly legacy: GitStatusIndex;

  constructor(
    private readonly trees: ReadonlyMap<string, GitStatusIndex>,
    legacyStatuses: ReadonlyMap<string, GitFileStatus>,
    private readonly facts: GitRepoFactsByRoot = new Map(),
  ) {
    this.legacy = GitStatusIndex.fromStatusMap(legacyStatuses);
  }

  private locate(
    path: string,
  ): { index: GitStatusIndex; relativePath: string; root: string } | null {
    const norm = normalizeKey(path);
    let best: { index: GitStatusIndex; relativePath: string; root: string } | null = null;
    let bestLength = -1;
    for (const [root, index] of this.trees) {
      if (root.length > bestLength && (norm === root || norm.startsWith(`${root}/`))) {
        best = { index, relativePath: norm.slice(root.length + 1), root };
        bestLength = root.length;
      }
    }
    return best;
  }

  private legacySummary(keys: readonly string[]): GitPathSummary | null {
    for (const key of keys) {
      const hit = this.legacy.summary(key);
      if (hit) {
        return hit;
      }
    }
    return keys.some((key) => this.legacy.hasUntrackedAncestor(key))
      ? { ...CLEAN_SUMMARY, status: 'untracked', hasUntrackedChanges: true }
      : null;
  }

  private summaryFor(path: string, relativePath?: string): GitPathSummary | null {
    const located = this.locate(path);
    if (located) {
      const hit = located.index.summary(located.relativePath);
      if (hit) {
        return hit;
      }
      if (located.index.hasUntrackedAncestor(located.relativePath)) {
        return { ...CLEAN_SUMMARY, status: 'untracked', hasUntrackedChanges: true };
      }
    }
    // Relative keys of the legacy map belong to one (unknown) root. They are only consulted
    // while no working tree is known at all, so they cannot color another root's rows.
    return this.legacySummary(
      relativePath && this.trees.size === 0 ? [path, relativePath] : [path],
    );
  }

  /** Status shown on a tree row (file or folder). */
  statusFor(node: StatusNode): GitFileStatus {
    const summary = this.summaryFor(node.path, node.relativePath);
    if (summary) {
      return summary.status;
    }
    return node.isIgnored || node.isExcluded ? 'ignored' : 'clean';
  }

  /** Everything the Git menu and the Git actions need to know about an absolute path. */
  contextFor(path: string): GitPathContext {
    const located = this.locate(path);
    const summary = this.summaryFor(path) ?? CLEAN_SUMMARY;
    return {
      ...summary,
      isGitRepo: located !== null,
      isRepoRoot: located !== null && located.relativePath === '',
      relativePath: located?.relativePath ?? '',
      affectedPaths: located ? located.index.affectedPaths(located.relativePath) : [],
      repo: located
        ? {
            ...NO_REPO_FACTS,
            ...this.facts.get(located.root),
            hasLocalChanges:
              located.index.summary('') !== null || !!this.facts.get(located.root)?.hasDirtyBuffers,
          }
        : NO_REPO_FACTS,
    };
  }
}

/** Writable store of the working trees per project root, exposed as one reactive lookup. */
export class GitWorkingTreeStore {
  private readonly trees = signal<ReadonlyMap<string, GitStatusIndex>>(new Map());
  private readonly facts = signal<GitRepoFactsByRoot>(new Map());
  readonly lookup: Signal<GitStatusLookup>;

  constructor(legacyStatuses: Signal<ReadonlyMap<string, GitFileStatus>>) {
    this.lookup = computed(() => new GitStatusLookup(this.trees(), legacyStatuses(), this.facts()));
  }

  /**
   * Merges facts of one root (summary facts or the unsaved-buffer flag); `null` forgets them.
   * An update that changes nothing keeps the lookup as it is.
   */
  setFacts(root: string, facts: Partial<Omit<GitRepoFacts, 'hasLocalChanges'>> | null): void {
    const key = normalizeKey(root);
    const prev = this.facts().get(key);
    const next = new Map(this.facts());
    if (!facts) {
      if (!prev) {
        return;
      }
      next.delete(key);
    } else {
      const { hasLocalChanges: _derived, ...defaults } = NO_REPO_FACTS;
      const merged: Omit<GitRepoFacts, 'hasLocalChanges'> = { ...defaults, ...prev, ...facts };
      const keys = Object.keys(merged) as (keyof typeof merged)[];
      if (prev && keys.every((k) => prev[k] === merged[k])) {
        return;
      }
      next.set(key, merged);
    }
    this.facts.set(next);
  }

  setTree(root: string, files: readonly GitWorkingTreeEntry[]): void {
    const next = new Map(this.trees());
    next.set(normalizeKey(root), GitStatusIndex.fromEntries(files));
    this.trees.set(next);
  }

  /** Forgets one root (it is no Git repository any more) or, without argument, all of them. */
  clear(root?: string): void {
    if (root === undefined) {
      this.trees.set(new Map());
      return;
    }
    const next = new Map(this.trees());
    next.delete(normalizeKey(root));
    this.trees.set(next);
  }
}
