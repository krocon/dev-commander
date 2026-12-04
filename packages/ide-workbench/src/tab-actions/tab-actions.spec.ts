import { TestBed } from '@angular/core/testing';
import { CopyPathDialogComponent } from './copy-path-dialog.component';
import { CreateGistDialogComponent } from './create-gist-dialog.component';
import { LocalHistoryLabelDialogComponent } from './local-history-label-dialog.component';
import {
  CopyPathCopiedEvent,
  CreateGistResult,
  LocalHistoryLabelEvent,
  buildCopyReferenceOptions,
} from './tab-actions.models';

describe('Tab Actions Dialogs (Prompt 034)', () => {
  it('builds all 6 Copy Path/Reference formats including line:column and remote permalink', () => {
    const options = buildCopyReferenceOptions({
      filePath: '/workspace/dev-commander/apps/ide/package.json',
      workspaceRoot: '/workspace/dev-commander',
      repoRoot: '/workspace/dev-commander',
      line: 14,
      column: 5,
      remoteRepoUrl: 'https://github.com/krocon/dev-commander',
      branchOrCommit: 'main',
    });

    expect(options.length).toBe(6);
    expect(options[0]?.value).toBe('/workspace/dev-commander/apps/ide/package.json');
    expect(options[1]?.value).toBe('package.json');
    expect(options[2]?.value).toBe('apps/ide/package.json');
    expect(options[3]?.value).toBe('apps/ide/package.json');
    expect(options[4]?.value).toBe('apps/ide/package.json:14:5');
    expect(options[5]?.value).toBe(
      'https://github.com/krocon/dev-commander/blob/main/apps/ide/package.json#L14',
    );
  });

  it('supports 1-6 quick-pick keyboard shortcuts in <dc-copy-path-dialog>', async () => {
    TestBed.configureTestingModule({
      imports: [CopyPathDialogComponent],
    });
    const fixture = TestBed.createComponent(CopyPathDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.detectChanges();

    let copiedEvent: CopyPathCopiedEvent | null = null;
    fixture.componentInstance.copied.subscribe((ev) => {
      copiedEvent = ev;
    });

    const keyEvent = new KeyboardEvent('keydown', { key: '2' });
    fixture.componentInstance.onKeydown(keyEvent);
    await Promise.resolve();
    fixture.detectChanges();

    expect(copiedEvent).not.toBeNull();
    expect((copiedEvent as CopyPathCopiedEvent | null)?.option.id).toBe('fileName');
    expect((copiedEvent as CopyPathCopiedEvent | null)?.option.value).toBe('package.json');
  });

  it('defaults <dc-create-gist-dialog> to Secret, warns on Public, and creates deterministic gist URL', async () => {
    TestBed.configureTestingModule({
      imports: [CreateGistDialogComponent],
    });
    const fixture = TestBed.createComponent(CreateGistDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('initialFileName', 'demo.ts');
    fixture.componentRef.setInput('initialContent', 'export const answer = 42;\n');
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    expect(comp.visibility()).toBe('secret');

    comp.setVisibility('public');
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Public visibility warning');

    let result: CreateGistResult | null = null;
    comp.gistCreated.subscribe((res) => {
      result = res;
    });

    await comp.submitGist();
    fixture.detectChanges();

    expect(result).not.toBeNull();
    expect((result as CreateGistResult | null)?.url).toContain('https://gist.github.com/');
    expect((result as CreateGistResult | null)?.visibility).toBe('public');
  });

  it('validates and emits milestone label from <dc-local-history-label-dialog>', () => {
    TestBed.configureTestingModule({
      imports: [LocalHistoryLabelDialogComponent],
    });
    const fixture = TestBed.createComponent(LocalHistoryLabelDialogComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('filePath', '/workspace/dev-commander/apps/ide/src/app/app.ts');
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    let emitted: LocalHistoryLabelEvent | null = null;
    comp.labelCreated.subscribe((ev) => {
      emitted = ev;
    });

    comp.submitLabel();
    expect(comp.errorMessage()).not.toBeNull();
    expect(emitted).toBeNull();

    comp.applyPreset('Before refactor');
    comp.submitLabel();
    expect((emitted as LocalHistoryLabelEvent | null)?.label).toBe('Before refactor');
  });
});
