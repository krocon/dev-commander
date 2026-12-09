import { expect, test } from '@playwright/test';
import http from 'node:http';
import type {
  DiscoveredModelsResult,
  ProviderCredentialStatus,
} from '../../packages/tauri-adapters/src/generated/ipc-types';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

interface RecordedDiscoveryHit {
  readonly method: string;
  readonly url: string;
  readonly apiKey: string | undefined;
  readonly anthropicVersion: string | undefined;
}

interface RecordedAnthropicMessageHit {
  readonly turn: number;
  readonly method: string;
  readonly url: string;
  readonly apiKey: string | undefined;
  readonly anthropicVersion: string | undefined;
  readonly body: Record<string, unknown>;
}

function buildSsePayload(events: readonly { event: string; data: unknown }[]): string {
  return events.map((e) => `event: ${e.event}\ndata: ${JSON.stringify(e.data)}\n\n`).join('');
}

/**
 * Real Tauri Desktop E2E Suite for Prompt 011:
 * AI Provider Capability Routing, Live Model Discovery, Prompt Caching,
 * Extended/Adaptive Thinking, Verbatim Multi-Turn History, Read-Only Chat Tools,
 * Exact Catalog Pricing / "Cost unknown", and ACP (Prompt 013) CLI-Provider Guard.
 *
 * Runs against the REAL compiled Tauri 2 desktop binary (`dev-commander-ide`)
 * backed by real Rust `crates/dc-ai`, real WKWebView <-> Tauri IPC channels,
 * isolated temp workspace + temp config dir, and local loopback HTTP/SSE servers.
 * Zero browser fakes!
 */
test.describe('Real Desktop E2E: Prompt 011 AI Provider Routing, Discovery, Caching & Thinking', () => {
  test('1. AI Assistant: Model Discovery, Thinking, Caching, Read-Only Chat Tools, Verbatim Multi-Turn History & Cost unknown', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p011-chat-');
    fixture.writeFile(
      'AGENTS.md',
      '# E2E_AGENTS_RULE: Always inspect src/math.ts before answering.\n',
    );

    const discoveryHits: RecordedDiscoveryHit[] = [];
    const messageHits: RecordedAnthropicMessageHit[] = [];
    let messageTurn = 0;

    const fakeAnthropicServer = http.createServer((req, res) => {
      const chunks: Buffer[] = [];
      req.on('data', (c: Buffer) => chunks.push(c));
      req.on('end', () => {
        const reqUrl = req.url ?? '';
        const method = req.method ?? 'GET';
        const apiKey =
          typeof req.headers['x-api-key'] === 'string' ? req.headers['x-api-key'] : undefined;
        const anthropicVersion =
          typeof req.headers['anthropic-version'] === 'string'
            ? req.headers['anthropic-version']
            : undefined;

        if (method === 'GET' && reqUrl.startsWith('/v1/models')) {
          discoveryHits.push({ method, url: reqUrl, apiKey, anthropicVersion });
          const body = JSON.stringify({
            data: [
              { id: 'claude-sonnet-5-5', display_name: 'Claude Sonnet 5.5' },
              { id: 'claude-e2e-unknown-9', display_name: 'Claude E2E Unknown 9' },
            ],
          });
          res.writeHead(200, {
            'Content-Type': 'application/json',
            'Content-Length': Buffer.byteLength(body),
          });
          res.end(body);
          return;
        }

        if (method === 'POST' && reqUrl.startsWith('/v1/messages')) {
          const rawBody = Buffer.concat(chunks).toString('utf8');
          const parsedBody = JSON.parse(rawBody) as Record<string, unknown>;
          const turn = messageTurn++;
          messageHits.push({
            turn,
            method,
            url: reqUrl,
            apiKey,
            anthropicVersion,
            body: parsedBody,
          });

          let sseBody: string;
          if (turn === 0) {
            // Turn 1: Stream thinking + split signature_delta + redacted_thinking + tool_use (read_file src/math.ts)
            sseBody = buildSsePayload([
              {
                event: 'message_start',
                data: {
                  type: 'message_start',
                  message: {
                    id: 'msg_e2e_1',
                    usage: {
                      input_tokens: 500,
                      cache_creation_input_tokens: 1200,
                      cache_read_input_tokens: 800,
                    },
                  },
                },
              },
              {
                event: 'content_block_start',
                data: {
                  type: 'content_block_start',
                  index: 0,
                  content_block: { type: 'thinking', thinking: '' },
                },
              },
              {
                event: 'content_block_delta',
                data: {
                  type: 'content_block_delta',
                  index: 0,
                  delta: { type: 'thinking_delta', thinking: 'Inspecting src/math.ts ' },
                },
              },
              {
                event: 'content_block_delta',
                data: {
                  type: 'content_block_delta',
                  index: 0,
                  delta: { type: 'thinking_delta', thinking: 'via read_file tool.' },
                },
              },
              {
                event: 'content_block_delta',
                data: {
                  type: 'content_block_delta',
                  index: 0,
                  delta: { type: 'signature_delta', signature: 'sig_e2e_partA_' },
                },
              },
              {
                event: 'content_block_delta',
                data: {
                  type: 'content_block_delta',
                  index: 0,
                  delta: { type: 'signature_delta', signature: 'sig_e2e_partB' },
                },
              },
              {
                event: 'content_block_stop',
                data: { type: 'content_block_stop', index: 0 },
              },
              {
                event: 'content_block_start',
                data: {
                  type: 'content_block_start',
                  index: 1,
                  content_block: {
                    type: 'redacted_thinking',
                    data: 'redacted_e2e_opaque_blob_77',
                  },
                },
              },
              {
                event: 'content_block_stop',
                data: { type: 'content_block_stop', index: 1 },
              },
              {
                event: 'content_block_start',
                data: {
                  type: 'content_block_start',
                  index: 2,
                  content_block: {
                    type: 'tool_use',
                    id: 'toolu_e2e_read_math',
                    name: 'read_file',
                    input: {},
                  },
                },
              },
              {
                event: 'content_block_delta',
                data: {
                  type: 'content_block_delta',
                  index: 2,
                  delta: { type: 'input_json_delta', partial_json: '{"path":"src/' },
                },
              },
              {
                event: 'content_block_delta',
                data: {
                  type: 'content_block_delta',
                  index: 2,
                  delta: { type: 'input_json_delta', partial_json: 'math.ts"}' },
                },
              },
              {
                event: 'content_block_stop',
                data: { type: 'content_block_stop', index: 2 },
              },
              {
                event: 'message_delta',
                data: {
                  type: 'message_delta',
                  delta: { stop_reason: 'tool_use' },
                  usage: { output_tokens: 90 },
                },
              },
              {
                event: 'message_stop',
                data: { type: 'message_stop' },
              },
            ]);
          } else if (turn === 1) {
            // Turn 2 (after read_file tool_result): Final answer + cache tokens
            sseBody = buildSsePayload([
              {
                event: 'message_start',
                data: {
                  type: 'message_start',
                  message: {
                    id: 'msg_e2e_2',
                    usage: {
                      input_tokens: 300,
                      cache_creation_input_tokens: 0,
                      cache_read_input_tokens: 2000,
                    },
                  },
                },
              },
              {
                event: 'content_block_start',
                data: {
                  type: 'content_block_start',
                  index: 0,
                  content_block: { type: 'text', text: '' },
                },
              },
              {
                event: 'content_block_delta',
                data: {
                  type: 'content_block_delta',
                  index: 0,
                  delta: {
                    type: 'text_delta',
                    text: 'Confirmed: src/math.ts exports add(a, b) with marker DC_FIXTURE_UNIQUE_MARKER.',
                  },
                },
              },
              {
                event: 'content_block_stop',
                data: { type: 'content_block_stop', index: 0 },
              },
              {
                event: 'message_delta',
                data: {
                  type: 'message_delta',
                  delta: { stop_reason: 'end_turn' },
                  usage: { output_tokens: 40 },
                },
              },
              {
                event: 'message_stop',
                data: { type: 'message_stop' },
              },
            ]);
          } else {
            // Turn 3 (unknown discovered model claude-e2e-unknown-9 -> Cost unknown)
            sseBody = buildSsePayload([
              {
                event: 'message_start',
                data: {
                  type: 'message_start',
                  message: {
                    id: 'msg_e2e_3',
                    usage: {
                      input_tokens: 250,
                      cache_creation_input_tokens: 0,
                      cache_read_input_tokens: 600,
                    },
                  },
                },
              },
              {
                event: 'content_block_start',
                data: {
                  type: 'content_block_start',
                  index: 0,
                  content_block: { type: 'text', text: '' },
                },
              },
              {
                event: 'content_block_delta',
                data: {
                  type: 'content_block_delta',
                  index: 0,
                  delta: {
                    type: 'text_delta',
                    text: 'Follow-up answered by claude-e2e-unknown-9.',
                  },
                },
              },
              {
                event: 'content_block_stop',
                data: { type: 'content_block_stop', index: 0 },
              },
              {
                event: 'message_delta',
                data: {
                  type: 'message_delta',
                  delta: { stop_reason: 'end_turn' },
                  usage: { output_tokens: 25 },
                },
              },
              {
                event: 'message_stop',
                data: { type: 'message_stop' },
              },
            ]);
          }

          res.writeHead(200, {
            'Content-Type': 'text/event-stream; charset=utf-8',
            'Cache-Control': 'no-cache',
            'Content-Length': Buffer.byteLength(sseBody),
          });
          res.end(sseBody);
          return;
        }

        const notFound = JSON.stringify({ error: `unexpected ${method} ${reqUrl}` });
        res.writeHead(404, {
          'Content-Type': 'application/json',
          'Content-Length': Buffer.byteLength(notFound),
        });
        res.end(notFound);
      });
    });

    await new Promise<void>((resolve) =>
      fakeAnthropicServer.listen(0, '127.0.0.1', () => resolve()),
    );
    const addr = fakeAnthropicServer.address();
    const port = typeof addr === 'object' && addr ? addr.port : 0;
    const loopbackBaseUrl = `http://127.0.0.1:${port}`;

    let app: DesktopAppSession | null = null;
    try {
      const initialProvidersJson = JSON.stringify(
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
            id: 'anthropic-claude',
            kind: 'anthropic',
            label: 'Anthropic Loopback E2E',
            model: 'claude-sonnet-5-5',
            baseUrl: loopbackBaseUrl,
            apiKeyEnvVar: 'DC_E2E_ANTHROPIC_KEY',
            enabled: true,
          },
        ],
        null,
        2,
      );

      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        initialConfigFiles: { 'ai_providers.json': initialProvidersJson },
        extraEnv: { DC_E2E_ANTHROPIC_KEY: 'sk-ant-e2e-loopback-dummy-key' },
      });

      // Open real `<dc-ai-assistant-panel>` via Right Stripe button
      await app.evalAsync(
        `
          if (!document.querySelector('dc-ai-assistant-panel')) {
            const btn = document.querySelector('dc-workbench-right-stripe button[aria-label="AI Assistant"]');
            if (!btn) throw new Error('AI Assistant stripe button not found');
            btn.click();
          }
        `,
      );

      // Wait for `<dc-ai-assistant-panel>` to mount and load configured loopback Anthropic provider
      await app.waitFor(
        `
          const panel = document.querySelector('dc-ai-assistant-panel');
          const provSelect = panel?.querySelector('#dc-ai-provider-select');
          const refreshBtn = panel?.querySelector('button[aria-label="Refresh provider models"]');
          if (!panel || !provSelect || !refreshBtn) return false;
          const opts = Array.from(provSelect.options).map((o) => o.value);
          if (!opts.includes('anthropic-claude')) return false;
          if (provSelect.value !== 'anthropic-claude') {
            provSelect.value = 'anthropic-claude';
            provSelect.dispatchEvent(new Event('change', { bubbles: true }));
          }
          return provSelect.value === 'anthropic-claude' && !refreshBtn.disabled;
        `,
        {},
        15_000,
      );

      // Click Refresh Models button and verify live GET /v1/models request + both models in #dc-ai-model-select
      const discoveryHitsBeforeClick = discoveryHits.length;
      await app.evalAsync(
        `
          const refreshBtn = document.querySelector('dc-ai-assistant-panel button[aria-label="Refresh provider models"]');
          if (!refreshBtn) throw new Error('Refresh provider models button not found');
          refreshBtn.click();
        `,
      );

      const discoveredOptions = await app.waitFor<string[] | false>(
        `
          const select = document.querySelector('dc-ai-assistant-panel #dc-ai-model-select');
          const refreshBtn = document.querySelector('dc-ai-assistant-panel button[aria-label="Refresh provider models"]');
          if (!select || !refreshBtn || refreshBtn.disabled) return false;
          const vals = Array.from(select.options).map((o) => o.value);
          if (vals.includes('claude-sonnet-5-5') && vals.includes('claude-e2e-unknown-9')) {
            return vals;
          }
          return false;
        `,
        {},
        15_000,
      );
      expect(discoveredOptions).toBeTruthy();
      expect(discoveredOptions).toContain('claude-sonnet-5-5');
      expect(discoveredOptions).toContain('claude-e2e-unknown-9');
      expect(discoveryHits.length).toBeGreaterThan(discoveryHitsBeforeClick);
      const latestDiscovery = discoveryHits[discoveryHits.length - 1];
      expect(latestDiscovery?.method).toBe('GET');
      expect(latestDiscovery?.url).toBe('/v1/models');
      expect(latestDiscovery?.apiKey).toBe('sk-ant-e2e-loopback-dummy-key');
      expect(latestDiscovery?.anthropicVersion).toBe('2023-06-01');

      // Also double-check generated IPC type compatibility via direct invoke of `ai_discover_models`
      const directDiscovery = await app.evalAsync<DiscoveredModelsResult>(
        `return await window.__TAURI_INTERNALS__.invoke('ai_discover_models', { providerId: 'anthropic-claude', forceRefresh: false });`,
      );
      expect(directDiscovery.fromDiscovery).toBe(true);
      expect(directDiscovery.fromCache).toBe(true);
      expect(
        directDiscovery.models.some((m) => m.id === 'claude-e2e-unknown-9' && !m.pricing),
      ).toBe(true);

      // Ensure claude-sonnet-5-5 is selected, set Thinking effort to 'high', open System Prompt Drawer + set custom prompt
      await app.evalAsync(
        `
          const modelSelect = document.querySelector('dc-ai-assistant-panel #dc-ai-model-select');
          if (!modelSelect) throw new Error('#dc-ai-model-select not found');
          modelSelect.value = 'claude-sonnet-5-5';
          modelSelect.dispatchEvent(new Event('change', { bubbles: true }));
        `,
      );

      await app.waitFor(
        `return !!document.querySelector('dc-ai-assistant-panel #dc-ai-thinking-select');`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          const thinkingSelect = document.querySelector('dc-ai-assistant-panel #dc-ai-thinking-select');
          if (!thinkingSelect) throw new Error('#dc-ai-thinking-select not found');
          thinkingSelect.value = 'high';
          thinkingSelect.dispatchEvent(new Event('change', { bubbles: true }));

          const sysToggle = document.querySelector('dc-ai-assistant-panel button[aria-controls="dc-ai-system-prompt-drawer"]');
          if (!sysToggle) throw new Error('System Prompt drawer toggle button not found');
          if (sysToggle.getAttribute('aria-expanded') !== 'true') {
            sysToggle.click();
          }
        `,
      );

      await app.waitFor(
        `return !!document.querySelector('dc-ai-assistant-panel #dc-ai-system-prompt-input');`,
        {},
        10_000,
      );

      await app.evalAsync(
        `
          const sysInput = document.querySelector('dc-ai-assistant-panel #dc-ai-system-prompt-input');
          if (!sysInput) throw new Error('#dc-ai-system-prompt-input not found');
          sysInput.value = 'E2E_CUSTOM_SYS_PROMPT: Cite exact symbols from src/math.ts.';
          sysInput.dispatchEvent(new Event('input', { bubbles: true }));

          const readToolsCheck = document.querySelector('dc-ai-assistant-panel .dc-ai-options-row input[type="checkbox"]');
          if (!readToolsCheck || !readToolsCheck.checked) {
            throw new Error('Read Tools checkbox expected to be present and enabled');
          }

          const promptInput = document.querySelector('dc-ai-assistant-panel textarea#dc-ai-prompt-input');
          if (!promptInput) throw new Error('textarea#dc-ai-prompt-input not found');
          promptInput.value = 'Inspect src/math.ts and confirm what it exports.';
          promptInput.dispatchEvent(new Event('input', { bubbles: true }));
        `,
      );

      // Submit Turn 1 via real Send button
      await app.waitFor(
        `
          const sendBtn = document.querySelector('dc-ai-assistant-panel form.dc-ai-composer button[type="submit"]');
          if (!sendBtn || sendBtn.disabled) return false;
          sendBtn.click();
          return true;
        `,
        {},
        10_000,
        100,
      );

      // Wait for real Turn 1 -> read_file -> Turn 2 completion in WKWebView DOM
      const turn1Dom = await app.waitFor<
        | {
            thinkingSummary: string;
            thinkingBody: string;
            toolPillText: string;
            toolPillStatus: string;
            usageFooter: string;
            panelText: string;
          }
        | false
      >(
        `
          const panel = document.querySelector('dc-ai-assistant-panel');
          if (!panel) return false;
          const sendBtn = panel.querySelector('form.dc-ai-composer button[type="submit"]');
          if (!sendBtn) return false; // Still streaming (Stop button shown)
          const panelText = panel.textContent || '';
          const usageFooter = (panel.querySelector('.dc-ai-usage-summary')?.textContent || '').trim();
          const details = panel.querySelector('details.dc-ai-thinking');
          const pill = panel.querySelector('.dc-ai-tool-pill');
          if (
            panelText.includes('Confirmed: src/math.ts exports add(a, b)') &&
            usageFooter.includes('cache read') &&
            details &&
            pill
          ) {
            return {
              thinkingSummary: (details.querySelector('summary')?.textContent || '').trim(),
              thinkingBody: (details.querySelector('.dc-ai-thinking-body')?.textContent || '').trim(),
              toolPillText: (pill.textContent || '').trim(),
              toolPillStatus: pill.getAttribute('data-status') || '',
              usageFooter,
              panelText,
            };
          }
          return false;
        `,
        {},
        20_000,
        200,
      );

      expect(turn1Dom).toBeTruthy();
      if (turn1Dom) {
        expect(turn1Dom.thinkingSummary).toContain('Thinking');
        expect(turn1Dom.thinkingSummary).toContain('1 redacted');
        expect(turn1Dom.thinkingBody).toContain('Inspecting src/math.ts via read_file tool.');
        expect(turn1Dom.toolPillText).toContain('read_file');
        expect(turn1Dom.toolPillStatus).toBe('completed');
        expect(turn1Dom.usageFooter).toContain('4930 tokens');
        expect(turn1Dom.usageFooter).toContain('cache read 2800, write 1200');
        expect(turn1Dom.usageFooter).toMatch(/\$0\.\d{4}/);
        expect(turn1Dom.usageFooter).not.toContain('Cost unknown');
      }

      // Verify Loopback Server received EXACT Turn 1 & Turn 2 Anthropic wire payloads
      expect(messageHits).toHaveLength(2);

      const req1 = messageHits[0];
      expect(req1?.method).toBe('POST');
      expect(req1?.url).toBe('/v1/messages');
      expect(req1?.apiKey).toBe('sk-ant-e2e-loopback-dummy-key');
      expect(req1?.anthropicVersion).toBe('2023-06-01');
      expect(req1?.body['model']).toBe('claude-sonnet-5-5');
      expect(req1?.body['stream']).toBe(true);
      expect(req1?.body['max_tokens']).toBe(16384);
      expect(req1?.body['max_tokens']).not.toBe(4096);
      expect(req1?.body['thinking']).toEqual({ type: 'adaptive' });
      expect(req1?.body['output_config']).toEqual({ effort: 'high' });
      expect(req1?.body['temperature']).toBeUndefined();

      const sysBlocks = req1?.body['system'] as {
        type: string;
        text: string;
        cache_control?: { type: string };
      }[];
      expect(Array.isArray(sysBlocks)).toBe(true);
      expect(sysBlocks.some((b) => b.cache_control?.type === 'ephemeral')).toBe(true);
      const joinedSystem = sysBlocks.map((b) => b.text).join('\n');
      expect(joinedSystem).toContain('E2E_CUSTOM_SYS_PROMPT');
      expect(joinedSystem).toContain('E2E_AGENTS_RULE');

      const tools1 = req1?.body['tools'] as {
        name: string;
        cache_control?: { type: string };
      }[];
      expect(tools1.map((t) => t.name)).toEqual([
        'read_file',
        'codebase_search',
        'search_workspace',
        'list_symbols',
      ]);
      expect(tools1[tools1.length - 1]?.cache_control).toEqual({ type: 'ephemeral' });

      // Verify Turn 2 request preserved verbatim thinking + signature + redacted_thinking + real disk tool_result
      const req2 = messageHits[1];
      const msgs2 = req2?.body['messages'] as {
        role: string;
        content: {
          type: string;
          thinking?: string;
          signature?: string;
          data?: string;
          id?: string;
          name?: string;
          tool_use_id?: string;
          content?: string;
        }[];
      }[];
      const asstMsg2 = msgs2.find((m) => m.role === 'assistant');
      expect(asstMsg2).toBeTruthy();
      expect(asstMsg2?.content[0]).toEqual({
        type: 'thinking',
        thinking: 'Inspecting src/math.ts via read_file tool.',
        signature: 'sig_e2e_partA_sig_e2e_partB',
      });
      expect(asstMsg2?.content[1]).toEqual({
        type: 'redacted_thinking',
        data: 'redacted_e2e_opaque_blob_77',
      });
      expect(asstMsg2?.content[2]?.type).toBe('tool_use');
      expect(asstMsg2?.content[2]?.id).toBe('toolu_e2e_read_math');
      expect(asstMsg2?.content[2]?.name).toBe('read_file');

      const toolResultMsg2 = msgs2[msgs2.length - 1];
      expect(toolResultMsg2?.role).toBe('user');
      expect(toolResultMsg2?.content[0]?.type).toBe('tool_result');
      expect(toolResultMsg2?.content[0]?.tool_use_id).toBe('toolu_e2e_read_math');
      expect(toolResultMsg2?.content[0]?.content).toContain('DC_FIXTURE_UNIQUE_MARKER');
      expect(toolResultMsg2?.content[0]?.content).toContain('export function add');

      // Switch to unknown discovered model (`claude-e2e-unknown-9`) and send Turn 3 via real UI
      await app.evalAsync(
        `
          const modelSelect = document.querySelector('dc-ai-assistant-panel #dc-ai-model-select');
          if (!modelSelect) throw new Error('#dc-ai-model-select not found');
          modelSelect.value = 'claude-e2e-unknown-9';
          modelSelect.dispatchEvent(new Event('change', { bubbles: true }));

          const promptInput = document.querySelector('dc-ai-assistant-panel textarea#dc-ai-prompt-input');
          if (!promptInput) throw new Error('textarea#dc-ai-prompt-input not found');
          promptInput.value = 'Summarize your finding in one line.';
          promptInput.dispatchEvent(new Event('input', { bubbles: true }));
        `,
      );

      await app.waitFor(
        `
          const modelSelect = document.querySelector('dc-ai-assistant-panel #dc-ai-model-select');
          const sendBtn = document.querySelector('dc-ai-assistant-panel form.dc-ai-composer button[type="submit"]');
          if (!modelSelect || modelSelect.value !== 'claude-e2e-unknown-9') return false;
          if (!sendBtn || sendBtn.disabled) return false;
          sendBtn.click();
          return true;
        `,
        {},
        10_000,
        100,
      );

      // Wait for Turn 3 response and explicit "Cost unknown" in WKWebView DOM footer
      const turn3Footer = await app.waitFor<string | false>(
        `
          const panel = document.querySelector('dc-ai-assistant-panel');
          if (!panel) return false;
          const sendBtn = panel.querySelector('form.dc-ai-composer button[type="submit"]');
          if (!sendBtn) return false;
          const txt = panel.textContent || '';
          const footer = (panel.querySelector('.dc-ai-usage-summary')?.textContent || '').trim();
          if (txt.includes('Follow-up answered by claude-e2e-unknown-9.') && footer.includes('Cost unknown')) {
            return footer;
          }
          return false;
        `,
        {},
        20_000,
        200,
      );

      expect(turn3Footer).toBeTruthy();
      expect(String(turn3Footer)).toContain('Cost unknown');
      expect(String(turn3Footer)).not.toMatch(/\$\d/);

      // Verify Turn 3 request forwarded verbatim thinking + signature + redacted_thinking across Angular -> Tauri IPC -> Rust -> HTTP!
      expect(messageHits).toHaveLength(3);
      const req3 = messageHits[2];
      expect(req3?.body['model']).toBe('claude-e2e-unknown-9');
      const msgs3 = req3?.body['messages'] as {
        role: string;
        content: {
          type: string;
          thinking?: string;
          signature?: string;
          data?: string;
          text?: string;
        }[];
      }[];
      const priorAssistant3 = msgs3.find((m) => m.role === 'assistant');
      expect(priorAssistant3).toBeTruthy();
      expect(priorAssistant3?.content).toEqual([
        {
          type: 'thinking',
          thinking: 'Inspecting src/math.ts via read_file tool.',
          signature: 'sig_e2e_partA_sig_e2e_partB',
        },
        {
          type: 'redacted_thinking',
          data: 'redacted_e2e_opaque_blob_77',
        },
        {
          type: 'text',
          text: 'Confirmed: src/math.ts exports add(a, b) with marker DC_FIXTURE_UNIQUE_MARKER.',
        },
      ]);
    } finally {
      await app?.close();
      fakeAnthropicServer.close();
      fixture.cleanup();
    }
  });

  test('2. Agent-UI Capability-Routing & ACP-Hinweis fuer CLI-Provider im echten Tauri-Desktop (0 HTTP-Requests)', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p011-agent-');
    const trapRequests: { method: string; url: string }[] = [];

    const trapServer = http.createServer((req, res) => {
      trapRequests.push({ method: req.method ?? 'UNKNOWN', url: req.url ?? '' });
      const body = JSON.stringify({ error: 'CLI provider must never hit HTTP transport' });
      res.writeHead(500, {
        'Content-Type': 'application/json',
        'Content-Length': Buffer.byteLength(body),
      });
      res.end(body);
    });

    await new Promise<void>((resolve) => trapServer.listen(0, '127.0.0.1', () => resolve()));
    const addr = trapServer.address();
    const trapPort = typeof addr === 'object' && addr ? addr.port : 0;
    const trapBaseUrl = `http://127.0.0.1:${trapPort}`;

    let app: DesktopAppSession | null = null;
    try {
      const initialProvidersJson = JSON.stringify(
        [
          {
            id: 'claude-code-cli',
            kind: 'claudeCodeCli',
            label: 'Claude Code (CLI / Login)',
            model: 'claude-sonnet-5-5',
            baseUrl: trapBaseUrl,
            apiKeyEnvVar: null,
            enabled: true,
          },
          {
            id: 'anthropic-claude',
            kind: 'anthropic',
            label: 'Anthropic Claude',
            model: 'claude-sonnet-5-5',
            baseUrl: trapBaseUrl,
            apiKeyEnvVar: 'DC_E2E_UNCONFIGURED_ANTHROPIC_KEY',
            enabled: true,
          },
        ],
        null,
        2,
      );

      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        initialConfigFiles: { 'ai_providers.json': initialProvidersJson },
        extraEnv: { DC_E2E_UNCONFIGURED_ANTHROPIC_KEY: undefined },
      });

      // Verify real Rust `ai_list_providers` exposes exact capability flags
      const listedProviders = await app.evalAsync<ProviderCredentialStatus[]>(
        `return await window.__TAURI_INTERNALS__.invoke('ai_list_providers');`,
      );
      const cliStatus = listedProviders.find((p) => p.id === 'claude-code-cli');
      const httpStatus = listedProviders.find((p) => p.id === 'anthropic-claude');
      expect(cliStatus?.capabilities).toEqual({
        supportsHttpChat: false,
        supportsTools: false,
        supportsAgentLoop: false,
        isCli: true,
      });
      expect(httpStatus?.capabilities).toEqual({
        supportsHttpChat: true,
        supportsTools: true,
        supportsAgentLoop: true,
        isCli: false,
      });

      // Open real `<dc-ai-agent-panel>` via Right Stripe button
      await app.evalAsync(
        `
          if (!document.querySelector('dc-ai-agent-panel')) {
            const btn = document.querySelector('dc-workbench-right-stripe button[aria-label="AI Agent Mode and Code Review"]');
            if (!btn) throw new Error('AI Agent stripe button not found');
            btn.click();
          }
        `,
      );

      // Wait for `#dc-ag-provider` and `.dc-ag-cli-notice` to render in real WKWebView DOM
      const agentUiState = await app.waitFor<
        { providerOptions: string[]; cliNotice: string } | false
      >(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          if (!panel) return false;
          const select = panel.querySelector('#dc-ag-provider');
          const notice = panel.querySelector('.dc-ag-cli-notice');
          if (!select || !notice) return false;
          const providerOptions = Array.from(select.options).map((o) => o.value);
          const cliNotice = (notice.textContent || '').trim();
          if (providerOptions.length === 0 || !cliNotice) return false;
          return { providerOptions, cliNotice };
        `,
        {},
        15_000,
      );

      expect(agentUiState).toBeTruthy();
      if (agentUiState) {
        // `#dc-ag-provider` must NEVER include `claude-code-cli`
        expect(agentUiState.providerOptions).toEqual(['anthropic-claude']);
        expect(agentUiState.providerOptions).not.toContain('claude-code-cli');
        // `.dc-ag-cli-notice` must clearly explain using the ACP Agent selector
        expect(agentUiState.cliNotice).toContain('ACP');
        expect(agentUiState.cliNotice).toContain('Agent selector');
      }

      // Direct backend IPC call `ai_agent_run` with `claude-code-cli` MUST be rejected with ACP guidance & 0 HTTP hits
      const directAttempt = await app.evalAsync<{ ok: boolean; errorMessage: string | null }>(
        `
          const cbId = window.__TAURI_INTERNALS__.transformCallback(() => {});
          try {
            await window.__TAURI_INTERNALS__.invoke('ai_agent_run', {
              sessionId: 'e2e-cli-guard-session',
              workspaceRoot: args.workspaceRoot,
              goal: 'Inspect src/math.ts',
              providerId: 'claude-code-cli',
              model: 'claude-sonnet-5-5',
              approvalPolicy: 'ask',
              commandAllowlist: null,
              maxTokens: 16384,
              onEvent: '__CHANNEL__:' + cbId,
            });
            return { ok: true, errorMessage: null };
          } catch (err) {
            const msg = typeof err === 'string'
              ? err
              : (err && typeof err === 'object' && 'message' in err)
                ? String(err.message)
                : JSON.stringify(err);
            return { ok: false, errorMessage: msg };
          }
        `,
        { workspaceRoot: fixture.rootDir },
        15_000,
      );

      expect(directAttempt.ok).toBe(false);
      expect(directAttempt.errorMessage ?? '').not.toMatch(
        /invalid args|missing field|unknown field|deserializ/i,
      );
      expect(directAttempt.errorMessage ?? '').toContain('CLI');
      expect(directAttempt.errorMessage ?? '').toContain('ACP');
      expect(directAttempt.errorMessage ?? '').toContain('013');
      expect(trapRequests).toHaveLength(0);
    } finally {
      await app?.close();
      trapServer.close();
      fixture.cleanup();
    }
  });
});
