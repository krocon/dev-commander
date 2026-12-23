import { TerminalExplainErrorEvent, redactTerminalSecrets } from './shell-ai-agent';
import {
  CustomProfileSpec,
  ShellBackendApi,
  ShellKind,
  ShellOutputChunk,
  ShellProfile,
  ShellSessionInfo,
  SpawnShellRequest,
} from './shell-backend.api';
import { ShellTabHeaderItem } from './shell-tab-bar.component';
import {
  TerminalPaneViewportComponent,
  classifyTerminalShortcut,
} from './terminal-pane-viewport.component';

const MAX_RECENT_CONTEXT_LINES = 200;
const ANSI_STRIP_REGEX =
  // eslint-disable-next-line no-control-regex
  /\x1b(?:\][^\x07\x1b]*(?:\x07|\x1b\\)|\[[0-?]*[ -/]*[@-~]|[@-Z\\-_])/g;

export type TerminalSplitMode = 'none' | 'right' | 'down';

export interface TerminalStartError {
  /** `restricted`: Workspace Trust refused the spawn. `failed`: any other start error. */
  readonly kind: 'restricted' | 'failed';
  readonly message: string;
  readonly cwd: string;
}

export interface TerminalPaneState {
  readonly sessionId: string;
  readonly profileId: string;
  readonly cwd: string;
  readonly recentPlainLines: readonly string[];
  readonly initialReplay: readonly string[];
  readonly inputDraft: string;
  readonly lastCommand?: string;
  readonly lastExitCode?: number;
  readonly exited: boolean;
  readonly exitCode?: number;
  readonly cols: number;
  readonly rows: number;
}

export interface TerminalTabState {
  readonly id: string;
  readonly title: string;
  readonly customTitle: boolean;
  readonly kind: ShellKind;
  readonly primary: TerminalPaneState;
  readonly splitMode: TerminalSplitMode;
  readonly secondary?: TerminalPaneState;
  readonly focusedPane: 'primary' | 'secondary';
}

export type ShellHostKeyAction = 'toggleAi' | 'openSearch' | 'escape' | 'none';

/**
 * Maps a rejected `spawnSession` (structured `DcError` from Tauri, `Error`, or string)
 * to what the terminal panel shows.
 */
export function describeTerminalStartError(error: unknown, cwd: string): TerminalStartError {
  let code = '';
  let message = '';
  let path = '';
  if (typeof error === 'string') {
    message = error;
  } else if (error && typeof error === 'object') {
    const rec = error as { code?: unknown; message?: unknown; path?: unknown };
    code = typeof rec.code === 'string' ? rec.code : '';
    message = typeof rec.message === 'string' ? rec.message : '';
    path = typeof rec.path === 'string' ? rec.path : '';
  }
  message = message.trim() || 'Unknown error while starting the shell.';
  const restricted = code === 'permissionDenied' && /restricted mode/i.test(message);
  return {
    kind: restricted ? 'restricted' : 'failed',
    message,
    cwd: path.trim() || cwd,
  };
}

export function formatStartErrorTitle(err: TerminalStartError): string {
  return err.kind === 'restricted'
    ? 'Terminal is blocked: this folder is in Restricted Mode.'
    : 'The terminal could not be started.';
}

export function formatStartErrorAnnouncement(err: TerminalStartError): string {
  return `${formatStartErrorTitle(err)} ${err.kind === 'failed' ? err.message : ''}`.trim();
}

export function buildShellTabHeaderItem(tab: TerminalTabState): ShellTabHeaderItem {
  return {
    id: tab.id,
    title: tab.title,
    kind: tab.kind,
    cwd: tab.primary.cwd,
    splitMode: tab.splitMode,
  };
}

export function getActivePaneOfTab(tab: TerminalTabState): TerminalPaneState {
  return tab.focusedPane === 'secondary' && tab.secondary ? tab.secondary : tab.primary;
}

export function buildFocusedPaneError(
  pane: TerminalPaneState | null,
  dismissed: boolean,
): TerminalExplainErrorEvent | null {
  if (dismissed || !pane) {
    return null;
  }
  const code = pane.lastExitCode ?? pane.exitCode;
  if (code === undefined || code === 0) {
    return null;
  }
  const recent = pane.recentPlainLines.slice(-20);
  return {
    sessionId: pane.sessionId,
    cwd: pane.cwd,
    exitCode: code,
    command: pane.lastCommand ?? '',
    recentOutput: redactTerminalSecrets(recent),
  };
}

export function buildFallbackExplainErrorEvent(
  pane: TerminalPaneState,
  selectedText: string,
  recentLines: readonly string[],
): TerminalExplainErrorEvent {
  return {
    sessionId: pane.sessionId,
    cwd: pane.cwd,
    exitCode: pane.lastExitCode ?? 1,
    command: pane.lastCommand ?? '',
    recentOutput: selectedText ? [selectedText] : recentLines,
  };
}

export function resolvePreferredShellProfile(
  allProfiles: readonly ShellProfile[],
  shells: readonly ShellProfile[],
  defaultProfileId: string,
): ShellProfile | undefined {
  const preferredId = defaultProfileId.trim().toLowerCase();
  if (preferredId) {
    const matched = allProfiles.find((p) => {
      if (!p.available) return false;
      const idLower = p.id.toLowerCase();
      const labelLower = p.label.toLowerCase();
      const cmdBase = (p.command.split(/[\\/]/).pop() ?? p.command)
        .toLowerCase()
        .replace(/\.exe$/, '');
      return (
        idLower === preferredId ||
        cmdBase === preferredId ||
        labelLower === preferredId ||
        labelLower.startsWith(`${preferredId} `)
      );
    });
    if (matched) {
      return matched;
    }
  }
  return shells.find((p) => p.available) ?? shells[0];
}

export function resolveProfileById(
  allProfiles: readonly ShellProfile[],
  shells: readonly ShellProfile[],
  profileId: string,
): ShellProfile | undefined {
  return (
    allProfiles.find((p) => p.id === profileId) ??
    allProfiles.find((p) => p.command === profileId) ??
    shells[0]
  );
}

export function buildAdHocCommandProfile(
  label: string,
  command: string,
  args: readonly string[],
): ShellProfile {
  return {
    id: `cmd-${Date.now()}`,
    label,
    kind: 'shell',
    command,
    args: [...args],
    available: true,
    custom: true,
  };
}

export function buildCustomProfileSpec(
  kind: ShellKind,
  labelRaw: string,
  commandRaw: string,
  argsRaw: string,
): CustomProfileSpec | null {
  const label = labelRaw.trim();
  const command = commandRaw.trim();
  if (!command) {
    return null;
  }
  const id = `custom-${(label || command).toLowerCase().replace(/[^a-z0-9]+/g, '-')}`;
  const args = argsRaw
    .trim()
    .split(/\s+/)
    .filter((a) => a.length > 0);
  return { id, label: label || command, command, args, kind };
}

export function buildSpawnShellRequest(
  profile: ShellProfile | undefined,
  cwd: string,
  cols: number,
  rows: number,
): SpawnShellRequest {
  return {
    profileId: profile?.id,
    command: profile?.command,
    args: profile?.args,
    cwd,
    cols,
    rows,
    env: profile?.env,
  };
}

export function computeNewTabTitle(
  profile: ShellProfile | undefined,
  existingTabs: readonly TerminalTabState[],
): { readonly title: string; readonly customTitle: boolean } {
  const explicitLabel = profile?.label?.trim() ?? '';
  if (profile?.kind === 'aiAgent' && explicitLabel) {
    return { title: explicitLabel, customTitle: false };
  }
  if (profile?.custom && explicitLabel) {
    return { title: explicitLabel, customTitle: true };
  }
  if (explicitLabel) {
    const sameLabelCount = existingTabs.filter(
      (t) => t.title === explicitLabel || t.title.startsWith(`${explicitLabel} (`),
    ).length;
    return {
      title: sameLabelCount === 0 ? explicitLabel : `${explicitLabel} (${sameLabelCount + 1})`,
      customTitle: false,
    };
  }
  const existingLocalCount = existingTabs.filter((t) => t.kind === 'shell').length;
  return {
    title: existingLocalCount === 0 ? 'Local' : `Local (${existingLocalCount + 1})`,
    customTitle: false,
  };
}

export function createPaneStateFromSession(
  info: ShellSessionInfo,
  bufferedChunks: readonly ShellOutputChunk[],
): TerminalPaneState {
  let pane: TerminalPaneState = {
    sessionId: info.sessionId,
    profileId: info.profileId,
    cwd: info.cwd,
    recentPlainLines: [],
    initialReplay: [],
    inputDraft: '',
    exited: false,
    cols: info.cols,
    rows: info.rows,
  };
  const replayChunks: string[] = [];
  for (const chunk of bufferedChunks) {
    pane = applyChunkMetadataToPane(pane, chunk);
    if (chunk.raw.length > 0) {
      replayChunks.push(chunk.raw);
    }
  }
  return { ...pane, initialReplay: replayChunks };
}

export function applyChunkMetadataToPane(
  pane: TerminalPaneState,
  chunk: ShellOutputChunk,
): TerminalPaneState {
  const clearRequested = chunk.raw.includes('\x1b[2J');
  let nextPlain = clearRequested ? [] : [...pane.recentPlainLines];

  const plainSource =
    chunk.spans.length > 0
      ? chunk.spans.map((s) => s.text).join('')
      : chunk.raw.replace(ANSI_STRIP_REGEX, '');

  if (plainSource.length > 0) {
    const parts = plainSource
      .replace(/\r\n/g, '\n')
      .replace(/\r/g, '\n')
      .split('\n')
      .map((line) => line.trimEnd())
      .filter((line) => line.length > 0);
    if (parts.length > 0) {
      nextPlain = [...nextPlain, ...parts];
      if (nextPlain.length > MAX_RECENT_CONTEXT_LINES) {
        nextPlain = nextPlain.slice(nextPlain.length - MAX_RECENT_CONTEXT_LINES);
      }
    }
  }

  return {
    ...pane,
    cwd: chunk.detectedCwd ?? pane.cwd,
    recentPlainLines: nextPlain,
    exited: pane.exited || chunk.exited,
    exitCode: chunk.exitCode ?? pane.exitCode,
    lastExitCode: chunk.exitCode !== undefined ? chunk.exitCode : pane.lastExitCode,
  };
}

export function applyChunkToTabs(
  tabs: readonly TerminalTabState[],
  chunk: ShellOutputChunk,
): readonly TerminalTabState[] {
  return tabs.map((tab) => {
    if (tab.primary.sessionId === chunk.sessionId) {
      const updatedPrimary = applyChunkMetadataToPane(tab.primary, chunk);
      const nextTitle =
        !tab.customTitle && chunk.detectedTitle && tab.kind === 'aiAgent'
          ? chunk.detectedTitle
          : tab.title;
      return { ...tab, title: nextTitle, primary: updatedPrimary };
    }
    if (tab.secondary?.sessionId === chunk.sessionId) {
      return { ...tab, secondary: applyChunkMetadataToPane(tab.secondary, chunk) };
    }
    return tab;
  });
}

export function updateTabById(
  tabs: readonly TerminalTabState[],
  tabId: string,
  updater: (tab: TerminalTabState) => TerminalTabState,
): readonly TerminalTabState[] {
  return tabs.map((tab) => (tab.id === tabId ? updater(tab) : tab));
}

export function updatePaneInTabs(
  tabs: readonly TerminalTabState[],
  tabId: string,
  which: 'primary' | 'secondary',
  updater: (pane: TerminalPaneState) => TerminalPaneState,
): readonly TerminalTabState[] {
  return updateTabById(tabs, tabId, (tab) => {
    if (which === 'secondary' && tab.secondary) {
      return { ...tab, secondary: updater(tab.secondary) };
    }
    return { ...tab, primary: updater(tab.primary) };
  });
}

/**
 * Lightweight tracker for `lastCommand` context on Enter (never echoes or stores secrets in DOM).
 * Returns the trimmed command line when Enter is pressed and non-empty, otherwise `null`.
 */
export function trackPaneLineInput(
  trackers: Map<string, string>,
  sessionId: string,
  data: string,
): string | null {
  if (data.includes('\r') || data.includes('\n')) {
    const tracked = (trackers.get(sessionId) ?? '').trim();
    trackers.set(sessionId, '');
    return tracked.length > 0 ? tracked : null;
  }
  if (data === '\x7f' || data === '\x08') {
    const prev = trackers.get(sessionId) ?? '';
    trackers.set(sessionId, prev.slice(0, -1));
  } else if (data === '\x03') {
    trackers.set(sessionId, '');
  } else if (data.length > 0 && !data.startsWith('\x1b')) {
    const prev = trackers.get(sessionId) ?? '';
    trackers.set(sessionId, (prev + data).slice(-512));
  }
  return null;
}

export function flushPendingRawChunks(
  pendingRawBySession: Map<string, string[]>,
  viewports: readonly TerminalPaneViewportComponent[],
): void {
  for (const viewport of viewports) {
    const sid = viewport.sessionId();
    const pending = pendingRawBySession.get(sid);
    if (pending && pending.length > 0) {
      pendingRawBySession.delete(sid);
      for (const raw of pending) {
        viewport.writeRaw(raw);
      }
    }
  }
}

export function deliverRawChunkToViewport(
  pendingRawBySession: Map<string, string[]>,
  sessionId: string,
  raw: string,
  viewport: TerminalPaneViewportComponent | undefined,
): void {
  if (raw.length === 0) {
    return;
  }
  if (viewport) {
    viewport.writeRaw(raw);
  } else {
    const queued = pendingRawBySession.get(sessionId) ?? [];
    queued.push(raw);
    pendingRawBySession.set(sessionId, queued);
  }
}

export function clearTabSessionBuffers(
  pendingRawBySession: Map<string, string[]>,
  lineInputTrackers: Map<string, string>,
  tab: TerminalTabState,
): void {
  pendingRawBySession.delete(tab.primary.sessionId);
  lineInputTrackers.delete(tab.primary.sessionId);
  if (tab.secondary) {
    pendingRawBySession.delete(tab.secondary.sessionId);
    lineInputTrackers.delete(tab.secondary.sessionId);
  }
}

export async function closeTabBackendSessions(
  backend: ShellBackendApi,
  tab: TerminalTabState,
): Promise<void> {
  await backend.closeSession(tab.primary.sessionId);
  if (tab.secondary) {
    await backend.closeSession(tab.secondary.sessionId);
  }
}

export function closeAllBackendSessions(
  backend: ShellBackendApi,
  tabs: readonly TerminalTabState[],
): void {
  for (const tab of tabs) {
    void backend.closeSession(tab.primary.sessionId);
    if (tab.secondary) {
      void backend.closeSession(tab.secondary.sessionId);
    }
  }
}

export function refitTabViewports(
  tab: TerminalTabState | null,
  viewports: readonly TerminalPaneViewportComponent[],
): void {
  if (!tab) {
    return;
  }
  viewports.find((vp) => vp.sessionId() === tab.primary.sessionId)?.fitAndSyncSize();
  if (tab.secondary) {
    viewports.find((vp) => vp.sessionId() === tab.secondary!.sessionId)?.fitAndSyncSize();
  }
}

export function performViewportSearch(
  pane: TerminalPaneState | null,
  viewport: TerminalPaneViewportComponent | undefined,
  query: string,
  direction: 'next' | 'prev',
  currentIndex: number,
): { readonly count: number; readonly index: number } | null {
  if (!pane) {
    return null;
  }
  const trimmed = query.trim();
  if (!trimmed) {
    viewport?.clearSearch();
    return { count: 0, index: 0 };
  }
  if (!viewport) {
    return null;
  }
  if (direction === 'next') {
    viewport.findNext(trimmed);
  } else {
    viewport.findPrevious(trimmed);
  }
  if (!viewport.fallbackMode()) {
    return null;
  }
  const lower = trimmed.toLowerCase();
  const count = pane.recentPlainLines.filter((line) => line.toLowerCase().includes(lower)).length;
  if (count === 0) {
    return { count: 0, index: 0 };
  }
  const delta = direction === 'next' ? 1 : -1;
  return { count, index: (currentIndex + delta + count) % count };
}

export function classifyHostKeyAction(
  event: KeyboardEvent,
  viewport: TerminalPaneViewportComponent | undefined,
): ShellHostKeyAction {
  const key = event.key.toLowerCase();
  if (
    (event.metaKey && !event.ctrlKey && !event.altKey && key === 'i') ||
    (event.ctrlKey && event.shiftKey && !event.altKey && key === 'i')
  ) {
    return 'toggleAi';
  }
  if ((event.metaKey || event.ctrlKey) && !event.altKey && key === 'f') {
    const decision = classifyTerminalShortcut(event, {
      isMac: isMacPlatformEnv(),
      hasSelection: Boolean(viewport?.getSelectionText()),
      isAlternateBuffer: viewport?.isAlternateBuffer() ?? false,
    });
    // Inside alternate-screen TUIs (vim, less, tmux) Ctrl+F belongs to the PTY.
    return decision === 'host' ? 'openSearch' : 'none';
  }
  if (event.key === 'Escape') {
    return 'escape';
  }
  return 'none';
}

export function normalizePathForCompare(path: string): string {
  return path.trim().replace(/[\\/]+$/, '');
}

export function isMacPlatformEnv(): boolean {
  if (typeof navigator === 'undefined') {
    return false;
  }
  return /mac|iphone|ipad|ipod/i.test(navigator.platform || navigator.userAgent);
}
