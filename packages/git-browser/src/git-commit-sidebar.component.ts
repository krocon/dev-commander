import {
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { DcFileIconComponent, DcIconComponent } from '@dev-commander/ui-kit';
import {
  FileStatusKind,
  GitBackendApi,
  GitStatusSummary,
  WorkingTreeFile,
} from './git-backend.api';
import { InMemoryGitBackend } from './git-backend.in-memory';
import { GIT_BACKEND_API } from './git-backend.token';

const EMPTY_STATUS: GitStatusSummary = {
  branch: undefined,
  detached: false,
  ahead: 0,
  behind: 0,
  files: [],
  hasConflicts: false,
};

function normalizeRepoPath(raw: string): string {
  return raw.trim().replace(/\\/g, '/').replace(/\/+$/, '');
}

function splitFilePath(relPath: string): { readonly name: string; readonly dir: string } {
  const norm = relPath.replace(/\\/g, '/');
  const idx = norm.lastIndexOf('/');
  if (idx < 0) {
    return { name: norm, dir: '' };
  }
  return { name: norm.slice(idx + 1), dir: norm.slice(0, idx) };
}

function statusLetter(kind: FileStatusKind): string {
  switch (kind) {
    case 'modified':
      return 'M';
    case 'added':
      return 'A';
    case 'deleted':
      return 'D';
    case 'renamed':
      return 'R';
    case 'untracked':
      return '?';
    case 'conflicted':
      return 'U';
  }
}

/**
 * WebStorm-style left-dock Commit tool window positioned over the Project tree area.
 *
 * Uses a changelist-first checkbox workflow where all modified/untracked/deleted files
 * are checked by default; clicking Commit or Commit and Push automatically synchronizes
 * the Git index to the checked files before committing.
 */
@Component({
  selector: 'dc-git-commit-sidebar',
  imports: [DcFileIconComponent, DcIconComponent],
  styleUrl: './git-commit-sidebar.component.css',
  template: `
    <header class="dc-cs-header">
      <div class="dc-cs-title-group">
        <dc-icon name="git-commit" [size]="14" tone="accent" />
        <span class="dc-cs-title">Commit</span>
        @if (status().branch; as branch) {
          <span class="dc-cs-branch" [title]="branch">{{ branch }}</span>
        }
      </div>
      <button
        type="button"
        class="dc-cs-icon-btn"
        aria-label="Open full Git Log"
        title="Open Git Log"
        (click)="openGitLogRequested.emit()"
      >
        <dc-icon name="history" [size]="14" />
      </button>
    </header>

    <div class="dc-cs-toolbar" role="toolbar" aria-label="Commit toolbar">
      <button
        type="button"
        class="dc-cs-icon-btn"
        aria-label="Refresh changes"
        title="Refresh changes"
        [disabled]="loading() || busy()"
        (click)="refreshWithSave()"
      >
        <dc-icon [name]="loading() ? 'spinner' : 'refresh'" [size]="14" [spin]="loading()" />
      </button>
      <button
        type="button"
        class="dc-cs-icon-btn"
        aria-label="Rollback selected files"
        title="Rollback selected files..."
        [disabled]="selectedFiles().length === 0 || busy()"
        (click)="requestRollbackSelected()"
      >
        <dc-icon name="undo" [size]="14" />
      </button>
      <button
        type="button"
        class="dc-cs-icon-btn"
        aria-label="Show diff for active file"
        title="Show Diff"
        [disabled]="!activeFilePath()"
        (click)="openActiveDiff()"
      >
        <dc-icon name="git-diff" [size]="14" />
      </button>
      <span class="dc-cs-toolbar-spacer"></span>
      <button
        type="button"
        class="dc-cs-icon-btn"
        [attr.aria-label]="changesExpanded() ? 'Collapse changes' : 'Expand changes'"
        [title]="changesExpanded() ? 'Collapse changes' : 'Expand changes'"
        (click)="changesExpanded.set(!changesExpanded())"
      >
        <dc-icon [name]="changesExpanded() ? 'collapse-all' : 'expand-all'" [size]="14" />
      </button>
    </div>

    <div class="dc-cs-changes" role="region" aria-label="Uncommitted changes">
      @if (!isGitRepo()) {
        <div class="dc-cs-empty">
          {{ nonGitReason() ?? 'Open a folder with a Git repository to commit changes.' }}
        </div>
      } @else if (status().files.length === 0) {
        <div class="dc-cs-empty" data-testid="commit-sidebar-empty">Working tree is clean.</div>
      } @else {
        <div class="dc-cs-group-row">
          <button
            type="button"
            class="dc-cs-group-toggle"
            [attr.aria-expanded]="changesExpanded()"
            aria-label="Toggle Changes list"
            (click)="changesExpanded.set(!changesExpanded())"
          >
            <dc-icon [name]="changesExpanded() ? 'chevron-down' : 'chevron-right'" [size]="12" />
          </button>
          <input
            type="checkbox"
            class="dc-cs-checkbox"
            data-testid="commit-sidebar-select-all"
            aria-label="Select all changed files"
            [checked]="allSelected()"
            [indeterminate]="someSelected()"
            (change)="toggleSelectAll()"
          />
          <span class="dc-cs-group-label">Changes</span>
          <span class="dc-cs-group-count">
            {{ status().files.length }} {{ status().files.length === 1 ? 'file' : 'files' }}
          </span>
        </div>

        @if (changesExpanded()) {
          <ul class="dc-cs-file-list" role="listbox" aria-label="Changed files">
            @for (row of fileRows(); track row.file.path) {
              <li
                role="option"
                class="dc-cs-file-row"
                [class.selected]="activeFilePath() === row.file.path"
                [attr.aria-selected]="activeFilePath() === row.file.path"
                [attr.data-commit-file]="row.file.path"
              >
                <input
                  type="checkbox"
                  class="dc-cs-checkbox"
                  [checked]="row.checked"
                  [attr.aria-label]="'Include ' + row.file.path + ' in commit'"
                  (change)="toggleFile(row.file.path)"
                />
                <button
                  type="button"
                  class="dc-cs-file-btn"
                  [title]="row.file.path"
                  (click)="selectFile(row.file.path)"
                  (dblclick)="fileOpenRequested.emit(row.file.path)"
                >
                  <dc-file-icon [path]="row.file.path" [size]="15" />
                  <span class="dc-cs-file-name" [attr.data-status]="row.file.status">
                    {{ row.name }}
                  </span>
                  @if (row.dir) {
                    <span class="dc-cs-file-dir">{{ row.dir }}</span>
                  }
                </button>
                <span class="dc-cs-status-pill" [title]="row.file.status">{{ row.badge }}</span>
              </li>
            }
          </ul>
        }
      }
    </div>

    <div class="dc-cs-composer">
      <div class="dc-cs-composer-meta">
        <label class="dc-cs-amend-label">
          <input
            type="checkbox"
            class="dc-cs-checkbox"
            [checked]="amendCommit()"
            (change)="onAmendChange($event)"
          />
          <span>Amend</span>
        </label>
        <div class="dc-cs-meta-right">
          <span class="dc-cs-modified-count" data-testid="commit-sidebar-count">
            {{ selectedFiles().length }} / {{ status().files.length }} selected
          </span>
          <button
            type="button"
            class="dc-cs-icon-btn"
            data-testid="commit-sidebar-ai-btn"
            aria-label="Generate AI Commit Message"
            [title]="
              aiAvailable()
                ? 'Generate commit message for selected files'
                : aiDisabledHint() || 'Generate commit message suggestion'
            "
            [disabled]="aiBusy() || selectedFiles().length === 0"
            (click)="generateCommitMessage()"
          >
            <dc-icon
              [name]="aiBusy() ? 'spinner' : 'sparkles'"
              [size]="13"
              [spin]="aiBusy()"
              [tone]="aiAvailable() ? 'accent' : 'muted'"
            />
          </button>
        </div>
      </div>

      <textarea
        #commitMessageInput
        class="dc-cs-textarea"
        data-testid="commit-sidebar-message"
        rows="4"
        aria-label="Commit message"
        placeholder="Commit message (Cmd+Enter to commit)..."
        [value]="commitMessage()"
        (input)="onCommitMessageInput($event)"
        (keydown)="onTextareaKeydown($event)"
      ></textarea>

      @if (feedbackMessage(); as msg) {
        <div
          class="dc-cs-feedback"
          [class.error]="feedbackError()"
          [attr.role]="feedbackError() ? 'alert' : 'status'"
        >
          {{ msg }}
        </div>
      }

      <div class="dc-cs-actions">
        <button
          type="button"
          class="dc-cs-btn primary"
          data-testid="commit-sidebar-commit-btn"
          [disabled]="!canCommit()"
          [title]="commitDisabledReason() ?? 'Commit selected changes'"
          (click)="submitCommit(false)"
        >
          @if (busy() && !pushing()) {
            <dc-icon name="spinner" [size]="12" [spin]="true" />
          }
          <span>Commit</span>
        </button>
        <button
          type="button"
          class="dc-cs-btn"
          data-testid="commit-sidebar-commit-push-btn"
          [disabled]="!canCommit()"
          [title]="commitDisabledReason() ?? 'Commit selected changes and push to remote'"
          (click)="submitCommit(true)"
        >
          @if (busy() && pushing()) {
            <dc-icon name="spinner" [size]="12" [spin]="true" />
          }
          <span>Commit and Push...</span>
        </button>
      </div>
    </div>
  `,
})
export class GitCommitSidebarComponent {
  readonly repoPath = input<string>('');
  readonly saveBeforeGit = input<(() => Promise<number>) | null>(null);
  readonly aiAvailable = input<boolean>(false);
  readonly aiProviderId = input<string | null>(null);
  readonly aiModel = input<string | null>(null);
  readonly aiDisabledHint = input<string>('');

  readonly fileDiffRequested = output<string>();
  readonly fileOpenRequested = output<string>();
  readonly rollbackRequested = output<readonly string[]>();
  readonly openGitLogRequested = output<void>();
  readonly statusChanged = output<GitStatusSummary>();
  readonly committed = output<{ readonly message: string; readonly pushed: boolean }>();

  private readonly injectedBackend = inject(GIT_BACKEND_API, { optional: true });
  private readonly fallbackBackend = new InMemoryGitBackend();
  private readonly commitMessageRef =
    viewChild<ElementRef<HTMLTextAreaElement>>('commitMessageInput');

  private get backend(): GitBackendApi {
    return this.injectedBackend ?? this.fallbackBackend;
  }

  readonly isGitRepo = signal<boolean>(true);
  readonly nonGitReason = signal<string | null>(null);
  readonly status = signal<GitStatusSummary>(EMPTY_STATUS);
  readonly loading = signal<boolean>(false);
  readonly busy = signal<boolean>(false);
  readonly pushing = signal<boolean>(false);
  readonly aiBusy = signal<boolean>(false);
  readonly changesExpanded = signal<boolean>(true);
  readonly uncheckedPaths = signal<ReadonlySet<string>>(new Set());
  readonly activeFilePath = signal<string | null>(null);
  readonly commitMessage = signal<string>('');
  readonly amendCommit = signal<boolean>(false);
  readonly feedbackMessage = signal<string | null>(null);
  readonly feedbackError = signal<boolean>(false);

  readonly fileRows = computed(() => {
    const unchecked = this.uncheckedPaths();
    return this.status().files.map((file) => {
      const { name, dir } = splitFilePath(file.path);
      return {
        file,
        name,
        dir,
        badge: statusLetter(file.status),
        checked: !unchecked.has(file.path),
      };
    });
  });

  readonly selectedFiles = computed<readonly WorkingTreeFile[]>(() => {
    const unchecked = this.uncheckedPaths();
    return this.status().files.filter((f) => !unchecked.has(f.path));
  });

  readonly allSelected = computed(
    () =>
      this.status().files.length > 0 && this.selectedFiles().length === this.status().files.length,
  );

  readonly someSelected = computed(() => {
    const selected = this.selectedFiles().length;
    const total = this.status().files.length;
    return selected > 0 && selected < total;
  });

  readonly canCommit = computed(
    () =>
      !this.busy() &&
      this.isGitRepo() &&
      this.commitMessage().trim().length > 0 &&
      (this.selectedFiles().length > 0 || this.amendCommit()),
  );

  readonly commitDisabledReason = computed<string | null>(() => {
    if (this.canCommit()) {
      return null;
    }
    if (this.busy()) {
      return 'Commit in progress...';
    }
    if (!this.isGitRepo()) {
      return 'Open a Git repository to commit';
    }
    if (this.selectedFiles().length === 0 && !this.amendCommit()) {
      return this.status().files.length === 0
        ? 'No uncommitted changes'
        : 'Check at least one file to include in the commit';
    }
    if (this.commitMessage().trim().length === 0) {
      return 'Enter a commit message first';
    }
    return null;
  });

  private loadSeq = 0;

  constructor() {
    effect(() => {
      const repo = this.repoPath();
      untracked(() => {
        this.uncheckedPaths.set(new Set());
        this.activeFilePath.set(null);
        this.feedbackMessage.set(null);
        void this.reloadStatus(repo);
      });
    });
  }

  applyExternalStatus(repoPath: string, next: GitStatusSummary): void {
    const current = normalizeRepoPath(this.repoPath());
    if (!current || current !== normalizeRepoPath(repoPath)) {
      return;
    }
    this.isGitRepo.set(true);
    this.nonGitReason.set(null);
    this.setStatusAndPruneSelection(next);
  }

  focusCommitMessage(): void {
    queueMicrotask(() => {
      this.commitMessageRef()?.nativeElement.focus();
    });
  }

  async refreshWithSave(): Promise<void> {
    const hook = this.saveBeforeGit();
    if (hook) {
      await hook().catch(() => 0);
    }
    await this.reloadStatus();
  }

  async reloadStatus(overrideRepo?: string): Promise<void> {
    const repo = (overrideRepo ?? this.repoPath()).trim();
    if (!repo) {
      this.isGitRepo.set(false);
      this.nonGitReason.set('Open a folder with a Git repository to commit changes.');
      this.status.set(EMPTY_STATUS);
      return;
    }
    const seq = ++this.loadSeq;
    this.loading.set(true);
    try {
      const next = await this.backend.getStatus(repo);
      if (seq !== this.loadSeq || normalizeRepoPath(this.repoPath()) !== normalizeRepoPath(repo)) {
        return;
      }
      this.isGitRepo.set(true);
      this.nonGitReason.set(null);
      this.setStatusAndPruneSelection(next);
      this.statusChanged.emit(next);
    } catch (err) {
      if (seq !== this.loadSeq) {
        return;
      }
      this.isGitRepo.set(false);
      this.nonGitReason.set(err instanceof Error ? err.message : 'Folder is not a Git repository.');
      this.status.set(EMPTY_STATUS);
    } finally {
      if (seq === this.loadSeq) {
        this.loading.set(false);
      }
    }
  }

  toggleSelectAll(): void {
    if (this.allSelected()) {
      this.uncheckedPaths.set(new Set(this.status().files.map((f) => f.path)));
    } else {
      this.uncheckedPaths.set(new Set());
    }
  }

  toggleFile(path: string): void {
    this.uncheckedPaths.update((prev) => {
      const next = new Set(prev);
      if (next.has(path)) {
        next.delete(path);
      } else {
        next.add(path);
      }
      return next;
    });
  }

  selectFile(path: string): void {
    this.activeFilePath.set(path);
    this.fileDiffRequested.emit(path);
  }

  openActiveDiff(): void {
    const path = this.activeFilePath() ?? this.selectedFiles()[0]?.path ?? null;
    if (path) {
      this.activeFilePath.set(path);
      this.fileDiffRequested.emit(path);
    }
  }

  requestRollbackSelected(): void {
    const paths = this.selectedFiles().map((f) => f.path);
    if (paths.length > 0) {
      this.rollbackRequested.emit(paths);
    }
  }

  onCommitMessageInput(event: Event): void {
    this.commitMessage.set((event.target as HTMLTextAreaElement).value);
  }

  onAmendChange(event: Event): void {
    this.amendCommit.set((event.target as HTMLInputElement).checked);
  }

  onTextareaKeydown(event: KeyboardEvent): void {
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter' && this.canCommit()) {
      event.preventDefault();
      void this.submitCommit(event.shiftKey);
    }
  }

  async generateCommitMessage(): Promise<void> {
    const repo = this.repoPath().trim();
    const chosen = this.selectedFiles();
    if (!repo || chosen.length === 0 || this.aiBusy()) {
      return;
    }
    this.aiBusy.set(true);
    this.feedbackMessage.set(null);
    try {
      if (this.aiAvailable() && this.backend.generateCommitMessageAi) {
        await this.syncIndexToSelection(repo);
        const res = await this.backend.generateCommitMessageAi(
          repo,
          this.aiProviderId(),
          this.aiModel(),
        );
        this.commitMessage.set(res.message);
        this.setFeedback('Generated commit message with AI.', false);
      } else {
        const suggested = await this.backend.suggestCommitMessage(repo, chosen);
        this.commitMessage.set(suggested);
        this.setFeedback('Suggested commit message from selected changes.', false);
      }
    } catch (err) {
      this.setFeedback(
        err instanceof Error ? err.message : 'Failed to generate commit message',
        true,
      );
    } finally {
      this.aiBusy.set(false);
    }
  }

  async submitCommit(pushAfter: boolean): Promise<void> {
    const repo = this.repoPath().trim();
    const message = this.commitMessage().trim();
    if (!repo || !message || !this.canCommit()) {
      return;
    }
    this.busy.set(true);
    this.pushing.set(pushAfter);
    this.feedbackMessage.set(null);
    try {
      const saveHook = this.saveBeforeGit();
      if (saveHook && (await saveHook().catch(() => 0)) > 0) {
        const refreshed = await this.backend.getStatus(repo);
        this.setStatusAndPruneSelection(refreshed);
      }

      if (this.selectedFiles().length > 0) {
        await this.syncIndexToSelection(repo);
      }

      const amend = this.amendCommit();
      await this.backend.commit(repo, message, amend);

      if (pushAfter) {
        await this.backend.push(repo);
      }

      this.commitMessage.set('');
      this.amendCommit.set(false);
      this.uncheckedPaths.set(new Set());
      await this.reloadStatus(repo);
      this.setFeedback(
        pushAfter ? 'Committed and pushed successfully.' : 'Commit created successfully.',
        false,
      );
      this.committed.emit({ message, pushed: pushAfter });
    } catch (err) {
      this.setFeedback(
        err instanceof Error ? err.message : pushAfter ? 'Commit & Push failed' : 'Commit failed',
        true,
      );
    } finally {
      this.busy.set(false);
      this.pushing.set(false);
    }
  }

  private async syncIndexToSelection(repo: string): Promise<void> {
    const files = this.status().files;
    const unchecked = this.uncheckedPaths();
    const toUnstage = files.filter((f) => f.staged && unchecked.has(f.path)).map((f) => f.path);
    const toStage = files
      .filter((f) => !unchecked.has(f.path) && (!f.staged || f.unstaged))
      .map((f) => f.path);

    if (toUnstage.length > 0) {
      if (this.backend.unstagePaths) {
        await this.backend.unstagePaths(repo, toUnstage);
      } else {
        for (const p of toUnstage) {
          await this.backend.unstageFile(repo, p);
        }
      }
    }

    if (toStage.length > 0) {
      if (this.backend.stagePaths) {
        await this.backend.stagePaths(repo, toStage);
      } else {
        for (const p of toStage) {
          await this.backend.stageFile(repo, p);
        }
      }
    }
  }

  private setStatusAndPruneSelection(next: GitStatusSummary): void {
    const present = new Set(next.files.map((f) => f.path));
    this.uncheckedPaths.update((prev) => {
      if (prev.size === 0) {
        return prev;
      }
      const kept = new Set<string>();
      for (const path of prev) {
        if (present.has(path)) {
          kept.add(path);
        }
      }
      return kept;
    });
    const active = this.activeFilePath();
    if (active && !present.has(active)) {
      this.activeFilePath.set(null);
    }
    this.status.set(next);
  }

  private setFeedback(message: string, isError: boolean): void {
    this.feedbackMessage.set(message);
    this.feedbackError.set(isError);
  }
}
