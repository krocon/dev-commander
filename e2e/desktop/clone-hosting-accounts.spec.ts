import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { expect, test } from '@playwright/test';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { createTempFixtureWorkspace, removeDirBestEffort } from './fixture-workspace';

/**
 * Prompt 035 - Clone Repository Hosting Accounts & Repository Browser in the real Tauri desktop
 * build against an in-test Node loopback HTTP server (GitHub Enterprise REST API + authenticated
 * Smart HTTP Git clone). Zero external accounts, zero network outside 127.0.0.1, isolated config
 * directory and isolated test secret store (`DC_DESKTOP_E2E_SECRET_STORE_FILE`).
 */

const TEST_TOKEN = 'ghp_LoopbackDesktopE2eToken9876543210';
const TEST_USER = 'e2e-octo';

const git = (cwd: string, args: string[]): string =>
  execFileSync('git', args, { cwd, encoding: 'utf8' }).trim();

function createBareRepo(root: string, name: string): string {
  const work = path.join(root, `${name}-work`);
  fs.mkdirSync(work, { recursive: true });
  git(work, ['init', '-q', '-b', 'main']);
  for (const [k, v] of [
    ['user.email', 'hosting-e2e@example.com'],
    ['user.name', 'Hosting E2E'],
    ['commit.gpgsign', 'false'],
    ['core.autocrlf', 'false'],
  ]) {
    git(work, ['config', k, v]);
  }
  fs.writeFileSync(path.join(work, 'package.json'), JSON.stringify({ name }, null, 2));
  fs.writeFileSync(path.join(work, 'README.md'), `# ${name}\n`);
  git(work, ['add', '-A']);
  git(work, ['commit', '-q', '-m', 'initial commit']);
  const bare = path.join(root, `${name}.git`);
  git(root, ['clone', '-q', '--bare', work, bare]);
  return bare;
}

function readRequestBody(req: http.IncomingMessage): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = [];
    req.on('data', (chunk: Buffer) => chunks.push(chunk));
    req.on('end', () => resolve(Buffer.concat(chunks)));
    req.on('error', reject);
  });
}

function gitPktLine(payload: string): Buffer {
  const len = Buffer.byteLength(payload, 'utf8') + 4;
  return Buffer.from(`${len.toString(16).padStart(4, '0')}${payload}`, 'utf8');
}

function runGitUploadPack(bareRepoPath: string, args: string[], stdin?: Buffer): Promise<Buffer> {
  return new Promise((resolve, reject) => {
    const child = spawn('git', ['upload-pack', ...args, bareRepoPath], {
      stdio: ['pipe', 'pipe', 'pipe'],
    });
    const out: Buffer[] = [];
    const err: Buffer[] = [];
    child.stdout.on('data', (c: Buffer) => out.push(c));
    child.stderr.on('data', (c: Buffer) => err.push(c));
    child.on('error', reject);
    child.on('close', (code) => {
      if (code === 0) {
        resolve(Buffer.concat(out));
      } else {
        reject(new Error(`git upload-pack failed (${code}): ${Buffer.concat(err).toString()}`));
      }
    });
    if (stdin && stdin.length > 0) {
      child.stdin.write(stdin);
    }
    child.stdin.end();
  });
}

interface LoopbackHostingServer {
  readonly baseUrl: string;
  readonly host: string;
  readonly apiHits: string[];
  readonly gitAuthHeaders: (string | undefined)[];
  close(): Promise<void>;
}

async function startLoopbackGhesServer(bareRepoPath: string): Promise<LoopbackHostingServer> {
  const apiHits: string[] = [];
  const gitAuthHeaders: (string | undefined)[] = [];
  let port = 0;

  const isAuthorizedBearer = (req: http.IncomingMessage): boolean => {
    const auth = req.headers.authorization ?? '';
    return auth === `Bearer ${TEST_TOKEN}` || auth === `token ${TEST_TOKEN}`;
  };

  const isAuthorizedBasic = (req: http.IncomingMessage): boolean => {
    const auth = req.headers.authorization ?? '';
    if (!auth.startsWith('Basic ')) {
      return false;
    }
    const decoded = Buffer.from(auth.slice('Basic '.length).trim(), 'base64').toString('utf8');
    const colon = decoded.indexOf(':');
    return colon >= 0 && decoded.slice(colon + 1) === TEST_TOKEN;
  };

  const server = http.createServer(async (req, res) => {
    try {
      const reqUrl = new URL(req.url ?? '/', `http://127.0.0.1:${port}`);
      const pathname = reqUrl.pathname;

      // 1. GHES REST API: /api/v3/user
      if (pathname === '/api/v3/user') {
        apiHits.push(pathname);
        if (!isAuthorizedBearer(req)) {
          res.writeHead(401, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ message: 'Bad credentials' }));
          return;
        }
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ login: TEST_USER, name: 'Desktop E2E User' }));
        return;
      }

      // 2. GHES REST API: /api/v3/user/repos
      if (pathname === '/api/v3/user/repos') {
        apiHits.push(pathname);
        if (!isAuthorizedBearer(req)) {
          res.writeHead(401, { 'Content-Type': 'application/json' });
          res.end(JSON.stringify({ message: 'Bad credentials' }));
          return;
        }
        const repos = [
          {
            id: 5001,
            name: 'private-alpha',
            full_name: `${TEST_USER}/private-alpha`,
            owner: { login: TEST_USER },
            description: 'Private loopback alpha repository',
            clone_url: `http://127.0.0.1:${port}/${TEST_USER}/private-alpha.git`,
            ssh_url: `git@127.0.0.1:${TEST_USER}/private-alpha.git`,
            default_branch: 'main',
            private: true,
            fork: false,
            archived: false,
            updated_at: '2026-12-19T12:00:00Z',
          },
          {
            id: 5002,
            name: 'docs-handbook',
            full_name: `${TEST_USER}/docs-handbook`,
            owner: { login: TEST_USER },
            description: 'Internal handbook',
            clone_url: `http://127.0.0.1:${port}/${TEST_USER}/docs-handbook.git`,
            ssh_url: null,
            default_branch: 'main',
            private: false,
            fork: true,
            archived: false,
            updated_at: '2026-12-18T08:00:00Z',
          },
        ];
        res.writeHead(200, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify(repos));
        return;
      }

      // 3. Authenticated Smart HTTP Git: info/refs
      if (
        pathname === `/${TEST_USER}/private-alpha.git/info/refs` &&
        reqUrl.searchParams.get('service') === 'git-upload-pack'
      ) {
        gitAuthHeaders.push(req.headers.authorization);
        if (!isAuthorizedBasic(req)) {
          res.writeHead(401, {
            'WWW-Authenticate': 'Basic realm="DevCommanderTestGHE"',
            'Content-Type': 'text/plain',
          });
          res.end('Authentication required');
          return;
        }
        const refs = await runGitUploadPack(bareRepoPath, ['--stateless-rpc', '--advertise-refs']);
        const body = Buffer.concat([
          gitPktLine('# service=git-upload-pack\n'),
          Buffer.from('0000', 'utf8'),
          refs,
        ]);
        res.writeHead(200, {
          'Content-Type': 'application/x-git-upload-pack-advertisement',
          'Cache-Control': 'no-cache',
        });
        res.end(body);
        return;
      }

      // 4. Authenticated Smart HTTP Git: git-upload-pack
      if (req.method === 'POST' && pathname === `/${TEST_USER}/private-alpha.git/git-upload-pack`) {
        gitAuthHeaders.push(req.headers.authorization);
        if (!isAuthorizedBasic(req)) {
          res.writeHead(401, {
            'WWW-Authenticate': 'Basic realm="DevCommanderTestGHE"',
            'Content-Type': 'text/plain',
          });
          res.end('Authentication required');
          return;
        }
        const reqBody = await readRequestBody(req);
        const pack = await runGitUploadPack(bareRepoPath, ['--stateless-rpc'], reqBody);
        res.writeHead(200, {
          'Content-Type': 'application/x-git-upload-pack-result',
          'Cache-Control': 'no-cache',
        });
        res.end(pack);
        return;
      }

      res.writeHead(404, { 'Content-Type': 'text/plain' });
      res.end('Not found');
    } catch (err) {
      res.writeHead(500, { 'Content-Type': 'text/plain' });
      res.end(String(err));
    }
  });

  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  port = (server.address() as { port: number }).port;
  return {
    baseUrl: `http://127.0.0.1:${port}`,
    host: `127.0.0.1:${port}`,
    apiHits,
    gitAuthHeaders,
    close: () => new Promise<void>((resolve) => server.close(() => resolve())),
  };
}

const DOM_HELPERS = `
  const q = (id) => document.querySelector('[data-testid="' + id + '"]');
  const setValue = (id, value) => {
    const input = q(id);
    if (!input) throw new Error(id + ' missing');
    input.value = value;
    input.dispatchEvent(new Event('input', { bubbles: true }));
  };
`;

async function emitMenuAction(app: DesktopAppSession, id: string): Promise<void> {
  await app.evalAsync(
    `await window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: 'dc://menu-action', payload: args.id });`,
    { id },
  );
}

async function openCloneDialog(app: DesktopAppSession): Promise<void> {
  const deadline = Date.now() + 20_000;
  while (Date.now() < deadline) {
    await emitMenuAction(app, 'git.clone');
    const state = await app
      .waitFor(
        `if (document.querySelector('dialog[open] [data-testid="clone-repository-dialog"]')) return 'open';
         if (document.querySelector('dialog[open] [data-testid="clone-confirm-close-onboarding-confirm"]')) return 'confirm';
         return false;`,
        {},
        2_000,
      )
      .catch(() => null);
    if (state === 'open') {
      return;
    }
    if (state === 'confirm') {
      await app.evalAsync(
        `document.querySelector('dialog[open] [data-testid="clone-confirm-close-onboarding-confirm"]')?.click();`,
      );
      const openedAfterConfirm = await app
        .waitFor(
          `return !!document.querySelector('dialog[open] [data-testid="clone-repository-dialog"]');`,
          {},
          5_000,
        )
        .then(() => true)
        .catch(() => false);
      if (openedAfterConfirm) {
        return;
      }
    }
  }
  throw new Error('git.clone never opened Clone Repository dialog');
}

test.describe('Prompt 035 - Clone Hosting Accounts & Repository Browser (real desktop build)', () => {
  test('GHES loopback token login -> search -> authenticated clone -> zero token on disk -> remove account -> restricted mode', async () => {
    test.setTimeout(240_000);
    const root = fs.realpathSync.native(
      fs.mkdtempSync(path.join(os.tmpdir(), 'dc-e2e-hosting-')),
    );
    const bare = createBareRepo(root, 'private-alpha');
    const cloneBase = path.join(root, 'clones');
    fs.mkdirSync(cloneBase, { recursive: true });
    const secretStoreFile = path.join(root, 'isolated-vcs-secrets.json');
    const urlsFile = path.join(root, 'opened-urls.txt');
    const server = await startLoopbackGhesServer(bare);

    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({
        initialConfigFiles: {
          'clone-destinations.json': JSON.stringify({ authorizedParents: [cloneBase] }),
          'ide_settings.json': JSON.stringify({
            versionControl: { defaultCloneDirectory: cloneBase, defaultCloneProtocol: 'https' },
          }),
        },
        extraEnv: {
          DC_DESKTOP_E2E_SECRET_STORE_FILE: secretStoreFile,
          DC_DESKTOP_E2E_CLONE_AUTHORIZE: 'accept',
          DC_DESKTOP_E2E_OPENED_URLS_FILE: urlsFile,
        },
      });

      // Step 1a: Open Clone Repository -> GitHub Enterprise shows No accounts -> Wrong token shows clear error & creates no account
      await openCloneDialog(app);
      await app.waitFor(
        `${DOM_HELPERS} return q('clone-source-empty-githubEnterprise')?.textContent?.trim() === 'No accounts';`,
        {},
        10_000,
      );
      await app.evalAsync(`${DOM_HELPERS} q('clone-source-githubEnterprise').click();`);
      await app.waitFor(
        `${DOM_HELPERS} return !!q('hosting-login-form');`,
        {},
        10_000,
      );
      await app.evalAsync(
        `${DOM_HELPERS}
         setValue('hosting-server-input', args.baseUrl);
         setValue('hosting-token-input', 'ghp_wrong_invalid_token_000');`,
        { baseUrl: server.baseUrl },
      );
      await app.waitFor(
        `${DOM_HELPERS} return !!q('hosting-generate-token-link') && !q('hosting-generate-token-link').disabled;`,
        {},
        5_000,
      );
      await app.evalAsync(`${DOM_HELPERS} q('hosting-generate-token-link').click();`);
      const expectedTokenUrl = `${server.baseUrl}/settings/tokens/new?scopes=repo&description=Dev%20Commander`;
      const tokenUrlDeadline = Date.now() + 10_000;
      let recordedTokenUrls = '';
      while (Date.now() < tokenUrlDeadline) {
        if (fs.existsSync(urlsFile)) {
          recordedTokenUrls = fs.readFileSync(urlsFile, 'utf8');
          if (recordedTokenUrls.includes(expectedTokenUrl)) {
            break;
          }
        }
        await new Promise((r) => setTimeout(r, 100));
      }
      expect(recordedTokenUrls).toContain(expectedTokenUrl);
      await app.waitFor(
        `${DOM_HELPERS} return !!q('hosting-login-submit') && !q('hosting-login-submit').disabled;`,
        {},
        5_000,
      );
      await app.evalAsync(`${DOM_HELPERS} q('hosting-login-submit').click();`);
      await app.waitFor(
        `${DOM_HELPERS} return !!q('hosting-login-error') && q('hosting-login-error').textContent.trim().length > 0;`,
        {},
        10_000,
      );
      expect(
        await app.evalAsync<number>(
          `return document.querySelectorAll('[data-testid="clone-account-subrow"]').length;`,
        ),
      ).toBe(0);

      // Step 1b: Log in with valid loopback URL + test token -> account appears in sidebar & repo browser loads
      await app.evalAsync(
        `${DOM_HELPERS}
         setValue('hosting-server-input', args.baseUrl);
         setValue('hosting-token-input', args.token);`,
        { baseUrl: server.baseUrl, token: TEST_TOKEN },
      );
      await app.waitFor(
        `${DOM_HELPERS} return !!q('hosting-login-submit') && !q('hosting-login-submit').disabled;`,
        {},
        5_000,
      );
      await app.evalAsync(`${DOM_HELPERS} q('hosting-login-submit').click();`);

      // Step 2: Repository list appears -> filter via search -> verify docs-handbook hidden -> select repo -> start clone
      await app.waitFor(
        `${DOM_HELPERS}
         const txt = q('hosting-repo-browser')?.textContent || '';
         return txt.includes('private-alpha') && txt.includes('docs-handbook');`,
        {},
        15_000,
      );
      await app.evalAsync(
        `${DOM_HELPERS} setValue('hosting-repo-search', 'alpha');`,
        {},
      );
      await app.waitFor(
        `${DOM_HELPERS}
         const txt = q('hosting-repo-browser')?.textContent || '';
         return txt.includes('private-alpha') && !txt.includes('docs-handbook')
           && q('clone-confirm') && !q('clone-confirm').disabled
           && q('clone-destination-input').value.endsWith('private-alpha');`,
        {},
        15_000,
      );
      await app.evalAsync(`${DOM_HELPERS} q('clone-confirm').click();`);

      // Step 3: Wait for clone completion -> verify repo exists, opens in IDE, AND zero token in .git/config or remote
      const clonedDir = path.join(cloneBase, 'private-alpha');
      await app.waitFor(
        `return !document.querySelector('dialog[open] [data-testid="clone-repository-dialog"]');`,
        {},
        30_000,
      );
      await app.waitFor(
        `const t = document.querySelector('dc-project-explorer')?.textContent || '';
         return t.includes('README.md') && t.includes('package.json');`,
        {},
        30_000,
      );
      expect(fs.existsSync(path.join(clonedDir, '.git'))).toBe(true);
      expect(fs.existsSync(path.join(clonedDir, 'README.md'))).toBe(true);
      expect(git(clonedDir, ['rev-list', '--count', 'HEAD'])).toBe('1');
      const gitConfig = fs.readFileSync(path.join(clonedDir, '.git', 'config'), 'utf8');
      expect(gitConfig).not.toContain(TEST_TOKEN);
      expect(git(clonedDir, ['remote', '-v'])).not.toContain(TEST_TOKEN);
      expect(server.gitAuthHeaders.some((h) => h?.startsWith('Basic '))).toBe(true);

      // Step 4: Verify vcs-accounts.json metadata has the account AND zero token
      const accountsFile = path.join(app.configDir, 'vcs-accounts.json');
      expect(fs.existsSync(accountsFile)).toBe(true);
      const accountsRaw = fs.readFileSync(accountsFile, 'utf8');
      expect(accountsRaw).toContain(TEST_USER);
      expect(accountsRaw).toContain(server.host);
      expect(accountsRaw).not.toContain(TEST_TOKEN);

      // Step 5: Re-open dialog (still on Welcome / or with open project after trust) -> verify account persists & remove it
      // Trust the cloned project first so hosting commands remain authorized while it is open
      await app.close();
      app = null;

      app = await launchDesktopApp({
        initialConfigFiles: {
          'vcs-accounts.json': accountsRaw,
          'clone-destinations.json': JSON.stringify({ authorizedParents: [cloneBase] }),
        },
        extraEnv: {
          DC_DESKTOP_E2E_SECRET_STORE_FILE: secretStoreFile,
          DC_DESKTOP_E2E_CLONE_AUTHORIZE: 'accept',
        },
      });
      await openCloneDialog(app);
      await app.waitFor(
        `${DOM_HELPERS} return Array.from(document.querySelectorAll('[data-testid="clone-account-subrow"]')).some((n) => n.textContent.includes(args.user));`,
        { user: TEST_USER },
        15_000,
      );
      await app.evalAsync(
        `${DOM_HELPERS}
         const sub = Array.from(document.querySelectorAll('[data-testid="clone-account-subrow"]')).find((n) => n.textContent.includes(args.user));
         sub.click();`,
        { user: TEST_USER },
      );
      await app.waitFor(`${DOM_HELPERS} return !!q('hosting-remove-account-btn');`, {}, 10_000);
      await app.evalAsync(
        `${DOM_HELPERS}
         q('hosting-remove-account-btn').click();`,
        {},
      );
      await app.waitFor(`${DOM_HELPERS} return !!q('hosting-remove-confirm-btn');`, {}, 5_000);
      await app.evalAsync(`${DOM_HELPERS} q('hosting-remove-confirm-btn').click();`);
      await app.waitFor(`${DOM_HELPERS} return !!q('hosting-login-form');`, {}, 10_000);

      const afterRemoveMeta = fs.readFileSync(path.join(app.configDir, 'vcs-accounts.json'), 'utf8');
      expect(afterRemoveMeta).not.toContain(TEST_USER);
      if (fs.existsSync(secretStoreFile)) {
        expect(fs.readFileSync(secretStoreFile, 'utf8')).not.toContain(TEST_TOKEN);
      }

      // Step 6: Restricted Mode -> untrusted workspace open -> provider view shows Restricted Mode notice
      await app.close();
      app = null;
      const untrustedWs = createTempFixtureWorkspace('dc-e2e-untrusted-');
      try {
        const apiHitsBeforeRestricted = server.apiHits.length;
        app = await launchDesktopApp({
          workspaceRoot: untrustedWs.rootDir,
          trusted: false,
          extraEnv: {
            DC_DESKTOP_E2E_SECRET_STORE_FILE: secretStoreFile,
          },
        });
        await openCloneDialog(app);
        await app.evalAsync(`${DOM_HELPERS} q('clone-source-githubEnterprise').click();`);
        await app.waitFor(
          `${DOM_HELPERS} return !!q('hosting-restricted-notice');`,
          {},
          10_000,
        );
        expect(server.apiHits.length).toBe(apiHitsBeforeRestricted);
      } finally {
        untrustedWs.cleanup();
      }
    } finally {
      if (app) {
        await app.close();
      }
      await server.close();
      removeDirBestEffort(root);
    }
  });
});
