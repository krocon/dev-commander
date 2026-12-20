import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { expect, test } from '@playwright/test';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { createTempFixtureWorkspace, removeDirBestEffort } from './fixture-workspace';
import {
  MENU_HELPERS,
  READ_BUFFERS,
  clickGitHostingEntry,
  openGitSubmenu,
  waitForGitEntry,
} from './git-menu-driver';

/**
 * Paket C - Real Tauri Desktop E2E for:
 * 1. In-IDE Pull Request creation against an in-test Node loopback HTTP server (GHES REST API)
 *    with isolated test secret store (`DC_DESKTOP_E2E_SECRET_STORE_FILE`), draft mode, confirmation
 *    link recorded in `DC_DESKTOP_E2E_OPENED_URLS_FILE`, and zero token leakage.
 * 2. Fallback to system browser URL when no connected hosting account matches the remote host.
 * 3. Localized legacy Git modal (`Merge...` in DE with genuine umlauts) saving dirty editor
 *    buffers to disk BEFORE running `git merge`.
 */

const TEST_TOKEN = 'ghp_PaketCPrDesktopE2eToken9988776655';
const TEST_USER = 'e2e-octo';
const TEST_REPO = 'sample-workspace';

const git = (cwd: string, args: string[]): string =>
  execFileSync('git', args, { cwd, encoding: 'utf8' }).trim();

function readBody(req: http.IncomingMessage): Promise<string> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = [];
    req.on('data', (chunk: Buffer) => chunks.push(chunk));
    req.on('end', () => resolve(Buffer.concat(chunks).toString('utf8')));
    req.on('error', reject);
  });
}

interface RecordedPrRequest {
  readonly path: string;
  readonly authorization: string | undefined;
  readonly body: Record<string, unknown>;
}

interface LoopbackPrServer {
  readonly baseUrl: string;
  readonly port: number;
  readonly prRequests: RecordedPrRequest[];
  close(): Promise<void>;
}

async function startLoopbackGhesPrServer(): Promise<LoopbackPrServer> {
  const prRequests: RecordedPrRequest[] = [];
  let port = 0;

  const isAuthorized = (req: http.IncomingMessage): boolean =>
    req.headers.authorization === `Bearer ${TEST_TOKEN}` ||
    req.headers.authorization === `token ${TEST_TOKEN}`;

  const server = http.createServer(async (req, res) => {
    try {
      const url = new URL(req.url ?? '/', `http://127.0.0.1:${port}`);
      if (req.method === 'GET' && url.pathname === '/api/v3/user') {
        if (!isAuthorized(req)) {
          res.writeHead(401, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ message: 'Bad credentials' }));
          return;
        }
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ login: TEST_USER, name: 'Paket C E2E' }));
        return;
      }

      if (
        req.method === 'POST' &&
        url.pathname === `/api/v3/repos/${TEST_USER}/${TEST_REPO}/pulls`
      ) {
        const raw = await readBody(req);
        const parsed = JSON.parse(raw || '{}') as Record<string, unknown>;
        prRequests.push({
          path: url.pathname,
          authorization: req.headers.authorization,
          body: parsed,
        });
        if (!isAuthorized(req)) {
          res.writeHead(401, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ message: 'Bad credentials' }));
          return;
        }
        res.writeHead(201, { 'Content-Type': 'application/json' });
        res.end(
          JSON.stringify({
            number: 19,
            title: parsed['title'] ?? 'PR',
            html_url: `http://127.0.0.1:${port}/${TEST_USER}/${TEST_REPO}/pull/19`,
            draft: Boolean(parsed['draft']),
          }),
        );
        return;
      }

      res.writeHead(404, { 'Content-Type': 'application/json' });
      res.end(JSON.stringify({ message: `Not Found: ${url.pathname}` }));
    } catch (err) {
      res.writeHead(500, { 'Content-Type': 'text/plain' });
      res.end(String(err));
    }
  });

  await new Promise<void>((resolve) => {
    server.listen(0, '127.0.0.1', () => resolve());
  });
  const addr = server.address();
  if (!addr || typeof addr === 'string') {
    throw new Error('Failed to bind loopback PR server');
  }
  port = addr.port;
  return {
    baseUrl: `http://127.0.0.1:${port}`,
    port,
    prRequests,
    close: () => new Promise<void>((resolve) => server.close(() => resolve())),
  };
}

test.describe('Paket C - In-IDE PR/MR Creation & Legacy Git Modals Polishing (real desktop)', () => {
  test('connected account creates draft PR in-IDE -> opens link -> disconnected fallback opens browser -> German Merge saves dirty buffer', async () => {
    test.setTimeout(240_000);
    const scratch = fs.realpathSync.native(
      fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-paket-c-')),
    );
    const secretStoreFile = path.join(scratch, 'isolated-vcs-secrets.json');
    const openedUrlsFile = path.join(scratch, 'opened-urls.txt');
    const bareRemote = path.join(scratch, 'origin.git');
    const fixture = createTempFixtureWorkspace();
    const server = await startLoopbackGhesPrServer();

    const readOpenedUrls = (): string[] =>
      fs.existsSync(openedUrlsFile)
        ? fs
            .readFileSync(openedUrlsFile, 'utf8')
            .split(/\r?\n/)
            .map((line) => line.trim())
            .filter(Boolean)
        : [];

    let app: DesktopAppSession | null = null;
    try {
      // Prepare repo with a bare remote so upstream tracking refs exist, plus a feature branch & merge branch.
      git(scratch, ['init', '-q', '--bare', bareRemote]);
      fixture.git(['remote', 'add', 'origin', bareRemote]);
      fixture.git(['push', '-q', '-u', 'origin', 'main']);

      // Branch to merge later in step 3
      fixture.git(['checkout', '-q', '-b', 'feature/merge-target']);
      fixture.writeFile('MERGED_BY_PAKET_C.md', 'merged from feature/merge-target\n');
      fixture.git(['add', 'MERGED_BY_PAKET_C.md']);
      fixture.git(['commit', '-q', '-m', 'feat: merge target file']);

      // Active feature branch for PR creation
      fixture.git(['checkout', '-q', 'main']);
      fixture.git(['checkout', '-q', '-b', 'feat/in-ide-pr']);
      fixture.writeFile('PR_FEATURE.md', 'in-ide pr feature\n');
      fixture.git(['add', 'PR_FEATURE.md']);
      fixture.git(['commit', '-q', '-m', 'feat: add PR feature']);
      fixture.git(['push', '-q', '-u', 'origin', 'feat/in-ide-pr']);

      // Point `origin` URL to our loopback GHES server (keeping local refs/remotes/origin/* intact).
      fixture.git([
        'remote',
        'set-url',
        'origin',
        `${server.baseUrl}/${TEST_USER}/${TEST_REPO}.git`,
      ]);

      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        extraEnv: {
          DC_DESKTOP_E2E_SECRET_STORE_FILE: secretStoreFile,
          DC_DESKTOP_E2E_OPENED_URLS_FILE: openedUrlsFile,
        },
      });

      // Connect GHES token account through the real Rust IPC command (validates via GET /api/v3/user)
      const connected = await app.evalAsync<{ id: string; username: string }>(
        `
          return await window.__TAURI_INTERNALS__.invoke('git_hosting_add_token_account', {
            provider: 'githubEnterprise',
            serverUrl: args.serverUrl,
            token: args.token,
          });
        `,
        { serverUrl: server.baseUrl, token: TEST_TOKEN },
      );
      expect(connected.username).toBe(TEST_USER);

      const readmePath = path.join(fixture.rootDir, 'README.md');
      await waitForGitEntry(app, readmePath, 'GitHub', true);

      // ===== 1. Connected account -> In-IDE Create Pull Request dialog ==========================
      await openGitSubmenu(app, readmePath);
      await clickGitHostingEntry(app, 'GitHub', 'Create Pull Request...');

      await app.waitFor(
        `return !!document.querySelector('[data-testid="git-pr-create-dialog"]');`,
        {},
        15_000,
      );

      await app.evalAsync(
        `
          const title = document.querySelector('[data-testid="git-pr-title"]');
          title.value = 'feat: desktop loopback draft PR';
          title.dispatchEvent(new Event('input', { bubbles: true }));
          const desc = document.querySelector('[data-testid="git-pr-description"]');
          desc.value = 'Created directly inside Dev Commander Desktop E2E.';
          desc.dispatchEvent(new Event('input', { bubbles: true }));
          const draft = document.querySelector('[data-testid="git-pr-draft"]');
          draft.checked = true;
          draft.dispatchEvent(new Event('change', { bubbles: true }));
          document.querySelector('[data-testid="git-pr-submit"]').click();
        `,
      );

      await app.waitFor(
        `return (document.querySelector('[data-testid="git-pr-created-heading"]')?.textContent || '').includes('#19');`,
        {},
        15_000,
      );

      expect(server.prRequests).toHaveLength(1);
      expect(server.prRequests[0].authorization).toBe(`Bearer ${TEST_TOKEN}`);
      expect(server.prRequests[0].body).toEqual({
        title: 'feat: desktop loopback draft PR',
        body: 'Created directly inside Dev Commander Desktop E2E.',
        head: 'feat/in-ide-pr',
        base: 'main',
        draft: true,
      });

      // Click the created PR URL button -> recorded in DC_DESKTOP_E2E_OPENED_URLS_FILE
      await app.evalAsync(`document.querySelector('[data-testid="git-pr-created-link"]').click();`);
      await expect
        .poll(readOpenedUrls, { timeout: 10_000 })
        .toEqual([`${server.baseUrl}/${TEST_USER}/${TEST_REPO}/pull/19`]);

      // Close confirmation dialog and assert zero token leakage anywhere in DOM or config metadata
      await app.evalAsync(
        `document.querySelector('[data-testid="git-pr-created-close"]').click();`,
      );
      await app.waitFor(
        `return !document.querySelector('[data-testid="git-pr-create-dialog"]');`,
        {},
        10_000,
      );
      const bodyText = await app.evalAsync<string>(`return document.body.innerText || '';`);
      expect(bodyText).not.toContain(TEST_TOKEN);
      const accountsMetaPath = path.join(app.configDir, 'vcs-accounts.json');
      if (fs.existsSync(accountsMetaPath)) {
        expect(fs.readFileSync(accountsMetaPath, 'utf8')).not.toContain(TEST_TOKEN);
      }

      // ===== 2. No matching account -> clean browser URL fallback ==============================
      await app.evalAsync(
        `await window.__TAURI_INTERNALS__.invoke('git_hosting_remove_account', { accountId: args.id });`,
        { id: connected.id },
      );
      fixture.git([
        'remote',
        'set-url',
        'origin',
        `https://github.com/${TEST_USER}/${TEST_REPO}.git`,
      ]);
      await waitForGitEntry(app, readmePath, 'GitHub', true);
      await openGitSubmenu(app, readmePath);
      await clickGitHostingEntry(app, 'GitHub', 'Create Pull Request...');

      await expect
        .poll(readOpenedUrls, { timeout: 15_000 })
        .toEqual([
          `${server.baseUrl}/${TEST_USER}/${TEST_REPO}/pull/19`,
          `https://github.com/${TEST_USER}/${TEST_REPO}/compare/feat/in-ide-pr?expand=1`,
        ]);
      expect(
        await app.evalAsync<boolean>(
          `return !!document.querySelector('[data-testid="git-pr-create-dialog"]');`,
        ),
      ).toBe(false);

      // ===== 3. Localized legacy Merge modal (DE) + dirty-buffer save before Merge =============
      const srcPath = path.join(fixture.rootDir, 'src');
      const appTsPath = path.join(fixture.rootDir, 'src', 'app.ts');
      await app.waitFor(
        `
          ${MENU_HELPERS}
          if (findRow(args.appPath)) return true;
          const src = findRow(args.srcPath);
          if (src && src.getAttribute('aria-expanded') !== 'true') src.click();
          return false;
        `,
        { srcPath, appPath: appTsPath },
        15_000,
        250,
      );
      await app.evalAsync(
        `
          ${MENU_HELPERS}
          const row = findRow(args.appPath);
          row.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
          row.click();
        `,
        { appPath: appTsPath },
      );
      await app.waitFor(`${READ_BUFFERS} return !!bufferByPath('src/app.ts');`, {}, 15_000);

      const dirtyMarker = '// unsaved-before-legacy-merge-paket-c\n';
      await app.evalAsync(
        `
          ${READ_BUFFERS}
          const b = bufferByPath('src/app.ts');
          await invoke('editor_apply_edit', {
            bufferId: b.id,
            startByte: 0,
            endByte: 0,
            insertText: args.marker,
          });
        `,
        { marker: dirtyMarker },
      );
      await app.waitFor(
        `${READ_BUFFERS} const b = bufferByPath('src/app.ts'); return !!b && b.dirty;`,
        {},
        15_000,
      );
      expect(fixture.readFile('src/app.ts')).not.toContain(dirtyMarker);

      // Switch language to German via Settings so the legacy Merge modal is verified in DE with genuine umlauts
      await app.evalAsync(
        `document.querySelector('[data-testid="dc-status-locale-pill"]').click();`,
      );
      await app.waitFor(
        `return Boolean(document.querySelector('[data-testid="dc-settings-language-select"]'));`,
        {},
        15_000,
      );
      await app.evalAsync(`
        const sel = document.querySelector('[data-testid="dc-settings-language-select"]');
        sel.value = 'de';
        sel.dispatchEvent(new Event('change', { bubbles: true }));
      `);
      await app.waitFor(
        `return document.documentElement.getAttribute('lang') === 'de';`,
        {},
        15_000,
      );
      await app.evalAsync(`
        const okBtn = Array.from(document.querySelectorAll('dc-settings-dialog button'))
          .find((b) => (b.textContent || '').trim() === 'OK');
        if (okBtn) okBtn.click();
      `);
      await app.waitFor(`return !document.querySelector('dc-settings-dialog');`, {}, 10_000);

      // Open legacy Merge modal and verify German umlauts + dirty-buffer save notice
      await app.evalAsync(
        `await window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: 'dc://menu-action', payload: 'git.merge' });`,
      );
      await app.waitFor(
        `return !!document.querySelector('[data-testid="git-merge-dialog"]');`,
        {},
        15_000,
      );
      const mergeText = await app.evalAsync<string>(
        `return document.querySelector('[data-testid="git-merge-dialog"]')?.textContent || '';`,
      );
      expect(mergeText).toContain('Branch zum Zusammenführen');
      expect(mergeText).toContain('Zusammenführen');
      expect(mergeText).toContain('Abbrechen');
      await app.waitFor(
        `return (document.querySelector('[data-testid="git-sync-unsaved"]')?.textContent || '').includes('src/app.ts');`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          const sel = document.querySelector('[data-testid="git-merge-branch"]');
          sel.value = 'feature/merge-target';
          sel.dispatchEvent(new Event('change', { bubbles: true }));
          document.querySelector('[data-testid="git-merge-submit"]').click();
        `,
      );

      await app.waitFor(
        `return !document.querySelector('[data-testid="git-merge-dialog"]');`,
        {},
        15_000,
      );

      // Verify dirty editor buffer was cleanly saved to disk AND merge succeeded!
      await expect
        .poll(() => fixture.readFile('src/app.ts'), { timeout: 15_000 })
        .toContain(dirtyMarker);
      expect(fs.existsSync(path.join(fixture.rootDir, 'MERGED_BY_PAKET_C.md'))).toBe(true);
    } finally {
      await app?.close();
      await server.close();
      fixture.cleanup();
      removeDirBestEffort(scratch);
    }
  });
});
