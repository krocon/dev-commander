import { Component, computed, effect, inject, untracked, viewChild } from '@angular/core';
import { FileCompareComponent } from '@dev-commander/file-compare';
import { GitBrowserComponent } from '@dev-commander/git-browser';
import { AgentSessionsPanelComponent } from '@dev-commander/ide-workbench/ai-agent';
import { DebugPanelComponent } from '@dev-commander/ide-workbench/debug';
import { ProblemsPanelComponent } from '@dev-commander/ide-workbench/lsp';
import { TodoPanelComponent } from '@dev-commander/ide-workbench/productivity';
import { ProfilerPanelComponent } from '@dev-commander/ide-workbench/profiler';
import { RemoteK8sPanelComponent } from '@dev-commander/ide-workbench/remote';
import { FindInFilesComponent } from '@dev-commander/ide-workbench/search';
import { ServicesPanelComponent } from '@dev-commander/ide-workbench/services-panel';
import { WebStudioPanelComponent } from '@dev-commander/ide-workbench/web-studio';
import { ShellConsoleComponent } from '@dev-commander/shell-console';
import { DcIconComponent, TooltipDirective } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';
import { WorkbenchSyncConflictBarComponent } from './workbench-sync-conflict-bar.component';
import type { FileCompareHandle, GitBrowserHandle, ShellConsoleHandle } from './workbench.handles';

@Component({
  selector: 'dc-workbench-bottom-dock',
  imports: [
    AgentSessionsPanelComponent,
    DcIconComponent,
    DebugPanelComponent,
    FileCompareComponent,
    FindInFilesComponent,
    GitBrowserComponent,
    ProblemsPanelComponent,
    ProfilerPanelComponent,
    RemoteK8sPanelComponent,
    ServicesPanelComponent,
    ShellConsoleComponent,
    TodoPanelComponent,
    TooltipDirective,
    WebStudioPanelComponent,
    WorkbenchSyncConflictBarComponent,
  ],
  host: {
    class: 'island toolwindow-island bottom-island',
    role: 'region',
    'aria-label': 'Bottom Tool Window',
  },
  template: `
    <div class="bottom-header">
      <div class="bottom-tabs" role="tablist" [attr.aria-label]="wb.i18n.t('dock.bottomTabsAria')">
        @for (tool of wb.bottomPrimaryTools; track tool.id) {
          <button
            type="button"
            role="tab"
            class="bottom-tab"
            [class.active]="activeTool() === tool.id"
            [attr.aria-selected]="activeTool() === tool.id"
            (click)="wb.activateBottomTool(tool.id)"
          >
            <dc-icon [name]="tool.icon" [size]="13" />
            <span>
              {{ toolLabel(tool.id, tool.label)
              }}{{
                tool.id === 'problems' &&
                wb.lspService.errorCount() + wb.lspService.warningCount() > 0
                  ? ' (' + (wb.lspService.errorCount() + wb.lspService.warningCount()) + ')'
                  : tool.id === 'todo' && wb.productivityService.todos().length > 0
                    ? ' (' + wb.productivityService.todos().length + ')'
                    : tool.id === 'agent-sessions' && wb.agentSessionsService.runningCount() > 0
                      ? ' (' + wb.agentSessionsService.runningCount() + ')'
                      : ''
              }}
            </span>
          </button>
        }
        @if (wb.activeOverflowBottomTool(); as overflowActive) {
          <button
            type="button"
            role="tab"
            class="bottom-tab active"
            [attr.aria-selected]="true"
            (click)="wb.activateBottomTool(overflowActive.id)"
          >
            <dc-icon [name]="overflowActive.icon" [size]="13" />
            <span>{{ toolLabel(overflowActive.id, overflowActive.label) }}</span>
          </button>
        }
      </div>
      <button
        type="button"
        class="bottom-tab bottom-overflow-btn"
        [attr.aria-label]="wb.i18n.t('dock.moreToolsAria')"
        aria-haspopup="menu"
        [dcTooltip]="wb.i18n.t('dock.moreToolsTip')"
        (click)="wb.openBottomOverflowMenu($event)"
      >
        <dc-icon name="more-horizontal" [size]="14" />
      </button>
      <div class="bottom-header-actions">
        @if (wb.canOpenActiveBottomInEditorTab()) {
          <button
            type="button"
            class="bottom-hide-btn"
            [attr.aria-label]="wb.i18n.t('dock.openInEditorTabAria')"
            [dcTooltip]="wb.i18n.t('dock.openInEditorTabTip')"
            (click)="wb.openActiveBottomInEditorTab()"
          >
            <dc-icon name="external-link" [size]="14" />
          </button>
        }
        <button
          type="button"
          class="bottom-hide-btn"
          [attr.aria-label]="wb.i18n.t('dock.hidePanel')"
          [dcTooltip]="wb.i18n.t('dock.hidePanel')"
          (click)="wb.hideBottomPanel()"
        >
          <dc-icon name="chevron-down" [size]="16" />
        </button>
      </div>
    </div>

    <div class="bottom-content">
      @switch (activeTool()) {
        @case ('git') {
          @defer (when activeTool() === 'git') {
            <dc-git-browser
              #gitHost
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
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.git') }) }}
            </p>
          }
        }
        @case ('terminal') {
          @defer (when activeTool() === 'terminal') {
            <dc-shell-console
              #shellHost
              [autoStart]="true"
              [initialCwd]="wb.activeProjectRoot()"
              [consoleFontSize]="wb.editorFontSize()"
              [cursorStyle]="wb.settingsStore.committed().languagesAndTools.terminalCursorShape"
              [defaultProfileId]="wb.settingsStore.committed().languagesAndTools.defaultShell"
              [sharedMode]="wb.activeTerminalSharedMode()"
              [aiAvailable]="wb.aiAssistantService.hasConfiguredProvider()"
              [isDesktop]="wb.isDesktop"
              [aiCommandGenerator]="wb.terminalAiGenerator"
              [errorFixExplainer]="wb.terminalErrorFixExplainer"
              (fileLinkClicked)="wb.onTerminalFileLink($event)"
              (urlLinkClicked)="wb.openExternalUrl($event)"
              (explainErrorRequested)="wb.onShellExplainError($event)"
              (trustFolderRequested)="onTerminalTrustRequested($event)"
              (securityCenterRequested)="wb.openSecuritySection('trust-security')"
            />
          } @placeholder {
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.terminal') }) }}
            </p>
          }
        }
        @case ('find') {
          @defer (when activeTool() === 'find') {
            <dc-find-in-files
              [rootPath]="wb.activeProjectRoot()"
              [(replaceMode)]="wb.findInFilesReplaceMode"
              (hitOpened)="wb.onSearchHitOpened($event)"
              (openInToolWindow)="wb.onFindInFilesPinToggled($event)"
            />
          } @placeholder {
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.search') }) }}
            </p>
          }
        }
        @case ('compare') {
          @defer (when activeTool() === 'compare') {
            @if (wb.activeSyncConflict() !== null) {
              @defer (when wb.activeSyncConflict() !== null) {
                <dc-workbench-sync-conflict-bar />
              }
            }
            @if (wb.hasCustomCompare()) {
              <dc-file-compare
                #compareHost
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
                #compareHost
                [mode]="wb.effectiveCompareMode()"
                (modeChange)="wb.compareModeOverride.set($event)"
                [leftLabel]="wb.i18n.t('panel.diff.leftFile')"
                [rightLabel]="wb.i18n.t('panel.diff.rightFile')"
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
                #compareHost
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
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.diff') }) }}
            </p>
          }
        }
        @case ('problems') {
          @defer (when activeTool() === 'problems') {
            <dc-problems-panel
              (diagnosticSelected)="wb.onDiagnosticSelected($event)"
              (fixWithAgentRequested)="wb.onFixProblemWithAgent($event)"
            />
          } @placeholder {
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.problems') }) }}
            </p>
          }
        }
        @case ('todo') {
          @defer (when activeTool() === 'todo') {
            <dc-todo-panel
              [workspaceRoot]="wb.activeProjectRoot()"
              [projectName]="wb.activeProjectName()"
              [activeFilePath]="wb.activeFileDisplayPath()"
              [activeBufferText]="wb.activeBufferText()"
              [readFilePreview]="wb.todoPreviewReader"
              (openLocation)="wb.onPowerToolsNavigate($event)"
              (delegateToAgentRequested)="wb.onDelegateTodoToAgent($event)"
            />
          } @placeholder {
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.todo') }) }}
            </p>
          }
        }
        @case ('agent-sessions') {
          @defer (when activeTool() === 'agent-sessions') {
            <dc-agent-sessions-panel
              [workspaceRoot]="wb.activeProjectRoot()"
              (openSessionInAgentPanel)="wb.onOpenManagedSessionInAgentPanel($event)"
              (openDiffReview)="wb.onAiAgentDiffReview($event)"
              (conflictResolveRequested)="wb.onAgentSessionConflictResolve($event)"
              (gitStateChanged)="wb.onAgentSessionGitChanged()"
            />
          } @placeholder {
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.agent-sessions') }) }}
            </p>
          }
        }
        @case ('debug') {
          @defer (when activeTool() === 'debug') {
            <dc-debug-panel
              [workspaceRoot]="wb.activeProjectRoot()"
              [activeFilePath]="wb.activeFileDisplayPath()"
              (openLocation)="wb.onDebugOpenLocation($event)"
            />
          } @placeholder {
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.debug') }) }}
            </p>
          }
        }
        @case ('services') {
          @defer (when activeTool() === 'services') {
            <dc-services-panel
              [initialTab]="wb.servicesInitialTab()"
              (portOpenRequested)="wb.onServicePortOpenRequested($event)"
              (notificationAction)="wb.onServiceNotificationAction($event)"
            />
          } @placeholder {
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.services') }) }}
            </p>
          }
        }
        @case ('web-studio') {
          @defer (when activeTool() === 'web-studio') {
            <dc-web-studio-panel
              (openLocation)="wb.onWebStudioOpenLocation($event)"
              (openInHttpClient)="wb.onWebStudioOpenHttpRequest($event)"
              (generatedHttpRequest)="wb.onWebStudioOpenHttpRequest($event)"
            />
          } @placeholder {
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.web-studio') }) }}
            </p>
          }
        }
        @case ('profiler') {
          @defer (when activeTool() === 'profiler') {
            <dc-profiler-panel
              (openLocation)="wb.onProfilerOpenLocation($event)"
              (attachProcessRequested)="wb.onProfilerAttachProcess($event)"
            />
          } @placeholder {
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: wb.i18n.t('tool.profiler') }) }}
            </p>
          }
        }
        @case ('remote') {
          @defer (when activeTool() === 'remote') {
            <dc-remote-k8s-panel
              (openSshTerminal)="wb.onRemoteSshTerminal($event)"
              (openPodShell)="wb.onRemotePodShell($event)"
              (openYamlDiff)="wb.onRemoteYamlDiff($event)"
              (compareRemoteFile)="wb.onRemoteFileCompare($event)"
            />
          } @placeholder {
            <p class="panel-hint">
              {{ wb.i18n.t('dock.loadingPanel', { name: 'Remote SSH / Kubernetes' }) }}
            </p>
          }
        }
      }
    </div>
  `,
})
export class WorkbenchBottomDockComponent {
  readonly wb = inject(IdeWorkbenchController);
  readonly activeTool = computed(() => this.wb.layoutService.bottomDock().activeToolId);
  private readonly shellHost = viewChild<ShellConsoleHandle>('shellHost');
  private readonly gitHost = viewChild<GitBrowserHandle>('gitHost');
  private readonly compareHost = viewChild<FileCompareHandle>('compareHost');

  constructor() {
    effect(() => {
      this.wb.shellRef.set(this.shellHost() ?? null);
    });
    effect(() => {
      // Trust granted in the startup dialog or the Security Center unblocks a terminal
      // that was refused by Restricted Mode.
      if (this.wb.securityService.trustPersistedTick() === 0) {
        return;
      }
      untracked(() => void this.shellHost()?.retryBlockedStart());
    });
    effect(() => {
      const git = this.gitHost();
      if (git) {
        this.wb.gitBrowserRef.set(git);
      } else if (this.wb.activeEditorWorkspacePanel() !== 'git') {
        this.wb.gitBrowserRef.set(null);
      }
    });
    effect(() => {
      const compare = this.compareHost();
      if (compare) {
        this.wb.fileCompareRef.set(compare);
      } else if (this.wb.activeEditorWorkspacePanel() !== 'compare') {
        this.wb.fileCompareRef.set(null);
      }
    });
    effect(() => {
      if (this.activeTool() === 'remote') {
        untracked(() => void this.wb.tools.initializeRemoteSession());
      }
    });
  }

  toolLabel(id: string, fallback: string): string {
    const key = id === 'compare' ? 'tool.diff' : id === 'find' ? 'tool.search' : `tool.${id}`;
    return this.wb.i18n.hasKey(key) ? this.wb.i18n.t(key) : fallback;
  }

  async onTerminalTrustRequested(blockedCwd: string): Promise<void> {
    const folder = this.wb.activeProjectRoot().trim() || blockedCwd;
    const trusted = await this.wb.securityService.trustFolderConfirmed(folder);
    await this.shellHost()?.completeTrustRequest(trusted);
  }
}
