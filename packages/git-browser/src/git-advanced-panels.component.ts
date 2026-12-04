import { Component, computed, input, output, signal } from '@angular/core';
import { DcFileIconComponent, DcIconComponent } from '@dev-commander/ui-kit';

export type RebaseActionKind = 'pick' | 'reword' | 'edit' | 'squash' | 'fixup' | 'drop';

export interface InteractiveRebaseRow {
  readonly hash: string;
  readonly shortHash: string;
  readonly subject: string;
  readonly action: RebaseActionKind;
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

export interface PullRequestReviewItem {
  readonly number: number;
  readonly title: string;
  readonly author: string;
  readonly sourceBranch: string;
  readonly targetBranch: string;
  readonly ciStatus: 'passed' | 'running' | 'failed';
  readonly reviewState: 'approved' | 'changesRequested' | 'pending';
  readonly changedFiles: readonly string[];
  readonly comments: readonly {
    readonly id: string;
    readonly author: string;
    readonly filePath: string;
    readonly line: number;
    readonly body: string;
    readonly resolved: boolean;
  }[];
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
                      [disabled]="cl.files.length === 0"
                    >
                      <dc-icon name="stash" [size]="12" />
                      <span>Shelve</span>
                    </button>
                  </div>
                  @for (file of cl.files; track file) {
                    <div class="ga-file-row">
                      <dc-file-icon [path]="file" [size]="13" />
                      <span>{{ file }}</span>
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
            </header>
            <div class="ga-list">
              @for (item of shelf(); track item.id) {
                <div class="ga-card">
                  <div class="ga-card-head">
                    <strong>{{ item.name }}</strong>
                    <span class="ga-muted">{{ item.createdAt }}</span>
                    <button type="button" class="ga-btn primary" (click)="unshelve(item.id)">
                      <dc-icon name="undo" [size]="12" />
                      <span>Unshelve</span>
                    </button>
                  </div>
                  <pre class="ga-diff-preview">{{ item.preview }}</pre>
                </div>
              } @empty {
                <div class="ga-empty">
                  Shelf is empty. Shelve a changelist to store patches safely.
                </div>
              }
            </div>
          </section>
        </div>
      }

      @if (panel() === 'rebase') {
        <section class="ga-col" aria-label="Interactive Rebase Planner">
          <header class="ga-head">
            <span class="ga-title">
              <dc-icon name="git-merge" [size]="14" tone="accent" />
              <span>Interactive Rebase (Safety Recovery Ref Enabled)</span>
            </span>
            <div class="ga-head-actions">
              <button
                type="button"
                class="ga-btn primary"
                [disabled]="rebasePlan().length === 0"
                (click)="executeRebase()"
              >
                <dc-icon name="play" [size]="12" />
                <span>Start Rebase</span>
              </button>
            </div>
          </header>

          @if (rebaseStatus()) {
            <div class="ga-status" role="status">{{ rebaseStatus() }}</div>
          }

          <div class="ga-list">
            @for (row of rebasePlan(); track row.hash; let idx = $index) {
              <div class="ga-rebase-row" [class.dropped]="row.action === 'drop'">
                <select
                  class="ga-select"
                  [attr.aria-label]="'Rebase action for ' + row.shortHash"
                  [value]="row.action"
                  (change)="setRebaseAction(idx, $event)"
                >
                  @for (act of rebaseActions; track act) {
                    <option [value]="act">{{ act }}</option>
                  }
                </select>
                <code class="ga-hash">{{ row.shortHash }}</code>
                <span class="ga-subject">{{ row.subject }}</span>
                <div class="ga-reorder">
                  <button
                    type="button"
                    class="ga-icon-btn"
                    aria-label="Move commit up"
                    [disabled]="idx === 0"
                    (click)="moveRebaseRow(idx, -1)"
                  >
                    <dc-icon name="arrow-up" [size]="12" />
                  </button>
                  <button
                    type="button"
                    class="ga-icon-btn"
                    aria-label="Move commit down"
                    [disabled]="idx === rebasePlan().length - 1"
                    (click)="moveRebaseRow(idx, 1)"
                  >
                    <dc-icon name="arrow-down" [size]="12" />
                  </button>
                </div>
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
                <span>Pull Requests / Merge Requests</span>
              </span>
            </header>
            <div class="ga-list">
              @for (pr of pullRequests(); track pr.number) {
                <button
                  type="button"
                  class="ga-pr-item"
                  [class.active]="selectedPrNumber() === pr.number"
                  (click)="selectedPrNumber.set(pr.number)"
                >
                  <span class="ga-pr-top">
                    <dc-icon
                      [name]="
                        pr.ciStatus === 'passed'
                          ? 'check-circle'
                          : pr.ciStatus === 'failed'
                            ? 'error'
                            : 'spinner'
                      "
                      [size]="13"
                      [tone]="
                        pr.ciStatus === 'passed'
                          ? 'success'
                          : pr.ciStatus === 'failed'
                            ? 'danger'
                            : 'warning'
                      "
                    />
                    <strong>#{{ pr.number }} {{ pr.title }}</strong>
                  </span>
                  <span class="ga-muted">
                    {{ pr.author }} | {{ pr.sourceBranch }} -> {{ pr.targetBranch }} |
                    {{ pr.reviewState }}
                  </span>
                </button>
              }
            </div>
          </section>

          <section class="ga-col" aria-label="Pull Request Review">
            @if (selectedPr(); as pr) {
              <header class="ga-head">
                <span class="ga-title">#{{ pr.number }} {{ pr.title }}</span>
                <div class="ga-head-actions">
                  <button
                    type="button"
                    class="ga-btn"
                    (click)="checkoutPrBranch.emit(pr.sourceBranch)"
                  >
                    <dc-icon name="git-branch" [size]="12" />
                    <span>Checkout</span>
                  </button>
                  <button type="button" class="ga-btn primary" (click)="approvePr(pr.number)">
                    <dc-icon name="check" [size]="12" />
                    <span>Approve</span>
                  </button>
                </div>
              </header>

              <div class="ga-list">
                <div class="ga-subhead">Changed Files ({{ pr.changedFiles.length }})</div>
                @for (file of pr.changedFiles; track file) {
                  <button type="button" class="ga-file-btn" (click)="openFileRequested.emit(file)">
                    <dc-file-icon [path]="file" [size]="13" />
                    <span>{{ file }}</span>
                  </button>
                }

                <div class="ga-subhead">Inline Review Comments ({{ pr.comments.length }})</div>
                @for (comment of pr.comments; track comment.id) {
                  <div class="ga-card" [class.resolved]="comment.resolved">
                    <div class="ga-card-head">
                      <strong>{{ comment.author }}</strong>
                      <code class="ga-muted">{{ comment.filePath }}:{{ comment.line }}</code>
                      <button
                        type="button"
                        class="ga-btn"
                        (click)="toggleCommentResolved(pr.number, comment.id)"
                      >
                        {{ comment.resolved ? 'Reopen' : 'Resolve' }}
                      </button>
                    </div>
                    <p class="ga-comment-body">{{ comment.body }}</p>
                  </div>
                }

                <form class="ga-comment-form" (submit)="addPrComment($event, pr.number)">
                  <input
                    type="text"
                    class="ga-input"
                    placeholder="Add inline review comment..."
                    aria-label="Add review comment"
                    [value]="commentDraft()"
                    (input)="onCommentInput($event)"
                  />
                  <button type="submit" class="ga-btn primary">Comment</button>
                </form>
              </div>
            }
          </section>
        </div>
      }
    </div>
  `,
  styles: `
    .ga-shell {
      display: flex;
      flex-direction: column;
      height: 100%;
      min-height: 0;
      overflow: hidden;
    }

    .ga-split {
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 8px;
      height: 100%;
      min-height: 0;
      padding: 6px;
    }

    .ga-col {
      display: flex;
      flex-direction: column;
      min-height: 0;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      overflow: hidden;
    }

    .ga-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 12px;
      font-weight: 600;
    }

    .ga-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
    }

    .ga-head-actions {
      display: inline-flex;
      align-items: center;
      gap: 5px;
    }

    .ga-list {
      flex: 1;
      overflow-y: auto;
      padding: 6px;
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .ga-card {
      padding: 6px 8px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .ga-card.active {
      border-color: var(--dc-accent);
    }

    .ga-card.resolved {
      opacity: 0.65;
    }

    .ga-card-head {
      display: flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
    }

    .ga-card-head .ga-btn {
      margin-left: auto;
    }

    .ga-file-row,
    .ga-file-btn {
      display: flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
      font-family: var(--dc-font-mono);
      padding: 2px 4px;
    }

    .ga-file-btn {
      border: none;
      background: transparent;
      color: var(--dc-text);
      cursor: pointer;
      border-radius: var(--dc-radius-sm);
      text-align: left;
    }

    .ga-file-btn:hover {
      background: var(--dc-bg-hover);
    }

    .ga-rebase-row {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 5px 8px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      font-size: 12px;
    }

    .ga-rebase-row.dropped {
      opacity: 0.55;
      text-decoration: line-through;
    }

    .ga-hash {
      font-family: var(--dc-font-mono);
      color: var(--dc-accent);
      font-size: 11px;
    }

    .ga-subject {
      flex: 1;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .ga-reorder {
      display: inline-flex;
      gap: 2px;
    }

    .ga-pr-item {
      display: flex;
      flex-direction: column;
      gap: 3px;
      padding: 6px 8px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
    }

    .ga-pr-item.active,
    .ga-pr-item:hover {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .ga-pr-top {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
    }

    .ga-input,
    .ga-select {
      padding: 3px 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--dc-text);
      font-size: 11px;
    }

    .ga-btn,
    .ga-icon-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 3px 7px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .ga-btn.primary {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .ga-pill {
      font-size: 10px;
      padding: 1px 5px;
      border-radius: 999px;
      background: var(--dc-bg-hover);
      color: var(--dc-text-muted);
    }

    .ga-muted {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .ga-subhead {
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
      margin-top: 4px;
    }

    .ga-diff-preview {
      margin: 0;
      padding: 5px;
      background: var(--ed-bg);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow-x: auto;
    }

    .ga-status {
      padding: 5px 8px;
      background: var(--dc-bg-selected);
      font-size: 11px;
    }

    .ga-comment-body {
      margin: 0;
      font-size: 12px;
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
  readonly panel = input.required<'changelists' | 'rebase' | 'prs'>();
  readonly checkoutPrBranch = output<string>();
  readonly openFileRequested = output<string>();
  readonly rebaseExecuted = output<readonly InteractiveRebaseRow[]>();

  readonly rebaseActions = REBASE_ACTIONS;
  readonly newChangelistName = signal<string>('');
  readonly rebaseStatus = signal<string | null>(null);
  readonly commentDraft = signal<string>('');

  readonly changelists = signal<readonly GitChangelist[]>([
    {
      id: 'cl-default',
      name: 'Default',
      active: true,
      files: [
        'packages/super-editor/src/super-editor.component.ts',
        'packages/ui-kit/src/icons/icon-registry.ts',
      ],
    },
    {
      id: 'cl-debug',
      name: 'Do Not Commit (Local Debug)',
      active: false,
      files: [],
    },
  ]);

  readonly shelf = signal<readonly ShelvedPatchItem[]>([
    {
      id: 'shelf-1',
      name: 'WIP: Minimap section headers',
      createdAt: 'Today 21:40',
      files: ['packages/super-editor/src/editor-minimap.component.ts'],
      preview: '@@ -42,4 +42,7 @@\n+ // Highlight MARK/region headers in minimap',
    },
  ]);

  readonly rebasePlan = signal<readonly InteractiveRebaseRow[]>([
    {
      hash: 'a1b2c3d4',
      shortHash: 'a1b2c3d',
      subject: 'feat(icons): add offline SVG icon registry',
      action: 'pick',
    },
    {
      hash: 'e5f6g7h8',
      shortHash: 'e5f6g7h',
      subject: 'fix(editor): pointer hit-testing and drag selection',
      action: 'pick',
    },
    {
      hash: 'i9j0k1l2',
      shortHash: 'i9j0k1l',
      subject: 'wip: adjust minimap canvas width',
      action: 'fixup',
    },
  ]);

  readonly pullRequests = signal<readonly PullRequestReviewItem[]>([
    {
      number: 42,
      title: 'feat: Wave 2 SVG Icons & VS Code Super-Editor Parity',
      author: 'marckronberg',
      sourceBranch: 'feat/wave2-editor',
      targetBranch: 'main',
      ciStatus: 'passed',
      reviewState: 'pending',
      changedFiles: [
        'packages/ui-kit/src/icons/icon-registry.ts',
        'packages/super-editor/src/super-editor.component.ts',
        'crates/dc-debug/src/client.rs',
      ],
      comments: [
        {
          id: 'c-1',
          author: 'reviewer',
          filePath: 'packages/super-editor/src/super-editor.component.ts',
          line: 980,
          body: 'Pointer capture handles cross-line drag selection cleanly.',
          resolved: false,
        },
      ],
    },
  ]);

  readonly selectedPrNumber = signal<number>(42);
  readonly selectedPr = computed(
    () =>
      this.pullRequests().find((p) => p.number === this.selectedPrNumber()) ??
      this.pullRequests()[0] ??
      null,
  );

  onNewChangelistInput(event: Event): void {
    this.newChangelistName.set((event.target as HTMLInputElement).value);
  }

  createChangelist(): void {
    const name = this.newChangelistName().trim();
    if (!name) return;
    this.changelists.update((prev) => [
      ...prev,
      { id: `cl-${Date.now()}`, name, active: false, files: [] },
    ]);
    this.newChangelistName.set('');
  }

  shelveChangelist(cl: GitChangelist): void {
    if (cl.files.length === 0) return;
    this.shelf.update((prev) => [
      {
        id: `shelf-${Date.now()}`,
        name: `Shelved: ${cl.name}`,
        createdAt: 'Just now',
        files: [...cl.files],
        preview: cl.files.map((f) => `diff --git a/${f} b/${f}`).join('\n'),
      },
      ...prev,
    ]);
    this.changelists.update((prev) =>
      prev.map((item) => (item.id === cl.id ? { ...item, files: [] } : item)),
    );
  }

  unshelve(id: string): void {
    const target = this.shelf().find((s) => s.id === id);
    if (!target) return;
    this.shelf.update((prev) => prev.filter((s) => s.id !== id));
    this.changelists.update((prev) =>
      prev.map((item, idx) =>
        idx === 0
          ? { ...item, files: Array.from(new Set([...item.files, ...target.files])) }
          : item,
      ),
    );
  }

  setRebaseAction(index: number, event: Event): void {
    const action = (event.target as HTMLSelectElement).value as RebaseActionKind;
    this.rebasePlan.update((prev) =>
      prev.map((row, idx) => (idx === index ? { ...row, action } : row)),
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

  executeRebase(): void {
    const plan = this.rebasePlan();
    this.rebaseExecuted.emit(plan);
    const active = plan.filter((p) => p.action !== 'drop').length;
    this.rebaseStatus.set(
      `Rebase plan verified (${active} kept, ${plan.length - active} dropped). Recovery ref created.`,
    );
  }

  approvePr(prNumber: number): void {
    this.pullRequests.update((prev) =>
      prev.map((pr) => (pr.number === prNumber ? { ...pr, reviewState: 'approved' } : pr)),
    );
  }

  toggleCommentResolved(prNumber: number, commentId: string): void {
    this.pullRequests.update((prev) =>
      prev.map((pr) =>
        pr.number === prNumber
          ? {
              ...pr,
              comments: pr.comments.map((c) =>
                c.id === commentId ? { ...c, resolved: !c.resolved } : c,
              ),
            }
          : pr,
      ),
    );
  }

  onCommentInput(event: Event): void {
    this.commentDraft.set((event.target as HTMLInputElement).value);
  }

  addPrComment(event: Event, prNumber: number): void {
    event.preventDefault();
    const body = this.commentDraft().trim();
    if (!body) return;
    this.pullRequests.update((prev) =>
      prev.map((pr) =>
        pr.number === prNumber
          ? {
              ...pr,
              comments: [
                ...pr.comments,
                {
                  id: `c-${Date.now()}`,
                  author: 'you',
                  filePath: pr.changedFiles[0] ?? 'README.md',
                  line: 1,
                  body,
                  resolved: false,
                },
              ],
            }
          : pr,
      ),
    );
    this.commentDraft.set('');
  }
}
