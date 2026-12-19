import { Component, ElementRef, effect, inject, viewChild } from '@angular/core';
import { ModalDialogComponent } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-action-modals',
  imports: [ModalDialogComponent],
  host: { style: 'display: contents' },
  template: `
    <dc-modal-dialog
      [open]="wb.unsavedCloseModalOpen()"
      title="Unsaved Changes"
      width="480px"
      [lightDismiss]="false"
      (closed)="wb.cancelCloseWindow()"
    >
      <div class="conflict-modal-body">
        <p class="conflict-modal-desc">
          You have {{ wb.dirtyBuffers().length }} unsaved file(s). Save your changes before
          {{
            wb.pendingUnsavedActionKind() === 'switchProject'
              ? 'switching projects'
              : 'closing Dev Commander'
          }}?
        </p>
        @if (wb.dirtyBuffers().length > 0) {
          <ul class="conflict-modal-path">
            @for (buf of wb.dirtyBuffers(); track buf.id) {
              <li>{{ buf.path || buf.title }}</li>
            }
          </ul>
        }
      </div>
      <div dcModalFooter class="folder-modal-actions">
        <button
          #unsavedCancelBtn
          type="button"
          class="icon-btn"
          data-autofocus="true"
          (click)="wb.cancelCloseWindow()"
        >
          Cancel
        </button>
        <button type="button" class="icon-btn" (click)="wb.discardChangesAndCloseWindow()">
          Discard Changes
        </button>
        <button type="button" class="icon-btn run-btn" (click)="wb.saveAllAndCloseWindow()">
          {{
            wb.pendingUnsavedActionKind() === 'switchProject'
              ? 'Save All & Switch'
              : 'Save All & Close'
          }}
        </button>
      </div>
    </dc-modal-dialog>

    <dc-modal-dialog
      [open]="wb.externalFileConflict() !== null"
      title="File Changed on Disk"
      width="520px"
      (closed)="wb.resolveExternalFileConflict('keep')"
    >
      @if (wb.externalFileConflict(); as conflict) {
        <div class="conflict-modal-body">
          <p class="conflict-modal-desc">
            <strong>{{ conflict.title }}</strong> was modified externally on disk while you have
            unsaved changes in the editor.
          </p>
          <div class="conflict-modal-path">{{ conflict.path }}</div>
          <div class="folder-modal-actions">
            <button type="button" class="icon-btn" (click)="wb.resolveExternalFileConflict('keep')">
              Keep My Changes
            </button>
            <button
              type="button"
              class="icon-btn"
              (click)="wb.resolveExternalFileConflict('overwrite')"
            >
              Overwrite Disk
            </button>
            <button
              type="button"
              class="icon-btn run-btn"
              (click)="wb.resolveExternalFileConflict('reload')"
            >
              Load Disk Version
            </button>
          </div>
        </div>
      }
    </dc-modal-dialog>

    <dc-modal-dialog
      [open]="wb.folderModalOpen()"
      [title]="wb.folderModalAttach() ? 'Attach Project Folder' : 'Open Project Folder'"
      width="480px"
      (closed)="wb.folderModalOpen.set(false)"
    >
      <form class="settings-form" (submit)="wb.submitFolderModal($event)">
        <label class="setting-row" for="open-folder-path">
          <span>Project Directory Path</span>
        </label>
        <input
          id="open-folder-path"
          type="text"
          class="folder-path-input"
          data-autofocus="true"
          placeholder="/Users/you/projects/my-app"
          [value]="wb.folderPathDraft()"
          (input)="wb.onFolderPathInput($event)"
        />
        <div class="folder-modal-actions">
          <button type="button" class="icon-btn" (click)="wb.folderModalOpen.set(false)">
            Cancel
          </button>
          <button type="submit" class="icon-btn run-btn">
            {{ wb.folderModalAttach() ? 'Attach Folder' : 'Open Folder' }}
          </button>
        </div>
      </form>
    </dc-modal-dialog>

    <dc-modal-dialog
      [open]="wb.saveAsModalOpen()"
      title="Save As..."
      width="480px"
      (closed)="wb.saveAsModalOpen.set(false)"
    >
      <form class="settings-form" (submit)="wb.submitSaveAsModal($event)">
        <label class="setting-row" for="save-as-path-input">
          <span>Target File Path</span>
        </label>
        <input
          id="save-as-path-input"
          type="text"
          class="folder-path-input"
          data-autofocus="true"
          [value]="wb.saveAsPathDraft()"
          (input)="wb.onSaveAsPathInput($event)"
        />
        <div class="folder-modal-actions">
          <button type="button" class="icon-btn" (click)="wb.saveAsModalOpen.set(false)">
            Cancel
          </button>
          <button type="submit" class="icon-btn run-btn">Save As</button>
        </div>
      </form>
    </dc-modal-dialog>

    <dc-modal-dialog
      [open]="wb.renameFileModalOpen()"
      title="Rename File"
      width="440px"
      (closed)="wb.renameFileModalOpen.set(false)"
    >
      <form class="settings-form" (submit)="wb.submitRenameFileModal($event)">
        <label class="setting-row" for="rename-file-name-input">
          <span>New File Name</span>
        </label>
        <input
          id="rename-file-name-input"
          type="text"
          class="folder-path-input"
          data-autofocus="true"
          [value]="wb.renameFileDraft()"
          (input)="wb.onRenameFileInput($event)"
        />
        <div class="folder-modal-actions">
          <button type="button" class="icon-btn" (click)="wb.renameFileModalOpen.set(false)">
            Cancel
          </button>
          <button type="submit" class="icon-btn run-btn">Rename</button>
        </div>
      </form>
    </dc-modal-dialog>

    <dc-modal-dialog
      [open]="wb.pendingCreateIgnoreFile() !== null"
      [title]="'Create ' + (wb.pendingCreateIgnoreFile()?.ignoreFileName ?? '.gitignore') + ' File'"
      width="480px"
      (closed)="wb.cancelCreateIgnoreFile()"
    >
      @if (wb.pendingCreateIgnoreFile(); as req) {
        <div class="conflict-modal-body">
          <p class="conflict-modal-desc">
            No <strong>{{ req.ignoreFileName }}</strong> file was found in the project root. Do you
            want to create it and add <strong>{{ req.relativeTarget }}</strong>?
          </p>
          <div class="conflict-modal-path">{{ req.ignoreFilePath }}</div>
        </div>
      }
      <div dcModalFooter class="folder-modal-actions">
        <button type="button" class="icon-btn" (click)="wb.cancelCreateIgnoreFile()">Cancel</button>
        <button
          type="button"
          class="icon-btn run-btn"
          data-autofocus="true"
          (click)="wb.confirmCreateIgnoreFile()"
        >
          Create
        </button>
      </div>
    </dc-modal-dialog>

    <dc-modal-dialog
      [open]="wb.cloneService.confirmCloseOnboardingOpen()"
      [title]="wb.i18n.t('clone.confirmCloseOnboarding.title')"
      width="480px"
      [lightDismiss]="false"
      [ariaDescribedBy]="'dc-clone-confirm-onboarding-desc'"
      (closed)="wb.cloneService.cancelCloseOnboarding()"
    >
      <div class="conflict-modal-body" data-testid="clone-confirm-close-onboarding-dialog">
        <p
          id="dc-clone-confirm-onboarding-desc"
          class="conflict-modal-desc"
          data-testid="clone-confirm-close-onboarding-message"
        >
          {{ wb.i18n.t('clone.confirmCloseOnboarding.message') }}
        </p>
      </div>
      <div dcModalFooter class="folder-modal-actions">
        <button
          type="button"
          class="icon-btn"
          data-autofocus="true"
          data-testid="clone-confirm-close-onboarding-cancel"
          aria-describedby="dc-clone-confirm-onboarding-desc"
          (click)="wb.cloneService.cancelCloseOnboarding()"
        >
          {{ wb.i18n.t('clone.confirmCloseOnboarding.cancel') }}
        </button>
        <button
          type="button"
          class="icon-btn run-btn"
          data-testid="clone-confirm-close-onboarding-confirm"
          aria-describedby="dc-clone-confirm-onboarding-desc"
          (click)="wb.cloneService.confirmCloseOnboardingAndOpen()"
        >
          {{ wb.i18n.t('clone.confirmCloseOnboarding.confirm') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
})
export class WorkbenchActionModalsComponent {
  readonly wb = inject(IdeWorkbenchController);
  private readonly cancelBtn = viewChild<ElementRef<HTMLButtonElement>>('unsavedCancelBtn');

  constructor() {
    effect(() => {
      this.wb.unsavedCancelBtn.set(this.cancelBtn() ?? null);
    });
  }
}
