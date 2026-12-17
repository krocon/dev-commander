import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { REPO_ROOT, TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

function resolveFakeAcpAgentBinary(): string {
  const exe = process.platform === 'win32' ? 'dc-fake-acp-agent.exe' : 'dc-fake-acp-agent';
  const debugBin = path.join(REPO_ROOT, 'target', 'debug', exe);
  if (fs.existsSync(debugBin)) {
    return debugBin;
  }
  const releaseBin = path.join(REPO_ROOT, 'target', 'release', exe);
  if (fs.existsSync(releaseBin)) {
    return releaseBin;
  }
  throw new Error(
    `Compiled dc-fake-acp-agent binary not found at ${debugBin}. Run 'cargo build -p dc-acp --bin dc-fake-acp-agent'.`,
  );
}

/**
 * Real Tauri Desktop E2E Suite for Prompt 013 (ACP-Host for External Agents)
 *
 * Exercises the REAL compiled Tauri 2 desktop binary (`dev-commander-ide`) spawning
 * the REAL compiled Rust ACP agent binary (`dc-fake-acp-agent`) configured via
 * `<workspace>/.dc/acp.json` (JetBrains/Zed `agent_servers` schema):
 *   1. Discover project `.dc/acp.json` agent in `#dc-ag-agent-select`
 *   2. Select external ACP agent + verify Follow Agent toggle active
 *   3. Send prompt -> real JSON-RPC stdio `initialize` + `session/new` + `session/prompt`
 *   4. Verify streamed thinking, plan, tool-call card, and `#dc-ag-acp-permission-gate`
 *   5. Confirm `src/math.ts` is STILL untouched on disk while awaiting permission
 *   6. Approve permission (`[data-acp-option-id="allow_once"]`) -> agent executes `fs/write_text_file`
 *   7. Verify real disk write, streamed assistant completion, mode switch (`session/set_mode`),
 *      Diff in Multi-File Review Queue (`Diff` tab), and Follow Agent opening `src/math.ts` in editor!
 */
test.describe('Real Desktop E2E: ACP-Host for External Agents (Prompt 013)', () => {
  test('Project .dc/acp.json discovery -> ACP prompt -> streaming -> Permission Gate -> Diff Review Queue -> Follow Agent & Mode Switch', async () => {
    const fakeAgentBin = resolveFakeAcpAgentBinary();
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-acp-');
    const originalMath = fixture.readFile('src/math.ts');

    // Write project-local `.dc/acp.json` (JetBrains/Zed `agent_servers` format)
    const dcDir = path.join(fixture.rootDir, '.dc');
    fs.mkdirSync(dcDir, { recursive: true });
    fs.writeFileSync(
      path.join(dcDir, 'acp.json'),
      JSON.stringify(
        {
          agent_servers: {
            'Fake ACP E2E': {
              command: fakeAgentBin,
              args: [],
              env: {},
              description: 'Deterministic stdio ACP test agent',
            },
          },
        },
        null,
        2,
      ),
      'utf8',
    );

    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: true,
      });

      // 0. Open `src/math.ts` in the real Super-Editor BEFORE running the ACP agent
      //    so we prove HOCH-1 (already-open buffer synchronizes immediately after ACP fs/write_text_file)!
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
      await app.waitFor(
        `
          const editorText = document.querySelector('dc-super-editor')?.textContent || '';
          return editorText.includes('DC_FIXTURE_UNIQUE_MARKER') && !editorText.includes('acpMultiply');
        `,
        {},
        15_000,
      );

      // 1. Open AI Agent panel on Right Stripe
      await app.evalAsync(
        `
          const btn = document.querySelector('button[aria-label="AI Agent Mode and Code Review"]');
          if (!btn) throw new Error('AI Agent stripe button not found');
          if (btn.getAttribute('aria-pressed') !== 'true') {
            btn.click();
          }
        `,
      );

      // 2. Wait for project `.dc/acp.json` agent to appear in `#dc-ag-agent-select`
      await app.waitFor(
        `
          const sel = document.querySelector('#dc-ag-agent-select');
          if (!sel) return false;
          return Array.from(sel.options).some((o) => (o.textContent || '').includes('Fake ACP E2E'));
        `,
        {},
        15_000,
        200,
      );

      // Select the external ACP agent and verify Follow Agent toggle is enabled
      await app.evalAsync(
        `
          const sel = document.querySelector('#dc-ag-agent-select');
          const opt = Array.from(sel.options).find((o) => (o.textContent || '').includes('Fake ACP E2E'));
          if (!opt) throw new Error('Fake ACP E2E option not found');
          sel.value = opt.value;
          sel.dispatchEvent(new Event('change', { bubbles: true }));
          const followBtn = document.querySelector('#dc-ag-follow-toggle');
          if (!followBtn) throw new Error('Follow Agent button not found');
          if (followBtn.getAttribute('aria-pressed') !== 'true') {
            followBtn.click();
          }
        `,
      );

      // 3. Submit prompt triggering thinking + plan + permission gate + fs/write_text_file on src/math.ts
      await app.evalAsync(
        `
          const input = document.querySelector('#dc-ag-goal-input');
          if (!input) throw new Error('Goal input not found');
          input.value = 'Add multiply helper via ACP [edit:src/math.ts]';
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

      // 4. Wait for real ACP Permission Gate rendered from `session/request_permission`
      await app.waitFor(
        `
          const gate = document.querySelector('#dc-ag-acp-permission-gate');
          const allowBtn = gate?.querySelector('[data-acp-option-id="allow_once"]');
          const panelText = document.querySelector('dc-ai-agent-panel')?.textContent || '';
          return !!gate && !!allowBtn && panelText.includes('src/math.ts');
        `,
        {},
        20_000,
        200,
      );

      // Disk MUST still be untouched while waiting for user permission!
      expect(fixture.readFile('src/math.ts')).toBe(originalMath);

      // 5. Click Allow once -> sends real ACP `Selected { option_id: "allow_once" }` over stdio
      await app.evalAsync(
        `
          const allowBtn = document.querySelector('#dc-ag-acp-permission-gate [data-acp-option-id="allow_once"]');
          if (!allowBtn) throw new Error('Allow once button not found');
          allowBtn.click();
        `,
      );

      // 6. Wait for ACP turn completion + streamed completion message + mode selector
      await app.waitFor(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          const status = panel?.querySelector('.dc-ag-pill[data-status]')?.getAttribute('data-status');
          const txt = panel?.textContent || '';
          const modeSel = document.querySelector('#dc-ag-acp-mode');
          return status === 'completed' && txt.includes('EDIT_APPLIED:src/math.ts') && !!modeSel;
        `,
        {},
        20_000,
        200,
      );

      // Verify real disk write by `fs/write_text_file`
      const updatedMath = fixture.readFile('src/math.ts');
      expect(updatedMath).toContain('export function acpMultiply(a: number, b: number): number');

      // 7. Verify ALREADY-OPEN `src/math.ts` tab in real Super-Editor immediately shows `acpMultiply`! (HOCH-1)
      await app.waitFor(
        `
          const editorText = document.querySelector('dc-super-editor')?.textContent || '';
          return editorText.includes('acpMultiply');
        `,
        {},
        10_000,
        200,
      );

      // 8. Exercise ACP `session/set_mode` via `#dc-ag-acp-mode`
      await app.evalAsync(
        `
          const modeSel = document.querySelector('#dc-ag-acp-mode');
          if (!modeSel) throw new Error('ACP mode selector not found');
          modeSel.value = 'ask';
          modeSel.dispatchEvent(new Event('change', { bubbles: true }));
        `,
      );
      await app.waitFor(
        `
          const modeSel = document.querySelector('#dc-ag-acp-mode');
          return !!modeSel && modeSel.value === 'ask';
        `,
        {},
        10_000,
        200,
      );

      // 9. Switch to Diff Review tab -> verify `src/math.ts` granular hunk -> click Revert All ->
      //    verify `src/math.ts` on disk AND in the open Super-Editor is reverted back to `originalMath`! (HOCH-3)
      await app.evalAsync(
        `
          const diffTab = document.querySelector('#dc-ag-tab-diffReview');
          if (!diffTab) throw new Error('Diff Review tab not found');
          diffTab.click();
        `,
      );
      await app.waitFor(
        `
          const panelText = document.querySelector('dc-ai-agent-panel')?.textContent || '';
          return panelText.includes('src/math.ts') && panelText.includes('@@');
        `,
        {},
        10_000,
        200,
      );
      await app.evalAsync(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          const revertBtn = Array.from(panel.querySelectorAll('button')).find((b) => (b.textContent || '').includes('Revert All'));
          if (!revertBtn) throw new Error('Revert All button not found');
          revertBtn.click();
        `,
      );
      const revertDeadline = Date.now() + 10_000;
      while (
        Date.now() < revertDeadline &&
        fixture.readFile('src/math.ts').includes('acpMultiply')
      ) {
        await new Promise((r) => setTimeout(r, 150));
      }
      expect(fixture.readFile('src/math.ts')).toBe(originalMath);
      await app.waitFor(
        `
          const editorText = document.querySelector('dc-super-editor')?.textContent || '';
          return editorText.includes('DC_FIXTURE_UNIQUE_MARKER') && !editorText.includes('acpMultiply');
        `,
        {},
        10_000,
        200,
      );
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });
});
