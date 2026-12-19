import { TestBed } from '@angular/core/testing';
import {
  InMemoryShellBackend,
  SHELL_BACKEND_API,
  ShellConsoleComponent,
  TerminalExplainErrorEvent,
  classifyTerminalCommandRisk,
  classifyTerminalShortcut,
  redactTerminalSecrets,
  synthesizeTerminalCommand,
} from './index';

describe('ShellConsoleComponent Wave-3 & Wave-4 Features (Prompts 038, 044, 050)', () => {
  it('classifies command risks, synthesizes shell-aware commands, and redacts secrets', () => {
    expect(classifyTerminalCommandRisk('git status --short')).toBe('readOnly');
    expect(classifyTerminalCommandRisk('git reset --soft HEAD~1')).toBe('modifiesFiles');
    expect(classifyTerminalCommandRisk('rm -rf ./dist')).toBe('destructive');
    expect(classifyTerminalCommandRisk('git reset --hard HEAD~1')).toBe('destructive');

    const posix = synthesizeTerminalCommand('find large files over 25MB', 'zsh', '/workspace');
    expect(posix.command).toContain('find .');
    expect(posix.risk).toBe('readOnly');

    const pwsh = synthesizeTerminalCommand('find large files over 25MB', 'pwsh', 'C:\\repo');
    expect(pwsh.command).toContain('Get-ChildItem');
    expect(pwsh.risk).toBe('readOnly');

    const redacted = redactTerminalSecrets([
      'Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.secret',
      'OPENAI_API_KEY=sk-1234567890abcdefghijklmnop',
    ]);
    expect(redacted[0]).toContain('[REDACTED]');
    expect(redacted[0]).not.toContain('eyJhbGci');
    expect(redacted[1]).not.toContain('sk-1234567890');
  });

  it('routes platform-accurate copy/paste and SIGINT shortcuts without hijacking Ctrl+C selection', () => {
    // Windows/Linux: Ctrl+C with active selection copies; without selection sends SIGINT (\x03) to PTY
    expect(
      classifyTerminalShortcut(
        { key: 'c', ctrlKey: true, metaKey: false, shiftKey: false, altKey: false },
        { isMac: false, hasSelection: true, isAlternateBuffer: false },
      ),
    ).toBe('copy');
    expect(
      classifyTerminalShortcut(
        { key: 'c', ctrlKey: true, metaKey: false, shiftKey: false, altKey: false },
        { isMac: false, hasSelection: false, isAlternateBuffer: false },
      ),
    ).toBe('pty');
    expect(
      classifyTerminalShortcut(
        { key: 'v', ctrlKey: true, metaKey: false, shiftKey: true, altKey: false },
        { isMac: false, hasSelection: false, isAlternateBuffer: false },
      ),
    ).toBe('paste');

    // macOS: Cmd+C copies when selected, Cmd+V pastes, Cmd+K clears, Cmd+I opens AI prompt
    expect(
      classifyTerminalShortcut(
        { key: 'c', ctrlKey: false, metaKey: true, shiftKey: false, altKey: false },
        { isMac: true, hasSelection: true, isAlternateBuffer: false },
      ),
    ).toBe('copy');
    expect(
      classifyTerminalShortcut(
        { key: 'k', ctrlKey: false, metaKey: true, shiftKey: false, altKey: false },
        { isMac: true, hasSelection: false, isAlternateBuffer: false },
      ),
    ).toBe('clear');
    expect(
      classifyTerminalShortcut(
        { key: 'i', ctrlKey: false, metaKey: true, shiftKey: false, altKey: false },
        { isMac: true, hasSelection: false, isAlternateBuffer: false },
      ),
    ).toBe('host');

    // Ctrl+F passes to TUI when in alternate buffer (e.g. vim/less), opens search otherwise
    expect(
      classifyTerminalShortcut(
        { key: 'f', ctrlKey: true, metaKey: false, shiftKey: false, altKey: false },
        { isMac: false, hasSelection: false, isAlternateBuffer: true },
      ),
    ).toBe('pty');
    expect(
      classifyTerminalShortcut(
        { key: 'f', ctrlKey: true, metaKey: false, shiftKey: false, altKey: false },
        { isMac: false, hasSelection: false, isAlternateBuffer: false },
      ),
    ).toBe('host');
  });

  it('simulates real ANSI/VT100 echo, backspace, tab-completion, history, and carriage-return spinner', async () => {
    const backend = new InMemoryShellBackend();
    const rawChunks: string[] = [];
    const info = await backend.spawnSession({ cwd: '/workspace/demo' }, (chunk) => {
      if (chunk.raw) {
        rawChunks.push(chunk.raw);
      }
    });

    // Tab-completes 'spinn' -> 'spinner' and runs carriage-return progress output
    await backend.writeInput(info.sessionId, 'spinn\t\r');
    const joined = rawChunks.join('');
    expect(joined).toContain('er\r\n');
    expect(joined).toContain('\r\x1b[1;32mFinished\x1b[0m');

    // ArrowUp recalls previous command ('spinner') with line erase \r\x1b[K
    rawChunks.length = 0;
    await backend.writeInput(info.sessionId, '\x1b[A');
    expect(rawChunks.join('')).toContain('\r\x1b[K');
    expect(rawChunks.join('')).toContain('spinner');

    // Backspace erases character cleanly
    rawChunks.length = 0;
    await backend.writeInput(info.sessionId, '\x7f');
    expect(rawChunks.join('')).toBe('\x08 \x08');

    await backend.closeSession(info.sessionId);
  });

  it('mounts real terminal viewports without static prompt inputs, supports AI bar, split panes, and Explain Error', async () => {
    const backend = new InMemoryShellBackend();
    const writtenInputs: { sessionId: string; data: string }[] = [];
    const resizeCalls: { sessionId: string; cols: number; rows: number }[] = [];
    const origWrite = backend.writeInput.bind(backend);
    const origResize = backend.resizeSession.bind(backend);
    backend.writeInput = async (sessionId, data) => {
      writtenInputs.push({ sessionId, data });
      await origWrite(sessionId, data);
    };
    backend.resizeSession = async (sessionId, cols, rows) => {
      resizeCalls.push({ sessionId, cols, rows });
      await origResize(sessionId, cols, rows);
    };

    TestBed.configureTestingModule({
      imports: [ShellConsoleComponent],
      providers: [{ provide: SHELL_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(ShellConsoleComponent);
    fixture.componentRef.setInput('sharedMode', 'readWrite');
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 10));
    fixture.detectChanges();

    const comp = fixture.componentInstance;

    // Prompt 050: No legacy static prompt input bar or manual div log
    expect(fixture.nativeElement.querySelector('.shell-prompt-input')).toBeNull();
    expect(fixture.nativeElement.querySelector('.shell-prompt-bar')).toBeNull();
    expect(fixture.nativeElement.querySelectorAll('dc-terminal-pane-viewport').length).toBe(1);

    // Prompt 044 Shared Terminal Badge
    const sharedBadge = fixture.nativeElement.querySelector('.shell-shared-badge');
    expect(sharedBadge?.textContent).toContain('Shared');
    expect(sharedBadge?.textContent).toContain('RW');

    // Prompt 038 Cmd+I opens inline Terminal AI prompt bar
    expect(comp.aiPromptOpen()).toBe(false);
    comp.onHostKeydown(new KeyboardEvent('keydown', { key: 'i', metaKey: true }));
    fixture.detectChanges();
    expect(comp.aiPromptOpen()).toBe(true);
    expect(fixture.nativeElement.querySelector('dc-shell-ai-prompt-bar')).toBeTruthy();

    // Insert Only populates focused pane inputDraft AND writes command directly to PTY without CR
    comp.insertAiCommand('git status --short');
    fixture.detectChanges();
    expect(comp.focusedPaneState()?.inputDraft).toBe('git status --short');
    expect(comp.aiPromptOpen()).toBe(false);
    expect(writtenInputs.some((w) => w.data === 'git status --short')).toBe(true);

    // Split right creates an independent second terminal pane viewport with its own resize
    await comp.splitActiveTab('right');
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelectorAll('dc-terminal-pane-viewport').length).toBe(2);
    const activeTab = comp.activeTab();
    expect(activeTab?.secondary).toBeTruthy();
    if (activeTab?.secondary) {
      comp.onPaneResized(activeTab.id, 'secondary', activeTab.secondary.sessionId, {
        cols: 64,
        rows: 18,
      });
      expect(
        resizeCalls.some(
          (r) => r.sessionId === activeTab.secondary?.sessionId && r.cols === 64 && r.rows === 18,
        ),
      ).toBe(true);
    }

    // Non-zero exit shows Explain / Fix Error with AI chip and emits sanitized event
    const emitted: TerminalExplainErrorEvent[] = [];
    comp.explainErrorRequested.subscribe((ev) => emitted.push(ev));

    await comp.runCommandInActiveTab('fail');
    fixture.detectChanges();
    const chip = fixture.nativeElement.querySelector(
      '.shell-error-chip-bar .shell-ai-fix-chip',
    ) as HTMLButtonElement | null;
    expect(chip).toBeTruthy();
    expect(chip?.textContent).toContain('Explain / Fix Error with AI');

    chip?.click();
    expect(emitted.length).toBe(1);
    expect(emitted[0]?.exitCode).toBe(1);
  });
});
