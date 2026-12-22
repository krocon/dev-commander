import { Component, inject } from '@angular/core';
import { McpStatusPopoverComponent } from '@dev-commander/ide-workbench/ai';
import { LspStatusPopoverComponent } from '@dev-commander/ide-workbench/lsp';
import { BreadcrumbsComponent, DcIconComponent, TooltipDirective } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';
import { WorkbenchInlineCompletionPopoverComponent } from './workbench-inline-completion-popover.component';

@Component({
  selector: 'dc-workbench-status-bar',
  imports: [
    BreadcrumbsComponent,
    DcIconComponent,
    LspStatusPopoverComponent,
    McpStatusPopoverComponent,
    TooltipDirective,
    WorkbenchInlineCompletionPopoverComponent,
  ],
  host: { style: 'display: contents' },
  template: `
    <footer
      class="status-bar"
      role="contentinfo"
      [attr.aria-label]="wb.i18n.t('statusbar.ariaLabel')"
    >
      <div class="status-left">
        <button
          type="button"
          class="status-pill"
          [class.status-pill-active]="wb.layoutService.bottomDock().open"
          [attr.aria-expanded]="wb.layoutService.bottomDock().open"
          [attr.aria-label]="wb.i18n.t('statusbar.toggleBottomAria')"
          [dcTooltip]="wb.i18n.t('statusbar.toggleBottomTip')"
          (click)="wb.toggleBottomPanel()"
        >
          <dc-icon
            [name]="wb.layoutService.bottomDock().open ? 'chevron-down' : 'chevron-up'"
            [size]="11"
          />
          <span>{{ wb.i18n.t('statusbar.panelLabel', { name: wb.activeBottomToolLabel() }) }}</span>
        </button>
        <button
          id="dc-remote-status-pill"
          type="button"
          class="status-pill status-priority-med"
          [class.status-pill-remote]="wb.remoteStatusBarLabel() !== 'Local'"
          [class.status-pill-warn]="wb.backendConnection.isDisconnected()"
          [attr.aria-label]="wb.i18n.t('statusbar.remoteAria')"
          [dcTooltip]="wb.i18n.t('statusbar.remoteTip')"
          (click)="wb.onRemoteStatusPillClick()"
        >
          <dc-icon name="cloud" [size]="11" />
          <span>{{ wb.remoteStatusBarLabel() }}</span>
        </button>
        <button
          type="button"
          class="status-pill"
          [class.status-pill-warn]="wb.securityService.restrictedMode()"
          [attr.aria-label]="wb.i18n.t('statusbar.trustAria')"
          [dcTooltip]="wb.i18n.t('statusbar.trustTip')"
          (click)="wb.openSecuritySection('trust-security')"
        >
          <dc-icon
            [name]="wb.securityService.restrictedMode() ? 'shield-alert' : 'shield'"
            [size]="11"
          />
          <span>{{
            wb.securityService.restrictedMode()
              ? wb.i18n.t('statusbar.trustRestricted')
              : wb.i18n.t('statusbar.trustTrusted')
          }}</span>
        </button>
        <button
          id="dc-locale-status-pill"
          type="button"
          class="status-pill"
          data-testid="dc-status-locale-pill"
          [attr.aria-label]="
            wb.i18n.t('statusbar.language', { locale: wb.i18n.activeLocale().toUpperCase() })
          "
          [dcTooltip]="
            wb.i18n.t('statusbar.language', { locale: wb.i18n.activeLocale().toUpperCase() })
          "
          (click)="wb.openSettings('appearance')"
        >
          <span>{{ wb.i18n.activeLocale().toUpperCase() }}</span>
        </button>
        @if (!wb.showWelcomeScreen()) {
          <dc-breadcrumbs
            [segments]="wb.breadcrumbSegments()"
            [loadEntries]="wb.loadBreadcrumbEntries"
            (segmentSelected)="wb.onBreadcrumbSelect($event)"
            (entryActivated)="wb.onBreadcrumbEntryActivated($event)"
          />
        }
      </div>
      <div class="status-right">
        @for (extStatus of wb.extensionHostService.statusBarItems(); track extStatus.id) {
          <button
            type="button"
            class="status-pill status-pill-active"
            [attr.data-ext-status-id]="extStatus.id"
            [attr.aria-label]="extStatus.text"
            [dcTooltip]="extStatus.tooltip ?? extStatus.text"
            (click)="wb.onExtensionStatusBarClick(extStatus)"
          >
            <dc-icon name="puzzle" [size]="11" />
            <span>{{ extStatus.text }}</span>
          </button>
        }
        @if (wb.securityService.hasLiveTelemetry()) {
          <button
            type="button"
            class="status-pill status-priority-low"
            [attr.aria-label]="wb.i18n.t('statusbar.resourceMonitorAria')"
            [dcTooltip]="wb.i18n.t('statusbar.resourceMonitorTip')"
            (click)="wb.openSecuritySection('processes-logs')"
          >
            <dc-icon name="cpu" [size]="11" />
            <span>
              {{
                wb.i18n.t('statusbar.cpuRam', {
                  cpu: wb.securityService.totalCpuPct(),
                  ram: wb.securityService.formattedTotalRam(),
                })
              }}
            </span>
          </button>
        }
        @if (wb.codeAnalysisService.hasLiveIndex()) {
          <button
            type="button"
            class="status-pill status-priority-low"
            [attr.aria-label]="wb.i18n.t('statusbar.indexerAria')"
            [dcTooltip]="wb.i18n.t('statusbar.indexerTip')"
            (click)="wb.openAnalysisSection('indexer')"
          >
            <dc-icon name="activity" [size]="11" />
            <span>
              {{
                wb.i18n.t('statusbar.indexedFiles', {
                  count: wb.codeAnalysisService.indexedFiles(),
                })
              }}
            </span>
          </button>
        }
        @if (wb.collabService.sessionActive()) {
          <button
            type="button"
            class="status-pill status-pill-collab"
            [attr.aria-label]="wb.i18n.t('statusbar.collabAria')"
            [dcTooltip]="wb.i18n.t('statusbar.collabTip')"
            (click)="wb.selectRightTool('collab')"
          >
            <dc-icon name="users" [size]="11" />
            <span>
              {{
                wb.i18n.t('statusbar.collabCount', {
                  count: wb.collabService.participants().length,
                })
              }}
            </span>
          </button>
        }
        <button
          id="dc-lsp-status-pill"
          type="button"
          class="status-pill"
          [class.status-pill-active]="
            wb.lspStatusPopoverOpen() || wb.lspService.statusBarSummary().tone === 'ready'
          "
          [class.status-pill-warn]="wb.lspService.statusBarSummary().tone === 'error'"
          [attr.aria-expanded]="wb.lspStatusPopoverOpen()"
          aria-haspopup="dialog"
          [attr.aria-label]="wb.i18n.t('statusbar.lspAria')"
          [dcTooltip]="wb.lspService.statusBarSummary().tooltip"
          (click)="wb.onLspStatusPillClick()"
        >
          <dc-icon
            [name]="wb.lspService.installingServerId() ? 'spinner' : 'terminal'"
            [size]="11"
            [spin]="wb.lspService.installingServerId() !== null"
          />
          <span>{{ wb.lspService.statusBarSummary().label }}</span>
        </button>
        @if (wb.lspStatusPopoverOpen()) {
          @defer (when wb.lspStatusPopoverOpen()) {
            <dc-lsp-status-popover
              [open]="wb.lspStatusPopoverOpen()"
              [restrictedMode]="wb.securityService.restrictedMode()"
              [activeFilePath]="wb.activeFileDisplayPath()"
              (closed)="wb.lspStatusPopoverOpen.set(false)"
              (showLogsRequested)="wb.onLspPopoverShowLogs($event)"
              (trustFolderRequested)="wb.onLspPopoverTrustFolder()"
              (openSettingsRequested)="wb.onLspPopoverOpenSettings($event)"
            />
          }
        }
        <button
          id="dc-mcp-status-pill"
          type="button"
          class="status-pill"
          [class.status-pill-active]="
            wb.mcpStatusPopoverOpen() || wb.aiAssistantService.ideMcpStatus().running
          "
          [attr.aria-expanded]="wb.mcpStatusPopoverOpen()"
          aria-haspopup="dialog"
          [attr.aria-label]="wb.i18n.t('statusbar.mcpAria')"
          [dcTooltip]="wb.mcpStatusBarTooltip()"
          (click)="wb.onMcpStatusPillClick()"
        >
          <dc-icon name="server" [size]="11" />
          <span>{{ wb.mcpStatusBarLabel() }}</span>
        </button>
        @if (wb.mcpStatusPopoverOpen()) {
          @defer (when wb.mcpStatusPopoverOpen()) {
            <dc-mcp-status-popover
              [open]="wb.mcpStatusPopoverOpen()"
              [restrictedMode]="wb.securityService.restrictedMode()"
              (closed)="wb.mcpStatusPopoverOpen.set(false)"
            />
          }
        }
        <button
          id="dc-inline-completion-pill"
          type="button"
          class="status-pill"
          [class.status-pill-active]="
            wb.inlineCompletionPopoverOpen() ||
            wb.inlineCompletionStatusBarState() === 'local' ||
            wb.inlineCompletionStatusBarState() === 'cloud'
          "
          [class.status-pill-warn]="wb.inlineCompletionStatusBarState() === 'noModel'"
          [attr.data-state]="wb.inlineCompletionStatusBarState()"
          [attr.aria-expanded]="wb.inlineCompletionPopoverOpen()"
          aria-haspopup="dialog"
          [attr.aria-label]="wb.i18n.t('statusbar.inlineCompletionAria')"
          [dcTooltip]="wb.inlineCompletionStatusBarTooltip()"
          (click)="wb.onInlineCompletionPillClick()"
        >
          <dc-icon name="sparkles" [size]="11" />
          <span>{{ wb.inlineCompletionStatusBarLabel() }}</span>
        </button>
        @if (wb.inlineCompletionPopoverOpen()) {
          @defer (when wb.inlineCompletionPopoverOpen()) {
            <dc-workbench-inline-completion-popover />
          }
        }
        @if (!wb.showWelcomeScreen()) {
          @if (wb.activeBufferIsImage()) {
            @if (wb.statusImageDimensionsLabel(); as dims) {
              <span class="status-meta">{{ dims }}</span>
            }
            @if (wb.statusImageSizeLabel(); as size) {
              <span class="status-meta status-priority-med">{{ size }}</span>
            }
            @if (wb.statusImageZoomLabel(); as zoom) {
              <span class="status-meta status-priority-med">{{ zoom }}</span>
            }
            <span class="status-meta">{{ wb.activeFileDisplayLanguage() }}</span>
          } @else {
            @if (wb.settingsStore.committed().editorGeneral.vimModeEnabled) {
              <button
                id="dc-vim-status-pill"
                type="button"
                class="status-pill status-pill-active"
                data-testid="ide-vim-status-pill"
                [attr.data-vim-mode]="wb.activeVimStatus()?.mode ?? 'normal'"
                [attr.aria-label]="wb.i18n.t('statusbar.vimAria')"
                [dcTooltip]="wb.i18n.t('statusbar.vimTip')"
                (click)="wb.openSettings('editor-general')"
              >
                <span>{{ wb.statusVimLabel() }}</span>
              </button>
            }
            @if (wb.editorTabFocusMode()) {
              <button
                id="dc-tab-focus-pill"
                type="button"
                class="status-pill status-pill-active"
                data-testid="ide-tab-focus-pill"
                [attr.aria-label]="wb.i18n.t('statusbar.tabFocusAria')"
                [dcTooltip]="wb.i18n.t('statusbar.tabFocusTip')"
                (click)="wb.toggleTabFocusMode()"
              >
                <span>{{ wb.i18n.t('statusbar.tabFocusLabel') }}</span>
              </button>
            }
            <button
              id="dc-sr-mode-pill"
              type="button"
              class="status-pill status-priority-med"
              [class.status-pill-active]="wb.isScreenReaderModeActive()"
              [attr.aria-pressed]="wb.isScreenReaderModeActive()"
              data-testid="ide-sr-mode-pill"
              [attr.aria-label]="wb.i18n.t('statusbar.srModeAria')"
              [dcTooltip]="wb.i18n.t('statusbar.srModeTip')"
              (click)="wb.toggleScreenReaderMode()"
            >
              <span>{{
                wb.isScreenReaderModeActive()
                  ? wb.i18n.t('statusbar.srModeOn')
                  : wb.i18n.t('statusbar.srModeOff')
              }}</span>
            </button>
            <span class="status-meta">{{ wb.statusCaretLabel() }}</span>
            <button
              type="button"
              class="status-pill"
              [attr.aria-label]="wb.i18n.t('statusbar.lineEndingAria')"
              [dcTooltip]="wb.i18n.t('statusbar.lineEndingTip')"
              (click)="wb.cycleEditorLineEnding()"
            >
              {{ wb.statusLineEndingLabel() }}
            </button>
            <button
              type="button"
              class="status-pill status-priority-med"
              [attr.aria-label]="wb.i18n.t('statusbar.encodingAria')"
              [dcTooltip]="wb.i18n.t('statusbar.encodingTip')"
              (click)="wb.toggleEditorEncoding()"
            >
              {{ wb.statusEncodingLabel() }}
            </button>
            <button
              type="button"
              class="status-pill status-priority-med"
              [attr.aria-label]="wb.i18n.t('statusbar.indentAria')"
              [dcTooltip]="wb.i18n.t('statusbar.indentTip')"
              (click)="wb.toggleEditorIndentStyle()"
            >
              {{ wb.statusIndentLabel() }}
            </button>
            <button
              type="button"
              class="status-pill"
              [attr.aria-label]="wb.i18n.t('statusbar.fileTypeAria')"
              [dcTooltip]="wb.i18n.t('statusbar.fileTypeTip')"
              (click)="wb.openEditorFileTypePicker()"
            >
              {{ wb.activeFileDisplayLanguage() }}
            </button>
          }
        }
      </div>
    </footer>
  `,
})
export class WorkbenchStatusBarComponent {
  readonly wb = inject(IdeWorkbenchController);
}
