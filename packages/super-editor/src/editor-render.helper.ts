import {
  BracketColorSpan,
  DecorationKind,
  EditOperation,
  EncodingKind,
  FrameColorSwatch,
  FrameDecoration,
  HighlightSpan,
  LineEnding,
  MatchingBracketPair,
  SpellIssue,
  TextSafetyFinding,
  TokenKind,
  ViewportFrame,
} from './editor-backend.models';
import { FontMetricMeasurer } from './editor-font-metrics';
import {
  BracketColorInfo,
  charColToVisualCol,
  codePointLength,
  computeBracketColorMap,
  sliceCodePoints,
} from './editor-hit-test';
import {
  EditorBlameAnnotation,
  EditorBookmarkMarker,
  EditorBreakpoint,
  EditorCodeLens,
  EditorCoverageLine,
  EditorDocumentHighlight,
  EditorDocumentLink,
  EditorGitHunk,
  EditorInlayHint,
  EditorInlineDebugValue,
  EditorInlineDiagnostic,
  EditorRemotePresence,
  EditorTestGutterMarker,
} from './editor-intelligence.models';
import {
  WrappedCaretCoords,
  WrappedSelectionRect,
  computeWrapSegments,
  computeWrappedLineSelectionRects,
  logicalColToWrappedCaret,
} from './editor-wrap-layout';
import { FoldRange, LineNumberMode } from './ide-features';

export interface RenderedRemotePresence {
  readonly participantId: string;
  readonly name: string;
  readonly colorToken: string;
  readonly caretVisualCol: number;
  readonly selectionStartCol: number | null;
  readonly selectionWidthCols: number;
}

export interface RenderedSegment {
  readonly key: string;
  readonly text: string;
  readonly tokenClass: string;
  readonly decoClass: string;
  readonly bracketClass: string;
  readonly tooltip: string | null;
}

export interface RenderedWrapRow {
  readonly rowIndex: number;
  readonly startCp: number;
  readonly endCp: number;
  readonly segments: readonly RenderedSegment[];
}

export interface RenderedLine {
  readonly lineNumber: number;
  readonly displayLineNumber: string;
  readonly isActiveLine: boolean;
  readonly isDebugLine: boolean;
  readonly hasWholeLineDeco: boolean;
  readonly wholeLineDecoClass: string;
  readonly gutterKind: DecorationKind | null;
  readonly runnableScript: string | null;
  readonly runnableTest: string | null;
  readonly testMarker: EditorTestGutterMarker | null;
  readonly foldRange: FoldRange | null;
  readonly isFoldedHeader: boolean;
  readonly foldedLineCount: number;
  readonly gitHunk: EditorGitHunk | null;
  readonly bookmark: EditorBookmarkMarker | null;
  readonly breakpoint: EditorBreakpoint | null;
  readonly coverage: EditorCoverageLine | null;
  readonly blame: EditorBlameAnnotation | null;
  readonly inlineDebugValue: EditorInlineDebugValue | null;
  readonly inlineDiagnostic: EditorInlineDiagnostic | null;
  readonly remotePresences: readonly RenderedRemotePresence[];
  readonly codeLenses: readonly EditorCodeLens[];
  readonly inlayHints: readonly EditorInlayHint[];
  readonly colors: readonly FrameColorSwatch[];
  readonly segments: readonly RenderedSegment[];
  readonly wrapRows: readonly RenderedWrapRow[];
  readonly selectionRects: readonly WrappedSelectionRect[];
  readonly caretCoords: readonly WrappedCaretCoords[];
  readonly caretCols: readonly number[];
  readonly indentLevel: number;
  readonly rawLength: number;
  readonly rawText: string;
  readonly hasRtl: boolean;
  readonly safetyFindings: readonly TextSafetyFinding[];
}

export const TOKEN_CLASS_MAP: Record<TokenKind, string> = {
  keyword: 'syn-keyword',
  string: 'syn-string',
  number: 'syn-number',
  type: 'syn-type',
  function: 'syn-function',
  property: 'syn-property',
  comment: 'syn-comment',
  operator: 'syn-operator',
  plain: 'syn-plain',
};

export const SEMANTIC_TOKEN_CLASS_MAP: Readonly<Record<string, string>> = {
  namespace: 'syn-sem-namespace',
  type: 'syn-sem-type',
  class: 'syn-sem-class',
  enum: 'syn-sem-enum',
  interface: 'syn-sem-interface',
  struct: 'syn-sem-struct',
  typeParameter: 'syn-sem-type-parameter',
  parameter: 'syn-sem-parameter',
  variable: 'syn-sem-variable',
  property: 'syn-sem-property',
  enumMember: 'syn-sem-enum-member',
  event: 'syn-sem-event',
  function: 'syn-sem-function',
  method: 'syn-sem-method',
  macro: 'syn-sem-macro',
  keyword: 'syn-keyword',
  modifier: 'syn-keyword',
  comment: 'syn-comment',
  string: 'syn-string',
  number: 'syn-number',
  regexp: 'syn-string',
  operator: 'syn-operator',
  decorator: 'syn-sem-decorator',
};

export const SEMANTIC_MODIFIER_CLASS_MAP: Readonly<Record<string, string>> = {
  declaration: 'syn-mod-declaration',
  definition: 'syn-mod-definition',
  readonly: 'syn-mod-readonly',
  static: 'syn-mod-static',
  deprecated: 'syn-mod-deprecated',
  abstract: 'syn-mod-abstract',
  async: 'syn-mod-async',
  modification: 'syn-mod-modification',
  documentation: 'syn-mod-documentation',
  defaultLibrary: 'syn-mod-default-library',
};

export function resolveSpanTokenClass(span: HighlightSpan | undefined): string {
  if (!span) {
    return 'syn-plain';
  }
  const base =
    span.semanticType && span.semanticType !== 'unknown'
      ? (SEMANTIC_TOKEN_CLASS_MAP[span.semanticType] ?? TOKEN_CLASS_MAP[span.tokenKind])
      : TOKEN_CLASS_MAP[span.tokenKind];
  if (!span.semanticModifiers || span.semanticModifiers.length === 0) {
    return base;
  }
  const modClasses = span.semanticModifiers
    .map((m) => SEMANTIC_MODIFIER_CLASS_MAP[m])
    .filter((c): c is string => Boolean(c));
  return modClasses.length > 0 ? `${base} ${modClasses.join(' ')}` : base;
}

export const DECO_CLASS_MAP: Record<DecorationKind, string> = {
  error: 'deco-error',
  warning: 'deco-warning',
  info: 'deco-info',
  hint: 'deco-hint',
  deprecated: 'deco-deprecated',
  unused: 'deco-unused',
  searchHit: 'deco-search-hit',
};

export const ENCODING_LABELS: Record<EncodingKind, string> = {
  utf8: 'UTF-8',
  utf8Bom: 'UTF-8 BOM',
  utf16Le: 'UTF-16 LE',
  utf16Be: 'UTF-16 BE',
  windows1252: 'Windows-1252',
  latin1: 'ISO-8859-1',
  shiftJis: 'Shift-JIS',
  eucKr: 'EUC-KR',
  gb18030: 'GB18030',
};

export const READ_ONLY_ALLOWED_OPS: ReadonlySet<EditOperation> = new Set([
  'expandWordSelection',
  'addCursorAbove',
  'addCursorBelow',
  'addCursorsToLineEnds',
  'addNextOccurrence',
  'skipNextOccurrence',
  'selectAllOccurrences',
  'selectAll',
]);

export const IGNORE_FILE_TARGETS = [
  '.gitignore',
  '.git/info/exclude',
  '.prettierignore',
  '.dockerignore',
  '.eslintignore',
] as const;

export const LINE_ENDING_LABELS: Record<LineEnding, string> = {
  lf: 'LF',
  crlf: 'CRLF',
  cr: 'CR',
};

const DIAGNOSTIC_SEVERITY_RANK: Record<EditorInlineDiagnostic['severity'], number> = {
  error: 4,
  warning: 3,
  info: 2,
  hint: 1,
};

export function formatDisplayLineNumber(
  lineNumber: number,
  activeLine: number,
  mode: LineNumberMode,
): string {
  if (mode === 'absolute') return String(lineNumber);
  if (mode === 'relative') return String(Math.abs(lineNumber - activeLine));
  return lineNumber === activeLine ? String(lineNumber) : String(Math.abs(lineNumber - activeLine));
}

export function tabScopeColorToken(path: string | null): string | null {
  if (!path) return null;
  const norm = path.replace(/\\/g, '/').toLowerCase();
  if (norm.includes('.spec.') || norm.includes('.test.') || norm.includes('/tests/')) {
    return 'var(--dc-success)';
  }
  if (norm.includes('crates/') || norm.endsWith('.rs') || norm.endsWith('cargo.toml')) {
    return 'var(--dc-warning)';
  }
  if (norm.includes('packages/')) {
    return 'var(--dc-accent)';
  }
  if (norm.endsWith('.sql') || norm.endsWith('.http')) {
    return 'var(--syn-property)';
  }
  return null;
}

export function detectRunnableTestName(lineText: string): string | null {
  const trimmed = lineText.trim();
  if (!trimmed || trimmed.startsWith('//') || trimmed.startsWith('#')) {
    return null;
  }
  const jsTest = /^(?:(?:it|test|describe)(?:\.only|\.skip)?)\s*\(\s*['"`]([^'"`]+)['"`]/.exec(
    trimmed,
  );
  if (jsTest?.[1]) {
    return jsTest[1];
  }
  const pyTest = /^(?:async\s+)?def\s+(test_[A-Za-z0-9_]+)\s*\(/.exec(trimmed);
  if (pyTest?.[1]) {
    return pyTest[1];
  }
  const pyClass = /^class\s+(Test[A-Za-z0-9_]+)\s*[:(]/.exec(trimmed);
  if (pyClass?.[1]) {
    return pyClass[1];
  }
  const goTest = /^func\s+((?:Test|Benchmark|Fuzz)[A-Za-z0-9_]+)\s*\(/.exec(trimmed);
  if (goTest?.[1]) {
    return goTest[1];
  }
  const javaMethod =
    /^(?:(?:public|protected|private|static|final)\s+)*void\s+(test[A-Za-z0-9_]*)\s*\(/.exec(
      trimmed,
    );
  if (javaMethod?.[1]) {
    return javaMethod[1];
  }
  const phpMethod =
    /^(?:(?:public|protected|private|static|final)\s+)*function\s+(test[A-Za-z0-9_]+)\s*\(/.exec(
      trimmed,
    );
  if (phpMethod?.[1]) {
    return phpMethod[1];
  }
  const rustTest = /^(?:pub\s+)?(?:async\s+)?fn\s+(test_[A-Za-z0-9_]+)\s*\(/.exec(trimmed);
  if (rustTest?.[1]) {
    return rustTest[1];
  }
  return null;
}

export interface BuildRenderedOptions {
  readonly lineNumberMode: LineNumberMode;
  readonly bracketColorization: boolean;
  readonly bracketSpans?: readonly BracketColorSpan[] | null;
  readonly matchingBracket?: MatchingBracketPair | null;
  readonly foldRanges: readonly FoldRange[];
  readonly collapsedStarts: ReadonlySet<number>;
  readonly gitHunks: readonly EditorGitHunk[];
  readonly bookmarks?: readonly EditorBookmarkMarker[];
  readonly breakpoints: readonly EditorBreakpoint[];
  readonly coverageLines: readonly EditorCoverageLine[];
  readonly testMarkers?: readonly EditorTestGutterMarker[];
  readonly blameAnnotations: readonly EditorBlameAnnotation[];
  readonly inlineDebugValues: readonly EditorInlineDebugValue[];
  readonly inlineDiagnostics: readonly EditorInlineDiagnostic[];
  readonly remotePresences: readonly EditorRemotePresence[];
  readonly documentHighlights?: readonly EditorDocumentHighlight[];
  readonly linkedEditingRanges?: readonly {
    readonly start: { readonly line: number; readonly column: number };
    readonly end: { readonly line: number; readonly column: number };
  }[];
  readonly documentLinks?: readonly EditorDocumentLink[];
  readonly activeDebugLine: number | null;
  readonly codeLenses: readonly EditorCodeLens[];
  readonly inlayHints: readonly EditorInlayHint[];
  readonly showInlayHints: boolean;
  readonly showCodeLens: boolean;
  readonly showInlineBlame: boolean;
  readonly showWhitespace: boolean;
  readonly wordWrap: boolean;
  readonly wrapCols: number;
  readonly charWidthPx: number;
  readonly lineHeightPx: number;
  readonly fontMetrics?: FontMetricMeasurer | null;
  readonly spellIssues?: readonly SpellIssue[];
}

const EDITOR_TODO_TAG_COLON_RE = /\b(?:TODO|FIXME|HACK|BUG|NOTE)\b(?:\([^)]*\))?\s*:/i;
const EDITOR_TODO_TAG_UPPER_RE = /\b(?:TODO|FIXME|HACK|BUG|NOTE)\b(?:\([^)]*\))?(?:\s|$|\*\/|-->)/;

function isTodoCommentText(commentText: string): boolean {
  return EDITOR_TODO_TAG_COLON_RE.test(commentText) || EDITOR_TODO_TAG_UPPER_RE.test(commentText);
}

/**
 * Identifies visible lines whose comment spans belong to single-line or multiline TODO comments.
 */
export function computeTodoCommentLines(
  lines: ViewportFrame['lines'],
  spansByLine: ViewportFrame['spans'],
): ReadonlySet<number> {
  const result = new Set<number>();
  let activeContinuation: 'none' | 'block' | 'line' = 'none';
  let lineCommentPrefix = '';
  let lineBaseIndent = 0;

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i];
    if (!line) continue;
    const spans = spansByLine[i] ?? [];
    const commentSpans = spans.filter((s) => s.tokenKind === 'comment');
    if (commentSpans.length === 0) {
      activeContinuation = 'none';
      continue;
    }
    const commentText = commentSpans
      .map((s) => sliceCodePoints(line.text, s.startCol, s.endCol))
      .join(' ');
    const trimmed = line.text.trim();

    if (isTodoCommentText(commentText)) {
      result.add(line.lineNumber);
      const openIdx = line.text.indexOf('/*');
      if (openIdx >= 0 && line.text.indexOf('*/', openIdx + 2) < 0) {
        activeContinuation = 'block';
      } else if (trimmed.startsWith('//') || trimmed.startsWith('--') || trimmed.startsWith('#')) {
        const prefix = trimmed.startsWith('//') ? '//' : trimmed.startsWith('--') ? '--' : '#';
        const rest = trimmed.slice(prefix.length);
        const body = rest.replace(/^[ \t]+/, '');
        activeContinuation = 'line';
        lineCommentPrefix = prefix;
        lineBaseIndent = rest.length - body.length;
      } else {
        activeContinuation = 'none';
      }
      continue;
    }

    if (activeContinuation === 'block') {
      const closeIdx = line.text.indexOf('*/');
      const beforeClose = closeIdx >= 0 ? line.text.slice(0, closeIdx) : line.text;
      const body = beforeClose
        .trim()
        .replace(/^\*\s?/, '')
        .trim();
      if (body.length > 0) {
        result.add(line.lineNumber);
      } else {
        activeContinuation = 'none';
      }
      if (closeIdx >= 0) {
        activeContinuation = 'none';
      }
      continue;
    }

    if (activeContinuation === 'line' && trimmed.startsWith(lineCommentPrefix)) {
      const rest = trimmed.slice(lineCommentPrefix.length);
      const body = rest.replace(/^[ \t]+/, '');
      const indent = rest.length - body.length;
      if (body.trim().length > 0 && indent > lineBaseIndent) {
        result.add(line.lineNumber);
        continue;
      }
    }

    activeContinuation = 'none';
  }

  return result;
}

interface LineOverlaySpan {
  readonly startCol: number;
  readonly endCol: number;
  readonly cssClass: string;
  readonly tooltip?: string | null;
}

function sliceSegmentsForRange(
  lineNumber: number,
  text: string,
  rangeStartCp: number,
  rangeEndCp: number,
  lineSpans: readonly HighlightSpan[],
  lineDecos: readonly FrameDecoration[],
  lineOverlays: readonly LineOverlaySpan[],
  lineBrackets: Map<number, BracketColorInfo> | undefined,
  showWhitespace: boolean,
  isTodoCommentLine = false,
): RenderedSegment[] {
  const boundaries = new Set<number>([rangeStartCp, rangeEndCp]);
  for (const span of lineSpans) {
    if (span.endCol > rangeStartCp && span.startCol < rangeEndCp) {
      boundaries.add(Math.max(rangeStartCp, Math.min(span.startCol, rangeEndCp)));
      boundaries.add(Math.max(rangeStartCp, Math.min(span.endCol, rangeEndCp)));
    }
  }
  for (const deco of lineDecos) {
    if (!deco.wholeLine && deco.endCol > rangeStartCp && deco.startCol < rangeEndCp) {
      boundaries.add(Math.max(rangeStartCp, Math.min(deco.startCol, rangeEndCp)));
      boundaries.add(Math.max(rangeStartCp, Math.min(deco.endCol, rangeEndCp)));
    }
  }
  for (const ov of lineOverlays) {
    if (ov.endCol > rangeStartCp && ov.startCol < rangeEndCp) {
      boundaries.add(Math.max(rangeStartCp, Math.min(ov.startCol, rangeEndCp)));
      boundaries.add(Math.max(rangeStartCp, Math.min(ov.endCol, rangeEndCp)));
    }
  }
  if (lineBrackets) {
    for (const col of lineBrackets.keys()) {
      if (col >= rangeStartCp && col < rangeEndCp) {
        boundaries.add(col);
        boundaries.add(col + 1);
      }
    }
  }

  const sortedBounds = Array.from(boundaries).sort((a, b) => a - b);
  const segments: RenderedSegment[] = [];

  for (let b = 0; b + 1 < sortedBounds.length; b += 1) {
    const start = sortedBounds[b] ?? rangeStartCp;
    const end = sortedBounds[b + 1] ?? start;
    if (start >= end) {
      continue;
    }
    const spanMatch = lineSpans.find((s) => s.startCol <= start && s.endCol >= end);
    const decoMatch = lineDecos.find((d) => !d.wholeLine && d.startCol <= start && d.endCol >= end);
    const matchedOverlays = lineOverlays.filter((o) => o.startCol <= start && o.endCol >= end);
    const brInfo = end - start === 1 ? lineBrackets?.get(start) : undefined;
    const rawSeg = sliceCodePoints(text, start, end);
    const displaySeg = showWhitespace
      ? rawSeg.replace(/ /g, '\u00b7').replace(/\t/g, '\u2192 ')
      : rawSeg;

    const baseTokenClass = resolveSpanTokenClass(spanMatch);
    const tokenClass =
      isTodoCommentLine && spanMatch?.tokenKind === 'comment' && rawSeg.trim() !== '*/'
        ? 'syn-todo'
        : baseTokenClass;

    const decoClasses: string[] = [];
    if (decoMatch) {
      decoClasses.push(DECO_CLASS_MAP[decoMatch.kind]);
    }
    for (const ov of matchedOverlays) {
      if (!decoClasses.includes(ov.cssClass)) {
        decoClasses.push(ov.cssClass);
      }
    }
    const overlayTooltip = matchedOverlays.find((o) => Boolean(o.tooltip))?.tooltip ?? null;

    segments.push({
      key: `${lineNumber}:${start}-${end}`,
      text: displaySeg,
      tokenClass,
      decoClass: decoClasses.join(' '),
      bracketClass: brInfo
        ? brInfo.unmatched
          ? 'se-bracket-unmatched'
          : `se-bracket-d${brInfo.depth}`
        : '',
      tooltip: decoMatch?.message ?? overlayTooltip,
    });
  }

  return segments;
}

export function buildRenderedLines(
  frame: ViewportFrame | null,
  opts: BuildRenderedOptions,
): RenderedLine[] {
  if (!frame) {
    return [];
  }

  const activeLine = frame.caret.line;
  const activeLineNumbers = new Set(frame.carets.map((c) => c.head.line));
  const tabSize = Math.max(1, frame.tabSize ?? frame.indentStyle.size);

  const todoHighlightedLines = computeTodoCommentLines(frame.lines, frame.spans);

  const caretsByLine = new Map<number, number[]>();
  const caretCoordsByLine = new Map<number, WrappedCaretCoords[]>();
  for (const caret of frame.carets) {
    const lineObj = frame.lines.find((l) => l.lineNumber === caret.head.line);
    const lineText = lineObj?.text ?? '';
    const coords = logicalColToWrappedCaret(
      caret.head.column,
      lineText,
      frame.firstCol,
      opts.wordWrap,
      opts.wrapCols,
      opts.charWidthPx,
      opts.lineHeightPx,
      tabSize,
      opts.fontMetrics,
    );
    const coordList = caretCoordsByLine.get(caret.head.line) ?? [];
    coordList.push(coords);
    caretCoordsByLine.set(caret.head.line, coordList);

    const colList = caretsByLine.get(caret.head.line) ?? [];
    colList.push(coords.visualCol);
    caretsByLine.set(caret.head.line, colList);
  }

  const decosByLine = new Map<number, FrameDecoration[]>();
  for (const deco of frame.decorations) {
    const list = decosByLine.get(deco.lineNumber) ?? [];
    list.push(deco);
    decosByLine.set(deco.lineNumber, list);
  }

  const colorsByLine = new Map<number, FrameColorSwatch[]>();
  for (const swatch of frame.colors) {
    const list = colorsByLine.get(swatch.lineNumber) ?? [];
    list.push(swatch);
    colorsByLine.set(swatch.lineNumber, list);
  }

  // Merge backend-reported collapsed folds with UI collapsed starts so both Rust & memory stay synced.
  const effectiveCollapsed = new Set<number>(opts.collapsedStarts);
  for (const ln of frame.foldedLineStarts ?? []) {
    effectiveCollapsed.add(ln);
  }

  const foldByStart = new Map<number, FoldRange>();
  const hiddenLines = new Set<number>();
  for (const fold of opts.foldRanges) {
    foldByStart.set(fold.startLine, fold);
    if (effectiveCollapsed.has(fold.startLine)) {
      for (let ln = fold.startLine + 1; ln <= fold.endLine; ln += 1) {
        hiddenLines.add(ln);
      }
    }
  }

  // Prefer document-consistent bracket spans from backend (avoids false unmatched '}' when scrolled).
  let bracketMap: Map<number, Map<number, BracketColorInfo>> | null = null;
  if (opts.bracketColorization) {
    if (opts.bracketSpans && opts.bracketSpans.length > 0) {
      bracketMap = new Map<number, Map<number, BracketColorInfo>>();
      for (const span of opts.bracketSpans) {
        const relCol = span.col - frame.firstCol;
        if (relCol < 0) continue;
        let lineMap = bracketMap.get(span.lineNumber);
        if (!lineMap) {
          lineMap = new Map<number, BracketColorInfo>();
          bracketMap.set(span.lineNumber, lineMap);
        }
        lineMap.set(relCol, {
          col: relCol,
          depth: span.depth % 6,
          unmatched: span.unmatched,
        });
      }
    } else if (frame.firstLine === 1) {
      bracketMap = computeBracketColorMap(frame.lines);
    }
  }

  const bookmarkByLine = new Map<number, EditorBookmarkMarker>();
  for (const bm of opts.bookmarks ?? []) {
    bookmarkByLine.set(bm.lineNumber, bm);
  }

  const breakpointByLine = new Map<number, EditorBreakpoint>();
  for (const bp of opts.breakpoints) {
    breakpointByLine.set(bp.lineNumber, bp);
  }

  const coverageByLine = new Map<number, EditorCoverageLine>();
  for (const cov of opts.coverageLines) {
    coverageByLine.set(cov.lineNumber, cov);
  }

  const testMarkerByLine = new Map<number, EditorTestGutterMarker>();
  for (const marker of opts.testMarkers ?? []) {
    testMarkerByLine.set(marker.lineNumber, marker);
  }

  const blameByLine = new Map<number, EditorBlameAnnotation>();
  if (opts.showInlineBlame) {
    for (const b of opts.blameAnnotations) {
      blameByLine.set(b.lineNumber, b);
    }
  }

  const debugValByLine = new Map<number, EditorInlineDebugValue>();
  for (const v of opts.inlineDebugValues) {
    debugValByLine.set(v.lineNumber, v);
  }

  const inlineDiagByLine = new Map<number, EditorInlineDiagnostic>();
  for (const d of opts.inlineDiagnostics) {
    const prev = inlineDiagByLine.get(d.lineNumber);
    if (!prev || DIAGNOSTIC_SEVERITY_RANK[d.severity] > DIAGNOSTIC_SEVERITY_RANK[prev.severity]) {
      inlineDiagByLine.set(d.lineNumber, d);
    }
  }

  const remoteByLine = new Map<number, EditorRemotePresence[]>();
  const lastFrameLine = frame.firstLine + Math.max(0, frame.lines.length - 1);
  for (const rp of opts.remotePresences) {
    const endLine = rp.selectionEndLine ?? rp.line;
    const minLine = Math.max(frame.firstLine, Math.min(rp.line, endLine));
    const maxLine = Math.min(lastFrameLine, Math.max(rp.line, endLine));
    for (let ln = minLine; ln <= maxLine; ln += 1) {
      const list = remoteByLine.get(ln) ?? [];
      list.push(rp);
      remoteByLine.set(ln, list);
    }
  }

  const overlaysByLine = new Map<number, LineOverlaySpan[]>();
  const pushRangeOverlay = (
    startLine: number,
    startCol1: number,
    endLine: number,
    endCol1: number,
    cssClass: string,
    tooltip?: string | null,
  ): void => {
    for (let ln = startLine; ln <= endLine; ln += 1) {
      const startCol0 = ln === startLine ? Math.max(0, startCol1 - 1 - frame.firstCol) : 0;
      const endCol0 =
        ln === endLine
          ? Math.max(startCol0, endCol1 - 1 - frame.firstCol)
          : Number.MAX_SAFE_INTEGER;
      if (endCol0 <= startCol0) continue;
      const list = overlaysByLine.get(ln) ?? [];
      list.push({ startCol: startCol0, endCol: endCol0, cssClass, tooltip });
      overlaysByLine.set(ln, list);
    }
  };
  if (opts.matchingBracket) {
    const { open, close } = opts.matchingBracket;
    pushRangeOverlay(open.line, open.column, open.line, open.column + 1, 'se-bracket-match');
    pushRangeOverlay(close.line, close.column, close.line, close.column + 1, 'se-bracket-match');
  }
  for (const hl of opts.documentHighlights ?? []) {
    const cls =
      hl.kind === 'write'
        ? 'se-doc-hl-write'
        : hl.kind === 'read'
          ? 'se-doc-hl-read'
          : 'se-doc-hl-text';
    pushRangeOverlay(hl.start.line, hl.start.column, hl.end.line, hl.end.column, cls);
  }
  for (const linked of opts.linkedEditingRanges ?? []) {
    pushRangeOverlay(
      linked.start.line,
      linked.start.column,
      linked.end.line,
      linked.end.column,
      'se-linked-edit',
    );
  }
  for (const link of opts.documentLinks ?? []) {
    const tip = link.tooltip ?? (link.target ? `Cmd/Ctrl+Click to open ${link.target}` : null);
    pushRangeOverlay(
      link.start.line,
      link.start.column,
      link.end.line,
      link.end.column,
      'se-doc-link',
      tip,
    );
  }
  const safetyByLine = new Map<number, TextSafetyFinding[]>();
  for (const finding of frame.textSafetyFindings ?? []) {
    const list = safetyByLine.get(finding.lineNumber) ?? [];
    list.push(finding);
    safetyByLine.set(finding.lineNumber, list);
    const cls =
      finding.kind === 'bidiControl'
        ? 'se-safety-bidi'
        : finding.kind === 'confusableHomoglyph'
          ? 'se-safety-confusable'
          : 'se-safety-invisible';
    pushRangeOverlay(
      finding.lineNumber,
      finding.startCol,
      finding.lineNumber,
      finding.endCol,
      cls,
      finding.message,
    );
  }
  for (const issue of opts.spellIssues ?? []) {
    const tip =
      issue.suggestions.length > 0
        ? `Spelling: "${issue.word}" (suggestions: ${issue.suggestions.slice(0, 3).join(', ')})`
        : `Spelling: unknown word "${issue.word}"`;
    pushRangeOverlay(
      issue.lineNumber,
      issue.startCol,
      issue.lineNumber,
      issue.endCol,
      'se-spell-wave',
      tip,
    );
  }

  const rendered: RenderedLine[] = [];

  for (let idx = 0; idx < frame.lines.length; idx += 1) {
    const line = frame.lines[idx];
    if (!line || hiddenLines.has(line.lineNumber)) {
      continue;
    }

    const lineSpans: readonly HighlightSpan[] = frame.spans[idx] ?? [];
    const lineDecos = decosByLine.get(line.lineNumber) ?? [];
    const lineOverlays = overlaysByLine.get(line.lineNumber) ?? [];
    const lineColors = colorsByLine.get(line.lineNumber) ?? [];
    const lineBrackets: Map<number, BracketColorInfo> | undefined = bracketMap?.get(
      line.lineNumber,
    );
    const text = line.text;
    const cpLen = codePointLength(text);

    const wrapSegs = computeWrapSegments(text, opts.wordWrap, opts.wrapCols, tabSize);
    const wrapRows: RenderedWrapRow[] = wrapSegs.map((seg) => ({
      rowIndex: seg.rowIndex,
      startCp: seg.startCp,
      endCp: seg.endCp,
      segments: sliceSegmentsForRange(
        line.lineNumber,
        text,
        seg.startCp,
        seg.endCp,
        lineSpans,
        lineDecos,
        lineOverlays,
        lineBrackets,
        opts.showWhitespace,
        todoHighlightedLines.has(line.lineNumber),
      ),
    }));
    const flatSegments =
      wrapRows.length === 1
        ? (wrapRows[0]?.segments ?? [])
        : wrapRows.flatMap((row) => row.segments);

    const lineSafety = safetyByLine.get(line.lineNumber) ?? [];
    const wholeLineDeco = lineDecos.find((d) => d.wholeLine);
    const gutterDeco =
      lineDecos.find((d) => d.gutter) ??
      lineDecos.find((d) => d.kind === 'error' || d.kind === 'warning');
    const gutterKind: DecorationKind | null =
      gutterDeco?.kind ?? (lineSafety.length > 0 ? 'warning' : null);

    const foldRange = foldByStart.get(line.lineNumber) ?? null;
    const isFoldedHeader = Boolean(foldRange && effectiveCollapsed.has(foldRange.startLine));
    const foldedLineCount = foldRange ? Math.max(0, foldRange.endLine - foldRange.startLine) : 0;

    const gitHunk =
      opts.gitHunks.find((h) => line.lineNumber >= h.startLine && line.lineNumber <= h.endLine) ??
      null;

    const leadingSpaces = /^[\t ]*/.exec(text)?.[0] ?? '';
    const indentLevel = Math.floor(
      leadingSpaces.replace(/\t/g, ' '.repeat(tabSize)).length / tabSize,
    );

    const isActiveLine = activeLineNumbers.has(line.lineNumber);
    const lineRemotePresences: RenderedRemotePresence[] = (
      remoteByLine.get(line.lineNumber) ?? []
    ).map((rp) => {
      const colorToken = rp.colorToken.startsWith('--') ? `var(${rp.colorToken})` : rp.colorToken;
      const isCaretLine = rp.line === line.lineNumber;
      const caretCol0 = Math.max(0, rp.column - 1 - frame.firstCol);
      const caretVisualCol = isCaretLine ? charColToVisualCol(text, caretCol0, tabSize) : -1;
      let selectionStartCol: number | null = null;
      let selectionWidthCols = 0;
      const anchorLine = rp.selectionEndLine ?? rp.line;
      const anchorCol = rp.selectionEndCol;
      if (anchorCol !== undefined && (anchorLine !== rp.line || anchorCol !== rp.column)) {
        const [startL, startC1, endL, endC1] =
          anchorLine < rp.line || (anchorLine === rp.line && anchorCol < rp.column)
            ? [anchorLine, anchorCol, rp.line, rp.column]
            : [rp.line, rp.column, anchorLine, anchorCol];
        const lineStartC =
          line.lineNumber === startL ? Math.max(0, startC1 - 1 - frame.firstCol) : 0;
        const lineEndC =
          line.lineNumber === endL
            ? Math.max(lineStartC, endC1 - 1 - frame.firstCol)
            : Math.max(lineStartC + 1, cpLen);
        const startVis = charColToVisualCol(text, lineStartC, tabSize);
        const endVis = charColToVisualCol(text, lineEndC, tabSize);
        selectionStartCol = startVis;
        selectionWidthCols = Math.max(line.lineNumber < endL ? 1 : 0, endVis - startVis);
      }
      return {
        participantId: rp.participantId,
        name: rp.name,
        colorToken,
        caretVisualCol,
        selectionStartCol,
        selectionWidthCols,
      };
    });

    const explicitDiag = inlineDiagByLine.get(line.lineNumber) ?? null;
    let fallbackDiag: EditorInlineDiagnostic | null = null;
    if (!explicitDiag) {
      const decoWithMsg = lineDecos.find(
        (d) =>
          Boolean(d.message) &&
          (d.kind === 'error' || d.kind === 'warning' || d.kind === 'info' || d.kind === 'hint'),
      );
      if (decoWithMsg?.message) {
        fallbackDiag = {
          lineNumber: line.lineNumber,
          severity: decoWithMsg.kind as EditorInlineDiagnostic['severity'],
          message: decoWithMsg.message,
        };
      } else if (lineSafety.length > 0 && lineSafety[0]) {
        fallbackDiag = {
          lineNumber: line.lineNumber,
          severity: 'warning',
          message: lineSafety[0].message,
        };
      }
    }

    rendered.push({
      lineNumber: line.lineNumber,
      displayLineNumber: formatDisplayLineNumber(line.lineNumber, activeLine, opts.lineNumberMode),
      isActiveLine,
      isDebugLine: opts.activeDebugLine === line.lineNumber,
      hasWholeLineDeco: Boolean(wholeLineDeco),
      wholeLineDecoClass: wholeLineDeco ? DECO_CLASS_MAP[wholeLineDeco.kind] : '',
      gutterKind,
      runnableScript: line.runnableScript ?? null,
      runnableTest: testMarkerByLine.get(line.lineNumber)?.testName ?? detectRunnableTestName(text),
      testMarker: testMarkerByLine.get(line.lineNumber) ?? null,
      foldRange,
      isFoldedHeader,
      foldedLineCount,
      gitHunk,
      bookmark: bookmarkByLine.get(line.lineNumber) ?? null,
      breakpoint: breakpointByLine.get(line.lineNumber) ?? null,
      coverage: coverageByLine.get(line.lineNumber) ?? null,
      blame: isActiveLine ? (blameByLine.get(line.lineNumber) ?? null) : null,
      inlineDebugValue: debugValByLine.get(line.lineNumber) ?? null,
      inlineDiagnostic: explicitDiag ?? fallbackDiag,
      remotePresences: lineRemotePresences,
      codeLenses: opts.showCodeLens
        ? opts.codeLenses.filter((cl) => cl.lineNumber === line.lineNumber)
        : [],
      inlayHints: opts.showInlayHints
        ? opts.inlayHints.filter((ih) => ih.lineNumber === line.lineNumber)
        : [],
      colors: lineColors,
      segments: flatSegments,
      wrapRows,
      selectionRects: computeWrappedLineSelectionRects(
        line.lineNumber,
        text,
        frame.firstCol,
        frame.carets,
        opts.wordWrap,
        opts.wrapCols,
        opts.lineHeightPx,
        tabSize,
        opts.fontMetrics,
      ),
      caretCoords: caretCoordsByLine.get(line.lineNumber) ?? [],
      caretCols: caretsByLine.get(line.lineNumber) ?? [],
      indentLevel,
      rawLength: line.rawLength ?? cpLen,
      rawText: text,
      hasRtl: Boolean(line.hasRtl),
      safetyFindings: lineSafety,
    });
  }

  return rendered;
}
