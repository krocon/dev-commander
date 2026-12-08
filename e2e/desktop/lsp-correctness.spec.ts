import { expect, test } from '@playwright/test';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

/**
 * Prompt 018 Real Desktop E2E Verification against real `typescript-language-server`:
 *
 * Proves end-to-end inside the compiled Tauri 2 desktop binary (`dev-commander-ide`) that:
 * 1. Rust-internal incremental Rope sync (`editor_open_file`, `editor_apply_edit`, `editor_undo`)
 *    keeps `typescript-language-server` synchronized without any `lsp_did_change` IPC calls.
 * 2. UTF-8 / UTF-16 <-> 1-based Unicode scalar position conversion in `dc-lsp` handles Emoji (`🚀`)
 *    and CJK (`日本語`) accurately across Go to Definition, Type Definition, Diagnostics, Document
 *    Highlights, Selection Ranges, Prepare Rename, and Cross-File Rename.
 * 3. Semantic Tokens from `typescript-language-server` are decoded in Rust and merged directly into
 *    `editor_get_frame` spans.
 * 4. `lsp_preview_workspace_edit` + `lsp_apply_workspace_edit` cleanly rename symbols across files
 *    while keeping Emoji/CJK prefixes intact and reloading open Rust editor buffers automatically.
 */
test.describe('Prompt 018: Live LSP Correctness with Emoji/CJK & Incremental Sync', () => {
  test('Go to Definition, Diagnostics, Semantic Tokens, Preview & Cross-File Rename after Emoji with real typescript-language-server', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-lsp018-');
    let app: DesktopAppSession | null = null;

    const targetSource = [
      'export interface RocketPayload {',
      '  readonly score: number;',
      '}',
      '',
      'export function computeEmojiValue(input: number): RocketPayload {',
      '  return { score: input + 1 };',
      '}',
      '',
    ].join('\n');

    // Exact 1-based Unicode scalar columns on lines 3 & 4:
    // Line 3: `const msg = '🚀'; const res = computeEmojiValue(41);`
    //          cols 1..13 = "const msg = '", col 14 = '🚀' (2 UTF-16 units / 4 UTF-8 bytes),
    //          cols 15..23 = "'; const ", cols 24..26 = "res", cols 27..29 = " = ",
    //          cols 30..46 = "computeEmojiValue" (end col 47), col 47 = '(', cols 48..49 = "41" (end col 50).
    // Line 4: `const 日本語 = /* 🚀 */ computeEmojiValue(res.score);`
    //          CJK (9 UTF-8 bytes) + Emoji (2 UTF-16 units / 4 UTF-8 bytes) BEFORE `computeEmojiValue`!
    const callerSource = [
      "import { computeEmojiValue } from './emoji-target';",
      '',
      "const msg = '🚀'; const res = computeEmojiValue(41);",
      'const 日本語 = /* 🚀 */ computeEmojiValue(res.score);',
      'export const total = `${msg}:${res.score + 日本語.score}`;',
      '',
    ].join('\n');

    fixture.writeFile('src/emoji-target.ts', targetSource);
    fixture.writeFile('src/emoji-caller.ts', callerSource);

    try {
      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      const targetPath = path.join(fixture.rootDir, 'src/emoji-target.ts');
      const callerPath = path.join(fixture.rootDir, 'src/emoji-caller.ts');
      const targetUri = pathToFileURL(targetPath).href;
      const callerUri = pathToFileURL(callerPath).href;

      // Ensure real typescript-language-server is detected (never silently skipped!)
      const detected = await app.evalAsync<
        { kind: string; name: string; command: string; source: string }[]
      >(
        `return await window.__TAURI_INTERNALS__.invoke('lsp_detect_servers', { workspaceRoot: args.workspaceRoot });`,
        { workspaceRoot: fixture.rootDir },
      );
      const tsDetected = detected.find((s) => s.kind === 'typeScript');
      expect(
        tsDetected,
        `Expected TypeScript LSP binary in PATH, found: ${JSON.stringify(detected)}`,
      ).toBeTruthy();

      const result = await app.evalAsync<{
        serverEncoding: string;
        defUri: string;
        defLine: number;
        defCol: number;
        typeDefUri: string;
        typeDefLine: number;
        diagLine: number;
        diagCol: number;
        diagCount: number;
        highlightLines: number[];
        docSymbolNames: string[];
        foldingCount: number;
        selectionHasParent: boolean;
        semanticSpanCount: number;
        prepareStartCol: number;
        prepareEndCol: number;
        previewFileCount: number;
        previewWarnings: string[];
        appliedFiles: string[];
        reloadedCallerText: string;
      }>(
        `
          const status = await window.__TAURI_INTERNALS__.invoke('lsp_start_server', {
            workspaceRoot: args.workspaceRoot,
            kind: 'typeScript',
          });

          // Open both files via real Rust editor_open_file (triggers Rust-internal didOpen)
          await window.__TAURI_INTERNALS__.invoke('editor_open_file', { path: args.targetPath });
          const callerBuf = await window.__TAURI_INTERNALS__.invoke('editor_open_file', {
            path: args.callerPath,
          });

          // 1. Go to Definition AFTER Emoji '🚀' on line 3 (scalar col 32 is inside 'computeEmojiValue')
          let defs = [];
          const defDeadline = Date.now() + 25_000;
          while (Date.now() < defDeadline) {
            defs = await window.__TAURI_INTERNALS__.invoke('lsp_definition', {
              uri: args.callerUri,
              position: { line: 3, column: 32 },
            });
            if (Array.isArray(defs) && defs.length > 0) break;
            await new Promise((r) => setTimeout(r, 300));
          }
          if (!defs.length) throw new Error('lsp_definition after emoji returned empty');

          // 2. Type Definition on 'res' AFTER Emoji '🚀' (line 3, scalar col 25 -> RocketPayload in emoji-target.ts line 1)
          const typeDefs = await window.__TAURI_INTERNALS__.invoke('lsp_type_definition', {
            uri: args.callerUri,
            position: { line: 3, column: 25 },
          });

          // 3. Incremental edit AFTER Emoji '🚀': replace 41 (line 3, scalar cols 48..50) with "oops"
          await window.__TAURI_INTERNALS__.invoke('editor_apply_edit', {
            bufferId: callerBuf.id,
            edit: {
              kind: 'replaceRange',
              start: { line: 3, column: 48 },
              end: { line: 3, column: 50 },
              text: '"oops"',
            },
          });

          // Wait for real TS diagnostic (push or pull) reporting exact 1-based scalar col after '🚀'
          let diags = [];
          const diagDeadline = Date.now() + 20_000;
          while (Date.now() < diagDeadline) {
            const pulled = await window.__TAURI_INTERNALS__.invoke('lsp_pull_diagnostics', {
              uri: args.callerUri,
            });
            diags = pulled && Array.isArray(pulled.diagnostics) ? pulled.diagnostics : [];
            if (diags.length === 0) {
              diags = await window.__TAURI_INTERNALS__.invoke('lsp_get_diagnostics', {
                uri: args.callerUri,
              });
            }
            if (diags.length > 0) break;
            await new Promise((r) => setTimeout(r, 300));
          }
          if (!diags.length) throw new Error('Expected TS diagnostic after incremental edit past emoji');
          const primaryDiag = diags[0];

          // Restore valid code via Rust editor_undo (proves undo syncs incrementally!)
          await window.__TAURI_INTERNALS__.invoke('editor_undo', { bufferId: callerBuf.id });
          await new Promise((r) => setTimeout(r, 300));

          // 4. Document Highlight on 'computeEmojiValue' after '🚀' (lines 1, 3, 4)
          const highlights = await window.__TAURI_INTERNALS__.invoke('lsp_document_highlight', {
            uri: args.callerUri,
            position: { line: 3, column: 33 },
          });

          // 5. Document Symbols, Folding Ranges, Selection Ranges
          const docSymbols = await window.__TAURI_INTERNALS__.invoke('lsp_document_symbol', {
            uri: args.callerUri,
          });
          const folding = await window.__TAURI_INTERNALS__.invoke('lsp_folding_ranges', {
            uri: args.targetUri,
          });
          const selRanges = await window.__TAURI_INTERNALS__.invoke('lsp_selection_ranges', {
            uri: args.callerUri,
            positions: [{ line: 3, column: 33 }],
          });

          // 6. Semantic Tokens installed into Rust EditorSession & rendered in ViewportFrame
          await window.__TAURI_INTERNALS__.invoke('lsp_semantic_tokens', {
            uri: args.callerUri,
          });
          const frame = await window.__TAURI_INTERNALS__.invoke('editor_get_frame', {
            bufferId: callerBuf.id,
            firstLine: 1,
            visibleRows: 10,
            firstCol: 0,
            visibleCols: 120,
          });
          const allSpans = (frame.spans || []).flat();
          const semanticSpanCount = allSpans.filter((s) => !!s.semanticType).length;

          // 7. Prepare Rename + Cross-File Rename AFTER Emoji '🚀' + Preview + Apply
          const prepared = await window.__TAURI_INTERNALS__.invoke('lsp_prepare_rename', {
            uri: args.callerUri,
            position: { line: 3, column: 33 },
          });
          const wsEdit = await window.__TAURI_INTERNALS__.invoke('lsp_rename', {
            uri: args.callerUri,
            position: { line: 3, column: 33 },
            newName: 'computeRocketScore',
          });
          if (!wsEdit) throw new Error('lsp_rename after emoji returned null');

          const preview = await window.__TAURI_INTERNALS__.invoke('lsp_preview_workspace_edit', {
            workspaceRoot: args.workspaceRoot,
            edit: wsEdit,
            label: 'Rename computeEmojiValue to computeRocketScore',
          });
          const appliedFiles = await window.__TAURI_INTERNALS__.invoke('lsp_apply_workspace_edit', {
            workspaceRoot: args.workspaceRoot,
            edit: wsEdit,
          });
          const reloadedCallerText = await window.__TAURI_INTERNALS__.invoke('editor_get_text', {
            bufferId: callerBuf.id,
          });

          return {
            serverEncoding: status.positionEncoding || 'utf-16',
            defUri: defs[0].uri,
            defLine: defs[0].range.start.line,
            defCol: defs[0].range.start.column,
            typeDefUri: typeDefs[0]?.uri || '',
            typeDefLine: typeDefs[0]?.range?.start?.line || 0,
            diagLine: primaryDiag.range.start.line,
            diagCol: primaryDiag.range.start.column,
            diagCount: diags.length,
            highlightLines: (highlights || []).map((h) => h.range.start.line).sort((a, b) => a - b),
            docSymbolNames: (docSymbols || []).map((s) => s.name),
            foldingCount: (folding || []).length,
            selectionHasParent: Boolean(selRanges?.[0]?.parent),
            semanticSpanCount,
            prepareStartCol: prepared?.range?.start?.column || 0,
            prepareEndCol: prepared?.range?.end?.column || 0,
            previewFileCount: (preview?.fileEdits || []).length,
            previewWarnings: preview?.warnings || [],
            appliedFiles,
            reloadedCallerText,
          };
        `,
        { workspaceRoot: fixture.rootDir, targetPath, callerPath, targetUri, callerUri },
        60_000,
      );

      // Assert exact 1-based Unicode scalar Go to Definition after Emoji '🚀'
      expect(result.defUri).toContain('emoji-target.ts');
      expect(result.defLine).toBe(5);
      expect(result.defCol).toBe(17);

      // Assert Type Definition on 'res' after Emoji '🚀' -> RocketPayload line 1
      expect(result.typeDefUri).toContain('emoji-target.ts');
      expect(result.typeDefLine).toBe(1);

      // Assert Diagnostic on line 3 after Emoji '🚀' lands on exact scalar col 48 ("oops")
      expect(result.diagCount).toBeGreaterThan(0);
      expect(result.diagLine).toBe(3);
      expect(result.diagCol).toBe(48);

      // Assert Document Highlights, Symbols, Folding Ranges, Selection Ranges, Semantic Tokens in Frame
      expect(result.highlightLines).toEqual(expect.arrayContaining([1, 3, 4]));
      expect(result.docSymbolNames).toEqual(
        expect.arrayContaining(['msg', 'res', '日本語', 'total']),
      );
      expect(result.foldingCount).toBeGreaterThan(0);
      expect(result.selectionHasParent).toBe(true);
      expect(result.semanticSpanCount).toBeGreaterThan(0);

      // Assert Prepare Rename exact scalar span after '🚀' (cols 30..47 = 'computeEmojiValue')
      expect(result.prepareStartCol).toBe(30);
      expect(result.prepareEndCol).toBe(47);

      // Assert Preview & Atomic Cross-File Rename on disk AND reloaded Rust Rope buffer
      expect(result.previewFileCount).toBe(2);
      expect(result.previewWarnings).toEqual([]);
      expect(result.appliedFiles.length).toBeGreaterThanOrEqual(2);

      const callerOnDisk = fixture.readFile('src/emoji-caller.ts');
      const targetOnDisk = fixture.readFile('src/emoji-target.ts');
      expect(callerOnDisk).toContain("import { computeRocketScore } from './emoji-target';");
      expect(callerOnDisk).toContain("const msg = '🚀'; const res = computeRocketScore(41);");
      expect(callerOnDisk).toContain('const 日本語 = /* 🚀 */ computeRocketScore(res.score);');
      expect(targetOnDisk).toContain(
        'export function computeRocketScore(input: number): RocketPayload {',
      );
      expect(result.reloadedCallerText).toContain(
        "const msg = '🚀'; const res = computeRocketScore(41);",
      );
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });
});
