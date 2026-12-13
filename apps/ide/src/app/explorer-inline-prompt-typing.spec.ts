import { ComponentFixture, TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it } from 'vitest';
import { ProjectExplorerComponent } from '@dev-commander/ide-workbench/project-explorer';

/**
 * Regression: typing a file name into the explorer's inline "New file" prompt kept only the last
 * letter. The effect that focuses the prompt and selects its text re-ran on every keystroke (it
 * read the whole prompt state, value included), so each new letter replaced the selected text.
 */
describe('Explorer inline prompt keeps what is typed', () => {
  afterEach(() => {
    document.body.innerHTML = '';
    TestBed.resetTestingModule();
  });

  async function flush(fixture: ComponentFixture<ProjectExplorerComponent>): Promise<void> {
    fixture.detectChanges();
    await Promise.resolve();
    await Promise.resolve();
    fixture.detectChanges();
  }

  async function mount(): Promise<ComponentFixture<ProjectExplorerComponent>> {
    await TestBed.configureTestingModule({
      imports: [ProjectExplorerComponent],
    }).compileComponents();
    const fixture = TestBed.createComponent(ProjectExplorerComponent);
    document.body.appendChild(fixture.nativeElement);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 0));
    fixture.detectChanges();
    return fixture;
  }

  /** Types like a user: the browser inserts at the caret (replacing a selection), then `input`. */
  async function typeText(
    fixture: ComponentFixture<ProjectExplorerComponent>,
    input: HTMLInputElement,
    text: string,
  ): Promise<void> {
    for (const ch of text) {
      input.setRangeText(ch, input.selectionStart ?? 0, input.selectionEnd ?? 0, 'end');
      input.dispatchEvent(new Event('input', { bubbles: true }));
      await flush(fixture);
    }
  }

  function promptInput(fixture: ComponentFixture<ProjectExplorerComponent>): HTMLInputElement {
    const el = (fixture.nativeElement as HTMLElement).querySelector(
      '#dc-explorer-prompt-input',
    ) as HTMLInputElement | null;
    expect(el).toBeTruthy();
    return el!;
  }

  it('keeps every letter of a new file name', async () => {
    const fixture = await mount();
    const pe = fixture.componentInstance;
    pe.startCreateInSelection('newFile');
    await flush(fixture);
    const input = promptInput(fixture);
    expect(document.activeElement).toBe(input);

    await typeText(fixture, input, 'test.ts');

    expect(input.value).toBe('test.ts');
    expect(pe.inlinePrompt()?.value).toBe('test.ts');
    // The caret sits after the text; nothing is selected.
    expect(input.selectionStart).toBe(7);
    expect(input.selectionEnd).toBe(7);
  });

  it('keeps the name stem selected only when a rename prompt opens, then lets it be replaced', async () => {
    const fixture = await mount();
    const pe = fixture.componentInstance;
    // A name with a stem and an extension (a dotfile such as `.gitignore` is selected whole).
    const fileRow = pe.visibleRows().find((r) => !r.node.isDir && r.node.name.lastIndexOf('.') > 0);
    expect(fileRow).toBeTruthy();
    pe.openRenamePrompt(fileRow!);
    await flush(fixture);
    const input = promptInput(fixture);
    const name = fileRow!.node.name;
    const ext = name.slice(name.lastIndexOf('.'));
    expect(input.selectionStart).toBe(0);
    expect(input.selectionEnd).toBe(name.lastIndexOf('.'));

    await typeText(fixture, input, 'renamed');

    expect(input.value).toBe(`renamed${ext}`);
    expect(pe.inlinePrompt()?.value).toBe(`renamed${ext}`);
  });
});
