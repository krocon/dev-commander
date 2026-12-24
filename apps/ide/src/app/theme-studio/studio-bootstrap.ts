import {
  ApplicationConfig,
  inject,
  provideAppInitializer,
  provideBrowserGlobalErrorListeners,
} from '@angular/core';
import { bootstrapApplication } from '@angular/platform-browser';
import { THEME_STUDIO_API } from '@dev-commander/ide-workbench/theme-studio-api';
import { StudioAppComponent } from '@dev-commander/ide-workbench/theme-studio-window';
import { I18nService } from '@dev-commander/ui-kit';
import { registerIpcErrorFormatter } from '../core/backend/ipc';
import { createThemeStudioApi } from '../core/backend/theme-studio.backend';

/** No settings, no themes, no workspace: this window may call nothing but its own commands. */
const studioConfig: ApplicationConfig = {
  providers: [
    provideBrowserGlobalErrorListeners(),
    { provide: THEME_STUDIO_API, useFactory: () => createThemeStudioApi('studio') },
    provideAppInitializer(async () => {
      const i18n = inject(I18nService);
      registerIpcErrorFormatter((err) => i18n.formatBackendError(err));
      await i18n.init().catch(() => undefined);
    }),
  ],
};

/** Starts the live color editor in this window instead of the app. */
export async function bootstrapStudio(doc: Document): Promise<void> {
  doc.querySelector('dc-root')?.replaceWith(doc.createElement('dc-theme-studio'));
  await bootstrapApplication(StudioAppComponent, studioConfig);
}
