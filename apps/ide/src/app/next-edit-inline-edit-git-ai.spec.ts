import { TestBed } from '@angular/core/testing';
import {
  DIFF_BACKEND_API,
  FileCompareComponent,
  InMemoryDiffBackend,
} from '@dev-commander/file-compare';
import {
  GIT_BACKEND_API,
  GitBrowserComponent,
  InMemoryGitBackend,
} from '@dev-commander/git-browser';
import {
  SHELL_BACKEND_API,
  InMemoryShellBackend,
  ShellAiPromptBarComponent,
  ShellConsoleComponent,
} from '@dev-commander/shell-console';
import {
  EDITOR_BACKEND_API,
  EditorNextEditProposal,
  InMemoryEditorBackend,
  SuperEditorComponent,
  composeInlineEditFromHunks,
  computeInlineEditHunks,
  isNextEditProposalFresh,
  isNextEditSuppressed,
  resolveNextEditTabAction,
} from '@dev-commander/super-editor';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { WorkbenchStatusBarComponent } from './workbench/workbench-status-bar.component';
import { IdeWorkbenchController } from './workbench/ide-workbench.controller';

describe('Prompt 017: Next-Edit, Streamed Inline-Edit (Rope Anchors), AI Git & Terminal', () => {
  beforeAll(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* jsdom stub */
        }
        unobserve(): void {
          /* jsdom stub */
        }
        disconnect(): void {
          /* jsdom stub */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  afterEach(() => {
    TestBed.resetTestingModule();
  });

  it('Next-Edit: shows diff preview & gutter marker, Tab jumps then Tab applies atomically, Esc dismisses, and stale version discards', async () => {
    const editorBackend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: editorBackend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'math.ts',
        path: '/ws/math.ts',
        language: 'typescript',
        text: 'export function add(a: number, b: number, c: number) {\n  return a + b;\n}\n',
      },
    ]);
    fixture.componentRef.setInput('nextEditEnabled', true);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 40));
    fixture.detectChanges();

    const editor = fixture.componentInstance;
    const bufId = editor.activeBufferId()!;
    const version = editor.getBufferVersion(bufId);

    // Caret starts at line 1, col 1; Next-Edit targets line 2.
    const proposal: EditorNextEditProposal = {
      proposalId: 'ne-1',
      targetBufferId: bufId,
      targetFilePath: '/ws/math.ts',
      expectedVersion: version,
      startLine: 2,
      startColumn: 3,
      endLine: 2,
      endColumn: 16,
      originalText: 'return a + b;',
      replacementText: 'return a + b + c;',
      rationale: 'Include parameter c',
      providerLabel: 'Local Test',
      model: 'next-edit-fast',
      latencyMs: 18,
    };

    editor.setNextEditProposal(proposal);
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="next-edit-diff-preview"]')?.textContent).toContain(
      'return a + b + c;',
    );
    expect(el.querySelector('[data-testid="next-edit-del"]')?.textContent).toContain(
      'return a + b;',
    );
    expect(el.querySelector('[data-testid="next-edit-gutter-marker"]')).not.toBeNull();

    // 1st Tab: caret is on line 1, proposal is on line 2 -> jumps to target line without modifying text yet.
    expect(resolveNextEditTabAction(proposal, bufId, { line: 1, column: 1 }, false)).toBe(
      'jump-in-file',
    );
    const jumped = await editor.handleNextEditTab();
    expect(jumped).toBe(true);
    expect(editor.primaryFrame()?.caret.line).toBe(2);
    expect(await editorBackend.getBufferText(bufId)).toContain('return a + b;');

    // 2nd Tab: applies atomically at exact Rope coordinates.
    const applied = await editor.handleNextEditTab();
    expect(applied).toBe(true);
    const updatedText = await editorBackend.getBufferText(bufId);
    expect(updatedText).toContain('return a + b + c;');
    expect(editor.activeNextEditProposal()).toBeNull();

    // Stale proposal with old version is strictly discarded.
    const staleProposal: EditorNextEditProposal = {
      ...proposal,
      proposalId: 'ne-stale',
      expectedVersion: version, // version has incremented after apply
    };
    expect(isNextEditProposalFresh(staleProposal, bufId, editor.getBufferVersion(bufId))).toBe(
      false,
    );
    editor.setNextEditProposal(staleProposal);
    expect(editor.activeNextEditProposal()).toBeNull();

    // Fresh proposal can be dismissed via clearNextEditProposal (Esc path).
    const freshProposal: EditorNextEditProposal = {
      ...proposal,
      proposalId: 'ne-esc',
      expectedVersion: editor.getBufferVersion(bufId),
      originalText: 'return a + b + c;',
      replacementText: 'return a + b + c + 1;',
    };
    editor.setNextEditProposal(freshProposal);
    expect(editor.activeNextEditProposal()?.proposalId).toBe('ne-esc');
    editor.clearNextEditProposal();
    expect(editor.activeNextEditProposal()).toBeNull();
  });

  it('Next-Edit: strictly suppresses during IME composition, active snippet session, or open completion popup', () => {
    expect(
      isNextEditSuppressed({
        isComposing: true,
        hasActiveSnippet: false,
        completionPopupOpen: false,
        readOnly: false,
        largeFileMode: false,
        inlineEditOpen: false,
      }),
    ).toBe(true);
    expect(
      isNextEditSuppressed({
        isComposing: false,
        hasActiveSnippet: true,
        completionPopupOpen: false,
        readOnly: false,
        largeFileMode: false,
        inlineEditOpen: false,
      }),
    ).toBe(true);
    expect(
      isNextEditSuppressed({
        isComposing: false,
        hasActiveSnippet: false,
        completionPopupOpen: true,
        readOnly: false,
        largeFileMode: false,
        inlineEditOpen: false,
      }),
    ).toBe(true);
    expect(
      isNextEditSuppressed({
        isComposing: false,
        hasActiveSnippet: false,
        completionPopupOpen: false,
        readOnly: false,
        largeFileMode: false,
        inlineEditOpen: false,
      }),
    ).toBe(false);
  });

  it('Streamed Inline-Edit: Rope anchor preserves positional stability on duplicate text (proves indexOf removal), supports per-hunk accept/reject & enclosing block without selection', async () => {
    const editorBackend = new InMemoryEditorBackend();
    const duplicateSource = [
      'export function first() {',
      '  const value = compute(1);',
      '  return value;',
      '}',
      '',
      'export function second() {',
      '  const value = compute(1);',
      '  return value;',
      '}',
      '',
    ].join('\n');

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: editorBackend }],
    });

    const fixture = TestBed.createComponent(SuperEditorComponent);
    fixture.componentRef.setInput('initialBuffers', [
      {
        title: 'dup.ts',
        path: '/ws/dup.ts',
        language: 'typescript',
        text: duplicateSource,
      },
    ]);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 40));
    fixture.detectChanges();

    const editor = fixture.componentInstance;
    const bufId = editor.activeBufferId()!;

    // Select the SECOND identical `const value = compute(1);` on line 7 (NOT line 2!).
    await editorBackend.setSelection(bufId, { line: 7, column: 3 }, { line: 7, column: 28 });
    const refreshed = await editorBackend.getViewportFrame(bufId, 1, 30, 0, 120);
    editor.primaryFrame.set(refreshed);

    const anchor = await editor.openInlineEdit();
    expect(anchor?.mode).toBe('selection');
    expect(anchor?.startLine).toBe(7);
    expect(anchor?.endLine).toBe(7);

    // Stream updated code into the inline diff zone directly inside <dc-super-editor>.
    editor.updateInlineEditStreamState({
      proposedCode: 'const value = compute(999);',
      streaming: false,
      activeRulesCount: 2,
      modelLabel: 'Loopback LLM / test',
    });
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('[data-testid="inline-edit-zone"]')).not.toBeNull();
    expect(el.querySelector('[data-testid="ie-diff-view"]')).not.toBeNull();
    expect(el.querySelector('[data-testid="ie-hunk-accept"]')).not.toBeNull();
    expect(el.querySelector('[data-testid="ie-hunk-reject"]')).not.toBeNull();
    expect(el.querySelector('[data-testid="ie-followup-input"]')).not.toBeNull();
    expect(el.querySelector('[data-testid="ie-rules-badge"]')?.textContent).toContain('2');
    expect(el.querySelector('[data-testid="ie-accept-all"]')).not.toBeNull();

    // Accept the inline edit -> ONLY line 7 changes, line 2 (the first duplicate!) stays untouched!
    (el.querySelector('[data-testid="ie-accept-all"]') as HTMLButtonElement).click();
    await new Promise((r) => setTimeout(r, 30));

    const finalText = await editorBackend.getBufferText(bufId);
    const lines = finalText.split('\n');
    expect(lines[1]).toBe('  const value = compute(1);');
    expect(lines[6]).toBe('  const value = compute(999);');

    // Per-hunk partial accept/reject helper verification
    const hunks = computeInlineEditHunks('a\nb\nc\nd', 'A\nb\nc\nD');
    expect(hunks.length).toBe(2);
    const merged = composeInlineEditFromHunks('a\nb\nc\nd', [
      { ...hunks[0]!, status: 'accepted' },
      { ...hunks[1]!, status: 'rejected' },
    ]);
    expect(merged).toBe('A\nb\nc\nd');

    // Without selection: resolves enclosing block via backend.getEnclosingBlock
    await editorBackend.setCaret(bufId, { line: 7, column: 10 });
    const frameAtLine7 = await editorBackend.getViewportFrame(bufId, 1, 30, 0, 120);
    editor.primaryFrame.set(frameAtLine7);
    const blockAnchor = await editor.openInlineEdit();
    expect(blockAnchor?.mode).toBe('enclosingBlock');
    expect(blockAnchor?.startLine).toBe(6);
    expect(blockAnchor?.endLine).toBe(9);
  });

  it('AI Git Workflows: disables all AI Git buttons honestly when aiAvailable=false (zero fake templates)', async () => {
    const gitBackend = new InMemoryGitBackend();
    const diffBackend = new InMemoryDiffBackend();
    TestBed.configureTestingModule({
      imports: [GitBrowserComponent],
      providers: [
        { provide: GIT_BACKEND_API, useValue: gitBackend },
        { provide: DIFF_BACKEND_API, useValue: diffBackend },
      ],
    });

    const fixture = TestBed.createComponent(GitBrowserComponent);
    fixture.componentRef.setInput('aiAvailable', false);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 40));
    fixture.componentInstance.setTab('commit');
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const commitBtn = el.querySelector('[data-testid="git-ai-commit-btn"]') as HTMLButtonElement;
    const prBtn = el.querySelector('[data-testid="git-ai-pr-btn"]') as HTMLButtonElement;
    const reviewBtn = el.querySelector('[data-testid="git-ai-review-btn"]') as HTMLButtonElement;
    const hint = el.querySelector('[data-testid="git-ai-disabled-hint"]');

    expect(commitBtn?.disabled).toBe(true);
    expect(prBtn?.disabled).toBe(true);
    expect(reviewBtn?.disabled).toBe(true);
    expect(hint?.textContent).toContain('Configure an AI provider in Settings');
  });

  it('3-Way Merge AI Suggest: disabled without provider, and when enabled displays reviewable proposal without auto-applying', async () => {
    const diffBackend = new InMemoryDiffBackend();
    TestBed.configureTestingModule({
      imports: [FileCompareComponent],
      providers: [{ provide: DIFF_BACKEND_API, useValue: diffBackend }],
    });

    const fixture = TestBed.createComponent(FileCompareComponent);
    fixture.componentRef.setInput('mode', 'merge');
    fixture.componentRef.setInput('baseContent', 'const x = 1;\n');
    fixture.componentRef.setInput('mergeLeftContent', 'const x = 2;\n');
    fixture.componentRef.setInput('mergeRightContent', 'const x = 3;\n');
    fixture.componentRef.setInput('aiAvailable', false);
    fixture.detectChanges();
    await new Promise((r) => setTimeout(r, 40));
    fixture.detectChanges();

    const el = fixture.nativeElement as HTMLElement;
    const suggestBtnDisabled = el.querySelector(
      '[data-testid="merge-ai-suggest-btn"]',
    ) as HTMLButtonElement;
    expect(suggestBtnDisabled).not.toBeNull();
    expect(suggestBtnDisabled.disabled).toBe(true);

    // Enable AI with a suggester -> must show reviewable proposal, NEVER auto-apply to mergedText!
    const suggester = vi.fn(async () => ({
      resolvedContent: 'const x = 2 + 3;',
      explanation: 'Combine both updates safely.',
      providerLabel: 'Test LLM',
      model: 'test-1',
    }));
    fixture.componentRef.setInput('aiAvailable', true);
    fixture.componentRef.setInput('mergeAiSuggester', suggester);
    fixture.detectChanges();

    const beforeResolved = fixture.componentInstance.mergeResult().chunks[0]?.resolvedLines;
    const suggestBtn = el.querySelector(
      '[data-testid="merge-ai-suggest-btn"]',
    ) as HTMLButtonElement;
    expect(suggestBtn.disabled).toBe(false);
    suggestBtn.click();
    await new Promise((r) => setTimeout(r, 30));
    fixture.detectChanges();

    expect(suggester).toHaveBeenCalledTimes(1);
    expect(fixture.componentInstance.mergeResult().chunks[0]?.resolvedLines).toEqual(
      beforeResolved,
    ); // NOT auto-applied!
    expect(el.querySelector('[data-testid="merge-ai-suggestion-box"]')?.textContent).toContain(
      'const x = 2 + 3;',
    );

    // Explicit user click applies the reviewed suggestion
    (el.querySelector('[data-testid="merge-ai-apply-btn"]') as HTMLButtonElement).click();
    await new Promise((r) => setTimeout(r, 30));
    fixture.detectChanges();
    const allResolved = fixture.componentInstance
      .mergeResult()
      .chunks.flatMap((c) => c.resolvedLines ?? [])
      .join('\n');
    expect(allResolved).toContain('const x = 2 + 3;');
  });

  it('Terminal AI Explain/Fix: disabled without provider, refuses keyword fallback on desktop, and requires explicit confirmation before PTY run', async () => {
    const shellBackend = new InMemoryShellBackend();
    TestBed.configureTestingModule({
      imports: [ShellConsoleComponent, ShellAiPromptBarComponent],
      providers: [{ provide: SHELL_BACKEND_API, useValue: shellBackend }],
    });

    const barFixture = TestBed.createComponent(ShellAiPromptBarComponent);
    barFixture.componentRef.setInput('aiAvailable', false);
    barFixture.componentRef.setInput('isDesktop', true);
    barFixture.detectChanges();

    const el = barFixture.nativeElement as HTMLElement;
    const genBtn = el.querySelector('[data-testid="shell-ai-generate-btn"]') as HTMLButtonElement;
    expect(genBtn?.disabled).toBe(true);
    expect(el.querySelector('[data-testid="shell-ai-disabled-hint"]')).not.toBeNull();

    // Desktop mode with aiAvailable=true but NO backend generator refuses heuristic fallback!
    barFixture.componentRef.setInput('aiAvailable', true);
    barFixture.componentInstance.goal.set('list large files');
    await barFixture.componentInstance.generateCommand();
    barFixture.detectChanges();
    expect(barFixture.componentInstance.suggestion()).toBeNull();
    expect(el.querySelector('[data-testid="shell-ai-error"]')?.textContent).toContain(
      'Configure an AI provider',
    );

    // With aiAvailable=true + real explainer, suggested command is NEVER auto-executed without explicit Run click.
    const ranCommands: string[] = [];
    barFixture.componentInstance.runCommand.subscribe((cmd) => ranCommands.push(cmd));
    const explainer = vi.fn(async () => ({
      explanation: 'TypeScript compiler missing dependency.',
      rootCause: 'Module not installed',
      suggestedCommand: 'pnpm install',
      risk: 'modifiesFiles' as const,
      requiresConfirmation: true,
      shell: 'zsh',
      providerLabel: 'Test LLM',
      model: 'test-1',
    }));
    barFixture.componentRef.setInput('errorFixExplainer', explainer);
    barFixture.detectChanges();

    await barFixture.componentInstance.explainSelectedOutput(
      'TS2307: Cannot find module foo',
      'pnpm build',
      1,
    );
    barFixture.detectChanges();

    expect(explainer).toHaveBeenCalledTimes(1);
    expect(ranCommands).toEqual([]); // Must NOT auto-execute!
    expect(el.querySelector('[data-testid="shell-ai-fix-result"]')?.textContent).toContain(
      'TypeScript compiler missing dependency.',
    );
    expect(barFixture.componentInstance.commandDraft()).toBe('pnpm install');
  });

  it('Statusbar Inline Completion Pill: renders honest 4 states & offers explicit opt-in Cloud onboarding with privacy notice', async () => {
    TestBed.configureTestingModule({
      imports: [WorkbenchStatusBarComponent],
      providers: [IdeWorkbenchController],
    });

    const fixture = TestBed.createComponent(WorkbenchStatusBarComponent);
    const wb = fixture.componentInstance.wb;
    fixture.detectChanges();

    // Simulate backend reporting no local Ollama model but cloud provider available -> noModel + onboarding!
    wb.aiAssistantService['inlineCompletionStatusSignal'].set({
      state: 'noModel',
      configuredMode: 'localFim',
      activeModel: null,
      activeProviderLabel: null,
      localModelsCount: 0,
      cloudProviderAvailable: true,
      cloudProviderLabel: 'Anthropic Claude',
      cloudOptInRecommended: true,
      telemetry: {
        sampleCount: 2,
        cacheHits: 0,
        lastLatencyMs: 44,
        p50LatencyMs: 44,
        p95LatencyMs: 62,
        targetLocalMs: 300,
        targetCloudMs: 600,
      },
    });
    fixture.detectChanges();

    const pill = (fixture.nativeElement as HTMLElement).querySelector(
      '#dc-inline-completion-pill',
    ) as HTMLButtonElement;
    expect(pill?.textContent).toContain('AI: No Model');
    expect(pill?.getAttribute('data-state')).toBe('noModel');

    // Open popover -> verify explicit opt-in card with privacy notice (NOT silently enabled!)
    wb.inlineCompletionPopoverOpen.set(true);
    fixture.detectChanges();

    const onboarding = (fixture.nativeElement as HTMLElement).querySelector(
      '[data-testid="cloud-completion-onboarding"]',
    );
    expect(onboarding).not.toBeNull();
    expect(onboarding?.textContent).toContain('never enabled automatically');
    expect(wb.settingsStore.committed().codeCompletion.cloudCompletionConsent).toBe(false);

    // Clicking explicit opt-in accepts consent and switches mode to cloud.
    const optInBtn = (fixture.nativeElement as HTMLElement).querySelector(
      '#dc-inline-cloud-optin-btn',
    ) as HTMLButtonElement;
    optInBtn.click();
    fixture.detectChanges();

    expect(wb.settingsStore.committed().codeCompletion.cloudCompletionConsent).toBe(true);
    expect(wb.settingsStore.committed().codeCompletion.inlineCompletionMode).toBe('cloud');

    // Switching to Off updates status honestly.
    wb.setInlineCompletionModeFromStatusBar('off');
    fixture.detectChanges();
    expect(wb.inlineCompletionStatusBarState()).toBe('off');
    expect(pill?.textContent).toContain('AI: Off');
  });
});
