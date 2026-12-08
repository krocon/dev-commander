import { expect, test } from '@playwright/test';
import http from 'node:http';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

interface OpenAiChatMessageWire {
  role: string;
  content?: string | null;
  tool_calls?: { id: string; type: string; function: { name: string; arguments: string } }[];
  tool_call_id?: string;
}

interface RecordedLlmTurn {
  turn: number;
  body: {
    messages?: OpenAiChatMessageWire[];
    tools?: { type: string; function?: { name: string } }[];
  };
}

/**
 * Real Tauri Desktop E2E Suite for Prompt 012 (Agent-Loop v2)
 *
 * Exercises the REAL compiled Tauri 2 desktop binary (`dev-commander-ide`) against
 * a local loopback SSE Fake-LLM server through the complete lifecycle:
 *   Plan Mode (read-only + write hard-block) -> Plan Approval UI ->
 *   Execute Mode (`edit_file` exact string replacement + unified diff in Approval Gate) ->
 *   Diff Review Queue -> Keep All -> Apply Accepted (verified on disk) ->
 *   Checkpoint Rollback (verified restored byte-for-byte on disk) + Session Persistence.
 */
test.describe('Real Desktop E2E: Agent-Loop v2 (Prompt 012)', () => {
  test('Plan Mode -> Approval -> edit_file Diff in Review Queue -> Apply -> Rollback (real disk & protocol checks)', async () => {
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-agentv2-');
    const originalMath = fixture.readFile('src/math.ts');

    const recordedTurns: RecordedLlmTurn[] = [];
    let turnCounter = 0;

    const fakeLlmServer = http.createServer((req, res) => {
      const chunks: Buffer[] = [];
      req.on('data', (c: Buffer) => chunks.push(c));
      req.on('end', () => {
        const reqUrl = req.url ?? '';
        if (req.method === 'GET' || reqUrl.includes('/models')) {
          const modelsBody = JSON.stringify({
            object: 'list',
            data: [{ id: 'qwen2.5-coder:14b', object: 'model', owned_by: 'local-e2e-v2' }],
          });
          res.writeHead(200, {
            'Content-Type': 'application/json',
            'Content-Length': Buffer.byteLength(modelsBody),
          });
          res.end(modelsBody);
          return;
        }

        const rawBody = Buffer.concat(chunks).toString('utf8');
        const parsedBody = JSON.parse(rawBody) as RecordedLlmTurn['body'];
        const currentTurn = turnCounter++;
        recordedTurns.push({ turn: currentTurn, body: parsedBody });

        const sseFrames: unknown[] = [];

        if (currentTurn === 0) {
          // Turn 0 (Plan Mode): stream thinking + read_file (allowed) + edit_file (must be hard-blocked!)
          sseFrames.push(
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    reasoning_content: 'Inspecting src/math.ts inside read-only Plan Mode.',
                    content: 'Reading src/math.ts before preparing the plan.',
                    tool_calls: [
                      {
                        index: 0,
                        id: 'v2-plan-read-1',
                        type: 'function',
                        function: {
                          name: 'read_file',
                          arguments: JSON.stringify({
                            path: 'src/math.ts',
                            start_line: 1,
                            end_line: 5,
                          }),
                        },
                      },
                      {
                        index: 1,
                        id: 'v2-plan-blocked-edit',
                        type: 'function',
                        function: {
                          name: 'edit_file',
                          arguments: JSON.stringify({
                            file_path: 'src/math.ts',
                            old_string: 'return a + b;',
                            new_string: 'return a + b; // should be blocked in plan mode',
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
              usage: { prompt_tokens: 60, completion_tokens: 35, total_tokens: 95 },
            },
          );
        } else if (currentTurn === 1) {
          // Turn 1 (Plan Mode): submit concrete plan for explicit user confirmation
          sseFrames.push(
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Submitting plan for approval.',
                    tool_calls: [
                      {
                        index: 0,
                        id: 'v2-submit-plan-1',
                        type: 'function',
                        function: {
                          name: 'submit_plan',
                          arguments: JSON.stringify({
                            summary: 'Add subtract(a, b) helper to src/math.ts using edit_file.',
                            steps: [
                              {
                                title: 'Add subtract function to src/math.ts',
                                detail: 'Use exact string replacement via edit_file.',
                                tool: 'edit_file',
                              },
                            ],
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
              usage: { prompt_tokens: 110, completion_tokens: 45, total_tokens: 155 },
            },
          );
        } else if (currentTurn === 2) {
          // Turn 2 (Execute Mode unlocked after user approval): exact string-replacement edit_file
          sseFrames.push(
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Applying exact edit_file patch to src/math.ts.',
                    tool_calls: [
                      {
                        index: 0,
                        id: 'v2-exec-edit-1',
                        type: 'function',
                        function: {
                          name: 'edit_file',
                          arguments: JSON.stringify({
                            file_path: 'src/math.ts',
                            old_string:
                              'export function add(a: number, b: number): number {\n  return a + b;\n}',
                            new_string:
                              'export function add(a: number, b: number): number {\n  return a + b;\n}\n\nexport function subtract(a: number, b: number): number {\n  return a - b;\n}',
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
              usage: { prompt_tokens: 160, completion_tokens: 60, total_tokens: 220 },
            },
          );
        } else {
          // Turn 3+: final summary
          sseFrames.push(
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Staged subtract(a, b) edit in src/math.ts for Diff Review.',
                  },
                  finish_reason: null,
                },
              ],
            },
            {
              choices: [{ index: 0, delta: {}, finish_reason: 'stop' }],
              usage: { prompt_tokens: 190, completion_tokens: 18, total_tokens: 208 },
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
      const initialProvidersJson = JSON.stringify(
        [
          {
            id: 'local-e2e-v2',
            kind: 'localOpenAi',
            label: 'Local E2E Agent v2',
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
      await app.waitFor(
        `
          const goalInput = document.querySelector('#dc-ag-goal-input');
          const provSelect = document.querySelector('#dc-ag-provider');
          return !!goalInput && !!provSelect && (provSelect.textContent || '').includes('Local E2E Agent v2');
        `,
        {},
        15_000,
      );

      // 2. Switch to Plan Mode (read-only research + plan approval gate)
      await app.evalAsync(
        `
          const radios = Array.from(document.querySelectorAll('dc-ai-agent-panel button[role="radio"]'));
          const planBtn = radios.find((b) => (b.textContent || '').includes('Plan Mode'));
          if (!planBtn) throw new Error('Plan Mode radio button not found');
          planBtn.click();
        `,
      );
      await app.waitFor(
        `
          const radios = Array.from(document.querySelectorAll('dc-ai-agent-panel button[role="radio"]'));
          const planBtn = radios.find((b) => (b.textContent || '').includes('Plan Mode'));
          return !!planBtn && planBtn.getAttribute('aria-checked') === 'true';
        `,
        {},
        5_000,
      );

      // 3. Submit goal in Plan Mode
      await app.evalAsync(
        `
          const input = document.querySelector('#dc-ag-goal-input');
          input.value = 'Plan and add subtract helper to src/math.ts';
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

      // 4. Wait for real Plan Approval card (Plan Mode must pause before any writes)
      await app.waitFor(
        `
          const gate = document.querySelector('dc-ai-agent-panel .dc-ag-plan-gate');
          const status = document.querySelector('dc-ai-agent-panel .dc-ag-pill[data-status]')?.getAttribute('data-status');
          return !!gate && status === 'awaitingPlanApproval' && (gate.textContent || '').includes('Add subtract(a, b) helper');
        `,
        {},
        15_000,
        200,
      );

      // Disk MUST still be untouched while awaiting Plan Approval
      expect(fixture.readFile('src/math.ts')).toBe(originalMath);

      // 5. Approve Plan -> transitions loop to Execute Mode
      await app.evalAsync(
        `
          const gate = document.querySelector('dc-ai-agent-panel .dc-ag-plan-gate');
          const approvePlanBtn = Array.from(gate.querySelectorAll('button')).find((b) => (b.textContent || '').includes('Approve'));
          if (!approvePlanBtn) throw new Error('Approve & Execute button not found');
          approvePlanBtn.click();
        `,
      );

      // 6. Wait for edit_file Approval Gate with concrete unified diff preview
      await app.waitFor(
        `
          const approval = document.querySelector('dc-ai-agent-panel .dc-ag-approval');
          const preview = document.querySelector('dc-ai-agent-panel .dc-ag-approval-preview');
          return !!approval && !!preview && (preview.textContent || '').includes('+export function subtract');
        `,
        {},
        15_000,
        200,
      );

      // Disk MUST still be untouched before Diff Review Apply
      expect(fixture.readFile('src/math.ts')).toBe(originalMath);

      // Approve the edit_file tool call
      await app.evalAsync(
        `
          const approval = document.querySelector('dc-ai-agent-panel .dc-ag-approval');
          const approveBtn = Array.from(approval.querySelectorAll('button')).find((b) => (b.textContent || '').includes('Approve'));
          if (!approveBtn) throw new Error('Tool Approve button not found');
          approveBtn.click();
        `,
      );

      // 7. Wait for agent run to complete cleanly
      await app.waitFor(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          const status = panel?.querySelector('.dc-ag-pill[data-status]')?.getAttribute('data-status');
          const txt = panel?.textContent || '';
          return status === 'completed' && txt.includes('editFile');
        `,
        {},
        15_000,
        200,
      );

      // 8. Protocol-fidelity assertions on recorded HTTP requests sent to Fake-LLM
      expect(recordedTurns.length).toBeGreaterThanOrEqual(4);

      // Turn 0 in Plan Mode must NOT advertise mutating edit_file/write_file/run_command tools
      const turn0Tools = (recordedTurns[0]?.body.tools ?? []).map((t) => t.function?.name);
      expect(turn0Tools).toContain('read_file');
      expect(turn0Tools).toContain('submit_plan');
      expect(turn0Tools).not.toContain('edit_file');
      expect(turn0Tools).not.toContain('write_file');
      expect(turn0Tools).not.toContain('run_command');

      // Turn 1 must contain proper role:"tool" messages matching both Turn-0 call IDs (and NO plaintext tool user message)
      const turn1Msgs = recordedTurns[1]?.body.messages ?? [];
      const readResultMsg = turn1Msgs.find(
        (m) => m.role === 'tool' && m.tool_call_id === 'v2-plan-read-1',
      );
      expect(readResultMsg?.content).toContain('DC_FIXTURE_UNIQUE_MARKER');
      const blockedEditMsg = turn1Msgs.find(
        (m) => m.role === 'tool' && m.tool_call_id === 'v2-plan-blocked-edit',
      );
      expect(blockedEditMsg?.content?.toLowerCase()).toContain('plan mode');
      for (const m of turn1Msgs) {
        if (m.role === 'user') {
          expect(m.content ?? '').not.toContain('Tool result for');
        }
      }

      // Turn 2 (after Plan Approval) must now expose edit_file & write_file
      const turn2Tools = (recordedTurns[2]?.body.tools ?? []).map((t) => t.function?.name);
      expect(turn2Tools).toContain('edit_file');
      expect(turn2Tools).toContain('write_file');

      // Turn 3 must carry matching tool result for v2-exec-edit-1
      const turn3Msgs = recordedTurns[3]?.body.messages ?? [];
      const execEditResult = turn3Msgs.find(
        (m) => m.role === 'tool' && m.tool_call_id === 'v2-exec-edit-1',
      );
      expect(execEditResult).toBeTruthy();

      // Still untouched on disk until user explicitly applies Diff Review queue!
      expect(fixture.readFile('src/math.ts')).toBe(originalMath);

      // 9. Switch to Diff Review tab -> Keep All -> Apply Accepted -> verify real disk write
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

      const applyDeadline = Date.now() + 10_000;
      while (
        Date.now() < applyDeadline &&
        !fixture.readFile('src/math.ts').includes('export function subtract')
      ) {
        await new Promise((r) => setTimeout(r, 150));
      }
      const afterApplyDisk = fixture.readFile('src/math.ts');
      expect(afterApplyDisk).toContain('export function subtract(a: number, b: number): number');
      expect(afterApplyDisk).toContain('export function add(a: number, b: number): number');

      // 10. Switch back to Agent tab -> verify persisted session dropdown -> click Rollback to here / Restore -> verify byte-for-byte disk restoration!
      await app.evalAsync(
        `
          const agentTab = document.querySelector('#dc-ag-tab-agent');
          if (!agentTab) throw new Error('Agent tab not found');
          agentTab.click();
        `,
      );
      await app.waitFor(
        `
          const sessSelect = document.querySelector('#dc-ag-session');
          return !!sessSelect && sessSelect.options.length >= 2;
        `,
        {},
        10_000,
      );

      await app.waitFor(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          const rollbackBtn =
            Array.from(panel.querySelectorAll('button')).find((b) => (b.textContent || '').includes('Rollback to here')) ||
            Array.from(panel.querySelectorAll('.dc-ag-cp-row button')).find((b) => (b.textContent || '').includes('Restore'));
          if (!rollbackBtn) return false;
          rollbackBtn.click();
          return true;
        `,
        {},
        10_000,
      );

      const rollbackDeadline = Date.now() + 10_000;
      while (
        Date.now() < rollbackDeadline &&
        fixture.readFile('src/math.ts').includes('subtract')
      ) {
        await new Promise((r) => setTimeout(r, 150));
      }
      expect(fixture.readFile('src/math.ts')).toBe(originalMath);
    } finally {
      await app?.close();
      fakeLlmServer.close();
      fixture.cleanup();
    }
  });
});
