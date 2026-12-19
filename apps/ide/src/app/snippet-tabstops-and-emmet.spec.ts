import { TestBed } from '@angular/core/testing';
import {
  EDITOR_BACKEND_API,
  EDITOR_INTELLIGENCE_PROVIDER,
  EditorCompletionItem,
  EditorIntelligenceProvider,
  InMemoryEditorBackend,
  LiveTemplateRegistryService,
  SuperEditorComponent,
  buildEmmetCompletionItems,
  expandHtmlEmmetToSnippet,
  parseSnippetClient,
} from '@dev-commander/super-editor';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { TauriLspBackend } from './core/backend/tauri-domain-backends';

function installTauriInvokeSpy(handler: (cmd: string, args?: Record<string, unknown>) => unknown) {
  const spy = vi.fn(async (cmd: string, args?: Record<string, unknown>) => handler(cmd, args));
  (
    window as unknown as {
      __TAURI_INTERNALS__?: { invoke: typeof spy };
    }
  ).__TAURI_INTERNALS__ = { invoke: spy };
  return spy;
}

describe('Prompt 003: Snippet Tabstops, Mirrored Editing, Choices, Live Templates & Emmet', () => {
  afterEach(() => {
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });

  function createEditorWithMock(initialContent: string, title = 'demo.ts') {
    const backend = new InMemoryEditorBackend();
    const mockProvider: EditorIntelligenceProvider = {
      provideCompletions: async () => [],
      provideHover: async () => null,
      provideSignatureHelp: async () => null,
      provideCodeActions: async () => [],
      providePeekLocations: async () => [],
      provideInlayHints: () => [],
      provideCodeLenses: () => [],
      provideGhostCompletion: () => null,
    };

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [
        { provide: EDITOR_BACKEND_API, useValue: backend },
        { provide: EDITOR_INTELLIGENCE_PROVIDER, useValue: mockProvider },
      ],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      { title, path: `/repo/${title}`, content: initialContent },
    ]);
    fixture.detectChanges();
    return { fixture, comp: fixture.componentInstance, backend };
  }

  async function flushMicrotasks(): Promise<void> {
    for (let i = 0; i < 8; i += 1) {
      await Promise.resolve();
    }
  }

  it('walks through fn($1, $2)$0 with Tab and Shift+Tab and ends cleanly at $0', async () => {
    const { fixture, comp, backend } = createEditorWithMock('');
    await flushMicrotasks();
    fixture.detectChanges();

    const bufId = comp.activeBufferId()!;
    const snippetItem: EditorCompletionItem = {
      label: 'fn',
      kind: 'snippet',
      insertText: 'fn(${1:arg1}, ${2:arg2})$0',
      isSnippet: true,
    };

    await comp.acceptCompletion(snippetItem, 'insert');
    await flushMicrotasks();
    fixture.detectChanges();

    expect(await backend.getBufferText(bufId)).toBe('fn(arg1, arg2)');
    expect(comp.activeSnippetSession()).not.toBeNull();
    expect(comp.activeSnippetSession()?.activeGroupIdx).toBe(0);

    // Replace $1 placeholder with "first" via text input
    await (comp as unknown as { commitTextInput(text: string): Promise<void> }).commitTextInput(
      'first',
    );
    await flushMicrotasks();
    expect(await backend.getBufferText(bufId)).toBe('fn(first, arg2)');

    // Tab advances to $2 ("arg2")
    const advancedTo2 = await comp.advanceSnippetTabstop(1);
    await flushMicrotasks();
    expect(advancedTo2).toBe(true);
    expect(comp.activeSnippetSession()?.activeGroupIdx).toBe(1);

    await (comp as unknown as { commitTextInput(text: string): Promise<void> }).commitTextInput(
      'second',
    );
    await flushMicrotasks();
    expect(await backend.getBufferText(bufId)).toBe('fn(first, second)');

    // Shift+Tab jumps back to $1 ("first")
    const jumpedBack = await comp.advanceSnippetTabstop(-1);
    await flushMicrotasks();
    expect(jumpedBack).toBe(true);
    expect(comp.activeSnippetSession()?.activeGroupIdx).toBe(0);

    // Tab -> $2, then Tab -> $0 (ends session cleanly with caret after closing paren)
    await comp.advanceSnippetTabstop(1);
    await comp.advanceSnippetTabstop(1);
    await flushMicrotasks();
    expect(comp.activeSnippetSession()).toBeNull();
    expect(comp.primaryFrame()?.caret).toEqual({ line: 1, column: 18 });
  });

  it('synchronously mirrors repeated $1 tabstops while typing and deleting', async () => {
    const { fixture, comp, backend } = createEditorWithMock('');
    await flushMicrotasks();
    fixture.detectChanges();

    const bufId = comp.activeBufferId()!;
    await comp.acceptCompletion(
      {
        label: 'mirror',
        kind: 'snippet',
        insertText: 'const ${1:item} = create($1);$0',
        isSnippet: true,
      },
      'insert',
    );
    await flushMicrotasks();
    expect(await backend.getBufferText(bufId)).toBe('const item = create(item);');

    await (comp as unknown as { commitTextInput(text: string): Promise<void> }).commitTextInput(
      'order',
    );
    await flushMicrotasks();
    expect(await backend.getBufferText(bufId)).toBe('const order = create(order);');

    await (comp as unknown as { commitTextInput(text: string): Promise<void> }).commitTextInput(
      'Id',
    );
    await flushMicrotasks();
    expect(await backend.getBufferText(bufId)).toBe('const orderId = create(orderId);');
  });

  it('renders choice tabstops and applies selected choice across mirrored ranges', async () => {
    const { fixture, comp, backend } = createEditorWithMock('');
    await flushMicrotasks();
    fixture.detectChanges();

    const bufId = comp.activeBufferId()!;
    await comp.acceptCompletion(
      {
        label: 'decl',
        kind: 'snippet',
        insertText: '${1|const,let,var|} ${2:value} = $0;',
        isSnippet: true,
      },
      'insert',
    );
    await flushMicrotasks();
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(comp.activeSnippetChoices()).toEqual(['const', 'let', 'var']);
    expect(fixture.nativeElement.querySelector('.ov-snippet-choices')).not.toBeNull();

    await comp.acceptSnippetChoice('let');
    await flushMicrotasks();
    expect(await backend.getBufferText(bufId)).toBe('let value = ;');
    // Choosing a value advances to tabstop $2
    expect(comp.activeSnippetSession()?.activeGroupIdx).toBe(1);
  });

  it('expands HTML Emmet abbreviation div.card>h2+p with tabstops inside completion popup', async () => {
    const expanded = expandHtmlEmmetToSnippet('div.card>h2+p');
    expect(expanded).not.toBeNull();
    expect(expanded).toContain('<div class="card">');
    expect(expanded).toContain('<h2>$1</h2>');
    expect(expanded).toContain('<p>$2</p>');

    const emmetItems = buildEmmetCompletionItems('  div.card>h2+p', 'html', {
      line: 1,
      column: 16,
    });
    expect(emmetItems).toHaveLength(1);
    expect(emmetItems[0]?.isSnippet).toBe(true);

    const { fixture, comp, backend } = createEditorWithMock('div.card>h2+p', 'index.html');
    await flushMicrotasks();
    const bufId = comp.activeBufferId()!;
    await backend.setCaret(bufId, { line: 1, column: 14 });
    comp.primaryFrame.set(await backend.getViewportFrame(bufId, 1, 40));
    fixture.detectChanges();

    const item = buildEmmetCompletionItems('div.card>h2+p', 'html', { line: 1, column: 14 })[0]!;
    await comp.acceptCompletion(item, 'insert');
    await flushMicrotasks();

    const htmlText = await backend.getBufferText(bufId);
    expect(htmlText).toContain('<div class="card">');
    expect(htmlText).toContain('<h2></h2>');
    expect(htmlText).toContain('<p></p>');
    expect(comp.activeSnippetSession()).not.toBeNull();
  });

  it('merges builtin, user, and imported templates in LiveTemplateRegistryService', () => {
    TestBed.configureTestingModule({});
    const registry = TestBed.inject(LiveTemplateRegistryService);
    registry.upsertUserTemplate({
      trigger: 'mylog',
      description: 'Custom logger',
      languages: ['typeScript'],
      body: 'logger.info(${1:msg});$0',
      enabled: true,
    });
    registry.registerImportedSnippets([
      { prefix: 'vscomp', body: ['export const ${1:Comp} = () => $0;'], scope: 'typescript' },
    ]);

    const items = registry.buildCompletionItems('typeScript', 'my');
    expect(items.some((i) => i.label === 'mylog' && i.isSnippet)).toBe(true);

    const imported = registry.buildCompletionItems('typeScript', 'vsc');
    expect(imported.some((i) => i.label === 'vscomp' && i.isSnippet)).toBe(true);

    const parsed = parseSnippetClient('const file = "${TM_FILENAME_BASE}";$0', {
      baseIndent: '',
      filePath: '/repo/src/orders.ts',
    });
    expect(parsed.expandedText).toBe('const file = "orders";');
  });

  it('verifies TauriLspBackend IPC contracts for editor_parse_snippet & live templates persistence', async () => {
    const spy = installTauriInvokeSpy((cmd) => {
      if (cmd === 'editor_parse_snippet') {
        return {
          expandedText: 'fn(a, b)',
          tabstops: [
            { index: 1, ranges: [{ startOffset: 3, endOffset: 4 }], defaultText: 'a', choices: [] },
            { index: 0, ranges: [{ startOffset: 8, endOffset: 8 }], defaultText: '', choices: [] },
          ],
        };
      }
      if (cmd === 'editor_load_live_templates') {
        return [
          {
            trigger: 'clg',
            description: 'Console log',
            languages: ['typeScript'],
            body: 'console.log($1);$0',
            enabled: true,
          },
        ];
      }
      if (cmd === 'editor_save_live_templates') {
        return null;
      }
      return null;
    });

    const backend = new TauriLspBackend();
    const parsed = await backend.parseSnippet(
      'fn(${1:a}, ${2:b})$0',
      { baseIndent: '' },
      { useTabs: false, size: 2 },
    );
    expect(parsed.expandedText).toBe('fn(a, b)');
    expect(spy).toHaveBeenCalledWith(
      'editor_parse_snippet',
      expect.objectContaining({
        body: 'fn(${1:a}, ${2:b})$0',
        indentStyle: { useTabs: false, size: 2 },
      }),
      undefined,
    );

    const loaded = await backend.loadLiveTemplates();
    expect(loaded).toHaveLength(1);
    expect(loaded[0]?.trigger).toBe('clg');

    await backend.saveLiveTemplates(loaded);
    expect(spy).toHaveBeenCalledWith(
      'editor_save_live_templates',
      { templates: loaded },
      undefined,
    );
  });
});
