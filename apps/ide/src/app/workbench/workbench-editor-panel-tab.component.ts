import { Component, DestroyRef, computed, effect, inject, viewChild } from '@angular/core';
import { FileCompareComponent } from '@dev-commander/file-compare';
import { GitBrowserComponent } from '@dev-commander/git-browser';
import { AgentSessionsPanelComponent } from '@dev-commander/ide-workbench/ai-agent';
import { ArchitecturePanelComponent } from '@dev-commander/ide-workbench/architecture';
import { ProfilerPanelComponent } from '@dev-commander/ide-workbench/profiler';
import { RemoteK8sPanelComponent } from '@dev-commander/ide-workbench/remote';
import { WebStudioPanelComponent } from '@dev-commander/ide-workbench/web-studio';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';
import { WorkbenchSyncConflictBarComponent } from './workbench-sync-conflict-bar.component';
import type { FileCompareHandle, GitBrowserHandle } from './workbench.handles';

@Component({
  selector: 'dc-workbench-editor-panel-tab',
  imports: [
    AgentSessionsPanelComponent,
    ArchitecturePanelComponent,
    DcIconComponent,
    FileCompareComponent,
    GitBrowserComponent,
    ProfilerPanelComponent,
    RemoteK8sPanelComponent,
    WebStudioPanelComponent,
    WorkbenchSyncConflictBarComponent,
  ],
  host: { style: 'display: contents' },
  template: `
    @if (expandedPanel(); as panel) {
      <header class="editor-panel-tab-header">
        <div class="editor-panel-tab-title">
          <dc-icon
            [name]="wb.activeEditorWorkspacePanelMeta()?.icon ?? 'layers'"
            [size]="14"
            tone="accent"
          />
          <span>{{ wb.activeEditorWorkspacePanelMeta()?.title }}</span>
        </div>
        <div class="editor-panel-tab-actions">
          <button type="button" class="mini-btn" (click)="wb.dockEditorWorkspacePanelBack()">
            Dock Back
          </button>
          <button
            type="button"
            class="mini-btn"
            aria-label="Return to Editor"
            (click)="wb.closeEditorWorkspacePanel()"
          >
            <dc-icon name="close" [size]="12" />
            <span>Return to Editor</span>
          </button>
        </div>
      </header>
      <div class="editor-panel-tab-body">
        @switch (panel) {
          @case ('git') {
            @defer (when expandedPanel() === 'git') {
              <dc-git-browser
                #gitTabHost
                [repoPath]="wb.activeProjectRoot()"
                [signCommits]="wb.settingsStore.committed().versionControl.signCommits"
                [saveBeforeGit]="wb.saveEditorFilesForGit"
                [workingCopy]="wb.gitWorkingCopy"
                [aiAvailable]="wb.aiAssistantService.hasConfiguredProvider()"
                [aiProviderId]="wb.aiAssistantService.resolvedActiveProviderId()"
                [aiModel]="wb.aiAssistantService.resolvedActiveModel()"
                (branchChanged)="wb.gitBranchLabel.set($event)"
                (statusChanged)="wb.onGitBrowserStatusChanged($event)"
                (openFileRequested)="
                  wb.onTerminalFileLink({ target: $event, cwd: wb.activeProjectRoot() })
                "
                (resolveConflictRequested)="wb.onGitResolveConflict($event)"
                (saveFileRequested)="wb.onFileCompareSave($event)"
                (fixPrCommentWithAgentRequested)="wb.onFixPrCommentWithAgent($event)"
                (fixReviewFindingWithAgentRequested)="wb.onFixReviewFindingWithAgent($event)"
              />
            } @placeholder {
              <p class="panel-hint">Loading Git Browser...</p>
            }
          }
          @case ('compare') {
            @defer (when expandedPanel() === 'compare') {
              @if (wb.activeSyncConflict() !== null) {
                @defer (when wb.activeSyncConflict() !== null) {
                  <dc-workbench-sync-conflict-bar />
                }
              }
              @if (wb.hasCustomCompare()) {
                <dc-file-compare
                  #compareTabHost
                  [mode]="wb.effectiveCompareMode()"
                  (modeChange)="wb.compareModeOverride.set($event)"
                  [leftLabel]="wb.compareLeftLabel()"
                  [rightLabel]="wb.compareRightLabel()"
                  [leftPath]="wb.compareLeftPath()"
                  [rightPath]="wb.compareRightPath()"
                  [mergeTargetPath]="wb.compareMergeTargetPath()"
                  [leftContent]="wb.compareLeftContent()"
                  [rightContent]="wb.compareRightContent()"
                  [baseContent]="wb.compareBaseContent()"
                  [mergeLeftContent]="wb.compareMergeLeftContent()"
                  [mergeRightContent]="wb.compareMergeRightContent()"
                  [leftDir]="wb.activeProjectRoot()"
                  [rightDir]="wb.activeProjectRoot()"
                  [aiAvailable]="wb.aiAssistantService.hasConfiguredProvider()"
                  [mergeAiSuggester]="wb.mergeAiSuggester"
                  (leftContentChange)="wb.compareLeftContent.set($event)"
                  (rightContentChange)="wb.compareRightContent.set($event)"
                  (mergeOutputChange)="wb.compareMergedContent.set($event)"
                  (mergedOutput)="wb.onFileCompareMergedOutput($event)"
                  (fileOpened)="wb.onFileComparePairOpened($event)"
                  (saveFileRequested)="wb.onFileCompareSave($event)"
                />
              } @else if (wb.isDesktop) {
                <dc-file-compare
                  #compareTabHost
                  [mode]="wb.effectiveCompareMode()"
                  (modeChange)="wb.compareModeOverride.set($event)"
                  [leftLabel]="'Left File'"
                  [rightLabel]="'Right File'"
                  [leftContent]="''"
                  [rightContent]="''"
                  [leftDir]="wb.activeProjectRoot()"
                  [rightDir]="wb.activeProjectRoot()"
                  [aiAvailable]="wb.aiAssistantService.hasConfiguredProvider()"
                  [mergeAiSuggester]="wb.mergeAiSuggester"
                  (mergedOutput)="wb.onFileCompareMergedOutput($event)"
                  (fileOpened)="wb.onFileComparePairOpened($event)"
                  (saveFileRequested)="wb.onFileCompareSave($event)"
                />
              } @else {
                <dc-file-compare
                  #compareTabHost
                  [mode]="wb.effectiveCompareMode()"
                  (modeChange)="wb.compareModeOverride.set($event)"
                  [leftDir]="wb.activeProjectRoot()"
                  [rightDir]="wb.activeProjectRoot()"
                  [aiAvailable]="wb.aiAssistantService.hasConfiguredProvider()"
                  [mergeAiSuggester]="wb.mergeAiSuggester"
                  (mergedOutput)="wb.onFileCompareMergedOutput($event)"
                  (fileOpened)="wb.onFileComparePairOpened($event)"
                  (saveFileRequested)="wb.onFileCompareSave($event)"
                />
              }
            } @placeholder {
              <p class="panel-hint">Loading File Compare...</p>
            }
          }
          @case ('web-studio') {
            @defer (when expandedPanel() === 'web-studio') {
              <dc-web-studio-panel
                (openLocation)="wb.onWebStudioOpenLocation($event)"
                (openInHttpClient)="wb.onWebStudioOpenHttpRequest($event)"
                (generatedHttpRequest)="wb.onWebStudioOpenHttpRequest($event)"
              />
            } @placeholder {
              <p class="panel-hint">Loading Frontend Web Studio...</p>
            }
          }
          @case ('profiler') {
            @defer (when expandedPanel() === 'profiler') {
              <dc-profiler-panel
                (openLocation)="wb.onProfilerOpenLocation($event)"
                (attachProcessRequested)="wb.onProfilerAttachProcess($event)"
              />
            } @placeholder {
              <p class="panel-hint">Loading Performance Profiler...</p>
            }
          }
          @case ('remote') {
            @defer (when expandedPanel() === 'remote') {
              <dc-remote-k8s-panel
                (openSshTerminal)="wb.onRemoteSshTerminal($event)"
                (openPodShell)="wb.onRemotePodShell($event)"
                (openYamlDiff)="wb.onRemoteYamlDiff($event)"
                (compareRemoteFile)="wb.onRemoteFileCompare($event)"
              />
            } @placeholder {
              <p class="panel-hint">Loading Remote SSH &amp; Kubernetes...</p>
            }
          }
          @case ('arch') {
            @defer (when expandedPanel() === 'arch') {
              <dc-architecture-panel
                [inEditorTab]="true"
                (openLocation)="wb.onArchOpenLocation($event)"
                (runAffectedTests)="wb.onArchRunAffectedTests($event)"
              />
            } @placeholder {
              <p class="panel-hint">Loading Architecture Graph...</p>
            }
          }
          @case ('agent-sessions') {
            @defer (when expandedPanel() === 'agent-sessions') {
              <dc-agent-sessions-panel
                [workspaceRoot]="wb.activeProjectRoot()"
                (openSessionInAgentPanel)="wb.onOpenManagedSessionInAgentPanel($event)"
                (openDiffReview)="wb.onAiAgentDiffReview($event)"
                (conflictResolveRequested)="wb.onAgentSessionConflictResolve($event)"
                (gitStateChanged)="wb.onAgentSessionGitChanged()"
              />
            } @placeholder {
              <p class="panel-hint">Loading Agent Sessions Center...</p>
            }
          }
        }
      </div>
    }
  `,
})
export class WorkbenchEditorPanelTabComponent {
  readonly wb = inject(IdeWorkbenchController);
  readonly expandedPanel = computed(() => this.wb.activeEditorWorkspacePanel());
  private readonly gitTabHost = viewChild<GitBrowserHandle>('gitTabHost');
  private readonly compareTabHost = viewChild<FileCompareHandle>('compareTabHost');

  constructor() {
    const destroyRef = inject(DestroyRef);
    let ownsGitRef: GitBrowserHandle | undefined;
    let ownsCompareRef: FileCompareHandle | undefined;
    effect(() => {
      const git = this.gitTabHost();
      if (git) {
        ownsGitRef = git;
        this.wb.gitBrowserRef.set(git);
      } else if (ownsGitRef && this.wb.gitBrowserRef() === ownsGitRef) {
        this.wb.gitBrowserRef.set(null);
        ownsGitRef = undefined;
      }
    });
    effect(() => {
      const compare = this.compareTabHost();
      if (compare) {
        ownsCompareRef = compare;
        this.wb.fileCompareRef.set(compare);
      } else if (ownsCompareRef && this.wb.fileCompareRef() === ownsCompareRef) {
        this.wb.fileCompareRef.set(null);
        ownsCompareRef = undefined;
      }
    });
    destroyRef.onDestroy(() => {
      if (ownsGitRef && this.wb.gitBrowserRef() === ownsGitRef) {
        this.wb.gitBrowserRef.set(null);
      }
      if (ownsCompareRef && this.wb.fileCompareRef() === ownsCompareRef) {
        this.wb.fileCompareRef.set(null);
      }
    });
  }
}
