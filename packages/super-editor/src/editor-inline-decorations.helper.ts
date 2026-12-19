import type { LanguageId } from './editor-backend.models';
import type { EditorCodeLens, EditorInlayHint } from './editor-intelligence.models';

/**
 * Pure client-side heuristic inlay hints used synchronously when no LSP server
 * has cached hints for the active file yet.
 */
export function computeClientInlayHints(
  text: string,
  language: LanguageId,
): readonly EditorInlayHint[] {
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

/**
 * Pure client-side heuristic code lenses used synchronously when no LSP server
 * has cached lenses for the active file yet.
 */
export function computeClientCodeLenses(
  text: string,
  language: LanguageId,
): readonly EditorCodeLens[] {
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
