/**
 * Local image support for sanitized previews (Markdown READMEs with `docs/screenshots/x.png`).
 *
 * Relative image URLs would resolve against the app origin and never load. They are instead
 * resolved against the previewed file's folder and loaded through the editor backend, which
 * returns size-capped, content-sniffed `data:` URLs (allowed by the `img-src` CSP).
 */

/** Loads a local image as a `data:` URL; resolves to `null` when it cannot be shown. */
export type PreviewImageLoader = (absolutePath: string) => Promise<string | null>;

const URL_SCHEME_RE = /^[a-z][a-z0-9+.-]*:/i;

/**
 * Resolves a relative image reference against the file being previewed. Returns `null` for
 * anything that is not a plain relative path (URLs with a scheme, `//host`, `#fragment`,
 * root-relative `/x`) or when no base file path is known.
 */
export function resolveLocalImagePath(
  rawSrc: string,
  baseFilePath: string | null | undefined,
): string | null {
  const src = rawSrc.trim();
  if (!baseFilePath || !src) {
    return null;
  }
  if (
    URL_SCHEME_RE.test(src) ||
    src.startsWith('/') ||
    src.startsWith('\\') ||
    src.startsWith('#')
  ) {
    return null;
  }

  let relative = src.split(/[?#]/, 1)[0] ?? '';
  try {
    relative = decodeURIComponent(relative);
  } catch {
    // Keep the raw value when it is not valid percent-encoding.
  }
  if (!relative) {
    return null;
  }

  const usesBackslash = baseFilePath.includes('\\') && !baseFilePath.includes('/');
  const base = baseFilePath.replace(/\\/g, '/');
  const lastSlash = base.lastIndexOf('/');
  if (lastSlash < 0) {
    return null;
  }

  const segments = base.slice(0, lastSlash).split('/');
  // Never climb above the root (`''` for POSIX, `C:` for Windows drives).
  const minDepth = 1;
  for (const part of relative.replace(/\\/g, '/').split('/')) {
    if (!part || part === '.') {
      continue;
    }
    if (part === '..') {
      if (segments.length > minDepth) {
        segments.pop();
      }
      continue;
    }
    segments.push(part);
  }
  const joined = segments.join('/');
  return usesBackslash ? joined.replace(/\//g, '\\') : joined;
}

interface SrcsetCandidate {
  readonly url: string;
  readonly descriptor: string;
}

function parseSingleSrcset(srcset: string): SrcsetCandidate | null {
  const candidates = srcset
    .split(',')
    .map((c) => c.trim())
    .filter((c) => c.length > 0);
  if (candidates.length !== 1) {
    return null;
  }
  const [url = '', ...rest] = (candidates[0] ?? '').split(/\s+/);
  return url ? { url, descriptor: rest.join(' ') } : null;
}

/** Resolved `data:` URLs (or `null` for unloadable images) keyed by absolute path. */
export type PreviewImageCache = Map<string, string | null>;

/**
 * Rewrites relative `<img src>` / `<picture><source srcset>` references inside an already
 * sanitized preview so they load from disk through `loader`. Synchronous for cached images
 * (no flicker while typing); elements keep their `alt` text while loading or on failure.
 */
export function hydrateLocalPreviewImages(
  container: HTMLElement,
  baseFilePath: string | null | undefined,
  loader: PreviewImageLoader | null | undefined,
  cache: PreviewImageCache,
): void {
  if (!baseFilePath || !loader) {
    return;
  }

  const apply = (path: string, onLoaded: (dataUrl: string) => void, onFailed: () => void): void => {
    const deliver = (dataUrl: string | null): void => {
      if (dataUrl && /^data:image\//i.test(dataUrl)) {
        onLoaded(dataUrl);
      } else {
        onFailed();
      }
    };
    if (cache.has(path)) {
      deliver(cache.get(path) ?? null);
      return;
    }
    void loader(path)
      .catch(() => null)
      .then((dataUrl) => {
        cache.set(path, dataUrl);
        deliver(dataUrl);
      });
  };

  for (const source of Array.from(container.querySelectorAll('picture > source[srcset]'))) {
    const srcset = source.getAttribute('srcset') ?? '';
    const single = parseSingleSrcset(srcset);
    const path = single ? resolveLocalImagePath(single.url, baseFilePath) : null;
    if (single && path) {
      source.removeAttribute('srcset');
      apply(
        path,
        (dataUrl) =>
          source.setAttribute(
            'srcset',
            single.descriptor ? `${dataUrl} ${single.descriptor}` : dataUrl,
          ),
        () => source.remove(),
      );
    } else if (
      srcset
        .split(',')
        .some((c) => resolveLocalImagePath(c.trim().split(/\s+/, 1)[0] ?? '', baseFilePath))
    ) {
      // Mixed or multi-candidate local sets cannot be hydrated; fall back to the <img>.
      source.remove();
    }
  }

  for (const img of Array.from(container.querySelectorAll('img'))) {
    const srcset = img.getAttribute('srcset');
    if (
      srcset !== null &&
      srcset
        .split(',')
        .some((c) => resolveLocalImagePath(c.trim().split(/\s+/, 1)[0] ?? '', baseFilePath))
    ) {
      img.removeAttribute('srcset');
    }
    const path = resolveLocalImagePath(img.getAttribute('src') ?? '', baseFilePath);
    if (!path) {
      continue;
    }
    // Drop the unresolved URL before the browser requests it from the app origin.
    img.removeAttribute('src');
    apply(
      path,
      (dataUrl) => img.setAttribute('src', dataUrl),
      () => undefined,
    );
  }
}
