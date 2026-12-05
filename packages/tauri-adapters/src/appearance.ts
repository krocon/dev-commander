import { AppearancePersistenceAdapter, AppearancePreferences } from '@dev-commander/ui-kit';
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
