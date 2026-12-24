import { Component, computed, inject } from '@angular/core';
import {
  InlineAiPromptComponent,
  McpApprovalElicitationModalsComponent,
} from '@dev-commander/ide-workbench/ai';
import { GitRollbackDialogComponent } from '@dev-commander/git-browser';
import { ExtensionInstallDialogComponent } from '@dev-commander/ide-workbench/extension-dialogs';
import { FrameworkGeneratorComponent } from '@dev-commander/ide-workbench/frameworks';
import { LocalHistoryDialogComponent } from '@dev-commander/ide-workbench/local-history';
import { WorkspaceEditPreviewModalComponent } from '@dev-commander/ide-workbench/lsp';
import {
  RecentLocationsComponent,
  SwitcherModalComponent,
} from '@dev-commander/ide-workbench/productivity';
import {
  BookmarksOverviewDialogComponent,
  MnemonicPickerDialogComponent,
} from '@dev-commander/ide-workbench/bookmarks-modals';
import { QuickNavComponent } from '@dev-commander/ide-workbench/search';
import { OnboardingWizardComponent } from '@dev-commander/ide-workbench/onboarding';
import { SettingsDialogComponent } from '@dev-commander/ide-workbench/settings';
import { UpdateReleaseDialogComponent } from '@dev-commander/ide-workbench/release';
import {
  CopyPathDialogComponent,
  CreateGistDialogComponent,
  LocalHistoryLabelDialogComponent,
} from '@dev-commander/ide-workbench/tab-actions';
import { CommandPaletteComponent } from '@dev-commander/ui-kit/command-palette';
import { IdeWorkbenchController } from './ide-workbench.controller';
import { WorkbenchActionModalsComponent } from './workbench-action-modals.component';
import { WorkbenchBranchPopupComponent } from './workbench-branch-popup.component';
import { WorkbenchClipboardCompareDialogComponent } from './workbench-clipboard-compare-dialog.component';
import { WorkbenchCloneDialogComponent } from './workbench-clone-dialog.component';
import { WorkbenchGitCompareDialogsComponent } from './workbench-git-compare-dialogs.component';
import { WorkbenchGitSyncDialogsComponent } from './workbench-git-sync-dialogs.component';
import { WorkbenchRemoteDialogsComponent } from './workbench-remote-dialogs.component';
import { WorkbenchTransientOverlaysComponent } from './workbench-transient-overlays.component';
import { WorkspaceTrustPromptComponent } from './workspace-trust-prompt.component';

@Component({
  selector: 'dc-workbench-modals-host',
  imports: [
    BookmarksOverviewDialogComponent,
    CommandPaletteComponent,
    CopyPathDialogComponent,
    CreateGistDialogComponent,
    ExtensionInstallDialogComponent,
    FrameworkGeneratorComponent,
    GitRollbackDialogComponent,
    InlineAiPromptComponent,
    LocalHistoryDialogComponent,
    LocalHistoryLabelDialogComponent,
    McpApprovalElicitationModalsComponent,
    MnemonicPickerDialogComponent,
    OnboardingWizardComponent,
    QuickNavComponent,
    RecentLocationsComponent,
    SettingsDialogComponent,
    SwitcherModalComponent,
    UpdateReleaseDialogComponent,
    WorkbenchActionModalsComponent,
    WorkbenchBranchPopupComponent,
    WorkbenchClipboardCompareDialogComponent,
    WorkbenchCloneDialogComponent,
    WorkbenchGitCompareDialogsComponent,
    WorkbenchGitSyncDialogsComponent,
    WorkbenchRemoteDialogsComponent,
    WorkbenchTransientOverlaysComponent,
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

    @if (wb.trustPrompt.pendingRoot() !== null) {
      @defer (when wb.trustPrompt.pendingRoot() !== null) {
        <dc-workspace-trust-prompt />
      }
    }
    @if (wb.lspService.pendingApplyEdit() !== null) {
      @defer (when wb.lspService.pendingApplyEdit() !== null) {
        <dc-workspace-edit-preview-modal />
      }
    }
    @if (
      wb.aiAssistantService.pendingIdeMcpApproval() !== null ||
      wb.aiAssistantService.pendingMcpElicitation() !== null
    ) {
      @defer (
        when
          wb.aiAssistantService.pendingIdeMcpApproval() !== null ||
          wb.aiAssistantService.pendingMcpElicitation() !== null
      ) {
        <dc-mcp-approval-elicitation-modals
          (openExternalUrlRequested)="wb.openExternalUrl($event)"
        />
      }
    }

    @if (hasActionModal()) {
      @defer (when hasActionModal()) {
        <dc-workbench-action-modals />
      }
    }

    @if (wb.settingsOpen()) {
      @defer (when wb.settingsOpen()) {
        <dc-settings-dialog
          #settingsDlg
          [open]="wb.settingsOpen()"
          [initialPage]="wb.settingsInitialPage()"
          [workspaceRoot]="wb.activeProjectRoot()"
          [restrictedMode]="
            !!wb.activeProjectRoot() &&
            (wb.securityService.restrictedMode() || wb.remoteStatusBarLabel() !== 'Local')
          "
          (applied)="wb.onSettingsApplied($event)"
          (closed)="wb.closeSettings()"
          (openOnboardingRequested)="wb.openOnboarding()"
          (openThemeStudioRequested)="wb.themeStudio.open()"
          (openExternalUrlRequested)="wb.openExternalUrl($event)"
          (openSyncConflictDiffRequested)="wb.openSyncConflictInDiff($event)"
          (syncPickFolderRequested)="
            wb.onSyncPickFolder(settingsDlg.setSyncFolderPath.bind(settingsDlg))
          "
          (syncExportFileRequested)="wb.onSyncExportFile($event)"
          (syncImportFileRequested)="wb.onSyncImportFile()"
          (syncProfileApplied)="
            wb.onExternalProfileApplied().then(() => settingsDlg.syncCommittedLocaleBaseline())
          "
        />
      }
    }

    @if (wb.onboardingOpen()) {
      @defer (when wb.onboardingOpen()) {
        <dc-onboarding-wizard
          [open]="wb.onboardingOpen()"
          [workspaceRoot]="wb.activeProjectRoot()"
          (completed)="wb.onOnboardingCompleted($event)"
          (profileApplied)="wb.onExternalProfileApplied()"
          (closed)="wb.onboardingOpen.set(false)"
        />
      }
    }

    @if (wb.updateDialogOpen()) {
      @defer (when wb.updateDialogOpen()) {
        <dc-update-release-dialog
          [open]="wb.updateDialogOpen()"
          [dirtyBuffers]="wb.updateDirtyBufferSummaries()"
          [saveAllBeforeRestart]="wb.saveAllEditorBuffers"
          (closed)="wb.updateDialogOpen.set(false)"
        />
      }
    }

    @if (wb.remoteFolderPickerOpen() || wb.remoteReconnectDialogOpen()) {
      @defer (when wb.remoteFolderPickerOpen() || wb.remoteReconnectDialogOpen()) {
        <dc-workbench-remote-dialogs />
      }
    }

    @if (wb.extensionHostService.pendingInstallApproval() !== null) {
      @defer (when wb.extensionHostService.pendingInstallApproval() !== null) {
        <dc-extension-install-dialog />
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

    <!-- Prefetched on idle so the palette takes keyboard focus without a load delay. -->
    @defer (when wb.commandPaletteOpen(); prefetch on idle) {
      @if (wb.commandPaletteOpen()) {
        <dc-command-palette
          [open]="wb.commandPaletteOpen()"
          [initialScope]="wb.commandPaletteInitialScope()"
          [extraItems]="wb.paletteExtraItems()"
          (queryChange)="wb.onCommandPaletteQueryChange($event)"
          (closed)="wb.closeCommandPalette()"
        />
      }
    }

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

    @if (wb.bookmarks.mnemonicPickerOpen()) {
      @defer (when wb.bookmarks.mnemonicPickerOpen()) {
        <dc-mnemonic-picker-dialog
          [open]="wb.bookmarks.mnemonicPickerOpen()"
          [filePath]="wb.bookmarks.mnemonicPickerFilePath()"
          [line]="wb.bookmarks.mnemonicPickerLine()"
          [description]="wb.bookmarks.mnemonicPickerDescription()"
          (assigned)="wb.bookmarks.onMnemonicAssigned($event)"
          (mnemonicCleared)="wb.bookmarks.onMnemonicCleared($event)"
          (removed)="wb.bookmarks.onMnemonicBookmarkRemoved()"
          (closed)="wb.bookmarks.closeMnemonicPicker()"
        />
      }
    }

    @if (wb.bookmarks.bookmarksOverviewOpen()) {
      @defer (when wb.bookmarks.bookmarksOverviewOpen()) {
        <dc-bookmarks-overview-dialog
          [open]="wb.bookmarks.bookmarksOverviewOpen()"
          (bookmarkSelected)="wb.bookmarks.onOverviewBookmarkSelected($event)"
          (openToolWindowRequested)="wb.bookmarks.onOverviewOpenToolWindow()"
          (assignMnemonicRequested)="wb.bookmarks.onOverviewAssignMnemonic($event)"
          (closed)="wb.bookmarks.closeBookmarksOverview()"
        />
      }
    }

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

    @if (wb.gitActions.rollbackRequest(); as rollback) {
      @defer (when wb.gitActions.rollbackRequest() !== null) {
        <dc-git-rollback-dialog
          [open]="true"
          [repoPath]="rollback.repoPath"
          [scopeKind]="rollback.scopeKind"
          [scopeLabel]="rollback.scopeLabel"
          [files]="rollback.files"
          (rolledBack)="wb.gitActions.onRollbackCompleted($event)"
          (closed)="wb.gitActions.rollbackRequest.set(null)"
        />
      }
    }

    @if (wb.gitActions.compareRequest() !== null) {
      @defer (when wb.gitActions.compareRequest() !== null) {
        <dc-workbench-git-compare-dialogs />
      }
    }

    @if (wb.gitActions.syncRequest() !== null) {
      @defer (when wb.gitActions.syncRequest() !== null) {
        <dc-workbench-git-sync-dialogs />
      }
    }

    @if (wb.cloneService.request() !== null) {
      @defer (when wb.cloneService.request() !== null) {
        <dc-workbench-clone-dialog />
      }
    }

    @if (wb.clipboardCompare.request() !== null) {
      @defer (when wb.clipboardCompare.request() !== null) {
        <dc-workbench-clipboard-compare-dialog />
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

    @if (hasTransientOverlay()) {
      @defer (when hasTransientOverlay()) {
        <dc-workbench-transient-overlays />
      }
    }

    @if (wb.branchPopupOpen()) {
      @defer (when wb.branchPopupOpen()) {
        <dc-workbench-branch-popup [triggerEl]="wb.branchPopupTrigger()" />
      }
    }
  `,
})
export class WorkbenchModalsHostComponent {
  readonly wb = inject(IdeWorkbenchController);
  readonly hasActionModal = computed(
    () =>
      this.wb.unsavedCloseModalOpen() ||
      this.wb.externalFileConflict() !== null ||
      this.wb.folderModalOpen() ||
      this.wb.saveAsModalOpen() ||
      this.wb.renameFileModalOpen() ||
      this.wb.pendingCreateIgnoreFile() !== null ||
      this.wb.cloneService.confirmCloseOnboardingOpen(),
  );
  readonly hasTransientOverlay = computed(
    () =>
      this.wb.osFileDropActive() ||
      (this.wb.productivityService.viewModes().screencastMode &&
        this.wb.productivityService.screencastEvents().length > 0),
  );
}
