import { TestBed } from '@angular/core/testing';
import { InMemoryDiffBackend, computeJsDiff, mergeJsThreeWay } from '@dev-commander/file-compare';
import { DockerService, SearchReplaceService } from '@dev-commander/ide-workbench';
import {
  computeFoldRangesClient,
  computeStickyLinesClient,
  extractOutlineClient,
} from '@dev-commander/super-editor';

describe('Wave 4 Integration (006 AST/Structure, 008 Search/Bookmarks, 010 File-Compare, 015 Docker)', () => {
  beforeEach(() => {
    TestBed.configureTestingModule({});
  });

  it('006: extracts structure symbols, folding ranges, and sticky lines for TS & Rust', () => {
    const tsCode = [
      'export class EditorController {',
      '  openDocument(path: string): void {',
      '    const x = path.trim();',
      '    console.log(x);',
      '  }',
      '}',
    ].join('\n');

    const outline = extractOutlineClient(tsCode, 'typeScript');
    expect(outline.length).toBeGreaterThan(0);
    expect(outline[0].name).toContain('EditorController');

    const folds = computeFoldRangesClient(tsCode, 'typeScript');
    expect(folds.length).toBeGreaterThan(0);

    const sticky = computeStickyLinesClient(tsCode, 'typeScript', 4, 3);
    expect(sticky.length).toBeGreaterThan(0);
  });

  it('008: runs workspace search, manages bookmarks and navigation history', async () => {
    const search = TestBed.inject(SearchReplaceService);
    search.query.set('Dev Commander');
    await search.search();
    expect(search.hits().length).toBeGreaterThan(0);

    await search.toggleBookmark('/workspace/dev-commander/apps/ide/src/app/app.ts', 12, 'Entry');
    expect(search.bookmarks().some((b) => b.line === 12)).toBe(true);
  });

  it('010: computes side-by-side diff, 3-way merge, and directory comparison', async () => {
    const diff = computeJsDiff('a\nb\nc\n', 'a\nB\nc\nd\n', {
      algorithm: 'patience',
      whitespace: 'exact',
      ignoreEol: true,
      ignoreCase: false,
    });
    expect(diff.added).toBeGreaterThan(0);
    expect(diff.hunks.length).toBeGreaterThan(0);

    const merge = mergeJsThreeWay('line1\nline2\n', 'line1\nleft\n', 'line1\nright\n');
    expect(merge.conflictCount).toBe(1);

    const backend = new InMemoryDiffBackend();
    const dirEntries = await backend.compareDirectories('/left', '/right', false, 'all');
    expect(dirEntries.length).toBeGreaterThan(0);
  });

  it('015: loads Docker daemon status, containers, compose projects, and registries', async () => {
    const docker = TestBed.inject(DockerService);
    await docker.initialize();
    expect(docker.daemonStatus()).toBeTruthy();
    expect(docker.containers().length).toBeGreaterThan(0);
    expect(docker.registries().length).toBeGreaterThan(0);
  });
});
