import { InjectionToken } from '@angular/core';
import { createLazyBackendProxy } from '@dev-commander/ui-kit';
import type { EditorBackendApi } from './editor-backend.models';

export const EDITOR_BACKEND_API = new InjectionToken<EditorBackendApi>('DC_EDITOR_BACKEND_API', {
  providedIn: 'root',
  factory: () =>
    createLazyBackendProxy<EditorBackendApi>(
      () =>
        import('./in-memory/in-memory-editor.backend').then((m) => new m.InMemoryEditorBackend()),
      { readPreviewImage: undefined },
    ),
});
