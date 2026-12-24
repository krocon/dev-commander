import { TestBed } from '@angular/core/testing';
import {
  ActionCatalogService,
  I18nService,
  KeyboardDispatcherService,
  THEME_TOKENS,
  ThemeService,
  ThemeTokens,
  ToastService,
  UserThemesService,
  parseColor,
} from '@dev-commander/ui-kit';
import { SettingsStoreService } from '../../settings/settings-store.service';
import { FakeStudioRelay } from '../fake-studio-relay.fixture';
import { THEME_STUDIO_API } from '../theme-studio.api';
import { HostMsg, StudioMsg } from '../theme-studio.models';
import { STUDIO_FRAME } from './studio-frame';
import { ThemeStudioHost, flashColor } from './theme-studio-host';

const settle = () => new Promise((r) => setTimeout(r));
const BG = '--ed-bg';

describe('ThemeStudioHost', () => {
  let relay: FakeStudioRelay;
  let theme: ThemeService;
  let userThemes: UserThemesService;
  let settings: SettingsStoreService;
  let host: ThemeStudioHost;
  let frames: (() => void)[];
  let sheet: HTMLStyleElement;

  beforeEach(async () => {
    localStorage.clear();
    // the built-in colors, as the stylesheets of the app would give them
    sheet = document.createElement('style');
    sheet.textContent = `:root{${THEME_TOKENS.map(({ name }) => `${name}:#202020`).join(';')}}
      :root[data-dc-theme='nord']{--dc-text:#eeeeee}`;
    document.head.append(sheet);
    relay = new FakeStudioRelay();
    frames = [];
    TestBed.configureTestingModule({
      providers: [
        ThemeStudioHost,
        { provide: THEME_STUDIO_API, useValue: relay.main },
        { provide: STUDIO_FRAME, useValue: (run: () => void) => frames.push(run) },
      ],
    });
    await TestBed.inject(I18nService).init();
    theme = TestBed.inject(ThemeService);
    userThemes = TestBed.inject(UserThemesService);
    settings = TestBed.inject(SettingsStoreService);
    await userThemes.ready;
    theme.setIdeTheme('darcula', { linkEditor: true });
    TestBed.tick();
    host = TestBed.inject(ThemeStudioHost);
  });

  afterEach(() => {
    relay.destroyStudio();
    sheet.remove();
    document.documentElement.removeAttribute('style');
  });

  const frame = () => {
    frames.splice(0).forEach((f) => f());
    TestBed.tick();
  };
  const say = async (msg: StudioMsg) => {
    await relay.studio.send(msg);
    TestBed.tick();
  };
  const last = <K extends HostMsg['type']>(type: K) =>
    relay.sent.toStudio.filter((m): m is Extract<HostMsg, { type: K }> => m.type === type).at(-1);
  const inits = () => relay.sent.toStudio.filter((m) => m.type === 'init').length;
  /** The color the app shows on top of the theme. */
  const shown = (token = BG) =>
    new RegExp(`${token}:([^ ;]+) !important`).exec(
      document.getElementById('dc-user-theme')?.textContent ?? '',
    )?.[1] ?? null;
  const toasts = () => TestBed.inject(ToastService).toasts();

  const draft = (change: ThemeTokens, dirty = true, name = 'Mine') =>
    say({ type: 'draft', name, tokens: { ...last('init')!.theme.tokens, ...change }, dirty });

  /** Opens the studio; its page connects and answers with its (unchanged) draft. */
  async function start(): Promise<void> {
    await host.open();
    await relay.studio.subscribe(() => undefined);
    TestBed.tick();
    await draft({}, false);
  }

  async function save(asCopy = false, name = 'Mine'): Promise<void> {
    await say({ type: 'save', requestId: 7, name, asCopy });
    await settle();
    TestBed.tick();
  }

  it('opens the window and sends the active theme when the studio is there', async () => {
    await host.open();
    expect(relay.opened).toEqual(['Live Color Editor']);
    expect(host.active()).toBe(true);
    expect(inits()).toBe(0);
    await relay.studio.subscribe(() => undefined);
    const init = last('init')!;
    expect(init.theme).toMatchObject({ id: 'darcula', dark: true, builtIn: true });
    expect(Object.keys(init.theme.tokens).sort()).toEqual(
      THEME_TOKENS.map(({ name }) => name).sort(),
    );
    expect(init.takenNames).toContain(init.theme.name);
    expect(init).toMatchObject({ language: 'en', draft: null });
    expect(['macos', 'windows', 'linux']).toContain(init.platform);
  });

  it('connects again when the studio is there already (reloaded main window)', async () => {
    await relay.studio.subscribe(() => undefined);
    await host.open();
    expect(inits()).toBe(1);
  });

  it('brings the window to the front the second time', async () => {
    await start();
    await host.open();
    expect(relay.opened.length).toBe(2);
    expect(inits()).toBe(1);
  });

  it('is not active when the window cannot be opened, and says so', async () => {
    relay.openError = 'no window';
    await host.open();
    expect(host.active()).toBe(false);
    expect(toasts().at(-1)?.title).toContain('could not be opened');
  });

  it('shows the changes live, once per frame with the newest state', async () => {
    await start();
    for (const color of ['#000001', '#000002', '#000003']) {
      await say({ type: 'patch', tokens: { [BG]: color }, dirty: true });
    }
    expect(shown()).toBeNull();
    expect(frames.length).toBe(1);
    frame();
    expect(shown()).toBe('#000003');
    expect(host.dirty()).toBe(true);
    await draft({}, false);
    frame();
    expect(shown()).toBeNull();
  });

  it('starts from the colors of the settings too, not from those of the accessibility rules', async () => {
    document.documentElement.style.setProperty('--syn-keyword', '#abcdef');
    document.documentElement.style.setProperty('--syn-string', 'url(x)');
    await start();
    expect(last('init')!.theme.tokens['--syn-keyword']).toBe('#abcdef');
    expect(last('init')!.theme.tokens['--syn-string']).toBe('#202020');
  });

  it('saves a copy of a built-in theme, chooses it, and goes on with it', async () => {
    await start();
    await draft({ [BG]: '#ff0000' });
    frame();
    await save();
    const saved = last('saved')!;
    expect(saved).toMatchObject({ requestId: 7, name: 'Mine' });
    expect(theme.activeIdeTheme().id).toBe(saved.id);
    expect(theme.activeEditorScheme().id).toBe(saved.id);
    expect(userThemes.themes()).toMatchObject([
      { baseThemeId: 'darcula', baseSchemeId: 'darcula', tokens: { [BG]: '#ff0000' } },
    ]);
    expect(last('init')!.theme).toMatchObject({ id: saved.id, builtIn: false });
    expect(last('init')!.theme.tokens[BG]).toBe('#ff0000');
    expect(inits()).toBe(2);
    expect(host.dirty()).toBe(false);
    expect(settings.committed().appearance.ideThemeId).toBe(saved.id);
  });

  it('saves the state of the moment, also if its frame has not come yet', async () => {
    await start();
    await say({ type: 'patch', tokens: { [BG]: '#00ff00' }, dirty: true });
    await save();
    expect(userThemes.themes()[0].tokens[BG]).toBe('#00ff00');
    frame();
    expect(shown()).toBeNull();
  });

  it('replaces an own theme, or adds another one as a copy', async () => {
    await start();
    await draft({ [BG]: '#ff0000' });
    await save();
    const { id } = last('saved')!;
    await draft({ [BG]: '#0000ff' });
    await save(false);
    expect(last('saved')).toMatchObject({ id, name: 'Mine' });
    expect(userThemes.themes()).toHaveLength(1);
    await save(true);
    expect(last('saved')!.name).toBe('Mine (2)');
    expect(userThemes.themes()).toHaveLength(2);
    expect(userThemes.themes()[0].tokens[BG]).toBe('#0000ff');
  });

  it('two mixed themes become a copy, neither is replaced', async () => {
    theme.setIdeTheme('nord', { linkEditor: false });
    theme.setEditorScheme('darcula');
    TestBed.tick();
    await start();
    expect(last('init')!.theme).toMatchObject({ id: 'nord', builtIn: true });
    expect(last('init')!.theme.tokens['--dc-text']).toBe('#eeeeee');
    await draft({ [BG]: '#ff0000' });
    await save();
    expect(userThemes.themes()[0]).toMatchObject({ baseThemeId: 'nord', baseSchemeId: 'darcula' });
  });

  it('gives a studio whose page was loaded again its unsaved draft back', async () => {
    await start();
    expect(last('init')!.draft).toBeNull();
    await draft({ [BG]: '#123456' });
    await relay.studio.subscribe(() => undefined); // the new page connects
    expect(last('init')!.draft).toMatchObject({ name: 'Mine', tokens: { [BG]: '#123456' } });
    expect(last('init')!.theme.tokens[BG]).toBe('#202020');
  });

  it('says when saving failed and keeps everything as it was', async () => {
    await start();
    await draft({ [BG]: '#ff0000' });
    frame();
    vi.spyOn(userThemes, 'save').mockRejectedValue(new Error('x'.repeat(400)));
    await save();
    expect(last('saved')).toBeUndefined();
    expect(last('saveFailed')).toMatchObject({ requestId: 7 });
    expect(last('saveFailed')!.message.length).toBe(300);
    expect(theme.activeIdeTheme().id).toBe('darcula');
    expect(shown()).toBe('#ff0000');
    expect(host.dirty()).toBe(true);
  });

  it('answers a save for which there is nothing to save', async () => {
    await host.open();
    await relay.studio.subscribe(() => undefined);
    await say({ type: 'save', requestId: 3, name: 'x', asCopy: false });
    expect(last('saveFailed')?.requestId).toBe(3);
  });

  it('a session that ended during a save stays ended', async () => {
    await start();
    await draft({ [BG]: '#ff0000' });
    const saving = say({ type: 'save', requestId: 7, name: 'n', asCopy: false });
    relay.destroyStudio();
    await saving;
    await settle();
    TestBed.tick();
    expect(host.active()).toBe(false);
    expect(shown()).toBeNull();
    expect(last('saved')).toBeUndefined();
  });

  it('saves a theme that was deleted meanwhile as a new one', async () => {
    await start();
    await draft({ [BG]: '#ff0000' });
    await save();
    await draft({ [BG]: '#0000ff' });
    await userThemes.remove(last('saved')!.id);
    TestBed.tick();
    await save();
    expect(userThemes.themes()).toMatchObject([{ name: 'Mine', tokens: { [BG]: '#0000ff' } }]);
  });

  it('goes on with another theme, but keeps unsaved colors and says so', async () => {
    await start();
    theme.setIdeTheme('nord', { linkEditor: true });
    TestBed.tick();
    await settle();
    expect(last('init')!.theme).toMatchObject({ id: 'nord' });
    expect(last('init')!.theme.tokens['--dc-text']).toBe('#eeeeee');
    await draft({ [BG]: '#ff0000' });
    frame();
    theme.setIdeTheme('darcula', { linkEditor: true });
    TestBed.tick();
    await settle();
    expect(inits()).toBe(2);
    expect(shown()).toBe('#ff0000');
    expect(toasts().at(-1)?.title).toContain('unsaved colors');
    // discarded: the studio is told about the theme that is chosen now
    await say({ type: 'end' });
    expect(shown()).toBeNull();
  });

  it('ends with the studio: no preview, nothing blocked', async () => {
    for (const end of [() => say({ type: 'end' }), async () => relay.destroyStudio()]) {
      await start();
      await say({ type: 'pick', mode: 'token', delayMs: 0 });
      await draft({ [BG]: '#ff0000' });
      frame();
      await say({ type: 'patch', tokens: { [BG]: '#ff0001' }, dirty: true });
      await end();
      frame();
      expect(shown()).toBeNull();
      expect(host.active()).toBe(false);
      expect(TestBed.inject(ActionCatalogService).onlyAction()).toBeNull();
      expect(document.querySelector('dc-pick-overlay')).toBeNull();
    }
  });

  it('tells the studio about a new language', async () => {
    await start();
    expect(last('language')).toBeUndefined();
    await TestBed.inject(I18nService).previewLocale('de');
    TestBed.tick();
    expect(last('language')).toEqual({ type: 'language', language: 'de' });
    await TestBed.inject(I18nService).previewLocale('en');
  });

  describe('pointer', () => {
    const overlay = () => document.querySelector('dc-pick-overlay');
    const pick = (mode: 'off' | 'token' | 'color', delayMs = 0) =>
      say({ type: 'pick', mode, delayMs });
    const states = () =>
      relay.sent.toStudio.flatMap((m) => (m.type === 'pickState' ? [[m.mode, m.countdownMs]] : []));
    beforeEach(() => vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] }));
    afterEach(() => {
      vi.useRealTimers();
      relay.destroyStudio();
      expect(overlay()).toBeNull();
    });

    it('switches on and off, and gives the main window the focus', async () => {
      await start();
      await pick('token');
      expect(overlay()).not.toBeNull();
      expect(host.pick()).toEqual({ mode: 'token', countdownMs: 0 });
      expect(relay.focusMainCalls).toBe(1);
      await pick('off');
      expect(overlay()).toBeNull();
      expect(states()).toEqual([
        ['token', 0],
        ['off', 0],
      ]);
    });

    it('counts down first; actions of the menu bar work until then', async () => {
      const { onlyAction } = TestBed.inject(ActionCatalogService);
      await start();
      await pick('token', 3000);
      expect(onlyAction()).toBeNull();
      vi.advanceTimersByTime(3000);
      expect(states()).toEqual([
        ['token', 3000],
        ['token', 2000],
        ['token', 1000],
        ['token', 0],
      ]);
      expect(onlyAction()).toBe('view.themeStudioPick');
      await pick('token', 2000);
      await pick('off');
      vi.advanceTimersByTime(5000);
      expect(host.pick().mode).toBe('off');
      expect(onlyAction()).toBeNull();
    });

    it('sends what was picked; Esc in the main window ends it', async () => {
      await start();
      await pick('token');
      const ref = host.overlay!;
      const items = [{ role: 'text' as const, token: BG, value: '#ffffff', mixed: false }];
      ref.instance.picked.emit({ items, selected: 0 });
      expect(last('picked')).toEqual({ type: 'picked', purpose: 'token', items, selected: 0 });
      expect(overlay()).not.toBeNull();
      await say({ type: 'editing', token: BG });
      expect(ref.instance.editing()).toBe(BG);
      ref.instance.stopped.emit();
      expect(states().at(-1)).toEqual(['off', 0]);
    });

    it('the eyedropper takes one color, then the studio has the keyboard again', async () => {
      await start();
      await pick('color');
      const before = relay.opened.length;
      const items = [{ role: 'text' as const, token: null, value: '#123456', mixed: false }];
      host.overlay!.instance.picked.emit({ items, selected: 0 });
      expect(last('picked')).toEqual({ type: 'picked', purpose: 'color', items, selected: 0 });
      expect(overlay()).toBeNull();
      expect(states().at(-1)).toEqual(['off', 0]);
      expect(relay.opened.length).toBe(before + 1);
      await pick('color');
      host.overlay!.instance.stopped.emit();
      expect(relay.opened.length).toBe(before + 2);
      // the pointer stays where one works with it
      await pick('token');
      host.overlay!.instance.stopped.emit();
      expect(relay.opened.length).toBe(before + 2);
    });

    it('the second click of a double click does not reach the app', async () => {
      await start();
      await pick('color');
      const got: string[] = [];
      const button = document.createElement('button');
      document.body.append(button);
      const types = ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick'];
      types.forEach((t) => button.addEventListener(t, () => got.push(t)));
      const press = (detail: number) =>
        types
          .slice(0, detail > 1 ? 6 : 5)
          .forEach((t) =>
            button.dispatchEvent(new MouseEvent(t, { bubbles: true, cancelable: true, detail })),
          );
      const now = vi.spyOn(performance, 'now').mockReturnValue(1000);
      host.overlay!.instance.picked.emit({ items: [], selected: 0 });
      now.mockReturnValue(1200);
      press(2);
      expect(got).toEqual([]);
      now.mockReturnValue(1700);
      press(1);
      expect(got).toEqual(types.slice(0, 5));
      now.mockRestore();
      button.remove();
    });

    it('the action opens the studio with the pointer on, then switches it', async () => {
      await host.togglePick();
      expect(relay.opened.length).toBe(1);
      await relay.studio.subscribe(() => undefined);
      expect(overlay()).toBeNull(); // the page still starts
      await draft({}, false);
      expect(overlay()).not.toBeNull();
      await host.togglePick();
      expect(overlay()).toBeNull();
      await host.togglePick();
      expect(overlay()).not.toBeNull();
    });

    it('tells a studio that comes back that the pointer is on', async () => {
      await start();
      await pick('token');
      relay.sent.toStudio.length = 0;
      await relay.studio.subscribe(() => undefined);
      expect(relay.sent.toStudio.map((m) => m.type)).toEqual(['init', 'pickState']);
    });

    it('does not start the pointer later when the studio could not open now', async () => {
      relay.openError = 'no';
      await host.togglePick();
      relay.openError = null;
      await start();
      expect(overlay()).toBeNull();
    });

    it('sends the shortcut of the keymap, but no chord', async () => {
      const keyboard = TestBed.inject(KeyboardDispatcherService);
      keyboard.setOverride('view.themeStudioPick', 'Alt+Cmd+9');
      await start();
      expect(last('init')?.pickShortcut).toBe('Alt+Cmd+9');
      relay.destroyStudio();
      keyboard.setOverride('view.themeStudioPick', 'Cmd+K Cmd+9');
      await start();
      expect(last('init')?.pickShortcut).toBeNull();
      keyboard.clearOverride('view.themeStudioPick');
    });

    it('lets a color blink without touching the draft; a change stops it', async () => {
      await start();
      const now = () => {
        TestBed.tick();
        return shown() ?? 'theme';
      };
      await say({ type: 'flash', token: BG });
      const seen = [now()];
      for (let i = 0; i < 7; i++) {
        vi.advanceTimersByTime(150);
        seen.push(now());
      }
      const pink = '#ff00d4';
      expect(seen).toEqual([pink, 'theme', pink, 'theme', pink, 'theme', 'theme', 'theme']);
      expect(host.dirty()).toBe(false);
      await say({ type: 'flash', token: BG });
      await say({ type: 'patch', tokens: { [BG]: '#010101' }, dirty: true });
      frame();
      vi.advanceTimersByTime(1000);
      expect(now()).toBe('#010101');
    });

    it('blinks in another color where the first one would not be seen', () => {
      expect(flashColor(parseColor('#0000aa'))).toBe('#ff00d4');
      expect(flashColor(parseColor('#f010c8'))).toBe('#00e5ff');
      expect(flashColor(null)).toBe('#ff00d4');
    });
  });
});
