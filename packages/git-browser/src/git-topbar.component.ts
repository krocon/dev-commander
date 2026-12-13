import { Component, inject } from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { GIT_BROWSER_HOST } from './git-browser.renderers';

@Component({
  selector: 'dc-git-topbar',
  imports: [DcIconComponent],
  host: { style: 'display: contents' },
  styleUrls: ['./git-browser-shared.css', './git-topbar.component.css'],
  template: `
    <!-- Top Bar: Mode Tabs + Active Branch + VCS Actions -->
    <header class="dc-gb-topbar">
      <div class="dc-gb-tabs" role="tablist" aria-label="Git Browser views">
        <button
          type="button"
          role="tab"
          class="dc-gb-tab"
          [class.active]="!gb.activeHistoryTabId() && gb.activeTab() === 'log'"
          [attr.aria-selected]="!gb.activeHistoryTabId() && gb.activeTab() === 'log'"
          (click)="gb.setTab('log')"
        >
          <dc-icon name="history" [size]="14" />
          <span>Log</span>
        </button>
        <button
          type="button"
          role="tab"
          class="dc-gb-tab"
          [class.active]="!gb.activeHistoryTabId() && gb.activeTab() === 'commit'"
          [attr.aria-selected]="!gb.activeHistoryTabId() && gb.activeTab() === 'commit'"
          [title]="i18n.t('panel.git.changes', { count: gb.dirtyCount() })"
          (click)="gb.setTab('commit')"
        >
          <dc-icon name="git-commit" [size]="14" />
          <span>{{ i18n.t('panel.git.changesTab') }}</span>
          @if (gb.dirtyCount() > 0) {
            <span class="dc-gb-badge">{{ gb.dirtyCount() }}</span>
          }
        </button>
        <button
          type="button"
          role="tab"
          class="dc-gb-tab"
          [class.active]="!gb.activeHistoryTabId() && gb.activeTab() === 'worktrees'"
          [attr.aria-selected]="!gb.activeHistoryTabId() && gb.activeTab() === 'worktrees'"
          (click)="gb.setTab('worktrees')"
        >
          <dc-icon name="layers" [size]="14" />
          <span>Worktrees</span>
          <span class="dc-gb-badge muted">{{ gb.worktrees().length }}</span>
        </button>
        <button
          type="button"
          role="tab"
          class="dc-gb-tab"
          [class.active]="!gb.activeHistoryTabId() && gb.activeTab() === 'stash'"
          [attr.aria-selected]="!gb.activeHistoryTabId() && gb.activeTab() === 'stash'"
          (click)="gb.setTab('stash')"
        >
          <dc-icon name="stash" [size]="14" />
          <span>Stash</span>
          @if (gb.stashes().length > 0) {
            <span class="dc-gb-badge muted">{{ gb.stashes().length }}</span>
          }
        </button>
        <button
          type="button"
          role="tab"
          class="dc-gb-tab"
          [class.active]="!gb.activeHistoryTabId() && gb.activeTab() === 'changelists'"
          [attr.aria-selected]="!gb.activeHistoryTabId() && gb.activeTab() === 'changelists'"
          (click)="gb.setTab('changelists')"
        >
          <dc-icon name="layers" [size]="14" />
          <span>Shelf</span>
        </button>
        <button
          type="button"
          role="tab"
          class="dc-gb-tab"
          [class.active]="!gb.activeHistoryTabId() && gb.activeTab() === 'rebase'"
          [attr.aria-selected]="!gb.activeHistoryTabId() && gb.activeTab() === 'rebase'"
          (click)="gb.setTab('rebase')"
        >
          <dc-icon name="git-merge" [size]="14" />
          <span>Rebase</span>
        </button>
        <button
          type="button"
          role="tab"
          class="dc-gb-tab"
          [class.active]="!gb.activeHistoryTabId() && gb.activeTab() === 'prs'"
          [attr.aria-selected]="!gb.activeHistoryTabId() && gb.activeTab() === 'prs'"
          (click)="gb.setTab('prs')"
        >
          <dc-icon name="git-pull-request" [size]="14" />
          <span>PRs</span>
        </button>
        @for (histTab of gb.fileHistoryTabs(); track histTab.id) {
          <div
            class="dc-gb-history-tab-wrap"
            [class.active]="gb.activeHistoryTabId() === histTab.id"
          >
            <button
              type="button"
              role="tab"
              class="dc-gb-tab dc-gb-history-tab-btn"
              [class.active]="gb.activeHistoryTabId() === histTab.id"
              [attr.aria-selected]="gb.activeHistoryTabId() === histTab.id"
              [title]="'Git File History: ' + histTab.filePath"
              (click)="gb.selectFileHistoryTab(histTab.id)"
            >
              <dc-icon name="history" [size]="13" />
              <span>{{ histTab.title }}</span>
            </button>
            <button
              type="button"
              class="dc-gb-tab-close"
              [attr.aria-label]="'Close ' + histTab.title"
              title="Close History Tab"
              (click)="gb.closeFileHistoryTab(histTab.id)"
            >
              <dc-icon name="close" [size]="11" />
            </button>
          </div>
        }
      </div>

      <div class="dc-gb-top-actions">
        <span class="dc-gb-head-pill" title="Current checked-out branch">
          <dc-icon name="git-branch" [size]="13" [tone]="gb.isGitRepo() ? 'accent' : 'muted'" />
          @if (gb.isGitRepo()) {
            <span>HEAD: {{ gb.status().branch ?? 'detached' }}</span>
          } @else {
            <span>No Git repo</span>
          }
        </span>
        @if (gb.status().ahead > 0 || gb.status().behind > 0) {
          <span class="dc-gb-sync-pill" title="Commits ahead / behind upstream">
            <dc-icon name="arrow-up" [size]="11" />
            <span>{{ gb.status().ahead }}</span>
            <dc-icon name="arrow-down" [size]="11" />
            <span>{{ gb.status().behind }}</span>
          </span>
        }
        @if (gb.status().hasConflicts) {
          <span class="dc-gb-conflict-pill">
            <dc-icon name="warning" [size]="13" tone="danger" />
            <span>Conflicts</span>
          </span>
        }
        <button
          type="button"
          class="dc-gb-btn"
          (click)="gb.fetchRemotes()"
          aria-label="Fetch remotes"
          title="Fetch --all --prune"
        >
          <dc-icon name="download" [size]="13" />
          <span>Fetch</span>
        </button>
        <button
          type="button"
          class="dc-gb-btn"
          (click)="gb.pullChanges(null)"
          aria-label="Pull changes"
          title="Git Pull"
        >
          <dc-icon name="arrow-down" [size]="13" />
          <span>Pull</span>
        </button>
        <button
          type="button"
          class="dc-gb-btn"
          (click)="gb.pushChanges(false)"
          aria-label="Push commits"
          title="Git Push"
        >
          <dc-icon name="upload" [size]="13" />
          <span>Push</span>
        </button>
        <button
          type="button"
          class="dc-gb-btn"
          (click)="gb.refreshAll(true)"
          aria-label="Refresh Git repository"
          title="Refresh Git repository"
        >
          <dc-icon name="refresh" [size]="13" />
          <span>Refresh</span>
        </button>
        <button
          type="button"
          class="dc-gb-btn"
          data-testid="git-ai-pr-btn"
          [disabled]="!gb.aiAvailable() || !gb.isGitRepo() || gb.aiBusy()"
          [title]="
            gb.aiAvailable()
              ? 'Generate PR title and description from current branch diff'
              : gb.aiDisabledHint()
          "
          (click)="gb.generateAiPrDescription()"
        >
          <dc-icon name="sparkles" [size]="13" [tone]="gb.aiAvailable() ? 'accent' : 'muted'" />
          <span>AI PR</span>
        </button>
        <button
          type="button"
          class="dc-gb-btn"
          data-testid="git-ai-review-btn"
          [disabled]="!gb.aiAvailable() || !gb.isGitRepo() || gb.aiBusy()"
          [title]="
            gb.aiAvailable() ? 'Run AI Code Review on current branch diff' : gb.aiDisabledHint()
          "
          (click)="gb.runAiBranchReview()"
        >
          <dc-icon name="sparkles" [size]="13" [tone]="gb.aiAvailable() ? 'accent' : 'muted'" />
          <span>AI Review</span>
        </button>
        <button
          type="button"
          class="dc-gb-btn primary"
          (click)="gb.openVcsPopup()"
          title="Open VCS Operations Popup (Ctrl+V)"
        >
          <dc-icon name="command" [size]="13" />
          <span>VCS Ops (Ctrl+V)</span>
        </button>
      </div>
    </header>

    @if (gb.aiPanelMode(); as panelMode) {
      <section
        class="dc-gb-ai-panel"
        data-testid="git-ai-panel"
        aria-label="AI Git workflow output"
      >
        <div class="dc-gb-ai-panel-head">
          <span class="dc-gb-ai-panel-title">
            <dc-icon name="sparkles" [size]="13" tone="accent" />
            @if (panelMode === 'pr') {
              <span>AI Pull Request Description</span>
            } @else if (panelMode === 'explain') {
              <span>AI Explain Changes</span>
            } @else {
              <span>AI Branch Code Review</span>
            }
          </span>
          <div class="dc-gb-ai-panel-controls">
            @if (panelMode === 'pr' || panelMode === 'review') {
              <label class="dc-gb-ai-inline-field">
                <span>Base:</span>
                <input
                  type="text"
                  class="dc-gb-input compact"
                  [value]="gb.aiBaseBranch()"
                  (input)="gb.onAiBaseBranchInput($event)"
                  aria-label="Base branch for AI diff"
                />
              </label>
              <button
                type="button"
                class="dc-gb-btn compact"
                [disabled]="!gb.aiAvailable() || gb.aiBusy()"
                (click)="panelMode === 'pr' ? gb.generateAiPrDescription() : gb.runAiBranchReview()"
              >
                <span>{{ gb.aiBusy() ? 'Running...' : 'Re-run' }}</span>
              </button>
            } @else if (panelMode === 'explain') {
              <label class="dc-gb-ai-inline-field">
                <span>Target:</span>
                <input
                  type="text"
                  class="dc-gb-input compact"
                  [value]="gb.aiExplainTarget()"
                  (input)="gb.onAiExplainTargetInput($event)"
                  placeholder="HEAD or base..head"
                  aria-label="Commit or range to explain"
                />
              </label>
              <button
                type="button"
                class="dc-gb-btn compact"
                [disabled]="!gb.aiAvailable() || gb.aiBusy() || !gb.aiExplainTarget().trim()"
                (click)="gb.explainChangesWithAi(gb.aiExplainTarget())"
              >
                <span>{{ gb.aiBusy() ? 'Explaining...' : 'Explain' }}</span>
              </button>
            }
            <button
              type="button"
              class="dc-gb-icon-btn"
              aria-label="Close AI Git panel"
              (click)="gb.closeAiPanel()"
            >
              <dc-icon name="close" [size]="13" />
            </button>
          </div>
        </div>

        @if (gb.aiBusy()) {
          <div class="dc-gb-ai-panel-body">
            <span class="dc-gb-ai-meta">Querying configured AI provider...</span>
          </div>
        } @else if (panelMode === 'pr' && gb.aiPrResult(); as pr) {
          <div class="dc-gb-ai-panel-body">
            <div class="dc-gb-ai-meta">
              <span>{{ pr.baseBranch }} -> {{ pr.headBranch }} ({{ pr.commitCount }} commits)</span>
              <span>{{ pr.providerLabel }} / {{ pr.model }}</span>
              @if (pr.excludedFiles > 0 || pr.redactedSecrets > 0) {
                <span
                  >Filtered: {{ pr.excludedFiles }} files, {{ pr.redactedSecrets }} secrets</span
                >
              }
            </div>
            <div class="dc-gb-ai-pr-title">{{ pr.title }}</div>
            <pre class="dc-gb-ai-pre">{{ pr.description }}</pre>
            <div class="dc-gb-ai-panel-actions">
              <button type="button" class="dc-gb-btn compact" (click)="gb.copyAiPrText()">
                <dc-icon name="copy" [size]="12" />
                <span>Copy Title & Description</span>
              </button>
            </div>
          </div>
        } @else if (panelMode === 'explain' && gb.aiExplainResult(); as exp) {
          <div class="dc-gb-ai-panel-body">
            <div class="dc-gb-ai-meta">
              <span>Target: {{ exp.target }}</span>
              <span>{{ exp.providerLabel }} / {{ exp.model }}</span>
            </div>
            <p class="dc-gb-ai-summary">{{ exp.summary }}</p>
            @if (exp.keyChanges.length > 0) {
              <div class="dc-gb-ai-list-label">Key Changes</div>
              <ul class="dc-gb-ai-list">
                @for (item of exp.keyChanges; track item) {
                  <li>{{ item }}</li>
                }
              </ul>
            }
            @if (exp.risks.length > 0) {
              <div class="dc-gb-ai-list-label">Risks / Review Notes</div>
              <ul class="dc-gb-ai-list">
                @for (risk of exp.risks; track risk) {
                  <li>{{ risk }}</li>
                }
              </ul>
            }
          </div>
        } @else if (panelMode === 'review' && gb.aiReviewResult(); as rev) {
          <div class="dc-gb-ai-panel-body">
            <div class="dc-gb-ai-meta">
              <span>{{ rev.baseBranch }} -> {{ rev.headBranch }}</span>
              <span>{{ rev.findings.length }} findings</span>
              <span>{{ rev.providerLabel }} / {{ rev.model }}</span>
            </div>
            @if (rev.findings.length === 0) {
              <p class="dc-gb-ai-summary">No issues reported for this branch diff.</p>
            } @else {
              <div class="dc-gb-ai-findings">
                @for (finding of rev.findings; track finding.id) {
                  <article class="dc-gb-ai-finding" data-testid="git-ai-review-finding">
                    <div class="dc-gb-ai-finding-head">
                      <span class="dc-gb-ai-sev" [attr.data-sev]="finding.severity">
                        {{ finding.severity }}
                      </span>
                      <span class="dc-gb-ai-cat">{{ finding.category }}</span>
                      <button
                        type="button"
                        class="dc-gb-link-btn"
                        (click)="gb.openFileRequested.emit(finding.filePath)"
                      >
                        {{ finding.filePath }}:{{ finding.line }}
                      </button>
                      <button
                        type="button"
                        class="dc-gb-btn compact primary"
                        data-testid="git-ai-fix-with-agent-btn"
                        (click)="gb.fixReviewFindingWithAgent(finding)"
                      >
                        <dc-icon name="sparkles" [size]="12" />
                        <span>Fix with Agent</span>
                      </button>
                    </div>
                    <div class="dc-gb-ai-finding-title">{{ finding.title }}</div>
                    <p class="dc-gb-ai-finding-msg">{{ finding.message }}</p>
                    @if (finding.suggestedFix) {
                      <pre class="dc-gb-ai-pre compact">{{ finding.suggestedFix }}</pre>
                    }
                  </article>
                }
              </div>
            }
          </div>
        }
      </section>
    }

    @if (gb.feedbackMessage()) {
      <div class="dc-gb-banner" [class.error]="gb.feedbackError()" role="status" aria-live="polite">
        <span class="dc-gb-banner-text">
          <dc-icon
            [name]="gb.feedbackError() ? 'error' : 'info'"
            [size]="14"
            [tone]="gb.feedbackError() ? 'danger' : 'accent'"
          />
          <span>{{ gb.feedbackMessage() }}</span>
        </span>
        <button
          type="button"
          class="dc-gb-icon-btn"
          aria-label="Dismiss notification"
          title="Dismiss notification"
          (click)="gb.clearFeedback()"
        >
          <dc-icon name="close" [size]="13" />
        </button>
      </div>
    }

    @if (!gb.isGitRepo()) {
      <div class="dc-gb-non-git-empty" role="status" aria-live="polite">
        <dc-icon name="git-branch" [size]="28" tone="muted" />
        <h3>Not a Git repository</h3>
        <p class="dc-gb-non-git-detail">
          {{
            gb.nonGitReason() ||
              'The active folder does not contain a Git repository. Open a Git repository or initialize one from the terminal ("git init").'
          }}
        </p>
        @if (gb.repoPath().trim()) {
          <button type="button" class="dc-gb-btn" (click)="gb.refreshAll(true)">
            <dc-icon name="refresh" [size]="13" />
            <span>Retry</span>
          </button>
        }
      </div>
    }
  `,
})
export class GitTopbarComponent {
  readonly gb = inject(GIT_BROWSER_HOST);
  readonly i18n = inject(I18nService);
}
