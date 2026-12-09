import { Component, ElementRef, effect, inject, viewChild } from '@angular/core';
import { FileCompareComponent } from '@dev-commander/file-compare';
import { DataGridComponent, DcFileIconComponent, DcIconComponent } from '@dev-commander/ui-kit';
import { GIT_BROWSER_HOST } from './git-browser.renderers';

@Component({
  selector: 'dc-git-log-view',
  imports: [DataGridComponent, DcFileIconComponent, DcIconComponent, FileCompareComponent],
  host: { style: 'display: contents' },
  styleUrls: ['./git-browser-shared.css', './git-log-view.component.css'],
  template: `
    <!-- TAB 1: 3-COLUMN GIT LOG (img_git.png) -->
    @if (gb.isGitRepo() && !gb.activeHistoryTabId() && gb.activeTab() === 'log') {
      <div
        class="dc-gb-log-layout"
        [style.--dc-gb-branch-w.px]="gb.branchPaneWidth()"
        [style.--dc-gb-detail-w.px]="gb.detailPaneWidth()"
      >
        <!-- Column 1: Searchable Branch / Tag Tree -->
        <aside class="dc-gb-branch-pane" aria-label="Branches and Tags">
          <div class="dc-gb-pane-header">
            <div class="dc-gb-search-box">
              <dc-icon name="search" [size]="13" tone="muted" />
              <input
                #branchSearchInput
                type="search"
                class="dc-gb-input"
                aria-label="Filter branches and tags"
                placeholder="Search branches..."
                [value]="gb.branchSearch()"
                (input)="gb.onBranchSearchInput($event)"
              />
            </div>
            <button
              type="button"
              class="dc-gb-btn compact icon-only"
              aria-label="Create new branch"
              title="Create new branch"
              (click)="gb.toggleNewBranchForm()"
            >
              <dc-icon name="plus" [size]="13" />
            </button>
          </div>

          @if (gb.showNewBranchForm()) {
            <div class="dc-gb-inline-form">
              <input
                #newBranchInput
                type="text"
                class="dc-gb-input"
                aria-label="New branch name"
                placeholder="feat/my-branch"
                [value]="gb.newBranchName()"
                (input)="gb.onNewBranchInput($event)"
                (keydown.enter)="gb.createNewBranch()"
                (keydown.escape)="gb.showNewBranchForm.set(false)"
              />
              <div class="dc-gb-inline-actions">
                <button
                  type="button"
                  class="dc-gb-btn primary compact"
                  (click)="gb.createNewBranch()"
                >
                  <dc-icon name="check" [size]="12" />
                  <span>Create</span>
                </button>
                <button type="button" class="dc-gb-btn compact" (click)="gb.toggleNewBranchForm()">
                  <dc-icon name="close" [size]="12" />
                  <span>Cancel</span>
                </button>
              </div>
            </div>
          }

          <div class="dc-gb-branch-tree" role="tree" aria-label="Branch hierarchy">
            <div
              class="dc-gb-tree-item"
              role="treeitem"
              [attr.aria-selected]="gb.selectedBranchFilter() === ''"
            >
              <button
                type="button"
                class="dc-gb-tree-row"
                [class.selected]="gb.selectedBranchFilter() === ''"
                (click)="gb.selectBranchFilter('')"
              >
                <dc-icon name="git-branch" [size]="14" tone="muted" />
                <span class="dc-gb-tree-label">All Branches</span>
                <span class="dc-gb-tree-meta">{{ gb.branches().length }}</span>
              </button>
            </div>

            @for (item of gb.visibleBranchTree(); track item.node.id) {
              <div
                class="dc-gb-tree-item"
                role="treeitem"
                [attr.aria-selected]="
                  !item.node.isFolder && gb.selectedBranchFilter() === (item.node.fullName ?? '')
                "
                [attr.aria-expanded]="item.node.isFolder ? item.expanded : null"
                [style.padding-left.px]="4 + item.depth * 12"
              >
                @if (item.node.isFolder) {
                  <button
                    type="button"
                    class="dc-gb-tree-row folder"
                    (click)="gb.toggleBranchFolder(item.node.id)"
                  >
                    <dc-icon
                      [name]="item.expanded ? 'chevron-down' : 'chevron-right'"
                      [size]="13"
                      tone="muted"
                    />
                    <dc-icon
                      [name]="gb.branchNodeIcon(item.node, item.expanded)"
                      [size]="14"
                      [tone]="gb.branchNodeTone(item.node)"
                    />
                    <span class="dc-gb-tree-label">{{ item.node.label }}</span>
                    <span class="dc-gb-tree-meta">{{ item.node.children.length }}</span>
                  </button>
                } @else {
                  <button
                    type="button"
                    class="dc-gb-tree-row leaf"
                    [class.selected]="gb.selectedBranchFilter() === (item.node.fullName ?? '')"
                    [class.head]="item.node.isHead"
                    (click)="gb.selectBranchFilter(item.node.fullName ?? '')"
                  >
                    @if (item.node.isHead) {
                      <span
                        class="dc-gb-head-circle"
                        aria-hidden="true"
                        title="Checked-out branch (HEAD)"
                      ></span>
                    }
                    <dc-icon
                      [name]="gb.branchNodeIcon(item.node, false)"
                      [size]="14"
                      [tone]="gb.branchNodeTone(item.node)"
                    />
                    <span class="dc-gb-tree-label">{{ item.node.label }}</span>
                  </button>
                  @if (item.node.kind === 'local' && !item.node.isHead && item.node.fullName) {
                    <div class="dc-gb-tree-actions" role="group" aria-label="Branch actions">
                      <button
                        type="button"
                        class="dc-gb-tree-action"
                        title="Checkout {{ item.node.fullName }}"
                        (click)="gb.checkoutBranch(item.node.fullName)"
                      >
                        Checkout
                      </button>
                      <button
                        type="button"
                        class="dc-gb-tree-action"
                        title="Merge {{ item.node.fullName }} into HEAD"
                        (click)="gb.mergeSelectedBranch(item.node.fullName)"
                      >
                        Merge
                      </button>
                      <button
                        type="button"
                        class="dc-gb-tree-action"
                        title="Delete branch {{ item.node.fullName }}"
                        (click)="gb.requestDeleteBranch(item.node.fullName)"
                      >
                        Del
                      </button>
                    </div>
                  }
                  @if (item.node.kind === 'tag' && item.node.fullName) {
                    <div class="dc-gb-tree-actions" role="group" aria-label="Tag actions">
                      <button
                        type="button"
                        class="dc-gb-tree-action"
                        title="Delete tag {{ item.node.fullName }}"
                        (click)="gb.deleteTag(item.node.fullName)"
                      >
                        Del
                      </button>
                    </div>
                  }
                }
              </div>
            }
          </div>
        </aside>

        <div
          class="dc-gb-sash dc-gb-sash-branch"
          role="separator"
          tabindex="0"
          aria-label="Resize branches pane"
          aria-orientation="vertical"
          [attr.aria-valuenow]="gb.branchPaneWidth()"
          aria-valuemin="140"
          aria-valuemax="520"
          (pointerdown)="gb.startPaneResize($event, 'branch')"
          (dblclick)="gb.branchPaneWidth.set(230)"
          (keydown)="gb.onPaneSashKeydown($event, 'branch')"
        ></div>

        <!-- Column 2: Filter Bar + Virtualized GuiExpert Table Commit Graph -->
        <div class="dc-gb-center-pane">
          <div class="dc-gb-filter-bar" role="search" aria-label="Filter commits">
            <div class="dc-gb-search-box filter-text">
              <dc-icon name="search" [size]="13" tone="muted" />
              <input
                type="search"
                class="dc-gb-input"
                aria-label="Filter commits by text or hash"
                placeholder="Text or hash"
                [value]="gb.filterText()"
                (input)="gb.onFilterTextInput($event)"
              />
            </div>
            <button
              type="button"
              class="dc-gb-toggle-btn"
              [class.active]="gb.filterRegex()"
              [attr.aria-pressed]="gb.filterRegex()"
              aria-label="Use regular expression"
              title="Use regular expression"
              (click)="gb.toggleFilterRegex()"
            >
              <dc-icon name="regex" [size]="13" />
            </button>
            <button
              type="button"
              class="dc-gb-toggle-btn"
              [class.active]="gb.filterCaseSensitive()"
              [attr.aria-pressed]="gb.filterCaseSensitive()"
              aria-label="Match case"
              title="Match case"
              (click)="gb.toggleFilterCase()"
            >
              <dc-icon name="case-sensitive" [size]="13" />
            </button>

            <select
              class="dc-gb-select"
              aria-label="Filter by branch"
              [value]="gb.selectedBranchFilter()"
              (change)="gb.onBranchSelectChange($event)"
            >
              <option value="">Branch: All</option>
              @for (br of gb.branches(); track br.kind + ':' + br.name) {
                <option [value]="br.name">{{ br.name }}</option>
              }
            </select>

            <select
              class="dc-gb-select"
              aria-label="Filter by author"
              [value]="gb.filterAuthor()"
              (change)="gb.onAuthorSelectChange($event)"
            >
              <option value="">User: All</option>
              @for (author of gb.uniqueAuthors(); track author) {
                <option [value]="author">{{ author }}</option>
              }
            </select>

            @if (gb.filterFilePath()) {
              <span class="dc-gb-file-filter-chip" title="Filtered by file history">
                <span>File: {{ gb.filterFilePath() }}</span>
                <button
                  type="button"
                  class="dc-gb-chip-clear"
                  aria-label="Clear file history filter"
                  (click)="gb.filterFilePath.set('')"
                >
                  <dc-icon name="close" [size]="11" />
                </button>
              </span>
            }

            @if (gb.hasActiveFilters()) {
              <button
                type="button"
                class="dc-gb-btn compact"
                title="Clear commit filters"
                (click)="gb.clearFilters()"
              >
                <dc-icon name="close" [size]="12" />
                <span>Clear</span>
              </button>
            }

            <span class="dc-gb-count">{{ gb.commitRows().length }} commits</span>
            @if (gb.hasMoreCommits()) {
              <button
                type="button"
                class="dc-gb-btn compact"
                title="Load 500 more commits"
                (click)="gb.loadMoreCommits()"
              >
                <span>Load More</span>
              </button>
            }
          </div>

          <div class="dc-gb-grid-host">
            <dc-data-grid
              [tableModel]="gb.commitTableModel()"
              [tableOptions]="gb.commitTableOptions"
              ariaLabel="Git commit log with Metro branch graph"
              [(tableApi)]="gb.commitTableApi"
            />
          </div>
        </div>

        <div
          class="dc-gb-sash dc-gb-sash-detail"
          role="separator"
          tabindex="0"
          aria-label="Resize commit details pane"
          aria-orientation="vertical"
          [attr.aria-valuenow]="gb.detailPaneWidth()"
          aria-valuemin="200"
          aria-valuemax="680"
          (pointerdown)="gb.startPaneResize($event, 'detail')"
          (dblclick)="gb.detailPaneWidth.set(360)"
          (keydown)="gb.onPaneSashKeydown($event, 'detail')"
        ></div>

        <!-- Column 3: Commit Details + Changed Files + Inline File Compare -->
        <aside class="dc-gb-detail-pane" aria-label="Commit details">
          @if (gb.selectedDetail(); as detail) {
            <div
              class="dc-gb-detail-header"
              draggable="true"
              data-testid="git-commit-drag-context"
              title="Drag commit into AI Chat or Agent to attach as @commit context"
              (dragstart)="gb.onCommitDragStart($event, detail.commit.hash, detail.commit.subject)"
            >
              <div class="dc-gb-detail-subject">{{ detail.commit.subject }}</div>
              @if (detail.body && detail.body !== detail.commit.subject) {
                <p class="dc-gb-detail-body">{{ detail.body }}</p>
              }
              <div class="dc-gb-detail-meta">
                <div class="dc-gb-meta-row">
                  <span class="dc-gb-meta-key">Hash</span>
                  <code class="dc-gb-hash">{{ detail.commit.shortHash }}</code>
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    title="Copy full commit hash"
                    (click)="gb.copyHash(detail.commit.hash)"
                  >
                    <dc-icon
                      [name]="gb.copiedHash() === detail.commit.hash ? 'check' : 'copy'"
                      [size]="12"
                    />
                    <span>{{ gb.copiedHash() === detail.commit.hash ? 'Copied' : 'Copy' }}</span>
                  </button>
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    title="Generate patch from commit"
                    (click)="gb.createPatchForCommit(detail.commit.hash)"
                  >
                    <dc-icon name="git-diff" [size]="12" />
                    <span>Patch</span>
                  </button>
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    title="Cherry-pick commit onto HEAD"
                    (click)="gb.cherryPickCommit(detail.commit.hash)"
                  >
                    <span>Cherry-Pick</span>
                  </button>
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    title="Revert commit"
                    (click)="gb.revertCommitAction(detail.commit.hash)"
                  >
                    <span>Revert</span>
                  </button>
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    title="Reset branch to this commit (mixed)"
                    (click)="gb.requestResetToCommit(detail.commit.hash, 'mixed')"
                  >
                    <span>Reset</span>
                  </button>
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    title="Create tag on this commit"
                    (click)="gb.openTagDialog(detail.commit.hash)"
                  >
                    <dc-icon name="tag" [size]="12" />
                    <span>Tag</span>
                  </button>
                  <button
                    type="button"
                    class="dc-gb-btn compact"
                    data-testid="git-ai-explain-btn"
                    [disabled]="!gb.aiAvailable() || gb.aiBusy()"
                    [title]="
                      gb.aiAvailable()
                        ? 'Explain changes in this commit using AI'
                        : gb.aiDisabledHint()
                    "
                    (click)="gb.explainChangesWithAi(detail.commit.hash)"
                  >
                    <dc-icon
                      name="sparkles"
                      [size]="12"
                      [tone]="gb.aiAvailable() ? 'accent' : 'muted'"
                    />
                    <span>Explain Changes</span>
                  </button>
                </div>
                <div class="dc-gb-meta-row">
                  <span class="dc-gb-meta-key">Author</span>
                  <span>{{ detail.commit.author }} &lt;{{ detail.authorEmail }}&gt;</span>
                </div>
                <div class="dc-gb-meta-row">
                  <span class="dc-gb-meta-key">Date</span>
                  <span>{{ gb.formatTimestamp(detail.commit.timestamp) }}</span>
                </div>
                @if (detail.commit.refs.length > 0) {
                  <div class="dc-gb-ref-pills">
                    @for (refName of detail.commit.refs; track refName) {
                      <span class="dc-gb-ref-pill" [class.head]="refName === 'HEAD'">
                        <dc-icon [name]="gb.refIcon(refName)" [size]="11" />
                        <span>{{ refName }}</span>
                      </span>
                    }
                  </div>
                }
              </div>
            </div>

            <div class="dc-gb-files-section">
              <div class="dc-gb-section-title">
                <dc-icon name="git-diff" [size]="12" tone="muted" />
                <span>Changed Files ({{ detail.changedFiles.length }})</span>
              </div>
              <div class="dc-gb-file-list" role="list">
                @for (file of detail.changedFiles; track file.path) {
                  <div role="listitem">
                    <button
                      type="button"
                      class="dc-gb-file-row"
                      [class.selected]="gb.activeLogDiff()?.path === file.path"
                      (click)="gb.openCommitFileDiff(detail.commit.hash, file)"
                    >
                      <span class="dc-gb-status-chip" [attr.data-status]="file.status">
                        {{ gb.statusLetter(file.status) }}
                      </span>
                      <dc-file-icon [path]="file.path" [size]="14" />
                      <span class="dc-gb-file-path" [title]="file.path">{{ file.path }}</span>
                      <span class="dc-gb-diffstat">
                        <span class="add">+{{ file.additions }}</span>
                        <span class="del">-{{ file.deletions }}</span>
                      </span>
                    </button>
                  </div>
                }
              </div>
            </div>

            @if (gb.activeLogDiff(); as diffPair) {
              <div class="dc-gb-inline-diff">
                <div class="dc-gb-inline-diff-bar">
                  <span class="dc-gb-section-title">
                    <dc-icon name="git-diff" [size]="12" tone="accent" />
                    <span>Diff: {{ diffPair.path }}</span>
                  </span>
                  <div class="dc-gb-inline-actions">
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      title="Open file in Super-Editor"
                      (click)="gb.openFileRequested.emit(diffPair.path)"
                    >
                      <dc-icon name="file" [size]="12" />
                      <span>Open File</span>
                    </button>
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      aria-label="Close file diff"
                      title="Close Diff"
                      (click)="gb.closeCommitFileDiff()"
                    >
                      <dc-icon name="close" [size]="12" />
                      <span>Close Diff</span>
                    </button>
                  </div>
                </div>
                <div class="dc-gb-compare-wrap">
                  <dc-file-compare
                    [mode]="'unified'"
                    [leftLabel]="diffPair.leftLabel"
                    [rightLabel]="diffPair.rightLabel"
                    [leftContent]="diffPair.leftContent"
                    [rightContent]="diffPair.rightContent"
                    [inlineReviewComments]="gb.reviewCommentsForFile(diffPair.path)"
                    (fixReviewCommentRequested)="gb.onInlineDiffReviewFixWithAgent($event)"
                  />
                </div>
              </div>
            }
          } @else {
            <div class="dc-gb-empty">Select a commit in the log to inspect details and diffs.</div>
          }
        </aside>
      </div>
    }
  `,
})
export class GitLogViewComponent {
  readonly gb = inject(GIT_BROWSER_HOST);
  private readonly branchSearchInputRef =
    viewChild<ElementRef<HTMLInputElement>>('branchSearchInput');
  private readonly newBranchInputRef = viewChild<ElementRef<HTMLInputElement>>('newBranchInput');

  constructor() {
    effect(() => {
      if (this.gb.showNewBranchForm()) {
        queueMicrotask(() => this.newBranchInputRef()?.nativeElement.focus());
      }
    });
  }

  focusBranchSearch(): void {
    queueMicrotask(() => {
      const el = this.branchSearchInputRef()?.nativeElement;
      el?.focus();
      el?.select();
    });
  }

  focusNewBranchInput(): void {
    queueMicrotask(() => this.newBranchInputRef()?.nativeElement.focus());
  }
}
