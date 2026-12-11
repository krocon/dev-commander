import { describe, expect, it } from 'vitest';
import {
  EditorPosition,
  InMemoryEditorBackend,
  MoveDirection,
  MoveGranularity,
  TextContextLimits,
  TextContextSlice,
  evaluateLargeFileProfileClient,
  tagDepthsForLines,
} from '@dev-commander/super-editor';
import rawConformanceSuite from '../../../../tests/conformance/editor-engine-conformance.json';

interface ConformanceSuite {
  readonly schemaVersion: number;
  readonly textContextVectors: readonly {
    readonly name: string;
    readonly text: string;
    readonly position: EditorPosition | null;
    readonly limits: TextContextLimits;
    readonly expected: TextContextSlice;
  }[];
  readonly tagDepthVectors: readonly {
    readonly name: string;
    readonly text: string;
    readonly lines: readonly number[];
    readonly expected: readonly number[];
  }[];
  readonly largeFileProfileVectors: readonly {
    readonly name: string;
    readonly byteLen: number;
    readonly lineCount: number;
    readonly maxLineChars: number;
    readonly expected: {
      readonly tier: string;
      readonly active: boolean;
      readonly asyncTreesitter: boolean;
      readonly disableTreesitter: boolean;
      readonly disableFullTextSync: boolean;
      readonly disableLspSync: boolean;
      readonly disableSemanticTokens: boolean;
      readonly disableFolding: boolean;
      readonly disableBrackets: boolean;
      readonly disableMinimap: boolean;
      readonly disableWordWrap: boolean;
      readonly disableLiveLinting: boolean;
      readonly viewportFoldsOnly: boolean;
    };
  }[];
  readonly sessionCases: readonly {
    readonly name: string;
    readonly path: string;
    readonly initialText?: string;
    readonly repeatChar?: string;
    readonly repeatCount?: number;
    readonly steps: readonly (
      | { readonly op: 'setCaret'; readonly line: number; readonly column: number }
      | { readonly op: 'addCaret'; readonly line: number; readonly column: number }
      | {
          readonly op: 'setSelection';
          readonly anchor: { readonly line: number; readonly column: number };
          readonly head: { readonly line: number; readonly column: number };
        }
      | {
          readonly op: 'moveCarets';
          readonly direction: MoveDirection;
          readonly granularity: MoveGranularity;
          readonly extend?: boolean;
        }
      | { readonly op: 'insertText'; readonly text: string }
      | { readonly op: 'insertWithAutoClose'; readonly text: string }
      | { readonly op: 'insertNewline' }
      | { readonly op: 'deleteBackward' }
      | { readonly op: 'deleteForward' }
      | { readonly op: 'undo' }
      | { readonly op: 'redo' }
      | { readonly op: 'toggleFold'; readonly startLine: number }
    )[];
    readonly frameRequest?: {
      readonly firstLine: number;
      readonly visibleRows: number;
      readonly firstCol: number;
      readonly visibleCols: number;
    };
    readonly expect: {
      readonly text?: string;
      readonly caret?: { readonly line: number; readonly column: number };
      readonly anchor?: { readonly line: number; readonly column: number };
      readonly virtualCol?: number;
      readonly caretCount?: number;
      readonly dirty?: boolean;
      readonly totalLines?: number;
      readonly totalBytes?: number;
      readonly minRevision?: number;
      readonly tier?: string;
      readonly matchingBracket?: {
        readonly open: { readonly line: number; readonly column: number };
        readonly close: { readonly line: number; readonly column: number };
      };
      readonly minViewportBrackets?: number;
      readonly firstCol?: number;
      readonly firstLineTextLen?: number;
      readonly firstLineRawLen?: number;
      readonly maxLineCols?: number;
      readonly foldedLineStarts?: readonly number[];
      readonly maxVisibleLines?: number;
    };
  }[];
}

function loadConformanceSuite(): ConformanceSuite {
  return rawConformanceSuite as unknown as ConformanceSuite;
}

describe('Prompt 021 (Requirement E): Shared Rust <-> TS Editor Engine Conformance Suite', () => {
  const suite = loadConformanceSuite();

  it('matches Rust Document::text_context across every bounded text-context vector', async () => {
    expect(suite.textContextVectors.length).toBeGreaterThan(0);

    for (const vec of suite.textContextVectors) {
      const backend = new InMemoryEditorBackend();
      const buf = await backend.createBuffer({ title: 'ctx.txt', text: vec.text });
      expect(
        await backend.getTextContext(buf.id, vec.position, vec.limits),
        `text context mismatch for vector '${vec.name}'`,
      ).toEqual(vec.expected);
    }
  });

  it('matches Rust tag_depths_for_lines across every HTML/XML tag-depth vector', async () => {
    expect(suite.tagDepthVectors.length).toBeGreaterThan(0);

    for (const vec of suite.tagDepthVectors) {
      expect(
        tagDepthsForLines(vec.text, vec.lines),
        `tag depth mismatch for vector '${vec.name}'`,
      ).toEqual(vec.expected);

      // The in-memory backend answers `getTagDepths` with exactly these depths for markup buffers.
      const backend = new InMemoryEditorBackend();
      const buf = await backend.createBuffer({
        title: 'page.html',
        language: 'html',
        text: vec.text,
      });
      expect((await backend.getTagDepths(buf.id, vec.lines)).depths).toEqual(vec.expected);
    }
  });

  it('matches Rust evaluate_large_file_profile across every tier vector', () => {
    expect(suite.schemaVersion).toBe(1);
    expect(suite.largeFileProfileVectors.length).toBeGreaterThan(0);

    for (const vec of suite.largeFileProfileVectors) {
      const actual = evaluateLargeFileProfileClient(vec.byteLen, vec.lineCount, vec.maxLineChars);
      expect(actual.tier, vec.name).toBe(vec.expected.tier);
      expect(actual.active, vec.name).toBe(vec.expected.active);
      expect(actual.asyncTreesitter, vec.name).toBe(vec.expected.asyncTreesitter);
      expect(actual.disableTreesitter, vec.name).toBe(vec.expected.disableTreesitter);
      expect(actual.disableFullTextSync, vec.name).toBe(vec.expected.disableFullTextSync);
      expect(actual.disableLspSync, vec.name).toBe(vec.expected.disableLspSync);
      expect(actual.disableSemanticTokens, vec.name).toBe(vec.expected.disableSemanticTokens);
      expect(actual.disableFolding, vec.name).toBe(vec.expected.disableFolding);
      expect(actual.disableBrackets, vec.name).toBe(vec.expected.disableBrackets);
      expect(actual.disableMinimap, vec.name).toBe(vec.expected.disableMinimap);
      expect(actual.disableWordWrap, vec.name).toBe(vec.expected.disableWordWrap);
      expect(actual.disableLiveLinting, vec.name).toBe(vec.expected.disableLiveLinting);
      expect(actual.viewportFoldsOnly, vec.name).toBe(vec.expected.viewportFoldsOnly);
    }
  });

  for (const c of suite.sessionCases) {
    it(`session conformance: ${c.name}`, async () => {
      const backend = new InMemoryEditorBackend();
      const initial =
        c.initialText ?? (c.repeatChar && c.repeatCount ? c.repeatChar.repeat(c.repeatCount) : '');
      const buf = await backend.createBuffer({
        title: c.path,
        path: c.path,
        text: initial,
      });

      for (const step of c.steps) {
        switch (step.op) {
          case 'setCaret':
            await backend.setCaret(buf.id, { line: step.line, column: step.column });
            break;
          case 'addCaret':
            await backend.addCaret(buf.id, { line: step.line, column: step.column });
            break;
          case 'setSelection':
            await backend.setSelection(buf.id, step.anchor, step.head);
            break;
          case 'moveCarets':
            await backend.moveCarets(
              buf.id,
              step.direction,
              step.granularity,
              step.extend ?? false,
            );
            break;
          case 'insertText':
            await backend.insertText(buf.id, step.text);
            break;
          case 'insertWithAutoClose':
            await backend.insertWithAutoClose(buf.id, step.text);
            break;
          case 'insertNewline':
            await backend.insertNewline(buf.id);
            break;
          case 'deleteBackward':
            await backend.deleteBackward(buf.id);
            break;
          case 'deleteForward':
            await backend.deleteForward(buf.id);
            break;
          case 'undo':
            await backend.undo(buf.id);
            break;
          case 'redo':
            await backend.redo(buf.id);
            break;
          case 'toggleFold':
            await backend.toggleFold(buf.id, step.startLine);
            break;
        }
      }

      const req = c.frameRequest ?? {
        firstLine: 1,
        visibleRows: 40,
        firstCol: 0,
        visibleCols: 240,
      };
      const frame = await backend.getViewportFrame(
        buf.id,
        req.firstLine,
        req.visibleRows,
        req.firstCol,
        req.visibleCols,
      );

      if (c.expect.text !== undefined) {
        expect(await backend.getBufferText(buf.id)).toBe(c.expect.text);
      }
      if (c.expect.caret !== undefined) {
        expect(frame.caret).toEqual(c.expect.caret);
      }
      if (c.expect.anchor !== undefined) {
        expect(frame.carets[0]?.anchor).toEqual(c.expect.anchor);
      }
      if (c.expect.virtualCol !== undefined) {
        expect(frame.carets[0]?.virtualCol).toBe(c.expect.virtualCol);
      }
      if (c.expect.caretCount !== undefined) {
        expect(frame.carets.length).toBe(c.expect.caretCount);
      }
      if (c.expect.dirty !== undefined) {
        expect(frame.dirty).toBe(c.expect.dirty);
      }
      if (c.expect.totalLines !== undefined) {
        expect(frame.totalLines).toBe(c.expect.totalLines);
      }
      if (c.expect.totalBytes !== undefined) {
        expect(frame.totalBytes).toBe(c.expect.totalBytes);
      }
      if (c.expect.minRevision !== undefined) {
        expect(frame.documentRevision ?? 0).toBeGreaterThanOrEqual(c.expect.minRevision);
      }
      if (c.expect.tier !== undefined) {
        expect(frame.largeFileProfile?.tier).toBe(c.expect.tier);
      }
      if (c.expect.matchingBracket !== undefined) {
        expect(frame.matchingBracket).toEqual(c.expect.matchingBracket);
      }
      if (c.expect.minViewportBrackets !== undefined) {
        expect((frame.viewportBrackets ?? []).length).toBeGreaterThanOrEqual(
          c.expect.minViewportBrackets,
        );
      }
      if (c.expect.firstCol !== undefined) {
        expect(frame.firstCol).toBe(c.expect.firstCol);
      }
      if (c.expect.firstLineTextLen !== undefined) {
        expect(Array.from(frame.lines[0]?.text ?? '').length).toBe(c.expect.firstLineTextLen);
      }
      if (c.expect.firstLineRawLen !== undefined) {
        expect(frame.lines[0]?.rawLength).toBe(c.expect.firstLineRawLen);
      }
      if (c.expect.maxLineCols !== undefined) {
        expect(frame.maxLineCols).toBe(c.expect.maxLineCols);
      }
      if (c.expect.foldedLineStarts !== undefined) {
        expect(frame.foldedLineStarts).toEqual(c.expect.foldedLineStarts);
      }
      if (c.expect.maxVisibleLines !== undefined) {
        expect(frame.totalVisibleLines).toBeLessThanOrEqual(c.expect.maxVisibleLines);
      }
    });
  }
});
