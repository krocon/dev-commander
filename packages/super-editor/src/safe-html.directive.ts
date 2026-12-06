import { Directive, ElementRef, effect, inject, input } from '@angular/core';
import { hydrateLocalPreviewImages, PreviewImageCache, PreviewImageLoader } from './preview-images';
import { mountSanitizedHtml } from './safe-html';

/**
 * Mounts untrusted HTML (e.g. rendered Markdown with embedded HTML fragments) through the
 * Super-Editor allowlist sanitizer instead of `[innerHTML]`, so every preview shares one policy.
 *
 * With `dcSafeHtmlBasePath` + `dcSafeHtmlImageLoader`, relative image references are resolved
 * against the previewed file and loaded from disk through the backend.
 */
@Directive({
  selector: '[dcSafeHtml]',
})
export class DcSafeHtmlDirective {
  readonly dcSafeHtml = input.required<string>();
  /** Absolute path of the file being previewed; base for relative image references. */
  readonly dcSafeHtmlBasePath = input<string | null>(null);
  readonly dcSafeHtmlImageLoader = input<PreviewImageLoader | null>(null);

  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  private imageCache: PreviewImageCache = new Map();
  private imageCacheBase: string | null = null;

  constructor() {
    effect(() => {
      const basePath = this.dcSafeHtmlBasePath();
      if (basePath !== this.imageCacheBase) {
        this.imageCacheBase = basePath;
        this.imageCache = new Map();
      }
      mountSanitizedHtml(this.host.nativeElement, this.dcSafeHtml());
      hydrateLocalPreviewImages(
        this.host.nativeElement,
        basePath,
        this.dcSafeHtmlImageLoader(),
        this.imageCache,
      );
    });
  }
}
