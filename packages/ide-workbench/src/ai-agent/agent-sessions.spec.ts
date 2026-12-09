import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import { describe, expect, it, vi } from 'vitest';
import { WorkbenchServicesStore } from '../services-panel/services-panel.service';
import {
  AGENT_SESSIONS_BACKEND_API,
  AgentSessionGlobalSettings,
  AgentSessionHubEvent,
  AgentSessionsBackendApi,
  CreateAgentSessionRequest,
  CreatePullRequestResult,
  DEFAULT_AGENT_SESSION_SETTINGS,
  InlineReviewCommentRequest,
  ManagedAgentSession,
  ManagedSessionSummary,
  PendingSessionApproval,
  SessionCreatePrRequest,
  SessionGateConfig,
  SessionGateSuiteResult,
  SessionIntegrationResult,
  SessionReviewDiff,
  StartMultiAgentRequest,
  WorktreeDeletionReport,
  createDefaultGateSuite,
} from './agent-sessions.models';
import { AgentSessionsPanelComponent } from './agent-sessions-panel.component';
import { AgentSessionsService } from './agent-sessions.service';
import { AI_AGENT_BACKEND_API, AiAgentBackendApi } from './ai-agent.models';
import { AiAgentService } from './ai-agent.service';

function makeSummary(overrides: Partial<ManagedSessionSummary> = {}): ManagedSessionSummary {
  const now = 1_700_000_000_000;
  return {
    id: 'asess-1',
    title: 'Fix auth bug',
    workspaceRoot: '/workspace/app',
    effectiveRoot: '/config/worktrees/hash/asess-1',
    agentKind: 'acp',
    agentId: 'project:fake-acp',
    agentLabel: 'Fake ACP E2E',
    isolation: 'worktree',
    branchName: 'agent/fix-auth-bug-1',
    worktreePath: '/config/worktrees/hash/asess-1',
    status: 'running',
    statusDetail: null,
    changedFilesCount: 1,
    additions: 5,
    deletions: 1,
    gates: createDefaultGateSuite(DEFAULT_AGENT_SESSION_SETTINGS.defaultGates),
    usedTokens: 1200,
    usedCostUsd: 0.015,
    costKnown: true,
    durationMs: 3200,
    createdAtMs: now,
    updatedAtMs: now + 3200,
    archived: false,
    comparisonGroupId: null,
    entrySource: 'sessionsCenter',
    pullRequestUrl: null,
    ...overrides,
  };
}

function makeFullSession(overrides: Partial<ManagedAgentSession> = {}): ManagedAgentSession {
  const base = makeSummary(overrides);
  return {
    ...base,
    providerId: null,
    model: null,
    acpSessionId: 'acp-1',
    worktreeBasePolicy: 'cleanHead',
    baseCommit: 'abc1234',
    baseBranch: 'main',
    mode: 'execute',
    approvalPolicy: 'ask',
    startedAtMs: base.createdAtMs,
    finishedAtMs: null,
    budgetConfig: { maxTokens: 200_000, maxCostUsd: 2, maxDurationSecs: 600 },
    gateConfig: DEFAULT_AGENT_SESSION_SETTINGS.defaultGates,
    initialPrompt: 'Fix auth bug',
    transcript: [],
    changeSet: null,
    setupOutput: null,
    copiedIgnoredFiles: ['.env'],
    integratedAtMs: null,
    integrationStrategy: null,
    ...overrides,
  };
}

function createFakeBackend(): {
  backend: AgentSessionsBackendApi;
  emit: (ev: AgentSessionHubEvent) => void;
  calls: {
    deleteWorktree: Array<{ sessionId: string; deleteBranch: boolean; force: boolean }>;
    inlineComments: InlineReviewCommentRequest[];
    multiRequests: StartMultiAgentRequest[];
    gates: Array<{ sessionId: string; gates: SessionGateConfig }>;
    sendPrompts: Array<{ workspaceRoot: string; sessionId: string; prompt: string }>;
    acpApprovals: Array<{
      sessionId: string;
      requestId: string;
      optionId: string | null;
      cancelled: boolean;
    }>;
    toolApprovals: Array<{ sessionId: string; callId: string; approved: boolean }>;
  };
} {
  let listener: ((ev: AgentSessionHubEvent) => void) | null = null;
  let storedSettings: AgentSessionGlobalSettings = DEFAULT_AGENT_SESSION_SETTINGS;
  const calls = {
    deleteWorktree: [] as Array<{ sessionId: string; deleteBranch: boolean; force: boolean }>,
    inlineComments: [] as InlineReviewCommentRequest[],
    multiRequests: [] as StartMultiAgentRequest[],
    gates: [] as Array<{ sessionId: string; gates: SessionGateConfig }>,
    sendPrompts: [] as Array<{ workspaceRoot: string; sessionId: string; prompt: string }>,
    acpApprovals: [] as Array<{
      sessionId: string;
      requestId: string;
      optionId: string | null;
      cancelled: boolean;
    }>,
    toolApprovals: [] as Array<{ sessionId: string; callId: string; approved: boolean }>,
  };

  const sessionsMap = new Map<string, ManagedAgentSession>();
  const s1 = makeFullSession({ id: 'asess-1', title: 'Task Alpha', status: 'running' });
  sessionsMap.set(s1.id, s1);

  const backend: AgentSessionsBackendApi = {
    getSettings: vi.fn(async () => storedSettings),
    saveSettings: vi.fn(async (s) => {
      storedSettings = s;
      return s;
    }),
    listSessions: vi.fn(async () => Array.from(sessionsMap.values())),
    getSession: vi.fn(async (_ws, id) => {
      const found = sessionsMap.get(id);
      if (!found) {
        throw new Error(`Not found: ${id}`);
      }
      return found;
    }),
    subscribeEvents: vi.fn(async (onEvent) => {
      listener = onEvent;
    }),
    createAndStart: vi.fn(async (req: CreateAgentSessionRequest) => {
      const created = makeFullSession({
        id: `asess-${sessionsMap.size + 1}`,
        title: req.title,
        initialPrompt: req.prompt,
        agentKind: req.agentKind,
        agentId: req.agentId,
        agentLabel: req.agentLabel ?? req.agentId,
        isolation: req.isolation,
        worktreeBasePolicy: req.worktreeBasePolicy,
        entrySource: req.entrySource ?? null,
        status: 'running',
      });
      sessionsMap.set(created.id, created);
      return created;
    }),
    startMultiAgent: vi.fn(async (req: StartMultiAgentRequest) => {
      calls.multiRequests.push(req);
      const groupId = 'cmp-group-1';
      return req.targets.map((t, idx) => {
        const created = makeFullSession({
          id: `asess-cmp-${idx + 1}`,
          title: `${req.title} [${t.agentLabel ?? t.agentId}]`,
          agentKind: t.agentKind,
          agentId: t.agentId,
          agentLabel: t.agentLabel ?? t.agentId,
          branchName: `agent/cmp-${idx + 1}`,
          comparisonGroupId: groupId,
          status: 'completed',
          changedFilesCount: 1,
          additions: 3 + idx,
          deletions: 0,
        });
        sessionsMap.set(created.id, created);
        return created;
      });
    }),
    sendPrompt: vi.fn(async (ws, id, prompt) => {
      calls.sendPrompts.push({ workspaceRoot: ws, sessionId: id, prompt });
      const cur = sessionsMap.get(id) ?? s1;
      return { ...cur, status: 'running' as const };
    }),
    stopSession: vi.fn(async (_ws, id) => {
      const cur = sessionsMap.get(id) ?? s1;
      const next = { ...cur, status: 'cancelled' as const };
      sessionsMap.set(id, next);
      return next;
    }),
    resumeSession: vi.fn(async (_ws, id) => {
      const cur = sessionsMap.get(id) ?? s1;
      const next = { ...cur, status: 'running' as const };
      sessionsMap.set(id, next);
      return next;
    }),
    duplicateSession: vi.fn(async (_ws, id) => {
      const cur = sessionsMap.get(id) ?? s1;
      const dup = {
        ...cur,
        id: `${id}-dup`,
        title: `${cur.title} (Copy)`,
        status: 'idle' as const,
      };
      sessionsMap.set(dup.id, dup);
      return dup;
    }),
    archiveSession: vi.fn(async (_ws, id, archived) => {
      const cur = sessionsMap.get(id) ?? s1;
      const next = {
        ...cur,
        archived,
        status: archived ? ('archived' as const) : ('completed' as const),
      };
      sessionsMap.set(id, next);
      return next;
    }),
    deleteWorktree: vi.fn(
      async (_ws, sessionId, deleteBranch, force): Promise<WorktreeDeletionReport> => {
        calls.deleteWorktree.push({ sessionId, deleteBranch, force });
        if (!force) {
          throw new Error(
            'Worktree deletion blocked: 2 unmerged commit(s) and 0 uncommitted file(s) exist. Confirm with force=true to delete.',
          );
        }
        return {
          removed: true,
          requiresForce: false,
          unmergedCommits: 2,
          dirtyFiles: 0,
          branchDeleted: deleteBranch,
          worktreePath: '/config/worktrees/hash/asess-1',
          message: 'Removed worktree (unmerged commits discarded: 2)',
        };
      },
    ),
    getReviewDiff: vi.fn(async (_ws, sessionId): Promise<SessionReviewDiff> => ({
      sessionId,
      effectiveRoot: '/config/worktrees/hash/asess-1',
      baseCommit: 'abc1234',
      branchName: 'agent/fix-auth-bug-1',
      files: [
        {
          filePath: 'src/math.ts',
          originalContent: 'export const a = 1;\n',
          proposedContent: 'export const a = 1;\nexport const b = 2;\n',
          addedLines: 1,
          removedLines: 0,
          hunks: [
            {
              id: 'hunk-0-L1-1',
              oldStart: 1,
              oldLines: 1,
              newStart: 1,
              newLines: 2,
              oldText: '',
              newText: 'export const b = 2;',
              status: 'pending',
            },
          ],
          status: 'pending',
          preAppliedOnDisk: true,
          existedBefore: true,
        },
      ],
      totalAdditions: 1,
      totalDeletions: 0,
    })),
    applyReviewDecision: vi.fn(
      async (_ws, sessionId, filePath, hunkId, decision): Promise<SessionReviewDiff> => ({
        sessionId,
        effectiveRoot: '/config/worktrees/hash/asess-1',
        baseCommit: 'abc1234',
        branchName: 'agent/fix-auth-bug-1',
        files:
          decision === 'accept'
            ? [
                {
                  filePath,
                  originalContent: 'export const a = 1;\n',
                  proposedContent: 'export const a = 1;\nexport const b = 2;\n',
                  addedLines: 1,
                  removedLines: 0,
                  hunks: [
                    {
                      id: hunkId ?? 'hunk-0-L1-1',
                      oldStart: 1,
                      oldLines: 1,
                      newStart: 1,
                      newLines: 2,
                      oldText: '',
                      newText: 'export const b = 2;',
                      status: 'accepted',
                    },
                  ],
                  status: 'accepted',
                  preAppliedOnDisk: true,
                  existedBefore: true,
                },
              ]
            : [],
        totalAdditions: decision === 'accept' ? 1 : 0,
        totalDeletions: 0,
        acceptedFiles: decision === 'accept' ? [filePath] : [],
        acceptedHunks: decision === 'accept' ? [`${filePath}::${hunkId ?? 'hunk-0-L1-1'}`] : [],
        acceptedHunkCount: decision === 'accept' ? 1 : 0,
        totalHunkCount: decision === 'accept' ? 1 : 0,
      }),
    ),
    sendInlineComment: vi.fn(async (req: InlineReviewCommentRequest) => {
      calls.inlineComments.push(req);
      const cur = sessionsMap.get(req.sessionId) ?? s1;
      return { ...cur, status: 'running' as const };
    }),
    runGates: vi.fn(async (_ws, sessionId, gates): Promise<SessionGateSuiteResult> => {
      calls.gates.push({ sessionId, gates });
      return {
        tests: {
          kind: 'tests',
          enabled: gates.runTests,
          status: gates.runTests ? 'passed' : 'skipped',
          durationMs: 120,
          summary: 'Vitest: 3 passed, 0 failed',
          outputTail: '3 passed',
          ranAtMs: Date.now(),
        },
        lint: {
          kind: 'lint',
          enabled: gates.runLint,
          status: gates.runLint ? 'passed' : 'skipped',
          durationMs: 50,
          summary: 'Lint OK',
          outputTail: '',
          ranAtMs: gates.runLint ? Date.now() : null,
        },
        build: {
          kind: 'build',
          enabled: gates.runBuild,
          status: gates.runBuild ? 'passed' : 'skipped',
          durationMs: 80,
          summary: 'Build OK',
          outputTail: '',
          ranAtMs: gates.runBuild ? Date.now() : null,
        },
        allEnabledPassed: true,
      };
    }),
    integrate: vi.fn(async (_ws, _sid, strategy): Promise<SessionIntegrationResult> => ({
      integrated: strategy !== 'rebase',
      strategy,
      hasConflicts: strategy === 'rebase',
      conflictingFiles: strategy === 'rebase' ? ['src/math.ts'] : [],
      commitHash: strategy === 'rebase' ? null : 'deadbeef',
      output: strategy === 'rebase' ? 'CONFLICT in src/math.ts' : 'Merged cleanly',
    })),
    createPullRequest: vi.fn(
      async (req: SessionCreatePrRequest): Promise<CreatePullRequestResult> => ({
        provider: 'gitHub',
        url: 'https://github.com/krocon/dev-commander/pull/42',
        headBranch: 'agent/fix-auth-bug-1',
        baseBranch: req.baseBranch ?? 'main',
        output: 'https://github.com/krocon/dev-commander/pull/42',
      }),
    ),
    respondToolApproval: vi.fn(async (sessionId, callId, approved) => {
      calls.toolApprovals.push({ sessionId, callId, approved });
      return true;
    }),
    respondPlanApproval: vi.fn(async () => true),
    respondBudgetApproval: vi.fn(async () => true),
    respondAcpPermission: vi.fn(async (sessionId, requestId, optionId, cancelled) => {
      calls.acpApprovals.push({ sessionId, requestId, optionId, cancelled });
      return true;
    }),
  };

  return {
    backend,
    emit: (ev) => listener?.(ev),
    calls,
  };
}

describe('AgentSessionsService & AgentSessionsPanelComponent (Prompt 015)', () => {
  it('tracks status transitions and dispatches both Notification Center alerts and OS notifications', async () => {
    const { backend, emit } = createFakeBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AGENT_SESSIONS_BACKEND_API, useValue: backend },
      ],
    });

    const svc = TestBed.inject(AgentSessionsService);
    const notifStore = TestBed.inject(WorkbenchServicesStore);
    const osNotices: Array<{ title: string; body: string }> = [];
    svc.setOsNotificationDispatcher((title, body) => osNotices.push({ title, body }));

    await svc.bindWorkspace('/workspace/app');
    expect(svc.sessions().length).toBe(1);
    expect(svc.runningCount()).toBe(1);

    const beforeNotifCount = notifStore.notifications().length;

    // Transition 1: running -> awaitingApproval
    emit({
      kind: 'sessionUpdated',
      session: makeSummary({
        id: 'asess-1',
        status: 'awaitingApproval',
        statusDetail: 'Approve edit src/math.ts',
      }),
    });
    expect(svc.awaitingApprovalCount()).toBe(1);
    expect(notifStore.notifications().length).toBe(beforeNotifCount + 1);
    expect(notifStore.notifications()[0]?.title).toContain('Agent needs approval');
    expect(osNotices.length).toBe(1);

    // Transition 2: awaitingApproval -> completed
    emit({
      kind: 'sessionUpdated',
      session: makeSummary({
        id: 'asess-1',
        status: 'completed',
        changedFilesCount: 2,
        additions: 14,
        deletions: 3,
      }),
    });
    expect(svc.runningCount()).toBe(0);
    expect(notifStore.notifications().length).toBe(beforeNotifCount + 2);
    expect(notifStore.notifications()[0]?.title).toContain('Agent completed');
    expect(osNotices.length).toBe(2);

    // Transition 3: error
    emit({
      kind: 'sessionUpdated',
      session: makeSummary({
        id: 'asess-1',
        status: 'error',
        statusDetail: 'Provider returned HTTP 500',
      }),
    });
    expect(notifStore.notifications().length).toBe(beforeNotifCount + 3);
    expect(notifStore.notifications()[0]?.severity).toBe('error');
    expect(osNotices.length).toBe(3);
  });

  it('enforces unmerged-commit confirmation before force-deleting a worktree', async () => {
    const { backend, calls } = createFakeBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AGENT_SESSIONS_BACKEND_API, useValue: backend },
      ],
    });

    const svc = TestBed.inject(AgentSessionsService);
    await svc.bindWorkspace('/workspace/app');

    // First attempt with force: false is blocked and opens pendingForceDelete confirmation!
    const res1 = await svc.deleteWorktree('asess-1', true, false);
    expect(res1).toBeNull();
    expect(svc.pendingForceDelete()?.session.id).toBe('asess-1');
    expect(svc.pendingForceDelete()?.message).toContain('2 unmerged commit');

    // Confirmed attempt with force: true succeeds cleanly!
    const res2 = await svc.deleteWorktree('asess-1', true, true);
    expect(res2?.removed).toBe(true);
    expect(res2?.branchDeleted).toBe(true);
    expect(svc.pendingForceDelete()).toBeNull();
    expect(calls.deleteWorktree).toEqual([
      { sessionId: 'asess-1', deleteBranch: true, force: false },
      { sessionId: 'asess-1', deleteBranch: true, force: true },
    ]);
  });

  it('supports Multi-Agent parallel launch, Inline Comment to Agent, Gates, and 3-way conflict handoff', async () => {
    const { backend, calls } = createFakeBackend();
    TestBed.configureTestingModule({
      imports: [AgentSessionsPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AGENT_SESSIONS_BACKEND_API, useValue: backend },
      ],
    });

    const fixture = TestBed.createComponent(AgentSessionsPanelComponent);
    fixture.componentRef.setInput('workspaceRoot', '/workspace/app');
    fixture.detectChanges();
    await fixture.whenStable();

    const comp = fixture.componentInstance;
    const svc = comp.sessionsSvc;

    // 1. Multi-Agent parallel launch populates Compare view
    const started = await svc.startMultiAgent({
      workspaceRoot: '/workspace/app',
      title: 'Optimize parser',
      prompt: 'Optimize parser loop',
      targets: [
        { agentKind: 'builtIn', agentId: 'builtin', agentLabel: 'Built-in' },
        { agentKind: 'acp', agentId: 'project:fake-acp', agentLabel: 'Fake ACP' },
      ],
      worktreeBasePolicy: 'cleanHead',
      mode: 'execute',
      approvalPolicy: 'ask',
      entrySource: 'sessionsCenter',
    });
    expect(started.length).toBe(2);
    expect(svc.activeSubView()).toBe('compare');
    expect(svc.activeComparisonSessions().length).toBe(2);
    expect(calls.multiRequests.length).toBe(1);

    // 2. Inline comment sends targeted follow-up prompt to the exact same session
    comp.startInlineComment('src/math.ts', 12, '- old', '+ new');
    comp.inlineCommentText.set('Use const instead of let here');
    await comp.submitInlineComment(new Event('submit'), 'asess-1');
    expect(calls.inlineComments.length).toBe(1);
    expect(calls.inlineComments[0]?.sessionId).toBe('asess-1');
    expect(calls.inlineComments[0]?.filePath).toBe('src/math.ts');
    expect(calls.inlineComments[0]?.line).toBe(12);
    expect(calls.inlineComments[0]?.comment).toContain('Use const instead of let');

    // 3. Gates execution updates session row badges
    await comp.runSelectedGates('asess-1');
    expect(calls.gates.length).toBe(1);
    const updatedRow = svc.sessions().find((s) => s.id === 'asess-1');
    expect(updatedRow?.gates.tests.status).toBe('passed');
    expect(comp.formatGatesSummary(updatedRow!.gates)).toContain('T:PASS');

    // 4. Rebase conflict emits conflictResolveRequested for 3-way Merge Editor handoff
    const conflicts: string[][] = [];
    comp.conflictResolveRequested.subscribe((ev) => conflicts.push([...ev.conflictingFiles]));
    await comp.integrateSelected('asess-1', 'rebase');
    expect(conflicts).toEqual([['src/math.ts']]);
  });

  it('pre-fills New Task composer from all 6 entry sources', () => {
    const { backend } = createFakeBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AGENT_SESSIONS_BACKEND_API, useValue: backend },
      ],
    });
    const svc = TestBed.inject(AgentSessionsService);
    const sources = [
      'sessionsCenter',
      'editorSelection',
      'problems',
      'testExplorer',
      'prComment',
      'todoExplorer',
    ] as const;

    for (const entrySource of sources) {
      svc.openNewTaskComposer({
        title: `Task from ${entrySource}`,
        prompt: `Handle item from ${entrySource}`,
        entrySource,
      });
      expect(svc.composerOpen()).toBe(true);
      expect(svc.composerDraft()?.entrySource).toBe(entrySource);
    }
  });

  it('renders and resolves live ACP & Built-in approvals, shows accept progress and compare diffs, and keeps openManagedSession follow-ups confined to agent_session_send_prompt', async () => {
    const { backend, emit, calls } = createFakeBackend();
    const runAgentLoopSpy = vi.fn();
    const acpSendPromptSpy = vi.fn();
    const fakeAiBackend = {
      runAgentLoop: runAgentLoopSpy,
      acpSendPrompt: acpSendPromptSpy,
    } as unknown as AiAgentBackendApi;

    TestBed.configureTestingModule({
      imports: [AgentSessionsPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: AGENT_SESSIONS_BACKEND_API, useValue: backend },
        { provide: AI_AGENT_BACKEND_API, useValue: fakeAiBackend },
      ],
    });

    const fixture = TestBed.createComponent(AgentSessionsPanelComponent);
    fixture.componentRef.setInput('workspaceRoot', '/workspace/app');
    fixture.detectChanges();
    await fixture.whenStable();

    const svc = fixture.componentInstance.sessionsSvc;
    const aiAgentSvc = TestBed.inject(AiAgentService);

    // 1. Live ACP ApprovalRequested with explicit acpOptions renders buttons and calls acp_respond_permission
    const acpApproval: PendingSessionApproval = {
      sessionId: 'asess-1',
      approvalId: 'perm-req-77',
      approvalKind: 'acp_permission',
      agentKind: 'acp',
      title: 'Write src/math.ts',
      toolName: 'edit',
      commandOrDiffPreview: '+ export function mul(a, b) { return a * b; }',
      acpSessionId: 'asess-1',
      acpOptions: [
        { optionId: 'allow_once', name: 'Allow once', kind: 'allow_once' },
        { optionId: 'reject_once', name: 'Reject', kind: 'reject_once' },
      ],
    };
    emit({
      kind: 'approvalRequested',
      sessionId: 'asess-1',
      approval: acpApproval,
    });
    fixture.detectChanges();

    const optionBtn = fixture.nativeElement.querySelector(
      '[data-testid="session-approval-option"][data-option-id="allow_once"]',
    ) as HTMLButtonElement | null;
    expect(optionBtn).not.toBeNull();
    optionBtn!.click();
    await fixture.whenStable();

    expect(calls.acpApprovals).toEqual([
      {
        sessionId: 'asess-1',
        requestId: 'perm-req-77',
        optionId: 'allow_once',
        cancelled: false,
      },
    ]);
    expect(svc.pendingApprovalList().length).toBe(0);

    // 2. openManagedSession hydrates approval state, receives live hub updates, and routes
    //    follow-up prompts via agent_session_send_prompt (NEVER against main workspace!)
    const builtInApproval: PendingSessionApproval = {
      sessionId: 'asess-1',
      approvalId: 'call-99',
      approvalKind: 'tool',
      agentKind: 'builtIn',
      title: 'Approve RunCommand',
      toolName: 'RunCommand',
      commandOrDiffPreview: 'pnpm test',
      acpOptions: [],
    };
    aiAgentSvc.openManagedSession(
      makeFullSession({
        id: 'asess-1',
        status: 'awaitingApproval',
        pendingApproval: builtInApproval,
      }),
    );
    expect(aiAgentSvc.activeManagedSessionId()).toBe('asess-1');
    expect(aiAgentSvc.activeManagedPendingApproval()?.approvalId).toBe('call-99');

    await aiAgentSvc.respondToManagedApproval({ approved: true });
    expect(calls.toolApprovals).toEqual([
      { sessionId: 'asess-1', callId: 'call-99', approved: true },
    ]);
    expect(aiAgentSvc.activeManagedPendingApproval()).toBeNull();

    // Follow-up prompt in Agent Panel MUST call agent_session_send_prompt, NEVER main workspace loops!
    aiAgentSvc.runGoal('Add unit test for mul() in worktree');
    await fixture.whenStable();
    expect(calls.sendPrompts).toEqual([
      {
        workspaceRoot: '/workspace/app',
        sessionId: 'asess-1',
        prompt: 'Add unit test for mul() in worktree',
      },
    ]);
    expect(runAgentLoopSpy).not.toHaveBeenCalled();
    expect(acpSendPromptSpy).not.toHaveBeenCalled();

    // 3. Review accept decision renders visible accepted badge and progress counter
    await svc.loadReviewDiff('asess-1');
    await svc.applyReviewDecision('asess-1', 'src/math.ts', 'hunk-0-L1-1', 'accept');
    svc.activeSubView.set('review');
    fixture.detectChanges();
    const progressEl = fixture.nativeElement.querySelector(
      '[data-testid="review-accept-progress"]',
    ) as HTMLElement | null;
    expect(progressEl?.textContent).toContain('1/1');
    expect(
      fixture.nativeElement.querySelector('[data-testid="hunk-accepted-badge"]'),
    ).not.toBeNull();

    // 4. Multi-Agent Compare renders side-by-side diffs from compareDiffs
    await svc.startMultiAgent({
      workspaceRoot: '/workspace/app',
      title: 'Compare Test',
      prompt: 'Compare implementations',
      targets: [
        { agentKind: 'acp', agentId: 'project:fake-acp', agentLabel: 'Agent A' },
        { agentKind: 'acp', agentId: 'project:fake-acp', agentLabel: 'Agent B' },
      ],
      worktreeBasePolicy: 'cleanHead',
      mode: 'execute',
      approvalPolicy: 'ask',
    });
    await fixture.whenStable();
    fixture.detectChanges();
    const diffBlocks = fixture.nativeElement.querySelectorAll(
      '[data-testid="compare-session-diff"]',
    );
    expect(diffBlocks.length).toBe(2);
    expect(diffBlocks[0]?.textContent).toContain('src/math.ts');
  });
});
