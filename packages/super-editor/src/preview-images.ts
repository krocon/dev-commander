/**
 * Local image support for sanitized previews (Markdown READMEs with `docs/screenshots/x.png`).
 *
 * Relative image URLs would resolve against the app origin and never load. They are instead
 * resolved against the previewed file's folder and loaded through the editor backend, which
 * returns size-capped, content-sniffed `data:` URLs (allowed by the `img-src` CSP).
 */

/** Loads a local image as a `data:` URL; resolves to `null` when it cannot be shown. */
export type PreviewImageLoader = (absolutePath: string) => Promise<string | null>;

/** Payload returned when loading a local image file for the dedicated editor image viewer. */
export interface ImageAssetData {
  readonly dataUrl: string;
  readonly mime: string;
  readonly byteLen: number;
}

/** Loads a local image with metadata for the dedicated editor image viewer. */
export type ImageAssetLoader = (absolutePath: string) => Promise<ImageAssetData>;

/**
 * File extensions rendered in the visual image viewer instead of decoded as text characters.
 * `.svg` is intentionally excluded because SVG files are editable XML with a dedicated
 * Source/Split/Preview studio.
 */
export const RASTER_IMAGE_EXTENSIONS: readonly string[] = [
  'png',
  'apng',
  'webp',
  'jpg',
  'jpeg',
  'jpe',
  'jfif',
  'pjpeg',
  'pjp',
  'gif',
  'bmp',
  'dib',
  'ico',
  'cur',
  'avif',
  'tif',
  'tiff',
  'heic',
  'heif',
  'jxl',
];

const RASTER_IMAGE_EXT_SET = new Set<string>(RASTER_IMAGE_EXTENSIONS);

/**
 * File extensions for non-displayable binary files (video, audio, archives, executables,
 * binary documents, fonts, 3D/design files, databases, ML model weights) that must not be
 * opened or displayed as raw text in the editor.
 *
 * Intentionally excludes raster images (handled by the dedicated image viewer), `.svg`
 * (editable XML with preview studio), and TypeScript extensions (`.ts`, `.mts`, `.cts`).
 */
export const UNSUPPORTED_BINARY_EXTENSIONS: readonly string[] = [
  // Video (excluding .ts/.mts/.cts which are TypeScript source files)
  'mp4',
  'm4v',
  'webm',
  'mkv',
  'mov',
  'avi',
  'wmv',
  'flv',
  'f4v',
  'ogv',
  'mpeg',
  'mpg',
  'mpe',
  '3gp',
  '3g2',
  'vob',
  'm2ts',
  'mxf',
  'rm',
  'rmvb',
  'asf',
  'divx',
  'hevc',
  'h264',
  'h265',
  // Audio
  'mp3',
  'wav',
  'flac',
  'ogg',
  'oga',
  'aac',
  'm4a',
  'opus',
  'wma',
  'aiff',
  'aif',
  'aifc',
  'mid',
  'midi',
  'amr',
  'ac3',
  'dts',
  'caf',
  'alac',
  'ape',
  'wv',
  'mka',
  // Archives & disk images
  'zip',
  'tar',
  'gz',
  'gzip',
  'tgz',
  'bz2',
  'tbz2',
  'xz',
  'txz',
  '7z',
  'rar',
  'zst',
  'zstd',
  'lz4',
  'lzma',
  'br',
  'cab',
  'jar',
  'war',
  'ear',
  'asar',
  'dmg',
  'iso',
  'img',
  'vhd',
  'vhdx',
  'vmdk',
  'qcow2',
  'deb',
  'rpm',
  'apk',
  'aab',
  'ipa',
  'pkg',
  'msi',
  'msp',
  'crx',
  'xpi',
  'vsix',
  'nupkg',
  'whl',
  'egg',
  'gem',
  // Executables, native libraries, object files & bytecode
  'exe',
  'dll',
  'so',
  'dylib',
  'o',
  'obj',
  'a',
  'lib',
  'bin',
  'dat',
  'wasm',
  'class',
  'pyc',
  'pyo',
  'pyd',
  'rlib',
  'rmeta',
  'pdb',
  'node',
  'appimage',
  'elf',
  'com',
  'sys',
  'drv',
  'ko',
  'dex',
  'odex',
  'vdex',
  'beam',
  'luac',
  'elc',
  'bc',
  'pch',
  'gch',
  'suo',
  'icns',
  // Binary documents, fonts, 3D/design files, databases & ML model weights
  'pdf',
  'doc',
  'docx',
  'xls',
  'xlsx',
  'xlsb',
  'ppt',
  'pptx',
  'odt',
  'ods',
  'odp',
  'pages',
  'numbers',
  'key',
  'epub',
  'mobi',
  'ttf',
  'otf',
  'woff',
  'woff2',
  'eot',
  'glb',
  'fbx',
  'blend',
  'stl',
  '3ds',
  'dae',
  'usd',
  'usdz',
  'psd',
  'psb',
  'ai',
  'eps',
  'sketch',
  'fig',
  'xd',
  'xcf',
  'indd',
  'sqlite',
  'sqlite3',
  'db',
  'db-wal',
  'db-shm',
  'mdb',
  'accdb',
  'ldb',
  'sst',
  'parquet',
  'arrow',
  'feather',
  'orc',
  'avro',
  'h5',
  'hdf5',
  'npy',
  'npz',
  'onnx',
  'pt',
  'pth',
  'safetensors',
  'gguf',
  'ggml',
  'ckpt',
  'pkl',
  'pickle',
  'pb',
  'tflite',
  'coreml',
  'mlmodel',
];

const UNSUPPORTED_BINARY_EXT_SET = new Set<string>(UNSUPPORTED_BINARY_EXTENSIONS);

const VIDEO_EXT_SET = new Set<string>([
  'mp4',
  'm4v',
  'webm',
  'mkv',
  'mov',
  'avi',
  'wmv',
  'flv',
  'f4v',
  'ogv',
  'mpeg',
  'mpg',
  'mpe',
  '3gp',
  '3g2',
  'vob',
  'm2ts',
  'mxf',
  'rm',
  'rmvb',
  'asf',
  'divx',
  'hevc',
  'h264',
  'h265',
]);

const AUDIO_EXT_SET = new Set<string>([
  'mp3',
  'wav',
  'flac',
  'ogg',
  'oga',
  'aac',
  'm4a',
  'opus',
  'wma',
  'aiff',
  'aif',
  'aifc',
  'mid',
  'midi',
  'amr',
  'ac3',
  'dts',
  'caf',
  'alac',
  'ape',
  'wv',
  'mka',
]);

const ARCHIVE_EXT_SET = new Set<string>([
  'zip',
  'tar',
  'gz',
  'gzip',
  'tgz',
  'bz2',
  'tbz2',
  'xz',
  'txz',
  '7z',
  'rar',
  'zst',
  'zstd',
  'lz4',
  'lzma',
  'br',
  'cab',
  'jar',
  'war',
  'ear',
  'asar',
  'dmg',
  'iso',
  'img',
  'vhd',
  'vhdx',
  'vmdk',
  'qcow2',
  'deb',
  'rpm',
  'apk',
  'aab',
  'ipa',
  'pkg',
  'msi',
  'msp',
  'crx',
  'xpi',
  'vsix',
  'nupkg',
  'whl',
  'egg',
  'gem',
]);

const DOCUMENT_EXT_SET = new Set<string>([
  'pdf',
  'doc',
  'docx',
  'xls',
  'xlsx',
  'xlsb',
  'ppt',
  'pptx',
  'odt',
  'ods',
  'odp',
  'pages',
  'numbers',
  'key',
  'epub',
  'mobi',
]);

const FONT_EXT_SET = new Set<string>(['ttf', 'otf', 'woff', 'woff2', 'eot']);

const DATABASE_EXT_SET = new Set<string>([
  'sqlite',
  'sqlite3',
  'db',
  'db-wal',
  'db-shm',
  'mdb',
  'accdb',
  'ldb',
  'sst',
  'parquet',
  'arrow',
  'feather',
  'orc',
  'avro',
]);

function extractLowerExtension(pathOrName: string | null | undefined): string {
  if (!pathOrName) {
    return '';
  }
  const clean = pathOrName.trim().split(/[?#]/, 1)[0] ?? '';
  const base = clean.replace(/\\/g, '/').split('/').pop() ?? '';
  const dotIdx = base.lastIndexOf('.');
  if (dotIdx <= 0 || dotIdx === base.length - 1) {
    return '';
  }
  return base.slice(dotIdx + 1).toLowerCase();
}

/** Returns `true` when `pathOrName` ends with a recognized raster/binary image extension. */
export function isRasterImagePath(pathOrName: string | null | undefined): boolean {
  const ext = extractLowerExtension(pathOrName);
  return ext !== '' && RASTER_IMAGE_EXT_SET.has(ext);
}

/**
 * Returns `true` when `pathOrName` ends with a recognized non-displayable binary extension
 * (such as `.webm`, `.mp4`, `.mov`, `.zip`, `.pdf`, `.wasm`, `.sqlite`).
 * Raster images return `false` because they open in the dedicated visual image viewer.
 */
export function isUnsupportedBinaryPath(pathOrName: string | null | undefined): boolean {
  const ext = extractLowerExtension(pathOrName);
  if (!ext || RASTER_IMAGE_EXT_SET.has(ext)) {
    return false;
  }
  return UNSUPPORTED_BINARY_EXT_SET.has(ext);
}

/** Returns a concise human-readable category label for an unsupported binary file. */
export function binaryFileCategoryLabel(pathOrName: string | null | undefined): string {
  const ext = extractLowerExtension(pathOrName);
  if (!ext) {
    return 'Binary File';
  }
  const upper = ext.toUpperCase();
  if (VIDEO_EXT_SET.has(ext)) {
    return `${upper} Video`;
  }
  if (AUDIO_EXT_SET.has(ext)) {
    return `${upper} Audio`;
  }
  if (ARCHIVE_EXT_SET.has(ext)) {
    return `${upper} Archive`;
  }
  if (DOCUMENT_EXT_SET.has(ext)) {
    return `${upper} Document`;
  }
  if (FONT_EXT_SET.has(ext)) {
    return `${upper} Font`;
  }
  if (DATABASE_EXT_SET.has(ext)) {
    return `${upper} Database`;
  }
  return `${upper} Binary`;
}

/** Extracts a readable error message from Error instances, strings, or serialized Tauri DcError objects. */
export function extractBinaryErrorMessage(err: unknown): string {
  if (err instanceof Error) {
    return err.message;
  }
  if (typeof err === 'string') {
    return err;
  }
  if (typeof err === 'object' && err !== null && 'message' in err) {
    const msg = (err as { readonly message?: unknown }).message;
    if (typeof msg === 'string') {
      return msg;
    }
  }
  return String(err ?? '');
}

/** Returns `true` when `err` represents a backend refusal to open a non-displayable binary file. */
export function isUnsupportedBinaryError(err: unknown): boolean {
  return /cannot be displayed in the editor/i.test(extractBinaryErrorMessage(err));
}

/** Returns a short human-readable format label (e.g. `PNG`, `WebP`, `JPEG`, `GIF`, `AVIF`). */
export function imageFormatLabel(
  pathOrName: string | null | undefined,
  mime?: string | null,
): string {
  const m = (mime ?? '').toLowerCase();
  if (m === 'image/png' || m === 'image/apng') return 'PNG';
  if (m === 'image/webp') return 'WebP';
  if (m === 'image/jpeg') return 'JPEG';
  if (m === 'image/gif') return 'GIF';
  if (m === 'image/bmp') return 'BMP';
  if (m === 'image/x-icon' || m === 'image/vnd.microsoft.icon') return 'ICO';
  if (m === 'image/avif') return 'AVIF';
  if (m === 'image/tiff') return 'TIFF';
  if (m === 'image/heic') return 'HEIC';
  if (m === 'image/heif') return 'HEIF';
  if (m === 'image/jxl') return 'JPEG XL';
  if (m === 'image/svg+xml') return 'SVG';

  const clean = (pathOrName ?? '').trim().split(/[?#]/, 1)[0] ?? '';
  const base = clean.replace(/\\/g, '/').split('/').pop() ?? '';
  const dotIdx = base.lastIndexOf('.');
  const ext = dotIdx > 0 ? base.slice(dotIdx + 1).toLowerCase() : '';
  switch (ext) {
    case 'png':
      return 'PNG';
    case 'apng':
      return 'APNG';
    case 'webp':
      return 'WebP';
    case 'jpg':
    case 'jpeg':
    case 'jpe':
    case 'jfif':
    case 'pjpeg':
    case 'pjp':
      return 'JPEG';
    case 'gif':
      return 'GIF';
    case 'bmp':
    case 'dib':
      return 'BMP';
    case 'ico':
      return 'ICO';
    case 'cur':
      return 'CUR';
    case 'avif':
      return 'AVIF';
    case 'tif':
    case 'tiff':
      return 'TIFF';
    case 'heic':
      return 'HEIC';
    case 'heif':
      return 'HEIF';
    case 'jxl':
      return 'JPEG XL';
    default:
      return ext ? ext.toUpperCase() : 'Image';
  }
}

/** Formats a byte count cleanly for image metadata displays (e.g. `512 B`, `14.2 KB`, `2.45 MB`). */
export function formatImageByteSize(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes) || bytes < 0) {
    return '';
  }
  if (bytes < 1024) {
    return `${Math.round(bytes)} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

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
