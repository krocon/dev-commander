import { TestBed } from '@angular/core/testing';
import {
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

describe('Wave 5 Integration (007 Structured, 012 npm/Frameworks, 017 Settings)', () => {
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

  it('012: scans pnpm workspace packages and generates Angular/NestJS/Vue/React files', async () => {
    const pkgs = TestBed.inject(WorkspacePackagesService);
    await pkgs.refresh();
    expect(pkgs.report()?.packageManager).toBe('pnpm');
    expect(pkgs.packages().length).toBeGreaterThan(0);

    const ngFiles = buildLocalFrameworkPreview('angularComponent', 'status-pill', 'apps/ide/src');
    expect(ngFiles.length).toBeGreaterThan(0);
    expect(ngFiles[0].content).toContain('@Component');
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
