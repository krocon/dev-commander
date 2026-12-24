import { TestBed } from '@angular/core/testing';
import { I18nService, parseColor } from '@dev-commander/ui-kit';
import { FakeStudioRelay } from '../fake-studio-relay.fixture';
import { STUDIO_LIGHT } from '../studio-theme.fixture';
import { THEME_STUDIO_API } from '../theme-studio.api';
import { HostMsg, PickItem, StudioMsg, StudioTheme } from '../theme-studio.models';
import { StudioStore } from './studio.store';

const BG = '--dc-bg-canvas';
const TAB = '--dc-bg-panel'; // follows the surface
const NORTON: StudioTheme = { ...STUDIO_LIGHT, id: 'nord', name: 'Norton' };
const OWN: StudioTheme = { ...NORTON, id: 'user-own', name: 'Own', builtIn: false };

const settle = () => new Promise((r) => setTimeout(r));

describe('StudioStore', () => {
  let relay: FakeStudioRelay;
  let store: StudioStore;

  beforeEach(async () => {
    relay = new FakeStudioRelay();
    TestBed.configureTestingModule({
      providers: [{ provide: THEME_STUDIO_API, useValue: relay.studio }],
    });
    store = TestBed.inject(StudioStore);
    await store.connect();
  });

  afterEach(() => TestBed.inject(I18nService).previewLocale('en'));

  const init = (theme: StudioTheme, extra: Partial<Extract<HostMsg, { type: 'init' }>> = {}) =>
    relay.toStudio({
      type: 'init',
      theme,
      draft: null,
      takenNames: ['Norton', 'Own'],
      language: 'en',
      platform: 'macos',
      pickShortcut: 'Shift+Cmd+E',
      ...extra,
    });
  const sent = () => relay.sent.toMain.splice(0);
  const lastDraft = () =>
    relay.sent.toMain
      .filter((m): m is Extract<StudioMsg, { type: 'draft' }> => m.type === 'draft')
      .at(-1);
  const color = (token = BG) => store.draft().tokens[token];

  it('waits for the theme, then works on a copy of it and says so', () => {
    expect(store.base()).toBeNull();
    init(NORTON);
    expect(store.draft()).toMatchObject({ name: 'Norton (2)' });
    expect(sent()).toEqual([
      {
        type: 'draft',
        name: 'Norton (2)',
        tokens: STUDIO_LIGHT.tokens,
        dirty: false,
      },
    ]);
  });

  it('keeps an edited draft when the same scheme is sent again (main window reloaded)', () => {
    init(NORTON);
    store.setColor(BG, '#111111', 'commit');
    init(NORTON);
    expect(color()).toBe('#111111');
    expect(lastDraft()).toMatchObject({ dirty: true, tokens: { [BG]: '#111111' } });
    expect(store.canUndo()).toBe(true);
  });

  it('a page that was loaded again goes on with the unsaved draft', () => {
    const draft = { name: 'Mine', tokens: { ...STUDIO_LIGHT.tokens, [BG]: '#123456' } };
    init(NORTON, { draft });
    expect(store.draft()).toEqual(draft);
    expect(store.dirty()).toBe(true);
    expect(store.canUndo()).toBe(false);
    expect(lastDraft()).toMatchObject({ name: 'Mine', dirty: true });
  });

  it('a page that knows its draft better keeps it', () => {
    init(NORTON);
    store.setColor(BG, '#abcdef', 'commit');
    init(NORTON, { draft: { name: 'x', tokens: STUDIO_LIGHT.tokens } });
    expect(color()).toBe('#abcdef');
  });

  it('starts over with another scheme', () => {
    init(NORTON);
    store.setColor(BG, '#111111', 'commit');
    init({ ...OWN, tokens: { ...STUDIO_LIGHT.tokens, [BG]: '#010101' }, dark: true });
    expect(store.draft()).toEqual({
      name: 'Own',
      tokens: { ...STUDIO_LIGHT.tokens, [BG]: '#010101' },
    });
    expect(store.canUndo()).toBe(false);
    expect(lastDraft()?.dirty).toBe(false);
  });

  describe('several colors at once', () => {
    const SURFACE = '--dc-bg-surface';
    const LIST = '--dc-bg-toolwindow'; // follows the surface
    const DIALOG = '--dc-bg-control';
    const HEAD = '--dc-bg-header';
    const SAME: StudioTheme = {
      ...NORTON,
      tokens: {
        ...STUDIO_LIGHT.tokens,
        [BG]: '#162332',
        [SURFACE]: '#162332',
        [LIST]: `var(${SURFACE})`,
        [DIALOG]: 'rgb(22 35 50)',
      },
    };
    const patches = () =>
      sent().filter((m): m is Extract<StudioMsg, { type: 'patch' }> => m.type === 'patch');
    beforeEach(() => init(SAME));

    it('finds the others and chooses all of them; a drag is one step for all', () => {
      store.edit(BG);
      store.findSame();
      expect(store.together()?.list).toEqual(expect.arrayContaining([SURFACE, LIST, DIALOG]));
      expect(store.together()?.list).not.toContain(BG);
      sent();
      store.setColor(BG, '#111111', 'live');
      store.setColor(BG, '#222222', 'commit');
      expect([BG, SURFACE, DIALOG].map(color)).toEqual(['#222222', '#222222', '#222222']);
      expect(color(LIST)).toBe(`var(${SURFACE})`); // changes along, the link stays
      const last = patches().at(-1)!;
      expect(last.tokens).toMatchObject({ [BG]: '#222222', [SURFACE]: '#222222' });
      expect(last.tokens[LIST]).toBeUndefined();
      store.undo();
      expect([BG, SURFACE, DIALOG].map(color)).toEqual(['#162332', '#162332', 'rgb(22 35 50)']);
      expect(store.canUndo()).toBe(false);
    });

    it('leaves out what is not chosen; the list stays although the colors differ now', () => {
      store.edit(BG);
      store.findSame();
      const list = store.together()!.list;
      store.choose(DIALOG, false);
      store.setColor(BG, '#222222', 'commit');
      expect(color(DIALOG)).toBe('rgb(22 35 50)');
      expect(store.together()!.list).toEqual(list);
      store.chooseAll(false);
      store.setColor(BG, '#333333', 'commit');
      expect(color(SURFACE)).toBe('#222222');
      store.chooseAll(true);
      store.setColor(BG, '#444444', 'commit');
      expect(color(DIALOG)).toBe('#444444');
    });

    it('a color that follows a chosen one keeps its link', () => {
      store.edit(LIST);
      store.findSame();
      store.setColor(LIST, '#222222', 'commit');
      expect(color(LIST)).toBe(`var(${SURFACE})`);
      expect(color(SURFACE)).toBe('#222222');
      expect(store.message()).toBeNull();
    });

    it('ends with another color, not with the same one again', () => {
      store.edit(BG);
      store.findSame();
      store.edit(BG);
      expect(store.together()).not.toBeNull();
      store.edit(HEAD);
      expect(store.together()).toBeNull();
      store.edit(BG);
      store.findSame();
      store.endTogether();
      store.setColor(BG, '#222222', 'commit');
      expect(color(SURFACE)).toBe('#162332');
    });

    it('takes them back together: before, reset', () => {
      store.edit(BG);
      store.findSame();
      store.setColor(BG, '#222222', 'commit');
      store.restoreStart(BG);
      expect([BG, DIALOG].map(color)).toEqual(['#162332', 'rgb(22 35 50)']);
      store.setColor(BG, '#333333', 'commit');
      store.resetToken(BG);
      expect(store.dirty()).toBe(false);
    });

    it('unlinking concerns the one color only', () => {
      store.edit(LIST);
      store.findSame();
      store.setColor(LIST, '#162332', 'commit', true);
      expect(color(LIST)).toBe('#162332');
      expect(store.changed()).toEqual([LIST]);
    });
  });

  it('sends every move of a slider but makes one step of it', () => {
    init(NORTON);
    sent();
    store.setColor(BG, '#000001', 'live');
    store.setColor(BG, '#000002', 'live');
    expect(store.canUndo()).toBe(false);
    store.setColor(BG, '#000003', 'commit');
    expect(sent()).toEqual(
      ['#000001', '#000002', '#000003'].map((c) => ({
        type: 'patch',
        tokens: { [BG]: c },
        dirty: true,
      })),
    );
    store.undo();
    expect(color()).toBe(STUDIO_LIGHT.tokens[BG]);
    expect(store.canUndo()).toBe(false);
    expect(lastDraft()).toMatchObject({ dirty: false });
    store.redo();
    expect(color()).toBe('#000003');
    expect(store.dirty()).toBe(true);
  });

  it('ends a drag that goes back to its start without a step', () => {
    init(NORTON);
    store.setColor(BG, '#000001', 'live');
    store.setColor(BG, STUDIO_LIGHT.tokens[BG], 'commit');
    expect(store.canUndo()).toBe(false);
    expect(store.dirty()).toBe(false);
  });

  it('closes an unfinished drag before the next change', () => {
    init(NORTON);
    store.setColor(BG, '#000001', 'live');
    store.setColor(TAB, '#000002', 'commit');
    store.undo();
    expect(color(TAB)).toBe('var(--dc-bg-surface)');
    expect(color()).toBe('#000001');
    store.undo();
    expect(color()).toBe(STUDIO_LIGHT.tokens[BG]);
  });

  it('ignores a value that is no color', () => {
    init(NORTON);
    sent();
    expect(store.setColor(BG, '12px', 'commit')).toBe(false);
    expect(store.setColor(BG, 'url(x)', 'live')).toBe(false);
    expect(sent()).toEqual([]);
    expect(store.setColor(BG, '#fff', 'commit')).toBe(true);
  });

  it('resets one color or everything, each as one step', () => {
    init(NORTON);
    store.setColor(BG, '#000001', 'commit');
    store.setColor(TAB, '#000002', 'commit');
    expect(store.changed()).toEqual([BG, TAB]);
    store.resetToken(TAB);
    expect(color(TAB)).toBe('var(--dc-bg-surface)');
    store.undo();
    store.resetAll();
    expect(store.dirty()).toBe(false);
    store.undo();
    expect(color(TAB)).toBe('#000002');
  });

  it('counts a new name only for an own scheme', () => {
    init(NORTON);
    store.setName('Mine');
    expect(store.dirty()).toBe(false);
    init(OWN);
    store.setName('Mine');
    expect(store.dirty()).toBe(true);
    expect(lastDraft()).toMatchObject({ name: 'Mine', dirty: true });
  });

  describe('saving', () => {
    it('makes the saved scheme the new base; what changed meanwhile stays', () => {
      init(NORTON);
      store.setColor(BG, '#000001', 'commit');
      sent();
      store.save(false);
      const save = sent()[0] as Extract<StudioMsg, { type: 'save' }>;
      expect(save).toMatchObject({ type: 'save', name: 'Norton (2)', asCopy: false });
      expect(store.saving()).toBe(true);
      store.setColor(TAB, '#000002', 'commit');
      relay.toStudio({
        type: 'saved',
        requestId: save.requestId,
        id: 'user-x',
        name: 'Norton (2)',
      });
      expect(store.saving()).toBe(false);
      expect(store.base()).toMatchObject({ id: 'user-x', builtIn: false, name: 'Norton (2)' });
      expect(store.changed()).toEqual([TAB]);
      expect(store.message()).toEqual({ kind: 'ok', text: 'Saved as "Norton (2)"' });
      // the host sends the saved scheme once more
      init({ ...store.base()!, tokens: { ...STUDIO_LIGHT.tokens, [BG]: '#000001' } });
      expect(store.changed()).toEqual([TAB]);
      expect(store.draft().name).toBe('Norton (2)');
      store.undo();
      expect(store.dirty()).toBe(false);
      store.undo();
      expect(color()).toBe(STUDIO_LIGHT.tokens[BG]);
    });

    it('takes the name the main window made unique', () => {
      init(OWN);
      store.save(true);
      relay.toStudio({ type: 'saved', requestId: 1, id: 'user-own-2', name: 'Own (2)' });
      expect(store.draft().name).toBe('Own (2)');
      expect(store.dirty()).toBe(false);
    });

    it('keeps everything when it failed', () => {
      init(NORTON);
      store.setColor(BG, '#000001', 'commit');
      store.save(false);
      relay.toStudio({ type: 'saveFailed', requestId: 1, message: 'The disk is full.' });
      expect(store.message()).toEqual({ kind: 'error', text: 'Not saved: The disk is full.' });
      expect(store.dirty()).toBe(true);
      expect(store.saving()).toBe(false);
      expect(store.base()?.id).toBe('nord');
    });

    it('needs a name and runs once at a time', () => {
      init(NORTON);
      sent();
      store.setName('   ');
      expect(store.canSave()).toBe(false);
      store.save(false);
      store.setName('x');
      store.save(false);
      store.save(false);
      expect(sent().filter((m) => m.type === 'save').length).toBe(1);
    });

    it('"Save" of an own scheme needs a change, a copy does not', () => {
      init(OWN);
      expect(store.canSave()).toBe(false);
      expect(store.canCopy()).toBe(true);
      store.setColor(BG, '#000001', 'commit');
      expect(store.canSave()).toBe(true);
    });
  });

  describe('closing', () => {
    const types = () => sent().map((m) => m.type);

    it('closes at once without changes', async () => {
      init(NORTON);
      sent();
      store.requestClose();
      expect(types()).toEqual(['end']);
      await settle();
      expect(relay.studioOpen).toBe(false);
    });

    it('asks with changes; "keep editing" lets the next attempt ask again', async () => {
      init(NORTON);
      store.setColor(BG, '#000001', 'commit');
      sent();
      relay.askClose(true);
      expect(store.confirming()).toBe(true);
      store.keepEditing();
      expect(store.confirming()).toBe(false);
      expect(types()).toEqual(['asked', 'keepOpen']);
      expect(relay.studioOpen).toBe(true);
      relay.askClose(false);
      expect(store.confirming()).toBe(true);
      store.discard();
      expect(types()).toEqual(['asked', 'end']);
      await settle();
      expect(relay.studioOpen).toBe(false);
    });

    it('closes after saving, but stays open when that failed', async () => {
      init(NORTON);
      store.setColor(BG, '#000001', 'commit');
      relay.askClose(true);
      store.saveAndClose();
      relay.toStudio({ type: 'saveFailed', requestId: 1, message: 'no' });
      expect(relay.studioOpen).toBe(true);
      expect(store.confirming()).toBe(true);
      store.saveAndClose();
      sent();
      relay.toStudio({ type: 'saved', requestId: 2, id: 'user-x', name: 'Norton (2)' });
      expect(types()).toEqual(['end']);
      await settle();
      expect(relay.studioOpen).toBe(false);
    });
  });

  it('undoes the color after Enter in its field, and the text while it is typed', () => {
    init(NORTON);
    const box = document.createElement('dc-color-fields');
    const field = box.appendChild(document.createElement('input'));
    const undo = () => {
      const e = new KeyboardEvent('keydown', { key: 'z', code: 'KeyZ', metaKey: true });
      Object.defineProperty(e, 'target', { value: field });
      return store.handleKey(e);
    };
    const undoText = vi.fn();
    document.execCommand = undoText;
    store.setColor(BG, '#010203', 'commit');
    store.pending = () => undefined;
    expect(undo()).toBe(true);
    expect(undoText).toHaveBeenCalledWith('undo');
    expect(store.canUndo()).toBe(true);
    store.pending = null;
    expect(undo()).toBe(true);
    expect(store.canUndo()).toBe(false);
    expect(undoText).toHaveBeenCalledOnce();
  });

  describe('pointer', () => {
    const items: PickItem[] = [
      { role: 'text', token: null, value: '#123456', mixed: false },
      { role: 'background', token: TAB, value: '#ffffff', mixed: false },
      { role: 'border', token: BG, value: '#f4f5f7', mixed: false },
    ];

    it('starts here, works in the main window', () => {
      init(NORTON);
      sent();
      store.startPick('token', 3000);
      expect(sent()).toEqual([{ type: 'pick', mode: 'token', delayMs: 3000 }]);
      expect(relay.focusMainCalls).toBe(1);
      relay.toStudio({ type: 'pickState', mode: 'token', countdownMs: 2000 });
      expect(store.pick()).toEqual({ mode: 'token', countdownMs: 2000 });
      store.togglePick();
      expect(sent()).toEqual([{ type: 'pick', mode: 'off', delayMs: 0 }]);
    });

    it('is off after the main window started anew', () => {
      init(NORTON);
      relay.toStudio({ type: 'pickState', mode: 'token', countdownMs: 0 });
      init(NORTON);
      expect(store.pick().mode).toBe('off');
    });

    it('a held shortcut switches once', () => {
      init(NORTON);
      sent();
      const e = { key: 'E', code: 'KeyE', metaKey: true, shiftKey: true };
      expect(store.handleKey(new KeyboardEvent('keydown', e))).toBe(true);
      expect(store.handleKey(new KeyboardEvent('keydown', { ...e, repeat: true }))).toBe(true);
      expect(sent().length).toBe(1);
    });

    describe('eyedropper', () => {
      const take = (selected: number) =>
        relay.toStudio({ type: 'picked', purpose: 'color', items, selected });

      it('takes the value of the spot, not its color - one step', () => {
        init(NORTON);
        store.edit(BG);
        const before = store.draft().tokens[BG];
        take(0); // a color outside of the theme is as good as any
        expect(store.draft().tokens[BG]).toBe('#123456');
        expect(store.editing()).toBe(BG);
        expect(store.picked()).toEqual([]);
        store.undo();
        expect(store.draft().tokens[BG]).toBe(before);
        expect(store.canUndo()).toBe(false);
      });

      it('writes other notations like the editor does', () => {
        init(NORTON);
        store.edit(BG);
        const odd: PickItem = { role: 'text', token: null, value: 'rgb(1, 2, 3)', mixed: false };
        relay.toStudio({ type: 'picked', purpose: 'color', items: [odd], selected: 0 });
        expect(store.draft().tokens[BG]).toBe('#010203');
      });

      it('without a color in the editor nothing happens', () => {
        init(NORTON);
        const draft = store.draft();
        take(0);
        expect(store.draft()).toBe(draft);
        sent();
        store.toggleEyedropper();
        expect(sent()).toEqual([]);
      });

      it('its button switches it on and off', () => {
        init(NORTON);
        store.edit(BG);
        sent();
        store.toggleEyedropper();
        expect(sent()).toEqual([{ type: 'pick', mode: 'color', delayMs: 0 }]);
        relay.toStudio({ type: 'pickState', mode: 'color', countdownMs: 0 });
        store.toggleEyedropper();
        expect(sent()).toEqual([{ type: 'pick', mode: 'off', delayMs: 0 }]);
      });

      it('from the screen: one step for the color it was started for', async () => {
        init(NORTON);
        store.edit(BG);
        relay.screenColor = '#0080ff';
        const picking = store.pickFromScreen();
        expect(store.sampling()).toBe(true);
        store.edit(TAB);
        await picking;
        expect(store.sampling()).toBe(false);
        expect(store.draft().tokens[BG]).toBe('#0080ff');
        store.undo();
        expect(store.canUndo()).toBe(false);
      });

      it('from the screen: a translucent color stays translucent', async () => {
        init(NORTON);
        store.setColor(BG, 'rgb(0 0 0 / 25%)', 'commit');
        store.edit(BG);
        relay.screenColor = '#0080ff';
        await store.pickFromScreen();
        expect(parseColor(color())).toEqual({ r: 0, g: 128, b: 255, a: 0.25 });
        // an invisible one would show nothing of what was picked
        store.setColor(BG, 'rgb(0 0 0 / 0%)', 'commit');
        await store.pickFromScreen();
        expect(color()).toBe('#0080ff');
      });

      it('from the screen: cancelled changes nothing, an error is named', async () => {
        init(NORTON);
        store.edit(BG);
        const draft = store.draft();
        await store.pickFromScreen();
        expect(store.draft()).toBe(draft);
        relay.screenColor = Promise.reject({ code: 'io', message: 'x', path: null });
        await store.pickFromScreen();
        expect(store.message()?.kind).toBe('error');
        expect(store.sampling()).toBe(false);
      });
    });

    it('lists the spot and opens the chosen color', () => {
      init(NORTON);
      relay.toStudio({ type: 'picked', purpose: 'token', items, selected: 1 });
      expect(store.picked()).toEqual(items);
      expect(store.editing()).toBe(TAB);
      expect(sent().at(-1)).toEqual({ type: 'editing', token: TAB });
      // a spot without a color of the theme leaves the editor alone
      relay.toStudio({ type: 'picked', purpose: 'token', items: items.slice(0, 1), selected: 0 });
      expect(store.editing()).toBe(TAB);
      expect(store.picked().length).toBe(1);
    });
  });

  describe('unusual orders', () => {
    const save = () =>
      relay.sent.toMain.filter((m): m is Extract<StudioMsg, { type: 'save' }> => m.type === 'save');
    const saved = (name = 'Norton (2)') =>
      relay.toStudio({ type: 'saved', requestId: save().at(-1)!.requestId, id: 'user-x', name });

    it('a save that could not even be sent does not block the next one', async () => {
      init(NORTON);
      const send = relay.studio.send;
      relay.studio.send = (m) =>
        m.type === 'save'
          ? Promise.reject({ message: 'Out of bounds' })
          : send.call(relay.studio, m);
      store.save(false);
      await settle();
      expect(store.saving()).toBe(false);
      expect(store.message()).toMatchObject({ kind: 'error' });
      relay.studio.send = send;
      store.save(false);
      expect(save().length).toBe(1);
    });

    it('nor does a main window that was reloaded meanwhile', () => {
      init(NORTON);
      store.setColor(BG, '#000001', 'commit');
      store.save(false);
      init(NORTON);
      expect(store.saving()).toBe(false);
      expect(store.dirty()).toBe(true);
    });

    it('a name takes no control characters (pasted from a table)', () => {
      init(NORTON);
      store.setName('My\tscheme\n');
      expect(store.draft().name).toBe('Myscheme');
    });

    it('the question goes away when nothing is unsaved any more', () => {
      init(OWN);
      store.setColor(BG, '#000001', 'commit');
      relay.askClose(true);
      store.undo();
      expect(store.confirming()).toBe(false);
      expect(sent().map((m) => m.type)).toContain('keepOpen');
      store.redo();
      relay.askClose(true);
      store.save(false); // Cmd+S while the question is open
      saved('Own');
      expect(store.confirming()).toBe(false);
      expect(relay.studioOpen).toBe(true);
    });

    it('what is changed while "save and close" runs is not thrown away', async () => {
      init(NORTON);
      store.setColor(BG, '#000001', 'commit');
      relay.askClose(false);
      store.saveAndClose();
      store.setColor(TAB, '#000002', 'commit');
      saved();
      await settle();
      expect(relay.studioOpen).toBe(true);
      expect(store.confirming()).toBe(true);
      expect(store.changed()).toEqual([TAB]);
    });

    it('renaming clears the message about the last save', () => {
      init(NORTON);
      store.save(false);
      saved();
      expect(store.message()?.kind).toBe('ok');
      store.setName('Other');
      expect(store.message()).toBeNull();
    });

    it('a value still in the field is taken before saving and before the question', () => {
      init(NORTON);
      store.pending = () => void store.setColor(BG, '#000009', 'commit');
      store.save(false);
      expect(sent().at(-2)).toMatchObject({ type: 'patch', tokens: { [BG]: '#000009' } });
      expect(store.pending).toBeNull();
      relay.toStudio({ type: 'saved', requestId: 1, id: 'user-x', name: 'Norton (2)' });
      store.pending = () => void store.setColor(BG, '#00000a', 'commit');
      relay.askClose(false);
      expect(store.confirming()).toBe(true);
    });
  });

  it('follows the language of the main window', async () => {
    const i18n = TestBed.inject(I18nService);
    init(NORTON, { language: 'de' });
    await vi.waitFor(() => expect(i18n.activeLocale()).toBe('de'));
    relay.toStudio({ type: 'language', language: 'fr' });
    await vi.waitFor(() => expect(i18n.activeLocale()).toBe('fr'));
    relay.toStudio({ type: 'language', language: 'xx' });
    expect(i18n.activeLocale()).toBe('fr');
  });

  describe('keys', () => {
    const press = (key: string, opts: KeyboardEventInit = {}, target: Element = document.body) => {
      const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...opts });
      Object.defineProperty(e, 'target', { value: target });
      return store.handleKey(e);
    };
    const meta = { metaKey: true };

    it('undo, redo, save, search, close', () => {
      init(NORTON);
      store.setColor(BG, '#000001', 'commit');
      expect(press('z', { ...meta, code: 'KeyZ' })).toBe(true);
      expect(store.dirty()).toBe(false);
      expect(press('Z', { ...meta, shiftKey: true, code: 'KeyZ' })).toBe(true);
      expect(store.dirty()).toBe(true);
      sent();
      expect(press('s', { ...meta, code: 'KeyS' })).toBe(true);
      expect(sent().map((m) => m.type)).toEqual(['save']);
      const before = store.searchRequest();
      expect(press('f', { ...meta, code: 'KeyF' })).toBe(true);
      expect(store.searchRequest()).toBe(before + 1);
      expect(press('w', { ...meta, code: 'KeyW' })).toBe(true);
      expect(store.confirming()).toBe(true);
      expect(press('Escape', { code: 'Escape' })).toBe(true);
      expect(store.confirming()).toBe(false);
    });

    it('nothing loads the page again', () => {
      init(NORTON, { platform: 'windows' });
      const key = (k: string, more: KeyboardEventInit = {}) =>
        store.handleKey(new KeyboardEvent('keydown', { key: k, ...more }));
      expect(key('F5')).toBe(true);
      expect(key('F5', { ctrlKey: true })).toBe(true);
      expect(key('r', { code: 'KeyR', ctrlKey: true })).toBe(true);
      expect(key('R', { code: 'KeyR', ctrlKey: true, shiftKey: true })).toBe(true);
      expect(key('r', { code: 'KeyR' })).toBe(false);
    });

    it('leave undo to a text field and everything else alone', () => {
      init(NORTON);
      store.setColor(BG, '#000001', 'commit');
      const field = document.createElement('input');
      // macOS: the Edit menu has these keys, and its entry works in the main window only
      const undoText = vi.fn();
      document.execCommand = undoText;
      expect(press('z', { ...meta, code: 'KeyZ' }, field)).toBe(true);
      expect(press('Z', { ...meta, shiftKey: true, code: 'KeyZ' }, field)).toBe(true);
      expect(undoText.mock.calls).toEqual([['undo'], ['redo']]);
      expect(store.dirty()).toBe(true);
      expect(press('v', { ...meta, code: 'KeyV' }, field)).toBe(false);
      expect(press('Enter', { code: 'Enter' }, field)).toBe(false);
      expect(press('Escape', { code: 'Escape' })).toBe(false);
    });

    it('a text field undoes its text by itself where the menu has no part in it', () => {
      init(NORTON, { platform: 'windows' });
      const e = new KeyboardEvent('keydown', { key: 'z', code: 'KeyZ', ctrlKey: true });
      Object.defineProperty(e, 'target', { value: document.createElement('input') });
      expect(store.handleKey(e)).toBe(false);
    });

    it('the shortcut of the main window switches the pointer, if there is one', () => {
      init(NORTON);
      sent();
      const e = { ...meta, shiftKey: true, code: 'KeyE' };
      expect(press('E', e)).toBe(true);
      expect(sent()).toEqual([{ type: 'pick', mode: 'token', delayMs: 0 }]);
      init(NORTON, { pickShortcut: null });
      sent();
      expect(press('E', e)).toBe(false);
      expect(sent()).toEqual([]);
    });
  });
});
