import type { EditorPosition, LanguageId } from './editor-backend.models';
import { buildEmmetCompletionItems } from './emmet-completion.helper';
import { previewSnippetExpanded } from './snippet-session.helper';
import {
  FileTextReader,
  resolveSymbolDefinitions,
  resolveSymbolHover,
} from './symbol-definition.helper';
import { BUILTIN_LIVE_TEMPLATES, camelFuzzyMatch } from './editor-intelligence.models';
import type {
  EditorCodeActionItem,
  EditorCodeLens,
  EditorCompletionItem,
  EditorHoverCard,
  EditorInlayHint,
  EditorIntelligenceProvider,
  EditorPeekLocation,
  EditorPeekMode,
  EditorSignatureHelp,
} from './editor-intelligence.models';

const JAVA_FALLBACK_KEYWORDS: readonly string[] = [
  'abstract',
  'boolean',
  'break',
  'case',
  'catch',
  'class',
  'continue',
  'default',
  'double',
  'else',
  'enum',
  'extends',
  'false',
  'final',
  'finally',
  'for',
  'if',
  'implements',
  'import',
  'instanceof',
  'int',
  'interface',
  'long',
  'new',
  'null',
  'package',
  'permits',
  'private',
  'protected',
  'public',
  'record',
  'return',
  'sealed',
  'static',
  'super',
  'switch',
  'synchronized',
  'this',
  'throw',
  'throws',
  'true',
  'try',
  'var',
  'void',
  'while',
  'yield',
];

const JAVA_FALLBACK_STDLIB: readonly {
  readonly label: string;
  readonly kind: string;
  readonly detail: string;
  readonly documentation: string;
}[] = [
  {
    label: 'String',
    kind: 'class',
    detail: 'java.lang.String',
    documentation: 'Immutable UTF-16 character sequence in `java.lang`.',
  },
  {
    label: 'Object',
    kind: 'class',
    detail: 'java.lang.Object',
    documentation: 'Root of the Java class hierarchy.',
  },
  {
    label: 'System',
    kind: 'class',
    detail: 'java.lang.System',
    documentation:
      'Standard input, output (`System.out`), error (`System.err`), and environment utilities.',
  },
  {
    label: 'List',
    kind: 'interface',
    detail: 'java.util.List<E>',
    documentation: 'Ordered collection interface in `java.util`.',
  },
  {
    label: 'ArrayList',
    kind: 'class',
    detail: 'java.util.ArrayList<E>',
    documentation: 'Resizable-array implementation of `java.util.List`.',
  },
  {
    label: 'Map',
    kind: 'interface',
    detail: 'java.util.Map<K, V>',
    documentation: 'Key-value mapping interface in `java.util`.',
  },
  {
    label: 'HashMap',
    kind: 'class',
    detail: 'java.util.HashMap<K, V>',
    documentation: 'Hash table implementation of `java.util.Map`.',
  },
  {
    label: 'Set',
    kind: 'interface',
    detail: 'java.util.Set<E>',
    documentation: 'Collection containing no duplicate elements in `java.util`.',
  },
  {
    label: 'Optional',
    kind: 'class',
    detail: 'java.util.Optional<T>',
    documentation: 'Container object which may or may not contain a non-null value.',
  },
  {
    label: 'Stream',
    kind: 'interface',
    detail: 'java.util.stream.Stream<T>',
    documentation: 'Sequence of elements supporting sequential and parallel aggregate operations.',
  },
  {
    label: 'Objects',
    kind: 'class',
    detail: 'java.util.Objects',
    documentation: 'Null-safe utility methods (`Objects.requireNonNull`, `Objects.equals`).',
  },
  {
    label: 'Collectors',
    kind: 'class',
    detail: 'java.util.stream.Collectors',
    documentation: 'Implementations of `Collector` for stream reductions.',
  },
  {
    label: 'CompletableFuture',
    kind: 'class',
    detail: 'java.util.concurrent.CompletableFuture<T>',
    documentation: 'Asynchronous `Future` supporting composable completion stages.',
  },
  {
    label: 'Path',
    kind: 'interface',
    detail: 'java.nio.file.Path',
    documentation: 'Cross-platform filesystem path abstraction (`Path.of(...)`).',
  },
  {
    label: 'Files',
    kind: 'class',
    detail: 'java.nio.file.Files',
    documentation: 'Static filesystem I/O utilities in `java.nio.file`.',
  },
  {
    label: 'Override',
    kind: 'interface',
    detail: '@java.lang.Override',
    documentation: 'Indicates a method declaration overrides a supertype method.',
  },
];

export class DefaultEditorIntelligenceProvider implements EditorIntelligenceProvider {
  constructor(private readonly readFile?: FileTextReader) {}

  async provideCompletions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    prefix: string,
    filePath?: string,
  ): Promise<readonly EditorCompletionItem[]> {
    if (text.includes('/**')) {
      const { buildJsDocTagCompletions } = await import('./jsdoc.helper');
      const jsDocTags = buildJsDocTagCompletions(text, language, pos);
      if (jsDocTags.length > 0) {
        return jsDocTags;
      }
    }

    const items: EditorCompletionItem[] = [];
    const seen = new Set<string>();
    const hasDot = prefix.includes('.');

    let inAngularTemplate = false;
    let semanticItems: readonly EditorCompletionItem[] = [];
    if (language === 'typeScript' || language === 'javaScript' || language === 'html') {
      const { isInsideAngularTemplatePosition, resolveAngularAndMemberCompletions } =
        await import('./angular-template-completion.helper');
      inAngularTemplate = isInsideAngularTemplatePosition(text, language, pos);
      semanticItems = await resolveAngularAndMemberCompletions(
        text,
        language,
        pos,
        prefix,
        filePath,
        this.readFile,
      );
      for (const item of semanticItems) {
        if (!seen.has(item.label)) {
          seen.add(item.label);
          items.push(item);
        }
      }
    }

    // Emmet live suggestions in HTML, Svelte, CSS, JSX/TSX, and Angular inline templates
    const emmetItems = buildEmmetCompletionItems(text, language, pos);
    for (const em of emmetItems) {
      if (!seen.has(em.label)) {
        items.push(em);
        seen.add(em.label);
      }
    }

    // Built-in Live Templates (preserving full $1/$0 snippet tabstops!)
    if (!hasDot && !inAngularTemplate) {
      for (const tpl of BUILTIN_LIVE_TEMPLATES) {
        if (tpl.languages.includes(language) && !seen.has(tpl.trigger)) {
          const preview = previewSnippetExpanded(tpl.body);
          items.push({
            label: tpl.trigger,
            kind: 'snippet',
            detail: `Live Template - ${tpl.description}`,
            documentation: `${tpl.description}\n\n\`\`\`${language}\n${preview}\n\`\`\``,
            insertText: tpl.body,
            isSnippet: true,
          });
          seen.add(tpl.trigger);
        }
      }
    }

    // Real postfix completions when line before caret ends with `<expr>.<trigger>`,
    // except inside Angular HTML template expressions where statement postfixes like `.try` are invalid.
    if (hasDot && !inAngularTemplate) {
      const lines = text.split('\n');
      const lineBefore = (lines[pos.line - 1] ?? '').slice(0, Math.max(0, pos.column - 1));
      const { buildPostfixCompletionItems } = await import('./postfix-completion.helper');
      const postfixItems = buildPostfixCompletionItems(lineBefore, language);
      items.push(...postfixItems);
    }

    // Python keywords & builtins fallback when offline or before LSP warms up
    if (language === 'python' && !hasDot) {
      for (const kw of PYTHON_COMPLETION_KEYWORDS) {
        if (!seen.has(kw)) {
          seen.add(kw);
          items.push({
            label: kw,
            kind: 'keyword',
            detail: 'Python keyword',
            documentation: `Python keyword \`${kw}\`.`,
            insertText: kw,
          });
        }
      }
      for (const builtin of PYTHON_COMPLETION_BUILTINS) {
        if (!seen.has(builtin.label)) {
          seen.add(builtin.label);
          items.push({
            label: builtin.label,
            kind: builtin.kind,
            detail: builtin.detail,
            documentation: builtin.doc,
            insertText: builtin.insertText,
            isSnippet: builtin.insertText.includes('$'),
          });
        }
      }
    }

    // Document identifiers (skip polluting member completions when semantic members were resolved)
    const shouldIncludeDocumentIdentifiers = !(hasDot && semanticItems.length > 0);
    if (shouldIncludeDocumentIdentifiers) {
      const regex = /[A-Za-z_$][A-Za-z0-9_$]*/g;
      let m = regex.exec(text);
      while (m) {
        const word = m[0];
        if (word.length >= 2 && !seen.has(word)) {
          seen.add(word);
          const kind = /^[A-Z]/.test(word) ? 'class' : 'variable';
          items.push({
            label: word,
            kind,
            detail: kind === 'class' ? 'Symbol / Type' : 'Identifier',
            documentation: `Local ${kind} \`${word}\` in active document.`,
            insertText: word,
          });
        }
        m = regex.exec(text);
      }
    }

    // Java keyword and core JDK stdlib completion fallback when jdtls is unavailable
    if (language === 'java' && !hasDot) {
      for (const kw of JAVA_FALLBACK_KEYWORDS) {
        if (!seen.has(kw)) {
          seen.add(kw);
          items.push({
            label: kw,
            kind: 'keyword',
            detail: 'Java keyword',
            documentation: `Java language keyword \`${kw}\`.`,
            insertText: kw,
          });
        }
      }
      for (const std of JAVA_FALLBACK_STDLIB) {
        if (!seen.has(std.label)) {
          seen.add(std.label);
          items.push({
            label: std.label,
            kind: std.kind,
            detail: std.detail,
            documentation: std.documentation,
            insertText: std.label,
          });
        }
      }
    }

    const dotIdx = prefix.lastIndexOf('.');
    const dotQuery = dotIdx >= 0 ? prefix.slice(dotIdx) : prefix;
    const memberQuery = dotIdx >= 0 ? prefix.slice(dotIdx + 1) : prefix;

    const scoreItem = (item: EditorCompletionItem): number => {
      if (hasDot && item.label.startsWith('.')) {
        return camelFuzzyMatch(dotQuery, item.label);
      }
      if (hasDot && item.replaceStartCol !== undefined) {
        return camelFuzzyMatch(prefix, item.label);
      }
      const query = hasDot ? memberQuery : prefix;
      if (!query) {
        // Right after `.` (e.g. `c.`), surface resolved semantic members instead of all doc words
        if (hasDot && !item.sortText) {
          return 0;
        }
        return item.sortText?.startsWith('0_') ? 120 : 80;
      }
      const base = camelFuzzyMatch(query, item.label);
      if (base <= 0) return 0;
      return item.sortText?.startsWith('0_')
        ? base + 40
        : item.sortText?.startsWith('1_')
          ? base + 20
          : base;
    };

    return items
      .map((item) => ({ item, score: scoreItem(item) }))
      .filter((entry) => entry.score > 0)
      .sort((a, b) => {
        if (b.score !== a.score) return b.score - a.score;
        const sa = a.item.sortText ?? a.item.label;
        const sb = b.item.sortText ?? b.item.label;
        return sa.localeCompare(sb) || a.item.label.localeCompare(b.item.label);
      })
      .slice(0, 32)
      .map((entry) => entry.item);
  }

  async provideHover(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
    filePath?: string,
  ): Promise<EditorHoverCard | null> {
    return resolveSymbolHover(text, language, filePath, pos, { readFile: this.readFile });
  }

  async provideSignatureHelp(
    text: string,
    _language: LanguageId,
    pos: EditorPosition,
  ): Promise<EditorSignatureHelp | null> {
    const lines = text.split('\n');
    const line = lines[pos.line - 1] ?? '';
    const before = line.slice(0, pos.column - 1);
    const callMatch = /([A-Za-z_$][A-Za-z0-9_$]*)\(([^()]*)$/.exec(before);
    if (!callMatch) {
      return null;
    }
    const fnName = callMatch[1] ?? '';
    const argText = callMatch[2] ?? '';
    const activeParameter = argText.split(',').length - 1;
    const declRegex = new RegExp(`(?:function|fn|def)?\\s*${fnName}\\s*\\(([^)]*)\\)`);
    const declMatch = declRegex.exec(text);
    const rawParams = declMatch?.[1]?.trim() ?? 'arg0: unknown, arg1?: unknown';
    const params = rawParams
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
    return {
      signatures: [
        {
          label: `${fnName}(${params.join(', ')})`,
          parameters: params,
          documentation: `Signature help for \`${fnName}\`.`,
        },
      ],
      activeSignature: 0,
      activeParameter: Math.max(0, Math.min(activeParameter, Math.max(0, params.length - 1))),
    };
  }

  async provideCodeActions(
    text: string,
    language: LanguageId,
    pos: EditorPosition,
  ): Promise<readonly EditorCodeActionItem[]> {
    const lines = text.split('\n');
    const line = lines[pos.line - 1] ?? '';
    const actions: EditorCodeActionItem[] = [];
    if (language === 'typeScript' || language === 'javaScript' || language === 'java') {
      const { buildJsDocCodeAction } = await import('./jsdoc.helper');
      const jsDocAction = buildJsDocCodeAction(text, language, pos);
      if (jsDocAction) {
        actions.push(jsDocAction);
      }
    }
    if (line.includes('var ')) {
      actions.push({
        id: 'quickfix.var-to-const',
        title: "Convert 'var' to 'const'",
        category: 'quickfix',
        replacement: {
          start: { line: pos.line, column: 1 },
          end: { line: pos.line, column: line.length + 1 },
          text: line.replace(/\bvar\b/, 'const'),
        },
      });
    }
    if (language === 'rust' && line.includes('.unwrap()')) {
      actions.push({
        id: 'quickfix.unwrap-to-expect',
        title: "Replace '.unwrap()' with '.expect(...)'",
        category: 'quickfix',
        replacement: {
          start: { line: pos.line, column: 1 },
          end: { line: pos.line, column: line.length + 1 },
          text: line.replace('.unwrap()', '.expect("expected value")'),
        },
      });
    }
    actions.push(
      {
        id: 'refactor.extract-const',
        title: 'Extract to constant / variable',
        category: 'refactor',
      },
      { id: 'refactor.rename', title: 'Rename symbol (F2)', category: 'refactor' },
      { id: 'source.organize-imports', title: 'Optimize Imports', category: 'source' },
      { id: 'source.format', title: 'Reformat Document', category: 'source' },
      { id: 'ai.explain-or-fix', title: 'Ask AI to explain or refactor selection', category: 'ai' },
    );
    return actions;
  }

  async providePeekLocations(
    text: string,
    filePath: string,
    pos: EditorPosition,
    mode: EditorPeekMode = 'definition',
  ): Promise<readonly EditorPeekLocation[]> {
    return resolveSymbolDefinitions(text, filePath, pos, {
      mode,
      readFile: this.readFile,
    });
  }

  provideInlayHints(text: string, language: LanguageId): readonly EditorInlayHint[] {
    if (language !== 'typeScript' && language !== 'javaScript' && language !== 'rust') {
      return [];
    }
    const lines = text.split('\n');
    const hints: EditorInlayHint[] = [];
    for (let i = 0; i < Math.min(lines.length, 400); i += 1) {
      const line = lines[i] ?? '';
      const constMatch = /^\s*(?:export\s+)?(?:const|let)\s+([a-zA-Z_$][\w$]*)\s*=\s*(.+)$/.exec(
        line,
      );
      if (constMatch && !line.includes(':')) {
        const rhs = (constMatch[2] ?? '').trim();
        const inferred =
          rhs.startsWith('"') || rhs.startsWith("'") || rhs.startsWith('`')
            ? ': string'
            : /^(?:true|false)\b/.test(rhs)
              ? ': boolean'
              : /^\d/.test(rhs)
                ? ': number'
                : rhs.startsWith('[')
                  ? ': readonly []'
                  : null;
        if (inferred) {
          const nameIdx = line.indexOf(constMatch[1] ?? '');
          hints.push({
            lineNumber: i + 1,
            column: nameIdx + (constMatch[1]?.length ?? 0) + 1,
            label: inferred,
            kind: 'type',
          });
        }
      }
    }
    return hints;
  }

  provideCodeLenses(text: string, language: LanguageId): readonly EditorCodeLens[] {
    if (
      language !== 'typeScript' &&
      language !== 'javaScript' &&
      language !== 'rust' &&
      language !== 'python'
    ) {
      return [];
    }
    const lines = text.split('\n');
    const lenses: EditorCodeLens[] = [];
    for (let i = 0; i < Math.min(lines.length, 400); i += 1) {
      const trimmed = (lines[i] ?? '').trim();
      const symMatch =
        /^(?:export\s+)?(?:pub\s+)?(?:async\s+)?(?:class|interface|function|fn|def|struct|trait)\s+([A-Za-z_]\w*)/.exec(
          trimmed,
        );
      if (symMatch?.[1]) {
        const name = symMatch[1];
        const refs = Math.max(0, (text.match(new RegExp(`\\b${name}\\b`, 'g'))?.length ?? 1) - 1);
        lenses.push({
          lineNumber: i + 1,
          label: `${refs} ${refs === 1 ? 'reference' : 'references'}`,
          commandId: 'editor.peekReferences',
          payload: name,
        });
      }
      if (
        trimmed.startsWith('#[test]') ||
        trimmed.startsWith('#[tokio::test]') ||
        /^(?:it|test)\(/.test(trimmed) ||
        (language === 'python' && /^(?:async\s+)?def\s+test_[A-Za-z0-9_]*\s*\(/.test(trimmed))
      ) {
        lenses.push({
          lineNumber: i + 1,
          label: 'Run Test | Debug',
          commandId: 'test.runAtLine',
          payload: String(i + 1),
        });
      }
    }
    return lenses;
  }

  provideGhostCompletion(): string | null {
    return null;
  }
}

const PYTHON_COMPLETION_KEYWORDS: readonly string[] = [
  'False',
  'None',
  'True',
  'and',
  'as',
  'assert',
  'async',
  'await',
  'break',
  'case',
  'class',
  'continue',
  'def',
  'del',
  'elif',
  'else',
  'except',
  'finally',
  'for',
  'from',
  'global',
  'if',
  'import',
  'in',
  'is',
  'lambda',
  'match',
  'nonlocal',
  'not',
  'or',
  'pass',
  'raise',
  'return',
  'try',
  'while',
  'with',
  'yield',
];

const PYTHON_COMPLETION_BUILTINS: readonly {
  readonly label: string;
  readonly kind: string;
  readonly detail: string;
  readonly doc: string;
  readonly insertText: string;
}[] = [
  {
    label: 'print',
    kind: 'function',
    detail: '(*values: object, sep=" ", end="\\n") -> None',
    doc: 'Print objects to the text stream.',
    insertText: 'print($1)$0',
  },
  {
    label: 'len',
    kind: 'function',
    detail: '(obj: Sized) -> int',
    doc: 'Return the number of items in a container.',
    insertText: 'len($1)$0',
  },
  {
    label: 'range',
    kind: 'function',
    detail: '(start: int, stop?: int, step?: int) -> range',
    doc: 'Return an immutable sequence of numbers.',
    insertText: 'range($1)$0',
  },
  {
    label: 'enumerate',
    kind: 'function',
    detail: '(iterable: Iterable[T], start: int = 0) -> enumerate[T]',
    doc: 'Yield pairs containing a count and a value from iterable.',
    insertText: 'enumerate($1)$0',
  },
  {
    label: 'isinstance',
    kind: 'function',
    detail: '(obj: object, class_or_tuple) -> bool',
    doc: 'Return whether an object is an instance of a class or subclass.',
    insertText: 'isinstance(${1:obj}, ${2:type})$0',
  },
  {
    label: 'zip',
    kind: 'function',
    detail: '(*iterables, strict: bool = False)',
    doc: 'Iterate over several iterables in parallel.',
    insertText: 'zip($1)$0',
  },
  {
    label: 'sorted',
    kind: 'function',
    detail: '(iterable: Iterable[T], *, key=None, reverse=False) -> list[T]',
    doc: 'Return a new sorted list from the items in iterable.',
    insertText: 'sorted($1)$0',
  },
  {
    label: 'list',
    kind: 'class',
    detail: 'class list[T]',
    doc: 'Built-in mutable sequence.',
    insertText: 'list',
  },
  {
    label: 'dict',
    kind: 'class',
    detail: 'class dict[K, V]',
    doc: 'Built-in mapping type.',
    insertText: 'dict',
  },
  {
    label: 'set',
    kind: 'class',
    detail: 'class set[T]',
    doc: 'Built-in unordered collection of unique elements.',
    insertText: 'set',
  },
  {
    label: 'tuple',
    kind: 'class',
    detail: 'class tuple[T, ...]',
    doc: 'Built-in immutable sequence.',
    insertText: 'tuple',
  },
  {
    label: 'str',
    kind: 'class',
    detail: 'class str',
    doc: 'Built-in Unicode string type.',
    insertText: 'str',
  },
  {
    label: 'int',
    kind: 'class',
    detail: 'class int',
    doc: 'Built-in integer type.',
    insertText: 'int',
  },
  {
    label: 'float',
    kind: 'class',
    detail: 'class float',
    doc: 'Built-in floating-point number type.',
    insertText: 'float',
  },
  {
    label: 'bool',
    kind: 'class',
    detail: 'class bool',
    doc: 'Built-in boolean type.',
    insertText: 'bool',
  },
  {
    label: 'Exception',
    kind: 'class',
    detail: 'class Exception(BaseException)',
    doc: 'Common base class for all non-exit exceptions.',
    insertText: 'Exception',
  },
];
