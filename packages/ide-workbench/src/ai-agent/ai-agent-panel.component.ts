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
import {
  DataGridComponent,
  DcIconComponent,
  DcIconName,
  DcIconTone,
  handleRovingTablistKeydown,
} from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px120,
  px140,
  px180,
  px220,
  px70,
  px80,
} from '@guiexpert/table';
import { ContextItem, ResolveMentionRequest } from '../ai/ai.models';
import { AiAssistantService, estimateContextTokens, formatContextTokens } from '../ai/ai.service';
import { DC_CONTEXT_DRAG_MIME, parseDragContextPayload } from '../ai/context-drag.models';
import {
  ContextDrawerTab,
  ContextRulesMemoryDrawerComponent,
} from '../ai/context-rules-memory-drawer.component';
import { MentionPickerComponent } from '../ai/mention-picker.component';
import {
  AcpAgentDescriptor,
  AgentApprovalPolicy,
  AgentStepStatus,
  AiAgentLocationEvent,
  AiAgentPanelTab,
  AiChangeSetFile,
  AiDiffReviewRequest,
  AiDiskFileSyncEvent,
  AiReviewFindingItem,
  AiReviewScope,
  AiReviewSeverity,
  CodebaseQaCitation,
} from './ai-agent.models';
import { AiAgentService } from './ai-agent.service';

interface AiAgentTabDescriptor {
  readonly id: AiAgentPanelTab;
  readonly label: string;
  readonly icon: DcIconName;
}

const AGENT_TABS: readonly AiAgentTabDescriptor[] = [
  { id: 'agent', label: 'Agent', icon: 'bot' },
  { id: 'diffReview', label: 'Diff', icon: 'git-diff' },
  { id: 'codeReview', label: 'Review', icon: 'shield' },
  { id: 'codebaseQa', label: 'Q&A', icon: 'search' },
];

const SEVERITY_OPTIONS: readonly ('all' | AiReviewSeverity)[] = [
  'all',
  'critical',
  'high',
  'medium',
  'low',
];

const QUICK_GOALS: readonly string[] = [
  'Add Workspace Trust guard to MCP execution',
  'Refactor viewport Rope slice allocation',
  'Generate unit tests for keymap collision check',
];

@Component({
  selector: 'dc-ai-agent-panel',
  imports: [
    DataGridComponent,
    DcIconComponent,
    MentionPickerComponent,
    ContextRulesMemoryDrawerComponent,
  ],
  host: {
    class: 'dc-ai-agent-panel-host',
  },
  template: `
    <section class="dc-ag-panel" aria-label="AI Agent Mode">
      <header class="dc-ag-header">
        <div class="dc-ag-title-row">
          <span class="dc-ag-title">
            <dc-icon name="bot" [size]="14" tone="accent" />
            <span>AI Agent</span>
            <span class="dc-ag-pill" [attr.data-status]="agent.runStatus()">
              {{ runStatusLabel() }}
            </span>
            <span
              class="dc-ag-pill"
              [title]="
                agent.isLiveMode()
                  ? 'Connected to live Rust AI/MCP runtime'
                  : 'Browser preview mode'
              "
            >
              {{ agent.isLiveMode() ? 'Live' : 'Preview' }}
            </span>
          </span>

          <div class="dc-ag-header-controls">
            <label class="dc-ag-sr" for="dc-ag-agent-select">Active agent runtime</label>
            <select
              id="dc-ag-agent-select"
              class="dc-ag-select"
              [value]="agent.selectedAgentBackend()"
              (change)="onAgentBackendChange($event)"
            >
              <option value="builtin">Built-in Agent</option>
              @if (agent.allAcpAgents().length > 0) {
                <optgroup label="External ACP Agents">
                  @for (acp of agent.allAcpAgents(); track acp.id) {
                    <option [value]="acp.id">
                      {{ acpAgentOptionLabel(acp) }}
                    </option>
                  }
                </optgroup>
              }
            </select>

            <button
              type="button"
              id="dc-ag-follow-toggle"
              class="dc-ag-chip"
              [class.active]="agent.followAgent()"
              [attr.aria-pressed]="agent.followAgent()"
              title="Automatically open files in the editor as the agent touches or edits them"
              (click)="agent.setFollowAgent(!agent.followAgent())"
            >
              <dc-icon name="external-link" [size]="11" />
              <span>Follow Agent</span>
            </button>

            <button
              type="button"
              id="dc-ag-acp-settings-btn"
              class="dc-ag-chip"
              [class.active]="showAcpSettings()"
              [attr.aria-expanded]="showAcpSettings()"
              title="Configure custom ACP agents (acp.json) and optional public ACP registry"
              (click)="showAcpSettings.set(!showAcpSettings())"
            >
              <dc-icon name="globe" [size]="11" />
              <span>ACP</span>
            </button>

            <span
              class="dc-ag-pill"
              [class.dc-ag-sandbox-ok]="agent.sandboxStatus().available"
              [class.dc-ag-sandbox-warn]="!agent.sandboxStatus().available"
              [title]="agent.sandboxStatus().detail"
            >
              <dc-icon
                [name]="agent.sandboxStatus().available ? 'shield' : 'shield-alert'"
                [size]="11"
                [tone]="agent.sandboxStatus().available ? 'success' : 'warning'"
              />
              <span>
                Sandbox:
                {{
                  agent.sandboxStatus().available
                    ? agent.sandboxStatus().label
                    : 'Unavailable (Ask)'
                }}
              </span>
            </span>

            @if (!agent.isDesktopRuntime()) {
              <button
                type="button"
                class="dc-ag-chip"
                [class.active]="agent.workspaceTrusted()"
                [class.warn]="!agent.workspaceTrusted()"
                [attr.aria-pressed]="agent.workspaceTrusted()"
                title="Toggle Workspace Trust (preview only; Restricted Mode blocks shell & MCP tools)"
                (click)="agent.setWorkspaceTrusted(!agent.workspaceTrusted())"
              >
                <dc-icon
                  [name]="agent.workspaceTrusted() ? 'shield' : 'shield-alert'"
                  [size]="12"
                  [tone]="agent.workspaceTrusted() ? 'success' : 'warning'"
                />
                <span>{{ agent.workspaceTrusted() ? 'Trusted' : 'Restricted' }}</span>
              </button>
            } @else {
              <span
                class="dc-ag-chip"
                [class.active]="agent.workspaceTrusted()"
                [class.warn]="!agent.workspaceTrusted()"
                title="Workspace Trust is enforced by Rust and managed in Security Center"
              >
                <dc-icon
                  [name]="agent.workspaceTrusted() ? 'shield' : 'shield-alert'"
                  [size]="12"
                  [tone]="agent.workspaceTrusted() ? 'success' : 'warning'"
                />
                <span>{{ agent.workspaceTrusted() ? 'Trusted' : 'Restricted' }}</span>
              </span>
            }

            <label class="dc-ag-sr" for="dc-ag-policy">Agent approval policy</label>
            <select
              id="dc-ag-policy"
              class="dc-ag-select"
              [value]="agent.approvalPolicy()"
              (change)="onPolicyChange($event)"
            >
              <option value="ask">Ask Every Edit &amp; Cmd (Default)</option>
              <option value="allowlist">Allowlist Prefixes (Sandboxed)</option>
              <option value="auto">Auto Workspace (Sandbox Required)</option>
            </select>

            @if (agent.sessions().length > 0 || agent.activePersistedSessionId()) {
              <label class="dc-ag-sr" for="dc-ag-session">Persisted agent session</label>
              <select
                id="dc-ag-session"
                class="dc-ag-select"
                [value]="agent.activePersistedSessionId() ?? ''"
                (change)="onSessionChange($event)"
              >
                <option value="">New Session</option>
                @for (sess of agent.sessions(); track sess.id) {
                  <option [value]="sess.id">
                    {{ sess.title }} ({{ sess.turns }}t, {{ sess.checkpointCount }}cp)
                  </option>
                }
              </select>
              <button
                type="button"
                class="dc-ag-btn"
                title="Start a fresh agent session"
                (click)="agent.startNewSession()"
              >
                <dc-icon name="plus" [size]="11" />
                <span>New</span>
              </button>
              @if (agent.activePersistedSessionId(); as activeSid) {
                <button
                  type="button"
                  class="dc-ag-btn"
                  title="Delete current persisted session"
                  (click)="agent.deleteSession(activeSid)"
                >
                  <dc-icon name="trash" [size]="11" />
                </button>
              }
            }

            @if (latestCheckpoint(); as cp) {
              <button
                type="button"
                class="dc-ag-btn"
                title="Rollback files and transcript to latest Local History checkpoint"
                (click)="agent.rollbackToCheckpoint(cp.id)"
              >
                <dc-icon name="history" [size]="12" />
                <span>Restore Checkpoint</span>
              </button>
            }
          </div>
        </div>

        <div class="dc-ag-budget-row" aria-label="AI context token budget">
          @if (agent.isAcpAgentSelected()) {
            @if (agent.acpSessionInfo(); as acpInfo) {
              <span class="dc-ag-tag" title="Connected ACP agent version">
                ACP: {{ acpInfo.agentName
                }}{{ acpInfo.agentVersion ? ' v' + acpInfo.agentVersion : '' }} ({{
                  acpInfo.status
                }})
              </span>

              @if (acpInfo.modes.length > 0) {
                <label class="dc-ag-sr" for="dc-ag-acp-mode">ACP agent mode</label>
                <select
                  id="dc-ag-acp-mode"
                  class="dc-ag-select"
                  [value]="acpInfo.currentModeId ?? ''"
                  (change)="onAcpModeChange($event)"
                >
                  @for (m of acpInfo.modes; track m.id) {
                    <option [value]="m.id">{{ m.name }}</option>
                  }
                </select>
              }

              @for (opt of acpInfo.configOptions; track opt.id) {
                @if (opt.kind === 'select' && opt.choices.length > 0) {
                  <label class="dc-ag-sr" [for]="'dc-ag-acp-cfg-' + opt.id">{{ opt.name }}</label>
                  <select
                    [id]="'dc-ag-acp-cfg-' + opt.id"
                    class="dc-ag-select"
                    [value]="opt.currentValue"
                    (change)="onAcpConfigOptionChange(opt.id, $event)"
                  >
                    @for (choice of opt.choices; track choice.value) {
                      <option [value]="choice.value">{{ choice.name }}</option>
                    }
                  </select>
                } @else if (opt.kind === 'boolean') {
                  <label
                    class="dc-ag-chip"
                    [for]="'dc-ag-acp-bool-' + opt.id"
                    [title]="opt.description ?? opt.name"
                  >
                    <input
                      [id]="'dc-ag-acp-bool-' + opt.id"
                      type="checkbox"
                      [checked]="opt.currentValue === 'true'"
                      (change)="onAcpBooleanOptionChange(opt.id, $event)"
                    />
                    <span>{{ opt.name }}</span>
                  </label>
                }
              }

              @if (acpInfo.forwardedMcpServers.length > 0) {
                <span class="dc-ag-tag" title="MCP servers bridged into this ACP session">
                  MCP: {{ acpInfo.forwardedMcpServers.length }}
                </span>
              }

              <button
                type="button"
                class="dc-ag-btn"
                title="Restart ACP agent process"
                (click)="agent.restartAcpSession()"
              >
                <span>Restart</span>
              </button>
              <button
                type="button"
                class="dc-ag-btn"
                title="Stop ACP agent process"
                (click)="agent.stopAcpSession()"
              >
                <dc-icon name="stop" [size]="11" />
                <span>Stop</span>
              </button>
            } @else if (agent.selectedAcpDescriptor(); as acpDesc) {
              <span class="dc-ag-mono">ACP: {{ acpDesc.name }}</span>
              <span class="dc-ag-tag">{{ acpDesc.source }}</span>
            }
          } @else if (agent.compatibleAgentProviders().length > 0) {
            <label class="dc-ag-sr" for="dc-ag-provider">Agent AI provider</label>
            <select
              id="dc-ag-provider"
              class="dc-ag-select"
              [value]="agent.activeProviderId() ?? ''"
              (change)="onProviderChange($event)"
            >
              @for (prov of agent.compatibleAgentProviders(); track prov.id) {
                <option [value]="prov.id">
                  {{ prov.label }}{{ prov.ready === false ? ' (setup required)' : '' }}
                </option>
              }
            </select>

            @if (agent.availableModelsForActiveProvider().length > 0) {
              <label class="dc-ag-sr" for="dc-ag-model">Agent AI model</label>
              <select
                id="dc-ag-model"
                class="dc-ag-select"
                [value]="agent.activeModel() ?? ''"
                (change)="onModelChange($event)"
              >
                @for (entry of agent.availableModelsForActiveProvider(); track entry.id) {
                  <option [value]="entry.id">{{ entry.displayName }}</option>
                }
              </select>
            }
          } @else {
            <span class="dc-ag-mono">{{ agent.tokenBudget().modelName }}</span>
          }
          <div
            class="dc-ag-meter"
            role="progressbar"
            aria-label="Context token usage"
            aria-valuemin="0"
            aria-valuemax="100"
            [attr.aria-valuenow]="agent.tokenUsagePercent()"
          >
            <div class="dc-ag-meter-fill" [style.width.%]="agent.tokenUsagePercent()"></div>
          </div>
          <span class="dc-ag-mono">
            {{ formatTokens(agent.tokenBudget().usedTokens) }} /
            {{ formatTokens(agent.tokenBudget().maxTokens) }} ({{ agent.tokenUsagePercent() }}%)
          </span>
          @if (agent.budgetStatus(); as bstat) {
            <span class="dc-ag-tag" title="Estimated API cost">
              {{ bstat.costKnown ? formatCost(bstat.usedCostUsd) : 'Cost unknown' }}
            </span>
            <span class="dc-ag-tag" title="Turns and elapsed runtime">
              T{{ bstat.turns }} &middot; {{ bstat.elapsedSecs }}s
            </span>
            @if (bstat.compactionsCount > 0) {
              <span class="dc-ag-tag" title="Older tool outputs compacted to fit context window">
                {{ bstat.compactionsCount }} compacted
              </span>
            }
          }
          <span class="dc-ag-tag" title="Active .dcaiignore exclusion rules">
            .dcaiignore: {{ agent.tokenBudget().ignoredPatterns.length }}
          </span>
          <button
            type="button"
            class="dc-ag-chip"
            [class.active]="showBudgetSettings()"
            [attr.aria-expanded]="showBudgetSettings()"
            title="Configure token, USD cost, and runtime budget limits"
            (click)="showBudgetSettings.set(!showBudgetSettings())"
          >
            <dc-icon name="settings" [size]="11" />
            <span>Budget</span>
          </button>
          @if (agent.tokenBudget().redactedSecretsCount > 0) {
            <span class="dc-ag-tag dc-ag-tag-warn">
              <dc-icon name="lock" [size]="10" tone="warning" />
              <span>{{ agent.tokenBudget().redactedSecretsCount }} redacted</span>
            </span>
          }
        </div>

        @if (showBudgetSettings()) {
          <div class="dc-ag-budget-config" role="group" aria-label="Agent budget limits">
            <label class="dc-ag-budget-field" for="dc-ag-budget-tokens">
              <span>Max Tokens</span>
              <input
                id="dc-ag-budget-tokens"
                type="number"
                min="1000"
                step="10000"
                class="dc-ag-input dc-ag-input-xs"
                [value]="agent.budgetConfig().maxTokens"
                (change)="onBudgetTokensChange($event)"
              />
            </label>
            <label class="dc-ag-budget-field" for="dc-ag-budget-cost">
              <span>Max Cost ($)</span>
              <input
                id="dc-ag-budget-cost"
                type="number"
                min="0"
                step="0.5"
                class="dc-ag-input dc-ag-input-xs"
                [value]="agent.budgetConfig().maxCostUsd ?? ''"
                (change)="onBudgetCostChange($event)"
              />
            </label>
            <label class="dc-ag-budget-field" for="dc-ag-budget-duration">
              <span>Max Secs</span>
              <input
                id="dc-ag-budget-duration"
                type="number"
                min="10"
                step="30"
                class="dc-ag-input dc-ag-input-xs"
                [value]="agent.budgetConfig().maxDurationSecs ?? ''"
                (change)="onBudgetDurationChange($event)"
              />
            </label>
          </div>
        }
        @if (showAcpSettings()) {
          <div class="dc-ag-budget-config" role="region" aria-label="ACP Registry Settings">
            <label class="dc-ag-budget-field" for="dc-ag-acp-reg-enabled">
              <input
                id="dc-ag-acp-reg-enabled"
                type="checkbox"
                [checked]="agent.acpRegistrySettings().publicRegistryEnabled"
                (change)="onAcpRegistryToggle($event)"
              />
              <span>Enable Public ACP Registry (HTTPS-only)</span>
            </label>
            <label class="dc-ag-sr" for="dc-ag-acp-reg-url">ACP Registry HTTPS URL</label>
            <input
              id="dc-ag-acp-reg-url"
              type="url"
              class="dc-ag-input"
              placeholder="https://cdn.agentclientprotocol.com/registry/v1/latest/registry.json"
              [value]="acpRegistryUrlDraft() || agent.acpRegistrySettings().registryUrl"
              (input)="onAcpRegistryUrlInput($event)"
            />
            <button
              type="button"
              class="dc-ag-btn"
              [disabled]="!agent.acpRegistrySettings().publicRegistryEnabled"
              (click)="fetchPublicAcpRegistry()"
            >
              <dc-icon name="globe" [size]="11" />
              <span>Fetch Registry</span>
            </button>
            <button type="button" class="dc-ag-btn" (click)="agent.refreshAcpAgents()">
              <span>Refresh Local</span>
            </button>
          </div>
          <div class="dc-ag-budget-config" role="group" aria-label="ACP MCP Bridge Defaults">
            <label class="dc-ag-budget-field" for="dc-ag-acp-mcp-custom">
              <input
                id="dc-ag-acp-mcp-custom"
                type="checkbox"
                [checked]="agent.acpRegistrySettings().defaultMcpSettings.useCustomMcp"
                (change)="onAcpMcpSettingToggle('useCustomMcp', $event)"
              />
              <span>Bridge Custom MCP Servers</span>
            </label>
            <label class="dc-ag-budget-field" for="dc-ag-acp-mcp-ide">
              <input
                id="dc-ag-acp-mcp-ide"
                type="checkbox"
                [checked]="agent.acpRegistrySettings().defaultMcpSettings.useIdeMcp"
                (change)="onAcpMcpSettingToggle('useIdeMcp', $event)"
              />
              <span>Bridge IDE MCP Server</span>
            </label>
          </div>
          <div class="dc-ag-budget-config" role="group" aria-label="Add custom ACP agent">
            <label class="dc-ag-sr" for="dc-ag-custom-name">Custom ACP agent name</label>
            <input
              id="dc-ag-custom-name"
              type="text"
              class="dc-ag-input dc-ag-input-sm"
              placeholder="Agent Name"
              [value]="customAcpNameDraft()"
              (input)="onCustomAcpNameInput($event)"
            />
            <label class="dc-ag-sr" for="dc-ag-custom-cmd">Custom ACP agent command</label>
            <input
              id="dc-ag-custom-cmd"
              type="text"
              class="dc-ag-input"
              placeholder="Command (e.g. /path/to/agent or npx)"
              [value]="customAcpCmdDraft()"
              (input)="onCustomAcpCmdInput($event)"
            />
            <label class="dc-ag-sr" for="dc-ag-custom-args">Custom ACP agent args</label>
            <input
              id="dc-ag-custom-args"
              type="text"
              class="dc-ag-input dc-ag-input-sm"
              placeholder="Args (space-separated)"
              [value]="customAcpArgsDraft()"
              (input)="onCustomAcpArgsInput($event)"
            />
            <button
              type="button"
              class="dc-ag-btn dc-ag-btn-accent"
              [disabled]="!customAcpNameDraft().trim() || !customAcpCmdDraft().trim()"
              (click)="addCustomAcpAgent()"
            >
              <dc-icon name="plus" [size]="11" />
              <span>Add to acp.json</span>
            </button>
          </div>
          @if (customAcpAgentEntries().length > 0) {
            <div class="dc-ag-budget-config" role="list" aria-label="Configured custom ACP agents">
              @for (entry of customAcpAgentEntries(); track entry.name) {
                <span class="dc-ag-chip" role="listitem">
                  <span>{{ entry.name }} ({{ entry.command }})</span>
                  <button
                    type="button"
                    class="dc-ag-btn dc-ag-btn-danger"
                    [attr.aria-label]="'Remove custom ACP agent ' + entry.name"
                    (click)="agent.removeCustomAcpAgent(entry.name)"
                  >
                    <dc-icon name="trash" [size]="10" />
                  </button>
                </span>
              }
            </div>
          }
          @if (agent.acpRemoteAgents().length > 0) {
            <div class="dc-ag-budget-config" role="list" aria-label="Remote ACP Registry agents">
              @for (remote of agent.acpRemoteAgents(); track remote.id) {
                <span class="dc-ag-chip" role="listitem">
                  <span>{{ remote.name }}</span>
                  <button
                    type="button"
                    class="dc-ag-btn"
                    [attr.data-adopt-remote-id]="remote.id"
                    (click)="agent.adoptRemoteAcpAgent(remote)"
                  >
                    <dc-icon name="plus" [size]="10" />
                    <span>Save to acp.json</span>
                  </button>
                </span>
              }
            </div>
          }
        }
      </header>

      @if (agent.isAcpAgentSelected()) {
        @if (agent.selectedAcpDescriptor(); as acpDesc) {
          @if (!acpDesc.available) {
            <div class="dc-ag-cli-notice" role="status" aria-live="polite">
              <dc-icon name="info" [size]="13" tone="warning" />
              <span>
                {{ acpDesc.name }} is not installed locally. Install hint:
                <code class="dc-ag-mono">{{ acpDesc.installHint }}</code>
              </span>
            </div>
          }
        }
      }

      @if (agent.isDesktopRuntime() && !agent.sandboxStatus().available) {
        <div class="dc-ag-sandbox-notice" role="alert">
          <dc-icon name="shield-alert" [size]="13" tone="warning" />
          <span>
            OS Command Sandbox unavailable ({{ agent.sandboxStatus().label }}):
            {{ agent.sandboxStatus().detail }}
            @if (agent.sandboxDowngraded()) {
              Effective shell policy automatically downgraded to "Ask".
            }
          </span>
        </div>
      }

      @if (agent.cliProviderNotice(); as cliNotice) {
        <div class="dc-ag-cli-notice" role="status" aria-live="polite">
          <dc-icon name="info" [size]="13" tone="warning" />
          <span>{{ cliNotice }}</span>
        </div>
      }

      @if (!agent.isAcpAgentSelected() && agent.needsProviderSetup()) {
        <div class="dc-ag-setup" role="status" aria-live="polite">
          <div class="dc-ag-approval-copy">
            <dc-icon name="sparkles" [size]="14" tone="accent" />
            <span class="dc-ag-approval-title">
              Connect Claude, OpenAI, Gemini or Local Ollama
            </span>
            <span class="dc-ag-muted">
              Configure an API key env var (ANTHROPIC_API_KEY / OPENAI_API_KEY / GEMINI_API_KEY),
              enable Local Ollama, or launch a CLI agent in Terminal.
            </span>
          </div>
          <div class="dc-ag-row-actions">
            <button
              type="button"
              class="dc-ag-btn dc-ag-btn-accent"
              (click)="openAiSetupRequested.emit()"
            >
              Configure Provider
            </button>
          </div>
        </div>
      }

      @if (agent.activeManagedSessionId(); as managedId) {
        <div
          class="dc-ag-banner dc-ag-banner-info"
          role="status"
          data-testid="managed-session-banner"
          [attr.data-managed-session-id]="managedId"
        >
          <span>
            Managed Session: <strong>{{ agent.activeManagedSessionTitle() ?? managedId }}</strong>
            @if (agent.activeManagedSessionBranch(); as br) {
              ({{ br }})
            }
          </span>
          <button
            type="button"
            class="dc-ag-mini-btn"
            data-testid="exit-managed-session"
            (click)="agent.exitManagedSession()"
          >
            Exit Session
          </button>
        </div>
      }

      @if (agent.activeManagedPendingApproval(); as mAppr) {
        <div
          class="dc-ag-plan-gate"
          role="alert"
          data-testid="managed-session-approval-card"
          [attr.data-approval-id]="mAppr.approvalId"
        >
          <div class="dc-ag-plan-gate-head">
            <div class="dc-ag-approval-copy">
              <dc-icon name="shield" [size]="14" tone="accent" />
              <span class="dc-ag-approval-title">{{ mAppr.title }}</span>
              <span class="dc-ag-tag">{{ mAppr.approvalKind }}</span>
            </div>
            <div class="dc-ag-row-actions">
              @if (mAppr.acpOptions.length > 0) {
                @for (opt of mAppr.acpOptions; track opt.optionId) {
                  <button
                    type="button"
                    class="dc-ag-mini-btn"
                    [class.dc-ag-mini-primary]="opt.kind.startsWith('allow')"
                    data-testid="managed-approval-option"
                    [attr.data-option-id]="opt.optionId"
                    (click)="agent.respondToManagedApproval({ optionId: opt.optionId })"
                  >
                    {{ opt.name }}
                  </button>
                }
                <button
                  type="button"
                  class="dc-ag-mini-btn"
                  data-testid="managed-approval-cancel"
                  (click)="agent.respondToManagedApproval({ cancelled: true })"
                >
                  Cancel
                </button>
              } @else {
                <button
                  type="button"
                  class="dc-ag-mini-btn dc-ag-mini-primary"
                  data-testid="managed-approval-approve"
                  (click)="agent.respondToManagedApproval({ approved: true })"
                >
                  Approve
                </button>
                <button
                  type="button"
                  class="dc-ag-mini-btn"
                  data-testid="managed-approval-reject"
                  (click)="agent.respondToManagedApproval({ approved: false })"
                >
                  Reject
                </button>
              }
            </div>
          </div>
          @if (mAppr.commandOrDiffPreview) {
            <pre class="dc-ag-code-preview">{{ mAppr.commandOrDiffPreview }}</pre>
          }
        </div>
      }

      @if (agent.pendingPlanApproval(); as planReq) {
        <div class="dc-ag-plan-gate" role="alert">
          <div class="dc-ag-plan-gate-head">
            <div class="dc-ag-approval-copy">
              <dc-icon name="sparkles" [size]="14" tone="accent" />
              <span class="dc-ag-approval-title">Plan Approval Required</span>
              <span class="dc-ag-tag">Read-only Plan Mode</span>
            </div>
            <div class="dc-ag-row-actions">
              <button
                type="button"
                class="dc-ag-btn dc-ag-btn-accent"
                (click)="agent.approvePlan()"
              >
                <dc-icon name="check" [size]="12" />
                <span>Approve &amp; Execute</span>
              </button>
              <button type="button" class="dc-ag-btn dc-ag-btn-danger" (click)="agent.rejectPlan()">
                <dc-icon name="close" [size]="12" />
                <span>Reject Plan</span>
              </button>
            </div>
          </div>
          @if (planReq.summary) {
            <p class="dc-ag-muted">{{ planReq.summary }}</p>
          }
          @if (planReq.steps.length > 0) {
            <ol class="dc-ag-plan-preview-list">
              @for (step of planReq.steps; track step.id) {
                <li>{{ step.title }}</li>
              }
            </ol>
          }
          <div class="dc-ag-plan-revise-row">
            <label class="dc-ag-sr" for="dc-ag-plan-feedback">Plan revision feedback</label>
            <input
              id="dc-ag-plan-feedback"
              type="text"
              class="dc-ag-input"
              placeholder="Optional feedback to revise plan before executing..."
              [value]="planFeedbackDraft()"
              (input)="onPlanFeedbackInput($event)"
            />
            <button
              type="button"
              class="dc-ag-btn"
              [disabled]="planFeedbackDraft().trim().length === 0"
              (click)="submitPlanRevision()"
            >
              <span>Revise Plan</span>
            </button>
          </div>
        </div>
      }

      @if (agent.pendingBudgetExceeded(); as over) {
        <div class="dc-ag-approval" role="alert">
          <div class="dc-ag-approval-copy">
            <dc-icon name="warning" [size]="14" tone="warning" />
            <span class="dc-ag-approval-title">Budget Limit Reached</span>
            <span class="dc-ag-muted">{{ over.reason }}</span>
          </div>
          <div class="dc-ag-row-actions">
            <button type="button" class="dc-ag-btn dc-ag-btn-accent" (click)="agent.extendBudget()">
              <dc-icon name="plus" [size]="12" />
              <span>Extend &amp; Continue</span>
            </button>
            <button type="button" class="dc-ag-btn dc-ag-btn-danger" (click)="agent.abortBudget()">
              <dc-icon name="stop" [size]="12" />
              <span>Stop</span>
            </button>
          </div>
        </div>
      }

      @if (agent.pendingAcpPermission(); as acpPerm) {
        <div class="dc-ag-approval" id="dc-ag-acp-permission-gate" role="alert">
          <div class="dc-ag-approval-row">
            <div class="dc-ag-approval-copy">
              <dc-icon name="warning" [size]="14" tone="warning" />
              <span class="dc-ag-approval-title">ACP Permission: {{ acpPerm.title }}</span>
              <span class="dc-ag-tag">{{ acpPerm.kind }}</span>
              @if (acpPerm.toolName) {
                <span class="dc-ag-mono">{{ acpPerm.toolName }}</span>
              }
            </div>
            <div class="dc-ag-row-actions">
              @for (opt of acpPerm.options; track opt.optionId) {
                <button
                  type="button"
                  class="dc-ag-btn"
                  [class.dc-ag-btn-accent]="opt.kind.startsWith('allow')"
                  [class.dc-ag-btn-danger]="opt.kind.startsWith('reject')"
                  [attr.data-acp-option-id]="opt.optionId"
                  (click)="agent.respondAcpPermission(opt.optionId, false)"
                >
                  <span>{{ opt.name }}</span>
                </button>
              }
              <button
                type="button"
                class="dc-ag-btn dc-ag-btn-danger"
                (click)="agent.respondAcpPermission(null, true)"
              >
                <dc-icon name="close" [size]="12" />
                <span>Cancel</span>
              </button>
            </div>
          </div>
          @if (acpPerm.preview) {
            <pre class="dc-ag-approval-preview">{{ acpPerm.preview }}</pre>
          }
        </div>
      }

      @if (agent.pendingApproval(); as pending) {
        <div class="dc-ag-approval" role="alert">
          <div class="dc-ag-approval-row">
            <div class="dc-ag-approval-copy">
              <dc-icon name="warning" [size]="14" tone="warning" />
              <span class="dc-ag-approval-title">Approval Gate: {{ pending.toolName }}</span>
              <span class="dc-ag-tag">{{ pending.risk }}</span>
              <span class="dc-ag-muted">{{ pending.summary }}</span>
            </div>
            <div class="dc-ag-row-actions">
              <button
                type="button"
                class="dc-ag-btn dc-ag-btn-accent"
                [disabled]="!agent.workspaceTrusted() && pending.risk === 'command'"
                (click)="agent.approvePendingTool()"
              >
                <dc-icon name="check" [size]="12" />
                <span>Approve</span>
              </button>
              <button
                type="button"
                class="dc-ag-btn dc-ag-btn-danger"
                (click)="agent.rejectPendingTool()"
              >
                <dc-icon name="close" [size]="12" />
                <span>Reject</span>
              </button>
            </div>
          </div>
          @if (pending.approvalPreview) {
            <pre class="dc-ag-approval-preview">{{ pending.approvalPreview }}</pre>
          }
        </div>
      }

      @if (agent.statusMessage(); as msg) {
        <div class="dc-ag-status" role="status" aria-live="polite">
          <dc-icon name="info" [size]="12" tone="accent" />
          <span>{{ msg }}</span>
        </div>
      }

      <div class="dc-ag-tabs" role="tablist" aria-label="AI Agent views">
        @for (tab of tabs; track tab.id) {
          <button
            type="button"
            role="tab"
            class="dc-ag-tab"
            [id]="'dc-ag-tab-' + tab.id"
            [attr.aria-selected]="activeTab() === tab.id"
            [attr.tabindex]="activeTab() === tab.id ? 0 : -1"
            (click)="activeTab.set(tab.id)"
            (keydown)="onTabsKeydown($event)"
          >
            <dc-icon [name]="tab.icon" [size]="13" />
            <span>{{ tab.label }}</span>
            <span class="dc-ag-badge">{{ tabBadgeCount(tab.id) }}</span>
          </button>
        }
      </div>

      <div class="dc-ag-body" role="tabpanel" [attr.aria-labelledby]="'dc-ag-tab-' + activeTab()">
        @switch (activeTab()) {
          @case ('agent') {
            @if (agent.isAcpAgentSelected()) {
              @if (agent.acpSessionInfo()?.availableCommands; as cmds) {
                @if (cmds.length > 0) {
                  <div class="dc-ag-presets" role="group" aria-label="ACP agent slash commands">
                    @for (cmd of cmds; track cmd.name) {
                      <button
                        type="button"
                        class="dc-ag-chip"
                        [attr.data-acp-command]="cmd.name"
                        [title]="cmd.description"
                        (click)="insertAcpCommand(cmd.name)"
                      >
                        /{{ cmd.name }}
                      </button>
                    }
                  </div>
                }
              }
              <div class="dc-ag-presets" role="group" aria-label="ACP prompt context attachments">
                @if (activeFilePath().trim()) {
                  <button
                    type="button"
                    id="dc-ag-acp-attach-active"
                    class="dc-ag-chip"
                    title="Attach currently open editor file as ACP context block"
                    (click)="attachActiveFile()"
                  >
                    <dc-icon name="plus" [size]="10" />
                    <span>Attach {{ activeFileBasename() }}</span>
                  </button>
                }
                @for (att of agent.acpAttachments(); track $index) {
                  <span class="dc-ag-chip active">
                    <span>{{ att.name || att.path || att.uri || att.kind }}</span>
                    <button
                      type="button"
                      class="dc-ag-btn"
                      [attr.aria-label]="'Remove attachment ' + (att.name || att.path || att.kind)"
                      (click)="agent.removeAcpAttachment($index)"
                    >
                      <dc-icon name="close" [size]="10" />
                    </button>
                  </span>
                }
              </div>
            }

            <div class="dc-ag-presets" role="group" aria-label="Agent context, rules, and memory">
              <button
                type="button"
                class="dc-ag-chip"
                data-testid="agent-open-mention-picker"
                (click)="openAgentMentionPicker()"
              >
                + &#64;mention
              </button>
              <button
                type="button"
                class="dc-ag-chip"
                [class.active]="agentContextDrawerOpen() && agentContextDrawerTab() === 'rules'"
                data-testid="agent-active-rules-btn"
                (click)="toggleAgentContextDrawer('rules')"
              >
                Active Rules ({{ aiAssistant.activeRulesReport().rules.length }})
              </button>
              <button
                type="button"
                class="dc-ag-chip"
                [class.active]="agentContextDrawerOpen() && agentContextDrawerTab() === 'memory'"
                data-testid="agent-memory-btn"
                (click)="toggleAgentContextDrawer('memory')"
              >
                Memory ({{ aiAssistant.projectMemories().length }}
                @if (aiAssistant.pendingMemoryProposals().length > 0) {
                  + {{ aiAssistant.pendingMemoryProposals().length }} pending
                }
                )
              </button>
              @for (item of agent.agentContextItems(); track item.id) {
                <span class="dc-ag-chip active" data-testid="agent-context-chip">
                  <button
                    type="button"
                    class="dc-ag-btn"
                    [attr.aria-pressed]="item.included"
                    (click)="agent.toggleAgentContextItem(item.id)"
                  >
                    {{ item.label }} ({{ formatAgentItemTokens(item) }})
                  </button>
                  <button
                    type="button"
                    class="dc-ag-btn"
                    [attr.aria-label]="'Inspect ' + item.label"
                    (click)="toggleInspectedAgentItem(item.id)"
                  >
                    <dc-icon name="info" [size]="10" />
                  </button>
                  <button
                    type="button"
                    class="dc-ag-btn"
                    [attr.aria-label]="'Remove ' + item.label"
                    (click)="agent.removeAgentContextItem(item.id)"
                  >
                    <dc-icon name="close" [size]="10" />
                  </button>
                </span>
              }
            </div>

            @if (inspectedAgentItem(); as inspected) {
              <div
                class="dc-ag-card"
                role="region"
                aria-label="Agent context preview"
                data-testid="agent-context-preview"
              >
                <div class="dc-ag-title-row">
                  <strong>{{ inspected.label }}</strong>
                  <span class="dc-ag-muted">
                    {{ formatAgentItemTokens(inspected) }}
                    @if (inspected.truncated && inspected.truncationNotice) {
                      · {{ inspected.truncationNotice }}
                    }
                  </span>
                  <button
                    type="button"
                    class="dc-ag-btn"
                    (click)="inspectedAgentContextId.set(null)"
                  >
                    Close
                  </button>
                </div>
                @if (inspected.imageBase64 && inspected.mimeType) {
                  <img
                    class="dc-ag-img-preview"
                    [src]="'data:' + inspected.mimeType + ';base64,' + inspected.imageBase64"
                    [alt]="inspected.label"
                    data-testid="agent-context-image-preview"
                  />
                }
                <pre class="dc-ag-code">{{ inspected.content }}</pre>
              </div>
            }

            @if (aiAssistant.pendingMemoryProposals().length > 0 && !agentContextDrawerOpen()) {
              <div
                class="dc-ag-card"
                role="status"
                aria-live="polite"
                data-testid="agent-memory-proposal-banner"
              >
                <div class="dc-ag-title-row">
                  <strong>
                    Agent suggested {{ aiAssistant.pendingMemoryProposals().length }} project memory
                    note(s)
                  </strong>
                  <button
                    type="button"
                    class="dc-ag-btn dc-ag-btn-accent"
                    data-testid="agent-review-memory-proposals-btn"
                    (click)="toggleAgentContextDrawer('memory')"
                  >
                    Review &amp; Confirm
                  </button>
                </div>
                <span class="dc-ag-muted">
                  Not written to .dc/memory/ until you explicitly confirm.
                </span>
              </div>
            }

            @if (agentContextDrawerOpen()) {
              <dc-context-rules-memory-drawer
                [initialTab]="agentContextDrawerTab()"
                [referencedPaths]="agentReferencedPaths()"
                (closed)="agentContextDrawerOpen.set(false)"
              />
            }

            <form
              class="dc-ag-goal-bar"
              [class.drag-over]="agentDragOver()"
              (submit)="submitGoal($event)"
              (dragover)="onAgentDragOver($event)"
              (dragleave)="agentDragOver.set(false)"
              (drop)="onAgentDrop($event)"
            >
              <dc-mention-picker
                [open]="agentMentionOpen()"
                [query]="agentMentionQuery()"
                listboxId="dc-ag-mention-listbox"
                [activeFilePath]="activeFilePath() || null"
                (mentionResolved)="onAgentMentionPicked($event)"
                (closed)="closeAgentMentionPicker()"
              />
              <div class="dc-ag-mode-toggle" role="radiogroup" aria-label="Agent execution mode">
                <button
                  type="button"
                  role="radio"
                  class="dc-ag-chip"
                  [class.active]="agent.agentMode() === 'execute'"
                  [attr.aria-checked]="agent.agentMode() === 'execute'"
                  (click)="agent.setAgentMode('execute')"
                >
                  Execute
                </button>
                <button
                  type="button"
                  role="radio"
                  class="dc-ag-chip"
                  [class.active]="agent.agentMode() === 'plan'"
                  [attr.aria-checked]="agent.agentMode() === 'plan'"
                  title="Read-only research and explicit plan approval before any edits or commands"
                  (click)="agent.setAgentMode('plan')"
                >
                  Plan Mode
                </button>
              </div>
              <label class="dc-ag-sr" for="dc-ag-goal-input">Agent task goal</label>
              <input
                id="dc-ag-goal-input"
                type="text"
                class="dc-ag-input"
                placeholder="Describe multi-file goal (type @ for context mentions, drop items or paste image)..."
                role="combobox"
                aria-autocomplete="list"
                [attr.aria-expanded]="agentMentionOpen()"
                [attr.aria-controls]="agentMentionOpen() ? 'dc-ag-mention-listbox' : null"
                [attr.aria-activedescendant]="agentMentionPickerRef()?.activeOptionId() ?? null"
                [value]="goalDraft()"
                (input)="onGoalInput($event)"
                (keydown)="onGoalKeydown($event)"
                (paste)="onAgentPaste($event)"
              />
              <div class="dc-ag-goal-actions">
                <button
                  type="submit"
                  class="dc-ag-btn dc-ag-btn-accent"
                  [disabled]="goalDraft().trim().length === 0"
                >
                  <dc-icon name="sparkles" [size]="12" />
                  <span>{{ agent.agentMode() === 'plan' ? 'Plan Task' : 'Run Agent' }}</span>
                </button>
                <button
                  type="button"
                  class="dc-ag-btn dc-ag-btn-danger"
                  [disabled]="
                    agent.runStatus() === 'idle' ||
                    agent.runStatus() === 'completed' ||
                    agent.runStatus() === 'cancelled'
                  "
                  (click)="agent.cancelRun()"
                >
                  <dc-icon name="stop" [size]="12" />
                  <span>Cancel</span>
                </button>
              </div>
            </form>

            <div class="dc-ag-presets" role="group" aria-label="Quick agent tasks">
              @for (preset of quickGoals; track preset) {
                <button type="button" class="dc-ag-chip" (click)="runPresetGoal(preset)">
                  {{ preset }}
                </button>
              }
            </div>

            <div class="dc-ag-split">
              <section class="dc-ag-pane" aria-label="Live execution plan">
                <div class="dc-ag-pane-head">
                  <span class="dc-ag-pane-title">Plan Steps</span>
                  <span class="dc-ag-muted">{{ agent.activeGoal() }}</span>
                </div>
                <ol class="dc-ag-step-list">
                  @for (step of agent.planSteps(); track step.id) {
                    <li class="dc-ag-step-card" [attr.data-status]="step.status">
                      <dc-icon
                        [name]="stepIcon(step.status)"
                        [size]="13"
                        [tone]="stepTone(step.status)"
                      />
                      <div class="dc-ag-step-copy">
                        <div class="dc-ag-step-top">
                          <span class="dc-ag-strong">{{ step.index }}. {{ step.title }}</span>
                          @if (step.toolName) {
                            <span class="dc-ag-tag">{{ step.toolName }}</span>
                          }
                          @if (step.durationMs !== undefined) {
                            <span class="dc-ag-mono">{{ step.durationMs }} ms</span>
                          }
                        </div>
                        <p class="dc-ag-muted">{{ step.detail }}</p>
                      </div>
                    </li>
                  }
                </ol>

                @if (
                  agent.streamingThinkingText() ||
                  agent.streamingAssistantText() ||
                  streamingToolArgsList().length > 0 ||
                  agent.transcript().length > 0
                ) {
                  <div class="dc-ag-pane-head">
                    <span class="dc-ag-pane-title">Session Transcript</span>
                    <span class="dc-ag-tag">{{ agent.transcript().length }} msg(s)</span>
                  </div>
                  <div class="dc-ag-transcript">
                    @for (entry of agent.transcript(); track entry.id) {
                      <div class="dc-ag-transcript-item" [attr.data-kind]="entry.kind">
                        <div class="dc-ag-step-top">
                          <span class="dc-ag-tag">{{ entry.kind }}</span>
                          @if (entry.toolName) {
                            <span class="dc-ag-mono dc-ag-strong">{{ entry.toolName }}</span>
                          }
                          @if (entry.checkpointId; as cpId) {
                            <button
                              type="button"
                              class="dc-ag-btn dc-ag-push-right"
                              title="Restore files and rewind session back to this point"
                              (click)="agent.rollbackToCheckpoint(cpId)"
                            >
                              <dc-icon name="history" [size]="11" />
                              <span>Rollback to here</span>
                            </button>
                          }
                        </div>
                        <p class="dc-ag-transcript-text">{{ entry.text }}</p>
                      </div>
                    }
                    @if (agent.streamingThinkingText()) {
                      <div class="dc-ag-transcript-item" data-kind="thinking">
                        <span class="dc-ag-tag">thinking (live)</span>
                        <p class="dc-ag-muted">{{ agent.streamingThinkingText() }}</p>
                      </div>
                    }
                    @if (agent.streamingAssistantText()) {
                      <div class="dc-ag-transcript-item" data-kind="assistant">
                        <span class="dc-ag-tag">assistant (streaming)</span>
                        <p class="dc-ag-transcript-text">{{ agent.streamingAssistantText() }}</p>
                      </div>
                    }
                    @for (liveArg of streamingToolArgsList(); track liveArg.callId) {
                      <div class="dc-ag-transcript-item" data-kind="toolCall">
                        <span class="dc-ag-tag">tool args (streaming): {{ liveArg.toolName }}</span>
                        <code class="dc-ag-code-line">{{ liveArg.args }}</code>
                      </div>
                    }
                  </div>
                }
              </section>

              <section class="dc-ag-pane" aria-label="Tool call trace and checkpoints">
                <div class="dc-ag-pane-head">
                  <span class="dc-ag-pane-title">Tool Trace</span>
                  <span class="dc-ag-tag">{{ agent.toolTrace().length }} call(s)</span>
                </div>
                <ul class="dc-ag-trace-list">
                  @for (trace of agent.toolTrace(); track trace.id) {
                    <li class="dc-ag-trace-card" [attr.data-status]="trace.status">
                      <div class="dc-ag-step-top">
                        <span class="dc-ag-mono dc-ag-strong">{{ trace.toolName }}</span>
                        <span class="dc-ag-tag">{{ trace.risk }}</span>
                        <span class="dc-ag-tag">{{ trace.status }}</span>
                        <span class="dc-ag-mono dc-ag-push-right">{{ trace.timestamp }}</span>
                      </div>
                      <p class="dc-ag-muted">{{ trace.summary }}</p>
                      <code class="dc-ag-code-line">{{ trace.argumentsPreview }}</code>
                      @if (trace.outputPreview) {
                        <p class="dc-ag-output-line">{{ trace.outputPreview }}</p>
                      }
                    </li>
                  }
                </ul>

                <div class="dc-ag-pane-head">
                  <span class="dc-ag-pane-title">Checkpoints</span>
                  <span class="dc-ag-tag">{{ agent.checkpoints().length }}</span>
                </div>
                <ul class="dc-ag-cp-list">
                  @for (cp of agent.checkpoints(); track cp.id) {
                    <li class="dc-ag-cp-row">
                      <div class="dc-ag-step-copy">
                        <span class="dc-ag-strong">{{ cp.label }}</span>
                        <span class="dc-ag-muted">
                          {{ cp.id }} - {{ cp.createdAt }} - {{ cp.filesAffected }} file(s)
                        </span>
                      </div>
                      <button
                        type="button"
                        class="dc-ag-btn"
                        (click)="agent.rollbackToCheckpoint(cp.id)"
                      >
                        <dc-icon name="history" [size]="11" />
                        <span>{{ cp.restored ? 'Restored' : 'Restore' }}</span>
                      </button>
                    </li>
                  }
                </ul>
              </section>
            </div>
          }

          @case ('diffReview') {
            <div class="dc-ag-toolbar">
              <button
                type="button"
                class="dc-ag-btn dc-ag-btn-accent"
                [disabled]="agent.changeSetFiles().length === 0"
                (click)="agent.keepAll()"
              >
                <dc-icon name="check" [size]="12" />
                <span>Keep All</span>
              </button>
              @if (agent.isLiveMode()) {
                <button
                  type="button"
                  class="dc-ag-btn dc-ag-btn-accent"
                  [disabled]="agent.acceptedChangesCount() === 0"
                  title="Write accepted hunks/files atomically with Local History checkpoint and rollback on error"
                  (click)="agent.applyAcceptedChanges()"
                >
                  <dc-icon name="save" [size]="12" />
                  <span>Apply Accepted ({{ agent.acceptedChangesCount() }})</span>
                </button>
              }
              <button
                type="button"
                class="dc-ag-btn dc-ag-btn-danger"
                [disabled]="agent.changeSetFiles().length === 0"
                (click)="agent.revertAll()"
              >
                <dc-icon name="close" [size]="12" />
                <span>Revert All</span>
              </button>

              @if (selectedChangeFile(); as file) {
                <button type="button" class="dc-ag-btn" (click)="emitDiffReview(file)">
                  <dc-icon name="git-diff" [size]="12" />
                  <span>Open Diff</span>
                </button>
                <button type="button" class="dc-ag-btn" (click)="agent.acceptFile(file.id)">
                  <dc-icon name="check" [size]="12" tone="success" />
                  <span>Accept File</span>
                </button>
                <button type="button" class="dc-ag-btn" (click)="agent.rejectFile(file.id)">
                  <dc-icon name="close" [size]="12" tone="danger" />
                  <span>Reject File</span>
                </button>
                <button
                  type="button"
                  class="dc-ag-btn"
                  (click)="emitLocation(file.filePath, 1, file.relPath)"
                >
                  <dc-icon name="external-link" [size]="12" />
                  <span>Open File</span>
                </button>
              }
            </div>

            <div class="dc-ag-grid-split">
              <div class="dc-ag-grid-wrap">
                <dc-data-grid
                  [tableModel]="changeSetTableModel()"
                  [tableOptions]="changeSetTableOptions"
                  ariaLabel="Multi-file AI change set queue"
                />
              </div>

              @if (selectedChangeFile(); as file) {
                <div class="dc-ag-detail-box">
                  <div class="dc-ag-pane-head">
                    <span class="dc-ag-mono dc-ag-strong">{{ file.relPath }}</span>
                    <span class="dc-ag-tag">
                      +{{ file.linesAdded }} / -{{ file.linesRemoved }} ({{ file.status }})
                    </span>
                  </div>
                  <ul class="dc-ag-hunk-list">
                    @for (hunk of file.hunks; track hunk.id) {
                      <li class="dc-ag-hunk-row">
                        <code class="dc-ag-mono">{{ hunk.header }}</code>
                        <span class="dc-ag-tag">{{ hunk.status }}</span>
                        <div class="dc-ag-row-actions">
                          <button
                            type="button"
                            class="dc-ag-btn"
                            (click)="agent.acceptHunk(file.id, hunk.id)"
                          >
                            Accept Hunk
                          </button>
                          <button
                            type="button"
                            class="dc-ag-btn"
                            (click)="agent.rejectHunk(file.id, hunk.id)"
                          >
                            Reject Hunk
                          </button>
                        </div>
                      </li>
                    }
                  </ul>
                  <pre class="dc-ag-code-preview">{{ file.proposedContent }}</pre>
                </div>
              }
            </div>
          }

          @case ('codeReview') {
            <div class="dc-ag-toolbar">
              <label class="dc-ag-sr" for="dc-ag-review-scope">Code review scope</label>
              <select
                id="dc-ag-review-scope"
                class="dc-ag-select"
                [value]="agent.reviewScope()"
                (change)="onReviewScopeChange($event)"
              >
                <option value="uncommitted">Uncommitted Git Changes</option>
                <option value="branchVsBase">Current Branch vs. Base</option>
                <option value="activeFile">Active File</option>
                <option value="openPr">Open Pull Request</option>
              </select>

              <button type="button" class="dc-ag-btn dc-ag-btn-accent" (click)="agent.runReview()">
                <dc-icon name="refresh" [size]="12" />
                <span>Run Review</span>
              </button>

              <div class="dc-ag-row-actions" role="group" aria-label="Severity filter">
                @for (sev of severityOptions; track sev) {
                  <button
                    type="button"
                    class="dc-ag-chip"
                    [class.active]="agent.reviewSeverityFilter() === sev"
                    [attr.aria-pressed]="agent.reviewSeverityFilter() === sev"
                    (click)="agent.setReviewSeverityFilter(sev)"
                  >
                    {{ sev === 'all' ? 'All' : sev }}
                  </button>
                }
              </div>
            </div>

            <div class="dc-ag-grid-split">
              <div class="dc-ag-grid-wrap">
                <dc-data-grid
                  [tableModel]="reviewTableModel()"
                  [tableOptions]="reviewTableOptions"
                  ariaLabel="AI code review findings"
                />
              </div>

              @if (selectedReviewFinding(); as finding) {
                <div class="dc-ag-detail-box">
                  <div class="dc-ag-pane-head">
                    <span class="dc-ag-strong">{{ finding.title }}</span>
                    <div class="dc-ag-row-actions">
                      <button
                        type="button"
                        class="dc-ag-btn dc-ag-btn-accent"
                        [disabled]="finding.status === 'applied'"
                        (click)="agent.applySuggestedFix(finding.id)"
                      >
                        <dc-icon name="sparkles" [size]="12" />
                        <span>{{
                          finding.status === 'applied' ? 'Fix Queued' : 'Apply Suggested Fix'
                        }}</span>
                      </button>
                      <button
                        type="button"
                        class="dc-ag-btn"
                        [disabled]="finding.status === 'dismissed'"
                        (click)="agent.dismissFinding(finding.id)"
                      >
                        Dismiss
                      </button>
                      <button
                        type="button"
                        class="dc-ag-btn"
                        (click)="emitLocation(finding.filePath, finding.line, finding.title)"
                      >
                        <dc-icon name="file-code" [size]="12" />
                        <span>{{ finding.relPath }}:{{ finding.line }}</span>
                      </button>
                    </div>
                  </div>
                  <div class="dc-ag-detail-body">
                    <p class="dc-ag-muted">{{ finding.description }}</p>
                    <code class="dc-ag-code-line">Suggested fix: {{ finding.suggestedFix }}</code>
                  </div>
                </div>
              }
            </div>
          }

          @case ('codebaseQa') {
            <form class="dc-ag-goal-bar" (submit)="submitQaQuestion($event)">
              <label class="dc-ag-sr" for="dc-ag-qa-input"
                >Ask a codebase architecture question</label
              >
              <input
                id="dc-ag-qa-input"
                type="text"
                class="dc-ag-input"
                placeholder="Ask across crates/ and packages/ (returns verified file:line citations)..."
                [value]="qaDraft()"
                (input)="onQaInput($event)"
              />
              <button
                type="submit"
                class="dc-ag-btn dc-ag-btn-accent"
                [disabled]="qaDraft().trim().length === 0"
              >
                <dc-icon name="send" [size]="12" />
                <span>Ask</span>
              </button>
            </form>

            <div class="dc-ag-ignore-bar" aria-label=".dcaiignore excluded paths">
              <span class="dc-ag-muted">.dcaiignore:</span>
              @for (pat of agent.tokenBudget().ignoredPatterns; track pat) {
                <span class="dc-ag-tag">
                  <span>{{ pat }}</span>
                  <button
                    type="button"
                    class="dc-ag-tag-x"
                    [attr.aria-label]="'Remove ignore pattern ' + pat"
                    (click)="agent.removeIgnorePattern(pat)"
                  >
                    <dc-icon name="close" [size]="10" />
                  </button>
                </span>
              }
              <label class="dc-ag-sr" for="dc-ag-ignore-input">Add .dcaiignore pattern</label>
              <input
                id="dc-ag-ignore-input"
                type="text"
                class="dc-ag-input dc-ag-input-sm"
                placeholder="Add glob..."
                [value]="ignoreDraft()"
                (input)="onIgnoreInput($event)"
                (keydown.enter)="addIgnoreRule($event)"
              />
              <button type="button" class="dc-ag-btn" (click)="addIgnoreRule()">
                <dc-icon name="plus" [size]="11" />
                <span>Ignore</span>
              </button>
            </div>

            <div class="dc-ag-qa-list">
              @for (entry of agent.qaHistory(); track entry.id) {
                <article class="dc-ag-qa-card">
                  <div class="dc-ag-step-top">
                    <span class="dc-ag-strong">Q: {{ entry.question }}</span>
                    <span class="dc-ag-mono dc-ag-push-right">{{ entry.askedAt }}</span>
                  </div>
                  <p class="dc-ag-qa-answer">{{ entry.answer }}</p>
                  <div class="dc-ag-citations">
                    @for (src of entry.retrievalSources; track src) {
                      <span class="dc-ag-tag">{{ src }}</span>
                    }
                    @for (cit of entry.citations; track cit.id) {
                      <button
                        type="button"
                        class="dc-ag-cite-btn"
                        [title]="cit.excerpt"
                        (click)="emitCitation(cit)"
                      >
                        <dc-icon name="file-code" [size]="11" tone="accent" />
                        <span>{{ cit.relPath }}:{{ cit.line }}</span>
                      </button>
                    }
                  </div>
                </article>
              }
            </div>
          }
        }
      </div>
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

    .dc-ag-sr {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .dc-ag-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-ag-header {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-ag-title-row,
    .dc-ag-header-controls,
    .dc-ag-budget-row,
    .dc-ag-row-actions,
    .dc-ag-step-top,
    .dc-ag-citations {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-ag-title-row {
      justify-content: space-between;
    }

    .dc-ag-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-weight: 600;
    }

    .dc-ag-pill {
      padding: 1px 7px;
      border-radius: 999px;
      font-size: 10px;
      font-weight: 600;
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      border: 1px solid var(--dc-border-subtle);
    }

    .dc-ag-pill[data-status='awaitingApproval'],
    .dc-ag-pill[data-status='awaitingPlanApproval'],
    .dc-ag-pill[data-status='budgetPaused'] {
      background: color-mix(in oklab, var(--dc-warning) 18%, var(--dc-bg-surface));
      color: var(--dc-warning);
    }

    .dc-ag-pill[data-status='completed'] {
      background: color-mix(in oklab, var(--dc-success) 16%, var(--dc-bg-surface));
      color: var(--dc-success);
    }

    .dc-ag-pill[data-status='blocked'] {
      background: color-mix(in oklab, var(--dc-danger) 16%, var(--dc-bg-surface));
      color: var(--dc-danger);
    }

    .dc-ag-sandbox-ok {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      background: color-mix(in oklab, var(--dc-success) 14%, var(--dc-bg-surface));
      color: var(--dc-success);
      border-color: color-mix(in oklab, var(--dc-success) 40%, var(--dc-border-subtle));
    }

    .dc-ag-sandbox-warn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      background: color-mix(in oklab, var(--dc-warning) 16%, var(--dc-bg-surface));
      color: var(--dc-warning);
      border-color: color-mix(in oklab, var(--dc-warning) 42%, var(--dc-border-subtle));
    }

    .dc-ag-meter {
      flex: 1;
      min-width: 80px;
      max-width: 180px;
      height: 6px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      overflow: hidden;
    }

    .dc-ag-meter-fill {
      height: 100%;
      background: var(--dc-accent);
    }

    .dc-ag-approval {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 6px 10px;
      background: color-mix(in oklab, var(--dc-warning) 14%, var(--dc-bg-surface));
      border-bottom: 1px solid var(--dc-warning);
      flex-shrink: 0;
    }

    .dc-ag-approval-row,
    .dc-ag-plan-gate-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-ag-approval-preview {
      margin: 0;
      padding: 6px 8px;
      max-height: 140px;
      overflow: auto;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      white-space: pre-wrap;
    }

    .dc-ag-plan-gate {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      background: color-mix(in oklab, var(--dc-accent) 12%, var(--dc-bg-surface));
      border-bottom: 1px solid var(--dc-accent);
      flex-shrink: 0;
    }

    .dc-ag-plan-preview-list {
      margin: 0;
      padding-left: 18px;
      font-size: 11px;
      color: var(--dc-text);
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-ag-plan-revise-row,
    .dc-ag-mode-toggle {
      display: inline-flex;
      align-items: center;
      gap: 4px;
    }

    .dc-ag-plan-revise-row {
      display: flex;
    }

    .dc-ag-transcript {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px;
    }

    .dc-ag-transcript-item {
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-ag-transcript-text {
      margin: 0;
      font-size: 11.5px;
      line-height: 1.45;
      white-space: pre-wrap;
      word-break: break-word;
    }

    .dc-ag-approval-copy {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-ag-approval-title {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-ag-status {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-ag-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      padding: 3px 4px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-ag-tabs::-webkit-scrollbar {
      display: none;
    }

    .dc-ag-tab {
      position: relative;
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      padding: 3px 6px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
      flex: 1 1 0;
      min-width: 0;
    }

    @container (max-width: 340px) {
      .dc-ag-tab {
        padding: 3px 4px;
        gap: 3px;
        font-size: 10.5px;
      }

      .dc-ag-tab dc-icon {
        display: none;
      }

      .dc-ag-badge {
        padding: 0 4px;
        font-size: 9.5px;
      }
    }

    .dc-ag-tab:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-ag-tab[aria-selected='true'] {
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      border-color: var(--dc-border-subtle);
      border-bottom-color: var(--dc-accent);
    }

    .dc-ag-badge {
      padding: 0 5px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-ag-body {
      flex: 1;
      min-height: 0;
      display: flex;
      flex-direction: column;
      overflow: hidden;
    }

    .dc-ag-goal-bar,
    .dc-ag-toolbar,
    .dc-ag-presets,
    .dc-ag-ignore-bar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      flex-wrap: wrap;
      flex-shrink: 0;
    }

    .dc-ag-goal-actions {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      flex-shrink: 0;
    }

    @container (max-width: 380px) {
      .dc-ag-goal-bar {
        flex-direction: column;
        align-items: stretch;
      }

      .dc-ag-goal-actions {
        justify-content: flex-end;
      }
    }

    .dc-ag-input,
    .dc-ag-select {
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
    }

    .dc-ag-input {
      flex: 1;
      min-width: 0;
    }

    .dc-ag-input-sm {
      flex: none;
      width: 110px;
      min-width: 90px;
    }

    .dc-ag-input-xs {
      flex: none;
      width: 78px;
      min-width: 64px;
    }

    .dc-ag-budget-config {
      display: flex;
      align-items: center;
      gap: 10px;
      flex-wrap: wrap;
      padding-top: 4px;
      border-top: 1px solid var(--dc-border-subtle);
    }

    .dc-ag-budget-field {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-ag-btn,
    .dc-ag-chip,
    .dc-ag-cite-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-ag-chip {
      height: 22px;
      padding: 0 7px;
      color: var(--dc-text-muted);
    }

    .dc-ag-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
    }

    .dc-ag-chip.warn {
      border-color: var(--dc-warning);
      color: var(--dc-warning);
    }

    .dc-ag-btn-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-ag-btn-danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-ag-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-ag-tab:focus-visible,
    .dc-ag-btn:focus-visible,
    .dc-ag-chip:focus-visible,
    .dc-ag-cite-btn:focus-visible,
    .dc-ag-input:focus-visible,
    .dc-ag-select:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 1px;
    }

    .dc-ag-split {
      flex: 1;
      min-height: 0;
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(min(260px, 100%), 1fr));
      overflow: auto;
    }

    .dc-ag-pane {
      display: flex;
      flex-direction: column;
      border-bottom: 1px solid var(--dc-border-subtle);
      min-width: 0;
    }

    .dc-ag-pane:last-child {
      border-bottom: none;
    }

    @container (min-width: 540px) {
      .dc-ag-pane {
        border-bottom: none;
        border-right: 1px solid var(--dc-border-subtle);
      }

      .dc-ag-pane:last-child {
        border-right: none;
      }
    }

    .dc-ag-pane-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 5px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: wrap;
    }

    .dc-ag-pane-title,
    .dc-ag-strong {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-ag-step-list,
    .dc-ag-trace-list,
    .dc-ag-cp-list,
    .dc-ag-hunk-list {
      list-style: none;
      margin: 0;
      padding: 8px;
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-ag-step-card,
    .dc-ag-trace-card,
    .dc-ag-cp-row,
    .dc-ag-qa-card {
      padding: 7px 9px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
    }

    .dc-ag-step-card {
      display: flex;
      align-items: flex-start;
      gap: 7px;
    }

    .dc-ag-step-copy {
      flex: 1;
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-ag-cp-row,
    .dc-ag-hunk-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-ag-grid-split {
      flex: 1;
      min-height: 0;
      display: grid;
      grid-template-rows: minmax(0, 1fr) minmax(0, 0.9fr);
      overflow: hidden;
    }

    .dc-ag-grid-wrap {
      min-height: 0;
      overflow: hidden;
    }

    .dc-ag-detail-box {
      display: flex;
      flex-direction: column;
      gap: 6px;
      min-height: 0;
      border-top: 1px solid var(--dc-border);
      overflow: hidden;
      padding-bottom: 8px;
    }

    .dc-ag-detail-body {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      padding: 0 10px;
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-ag-code-line {
      display: block;
      margin: 2px 0 0;
      padding: 4px 7px;
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--syn-function);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow-x: auto;
    }

    .dc-ag-img-preview {
      max-width: 100%;
      max-height: 160px;
      object-fit: contain;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
    }

    .dc-ag-code-preview {
      flex: 1;
      min-height: 0;
      margin: 0 8px;
      padding: 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow: auto;
    }

    .dc-ag-qa-list {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      padding: 8px 10px;
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-ag-qa-answer {
      margin: 4px 0 6px;
      font-size: 12px;
      line-height: 1.45;
    }

    .dc-ag-tag {
      display: inline-flex;
      align-items: center;
      gap: 3px;
      padding: 1px 6px;
      border-radius: 3px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-ag-tag-warn {
      border-color: var(--dc-warning);
      color: var(--dc-warning);
    }

    .dc-ag-tag-x {
      display: inline-flex;
      align-items: center;
      border: 0;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      padding: 0;
    }

    .dc-ag-muted {
      margin: 0;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-ag-output-line {
      margin: 3px 0 0;
      font-size: 11px;
      color: var(--syn-string);
      font-family: var(--dc-font-mono);
    }

    .dc-ag-mono {
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-ag-push-right {
      margin-left: auto;
    }

    .dc-ag-setup {
      display: flex;
      align-items: center;
      justify-content: space-between;
      flex-wrap: wrap;
      gap: 8px;
      padding: 8px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-elevated);
      color: var(--dc-text);
      flex-shrink: 0;
    }

    .dc-ag-cli-notice,
    .dc-ag-sandbox-notice {
      display: flex;
      align-items: flex-start;
      gap: 6px;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-warning);
      background: color-mix(in oklab, var(--dc-warning) 10%, var(--dc-bg-surface));
      color: var(--dc-text);
      font-size: 11px;
      line-height: 1.4;
      flex-shrink: 0;
    }
  `,
})
export class AiAgentPanelComponent {
  readonly agent = inject(AiAgentService);

  readonly initialTab = input<AiAgentPanelTab>('agent');
  readonly workspaceName = input<string>('dev-commander');
  readonly workspaceRoot = input<string>('');
  readonly activeFilePath = input<string>('');
  readonly activeSelection = input<string>('');
  readonly openTabPaths = input<readonly string[]>([]);

  readonly openLocation = output<AiAgentLocationEvent>();
  readonly openDiffReview = output<AiDiffReviewRequest>();
  readonly filesModified = output<readonly AiDiskFileSyncEvent[]>();
  readonly openAiSetupRequested = output<void>();

  readonly tabs = AGENT_TABS;
  readonly severityOptions = SEVERITY_OPTIONS;
  readonly quickGoals = QUICK_GOALS;

  readonly activeTab = signal<AiAgentPanelTab>('agent');
  readonly aiAssistant = inject(AiAssistantService);
  readonly agentMentionPickerRef = viewChild(MentionPickerComponent);
  readonly agentMentionOpen = signal<boolean>(false);
  readonly agentMentionQuery = signal<string>('');
  readonly agentMentionTriggerIndex = signal<number>(-1);
  readonly agentDragOver = signal<boolean>(false);
  readonly agentContextDrawerOpen = signal<boolean>(false);
  readonly agentContextDrawerTab = signal<ContextDrawerTab>('rules');
  readonly inspectedAgentContextId = signal<string | null>(null);

  readonly inspectedAgentItem = computed<ContextItem | null>(() => {
    const id = this.inspectedAgentContextId();
    if (!id) {
      return null;
    }
    return this.agent.agentContextItems().find((i) => i.id === id) ?? null;
  });

  readonly agentReferencedPaths = computed<readonly string[]>(() => {
    const out: string[] = [];
    const active = this.activeFilePath().trim();
    if (active) {
      out.push(active);
    }
    for (const item of this.agent.agentContextItems()) {
      if (item.included && item.path) {
        out.push(item.path);
      }
    }
    return out;
  });
  readonly goalDraft = signal<string>('');
  readonly planFeedbackDraft = signal<string>('');
  readonly showBudgetSettings = signal<boolean>(false);
  readonly showAcpSettings = signal<boolean>(false);
  readonly acpRegistryUrlDraft = signal<string>('');
  readonly customAcpNameDraft = signal<string>('');
  readonly customAcpCmdDraft = signal<string>('');
  readonly customAcpArgsDraft = signal<string>('');
  readonly qaDraft = signal<string>('');
  readonly ignoreDraft = signal<string>('');
  readonly selectedChangeIndex = signal<number>(0);
  readonly selectedReviewIndex = signal<number>(0);

  readonly latestCheckpoint = computed(() => this.agent.checkpoints()[0] ?? null);

  readonly customAcpAgentEntries = computed(() =>
    Object.entries(this.agent.acpRegistrySettings().agentServers).map(([name, spec]) => ({
      name,
      command: spec.command,
      args: spec.args,
    })),
  );

  readonly activeFileBasename = computed(() => {
    const raw = this.activeFilePath().trim().replace(/\\/g, '/');
    const idx = raw.lastIndexOf('/');
    return idx >= 0 ? raw.slice(idx + 1) : raw;
  });

  readonly streamingToolArgsList = computed(() =>
    Object.entries(this.agent.streamingToolArgsByCallId()).map(([callId, entry]) => ({
      callId,
      toolName: entry.toolName,
      args: entry.args,
    })),
  );

  readonly selectedChangeFile = computed<AiChangeSetFile | null>(() => {
    const files = this.agent.changeSetFiles();
    return files[this.selectedChangeIndex()] ?? files[0] ?? null;
  });

  readonly selectedReviewFinding = computed<AiReviewFindingItem | null>(() => {
    const list = this.agent.filteredReviewFindings();
    return list[this.selectedReviewIndex()] ?? list[0] ?? null;
  });

  readonly runStatusLabel = computed<string>(() => {
    switch (this.agent.runStatus()) {
      case 'idle':
        return 'Idle';
      case 'planning':
        return 'Planning';
      case 'awaitingPlanApproval':
        return 'Plan Review';
      case 'running':
        return 'Running';
      case 'awaitingApproval':
        return 'Awaiting Approval';
      case 'budgetPaused':
        return 'Budget Limit';
      case 'paused':
        return 'Paused';
      case 'completed':
        return 'Completed';
      case 'cancelled':
        return 'Cancelled';
      case 'blocked':
        return 'Restricted';
    }
  });

  readonly changeSetTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      this.selectedChangeIndex.set(rowIndex);
    },
  );

  readonly changeSetTableModel = computed<TableModelIf>(() => {
    const rows = this.agent.changeSetFiles().map((file) => ({
      file: file.relPath,
      diff: `+${file.linesAdded} / -${file.linesRemoved}`,
      status: file.status.toUpperCase(),
      summary: file.summary,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'file', headerLabel: 'File', width: px140 }),
        ColumnDef.create({ property: 'diff', headerLabel: '+ / -', width: px70 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px70 }),
        ColumnDef.create({ property: 'summary', headerLabel: 'Summary', width: px140 }),
      ],
    });
  });

  readonly reviewTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      this.selectedReviewIndex.set(rowIndex);
    },
  );

  readonly reviewTableModel = computed<TableModelIf>(() => {
    const rows = this.agent.filteredReviewFindings().map((finding) => ({
      severity: finding.severity.toUpperCase(),
      category: finding.category,
      location: `${finding.relPath}:${finding.line}`,
      title: finding.title,
      status: finding.status.toUpperCase(),
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'severity', headerLabel: 'Severity', width: px80 }),
        ColumnDef.create({ property: 'category', headerLabel: 'Category', width: px120 }),
        ColumnDef.create({ property: 'location', headerLabel: 'Location', width: px180 }),
        ColumnDef.create({ property: 'title', headerLabel: 'Finding', width: px220 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px80 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      this.activeTab.set(this.initialTab());
    });
    effect(() => {
      const root = this.workspaceRoot().trim();
      if (root) {
        this.agent.setWorkspaceRoot(root);
      }
    });
    effect(() => {
      const followLoc = this.agent.followLocationEvent();
      if (followLoc && this.agent.followAgent()) {
        this.openLocation.emit(followLoc);
      }
    });
    effect(() => {
      const modified = this.agent.diskFilesModified();
      if (modified.length > 0) {
        this.filesModified.emit(modified);
      }
    });
  }

  tabBadgeCount(tab: AiAgentPanelTab): number {
    switch (tab) {
      case 'agent':
        return this.agent.planSteps().length;
      case 'diffReview':
        return this.agent.pendingChangesCount();
      case 'codeReview':
        return this.agent.openReviewCount();
      case 'codebaseQa':
        return this.agent.qaHistory().length;
    }
  }

  onTabsKeydown(event: KeyboardEvent): void {
    handleRovingTablistKeydown(
      event,
      this.tabs.map((t) => t.id),
      this.activeTab(),
      (nextTab) => this.activeTab.set(nextTab),
    );
  }

  onAgentBackendChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    this.agent.selectAgentBackend(select.value || 'builtin');
  }

  onAcpModeChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    if (select.value) {
      void this.agent.setAcpMode(select.value);
    }
  }

  acpAgentOptionLabel(acp: AcpAgentDescriptor): string {
    if (acp.installed) {
      return acp.name;
    }
    if (acp.available) {
      return `${acp.name} (via ${acp.requiresRuntime ?? 'runtime'})`;
    }
    return `${acp.name} (not installed)`;
  }

  onAcpConfigOptionChange(configId: string, event: Event): void {
    const select = event.target as HTMLSelectElement;
    if (select.value) {
      void this.agent.setAcpConfigOption(configId, select.value, false);
    }
  }

  onAcpBooleanOptionChange(configId: string, event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    void this.agent.setAcpConfigOption(configId, checked ? 'true' : 'false', true);
  }

  onAcpMcpSettingToggle(key: 'useCustomMcp' | 'useIdeMcp', event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    const prev = this.agent.acpRegistrySettings();
    void this.agent.saveAcpRegistrySettings({
      ...prev,
      defaultMcpSettings: {
        ...prev.defaultMcpSettings,
        [key]: checked,
      },
    });
  }

  insertAcpCommand(cmdName: string): void {
    const clean = cmdName.trim().replace(/^\/+/, '');
    if (!clean) {
      return;
    }
    const cur = this.goalDraft().trim();
    this.goalDraft.set(cur ? `/${clean} ${cur}` : `/${clean} `);
  }

  attachActiveFile(): void {
    const path = this.activeFilePath().trim();
    if (!path) {
      return;
    }
    const already = this.agent.acpAttachments().some((a) => a.path === path);
    if (already) {
      return;
    }
    this.agent.addAcpAttachment({
      kind: 'file',
      path,
      name: this.activeFileBasename(),
    });
  }

  onAcpRegistryToggle(event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    const prev = this.agent.acpRegistrySettings();
    const url = this.acpRegistryUrlDraft().trim() || prev.registryUrl;
    void this.agent.saveAcpRegistrySettings({
      ...prev,
      publicRegistryEnabled: checked,
      registryUrl: url,
    });
  }

  onAcpRegistryUrlInput(event: Event): void {
    this.acpRegistryUrlDraft.set((event.target as HTMLInputElement).value);
  }

  fetchPublicAcpRegistry(): void {
    const url = this.acpRegistryUrlDraft().trim() || this.agent.acpRegistrySettings().registryUrl;
    void this.agent.fetchAcpPublicRegistry(url);
  }

  onCustomAcpNameInput(event: Event): void {
    this.customAcpNameDraft.set((event.target as HTMLInputElement).value);
  }

  onCustomAcpCmdInput(event: Event): void {
    this.customAcpCmdDraft.set((event.target as HTMLInputElement).value);
  }

  onCustomAcpArgsInput(event: Event): void {
    this.customAcpArgsDraft.set((event.target as HTMLInputElement).value);
  }

  addCustomAcpAgent(): void {
    const name = this.customAcpNameDraft().trim();
    const cmd = this.customAcpCmdDraft().trim();
    const args = this.customAcpArgsDraft()
      .trim()
      .split(/\s+/)
      .filter((a) => a.length > 0);
    if (!name || !cmd) {
      return;
    }
    void this.agent.addCustomAcpAgent(name, cmd, args).then((ok) => {
      if (ok) {
        this.customAcpNameDraft.set('');
        this.customAcpCmdDraft.set('');
        this.customAcpArgsDraft.set('');
      }
    });
  }

  onPolicyChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    this.agent.setApprovalPolicy(select.value as AgentApprovalPolicy);
  }

  onProviderChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    if (select.value) {
      this.agent.selectProvider(select.value);
    }
  }

  onModelChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    if (select.value) {
      this.agent.setActiveModel(select.value);
    }
  }

  onReviewScopeChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    this.agent.setReviewScope(select.value as AiReviewScope);
  }

  onGoalInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    const val = inputEl.value;
    this.goalDraft.set(val);

    const caret = inputEl.selectionStart ?? val.length;
    const prefix = val.slice(0, caret);
    const match = /(?:^|\s)@([^\n]*)$/.exec(prefix);
    if (match) {
      this.agentMentionTriggerIndex.set(prefix.lastIndexOf('@'));
      this.agentMentionQuery.set(match[1] ?? '');
      this.agentMentionOpen.set(true);
    } else if (this.agentMentionTriggerIndex() >= 0) {
      this.closeAgentMentionPicker();
    }
  }

  onGoalKeydown(event: KeyboardEvent): void {
    if (this.agentMentionOpen() && this.agentMentionPickerRef()?.handleKeydown(event)) {
      return;
    }
  }

  openAgentMentionPicker(): void {
    this.agentMentionQuery.set('');
    this.agentMentionTriggerIndex.set(-1);
    this.agentMentionOpen.set(true);
  }

  closeAgentMentionPicker(): void {
    this.agentMentionOpen.set(false);
    this.agentMentionQuery.set('');
    this.agentMentionTriggerIndex.set(-1);
  }

  toggleAgentContextDrawer(tab: ContextDrawerTab): void {
    if (this.agentContextDrawerOpen() && this.agentContextDrawerTab() === tab) {
      this.agentContextDrawerOpen.set(false);
      return;
    }
    this.agentContextDrawerTab.set(tab);
    this.agentContextDrawerOpen.set(true);
    void this.aiAssistant.refreshActiveRules(this.agentReferencedPaths());
    void this.aiAssistant.refreshProjectMemories();
  }

  formatAgentItemTokens(item: ContextItem): string {
    return formatContextTokens(item.tokenEstimate ?? estimateContextTokens(item.content));
  }

  toggleInspectedAgentItem(id: string): void {
    this.inspectedAgentContextId.update((cur) => (cur === id ? null : id));
  }

  async onAgentMentionPicked(request: ResolveMentionRequest): Promise<void> {
    const triggerIdx = this.agentMentionTriggerIndex();
    if (triggerIdx >= 0) {
      const before = this.goalDraft().slice(0, triggerIdx).trimEnd();
      this.goalDraft.set(before ? `${before} ` : '');
    }
    this.closeAgentMentionPicker();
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
          ? this.activeFilePath() || undefined
          : request.target,
    };
    const resolved = await this.aiAssistant.resolveMentionOnly(enriched);
    if (resolved) {
      this.agent.attachAgentContextItem(resolved);
    }
  }

  onAgentDragOver(event: DragEvent): void {
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'copy';
    }
    this.agentDragOver.set(true);
  }

  async onAgentDrop(event: DragEvent): Promise<void> {
    event.preventDefault();
    this.agentDragOver.set(false);
    const dt = event.dataTransfer;
    if (!dt) {
      return;
    }
    const payload = parseDragContextPayload(dt.getData(DC_CONTEXT_DRAG_MIME));
    if (payload) {
      const item = await this.aiAssistant.resolveDroppedContextOnly(payload);
      if (item) {
        this.agent.attachAgentContextItem(item);
      }
      return;
    }
    if (dt.files && dt.files.length > 0) {
      for (const file of Array.from(dt.files)) {
        if (file.type.startsWith('image/')) {
          this.attachAgentImageFile(file);
        }
      }
      return;
    }
    const plain = dt.getData('text/plain').trim();
    if (plain && !plain.includes('\n')) {
      const item = await this.aiAssistant.resolveMentionOnly({ kind: 'file', target: plain });
      if (item) {
        this.agent.attachAgentContextItem(item);
      }
    }
  }

  onAgentPaste(event: ClipboardEvent): void {
    const items = event.clipboardData?.items;
    if (!items) {
      return;
    }
    for (const item of Array.from(items)) {
      if (item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) {
          event.preventDefault();
          this.attachAgentImageFile(file);
        }
      }
    }
  }

  private attachAgentImageFile(file: File): void {
    const reader = new FileReader();
    reader.onload = () => {
      const dataUrl = typeof reader.result === 'string' ? reader.result : '';
      if (!dataUrl) {
        return;
      }
      void this.aiAssistant
        .resolveMentionOnly({
          kind: 'image',
          label: `@image:${file.name || 'pasted'}`,
          inlinePayload: dataUrl,
          mimeType: file.type || 'image/png',
        })
        .then((resolved) => {
          if (resolved) {
            this.agent.attachAgentContextItem(resolved);
          }
        });
    };
    reader.readAsDataURL(file);
  }

  onSessionChange(event: Event): void {
    const select = event.target as HTMLSelectElement;
    if (!select.value) {
      this.agent.startNewSession();
    } else {
      void this.agent.loadSession(select.value);
    }
  }

  onPlanFeedbackInput(event: Event): void {
    this.planFeedbackDraft.set((event.target as HTMLInputElement).value);
  }

  submitPlanRevision(): void {
    const feedback = this.planFeedbackDraft().trim();
    if (!feedback) {
      return;
    }
    this.agent.revisePlan(feedback);
    this.planFeedbackDraft.set('');
  }

  formatCost(usd: number): string {
    return `$${usd.toFixed(4)}`;
  }

  onBudgetTokensChange(event: Event): void {
    const raw = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(raw) && raw >= 1_000) {
      this.agent.setBudgetConfig({ maxTokens: Math.round(raw) });
    }
  }

  onBudgetCostChange(event: Event): void {
    const val = (event.target as HTMLInputElement).value.trim();
    if (!val) {
      this.agent.setBudgetConfig({ maxCostUsd: null });
      return;
    }
    const raw = Number(val);
    if (Number.isFinite(raw) && raw >= 0) {
      this.agent.setBudgetConfig({ maxCostUsd: raw });
    }
  }

  onBudgetDurationChange(event: Event): void {
    const val = (event.target as HTMLInputElement).value.trim();
    if (!val) {
      this.agent.setBudgetConfig({ maxDurationSecs: null });
      return;
    }
    const raw = Number(val);
    if (Number.isFinite(raw) && raw >= 10) {
      this.agent.setBudgetConfig({ maxDurationSecs: Math.round(raw) });
    }
  }

  submitGoal(event: Event): void {
    event.preventDefault();
    const goal = this.goalDraft().trim();
    if (!goal) {
      return;
    }
    this.agent.runGoal(goal);
    this.goalDraft.set('');
  }

  runPresetGoal(preset: string): void {
    this.agent.runGoal(preset);
  }

  onQaInput(event: Event): void {
    this.qaDraft.set((event.target as HTMLInputElement).value);
  }

  submitQaQuestion(event: Event): void {
    event.preventDefault();
    const question = this.qaDraft().trim();
    if (!question) {
      return;
    }
    this.agent.askCodebase(question);
    this.qaDraft.set('');
  }

  onIgnoreInput(event: Event): void {
    this.ignoreDraft.set((event.target as HTMLInputElement).value);
  }

  addIgnoreRule(event?: Event): void {
    event?.preventDefault();
    const pattern = this.ignoreDraft().trim();
    if (!pattern) {
      return;
    }
    this.agent.addIgnorePattern(pattern);
    this.ignoreDraft.set('');
  }

  emitDiffReview(file: AiChangeSetFile): void {
    this.openDiffReview.emit(this.agent.createDiffReviewRequest(file));
  }

  emitLocation(filePath: string, line: number, label?: string): void {
    this.openLocation.emit({ filePath, line, column: 1, label });
  }

  emitCitation(citation: CodebaseQaCitation): void {
    this.openLocation.emit({
      filePath: citation.filePath,
      line: citation.line,
      column: 1,
      label: citation.symbol ?? citation.relPath,
    });
  }

  formatTokens(count: number): string {
    return count >= 1000 ? `${(count / 1000).toFixed(1)}k` : String(count);
  }

  stepIcon(status: AgentStepStatus): DcIconName {
    switch (status) {
      case 'completed':
        return 'check-circle';
      case 'running':
        return 'play';
      case 'failed':
        return 'error';
      case 'skipped':
        return 'warning';
      case 'pending':
        return 'info';
    }
  }

  stepTone(status: AgentStepStatus): DcIconTone {
    switch (status) {
      case 'completed':
        return 'success';
      case 'running':
        return 'accent';
      case 'failed':
        return 'danger';
      case 'skipped':
        return 'warning';
      case 'pending':
        return 'muted';
    }
  }

  private createRowSelectionOptions(
    onRowSelected: (rowIndex: number) => void,
  ): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          onRowSelected(indices[0]);
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
