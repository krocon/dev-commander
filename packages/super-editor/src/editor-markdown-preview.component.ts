import { Component, computed, input } from '@angular/core';
import type { PreviewImageLoader } from './preview-images';
import { DcSafeHtmlDirective } from './safe-html.directive';
import { renderMarkdownGfm } from './structured-modes';

@Component({
  selector: 'dc-editor-markdown-preview',
  imports: [DcSafeHtmlDirective],
  host: { style: 'display: contents' },
  template: `
    <article
      class="se-md-preview-pane"
      aria-label="Markdown live preview"
      [dcSafeHtml]="previewHtml()"
      [dcSafeHtmlBasePath]="basePath()"
      [dcSafeHtmlImageLoader]="imageLoader()"
    ></article>
  `,
  styles: `
    .se-md-preview-pane {
      flex: 1 1 auto;
      min-width: 0;
      min-height: 0;
      overflow: auto;
      scrollbar-width: thin;
      scrollbar-color: var(--dc-scrollbar-thumb) transparent;
      padding: 20px 28px 36px;
      background: var(--ed-bg);
      color: var(--ed-text);
      font: 14px/1.65 var(--dc-font-ui);
    }
  `,
})
export class EditorMarkdownPreviewComponent {
  readonly source = input.required<string>();
  readonly basePath = input<string | null>(null);
  readonly imageLoader = input<PreviewImageLoader | null>(null);

  readonly previewHtml = computed(() => renderMarkdownGfm(this.source()).html);
}
