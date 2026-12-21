import { Component, ElementRef, computed, effect, inject, input, viewChild } from '@angular/core';
import { I18nService } from '@dev-commander/ui-kit';
import { DcSafeHtmlDirective } from '../safe-html.directive';
import { renderMarkdownGfm } from '../structured-html-markdown.helper';
import {
  AnsiSegment,
  buildSafeRasterDataUri,
  mountSanitizedSvg,
  parseAnsiSegments,
} from './notebook-ansi.helper';
import { NotebookOutputDto } from './notebook.models';

type RenderMode =
  | {
      readonly type: 'stream';
      readonly streamName: string;
      readonly segments: readonly AnsiSegment[];
    }
  | {
      readonly type: 'error';
      readonly ename: string;
      readonly evalue: string;
      readonly lines: readonly (readonly AnsiSegment[])[];
    }
  | { readonly type: 'image'; readonly uri: string; readonly mime: string }
  | { readonly type: 'imageError'; readonly reason: 'tooLarge' | 'invalid' }
  | { readonly type: 'svg'; readonly rawSvg: string }
  | { readonly type: 'html'; readonly html: string }
  | { readonly type: 'markdown'; readonly html: string }
  | { readonly type: 'json'; readonly formatted: string; readonly summary: string }
  | { readonly type: 'plain'; readonly segments: readonly AnsiSegment[] }
  | { readonly type: 'scriptBlocked' }
  | { readonly type: 'empty' };

@Component({
  selector: 'dc-notebook-output-renderer',
  imports: [DcSafeHtmlDirective],
  template: `
    @let mode = resolved();
    @switch (mode.type) {
      @case ('stream') {
        <pre
          class="nb-out-pre"
          [class.nb-out-stderr]="mode.streamName === 'stderr'"
          role="log"
          [attr.aria-label]="mode.streamName"
        >@for (seg of mode.segments; track $index) {<span
            [class]="'nb-ansi-' + seg.tone"
            [class.nb-ansi-bold]="seg.bold"
            [class.nb-ansi-italic]="seg.italic"
            [class.nb-ansi-underline]="seg.underline"
          >{{ seg.text }}</span>}</pre>
      }
      @case ('error') {
        <div class="nb-out-error" role="alert">
          <div class="nb-out-error-head">
            <span class="nb-out-ename">{{ mode.ename }}</span>
            @if (mode.evalue) {
              <span class="nb-out-evalue">: {{ mode.evalue }}</span>
            }
          </div>
          @if (mode.lines.length > 0) {
            <pre class="nb-out-traceback">@for (line of mode.lines; track $index) {
@for (seg of line; track $index) {<span
                [class]="'nb-ansi-' + seg.tone"
                [class.nb-ansi-bold]="seg.bold"
              >{{ seg.text }}</span>}
}</pre>
          }
        </div>
      }
      @case ('image') {
        <div class="nb-out-media">
          <img class="nb-out-img" [src]="mode.uri" [alt]="mode.mime" />
        </div>
      }
      @case ('imageError') {
        <p class="nb-out-notice">
          {{
            mode.reason === 'tooLarge'
              ? i18n.t('notebook.output.imageTooLarge')
              : i18n.t('notebook.output.invalidImage')
          }}
        </p>
      }
      @case ('svg') {
        <div #svgHost class="nb-out-svg" role="img" aria-label="SVG output"></div>
      }
      @case ('html') {
        <div class="nb-out-html" [dcSafeHtml]="mode.html"></div>
      }
      @case ('markdown') {
        <div class="nb-out-html nb-out-md" [dcSafeHtml]="mode.html"></div>
      }
      @case ('json') {
        <details class="nb-out-json" open>
          <summary class="nb-out-json-summary">JSON {{ mode.summary }}</summary>
          <pre class="nb-out-pre">{{ mode.formatted }}</pre>
        </details>
      }
      @case ('plain') {
        <pre class="nb-out-pre">@for (seg of mode.segments; track $index) {<span
            [class]="'nb-ansi-' + seg.tone"
            [class.nb-ansi-bold]="seg.bold"
            [class.nb-ansi-italic]="seg.italic"
            [class.nb-ansi-underline]="seg.underline"
          >{{ seg.text }}</span>}</pre>
      }
      @case ('scriptBlocked') {
        <p class="nb-out-notice">{{ i18n.t('notebook.output.scriptBlocked') }}</p>
      }
      @default {}
    }
  `,
  styleUrl: './notebook-output-renderer.component.css',
})
export class NotebookOutputRendererComponent {
  readonly output = input.required<NotebookOutputDto>();
  protected readonly i18n = inject(I18nService);
  private readonly svgHost = viewChild<ElementRef<HTMLElement>>('svgHost');

  readonly resolved = computed<RenderMode>(() => {
    const out = this.output();
    if (out.kind === 'stream') {
      return {
        type: 'stream',
        streamName: out.name ?? 'stdout',
        segments: parseAnsiSegments(out.text ?? ''),
      };
    }
    if (out.kind === 'error') {
      return {
        type: 'error',
        ename: out.ename ?? 'Error',
        evalue: out.evalue ?? '',
        lines: out.traceback.map((line) => parseAnsiSegments(line)),
      };
    }

    const data = out.data ?? {};
    if ('image/png' in data) {
      const check = buildSafeRasterDataUri('image/png', data['image/png']);
      return check.ok
        ? { type: 'image', uri: check.uri, mime: 'image/png' }
        : { type: 'imageError', reason: check.reason };
    }
    if ('image/jpeg' in data) {
      const check = buildSafeRasterDataUri('image/jpeg', data['image/jpeg']);
      return check.ok
        ? { type: 'image', uri: check.uri, mime: 'image/jpeg' }
        : { type: 'imageError', reason: check.reason };
    }
    if (typeof data['image/svg+xml'] === 'string') {
      return { type: 'svg', rawSvg: data['image/svg+xml'] };
    }
    if (typeof data['text/html'] === 'string') {
      return { type: 'html', html: data['text/html'] };
    }
    if (typeof data['text/markdown'] === 'string') {
      return { type: 'markdown', html: renderMarkdownGfm(data['text/markdown']).html };
    }
    if ('application/json' in data) {
      const val = data['application/json'];
      let formatted = '';
      try {
        formatted = typeof val === 'string' ? val : JSON.stringify(val, null, 2);
      } catch {
        formatted = String(val);
      }
      const summary = Array.isArray(val)
        ? `[${val.length}]`
        : val !== null && typeof val === 'object'
          ? `{${Object.keys(val as Record<string, unknown>).length}}`
          : '';
      return { type: 'json', formatted, summary };
    }
    if (typeof data['text/plain'] === 'string') {
      return { type: 'plain', segments: parseAnsiSegments(data['text/plain']) };
    }
    if ('application/javascript' in data || 'text/javascript' in data) {
      return { type: 'scriptBlocked' };
    }
    return { type: 'empty' };
  });

  constructor() {
    effect(() => {
      const mode = this.resolved();
      const host = this.svgHost()?.nativeElement;
      if (mode.type === 'svg' && host) {
        mountSanitizedSvg(host, mode.rawSvg);
      }
    });
  }
}
