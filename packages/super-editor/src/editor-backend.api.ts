import { InjectionToken } from '@angular/core';
import type { EditorBackendApi } from './editor-backend.models';
import { InMemoryEditorBackend } from './in-memory/in-memory-editor.backend';

export * from './editor-backend.models';
export { highlightLineInMemory } from './in-memory/in-memory-syntax.helper';
export { InMemoryEditorBackend } from './in-memory/in-memory-editor.backend';

export const EDITOR_BACKEND_API = new InjectionToken<EditorBackendApi>('DC_EDITOR_BACKEND_API', {
  providedIn: 'root',
  factory: () => new InMemoryEditorBackend(),
});
