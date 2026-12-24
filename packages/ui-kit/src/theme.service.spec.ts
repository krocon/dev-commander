import { TestBed } from '@angular/core/testing';
import { APPEARANCE_PERSISTENCE, AppearancePreferences, ThemeService } from './theme.service';
import { UserTheme, UserThemeDraft } from './theme/user-theme';
import { USER_THEMES_PERSISTENCE, UserThemesService } from './theme/user-themes.service';
import { THEMES_CSS } from './testing/themes-css';

const root = document.documentElement;

const mine: UserTheme = {
  id: 'user-mine',
  name: 'Mine',
  baseThemeId: 'darcula',
  baseSchemeId: 'nord',
  tokens: { '--dc-accent': '#ff0000', '--ed-bg': '#101010', '--dc-success': '#00ff00' },
};

const draft = (name: string): UserThemeDraft => ({ ...mine, id: null, name });
const computed = (token: string): string => getComputedStyle(root).getPropertyValue(token).trim();

describe('ThemeService with saved themes', () => {
  let sheet: HTMLStyleElement;

  beforeEach(() => {
    localStorage.clear();
    sheet = document.createElement('style');
    sheet.textContent = THEMES_CSS;
    document.head.appendChild(sheet);
  });

  afterEach(() => {
    sheet.remove();
    document.getElementById('dc-user-theme')?.remove();
    root.removeAttribute('data-dc-user-theme');
    root.removeAttribute('style');
  });

  async function setup(
    themes: readonly UserTheme[] | Error = [mine],
    prefs: Partial<AppearancePreferences> = {},
  ): Promise<ThemeService> {
    TestBed.configureTestingModule({
      providers: [
        {
          provide: USER_THEMES_PERSISTENCE,
          useValue: {
            load: async () => {
              if (themes instanceof Error) {
                throw themes;
              }
              return themes;
            },
            save: async () => mine,
            remove: async () => undefined,
          },
        },
        {
          provide: APPEARANCE_PERSISTENCE,
          useValue: { load: async () => prefs, save: async () => undefined },
        },
      ],
    });
    const service = TestBed.inject(ThemeService);
    await service.hydrationComplete;
    TestBed.tick();
    return service;
  }

  it('keeps the chosen theme in the settings when the saved ones cannot be read', async () => {
    const service = await setup(new Error('disk'), { ideThemeId: 'user-mine' });
    expect(service.preferences().ideThemeId).toBe('user-mine');
    expect(service.activeIdeTheme().id).toBe('islands-light');
    expect(root.getAttribute('data-dc-theme')).toBe('islands-light');
  });

  it('keeps the chosen theme until the saved ones are read, then shows it over its base', async () => {
    const service = await setup([mine], { ideThemeId: 'user-mine' });
    expect(service.ideThemeId()).toBe('user-mine');
    expect(service.activeIdeTheme()).toMatchObject({
      name: 'Mine',
      mode: 'dark',
      accent: '#ff0000',
      editorBg: '#101010',
    });
    expect(service.themes().at(-1)?.id).toBe('user-mine');
    expect(root.getAttribute('data-dc-theme')).toBe('darcula');
    expect(root.getAttribute('data-ed-scheme')).toBe('nord');
    expect(root.getAttribute('data-dc-theme-mode')).toBe('dark');
    expect(computed('--dc-accent')).toBe('#ff0000');
    expect(computed('--ed-bg')).toBe('#101010');
  });

  it('falls back to the default for a theme that is not on this computer', async () => {
    const service = await setup([], { ideThemeId: 'user-gone', editorSchemeId: 'user-gone' });
    expect(service.ideThemeId()).toBe('islands-light');
    expect(service.preferences().ideThemeId).toBe('islands-light');
    expect(root.hasAttribute('data-dc-user-theme')).toBe(false);
  });

  it('mixes a saved theme with a built-in editor scheme', async () => {
    const service = await setup();
    service.setIdeTheme('user-mine', { linkEditor: false });
    service.setEditorScheme('dracula');
    TestBed.tick();
    expect(root.getAttribute('data-ed-scheme')).toBe('dracula');
    expect(computed('--dc-accent')).toBe('#ff0000');
    expect(computed('--ed-bg')).not.toBe('#101010');
    service.setIdeTheme('islands-light');
    service.setEditorScheme('user-mine');
    TestBed.tick();
    expect(root.getAttribute('data-dc-theme')).toBe('islands-light');
    expect(computed('--dc-accent')).not.toBe('#ff0000');
    expect(computed('--ed-bg')).toBe('#101010');
  });

  it('previews over colors written onto <html>, and takes everything back', async () => {
    const service = await setup();
    root.style.setProperty('--ed-bg', '#abcdef');
    const look = root.getAttribute('data-dc-look');
    service.preview({ ...mine, tokens: { '--ed-bg': '#222222', '--dc-text': 'url(x)' } });
    TestBed.tick();
    expect(computed('--ed-bg')).toBe('#222222');
    expect(document.getElementById('dc-user-theme')?.textContent).not.toContain('url');
    expect(root.getAttribute('data-dc-look')).not.toBe(look);
    expect(service.ideThemeId()).toBe('islands-light');
    expect(localStorage.getItem('dev-commander.appearance.v2')).not.toContain('user-mine');
    service.preview(null);
    TestBed.tick();
    expect(computed('--ed-bg')).toBe('#abcdef');
    expect(root.getAttribute('data-dc-theme')).toBe('islands-light');
    expect(root.hasAttribute('data-dc-user-theme')).toBe(false);
  });

  // jsdom ignores specificity between `!important` rules: the preview is checked in Playwright
  it('lets the color vision setting win over a saved theme', async () => {
    const service = await setup();
    service.setIdeTheme('user-mine');
    service.setColorVisionDeficiency(true);
    TestBed.tick();
    expect(computed('--dc-success')).toBe('#0072b2');
    service.setColorVisionDeficiency(false);
    TestBed.tick();
    expect(computed('--dc-success')).toBe('#00ff00');
  });
});

describe('UserThemesService in the browser', () => {
  beforeEach(() => localStorage.clear());

  it('saves, renames, removes, and keeps names and ids apart', async () => {
    const service = TestBed.inject(UserThemesService);
    await service.ready;
    const a = await service.save(draft('Darcula'));
    expect([a.name, a.id]).toEqual(['Darcula (2)', 'user-darcula']);
    const b = await service.save(draft('Darcula'));
    expect([b.name, b.id]).toEqual(['Darcula (3)', 'user-darcula-2']);
    const renamed = await service.save({ ...a, name: 'Night' });
    expect(renamed.id).toBe(a.id);
    expect(service.themes().map((theme) => theme.name)).toEqual(['Night', 'Darcula (3)']);
    await service.remove(a.id);
    await service.reload();
    expect(service.themes().map((theme) => theme.id)).toEqual(['user-darcula-2']);
  });

  it('starts empty when the storage is damaged', async () => {
    localStorage.setItem('dev-commander.user-themes.v1', '{oops');
    const service = TestBed.inject(UserThemesService);
    await service.ready;
    expect(service.themes()).toEqual([]);
  });
});
