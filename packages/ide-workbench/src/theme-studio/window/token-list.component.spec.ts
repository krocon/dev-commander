import { TestBed } from '@angular/core/testing';
import { THEME_TOKENS } from '@dev-commander/ui-kit';
import { FakeStudioRelay } from '../fake-studio-relay.fixture';
import { STUDIO_LIGHT } from '../studio-theme.fixture';
import { THEME_STUDIO_API } from '../theme-studio.api';
import { StudioStore } from './studio.store';
import { TokenListComponent } from './token-list.component';

describe('TokenList', () => {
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
    relay.toStudio({
      type: 'init',
      theme: STUDIO_LIGHT,
      draft: null,
      takenNames: [],
      language: 'en',
      platform: 'linux',
      pickShortcut: null,
    });
    const fixture = TestBed.createComponent(TokenListComponent);
    el = fixture.nativeElement as HTMLElement;
    document.body.append(el);
    render = () => fixture.detectChanges();
    render();
  });

  const search = () => el.querySelector<HTMLInputElement>('input')!;
  const rows = () => [...el.querySelectorAll<HTMLButtonElement>('.token')];
  const names = () => rows().map((r) => r.dataset['key']);
  const type = (text: string) => {
    search().value = text;
    search().dispatchEvent(new Event('input'));
    render();
  };
  const key = (k: string, target: Element = document.activeElement!) => {
    target.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true }));
    render();
  };

  it('shows every color and opens the chosen one in the editor', () => {
    expect(rows().length).toBe(THEME_TOKENS.length);
    const row = rows().find((r) => r.dataset['key'] === '--dc-bg-selected')!;
    row.click();
    render();
    expect(store.editing()).toBe('--dc-bg-selected');
    expect(row.getAttribute('aria-current')).toBe('true');
    expect(relay.sent.toMain.at(-1)).toEqual({ type: 'editing', token: '--dc-bg-selected' });
  });

  it('the contrast count brings the list into view every time', () => {
    let scrolled = 0;
    el.scrollIntoView = () => scrolled++;
    store.showProblems();
    render();
    store.showProblems();
    render();
    expect(store.filter()).toBe('contrast');
    expect(scrolled).toBe(2);
  });

  it('searches, filters and says when nothing matches', () => {
    type('terminal cursor');
    expect(names()).toEqual(['--term-cursor']);
    type('nothing like this');
    expect(el.textContent).toContain('No color matches.');
    type('');
    store.setColor('--dc-bg-canvas', '#123456', 'commit');
    render();
    const changed = el.querySelector<HTMLButtonElement>('[data-filter=changed]')!;
    expect(changed.textContent?.trim()).toBe('Changed 1');
    changed.click();
    render();
    expect(names()).toEqual(['--dc-bg-canvas']);
    expect(rows()[0].textContent).toContain('#123456');
    expect(rows()[0].textContent).toContain('changed');
  });

  it('is one tab stop; the arrow keys walk through it, also from the search field', () => {
    const stops = () => el.querySelectorAll('.rows [tabindex="0"]').length;
    expect(stops()).toBe(1);
    key('ArrowDown', search());
    expect((document.activeElement as HTMLElement).dataset['key']).toBe('--dc-bg-canvas');
    key('ArrowDown');
    expect((document.activeElement as HTMLElement).dataset['key']).toBe('--dc-bg-surface');
    key('End');
    expect(document.activeElement).toBe(rows().at(-1));
    key('Home');
    expect((document.activeElement as HTMLElement).classList.contains('group')).toBe(true);
    expect(stops()).toBe(1);
  });

  it('folds a group; a search looks into it all the same', () => {
    const count = rows().length;
    const general = el.querySelector<HTMLButtonElement>('.group')!;
    general.click();
    render();
    expect(general.getAttribute('aria-expanded')).toBe('false');
    expect(rows().length).toBeLessThan(count);
    type('window background');
    expect(names()).toContain('--dc-bg-canvas');
  });

  it('gets the focus into the search field on request', () => {
    store.searchRequest.set(1);
    render();
    TestBed.tick();
    expect(document.activeElement).toBe(search());
  });
});
