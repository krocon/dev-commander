import { Injectable, inject } from '@angular/core';
import {
  DIFF_BACKEND_API,
  DiffInlineReviewComment,
  FileCompareSaveEvent,
  InMemoryDiffBackend,
} from '@dev-commander/file-compare';
import { GIT_BACKEND_API, GitHunkPatchRequest, WorkingTreeFile } from './git-backend.api';
import { WorkingPreviewMode, formatGitAiError } from './git-browser.renderers';
import type { GitBrowserHost } from './git-browser.renderers';

@Injectable()
export class GitBrowserStagingAiService {
  private readonly backend = inject(GIT_BACKEND_API);
  private readonly diffBackend =
    inject(DIFF_BACKEND_API, { optional: true }) ?? new InMemoryDiffBackend();
  private gb!: GitBrowserHost;

  attach(host: GitBrowserHost): void {
    this.gb = host;
  }

  private formatAiError(err: unknown, fallback: string): string {
    return formatGitAiError(err, fallback);
  }

  async toggleFileStage(file: WorkingTreeFile): Promise<void> {
    try {
      // Stage what the editor shows, not an older state on disk.
      await this.gb.saveEditorFiles();
      if (file.staged) {
        await this.backend.unstageFile(this.gb.repoPath(), file.path);
      } else {
        await this.backend.stageFile(this.gb.repoPath(), file.path);
      }
      await this.gb.reloadStatus();
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Stage update failed', true);
    }
  }

  async stageAll(): Promise<void> {
    try {
      // Files saved just now must be in the status before "all" is decided.
      if ((await this.gb.saveEditorFiles()) > 0) {
        await this.gb.reloadStatus();
      }
      for (const file of this.gb.status().files) {
        if (!file.staged) {
          await this.backend.stageFile(this.gb.repoPath(), file.path);
        }
      }
      await this.gb.reloadStatus();
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Stage all failed', true);
    }
  }

  async unstageAll(): Promise<void> {
    try {
      for (const file of this.gb.status().files) {
        if (file.staged) {
          await this.backend.unstageFile(this.gb.repoPath(), file.path);
        }
      }
      await this.gb.reloadStatus();
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Unstage all failed', true);
    }
  }

  async inspectWorkingFile(filePath: string): Promise<void> {
    try {
      const pair = await this.backend.getWorkingTreeFileDiff(this.gb.repoPath(), filePath);
      this.gb.activeWorkingDiff.set(pair);
      this.gb.selectedHunkLines.set({});
      if (this.gb.workingPreviewMode() === 'blame') {
        const blame = await this.backend.blameFile(this.gb.repoPath(), filePath);
        this.gb.blameLines.set(blame);
      } else if (this.gb.workingPreviewMode() === 'hunks') {
        await this.reloadWorkingHunks(filePath);
      }
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to load diff', true);
    }
  }

  async setWorkingPreviewMode(mode: WorkingPreviewMode): Promise<void> {
    this.gb.workingPreviewMode.set(mode);
    const current = this.gb.activeWorkingDiff();
    if (!current) return;
    try {
      if (mode === 'blame') {
        const blame = await this.backend.blameFile(this.gb.repoPath(), current.path);
        this.gb.blameLines.set(blame);
      } else if (mode === 'hunks') {
        await this.reloadWorkingHunks(current.path);
      }
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to switch preview mode', true);
    }
  }

  async toggleBlameView(): Promise<void> {
    await this.gb.setWorkingPreviewMode(this.gb.showBlame() ? 'diff' : 'blame');
  }

  private async reloadWorkingHunks(filePath: string): Promise<void> {
    if (!this.backend.diffFileUnified || !this.backend.parseDiffHunks) {
      this.gb.activeWorkingHunks.set([]);
      return;
    }
    const rawDiff = await this.backend.diffFileUnified(this.gb.repoPath(), filePath, false);
    const parsed = rawDiff.trim() ? await this.backend.parseDiffHunks(rawDiff) : [];
    this.gb.activeWorkingHunks.set(parsed);
    this.gb.selectedHunkLines.set({});
  }

  isHunkLineSelected(hunkIndex: number, lineIndex: number): boolean {
    return this.gb.selectedHunkLines()[hunkIndex]?.has(lineIndex) ?? false;
  }

  selectedLineCountForHunk(hunkIndex: number): number {
    return this.gb.selectedHunkLines()[hunkIndex]?.size ?? 0;
  }

  toggleHunkLineSelection(hunkIndex: number, lineIndex: number): void {
    this.gb.selectedHunkLines.update((prev) => {
      const nextSet = new Set(prev[hunkIndex] ?? []);
      if (nextSet.has(lineIndex)) nextSet.delete(lineIndex);
      else nextSet.add(lineIndex);
      return { ...prev, [hunkIndex]: nextSet };
    });
  }

  async stageHunk(
    hunk: GitHunkPatchRequest,
    selectedOnly: boolean,
    hunkIndex?: number,
  ): Promise<void> {
    if (!this.backend.buildHunkPatch || !this.backend.stageHunkPatch) return;
    try {
      const indices =
        selectedOnly && hunkIndex !== undefined
          ? Array.from(this.gb.selectedHunkLines()[hunkIndex] ?? [])
          : undefined;
      const patch = await this.backend.buildHunkPatch({
        ...hunk,
        selectedLineIndices: indices,
        reverse: false,
      });
      await this.backend.stageHunkPatch(this.gb.repoPath(), patch);
      await this.gb.reloadStatus();
      await this.reloadWorkingHunks(hunk.filePath);
      this.gb.notify(
        selectedOnly ? 'Staged selected diff lines.' : `Staged hunk in ${hunk.filePath}.`,
        false,
      );
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to stage hunk', true);
    }
  }

  async unstageHunk(hunk: GitHunkPatchRequest): Promise<void> {
    if (!this.backend.buildHunkPatch || !this.backend.unstageHunkPatch) return;
    try {
      const patch = await this.backend.buildHunkPatch({ ...hunk, reverse: true });
      await this.backend.unstageHunkPatch(this.gb.repoPath(), patch);
      await this.gb.reloadStatus();
      await this.reloadWorkingHunks(hunk.filePath);
      this.gb.notify(`Unstaged hunk in ${hunk.filePath}.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to unstage hunk', true);
    }
  }

  async revertHunk(hunk: GitHunkPatchRequest): Promise<void> {
    if (!this.backend.buildHunkPatch || !this.backend.revertHunkPatch) return;
    try {
      const patch = await this.backend.buildHunkPatch(hunk);
      await this.backend.revertHunkPatch(this.gb.repoPath(), patch);
      await this.gb.reloadStatus();
      await this.reloadWorkingHunks(hunk.filePath);
      this.gb.notify(`Reverted hunk in ${hunk.filePath}.`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Failed to revert hunk', true);
    }
  }

  onWorkingCompareLeftChange(nextLeft: string): void {
    const cur = this.gb.activeWorkingDiff();
    if (cur) this.gb.activeWorkingDiff.set({ ...cur, leftContent: nextLeft });
  }

  onWorkingCompareRightChange(nextRight: string): void {
    const cur = this.gb.activeWorkingDiff();
    if (cur) this.gb.activeWorkingDiff.set({ ...cur, rightContent: nextRight });
  }

  resolveWorkingFileFullPath(relPath: string): string {
    const trimmed = relPath.trim();
    if (!trimmed) {
      return '';
    }
    if (trimmed.startsWith('/') || /^[A-Za-z]:[\\/]/.test(trimmed)) {
      return trimmed;
    }
    const base = this.gb
      .repoPath()
      .trim()
      .replace(/[\\/]+$/, '');
    return base ? `${base}/${trimmed}` : trimmed;
  }

  onWorkingCompareSave(event: FileCompareSaveEvent): void {
    this.gb.saveFileRequested.emit(event);
    const cur = this.gb.activeWorkingDiff();
    if (cur) {
      void this.gb.reloadStatus();
      if (this.gb.workingPreviewMode() === 'hunks') {
        void this.reloadWorkingHunks(cur.path);
      }
    }
    this.gb.notify(`Saved changes to ${event.path}.`, false);
  }

  applyConventionalTemplate(prefix: string): void {
    const current = this.gb.commitMessage().trim();
    const stripped = current.replace(/^(feat|fix|refactor|docs|test|chore)(\([^)]*\))?:\s*/i, '');
    this.gb.commitMessage.set(`${prefix}${stripped}`);
  }

  async generateAiCommitMessage(): Promise<void> {
    if (!this.gb.aiAvailable()) {
      this.gb.notify(this.gb.aiDisabledHint(), true);
      return;
    }
    this.gb.aiBusy.set(true);
    try {
      if (this.backend.generateCommitMessageAi) {
        const result = await this.backend.generateCommitMessageAi(
          this.gb.repoPath(),
          this.gb.aiProviderId(),
          this.gb.aiModel(),
        );
        this.gb.commitMessage.set(result.message);
        const notes: string[] = [
          `style=${result.styleDetected}`,
          `${result.providerLabel}/${result.model}`,
        ];
        if (result.excludedFiles > 0) {
          notes.push(`${result.excludedFiles} ignored`);
        }
        if (result.redactedSecrets > 0) {
          notes.push(`${result.redactedSecrets} redacted`);
        }
        this.gb.notify(`Generated AI commit message (${notes.join(', ')}).`, false);
      } else {
        const staged = this.gb.status().files.filter((f) => f.staged);
        const suggestion = await this.backend.suggestCommitMessage(this.gb.repoPath(), staged);
        this.gb.commitMessage.set(suggestion);
        this.gb.notify('Generated commit message from staged diff.', false);
      }
    } catch (err) {
      this.gb.notify(this.formatAiError(err, 'AI commit message failed.'), true);
    } finally {
      this.gb.aiBusy.set(false);
    }
  }

  async generateAiPrDescription(): Promise<void> {
    if (!this.gb.aiAvailable()) {
      this.gb.notify(this.gb.aiDisabledHint(), true);
      return;
    }
    if (!this.backend.generatePrDescriptionAi) {
      this.gb.notify('AI PR description backend is unavailable.', true);
      return;
    }
    this.gb.aiPanelMode.set('pr');
    this.gb.aiBusy.set(true);
    try {
      const base = this.gb.aiBaseBranch().trim() || 'main';
      const result = await this.backend.generatePrDescriptionAi(
        this.gb.repoPath(),
        base,
        this.gb.status().branch ?? 'HEAD',
        this.gb.aiProviderId(),
        this.gb.aiModel(),
      );
      this.gb.aiPrResult.set(result);
    } catch (err) {
      this.gb.notify(this.formatAiError(err, 'AI PR description failed.'), true);
    } finally {
      this.gb.aiBusy.set(false);
    }
  }

  async explainChangesWithAi(commitOrRange: string): Promise<void> {
    if (!this.gb.aiAvailable()) {
      this.gb.notify(this.gb.aiDisabledHint(), true);
      return;
    }
    if (!this.backend.explainChangesAi) {
      this.gb.notify('AI Explain Changes backend is unavailable.', true);
      return;
    }
    const target = commitOrRange.trim();
    if (!target) {
      return;
    }
    this.gb.aiExplainTarget.set(target);
    this.gb.aiPanelMode.set('explain');
    this.gb.aiBusy.set(true);
    try {
      const result = await this.backend.explainChangesAi(
        this.gb.repoPath(),
        target,
        this.gb.aiProviderId(),
        this.gb.aiModel(),
      );
      this.gb.aiExplainResult.set(result);
    } catch (err) {
      this.gb.notify(this.formatAiError(err, 'AI explain changes failed.'), true);
    } finally {
      this.gb.aiBusy.set(false);
    }
  }

  async runAiBranchReview(): Promise<void> {
    if (!this.gb.aiAvailable()) {
      this.gb.notify(this.gb.aiDisabledHint(), true);
      return;
    }
    if (!this.backend.reviewBranchDiffAi) {
      this.gb.notify('AI branch review backend is unavailable.', true);
      return;
    }
    this.gb.aiPanelMode.set('review');
    this.gb.aiBusy.set(true);
    try {
      const base = this.gb.aiBaseBranch().trim() || 'main';
      const result = await this.backend.reviewBranchDiffAi(
        this.gb.repoPath(),
        base,
        this.gb.status().branch ?? 'HEAD',
        this.gb.aiProviderId(),
        this.gb.aiModel(),
      );
      this.gb.aiReviewResult.set(result);
    } catch (err) {
      this.gb.notify(this.formatAiError(err, 'AI branch review failed.'), true);
    } finally {
      this.gb.aiBusy.set(false);
    }
  }

  onInlineDiffReviewFixWithAgent(comment: DiffInlineReviewComment): void {
    const match = this.gb.aiReviewResult()?.findings.find((f) => f.id === comment.id);
    if (match) {
      this.gb.fixReviewFindingWithAgent(match);
      return;
    }
    this.gb.fixReviewFindingWithAgent({
      id: comment.id,
      filePath: comment.filePath,
      line: comment.line,
      category:
        comment.category === 'bug' ||
        comment.category === 'security' ||
        comment.category === 'performance' ||
        comment.category === 'maintainability' ||
        comment.category === 'missingTest'
          ? comment.category
          : 'bug',
      severity: comment.severity,
      title: comment.title,
      message: comment.message,
      suggestedFix: comment.suggestedFix ?? null,
    });
  }

  async submitCommit(andPush: boolean): Promise<void> {
    const msg = this.gb.commitMessage().trim();
    if (!msg) {
      return;
    }
    try {
      // Leave no unsaved edit behind the commit: the working tree then matches the editor.
      await this.gb.saveEditorFiles();
      const hash = await this.backend.commit(
        this.gb.repoPath(),
        msg,
        this.gb.amendCommit(),
        this.gb.signCommits(),
      );
      this.gb.commitMessage.set('');
      this.gb.amendCommit.set(false);
      this.gb.activeWorkingDiff.set(null);

      let extra = '';
      if (andPush) {
        const pushResult = await this.backend.push(this.gb.repoPath());
        extra = ` ${pushResult}`;
      }
      await this.gb.loadRepositoryState(this.gb.repoPath());
      await this.gb.loadCommitLog(this.gb.repoPath(), this.gb.currentCommitFilter());
      this.gb.notify(`Committed ${hash.slice(0, 7)}.${extra}`, false);
    } catch (err) {
      this.gb.notify(err instanceof Error ? err.message : 'Commit failed', true);
    }
  }

  // Worktrees handlers
}
