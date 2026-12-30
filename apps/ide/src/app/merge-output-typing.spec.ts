import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  DIFF_BACKEND_API,
  FileCompareComponent,
  InMemoryDiffBackend,
  MergeResult,
} from '@dev-commander/file-compare';
import { afterEach, describe, expect, it } from 'vitest';

/** Answers `mergeThreeWay` and `applyNonConflicting` only when the test says so. */
class HeldDiffBackend extends InMemoryDiffBackend {
  holdMerge = false;
  holdRender = false;
  private readonly waiting: (() => void)[] = [];

  override async mergeThreeWay(base: string, left: string, right: string): Promise<MergeResult> {
    if (this.holdMerge) await new Promise<void>((resolve) => this.waiting.push(resolve));
    return super.mergeThreeWay(base, left, right);
  }

  override async applyNonConflicting(result: MergeResult): Promise<string> {
    if (this.holdRender) await new Promise<void>((resolve) => this.waiting.push(resolve));
    return super.applyNonConflicting(result);
  }

  get held(): number {
    return this.waiting.length;
  }

  release(index = 0): void {
    this.waiting.splice(index, 1)[0]?.();
  }
}

describe('Three-way merge: text typed while a result is on its way', () => {
  let backend: HeldDiffBackend;
  let fixture: ComponentFixture<FileCompareComponent>;

  const settle = async (): Promise<void> => {
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 5));
    fixture.detectChanges();
  };

  const output = (): HTMLTextAreaElement =>
    (fixture.nativeElement as HTMLElement).querySelector<HTMLTextAreaElement>(
      '#dc-fc-merge-output',
    )!;

  const type = (text: string): void => {
    output().value = text;
    output().dispatchEvent(new Event('input', { bubbles: true }));
  };

  const open = async (prepare: (held: HeldDiffBackend) => void): Promise<void> => {
    backend = new HeldDiffBackend();
    prepare(backend);
    TestBed.configureTestingModule({
      imports: [FileCompareComponent],
      providers: [{ provide: DIFF_BACKEND_API, useValue: backend }],
    });
    fixture = TestBed.createComponent(FileCompareComponent);
    fixture.componentRef.setInput('mode', 'merge');
    fixture.componentRef.setInput('baseContent', 'const x = 1;\n');
    fixture.componentRef.setInput('mergeLeftContent', 'const x = 2;\n');
    fixture.componentRef.setInput('mergeRightContent', 'const x = 3;\n');
    await settle();
  };

  afterEach(() => TestBed.resetTestingModule());

  it('keeps it when the first merge is answered late, and still shows the conflicts', async () => {
    await open((held) => (held.holdMerge = true));
    expect(output().value).toBe('');

    type('typed early\n');
    backend.release();
    await settle();

    expect(output().value).toBe('typed early\n');
    expect(fixture.componentInstance.manualMergeEdited()).toBe(true);
    expect(fixture.componentInstance.mergeResult().hasConflicts).toBe(true);
  });

  it('shows the merge of the newest files when an older one is answered last', async () => {
    await open((held) => (held.holdMerge = true));
    fixture.componentRef.setInput('mergeLeftContent', 'const x = 1;\n');
    await settle();
    expect(backend.held).toBe(2);

    backend.release(1);
    await settle();
    expect(output().value).toBe('const x = 3;\n');
    backend.release(0);
    await settle();

    expect(output().value).toBe('const x = 3;\n');
    expect(fixture.componentInstance.mergeResult().hasConflicts).toBe(false);
  });

  it('asks before the answer to a resolved conflict replaces it', async () => {
    await open(() => undefined);
    const chunkId = fixture.componentInstance
      .mergeResult()
      .chunks.find((chunk) => chunk.kind === 'conflict')!.id;

    backend.holdRender = true;
    const resolved = fixture.componentInstance.resolveMergeChunk(chunkId, { kind: 'acceptLeft' });
    await settle();
    type('typed meanwhile\n');
    backend.release();
    await resolved;
    await settle();

    expect(output().value).toBe('typed meanwhile\n');
    expect(fixture.componentInstance.mergeOverwriteWarning()?.chunkId).toBe(chunkId);

    backend.holdRender = false;
    await fixture.componentInstance.confirmOverwriteMergeWarning();
    await settle();
    expect(output().value).toBe('const x = 2;\n');
  });
});
