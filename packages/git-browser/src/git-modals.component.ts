import { Component, ElementRef, effect, inject, viewChild } from '@angular/core';
import { DcIconComponent, ModalDialogComponent } from '@dev-commander/ui-kit';
import { GIT_BROWSER_HOST } from './git-browser.renderers';

@Component({
  selector: 'dc-git-modals',
  imports: [DcIconComponent, ModalDialogComponent],
  host: { style: 'display: contents' },
  styleUrls: ['./git-browser-shared.css', './git-modals.component.css'],
  template: `
    <!-- Destructive Confirmation Modal (Discard / Reset / Delete Branch) -->
    <dc-modal-dialog
      [open]="gb.pendingConfirm() !== null"
      [title]="gb.pendingConfirm()?.title ?? 'Confirm Action'"
      width="440px"
      (closed)="gb.pendingConfirm.set(null)"
    >
      @if (gb.pendingConfirm(); as confirm) {
        <div class="dc-gb-confirm-body">
          <p>{{ confirm.message }}</p>
          <div class="dc-gb-inline-actions">
            <button
              type="button"
              class="dc-gb-btn"
              data-autofocus="true"
              (click)="gb.pendingConfirm.set(null)"
            >
              Cancel
            </button>
            <button type="button" class="dc-gb-btn danger" (click)="gb.runConfirmedAction()">
              {{ confirm.confirmLabel }}
            </button>
          </div>
        </div>
      }
    </dc-modal-dialog>

    <!-- Create Tag Modal -->
    <dc-modal-dialog
      [open]="gb.tagModalTarget() !== null"
      title="Create Git Tag"
      width="420px"
      (closed)="gb.tagModalTarget.set(null)"
    >
      <div class="dc-gb-confirm-body">
        <label class="dc-gb-field">
          <span>Tag Name</span>
          <input
            #tagNameInput
            type="text"
            class="dc-gb-input"
            data-autofocus="true"
            aria-label="Tag name"
            placeholder="v1.0.0"
            [value]="gb.newTagName()"
            (input)="gb.onNewTagNameInput($event)"
            (keydown.enter)="gb.submitCreateTag()"
          />
        </label>
        <label class="dc-gb-field">
          <span>Annotation Message (optional)</span>
          <input
            type="text"
            class="dc-gb-input"
            placeholder="Release notes..."
            [value]="gb.newTagMessage()"
            (input)="gb.onNewTagMessageInput($event)"
            (keydown.enter)="gb.submitCreateTag()"
          />
        </label>
        <div class="dc-gb-inline-actions">
          <button type="button" class="dc-gb-btn" (click)="gb.tagModalTarget.set(null)">
            Cancel
          </button>
          <button type="button" class="dc-gb-btn primary" (click)="gb.submitCreateTag()">
            Create Tag
          </button>
        </div>
      </div>
    </dc-modal-dialog>

    <!-- Merge Branch Modal -->
    <dc-modal-dialog
      [open]="gb.mergeModalOpen()"
      title="Merge Branch into HEAD"
      width="420px"
      (closed)="gb.mergeModalOpen.set(false)"
    >
      <div class="dc-gb-confirm-body">
        <label class="dc-gb-field">
          <span>Branch to merge into {{ gb.status().branch ?? 'HEAD' }}</span>
          <select
            #mergeBranchSelect
            class="dc-gb-select"
            data-autofocus="true"
            aria-label="Branch to merge"
            [value]="gb.mergeTargetBranch()"
            (change)="gb.onMergeTargetChange($event)"
          >
            @for (br of gb.mergeableBranches(); track br.kind + ':' + br.name) {
              <option [value]="br.name">{{ br.name }}</option>
            } @empty {
              <option value="">No other branches available</option>
            }
          </select>
        </label>
        <div class="dc-gb-inline-actions">
          <button type="button" class="dc-gb-btn" (click)="gb.mergeModalOpen.set(false)">
            Cancel
          </button>
          <button
            type="button"
            class="dc-gb-btn primary"
            [disabled]="!gb.mergeTargetBranch()"
            (click)="gb.submitMergeDialog()"
          >
            Merge
          </button>
        </div>
      </div>
    </dc-modal-dialog>

    <!-- Reset HEAD Modal -->
    <dc-modal-dialog
      [open]="gb.resetModalOpen()"
      title="Reset Current Branch to Here"
      width="440px"
      (closed)="gb.resetModalOpen.set(false)"
    >
      <div class="dc-gb-confirm-body">
        <label class="dc-gb-field">
          <span>Target Commit / Reference</span>
          <input
            #resetTargetInput
            type="text"
            class="dc-gb-input"
            data-autofocus="true"
            aria-label="Reset target reference"
            placeholder="HEAD~1"
            [value]="gb.resetTargetRef()"
            (input)="gb.onResetTargetInput($event)"
            (keydown.enter)="gb.submitResetDialog()"
          />
        </label>
        <label class="dc-gb-field">
          <span>Reset Mode</span>
          <select
            class="dc-gb-select"
            aria-label="Git reset mode"
            [value]="gb.resetMode()"
            (change)="gb.onResetModeChange($event)"
          >
            <option value="soft">Soft (keep changes staged)</option>
            <option value="mixed">Mixed (keep changes unstaged)</option>
            <option value="hard">Hard (discard all local changes)</option>
          </select>
        </label>
        <div class="dc-gb-inline-actions">
          <button type="button" class="dc-gb-btn" (click)="gb.resetModalOpen.set(false)">
            Cancel
          </button>
          <button
            type="button"
            class="dc-gb-btn danger"
            [disabled]="!gb.resetTargetRef().trim()"
            (click)="gb.submitResetDialog()"
          >
            Reset (--{{ gb.resetMode() }})
          </button>
        </div>
      </div>
    </dc-modal-dialog>

    <!-- Manage Remotes Modal -->
    <dc-modal-dialog
      [open]="gb.remotesModalOpen()"
      title="Manage Git Remotes"
      width="500px"
      (closed)="gb.remotesModalOpen.set(false)"
    >
      <div class="dc-gb-confirm-body">
        <div class="dc-gb-list">
          @for (remote of gb.remotes(); track remote.name) {
            <div class="dc-gb-list-row">
              <div class="dc-gb-vcs-item-main">
                <span class="dc-gb-vcs-label">{{ remote.name }}</span>
                <span class="dc-gb-vcs-desc">{{ remote.fetchUrl }}</span>
              </div>
              <button
                type="button"
                class="dc-gb-btn compact danger"
                (click)="gb.removeGitRemote(remote.name)"
              >
                Remove
              </button>
            </div>
          } @empty {
            <div class="dc-gb-empty">No Git remotes configured.</div>
          }
        </div>
        <div class="dc-gb-form-grid">
          <label class="dc-gb-field">
            <span>Remote Name</span>
            <input
              #newRemoteNameInput
              type="text"
              class="dc-gb-input"
              aria-label="Remote name"
              placeholder="upstream"
              [value]="gb.newRemoteName()"
              (input)="gb.onNewRemoteNameInput($event)"
            />
          </label>
          <label class="dc-gb-field grow">
            <span>Remote URL</span>
            <input
              type="text"
              class="dc-gb-input"
              aria-label="Remote URL"
              placeholder="https://github.com/org/repo.git"
              [value]="gb.newRemoteUrl()"
              (input)="gb.onNewRemoteUrlInput($event)"
              (keydown.enter)="gb.addGitRemote()"
            />
          </label>
        </div>
        <div class="dc-gb-inline-actions">
          <button type="button" class="dc-gb-btn" (click)="gb.remotesModalOpen.set(false)">
            Close
          </button>
          <button
            type="button"
            class="dc-gb-btn primary"
            [disabled]="!gb.newRemoteName().trim() || !gb.newRemoteUrl().trim()"
            (click)="gb.addGitRemote()"
          >
            Add Remote
          </button>
        </div>
      </div>
    </dc-modal-dialog>

    <!-- VCS OPERATIONS POPUP (Ctrl+V) -->
    <dc-modal-dialog
      [open]="gb.vcsPopupOpen()"
      title="VCS Operations Popup"
      width="480px"
      (closed)="gb.closeVcsPopup()"
    >
      <div class="dc-gb-vcs-popup" (keydown)="gb.onVcsPopupKeydown($event)">
        <div class="dc-gb-search-box">
          <dc-icon name="search" [size]="13" tone="muted" />
          <input
            #vcsQueryInput
            type="search"
            class="dc-gb-input"
            aria-label="Filter VCS operations"
            placeholder="Search Git operation..."
            [value]="gb.vcsQuery()"
            (input)="gb.onVcsQueryInput($event)"
          />
        </div>

        <div class="dc-gb-vcs-list" role="menu" aria-label="Git VCS operations">
          @for (op of gb.filteredVcsOperations(); track op.id; let idx = $index) {
            <button
              type="button"
              role="menuitem"
              class="dc-gb-vcs-item"
              [class.active]="idx === gb.vcsActiveIndex()"
              (mouseenter)="gb.vcsActiveIndex.set(idx)"
              (click)="gb.executeVcsOperation(op)"
            >
              <div class="dc-gb-vcs-item-lead">
                <dc-icon [name]="op.icon" [size]="15" tone="accent" />
                <div class="dc-gb-vcs-item-main">
                  <span class="dc-gb-vcs-label">{{ op.label }}</span>
                  <span class="dc-gb-vcs-desc">{{ op.description }}</span>
                </div>
              </div>
              @if (op.shortcut) {
                <kbd class="dc-gb-kbd">{{ op.shortcut }}</kbd>
              }
            </button>
          }
        </div>
      </div>
    </dc-modal-dialog>
  `,
})
export class GitModalsComponent {
  readonly gb = inject(GIT_BROWSER_HOST);
  private readonly tagNameInputRef = viewChild<ElementRef<HTMLInputElement>>('tagNameInput');
  private readonly vcsQueryInputRef = viewChild<ElementRef<HTMLInputElement>>('vcsQueryInput');
  private readonly mergeBranchSelectRef =
    viewChild<ElementRef<HTMLSelectElement>>('mergeBranchSelect');
  private readonly resetTargetInputRef =
    viewChild<ElementRef<HTMLInputElement>>('resetTargetInput');
  private readonly newRemoteNameInputRef =
    viewChild<ElementRef<HTMLInputElement>>('newRemoteNameInput');

  constructor() {
    effect(() => {
      if (this.gb.tagModalTarget() !== null) {
        queueMicrotask(() => {
          const el = this.tagNameInputRef()?.nativeElement;
          el?.focus();
          el?.select();
        });
      }
    });

    effect(() => {
      if (this.gb.vcsPopupOpen()) {
        this.gb.vcsActiveIndex.set(0);
        queueMicrotask(() => {
          const el = this.vcsQueryInputRef()?.nativeElement;
          el?.focus();
          el?.select();
        });
      }
    });

    effect(() => {
      if (this.gb.mergeModalOpen()) {
        queueMicrotask(() => this.mergeBranchSelectRef()?.nativeElement.focus());
      }
    });

    effect(() => {
      if (this.gb.resetModalOpen()) {
        queueMicrotask(() => {
          const el = this.resetTargetInputRef()?.nativeElement;
          el?.focus();
          el?.select();
        });
      }
    });

    effect(() => {
      if (this.gb.remotesModalOpen()) {
        queueMicrotask(() => this.newRemoteNameInputRef()?.nativeElement.focus());
      }
    });
  }
}
