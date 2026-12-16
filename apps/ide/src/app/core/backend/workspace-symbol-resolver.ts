import type { FileTextReader } from '@dev-commander/super-editor/core';
import type { IdeBackendApi } from './ide-backend.api';

interface CachedFileEntry {
  readonly text: string | null;
  readonly expiresAtMs: number;
}

const CACHE_TTL_MS = 2000;
const MAX_CACHE_ENTRIES = 64;

/**
 * Creates a short-lived cached `FileTextReader` backed by `IdeBackendApi.readTextFileSafe` so
 * cross-file symbol resolution (imports, Angular pipes/components, `readonly tr = tr;`) works
 * instantaneously on desktop even when no external LSP server is installed.
 */
export function createWorkspaceFileReader(ideBackend: IdeBackendApi | null): FileTextReader {
  const cache = new Map<string, CachedFileEntry>();

  return async (path: string): Promise<string | null> => {
    if (!ideBackend || !path || !ideBackend.isDesktop) {
      return null;
    }
    const key = path.replace(/\\/g, '/');
    const now = Date.now();
    const cached = cache.get(key);
    if (cached && cached.expiresAtMs > now) {
      return cached.text;
    }
    try {
      const res = await ideBackend.readTextFileSafe(path);
      const text = res.isBinary ? null : res.content;
      if (cache.size >= MAX_CACHE_ENTRIES) {
        const oldestKey = cache.keys().next().value;
        if (oldestKey !== undefined) {
          cache.delete(oldestKey);
        }
      }
      cache.set(key, { text, expiresAtMs: now + CACHE_TTL_MS });
      return text;
    } catch {
      cache.set(key, { text: null, expiresAtMs: now + CACHE_TTL_MS });
      return null;
    }
  };
}
