import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { ShellConsoleComponent, describeTerminalStartError } from '@dev-commander/shell-console';
import {
  InMemoryShellBackend,
  SHELL_BACKEND_API,
  ShellBackendApi,
  ShellOutputChunk,
  ShellProfile,
  SpawnShellRequest,
} from '@dev-commander/shell-console/backend';
import {
  SECURITY_CENTER_BACKEND_API,
  SecurityCenterBackendApi,
  SecurityCenterService,
} from '@dev-commander/ide-workbench';
import { describe, expect, it, vi } from 'vitest';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import { IdeWorkbenchController } from './workbench/ide-workbench.controller';
import { WorkspaceTrustPromptComponent } from './workbench/workspace-trust-prompt.component';
import { WorkspaceTrustPromptService } from './workbench/workspace-trust-prompt.service';

const ZSH: ShellProfile = {
  id: 'zsh',
  label: 'Zsh',
  kind: 'shell',
  command: '/bin/zsh',
  args: ['-l'],
  available: true,
};

const RESTRICTED_ERROR = {
  code: 'permissionDenied',
  message:
    'Workspace is in Restricted Mode. Trust this folder in Security Center before modifying files or running commands.',
  path: '/projects/color-commander',
};

interface FakeShellBackend extends ShellBackendApi {
  readonly spawnSession: ReturnType<typeof vi.fn<ShellBackendApi['spawnSession']>>;
  readonly writeInput: ReturnType<typeof vi.fn<ShellBackendApi['writeInput']>>;
  readonly chunkSinks: Map<string, (chunk: ShellOutputChunk) => void>;
  blockWith: unknown;
}

function createFakeBackend(blockWith: unknown = null): FakeShellBackend {
  const chunkSinks = new Map<string, (chunk: ShellOutputChunk) => void>();
  let seq = 1;
  const backend: FakeShellBackend = {
    blockWith,
    chunkSinks,
    detectProfiles: vi.fn().mockResolvedValue([ZSH]),
    spawnSession: vi.fn<ShellBackendApi['spawnSession']>(
      async (request: SpawnShellRequest, onChunk: (chunk: ShellOutputChunk) => void) => {
        if (backend.blockWith) {
          throw backend.blockWith;
        }
        const sessionId = `pty-${seq++}`;
        chunkSinks.set(sessionId, onChunk);
        return {
          sessionId,
          profileId: request.profileId ?? 'zsh',
          command: request.command ?? '/bin/zsh',
          cwd: request.cwd ?? '/',
          cols: 80,
          rows: 24,
        };
      },
    ),
    writeInput: vi.fn<ShellBackendApi['writeInput']>().mockResolvedValue(undefined),
    resizeSession: vi.fn().mockResolvedValue(undefined),
    sendSignal: vi.fn().mockResolvedValue(undefined),
    closeSession: vi.fn().mockResolvedValue(0),
  };
  return backend;
}

async function createConsole(backend: ShellBackendApi, autoStart = true) {
  TestBed.resetTestingModule();
  await TestBed.configureTestingModule({
    imports: [ShellConsoleComponent],
    providers: [{ provide: SHELL_BACKEND_API, useValue: backend }],
  }).compileComponents();
  const fixture = TestBed.createComponent(ShellConsoleComponent);
  fixture.componentRef.setInput('initialCwd', '/projects/color-commander');
  fixture.componentRef.setInput('autoStart', autoStart);
  await settle(fixture);
  return fixture;
}

/** Lets profile detection, the auto-start, and their rendering finish. */
async function settle(fixture: { detectChanges(): void; whenStable(): Promise<unknown> }) {
  fixture.detectChanges();
  await fixture.whenStable();
  await new Promise<void>((resolve) => setTimeout(resolve, 0));
  fixture.detectChanges();
  await fixture.whenStable();
}

function buttonByText(root: HTMLElement, text: string): HTMLButtonElement | undefined {
  return Array.from(root.querySelectorAll('button')).find((btn) =>
    (btn.textContent ?? '').includes(text),
  );
}

describe('Terminal start: Restricted Mode, visible errors, and a usable shell', () => {
  it('classifies spawn failures for the terminal panel', () => {
    expect(describeTerminalStartError(RESTRICTED_ERROR, '/fallback')).toEqual({
      kind: 'restricted',
      message: RESTRICTED_ERROR.message,
      cwd: '/projects/color-commander',
    });
    // A plain OS permission error is not a trust problem.
    expect(
      describeTerminalStartError({ code: 'permissionDenied', message: 'EACCES /bin/zsh' }, '/cwd')
        .kind,
    ).toBe('failed');
    expect(describeTerminalStartError(new Error('spawn failed'), '/cwd')).toEqual({
      kind: 'failed',
      message: 'spawn failed',
      cwd: '/cwd',
    });
    expect(describeTerminalStartError('boom', '/cwd').message).toBe('boom');
    expect(describeTerminalStartError(undefined, '/cwd').message).toContain('Unknown error');
  });

  it('explains a Restricted Mode refusal and starts the shell once the folder is trusted', async () => {
    const backend = createFakeBackend(RESTRICTED_ERROR);
    const fixture = await createConsole(backend);
    const comp = fixture.componentInstance;
    const root: HTMLElement = fixture.nativeElement;

    // Auto-start was refused: the panel says why instead of staying silent.
    expect(backend.spawnSession).toHaveBeenCalledTimes(1);
    expect(comp.tabs().length).toBe(0);
    expect(comp.startError()?.kind).toBe('restricted');
    const alert = root.querySelector('.shell-start-error');
    expect(alert?.getAttribute('role')).toBe('alert');
    expect(alert?.textContent).toContain('Restricted Mode');
    expect(alert?.textContent).toContain('/projects/color-commander');
    expect(buttonByText(root, 'Open Security Center')).toBeTruthy();

    // The trust button asks the host; it never bypasses the backend check itself.
    const requested: string[] = [];
    comp.trustFolderRequested.subscribe((cwd) => requested.push(cwd));
    buttonByText(root, 'Trust Folder and Start Terminal')?.click();
    fixture.detectChanges();
    expect(requested).toEqual(['/projects/color-commander']);
    expect(comp.trustPending()).toBe(true);
    expect(backend.spawnSession).toHaveBeenCalledTimes(1);

    // Host could not persist trust: still blocked, button usable again.
    expect(await comp.completeTrustRequest(false)).toBe(false);
    expect(comp.trustPending()).toBe(false);
    expect(comp.startError()?.kind).toBe('restricted');

    // Host persisted trust: the shell starts in the project folder without another click.
    backend.blockWith = null;
    expect(await comp.completeTrustRequest(true)).toBe(true);
    fixture.detectChanges();
    expect(comp.startError()).toBeNull();
    expect(comp.tabs().length).toBe(1);
    expect(backend.spawnSession.mock.calls[1][0].cwd).toBe('/projects/color-commander');
    expect(root.querySelector('.shell-start-error')).toBeNull();
  });

  it('retries a blocked start when trust is granted elsewhere, and only then', async () => {
    const backend = createFakeBackend(RESTRICTED_ERROR);
    const fixture = await createConsole(backend);
    const comp = fixture.componentInstance;

    backend.blockWith = null;
    expect(await comp.retryBlockedStart()).toBe(true);
    expect(comp.tabs().length).toBe(1);
    // Nothing is blocked anymore, so a later trust change must not open more tabs.
    expect(await comp.retryBlockedStart()).toBe(false);
    expect(comp.tabs().length).toBe(1);
  });

  it('shows other start failures with a retry and keeps rejecting for programmatic callers', async () => {
    const backend = createFakeBackend({ code: 'ioError', message: 'failed to open pty' });
    const fixture = await createConsole(backend, false);
    const comp = fixture.componentInstance;
    const root: HTMLElement = fixture.nativeElement;

    expect(buttonByText(root, 'Start Terminal')).toBeTruthy();
    buttonByText(root, 'Start Terminal')?.click();
    await settle(fixture);
    expect(comp.startError()).toEqual({
      kind: 'failed',
      message: 'failed to open pty',
      cwd: '/projects/color-commander',
    });
    expect(root.querySelector('.shell-start-error')?.textContent).toContain('failed to open pty');
    expect(buttonByText(root, 'Trust Folder')).toBeUndefined();

    // Run buttons rely on the rejection to show their own message.
    await expect(comp.runCommandInActiveTab('pnpm start')).rejects.toEqual({
      code: 'ioError',
      message: 'failed to open pty',
    });
    expect(backend.writeInput).not.toHaveBeenCalled();

    backend.blockWith = null;
    buttonByText(root, 'Try Again')?.click();
    await settle(fixture);
    expect(comp.startError()).toBeNull();
    expect(comp.tabs().length).toBe(1);
  });

  it('runs a command that arrives during startup in the auto-started tab', async () => {
    const backend = createFakeBackend();
    TestBed.resetTestingModule();
    await TestBed.configureTestingModule({
      imports: [ShellConsoleComponent],
      providers: [{ provide: SHELL_BACKEND_API, useValue: backend }],
    }).compileComponents();
    const fixture = TestBed.createComponent(ShellConsoleComponent);
    fixture.componentRef.setInput('initialCwd', '/projects/color-commander');
    // No await: the console is still detecting profiles and auto-starting.
    const run = fixture.componentInstance.runCommandInActiveTab(
      'pnpm start',
      '/projects/color-commander',
    );
    fixture.detectChanges();
    await run;
    await fixture.whenStable();

    expect(backend.spawnSession).toHaveBeenCalledTimes(1);
    expect(fixture.componentInstance.tabs().length).toBe(1);
    expect(backend.writeInput).toHaveBeenCalledWith('pty-1', 'pnpm start\r');
  });

  it('sends keystrokes to the shell and shows its output', async () => {
    const backend = createFakeBackend();
    const fixture = await createConsole(backend);
    const comp = fixture.componentInstance;
    const tab = comp.tabs()[0];
    expect(tab.primary.cwd).toBe('/projects/color-commander');

    comp.onPaneTerminalData(tab.id, 'primary', tab.primary.sessionId, 'l');
    comp.onPaneTerminalData(tab.id, 'primary', tab.primary.sessionId, 's');
    comp.onPaneTerminalData(tab.id, 'primary', tab.primary.sessionId, '\r');
    expect(backend.writeInput.mock.calls.map((c) => c[1])).toEqual(['l', 's', '\r']);

    backend.chunkSinks.get(tab.primary.sessionId)?.({
      sessionId: tab.primary.sessionId,
      seq: 1,
      raw: 'package.json\r\nsrc\r\n',
      spans: [],
      links: [],
      exited: false,
    });
    const pane = comp.focusedPaneState();
    expect(pane?.lastCommand).toBe('ls');
    expect(pane?.recentPlainLines).toEqual(['package.json', 'src']);
  });

  it('waits for non-empty initialCwd before auto-starting instead of spawning placeholder cwd', async () => {
    const backend = createFakeBackend();
    TestBed.resetTestingModule();
    await TestBed.configureTestingModule({
      imports: [ShellConsoleComponent],
      providers: [{ provide: SHELL_BACKEND_API, useValue: backend }],
    }).compileComponents();
    const fixture = TestBed.createComponent(ShellConsoleComponent);
    fixture.componentRef.setInput('initialCwd', '');
    fixture.componentRef.setInput('autoStart', true);
    await settle(fixture);

    expect(backend.spawnSession).not.toHaveBeenCalled();

    fixture.componentRef.setInput('initialCwd', '/projects/trusted-workspace');
    await settle(fixture);

    expect(backend.spawnSession).toHaveBeenCalledTimes(1);
    expect(backend.spawnSession.mock.calls[0][0].cwd).toBe('/projects/trusted-workspace');
    expect(fixture.componentInstance.tabs().length).toBe(1);
  });

  it('works end to end against the browser fallback shell', async () => {
    const fixture = await createConsole(new InMemoryShellBackend());
    const comp = fixture.componentInstance;
    expect(comp.startError()).toBeNull();
    expect(comp.tabs().length).toBe(1);

    await comp.runCommandInActiveTab('echo hello-terminal');
    const lines = comp.focusedPaneState()?.recentPlainLines ?? [];
    expect(lines.some((line) => line === 'hello-terminal')).toBe(true);
  });
});

describe('Workspace Trust: persisted decisions and the startup dialog', () => {
  function createSecurityBackend(
    overrides: Partial<SecurityCenterBackendApi> = {},
  ): SecurityCenterBackendApi {
    return {
      loadTrust: vi.fn().mockResolvedValue({ trustedFolders: [] }),
      trustFolder: vi.fn().mockResolvedValue({ trustedFolders: ['/canonical/project'] }),
      revokeTrust: vi.fn().mockResolvedValue({ trustedFolders: [] }),
      scanWorkspaceSecrets: vi.fn().mockResolvedValue([]),
      scanSecretsText: vi.fn().mockResolvedValue([]),
      runDependencyAudit: vi
        .fn()
        .mockResolvedValue({ vulnerabilities: [], notes: [], offline: true, toolsExecuted: [] }),
      listProcesses: vi.fn().mockResolvedValue([]),
      listLogs: vi.fn().mockResolvedValue([]),
      listRecoveryBuffers: vi.fn().mockResolvedValue([]),
      discardRecovery: vi.fn().mockResolvedValue(0),
      listBackups: vi.fn().mockResolvedValue([]),
      createBackup: vi.fn(),
      restoreBackup: vi.fn(),
      discoverEnvFiles: vi.fn().mockResolvedValue([]),
      discoverBuildSystems: vi.fn().mockResolvedValue([]),
      exportDiagnosticsBundle: vi.fn(),
      ...overrides,
    } as SecurityCenterBackendApi;
  }

  it('trustFolderConfirmed resolves only after the backend persisted the decision', async () => {
    let release: (value: { trustedFolders: readonly string[] }) => void = () => undefined;
    const trustFolder = vi.fn(
      () =>
        new Promise<{ trustedFolders: readonly string[] }>((resolve) => {
          release = resolve;
        }),
    );
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        { provide: SECURITY_CENTER_BACKEND_API, useValue: createSecurityBackend({ trustFolder }) },
      ],
    });
    const security = TestBed.inject(SecurityCenterService);
    security.currentWorkspacePath.set('/link/project');
    expect(security.restrictedMode()).toBe(true);

    let settled: boolean | null = null;
    const pending = security.trustFolderConfirmed('/link/project').then((ok) => (settled = ok));
    await Promise.resolve();
    expect(trustFolder).toHaveBeenCalledWith('/link/project');
    expect(settled).toBeNull();
    expect(security.trustPersistedTick()).toBe(0);

    // The backend answers with the canonical path; the opened path must stay trusted.
    release({ trustedFolders: ['/canonical/project'] });
    await pending;
    expect(settled).toBe(true);
    expect(security.trustPersistedTick()).toBe(1);
    expect(security.restrictedMode()).toBe(false);
  });

  it('trustFolderConfirmed reports a failed persist so nothing is retried', async () => {
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        {
          provide: SECURITY_CENTER_BACKEND_API,
          useValue: createSecurityBackend({
            trustFolder: vi.fn().mockRejectedValue(new Error('disk full')),
          }),
        },
      ],
    });
    const security = TestBed.inject(SecurityCenterService);
    expect(await security.trustFolderConfirmed('/project')).toBe(false);
    expect(security.trustPersistedTick()).toBe(0);
  });

  function setupPrompt(
    state: 'trusted' | 'restricted' | 'undecided' | null,
    activeProjectRoot = signal(''),
  ) {
    const workspaceTrustPromptState = vi.fn().mockResolvedValue(state);
    const security = {
      trustFolderConfirmed: vi.fn().mockResolvedValue(true),
      revokeFolderTrust: vi.fn(),
    };
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({
      providers: [
        { provide: IdeBackendApi, useValue: { workspaceTrustPromptState } },
        { provide: SecurityCenterService, useValue: security },
        { provide: IdeWorkbenchController, useValue: { activeProjectRoot } },
      ],
    });
    return {
      prompt: TestBed.inject(WorkspaceTrustPromptService),
      security,
      workspaceTrustPromptState,
    };
  }

  it('asks only for folders nobody decided on', async () => {
    for (const state of ['trusted', 'restricted', null] as const) {
      const { prompt } = setupPrompt(state);
      await prompt.evaluate('/project');
      expect(prompt.pendingRoot()).toBeNull();
    }
    const { prompt, workspaceTrustPromptState } = setupPrompt('undecided');
    await prompt.evaluate('  ');
    expect(workspaceTrustPromptState).not.toHaveBeenCalled();
    await prompt.evaluate('/project');
    expect(prompt.pendingRoot()).toBe('/project');
  });

  it('persists "Trust Folder" and does not ask again in the same session', async () => {
    const { prompt, security, workspaceTrustPromptState } = setupPrompt('undecided');
    await prompt.evaluate('/project');
    await prompt.trust();
    expect(security.trustFolderConfirmed).toHaveBeenCalledWith('/project');
    expect(prompt.pendingRoot()).toBeNull();

    await prompt.evaluate('/project');
    expect(workspaceTrustPromptState).toHaveBeenCalledTimes(1);
    expect(prompt.pendingRoot()).toBeNull();
  });

  it('persists "Stay in Restricted Mode" as an explicit restriction', async () => {
    const { prompt, security } = setupPrompt('undecided');
    await prompt.evaluate('/project');
    prompt.stayRestricted();
    expect(security.revokeFolderTrust).toHaveBeenCalledWith('/project');
    expect(security.trustFolderConfirmed).not.toHaveBeenCalled();
    expect(prompt.pendingRoot()).toBeNull();
  });

  it('dismissing the dialog changes nothing, and switching folders drops a stale question', async () => {
    const { prompt, security, workspaceTrustPromptState } = setupPrompt('undecided');
    await prompt.evaluate('/project-a');
    prompt.decideLater();
    expect(security.revokeFolderTrust).not.toHaveBeenCalled();
    expect(security.trustFolderConfirmed).not.toHaveBeenCalled();

    await prompt.evaluate('/project-b');
    expect(prompt.pendingRoot()).toBe('/project-b');
    workspaceTrustPromptState.mockResolvedValue('trusted');
    await prompt.evaluate('/project-c');
    expect(prompt.pendingRoot()).toBeNull();
  });

  it('renders a blocking dialog with both choices when an undecided folder opens', async () => {
    const { security } = setupPrompt('undecided', signal('/projects/color-commander'));
    const fixture = TestBed.createComponent(WorkspaceTrustPromptComponent);
    await settle(fixture);

    const root: HTMLElement = fixture.nativeElement;
    const dialog = root.querySelector('dialog');
    expect(dialog?.hasAttribute('open')).toBe(true);
    // Escape and outside clicks must not silently skip the decision.
    expect(dialog?.getAttribute('closedby')).toBe('closerequest');
    expect(root.textContent).toContain('Do you trust the authors of this folder?');
    expect(root.textContent).toContain('Restricted Mode');
    expect(root.textContent).toContain('/projects/color-commander');
    expect(buttonByText(root, 'Trust Folder')).toBeTruthy();

    buttonByText(root, 'Stay in Restricted Mode')?.click();
    await settle(fixture);
    expect(security.revokeFolderTrust).toHaveBeenCalledWith('/projects/color-commander');
    expect(root.querySelector('dialog')?.hasAttribute('open')).toBe(false);
  });
});
