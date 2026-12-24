import {
  AppearancePersistenceAdapter,
  AppearancePreferences,
  UserTheme,
  UserThemesPersistence,
} from '@dev-commander/ui-kit';
import { invokeCommand, isDesktopRuntime } from './ipc';

export function createTauriAppearancePersistence(): AppearancePersistenceAdapter {
  return {
    load: async () => {
      if (!isDesktopRuntime()) {
        return null;
      }
      return invokeCommand<AppearancePreferences>('load_appearance_settings');
    },
    save: async (prefs: AppearancePreferences) => {
      if (isDesktopRuntime()) {
        await invokeCommand<AppearancePreferences>('save_appearance_settings', { settings: prefs });
      }
    },
  };
}

/** The standalone apps show the themes saved in the IDE; only the IDE changes them. */
export function createTauriUserThemesPersistence(): UserThemesPersistence | null {
  if (!isDesktopRuntime()) {
    return null;
  }
  const readOnly = (): Promise<never> => Promise.reject(new Error('Themes are saved in the IDE'));
  return {
    load: () => invokeCommand<UserTheme[]>('load_user_themes'),
    save: readOnly,
    remove: readOnly,
  };
}
