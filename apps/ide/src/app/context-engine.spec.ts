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
});
