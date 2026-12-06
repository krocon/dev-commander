import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  AiCodeApplyRequest,
  AiMarkdownSegment,
  CliAgentLaunchRequest,
  CliAgentProfile,
  ContextItem,
  QuickAiActionKind,
} from './ai.models';
import {
  AiAssistantService,
  formatContextBytes,
  getProviderKindLabel,
  parseMarkdownSegments,
} from './ai.service';

interface QuickActionDescriptor {
  readonly kind: QuickAiActionKind;
  readonly label: string;
}

const QUICK_ACTIONS: readonly QuickActionDescriptor[] = [
  { kind: 'explainCode', label: 'Explain Code' },
  { kind: 'fixDiagnostic', label: 'Fix Diagnostic' },
  { kind: 'generateUnitTests', label: 'Generate Unit Tests' },
  { kind: 'generateCommitMessage', label: 'Commit Message' },
];

@Component({
  selector: 'dc-ai-assistant-panel',
  imports: [DcIconComponent],
  host: {
    class: 'dc-ai-assistant-host',
  },
  template: `
    <section class="dc-ai-panel" aria-label="AI Assistant">
      <!-- Header: Title + Provider & Model Switcher -->
      <header class="dc-ai-header">
        <div class="dc-ai-title-row">
          <span class="dc-ai-title">
            <dc-icon name="sparkles" [size]="14" />
            AI Assistant
          </span>
          @if (ai.activeProvider(); as provider) {
            <span
              class="dc-ai-key-badge"
              [title]="
                provider.apiKeyEnvVar
                  ? 'API key loaded from ' + provider.apiKeyEnvVar + ' or OS keyring'
                  : 'Local OpenAI-compatible server (no API key required)'
              "
            >
              {{ provider.apiKeyEnvVar ? 'Env: ' + provider.apiKeyEnvVar : 'Local' }}
            </span>
          }
          <button
            type="button"
            class="dc-ai-btn-subtle"
            [class.active]="mcpDrawerOpen()"
            [attr.aria-expanded]="mcpDrawerOpen()"
            aria-controls="dc-ai-mcp-drawer"
            (click)="toggleMcpDrawer()"
          >
            MCP ({{ ai.mcpServers().length }})
          </button>
        </div>

        <div class="dc-ai-provider-row" role="group" aria-label="AI provider and model selection">
          <label class="dc-sr-only" for="dc-ai-provider-select">AI Provider</label>
          <select
            id="dc-ai-provider-select"
            class="dc-ai-select"
            [value]="ai.activeProviderId()"
            (change)="onProviderChange($event)"
          >
            @for (provider of ai.providers(); track provider.id) {
              <option [value]="provider.id">
                {{ formatProviderOptionLabel(provider.label, provider.kind) }}
              </option>
            }
          </select>

          <label class="dc-sr-only" for="dc-ai-model-select">AI Model</label>
          <select
            id="dc-ai-model-select"
            class="dc-ai-select"
            [value]="ai.activeModel()"
            (change)="onModelChange($event)"
          >
            @for (model of ai.availableModelsForActiveProvider(); track model) {
              <option [value]="model">{{ model }}</option>
            }
          </select>
        </div>
      </header>

      <!-- Multi-Session Tabs -->
      <div class="dc-ai-sessions" role="tablist" aria-label="AI Chat Sessions">
        @for (session of ai.sessions(); track session.id) {
          <div class="dc-ai-session-tab" [class.active]="session.id === ai.activeSession().id">
            <button
              type="button"
              role="tab"
              class="dc-ai-session-select"
              [attr.aria-selected]="session.id === ai.activeSession().id"
              (click)="ai.selectSession(session.id)"
            >
              {{ session.title }}
            </button>
            <button
              type="button"
              class="dc-ai-session-close"
              [attr.aria-label]="'Close ' + session.title"
              (click)="ai.closeSession(session.id)"
            >
              <dc-icon name="close" [size]="11" />
            </button>
          </div>
        }
        <button
          type="button"
          class="dc-ai-new-chat-btn"
          aria-label="New AI Chat Session"
          (click)="ai.createSession()"
        >
          + New Chat
        </button>
      </div>

      <!-- CLI Agents Quick-Launch Pills -->
      <div class="dc-ai-cli-bar" role="toolbar" aria-label="CLI Coding Agents">
        <span class="dc-ai-bar-label">CLI Agents</span>
        @for (agent of ai.cliAgents(); track agent.id) {
          <button
            type="button"
            class="dc-ai-cli-pill"
            [class.available]="agent.available"
            [title]="
              agent.available
                ? 'Launch ' + agent.label + ' in Shell Console (' + agent.binary + ')'
                : agent.label + ' (' + agent.binary + ') not found on PATH'
            "
            (click)="onLaunchCliAgent(agent)"
          >
            <span class="dc-ai-dot" [class.online]="agent.available" aria-hidden="true"></span>
            <span>{{ agent.label }}</span>
          </button>
        }
      </div>

      <!-- Transparent Context Chips Bar -->
      <section class="dc-ai-context-section" aria-label="Attached transparent context">
        <div class="dc-ai-context-header">
          <span class="dc-ai-bar-label">
            Context ({{ ai.includedContextItems().length }}/{{ ai.contextItems().length }} active,
            {{ formattedContextBytes() }})
          </span>
          <div class="dc-ai-context-add-group">
            <button type="button" class="dc-ai-mini-btn" (click)="attachActiveFile()">
              + &#64;file
            </button>
            <button type="button" class="dc-ai-mini-btn" (click)="attachActiveSymbol()">
              + &#64;symbol
            </button>
            <button type="button" class="dc-ai-mini-btn" (click)="attachGitDiff()">
              + &#64;git-diff
            </button>
          </div>
        </div>

        <div class="dc-ai-chips" role="list" aria-label="Context chips">
          @for (item of ai.contextItems(); track item.id) {
            <div class="dc-ai-chip" [class.excluded]="!item.included" role="listitem">
              <button
                type="button"
                class="dc-ai-chip-toggle"
                [attr.aria-pressed]="item.included"
                [title]="
                  item.included ? 'Click to exclude from prompt' : 'Click to include in prompt'
                "
                (click)="ai.toggleContextItem(item.id)"
              >
                <span class="dc-ai-chip-label">{{ item.label }}</span>
                <span class="dc-ai-chip-size">{{ formatBytes(item.byteLen) }}</span>
              </button>
              <button
                type="button"
                class="dc-ai-chip-inspect"
                [attr.aria-label]="'Inspect ' + item.label"
                (click)="inspectContext(item)"
              >
                <dc-icon name="info" [size]="11" />
              </button>
              <button
                type="button"
                class="dc-ai-chip-remove"
                [attr.aria-label]="'Remove ' + item.label"
                (click)="removeContext(item.id)"
              >
                <dc-icon name="close" [size]="11" />
              </button>
            </div>
          }
          @if (ai.contextItems().length === 0) {
            <span class="dc-ai-muted"
              >No context attached. Add &#64;file, &#64;symbol, or &#64;git-diff.</span
            >
          }
        </div>

        @if (inspectedContext(); as inspected) {
          <div class="dc-ai-context-preview" role="region" aria-label="Context payload preview">
            <div class="dc-ai-preview-head">
              <strong>{{ inspected.label }}</strong>
              <span class="dc-ai-muted">
                {{ inspected.path ?? inspected.kind }} ({{ formatBytes(inspected.byteLen) }})
              </span>
              <button
                type="button"
                class="dc-ai-mini-btn"
                aria-label="Close context preview"
                (click)="inspectedContextId.set(null)"
              >
                Close
              </button>
            </div>
            <pre class="dc-ai-preview-code">{{ inspected.content }}</pre>
          </div>
        }
      </section>

      <!-- Quick AI Actions -->
      <div class="dc-ai-quick-bar" role="toolbar" aria-label="Quick AI Actions">
        @for (action of quickActions; track action.kind) {
          <button
            type="button"
            class="dc-ai-quick-btn"
            [disabled]="ai.isStreaming()"
            (click)="runQuickAction(action.kind)"
          >
            {{ action.label }}
          </button>
        }
      </div>

      <!-- Error / Setup Onboarding Banners -->
      @if (ai.activeProviderNeedsSetup()) {
        <div class="dc-ai-setup-banner" role="status" aria-live="polite">
          <div class="dc-ai-setup-copy">
            <strong>Connect Claude, OpenAI, Gemini or Local Ollama</strong>
            <span class="dc-ai-muted">
              @if (ai.activeProvider(); as provider) {
                Configure environment variable
                <code>{{ provider.apiKeyEnvVar ?? 'API_KEY' }}</code> / API settings, switch to
                Local Ollama, or launch a CLI agent in Terminal.
              } @else {
                Configure an API key environment variable or launch a CLI agent in Terminal.
              }
            </span>
          </div>
          <div class="dc-ai-setup-actions">
            <button type="button" class="dc-ai-mini-btn primary" (click)="ai.selectLocalOllama()">
              Use Local Ollama
            </button>
            @if (firstAvailableCliAgent(); as cli) {
              <button type="button" class="dc-ai-mini-btn" (click)="onLaunchCliAgent(cli)">
                Launch {{ cli.label }}
              </button>
            }
          </div>
        </div>
      }
      @if (ai.errorMessage(); as err) {
        <div class="dc-ai-error" role="alert">{{ err }}</div>
      }

      <!-- Messages Viewport -->
      <div class="dc-ai-messages" role="log" aria-live="polite" aria-label="Chat conversation">
        @if (ai.activeSession().messages.length === 0) {
          <div class="dc-ai-empty">
            <p class="dc-ai-empty-title">Start a conversation with {{ ai.activeModel() }}</p>
            <p class="dc-ai-muted">
              Every context chip shown above is transparently inspected before sending. API keys are
              never stored in project files.
            </p>
          </div>
        }

        @for (msg of ai.activeSession().messages; track msg.id) {
          <article
            class="dc-ai-msg"
            [class.user]="msg.role === 'user'"
            [class.assistant]="msg.role === 'assistant'"
          >
            <header class="dc-ai-msg-meta">
              <span class="dc-ai-msg-role">{{
                msg.role === 'user' ? 'You' : ai.activeModel()
              }}</span>
            </header>

            <div class="dc-ai-msg-body">
              @for (seg of segmentsFor(msg.content); track $index) {
                @if (seg.kind === 'text') {
                  <p class="dc-ai-text-block">{{ seg.text }}</p>
                } @else {
                  <div class="dc-ai-code-card">
                    <div class="dc-ai-code-header">
                      <span class="dc-ai-code-lang">{{ seg.language }}</span>
                      <div class="dc-ai-code-actions">
                        <button type="button" class="dc-ai-mini-btn" (click)="copyCode(seg.code)">
                          Copy
                        </button>
                        <button
                          type="button"
                          class="dc-ai-mini-btn"
                          (click)="insertCodeAtCaret.emit(seg.code)"
                        >
                          Insert at Caret
                        </button>
                        <button
                          type="button"
                          class="dc-ai-mini-btn primary"
                          (click)="
                            applyCodeViaDiff.emit({
                              language: seg.language,
                              code: seg.code,
                              sourceMessageId: msg.id,
                            })
                          "
                        >
                          Apply via Diff
                        </button>
                      </div>
                    </div>
                    <pre class="dc-ai-code-pre"><code>{{ seg.code }}</code></pre>
                  </div>
                }
              }
            </div>
          </article>
        }
      </div>

      <!-- Collapsible MCP Servers Opt-In Drawer -->
      @if (mcpDrawerOpen()) {
        <aside
          id="dc-ai-mcp-drawer"
          class="dc-ai-mcp-drawer"
          aria-label="MCP Servers Configuration"
        >
          <header class="dc-ai-mcp-header">
            <span class="dc-ai-title">MCP Servers &amp; IDE Context Opt-In</span>
            <button type="button" class="dc-ai-mini-btn" (click)="toggleAddMcpForm()">
              {{ addMcpFormOpen() ? 'Cancel' : '+ Add Server' }}
            </button>
          </header>

          @if (addMcpFormOpen()) {
            <form class="dc-ai-mcp-form" (submit)="submitAddMcpServer($event)">
              <label class="dc-sr-only" for="dc-mcp-name">Server Name</label>
              <input
                id="dc-mcp-name"
                type="text"
                class="dc-ai-input"
                placeholder="Server name (e.g. GitHub MCP)"
                [value]="newMcpName()"
                (input)="onMcpField('name', $event)"
              />
              <label class="dc-sr-only" for="dc-mcp-cmd">Command</label>
              <input
                id="dc-mcp-cmd"
                type="text"
                class="dc-ai-input"
                placeholder="Command (e.g. npx)"
                [value]="newMcpCommand()"
                (input)="onMcpField('command', $event)"
              />
              <label class="dc-sr-only" for="dc-mcp-args">Arguments</label>
              <input
                id="dc-mcp-args"
                type="text"
                class="dc-ai-input"
                placeholder="Space-separated args (never raw API keys)"
                [value]="newMcpArgs()"
                (input)="onMcpField('args', $event)"
              />
              <button type="submit" class="dc-ai-btn-primary">Save Server</button>
            </form>
          }

          <div class="dc-ai-mcp-list">
            @for (srv of ai.mcpServers(); track srv.id) {
              @let status = ai.mcpStatusFor(srv.id);
              <div class="dc-ai-mcp-row">
                <div class="dc-ai-mcp-info">
                  <div class="dc-ai-mcp-title-line">
                    <strong>{{ srv.name }}</strong>
                    <span class="dc-ai-mcp-health" [attr.data-health]="status?.health ?? 'stopped'">
                      {{ status?.health ?? 'stopped' }}
                      @if (status && status.health === 'running') {
                        ({{ status.toolCount }} tools)
                      }
                    </span>
                  </div>
                  <code class="dc-ai-mcp-cmd">
                    {{
                      srv.transport === 'sse' && srv.url
                        ? srv.url
                        : srv.command + ' ' + srv.args.join(' ')
                    }}
                  </code>
                </div>
                <div class="dc-ai-mcp-controls">
                  @if (status?.health === 'running') {
                    <button type="button" class="dc-ai-mini-btn" (click)="ai.stopMcpServer(srv.id)">
                      Stop
                    </button>
                  } @else {
                    <button
                      type="button"
                      class="dc-ai-mini-btn primary"
                      [disabled]="!srv.enabled"
                      (click)="ai.startMcpServer(srv.id)"
                    >
                      Start
                    </button>
                  }
                  <label class="dc-ai-check">
                    <input
                      type="checkbox"
                      [checked]="srv.enabled"
                      (change)="ai.toggleMcpServerEnabled(srv.id)"
                    />
                    <span>Enabled</span>
                  </label>
                  <label class="dc-ai-check">
                    <input
                      type="checkbox"
                      [checked]="srv.exposeIdeContextOptIn"
                      (change)="ai.toggleMcpServerOptIn(srv.id)"
                    />
                    <span>Expose IDE Context (Opt-In)</span>
                  </label>
                  <button
                    type="button"
                    class="dc-ai-mini-btn"
                    [attr.aria-label]="'Remove MCP server ' + srv.name"
                    (click)="ai.removeMcpServer(srv.id)"
                  >
                    Remove
                  </button>
                </div>
              </div>
            }
          </div>

          <div class="dc-ai-mcp-tools">
            <span class="dc-ai-bar-label">
              Exposed IDE Context Tools ({{ ai.exposedIdeTools().length }})
            </span>
            @if (ai.exposedIdeTools().length === 0) {
              <p class="dc-ai-muted">
                Default-deny active: no IDE files or diagnostics are exposed until you enable
                <strong>Expose IDE Context (Opt-In)</strong> for an active server.
              </p>
            } @else {
              <ul class="dc-ai-tool-list">
                @for (tool of ai.exposedIdeTools(); track tool.name) {
                  <li>
                    <code>{{ tool.name }}</code> - {{ tool.title }} (read-only)
                  </li>
                }
              </ul>
            }
          </div>
        </aside>
      }

      <!-- Prompt Composer -->
      <form class="dc-ai-composer" (submit)="submitPrompt($event)">
        <label class="dc-sr-only" for="dc-ai-prompt-input">Ask AI Assistant</label>
        <textarea
          id="dc-ai-prompt-input"
          class="dc-ai-textarea"
          rows="3"
          placeholder="Ask about selected code, diagnostics, git diff, or architecture... (Cmd+Enter to send)"
          [value]="draftPrompt()"
          (input)="onPromptInput($event)"
          (keydown)="onPromptKeydown($event)"
        ></textarea>

        <div class="dc-ai-composer-footer">
          <span class="dc-ai-muted">
            @if (ai.statusMessage(); as status) {
              {{ status }}
            } @else if (copyFeedback(); as copied) {
              {{ copied }}
            } @else if (ai.lastUsageTokens(); as tokens) {
              Last turn: {{ tokens }} tokens
            } @else {
              Cmd+Enter to send
            }
          </span>

          <div class="dc-ai-composer-actions">
            @if (ai.isStreaming()) {
              <button type="button" class="dc-ai-btn-subtle" (click)="ai.cancelGeneration()">
                Stop
              </button>
            } @else {
              <button
                type="submit"
                class="dc-ai-btn-primary"
                [disabled]="draftPrompt().trim().length === 0"
              >
                Send
              </button>
            }
          </div>
        </div>
      </form>
    </section>
  `,
  styles: `
    :host {
      display: block;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip: rect(0, 0, 0, 0);
      white-space: nowrap;
      border: 0;
    }

    .dc-ai-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
    }

    .dc-ai-header {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-ai-title-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
    }

    .dc-ai-title {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      font-weight: 600;
      white-space: nowrap;
    }

    .dc-ai-key-badge {
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-ai-provider-row {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      gap: 6px;
    }

    .dc-ai-select,
    .dc-ai-input {
      height: 24px;
      padding: 0 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      min-width: 0;
    }

    .dc-ai-sessions {
      display: flex;
      align-items: center;
      gap: 4px;
      padding: 4px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
      flex-shrink: 0;
    }

    .dc-ai-session-tab {
      display: inline-flex;
      align-items: center;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      flex-shrink: 0;
    }

    .dc-ai-session-tab.active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-surface-alt);
    }

    .dc-ai-session-select {
      padding: 2px 6px;
      border: 0;
      background: transparent;
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-ai-session-close {
      padding: 2px 5px;
      border: 0;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 10px;
      cursor: pointer;
    }

    .dc-ai-new-chat-btn,
    .dc-ai-btn-subtle,
    .dc-ai-btn-primary,
    .dc-ai-mini-btn,
    .dc-ai-quick-btn,
    .dc-ai-cli-pill {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      height: 22px;
      padding: 0 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
      flex-shrink: 0;
    }

    .dc-ai-btn-primary,
    .dc-ai-mini-btn.primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-ai-btn-subtle.active {
      border-color: var(--dc-accent);
      color: var(--dc-accent);
    }

    .dc-ai-cli-bar,
    .dc-ai-quick-bar {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 5px;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      flex-shrink: 0;
    }

    .dc-ai-bar-label {
      font-size: 10px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      color: var(--dc-text-muted);
    }

    .dc-ai-dot {
      width: 6px;
      height: 6px;
      border-radius: 50%;
      background: var(--dc-text-muted);
    }

    .dc-ai-dot.online {
      background: var(--dc-success);
    }

    .dc-ai-context-section {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      flex-shrink: 0;
    }

    .dc-ai-context-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-ai-context-add-group {
      display: flex;
      gap: 4px;
    }

    .dc-ai-chips {
      display: flex;
      flex-wrap: wrap;
      gap: 5px;
    }

    .dc-ai-chip {
      display: inline-flex;
      align-items: center;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-accent);
      background: var(--dc-bg-surface);
      font-size: 11px;
    }

    .dc-ai-chip.excluded {
      border-color: var(--dc-border);
      opacity: 0.58;
    }

    .dc-ai-chip-toggle,
    .dc-ai-chip-inspect,
    .dc-ai-chip-remove {
      border: 0;
      background: transparent;
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      cursor: pointer;
      padding: 2px 5px;
    }

    .dc-ai-chip-size {
      margin-left: 4px;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-ai-context-preview {
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      padding: 6px;
    }

    .dc-ai-preview-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      margin-bottom: 4px;
    }

    .dc-ai-preview-code {
      margin: 0;
      max-height: 110px;
      overflow: auto;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--ed-text);
      white-space: pre-wrap;
    }

    .dc-ai-error {
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-danger);
      color: var(--dc-danger);
      font-size: 11px;
      flex-shrink: 0;
    }

    .dc-ai-messages {
      flex: 1 1 auto;
      min-height: 0;
      overflow-y: auto;
      padding: 10px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-ai-empty {
      padding: 14px;
      border: 1px dashed var(--dc-border);
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-surface);
    }

    .dc-ai-empty-title {
      margin: 0 0 4px;
      font-weight: 600;
    }

    .dc-ai-muted {
      color: var(--dc-text-muted);
      font-size: 11px;
      margin: 0;
    }

    .dc-ai-msg {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-md);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
    }

    .dc-ai-msg.user {
      border-color: var(--dc-accent);
      background: var(--dc-bg-surface-alt);
    }

    .dc-ai-msg-role {
      font-size: 10px;
      font-weight: 600;
      text-transform: uppercase;
      color: var(--dc-text-muted);
    }

    .dc-ai-msg-body {
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-ai-text-block {
      margin: 0;
      white-space: pre-wrap;
      line-height: 1.45;
    }

    .dc-ai-code-card {
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      overflow: hidden;
      background: var(--ed-bg);
    }

    .dc-ai-code-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 4px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-ai-code-lang {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-ai-code-actions {
      display: flex;
      gap: 4px;
      flex-wrap: wrap;
    }

    .dc-ai-code-pre {
      margin: 0;
      padding: 8px;
      overflow-x: auto;
      font-family: var(--dc-font-mono);
      font-size: 12px;
      color: var(--ed-text);
      line-height: 1.45;
    }

    .dc-ai-mcp-drawer {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 8px 10px;
      max-height: 220px;
      overflow-y: auto;
      background: var(--dc-bg-header);
      border-top: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-ai-mcp-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
    }

    .dc-ai-mcp-form {
      display: flex;
      flex-direction: column;
      gap: 5px;
      padding: 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
    }

    .dc-ai-mcp-list {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-ai-mcp-row {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 6px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
    }

    .dc-ai-mcp-info {
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-ai-mcp-cmd {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-ai-mcp-controls {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 8px;
    }

    .dc-ai-check {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      font-size: 11px;
      cursor: pointer;
    }

    .dc-ai-tool-list {
      margin: 4px 0 0;
      padding-left: 16px;
      font-size: 11px;
    }

    .dc-ai-composer {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      background: var(--dc-bg-header);
      border-top: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-ai-textarea {
      width: 100%;
      box-sizing: border-box;
      resize: vertical;
      min-height: 54px;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 12px;
    }

    .dc-ai-composer-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-ai-composer-actions {
      display: flex;
      gap: 6px;
    }

    .dc-ai-setup-banner {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      margin: 6px 10px 0;
      border-radius: var(--dc-radius-md);
      border: 1px solid var(--dc-warning);
      background: var(--dc-bg-elevated);
      color: var(--dc-text);
      flex-shrink: 0;
    }

    .dc-ai-setup-copy {
      display: flex;
      flex-direction: column;
      gap: 2px;
      font-size: 11px;
    }

    .dc-ai-setup-actions {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
    }

    .dc-ai-mcp-title-line {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-ai-mcp-health {
      font-size: 10px;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      text-transform: capitalize;
    }

    .dc-ai-mcp-health[data-health='running'] {
      border-color: var(--dc-success);
      color: var(--dc-success);
    }

    .dc-ai-mcp-health[data-health='error'] {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }
  `,
})
export class AiAssistantPanelComponent {
  protected readonly ai = inject(AiAssistantService);

  readonly workspaceRoot = input<string>('/workspace/dev-commander');
  readonly activeFilePath = input<string | null>(null);
  readonly activeSelection = input<string>('');
  readonly activeDiagnostic = input<string | null>(null);

  readonly launchCliAgent = output<CliAgentLaunchRequest>();
  readonly insertCodeAtCaret = output<string>();
  readonly applyCodeViaDiff = output<AiCodeApplyRequest>();
  readonly commitMessageGenerated = output<string>();

  protected readonly quickActions = QUICK_ACTIONS;
  protected readonly draftPrompt = signal<string>('');
  protected readonly inspectedContextId = signal<string | null>(null);
  protected readonly mcpDrawerOpen = signal<boolean>(false);
  protected readonly addMcpFormOpen = signal<boolean>(false);
  protected readonly newMcpName = signal<string>('');
  protected readonly newMcpCommand = signal<string>('');
  protected readonly newMcpArgs = signal<string>('');
  protected readonly copyFeedback = signal<string | null>(null);

  protected readonly formattedContextBytes = computed(() =>
    formatContextBytes(this.ai.includedContextBytes()),
  );

  protected readonly inspectedContext = computed<ContextItem | null>(() => {
    const id = this.inspectedContextId();
    if (!id) {
      return null;
    }
    return this.ai.contextItems().find((item) => item.id === id) ?? null;
  });

  protected readonly firstAvailableCliAgent = computed<CliAgentProfile | null>(
    () => this.ai.cliAgents().find((a) => a.available) ?? this.ai.cliAgents()[0] ?? null,
  );

  constructor() {
    effect(() => {
      const root = this.workspaceRoot();
      void this.ai.initialize(root);
    });
  }

  protected providerKindLabel(kind: Parameters<typeof getProviderKindLabel>[0]): string {
    return getProviderKindLabel(kind);
  }

  protected formatProviderOptionLabel(
    label: string,
    kind: Parameters<typeof getProviderKindLabel>[0],
  ): string {
    const kindLabel = getProviderKindLabel(kind);
    if (!kindLabel || label.trim().toLowerCase().includes(kindLabel.trim().toLowerCase())) {
      return label;
    }
    return `${label} (${kindLabel})`;
  }

  protected formatBytes(bytes: number): string {
    return formatContextBytes(bytes);
  }

  protected segmentsFor(markdown: string): readonly AiMarkdownSegment[] {
    return parseMarkdownSegments(markdown);
  }

  protected onProviderChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.ai.selectProvider(value);
  }

  protected onModelChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.ai.setActiveModel(value);
  }

  protected onLaunchCliAgent(profile: CliAgentProfile): void {
    const request = this.ai.buildCliLaunchRequest(
      profile,
      'interactive',
      this.workspaceRoot(),
      this.draftPrompt().trim() || undefined,
    );
    this.launchCliAgent.emit(request);
  }

  protected attachActiveFile(): void {
    const path = this.activeFilePath()?.trim();
    if (!path) {
      return;
    }
    const fileName = path.split(/[\\/]/).pop() ?? path;
    const content = this.activeSelection().trim() || `// Active file: ${path}`;
    this.ai.addContextItem('openFile', `@file:${fileName}`, content, path, true);
  }

  protected attachActiveSymbol(): void {
    const snippet = this.activeSelection().trim();
    if (!snippet) {
      return;
    }
    this.ai.addContextItem('selection', '@symbol', snippet, this.activeFilePath(), true);
  }

  protected attachGitDiff(): void {
    const root = this.workspaceRoot().trim();
    const snippet = this.activeSelection().trim();
    const content = snippet || `// Working-tree diff context for ${root || 'workspace'}`;
    this.ai.addContextItem('gitDiff', '@git-diff', content, root || null, true);
  }

  protected inspectContext(item: ContextItem): void {
    this.inspectedContextId.update((curr) => (curr === item.id ? null : item.id));
  }

  protected removeContext(id: string): void {
    if (this.inspectedContextId() === id) {
      this.inspectedContextId.set(null);
    }
    this.ai.removeContextItem(id);
  }

  protected async runQuickAction(kind: QuickAiActionKind): Promise<void> {
    const snippet = this.activeSelection().trim() || this.draftPrompt().trim();
    const extra = this.activeDiagnostic() ?? undefined;
    const reply = await this.ai.runQuickAction(kind, snippet, extra);
    if (kind === 'generateCommitMessage' && reply.trim().length > 0) {
      this.commitMessageGenerated.emit(reply);
    }
  }

  protected onPromptInput(event: Event): void {
    this.draftPrompt.set((event.target as HTMLTextAreaElement).value);
  }

  protected onPromptKeydown(event: KeyboardEvent): void {
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      event.preventDefault();
      void this.sendDraft();
    }
  }

  protected submitPrompt(event: Event): void {
    event.preventDefault();
    void this.sendDraft();
  }

  protected async copyCode(code: string): Promise<void> {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard) {
        await navigator.clipboard.writeText(code);
      }
      this.copyFeedback.set('Code copied to clipboard.');
    } catch {
      this.copyFeedback.set('Clipboard unavailable in current context.');
    }
  }

  protected toggleMcpDrawer(): void {
    this.mcpDrawerOpen.update((open) => !open);
  }

  protected toggleAddMcpForm(): void {
    this.addMcpFormOpen.update((open) => !open);
  }

  protected onMcpField(field: 'name' | 'command' | 'args', event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    if (field === 'name') {
      this.newMcpName.set(value);
    } else if (field === 'command') {
      this.newMcpCommand.set(value);
    } else {
      this.newMcpArgs.set(value);
    }
  }

  protected async submitAddMcpServer(event: Event): Promise<void> {
    event.preventDefault();
    const name = this.newMcpName().trim();
    const command = this.newMcpCommand().trim();
    if (!name || !command) {
      return;
    }
    const args = this.newMcpArgs()
      .split(/\s+/)
      .map((part) => part.trim())
      .filter((part) => part.length > 0);
    await this.ai.addMcpServer(name, command, args);
    this.newMcpName.set('');
    this.newMcpCommand.set('');
    this.newMcpArgs.set('');
    this.addMcpFormOpen.set(false);
  }

  private async sendDraft(): Promise<void> {
    const prompt = this.draftPrompt().trim();
    if (!prompt) {
      return;
    }
    this.draftPrompt.set('');
    await this.ai.sendMessage(prompt);
  }
}
