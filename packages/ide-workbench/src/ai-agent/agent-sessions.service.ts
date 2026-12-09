import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService, ToastService } from '@dev-commander/ui-kit';
import { WorkbenchServicesStore } from '../services-panel/services-panel.service';
import {
  AGENT_SESSIONS_BACKEND_API,
  AgentSessionGlobalSettings,
  AgentSessionHubEvent,
  CreateAgentSessionRequest,
  CreatePullRequestResult,
  DEFAULT_AGENT_SESSION_SETTINGS,
  InlineReviewCommentRequest,
  ManagedAgentSession,
  ManagedSessionStatus,
  ManagedSessionSummary,
  NewAgentTaskDraft,
  PendingSessionApproval,
  SessionCreatePrRequest,
  SessionGateConfig,
  SessionGateSuiteResult,
  SessionIntegrationResult,
  SessionIntegrationStrategy,
  SessionReviewDiff,
  StartMultiAgentRequest,
  WorktreeDeletionReport,
  createDefaultGateSuite,
} from './agent-sessions.models';

export type PendingSessionApprovalNotice = PendingSessionApproval;

export type AgentSessionsSubView = 'table' | 'review' | 'compare' | 'settings';

export type OsNotificationDispatcher = (title: string, body: string) => void;

function defaultOsNotificationDispatcher(title: string, body: string): void {
  if (typeof globalThis === 'undefined' || !('Notification' in globalThis)) {
    return;
  }
  try {
    const Notif = globalThis.Notification;
    if (Notif.permission === 'granted') {
      new Notif(title, { body });
    }
  } catch {
    // Headless WebView or restricted OS permission: Notification Center already recorded the alert.
  }
}

@Injectable({ providedIn: 'root' })
export class AgentSessionsService {
  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('agentSessions', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }

  private readonly backend = inject(AGENT_SESSIONS_BACKEND_API, { optional: true });
  private readonly desktopRuntime = inject(DesktopRuntimeService);
  private readonly servicesStore = inject(WorkbenchServicesStore);
  private readonly toastService = inject(ToastService);

  private eventsSubscribed = false;
  private previewSeq = 1;
  private osNotifier: OsNotificationDispatcher = defaultOsNotificationDispatcher;
  private readonly lastStatusBySession = new Map<string, ManagedSessionStatus>();
  private readonly hubEventListeners = new Set<(ev: AgentSessionHubEvent) => void>();

  readonly workspaceRoot = signal<string>('');
  readonly settings = signal<AgentSessionGlobalSettings>(DEFAULT_AGENT_SESSION_SETTINGS);
  readonly sessions = signal<readonly ManagedSessionSummary[]>([]);
  readonly selectedSessionId = signal<string | null>(null);
  readonly activeSessionDetail = signal<ManagedAgentSession | null>(null);
  readonly reviewDiff = signal<SessionReviewDiff | null>(null);
  readonly compareDiffs = signal<Readonly<Record<string, SessionReviewDiff>>>({});
  readonly includeArchived = signal<boolean>(false);
  readonly activeSubView = signal<AgentSessionsSubView>('table');
  readonly loading = signal<boolean>(false);
  readonly gatesRunning = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  readonly lastNotice = signal<string | null>(null);

  readonly composerOpen = signal<boolean>(false);
  readonly composerDraft = signal<NewAgentTaskDraft | null>(null);

  readonly pendingApprovals = signal<Readonly<Record<string, PendingSessionApproval>>>({});
  readonly pendingApprovalList = computed<readonly PendingSessionApproval[]>(() =>
    Object.values(this.pendingApprovals()),
  );

  /** Holds session awaiting explicit user confirmation before `force: true` worktree deletion. */
  readonly pendingForceDelete = signal<{
    readonly session: ManagedSessionSummary;
    readonly message: string;
  } | null>(null);

  readonly isDesktopRuntime = computed(() => this.desktopRuntime.isDesktopRuntime());
  readonly isLiveMode = computed(() => this.backend !== null);

  readonly runningCount = computed(
    () =>
      this.sessions().filter((s) => s.status === 'running' || s.status === 'awaitingApproval')
        .length,
  );

  readonly awaitingApprovalCount = computed(
    () => this.sessions().filter((s) => s.status === 'awaitingApproval').length,
  );

  readonly selectedSummary = computed<ManagedSessionSummary | null>(() => {
    const id = this.selectedSessionId();
    if (!id) {
      return null;
    }
    return this.sessions().find((s) => s.id === id) ?? null;
  });

  readonly comparisonGroups = computed<
    readonly { id: string; sessions: readonly ManagedSessionSummary[] }[]
  >(() => {
    const grouped = new Map<string, ManagedSessionSummary[]>();
    for (const s of this.sessions()) {
      if (s.comparisonGroupId) {
        const arr = grouped.get(s.comparisonGroupId) ?? [];
        arr.push(s);
        grouped.set(s.comparisonGroupId, arr);
      }
    }
    return Array.from(grouped.entries()).map(([id, sessions]) => ({ id, sessions }));
  });

  readonly activeComparisonSessions = computed<readonly ManagedSessionSummary[]>(() => {
    const selected = this.selectedSummary();
    if (selected?.comparisonGroupId) {
      return this.sessions().filter((s) => s.comparisonGroupId === selected.comparisonGroupId);
    }
    const groups = this.comparisonGroups();
    if (groups.length > 0) {
      return groups[0].sessions;
    }
    return this.sessions().slice(0, 4);
  });

  /** Allows tests to observe OS notification dispatches deterministically. */
  setOsNotificationDispatcher(fn: OsNotificationDispatcher): void {
    this.osNotifier = fn;
  }

  /** Subscribes a secondary view (such as `<dc-ai-agent-panel>`) to live hub events. */
  addHubEventListener(listener: (ev: AgentSessionHubEvent) => void): () => void {
    this.hubEventListeners.add(listener);
    return () => {
      this.hubEventListeners.delete(listener);
    };
  }

  /** Resolves a pending Built-in or ACP approval directly via the real backend IPC commands. */
  async respondToApproval(
    approval: PendingSessionApproval,
    choice: {
      readonly approved?: boolean;
      readonly optionId?: string | null;
      readonly cancelled?: boolean;
      readonly feedback?: string | null;
    },
  ): Promise<boolean> {
    this.errorMessage.set(null);
    let resolved = false;
    try {
      if (this.backend) {
        if (approval.approvalKind === 'acp_permission' || approval.agentKind === 'acp') {
          const targetSessionId = approval.acpSessionId ?? approval.sessionId;
          const cancelled = choice.cancelled === true || choice.approved === false;
          const optionId = cancelled
            ? null
            : (choice.optionId ?? approval.acpOptions[0]?.optionId ?? null);
          if (this.backend.respondAcpPermission) {
            resolved = await this.backend.respondAcpPermission(
              targetSessionId,
              approval.approvalId,
              optionId,
              cancelled,
            );
          }
        } else if (approval.approvalKind === 'plan') {
          if (this.backend.respondPlanApproval) {
            const action = choice.approved === false || choice.cancelled ? 'reject' : 'approve';
            resolved = await this.backend.respondPlanApproval(
              approval.sessionId,
              action,
              choice.feedback ?? null,
            );
          }
        } else if (approval.approvalKind === 'budget') {
          if (this.backend.respondBudgetApproval) {
            const continueRun = choice.approved !== false && !choice.cancelled;
            resolved = await this.backend.respondBudgetApproval(approval.sessionId, continueRun);
          }
        } else if (this.backend.respondToolApproval) {
          const approved = choice.approved !== false && !choice.cancelled;
          resolved = await this.backend.respondToolApproval(
            approval.sessionId,
            approval.approvalId,
            approved,
          );
        }
      } else if (!this.desktopRuntime.isDesktopRuntime()) {
        resolved = true;
      }

      if (resolved) {
        this.clearPendingApproval(approval.sessionId);
        this.patchSummaryStatus(approval.sessionId, 'running', null);
        this.lastNotice.set(
          choice.cancelled || choice.approved === false
            ? `Rejected approval for ${approval.title}.`
            : `Approved: ${approval.title}.`,
        );
      }
      return resolved;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  private clearPendingApproval(sessionId: string): void {
    this.pendingApprovals.update((prev) => {
      if (!prev[sessionId]) {
        return prev;
      }
      const next = { ...prev };
      delete next[sessionId];
      return next;
    });
    if (this.activeSessionDetail()?.id === sessionId) {
      this.activeSessionDetail.update((cur) => (cur ? { ...cur, pendingApproval: null } : cur));
    }
  }

  async bindWorkspace(root: string): Promise<void> {
    const trimmed = root.trim();
    if (!trimmed) {
      return;
    }
    this.workspaceRoot.set(trimmed);
    await this.ensureSubscribed();
    await Promise.all([this.loadSettings(), this.refresh()]);
  }

  async ensureSubscribed(): Promise<void> {
    if (this.eventsSubscribed || !this.backend) {
      return;
    }
    this.eventsSubscribed = true;
    try {
      await this.backend.subscribeEvents((ev) => this.handleHubEvent(ev));
    } catch {
      this.eventsSubscribed = false;
    }
  }

  async loadSettings(): Promise<AgentSessionGlobalSettings> {
    if (!this.backend) {
      return this.settings();
    }
    try {
      const loaded = await this.backend.getSettings();
      this.settings.set(loaded);
      return loaded;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return this.settings();
    }
  }

  async saveSettings(next: AgentSessionGlobalSettings): Promise<boolean> {
    this.errorMessage.set(null);
    if (!this.backend) {
      if (this.desktopRuntime.isDesktopRuntime()) {
        this.errorMessage.set('Agent Sessions backend unavailable.');
        return false;
      }
      this.settings.set(next);
      return true;
    }
    try {
      const saved = await this.backend.saveSettings(next);
      this.settings.set(saved);
      this.lastNotice.set('Saved Agent Sessions settings.');
      return true;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  async refresh(): Promise<readonly ManagedSessionSummary[]> {
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      return this.sessions();
    }
    this.loading.set(true);
    try {
      const list = await this.backend.listSessions(ws, this.includeArchived());
      const hydratedApprovals: Record<string, PendingSessionApproval> = {};
      for (const s of list) {
        this.lastStatusBySession.set(s.id, s.status);
        if (s.pendingApproval) {
          hydratedApprovals[s.id] = s.pendingApproval;
        }
      }
      this.pendingApprovals.set(hydratedApprovals);
      this.sessions.set(list);
      if (this.selectedSessionId() && !list.some((s) => s.id === this.selectedSessionId())) {
        this.selectedSessionId.set(list[0]?.id ?? null);
      } else if (!this.selectedSessionId() && list.length > 0) {
        this.selectedSessionId.set(list[0].id);
      }
      return list;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return this.sessions();
    } finally {
      this.loading.set(false);
    }
  }

  async selectSession(sessionId: string | null): Promise<ManagedAgentSession | null> {
    this.selectedSessionId.set(sessionId);
    if (!sessionId) {
      this.activeSessionDetail.set(null);
      this.reviewDiff.set(null);
      return null;
    }
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      return this.activeSessionDetail();
    }
    try {
      const full = await this.backend.getSession(ws, sessionId);
      this.activeSessionDetail.set(full);
      if (full.pendingApproval) {
        this.pendingApprovals.update((prev) => ({
          ...prev,
          [full.id]: full.pendingApproval as PendingSessionApproval,
        }));
      } else {
        this.clearPendingApproval(full.id);
      }
      this.upsertSummary(full);
      return full;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  openNewTaskComposer(draft: NewAgentTaskDraft): void {
    this.composerDraft.set(draft);
    this.composerOpen.set(true);
    this.activeSubView.set('table');
  }

  closeNewTaskComposer(): void {
    this.composerOpen.set(false);
  }

  async createAndStart(request: CreateAgentSessionRequest): Promise<ManagedAgentSession | null> {
    this.errorMessage.set(null);
    await this.ensureSubscribed();
    if (!this.backend) {
      if (this.desktopRuntime.isDesktopRuntime()) {
        this.errorMessage.set('Agent Sessions backend unavailable.');
        return null;
      }
      const previewSession = this.createPreviewSession(request);
      this.upsertSummary(previewSession);
      this.selectedSessionId.set(previewSession.id);
      this.activeSessionDetail.set(previewSession);
      this.composerOpen.set(false);
      return previewSession;
    }
    try {
      const created = await this.backend.createAndStart(request);
      this.upsertSummary(created);
      this.selectedSessionId.set(created.id);
      this.activeSessionDetail.set(created);
      this.composerOpen.set(false);
      return created;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async startMultiAgent(request: StartMultiAgentRequest): Promise<readonly ManagedAgentSession[]> {
    this.errorMessage.set(null);
    await this.ensureSubscribed();
    if (!this.backend) {
      if (this.desktopRuntime.isDesktopRuntime()) {
        this.errorMessage.set('Agent Sessions backend unavailable.');
        return [];
      }
      const groupId = `cmp-preview-${Date.now()}`;
      const list = request.targets.map((t, idx) =>
        this.createPreviewSession({
          workspaceRoot: request.workspaceRoot,
          title: `${request.title} [${t.agentLabel ?? t.agentId} #${idx + 1}]`,
          prompt: request.prompt,
          agentKind: t.agentKind,
          agentId: t.agentId,
          agentLabel: t.agentLabel,
          providerId: t.providerId,
          model: t.model,
          isolation: 'worktree',
          worktreeBasePolicy: request.worktreeBasePolicy,
          mode: request.mode,
          approvalPolicy: request.approvalPolicy,
          gateConfig: request.gateConfig,
          comparisonGroupId: groupId,
          entrySource: request.entrySource,
          autoStart: true,
        }),
      );
      for (const s of list) {
        this.upsertSummary(s);
      }
      if (list[0]) {
        this.selectedSessionId.set(list[0].id);
        this.activeSessionDetail.set(list[0]);
      }
      this.composerOpen.set(false);
      this.activeSubView.set('compare');
      await this.loadCompareDiffs(list.map((s) => s.id));
      return list;
    }
    try {
      const list = await this.backend.startMultiAgent(request);
      for (const s of list) {
        this.upsertSummary(s);
      }
      if (list[0]) {
        this.selectedSessionId.set(list[0].id);
        this.activeSessionDetail.set(list[0]);
      }
      this.composerOpen.set(false);
      this.activeSubView.set('compare');
      await this.loadCompareDiffs(list.map((s) => s.id));
      return list;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return [];
    }
  }

  async sendPrompt(sessionId: string, prompt: string): Promise<ManagedAgentSession | null> {
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      return null;
    }
    this.errorMessage.set(null);
    try {
      const updated = await this.backend.sendPrompt(ws, sessionId, prompt);
      this.upsertSummary(updated);
      if (this.selectedSessionId() === sessionId) {
        this.activeSessionDetail.set(updated);
      }
      return updated;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async stopSession(sessionId: string): Promise<ManagedAgentSession | null> {
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      this.patchSummaryStatus(sessionId, 'cancelled', 'Stopped by user');
      return null;
    }
    try {
      const updated = await this.backend.stopSession(ws, sessionId);
      this.upsertSummary(updated);
      if (this.selectedSessionId() === sessionId) {
        this.activeSessionDetail.set(updated);
      }
      return updated;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async resumeSession(
    sessionId: string,
    prompt?: string | null,
  ): Promise<ManagedAgentSession | null> {
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      this.patchSummaryStatus(sessionId, 'running', null);
      return null;
    }
    this.errorMessage.set(null);
    try {
      const updated = await this.backend.resumeSession(ws, sessionId, prompt ?? null);
      this.upsertSummary(updated);
      if (this.selectedSessionId() === sessionId) {
        this.activeSessionDetail.set(updated);
      }
      return updated;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async duplicateSession(
    sessionId: string,
    autoStart = false,
  ): Promise<ManagedAgentSession | null> {
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      return null;
    }
    this.errorMessage.set(null);
    try {
      const dup = await this.backend.duplicateSession(ws, sessionId, autoStart);
      this.upsertSummary(dup);
      this.selectedSessionId.set(dup.id);
      this.activeSessionDetail.set(dup);
      return dup;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async archiveSession(sessionId: string, archived: boolean): Promise<ManagedAgentSession | null> {
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      this.patchSummaryStatus(sessionId, archived ? 'archived' : 'completed', null, archived);
      return null;
    }
    try {
      const updated = await this.backend.archiveSession(ws, sessionId, archived);
      if (archived && !this.includeArchived()) {
        this.sessions.update((prev) => prev.filter((s) => s.id !== sessionId));
      } else {
        this.upsertSummary(updated);
      }
      return updated;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async deleteWorktree(
    sessionId: string,
    deleteBranch: boolean,
    force: boolean,
  ): Promise<WorktreeDeletionReport | null> {
    const ws = this.workspaceRoot().trim();
    const summary = this.sessions().find((s) => s.id === sessionId);
    if (!ws || !this.backend) {
      return null;
    }
    this.errorMessage.set(null);
    try {
      const report = await this.backend.deleteWorktree(ws, sessionId, deleteBranch, force);
      this.pendingForceDelete.set(null);
      this.lastNotice.set(report.message);
      await this.refresh();
      return report;
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      if (!force && summary && /unmerged commit|uncommitted file|force=true/i.test(msg)) {
        this.pendingForceDelete.set({ session: summary, message: msg });
        return null;
      }
      this.errorMessage.set(msg);
      return null;
    }
  }

  async loadCompareDiffs(sessionIds?: readonly string[]): Promise<void> {
    const ids = sessionIds ?? this.activeComparisonSessions().map((s) => s.id);
    await Promise.all(ids.map((id) => this.loadReviewDiff(id)));
  }

  async loadReviewDiff(sessionId: string): Promise<SessionReviewDiff | null> {
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      return this.reviewDiff();
    }
    this.errorMessage.set(null);
    try {
      const diff = await this.backend.getReviewDiff(ws, sessionId);
      if (this.selectedSessionId() === sessionId) {
        this.reviewDiff.set(diff);
      }
      this.compareDiffs.update((prev) => ({ ...prev, [sessionId]: diff }));
      return diff;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async applyReviewDecision(
    sessionId: string,
    filePath: string,
    hunkId: string | null,
    decision: 'accept' | 'reject',
  ): Promise<SessionReviewDiff | null> {
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      return null;
    }
    this.errorMessage.set(null);
    try {
      const diff = await this.backend.applyReviewDecision(
        ws,
        sessionId,
        filePath,
        hunkId,
        decision,
      );
      this.reviewDiff.set(diff);
      this.compareDiffs.update((prev) => ({ ...prev, [sessionId]: diff }));
      return diff;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async sendInlineComment(
    request: InlineReviewCommentRequest,
  ): Promise<ManagedAgentSession | null> {
    this.errorMessage.set(null);
    if (!this.backend) {
      return null;
    }
    try {
      const updated = await this.backend.sendInlineComment(request);
      this.upsertSummary(updated);
      if (this.selectedSessionId() === request.sessionId) {
        this.activeSessionDetail.set(updated);
      }
      this.lastNotice.set(`Sent inline comment on ${request.filePath}:${request.line} to agent.`);
      return updated;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async runGates(
    sessionId: string,
    gates: SessionGateConfig,
  ): Promise<SessionGateSuiteResult | null> {
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      return null;
    }
    this.errorMessage.set(null);
    this.gatesRunning.set(true);
    try {
      const suite = await this.backend.runGates(ws, sessionId, gates);
      this.sessions.update((prev) =>
        prev.map((s) => (s.id === sessionId ? { ...s, gates: suite } : s)),
      );
      if (this.activeSessionDetail()?.id === sessionId) {
        this.activeSessionDetail.update((cur) => (cur ? { ...cur, gates: suite } : cur));
      }
      return suite;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    } finally {
      this.gatesRunning.set(false);
    }
  }

  async integrate(
    sessionId: string,
    strategy: SessionIntegrationStrategy,
    commitMessage?: string | null,
  ): Promise<SessionIntegrationResult | null> {
    const ws = this.workspaceRoot().trim();
    if (!ws || !this.backend) {
      return null;
    }
    this.errorMessage.set(null);
    try {
      const res = await this.backend.integrate(ws, sessionId, strategy, commitMessage ?? null);
      if (res.integrated) {
        this.lastNotice.set(`Integrated session via ${strategy}.`);
        await this.refresh();
      } else if (res.hasConflicts) {
        this.lastNotice.set(
          `Integration paused with ${res.conflictingFiles.length} conflict(s) - opening 3-Way Merge Editor.`,
        );
      }
      return res;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async createPullRequest(
    request: SessionCreatePrRequest,
  ): Promise<CreatePullRequestResult | null> {
    this.errorMessage.set(null);
    if (!this.backend) {
      return null;
    }
    try {
      const res = await this.backend.createPullRequest(request);
      this.lastNotice.set(`Created Pull Request: ${res.url}`);
      await this.refresh();
      return res;
    } catch (err: unknown) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  /** Processes live events from `Channel<AgentSessionHubEvent>` and fires notifications on key transitions. */
  handleHubEvent(ev: AgentSessionHubEvent): void {
    switch (ev.kind) {
      case 'sessionUpdated': {
        const prevStatus = this.lastStatusBySession.get(ev.session.id);
        this.lastStatusBySession.set(ev.session.id, ev.session.status);
        this.upsertSummary(ev.session);
        if (this.activeSessionDetail()?.id === ev.session.id) {
          this.activeSessionDetail.update((cur) => (cur ? { ...cur, ...ev.session } : cur));
        }
        if (ev.session.pendingApproval) {
          this.pendingApprovals.update((prev) => ({
            ...prev,
            [ev.session.id]: ev.session.pendingApproval as PendingSessionApproval,
          }));
        } else if (ev.session.status !== 'awaitingApproval') {
          this.clearPendingApproval(ev.session.id);
        }
        if (prevStatus !== ev.session.status) {
          this.notifyOnStatusTransition(ev.session);
          if (ev.session.status === 'completed' && this.activeSubView() === 'compare') {
            void this.loadReviewDiff(ev.session.id);
          }
        }
        break;
      }
      case 'transcriptAppended': {
        if (this.activeSessionDetail()?.id === ev.sessionId) {
          this.activeSessionDetail.update((cur) =>
            cur ? { ...cur, transcript: [...cur.transcript, ev.entry] } : cur,
          );
        }
        break;
      }
      case 'approvalRequested': {
        this.pendingApprovals.update((prev) => ({
          ...prev,
          [ev.sessionId]: ev.approval,
        }));
        if (this.activeSessionDetail()?.id === ev.sessionId) {
          this.activeSessionDetail.update((cur) =>
            cur
              ? {
                  ...cur,
                  status: 'awaitingApproval',
                  statusDetail: ev.approval.title,
                  pendingApproval: ev.approval,
                }
              : cur,
          );
        }
        break;
      }
      case 'gatesUpdated': {
        this.sessions.update((prev) =>
          prev.map((s) => (s.id === ev.sessionId ? { ...s, gates: ev.gates } : s)),
        );
        if (this.activeSessionDetail()?.id === ev.sessionId) {
          this.activeSessionDetail.update((cur) => (cur ? { ...cur, gates: ev.gates } : cur));
        }
        break;
      }
      case 'sessionDeleted': {
        this.sessions.update((prev) => prev.filter((s) => s.id !== ev.sessionId));
        this.lastStatusBySession.delete(ev.sessionId);
        this.clearPendingApproval(ev.sessionId);
        break;
      }
      case 'streamDelta':
        break;
    }
    for (const listener of this.hubEventListeners) {
      try {
        listener(ev);
      } catch {
        // Isolate subscriber errors so the hub event loop stays healthy.
      }
    }
  }

  private notifyOnStatusTransition(session: ManagedSessionSummary): void {
    if (session.status === 'awaitingApproval') {
      const title = `Agent needs approval: ${session.title}`;
      const message = session.statusDetail ?? `${session.agentLabel} is waiting for your approval.`;
      this.servicesStore.pushNotification({
        title,
        message,
        severity: 'warning',
        source: 'Agent Sessions',
        actionLabel: 'Open Session',
        actionCommandId: `agent-session:${session.id}`,
      });
      this.toastService.show(title, { detail: message, severity: 'warning' });
      this.osNotifier(title, message);
    } else if (session.status === 'completed') {
      const title = `Agent completed: ${session.title}`;
      const message = `${session.agentLabel} finished (${session.changedFilesCount} file(s), +${session.additions}/-${session.deletions}).`;
      this.servicesStore.pushNotification({
        title,
        message,
        severity: 'success',
        source: 'Agent Sessions',
        actionLabel: 'Review Changes',
        actionCommandId: `agent-session-review:${session.id}`,
      });
      this.toastService.show(title, { detail: message, severity: 'success' });
      this.osNotifier(title, message);
    } else if (session.status === 'error') {
      const title = `Agent error: ${session.title}`;
      const message = session.statusDetail ?? `${session.agentLabel} encountered an error.`;
      this.servicesStore.pushNotification({
        title,
        message,
        severity: 'error',
        source: 'Agent Sessions',
        actionLabel: 'Inspect Session',
        actionCommandId: `agent-session:${session.id}`,
      });
      this.toastService.show(title, { detail: message, severity: 'error' });
      this.osNotifier(title, message);
    }
  }

  private upsertSummary(summary: ManagedSessionSummary): void {
    this.sessions.update((prev) => {
      if (summary.archived && !this.includeArchived()) {
        return prev.filter((s) => s.id !== summary.id);
      }
      const next = [summary, ...prev.filter((s) => s.id !== summary.id)];
      next.sort((a, b) => b.updatedAtMs - a.updatedAtMs);
      return next;
    });
  }

  private patchSummaryStatus(
    sessionId: string,
    status: ManagedSessionStatus,
    detail: string | null,
    archived?: boolean,
  ): void {
    this.sessions.update((prev) =>
      prev.map((s) =>
        s.id === sessionId
          ? {
              ...s,
              status,
              statusDetail: detail,
              archived: archived ?? s.archived,
              updatedAtMs: Date.now(),
            }
          : s,
      ),
    );
  }

  private createPreviewSession(req: CreateAgentSessionRequest): ManagedAgentSession {
    const id = `preview-sess-${this.previewSeq++}`;
    const now = Date.now();
    const slug = req.title
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-|-$/g, '')
      .slice(0, 24);
    const gateCfg = req.gateConfig ?? this.settings().defaultGates;
    return {
      id,
      workspaceRoot: req.workspaceRoot,
      effectiveRoot: req.isolation === 'worktree' ? `/tmp/worktrees/${id}` : req.workspaceRoot,
      title: req.title || 'Agent Task',
      agentKind: req.agentKind,
      agentId: req.agentId,
      agentLabel: req.agentLabel ?? (req.agentKind === 'builtIn' ? 'Built-in Agent' : req.agentId),
      providerId: req.providerId ?? null,
      model: req.model ?? null,
      acpSessionId: null,
      isolation: req.isolation,
      worktreeBasePolicy: req.worktreeBasePolicy,
      worktreePath: req.isolation === 'worktree' ? `/tmp/worktrees/${id}` : null,
      branchName: req.isolation === 'worktree' ? `agent/${slug || id}` : 'main',
      baseCommit: 'preview-head',
      baseBranch: 'main',
      status: req.autoStart ? 'running' : 'idle',
      statusDetail: null,
      mode: req.mode,
      approvalPolicy: req.approvalPolicy,
      createdAtMs: now,
      updatedAtMs: now,
      startedAtMs: req.autoStart ? now : null,
      finishedAtMs: null,
      durationMs: 0,
      usedTokens: 0,
      usedCostUsd: 0,
      costKnown: false,
      budgetConfig: req.budget ?? {
        maxTokens: 200_000,
        maxCostUsd: 2,
        maxDurationSecs: 600,
      },
      changedFilesCount: 0,
      additions: 0,
      deletions: 0,
      gates: createDefaultGateSuite(gateCfg),
      gateConfig: gateCfg,
      comparisonGroupId: req.comparisonGroupId ?? null,
      entrySource: req.entrySource ?? 'sessionsCenter',
      initialPrompt: req.prompt,
      transcript: [
        {
          id: `tr-${now}`,
          kind: 'user',
          timestampMs: now,
          text: req.prompt,
        },
      ],
      changeSet: null,
      setupOutput: null,
      copiedIgnoredFiles: [],
      archived: false,
      integratedAtMs: null,
      integrationStrategy: null,
      pullRequestUrl: null,
    };
  }
}
