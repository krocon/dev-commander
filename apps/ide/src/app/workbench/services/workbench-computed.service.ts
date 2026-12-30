import { Injectable, computed } from '@angular/core';
import type { CompareViewMode } from '@dev-commander/file-compare';
import {
  CollabAvailableAgentSession,
  CollabAvailableTerminal,
  CreateGistDraft,
  CreateGistResult,
  InlineCompletionStatusKind,
  SwitcherOpenTabItem,
  sameFsPath,
} from '@dev-commander/ide-workbench/tokens';
import type {
  TerminalErrorFixExplainer,
  TerminalSharedMode,
} from '@dev-commander/shell-console/ai-agent';
import {
  EditorBookmarkMarker,
  EditorBreakpoint,
  EditorCoverageLine,
  EditorInlineDebugValue,
  EditorInlineDiagnostic,
  EditorTestGutterMarker,
  StructureSymbol,
  detectLanguageFromPath,
  detectSystemScreenReaderPreference,
  extractOutlineClient,
  formatImageByteSize,
  imageFormatLabel,
  isRasterImagePath,
} from '@dev-commander/super-editor/core';
import { BreadcrumbSegment, DcIconName, PaletteExtraItem } from '@dev-commander/ui-kit';
import { BottomToolDescriptor, LeftToolDescriptor } from '../workbench.handles';
import { WELCOME_RECENT_COMPACT_LIMIT } from './workbench-recent-projects';
import { WorkbenchHost } from './workbench-host.token';
import { buildProjectBreadcrumbSegments } from './breadcrumb-path.helper';
import {
  BOTTOM_OVERFLOW_TOOLS,
  DEFAULT_SCRIPTS,
  EXPANDABLE_BOTTOM_PANELS,
  EditorFileTab,
  LANGUAGE_DISPLAY_LABELS,
  LEFT_STRIPE_TOOLS,
  toRelativeRepoPath,
} from './workbench-helpers';

@Injectable({ providedIn: 'root' })
export class WorkbenchComputedService {
  private wb!: WorkbenchHost;

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  readonly activeBufferIsImage = computed(() => {
    const buf = this.wb.activeEditorBuffer();
    return Boolean(buf && isRasterImagePath(buf.path ?? buf.title));
  });

  readonly effectiveCompareMode = computed<CompareViewMode>(
    () =>
      this.wb.compareModeOverride() ??
      this.wb.settingsStore.committed().versionControl.defaultDiffMode,
  );

  readonly activeProjectName = computed(
    () =>
      this.wb.activeProject()?.name ??
      (this.wb.backend.isDesktop ? this.wb.i18n.t('toolbar.noProject') : 'dev-commander'),
  );

  readonly activeProjectMonogram = computed(() => this.wb.activeProject()?.monogram ?? 'DC');

  readonly activeProjectRoot = computed(
    () =>
      this.wb.activeProject()?.rootPath ??
      (this.wb.backend.isDesktop ? '' : '/workspace/dev-commander'),
  );

  readonly availableScripts = computed<readonly string[]>(() => {
    const rootPkg = this.wb.packagesService.packages()[0];
    if (rootPkg && rootPkg.scripts.length > 0) {
      return rootPkg.scripts.map((s) => s.name);
    }
    if (this.wb.backend.isDesktop || !this.wb.activeProject()) {
      return [];
    }
    return this.wb.packagesService.report() ? [] : DEFAULT_SCRIPTS;
  });

  readonly activeFile = computed<EditorFileTab | null>(
    () =>
      this.wb.files().find((f) => f.id === this.wb.activeFileId()) ?? this.wb.files()[0] ?? null,
  );

  readonly activeFileDisplayPath = computed(() => {
    const buf = this.wb.activeEditorBuffer();
    if (buf) {
      return buf.path ?? buf.title;
    }
    if (this.openEditorBufferCount() === 0) {
      return '';
    }
    return this.activeFile()?.path ?? '';
  });

  readonly activeFileDisplayName = computed(() => {
    const buf = this.wb.activeEditorBuffer();
    if (buf) {
      return buf.title;
    }
    if (this.openEditorBufferCount() === 0) {
      return '';
    }
    return this.activeFile()?.name ?? '';
  });

  readonly activeFileDisplayLanguage = computed(() => {
    const buf = this.wb.activeEditorBuffer();
    if (buf && isRasterImagePath(buf.path ?? buf.title)) {
      return `${imageFormatLabel(buf.path ?? buf.title, this.wb.activeImageMetrics()?.mime ?? null)} Image`;
    }
    const frameLang = this.wb.activeEditorFrame()?.language;
    if (frameLang) {
      return LANGUAGE_DISPLAY_LABELS[frameLang] ?? frameLang;
    }
    if (this.openEditorBufferCount() === 0) {
      return '';
    }
    return this.activeFile()?.language ?? '';
  });

  readonly statusImageDimensionsLabel = computed(() => {
    const img = this.wb.activeImageMetrics();
    return img?.naturalWidth && img?.naturalHeight
      ? `${img.naturalWidth} x ${img.naturalHeight} px`
      : '';
  });

  readonly statusImageSizeLabel = computed(() => {
    const len = this.wb.activeImageMetrics()?.byteLen ?? null;
    return len !== null && len > 0 ? formatImageByteSize(len) : '';
  });

  readonly statusImageZoomLabel = computed(() => {
    const img = this.wb.activeImageMetrics();
    if (!img) {
      return '';
    }
    return img.fitMode ? `Fit (${img.zoomPct}%)` : `${img.zoomPct}%`;
  });

  readonly statusCaretLabel = computed(() => {
    const frame = this.wb.activeEditorFrame();
    const caret = frame?.caret;
    if (!caret) {
      return this.wb.i18n.t('statusbar.lineCol', { line: 1, col: 1 });
    }
    const lineText = frame?.lines.find((l) => l.lineNumber === caret.line)?.text ?? '';
    if (lineText.includes('\t')) {
      const tabSize = Math.max(1, frame?.tabSize ?? frame?.indentStyle.size ?? 2);
      let visual = 0;
      let idx = 0;
      for (const ch of lineText) {
        if (idx >= caret.column - 1) {
          break;
        }
        visual = ch === '\t' ? visual + (tabSize - (visual % tabSize)) : visual + 1;
        idx += 1;
      }
      return this.wb.i18n.t('statusbar.lineCol', { line: caret.line, col: visual + 1 });
    }
    return this.wb.i18n.t('statusbar.lineCol', { line: caret.line, col: caret.column });
  });

  readonly isScreenReaderModeActive = computed(() => {
    const app = this.wb.settingsStore.committed().appearance;
    return (
      app.supportScreenReaders ||
      app.screenReaderMode === 'on' ||
      (app.screenReaderMode === 'auto' && detectSystemScreenReaderPreference())
    );
  });

  readonly statusVimLabel = computed(() => {
    const st = this.wb.activeVimStatus();
    const mode = st?.mode ?? 'normal';
    const modeLabel =
      mode === 'insert'
        ? 'INSERT'
        : mode === 'visual'
          ? 'VISUAL'
          : mode === 'visualLine'
            ? 'V-LINE'
            : mode === 'visualBlock'
              ? 'V-BLOCK'
              : mode === 'replace'
                ? 'REPLACE'
                : mode === 'commandLine'
                  ? 'COMMAND'
                  : 'NORMAL';
    const parts = [`VIM ${modeLabel}`];
    if (st?.pendingKeys) {
      parts.push(st.pendingKeys);
    }
    if (st?.recordingRegister) {
      parts.push(`@${st.recordingRegister}`);
    }
    return parts.join(' ');
  });

  readonly statusLineEndingLabel = computed(() => {
    const eol = this.wb.activeEditorFrame()?.lineEnding ?? 'lf';
    return eol.toUpperCase();
  });

  readonly statusEncodingLabel = computed(() => {
    const enc = this.wb.activeEditorFrame()?.encoding ?? 'utf8';
    switch (enc) {
      case 'utf8Bom':
        return 'UTF-8 BOM';
      case 'utf16Le':
        return 'UTF-16 LE';
      case 'utf16Be':
        return 'UTF-16 BE';
      case 'windows1252':
        return 'Windows-1252';
      case 'latin1':
        return 'ISO-8859-1';
      default:
        return 'UTF-8';
    }
  });

  readonly statusIndentLabel = computed(() => {
    const frame = this.wb.activeEditorFrame();
    const indent = frame?.indentStyle ?? { useTabs: false, size: 2 };
    const tabSize = frame?.tabSize ?? indent.size;
    return indent.useTabs ? `Tabs: ${tabSize}` : `${tabSize} spaces`;
  });

  readonly breadcrumbSegments = computed<readonly BreadcrumbSegment[]>(() => {
    if (this.showWelcomeScreen()) {
      return [];
    }
    return buildProjectBreadcrumbSegments(
      this.activeFileDisplayPath(),
      this.wb.explorerService.openProjects(),
      this.wb.activeProject(),
      this.activeProjectRoot(),
    );
  });

  readonly paletteExtraItems = computed<readonly PaletteExtraItem[]>(() => {
    const items: PaletteExtraItem[] = [
      {
        id: 'open-folder',
        title: 'Open Project Folder...',
        detail: 'File > Open... (Cmd+O)',
        kind: 'action' as const,
        run: () => void this.wb.project.openProjectFolder(false),
      },
      {
        id: 'attach-folder',
        title: 'Attach Project Folder to Workspace...',
        detail: 'File > Attach Project...',
        kind: 'action' as const,
        run: () => void this.wb.project.openProjectFolder(true),
      },
    ];

    const seenPaths = new Set<string>();
    const normalizeKey = (p: string): string => p.replace(/\\/g, '/');

    for (const entry of this.wb.paletteWorkspaceFiles()) {
      const key = normalizeKey(entry.filePath);
      if (seenPaths.has(key)) {
        continue;
      }
      seenPaths.add(key);
      items.push({
        id: `ws-file:${key}`,
        title: entry.fileName,
        detail: entry.relPath,
        kind: 'file' as const,
        run: () => void this.wb.openFileInEditor(entry.filePath, 1, 1),
      });
    }

    for (const buf of this.wb.editorRef()?.buffers() ?? []) {
      const targetPath = buf.path ?? buf.title;
      const key = normalizeKey(targetPath);
      if (seenPaths.has(key)) {
        continue;
      }
      seenPaths.add(key);
      items.push({
        id: `open-buf:${buf.id}`,
        title: buf.title,
        detail: buf.path ?? 'Open Buffer',
        kind: 'file' as const,
        run: () => {
          void this.wb.editorRef()?.selectBuffer(buf.id);
        },
      });
    }

    if (!this.wb.backend.isDesktop) {
      for (const file of this.wb.files()) {
        const key = normalizeKey(file.path);
        if (seenPaths.has(key)) {
          continue;
        }
        seenPaths.add(key);
        items.push({
          id: file.id,
          title: file.name,
          detail: file.path,
          kind: 'file' as const,
          run: () => this.wb.tabs.selectFile(file.id),
        });
      }
    }

    items.push(
      {
        id: 'appearance',
        title: this.wb.i18n.t('settings.tree.appearance'),
        detail: `${this.wb.i18n.t('settings.title')} > ${this.wb.i18n.t('settings.tree.appearance')}`,
        kind: 'setting' as const,
        searchAliases: [
          this.wb.i18n.tEn('settings.tree.appearance'),
          this.wb.i18n.t('settings.kw.appearance'),
          this.wb.i18n.tEn('settings.kw.appearance'),
          'Appearance & Color Schemes',
        ],
        run: () => this.wb.nav.openSettings('appearance'),
      },
      {
        id: 'settings-sync',
        title: this.wb.i18n.t('settings.tree.settings-sync'),
        detail: `${this.wb.i18n.t('settings.title')} > ${this.wb.i18n.t('settings.tree.settings-sync')}`,
        kind: 'setting' as const,
        searchAliases: [
          this.wb.i18n.tEn('settings.tree.settings-sync'),
          this.wb.i18n.t('settings.kw.settings-sync'),
          this.wb.i18n.tEn('settings.kw.settings-sync'),
        ],
        run: () => this.wb.nav.openSettings('settings-sync'),
      },
    );

    return items;
  });

  readonly aiAgents = computed(() =>
    this.wb.shellProfiles().filter((profile) => profile.kind === 'aiAgent'),
  );

  /**
   * Pinned tools in stripe order, like WebStorm: first the tools that dock at the top of the
   * sidebar, then the ones that dock below. Inside a group the pin order stays.
   */
  readonly pinnedLeftToolItems = computed<readonly LeftToolDescriptor[]>(() => {
    const items = this.wb.layoutService
      .pinnedLeftTools()
      .map((id) => LEFT_STRIPE_TOOLS.find((t) => t.id === id))
      .filter((t): t is LeftToolDescriptor => t !== undefined);
    return [
      ...items.filter((t) => !this.docksBelow(t.id)),
      ...items.filter((t) => this.docksBelow(t.id)),
    ];
  });

  /** First tool of the lower stripe group; `null` when there is nothing to separate. */
  readonly leftStripeSeparatorBefore = computed<string | null>(() => {
    const index = this.pinnedLeftToolItems().findIndex((t) => this.docksBelow(t.id));
    return index > 0 ? this.pinnedLeftToolItems()[index].id : null;
  });

  private docksBelow(toolId: string): boolean {
    return this.wb.layoutService.leftToolPlacement(toolId) === 'bottom';
  }

  readonly overflowLeftToolItems = computed<readonly LeftToolDescriptor[]>(() => {
    const pinnedSet = new Set(this.wb.layoutService.pinnedLeftTools());
    return LEFT_STRIPE_TOOLS.filter((t) => !pinnedSet.has(t.id));
  });

  readonly isOverflowLeftToolActive = computed<boolean>(() => {
    const dock = this.wb.layoutService.leftDock();
    if (!dock.open) {
      return false;
    }
    return this.overflowLeftToolItems().some(
      (t) => t.id === dock.primaryToolId || t.id === dock.secondaryToolId,
    );
  });

  readonly activeOverflowBottomTool = computed<BottomToolDescriptor | null>(() => {
    const activeId = this.wb.layoutService.bottomDock().activeToolId;
    return BOTTOM_OVERFLOW_TOOLS.find((t) => t.id === activeId) ?? null;
  });

  readonly canOpenActiveBottomInEditorTab = computed<boolean>(() =>
    EXPANDABLE_BOTTOM_PANELS.has(this.wb.layoutService.bottomDock().activeToolId),
  );

  readonly activeEditorWorkspacePanelMeta = computed<{
    readonly title: string;
    readonly icon: DcIconName;
  } | null>(() => {
    switch (this.wb.activeEditorWorkspacePanel()) {
      case 'git':
        return { title: 'Git Log & Changes', icon: 'git-branch' };
      case 'compare':
        return { title: 'File Compare & Merge', icon: 'git-diff' };
      case 'web-studio':
        return { title: 'Web Studio', icon: 'globe' };
      case 'profiler':
        return { title: 'Performance Profiler', icon: 'flame' };
      case 'remote':
        return { title: 'Remote & Kubernetes', icon: 'cloud' };
      case 'arch':
        return { title: 'Architecture & Dependency Graph', icon: 'network' };
      case 'agent-sessions':
        return { title: 'Agent Sessions Center', icon: 'layers' };
      default:
        return null;
    }
  });

  readonly isMacPlatform = computed<boolean>(() => {
    const infoOs = this.wb.appInfo()?.os?.toLowerCase() ?? '';
    if (infoOs.includes('mac') || infoOs.includes('darwin')) {
      return true;
    }
    return (
      typeof navigator !== 'undefined' && /mac/i.test(navigator.platform || navigator.userAgent)
    );
  });

  readonly showInAppMenuBar = computed<boolean>(
    () => !this.wb.backend.isDesktop || !this.isMacPlatform(),
  );

  readonly openEditorBufferCount = computed<number>(() => {
    const editor = this.wb.editorRef();
    return editor && typeof editor.buffers === 'function'
      ? editor.buffers().length
      : this.wb.initialEditorBuffers.length;
  });

  readonly openTabPaths = computed<readonly string[]>(() => {
    const editor = this.wb.editorRef();
    if (editor && typeof editor.buffers === 'function') {
      return editor
        .buffers()
        .map((buf) => buf.path ?? buf.title)
        .filter((p): p is string => Boolean(p && p.trim().length > 0));
    }
    return this.wb
      .files()
      .map((f) => f.path)
      .filter((p) => p.trim().length > 0);
  });

  readonly showWelcomeScreen = computed<boolean>(
    () => this.wb.activeEditorWorkspacePanel() === null && this.openEditorBufferCount() === 0,
  );

  readonly totalRecentProjectsCount = computed<number>(
    () => this.wb.explorerService.recentProjects().length,
  );

  readonly recentWelcomeProjects = computed(() => {
    const all = this.wb.explorerService.recentProjects();
    return this.wb.welcomeShowAllRecent() ? all : all.slice(0, WELCOME_RECENT_COMPACT_LIMIT);
  });

  readonly activeOutlineSymbols = computed<readonly StructureSymbol[]>(() => {
    const fromLsp = this.wb.runtime.lspOutlineSymbols();
    if (fromLsp.length > 0) {
      return fromLsp;
    }
    const text = this.wb.activeBufferText();
    const lang = detectLanguageFromPath(this.activeFileDisplayPath());
    return extractOutlineClient(text, lang);
  });

  readonly activeEditorBookmarks = computed<readonly EditorBookmarkMarker[]>(() => {
    const path = this.activeFileDisplayPath();
    if (!path) {
      return [];
    }
    return this.wb.searchService
      .bookmarks()
      .filter((bm) => sameFsPath(bm.filePath, path))
      .map((bm) => ({
        id: bm.id,
        lineNumber: bm.line,
        mnemonic: bm.mnemonic,
        description: bm.description || undefined,
      }));
  });

  readonly activeEditorBreakpoints = computed<readonly EditorBreakpoint[]>(() => {
    const path = this.activeFileDisplayPath();
    return this.wb.debugService.breakpointsForFile(path).map((bp) => ({
      lineNumber: bp.line,
      kind: bp.logMessage ? 'logpoint' : bp.condition ? 'conditional' : 'line',
      condition: bp.condition ?? undefined,
      hitCondition: bp.hitCondition ?? undefined,
      logMessage: bp.logMessage ?? undefined,
      enabled: bp.enabled && !this.wb.debugService.breakpointsMuted(),
    }));
  });

  readonly activeEditorInlineDebugValues = computed<readonly EditorInlineDebugValue[]>(() => {
    const path = this.activeFileDisplayPath();
    return this.wb.debugService.inlineValuesForFile(path).map((item) => ({
      lineNumber: item.line,
      label: `${item.name} = ${item.value}`,
      changed: item.changed,
    }));
  });

  readonly activeEditorDebugLine = computed<number | null>(() => {
    const activeDebugFile = this.wb.debugService.activeFile();
    if (!activeDebugFile) {
      return null;
    }
    const current = this.activeFileDisplayPath();
    if (sameFsPath(activeDebugFile, current)) {
      return this.wb.debugService.activeLine();
    }
    return null;
  });

  readonly activeEditorCoverageLines = computed<readonly EditorCoverageLine[]>(() => {
    const path = this.activeFileDisplayPath();
    return this.wb.testRunnerService.gutterCoverageForFile(path).map((item) => ({
      lineNumber: item.line,
      status: item.status,
      hits: item.hits,
    }));
  });

  readonly activeEditorTestMarkers = computed<readonly EditorTestGutterMarker[]>(() => {
    const path = this.activeFileDisplayPath();
    if (!path) {
      return [];
    }
    const markers: EditorTestGutterMarker[] = [];
    for (const node of this.wb.testRunnerService.testNodesForFile(path)) {
      if (node.line && node.line > 0) {
        markers.push({
          lineNumber: node.line,
          testId: node.id,
          testName: node.label,
          fullName: node.fullName,
          framework: node.framework,
          supportsDebug: this.wb.testRunnerService.runnerSupportsDebug(
            node.framework,
            node.runnerId,
          ),
          status: node.status,
        });
      }
    }
    return markers;
  });

  readonly activeEditorInlineDiagnostics = computed<readonly EditorInlineDiagnostic[]>(() => {
    const current = this.activeFileDisplayPath();
    if (!current) {
      return [];
    }
    return this.wb.lspService
      .diagnostics()
      .filter((diag) => sameFsPath(diag.uri, current))
      .map((diag) => ({
        lineNumber: diag.range.start.line,
        severity: diag.severity === 'information' ? 'info' : diag.severity,
        message: diag.message,
        source: diag.source ?? undefined,
        code: diag.code ?? undefined,
      }));
  });

  readonly followingUserName = computed<string | null>(
    () => this.wb.collabService.followingParticipant()?.name ?? null,
  );

  readonly availableCollabTerminals = computed<readonly CollabAvailableTerminal[]>(() => {
    const tabs = this.wb.shellRef()?.tabs?.() ?? [];
    const out: CollabAvailableTerminal[] = [];
    for (const tab of tabs) {
      if (tab.primary.sessionId) {
        out.push({ id: tab.primary.sessionId, title: tab.title });
      }
      if (tab.secondary?.sessionId) {
        out.push({ id: tab.secondary.sessionId, title: `${tab.title} (split)` });
      }
    }
    return out;
  });

  readonly availableCollabAgentSessions = computed<readonly CollabAvailableAgentSession[]>(() =>
    this.wb.agentSessionsService.sessions().map((s) => ({
      id: s.id,
      title: s.title,
      engine: s.agentLabel || s.agentKind,
      status: s.status,
    })),
  );

  readonly activeTerminalSharedMode = computed<TerminalSharedMode>(() => {
    if (!this.wb.collabService.sessionActive()) {
      return 'none';
    }
    const sharedTerm = this.wb.collabService
      .sharedResources()
      .find((item) => item.kind === 'terminal' && item.shared);
    if (!sharedTerm) {
      return 'none';
    }
    return sharedTerm.access === 'readWrite' ? 'readWrite' : 'readOnly';
  });

  readonly activeBottomToolLabel = computed(() => {
    switch (this.wb.layoutService.bottomDock().activeToolId) {
      case 'git':
        return 'Git Log';
      case 'terminal':
        return 'Terminal';
      case 'find':
        return 'Find';
      case 'compare':
        return 'Compare';
      case 'problems':
        return 'Problems';
      case 'debug':
        return 'Debug';
      case 'services':
        return 'Services';
      case 'web-studio':
        return 'Web Studio';
      case 'profiler':
        return 'Profiler';
      case 'remote':
        return 'Remote / K8s';
      default:
        return 'Panel';
    }
  });

  readonly switcherOpenTabs = computed<readonly SwitcherOpenTabItem[]>(() => {
    const editor = this.wb.editorRef();
    if (!editor) {
      return [];
    }
    const root = this.activeProjectRoot().replace(/\\/g, '/').replace(/\/+$/, '');
    const prefix = root ? `${root}/` : '';
    return editor.buffers().map((buf) => {
      const filePath = buf.path ?? buf.title;
      const norm = filePath.replace(/\\/g, '/');
      const relPath = prefix && norm.startsWith(prefix) ? norm.slice(prefix.length) : norm;
      return {
        id: buf.id,
        title: buf.title,
        filePath,
        relPath,
        dirty: buf.dirty,
      };
    });
  });

  readonly activeSwitcherTabId = computed<string>(
    () => this.wb.activeEditorBuffer()?.id ?? this.wb.editorRef()?.activeBufferId() ?? '',
  );

  readonly pendingUnsavedActionKind = computed<'closeWindow' | 'switchProject'>(
    () => this.wb.runtime.pendingUnsavedAction()?.kind ?? 'closeWindow',
  );

  readonly nextEditActive = computed<boolean>(
    () => this.wb.settingsStore.committed().codeCompletion.nextEditMode !== 'off',
  );

  readonly inlineCompletionStatusBarState = computed<InlineCompletionStatusKind>(() => {
    const cc = this.wb.settingsStore.committed().codeCompletion;
    const lt = this.wb.settingsStore.committed().languagesAndTools;
    if (cc.inlineCompletionMode === 'off' || !lt.aiInlineCompletionEnabled) {
      return 'off';
    }
    const backendStatus = this.wb.aiAssistantService.inlineCompletionStatus();
    if (backendStatus) {
      return backendStatus.state;
    }
    if (cc.inlineCompletionMode === 'cloud') {
      return cc.cloudCompletionConsent && this.wb.aiAssistantService.hasConfiguredProvider()
        ? 'cloud'
        : 'noModel';
    }
    return 'noModel';
  });

  readonly inlineCompletionStatusBarLabel = computed<string>(() => {
    switch (this.inlineCompletionStatusBarState()) {
      case 'local':
        return 'AI: Local';
      case 'cloud':
        return 'AI: Cloud';
      case 'off':
        return 'AI: Off';
      case 'noModel':
      default:
        return 'AI: No Model';
    }
  });

  readonly inlineCompletionStatusBarTooltip = computed<string>(() => {
    const st = this.wb.aiAssistantService.inlineCompletionStatus();
    if (st) {
      const targetMs =
        st.state === 'cloud' ? st.telemetry.targetCloudMs : st.telemetry.targetLocalMs;
      const lat =
        st.telemetry.sampleCount > 0 && st.telemetry.p50LatencyMs != null
          ? ` | p50 ${st.telemetry.p50LatencyMs}ms (target < ${targetMs}ms)`
          : ` | target < ${targetMs}ms`;
      const desc =
        st.state === 'local'
          ? `Local FIM (${st.activeModel ?? 'Ollama'})`
          : st.state === 'cloud'
            ? `Cloud FIM (${st.activeProviderLabel ?? st.cloudProviderLabel ?? 'Cloud'})`
            : st.state === 'off'
              ? 'Inline completion is turned off'
              : st.cloudOptInRecommended
                ? 'No local Ollama model running; Cloud opt-in available'
                : 'No inline completion model available';
      return `${desc}${lat}`;
    }
    return 'Inline completion status. Click to switch Local / Cloud / Off or configure a model.';
  });

  readonly showCloudCompletionOnboarding = computed<boolean>(() => {
    const cc = this.wb.settingsStore.committed().codeCompletion;
    if (cc.cloudOnboardingDismissed || cc.cloudCompletionConsent) {
      return false;
    }
    const st = this.wb.aiAssistantService.inlineCompletionStatus();
    return Boolean(st?.cloudOptInRecommended);
  });

  readonly mcpStatusBarLabel = computed<string>(() => {
    const st = this.wb.aiAssistantService.ideMcpStatus();
    if (!st.running) {
      return 'MCP: Off';
    }
    const clients = st.connectedClients.length;
    const portPart = st.port ? `:${st.port}` : 'On';
    return clients > 0 ? `MCP ${portPart} (${clients})` : `MCP ${portPart}`;
  });

  readonly mcpStatusBarTooltip = computed<string>(() => {
    const st = this.wb.aiAssistantService.ideMcpStatus();
    if (!st.running) {
      return 'IDE MCP Server is stopped. Click to start or inspect.';
    }
    return `IDE MCP Server listening on ${st.url ?? '127.0.0.1'} (${st.exposedToolCount} tools, ${st.connectedClients.length} client(s))`;
  });

  readonly dirtyBuffers = computed(() =>
    (this.wb.editorRef()?.buffers() ?? []).filter((b) => b.dirty),
  );

  readonly hasDirtyBuffers = computed(() => this.dirtyBuffers().length > 0);

  readonly todoPreviewReader = async (filePath: string): Promise<string | null> => {
    if (!this.wb.backend.isDesktop || !filePath.trim()) {
      return null;
    }
    try {
      return await this.wb.backend.readTextFile(filePath);
    } catch {
      return null;
    }
  };

  readonly lspInstallOfferForActiveFile = computed(() => {
    const srv = this.wb.lspService.missingActiveFileInstallableServer();
    if (!srv) {
      return null;
    }
    return this.wb.dismissedLspOfferIds().has(srv.id) ? null : srv;
  });

  readonly terminalErrorFixExplainer: TerminalErrorFixExplainer = async (req) => {
    const res = await this.wb.aiAssistantService.explainAndFixTerminalOutput({
      selectedOutput: req.selectedOutput,
      lastCommand: req.lastCommand ?? null,
      exitCode: req.exitCode ?? null,
      shell: req.shell,
      os: this.isMacPlatform() ? 'macOS' : 'Linux',
      cwd: req.cwd || this.activeProjectRoot() || null,
    });
    return {
      explanation: res.explanation,
      rootCause: res.rootCause,
      suggestedCommand: res.suggestedCommand ?? null,
      risk: res.risk,
      requiresConfirmation: res.requiresConfirmation,
      shell: res.shell || req.shell,
      providerLabel: res.providerLabel,
      model: res.model,
    };
  };

  readonly mergeAiSuggester = async (req: {
    readonly filePath: string;
    readonly baseContent: string;
    readonly leftContent: string;
    readonly rightContent: string;
  }): Promise<{
    readonly resolvedContent: string;
    readonly explanation: string;
    readonly providerLabel: string;
    readonly model: string;
  }> => {
    if (!this.wb.gitBackend.suggestMergeResolutionAi) {
      throw new Error('AI merge conflict resolution backend is unavailable.');
    }
    const res = await this.wb.gitBackend.suggestMergeResolutionAi(
      this.activeProjectRoot() || null,
      req.filePath,
      req.baseContent,
      req.leftContent,
      req.rightContent,
      this.wb.aiAssistantService.resolvedActiveProviderId(),
      this.wb.aiAssistantService.resolvedActiveModel(),
    );
    return {
      resolvedContent: res.resolvedContent,
      explanation: res.explanation,
      providerLabel: res.providerLabel,
      model: res.model,
    };
  };

  readonly submitCreateGist = async (draft: CreateGistDraft): Promise<CreateGistResult> => {
    const res = await this.wb.backend.createGist({
      provider: draft.provider === 'github' ? 'gitHubGist' : 'gitLabSnippet',
      fileName: draft.fileName,
      content: draft.content,
      description: draft.description,
      visibility: draft.visibility,
      openInBrowser: draft.openInBrowser,
      copyUrl: draft.copyUrlToClipboard,
    });
    if (draft.openInBrowser && res.url) {
      this.wb.openExternalUrl(res.url);
    }
    return {
      id: res.id,
      provider: res.provider === 'gitHubGist' ? 'github' : 'gitlab',
      visibility: res.visibility,
      fileName: res.fileName,
      description: draft.description,
      url: res.url,
      createdAtIso: new Date().toISOString(),
      openInBrowser: draft.openInBrowser,
      copiedUrl: draft.copyUrlToClipboard,
    };
  };

  readonly defaultGeneratorTargetDir = computed<string>(() => {
    const activeRel = toRelativeRepoPath(this.activeFileDisplayPath(), this.activeProjectRoot());
    if (activeRel && activeRel.includes('/')) {
      return activeRel.slice(0, activeRel.lastIndexOf('/'));
    }
    const pkg = this.wb.packagesService.packages()[0];
    if (pkg?.relDir && pkg.relDir !== '.') {
      return `${pkg.relDir.replace(/\\/g, '/').replace(/\/+$/, '')}/src`;
    }
    return 'src/app';
  });

  readonly activeEditorSelectionOrLine = computed<string>(() => {
    const frame = this.wb.activeEditorFrame();
    if (!frame) {
      return '';
    }
    const fullText = this.wb.activeBufferText();
    if (fullText) {
      const lines = fullText.split('\n');
      const caretLine = lines[Math.max(0, frame.caret.line - 1)] ?? '';
      return caretLine;
    }
    const primary = frame.carets[0];
    if (
      primary &&
      (primary.anchor.line !== primary.head.line || primary.anchor.column !== primary.head.column)
    ) {
      const forward =
        primary.anchor.line < primary.head.line ||
        (primary.anchor.line === primary.head.line && primary.anchor.column <= primary.head.column);
      const start = forward ? primary.anchor : primary.head;
      const end = forward ? primary.head : primary.anchor;
      const selected: string[] = [];
      for (const fl of frame.lines) {
        if (fl.lineNumber < start.line || fl.lineNumber > end.line) continue;
        const sCol =
          fl.lineNumber === start.line ? Math.max(0, start.column - 1 - frame.firstCol) : 0;
        const eCol =
          fl.lineNumber === end.line
            ? Math.max(sCol, end.column - 1 - frame.firstCol)
            : fl.text.length;
        selected.push(fl.text.slice(sCol, eCol));
      }
      if (selected.length > 0) {
        return selected.join('\n');
      }
    }
    return frame.lines.find((l) => l.lineNumber === frame.caret.line)?.text ?? '';
  });

  readonly activeEditorFirstDiagnosticText = computed<string | null>(() => {
    const diags = this.activeEditorInlineDiagnostics();
    const first = diags[0];
    if (!first) {
      return null;
    }
    return `Line ${first.lineNumber} [${first.severity}]: ${first.message}`;
  });

  exportFileSaver: (filename: string, content: string, mimeType: string) => Promise<string | null> =
    async (filename, content, mimeType) => {
      const cleanName = filename.replace(/[^a-zA-Z0-9._-]/g, '_');
      if (this.wb.backend.isDesktop) {
        const root = this.activeProjectRoot().replace(/[\\/]+$/, '');
        if (root) {
          const targetPath = `${root}/.dev-commander/${cleanName}`;
          await this.wb.backend.writeTextFile(targetPath, content);
          return targetPath;
        }
      }
      if (typeof document !== 'undefined' && typeof URL !== 'undefined' && URL.createObjectURL) {
        const blob = new Blob([content], { type: mimeType });
        const objectUrl = URL.createObjectURL(blob);
        const anchor = document.createElement('a');
        anchor.href = objectUrl;
        anchor.download = cleanName;
        anchor.style.display = 'none';
        document.body.appendChild(anchor);
        anchor.click();
        anchor.remove();
        setTimeout(() => URL.revokeObjectURL(objectUrl), 1000);
        return cleanName;
      }
      return cleanName;
    };
}
