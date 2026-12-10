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
          id="dc-remote-status-pill"
          type="button"
          class="status-pill status-priority-med"
          [class.status-pill-remote]="wb.remoteStatusBarLabel() !== 'Local'"
          [class.status-pill-warn]="wb.backendConnection.isDisconnected()"
          aria-label="Remote workspace transport"
          dcTooltip="Active Remote Workspace (SSH / Dev Container / WSL / Local) — click to open folder on host"
          (click)="wb.onRemoteStatusPillClick()"
        >
          <dc-icon name="cloud" [size]="11" />
          <span>{{ wb.remoteStatusBarLabel() }}</span>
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
          id="dc-lsp-status-pill"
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
          aria-label="IDE MCP Server status"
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
          aria-label="Inline Completion Status"
          [dcTooltip]="wb.inlineCompletionStatusBarTooltip()"
          (click)="wb.onInlineCompletionPillClick()"
        >
          <dc-icon name="sparkles" [size]="11" />
          <span>{{ wb.inlineCompletionStatusBarLabel() }}</span>
        </button>
        @if (wb.inlineCompletionPopoverOpen()) {
          <div
            class="ic-pop-backdrop"
            aria-hidden="true"
            (click)="wb.inlineCompletionPopoverOpen.set(false)"
          ></div>
          <section
            id="dc-inline-completion-popover"
            class="ic-pop-panel"
            role="dialog"
            aria-label="Inline Completion Status and Controls"
            aria-modal="false"
          >
            <header class="ic-pop-header">
              <div class="ic-pop-title">
                <dc-icon name="sparkles" [size]="13" />
                <strong>Inline Completion</strong>
                <span class="ic-pop-badge" [attr.data-state]="wb.inlineCompletionStatusBarState()">
                  {{ wb.inlineCompletionStatusBarLabel() }}
                </span>
              </div>
              <button
                type="button"
                class="ic-pop-close"
                aria-label="Close Inline Completion Popover"
                (click)="wb.inlineCompletionPopoverOpen.set(false)"
              >
                <dc-icon name="close" [size]="12" />
              </button>
            </header>
            <div class="ic-pop-body">
              <p class="ic-pop-detail">
                {{ wb.inlineCompletionStatusBarTooltip() }}
              </p>
              <div class="ic-pop-modes" role="group" aria-label="Inline Completion Mode">
                <button
                  type="button"
                  class="ic-pop-btn"
                  data-testid="inline-mode-local-btn"
                  [class.primary]="wb.inlineCompletionStatusBarState() === 'local'"
                  (click)="wb.setInlineCompletionModeFromStatusBar('local')"
                >
                  Local (Ollama)
                </button>
                <button
                  type="button"
                  class="ic-pop-btn"
                  data-testid="inline-mode-cloud-btn"
                  [class.primary]="wb.inlineCompletionStatusBarState() === 'cloud'"
                  [disabled]="
                    !wb.settingsStore.committed().codeCompletion.cloudCompletionConsent &&
                    !wb.showCloudCompletionOnboarding()
                  "
                  (click)="wb.setInlineCompletionModeFromStatusBar('cloud')"
                >
                  Cloud
                </button>
                <button
                  type="button"
                  class="ic-pop-btn"
                  data-testid="inline-mode-off-btn"
                  [class.primary]="wb.inlineCompletionStatusBarState() === 'off'"
                  (click)="wb.setInlineCompletionModeFromStatusBar('off')"
                >
                  Off
                </button>
              </div>
              @if (wb.aiAssistantService.inlineCompletionStatus(); as st) {
                <div class="ic-pop-meta">
                  <span>
                    Target: &lt;
                    {{
                      st.state === 'cloud' ? st.telemetry.targetCloudMs : st.telemetry.targetLocalMs
                    }}
                    ms
                    @if (st.telemetry.sampleCount > 0) {
                      | Last: {{ st.telemetry.lastLatencyMs ?? 0 }} ms | p50:
                      {{ st.telemetry.p50LatencyMs ?? 0 }} ms | p95:
                      {{ st.telemetry.p95LatencyMs ?? 0 }} ms (n={{ st.telemetry.sampleCount }})
                    }
                  </span>
                </div>
              }
              @if (
                wb.showCloudCompletionOnboarding() ||
                (wb.aiAssistantService.inlineCompletionStatus()?.cloudProviderAvailable &&
                  !wb.settingsStore.committed().codeCompletion.cloudCompletionConsent)
              ) {
                <div
                  class="ic-pop-onboarding"
                  data-testid="cloud-completion-onboarding"
                  role="region"
                  aria-label="Cloud Inline Completion Opt-In"
                >
                  <div class="ic-pop-onboarding-title">
                    Enable Cloud Inline Completion (Opt-In)?
                  </div>
                  <p class="ic-pop-onboarding-copy">
                    No local Ollama FIM model is running, but a cloud provider is configured. If you
                    opt in, code surrounding your caret, imports, and open symbol signatures will be
                    sent to your cloud provider (.dcaiignore and secret redaction stay active).
                    Cloud completion is never enabled automatically.
                  </p>
                  <div class="ic-pop-onboarding-actions">
                    <button
                      id="dc-inline-cloud-optin-btn"
                      type="button"
                      class="ic-pop-btn primary"
                      (click)="wb.acceptCloudCompletionOptIn()"
                    >
                      Enable Cloud Completion
                    </button>
                    <button
                      type="button"
                      class="ic-pop-btn"
                      (click)="wb.dismissCloudCompletionOnboarding()"
                    >
                      Keep Local / Off
                    </button>
                  </div>
                </div>
              }
            </div>
          </section>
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
                aria-label="Vim mode status"
                dcTooltip="Vim Mode active (click to open Vim settings)"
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
                aria-label="Tab Moves Focus active (click or press Ctrl+Shift+M to restore Tab indentation)"
                dcTooltip="Tab moves keyboard focus instead of indenting (Ctrl+Shift+M)"
                (click)="wb.toggleTabFocusMode()"
              >
                <span>Tab Moves Focus</span>
              </button>
            }
            <button
              id="dc-sr-mode-pill"
              type="button"
              class="status-pill status-priority-med"
              [class.status-pill-active]="wb.isScreenReaderModeActive()"
              [attr.aria-pressed]="wb.isScreenReaderModeActive()"
              data-testid="ide-sr-mode-pill"
              aria-label="Toggle Screen Reader Mode"
              dcTooltip="Screen Reader Optimized Mode (Alt+F1 for Accessibility Help)"
              (click)="wb.toggleScreenReaderMode()"
            >
              <span>{{ wb.isScreenReaderModeActive() ? 'SR Mode: On' : 'SR Mode' }}</span>
            </button>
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
  styles: `
    .ic-pop-backdrop {
      position: fixed;
      inset: 0;
      z-index: 44;
    }

    .ic-pop-panel {
      position: fixed;
      right: 14px;
      bottom: 30px;
      width: 340px;
      z-index: 45;
      border: 1px solid var(--dc-border-strong, var(--dc-border-subtle));
      border-radius: var(--dc-radius-md, 6px);
      background: var(--dc-bg-elevated, var(--dc-bg-surface));
      color: var(--dc-text);
      box-shadow: var(--dc-shadow-popup);
      display: flex;
      flex-direction: column;
      overflow: hidden;
    }

    .ic-pop-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 8px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
    }

    .ic-pop-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
    }

    .ic-pop-badge {
      font-size: 10px;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm, 4px);
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .ic-pop-badge[data-state='noModel'] {
      color: var(--dc-warning, var(--dc-text));
    }

    .ic-pop-badge[data-state='local'],
    .ic-pop-badge[data-state='cloud'] {
      color: var(--dc-accent);
    }

    .ic-pop-close {
      border: 0;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      font-size: 13px;
      padding: 0 4px;
    }

    .ic-pop-body {
      padding: 10px;
      display: flex;
      flex-direction: column;
      gap: 8px;
      font-size: 12px;
    }

    .ic-pop-detail {
      margin: 0;
      color: var(--dc-text-muted);
      line-height: 1.4;
    }

    .ic-pop-modes {
      display: flex;
      gap: 6px;
      flex-wrap: wrap;
    }

    .ic-pop-btn {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm, 4px);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      padding: 4px 8px;
      font-size: 11px;
      cursor: pointer;
    }

    .ic-pop-btn.primary {
      border-color: var(--dc-accent);
      background: var(--dc-accent);
      color: var(--dc-accent-contrast, var(--dc-bg-surface));
    }

    .ic-pop-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .ic-pop-meta {
      font-size: 11px;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
    }

    .ic-pop-onboarding {
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm, 4px);
      padding: 8px;
      background: var(--dc-bg-surface);
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .ic-pop-onboarding-title {
      font-weight: 600;
      font-size: 12px;
      color: var(--dc-text);
    }

    .ic-pop-onboarding-copy {
      margin: 0;
      font-size: 11px;
      color: var(--dc-text-muted);
      line-height: 1.4;
    }

    .ic-pop-onboarding-actions {
      display: flex;
      gap: 6px;
      flex-wrap: wrap;
    }
  `,
})
export class WorkbenchStatusBarComponent {
  readonly wb = inject(IdeWorkbenchController);
}
