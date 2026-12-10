import { EditorPosition, TextSafetyFinding, ViewportFrame } from './editor-backend.models';
import { codePointToUtf16Index, sliceCodePoints } from './editor-hit-test';
import {
  EditorBreakpoint,
  EditorCompletionItem,
  EditorGitHunk,
  EditorInlineDiagnostic,
} from './editor-intelligence.models';

export const NORMAL_SR_WINDOW_RADIUS = 3;
export const OPTIMIZED_SR_WINDOW_RADIUS = 25;
const MAX_MIRRORED_LINE_CHARS = 2048;
const LONG_LINE_CARET_RADIUS = 128;

export interface ScreenReaderTextareaState {
  readonly value: string;
  readonly selectionStart: number;
  readonly selectionEnd: number;
  readonly windowStartLine: number;
  readonly windowEndLine: number;
  readonly lineNumbers: readonly number[];
  readonly lineSliceOffsets: readonly number[];
  readonly lineUtf16Starts: readonly number[];
  readonly lineTexts: readonly string[];
}

export interface TextareaInputDelta {
  readonly kind: 'insert' | 'deleteBackward' | 'deleteForward' | 'lineBreak' | 'noop';
  readonly text: string;
}

/**
 * Builds the synchronized hidden `<textarea>` window around the primary caret & selection
 * strictly from the already-fetched `ViewportFrame` (zero additional IPCs!).
 */
export function buildScreenReaderTextareaState(
  frame: ViewportFrame | null,
  screenReaderOptimized: boolean,
): ScreenReaderTextareaState {
  if (!frame || frame.lines.length === 0) {
    return {
      value: '',
      selectionStart: 0,
      selectionEnd: 0,
      windowStartLine: 1,
      windowEndLine: 1,
      lineNumbers: [],
      lineSliceOffsets: [],
      lineUtf16Starts: [],
      lineTexts: [],
    };
  }

  const primaryCaret = frame.carets[0] ?? { anchor: frame.caret, head: frame.caret };
  const radius = screenReaderOptimized ? OPTIMIZED_SR_WINDOW_RADIUS : NORMAL_SR_WINDOW_RADIUS;
  const caretLine = primaryCaret.head.line;

  // Locate primary caret line inside `frame.lines` (or closest visible line).
  let caretIdx = frame.lines.findIndex((l) => l.lineNumber === caretLine);
  if (caretIdx < 0) {
    caretIdx = frame.lines.findIndex((l) => l.lineNumber >= caretLine);
    if (caretIdx < 0) {
      caretIdx = frame.lines.length - 1;
    }
  }

  const startIdx = Math.max(0, caretIdx - radius);
  const endIdx = Math.min(frame.lines.length - 1, caretIdx + radius);

  const lineNumbers: number[] = [];
  const lineSliceOffsets: number[] = [];
  const lineUtf16Starts: number[] = [];
  const lineTexts: string[] = [];
  let runningUtf16 = 0;

  for (let i = startIdx; i <= endIdx; i += 1) {
    const fl = frame.lines[i];
    if (!fl) continue;
    let text = fl.text;
    let sliceOffsetCp = frame.firstCol;

    // Keep ultra-long minified lines O(1) inside the hidden textarea to protect Prompt 021 budgets.
    if (text.length > MAX_MIRRORED_LINE_CHARS) {
      const relCaretCp =
        fl.lineNumber === caretLine
          ? Math.max(0, primaryCaret.head.column - 1 - frame.firstCol)
          : 0;
      const winStart = Math.max(0, relCaretCp - LONG_LINE_CARET_RADIUS);
      const winEnd = winStart + LONG_LINE_CARET_RADIUS * 2;
      text = sliceCodePoints(text, winStart, winEnd);
      sliceOffsetCp = frame.firstCol + winStart;
    }

    lineNumbers.push(fl.lineNumber);
    lineSliceOffsets.push(sliceOffsetCp);
    lineUtf16Starts.push(runningUtf16);
    lineTexts.push(text);
    runningUtf16 += text.length + 1; // +1 for '\n'
  }

  const value = lineTexts.join('\n');

  const posToTextareaUtf16 = (pos: EditorPosition): number => {
    if (lineNumbers.length === 0) return 0;
    const firstLn = lineNumbers[0] ?? 1;
    const lastLn = lineNumbers[lineNumbers.length - 1] ?? firstLn;
    if (pos.line < firstLn) {
      return 0;
    }
    if (pos.line > lastLn) {
      return value.length;
    }
    const idx = lineNumbers.indexOf(pos.line);
    if (idx < 0) {
      return value.length;
    }
    const lineStart = lineUtf16Starts[idx] ?? 0;
    const lineText = lineTexts[idx] ?? '';
    const sliceOffset = lineSliceOffsets[idx] ?? 0;
    const relCp = Math.max(0, pos.column - 1 - sliceOffset);
    return lineStart + codePointToUtf16Index(lineText, relCp);
  };

  const anchorOff = posToTextareaUtf16(primaryCaret.anchor);
  const headOff = posToTextareaUtf16(primaryCaret.head);

  return {
    value,
    selectionStart: Math.min(anchorOff, headOff),
    selectionEnd: Math.max(anchorOff, headOff),
    windowStartLine: lineNumbers[0] ?? 1,
    windowEndLine: lineNumbers[lineNumbers.length - 1] ?? 1,
    lineNumbers,
    lineSliceOffsets,
    lineUtf16Starts,
    lineTexts,
  };
}

/**
 * Extracts what the user typed or deleted from the synchronized hidden `<textarea>` without
 * treating the surrounding mirrored context lines as new input.
 */
export function extractTextareaInputDelta(
  prev: ScreenReaderTextareaState,
  nextValue: string,
  inputType?: string,
  inputData?: string | null,
): TextareaInputDelta {
  if (inputType === 'insertLineBreak' || inputType === 'insertParagraph') {
    return { kind: 'lineBreak', text: '\n' };
  }
  if (inputType === 'deleteContentBackward') {
    return { kind: 'deleteBackward', text: '' };
  }
  if (inputType === 'deleteContentForward') {
    return { kind: 'deleteForward', text: '' };
  }
  if (
    (inputType === 'insertText' || inputType === 'insertReplacementText') &&
    typeof inputData === 'string' &&
    inputData.length > 0
  ) {
    return { kind: 'insert', text: inputData };
  }
  // Chromium/Blink splits multi-line `Input.insertText` into synchronous `insertText` events
  // per line separated by `{ inputType: 'insertText', data: null }` for each `\n` (after
  // `onImeInput` restores `textarea.value`, subsequent events see `nextValue === prev.value`).
  if (inputType === 'insertText' && inputData === null && nextValue === prev.value) {
    return { kind: 'insert', text: '\n' };
  }
  if (nextValue === prev.value) {
    return { kind: 'noop', text: '' };
  }

  // Fallback diff between `prev.value` and `nextValue` (handles synthetic `.value = ...` / IME inputs).
  const oldVal = prev.value;
  let prefix = 0;
  const maxPrefix = Math.min(oldVal.length, nextValue.length);
  while (prefix < maxPrefix && oldVal.charCodeAt(prefix) === nextValue.charCodeAt(prefix)) {
    prefix += 1;
  }
  let suffix = 0;
  const maxSuffix = Math.min(oldVal.length - prefix, nextValue.length - prefix);
  while (
    suffix < maxSuffix &&
    oldVal.charCodeAt(oldVal.length - 1 - suffix) ===
      nextValue.charCodeAt(nextValue.length - 1 - suffix)
  ) {
    suffix += 1;
  }
  const inserted = nextValue.slice(prefix, nextValue.length - suffix);
  const removedLen = oldVal.length - prefix - suffix;

  if (inserted === '\n' || inserted === '\r' || inserted === '\r\n') {
    return { kind: 'lineBreak', text: '\n' };
  }
  if (inserted.length > 0) {
    return { kind: 'insert', text: inserted };
  }
  if (removedLen > 0) {
    return prefix < prev.selectionStart
      ? { kind: 'deleteBackward', text: '' }
      : { kind: 'deleteForward', text: '' };
  }
  return { kind: 'noop', text: '' };
}

/**
 * Translates DOM `selectionStart`/`selectionEnd` UTF-16 offsets inside the mirrored `<textarea>`
 * back into 1-based Unicode scalar `EditorPosition` coordinates.
 */
export function textareaSelectionToEditorRange(
  state: ScreenReaderTextareaState,
  selectionStart: number,
  selectionEnd: number,
): { readonly anchor: EditorPosition; readonly head: EditorPosition } | null {
  if (state.lineNumbers.length === 0) {
    return null;
  }
  const offsetToPos = (utf16Offset: number): EditorPosition => {
    const clamped = Math.max(0, Math.min(utf16Offset, state.value.length));
    let idx = state.lineNumbers.length - 1;
    for (let i = 0; i < state.lineNumbers.length; i += 1) {
      const start = state.lineUtf16Starts[i] ?? 0;
      const lineLen = (state.lineTexts[i] ?? '').length;
      if (clamped <= start + lineLen) {
        idx = i;
        break;
      }
    }
    const lineNum = state.lineNumbers[idx] ?? 1;
    const lineText = state.lineTexts[idx] ?? '';
    const sliceOffset = state.lineSliceOffsets[idx] ?? 0;
    const relUtf16 = Math.max(
      0,
      Math.min(clamped - (state.lineUtf16Starts[idx] ?? 0), lineText.length),
    );
    // Convert UTF-16 prefix back to Unicode scalar column count.
    let cp = 0;
    for (let i = 0; i < relUtf16;) {
      const code = lineText.charCodeAt(i);
      i +=
        code >= 0xd800 &&
        code <= 0xdbff &&
        i + 1 < relUtf16 &&
        lineText.charCodeAt(i + 1) >= 0xdc00 &&
        lineText.charCodeAt(i + 1) <= 0xdfff
          ? 2
          : 1;
      cp += 1;
    }
    return { line: lineNum, column: sliceOffset + cp + 1 };
  };

  return {
    anchor: offsetToPos(selectionStart),
    head: offsetToPos(selectionEnd),
  };
}

export interface LineContextAnnouncementInput {
  readonly lineNumber: number;
  readonly column: number;
  readonly lineText: string;
  readonly includeLineText?: boolean;
  readonly diagnostic?: EditorInlineDiagnostic | null;
  readonly safetyFindings?: readonly TextSafetyFinding[];
  readonly foldState?: 'collapsed' | 'expanded' | null;
  readonly foldedLineCount?: number;
  readonly breakpoint?: EditorBreakpoint | null;
  readonly gitHunk?: EditorGitHunk | null;
  readonly hasInlineSuggestion?: boolean;
  readonly hasNextEdit?: boolean;
}

/**
 * Builds a concise, screen-reader-friendly status announcement for the caret's current line.
 */
export function buildLineContextAnnouncement(input: LineContextAnnouncementInput): string {
  const parts: string[] = [];

  if (input.includeLineText) {
    const spokenText = input.lineText.trim().length === 0 ? 'blank line' : input.lineText;
    parts.push(`Line ${input.lineNumber}, column ${input.column}: ${spokenText}`);
  }

  if (input.diagnostic) {
    parts.push(
      `${input.diagnostic.severity} on line ${input.lineNumber}: ${input.diagnostic.message}`,
    );
  }

  if (input.safetyFindings && input.safetyFindings.length > 0) {
    const first = input.safetyFindings[0];
    if (first) {
      parts.push(`Text safety warning on line ${input.lineNumber}: ${first.message}`);
    }
  }

  if (input.foldState === 'collapsed') {
    const hidden = input.foldedLineCount ?? 0;
    parts.push(
      hidden > 0
        ? `Fold collapsed on line ${input.lineNumber}, ${hidden} lines hidden`
        : `Fold collapsed on line ${input.lineNumber}`,
    );
  } else if (input.foldState === 'expanded') {
    parts.push(`Fold expanded on line ${input.lineNumber}`);
  }

  if (input.breakpoint) {
    const kind = input.breakpoint.logMessage
      ? `Logpoint (${input.breakpoint.logMessage})`
      : input.breakpoint.condition
        ? `Conditional breakpoint (${input.breakpoint.condition})`
        : 'Breakpoint';
    parts.push(`${kind} on line ${input.lineNumber}`);
  }

  if (input.gitHunk) {
    parts.push(
      `Git ${input.gitHunk.kind} hunk, lines ${input.gitHunk.startLine} to ${input.gitHunk.endLine}`,
    );
  }

  if (input.hasInlineSuggestion) {
    parts.push('Inline suggestion available, press Tab to accept');
  }

  if (input.hasNextEdit) {
    parts.push('Next edit prediction available, press Tab to jump');
  }

  return parts.join('. ');
}

export function buildCompletionAnnouncement(
  items: readonly EditorCompletionItem[],
  activeIndex: number,
): string {
  if (items.length === 0) {
    return '';
  }
  const idx = Math.max(0, Math.min(activeIndex, items.length - 1));
  const item = items[idx];
  if (!item) return '';
  const detail = item.detail ? `, ${item.detail}` : '';
  return `Completion ${idx + 1} of ${items.length}: ${item.label}, ${item.kind}${detail}`;
}

export function buildAccessibleDiffAnnouncement(
  hunk: EditorGitHunk,
  index0: number,
  total: number,
  currentLines: readonly string[],
): string {
  const before = hunk.originalLines.join(' / ').trim() || 'empty';
  const after = currentLines.join(' / ').trim() || 'empty';
  return `Change ${index0 + 1} of ${total}: ${hunk.kind} lines ${hunk.startLine} to ${hunk.endLine}. Original: ${before}. Current: ${after}.`;
}

/**
 * Best-effort environment detection for `'auto'` screen reader mode.
 */
export function detectSystemScreenReaderPreference(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false;
  }
  try {
    return (
      window.matchMedia('(forced-colors: active)').matches ||
      window.matchMedia('(prefers-reduced-motion: reduce)').matches
    );
  } catch {
    return false;
  }
}
