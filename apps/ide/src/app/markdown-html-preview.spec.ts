import { Component, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import {
  DcSafeHtmlDirective,
  hydrateLocalPreviewImages,
  isSafePreviewSrcset,
  mountSanitizedHtml,
  renderMarkdownGfm,
  resolveLocalImagePath,
} from '@dev-commander/super-editor';

/** Renders Markdown exactly like the preview panes do: GFM render + allowlist sanitizer mount. */
function renderPreview(markdown: string): HTMLElement {
  const host = document.createElement('article');
  mountSanitizedHtml(host, renderMarkdownGfm(markdown).html);
  return host;
}

const README_FIXTURE = [
  '<div align="center">',
  '  <h1>Color Commander</h1>',
  '  <p align="center">',
  '    <a href="https://github.com/acme/app/releases/latest"><img',
  '      src="https://img.shields.io/github/v/release/acme/app?label=release&color=0969da"',
  '      alt="Latest Release" /></a>',
  '    <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-00a558" alt="MIT License" /></a>',
  '  </p>',
  '</div>',
  '',
  '<br />',
  '',
  '<p align="center">',
  '  <picture>',
  '    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/analyze-dark.png" />',
  '    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/analyze-light.png" />',
  '    <img src="docs/screenshots/analyze-light.png" alt="Analyze workspace" width="100%" />',
  '  </picture>',
  '</p>',
  '',
  '<p align="center">',
  '  <sub>Pure <code>#ffffff</code> Light and <code>#000000</code> Dark canvases.</sub>',
  '</p>',
  '',
  '---',
  '',
  '## Studio Overview',
  '',
  '<table>',
  '  <tr>',
  '    <td width="50%">',
  '      <img src="docs/screenshots/color-wheel.png" alt="Color Wheel" />',
  '      <p align="center"><strong>Color Wheel &amp; Harmonies</strong></p>',
  '    </td>',
  '  </tr>',
  '</table>',
  '',
  '<details>',
  '  <summary><strong>Preview: Live Token Export &amp; Inline Colors</strong></summary>',
  '  <br />',
  '  <img src="docs/screenshots/code-export.png" alt="Code &amp; Export" />',
  '</details>',
  '',
  '## Download',
  '',
  'Installers for **macOS** on the <a href="https://example.com/releases">Releases</a> page.',
].join('\n');

describe('Markdown preview: embedded HTML fragments', () => {
  it('renders README-style HTML blocks as elements instead of escaped text', () => {
    const host = renderPreview(README_FIXTURE);

    // No raw tag text may leak into the visible preview.
    expect(host.textContent).not.toContain('<p');
    expect(host.textContent).not.toContain('<img');
    expect(host.textContent).not.toContain('</');
    expect(host.textContent).not.toContain('&amp;');

    const centered = host.querySelector('div[align="center"]');
    expect(centered?.querySelector('h1')?.textContent).toBe('Color Commander');

    const badge = host.querySelector('a[href="https://github.com/acme/app/releases/latest"] img');
    expect(badge?.getAttribute('src')).toBe(
      'https://img.shields.io/github/v/release/acme/app?label=release&color=0969da',
    );
    expect(badge?.getAttribute('alt')).toBe('Latest Release');

    const sources = host.querySelectorAll('picture source');
    expect(sources.length).toBe(2);
    expect(sources[0]?.getAttribute('srcset')).toBe('docs/screenshots/analyze-dark.png');
    expect(sources[0]?.getAttribute('media')).toBe('(prefers-color-scheme: dark)');
    expect(host.querySelector('picture img')?.getAttribute('width')).toBe('100%');

    expect(host.querySelector('sub code')?.textContent).toBe('#ffffff');
    expect(host.querySelector('br')).not.toBeNull();
    expect(host.querySelector('hr')).not.toBeNull();

    const cell = host.querySelector('table td[width="50%"]');
    expect(cell?.querySelector('img')?.getAttribute('src')).toBe(
      'docs/screenshots/color-wheel.png',
    );
    expect(cell?.querySelector('strong')?.textContent).toBe('Color Wheel & Harmonies');

    const details = host.querySelector('details');
    expect(details?.querySelector('summary strong')?.textContent).toBe(
      'Preview: Live Token Export & Inline Colors',
    );
    expect(details?.querySelector('img')?.getAttribute('alt')).toBe('Code & Export');

    // Markdown around and after the HTML keeps rendering as Markdown.
    const headings = Array.from(host.querySelectorAll('h2')).map((h) => h.textContent);
    expect(headings).toEqual(['Studio Overview', 'Download']);
    const lastParagraph = host.lastElementChild;
    expect(lastParagraph?.localName).toBe('p');
    expect(lastParagraph?.querySelector('strong')?.textContent).toBe('macOS');
    expect(lastParagraph?.querySelector('a')?.getAttribute('href')).toBe(
      'https://example.com/releases',
    );
  });

  it('renders Markdown between <details> tags inside the details element', () => {
    const host = renderPreview(
      [
        '<details>',
        '<summary>More</summary>',
        '',
        '- one',
        '- **two**',
        '',
        '</details>',
        '',
        'After',
      ].join('\n'),
    );
    const details = host.querySelector('details');
    expect(details?.querySelectorAll('ul li').length).toBe(2);
    expect(details?.querySelector('li strong')?.textContent).toBe('two');
    expect(details?.textContent).not.toContain('After');
  });

  it('keeps inline HTML, entities, autolinks and comments out of the visible text', () => {
    const host = renderPreview(
      'Press <kbd>Ctrl</kbd>+<kbd>S</kbd> &mdash; H<sub>2</sub>O &copy; <https://example.com/x?a=1&b=2>\n\n<!-- hidden\ncomment -->\n\nDone',
    );
    expect(Array.from(host.querySelectorAll('kbd')).map((k) => k.textContent)).toEqual([
      'Ctrl',
      'S',
    ]);
    expect(host.querySelector('sub')?.textContent).toBe('2');
    expect(host.textContent).toContain('—');
    expect(host.textContent).toContain('©');
    expect(host.querySelector('a')?.getAttribute('href')).toBe('https://example.com/x?a=1&b=2');
    expect(host.textContent).not.toContain('hidden');
    expect(host.textContent).toContain('Done');
  });

  it('still shows HTML literally inside code spans and fenced code blocks', () => {
    const host = renderPreview('Use `<br />` here.\n\n```html\n<p align="center">x</p>\n```');
    expect(host.querySelector('p code')?.textContent).toBe('<br />');
    expect(host.querySelector('pre code')?.textContent).toBe('<p align="center">x</p>');
    expect(host.querySelector('pre p')).toBeNull();
    expect(host.querySelector('br')).toBeNull();
  });

  it('escapes text that only looks like a tag', () => {
    const host = renderPreview('a < b and c > d, 1 <2, Array<string> is <not a tag');
    expect(host.textContent).toBe('a < b and c > d, 1 <2, Array is <not a tag');
    expect(host.children.length).toBe(1);
  });

  it('strips scripts, event handlers, unsafe URLs and active content from embedded HTML', () => {
    const host = renderPreview(
      [
        '<div onclick="evil()" style="position:fixed;inset:0">',
        '  <img src="x.png" onerror="evil()" alt="pic" />',
        '  <img src="javascript:evil()" alt="js" />',
        '  <a href="java&#x09;script:evil()" onmouseover="evil()">link</a>',
        '  <a href="data:text/html,<script>evil()</script>">data</a>',
        '</div>',
        '',
        '<script>',
        'evil()',
        '',
        'stillScript()',
        '</script>',
        '',
        '<style>',
        'body { display: none }',
        '</style>',
        '',
        '<iframe src="https://evil.example"></iframe>',
        '',
        '<form action="https://evil.example"><input type="text" name="pw" /><button>Go</button></form>',
        '',
        '<picture><source srcset="javascript:evil() 1x, ok.png 2x" /><img src="ok.png" srcset="data:image/svg+xml;base64,PHN2Zz4= 1x" /></picture>',
        '',
        'Inline <img src=x onerror=evil()> and <svg onload=evil()><circle r=1 /></svg> and <object data="x"></object>',
      ].join('\n'),
    );

    const html = host.innerHTML.toLowerCase();
    for (const forbidden of [
      '<script',
      '<style',
      '<iframe',
      '<form',
      '<button',
      '<svg',
      '<object',
      'onclick',
      'onerror',
      'onmouseover',
      'onload',
      'javascript:',
      'data:text/html',
      'data:image/svg',
      'style=',
      'position:fixed',
    ]) {
      expect(html, forbidden).not.toContain(forbidden);
    }
    expect(host.textContent).not.toContain('evil()');
    expect(host.textContent).not.toContain('stillScript');
    expect(host.textContent).not.toContain('display: none');
    expect(host.querySelector('input')).toBeNull();
    expect(host.querySelectorAll('[srcset]').length).toBe(0);
    for (const link of Array.from(host.querySelectorAll('a'))) {
      expect(link.hasAttribute('href')).toBe(false);
    }
    expect(host.querySelector('img[alt="pic"]')?.getAttribute('src')).toBe('x.png');
    expect(host.querySelector('img[alt="js"]')?.hasAttribute('src')).toBe(false);
  });

  it('validates srcset candidate lists', () => {
    expect(isSafePreviewSrcset('a.png 1x, https://example.com/b.png 2x')).toBe(true);
    expect(isSafePreviewSrcset('docs/a.png')).toBe(true);
    expect(isSafePreviewSrcset('')).toBe(false);
    expect(isSafePreviewSrcset('a.png 1x, javascript:evil() 2x')).toBe(false);
    expect(isSafePreviewSrcset('data:image/png;base64,AAAA 1x')).toBe(false);
  });

  it('mounts preview HTML through the sanitizing [dcSafeHtml] directive and updates it', async () => {
    @Component({
      imports: [DcSafeHtmlDirective],
      template: `<article [dcSafeHtml]="html()"></article>`,
    })
    class HostComponent {
      readonly html = signal(
        renderMarkdownGfm('<p align="center"><img src="a.png" onerror="evil()" alt="A" /></p>')
          .html,
      );
    }

    TestBed.configureTestingModule({});
    const fixture = TestBed.createComponent(HostComponent);
    await fixture.whenStable();
    const article = (fixture.nativeElement as HTMLElement).querySelector('article');
    expect(article?.querySelector('p[align="center"] img')?.getAttribute('alt')).toBe('A');
    expect(article?.innerHTML).not.toContain('onerror');

    fixture.componentInstance.html.set(renderMarkdownGfm('# Next <script>evil()</script>').html);
    await fixture.whenStable();
    expect(article?.querySelector('h1')?.textContent?.trim()).toBe('Next');
    expect(article?.querySelector('script')).toBeNull();
    expect(article?.querySelector('img')).toBeNull();
  });

  describe('local images', () => {
    const PNG = 'data:image/png;base64,iVBORw0KGgo=';

    it('resolves relative image paths against the previewed file', () => {
      const base = '/Users/me/proj/README.md';
      expect(resolveLocalImagePath('docs/a.png', base)).toBe('/Users/me/proj/docs/a.png');
      expect(resolveLocalImagePath('./docs/../img/a%20b.png?raw=true#x', base)).toBe(
        '/Users/me/proj/img/a b.png',
      );
      expect(resolveLocalImagePath('../../../../../etc/x.png', base)).toBe('/etc/x.png');
      expect(resolveLocalImagePath('docs\\a.png', 'C:\\proj\\README.md')).toBe(
        'C:\\proj\\docs\\a.png',
      );
      expect(resolveLocalImagePath('..\\..\\a.png', 'C:\\proj\\README.md')).toBe('C:\\a.png');

      expect(resolveLocalImagePath('https://example.com/a.png', base)).toBeNull();
      expect(resolveLocalImagePath('//example.com/a.png', base)).toBeNull();
      expect(resolveLocalImagePath('data:image/png;base64,AAAA', base)).toBeNull();
      expect(resolveLocalImagePath('/abs/a.png', base)).toBeNull();
      expect(resolveLocalImagePath('#frag', base)).toBeNull();
      expect(resolveLocalImagePath('docs/a.png', null)).toBeNull();
      expect(resolveLocalImagePath('docs/a.png', 'README.md')).toBeNull();
    });

    it('loads relative images through the loader and leaves remote ones untouched', async () => {
      const host = renderPreview(
        [
          '<picture>',
          '  <source media="(prefers-color-scheme: dark)" srcset="docs/dark.png" />',
          '  <source srcset="docs/missing.png 2x" />',
          '  <img src="docs/light.png" alt="Shot" />',
          '</picture>',
          '',
          '![Badge](https://img.shields.io/badge/a-b-green) ![Gone](docs/missing.png)',
        ].join('\n'),
      );
      const requested: string[] = [];
      const cache = new Map<string, string | null>();
      const loader = async (path: string): Promise<string | null> => {
        requested.push(path);
        if (path.endsWith('missing.png')) {
          throw new Error('not found');
        }
        return PNG;
      };

      hydrateLocalPreviewImages(host, '/proj/README.md', loader, cache);
      // Unresolved relative URLs are removed synchronously so the webview never requests them.
      expect(host.querySelector('img[alt="Shot"]')?.hasAttribute('src')).toBe(false);
      await Promise.resolve();
      await new Promise((resolve) => setTimeout(resolve, 0));

      expect(requested.sort()).toEqual([
        '/proj/docs/dark.png',
        '/proj/docs/light.png',
        '/proj/docs/missing.png',
        '/proj/docs/missing.png',
      ]);
      expect(host.querySelector('img[alt="Shot"]')?.getAttribute('src')).toBe(PNG);
      const sources = host.querySelectorAll('picture source');
      expect(sources.length).toBe(1);
      expect(sources[0]?.getAttribute('srcset')).toBe(PNG);
      expect(host.querySelector('img[alt="Badge"]')?.getAttribute('src')).toBe(
        'https://img.shields.io/badge/a-b-green',
      );
      const gone = host.querySelector('img[alt="Gone"]');
      expect(gone).not.toBeNull();
      expect(gone?.hasAttribute('src')).toBe(false);

      // A re-render (typing) is served synchronously from the cache without new loads.
      const again = renderPreview('<img src="docs/light.png" alt="Shot" />');
      hydrateLocalPreviewImages(again, '/proj/README.md', loader, cache);
      expect(again.querySelector('img')?.getAttribute('src')).toBe(PNG);
      expect(requested.length).toBe(4);
    });

    it('ignores loader results that are not image data URLs and does nothing without a base path', async () => {
      const host = renderPreview('<img src="a.png" alt="A" />');
      hydrateLocalPreviewImages(host, null, async () => PNG, new Map());
      expect(host.querySelector('img')?.getAttribute('src')).toBe('a.png');

      hydrateLocalPreviewImages(host, '/p/README.md', async () => 'javascript:evil()', new Map());
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(host.querySelector('img')?.hasAttribute('src')).toBe(false);
    });

    it('hydrates local images when mounted through [dcSafeHtml] with a base path', async () => {
      @Component({
        imports: [DcSafeHtmlDirective],
        template: `<article
          [dcSafeHtml]="html"
          dcSafeHtmlBasePath="/proj/docs/guide.md"
          [dcSafeHtmlImageLoader]="loader"
        ></article>`,
      })
      class HostComponent {
        readonly html = renderMarkdownGfm('![Shot](../img/shot.png)').html;
        readonly requested: string[] = [];
        readonly loader = async (path: string): Promise<string | null> => {
          this.requested.push(path);
          return PNG;
        };
      }

      TestBed.configureTestingModule({});
      const fixture = TestBed.createComponent(HostComponent);
      await fixture.whenStable();
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(fixture.componentInstance.requested).toEqual(['/proj/img/shot.png']);
      const img = (fixture.nativeElement as HTMLElement).querySelector('img');
      expect(img?.getAttribute('src')).toBe(PNG);
      expect(img?.getAttribute('alt')).toBe('Shot');
    });
  });
});
