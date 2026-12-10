import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import {
  COLLAB_BACKEND_API,
  CollabBackendApi,
  CollabBackendEvent,
  CollabPanelComponent,
  CollabService,
  SettingsCollabSectionComponent,
  SettingsStoreService,
} from '@dev-commander/ide-workbench';
import { TauriCollabBackend } from './core/backend/domains/collab-backend';

describe('Prompt 028: Live Share E2EE, self-hosted relay settings, Follow mode & remote carets', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('defaults collabRelayUrl to empty (no public default relay) and validates URL on blur', () => {
    TestBed.configureTestingModule({
      imports: [SettingsCollabSectionComponent],
    });
    const store = TestBed.inject(SettingsStoreService);
    expect(store.committed().languagesAndTools.collabRelayUrl).toBe('');

    const fixture = TestBed.createComponent(SettingsCollabSectionComponent);
    fixture.detectChanges();

    const input = fixture.nativeElement.querySelector(
      '[data-testid="settings-collab-relay-url"]',
    ) as HTMLInputElement;
    expect(input).toBeTruthy();
    expect(input.value).toBe('');

    // Invalid http:// scheme triggers accessible alert on blur
    input.value = 'http://relay.invalid';
    input.dispatchEvent(new Event('input'));
    input.dispatchEvent(new Event('blur'));
    fixture.detectChanges();
    const errEl = fixture.nativeElement.querySelector('#dc-tools-collab-relay-error');
    expect(errEl?.textContent).toContain('wss://');

    // Valid self-hosted wss:// clears error and updates draft
    input.value = 'wss://relay.internal.example:8787';
    input.dispatchEvent(new Event('input'));
    input.dispatchEvent(new Event('blur'));
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('#dc-tools-collab-relay-error')).toBeNull();
    expect(store.draft().languagesAndTools.collabRelayUrl).toBe(
      'wss://relay.internal.example:8787',
    );
  });

  it('refuses Relay mode without configured Relay URL and shows honest self-host hint', () => {
    const startHost = vi.fn();
    const fakeBackend = {
      listNetworkInterfaces: vi.fn().mockResolvedValue([]),
      startHost,
    } as unknown as CollabBackendApi;

    TestBed.configureTestingModule({
      imports: [CollabPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: COLLAB_BACKEND_API, useValue: fakeBackend },
      ],
    });
    const collab = TestBed.inject(CollabService);
    collab.connectionMode.set('relay');
    const fixture = TestBed.createComponent(CollabPanelComponent);
    fixture.detectChanges();

    expect(
      fixture.nativeElement.querySelector('[data-testid="collab-no-relay-notice"]'),
    ).toBeTruthy();
    expect(collab.startSession('Host', { mode: 'relay' })).toBe('');
    expect(startHost).not.toHaveBeenCalled();
    expect(collab.statusMessage()).toContain('dc-collab-relay');
  });

  it('renders var(--dc-collab-*) remote presences filtered by active file and drives Follow mode live', async () => {
    let emitEvent!: (evt: CollabBackendEvent) => void;
    const fakeBackend = {
      listNetworkInterfaces: vi.fn().mockResolvedValue([]),
      joinAsGuest: vi.fn(async (_opts, onEvent: (evt: CollabBackendEvent) => void) => {
        emitEvent = onEvent;
        return { requestId: 'req-1', roomId: 'room-1', mode: 'localhost' as const };
      }),
      stopHost: vi.fn().mockResolvedValue(undefined),
      leaveGuest: vi.fn().mockResolvedValue(undefined),
    } as unknown as CollabBackendApi;

    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: COLLAB_BACKEND_API, useValue: fakeBackend },
      ],
    });
    const collab = TestBed.inject(CollabService);
    await collab.joinWithInviteLink(
      'dc-collab://join?mode=direct&ep=ws%3A%2F%2F127.0.0.1%3A9999&room=room-1#t=tok&k=key',
      'GuestB',
    );

    emitEvent({
      event: 'snapshot',
      snapshot: {
        sessionId: 'room-1',
        inviteToken: 'tok',
        active: true,
        localParticipantId: 'guest-2',
        participants: [
          {
            id: 'host',
            name: 'HostA',
            email: 'host@live.local',
            role: 'host',
            isLocal: false,
            colorToken: '--dc-collab-1',
            activeFile: 'src/main.ts',
            line: 5,
            column: 3,
            selectionEndLine: 7,
            selectionEndCol: 10,
            canRunTerminal: true,
            canControlDebugger: true,
            online: true,
            fingerprint: 'fp-host',
          },
          {
            id: 'guest-2',
            name: 'GuestB',
            email: 'guest-2@live.local',
            role: 'readWrite',
            isLocal: true,
            colorToken: '--dc-collab-2',
            activeFile: 'src/main.ts',
            line: 1,
            column: 1,
            canRunTerminal: false,
            canControlDebugger: false,
            online: true,
            fingerprint: 'fp-guest',
          },
        ],
        pendingRequests: [],
        chat: [],
      },
    });

    // Active file matches HostA -> Guest sees HostA's caret with valid `var(--dc-collab-1)` CSS color!
    collab.setActiveEditorLocation('/tmp/workspace/src/main.ts', 1);
    expect(collab.editorRemotePresences()).toEqual([
      {
        participantId: 'host',
        name: 'HostA',
        colorToken: 'var(--dc-collab-1)',
        line: 5,
        column: 3,
        selectionEndLine: 7,
        selectionEndCol: 10,
      },
    ]);

    // Switching to another file hides HostA's caret overlay on that unrelated file.
    collab.setActiveEditorLocation('/tmp/workspace/src/other.ts', 1);
    expect(collab.editorRemotePresences()).toEqual([]);

    // Enabling Follow on HostA reacts immediately to incoming presence moves.
    collab.toggleFollow('host');
    emitEvent({
      event: 'presence',
      presence: {
        participantId: 'host',
        name: 'HostA',
        colorToken: '--dc-collab-1',
        filePath: 'src/utils.ts',
        line: 42,
        column: 8,
      },
    });
    expect(collab.pendingFollowNavigation()?.filePath).toBe('src/utils.ts');
    expect(collab.pendingFollowNavigation()?.lineNumber).toBe(42);

    // Pausing Follow suppresses automatic follow jumps until resumed.
    const seqBeforePause = collab.pendingFollowNavigation()?.seq ?? 0;
    collab.pauseFollow();
    emitEvent({
      event: 'presence',
      presence: {
        participantId: 'host',
        name: 'HostA',
        colorToken: '--dc-collab-1',
        filePath: 'src/utils.ts',
        line: 88,
        column: 2,
      },
    });
    expect(collab.pendingFollowNavigation()?.seq).toBe(seqBeforePause);
  });

  it('removes sendOps completely from TauriCollabBackend', () => {
    const backend = new TauriCollabBackend();
    expect('sendOps' in backend).toBe(false);
  });
});
