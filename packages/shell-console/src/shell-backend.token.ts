import { InjectionToken } from '@angular/core';
import { createLazyBackendProxy } from '@dev-commander/ui-kit';
import type { ShellBackendApi } from './shell-backend.api';

export const SHELL_BACKEND_API = new InjectionToken<ShellBackendApi>('DC_SHELL_BACKEND_API', {
  providedIn: 'root',
  factory: () =>
    createLazyBackendProxy<ShellBackendApi>(() =>
      import('./shell-backend.in-memory').then((m) => new m.InMemoryShellBackend()),
    ),
});
