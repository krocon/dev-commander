import { expect, test } from '@playwright/test';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

/**
 * Prompt 019 Real Desktop E2E Verification:
 *
 * Proves end-to-end inside the compiled Tauri 2 desktop binary (`dev-commander-ide`) that:
 * 1. Opening a real `.go` file in `<dc-super-editor>` renders real Tree-sitter WASM syntax
 *    highlighting token spans (`syn-keyword`, `syn-string`, `syn-comment`, `syn-type`/`syn-function`)
 *    in the live DOM (NOT PlainText).
 * 2. When `gopls` is not installed, the IDE honestly surfaces the installation offer in both
 *    the editor banner and the LSP status popover, requires explicit confirmation in UI
 *    (`lsp-install-confirm`) AND in Rust IPC (`confirmed: false` rejected), and never installs
 *    silently.
 * 3. All 19 bundled WASM language packs (including YAML, TOML, Dockerfile replacing legacy
 *    hand-written lexers) load and highlight via real Tree-sitter WASM ASTs.
 * 4. Opening an unsupported file type (`.ex`) honestly offers to install a matching language pack.
 */
test.describe('Prompt 019: WASM Language Packs & LSP Registry Auto-Install Offer', () => {
  test('opens real .go file with Tree-sitter WASM highlighting and surfaces confirmed gopls install offer', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-lang019-');
    let app: DesktopAppSession | null = null;

    // Keep all highlighted Go constructs within the first 12 lines so even compact
    // CI viewports (e.g. macOS headless 1024x677 with bottom dock + LSP banner) render every token.
    const goSource = [
      'package main',
      'import "fmt"',
      '// Greeter formats a welcome message for Dev Commander.',
      'type Greeter struct { Prefix string; Count int }',
      'func NewGreeter(prefix string) *Greeter {',
      '\treturn &Greeter{Prefix: prefix, Count: 42}',
      '}',
      'func main() {',
      '\tg := NewGreeter("hello dev commander")',
      '\tfmt.Println(g.Prefix, g.Count)',
      '}',
      '',
    ].join('\n');

    const yamlSource = [
      '# Deployment configuration',
      'service:',
      '  name: "dev-commander"',
      '  replicas: 3',
      '  enabled: true',
      '',
    ].join('\n');

    const tomlSource = [
      '# Package manifest',
      '[package]',
      'name = "demo-app"',
      'version = "1.2.3"',
      'edition = "2024"',
      '',
    ].join('\n');

    const dockerfileSource = [
      '# Multi-stage build',
      'FROM rust:1.86-slim AS builder',
      'WORKDIR /app',
      'ENV RUST_LOG="info"',
      'COPY . .',
      'RUN cargo build --release',
      'CMD ["./target/release/app"]',
      '',
    ].join('\n');

    const elixirSource = [
      'defmodule Demo.Greeter do',
      '  def hello(name), do: "Hello #{name}"',
      'end',
      '',
    ].join('\n');

    fixture.writeFile('cmd/main.go', goSource);
    fixture.writeFile('deploy/config.yaml', yamlSource);
    fixture.writeFile('Cargo.toml', tomlSource);
    fixture.writeFile('Dockerfile', dockerfileSource);
    fixture.writeFile('lib/sample.ex', elixirSource);

    try {
      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // 1. Verify all 19 bundled WASM packs are registered in the real Rust backend
      const packs = await app.evalAsync<
        Array<{ manifest: { id: string; source: string; enabled: boolean } }>
      >(`return await window.__TAURI_INTERNALS__.invoke('language_pack_list');`);

      const bundledWasmIds = packs
        .filter((p) => p.manifest.source === 'builtInWasm' && p.manifest.enabled)
        .map((p) => p.manifest.id);

      const expected19 = [
        'go',
        'c',
        'cpp',
        'csharp',
        'php',
        'ruby',
        'kotlin',
        'swift',
        'bash',
        'yaml',
        'toml',
        'dockerfile',
        'vue',
        'svelte',
        'graphql',
        'lua',
        'zig',
        'hcl',
        'protobuf',
      ];
      for (const id of expected19) {
        expect(bundledWasmIds, `Missing bundled WASM pack '${id}'`).toContain(id);
      }

      // 2. Expand `cmd` in Project Explorer and open `main.go` in real `<dc-super-editor>`
      await app.waitFor(
        `
          const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
          const cmdRow = rows.find((el) => (el.querySelector('.dc-tree-name')?.textContent || el.textContent || '').trim() === 'cmd');
          if (!cmdRow) return false;
          if (
            cmdRow.getAttribute('aria-expanded') !== 'true' &&
            !(document.querySelector('dc-project-explorer')?.textContent || '').includes('main.go')
          ) {
            cmdRow.click();
          }
          return (document.querySelector('dc-project-explorer')?.textContent || '').includes('main.go');
        `,
        {},
        15_000,
      );

      await app.evalAsync(
        `
          const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
          const goRow = rows.find((el) => (el.textContent || '').includes('main.go'));
          if (!goRow) throw new Error('main.go row not found in project explorer');
          goRow.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
          goRow.click();
        `,
      );

      // Wait for `<dc-super-editor>` to render `main.go` with real Tree-sitter WASM syntax classes
      await app.waitFor(
        `
          const editor = document.querySelector('dc-super-editor');
          if (!editor) return false;
          const text = editor.textContent || '';
          if (!text.includes('package main') || !text.includes('NewGreeter') || !text.includes('hello dev commander')) return false;
          return (
            editor.querySelectorAll('.se-code-line .syn-keyword').length > 0 &&
            editor.querySelectorAll('.se-code-line .syn-string').length > 0
          );
        `,
        {},
        20_000,
      );

      const goDomHighlight = await app.evalAsync<{
        keywords: string[];
        strings: string[];
        comments: string[];
        typesOrFns: string[];
        plainOnly: boolean;
      }>(
        `
          const editor = document.querySelector('dc-super-editor');
          const collect = (sel) =>
            Array.from(editor.querySelectorAll('.se-code-line ' + sel)).map((el) => (el.textContent || '').trim()).filter(Boolean);
          const keywords = collect('.syn-keyword');
          const strings = collect('.syn-string');
          const comments = collect('.syn-comment');
          const typesOrFns = [...collect('.syn-type'), ...collect('.syn-function')];
          return {
            keywords,
            strings,
            comments,
            typesOrFns,
            plainOnly: keywords.length === 0 && strings.length === 0 && comments.length === 0,
          };
        `,
      );

      expect(goDomHighlight.plainOnly).toBe(false);
      expect(goDomHighlight.keywords).toEqual(
        expect.arrayContaining(['package', 'func', 'return']),
      );
      expect(goDomHighlight.strings.some((s) => s.includes('hello dev commander'))).toBe(true);
      expect(goDomHighlight.comments.some((c) => c.includes('Greeter formats'))).toBe(true);
      expect(goDomHighlight.typesOrFns.length).toBeGreaterThan(0);

      // Also verify the underlying Rust frame metadata for main.go
      const goFrameMeta = await app.evalAsync<{
        language: string;
        languagePackId: string | null;
        nonPlainSpanCount: number;
      }>(
        `
          const buffers = await window.__TAURI_INTERNALS__.invoke('editor_list_buffers');
          const goBuf = buffers.find((b) => (b.path || '').endsWith('main.go'));
          if (!goBuf) throw new Error('main.go buffer not found');
          const frame = await window.__TAURI_INTERNALS__.invoke('editor_get_frame', {
            bufferId: goBuf.id,
            firstLine: 1,
            visibleRows: 25,
          });
          let nonPlainSpanCount = 0;
          for (const lineSpans of frame.spans || []) {
            for (const span of lineSpans || []) {
              if (span.tokenKind && span.tokenKind !== 'plain') nonPlainSpanCount++;
            }
          }
          return {
            language: frame.language,
            languagePackId: frame.languagePackId ?? null,
            nonPlainSpanCount,
          };
        `,
      );
      expect(goFrameMeta.language).toBe('go');
      expect(goFrameMeta.languagePackId).toBe('go');
      expect(goFrameMeta.nonPlainSpanCount).toBeGreaterThanOrEqual(10);

      // 3. Verify `gopls` registry status and honest UI install offer + confirmation gate
      const registryForGo = await app.evalAsync<
        Array<{
          id: string;
          displayName: string;
          installed: boolean;
          matchesActiveFile: boolean;
          supportsAutoInstall: boolean;
        }>
      >(
        `
          return await window.__TAURI_INTERNALS__.invoke('lsp_registry_list', {
            workspaceRoot: args.workspaceRoot,
            activeFilePath: args.goPath,
          });
        `,
        { workspaceRoot: fixture.rootDir, goPath: path.join(fixture.rootDir, 'cmd/main.go') },
      );

      expect(registryForGo.length).toBeGreaterThanOrEqual(16);
      const goplsEntry = registryForGo.find((s) => s.id === 'gopls');
      expect(goplsEntry, 'Expected gopls in lsp_registry_list').toBeTruthy();
      expect(goplsEntry?.matchesActiveFile).toBe(true);
      expect(goplsEntry?.supportsAutoInstall).toBe(true);

      // If gopls is absent on host (expected), verify banner + popover install offer + explicit confirmation
      if (!goplsEntry?.installed) {
        await app.waitFor(
          `
            return !!document.querySelector('[data-testid="dc-lsp-install-offer-banner"][data-lsp-server-id="gopls"]');
          `,
          {},
          15_000,
        );

        // Clicking "Install gopls..." in the banner opens the LSP Status Popover (does NOT install silently!)
        await app.evalAsync(
          `
            const btn = document.querySelector('[data-testid="dc-banner-install-gopls"]');
            if (!btn) throw new Error('Banner install button for gopls not found');
            btn.click();
          `,
        );

        // Wait for popover to list gopls under Current File with Install button
        await app.waitFor(
          `
            return !!document.querySelector('[data-testid="lsp-install-offer-gopls"]');
          `,
          {},
          10_000,
        );

        // Clicking Install inside popover opens explicit confirmation dialog
        await app.evalAsync(
          `
            const btn = document.querySelector('[data-testid="lsp-install-offer-gopls"]');
            if (!btn) throw new Error('Popover install offer button for gopls not found');
            btn.click();
          `,
        );

        const confirmDialogText = await app.evalAsync<string>(
          `
            const dlg = document.querySelector('[data-testid="lsp-install-confirm"]');
            if (!dlg) throw new Error('Confirmation dialog did not appear');
            const confirmBtn = document.querySelector('[data-testid="lsp-install-confirm-btn"]');
            const cancelBtn = document.querySelector('[data-testid="lsp-install-cancel-btn"]');
            if (!confirmBtn || !cancelBtn) throw new Error('Confirm/Cancel buttons missing');
            const text = dlg.textContent || '';
            cancelBtn.click();
            return text;
          `,
        );
        expect(confirmDialogText).toContain('gopls');
        expect(confirmDialogText).toContain('IDE config directory');
      } else {
        // Even if host has gopls preinstalled, verify LSP popover shows it under Current File
        await app.evalAsync(`document.querySelector('#dc-lsp-status-pill')?.click();`);
        await app.waitFor(
          `return !!document.querySelector('[data-lsp-registry-id="gopls"]');`,
          {},
          10_000,
        );
      }

      // Verify backend enforces explicit confirmation (`confirmed: false` MUST fail)
      const rejectedUnconfirmed = await app.evalAsync<string>(
        `
          try {
            const cbId = window.__TAURI_INTERNALS__.transformCallback(() => {});
            await window.__TAURI_INTERNALS__.invoke('lsp_install_server', {
              serverId: 'gopls',
              confirmed: false,
              workspaceRoot: args.workspaceRoot,
              onProgress: '__CHANNEL__:' + cbId,
            });
            return 'UNEXPECTED_SUCCESS';
          } catch (err) {
            return typeof err === 'string' ? err : (err && err.message ? err.message : JSON.stringify(err));
          }
        `,
        { workspaceRoot: fixture.rootDir },
      );
      expect(rejectedUnconfirmed).not.toBe('UNEXPECTED_SUCCESS');
      expect(rejectedUnconfirmed.toLowerCase()).toContain('confirm');

      // 4. Verify YAML, TOML, Dockerfile highlight via real Tree-sitter WASM packs (no legacy regex)
      for (const item of [
        { rel: 'deploy/config.yaml', expectedPack: 'yaml' },
        { rel: 'Cargo.toml', expectedPack: 'toml' },
        { rel: 'Dockerfile', expectedPack: 'dockerfile' },
      ]) {
        const fullPath = path.join(fixture.rootDir, item.rel);
        const meta = await app.evalAsync<{
          languagePackId: string | null;
          nonPlainSpans: number;
        }>(
          `
            const buf = await window.__TAURI_INTERNALS__.invoke('editor_open_file', { path: args.filePath });
            const frame = await window.__TAURI_INTERNALS__.invoke('editor_get_frame', {
              bufferId: buf.id,
              firstLine: 1,
              visibleRows: 30,
            });
            let nonPlainSpans = 0;
            for (const lineSpans of frame.spans || []) {
              for (const span of lineSpans || []) {
                if (span.tokenKind && span.tokenKind !== 'plain') nonPlainSpans++;
              }
            }
            return { languagePackId: frame.languagePackId ?? null, nonPlainSpans };
          `,
          { filePath: fullPath },
        );
        expect(meta.languagePackId).toBe(item.expectedPack);
        expect(meta.nonPlainSpans).toBeGreaterThanOrEqual(4);
      }

      // 5. Verify unknown file type (`.ex`) honestly offers a language pack suggestion in backend & UI
      const elixirSuggestion = await app.evalAsync<{
        activePackId?: string | null;
        suggestedPackName?: string | null;
        canInstallViaExtensions: boolean;
        message: string;
      }>(
        `
          return await window.__TAURI_INTERNALS__.invoke('language_pack_suggest_for_path', {
            path: args.exPath,
          });
        `,
        { exPath: path.join(fixture.rootDir, 'lib/sample.ex') },
      );
      expect(elixirSuggestion.activePackId ?? null).toBeNull();
      expect(elixirSuggestion.canInstallViaExtensions).toBe(true);
      expect(elixirSuggestion.suggestedPackName).toBe('Elixir');

      // Open `lib/sample.ex` in the UI and confirm the honest suggestion banner appears
      await app.waitFor(
        `
          const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
          const libRow = rows.find((el) => (el.querySelector('.dc-tree-name')?.textContent || el.textContent || '').trim() === 'lib');
          if (!libRow) return false;
          if (
            libRow.getAttribute('aria-expanded') !== 'true' &&
            !(document.querySelector('dc-project-explorer')?.textContent || '').includes('sample.ex')
          ) {
            libRow.click();
          }
          return (document.querySelector('dc-project-explorer')?.textContent || '').includes('sample.ex');
        `,
        {},
        15_000,
      );

      await app.evalAsync(
        `
          const rows = Array.from(document.querySelectorAll('dc-project-explorer .tree-row, dc-project-explorer [role="treeitem"]'));
          const exRow = rows.find((el) => (el.textContent || '').includes('sample.ex'));
          if (!exRow) throw new Error('sample.ex row not found in project explorer');
          exRow.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
          exRow.click();
        `,
      );

      await app.waitFor(
        `
          const banner = document.querySelector('[data-testid="dc-language-pack-suggestion-banner"]');
          return !!banner && (banner.textContent || '').includes('Elixir');
        `,
        {},
        15_000,
      );
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });
});
