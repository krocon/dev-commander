import { TestBed } from '@angular/core/testing';
import {
  DefaultEditorIntelligenceProvider,
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  InMemoryEditorBackend,
  SuperEditorComponent,
  resolveSymbolDefinitions,
  resolveSymbolHover,
} from '@dev-commander/super-editor';
import { ActionCatalogService, KeyboardDispatcherService } from '@dev-commander/ui-kit';

const I18N_TS = [
  "import { signal } from '@angular/core';",
  "export const lang = signal<'de' | 'en'>('de');",
  '',
  '/** Picks the German or English text. Reactive wherever `lang()` is tracked. */',
  'export function tr(de: string, en: string): string {',
  "  return lang() === 'en' ? en : de;",
  '}',
].join('\n');

const PREFS_TS = [
  'export class PrefsService {',
  '  /** Toggles a favorite entry id. */',
  '  toggleFavorite(id: string): void {',
  '    void id;',
  '  }',
  '}',
].join('\n');

const MD_PIPE_TS = [
  "import { Pipe } from '@angular/core';",
  "@Pipe({ name: 'md' })",
  'export class MdPipe {',
  '  transform(value: string): string { return value; }',
  '}',
].join('\n');

const CODE_BLOCK_TS = [
  "import { Component } from '@angular/core';",
  "@Component({ selector: 'app-code-block', template: '' })",
  'export class CodeBlock {}',
].join('\n');

const DETAIL_PAGE_TS = [
  "import { Component, computed, inject } from '@angular/core';",
  "import { PrefsService } from '../core/prefs.service';",
  "import { lang, tr } from '../core/i18n';",
  "import { CodeBlock } from '../shared/code-block';",
  "import { MdPipe } from '../shared/md.pipe';",
  '',
  '@Component({',
  "  selector: 'app-detail-page',",
  '  imports: [CodeBlock, MdPipe],',
  '  template: `',
  '    @if (entry(); as e) {',
  '      <section id="kompatibilitaet" class="doc-section">',
  "        <h2>{{ tr('Kompatibilität', 'Compatibility') }}</h2>",
  '        <dl class="compat">',
  "          <dt>{{ tr('Paket', 'Package') }}</dt><dd><code>{{ e.compatibility.package }}</code></dd>",
  '          <dd [innerHTML]="e.compatibility.statement | md"></dd>',
  '          <ul class="tag-list" [attr.aria-label]="tr(\'Einordnung\', \'Classification\')">',
  '            @for (u of e.useCases; track u) { <li>{{ compareLabel(u) }}</li> }',
  '          </ul>',
  '          <button type="button" (click)="prefs.toggleFavorite(e.id)"',
  "                  [attr.aria-label]=\"tr('Merken', 'Save')\">",
  '            <app-code-block [code]="e.code" lang="ts" />',
  '          </button>',
  '        </dl>',
  '      </section>',
  '    }',
  '  `,',
  '  styles: [`',
  '    .doc-section { color: #0033b3; }',
  '  `],',
  '})',
  'export class DetailPage {',
  '  readonly prefs = inject(PrefsService);',
  '  readonly entry = computed(() => ({ id: "1", compatibility: { package: "a", statement: "b" }, useCases: ["x"], code: "" }));',
  '  readonly tr = tr;',
  '  compareLabel(kind: string): string {',
  '    return tr(kind, kind);',
  '  }',
  '}',
].join('\n');

const VIRTUAL_FILES: Readonly<Record<string, string>> = {
  '/workspace/src/app/pages/detail.page.ts': DETAIL_PAGE_TS,
  '/workspace/src/app/core/i18n.ts': I18N_TS,
  '/workspace/src/app/core/prefs.service.ts': PREFS_TS,
  '/workspace/src/app/shared/md.pipe.ts': MD_PIPE_TS,
  '/workspace/src/app/shared/code-block.ts': CODE_BLOCK_TS,
};

async function virtualReadFile(path: string): Promise<string | null> {
  return VIRTUAL_FILES[path.replace(/\\/g, '/')] ?? null;
}

describe('Angular inline template highlighting and Cmd+B / Ctrl+Click navigation', () => {
  it('highlights inline @Component HTML templates, bindings, control flow, pipes, and styles in InMemoryEditorBackend', async () => {
    const backend = new InMemoryEditorBackend();
    const summary = await backend.createBuffer({
      title: 'detail.page.ts',
      path: '/workspace/src/app/pages/detail.page.ts',
      text: DETAIL_PAGE_TS,
      language: 'typeScript',
    });
    const frame = await backend.getViewportFrame(summary.id, 1, 40, 0, 200);

    const tokenTexts = (line1: number, kind: string): string[] => {
      const idx = line1 - 1;
      const chars = Array.from(frame.lines[idx]?.text ?? '');
      return (frame.spans[idx] ?? [])
        .filter((s) => s.tokenKind === kind)
        .map((s) => chars.slice(s.startCol, s.endCol).join(''));
    };

    // Line 12: `<section id="kompatibilitaet" class="doc-section">`
    expect(tokenTexts(12, 'keyword')).toEqual(['<section', '>']);
    expect(tokenTexts(12, 'number')).toEqual(['id', 'class']);
    expect(tokenTexts(12, 'string')).toEqual(['"kompatibilitaet"', '"doc-section"']);

    // Line 13: `<h2>{{ tr('Kompatibilität', 'Compatibility') }}</h2>` (Unicode scalar cols with umlaut!)
    expect(tokenTexts(13, 'keyword')).toEqual(['<h2>', '</h2>']);
    expect(tokenTexts(13, 'function')).toEqual(['tr']);
    expect(tokenTexts(13, 'string')).toEqual(["'Kompatibilität'", "'Compatibility'"]);

    // Line 16: `<dd [innerHTML]="e.compatibility.statement | md"></dd>`
    expect(tokenTexts(16, 'property')).toEqual(['innerHTML', 'compatibility', 'statement']);
    expect(tokenTexts(16, 'function')).toEqual(['md']);

    // Line 17: `<ul class="tag-list" [attr.aria-label]="tr('Einordnung', 'Classification')">`
    expect(tokenTexts(17, 'number')).toEqual(['class']);
    expect(tokenTexts(17, 'property')).toEqual(['attr.aria-label']);
    expect(tokenTexts(17, 'function')).toEqual(['tr']);
    expect(tokenTexts(17, 'string')).toEqual(['"tag-list"', "'Einordnung'", "'Classification'"]);

    // Line 18: `@for (u of e.useCases; track u) { <li>{{ compareLabel(u) }}</li> }`
    expect(tokenTexts(18, 'keyword')).toEqual(['@for', 'of', 'track', '<li>', '</li>']);
    expect(tokenTexts(18, 'property')).toEqual(['useCases']);
    expect(tokenTexts(18, 'function')).toEqual(['compareLabel']);

    // Line 21 (2nd line of multi-line `<button ...>` tag): `[attr.aria-label]="tr('Merken', 'Save')">`
    expect(tokenTexts(21, 'property')).toEqual(['attr.aria-label']);
    expect(tokenTexts(21, 'function')).toEqual(['tr']);
    expect(tokenTexts(21, 'string')).toEqual(["'Merken'", "'Save'"]);
    expect(tokenTexts(21, 'keyword')).toEqual(['>']);

    // Line 29 inside `styles: [`...`]`: `.doc-section { color: #0033b3; }` is CSS, not a raw TS string
    expect(frame.spans[28]?.length ?? 0).toBeGreaterThan(0);
    expect(frame.spans[28]?.some((s) => s.tokenKind === 'string')).toBe(false);
  });

  it('resolves tr, component methods, injected services, pipes, component tags, and hover JSDoc from Angular templates', async () => {
    const detailPath = '/workspace/src/app/pages/detail.page.ts';
    const line15 = DETAIL_PAGE_TS.split('\n')[14]!;
    const trCol = line15.indexOf('tr(') + 1;

    // 1. `tr` inside `{{ tr('Paket', 'Package') }}` unwraps `readonly tr = tr;` into `i18n.ts`
    const trDefs = await resolveSymbolDefinitions(
      DETAIL_PAGE_TS,
      detailPath,
      { line: 15, column: trCol },
      {
        readFile: virtualReadFile,
      },
    );
    expect(trDefs).toHaveLength(1);
    expect(trDefs[0]?.filePath).toBe('/workspace/src/app/core/i18n.ts');
    expect(trDefs[0]?.line).toBe(5);
    expect(trDefs[0]?.signature).toContain('export function tr(de: string, en: string): string');

    // Hover on `tr` shows real signature + JSDoc from `i18n.ts`
    const trHover = await resolveSymbolHover(
      DETAIL_PAGE_TS,
      'typeScript',
      detailPath,
      { line: 15, column: trCol },
      {
        readFile: virtualReadFile,
      },
    );
    expect(trHover?.signature).toBe('export function tr(de: string, en: string): string');
    expect(trHover?.documentation).toContain('Picks the German or English text');

    // 2. Component method `compareLabel` in template jumps to DetailPage.compareLabel (line 36)
    const line18 = DETAIL_PAGE_TS.split('\n')[17]!;
    const cmpDefs = await resolveSymbolDefinitions(
      DETAIL_PAGE_TS,
      detailPath,
      { line: 18, column: line18.indexOf('compareLabel') + 2 },
      { readFile: virtualReadFile },
    );
    expect(cmpDefs).toHaveLength(1);
    expect(cmpDefs[0]?.filePath).toBe(detailPath);
    expect(cmpDefs[0]?.line).toBe(36);

    // 3. Injected service method `prefs.toggleFavorite` jumps to `prefs.service.ts:3`
    const line20 = DETAIL_PAGE_TS.split('\n')[19]!;
    const prefDefs = await resolveSymbolDefinitions(
      DETAIL_PAGE_TS,
      detailPath,
      { line: 20, column: line20.indexOf('toggleFavorite') + 2 },
      { readFile: virtualReadFile },
    );
    expect(prefDefs).toHaveLength(1);
    expect(prefDefs[0]?.filePath).toBe('/workspace/src/app/core/prefs.service.ts');
    expect(prefDefs[0]?.line).toBe(3);

    // 4. Angular pipe `| md` jumps to `md.pipe.ts:3`
    const line16 = DETAIL_PAGE_TS.split('\n')[15]!;
    const pipeDefs = await resolveSymbolDefinitions(
      DETAIL_PAGE_TS,
      detailPath,
      { line: 16, column: line16.indexOf('| md') + 3 },
      { readFile: virtualReadFile },
    );
    expect(pipeDefs).toHaveLength(1);
    expect(pipeDefs[0]?.filePath).toBe('/workspace/src/app/shared/md.pipe.ts');
    expect(pipeDefs[0]?.line).toBe(3);

    // 5. Angular component tag `<app-code-block>` jumps to `code-block.ts:3`
    const line22 = DETAIL_PAGE_TS.split('\n')[21]!;
    const tagDefs = await resolveSymbolDefinitions(
      DETAIL_PAGE_TS,
      detailPath,
      { line: 22, column: line22.indexOf('app-code-block') + 5 },
      { readFile: virtualReadFile },
    );
    expect(tagDefs).toHaveLength(1);
    expect(tagDefs[0]?.filePath).toBe('/workspace/src/app/shared/code-block.ts');
    expect(tagDefs[0]?.line).toBe(3);
  });

  it('binds Cmd+B / Ctrl+B / F12 to navigate.goToDeclaration without keymap conflicts and navigates into tr via Cmd+B and Ctrl+Click', async () => {
    const backend = new InMemoryEditorBackend();

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: backend },
        {
          provide: EDITOR_INTELLIGENCE_PROVIDER,
          useValue: new DefaultEditorIntelligenceProvider(virtualReadFile),
        },
      ],
    });

    const catalog = TestBed.inject(ActionCatalogService);
    const dispatcher = TestBed.inject(KeyboardDispatcherService);
    for (const profile of ['webstorm-macos', 'webstorm-win-linux', 'vscode'] as const) {
      dispatcher.setProfile(profile);
      const collisions = dispatcher.conflicts().filter((c) => c.kind === 'actionCollision');
      expect(collisions, `unexpected action collision in ${profile}`).toEqual([]);
    }
    dispatcher.setProfile('webstorm-macos');
    expect(dispatcher.getShortcutForAction('navigate.goToDeclaration')).toBe('Cmd+B');

    const fixture = TestBed.createComponent(SuperEditorComponent);
    document.body.appendChild(fixture.nativeElement);
    try {
      const comp = fixture.componentInstance;
      catalog.registerHandler('navigate.goToDeclaration', () => {
        void comp.goToDefinition('declaration');
      });

      fixture.componentRef.setInput('initialBuffers', [
        {
          title: 'detail.page.ts',
          path: '/workspace/src/app/pages/detail.page.ts',
          language: 'typeScript',
          text: DETAIL_PAGE_TS,
        },
        {
          title: 'i18n.ts',
          path: '/workspace/src/app/core/i18n.ts',
          language: 'typeScript',
          text: I18N_TS,
        },
      ]);
      fixture.detectChanges();
      await comp.ready;
      await new Promise((r) => setTimeout(r, 20));
      fixture.detectChanges();

      expect(comp.activeBuffer()?.path).toBe('/workspace/src/app/pages/detail.page.ts');

      // Place caret on `tr` at line 15: `<dt>{{ tr('Paket', 'Package') }}</dt>`
      const line15 = DETAIL_PAGE_TS.split('\n')[14]!;
      const trCol = line15.indexOf('tr(') + 1;
      await comp.goToPosition(15, trCol);
      fixture.detectChanges();

      // 1. Trigger `Cmd+B` from the editor IME textarea -> jumps directly into `i18n.ts:5`
      const ime = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      expect(ime).toBeTruthy();
      ime.focus();
      const cmdB = new KeyboardEvent('keydown', {
        key: 'b',
        metaKey: true,
        bubbles: true,
        cancelable: true,
      });
      ime.dispatchEvent(cmdB);
      expect(cmdB.defaultPrevented).toBe(true);
      await new Promise((r) => setTimeout(r, 30));
      fixture.detectChanges();

      expect(comp.activeBuffer()?.path).toBe('/workspace/src/app/core/i18n.ts');
      expect(comp.primaryFrame()?.caret.line).toBe(5);

      // 2. Switch back to `detail.page.ts` and simulate macOS `Ctrl+Click` followed by synthetic `contextmenu`
      await comp.openFileAt('/workspace/src/app/pages/detail.page.ts', 15, trCol);
      fixture.detectChanges();
      expect(comp.activeBuffer()?.path).toBe('/workspace/src/app/pages/detail.page.ts');

      const line15Obj = comp.primaryLines().find((l) => l.lineNumber === 15);
      expect(line15Obj).toBeTruthy();
      const fakeLineEl = document.createElement('div');
      fakeLineEl.className = 'se-code-line';
      fakeLineEl.dataset['line'] = '15';
      vi.spyOn(fakeLineEl, 'getBoundingClientRect').mockReturnValue({
        left: 0,
        top: 0,
        right: 800,
        bottom: 20,
        width: 800,
        height: 20,
        x: 0,
        y: 0,
        toJSON: () => ({}),
      });
      const ctrlDown = new MouseEvent('pointerdown', {
        button: 0,
        ctrlKey: true,
        clientX: 12 + (trCol - 1) * comp.charWidthPx() + 2,
        clientY: 8,
        cancelable: true,
      });
      Object.defineProperty(ctrlDown, 'currentTarget', { value: fakeLineEl });
      comp.onCodeLinePointerDown(ctrlDown as unknown as PointerEvent, line15Obj!, 'primary');

      // Synthetic macOS contextmenu fired right after Ctrl+Click must be suppressed (never opens menu)
      const ctxMenuSpy = vi.spyOn(comp.contextMenu, 'openAt');
      const synthCtx = new MouseEvent('contextmenu', { ctrlKey: true, cancelable: true });
      comp.onEditorContextMenu(synthCtx);
      expect(synthCtx.defaultPrevented).toBe(true);
      expect(ctxMenuSpy).not.toHaveBeenCalled();

      await new Promise((r) => setTimeout(r, 30));
      fixture.detectChanges();
      expect(comp.activeBuffer()?.path).toBe('/workspace/src/app/core/i18n.ts');
      expect(comp.primaryFrame()?.caret.line).toBe(5);

      // Regular right-click (no ctrlKey) still opens context menu with `Go to Declaration`
      const rightClick = new MouseEvent('contextmenu', {
        ctrlKey: false,
        clientX: 50,
        clientY: 50,
        cancelable: true,
      });
      comp.onEditorContextMenu(rightClick);
      expect(ctxMenuSpy).toHaveBeenCalledTimes(1);
      const menuItems = ctxMenuSpy.mock.calls[0]?.[2] ?? [];
      expect(menuItems.some((item) => item.id === 'ed.goToDefinition')).toBe(true);
    } finally {
      fixture.destroy();
      fixture.nativeElement.remove();
    }
  });

  it('completes typed @for loop item properties (c.t -> c.text, c.title) inside Angular inline templates without bogus .try postfix', async () => {
    const MODELS_TS = [
      'export interface Comparison {',
      '  /** e.g. "Angular-Bordmittel", "RxJS" or "Reactive Forms" */',
      "  kind: 'angular' | 'rxjs' | 'reactive-forms';",
      '  title: string;',
      '  text: string;',
      '  code?: string;',
      '}',
      'export interface Compatibility {',
      '  package: string;',
      '  verifiedWith: string;',
      '  statement: string;',
      '  source: string;',
      '}',
      'export interface SignalEntry {',
      '  id: string;',
      '  name: string;',
      "  /** Optional symbols shown in the detail page's import block. */",
      '  importSymbols?: string[];',
      '  comparison?: Comparison[];',
      '  compatibility: Compatibility;',
      '  returns: { type: string; description: string };',
      '}',
    ].join('\n');

    const CONTENT_INDEX_TS = [
      "import { SignalEntry } from '../core/models';",
      'export const ENTRIES: SignalEntry[] = [];',
      'export const ENTRY_MAP = new Map(ENTRIES.map(e => [e.id, e]));',
    ].join('\n');

    const CATALOG_TS = [
      "import { ENTRY_MAP } from '../content';",
      'export const entryById = (id: string) => ENTRY_MAP.get(id);',
    ].join('\n');

    const COMP_TS = [
      "import { Component, computed, input } from '@angular/core';",
      "import { entryById } from '../core/catalog';",
      "import { MdPipe } from '../shared/md.pipe';",
      '',
      '@Component({',
      "  selector: 'app-detail-page',",
      '  imports: [MdPipe],',
      '  template: `',
      '    @if (entry(); as e) {',
      '      @for (w of e.comparison; track $index) { <li>{{ w.title }}</li> }',
      '      @if (e.comparison?.length) {',
      '        @for (c of e.comparison; track $index) {',
      '          <div class="compare-card">',
      '            <span class="compare-kind">{{ c.kind }}</span>',
      '            <h3>{{ c.title }}</h3>',
      '            <p [innerHTML]="c.t | md"></p>',
      '            @if (c.code) { <pre>{{ c.code }}</pre> }',
      '          </div>',
      '        }',
      '      }',
      '      <dd>{{ e.compatibility. }}</dd>',
      '    }',
      '  `,',
      '})',
      'export class DetailPage {',
      '  readonly id = input.required<string>();',
      '  readonly entry = computed(() => entryById(this.id()));',
      '}',
    ].join('\n');

    const files: Readonly<Record<string, string>> = {
      '/workspace/src/app/pages/detail.page.ts': COMP_TS,
      '/workspace/src/app/core/catalog.ts': CATALOG_TS,
      '/workspace/src/app/content/index.ts': CONTENT_INDEX_TS,
      '/workspace/src/app/core/models.ts': MODELS_TS,
      '/workspace/src/app/shared/md.pipe.ts': MD_PIPE_TS,
    };
    const readFile = async (p: string): Promise<string | null> =>
      files[p.replace(/\\/g, '/')] ?? null;

    const provider = new DefaultEditorIntelligenceProvider(readFile);
    const lines = COMP_TS.split('\n');

    // 1. `<p [innerHTML]="c.t | md"></p>` -> suggests `text` and `title`, NOT `.try`!
    const line16 = lines[15]!;
    const colAfterCT = line16.indexOf('c.t') + 3 + 1;
    const ctItems = await provider.provideCompletions(
      COMP_TS,
      'typeScript',
      { line: 16, column: colAfterCT },
      'c.t',
      '/workspace/src/app/pages/detail.page.ts',
    );
    const ctLabels = ctItems.map((i) => i.label);
    expect(ctLabels).toContain('text');
    expect(ctLabels).toContain('title');
    expect(ctLabels).not.toContain('.try');
    expect(ctItems.find((i) => i.label === 'text')?.detail).toBe('string');

    // 2. Right after `c.` -> lists all 4 Comparison properties (`code`, `kind`, `text`, `title`)
    const compWithDot = COMP_TS.replace('c.t | md', 'c. | md');
    const colAfterDot = line16.indexOf('c.t') + 2 + 1;
    const dotItems = await provider.provideCompletions(
      compWithDot,
      'typeScript',
      { line: 16, column: colAfterDot },
      'c.',
      '/workspace/src/app/pages/detail.page.ts',
    );
    expect(dotItems.map((i) => i.label)).toEqual(
      expect.arrayContaining(['code', 'kind', 'text', 'title']),
    );
    expect(dotItems.some((i) => i.label.startsWith('.'))).toBe(false);

    // 3. Nested member chain `e.compatibility.` -> lists Compatibility properties
    const line21 = lines[20]!;
    const colAfterCompat = line21.indexOf('e.compatibility.') + 'e.compatibility.'.length + 1;
    const compatItems = await provider.provideCompletions(
      COMP_TS,
      'typeScript',
      { line: 21, column: colAfterCompat },
      'e.compatibility.',
      '/workspace/src/app/pages/detail.page.ts',
    );
    expect(compatItems.map((i) => i.label)).toEqual(
      expect.arrayContaining(['package', 'verifiedWith', 'statement', 'source']),
    );

    // 4. Pipe completion `c.text | m` -> suggests imported `md` pipe
    const compPipe = COMP_TS.replace('c.t | md', 'c.text | m');
    const pipeLine = compPipe.split('\n')[15]!;
    const pipeCol = pipeLine.indexOf('| m') + 3 + 1;
    const pipeItems = await provider.provideCompletions(
      compPipe,
      'typeScript',
      { line: 16, column: pipeCol },
      'm',
      '/workspace/src/app/pages/detail.page.ts',
    );
    expect(pipeItems.map((i) => i.label)).toContain('md');

    // 5. Viewport-sliced merge preserves live unsaved `c.t` while restoring full imports/class
    const { mergeViewportSliceIntoDocument } =
      await import('@dev-commander/super-editor/completion-helpers');
    const diskText = COMP_TS.replace('c.t | md', 'c.text | md');
    const viewportSlice = Array.from({ length: 18 }, (_, i) =>
      i >= 11 ? (lines[i] ?? '') : '',
    ).join('\n');
    const merged = mergeViewportSliceIntoDocument(viewportSlice, diskText);
    expect(merged.split('\n')[15]).toContain('c.t | md');
    expect(merged).toContain('export class DetailPage');

    // 6. End-to-end acceptCompletion inside SuperEditorComponent replaces `c.t` -> `c.text`
    const backend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: backend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: provider },
      ],
    });
    const fixture = TestBed.createComponent(SuperEditorComponent);
    try {
      fixture.componentRef.setInput('initialBuffers', [
        {
          title: 'detail.page.ts',
          path: '/workspace/src/app/pages/detail.page.ts',
          text: COMP_TS,
          language: 'typeScript',
        },
      ]);
      fixture.detectChanges();
      await fixture.componentInstance.ready;
      await fixture.componentInstance.goToPosition(16, colAfterCT);
      await fixture.componentInstance.triggerCompletions({ triggerKind: 1 });
      fixture.detectChanges();

      const textItem = fixture.componentInstance
        .completionItems()
        .find((item) => item.label === 'text');
      expect(textItem).toBeTruthy();
      expect(
        fixture.componentInstance.completionItems().some((item) => item.label === '.try'),
      ).toBe(false);

      await fixture.componentInstance.acceptCompletion(textItem!);
      const updated = await backend.getBufferText(fixture.componentInstance.activeBufferId()!);
      expect(updated.split('\n')[15]).toContain('<p [innerHTML]="c.text | md"></p>');
    } finally {
      fixture.destroy();
      fixture.nativeElement.remove();
    }
  });
});
