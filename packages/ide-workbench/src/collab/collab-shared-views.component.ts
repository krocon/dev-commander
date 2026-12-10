import { Component, computed, inject, input, output, signal } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  CollabAvailableAgentSession,
  CollabAvailableTerminal,
  CollabOpenLocationEvent,
  CollabOpenSharedBufferEvent,
  CollabParticipant,
  CollabSearchHit,
  CollabSharedTerminal,
} from './collab.models';
import { CollabService } from './collab.service';

@Component({
  selector: 'dc-collab-shared-views',
  imports: [DcIconComponent],
  template: `
    <div class="dc-shared-stack">
      <section class="dc-section" aria-label="Shared files and workspace search">
        <div class="dc-section-head">
          <strong>Shared Files ({{ collab.sharedFiles().length }})</strong>
          <button
            type="button"
            class="dc-btn-subtle"
            data-testid="collab-refresh-files-btn"
            (click)="refreshWorkspaceFiles()"
          >
            Browse Workspace
          </button>
        </div>

        <div class="dc-list">
          @if (collab.sharedFiles().length === 0 && workspaceFiles().length === 0) {
            <span class="dc-muted">
              Open files on the host are synced automatically via Rust CRDT (excluding
              <code>.dccollabignore</code>).
            </span>
          }
          @for (file of collab.sharedFiles(); track file.relPath) {
            <div class="dc-file-item">
              <button
                type="button"
                class="dc-file-row dc-file-row-grow"
                [attr.data-testid]="'collab-shared-file-' + file.relPath"
                (click)="openShared(file.relPath)"
              >
                <dc-icon name="file-code" [size]="12" tone="accent" />
                <span class="dc-file-path">{{ file.relPath }}</span>
                @if (file.dirty) {
                  <span class="dc-pill" title="Unsaved changes">modified</span>
                }
              </button>
              @if (canRenameFiles()) {
                <button
                  type="button"
                  class="dc-btn-subtle"
                  title="Rename shared file on host"
                  [attr.data-testid]="'collab-rename-file-btn-' + file.relPath"
                  (click)="startRename(file.relPath)"
                >
                  Rename
                </button>
              }
            </div>
            @if (renamingFilePath() === file.relPath) {
              <form class="dc-inline-form" (submit)="submitRename(file.relPath, $event)">
                <label class="dc-sr-only" [for]="'dc-rename-in-' + file.relPath">
                  New relative path for {{ file.relPath }}
                </label>
                <input
                  [id]="'dc-rename-in-' + file.relPath"
                  type="text"
                  class="dc-input"
                  autocomplete="off"
                  spellcheck="false"
                  [attr.data-testid]="'collab-rename-input-' + file.relPath"
                  [value]="renameDraft()"
                  (input)="onRenameInput($event)"
                />
                <button
                  type="submit"
                  class="dc-btn"
                  data-testid="collab-rename-submit-btn"
                  [disabled]="!renameDraft().trim() || renameDraft().trim() === file.relPath"
                >
                  Save
                </button>
                <button type="button" class="dc-btn-subtle" (click)="cancelRename()">Cancel</button>
              </form>
            }
          }
          @for (rel of workspaceFiles(); track rel) {
            <button type="button" class="dc-file-row" (click)="openShared(rel)">
              <dc-icon name="file-code" [size]="12" tone="muted" />
              <span class="dc-file-path">{{ rel }}</span>
            </button>
          }
        </div>

        <form class="dc-inline-form" (submit)="runSearch($event)">
          <label class="dc-sr-only" for="dc-collab-search-input">Search shared workspace</label>
          <input
            id="dc-collab-search-input"
            type="search"
            class="dc-input"
            autocomplete="off"
            placeholder="Search shared workspace (respects .dccollabignore)..."
            [value]="searchQuery()"
            (input)="onSearchInput($event)"
          />
          <button type="submit" class="dc-btn" [disabled]="!searchQuery().trim()">Search</button>
        </form>

        @if (searchHits().length > 0) {
          <div class="dc-list" role="list" aria-label="Shared workspace search results">
            @for (
              hit of searchHits();
              track hit.filePath + ':' + hit.lineNumber + ':' + hit.column
            ) {
              <button
                type="button"
                class="dc-file-row"
                (click)="openShared(hit.filePath, hit.lineNumber)"
              >
                <span class="dc-file-path">{{ hit.filePath }}:{{ hit.lineNumber }}</span>
                <span class="dc-muted dc-hit-preview">{{ hit.lineText.trim() }}</span>
              </button>
            }
          </div>
        }
      </section>

      @if (collab.isHost() || collab.sharedTerminals().length > 0) {
        <section class="dc-section" aria-label="Shared terminal streams">
          <div class="dc-section-head">
            <strong>Shared Terminals ({{ collab.sharedTerminals().length }})</strong>
            <span class="dc-pill">Read-Only Default · Per-Terminal Grants</span>
          </div>

          @if (collab.isHost()) {
            @if (availableTerminals().length > 0) {
              <div class="dc-list" aria-label="Local terminals available to share">
                @for (localTerm of availableTerminals(); track localTerm.id) {
                  <div class="dc-share-toggle-row">
                    <dc-icon name="terminal" [size]="12" tone="muted" />
                    <span class="dc-file-path dc-file-row-grow">{{ localTerm.title }}</span>
                    <button
                      type="button"
                      class="dc-btn"
                      [class.active]="isTerminalShared(localTerm.id)"
                      [attr.aria-pressed]="isTerminalShared(localTerm.id)"
                      [attr.data-testid]="'collab-share-terminal-btn-' + localTerm.id"
                      (click)="toggleShareTerminal(localTerm)"
                    >
                      {{ isTerminalShared(localTerm.id) ? 'Unshare' : 'Share Terminal' }}
                    </button>
                  </div>
                }
              </div>
            } @else if (collab.sharedTerminals().length === 0) {
              <span class="dc-muted">
                Open a terminal in the bottom dock to share its PTY stream (read-only by default,
                with secret redaction).
              </span>
            }
          }

          @for (term of collab.sharedTerminals(); track term.terminalId) {
            <div
              class="dc-term-card"
              [attr.data-testid]="'collab-shared-terminal-' + term.terminalId"
            >
              <div class="dc-term-head">
                <dc-icon name="terminal" [size]="12" tone="accent" />
                <strong>{{ term.title }}</strong>
                <span class="dc-muted">Secret redaction active</span>
                <span class="dc-pill">
                  {{ canWriteSpecificTerminal(term) ? 'Write Granted' : 'Read-Only' }}
                </span>
                @if (collab.isHost()) {
                  <button
                    type="button"
                    class="dc-btn-subtle"
                    [attr.data-testid]="'collab-unshare-terminal-btn-' + term.terminalId"
                    (click)="collab.shareTerminal(term.terminalId, term.title, false)"
                  >
                    Stop
                  </button>
                }
              </div>

              @if (collab.isHost() && remoteGuests().length > 0) {
                <div
                  class="dc-grant-row"
                  role="group"
                  [attr.aria-label]="'Write grants for ' + term.title"
                >
                  <span class="dc-muted">Guest write access:</span>
                  @for (guest of remoteGuests(); track guest.id) {
                    <button
                      type="button"
                      class="dc-btn"
                      [class.active]="hasGuestTerminalWrite(term, guest.id)"
                      [attr.aria-pressed]="hasGuestTerminalWrite(term, guest.id)"
                      [attr.data-testid]="'collab-term-write-' + term.terminalId + '-' + guest.id"
                      (click)="toggleGuestTerminalWrite(term, guest.id)"
                    >
                      {{ guest.name }}: {{ hasGuestTerminalWrite(term, guest.id) ? 'RW' : 'RO' }}
                    </button>
                  }
                </div>
              }

              <pre class="dc-term-out">{{
                collab.terminalOutputs()[term.terminalId] || 'Waiting for terminal output...'
              }}</pre>
              @if (canWriteSpecificTerminal(term)) {
                <form class="dc-inline-form" (submit)="sendTerminalLine(term.terminalId, $event)">
                  <label class="dc-sr-only" [for]="'dc-term-in-' + term.terminalId">
                    Send input to shared terminal {{ term.title }}
                  </label>
                  <input
                    [id]="'dc-term-in-' + term.terminalId"
                    type="text"
                    class="dc-input"
                    autocomplete="off"
                    placeholder="Send command to shared terminal..."
                    [attr.data-testid]="'collab-term-input-' + term.terminalId"
                    [value]="termDraftFor(term.terminalId)"
                    (input)="onTermInput(term.terminalId, $event)"
                  />
                  <button
                    type="submit"
                    class="dc-btn"
                    [disabled]="!termDraftFor(term.terminalId).trim()"
                  >
                    Send
                  </button>
                </form>
              } @else {
                <span class="dc-muted">
                  Read-only terminal stream. Ask the host to grant write permission for this
                  terminal.
                </span>
              }
            </div>
          }
        </section>
      }

      @if (collab.isHost() || collab.sharedAgents().length > 0) {
        <section class="dc-section" aria-label="Shared AI Agent sessions">
          <div class="dc-section-head">
            <strong>Shared Agent Sessions ({{ collab.sharedAgents().length }})</strong>
            <div class="dc-head-actions">
              <span class="dc-pill">Read-Only · Host Approval Only</span>
              @if (collab.isHost()) {
                <button
                  type="button"
                  class="dc-btn-subtle"
                  data-testid="collab-refresh-agents-btn"
                  (click)="refreshAgentSessionsRequested.emit()"
                >
                  Refresh
                </button>
              }
            </div>
          </div>

          @if (collab.isHost()) {
            @if (availableAgentSessions().length > 0) {
              <div class="dc-list" aria-label="Local AI Agent sessions available to share">
                @for (session of availableAgentSessions(); track session.id) {
                  <div class="dc-share-toggle-row">
                    <dc-icon name="shield" [size]="12" tone="muted" />
                    <span class="dc-file-path dc-file-row-grow">{{ session.title }}</span>
                    <span class="dc-pill">{{ session.status }}</span>
                    <button
                      type="button"
                      class="dc-btn"
                      [class.active]="isAgentShared(session.id)"
                      [attr.aria-pressed]="isAgentShared(session.id)"
                      [attr.data-testid]="'collab-share-agent-btn-' + session.id"
                      (click)="toggleShareAgent(session)"
                    >
                      {{ isAgentShared(session.id) ? 'Revoke Share' : 'Share Read-Only' }}
                    </button>
                  </div>
                }
              </div>
            } @else if (collab.sharedAgents().length === 0) {
              <span class="dc-muted">
                No local AI Agent sessions found yet. Start an Agent session to share its filtered
                transcript and diffs (approvals remain Host-only).
              </span>
            }
          }

          @for (agent of collab.sharedAgents(); track agent.sessionId) {
            <div
              class="dc-agent-card"
              [attr.data-testid]="'collab-shared-agent-' + agent.sessionId"
            >
              <div class="dc-term-head">
                <dc-icon name="shield" [size]="12" tone="accent" />
                <strong>{{ agent.title }}</strong>
                <span class="dc-pill">{{ agent.engine }}</span>
                <span class="dc-pill">{{ agent.status }}</span>
                @if (collab.isHost()) {
                  <button
                    type="button"
                    class="dc-btn-subtle"
                    [attr.data-testid]="'collab-unshare-agent-btn-' + agent.sessionId"
                    (click)="
                      collab.shareAgentSession(agent.sessionId, false, workspaceRoot() || null)
                    "
                  >
                    Stop Sharing
                  </button>
                }
              </div>
              @if (agent.pendingApprovalsCount > 0) {
                <span class="dc-muted">
                  {{ agent.pendingApprovalsCount }} pending approval(s) — only the Host can approve
                  or apply changes.
                </span>
              }
              @if (agent.transcript.length > 0) {
                <div class="dc-transcript-box">
                  @for (item of agent.transcript.slice(-6); track item.id) {
                    <div class="dc-transcript-line">
                      <strong>[{{ item.kind }}]</strong> {{ item.text }}
                    </div>
                  }
                </div>
              }
              @if (agent.diffs.length > 0) {
                <div class="dc-list">
                  @for (diff of agent.diffs; track diff.path) {
                    <details class="dc-diff-details">
                      <summary>{{ diff.path }} ({{ diff.status }})</summary>
                      <pre class="dc-term-out">{{ diff.unifiedDiff }}</pre>
                    </details>
                  }
                </div>
              }
            </div>
          }
        </section>
      }
    </div>
  `,
  styles: `
    .dc-shared-stack {
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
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

    .dc-section-head,
    .dc-term-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      flex-wrap: wrap;
      font-size: 12px;
    }

    .dc-term-head {
      justify-content: flex-start;
    }

    .dc-list {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-file-item,
    .dc-share-toggle-row,
    .dc-grant-row,
    .dc-head-actions {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-share-toggle-row {
      padding: 4px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 11px;
    }

    .dc-file-row {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font: inherit;
      font-size: 11px;
      text-align: left;
      cursor: pointer;
    }

    .dc-file-row-grow {
      flex: 1;
      min-width: 0;
    }

    .dc-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-file-path {
      font-family: var(--dc-font-mono);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-hit-preview {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      flex: 1;
    }

    .dc-inline-form {
      display: flex;
      gap: 6px;
    }

    .dc-input {
      flex: 1;
      min-width: 0;
      min-block-size: 25px;
      padding: 3px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
    }

    .dc-btn,
    .dc-btn-subtle {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      min-block-size: 24px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font: inherit;
      font-size: 11px;
      cursor: pointer;
    }

    .dc-btn-subtle {
      background: transparent;
    }

    .dc-pill {
      padding: 1px 6px;
      border-radius: 999px;
      font-size: 10px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
    }

    .dc-term-card,
    .dc-agent-card {
      display: flex;
      flex-direction: column;
      gap: 5px;
      padding: 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .dc-term-out {
      margin: 0;
      padding: 6px;
      max-height: 120px;
      overflow: auto;
      border-radius: 4px;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      white-space: pre-wrap;
    }

    .dc-transcript-box {
      display: flex;
      flex-direction: column;
      gap: 3px;
      max-height: 110px;
      overflow: auto;
      font-size: 11px;
    }

    .dc-transcript-line {
      line-height: 1.35;
    }

    .dc-diff-details {
      font-size: 11px;
      cursor: pointer;
    }

    .dc-muted {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    button:focus-visible,
    input:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
    }
  `,
})
export class CollabSharedViewsComponent {
  readonly collab = inject(CollabService);
  readonly availableTerminals = input<readonly CollabAvailableTerminal[]>([]);
  readonly availableAgentSessions = input<readonly CollabAvailableAgentSession[]>([]);
  readonly workspaceRoot = input<string>('');
  readonly openLocation = output<CollabOpenLocationEvent>();
  readonly openSharedBuffer = output<CollabOpenSharedBufferEvent>();
  readonly refreshAgentSessionsRequested = output<void>();

  readonly workspaceFiles = signal<readonly string[]>([]);
  readonly searchQuery = signal<string>('');
  readonly searchHits = signal<readonly CollabSearchHit[]>([]);
  readonly termDrafts = signal<Readonly<Record<string, string>>>({});
  readonly renamingFilePath = signal<string | null>(null);
  readonly renameDraft = signal<string>('');

  readonly remoteGuests = computed<readonly CollabParticipant[]>(() =>
    this.collab.participants().filter((p) => !p.isLocal && p.role !== 'host'),
  );

  readonly canRenameFiles = computed<boolean>(
    () => this.collab.isHost() || this.collab.localParticipant()?.role === 'readWrite',
  );

  isTerminalShared(terminalId: string): boolean {
    return this.collab.sharedTerminals().some((t) => t.terminalId === terminalId && t.shared);
  }

  isAgentShared(sessionId: string): boolean {
    return this.collab.sharedAgents().some((a) => a.sessionId === sessionId);
  }

  hasGuestTerminalWrite(term: CollabSharedTerminal, participantId: string): boolean {
    return (term.writableParticipantIds ?? []).includes(participantId);
  }

  canWriteSpecificTerminal(term: CollabSharedTerminal): boolean {
    if (this.collab.isHost()) {
      return true;
    }
    const local = this.collab.localParticipant();
    if (!local) {
      return false;
    }
    if (term.writableParticipantIds !== undefined) {
      return term.writableParticipantIds.includes(local.id);
    }
    return Boolean(local.canRunTerminal);
  }

  termDraftFor(terminalId: string): string {
    return this.termDrafts()[terminalId] ?? '';
  }

  async refreshWorkspaceFiles(): Promise<void> {
    const sharedSet = new Set(this.collab.sharedFiles().map((f) => f.relPath));
    const files = await this.collab.listSharedWorkspaceFiles();
    this.workspaceFiles.set(files.filter((f) => !sharedSet.has(f)).slice(0, 60));
  }

  async openShared(relPath: string, lineNumber = 1): Promise<void> {
    const buf = await this.collab.openSharedFile(relPath);
    if (buf) {
      this.openSharedBuffer.emit({ bufferId: buf.id, filePath: relPath, lineNumber });
      return;
    }
    this.openLocation.emit({ filePath: relPath, lineNumber });
  }

  startRename(relPath: string): void {
    this.renamingFilePath.set(relPath);
    this.renameDraft.set(relPath);
  }

  cancelRename(): void {
    this.renamingFilePath.set(null);
    this.renameDraft.set('');
  }

  onRenameInput(event: Event): void {
    this.renameDraft.set((event.target as HTMLInputElement).value);
  }

  async submitRename(oldPath: string, event: Event): Promise<void> {
    event.preventDefault();
    const ok = await this.collab.renameSharedFile(oldPath, this.renameDraft());
    if (ok) {
      this.cancelRename();
    }
  }

  async toggleShareTerminal(term: CollabAvailableTerminal): Promise<void> {
    const nextShared = !this.isTerminalShared(term.id);
    await this.collab.shareTerminal(term.id, term.title, nextShared);
  }

  async toggleGuestTerminalWrite(term: CollabSharedTerminal, participantId: string): Promise<void> {
    const nextWrite = !this.hasGuestTerminalWrite(term, participantId);
    await this.collab.setTerminalWrite(participantId, nextWrite, term.terminalId);
  }

  async toggleShareAgent(session: CollabAvailableAgentSession): Promise<void> {
    const nextShared = !this.isAgentShared(session.id);
    await this.collab.shareAgentSession(session.id, nextShared, this.workspaceRoot() || null);
  }

  onSearchInput(event: Event): void {
    this.searchQuery.set((event.target as HTMLInputElement).value);
  }

  async runSearch(event: Event): Promise<void> {
    event.preventDefault();
    const hits = await this.collab.searchSharedWorkspace(this.searchQuery());
    this.searchHits.set(hits.slice(0, 40));
  }

  onTermInput(terminalId: string, event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.termDrafts.update((prev) => ({ ...prev, [terminalId]: value }));
  }

  async sendTerminalLine(terminalId: string, event: Event): Promise<void> {
    event.preventDefault();
    const cmd = this.termDraftFor(terminalId).trim();
    if (!cmd) {
      return;
    }
    const ok = await this.collab.writeSharedTerminal(terminalId, `${cmd}\n`);
    if (ok) {
      this.termDrafts.update((prev) => ({ ...prev, [terminalId]: '' }));
    }
  }
}
