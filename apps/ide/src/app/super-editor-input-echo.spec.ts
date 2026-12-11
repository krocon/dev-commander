import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  EDITOR_BACKEND_API,
  InMemoryEditorBackend,
  SuperEditorComponent,
} from '@dev-commander/super-editor';

/**
 * Some browsers follow a keydown the editor has already handled (or a `compositionend`) with an
 * `input` event for the same keystroke. The editor has to drop that echo however long the main
 * thread stalls in between, and must never drop input the user really made.
 */
describe('Super-Editor: browser input echoes after a handled keydown', () => {
  let fixture: ComponentFixture<SuperEditorComponent>;
  let comp: SuperEditorComponent;
  let ime: HTMLTextAreaElement;

  async function mount(vim = false): Promise<void> {
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: new InMemoryEditorBackend() }],
    });
    fixture = TestBed.createComponent(SuperEditorComponent);
    document.body.appendChild(fixture.nativeElement);
    fixture.componentRef.setInput('initialBuffers', [
      { title: 'notes.txt', path: 'src/notes.txt', language: 'plainText', text: 'abc' },
    ]);
    fixture.componentRef.setInput('vimEnabled', vim);
    fixture.detectChanges();
    comp = fixture.componentInstance;
    await comp.ready;
    fixture.detectChanges();
    ime = fixture.nativeElement.querySelector('textarea.se-ime-capture') as HTMLTextAreaElement;
    await comp.goToPosition(1, 1);
  }

  afterEach(() => fixture.nativeElement.remove());

  /** Blocks the main thread for longer than any plausible "same keystroke" time window. */
  function stall(): void {
    const end = performance.now() + 120;
    while (performance.now() < end) {
      // busy-wait
    }
  }

  function keydown(key: string, init: KeyboardEventInit = {}): void {
    ime.dispatchEvent(
      new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }),
    );
  }

  function keyup(key: string): void {
    ime.dispatchEvent(new KeyboardEvent('keyup', { key, bubbles: true }));
  }

  function input(inputType: string, data: string | null): void {
    ime.dispatchEvent(new InputEvent('input', { bubbles: true, inputType, data }));
  }

  function compose(data: string): void {
    ime.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
    ime.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data }));
  }

  async function text(): Promise<string> {
    await comp.imeInputSvc.flushCoalescedInputNow();
    return comp.getActiveBufferText();
  }

  it('inserts one newline when the echo of Enter arrives after a stall', async () => {
    await mount();
    keydown('Enter');
    stall();
    input('insertLineBreak', null);
    expect(await text()).toBe('\nabc');
  });

  it('keeps every genuine Enter, with or without a keydown the editor can handle', async () => {
    await mount();
    // Key repeat: several keydowns, each with an echo, before a single keyup.
    keydown('Enter');
    input('insertLineBreak', null);
    keydown('Enter', { repeat: true });
    input('insertLineBreak', null);
    keyup('Enter');
    expect(await text()).toBe('\n\nabc');

    // No echo for this keydown, then line breaks that never get a keydown (dictation) ...
    keydown('Enter');
    keyup('Enter');
    input('insertLineBreak', null);
    input('insertLineBreak', null);
    expect(await text()).toBe('\n\n\n\n\nabc');

    // ... or only one that belongs to the input method (keyCode 229).
    keydown('Enter');
    keydown('Enter', { keyCode: 229 });
    input('insertLineBreak', null);
    expect(await text()).toBe('\n\n\n\n\n\n\nabc');
  });

  it('indents once when the echo of Tab arrives after a stall, and keeps a later tab', async () => {
    await mount();
    keydown('Tab');
    stall();
    input('insertText', '\t');
    expect(await text()).toBe('  abc');

    keyup('Tab');
    input('insertText', '\t');
    expect(await text()).toBe('  \tabc');
  });

  it('drops the echo of a Vim key after a stall, and keeps text entered without a key', async () => {
    await mount(true);
    keydown('l');
    stall();
    input('insertText', 'l');
    expect(await text()).toBe('abc');

    keyup('l');
    input('insertText', 'x');
    expect((await text()).length).toBe(4);
  });

  it('commits a composition once when its echo arrives after a stall, and keeps a repeat', async () => {
    await mount();
    compose('é');
    keydown('e', { keyCode: 229 });
    stall();
    input('insertText', 'é');
    expect(await text()).toBe('éabc');

    // No echo this time: the same character typed afterwards is the user's.
    compose('é');
    keyup('e');
    input('insertText', 'é');
    expect(await text()).toBe('éééabc');

    compose('é');
    keydown('é');
    input('insertText', 'é');
    expect(await text()).toBe('éééééabc');
  });
});
