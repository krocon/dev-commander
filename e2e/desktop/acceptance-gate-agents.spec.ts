import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { REPO_ROOT, TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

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

function sha256(content: string): string {
  return crypto.createHash('sha256').update(content, 'utf8').digest('hex');
}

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

function buildSseBody(frames: readonly unknown[]): string {
  return (
    frames.map((frame) => `data: ${JSON.stringify(frame)}\n\n`).join('') + 'data: [DONE]\n\n'
  );
}

function buildPathWithLocalBin(): string {
  const localBin = path.join(REPO_ROOT, 'node_modules', '.bin');
  const sep = process.platform === 'win32' ? ';' : ':';
  const current = process.env['PATH'] ?? '';
  return current ? `${localBin}${sep}${current}` : localBin;
}

/**
 * Prompt 030 Acceptance Gate: End-to-End Agent Scenarios (Section 2.C)
 *
 * Exercises all 4 required end-to-end workflows against the REAL compiled Tauri 2 desktop binary
 * (`dev-commander-ide`), with ZERO paid external API calls ($0 deterministic loopback harness):
 *   1. Built-in Agent fixes a real failing Vitest test -> Diff Review -> Tests-Gate -> Git Commit
 *   2. Three parallel tasks in isolated Git Worktrees (1 Built-in + 2 ACP `dc-fake-acp-agent`) ->
 *      Compare all 3 real diffs -> Tests-Gate -> Clean merge of selected winner into main
 *   3. External agent child process (launched outside the IDE) connects to the running IDE MCP
 *      Server over Streamable HTTP (`2025-11-25`) and retrieves real live TypeScript LSP diagnostics
 *   4. Mid-flight cancellation during a multi-file edit + checkpoint rollback restoring all touched
 *      files byte-for-byte (verified via SHA-256)
 */
test.describe('Prompt 030 Acceptance Gate: End-to-End Agent Scenarios (Section 2.C)', () => {
  test('Scenario 1: Failing test -> Built-in Agent fixes bug -> Diff Review -> Tests-Gate -> Git Commit', async () => {
    test.setTimeout(180_000);
    const t0 = Date.now();
    let manualInterventions = 0;

    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p030-s1-');

    // Introduce a real bug in `subtract` and a real failing Vitest test, committed cleanly to `main`.
    fixture.writeFile(
      'src/math.ts',
      [
        "export const GREETING = 'DC_FIXTURE_UNIQUE_MARKER';",
        '',
        'export function add(a: number, b: number): number {',
        '  return a + b;',
        '}',
        '',
        'export function subtract(a: number, b: number): number {',
        '  return a + b;',
        '}',
        '',
      ].join('\n'),
    );
    fixture.writeFile(
      'src/math.spec.ts',
      [
        "import { describe, expect, it } from 'vitest';",
        "import { add, subtract } from './math';",
        '',
        "describe('fixture math suite', () => {",
        "  it('adds positive numbers', () => {",
        '    expect(add(2, 3)).toBe(5);',
        '  });',
        '',
        "  it('adds negative numbers', () => {",
        '    expect(add(-4, 7)).toBe(3);',
        '  });',
        '',
        "  it('subtracts two numbers accurately', () => {",
        '    expect(subtract(10, 4)).toBe(6);',
        '  });',
        '});',
        '',
      ].join('\n'),
    );
    fixture.git(['add', 'src/math.ts', 'src/math.spec.ts']);
    fixture.git(['commit', '-m', 'chore: add failing subtract test for acceptance scenario 1']);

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
            data: [{ id: 'qwen2.5-coder:14b', object: 'model', owned_by: 'local-accept-s1' }],
          });
          res.writeHead(200, {
            'Content-Type': 'application/json',
            'Content-Length': Buffer.byteLength(modelsBody),
          });
          res.end(modelsBody);
          return;
        }

        const parsedBody = JSON.parse(
          Buffer.concat(chunks).toString('utf8'),
        ) as RecordedLlmTurn['body'];
        const currentTurn = turnCounter++;
        recordedTurns.push({ turn: currentTurn, body: parsedBody });

        let sseFrames: unknown[] = [];
        if (currentTurn === 0) {
          // Turn 0: Run the real Vitest suite via built-in `run_tests` tool to observe the real failure
          sseFrames = [
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Running Vitest to reproduce the failing subtract test.',
                    tool_calls: [
                      {
                        index: 0,
                        id: 's1-run-tests-1',
                        type: 'function',
                        function: {
                          name: 'run_tests',
                          arguments: JSON.stringify({
                            framework: 'vitest',
                            file_path: 'src/math.spec.ts',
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
              usage: { prompt_tokens: 70, completion_tokens: 28, total_tokens: 98 },
            },
          ];
        } else if (currentTurn === 1) {
          // Turn 1: Read `src/math.ts` after inspecting the structured test failure
          sseFrames = [
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Reading src/math.ts to inspect subtract implementation.',
                    tool_calls: [
                      {
                        index: 0,
                        id: 's1-read-math-1',
                        type: 'function',
                        function: {
                          name: 'read_file',
                          arguments: JSON.stringify({
                            path: 'src/math.ts',
                            start_line: 1,
                            end_line: 20,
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
              usage: { prompt_tokens: 130, completion_tokens: 24, total_tokens: 154 },
            },
          ];
        } else if (currentTurn === 2) {
          // Turn 2: Fix `subtract` with exact string replacement via `edit_file`
          sseFrames = [
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Fixing subtract(a, b) in src/math.ts to return a - b.',
                    tool_calls: [
                      {
                        index: 0,
                        id: 's1-edit-math-1',
                        type: 'function',
                        function: {
                          name: 'edit_file',
                          arguments: JSON.stringify({
                            file_path: 'src/math.ts',
                            old_string:
                              'export function subtract(a: number, b: number): number {\n  return a + b;\n}',
                            new_string:
                              'export function subtract(a: number, b: number): number {\n  return a - b;\n}',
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
              usage: { prompt_tokens: 190, completion_tokens: 46, total_tokens: 236 },
            },
          ];
        } else {
          sseFrames = [
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Prepared exact fix for subtract(a, b) in src/math.ts for review.',
                  },
                  finish_reason: null,
                },
              ],
            },
            {
              choices: [{ index: 0, delta: {}, finish_reason: 'stop' }],
              usage: { prompt_tokens: 240, completion_tokens: 18, total_tokens: 258 },
            },
          ];
        }

        const sseBody = buildSseBody(sseFrames);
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
            id: 'local-accept-s1',
            kind: 'localOpenAi',
            label: 'Local Acceptance S1',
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

      // 0. Baseline verification: confirm the real Vitest suite FAILS before the agent runs
      const baselineRun = await app.evalAsync<{ passed: number; failed: number }>(
        `
          const evCb = window.__TAURI_INTERNALS__.transformCallback(() => {});
          const res = await window.__TAURI_INTERNALS__.invoke('test_run_suite', {
            request: {
              runId: 'accept-s1-baseline',
              workspaceRoot: args.workspaceRoot,
              framework: 'vitest',
              scope: 'file',
              targetFiles: ['src/math.spec.ts'],
              collectCoverage: false,
            },
            onEvent: '__CHANNEL__:' + evCb,
          });
          return {
            passed: res.summary?.passed ?? res.passedCount ?? 0,
            failed: res.summary?.failed ?? res.failedCount ?? 0,
          };
        `,
        { workspaceRoot: fixture.rootDir },
        45_000,
      );
      expect(baselineRun.failed).toBeGreaterThanOrEqual(1);

      // 1. Open AI Agent panel and submit the bug-fix goal (Intervention #1: submit goal)
      await app.evalAsync(
        `
          const btn = document.querySelector('button[aria-label="AI Agent Mode and Code Review"]');
          if (!btn) throw new Error('AI Agent stripe button not found');
          if (btn.getAttribute('aria-pressed') !== 'true') btn.click();
        `,
      );
      await app.waitFor(
        `
          const input = document.querySelector('#dc-ag-goal-input');
          const prov = document.querySelector('#dc-ag-provider');
          return !!input && !!prov && (prov.textContent || '').includes('Local Acceptance S1');
        `,
        {},
        15_000,
      );

      await app.evalAsync(
        `
          const input = document.querySelector('#dc-ag-goal-input');
          input.value = 'Fix the failing subtract test in src/math.ts';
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
      manualInterventions += 1;

      // 2. Approve any interactive tool gates (`run_tests`, `edit_file`) until the agent completes
      const loopDeadline = Date.now() + 60_000;
      let completed = false;
      while (Date.now() < loopDeadline) {
        const state = await app.evalAsync<{ status: string | null; hasApproval: boolean }>(
          `
            const panel = document.querySelector('dc-ai-agent-panel');
            const status = panel?.querySelector('.dc-ag-pill[data-status]')?.getAttribute('data-status') ?? null;
            const approval = panel?.querySelector('.dc-ag-approval');
            if (approval) {
              const approveBtn = Array.from(approval.querySelectorAll('button')).find((b) =>
                (b.textContent || '').includes('Approve'),
              );
              if (approveBtn && !approveBtn.disabled) {
                approveBtn.click();
                return { status, hasApproval: true };
              }
            }
            return { status, hasApproval: false };
          `,
        );
        if (state.hasApproval) {
          manualInterventions += 1;
        }
        if (state.status === 'completed') {
          completed = true;
          break;
        }
        expect(state.status).not.toBe('failed');
        await new Promise((r) => setTimeout(r, 250));
      }
      expect(completed).toBe(true);

      // Verify Turn 1 received the real structured failure output from `run_tests`
      const turn1ToolMsg = (recordedTurns[1]?.body.messages ?? []).find(
        (m) => m.role === 'tool' && m.tool_call_id === 's1-run-tests-1',
      );
      expect(turn1ToolMsg?.content).toBeTruthy();
      expect(turn1ToolMsg?.content?.toLowerCase()).toMatch(/fail|subtract|expected/);

      // 3. Diff Review -> Keep All -> Apply Accepted (Intervention: review + apply)
      await app.evalAsync(
        `
          const diffTab = document.querySelector('#dc-ag-tab-diffReview');
          if (!diffTab) throw new Error('#dc-ag-tab-diffReview not found');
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
          const keepBtn = Array.from(panel.querySelectorAll('button')).find((b) =>
            (b.textContent || '').includes('Keep All'),
          );
          if (!keepBtn) throw new Error('Keep All button not found');
          keepBtn.click();
        `,
      );
      await app.waitFor(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          const applyBtn = Array.from(panel.querySelectorAll('button')).find((b) =>
            (b.textContent || '').includes('Apply Accepted'),
          );
          if (!applyBtn || applyBtn.disabled) return false;
          applyBtn.click();
          return true;
        `,
        {},
        10_000,
      );
      manualInterventions += 1;

      const diskDeadline = Date.now() + 10_000;
      while (Date.now() < diskDeadline && !fixture.readFile('src/math.ts').includes('return a - b;')) {
        await new Promise((r) => setTimeout(r, 150));
      }
      expect(fixture.readFile('src/math.ts')).toContain('return a - b;');

      // 4. Real Tests-Gate via `dc-test` / Vitest -> must now PASS with 0 failures!
      const verifiedRun = await app.evalAsync<{ passed: number; failed: number }>(
        `
          const evCb = window.__TAURI_INTERNALS__.transformCallback(() => {});
          const res = await window.__TAURI_INTERNALS__.invoke('test_run_suite', {
            request: {
              runId: 'accept-s1-verify',
              workspaceRoot: args.workspaceRoot,
              framework: 'vitest',
              scope: 'file',
              targetFiles: ['src/math.spec.ts'],
              collectCoverage: false,
            },
            onEvent: '__CHANNEL__:' + evCb,
          });
          return {
            passed: res.summary?.passed ?? res.passedCount ?? 0,
            failed: res.summary?.failed ?? res.failedCount ?? 0,
          };
        `,
        { workspaceRoot: fixture.rootDir },
        45_000,
      );
      expect(verifiedRun.failed).toBe(0);
      expect(verifiedRun.passed).toBeGreaterThanOrEqual(3);

      // 5. Real Git stage & commit via IDE Git IPC (with brief retry if live file watcher holds `.git/index.lock`)
      const commitMessage = 'fix(math): return a - b in subtract (acceptance gate S1)';
      const commitHash = await app.evalAsync<string>(
        `
          const retryOnIndexLock = async (fn) => {
            let lastErr = null;
            for (let attempt = 0; attempt < 8; attempt += 1) {
              try {
                return await fn();
              } catch (err) {
                lastErr = err;
                const msg = typeof err === 'string' ? err : JSON.stringify(err);
                if (!msg.includes('index.lock')) throw err;
                await new Promise((r) => setTimeout(r, 120 * (attempt + 1)));
              }
            }
            throw lastErr;
          };
          await retryOnIndexLock(() =>
            window.__TAURI_INTERNALS__.invoke('git_stage_file', {
              repoPath: args.workspaceRoot,
              filePath: 'src/math.ts',
            }),
          );
          return await retryOnIndexLock(() =>
            window.__TAURI_INTERNALS__.invoke('git_commit', {
              repoPath: args.workspaceRoot,
              message: args.message,
              amend: false,
              sign: false,
            }),
          );
        `,
        { workspaceRoot: fixture.rootDir, message: commitMessage },
      );
      manualInterventions += 1;
      expect(commitHash).toBeTruthy();

      expect(fixture.git(['log', '-1', '--pretty=%s'])).toBe(commitMessage);
      expect(fixture.git(['status', '--porcelain', '--untracked-files=no'])).toBe('');

      console.log(
        `[acceptance-gate-s1] ${JSON.stringify({
          elapsedMs: Date.now() - t0,
          manualInterventions,
          llmTurns: recordedTurns.length,
          baselineFailed: baselineRun.failed,
          verifiedPassed: verifiedRun.passed,
          verifiedFailed: verifiedRun.failed,
          costUsd: 0,
        })}`,
      );
    } finally {
      await app?.close();
      fakeLlmServer.close();
      fixture.cleanup();
    }
  });

  test('Scenario 2: Three parallel tasks in Git Worktrees (1 Built-in + 2 ACP) -> Compare diffs -> Merge winner', async () => {
    test.setTimeout(180_000);
    const t0 = Date.now();
    let manualInterventions = 0;

    const fakeAgentBin = resolveFakeAcpAgentBinary();
    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p030-s2-');
    const originalMath = fixture.readFile('src/math.ts');

    // Add fast deterministic lint/build scripts to package.json and commit cleanly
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
    fixture.git(['commit', '-m', 'chore: add lint/build scripts for acceptance scenario 2']);

    // Register `dc-fake-acp-agent` in project-local `.dc/acp.json`
    const dcDir = path.join(fixture.rootDir, '.dc');
    fs.mkdirSync(dcDir, { recursive: true });
    fs.writeFileSync(
      path.join(dcDir, 'acp.json'),
      JSON.stringify(
        {
          agent_servers: {
            'Fake ACP Accept': {
              command: fakeAgentBin,
              args: [],
              env: {},
              description: 'Deterministic stdio ACP agent for Prompt 030 parallel worktree gate',
            },
          },
        },
        null,
        2,
      ),
      'utf8',
    );

    // Local deterministic loopback LLM server for the Built-in parallel worktree task
    let builtinTurn = 0;
    const fakeLlmServer = http.createServer((req, res) => {
      const chunks: Buffer[] = [];
      req.on('data', (c: Buffer) => chunks.push(c));
      req.on('end', () => {
        if (req.method === 'GET' || (req.url ?? '').includes('/models')) {
          const modelsBody = JSON.stringify({
            object: 'list',
            data: [{ id: 'qwen2.5-coder:14b', object: 'model', owned_by: 'local-accept-s2' }],
          });
          res.writeHead(200, {
            'Content-Type': 'application/json',
            'Content-Length': Buffer.byteLength(modelsBody),
          });
          res.end(modelsBody);
          return;
        }
        const current = builtinTurn++;
        const frames =
          current === 0
            ? [
                {
                  choices: [
                    {
                      index: 0,
                      delta: {
                        role: 'assistant',
                        content: 'Adding worktreeBuiltinOne helper to src/math.ts.',
                        tool_calls: [
                          {
                            index: 0,
                            id: 's2-builtin-edit',
                            type: 'function',
                            function: {
                              name: 'edit_file',
                              arguments: JSON.stringify({
                                file_path: 'src/math.ts',
                                old_string:
                                  'export function add(a: number, b: number): number {\n  return a + b;\n}',
                                new_string:
                                  'export function add(a: number, b: number): number {\n  return a + b;\n}\n\nexport function worktreeBuiltinOne(a: number, b: number): number {\n  return a * b;\n}',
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
                  usage: { prompt_tokens: 90, completion_tokens: 45, total_tokens: 135 },
                },
              ]
            : [
                {
                  choices: [
                    {
                      index: 0,
                      delta: { role: 'assistant', content: 'Added worktreeBuiltinOne in worktree.' },
                      finish_reason: null,
                    },
                  ],
                },
                {
                  choices: [{ index: 0, delta: {}, finish_reason: 'stop' }],
                  usage: { prompt_tokens: 120, completion_tokens: 15, total_tokens: 135 },
                },
              ];

        const sseBody = buildSseBody(frames);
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

    let app: DesktopAppSession | null = null;
    try {
      const initialProvidersJson = JSON.stringify(
        [
          {
            id: 'local-accept-s2',
            kind: 'localOpenAi',
            label: 'Local Acceptance S2',
            model: 'qwen2.5-coder:14b',
            baseUrl: `http://127.0.0.1:${llmPort}`,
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

      // Open Agent Sessions Center bottom tool window so live GuiExpert Table stays in sync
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

      // Discover the registered ACP agent ID via real `acp_list_agents`
      const acpAgentId = await app.evalAsync<string>(
        `
          const agents = await window.__TAURI_INTERNALS__.invoke('acp_list_agents', {
            workspaceRoot: args.workspaceRoot,
          });
          const found = (agents || []).find((a) => (a.name || '').includes('Fake ACP Accept'));
          if (!found) throw new Error('Fake ACP Accept agent not discovered: ' + JSON.stringify(agents));
          return found.id;
        `,
        { workspaceRoot: fixture.rootDir },
      );

      // Launch THREE parallel tasks into 3 isolated Git worktrees (1 Built-in + 2 ACP).
      // Each `agent_session_create_and_start` spawns its agent asynchronously and returns immediately,
      // so all 3 agents execute concurrently in isolated worktrees while worktree/index provisioning
      // stays serialized cleanly (matching `agent_session_start_multi`).
      const created = await app.evalAsync<
        { id: string; title: string; agentKind: string; branchName: string | null }[]
      >(
        `
          const s1 = await window.__TAURI_INTERNALS__.invoke('agent_session_create_and_start', {
            request: {
              workspaceRoot: args.workspaceRoot,
              title: 'WT Task 1 Builtin',
              prompt: 'Add worktreeBuiltinOne helper to src/math.ts',
              agentKind: 'builtIn',
              agentId: 'built-in',
              providerId: 'local-accept-s2',
              model: 'qwen2.5-coder:14b',
              isolation: 'worktree',
              approvalPolicy: 'auto',
              autoStart: true,
            },
          });
          const s2 = await window.__TAURI_INTERNALS__.invoke('agent_session_create_and_start', {
            request: {
              workspaceRoot: args.workspaceRoot,
              title: 'WT Task 2 ACP Winner',
              prompt: 'Add worktreeAcpTwo helper [auto-edit:src/math.ts:worktreeAcpTwo]',
              agentKind: 'acp',
              agentId: args.acpAgentId,
              isolation: 'worktree',
              autoStart: true,
            },
          });
          const s3 = await window.__TAURI_INTERNALS__.invoke('agent_session_create_and_start', {
            request: {
              workspaceRoot: args.workspaceRoot,
              title: 'WT Task 3 ACP Alt',
              prompt: 'Add worktreeAcpThree helper [auto-edit:src/math.ts:worktreeAcpThree]',
              agentKind: 'acp',
              agentId: args.acpAgentId,
              isolation: 'worktree',
              autoStart: true,
            },
          });
          return [s1, s2, s3].map((s) => ({
            id: s.id,
            title: s.title,
            agentKind: s.agentKind,
            branchName: s.branchName ?? null,
          }));
        `,
        { workspaceRoot: fixture.rootDir, acpAgentId },
        30_000,
      );
      manualInterventions += 1;

      expect(created).toHaveLength(3);
      expect(new Set(created.map((c) => c.branchName)).size).toBe(3);

      // Wait until ALL 3 parallel worktree sessions reach `completed` (clicking real UI approval if requested)
      const waitDeadline = Date.now() + 45_000;
      let allCompleted = false;
      let lastStatuses: (string | undefined)[] = [];
      while (Date.now() < waitDeadline) {
        const tick = await app.evalAsync<{
          list: { id: string; status: string; detail: string | null }[];
          clickedApproval: boolean;
        }>(
          `
            let clickedApproval = false;
            const approveBtn = document.querySelector('[data-testid="session-approval-approve"]');
            if (approveBtn && !approveBtn.disabled) {
              approveBtn.click();
              clickedApproval = true;
            }
            const acpAllowBtn = document.querySelector('[data-testid="session-approval-option"][data-option-id="allow_once"]');
            if (acpAllowBtn && !acpAllowBtn.disabled) {
              acpAllowBtn.click();
              clickedApproval = true;
            }
            const sessions = await window.__TAURI_INTERNALS__.invoke('agent_session_list', {
              workspaceRoot: args.workspaceRoot,
            });
            return {
              clickedApproval,
              list: sessions.map((s) => ({
                id: s.id,
                status: s.status,
                detail: s.statusDetail ?? null,
              })),
            };
          `,
          { workspaceRoot: fixture.rootDir },
        );
        if (tick.clickedApproval) {
          manualInterventions += 1;
        }
        lastStatuses = created.map((c) => tick.list.find((item) => item.id === c.id)?.status);
        if (lastStatuses.every((st) => st === 'completed')) {
          allCompleted = true;
          break;
        }
        expect(lastStatuses, `Unexpected failed session: ${JSON.stringify(tick.list)}`).not.toContain('failed');
        await new Promise((r) => setTimeout(r, 250));
      }
      expect(allCompleted, `Timed out waiting for all 3 sessions; statuses=${JSON.stringify(lastStatuses)}`).toBe(true);

      // Main workspace MUST remain 100% untouched while all 3 worktrees modified `src/math.ts`!
      expect(fixture.readFile('src/math.ts')).toBe(originalMath);

      // Compare real diffs across ALL 3 parallel worktrees via `agent_session_get_review_diff`
      const diffs = await app.evalAsync<{ id: string; patchText: string; fileCount: number }[]>(
        `
          const out = [];
          for (const id of args.ids) {
            const d = await window.__TAURI_INTERNALS__.invoke('agent_session_get_review_diff', {
              workspaceRoot: args.workspaceRoot,
              sessionId: id,
            });
            const files = d.files || [];
            const patchText = files
              .map((f) => [f.unifiedDiff || '', f.proposedContent || ''].join('\\n'))
              .join('\\n');
            out.push({ id, patchText, fileCount: files.length });
          }
          return out;
        `,
        { workspaceRoot: fixture.rootDir, ids: created.map((c) => c.id) },
      );
      manualInterventions += 1;

      expect(diffs[0]?.fileCount).toBeGreaterThanOrEqual(1);
      expect(diffs[0]?.patchText).toContain('worktreeBuiltinOne');
      expect(diffs[1]?.fileCount).toBeGreaterThanOrEqual(1);
      expect(diffs[1]?.patchText).toContain('worktreeAcpTwo');
      expect(diffs[2]?.fileCount).toBeGreaterThanOrEqual(1);
      expect(diffs[2]?.patchText).toContain('worktreeAcpThree');

      // Run real Tests Gate on the chosen ACP winner (Task 2) and merge it cleanly into `main`
      const winnerId = created[1]!.id;
      const gateAndMerge = await app.evalAsync<{
        allPassed: boolean;
        integratedOk: boolean;
        strategy: string;
        sandboxAvailable: boolean;
        gates: Record<'tests' | 'lint' | 'build', { status: string; summary: string }>;
      }>(
        `
          const sandbox = await window.__TAURI_INTERNALS__.invoke('ai_sandbox_status', {});
          const gateRes = await window.__TAURI_INTERNALS__.invoke('agent_session_run_gates', {
            workspaceRoot: args.workspaceRoot,
            sessionId: args.winnerId,
            gates: { runTests: true, runLint: true, runBuild: true },
          });
          const mergeRes = await window.__TAURI_INTERNALS__.invoke('agent_session_integrate', {
            workspaceRoot: args.workspaceRoot,
            sessionId: args.winnerId,
            strategy: 'merge',
            commitMessage: null,
          });
          // Cleanly discard the two non-selected worktrees
          for (const loserId of args.loserIds) {
            await window.__TAURI_INTERNALS__.invoke('agent_session_delete_worktree', {
              workspaceRoot: args.workspaceRoot,
              sessionId: loserId,
              deleteBranch: true,
              force: true,
            });
          }
          const gate = (g) => ({
            status: String(g?.status),
            summary: String(g?.summary ?? ''),
            outputTail: String(g?.outputTail ?? ''),
          });
          return {
            allPassed: Boolean(gateRes.allEnabledPassed),
            integratedOk: Boolean(mergeRes.success ?? mergeRes.merged ?? true),
            strategy: String(mergeRes.strategy ?? 'merge'),
            sandboxAvailable: Boolean(sandbox?.available),
            gates: { tests: gate(gateRes.tests), lint: gate(gateRes.lint), build: gate(gateRes.build) },
          };
        `,
        { workspaceRoot: fixture.rootDir, winnerId, loserIds: [created[0]!.id, created[2]!.id] },
        60_000,
      );
      manualInterventions += 1;

      const gateDetail = JSON.stringify(gateAndMerge.gates);
      expect(gateAndMerge.gates.tests.status, gateDetail).toBe('passed');
      if (gateAndMerge.sandboxAvailable) {
        expect(gateAndMerge.allPassed, gateDetail).toBe(true);
      } else {
        // No OS command sandbox on this host (Windows today: Job Object and restricted token, but
        // no filesystem/network confinement). The IDE then refuses to run lint and build commands
        // rather than run them unconfined, so those two gates fail closed. That is the designed
        // result here, not a defect; the tests gate runs through the test runner and still passes.
        for (const refused of [gateAndMerge.gates.lint, gateAndMerge.gates.build]) {
          expect(refused.status, gateDetail).toBe('failed');
          expect(refused.summary, gateDetail).toContain('without an active OS sandbox');
        }
        expect(gateAndMerge.allPassed, gateDetail).toBe(false);
      }
      expect(gateAndMerge.integratedOk).toBe(true);

      // Verify ONLY the winning ACP session's edit landed in `main`, not the other two!
      const mergedMath = fixture.readFile('src/math.ts');
      expect(mergedMath).toContain('worktreeAcpTwo');
      expect(mergedMath).not.toContain('worktreeBuiltinOne');
      expect(mergedMath).not.toContain('worktreeAcpThree');

      console.log(
        `[acceptance-gate-s2] ${JSON.stringify({
          elapsedMs: Date.now() - t0,
          manualInterventions,
          parallelSessions: 3,
          builtinSessions: 1,
          acpSessions: 2,
          mergedWinner: 'WT Task 2 ACP Winner',
          costUsd: 0,
        })}`,
      );
    } finally {
      await app?.close();
      fakeLlmServer.close();
      fixture.cleanup();
    }
  });

  test('Scenario 3: External agent subprocess queries running IDE-MCP-Server over HTTP for Live Diagnostics', async () => {
    test.setTimeout(180_000);
    const t0 = Date.now();
    const manualInterventions = 0;

    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p030-s3-');
    const brokenFileRel = 'src/broken-mcp.ts';
    const brokenFilePath = path.join(fixture.rootDir, brokenFileRel);
    fixture.writeFile(
      brokenFileRel,
      [
        'export function computeTotal(count: number): number {',
        '  const badValue: number = "mcp-live-diagnostic-error";',
        '  return count + badValue;',
        '}',
        '',
      ].join('\n'),
    );

    let app: DesktopAppSession | null = null;
    try {
      app = await launchDesktopApp({
        workspaceRoot: fixture.rootDir,
        trusted: true,
        extraEnv: { PATH: buildPathWithLocalBin() },
      });

      // Wait for IDE MCP Server lockfile and status bar pill
      await app.waitFor(
        `
          const pill = document.querySelector('#dc-mcp-status-pill');
          return !!pill && /MCP\\s*:\\d+/.test((pill.textContent || '').trim());
        `,
        {},
        20_000,
        200,
      );

      const lockfilePath = path.join(app.configDir, 'ide-mcp-server.json');
      expect(fs.existsSync(lockfilePath)).toBe(true);

      // Start real TypeScript Language Server and open `src/broken-mcp.ts` so live diagnostics populate
      const brokenUri = pathToFileURL(brokenFilePath).href;
      const lspDiagCount = await app.evalAsync<number>(
        `
          await window.__TAURI_INTERNALS__.invoke('lsp_start_server', {
            workspaceRoot: args.workspaceRoot,
            kind: 'typeScript',
          });
          await window.__TAURI_INTERNALS__.invoke('editor_open_file', { path: args.filePath });
          const deadline = Date.now() + 30_000;
          while (Date.now() < deadline) {
            const diags = await window.__TAURI_INTERNALS__.invoke('lsp_get_diagnostics', {
              uri: args.fileUri,
            });
            if (Array.isArray(diags) && diags.length > 0) {
              return diags.length;
            }
            await new Promise((r) => setTimeout(r, 150));
          }
          return 0;
        `,
        { workspaceRoot: fixture.rootDir, filePath: brokenFilePath, fileUri: brokenUri },
        45_000,
      );
      expect(lspDiagCount).toBeGreaterThanOrEqual(1);

      // Launch a REAL external agent subprocess (separate OS process outside Dev Commander)
      // simulating an external CLI agent running in a terminal talking to IDE-MCP-Server over HTTP.
      const externalAgentScript = `
        const fs = require('node:fs');
        (async () => {
          const lock = JSON.parse(fs.readFileSync(process.env.DC_MCP_LOCKFILE, 'utf8'));
          const initRes = await fetch(lock.url, {
            method: 'POST',
            headers: {
              'Content-Type': 'application/json',
              Accept: 'application/json, text/event-stream',
              Authorization: 'Bearer ' + lock.token,
            },
            body: JSON.stringify({
              jsonrpc: '2.0',
              id: 1,
              method: 'initialize',
              params: {
                protocolVersion: '2025-11-25',
                capabilities: {},
                clientInfo: { name: 'external-terminal-agent', version: '1.0.0' },
              },
            }),
          });
          if (initRes.status !== 200) {
            throw new Error('initialize failed: HTTP ' + initRes.status);
          }
          const sessionId = initRes.headers.get('mcp-session-id');
          const protoVer = initRes.headers.get('mcp-protocol-version');
          const headers = {
            'Content-Type': 'application/json',
            Accept: 'application/json, text/event-stream',
            Authorization: 'Bearer ' + lock.token,
            'Mcp-Session-Id': sessionId,
            'MCP-Protocol-Version': protoVer,
          };
          await fetch(lock.url, {
            method: 'POST',
            headers,
            body: JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
          });
          const callRes = await fetch(lock.url, {
            method: 'POST',
            headers,
            body: JSON.stringify({
              jsonrpc: '2.0',
              id: 2,
              method: 'tools/call',
              params: {
                name: 'ide_get_diagnostics',
                arguments: { path: 'src/broken-mcp.ts' },
              },
            }),
          });
          if (callRes.status !== 200) {
            throw new Error('tools/call failed: HTTP ' + callRes.status);
          }
          const body = await callRes.json();
          process.stdout.write(JSON.stringify({ sessionId, protoVer, body }));
        })().catch((err) => {
          console.error(err);
          process.exit(1);
        });
      `;

      const rawStdout = execFileSync(process.execPath, ['-e', externalAgentScript], {
        cwd: fixture.rootDir,
        encoding: 'utf8',
        env: { ...process.env, DC_MCP_LOCKFILE: lockfilePath },
        timeout: 20_000,
      });

      const externalResult = JSON.parse(rawStdout) as {
        protoVer: string;
        body: { result?: { isError?: boolean; content?: { text?: string }[] } };
      };
      expect(externalResult.protoVer).toBe('2025-11-25');
      expect(externalResult.body.result?.isError).not.toBe(true);
      const diagText = (externalResult.body.result?.content ?? [])
        .map((c) => c.text ?? '')
        .join('\n');
      expect(diagText).toContain('broken-mcp.ts');
      expect(diagText.toLowerCase()).toMatch(/string|number|not assignable/);

      // Verify IDE MCP status popover recorded the external client and `ide_get_diagnostics` call
      await app.evalAsync(`document.querySelector('#dc-mcp-status-pill')?.click();`);
      await app.waitFor(
        `
          const clients = (document.querySelector('#dc-mcp-connected-clients')?.textContent || '');
          const callLog = (document.querySelector('#dc-mcp-call-log')?.textContent || '');
          return clients.includes('external-terminal-agent') && callLog.includes('ide_get_diagnostics');
        `,
        {},
        15_000,
        200,
      );

      console.log(
        `[acceptance-gate-s3] ${JSON.stringify({
          elapsedMs: Date.now() - t0,
          manualInterventions,
          protocolVersion: externalResult.protoVer,
          lspDiagnosticCount: lspDiagCount,
          costUsd: 0,
        })}`,
      );
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });

  test('Scenario 4: Mid-flight cancel during multi-file edit + checkpoint rollback restores byte-identical disk state', async () => {
    test.setTimeout(180_000);
    const t0 = Date.now();
    let manualInterventions = 0;

    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-p030-s4-');
    const originalMath = fixture.readFile('src/math.ts');
    const originalApp = fixture.readFile('src/app.ts');
    const originalMathHash = sha256(originalMath);
    const originalAppHash = sha256(originalApp);

    let turnCounter = 0;
    let streamAbortedOnServer = false;
    const activeSlowTimers: NodeJS.Timeout[] = [];

    const fakeLlmServer = http.createServer((req, res) => {
      const chunks: Buffer[] = [];
      req.on('data', (c: Buffer) => chunks.push(c));
      req.on('end', () => {
        if (req.method === 'GET' || (req.url ?? '').includes('/models')) {
          const modelsBody = JSON.stringify({
            object: 'list',
            data: [{ id: 'qwen2.5-coder:14b', object: 'model', owned_by: 'local-accept-s4' }],
          });
          res.writeHead(200, {
            'Content-Type': 'application/json',
            'Content-Length': Buffer.byteLength(modelsBody),
          });
          res.end(modelsBody);
          return;
        }

        const currentTurn = turnCounter++;
        if (currentTurn === 0) {
          // Run 1, Turn 0: propose multi-file edits touching BOTH `src/math.ts` and `src/app.ts`
          const sseBody = buildSseBody([
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Proposing multi-file edits to src/math.ts and src/app.ts.',
                    tool_calls: [
                      {
                        index: 0,
                        id: 's4-edit-math',
                        type: 'function',
                        function: {
                          name: 'edit_file',
                          arguments: JSON.stringify({
                            file_path: 'src/math.ts',
                            old_string: 'return a + b;',
                            new_string: 'return a + b + 100; // temporary multi-file edit 1',
                          }),
                        },
                      },
                      {
                        index: 1,
                        id: 's4-edit-app',
                        type: 'function',
                        function: {
                          name: 'edit_file',
                          arguments: JSON.stringify({
                            file_path: 'src/app.ts',
                            old_string: 'const sum = add(20, 22);',
                            new_string: 'const sum = add(20, 22) + 1; // temporary multi-file edit 2',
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
              usage: { prompt_tokens: 100, completion_tokens: 75, total_tokens: 175 },
            },
          ]);
          res.writeHead(200, {
            'Content-Type': 'text/event-stream; charset=utf-8',
            'Cache-Control': 'no-cache',
            'Content-Length': Buffer.byteLength(sseBody),
          });
          res.end(sseBody);
        } else if (currentTurn === 1) {
          // Run 1, Turn 1: finish Run 1 cleanly so user can apply multi-file change set with checkpoint
          const sseBody = buildSseBody([
            {
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Staged multi-file edits for src/math.ts and src/app.ts.',
                  },
                  finish_reason: null,
                },
              ],
            },
            {
              choices: [{ index: 0, delta: {}, finish_reason: 'stop' }],
              usage: { prompt_tokens: 150, completion_tokens: 20, total_tokens: 170 },
            },
          ]);
          res.writeHead(200, {
            'Content-Type': 'text/event-stream; charset=utf-8',
            'Cache-Control': 'no-cache',
            'Content-Length': Buffer.byteLength(sseBody),
          });
          res.end(sseBody);
        } else {
          // Run 2 (Turn 2+): Hold stream open emitting slow chunks so we cancel genuinely mid-stream!
          res.writeHead(200, {
            'Content-Type': 'text/event-stream; charset=utf-8',
            'Cache-Control': 'no-cache',
            Connection: 'keep-alive',
          });
          res.write(
            `data: ${JSON.stringify({
              choices: [
                {
                  index: 0,
                  delta: {
                    role: 'assistant',
                    content: 'Starting second multi-file refactoring pass...',
                  },
                  finish_reason: null,
                },
              ],
            })}\n\n`,
          );
          const tick = setInterval(() => {
            if (!res.writableEnded) {
              res.write(
                `data: ${JSON.stringify({
                  choices: [{ index: 0, delta: { content: ' working...' }, finish_reason: null }],
                })}\n\n`,
              );
            }
          }, 500);
          activeSlowTimers.push(tick);
          req.on('close', () => {
            streamAbortedOnServer = true;
            clearInterval(tick);
          });
        }
      });
    });

    await new Promise<void>((resolve) => fakeLlmServer.listen(0, '127.0.0.1', () => resolve()));
    const addr = fakeLlmServer.address();
    const llmPort = typeof addr === 'object' && addr ? addr.port : 0;

    let app: DesktopAppSession | null = null;
    try {
      const initialProvidersJson = JSON.stringify(
        [
          {
            id: 'local-accept-s4',
            kind: 'localOpenAi',
            label: 'Local Acceptance S4',
            model: 'qwen2.5-coder:14b',
            baseUrl: `http://127.0.0.1:${llmPort}`,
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

      // Open AI Agent panel
      await app.evalAsync(
        `
          const btn = document.querySelector('button[aria-label="AI Agent Mode and Code Review"]');
          if (!btn) throw new Error('AI Agent stripe button not found');
          if (btn.getAttribute('aria-pressed') !== 'true') btn.click();
        `,
      );
      await app.waitFor(
        `
          const input = document.querySelector('#dc-ag-goal-input');
          const prov = document.querySelector('#dc-ag-provider');
          return !!input && !!prov && (prov.textContent || '').includes('Local Acceptance S4');
        `,
        {},
        15_000,
      );

      // Phase A: Run multi-file edit touching BOTH `src/math.ts` and `src/app.ts` and apply with checkpoint
      await app.evalAsync(
        `
          const input = document.querySelector('#dc-ag-goal-input');
          input.value = 'Update both src/math.ts and src/app.ts';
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
      manualInterventions += 1;

      const phaseADeadline = Date.now() + 45_000;
      let phaseACompleted = false;
      while (Date.now() < phaseADeadline) {
        const state = await app.evalAsync<{ status: string | null; approved: boolean }>(
          `
            const panel = document.querySelector('dc-ai-agent-panel');
            const status = panel?.querySelector('.dc-ag-pill[data-status]')?.getAttribute('data-status') ?? null;
            const approval = panel?.querySelector('.dc-ag-approval');
            if (approval) {
              const approveBtn = Array.from(approval.querySelectorAll('button')).find((b) =>
                (b.textContent || '').includes('Approve'),
              );
              if (approveBtn && !approveBtn.disabled) {
                approveBtn.click();
                return { status, approved: true };
              }
            }
            return { status, approved: false };
          `,
        );
        if (state.approved) manualInterventions += 1;
        if (state.status === 'completed') {
          phaseACompleted = true;
          break;
        }
        await new Promise((r) => setTimeout(r, 200));
      }
      expect(phaseACompleted).toBe(true);

      // Apply BOTH edited files via Diff Review -> creates Local History pre-apply checkpoint!
      await app.evalAsync(`document.querySelector('#dc-ag-tab-diffReview')?.click();`);
      await app.waitFor(
        `
          const txt = document.querySelector('dc-ai-agent-panel')?.textContent || '';
          return txt.includes('src/math.ts') && txt.includes('src/app.ts');
        `,
        {},
        10_000,
      );
      await app.evalAsync(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          Array.from(panel.querySelectorAll('button'))
            .find((b) => (b.textContent || '').includes('Keep All'))
            ?.click();
        `,
      );
      await app.waitFor(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          const applyBtn = Array.from(panel.querySelectorAll('button')).find((b) =>
            (b.textContent || '').includes('Apply Accepted'),
          );
          if (!applyBtn || applyBtn.disabled) return false;
          applyBtn.click();
          return true;
        `,
        {},
        10_000,
      );
      manualInterventions += 1;

      const writeDeadline = Date.now() + 10_000;
      while (
        Date.now() < writeDeadline &&
        (!fixture.readFile('src/math.ts').includes('temporary multi-file edit 1') ||
          !fixture.readFile('src/app.ts').includes('temporary multi-file edit 2'))
      ) {
        await new Promise((r) => setTimeout(r, 150));
      }
      expect(fixture.readFile('src/math.ts')).toContain('temporary multi-file edit 1');
      expect(fixture.readFile('src/app.ts')).toContain('temporary multi-file edit 2');

      // Phase B: Trigger a second pass and CANCEL MID-STREAM via the real Stop button!
      await app.evalAsync(`document.querySelector('#dc-ag-tab-agent')?.click();`);
      await app.waitFor(`return !!document.querySelector('#dc-ag-goal-input');`, {}, 10_000);
      await app.evalAsync(
        `
          const input = document.querySelector('#dc-ag-goal-input');
          input.value = 'Continue multi-file refactoring pass 2';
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

      // Wait for live streaming text from Turn 2, then hit Stop / Cancel mid-flight!
      await app.waitFor(
        `
          const txt = document.querySelector('dc-ai-agent-panel')?.textContent || '';
          return txt.includes('Starting second multi-file refactoring pass');
        `,
        {},
        15_000,
        150,
      );

      await app.evalAsync(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          const stopBtn = Array.from(panel.querySelectorAll('button')).find((b) => {
            const t = (b.textContent || '').trim();
            return (t === 'Stop' || t === 'Cancel') && !b.disabled;
          });
          if (!stopBtn) throw new Error('Active Stop/Cancel button not found during mid-flight stream');
          stopBtn.click();
        `,
      );
      manualInterventions += 1;

      await app.waitFor(
        `
          const status = document.querySelector('dc-ai-agent-panel .dc-ag-pill[data-status]')?.getAttribute('data-status');
          return status === 'cancelled';
        `,
        {},
        15_000,
        150,
      );

      // Phase C: Rollback to the Pre-Apply Checkpoint -> verify BOTH files byte-identical (SHA-256)
      await app.waitFor(
        `
          const panel = document.querySelector('dc-ai-agent-panel');
          const rollbackBtn =
            Array.from(panel.querySelectorAll('button')).find((b) =>
              (b.textContent || '').includes('Rollback to here'),
            ) ||
            Array.from(panel.querySelectorAll('.dc-ag-cp-row button')).find((b) =>
              (b.textContent || '').includes('Restore'),
            );
          if (!rollbackBtn) return false;
          rollbackBtn.click();
          return true;
        `,
        {},
        10_000,
      );
      manualInterventions += 1;

      const restoreDeadline = Date.now() + 10_000;
      while (
        Date.now() < restoreDeadline &&
        (fixture.readFile('src/math.ts') !== originalMath ||
          fixture.readFile('src/app.ts') !== originalApp)
      ) {
        await new Promise((r) => setTimeout(r, 150));
      }

      const restoredMath = fixture.readFile('src/math.ts');
      const restoredApp = fixture.readFile('src/app.ts');
      expect(restoredMath).toBe(originalMath);
      expect(restoredApp).toBe(originalApp);
      expect(sha256(restoredMath)).toBe(originalMathHash);
      expect(sha256(restoredApp)).toBe(originalAppHash);
      expect(fixture.git(['status', '--porcelain'])).toBe('');

      console.log(
        `[acceptance-gate-s4] ${JSON.stringify({
          elapsedMs: Date.now() - t0,
          manualInterventions,
          streamAbortedOnServer,
          filesRestoredByteIdentical: 2,
          costUsd: 0,
        })}`,
      );
    } finally {
      for (const timer of activeSlowTimers) {
        clearInterval(timer);
      }
      await app?.close();
      fakeLlmServer.close();
      fixture.cleanup();
    }
  });
});
