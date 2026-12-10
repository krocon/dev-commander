import { Component, effect, inject, input, output, signal } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  CollabAvailableAgentSession,
  CollabAvailableTerminal,
  CollabFollowChangedEvent,
  CollabOpenLocationEvent,
  CollabOpenSharedBufferEvent,
  CollabRole,
  CollabSharedAccess,
} from './collab.models';
import { CollabService } from './collab.service';
import { CollabSessionSetupComponent } from './collab-session-setup.component';
import { CollabSharedViewsComponent } from './collab-shared-views.component';

const GUEST_ROLE_OPTIONS: readonly {
  readonly value: Exclude<CollabRole, 'host'>;
  readonly label: string;
}[] = [
  { value: 'readOnly', label: 'Read-Only' },
  { value: 'readWrite', label: 'Read-Write' },
];

const SHARE_ACCESS_OPTIONS: readonly {
  readonly value: CollabSharedAccess;
  readonly label: string;
}[] = [
  { value: 'off', label: 'Off' },
  { value: 'readOnly', label: 'Read-Only' },
  { value: 'readWrite', label: 'Read-Write' },
];

@Component({
  selector: 'dc-collab-panel',
  imports: [DcIconComponent, CollabSessionSetupComponent, CollabSharedViewsComponent],
  host: {
    class: 'dc-collab-panel-host',
  },
  template: `
    <section class="dc-collab-panel" aria-label="Realtime Collaboration and Live Share">
      <header class="dc-collab-header">
        <div class="dc-collab-title-group">
          <dc-icon name="users" [size]="15" tone="accent" />
          <span class="dc-collab-title">Live Share</span>
          <span
            class="dc-policy-badge"
            title="End-to-end encrypted session with .dccollabignore secret filter"
          >
            <dc-icon name="shield" [size]="12" tone="success" />
            <span>{{ collab.ignorePatterns().length }} secret rules</span>
          </span>
        </div>

        <div class="dc-collab-actions" role="toolbar" aria-label="Collaboration session controls">
          @if (collab.sessionActive()) {
            @if (collab.inviteUrl()) {
              <button
                type="button"
                class="dc-btn"
                data-testid="collab-copy-invite-btn"
                (click)="copyInviteLink()"
              >
                <dc-icon [name]="inviteCopied() ? 'check' : 'copy'" [size]="13" />
                <span>{{ inviteCopied() ? 'Copied' : 'Copy Invite' }}</span>
              </button>
            }
            @if (collab.isHost()) {
              <button type="button" class="dc-btn" (click)="collab.spotlightAll()">
                <dc-icon name="share" [size]="13" />
                <span>Spotlight All</span>
              </button>
            }
            <button
              type="button"
              class="dc-btn dc-btn-danger"
              data-testid="collab-end-session-btn"
              (click)="collab.endSession()"
            >
              <dc-icon name="stop" [size]="12" />
              <span>{{ collab.isGuest() ? 'Leave' : 'End Session' }}</span>
            </button>
          } @else {
            <button
              type="button"
              class="dc-btn-primary"
              (click)="
                collab.startSession('You (Host)', { workspaceRoot: workspaceRoot() || null })
              "
            >
              <dc-icon name="play" [size]="12" />
              <span>Quick Start</span>
            </button>
          }
        </div>
      </header>

      @if (collab.sessionActive()) {
        <div class="dc-session-strip" data-testid="collab-session-strip">
          <dc-icon name="lock" [size]="12" tone="success" />
          <span>{{ collab.transportLabel() }}</span>
          @if (collab.inviteToken(); as token) {
            <code class="dc-token-pill">{{ token }}</code>
          }
          <span class="dc-muted">Rust CRDT · Per-site local undo</span>
        </div>
      }

      @if (collab.statusMessage(); as status) {
        <div class="dc-status-banner" role="status" aria-live="polite">
          <dc-icon name="info" [size]="12" tone="accent" />
          <span>{{ status }}</span>
        </div>
      }

      @if (collab.followingParticipant(); as target) {
        <div class="dc-follow-banner">
          <span class="dc-follow-copy">
            <span class="dc-swatch" [style.background]="'var(' + target.colorToken + ')'"></span>
            <span>
              {{ collab.followPaused() ? 'Follow paused:' : 'Following' }}
              <strong>{{ target.name }}</strong>
              ({{ target.activeFile }}:{{ target.line }})
            </span>
          </span>
          <div class="dc-btn-row">
            @if (collab.followPaused()) {
              <button type="button" class="dc-btn-primary" (click)="collab.resumeFollow()">
                Resume Follow
              </button>
            } @else {
              <button type="button" class="dc-btn" (click)="collab.pauseFollow()">Pause</button>
            }
            <button type="button" class="dc-btn" (click)="onToggleFollow(target.id)">
              Unfollow
            </button>
          </div>
        </div>
      }

      @if (collab.pendingRequests().length > 0) {
        <section class="dc-approval-banner" aria-label="Pending guest approvals">
          @for (req of collab.pendingRequests(); track req.id) {
            <div class="dc-approval-row" [attr.data-testid]="'collab-pending-' + req.id">
              <div class="dc-approval-meta">
                <dc-icon name="shield-alert" [size]="14" tone="warning" />
                <div>
                  <strong>{{ req.name }}</strong>
                  <span class="dc-muted"> ({{ req.email }})</span>
                  <div class="dc-muted">
                    Fingerprint: <code>{{ req.fingerprint }}</code>
                  </div>
                </div>
              </div>
              <div class="dc-btn-row">
                <button
                  type="button"
                  class="dc-btn-primary"
                  data-testid="collab-approve-rw-btn"
                  (click)="collab.approveGuest(req.id, 'readWrite')"
                >
                  <dc-icon name="check" [size]="12" />
                  <span>Approve Edit</span>
                </button>
                <button
                  type="button"
                  class="dc-btn"
                  data-testid="collab-approve-ro-btn"
                  (click)="collab.approveGuest(req.id, 'readOnly')"
                >
                  <span>Read-Only</span>
                </button>
                <button
                  type="button"
                  class="dc-btn dc-btn-danger"
                  (click)="collab.rejectGuest(req.id)"
                >
                  <dc-icon name="close" [size]="12" />
                  <span>Reject</span>
                </button>
              </div>
            </div>
          }
        </section>
      }

      <div class="dc-collab-scroll">
        @if (!collab.sessionActive()) {
          <dc-collab-session-setup
            [workspaceRoot]="workspaceRoot()"
            (openSettingsRequested)="openSettingsRequested.emit()"
          />
        }

        <section class="dc-section" aria-label="Session participants">
          <div class="dc-section-head">
            <strong>Participants ({{ collab.participants().length }})</strong>
            @if (!collab.isDesktopRuntime() && collab.sessionActive()) {
              <button type="button" class="dc-btn-subtle" (click)="collab.simulateIncomingGuest()">
                + Simulate Guest
              </button>
            }
          </div>

          <div class="dc-list">
            @if (collab.participants().length === 0) {
              <div class="dc-muted">
                No active Live Share session. Start a host session or join via invite link above.
              </div>
            }
            @for (p of collab.participants(); track p.id) {
              <div class="dc-participant-row">
                <span
                  class="dc-swatch"
                  [style.background]="'var(' + p.colorToken + ')'"
                  [title]="p.colorToken"
                ></span>

                <div class="dc-participant-meta">
                  <div class="dc-participant-name">
                    <strong>{{ p.name }}</strong>
                    @if (p.role === 'host') {
                      <span class="dc-pill">Host</span>
                    } @else if (p.isLocal) {
                      <span class="dc-pill">You ({{ p.role }})</span>
                    }
                  </div>
                  @if (p.activeFile) {
                    <button
                      type="button"
                      class="dc-loc-link"
                      (click)="emitOpenLocation(p.activeFile, p.line)"
                    >
                      <dc-icon name="file-code" [size]="11" />
                      <span>{{ p.activeFile }}:{{ p.line }}</span>
                    </button>
                  }
                </div>

                @if (!p.isLocal) {
                  <div class="dc-participant-controls">
                    @if (collab.isHost() || !collab.isDesktopRuntime()) {
                      <label class="dc-sr-only" [for]="'dc-role-' + p.id">
                        Role for {{ p.name }}
                      </label>
                      <select
                        [id]="'dc-role-' + p.id"
                        class="dc-select"
                        [value]="p.role === 'readOnly' ? 'readOnly' : 'readWrite'"
                        (change)="onRoleChange(p.id, $event)"
                      >
                        @for (opt of roleOptions; track opt.value) {
                          <option [value]="opt.value">{{ opt.label }}</option>
                        }
                      </select>

                      <button
                        type="button"
                        class="dc-btn"
                        [class.active]="p.canRunTerminal"
                        [attr.aria-pressed]="p.canRunTerminal"
                        title="Grant or revoke shared terminal write access"
                        (click)="collab.setTerminalWrite(p.id, !p.canRunTerminal)"
                      >
                        <dc-icon name="terminal" [size]="12" />
                        <span>{{ p.canRunTerminal ? 'Term RW' : 'Term RO' }}</span>
                      </button>
                    }

                    <button
                      type="button"
                      class="dc-btn"
                      [class.active]="collab.followingParticipantId() === p.id"
                      [attr.aria-pressed]="collab.followingParticipantId() === p.id"
                      (click)="onToggleFollow(p.id)"
                    >
                      <dc-icon name="eye" [size]="12" />
                      <span>{{
                        collab.followingParticipantId() === p.id ? 'Following' : 'Follow'
                      }}</span>
                    </button>

                    @if (collab.isHost() || !collab.isDesktopRuntime()) {
                      <button
                        type="button"
                        class="dc-btn dc-btn-danger"
                        [attr.aria-label]="'Kick ' + p.name"
                        (click)="collab.kickParticipant(p.id)"
                      >
                        <dc-icon name="close" [size]="12" />
                        <span>Kick</span>
                      </button>
                    }
                  </div>
                }
              </div>
            }
          </div>
        </section>

        @if (collab.sessionActive()) {
          <dc-collab-shared-views
            [availableTerminals]="availableTerminals()"
            [availableAgentSessions]="availableAgentSessions()"
            [workspaceRoot]="workspaceRoot()"
            (openLocation)="openLocation.emit($event)"
            (openSharedBuffer)="openSharedBuffer.emit($event)"
            (refreshAgentSessionsRequested)="refreshAgentSessionsRequested.emit()"
          />
        }

        <section class="dc-section" aria-label="Shared IDE resources and exclusions">
          <div class="dc-section-head">
            <strong>Security &amp; Exclusions ({{ collab.activeSharedCount() }} shared)</strong>
          </div>

          @if (collab.sharedResources().length > 0) {
            <div class="dc-list">
              @for (res of collab.sharedResources(); track res.id) {
                <div class="dc-resource-row">
                  <dc-icon
                    [name]="resourceIcon(res.kind)"
                    [size]="13"
                    [tone]="res.shared ? 'accent' : 'muted'"
                  />
                  <div class="dc-resource-meta">
                    <strong>{{ res.label }}</strong>
                    <span class="dc-muted">{{ res.detail }}</span>
                  </div>
                  <label class="dc-sr-only" [for]="'dc-res-' + res.id">
                    Share mode for {{ res.label }}
                  </label>
                  <select
                    [id]="'dc-res-' + res.id"
                    class="dc-select"
                    [disabled]="!collab.sessionActive()"
                    [value]="res.access"
                    (change)="onResourceAccessChange(res.id, $event)"
                  >
                    @for (opt of accessOptions; track opt.value) {
                      <option [value]="opt.value">{{ opt.label }}</option>
                    }
                  </select>
                </div>
              }
            </div>
          }

          <div class="dc-ignore-block">
            <div class="dc-ignore-head">
              <dc-icon name="lock" [size]="12" tone="warning" />
              <span>.dccollabignore (Host-Enforced, Never Transmitted)</span>
            </div>
            <div class="dc-ignore-pills">
              @for (pat of collab.ignorePatterns(); track pat) {
                <code class="dc-ignore-pill">{{ pat }}</code>
              }
            </div>
          </div>
        </section>

        <section class="dc-section dc-chat-section" aria-label="Session chat">
          <div class="dc-section-head">
            <strong>Session Chat</strong>
          </div>

          <div class="dc-chat-log" role="log" aria-label="Collaboration chat messages">
            @for (msg of collab.chatMessages(); track msg.id) {
              <div class="dc-chat-entry">
                <div class="dc-chat-meta">
                  <span
                    class="dc-swatch-sm"
                    [style.background]="'var(' + msg.colorToken + ')'"
                  ></span>
                  <strong>{{ msg.senderName }}</strong>
                  <span class="dc-muted">{{ msg.timestamp }}</span>
                </div>
                <p class="dc-chat-text">{{ msg.text }}</p>
                @if (msg.codeRef; as ref) {
                  <button
                    type="button"
                    class="dc-ref-pill"
                    (click)="emitOpenLocation(ref.filePath, ref.lineNumber)"
                  >
                    <dc-icon name="external-link" [size]="11" />
                    <span>{{ ref.filePath }}:{{ ref.lineNumber }}</span>
                  </button>
                }
              </div>
            }
          </div>

          <form class="dc-chat-form" (submit)="submitChat($event)">
            <label class="dc-sr-only" for="dc-collab-chat-input">
              Send collaboration message (include file:line for clickable code links)
            </label>
            <input
              id="dc-collab-chat-input"
              type="text"
              class="dc-chat-input"
              placeholder="Message team (e.g. check src/main.ts:12)..."
              [value]="chatDraft()"
              (input)="onChatInput($event)"
            />
            <button
              type="submit"
              class="dc-btn-primary"
              aria-label="Send message"
              [disabled]="!chatDraft().trim()"
            >
              <dc-icon name="send" [size]="12" />
              <span>Send</span>
            </button>
          </form>
        </section>
      </div>
    </section>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .dc-collab-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
    }

    .dc-collab-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-collab-title-group,
    .dc-collab-actions,
    .dc-btn-row,
    .dc-participant-controls {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-collab-title {
      font-weight: 600;
    }

    .dc-policy-badge,
    .dc-pill,
    .dc-token-pill {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 1px 6px;
      border-radius: 999px;
      font-size: 11px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
    }

    .dc-token-pill {
      font-family: var(--dc-font-mono);
      color: var(--dc-text);
    }

    .dc-session-strip,
    .dc-status-banner,
    .dc-follow-banner {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
      padding: 5px 10px;
      font-size: 11px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-session-strip,
    .dc-status-banner {
      justify-content: flex-start;
    }

    .dc-follow-banner {
      border-left: 3px solid var(--dc-accent);
    }

    .dc-follow-copy {
      display: inline-flex;
      align-items: center;
      gap: 6px;
    }

    .dc-approval-banner {
      padding: 7px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border);
      border-left: 4px solid var(--dc-warning);
      display: flex;
      flex-direction: column;
      gap: 6px;
      flex-shrink: 0;
    }

    .dc-approval-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
      font-size: 12px;
    }

    .dc-approval-meta {
      display: flex;
      align-items: flex-start;
      gap: 6px;
    }

    .dc-collab-scroll {
      flex: 1;
      overflow-y: auto;
      padding: 8px 10px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-section {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 9px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
    }

    .dc-section-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      font-size: 12px;
    }

    .dc-list {
      display: flex;
      flex-direction: column;
      gap: 5px;
    }

    .dc-participant-row,
    .dc-resource-row {
      display: flex;
      align-items: center;
      gap: 8px;
      flex-wrap: wrap;
      padding: 5px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .dc-swatch {
      width: 10px;
      height: 10px;
      border-radius: 50%;
      flex-shrink: 0;
    }

    .dc-swatch-sm {
      width: 8px;
      height: 8px;
      border-radius: 50%;
      flex-shrink: 0;
    }

    .dc-participant-meta,
    .dc-resource-meta {
      flex: 1;
      min-width: 140px;
      display: flex;
      flex-direction: column;
      gap: 2px;
      font-size: 12px;
    }

    .dc-participant-name {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-loc-link,
    .dc-ref-pill {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      width: fit-content;
      padding: 1px 6px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: 4px;
      background: var(--dc-bg-surface);
      color: var(--dc-accent);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-ignore-block {
      margin-top: 4px;
      padding-top: 6px;
      border-top: 1px solid var(--dc-border-subtle);
      display: flex;
      flex-direction: column;
      gap: 5px;
    }

    .dc-ignore-head {
      display: flex;
      align-items: center;
      gap: 5px;
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
    }

    .dc-ignore-pills {
      display: flex;
      flex-wrap: wrap;
      gap: 5px;
    }

    .dc-ignore-pill {
      padding: 1px 6px;
      border-radius: 4px;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-chat-log {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-chat-entry {
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      display: flex;
      flex-direction: column;
      gap: 3px;
    }

    .dc-chat-meta {
      display: flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
    }

    .dc-chat-text {
      margin: 0;
      font-size: 12px;
      line-height: 1.4;
    }

    .dc-chat-form {
      display: flex;
      gap: 6px;
      margin-top: 4px;
    }

    .dc-chat-input {
      flex: 1;
      min-width: 0;
      min-block-size: 26px;
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
    }

    .dc-btn,
    .dc-btn-primary,
    .dc-btn-subtle,
    .dc-select {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      min-block-size: 24px;
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
      cursor: pointer;
    }

    .dc-btn-subtle {
      font-size: 11px;
      background: transparent;
    }

    .dc-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-btn-danger {
      color: var(--dc-danger);
      border-color: var(--dc-danger);
    }

    .dc-btn:disabled,
    .dc-btn-primary:disabled,
    .dc-select:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-muted {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    button:focus-visible,
    select:focus-visible,
    input:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
    }
  `,
})
export class CollabPanelComponent {
  readonly collab = inject(CollabService);

  readonly workspaceRoot = input<string>('');
  readonly activeFilePath = input<string>('');
  readonly activeLine = input<number>(1);
  readonly availableTerminals = input<readonly CollabAvailableTerminal[]>([]);
  readonly availableAgentSessions = input<readonly CollabAvailableAgentSession[]>([]);

  readonly openLocation = output<CollabOpenLocationEvent>();
  readonly openSharedBuffer = output<CollabOpenSharedBufferEvent>();
  readonly followParticipantChanged = output<CollabFollowChangedEvent>();
  readonly openSettingsRequested = output<void>();
  readonly refreshAgentSessionsRequested = output<void>();

  constructor() {
    effect(() => {
      const path = this.activeFilePath().trim();
      const line = this.activeLine();
      if (path) {
        this.collab.setActiveEditorLocation(path, line);
      }
    });
  }

  readonly roleOptions = GUEST_ROLE_OPTIONS;
  readonly accessOptions = SHARE_ACCESS_OPTIONS;

  readonly chatDraft = signal<string>('');
  readonly inviteCopied = signal<boolean>(false);

  async copyInviteLink(): Promise<void> {
    const url = this.collab.inviteUrl();
    if (!url) {
      return;
    }
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(url);
      }
      this.inviteCopied.set(true);
      this.collab.statusMessage.set('Copied encrypted Live Share invite link to clipboard.');
      setTimeout(() => this.inviteCopied.set(false), 1800);
    } catch {
      this.collab.statusMessage.set(`Invite link ready: ${url}`);
    }
  }

  onRoleChange(participantId: string, event: Event): void {
    const role = (event.target as HTMLSelectElement).value as Exclude<CollabRole, 'host'>;
    this.collab.setParticipantRole(participantId, role);
  }

  onToggleFollow(participantId: string): void {
    const change = this.collab.toggleFollow(participantId);
    this.followParticipantChanged.emit(change);
    if (change.filePath && change.lineNumber) {
      this.openLocation.emit({ filePath: change.filePath, lineNumber: change.lineNumber });
    }
  }

  onResourceAccessChange(resourceId: string, event: Event): void {
    const access = (event.target as HTMLSelectElement).value as CollabSharedAccess;
    this.collab.toggleSharedResource(resourceId, access);
  }

  resourceIcon(kind: 'terminal' | 'port' | 'debug'): 'terminal' | 'globe' | 'layers' {
    switch (kind) {
      case 'terminal':
        return 'terminal';
      case 'port':
        return 'globe';
      case 'debug':
        return 'layers';
    }
  }

  emitOpenLocation(filePath: string, lineNumber: number): void {
    this.openLocation.emit({ filePath, lineNumber });
  }

  onChatInput(event: Event): void {
    this.chatDraft.set((event.target as HTMLInputElement).value);
  }

  submitChat(event: Event): void {
    event.preventDefault();
    const sent = this.collab.sendChatMessage(this.chatDraft());
    if (sent) {
      this.chatDraft.set('');
    }
  }
}
