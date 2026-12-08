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
});
