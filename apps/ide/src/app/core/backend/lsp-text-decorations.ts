import type { LspCodeLens, LspInlayHint } from '@dev-commander/ide-workbench/lsp-service';
import type { EditorCodeLens, EditorInlayHint } from '@dev-commander/super-editor/core';

/**
 * Which document lines a text holds that the editor passed to a decoration provider: the whole
 * document, or the visible lines of a buffer without a full-text mirror together with their
 * document line numbers.
 */
export interface TextLineSpan {
  readonly firstLine: number;
  readonly lastLine: number;
  /** 1-based line inside the text for a document line; `undefined` when the text lacks it. */
  readonly textLineOf: (documentLine: number) => number | undefined;
}

export function textLineSpan(text: string, lineNumbers?: readonly number[]): TextLineSpan {
  const firstLine = lineNumbers?.[0];
  const lastLine = lineNumbers?.at(-1);
  if (!lineNumbers || firstLine === undefined || lastLine === undefined) {
    const lineCount = Math.max(1, text.split('\n').length);
    return {
      firstLine: 1,
      lastLine: lineCount,
      textLineOf: (line) => (line >= 1 && line <= lineCount ? line : undefined),
    };
  }
  const textLines = new Map(lineNumbers.map((line, index) => [line, index + 1]));
  return { firstLine, lastLine, textLineOf: (line) => textLines.get(line) };
}

/**
 * Language-server decorations (document line numbers) reduced to the lines `span` holds and
 * renumbered to lines of its text, which is how the editor expects a provider to answer.
 */
export function decorationsInText<T extends { readonly lineNumber: number }>(
  decorations: readonly T[],
  span: TextLineSpan,
): readonly T[] {
  const inText: T[] = [];
  for (const decoration of decorations) {
    const lineNumber = span.textLineOf(decoration.lineNumber);
    if (lineNumber !== undefined) {
      inText.push(
        lineNumber === decoration.lineNumber ? decoration : { ...decoration, lineNumber },
      );
    }
  }
  return inText;
}

export function toEditorInlayHint(hint: LspInlayHint): EditorInlayHint {
  return {
    lineNumber: hint.position.line,
    column: hint.position.column,
    label: hint.label,
    kind: hint.kind === 'parameter' ? 'parameter' : 'type',
  };
}

export function toEditorCodeLens(lens: LspCodeLens): EditorCodeLens {
  return {
    lineNumber: lens.range.start.line,
    label: lens.title,
    commandId: lens.command ?? 'editor.peekReferences',
  };
}
