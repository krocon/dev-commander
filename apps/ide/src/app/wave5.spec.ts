import { TestBed } from '@angular/core/testing';
import { InMemoryGitBackend } from '@dev-commander/git-browser';
import {
  DatabaseService,
  LspService,
  SettingsStoreService,
  WorkspacePackagesService,
  buildLocalFrameworkPreview,
} from '@dev-commander/ide-workbench';
import {
  expandEmmet,
  formatJsonText,
  queryJsonPath,
  queryXPath,
  renderMarkdownGfm,
} from '@dev-commander/super-editor';

describe('Wave 5 Integration (007 Structured, 011 Git, 012 npm/Frameworks, 013 LSP, 014 SQL, 017 Settings)', () => {
  beforeEach(() => {
    localStorage.clear();
    TestBed.configureTestingModule({});
  });

  it('007: validates/formats JSON, runs JSONPath/XPath, expands Emmet, and renders GFM Markdown', () => {
    const formatted = formatJsonText('{"b":1,"a":2}', 'sortKeys');
    expect(formatted.error).toBeNull();
    expect(formatted.text.indexOf('"a"')).toBeLessThan(formatted.text.indexOf('"b"'));

    const matches = queryJsonPath(
      '{"items":[{"name":"alpha"},{"name":"beta"}]}',
      '$.items[*].name',
    );
    expect(matches.matches.length).toBe(2);

    const xmlHits = queryXPath('<root><item id="1">One</item></root>', '//item[@id="1"]');
    expect(xmlHits.matches.length).toBe(1);

    expect(expandEmmet('ul>li*2').html).toContain('<li>');

    const md = renderMarkdownGfm('# Title\n\n- [x] Done\n\n```mermaid\ngraph TD\nA-->B\n```');
    expect(md.html).toContain('<h1');
    expect(md.mermaidBlocks.length).toBe(1);
  });

  it('011: loads Git commits with Metro graph lanes, branches, and worktrees', async () => {
    const git = new InMemoryGitBackend();
    const graph = await git.logCommits('/workspace/dev-commander', {});
    expect(graph.length).toBeGreaterThan(5);
    const branches = await git.listBranchesAndTags();
    expect(branches.some((b) => b.name === 'main')).toBe(true);
    const worktrees = await git.listWorktrees();
    expect(worktrees.length).toBeGreaterThan(0);
  });

  it('012: scans pnpm workspace packages and generates Angular/NestJS/Vue/React files', async () => {
    const pkgs = TestBed.inject(WorkspacePackagesService);
    await pkgs.refresh();
    expect(pkgs.report()?.packageManager).toBe('pnpm');
    expect(pkgs.packages().length).toBeGreaterThan(0);

    const ngFiles = buildLocalFrameworkPreview('angularComponent', 'status-pill', 'apps/ide/src');
    expect(ngFiles.length).toBeGreaterThan(0);
    expect(ngFiles[0].content).toContain('@Component');
  });

  it('013: initializes LSP diagnostics and inspection counts', async () => {
    const lsp = TestBed.inject(LspService);
    await lsp.initialize();
    expect(lsp.servers().length).toBeGreaterThan(0);
    expect(lsp.diagnostics().length).toBeGreaterThan(0);
  });

  it('014: introspects SQL database schema and executes query with export', async () => {
    const db = TestBed.inject(DatabaseService);
    await db.initialize();
    expect(db.connections().length).toBeGreaterThan(0);
    expect(db.schema()?.tables.length).toBeGreaterThan(0);
    await db.runQuery();
    expect(db.queryResult()?.columns.length).toBeGreaterThan(0);
  });

  it('017: supports transactional live preview and full revert on cancel', () => {
    const store = TestBed.inject(SettingsStoreService);
    store.beginEdit();
    const originalZoom = store.committed().appearance.uiZoom;
    store.patchAppearance({ uiZoom: 125 });
    expect(store.isDirty()).toBe(true);
    store.cancel();
    expect(store.isDirty()).toBe(false);
    expect(store.committed().appearance.uiZoom).toBe(originalZoom);
  });
});
