import { TestBed } from '@angular/core/testing';
import { FakeStudioRelay } from '../fake-studio-relay.fixture';
import { STUDIO_LIGHT } from '../studio-theme.fixture';
import { THEME_STUDIO_API } from '../theme-studio.api';
import { StudioAppComponent } from './studio-app.component';
import { StudioStore } from './studio.store';

const LIST = '--dc-bg-toolwindow';

describe('pointer in the studio', () => {
  let relay: FakeStudioRelay;
  let store: StudioStore;
  let el: HTMLElement;
  let render: () => void;

  beforeEach(async () => {
    relay = new FakeStudioRelay();
    TestBed.configureTestingModule({
      providers: [{ provide: THEME_STUDIO_API, useValue: relay.studio }],
    });
    store = TestBed.inject(StudioStore);
    const fixture = TestBed.createComponent(StudioAppComponent);
    el = fixture.nativeElement as HTMLElement;
    document.body.append(el);
    render = () => fixture.detectChanges();
    render();
    await new Promise((r) => setTimeout(r));
    relay.toStudio({
      type: 'init',
      theme: STUDIO_LIGHT,
      draft: null,
      takenNames: [],
      language: 'en',
      platform: 'macos',
      pickShortcut: 'Shift+Cmd+E',
    });
    render();
  });

  const button = (id: string) => el.querySelector<HTMLButtonElement>(`[data-id="${id}"]`)!;
  const status = () => el.querySelector('dc-studio-footer [role=status]')!.textContent;
  const state = (mode: 'off' | 'token', countdownMs = 0) => {
    relay.toStudio({ type: 'pickState', mode, countdownMs });
    render();
  };

  it('has the pointer as a switch with its shortcut, and one that waits', () => {
    button('pointer').dispatchEvent(new MouseEvent('mouseenter'));
    expect(document.querySelector('[role=tooltip]')?.textContent).toContain('(Shift+Cmd+E)');
    button('pointer').click();
    button('pointer-delayed').click();
    expect(relay.sent.toMain.filter((m) => m.type === 'pick')).toEqual([
      { type: 'pick', mode: 'token', delayMs: 0 },
      { type: 'pick', mode: 'token', delayMs: 3000 },
    ]);
    state('token', 3000);
    expect(status()).toBe('Pointer in 3...');
    state('token');
    expect(button('pointer').getAttribute('aria-pressed')).toBe('true');
    expect(status()).toContain('Esc stops');
    button('pointer').click();
    expect(relay.sent.toMain.at(-1)).toMatchObject({ type: 'pick', mode: 'off' });
    state('off');
    expect(status()).toBe('No changes');
  });

  it('gives the main window the focus when the mouse leaves with the pointer on', () => {
    const leave = () => document.documentElement.dispatchEvent(new MouseEvent('mouseleave'));
    leave();
    state('token', 2000);
    leave();
    expect(relay.focusMainCalls).toBe(0);
    state('token');
    leave();
    expect(relay.focusMainCalls).toBe(1);
  });

  it('leaves the focus with a field that is typed in, and with a drag', () => {
    const leave = (buttons = 0) =>
      document.documentElement.dispatchEvent(new MouseEvent('mouseleave', { buttons }));
    state('token');
    leave(1);
    el.querySelector<HTMLInputElement>('dc-studio-header input')!.focus();
    leave();
    expect(relay.focusMainCalls).toBe(0);
    (document.activeElement as HTMLElement).blur();
    leave();
    expect(relay.focusMainCalls).toBe(1);
  });

  it('says what became of a save also while the pointer is on', () => {
    state('token');
    store.save(false);
    relay.toStudio({ type: 'saveFailed', requestId: 1, message: 'full' });
    render();
    expect(status()).toBe('Not saved: full');
    store.startPick('token');
    render();
    expect(status()).toContain('Esc stops');
  });

  it('shows the colors of the spot; their values follow the draft', () => {
    expect(el.querySelector('dc-picked-list')).toBeNull();
    relay.toStudio({
      type: 'picked',
      purpose: 'token',
      items: [
        { role: 'text', token: null, value: '#123456', mixed: false },
        { role: 'background', token: LIST, value: '#ffffff', mixed: false },
      ],
      selected: 1,
    });
    render();
    const rows = () => [...el.querySelectorAll<HTMLButtonElement>('dc-picked-list button')];
    expect(rows().map((r) => r.disabled)).toEqual([true, false]);
    expect(rows()[0].textContent).toContain('Not a color of the theme');
    expect(rows()[1].textContent).toContain('Background, Areas');
    expect(rows()[1].getAttribute('aria-current')).toBe('true');
    store.setColor(LIST, '#ff0000', 'commit');
    render();
    expect(rows()[1].textContent).toContain('#ff0000');
    store.edit('--dc-bg-canvas');
    render();
    expect(rows()[1].getAttribute('aria-current')).toBeNull();
    rows()[1].click();
    expect(store.editing()).toBe(LIST);
  });

  it('counts the contrast problems; a click lists the colors concerned', () => {
    expect(button('contrast')).toBeNull();
    store.setColor('--dc-danger', '#eeeeee', 'commit');
    render();
    expect(button('contrast').textContent?.trim()).toBe('1');
    expect(button('contrast').getAttribute('aria-label')).toBe('1 contrast problem');
    button('contrast').click();
    render();
    expect(store.filter()).toBe('contrast');
    expect(
      [...el.querySelectorAll('.token')].map((r) => (r as HTMLElement).dataset['key']),
    ).toEqual(expect.arrayContaining(['--dc-danger', '--dc-bg-surface']));
  });

  it('undoes and redoes', () => {
    expect(button('undo').disabled).toBe(true);
    store.setColor(LIST, '#ff0000', 'commit');
    render();
    button('undo').click();
    render();
    expect(store.dirty()).toBe(false);
    expect(button('redo').disabled).toBe(false);
  });
});
