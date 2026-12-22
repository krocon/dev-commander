import type { GitWorkingCopyHost } from '@dev-commander/git-browser';
import { I18nService } from '@dev-commander/ui-kit';
import { WorkbenchHost } from './workbench-host.token';
import { basenameOf, isPathInsideProjectRoot, toRelativeRepoPath } from './workbench-helpers';

/**
 * The IDE side of the working-copy contract of the Pull, Rebase, Stash and Unstash dialogs
 * (Checklist A5): unsaved editor changes inside the repository are saved before Git rewrites
 * files, and every open editor is brought in line with the disk afterwards. Loaded only together
 * with those dialogs and the sync actions.
 */
export class WorkbenchGitWorkingCopy implements GitWorkingCopyHost {
  constructor(
    private readonly wb: WorkbenchHost,
    private readonly i18n: I18nService,
  ) {}

  private async dirtyBuffers(repoPath: string) {
    const buffers = (await this.wb.editorRef()?.getOpenBuffersSnapshot()) ?? [];
    return buffers.filter(
      (buffer) => buffer.dirty && !!buffer.path && isPathInsideProjectRoot(repoPath, buffer.path),
    );
  }

  async unsavedFiles(repoPath: string): Promise<readonly string[]> {
    return (await this.dirtyBuffers(repoPath)).map(
      (buffer) => toRelativeRepoPath(buffer.path, repoPath) ?? buffer.title,
    );
  }

  async saveUnsaved(repoPath: string): Promise<void> {
    const editor = this.wb.editorRef();
    for (const buffer of await this.dirtyBuffers(repoPath)) {
      try {
        await editor?.saveBufferById(buffer.id);
      } catch (err: unknown) {
        throw new Error(
          this.i18n.t('git.sync.saveFailed', {
            name: basenameOf(buffer.path ?? buffer.title),
            reason: err instanceof Error ? err.message : String(err),
          }),
          { cause: err },
        );
      }
    }
  }

  exclusive<T>(repoPath: string, operation: () => Promise<T>): Promise<T> {
    return this.wb.git.runGitExclusive(repoPath, operation);
  }

  async afterWorkingTreeChange(repoPath: string): Promise<void> {
    // Git wrote these files, not the editor. A save right before the operation would otherwise
    // make the reload skip them as the editor's own write.
    for (const path of [...this.wb.runtime.recentSelfSaves.keys()]) {
      if (isPathInsideProjectRoot(repoPath, path)) {
        this.wb.runtime.recentSelfSaves.delete(path);
      }
    }
    await this.wb.projFiles.syncOpenFilesWithDisk();
    await this.refreshRepository(repoPath);
  }

  /** Status of explorer, tabs and Git tool window plus the stash/remote facts of the menu. */
  async refreshRepository(repoPath: string): Promise<void> {
    try {
      const status = await this.wb.gitBackend.getStatus(repoPath);
      if (repoPath === this.wb.computed.activeProjectRoot()) {
        this.wb.git.applyGitStatusSummary(repoPath, status);
      } else {
        this.wb.explorerService.setWorkingTreeFiles(repoPath, status.files);
      }
    } catch {
      this.wb.git.scheduleGitStatusRefresh(0);
    }
    await this.wb.git.refreshRepoFacts(repoPath);
    await this.wb.git.refreshActiveEditorVcsOverlays(
      this.wb.activeEditorBuffer()?.path ?? null,
      this.wb.settingsStore.committed().versionControl.showInlineBlame,
    );
    void this.wb.gitBrowserRef()?.reloadStatus();
    void this.wb.commitSidebarRef()?.reloadStatus();
  }
}
