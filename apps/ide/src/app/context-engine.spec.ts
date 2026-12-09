import { TestBed } from '@angular/core/testing';
import {
  AI_BACKEND_API,
  AiAssistantPanelComponent,
  AiAssistantService,
  AiBackendApi,
  ContextItem,
  ContextRulesMemoryDrawerComponent,
  DC_CONTEXT_DRAG_MIME,
  MentionCandidate,
  MentionPickerComponent,
  ProjectMemoryNote,
  ResolveMentionRequest,
  ResolvedRulesReport,
  SaveProjectMemoryRequest,
  UserRuleEntry,
  serializeDragContextPayload,
} from '@dev-commander/ide-workbench/ai';
import {
  AI_AGENT_BACKEND_API,
  AiAgentBackendApi,
  AiAgentService,
} from '@dev-commander/ide-workbench/ai-agent';
import {
  CODE_ANALYSIS_BACKEND_API,
  CodeAnalysisBackendApi,
  CodeAnalysisPanelComponent,
  CodeAnalysisService,
} from '@dev-commander/ide-workbench/analysis';
import { SettingsToolsPageComponent } from '@dev-commander/ide-workbench/settings';
import { describe, expect, it, vi } from 'vitest';

function createFakeContextBackend(overrides: Partial<AiBackendApi> = {}): AiBackendApi {
  let userRules: UserRuleEntry[] = [
    {
      id: 'user-1',
      title: 'Strict Types',
      content: 'Never use any in TypeScript.',
      globs: ['**/*.ts'],
      enabled: true,
    },
  ];
  let memories: ProjectMemoryNote[] = [
    {
      id: 'memory:build',
      slug: 'build',
      title: 'Build Check',
      relPath: '.dc/memory/build.md',
      content: 'Always run pnpm check before committing.',
      tags: ['ci'],
      source: 'user',
      updatedAtMs: 1_765_000_000_000,
      byteLen: 41,
      tokenEstimate: 11,
    },
  ];

  return {
    listProviders: vi.fn(async () => []),
    detectCliAgents: vi.fn(async () => []),
    collectProjectRules: vi.fn(async () => ({ items: [], totalBytes: 0 })),
    streamChat: vi.fn(async () => undefined),
    generateInlineCode: vi.fn(async () => ({
      originalCode: '',
      proposedCode: '',
      summary: '',
      providerLabel: 'OpenAI',
      model: 'gpt-4o-mini',
    })),
    loadMcpServers: vi.fn(async () => []),
    saveMcpServers: vi.fn(async (s) => s),
    listExposedIdeTools: vi.fn(async () => []),
    listMcpResources: vi.fn(async () => []),
    resolveMention: vi.fn(
      async (_ws: string | null, req: ResolveMentionRequest): Promise<ContextItem> => ({
        id: `mention-${req.kind}-${req.target ?? 'default'}`,
        kind: req.kind === 'gitDiff' ? 'gitDiff' : 'openFile',
        label: `@${req.kind}:${req.target ?? 'workspace'}`,
        path: req.target ?? null,
        content: `REAL_CONTENT_FOR_${req.kind}_${req.target ?? 'workspace'}`,
        byteLen: 64,
        tokenEstimate: 42,
        truncated: req.target === 'huge.log',
        originalBytes: req.target === 'huge.log' ? 500_000 : 64,
        truncationNotice:
          req.target === 'huge.log' ? 'Truncated from 500000 bytes to 64 bytes.' : null,
        redactedSecrets: 0,
        included: true,
      }),
    ),
    listMentionCandidates: vi.fn(
      async (_ws: string | null, kind: string, query?: string): Promise<MentionCandidate[]> => {
        const all: MentionCandidate[] =
          kind === 'file'
            ? [
                {
                  kind: 'file',
                  target: 'src/math.ts',
                  label: 'math.ts',
                  detail: 'src/math.ts',
                },
                {
                  kind: 'file',
                  target: 'src/index.ts',
                  label: 'index.ts',
                  detail: 'src/index.ts',
                },
              ]
            : [
                {
                  kind: 'gitDiff',
                  target: 'working',
                  label: 'Working tree diff',
                  detail: 'Unstaged changes',
                },
              ];
        const q = (query ?? '').trim().toLowerCase();
        return q
          ? all.filter(
              (c) => c.label.toLowerCase().includes(q) || c.target.toLowerCase().includes(q),
            )
          : all;
      },
    ),
    resolveEffectiveRules: vi.fn(async (): Promise<ResolvedRulesReport> => ({
      rules: [
        {
          id: 'rule:AGENTS.md',
          sourceKind: 'agentsMd',
          title: 'AGENTS.md',
          path: 'AGENTS.md',
          scope: 'root',
          matchReason: 'Workspace root rule',
          matchedGlob: null,
          precedence: 10,
          byteLen: 32,
          tokenEstimate: 8,
          truncated: false,
          truncationNotice: null,
          content: 'Follow AGENTS.md guidelines.',
        },
        {
          id: 'rule:.cursor/rules/ts.mdc',
          sourceKind: 'cursorRuleFile',
          title: 'ts.mdc',
          path: '.cursor/rules/ts.mdc',
          scope: 'glob',
          matchReason: 'Matched glob "**/*.ts"',
          matchedGlob: '**/*.ts',
          precedence: 30,
          byteLen: 48,
          tokenEstimate: 12,
          truncated: false,
          truncationNotice: null,
          content: 'Prefer signals over BehaviorSubject.',
        },
      ],
      totalBytes: 80,
      totalTokens: 20,
    })),
    loadUserRules: vi.fn(async () => [...userRules]),
    saveUserRules: vi.fn(async (next: readonly UserRuleEntry[]) => {
      userRules = [...next];
      return [...userRules];
    }),
    listProjectMemories: vi.fn(async () => [...memories]),
    saveProjectMemory: vi.fn(async (_ws: string, req: SaveProjectMemoryRequest) => {
      const slug = req.slug ?? req.title.toLowerCase().replace(/[^a-z0-9]+/g, '-');
      const note: ProjectMemoryNote = {
        id: `memory:${slug}`,
        slug,
        title: req.title,
        relPath: `.dc/memory/${slug}.md`,
        content: req.content,
        tags: [...(req.tags ?? [])],
        source: req.source ?? 'user',
        updatedAtMs: Date.now(),
        byteLen: req.content.length,
        tokenEstimate: Math.ceil(req.content.length / 4),
      };
      memories = [note, ...memories.filter((m) => m.slug !== slug)];
      return note;
    }),
    deleteProjectMemory: vi.fn(async (_ws: string, slug: string) => {
      memories = memories.filter((m) => m.slug !== slug);
      return true;
    }),
    listChatSessions: vi.fn(async () => []),
    loadChatSession: vi.fn(async () => null),
    saveChatSession: vi.fn(async (_ws, s) => ({
      id: s.id,
      title: s.title,
      workspaceRoot: s.workspaceRoot,
      providerId: s.providerId,
      model: s.model,
      createdAtMs: s.createdAtMs,
      updatedAtMs: s.updatedAtMs,
      messageCount: s.messages.length,
      preview: s.messages[0]?.content ?? '',
    })),
    deleteChatSession: vi.fn(async () => true),
    searchChatSessions: vi.fn(async () => []),
    ...overrides,
  };
}

describe('Prompt 016: Context Engine UI (MentionPicker, Chips/Preview, Rules, Memory)', () => {
  it('MentionPickerComponent supports fuzzy EN+DE aliases, keyboard navigation, and ARIA listbox/option semantics', async () => {
    const backend = createFakeContextBackend();
    await TestBed.configureTestingModule({
      imports: [MentionPickerComponent],
      providers: [{ provide: AI_BACKEND_API, useValue: backend }],
    }).compileComponents();

    const fixture = TestBed.createComponent(MentionPickerComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('query', '');
    fixture.detectChanges();

    const listbox = fixture.nativeElement.querySelector('[role="listbox"]') as HTMLElement | null;
    expect(listbox).not.toBeNull();
    expect(listbox?.id).toBe('dc-mention-picker-listbox');

    const initialOptions = fixture.nativeElement.querySelectorAll('[role="option"]');
    expect(initialOptions.length).toBeGreaterThanOrEqual(10);
    expect(initialOptions[0]?.getAttribute('aria-selected')).toBe('true');
    const firstActiveId = fixture.componentInstance.activeOptionId();
    expect(firstActiveId).toBeTruthy();

    // ArrowDown moves active option and updates aria-selected + activeOptionId
    const downEvt = new KeyboardEvent('keydown', { key: 'ArrowDown', cancelable: true });
    expect(fixture.componentInstance.handleKeydown(downEvt)).toBe(true);
    fixture.detectChanges();
    expect(fixture.componentInstance.activeOptionId()).not.toBe(firstActiveId);

    // Fuzzy German alias filter: "test-fehler" matches @test-failures
    fixture.componentRef.setInput('query', 'test-fehler');
    fixture.detectChanges();
    const filteredOptions = fixture.nativeElement.querySelectorAll('[role="option"]');
    expect(filteredOptions.length).toBe(1);
    expect(filteredOptions[0]?.textContent).toContain('@test-failures');

    // Pressing Enter resolves immediate mention kind (@test-failures)
    const resolved: ResolveMentionRequest[] = [];
    fixture.componentInstance.mentionResolved.subscribe((r) => resolved.push(r));
    const enterEvt = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true });
    expect(fixture.componentInstance.handleKeydown(enterEvt)).toBe(true);
    expect(resolved).toEqual([{ kind: 'testFailures' }]);

    // Escape closes picker
    let closedCount = 0;
    fixture.componentInstance.closed.subscribe(() => {
      closedCount += 1;
    });
    const escEvt = new KeyboardEvent('keydown', { key: 'Escape', cancelable: true });
    expect(fixture.componentInstance.handleKeydown(escEvt)).toBe(true);
    expect(closedCount).toBe(1);
  });

  it('MentionPickerComponent drills into @file candidates and resolves target via Tab/Enter', async () => {
    const backend = createFakeContextBackend();
    await TestBed.configureTestingModule({
      imports: [MentionPickerComponent],
      providers: [{ provide: AI_BACKEND_API, useValue: backend }],
    }).compileComponents();

    const fixture = TestBed.createComponent(MentionPickerComponent);
    fixture.componentRef.setInput('open', true);
    fixture.componentRef.setInput('query', 'datei');
    fixture.detectChanges();

    // Tab enters target-picker step for @file / @datei
    const tabEvt = new KeyboardEvent('keydown', { key: 'Tab', cancelable: true });
    fixture.componentInstance.handleKeydown(tabEvt);
    await fixture.whenStable();
    fixture.detectChanges();

    expect(backend.listMentionCandidates).toHaveBeenCalledWith(null, 'file', '', 25);

    const resolved: ResolveMentionRequest[] = [];
    fixture.componentInstance.mentionResolved.subscribe((r) => resolved.push(r));

    const enterEvt = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true });
    fixture.componentInstance.handleKeydown(enterEvt);
    expect(resolved.length).toBe(1);
    expect(resolved[0]?.kind).toBe('file');
    expect(resolved[0]?.target).toBe('src/math.ts');
  });

  it('AiAssistantPanelComponent renders real token-size chips, explicit truncation warning, preview content (no placeholders), and accepts drag-drop context', async () => {
    const backend = createFakeContextBackend();
    await TestBed.configureTestingModule({
      imports: [AiAssistantPanelComponent],
      providers: [{ provide: AI_BACKEND_API, useValue: backend }],
    }).compileComponents();

    const fixture = TestBed.createComponent(AiAssistantPanelComponent);
    fixture.componentRef.setInput('workspaceRoot', '/tmp/demo-ws');
    fixture.componentRef.setInput('activeFilePath', 'src/math.ts');
    fixture.detectChanges();
    await fixture.whenStable();

    const ai = TestBed.inject(AiAssistantService);

    // Attach truncated file via real mention resolution
    await ai.resolveAndAttachMention({ kind: 'file', target: 'huge.log' });
    fixture.detectChanges();

    const chip = fixture.nativeElement.querySelector(
      '[data-testid="context-chip"]',
    ) as HTMLElement | null;
    expect(chip).not.toBeNull();
    expect(chip?.textContent).toContain('42 tok');
    expect(chip?.textContent).toContain('trunc');

    // Click chip inspect button to preview real content + explicit truncation notice
    const inspectBtn = chip?.querySelector(
      '[data-testid="context-chip-inspect"]',
    ) as HTMLButtonElement | null;
    inspectBtn?.click();
    fixture.detectChanges();

    const preview = fixture.nativeElement.querySelector(
      '[data-testid="context-chip-preview"]',
    ) as HTMLElement | null;
    expect(preview).not.toBeNull();
    expect(preview?.textContent).toContain('REAL_CONTENT_FOR_file_huge.log');
    expect(preview?.textContent).toContain('Truncated from 500000 bytes to 64 bytes.');
    expect(preview?.textContent).not.toContain('// Active file:');

    // Drop a commit from Git Log onto the composer via DC_CONTEXT_DRAG_MIME
    const payload = serializeDragContextPayload({
      kind: 'commit',
      hash: 'abc1234',
      subject: 'feat: context engine',
    });
    const fakeDropEvent = {
      preventDefault: vi.fn(),
      dataTransfer: {
        getData: (mime: string) => (mime === DC_CONTEXT_DRAG_MIME ? payload : ''),
        files: [],
      },
    } as unknown as DragEvent;
    (
      fixture.componentInstance as unknown as { onComposerDrop: (e: DragEvent) => void }
    ).onComposerDrop(fakeDropEvent);
    await fixture.whenStable();
    fixture.detectChanges();

    expect(backend.resolveMention).toHaveBeenCalledWith(
      '/tmp/demo-ws',
      expect.objectContaining({ kind: 'commit', target: 'abc1234' }),
    );
  });

  it('ContextRulesMemoryDrawerComponent displays active rules (source, glob, tokens) and confirms agent memory proposals', async () => {
    const backend = createFakeContextBackend();
    await TestBed.configureTestingModule({
      imports: [ContextRulesMemoryDrawerComponent],
      providers: [{ provide: AI_BACKEND_API, useValue: backend }],
    }).compileComponents();

    const ai = TestBed.inject(AiAssistantService);
    await ai.initialize('/tmp/demo-ws');
    await ai.refreshActiveRules(['src/math.ts']);
    await ai.refreshProjectMemories();
    ai.proposeProjectMemory({
      suggestedSlug: 'deploy-policy',
      title: 'Deploy Policy',
      content: 'Never force-push main.',
      tags: ['git'],
      rationale: 'Discovered in CI workflow',
    });

    const fixture = TestBed.createComponent(ContextRulesMemoryDrawerComponent);
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).toContain('AGENTS.md');
    expect(text).toContain('ts.mdc');
    expect(text).toContain('**/*.ts');
    expect(text).toContain('20 tok');

    // Switch to Memory tab
    const tabs = fixture.nativeElement.querySelectorAll('[role="tab"]');
    expect(tabs.length).toBe(2);
    (tabs[1] as HTMLButtonElement).click();
    fixture.detectChanges();

    expect(fixture.nativeElement.textContent).toContain('Deploy Policy');
    expect(fixture.nativeElement.textContent).toContain('Confirm & Save');

    // Confirm proposal -> persists via backend.saveProjectMemory
    const confirmBtn = fixture.nativeElement.querySelector(
      '[data-testid="memory-proposal-confirm"]',
    ) as HTMLButtonElement | null;
    expect(confirmBtn).not.toBeNull();
    confirmBtn?.click();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(backend.saveProjectMemory).toHaveBeenCalledWith(
      '/tmp/demo-ws',
      expect.objectContaining({
        slug: 'deploy-policy',
        title: 'Deploy Policy',
        content: 'Never force-push main.',
        tags: ['git'],
        source: 'agent-confirmed',
      }),
    );
    expect(ai.pendingMemoryProposals().length).toBe(0);
    expect(ai.projectMemories().some((m) => m.slug === 'deploy-policy')).toBe(true);
  });

  it('Audit #1 & #7: initialize() does not inject legacy ProjectRules into chat and resolveMentionOnly keeps Agent mentions isolated from Chat', async () => {
    const backend = createFakeContextBackend({
      collectProjectRules: vi.fn(async () => ({
        items: [
          {
            id: 'legacy-agents',
            kind: 'projectRules' as const,
            label: 'AGENTS.md',
            path: 'AGENTS.md',
            content: 'LEGACY_ONLY',
            byteLen: 11,
            included: true,
          },
        ],
        totalBytes: 11,
      })),
    });
    await TestBed.configureTestingModule({
      providers: [{ provide: AI_BACKEND_API, useValue: backend }],
    }).compileComponents();

    const ai = TestBed.inject(AiAssistantService);
    await ai.initialize('/tmp/demo-ws');

    // Legacy ProjectRules item MUST NOT sit in chat contextItems (prevents rule bypass)
    expect(ai.contextItems().some((i) => i.kind === 'projectRules')).toBe(false);

    // resolveMentionOnly / resolveDroppedContextOnly MUST NOT leak chips into chat contextItems
    const item = await ai.resolveMentionOnly({ kind: 'file', target: 'src/math.ts' });
    expect(item?.content).toContain('REAL_CONTENT_FOR_file_src/math.ts');
    expect(ai.contextItems().length).toBe(0);

    const probItem = await ai.resolveDroppedContextOnly({
      kind: 'problems',
      path: 'src/math.ts',
      line: 14,
      message: 'Type mismatch',
    });
    expect(probItem).not.toBeNull();
    expect(ai.contextItems().length).toBe(0);
    expect(backend.resolveMention).toHaveBeenCalledWith(
      '/tmp/demo-ws',
      expect.objectContaining({
        kind: 'problems',
        target: 'src/math.ts',
        inlinePayload: 'src/math.ts:14 - Type mismatch',
      }),
    );
  });

  it('Audit #4: AiAgentService memoryProposed event queues proposal in AiAssistantService without auto-writing to disk', async () => {
    const aiBackend = createFakeContextBackend();
    const agentBackend = {
      listProviders: vi.fn(async () => []),
      runAgent: vi.fn(async (_req, onEvent) => {
        onEvent({
          kind: 'memoryProposed',
          proposal: {
            id: 'memprop-agent-1',
            suggestedSlug: 'test-policy',
            title: 'Test Policy',
            content: 'Always add regression tests.',
            tags: ['qa'],
            rationale: 'Observed in AGENTS.md',
          },
        });
        return {
          sessionId: 'sess-1',
          mode: 'execute',
          planState: 'none',
          plan: [],
          events: [],
          changeSet: null,
          budget: { usedTokens: 10, maxTokens: 1000, excludedByIgnore: 0, redactedSecrets: 0 },
          budgetStatus: {
            usedTokens: 10,
            maxTokens: 1000,
            usedCostUsd: 0,
            costKnown: true,
            elapsedSecs: 1,
            turns: 1,
            contextTokensEstimate: 10,
            contextWindow: 128000,
            compactionsCount: 0,
            cacheReadTokens: 0,
          },
          usage: { costKnown: true },
          blockedTools: [],
          cancelled: false,
          assistantSummary: 'Proposed memory.',
          transcript: [],
          checkpoints: [],
        };
      }),
    } as unknown as AiAgentBackendApi;

    await TestBed.configureTestingModule({
      providers: [
        { provide: AI_BACKEND_API, useValue: aiBackend },
        { provide: AI_AGENT_BACKEND_API, useValue: agentBackend },
      ],
    }).compileComponents();

    const ai = TestBed.inject(AiAssistantService);
    await ai.initialize('/tmp/demo-ws');
    const agent = TestBed.inject(AiAgentService);
    agent.setWorkspaceRoot('/tmp/demo-ws');

    // Trigger handleBackendAgentEvent directly for deterministic unit proof
    (
      agent as unknown as {
        handleBackendAgentEvent: (ev: unknown, ws: string) => void;
      }
    ).handleBackendAgentEvent(
      {
        kind: 'memoryProposed',
        proposal: {
          id: 'memprop-agent-1',
          suggestedSlug: 'test-policy',
          title: 'Test Policy',
          content: 'Always add regression tests.',
          tags: ['qa'],
          rationale: 'Observed in AGENTS.md',
        },
      },
      '/tmp/demo-ws',
    );

    expect(ai.pendingMemoryProposals().length).toBe(1);
    expect(ai.pendingMemoryProposals()[0]?.suggestedSlug).toBe('test-policy');
    expect(aiBackend.saveProjectMemory).not.toHaveBeenCalled();

    // Explicit user confirmation persists to disk
    await ai.confirmMemoryProposal('memprop-agent-1');
    expect(aiBackend.saveProjectMemory).toHaveBeenCalledWith(
      '/tmp/demo-ws',
      expect.objectContaining({
        slug: 'test-policy',
        source: 'agent-confirmed',
      }),
    );
  });

  it('Audit #6, #9 & #12: CodeAnalysisPanel uses /v1/embeddings for OpenAI, wires Hybrid Search UI, and never fakes desktop rebuild without workspace', async () => {
    const hybridResult = {
      query: 'verify jwt',
      mode: 'hybrid' as const,
      model: 'nomic-embed-text',
      hits: [
        {
          chunkId: 'src/auth.ts#1-5#0',
          relPath: 'src/auth.ts',
          symbolName: 'verifyJwt',
          symbolKind: 'function',
          startLine: 1,
          endLine: 5,
          language: 'typescript',
          snippet: 'export function verifyJwt() {}',
          score: 0.032,
          ftsScore: 1.8,
          vectorScore: 0.94,
          graphBoost: 0.002,
          matchReasons: ['FTS5 #1', 'Vector cosine 0.94'],
        },
      ],
      elapsedMs: 6,
      totalChunks: 10,
      embeddedChunks: 10,
      ignoredFiltered: 0,
      notice: null,
    };
    const analysisBackend = {
      getSemanticIndexStatus: vi.fn(async () => ({
        mode: 'hybrid' as const,
        provider: 'ollama' as const,
        model: 'nomic-embed-text',
        cloudConsent: false,
        totalChunks: 10,
        embeddedChunks: 10,
        pendingChunks: 0,
        vectorDimensions: 768,
        exactScanLimit: 50_000,
        reason: 'Hybrid active',
      })),
      loadEmbeddingConfig: vi.fn(async () => ({
        provider: 'ollama' as const,
        endpoint: 'http://127.0.0.1:11434',
        model: 'nomic-embed-text',
        cloudEmbeddingsConsent: false,
        batchSize: 32,
      })),
      saveEmbeddingConfig: vi.fn(async (cfg) => cfg),
      rebuildSemanticIndex: vi.fn(async () => ({
        mode: 'hybrid' as const,
        provider: 'ollama' as const,
        model: 'nomic-embed-text',
        cloudConsent: false,
        totalChunks: 10,
        embeddedChunks: 10,
        pendingChunks: 0,
        vectorDimensions: 768,
        exactScanLimit: 50_000,
        reason: 'Rebuilt',
      })),
      hybridSearch: vi.fn(async () => hybridResult),
      startBackgroundIndex: vi.fn(async () => 'key'),
      cancelBackgroundIndex: vi.fn(async () => true),
      getIndexStats: vi.fn(async () => ({
        indexedFiles: 5,
        skippedFiles: 0,
        removedFiles: 0,
        totalSymbols: 10,
        totalImports: 4,
        totalCssVariables: 0,
        elapsedMs: 2,
        dbSizeBytes: 1024,
      })),
      getWorkspaceMetrics: vi.fn(async () => []),
      getCodeClones: vi.fn(async () => []),
      getDeadCode: vi.fn(async () => []),
      invalidateCaches: vi.fn(async () => ({
        indexedFiles: 0,
        skippedFiles: 0,
        removedFiles: 0,
        totalSymbols: 0,
        totalImports: 0,
        totalCssVariables: 0,
        elapsedMs: 1,
        dbSizeBytes: 0,
      })),
    } as unknown as CodeAnalysisBackendApi;

    await TestBed.configureTestingModule({
      imports: [CodeAnalysisPanelComponent],
      providers: [{ provide: CODE_ANALYSIS_BACKEND_API, useValue: analysisBackend }],
    }).compileComponents();

    const store = TestBed.inject(CodeAnalysisService);

    // Audit #12: Desktop-backed rebuild with NO workspace root MUST NOT return fake totalChunks: 12
    const emptyRebuild = await store.rebuildSemanticIndex('');
    expect(emptyRebuild.totalChunks).toBe(0);
    expect(emptyRebuild.reason).toContain('Open a workspace first');
    expect(emptyRebuild.reason).not.toContain('Browser preview mode');

    // Audit #6: OpenAI provider defaults to /v1/embeddings
    const fixture = TestBed.createComponent(CodeAnalysisPanelComponent);
    fixture.componentRef.setInput('initialTab', 'indexer');
    fixture.detectChanges();
    await fixture.whenStable();

    fixture.componentInstance.onEmbeddingProviderChange({
      target: { value: 'openAi' },
    } as unknown as Event);
    expect(fixture.componentInstance.draftEmbeddingEndpoint()).toBe(
      'https://api.openai.com/v1/embeddings',
    );

    // Audit #9: Interactive Hybrid Search UI executes runHybridSearch and renders ranked hit
    store.workspaceRoot.set('/tmp/demo-ws');
    fixture.componentInstance.hybridSearchQuery.set('verify jwt');
    await fixture.componentInstance.onRunHybridSearch();
    fixture.detectChanges();

    const hitEl = fixture.nativeElement.querySelector(
      '[data-testid="semantic-hybrid-hit"]',
    ) as HTMLElement | null;
    expect(hitEl).not.toBeNull();
    expect(hitEl?.textContent).toContain('src/auth.ts:1-5');
    expect(hitEl?.textContent).toContain('vec=0.940');
  });

  it('Audit #8: SettingsToolsPageComponent renders and saves User-Wide AI Rules', async () => {
    const backend = createFakeContextBackend();
    await TestBed.configureTestingModule({
      imports: [SettingsToolsPageComponent],
      providers: [{ provide: AI_BACKEND_API, useValue: backend }],
    }).compileComponents();

    const fixture = TestBed.createComponent(SettingsToolsPageComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const section = fixture.nativeElement.querySelector(
      '[data-testid="settings-user-rules-section"]',
    ) as HTMLElement | null;
    expect(section).not.toBeNull();
    expect(section?.textContent).toContain('Strict Types');

    fixture.componentInstance.newRuleTitle.set('Prefer Pure Rust');
    fixture.componentInstance.newRuleGlobs.set('**/*.rs');
    fixture.componentInstance.newRuleContent.set('No tauri dependency in crates/*.');
    await fixture.componentInstance.addUserRule();
    fixture.detectChanges();

    expect(backend.saveUserRules).toHaveBeenCalledWith(
      expect.arrayContaining([
        expect.objectContaining({
          title: 'Prefer Pure Rust',
          globs: ['**/*.rs'],
        }),
      ]),
    );
  });
});
