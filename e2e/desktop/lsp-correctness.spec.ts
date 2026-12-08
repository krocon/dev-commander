import { expect, test } from '@playwright/test';
import fs from 'node:fs';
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

  test('renders real <dc-workspace-edit-preview-modal> for CreateFile/RenameFile/DeleteFile with destructive Cancel autofocus and applies ordered ops via UI', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-lsp018-modal-');
    let app: DesktopAppSession | null = null;
    try {
      const createdPath = path.join(fixture.rootDir, 'src/generated-modal.ts');
      const renameOldPath = path.join(fixture.rootDir, 'src/rename-me.ts');
      const renameNewPath = path.join(fixture.rootDir, 'src/renamed-by-modal.ts');
      const deletePath = path.join(fixture.rootDir, 'src/obsolete-by-modal.ts');
      const replyMarkerPath = path.join(fixture.rootDir, 'src/.apply-edit-reply.json');

      // "const 🚀 = oldSymbol();\n": UTF-16 cols for "oldSymbol" are 11..20 (scalar 10..19)
      fixture.writeFile('src/rename-me.ts', 'const 🚀 = oldSymbol();\n');
      fixture.writeFile('src/obsolete-by-modal.ts', 'export const obsolete = true;\n');

      // Install a minimal real stdio LSP server binary inside an ISOLATED temp directory
      // (never touching symlinked `node_modules/.bin`) and inject it via `extraEnv.PATH`.
      const binDir = path.join(fixture.rootDir, '.e2e-lsp-bin');
      fs.mkdirSync(binDir, { recursive: true });
      fs.writeFileSync(path.join(binDir, 'package.json'), '{"type":"commonjs"}\n', 'utf8');
      const scriptBody = `
const fs = require('node:fs');
const createdUri = ${JSON.stringify(pathToFileURL(createdPath).href)};
const renameOldUri = ${JSON.stringify(pathToFileURL(renameOldPath).href)};
const renameNewUri = ${JSON.stringify(pathToFileURL(renameNewPath).href)};
const deleteUri = ${JSON.stringify(pathToFileURL(deletePath).href)};
const replyMarker = ${JSON.stringify(replyMarkerPath)};

let buf = Buffer.alloc(0);
function send(msg) {
  const body = Buffer.from(JSON.stringify(msg), 'utf8');
  process.stdout.write('Content-Length: ' + body.length + '\\r\\n\\r\\n');
  process.stdout.write(body);
}

process.stdin.on('data', (chunk) => {
  buf = Buffer.concat([buf, chunk]);
  while (true) {
    const sep = buf.indexOf('\\r\\n\\r\\n');
    if (sep < 0) return;
    const header = buf.slice(0, sep).toString('ascii');
    const m = /Content-Length:\\s*(\\d+)/i.exec(header);
    if (!m) return;
    const len = Number.parseInt(m[1], 10);
    if (buf.length < sep + 4 + len) return;
    const payload = buf.slice(sep + 4, sep + 4 + len).toString('utf8');
    buf = buf.slice(sep + 4 + len);
    const msg = JSON.parse(payload);
    if (msg.method === 'initialize') {
      send({
        jsonrpc: '2.0',
        id: msg.id,
        result: {
          capabilities: {
            positionEncoding: 'utf-16',
            textDocumentSync: 2,
          },
        },
      });
    } else if (msg.method === 'initialized') {
      setTimeout(() => {
        send({
          jsonrpc: '2.0',
          id: 777,
          method: 'workspace/applyEdit',
          params: {
            label: 'Modal Resource Ops Refactor',
            edit: {
              documentChanges: [
                { kind: 'create', uri: createdUri },
                {
                  textDocument: { uri: createdUri, version: null },
                  edits: [{
                    range: { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } },
                    newText: "export const createdByModal = '🚀';\\n",
                  }],
                },
                { kind: 'rename', oldUri: renameOldUri, newUri: renameNewUri },
                {
                  textDocument: { uri: renameNewUri, version: null },
                  edits: [{
                    range: { start: { line: 0, character: 11 }, end: { line: 0, character: 20 } },
                    newText: 'renamedAfterMove',
                  }],
                },
                { kind: 'delete', uri: deleteUri },
              ],
            },
          },
        });
      }, 150);
    } else if (msg.id === 777 && msg.result) {
      fs.writeFileSync(replyMarker, JSON.stringify(msg.result), 'utf8');
    } else if (msg.method === 'shutdown') {
      send({ jsonrpc: '2.0', id: msg.id, result: null });
    } else if (msg.method === 'exit') {
      process.exit(0);
    } else if (msg.id !== undefined && msg.method) {
      send({ jsonrpc: '2.0', id: msg.id, result: null });
    }
  }
});
`;
      if (process.platform === 'win32') {
        const jsPath = path.join(binDir, 'vscode-eslint-language-server.cjs');
        fs.writeFileSync(jsPath, scriptBody, 'utf8');
        fs.writeFileSync(
          path.join(binDir, 'vscode-eslint-language-server.cmd'),
          `@echo off\r\nnode "%~dp0vscode-eslint-language-server.cjs" %*\r\n`,
          'utf8',
        );
      } else {
        const binPath = path.join(binDir, 'vscode-eslint-language-server');
        fs.writeFileSync(binPath, `#!/usr/bin/env node\n${scriptBody}`, 'utf8');
        fs.chmodSync(binPath, 0o755);
      }

      const existingPath = process.env['PATH'] ?? process.env['Path'] ?? '';
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        extraEnv: {
          PATH: `${binDir}${path.delimiter}${existingPath}`,
        },
      });

      // Start the workspace ESLint LSP server via real Tauri IPC; it pushes `workspace/applyEdit`
      // over `Channel<LspEvent>` which opens the real Angular `<dc-workspace-edit-preview-modal>`.
      await app.evalAsync(
        `
          await window.__TAURI_INTERNALS__.invoke('lsp_start_server', {
            workspaceRoot: args.workspaceRoot,
            kind: 'eslint',
          });
        `,
        { workspaceRoot: fixture.rootDir },
        30_000,
      );

      // Wait for real `<dc-workspace-edit-preview-modal>` native `<dialog>` to open with all 3 typed badges!
      const modalState = await app.waitFor<
        | {
            title: string;
            badgeKinds: string[];
            badgeTexts: string[];
            hasWarningBanner: boolean;
            cancelHasAutofocus: boolean;
            applyIsDanger: boolean;
            modifiedFileCount: number;
          }
        | false
      >(
        `
          const dialog = document.querySelector('dc-workspace-edit-preview-modal dialog[open]');
          if (!dialog) return false;
          const badges = Array.from(dialog.querySelectorAll('.dc-ws-edit-op-badge'));
          if (badges.length < 3) return false;
          const footerBtns = Array.from(dialog.querySelectorAll('.dc-ws-edit-footer button'));
          const cancelBtn = footerBtns.find((b) => (b.textContent || '').trim() === 'Cancel');
          const applyBtn = footerBtns.find((b) => (b.textContent || '').includes('Apply'));
          return {
            title: (dialog.querySelector('#dc-ws-edit-title')?.textContent || '').trim(),
            badgeKinds: badges.map((b) => b.getAttribute('data-kind') || ''),
            badgeTexts: badges.map((b) => (b.textContent || '').trim()),
            hasWarningBanner: !!dialog.querySelector('.dc-ws-edit-alert-warn'),
            cancelHasAutofocus: cancelBtn ? cancelBtn.hasAttribute('autofocus') : false,
            applyIsDanger: applyBtn ? applyBtn.classList.contains('dc-ws-edit-btn-danger') : false,
            modifiedFileCount: dialog.querySelectorAll('.dc-ws-edit-file-card').length,
          };
        `,
        {},
        20_000,
        200,
      );

      expect(modalState).toBeTruthy();
      if (!modalState) throw new Error('modalState unexpectedly false');
      expect(modalState.title).toContain('Modal Resource Ops Refactor');
      expect(modalState.badgeKinds).toEqual(['createFile', 'renameFile', 'deleteFile']);
      expect(modalState.badgeTexts).toEqual(['Create', 'Rename', 'Delete']);
      expect(modalState.hasWarningBanner).toBe(false);
      expect(modalState.cancelHasAutofocus).toBe(true);
      expect(modalState.applyIsDanger).toBe(true);
      expect(modalState.modifiedFileCount).toBe(2);

      // Verify disk is STILL untouched BEFORE the user clicks Apply!
      expect(fs.existsSync(createdPath)).toBe(false);
      expect(fs.existsSync(renameOldPath)).toBe(true);
      expect(fs.existsSync(renameNewPath)).toBe(false);
      expect(fs.existsSync(deletePath)).toBe(true);

      // Click the real "Apply Changes" button inside `<dc-workspace-edit-preview-modal>`!
      await app.evalAsync(
        `
          const dialog = document.querySelector('dc-workspace-edit-preview-modal dialog[open]');
          if (!dialog) throw new Error('preview dialog not open');
          const applyBtn = Array.from(dialog.querySelectorAll('.dc-ws-edit-footer button'))
            .find((b) => (b.textContent || '').includes('Apply'));
          if (!applyBtn) throw new Error('Apply Changes button not found');
          applyBtn.click();
        `,
      );

      // Wait for `<dialog>` to close after real Rust `lsp_respond_apply_edit` succeeds
      await app.waitFor(
        `return !document.querySelector('dc-workspace-edit-preview-modal dialog[open]');`,
        {},
        15_000,
        150,
      );

      // Verify all 5 ordered operations on REAL disk + `{ applied: true }` reply received by server!
      expect(fs.existsSync(createdPath)).toBe(true);
      expect(fixture.readFile('src/generated-modal.ts')).toBe(
        "export const createdByModal = '🚀';\n",
      );
      expect(fs.existsSync(renameOldPath)).toBe(false);
      expect(fs.existsSync(renameNewPath)).toBe(true);
      expect(fixture.readFile('src/renamed-by-modal.ts')).toBe('const 🚀 = renamedAfterMove();\n');
      expect(fs.existsSync(deletePath)).toBe(false);

      const deadlineReply = Date.now() + 5_000;
      while (Date.now() < deadlineReply && !fs.existsSync(replyMarkerPath)) {
        await new Promise((r) => setTimeout(r, 100));
      }
      expect(fs.existsSync(replyMarkerPath)).toBe(true);
      const replyJson = JSON.parse(fs.readFileSync(replyMarkerPath, 'utf8')) as {
        applied: boolean;
      };
      expect(replyJson.applied).toBe(true);
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });
});
