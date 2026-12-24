import { inject, provideAppInitializer, provideBrowserGlobalErrorListeners } from '@angular/core';
import { bootstrapApplication } from '@angular/platform-browser';
import { EDITOR_BACKEND_API } from '@dev-commander/super-editor/token';
import {
  createTauriAppearancePersistence,
  createTauriUserThemesPersistence,
} from '@dev-commander/tauri-adapters/appearance';
import { createEditorBackend } from '@dev-commander/tauri-adapters/editor';
import {
  APPEARANCE_PERSISTENCE,
  I18nService,
  USER_THEMES_PERSISTENCE,
} from '@dev-commander/ui-kit';
import { App } from './app/app';

bootstrapApplication(App, {
  providers: [
    provideBrowserGlobalErrorListeners(),
    provideAppInitializer(() =>
      inject(I18nService)
        .init()
        .catch(() => undefined),
    ),
    { provide: APPEARANCE_PERSISTENCE, useFactory: createTauriAppearancePersistence },
    { provide: USER_THEMES_PERSISTENCE, useFactory: createTauriUserThemesPersistence },
    { provide: EDITOR_BACKEND_API, useFactory: createEditorBackend },
  ],
}).catch((err) => console.error(err));
