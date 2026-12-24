import { TestBed } from '@angular/core/testing';
import { FakeStudioRelay } from '../fake-studio-relay.fixture';
import { STUDIO_LIGHT } from '../studio-theme.fixture';
import { THEME_STUDIO_API } from '../theme-studio.api';
import { StudioFooterComponent } from './studio-footer.component';
import { StudioStore } from './studio.store';

const settle = () => new Promise((r) => setTimeout(r));

describe('StudioFooter', () => {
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
    await store.connect();
    const fixture = TestBed.createComponent(StudioFooterComponent);
    el = fixture.nativeElement as HTMLElement;
    document.body.append(el);
    render = () => fixture.detectChanges();
  });

  const init = (builtIn: boolean) => {
    relay.toStudio({
      type: 'init',
      theme: {
        id: builtIn ? 'light' : 'user-x',
        name: 'N',
        dark: false,
        builtIn,
        tokens: STUDIO_LIGHT.tokens,
      },
      draft: null,
      takenNames: ['N'],
      language: 'en',
      platform: 'linux',
      pickShortcut: null,
    });
    render();
  };
  const buttons = () => [...el.querySelectorAll<HTMLButtonElement>('.buttons button')];
  const labels = () => buttons().map((b) => b.textContent?.trim());
  const click = (label: string) => {
    buttons()
      .find((b) => b.textContent?.trim() === label)!
      .click();
    render();
  };

  it('a built-in scheme can only be saved as a copy', () => {
    init(true);
    expect(labels()).toEqual(['Close', 'Save as copy']);
    expect(buttons().at(-1)!.classList.contains('primary')).toBe(true);
    expect(buttons().at(-1)!.disabled).toBe(false);
    store.setColor('--dc-bg-canvas', '#123456', 'commit');
    render();
    expect(labels()).toEqual(['Cancel', 'Save as copy']);
    expect(el.querySelector('[role=status]')!.textContent).toBe('1 change');
  });

  it('an own theme: "Save" only with changes, a copy always', () => {
    init(false);
    expect(labels()).toEqual(['Close', 'As copy', 'Save']);
    expect(buttons().map((b) => b.disabled)).toEqual([false, false, true]);
    store.setColor('--dc-bg-canvas', '#123456', 'commit');
    render();
    expect(buttons().map((b) => b.disabled)).toEqual([false, false, false]);
    store.setName(' ');
    render();
    expect(buttons().map((b) => b.disabled)).toEqual([false, true, true]);
  });

  it('asks before changes are lost; saving is preselected, never "Discard"', async () => {
    init(true);
    store.setColor('--dc-bg-canvas', '#123456', 'commit');
    render();
    click('Cancel');
    expect(labels()).toEqual(['Discard', 'Keep editing', 'Save as copy']);
    await new Promise((r) => setTimeout(r));
    expect(document.activeElement).toBe(buttons().at(-1));
    click('Keep editing');
    expect(labels()).toEqual(['Cancel', 'Save as copy']);
    await settle();
    expect(document.activeElement).toBe(buttons().at(-1));
    click('Cancel');
    click('Discard');
    await settle();
    expect(relay.studioOpen).toBe(false);
  });

  it('"Discard" waits for a save that is on its way', () => {
    init(true);
    store.setColor('--dc-bg-canvas', '#123456', 'commit');
    store.requestClose();
    store.saveAndClose();
    render();
    expect(buttons().map((b) => b.disabled)).toEqual([true, false, true]);
  });

  it('shows why it was not saved', () => {
    init(true);
    click('Save as copy');
    relay.toStudio({ type: 'saveFailed', requestId: 1, message: '<b>full</b>' });
    render();
    const status = el.querySelector('[role=status]')!;
    expect(status.textContent).toBe('Not saved: <b>full</b>');
    expect(status.classList.contains('error')).toBe(true);
  });
});
