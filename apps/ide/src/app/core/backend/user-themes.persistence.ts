import { UserTheme, UserThemesPersistence } from '@dev-commander/ui-kit';
import { invokeCommand, isDesktopRuntime } from './ipc';

/** `null` in the browser: `UserThemesService` then keeps the themes in localStorage. */
export function createUserThemesPersistence(): UserThemesPersistence | null {
  if (!isDesktopRuntime()) {
    return null;
  }
  return {
    load: () => invokeCommand<UserTheme[]>('load_user_themes'),
    save: (draft) => invokeCommand<UserTheme>('save_user_theme', { theme: draft }),
    remove: (id) => invokeCommand<void>('delete_user_theme', { id }),
  };
}
