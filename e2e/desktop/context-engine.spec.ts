import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import {
  TempFixtureWorkspace,
  createTempFixtureWorkspace,
  removeDirBestEffort,
} from './fixture-workspace';

/**
 * Real Tauri Desktop E2E Suite for Prompt 016 (Context Engine: @-Mentions with real content,
 * Multi-Format Rules Inspector, Confirmed Project Memory on disk, and Persistent Chat History
 * across real desktop app restart).
 */
test.describe('Real Desktop E2E: Context Engine (@-Mentions, Active Rules, .dc/memory, Persistent Chat History)', () => {
  test('@-Mention picker + token chip + preview + .dcaiignore + Active Rules + .dc/memory/*.md + Chat History across restart', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-context-');
    const sharedConfigDir = fs.realpathSync.native(
      fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-context-cfg-')),
    );

    // Seed workspace rules, .dcaiignore, a secret file, and an unstaged edit in src/math.ts
    fixture.writeFile(
      'AGENTS.md',
      '# Workspace Rules\nAlways keep Rust core Tauri-free and verify with pnpm check.\n',
    );
    fixture.writeFile(
      '.cursor/rules/ts-strict.mdc',
      '---\ndescription: TypeScript strict rule\nglobs:\n  - "**/*.ts"\n---\nPrefer readonly signals and explicit return types.\n',
    );
    fixture.writeFile('.dcaiignore', 'secrets/\n*.secret\n');
    fixture.writeFile('secrets/secret.txt', 'SUPER_SECRET_DO_NOT_LEAK_999\n');

    const origMath = fixture.readFile('src/math.ts');
    fixture.writeFile('src/math.ts', `${origMath}\nexport const E2E_CONTEXT_MARKER = 42;\n`);

    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: true,
        configDir: sharedConfigDir,
      });

      // 1. Open AI Assistant panel via Right Stripe
      await app.evalAsync(
        `
          if (!document.querySelector('dc-ai-assistant-panel')) {
            const btn = document.querySelector('dc-workbench-right-stripe button[aria-label="AI Assistant"]');
            if (!btn) throw new Error('AI Assistant stripe button not found');
            if (btn.getAttribute('aria-pressed') !== 'true') {
              btn.click();
            }
          }
        `,
      );

      await app.waitFor(
        `return !!document.querySelector('dc-ai-assistant-panel [data-testid="chat-open-mention-picker"]');`,
        {},
        15_000,
      );

      // 2. Open @-mention picker via button, drill into @file, and select src/math.ts
      await app.evalAsync(
        `
          const btn = document.querySelector('dc-ai-assistant-panel [data-testid="chat-open-mention-picker"]');
          if (!btn) throw new Error('chat-open-mention-picker not found');
          btn.click();
        `,
      );

      await app.waitFor(
        `return !!document.querySelector('dc-ai-assistant-panel #dc-ai-mention-listbox [role="option"]');`,
        {},
        10_000,
      );

      // Click the @file option in the listbox
      await app.evalAsync(
        `
          const opts = Array.from(document.querySelectorAll('dc-ai-assistant-panel #dc-ai-mention-listbox [role="option"]'));
          const fileOpt = opts.find((el) => (el.textContent || '').includes('@file'));
          if (!fileOpt) throw new Error('@file option not found');
          fileOpt.click();
        `,
      );

      // Wait for real Rust candidate list to contain src/math.ts, then pick it
      await app.waitFor(
        `
          const opts = Array.from(document.querySelectorAll('dc-ai-assistant-panel #dc-ai-mention-listbox [role="option"]'));
          const mathOpt = opts.find((el) => (el.textContent || '').includes('math.ts'));
          if (!mathOpt) return false;
          mathOpt.click();
          return true;
        `,
        {},
        10_000,
      );

      // Wait for context chip with token estimate to appear
      const chipText = await app.waitFor<string | false>(
        `
          const chips = Array.from(document.querySelectorAll('dc-ai-assistant-panel [data-testid="context-chip"]'));
          const mathChip = chips.find((el) => (el.textContent || '').includes('math.ts'));
          if (!mathChip) return false;
          const tok = mathChip.querySelector('[data-testid="context-chip-tokens"]')?.textContent || '';
          if (!tok.includes('tok')) return false;
          return mathChip.textContent || '';
        `,
        {},
        10_000,
      );
      expect(chipText).toBeTruthy();
      expect(chipText).toContain('tok');

      // Inspect the chip preview and verify REAL file content (NO placeholder)
      await app.evalAsync(
        `
          const chips = Array.from(document.querySelectorAll('dc-ai-assistant-panel [data-testid="context-chip"]'));
          const mathChip = chips.find((el) => (el.textContent || '').includes('math.ts'));
          const inspectBtn = mathChip?.querySelector('[data-testid="context-chip-inspect"]');
          if (!inspectBtn) throw new Error('context-chip-inspect button not found');
          inspectBtn.click();
        `,
      );

      const previewText = await app.waitFor<string | false>(
        `
          const preview = document.querySelector('dc-ai-assistant-panel [data-testid="context-chip-preview"]');
          if (!preview) return false;
          const txt = preview.textContent || '';
          return txt.includes('E2E_CONTEXT_MARKER') ? txt : false;
        `,
        {},
        10_000,
      );
      expect(previewText).toContain('export const E2E_CONTEXT_MARKER = 42;');
      expect(previewText).not.toContain('// Active file:');

      // Also attach real @git-diff and verify real unstaged diff appears
      await app.evalAsync(
        `
          const btns = Array.from(document.querySelectorAll('dc-ai-assistant-panel .dc-ai-context-add-group button'));
          const diffBtn = btns.find((b) => (b.textContent || '').includes('@git-diff'));
          if (!diffBtn) throw new Error('+ @git-diff button not found');
          diffBtn.click();
        `,
      );

      await app.waitFor(
        `
          const chips = Array.from(document.querySelectorAll('dc-ai-assistant-panel [data-testid="context-chip"]'));
          const diffChip = chips.find((el) => (el.textContent || '').toLowerCase().includes('diff'));
          if (!diffChip) return false;
          diffChip.querySelector('[data-testid="context-chip-inspect"]')?.click();
          return true;
        `,
        {},
        10_000,
      );

      const diffPreview = await app.waitFor<string | false>(
        `
          const preview = document.querySelector('dc-ai-assistant-panel [data-testid="context-chip-preview"]');
          if (!preview) return false;
          const txt = preview.textContent || '';
          return txt.includes('+export const E2E_CONTEXT_MARKER = 42;') ? txt : false;
        `,
        {},
        10_000,
      );
      expect(diffPreview).toContain('+export const E2E_CONTEXT_MARKER = 42;');

      // 3. Verify .dcaiignore blocks secrets/secret.txt via real Rust IPC
      const ignoredOutcome = await app.evalAsync<{ blocked: boolean; message: string }>(
        `
          try {
            await window.__TAURI_INTERNALS__.invoke('ai_resolve_mention', {
              workspaceRoot: args.ws,
              request: { kind: 'file', target: 'secrets/secret.txt' },
            });
            return { blocked: false, message: 'unexpectedly allowed' };
          } catch (err) {
            return { blocked: true, message: String(err) };
          }
        `,
        { ws: fixture.rootDir },
      );
      expect(ignoredOutcome.blocked).toBe(true);
      expect(ignoredOutcome.message).not.toContain('SUPER_SECRET_DO_NOT_LEAK_999');

      // 4. Open Active Rules inspector -> verify AGENTS.md + .cursor/rules/ts-strict.mdc (with glob)
      await app.evalAsync(
        `
          const btn = document.querySelector('dc-ai-assistant-panel [data-testid="chat-active-rules-btn"]');
          if (!btn) throw new Error('chat-active-rules-btn not found');
          btn.click();
        `,
      );

      const rulesText = await app.waitFor<string | false>(
        `
          const cards = Array.from(document.querySelectorAll('dc-ai-assistant-panel [data-testid="active-rule-item"]'));
          if (cards.length < 2) return false;
          const combined = cards.map((c) => c.textContent || '').join('\\n');
          if (!combined.includes('AGENTS.md') || !combined.includes('ts-strict.mdc')) return false;
          return combined;
        `,
        {},
        10_000,
      );
      expect(rulesText).toContain('AGENTS.md');
      expect(rulesText).toContain('ts-strict.mdc');
      expect(rulesText).toContain('**/*.ts');
      expect(rulesText).toContain('tok');

      // 5. Open Project Memory tab, create & save a memory note -> verify real file `.dc/memory/architecture-note.md` on disk
      await app.evalAsync(
        `
          const btn = document.querySelector('dc-ai-assistant-panel [data-testid="chat-memory-btn"]');
          if (!btn) throw new Error('chat-memory-btn not found');
          btn.click();
        `,
      );

      await app.waitFor(
        `return !!document.querySelector('dc-ai-assistant-panel [data-testid="memory-new-btn"]');`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          document.querySelector('dc-ai-assistant-panel [data-testid="memory-new-btn"]').click();
        `,
      );

      await app.waitFor(
        `return !!document.querySelector('dc-ai-assistant-panel [data-testid="memory-title-input"]');`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          const titleEl = document.querySelector('dc-ai-assistant-panel [data-testid="memory-title-input"]');
          const contentEl = document.querySelector('dc-ai-assistant-panel [data-testid="memory-content-input"]');
          if (!titleEl || !contentEl) throw new Error('Memory form inputs missing');
          titleEl.value = 'Architecture Note';
          titleEl.dispatchEvent(new Event('input', { bubbles: true }));
          contentEl.value = 'Always validate paths via resolve_confined_relative_path.';
          contentEl.dispatchEvent(new Event('input', { bubbles: true }));
        `,
      );

      await app.waitFor(
        `
          const saveBtn = document.querySelector('dc-ai-assistant-panel [data-testid="memory-save-btn"]');
          if (!saveBtn || saveBtn.disabled) return false;
          saveBtn.click();
          return true;
        `,
        {},
        10_000,
      );

      await app.waitFor(
        `
          const items = Array.from(document.querySelectorAll('dc-ai-assistant-panel [data-testid="memory-note-item"]'));
          return items.some((el) => (el.textContent || '').includes('Architecture Note'));
        `,
        {},
        10_000,
      );

      const expectedMemoryFile = path.join(
        fixture.rootDir,
        '.dc',
        'memory',
        'architecture-note.md',
      );
      expect(fs.existsSync(expectedMemoryFile)).toBe(true);
      const diskMemory = fs.readFileSync(expectedMemoryFile, 'utf8');
      expect(diskMemory).toContain('Architecture Note');
      expect(diskMemory).toContain('resolve_confined_relative_path');

      // 6. Persist a real chat session via Rust SQLite store, close app, relaunch with SAME configDir, and verify reload + FTS5 search!
      const nowMs = Date.now();
      await app.evalAsync(
        `
          await window.__TAURI_INTERNALS__.invoke('ai_chat_save_session', {
            workspaceRoot: args.ws,
            session: {
              id: 'e2e-persisted-chat-016',
              title: 'Prompt 016 Restart Persistence',
              workspaceRoot: args.ws,
              providerId: 'anthropic-claude',
              model: 'claude-sonnet-4-6',
              createdAtMs: args.nowMs,
              updatedAtMs: args.nowMs,
              messages: [
                {
                  id: 'm1',
                  role: 'user',
                  content: 'Verify E2E_PERSISTED_CHAT_MARKER_016 survives desktop restart',
                  timestamp: '2026-12-09T01:00:00Z',
                  blocks: [],
                },
                {
                  id: 'm2',
                  role: 'assistant',
                  content: 'Confirmed: SQLite WAL chat history persists across restarts.',
                  timestamp: '2026-12-09T01:00:01Z',
                  blocks: [],
                },
              ],
            },
          });
        `,
        { ws: fixture.rootDir, nowMs },
      );

      await app.close();
      app = null;

      // Relaunch REAL Tauri desktop app against the SAME sharedConfigDir & workspaceRoot
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: true,
        configDir: sharedConfigDir,
      });

      await app.waitFor(
        `
          if (document.querySelector('dc-ai-assistant-panel [data-testid="chat-history-toggle"]')) {
            return true;
          }
          const btn = document.querySelector('dc-workbench-right-stripe button[aria-label="AI Assistant"]');
          if (btn && btn.getAttribute('aria-pressed') !== 'true') {
            btn.click();
          }
          return false;
        `,
        {},
        15_000,
      );

      // Wait for persisted session to hydrate after restart (History count >= 1)
      await app.waitFor(
        `
          const btn = document.querySelector('dc-ai-assistant-panel [data-testid="chat-history-toggle"]');
          return !!btn && /History \\([1-9]/.test(btn.textContent || '');
        `,
        {},
        15_000,
      );

      // Open Chat History drawer and search via SQLite FTS5
      await app.evalAsync(
        `
          document.querySelector('dc-ai-assistant-panel [data-testid="chat-history-toggle"]').click();
        `,
      );

      await app.waitFor(
        `return !!document.querySelector('dc-ai-assistant-panel [data-testid="chat-history-search-input"]');`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          const input = document.querySelector('dc-ai-assistant-panel [data-testid="chat-history-search-input"]');
          input.value = 'E2E_PERSISTED_CHAT_MARKER_016';
          input.dispatchEvent(new Event('input', { bubbles: true }));
        `,
      );

      const historyDrawerText = await app.waitFor<string | false>(
        `
          const drawer = document.querySelector('dc-ai-assistant-panel [data-testid="chat-history-drawer"]');
          if (!drawer) return false;
          const txt = drawer.textContent || '';
          return txt.includes('Prompt 016 Restart Persistence') ? txt : false;
        `,
        {},
        10_000,
      );
      expect(historyDrawerText).toContain('Prompt 016 Restart Persistence');
      expect(historyDrawerText).toContain('E2E_PERSISTED_CHAT_MARKER_016');
    } finally {
      if (app) {
        await app.close();
      }
      removeDirBestEffort(sharedConfigDir);
      fixture.cleanup();
    }
  });
});
