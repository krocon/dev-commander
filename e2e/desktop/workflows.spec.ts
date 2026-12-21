import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import http from 'node:http';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import type {
  LaunchConfiguration,
  ZeroConfigLaunchRequest,
} from '../../packages/tauri-adapters/src/generated/ipc-types';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { REPO_ROOT, TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

function isExecutableHealthy(command: string): boolean {
  try {
    if (process.platform === 'win32' && /\.(cmd|bat)$/i.test(command)) {
      // npm installs language servers as .cmd shims on Windows, and Node refuses to spawn those
      // without a shell (EINVAL). Without this the LSP workflow test skipped itself there.
      execFileSync('cmd.exe', ['/d', '/s', '/c', `""${command}" --version"`], {
        stdio: 'ignore',
        timeout: 8_000,
        windowsVerbatimArguments: true,
      });
    } else {
      execFileSync(command, ['--version'], { stdio: 'ignore', timeout: 4_000 });
    }
    return true;
  } catch {
    return false;
  }
}

/**
 * Real Tauri Desktop E2E Suite (Prompt 010)
 *
 * Runs all 9 mandatory workflows against the REAL compiled Tauri 2 desktop binary
 * (`dev-commander-ide`) backed by real Rust crates, real filesystem I/O, real Git,
 * real PTY shell, real Vitest, real LSP server (when installed), and a local loopback
 * Fake-LLM HTTP server. Zero browser fakes!
 */
test.describe('Real Desktop E2E Workflows (Prompt 010)', () => {
  test('1. Ordner oeffnen, Datei editieren, speichern, Inhalt auf Platte pruefen', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-wf1-');
    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // Verify real Tauri desktop runtime (not browser fake)
      const appInfo = await app.evalAsync<{ name: string; tauriVersion: string; os: string }>(
        `return await window.__TAURI_INTERNALS__.invoke('get_app_info');`,
      );
      expect(appInfo.name).toBe('Dev Commander');
      expect(appInfo.tauriVersion).toBeTruthy();

      // Expand `src` directory in Project Explorer and click `math.ts`
      await app.waitFor(
        `
          const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
          const srcRow = rows.find((el) => (el.querySelector('.dc-tree-name')?.textContent || el.textContent || '').trim() === 'src');
          if (!srcRow) return false;
          if (
            srcRow.getAttribute('aria-expanded') !== 'true' &&
            !document.querySelector('dc-project-explorer')?.textContent?.includes('math.ts')
          ) {
            srcRow.click();
          }
          return (document.querySelector('dc-project-explorer')?.textContent || '').includes('math.ts');
        `,
        {},
        15_000,
      );

      await app.evalAsync(
        `
          const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
          const mathRow = rows.find((el) => (el.textContent || '').includes('math.ts'));
          if (!mathRow) throw new Error('math.ts row not found in project explorer');
          mathRow.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
          mathRow.click();
        `,
      );

      // Wait for real Super-Editor buffer to load `src/math.ts` from Rust Rope
      await app.waitFor(
        `
          const editorText = document.querySelector('dc-super-editor')?.textContent || '';
          return editorText.includes('DC_FIXTURE_UNIQUE_MARKER');
        `,
        {},
        15_000,
      );

      // Focus real editor textarea, insert text via real DOM InputEvent, and save via Cmd/Ctrl+S
      await app.evalAsync(
        `
          const ta = document.querySelector('dc-super-editor textarea.se-ime-capture');
          if (!ta) throw new Error('Super-Editor textarea.se-ime-capture not found');
          ta.focus();
          ta.value = '// E2E_DISK_VERIFY_OK\\n';
          ta.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: '// E2E_DISK_VERIFY_OK\\n' }));
        `,
      );

      // Wait until Rust Rope buffer reflects the edit (dirty state)
      await app.waitFor(
        `
          const buffers = await window.__TAURI_INTERNALS__.invoke('editor_list_buffers');
          const mathBuf = buffers.find((b) => (b.path || '').endsWith('math.ts'));
          if (!mathBuf) return false;
          const text = await window.__TAURI_INTERNALS__.invoke('editor_get_text', { bufferId: mathBuf.id });
          return text.includes('E2E_DISK_VERIFY_OK');
        `,
        {},
        10_000,
      );

      // Save via real keyboard shortcut (Meta+S on macOS, Ctrl+S on Linux/Windows)
      await app.evalAsync(
        `
          const isMac = navigator.platform.toLowerCase().includes('mac');
          window.dispatchEvent(new KeyboardEvent('keydown', {
            key: 's',
            code: 'KeyS',
            metaKey: isMac,
            ctrlKey: !isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
      );

      // Wait for buffer to become clean (saved to disk by Rust editor_save_file)
      await app.waitFor(
        `
          const buffers = await window.__TAURI_INTERNALS__.invoke('editor_list_buffers');
          const mathBuf = buffers.find((b) => (b.path || '').endsWith('math.ts'));
          return !!mathBuf && mathBuf.dirty === false;
        `,
        {},
        10_000,
      );

      // Verify directly on disk in Node
      const onDisk = fixture.readFile('src/math.ts');
      expect(onDisk).toContain('E2E_DISK_VERIFY_OK');
      expect(onDisk).toContain('export function add');
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });

  test('2. Tippen mit Sonderzeichen/Emoji, Undo/Redo, Multi-Cursor', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-wf2-');
    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // Expand `src` in Project Explorer and open `app.ts` in `<dc-super-editor>` via real UI
      await app.waitFor(
        `
          const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
          const srcRow = rows.find((el) => (el.querySelector('.dc-tree-name')?.textContent || el.textContent || '').trim() === 'src');
          if (!srcRow) return false;
          if (
            srcRow.getAttribute('aria-expanded') !== 'true' &&
            !document.querySelector('dc-project-explorer')?.textContent?.includes('app.ts')
          ) {
            srcRow.click();
          }
          return (document.querySelector('dc-project-explorer')?.textContent || '').includes('app.ts');
        `,
        {},
        15_000,
      );

      await app.evalAsync(
        `
          const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
          const appRow = rows.find((el) => (el.textContent || '').includes('app.ts'));
          if (!appRow) throw new Error('app.ts row not found in project explorer');
          appRow.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
          appRow.click();
        `,
      );

      await app.waitFor(
        `
          const txt = document.querySelector('dc-super-editor')?.textContent || '';
          return txt.includes('runFixtureApp') && !!document.querySelector('dc-super-editor textarea.se-ime-capture');
        `,
        {},
        15_000,
      );

      // 1. Type UTF-8 special characters & emoji through real `<dc-super-editor>` IME textarea
      await app.evalAsync(
        `
          const ta = document.querySelector('dc-super-editor textarea.se-ime-capture');
          if (!ta) throw new Error('Super-Editor textarea.se-ime-capture not found');
          ta.focus();
          const special = '// äöüß 🚀 café — Ω\\n';
          ta.value = special;
          ta.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: special }));
        `,
      );

      // Verify rendered DOM line 1 contains the special characters & emoji
      await app.waitFor(
        `
          const line1 = document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '';
          return line1.includes('// äöüß 🚀 café — Ω');
        `,
        {},
        10_000,
      );

      // 2. Move caret to line 1 col 1 via ArrowUp, then add a 2nd cursor on line 2 via Cmd/Ctrl+Alt+ArrowDown
      await app.evalAsync(
        `
          const ta = document.querySelector('dc-super-editor textarea.se-ime-capture');
          const isMac = navigator.platform.toLowerCase().includes('mac');
          ta.focus();
          ta.dispatchEvent(new KeyboardEvent('keydown', {
            key: 'ArrowUp',
            code: 'ArrowUp',
            bubbles: true,
            cancelable: true,
          }));
          ta.dispatchEvent(new KeyboardEvent('keydown', {
            key: 'ArrowDown',
            code: 'ArrowDown',
            altKey: true,
            metaKey: isMac,
            ctrlKey: !isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
      );

      await app.waitFor(
        `return document.querySelectorAll('dc-super-editor .se-caret').length >= 2;`,
        {},
        10_000,
      );

      // Type `/*MC*/` with both cursors active through `textarea.se-ime-capture`
      await app.evalAsync(
        `
          const ta = document.querySelector('dc-super-editor textarea.se-ime-capture');
          ta.focus();
          ta.value = '/*MC*/';
          ta.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: '/*MC*/' }));
        `,
      );

      // Verify BOTH rendered DOM lines have `/*MC*/` inserted
      const domAfterMulti = await app.waitFor<{ line1: string; line2: string } | false>(
        `
          const line1 = (document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '').trim();
          const line2 = (document.querySelector('dc-super-editor .se-row[data-line="2"] .se-code-line')?.textContent || '').trim();
          if (line1.startsWith('/*MC*/// äöüß 🚀 café — Ω') && line2.startsWith('/*MC*/import ')) {
            return { line1, line2 };
          }
          return false;
        `,
        {},
        10_000,
      );
      expect(domAfterMulti).toBeTruthy();

      // 3. Undo via real Cmd/Ctrl+Z keydown on `<dc-super-editor>`
      await app.evalAsync(
        `
          const ta = document.querySelector('dc-super-editor textarea.se-ime-capture');
          const isMac = navigator.platform.toLowerCase().includes('mac');
          ta.focus();
          ta.dispatchEvent(new KeyboardEvent('keydown', {
            key: 'z',
            code: 'KeyZ',
            metaKey: isMac,
            ctrlKey: !isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
      );

      const domAfterUndo = await app.waitFor<{ line1: string; line2: string } | false>(
        `
          const line1 = (document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '').trim();
          const line2 = (document.querySelector('dc-super-editor .se-row[data-line="2"] .se-code-line')?.textContent || '').trim();
          if (line1.startsWith('// äöüß 🚀 café — Ω') && !line1.includes('/*MC*/') && line2.startsWith('import ')) {
            return { line1, line2 };
          }
          return false;
        `,
        {},
        10_000,
      );
      expect(domAfterUndo).toBeTruthy();

      // 4. Redo via real Cmd/Ctrl+Shift+Z keydown on `<dc-super-editor>`
      await app.evalAsync(
        `
          const ta = document.querySelector('dc-super-editor textarea.se-ime-capture');
          const isMac = navigator.platform.toLowerCase().includes('mac');
          ta.focus();
          ta.dispatchEvent(new KeyboardEvent('keydown', {
            key: 'z',
            code: 'KeyZ',
            shiftKey: true,
            metaKey: isMac,
            ctrlKey: !isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
      );

      const domAfterRedo = await app.waitFor<{ line1: string; line2: string } | false>(
        `
          const line1 = (document.querySelector('dc-super-editor .se-row[data-line="1"] .se-code-line')?.textContent || '').trim();
          const line2 = (document.querySelector('dc-super-editor .se-row[data-line="2"] .se-code-line')?.textContent || '').trim();
          if (line1.startsWith('/*MC*/// äöüß 🚀 café — Ω') && line2.startsWith('/*MC*/import ')) {
            return { line1, line2 };
          }
          return false;
        `,
        {},
        10_000,
      );
      expect(domAfterRedo).toBeTruthy();

      // 5. Save via Cmd/Ctrl+S and verify Rust Rope buffer AND disk content match
      await app.evalAsync(
        `
          const isMac = navigator.platform.toLowerCase().includes('mac');
          window.dispatchEvent(new KeyboardEvent('keydown', {
            key: 's',
            code: 'KeyS',
            metaKey: isMac,
            ctrlKey: !isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
      );

      await app.waitFor(
        `
          const buffers = await window.__TAURI_INTERNALS__.invoke('editor_list_buffers');
          const appBuf = buffers.find((b) => (b.path || '').endsWith('app.ts'));
          return !!appBuf && appBuf.dirty === false;
        `,
        {},
        10_000,
      );

      const diskLines = fixture.readFile('src/app.ts').split('\n');
      expect(diskLines[0]).toBe('/*MC*/// äöüß 🚀 café — Ω');
      expect(diskLines[1]?.startsWith('/*MC*/import ')).toBe(true);
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });

  test('3. LSP: Diagnose erscheint, Go to Definition springt, Rename ueber zwei Dateien', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-wf3-');
    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // Detect real installed language servers via Rust `dc-lsp`
      const detected = await app.evalAsync<
        { kind: string; name: string; command: string; source: string }[]
      >(
        `return await window.__TAURI_INTERNALS__.invoke('lsp_detect_servers', { workspaceRoot: args.workspaceRoot });`,
        { workspaceRoot: fixture.rootDir },
      );

      const tsServer = detected.find((s) => s.kind === 'typeScript');
      const rustServer = detected.find((s) => s.kind === 'rustAnalyzer');
      const hasTs = !!tsServer && isExecutableHealthy(tsServer.command);
      const hasRust = !!rustServer && isExecutableHealthy(rustServer.command);

      if (!hasTs && !hasRust) {
        const detail =
          detected.length > 0
            ? `gefunden aber nicht ausfuehrbar (z. B. fehlende rustup-Komponente): ${detected.map((s) => `${s.name} (${s.command})`).join(', ')}`
            : 'keine Server-Binaries (vtsls/typescript-language-server/rust-analyzer) im PATH';
        test.skip(true, `LSP nicht ausgefuehrt: ${detail}`);
        return;
      }

      if (hasTs) {
        // Real TypeScript Language Server roundtrip across src/app.ts & src/math.ts
        // using Rust-internal incremental Rope sync (zero lsp_did_* IPC!).
        const appPath = path.join(fixture.rootDir, 'src/app.ts');
        const mathPath = path.join(fixture.rootDir, 'src/math.ts');
        const appUri = pathToFileURL(appPath).href;

        const lspOut = await app.evalAsync<{
          diagCount: number;
          problemsUiMounted: boolean;
          defUri: string;
          defLine: number;
          defColumn: number;
          appliedFiles: string[];
        }>(
          `
            await window.__TAURI_INTERNALS__.invoke('lsp_start_server', {
              workspaceRoot: args.workspaceRoot,
              kind: 'typeScript',
            });
            await window.__TAURI_INTERNALS__.invoke('editor_open_file', { path: args.mathPath });
            const appBuf = await window.__TAURI_INTERNALS__.invoke('editor_open_file', {
              path: args.appPath,
            });

            // 1. Trigger a real type diagnostic via Rust editor_apply_edit (line 4: add(20, 22) -> add("bad", 22))
            await window.__TAURI_INTERNALS__.invoke('editor_apply_edit', {
              bufferId: appBuf.id,
              edit: {
                kind: 'replaceRange',
                start: { line: 4, column: 19 },
                end: { line: 4, column: 21 },
                text: '"bad"',
              },
            });
            let diags = [];
            const diagDeadline = Date.now() + 20_000;
            while (Date.now() < diagDeadline) {
              diags = await window.__TAURI_INTERNALS__.invoke('lsp_get_diagnostics', { uri: args.appUri });
              if (diags.length > 0) break;
              await new Promise((r) => setTimeout(r, 300));
            }
            // Open Problems panel UI while diagnostic is active to verify UI surfaces diagnostics
            const probBtn = document.querySelector('nav[aria-label="Left Tool Windows"] button[aria-label="Problems"]');
            if (probBtn && !document.querySelector('dc-problems-panel')) probBtn.click();
            await new Promise((r) => setTimeout(r, 400));
            const problemsUiMounted = !!document.querySelector('dc-problems-panel');

            // Restore valid file via Rust editor_undo (syncs incrementally to LSP)
            await window.__TAURI_INTERNALS__.invoke('editor_undo', { bufferId: appBuf.id });
            await new Promise((r) => setTimeout(r, 300));

            // 2. Go to Definition on \`add\` call (1-based line 4, col 16)
            const defs = await window.__TAURI_INTERNALS__.invoke('lsp_definition', {
              uri: args.appUri,
              position: { line: 4, column: 16 },
            });
            const def = defs[0] || { uri: '', range: { start: { line: 0, column: 0 } } };

            // 3. Cross-file rename \`add\` -> \`sumNumbers\` (1-based line 4, col 16)
            const wsEdit = await window.__TAURI_INTERNALS__.invoke('lsp_rename', {
              uri: args.appUri,
              position: { line: 4, column: 16 },
              newName: 'sumNumbers',
            });
            if (!wsEdit) throw new Error('TS LSP rename returned null');
            const appliedFiles = await window.__TAURI_INTERNALS__.invoke('lsp_apply_workspace_edit', {
              workspaceRoot: args.workspaceRoot,
              edit: wsEdit,
            });
            return {
              diagCount: diags.length,
              problemsUiMounted,
              defUri: def.uri,
              defLine: def.range.start.line,
              defColumn: def.range.start.column,
              appliedFiles,
            };
          `,
          { workspaceRoot: fixture.rootDir, appPath, mathPath, appUri },
          60_000,
        );

        expect(lspOut.diagCount).toBeGreaterThan(0);
        expect(lspOut.problemsUiMounted).toBe(true);
        expect(lspOut.defUri).toContain('math.ts');
        expect(lspOut.defLine).toBe(3);
        expect(lspOut.defColumn).toBe(17);
        expect(fixture.readFile('src/math.ts')).toContain('export function sumNumbers');
        expect(fixture.readFile('src/app.ts')).toContain('sumNumbers(20, 22)');

        // Verify UI opens definition target (`math.ts`) in `<dc-super-editor>` showing renamed symbol
        await app.waitFor(
          `
            const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
            const srcRow = rows.find((el) => (el.querySelector('.dc-tree-name')?.textContent || el.textContent || '').trim() === 'src');
            if (
              srcRow &&
              srcRow.getAttribute('aria-expanded') !== 'true' &&
              !(document.querySelector('dc-project-explorer')?.textContent || '').includes('math.ts')
            ) {
              srcRow.click();
            }
            const mathRow = rows.find((el) => (el.textContent || '').includes('math.ts'));
            if (!mathRow) return false;
            mathRow.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
            mathRow.click();
            return (document.querySelector('dc-super-editor')?.textContent || '').includes('sumNumbers');
          `,
          {},
          15_000,
        );
      } else {
        // Real rust-analyzer LSP roundtrip across src/lib.rs & src/util.rs
        // using Rust-internal Rope sync (zero lsp_did_* IPC).
        const libPath = path.join(fixture.rootDir, 'src/lib.rs');
        const utilPath = path.join(fixture.rootDir, 'src/util.rs');
        const libUri = pathToFileURL(libPath).href;

        const libBufId = await app.evalAsync<string>(
          `
            await window.__TAURI_INTERNALS__.invoke('lsp_start_server', {
              workspaceRoot: args.workspaceRoot,
              kind: 'rustAnalyzer',
            });
            await window.__TAURI_INTERNALS__.invoke('editor_open_file', { path: args.utilPath });
            const libBuf = await window.__TAURI_INTERNALS__.invoke('editor_open_file', { path: args.libPath });
            return libBuf.id;
          `,
          { workspaceRoot: fixture.rootDir, libPath, utilPath },
          30_000,
        );

        // Wait until rust-analyzer finishes initial indexing and resolves Go to Definition (1-based line 4, col 13)
        const defLoc = await app.waitFor<{ uri: string; line: number } | false>(
          `
            const defs = await window.__TAURI_INTERNALS__.invoke('lsp_definition', {
              uri: args.libUri,
              position: { line: 4, column: 13 },
            });
            if (!Array.isArray(defs) || defs.length === 0) return false;
            return { uri: defs[0].uri, line: defs[0].range.start.line };
          `,
          { libUri },
          45_000,
          500,
        );
        expect(defLoc).toBeTruthy();
        if (defLoc) {
          expect(defLoc.uri).toContain('util.rs');
          expect(defLoc.line).toBe(1);
        }

        // 1. Real diagnostic: introduce type error via Rust editor_apply_edit + editor_save_file
        await app.evalAsync(
          `
            await window.__TAURI_INTERNALS__.invoke('editor_apply_edit', {
              bufferId: args.libBufId,
              edit: {
                kind: 'replaceRange',
                start: { line: 4, column: 25 },
                end: { line: 4, column: 26 },
                text: '"oops"',
              },
            });
            await window.__TAURI_INTERNALS__.invoke('editor_save_file', { bufferId: args.libBufId });
          `,
          { libBufId },
        );

        const diags = await app.waitFor<{ message: string; severity: string }[] | false>(
          `
            const list = await window.__TAURI_INTERNALS__.invoke('lsp_get_diagnostics', { uri: args.libUri });
            return Array.isArray(list) && list.length > 0 ? list : false;
          `,
          { libUri },
          30_000,
          500,
        );
        expect(Array.isArray(diags) && diags.length > 0).toBe(true);

        // Restore valid src/lib.rs via editor_undo + editor_save_file
        await app.evalAsync(
          `
            await window.__TAURI_INTERNALS__.invoke('editor_undo', { bufferId: args.libBufId });
            await window.__TAURI_INTERNALS__.invoke('editor_save_file', { bufferId: args.libBufId });
          `,
          { libBufId },
        );

        // 3. Cross-file Rename `compute_total` -> `compute_sum` across src/lib.rs and src/util.rs
        const appliedFiles = await app.evalAsync<string[]>(
          `
            let wsEdit = null;
            const deadline = Date.now() + 20_000;
            while (Date.now() < deadline) {
              wsEdit = await window.__TAURI_INTERNALS__.invoke('lsp_rename', {
                uri: args.libUri,
                position: { line: 4, column: 13 },
                newName: 'compute_sum',
              });
              if (wsEdit && wsEdit.changes && Object.keys(wsEdit.changes).length >= 2) break;
              await new Promise((r) => setTimeout(r, 400));
            }
            if (!wsEdit) throw new Error('rust-analyzer rename returned null');
            return await window.__TAURI_INTERNALS__.invoke('lsp_apply_workspace_edit', {
              workspaceRoot: args.workspaceRoot,
              edit: wsEdit,
            });
          `,
          { workspaceRoot: fixture.rootDir, libUri },
          30_000,
        );

        expect(appliedFiles.length).toBeGreaterThanOrEqual(2);
        expect(fixture.readFile('src/util.rs')).toContain('pub fn compute_sum');
        expect(fixture.readFile('src/lib.rs')).toContain('util::compute_sum(2, 3)');

        // Verify Problems panel UI and opening the definition target (`util.rs`) in `<dc-super-editor>`
        await app.evalAsync(
          `
            const probBtn = document.querySelector('nav[aria-label="Left Tool Windows"] button[aria-label="Problems"]');
            if (probBtn && !document.querySelector('dc-problems-panel')) probBtn.click();
          `,
        );
        await app.waitFor(`return !!document.querySelector('dc-problems-panel');`, {}, 10_000);
        await app.waitFor(
          `
            const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
            const srcRow = rows.find((el) => (el.querySelector('.dc-tree-name')?.textContent || el.textContent || '').trim() === 'src');
            if (
              srcRow &&
              srcRow.getAttribute('aria-expanded') !== 'true' &&
              !(document.querySelector('dc-project-explorer')?.textContent || '').includes('util.rs')
            ) {
              srcRow.click();
            }
            const utilRow = rows.find((el) => (el.textContent || '').includes('util.rs'));
            if (!utilRow) return false;
            utilRow.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
            utilRow.click();
            return (document.querySelector('dc-super-editor')?.textContent || '').includes('compute_sum');
          `,
          {},
          15_000,
        );
      }
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });

  test('4. Terminal: Kommando ausfuehren, Ausgabe lesen', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-wf4-');
    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // Open real Terminal bottom panel via Left Stripe button (idempotent against async session restore
      // or already-open bottom dock) and wait for `<dc-shell-console>` to auto-spawn its real Rust PTY.
      await app.waitFor(
        `
          if (!document.querySelector('dc-shell-console')) {
            const btn = document.querySelector('button[aria-label="Terminal Console"]');
            if (btn && btn.getAttribute('aria-pressed') !== 'true') btn.click();
            return false;
          }
          const host = document.querySelector('dc-shell-console .tpv-xterm-host[data-session-id]');
          const sessionId = host?.getAttribute('data-session-id') || '';
          const ta = host?.querySelector('textarea.xterm-helper-textarea');
          const rows = host?.querySelector('.xterm-rows');
          return sessionId.length > 0 && !!ta && !!rows;
        `,
        {},
        20_000,
      );

      // Wait briefly for the real shell prompt to initialize, then type a command via xterm textarea UI.
      // Using `printf` with a format arg guarantees `DC_E2E_TERM_OK_42` ONLY appears in `.xterm-rows`
      // after the real OS shell executes the command (never from echoed input alone).
      await new Promise((resolve) => setTimeout(resolve, 600));
      await app.evalAsync(
        `
          const ta = document.querySelector('dc-shell-console textarea.xterm-helper-textarea');
          if (!ta) throw new Error('xterm-helper-textarea not found');
          ta.focus();
          const cmd = "printf 'DC_E2E_TERM_%s\\\\n' OK_42";
          ta.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: cmd }));
          ta.dispatchEvent(new KeyboardEvent('keydown', {
            key: 'Enter',
            code: 'Enter',
            keyCode: 13,
            which: 13,
            bubbles: true,
            cancelable: true,
          }));
        `,
      );

      // Read the real shell stdout directly from the rendered xterm UI DOM (`.xterm-rows`).
      // Note: On macOS with an occluded/screen-locked session, WKWebView sets
      // `document.visibilityState === 'hidden'` and throttles `requestAnimationFrame`,
      // which pauses xterm's async DOM paint even though the real PTY output is already buffered.
      // Re-focusing the xterm textarea when hidden forces xterm's synchronous render flush.
      const renderedOutput = await app.waitFor<string | false>(
        `
          if (document.visibilityState === 'hidden') {
            const ta = document.querySelector('dc-shell-console textarea.xterm-helper-textarea');
            if (ta) {
              ta.blur();
              ta.focus();
            }
          }
          const rows = document.querySelector('dc-shell-console .xterm-rows');
          const txt = rows?.textContent || '';
          return txt.includes('DC_E2E_TERM_OK_42') ? txt : false;
        `,
        {},
        15_000,
        200,
      );

      expect(renderedOutput).toBeTruthy();
      expect(renderedOutput).toContain('DC_E2E_TERM_OK_42');
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });

  test('5. Git: stage, commit, Log zeigt Commit, Diff oeffnet', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-wf5-');
    let app: DesktopAppSession | null = null;
    try {
      // Make a real working-tree edit on disk
      const original = fixture.readFile('src/math.ts');
      fixture.writeFile('src/math.ts', `${original}\n// git-e2e-change\n`);

      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // Ensure Git Browser panel is open (click Git stripe button only if not already open)
      await app.evalAsync(
        `
          if (!document.querySelector('dc-git-browser')) {
            const btn = document.querySelector('button[aria-label="Git"]');
            if (!btn) throw new Error('Git button not found');
            if (btn.getAttribute('aria-pressed') !== 'true') {
              btn.click();
            }
          }
        `,
      );
      await app.waitFor(`return !!document.querySelector('dc-git-browser');`, {}, 15_000);

      // 1. Switch to Changes tab in `<dc-git-browser>` UI and refresh to pick up modified `src/math.ts`
      await app.evalAsync(
        `
          const tabs = Array.from(document.querySelectorAll('dc-git-browser button[role="tab"]'));
          const changesTab = tabs.find((t) => (t.textContent || '').includes('Changes'));
          if (!changesTab) throw new Error('Git Browser Changes tab not found');
          changesTab.click();
          const refreshBtn = document.querySelector('dc-git-browser button[aria-label="Refresh Git repository"]');
          if (refreshBtn) refreshBtn.click();
        `,
      );

      // Wait for `src/math.ts` row in Changes tab
      await app.waitFor(
        `
          const rows = Array.from(document.querySelectorAll('dc-git-browser .dc-gb-stage-row'));
          return rows.some((r) => (r.textContent || '').includes('src/math.ts'));
        `,
        {},
        15_000,
      );

      // 2. Click `src/math.ts` in Changes tab and verify `<dc-file-compare>` opens with the real diff
      await app.evalAsync(
        `
          const btns = Array.from(document.querySelectorAll('dc-git-browser .dc-gb-stage-file-btn'));
          const mathBtn = btns.find((b) => (b.textContent || '').includes('src/math.ts'));
          if (!mathBtn) throw new Error('src/math.ts file button not found in Changes list');
          mathBtn.click();
        `,
      );

      await app.waitFor(
        `
          const cmp = document.querySelector('dc-git-browser dc-file-compare');
          return !!cmp && (cmp.textContent || '').includes('// git-e2e-change');
        `,
        {},
        15_000,
      );

      // 3. Stage `src/math.ts` through the real `<dc-git-browser>` UI Stage button
      await app.evalAsync(
        `
          const stageBtn = document.querySelector('dc-git-browser button[aria-label="Stage src/math.ts"]');
          if (!stageBtn) throw new Error('Stage src/math.ts button not found');
          stageBtn.click();
        `,
      );

      await app.waitFor(
        `
          const txt = document.querySelector('dc-git-browser')?.textContent || '';
          return txt.includes('1 staged');
        `,
        {},
        15_000,
      );

      // 4. Enter commit message in `<textarea aria-label="Commit message">` and click real `Commit` button
      await app.evalAsync(
        `
          const ta = document.querySelector('dc-git-browser textarea[aria-label="Commit message"]');
          if (!ta) throw new Error('Commit message textarea not found');
          ta.value = 'e2e: verify real git commit';
          ta.dispatchEvent(new Event('input', { bubbles: true }));
        `,
      );

      await app.waitFor(
        `
          const btns = Array.from(document.querySelectorAll('dc-git-browser button.dc-gb-btn.primary'));
          const commitBtn = btns.find((b) => (b.textContent || '').trim() === 'Commit');
          if (!commitBtn || commitBtn.disabled) return false;
          commitBtn.click();
          return true;
        `,
        {},
        10_000,
        100,
      );

      // Wait for real Git commit to complete (working tree clean)
      await app.waitFor(
        `return (document.querySelector('dc-git-browser')?.textContent || '').includes('Working tree is clean.');`,
        {},
        15_000,
      );

      // 5. Switch to Log tab, verify new commit appears in Log DOM, and open commit file diff in `<dc-file-compare>`
      await app.evalAsync(
        `
          const tabs = Array.from(document.querySelectorAll('dc-git-browser button[role="tab"]'));
          const logTab = tabs.find((t) => (t.textContent || '').trim() === 'Log');
          if (!logTab) throw new Error('Git Browser Log tab not found');
          logTab.click();
        `,
      );

      await app.waitFor(
        `return (document.querySelector('dc-git-browser')?.textContent || '').includes('e2e: verify real git commit');`,
        {},
        15_000,
      );

      // Select the newly created commit row in the GuiExpert Git Log table ONCE (avoiding duplicate selectCommit calls)
      await app.waitFor(
        `
          const grid = document.querySelector('dc-git-browser dc-data-grid');
          if (!grid) return false;
          const cell = Array.from(grid.querySelectorAll('*')).find(
            (el) => (el.textContent || '').includes('e2e: verify real git commit') && el.children.length === 0,
          );
          if (!cell) return false;
          const rect = cell.getBoundingClientRect();
          const cx = rect.left + rect.width / 2;
          const cy = rect.top + rect.height / 2;
          cell.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true, clientX: cx, clientY: cy }));
          cell.dispatchEvent(new MouseEvent('mouseup', { bubbles: true, cancelable: true, clientX: cx, clientY: cy }));
          cell.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, clientX: cx, clientY: cy }));
          return true;
        `,
        {},
        15_000,
        150,
      );

      await app.waitFor(
        `
          const fileBtn = Array.from(document.querySelectorAll('dc-git-browser .dc-gb-file-row'))
            .find((b) => (b.textContent || '').includes('src/math.ts'));
          if (!fileBtn) return false;
          fileBtn.click();
          return true;
        `,
        {},
        15_000,
        150,
      );

      await app.waitFor(
        `
          const cmp = document.querySelector('dc-git-browser .dc-gb-inline-diff dc-file-compare');
          return !!cmp && (cmp.textContent || '').includes('// git-e2e-change');
        `,
        {},
        15_000,
      );

      // 6. Independently verify real Git HEAD on disk via Node `git log`
      expect(fixture.git(['log', '-1', '--pretty=%s'])).toBe('e2e: verify real git commit');
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });

  test('6. Find in Files und Search Everywhere', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-wf6-');
    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // 1. Find in Files via real Bottom Dock tab + real `<dc-find-in-files>` UI -> Rust `workspace_search`
      await app.evalAsync(
        `
          if (!document.querySelector('dc-workbench-bottom-dock')) {
            const bottomToggle = document.querySelector('button[aria-label="Collapse or expand bottom panel"]');
            if (bottomToggle && bottomToggle.getAttribute('aria-expanded') === 'false') {
              bottomToggle.click();
            }
          }
        `,
      );
      await app.waitFor(`return !!document.querySelector('dc-workbench-bottom-dock');`, {}, 10_000);

      await app.evalAsync(
        `
          const tabs = Array.from(document.querySelectorAll('dc-workbench-bottom-dock button[role="tab"]'));
          const findTab = tabs.find((b) => (b.textContent || '').includes('Find'));
          if (!findTab) throw new Error('Find bottom tab not found');
          findTab.click();
        `,
      );

      await app.waitFor(
        `return !!document.querySelector('dc-find-in-files input[aria-label="Search query"]');`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          const input = document.querySelector('dc-find-in-files input[aria-label="Search query"]');
          input.value = 'DC_FIXTURE_UNIQUE_MARKER';
          input.dispatchEvent(new Event('input', { bubbles: true }));
        `,
      );

      // Wait for zoneless Angular change detection to enable the submit button, then submit
      await app.waitFor(
        `
          const submitBtn = document.querySelector('dc-find-in-files button[type="submit"]');
          if (!submitBtn || submitBtn.disabled) return false;
          submitBtn.click();
          return true;
        `,
        {},
        10_000,
        100,
      );

      await app.waitFor(
        `
          const txt = document.querySelector('dc-find-in-files')?.textContent || '';
          return txt.includes('math.ts') && txt.includes('DC_FIXTURE_UNIQUE_MARKER');
        `,
        {},
        15_000,
      );

      // 2. Search Everywhere via real `list_workspace_files` + `<dc-quick-nav>` UI.
      //    `navigate.goToFile` is bound per default keymap profile (see action-catalog.service.ts):
      //    `webstorm-macos` -> Shift+Cmd+O, `webstorm-win-linux` -> Ctrl+Shift+N. Ctrl+Shift+O is
      //    unbound on Windows/Linux, so the chord has to follow the platform profile.
      await app.evalAsync(
        `
          const isMac = navigator.platform.toLowerCase().includes('mac');
          window.dispatchEvent(new KeyboardEvent('keydown', {
            key: isMac ? 'o' : 'n',
            code: isMac ? 'KeyO' : 'KeyN',
            shiftKey: true,
            metaKey: isMac,
            ctrlKey: !isMac,
            bubbles: true,
            cancelable: true,
          }));
        `,
      );

      await app.waitFor(`return !!document.querySelector('dc-quick-nav input');`, {}, 10_000);

      await app.evalAsync(
        `
          const qnInput = document.querySelector('dc-quick-nav input');
          qnInput.value = 'greeter.py';
          qnInput.dispatchEvent(new Event('input', { bubbles: true }));
        `,
      );

      await app.waitFor(
        `
          const item = Array.from(document.querySelectorAll('dc-quick-nav .dc-quick-nav-item'))
            .find((el) => (el.textContent || '').includes('greeter.py'));
          if (!item) return false;
          item.click();
          return true;
        `,
        {},
        10_000,
        100,
      );

      // Verify selecting `greeter.py` from Search Everywhere opens it in `<dc-super-editor>`
      await app.waitFor(
        `
          const editorText = document.querySelector('dc-super-editor')?.textContent || '';
          return editorText.includes('def greet(name: str)');
        `,
        {},
        15_000,
      );
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });

  test('7. Debug: Breakpoint in einer TypeScript-Datei mit Source Map wird getroffen', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-wf7-');
    let app: DesktopAppSession | null = null;
    try {
      // Create a real TypeScript file and compile it with Source Maps into dist/
      fixture.writeFile(
        'src/debug-ts-target.ts',
        [
          'export function calculateDoubleSum(a: number, b: number): number {',
          '  const sum = a + b;',
          '  const doubled = sum * 2;',
          '  return doubled;',
          '}',
          '',
          'const total = calculateDoubleSum(19, 23);',
          'console.log(`DC_DEBUG_TS_TOTAL=${total}`);',
          '',
        ].join('\n'),
      );
      const tsSourcePath = path.join(fixture.rootDir, 'src/debug-ts-target.ts');
      const distDir = path.join(fixture.rootDir, 'dist');
      // Run the compiler's JS entry with the current Node binary: Node refuses to spawn `.cmd`
      // shims without a shell (`spawnSync tsc.cmd EINVAL` on Windows).
      const tscEntry = path.join(REPO_ROOT, 'node_modules', 'typescript', 'bin', 'tsc');
      execFileSync(
        process.execPath,
        [
          tscEntry,
          '--ignoreConfig',
          tsSourcePath,
          '--outDir',
          distDir,
          '--sourceMap',
          '--target',
          'ES2022',
          '--module',
          'ES2022',
          '--skipLibCheck',
        ],
        { cwd: fixture.rootDir, stdio: 'pipe', timeout: 15_000 },
      );

      // Write a real `.vscode/launch.json` with top-level flattened `outFiles` & `skipFiles`
      // so Workflow 7 proves the full `.vscode/launch.json` -> `TauriDebugBackend.startSession`
      // -> `vscode-js-debug` -> TS Source Map UI path end-to-end.
      fixture.writeFile(
        '.vscode/launch.json',
        JSON.stringify(
          {
            version: '0.2.0',
            configurations: [
              {
                name: 'VSCode TS SourceMap Launch',
                type: 'node',
                request: 'launch',
                program: '${workspaceFolder}/dist/debug-ts-target.js',
                cwd: '${workspaceFolder}',
                sourceMaps: true,
                console: 'internalConsole',
                outFiles: ['${workspaceFolder}/dist/**/*.js'],
                skipFiles: ['<node_internals>/**'],
              },
            ],
          },
          null,
          2,
        ),
      );

      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // 1. Verify data-driven Adapter Registry lists pinned adapters, enforces confirmation,
      //    and verifies Rust Zero-Config builder as Single Source of Truth.
      const zeroConfigReq: ZeroConfigLaunchRequest = {
        kind: 'file',
        workspaceRoot: fixture.rootDir,
        filePath: tsSourcePath,
      };
      const registryResult = await app.evalAsync<{
        adapterIds: string[];
        unconfirmedRejected: boolean;
        installedVersion: string;
        installedPath: string;
        progressEvents: number;
        zeroConfigType: string;
      }>(
        `
          const registry = await window.__TAURI_INTERNALS__.invoke('debug_list_adapter_registry', {
            workspaceRoot: args.workspaceRoot,
          });
          const adapterIds = registry.map((entry) => entry.id);

          let unconfirmedRejected = false;
          const dummyCb = window.__TAURI_INTERNALS__.transformCallback(() => {});
          try {
            await window.__TAURI_INTERNALS__.invoke('debug_install_adapter', {
              adapterId: 'vscode-js-debug',
              confirmed: false,
              workspaceRoot: args.workspaceRoot,
              onProgress: '__CHANNEL__:' + dummyCb,
            });
          } catch (_err) {
            unconfirmedRejected = true;
          }

          // Install pinned vscode-js-debug with SHA-256 verification into isolated E2E config dir
          let progressEvents = 0;
          const progressCb = window.__TAURI_INTERNALS__.transformCallback(() => {
            progressEvents += 1;
          });
          const installed = await window.__TAURI_INTERNALS__.invoke('debug_install_adapter', {
            adapterId: 'vscode-js-debug',
            confirmed: true,
            workspaceRoot: args.workspaceRoot,
            onProgress: '__CHANNEL__:' + progressCb,
          });
          const zeroCfg = await window.__TAURI_INTERNALS__.invoke('debug_build_zero_config_launch', {
            request: args.zeroConfigReq,
          });
          return {
            adapterIds,
            unconfirmedRejected,
            installedVersion: installed.version,
            installedPath: installed.installDir,
            progressEvents,
            zeroConfigType: zeroCfg.type,
          };
        `,
        { workspaceRoot: fixture.rootDir, zeroConfigReq },
        45_000,
      );

      expect(registryResult.adapterIds).toEqual(
        expect.arrayContaining([
          'vscode-js-debug',
          'debugpy',
          'codelldb',
          'lldb-dap',
          'delve',
          'java-debug',
        ]),
      );
      expect(registryResult.unconfirmedRejected).toBe(true);
      expect(registryResult.installedVersion).toBeTruthy();
      expect(registryResult.installedPath).toContain('vscode-js-debug');
      expect(registryResult.progressEvents).toBeGreaterThan(0);
      expect(registryResult.zeroConfigType).toBe('pwa-node');

      // Also verify `debug_load_launch_configs` returns the `.vscode/launch.json` entry with
      // flattened top-level `outFiles` and `skipFiles`.
      const loadedConfigs = await app.evalAsync<{
        entries: Array<{ config: LaunchConfiguration & Record<string, unknown>; source: string }>;
      }>(
        `return await window.__TAURI_INTERNALS__.invoke('debug_load_launch_configs', { workspaceRoot: args.workspaceRoot });`,
        { workspaceRoot: fixture.rootDir },
      );
      const vsCodeEntry = loadedConfigs.entries.find(
        (e) => e.config.name === 'VSCode TS SourceMap Launch',
      );
      expect(vsCodeEntry?.source).toBe('vsCode');
      expect(vsCodeEntry?.config['outFiles']).toEqual(['${workspaceFolder}/dist/**/*.js']);
      expect(vsCodeEntry?.config['skipFiles']).toEqual(['<node_internals>/**']);

      // 2. Open the real `<dc-debug-panel>` UI, add breakpoint at `src/debug-ts-target.ts:3`,
      //    select the `.vscode/launch.json` config, and press Start Debugging so the session
      //    launches through the real `DebugService -> TauriDebugBackend.startSession` pipeline!
      await app.waitFor(`return !!document.querySelector('dc-workbench-bottom-dock');`, {}, 10_000);
      await app.evalAsync(
        `
          const tabs = Array.from(document.querySelectorAll('dc-workbench-bottom-dock button[role="tab"]'));
          const debugTab = tabs.find((b) => (b.textContent || '').includes('Debug'));
          if (!debugTab) throw new Error('Debug bottom tab not found');
          debugTab.click();
        `,
      );
      await app.waitFor(`return !!document.querySelector('dc-debug-panel');`, {}, 10_000);

      // Wait for `.vscode/launch.json` entry to appear in `#dc-debug-launch-select` and select it
      await app.waitFor(
        `
          const sel = document.querySelector('#dc-debug-launch-select');
          if (!sel) return false;
          const opt = Array.from(sel.options).find((o) => o.value === 'VSCode TS SourceMap Launch');
          if (!opt) return false;
          sel.value = 'VSCode TS SourceMap Launch';
          sel.dispatchEvent(new Event('change', { bubbles: true }));
          return true;
        `,
        {},
        10_000,
        150,
      );

      // Switch to Breakpoints tab in `<dc-debug-panel>` and add a breakpoint on TS line 3
      await app.evalAsync(
        `
          const bpTab = Array.from(document.querySelectorAll('dc-debug-panel [role="tab"]'))
            .find((el) => (el.textContent || '').includes('Breakpoints'));
          if (!bpTab) throw new Error('Breakpoints tab not found');
          bpTab.click();
        `,
      );
      await app.waitFor(
        `
          if (document.querySelector('dc-debug-panel input[aria-label="Breakpoint file path"]')) {
            return true;
          }
          const addBtn = Array.from(document.querySelectorAll('dc-debug-panel button'))
            .find((el) => (el.textContent || '').trim() === 'Breakpoint');
          if (addBtn && addBtn.getAttribute('aria-pressed') !== 'true') {
            addBtn.click();
          }
          return false;
        `,
        {},
        10_000,
        100,
      );
      await app.evalAsync(
        `
          const fileInput = document.querySelector('dc-debug-panel input[aria-label="Breakpoint file path"]');
          const lineInput = document.querySelector('dc-debug-panel input[aria-label="Breakpoint line number"]');
          if (!fileInput || !lineInput) throw new Error('Breakpoint inputs not found');
          fileInput.value = args.tsSourcePath;
          fileInput.dispatchEvent(new Event('input', { bubbles: true }));
          lineInput.value = '3';
          lineInput.dispatchEvent(new Event('input', { bubbles: true }));
          const submitBtn = Array.from(document.querySelectorAll('dc-debug-panel button[type="submit"]'))
            .find((el) => (el.textContent || '').includes('Add Breakpoint'));
          if (!submitBtn) throw new Error('Add Breakpoint submit button not found');
          submitBtn.click();
        `,
        { tsSourcePath },
      );

      // Click the real Start Debugging button in `<dc-debug-panel>` (drives `TauriDebugBackend.startSession`)
      await app.evalAsync(
        `
          const startBtn = document.querySelector('dc-debug-panel button[aria-label="Start debugging"]');
          if (!startBtn || startBtn.disabled) throw new Error('Start debugging button not ready');
          startBtn.click();
        `,
      );

      // Wait until the real child session hits `src/debug-ts-target.ts:3` and UI enters Paused with >= 2 sessions
      await app.waitFor(
        `
          const statePill = document.querySelector('dc-debug-panel header .dc-state-pill');
          const treeItems = document.querySelectorAll('dc-debug-panel .dc-session-tree [role="treeitem"]');
          const banner = document.querySelector('dc-debug-panel .dc-exec-banner')?.textContent || '';
          return statePill?.getAttribute('data-state') === 'paused'
            && treeItems.length >= 2
            && banner.includes('debug-ts-target.ts:3');
        `,
        {},
        20_000,
        150,
      );

      // 3. Verify backend session tree, source-mapped frame, variables, evaluate, and inline values
      const pausedDetails = await app.evalAsync<{
        rootSessionId: string;
        childSessionId: string;
        childParentId: string | null;
        sessionCountWhilePaused: number;
        state: string;
        activeFile: string | null;
        activeLine: number | null;
        stackFrameCount: number;
        supportsDisassemble: boolean;
        sumVariableValue: string | null;
        evalResult: string;
        inlineHasSum: boolean;
      }>(
        `
          const sessions = await window.__TAURI_INTERNALS__.invoke('debug_list_sessions');
          const root = sessions.find((s) => !s.parentSessionId);
          const child = sessions.find((s) => s.parentSessionId && s.state === 'paused');
          if (!root || !child) {
            throw new Error('Expected paused child session under root session, got ' + JSON.stringify(sessions));
          }
          const pausedSnap = await window.__TAURI_INTERNALS__.invoke('debug_get_session_snapshot', {
            sessionId: child.sessionId,
            threadId: child.activeThreadId ?? null,
          });
          const localScope = pausedSnap.scopes?.[0];
          const variables = localScope
            ? await window.__TAURI_INTERNALS__.invoke('debug_get_variables', {
                sessionId: child.sessionId,
                variablesReference: localScope.variablesReference,
              })
            : [];
          const sumVar = variables.find((v) => v.name === 'sum');
          const evalRes = await window.__TAURI_INTERNALS__.invoke('debug_evaluate', {
            sessionId: child.sessionId,
            expression: 'sum * 2 + 1',
            frameId: pausedSnap.activeFrameId ?? null,
            context: 'repl',
          });
          const inlineValues = await window.__TAURI_INTERNALS__.invoke('debug_get_inline_values', {
            sessionId: child.sessionId,
            filePath: args.tsSourcePath,
            activeLine: pausedSnap.activeLine ?? 3,
          });
          return {
            rootSessionId: root.sessionId,
            childSessionId: child.sessionId,
            childParentId: pausedSnap.parentSessionId ?? null,
            sessionCountWhilePaused: sessions.length,
            state: pausedSnap.state,
            activeFile: pausedSnap.activeFile ?? null,
            activeLine: pausedSnap.activeLine ?? null,
            stackFrameCount: pausedSnap.stackFrames?.length ?? 0,
            supportsDisassemble: Boolean(pausedSnap.capabilities?.supportsDisassembleRequest),
            sumVariableValue: sumVar ? String(sumVar.value) : null,
            evalResult: String(evalRes.result),
            inlineHasSum: inlineValues.some((v) => v.name === 'sum' && v.value === '42'),
          };
        `,
        { tsSourcePath },
        15_000,
      );

      expect(pausedDetails.childSessionId).not.toBe(pausedDetails.rootSessionId);
      expect(pausedDetails.childParentId).toBe(pausedDetails.rootSessionId);
      expect(pausedDetails.sessionCountWhilePaused).toBeGreaterThanOrEqual(2);
      expect(pausedDetails.state).toBe('paused');
      expect(pausedDetails.activeFile ?? '').toMatch(/src[\\/]debug-ts-target\.ts$/);
      expect(pausedDetails.activeLine).toBe(3);
      expect(pausedDetails.stackFrameCount).toBeGreaterThan(0);
      expect(pausedDetails.supportsDisassemble).toBe(false);
      expect(pausedDetails.sumVariableValue).toBe('42');
      expect(pausedDetails.evalResult).toBe('85');
      expect(pausedDetails.inlineHasSum).toBe(true);

      // 4. Step Over via the real UI toolbar button and verify line 4 is reached
      await app.waitFor(
        `
          const stepBtn = document.querySelector('dc-debug-panel button[aria-label="Step Over"]');
          if (!stepBtn || stepBtn.disabled) return false;
          stepBtn.click();
          return true;
        `,
        {},
        10_000,
        100,
      );
      await app.waitFor(
        `
          const banner = document.querySelector('dc-debug-panel .dc-exec-banner')?.textContent || '';
          return banner.includes('debug-ts-target.ts:4');
        `,
        {},
        10_000,
        150,
      );

      // 5. Stop the parent session via the session tree Stop button and verify cascading teardown
      await app.waitFor(
        `
          const stopParentBtn = document.querySelector(
            'dc-debug-panel .dc-session-tree button[aria-label="Stop session VSCode TS SourceMap Launch"]',
          );
          if (!stopParentBtn || stopParentBtn.disabled) return false;
          stopParentBtn.click();
          return true;
        `,
        {},
        10_000,
        100,
      );
      await app.waitFor(
        `
          const sessions = await window.__TAURI_INTERNALS__.invoke('debug_list_sessions');
          return sessions.length === 0;
        `,
        {},
        10_000,
        150,
      );

      // 6. Verify Adapters tab displays installed `vscode-js-debug`
      await app.evalAsync(
        `
          const adaptersTab = Array.from(document.querySelectorAll('dc-debug-panel [role="tab"], dc-debug-panel button'))
            .find((el) => (el.textContent || '').includes('Adapters'));
          if (!adaptersTab) throw new Error('Adapters tab in dc-debug-panel not found');
          adaptersTab.click();
        `,
      );
      await app.waitFor(
        `
          const txt = document.querySelector('dc-debug-panel')?.textContent || '';
          return txt.includes('vscode-js-debug') && txt.includes('Installed');
        `,
        {},
        10_000,
      );
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });

  test('8. Test Runner: Vitest-Fixture laeuft, Ergebnis im Baum', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-wf8-');
    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // Open Tests tool window via Left Stripe or More Tool Windows overflow menu
      const clickedDirect = await app.evalAsync<boolean>(
        `
          const directBtn = document.querySelector('dc-workbench-left-stripe button[aria-label="Test Explorer and Coverage"]');
          if (directBtn) {
            directBtn.click();
            return true;
          }
          const moreBtn = document.querySelector('dc-workbench-left-stripe button[aria-label="More Tool Windows"]');
          if (!moreBtn) throw new Error('Neither Tests stripe button nor More Tool Windows button found');
          moreBtn.click();
          return false;
        `,
      );

      if (!clickedDirect) {
        await app.waitFor(
          `
            const menuBtn = Array.from(document.querySelectorAll('[role="menuitem"], .dc-context-menu button'))
              .find((el) => (el.textContent || '').trim() === 'Tests');
            if (!menuBtn) return false;
            menuBtn.click();
            return true;
          `,
          {},
          10_000,
          150,
        );
      }

      await app.waitFor(`return !!document.querySelector('dc-test-explorer');`, {}, 15_000);

      // Verify raw Rust test discovery succeeds and wait for `<dc-test-explorer>` tree to render `math.spec.ts`
      const discovered = await app.evalAsync<{
        totalTests: number;
        totalFiles: number;
        roots: unknown[];
      }>(
        `return await window.__TAURI_INTERNALS__.invoke('test_discover_workspace', { workspaceRoot: args.workspaceRoot });`,
        { workspaceRoot: fixture.rootDir },
      );
      expect(discovered.totalTests).toBeGreaterThanOrEqual(2);

      await app.evalAsync(
        `
          const refreshBtn = document.querySelector('dc-test-explorer button[aria-label="Refresh test discovery"]');
          if (refreshBtn && !refreshBtn.disabled) refreshBtn.click();
        `,
      );

      try {
        await app.waitFor(
          `return (document.querySelector('dc-test-explorer')?.textContent || '').includes('math.spec.ts');`,
          {},
          8_000,
        );
      } catch (err) {
        const snapshot = await app.evalAsync<string>(
          `return JSON.stringify({ text: document.querySelector('dc-test-explorer')?.textContent?.slice(0, 600), discovered: args.discovered });`,
          { discovered },
        );
        throw new Error(`${String(err)}\n[WF8 snapshot] ${snapshot}`);
      }

      // Click Run All in `<dc-test-explorer>` -> real `test_run_suite` -> real Vitest process
      await app.evalAsync(
        `
          const runBtn = Array.from(document.querySelectorAll('dc-test-explorer .dc-primary-toolbar button'))
            .find((b) => /run all/i.test(b.textContent || '') || /run all/i.test(b.getAttribute('aria-label') || ''));
          if (!runBtn) throw new Error('Run All button not found in Test Explorer');
          runBtn.click();
        `,
      );

      // Wait until real Vitest completes and both tests appear as passed in the tree
      let treeSummary: string | false = false;
      try {
        treeSummary = await app.waitFor<string | false>(
          `
            const el = document.querySelector('dc-test-explorer');
            if (!el) return false;
            const expandBtn = el.querySelector('button[aria-label="Expand all test nodes"]');
            if (expandBtn) expandBtn.click();
            const txt = el.textContent || '';
            const passPill = el.querySelector('.dc-stat-pass')?.textContent?.trim() || '';
            if (
              txt.includes('adds positive numbers') &&
              txt.includes('adds negative numbers') &&
              (passPill === '2' || /2\\/2\\s*passed|2\\s*passed/i.test(txt))
            ) {
              return txt;
            }
            return false;
          `,
          {},
          15_000,
          400,
        );
      } catch (err) {
        const snap = await app.evalAsync<string>(
          `return JSON.stringify({ text: document.querySelector('dc-test-explorer')?.textContent?.slice(0, 1200) });`,
        );
        throw new Error(`${String(err)}\n[WF8-run snapshot] ${snap}`);
      }

      expect(treeSummary).toBeTruthy();
      expect(String(treeSummary)).toContain('adds positive numbers');
      expect(String(treeSummary)).toContain('adds negative numbers');
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });

  test('9. Agent gegen lokalen Loopback-Fake-LLM-Server: Tool-Call, Diff in Review-Queue, Apply, Rollback', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-wf9-');
    const originalMath = fixture.readFile('src/math.ts');
    const proposedMath = `${originalMath}\nexport function multiply(a: number, b: number): number {\n  return a * b;\n}\n`;

    // Start real loopback OpenAI-compatible SSE Fake-LLM HTTP server on 127.0.0.1:0
    const recordedRequests: { turn: number; body: string }[] = [];
    let turn = 0;

    const fakeLlmServer = http.createServer((req, res) => {
      const chunks: Buffer[] = [];
      req.on('data', (c: Buffer) => chunks.push(c));
      req.on('end', () => {
        const reqUrl = req.url ?? '';
        // Handle model discovery probes (GET /v1/models) without advancing agent turns
        if (req.method === 'GET' || reqUrl.includes('/models')) {
          const modelsBody = JSON.stringify({
            object: 'list',
            data: [{ id: 'qwen2.5-coder:14b', object: 'model', owned_by: 'local-e2e' }],
          });
          res.writeHead(200, {
            'Content-Type': 'application/json',
            'Content-Length': Buffer.byteLength(modelsBody),
          });
          res.end(modelsBody);
          return;
        }

        const bodyStr = Buffer.concat(chunks).toString('utf8');
        const currentTurn = turn++;
        recordedRequests.push({ turn: currentTurn, body: bodyStr });

        const sseFrames: unknown[] = [];
        if (currentTurn === 0) {
          sseFrames.push(
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Reading src/math.ts before proposing the multiply helper.',
                    tool_calls: [
                      {
                        index: 0,
                        id: 'e2e-call-1',
                        type: 'function',
                        function: {
                          name: 'read_file',
                          arguments: JSON.stringify({ path: 'src/math.ts' }),
                        },
                      },
                    ],
                  },
                  finish_reason: null,
                },
              ],
            },
            {
              choices: [{ index: 0, delta: {}, finish_reason: 'tool_calls' }],
              usage: { prompt_tokens: 40, completion_tokens: 15, total_tokens: 55 },
            },
          );
        } else if (currentTurn === 1) {
          sseFrames.push(
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Proposing edit to src/math.ts.',
                    tool_calls: [
                      {
                        index: 0,
                        id: 'e2e-call-2',
                        type: 'function',
                        function: {
                          name: 'propose_edit',
                          arguments: JSON.stringify({
                            file_path: 'src/math.ts',
                            proposed_content: proposedMath,
                          }),
                        },
                      },
                    ],
                  },
                  finish_reason: null,
                },
              ],
            },
            {
              choices: [{ index: 0, delta: {}, finish_reason: 'tool_calls' }],
              usage: { prompt_tokens: 80, completion_tokens: 35, total_tokens: 115 },
            },
          );
        } else {
          sseFrames.push(
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Proposed multiply helper in src/math.ts for review.',
                  },
                  finish_reason: null,
                },
              ],
            },
            {
              choices: [{ index: 0, delta: {}, finish_reason: 'stop' }],
              usage: { prompt_tokens: 90, completion_tokens: 12, total_tokens: 102 },
            },
          );
        }

        const sseBody =
          sseFrames.map((frame) => `data: ${JSON.stringify(frame)}\n\n`).join('') +
          'data: [DONE]\n\n';
        res.writeHead(200, {
          'Content-Type': 'text/event-stream; charset=utf-8',
          'Cache-Control': 'no-cache',
          'Content-Length': Buffer.byteLength(sseBody),
        });
        res.end(sseBody);
      });
    });

    await new Promise<void>((resolve) => fakeLlmServer.listen(0, '127.0.0.1', () => resolve()));
    const addr = fakeLlmServer.address();
    const llmPort = typeof addr === 'object' && addr ? addr.port : 0;
    const llmBaseUrl = `http://127.0.0.1:${llmPort}`;

    let app: DesktopAppSession | null = null;
    try {
      // Pre-seed isolated temp config with our loopback LocalOpenAi Fake-LLM provider
      const initialProvidersJson = JSON.stringify(
        [
          {
            id: 'local-e2e-fake',
            kind: 'localOpenAi',
            label: 'Local E2E Fake LLM',
            model: 'qwen2.5-coder:14b',
            baseUrl: llmBaseUrl,
            apiKeyEnvVar: null,
            enabled: true,
          },
        ],
        null,
        2,
      );
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        initialConfigFiles: { 'ai_providers.json': initialProvidersJson },
      });

      // Open real AI Agent panel on Right Stripe
      await app.evalAsync(
        `
          const btn = document.querySelector('button[aria-label="AI Agent Mode and Code Review"]');
          if (!btn) throw new Error('AI Agent stripe button not found');
          if (btn.getAttribute('aria-pressed') !== 'true') {
            btn.click();
          }
        `,
      );
      await app.waitFor(
        `
          const goalInput = document.querySelector('#dc-ag-goal-input');
          const provSelect = document.querySelector('#dc-ag-provider');
          return !!goalInput && !!provSelect && (provSelect.textContent || '').includes('Local E2E Fake LLM');
        `,
        {},
        15_000,
      );

      // Enter goal and wait for zoneless Angular to enable Run Agent button, then click it
      await app.evalAsync(
        `
          const input = document.querySelector('#dc-ag-goal-input');
          input.value = 'Add multiply helper to src/math.ts';
          input.dispatchEvent(new Event('input', { bubbles: true }));
        `,
      );
      await app.waitFor(
        `
          const runBtn = Array.from(document.querySelectorAll('dc-ai-agent-panel button[type="submit"]'))[0];
          if (!runBtn || runBtn.disabled) return false;
          runBtn.click();
          return true;
        `,
        {},
        10_000,
        100,
      );

      // Under default 'ask' approval policy, approve the real proposeEdit Approval Gate when it appears
      try {
        await app.waitFor(
          `
            const panel = document.querySelector('dc-ai-agent-panel');
            if (!panel) return false;
            const approveBtn = Array.from(panel.querySelectorAll('.dc-ag-approval button'))
              .find((b) => (b.textContent || '').includes('Approve'));
            if (approveBtn && !approveBtn.disabled) {
              approveBtn.click();
            }
            const txt = panel.textContent || '';
            const statusEl = panel.querySelector('.dc-ag-pill[data-status]');
            const status = statusEl ? statusEl.getAttribute('data-status') : '';
            return txt.includes('readFile') && txt.includes('proposeEdit') && status === 'completed';
          `,
          {},
          15_000,
          250,
        );
      } catch (err) {
        const snapshot = await app.evalAsync<string>(
          `return JSON.stringify({ status: document.querySelector('dc-ai-agent-panel .dc-ag-pill[data-status]')?.getAttribute('data-status'), text: document.querySelector('dc-ai-agent-panel')?.textContent?.slice(0, 800), reqCount: args.reqCount });`,
          { reqCount: recordedRequests.length },
        );
        throw new Error(`${String(err)}\n[WF9 snapshot] ${snapshot}`);
      }

      // Verify our loopback Fake-LLM actually received the real disk file contents in Turn 2!
      expect(recordedRequests.length).toBeGreaterThanOrEqual(3);
      expect(recordedRequests[1]?.body).toContain('DC_FIXTURE_UNIQUE_MARKER');

      // Switch to Diff Review tab -> verify src/math.ts diff in Review Queue -> Keep All -> Apply Accepted
      await app.evalAsync(
        `
          const diffTab = document.querySelector('#dc-ag-tab-diffReview');
          if (!diffTab) throw new Error('Diff Review tab not found');
          diffTab.click();
        `,
      );
      await app.waitFor(
        `return (document.querySelector('dc-ai-agent-panel')?.textContent || '').includes('src/math.ts');`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          const keepBtn = Array.from(panel.querySelectorAll('button')).find((b) => (b.textContent || '').includes('Keep All'));
          if (!keepBtn) throw new Error('Keep All button not found');
          keepBtn.click();
        `,
      );

      await app.waitFor(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          const applyBtn = Array.from(panel.querySelectorAll('button')).find((b) => (b.textContent || '').includes('Apply Accepted'));
          if (!applyBtn || applyBtn.disabled) return false;
          applyBtn.click();
          return true;
        `,
        {},
        10_000,
      );

      // Wait until Rust atomically writes the applied edit to disk AND the apply IPC finishes
      // registering the apply checkpoint in the UI (avoiding racing on the 0-file pre-message anchor).
      const deadlineApply = Date.now() + 10_000;
      while (
        Date.now() < deadlineApply &&
        !fixture.readFile('src/math.ts').includes('export function multiply')
      ) {
        await new Promise((r) => setTimeout(r, 150));
      }
      expect(fixture.readFile('src/math.ts')).toContain('export function multiply');

      // Switch back to Agent tab -> wait for the apply checkpoint (1 file(s)) -> click Restore -> verify Rollback on disk!
      await app.evalAsync(
        `
          const agentTab = document.querySelector('#dc-ag-tab-agent');
          if (!agentTab) throw new Error('Agent tab not found');
          agentTab.click();
        `,
      );

      await app.waitFor(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          if (!panel) return false;
          const rows = Array.from(panel.querySelectorAll('.dc-ag-cp-row'));
          const applyRow = rows.find((row) => (row.textContent || '').includes('1 file(s)'));
          const restoreBtn = applyRow
            ? Array.from(applyRow.querySelectorAll('button')).find((b) => (b.textContent || '').includes('Restore'))
            : null;
          if (!restoreBtn || restoreBtn.disabled) return false;
          restoreBtn.click();
          return true;
        `,
        {},
        10_000,
      );

      // Verify directly on disk in Node that Rollback restored exact original content!
      const deadlineRollback = Date.now() + 10_000;
      while (
        Date.now() < deadlineRollback &&
        fixture.readFile('src/math.ts').includes('multiply')
      ) {
        await new Promise((r) => setTimeout(r, 150));
      }
      if (fixture.readFile('src/math.ts') !== originalMath) {
        const snapshot = await app.evalAsync<string>(
          `return JSON.stringify({
            rows: Array.from(document.querySelectorAll('dc-ai-agent-panel .dc-ag-cp-row')).map((r) => r.textContent?.trim()),
            status: document.querySelector('dc-ai-agent-panel')?.textContent?.slice(0, 800),
          });`,
        );
        throw new Error(`Rollback did not restore src/math.ts.\n[WF9 rollback snapshot] ${snapshot}`);
      }
      expect(fixture.readFile('src/math.ts')).toBe(originalMath);
    } finally {
      await app?.close();
      fakeLlmServer.close();
      fixture.cleanup();
    }
  });
});
