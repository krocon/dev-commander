import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DcSafeHtmlDirective, renderMarkdownGfm } from '@dev-commander/super-editor';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  AiCodeApplyRequest,
  AiMarkdownSegment,
  CliAgentLaunchRequest,
  CliAgentProfile,
  ContextItem,
  McpAuthKind,
  McpPromptInfo,
  McpTransportKind,
  ModelCatalogEntry,
  QuickAiActionKind,
  ResolveMentionRequest,
  ThinkingEffort,
} from './ai.models';
import {
  AiAssistantService,
  estimateContextTokens,
  formatContextBytes,
  formatContextTokens,
  formatContextWindow,
  getProviderConsoleUrl,
  getProviderKindLabel,
  parseMarkdownSegments,
} from './ai.service';
import { DC_CONTEXT_DRAG_MIME, parseDragContextPayload } from './context-drag.models';
import {
  ContextDrawerTab,
  ContextRulesMemoryDrawerComponent,
} from './context-rules-memory-drawer.component';
import { MentionPickerComponent } from './mention-picker.component';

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
  imports: [
    DcIconComponent,
    DcSafeHtmlDirective,
    MentionPickerComponent,
    ContextRulesMemoryDrawerComponent,
  ],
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
            <button
              type="button"
              class="dc-ai-key-badge"
              [class.connected]="provider.ready !== false && provider.hasCredentials !== false"
              [class.active]="connectDrawerOpen()"
              [attr.aria-expanded]="connectDrawerOpen()"
              aria-controls="dc-ai-connect-drawer"
              [title]="providerBadgeTooltip(provider)"
              (click)="toggleConnectDrawer()"
            >
              <span
                class="dc-ai-dot"
                [class.online]="provider.ready !== false && provider.hasCredentials !== false"
                aria-hidden="true"
              ></span>
              <span>{{ providerBadgeLabel(provider) }}</span>
            </button>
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

          <div class="dc-ai-model-cell">
            <label class="dc-sr-only" for="dc-ai-model-select">AI Model</label>
            <select
              id="dc-ai-model-select"
              class="dc-ai-select dc-ai-model-select"
              [value]="ai.activeModel()"
              (change)="onModelChange($event)"
            >
              @for (entry of ai.availableModelEntriesForActiveProvider(); track entry.id) {
                <option [value]="entry.id">{{ formatModelOptionLabel(entry) }}</option>
              }
            </select>
            <button
              type="button"
              class="dc-ai-icon-btn"
              aria-label="Refresh provider models"
              [title]="modelsRefreshTooltip()"
              [disabled]="ai.modelsLoading()"
              (click)="ai.refreshModelsForActiveProvider()"
            >
              <dc-icon name="refresh" [size]="12" />
            </button>
          </div>
        </div>

        <div class="dc-ai-options-row" role="group" aria-label="Chat model options">
          @if (ai.activeModelSupportsThinking()) {
            <label class="dc-sr-only" for="dc-ai-thinking-select">Thinking effort</label>
            <select
              id="dc-ai-thinking-select"
              class="dc-ai-select dc-ai-select-compact"
              [value]="ai.effectiveThinkingConfig()?.effort ?? 'off'"
              [title]="
                ai.activeModelRequiresThinking()
                  ? 'Adaptive/reasoning thinking is always enabled on this model'
                  : 'Configure extended / adaptive thinking effort'
              "
              (change)="onThinkingEffortChange($event)"
            >
              @if (!ai.activeModelRequiresThinking()) {
                <option value="off">Thinking: Off</option>
              }
              @for (effort of selectableThinkingEfforts(); track effort) {
                <option [value]="effort">Thinking: {{ formatThinkingEffortLabel(effort) }}</option>
              }
            </select>
          }

          @if (ai.activeProviderSupportsReadTools()) {
            <label
              class="dc-ai-check"
              title="Allow read-only workspace tools (read_file, search_workspace, list_symbols)"
            >
              <input
                type="checkbox"
                [checked]="ai.enableReadTools()"
                (change)="onReadToolsToggle($event)"
              />
              <span>Read Tools</span>
            </label>
          }

          <button
            type="button"
            class="dc-ai-mini-btn"
            [class.active]="systemPromptDrawerOpen() || ai.customSystemPrompt().trim().length > 0"
            [attr.aria-expanded]="systemPromptDrawerOpen()"
            aria-controls="dc-ai-system-prompt-drawer"
            (click)="toggleSystemPromptDrawer()"
          >
            System Prompt{{ ai.customSystemPrompt().trim().length > 0 ? ' *' : '' }}
          </button>
        </div>

        @if (systemPromptDrawerOpen()) {
          <div id="dc-ai-system-prompt-drawer" class="dc-ai-system-prompt-drawer">
            <div class="dc-ai-connect-head">
              <label for="dc-ai-system-prompt-input" class="dc-ai-bar-label">
                Custom System Prompt (appended to workspace rules)
              </label>
              @if (ai.customSystemPrompt().trim().length > 0) {
                <button type="button" class="dc-ai-mini-btn" (click)="ai.setCustomSystemPrompt('')">
                  Reset
                </button>
              }
            </div>
            <textarea
              id="dc-ai-system-prompt-input"
              class="dc-ai-textarea dc-ai-system-textarea"
              rows="3"
              placeholder="Optional instructions for this chat (workspace AGENTS.md / CLAUDE.md / GEMINI.md rules are loaded automatically)..."
              [value]="ai.customSystemPrompt()"
              (input)="onSystemPromptInput($event)"
            ></textarea>
          </div>
        }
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
        <button
          type="button"
          class="dc-ai-mini-btn"
          [class.active]="historySearchOpen()"
          aria-label="Search persisted chat history"
          data-testid="chat-history-toggle"
          (click)="toggleHistorySearch()"
        >
          History ({{ ai.savedChatSummaries().length }})
        </button>
      </div>

      @if (historySearchOpen()) {
        <div class="dc-ai-history-drawer" data-testid="chat-history-drawer">
          <input
            type="search"
            class="dc-ai-input"
            placeholder="Search saved project chats (FTS5)..."
            aria-label="Search saved chat sessions"
            data-testid="chat-history-search-input"
            [value]="historySearchQuery()"
            (input)="onHistorySearchInput($event)"
          />
          @if (historySearchQuery().trim().length > 0) {
            <div class="dc-ai-history-list">
              @for (hit of ai.chatSearchHits(); track hit.sessionId + ':' + hit.messageId) {
                <button
                  type="button"
                  class="dc-ai-history-item"
                  (click)="openSavedSession(hit.sessionId)"
                >
                  <strong>{{ hit.sessionTitle }}</strong>
                  <span class="dc-ai-muted">{{ hit.snippet }}</span>
                </button>
              }
              @if (ai.chatSearchHits().length === 0) {
                <span class="dc-ai-muted">No matching saved chats.</span>
              }
            </div>
          } @else {
            <div class="dc-ai-history-list">
              @for (s of ai.savedChatSummaries(); track s.id) {
                <div class="dc-ai-history-row">
                  <button
                    type="button"
                    class="dc-ai-history-item"
                    data-testid="saved-chat-item"
                    (click)="openSavedSession(s.id)"
                  >
                    <strong>{{ s.title }}</strong>
                    <span class="dc-ai-muted">{{ s.messageCount }} msgs · {{ s.preview }}</span>
                  </button>
                  <button
                    type="button"
                    class="dc-ai-chip-remove"
                    [attr.aria-label]="'Delete saved session ' + s.title"
                    (click)="ai.deletePersistedChatSession(s.id)"
                  >
                    <dc-icon name="trash" [size]="11" />
                  </button>
                </div>
              }
              @if (ai.savedChatSummaries().length === 0) {
                <span class="dc-ai-muted">No saved chat sessions for this project yet.</span>
              }
            </div>
          }
        </div>
      }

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
            {{ formattedContextTokens() }}, {{ formattedContextBytes() }})
          </span>
          <div class="dc-ai-context-add-group">
            <button
              type="button"
              class="dc-ai-mini-btn"
              data-testid="chat-open-mention-picker"
              (click)="openMentionPickerManual()"
            >
              + &#64;mention
            </button>
            <button type="button" class="dc-ai-mini-btn" (click)="attachActiveFile()">
              + &#64;file
            </button>
            <button type="button" class="dc-ai-mini-btn" (click)="attachGitDiff()">
              + &#64;git-diff
            </button>
            <button
              type="button"
              class="dc-ai-mini-btn"
              [class.active]="contextDrawerOpen() && contextDrawerTab() === 'rules'"
              data-testid="chat-active-rules-btn"
              (click)="toggleContextDrawer('rules')"
            >
              Active Rules ({{ ai.activeRulesReport().rules.length }})
            </button>
            <button
              type="button"
              class="dc-ai-mini-btn"
              [class.active]="contextDrawerOpen() && contextDrawerTab() === 'memory'"
              data-testid="chat-memory-btn"
              (click)="toggleContextDrawer('memory')"
            >
              Memory ({{ ai.projectMemories().length }})
            </button>
          </div>
        </div>

        <div class="dc-ai-chips" role="list" aria-label="Context chips">
          @for (item of ai.contextItems(); track item.id) {
            <div
              class="dc-ai-chip"
              [class.excluded]="!item.included"
              [class.truncated]="item.truncated"
              role="listitem"
              data-testid="context-chip"
            >
              <button
                type="button"
                class="dc-ai-chip-toggle"
                [attr.aria-pressed]="item.included"
                [title]="
                  item.truncated && item.truncationNotice
                    ? item.truncationNotice
                    : item.included
                      ? 'Click to exclude from prompt'
                      : 'Click to include in prompt'
                "
                (click)="ai.toggleContextItem(item.id)"
              >
                <span class="dc-ai-chip-label">{{ item.label }}</span>
                <span class="dc-ai-chip-size" data-testid="context-chip-tokens">{{
                  formatItemTokens(item)
                }}</span>
                @if (item.truncated) {
                  <span class="dc-ai-chip-trunc" title="Truncated with visible notice">trunc</span>
                }
              </button>
              <button
                type="button"
                class="dc-ai-chip-inspect"
                data-testid="context-chip-inspect"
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
              >Type &#64; to attach files, symbols, git diff, problems, terminal, URLs, images, or
              drop items here.</span
            >
          }
        </div>

        @if (inspectedContext(); as inspected) {
          <div
            class="dc-ai-context-preview"
            role="region"
            aria-label="Context payload preview"
            data-testid="context-chip-preview"
          >
            <div class="dc-ai-preview-head">
              <strong>{{ inspected.label }}</strong>
              <span class="dc-ai-muted">
                {{ inspected.path ?? inspected.kind }} · {{ formatItemTokens(inspected) }} ({{
                  formatBytes(inspected.byteLen)
                }})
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
            @if (inspected.truncated && inspected.truncationNotice) {
              <div class="dc-ai-trunc-banner" role="status">
                {{ inspected.truncationNotice }}
              </div>
            }
            @if (inspected.kind === 'image' && inspected.imageBase64 && inspected.mimeType) {
              <img
                class="dc-ai-preview-img"
                [src]="'data:' + inspected.mimeType + ';base64,' + inspected.imageBase64"
                [alt]="inspected.label"
              />
            }
            <pre class="dc-ai-preview-code">{{ inspected.content }}</pre>
          </div>
        }
      </section>

      @if (contextDrawerOpen()) {
        <dc-context-rules-memory-drawer
          [initialTab]="contextDrawerTab()"
          [referencedPaths]="activeReferencedPaths()"
          (closed)="contextDrawerOpen.set(false)"
        />
      }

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

      <!-- Error / Status / Setup Onboarding / Connect Keychain & Claude Login -->
      @if (ai.activeProviderNeedsSetup()) {
        <div class="dc-ai-setup-banner" role="status" aria-live="polite">
          <div class="dc-ai-setup-copy">
            <strong>Connect Claude, OpenAI, Gemini or Local Ollama</strong>
            <span class="dc-ai-muted">
              @if (ai.activeProvider(); as provider) {
                @if (provider.kind === 'claudeCodeCli') {
                  Sign in with your Claude account in the browser (token is managed and refreshed
                  automatically by Claude Code), or switch to an API key / Local Ollama.
                } @else {
                  Sign in with Claude Code in the browser, store an API key in OS Keychain (<code>{{
                    provider.apiKeyEnvVar ?? 'API_KEY'
                  }}</code
                  >), or switch to Local Ollama.
                }
              } @else {
                Sign in with Claude Code in the browser, store an API key in OS Keychain, or launch
                a CLI agent in Terminal.
              }
            </span>
          </div>
          <div class="dc-ai-setup-actions">
            @if (ai.claudeCodeInstalled()) {
              @if (ai.claudeCodeLoggedIn()) {
                <button
                  type="button"
                  class="dc-ai-mini-btn primary"
                  (click)="ai.selectClaudeCodeCli()"
                >
                  Use Claude Code (Connected)
                </button>
              } @else if (ai.claudeAuthBusy()) {
                <button
                  type="button"
                  class="dc-ai-mini-btn"
                  (click)="ai.cancelClaudeBrowserLogin()"
                >
                  Cancel Browser Login
                </button>
              } @else {
                <button
                  type="button"
                  class="dc-ai-mini-btn primary"
                  (click)="startClaudeBrowserLogin('claudeAi')"
                >
                  Sign in with Claude (Browser)
                </button>
              }
            }
            @if (ai.activeProvider()?.apiKeyEnvVar) {
              <button type="button" class="dc-ai-mini-btn" (click)="openConnectDrawer()">
                Connect API Key
              </button>
            }
            <button type="button" class="dc-ai-mini-btn" (click)="ai.selectLocalOllama()">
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

      @if (connectDrawerOpen() && ai.activeProvider(); as activeProv) {
        <section
          id="dc-ai-connect-drawer"
          class="dc-ai-connect-drawer"
          aria-label="Provider authentication and OS keychain"
        >
          <div class="dc-ai-connect-head">
            <strong>{{ activeProv.label }} Connection</strong>
            <button
              type="button"
              class="dc-ai-mini-btn"
              aria-label="Close connection settings"
              (click)="connectDrawerOpen.set(false)"
            >
              Close
            </button>
          </div>

          @if (activeProv.kind === 'claudeCodeCli') {
            <p class="dc-ai-muted">
              @if (ai.claudeCodeLoggedIn()) {
                Signed in via Claude Code{{
                  ai.claudeAuthStatus()?.accountLabel
                    ? ' (' + ai.claudeAuthStatus()?.accountLabel + ')'
                    : ''
                }}{{
                  ai.claudeAuthStatus()?.subscription
                    ? ' - ' + ai.claudeAuthStatus()?.subscription
                    : ''
                }}. Tokens are stored and refreshed automatically by Claude Code.
              } @else if (ai.claudeCodeInstalled()) {
                Click below to open your browser and sign in to your Claude account. Dev Commander
                streams responses directly through the authenticated Claude Code CLI.
              } @else {
                Claude Code CLI (<code>claude</code>) was not detected on PATH. Install it first or
                switch to an API Key provider.
              }
            </p>
            <div class="dc-ai-connect-actions">
              @if (ai.claudeAuthBusy()) {
                <button
                  type="button"
                  class="dc-ai-mini-btn"
                  (click)="ai.cancelClaudeBrowserLogin()"
                >
                  Cancel Browser Login
                </button>
              } @else if (ai.claudeCodeLoggedIn()) {
                <button type="button" class="dc-ai-mini-btn" (click)="ai.refreshClaudeAuthStatus()">
                  Refresh Status
                </button>
                <button type="button" class="dc-ai-mini-btn" (click)="ai.signOutClaude()">
                  Sign Out
                </button>
              } @else if (ai.claudeCodeInstalled()) {
                <button
                  type="button"
                  class="dc-ai-mini-btn primary"
                  (click)="startClaudeBrowserLogin('claudeAi')"
                >
                  Sign in with Claude (Browser)
                </button>
                <button
                  type="button"
                  class="dc-ai-mini-btn"
                  (click)="startClaudeBrowserLogin('console')"
                >
                  Sign in (Console Billing)
                </button>
              } @else {
                <button
                  type="button"
                  class="dc-ai-mini-btn primary"
                  (click)="openProviderConsole('https://claude.ai/code')"
                >
                  Install Claude Code
                </button>
              }
            </div>
          } @else if (activeProv.apiKeyEnvVar) {
            <p class="dc-ai-muted">
              Save your API key once in your OS Keychain (macOS Keychain / Windows Credential
              Manager / Linux Secret Service) or set <code>{{ activeProv.apiKeyEnvVar }}</code>.
              Keys are never written to project or config files.
            </p>
            <form class="dc-ai-key-form" (submit)="submitApiKey($event, activeProv.id)">
              <label class="dc-sr-only" for="dc-ai-key-input"
                >API Key for {{ activeProv.label }}</label
              >
              <div class="dc-ai-key-input-row">
                <input
                  id="dc-ai-key-input"
                  class="dc-ai-input"
                  [type]="apiKeyVisible() ? 'text' : 'password'"
                  autocomplete="off"
                  spellcheck="false"
                  [placeholder]="'Paste ' + activeProv.apiKeyEnvVar + '...'"
                  [value]="draftApiKey()"
                  (input)="onApiKeyInput($event)"
                />
                <button
                  type="button"
                  class="dc-ai-mini-btn"
                  (click)="apiKeyVisible.set(!apiKeyVisible())"
                >
                  {{ apiKeyVisible() ? 'Hide' : 'Show' }}
                </button>
              </div>
              <div class="dc-ai-connect-actions">
                <button
                  type="submit"
                  class="dc-ai-mini-btn primary"
                  [disabled]="draftApiKey().trim().length === 0 || ai.keychainBusy()"
                >
                  {{ ai.keychainBusy() ? 'Saving...' : 'Save to Keychain' }}
                </button>
                @if (consoleUrlForActiveProvider(); as consoleUrl) {
                  <button
                    type="button"
                    class="dc-ai-mini-btn"
                    (click)="openProviderConsole(consoleUrl)"
                  >
                    Open Console in Browser
                  </button>
                }
                @if (ai.activeProviderHasStoredKey()) {
                  <button
                    type="button"
                    class="dc-ai-mini-btn"
                    [disabled]="ai.keychainBusy()"
                    (click)="removeStoredApiKey(activeProv.id)"
                  >
                    Remove Keychain Key
                  </button>
                }
              </div>
            </form>
          } @else {
            <p class="dc-ai-muted">
              Local OpenAI-compatible endpoint (<code>{{ activeProv.baseUrl }}</code
              >) does not require an API key.
            </p>
          }
        </section>
      }

      @if (ai.statusMessage(); as infoMsg) {
        <div class="dc-ai-status-banner" role="status" aria-live="polite">{{ infoMsg }}</div>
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
              @if (
                msg.role === 'assistant' &&
                (msg.thinkingText || (msg.redactedThinkingCount ?? 0) > 0)
              ) {
                <details class="dc-ai-thinking">
                  <summary class="dc-ai-thinking-summary">
                    Thinking
                    @if ((msg.redactedThinkingCount ?? 0) > 0) {
                      ({{ msg.redactedThinkingCount }} redacted)
                    }
                  </summary>
                  @if (msg.thinkingText) {
                    <pre class="dc-ai-thinking-body">{{ msg.thinkingText }}</pre>
                  } @else {
                    <p class="dc-ai-muted">
                      Encrypted redacted thinking blocks are preserved verbatim for follow-up turns.
                    </p>
                  }
                </details>
              }

              @if (msg.role === 'assistant' && msg.toolEvents && msg.toolEvents.length > 0) {
                <div class="dc-ai-tool-events" aria-label="Workspace tool executions">
                  @for (toolEv of msg.toolEvents; track toolEv.callId) {
                    <div class="dc-ai-tool-pill" [attr.data-status]="toolEv.status">
                      <code class="dc-ai-tool-name">{{ toolEv.toolName }}</code>
                      <span class="dc-ai-tool-summary">{{ toolEv.summary }}</span>
                    </div>
                  }
                </div>
              }

              @for (seg of segmentsFor(msg.content); track $index) {
                @if (seg.kind === 'text') {
                  @if (msg.role === 'assistant') {
                    <div
                      class="dc-ai-markdown"
                      [dcSafeHtml]="renderMarkdownHtml(seg.text)"
                      (click)="onMarkdownClick($event)"
                    ></div>
                  } @else {
                    <p class="dc-ai-text-block">{{ seg.text }}</p>
                  }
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
            <div class="dc-ai-mcp-controls">
              <button
                type="button"
                class="dc-ai-mini-btn"
                id="dc-mcp-scan-imports-btn"
                (click)="scanExternalImports()"
              >
                Import Claude/Cursor
              </button>
              <button
                type="button"
                class="dc-ai-mini-btn"
                id="dc-mcp-add-server-toggle"
                (click)="toggleAddMcpForm()"
              >
                {{ addMcpFormOpen() ? 'Cancel' : '+ Add Server' }}
              </button>
            </div>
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
              <label class="dc-sr-only" for="dc-mcp-transport">Transport</label>
              <select
                id="dc-mcp-transport"
                class="dc-ai-select"
                [value]="newMcpTransport()"
                (change)="onMcpTransportChange($event)"
              >
                <option value="stdio">Stdio (local process)</option>
                <option value="streamableHttp">Streamable HTTP (remote / loopback)</option>
              </select>
              @if (newMcpTransport() === 'stdio') {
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
                  placeholder="Space-separated args (use \${ENV_VAR}, never raw keys)"
                  [value]="newMcpArgs()"
                  (input)="onMcpField('args', $event)"
                />
              } @else {
                <label class="dc-sr-only" for="dc-mcp-url">Server URL</label>
                <input
                  id="dc-mcp-url"
                  type="url"
                  class="dc-ai-input"
                  placeholder="https://mcp.example.com/mcp or http://127.0.0.1:PORT/mcp"
                  [value]="newMcpUrl()"
                  (input)="onMcpField('url', $event)"
                />
                <label class="dc-sr-only" for="dc-mcp-auth">Authentication</label>
                <select
                  id="dc-mcp-auth"
                  class="dc-ai-select"
                  [value]="newMcpAuthKind()"
                  (change)="onMcpAuthChange($event)"
                >
                  <option value="none">No Auth / Custom Headers</option>
                  <option value="bearer">Bearer Token (from Env/Keychain)</option>
                  <option value="oAuth2">OAuth 2.1 + PKCE (Browser Flow)</option>
                </select>
                @if (newMcpAuthKind() === 'bearer') {
                  <label class="dc-sr-only" for="dc-mcp-bearer-env">Bearer Env Var</label>
                  <input
                    id="dc-mcp-bearer-env"
                    type="text"
                    class="dc-ai-input"
                    placeholder="Env var or Keychain name (e.g. GITHUB_MCP_TOKEN)"
                    [value]="newMcpBearerEnv()"
                    (input)="onMcpField('bearerEnv', $event)"
                  />
                }
                <label class="dc-sr-only" for="dc-mcp-headers">Custom Headers</label>
                <input
                  id="dc-mcp-headers"
                  type="text"
                  class="dc-ai-input"
                  placeholder="Headers: X-Custom: value; X-Token: \${MY_TOKEN}"
                  [value]="newMcpHeaders()"
                  (input)="onMcpField('headers', $event)"
                />
              }
              <button type="submit" id="dc-mcp-save-server-btn" class="dc-ai-btn-primary">
                Save Server
              </button>
            </form>
          }

          @if (ai.externalMcpImports().length > 0) {
            <div class="dc-ai-mcp-import-box" id="dc-mcp-import-preview">
              <div class="dc-ai-mcp-title-line">
                <strong>Import Preview ({{ ai.externalMcpImports().length }})</strong>
                <button
                  type="button"
                  class="dc-ai-mini-btn primary"
                  (click)="confirmExternalImports()"
                >
                  Import Selected
                </button>
              </div>
              @for (cand of ai.externalMcpImports(); track cand.config.id) {
                <div class="dc-ai-mcp-row">
                  <span>
                    <strong>{{ cand.config.name }}</strong>
                    <span class="dc-ai-muted"> ({{ cand.source }})</span>
                  </span>
                  <code class="dc-ai-mcp-cmd">
                    {{ cand.config.url || cand.config.command + ' ' + cand.config.args.join(' ') }}
                  </code>
                </div>
              }
            </div>
          }

          @if (ai.projectMcpServers().length > 0) {
            <div class="dc-ai-mcp-list" id="dc-mcp-project-servers">
              <span class="dc-ai-bar-label">
                Project MCP Servers (.mcp.json / .vscode/mcp.json)
              </span>
              @for (entry of ai.projectMcpServers(); track entry.config.id) {
                @let pStatus = ai.mcpStatusFor(entry.config.id);
                @let pPrompts = ai.mcpPromptsByServer()[entry.config.id] ?? [];
                @let pResources = ai.mcpResourcesByServer()[entry.config.id] ?? [];
                <div class="dc-ai-mcp-row">
                  <div class="dc-ai-mcp-info">
                    <div class="dc-ai-mcp-title-line">
                      <strong>{{ entry.config.name }}</strong>
                      <span class="dc-ai-muted">({{ entry.sourceFile }})</span>
                      <span
                        class="dc-ai-mcp-health"
                        [attr.data-health]="pStatus?.health ?? 'stopped'"
                      >
                        {{ pStatus?.health ?? (entry.approved ? 'approved' : 'needs approval') }}
                        @if (pStatus && pStatus.health === 'running') {
                          ({{ pStatus.toolCount }} tools, {{ pStatus.promptCount ?? 0 }} prompts,
                          {{ pStatus.resourceCount }} res)
                        }
                      </span>
                    </div>
                    <code class="dc-ai-mcp-cmd">
                      {{
                        entry.config.url || entry.config.command + ' ' + entry.config.args.join(' ')
                      }}
                    </code>
                  </div>
                  <div class="dc-ai-mcp-controls">
                    @if (!entry.workspaceTrusted) {
                      <span class="dc-ai-muted">Blocked in Restricted Mode</span>
                    } @else if (!entry.approved) {
                      <button
                        type="button"
                        class="dc-ai-mini-btn primary"
                        (click)="ai.approveProjectMcpServer(entry)"
                      >
                        Approve Server
                      </button>
                    } @else if (pStatus?.health === 'running') {
                      <button
                        type="button"
                        class="dc-ai-mini-btn"
                        (click)="ai.stopMcpServer(entry.config.id)"
                      >
                        Stop
                      </button>
                    } @else {
                      <button
                        type="button"
                        class="dc-ai-mini-btn primary"
                        (click)="ai.startMcpServer(entry.config.id)"
                      >
                        Start
                      </button>
                    }
                    @if (
                      entry.workspaceTrusted && entry.approved && entry.config.authKind === 'oAuth2'
                    ) {
                      <button
                        type="button"
                        class="dc-ai-mini-btn"
                        (click)="connectMcpOAuth(entry.config.id)"
                      >
                        {{ pStatus?.oauthAuthenticated ? 'Reconnect OAuth' : 'Connect OAuth' }}
                      </button>
                      @if (pStatus?.oauthAuthenticated) {
                        <button
                          type="button"
                          class="dc-ai-mini-btn"
                          (click)="ai.logoutMcpOAuth(entry.config.id)"
                        >
                          Sign Out
                        </button>
                      }
                    }
                  </div>
                  @if (pResources.length > 0) {
                    <div class="dc-ai-mcp-controls">
                      <span class="dc-ai-muted">Resources:</span>
                      @for (res of pResources; track res.uri) {
                        <button
                          type="button"
                          class="dc-ai-mini-btn"
                          [title]="res.uri"
                          (click)="attachMcpResource(entry.config.id, res.uri, res.name)"
                        >
                          + {{ res.name }}
                        </button>
                      }
                    </div>
                  }
                  @if (pPrompts.length > 0) {
                    <div class="dc-ai-mcp-controls">
                      <span class="dc-ai-muted">Prompts:</span>
                      @for (pr of pPrompts; track pr.name) {
                        <button
                          type="button"
                          class="dc-ai-mini-btn"
                          [title]="pr.description ?? pr.name"
                          (click)="applyMcpPromptSlash(pr)"
                        >
                          /{{ pr.name }}
                        </button>
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }

          <div class="dc-ai-mcp-list">
            @for (srv of ai.mcpServers(); track srv.id) {
              @let status = ai.mcpStatusFor(srv.id);
              @let srvPrompts = ai.mcpPromptsByServer()[srv.id] ?? [];
              @let srvResources = ai.mcpResourcesByServer()[srv.id] ?? [];
              <div class="dc-ai-mcp-row" [attr.data-mcp-server-id]="srv.id">
                <div class="dc-ai-mcp-info">
                  <div class="dc-ai-mcp-title-line">
                    <strong>{{ srv.name }}</strong>
                    <span class="dc-ai-mcp-health" [attr.data-health]="status?.health ?? 'stopped'">
                      {{ status?.health ?? 'stopped' }}
                      @if (status && status.health === 'running') {
                        ({{ status.toolCount }} tools, {{ status.promptCount ?? 0 }} prompts,
                        {{ status.resourceCount }} res)
                      }
                    </span>
                    @if (status?.protocolVersion; as pv) {
                      <span class="dc-ai-muted">v{{ pv }}</span>
                    }
                  </div>
                  <code class="dc-ai-mcp-cmd">
                    {{
                      (srv.transport === 'sse' || srv.transport === 'streamableHttp') && srv.url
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
                  @if (srv.authKind === 'oAuth2') {
                    <button type="button" class="dc-ai-mini-btn" (click)="connectMcpOAuth(srv.id)">
                      {{ status?.oauthAuthenticated ? 'Reconnect OAuth' : 'Connect OAuth' }}
                    </button>
                    @if (status?.oauthAuthenticated) {
                      <button
                        type="button"
                        class="dc-ai-mini-btn"
                        (click)="ai.logoutMcpOAuth(srv.id)"
                      >
                        Sign Out
                      </button>
                    }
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
                @if (srvResources.length > 0) {
                  <div class="dc-ai-mcp-controls">
                    <span class="dc-ai-muted">Resources:</span>
                    @for (res of srvResources; track res.uri) {
                      <button
                        type="button"
                        class="dc-ai-mini-btn"
                        [title]="res.uri"
                        (click)="attachMcpResource(srv.id, res.uri, res.name)"
                      >
                        + {{ res.name }}
                      </button>
                    }
                  </div>
                }
                @if (srvPrompts.length > 0) {
                  <div class="dc-ai-mcp-controls">
                    <span class="dc-ai-muted">Prompts:</span>
                    @for (pr of srvPrompts; track pr.name) {
                      <button
                        type="button"
                        class="dc-ai-mini-btn"
                        [title]="pr.description ?? pr.name"
                        (click)="applyMcpPromptSlash(pr)"
                      >
                        /{{ pr.name }}
                      </button>
                    }
                  </div>
                }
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

      <!-- Prompt Composer (supports @-mentions, Drag-and-Drop, and Image Paste) -->
      <form
        class="dc-ai-composer"
        [class.drag-over]="composerDragOver()"
        (submit)="submitPrompt($event)"
        (dragover)="onComposerDragOver($event)"
        (dragleave)="onComposerDragLeave()"
        (drop)="onComposerDrop($event)"
      >
        <dc-mention-picker
          [open]="mentionPickerOpen()"
          [query]="mentionQuery()"
          listboxId="dc-ai-mention-listbox"
          [activeSelectionText]="activeSelection()"
          [activeFilePath]="activeFilePath()"
          (mentionResolved)="onMentionPicked($event)"
          (closed)="closeMentionPicker()"
        />
        @if (matchingSlashPrompts().length > 0) {
          <div
            id="dc-ai-slash-menu"
            class="dc-ai-slash-menu"
            role="listbox"
            aria-label="MCP Prompt Slash Commands"
          >
            @for (pr of matchingSlashPrompts(); track pr.serverId + ':' + pr.name) {
              <button
                type="button"
                role="option"
                class="dc-ai-slash-item"
                [attr.data-mcp-prompt]="pr.name"
                (click)="applyMcpPromptSlash(pr)"
              >
                <code>/mcp:{{ pr.serverId }}:{{ pr.name }}</code>
                <span class="dc-ai-muted">{{ pr.description ?? pr.title ?? 'MCP prompt' }}</span>
              </button>
            }
          </div>
        }
        <label class="dc-sr-only" for="dc-ai-prompt-input">Ask AI Assistant</label>
        <textarea
          id="dc-ai-prompt-input"
          class="dc-ai-textarea"
          rows="2"
          placeholder="Type @ to mention files/symbols/git/problems/terminal/URLs, drop items or paste image... (Cmd+Enter to send)"
          role="combobox"
          aria-autocomplete="list"
          [attr.aria-expanded]="mentionPickerOpen()"
          [attr.aria-controls]="mentionPickerOpen() ? 'dc-ai-mention-listbox' : null"
          [attr.aria-activedescendant]="mentionPickerRef()?.activeOptionId() ?? null"
          [value]="draftPrompt()"
          (input)="onPromptInput($event)"
          (keydown)="onPromptKeydown($event)"
          (paste)="onComposerPaste($event)"
        ></textarea>

        <div class="dc-ai-composer-footer">
          <span class="dc-ai-muted dc-ai-usage-summary">
            @if (copyFeedback(); as copied) {
              {{ copied }}
            } @else if (formattedUsageSummary(); as usageText) {
              {{ usageText }}
            } @else if (ai.statusMessage(); as status) {
              {{ status }}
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
      overflow-x: hidden;
      overflow-y: auto;
    }

    .dc-ai-header {
      display: flex;
      flex-direction: column;
      gap: 5px;
      padding: 6px 10px;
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
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 2px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      cursor: pointer;
    }

    .dc-ai-key-badge.connected {
      border-color: var(--dc-success);
      color: var(--dc-text);
    }

    .dc-ai-key-badge.active {
      border-color: var(--dc-accent);
      color: var(--dc-accent);
    }

    .dc-ai-connect-drawer {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 8px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      flex-shrink: 0;
    }

    .dc-ai-connect-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      font-size: 11px;
    }

    .dc-ai-key-form {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-ai-key-input-row {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-ai-key-input-row .dc-ai-input {
      flex: 1 1 auto;
      min-width: 0;
    }

    .dc-ai-connect-actions {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
    }

    .dc-ai-status-banner {
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-accent);
      color: var(--dc-text);
      font-size: 11px;
      flex-shrink: 0;
    }

    .dc-ai-provider-row {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      gap: 6px;
    }

    .dc-ai-model-cell {
      display: flex;
      align-items: center;
      gap: 4px;
      min-width: 0;
    }

    .dc-ai-model-select {
      flex: 1 1 auto;
      min-width: 0;
    }

    .dc-ai-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 24px;
      height: 24px;
      padding: 0;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      cursor: pointer;
      flex-shrink: 0;
    }

    .dc-ai-icon-btn:disabled {
      opacity: 0.5;
      cursor: wait;
    }

    .dc-ai-options-row {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 6px;
    }

    .dc-ai-select-compact {
      height: 22px;
      font-size: 11px;
    }

    .dc-ai-system-prompt-drawer {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding-top: 4px;
    }

    .dc-ai-system-textarea {
      min-height: 48px;
      font-size: 11px;
    }

    .dc-ai-mini-btn.active {
      border-color: var(--dc-accent);
      color: var(--dc-accent);
    }

    .dc-ai-thinking {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      padding: 4px 8px;
    }

    .dc-ai-thinking-summary {
      cursor: pointer;
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
      user-select: none;
    }

    .dc-ai-thinking-summary:focus-visible,
    .dc-ai-icon-btn:focus-visible,
    .dc-ai-select:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 1px;
    }

    .dc-ai-thinking-body {
      margin: 6px 0 2px;
      max-height: 180px;
      overflow: auto;
      white-space: pre-wrap;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      line-height: 1.4;
    }

    .dc-ai-tool-events {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-ai-tool-pill {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 3px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 11px;
    }

    .dc-ai-tool-pill[data-status='running'] {
      border-color: var(--dc-accent);
    }

    .dc-ai-tool-pill[data-status='completed'] {
      border-color: var(--dc-success);
    }

    .dc-ai-tool-pill[data-status='error'] {
      border-color: var(--dc-danger);
    }

    .dc-ai-tool-name {
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text);
      flex-shrink: 0;
    }

    .dc-ai-tool-summary {
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-ai-usage-summary {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      min-width: 0;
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
      gap: 5px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-top: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-ai-textarea {
      width: 100%;
      box-sizing: border-box;
      resize: vertical;
      min-height: 38px;
      padding: 5px 8px;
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

    .dc-ai-mcp-import-box {
      display: flex;
      flex-direction: column;
      gap: 4px;
      padding: 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-accent);
      background: var(--dc-bg-surface);
    }

    .dc-ai-slash-menu {
      display: flex;
      flex-direction: column;
      gap: 2px;
      padding: 4px;
      max-height: 140px;
      overflow-y: auto;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-elevated);
    }

    .dc-ai-slash-item {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 4px 6px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: 11px;
      text-align: left;
      cursor: pointer;
    }

    .dc-ai-slash-item:hover,
    .dc-ai-slash-item:focus-visible {
      background: var(--dc-bg-selected);
    }

    .dc-ai-composer.drag-over {
      outline: 2px dashed var(--dc-accent);
      outline-offset: -2px;
      background: var(--dc-bg-surface-alt);
    }

    .dc-ai-chip.truncated {
      border-color: var(--dc-warning);
    }

    .dc-ai-chip-trunc {
      padding: 0 4px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-warning);
      color: var(--dc-bg-editor);
      font-size: 9.5px;
      font-weight: 700;
    }

    .dc-ai-trunc-banner {
      padding: 4px 8px;
      margin-bottom: 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-warning);
      color: var(--dc-warning);
      font-size: 11px;
    }

    .dc-ai-preview-img {
      max-width: 100%;
      max-height: 140px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      margin-bottom: 6px;
      object-fit: contain;
    }

    .dc-ai-history-drawer {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      max-height: 180px;
      overflow-y: auto;
    }

    .dc-ai-history-list {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-ai-history-row {
      display: flex;
      align-items: center;
      gap: 4px;
    }

    .dc-ai-history-item {
      flex: 1;
      display: flex;
      flex-direction: column;
      gap: 2px;
      padding: 4px 6px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-editor);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      text-align: left;
      cursor: pointer;
    }

    .dc-ai-history-item:hover {
      border-color: var(--dc-accent);
    }
  `,
})
export class AiAssistantPanelComponent {
  protected readonly ai = inject(AiAssistantService);
  protected readonly mentionPickerRef = viewChild(MentionPickerComponent);

  readonly workspaceRoot = input<string>('/workspace/dev-commander');
  readonly activeFilePath = input<string | null>(null);
  readonly activeSelection = input<string>('');
  readonly activeDiagnostic = input<string | null>(null);
  readonly openTabPaths = input<readonly string[]>([]);

  readonly launchCliAgent = output<CliAgentLaunchRequest>();
  readonly insertCodeAtCaret = output<string>();
  readonly applyCodeViaDiff = output<AiCodeApplyRequest>();
  readonly commitMessageGenerated = output<string>();
  readonly openExternalUrl = output<string>();

  protected readonly quickActions = QUICK_ACTIONS;
  protected readonly draftPrompt = signal<string>('');
  protected readonly inspectedContextId = signal<string | null>(null);
  protected readonly mcpDrawerOpen = signal<boolean>(false);
  protected readonly connectDrawerOpen = signal<boolean>(false);
  protected readonly systemPromptDrawerOpen = signal<boolean>(false);
  protected readonly draftApiKey = signal<string>('');
  protected readonly apiKeyVisible = signal<boolean>(false);
  protected readonly addMcpFormOpen = signal<boolean>(false);
  protected readonly newMcpName = signal<string>('');
  protected readonly newMcpTransport = signal<McpTransportKind>('stdio');
  protected readonly newMcpCommand = signal<string>('');
  protected readonly newMcpArgs = signal<string>('');
  protected readonly newMcpUrl = signal<string>('');
  protected readonly newMcpAuthKind = signal<McpAuthKind>('none');
  protected readonly newMcpBearerEnv = signal<string>('');
  protected readonly newMcpHeaders = signal<string>('');
  protected readonly copyFeedback = signal<string | null>(null);
  protected readonly mentionPickerOpen = signal<boolean>(false);
  protected readonly mentionQuery = signal<string>('');
  protected readonly mentionTriggerIndex = signal<number>(-1);
  protected readonly composerDragOver = signal<boolean>(false);
  protected readonly contextDrawerOpen = signal<boolean>(false);
  protected readonly contextDrawerTab = signal<ContextDrawerTab>('rules');
  protected readonly historySearchOpen = signal<boolean>(false);
  protected readonly historySearchQuery = signal<string>('');

  protected readonly formattedContextTokens = computed<string>(() =>
    formatContextTokens(this.ai.totalContextTokens()),
  );

  protected readonly activeReferencedPaths = computed<readonly string[]>(() => {
    const out: string[] = [];
    const active = this.activeFilePath()?.trim();
    if (active) {
      out.push(active);
    }
    for (const item of this.ai.includedContextItems()) {
      if (item.path) {
        out.push(item.path);
      }
    }
    return out;
  });

  protected readonly matchingSlashPrompts = computed<readonly McpPromptInfo[]>(() => {
    const draft = this.draftPrompt().trim();
    if (!draft.startsWith('/')) {
      return [];
    }
    const query = draft.slice(1).toLowerCase();
    const prompts = this.ai.allMcpPrompts();
    if (!query || query === 'mcp' || query === 'mcp:') {
      return prompts.slice(0, 10);
    }
    return prompts
      .filter((p) => {
        const full = `mcp:${p.serverId}:${p.name}`.toLowerCase();
        return full.includes(query) || p.name.toLowerCase().includes(query);
      })
      .slice(0, 10);
  });

  protected readonly consoleUrlForActiveProvider = computed<string | null>(() => {
    const provider = this.ai.activeProvider();
    return provider ? getProviderConsoleUrl(provider.kind) : null;
  });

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

  protected readonly selectableThinkingEfforts = computed<readonly ThinkingEffort[]>(() =>
    this.ai.activeModelAllowedEfforts().filter((effort) => effort !== 'off'),
  );

  protected readonly formattedUsageSummary = computed<string | null>(() => {
    const tokens = this.ai.lastUsageTokens();
    if (tokens === null) {
      return null;
    }
    const parts: string[] = [`Last turn: ${tokens} tokens`];
    const cacheRead = this.ai.lastCacheReadTokens() ?? 0;
    const cacheWrite = this.ai.lastCacheCreationTokens() ?? 0;
    if (cacheRead > 0 || cacheWrite > 0) {
      const cacheBits: string[] = [];
      if (cacheRead > 0) {
        cacheBits.push(`read ${cacheRead}`);
      }
      if (cacheWrite > 0) {
        cacheBits.push(`write ${cacheWrite}`);
      }
      parts.push(`cache ${cacheBits.join(', ')}`);
    }
    const thinkingTokens = this.ai.lastThinkingTokens() ?? 0;
    if (thinkingTokens > 0) {
      parts.push(`thinking ${thinkingTokens}`);
    }
    const costKnown = this.ai.lastCostKnown();
    const costUsd = this.ai.lastEstimatedCostUsd();
    if (costKnown === true && costUsd !== null) {
      parts.push(`$${costUsd < 0.01 ? costUsd.toFixed(4) : costUsd.toFixed(3)}`);
    } else if (costKnown === false) {
      parts.push('Cost unknown');
    }
    return parts.join(' | ');
  });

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

  protected renderMarkdownHtml(text: string): string {
    return renderMarkdownGfm(text).html;
  }

  protected onMarkdownClick(event: MouseEvent): void {
    const target = event.target as HTMLElement | null;
    const anchor = target?.closest<HTMLAnchorElement>('a[href]');
    if (!anchor) {
      return;
    }
    const href = anchor.getAttribute('href')?.trim() ?? '';
    if (/^https?:\/\//i.test(href)) {
      event.preventDefault();
      this.openExternalUrl.emit(href);
    }
  }

  protected onProviderChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.ai.selectProvider(value);
  }

  protected onModelChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.ai.setActiveModel(value);
  }

  protected formatModelOptionLabel(entry: ModelCatalogEntry): string {
    const ctx = entry.contextWindow > 0 ? ` (${formatContextWindow(entry.contextWindow)})` : '';
    const name = entry.displayName && entry.displayName !== entry.id ? entry.displayName : entry.id;
    return `${name}${ctx}`;
  }

  protected modelsRefreshTooltip(): string {
    const discovery = this.ai.activeProviderDiscovery();
    if (!discovery) {
      return 'Refresh available models from provider';
    }
    const source = discovery.fromDiscovery
      ? discovery.fromCache
        ? 'live (cached)'
        : 'live'
      : 'offline catalog';
    return `Models loaded from ${source} (${discovery.models.length}). Click to refresh.`;
  }

  protected formatThinkingEffortLabel(effort: ThinkingEffort): string {
    switch (effort) {
      case 'off':
        return 'Off';
      case 'minimal':
        return 'Minimal';
      case 'low':
        return 'Low';
      case 'medium':
        return 'Medium';
      case 'high':
        return 'High';
      case 'xhigh':
        return 'Extra High';
      case 'max':
        return 'Max';
    }
  }

  protected onThinkingEffortChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as ThinkingEffort;
    this.ai.setThinkingEffort(value);
  }

  protected onReadToolsToggle(event: Event): void {
    this.ai.setEnableReadTools((event.target as HTMLInputElement).checked);
  }

  protected toggleSystemPromptDrawer(): void {
    this.systemPromptDrawerOpen.update((open) => !open);
  }

  protected onSystemPromptInput(event: Event): void {
    this.ai.setCustomSystemPrompt((event.target as HTMLTextAreaElement).value);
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
      this.openMentionPickerManual();
      return;
    }
    void this.ai.resolveAndAttachMention({ kind: 'file', target: path });
  }

  protected attachActiveSymbol(): void {
    const snippet = this.activeSelection().trim();
    if (snippet) {
      void this.ai.resolveAndAttachMention({
        kind: 'selection',
        target: this.activeFilePath(),
        inlinePayload: snippet,
      });
      return;
    }
    this.openMentionPickerManual();
  }

  protected attachGitDiff(): void {
    void this.ai.resolveAndAttachMention({ kind: 'gitDiff', target: 'workingTree' });
  }

  protected formatItemTokens(item: ContextItem): string {
    return formatContextTokens(item.tokenEstimate ?? estimateContextTokens(item.content));
  }

  protected openMentionPickerManual(): void {
    this.mentionQuery.set('');
    this.mentionTriggerIndex.set(-1);
    this.mentionPickerOpen.set(true);
  }

  protected closeMentionPicker(): void {
    this.mentionPickerOpen.set(false);
    this.mentionQuery.set('');
    this.mentionTriggerIndex.set(-1);
  }

  protected toggleContextDrawer(tab: ContextDrawerTab): void {
    if (this.contextDrawerOpen() && this.contextDrawerTab() === tab) {
      this.contextDrawerOpen.set(false);
      return;
    }
    this.contextDrawerTab.set(tab);
    this.contextDrawerOpen.set(true);
    void this.ai.refreshActiveRules(this.activeReferencedPaths());
    void this.ai.refreshProjectMemories();
  }

  protected toggleHistorySearch(): void {
    const next = !this.historySearchOpen();
    this.historySearchOpen.set(next);
    if (next) {
      void this.ai.hydratePersistedChatSessions();
    }
  }

  protected onHistorySearchInput(event: Event): void {
    const q = (event.target as HTMLInputElement).value;
    this.historySearchQuery.set(q);
    void this.ai.searchPersistedChats(q);
  }

  protected async openSavedSession(sessionId: string): Promise<void> {
    await this.ai.openPersistedChatSession(sessionId);
    this.historySearchOpen.set(false);
  }

  protected onMentionPicked(request: ResolveMentionRequest): void {
    const triggerIdx = this.mentionTriggerIndex();
    if (triggerIdx >= 0) {
      const current = this.draftPrompt();
      const before = current.slice(0, triggerIdx).trimEnd();
      this.draftPrompt.set(before ? `${before} ` : '');
    }
    this.closeMentionPicker();
    const enriched: ResolveMentionRequest = {
      ...request,
      inlinePayload:
        request.kind === 'selection' && !request.inlinePayload
          ? this.activeSelection()
          : request.kind === 'openTabs' && !request.inlinePayload && this.openTabPaths().length > 0
            ? this.openTabPaths().join('\n')
            : request.inlinePayload,
      target:
        request.kind === 'selection' && !request.target
          ? (this.activeFilePath() ?? undefined)
          : request.target,
    };
    void this.ai.resolveAndAttachMention(enriched);
  }

  protected onComposerDragOver(event: DragEvent): void {
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'copy';
    }
    this.composerDragOver.set(true);
  }

  protected onComposerDragLeave(): void {
    this.composerDragOver.set(false);
  }

  protected onComposerDrop(event: DragEvent): void {
    event.preventDefault();
    this.composerDragOver.set(false);
    const dt = event.dataTransfer;
    if (!dt) {
      return;
    }
    const dcPayload = parseDragContextPayload(dt.getData(DC_CONTEXT_DRAG_MIME));
    if (dcPayload) {
      void this.ai.attachDroppedContext(dcPayload);
      return;
    }
    if (dt.files && dt.files.length > 0) {
      for (const file of Array.from(dt.files)) {
        if (file.type.startsWith('image/')) {
          this.readAndAttachImageFile(file);
        }
      }
      return;
    }
    const plain = dt.getData('text/plain').trim();
    if (plain && !plain.includes('\n')) {
      void this.ai.resolveAndAttachMention({ kind: 'file', target: plain });
    }
  }

  protected onComposerPaste(event: ClipboardEvent): void {
    const items = event.clipboardData?.items;
    if (!items) {
      return;
    }
    for (const item of Array.from(items)) {
      if (item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) {
          event.preventDefault();
          this.readAndAttachImageFile(file);
        }
      }
    }
  }

  private readAndAttachImageFile(file: File): void {
    const reader = new FileReader();
    reader.onload = () => {
      const dataUrl = typeof reader.result === 'string' ? reader.result : '';
      if (!dataUrl) {
        return;
      }
      void this.ai.resolveAndAttachMention({
        kind: 'image',
        label: `@image:${file.name || 'pasted'}`,
        inlinePayload: dataUrl,
        mimeType: file.type || 'image/png',
      });
    };
    reader.readAsDataURL(file);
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
    const textarea = event.target as HTMLTextAreaElement;
    const val = textarea.value;
    this.draftPrompt.set(val);

    const caret = textarea.selectionStart ?? val.length;
    const prefix = val.slice(0, caret);
    const match = /(?:^|\s)@([^\n]*)$/.exec(prefix);
    if (match) {
      const atIdx = prefix.lastIndexOf('@');
      this.mentionTriggerIndex.set(atIdx);
      this.mentionQuery.set(match[1] ?? '');
      this.mentionPickerOpen.set(true);
    } else if (this.mentionTriggerIndex() >= 0) {
      this.closeMentionPicker();
    }
  }

  protected onPromptKeydown(event: KeyboardEvent): void {
    if (this.mentionPickerOpen() && this.mentionPickerRef()?.handleKeydown(event)) {
      return;
    }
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

  protected toggleConnectDrawer(): void {
    this.connectDrawerOpen.update((open) => !open);
  }

  protected openConnectDrawer(): void {
    this.connectDrawerOpen.set(true);
  }

  protected providerBadgeLabel(provider: {
    readonly kind: Parameters<typeof getProviderKindLabel>[0];
    readonly apiKeyEnvVar: string | null;
    readonly credentialSource?: string;
    readonly ready?: boolean;
    readonly hasCredentials?: boolean;
  }): string {
    if (provider.kind === 'claudeCodeCli') {
      return provider.ready !== false && provider.hasCredentials !== false
        ? 'Claude Login'
        : 'Sign in';
    }
    if (provider.kind === 'localOpenAi') {
      return 'Local';
    }
    const source = provider.credentialSource ?? '';
    if (source.startsWith('keyring:')) {
      return 'Keychain';
    }
    if (source.startsWith('env:')) {
      return `Env: ${provider.apiKeyEnvVar ?? 'KEY'}`;
    }
    if (provider.ready === false || provider.hasCredentials === false) {
      return 'Connect Key';
    }
    return provider.apiKeyEnvVar ? `Env: ${provider.apiKeyEnvVar}` : 'Connected';
  }

  protected providerBadgeTooltip(provider: {
    readonly kind: Parameters<typeof getProviderKindLabel>[0];
    readonly apiKeyEnvVar: string | null;
    readonly credentialSource?: string;
    readonly ready?: boolean;
    readonly hasCredentials?: boolean;
  }): string {
    if (provider.kind === 'claudeCodeCli') {
      const auth = this.ai.claudeAuthStatus();
      if (auth?.loggedIn) {
        const who = auth.accountLabel ?? auth.subscription ?? 'claude.ai';
        return `Signed in to Claude Code (${who}). Click to manage login.`;
      }
      return 'Click to sign in to Claude Code in your browser.';
    }
    if (provider.kind === 'localOpenAi') {
      return 'Local OpenAI-compatible server (no API key required)';
    }
    const source = provider.credentialSource ?? '';
    if (source.startsWith('keyring:')) {
      return `API key loaded securely from OS Keychain (${provider.apiKeyEnvVar ?? 'KEY'}). Click to update or remove.`;
    }
    if (source.startsWith('env:')) {
      return `API key loaded from environment variable ${provider.apiKeyEnvVar ?? 'KEY'}. Click to also store in OS Keychain.`;
    }
    return `Click to save ${provider.apiKeyEnvVar ?? 'API key'} in OS Keychain.`;
  }

  protected async startClaudeBrowserLogin(mode: 'claudeAi' | 'console'): Promise<void> {
    const status = await this.ai.signInWithClaudeBrowser(mode);
    if (status?.loggedIn) {
      this.connectDrawerOpen.set(false);
    }
  }

  protected onApiKeyInput(event: Event): void {
    this.draftApiKey.set((event.target as HTMLInputElement).value);
  }

  protected async submitApiKey(event: Event, providerId: string): Promise<void> {
    event.preventDefault();
    const saved = await this.ai.saveProviderApiKey(providerId, this.draftApiKey());
    if (saved) {
      this.draftApiKey.set('');
      this.apiKeyVisible.set(false);
      this.connectDrawerOpen.set(false);
    }
  }

  protected async removeStoredApiKey(providerId: string): Promise<void> {
    await this.ai.removeProviderApiKey(providerId);
  }

  protected openProviderConsole(url: string): void {
    this.openExternalUrl.emit(url);
  }

  protected toggleAddMcpForm(): void {
    this.addMcpFormOpen.update((open) => !open);
  }

  protected onMcpTransportChange(event: Event): void {
    this.newMcpTransport.set((event.target as HTMLSelectElement).value as McpTransportKind);
  }

  protected onMcpAuthChange(event: Event): void {
    this.newMcpAuthKind.set((event.target as HTMLSelectElement).value as McpAuthKind);
  }

  protected onMcpField(
    field: 'name' | 'command' | 'args' | 'url' | 'bearerEnv' | 'headers',
    event: Event,
  ): void {
    const value = (event.target as HTMLInputElement).value;
    if (field === 'name') {
      this.newMcpName.set(value);
    } else if (field === 'command') {
      this.newMcpCommand.set(value);
    } else if (field === 'args') {
      this.newMcpArgs.set(value);
    } else if (field === 'url') {
      this.newMcpUrl.set(value);
    } else if (field === 'bearerEnv') {
      this.newMcpBearerEnv.set(value);
    } else {
      this.newMcpHeaders.set(value);
    }
  }

  protected async submitAddMcpServer(event: Event): Promise<void> {
    event.preventDefault();
    const name = this.newMcpName().trim();
    const transport = this.newMcpTransport();
    if (!name) {
      return;
    }
    if (transport === 'stdio') {
      const command = this.newMcpCommand().trim();
      if (!command) {
        return;
      }
      const args = this.newMcpArgs()
        .split(/\s+/)
        .map((part) => part.trim())
        .filter((part) => part.length > 0);
      await this.ai.addMcpServerFull({ name, transport, command, args });
    } else {
      const url = this.newMcpUrl().trim();
      if (!url) {
        return;
      }
      const headers: Record<string, string> = {};
      for (const pair of this.newMcpHeaders().split(';')) {
        const idx = pair.indexOf(':');
        if (idx > 0) {
          const k = pair.slice(0, idx).trim();
          const v = pair.slice(idx + 1).trim();
          if (k && v) {
            headers[k] = v;
          }
        }
      }
      await this.ai.addMcpServerFull({
        name,
        transport,
        url,
        headers,
        authKind: this.newMcpAuthKind(),
        bearerTokenEnvVar: this.newMcpBearerEnv().trim() || null,
      });
    }
    this.newMcpName.set('');
    this.newMcpCommand.set('');
    this.newMcpArgs.set('');
    this.newMcpUrl.set('');
    this.newMcpBearerEnv.set('');
    this.newMcpHeaders.set('');
    this.addMcpFormOpen.set(false);
  }

  protected async connectMcpOAuth(serverId: string): Promise<void> {
    const res = await this.ai.startMcpOAuth(serverId);
    if (res?.authorizationUrl) {
      this.openExternalUrl.emit(res.authorizationUrl);
    }
  }

  protected async scanExternalImports(): Promise<void> {
    await this.ai.scanExternalMcpImports();
  }

  protected async confirmExternalImports(): Promise<void> {
    const toImport = this.ai
      .externalMcpImports()
      .filter((c) => !c.alreadyConfigured)
      .map((c) => c.config);
    await this.ai.importExternalMcpServers(toImport);
  }

  protected async attachMcpResource(serverId: string, uri: string, name: string): Promise<void> {
    const content = await this.ai.readMcpResourceContent(serverId, uri);
    if (content) {
      this.ai.addContextItem('openFile', `@mcp:${name}`, content.text, uri, true);
    }
  }

  protected async applyMcpPromptSlash(prompt: McpPromptInfo): Promise<void> {
    const parsedArgs = this.parseSlashPromptArgs(this.draftPrompt(), prompt);
    const result = await this.ai.executeMcpPrompt(prompt.serverId, prompt.name, parsedArgs);
    if (result && result.messages.length > 0) {
      const rendered = result.messages.map((m) => m.text).join('\n\n');
      this.draftPrompt.set(rendered);
    }
  }

  private parseSlashPromptArgs(rawDraft: string, prompt: McpPromptInfo): Record<string, unknown> {
    const trimmed = rawDraft.trim();
    if (!trimmed.startsWith('/')) {
      return {};
    }
    const firstSpace = trimmed.search(/\s/);
    if (firstSpace < 0) {
      return {};
    }
    const rest = trimmed.slice(firstSpace).trim();
    if (!rest) {
      return {};
    }
    const args: Record<string, unknown> = {};
    const positional: string[] = [];
    const tokens = rest.match(/"[^"]*"|'[^']*'|\S+/g) ?? [];
    for (const rawTok of tokens) {
      const eqIdx = rawTok.indexOf('=');
      if (eqIdx > 0) {
        const key = rawTok.slice(0, eqIdx).trim();
        let val = rawTok.slice(eqIdx + 1).trim();
        if (
          (val.startsWith('"') && val.endsWith('"')) ||
          (val.startsWith("'") && val.endsWith("'"))
        ) {
          val = val.slice(1, -1);
        }
        if (key) {
          args[key] = val;
        }
      } else {
        let val = rawTok;
        if (
          (val.startsWith('"') && val.endsWith('"')) ||
          (val.startsWith("'") && val.endsWith("'"))
        ) {
          val = val.slice(1, -1);
        }
        positional.push(val);
      }
    }
    const declared = prompt.arguments ?? [];
    for (let i = 0; i < positional.length && i < declared.length; i += 1) {
      const argName = declared[i].name;
      if (!(argName in args)) {
        args[argName] = positional[i];
      }
    }
    return args;
  }

  private async sendDraft(): Promise<void> {
    const prompt = this.draftPrompt().trim();
    if (!prompt) {
      return;
    }
    if (prompt.startsWith('/')) {
      const token = prompt.split(/\s+/)[0].slice(1);
      const matched = this.ai.allMcpPrompts().find((p) => {
        const qualified = `mcp:${p.serverId}:${p.name}`;
        return token === qualified || token === p.name;
      });
      if (matched) {
        const parsedArgs = this.parseSlashPromptArgs(prompt, matched);
        const result = await this.ai.executeMcpPrompt(matched.serverId, matched.name, parsedArgs);
        if (result && result.messages.length > 0) {
          const expanded = result.messages.map((m) => m.text).join('\n\n');
          this.draftPrompt.set('');
          await this.ai.sendMessage(expanded);
          return;
        }
      }
    }
    this.draftPrompt.set('');
    await this.ai.sendMessage(prompt);
  }
}
