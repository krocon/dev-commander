import { Injectable, computed, signal } from '@angular/core';
import { LanguageId } from './editor-backend.api';
import {
  BUILTIN_LIVE_TEMPLATES,
  EditorCompletionItem,
  EditorLiveTemplate,
} from './editor-intelligence.models';
import { previewSnippetExpanded } from './snippet-session.helper';

export interface RegisteredLiveTemplate extends EditorLiveTemplate {
  readonly source: 'builtin' | 'user' | 'imported';
  readonly enabled: boolean;
}

export interface ImportedLiveTemplateInput {
  readonly prefix: string;
  readonly body: string | readonly string[];
  readonly description?: string;
  readonly scope?: string;
}

const EXTENDED_BUILTIN_TEMPLATES: readonly EditorLiveTemplate[] = [
  ...BUILTIN_LIVE_TEMPLATES,
  {
    trigger: 'fn',
    description: 'Named function declaration',
    languages: ['typeScript', 'javaScript'],
    body: 'function ${1:name}(${2:params}) {\n  $0\n}',
  },
  {
    trigger: 'forof',
    description: 'For..of loop over iterable',
    languages: ['typeScript', 'javaScript'],
    body: 'for (const ${1:item} of ${2:items}) {\n  $0\n}',
  },
  {
    trigger: 'tryc',
    description: 'Try / catch error block',
    languages: ['typeScript', 'javaScript'],
    body: 'try {\n  $1\n} catch (${2:err}) {\n  $0\n}',
  },
  {
    trigger: 'imp',
    description: 'ES module named import',
    languages: ['typeScript', 'javaScript'],
    body: "import { ${2:symbol} } from '${1:module}';$0",
  },
  {
    trigger: 'rfn',
    description: 'Rust public function',
    languages: ['rust'],
    body: 'pub fn ${1:name}(${2:args}) -> ${3:Result<(), Error>} {\n    $0\n}',
  },
  {
    trigger: 'rimpl',
    description: 'Rust impl block',
    languages: ['rust'],
    body: 'impl ${1:TypeName} {\n    $0\n}',
  },
  {
    trigger: 'record',
    description: 'Java 21 record declaration',
    languages: ['java'],
    body: 'public record ${1:Name}(${2:String id}) {\n    $0\n}',
  },
  {
    trigger: 'jtest',
    description: 'JUnit 5 @Test method',
    languages: ['java'],
    body: '@Test\nvoid ${1:testName}() {\n    $0\n}',
  },
  {
    trigger: 'logger',
    description: 'SLF4J static final Logger field',
    languages: ['java'],
    body: 'private static final Logger log = LoggerFactory.getLogger(${1:ClassName}.class);$0',
  },
];

function mapScopeToLanguages(scope?: string): readonly LanguageId[] {
  if (!scope || !scope.trim()) {
    return ['typeScript', 'javaScript', 'java', 'rust', 'html', 'css', 'sql'];
  }
  const parts = scope
    .toLowerCase()
    .split(/[,\s]+/)
    .filter(Boolean);
  const out = new Set<LanguageId>();
  for (const p of parts) {
    if (p.includes('typescript') || p === 'ts' || p === 'tsx') out.add('typeScript');
    if (p.includes('javascript') || p === 'js' || p === 'jsx') out.add('javaScript');
    if (p === 'java') out.add('java');
    if (p === 'rust' || p === 'rs') out.add('rust');
    if (p === 'html' || p === 'htm') out.add('html');
    if (p === 'css' || p === 'scss' || p === 'less') out.add('css');
    if (p === 'sql') out.add('sql');
    if (p === 'json' || p === 'jsonc') out.add('json');
    if (p === 'markdown' || p === 'md') out.add('markdown');
  }
  return out.size > 0 ? [...out] : ['typeScript', 'javaScript'];
}

/**
 * Central Live Template registry merging Builtin Templates, User/Workspace Templates
 * (`<config_dir>/live-templates.json`), and imported VS Code / WebStorm snippets from `dc-ext`.
 */
@Injectable({ providedIn: 'root' })
export class LiveTemplateRegistryService {
  private readonly builtinOverrides = signal<ReadonlyMap<string, boolean>>(new Map());
  private readonly userTemplatesSignal = signal<readonly RegisteredLiveTemplate[]>([]);
  private readonly importedTemplatesSignal = signal<readonly RegisteredLiveTemplate[]>([]);

  readonly allTemplates = computed<readonly RegisteredLiveTemplate[]>(() => {
    const overrides = this.builtinOverrides();
    const builtins: RegisteredLiveTemplate[] = EXTENDED_BUILTIN_TEMPLATES.map((tpl) => ({
      ...tpl,
      source: 'builtin',
      enabled: overrides.get(tpl.trigger) ?? true,
    }));
    return [...this.userTemplatesSignal(), ...this.importedTemplatesSignal(), ...builtins];
  });

  setUserTemplates(templates: readonly RegisteredLiveTemplate[]): void {
    this.userTemplatesSignal.set(
      templates.map((t) => ({
        ...t,
        source: 'user',
        enabled: t.enabled ?? true,
      })),
    );
  }

  upsertUserTemplate(template: Omit<RegisteredLiveTemplate, 'source'>): void {
    this.userTemplatesSignal.update((list) => {
      const entry: RegisteredLiveTemplate = { ...template, source: 'user' };
      const idx = list.findIndex((t) => t.trigger === template.trigger);
      if (idx >= 0) {
        return list.map((t, i) => (i === idx ? entry : t));
      }
      return [entry, ...list];
    });
  }

  removeUserTemplate(trigger: string): void {
    this.userTemplatesSignal.update((list) => list.filter((t) => t.trigger !== trigger));
  }

  setTemplateEnabled(trigger: string, enabled: boolean): void {
    const hasUser = this.userTemplatesSignal().some((t) => t.trigger === trigger);
    if (hasUser) {
      this.userTemplatesSignal.update((list) =>
        list.map((t) => (t.trigger === trigger ? { ...t, enabled } : t)),
      );
      return;
    }
    const hasImported = this.importedTemplatesSignal().some((t) => t.trigger === trigger);
    if (hasImported) {
      this.importedTemplatesSignal.update((list) =>
        list.map((t) => (t.trigger === trigger ? { ...t, enabled } : t)),
      );
      return;
    }
    this.builtinOverrides.update((prev) => {
      const next = new Map(prev);
      next.set(trigger, enabled);
      return next;
    });
  }

  registerImportedSnippets(snippets: readonly ImportedLiveTemplateInput[]): void {
    const normalized: RegisteredLiveTemplate[] = snippets
      .filter((s) => s.prefix.trim().length > 0)
      .map((s) => ({
        trigger: s.prefix.trim(),
        description: s.description?.trim() || `Imported snippet '${s.prefix.trim()}'`,
        languages: mapScopeToLanguages(s.scope),
        body: typeof s.body === 'string' ? s.body : s.body.join('\n'),
        source: 'imported',
        enabled: true,
      }));
    this.importedTemplatesSignal.set(normalized);
  }

  templatesForLanguage(language: LanguageId): readonly RegisteredLiveTemplate[] {
    return this.allTemplates().filter((tpl) => tpl.enabled && tpl.languages.includes(language));
  }

  buildCompletionItems(language: LanguageId, wordPrefix: string): readonly EditorCompletionItem[] {
    const q = wordPrefix.toLowerCase();
    const seen = new Set<string>();
    const results: EditorCompletionItem[] = [];

    for (const tpl of this.templatesForLanguage(language)) {
      if (seen.has(tpl.trigger)) continue;
      if (q.length > 0 && !tpl.trigger.toLowerCase().startsWith(q)) continue;
      seen.add(tpl.trigger);
      const preview = previewSnippetExpanded(tpl.body);
      results.push({
        label: tpl.trigger,
        kind: 'snippet',
        labelDetails: {
          detail: ` ${tpl.description}`,
          description: tpl.source === 'builtin' ? 'Live Template' : `Template (${tpl.source})`,
        },
        detail: `Live Template: ${tpl.description}`,
        documentation: `${tpl.description}\n\n\`\`\`${language}\n${preview}\n\`\`\``,
        insertText: tpl.body,
        isSnippet: true,
      });
    }
    return results;
  }
}
