import { Injectable, computed, inject, signal } from '@angular/core';
import { GIT_BACKEND_API, WorkingTreeFile } from './git-backend.api';
import type { GitBrowserHost } from './git-browser.renderers';
import { isWithinGitPath, normalizeGitRelPath } from './git-path-scope.helper';

/** A file or folder the commit view is narrowed to (repository-relative path). */
export interface GitPathScope {
  readonly path: string;
  readonly isDir: boolean;
}

/**
 * Path scope of the commit view: "Commit File...", "Commit Directory..." and "Show Diff" on a
 * folder open the changes list filtered to that path.
 */
@Injectable()
export class GitBrowserScopeService {
  private readonly backend = inject(GIT_BACKEND_API);
  private gb!: GitBrowserHost;

  readonly scope = signal<GitPathScope | null>(null);
  /** Bumped whenever the commit message field should take the focus. */
  readonly focusMessageRequest = signal<number>(0);

  readonly scopeLabel = computed<string>(() => {
    const scope = this.scope();
    return scope ? (scope.isDir ? `${scope.path}/` : scope.path) : '';
  });

  readonly visibleFiles = computed<readonly WorkingTreeFile[]>(() => {
    const scope = this.scope();
    const files = this.gb.status().files;
    return scope ? files.filter((file) => isWithinGitPath(file.path, scope.path)) : files;
  });

  /** Staged files outside the scope: `git commit` records the whole index, so they go along. */
  readonly outsideStagedCount = computed<number>(() => {
    const scope = this.scope();
    if (!scope) {
      return 0;
    }
    return this.gb.status().files.filter((f) => f.staged && !isWithinGitPath(f.path, scope.path))
      .length;
  });

  attach(host: GitBrowserHost): void {
    this.gb = host;
  }

  clear(): void {
    this.scope.set(null);
  }

  /**
   * Opens the commit view for `path`. `focus: 'message'` moves the caret into the commit message,
   * `focus: 'diff'` shows the first changed file of a folder instead.
   */
  async openForPath(path: string, isDir: boolean, focus: 'message' | 'diff'): Promise<void> {
    const rel = normalizeGitRelPath(path);
    this.gb.setTab('commit');
    this.scope.set(rel ? { path: rel, isDir } : null);
    await this.gb.reloadStatus();
    const files = this.visibleFiles();
    const pick =
      rel && !isDir ? files.find((f) => f.path === rel) : focus === 'diff' ? files[0] : undefined;
    if (pick) {
      await this.gb.inspectWorkingFile(pick.path);
    }
    if (focus === 'message') {
      this.focusMessageRequest.update((n) => n + 1);
    }
  }

  /** "Stage All" of the commit view: limited to the scope while one is active. */
  async stageAll(): Promise<void> {
    const scope = this.scope();
    if (!scope) {
      await this.gb.stageAll();
      return;
    }
    await this.runScoped('Stage all failed', async (repo) => {
      if (this.backend.stagePaths) {
        await this.backend.stagePaths(repo, [scope.path]);
        return;
      }
      for (const file of this.visibleFiles().filter((f) => !f.staged)) {
        await this.backend.stageFile(repo, file.path);
      }
    });
  }

  /** "Unstage All" of the commit view: limited to the scope while one is active. */
  async unstageAll(): Promise<void> {
    const scope = this.scope();
    if (!scope) {
      await this.gb.unstageAll();
      return;
    }
    await this.runScoped('Unstage all failed', async (repo) => {
      if (this.backend.unstagePaths) {
        await this.backend.unstagePaths(repo, [scope.path]);
        return;
      }
      for (const file of this.visibleFiles().filter((f) => f.staged)) {
        await this.backend.unstageFile(repo, file.path);
      }
    });
  }

  private async runScoped(
    fallbackError: string,
    work: (repo: string) => Promise<void>,
  ): Promise<void> {
    try {
      await work(this.gb.repoPath());
      await this.gb.reloadStatus();
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : fallbackError, true);
    }
  }
}
