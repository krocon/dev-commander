import { NgTemplateOutlet } from '@angular/common';
import { Component, computed, inject } from '@angular/core';
import { CodeAnalysisPanelComponent } from '@dev-commander/ide-workbench/analysis';
import { ArchitecturePanelComponent } from '@dev-commander/ide-workbench/architecture';
import { DockerExplorerComponent } from '@dev-commander/ide-workbench/docker';
import { ExtensionsPanelComponent } from '@dev-commander/ide-workbench/extensions';
import { NpmScriptsPanelComponent } from '@dev-commander/ide-workbench/frameworks';
import { MarketplacePanelComponent } from '@dev-commander/ide-workbench/marketplace';
import { PowerToolsPanelComponent } from '@dev-commander/ide-workbench/productivity';
import { ProjectExplorerComponent } from '@dev-commander/ide-workbench/project-explorer';
import { BookmarksPanelComponent } from '@dev-commander/ide-workbench/search';
import { SecurityDiagnosticsPanelComponent } from '@dev-commander/ide-workbench/security';
import { StructurePanelComponent } from '@dev-commander/ide-workbench/structure';
import { TestExplorerComponent } from '@dev-commander/ide-workbench/testing';
import { SplitPaneComponent } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-left-dock',
  imports: [
    ArchitecturePanelComponent,
    BookmarksPanelComponent,
    CodeAnalysisPanelComponent,
    DockerExplorerComponent,
    ExtensionsPanelComponent,
    MarketplacePanelComponent,
    NgTemplateOutlet,
    NpmScriptsPanelComponent,
    PowerToolsPanelComponent,
    ProjectExplorerComponent,
    SecurityDiagnosticsPanelComponent,
    SplitPaneComponent,
    StructurePanelComponent,
    TestExplorerComponent,
  ],
  host: {
    class: 'island toolwindow-island left-panel',
    role: 'complementary',
    'aria-label': 'Explorer Sidebar',
  },
  template: `
    <ng-template #primaryToolView>
      @switch (primaryTool()) {
        @case ('project') {
          <dc-project-explorer
            (fileOpened)="wb.onExplorerFileOpened($event)"
            (openFolderRequested)="wb.openProjectFolder(false)"
            (actionRequested)="wb.onExplorerAction($event)"
          />
        }
        @case ('structure') {
          @defer (when primaryTool() === 'structure') {
            <dc-structure-panel
              [symbols]="wb.activeOutlineSymbols()"
              [activeLine]="wb.activeEditorFrame()?.caret?.line ?? 1"
              [fileName]="wb.activeFileDisplayName()"
              (symbolSelected)="wb.onSymbolSelected($event)"
            />
          } @placeholder {
            <p class="panel-hint">Loading Structure Outline...</p>
          }
        }
        @case ('npm') {
          @defer (when primaryTool() === 'npm') {
            <dc-npm-scripts-panel
              [workspaceRoot]="wb.activeProjectRoot()"
              (scriptRunRequested)="wb.onPackageScriptRun($event)"
              (manifestOpenRequested)="wb.onNpmManifestOpen($event)"
              (installRequested)="wb.onPackageInstallRequested($event)"
              (runConfigRequested)="wb.onRunConfigRequested($event)"
              (generatorRequested)="wb.generatorOpen.set(true)"
            />
          } @placeholder {
            <p class="panel-hint">Loading npm / pnpm Scripts...</p>
          }
        }
        @case ('docker') {
          @defer (when primaryTool() === 'docker') {
            <dc-docker-explorer
              [autoInitialize]="true"
              [workspaceRoot]="wb.activeProjectRoot()"
              (execShellRequested)="wb.onDockerExecShell($event)"
              (composeFileOpened)="wb.onDockerComposeFileOpen($event)"
            />
          } @placeholder {
            <p class="panel-hint">Loading Docker Explorer...</p>
          }
        }
        @case ('bookmarks') {
          @defer (when primaryTool() === 'bookmarks') {
            <dc-bookmarks-panel
              [activeFilePath]="wb.activeFileDisplayPath()"
              [activeLine]="wb.activeEditorFrame()?.caret?.line ?? 1"
              (bookmarkSelected)="wb.onBookmarkSelected($event)"
            />
          } @placeholder {
            <p class="panel-hint">Loading Bookmarks...</p>
          }
        }
        @case ('tests') {
          @defer (when primaryTool() === 'tests') {
            <dc-test-explorer
              [workspaceRoot]="wb.activeProjectRoot()"
              (openLocation)="wb.onTestOpenLocation($event)"
              (openDiffRequested)="wb.onTestOpenDiff($event)"
              (debugNodeRequested)="wb.onDebugTestNode($event)"
            />
          } @placeholder {
            <p class="panel-hint">Loading Test Explorer...</p>
          }
        }
        @case ('power-tools') {
          @defer (when primaryTool() === 'power-tools') {
            <dc-power-tools-panel
              [initialTab]="wb.powerToolsInitialTab()"
              [activeFilePath]="wb.activeFileDisplayPath()"
              [activeFileContent]="wb.activeBufferText()"
              [workspaceRoot]="wb.activeProjectRoot()"
              (navigate)="wb.onPowerToolsNavigate($event)"
              (openTimelineDiff)="wb.onTimelineDiffRequested($event)"
              (openScratchInEditor)="wb.onScratchOpened($event)"
              (macroPlaybackRequested)="wb.onPowerToolsMacroPlayback($event)"
            />
          } @placeholder {
            <p class="panel-hint">Loading Power Tools...</p>
          }
        }
        @case ('extensions') {
          @defer (when primaryTool() === 'extensions') {
            <dc-extensions-panel
              [workspaceRoot]="wb.activeProjectRoot()"
              (extensionToggled)="wb.onExtensionToggled($event)"
              (migrationApplied)="wb.onExtensionMigrationApplied($event)"
            />
          } @placeholder {
            <p class="panel-hint">Loading Extensions Manager...</p>
          }
        }
        @case ('security') {
          @defer (when primaryTool() === 'security') {
            <dc-security-diagnostics-panel
              [initialTab]="wb.securityInitialTab()"
              [activeFilePath]="wb.activeFileDisplayPath()"
              [activeFileContent]="wb.activeBufferText()"
              (openLocation)="wb.onSecurityOpenLocation($event)"
              (compareRecoveryWithDisk)="wb.onSecurityCompareRecovery($event)"
              (runBuildTarget)="wb.onSecurityRunBuildTarget($event)"
              (exportDiagnostics)="wb.onDiagnosticsExported($event)"
            />
          } @placeholder {
            <p class="panel-hint">Loading Security &amp; Diagnostics...</p>
          }
        }
        @case ('analysis') {
          @defer (when primaryTool() === 'analysis') {
            <dc-code-analysis-panel
              [initialTab]="wb.analysisInitialTab()"
              (openLocation)="wb.onAnalysisOpenLocation($event)"
              (compareClonesRequested)="wb.onAnalysisCompareClones($event)"
              (safeDeleteRequested)="wb.onAnalysisSafeDelete($event)"
              (invalidateCachesRequested)="wb.onAnalysisInvalidateCaches()"
              (exportMetricsRequested)="wb.onAnalysisExportMetrics($event)"
            />
          } @placeholder {
            <p class="panel-hint">Loading Code Analysis &amp; Indexer...</p>
          }
        }
        @case ('arch') {
          @defer (when primaryTool() === 'arch') {
            <dc-architecture-panel
              (openLocation)="wb.onArchOpenLocation($event)"
              (runAffectedTests)="wb.onArchRunAffectedTests($event)"
              (openInEditorTab)="wb.openPanelInEditorTab('arch')"
            />
          } @placeholder {
            <p class="panel-hint">Loading Architecture Graph...</p>
          }
        }
        @case ('marketplace') {
          @defer (when primaryTool() === 'marketplace') {
            <dc-marketplace-panel
              (extensionInstalled)="wb.onMarketplaceInstalled($event)"
              (sampleCommandRegistered)="wb.onMarketplaceSampleCommand($event)"
            />
          } @placeholder {
            <p class="panel-hint">Loading Plugin Marketplace...</p>
          }
        }
      }
    </ng-template>

    @if (wb.layoutService.leftDock().secondaryToolId) {
      <dc-split-pane
        direction="vertical"
        [ratio]="wb.layoutService.leftDock().splitRatio"
        (ratioChange)="wb.layoutService.setSideSplitRatio('left', $event)"
      >
        <div dcSplitFirst class="dock-pane">
          <ng-container [ngTemplateOutlet]="primaryToolView" />
        </div>
        <div dcSplitSecond class="dock-pane">
          @if (wb.layoutService.leftDock().secondaryToolId === 'npm') {
            @defer (when secondaryIsNpm()) {
              <dc-npm-scripts-panel
                [workspaceRoot]="wb.activeProjectRoot()"
                (scriptRunRequested)="wb.onPackageScriptRun($event)"
                (manifestOpenRequested)="wb.onNpmManifestOpen($event)"
                (installRequested)="wb.onPackageInstallRequested($event)"
                (runConfigRequested)="wb.onRunConfigRequested($event)"
                (generatorRequested)="wb.generatorOpen.set(true)"
              />
            } @placeholder {
              <p class="panel-hint">Loading npm / pnpm Scripts...</p>
            }
          } @else {
            @defer (when secondaryIsStructure()) {
              <dc-structure-panel
                [symbols]="wb.activeOutlineSymbols()"
                [activeLine]="wb.activeEditorFrame()?.caret?.line ?? 1"
                [fileName]="wb.activeFileDisplayName()"
                (symbolSelected)="wb.onSymbolSelected($event)"
              />
            } @placeholder {
              <p class="panel-hint">Loading Structure Outline...</p>
            }
          }
        </div>
      </dc-split-pane>
    } @else {
      <ng-container [ngTemplateOutlet]="primaryToolView" />
    }
  `,
})
export class WorkbenchLeftDockComponent {
  readonly wb = inject(IdeWorkbenchController);
  readonly primaryTool = computed(() => this.wb.layoutService.leftDock().primaryToolId);
  readonly secondaryIsNpm = computed(
    () => this.wb.layoutService.leftDock().secondaryToolId === 'npm',
  );
  readonly secondaryIsStructure = computed(() => {
    const sec = this.wb.layoutService.leftDock().secondaryToolId;
    return sec !== null && sec !== 'npm';
  });
}
