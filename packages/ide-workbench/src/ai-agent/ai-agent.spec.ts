import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import { AiAgentPanelComponent } from './ai-agent-panel.component';
import {
  AI_AGENT_BACKEND_API,
  AiAgentBackendApi,
  BackendAgentEvent,
  BackendAiChangeSet,
} from './ai-agent.models';
import { AiAgentService } from './ai-agent.service';

async function flushMicrotasks(): Promise<void> {
  await new Promise((resolve) => setTimeout(resolve, 0));
}

function createFakeAiAgentBackend(overrides?: Partial<AiAgentBackendApi>): {
  backend: AiAgentBackendApi;
  calls: {
    approvals: { sessionId: string; callId: string; approved: boolean }[];
    applied: { workspaceRoot: string; changeSet: BackendAiChangeSet }[];
    restored: { workspaceRoot: string; checkpointId: string }[];
  };
} {
  const calls = {
    approvals: [] as { sessionId: string; callId: string; approved: boolean }[],
    applied: [] as { workspaceRoot: string; changeSet: BackendAiChangeSet }[],
    restored: [] as { workspaceRoot: string; checkpointId: string }[],
  };

  const sampleChangeSet: BackendAiChangeSet = {
    id: 'cs-real-1',
    title: 'Add guard check',
    description: 'Staged by fake live backend',
    createdAtMs: 1_733_600_000_000,
    files: [
      {
        filePath: 'src/math.ts',
        originalContent: 'export const add = (a: number, b: number) => a + b;\n',
        proposedContent:
          'export const add = (a: number, b: number) => a + b;\nexport const mul = (a: number, b: number) => a * b;\n',
        addedLines: 1,
        removedLines: 0,
        status: 'pending',
        hunks: [
          {
            id: 'h-1',
            oldStart: 1,
            oldLines: 1,
            newStart: 1,
            newLines: 2,
            oldText: 'export const add = (a: number, b: number) => a + b;\n',
            newText:
              'export const add = (a: number, b: number) => a + b;\nexport const mul = (a: number, b: number) => a * b;\n',
            status: 'pending',
          },
        ],
      },
    ],
  };

  const backend: AiAgentBackendApi = {
    listProviders: async () => [
      {
        id: 'local-test',
        kind: 'localOpenAi',
        label: 'Local Test LLM',
        model: 'qwen2.5-coder:14b',
        baseUrl: 'http://127.0.0.1:11434',
        apiKeyEnvVar: null,
        enabled: true,
        ready: true,
        hasCredentials: false,
      },
    ],
    getSandboxStatus: async () => ({
      available: true,
      backend: 'macOsSeatbelt',
      label: 'macOS Seatbelt',
      isolatesFilesystem: true,
      isolatesNetwork: true,
      detail: 'Active',
    }),
    runAgent: async (request, onEvent: (ev: BackendAgentEvent) => void) => {
      onEvent({
        kind: 'planUpdated',
        steps: [
          { id: 's-1', title: 'Inspect workspace', status: 'completed', tool: 'readFile' },
          { id: 's-2', title: 'Propose edit', status: 'inProgress', tool: 'proposeEdit' },
        ],
      });
      onEvent({
        kind: 'toolCallRequested',
        call: {
          id: 'call-edit-1',
          tool: 'proposeEdit',
          arguments: { file_path: 'src/math.ts' },
          approved: false,
        },
      });
      onEvent({ kind: 'changeSetProposed', changeSet: sampleChangeSet });
      return {
        plan: [
          { id: 's-1', title: 'Inspect workspace', status: 'completed', tool: 'readFile' },
          { id: 's-2', title: 'Propose edit', status: 'completed', tool: 'proposeEdit' },
        ],
        events: [],
        changeSet: sampleChangeSet,
        budget: { usedTokens: 420, maxTokens: 32_768, excludedByIgnore: 1, redactedSecrets: 0 },
        usage: { totalTokens: 420 },
        blockedTools: [],
        cancelled: false,
        assistantSummary: `Completed: ${request.goal}`,
      };
    },
    respondApproval: async (sessionId, callId, approved) => {
      calls.approvals.push({ sessionId, callId, approved });
      return true;
    },
    cancelAgent: async () => true,
    applyChangeSet: async (workspaceRoot, changeSet) => {
      calls.applied.push({ workspaceRoot, changeSet });
      return {
        id: 'cp-backend-1',
        label: 'Before AI Apply',
        createdAtMs: 1_733_600_000_500,
        files: [{ relativePath: 'src/math.ts', existedBefore: true }],
      };
    },
    restoreCheckpoint: async (workspaceRoot, checkpointId) => {
      calls.restored.push({ workspaceRoot, checkpointId });
      return 1;
    },
    runCodeReview: async (request) => [
      {
        id: 'rev-live-1',
        filePath: `${request.workspaceRoot}/src/math.ts`,
        relPath: 'src/math.ts',
        line: 1,
        category: 'security',
        severity: 'high',
        title: `Scope ${request.scope}: validate inputs`,
        description: 'Validate numeric bounds.',
        suggestedFix: 'Assert Number.isFinite(a) && Number.isFinite(b).',
        status: 'open',
      },
    ],
    askCodebase: async (request) => ({
      question: request.question,
      answer: 'Theme tokens are defined in packages/ui-kit.',
      citations: [
        {
          filePath: 'packages/ui-kit/src/theme.service.ts',
          line: 42,
          snippet: 'ThemeService syncs data-dc-theme',
        },
      ],
      budget: { usedTokens: 120, maxTokens: 32_768, excludedByIgnore: 0, redactedSecrets: 1 },
    }),
    ...overrides,
  };

  return { backend, calls };
}

describe('AI Agent Mode, Multi-File Diff Review, Code Review & Codebase Q&A (Backend-Driven Behavior)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('starts empty on Desktop without seed data, streams backend events, applies change-sets, and restores checkpoints', async () => {
    let releaseAgent!: () => void;
    const { backend, calls } = createFakeAiAgentBackend({
      runAgent: async (request, onEvent) => {
        onEvent({
          kind: 'toolCallRequested',
          call: {
            id: 'call-cmd-1',
            tool: 'runShellCommand',
            arguments: { command: 'pnpm', args: ['test'] },
            approved: false,
          },
        });
        await new Promise<void>((resolve) => {
          releaseAgent = resolve;
        });
        const cs: BackendAiChangeSet = {
          id: 'cs-real-2',
          title: request.goal,
          description: 'Backend diff',
          createdAtMs: 1_733_600_000_000,
          files: [
            {
              filePath: 'src/math.ts',
              originalContent: 'export const a = 1;\n',
              proposedContent: 'export const a = 2;\n',
              addedLines: 1,
              removedLines: 1,
              status: 'pending',
              hunks: [
                {
                  id: 'h-2',
                  oldStart: 1,
                  oldLines: 1,
                  newStart: 1,
                  newLines: 1,
                  oldText: 'export const a = 1;\n',
                  newText: 'export const a = 2;\n',
                  status: 'pending',
                },
              ],
            },
          ],
        };
        onEvent({ kind: 'changeSetProposed', changeSet: cs });
        return {
          plan: [],
          events: [],
          changeSet: cs,
          budget: { usedTokens: 512, maxTokens: 32_768, excludedByIgnore: 0, redactedSecrets: 0 },
          usage: { totalTokens: 512 },
          blockedTools: [],
          cancelled: false,
          assistantSummary: 'Live run completed.',
        };
      },
    });

    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AI_AGENT_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(AiAgentService);
    await flushMicrotasks();

    // Zero browser seed leakage when live backend is connected
    expect(service.isLiveMode()).toBe(true);
    expect(service.planSteps()).toEqual([]);
    expect(service.changeSetFiles()).toEqual([]);
    expect(service.checkpoints()).toEqual([]);
    expect(service.activeProviderId()).toBe('local-test');

    service.setWorkspaceRoot('/tmp/ws-agent');
    service.setWorkspaceTrusted(false);
    service.runGoal('Harden keymap conflict check');
    await flushMicrotasks();

    // Restricted Mode refuses approving command tools even when backend requests approval
    expect(service.runStatus()).toBe('awaitingApproval');
    expect(service.approvePendingTool()).toBe(false);
    expect(service.runStatus()).toBe('blocked');
    expect(calls.approvals.length).toBe(0);

    // Trust workspace -> approval forwards to Rust backend
    service.setWorkspaceTrusted(true);
    expect(service.approvePendingTool()).toBe(true);
    expect(calls.approvals.length).toBe(1);
    expect(calls.approvals[0]).toMatchObject({ callId: 'call-cmd-1', approved: true });

    releaseAgent();
    await flushMicrotasks();

    expect(service.runStatus()).toBe('completed');
    expect(service.changeSetFiles().length).toBe(1);
    expect(service.changeSetFiles()[0]?.relPath).toBe('src/math.ts');

    // Keep all & apply atomically via backend -> creates real checkpoint -> restore delegates to backend
    service.keepAll();
    expect(await service.applyAcceptedChanges()).toBe(true);
    expect(calls.applied.length).toBe(1);
    expect(service.checkpoints()[0]?.id).toBe('cp-backend-1');

    expect(service.restoreCheckpoint('cp-backend-1')).toBe(true);
    await flushMicrotasks();
    expect(calls.restored).toEqual([
      { workspaceRoot: '/tmp/ws-agent', checkpointId: 'cp-backend-1' },
    ]);
    expect(service.checkpoints()[0]?.restored).toBe(true);
  });

  it('delegates live code review and codebase Q&A to the backend and tracks secret redactions', async () => {
    const { backend } = createFakeAiAgentBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AI_AGENT_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(AiAgentService);
    await flushMicrotasks();
    service.setWorkspaceRoot('/tmp/ws-review');

    service.runReview('branchVsBase');
    await flushMicrotasks();
    expect(service.reviewFindings().length).toBe(1);
    expect(service.reviewFindings()[0]?.id).toBe('rev-live-1');
    expect(service.applySuggestedFix('rev-live-1')).toBe(true);
    expect(service.reviewFindings()[0]?.status).toBe('applied');

    service.askCodebase('Where are theme tokens defined?');
    await flushMicrotasks();
    expect(service.qaHistory().length).toBe(1);
    expect(service.qaHistory()[0]?.citations[0]?.relPath).toBe(
      'packages/ui-kit/src/theme.service.ts',
    );
    expect(service.qaHistory()[0]?.secretRedactionsCount).toBe(1);
    expect(service.tokenBudget().redactedSecretsCount).toBe(1);
  });

  it('renders <dc-ai-agent-panel> in live Desktop mode and emits openDiffReview for backend-staged diffs', async () => {
    const { backend } = createFakeAiAgentBackend();
    TestBed.configureTestingModule({
      imports: [AiAgentPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AI_AGENT_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(AiAgentService);
    await flushMicrotasks();
    service.setWorkspaceRoot('/tmp/ws-ui');
    service.runGoal('Add multiply helper');
    await flushMicrotasks();

    const fixture = TestBed.createComponent(AiAgentPanelComponent);
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).toContain('AI Agent');
    expect(text).toContain('Live');
    expect(text).toContain('Local Test LLM');

    const emitted: string[] = [];
    fixture.componentInstance.openDiffReview.subscribe((req) => {
      emitted.push(req.relPath);
    });
    const firstFile = fixture.componentInstance.selectedChangeFile();
    expect(firstFile?.relPath).toBe('src/math.ts');
    if (firstFile) {
      fixture.componentInstance.emitDiffReview(firstFile);
    }
    expect(emitted).toEqual(['src/math.ts']);
  });

  it('supports Agent-Loop v2 Plan Mode approval, Budget extend, streaming thinking/args, approval preview, and session rollback', async () => {
    let releasePlan!: () => void;
    let releaseBudget!: () => void;
    const planActions: string[] = [];
    const budgetActions: boolean[] = [];
    const rollbacks: string[] = [];

    const { backend } = createFakeAiAgentBackend({
      runAgent: async (request, onEvent) => {
        expect(request.mode).toBe('plan');
        onEvent({ kind: 'thinkingDelta', text: 'Analyzing src/math.ts...' });
        onEvent({ kind: 'messageDelta', text: 'Tok' });
        onEvent({
          kind: 'toolCallArgumentsDelta',
          callId: 'c-edit-1',
          toolName: 'edit_file',
          argumentsDelta: '{"file_path":"src/math.ts"}',
        });
        onEvent({
          kind: 'planApprovalRequested',
          summary: 'Update math helper with multiply function',
          steps: [{ id: 'ps-1', title: 'Edit src/math.ts', status: 'pending', tool: 'editFile' }],
        });
        await new Promise<void>((resolve) => {
          releasePlan = resolve;
        });
        onEvent({
          kind: 'planApproved',
          steps: [
            { id: 'ps-1', title: 'Edit src/math.ts', status: 'inProgress', tool: 'editFile' },
          ],
        });
        onEvent({
          kind: 'toolCallRequested',
          call: {
            id: 'c-edit-1',
            tool: 'editFile',
            arguments: { file_path: 'src/math.ts' },
            approved: false,
            approvalPreview: '--- a/src/math.ts\n+++ b/src/math.ts\n+export const mul = 2;',
          },
        });
        onEvent({
          kind: 'budgetExceeded',
          reason: 'Token budget reached (1000 / 1000 tokens)',
          status: {
            usedTokens: 1000,
            maxTokens: 1000,
            usedCostUsd: 0.005,
            maxCostUsd: 5.0,
            costKnown: true,
            elapsedSecs: 3,
            maxDurationSecs: 600,
            turns: 2,
            contextTokensEstimate: 1000,
            contextWindow: 200_000,
            compactionsCount: 0,
            cacheReadTokens: 0,
            cacheCreationTokens: 0,
            thinkingTokens: 50,
          },
        });
        await new Promise<void>((resolve) => {
          releaseBudget = resolve;
        });
        onEvent({ kind: 'sessionPersisted', sessionId: request.sessionId });
        return {
          sessionId: request.sessionId,
          mode: 'execute',
          planState: 'approved',
          plan: [{ id: 'ps-1', title: 'Edit src/math.ts', status: 'completed', tool: 'editFile' }],
          events: [],
          changeSet: null,
          budget: { usedTokens: 1200, maxTokens: 101_000, excludedByIgnore: 0, redactedSecrets: 0 },
          usage: { totalTokens: 1200 },
          blockedTools: [],
          cancelled: false,
          assistantSummary: 'Completed plan execution.',
          transcript: [
            {
              id: 'msg-1',
              kind: 'assistant',
              timestampMs: 1_733_600_000_000,
              text: 'Applied edit to src/math.ts.',
              checkpointId: 'cp-v2-1',
            },
          ],
          checkpoints: [
            {
              id: 'cp-v2-1',
              label: 'Before Apply',
              createdAtMs: 1_733_600_000_000,
              files: [{ relativePath: 'src/math.ts', existedBefore: true }],
              sessionId: request.sessionId,
              messageId: 'msg-1',
            },
          ],
        };
      },
      respondPlan: async (_sid, action) => {
        planActions.push(action);
        releasePlan();
        return true;
      },
      respondBudget: async (_sid, cont) => {
        budgetActions.push(cont);
        releaseBudget();
        return true;
      },
      listSessions: async () => [],
      rollbackToCheckpoint: async (_ws, cpId) => {
        rollbacks.push(cpId);
        return { checkpointId: cpId, restoredFiles: 1, session: null };
      },
    });

    TestBed.configureTestingModule({
      imports: [AiAgentPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AI_AGENT_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(AiAgentService);
    await flushMicrotasks();
    service.setWorkspaceRoot('/tmp/ws-v2');
    service.setAgentMode('plan');
    service.runGoal('Add multiply helper');
    await flushMicrotasks();

    const fixture = TestBed.createComponent(AiAgentPanelComponent);
    fixture.detectChanges();

    expect(service.runStatus()).toBe('awaitingPlanApproval');
    expect(service.agentMode()).toBe('plan');
    expect(service.streamingThinkingText()).toContain('Analyzing src/math.ts');
    expect(service.streamingAssistantText()).toBe('Tok');
    expect(service.statusMessage()).not.toBe('Tok');
    expect(service.streamingToolArgsByCallId()['c-edit-1']?.toolName).toBe('edit_file');
    expect(fixture.nativeElement.textContent as string).toContain('Plan Approval Required');

    expect(service.approvePlan()).toBe(true);
    expect(service.agentMode()).toBe('execute');
    await flushMicrotasks();
    fixture.detectChanges();

    expect(planActions).toEqual(['approve']);
    expect(service.agentMode()).toBe('execute');
    expect(service.streamingToolArgsByCallId()['c-edit-1']).toBeUndefined();
    expect(service.runStatus()).toBe('budgetPaused');
    expect(fixture.nativeElement.textContent as string).toContain('Budget Limit Reached');
    expect(fixture.nativeElement.textContent as string).toContain('+export const mul = 2;');

    // Verify Budget config UI control is wired to setBudgetConfig
    fixture.componentInstance.showBudgetSettings.set(true);
    fixture.detectChanges();
    const tokensInput = fixture.nativeElement.querySelector(
      '#dc-ag-budget-tokens',
    ) as HTMLInputElement | null;
    expect(tokensInput).not.toBeNull();
    if (tokensInput) {
      tokensInput.value = '500000';
      tokensInput.dispatchEvent(new Event('change'));
    }
    expect(service.budgetConfig().maxTokens).toBe(500_000);

    expect(service.extendBudget()).toBe(true);
    await flushMicrotasks();
    fixture.detectChanges();

    expect(budgetActions).toEqual([true]);
    expect(service.runStatus()).toBe('completed');
    expect(fixture.nativeElement.textContent as string).toContain('Rollback to here');

    expect(await service.rollbackToCheckpoint('cp-v2-1')).toBe(true);
    expect(rollbacks).toEqual(['cp-v2-1']);
  });

  it('Prompt 013: runs an ACP agent session in the unified panel with streaming, permission approval, diff review, Follow Agent, and mode switch', async () => {
    let acpListener: ((ev: import('./ai-agent.models').AcpEvent) => void) | null = null;
    const permissionDecisions: { requestId: string; optionId: string | null }[] = [];
    const modeChanges: string[] = [];
    const promptsSent: { prompt: string; attachments: number }[] = [];

    const baseSession: import('./ai-agent.models').AcpSessionInfo = {
      sessionId: 'acp-sess-1',
      acpSessionId: 'proto-sess-1',
      agentId: 'fake-acp',
      agentName: 'Fake ACP Agent',
      agentVersion: '0.1.0',
      workspaceRoot: '/tmp/ws-acp',
      status: 'ready',
      modes: [
        { id: 'code', name: 'Code', description: 'Edit mode' },
        { id: 'ask', name: 'Ask', description: 'Read-only mode' },
      ],
      currentModeId: 'code',
      configOptions: [],
      availableCommands: [],
      supportsLoadSession: true,
      supportsEmbeddedContext: true,
      supportsImage: false,
      forwardedMcpServers: ['local-mcp'],
      stderrTail: [],
    };

    const { backend } = createFakeAiAgentBackend({
      listAcpAgents: async () => [
        {
          id: 'fake-acp',
          name: 'Fake ACP Agent',
          description: 'Test ACP Agent',
          version: '0.1.0',
          source: 'projectConfig',
          command: '/tmp/dc-fake-acp-agent',
          args: [],
          env: {},
          installed: true,
          available: true,
          resolvedBinary: '/tmp/dc-fake-acp-agent',
          installHint: '',
          homepage: null,
          requiresRuntime: null,
          runtimeAvailable: true,
          requiresWorkspaceTrust: true,
        },
      ],
      startAcpSession: async (sessionId, _request, onEvent) => {
        acpListener = onEvent;
        return { ...baseSession, sessionId };
      },
      sendAcpPrompt: async (sessionId, prompt, attachments) => {
        promptsSent.push({ prompt, attachments: attachments?.length ?? 0 });
        acpListener?.({
          kind: 'thoughtDelta',
          sessionId,
          text: 'Inspecting src/math.ts via ACP...',
        });
        acpListener?.({
          kind: 'planUpdated',
          sessionId,
          steps: [
            {
              id: 'p1',
              content: 'Update src/math.ts',
              priority: 'high',
              status: 'in_progress',
            },
          ],
        });
        acpListener?.({
          kind: 'toolCall',
          sessionId,
          call: {
            toolCallId: 'tc-acp-1',
            title: 'Write src/math.ts',
            name: 'fs/write_text_file',
            kind: 'edit',
            status: 'in_progress',
            locations: [{ path: '/tmp/ws-acp/src/math.ts', relPath: 'src/math.ts', line: 3 }],
            diffs: [],
            terminalIds: [],
            textPreview: null,
            rawInputPreview: null,
            rawOutputPreview: null,
          },
        });
        acpListener?.({
          kind: 'diffReported',
          sessionId,
          diff: {
            path: '/tmp/ws-acp/src/math.ts',
            relPath: 'src/math.ts',
            oldText: 'export const a = 1;\n',
            newText: 'export const a = 1;\nexport const b = 2;\n',
            addedLines: 1,
            removedLines: 0,
            toolCallId: 'tc-acp-1',
          },
        });
        acpListener?.({
          kind: 'fileLocationTouched',
          sessionId,
          path: '/tmp/ws-acp/src/math.ts',
          relPath: 'src/math.ts',
          line: 3,
        });
        acpListener?.({
          kind: 'permissionRequested',
          sessionId,
          request: {
            requestId: 'perm-1',
            sessionId,
            toolCallId: 'tc-acp-1',
            title: 'Write src/math.ts',
            toolName: 'fs/write_text_file',
            kind: 'edit',
            preview: 'src/math.ts (+1/-0)',
            options: [
              { optionId: 'allow_once', name: 'Allow once', kind: 'allow_once' },
              { optionId: 'reject_once', name: 'Reject', kind: 'reject_once' },
            ],
          },
        });
        return {
          sessionId,
          stopReason: 'end_turn',
          usage: {
            usedTokens: 120,
            contextWindow: 128000,
            costAmount: 0.001,
            costCurrency: 'USD',
          },
        };
      },
      respondAcpPermission: async (sessionId, requestId, optionId) => {
        permissionDecisions.push({ requestId, optionId });
        acpListener?.({
          kind: 'messageDelta',
          sessionId,
          text: 'Updated src/math.ts via ACP.',
        });
        return true;
      },
      setAcpMode: async (sessionId, modeId) => {
        modeChanges.push(modeId);
        return { ...baseSession, sessionId, currentModeId: modeId };
      },
      stopAcpSession: async () => true,
    });

    TestBed.configureTestingModule({
      imports: [AiAgentPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AI_AGENT_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(AiAgentService);
    await flushMicrotasks();
    service.setWorkspaceRoot('/tmp/ws-acp');
    await service.refreshAcpAgents();

    const fixture = TestBed.createComponent(AiAgentPanelComponent);
    const openedLocations: { filePath: string; line: number }[] = [];
    fixture.componentInstance.openLocation.subscribe((loc) =>
      openedLocations.push({ filePath: loc.filePath, line: loc.line }),
    );
    fixture.detectChanges();

    expect(service.acpAgents().length).toBe(1);
    service.selectAgentBackend('fake-acp');
    service.addAcpAttachment({
      kind: 'file',
      path: 'src/math.ts',
      name: 'math.ts',
      text: 'export const a = 1;\n',
    });
    fixture.detectChanges();

    service.runGoal('Add export b');
    await flushMicrotasks();
    fixture.detectChanges();

    expect(promptsSent).toEqual([{ prompt: 'Add export b', attachments: 1 }]);
    expect(service.pendingAcpPermission()?.requestId).toBe('perm-1');
    expect(service.changeSetFiles().length).toBe(1);
    expect(service.changeSetFiles()[0]?.relPath).toBe('src/math.ts');
    expect(openedLocations).toContainEqual({ filePath: '/tmp/ws-acp/src/math.ts', line: 3 });

    const permGate = fixture.nativeElement.querySelector('#dc-ag-acp-permission-gate');
    expect(permGate).not.toBeNull();
    const allowBtn = permGate?.querySelector(
      '[data-acp-option-id="allow_once"]',
    ) as HTMLButtonElement | null;
    expect(allowBtn).not.toBeNull();
    allowBtn?.click();
    await flushMicrotasks();
    fixture.detectChanges();

    expect(permissionDecisions).toEqual([{ requestId: 'perm-1', optionId: 'allow_once' }]);
    expect(service.pendingAcpPermission()).toBeNull();
    expect(service.streamingAssistantText()).toContain('Updated src/math.ts via ACP.');

    await service.setAcpMode('ask');
    expect(modeChanges).toEqual(['ask']);
    expect(service.acpSessionInfo()?.currentModeId).toBe('ask');
  });

  it('Prompt 013 Audit Fixes: granular ACP hunks, Reject/Revert disk write, slash commands, boolean config, attachments auto-clear, custom/remote registry CRUD & honest npx labels', async () => {
    let acpListener: ((ev: import('./ai-agent.models').AcpEvent) => void) | null = null;
    const appliedChangeSets: import('./ai-agent.models').BackendAiChangeSet[] = [];
    const savedSettings: import('./ai-agent.models').AcpRegistrySettings[] = [];
    const boolToggles: { configId: string; value: string; isBool: boolean | null | undefined }[] =
      [];

    const baseSession: import('./ai-agent.models').AcpSessionInfo = {
      sessionId: 'acp-audit-1',
      acpSessionId: 'proto-audit-1',
      agentId: 'codex',
      agentName: 'Codex CLI (ACP)',
      agentVersion: '1.0.0',
      workspaceRoot: '/tmp/ws-audit',
      status: 'ready',
      modes: [{ id: 'code', name: 'Code' }],
      currentModeId: 'code',
      configOptions: [
        {
          id: 'auto_lint',
          name: 'Auto Lint',
          kind: 'boolean',
          currentValue: 'false',
          choices: [],
        },
      ],
      availableCommands: [{ name: 'review', description: 'Review current diff' }],
      supportsLoadSession: true,
      supportsEmbeddedContext: true,
      supportsImage: false,
      forwardedMcpServers: [],
      stderrTail: [],
    };

    const { backend } = createFakeAiAgentBackend({
      applyChangeSet: async (_ws, cs) => {
        appliedChangeSets.push(cs);
        return {
          id: 'cp-acp-1',
          label: 'ACP Review',
          createdAtMs: Date.now(),
          files: cs.files.map((f) => ({
            relativePath: f.filePath,
            existedBefore: f.existedBefore ?? true,
            snapshotId: 'snap-1',
          })),
        };
      },
      listAcpAgents: async () => [
        {
          id: 'codex',
          name: 'Codex CLI (ACP)',
          description: 'Codex via npx',
          version: null,
          source: 'builtin',
          command: '/usr/local/bin/npx',
          args: ['-y', '@agentclientprotocol/codex-acp'],
          env: {},
          installed: false,
          available: true,
          resolvedBinary: '/usr/local/bin/npx',
          installHint: 'npm i -g @agentclientprotocol/codex-acp',
          homepage: null,
          requiresRuntime: 'npx',
          runtimeAvailable: true,
          requiresWorkspaceTrust: true,
        },
      ],
      saveAcpRegistrySettings: async (settings) => {
        savedSettings.push(settings);
        return settings;
      },
      fetchAcpPublicRegistry: async () => [
        {
          id: 'registry:acme',
          name: 'Acme Remote Agent',
          description: 'Remote agent from registry',
          version: '2.0.0',
          source: 'remoteRegistry',
          command: 'npx',
          args: ['-y', '@acme/acp'],
          env: {},
          installed: false,
          available: true,
          resolvedBinary: '/usr/local/bin/npx',
          installHint: 'npx -y @acme/acp',
          homepage: null,
          requiresRuntime: 'npx',
          runtimeAvailable: true,
          requiresWorkspaceTrust: true,
        },
      ],
      startAcpSession: async (sessionId, _req, onEvent) => {
        acpListener = onEvent;
        return { ...baseSession, sessionId };
      },
      sendAcpPrompt: async (sessionId) => {
        acpListener?.({
          kind: 'diffReported',
          sessionId,
          diff: {
            path: '/tmp/ws-audit/src/app.ts',
            relPath: 'src/app.ts',
            oldText: 'line1\nline2\nline3\nline4\nline5\nline6\n',
            newText: 'line1_mod\nline2\nline3\nline4\nline5\nline6_mod\n',
            addedLines: 2,
            removedLines: 2,
            appliedToDisk: true,
            existedBefore: true,
            hunks: [
              {
                id: 'hunk-1',
                oldStart: 1,
                oldLines: 1,
                newStart: 1,
                newLines: 1,
                oldText: 'line1\n',
                newText: 'line1_mod\n',
              },
              {
                id: 'hunk-2',
                oldStart: 6,
                oldLines: 1,
                newStart: 6,
                newLines: 1,
                oldText: 'line6\n',
                newText: 'line6_mod\n',
              },
            ],
          },
        });
        return { sessionId, stopReason: 'end_turn', usage: null };
      },
      setAcpConfigOption: async (_sid, configId, value, isBool) => {
        boolToggles.push({ configId, value, isBool });
        return [
          {
            id: configId,
            name: 'Auto Lint',
            kind: 'boolean',
            currentValue: value,
            choices: [],
          },
        ];
      },
    });

    TestBed.configureTestingModule({
      imports: [AiAgentPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AI_AGENT_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(AiAgentService);
    await flushMicrotasks();
    service.setWorkspaceRoot('/tmp/ws-audit');
    await service.refreshAcpAgents();

    const fixture = TestBed.createComponent(AiAgentPanelComponent);
    fixture.componentRef.setInput('activeFilePath', '/tmp/ws-audit/src/app.ts');
    const diskSyncs: unknown[] = [];
    fixture.componentInstance.filesModified.subscribe((ev) => diskSyncs.push(ev));
    fixture.detectChanges();

    // 1. Honest `(via npx)` label when installed=false but available=true
    const optText =
      fixture.nativeElement.querySelector('#dc-ag-agent-select option[value="codex"]')
        ?.textContent ?? '';
    expect(optText).toContain('(via npx)');

    service.selectAgentBackend('codex');
    fixture.detectChanges();

    // 2. Attach Active File button adds attachment; sending prompt auto-clears attachments!
    const attachBtn = fixture.nativeElement.querySelector(
      '#dc-ag-acp-attach-active',
    ) as HTMLButtonElement | null;
    expect(attachBtn).not.toBeNull();
    attachBtn?.click();
    fixture.detectChanges();
    expect(service.acpAttachments().length).toBe(1);

    service.runGoal('Update src/app.ts');
    await flushMicrotasks();
    fixture.detectChanges();

    expect(service.acpAttachments().length).toBe(0);
    expect(service.changeSetFiles()[0]?.hunks.length).toBe(2);
    expect(service.changeSetFiles()[0]?.preAppliedOnDisk).toBe(true);
    expect(diskSyncs.length).toBeGreaterThan(0);

    // 3. Slash command chip & boolean config option checkbox rendered and wired
    const cmdBtn = fixture.nativeElement.querySelector(
      '[data-acp-command="review"]',
    ) as HTMLButtonElement | null;
    expect(cmdBtn).not.toBeNull();
    cmdBtn?.click();
    expect(fixture.componentInstance.goalDraft()).toContain('/review ');

    const boolCb = fixture.nativeElement.querySelector(
      '#dc-ag-acp-bool-auto_lint',
    ) as HTMLInputElement | null;
    expect(boolCb).not.toBeNull();
    if (boolCb) {
      boolCb.checked = true;
      boolCb.dispatchEvent(new Event('change'));
    }
    await flushMicrotasks();
    expect(boolToggles).toEqual([{ configId: 'auto_lint', value: 'true', isBool: true }]);

    // 4. Rejecting a pre-applied ACP diff triggers real backend applyChangeSet with preAppliedOnDisk=true
    service.rejectFile(service.changeSetFiles()[0]!.id);
    await flushMicrotasks();
    expect(appliedChangeSets.length).toBe(1);
    expect(appliedChangeSets[0]?.files[0]?.preAppliedOnDisk).toBe(true);
    expect(appliedChangeSets[0]?.files[0]?.status).toBe('rejected');

    // 5. ACP Settings drawer: MCP toggles + adopting remote registry agent + deleting custom agent
    fixture.componentInstance.showAcpSettings.set(true);
    await service.fetchAcpPublicRegistry();
    fixture.detectChanges();

    const adoptBtn = fixture.nativeElement.querySelector(
      '[data-adopt-remote-id="registry:acme"]',
    ) as HTMLButtonElement | null;
    expect(adoptBtn).not.toBeNull();
    adoptBtn?.click();
    await flushMicrotasks();
    fixture.detectChanges();
    expect(savedSettings.some((s) => 'Acme Remote Agent' in s.agentServers)).toBe(true);

    const removeBtn = fixture.nativeElement.querySelector(
      'button[aria-label="Remove custom ACP agent Acme Remote Agent"]',
    ) as HTMLButtonElement | null;
    expect(removeBtn).not.toBeNull();
    removeBtn?.click();
    await flushMicrotasks();
    expect('Acme Remote Agent' in service.acpRegistrySettings().agentServers).toBe(false);
  });

  it('preserves concurrently applied checkpoints when runAgent resolves after the completed stream event', async () => {
    type RunResult = Awaited<ReturnType<AiAgentBackendApi['runAgent']>>;
    let resolveRun!: (value: RunResult) => void;
    const runPromise = new Promise<RunResult>((res) => {
      resolveRun = res;
    });

    const cs: BackendAiChangeSet = {
      id: 'cs-race-1',
      title: 'Add multiply',
      description: 'Add multiply helper',
      createdAtMs: 1_733_600_000_000,
      files: [
        {
          filePath: 'src/math.ts',
          originalContent: 'export const a = 1;\n',
          proposedContent: 'export const a = 1;\nexport const b = 2;\n',
          addedLines: 1,
          removedLines: 0,
          status: 'pending',
          hunks: [
            {
              id: 'h-1',
              oldStart: 1,
              oldLines: 1,
              newStart: 1,
              newLines: 2,
              oldText: 'export const a = 1;\n',
              newText: 'export const a = 1;\nexport const b = 2;\n',
              status: 'pending',
            },
          ],
        },
      ],
    };

    const { backend } = createFakeAiAgentBackend({
      runAgent: async (_req, onEvent) => {
        onEvent({
          kind: 'checkpointCreated',
          checkpoint: {
            id: 'cp-anchor-1',
            label: 'Before message: Add multiply',
            createdAtMs: 1000,
            files: [],
            sessionId: 'sess-race-1',
          },
        });
        onEvent({ kind: 'changeSetProposed', changeSet: cs });
        onEvent({ kind: 'completed', summary: 'Proposed multiply helper.' });
        return runPromise;
      },
      applyChangeSet: async () => ({
        id: 'cp-apply-1',
        label: 'AI Agent: Add multiply',
        createdAtMs: 2000,
        files: [{ relativePath: 'src/math.ts', existedBefore: true, snapshotId: 'snap-1' }],
        sessionId: 'sess-race-1',
      }),
    });

    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AI_AGENT_BACKEND_API, useValue: backend },
      ],
    });
    const service = TestBed.inject(AiAgentService);
    await flushMicrotasks();
    service.setWorkspaceRoot('/tmp/ws-race');

    service.runGoal('Add multiply');
    await flushMicrotasks();

    // User applies accepted changes as soon as `completed` stream event arrives (before runAgent promise returns).
    service.keepAll();
    expect(await service.applyAcceptedChanges()).toBe(true);
    expect(service.checkpoints().map((c) => c.id)).toEqual(['cp-apply-1', 'cp-anchor-1']);

    // Now runAgent resolves with only the anchor checkpoint -> must NOT drop `cp-apply-1`.
    resolveRun({
      sessionId: 'sess-race-1',
      assistantSummary: 'Proposed multiply helper.',
      plan: [],
      events: [],
      usage: { totalTokens: 20 },
      budget: { usedTokens: 20, maxTokens: 10000, excludedByIgnore: 0, redactedSecrets: 0 },
      blockedTools: [],
      cancelled: false,
      checkpoints: [
        {
          id: 'cp-anchor-1',
          label: 'Before message: Add multiply',
          createdAtMs: 1000,
          files: [],
          sessionId: 'sess-race-1',
        },
      ],
    });
    await flushMicrotasks();

    expect(service.checkpoints().map((c) => c.id)).toEqual(['cp-apply-1', 'cp-anchor-1']);
  });
});
