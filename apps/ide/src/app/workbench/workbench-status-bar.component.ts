import { Component, inject } from '@angular/core';
import { McpStatusPopoverComponent } from '@dev-commander/ide-workbench/ai';
import { LspStatusPopoverComponent } from '@dev-commander/ide-workbench/lsp';
import { BreadcrumbsComponent, DcIconComponent, TooltipDirective } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-status-bar',
  imports: [
    BreadcrumbsComponent,
    DcIconComponent,
    LspStatusPopoverComponent,
    McpStatusPopoverComponent,
    TooltipDirective,
  ],
  host: { style: 'display: contents' },
  template: `
    <footer class="status-bar" role="contentinfo">
      <div class="status-left">
        <button
          type="button"
          class="status-pill"
          [class.status-pill-active]="wb.layoutService.bottomDock().open"
          [attr.aria-expanded]="wb.layoutService.bottomDock().open"
          aria-label="Toggle bottom tool window panel"
          dcTooltip="Show or Hide Bottom Panel (Shift+Esc)"
          (click)="wb.toggleBottomPanel()"
        >
          <dc-icon
            [name]="wb.layoutService.bottomDock().open ? 'chevron-down' : 'chevron-up'"
            [size]="11"
          />
          <span>Panel: {{ wb.activeBottomToolLabel() }}</span>
        </button>
        <button
          type="button"
          class="status-pill status-priority-med"
          [class.status-pill-remote]="wb.remoteService.activeTransportLabel() !== 'Local'"
          aria-label="Remote workspace transport"
          dcTooltip="Active Remote Transport (SSH / Dev Container / Local)"
          (click)="wb.selectBottomTool('remote')"
        >
          <dc-icon name="cloud" [size]="11" />
          <span>{{ wb.remoteService.activeTransportLabel() }}</span>
        </button>
        <button
          type="button"
          class="status-pill"
          [class.status-pill-warn]="wb.securityService.restrictedMode()"
          aria-label="Workspace Trust status"
          dcTooltip="Workspace Trust & Security Center"
          (click)="wb.openSecuritySection('trust-security')"
        >
          <dc-icon
            [name]="wb.securityService.restrictedMode() ? 'shield-alert' : 'shield'"
            [size]="11"
          />
          <span>{{ wb.securityService.restrictedMode() ? 'Restricted Mode' : 'Trusted' }}</span>
        </button>
        @if (!wb.showWelcomeScreen()) {
          <dc-breadcrumbs
            [segments]="wb.breadcrumbSegments()"
            (segmentSelected)="wb.onBreadcrumbSelect($event)"
          />
        }
      </div>
      <div class="status-right">
        @if (wb.securityService.hasLiveTelemetry()) {
          <button
            type="button"
            class="status-pill status-priority-low"
            aria-label="IDE resource monitor"
            dcTooltip="Open Process Monitor & Diagnostics"
            (click)="wb.openSecuritySection('processes-logs')"
          >
            <dc-icon name="cpu" [size]="11" />
            <span>
              CPU {{ wb.securityService.totalCpuPct() }}% | RAM
              {{ wb.securityService.formattedTotalRam() }}
            </span>
          </button>
        }
        @if (wb.codeAnalysisService.hasLiveIndex()) {
          <button
            type="button"
            class="status-pill status-priority-low"
            aria-label="Workspace indexer status"
            dcTooltip="Open Background Indexer & Code Analysis"
            (click)="wb.openAnalysisSection('indexer')"
          >
            <dc-icon name="activity" [size]="11" />
            <span>Indexed {{ wb.codeAnalysisService.indexedFiles() }} files</span>
          </button>
        }
        @if (wb.collabService.sessionActive()) {
          <button
            type="button"
            class="status-pill status-pill-collab"
            aria-label="Live Share active session"
            dcTooltip="Open Live Share Collaboration"
            (click)="wb.selectRightTool('collab')"
          >
            <dc-icon name="users" [size]="11" />
            <span>Live: {{ wb.collabService.participants().length }}</span>
          </button>
        }
        <button
          type="button"
          class="status-pill"
          [class.status-pill-active]="
            wb.lspStatusPopoverOpen() || wb.lspService.statusBarSummary().tone === 'ready'
          "
          [class.status-pill-warn]="wb.lspService.statusBarSummary().tone === 'error'"
          [attr.aria-expanded]="wb.lspStatusPopoverOpen()"
          aria-haspopup="dialog"
          aria-label="Language server status"
          [dcTooltip]="wb.lspService.statusBarSummary().tooltip"
          (click)="wb.onLspStatusPillClick()"
        >
          <dc-icon name="terminal" [size]="11" />
          <span>{{ wb.lspService.statusBarSummary().label }}</span>
        </button>
        <dc-lsp-status-popover
          [open]="wb.lspStatusPopoverOpen()"
          [restrictedMode]="wb.securityService.restrictedMode()"
          (closed)="wb.lspStatusPopoverOpen.set(false)"
          (showLogsRequested)="wb.onLspPopoverShowLogs($event)"
          (trustFolderRequested)="wb.onLspPopoverTrustFolder()"
          (openSettingsRequested)="wb.onLspPopoverOpenSettings($event)"
        />
        <button
          id="dc-mcp-status-pill"
          type="button"
          class="status-pill"
          [class.status-pill-active]="
            wb.mcpStatusPopoverOpen() || wb.aiAssistantService.ideMcpStatus().running
          "
          [attr.aria-expanded]="wb.mcpStatusPopoverOpen()"
          aria-haspopup="dialog"
          aria-label="IDE MCP Server status"
          [dcTooltip]="wb.mcpStatusBarTooltip()"
          (click)="wb.onMcpStatusPillClick()"
        >
          <dc-icon name="server" [size]="11" />
          <span>{{ wb.mcpStatusBarLabel() }}</span>
        </button>
        <dc-mcp-status-popover
          [open]="wb.mcpStatusPopoverOpen()"
          [restrictedMode]="wb.securityService.restrictedMode()"
          (closed)="wb.mcpStatusPopoverOpen.set(false)"
        />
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
            <span class="status-meta">{{ wb.statusCaretLabel() }}</span>
            <button
              type="button"
              class="status-pill"
              aria-label="Toggle line ending"
              dcTooltip="Click to cycle LF / CRLF / CR"
              (click)="wb.cycleEditorLineEnding()"
            >
              {{ wb.statusLineEndingLabel() }}
            </button>
            <button
              type="button"
              class="status-pill status-priority-med"
              aria-label="Change file encoding"
              dcTooltip="Reopen or Save with Encoding"
              (click)="wb.toggleEditorEncoding()"
            >
              {{ wb.statusEncodingLabel() }}
            </button>
            <button
              type="button"
              class="status-pill status-priority-med"
              aria-label="Toggle indentation style"
              dcTooltip="Click to toggle spaces and tabs"
              (click)="wb.toggleEditorIndentStyle()"
            >
              {{ wb.statusIndentLabel() }}
            </button>
            <button
              type="button"
              class="status-pill"
              aria-label="Override file type"
              dcTooltip="Click to override file type"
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
