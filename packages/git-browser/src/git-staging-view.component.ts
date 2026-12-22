import { Component, ElementRef, computed, effect, inject, viewChild } from '@angular/core';
import { FileCompareComponent } from '@dev-commander/file-compare';
import { DcFileIconComponent, DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { GitBrowserScopeService } from './git-browser-scope.service';
import { GIT_BROWSER_HOST } from './git-browser.renderers';

@Component({
  selector: 'dc-git-staging-view',
  imports: [DcFileIconComponent, DcIconComponent, FileCompareComponent],
  host: { style: 'display: contents' },
  styleUrls: ['./git-browser-shared.css', './git-staging-view.component.css'],
  template: `
    <!-- TAB 2: COMMIT / UNCOMMITTED CHANGES PANEL -->
    @if (gb.isGitRepo() && !gb.activeHistoryTabId() && gb.activeTab() === 'commit') {
      <div class="dc-gb-commit-layout" [style.--dc-gb-staging-w.px]="gb.stagingPaneWidth()">
        <div class="dc-gb-staging-pane">
          <div class="dc-gb-section-bar">
            <span class="dc-gb-section-title">
              <dc-icon name="git-diff" [size]="12" tone="muted" />
              <span
                >Changes ({{ gb.status().files.length }} total, {{ gb.stagedCount() }} staged)</span
              >
            </span>
            <div class="dc-gb-inline-actions">
              <button
                type="button"
                class="dc-gb-btn compact"
                title="Stage all modified files"
                (click)="scope.stageAll()"
              >
                <dc-icon name="plus" [size]="12" />
                <span>Stage All</span>
              </button>
              <button
                type="button"
                class="dc-gb-btn compact"
                title="Unstage all staged files"
                (click)="scope.unstageAll()"
              >
                <dc-icon name="minus" [size]="12" />
                <span>Unstage All</span>
              </button>
            </div>
          </div>

          @if (scope.scope(); as activeScope) {
            <div class="dc-gb-scope-bar">
              <span class="dc-gb-scope-chip" data-testid="git-scope-chip">
                <dc-icon [name]="activeScope.isDir ? 'folder' : 'file'" [size]="12" tone="accent" />
                <span class="dc-gb-scope-text">{{
                  i18n.t('git.scope.label', { path: scope.scopeLabel() })
                }}</span>
                <button
                  type="button"
                  class="dc-gb-scope-clear"
                  [attr.aria-label]="i18n.t('git.scope.clear')"
                  [title]="i18n.t('git.scope.clear')"
                  (click)="scope.clear()"
                >
                  <dc-icon name="close" [size]="11" />
                </button>
              </span>
              @if (scope.outsideStagedCount() > 0) {
                <span class="dc-gb-scope-hint" data-testid="git-scope-outside-hint" role="note">{{
                  i18n.t('git.scope.outsideStaged', { count: scope.outsideStagedCount() })
                }}</span>
              }
            </div>
          }

          <div class="dc-gb-staging-list">
            @if (gb.status().files.length === 0) {
              <div class="dc-gb-empty">Working tree is clean.</div>
            } @else if (scope.visibleFiles().length === 0) {
              <div class="dc-gb-empty">{{ i18n.t('git.scope.empty') }}</div>
            } @else {
              @for (file of scope.visibleFiles(); track file.path) {
                <div
                  class="dc-gb-stage-row"
                  [class.selected]="gb.activeWorkingDiff()?.path === file.path"
                >
                  <input
                    type="checkbox"
                    [checked]="file.staged"
                    [attr.aria-label]="'Stage ' + file.path"
                    (change)="gb.toggleFileStage(file)"
                  />
                  <button
                    type="button"
                    class="dc-gb-stage-file-btn"
                    (click)="gb.inspectWorkingFile(file.path)"
                  >
                    <span class="dc-gb-status-chip" [attr.data-status]="file.status">
                      {{ gb.statusLetter(file.status) }}
                    </span>
                    <dc-file-icon [path]="file.path" [size]="14" />
                    <span class="dc-gb-file-path">{{ file.path }}</span>
                    <span class="dc-gb-stage-tag">
                      {{ file.staged ? 'Staged' : 'Unstaged' }}
                    </span>
                  </button>
                  @if (file.status === 'conflicted') {
                    <button
                      type="button"
                      class="dc-gb-btn compact primary"
                      title="Resolve merge conflicts in 3-way merge"
                      (click)="gb.openConflictMerge(file.path)"
                    >
                      <span>Resolve</span>
                    </button>
                  } @else {
                    <button
                      type="button"
                      class="dc-gb-icon-btn"
                      [attr.aria-label]="'Discard changes in ' + file.path"
                      title="Discard changes (Rollback)"
                      (click)="gb.requestRollbackFile(file.path)"
                    >
                      <dc-icon name="undo" [size]="12" tone="danger" />
                    </button>
                  }
                  <button
                    type="button"
                    class="dc-gb-icon-btn"
                    [attr.aria-label]="(file.staged ? 'Unstage ' : 'Stage ') + file.path"
                    [title]="file.staged ? 'Unstage file' : 'Stage file'"
                    (click)="gb.toggleFileStage(file)"
                  >
                    <dc-icon
                      [name]="file.staged ? 'minus' : 'plus'"
                      [size]="12"
                      [tone]="file.staged ? 'warning' : 'success'"
                    />
                  </button>
                </div>
              }
            }
          </div>

          <!-- Conventional Commit Templates & Message Composer -->
          <div class="dc-gb-composer">
            <div class="dc-gb-templates" role="group" aria-label="Conventional commit templates">
              @for (tpl of gb.conventionalTemplates; track tpl.prefix) {
                <button
                  type="button"
                  class="dc-gb-chip-btn"
                  (click)="gb.applyConventionalTemplate(tpl.prefix)"
                >
                  {{ tpl.label }}
                </button>
              }
              <button
                type="button"
                class="dc-gb-chip-btn ai"
                data-testid="git-ai-commit-btn"
                [disabled]="!gb.aiAvailable() || gb.aiBusy()"
                [title]="
                  gb.aiAvailable()
                    ? 'Generate commit message from staged diff using configured AI provider'
                    : gb.aiDisabledHint()
                "
                (click)="gb.generateAiCommitMessage()"
              >
                <dc-icon
                  name="sparkles"
                  [size]="12"
                  [tone]="gb.aiAvailable() ? 'accent' : 'muted'"
                />
                <span>{{ gb.aiBusy() ? 'Generating...' : 'AI Commit Message' }}</span>
              </button>
            </div>
            @if (!gb.aiAvailable()) {
              <div class="dc-gb-ai-disabled-hint" data-testid="git-ai-disabled-hint" role="note">
                {{ gb.aiDisabledHint() }}
              </div>
            }

            <textarea
              #commitMessage
              class="dc-gb-textarea"
              rows="4"
              aria-label="Commit message"
              placeholder="Write a commit message (e.g. feat(git): add Metro graph)..."
              [value]="gb.commitMessage()"
              (input)="gb.onCommitMessageInput($event)"
            ></textarea>

            <div class="dc-gb-composer-footer">
              <label class="dc-gb-checkbox-label">
                <input
                  type="checkbox"
                  [checked]="gb.amendCommit()"
                  (change)="gb.onAmendChange($event)"
                />
                Amend
              </label>

              <div class="dc-gb-inline-actions">
                <button
                  type="button"
                  class="dc-gb-btn primary"
                  [disabled]="!gb.canCommit()"
                  [title]="commitDisabledReason() ?? 'Commit staged changes'"
                  (click)="gb.submitCommit(false)"
                >
                  <dc-icon name="git-commit" [size]="13" />
                  <span>Commit</span>
                </button>
                <button
                  type="button"
                  class="dc-gb-btn"
                  [disabled]="!gb.canCommit()"
                  [title]="commitDisabledReason() ?? 'Commit staged changes and push to remote'"
                  (click)="gb.submitCommit(true)"
                >
                  <dc-icon name="upload" [size]="13" />
                  <span>Commit and Push</span>
                </button>
              </div>
            </div>
            @if (commitHintMessage(); as hint) {
              <div class="dc-gb-commit-hint" data-testid="git-commit-disabled-hint" role="note">
                {{ hint }}
              </div>
            }
          </div>
        </div>

        <div
          class="dc-gb-sash"
          role="separator"
          tabindex="0"
          aria-label="Resize staging pane"
          aria-orientation="vertical"
          [attr.aria-valuenow]="gb.stagingPaneWidth()"
          aria-valuemin="240"
          aria-valuemax="680"
          (pointerdown)="gb.startPaneResize($event, 'staging')"
          (dblclick)="gb.stagingPaneWidth.set(380)"
          (keydown)="gb.onPaneSashKeydown($event, 'staging')"
        ></div>

        <!-- Right Preview: Working Tree Diff, Hunk/Line Staging, or Blame -->
        <div class="dc-gb-working-preview">
          <div class="dc-gb-section-bar">
            <span class="dc-gb-section-title">
              <dc-icon
                [name]="gb.workingPreviewMode() === 'blame' ? 'history' : 'git-diff'"
                [size]="12"
                tone="accent"
              />
              <span>
                {{
                  gb.activeWorkingDiff()
                    ? (gb.workingPreviewMode() === 'blame'
                        ? 'Blame: '
                        : gb.workingPreviewMode() === 'hunks'
                          ? 'Hunks: '
                          : 'Diff: ') + gb.activeWorkingDiff()?.path
                    : 'Select a modified file to preview diff, stage hunks, or blame'
                }}
              </span>
            </span>
            @if (gb.activeWorkingDiff(); as pair) {
              <div class="dc-gb-inline-actions">
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  [class.primary]="gb.workingPreviewMode() === 'diff'"
                  (click)="gb.setWorkingPreviewMode('diff')"
                >
                  <span>Diff</span>
                </button>
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  [class.primary]="gb.workingPreviewMode() === 'hunks'"
                  (click)="gb.setWorkingPreviewMode('hunks')"
                >
                  <span>Hunks &amp; Lines</span>
                </button>
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  [class.primary]="gb.workingPreviewMode() === 'blame'"
                  (click)="gb.setWorkingPreviewMode('blame')"
                >
                  <span>Blame</span>
                </button>
                <button
                  type="button"
                  class="dc-gb-btn compact"
                  title="Open file in Super-Editor"
                  (click)="gb.openFileRequested.emit(pair.path)"
                >
                  <dc-icon name="file" [size]="12" />
                  <span>Open</span>
                </button>
              </div>
            }
          </div>

          @if (gb.activeWorkingDiff(); as pair) {
            @if (gb.workingPreviewMode() === 'blame') {
              <div class="dc-gb-blame-table" role="region" aria-label="Git blame annotations">
                @for (line of gb.blameLines(); track line.lineNumber) {
                  <div class="dc-gb-blame-row">
                    <span class="dc-gb-blame-hash">{{ line.shortHash }}</span>
                    <span class="dc-gb-blame-author">{{ line.author }}</span>
                    <span class="dc-gb-blame-date">{{ line.timestamp }}</span>
                    <span class="dc-gb-blame-ln">{{ line.lineNumber }}</span>
                    <code class="dc-gb-blame-code">{{ line.content }}</code>
                  </div>
                }
              </div>
            } @else if (gb.workingPreviewMode() === 'hunks') {
              <div class="dc-gb-hunk-panel" role="region" aria-label="Hunk and line staging">
                @for (hunk of gb.activeWorkingHunks(); track $index; let hIdx = $index) {
                  <div class="dc-gb-hunk-card">
                    <div class="dc-gb-hunk-header">
                      <code class="dc-gb-hash">
                        @@ -{{ hunk.oldStart }},{{ hunk.oldCount }} +{{ hunk.newStart }},{{
                          hunk.newCount
                        }}
                        @@
                      </code>
                      <div class="dc-gb-inline-actions">
                        <button
                          type="button"
                          class="dc-gb-btn compact primary"
                          (click)="gb.stageHunk(hunk, false)"
                        >
                          <span>Stage Hunk</span>
                        </button>
                        @if (gb.selectedLineCountForHunk(hIdx) > 0) {
                          <button
                            type="button"
                            class="dc-gb-btn compact"
                            (click)="gb.stageHunk(hunk, true, hIdx)"
                          >
                            <span>Stage {{ gb.selectedLineCountForHunk(hIdx) }} Line(s)</span>
                          </button>
                        }
                        <button
                          type="button"
                          class="dc-gb-btn compact"
                          (click)="gb.unstageHunk(hunk)"
                        >
                          <span>Unstage Hunk</span>
                        </button>
                        <button
                          type="button"
                          class="dc-gb-btn compact danger"
                          (click)="gb.revertHunk(hunk)"
                        >
                          <span>Revert Hunk</span>
                        </button>
                      </div>
                    </div>
                    <div class="dc-gb-hunk-lines">
                      @for (line of hunk.lines; track $index; let lIdx = $index) {
                        <div
                          class="dc-gb-hunk-line"
                          [class.add]="line.startsWith('+')"
                          [class.del]="line.startsWith('-')"
                        >
                          @if (line.startsWith('+') || line.startsWith('-')) {
                            <input
                              type="checkbox"
                              [checked]="gb.isHunkLineSelected(hIdx, lIdx)"
                              [attr.aria-label]="'Select diff line ' + (lIdx + 1)"
                              (change)="gb.toggleHunkLineSelection(hIdx, lIdx)"
                            />
                          } @else {
                            <span class="dc-gb-hunk-spacer"></span>
                          }
                          <code>{{ line }}</code>
                        </div>
                      }
                    </div>
                  </div>
                } @empty {
                  <div class="dc-gb-empty">
                    No unstaged unified hunks for this file (it may be untracked or fully staged).
                  </div>
                }
              </div>
            } @else {
              <div class="dc-gb-compare-wrap full">
                <dc-file-compare
                  [mode]="'sideBySide'"
                  [leftLabel]="pair.leftLabel"
                  [rightLabel]="pair.rightLabel"
                  [rightPath]="gb.resolveWorkingFileFullPath(pair.path)"
                  [leftContent]="pair.leftContent"
                  [rightContent]="pair.rightContent"
                  [inlineReviewComments]="gb.reviewCommentsForFile(pair.path)"
                  (leftContentChange)="gb.onWorkingCompareLeftChange($event)"
                  (rightContentChange)="gb.onWorkingCompareRightChange($event)"
                  (saveFileRequested)="gb.onWorkingCompareSave($event)"
                  (fixReviewCommentRequested)="gb.onInlineDiffReviewFixWithAgent($event)"
                />
              </div>
            }
          } @else {
            <div class="dc-gb-empty">
              Click any changed file on the left to inspect its inline diff, stage hunks/lines, or
              view blame annotations.
            </div>
          }
        </div>
      </div>
    }
  `,
})
export class GitStagingViewComponent {
  readonly gb = inject(GIT_BROWSER_HOST);
  readonly scope = inject(GitBrowserScopeService);
  readonly i18n = inject(I18nService);
  private readonly commitMessage = viewChild<ElementRef<HTMLTextAreaElement>>('commitMessage');
  private handledFocusRequest = 0;

  readonly commitDisabledReason = computed<string | null>(() => {
    if (this.gb.canCommit()) {
      return null;
    }
    if (!this.gb.amendCommit()) {
      if (this.gb.dirtyCount() === 0) {
        return 'No uncommitted changes (working tree is clean)';
      }
      if (this.gb.stagedCount() === 0) {
        return 'Stage at least one file first (click "Stage All" or check a file above)';
      }
    }
    if (this.gb.commitMessage().trim().length === 0) {
      return 'Enter a commit message first';
    }
    return null;
  });

  readonly commitHintMessage = computed<string | null>(() => {
    if (this.gb.canCommit() || this.gb.amendCommit()) {
      return null;
    }
    if (this.gb.dirtyCount() > 0 && this.gb.stagedCount() === 0) {
      return 'Stage changes first (click "Stage All" or check files above) to enable Commit & Push.';
    }
    return null;
  });

  constructor() {
    effect(() => {
      const request = this.scope.focusMessageRequest();
      const field = this.commitMessage()?.nativeElement;
      if (field && request > this.handledFocusRequest) {
        this.handledFocusRequest = request;
        field.focus();
      }
    });
  }
}
