import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DataGridComponent, DcIconComponent } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px140,
  px180,
  px80,
} from '@guiexpert/table';
import {
  AgentSessionConflictEvent,
  AgentSessionGlobalSettings,
  AgentSessionKind,
  ManagedAgentSession,
  ManagedSessionStatus,
  ManagedSessionSummary,
  MultiAgentTargetSpec,
  SessionGateConfig,
  SessionGateStatus,
  SessionGateSuiteResult,
  SessionIntegrationStrategy,
  SessionIsolationMode,
  WorktreeBasePolicy,
} from './agent-sessions.models';
import { AgentSessionsService, AgentSessionsSubView } from './agent-sessions.service';
import { AiDiffReviewRequest, BackendAiFilePatch } from './ai-agent.models';
import { AiAgentService } from './ai-agent.service';

interface SessionRowDisplay {
  readonly id: string;
  readonly title: string;
  readonly agent: string;
  readonly branchWorktree: string;
  readonly status: string;
  readonly files: string;
  readonly gates: string;
  readonly cost: string;
  readonly duration: string;
}

@Component({
  selector: 'dc-agent-sessions-panel',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-as-panel-host',
  },
  template: `
    <section class="dc-as-panel" aria-label="Agent Sessions Center">
      <header class="dc-as-toolbar">
        <div class="dc-as-title-group">
          <dc-icon name="layers" [size]="14" tone="accent" />
          <span class="dc-as-title">Agent Sessions</span>
          <span class="dc-as-badge" data-testid="as-total-count">
            {{ sessionsSvc.sessions().length }}
          </span>
          @if (sessionsSvc.runningCount() > 0) {
            <span class="dc-as-badge dc-as-badge-running">
              {{ sessionsSvc.runningCount() }} running
            </span>
          }
          @if (sessionsSvc.awaitingApprovalCount() > 0) {
            <span class="dc-as-badge dc-as-badge-warn">
              {{ sessionsSvc.awaitingApprovalCount() }} awaiting approval
            </span>
          }
        </div>

        <div class="dc-as-view-tabs" role="tablist" aria-label="Agent Sessions views">
          @for (tab of viewTabs; track tab.id) {
            <button
              type="button"
              role="tab"
              class="dc-as-btn"
              [id]="'dc-as-view-' + tab.id"
              [class.active]="sessionsSvc.activeSubView() === tab.id"
              [attr.aria-selected]="sessionsSvc.activeSubView() === tab.id"
              (click)="switchSubView(tab.id)"
            >
              {{ tab.label }}
            </button>
          }
        </div>

        <div class="dc-as-actions">
          <button
            type="button"
            id="dc-as-new-task-btn"
            class="dc-as-btn primary"
            (click)="openComposer(false)"
          >
            <dc-icon name="plus" [size]="12" />
            <span>New Task</span>
          </button>
          <button
            type="button"
            id="dc-as-multi-agent-btn"
            class="dc-as-btn"
            (click)="openComposer(true)"
          >
            <dc-icon name="git-branch" [size]="12" />
            <span>Multi-Agent</span>
          </button>
          <button
            type="button"
            id="dc-as-refresh-btn"
            class="dc-as-btn"
            aria-label="Refresh agent sessions"
            (click)="sessionsSvc.refresh()"
          >
            <dc-icon name="refresh" [size]="12" />
          </button>
          <label class="dc-as-check-inline">
            <input
              type="checkbox"
              [checked]="sessionsSvc.includeArchived()"
              (change)="onToggleArchived($event)"
            />
            <span>Archived</span>
          </label>
        </div>
      </header>

      @if (sessionsSvc.errorMessage(); as err) {
        <div class="dc-as-banner dc-as-banner-error" role="alert">
          <span>{{ err }}</span>
          <button type="button" class="dc-as-mini" (click)="sessionsSvc.errorMessage.set(null)">
            Dismiss
          </button>
        </div>
      }

      @if (sessionsSvc.lastNotice(); as notice) {
        <div class="dc-as-banner dc-as-banner-info" role="status">
          <span>{{ notice }}</span>
          <button type="button" class="dc-as-mini" (click)="sessionsSvc.lastNotice.set(null)">
            OK
          </button>
        </div>
      }

      <!-- Live Pending Approvals (Built-in Tool / Plan / Budget & ACP Permission Gates) -->
      @if (sessionsSvc.pendingApprovalList().length > 0) {
        <section
          class="dc-as-approvals-stack"
          aria-label="Pending Agent Approvals"
          data-testid="agent-sessions-pending-approvals"
        >
          @for (
            appr of sessionsSvc.pendingApprovalList();
            track appr.sessionId + ':' + appr.approvalId
          ) {
            <div
              class="dc-as-approval-card"
              role="alert"
              [attr.data-approval-session-id]="appr.sessionId"
              [attr.data-approval-id]="appr.approvalId"
            >
              <div class="dc-as-approval-head">
                <strong>{{ appr.title }}</strong>
                <span class="dc-as-tag">{{ appr.approvalKind }}</span>
                @if (appr.toolName) {
                  <span class="dc-as-mono">{{ appr.toolName }}</span>
                }
              </div>
              @if (appr.commandOrDiffPreview) {
                <pre class="dc-as-approval-preview">{{ appr.commandOrDiffPreview }}</pre>
              }
              @if (appr.planMarkdown) {
                <pre class="dc-as-approval-preview">{{ appr.planMarkdown }}</pre>
              }
              @if (appr.budgetSpentUsd != null) {
                <span class="dc-as-muted">
                  Spent: USD {{ appr.budgetSpentUsd.toFixed(4) }}
                  @if (appr.budgetLimitUsd != null) {
                    / Limit: USD {{ appr.budgetLimitUsd.toFixed(2) }}
                  }
                </span>
              }
              <div class="dc-as-approval-actions">
                @if (appr.acpOptions.length > 0) {
                  @for (opt of appr.acpOptions; track opt.optionId) {
                    <button
                      type="button"
                      class="dc-as-btn"
                      [class.primary]="opt.kind.startsWith('allow')"
                      [class.danger]="opt.kind.startsWith('reject')"
                      data-testid="session-approval-option"
                      [attr.data-option-id]="opt.optionId"
                      (click)="sessionsSvc.respondToApproval(appr, { optionId: opt.optionId })"
                    >
                      {{ opt.name }}
                    </button>
                  }
                  <button
                    type="button"
                    class="dc-as-btn danger"
                    data-testid="session-approval-cancel"
                    (click)="sessionsSvc.respondToApproval(appr, { cancelled: true })"
                  >
                    Cancel
                  </button>
                } @else {
                  <button
                    type="button"
                    class="dc-as-btn primary"
                    data-testid="session-approval-approve"
                    (click)="sessionsSvc.respondToApproval(appr, { approved: true })"
                  >
                    Approve
                  </button>
                  <button
                    type="button"
                    class="dc-as-btn danger"
                    data-testid="session-approval-reject"
                    (click)="sessionsSvc.respondToApproval(appr, { approved: false })"
                  >
                    Reject
                  </button>
                }
              </div>
            </div>
          }
        </section>
      }

      <!-- New Task / Multi-Agent Composer Drawer -->
      @if (sessionsSvc.composerOpen()) {
        <form
          id="dc-as-composer"
          class="dc-as-composer"
          aria-label="Create new agent task"
          (submit)="submitComposer($event)"
        >
          <div class="dc-as-composer-row">
            <label class="dc-as-field">
              <span>Task Title</span>
              <input
                id="dc-as-composer-title"
                type="text"
                class="dc-as-input"
                placeholder="e.g. Add multiply helper to math.ts"
                [value]="draftTitle()"
                (input)="draftTitle.set(inputVal($event))"
              />
            </label>
            <label class="dc-as-field">
              <span>Isolation</span>
              <select
                id="dc-as-composer-isolation"
                class="dc-as-select"
                [value]="draftIsolation()"
                (change)="draftIsolation.set($any($event.target).value)"
              >
                <option value="worktree">Git Worktree (agent/&lt;slug&gt;)</option>
                <option value="workspace">Current Workspace</option>
              </select>
            </label>
            @if (draftIsolation() === 'worktree') {
              <label class="dc-as-field">
                <span>Uncommitted User Changes</span>
                <select
                  id="dc-as-composer-base-policy"
                  class="dc-as-select"
                  [value]="draftBasePolicy()"
                  (change)="draftBasePolicy.set($any($event.target).value)"
                >
                  <option value="cleanHead">Clean HEAD (never copy uncommitted edits)</option>
                  <option value="stashCopy">
                    Stash Copy (copy edits, leave workspace untouched)
                  </option>
                </select>
              </label>
            }
          </div>

          <label class="dc-as-field dc-as-field-full">
            <span>Task Prompt</span>
            <textarea
              id="dc-as-composer-prompt"
              class="dc-as-textarea"
              rows="2"
              placeholder="Describe the task for the agent(s)..."
              [value]="draftPrompt()"
              (input)="draftPrompt.set(inputVal($event))"
            ></textarea>
          </label>

          <div class="dc-as-composer-row">
            <label class="dc-as-check-inline">
              <input
                id="dc-as-composer-multi-toggle"
                type="checkbox"
                [checked]="draftMultiMode()"
                (change)="draftMultiMode.set(checkedVal($event))"
              />
              <span>Run on multiple agents simultaneously (separate worktrees)</span>
            </label>

            @if (!draftMultiMode()) {
              <label class="dc-as-field">
                <span>Agent</span>
                <select
                  id="dc-as-composer-agent"
                  class="dc-as-select"
                  [value]="draftAgentId()"
                  (change)="draftAgentId.set(inputVal($event))"
                >
                  @for (opt of availableAgentOptions(); track opt.id) {
                    <option [value]="opt.id">{{ opt.label }}</option>
                  }
                </select>
              </label>
            } @else {
              <div class="dc-as-multi-targets" role="group" aria-label="Select agents to compare">
                @for (opt of availableAgentOptions(); track opt.id) {
                  <label class="dc-as-check-inline">
                    <input
                      type="checkbox"
                      [checked]="draftMultiTargets().includes(opt.id)"
                      (change)="toggleMultiTarget(opt.id, checkedVal($event))"
                    />
                    <span>{{ opt.label }}</span>
                  </label>
                }
              </div>
            }

            <div class="dc-as-composer-btns">
              <button type="submit" id="dc-as-composer-submit" class="dc-as-btn primary">
                {{ draftMultiMode() ? 'Launch Parallel Agents' : 'Start Session' }}
              </button>
              <button type="button" class="dc-as-btn" (click)="sessionsSvc.closeNewTaskComposer()">
                Cancel
              </button>
            </div>
          </div>
        </form>
      }

      <!-- Worktree Force-Delete Confirmation Dialog -->
      @if (sessionsSvc.pendingForceDelete(); as confirmDel) {
        <div
          id="dc-as-delete-confirm"
          class="dc-as-confirm-bar"
          role="alertdialog"
          aria-label="Confirm force deletion of worktree with unmerged commits"
        >
          <div class="dc-as-confirm-text">
            <strong>Unmerged work detected in {{ confirmDel.session.branchName }}:</strong>
            <span>{{ confirmDel.message }}</span>
          </div>
          <div class="dc-as-confirm-actions">
            <button
              type="button"
              id="dc-as-confirm-force-delete"
              class="dc-as-btn danger"
              (click)="confirmForceDeleteWorktree(confirmDel.session.id)"
            >
              Delete Anyway (Force)
            </button>
            <button
              type="button"
              class="dc-as-btn"
              (click)="sessionsSvc.pendingForceDelete.set(null)"
            >
              Keep Worktree
            </button>
          </div>
        </div>
      }

      <!-- Sub-View Switch -->
      @switch (sessionsSvc.activeSubView()) {
        @case ('table') {
          <div class="dc-as-session-bar">
            @if (sessionsSvc.selectedSummary(); as sel) {
              <span class="dc-as-selected-label">
                Selected: <strong>{{ sel.title }}</strong> ({{ sel.agentLabel }} ·
                {{ sel.branchName ?? 'workspace' }})
              </span>
              <div class="dc-as-row-actions">
                <button
                  type="button"
                  id="dc-as-act-open"
                  class="dc-as-btn primary"
                  (click)="onOpenSession(sel)"
                >
                  Open
                </button>
                <button
                  type="button"
                  id="dc-as-act-review"
                  class="dc-as-btn"
                  (click)="openReviewFor(sel.id)"
                >
                  Review ({{ sel.changedFilesCount }})
                </button>
                @if (sel.status === 'running' || sel.status === 'awaitingApproval') {
                  <button
                    type="button"
                    id="dc-as-act-stop"
                    class="dc-as-btn danger"
                    (click)="sessionsSvc.stopSession(sel.id)"
                  >
                    Stop
                  </button>
                } @else {
                  <button
                    type="button"
                    id="dc-as-act-resume"
                    class="dc-as-btn"
                    (click)="sessionsSvc.resumeSession(sel.id)"
                  >
                    Resume
                  </button>
                }
                <button
                  type="button"
                  id="dc-as-act-duplicate"
                  class="dc-as-btn"
                  (click)="sessionsSvc.duplicateSession(sel.id, false)"
                >
                  Duplicate
                </button>
                <button
                  type="button"
                  id="dc-as-act-archive"
                  class="dc-as-btn"
                  (click)="sessionsSvc.archiveSession(sel.id, !sel.archived)"
                >
                  {{ sel.archived ? 'Unarchive' : 'Archive' }}
                </button>
                @if (sel.worktreePath) {
                  <button
                    type="button"
                    id="dc-as-act-delete-wt"
                    class="dc-as-btn danger"
                    (click)="sessionsSvc.deleteWorktree(sel.id, true, false)"
                  >
                    Delete Worktree
                  </button>
                }
              </div>
            } @else {
              <span class="dc-as-muted">
                No active sessions yet. Click "New Task" or launch from Editor, Problems, Tests, PR,
                or TODO.
              </span>
            }
          </div>

          <div class="dc-as-grid-wrap">
            <dc-data-grid
              [tableModel]="sessionsTableModel()"
              [tableOptions]="sessionsTableOptions"
              ariaLabel="Agent Sessions table"
            />
          </div>
        }

        @case ('review') {
          <div class="dc-as-review-pane" id="dc-as-review-pane">
            @if (sessionsSvc.selectedSummary(); as sel) {
              <div class="dc-as-review-header">
                <div>
                  <strong>Review: {{ sel.title }}</strong>
                  <span class="dc-as-muted">
                    · {{ sel.branchName ?? 'workspace' }} · {{ sel.changedFilesCount }} file(s) (+{{
                      sel.additions
                    }}
                    / -{{ sel.deletions }})
                  </span>
                </div>
                <div class="dc-as-review-gates">
                  <label class="dc-as-check-inline">
                    <input
                      id="dc-as-gate-tests"
                      type="checkbox"
                      [checked]="gateTests()"
                      (change)="gateTests.set(checkedVal($event))"
                    />
                    <span>Tests ({{ gateBadge(sel.gates.tests.status) }})</span>
                  </label>
                  <label class="dc-as-check-inline">
                    <input
                      id="dc-as-gate-lint"
                      type="checkbox"
                      [checked]="gateLint()"
                      (change)="gateLint.set(checkedVal($event))"
                    />
                    <span>Lint ({{ gateBadge(sel.gates.lint.status) }})</span>
                  </label>
                  <label class="dc-as-check-inline">
                    <input
                      id="dc-as-gate-build"
                      type="checkbox"
                      [checked]="gateBuild()"
                      (change)="gateBuild.set(checkedVal($event))"
                    />
                    <span>Build ({{ gateBadge(sel.gates.build.status) }})</span>
                  </label>
                  <button
                    type="button"
                    id="dc-as-run-gates-btn"
                    class="dc-as-btn"
                    [disabled]="sessionsSvc.gatesRunning()"
                    (click)="runSelectedGates(sel.id)"
                  >
                    {{ sessionsSvc.gatesRunning() ? 'Running Gates...' : 'Run Gates' }}
                  </button>
                </div>
              </div>

              @if (sel.gates.tests.ranAtMs || sel.gates.lint.ranAtMs || sel.gates.build.ranAtMs) {
                <div class="dc-as-gate-results" id="dc-as-gate-results">
                  @if (sel.gates.tests.enabled) {
                    <span class="dc-as-gate-pill" [attr.data-gate-status]="sel.gates.tests.status">
                      Tests: {{ sel.gates.tests.summary }} ({{ sel.gates.tests.durationMs }}ms)
                    </span>
                  }
                  @if (sel.gates.lint.enabled) {
                    <span class="dc-as-gate-pill" [attr.data-gate-status]="sel.gates.lint.status">
                      Lint: {{ sel.gates.lint.summary }} ({{ sel.gates.lint.durationMs }}ms)
                    </span>
                  }
                  @if (sel.gates.build.enabled) {
                    <span class="dc-as-gate-pill" [attr.data-gate-status]="sel.gates.build.status">
                      Build: {{ sel.gates.build.summary }} ({{ sel.gates.build.durationMs }}ms)
                    </span>
                  }
                </div>
              }

              <!-- Integration & PR Bar -->
              <div class="dc-as-integrate-bar">
                @if (sel.worktreePath) {
                  <button
                    type="button"
                    id="dc-as-integrate-merge"
                    class="dc-as-btn primary"
                    (click)="integrateSelected(sel.id, 'merge')"
                  >
                    Merge into Branch
                  </button>
                  <button
                    type="button"
                    id="dc-as-integrate-rebase"
                    class="dc-as-btn"
                    (click)="integrateSelected(sel.id, 'rebase')"
                  >
                    Rebase
                  </button>
                  <button
                    type="button"
                    id="dc-as-integrate-cherry"
                    class="dc-as-btn"
                    (click)="integrateSelected(sel.id, 'cherryPick')"
                  >
                    Cherry-Pick
                  </button>
                  <button
                    type="button"
                    id="dc-as-create-pr-toggle"
                    class="dc-as-btn"
                    (click)="showPrForm.set(!showPrForm())"
                  >
                    Create Pull Request
                  </button>
                }
                <button
                  type="button"
                  class="dc-as-btn"
                  (click)="sessionsSvc.loadReviewDiff(sel.id)"
                >
                  Refresh Diff
                </button>
              </div>

              @if (showPrForm()) {
                <div class="dc-as-pr-form">
                  <input
                    id="dc-as-pr-title"
                    type="text"
                    class="dc-as-input"
                    placeholder="Pull Request title"
                    [value]="prTitle() || sel.title"
                    (input)="prTitle.set(inputVal($event))"
                  />
                  <input
                    id="dc-as-pr-body"
                    type="text"
                    class="dc-as-input"
                    placeholder="Summary of changes"
                    [value]="prBody()"
                    (input)="prBody.set(inputVal($event))"
                  />
                  <button
                    type="button"
                    id="dc-as-pr-submit"
                    class="dc-as-btn primary"
                    (click)="submitCreatePr(sel)"
                  >
                    Create PR (gh / glab)
                  </button>
                </div>
              }

              <!-- Files & Granular Hunks + Inline Comment to Agent -->
              <div class="dc-as-review-body">
                @if (sessionsSvc.reviewDiff(); as diff) {
                  @if (diff.files.length === 0) {
                    <p class="dc-as-muted">No file changes relative to base commit yet.</p>
                  } @else {
                    <div class="dc-as-review-progress" data-testid="review-accept-progress">
                      <span>
                        Review progress: {{ diff.acceptedHunkCount ?? 0 }}/{{
                          diff.totalHunkCount ?? 0
                        }}
                        hunks accepted ({{ diff.acceptedFiles?.length ?? 0 }}/{{
                          diff.files.length
                        }}
                        files)
                      </span>
                    </div>
                    @for (file of diff.files; track file.filePath) {
                      <article
                        class="dc-as-diff-file"
                        [class.dc-as-accepted]="file.status === 'accepted'"
                        [attr.data-file-path]="file.filePath"
                        [attr.data-review-status]="file.status"
                      >
                        <div class="dc-as-diff-file-head">
                          <span class="dc-as-mono">{{ file.filePath }}</span>
                          @if (file.status === 'accepted') {
                            <span class="dc-as-accepted-badge" data-testid="file-accepted-badge">
                              Accepted
                            </span>
                          }
                          <span class="dc-as-muted">
                            +{{ file.addedLines }} / -{{ file.removedLines }}
                          </span>
                          <div class="dc-as-row-actions">
                            <button
                              type="button"
                              class="dc-as-mini"
                              (click)="openInDiffViewer(sel, file)"
                            >
                              Diff Viewer
                            </button>
                            <button
                              type="button"
                              class="dc-as-mini"
                              (click)="
                                sessionsSvc.applyReviewDecision(
                                  sel.id,
                                  file.filePath,
                                  null,
                                  'accept'
                                )
                              "
                            >
                              Accept File
                            </button>
                            <button
                              type="button"
                              class="dc-as-mini danger"
                              (click)="
                                sessionsSvc.applyReviewDecision(
                                  sel.id,
                                  file.filePath,
                                  null,
                                  'reject'
                                )
                              "
                            >
                              Reject File
                            </button>
                          </div>
                        </div>

                        @for (hunk of file.hunks; track hunk.id) {
                          <div
                            class="dc-as-hunk"
                            [class.dc-as-accepted]="hunk.status === 'accepted'"
                            [attr.data-hunk-id]="hunk.id"
                            [attr.data-review-status]="hunk.status"
                          >
                            <div class="dc-as-hunk-head">
                              <span class="dc-as-mono">
                                @@ -{{ hunk.oldStart }},{{ hunk.oldLines }} +{{ hunk.newStart }},{{
                                  hunk.newLines
                                }}
                                @@
                              </span>
                              @if (hunk.status === 'accepted') {
                                <span
                                  class="dc-as-accepted-badge"
                                  data-testid="hunk-accepted-badge"
                                >
                                  Accepted
                                </span>
                              }
                              <div class="dc-as-row-actions">
                                <button
                                  type="button"
                                  class="dc-as-mini"
                                  (click)="
                                    sessionsSvc.applyReviewDecision(
                                      sel.id,
                                      file.filePath,
                                      hunk.id,
                                      'accept'
                                    )
                                  "
                                >
                                  Accept Hunk
                                </button>
                                <button
                                  type="button"
                                  class="dc-as-mini danger"
                                  (click)="
                                    sessionsSvc.applyReviewDecision(
                                      sel.id,
                                      file.filePath,
                                      hunk.id,
                                      'reject'
                                    )
                                  "
                                >
                                  Reject Hunk
                                </button>
                                <button
                                  type="button"
                                  class="dc-as-mini"
                                  (click)="
                                    startInlineComment(
                                      file.filePath,
                                      hunk.newStart,
                                      hunk.oldText,
                                      hunk.newText
                                    )
                                  "
                                >
                                  Comment to Agent
                                </button>
                              </div>
                            </div>
                            <pre class="dc-as-hunk-code">{{
                              formatHunkCode(hunk.oldText, hunk.newText)
                            }}</pre>
                          </div>
                        }
                      </article>
                    }
                  }
                } @else {
                  <p class="dc-as-muted">Loading review diff...</p>
                }

                <!-- Inline Comment Composer -->
                @if (inlineCommentTarget(); as target) {
                  <form
                    id="dc-as-inline-comment-form"
                    class="dc-as-inline-comment"
                    (submit)="submitInlineComment($event, sel.id)"
                  >
                    <span class="dc-as-mono">
                      Inline comment on {{ target.filePath }}:{{ target.line }}
                    </span>
                    <input
                      id="dc-as-inline-comment-input"
                      type="text"
                      class="dc-as-input"
                      placeholder="Change this so that..."
                      [value]="inlineCommentText()"
                      (input)="inlineCommentText.set(inputVal($event))"
                    />
                    <button type="submit" id="dc-as-inline-comment-send" class="dc-as-btn primary">
                      Send to Agent
                    </button>
                    <button type="button" class="dc-as-btn" (click)="inlineCommentTarget.set(null)">
                      Cancel
                    </button>
                  </form>
                }
              </div>
            } @else {
              <p class="dc-as-muted">Select a session from the table to review its changes.</p>
            }
          </div>
        }

        @case ('compare') {
          <div class="dc-as-compare-grid" id="dc-as-compare-grid">
            @for (sess of sessionsSvc.activeComparisonSessions(); track sess.id) {
              <article class="dc-as-compare-card" [attr.data-session-id]="sess.id">
                <header class="dc-as-compare-head">
                  <strong>{{ sess.agentLabel }}</strong>
                  <span class="dc-as-status-pill" [attr.data-status]="sess.status">
                    {{ statusLabel(sess.status) }}
                  </span>
                </header>
                <div class="dc-as-compare-meta">
                  <span>Title: {{ sess.title }}</span>
                  <span>Branch: {{ sess.branchName ?? 'workspace' }}</span>
                  <span>
                    Changes: {{ sess.changedFilesCount }} file(s) (+{{ sess.additions }} / -{{
                      sess.deletions
                    }})
                  </span>
                  <span>Gates: {{ formatGatesSummary(sess.gates) }}</span>
                  <span
                    >Cost: {{ formatCost(sess) }} · Duration:
                    {{ formatDuration(sess.durationMs) }}</span
                  >
                </div>
                @if (sessionsSvc.compareDiffs()[sess.id]; as cmpDiff) {
                  <div class="dc-as-compare-diff" data-testid="compare-session-diff">
                    @if (cmpDiff.files.length === 0) {
                      <span class="dc-as-muted">No changed files relative to base commit.</span>
                    } @else {
                      @for (file of cmpDiff.files; track file.filePath) {
                        <div class="dc-as-compare-file">
                          <div class="dc-as-compare-file-head">
                            <span class="dc-as-mono">{{ file.filePath }}</span>
                            <span class="dc-as-muted">
                              +{{ file.addedLines }} / -{{ file.removedLines }}
                            </span>
                          </div>
                          @if (file.hunks.length > 0) {
                            <pre class="dc-as-compare-hunk">{{
                              formatHunkCode(file.hunks[0].oldText, file.hunks[0].newText)
                            }}</pre>
                          }
                        </div>
                      }
                    }
                  </div>
                } @else {
                  <span class="dc-as-muted">Diff preview loads automatically in Compare view.</span>
                }
                <div class="dc-as-compare-actions">
                  <button type="button" class="dc-as-btn" (click)="openReviewFor(sess.id)">
                    Inspect Diff
                  </button>
                  @if (sess.worktreePath) {
                    <button
                      type="button"
                      class="dc-as-btn primary"
                      (click)="integrateSelected(sess.id, 'merge')"
                    >
                      Integrate Winner
                    </button>
                  }
                </div>
              </article>
            } @empty {
              <p class="dc-as-muted">
                Launch a Multi-Agent task to compare multiple agents side-by-side in separate
                worktrees.
              </p>
            }
          </div>
        }

        @case ('settings') {
          <form id="dc-as-settings-form" class="dc-as-settings" (submit)="submitSettings($event)">
            <div class="dc-as-composer-row">
              <label class="dc-as-field">
                <span>Max Concurrent Sessions</span>
                <input
                  id="dc-as-set-max-concurrent"
                  type="number"
                  min="1"
                  max="16"
                  class="dc-as-input"
                  [value]="settingsMaxConcurrent()"
                  (input)="settingsMaxConcurrent.set(numVal($event, 4))"
                />
              </label>
              <label class="dc-as-field">
                <span>Global Budget (USD)</span>
                <input
                  id="dc-as-set-budget-usd"
                  type="number"
                  step="0.5"
                  min="0"
                  class="dc-as-input"
                  [value]="settingsBudgetUsd()"
                  (input)="settingsBudgetUsd.set(numVal($event, 10))"
                />
              </label>
              <label class="dc-as-field">
                <span>Global Token Limit</span>
                <input
                  id="dc-as-set-budget-tokens"
                  type="number"
                  step="10000"
                  min="0"
                  class="dc-as-input"
                  [value]="settingsBudgetTokens()"
                  (input)="settingsBudgetTokens.set(numVal($event, 1000000))"
                />
              </label>
            </div>
            <div class="dc-as-composer-row">
              <label class="dc-as-field">
                <span>Worktree Base Directory (outside repo, optional)</span>
                <input
                  id="dc-as-set-wt-base"
                  type="text"
                  class="dc-as-input"
                  placeholder="Default: <app_config_dir>/worktrees"
                  [value]="settingsWorktreeBase()"
                  (input)="settingsWorktreeBase.set(inputVal($event))"
                />
              </label>
              <label class="dc-as-field">
                <span>Worktree Setup Command (sandboxed, e.g. pnpm install)</span>
                <input
                  id="dc-as-set-setup-cmd"
                  type="text"
                  class="dc-as-input"
                  placeholder="Optional setup command"
                  [value]="settingsSetupCmd()"
                  (input)="settingsSetupCmd.set(inputVal($event))"
                />
              </label>
              <label class="dc-as-field">
                <span>Copy Ignored Files (comma-separated)</span>
                <input
                  id="dc-as-set-copy-files"
                  type="text"
                  class="dc-as-input"
                  placeholder=".env, .env.local"
                  [value]="settingsCopyFiles()"
                  (input)="settingsCopyFiles.set(inputVal($event))"
                />
              </label>
            </div>
            <div class="dc-as-composer-btns">
              <button type="submit" id="dc-as-settings-save" class="dc-as-btn primary">
                Save Settings
              </button>
            </div>
          </form>
        }
      }
    </section>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-height: 0;
      min-width: 0;
    }

    .dc-as-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      min-height: 0;
      background: var(--dc-bg-panel);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-as-toolbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
    }

    .dc-as-title-group,
    .dc-as-view-tabs,
    .dc-as-actions,
    .dc-as-row-actions,
    .dc-as-composer-btns,
    .dc-as-confirm-actions,
    .dc-as-review-gates,
    .dc-as-integrate-bar {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-as-title {
      font-weight: 600;
    }

    .dc-as-badge,
    .dc-as-status-pill,
    .dc-as-gate-pill {
      display: inline-flex;
      align-items: center;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-panel);
      font-size: 11px;
    }

    .dc-as-badge-running,
    .dc-as-gate-pill[data-gate-status='passed'] {
      border-color: var(--dc-success);
      color: var(--dc-success);
    }

    .dc-as-badge-warn,
    .dc-as-status-pill[data-status='awaitingApproval'] {
      border-color: var(--dc-warning);
      color: var(--dc-warning);
    }

    .dc-as-gate-pill[data-gate-status='failed'],
    .dc-as-status-pill[data-status='error'] {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-as-btn,
    .dc-as-mini {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-as-mini {
      height: 20px;
      padding: 0 6px;
      font-size: 10px;
    }

    .dc-as-btn.primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-as-btn.active {
      border-color: var(--dc-accent);
      color: var(--dc-accent);
    }

    .dc-as-btn.danger,
    .dc-as-mini.danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-as-banner,
    .dc-as-confirm-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border);
      font-size: 11px;
    }

    .dc-as-banner-error,
    .dc-as-confirm-bar {
      background: var(--dc-bg-surface);
      border-left: 3px solid var(--dc-danger);
    }

    .dc-as-banner-info {
      background: var(--dc-bg-surface);
      border-left: 3px solid var(--dc-accent);
    }

    .dc-as-composer,
    .dc-as-settings {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 10px;
      border-bottom: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
    }

    .dc-as-composer-row {
      display: flex;
      align-items: flex-end;
      gap: 10px;
      flex-wrap: wrap;
    }

    .dc-as-field {
      display: flex;
      flex-direction: column;
      gap: 3px;
      flex: 1;
      min-width: 160px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-as-field-full {
      width: 100%;
    }

    .dc-as-input,
    .dc-as-select,
    .dc-as-textarea {
      padding: 4px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-panel);
      color: var(--dc-text);
      font-size: 11px;
      font-family: inherit;
    }

    .dc-as-session-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
      padding: 5px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-panel);
    }

    .dc-as-grid-wrap {
      flex: 1;
      min-height: 120px;
      min-width: 0;
    }

    .dc-as-review-pane {
      display: flex;
      flex-direction: column;
      flex: 1;
      min-height: 0;
      overflow: auto;
      padding: 8px 10px;
      gap: 8px;
    }

    .dc-as-review-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-as-gate-results {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
    }

    .dc-as-pr-form,
    .dc-as-inline-comment {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
      padding: 6px 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
    }

    .dc-as-review-body {
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-as-diff-file {
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      overflow: hidden;
    }

    .dc-as-diff-file-head,
    .dc-as-hunk-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 4px 8px;
      background: var(--dc-bg-surface);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-as-hunk-code {
      margin: 0;
      padding: 6px 8px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow-x: auto;
      background: var(--dc-bg-panel);
      color: var(--dc-text);
    }

    .dc-as-compare-grid {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
      gap: 10px;
      padding: 10px;
      overflow: auto;
      flex: 1;
    }

    .dc-as-compare-card {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 10px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-surface);
    }

    .dc-as-compare-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-as-compare-meta {
      display: flex;
      flex-direction: column;
      gap: 3px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-as-compare-actions {
      display: flex;
      gap: 6px;
      margin-top: auto;
    }

    .dc-as-check-inline {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      font-size: 11px;
      cursor: pointer;
    }

    .dc-as-mono {
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-as-muted {
      color: var(--dc-text-muted);
      font-size: 11px;
    }

    .dc-as-approvals-stack {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
    }

    .dc-as-approval-card {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      border: 1px solid var(--dc-warning, var(--dc-accent));
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-elevated);
    }

    .dc-as-approval-head,
    .dc-as-approval-actions {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 6px;
    }

    .dc-as-tag {
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      font-size: 10px;
      text-transform: uppercase;
      color: var(--dc-text-muted);
    }

    .dc-as-approval-preview,
    .dc-as-compare-hunk {
      margin: 0;
      padding: 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-base);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      max-height: 120px;
      overflow: auto;
      white-space: pre-wrap;
    }

    .dc-as-review-progress {
      padding: 4px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-as-accepted {
      border-color: var(--dc-success, var(--dc-accent));
    }

    .dc-as-accepted-badge {
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-success, var(--dc-accent));
      color: var(--dc-success, var(--dc-accent));
      font-size: 10px;
      font-weight: 600;
    }

    .dc-as-compare-diff {
      display: flex;
      flex-direction: column;
      gap: 6px;
      max-height: 220px;
      overflow: auto;
    }

    .dc-as-compare-file {
      display: flex;
      flex-direction: column;
      gap: 4px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      padding: 4px 6px;
      background: var(--dc-bg-elevated);
    }

    .dc-as-compare-file-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
    }
  `,
})
export class AgentSessionsPanelComponent {
  readonly sessionsSvc = inject(AgentSessionsService);
  private readonly aiAgentSvc = inject(AiAgentService);

  readonly workspaceRoot = input<string>('');
  readonly openSessionInAgentPanel = output<ManagedAgentSession>();
  readonly openDiffReview = output<AiDiffReviewRequest>();
  readonly conflictResolveRequested = output<AgentSessionConflictEvent>();
  readonly gitStateChanged = output<void>();

  readonly viewTabs: readonly { id: AgentSessionsSubView; label: string }[] = [
    { id: 'table', label: 'Sessions' },
    { id: 'review', label: 'Review & Gates' },
    { id: 'compare', label: 'Compare' },
    { id: 'settings', label: 'Settings' },
  ];

  // Composer form signals
  readonly draftTitle = signal('');
  readonly draftPrompt = signal('');
  readonly draftIsolation = signal<SessionIsolationMode>('worktree');
  readonly draftBasePolicy = signal<WorktreeBasePolicy>('cleanHead');
  readonly draftAgentId = signal('builtin');
  readonly draftMultiMode = signal(false);
  readonly draftMultiTargets = signal<readonly string[]>(['builtin']);

  // Gate toggles in Review view
  readonly gateTests = signal(true);
  readonly gateLint = signal(false);
  readonly gateBuild = signal(false);

  // Inline review comment state
  readonly inlineCommentTarget = signal<{
    readonly filePath: string;
    readonly line: number;
    readonly diffExcerpt: string;
  } | null>(null);
  readonly inlineCommentText = signal('');

  // PR creation form state
  readonly showPrForm = signal(false);
  readonly prTitle = signal('');
  readonly prBody = signal('');

  // Settings form signals
  readonly settingsMaxConcurrent = signal(4);
  readonly settingsBudgetUsd = signal(10);
  readonly settingsBudgetTokens = signal(1_000_000);
  readonly settingsWorktreeBase = signal('');
  readonly settingsSetupCmd = signal('');
  readonly settingsCopyFiles = signal('.env, .env.local');

  readonly availableAgentOptions = computed<
    readonly { id: string; kind: AgentSessionKind; label: string }[]
  >(() => {
    const out: { id: string; kind: AgentSessionKind; label: string }[] = [
      { id: 'builtin', kind: 'builtIn', label: 'Built-in Agent' },
    ];
    for (const acp of this.aiAgentSvc.allAcpAgents()) {
      out.push({
        id: acp.id,
        kind: 'acp',
        label: acp.available ? `ACP: ${acp.name}` : `ACP: ${acp.name} (not installed)`,
      });
    }
    return out;
  });

  readonly sessionsTableOptions: Partial<TableOptions> = this.createSessionSelectionOptions();

  private createSessionSelectionOptions(): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          const target = this.sessionsSvc.sessions()[indices[0]];
          if (target) {
            void this.sessionsSvc.selectSession(target.id);
          }
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }

  readonly sessionsTableModel = computed<TableModelIf>(() => {
    const rows: SessionRowDisplay[] = this.sessionsSvc.sessions().map((s) => ({
      id: s.id,
      title: s.comparisonGroupId ? `${s.title} [Compare]` : s.title,
      agent: s.agentLabel,
      branchWorktree: s.branchName ?? (s.isolation === 'worktree' ? 'worktree' : 'workspace'),
      status: this.statusLabel(s.status),
      files: `${s.changedFilesCount} (+${s.additions}/-${s.deletions})`,
      gates: this.formatGatesSummary(s.gates),
      cost: this.formatCost(s),
      duration: this.formatDuration(s.durationMs),
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'title', headerLabel: 'Title', width: px180 }),
        ColumnDef.create({ property: 'agent', headerLabel: 'Agent', width: px120 }),
        ColumnDef.create({
          property: 'branchWorktree',
          headerLabel: 'Branch / Worktree',
          width: px140,
        }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px120 }),
        ColumnDef.create({ property: 'files', headerLabel: 'Changed Files', width: px100 }),
        ColumnDef.create({ property: 'gates', headerLabel: 'Gates', width: px100 }),
        ColumnDef.create({ property: 'cost', headerLabel: 'Cost', width: px80 }),
        ColumnDef.create({ property: 'duration', headerLabel: 'Duration', width: px80 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      const root = this.workspaceRoot().trim();
      if (root) {
        void this.sessionsSvc.bindWorkspace(root);
        void this.aiAgentSvc.refreshAcpAgents();
      }
    });

    effect(() => {
      const draft = this.sessionsSvc.composerDraft();
      if (draft) {
        this.draftTitle.set(draft.title);
        this.draftPrompt.set(draft.prompt);
        this.draftMultiMode.set(Boolean(draft.multiAgent));
        if (draft.isolation) {
          this.draftIsolation.set(draft.isolation);
        }
      }
    });

    effect(() => {
      const cfg = this.sessionsSvc.settings();
      this.settingsMaxConcurrent.set(cfg.maxConcurrentSessions);
      this.settingsBudgetUsd.set(cfg.globalBudgetUsd ?? 10);
      this.settingsBudgetTokens.set(cfg.globalBudgetTokens ?? 1_000_000);
      this.settingsWorktreeBase.set(cfg.worktreeBaseDir ?? '');
      this.settingsSetupCmd.set(cfg.setupCommand ?? '');
      this.settingsCopyFiles.set(cfg.copyIgnoredFiles.join(', '));
      this.gateTests.set(cfg.defaultGates.runTests);
      this.gateLint.set(cfg.defaultGates.runLint);
      this.gateBuild.set(cfg.defaultGates.runBuild);
    });
  }

  switchSubView(view: AgentSessionsSubView): void {
    this.sessionsSvc.activeSubView.set(view);
    if (view === 'review') {
      const sid = this.sessionsSvc.selectedSessionId();
      if (sid) {
        void this.sessionsSvc.loadReviewDiff(sid);
      }
    } else if (view === 'compare') {
      void this.sessionsSvc.loadCompareDiffs();
    }
  }

  openComposer(multi: boolean): void {
    const opts = this.availableAgentOptions();
    const defaultAgent = opts.find((o) => o.kind === 'acp')?.id ?? 'builtin';
    if (!this.draftAgentId()) {
      this.draftAgentId.set(defaultAgent);
    }
    if (multi && this.draftMultiTargets().length < 2 && opts.length >= 2) {
      this.draftMultiTargets.set([opts[0].id, opts[1].id]);
    }
    this.sessionsSvc.openNewTaskComposer({
      title: '',
      prompt: '',
      entrySource: 'sessionsCenter',
      multiAgent: multi,
      isolation: this.sessionsSvc.settings().defaultIsolation,
    });
  }

  toggleMultiTarget(agentId: string, checked: boolean): void {
    this.draftMultiTargets.update((prev) => {
      if (checked) {
        return prev.includes(agentId) ? prev : [...prev, agentId];
      }
      return prev.filter((id) => id !== agentId);
    });
  }

  async submitComposer(event: Event): Promise<void> {
    event.preventDefault();
    const ws = this.workspaceRoot().trim() || this.sessionsSvc.workspaceRoot().trim();
    const prompt = this.draftPrompt().trim();
    if (!ws || !prompt) {
      this.sessionsSvc.errorMessage.set('Workspace and task prompt are required.');
      return;
    }
    const title = this.draftTitle().trim() || prompt.slice(0, 48);
    const entrySource = this.sessionsSvc.composerDraft()?.entrySource ?? 'sessionsCenter';
    const gateConfig: SessionGateConfig = {
      runTests: this.gateTests(),
      testsCommand: this.sessionsSvc.settings().defaultGates.testsCommand ?? null,
      runLint: this.gateLint(),
      lintCommand: this.sessionsSvc.settings().defaultGates.lintCommand ?? null,
      runBuild: this.gateBuild(),
      buildCommand: this.sessionsSvc.settings().defaultGates.buildCommand ?? null,
    };

    if (this.draftMultiMode()) {
      const selectedIds = this.draftMultiTargets();
      const opts = this.availableAgentOptions();
      const targets: MultiAgentTargetSpec[] = selectedIds.map((id) => {
        const found = opts.find((o) => o.id === id);
        return {
          agentKind: found?.kind ?? (id === 'builtin' ? 'builtIn' : 'acp'),
          agentId: id,
          agentLabel: found?.label ?? id,
          providerId: id === 'builtin' ? this.aiAgentSvc.activeProviderId() : null,
          model: id === 'builtin' ? this.aiAgentSvc.activeModel() : null,
        };
      });
      await this.sessionsSvc.startMultiAgent({
        workspaceRoot: ws,
        title,
        prompt,
        targets,
        worktreeBasePolicy: this.draftBasePolicy(),
        mode: this.aiAgentSvc.agentMode(),
        approvalPolicy: this.aiAgentSvc.approvalPolicy(),
        gateConfig,
        entrySource,
      });
    } else {
      const selectedId = this.draftAgentId() || 'builtin';
      const opt = this.availableAgentOptions().find((o) => o.id === selectedId);
      const kind: AgentSessionKind = opt?.kind ?? (selectedId === 'builtin' ? 'builtIn' : 'acp');
      await this.sessionsSvc.createAndStart({
        workspaceRoot: ws,
        title,
        prompt,
        agentKind: kind,
        agentId: selectedId,
        agentLabel: opt?.label ?? selectedId,
        providerId: kind === 'builtIn' ? this.aiAgentSvc.activeProviderId() : null,
        model: kind === 'builtIn' ? this.aiAgentSvc.activeModel() : null,
        isolation: this.draftIsolation(),
        worktreeBasePolicy: this.draftBasePolicy(),
        mode: this.aiAgentSvc.agentMode(),
        approvalPolicy: this.aiAgentSvc.approvalPolicy(),
        gateConfig,
        entrySource,
        autoStart: true,
      });
    }
  }

  async onOpenSession(summary: ManagedSessionSummary): Promise<void> {
    const full = await this.sessionsSvc.selectSession(summary.id);
    if (full) {
      this.openSessionInAgentPanel.emit(full);
    }
  }

  async openReviewFor(sessionId: string): Promise<void> {
    await this.sessionsSvc.selectSession(sessionId);
    this.sessionsSvc.activeSubView.set('review');
    await this.sessionsSvc.loadReviewDiff(sessionId);
  }

  openInDiffViewer(sel: ManagedSessionSummary, file: BackendAiFilePatch): void {
    this.openDiffReview.emit({
      fileId: `${sel.id}:${file.filePath}`,
      filePath: `${sel.effectiveRoot}/${file.filePath}`,
      relPath: file.filePath,
      leftLabel: `${file.filePath} (Base)`,
      rightLabel: `${file.filePath} (${sel.branchName ?? sel.agentLabel})`,
      originalContent: file.originalContent,
      proposedContent: file.proposedContent,
    });
  }

  startInlineComment(filePath: string, line: number, oldText: string, newText: string): void {
    this.inlineCommentTarget.set({
      filePath,
      line: Math.max(1, line),
      diffExcerpt: this.formatHunkCode(oldText, newText),
    });
    this.inlineCommentText.set('');
  }

  async submitInlineComment(event: Event, sessionId: string): Promise<void> {
    event.preventDefault();
    const target = this.inlineCommentTarget();
    const comment = this.inlineCommentText().trim();
    const ws = this.workspaceRoot().trim() || this.sessionsSvc.workspaceRoot().trim();
    if (!target || !comment || !ws) {
      return;
    }
    await this.sessionsSvc.sendInlineComment({
      workspaceRoot: ws,
      sessionId,
      filePath: target.filePath,
      line: target.line,
      diffExcerpt: target.diffExcerpt,
      comment,
    });
    this.inlineCommentTarget.set(null);
    this.inlineCommentText.set('');
  }

  async runSelectedGates(sessionId: string): Promise<void> {
    const defaults = this.sessionsSvc.settings().defaultGates;
    await this.sessionsSvc.runGates(sessionId, {
      runTests: this.gateTests(),
      testsCommand: defaults.testsCommand ?? null,
      runLint: this.gateLint(),
      lintCommand: defaults.lintCommand ?? null,
      runBuild: this.gateBuild(),
      buildCommand: defaults.buildCommand ?? null,
    });
  }

  async integrateSelected(sessionId: string, strategy: SessionIntegrationStrategy): Promise<void> {
    const res = await this.sessionsSvc.integrate(sessionId, strategy);
    if (!res) {
      return;
    }
    if (res.hasConflicts && res.conflictingFiles.length > 0) {
      this.conflictResolveRequested.emit({
        workspaceRoot:
          res.conflictRoot ||
          this.workspaceRoot().trim() ||
          this.sessionsSvc.workspaceRoot().trim(),
        sessionId,
        conflictingFiles: res.conflictingFiles,
        strategy,
      });
    } else if (res.integrated) {
      this.gitStateChanged.emit();
    }
  }

  async submitCreatePr(sel: ManagedSessionSummary): Promise<void> {
    const ws = this.workspaceRoot().trim() || this.sessionsSvc.workspaceRoot().trim();
    if (!ws) {
      return;
    }
    const res = await this.sessionsSvc.createPullRequest({
      workspaceRoot: ws,
      sessionId: sel.id,
      title: this.prTitle().trim() || sel.title,
      body:
        this.prBody().trim() ||
        `Changes generated by ${sel.agentLabel} on ${sel.branchName ?? 'worktree'}.`,
      baseBranch: null,
      draft: false,
      pushBranch: true,
    });
    if (res) {
      this.showPrForm.set(false);
    }
  }

  async confirmForceDeleteWorktree(sessionId: string): Promise<void> {
    await this.sessionsSvc.deleteWorktree(sessionId, true, true);
  }

  async submitSettings(event: Event): Promise<void> {
    event.preventDefault();
    const prev = this.sessionsSvc.settings();
    const copyList = this.settingsCopyFiles()
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    const next: AgentSessionGlobalSettings = {
      ...prev,
      maxConcurrentSessions: Math.max(1, Math.min(16, this.settingsMaxConcurrent())),
      globalBudgetUsd: this.settingsBudgetUsd() > 0 ? this.settingsBudgetUsd() : null,
      globalBudgetTokens: this.settingsBudgetTokens() > 0 ? this.settingsBudgetTokens() : null,
      worktreeBaseDir: this.settingsWorktreeBase().trim() || null,
      setupCommand: this.settingsSetupCmd().trim() || null,
      copyIgnoredFiles: copyList,
      defaultGates: {
        ...prev.defaultGates,
        runTests: this.gateTests(),
        runLint: this.gateLint(),
        runBuild: this.gateBuild(),
      },
    };
    await this.sessionsSvc.saveSettings(next);
  }

  onToggleArchived(event: Event): void {
    this.sessionsSvc.includeArchived.set(this.checkedVal(event));
    void this.sessionsSvc.refresh();
  }

  statusLabel(status: ManagedSessionStatus): string {
    switch (status) {
      case 'running':
        return 'Running';
      case 'awaitingApproval':
        return 'Awaiting Approval';
      case 'awaitingInput':
        return 'Awaiting Input';
      case 'completed':
        return 'Completed';
      case 'interrupted':
        return 'Interrupted';
      case 'cancelled':
        return 'Cancelled';
      case 'error':
        return 'Error';
      case 'archived':
        return 'Archived';
      default:
        return 'Idle';
    }
  }

  gateBadge(status: SessionGateStatus): string {
    switch (status) {
      case 'passed':
        return 'PASS';
      case 'failed':
        return 'FAIL';
      case 'running':
        return '...';
      case 'skipped':
        return 'off';
      default:
        return '-';
    }
  }

  formatGatesSummary(gates: SessionGateSuiteResult): string {
    return `T:${this.gateBadge(gates.tests.status)} L:${this.gateBadge(gates.lint.status)} B:${this.gateBadge(gates.build.status)}`;
  }

  formatCost(s: ManagedSessionSummary): string {
    return s.costKnown ? `$${s.usedCostUsd.toFixed(4)}` : '-';
  }

  formatDuration(ms: number): string {
    if (ms < 1000) {
      return `${ms}ms`;
    }
    const secs = Math.floor(ms / 1000);
    if (secs < 60) {
      return `${secs}s`;
    }
    return `${Math.floor(secs / 60)}m ${secs % 60}s`;
  }

  formatHunkCode(oldText: string, newText: string): string {
    const oldLines = oldText ? oldText.split('\n').map((l) => `- ${l}`) : [];
    const newLines = newText ? newText.split('\n').map((l) => `+ ${l}`) : [];
    return [...oldLines, ...newLines].join('\n');
  }

  inputVal(event: Event): string {
    return (event.target as HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement).value;
  }

  checkedVal(event: Event): boolean {
    return (event.target as HTMLInputElement).checked;
  }

  numVal(event: Event, fallback: number): number {
    const n = Number(this.inputVal(event));
    return Number.isFinite(n) ? n : fallback;
  }
}
