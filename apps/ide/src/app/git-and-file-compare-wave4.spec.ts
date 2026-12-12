import { TestBed } from '@angular/core/testing';
import {
  DIFF_BACKEND_API,
  FileCompareComponent,
  InMemoryDiffBackend,
  MergeChunk,
  MergeResult,
  patchMergeOutputForChunk,
  tokenizeDiffSyntaxLine,
} from '@dev-commander/file-compare';
import {
  CommitGraphRow,
  GIT_BACKEND_API,
  GitAdvancedPanelsComponent,
  GitBrowserComponent,
  GitConflictThreeWayPayload,
  InMemoryGitBackend,
} from '@dev-commander/git-browser';
import { vi } from 'vitest';
import { App } from './app';
import { TauriDiffBackend, TauriGitBackend } from './core/backend/tauri-domain-backends';

describe('Prompt 052: Git-Browser Complete Workflows & File-Compare UX', () => {
  beforeAll(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* jsdom stub */
        }
        unobserve(): void {
          /* jsdom stub */
        }
        disconnect(): void {
          /* jsdom stub */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  afterEach(() => {
    delete (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'];
  });

  it('routes TauriGitBackend and TauriDiffBackend to real IPC commands without stubs or fake inheritance', async () => {
    const invoked: { cmd: string; args: Record<string, unknown> }[] = [];
    (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'] = {
      invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
        invoked.push({ cmd, args });
        if (cmd === 'git_push') return 'Everything up-to-date';
        if (cmd === 'git_pull') return 'Already up to date.';
        if (cmd === 'git_fetch') return 'Fetched origin';
        if (cmd === 'git_suggest_conventional_scopes') return ['git-browser', 'file-compare'];
        if (cmd === 'ai_git_generate_commit_message') {
          return {
            message: 'feat(git-browser): wire real LLM commit generation',
            styleDetected: 'conventional',
            excludedFiles: 0,
            redactedSecrets: 0,
            truncated: false,
            providerLabel: 'Local Test',
            model: 'test-llm',
          };
        }
        if (cmd === 'diff_compute') {
          return {
            rows: [],
            unifiedLines: [],
            hunks: [],
            addedLines: 0,
            removedLines: 0,
            modifiedLines: 0,
            isIdentical: true,
          };
        }
        if (cmd === 'diff_compare_directories_with_options') return [];
        if (cmd === 'diff_save_text_file') return null;
        return null;
      }),
    };

    const git = new TauriGitBackend();
    const diff = new TauriDiffBackend();

    expect(diff).not.toBeInstanceOf(InMemoryDiffBackend);

    const pushOut = await git.push('/repo', {
      remote: 'origin',
      branch: 'main',
      setUpstream: true,
    });
    expect(pushOut).toBe('Everything up-to-date');
    expect(pushOut).not.toContain('Push completed in Tauri backend');

    await git.pull('/repo', { rebase: true });
    await git.fetch('/repo', undefined, true);

    const suggested = await git.suggestCommitMessage('/repo', [
      {
        path: 'packages/git-browser/src/git.ts',
        status: 'modified',
        staged: true,
        unstaged: false,
      },
    ]);
    expect(suggested).toBe('feat(git-browser): wire real LLM commit generation');
    expect(suggested).not.toMatch(/update \d+ files/);

    const scopes = await git.suggestConventionalScopes(['packages/git-browser/src/git.ts']);
    expect(scopes).toContain('git-browser');

    await diff.computeDiff('a', 'b', {
      algorithm: 'histogram',
      whitespace: 'exact',
      ignoreCase: false,
      ignoreEol: false,
    });
    await diff.compareDirectories('/left', '/right', true, 'all');
    await diff.saveTextFile('/tmp/merged.ts', 'const ok = true;\n');

    const cmds = invoked.map((entry) => entry.cmd);
    expect(cmds).toContain('git_push');
    expect(cmds).toContain('git_pull');
    expect(cmds).toContain('git_fetch');
    expect(cmds).toContain('ai_git_generate_commit_message');
    expect(cmds).toContain('git_suggest_conventional_scopes');
    expect(cmds).toContain('diff_compute');
    expect(cmds).toContain('diff_compare_directories_with_options');
    expect(cmds).toContain('diff_save_text_file');
  });

  it('renders GitAdvancedPanelsComponent with zero hardcoded PR #42 demo data and real backend wiring', async () => {
    const backend = new InMemoryGitBackend();
    const listPrSpy = vi.spyOn(backend, 'listPullRequests').mockResolvedValue([]);
    const createClSpy = vi.spyOn(backend, 'createChangelist');

    TestBed.configureTestingModule({
      imports: [GitAdvancedPanelsComponent],
      providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
    });

    const fixture = TestBed.createComponent(GitAdvancedPanelsComponent);
    fixture.componentRef.setInput('panel', 'prs');
    fixture.componentRef.setInput('repoPath', '/repo/live');
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 25));
    fixture.detectChanges();

    expect(listPrSpy).toHaveBeenCalledWith('/repo/live');
    const text = fixture.nativeElement.textContent as string;
    expect(text).not.toContain('#42');
    expect(text).not.toContain('Add 3-way merge');
    expect(text).toContain('No open Pull/Merge Requests found');

    fixture.componentRef.setInput('panel', 'changelists');
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 25));
    fixture.componentInstance.newChangelistName.set('Release Prep');
    await fixture.componentInstance.createChangelist();
    expect(createClSpy).toHaveBeenCalledWith('/repo/live', 'Release Prep');
  });

  it('fixes GitBrowserComponent author filter stability, commit-file diff preview vs open, tag classification, and hunk staging', async () => {
    const backend = new InMemoryGitBackend();
    const stageHunkSpy = vi.spyOn(backend, 'stageHunkPatch');

    TestBed.configureTestingModule({
      imports: [GitBrowserComponent],
      providers: [
        { provide: GIT_BACKEND_API, useValue: backend },
        { provide: DIFF_BACKEND_API, useFactory: () => new InMemoryDiffBackend() },
      ],
    });

    const fixture = TestBed.createComponent(GitBrowserComponent);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 40));
    fixture.detectChanges();

    const cmp = fixture.componentInstance;

    // 1. Author dropdown stays populated even after filtering to a single author
    const initialAuthors = cmp.uniqueAuthors();
    expect(initialAuthors.length).toBeGreaterThan(1);
    cmp.filterAuthor.set(initialAuthors[0]);
    await cmp.refreshAll();
    expect(cmp.uniqueAuthors().length).toBe(initialAuthors.length);

    // 2. Real tag classification vs branch names starting with 'v'
    cmp.branches.set([
      {
        name: 'v2-migration',
        fullRef: 'refs/heads/v2-migration',
        kind: 'local',
        isHead: false,
        targetHash: 'abc1234',
      },
      {
        name: 'release-2026',
        fullRef: 'refs/tags/release-2026',
        kind: 'tag',
        isHead: false,
        targetHash: 'abc1234',
      },
      {
        name: 'origin/main',
        fullRef: 'refs/remotes/origin/main',
        kind: 'remote',
        isHead: false,
        targetHash: 'abc1234',
      },
    ]);
    expect(cmp.refIcon('v2-migration')).toBe('git-branch');
    expect(cmp.refIcon('release-2026')).toBe('tag');
    expect(cmp.refIcon('origin/main')).toBe('globe');

    // 3. Clicking a commit changed file previews diff WITHOUT emitting openFileRequested
    const openedFiles: string[] = [];
    cmp.openFileRequested.subscribe((p) => openedFiles.push(p));
    const detail = cmp.selectedDetail();
    if (detail && detail.changedFiles.length > 0) {
      await cmp.openCommitFileDiff(detail.commit.hash, detail.changedFiles[0]);
      expect(openedFiles.length).toBe(0);
      expect(cmp.activeLogDiff()?.path).toBe(detail.changedFiles[0].path);
    }

    // 4. Hunk & Line staging panel calls stageHunkPatch
    const workingFiles = cmp.status().files;
    expect(workingFiles.length).toBeGreaterThan(0);
    await cmp.inspectWorkingFile(workingFiles[0].path);
    await cmp.setWorkingPreviewMode('hunks');
    expect(cmp.activeWorkingHunks().length).toBeGreaterThan(0);
    await cmp.stageHunk(cmp.activeWorkingHunks()[0], false);
    expect(stageHunkSpy).toHaveBeenCalled();

    // 5. Commit rows store synthetic graph data cleanly
    const synthRows: CommitGraphRow[] = [
      {
        commit: {
          hash: 'aaaa111',
          shortHash: 'aaaa111',
          parents: ['bbbb222'],
          author: 'A',
          timestamp: '2026-01-01',
          subject: 'head',
          refs: ['main'],
          lane: 0,
        },
        lane: 0,
        colorIndex: 0,
        activeLanes: [0],
        edges: [{ fromLane: 0, toLane: 0, colorIndex: 0 }],
      },
      {
        commit: {
          hash: 'cccc333',
          shortHash: 'cccc333',
          parents: ['bbbb222'],
          author: 'B',
          timestamp: '2026-01-01',
          subject: 'side branch head',
          refs: ['feat'],
          lane: 1,
        },
        lane: 1,
        colorIndex: 1,
        activeLanes: [0, 1],
        edges: [
          { fromLane: 0, toLane: 0, colorIndex: 0 },
          { fromLane: 1, toLane: 0, colorIndex: 1 },
        ],
      },
    ];
    cmp.commitRows.set(synthRows);
    fixture.detectChanges();
    expect(cmp.commitRows().length).toBe(2);

    // 6. Commit table row height matches Metro graph SVG height with seamless top/bottom bleed,
    // compact dynamic graph column width, and concentric circle marker for checked-out HEAD.
    cmp.status.set({
      ...cmp.status(),
      branch: 'main',
      headHash: 'aaaa111',
      detached: false,
    });
    fixture.detectChanges();

    const tableModel = cmp.commitTableModel();
    const bodyModel = tableModel.getBodyModel();
    expect(bodyModel.getRowHeight(0)).toBe(26);
    expect(cmp.commitTableOptions.horizontalBorderVisible).toBe(false);
    expect(cmp.graphColumnWidthPx()).toBe(50);

    const graphColRenderer = tableModel.getColumnDef(0)?.rendererMap?.body;
    expect(graphColRenderer).toBeTruthy();

    // Row 0 is checked-out HEAD -> concentric double circle (outer ring + inner dot).
    const headCellHost = document.createElement('div');
    graphColRenderer?.render(headCellHost, 0, 0, 'body', bodyModel, '', {} as never);
    expect(headCellHost.querySelector('circle.dc-gb-head-ring')).toBeTruthy();
    expect(headCellHost.querySelector('circle.dc-gb-head-dot')).toBeTruthy();

    // Row 1 is a regular side-branch commit -> single dot + unbroken pass-through rail + bleed.
    const cellHost = document.createElement('div');
    graphColRenderer?.render(cellHost, 1, 0, 'body', bodyModel, '', {} as never);
    const svg = cellHost.querySelector('svg.dc-gb-graph-svg');
    expect(svg?.getAttribute('height')).toBe('26');
    expect(cellHost.querySelector('circle.dc-gb-head-ring')).toBeFalsy();
    const lines = Array.from(svg?.querySelectorAll('line') ?? []);
    // Lane 0 passes straight through row 1 in one continuous rail (-0.5 -> 26.5) with zero gap.
    expect(
      lines.some((el) => el.getAttribute('y1') === '-0.5' && el.getAttribute('y2') === '26.5'),
    ).toBe(true);
    const bezier = svg?.querySelector('path')?.getAttribute('d') ?? '';
    expect(bezier).toContain('L 11 26.5');

    // Checked-out branch in the branch tree also carries the concentric circle marker.
    cmp.branches.set([
      {
        name: 'main',
        fullRef: 'refs/heads/main',
        kind: 'local',
        isHead: true,
        targetHash: 'aaaa111',
      },
      {
        name: 'feat/demo',
        fullRef: 'refs/heads/feat/demo',
        kind: 'local',
        isHead: false,
        targetHash: 'cccc333',
      },
    ]);
    fixture.detectChanges();
    const hostEl = fixture.nativeElement as HTMLElement;
    expect(hostEl.querySelector('.dc-gb-tree-row.head .dc-gb-head-circle')).toBeTruthy();
  });

  it('virtualizes 5,000+ rows, highlights syntax tokens, preserves manual merge edits, syncs checkboxes, and supports Undo/Redo in FileCompareComponent', async () => {
    TestBed.configureTestingModule({
      imports: [FileCompareComponent],
      providers: [{ provide: DIFF_BACKEND_API, useFactory: () => new InMemoryDiffBackend() }],
    });

    // 1. Pure helpers: syntax tokenization + manual edit preservation
    const tokens = tokenizeDiffSyntaxLine(`export const msg = "hello"; // note`);
    expect(tokens.some((t) => t.kind === 'keyword' && t.text === 'export')).toBe(true);
    expect(tokens.some((t) => t.kind === 'string' && t.text === '"hello"')).toBe(true);
    expect(tokens.some((t) => t.kind === 'comment')).toBe(true);

    const prevConflict: MergeChunk = {
      id: 1,
      kind: 'conflict',
      baseLines: ['const timeout = 1000;'],
      leftLines: ['const timeout = 2000;'],
      rightLines: ['const timeout = 3000;'],
      resolvedLines: null,
    };
    const nextConflict: MergeChunk = {
      ...prevConflict,
      resolvedLines: ['const timeout = 2000;'],
    };
    const mergeModel: MergeResult = {
      chunks: [
        {
          id: 0,
          kind: 'clean',
          baseLines: ['// header', 'const custom = 1;'],
          leftLines: ['// header', 'const custom = 1;'],
          rightLines: ['// header', 'const custom = 1;'],
          resolvedLines: ['// header', 'const custom = 1;'],
        },
        nextConflict,
        {
          id: 2,
          kind: 'clean',
          baseLines: ['// footer'],
          leftLines: ['// footer'],
          rightLines: ['// footer'],
          resolvedLines: ['// footer'],
        },
      ],
      conflictCount: 1,
      autoMergedCount: 0,
      hasConflicts: false,
      lineEnding: '\n',
      trailingNewline: true,
    };
    const userEdited = [
      '// header',
      'const custom = 999; // manual edit outside conflict',
      '<<<<<<< LEFT',
      'const timeout = 2000;',
      '=======',
      'const timeout = 3000;',
      '>>>>>>> RIGHT',
      '// footer',
    ].join('\n');

    const patched = patchMergeOutputForChunk(userEdited, prevConflict, nextConflict, mergeModel);
    expect(patched).not.toBeNull();
    expect(patched).toContain('const custom = 999; // manual edit outside conflict');
    expect(patched).toContain('const timeout = 2000;');
    expect(patched).not.toContain('<<<<<<<');

    // 2. Virtualization test: 5,000 lines should render a small bounded window of DOM rows
    const leftBig = Array.from({ length: 5000 }, (_, i) => `const line_${i} = ${i};`).join('\n');
    const rightBig = Array.from({ length: 5000 }, (_, i) =>
      i % 250 === 0 ? `const line_${i} = ${i + 1};` : `const line_${i} = ${i};`,
    ).join('\n');

    const fixture = TestBed.createComponent(FileCompareComponent);
    fixture.componentRef.setInput('mode', 'sideBySide');
    fixture.componentRef.setInput('leftContent', leftBig);
    fixture.componentRef.setInput('rightContent', rightBig);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 60));
    fixture.detectChanges();

    const cmp = fixture.componentInstance;
    expect(cmp.diffResult().rows.length).toBeGreaterThanOrEqual(5000);
    expect(cmp.visibleSideBySideRows().length).toBeLessThan(150);
    const domRows = (fixture.nativeElement as HTMLElement).querySelectorAll('.diff-row');
    expect(domRows.length).toBeLessThan(200);

    // 3. 3-way Merge: checkbox sync, Base pane toggle, Undo/Redo
    cmp.setMode('merge');
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 30));
    fixture.detectChanges();

    expect(cmp.showBasePane()).toBe(false);
    cmp.toggleBasePane();
    expect(cmp.showBasePane()).toBe(true);

    const firstConflict = cmp.mergeResult().chunks.find((c) => c.kind === 'conflict');
    expect(firstConflict).toBeDefined();
    const conflictId = firstConflict!.id;

    const beforeMerged = cmp.mergeOutputText();
    await cmp.resolveMergeChunk(conflictId, { kind: 'acceptLeft' });
    expect(cmp.isConflictSideChecked(conflictId, 'left')).toBe(true);
    expect(cmp.isConflictSideChecked(conflictId, 'right')).toBe(false);
    expect(cmp.undoStack().length).toBeGreaterThan(0);

    cmp.undoChange();
    expect(cmp.mergeOutputText()).toBe(beforeMerged);
    expect(cmp.redoStack().length).toBeGreaterThan(0);
    cmp.redoChange();
    expect(cmp.isConflictSideChecked(conflictId, 'left')).toBe(true);
  });

  it('wires App live VCS gutter hunks, blame overlays, 3-way conflict handoff, and honest Gist submission', async () => {
    TestBed.configureTestingModule({
      imports: [App],
    });
    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 40));
    fixture.detectChanges();

    const app = fixture.componentInstance;

    // 1. Resolve conflict handoff from GitBrowser -> FileCompare merge mode
    const payload: GitConflictThreeWayPayload = {
      path: 'src/conflict.ts',
      base: 'export const v = 1;\n',
      left: 'export const v = 2;\n',
      right: 'export const v = 3;\n',
    };
    app.onGitResolveConflict(payload);
    expect(app.effectiveCompareMode()).toBe('merge');
    expect(app.compareBaseContent()).toBe(payload.base);
    expect(app.compareMergeLeftContent()).toBe(payload.left);
    expect(app.compareMergeRightContent()).toBe(payload.right);
    expect(app.compareMergeTargetPath()).toContain('src/conflict.ts');
    expect(app.layoutService.bottomDock().activeToolId).toBe('compare');

    // 2. VCS overlays hydrate activeEditorGitHunks and activeEditorBlameAnnotations
    await app.refreshActiveEditorVcsOverlays(
      'packages/git-browser/src/git-browser.component.ts',
      true,
    );
    expect(app.activeEditorGitHunks().length).toBeGreaterThan(0);
    expect(app.activeEditorBlameAnnotations().length).toBeGreaterThan(0);

    // 3. Gist submission in non-desktop browser mode throws an honest error (never fabricates fake URLs)
    await expect(
      app.submitCreateGist({
        fileName: 'demo.ts',
        description: 'test',
        content: 'export const x = 1;',
        visibility: 'secret',
        provider: 'github',
        openInBrowser: false,
        copyUrlToClipboard: false,
        selectionOnly: false,
      }),
    ).rejects.toThrow(/desktop app/i);
  });
});
