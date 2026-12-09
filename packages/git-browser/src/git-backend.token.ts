import { InjectionToken } from '@angular/core';
import { createLazyBackendProxy } from '@dev-commander/ui-kit';
import type { GitBackendApi } from './git-backend.api';

export const GIT_BACKEND_API = new InjectionToken<GitBackendApi>('DC_GIT_BACKEND_API', {
  providedIn: 'root',
  factory: () =>
    createLazyBackendProxy<GitBackendApi>(
      () => import('./git-backend.in-memory').then((m) => new m.InMemoryGitBackend()),
      { isDesktopLive: false },
    ),
});
