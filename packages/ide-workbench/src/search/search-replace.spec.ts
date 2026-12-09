import { TestBed } from '@angular/core/testing';
import { BookmarksPanelComponent } from './bookmarks-panel.component';
import { FindInFilesComponent } from './find-in-files.component';
import { QuickNavComponent, parseLineColumnInput } from './quick-nav.component';
import { BrowserWorkspaceSearchFake } from './search-replace.in-memory';
import {
  SearchReplaceService,
  WORKSPACE_SEARCH_API,
  parseFileMasks,
} from './search-replace.service';

describe('Global Search, Replace, Quick Nav & Bookmarks (Prompt 008)', () => {
  it('parses file masks and line:col inputs', () => {
    expect(parseFileMasks('*.ts, !*.spec.ts; src/*.rs')).toEqual([
      '*.ts',
      '!*.spec.ts',
      'src/*.rs',
    ]);
    expect(parseLineColumnInput('42')).toEqual({ line: 42, column: 1 });
    expect(parseLineColumnInput(':42:8')).toEqual({ line: 42, column: 8 });
    expect(parseLineColumnInput('0')).toBeNull();
    expect(parseLineColumnInput('abc')).toBeNull();
  });

  it('searches with file masks, performs selective replace, and tracks navigation history & bookmarks', async () => {
    const fake = new BrowserWorkspaceSearchFake();
    TestBed.configureTestingModule({
      providers: [{ provide: WORKSPACE_SEARCH_API, useValue: fake }],
    });
    const service = TestBed.inject(SearchReplaceService);

    service.query.set('SearchReplaceService');
    service.fileMaskInput.set('*.ts, !*.spec.ts');
    const stats = await service.search();

    expect(stats?.totalHits).toBe(1);
    expect(service.hits()[0]?.relPath).toBe(
      'packages/ide-workbench/src/search/search-replace.service.ts',
    );

    // Replace in selected files
    service.fileMaskInput.set('*.ts');
    await service.search();
    expect(service.matchedFilePaths().length).toBe(2);

    const specPath =
      '/workspace/dev-commander/packages/ide-workbench/src/search/search-replace.spec.ts';
    service.toggleFileSelectionForReplace(specPath);
    service.replacement.set('WorkspaceSearchSvc');
    const summary = await service.replaceSelected();

    expect(summary?.filesModified).toBe(1);
    expect(summary?.skippedFiles).toBe(1);
    expect(summary?.historySnapshotIds.length).toBe(1);
    expect(
      fake.getFileContent('packages/ide-workbench/src/search/search-replace.service.ts'),
    ).toContain('WorkspaceSearchSvc');
    expect(
      fake.getFileContent('packages/ide-workbench/src/search/search-replace.spec.ts'),
    ).toContain('SearchReplaceService');

    // Navigation history back/forward
    service.recordLocation({
      filePath: '/workspace/dev-commander/apps/ide/src/app/app.ts',
      relPath: 'apps/ide/src/app/app.ts',
      line: 4,
      column: 1,
    });
    service.recordLocation({
      filePath: '/workspace/dev-commander/crates/dc-core/src/search.rs',
      relPath: 'crates/dc-core/src/search.rs',
      line: 5,
      column: 1,
    });
    expect(service.canGoBack()).toBe(true);
    expect(service.back()?.relPath).toBe('apps/ide/src/app/app.ts');
    expect(service.canGoForward()).toBe(true);
    expect(service.forward()?.relPath).toBe('crates/dc-core/src/search.rs');

    // Bookmarks toggle, mnemonic assignment & removal
    await service.loadBookmarks();
    const created = await service.toggleBookmark(
      '/workspace/dev-commander/crates/dc-core/src/search.rs',
      1,
      'Search options struct',
    );
    expect(created).not.toBeNull();
    if (created) {
      const withMnemonic = await service.setBookmarkMnemonic(created.id, '9');
      expect(withMnemonic.mnemonic).toBe('9');
      expect(service.findBookmarkByMnemonic('9')?.id).toBe(created.id);
      expect(await service.removeBookmark(created.id)).toBe(true);
    }
  });

  it('renders <dc-find-in-files>, <dc-quick-nav>, and <dc-bookmarks-panel>', async () => {
    const fake = new BrowserWorkspaceSearchFake();
    TestBed.configureTestingModule({
      imports: [FindInFilesComponent, QuickNavComponent, BookmarksPanelComponent],
      providers: [{ provide: WORKSPACE_SEARCH_API, useValue: fake }],
    });

    const findFixture = TestBed.createComponent(FindInFilesComponent);
    findFixture.detectChanges();
    findFixture.componentInstance.searchService.query.set('search_workspace');
    await findFixture.componentInstance.runSearch();
    findFixture.detectChanges();
    expect(findFixture.componentInstance.gridRows().length).toBe(1);
    expect(findFixture.componentInstance.highlightedSegment().match).toBe('search_workspace');

    const navFixture = TestBed.createComponent(QuickNavComponent);
    navFixture.componentRef.setInput('open', true);
    navFixture.componentInstance.setMode('line');
    navFixture.componentInstance.query.set('12:4');
    navFixture.detectChanges();
    expect(navFixture.componentInstance.rows().length).toBe(1);
    expect(navFixture.componentInstance.rows()[0]?.target.line).toBe(12);
    expect(navFixture.componentInstance.rows()[0]?.target.column).toBe(4);

    const bmFixture = TestBed.createComponent(BookmarksPanelComponent);
    await bmFixture.componentInstance.searchService.loadBookmarks();
    bmFixture.detectChanges();
    expect(bmFixture.componentInstance.visibleBookmarks().length).toBeGreaterThanOrEqual(3);
  });
});
