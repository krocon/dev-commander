import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DcSafeHtmlDirective, renderMarkdownGfm } from '@dev-commander/super-editor';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { ExtensionHostService } from '../extensions/extension-host.service';
import {
  enrichPromptWithExtensionContexts,
  extensionSlashCommandToMcpPromptInfo,
  parseMcpSlashPromptArgs,
  tryExecuteExtensionChatSlash,
} from './ai-extension-chat.helper';
import {
  AiCodeApplyRequest,
  AiMarkdownSegment,
  CliAgentLaunchRequest,
  CliAgentProfile,
  ContextItem,
  McpAuthKind,
  McpPromptInfo,
  McpTransportKind,
  ModelCatalogEntry,
  QuickAiActionKind,
  ResolveMentionRequest,
  ThinkingEffort,
} from './ai.models';
import {
  AiAssistantService,
  estimateContextTokens,
  formatContextBytes,
  formatContextTokens,
  formatContextWindow,
  getProviderConsoleUrl,
  getProviderKindLabel,
  parseMarkdownSegments,
} from './ai.service';
import { DC_CONTEXT_DRAG_MIME, parseDragContextPayload } from './context-drag.models';
import {
  ContextDrawerTab,
  ContextRulesMemoryDrawerComponent,
} from './context-rules-memory-drawer.component';
import { MentionPickerComponent } from './mention-picker.component';

interface QuickActionDescriptor {
  readonly kind: QuickAiActionKind;
  readonly label: string;
}

const QUICK_ACTIONS: readonly QuickActionDescriptor[] = [
  { kind: 'explainCode', label: 'Explain Code' },
  { kind: 'fixDiagnostic', label: 'Fix Diagnostic' },
  { kind: 'generateUnitTests', label: 'Generate Unit Tests' },
  { kind: 'generateCommitMessage', label: 'Commit Message' },
];

@Component({
  selector: 'dc-ai-assistant-panel',
  imports: [
    DcIconComponent,
    DcSafeHtmlDirective,
    MentionPickerComponent,
    ContextRulesMemoryDrawerComponent,
  ],
  host: {
    class: 'dc-ai-assistant-host',
  },
  templateUrl: './ai-assistant-panel.component.html',
  styleUrl: './ai-assistant-panel.component.css',
})
export class AiAssistantPanelComponent {
  protected readonly ai = inject(AiAssistantService);
  private readonly extensionHost = inject(ExtensionHostService, { optional: true });
  protected readonly mentionPickerRef = viewChild(MentionPickerComponent);

  readonly workspaceRoot = input<string>('/workspace/dev-commander');
  readonly activeFilePath = input<string | null>(null);
  readonly activeSelection = input<string>('');
  readonly activeDiagnostic = input<string | null>(null);
  readonly openTabPaths = input<readonly string[]>([]);

  readonly launchCliAgent = output<CliAgentLaunchRequest>();
  readonly insertCodeAtCaret = output<string>();
  readonly applyCodeViaDiff = output<AiCodeApplyRequest>();
  readonly commitMessageGenerated = output<string>();
  readonly openExternalUrl = output<string>();

  protected readonly quickActions = QUICK_ACTIONS;
  protected readonly draftPrompt = signal<string>('');
  protected readonly inspectedContextId = signal<string | null>(null);
  protected readonly mcpDrawerOpen = signal<boolean>(false);
  protected readonly connectDrawerOpen = signal<boolean>(false);
  protected readonly systemPromptDrawerOpen = signal<boolean>(false);
  protected readonly draftApiKey = signal<string>('');
  protected readonly apiKeyVisible = signal<boolean>(false);
  protected readonly addMcpFormOpen = signal<boolean>(false);
  protected readonly newMcpName = signal<string>('');
  protected readonly newMcpTransport = signal<McpTransportKind>('stdio');
  protected readonly newMcpCommand = signal<string>('');
  protected readonly newMcpArgs = signal<string>('');
  protected readonly newMcpUrl = signal<string>('');
  protected readonly newMcpAuthKind = signal<McpAuthKind>('none');
  protected readonly newMcpBearerEnv = signal<string>('');
  protected readonly newMcpHeaders = signal<string>('');
  protected readonly copyFeedback = signal<string | null>(null);
  protected readonly mentionPickerOpen = signal<boolean>(false);
  protected readonly mentionQuery = signal<string>('');
  protected readonly mentionTriggerIndex = signal<number>(-1);
  protected readonly composerDragOver = signal<boolean>(false);
  protected readonly contextDrawerOpen = signal<boolean>(false);
  protected readonly contextDrawerTab = signal<ContextDrawerTab>('rules');
  protected readonly historySearchOpen = signal<boolean>(false);
  protected readonly historySearchQuery = signal<string>('');

  protected readonly formattedContextTokens = computed<string>(() =>
    formatContextTokens(this.ai.totalContextTokens()),
  );

  protected readonly activeReferencedPaths = computed<readonly string[]>(() => {
    const out: string[] = [];
    const active = this.activeFilePath()?.trim();
    if (active) {
      out.push(active);
    }
    for (const item of this.ai.includedContextItems()) {
      if (item.path) {
        out.push(item.path);
      }
    }
    return out;
  });

  protected readonly matchingSlashPrompts = computed<readonly McpPromptInfo[]>(() => {
    const draft = this.draftPrompt().trim();
    if (!draft.startsWith('/')) {
      return [];
    }
    const query = draft.slice(1).toLowerCase();
    const extPrompts = (this.extensionHost?.chatSlashCommands() ?? []).map(
      extensionSlashCommandToMcpPromptInfo,
    );
    const prompts = [...extPrompts, ...this.ai.allMcpPrompts()];
    if (!query || query === 'mcp' || query === 'mcp:') {
      return prompts.slice(0, 10);
    }
    return prompts
      .filter((p) => {
        const full = `mcp:${p.serverId}:${p.name}`.toLowerCase();
        return full.includes(query) || p.name.toLowerCase().includes(query);
      })
      .slice(0, 10);
  });

  protected readonly consoleUrlForActiveProvider = computed<string | null>(() => {
    const provider = this.ai.activeProvider();
    return provider ? getProviderConsoleUrl(provider.kind) : null;
  });

  protected readonly formattedContextBytes = computed(() =>
    formatContextBytes(this.ai.includedContextBytes()),
  );

  protected readonly inspectedContext = computed<ContextItem | null>(() => {
    const id = this.inspectedContextId();
    if (!id) {
      return null;
    }
    return this.ai.contextItems().find((item) => item.id === id) ?? null;
  });

  protected readonly firstAvailableCliAgent = computed<CliAgentProfile | null>(
    () => this.ai.cliAgents().find((a) => a.available) ?? this.ai.cliAgents()[0] ?? null,
  );

  protected readonly selectableThinkingEfforts = computed<readonly ThinkingEffort[]>(() =>
    this.ai.activeModelAllowedEfforts().filter((effort) => effort !== 'off'),
  );

  protected readonly formattedUsageSummary = computed<string | null>(() => {
    const tokens = this.ai.lastUsageTokens();
    if (tokens === null) {
      return null;
    }
    const parts: string[] = [`Last turn: ${tokens} tokens`];
    const cacheRead = this.ai.lastCacheReadTokens() ?? 0;
    const cacheWrite = this.ai.lastCacheCreationTokens() ?? 0;
    if (cacheRead > 0 || cacheWrite > 0) {
      const cacheBits: string[] = [];
      if (cacheRead > 0) {
        cacheBits.push(`read ${cacheRead}`);
      }
      if (cacheWrite > 0) {
        cacheBits.push(`write ${cacheWrite}`);
      }
      parts.push(`cache ${cacheBits.join(', ')}`);
    }
    const thinkingTokens = this.ai.lastThinkingTokens() ?? 0;
    if (thinkingTokens > 0) {
      parts.push(`thinking ${thinkingTokens}`);
    }
    const costKnown = this.ai.lastCostKnown();
    const costUsd = this.ai.lastEstimatedCostUsd();
    if (costKnown === true && costUsd !== null) {
      parts.push(`$${costUsd < 0.01 ? costUsd.toFixed(4) : costUsd.toFixed(3)}`);
    } else if (costKnown === false) {
      parts.push('Cost unknown');
    }
    return parts.join(' | ');
  });

  constructor() {
    effect(() => {
      const root = this.workspaceRoot();
      void this.ai.initialize(root);
    });
  }

  protected providerKindLabel(kind: Parameters<typeof getProviderKindLabel>[0]): string {
    return getProviderKindLabel(kind);
  }

  protected formatProviderOptionLabel(
    label: string,
    kind: Parameters<typeof getProviderKindLabel>[0],
  ): string {
    const kindLabel = getProviderKindLabel(kind);
    if (!kindLabel || label.trim().toLowerCase().includes(kindLabel.trim().toLowerCase())) {
      return label;
    }
    return `${label} (${kindLabel})`;
  }

  protected formatBytes(bytes: number): string {
    return formatContextBytes(bytes);
  }

  protected segmentsFor(markdown: string): readonly AiMarkdownSegment[] {
    return parseMarkdownSegments(markdown);
  }

  protected renderMarkdownHtml(text: string): string {
    return renderMarkdownGfm(text).html;
  }

  protected onMarkdownClick(event: Event): void {
    const target = event.target as HTMLElement | null;
    const anchor = target?.closest<HTMLAnchorElement>('a[href]');
    if (!anchor) {
      return;
    }
    const href = anchor.getAttribute('href')?.trim() ?? '';
    if (/^https?:\/\//i.test(href)) {
      event.preventDefault();
      this.openExternalUrl.emit(href);
    }
  }

  protected onProviderChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.ai.selectProvider(value);
  }

  protected onModelChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.ai.setActiveModel(value);
  }

  protected formatModelOptionLabel(entry: ModelCatalogEntry): string {
    const ctx = entry.contextWindow > 0 ? ` (${formatContextWindow(entry.contextWindow)})` : '';
    const name = entry.displayName && entry.displayName !== entry.id ? entry.displayName : entry.id;
    return `${name}${ctx}`;
  }

  protected modelsRefreshTooltip(): string {
    const discovery = this.ai.activeProviderDiscovery();
    if (!discovery) {
      return 'Refresh available models from provider';
    }
    const source = discovery.fromDiscovery
      ? discovery.fromCache
        ? 'live (cached)'
        : 'live'
      : 'offline catalog';
    return `Models loaded from ${source} (${discovery.models.length}). Click to refresh.`;
  }

  protected formatThinkingEffortLabel(effort: ThinkingEffort): string {
    switch (effort) {
      case 'off':
        return 'Off';
      case 'minimal':
        return 'Minimal';
      case 'low':
        return 'Low';
      case 'medium':
        return 'Medium';
      case 'high':
        return 'High';
      case 'xhigh':
        return 'Extra High';
      case 'max':
        return 'Max';
    }
  }

  protected onThinkingEffortChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as ThinkingEffort;
    this.ai.setThinkingEffort(value);
  }

  protected onReadToolsToggle(event: Event): void {
    this.ai.setEnableReadTools((event.target as HTMLInputElement).checked);
  }

  protected toggleSystemPromptDrawer(): void {
    this.systemPromptDrawerOpen.update((open) => !open);
  }

  protected onSystemPromptInput(event: Event): void {
    this.ai.setCustomSystemPrompt((event.target as HTMLTextAreaElement).value);
  }

  protected onLaunchCliAgent(profile: CliAgentProfile): void {
    const request = this.ai.buildCliLaunchRequest(
      profile,
      'interactive',
      this.workspaceRoot(),
      this.draftPrompt().trim() || undefined,
    );
    this.launchCliAgent.emit(request);
  }

  protected attachActiveFile(): void {
    const path = this.activeFilePath()?.trim();
    if (!path) {
      this.openMentionPickerManual();
      return;
    }
    void this.ai.resolveAndAttachMention({ kind: 'file', target: path });
  }

  protected attachActiveSymbol(): void {
    const snippet = this.activeSelection().trim();
    if (snippet) {
      void this.ai.resolveAndAttachMention({
        kind: 'selection',
        target: this.activeFilePath(),
        inlinePayload: snippet,
      });
      return;
    }
    this.openMentionPickerManual();
  }

  protected attachGitDiff(): void {
    void this.ai.resolveAndAttachMention({ kind: 'gitDiff', target: 'workingTree' });
  }

  protected formatItemTokens(item: ContextItem): string {
    return formatContextTokens(item.tokenEstimate ?? estimateContextTokens(item.content));
  }

  protected openMentionPickerManual(): void {
    this.mentionQuery.set('');
    this.mentionTriggerIndex.set(-1);
    this.mentionPickerOpen.set(true);
  }

  protected closeMentionPicker(): void {
    this.mentionPickerOpen.set(false);
    this.mentionQuery.set('');
    this.mentionTriggerIndex.set(-1);
  }

  protected toggleContextDrawer(tab: ContextDrawerTab): void {
    if (this.contextDrawerOpen() && this.contextDrawerTab() === tab) {
      this.contextDrawerOpen.set(false);
      return;
    }
    this.contextDrawerTab.set(tab);
    this.contextDrawerOpen.set(true);
    void this.ai.refreshActiveRules(this.activeReferencedPaths());
    void this.ai.refreshProjectMemories();
  }

  protected toggleHistorySearch(): void {
    const next = !this.historySearchOpen();
    this.historySearchOpen.set(next);
    if (next) {
      void this.ai.hydratePersistedChatSessions();
    }
  }

  protected onHistorySearchInput(event: Event): void {
    const q = (event.target as HTMLInputElement).value;
    this.historySearchQuery.set(q);
    void this.ai.searchPersistedChats(q);
  }

  protected async openSavedSession(sessionId: string): Promise<void> {
    await this.ai.openPersistedChatSession(sessionId);
    this.historySearchOpen.set(false);
  }

  protected onMentionPicked(request: ResolveMentionRequest): void {
    const triggerIdx = this.mentionTriggerIndex();
    if (triggerIdx >= 0) {
      const current = this.draftPrompt();
      const before = current.slice(0, triggerIdx).trimEnd();
      this.draftPrompt.set(before ? `${before} ` : '');
    }
    this.closeMentionPicker();
    const enriched: ResolveMentionRequest = {
      ...request,
      inlinePayload:
        request.kind === 'selection' && !request.inlinePayload
          ? this.activeSelection()
          : request.kind === 'openTabs' && !request.inlinePayload && this.openTabPaths().length > 0
            ? this.openTabPaths().join('\n')
            : request.inlinePayload,
      target:
        request.kind === 'selection' && !request.target
          ? (this.activeFilePath() ?? undefined)
          : request.target,
    };
    void this.ai.resolveAndAttachMention(enriched);
  }

  protected onComposerDragOver(event: DragEvent): void {
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'copy';
    }
    this.composerDragOver.set(true);
  }

  protected onComposerDragLeave(): void {
    this.composerDragOver.set(false);
  }

  protected onComposerDrop(event: DragEvent): void {
    event.preventDefault();
    this.composerDragOver.set(false);
    const dt = event.dataTransfer;
    if (!dt) {
      return;
    }
    const dcPayload = parseDragContextPayload(dt.getData(DC_CONTEXT_DRAG_MIME));
    if (dcPayload) {
      void this.ai.attachDroppedContext(dcPayload);
      return;
    }
    if (dt.files && dt.files.length > 0) {
      for (const file of Array.from(dt.files)) {
        if (file.type.startsWith('image/')) {
          this.readAndAttachImageFile(file);
        }
      }
      return;
    }
    const plain = dt.getData('text/plain').trim();
    if (plain && !plain.includes('\n')) {
      void this.ai.resolveAndAttachMention({ kind: 'file', target: plain });
    }
  }

  protected onComposerPaste(event: ClipboardEvent): void {
    const items = event.clipboardData?.items;
    if (!items) {
      return;
    }
    for (const item of Array.from(items)) {
      if (item.type.startsWith('image/')) {
        const file = item.getAsFile();
        if (file) {
          event.preventDefault();
          this.readAndAttachImageFile(file);
        }
      }
    }
  }

  private readAndAttachImageFile(file: File): void {
    const reader = new FileReader();
    reader.onload = () => {
      const dataUrl = typeof reader.result === 'string' ? reader.result : '';
      if (!dataUrl) {
        return;
      }
      void this.ai.resolveAndAttachMention({
        kind: 'image',
        label: `@image:${file.name || 'pasted'}`,
        inlinePayload: dataUrl,
        mimeType: file.type || 'image/png',
      });
    };
    reader.readAsDataURL(file);
  }

  protected inspectContext(item: ContextItem): void {
    this.inspectedContextId.update((curr) => (curr === item.id ? null : item.id));
  }

  protected removeContext(id: string): void {
    if (this.inspectedContextId() === id) {
      this.inspectedContextId.set(null);
    }
    this.ai.removeContextItem(id);
  }

  protected async runQuickAction(kind: QuickAiActionKind): Promise<void> {
    const snippet = this.activeSelection().trim() || this.draftPrompt().trim();
    const extra = this.activeDiagnostic() ?? undefined;
    const reply = await this.ai.runQuickAction(kind, snippet, extra);
    if (kind === 'generateCommitMessage' && reply.trim().length > 0) {
      this.commitMessageGenerated.emit(reply);
    }
  }

  protected onPromptInput(event: Event): void {
    const textarea = event.target as HTMLTextAreaElement;
    const val = textarea.value;
    this.draftPrompt.set(val);

    const caret = textarea.selectionStart ?? val.length;
    const prefix = val.slice(0, caret);
    const match = /(?:^|\s)@([^\n]*)$/.exec(prefix);
    if (match) {
      const atIdx = prefix.lastIndexOf('@');
      this.mentionTriggerIndex.set(atIdx);
      this.mentionQuery.set(match[1] ?? '');
      this.mentionPickerOpen.set(true);
    } else if (this.mentionTriggerIndex() >= 0) {
      this.closeMentionPicker();
    }
  }

  protected onPromptKeydown(event: KeyboardEvent): void {
    if (this.mentionPickerOpen() && this.mentionPickerRef()?.handleKeydown(event)) {
      return;
    }
    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
      event.preventDefault();
      void this.sendDraft();
    }
  }

  protected submitPrompt(event: Event): void {
    event.preventDefault();
    void this.sendDraft();
  }

  protected async copyCode(code: string): Promise<void> {
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard) {
        await navigator.clipboard.writeText(code);
      }
      this.copyFeedback.set('Code copied to clipboard.');
    } catch {
      this.copyFeedback.set('Clipboard unavailable in current context.');
    }
  }

  protected toggleMcpDrawer(): void {
    this.mcpDrawerOpen.update((open) => !open);
  }

  protected toggleConnectDrawer(): void {
    this.connectDrawerOpen.update((open) => !open);
  }

  protected openConnectDrawer(): void {
    this.connectDrawerOpen.set(true);
  }

  protected providerBadgeLabel(provider: {
    readonly kind: Parameters<typeof getProviderKindLabel>[0];
    readonly apiKeyEnvVar: string | null;
    readonly credentialSource?: string;
    readonly ready?: boolean;
    readonly hasCredentials?: boolean;
  }): string {
    if (provider.kind === 'claudeCodeCli') {
      return provider.ready !== false && provider.hasCredentials !== false
        ? 'Claude Login'
        : 'Sign in';
    }
    if (provider.kind === 'localOpenAi') {
      return 'Local';
    }
    const source = provider.credentialSource ?? '';
    if (source.startsWith('keyring:')) {
      return 'Keychain';
    }
    if (source.startsWith('env:')) {
      return `Env: ${provider.apiKeyEnvVar ?? 'KEY'}`;
    }
    if (provider.ready === false || provider.hasCredentials === false) {
      return 'Connect Key';
    }
    return provider.apiKeyEnvVar ? `Env: ${provider.apiKeyEnvVar}` : 'Connected';
  }

  protected providerBadgeTooltip(provider: {
    readonly kind: Parameters<typeof getProviderKindLabel>[0];
    readonly apiKeyEnvVar: string | null;
    readonly credentialSource?: string;
    readonly ready?: boolean;
    readonly hasCredentials?: boolean;
  }): string {
    if (provider.kind === 'claudeCodeCli') {
      const auth = this.ai.claudeAuthStatus();
      if (auth?.loggedIn) {
        const who = auth.accountLabel ?? auth.subscription ?? 'claude.ai';
        return `Signed in to Claude Code (${who}). Click to manage login.`;
      }
      return 'Click to sign in to Claude Code in your browser.';
    }
    if (provider.kind === 'localOpenAi') {
      return 'Local OpenAI-compatible server (no API key required)';
    }
    const source = provider.credentialSource ?? '';
    if (source.startsWith('keyring:')) {
      return `API key loaded securely from OS Keychain (${provider.apiKeyEnvVar ?? 'KEY'}). Click to update or remove.`;
    }
    if (source.startsWith('env:')) {
      return `API key loaded from environment variable ${provider.apiKeyEnvVar ?? 'KEY'}. Click to also store in OS Keychain.`;
    }
    return `Click to save ${provider.apiKeyEnvVar ?? 'API key'} in OS Keychain.`;
  }

  protected async startClaudeBrowserLogin(mode: 'claudeAi' | 'console'): Promise<void> {
    const status = await this.ai.signInWithClaudeBrowser(mode);
    if (status?.loggedIn) {
      this.connectDrawerOpen.set(false);
    }
  }

  protected onApiKeyInput(event: Event): void {
    this.draftApiKey.set((event.target as HTMLInputElement).value);
  }

  protected async submitApiKey(event: Event, providerId: string): Promise<void> {
    event.preventDefault();
    const saved = await this.ai.saveProviderApiKey(providerId, this.draftApiKey());
    if (saved) {
      this.draftApiKey.set('');
      this.apiKeyVisible.set(false);
      this.connectDrawerOpen.set(false);
    }
  }

  protected async removeStoredApiKey(providerId: string): Promise<void> {
    await this.ai.removeProviderApiKey(providerId);
  }

  protected openProviderConsole(url: string): void {
    this.openExternalUrl.emit(url);
  }

  protected toggleAddMcpForm(): void {
    this.addMcpFormOpen.update((open) => !open);
  }

  protected onMcpTransportChange(event: Event): void {
    this.newMcpTransport.set((event.target as HTMLSelectElement).value as McpTransportKind);
  }

  protected onMcpAuthChange(event: Event): void {
    this.newMcpAuthKind.set((event.target as HTMLSelectElement).value as McpAuthKind);
  }

  protected onMcpField(
    field: 'name' | 'command' | 'args' | 'url' | 'bearerEnv' | 'headers',
    event: Event,
  ): void {
    const value = (event.target as HTMLInputElement).value;
    if (field === 'name') {
      this.newMcpName.set(value);
    } else if (field === 'command') {
      this.newMcpCommand.set(value);
    } else if (field === 'args') {
      this.newMcpArgs.set(value);
    } else if (field === 'url') {
      this.newMcpUrl.set(value);
    } else if (field === 'bearerEnv') {
      this.newMcpBearerEnv.set(value);
    } else {
      this.newMcpHeaders.set(value);
    }
  }

  protected async submitAddMcpServer(event: Event): Promise<void> {
    event.preventDefault();
    const name = this.newMcpName().trim();
    const transport = this.newMcpTransport();
    if (!name) {
      return;
    }
    if (transport === 'stdio') {
      const command = this.newMcpCommand().trim();
      if (!command) {
        return;
      }
      const args = this.newMcpArgs()
        .split(/\s+/)
        .map((part) => part.trim())
        .filter((part) => part.length > 0);
      await this.ai.addMcpServerFull({ name, transport, command, args });
    } else {
      const url = this.newMcpUrl().trim();
      if (!url) {
        return;
      }
      const headers: Record<string, string> = {};
      for (const pair of this.newMcpHeaders().split(';')) {
        const idx = pair.indexOf(':');
        if (idx > 0) {
          const k = pair.slice(0, idx).trim();
          const v = pair.slice(idx + 1).trim();
          if (k && v) {
            headers[k] = v;
          }
        }
      }
      await this.ai.addMcpServerFull({
        name,
        transport,
        url,
        headers,
        authKind: this.newMcpAuthKind(),
        bearerTokenEnvVar: this.newMcpBearerEnv().trim() || null,
      });
    }
    this.newMcpName.set('');
    this.newMcpCommand.set('');
    this.newMcpArgs.set('');
    this.newMcpUrl.set('');
    this.newMcpBearerEnv.set('');
    this.newMcpHeaders.set('');
    this.addMcpFormOpen.set(false);
  }

  protected async connectMcpOAuth(serverId: string): Promise<void> {
    const res = await this.ai.startMcpOAuth(serverId);
    if (res?.authorizationUrl) {
      this.openExternalUrl.emit(res.authorizationUrl);
    }
  }

  protected async scanExternalImports(): Promise<void> {
    await this.ai.scanExternalMcpImports();
  }

  protected async confirmExternalImports(): Promise<void> {
    const toImport = this.ai
      .externalMcpImports()
      .filter((c) => !c.alreadyConfigured)
      .map((c) => c.config);
    await this.ai.importExternalMcpServers(toImport);
  }

  protected async attachMcpResource(serverId: string, uri: string, name: string): Promise<void> {
    const content = await this.ai.readMcpResourceContent(serverId, uri);
    if (content) {
      this.ai.addContextItem('openFile', `@mcp:${name}`, content.text, uri, true);
    }
  }

  protected async applyMcpPromptSlash(prompt: McpPromptInfo): Promise<void> {
    if (prompt.serverId.startsWith('ext:')) {
      const md = await tryExecuteExtensionChatSlash(this.extensionHost, `/${prompt.name}`);
      if (md) {
        this.draftPrompt.set(md);
      }
      return;
    }
    const parsedArgs = parseMcpSlashPromptArgs(this.draftPrompt(), prompt);
    const result = await this.ai.executeMcpPrompt(prompt.serverId, prompt.name, parsedArgs);
    if (result && result.messages.length > 0) {
      this.draftPrompt.set(result.messages.map((m) => m.text).join('\n\n'));
    }
  }

  private async sendDraft(): Promise<void> {
    const prompt = this.draftPrompt().trim();
    if (!prompt) {
      return;
    }
    if (prompt.startsWith('/')) {
      const extMarkdown = await tryExecuteExtensionChatSlash(this.extensionHost, prompt);
      if (extMarkdown) {
        this.draftPrompt.set('');
        await this.ai.sendMessage(extMarkdown);
        return;
      }
      const token = prompt.split(/\s+/)[0].slice(1);
      const matched = this.ai.allMcpPrompts().find((p) => {
        const qualified = `mcp:${p.serverId}:${p.name}`;
        return token === qualified || token === p.name;
      });
      if (matched) {
        const parsedArgs = parseMcpSlashPromptArgs(prompt, matched);
        const result = await this.ai.executeMcpPrompt(matched.serverId, matched.name, parsedArgs);
        if (result && result.messages.length > 0) {
          this.draftPrompt.set('');
          await this.ai.sendMessage(result.messages.map((m) => m.text).join('\n\n'));
          return;
        }
      }
    }
    const enriched = await enrichPromptWithExtensionContexts(this.extensionHost, prompt);
    this.draftPrompt.set('');
    await this.ai.sendMessage(enriched);
  }
}
