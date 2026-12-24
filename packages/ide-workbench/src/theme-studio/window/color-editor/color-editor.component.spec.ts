import { TestBed } from '@angular/core/testing';
import { FakeStudioRelay } from '../../fake-studio-relay.fixture';
import { STUDIO_LIGHT } from '../../studio-theme.fixture';
import { THEME_STUDIO_API } from '../../theme-studio.api';
import { StudioStore } from '../studio.store';
import { ColorEditorComponent } from './color-editor.component';

const ACCENT = '--dc-accent';
const GUTTER = '--ed-gutter-bg'; // follows the editor
const EDITOR = '--ed-bg';

describe('ColorEditor', () => {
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
      theme: {
        id: 'light',
        name: 'Light',
        dark: false,
        builtIn: true,
        tokens: { ...STUDIO_LIGHT.tokens, [ACCENT]: '#2f6fde' },
      },
      draft: null,
      takenNames: [],
      language: 'en',
      platform: 'linux',
      pickShortcut: null,
    });
    const fixture = TestBed.createComponent(ColorEditorComponent);
    el = fixture.nativeElement as HTMLElement;
    document.body.append(el);
    render = () => fixture.detectChanges();
    render();
  });

  const edit = (token: string) => {
    store.edit(token);
    render();
  };
  const value = (token = ACCENT) => store.draft().tokens[token];
  const slider = (label: string) => el.querySelector<HTMLElement>(`[aria-label="${label}"]`)!;
  const button = (label: string) =>
    [...el.querySelectorAll<HTMLButtonElement>('button')].find(
      (b) => b.textContent?.trim() === label,
    )!;
  const hex = () => el.querySelector<HTMLInputElement>('input.hex')!;
  const type = (field: HTMLInputElement, text: string) => {
    field.value = text;
    field.dispatchEvent(new Event('input'));
    field.dispatchEvent(new Event('change'));
    render();
  };
  const key = (target: HTMLElement, k: string, more: KeyboardEventInit = {}) => {
    target.dispatchEvent(
      new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...more }),
    );
    render();
  };
  const pointer = (target: HTMLElement, type: string, x: number, y = 0) => {
    target.getBoundingClientRect = () => new DOMRect(0, 0, 200, 100);
    target.dispatchEvent(
      new PointerEvent(type, { bubbles: true, cancelable: true, clientX: x, clientY: y }),
    );
    render();
  };
  const undoSteps = () => {
    let n = 0;
    while (store.canUndo()) {
      store.undo();
      n++;
    }
    return n;
  };

  describe('other items with this color', () => {
    const find = () => el.querySelector<HTMLButtonElement>('dc-same-color .find')!;
    const boxes = () => [...el.querySelectorAll<HTMLInputElement>('dc-same-color li input')];
    const all = () => el.querySelector<HTMLInputElement>('dc-same-color .all input')!;

    it('are found, chosen and changed together', () => {
      store.setColor('--dc-bg-control', '#2f6fde', 'commit');
      edit(ACCENT);
      expect(find().textContent).toMatch(/Find other items with this color \(\d+\)/);
      expect(find().getAttribute('aria-expanded')).toBe('false');
      find().click();
      render();
      expect(find().getAttribute('aria-expanded')).toBe('true');
      expect(boxes().length).toBeGreaterThan(0);
      expect(boxes().every((b) => b.checked)).toBe(true);
      expect(el.querySelector('dc-same-color')!.textContent).toContain('Button');
      type(hex(), '#101112');
      expect(value('--dc-bg-control')).toBe('#101112');
      expect(value()).toBe('#101112');
    });

    it('all or single ones; what follows a chosen color cannot be left out', () => {
      edit('--dc-bg-surface');
      find().click();
      render();
      const along = boxes().filter((b) => b.disabled);
      expect(along.length).toBeGreaterThan(0); // panels follow the surface
      const free = boxes().find((b) => !b.disabled)!;
      free.click();
      render();
      expect(all().indeterminate).toBe(true);
      all().click();
      render();
      expect(boxes().every((b) => b.checked)).toBe(true);
      all().click();
      render();
      expect(boxes().filter((b) => b.checked && !b.disabled)).toEqual([]);
    });

    it('the row stays when there is none - nothing may move during a drag', () => {
      edit('--ed-ruler'); // no other color follows it
      type(hex(), '#010203');
      expect(find().disabled).toBe(true);
      expect(find().textContent).toContain('(0)');
    });
  });

  it('invites to choose a color first', () => {
    expect(el.textContent).toContain('Point at a color');
    expect(el.querySelector('[role=slider]')).toBeNull();
  });

  it('drags through the area: every move is live, the drag is one step', () => {
    edit(ACCENT);
    relay.sent.toMain.length = 0;
    const area = slider('Saturation and brightness');
    pointer(area, 'pointerdown', 100, 50);
    pointer(area, 'pointermove', 150, 20);
    pointer(area, 'pointermove', 200, 0);
    pointer(area, 'pointerup', 200, 0);
    const sent = relay.sent.toMain.filter((m) => m.type === 'patch');
    expect(sent.length).toBe(4);
    expect(value()).toBe('#005dff'); // the hue of the accent, full saturation and brightness
    expect(area.getAttribute('aria-valuetext')).toBe('Saturation 100%, brightness 100%');
    expect(undoSteps()).toBe(1);
  });

  it('keeps the hue on the way through grey and black', () => {
    edit(ACCENT);
    const hue = slider('Hue').getAttribute('aria-valuenow');
    const area = slider('Saturation and brightness');
    for (const [x, y] of [
      [0, 50],
      [0, 100],
      [200, 0],
    ]) {
      pointer(area, 'pointerdown', x, y);
      pointer(area, 'pointerup', x, y);
    }
    expect(slider('Hue').getAttribute('aria-valuenow')).toBe(hue);
    expect(value()).toBe('#005dff');
  });

  it('works with the keyboard alone', () => {
    edit(ACCENT);
    key(slider('Hue'), 'Home');
    expect(slider('Hue').getAttribute('aria-valuenow')).toBe('0');
    key(slider('Hue'), 'ArrowRight', { shiftKey: true });
    key(slider('Hue'), 'ArrowRight');
    expect(slider('Hue').getAttribute('aria-valuenow')).toBe('11');
    key(slider('Opacity'), 'ArrowLeft', { shiftKey: true });
    expect(value()).toMatch(/^rgb\(\d+ \d+ \d+ \/ 0\.9\)$/);
    const area = slider('Saturation and brightness');
    key(area, 'End');
    key(area, 'ArrowDown');
    expect(area.getAttribute('aria-valuetext')).toBe('Saturation 100%, brightness 86%');
  });

  it('holding a key is one step; it ends with the key, or when the focus goes', () => {
    edit(ACCENT);
    const hue = slider('Hue');
    const hold = () => {
      key(hue, 'ArrowRight');
      for (let i = 0; i < 20; i++) {
        key(hue, 'ArrowRight', { repeat: true });
      }
    };
    hold();
    hue.dispatchEvent(new KeyboardEvent('keyup', { key: 'ArrowRight' }));
    hold();
    hue.dispatchEvent(new FocusEvent('blur'));
    const held = value();
    type(hex(), '#111111');
    store.undo();
    expect(value()).toBe(held);
    expect(undoSteps()).toBe(2);
  });

  it('takes every notation, and says what is wrong with a value', () => {
    edit(ACCENT);
    type(hex(), 'hsl(240 100% 50%)');
    expect(value()).toBe('#0000ff');
    expect(hex().value).toBe('#0000ff');
    type(hex(), 'bluish');
    expect(value()).toBe('#0000ff');
    expect(hex().getAttribute('aria-invalid')).toBe('true');
    expect(el.querySelector('[role=alert]')?.textContent).toContain('Not a color');
    // another color starts without the old error and the old text
    edit(EDITOR);
    expect(hex().getAttribute('aria-invalid')).toBeNull();
    expect(el.querySelector('[role=alert]')).toBeNull();
    expect(hex().value).toBe('#ffffff');
  });

  it('takes a typed value that was not entered yet when saving', () => {
    edit(ACCENT);
    hex().value = '#010203';
    hex().dispatchEvent(new Event('input'));
    store.save(false);
    expect(value()).toBe('#010203');
  });

  it('has red, green, blue and hue, saturation, lightness, too', () => {
    edit(ACCENT);
    button('RGB').click();
    render();
    expect(['Red', 'Green', 'Blue'].map((l) => slider(l).getAttribute('aria-valuenow'))).toEqual([
      '47',
      '111',
      '222',
    ]);
    key(slider('Red'), 'End');
    expect(value()).toBe('#ff6fde');
    const field = el.querySelector<HTMLInputElement>('input[data-channel="1"]')!;
    type(field, '0');
    expect(value()).toBe('#ff00de');
    type(field, 'x');
    expect(value()).toBe('#ff00de');
    expect(el.querySelector('[role=alert]')?.textContent).toContain('Not a color');
    field.value = '16'; // saved before it was entered
    field.dispatchEvent(new Event('input'));
    store.save(false);
    expect(value()).toBe('#ff10de');
    render();
    button('HSL').click();
    render();
    key(slider('Lightness'), 'Home');
    expect(value()).toBe('#000000');
    key(slider('Lightness'), 'End');
    expect(value()).toBe('#ffffff');
  });

  it('shows before and now; "before" brings the first color back', () => {
    edit(ACCENT);
    const old = el.querySelector<HTMLButtonElement>('[data-id=old]')!;
    expect(old.disabled).toBe(true);
    type(hex(), '#111111');
    expect(old.disabled).toBe(false);
    old.click();
    expect(value()).toBe('#2f6fde');
  });

  it('offers the colors of the theme, the most used first', () => {
    edit(ACCENT);
    const used = [...el.querySelectorAll<HTMLButtonElement>('dc-used-colors button')];
    expect(used.length).toBeGreaterThan(10);
    expect(used[0].getAttribute('aria-label')).toMatch(/^#[0-9a-f]{6}, used by .+ \+ \d+$/);
    expect(el.querySelectorAll('dc-used-colors [tabindex="0"]').length).toBe(1);
    used[0].focus();
    key(used[0], 'ArrowRight');
    expect(document.activeElement).toBe(used[1]);
    used[0].click();
    render();
    expect(value()).toBe(used[0].dataset['color']);
    // the order stays while one color is edited: a second click hits the same
    const names = () =>
      [...el.querySelectorAll('dc-used-colors [data-color]')].map((b) =>
        b.getAttribute('data-color'),
      );
    const order = names();
    type(hex(), '#123456');
    expect(names()).toEqual(order);
    edit(EDITOR);
    expect(names()).toContain('#123456');
    expect(undoSteps()).toBe(2);
  });

  it('shows two rows of the used colors, all of them on demand', () => {
    edit(ACCENT);
    const count = () => el.querySelectorAll('dc-used-colors [data-color]').length;
    expect(count()).toBe(25);
    const more = el.querySelector<HTMLButtonElement>('dc-used-colors .more')!;
    expect(more.textContent).toMatch(/^\s*\+\d+\s*$/);
    more.click();
    render();
    expect(count()).toBeGreaterThan(25);
  });

  it('never writes text that was typed for another color', () => {
    edit(ACCENT);
    const field = hex();
    const typing = (text: string) => {
      field.value = text;
      field.dispatchEvent(new Event('input'));
    };
    typing('#2f6fd');
    typing('#2f6fde'); // back to what it was: nothing to enter
    edit(GUTTER);
    store.save(true);
    expect(value(GUTTER)).toBe('var(--ed-bg)');
    relay.toStudio({ type: 'saveFailed', requestId: 1, message: 'x' });
    edit(ACCENT);
    typing('#010203'); // still open when the next color is chosen: it belongs to this one
    edit(EDITOR);
    store.save(true);
    expect(value()).toBe('#010203');
    expect(value(EDITOR)).toBe(STUDIO_LIGHT.tokens[EDITOR]);
  });

  it('a wrong text goes with its color, also if the next one has the same value', () => {
    edit(GUTTER);
    type(hex(), 'bluish');
    edit(EDITOR);
    expect(hex().value).toBe('#ffffff');
  });

  it('slides hue and lightness exactly, also for greys', () => {
    edit(ACCENT);
    type(hex(), '#ffffff');
    button('HSL').click();
    render();
    key(slider('Hue'), 'Home');
    const hue = el.querySelectorAll<HTMLElement>('[aria-label="Hue"][role=slider]')[1];
    for (let i = 0; i < 20; i++) {
      key(hue, 'ArrowRight');
    }
    expect(hue.getAttribute('aria-valuenow')).toBe('20');
    type(el.querySelector<HTMLInputElement>('input[data-channel="0"]')!, '120');
    expect(hue.getAttribute('aria-valuenow')).toBe('120');
  });

  it('a transparent color becomes visible as soon as it is moved', () => {
    edit(ACCENT);
    type(hex(), 'rgb(10 20 30 / 0)');
    pointer(slider('Hue'), 'pointerdown', 20);
    pointer(slider('Hue'), 'pointerup', 20);
    expect(value()).toMatch(/^#/);
    key(slider('Opacity'), 'Home');
    expect(value()).toMatch(/\/ 0\)$/);
  });

  it('shows what a color follows; goes there, or unlinks it', () => {
    edit(GUTTER);
    expect(value(GUTTER)).toBe('var(--ed-bg)');
    expect(el.textContent).toContain('follows "Background (Editor)"');
    button('Unlink').click();
    render();
    expect(value(GUTTER)).toBe('#ffffff');
    // the row stays: without it a drag would move the area away from the pointer
    expect(el.textContent).toContain('followed "Background (Editor)"');
    button('Link again').click();
    render();
    expect(value(GUTTER)).toBe('var(--ed-bg)');
    expect(undoSteps()).toBe(2);
    button('Edit source').click();
    render();
    expect(store.editing()).toBe(EDITOR);
  });

  it('a slider unlinks by itself and says so; undo brings the link back', () => {
    edit(GUTTER);
    const area = slider('Saturation and brightness');
    pointer(area, 'pointerdown', 50, 50);
    pointer(area, 'pointermove', 60, 50);
    pointer(area, 'pointerup', 60, 50);
    expect(value(GUTTER)).toMatch(/^#/);
    expect(store.message()).toEqual({
      kind: 'info',
      text: 'The color no longer follows another one.',
    });
    while (store.canUndo()) {
      store.undo();
    }
    expect(value(GUTTER)).toBe('var(--ed-bg)');
  });

  it('says how many colors follow this one', () => {
    edit('--dc-bg-surface');
    expect(el.textContent).toMatch(/\d+ colors follow this one/);
  });

  it('shows the contrast as text, the worst first, rounded down', () => {
    edit('--ed-text');
    const rows = () => [...el.querySelectorAll('dc-contrast-rows li')].map((r) => r.textContent!);
    expect(rows()[0]).toMatch(/\d+\.\d : 1.*passes \(min\. 4\.5\)/);
    edit('--dc-text-muted');
    type(hex(), '#777777'); // 4.48 : 1 on white
    expect(rows().length).toBe(2);
    expect(rows()[1]).toMatch(/4\.4 : 1.*too low \(min\. 4\.5\)/);
    expect(store.canSave()).toBe(true);
    edit('--dc-scrollbar-thumb');
    expect(el.querySelector('dc-contrast-rows li')).toBeNull();
  });

  it('resets the one color', () => {
    edit(ACCENT);
    expect(button('Reset').disabled).toBe(true);
    type(hex(), '#111111');
    button('Reset').click();
    expect(value()).toBe('#2f6fde');
  });

  describe('eyedropper', () => {
    afterEach(() => Reflect.deleteProperty(window, 'EyeDropper'));

    it('from the window; pressed while it is on', () => {
      edit(ACCENT);
      const b = button('From main window');
      expect(b.getAttribute('aria-pressed')).toBe('false');
      b.click();
      expect(relay.sent.toMain.at(-1)).toEqual({ type: 'pick', mode: 'color', delayMs: 0 });
      relay.toStudio({ type: 'pickState', mode: 'color', countdownMs: 0 });
      render();
      expect(b.getAttribute('aria-pressed')).toBe('true');
    });

    it('from the screen only where the system has one', async () => {
      edit(ACCENT);
      expect(button('From screen')).toBeUndefined();
      store.platform.set('macos');
      render();
      relay.screenColor = '#0080ff';
      button('From screen').click();
      render();
      expect(button('From screen').disabled).toBe(true);
      await new Promise((ok) => setTimeout(ok));
      render();
      expect(value()).toBe('#0080ff');
      expect(hex().value).toBe('#0080ff');
    });

    it('uses the one of the web view on Windows; Esc there is no error', async () => {
      let answer: () => Promise<{ sRGBHex: string }> = () =>
        Promise.resolve({ sRGBHex: '#0A0b0c' });
      (window as unknown as Record<string, unknown>)['EyeDropper'] = class {
        open = () => answer();
      };
      store.platform.set('windows');
      edit(ACCENT);
      await store.pickFromScreen();
      expect(value()).toBe('#0a0b0c');
      answer = () => Promise.reject(new DOMException('cancelled', 'AbortError'));
      await store.pickFromScreen();
      expect(value()).toBe('#0a0b0c');
      expect(store.message()?.kind).not.toBe('error');
    });
  });
});
