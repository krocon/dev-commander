import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DcFileIconComponent, DcIconComponent } from '@dev-commander/ui-kit';
import {
  CommitGraphRow,
  GIT_BACKEND_API,
  GitChangelistRecord,
  GitPullRequestDetail,
  GitPullRequestSummary,
  GitRebasePlanItem,
  GitShelvedPatchRecord,
  PrMergeStrategy,
  WorkingTreeFile,
} from './git-backend.api';

export type RebaseActionKind = 'pick' | 'reword' | 'edit' | 'squash' | 'fixup' | 'drop';

export interface InteractiveRebaseRow {
  readonly hash: string;
  readonly shortHash: string;
  readonly subject: string;
  readonly action: RebaseActionKind;
  readonly newMessage?: string;
}

export interface GitChangelist {
  readonly id: string;
  readonly name: string;
  readonly active: boolean;
  readonly files: readonly string[];
}

export interface ShelvedPatchItem {
  readonly id: string;
  readonly name: string;
  readonly createdAt: string;
  readonly files: readonly string[];
  readonly preview: string;
}

const REBASE_ACTIONS: readonly RebaseActionKind[] = [
  'pick',
  'reword',
  'edit',
  'squash',
  'fixup',
  'drop',
];

@Component({
  selector: 'dc-git-advanced-panels',
  imports: [DcIconComponent, DcFileIconComponent],
  template: `
    <div class="ga-shell">
      @if (panelStatus(); as banner) {
        <div
          class="ga-status"
          [class.error]="panelStatusError()"
          [attr.role]="panelStatusError() ? 'alert' : 'status'"
          aria-live="polite"
        >
          <span>{{ banner }}</span>
          <button
            type="button"
            class="ga-status-dismiss"
            aria-label="Dismiss status message"
            (click)="clearPanelStatus()"
          >
            <dc-icon name="close" [size]="11" />
          </button>
        </div>
      }

      @if (panel() === 'changelists') {
        <div class="ga-split">
          <section class="ga-col" aria-label="Changelists">
            <header class="ga-head">
              <span class="ga-title">
                <dc-icon name="layers" [size]="14" tone="accent" />
                <span>Changelists</span>
              </span>
              <div class="ga-head-actions">
                <input
                  type="text"
                  class="ga-input"
                  placeholder="New changelist..."
                  aria-label="New changelist name"
                  [value]="newChangelistName()"
                  (input)="onNewChangelistInput($event)"
                  (keydown.enter)="createChangelist()"
                />
                <button type="button" class="ga-btn" (click)="createChangelist()">
                  <dc-icon name="plus" [size]="12" />
                  <span>Add</span>
                </button>
              </div>
            </header>

            <div class="ga-list">
              @for (cl of changelists(); track cl.id) {
                <div class="ga-card" [class.active]="cl.active">
                  <div class="ga-card-head">
                    <strong>{{ cl.name }}</strong>
                    <span class="ga-pill">{{ cl.files.length }} files</span>
                    <button
                      type="button"
                      class="ga-btn"
                      (click)="shelveChangelist(cl)"
                      [disabled]="cl.files.length === 0 || busy()"
                    >
                      <dc-icon name="stash" [size]="12" />
                      <span>Shelve</span>
                    </button>
                    @if (!cl.active && cl.id !== 'default') {
                      <button
                        type="button"
                        class="ga-btn"
                        aria-label="Delete changelist"
                        [disabled]="busy()"
                        (click)="deleteChangelist(cl.id)"
                      >
                        <dc-icon name="trash" [size]="12" />
                      </button>
                    }
                  </div>
                  @for (file of cl.files; track file) {
                    <div class="ga-file-row">
                      <dc-file-icon [path]="file" [size]="13" />
                      <button
                        type="button"
                        class="ga-file-link"
                        (click)="openFileRequested.emit(file)"
                      >
                        {{ file }}
                      </button>
                    </div>
                  } @empty {
                    <div class="ga-empty">No uncommitted files in this changelist.</div>
                  }
                </div>
              }
            </div>
          </section>

          <section class="ga-col" aria-label="Shelf">
            <header class="ga-head">
              <span class="ga-title">
                <dc-icon name="stash" [size]="14" tone="warning" />
                <span>Shelf ({{ shelf().length }})</span>
              </span>
              <button
                type="button"
                class="ga-btn"
                [disabled]="busy()"
                (click)="refreshChangelists()"
              >
                <dc-icon name="refresh" [size]="12" />
                <span>Refresh</span>
              </button>
            </header>

            <div class="ga-list">
              @for (item of shelf(); track item.id) {
                <div class="ga-card">
                  <div class="ga-card-head">
                    <strong>{{ item.name }}</strong>
                    <span class="ga-meta">{{ item.createdAt }}</span>
                    <button
                      type="button"
                      class="ga-btn"
                      [disabled]="busy()"
                      (click)="previewShelf(item.id)"
                    >
                      <span>Patch</span>
                    </button>
                    <button
                      type="button"
                      class="ga-btn primary"
                      [disabled]="busy()"
                      (click)="unshelve(item.id)"
                    >
                      <dc-icon name="undo" [size]="12" />
                      <span>Unshelve</span>
                    </button>
                  </div>
                  <div class="ga-meta">{{ item.files.join(', ') }}</div>
                  @if (item.preview) {
                    <pre class="ga-diff">{{ item.preview }}</pre>
                  }
                </div>
              } @empty {
                <div class="ga-empty">
                  Shelf is empty. Shelve a changelist to store its patch safely outside the working
                  tree.
                </div>
              }
            </div>
          </section>
        </div>
      }

      @if (panel() === 'rebase') {
        <section class="ga-col full" aria-label="Interactive Rebase">
          <header class="ga-head">
            <span class="ga-title">
              <dc-icon name="git-merge" [size]="14" tone="accent" />
              <span>Interactive Rebase</span>
              <span class="ga-pill">Recovery ref automatic</span>
            </span>
            <div class="ga-head-actions">
              <button
                type="button"
                class="ga-btn"
                [disabled]="busy()"
                (click)="resetRebasePlanFromCommits()"
              >
                <dc-icon name="refresh" [size]="12" />
                <span>Reset Plan</span>
              </button>
              @if (rebasePaused()) {
                <button
                  type="button"
                  class="ga-btn primary"
                  [disabled]="busy()"
                  (click)="continueActiveRebase()"
                >
                  <span>Continue Rebase</span>
                </button>
                <button
                  type="button"
                  class="ga-btn"
                  [disabled]="busy()"
                  (click)="abortActiveRebase()"
                >
                  <span>Abort Rebase</span>
                </button>
              } @else {
                <button
                  type="button"
                  class="ga-btn primary"
                  [disabled]="rebasePlan().length === 0 || busy()"
                  (click)="executeRebase()"
                >
                  <dc-icon name="play" [size]="12" />
                  <span>Start Rebase</span>
                </button>
              }
            </div>
          </header>

          @if (rebaseStatus()) {
            <div class="ga-status" role="status" aria-live="polite">{{ rebaseStatus() }}</div>
          }

          <div class="ga-list">
            @for (row of rebasePlan(); track row.hash; let i = $index) {
              <div class="ga-rebase-row" [class.dropped]="row.action === 'drop'">
                <select
                  class="ga-select"
                  [value]="row.action"
                  [attr.aria-label]="'Rebase action for ' + row.shortHash"
                  (change)="setRebaseAction(i, $event)"
                >
                  @for (act of rebaseActions; track act) {
                    <option [value]="act">{{ act }}</option>
                  }
                </select>
                <code class="ga-hash">{{ row.shortHash }}</code>
                @if (row.action === 'reword' || row.action === 'squash') {
                  <input
                    type="text"
                    class="ga-input ga-subject-input"
                    [attr.aria-label]="'Commit message for ' + row.shortHash"
                    [value]="row.newMessage ?? row.subject"
                    (input)="setRebaseMessage(i, $event)"
                  />
                } @else {
                  <span class="ga-subject">{{ row.subject }}</span>
                }
                <div class="ga-row-btns">
                  <button
                    type="button"
                    class="ga-btn"
                    [disabled]="i === 0"
                    (click)="moveRebaseRow(i, -1)"
                    aria-label="Move commit up"
                  >
                    <dc-icon name="chevron-up" [size]="12" />
                  </button>
                  <button
                    type="button"
                    class="ga-btn"
                    [disabled]="i === rebasePlan().length - 1"
                    (click)="moveRebaseRow(i, 1)"
                    aria-label="Move commit down"
                  >
                    <dc-icon name="chevron-down" [size]="12" />
                  </button>
                </div>
              </div>
            } @empty {
              <div class="ga-empty">
                At least 2 commits in the current history are required to build an interactive
                rebase plan.
              </div>
            }
          </div>
        </section>
      }

      @if (panel() === 'prs') {
        <div class="ga-split">
          <section class="ga-col" aria-label="Pull Requests">
            <header class="ga-head">
              <span class="ga-title">
                <dc-icon name="git-pull-request" [size]="14" tone="accent" />
                <span>Pull Requests &amp; Merge Requests ({{ pullRequests().length }})</span>
              </span>
              <button type="button" class="ga-btn" [disabled]="busy()" (click)="refreshPrs()">
                <dc-icon name="refresh" [size]="12" />
                <span>Refresh</span>
              </button>
            </header>

            @if (prStatus()) {
              <div class="ga-status" role="status" aria-live="polite">{{ prStatus() }}</div>
            }

            <div class="ga-list">
              @for (pr of pullRequests(); track pr.number) {
                <button
                  type="button"
                  class="ga-pr-item"
                  [class.selected]="selectedPrNumber() === pr.number"
                  (click)="selectPr(pr.number)"
                >
                  <div class="ga-pr-top">
                    <strong>#{{ pr.number }} {{ pr.title }}</strong>
                    <span class="ga-pill" [attr.data-ci]="pr.ciStatus">{{ pr.ciStatus }}</span>
                  </div>
                  <div class="ga-meta">
                    {{ pr.author }} | {{ pr.sourceBranch }} -> {{ pr.targetBranch }} |
                    {{ pr.reviewDecision }}
                  </div>
                </button>
              } @empty {
                <div class="ga-empty">
                  No open Pull/Merge Requests found for this repository. Ensure a GitHub or GitLab
                  remote is configured and <code>gh</code> / <code>glab</code> is authenticated.
                </div>
              }
            </div>
          </section>

          <section class="ga-col" aria-label="Pull Request Review">
            @if (selectedPr(); as pr) {
              <header class="ga-head">
                <span class="ga-title">#{{ pr.number }} {{ pr.title }}</span>
                <div class="ga-head-actions">
                  <button type="button" class="ga-btn" [disabled]="busy()" (click)="checkoutPr(pr)">
                    <dc-icon name="git-branch" [size]="12" />
                    <span>Checkout</span>
                  </button>
                  <button
                    type="button"
                    class="ga-btn"
                    [disabled]="busy()"
                    (click)="loadPrDiff(pr.number)"
                  >
                    <dc-icon name="git-diff" [size]="12" />
                    <span>Diff</span>
                  </button>
                  <button
                    type="button"
                    class="ga-btn primary"
                    [disabled]="busy()"
                    (click)="approvePr(pr.number)"
                  >
                    <dc-icon name="check" [size]="12" />
                    <span>Approve</span>
                  </button>
                  <select
                    class="ga-select"
                    aria-label="Merge strategy"
                    [value]="mergeStrategy()"
                    (change)="onMergeStrategyChange($event)"
                  >
                    <option value="merge">Merge</option>
                    <option value="squash">Squash</option>
                    <option value="rebase">Rebase</option>
                  </select>
                  <button
                    type="button"
                    class="ga-btn"
                    [disabled]="busy()"
                    (click)="mergePr(pr.number)"
                  >
                    <dc-icon name="git-merge" [size]="12" />
                    <span>Merge</span>
                  </button>
                </div>
              </header>

              @if (selectedPrDetail(); as detail) {
                <div class="ga-list">
                  @if (detail.body) {
                    <div class="ga-card">
                      <p class="ga-comment-body">{{ detail.body }}</p>
                    </div>
                  }

                  @if (prDiffText()) {
                    <div class="ga-card">
                      <div class="ga-card-head">
                        <strong>PR Unified Diff</strong>
                        <button type="button" class="ga-btn" (click)="prDiffText.set('')">
                          Close Diff
                        </button>
                      </div>
                      <pre class="ga-diff">{{ prDiffText() }}</pre>
                    </div>
                  }

                  <div class="ga-card">
                    <div class="ga-card-head">
                      <strong>Changed Files ({{ detail.changedFiles.length }})</strong>
                    </div>
                    @for (file of detail.changedFiles; track file) {
                      <button
                        type="button"
                        class="ga-file-row clickable"
                        (click)="openFileRequested.emit(file)"
                      >
                        <dc-file-icon [path]="file" [size]="13" />
                        <span>{{ file }}</span>
                      </button>
                    } @empty {
                      <div class="ga-empty">No changed file metadata returned.</div>
                    }
                  </div>

                  <div class="ga-card">
                    <div class="ga-card-head">
                      <strong>Review Comments ({{ detail.comments.length }})</strong>
                    </div>
                    @for (c of detail.comments; track c.id) {
                      <div class="ga-comment" [class.resolved]="c.resolved">
                        <div class="ga-card-head">
                          <strong>{{ c.author }}</strong>
                          @if (c.filePath) {
                            <span class="ga-meta">{{ c.filePath }}:{{ c.line ?? 1 }}</span>
                          }
                          <button
                            type="button"
                            class="ga-btn"
                            data-testid="pr-comment-fix-with-agent"
                            title="Start a new AI Agent task to address this PR review comment"
                            (click)="
                              fixPrCommentWithAgentRequested.emit({
                                prNumber: pr.number,
                                prTitle: pr.title,
                                comment: c,
                              })
                            "
                          >
                            <dc-icon name="bot" [size]="11" />
                            <span>Fix with Agent</span>
                          </button>
                        </div>
                        <p class="ga-comment-body">{{ c.body }}</p>
                      </div>
                    } @empty {
                      <div class="ga-empty">No review comments yet.</div>
                    }

                    <form class="ga-comment-form" (submit)="addPrComment($event, pr.number)">
                      <input
                        type="text"
                        class="ga-input"
                        placeholder="Add review comment..."
                        aria-label="New PR review comment"
                        [value]="commentDraft()"
                        (input)="onCommentInput($event)"
                      />
                      <button type="submit" class="ga-btn primary" [disabled]="busy()">Post</button>
                    </form>
                  </div>
                </div>
              } @else {
                <div class="ga-empty">
                  Select a Pull/Merge Request to inspect details, diff, and review comments.
                </div>
              }
            } @else {
              <div class="ga-empty">No Pull/Merge Request selected.</div>
            }
          </section>
        </div>
      }
    </div>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      min-height: 0;
    }

    .ga-shell {
      height: 100%;
      display: flex;
      flex-direction: column;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      overflow: hidden;
    }

    .ga-split {
      flex: 1 1 auto;
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      gap: 1px;
      background: var(--dc-border-subtle);
      min-height: 0;
      overflow: hidden;
    }

    .ga-col {
      display: flex;
      flex-direction: column;
      background: var(--dc-bg-surface);
      min-height: 0;
      overflow: hidden;
    }

    .ga-col.full {
      flex: 1 1 auto;
    }

    .ga-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-tabwell);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: wrap;
    }

    .ga-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-weight: 600;
    }

    .ga-head-actions {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .ga-list {
      flex: 1 1 auto;
      overflow: auto;
      padding: 8px;
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .ga-card {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      padding: 8px;
      background: var(--dc-bg-surface-alt);
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .ga-card.active {
      border-color: var(--dc-accent);
    }

    .ga-card-head {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .ga-card-head strong {
      flex: 1 1 auto;
    }

    .ga-file-row {
      display: flex;
      align-items: center;
      gap: 6px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      padding: 2px 4px;
      border-radius: 3px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      text-align: left;
    }

    .ga-file-row.clickable {
      cursor: pointer;
    }

    .ga-file-row.clickable:hover {
      background: var(--dc-bg-hover);
    }

    .ga-file-link {
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
      padding: 0;
      text-align: left;
    }

    .ga-file-link:hover {
      color: var(--dc-accent);
      text-decoration: underline;
    }

    .ga-rebase-row {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 6px 8px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .ga-rebase-row.dropped {
      opacity: 0.5;
      text-decoration: line-through;
    }

    .ga-hash {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-accent);
    }

    .ga-subject {
      flex: 1 1 auto;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .ga-subject-input {
      flex: 1 1 auto;
    }

    .ga-row-btns {
      display: inline-flex;
      gap: 4px;
    }

    .ga-pr-item {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      padding: 8px;
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .ga-pr-item.selected {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
    }

    .ga-pr-top {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .ga-comment {
      border-left: 2px solid var(--dc-accent);
      padding: 4px 8px;
      background: var(--dc-bg-surface);
      border-radius: 3px;
    }

    .ga-comment.resolved {
      opacity: 0.65;
      border-left-color: var(--dc-success);
    }

    .ga-input,
    .ga-select {
      height: 24px;
      padding: 0 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-control);
      color: var(--dc-text);
      font-size: 11px;
    }

    .ga-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-control);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .ga-btn.primary {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .ga-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .ga-pill {
      padding: 1px 6px;
      border-radius: 999px;
      background: var(--dc-bg-control);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .ga-pill[data-ci='passed'] {
      color: var(--dc-success);
    }

    .ga-pill[data-ci='failed'] {
      color: var(--dc-danger);
    }

    .ga-meta {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .ga-diff {
      margin: 0;
      padding: 6px;
      border-radius: 3px;
      background: var(--ed-bg);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow-x: auto;
      max-height: 240px;
    }

    .ga-status {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 5px 10px;
      background: var(--dc-bg-selected);
      border-bottom: 1px solid var(--dc-border-subtle);
      color: var(--dc-text);
      font-size: 11px;
      flex-shrink: 0;
    }

    .ga-status.error {
      background: color-mix(in srgb, var(--dc-danger) 12%, var(--dc-bg-surface-alt));
      border-bottom-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .ga-status-dismiss {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: 0;
      background: transparent;
      color: inherit;
      cursor: pointer;
      padding: 2px;
      border-radius: var(--dc-radius-sm);
    }

    .ga-status-dismiss:hover {
      background: var(--dc-bg-hover);
    }

    .ga-comment-body {
      margin: 0;
      font-size: 12px;
      white-space: pre-wrap;
    }

    .ga-comment-form {
      display: flex;
      gap: 6px;
      margin-top: 4px;
    }

    .ga-comment-form .ga-input {
      flex: 1;
    }

    .ga-empty {
      font-size: 11px;
      color: var(--dc-text-muted);
      padding: 8px;
    }
  `,
})
export class GitAdvancedPanelsComponent {
  private readonly backend = inject(GIT_BACKEND_API);

  readonly panel = input.required<'changelists' | 'rebase' | 'prs'>();
  readonly repoPath = input<string>('.');
  readonly recentCommits = input<readonly CommitGraphRow[]>([]);
  readonly workingFiles = input<readonly WorkingTreeFile[]>([]);

  readonly checkoutPrBranch = output<string>();
  readonly openFileRequested = output<string>();
  readonly rebaseExecuted = output<readonly InteractiveRebaseRow[]>();
  readonly stateChanged = output<void>();
  readonly fixPrCommentWithAgentRequested = output<{
    readonly prNumber: number;
    readonly prTitle: string;
    readonly comment: GitPullRequestDetail['comments'][number];
  }>();

  readonly rebaseActions = REBASE_ACTIONS;
  readonly busy = signal<boolean>(false);
  readonly newChangelistName = signal<string>('');
  readonly panelStatus = signal<string | null>(null);
  readonly panelStatusError = signal<boolean>(false);
  readonly rebaseStatus = signal<string | null>(null);
  readonly rebasePaused = signal<boolean>(false);
  readonly prStatus = signal<string | null>(null);
  readonly prDiffText = signal<string>('');
  readonly commentDraft = signal<string>('');
  readonly mergeStrategy = signal<PrMergeStrategy>('merge');

  readonly changelists = signal<readonly GitChangelist[]>([]);
  readonly shelf = signal<readonly ShelvedPatchItem[]>([]);
  readonly rebasePlan = signal<readonly InteractiveRebaseRow[]>([]);
  readonly pullRequests = signal<readonly GitPullRequestSummary[]>([]);
  readonly selectedPrNumber = signal<number | null>(null);
  readonly selectedPrDetail = signal<GitPullRequestDetail | null>(null);

  readonly selectedPr = computed(
    () =>
      this.pullRequests().find((p) => p.number === this.selectedPrNumber()) ??
      this.pullRequests()[0] ??
      null,
  );

  private readonly shelfPreviewCache = new Map<string, string>();
  private lastCommitSignature: string | null = null;
  private lastRepoPath: string | null = null;

  constructor() {
    effect(() => {
      const repo = this.repoPath().trim();
      const mode = this.panel();
      if (!repo) {
        this.lastRepoPath = '';
        this.resetPanelState();
        return;
      }
      if (this.lastRepoPath !== null && this.lastRepoPath !== repo) {
        this.resetPanelState();
      }
      this.lastRepoPath = repo;
      if (mode === 'changelists') {
        void this.refreshChangelists();
      } else if (mode === 'prs') {
        void this.refreshPrs();
      }
    });

    effect(() => {
      const rows = this.recentCommits();
      const sig = `${rows.length}:${rows[0]?.commit.hash ?? ''}`;
      if (sig !== this.lastCommitSignature) {
        this.lastCommitSignature = sig;
        this.resetRebasePlanFromCommits();
      }
    });
  }

  resetPanelState(): void {
    this.changelists.set([]);
    this.shelf.set([]);
    this.pullRequests.set([]);
    this.selectedPrNumber.set(null);
    this.selectedPrDetail.set(null);
    this.prDiffText.set('');
    this.commentDraft.set('');
    this.rebasePlan.set([]);
    this.rebasePaused.set(false);
    this.rebaseStatus.set(null);
    this.prStatus.set(null);
    this.panelStatus.set(null);
    this.panelStatusError.set(false);
    this.newChangelistName.set('');
    this.shelfPreviewCache.clear();
    this.lastCommitSignature = null;
  }

  clearPanelStatus(): void {
    this.panelStatus.set(null);
    this.panelStatusError.set(false);
  }

  private reportStatus(message: string, isError: boolean): void {
    this.panelStatus.set(message);
    this.panelStatusError.set(isError);
  }

  async refreshChangelists(): Promise<void> {
    const repo = this.repoPath().trim();
    if (!repo || !this.backend.loadChangelists) return;
    try {
      const state = await this.backend.loadChangelists(repo);
      if (this.repoPath().trim() !== repo) return;
      this.applyChangelistState(state.activeChangelistId, state.changelists, state.shelf);
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to load changelists';
      this.rebaseStatus.set(msg);
      this.reportStatus(msg, true);
    }
  }

  private applyChangelistState(
    activeId: string,
    lists: readonly GitChangelistRecord[],
    shelfList: readonly GitShelvedPatchRecord[],
  ): void {
    const workingPaths = this.workingFiles().map((f) => f.path);
    const assigned = new Set(lists.flatMap((c) => c.files));
    const unassigned = workingPaths.filter((p) => !assigned.has(p));

    this.changelists.set(
      lists.map((c) => ({
        id: c.id,
        name: c.name,
        active: c.id === activeId,
        files: c.isDefault ? Array.from(new Set([...c.files, ...unassigned])) : c.files,
      })),
    );
    this.shelf.set(
      shelfList.map((s) => ({
        id: s.id,
        name: s.name,
        createdAt: s.createdAtMs ? new Date(s.createdAtMs).toLocaleString() : '',
        files: s.files,
        preview: this.shelfPreviewCache.get(s.id) ?? '',
      })),
    );
  }

  onNewChangelistInput(event: Event): void {
    this.newChangelistName.set((event.target as HTMLInputElement).value);
  }

  async createChangelist(): Promise<void> {
    const name = this.newChangelistName().trim();
    if (!name || !this.backend.createChangelist) return;
    this.busy.set(true);
    try {
      const state = await this.backend.createChangelist(this.repoPath(), name);
      this.newChangelistName.set('');
      this.applyChangelistState(state.activeChangelistId, state.changelists, state.shelf);
      this.clearPanelStatus();
    } catch (err) {
      this.reportStatus(err instanceof Error ? err.message : 'Failed to create changelist', true);
    } finally {
      this.busy.set(false);
    }
  }

  async deleteChangelist(id: string): Promise<void> {
    if (!this.backend.deleteChangelist) return;
    this.busy.set(true);
    try {
      const state = await this.backend.deleteChangelist(this.repoPath(), id);
      this.applyChangelistState(state.activeChangelistId, state.changelists, state.shelf);
      this.clearPanelStatus();
    } catch (err) {
      this.reportStatus(err instanceof Error ? err.message : 'Failed to delete changelist', true);
    } finally {
      this.busy.set(false);
    }
  }

  async shelveChangelist(cl: GitChangelist): Promise<void> {
    if (cl.files.length === 0 || !this.backend.shelveChanges) return;
    this.busy.set(true);
    try {
      const state = await this.backend.shelveChanges(
        this.repoPath(),
        `Shelved: ${cl.name}`,
        cl.files,
        true,
      );
      this.applyChangelistState(state.activeChangelistId, state.changelists, state.shelf);
      this.reportStatus(`Shelved changelist "${cl.name}".`, false);
      this.stateChanged.emit();
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Shelve failed';
      this.rebaseStatus.set(msg);
      this.reportStatus(msg, true);
    } finally {
      this.busy.set(false);
    }
  }

  async previewShelf(id: string): Promise<void> {
    if (!this.backend.readShelvedPatch) return;
    try {
      const text = await this.backend.readShelvedPatch(this.repoPath(), id);
      this.shelfPreviewCache.set(id, text);
      this.shelf.update((prev) =>
        prev.map((item) => (item.id === id ? { ...item, preview: text } : item)),
      );
    } catch (err) {
      this.reportStatus(err instanceof Error ? err.message : 'Failed to read shelved patch', true);
    }
  }

  async unshelve(id: string): Promise<void> {
    if (!this.backend.unshelvePatch) return;
    this.busy.set(true);
    try {
      const state = await this.backend.unshelvePatch(this.repoPath(), id, undefined, true);
      this.shelfPreviewCache.delete(id);
      this.applyChangelistState(state.activeChangelistId, state.changelists, state.shelf);
      this.reportStatus('Unshelved patch into working tree.', false);
      this.stateChanged.emit();
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Unshelve failed';
      this.rebaseStatus.set(msg);
      this.reportStatus(msg, true);
    } finally {
      this.busy.set(false);
    }
  }

  resetRebasePlanFromCommits(): void {
    const rows = this.recentCommits();
    // Interactive rebase applies commits oldest-first; leave the base parent below the window.
    const windowSize = Math.min(Math.max(0, rows.length - 1), 12);
    const slice = rows.slice(0, windowSize).reverse();
    this.rebasePlan.set(
      slice.map((r) => ({
        hash: r.commit.hash,
        shortHash: r.commit.shortHash,
        subject: r.commit.subject,
        action: 'pick',
      })),
    );
  }

  setRebaseAction(index: number, event: Event): void {
    const action = (event.target as HTMLSelectElement).value as RebaseActionKind;
    this.rebasePlan.update((prev) =>
      prev.map((row, idx) => (idx === index ? { ...row, action } : row)),
    );
  }

  setRebaseMessage(index: number, event: Event): void {
    const msg = (event.target as HTMLInputElement).value;
    this.rebasePlan.update((prev) =>
      prev.map((row, idx) => (idx === index ? { ...row, newMessage: msg } : row)),
    );
  }

  moveRebaseRow(index: number, delta: -1 | 1): void {
    const target = index + delta;
    this.rebasePlan.update((prev) => {
      if (target < 0 || target >= prev.length) return prev;
      const copy = [...prev];
      const [moved] = copy.splice(index, 1);
      if (moved) copy.splice(target, 0, moved);
      return copy;
    });
  }

  async executeRebase(): Promise<void> {
    const plan = this.rebasePlan();
    if (plan.length === 0) return;
    const baseCommit = `${plan[0].hash}~1`;
    if (!this.backend.executeInteractiveRebase) {
      this.rebaseExecuted.emit(plan);
      return;
    }
    this.busy.set(true);
    try {
      const payload: GitRebasePlanItem[] = plan.map((row) => ({
        hash: row.hash,
        action: row.action,
        subject: row.subject,
        newMessage:
          row.action === 'reword' || row.action === 'squash'
            ? (row.newMessage ?? row.subject)
            : null,
      }));
      const res = await this.backend.executeInteractiveRebase(this.repoPath(), baseCommit, payload);
      this.rebasePaused.set(!res.completed && (res.hasConflicts || res.pausedForEdit));
      if (res.completed) {
        this.rebaseStatus.set(
          `Rebase completed. Recovery backup ref: ${res.recoveryRef} (${res.recoveryCommit.slice(0, 7)}).`,
        );
      } else if (res.pausedForEdit) {
        this.rebaseStatus.set(
          `Rebase paused for edit. Amend changes and click "Continue Rebase" (recovery: ${res.recoveryRef}).`,
        );
      } else if (res.hasConflicts) {
        this.rebaseStatus.set(
          `Rebase stopped due to merge conflicts. Resolve conflicts then click "Continue Rebase" or "Abort Rebase".`,
        );
      }
      this.rebaseExecuted.emit(plan);
      this.stateChanged.emit();
    } catch (err) {
      this.rebaseStatus.set(err instanceof Error ? err.message : 'Interactive rebase failed');
    } finally {
      this.busy.set(false);
    }
  }

  async continueActiveRebase(): Promise<void> {
    if (!this.backend.continueRebase) return;
    this.busy.set(true);
    try {
      const out = await this.backend.continueRebase(this.repoPath());
      this.rebasePaused.set(false);
      this.rebaseStatus.set(out || 'Rebase continued successfully.');
      this.stateChanged.emit();
    } catch (err) {
      this.rebaseStatus.set(err instanceof Error ? err.message : 'Failed to continue rebase');
    } finally {
      this.busy.set(false);
    }
  }

  async abortActiveRebase(): Promise<void> {
    if (!this.backend.abortRebase) return;
    this.busy.set(true);
    try {
      await this.backend.abortRebase(this.repoPath());
      this.rebasePaused.set(false);
      this.rebaseStatus.set('Interactive rebase aborted and HEAD restored.');
      this.stateChanged.emit();
    } catch (err) {
      this.rebaseStatus.set(err instanceof Error ? err.message : 'Failed to abort rebase');
    } finally {
      this.busy.set(false);
    }
  }

  async refreshPrs(): Promise<void> {
    const repo = this.repoPath().trim();
    if (!repo || !this.backend.listPullRequests) return;
    this.busy.set(true);
    this.prStatus.set(null);
    try {
      const list = await this.backend.listPullRequests(repo);
      if (this.repoPath().trim() !== repo) return;
      this.pullRequests.set(list);
      if (list.length > 0) {
        const keep = list.find((p) => p.number === this.selectedPrNumber());
        await this.selectPr((keep ?? list[0]).number);
      } else {
        this.selectedPrNumber.set(null);
        this.selectedPrDetail.set(null);
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to list Pull Requests';
      this.prStatus.set(msg);
      this.reportStatus(msg, true);
    } finally {
      this.busy.set(false);
    }
  }

  async selectPr(prNumber: number): Promise<void> {
    this.selectedPrNumber.set(prNumber);
    this.prDiffText.set('');
    if (!this.backend.getPullRequestDetail) return;
    try {
      const detail = await this.backend.getPullRequestDetail(this.repoPath(), prNumber);
      this.selectedPrDetail.set(detail);
    } catch (err) {
      this.prStatus.set(err instanceof Error ? err.message : 'Failed to load PR details');
    }
  }

  async loadPrDiff(prNumber: number): Promise<void> {
    if (!this.backend.getPullRequestDiff) return;
    this.busy.set(true);
    try {
      const diff = await this.backend.getPullRequestDiff(this.repoPath(), prNumber);
      this.prDiffText.set(diff || 'No diff returned.');
    } catch (err) {
      this.prStatus.set(err instanceof Error ? err.message : 'Failed to load PR diff');
    } finally {
      this.busy.set(false);
    }
  }

  async checkoutPr(pr: GitPullRequestSummary): Promise<void> {
    if (this.backend.checkoutPullRequest) {
      this.busy.set(true);
      try {
        const out = await this.backend.checkoutPullRequest(this.repoPath(), pr.number);
        this.prStatus.set(out || `Checked out PR #${pr.number}`);
        this.stateChanged.emit();
        return;
      } catch (err) {
        this.prStatus.set(err instanceof Error ? err.message : 'PR checkout failed');
      } finally {
        this.busy.set(false);
      }
    }
    this.checkoutPrBranch.emit(pr.sourceBranch);
  }

  async approvePr(prNumber: number): Promise<void> {
    if (!this.backend.approvePullRequest) return;
    this.busy.set(true);
    try {
      const out = await this.backend.approvePullRequest(this.repoPath(), prNumber);
      this.prStatus.set(out || `Approved PR #${prNumber}`);
      await this.refreshPrs();
    } catch (err) {
      this.prStatus.set(err instanceof Error ? err.message : 'PR approval failed');
    } finally {
      this.busy.set(false);
    }
  }

  onMergeStrategyChange(event: Event): void {
    this.mergeStrategy.set((event.target as HTMLSelectElement).value as PrMergeStrategy);
  }

  async mergePr(prNumber: number): Promise<void> {
    if (!this.backend.mergePullRequest) return;
    this.busy.set(true);
    try {
      const out = await this.backend.mergePullRequest(
        this.repoPath(),
        prNumber,
        this.mergeStrategy(),
      );
      this.prStatus.set(out || `Merged PR #${prNumber}`);
      await this.refreshPrs();
      this.stateChanged.emit();
    } catch (err) {
      this.prStatus.set(err instanceof Error ? err.message : 'PR merge failed');
    } finally {
      this.busy.set(false);
    }
  }

  onCommentInput(event: Event): void {
    this.commentDraft.set((event.target as HTMLInputElement).value);
  }

  async addPrComment(event: Event, prNumber: number): Promise<void> {
    event.preventDefault();
    const body = this.commentDraft().trim();
    if (!body || !this.backend.commentPullRequest) return;
    this.busy.set(true);
    try {
      const out = await this.backend.commentPullRequest(this.repoPath(), prNumber, body);
      this.commentDraft.set('');
      this.prStatus.set(out || 'Posted review comment.');
      await this.selectPr(prNumber);
    } catch (err) {
      this.prStatus.set(err instanceof Error ? err.message : 'Failed to post comment');
    } finally {
      this.busy.set(false);
    }
  }
}
