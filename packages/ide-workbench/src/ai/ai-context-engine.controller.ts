import { Signal, WritableSignal } from '@angular/core';
import {
  AiBackendApi,
  AiChatSession,
  AiProviderKind,
  ChatSearchHit,
  ContextItem,
  MemoryProposal,
  MentionCandidate,
  MentionKind,
  PersistedChatSession,
  PersistedChatSessionSummary,
  ProjectMemoryNote,
  ResolveMentionRequest,
  ResolvedRulesReport,
  SaveProjectMemoryRequest,
  UserRuleEntry,
} from './ai.models';
import { estimateContextTokens, formatAiError, formatContextTokens } from './ai-formatters';

export interface AiContextEnginePort {
  getBackend(): AiBackendApi;
  readonly workspaceRootSignal: WritableSignal<string>;
  readonly activeProviderIdSignal: WritableSignal<string>;
  readonly activeModelSignal: WritableSignal<string>;
  readonly contextItemsSignal: WritableSignal<readonly ContextItem[]>;
  readonly sessionsSignal: WritableSignal<readonly AiChatSession[]>;
  readonly activeSessionIdSignal: WritableSignal<string>;
  readonly activeSession: Signal<AiChatSession>;
  readonly activeRulesReportSignal: WritableSignal<ResolvedRulesReport>;
  readonly userRulesSignal: WritableSignal<readonly UserRuleEntry[]>;
  readonly savedChatSummariesSignal: WritableSignal<readonly PersistedChatSessionSummary[]>;
  readonly chatSearchHitsSignal: WritableSignal<readonly ChatSearchHit[]>;
  readonly projectMemoriesSignal: WritableSignal<readonly ProjectMemoryNote[]>;
  readonly pendingMemoryProposalsSignal: WritableSignal<readonly MemoryProposal[]>;
  readonly mentionBusySignal: WritableSignal<boolean>;
  readonly errorMessageSignal: WritableSignal<string | null>;
  readonly statusMessageSignal: WritableSignal<string | null>;

  nextId(prefix: string): string;
  attachResolvedContextItem(item: ContextItem): ContextItem;
}

export async function resolveMentionOnlyOp(
  port: AiContextEnginePort,
  request: ResolveMentionRequest,
): Promise<ContextItem | null> {
  const backend = port.getBackend();
  if (!backend.resolveMention) {
    port.errorMessageSignal.set('Mention resolver backend is unavailable.');
    return null;
  }
  port.mentionBusySignal.set(true);
  port.errorMessageSignal.set(null);
  try {
    const ws = port.workspaceRootSignal().trim() || null;
    return await backend.resolveMention(ws, request);
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return null;
  } finally {
    port.mentionBusySignal.set(false);
  }
}

export async function resolveAndAttachMentionOp(
  port: AiContextEnginePort,
  request: ResolveMentionRequest,
): Promise<ContextItem | null> {
  const item = await resolveMentionOnlyOp(port, request);
  if (!item) {
    return null;
  }
  port.attachResolvedContextItem(item);
  if (item.truncated && item.truncationNotice) {
    port.statusMessageSignal.set(`${item.label}: ${item.truncationNotice}`);
  } else {
    port.statusMessageSignal.set(
      `Attached ${item.label} (${formatContextTokens(item.tokenEstimate ?? estimateContextTokens(item.content))})`,
    );
  }
  return item;
}

export async function listMentionCandidatesOp(
  port: AiContextEnginePort,
  kind: MentionKind,
  query: string,
  limit = 20,
): Promise<readonly MentionCandidate[]> {
  const backend = port.getBackend();
  if (!backend.listMentionCandidates) {
    return [];
  }
  try {
    const ws = port.workspaceRootSignal().trim() || null;
    return await backend.listMentionCandidates(ws, kind, query, limit);
  } catch {
    return [];
  }
}

export async function refreshActiveRulesOp(
  port: AiContextEnginePort,
  extraReferencedPaths: readonly string[] = [],
): Promise<ResolvedRulesReport> {
  const backend = port.getBackend();
  if (!backend.resolveEffectiveRules) {
    return port.activeRulesReportSignal();
  }
  const ws = port.workspaceRootSignal().trim() || null;
  const refs = new Set<string>();
  for (const p of extraReferencedPaths) {
    const clean = p.trim();
    if (clean) {
      refs.add(clean);
    }
  }
  for (const item of port.contextItemsSignal()) {
    if (item.included && item.path && item.kind !== 'projectRules') {
      refs.add(item.path);
    }
  }
  try {
    const report = await backend.resolveEffectiveRules(ws, Array.from(refs));
    if (report && Array.isArray(report.rules)) {
      port.activeRulesReportSignal.set(report);
      return report;
    }
    return port.activeRulesReportSignal();
  } catch {
    return port.activeRulesReportSignal();
  }
}

export async function loadUserRulesOp(
  port: AiContextEnginePort,
): Promise<readonly UserRuleEntry[]> {
  const backend = port.getBackend();
  if (!backend.loadUserRules) {
    return port.userRulesSignal();
  }
  try {
    const loaded = await backend.loadUserRules();
    if (Array.isArray(loaded)) {
      port.userRulesSignal.set(loaded);
      return loaded;
    }
    return port.userRulesSignal();
  } catch {
    return port.userRulesSignal();
  }
}

export async function saveUserRulesOp(
  port: AiContextEnginePort,
  rules: readonly UserRuleEntry[],
): Promise<readonly UserRuleEntry[]> {
  const backend = port.getBackend();
  if (!backend.saveUserRules) {
    port.userRulesSignal.set(rules);
    return rules;
  }
  const saved = await backend.saveUserRules(rules);
  port.userRulesSignal.set(saved);
  await refreshActiveRulesOp(port);
  return saved;
}

export async function hydratePersistedChatSessionsOp(port: AiContextEnginePort): Promise<void> {
  const backend = port.getBackend();
  if (!backend.listChatSessions) {
    return;
  }
  const ws = port.workspaceRootSignal().trim() || null;
  try {
    const summaries = await backend.listChatSessions(ws, 100);
    if (!Array.isArray(summaries)) {
      return;
    }
    port.savedChatSummariesSignal.set(summaries);
    const current = port.sessionsSignal();
    const hasOnlyEmptyDefault = current.length === 1 && current[0].messages.length === 0;
    if (hasOnlyEmptyDefault && summaries.length > 0 && backend.loadChatSession) {
      const latest = await backend.loadChatSession(ws, summaries[0].id);
      if (latest) {
        const restored: AiChatSession = {
          id: latest.id,
          title: latest.title,
          providerId: (latest.providerId as AiProviderKind) || port.activeProviderIdSignal(),
          model: latest.model || port.activeModelSignal(),
          createdAt: new Date(latest.createdAtMs || Date.now()).toISOString(),
          messages: latest.messages.map((m) => ({
            id: m.id,
            role: m.role,
            content: m.content,
            timestamp: m.timestamp,
            ...(m.blocks && m.blocks.length > 0 ? { blocks: m.blocks } : {}),
          })),
        };
        port.sessionsSignal.set([restored]);
        port.activeSessionIdSignal.set(restored.id);
      }
    }
  } catch {
    // Keep in-memory session when store cannot be read.
  }
}

export async function persistSessionOp(
  port: AiContextEnginePort,
  sessionId?: string,
): Promise<void> {
  const backend = port.getBackend();
  if (!backend.saveChatSession) {
    return;
  }
  const targetId = sessionId ?? port.activeSession().id;
  const session = port.sessionsSignal().find((s) => s.id === targetId);
  if (!session || session.messages.length === 0) {
    return;
  }
  const ws = port.workspaceRootSignal().trim() || null;
  const createdMs = Date.parse(session.createdAt) || Date.now();
  const payload: PersistedChatSession = {
    id: session.id,
    title: session.title,
    workspaceRoot: ws ?? '',
    providerId: port.activeProviderIdSignal(),
    model: port.activeModelSignal(),
    createdAtMs: createdMs,
    updatedAtMs: Date.now(),
    messages: session.messages.map((m) => ({
      id: m.id,
      role: m.role,
      content: m.content,
      timestamp: m.timestamp,
      blocks: m.blocks ? [...m.blocks] : [],
      usage: null,
    })),
  };
  try {
    const summary = await backend.saveChatSession(ws, payload);
    if (summary && typeof summary.id === 'string') {
      port.savedChatSummariesSignal.update((list) => [
        summary,
        ...list.filter((item) => item.id !== summary.id),
      ]);
    }
  } catch {
    // Persistence failure should not interrupt active chat UX.
  }
}

export async function openPersistedChatSessionOp(
  port: AiContextEnginePort,
  sessionId: string,
): Promise<boolean> {
  const existing = port.sessionsSignal().find((s) => s.id === sessionId);
  if (existing) {
    port.activeSessionIdSignal.set(existing.id);
    return true;
  }
  const backend = port.getBackend();
  if (!backend.loadChatSession) {
    return false;
  }
  const ws = port.workspaceRootSignal().trim() || null;
  const loaded = await backend.loadChatSession(ws, sessionId);
  if (!loaded) {
    return false;
  }
  const restored: AiChatSession = {
    id: loaded.id,
    title: loaded.title,
    providerId: (loaded.providerId as AiProviderKind) || port.activeProviderIdSignal(),
    model: loaded.model || port.activeModelSignal(),
    createdAt: new Date(loaded.createdAtMs || Date.now()).toISOString(),
    messages: loaded.messages.map((m) => ({
      id: m.id,
      role: m.role,
      content: m.content,
      timestamp: m.timestamp,
      ...(m.blocks && m.blocks.length > 0 ? { blocks: m.blocks } : {}),
    })),
  };
  port.sessionsSignal.update((list) => [...list.filter((s) => s.id !== restored.id), restored]);
  port.activeSessionIdSignal.set(restored.id);
  return true;
}

export async function deletePersistedChatSessionOp(
  port: AiContextEnginePort,
  sessionId: string,
): Promise<void> {
  port.sessionsSignal.update((list) => {
    const remaining = list.filter((s) => s.id !== sessionId);
    if (remaining.length > 0) {
      return remaining;
    }
    return [
      {
        id: `chat-${Date.now()}`,
        title: 'New Chat',
        providerId: port.activeProviderIdSignal(),
        model: port.activeModelSignal(),
        createdAt: new Date().toISOString(),
        messages: [],
      },
    ];
  });
  if (port.activeSessionIdSignal() === sessionId) {
    const first = port.sessionsSignal()[0];
    if (first) {
      port.activeSessionIdSignal.set(first.id);
    }
  }
  const backend = port.getBackend();
  if (backend.deleteChatSession) {
    const ws = port.workspaceRootSignal().trim() || null;
    await backend.deleteChatSession(ws, sessionId).catch(() => false);
  }
  port.savedChatSummariesSignal.update((list) => list.filter((s) => s.id !== sessionId));
}

export async function searchPersistedChatsOp(
  port: AiContextEnginePort,
  query: string,
): Promise<readonly ChatSearchHit[]> {
  const q = query.trim();
  const backend = port.getBackend();
  if (!q || !backend.searchChatSessions) {
    port.chatSearchHitsSignal.set([]);
    return [];
  }
  const ws = port.workspaceRootSignal().trim() || null;
  try {
    const hits = await backend.searchChatSessions(ws, q, 30);
    port.chatSearchHitsSignal.set(hits);
    return hits;
  } catch {
    port.chatSearchHitsSignal.set([]);
    return [];
  }
}

export async function refreshProjectMemoriesOp(
  port: AiContextEnginePort,
): Promise<readonly ProjectMemoryNote[]> {
  const ws = port.workspaceRootSignal().trim();
  const backend = port.getBackend();
  if (!ws || !backend.listProjectMemories) {
    return port.projectMemoriesSignal();
  }
  try {
    const notes = await backend.listProjectMemories(ws);
    if (Array.isArray(notes)) {
      port.projectMemoriesSignal.set(notes);
      return notes;
    }
    return port.projectMemoriesSignal();
  } catch {
    return port.projectMemoriesSignal();
  }
}

export function proposeProjectMemoryOp(
  port: AiContextEnginePort,
  proposal: Omit<MemoryProposal, 'id'> & { readonly id?: string },
): MemoryProposal {
  const entry: MemoryProposal = {
    id: proposal.id ?? port.nextId('memprop'),
    suggestedSlug: proposal.suggestedSlug,
    title: proposal.title,
    content: proposal.content,
    tags: proposal.tags,
    rationale: proposal.rationale,
  };
  port.pendingMemoryProposalsSignal.update((list) => [
    entry,
    ...list.filter((existing) => existing.id !== entry.id),
  ]);
  return entry;
}

export async function saveProjectMemoryOp(
  port: AiContextEnginePort,
  request: SaveProjectMemoryRequest,
): Promise<ProjectMemoryNote | null> {
  const ws = port.workspaceRootSignal().trim();
  const backend = port.getBackend();
  if (!ws || !backend.saveProjectMemory) {
    port.errorMessageSignal.set('Open a trusted workspace to save project memories.');
    return null;
  }
  port.errorMessageSignal.set(null);
  try {
    const saved = await backend.saveProjectMemory(ws, request);
    port.projectMemoriesSignal.update((list) => [
      saved,
      ...list.filter((n) => n.slug !== saved.slug),
    ]);
    port.statusMessageSignal.set(`Saved project memory to ${saved.relPath}`);
    return saved;
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return null;
  }
}

export async function confirmMemoryProposalOp(
  port: AiContextEnginePort,
  proposalId: string,
  overrides?: {
    readonly title?: string;
    readonly content?: string;
    readonly tags?: readonly string[];
  },
): Promise<ProjectMemoryNote | null> {
  const prop = port.pendingMemoryProposalsSignal().find((p) => p.id === proposalId);
  if (!prop) {
    return null;
  }
  const saved = await saveProjectMemoryOp(port, {
    slug: prop.suggestedSlug,
    title: overrides?.title?.trim() || prop.title,
    content: overrides?.content?.trim() || prop.content,
    tags: overrides?.tags ?? prop.tags,
    source: 'agent-confirmed',
  });
  if (saved) {
    port.pendingMemoryProposalsSignal.update((list) => list.filter((p) => p.id !== proposalId));
  }
  return saved;
}

export async function deleteProjectMemoryOp(
  port: AiContextEnginePort,
  slug: string,
): Promise<boolean> {
  const ws = port.workspaceRootSignal().trim();
  const backend = port.getBackend();
  if (!ws || !backend.deleteProjectMemory) {
    return false;
  }
  try {
    const deleted = await backend.deleteProjectMemory(ws, slug);
    if (deleted) {
      port.projectMemoriesSignal.update((list) => list.filter((n) => n.slug !== slug));
      port.statusMessageSignal.set(`Deleted project memory '${slug}'`);
    }
    return deleted;
  } catch (err) {
    port.errorMessageSignal.set(formatAiError(err));
    return false;
  }
}
