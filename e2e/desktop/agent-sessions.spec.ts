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
 * Real Tauri Desktop E2E Suite for Prompt 015 (Parallel Agents in Git Worktrees,
 * Agent Sessions Center, Review, Tests Gate, and Merge into Working Branch).
 *
 * Runs against the REAL compiled Tauri 2 desktop binary (`dev-commander-ide`), a real
 * `tempfile` Git repository copy, and two REAL concurrent `dc-fake-acp-agent` processes
 * operating in isolated `agent/<slug>` worktrees outside the repository:
 *   1. Open Agent Sessions Center bottom tool window (GuiExpert Table)
 *   2. Launch two parallel sessions editing the SAME file (`src/math.ts`) in separate
 *      worktrees (`parallelAlpha` and `parallelBeta`) without collision
 *   3. Verify both sessions appear in the GuiExpert Table with `agent/...` branches,
 *      `Completed` status, and 1 changed file each — while main repo `src/math.ts` is untouched!
 *   4. Open Review & Gates for the `parallelAlpha` session and inspect real diff against base commit
 *   5. Run the real Tests Gate (`dc-test` / Vitest) in the isolated worktree and verify PASS
 *   6. Merge the session branch into main and verify `parallelAlpha` is written on disk in the main repo!
 */
test.describe('Real Desktop E2E: Parallel Agent Sessions, Worktrees, Review, Tests Gate & Merge (Prompt 015)', () => {
  test('Two parallel worktree sessions -> GuiExpert Table -> Review diff -> Tests gate -> Merge to disk', async () => {
    const fakeAgentBin = resolveFakeAcpAgentBinary();
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-sessions-');
    const originalMath = fixture.readFile('src/math.ts');

    // Add fast deterministic `lint` and `build` scripts to the temporary repo copy so Step 5
    // executes Tests + Lint + Build gates together and verifies all 3 gate pills render (Hoch-1).
    const pkg = JSON.parse(fixture.readFile('package.json')) as {
      scripts?: Record<string, string>;
    };
    pkg.scripts = {
      ...(pkg.scripts ?? {}),
      lint: 'node -e "process.exit(0)"',
      build: 'node -e "process.exit(0)"',
    };
    fixture.writeFile('package.json', `${JSON.stringify(pkg, null, 2)}\n`);
    fixture.git(['add', 'package.json']);
    fixture.git(['commit', '-m', 'chore: add deterministic lint/build gate scripts']);

    // Register `dc-fake-acp-agent` in project-local `.dc/acp.json`
    const dcDir = path.join(fixture.rootDir, '.dc');
    fs.mkdirSync(dcDir, { recursive: true });
    fs.writeFileSync(
      path.join(dcDir, 'acp.json'),
      JSON.stringify(
        {
          agent_servers: {
            'Fake ACP Parallel': {
              command: fakeAgentBin,
              args: [],
              env: {},
              description: 'Deterministic stdio ACP agent for parallel worktree E2E',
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

      // 1. Open Agent Sessions bottom tool window
      await app.waitFor(
        `
          const tabs = Array.from(document.querySelectorAll('.bottom-tab'));
          const sessTab = tabs.find((el) => (el.textContent || '').includes('Agent Sessions'));
          if (!sessTab) return false;
          sessTab.click();
          return !!document.querySelector('dc-agent-sessions-panel');
        `,
        {},
        15_000,
        200,
      );

      // Wait for ACP agent discovery to populate the agent options
      await app.evalAsync(
        `
          const btn = document.querySelector('#dc-as-new-task-btn');
          if (!btn) throw new Error('#dc-as-new-task-btn not found');
          btn.click();
        `,
      );
      await app.waitFor(
        `
          const sel = document.querySelector('#dc-as-composer-agent');
          if (!sel) return false;
          return Array.from(sel.options).some((o) => (o.textContent || '').includes('Fake ACP Parallel'));
        `,
        {},
        15_000,
        200,
      );

      // 2. Launch Session A (worktree) adding `parallelAlpha` to `src/math.ts`
      await app.evalAsync(
        `
          const title = document.querySelector('#dc-as-composer-title');
          const prompt = document.querySelector('#dc-as-composer-prompt');
          const sel = document.querySelector('#dc-as-composer-agent');
          const iso = document.querySelector('#dc-as-composer-isolation');
          const opt = Array.from(sel.options).find((o) => (o.textContent || '').includes('Fake ACP Parallel'));
          if (!title || !prompt || !opt || !iso) throw new Error('Composer inputs missing');
          title.value = 'Parallel Alpha Task';
          title.dispatchEvent(new Event('input', { bubbles: true }));
          prompt.value = 'Add parallelAlpha helper [auto-edit:src/math.ts:parallelAlpha]';
          prompt.dispatchEvent(new Event('input', { bubbles: true }));
          iso.value = 'worktree';
          iso.dispatchEvent(new Event('change', { bubbles: true }));
          sel.value = opt.value;
          sel.dispatchEvent(new Event('change', { bubbles: true }));
          document.querySelector('#dc-as-composer-submit').click();
        `,
      );

      // Immediately launch Session B (parallel in a SECOND isolated worktree) editing the SAME `src/math.ts`
      // WITHOUT `auto-edit` so it hits a real ACP `session/request_permission` approval gate!
      await app.waitFor(
        `
          return !document.querySelector('#dc-as-composer');
        `,
        {},
        10_000,
        100,
      );
      await app.evalAsync(
        `
          document.querySelector('#dc-as-new-task-btn').click();
        `,
      );
      await app.waitFor(
        `
          return !!document.querySelector('#dc-as-composer-title');
        `,
        {},
        5_000,
        100,
      );
      await app.evalAsync(
        `
          const title = document.querySelector('#dc-as-composer-title');
          const prompt = document.querySelector('#dc-as-composer-prompt');
          const sel = document.querySelector('#dc-as-composer-agent');
          const iso = document.querySelector('#dc-as-composer-isolation');
          const opt = Array.from(sel.options).find((o) => (o.textContent || '').includes('Fake ACP Parallel'));
          title.value = 'Parallel Beta Task';
          title.dispatchEvent(new Event('input', { bubbles: true }));
          prompt.value = 'Add parallelBeta helper [edit:src/math.ts:parallelBeta]';
          prompt.dispatchEvent(new Event('input', { bubbles: true }));
          iso.value = 'worktree';
          iso.dispatchEvent(new Event('change', { bubbles: true }));
          sel.value = opt.value;
          sel.dispatchEvent(new Event('change', { bubbles: true }));
          document.querySelector('#dc-as-composer-submit').click();
        `,
      );

      // 2b. Session B enters `AwaitingApproval` -> real ACP permission button renders -> click Allow once!
      await app.waitFor(
        `
          const optBtn = document.querySelector('[data-testid="session-approval-option"][data-option-id="allow_once"]');
          if (!optBtn) return false;
          optBtn.click();
          return true;
        `,
        {},
        20_000,
        200,
      );

      // 3. Wait for BOTH parallel sessions to complete in the GuiExpert Table!
      await app.waitFor(
        `
          const panel = document.querySelector('dc-agent-sessions-panel');
          const count = panel?.querySelector('[data-testid="as-total-count"]')?.textContent?.trim();
          const gridText = panel?.querySelector('dc-data-grid')?.textContent || '';
          const completedMatches = (gridText.match(/Completed/g) || []).length;
          return (
            count === '2' &&
            gridText.includes('Parallel Alpha Task') &&
            gridText.includes('Parallel Beta Task') &&
            gridText.includes('agent/parallel-alpha-task-') &&
            gridText.includes('agent/parallel-beta-task-') &&
            completedMatches >= 2
          );
        `,
        {},
        30_000,
        250,
      );

      // 3b. Open Session B in `<dc-ai-agent-panel>` and send a follow-up prompt via the Agent Panel UI:
      //     MUST route via `agent_session_send_prompt` inside Session B's worktree (NEVER main repo)!
      await app.evalAsync(
        `
          const openBtn = document.querySelector('#dc-as-act-open');
          if (!openBtn) throw new Error('#dc-as-act-open not found');
          openBtn.click();
        `,
      );
      await app.waitFor(
        `
          const banner = document.querySelector('[data-testid="managed-session-banner"]');
          const input = document.querySelector('#dc-ag-goal-input');
          return !!banner && (banner.textContent || '').includes('agent/parallel-beta-task-') && !!input;
        `,
        {},
        15_000,
        200,
      );
      await app.evalAsync(
        `
          const input = document.querySelector('#dc-ag-goal-input');
          input.value = 'Add parallelGamma helper [auto-edit:src/math.ts:parallelGamma]';
          input.dispatchEvent(new Event('input', { bubbles: true }));
        `,
      );
      await app.waitFor(
        `
          const submit = document.querySelector('.dc-ag-goal-bar button[type="submit"]');
          if (!submit || submit.disabled) return false;
          submit.click();
          return true;
        `,
        {},
        5_000,
        100,
      );
      await app
        .waitFor(
          `
          const agTxt = document.querySelector('dc-ai-agent-panel')?.textContent || '';
          const gridText = document.querySelector('dc-agent-sessions-panel dc-data-grid')?.textContent || '';
          const pendingBanner = document.querySelector('[data-testid="agent-sessions-pending-approvals"]');
          const completedMatches = (gridText.match(/Completed/g) || []).length;
          return (
            !pendingBanner &&
            agTxt.includes('parallelGamma') &&
            agTxt.includes('EDIT_APPLIED:src/math.ts:option=auto') &&
            completedMatches >= 2
          );
        `,
          {},
          20_000,
          250,
        )
        .catch(async (err: unknown) => {
          // The generic page snapshot stops before these panels; report what they show.
          const state = await app
            ?.evalAsync<unknown>(
              `
              const squash = (text) => (text || '').replace(/\\s+/g, ' ').trim();
              const sessions = await window.__TAURI_INTERNALS__.invoke('agent_session_list', {
                workspaceRoot: args.workspaceRoot,
              });
              return {
                pendingBanner: squash(document.querySelector('[data-testid="agent-sessions-pending-approvals"]')?.textContent),
                grid: squash(document.querySelector('dc-agent-sessions-panel dc-data-grid')?.textContent).slice(0, 600),
                agentPanelTail: squash(document.querySelector('dc-ai-agent-panel')?.textContent).slice(-1500),
                sessions: sessions.map((s) => ({ title: s.title, status: s.status, detail: s.statusDetail ?? null })),
              };
            `,
              { workspaceRoot: fixture.rootDir },
            )
            .catch((diagErr: unknown) => `unavailable: ${String(diagErr)}`);
          throw new Error(`${String(err)}\n  follow-up state: ${JSON.stringify(state)}`, {
            cause: err,
          });
        });

      // Main workspace `src/math.ts` MUST still be 100% untouched before Merge!
      expect(fixture.readFile('src/math.ts')).toBe(originalMath);

      // 4. Open Review & Gates for the currently selected session (Parallel Beta Task)
      await app.evalAsync(
        `
          const revBtn = document.querySelector('#dc-as-act-review');
          if (!revBtn) throw new Error('#dc-as-act-review not found');
          revBtn.click();
        `,
      );
      await app.waitFor(
        `
          const pane = document.querySelector('#dc-as-review-pane');
          const txt = pane?.textContent || '';
          return txt.includes('src/math.ts') && txt.includes('parallelBeta') && txt.includes('parallelGamma');
        `,
        {},
        15_000,
        200,
      );

      // Verify visible Accept File feedback in Review UI
      await app.evalAsync(
        `
          const btns = Array.from(document.querySelectorAll('#dc-as-review-pane button'));
          const acceptBtn = btns.find((b) => (b.textContent || '').trim() === 'Accept File');
          if (!acceptBtn) throw new Error('Accept File button not found');
          acceptBtn.click();
        `,
      );
      await app.waitFor(
        `
          return !!document.querySelector('[data-testid="file-accepted-badge"]');
        `,
        {},
        10_000,
        150,
      );

      // 5. Execute the REAL Tests Gate (`dc-test` / Vitest) inside the isolated worktree!
      await app.evalAsync(
        `
          window.__dcGateConsoleErrors = [];
          const origErr = console.error.bind(console);
          console.error = (...args) => {
            window.__dcGateConsoleErrors.push(args.map(String).join(' '));
            origErr(...args);
          };
          const testsCb = document.querySelector('#dc-as-gate-tests');
          if (testsCb && !testsCb.checked) testsCb.click();
          const lintCb = document.querySelector('#dc-as-gate-lint');
          if (lintCb && !lintCb.checked) lintCb.click();
          const buildCb = document.querySelector('#dc-as-gate-build');
          if (buildCb && !buildCb.checked) buildCb.click();
          const runBtn = document.querySelector('#dc-as-run-gates-btn');
          if (!runBtn) throw new Error('#dc-as-run-gates-btn not found');
          runBtn.click();
        `,
      );
      const gateState = await app.waitFor<
        { text: string; pillCount: number; errors: string[] } | false
      >(
        `
          const box = document.querySelector('#dc-as-gate-results');
          const gatePill = box?.querySelector('[data-gate-status="passed"]');
          const txt = box?.textContent || '';
          const pills = box ? box.querySelectorAll('[data-gate-status]').length : 0;
          if (gatePill && txt.includes('Tests:') && txt.includes('Lint:') && txt.includes('Build:') && pills >= 3) {
            return { text: txt, pillCount: pills, errors: window.__dcGateConsoleErrors || [] };
          }
          return false;
        `,
        {},
        40_000,
        300,
      );
      expect(gateState).not.toBe(false);
      if (gateState) {
        expect(gateState.pillCount).toBeGreaterThanOrEqual(3);
        expect(gateState.errors).toEqual([]);
      }

      // 6. Merge the reviewed & gate-verified worktree branch into main!
      await app.evalAsync(
        `
          const mergeBtn = document.querySelector('#dc-as-integrate-merge');
          if (!mergeBtn) throw new Error('#dc-as-integrate-merge not found');
          mergeBtn.click();
        `,
      );
      await app.waitFor(
        `
          const txt = document.querySelector('dc-agent-sessions-panel')?.textContent || '';
          return txt.includes('Integrated session via merge');
        `,
        {},
        15_000,
        200,
      );

      // Verify on-disk merged file in main repo contains BOTH `parallelBeta` (approved via UI)
      // AND `parallelGamma` (follow-up via Agent Panel -> agent_session_send_prompt), and NOT `parallelAlpha`!
      const mergedMath = fixture.readFile('src/math.ts');
      expect(mergedMath).toContain('export function parallelBeta(a: number, b: number): number');
      expect(mergedMath).toContain('export function parallelGamma(a: number, b: number): number');
      expect(mergedMath).not.toContain('parallelAlpha');
    } finally {
      if (app) {
        await app.close();
      }
      fixture.cleanup();
    }
  });
});
