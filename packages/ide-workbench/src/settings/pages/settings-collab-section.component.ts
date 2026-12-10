import { Component, computed, inject, input, signal } from '@angular/core';
import { SettingsStoreService } from '../settings-store.service';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';

@Component({
  selector: 'dc-settings-collab-section',
  template: `
    <div
      class="dc-section"
      [class.dc-search-hit]="matches('live share collab relay self-hosted websocket wss e2ee')"
      data-testid="settings-collab-relay-section"
    >
      <h2 class="dc-section-title">Live Share / Collaboration Relay</h2>
      <div class="dc-row-inline">
        <label class="dc-label" for="dc-tools-collab-relay-url">Self-hosted Relay URL:</label>
        <input
          id="dc-tools-collab-relay-url"
          type="url"
          class="dc-input dc-relay-input"
          autocomplete="off"
          spellcheck="false"
          placeholder="wss://relay.example.org:8787"
          aria-describedby="dc-tools-collab-relay-hint dc-tools-collab-relay-error"
          [attr.aria-invalid]="validationError() ? 'true' : null"
          data-testid="settings-collab-relay-url"
          [value]="draft().languagesAndTools.collabRelayUrl ?? ''"
          (input)="onRelayUrlInput($event)"
          (blur)="onRelayUrlBlur()"
        />
      </div>
      @if (validationError(); as err) {
        <p id="dc-tools-collab-relay-error" class="dc-relay-error" role="alert">
          {{ err }}
        </p>
      }
      <p id="dc-tools-collab-relay-hint" class="dc-hint">
        Dev Commander does not operate a public default relay. Leave empty for Localhost or LAN
        sessions, or self-host <code>dc-collab-relay</code> (included in this repository) and enter
        your own <code>wss://</code> endpoint. All Live Share frames remain end-to-end encrypted;
        the relay never sees plaintext or room keys.
      </p>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-relay-input {
        min-width: 280px;
        flex: 1 1 280px;
        max-width: 440px;
      }
      .dc-relay-error {
        margin: 4px 0 0;
        font-size: 11px;
        color: var(--dc-danger);
      }
    `,
  ],
})
export class SettingsCollabSectionComponent {
  readonly searchQuery = input<string>('');
  private readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;
  private readonly touched = signal<boolean>(false);

  readonly validationError = computed<string | null>(() => {
    if (!this.touched()) {
      return null;
    }
    const raw = (this.draft().languagesAndTools.collabRelayUrl ?? '').trim();
    if (!raw) {
      return null;
    }
    if (!raw.startsWith('ws://') && !raw.startsWith('wss://')) {
      return 'Relay URL must start with wss:// (recommended) or ws://.';
    }
    try {
      const parsed = new URL(raw);
      if (!parsed.hostname) {
        return 'Relay URL must include a valid host name.';
      }
    } catch {
      return 'Enter a valid WebSocket URL such as wss://relay.example.org:8787.';
    }
    return null;
  });

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onRelayUrlInput(event: Event): void {
    const val = (event.target as HTMLInputElement).value;
    this.store.patchLanguagesAndTools({ collabRelayUrl: val });
  }

  onRelayUrlBlur(): void {
    this.touched.set(true);
    const trimmed = (this.draft().languagesAndTools.collabRelayUrl ?? '').trim();
    if (trimmed !== (this.draft().languagesAndTools.collabRelayUrl ?? '')) {
      this.store.patchLanguagesAndTools({ collabRelayUrl: trimmed });
    }
  }
}
