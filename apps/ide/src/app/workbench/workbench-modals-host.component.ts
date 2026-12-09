import { Component, ElementRef, effect, inject, viewChild } from '@angular/core';
import {
  InlineAiPromptComponent,
  McpApprovalElicitationModalsComponent,
} from '@dev-commander/ide-workbench/ai';
import { FrameworkGeneratorComponent } from '@dev-commander/ide-workbench/frameworks';
import { LocalHistoryDialogComponent } from '@dev-commander/ide-workbench/local-history';
import { WorkspaceEditPreviewModalComponent } from '@dev-commander/ide-workbench/lsp';
import {
  RecentLocationsComponent,
  SwitcherModalComponent,
} from '@dev-commander/ide-workbench/productivity';
import { QuickNavComponent } from '@dev-commander/ide-workbench/search';
import { SettingsDialogComponent } from '@dev-commander/ide-workbench/settings';
import {
  CopyPathDialogComponent,
  CreateGistDialogComponent,
  LocalHistoryLabelDialogComponent,
} from '@dev-commander/ide-workbench/tab-actions';
import {
  CommandPaletteComponent,
  ContextMenuComponent,
  DcIconComponent,
  ModalDialogComponent,
  ToastHostComponent,
} from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';
import { WorkspaceTrustPromptComponent } from './workspace-trust-prompt.component';

@Component({
  selector: 'dc-workbench-modals-host',
  imports: [
    CommandPaletteComponent,
    ContextMenuComponent,
    CopyPathDialogComponent,
    CreateGistDialogComponent,
    DcIconComponent,
    FrameworkGeneratorComponent,
    InlineAiPromptComponent,
    LocalHistoryDialogComponent,
    LocalHistoryLabelDialogComponent,
    McpApprovalElicitationModalsComponent,
    ModalDialogComponent,
    QuickNavComponent,
    RecentLocationsComponent,
    SettingsDialogComponent,
    SwitcherModalComponent,
    ToastHostComponent,
    WorkspaceEditPreviewModalComponent,
    WorkspaceTrustPromptComponent,
  ],
  host: { style: 'display: contents' },
  template: `
    @if (wb.inlineAiOpen()) {
      @defer (when wb.inlineAiOpen()) {
        <dc-inline-ai-prompt
          [filePath]="wb.activeFileDisplayPath()"
          [language]="wb.activeFileDisplayLanguage()"
          [originalCode]="wb.inlineAiOriginalCode()"
          [visible]="wb.inlineAiOpen()"
          (visibleChange)="wb.inlineAiOpen.set($event)"
          (accepted)="wb.onInlineAiAccepted($event)"
          (rejected)="wb.inlineAiOpen.set(false)"
        />
      }
    }

    <dc-workspace-trust-prompt />
    <dc-workspace-edit-preview-modal />
    <dc-mcp-approval-elicitation-modals (openExternalUrlRequested)="wb.openExternalUrl($event)" />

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
        <button #unsavedCancelBtn type="button" class="icon-btn" (click)="wb.cancelCloseWindow()">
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

    @if (wb.settingsOpen()) {
      @defer (when wb.settingsOpen()) {
        <dc-settings-dialog
          [open]="wb.settingsOpen()"
          [initialPage]="wb.settingsInitialPage()"
          (applied)="wb.onSettingsApplied($event)"
          (closed)="wb.closeSettings()"
        />
      }
    }

    @if (wb.generatorOpen()) {
      @defer (when wb.generatorOpen()) {
        <dc-framework-generator
          [open]="wb.generatorOpen()"
          [initialTargetDir]="wb.defaultGeneratorTargetDir()"
          (closed)="wb.generatorOpen.set(false)"
          (filesGenerated)="wb.onFilesGenerated($event)"
        />
      }
    }

    <dc-command-palette
      [open]="wb.commandPaletteOpen()"
      [extraItems]="wb.paletteExtraItems()"
      (queryChange)="wb.onCommandPaletteQueryChange($event)"
      (closed)="wb.closeCommandPalette()"
    />

    @if (wb.quickNavOpen()) {
      @defer (when wb.quickNavOpen()) {
        <dc-quick-nav
          [open]="wb.quickNavOpen()"
          [(mode)]="wb.quickNavMode"
          [activeFilePath]="wb.activeFileDisplayPath()"
          [activeRelPath]="wb.activeFileDisplayPath()"
          (navigate)="wb.onQuickNavNavigate($event)"
          (closed)="wb.quickNavOpen.set(false)"
        />
      }
    }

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

    @if (wb.switcherOpen()) {
      @defer (when wb.switcherOpen()) {
        <dc-ide-switcher
          [open]="wb.switcherOpen()"
          [openTabs]="wb.switcherOpenTabs()"
          [activeTabId]="wb.activeSwitcherTabId()"
          (toolWindowSelected)="wb.onSwitcherToolSelected($event)"
          (tabSelected)="wb.onSwitcherTabSelected($event)"
          (tabClosed)="wb.onSwitcherTabClosed($event)"
          (closed)="wb.switcherOpen.set(false)"
        />
      }
    }

    @if (wb.recentLocationsOpen()) {
      @defer (when wb.recentLocationsOpen()) {
        <dc-recent-locations
          [open]="wb.recentLocationsOpen()"
          (locationSelected)="wb.onRecentLocationSelected($event)"
          (closed)="wb.recentLocationsOpen.set(false)"
        />
      }
    }

    @if (wb.copyPathDialogOpen()) {
      @defer (when wb.copyPathDialogOpen()) {
        <dc-copy-path-dialog
          [open]="wb.copyPathDialogOpen()"
          [filePath]="wb.copyPathTarget() || wb.activeFileDisplayPath()"
          [workspaceRoot]="wb.activeProjectRoot()"
          [repoRoot]="wb.activeProjectRoot()"
          [line]="wb.copyPathLine()"
          [column]="wb.copyPathColumn()"
          [remoteRepoUrl]="wb.activeGitRemoteUrl()"
          [branchOrCommit]="wb.gitBranchLabel() || null"
          [options]="wb.copyPathOptions()"
          (copied)="wb.onCopyPathCopied($event)"
          (closed)="wb.copyPathDialogOpen.set(false)"
        />
      }
    }

    @if (wb.createGistDialogOpen()) {
      @defer (when wb.createGistDialogOpen()) {
        <dc-create-gist-dialog
          [open]="wb.createGistDialogOpen()"
          [initialFileName]="wb.gistTargetFileName() || wb.activeFileDisplayName()"
          [initialContent]="wb.gistTargetContent()"
          [providerSubmit]="wb.submitCreateGist"
          (gistCreated)="wb.onGistCreated($event)"
          (closed)="wb.createGistDialogOpen.set(false)"
        />
      }
    }

    @if (wb.historyLabelDialogOpen()) {
      @defer (when wb.historyLabelDialogOpen()) {
        <dc-local-history-label-dialog
          [open]="wb.historyLabelDialogOpen()"
          [filePath]="wb.historyLabelTargetPath() || wb.activeFileDisplayPath()"
          (labelCreated)="wb.onLocalHistoryLabelCreated($event)"
          (closed)="wb.historyLabelDialogOpen.set(false)"
        />
      }
    }

    @if (wb.localHistoryDialogOpen()) {
      @defer (when wb.localHistoryDialogOpen()) {
        <dc-local-history-dialog
          [open]="wb.localHistoryDialogOpen()"
          [mode]="wb.localHistoryMode()"
          [filePath]="wb.localHistoryTargetPath() || wb.activeFileDisplayPath()"
          [projectRoot]="wb.activeProjectRoot()"
          [selectionRange]="wb.localHistorySelectionRange()"
          [currentBufferContent]="wb.localHistoryCurrentContent()"
          (reverted)="wb.onLocalHistoryReverted($event)"
          (labelCreated)="wb.onLocalHistoryDialogLabelCreated($event)"
          (closed)="wb.localHistoryDialogOpen.set(false)"
        />
      }
    }

    @if (
      wb.productivityService.viewModes().screencastMode &&
        wb.productivityService.screencastEvents()[0];
      as hud
    ) {
      <div class="screencast-hud" role="status" aria-live="polite">
        <kbd>{{ hud.keys }}</kbd>
      </div>
    }

    @if (wb.osFileDropActive()) {
      <div class="workbench-drop-overlay" role="status" aria-live="polite">
        <div class="workbench-drop-card">
          <dc-icon name="folder-open" [size]="24" tone="accent" />
          <span>Drop files or folders to open in Dev Commander</span>
          <span class="workbench-drop-sub"
            >Files open in Super-Editor; folders open in Explorer</span
          >
        </div>
      </div>
    }

    <dc-context-menu />
    <dc-toast-host />
  `,
})
export class WorkbenchModalsHostComponent {
  readonly wb = inject(IdeWorkbenchController);
  private readonly cancelBtn = viewChild<ElementRef<HTMLButtonElement>>('unsavedCancelBtn');

  constructor() {
    effect(() => {
      this.wb.unsavedCancelBtn.set(this.cancelBtn() ?? null);
    });
  }
}
