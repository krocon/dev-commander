import { TestBed } from '@angular/core/testing';
import {
  InMemoryShellBackend,
  SHELL_BACKEND_API,
  ShellConsoleComponent,
  TerminalExplainErrorEvent,
  classifyTerminalCommandRisk,
  redactTerminalSecrets,
  synthesizeTerminalCommand,
} from './index';

describe('ShellConsoleComponent Wave-3 Features (Prompts 038 & 044)', () => {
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

  it('toggles inline Terminal AI prompt bar via Cmd+I, renders Shared badge, and emits Explain Error on non-zero exit', async () => {
    const backend = new InMemoryShellBackend();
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

    // Insert Only populates focused pane inputDraft without executing
    comp.insertAiCommand('git status --short');
    fixture.detectChanges();
    expect(comp.focusedPaneState()?.inputDraft).toBe('git status --short');
    expect(comp.aiPromptOpen()).toBe(false);

    // Non-zero exit shows Explain / Fix Error with AI chip and emits sanitized event
    const emitted: TerminalExplainErrorEvent[] = [];
    comp.explainErrorRequested.subscribe((ev) => emitted.push(ev));

    await comp.runCommandInActiveTab('fail');
    fixture.detectChanges();
    const chip = fixture.nativeElement.querySelector(
      '.shell-ai-fix-chip',
    ) as HTMLButtonElement | null;
    expect(chip).toBeTruthy();
    expect(chip?.textContent).toContain('Explain / Fix Error with AI');

    chip?.click();
    expect(emitted.length).toBe(1);
    expect(emitted[0]?.exitCode).toBe(1);
  });
});
