import { TestBed } from '@angular/core/testing';
import { DEFAULT_DIFF_OPTIONS } from '@dev-commander/file-compare/backend';
import { ShellConsoleComponent } from '@dev-commander/shell-console';
import {
  InMemoryShellBackend,
  SHELL_BACKEND_API,
  ShellProfile,
} from '@dev-commander/shell-console/backend';
import {
  EDITOR_BACKEND_API,
  InMemoryEditorBackend,
  SuperEditorComponent,
} from '@dev-commander/super-editor';
import { createTauriAppearancePersistence } from '@dev-commander/tauri-adapters/appearance';
import { TauriDiffBackend, createDiffBackend } from '@dev-commander/tauri-adapters/diff';
import { TauriEditorBackend, createEditorBackend } from '@dev-commander/tauri-adapters/editor';
import { TauriGitBackend, createGitBackend } from '@dev-commander/tauri-adapters/git';
import { TauriShellBackend, createShellBackend } from '@dev-commander/tauri-adapters/shell';
import { StandaloneDesktopBridge } from '@dev-commander/tauri-adapters/standalone';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';

interface TauriInternalsMock {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void) => number;
  unregisterCallback: (id: number) => void;
  metadata?: {
    currentWindow: { label: string };
    currentWebview: { label: string; windowLabel: string };
  };
}

interface TauriEventPluginInternalsMock {
  unregisterListener: (event: string, eventId: number) => void;
}

describe('Prompt 059: Standalone Apps, Shared Tauri Adapters, CLI Race & Modularization', () => {
  const originalInternals = (globalThis as unknown as { __TAURI_INTERNALS__?: TauriInternalsMock })
    .__TAURI_INTERNALS__;
  const originalEventInternals = (
    globalThis as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__?: TauriEventPluginInternalsMock }
  ).__TAURI_EVENT_PLUGIN_INTERNALS__;
  const originalIsTauri = (globalThis as unknown as { isTauri?: unknown }).isTauri;

  afterEach(() => {
    const g = globalThis as unknown as {
      __TAURI_INTERNALS__?: TauriInternalsMock;
      __TAURI_EVENT_PLUGIN_INTERNALS__?: TauriEventPluginInternalsMock;
      isTauri?: unknown;
    };
    if (originalInternals === undefined) {
      delete g.__TAURI_INTERNALS__;
    } else {
      g.__TAURI_INTERNALS__ = originalInternals;
    }
    if (originalEventInternals === undefined) {
      delete g.__TAURI_EVENT_PLUGIN_INTERNALS__;
    } else {
      g.__TAURI_EVENT_PLUGIN_INTERNALS__ = originalEventInternals;
    }
    if (originalIsTauri === undefined) {
      delete g.isTauri;
    } else {
      g.isTauri = originalIsTauri;
    }
  });

  function installTauriMock(
    handler: (cmd: string, args?: Record<string, unknown>) => unknown,
  ): ReturnType<typeof vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>> {
    const invokeSpy = vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(
      async (cmd, args) => handler(cmd, args),
    );
    const g = globalThis as unknown as {
      __TAURI_INTERNALS__: TauriInternalsMock;
      __TAURI_EVENT_PLUGIN_INTERNALS__: TauriEventPluginInternalsMock;
      isTauri: boolean;
    };
    g.isTauri = true;
    g.__TAURI_INTERNALS__ = {
      invoke: invokeSpy,
      transformCallback: () => 1,
      unregisterCallback: () => undefined,
      metadata: {
        currentWindow: { label: 'main' },
        currentWebview: { label: 'main', windowLabel: 'main' },
      },
    };
    g.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: () => undefined,
    };
    return invokeSpy;
  }

  it('opens CLI initialFilePaths even when they arrive after initial SuperEditor bootstrap (CLI race regression)', async () => {
    const backend = new InMemoryEditorBackend();
    const openSpy = vi.spyOn(backend, 'openBuffer');

    await TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    }).compileComponents();

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'welcome.ts', path: 'welcome.ts', language: 'typeScript', text: '// welcome\n' },
    ]);
    fixture.detectChanges();
    await vi.waitFor(() => expect(fixture.componentInstance.buffers().length).toBe(1));
    expect(fixture.componentInstance.buffers()[0].title).toBe('welcome.ts');

    // Simulate async CLI launch context resolving AFTER SuperEditor initialized on welcome.ts
    fixture.componentRef.setInput('initialFilePaths', ['/tmp/project/src/main.rs']);
    fixture.detectChanges();

    await vi.waitFor(() =>
      expect(
        fixture.componentInstance.buffers().some((b) => b.path === '/tmp/project/src/main.rs'),
      ).toBe(true),
    );
    expect(openSpy).toHaveBeenCalledWith('/tmp/project/src/main.rs');
    expect(fixture.componentInstance.buffers().some((b) => b.title === 'welcome.ts')).toBe(false);
  });

  it('spawns the requested CLI --profile in ShellConsoleComponent via defaultProfileId', async () => {
    const profiles: ShellProfile[] = [
      {
        id: 'bash',
        label: 'Bash',
        command: '/bin/bash',
        args: ['-l'],
        kind: 'shell',
        available: true,
      },
      {
        id: 'zsh',
        label: 'Zsh (Local)',
        command: '/bin/zsh',
        args: ['-l'],
        kind: 'shell',
        available: true,
      },
    ];
    const backend = new InMemoryShellBackend();
    vi.spyOn(backend, 'detectProfiles').mockResolvedValue(profiles);
    const spawnSpy = vi.spyOn(backend, 'spawnSession');

    await TestBed.configureTestingModule({
      imports: [ShellConsoleComponent],
      providers: [{ provide: SHELL_BACKEND_API, useValue: backend }],
    }).compileComponents();

    const fixture = TestBed.createComponent(ShellConsoleComponent);
    fixture.componentRef.setInput('initialCwd', '/tmp/shell-test');
    fixture.componentRef.setInput('defaultProfileId', 'ZSH');
    fixture.detectChanges();

    await vi.waitFor(() => expect(spawnSpy).toHaveBeenCalled());
    expect(spawnSpy.mock.calls[0][0].profileId).toBe('zsh');
    expect(spawnSpy.mock.calls[0][0].cwd).toBe('/tmp/shell-test');
  });

  it('routes shared @dev-commander/tauri-adapters directly to live Tauri IPC commands on desktop', async () => {
    const invokeSpy = installTauriMock((cmd) => {
      if (cmd === 'editor_list_buffers') return [];
      if (cmd === 'diff_compute') {
        return {
          hunks: [],
          leftLines: [],
          rightLines: [],
          addedLines: 0,
          removedLines: 0,
          changedLines: 0,
          algorithm: 'myers',
          elapsedMs: 1,
        };
      }
      if (cmd === 'git_status') {
        return {
          branch: 'main',
          detached: false,
          ahead: 0,
          behind: 0,
          staged: [],
          unstaged: [],
          untracked: [],
          conflicted: [],
        };
      }
      if (cmd === 'detect_shell_profiles') return [];
      if (cmd === 'load_appearance_settings') {
        return { ideThemeId: 'islands-dark', editorSchemeId: 'islands-dark', compactMode: false };
      }
      if (cmd === 'get_cli_launch_context') return { filePaths: ['/tmp/demo.ts'], mode: null };
      if (cmd === 'authorize_save_merge_dialog') return '/tmp/merged.rs';
      return null;
    });

    const editor = createEditorBackend();
    const diff = createDiffBackend();
    const git = createGitBackend();
    const shell = createShellBackend();
    const appearance = createTauriAppearancePersistence();
    const bridge = new StandaloneDesktopBridge();

    expect(editor).toBeInstanceOf(TauriEditorBackend);
    expect(diff).toBeInstanceOf(TauriDiffBackend);
    expect(git).toBeInstanceOf(TauriGitBackend);
    expect(shell).toBeInstanceOf(TauriShellBackend);

    await editor.listBuffers();
    await diff.computeDiff('a', 'b', DEFAULT_DIFF_OPTIONS);
    await git.getStatus('/tmp/repo');
    await shell.detectProfiles();
    await appearance.load();
    const cliCtx = await bridge.getCliLaunchContext<{ filePaths: string[] }>();
    const savePath = await bridge.authorizeSaveMergeDialog('Save Merge', 'merged.rs');
    await bridge.saveMergeOutput('/tmp/merged.rs', 'resolved\n');
    await bridge.setWindowTitle('Demo - File-Compare');

    expect(cliCtx?.filePaths).toEqual(['/tmp/demo.ts']);
    expect(savePath).toBe('/tmp/merged.rs');
    const calledCmds = invokeSpy.mock.calls.map((c) => c[0]);
    expect(calledCmds).toContain('editor_list_buffers');
    expect(calledCmds).toContain('diff_compute');
    expect(calledCmds).toContain('git_status');
    expect(calledCmds).toContain('detect_shell_profiles');
    expect(calledCmds).toContain('load_appearance_settings');
    expect(calledCmds).toContain('get_cli_launch_context');
    expect(calledCmds).toContain('authorize_save_merge_dialog');
    expect(calledCmds).toContain('save_merge_output');
    expect(calledCmds).toContain('set_window_title');
  });

  it('hydrates IDE CLI launch context (dc --diff) on desktop startup', async () => {
    installTauriMock((cmd, args) => {
      if (cmd === 'get_app_info') {
        return {
          name: 'Dev Commander',
          version: '0.1.0',
          os: 'macos',
          arch: 'aarch64',
          tauriVersion: '2',
        };
      }
      if (cmd === 'detect_shell_profiles') return [];
      if (cmd === 'get_ide_cli_launch_context') {
        return {
          action: { kind: 'openDiff', left: '/tmp/a.ts', right: '/tmp/b.ts' },
          files: [],
          wait: false,
          newWindow: false,
        };
      }
      if (cmd === 'read_text_file') {
        return args?.['path'] === '/tmp/a.ts' ? 'const a = 1;\n' : 'const a = 2;\n';
      }
      return null;
    });

    await TestBed.configureTestingModule({
      imports: [App],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    await app.ngOnInit();

    expect(app.compareLeftLabel()).toBe('/tmp/a.ts');
    expect(app.compareLeftContent()).toBe('const a = 1;\n');
    expect(app.compareRightContent()).toBe('const a = 2;\n');
    expect(app.layoutService.bottomDock().activeToolId).toBe('compare');
    fixture.destroy();
  });
});
