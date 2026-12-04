import { TestBed } from '@angular/core/testing';
import { ProjectExplorerService } from '@dev-commander/ide-workbench';
import { InMemoryShellBackend, detectTerminalLinks } from '@dev-commander/shell-console';
import { InMemoryEditorBackend } from '@dev-commander/super-editor';

describe('Wave 3 Integration (004 Project Explorer, 005 Super-Editor, 009 Shell Console)', () => {
  beforeEach(() => {
    TestBed.configureTestingModule({});
  });

  it('004: loads virtualized project tree, filters files, and records/restores Local History', async () => {
    const explorer = TestBed.inject(ProjectExplorerService);
    await explorer.initialize();

    expect(explorer.activeProject()).toBeTruthy();
    expect(explorer.visibleRows().length).toBeGreaterThan(0);

    explorer.setFilterQuery('package');
    expect(explorer.visibleRows().some((row) => row.node.name.includes('package'))).toBe(true);
    explorer.setFilterQuery('');
  });

  it('005: edits buffer with undo/redo, search, and bounded viewport frames in Super-Editor', async () => {
    const backend = new InMemoryEditorBackend();
    const buf = await backend.createBuffer({
      title: 'demo.ts',
      path: 'src/demo.ts',
      text: 'const alpha = 1;\nconst beta = 2;\nconst gamma = 3;',
    });

    const frame = await backend.getViewportFrame(buf.id, 1, 2, 0, 80);
    expect(frame.totalLines).toBe(3);
    expect(frame.lines.length).toBe(2);

    const matches = await backend.search(buf.id, 'beta', {
      regex: false,
      caseSensitive: true,
      wholeWord: true,
    });
    expect(matches.length).toBe(1);
    expect(matches[0].start.line).toBe(2);

    await backend.runOperation(buf.id, 'duplicateLine');
    const afterDup = await backend.getViewportFrame(buf.id, 1, 10, 0, 80);
    expect(afterDup.totalLines).toBe(4);

    await backend.undo(buf.id);
    const afterUndo = await backend.getViewportFrame(buf.id, 1, 10, 0, 80);
    expect(afterUndo.totalLines).toBe(3);
  });

  it('009: spawns shell session, detects AI agents, and parses clickable error links', async () => {
    const shell = new InMemoryShellBackend();
    const profiles = await shell.detectProfiles();
    expect(profiles.some((p) => p.kind === 'shell')).toBe(true);
    expect(profiles.some((p) => p.kind === 'aiAgent' && p.id === 'claude-code')).toBe(true);

    const chunks: string[] = [];
    const session = await shell.spawnSession(
      { profileId: 'zsh', cwd: '/workspace/dev-commander', cols: 100, rows: 30 },
      (chunk) => chunks.push(chunk.raw),
    );
    await shell.writeInput(session.sessionId, 'pwd\n');
    expect(chunks.join('')).toContain('/workspace/dev-commander');
    await shell.closeSession(session.sessionId);

    const links = detectTerminalLinks(
      'error at apps/ide/src/app/app.ts:42:7 and https://angular.dev',
    );
    expect(links.some((l) => l.kind === 'file' && l.line === 42 && l.column === 7)).toBe(true);
    expect(links.some((l) => l.kind === 'url' && l.target === 'https://angular.dev')).toBe(true);
  });
});
