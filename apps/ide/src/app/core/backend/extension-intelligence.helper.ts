import type {
  ExtensionCodeActionDto,
  ExtensionCompletionDto,
  ExtensionDocumentSnapshot,
  ExtensionHoverDto,
  ExtensionPositionDto,
} from '@dev-commander/ide-workbench/tokens';
import type { EditorPosition } from '@dev-commander/super-editor/core';

export interface ExtensionIntelligenceHost {
  loadedExtensions(): readonly unknown[];
  hasWasmExtensions?(): boolean;
  provideCompletions(
    doc: ExtensionDocumentSnapshot,
    pos: ExtensionPositionDto,
  ): Promise<readonly ExtensionCompletionDto[]>;
  provideHover(
    doc: ExtensionDocumentSnapshot,
    pos: ExtensionPositionDto,
  ): Promise<readonly ExtensionHoverDto[]>;
  provideCodeActions(
    doc: ExtensionDocumentSnapshot,
    line: number,
  ): Promise<readonly ExtensionCodeActionDto[]>;
}

export function extractHoverSymbol(text: string, pos: EditorPosition): string {
  const line = text.split('\n')[pos.line - 1] ?? '';
  const scalars = Array.from(line);
  const idx = Math.max(0, Math.min(pos.column - 1, Math.max(0, scalars.length - 1)));
  let start = idx;
  let end = idx;
  while (start > 0 && /[A-Za-z0-9_$]/.test(scalars[start - 1] ?? '')) start -= 1;
  while (end < scalars.length && /[A-Za-z0-9_$]/.test(scalars[end] ?? '')) end += 1;
  return scalars.slice(start, end).join('') || 'symbol';
}

export function extractDebugHoverExpression(text: string, pos: EditorPosition): string | null {
  const line = text.split('\n')[pos.line - 1] ?? '';
  const scalars = Array.from(line);
  if (scalars.length === 0) {
    return null;
  }
  const idx = Math.max(0, Math.min(pos.column - 1, scalars.length - 1));
  if (!/[A-Za-z0-9_$]/.test(scalars[idx] ?? '')) {
    return null;
  }
  let start = idx;
  let end = idx;
  while (start > 0 && /[A-Za-z0-9_$.]/.test(scalars[start - 1] ?? '')) {
    start -= 1;
  }
  while (end < scalars.length && /[A-Za-z0-9_$]/.test(scalars[end] ?? '')) {
    end += 1;
  }
  const expr = scalars
    .slice(start, end)
    .join('')
    .replace(/^\.+|\.+$/g, '');
  if (!expr || /^\d/.test(expr)) {
    return null;
  }
  return expr;
}

export function hashTextContentFnv1a(text: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    hash ^= text.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }
  return `${text.length}:${hash.toString(16).padStart(8, '0')}`;
}
