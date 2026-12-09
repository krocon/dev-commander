import { InjectionToken } from '@angular/core';
import type { DiffBackendApi } from './diff-backend.api';

export const DIFF_BACKEND_API = new InjectionToken<DiffBackendApi>('DC_DIFF_BACKEND_API');
