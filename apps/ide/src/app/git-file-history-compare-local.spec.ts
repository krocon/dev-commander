import { ComponentFixture, TestBed } from '@angular/core/testing';
import { DIFF_BACKEND_API, InMemoryDiffBackend } from '@dev-commander/file-compare/backend';
import { GitFileHistoryTabComponent } from '@dev-commander/git-browser';
import {
  CommitGraphRow,
  GIT_BACKEND_API,
  GitFileDiffPair,
  GitFileRevisionDiffOptions,
} from '@dev-commander/git-browser/backend';
import { afterEach, describe, expect, it, vi } from 'vitest';

const COMMIT: CommitGraphRow = {
  commit: {
    hash: 'c3c3c3c3aaaa1111',
    shortHash: 'c3c3c3c',
    author: 'Ada',
    timestamp: '2026-12-10T09:30:00+01:00',
    subject: 'feat: add logo',
    parents: [],
    refs: [],
    lane: 0,
  },
  lane: 0,
  colorIndex: 0,
  edges: [],
  activeLanes: [],
};

/**
 * Prompt 032, review round 2 (G1): since the comparison with the local file refuses binary
 * files, oversized files and folders, the file history must show that reason. It used to
 * swallow the error and show the "select a commit" placeholder.
 */
describe('Prompt 032 - GitFileHistoryTabComponent: Compare with Local', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
  });

  async function settle(fixture: ComponentFixture<unknown>): Promise<void> {
    for (let i = 0; i < 3; i++) {
      fixture.detectChanges();
      await fixture.whenStable();
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    fixture.detectChanges();
  }

  async function open(filePath: string, localError: string) {
    const getFileRevisionsDiff = vi.fn(
      async (
        _repo: string,
        path: string,
        options: GitFileRevisionDiffOptions,
      ): Promise<GitFileDiffPair> => {
        if (options.compareWithLocal) {
          // What `compare_revision_with_local` answers through `git_file_diff_pair`.
          throw new Error(localError);
        }
        return {
          path,
          leftLabel: 'c3c3c3c^',
          rightLabel: 'c3c3c3c',
          leftContent: 'before\n',
          rightContent: 'after\n',
        };
      },
    );
    TestBed.configureTestingModule({
      imports: [GitFileHistoryTabComponent],
      providers: [
        {
          provide: GIT_BACKEND_API,
          useValue: { fileHistory: vi.fn(async () => [COMMIT]), getFileRevisionsDiff },
        },
        { provide: DIFF_BACKEND_API, useFactory: () => new InMemoryDiffBackend() },
      ],
    });
    const fixture = TestBed.createComponent(GitFileHistoryTabComponent);
    fixture.componentRef.setInput('repoPath', '/repo');
    fixture.componentRef.setInput('filePath', filePath);
    await settle(fixture);
    return { fixture, getFileRevisionsDiff };
  }

  const host = (fixture: ComponentFixture<unknown>) => fixture.nativeElement as HTMLElement;
  const errorText = (fixture: ComponentFixture<unknown>): string | null =>
    host(fixture).querySelector('[data-testid="git-history-diff-error"]')?.textContent?.trim() ??
    null;

  it('shows why a binary file cannot be compared with the local version', async () => {
    const message = 'src/logo.bin is a binary file and cannot be compared as text';
    const { fixture, getFileRevisionsDiff } = await open('src/logo.bin', message);

    // The commit diff itself still loads and is shown.
    expect(fixture.componentInstance.activeDiff()?.rightContent).toBe('after\n');
    expect(errorText(fixture)).toBeNull();
    expect(host(fixture).querySelector('dc-file-compare')).not.toBeNull();

    fixture.componentInstance.toggleCompareWithLocal();
    await settle(fixture);

    expect(getFileRevisionsDiff).toHaveBeenLastCalledWith('/repo', 'src/logo.bin', {
      commitHash: COMMIT.commit.hash,
      baseCommitHash: undefined,
      compareWithLocal: true,
    });
    const alert = host(fixture).querySelector('[data-testid="git-history-diff-error"]');
    expect(alert?.getAttribute('role')).toBe('alert');
    expect(errorText(fixture)).toBe(message);
    expect(host(fixture).querySelector('dc-file-compare')).toBeNull();
    expect(host(fixture).querySelector('.dc-gh-right')?.textContent).not.toContain(
      'Select a commit on the left',
    );

    // Switching the comparison off again brings the commit diff back and clears the message.
    fixture.componentInstance.toggleCompareWithLocal();
    await settle(fixture);
    expect(errorText(fixture)).toBeNull();
    expect(fixture.componentInstance.activeDiff()?.rightContent).toBe('after\n');
    expect(host(fixture).querySelector('dc-file-compare')).not.toBeNull();
  });

  it('shows the reason for an oversized file and for the history of a folder', async () => {
    const big = await open(
      'data/big.csv',
      'data/big.csv is 20971520 bytes in the working tree; files larger than 16 MB are not loaded as text',
    );
    big.fixture.componentInstance.toggleCompareWithLocal();
    await settle(big.fixture);
    expect(errorText(big.fixture)).toContain('files larger than 16 MB are not loaded as text');
    TestBed.resetTestingModule();

    const folder = await open('site', 'site is not a file in c3c3c3c3aaaa1111');
    folder.fixture.componentInstance.toggleCompareWithLocal();
    await settle(folder.fixture);
    expect(errorText(folder.fixture)).toBe('site is not a file in c3c3c3c3aaaa1111');
    expect(host(folder.fixture).querySelector('.dc-gh-right')?.textContent).not.toContain(
      'Select a commit on the left',
    );
  });
});
