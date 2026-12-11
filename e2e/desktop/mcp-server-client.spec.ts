import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

interface IdeMcpLockfile {
  readonly url: string;
  readonly port: number;
  readonly token: string;
  readonly pid: number;
  readonly protocolVersion: string;
}

/**
 * `fetch` against the IDE MCP server with a deadline. Without one a tool call that never answers
 * only surfaces as the 120 s test timeout, with no hint which request was pending.
 */
function mcpFetch(url: string, init: RequestInit): Promise<Response> {
  return fetch(url, { ...init, signal: AbortSignal.timeout(30_000) });
}

interface LocalTestMcpServer {
  readonly url: string;
  readonly receivedHeaders: Record<string, string | string[] | undefined>[];
  readonly close: () => Promise<void>;
}

/**
 * Starts a minimal spec-compliant MCP Streamable HTTP test server on `127.0.0.1:0`
 * serving `initialize` (`2025-11-25`), `tools/list`, `resources/list`, `resources/read`,
 * `prompts/list`, and `prompts/get`.
 */
async function startLocalTestMcpServer(): Promise<LocalTestMcpServer> {
  const receivedHeaders: Record<string, string | string[] | undefined>[] = [];
  const server = http.createServer((req, res) => {
    if (req.url !== '/mcp') {
      res.writeHead(404);
      res.end('Not Found');
      return;
    }
    if (req.method === 'GET') {
      res.writeHead(200, {
        'Content-Type': 'text/event-stream',
        'Cache-Control': 'no-cache',
        Connection: 'keep-alive',
      });
      res.write(': connected\n\n');
      req.on('close', () => {
        res.end();
      });
      return;
    }
    if (req.method === 'DELETE') {
      res.writeHead(204);
      res.end();
      return;
    }
    if (req.method !== 'POST') {
      res.writeHead(405);
      res.end();
      return;
    }

    receivedHeaders.push({ ...req.headers });
    const chunks: Buffer[] = [];
    req.on('data', (chunk: Buffer) => chunks.push(chunk));
    req.on('end', () => {
      const raw = Buffer.concat(chunks).toString('utf8');
      let msg: { id?: unknown; method?: string; params?: Record<string, unknown> };
      try {
        msg = JSON.parse(raw) as { id?: unknown; method?: string; params?: Record<string, unknown> };
      } catch {
        res.writeHead(400, { 'Content-Type': 'application/json' });
        res.end(JSON.stringify({ jsonrpc: '2.0', error: { code: -32700, message: 'Parse error' } }));
        return;
      }

      if (msg.id === undefined) {
        res.writeHead(202, { 'Mcp-Session-Id': 'e2e-test-session-1' });
        res.end();
        return;
      }

      let result: unknown = {};
      if (msg.method === 'initialize') {
        result = {
          protocolVersion: '2025-11-25',
          capabilities: {
            tools: { listChanged: true },
            resources: {},
            prompts: {},
          },
          serverInfo: {
            name: 'local-e2e-mcp',
            version: '1.0.0',
          },
        };
      } else if (msg.method === 'tools/list') {
        result = {
          tools: [
            {
              name: 'echo_probe',
              description: 'Deterministic E2E probe tool',
              inputSchema: { type: 'object', properties: {} },
            },
          ],
        };
      } else if (msg.method === 'resources/list') {
        result = {
          resources: [
            {
              uri: 'memo://e2e/notes',
              name: 'E2E Notes',
              description: 'Live MCP resource payload',
              mimeType: 'text/plain',
            },
          ],
        };
      } else if (msg.method === 'resources/read') {
        result = {
          contents: [
            {
              uri: 'memo://e2e/notes',
              mimeType: 'text/plain',
              text: 'LIVE_MCP_RESOURCE_PAYLOAD_014',
            },
          ],
        };
      } else if (msg.method === 'prompts/list') {
        result = {
          prompts: [
            {
              name: 'review_math',
              title: 'Review Math Module',
              description: 'Review src/math.ts via MCP prompt',
              arguments: [],
            },
          ],
        };
      } else if (msg.method === 'prompts/get') {
        result = {
          description: 'Review src/math.ts via MCP prompt',
          messages: [
            {
              role: 'user',
              content: {
                type: 'text',
                text: 'MCP_EXPANDED_PROMPT: Please audit src/math.ts for edge cases.',
              },
            },
          ],
        };
      }

      res.writeHead(200, {
        'Content-Type': 'application/json',
        'Mcp-Session-Id': 'e2e-test-session-1',
        'MCP-Protocol-Version': '2025-11-25',
      });
      res.end(
        JSON.stringify({
          jsonrpc: '2.0',
          id: msg.id,
          result,
        }),
      );
    });
  });

  await new Promise<void>((resolve, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => resolve());
  });
  const addr = server.address();
  if (!addr || typeof addr === 'string') {
    throw new Error('Failed to bind local test MCP server');
  }

  return {
    url: `http://127.0.0.1:${addr.port}/mcp`,
    receivedHeaders,
    close: () =>
      new Promise<void>((resolve) => {
        server.close(() => resolve());
        // The `GET /mcp` event stream never ends on its own, and `close()` waits for every open
        // connection. Without dropping them here the test hangs until the app's MCP client lets
        // go, which only happens once the app process is really gone (seen as a 120 s test
        // timeout on ubuntu-latest whenever the app outlived `app.close()` by a moment).
        server.closeAllConnections();
      }),
  };
}

/**
 * Real Tauri Desktop E2E Suite for Prompt 014 (IDE MCP Server & MCP Client Upgrade)
 *
 * Exercises the REAL compiled Tauri 2 desktop binary (`dev-commander-ide`):
 *   A. Built-in IDE MCP Server:
 *      - Auto-start on `127.0.0.1:<port>` + status bar indicator (`#dc-mcp-status-pill`)
 *      - Discovery lockfile (`ide-mcp-server.json`) with `0600` permissions on Unix
 *      - Security checks: HTTP `401` on invalid Bearer token, HTTP `403` on foreign `Origin`
 *      - Live MCP calls: `initialize`, `tools/list` (read-only default), `ide_open_file` (opens file
 *        in `<dc-super-editor>`), `ide_get_open_files`, `ide_get_diagnostics`
 *      - Status bar popover (`#dc-mcp-status-popover`): connected clients, live call log,
 *        and "Copy MCP Config" snippet (`dc mcp`)
 *      - Stop cleans up lockfile
 *   B. Upgraded MCP Client:
 *      - Connect via Streamable HTTP (`2025-11-25`) with custom header to a local test MCP server
 *      - Attach live MCP resource (`resources/list` + `resources/read`) as context chip
 *      - Invoke MCP prompt via chat `/` slash command (`prompts/list` + `prompts/get`)
 */
test.describe('Real Desktop E2E: IDE MCP Server & MCP Client Upgrade (Prompt 014)', () => {
  test('IDE MCP Server discovery, auth/origin guards, live tools, call log UI + MCP Client prompts/resources', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-mcp-');
    const testMcpServer = await startLocalTestMcpServer();
    let app: DesktopAppSession | null = null;

    try {
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: true,
      });

      // 1. Wait for workspace project load + status bar pill showing running IDE MCP server port
      await app.waitFor(
        `
          const treeText = document.querySelector('dc-project-explorer')?.textContent || '';
          return treeText.includes('src');
        `,
        {},
        20_000,
        200,
      );
      const pillText = await app.waitFor<string | false>(
        `
          const pill = document.querySelector('#dc-mcp-status-pill');
          if (!pill) return false;
          const txt = (pill.textContent || '').trim();
          return /MCP\\s*:\\d+/.test(txt) ? txt : false;
        `,
        {},
        20_000,
        200,
      );
      expect(pillText).toMatch(/MCP\s*:\d+/);

      // 2. Verify discovery lockfile exists in app config dir with 0600 mode on Unix
      const lockfilePath = path.join(app.configDir, 'ide-mcp-server.json');
      expect(fs.existsSync(lockfilePath)).toBe(true);
      if (process.platform !== 'win32') {
        const mode = fs.statSync(lockfilePath).mode & 0o777;
        expect(mode).toBe(0o600);
      }
      const lock = JSON.parse(fs.readFileSync(lockfilePath, 'utf8')) as IdeMcpLockfile;
      expect(lock.url).toMatch(/^http:\/\/127\.0\.0\.1:\d+\/mcp$/);
      expect(lock.token.length).toBeGreaterThanOrEqual(32);

      // 3. Security checks against live IDE MCP Server: wrong token -> 401, foreign Origin -> 403
      const unauthRes = await mcpFetch(lock.url, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: 'Bearer invalid-token-0000',
        },
        body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: {} }),
      });
      expect(unauthRes.status).toBe(401);

      const evilOriginRes = await mcpFetch(lock.url, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Authorization: `Bearer ${lock.token}`,
          Origin: 'https://evil.example',
        },
        body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: {} }),
      });
      expect(evilOriginRes.status).toBe(403);

      // 4. Real authenticated MCP handshake (`initialize`)
      const initRes = await mcpFetch(lock.url, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Accept: 'application/json, text/event-stream',
          Authorization: `Bearer ${lock.token}`,
        },
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 1,
          method: 'initialize',
          params: {
            protocolVersion: '2025-11-25',
            capabilities: {},
            clientInfo: { name: 'e2e-mcp-client', version: '1.2.3' },
          },
        }),
      });
      expect(initRes.status).toBe(200);
      const sessionId = initRes.headers.get('mcp-session-id');
      const protoVer = initRes.headers.get('mcp-protocol-version');
      expect(sessionId).toBeTruthy();
      expect(protoVer).toBe('2025-11-25');

      const mcpHeaders = {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
        Authorization: `Bearer ${lock.token}`,
        'Mcp-Session-Id': sessionId!,
        'MCP-Protocol-Version': protoVer!,
      };

      // Send notifications/initialized
      const notifRes = await mcpFetch(lock.url, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
      });
      expect(notifRes.status).toBe(202);

      // 5. tools/list: read-only tools active by default, write tools excluded
      const toolsRes = await mcpFetch(lock.url, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'tools/list', params: {} }),
      });
      expect(toolsRes.status).toBe(200);
      const toolsJson = (await toolsRes.json()) as {
        result: { tools: { name: string }[] };
      };
      const toolNames = toolsJson.result.tools.map((t) => t.name);
      expect(toolNames).toContain('ide_get_diagnostics');
      expect(toolNames).toContain('ide_open_file');
      expect(toolNames).toContain('ide_get_open_files');
      expect(toolNames).toContain('ide_git_status');
      expect(toolNames).not.toContain('ide_rename_symbol');

      // 6. Live tool call: `ide_open_file` opens `src/math.ts` in the real Super-Editor!
      const openRes = await mcpFetch(lock.url, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 3,
          method: 'tools/call',
          params: {
            name: 'ide_open_file',
            arguments: { path: 'src/math.ts', line: 2, column: 1 },
          },
        }),
      });
      expect(openRes.status).toBe(200);
      const openJson = (await openRes.json()) as { result: { isError?: boolean } };
      expect(openJson.result.isError).not.toBe(true);

      await app.waitFor(
        `
          const editorText = document.querySelector('dc-super-editor')?.textContent || '';
          return editorText.includes('DC_FIXTURE_UNIQUE_MARKER');
        `,
        {},
        15_000,
        200,
      );

      // 7. Live tool calls: `ide_get_open_files` and `ide_get_diagnostics`
      const openFilesRes = await mcpFetch(lock.url, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 4,
          method: 'tools/call',
          params: { name: 'ide_get_open_files', arguments: {} },
        }),
      });
      expect(openFilesRes.status).toBe(200);
      const openFilesBody = await openFilesRes.text();
      expect(openFilesBody).toContain('math.ts');

      const diagRes = await mcpFetch(lock.url, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 5,
          method: 'tools/call',
          params: { name: 'ide_get_diagnostics', arguments: { path: 'src/math.ts' } },
        }),
      });
      expect(diagRes.status).toBe(200);
      const diagJson = (await diagRes.json()) as { result: { isError?: boolean } };
      expect(diagJson.result.isError).not.toBe(true);

      // 8. Open status bar popover and verify endpoint, connected client, call log, and Copy MCP Config
      await app.evalAsync(`
        const pill = document.querySelector('#dc-mcp-status-pill');
        if (!pill) throw new Error('MCP status pill not found');
        pill.click();
      `);

      const popoverSnapshot = await app.waitFor<
        { url: string; clients: string; callLog: string; snippet: string } | false
      >(
        `
          const pop = document.querySelector('#dc-mcp-status-popover');
          if (!pop) return false;
          const url = (document.querySelector('#dc-mcp-server-url')?.textContent || '').trim();
          const clients = (document.querySelector('#dc-mcp-connected-clients')?.textContent || '').trim();
          const callLog = (document.querySelector('#dc-mcp-call-log')?.textContent || '').trim();
          const snippet = (document.querySelector('#dc-mcp-snippet-preview')?.textContent || '').trim();
          const copyBtn = document.querySelector('#dc-mcp-copy-config-btn');
          if (!copyBtn || !clients.includes('e2e-mcp-client') || !callLog.includes('ide_get_diagnostics')) {
            return false;
          }
          return { url, clients, callLog, snippet };
        `,
        {},
        15_000,
        200,
      );
      expect(popoverSnapshot).not.toBe(false);
      if (popoverSnapshot) {
        expect(popoverSnapshot.url).toBe(lock.url);
        expect(popoverSnapshot.clients).toContain('e2e-mcp-client');
        expect(popoverSnapshot.callLog).toContain('ide_open_file');
        expect(popoverSnapshot.callLog).toContain('ide_get_open_files');
        expect(popoverSnapshot.callLog).toContain('ide_get_diagnostics');
        expect(popoverSnapshot.snippet).toContain('dc');
        expect(popoverSnapshot.snippet).toContain('mcp');
      }

      // Close popover
      await app.evalAsync(`
        document.querySelector('button[aria-label="Close MCP Server Popover"]')?.click();
      `);

      // 9. Part B: Connect upgraded MCP Client to our local Streamable HTTP test server
      await app.evalAsync(`
        const btn = document.querySelector('button[aria-label="AI Assistant"]');
        if (!btn) throw new Error('AI Assistant stripe button not found');
        if (btn.getAttribute('aria-pressed') !== 'true') {
          btn.click();
        }
      `);

      await app.waitFor(
        `return !!document.querySelector('button[aria-controls="dc-ai-mcp-drawer"]');`,
        {},
        15_000,
        150,
      );

      await app.evalAsync(`
        const drawerBtn = document.querySelector('button[aria-controls="dc-ai-mcp-drawer"]');
        if (drawerBtn && drawerBtn.getAttribute('aria-expanded') !== 'true') {
          drawerBtn.click();
        }
      `);

      await app.waitFor(
        `return !!document.querySelector('#dc-mcp-add-server-toggle');`,
        {},
        10_000,
        150,
      );

      await app.evalAsync(
        `
          document.querySelector('#dc-mcp-add-server-toggle').click();
        `,
      );

      await app.waitFor(`return !!document.querySelector('#dc-mcp-name');`, {}, 10_000, 100);

      await app.evalAsync(
        `
          const setVal = (sel, val, ev = 'input') => {
            const el = document.querySelector(sel);
            if (!el) throw new Error('Missing element ' + sel);
            el.value = val;
            el.dispatchEvent(new Event(ev, { bubbles: true }));
          };
          setVal('#dc-mcp-name', 'Local E2E MCP');
          setVal('#dc-mcp-transport', 'streamableHttp', 'change');
        `,
      );

      await app.waitFor(`return !!document.querySelector('#dc-mcp-url');`, {}, 10_000, 100);

      await app.evalAsync(
        `
          const setVal = (sel, val, ev = 'input') => {
            const el = document.querySelector(sel);
            if (!el) throw new Error('Missing element ' + sel);
            el.value = val;
            el.dispatchEvent(new Event(ev, { bubbles: true }));
          };
          setVal('#dc-mcp-url', args.serverUrl);
          setVal('#dc-mcp-headers', 'X-E2E-Client: dev-commander');
          document.querySelector('#dc-mcp-save-server-btn').click();
        `,
        { serverUrl: testMcpServer.url },
      );

      // Start the saved MCP server
      await app.waitFor(
        `
          const rows = Array.from(document.querySelectorAll('#dc-ai-mcp-drawer .dc-ai-mcp-row'));
          const target = rows.find((r) => (r.textContent || '').includes('Local E2E MCP'));
          if (!target) return false;
          const startBtn = Array.from(target.querySelectorAll('button')).find((b) => (b.textContent || '').trim() === 'Start');
          if (!startBtn) return false;
          startBtn.click();
          return true;
        `,
        {},
        15_000,
        200,
      );

      // Wait for connected status showing negotiated 2025-11-25, 1 tool, 1 prompt, 1 resource
      const clientRowText = await app.waitFor<string | false>(
        `
          const rows = Array.from(document.querySelectorAll('#dc-ai-mcp-drawer .dc-ai-mcp-row'));
          const target = rows.find((r) => (r.textContent || '').includes('Local E2E MCP'));
          if (!target) return false;
          const txt = target.textContent || '';
          return txt.includes('running') && txt.includes('2025-11-25') && txt.includes('E2E Notes') ? txt : false;
        `,
        {},
        20_000,
        200,
      );
      expect(clientRowText).toContain('running');
      expect(clientRowText).toContain('2025-11-25');
      expect(
        testMcpServer.receivedHeaders.some((h) => h['x-e2e-client'] === 'dev-commander'),
      ).toBe(true);

      // 10. Attach live MCP resource (`resources/read`) as transparent context chip
      await app.evalAsync(`
        const btns = Array.from(document.querySelectorAll('#dc-ai-mcp-drawer button'));
        const resBtn = btns.find((b) => (b.textContent || '').includes('E2E Notes'));
        if (!resBtn) throw new Error('E2E Notes resource button not found');
        resBtn.click();
      `);

      await app.waitFor(
        `
          const chips = document.querySelector('.dc-ai-chips')?.textContent || '';
          return chips.includes('mcp:E2E Notes');
        `,
        {},
        15_000,
        200,
      );

      // 11. Invoke MCP prompt via chat `/` slash command (`prompts/list` + `prompts/get`)
      await app.evalAsync(`
        const input = document.querySelector('#dc-ai-prompt-input');
        if (!input) throw new Error('AI prompt input not found');
        input.value = '/review_math';
        input.dispatchEvent(new Event('input', { bubbles: true }));
      `);

      await app.waitFor(
        `
          const opt = document.querySelector('#dc-ai-slash-menu [data-mcp-prompt="review_math"]');
          if (!opt) return false;
          opt.click();
          return true;
        `,
        {},
        15_000,
        150,
      );

      const expandedPrompt = await app.waitFor<string | false>(
        `
          const val = document.querySelector('#dc-ai-prompt-input')?.value || '';
          return val.includes('MCP_EXPANDED_PROMPT') ? val : false;
        `,
        {},
        15_000,
        150,
      );
      expect(expandedPrompt).toContain('MCP_EXPANDED_PROMPT: Please audit src/math.ts for edge cases.');

      // 12. Stop IDE MCP Server via popover and verify discovery lockfile is cleanly removed
      await app.evalAsync(`
        document.querySelector('#dc-mcp-status-pill')?.click();
      `);
      await app.waitFor(
        `
          const stopBtn = document.querySelector('#dc-mcp-server-stop-btn');
          if (!stopBtn) return false;
          stopBtn.click();
          return true;
        `,
        {},
        10_000,
        150,
      );
      await app.waitFor(
        `
          const pill = document.querySelector('#dc-mcp-status-pill');
          return !!(pill && (pill.textContent || '').includes('MCP: Off'));
        `,
        {},
        15_000,
        200,
      );
      expect(fs.existsSync(lockfilePath)).toBe(false);
    } finally {
      if (app) {
        await app.close();
      }
      await testMcpServer.close();
      fixture.cleanup();
    }
  });
});
