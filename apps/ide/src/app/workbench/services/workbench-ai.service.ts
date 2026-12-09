import { GitBranchReviewFinding } from '@dev-commander/git-browser/backend';
import {
  AgentSessionConflictEvent,
  AiAgentLocationEvent,
  AiCodeApplyRequest,
  AiDiffReviewRequest,
  AiDiskFileSyncEvent,
  CliAgentLaunchRequest,
  InlineAiAcceptEvent,
  LspDiagnostic,
  ManagedAgentSession,
  MentionKind,
  TestNode,
  TodoItem,
} from '@dev-commander/ide-workbench/tokens';
import type { TerminalExplainErrorEvent } from '@dev-commander/shell-console/ai-agent';
import {
  EditorNextEditProposal,
  InlineEditAnchor,
  InlineEditMentionChip,
  InlineEditMentionOption,
  LanguageId,
} from '@dev-commander/super-editor/core';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { ShellProfile } from '../../core/backend/ide-backend.api';
import { Injectable } from '@angular/core';
import { WorkbenchHost } from './workbench-host.token';

@Injectable({ providedIn: 'root' })
export class WorkbenchAiService {
  private wb!: WorkbenchHost;

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    catalog.registerHandler('tools.aiAgent', () => this.wb.nav.selectRightTool('ai-agent'));
    catalog.registerHandler('tools.agentSessions', () => this.openAgentSessionsCenter());
    catalog.registerHandler('ai.newAgentTask', () => {
      this.openAgentSessionsCenter();
      this.wb.agentSessionsService.openNewTaskComposer({
        title: '',
        prompt: '',
        entrySource: 'sessionsCenter',
      });
    });
    catalog.registerHandler('ai.newAgentTaskFromSelection', () => {
      this.onNewAgentTaskFromEditorSelection({
        filePath: this.wb.computed.activeFileDisplayPath(),
        line: this.wb.activeEditorFrame()?.caret?.line ?? 1,
        selection: this.wb.computed.activeEditorSelectionOrLine(),
      });
    });
  }

  onAiLaunchCli(req: CliAgentLaunchRequest): void {
    this.wb.nav.ensureBottomTool('terminal');
    setTimeout(() => {
      void this.wb
        .shellRef()
        ?.launchProfileById(req.profile.id, this.wb.computed.activeProjectRoot());
    }, 50);
    this.wb.lastRunMessage.set(`AI CLI launched: ${req.profile.label} (${req.program})`);
  }

  onAiApplyDiff(req: AiCodeApplyRequest): void {
    const cached = this.wb.activeBufferText();
    const openDiff = (leftContent: string): void => {
      this.wb.git.openCustomDiff({
        leftLabel: `${this.wb.computed.activeFileDisplayName()} (Current)`,
        rightLabel: `${this.wb.computed.activeFileDisplayName()} (AI Proposal)`,
        leftContent,
        rightContent: req.code,
      });
      this.wb.toastService.show(`Reviewing AI diff (${req.language})`, { severity: 'info' });
    };
    if (!cached && this.wb.backend.isDesktop) {
      void this.wb.tabs.resolveActiveBufferTextOnDemand().then(openDiff);
      return;
    }
    openDiff(cached);
  }

  onAiInsertCodeAtCaret(code: string): void {
    void this.wb
      .editorRef()
      ?.insertTextAtCaret(code)
      .then((applied) => {
        if (applied) {
          void this.wb
            .editorRef()
            ?.getActiveBufferText()
            .then((text) => this.wb.activeBufferText.set(text));
          this.wb.toastService.show('Inserted AI code at caret', { severity: 'success' });
        }
      });
  }

  onInlineAiAccepted(ev: InlineAiAcceptEvent): void {
    this.wb.inlineAiOpen.set(false);
    const editor = this.wb.editorRef();
    if (editor) {
      void (async () => {
        await editor.ready;
        const applied = editor.applyInlineReplacement
          ? await editor.applyInlineReplacement(ev.originalCode, ev.acceptedCode)
          : await editor.insertTextAtCaret(ev.acceptedCode);
        if (applied) {
          const text = await editor.getActiveBufferText();
          this.wb.activeBufferText.set(text);
        }
      })();
    }
    this.wb.lastRunMessage.set(`Applied AI change to ${ev.filePath}`);
    this.wb.toastService.show(`Applied AI change to ${ev.filePath}`, { severity: 'success' });
  }

  onMcpStatusPillClick(): void {
    this.wb.lspStatusPopoverOpen.set(false);
    const nextOpen = !this.wb.mcpStatusPopoverOpen();
    this.wb.mcpStatusPopoverOpen.set(nextOpen);
    if (nextOpen) {
      void this.wb.aiAssistantService.refreshIdeMcpState();
    }
  }

  onInlineCompletionPillClick(): void {
    const next = !this.wb.inlineCompletionPopoverOpen();
    this.wb.inlineCompletionPopoverOpen.set(next);
    if (next) {
      this.wb.lspStatusPopoverOpen.set(false);
      this.wb.mcpStatusPopoverOpen.set(false);
      const cc = this.wb.settingsStore.committed().codeCompletion;
      const lt = this.wb.settingsStore.committed().languagesAndTools;
      const mode =
        cc.inlineCompletionMode === 'off' || !lt.aiInlineCompletionEnabled
          ? 'disabled'
          : cc.inlineCompletionMode === 'cloud'
            ? 'cloudFim'
            : 'localFim';
      void this.wb.aiAssistantService.refreshInlineCompletionStatus(
        mode,
        cc.cloudCompletionConsent,
        cc.localFimBaseUrl,
        cc.localFimModel || null,
      );
    }
  }

  setInlineCompletionModeFromStatusBar(mode: 'local' | 'cloud' | 'off'): void {
    const cc = this.wb.settingsStore.committed().codeCompletion;
    if (mode === 'cloud' && !cc.cloudCompletionConsent) {
      // Never silently enable Cloud Completion without explicit opt-in consent.
      this.wb.toastService.show('Explicit opt-in required for Cloud Completion', {
        detail: 'Confirm the privacy notice in the Inline Completion popover to enable Cloud FIM.',
        severity: 'warning',
      });
      return;
    }
    this.wb.settingsStore.patchCodeCompletion({
      inlineCompletionMode: mode === 'local' ? 'localMultiLine' : mode,
    });
    if (
      mode !== 'off' &&
      !this.wb.settingsStore.committed().languagesAndTools.aiInlineCompletionEnabled
    ) {
      this.wb.settingsStore.patchLanguagesAndTools({ aiInlineCompletionEnabled: true });
    }
    if (!this.wb.settingsStore.editing()) {
      this.wb.settingsStore.apply();
    }
    this.wb.lastRunMessage.set(`Inline completion mode: ${mode}`);
  }

  acceptCloudCompletionOptIn(): void {
    this.wb.settingsStore.patchCodeCompletion({
      cloudCompletionConsent: true,
      cloudOnboardingDismissed: true,
      inlineCompletionMode: 'cloud',
    });
    if (!this.wb.settingsStore.committed().languagesAndTools.aiInlineCompletionEnabled) {
      this.wb.settingsStore.patchLanguagesAndTools({ aiInlineCompletionEnabled: true });
    }
    if (!this.wb.settingsStore.editing()) {
      this.wb.settingsStore.apply();
    }
    this.wb.toastService.show('Cloud Inline Completion enabled', {
      detail:
        'Code context around the caret will be sent to your configured cloud provider (.dcaiignore respected).',
      severity: 'info',
    });
  }

  dismissCloudCompletionOnboarding(): void {
    this.wb.settingsStore.patchCodeCompletion({ cloudOnboardingDismissed: true });
    if (!this.wb.settingsStore.editing()) {
      this.wb.settingsStore.apply();
    }
  }

  async openInlineAiPrompt(explicitOriginalCode?: string): Promise<void> {
    const editor = this.wb.editorRef();
    if (
      editor &&
      !this.wb.computed.showWelcomeScreen() &&
      this.wb.activeEditorWorkspacePanel() === null
    ) {
      this.wb.runtime.inlineEditHistory = [];
      const anchor = await editor.openInlineEdit();
      if (anchor) {
        return;
      }
    }
    if (explicitOriginalCode !== undefined && explicitOriginalCode.trim().length > 0) {
      this.wb.inlineAiOriginalCode.set(explicitOriginalCode);
    } else {
      const selected = editor ? await editor.getSelectedTextOrCurrentLine() : '';
      if (selected.trim().length > 0) {
        this.wb.inlineAiOriginalCode.set(selected);
      } else {
        const frame = this.wb.activeEditorFrame();
        const caretLine = frame?.lines.find((l) => l.lineNumber === frame.caret.line)?.text ?? '';
        this.wb.inlineAiOriginalCode.set(caretLine || this.wb.activeBufferText().slice(0, 600));
      }
    }
    this.wb.inlineAiOpen.set(true);
  }

  onInlineEditStopRequested(): void {
    if (this.wb.runtime.inlineEditAbortController) {
      this.wb.runtime.inlineEditAbortController.abort();
      this.wb.runtime.inlineEditAbortController = null;
    }
    this.wb.editorRef()?.updateInlineEditStreamState({ streaming: false });
  }

  async onInlineEditStreamRequested(ev: {
    readonly anchor: InlineEditAnchor;
    readonly filePath: string;
    readonly language: LanguageId;
    readonly originalCode: string;
    readonly surroundingPrefix: string;
    readonly surroundingSuffix: string;
    readonly instruction: string;
    readonly isFollowUp: boolean;
    readonly mentions: readonly InlineEditMentionChip[];
  }): Promise<void> {
    const editor = this.wb.editorRef();
    if (!editor) {
      return;
    }
    if (this.wb.runtime.inlineEditAbortController) {
      this.wb.runtime.inlineEditAbortController.abort();
    }
    const controller = new AbortController();
    this.wb.runtime.inlineEditAbortController = controller;

    if (!ev.isFollowUp) {
      this.wb.runtime.inlineEditHistory = [];
    }
    const extraContext =
      ev.mentions.length > 0
        ? {
            items: ev.mentions.map((m) => ({
              id: m.id,
              kind: 'openFile' as const,
              label: m.label,
              path: m.path ?? null,
              content: m.content,
              byteLen: m.content.length,
              included: true,
              pinned: true,
              tokenEstimate: m.tokenEstimate,
            })),
            totalTokens: ev.mentions.reduce((sum, m) => sum + m.tokenEstimate, 0),
            totalBytes: ev.mentions.reduce((sum, m) => sum + m.content.length, 0),
          }
        : null;
    let latestProposed = '';

    try {
      const proposal = await this.wb.aiAssistantService.streamInlineEdit(
        {
          filePath: ev.filePath,
          language: ev.language,
          originalCode: ev.originalCode,
          prompt: ev.instruction,
          scopeMode: ev.anchor.mode,
          enclosingNodeKind: ev.anchor.nodeKind ?? null,
          surroundingPrefix: ev.surroundingPrefix,
          surroundingSuffix: ev.surroundingSuffix,
          extraContext,
          conversationHistory: this.wb.runtime.inlineEditHistory,
          workspaceRoot: this.wb.computed.activeProjectRoot() || null,
        },
        (streamEv) => {
          if (controller.signal.aborted) {
            return;
          }
          latestProposed = streamEv.fullText;
          editor.updateInlineEditStreamState({
            proposedCode: streamEv.fullText,
            streaming: !streamEv.done,
            activeRulesCount: streamEv.activeRulesCount,
            modelLabel: `${streamEv.providerLabel} / ${streamEv.model}`,
          });
        },
        controller.signal,
      );
      if (controller.signal.aborted) {
        return;
      }
      const finalCode = proposal.proposedCode || latestProposed;
      this.wb.runtime.inlineEditHistory = [
        ...this.wb.runtime.inlineEditHistory,
        { instruction: ev.instruction, proposedCode: finalCode },
      ];
      editor.updateInlineEditStreamState({
        proposedCode: finalCode,
        streaming: false,
        error: null,
        modelLabel: `${proposal.providerLabel} / ${proposal.model}`,
      });
    } catch (err) {
      if (controller.signal.aborted) {
        editor.updateInlineEditStreamState({ streaming: false });
        return;
      }
      editor.updateInlineEditStreamState({
        streaming: false,
        error: err instanceof Error ? err.message : 'Inline edit failed.',
      });
    } finally {
      if (this.wb.runtime.inlineEditAbortController === controller) {
        this.wb.runtime.inlineEditAbortController = null;
      }
    }
  }

  async onInlineEditMentionQueryChanged(rawQuery: string): Promise<void> {
    const trimmed = rawQuery.trim();
    let kind: MentionKind = 'file';
    let query = trimmed;
    const colonIdx = trimmed.indexOf(':');
    if (colonIdx > 0) {
      const prefix = trimmed.slice(0, colonIdx).toLowerCase();
      if (
        prefix === 'file' ||
        prefix === 'symbol' ||
        prefix === 'folder' ||
        prefix === 'problems' ||
        prefix === 'commit' ||
        prefix === 'terminal'
      ) {
        kind = prefix;
        query = trimmed.slice(colonIdx + 1);
      } else if (prefix === 'git') {
        kind = 'gitDiff';
        query = trimmed.slice(colonIdx + 1);
      }
    }
    const candidates = await this.wb.aiAssistantService.listMentionCandidates(kind, query, 8);
    this.wb.inlineEditMentionOptions.set(
      candidates.map((c) => ({
        kind: c.kind,
        label: c.label,
        target: c.target,
        detail: c.detail ?? null,
      })),
    );
  }

  async onInlineEditMentionRequested(option: InlineEditMentionOption): Promise<void> {
    const editor = this.wb.editorRef();
    if (!editor) {
      return;
    }
    const kind = option.kind as MentionKind;
    const resolved = await this.wb.aiAssistantService.resolveMentionOnly({
      kind,
      target: option.target,
    });
    if (resolved) {
      editor.attachInlineEditMentionChip({
        id: resolved.id,
        kind: option.kind,
        label: resolved.label,
        path: resolved.path ?? null,
        content: resolved.content,
        tokenEstimate: resolved.tokenEstimate ?? Math.ceil(resolved.content.length / 4),
      });
    }
  }

  async onNextEditCrossFileJump(proposal: EditorNextEditProposal): Promise<void> {
    if (!proposal.targetFilePath) {
      return;
    }
    await this.wb.openFileInEditor(
      proposal.targetFilePath,
      proposal.startLine,
      proposal.startColumn,
    );
    const editor = this.wb.editorRef();
    const activeBufId = editor?.activeBufferId();
    if (editor && activeBufId) {
      editor.setNextEditProposal({
        ...proposal,
        targetBufferId: activeBufId,
      });
    }
  }

  onEditorAiCodeAction(req: {
    readonly filePath: string;
    readonly line: number;
    readonly selectedText: string;
    readonly language: LanguageId;
  }): void {
    void this.openInlineAiPrompt(req.selectedText);
    this.wb.lastRunMessage.set(`AI Quick Action at ${req.filePath}:${req.line}`);
  }

  onShellExplainError(ev: TerminalExplainErrorEvent): void {
    const effectiveRoot = ev.cwd?.trim() || this.wb.computed.activeProjectRoot();
    if (effectiveRoot) {
      this.wb.aiAgentService.setWorkspaceRoot(effectiveRoot);
    }
    this.wb.aiAgentInitialTab.set('agent');
    this.wb.nav.ensureRightTool('ai-agent');
    const outputSummary = ev.recentOutput.join('\n');
    const terminalContext = `Command: ${ev.command}\nExit code: ${ev.exitCode}\nWorking dir: ${ev.cwd}\n\nOutput:\n${outputSummary}`;
    this.wb.aiAssistantService.addContextItem(
      'terminalError',
      `@terminal (exit ${ev.exitCode})`,
      terminalContext,
      ev.cwd || null,
      true,
    );
    const goal = `Explain terminal failure (exit ${ev.exitCode}) for "${ev.command}" in ${ev.cwd}:\n${outputSummary}`;
    this.wb.aiAgentService.runGoal(goal);
    this.wb.lastRunMessage.set(`AI explaining exit code ${ev.exitCode} for: ${ev.command}`);
    this.wb.toastService.show(`Sent terminal error (exit ${ev.exitCode}) to AI Agent`, {
      detail: ev.command,
      severity: 'info',
    });
  }

  onAiAgentOpenLocation(loc: AiAgentLocationEvent): void {
    void this.wb.openFileInEditor(loc.filePath, loc.line, loc.column ?? 1).then(async () => {
      await this.wb.tabs.refreshOpenEditorBuffersForPaths([{ filePath: loc.filePath }]);
    });
  }

  onAiAgentFilesModified(events: readonly AiDiskFileSyncEvent[]): void {
    void this.wb.tabs.refreshOpenEditorBuffersForPaths(events);
  }

  onAiAgentDiffReview(req: AiDiffReviewRequest): void {
    this.wb.git.openCustomDiff({
      leftLabel: req.leftLabel,
      rightLabel: req.rightLabel,
      leftContent: req.originalContent,
      rightContent: req.proposedContent,
    });
  }

  openAgentSessionsCenter(): void {
    this.wb.nav.ensureBottomTool('agent-sessions');
    const root = this.wb.computed.activeProjectRoot().trim();
    if (root) {
      void this.wb.agentSessionsService.bindWorkspace(root);
    }
  }

  onNewAgentTaskFromEditorSelection(ev: {
    readonly filePath: string;
    readonly line: number;
    readonly selection: string;
  }): void {
    this.openAgentSessionsCenter();
    const snippet = ev.selection.trim();
    this.wb.agentSessionsService.openNewTaskComposer({
      title: `Edit ${ev.filePath.split('/').pop() ?? ev.filePath}:${ev.line}`,
      prompt: snippet
        ? `Update selection in \`${ev.filePath}\` around line ${ev.line}:\n\n\`\`\`\n${snippet}\n\`\`\``
        : `Inspect and improve \`${ev.filePath}\` around line ${ev.line}.`,
      entrySource: 'editorSelection',
    });
  }

  onFixProblemWithAgent(diag: LspDiagnostic): void {
    this.openAgentSessionsCenter();
    const fileLabel = diag.uri.replace(/^file:\/\//i, '');
    const line = diag.range.start.line;
    const codeTag = diag.code ? ` (${diag.code})` : '';
    this.wb.agentSessionsService.openNewTaskComposer({
      title: `Fix ${diag.severity}${codeTag}: ${fileLabel.split('/').pop() ?? fileLabel}:${line}`,
      prompt: `Fix this ${diag.severity} diagnostic${codeTag} in \`${fileLabel}\` at line ${line}:\n${diag.message}`,
      entrySource: 'problems',
    });
  }

  onFixFailedTestWithAgent(node: TestNode): void {
    this.openAgentSessionsCenter();
    const title = `Fix failing test: ${node.label}`;
    const fileInfo = node.filePath ? ` in \`${node.filePath}\`` : '';
    const msg = node.failure?.message ? `\n\n${node.failure.message}` : '';
    this.wb.agentSessionsService.openNewTaskComposer({
      title,
      prompt: `Fix failing test \`${node.fullName}\`${fileInfo}.${msg}`,
      entrySource: 'testExplorer',
    });
    void Promise.all([
      import('@dev-commander/ide-workbench/testing-service'),
      node.filePath
        ? this.wb.testRunnerService.planAffectedForFiles([node.filePath]).catch(() => null)
        : Promise.resolve(null),
    ])
      .then(([mod, plan]) => {
        const affected = plan?.affectedFiles?.length
          ? plan.affectedFiles
          : node.filePath
            ? [node.filePath]
            : [];
        this.wb.agentSessionsService.openNewTaskComposer({
          title,
          prompt: mod.buildFixFailedTestPrompt(node, affected),
          entrySource: 'testExplorer',
        });
      })
      .catch(() => undefined);
  }

  onFixReviewFindingWithAgent(finding: GitBranchReviewFinding): void {
    this.openAgentSessionsCenter();
    const fixNote = finding.suggestedFix ? `\n\nSuggested fix:\n${finding.suggestedFix}` : '';
    this.wb.agentSessionsService.openNewTaskComposer({
      title: `Fix ${finding.severity} ${finding.category}: ${finding.title}`,
      prompt: `Fix code review finding in \`${finding.filePath}:${finding.line}\` (${finding.severity} / ${finding.category}):\n\n${finding.title}\n${finding.message}${fixNote}`,
      entrySource: 'prComment',
    });
  }

  onFixPrCommentWithAgent(ev: {
    readonly prNumber: number;
    readonly prTitle: string;
    readonly comment: {
      readonly id: string;
      readonly author: string;
      readonly body: string;
      readonly filePath?: string | null;
      readonly line?: number | null;
    };
  }): void {
    this.openAgentSessionsCenter();
    const loc = ev.comment.filePath ? ` on \`${ev.comment.filePath}:${ev.comment.line ?? 1}\`` : '';
    this.wb.agentSessionsService.openNewTaskComposer({
      title: `Address PR #${ev.prNumber} comment`,
      prompt: `Address PR #${ev.prNumber} (${ev.prTitle}) review comment by ${ev.comment.author}${loc}:\n\n${ev.comment.body}`,
      entrySource: 'prComment',
    });
  }

  onDelegateTodoToAgent(todo: TodoItem): void {
    this.openAgentSessionsCenter();
    this.wb.agentSessionsService.openNewTaskComposer({
      title: `${todo.tag}: ${todo.text.slice(0, 40) || todo.filePath}`,
      prompt: `Implement ${todo.tag} in \`${todo.filePath}\` at line ${todo.line}:\n${todo.text}`,
      entrySource: 'todoExplorer',
    });
  }

  onOpenManagedSessionInAgentPanel(session: ManagedAgentSession): void {
    this.wb.aiAgentService.openManagedSession(session);
    this.wb.aiAgentInitialTab.set('agent');
    this.wb.nav.ensureRightTool('ai-agent');
  }

  onAgentSessionConflictResolve(ev: AgentSessionConflictEvent): void {
    const firstFile = ev.conflictingFiles[0];
    if (!firstFile) {
      return;
    }
    const repoRoot = ev.workspaceRoot || this.wb.computed.activeProjectRoot();
    if (this.wb.gitBackend.getConflictVersions) {
      void this.wb.gitBackend
        .getConflictVersions(repoRoot, firstFile)
        .then((payload) => {
          this.wb.git.onGitResolveConflict(payload);
        })
        .catch(() => {
          this.wb.git.onGitResolveConflict({
            path: firstFile,
            base: '',
            left: '',
            right: '',
          });
        });
    } else {
      this.wb.git.onGitResolveConflict({
        path: firstFile,
        base: '',
        left: '',
        right: '',
      });
    }
  }

  onAgentSessionGitChanged(): void {
    this.wb.toastService.show('Agent session changes integrated into working branch.', {
      severity: 'success',
    });
  }

  launchAiAgent(profile: ShellProfile): void {
    this.wb.nav.ensureBottomTool('terminal');
    setTimeout(() => {
      void this.wb.shellRef()?.launchProfileById(profile.id, this.wb.computed.activeProjectRoot());
    }, 50);
    this.wb.lastRunMessage.set(`AI Agent profile selected: ${profile.label} (${profile.command})`);
  }
}
