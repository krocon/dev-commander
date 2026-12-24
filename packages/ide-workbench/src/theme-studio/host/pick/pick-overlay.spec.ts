import { ComponentRef } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { I18nService, THEME_TOKENS } from '@dev-commander/ui-kit';
import { PickItem } from '../../theme-studio.models';
import { STUDIO_FRAME } from '../studio-frame';
import { PICK_DOM, PickOverlayComponent, placeCallout } from './pick-overlay.component';
import { markerOf, ProbeDom } from './token-probe';

const LIST = '--dc-bg-surface';
const TEXT = '--dc-text';
const NAMES = THEME_TOKENS.map(({ name }) => name);
const MARKERS = [TEXT, LIST].map((t) => markerOf(NAMES.indexOf(t)));

describe('PickOverlay', () => {
  let ref: ComponentRef<PickOverlayComponent>;
  let el: HTMLElement;
  let app: HTMLElement;
  let frames: (() => void)[];
  let render: () => void;
  let hovered: Element | null;
  let picked: { items: readonly PickItem[]; selected: number }[];
  let stopped: number;
  let probes: number;
  let white: string;
  /** The text has a color of its own, not one of the theme. */
  let fixedText: boolean;

  beforeEach(async () => {
    document.body.innerHTML = '<div id="a">docs</div><div id="b">src</div>';
    app = document.querySelector('#a')!;
    hovered = app;
    frames = [];
    picked = [];
    stopped = 0;
    probes = 0;
    white = 'rgb(255, 255, 255)';
    fixedText = false;
    let marked = false;
    // both areas: list text on list background
    const dom: ProbeDom = {
      elementsFromPoint: () => (hovered ? [hovered] : []),
      parent: () => null,
      style: (_, prop) => {
        const i = prop === 'color' ? 0 : prop === 'background-color' ? 1 : -1;
        if (i < 0) {
          return prop === 'content' ? 'none' : '';
        }
        return marked && !(fixedText && i === 0) ? MARKERS[i] : [white, 'rgb(0, 0, 170)'][i];
      },
      rect: () => ({ left: 10, top: 20, right: 110, bottom: 40 }),
      hasTextAt: () => true,
      hasText: () => true,
      attr: () => null,
      signature: () => '',
      isSvg: () => false,
      iconOf: () => null,
      inScrollbar: () => false,
      withMarkers: (read) => {
        probes++;
        marked = true;
        const r = read();
        marked = false;
        return r;
      },
      withSubset: (_, read) => read(),
    };
    TestBed.configureTestingModule({
      providers: [
        { provide: PICK_DOM, useValue: () => dom },
        { provide: STUDIO_FRAME, useValue: (run: () => void) => frames.push(run) },
      ],
    });
    await TestBed.inject(I18nService).init();
    const fixture = TestBed.createComponent(PickOverlayComponent);
    ref = fixture.componentRef;
    el = fixture.nativeElement as HTMLElement;
    document.body.append(el);
    ref.setInput('mode', 'token');
    ref.setInput('alt', 'Option');
    ref.instance.picked.subscribe((p) => picked.push(p));
    ref.instance.stopped.subscribe(() => stopped++);
    render = () => fixture.detectChanges();
    render();
  });
  afterEach(() => ref.destroy());

  const fire = (type: string, x = 50, y = 200, target: Element = el, more = {}) => {
    const e = new MouseEvent(type, {
      bubbles: true,
      cancelable: true,
      clientX: x,
      clientY: y,
      ...more,
    });
    target.dispatchEvent(e);
    return e;
  };
  const frame = () => {
    frames.splice(0).forEach((f) => f());
    render();
  };
  const move = (x = 50, y = 200) => {
    fire('pointermove', x, y);
    frame();
  };
  const click = (x = 50, y = 200, target: Element = el) => {
    for (const t of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) {
      fire(t, x, y, target);
    }
    render();
  };
  const rows = () => [...el.querySelectorAll<HTMLElement>('.callout [data-index]')];
  const key = (k: string, more: KeyboardEventInit = {}, type = 'keydown') => {
    const e = new KeyboardEvent(type, { key: k, bubbles: true, cancelable: true, ...more });
    app.dispatchEvent(e);
    render();
    return e;
  };

  it('shows the colors under the pointer, one look per frame', () => {
    expect(rows().length).toBe(0);
    fire('pointermove', 40, 200);
    fire('pointermove', 41, 200);
    fire('pointermove', 42, 200);
    expect(frames.length).toBe(1);
    frame();
    expect(
      rows().map((r) =>
        [...r.querySelectorAll('.name, .detail, .value')].map((x) => x.textContent),
      ),
    ).toEqual([
      ['Text', 'Text, Text', '#ffffff'],
      ['Panel', 'Background, Areas', '#0000aa'],
    ]);
    move(43);
    expect(probes).toBe(1); // nothing new about this element
    expect(el.querySelector('.frame')).not.toBeNull();
  });

  it('a click keeps the spot, makes the rows buttons and tells the studio', () => {
    move();
    expect(rows()[0].tagName).not.toBe('BUTTON');
    click();
    expect(picked).toMatchObject([{ selected: 0, items: [{ token: TEXT }, { token: LIST }] }]);
    expect(rows().map((r) => r.tagName)).toEqual(['BUTTON', 'BUTTON']);
    // the callout stays where it is while the pointer goes on
    const place = el.querySelector<HTMLElement>('.callout')!.style.transform;
    move(300, 300);
    expect(el.querySelector<HTMLElement>('.callout')!.style.transform).toBe(place);
    click(60, 210, rows()[1]);
    expect(picked.at(-1)!.selected).toBe(1);
    expect(picked.length).toBe(2);
    expect(rows()[1].getAttribute('aria-pressed')).toBe('true');
  });

  it('over the callout nothing behind it is framed', () => {
    move();
    click();
    hovered = document.querySelector('#b');
    move(60, 300);
    expect(el.querySelectorAll('.frame').length).toBe(2);
    fire('pointermove', 60, 210, rows()[1]);
    frame();
    expect(el.querySelectorAll('.frame').length).toBe(1);
  });

  it('follows the color the studio edits', () => {
    move();
    click();
    ref.setInput('editing', LIST);
    render();
    expect(rows().map((r) => r.getAttribute('aria-pressed'))).toEqual(['false', 'true']);
  });

  it('a second click on another area keeps that one', () => {
    move();
    click();
    hovered = document.querySelector('#b');
    click(50, 400);
    expect(picked.length).toBe(2);
  });

  it('lets no click and no key through to the app', () => {
    const got: string[] = [];
    for (const t of ['pointerdown', 'mousedown', 'click', 'dblclick', 'contextmenu', 'keydown']) {
      document.addEventListener(t, () => got.push(t));
    }
    click();
    expect(fire('contextmenu').defaultPrevented).toBe(true);
    fire('dblclick');
    expect(key('F8').defaultPrevented).toBe(true);
    key('a');
    expect(fire('wheel').defaultPrevented).toBe(true);
    expect(got).toEqual([]);
  });

  it('Esc ends it, and so does the shortcut that started it', () => {
    key('Escape');
    expect(stopped).toBe(1);
    ref.setInput('shortcut', 'Shift+Cmd+E');
    render();
    key('E', { code: 'KeyE', metaKey: true, shiftKey: true });
    expect(stopped).toBe(2);
  });

  it('Alt lets the pointer through to see the state under it; clicks still pick', () => {
    key('Alt', { altKey: true });
    expect(el.classList.contains('through')).toBe(true);
    let clicked = 0;
    app.addEventListener('click', () => clicked++);
    click(50, 200, app);
    expect(clicked).toBe(0);
    expect(picked.length).toBe(1);
    key('Alt', {}, 'keyup');
    expect(el.classList.contains('through')).toBe(false);
  });

  it('hides callout and frame while the mouse is outside of the window', () => {
    move();
    click();
    document.documentElement.dispatchEvent(new MouseEvent('mouseleave'));
    render();
    expect(el.querySelector('.callout')).toBeNull();
    expect(el.querySelector('.frame')).toBeNull();
    move();
    expect(rows().length).toBe(2);
  });

  it('the hint is a status and gives way to the pointer', () => {
    const hint = () => el.querySelector<HTMLElement>('.hint')!;
    expect(hint().getAttribute('role')).toBe('status');
    expect(hint().textContent).toContain('Option');
    move(50, 400);
    expect(hint().classList.contains('low')).toBe(false);
    move(innerWidth / 2, 20);
    expect(hint().classList.contains('low')).toBe(true);
  });

  it('waits for the mouse to rest where looking is slow', () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    let now = 0;
    const clock = vi.spyOn(performance, 'now').mockImplementation(() => (now += 20));
    for (let i = 0; i < 3; i++) {
      move(40 + i);
    }
    clock.mockRestore();
    fire('pointermove', 80, 200);
    vi.advanceTimersByTime(30);
    fire('pointermove', 90, 200);
    vi.advanceTimersByTime(30);
    expect(frames.length).toBe(0);
    vi.advanceTimersByTime(20);
    expect(frames.length).toBe(1);
    vi.useRealTimers();
  });

  it('during the countdown the app works as always', () => {
    ref.setInput('seconds', 3);
    render();
    expect(el.querySelector('.hint')!.textContent).toContain('3');
    expect(el.classList.contains('through')).toBe(true);
    let clicked = 0;
    app.addEventListener('click', () => clicked++);
    click(50, 200, app);
    expect(clicked).toBe(1);
    expect(key('Escape').defaultPrevented).toBe(false);
    expect(picked.length + stopped).toBe(0);
    fire('pointermove', 50, 200, app);
    ref.setInput('seconds', 0);
    render();
    frame();
    // the pointer is where it was: the open menu under it is shown at once
    expect(rows().length).toBe(2);
  });

  it('holding the shortcut does not switch it off again', () => {
    ref.setInput('shortcut', 'Shift+Cmd+E');
    const e = { code: 'KeyE', metaKey: true, shiftKey: true };
    expect(key('E', { ...e, repeat: true }).defaultPrevented).toBe(true);
    expect(stopped).toBe(0);
  });

  it('a drag that began before ends in the app', () => {
    const got: string[] = [];
    const listen = (e: Event) => got.push(e.type);
    ['pointerup', 'mouseup', 'click'].forEach((t) => document.addEventListener(t, listen));
    fire('pointerup');
    fire('mouseup');
    expect(got).toEqual(['pointerup', 'mouseup']);
    click();
    expect(got.length).toBe(2);
    ['pointerup', 'mouseup', 'click'].forEach((t) => document.removeEventListener(t, listen));
  });

  it('the kept spot follows the draft also when the list drew its cells anew', () => {
    move();
    click();
    app.remove();
    hovered = document.createElement('div');
    white = 'rgb(1, 2, 3)';
    ref.setInput('shown', 1);
    render();
    frame();
    expect(rows()[0].textContent).toContain('#010203');
  });

  it('a spot without a color of the theme can be looked at, not chosen', () => {
    hovered = null;
    move();
    expect(rows().length).toBe(0);
    click();
    expect(picked).toEqual([]);
  });

  describe('eyedropper', () => {
    const aimed = () => rows().map((r) => r.classList.contains('aim'));
    beforeEach(() => {
      ref.setInput('mode', 'color');
      render();
    });

    it('shows which color a click takes: the topmost, also one outside of the theme', () => {
      fixedText = true;
      move();
      expect(aimed()).toEqual([true, false]);
      click();
      expect(picked.map((p) => [p.selected, p.items[p.selected].value])).toEqual([[0, '#ffffff']]);
    });

    it('wheel and arrow keys choose another row; a new area starts at the top', () => {
      move();
      expect(fire('wheel', 50, 200, el, {}).defaultPrevented).toBe(true);
      const wheel = (deltaY: number) => {
        el.dispatchEvent(new WheelEvent('wheel', { bubbles: true, cancelable: true, deltaY }));
        render();
      };
      wheel(120);
      expect(aimed()).toEqual([false, true]);
      wheel(120); // the end is the end
      expect(aimed()).toEqual([false, true]);
      move(51, 201); // still the same area
      expect(aimed()).toEqual([false, true]);
      key('ArrowUp');
      expect(aimed()).toEqual([true, false]);
      key('ArrowDown');
      click(51, 201);
      expect(picked.map((p) => p.selected)).toEqual([1]);
    });

    it('starts at the top again over another area', () => {
      move();
      key('ArrowDown');
      hovered = document.querySelector('#b');
      move(50, 400);
      expect(aimed()).toEqual([true, false]);
    });
  });

  it('the pointer marks no row before the click', () => {
    move();
    key('ArrowDown');
    expect(el.querySelector('.aim')).toBeNull();
  });

  it('moves into an open dialog, where alone the mouse arrives', () => {
    const dialog = document.createElement('dialog');
    dialog.setAttribute('open', '');
    document.body.append(dialog);
    ref.setInput('seconds', 2);
    render();
    ref.setInput('seconds', 0);
    render();
    expect(el.parentElement).toBe(dialog);
    dialog.remove();
    fire('pointermove', 50, 200, app);
    frame();
    expect(el.parentElement).toBe(document.body);
  });

  it('leaves nothing behind', () => {
    move();
    ref.destroy();
    let clicked = 0;
    app.addEventListener('click', () => clicked++);
    click(50, 200, app);
    expect(clicked).toBe(1);
    expect(document.querySelector('style.dc-probe')).toBeNull();
  });
});

describe('placeCallout', () => {
  it('stands below right of the pointer and turns at the edges', () => {
    const view = { width: 1000, height: 600 };
    const size = { width: 300, height: 100 };
    expect(placeCallout(100, 100, size, view)).toEqual({ x: 114, y: 118 });
    expect(placeCallout(900, 100, size, view)).toEqual({ x: 586, y: 118 });
    expect(placeCallout(100, 550, size, view)).toEqual({ x: 114, y: 432 });
    // never outside, also in a tiny window
    expect(placeCallout(10, 10, size, { width: 200, height: 90 })).toEqual({ x: 4, y: 4 });
  });
});
