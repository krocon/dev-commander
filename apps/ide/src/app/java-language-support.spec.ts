import { TestBed } from '@angular/core/testing';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { TauriLspBackend } from './core/backend/tauri-domain-backends';
import {
  JavaEnvironmentInfo,
  LSP_BACKEND_API,
  LspBackendApi,
  LspService,
} from '@dev-commander/ide-workbench/lsp-service';
import {
  DefaultEditorIntelligenceProvider,
  EDITOR_LANGUAGE_OPTIONS,
  InMemoryEditorBackend,
  LiveTemplateRegistryService,
  buildJsDocTagCompletions,
  buildPostfixCompletionItems,
  computeJsDocEnterAction,
  detectLanguageFromPath,
  expandPostfixClient,
  highlightLineInMemory,
  isJsDocLanguage,
} from '@dev-commander/super-editor';
import { ICON_REGISTRY, resolveFileIcon } from '@dev-commander/ui-kit';

interface MockTauriInternals {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
}

const g = globalThis as unknown as { __TAURI_INTERNALS__?: MockTauriInternals };

describe('Prompt 006: Java Language Support (Tree-sitter, jdtls, Javadoc & Templates)', () => {
  afterEach(() => {
    delete g.__TAURI_INTERNALS__;
  });

  it('detects .java files, registers crisp java icon, and uses 4-space default indentation', async () => {
    expect(detectLanguageFromPath('src/main/java/com/acme/OrderService.java')).toBe('java');
    expect(EDITOR_LANGUAGE_OPTIONS.some((opt) => opt.id === 'java')).toBe(true);

    expect(ICON_REGISTRY.java).toBeDefined();
    expect(resolveFileIcon('src/main/java/com/acme/OrderService.java')).toEqual({
      icon: 'java',
      tone: 'danger',
      variant: 'java',
    });
    expect(resolveFileIcon('pom.xml')).toEqual({
      icon: 'package',
      tone: 'danger',
      variant: 'java',
    });
    expect(resolveFileIcon('build.gradle.kts')).toEqual({
      icon: 'package',
      tone: 'danger',
      variant: 'java',
    });

    const backend = new InMemoryEditorBackend();
    const opened = await backend.openBuffer(
      '/workspace/src/Main.java',
      'public record Main(String name) {}\n',
    );
    expect(opened.language).toBe('java');
    expect(opened.indentStyle).toEqual({ useTabs: false, size: 4 });

    const spans = highlightLineInMemory(
      'java',
      'public sealed interface Shape permits Circle {}',
      0,
      80,
    );
    expect(spans.some((s) => s.tokenKind === 'keyword')).toBe(true);
    const annSpans = highlightLineInMemory('java', '@Override', 0, 40);
    expect(annSpans.some((s) => s.tokenKind === 'type')).toBe(true);
  });

  it('provides Javadoc @tag completions and Enter continuation inside /** ... */', () => {
    expect(isJsDocLanguage('java')).toBe(true);

    const doc = [
      '/**',
      ' * Calculates order total.',
      ' * @',
      ' */',
      'public double calculate(int qty) {',
      '    return qty * 10.0;',
      '}',
    ].join('\n');

    const tags = buildJsDocTagCompletions(doc, 'java', { line: 3, column: 5 });
    const labels = tags.map((t) => t.label);
    expect(labels).toContain('@param');
    expect(labels).toContain('@return');
    expect(labels).toContain('@throws');
    expect(labels).toContain('@see');
    expect(labels).toContain('@deprecated');
    expect(labels).toContain('@since');

    const enterEdit = computeJsDocEnterAction(doc, 2, 27, 'java');
    expect(enterEdit).not.toBeNull();
    expect(enterEdit?.text).toContain('* ');
  });

  it('expands all 19+ Java postfix templates with $1/$0 snippet bodies', () => {
    const expectedTriggers = [
      '.sout',
      '.soutv',
      '.serr',
      '.var',
      '.field',
      '.if',
      '.else',
      '.null',
      '.nn',
      '.for',
      '.fori',
      '.forr',
      '.return',
      '.try',
      '.opt',
      '.cast',
      '.synchronized',
      '.switch',
      '.lambda',
    ];

    const allItems = buildPostfixCompletionItems('    users.', 'java');
    const labels = allItems.map((i) => i.label);
    for (const trigger of expectedTriggers) {
      expect(labels, `missing postfix trigger ${trigger}`).toContain(trigger);
      const item = allItems.find((i) => i.label === trigger);
      expect(item?.isSnippet).toBe(true);
      expect(item?.insertText).toMatch(/\$(?:0|1|\{1:)/);
      const clientExpanded = expandPostfixClient(`    users${trigger}`, 'java');
      expect(clientExpanded, `expandPostfixClient failed for ${trigger}`).not.toBeNull();
    }
  });

  it('registers Java live templates and provides Java keyword/JDK stdlib completion fallback', async () => {
    TestBed.configureTestingModule({});
    const registry = TestBed.inject(LiveTemplateRegistryService);
    const javaTemplates = registry.templatesForLanguage('java').map((t) => t.trigger);

    for (const trigger of ['psvm', 'sout', 'soutv', 'fori', 'iter', 'rec', 'junit']) {
      expect(javaTemplates, `missing Java live template ${trigger}`).toContain(trigger);
    }

    const psvm = registry.buildCompletionItems('java', 'psv');
    expect(psvm.some((i) => i.label === 'psvm' && i.isSnippet)).toBe(true);

    const provider = new DefaultEditorIntelligenceProvider();
    const stdCompletions = await provider.provideCompletions(
      'public class App {\n    Opt\n}\n',
      'java',
      { line: 2, column: 8 },
      'Opt',
    );
    expect(stdCompletions.some((c) => c.label === 'Optional')).toBe(true);

    const kwCompletions = await provider.provideCompletions(
      'public sea',
      'java',
      { line: 1, column: 11 },
      'sea',
    );
    expect(kwCompletions.some((c) => c.label === 'sealed' && c.kind === 'keyword')).toBe(true);
  });

  it('wires lsp_detect_java_env, lsp_clean_java_workspace_cache, and lsp_java_classfile_contents in TauriLspBackend & LspService', async () => {
    const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
    const mockEnv: JavaEnvironmentInfo = {
      workspaceRoot: '/workspace/java-demo',
      workspaceTrusted: false,
      jdk: {
        javaHome: '/Library/Java/JavaVirtualMachines/temurin-21.jdk/Contents/Home',
        javaBinary: '/Library/Java/JavaVirtualMachines/temurin-21.jdk/Contents/Home/bin/java',
        majorVersion: 21,
        versionString: '21.0.4',
        source: 'JAVA_HOME',
        supported: true,
      },
      jdkVersionValid: true,
      jdtls: {
        mode: 'wrapperScript',
        command: '/opt/homebrew/bin/jdtls',
        launcherJar: null,
        configDir: null,
        source: 'PATH',
      },
      buildTool: 'maven',
      mavenImportEnabled: false,
      gradleImportEnabled: false,
      dataDir: '/tmp/cache/dev-commander/jdtls/0123456789abcdef',
      ready: true,
      installHint: 'brew install jdtls',
      warnings: ['Workspace is in Restricted Mode'],
    };

    g.__TAURI_INTERNALS__ = {
      invoke: vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
        calls.push({ cmd, args });
        if (cmd === 'lsp_detect_java_env') return mockEnv;
        if (cmd === 'lsp_clean_java_workspace_cache') return true;
        if (cmd === 'lsp_java_classfile_contents') {
          return 'package java.lang;\npublic final class String {}\n';
        }
        return [];
      }),
    };

    const tauriBackend = new TauriLspBackend();
    tauriBackend.setWorkspaceRoot('/workspace/java-demo');

    TestBed.configureTestingModule({
      providers: [{ provide: LSP_BACKEND_API, useValue: tauriBackend as LspBackendApi }],
    });
    const lspService = TestBed.inject(LspService);

    const detected = await lspService.detectJavaEnvironment('/workspace/java-demo');
    expect(detected?.jdkVersionValid).toBe(true);
    expect(detected?.mavenImportEnabled).toBe(false);
    expect(lspService.javaEnvironment()?.dataDir).toContain('dev-commander/jdtls/');

    const cleaned = await lspService.cleanJavaWorkspaceCache('/workspace/java-demo');
    expect(cleaned).toBe(true);

    const source = await lspService.requestJavaClassfileContents(
      'jdt://contents/java.base/java.lang/String.class',
    );
    expect(source).toContain('public final class String');

    // Non-jdt:// URIs must short-circuit without invoking IPC
    const rejected = await lspService.requestJavaClassfileContents('file:///etc/passwd');
    expect(rejected).toBeNull();

    expect(calls.map((c) => c.cmd)).toEqual([
      'lsp_detect_java_env',
      'lsp_clean_java_workspace_cache',
      'lsp_java_classfile_contents',
    ]);
  });
});
