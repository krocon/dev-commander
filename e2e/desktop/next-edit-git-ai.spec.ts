import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

interface CapturedLlmHit {
  readonly method: string;
  readonly url: string;
  readonly rawBody: string;
}

function runGit(cwd: string, args: readonly string[]): void {
  execFileSync('git', ['-c', 'commit.gpgsign=false', ...args], {
    cwd,
    env: {
      ...process.env,
      GIT_AUTHOR_NAME: 'Dev Commander E2E',
      GIT_AUTHOR_EMAIL: 'e2e@dev-commander.local',
      GIT_COMMITTER_NAME: 'Dev Commander E2E',
      GIT_COMMITTER_EMAIL: 'e2e@dev-commander.local',
    },
    stdio: 'pipe',
  });
}

async function openGitBottomTool(app: DesktopAppSession): Promise<void> {
  await app.evalAsync(
    `
      if (!document.querySelector('dc-git-browser')) {
        const stripeBtn = Array.from(document.querySelectorAll('dc-workbench-left-stripe button, dc-workbench-bottom-dock button, .bottom-tabs button, [role="tab"]'))
          .find((el) => {
            const label = (el.getAttribute('aria-label') || el.textContent || '').trim();
            return label === 'Git' || label.startsWith('Git ');
          });
        if (stripeBtn) {
          stripeBtn.click();
        }
      }
    `,
  );
  // Also allow opening via keyboard/bottom dock tab if collapsed
  await app.waitFor(
    `
      if (document.querySelector('dc-git-browser')) return true;
      const panelBtn = document.querySelector('dc-workbench-status-bar button[aria-label="Toggle bottom tool window panel"]');
      if (panelBtn && panelBtn.getAttribute('aria-expanded') === 'false') {
        panelBtn.click();
      }
      const gitTab = Array.from(document.querySelectorAll('dc-workbench-bottom-dock button, dc-workbench-left-stripe button'))
        .find((el) => ((el.getAttribute('aria-label') || el.textContent || '').trim().toLowerCase() === 'git'));
      if (gitTab) gitTab.click();
      return !!document.querySelector('dc-git-browser');
    `,
    {},
    15_000,
  );
}

async function switchGitToCommitTab(app: DesktopAppSession): Promise<void> {
  await app.waitFor(
    `
      const changesTab = Array.from(document.querySelectorAll('dc-git-browser button[role="tab"]'))
        .find((el) => (el.textContent || '').includes('Changes'));
      if (!changesTab) return false;
      changesTab.click();
      return !!document.querySelector('dc-git-browser [data-testid="git-ai-commit-btn"]');
    `,
    {},
    15_000,
  );
  await app.evalAsync(
    `
      const refreshBtn = document.querySelector('dc-git-browser button[aria-label="Refresh Git repository"]');
      if (refreshBtn) refreshBtn.click();
    `,
  );
}

/**
 * Resets the persisted WebView code-completion settings (so prior tests do not leak `off` or
 * consent state, and no local Ollama model is found on the closed loopback port) and reloads.
 *
 * `location.reload()` only schedules the navigation: a plain `waitFor` right after it can still
 * match the outgoing document, and the next step then runs while the page is being torn down.
 * A marker on the outgoing `window` makes the wait deterministic - it only resolves once a fresh
 * document (marker gone) has mounted the workbench again.
 */
async function resetInlineCompletionSettingsAndReload(app: DesktopAppSession): Promise<void> {
  await app.evalAsync(
    `
      const key = 'dev-commander.ide-settings.v1';
      const raw = window.localStorage.getItem(key);
      const doc = raw ? JSON.parse(raw) : {};
      doc.codeCompletion = {
        ...(doc.codeCompletion || {}),
        inlineCompletionMode: 'localFullLine',
        localFimBaseUrl: 'http://127.0.0.1:1',
        cloudCompletionConsent: false,
        cloudOnboardingDismissed: false,
      };
      window.localStorage.setItem(key, JSON.stringify(doc));
      window.__dcE2eReloadPending = true;
      // Reload after this eval has reported back, so the driver never loses its own result.
      setTimeout(() => window.location.reload(), 50);
    `,
  );
  await app.waitFor(
    `
      return (
        window.__dcE2eReloadPending !== true &&
        !!document.querySelector('#dc-inline-completion-pill') &&
        !!document.querySelector('dc-project-explorer')
      );
    `,
    {},
    30_000,
  );
}

/**
 * Real Tauri Desktop E2E Suite for Prompt 017:
 * 1. Without a configured AI provider: AI Git buttons are honestly disabled with hint,
 *    and the statusbar Inline-Completion pill honestly displays `AI: No Model` and allows toggling `Off`.
 * 2. With a real loopback Fake-LLM provider:
 *    - Cloud Inline Completion is NOT silently enabled before explicit Opt-In; clicking Opt-In switches to `AI: Cloud`.
 *    - Clicking `AI Commit Message` in `<dc-git-browser>` calls the real loopback LLM with the real staged diff
 *      (respecting `.dcaiignore` and redacting secrets) and populates the real LLM commit message (zero static template!).
 */
test.describe('Real Desktop E2E: Prompt 017 Inline-Completion Onboarding & Real AI Git Commit Message', () => {
  test('1. Honest disabled AI Git buttons without provider + Statusbar Inline-Completion switcher', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p017-noai-');
    const cleanConfigDir = fs.realpathSync(
      fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-p017-noai-cfg-')),
    );

    // Stage a real file change in the temp git repo
    fixture.writeFile('src/math.ts', `${fixture.readFile('src/math.ts')}\nexport const NO_AI_TEST = 1;\n`);
    runGit(fixture.rootDir, ['add', 'src/math.ts']);

    // Explicitly write providers config with NO cloud credentials and Claude CLI disabled
    const noProvidersJson = JSON.stringify(
      [
        {
          id: 'claude-code-cli',
          kind: 'claudeCodeCli',
          label: 'Claude Code (CLI / Login)',
          model: 'claude-sonnet-5-5',
          baseUrl: 'https://claude.ai',
          apiKeyEnvVar: null,
          enabled: false,
        },
        {
          id: 'openai-gpt',
          kind: 'openAi',
          label: 'OpenAI (Unconfigured)',
          model: 'gpt-4.1-mini',
          baseUrl: 'https://api.openai.com/v1',
          apiKeyEnvVar: 'DC_E2E_MISSING_OPENAI_KEY_UNSET',
          enabled: true,
        },
      ],
      null,
      2,
    );

    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: true,
        configDir: cleanConfigDir,
        initialConfigFiles: { 'ai_providers.json': noProvidersJson },
      });

      // Reset persisted WebView settings so the test is hermetic across runs and
      // point localFimBaseUrl at a closed loopback port so host Ollama does not interfere.
      await resetInlineCompletionSettingsAndReload(app);

      // 1. Verify statusbar Inline-Completion pill reports honest No Model state and switches to Off
      const initialPill = await app.waitFor<{ text: string; state: string } | false>(
        `
          const pill = document.querySelector('#dc-inline-completion-pill');
          if (!pill) return false;
          const state = pill.getAttribute('data-state') || '';
          const text = (pill.textContent || '').trim();
          return text ? { text, state } : false;
        `,
        {},
        15_000,
      );
      expect(initialPill).toBeTruthy();
      expect(initialPill && initialPill.state).toBe('noModel');
      expect(initialPill && initialPill.text).toContain('AI: No Model');

      await app.evalAsync(
        `
          const pill = document.querySelector('#dc-inline-completion-pill');
          if (!pill) throw new Error('inline completion pill not found');
          pill.click();
        `,
      );
      await app.waitFor(
        `return !!document.querySelector('#dc-inline-completion-popover [data-testid="inline-mode-off-btn"]');`,
        {},
        10_000,
      );
      await app.evalAsync(
        `
          document.querySelector('#dc-inline-completion-popover [data-testid="inline-mode-off-btn"]')?.click();
        `,
      );
      const offPill = await app.waitFor<string | false>(
        `
          const pill = document.querySelector('#dc-inline-completion-pill');
          if (!pill) return false;
          return pill.getAttribute('data-state') === 'off' ? (pill.textContent || '').trim() : false;
        `,
        {},
        10_000,
      );
      expect(offPill).toContain('AI: Off');

      // Close popover before opening Git tool
      await app.evalAsync(
        `document.querySelector('#dc-inline-completion-popover .ic-pop-close')?.click();`,
      );

      // 2. Open Git Browser -> Commit tab -> assert AI buttons are honestly disabled with clear hint
      await openGitBottomTool(app);
      await switchGitToCommitTab(app);

      const disabledState = await app.waitFor<
        { commitDisabled: boolean; prDisabled: boolean; reviewDisabled: boolean; hint: string } | false
      >(
        `
          const commitBtn = document.querySelector('dc-git-browser [data-testid="git-ai-commit-btn"]');
          const prBtn = document.querySelector('dc-git-browser [data-testid="git-ai-pr-btn"]');
          const reviewBtn = document.querySelector('dc-git-browser [data-testid="git-ai-review-btn"]');
          const hint = document.querySelector('dc-git-browser [data-testid="git-ai-disabled-hint"]');
          if (!commitBtn || !prBtn || !reviewBtn || !hint) return false;
          return {
            commitDisabled: commitBtn.disabled,
            prDisabled: prBtn.disabled,
            reviewDisabled: reviewBtn.disabled,
            hint: (hint.textContent || '').trim(),
          };
        `,
        {},
        15_000,
      );
      expect(disabledState).toBeTruthy();
      expect(disabledState && disabledState.commitDisabled).toBe(true);
      expect(disabledState && disabledState.prDisabled).toBe(true);
      expect(disabledState && disabledState.reviewDisabled).toBe(true);
      expect(disabledState && disabledState.hint).toContain('Configure an AI provider in Settings');
    } finally {
      await app?.close();
      fixture.cleanup();
      fs.rmSync(cleanConfigDir, { recursive: true, force: true });
    }
  });

  test('2. Real AI Commit Message via loopback Fake-LLM (real staged diff, .dcaiignore, secret redaction, zero template) + Cloud Opt-In onboarding', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p017-live-');
    const configDir = fs.realpathSync(
      fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-p017-live-cfg-')),
    );

    // Seed Conventional Commit history so style detection infers Conventional Commits
    fixture.writeFile('.dcaiignore', 'secrets/**\n');
    runGit(fixture.rootDir, ['add', '.dcaiignore']);
    runGit(fixture.rootDir, ['commit', '-m', 'chore(ai): add dcaiignore rules']);

    fixture.writeFile(
      'src/math.ts',
      `${fixture.readFile('src/math.ts')}\nexport function subtract(a: number, b: number): number { return a - b; }\n`,
    );
    runGit(fixture.rootDir, ['add', 'src/math.ts']);
    runGit(fixture.rootDir, ['commit', '-m', 'feat(math): add subtract helper']);

    // Stage a new real change + a secret token + a .dcaiignore'd file
    fixture.writeFile(
      'src/math.ts',
      `${fixture.readFile('src/math.ts')}\nexport function multiplyE2e(a: number, b: number): number {\n  // token sk-proj-SHOULDNEVERLEAK9999999999999999\n  return a * b;\n}\n`,
    );
    fs.mkdirSync(path.join(fixture.rootDir, 'secrets'), { recursive: true });
    fixture.writeFile('secrets/private.env', 'SECRET_FILE_SHOULD_NOT_BE_SENT=12345\n');
    runGit(fixture.rootDir, ['add', 'src/math.ts', 'secrets/private.env']);

    const capturedHits: CapturedLlmHit[] = [];
    const expectedCommitMessage = 'feat(math): add multiplyE2e helper for desktop verification';

    const fakeOpenAiServer = http.createServer((req, res) => {
      const chunks: Buffer[] = [];
      req.on('data', (c: Buffer) => chunks.push(c));
      req.on('end', () => {
        const reqUrl = req.url ?? '';
        const method = req.method ?? 'GET';
        const rawBody = Buffer.concat(chunks).toString('utf8');
        capturedHits.push({ method, url: reqUrl, rawBody });

        if (method === 'GET' && reqUrl.includes('/models')) {
          const body = JSON.stringify({
            data: [{ id: 'gpt-4.1-mini', object: 'model' }],
          });
          res.writeHead(200, {
            'Content-Type': 'application/json',
            'Content-Length': Buffer.byteLength(body),
          });
          res.end(body);
          return;
        }

        if (method === 'POST' && reqUrl.includes('/responses')) {
          const body = JSON.stringify({
            id: 'resp-e2e-p017',
            object: 'response',
            model: 'gpt-4.1-mini',
            output_text: expectedCommitMessage,
            output: [
              {
                id: 'msg-e2e-p017',
                type: 'message',
                role: 'assistant',
                content: [{ type: 'output_text', text: expectedCommitMessage }],
              },
            ],
            usage: { input_tokens: 120, output_tokens: 12, total_tokens: 132 },
          });
          res.writeHead(200, {
            'Content-Type': 'application/json',
            'Content-Length': Buffer.byteLength(body),
          });
          res.end(body);
          return;
        }

        if (method === 'POST' && reqUrl.includes('/chat/completions')) {
          const body = JSON.stringify({
            id: 'chatcmpl-e2e-p017',
            object: 'chat.completion',
            model: 'gpt-4.1-mini',
            choices: [
              {
                index: 0,
                message: {
                  role: 'assistant',
                  content: expectedCommitMessage,
                },
                finish_reason: 'stop',
              },
            ],
            usage: { prompt_tokens: 120, completion_tokens: 12, total_tokens: 132 },
          });
          res.writeHead(200, {
            'Content-Type': 'application/json',
            'Content-Length': Buffer.byteLength(body),
          });
          res.end(body);
          return;
        }

        const errBody = JSON.stringify({ error: `unexpected ${method} ${reqUrl}` });
        res.writeHead(404, {
          'Content-Type': 'application/json',
          'Content-Length': Buffer.byteLength(errBody),
        });
        res.end(errBody);
      });
    });

    await new Promise<void>((resolve) =>
      fakeOpenAiServer.listen(0, '127.0.0.1', () => resolve()),
    );
    const addr = fakeOpenAiServer.address();
    const port = typeof addr === 'object' && addr ? addr.port : 0;
    const loopbackBaseUrl = `http://127.0.0.1:${port}/v1`;

    const providersJson = JSON.stringify(
      [
        {
          id: 'claude-code-cli',
          kind: 'claudeCodeCli',
          label: 'Claude Code (CLI / Login)',
          model: 'claude-sonnet-5-5',
          baseUrl: 'https://claude.ai',
          apiKeyEnvVar: null,
          enabled: false,
        },
        {
          id: 'openai-gpt',
          kind: 'openAi',
          label: 'OpenAI Loopback E2E',
          model: 'gpt-4.1-mini',
          baseUrl: loopbackBaseUrl,
          apiKeyEnvVar: 'DC_E2E_P017_KEY',
          enabled: true,
        },
      ],
      null,
      2,
    );

    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: true,
        configDir,
        initialConfigFiles: { 'ai_providers.json': providersJson },
        extraEnv: { DC_E2E_P017_KEY: 'sk-e2e-p017-loopback-key' },
      });

      // Reset persisted WebView settings so prior tests do not leak `off` or consent state,
      // and point localFimBaseUrl at a closed loopback port so no local Ollama model is found.
      await resetInlineCompletionSettingsAndReload(app);

      // 1. Verify Cloud Completion is NOT silently enabled; explicit Opt-In card appears inside popover
      await app.waitFor(
        `
          const pill = document.querySelector('#dc-inline-completion-pill');
          return !!pill && pill.getAttribute('data-state') !== 'cloud';
        `,
        {},
        15_000,
      );
      await app.evalAsync(`document.querySelector('#dc-inline-completion-pill')?.click();`);

      const onboardingVisible = await app.waitFor<boolean>(
        `
          const card = document.querySelector('#dc-inline-completion-popover [data-testid="cloud-completion-onboarding"]');
          return !!card && (card.textContent || '').includes('never enabled automatically');
        `,
        {},
        15_000,
      );
      expect(onboardingVisible).toBe(true);

      // Explicitly opt in -> pill transitions to AI: Cloud
      await app.evalAsync(`document.querySelector('#dc-inline-cloud-optin-btn')?.click();`);
      const cloudPill = await app.waitFor<string | false>(
        `
          const pill = document.querySelector('#dc-inline-completion-pill');
          return pill && pill.getAttribute('data-state') === 'cloud'
            ? (pill.textContent || '').trim()
            : false;
        `,
        {},
        15_000,
      );
      expect(cloudPill).toContain('AI: Cloud');
      await app.evalAsync(
        `document.querySelector('#dc-inline-completion-popover .ic-pop-close')?.click();`,
      );

      // 2. Open Git Browser -> Commit tab -> click real AI Commit Message button
      await openGitBottomTool(app);
      await switchGitToCommitTab(app);

      await app.waitFor(
        `
          const btn = document.querySelector('dc-git-browser [data-testid="git-ai-commit-btn"]');
          return !!btn && !btn.disabled;
        `,
        {},
        15_000,
      );

      await app.evalAsync(
        `
          const btn = document.querySelector('dc-git-browser [data-testid="git-ai-commit-btn"]');
          if (!btn) throw new Error('git-ai-commit-btn not found');
          btn.click();
        `,
      );

      // Wait for real LLM commit message to populate the commit textarea
      const populatedMsg = await app.waitFor<string | false>(
        `
          const banner = document.querySelector('dc-git-browser .dc-gb-banner.error');
          if (banner && (banner.textContent || '').trim()) {
            return 'ERROR_BANNER: ' + banner.textContent.trim();
          }
          const ta = document.querySelector('dc-git-browser .dc-gb-textarea');
          if (!ta) return false;
          const val = ta.value || '';
          return val.includes('multiplyE2e') ? val : false;
        `,
        {},
        20_000,
      );

      expect(populatedMsg).toBe(expectedCommitMessage);
      expect(populatedMsg).not.toMatch(/update \d+ files/i);

      // Assert the loopback Fake-LLM actually received the real staged diff,
      // filtered out `.dcaiignore`d `secrets/private.env`, and redacted the API token!
      const chatHit = capturedHits.find(
        (h) =>
          h.method === 'POST' &&
          (h.url.includes('/responses') || h.url.includes('/chat/completions')),
      );
      expect(chatHit).toBeTruthy();
      expect(chatHit?.rawBody).toContain('multiplyE2e');
      expect(chatHit?.rawBody).toContain('Conventional Commits');
      expect(chatHit?.rawBody).not.toContain('SECRET_FILE_SHOULD_NOT_BE_SENT');
      expect(chatHit?.rawBody).not.toContain('SHOULDNEVERLEAK9999999999999999');
    } finally {
      await app?.close();
      await new Promise<void>((resolve) => fakeOpenAiServer.close(() => resolve()));
      fixture.cleanup();
      fs.rmSync(configDir, { recursive: true, force: true });
    }
  });
});
