import { provideBrowserGlobalErrorListeners } from '@angular/core';
import { bootstrapApplication } from '@angular/platform-browser';
import { EDITOR_BACKEND_API } from '@dev-commander/super-editor/token';
import { createTauriAppearancePersistence } from '@dev-commander/tauri-adapters/appearance';
import { createEditorBackend } from '@dev-commander/tauri-adapters/editor';
import { APPEARANCE_PERSISTENCE } from '@dev-commander/ui-kit';
import { App } from './app/app';

bootstrapApplication(App, {
  providers: [
    provideBrowserGlobalErrorListeners(),
    { provide: APPEARANCE_PERSISTENCE, useFactory: createTauriAppearancePersistence },
    { provide: EDITOR_BACKEND_API, useFactory: createEditorBackend },
  ],
}).catch((err) => console.error(err));
