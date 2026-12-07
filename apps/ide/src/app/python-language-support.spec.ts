import { TestBed } from '@angular/core/testing';
import { LspService, PythonEnvDiscoveryResult } from '@dev-commander/ide-workbench';
import {
  DefaultEditorIntelligenceProvider,
  EDITOR_LANGUAGE_OPTIONS,
  InMemoryEditorBackend,
  LiveTemplateRegistryService,
  buildPostfixCompletionItems,
  detectLanguageFromPath,
  detectLanguageFromShebang,
  expandPostfixClient,
  extractOutlineClient,
} from '@dev-commander/super-editor';
import { isValidIconName, resolveFileIcon } from '@dev-commander/ui-kit';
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

describe('Prompt 005: Python Language Support (Detection, Icons, Postfix, Live Templates & LSP IPC)', () => {
  afterEach(() => {
    delete (window as unknown as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__;
  });

  it('detects .py, .pyi, .pyw extensions and python shebang lines', () => {
    expect(detectLanguageFromPath('src/service.py')).toBe('python');
    expect(detectLanguageFromPath('stubs/client.pyi')).toBe('python');
    expect(detectLanguageFromPath('gui/launcher.pyw')).toBe('python');
    expect(detectLanguageFromShebang('#!/usr/bin/env python3')).toBe('python');
    expect(detectLanguageFromShebang('#!/usr/bin/python -u')).toBe('python');
    expect(detectLanguageFromPath('bin/deploy', '#!/usr/bin/env python3')).toBe('python');
    expect(EDITOR_LANGUAGE_OPTIONS.some((opt) => opt.id === 'python')).toBe(true);
  });

  it('registers crisp python SVG icon and resolves .py/.pyi/.pyw file icons', () => {
    expect(isValidIconName('python')).toBe(true);
    expect(resolveFileIcon('src/main.py')).toEqual({
      icon: 'python',
      tone: 'accent',
      variant: 'py',
    });
    expect(resolveFileIcon('stubs/types.pyi').icon).toBe('python');
    expect(resolveFileIcon('tools/tray.pyw').icon).toBe('python');
  });

  it('provides all 14 Python postfix templates with snippet tabstops', () => {
    const triggers = [
      '.print',
      '.if',
      '.not',
      '.for',
      '.fori',
      '.len',
      '.none',
      '.notnull',
      '.return',
      '.var',
      '.await',
      '.try',
      '.with',
      '.list',
    ];

    const allItems = buildPostfixCompletionItems('    items.', 'python');
    expect(allItems.length).toBe(14);

    for (const trigger of triggers) {
      const item = allItems.find((entry) => entry.label === trigger);
      expect(item, `missing Python postfix template ${trigger}`).toBeDefined();
      expect(item?.isSnippet).toBe(true);
      expect(item?.insertText).toContain('$0');

      const clientExp = expandPostfixClient(`    items${trigger}`, 'python');
      expect(clientExp, `missing expandPostfixClient for ${trigger}`).not.toBeNull();
    }

    const fori = allItems.find((entry) => entry.label === '.fori');
    expect(fori?.insertText).toContain('enumerate(items)');
    expect(fori?.insertText).toContain('${1:i}');
    expect(fori?.insertText).toContain('${2:item}');
  });

  it('registers Python live templates and DefaultEditorIntelligenceProvider keywords/builtins fallback', async () => {
    const registry = TestBed.inject(LiveTemplateRegistryService);
    const pyTemplates = registry.templatesForLanguage('python');
    const triggers = pyTemplates.map((tpl) => tpl.trigger);

    for (const required of ['def', 'adef', 'cls', 'dcls', 'main', 'pytest', 'try']) {
      expect(triggers, `missing Python live template ${required}`).toContain(required);
    }

    const defItems = registry.buildCompletionItems('python', 'def');
    expect(defItems.some((item) => item.label === 'def' && item.isSnippet)).toBe(true);

    const provider = new DefaultEditorIntelligenceProvider();
    const completions = await provider.provideCompletions(
      'def run():\n    pr',
      'python',
      { line: 2, column: 7 },
      'pr',
    );
    expect(completions.some((item) => item.label === 'print' && item.kind === 'function')).toBe(
      true,
    );

    const kwCompletions = await provider.provideCompletions(
      'as',
      'python',
      { line: 1, column: 3 },
      'as',
    );
    expect(kwCompletions.some((item) => item.label === 'async' && item.kind === 'keyword')).toBe(
      true,
    );
  });

  it('auto-indents 4 spaces after colon and extracts Python outline in InMemoryEditorBackend', async () => {
    const backend = new InMemoryEditorBackend();
    const buf = await backend.createBuffer({
      title: 'pipeline.py',
      path: '/repo/pipeline.py',
      text: 'def run(items: list[str]) -> None:',
    });
    expect(buf.language).toBe('python');
    expect(buf.indentStyle.size).toBe(4);

    await backend.setCaret(buf.id, { line: 1, column: 35 });
    await backend.insertNewline(buf.id);
    expect(await backend.getBufferText(buf.id)).toBe('def run(items: list[str]) -> None:\n    ');

    const outline = extractOutlineClient(
      'class Worker:\n    async def execute(self, x: int) -> str:\n        return str(x)\n',
      'python',
    );
    expect(outline.length).toBe(1);
    expect(outline[0]?.name).toBe('Worker');
    expect(outline[0]?.kind).toBe('class');
    expect(outline[0]?.children[0]?.name).toBe('execute');
    expect(outline[0]?.children[0]?.kind).toBe('method');
  });

  it('wires TauriLspBackend.detectPythonEnvironment to lsp_detect_python_env IPC command', async () => {
    const mockResult: PythonEnvDiscoveryResult = {
      selected: {
        pythonPath: '/repo/.venv/bin/python3',
        envName: '.venv',
        source: 'workspaceVenv',
        version: '3.12.4',
        isVirtualEnv: true,
        workspaceLocal: true,
        trusted: true,
        sitePackages: '/repo/.venv/lib/python3.12/site-packages',
      },
      candidates: [],
      workspaceTrusted: true,
      restrictedSkippedLocalVenvs: [],
    };
    const spy = installTauriInvokeSpy(() => mockResult);

    const backend = new TauriLspBackend();
    backend.setWorkspaceRoot('/repo');
    const result = await backend.detectPythonEnvironment('/repo', null);

    expect(spy).toHaveBeenCalledTimes(1);
    expect(spy.mock.calls[0]?.[0]).toBe('lsp_detect_python_env');
    expect(spy.mock.calls[0]?.[1]).toEqual({
      workspaceRoot: '/repo',
      explicitPythonPath: null,
      configDir: null,
    });
    expect(result.selected?.pythonPath).toBe('/repo/.venv/bin/python3');
    expect(result.workspaceTrusted).toBe(true);

    const service = TestBed.inject(LspService);
    const fallbackRes = await service.detectPythonEnvironment('/repo');
    expect(fallbackRes.selected?.pythonPath).toBe('/usr/bin/python3');
    expect(service.pythonEnvironment()?.selected?.source).toBe('systemPath');
  });
});
