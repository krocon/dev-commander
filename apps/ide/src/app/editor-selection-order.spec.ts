import { TestBed } from '@angular/core/testing';
import {
  EDITOR_BACKEND_API,
  EditorPosition,
  InMemoryEditorBackend,
  SuperEditorComponent,
  ViewportFrame,
} from '@dev-commander/super-editor';
import { afterEach, describe, expect, it, vi } from 'vitest';

/** Like the desktop backend: every call takes its own time, so a later call can win. */
class SlowCaretBackend extends InMemoryEditorBackend {
  readonly calls: string[] = [];

  override async setCaret(...args: Parameters<InMemoryEditorBackend['setCaret']>) {
    await new Promise((resolve) => setTimeout(resolve, 15));
    this.calls.push(`caret ${args[1].column}`);
    return super.setCaret(...args);
  }

  override async setSelection(
    ...args: Parameters<InMemoryEditorBackend['setSelection']>
  ): Promise<ViewportFrame> {
    const [, anchor, head] = args;
    this.calls.push(`select ${anchor.column}-${head.column}`);
    return super.setSelection(...args);
  }
}

describe('Order of pointer selections in the Super-Editor', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    TestBed.resetTestingModule();
  });

  async function mount(text: string) {
    const backend = new SlowCaretBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(SuperEditorComponent);
    const comp = fixture.componentInstance;
    fixture.componentRef.setInput('initialBuffers', [
      { path: '/w/a.ts', title: 'a.ts', text, language: 'typeScript' },
    ]);
    fixture.detectChanges();
    await comp.ready;
    const settle = async () => {
      for (let i = 0; i < 3; i += 1) {
        fixture.detectChanges();
        await new Promise((resolve) => setTimeout(resolve, 25));
      }
    };
    await settle();
    backend.calls.length = 0;
    const press = (column: number) => {
      vi.spyOn(comp.pointerSvc, 'hitTestCodeLine').mockReturnValue({ line: 1, column });
      comp.onCodeLinePointerDown(
        new MouseEvent('pointerdown', { button: 0 }) as unknown as PointerEvent,
        comp.primaryLines()[0]!,
        'primary',
      );
    };
    const selection = (): [EditorPosition, EditorPosition] => {
      const caret = comp.primaryFrame()!.carets[0]!;
      return [caret.anchor, caret.head];
    };
    return { backend, comp, settle, press, selection };
  }

  it('keeps the word of a double click selected when the first click is answered late', async () => {
    const { backend, settle, press, selection } = await mount('const target = 1;');
    press(9);
    press(9);
    await settle();
    expect(backend.calls).toEqual(['caret 9', 'select 7-13']);
    expect(selection()).toEqual([
      { line: 1, column: 7 },
      { line: 1, column: 13 },
    ]);
  });

  it('skips a waiting selection that a newer one replaces', async () => {
    const { backend, settle, press } = await mount('const target = 1;');
    press(9);
    press(9);
    press(9);
    await settle();
    expect(backend.calls).toEqual(['caret 9', 'select 1-18']);
  });
});
