import { Component, inject } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { GIT_BROWSER_HOST } from './git-browser.renderers';

@Component({
  selector: 'dc-git-worktrees-stash-view',
  imports: [DcIconComponent],
  host: { style: 'display: contents' },
  styleUrls: ['./git-browser-shared.css', './git-worktrees-stash-view.component.css'],
  template: `
    <!-- TAB 3: WORKTREES PANEL -->
    @if (gb.isGitRepo() && !gb.activeHistoryTabId() && gb.activeTab() === 'worktrees') {
      <div class="dc-gb-panel-scroll">
        <div class="dc-gb-card">
          <h2 class="dc-gb-card-title">
            <dc-icon name="layers" [size]="14" tone="accent" />
            <span>Add Linked Worktree</span>
          </h2>
          <div class="dc-gb-form-grid">
            <label class="dc-gb-field">
              <span>Worktree Directory Path</span>
              <input
                type="text"
                class="dc-gb-input"
                placeholder="../dev-commander-wt-feature"
                [value]="gb.newWorktreePath()"
                (input)="gb.onWorktreePathInput($event)"
              />
            </label>
            <label class="dc-gb-field">
              <span>Branch Name</span>
              <input
                type="text"
                class="dc-gb-input"
                placeholder="feat/new-worktree"
                [value]="gb.newWorktreeBranch()"
                (input)="gb.onWorktreeBranchInput($event)"
              />
            </label>
            <label class="dc-gb-checkbox-label align-end">
              <input
                type="checkbox"
                [checked]="gb.newWorktreeCreateBranch()"
                (change)="gb.onWorktreeCreateBranchChange($event)"
              />
              Create new branch
            </label>
            <div class="dc-gb-inline-actions align-end">
              <button type="button" class="dc-gb-btn primary" (click)="gb.addWorktree()">
                <dc-icon name="plus" [size]="13" />
                <span>Add Worktree</span>
              </button>
            </div>
          </div>
        </div>

        <div class="dc-gb-card">
          <h2 class="dc-gb-card-title">
            <dc-icon name="layers" [size]="14" tone="muted" />
            <span>Active Worktrees ({{ gb.worktrees().length }})</span>
          </h2>
          <div class="dc-gb-list">
            @for (wt of gb.worktrees(); track wt.path) {
              <div class="dc-gb-list-row">
                <div class="dc-gb-list-main">
                  <div class="dc-gb-list-title">
                    <span class="dc-gb-ref-pill" [class.head]="wt.isMain">
                      <dc-icon name="git-branch" [size]="11" />
                      <span>{{ wt.isMain ? 'Main' : 'Linked' }}</span>
                    </span>
                    <strong>{{ wt.branch ?? '(detached)' }}</strong>
                    <code class="dc-gb-hash">{{ wt.headHash.slice(0, 7) }}</code>
                  </div>
                  <div class="dc-gb-list-sub">{{ wt.path }}</div>
                </div>
                <button
                  type="button"
                  class="dc-gb-btn danger compact"
                  [disabled]="wt.isMain"
                  (click)="gb.removeWorktree(wt.path)"
                >
                  <dc-icon name="trash" [size]="12" />
                  <span>Remove</span>
                </button>
              </div>
            }
          </div>
        </div>
      </div>
    }

    <!-- TAB 4: STASH & PATCH PANEL -->
    @if (gb.isGitRepo() && !gb.activeHistoryTabId() && gb.activeTab() === 'stash') {
      <div class="dc-gb-panel-scroll">
        <div class="dc-gb-card">
          <h2 class="dc-gb-card-title">
            <dc-icon name="stash" [size]="14" tone="accent" />
            <span>Stash Working Tree Changes</span>
          </h2>
          <div class="dc-gb-form-grid">
            <label class="dc-gb-field grow">
              <span>Stash Message (optional)</span>
              <input
                type="text"
                class="dc-gb-input"
                placeholder="WIP: description of stashed work"
                [value]="gb.stashMessage()"
                (input)="gb.onStashMessageInput($event)"
              />
            </label>
            <label class="dc-gb-checkbox-label align-end">
              <input
                type="checkbox"
                [checked]="gb.stashIncludeUntracked()"
                (change)="gb.onStashUntrackedChange($event)"
              />
              Include untracked
            </label>
            <div class="dc-gb-inline-actions align-end">
              <button type="button" class="dc-gb-btn primary" (click)="gb.pushStash()">
                <dc-icon name="stash" [size]="13" />
                <span>Stash Changes</span>
              </button>
              <button type="button" class="dc-gb-btn" (click)="gb.createWorkingTreePatch()">
                <dc-icon name="git-diff" [size]="13" />
                <span>Create Patch</span>
              </button>
            </div>
          </div>
        </div>

        <div class="dc-gb-card">
          <h2 class="dc-gb-card-title">
            <dc-icon name="stash" [size]="14" tone="muted" />
            <span>Stash Stack ({{ gb.stashes().length }})</span>
          </h2>
          @if (gb.stashes().length === 0) {
            <div class="dc-gb-empty">No stashes saved.</div>
          } @else {
            <div class="dc-gb-list">
              @for (entry of gb.stashes(); track entry.reference) {
                <div class="dc-gb-list-row">
                  <div class="dc-gb-list-main">
                    <div class="dc-gb-list-title">
                      <code class="dc-gb-hash">{{ entry.reference }}</code>
                      <span class="dc-gb-ref-pill">
                        <dc-icon name="git-branch" [size]="11" />
                        <span>{{ entry.branch }}</span>
                      </span>
                      <span>{{ entry.message }}</span>
                    </div>
                    <div class="dc-gb-list-sub">{{ gb.formatTimestamp(entry.timestamp) }}</div>
                  </div>
                  <div class="dc-gb-inline-actions">
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      title="Apply stash without dropping"
                      (click)="gb.applyStash(entry.index)"
                    >
                      <span>Apply</span>
                    </button>
                    <button
                      type="button"
                      class="dc-gb-btn compact"
                      title="Pop stash"
                      (click)="gb.popStash(entry.index)"
                    >
                      <dc-icon name="undo" [size]="12" />
                      <span>Pop</span>
                    </button>
                    <button
                      type="button"
                      class="dc-gb-btn compact danger"
                      title="Drop stash"
                      (click)="gb.dropStash(entry.index)"
                    >
                      <dc-icon name="trash" [size]="12" />
                      <span>Drop</span>
                    </button>
                  </div>
                </div>
              }
            </div>
          }
        </div>

        @if (gb.generatedPatch()) {
          <div class="dc-gb-card">
            <div class="dc-gb-section-bar">
              <h2 class="dc-gb-card-title">
                <dc-icon name="git-diff" [size]="14" tone="accent" />
                <span>Generated Patch</span>
              </h2>
              <button
                type="button"
                class="dc-gb-btn compact"
                title="Clear generated patch"
                (click)="gb.clearPatch()"
              >
                <dc-icon name="close" [size]="12" />
                <span>Clear</span>
              </button>
            </div>
            <pre class="dc-gb-patch-pre">{{ gb.generatedPatch() }}</pre>
          </div>
        }
      </div>
    }
  `,
})
export class GitWorktreesStashViewComponent {
  readonly gb = inject(GIT_BROWSER_HOST);
}
