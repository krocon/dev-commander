import { Component, OnInit, computed, inject, input, output, signal } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { CollabConnectionMode, CollabRole, validateCollabRelayUrl } from './collab.models';
import { CollabService } from './collab.service';

@Component({
  selector: 'dc-collab-session-setup',
  imports: [DcIconComponent],
  template: `
    <div class="dc-setup-grid">
      <section class="dc-section" aria-label="Host Live Share session">
        <div class="dc-section-head">
          <strong>Host a Live Share Session</strong>
          <span class="dc-pill">E2EE ChaCha20-Poly1305</span>
        </div>

        <form class="dc-form" (submit)="startHost($event)">
          <div class="dc-field">
            <label class="dc-field-label" for="dc-collab-host-name">Host display name</label>
            <input
              id="dc-collab-host-name"
              type="text"
              class="dc-input"
              autocomplete="name"
              data-testid="collab-host-name"
              [value]="hostName()"
              (input)="onHostNameInput($event)"
            />
          </div>

          <fieldset class="dc-mode-fieldset">
            <legend class="dc-field-label">Connection mode</legend>
            <div class="dc-mode-row" role="radiogroup" aria-label="Live Share transport mode">
              <label class="dc-mode-opt">
                <input
                  type="radio"
                  name="collab-mode"
                  value="localhost"
                  [checked]="collab.connectionMode() === 'localhost'"
                  (change)="selectMode('localhost')"
                />
                <span>Localhost</span>
              </label>
              <label class="dc-mode-opt">
                <input
                  type="radio"
                  name="collab-mode"
                  value="lan"
                  [checked]="collab.connectionMode() === 'lan'"
                  (change)="selectMode('lan')"
                />
                <span>LAN (TLS)</span>
              </label>
              <label class="dc-mode-opt">
                <input
                  type="radio"
                  name="collab-mode"
                  value="relay"
                  [checked]="collab.connectionMode() === 'relay'"
                  (change)="selectMode('relay')"
                />
                <span>Self-Hosted Relay</span>
              </label>
            </div>
          </fieldset>

          @if (collab.connectionMode() === 'localhost') {
            <p class="dc-muted">
              Binds strictly to <code>127.0.0.1</code> (same machine / local verification only).
            </p>
          } @else if (collab.connectionMode() === 'lan') {
            <div class="dc-field">
              <label class="dc-field-label" for="dc-collab-lan-if">Network interface</label>
              <select
                id="dc-collab-lan-if"
                class="dc-select"
                [value]="collab.selectedInterfaceIp()"
                (change)="onInterfaceChange($event)"
              >
                @for (iface of collab.availableInterfaces(); track iface.ip + iface.name) {
                  <option [value]="iface.ip">
                    {{ iface.name }} - {{ iface.ip }}{{ iface.isLoopback ? ' (loopback)' : '' }}
                  </option>
                }
              </select>
            </div>
            <p class="dc-notice">
              <dc-icon name="shield-alert" [size]="12" tone="warning" />
              <span>
                LAN mode uses ephemeral Ed25519 TLS with certificate pinning in the invite link.
                Ensure your local firewall allows incoming TCP on the bound port.
              </span>
            </p>
          } @else {
            @if (collab.configuredRelayUrl(); as relayUrl) {
              @if (relayUrlError(); as err) {
                <div class="dc-notice" role="alert" data-testid="collab-invalid-relay-notice">
                  <dc-icon name="shield-alert" [size]="12" tone="warning" />
                  <div class="dc-notice-body">
                    <span>{{ err }}</span>
                    <button
                      type="button"
                      class="dc-btn"
                      data-testid="collab-open-relay-settings"
                      (click)="openSettingsRequested.emit()"
                    >
                      Fix Relay Settings
                    </button>
                  </div>
                </div>
              } @else {
                <p class="dc-muted">
                  Relay endpoint: <code>{{ relayUrl }}</code> (zero-knowledge E2EE; room key stays
                  in the invite link fragment).
                </p>
                <div class="dc-field">
                  <label class="dc-field-label" for="dc-collab-relay-token">
                    Relay auth token (optional)
                  </label>
                  <input
                    id="dc-collab-relay-token"
                    type="password"
                    class="dc-input"
                    autocomplete="off"
                    placeholder="Matches dc-collab-relay --auth-token"
                    [value]="hostRelayToken()"
                    (input)="onHostRelayToken($event)"
                  />
                </div>
              }
            } @else {
              <div class="dc-notice" role="status" data-testid="collab-no-relay-notice">
                <dc-icon name="info" [size]="12" tone="warning" />
                <div class="dc-notice-body">
                  <span>
                    No Relay URL configured. Dev Commander does not operate a public default relay.
                    Self-host <code>dc-collab-relay</code> and set your <code>wss://</code> URL in
                    Settings &gt; Tools.
                  </span>
                  <button
                    type="button"
                    class="dc-btn"
                    data-testid="collab-open-relay-settings"
                    (click)="openSettingsRequested.emit()"
                  >
                    Open Relay Settings
                  </button>
                </div>
              </div>
            }
          }

          <button
            type="submit"
            class="dc-btn-primary"
            data-testid="collab-start-host-btn"
            [disabled]="
              collab.connectionMode() === 'relay' &&
              (!collab.configuredRelayUrl() || relayUrlError() !== null)
            "
          >
            <dc-icon name="play" [size]="12" />
            <span>Start Encrypted Session</span>
          </button>
        </form>
      </section>

      @if (collab.isDesktopRuntime()) {
        <section class="dc-section" aria-label="Join Live Share session as guest">
          <div class="dc-section-head">
            <strong>Join as Guest</strong>
            <span class="dc-pill">Invite Link</span>
          </div>

          <form class="dc-form" (submit)="joinGuest($event)">
            <div class="dc-field">
              <label class="dc-field-label" for="dc-collab-invite-link">Invite link</label>
              <input
                id="dc-collab-invite-link"
                type="text"
                class="dc-input"
                autocomplete="off"
                spellcheck="false"
                placeholder="dc-collab://join?...#t=...&k=..."
                data-testid="collab-guest-invite-input"
                [value]="guestInviteLink()"
                (input)="onGuestInviteInput($event)"
              />
            </div>

            <div class="dc-form-row">
              <div class="dc-field dc-grow">
                <label class="dc-field-label" for="dc-collab-guest-name">Your name</label>
                <input
                  id="dc-collab-guest-name"
                  type="text"
                  class="dc-input"
                  autocomplete="name"
                  data-testid="collab-guest-name-input"
                  [value]="guestName()"
                  (input)="onGuestNameInput($event)"
                />
              </div>

              <div class="dc-field">
                <label class="dc-field-label" for="dc-collab-guest-role">Requested role</label>
                <select
                  id="dc-collab-guest-role"
                  class="dc-select"
                  [value]="guestRole()"
                  (change)="onGuestRoleChange($event)"
                >
                  <option value="readOnly">Read-Only</option>
                  <option value="readWrite">Read-Write</option>
                </select>
              </div>
            </div>

            <div class="dc-field">
              <label class="dc-field-label" for="dc-collab-guest-relay-token">
                Relay auth token (optional)
              </label>
              <input
                id="dc-collab-guest-relay-token"
                type="password"
                class="dc-input"
                autocomplete="off"
                [value]="guestRelayToken()"
                (input)="onGuestRelayToken($event)"
              />
            </div>

            <button
              type="submit"
              class="dc-btn"
              data-testid="collab-join-guest-btn"
              [disabled]="!guestInviteLink().trim()"
            >
              <dc-icon name="users" [size]="12" />
              <span>Request Join</span>
            </button>
          </form>
        </section>
      }
    </div>
  `,
  styles: `
    .dc-setup-grid {
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-section {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 8px 9px;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
    }

    .dc-section-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      font-size: 12px;
    }

    .dc-pill {
      padding: 1px 6px;
      border-radius: 999px;
      font-size: 10px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
    }

    .dc-form {
      display: flex;
      flex-direction: column;
      gap: 7px;
    }

    .dc-form-row {
      display: flex;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-field {
      display: flex;
      flex-direction: column;
      gap: 3px;
    }

    .dc-grow {
      flex: 1 1 120px;
      min-width: 0;
    }

    .dc-field-label {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-mode-fieldset {
      border: 0;
      padding: 0;
      margin: 0;
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-mode-row {
      display: flex;
      gap: 10px;
      flex-wrap: wrap;
      font-size: 12px;
    }

    .dc-mode-opt {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      cursor: pointer;
    }

    .dc-input,
    .dc-select {
      min-block-size: 26px;
      padding: 3px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
    }

    .dc-notice {
      display: flex;
      align-items: flex-start;
      gap: 6px;
      margin: 0;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 11px;
      line-height: 1.4;
      color: var(--dc-text-muted);
    }

    .dc-notice-body {
      display: flex;
      flex-direction: column;
      gap: 6px;
      align-items: flex-start;
    }

    .dc-btn,
    .dc-btn-primary {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 5px;
      width: fit-content;
      min-block-size: 26px;
      padding: 3px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
      cursor: pointer;
    }

    .dc-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-btn:disabled,
    .dc-btn-primary:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-muted {
      margin: 0;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    button:focus-visible,
    input:focus-visible,
    select:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
    }
  `,
})
export class CollabSessionSetupComponent implements OnInit {
  readonly collab = inject(CollabService);
  readonly workspaceRoot = input<string>('');
  readonly openSettingsRequested = output<void>();

  readonly hostName = signal<string>('You (Host)');
  readonly hostRelayToken = signal<string>('');
  readonly guestInviteLink = signal<string>('');
  readonly guestName = signal<string>('Guest');
  readonly guestRole = signal<Exclude<CollabRole, 'host'>>('readWrite');
  readonly guestRelayToken = signal<string>('');
  readonly relayUrlError = computed<string | null>(() => {
    const url = this.collab.configuredRelayUrl();
    return url ? validateCollabRelayUrl(url) : null;
  });

  ngOnInit(): void {
    void this.collab.loadNetworkInterfaces();
  }

  selectMode(mode: CollabConnectionMode): void {
    this.collab.connectionMode.set(mode);
    if (mode === 'lan' && this.collab.availableInterfaces().length === 0) {
      void this.collab.loadNetworkInterfaces();
    }
  }

  onHostNameInput(event: Event): void {
    this.hostName.set((event.target as HTMLInputElement).value);
  }

  onHostRelayToken(event: Event): void {
    this.hostRelayToken.set((event.target as HTMLInputElement).value);
  }

  onInterfaceChange(event: Event): void {
    this.collab.selectedInterfaceIp.set((event.target as HTMLSelectElement).value);
  }

  onGuestInviteInput(event: Event): void {
    this.guestInviteLink.set((event.target as HTMLInputElement).value);
  }

  onGuestNameInput(event: Event): void {
    this.guestName.set((event.target as HTMLInputElement).value);
  }

  onGuestRoleChange(event: Event): void {
    this.guestRole.set((event.target as HTMLSelectElement).value as Exclude<CollabRole, 'host'>);
  }

  onGuestRelayToken(event: Event): void {
    this.guestRelayToken.set((event.target as HTMLInputElement).value);
  }

  startHost(event: Event): void {
    event.preventDefault();
    this.collab.startSession(this.hostName().trim() || 'You (Host)', {
      mode: this.collab.connectionMode(),
      bindInterface: this.collab.selectedInterfaceIp() || null,
      relayAuthToken: this.hostRelayToken().trim() || null,
      workspaceRoot: this.workspaceRoot().trim() || null,
    });
  }

  joinGuest(event: Event): void {
    event.preventDefault();
    void this.collab.joinWithInviteLink(
      this.guestInviteLink(),
      this.guestName(),
      this.guestRole(),
      this.guestRelayToken(),
      this.workspaceRoot().trim() || null,
    );
  }
}
