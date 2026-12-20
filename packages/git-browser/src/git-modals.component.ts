import { Component, ElementRef, computed, effect, inject, viewChild } from '@angular/core';
import { DcIconComponent, I18nService, ModalDialogComponent } from '@dev-commander/ui-kit';
import { GitBrowserOpsService } from './git-browser-ops.service';
import { GIT_BROWSER_HOST } from './git-browser.renderers';
import {
  GitOperationNoteComponent,
  GitUnsavedNoteComponent,
} from './git-sync-dialog-parts.component';

@Component({
  selector: 'dc-git-modals',
  imports: [
    DcIconComponent,
    GitOperationNoteComponent,
    GitUnsavedNoteComponent,
    ModalDialogComponent,
  ],
  host: { style: 'display: contents' },
  styleUrls: ['./git-browser-shared.css', './git-sync-dialogs.css', './git-modals.component.css'],
  template: `
    <!-- Destructive Confirmation Modal (Discard / Reset / Delete Branch) -->
    <dc-modal-dialog
      [open]="gb.pendingConfirm() !== null"
      [title]="confirmTitle()"
      [alertDialog]="true"
      width="440px"
      (closed)="ops.closePendingConfirm()"
    >
      @if (gb.pendingConfirm(); as confirm) {
        <div class="dc-gb-confirm-body" data-testid="git-confirm-dialog">
          <p>{{ confirm.message }}</p>
          @if (ops.modalError(); as err) {
            <div class="dc-gsd-error" data-testid="git-confirm-error" role="alert">
              <span class="dc-gsd-error-text">{{ err }}</span>
            </div>
          }
          <div class="dc-gb-inline-actions">
            <button
              type="button"
              class="dc-gb-btn"
              data-autofocus="true"
              data-testid="git-confirm-cancel"
              [disabled]="ops.modalBusy()"
              (click)="ops.closePendingConfirm()"
            >
              {{ i18n.t('common.cancel') }}
            </button>
            <button
              type="button"
              class="dc-gb-btn danger"
              data-testid="git-confirm-submit"
              [disabled]="ops.modalBusy()"
              (click)="gb.runConfirmedAction()"
            >
              {{ confirm.confirmLabel }}
            </button>
          </div>
        </div>
      }
    </dc-modal-dialog>

    <!-- Create Tag Modal -->
    <dc-modal-dialog
      [open]="gb.tagModalTarget() !== null"
      [title]="i18n.t('git.modal.tag.title')"
      width="420px"
      (closed)="ops.closeTagDialog()"
    >
      @if (gb.tagModalTarget() !== null) {
        <div class="dc-gb-confirm-body" data-testid="git-tag-dialog">
          <div class="dc-gb-field">
            <label for="dc-git-tag-name">{{ i18n.t('git.modal.tag.nameLabel') }}</label>
            <input
              #tagNameInput
              id="dc-git-tag-name"
              type="text"
              class="dc-gb-input"
              data-autofocus="true"
              data-testid="git-tag-name"
              [placeholder]="i18n.t('git.modal.tag.namePlaceholder')"
              [disabled]="ops.modalBusy()"
              [value]="gb.newTagName()"
              (input)="gb.onNewTagNameInput($event)"
              (keydown.enter)="gb.submitCreateTag()"
            />
          </div>
          <div class="dc-gb-field">
            <label for="dc-git-tag-message">{{ i18n.t('git.modal.tag.messageLabel') }}</label>
            <input
              id="dc-git-tag-message"
              type="text"
              class="dc-gb-input"
              data-testid="git-tag-message"
              [placeholder]="i18n.t('git.modal.tag.messagePlaceholder')"
              [disabled]="ops.modalBusy()"
              [value]="gb.newTagMessage()"
              (input)="gb.onNewTagMessageInput($event)"
              (keydown.enter)="gb.submitCreateTag()"
            />
          </div>
          @if (ops.modalError(); as err) {
            <div class="dc-gsd-error" data-testid="git-tag-error" role="alert">
              <span class="dc-gsd-error-text">{{ err }}</span>
            </div>
          }
          <div class="dc-gb-inline-actions">
            <button
              type="button"
              class="dc-gb-btn"
              data-testid="git-tag-cancel"
              [disabled]="ops.modalBusy()"
              (click)="ops.closeTagDialog()"
            >
              {{ i18n.t('common.cancel') }}
            </button>
            <button
              type="button"
              class="dc-gb-btn primary"
              data-testid="git-tag-submit"
              [disabled]="!gb.newTagName().trim() || ops.modalBusy()"
              (click)="gb.submitCreateTag()"
            >
              {{ i18n.t('git.modal.tag.submit') }}
            </button>
          </div>
        </div>
      }
    </dc-modal-dialog>

    <!-- Merge Branch Modal -->
    <dc-modal-dialog
      [open]="gb.mergeModalOpen()"
      [title]="i18n.t('git.modal.merge.title')"
      width="460px"
      (closed)="ops.closeMergeDialog()"
    >
      @if (gb.mergeModalOpen()) {
        <div class="dc-gb-confirm-body" data-testid="git-merge-dialog">
          <div class="dc-gb-field">
            <label for="dc-git-merge-branch">
              {{ i18n.t('git.modal.merge.branchLabel', { branch: headBranchLabel() }) }}
            </label>
            <select
              #mergeBranchSelect
              id="dc-git-merge-branch"
              class="dc-gb-select"
              data-autofocus="true"
              data-testid="git-merge-branch"
              [disabled]="ops.modalBusy() || ops.modalLoading() || ops.modalOperation() !== null"
              [value]="gb.mergeTargetBranch()"
              (change)="gb.onMergeTargetChange($event)"
              (keydown.enter)="gb.submitMergeDialog()"
            >
              @for (br of gb.mergeableBranches(); track br.kind + ':' + br.name) {
                <option [value]="br.name" [selected]="br.name === gb.mergeTargetBranch()">
                  {{ br.name }}
                </option>
              } @empty {
                <option value="">{{ i18n.t('git.modal.merge.noBranches') }}</option>
              }
            </select>
          </div>

          <dc-git-unsaved-note [files]="ops.modalUnsavedFiles()" />

          @if (ops.modalOperation(); as op) {
            <dc-git-operation-note
              [kind]="op"
              [repoPath]="gb.repoPath()"
              [workingCopy]="gb.workingCopy()"
              [detail]="ops.modalError() ?? ''"
              (resolve)="ops.resolveConflictsFromModal()"
              (aborted)="ops.onModalOperationAborted()"
            />
          } @else if (ops.modalError(); as err) {
            <div class="dc-gsd-error" data-testid="git-merge-error" role="alert">
              <span class="dc-gsd-error-text">{{ err }}</span>
            </div>
          }
          @if (ops.modalNotice(); as notice) {
            <p class="dc-gsd-note" role="status">{{ notice }}</p>
          }

          <div class="dc-gb-inline-actions">
            <button
              type="button"
              class="dc-gb-btn"
              data-testid="git-merge-cancel"
              (click)="ops.closeMergeDialog()"
            >
              {{ ops.modalOperation() ? i18n.t('common.close') : i18n.t('common.cancel') }}
            </button>
            <button
              type="button"
              class="dc-gb-btn primary"
              data-testid="git-merge-submit"
              [disabled]="
                !gb.mergeTargetBranch() ||
                ops.modalBusy() ||
                ops.modalLoading() ||
                ops.modalOperation() !== null
              "
              (click)="gb.submitMergeDialog()"
            >
              {{
                ops.modalBusy()
                  ? i18n.t('git.modal.merge.running')
                  : i18n.t('git.modal.merge.submit')
              }}
            </button>
          </div>
        </div>
      }
    </dc-modal-dialog>

    <!-- Reset HEAD Modal -->
    <dc-modal-dialog
      [open]="gb.resetModalOpen()"
      [title]="i18n.t('git.modal.reset.title')"
      width="480px"
      (closed)="ops.closeResetHeadDialog()"
    >
      @if (gb.resetModalOpen()) {
        <div class="dc-gb-confirm-body" data-testid="git-reset-dialog">
          <div class="dc-gb-field">
            <label for="dc-git-reset-target">{{ i18n.t('git.modal.reset.targetLabel') }}</label>
            <input
              #resetTargetInput
              id="dc-git-reset-target"
              type="text"
              class="dc-gb-input"
              data-autofocus="true"
              data-testid="git-reset-target"
              [placeholder]="i18n.t('git.modal.reset.targetPlaceholder')"
              [disabled]="ops.modalBusy() || ops.modalLoading() || ops.modalOperation() !== null"
              [value]="gb.resetTargetRef()"
              (input)="gb.onResetTargetInput($event)"
              (keydown.enter)="gb.submitResetDialog()"
            />
          </div>
          <div class="dc-gb-field">
            <label for="dc-git-reset-mode">{{ i18n.t('git.modal.reset.modeLabel') }}</label>
            <select
              id="dc-git-reset-mode"
              class="dc-gb-select"
              data-testid="git-reset-mode"
              [disabled]="ops.modalBusy() || ops.modalLoading() || ops.modalOperation() !== null"
              [value]="gb.resetMode()"
              (change)="gb.onResetModeChange($event)"
              (keydown.enter)="gb.submitResetDialog()"
            >
              <option value="soft" [selected]="gb.resetMode() === 'soft'">
                {{ i18n.t('git.modal.reset.modeSoft') }}
              </option>
              <option value="mixed" [selected]="gb.resetMode() === 'mixed'">
                {{ i18n.t('git.modal.reset.modeMixed') }}
              </option>
              <option value="hard" [selected]="gb.resetMode() === 'hard'">
                {{ i18n.t('git.modal.reset.modeHard') }}
              </option>
            </select>
          </div>

          @if (gb.resetMode() === 'hard') {
            @if (ops.modalUnsavedFiles().length > 0) {
              <div class="dc-gb-hard-warning" data-testid="git-reset-hard-unsaved" role="note">
                <dc-icon name="warning" [size]="14" tone="warning" />
                <div>
                  <span>
                    {{
                      i18n.t('git.modal.reset.hardUnsavedNote', {
                        count: ops.modalUnsavedFiles().length,
                      })
                    }}
                  </span>
                  <ul>
                    @for (file of ops.modalUnsavedFiles(); track file) {
                      <li class="dc-gsd-mono">{{ file }}</li>
                    }
                  </ul>
                </div>
              </div>
            }
          } @else {
            <dc-git-unsaved-note [files]="ops.modalUnsavedFiles()" />
          }

          @if (ops.modalOperation(); as op) {
            <dc-git-operation-note
              [kind]="op"
              [repoPath]="gb.repoPath()"
              [workingCopy]="gb.workingCopy()"
              [detail]="ops.modalError() ?? ''"
              (resolve)="ops.resolveConflictsFromModal()"
              (aborted)="ops.onModalOperationAborted()"
            />
          } @else if (ops.modalError(); as err) {
            <div class="dc-gsd-error" data-testid="git-reset-error" role="alert">
              <span class="dc-gsd-error-text">{{ err }}</span>
            </div>
          }
          @if (ops.modalNotice(); as notice) {
            <p class="dc-gsd-note" role="status">{{ notice }}</p>
          }

          <div class="dc-gb-inline-actions">
            <button
              type="button"
              class="dc-gb-btn"
              data-testid="git-reset-cancel"
              (click)="ops.closeResetHeadDialog()"
            >
              {{ ops.modalOperation() ? i18n.t('common.close') : i18n.t('common.cancel') }}
            </button>
            <button
              type="button"
              class="dc-gb-btn danger"
              data-testid="git-reset-submit"
              [disabled]="
                !gb.resetTargetRef().trim() ||
                ops.modalBusy() ||
                ops.modalLoading() ||
                ops.modalOperation() !== null
              "
              (click)="gb.submitResetDialog()"
            >
              {{ i18n.t('git.modal.reset.submit', { mode: gb.resetMode() }) }}
            </button>
          </div>
        </div>
      }
    </dc-modal-dialog>

    <!-- Manage Remotes Modal -->
    <dc-modal-dialog
      [open]="gb.remotesModalOpen()"
      [title]="i18n.t('git.modal.remotes.title')"
      width="500px"
      (closed)="ops.closeRemotesDialog()"
    >
      @if (gb.remotesModalOpen()) {
        <div class="dc-gb-confirm-body" data-testid="git-remotes-dialog">
          <div class="dc-gb-list">
            @for (remote of gb.remotes(); track remote.name) {
              <div class="dc-gb-list-row" data-testid="git-remote-row">
                <div class="dc-gb-vcs-item-main">
                  <span class="dc-gb-vcs-label">{{ remote.name }}</span>
                  <span class="dc-gb-vcs-desc">{{ remote.fetchUrl }}</span>
                </div>
                <button
                  type="button"
                  class="dc-gb-btn compact danger"
                  data-testid="git-remote-remove"
                  [attr.aria-label]="i18n.t('git.modal.remotes.removeAria', { name: remote.name })"
                  [disabled]="ops.modalBusy()"
                  (click)="gb.removeGitRemote(remote.name)"
                >
                  {{ i18n.t('git.modal.remotes.remove') }}
                </button>
              </div>
            } @empty {
              <div class="dc-gb-empty" data-testid="git-remotes-empty">
                {{ i18n.t('git.modal.remotes.empty') }}
              </div>
            }
          </div>
          <div class="dc-gb-form-grid">
            <div class="dc-gb-field">
              <label for="dc-git-remote-name">{{ i18n.t('git.modal.remotes.nameLabel') }}</label>
              <input
                #newRemoteNameInput
                id="dc-git-remote-name"
                type="text"
                class="dc-gb-input"
                data-autofocus="true"
                data-testid="git-remote-name"
                [placeholder]="i18n.t('git.modal.remotes.namePlaceholder')"
                [disabled]="ops.modalBusy()"
                [value]="gb.newRemoteName()"
                (input)="gb.onNewRemoteNameInput($event)"
                (keydown.enter)="gb.addGitRemote()"
              />
            </div>
            <div class="dc-gb-field grow">
              <label for="dc-git-remote-url">{{ i18n.t('git.modal.remotes.urlLabel') }}</label>
              <input
                id="dc-git-remote-url"
                type="text"
                class="dc-gb-input"
                data-testid="git-remote-url"
                [placeholder]="i18n.t('git.modal.remotes.urlPlaceholder')"
                [disabled]="ops.modalBusy()"
                [value]="gb.newRemoteUrl()"
                (input)="gb.onNewRemoteUrlInput($event)"
                (keydown.enter)="gb.addGitRemote()"
              />
            </div>
          </div>
          @if (ops.modalError(); as err) {
            <div class="dc-gsd-error" data-testid="git-remotes-error" role="alert">
              <span class="dc-gsd-error-text">{{ err }}</span>
            </div>
          }
          <div class="dc-gb-inline-actions">
            <button
              type="button"
              class="dc-gb-btn"
              data-testid="git-remotes-close"
              (click)="ops.closeRemotesDialog()"
            >
              {{ i18n.t('common.close') }}
            </button>
            <button
              type="button"
              class="dc-gb-btn primary"
              data-testid="git-remote-add"
              [disabled]="
                !gb.newRemoteName().trim() || !gb.newRemoteUrl().trim() || ops.modalBusy()
              "
              (click)="gb.addGitRemote()"
            >
              {{ i18n.t('git.modal.remotes.add') }}
            </button>
          </div>
        </div>
      }
    </dc-modal-dialog>

    <!-- VCS OPERATIONS POPUP (Ctrl+V) -->
    <dc-modal-dialog
      [open]="gb.vcsPopupOpen()"
      [title]="i18n.t('git.modal.vcsPopup.title')"
      width="480px"
      (closed)="gb.closeVcsPopup()"
    >
      @if (gb.vcsPopupOpen()) {
        <div class="dc-gb-vcs-popup" tabindex="-1" (keydown)="gb.onVcsPopupKeydown($event)">
          <div class="dc-gb-search-box">
            <dc-icon name="search" [size]="13" tone="muted" />
            <input
              #vcsQueryInput
              type="search"
              class="dc-gb-input"
              data-autofocus="true"
              [attr.aria-label]="i18n.t('git.modal.vcsPopup.filterAria')"
              [placeholder]="i18n.t('git.modal.vcsPopup.filterPlaceholder')"
              [value]="gb.vcsQuery()"
              (input)="gb.onVcsQueryInput($event)"
            />
          </div>

          <div
            class="dc-gb-vcs-list"
            role="menu"
            [attr.aria-label]="i18n.t('git.modal.vcsPopup.menuAria')"
          >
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
      }
    </dc-modal-dialog>
  `,
})
export class GitModalsComponent {
  readonly i18n = inject(I18nService);
  readonly gb = inject(GIT_BROWSER_HOST);
  readonly ops = inject(GitBrowserOpsService);

  readonly confirmTitle = computed(
    () => this.gb.pendingConfirm()?.title ?? this.i18n.t('git.modal.confirmTitle'),
  );
  readonly headBranchLabel = computed(() => this.gb.status().branch ?? 'HEAD');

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
      const open = this.gb.mergeModalOpen();
      const ready = !this.ops.modalLoading() && this.ops.modalOperation() === null;
      const el = this.mergeBranchSelectRef()?.nativeElement;
      if (open && ready && el) {
        queueMicrotask(() => el.focus());
      }
    });

    effect(() => {
      const open = this.gb.resetModalOpen();
      const ready = !this.ops.modalLoading() && this.ops.modalOperation() === null;
      const el = this.resetTargetInputRef()?.nativeElement;
      if (open && ready && el) {
        queueMicrotask(() => {
          el.focus();
          el.select();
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
