import { Component, OnInit, ViewEncapsulation, effect, inject, viewChild } from '@angular/core';
import type { GitConflictThreeWayPayload } from '@dev-commander/git-browser/backend';
import type {
  ArchRunAffectedTestsEvent,
  AttachProcessItem,
  CreateGistDraft,
  CreateGistResult,
  DeadCodeRow,
  InlineAiAcceptEvent,
  ListeningPortItem,
  NotificationRecord,
  ProjectExplorerActionEvent,
  TestNode,
  WebStudioHttpRequestEvent,
} from '@dev-commander/ide-workbench/tokens';
import type { TerminalExplainErrorEvent } from '@dev-commander/shell-console/ai-agent';
import {
  EditorTabActionEvent,
  SuperEditorComponent,
  ViewportFrame,
} from '@dev-commander/super-editor/core';
import { BreadcrumbSegment, DcIconComponent, ToastHostComponent } from '@dev-commander/ui-kit';
import { ContextMenuComponent } from '@dev-commander/ui-kit/context-menu';
import {
  EditorWorkspacePanelKind,
  IdeWorkbenchController,
  WORKBENCH_DOMAIN_SERVICES,
} from './workbench/ide-workbench.controller';
import { WorkbenchBottomDockComponent } from './workbench/workbench-bottom-dock.component';
import { WorkbenchEditorBannersComponent } from './workbench/workbench-editor-banners.component';
import { WorkbenchEditorPanelTabComponent } from './workbench/workbench-editor-panel-tab.component';
import { WorkbenchLeftDockComponent } from './workbench/workbench-left-dock.component';
import { WorkbenchLeftStripeComponent } from './workbench/workbench-left-stripe.component';
import { WorkbenchModalsHostComponent } from './workbench/workbench-modals-host.component';
import { WorkbenchRightDockComponent } from './workbench/workbench-right-dock.component';
import { WorkbenchRightStripeComponent } from './workbench/workbench-right-stripe.component';
import { WorkbenchStatusBarComponent } from './workbench/workbench-status-bar.component';
import { WorkbenchToolbarComponent } from './workbench/workbench-toolbar.component';

export type { EditorWorkspacePanelKind };

@Component({
  selector: 'dc-root',
  imports: [
    ContextMenuComponent,
    DcIconComponent,
    SuperEditorComponent,
    ToastHostComponent,
    WorkbenchBottomDockComponent,
    WorkbenchEditorBannersComponent,
    WorkbenchEditorPanelTabComponent,
    WorkbenchLeftDockComponent,
    WorkbenchLeftStripeComponent,
    WorkbenchModalsHostComponent,
    WorkbenchRightDockComponent,
    WorkbenchRightStripeComponent,
    WorkbenchStatusBarComponent,
    WorkbenchToolbarComponent,
  ],
  providers: [IdeWorkbenchController, ...WORKBENCH_DOMAIN_SERVICES],
  encapsulation: ViewEncapsulation.None,
  templateUrl: './app.html',
  styleUrls: ['./app.css', './app-docks-modals.css'],
  host: {
    '(window:keydown.f6)': 'cycleWorkbenchFocus($event)',
    '(window:keydown)': 'onWorkbenchKeydown($event)',
    '(window:focus)': 'onWorkbenchWindowFocus()',
    '(document:visibilitychange)': 'onDocumentVisibilityChange()',
  },
})
export class App implements OnInit {
  readonly wb = inject(IdeWorkbenchController);
  private readonly editorView = viewChild(SuperEditorComponent);

  // Thin public facades delegating to IdeWorkbenchController for shell consumers & tests.
  readonly themeService = this.wb.themeService;
  readonly iconThemeService = this.wb.iconThemeService;
  readonly layoutService = this.wb.layoutService;
  readonly actionCatalog = this.wb.actionCatalog;
  readonly keyboardDispatcher = this.wb.keyboardDispatcher;
  readonly settingsStore = this.wb.settingsStore;
  readonly httpClientService = this.wb.httpClientService;
  readonly searchService = this.wb.searchService;
  readonly lspService = this.wb.lspService;
  readonly explorerService = this.wb.explorerService;
  readonly packagesService = this.wb.packagesService;
  readonly debugService = this.wb.debugService;
  readonly testRunnerService = this.wb.testRunnerService;
  readonly productivityService = this.wb.productivityService;
  readonly servicesStore = this.wb.servicesStore;
  readonly securityService = this.wb.securityService;
  readonly codeAnalysisService = this.wb.codeAnalysisService;
  readonly aiAgentService = this.wb.aiAgentService;
  readonly aiAssistantService = this.wb.aiAssistantService;
  readonly webStudioService = this.wb.webStudioService;
  readonly profilerService = this.wb.profilerService;
  readonly marketplaceService = this.wb.marketplaceService;
  readonly remoteService = this.wb.remoteService;
  readonly architectureService = this.wb.architectureService;
  readonly collabService = this.wb.collabService;
  readonly commandHistory = this.wb.commandHistory;

  readonly activeFile = this.wb.activeFile;
  readonly activeFileDisplayPath = this.wb.activeFileDisplayPath;
  readonly activeEditorBuffer = this.wb.activeEditorBuffer;
  readonly activeEditorFrame = this.wb.activeEditorFrame;
  readonly activeBufferText = this.wb.activeBufferText;
  readonly activeEditorGitHunks = this.wb.activeEditorGitHunks;
  readonly activeEditorBlameAnnotations = this.wb.activeEditorBlameAnnotations;
  readonly activeFocusRegionIndex = this.wb.activeFocusRegionIndex;
  readonly editorFontSize = this.wb.editorFontSize;
  readonly lastRunMessage = this.wb.lastRunMessage;
  readonly folderModalOpen = this.wb.folderModalOpen;
  readonly folderModalAttach = this.wb.folderModalAttach;
  readonly externalFileConflict = this.wb.externalFileConflict;
  readonly servicesInitialTab = this.wb.servicesInitialTab;
  readonly statusCaretLabel = this.wb.statusCaretLabel;
  readonly statusLineEndingLabel = this.wb.statusLineEndingLabel;
  readonly statusEncodingLabel = this.wb.statusEncodingLabel;
  readonly statusIndentLabel = this.wb.statusIndentLabel;
  readonly breadcrumbSegments = this.wb.breadcrumbSegments;
  readonly effectiveCompareMode = this.wb.effectiveCompareMode;
  readonly compareLeftLabel = this.wb.compareLeftLabel;
  readonly compareLeftContent = this.wb.compareLeftContent;
  readonly compareRightContent = this.wb.compareRightContent;
  readonly compareBaseContent = this.wb.compareBaseContent;
  readonly compareMergeLeftContent = this.wb.compareMergeLeftContent;
  readonly compareMergeRightContent = this.wb.compareMergeRightContent;
  readonly compareMergeTargetPath = this.wb.compareMergeTargetPath;
  readonly copyPathDialogOpen = this.wb.copyPathDialogOpen;
  readonly createGistDialogOpen = this.wb.createGistDialogOpen;
  readonly historyLabelDialogOpen = this.wb.historyLabelDialogOpen;
  readonly quickNavOpen = this.wb.quickNavOpen;
  readonly quickNavMode = this.wb.quickNavMode;
  readonly settingsOpen = this.wb.settingsOpen;
  readonly hasDirtyBuffers = this.wb.hasDirtyBuffers;
  readonly submitCreateGist = (draft: CreateGistDraft): Promise<CreateGistResult> =>
    this.wb.submitCreateGist(draft);

  constructor() {
    effect(() => {
      this.wb.editorRef.set(this.editorView() ?? null);
    });
  }

  async ngOnInit(): Promise<void> {
    await this.wb.init();
  }

  selectFile(fileId: string): void {
    this.wb.selectFile(fileId);
  }

  runScript(scriptName: string): void {
    this.wb.runScript(scriptName);
  }

  onDockSashKeydown(event: KeyboardEvent, target: 'left' | 'right' | 'bottom'): void {
    this.wb.onDockSashKeydown(event, target);
  }

  openProjectFolder(attach: boolean): Promise<void> {
    return this.wb.openProjectFolder(attach);
  }

  onActiveEditorFrameChange(frame: ViewportFrame | null): void {
    this.wb.onActiveEditorFrameChange(frame);
  }

  activateBottomTool(toolId: string): void {
    this.wb.activateBottomTool(toolId);
  }

  hideBottomPanel(): void {
    this.wb.hideBottomPanel();
  }

  openNotificationsCenter(): void {
    this.wb.openNotificationsCenter();
  }

  selectRightTool(toolId: string): void {
    this.wb.selectRightTool(toolId);
  }

  onServiceNotificationAction(notification: NotificationRecord): void {
    this.wb.onServiceNotificationAction(notification);
  }

  onServicePortOpenRequested(port: ListeningPortItem): void {
    this.wb.onServicePortOpenRequested(port);
  }

  cycleWorkbenchFocus(event: Event): void {
    this.wb.cycleWorkbenchFocus(event);
  }

  onWorkbenchKeydown(event: KeyboardEvent): void {
    this.wb.onWorkbenchKeydown(event);
  }

  onWorkbenchWindowFocus(): void {
    this.wb.onWorkbenchWindowFocus();
  }

  onDocumentVisibilityChange(): void {
    this.wb.onDocumentVisibilityChange();
  }

  syncOpenFilesWithDisk(changedPaths?: readonly string[]): Promise<void> {
    return this.wb.syncOpenFilesWithDisk(changedPaths);
  }

  resolveExternalFileConflict(choice: 'reload' | 'keep' | 'overwrite'): Promise<void> {
    return this.wb.resolveExternalFileConflict(choice);
  }

  closeAllProjects(): Promise<void> {
    return this.wb.closeAllProjects();
  }

  onExplorerAction(event: ProjectExplorerActionEvent): void {
    this.wb.onExplorerAction(event);
  }

  onInlineAiAccepted(event: InlineAiAcceptEvent): void {
    this.wb.onInlineAiAccepted(event);
  }

  onWebStudioOpenHttpRequest(event: WebStudioHttpRequestEvent): void {
    this.wb.onWebStudioOpenHttpRequest(event);
  }

  onShellExplainError(event: TerminalExplainErrorEvent): void {
    this.wb.onShellExplainError(event);
  }

  onDebugTestNode(node: TestNode): void {
    this.wb.onDebugTestNode(node);
  }

  onProfilerAttachProcess(proc: AttachProcessItem): void {
    this.wb.onProfilerAttachProcess(proc);
  }

  onArchRunAffectedTests(event: ArchRunAffectedTestsEvent): void {
    this.wb.onArchRunAffectedTests(event);
  }

  onAnalysisSafeDelete(items: readonly DeadCodeRow[]): void {
    this.wb.onAnalysisSafeDelete(items);
  }

  onBreadcrumbSelect(seg: BreadcrumbSegment): void {
    this.wb.onBreadcrumbSelect(seg);
  }

  onGitResolveConflict(payload: GitConflictThreeWayPayload): void {
    this.wb.onGitResolveConflict(payload);
  }

  refreshActiveEditorVcsOverlays(bufferPath: string, includeBlame: boolean): Promise<void> {
    return this.wb.refreshActiveEditorVcsOverlays(bufferPath, includeBlame);
  }

  onEditorTabAction(event: EditorTabActionEvent): void {
    this.wb.onEditorTabAction(event);
  }

  openPanelInEditorTab(panel: EditorWorkspacePanelKind): void {
    this.wb.openPanelInEditorTab(panel);
  }

  closeEditorWorkspacePanel(): void {
    this.wb.closeEditorWorkspacePanel();
  }
}
