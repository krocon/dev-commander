import { TestBed } from '@angular/core/testing';
import { LayoutService, ToastService } from '@dev-commander/ui-kit';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  IdeWorkbenchController,
  describeBackendError,
  isRestrictedModeError,
} from './workbench/ide-workbench.controller';
import type { ShellConsoleHandle } from './workbench/workbench.handles';

const RESTRICTED_ERROR = {
  code: 'permissionDenied',
  message:
    'Workspace is in Restricted Mode. Trust this folder in Security Center before modifying files or running commands.',
  path: '/workspace/dev-commander',
};

// Only the methods the run path uses are faked, so new handle methods do not break this spec.
function fakeShell(run: ShellConsoleHandle['runCommandInActiveTab']): ShellConsoleHandle {
  const partial: Partial<ShellConsoleHandle> = {
    openCommandTab: vi.fn().mockResolvedValue(undefined),
    openNewTabInCwd: vi.fn().mockResolvedValue(undefined),
    launchProfileById: vi.fn().mockResolvedValue(undefined),
    runCommandInActiveTab: run,
  };
  return partial as ShellConsoleHandle;
}

async function settle(): Promise<void> {
  TestBed.tick();
  await Promise.resolve();
  await Promise.resolve();
}

describe('Running package scripts in the terminal', () => {
  let wb: IdeWorkbenchController;
  let toasts: ToastService;

  beforeEach(() => {
    TestBed.resetTestingModule();
    TestBed.configureTestingModule({ providers: [IdeWorkbenchController] });
    wb = TestBed.inject(IdeWorkbenchController);
    toasts = TestBed.inject(ToastService);
    toasts.clear();
  });

  const titles = () => toasts.toasts().map((t) => t.title);

  it('hands the script to the terminal and only then announces it', async () => {
    let finish: () => void = () => undefined;
    const run = vi.fn(() => new Promise<void>((resolve) => (finish = resolve)));
    wb.shellRef.set(fakeShell(run));

    wb.runScript('dev');

    expect(run).toHaveBeenCalledTimes(1);
    const [command, cwd] = run.mock.calls[0] as unknown as [string, string];
    expect(command).toMatch(/^(pnpm|yarn|bun) dev$|^npm run dev$/);
    expect(cwd).toBe(wb.activeProjectRoot());
    expect(titles()).toEqual([]);

    finish();
    await settle();
    expect(titles()).toEqual([`Running ${command}`]);
    expect(wb.lastRunMessage()).toBe(`Running: ${command}`);
  });

  it('opens the terminal and runs the script once the lazily loaded console exists', async () => {
    const run = vi.fn().mockResolvedValue(undefined);
    const layout = TestBed.inject(LayoutService);

    wb.runScript('build');
    await settle();
    expect(run).not.toHaveBeenCalled();
    expect(layout.bottomDock().open).toBe(true);
    expect(layout.bottomDock().activeToolId).toBe('terminal');

    wb.shellRef.set(fakeShell(run));
    await settle();
    expect(run).toHaveBeenCalledTimes(1);
    expect((run.mock.calls[0] as [string])[0]).toContain('build');
  });

  it('keeps every command that was requested before the console existed', async () => {
    const run = vi.fn().mockResolvedValue(undefined);
    wb.runScript('lint');
    wb.runScript('test');
    wb.shellRef.set(fakeShell(run));
    await settle();
    expect(run.mock.calls.map((call) => (call as [string])[0].split(' ').pop())).toEqual([
      'lint',
      'test',
    ]);
  });

  it('explains Restricted Mode instead of claiming the script is running', async () => {
    const run = vi.fn().mockRejectedValue(RESTRICTED_ERROR);
    wb.shellRef.set(fakeShell(run));
    const restrictedBefore = wb.securityService.restrictedMode();

    wb.runScript('dev');
    await settle();

    const shown = toasts.toasts();
    expect(shown).toHaveLength(1);
    expect(shown[0].severity).toBe('warning');
    expect(shown[0].title).toContain('Restricted Mode');
    expect(shown[0].title).toContain('was not started');
    expect(shown[0].detail).toContain('Trust this folder');
    expect(titles().some((title) => title.startsWith('Running'))).toBe(false);
    // The trust decision stays with the user: the Security Center is opened, nothing is trusted.
    const leftDock = TestBed.inject(LayoutService).leftDock();
    expect(leftDock.open).toBe(true);
    expect([leftDock.primaryToolId, leftDock.secondaryToolId]).toContain('security');
    expect(wb.securityService.restrictedMode()).toBe(restrictedBefore);
    expect(wb.securityInitialTab()).toBe('trust-security');
    expect(run).toHaveBeenCalledTimes(1);
  });

  it('reports any other terminal start failure with the backend message', async () => {
    wb.shellRef.set(fakeShell(vi.fn().mockRejectedValue(new Error('shell not found: fish'))));

    wb.runScript('dev');
    await settle();

    const shown = toasts.toasts();
    expect(shown).toHaveLength(1);
    expect(shown[0].severity).toBe('error');
    expect(shown[0].title).toContain('Could not start');
    expect(shown[0].detail).toBe('shell not found: fish');
  });

  it('runs an editor gutter script in the folder of the edited package.json', async () => {
    const run = vi.fn().mockResolvedValue(undefined);
    wb.shellRef.set(fakeShell(run));
    wb.activeEditorBuffer.set({
      path: '/workspace/dev-commander/apps/ide/package.json',
      title: 'package.json',
    } as never);

    wb.runScriptFromEditor('start');
    await settle();

    expect((run.mock.calls[0] as [string, string])[1]).toBe('/workspace/dev-commander/apps/ide');
  });

  it('uses the same reporting for the pnpm panel run buttons', async () => {
    const run = vi.fn().mockRejectedValue(RESTRICTED_ERROR);
    wb.shellRef.set(fakeShell(run));

    wb.onPackageScriptRun({
      packageName: 'ide',
      manifestPath: '/workspace/dev-commander/apps/ide/package.json',
      relDir: 'apps/ide',
      scriptName: 'start',
      command: 'ng serve',
      resolvedCommand: 'pnpm start',
      packageManager: 'pnpm',
      debug: false,
      lineNumber: 5,
    });
    await settle();

    expect(run).toHaveBeenCalledWith('pnpm start', '/workspace/dev-commander/apps/ide');
    expect(toasts.toasts()[0].title).toContain('Restricted Mode');
  });

  it('recognises the backend Restricted Mode error and extracts messages', () => {
    expect(isRestrictedModeError(RESTRICTED_ERROR)).toBe(true);
    expect(isRestrictedModeError(new Error('spawn failed'))).toBe(false);
    expect(describeBackendError('plain text')).toBe('plain text');
    expect(describeBackendError(undefined)).toBe('');
  });
});
