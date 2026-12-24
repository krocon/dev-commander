import { TestBed } from '@angular/core/testing';
import { ThemeService, UserTheme, UserThemesService } from '@dev-commander/ui-kit';
import { UserThemesManagerComponent } from './pages/user-themes-manager.component';
import { SettingsStoreService } from './settings-store.service';
import { withUserTheme, withoutUserTheme } from './settings-user-theme.helper';
import { ColorTokenStyleOverride, createDefaultIdeSettings } from './settings.models';

const theme: UserTheme = {
  id: 'user-mine',
  name: 'Mine',
  baseThemeId: 'darcula',
  baseSchemeId: 'nord',
  tokens: { '--dc-accent': '#ff0000', '--syn-keyword': '#00ff00', '--dc-vcs-added': '#0000ff' },
};

const style = (change: Partial<ColorTokenStyleOverride>): ColorTokenStyleOverride => ({
  foreground: null,
  background: null,
  bold: false,
  italic: false,
  underwaved: false,
  errorStripe: null,
  ...change,
});

describe('settings with a saved theme', () => {
  beforeEach(() => localStorage.clear());

  it('lets the theme show its colors, and keeps styles, named schemes, and other file colors', () => {
    const defaults = createDefaultIdeSettings();
    const named = {
      name: 'Named',
      baseSchemeId: 'nord',
      tokenOverrides: { 'lang.keyword': style({ foreground: '#111111' }) },
    };
    const doc = withUserTheme(
      {
        ...defaults,
        colorSchemeOverrides: {
          ...defaults.colorSchemeOverrides,
          activeSchemeName: 'Named',
          customSchemes: { Named: named },
          tokenOverrides: {
            'lang.keyword': style({ foreground: '#111111', bold: true }),
            'lang.function': style({ foreground: '#222222' }),
            'general.todo': style({ foreground: '#333333' }),
          },
        },
        versionControl: {
          ...defaults.versionControl,
          fileStatusColors: { added: '#444444', modified: '#555555' },
        },
      },
      { ...theme, tokens: { ...theme.tokens, '--syn-function': '#010101' } },
      new Set(['--dc-vcs-added']),
    );
    expect(doc.appearance).toMatchObject({
      ideThemeId: 'user-mine',
      editorSchemeId: 'user-mine',
      linkEditorToIdeTheme: true,
      syncWithOs: false,
    });
    expect(doc.colorSchemeOverrides).toEqual({
      activeSchemeName: 'Mine (Default)',
      baseSchemeId: 'user-mine',
      customSchemes: { Named: named },
      tokenOverrides: {
        'lang.keyword': style({ bold: true }),
        'general.todo': style({ foreground: '#333333' }),
      },
    });
    expect(doc.versionControl.fileStatusColors).toEqual({ modified: '#555555' });
  });

  it('goes back to the built-in themes under a deleted one', () => {
    const defaults = createDefaultIdeSettings();
    const used = withUserTheme(defaults, theme, new Set());
    const doc = withoutUserTheme(
      {
        ...used,
        colorSchemeOverrides: {
          ...used.colorSchemeOverrides,
          customSchemes: { A: { name: 'A', baseSchemeId: 'user-mine', tokenOverrides: {} } },
        },
      },
      theme,
    );
    expect(doc.appearance).toMatchObject({
      ideThemeId: 'darcula',
      editorSchemeId: 'nord',
      linkEditorToIdeTheme: false,
    });
    expect(doc.colorSchemeOverrides.customSchemes['A'].baseSchemeId).toBe('nord');
    expect(JSON.stringify(doc)).not.toContain('user-mine');
    const other = { ...defaults, appearance: { ...defaults.appearance, ideThemeId: 'dracula' } };
    expect(withoutUserTheme(other, theme).appearance).toEqual(other.appearance);
  });

  it('keeps such a change when the settings are cancelled, and drops the rest', async () => {
    const store = TestBed.inject(SettingsStoreService);
    await store.hydrationComplete;
    const saved = await TestBed.inject(UserThemesService).save({ ...theme, id: null });
    store.beginEdit();
    store.patchAppearance({ compactMode: true });
    store.commitNow((doc) => withUserTheme(doc, saved, new Set()));
    expect(store.draft().appearance).toMatchObject({ ideThemeId: saved.id, compactMode: true });
    store.cancel();
    expect(store.committed().appearance).toMatchObject({
      ideThemeId: saved.id,
      compactMode: false,
    });
    const service = TestBed.inject(ThemeService);
    expect(service.ideThemeId()).toBe(saved.id);
    expect(service.compactMode()).toBe(false);
  });

  it('renames and deletes in the settings, after a question', async () => {
    const store = TestBed.inject(SettingsStoreService);
    await store.hydrationComplete;
    const themes = TestBed.inject(UserThemesService);
    const saved = await themes.save({ ...theme, id: null });
    store.commitNow((doc) => withUserTheme(doc, saved, new Set()));
    const fixture = TestBed.createComponent(UserThemesManagerComponent);
    const host: HTMLElement = fixture.nativeElement;
    const click = async (text: string): Promise<void> => {
      const button = [...host.querySelectorAll('button')].find(
        (item) => item.textContent?.trim() === text,
      );
      expect(button, text).toBeTruthy();
      button?.click();
      await fixture.whenStable();
    };
    await fixture.whenStable();
    expect(host.textContent).toContain('Based on Darcula');

    await click('Rename');
    const input = host.querySelector('input');
    input!.value = 'Darcula';
    input!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }));
    await vi.waitFor(() => expect(themes.themes()[0].name).toBe('Darcula (2)'));
    await fixture.whenStable();
    expect(host.querySelector('.title')?.textContent).toBe('Darcula (2)');

    await click('Delete');
    expect(host.textContent).toContain('Delete "Darcula (2)"?');
    await click('Cancel');
    expect(themes.themes()).toHaveLength(1);
    await click('Delete');
    await click('Delete');
    await vi.waitFor(() => expect(themes.themes()).toHaveLength(0));
    expect(store.committed().appearance.ideThemeId).toBe('darcula');
    expect(TestBed.inject(ThemeService).editorSchemeId()).toBe('nord');
  });
});
