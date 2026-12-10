import { Component, computed, inject } from '@angular/core';
import { AiAssistantPanelComponent } from '@dev-commander/ide-workbench/ai';
import { AiAgentPanelComponent } from '@dev-commander/ide-workbench/ai-agent';
import { CollabPanelComponent } from '@dev-commander/ide-workbench/collab';
import { DatabaseStudioComponent } from '@dev-commander/ide-workbench/database';
import { HttpClientPanelComponent } from '@dev-commander/ide-workbench/http-client';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-right-dock',
  imports: [
    AiAgentPanelComponent,
    AiAssistantPanelComponent,
    CollabPanelComponent,
    DatabaseStudioComponent,
    DcIconComponent,
    HttpClientPanelComponent,
  ],
  host: {
    class: 'island toolwindow-island right-panel',
    role: 'complementary',
    'aria-label': 'Right Tool Window',
  },
  template: `
    @if (primaryTool() === 'sql') {
      @defer (when primaryTool() === 'sql') {
        <dc-database-studio />
      } @placeholder {
        <p class="panel-hint">Loading Database Studio...</p>
      }
    } @else if (primaryTool() === 'http') {
      @defer (when primaryTool() === 'http') {
        <dc-http-client-panel
          [workspaceRoot]="wb.activeProjectRoot()"
          (compareResponsesRequested)="wb.onHttpCompareResponses($event)"
        />
      } @placeholder {
        <p class="panel-hint">Loading HTTP / GraphQL Client...</p>
      }
    } @else if (primaryTool() === 'ai') {
      @defer (when primaryTool() === 'ai') {
        <dc-ai-assistant-panel
          [workspaceRoot]="wb.activeProjectRoot()"
          [activeFilePath]="wb.activeFileDisplayPath()"
          [activeSelection]="wb.activeEditorSelectionOrLine()"
          [activeDiagnostic]="wb.activeEditorFirstDiagnosticText()"
          [openTabPaths]="wb.openTabPaths()"
          (launchCliAgent)="wb.onAiLaunchCli($event)"
          (insertCodeAtCaret)="wb.onAiInsertCodeAtCaret($event)"
          (applyCodeViaDiff)="wb.onAiApplyDiff($event)"
          (openExternalUrl)="wb.openExternalUrl($event)"
        />
      } @placeholder {
        <p class="panel-hint">Loading AI Assistant...</p>
      }
    } @else if (primaryTool() === 'ai-agent') {
      @defer (when primaryTool() === 'ai-agent') {
        <dc-ai-agent-panel
          [initialTab]="wb.aiAgentInitialTab()"
          [workspaceName]="wb.activeProjectName()"
          [workspaceRoot]="wb.activeProjectRoot()"
          [activeFilePath]="wb.activeFileDisplayPath()"
          [activeSelection]="wb.activeEditorSelectionOrLine()"
          [openTabPaths]="wb.openTabPaths()"
          (openLocation)="wb.onAiAgentOpenLocation($event)"
          (openDiffReview)="wb.onAiAgentDiffReview($event)"
          (filesModified)="wb.onAiAgentFilesModified($event)"
          (openAiSetupRequested)="wb.ensureRightTool('ai')"
        />
      } @placeholder {
        <p class="panel-hint">Loading AI Agent Mode...</p>
      }
    } @else if (primaryTool() === 'collab') {
      @defer (when primaryTool() === 'collab') {
        <dc-collab-panel
          [workspaceRoot]="wb.activeProjectRoot()"
          [activeFilePath]="wb.activeFileDisplayPath()"
          [activeLine]="wb.activeEditorFrame()?.caret?.line ?? 1"
          [availableTerminals]="wb.availableCollabTerminals()"
          [availableAgentSessions]="wb.availableCollabAgentSessions()"
          (openLocation)="wb.onCollabOpenLocation($event)"
          (openSharedBuffer)="wb.onCollabOpenSharedBuffer($event)"
          (followParticipantChanged)="wb.onCollabFollowChanged($event)"
          (openSettingsRequested)="wb.openSettings('tools')"
          (refreshAgentSessionsRequested)="wb.onCollabRefreshAgentSessions()"
        />
      } @placeholder {
        <p class="panel-hint">Loading Live Share Collaboration...</p>
      }
    } @else {
      <div class="island-header">
        <span>{{ primaryTool().toUpperCase() }}</span>
        <button
          type="button"
          class="mini-btn"
          aria-label="Hide right tool window"
          title="Hide"
          (click)="wb.selectRightTool(primaryTool())"
        >
          <dc-icon name="close" [size]="13" />
        </button>
      </div>
      <p class="panel-hint">Docked tool window ({{ primaryTool() }}).</p>
    }
  `,
})
export class WorkbenchRightDockComponent {
  readonly wb = inject(IdeWorkbenchController);
  readonly primaryTool = computed(() => this.wb.layoutService.rightDock().primaryToolId);
}
