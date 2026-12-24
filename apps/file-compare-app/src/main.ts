import { inject, provideAppInitializer, provideBrowserGlobalErrorListeners } from '@angular/core';
import { bootstrapApplication } from '@angular/platform-browser';
import { DIFF_BACKEND_API } from '@dev-commander/file-compare';
import {
  createTauriAppearancePersistence,
  createTauriUserThemesPersistence,
} from '@dev-commander/tauri-adapters/appearance';
import { createDiffBackend } from '@dev-commander/tauri-adapters/diff';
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
    { provide: DIFF_BACKEND_API, useFactory: createDiffBackend },
  ],
}).catch((err) => console.error(err));
