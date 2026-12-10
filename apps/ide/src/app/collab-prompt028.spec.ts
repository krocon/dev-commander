import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import {
  EDITOR_BACKEND_API,
  InMemoryEditorBackend,
  SuperEditorComponent,
} from '@dev-commander/super-editor';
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

    // [H-3] Unencrypted ws:// for a non-loopback remote relay MUST be rejected
    input.value = 'ws://relay.example.com:8443';
    input.dispatchEvent(new Event('input'));
    input.dispatchEvent(new Event('blur'));
    fixture.detectChanges();
    const wsErr = fixture.nativeElement.querySelector('#dc-tools-collab-relay-error');
    expect(wsErr?.textContent).toContain('wss://');
    expect(wsErr?.textContent).toContain('loopback');

    // [H-3] Local loopback ws:// remains permitted for local development/tests
    for (const loopbackUrl of ['ws://127.0.0.1:8787', 'ws://localhost:8787', 'ws://[::1]:8787']) {
      input.value = loopbackUrl;
      input.dispatchEvent(new Event('input'));
      input.dispatchEvent(new Event('blur'));
      fixture.detectChanges();
      expect(fixture.nativeElement.querySelector('#dc-tools-collab-relay-error')).toBeNull();
    }
  });

  it('[H-3] refuses starting Relay host with non-loopback ws:// URL in CollabService', () => {
    const startHost = vi.fn();
    const fakeBackend = {
      listNetworkInterfaces: vi.fn().mockResolvedValue([]),
      startHost,
    } as unknown as CollabBackendApi;

    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: COLLAB_BACKEND_API, useValue: fakeBackend },
      ],
    });
    const collab = TestBed.inject(CollabService);
    expect(
      collab.startSession('Host', {
        mode: 'relay',
        relayUrl: 'ws://relay.example.com:8443',
      }),
    ).toBe('');
    expect(startHost).not.toHaveBeenCalled();
    expect(collab.statusMessage()).toContain('wss://');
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

  it('[M-2] exposes Host UI actions for shareTerminal, per-terminal setTerminalWrite, shareAgentSession and renameSharedFile', async () => {
    let emitEvent!: (evt: CollabBackendEvent) => void;
    const shareTerminal = vi.fn().mockResolvedValue(undefined);
    const setTerminalWrite = vi.fn().mockResolvedValue({
      id: 'guest-2',
      name: 'GuestB',
      email: 'guest-2@live.local',
      role: 'readWrite',
      isLocal: false,
      colorToken: '--dc-collab-2',
      activeFile: 'src/main.ts',
      line: 1,
      column: 1,
      canRunTerminal: true,
      canControlDebugger: false,
      online: true,
      fingerprint: 'fp-guest',
    });
    const shareAgentSession = vi
      .fn()
      .mockImplementation(async (sessionId: string, shared: boolean) =>
        shared
          ? [
              {
                sessionId,
                title: 'Refactor Agent',
                engine: 'builtIn',
                status: 'running',
                pendingApprovalsCount: 1,
                hostApprovalOnly: true,
                transcript: [],
                diffs: [],
                updatedAtMs: 1,
              },
            ]
          : [],
      );
    const renameSharedFile = vi.fn().mockResolvedValue(undefined);

    const fakeBackend = {
      listNetworkInterfaces: vi.fn().mockResolvedValue([]),
      startHost: vi.fn(async (_opts, onEvent: (evt: CollabBackendEvent) => void) => {
        emitEvent = onEvent;
        return {
          mode: 'localhost' as const,
          endpointUrl: 'ws://127.0.0.1:9999',
          roomId: 'room-1',
          inviteLink:
            'dc-collab://join?mode=direct&ep=ws%3A%2F%2F127.0.0.1%3A9999&room=room-1#t=tok&k=key',
          tlsFingerprint: null,
          sharedFiles: [{ relPath: 'src/main.ts', dirty: false, openOnHost: true }],
          snapshot: {
            sessionId: 'room-1',
            inviteToken: 'tok',
            active: true,
            localParticipantId: 'host',
            participants: [
              {
                id: 'host',
                name: 'HostA',
                email: 'host@live.local',
                role: 'host' as const,
                isLocal: true,
                colorToken: '--dc-collab-1' as const,
                activeFile: 'src/main.ts',
                line: 1,
                column: 1,
                canRunTerminal: true,
                canControlDebugger: true,
                online: true,
                fingerprint: 'fp-host',
              },
              {
                id: 'guest-2',
                name: 'GuestB',
                email: 'guest-2@live.local',
                role: 'readWrite' as const,
                isLocal: false,
                colorToken: '--dc-collab-2' as const,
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
            sharedFiles: [{ relPath: 'src/main.ts', dirty: false, openOnHost: true }],
            sharedTerminals: [],
            sharedAgents: [],
          },
        };
      }),
      shareTerminal,
      setTerminalWrite,
      shareAgentSession,
      renameSharedFile,
      stopHost: vi.fn().mockResolvedValue(undefined),
      leaveGuest: vi.fn().mockResolvedValue(undefined),
    } as unknown as CollabBackendApi;

    TestBed.configureTestingModule({
      imports: [CollabPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: COLLAB_BACKEND_API, useValue: fakeBackend },
      ],
    });
    const collab = TestBed.inject(CollabService);
    const fixture = TestBed.createComponent(CollabPanelComponent);
    fixture.componentRef.setInput('workspaceRoot', '/repo');
    fixture.componentRef.setInput('availableTerminals', [
      { id: 'term-a', title: 'zsh' },
      { id: 'term-b', title: 'pwsh' },
    ]);
    fixture.componentRef.setInput('availableAgentSessions', [
      { id: 'agent-1', title: 'Refactor Agent', engine: 'builtIn', status: 'running' },
    ]);
    collab.startSession('HostA', { mode: 'localhost', workspaceRoot: '/repo' });
    await Promise.resolve();
    fixture.detectChanges();

    // 1. Host shares terminal 'term-a'
    const shareTermBtn = fixture.nativeElement.querySelector(
      '[data-testid="collab-share-terminal-btn-term-a"]',
    ) as HTMLButtonElement;
    expect(shareTermBtn).toBeTruthy();
    shareTermBtn.click();
    await Promise.resolve();
    fixture.detectChanges();
    expect(shareTerminal).toHaveBeenCalledWith('term-a', 'zsh', true);

    // 2. Host grants & revokes per-terminal write access for guest-2 on term-a only
    const grantBtn = fixture.nativeElement.querySelector(
      '[data-testid="collab-term-write-term-a-guest-2"]',
    ) as HTMLButtonElement;
    expect(grantBtn).toBeTruthy();
    grantBtn.click();
    await Promise.resolve();
    fixture.detectChanges();
    expect(setTerminalWrite).toHaveBeenCalledWith('guest-2', true, 'term-a');

    grantBtn.click();
    await Promise.resolve();
    fixture.detectChanges();
    expect(setTerminalWrite).toHaveBeenCalledWith('guest-2', false, 'term-a');

    // 3. Host shares & revokes Prompt-015 Agent session
    const shareAgentBtn = fixture.nativeElement.querySelector(
      '[data-testid="collab-share-agent-btn-agent-1"]',
    ) as HTMLButtonElement;
    expect(shareAgentBtn).toBeTruthy();
    shareAgentBtn.click();
    await Promise.resolve();
    fixture.detectChanges();
    expect(shareAgentSession).toHaveBeenCalledWith('agent-1', true, '/repo');

    const unshareAgentBtn = fixture.nativeElement.querySelector(
      '[data-testid="collab-unshare-agent-btn-agent-1"]',
    ) as HTMLButtonElement;
    expect(unshareAgentBtn).toBeTruthy();
    unshareAgentBtn.click();
    await Promise.resolve();
    fixture.detectChanges();
    expect(shareAgentSession).toHaveBeenCalledWith('agent-1', false, '/repo');

    // 4. Shared file inline rename invokes renameSharedFile
    const renameBtn = fixture.nativeElement.querySelector(
      '[data-testid="collab-rename-file-btn-src/main.ts"]',
    ) as HTMLButtonElement;
    expect(renameBtn).toBeTruthy();
    renameBtn.click();
    fixture.detectChanges();
    const renameInput = fixture.nativeElement.querySelector(
      '[data-testid="collab-rename-input-src/main.ts"]',
    ) as HTMLInputElement;
    renameInput.value = 'src/renamed.ts';
    renameInput.dispatchEvent(new Event('input'));
    fixture.detectChanges();
    const submitBtn = fixture.nativeElement.querySelector(
      '[data-testid="collab-rename-submit-btn"]',
    ) as HTMLButtonElement;
    submitBtn.click();
    await Promise.resolve();
    expect(renameSharedFile).toHaveBeenCalledWith('src/main.ts', 'src/renamed.ts');

    // 5. Guest UI enforces per-terminal writableParticipantIds (term-a RW, term-b RO)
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
            activeFile: 'src/renamed.ts',
            line: 1,
            column: 1,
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
            activeFile: 'src/renamed.ts',
            line: 1,
            column: 1,
            canRunTerminal: true,
            canControlDebugger: false,
            online: true,
            fingerprint: 'fp-guest',
          },
        ],
        pendingRequests: [],
        chat: [],
        sharedTerminals: [
          {
            terminalId: 'term-a',
            title: 'zsh',
            shared: true,
            readOnlyByDefault: true,
            writableParticipantIds: ['guest-2'],
          },
          {
            terminalId: 'term-b',
            title: 'pwsh',
            shared: true,
            readOnlyByDefault: true,
            writableParticipantIds: [],
          },
        ],
      },
    });
    fixture.detectChanges();
    expect(
      fixture.nativeElement.querySelector('[data-testid="collab-term-input-term-a"]'),
    ).toBeTruthy();
    expect(
      fixture.nativeElement.querySelector('[data-testid="collab-term-input-term-b"]'),
    ).toBeNull();
  });

  it('[M-4] synchronizes SuperEditorComponent follow pause/resume with CollabService.pauseFollow()', async () => {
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
      imports: [SuperEditorComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: COLLAB_BACKEND_API, useValue: fakeBackend },
        { provide: EDITOR_BACKEND_API, useValue: new InMemoryEditorBackend() },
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
            column: 1,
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
    collab.toggleFollow('host');
    expect(collab.followPaused()).toBe(false);

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('followingUser', 'HostA');
    const comp = fixture.componentInstance;
    const sub = comp.followPausedChange.subscribe((paused) => {
      if (paused) {
        collab.pauseFollow();
      } else {
        collab.resumeFollow();
      }
    });
    fixture.detectChanges();

    // User scrolls/types in SuperEditor -> pauseFollowIfActive() emits followPausedChange(true)
    comp.menusTabsSvc.pauseFollowIfActive();
    expect(comp.followPaused()).toBe(true);
    expect(collab.followPaused()).toBe(true);

    // Incoming presence move while paused MUST NOT trigger pendingFollowNavigation
    const seqBefore = collab.pendingFollowNavigation()?.seq ?? 0;
    emitEvent({
      event: 'presence',
      presence: {
        participantId: 'host',
        name: 'HostA',
        colorToken: '--dc-collab-1',
        filePath: 'src/other.ts',
        line: 99,
        column: 4,
      },
    });
    expect(collab.pendingFollowNavigation()?.seq ?? 0).toBe(seqBefore);

    // Clicking Resume Follow in editor emits followPausedChange(false) -> resumes CollabService
    comp.onResumeFollow();
    expect(comp.followPaused()).toBe(false);
    expect(collab.followPaused()).toBe(false);

    emitEvent({
      event: 'presence',
      presence: {
        participantId: 'host',
        name: 'HostA',
        colorToken: '--dc-collab-1',
        filePath: 'src/resumed.ts',
        line: 21,
        column: 3,
      },
    });
    expect(collab.pendingFollowNavigation()?.filePath).toBe('src/resumed.ts');
    expect(collab.pendingFollowNavigation()?.lineNumber).toBe(21);

    // [NEU-N-1] Reverse sync: CollabPanel pausing/resuming updates SuperEditor banner via followPausedExternal
    fixture.componentRef.setInput('followPausedExternal', true);
    fixture.detectChanges();
    expect(comp.followPaused()).toBe(true);
    fixture.componentRef.setInput('followPausedExternal', false);
    fixture.detectChanges();
    expect(comp.followPaused()).toBe(false);

    sub.unsubscribe();
  });
});
