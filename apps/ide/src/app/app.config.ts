import { ApplicationConfig, inject, provideBrowserGlobalErrorListeners } from '@angular/core';
import {
  APPEARANCE_PERSISTENCE,
  AppearancePersistenceAdapter,
  LAYOUT_PERSISTENCE,
  LayoutPersistenceAdapter,
} from '@dev-commander/ui-kit';
import { IdeBackendApi } from './core/backend/ide-backend.api';

export const appConfig: ApplicationConfig = {
  providers: [
    provideBrowserGlobalErrorListeners(),
    {
      provide: APPEARANCE_PERSISTENCE,
      useFactory: (): AppearancePersistenceAdapter => {
        const api = inject(IdeBackendApi);
        return {
          load: async () => (api.isDesktop ? api.loadAppearanceSettings() : null),
          save: async (prefs) => {
            if (api.isDesktop) {
              await api.saveAppearanceSettings(prefs);
            }
          },
        };
      },
    },
    {
      provide: LAYOUT_PERSISTENCE,
      useFactory: (): LayoutPersistenceAdapter => {
        const api = inject(IdeBackendApi);
        return {
          load: async () => (api.isDesktop ? api.loadWorkspaceLayout() : null),
          save: async (layout) => {
            if (api.isDesktop) {
              await api.saveWorkspaceLayout(layout);
            }
          },
        };
      },
    },
  ],
};
