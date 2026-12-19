import {
  codePointLength,
  codePointToUtf16Index,
  computeBracketColorMap,
  sliceCodePoints,
} from '../editor-hit-test';
import { computeFoldRangesClient } from '../ide-features';
import {
  BracketColorSpan,
  EnclosingBlockRange,
  EditorPosition,
  EditorViewId,
  FrameColorSwatch,
  FrameDecoration,
  FrameLine,
  HighlightSpan,
  MatchingBracketPair,
  SpellIssue,
  TextSafetyFinding,
  VimHostAction,
  VimKeyInput,
  VimKeyResponse,
  VimStatusDto,
  ViewportFrame,
  evaluateLargeFileProfileClient,
} from '../editor-backend.models';
import {
  AngularTemplateScanState,
  clipSpansToViewport,
  detectAngularEmbeddedRegionsInMemory,
  isAngularHtmlBufferInMemory,
  overlayAngularRegionsOnLineInMemory,
  tokenizeAngularTemplateLineInMemory,
} from '../angular-template-highlight.helper';
import {
  MarkupScanState,
  MemoryBuffer,
  advanceMarkupState,
  comparePos,
  extractLineColorsInMemory,
  findMatchingBracketInMemory,
  highlightLineInMemory,
  orderedCaret,
  splitLines,
  utf8ByteLength,
} from './in-memory-syntax.helper';
import type { InMemoryEditorBackend } from './in-memory-editor.backend';

export function vimStatusForBuffer(buf: MemoryBuffer): VimStatusDto {
  return {
    enabled: buf.vimEnabled,
    mode: buf.vimMode,
    pendingKeys: buf.vimPendingKeys,
    commandPrefix: buf.vimCommandPrefix,
    commandLine: buf.vimCommandLine,
    recordingRegister: null,
    activeRegister: buf.vimActiveRegister,
    searchPattern: null,
    statusMessage: null,
  };
}

export async function handleVimKeyInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  input: VimKeyInput,
  viewId: EditorViewId = 'primary',
): Promise<VimKeyResponse> {
  const buf = host.requireBuffer(bufferId);
  let hostAction: VimHostAction | null = null;
  if (!buf.vimEnabled) {
    return {
      frame: host.withView(buf, viewId, () => host.frameFromLastViewport(buf)),
      handled: false,
      status: host.vimStatusFor(buf),
    };
  }
  if (buf.vimMode === 'insert') {
    if (input.key === 'Escape') {
      buf.vimMode = 'normal';
    } else if (input.key === 'Backspace') {
      await host.deleteBackward(bufferId, viewId);
    } else if (input.key === 'Enter') {
      await host.insertNewline(bufferId, viewId);
    } else if (input.key.length === 1 && !input.ctrl && !input.alt && !input.meta) {
      await host.insertText(bufferId, input.key, viewId);
    }
  } else if (buf.vimMode === 'commandLine') {
    if (input.key === 'Escape') {
      buf.vimMode = 'normal';
      buf.vimCommandPrefix = '';
      buf.vimCommandLine = '';
    } else if (input.key === 'Backspace') {
      buf.vimCommandLine = buf.vimCommandLine.slice(0, -1);
    } else if (input.key === 'Enter') {
      const cmd = buf.vimCommandLine.trim();
      buf.vimMode = 'normal';
      buf.vimCommandPrefix = '';
      buf.vimCommandLine = '';
      if (cmd === 'w') hostAction = { kind: 'save' };
      else if (cmd === 'q') hostAction = { kind: 'close' };
      else if (cmd === 'wq') hostAction = { kind: 'saveAndClose' };
      else if (cmd === 'q!') hostAction = { kind: 'forceClose' };
      else if (cmd === 'set nonu' || cmd === 'set nonumber') {
        hostAction = { kind: 'setLineNumbers', enabled: false, relative: false };
      } else if (cmd === 'set nu' || cmd === 'set number') {
        hostAction = { kind: 'setLineNumbers', enabled: true, relative: false };
      } else if (cmd === 'set rnu' || cmd === 'set relativenumber') {
        hostAction = { kind: 'setLineNumbers', enabled: true, relative: true };
      }
    } else if (input.key.length === 1) {
      buf.vimCommandLine += input.key;
    }
  } else {
    if (buf.vimPendingKeys === '"' && input.key.length === 1 && !input.ctrl && !input.alt) {
      buf.vimActiveRegister = input.key;
      buf.vimPendingKeys = `"${input.key}`;
    } else if (input.key === '"' && !input.ctrl && !input.alt && !input.meta) {
      buf.vimPendingKeys = '"';
    } else if (input.key === 'p' || input.key === 'P') {
      const reg = buf.vimActiveRegister;
      if ((reg === '+' || reg === '*') && input.clipboardText) {
        await host.insertText(bufferId, input.clipboardText, viewId);
      }
      buf.vimPendingKeys = '';
      buf.vimActiveRegister = null;
    } else if (input.key === 'i') {
      buf.vimMode = 'insert';
      buf.vimPendingKeys = '';
      buf.vimActiveRegister = null;
    } else if (input.key === ':') {
      buf.vimMode = 'commandLine';
      buf.vimCommandPrefix = ':';
      buf.vimCommandLine = '';
      buf.vimPendingKeys = '';
      buf.vimActiveRegister = null;
    } else if (input.key === 'v') {
      buf.vimMode = buf.vimMode === 'visual' ? 'normal' : 'visual';
    } else if (input.key === 'V') {
      buf.vimMode = buf.vimMode === 'visualLine' ? 'normal' : 'visualLine';
    } else if (input.key === 'h') {
      await host.moveCarets(bufferId, 'left', 'char', buf.vimMode !== 'normal', viewId);
    } else if (input.key === 'l') {
      await host.moveCarets(bufferId, 'right', 'char', buf.vimMode !== 'normal', viewId);
    } else if (input.key === 'j') {
      await host.moveCarets(bufferId, 'down', 'char', buf.vimMode !== 'normal', viewId);
    } else if (input.key === 'k') {
      await host.moveCarets(bufferId, 'up', 'char', buf.vimMode !== 'normal', viewId);
    } else if (input.key === 'x') {
      await host.deleteForward(bufferId, viewId);
    } else if (input.key === 'u') {
      await host.undo(bufferId, viewId);
    } else if (input.key === 'Escape') {
      buf.vimMode = 'normal';
      buf.vimPendingKeys = '';
      buf.vimActiveRegister = null;
    }
  }
  return {
    frame: host.withView(buf, viewId, () => host.frameFromLastViewport(buf)),
    handled: true,
    status: host.vimStatusFor(buf),
    hostAction,
  };
}

export function checkSpellingInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  firstLine: number,
  lastLine: number,
): SpellIssue[] {
  const buf = host.requireBuffer(bufferId);
  const lines = splitLines(buf.text);
  const issues: SpellIssue[] = [];
  const start = Math.max(1, firstLine);
  const end = Math.min(lines.length, lastLine);
  const knownTypos: Record<string, string[]> = {
    funtion: ['function'],
    mesage: ['message'],
    overveiw: ['overview'],
    paragraf: ['paragraph'],
    teh: ['the'],
    recieve: ['receive'],
  };
  for (let ln = start; ln <= end; ln += 1) {
    const text = lines[ln - 1] ?? '';
    const isProse =
      buf.language === 'markdown' ||
      buf.language === 'plainText' ||
      text.includes('//') ||
      text.includes('"') ||
      text.includes("'");
    if (!isProse) continue;
    for (const m of text.matchAll(/\b[A-Za-z]{3,}\b/g)) {
      const word = m[0];
      const lower = word.toLowerCase();
      if (host.userSpellDict.has(lower) || buf.ignoredSpellWords.has(lower)) continue;
      const suggestions = knownTypos[lower];
      if (suggestions && m.index !== undefined) {
        issues.push({
          lineNumber: ln,
          startCol: m.index + 1,
          endCol: m.index + 1 + word.length,
          word,
          suggestions,
        });
      }
    }
  }
  return issues;
}

export function buildFrameInMemory(
  host: InMemoryEditorBackend,
  buf: MemoryBuffer,
  firstLine: number,
  visibleRows: number,
  firstCol: number,
  visibleCols: number,
): ViewportFrame {
  const allLines = splitLines(buf.text);
  const totalLines = allLines.length;
  const hidden = host.computeHiddenLineSet(buf);
  const totalVisibleLines = Math.max(1, totalLines - hidden.size);
  let startLine = Math.max(1, Math.min(firstLine, totalLines));
  while (startLine > 1 && hidden.has(startLine)) {
    startLine -= 1;
  }
  const startIdx = startLine - 1;
  const targetRows = Math.max(1, visibleRows);

  const isPackageJson = buf.title.toLowerCase() === 'package.json';
  let inScripts = false;
  if (isPackageJson) {
    for (let i = Math.max(0, startIdx - 64); i < startIdx; i += 1) {
      const trimmed = (allLines[i] ?? '').trim();
      if (trimmed.includes('"scripts"') && trimmed.includes('{')) {
        inScripts = true;
      } else if (inScripts && trimmed.startsWith('}')) {
        inScripts = false;
      }
    }
  }

  const lines: FrameLine[] = [];
  const spans: HighlightSpan[][] = [];
  const colors: FrameColorSwatch[] = [];

  let markupState: MarkupScanState = 'normal';
  const isAngularHtml =
    buf.language === 'html' &&
    isAngularHtmlBufferInMemory(buf.path ?? buf.title, allLines, startIdx, targetRows);
  let angularHtmlState: AngularTemplateScanState = { kind: 'text' };
  const isMarkup = (buf.language === 'html' || buf.language === 'xml') && !isAngularHtml;
  if (isMarkup) {
    const scanLimit = Math.min(startIdx, 2000);
    for (let idx = 0; idx < scanLimit; idx += 1) {
      markupState = advanceMarkupState(allLines[idx] ?? '', markupState);
    }
  } else if (isAngularHtml) {
    const lookbackStart = Math.max(0, startIdx - 512);
    for (let idx = lookbackStart; idx < startIdx; idx += 1) {
      angularHtmlState = tokenizeAngularTemplateLineInMemory(
        allLines[idx] ?? '',
        angularHtmlState,
      ).nextState;
    }
  }

  const angularRegions =
    buf.language === 'typeScript' || buf.language === 'javaScript'
      ? detectAngularEmbeddedRegionsInMemory(allLines, buf.language).map((region) => {
          let state: AngularTemplateScanState = { kind: 'text' };
          if (region.kind === 'angularTemplate' && startIdx > region.contentStartRow) {
            const scanFrom = Math.max(region.contentStartRow, startIdx - 512);
            for (let r = scanFrom; r < startIdx; r += 1) {
              const rowLine = allLines[r] ?? '';
              const chars = Array.from(rowLine);
              const sCol = r === region.contentStartRow ? region.contentStartCol : 0;
              const eCol = r === region.contentEndRow ? region.contentEndCol : chars.length;
              if (sCol < eCol) {
                state = tokenizeAngularTemplateLineInMemory(
                  chars.slice(sCol, eCol).join(''),
                  state,
                ).nextState;
              }
            }
          }
          return { region, state };
        })
      : [];

  let maxLineCols = 0;
  const visibleLineSet = new Set<number>();
  const sampleCap = Math.min(totalLines, 2000);
  for (let i = 0; i < sampleCap; i += 1) {
    const len = codePointLength(allLines[i] ?? '');
    if (len > maxLineCols) maxLineCols = len;
  }

  let idx = startIdx;
  while (idx < totalLines && lines.length < targetRows) {
    const fullLine = allLines[idx] ?? '';
    const lineNumber = idx + 1;
    if (hidden.has(lineNumber)) {
      if (isMarkup) {
        markupState = advanceMarkupState(fullLine, markupState);
      } else if (isAngularHtml) {
        angularHtmlState = tokenizeAngularTemplateLineInMemory(
          fullLine,
          angularHtmlState,
        ).nextState;
      } else if (angularRegions.length > 0) {
        overlayAngularRegionsOnLineInMemory(fullLine, idx, [], angularRegions, () => []);
      }
      idx += 1;
      continue;
    }

    const rawLength = codePointLength(fullLine);
    if (rawLength > maxLineCols) {
      maxLineCols = rawLength;
    }
    const sliced = sliceCodePoints(fullLine, firstCol, firstCol + visibleCols);
    let runnableScript: string | null = null;
    if (isPackageJson) {
      const trimmed = fullLine.trim();
      if (trimmed.includes('"scripts"') && trimmed.includes('{')) {
        inScripts = true;
      } else if (inScripts) {
        if (trimmed.startsWith('}')) {
          inScripts = false;
        } else {
          const scriptMatch = /^"([^"]+)"\s*:\s*"/.exec(trimmed);
          if (scriptMatch?.[1]) {
            runnableScript = scriptMatch[1];
          }
        }
      }
    }

    visibleLineSet.add(lineNumber);
    lines.push({
      lineNumber,
      text: sliced,
      displayWidth: codePointLength(sliced),
      rawLength,
      hasRtl: /[\u0590-\u08FF\uFB1D-\uFDFF\uFE70-\uFEFC]/.test(sliced),
      runnableScript,
    });
    if (isAngularHtml) {
      const res = tokenizeAngularTemplateLineInMemory(fullLine, angularHtmlState);
      angularHtmlState = res.nextState;
      spans.push(clipSpansToViewport(res.spans, firstCol, visibleCols));
    } else if (angularRegions.some((r) => idx >= r.region.startRow && idx <= r.region.endRow)) {
      const baseRaw = highlightLineInMemory(
        buf.language,
        fullLine,
        0,
        fullLine.length,
        markupState,
      );
      const overlaid = overlayAngularRegionsOnLineInMemory(
        fullLine,
        idx,
        baseRaw,
        angularRegions,
        (slice) => highlightLineInMemory('css', slice, 0, slice.length),
      );
      spans.push(clipSpansToViewport(overlaid, firstCol, visibleCols));
    } else {
      spans.push(highlightLineInMemory(buf.language, fullLine, firstCol, visibleCols, markupState));
    }
    if (isMarkup) {
      markupState = advanceMarkupState(fullLine, markupState);
    }
    colors.push(...extractLineColorsInMemory(lineNumber, fullLine, firstCol, visibleCols));
    idx += 1;
  }

  const decorations: FrameDecoration[] = [];
  for (const item of buf.decorations) {
    for (let lineNumber = item.startLine; lineNumber <= item.endLine; lineNumber += 1) {
      if (!visibleLineSet.has(lineNumber)) {
        continue;
      }
      const fullLine = allLines[lineNumber - 1] ?? '';
      const fullLen = codePointLength(fullLine);
      const rawStart = lineNumber === item.startLine ? Math.max(0, item.startCol - 1) : 0;
      const rawEnd =
        item.wholeLine || lineNumber < item.endLine
          ? fullLen
          : Math.min(fullLen, Math.max(rawStart, item.endCol - 1));
      const colEnd = firstCol + visibleCols;
      const s = Math.max(rawStart, firstCol) - firstCol;
      const e = Math.min(rawEnd, colEnd) - firstCol;
      if (!item.wholeLine && e <= s) {
        continue;
      }
      decorations.push({
        lineNumber,
        startCol: s,
        endCol: Math.max(s, e),
        kind: item.kind,
        owner: item.owner,
        message: item.message ?? null,
        gutter: lineNumber === item.startLine ? (item.gutter ?? null) : null,
        wholeLine: Boolean(item.wholeLine),
      });
    }
  }

  const primary = buf.carets[0] ?? {
    anchor: { line: 1, column: 1 },
    head: { line: 1, column: 1 },
  };

  const totalBytes = utf8ByteLength(buf.text);
  const largeFileProfile = evaluateLargeFileProfileClient(totalBytes, totalLines, maxLineCols);
  let viewportBrackets: BracketColorSpan[] = [];
  let matchingBracket: MatchingBracketPair | null = null;
  if (!largeFileProfile.disableBrackets) {
    const scanStart = totalLines <= 2_000 ? 0 : Math.max(0, startLine - 1 - 256);
    const scanEnd =
      totalLines <= 2_000 ? totalLines : Math.min(totalLines, startLine + targetRows + 256);
    const sliceForScan: Array<{ lineNumber: number; text: string }> = [];
    for (let i = scanStart; i < scanEnd; i += 1) {
      sliceForScan.push({ lineNumber: i + 1, text: allLines[i] ?? '' });
    }
    const bracketMap = computeBracketColorMap(sliceForScan);
    viewportBrackets = [];
    for (const fl of lines) {
      const lineMap = bracketMap.get(fl.lineNumber);
      if (!lineMap) continue;
      const lineText = allLines[fl.lineNumber - 1] ?? '';
      for (const info of lineMap.values()) {
        viewportBrackets.push({
          lineNumber: fl.lineNumber,
          col: info.col,
          ch: lineText[info.col] ?? '(',
          depth: info.depth,
          unmatched: info.unmatched,
        });
      }
    }
    matchingBracket = findMatchingBracketInMemory(allLines, primary.head);
  }

  if (buf.text !== buf.lastRevisionText) {
    buf.revision += 1;
    buf.lastRevisionText = buf.text;
    host.scheduleDerivedPush(buf);
  }

  const textSafetyFindings: TextSafetyFinding[] = [];
  for (const fl of lines) {
    if (!/[^\x20-\x7E\t]/.test(fl.text)) continue;
    let col = firstCol + 1;
    for (const ch of fl.text) {
      const cp = ch.codePointAt(0) ?? 0;
      const hex = 'U+' + cp.toString(16).toUpperCase().padStart(4, '0');
      if (
        (cp >= 0x202a && cp <= 0x202e) ||
        (cp >= 0x2066 && cp <= 0x2069) ||
        cp === 0x200e ||
        cp === 0x200f ||
        cp === 0x061c
      ) {
        textSafetyFindings.push({
          lineNumber: fl.lineNumber,
          startCol: col,
          endCol: col + 1,
          codePoint: hex,
          label: cp === 0x202e ? 'RLO' : 'BIDI',
          kind: 'bidiControl',
          message: `Invisible Bidi control ${hex} (Trojan Source risk)`,
        });
      } else if (cp === 0x200b || cp === 0x200c || cp === 0xfeff || cp === 0x2060) {
        textSafetyFindings.push({
          lineNumber: fl.lineNumber,
          startCol: col,
          endCol: col + 1,
          codePoint: hex,
          label: 'INV',
          kind: 'invisibleChar',
          message: `Invisible character ${hex}`,
        });
      }
      col += 1;
    }
  }

  return {
    totalLines,
    totalBytes,
    totalVisibleLines,
    firstLine: startLine,
    firstCol,
    maxLineCols,
    lineEnding: buf.lineEnding,
    encoding: buf.encoding,
    dirty: buf.text !== buf.savedText,
    documentRevision: buf.revision,
    readOnly: buf.readOnly,
    readOnlyReason: buf.readOnly ? 'manualToggle' : null,
    language: buf.language,
    indentStyle: { ...buf.indentStyle },
    tabSize: buf.tabSize,
    caret: { ...primary.head },
    carets: host.cloneCarets(buf.carets),
    lines,
    spans,
    decorations,
    colors,
    foldedLineStarts: Array.from(buf.collapsedFolds).sort((a, b) => a - b),
    matchingBracket,
    viewportBrackets,
    largeFileProfile,
    textSafetyFindings,
    vimState: buf.vimEnabled ? host.vimStatusFor(buf) : null,
  };
}

export function getEnclosingBlockInMemory(
  host: InMemoryEditorBackend,
  bufferId: string,
  position: EditorPosition,
): EnclosingBlockRange | null {
  const buf = host.buffers.get(bufferId);
  if (!buf || !buf.text) {
    return null;
  }
  const lines = buf.text.split('\n');
  const targetIdx = Math.max(0, Math.min(lines.length - 1, position.line - 1));
  let startIdx = targetIdx;
  let foundOpen = false;
  let braceBalance = 0;
  for (let i = targetIdx; i >= 0; i -= 1) {
    const line = lines[i] ?? '';
    for (let c = line.length - 1; c >= 0; c -= 1) {
      const ch = line[c];
      if (ch === '}') braceBalance += 1;
      else if (ch === '{') {
        if (braceBalance === 0) {
          startIdx = i;
          foundOpen = true;
          break;
        }
        braceBalance -= 1;
      }
    }
    if (foundOpen) break;
  }
  if (!foundOpen) {
    return null;
  }
  let depth = 0;
  let endIdx = startIdx;
  let closed = false;
  for (let i = startIdx; i < lines.length; i += 1) {
    const line = lines[i] ?? '';
    for (const ch of line) {
      if (ch === '{') depth += 1;
      else if (ch === '}') {
        depth -= 1;
        if (depth === 0) {
          endIdx = i;
          closed = true;
          break;
        }
      }
    }
    if (closed) break;
  }
  if (!closed) {
    return null;
  }
  const startLine = startIdx + 1;
  const endLine = endIdx + 1;
  const endColumn = (lines[endIdx]?.length ?? 0) + 1;
  const text = lines.slice(startIdx, endIdx + 1).join('\n');
  const encoder = new TextEncoder();
  const before = lines.slice(0, startIdx).join('\n') + (startIdx > 0 ? '\n' : '');
  const startByte = encoder.encode(before).length;
  const endByte = startByte + encoder.encode(text).length;
  const header = (lines[startIdx] ?? '').trim();
  const nodeKind = header.includes('function')
    ? 'function_declaration'
    : header.includes('class')
      ? 'class_declaration'
      : header.startsWith('if')
        ? 'if_statement'
        : 'block';
  return {
    nodeKind,
    startLine,
    startColumn: 1,
    endLine,
    endColumn,
    startByte,
    endByte,
    text,
    bufferVersion: buf.revision,
  };
}
