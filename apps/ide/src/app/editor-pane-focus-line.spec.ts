import { TestBed } from '@angular/core/testing';
import { SuperEditorComponent } from '@dev-commander/super-editor';

describe('Editor pane focus line', () => {
  async function createEditor() {
    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'a.ts', path: 'src/a.ts', language: 'typeScript', text: 'const a = 1;\n' },
      { title: 'b.ts', path: 'src/b.ts', language: 'typeScript', text: 'const b = 2;\n' },
    ]);
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 20));
    fixture.detectChanges();
    return fixture;
  }

  it('draws no accent line above a focused editor that is not split', async () => {
    const fixture = await createEditor();
    const comp = fixture.componentInstance;
    comp.editorFocused.set(true);
    fixture.detectChanges();

    expect(comp.splitEnabled()).toBe(false);
    expect(comp.activePane()).toBe('primary');
    expect(fixture.nativeElement.querySelector('.se-pane-focused')).toBeNull();
  });

  it('still marks the focused pane while the editor is split', async () => {
    const fixture = await createEditor();
    const comp = fixture.componentInstance;
    await comp.toggleSplitView();
    comp.editorFocused.set(true);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const marked = fixture.nativeElement.querySelectorAll('.se-pane-focused');
    expect(marked.length).toBe(1);
    expect(marked[0].id).toBe('se-primary-viewport');

    await comp.toggleSplitView();
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.se-pane-focused')).toBeNull();
  });
});
