import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { McpClientSnippetKind } from './ai.models';
import { AiAssistantService } from './ai.service';

interface SnippetOption {
  readonly kind: McpClientSnippetKind;
  readonly label: string;
}

const SNIPPET_OPTIONS: readonly SnippetOption[] = [
  { kind: 'claudeCode', label: 'Claude Code' },
  { kind: 'codex', label: 'Codex' },
  { kind: 'cursor', label: 'Cursor' },
  { kind: 'vsCode', label: 'VS Code' },
  { kind: 'genericMcpJson', label: '.mcp.json' },
];

@Component({
  selector: 'dc-mcp-status-popover',
  imports: [DcIconComponent],
  host: {
    '(document:keydown.escape)': 'onEscape()',
  },
  template: `
    @if (open()) {
      <div class="mcp-pop-backdrop" aria-hidden="true" (click)="closed.emit()"></div>
      <section
        id="dc-mcp-status-popover"
        class="mcp-pop-panel"
        role="dialog"
        aria-label="IDE MCP Server Status"
        aria-modal="false"
      >
        <header class="mcp-pop-header">
          <div class="mcp-pop-title">
            <dc-icon name="server" [size]="13" />
            <strong>Dev Commander IDE MCP Server</strong>
            <span
              class="mcp-pop-badge"
              [attr.data-state]="status().running ? 'running' : 'stopped'"
            >
              {{ status().running ? 'Running' : 'Stopped' }}
            </span>
          </div>
          <div class="mcp-pop-header-actions">
            @if (status().running) {
              <button
                type="button"
                class="mcp-pop-btn"
                id="dc-mcp-server-stop-btn"
                (click)="ai.stopIdeMcpServer()"
              >
                Stop
              </button>
            } @else {
              <button
                type="button"
                class="mcp-pop-btn primary"
                id="dc-mcp-server-start-btn"
                (click)="ai.startIdeMcpServer()"
              >
                Start
              </button>
            }
            <button
              type="button"
              class="mcp-pop-close"
              aria-label="Close MCP Server Popover"
              (click)="closed.emit()"
            >
              ×
            </button>
          </div>
        </header>

        <div class="mcp-pop-body">
          <div class="mcp-pop-meta">
            <div class="mcp-pop-meta-row">
              <span class="mcp-pop-label">Endpoint</span>
              <code class="mcp-pop-code" id="dc-mcp-server-url">
                {{ status().url ?? 'Not listening (127.0.0.1 loopback only)' }}
              </code>
            </div>
            <div class="mcp-pop-meta-row">
              <span class="mcp-pop-label">Protocol / Tools</span>
              <span>
                MCP {{ status().protocolVersion }} · {{ status().exposedToolCount }} tools ({{
                  status().allowWriteTools ? 'Read + Write w/ Approval' : 'Read-Only'
                }})
              </span>
            </div>
            @if (status().lockfilePath; as lockPath) {
              <div class="mcp-pop-meta-row">
                <span class="mcp-pop-label">Lockfile</span>
                <code class="mcp-pop-code" [title]="lockPath">{{ lockPath }}</code>
              </div>
            }
          </div>

          <label
            class="mcp-pop-toggle"
            [title]="
              restrictedMode()
                ? 'Write/execute IDE MCP tools are blocked in Restricted Mode'
                : 'Expose write/execute tools (each call still requires interactive user approval)'
            "
          >
            <input
              id="dc-mcp-write-tools-toggle"
              type="checkbox"
              [checked]="status().allowWriteTools"
              [disabled]="restrictedMode() || !status().running"
              (change)="onWriteToggle($event)"
            />
            <span>
              Allow write/execute tools (requires Trusted Workspace + approval per call)
            </span>
          </label>

          <!-- Copy MCP Configuration -->
          <div class="mcp-pop-section">
            <div class="mcp-pop-section-head">
              <strong>Copy MCP Configuration</strong>
              <div class="mcp-pop-tabs" role="tablist" aria-label="Target MCP client">
                @for (opt of snippetOptions; track opt.kind) {
                  <button
                    type="button"
                    role="tab"
                    class="mcp-pop-tab"
                    [class.active]="selectedSnippetKind() === opt.kind"
                    [attr.aria-selected]="selectedSnippetKind() === opt.kind"
                    (click)="selectSnippet(opt.kind)"
                  >
                    {{ opt.label }}
                  </button>
                }
              </div>
            </div>
            @if (ai.ideMcpSnippet(); as snippet) {
              <div class="mcp-pop-snippet-box">
                <div class="mcp-pop-snippet-bar">
                  <span class="mcp-pop-muted">{{ snippet.targetPathHint }}</span>
                  <button
                    type="button"
                    class="mcp-pop-btn primary"
                    id="dc-mcp-copy-config-btn"
                    (click)="copySnippet(snippet.content)"
                  >
                    {{ copiedLabel() || 'Copy MCP Config' }}
                  </button>
                </div>
                <pre class="mcp-pop-pre" id="dc-mcp-snippet-preview">{{ snippet.content }}</pre>
                <p class="mcp-pop-muted">{{ snippet.notes }}</p>
              </div>
            }
          </div>

          <!-- Connected Clients -->
          <div class="mcp-pop-section">
            <div class="mcp-pop-section-head">
              <strong>Connected Clients ({{ status().connectedClients.length }})</strong>
            </div>
            @if (status().connectedClients.length === 0) {
              <p class="mcp-pop-muted">No external MCP clients connected yet.</p>
            } @else {
              <ul class="mcp-pop-list" id="dc-mcp-connected-clients">
                @for (client of status().connectedClients; track client.sessionId) {
                  <li class="mcp-pop-row">
                    <span>
                      <strong>{{ client.clientName }}</strong>
                      @if (client.clientVersion) {
                        <span class="mcp-pop-muted"> v{{ client.clientVersion }}</span>
                      }
                    </span>
                    <span class="mcp-pop-muted">
                      {{ client.protocolVersion }} · {{ client.callCount }} call(s)
                    </span>
                  </li>
                }
              </ul>
            }
          </div>

          <!-- Live Call Log -->
          <div class="mcp-pop-section">
            <div class="mcp-pop-section-head">
              <strong>Recent Tool Calls ({{ ai.ideMcpCallLog().length }})</strong>
              <button type="button" class="mcp-pop-btn" (click)="ai.refreshIdeMcpState()">
                Refresh
              </button>
            </div>
            @if (ai.ideMcpCallLog().length === 0) {
              <p class="mcp-pop-muted">No IDE MCP tool calls recorded in this session.</p>
            } @else {
              <ul class="mcp-pop-list mcp-pop-log-list" id="dc-mcp-call-log">
                @for (entry of ai.ideMcpCallLog(); track entry.id) {
                  <li class="mcp-pop-row">
                    <span class="mcp-pop-call-main">
                      <code class="mcp-pop-code">{{ entry.toolName }}</code>
                      <span class="mcp-pop-muted">by {{ entry.clientName }}</span>
                    </span>
                    <span class="mcp-pop-call-meta">
                      <span class="mcp-pop-call-status" [attr.data-status]="entry.status">
                        {{ entry.status }}
                      </span>
                      <span class="mcp-pop-muted">{{ entry.durationMs }} ms</span>
                    </span>
                  </li>
                }
              </ul>
            }
          </div>
        </div>
      </section>
    }
  `,
  styles: `
    .mcp-pop-backdrop {
      position: fixed;
      inset: 0;
      z-index: 950;
      background: transparent;
    }

    .mcp-pop-panel {
      position: fixed;
      right: 12px;
      bottom: calc(var(--dc-statusbar-h, 24px) + 6px);
      width: min(500px, calc(100vw - 24px));
      max-height: min(560px, calc(100vh - 72px));
      display: flex;
      flex-direction: column;
      z-index: 960;
      background: var(--dc-bg-elevated);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow-popover);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      white-space: normal;
      overflow-wrap: break-word;
    }

    .mcp-pop-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 8px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .mcp-pop-title {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .mcp-pop-header-actions {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .mcp-pop-badge {
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .mcp-pop-badge[data-state='running'] {
      border-color: var(--dc-success);
      color: var(--dc-success);
    }

    .mcp-pop-close {
      background: transparent;
      border: none;
      color: var(--dc-text-muted);
      font-size: 16px;
      line-height: 1;
      cursor: pointer;
      padding: 2px 6px;
    }

    .mcp-pop-body {
      padding: 10px;
      overflow-y: auto;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .mcp-pop-meta {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border-subtle);
    }

    .mcp-pop-meta-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      font-size: 11px;
    }

    .mcp-pop-label {
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .mcp-pop-code {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      max-width: 320px;
    }

    .mcp-pop-toggle {
      display: flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
      cursor: pointer;
    }

    .mcp-pop-section {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .mcp-pop-section-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
      font-size: 11px;
    }

    .mcp-pop-tabs {
      display: flex;
      gap: 4px;
      flex-wrap: wrap;
    }

    .mcp-pop-tab {
      padding: 2px 6px;
      font-size: 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      cursor: pointer;
    }

    .mcp-pop-tab.active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
    }

    .mcp-pop-snippet-box {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
    }

    .mcp-pop-snippet-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .mcp-pop-pre {
      margin: 0;
      padding: 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow-x: auto;
      white-space: pre;
    }

    .mcp-pop-btn {
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .mcp-pop-btn.primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .mcp-pop-list {
      list-style: none;
      margin: 0;
      padding: 0;
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .mcp-pop-log-list {
      max-height: 150px;
      overflow-y: auto;
    }

    .mcp-pop-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 4px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border-subtle);
      font-size: 11px;
    }

    .mcp-pop-call-main,
    .mcp-pop-call-meta {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .mcp-pop-call-status {
      font-size: 10px;
      padding: 1px 5px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      text-transform: uppercase;
    }

    .mcp-pop-call-status[data-status='ok'] {
      border-color: var(--dc-success);
      color: var(--dc-success);
    }

    .mcp-pop-call-status[data-status='denied'] {
      border-color: var(--dc-warning);
      color: var(--dc-warning);
    }

    .mcp-pop-call-status[data-status='error'] {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .mcp-pop-muted {
      margin: 0;
      color: var(--dc-text-muted);
      font-size: 11px;
    }
  `,
})
export class McpStatusPopoverComponent {
  protected readonly ai = inject(AiAssistantService);

  readonly open = input<boolean>(false);
  readonly restrictedMode = input<boolean>(false);
  readonly closed = output<void>();

  protected readonly snippetOptions = SNIPPET_OPTIONS;
  protected readonly selectedSnippetKind = signal<McpClientSnippetKind>('claudeCode');
  protected readonly copiedLabel = signal<string | null>(null);
  protected readonly status = computed(() => this.ai.ideMcpStatus());

  constructor() {
    effect(() => {
      if (this.open()) {
        void this.ai.refreshIdeMcpState();
        void this.ai.loadIdeMcpClientSnippet(this.selectedSnippetKind());
      }
    });
  }

  protected onEscape(): void {
    if (this.open()) {
      this.closed.emit();
    }
  }

  protected onWriteToggle(event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    void this.ai.setIdeMcpWriteTools(checked);
  }

  protected selectSnippet(kind: McpClientSnippetKind): void {
    this.selectedSnippetKind.set(kind);
    this.copiedLabel.set(null);
    void this.ai.loadIdeMcpClientSnippet(kind);
  }

  protected async copySnippet(content: string): Promise<void> {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard) {
        await navigator.clipboard.writeText(content);
      }
      this.copiedLabel.set('Copied!');
      setTimeout(() => this.copiedLabel.set(null), 2000);
    } catch {
      this.copiedLabel.set('Copy failed');
    }
  }
}
