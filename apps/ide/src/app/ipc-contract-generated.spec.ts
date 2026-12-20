import { DEFAULT_DIFF_OPTIONS } from '@dev-commander/file-compare/backend';
import { TauriDiffBackend } from '@dev-commander/tauri-adapters/diff';
import { TauriClipboardBackend } from '@dev-commander/tauri-adapters/clipboard';
import { TauriEditorBackend } from '@dev-commander/tauri-adapters/editor';
import { TauriGitBackend } from '@dev-commander/tauri-adapters/git';
import { RUST_IPC_CONTRACT_FIXTURES } from '@dev-commander/tauri-adapters/ipc-fixtures';
import {
  IDE_IPC_COMMANDS,
  type AcpAgentDescriptor,
  type AcpEvent,
  type AcpPromptTurnResult,
  type AcpRegistrySettings,
  type AcpSessionInfo,
  type AcpStartSessionRequest,
  type ActiveSshTunnelInfo,
  type AgentBudgetStatus,
  type AgentRollbackResult,
  type AgentSessionGlobalSettings,
  type AgentSessionHubEvent,
  type AgentSessionSummary,
  type CreateAgentSessionRequest,
  type ManagedSessionSummary,
  type SessionIntegrationResult,
  type SessionReviewDiff,
  type WorktreeDeletionReport,
  type AiCodeReviewFinding,
  type ApiExplorerTree,
  type AppInfo,
  type ArchGraphReport,
  type BackupGenerationEntry,
  type BreakpointSpec,
  type ClipboardText,
  type CompareApplyResult,
  type CompareSource,
  type BufferSummaryDto,
  type CdpStreamMessage,
  type CodeCloneGroup,
  type CollabChatMessage,
  type CollabLiveEvent,
  type CollabParticipant,
  type CollabSessionSnapshot,
  type ConnectionTestResult,
  type ContainerInfo,
  type ContainerRunRequest,
  type CreateGistRequest,
  type CreateGistResult,
  type CustomLspServersSnapshot,
  type DaemonStatus,
  type DeadCodeIssue,
  type DebugAdapterRegistryStatus,
  type DebugSessionSnapshot,
  type DependencyAuditReport,
  type DetectedDebugAdapter,
  type DevContainerConfig,
  type DevToolsSnapshot,
  type DiscoveredBuildTarget,
  type DiscoveredModelsResult,
  type DomNodeSnapshot,
  type EditorDerivedEvent,
  type EnclosingBlockRange,
  type EnvProfile,
  type FileMetricsSummary,
  type FullDiffResult,
  type GitBranchReviewResult,
  type GitCommitMessageResult,
  type GitExplainChangesResult,
  type GitMergeSuggestionResult,
  type GitPrDescriptionResult,
  type GitStatusSummary,
  type HeapSnapshotDeltaRow,
  type HelmReleaseInfo,
  type HttpDocument,
  type IdeIpcCommandName,
  type IdeMcpCallLogEntry,
  type IdeMcpClientConfigSnippet,
  type IdeMcpServerStatus,
  type IndexProgressEvent,
  type InlineCompletionStatusDto,
  type InlineEditStreamEvent,
  type InstalledExtension,
  type InstalledPackageLock,
  type InstalledVsixResult,
  type K8sPodInfo,
  type K8sSecretEntry,
  type K8sServiceInfo,
  type K8sWorkloadInfo,
  type KeymapConfig,
  type KubeConfigSummary,
  type LanguagePackStatus,
  type LanguagePackSuggestion,
  type LaunchConfiguration,
  type ListeningPortInfo,
  type LogEntry,
  type LspDiagnostic,
  type LspRegistryServerStatus,
  type LspServerStatus,
  type MarketplaceListing,
  type MarketplaceSearchResult,
  type McpElicitationRequest,
  type McpPromptInfo,
  type MergeResult,
  type NextEditRequest,
  type NextEditResponse,
  type OsProcessInfo,
  type PersistedAgentSession,
  type ProcessResourceSnapshot,
  type ProfileStoreState,
  type ProjectMcpServerEntry,
  type ProviderCredentialStatus,
  type QueryResult,
  type RecentEditEntry,
  type RecoveryBufferEntry,
  type RemotePresence,
  type RemoteRepositoryPage,
  type SafeDeleteReport,
  type SafeMovePreview,
  type SandboxHostState,
  type SandboxStatus,
  type ScratchFileEntry,
  type SecretFinding,
  type SftpEntry,
  type ShellProfile,
  type ShellSessionInfo,
  type SpawnShellRequest,
  type SshHostConfig,
  type SpellIssue,
  type StickyLine,
  type TagLineDepths,
  type TerminalErrorFixResult,
  type TextContextLimits,
  type TextContextSlice,
  type VcsAccount,
  type ViewportFrame,
  type VimKeyResponse,
  type TestDiscoveryResult,
  type TestRunRequest,
  type ThemeDescriptor,
  type ThinkingConfig,
  type TodoEntry,
  type WasmSecurityProbeResult,
  type WorkspaceLayout,
  type WorkspacePackagesReport,
  type WorkspaceSearchHit,
  type WorkspaceSearchOptions,
  type WorkspaceSsrMatch,
  type WorkspaceState,
  type WorkspaceTask,
  type ContextItem,
  type HybridSearchResult,
  type MentionCandidate,
  type PersistedChatSessionSummary,
  type ProjectMemoryNote,
  type ResolveMentionRequest,
  type ResolvedRulesReport,
  type SemanticIndexStatus,
  type WorkspaceTrustState,
} from '@dev-commander/tauri-adapters/ipc-types';
import { TauriShellBackend } from '@dev-commander/tauri-adapters/shell';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { TauriExtensionHostBackend } from './core/backend/domains/extension-host-backend';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import {
  TauriAgentSessionsBackend,
  TauriAiAgentBackend,
  TauriAiBackend,
  TauriArchitectureBackend,
  TauriCodeAnalysisBackend,
  TauriCollabBackend,
  TauriDatabaseBackend,
  TauriDebugBackend,
  TauriDockerBackend,
  TauriExtensionsBackend,
  TauriHttpClientBackend,
  TauriLspBackend,
  TauriMarketplaceBackend,
  TauriProductivityBackend,
  TauriProfilerBackend,
  TauriReleaseTrustBackend,
  TauriRemoteK8sBackend,
  TauriSecurityCenterBackend,
  TauriTestBackend,
  TauriWebStudioBackend,
  TauriWorkbenchServicesBackend,
  TauriWorkspaceBackend,
  TauriWorkspacePackagesBackend,
  TauriWorkspaceSearchBackend,
} from './core/backend/tauri-domain-backends';
import {
  TauriSyncOnboardingBackend,
  createI18nBackendBridge,
} from './core/backend/domains/sync-onboarding-backend';

interface TauriInternalsMock {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void) => number;
  unregisterCallback: (id: number) => void;
  metadata?: {
    currentWindow: { label: string };
    currentWebview: { label: string; windowLabel: string };
  };
}

const VALID_COMMANDS = new Set<string>(IDE_IPC_COMMANDS);

function assertKnownRustCommand(cmd: string): asserts cmd is IdeIpcCommandName {
  expect(
    VALID_COMMANDS.has(cmd),
    `Command "${cmd}" is missing from generated IDE_IPC_COMMANDS`,
  ).toBe(true);
}

describe('Prompt 010: Generated Rust->TS IPC Contract Suite (all 27 domain backends)', () => {
  const originalInternals = (globalThis as { __TAURI_INTERNALS__?: TauriInternalsMock })
    .__TAURI_INTERNALS__;
  const originalIsTauri = (globalThis as { isTauri?: unknown }).isTauri;

  afterEach(() => {
    const g = globalThis as { __TAURI_INTERNALS__?: TauriInternalsMock; isTauri?: unknown };
    if (originalInternals === undefined) {
      delete g.__TAURI_INTERNALS__;
    } else {
      g.__TAURI_INTERNALS__ = originalInternals;
    }
    if (originalIsTauri === undefined) {
      delete g.isTauri;
    } else {
      g.isTauri = originalIsTauri;
    }
  });

  function mockTauri(
    handler: (
      cmd: IdeIpcCommandName,
      args: Record<string, unknown> | undefined,
      emitChannel: (id: number, payload: unknown) => void,
    ) => unknown,
  ): ReturnType<typeof vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>> {
    let nextCbId = 1;
    const callbacks = new Map<number, (payload: unknown) => void>();
    const emitChannel = (id: number, payload: unknown) => {
      callbacks.get(id)?.({ message: payload, index: 0 });
    };

    const invokeSpy = vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(
      async (cmd, args) => {
        assertKnownRustCommand(cmd);
        return handler(cmd, args, emitChannel);
      },
    );

    const g = globalThis as { __TAURI_INTERNALS__?: TauriInternalsMock; isTauri?: boolean };
    g.isTauri = true;
    g.__TAURI_INTERNALS__ = {
      invoke: invokeSpy,
      transformCallback: (cb) => {
        const id = nextCbId++;
        callbacks.set(id, cb);
        return id;
      },
      unregisterCallback: (id) => {
        callbacks.delete(id);
      },
      metadata: {
        currentWindow: { label: 'main' },
        currentWebview: { label: 'main', windowLabel: 'main' },
      },
    };
    return invokeSpy;
  }

  it('1. IdeBackendApi deserializes real Rust AppInfo, ThemeDescriptor, WorkspaceLayout, KeymapConfig, SafeDeleteReport, and serializes CreateGistRequest', async () => {
    const appInfo = RUST_IPC_CONTRACT_FIXTURES.ideBackend.appInfo satisfies AppInfo;
    const theme = RUST_IPC_CONTRACT_FIXTURES.ideBackend.theme satisfies ThemeDescriptor;
    const layout = RUST_IPC_CONTRACT_FIXTURES.ideBackend.layout satisfies WorkspaceLayout;
    const keymap = RUST_IPC_CONTRACT_FIXTURES.ideBackend.keymap satisfies KeymapConfig;
    const safeDelete = RUST_IPC_CONTRACT_FIXTURES.ideBackend
      .safeDeleteReport satisfies SafeDeleteReport;
    const gistResult = RUST_IPC_CONTRACT_FIXTURES.ideBackend
      .createGistResult satisfies CreateGistResult;
    const gistReqFixture = RUST_IPC_CONTRACT_FIXTURES.requests
      .createGist satisfies CreateGistRequest;

    let capturedGistRequest: CreateGistRequest | undefined;
    mockTauri((cmd, args) => {
      if (cmd === 'get_app_info') return appInfo;
      if (cmd === 'list_themes') return [theme];
      if (cmd === 'load_workspace_layout') return layout;
      if (cmd === 'load_keymap_config') return keymap;
      if (cmd === 'core_check_safe_delete') return safeDelete;
      if (cmd === 'git_create_gist') {
        capturedGistRequest = args?.['request'] as CreateGistRequest;
        return gistResult;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const api = new IdeBackendApi();
    expect((await api.getAppInfo()).tauriVersion).toBe('2.13.0');
    expect((await api.listThemes())[0]?.id).toBe(theme.id);
    expect((await api.loadWorkspaceLayout()).leftDock.primaryToolId).toBe(
      layout.leftDock.primaryToolId,
    );
    expect((await api.loadKeymapConfig())?.activeProfile).toBe(keymap.activeProfile);
    const deleteReport = await api.checkSafeDelete('/workspace', '/workspace/src/legacy.ts');
    expect(deleteReport?.canSafelyDelete).toBe(false);
    expect(deleteReport?.usages[0]?.relPath).toBe('src/app.ts');
    expect(deleteReport?.usages[0]?.line).toBe(2);
    expect(deleteReport?.usages[0]?.referenceKind).toBe('import');
    const gist = await api.createGist(gistReqFixture);
    expect(gist.id).toBe('gist-1');
    expect(capturedGistRequest).toEqual(gistReqFixture);
  });

  it('2. TauriEditorBackend deserializes real Rust BufferSummaryDto, ViewportFrame, EditorDerivedEvent, TextContextSlice, StickyLine, TagLineDepths, VimKeyResponse, and SpellIssue', async () => {
    const summary = RUST_IPC_CONTRACT_FIXTURES.editor.bufferSummary satisfies BufferSummaryDto;
    const frameFixture = RUST_IPC_CONTRACT_FIXTURES.editor.viewportFrame satisfies ViewportFrame;
    const derivedFixture = RUST_IPC_CONTRACT_FIXTURES.editor
      .derivedEvent satisfies EditorDerivedEvent;
    const vimResponseFixture = RUST_IPC_CONTRACT_FIXTURES.editor
      .vimKeyResponse satisfies VimKeyResponse;
    const spellIssueFixture = RUST_IPC_CONTRACT_FIXTURES.editor.spellIssue satisfies SpellIssue;
    const textContextLimits = RUST_IPC_CONTRACT_FIXTURES.editor
      .textContextLimits satisfies TextContextLimits;
    const textContextFixture = RUST_IPC_CONTRACT_FIXTURES.editor
      .textContext satisfies TextContextSlice;

    let unsubPayload: Record<string, unknown> | undefined;
    const stickyFixture = RUST_IPC_CONTRACT_FIXTURES.editor.stickyLines satisfies StickyLine[];
    const tagDepthFixture = RUST_IPC_CONTRACT_FIXTURES.editor.tagDepths satisfies TagLineDepths;
    let textContextPayload: Record<string, unknown> | undefined;
    const structurePayloads: Record<string, Record<string, unknown> | undefined> = {};
    mockTauri((cmd, args, emitChannel) => {
      if (cmd === 'editor_list_buffers') return [summary];
      if (cmd === 'editor_get_frame') return frameFixture;
      if (cmd === 'editor_get_text_context') {
        textContextPayload = args;
        return textContextFixture;
      }
      if (cmd === 'editor_get_buffer_sticky_lines' || cmd === 'editor_get_tag_depths') {
        structurePayloads[cmd] = args;
        return cmd === 'editor_get_tag_depths' ? tagDepthFixture : stickyFixture;
      }
      if (cmd === 'editor_vim_set_enabled') return frameFixture;
      if (cmd === 'editor_vim_key') return vimResponseFixture;
      if (cmd === 'editor_check_spelling') return [spellIssueFixture];
      if (cmd === 'editor_spell_add_word') return ['devcommander'];
      if (cmd === 'editor_spell_ignore_word') return true;
      if (cmd === 'editor_subscribe_derived') {
        const ch = args?.['channel'] as { id?: number } | undefined;
        if (ch && typeof ch.id === 'number') {
          emitChannel(ch.id, derivedFixture);
        }
        return 42;
      }
      if (cmd === 'editor_unsubscribe_derived') {
        unsubPayload = args;
        return null;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriEditorBackend();
    const buffers = await backend.listBuffers();
    expect(buffers).toHaveLength(1);
    expect(buffers[0]?.id).toBe('buf-1');
    expect(buffers[0]?.language).toBe('typeScript');
    expect(buffers[0]?.indentStyle.size).toBe(2);
    expect(buffers[0]?.largeFileProfile?.tier).toBe('standard');

    const frame = await backend.getViewportFrame('buf-1', 1, 40, 0, 200);
    expect(frame.totalBytes).toBeGreaterThan(0);
    expect(frame.largeFileProfile?.tier).toBe('standard');
    expect(Array.isArray(frame.viewportBrackets)).toBe(true);
    expect(frame.tabSize).toBeGreaterThan(0);

    const vimFrame = await backend.setVimEnabled('buf-1', true);
    expect(vimFrame.tabSize).toBeGreaterThan(0);
    const vimResp = await backend.handleVimKey(
      'buf-1',
      { key: 'j', ctrl: false, alt: false, shift: false, meta: false },
      'primary',
    );
    expect(vimResp.handled).toBe(true);
    expect(vimResp.status.mode).toBe('normal');

    const spellIssues = await backend.checkSpelling('buf-1', 1, 40);
    expect(spellIssues).toHaveLength(1);
    expect(spellIssues[0]?.word).toBe('funtion');
    expect(await backend.addSpellWord('devcommander')).toEqual(['devcommander']);
    expect(await backend.ignoreSpellWord('buf-1', 'funtion')).toBe(true);

    // Bounded excerpt: the adapter forwards position + limits 1:1 and never asks for the full text.
    const context = await backend.getTextContext(
      'buf-1',
      { line: 2, column: 3 },
      textContextLimits,
    );
    expect(textContextPayload).toEqual({
      bufferId: 'buf-1',
      position: { line: 2, column: 3 },
      limits: textContextLimits,
    });
    expect(context.prefix.endsWith('{\n  ')).toBe(true);
    expect(context.suffix.startsWith('return a + b;')).toBe(true);
    expect(context.head).toBe('export function add(a: number, b: number) {');

    // Viewport structure: scope headers from the session tree and one depth per requested line,
    // exactly as Rust serializes them for the fixture buffers.
    const sticky = await backend.getBufferStickyLines('buf-ts', 4, 4);
    expect(structurePayloads['editor_get_buffer_sticky_lines']).toEqual({
      bufferId: 'buf-ts',
      topLine: 4,
      maxSticky: 4,
    });
    expect(sticky.map((l) => [l.lineNumber, l.text, l.kind, l.depth])).toEqual([
      [1, 'export class Greeter {', 'class', 0],
      [2, '  greet(): string {', 'method', 1],
    ]);
    const tagDepths = await backend.getTagDepths('buf-html', [2, 3, 4, 5]);
    expect(structurePayloads['editor_get_tag_depths']).toEqual({
      bufferId: 'buf-html',
      lines: [2, 3, 4, 5],
    });
    expect(tagDepths.depths).toEqual([2, 3, 2, 1]);
    expect(tagDepths.documentRevision).toBe(0);

    const received: unknown[] = [];
    const unsub = await backend.subscribeDerivedEvents('buf-1', (ev) => received.push(ev));
    expect(received).toHaveLength(1);
    expect((received[0] as EditorDerivedEvent).kind).toBe('minimapUpdated');
    unsub();
    expect(unsubPayload).toEqual({ viewId: 'primary', subscriptionId: 42 });
  });

  it('3. TauriDiffBackend deserializes real Rust FullDiffResult and MergeResult', async () => {
    const diff = RUST_IPC_CONTRACT_FIXTURES.diff.fullDiffResult satisfies FullDiffResult;
    const merge = RUST_IPC_CONTRACT_FIXTURES.diff.mergeResult satisfies MergeResult;
    mockTauri((cmd) => {
      if (cmd === 'diff_compute') return diff;
      if (cmd === 'diff_merge_three_way') return merge;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriDiffBackend();
    const computed = await backend.computeDiff('a', 'b', DEFAULT_DIFF_OPTIONS);
    expect(computed.hunks.length).toBeGreaterThan(0);
    const merged = await backend.mergeThreeWay('a\nb\n', 'a\nleft\n', 'a\nright\n');
    expect(merged.conflictCount).toBe(1);
  });

  it('4. TauriGitBackend deserializes real Rust GitStatusSummary, VcsAccount, and RemoteRepositoryPage', async () => {
    const status = RUST_IPC_CONTRACT_FIXTURES.git.status satisfies GitStatusSummary;
    const account = RUST_IPC_CONTRACT_FIXTURES.gitHosting.account satisfies VcsAccount;
    const repoPage = RUST_IPC_CONTRACT_FIXTURES.gitHosting.repoPage satisfies RemoteRepositoryPage;
    mockTauri((cmd) => {
      if (cmd === 'git_status') return status;
      if (cmd === 'git_hosting_list_accounts') return [account];
      if (cmd === 'git_hosting_list_repositories') return repoPage;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriGitBackend();
    const res = await backend.getStatus('/workspace');
    expect(res.branch).toBe('main');
    expect(res.files[0]?.path).toBe('src/math.ts');
    expect(res.files[0]?.staged).toBe(true);

    const accounts = await backend.listHostingAccounts();
    expect(accounts[0]?.id).toBe('github:github.com:octocat');
    expect(accounts[0]?.provider).toBe('github');
    expect('token' in (accounts[0] ?? {})).toBe(false);

    const page = await backend.listHostingRepositories('github:github.com:octocat', 'dev', null);
    expect(page.items[0]?.fullName).toBe('octocat/dev-commander');
    expect(page.nextCursor).toBe('2');
  });

  it('5. TauriShellBackend serializes SpawnShellRequest and deserializes real Rust ShellProfile and ShellSessionInfo', async () => {
    const profile = RUST_IPC_CONTRACT_FIXTURES.shell.profile satisfies ShellProfile;
    const sessionInfo = RUST_IPC_CONTRACT_FIXTURES.shell.sessionInfo satisfies ShellSessionInfo;
    const spawnReqFixture = RUST_IPC_CONTRACT_FIXTURES.requests
      .spawnShell satisfies SpawnShellRequest;
    let capturedSpawnReq: SpawnShellRequest | undefined;
    mockTauri((cmd, args) => {
      if (cmd === 'detect_shell_profiles') return [profile];
      if (cmd === 'shell_spawn_session') {
        capturedSpawnReq = args?.['request'] as SpawnShellRequest;
        return sessionInfo;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriShellBackend();
    const profiles = await backend.detectProfiles();
    expect(profiles[0]?.command).toBe('/bin/zsh');
    const chunks: unknown[] = [];
    const sess = await backend.spawnSession(
      { profileId: 'zsh', cwd: '/workspace', cols: 120, rows: 32 },
      (chunk) => {
        chunks.push(chunk);
      },
    );
    expect(sess.sessionId).toBe('sess-1');
    expect(chunks).toEqual([]);
    expect(capturedSpawnReq).toEqual({
      ...spawnReqFixture,
      command: null,
    });
  });

  it('6. TauriWorkspaceBackend deserializes real Rust WorkspaceState', async () => {
    const ws = RUST_IPC_CONTRACT_FIXTURES.workspace.state satisfies WorkspaceState;
    mockTauri((cmd) => {
      if (
        cmd === 'load_workspace_state' ||
        cmd === 'remove_recent_project' ||
        cmd === 'clear_recent_projects' ||
        cmd === 'prune_missing_recent_projects'
      ) {
        return ws;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriWorkspaceBackend();
    const state = await backend.loadWorkspaceState();
    expect(state.openProjects[0]?.rootPath).toBe('/workspace/sample');
    expect((await backend.removeRecentProject('proj-sample')).recentProjects).toEqual([]);
    expect((await backend.pruneMissingRecentProjects()).recentProjects).toEqual([]);
    expect((await backend.clearRecentProjects()).recentProjects).toEqual([]);
  });

  it('7. TauriWorkspaceSearchBackend serializes WorkspaceSearchOptions and deserializes streamed real Rust WorkspaceSearchHit', async () => {
    const hit = RUST_IPC_CONTRACT_FIXTURES.workspaceSearch.hit satisfies WorkspaceSearchHit;
    const searchOptsFixture = RUST_IPC_CONTRACT_FIXTURES.requests
      .workspaceSearch satisfies WorkspaceSearchOptions;
    let capturedOptions: WorkspaceSearchOptions | undefined;
    mockTauri((cmd, args, emitChannel) => {
      if (cmd === 'workspace_search') {
        capturedOptions = args?.['options'] as WorkspaceSearchOptions;
        emitChannel(1, hit);
        return 1;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriWorkspaceSearchBackend();
    const received: WorkspaceSearchHit[] = [];
    const stats = await backend.searchWorkspace('/workspace', searchOptsFixture, (h) =>
      received.push(h),
    );
    expect(stats.totalHits).toBe(1);
    expect(received[0]?.matchedText).toBe('add');
    expect(capturedOptions).toEqual(searchOptsFixture);
  });

  it('8. TauriWorkspacePackagesBackend deserializes real Rust WorkspacePackagesReport', async () => {
    const report = RUST_IPC_CONTRACT_FIXTURES.workspacePackages
      .report satisfies WorkspacePackagesReport;
    mockTauri((cmd) => {
      if (cmd === 'workspace_scan_packages') return report;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriWorkspacePackagesBackend();
    const res = await backend.scanWorkspacePackages('/workspace');
    expect(res.packageManager).toBe('pnpm');
    expect(res.isMonorepo).toBe(true);
  });

  it('9. TauriDockerBackend serializes ContainerRunRequest and deserializes real Rust DaemonStatus and ContainerInfo', async () => {
    const daemon = RUST_IPC_CONTRACT_FIXTURES.docker.daemonStatus satisfies DaemonStatus;
    const container = RUST_IPC_CONTRACT_FIXTURES.docker.container satisfies ContainerInfo;
    const runReqFixture = RUST_IPC_CONTRACT_FIXTURES.requests
      .containerRun satisfies ContainerRunRequest;
    let capturedRunReq: ContainerRunRequest | undefined;
    mockTauri((cmd, args) => {
      if (cmd === 'docker_daemon_status') return daemon;
      if (cmd === 'docker_list_containers') return [container];
      if (cmd === 'docker_run_container') {
        capturedRunReq = args?.['request'] as ContainerRunRequest;
        return 'container-123';
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriDockerBackend();
    expect((await backend.getDaemonStatus()).runtime).toBe('dockerDesktop');
    expect((await backend.listContainers())[0]?.name).toBe('pg-dev');
    expect(await backend.runContainer(runReqFixture)).toBe('container-123');
    expect(capturedRunReq).toEqual(runReqFixture);
  });

  it('10. TauriLspBackend deserializes real Rust LspServerStatus and LspDiagnostic', async () => {
    const status = RUST_IPC_CONTRACT_FIXTURES.lsp.status satisfies LspServerStatus;
    const diagnostic = RUST_IPC_CONTRACT_FIXTURES.lsp.diagnostic satisfies LspDiagnostic;
    mockTauri((cmd) => {
      if (cmd === 'lsp_list_statuses') return [status];
      if (cmd === 'lsp_get_diagnostics') return [diagnostic];
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriLspBackend();
    expect((await backend.listServerStatuses())[0]?.kind).toBe('rustAnalyzer');
    expect((await backend.getDiagnostics())[0]?.code).toBe('E0308');
  });

  it('11. TauriDatabaseBackend deserializes real Rust ConnectionTestResult and QueryResult', async () => {
    const testRes = RUST_IPC_CONTRACT_FIXTURES.database.testResult satisfies ConnectionTestResult;
    const queryRes = RUST_IPC_CONTRACT_FIXTURES.database.queryResult satisfies QueryResult;
    mockTauri((cmd) => {
      if (cmd === 'sql_load_connections') return [conn];
      if (cmd === 'sql_test_connection') return testRes;
      if (cmd === 'sql_execute_query') return queryRes;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriDatabaseBackend();
    const conn = {
      id: 'c1',
      name: 'Local',
      dialect: 'sqlite' as const,
      pathOrHost: ':memory:',
      readOnly: true,
      sslMode: 'disable' as const,
    };
    expect((await backend.testConnection(conn)).ok).toBe(true);
    expect((await backend.executeQuery('c1', 'SELECT 1')).columns).toEqual(['id', 'name']);
  });

  it('12. TauriAiBackend deserializes real Rust ProviderCredentialStatus and DiscoveredModelsResult, and serializes ThinkingConfig', async () => {
    const provider = RUST_IPC_CONTRACT_FIXTURES.ai
      .providerStatus satisfies ProviderCredentialStatus;
    const discovered = RUST_IPC_CONTRACT_FIXTURES.ai
      .discoveredModels satisfies DiscoveredModelsResult;
    const thinkingFixture = RUST_IPC_CONTRACT_FIXTURES.requests
      .thinkingConfig satisfies ThinkingConfig;

    let capturedThinking: ThinkingConfig | undefined;
    mockTauri((cmd, args) => {
      if (cmd === 'ai_list_providers') return [provider];
      if (cmd === 'ai_discover_models') return discovered;
      if (cmd === 'ai_stream_chat') {
        capturedThinking = args?.['thinking'] as ThinkingConfig;
        return { text: 'ok', cancelled: false };
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriAiBackend();
    const list = await backend.listProviders();
    expect(list[0]?.kind).toBe('localOpenAi');
    expect(list[0]?.capabilities?.supportsAgentLoop).toBe(true);

    const models = await backend.discoverModels('anthropic-claude', true);
    expect(models?.providerId).toBe('anthropic-claude');
    expect(models?.defaultModel).toBe('claude-sonnet-5-5');
    expect(models?.models[0]?.id).toBe('claude-sonnet-5-5');
    expect(models?.fromDiscovery).toBe(true);

    const receivedChunks: unknown[] = [];
    await backend.streamChat(
      {
        providerId: 'anthropic-claude',
        model: 'claude-sonnet-5-5',
        messages: [],
        context: { items: [], totalBytes: 0 },
        thinking: thinkingFixture,
      },
      (chunk) => {
        receivedChunks.push(chunk);
      },
    );
    expect(receivedChunks).toEqual([]);
    expect(capturedThinking).toEqual(thinkingFixture);
  });

  it('13. TauriAiAgentBackend maps real Rust AiCodeReviewFinding, SandboxStatus, DiscoveredModelsResult, and Agent-Loop v2 session/plan/budget/rollback IPCs', async () => {
    const finding = RUST_IPC_CONTRACT_FIXTURES.aiAgent.reviewFinding satisfies AiCodeReviewFinding;
    const sandbox = RUST_IPC_CONTRACT_FIXTURES.aiAgent.sandboxStatus satisfies SandboxStatus;
    const sessionSummary = RUST_IPC_CONTRACT_FIXTURES.aiAgent
      .sessionSummary satisfies AgentSessionSummary;
    const budgetStatus = RUST_IPC_CONTRACT_FIXTURES.aiAgent
      .budgetStatus satisfies AgentBudgetStatus;
    const rollbackResult = RUST_IPC_CONTRACT_FIXTURES.aiAgent
      .rollbackResult satisfies AgentRollbackResult;
    const persistedSession = RUST_IPC_CONTRACT_FIXTURES.aiAgent
      .persistedSession satisfies PersistedAgentSession;
    const discovered = RUST_IPC_CONTRACT_FIXTURES.ai
      .discoveredModels satisfies DiscoveredModelsResult;
    mockTauri((cmd) => {
      if (cmd === 'ai_code_review_live') return [finding];
      if (cmd === 'ai_sandbox_status') return sandbox;
      if (cmd === 'ai_discover_models') return discovered;
      if (cmd === 'ai_agent_respond_plan') return true;
      if (cmd === 'ai_agent_respond_budget') return true;
      if (cmd === 'ai_agent_list_sessions') return [sessionSummary];
      if (cmd === 'ai_agent_load_session') return persistedSession;
      if (cmd === 'ai_agent_delete_session') return true;
      if (cmd === 'ai_agent_rollback_to_checkpoint') return rollbackResult;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriAiAgentBackend();
    const status = await backend.getSandboxStatus();
    expect(status?.available).toBe(true);
    expect(status?.isolatesNetwork).toBe(true);
    const models = await backend.discoverModels('anthropic-claude', false);
    expect(models?.defaultModel).toBe('claude-sonnet-5-5');
    const findings = await backend.runCodeReview({
      workspaceRoot: '/workspace',
      scope: 'uncommitted',
      diffOrCode: 'diff',
    });
    expect(findings[0]?.title).toBe('Validate path confinement');
    expect(findings[0]?.status).toBe('open');

    expect(await backend.respondPlan('agent-sess-1', 'approve')).toBe(true);
    expect(await backend.respondBudget('agent-sess-1', true, 50_000, 1.5, 120)).toBe(true);
    const sessions = await backend.listSessions('/workspace');
    expect(sessions[0]?.id).toBe('agent-sess-1');
    const loaded = await backend.loadSession('/workspace', 'agent-sess-1');
    expect(loaded.budgetStatus.usedTokens).toBe(budgetStatus.usedTokens);
    expect(loaded.usage.costKnown).toBe(true);
    expect(loaded.transcript[0]?.checkpointId).toBe('cp-1');
    expect(await backend.deleteSession('/workspace', 'agent-sess-1')).toBe(true);
    const rolledBack = await backend.rollbackToCheckpoint('/workspace', 'cp-1', 'agent-sess-1');
    expect(rolledBack.restoredFiles).toBe(1);
  });

  it('13b. TauriAiAgentBackend maps all 12 real Rust ACP Host IPC commands & Channel<AcpEvent>', async () => {
    const acpAgent = RUST_IPC_CONTRACT_FIXTURES.acp.agent satisfies AcpAgentDescriptor;
    const acpSettings = RUST_IPC_CONTRACT_FIXTURES.acp
      .registrySettings satisfies AcpRegistrySettings;
    const acpSession = RUST_IPC_CONTRACT_FIXTURES.acp.sessionInfo satisfies AcpSessionInfo;
    const acpTurn = RUST_IPC_CONTRACT_FIXTURES.acp.turnResult satisfies AcpPromptTurnResult;
    const acpEvent = RUST_IPC_CONTRACT_FIXTURES.acp.event satisfies AcpEvent;
    const reqStart = RUST_IPC_CONTRACT_FIXTURES.requests
      .acpStartSession satisfies AcpStartSessionRequest;

    mockTauri((cmd, args, emitChannel) => {
      if (cmd === 'acp_list_agents') return [acpAgent];
      if (cmd === 'acp_load_registry_settings') return acpSettings;
      if (cmd === 'acp_save_registry_settings') return acpSettings;
      if (cmd === 'acp_fetch_public_registry') return [acpAgent];
      if (cmd === 'acp_start_session' || cmd === 'acp_restart_session') {
        const ch = args?.['onEvent'] as { id?: number } | undefined;
        if (typeof ch?.id === 'number') {
          emitChannel(ch.id, acpEvent);
        }
        return acpSession;
      }
      if (cmd === 'acp_send_prompt') return acpTurn;
      if (cmd === 'acp_cancel_prompt') return true;
      if (cmd === 'acp_respond_permission') return true;
      if (cmd === 'acp_set_mode') return acpSession;
      if (cmd === 'acp_set_config_option') return acpSession.configOptions;
      if (cmd === 'acp_stop_session') return true;
      throw new Error(`Unexpected ACP command: ${cmd}`);
    });

    const backend = new TauriAiAgentBackend();
    const agents = await backend.listAcpAgents('/workspace');
    expect(agents[0]?.id).toBe('claude-code');
    const settings = await backend.loadAcpRegistrySettings();
    expect(settings.defaultMcpSettings.useCustomMcp).toBe(true);
    expect((await backend.saveAcpRegistrySettings(settings)).registryUrl).toContain('https://');
    expect((await backend.fetchAcpPublicRegistry(null, '/workspace')).length).toBe(1);

    const receivedEvents: { readonly kind: string }[] = [];
    const started = await backend.startAcpSession('acp-sess-1', reqStart, (ev) =>
      receivedEvents.push(ev),
    );
    expect(started.agentName).toBe('Claude Code (ACP)');
    expect(receivedEvents[0]?.kind).toBe('permissionRequested');

    const turn = await backend.sendAcpPrompt('acp-sess-1', 'Hello ACP', []);
    expect(turn.stopReason).toBe('end_turn');
    expect(await backend.cancelAcpPrompt('acp-sess-1')).toBe(true);
    expect(
      await backend.respondAcpPermission('acp-sess-1', 'acp-perm-1', 'allow_once', false),
    ).toBe(true);
    expect((await backend.setAcpMode('acp-sess-1', 'code')).currentModeId).toBe('code');
    expect(
      (await backend.setAcpConfigOption('acp-sess-1', 'model', 'claude-sonnet', false)).length,
    ).toBe(1);
    expect(
      (await backend.restartAcpSession('acp-sess-1', (ev) => receivedEvents.push(ev))).status,
    ).toBe('ready');
    expect(await backend.stopAcpSession('acp-sess-1')).toBe(true);
  });

  it('14. TauriDebugBackend serializes LaunchConfiguration (type/request + extra, never adapterKind) + BreakpointSpec[] and deserializes DetectedDebugAdapter + DebugAdapterRegistryStatus + DebugSessionSnapshot', async () => {
    const adapter = RUST_IPC_CONTRACT_FIXTURES.debug.adapter satisfies DetectedDebugAdapter;
    const registryStatus = RUST_IPC_CONTRACT_FIXTURES.debug
      .registryStatus satisfies DebugAdapterRegistryStatus;
    const snapshot = RUST_IPC_CONTRACT_FIXTURES.debug
      .sessionSnapshot satisfies DebugSessionSnapshot;
    const launchFixture = RUST_IPC_CONTRACT_FIXTURES.requests
      .launchConfiguration satisfies LaunchConfiguration;
    const breakpointFixture = RUST_IPC_CONTRACT_FIXTURES.requests
      .breakpoint satisfies BreakpointSpec;

    let capturedConfig: Record<string, unknown> | undefined;
    let capturedBreakpoints: BreakpointSpec[] | undefined;
    let capturedActiveFile: unknown;
    let capturedExceptionFilters: unknown;
    let capturedInstallConfirmed: unknown;
    let capturedSnapshotThreadId: unknown;
    let capturedZeroConfigReq: unknown;
    mockTauri((cmd, args) => {
      if (cmd === 'debug_detect_adapters') return [adapter];
      if (cmd === 'debug_list_adapter_registry') return [registryStatus];
      if (cmd === 'debug_install_adapter') {
        capturedInstallConfirmed = args?.['confirmed'];
        return {
          adapterId: registryStatus.id,
          version: registryStatus.version,
          sha256: registryStatus.downloadSha256 ?? '',
          installDir: '/cfg/debug-adapters/vscode-js-debug/1.140.1',
          entrypoint: '/cfg/debug-adapters/vscode-js-debug/1.140.1/js-debug/src/dapDebugServer.js',
          status: registryStatus,
        };
      }
      if (cmd === 'debug_uninstall_adapter') return true;
      if (cmd === 'debug_build_zero_config_launch') {
        capturedZeroConfigReq = args?.['request'];
        return { ...launchFixture, outFiles: ['${workspaceFolder}/dist/**/*.js'] };
      }
      if (cmd === 'debug_list_sessions') return [snapshot];
      if (cmd === 'debug_get_session_snapshot') {
        capturedSnapshotThreadId = args?.['threadId'];
        return snapshot;
      }
      if (cmd === 'debug_set_exception_breakpoints') return null;
      if (cmd === 'debug_start_session') {
        capturedConfig = args?.['config'] as Record<string, unknown>;
        capturedBreakpoints = args?.['breakpoints'] as BreakpointSpec[];
        capturedActiveFile = args?.['activeFile'];
        capturedExceptionFilters = args?.['exceptionFilters'];
        return snapshot;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriDebugBackend();
    const adapters = await backend.detectAdapters('/workspace');
    expect(adapters[0]?.kind).toBe('node');
    expect(adapters[0]?.available).toBe(true);
    expect(adapters[0]?.transport).toBe('tcpServer');

    const reg = await backend.listAdapterRegistry('/workspace');
    expect(reg[0]?.id).toBe('vscode-js-debug');
    expect(reg[0]?.license).toBe('MIT');

    const installed = await backend.installAdapter('vscode-js-debug', true, '/workspace');
    expect(capturedInstallConfirmed).toBe(true);
    expect(installed.version).toBe('1.140.1');
    expect(await backend.uninstallAdapter('vscode-js-debug', '/workspace')).toBe(true);

    const zeroCfg = await backend.buildZeroConfigLaunch({
      kind: 'file',
      workspaceRoot: '/workspace',
      filePath: '/workspace/src/app.ts',
    });
    expect(capturedZeroConfigReq).toEqual({
      kind: 'file',
      workspaceRoot: '/workspace',
      filePath: '/workspace/src/app.ts',
    });
    expect(zeroCfg.type).toBe('node');

    // Regression test for flattened top-level fields returned by Rust `debug_load_launch_configs`
    // (`#[serde(flatten)]` emits outFiles/skipFiles/justMyCode/mainClass/mode at top-level, not under `.extra`).
    const flattenedVsCodeLaunch = {
      ...launchFixture,
      outFiles: ['/workspace/dist/**/*.js'],
      skipFiles: ['<node_internals>/**'],
      justMyCode: true,
      mainClass: 'com.example.Main',
      mode: 'debug',
      autoAttachChildProcesses: true,
    } as unknown as LaunchConfiguration;

    const started = await backend.startSession(
      flattenedVsCodeLaunch,
      [breakpointFixture],
      '/workspace',
      undefined,
      { activeFile: '/workspace/src/app.ts', exceptionFilters: ['uncaught'] },
    );
    expect(started.state).toBe('paused');
    expect(started.stopReason).toBe('breakpoint');
    expect(started.childSessionIds).toEqual(['dbg-2']);
    expect(capturedConfig?.['type']).toBe('node');
    expect(capturedConfig?.['request']).toBe('launch');
    expect(capturedConfig?.['outFiles']).toEqual(['/workspace/dist/**/*.js']);
    expect(capturedConfig?.['skipFiles']).toEqual(['<node_internals>/**']);
    expect(capturedConfig?.['justMyCode']).toBe(true);
    expect(capturedConfig?.['mainClass']).toBe('com.example.Main');
    expect(capturedConfig?.['mode']).toBe('debug');
    expect(capturedConfig?.['autoAttachChildProcesses']).toBe(true);
    expect(capturedActiveFile).toBe('/workspace/src/app.ts');
    expect(capturedExceptionFilters).toEqual(['uncaught']);
    expect('adapterKind' in (capturedConfig ?? {})).toBe(false);
    expect(capturedBreakpoints?.[0]?.filePath).toBe(breakpointFixture.filePath);
    expect(capturedBreakpoints?.[0]?.line).toBe(2);

    const activeSessions = await backend.listSessions();
    expect(activeSessions.length).toBe(1);
    const refreshed = await backend.getSessionSnapshot('dbg-1', 2);
    expect(refreshed.sessionId).toBe('dbg-1');
    expect(capturedSnapshotThreadId).toBe(2);
    await backend.setExceptionBreakpoints('dbg-1', ['uncaught']);
  });

  it('15. TauriTestBackend serializes TestRunRequest and deserializes real Rust TestDiscoveryResult', async () => {
    const discovery = RUST_IPC_CONTRACT_FIXTURES.test.discovery satisfies TestDiscoveryResult;
    const testRunFixture = RUST_IPC_CONTRACT_FIXTURES.requests.testRun satisfies TestRunRequest;
    const testSummary = RUST_IPC_CONTRACT_FIXTURES.test.summary;
    let capturedRunRequest: TestRunRequest | undefined;
    mockTauri((cmd, args) => {
      if (cmd === 'test_discover_workspace') return discovery;
      if (cmd === 'test_run_suite') {
        capturedRunRequest = args?.['request'] as TestRunRequest;
        return {
          summary: testSummary,
          results: [],
          outputLines: ['passed'],
        };
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriTestBackend();
    const res = await backend.discoverTests('/workspace');
    expect(res.frameworks[0]?.framework).toBe('vitest');
    expect(res.totalTests).toBe(2);

    const runResult = await backend.runTests({
      runId: testRunFixture.runId,
      workspaceRoot: testRunFixture.workspaceRoot,
      framework: null,
      scope: testRunFixture.scope,
      collectCoverage: false,
      watch: false,
    });
    expect(runResult.summary.passed).toBe(2);
    expect(capturedRunRequest?.framework).toBe('vitest');
    expect(capturedRunRequest?.runId).toBe('run-1');
    expect(capturedRunRequest?.scope).toBe('all');
  });

  it('16. TauriHttpClientBackend deserializes real Rust HttpDocument', async () => {
    const doc = RUST_IPC_CONTRACT_FIXTURES.httpClient.document satisfies HttpDocument;
    mockTauri((cmd) => {
      if (cmd === 'http_parse_document') return doc;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriHttpClientBackend();
    const parsed = await backend.parseDocument('GET http://127.0.0.1:8080/health');
    expect(parsed.requests).toHaveLength(1);
    expect(parsed.requests[0]?.method).toBe('GET');
  });

  it('17. TauriExtensionsBackend deserializes real Rust InstalledExtension', async () => {
    const ext = RUST_IPC_CONTRACT_FIXTURES.extensions.installed satisfies InstalledExtension;
    mockTauri((cmd) => {
      if (cmd === 'ext_discover_extensions') return [ext];
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriExtensionsBackend();
    const list = await backend.listExtensions('default', '/workspace');
    expect(list[0]?.manifest.id).toBe('acme.lang-pack');
  });

  it('18. TauriSecurityCenterBackend maps all real Rust security/diagnostics/recovery DTOs', async () => {
    const s = RUST_IPC_CONTRACT_FIXTURES.securityCenter;
    const trust = s.trustState satisfies WorkspaceTrustState;
    const secret = s.secretFinding satisfies SecretFinding;
    const audit = s.auditReport satisfies DependencyAuditReport;
    const proc = s.processSnapshot satisfies ProcessResourceSnapshot;
    const log = s.logEntry satisfies LogEntry;
    const recovery = s.recoveryBuffer satisfies RecoveryBufferEntry;
    const backup = s.backupGeneration satisfies BackupGenerationEntry;
    const env = s.envProfile satisfies EnvProfile;
    const build = s.buildTarget satisfies DiscoveredBuildTarget;

    mockTauri((cmd) => {
      switch (cmd) {
        case 'security_load_trust':
          return trust;
        case 'security_scan_workspace_secrets':
          return [secret];
        case 'security_run_dependency_audit':
          return audit;
        case 'diagnostics_list_processes':
          return [proc];
        case 'security_list_logs':
          return [log];
        case 'recovery_list_buffers':
          return [recovery];
        case 'recovery_list_backups':
          return [backup];
        case 'workspace_discover_env_files':
          return [env];
        case 'workspace_discover_build_systems':
          return [build];
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const backend = new TauriSecurityCenterBackend();
    expect((await backend.loadTrust()).trustedFolders).toEqual(['/workspace/trusted']);
    expect((await backend.scanWorkspaceSecrets('/workspace'))[0]?.ruleId).toBe('aws-access-key');
    expect((await backend.runDependencyAudit('/workspace')).vulnerabilities[0]?.packageName).toBe(
      'demo-pkg',
    );
    expect((await backend.listProcesses())[0]?.pid).toBe(1234);
    expect((await backend.listLogs())[0]?.message).toBe('Workspace trust verified');
    expect((await backend.listRecoveryBuffers('/workspace'))[0]?.id).toBe('buf-rec-1');
    expect((await backend.listBackups('/workspace'))[0]?.id).toBe('bk-1');
    expect((await backend.discoverEnvFiles('/workspace'))[0]?.entries[0]?.key).toBe('API_TOKEN');
    expect((await backend.discoverBuildSystems('/workspace'))[0]?.buildSystem).toBe('Make');
  });

  it('19. TauriCodeAnalysisBackend maps real Rust FileMetricsSummary, CodeCloneGroup, DeadCodeIssue, and IndexProgressEvent', async () => {
    const a = RUST_IPC_CONTRACT_FIXTURES.codeAnalysis;
    const metrics = a.fileMetrics satisfies FileMetricsSummary;
    const clone = a.cloneGroup satisfies CodeCloneGroup;
    const dead = a.deadCode satisfies DeadCodeIssue;
    const progress = a.indexProgress satisfies IndexProgressEvent;

    mockTauri((cmd, _args, emitChannel) => {
      if (cmd === 'analysis_workspace_metrics') return [metrics];
      if (cmd === 'analysis_code_clones') return [clone];
      if (cmd === 'analysis_dead_code') return [dead];
      if (cmd === 'index_start_background') {
        emitChannel(1, progress);
        return {
          totalFiles: 10,
          indexedFiles: 10,
          totalSymbols: 24,
          totalImports: 8,
          totalCssVars: 0,
          cacheBytes: 4096,
          lastIndexedMs: 100,
        };
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriCodeAnalysisBackend();
    expect((await backend.getWorkspaceMetrics('/workspace'))[0]?.symbolName).toBe('add');
    expect((await backend.getCodeClones('/workspace'))[0]?.id).toBe('clone-1');
    expect((await backend.getDeadCode('/workspace'))[0]?.symbolName).toBe('legacyHelper');
    const events: string[] = [];
    await backend.startBackgroundIndex('/workspace', (ev) => events.push(ev.phase));
    expect(events).toEqual(['scanning']);
  });

  it('20. TauriArchitectureBackend deserializes real Rust ArchGraphReport', async () => {
    const report = RUST_IPC_CONTRACT_FIXTURES.architecture.graphReport satisfies ArchGraphReport;
    mockTauri((cmd) => {
      if (cmd === 'arch_extract_workspace_graph') return report;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriArchitectureBackend();
    const res = await backend.extractGraph('/workspace', 'workspace');
    expect(res.nodes[0]?.id).toBe('pkg:ui-kit');
  });

  it('21. TauriProductivityBackend maps real Rust ScratchFileEntry, TodoEntry, WorkspaceSsrMatch, and SafeMovePreview', async () => {
    const p = RUST_IPC_CONTRACT_FIXTURES.productivity;
    const scratch = p.scratch satisfies ScratchFileEntry;
    const todo = p.todo satisfies TodoEntry;
    const ssr = p.ssrMatch satisfies WorkspaceSsrMatch;
    const safeMove = p.safeMove satisfies SafeMovePreview;

    mockTauri((cmd) => {
      if (cmd === 'core_list_scratches') return [scratch];
      if (cmd === 'core_scan_todos') return [todo];
      if (cmd === 'core_workspace_structural_search') return [ssr];
      if (cmd === 'core_preview_safe_move') return safeMove;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriProductivityBackend();
    expect((await backend.listScratches())[0]?.name).toBe('scratch-1.ts');
    expect((await backend.scanTodos('/workspace'))[0]?.tag).toBe('TODO');
    expect(
      (await backend.workspaceStructuralSearch('/workspace', 'console.log($ARG$)', 'log($ARG$)'))[0]
        ?.line,
    ).toBe(4);
    expect((await backend.previewSafeMove('/workspace', 'old.ts', 'new.ts')).impacts).toHaveLength(
      1,
    );
  });

  it('22. TauriWorkbenchServicesBackend maps real Rust WorkspaceTask, ListeningPortInfo, and ProfileStoreState (incl. WorkspaceLayout leftDock/rightDock/bottomDock)', async () => {
    const w = RUST_IPC_CONTRACT_FIXTURES.workbenchServices;
    const task = w.task satisfies WorkspaceTask;
    const port = w.port satisfies ListeningPortInfo;
    const store = w.profileStore satisfies ProfileStoreState;

    mockTauri((cmd) => {
      if (cmd === 'core_load_tasks') return [task];
      if (cmd === 'core_detect_listening_ports') return [port];
      if (cmd === 'core_load_profiles') return store;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriWorkbenchServicesBackend();
    expect((await backend.loadTasks('/workspace'))[0]?.id).toBe('task-build');
    expect((await backend.detectListeningPorts())[0]?.port).toBe(1460);
    const loaded = await backend.loadProfiles();
    expect(loaded.layouts.length).toBeGreaterThan(0);
    expect(loaded.layouts[0]?.leftToolId).toBe(store.layouts[0]?.layout.leftDock.primaryToolId);
    expect(loaded.layouts[0]?.bottomToolId).toBe(store.layouts[0]?.layout.bottomDock.activeToolId);
  });

  it('23. TauriWebStudioBackend maps real Rust DevToolsSnapshot, DomNodeSnapshot, CdpStreamMessage, and ApiExplorerTree', async () => {
    const ws = RUST_IPC_CONTRACT_FIXTURES.webStudio;
    const domNode = ws.domNode satisfies DomNodeSnapshot;
    const snapshot = ws.snapshot satisfies DevToolsSnapshot;
    const stream = ws.cdpStream satisfies CdpStreamMessage;
    const apiTree = ws.apiTree satisfies ApiExplorerTree;
    expect(domNode.localName).toBe('div');
    expect(stream.method).toBe('Runtime.consoleAPICalled');

    mockTauri((cmd) => {
      if (cmd === 'devtools_cdp_snapshot') return snapshot;
      if (cmd === 'http_parse_api_spec') return apiTree;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriWebStudioBackend();
    const mapped = await backend.getCdpSnapshot();
    expect(mapped.consoleRows[0]?.message).toBe('Booted');
    expect(mapped.domNodes[0]?.tag).toBe('div');
    const endpoints = await backend.parseApiSpec('{}', false);
    expect(endpoints[0]?.path).toBe('/health');
  });

  it('24. TauriProfilerBackend maps real Rust HeapSnapshotDeltaRow and OsProcessInfo', async () => {
    const pr = RUST_IPC_CONTRACT_FIXTURES.profiler;
    const heapDelta = pr.heapDelta satisfies HeapSnapshotDeltaRow;
    const osProcess = pr.osProcess satisfies OsProcessInfo;

    mockTauri((cmd) => {
      if (cmd === 'profile_compare_heap_files') return [heapDelta];
      if (cmd === 'debug_list_attachable_processes') return [osProcess];
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriProfilerBackend();
    expect((await backend.compareHeapSnapshotFiles('a', 'b'))[0]?.constructorName).toBe('Array');
    expect((await backend.listAttachableProcesses())[0]?.pid).toBe(8888);
  });

  it('25. TauriMarketplaceBackend maps real Rust Marketplace, VSIX, and WASM Sandbox DTOs', async () => {
    const m = RUST_IPC_CONTRACT_FIXTURES.marketplace;
    const listing = m.listing satisfies MarketplaceListing;
    const searchResult = m.searchResult satisfies MarketplaceSearchResult;
    const lock = m.packageLock satisfies InstalledPackageLock;
    const vsix = m.vsixResult satisfies InstalledVsixResult;
    const sandboxHost = m.sandboxHost satisfies SandboxHostState;
    const probe = m.wasmProbe satisfies WasmSecurityProbeResult;
    expect(listing.id).toBe('rust-lang.rust-analyzer');

    mockTauri((cmd) => {
      if (cmd === 'marketplace_search_live') return searchResult;
      if (cmd === 'marketplace_list_installed_locks') return [lock];
      if (cmd === 'marketplace_install_vsix') return vsix;
      if (cmd === 'marketplace_run_wasm_sandbox') return sandboxHost;
      if (cmd === 'marketplace_run_wasm_security_probe') return probe;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriMarketplaceBackend();
    expect((await backend.searchLive('rust', 'All', 'downloads'))[0]?.id).toBe(
      'rust-lang.rust-analyzer',
    );
    expect((await backend.listInstalledLocks())[0]?.installedVersion).toBe('0.3.2000');
    expect(
      (await backend.installVsix('rust-lang.rust-analyzer', '0.3.2000', undefined, true)).listingId,
    ).toBe('rust-lang.rust-analyzer');
    expect((await backend.runSampleWasmSandbox('/workspace', 'acme.wasm')).fuelConsumed).toBe(120);
    expect((await backend.runWasmSecurityProbe('/workspace', 'fuelCutoff')).ok).toBe(false);
  });

  it('26. TauriRemoteK8sBackend maps all real Rust SSH, DevContainer, and Kubernetes DTOs', async () => {
    const r = RUST_IPC_CONTRACT_FIXTURES.remoteK8s;
    const sshHost = r.sshHost satisfies SshHostConfig;
    const sftp = r.sftpEntry satisfies SftpEntry;
    const tunnel = r.sshTunnel satisfies ActiveSshTunnelInfo;
    const dc = r.devContainer satisfies DevContainerConfig;
    const kube = r.kubeSummary satisfies KubeConfigSummary;
    const pod = r.pod satisfies K8sPodInfo;
    const workload = r.workload satisfies K8sWorkloadInfo;
    const svc = r.service satisfies K8sServiceInfo;
    const secret = r.secret satisfies K8sSecretEntry;
    const helm = r.helmRelease satisfies HelmReleaseInfo;

    mockTauri((cmd) => {
      switch (cmd) {
        case 'remote_list_ssh_hosts_live':
          return [sshHost];
        case 'remote_list_sftp_dir_live':
          return [sftp];
        case 'remote_list_ssh_tunnels':
          return [tunnel];
        case 'remote_discover_devcontainers':
          return [dc];
        case 'k8s_load_kubeconfig':
          return kube;
        case 'k8s_list_pods_live':
          return [pod];
        case 'k8s_list_workloads_live':
          return [workload];
        case 'k8s_list_services_live':
          return [svc];
        case 'k8s_list_secrets_live':
          return [secret];
        case 'k8s_list_helm_releases_live':
          return [helm];
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const backend = new TauriRemoteK8sBackend();
    expect((await backend.listSshHosts())[0]?.alias).toBe('dev-box');
    expect((await backend.listSftpDir('dev-box', '/home/dev'))[0]?.name).toBe('src/');
    expect((await backend.listSshTunnels())[0]?.localPort).toBe(5432);
    expect((await backend.discoverDevContainers('/workspace'))[0]?.name).toBe('Rust & Node');
    expect((await backend.loadKubeConfig()).currentContext).toBe('staging');
    const rows = await backend.listWorkloadsAndPods('staging', 'default');
    expect(rows.some((row) => row.name === 'api-0')).toBe(true);
    expect(rows.some((row) => row.name === 'api')).toBe(true);
    expect(rows.some((row) => row.name === 'api-svc')).toBe(true);
    expect((await backend.listSecretsMasked('staging', 'default'))[0]?.maskedValue).toBe(
      '********',
    );
    expect((await backend.listHelmReleases('staging', 'default'))[0]?.name).toBe('api-chart');
  });

  it('27. TauriCollabBackend maps real Rust CollabParticipant, RemotePresence, CollabSessionSnapshot, and Prompt-028 collabV2 fixtures', async () => {
    const c = RUST_IPC_CONTRACT_FIXTURES.collab;
    const v2 = RUST_IPC_CONTRACT_FIXTURES.collabV2;
    const participant = c.participant satisfies CollabParticipant;
    const presence = c.presence satisfies RemotePresence;
    const chat = c.chat satisfies CollabChatMessage;
    const snapshot = c.snapshot satisfies CollabSessionSnapshot;
    const liveEvent = c.liveEvent satisfies CollabLiveEvent;
    expect(participant.name).toBe('Alice');
    expect(presence.filePath).toBe('src/app.ts');
    expect(chat.text).toBe('Reviewing diff');
    expect(liveEvent.event).toBe('snapshot');
    expect(v2.sharedAgent.hostApprovalOnly).toBe(true);
    expect(v2.sharedTerminal.readOnlyByDefault).toBe(true);

    mockTauri((cmd) => {
      if (cmd === 'collab_get_snapshot') {
        return {
          role: 'host',
          localParticipantId: 'host',
          mode: 'localhost',
          endpointUrl: 'ws://127.0.0.1:41000',
          inviteLink:
            'dc-collab://join?mode=direct&ep=ws%3A%2F%2F127.0.0.1%3A41000&room=r1#t=tok&k=key',
          tlsFingerprint: null,
          snapshot,
          sharedFiles: [v2.sharedFile],
          sharedTerminals: [v2.sharedTerminal],
          sharedAgents: [v2.sharedAgent],
        };
      }
      if (cmd === 'collab_send_chat') return undefined;
      if (cmd === 'collab_list_network_interfaces') return [v2.networkInterface];
      if (cmd === 'collab_list_shared_agent_sessions') return [v2.sharedAgent];
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriCollabBackend();
    expect('sendOps' in backend).toBe(false);
    const snap = await backend.getSnapshot();
    expect(snap?.sessionId).toBe('sess-collab-1');
    expect(snap?.participants[0]?.role).toBe('host');
    expect(snap?.sharedFiles?.[0]?.relPath).toBe('src/main.ts');
    await backend.sendChat('Reviewing diff', 'src/app.ts:3');
    expect((await backend.listNetworkInterfaces())[0]?.name).toBe('en0');
    expect((await backend.listSharedAgentSessions())[0]?.hostApprovalOnly).toBe(true);
  });

  it('28. TauriAiBackend maps real Rust Prompt-014 IDE MCP Server & Upgraded MCP Client fixtures', async () => {
    const m = RUST_IPC_CONTRACT_FIXTURES.mcp;
    const status = m.ideServerStatus satisfies IdeMcpServerStatus;
    const callEntry = m.ideCallLogEntry satisfies IdeMcpCallLogEntry;
    const snippet = m.clientSnippet satisfies IdeMcpClientConfigSnippet;
    const promptInfo = m.promptInfo satisfies McpPromptInfo;
    const elicitation = m.elicitationRequest satisfies McpElicitationRequest;
    const projectEntry = m.projectEntry satisfies ProjectMcpServerEntry;
    expect(elicitation.mode).toBe('form');

    mockTauri((cmd) => {
      switch (cmd) {
        case 'mcp_ide_server_status':
          return status;
        case 'mcp_ide_server_call_log':
          return [callEntry];
        case 'mcp_ide_server_client_config':
          return snippet;
        case 'mcp_list_prompts':
          return [promptInfo];
        case 'mcp_discover_project_servers':
          return [projectEntry];
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const backend = new TauriAiBackend();
    const st = await backend.getIdeMcpServerStatus();
    expect(st.running).toBe(true);
    expect(st.port).toBe(49152);
    expect(st.connectedClients[0]?.clientName).toBe('claude-code');
    expect((await backend.getIdeMcpServerCallLog())[0]?.toolName).toBe('ide_get_diagnostics');
    expect((await backend.getIdeMcpClientConfigSnippet('claudeCode')).content).toContain('dc mcp');
    expect((await backend.listMcpPrompts('srv-1'))[0]?.name).toBe('review_pr');
    expect((await backend.discoverProjectMcpServers('/workspace'))[0]?.sourceFile).toBe(
      '.mcp.json',
    );
  });

  it('29. TauriAgentSessionsBackend maps real Rust Prompt-015 Parallel Agent Sessions, Worktree, Review, Gates & Integration fixtures', async () => {
    const fx = RUST_IPC_CONTRACT_FIXTURES.agentSessions;
    const settings = fx.settings satisfies AgentSessionGlobalSettings;
    const summary = fx.summary satisfies ManagedSessionSummary;
    const reviewDiff = fx.reviewDiff satisfies SessionReviewDiff;
    const integration = fx.integrationResult satisfies SessionIntegrationResult;
    const wtDel = fx.worktreeDeletion satisfies WorktreeDeletionReport;
    const hubEvent = fx.hubEvent satisfies AgentSessionHubEvent;
    const createReq = RUST_IPC_CONTRACT_FIXTURES.requests
      .createAgentSession satisfies CreateAgentSessionRequest;

    expect(createReq.isolation).toBe('worktree');
    expect(createReq.worktreeBasePolicy).toBe('cleanHead');

    mockTauri((cmd, _args, emitChannel) => {
      switch (cmd) {
        case 'agent_session_get_settings':
          return settings;
        case 'agent_session_list':
          return [summary];
        case 'agent_session_get_review_diff':
          return reviewDiff;
        case 'agent_session_integrate':
          return integration;
        case 'agent_session_delete_worktree':
          return wtDel;
        case 'agent_session_subscribe_events':
          emitChannel(1, hubEvent);
          return undefined;
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const backend = new TauriAgentSessionsBackend();
    expect((await backend.getSettings()).maxConcurrentSessions).toBe(4);
    expect((await backend.listSessions('/workspace'))[0]?.branchName).toBe(
      'agent/add-multiply-1001',
    );
    expect((await backend.getReviewDiff('/workspace', 'asess-1001')).files[0]?.filePath).toBe(
      'src/math.ts',
    );
    expect((await backend.integrate('/workspace', 'asess-1001', 'merge')).integrated).toBe(true);
    expect((await backend.deleteWorktree('/workspace', 'asess-1001', true, false)).removed).toBe(
      true,
    );
    const received: string[] = [];
    await backend.subscribeEvents((ev) => received.push(ev.kind));
    expect(received).toEqual(['sessionUpdated']);
  });

  it('30. TauriAiBackend & TauriCodeAnalysisBackend map real Rust Prompt-016 Context Engine fixtures', async () => {
    const fx = RUST_IPC_CONTRACT_FIXTURES.contextEngine;
    const mentionItem = fx.mentionItem satisfies ContextItem;
    const mentionCandidate = fx.mentionCandidate satisfies MentionCandidate;
    const rulesReport = fx.rulesReport satisfies ResolvedRulesReport;
    const semanticStatus = fx.semanticStatus satisfies SemanticIndexStatus;
    const hybridSearch = fx.hybridSearch satisfies HybridSearchResult;
    const memoryNote = fx.memoryNote satisfies ProjectMemoryNote;
    const chatSummary = fx.chatSummary satisfies PersistedChatSessionSummary;
    const resolveReq = fx.resolveMentionRequest satisfies ResolveMentionRequest;

    expect(resolveReq.kind).toBe('file');

    mockTauri((cmd) => {
      switch (cmd) {
        case 'ai_resolve_mention':
          return mentionItem;
        case 'ai_list_mention_candidates':
          return [mentionCandidate];
        case 'ai_resolve_effective_rules':
          return rulesReport;
        case 'ai_memory_list':
          return [memoryNote];
        case 'ai_chat_list_sessions':
          return [chatSummary];
        case 'index_semantic_status':
          return semanticStatus;
        case 'index_hybrid_search':
          return hybridSearch;
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const aiBackend = new TauriAiBackend();
    const resolved = await aiBackend.resolveMention('/workspace', {
      ...resolveReq,
      kind: resolveReq.kind ?? 'file',
    });
    expect(resolved.label).toBe('@file:math.ts');
    expect(resolved.tokenEstimate).toBe(15);
    expect((await aiBackend.listMentionCandidates('/workspace', 'file', 'math'))[0]?.target).toBe(
      'src/math.ts',
    );
    expect((await aiBackend.resolveEffectiveRules('/workspace', ['src/math.ts'])).totalTokens).toBe(
      7,
    );
    expect((await aiBackend.listProjectMemories('/workspace'))[0]?.relPath).toBe(
      '.dc/memory/build-rules.md',
    );
    expect((await aiBackend.listChatSessions('/workspace', 20))[0]?.id).toBe('chat-1');

    const analysisBackend = new TauriCodeAnalysisBackend();
    const st = await analysisBackend.getSemanticIndexStatus('/workspace');
    expect(st.mode).toBe('hybrid');
    expect(st.exactScanLimit).toBe(50000);
    const search = await analysisBackend.hybridSearch('/workspace', 'add numbers', 10);
    expect(search.hits[0]?.symbolName).toBe('add');
    expect(search.hits[0]?.vectorScore).toBeCloseTo(0.91, 2);
  });

  it('31. Prompt 017 Next-Edit, Streamed Inline-Edit, AI Git & Terminal fixtures match Tauri adapters', async () => {
    const fx = RUST_IPC_CONTRACT_FIXTURES.nextEditGitAi;
    const enclosingBlock = fx.enclosingBlock satisfies EnclosingBlockRange;
    const recentEdit = fx.recentEdit satisfies RecentEditEntry;
    const inlineStatus = fx.inlineStatus satisfies InlineCompletionStatusDto;
    const nextEditReq = fx.nextEditRequest satisfies NextEditRequest;
    const nextEditRes = fx.nextEditResponse satisfies NextEditResponse;
    const streamEv = fx.inlineEditStreamEvent satisfies InlineEditStreamEvent;
    const commitMsg = fx.commitMessage satisfies GitCommitMessageResult;
    const prDesc = fx.prDescription satisfies GitPrDescriptionResult;
    const explainRes = fx.explainChanges satisfies GitExplainChangesResult;
    const mergeSug = fx.mergeSuggestion satisfies GitMergeSuggestionResult;
    const branchRev = fx.branchReview satisfies GitBranchReviewResult;
    const terminalFix = fx.terminalFix satisfies TerminalErrorFixResult;

    expect(nextEditReq.documentVersion).toBe(4);
    expect(streamEv.activeRulesCount).toBe(2);

    mockTauri((cmd) => {
      switch (cmd) {
        case 'editor_get_enclosing_block':
          return enclosingBlock;
        case 'editor_get_recent_edits':
          return [recentEdit];
        case 'ai_inline_completion_status':
          return inlineStatus;
        case 'ai_next_edit_predict':
          return nextEditRes;
        case 'ai_git_generate_commit_message':
          return commitMsg;
        case 'ai_git_generate_pr_description':
          return prDesc;
        case 'ai_git_explain_changes':
          return explainRes;
        case 'ai_git_suggest_merge_resolution':
          return mergeSug;
        case 'ai_git_review_branch_diff':
          return branchRev;
        case 'ai_terminal_explain_and_fix':
          return terminalFix;
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const editorBackend = new TauriEditorBackend();
    const block = await editorBackend.getEnclosingBlock('buf-1', { line: 4, column: 3 });
    expect(block?.nodeKind).toBe('function_declaration');
    expect(block?.startByte).toBe(14);
    expect((await editorBackend.getRecentEdits('buf-1', 8))[0]?.version).toBe(2);

    const aiBackend = new TauriAiBackend();
    const st = await aiBackend.getInlineCompletionStatus('localFim', false, null, null);
    expect(st.state).toBe('noModel');
    expect(st.cloudOptInRecommended).toBe(true);
    expect(st.telemetry.targetLocalMs).toBe(300);

    const ne = await aiBackend.predictNextEdit({
      requestId: nextEditReq.requestId,
      bufferId: nextEditReq.bufferId,
      filePath: nextEditReq.filePath,
      language: nextEditReq.language,
      documentVersion: nextEditReq.documentVersion,
      caretLine: nextEditReq.caretLine,
      caretColumn: nextEditReq.caretColumn,
      windowStartLine: nextEditReq.windowStartLine,
      documentWindow: nextEditReq.documentWindow,
      mode: 'cloudFastModel',
    });
    expect(ne.proposal?.expectedVersion).toBe(4);
    expect(ne.proposal?.replacementText).toBe('return a + b + c;');

    const term = await aiBackend.explainAndFixTerminalOutput({
      selectedOutput: 'error: cannot find value',
      shell: 'zsh',
      os: 'macOS',
    });
    expect(term.requiresConfirmation).toBe(true);

    const gitBackend = new TauriGitBackend();
    expect((await gitBackend.generateCommitMessageAi('/repo')).styleDetected).toBe('conventional');
    expect(
      (await gitBackend.generatePrDescriptionAi('/repo', 'main', 'feature/inline-edit'))
        .commitCount,
    ).toBe(2);
    expect((await gitBackend.explainChangesAi('/repo', 'main..HEAD')).keyChanges.length).toBe(1);
    expect(
      (await gitBackend.suggestMergeResolutionAi('/repo', 'src/config.ts', '', '', ''))
        .resolvedContent,
    ).toContain('retries = 3');
    expect(
      (await gitBackend.reviewBranchDiffAi('/repo', 'main', 'feature/inline-edit')).baseBranch,
    ).toBe('main');
  });

  it('32. Prompt 019 Language Packs, LSP Registry & Custom Servers fixtures match TauriLspBackend', async () => {
    const fx = RUST_IPC_CONTRACT_FIXTURES.languagePacksLsp;
    const packStatus = fx.languagePackStatus satisfies LanguagePackStatus;
    const suggestion = fx.languagePackSuggestion satisfies LanguagePackSuggestion;
    const registryStatus = fx.lspRegistryStatus satisfies LspRegistryServerStatus;
    const customSnapshot = fx.customServersSnapshot satisfies CustomLspServersSnapshot;

    mockTauri((cmd) => {
      switch (cmd) {
        case 'language_pack_list':
          return [packStatus];
        case 'language_pack_suggest_for_path':
          return suggestion;
        case 'language_pack_set_enabled':
          return packStatus;
        case 'language_pack_install_extension':
          return {
            packId: packStatus.manifest.id,
            version: packStatus.manifest.version,
            sha256: packStatus.manifest.grammar.sha256 ?? '',
            installDir: '/config/extensions/language-packs/go',
            status: packStatus,
          };
        case 'language_pack_uninstall_extension':
          return null;
        case 'lsp_registry_list':
          return [registryStatus];
        case 'lsp_install_server':
          return {
            serverId: registryStatus.id,
            version: registryStatus.version,
            sha256: 'a'.repeat(64),
            installDir: '/config/lsp-servers/gopls/0.18.1',
            entrypoint: '/config/lsp-servers/gopls/0.18.1/bin/gopls',
            status: { ...registryStatus, installed: true, managedByIde: true },
          };
        case 'lsp_uninstall_server':
          return null;
        case 'lsp_load_custom_servers':
          return customSnapshot;
        case 'lsp_save_user_custom_servers':
          return customSnapshot.userServers;
        case 'lsp_approve_project_server':
          return customSnapshot;
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const lspBackend = new TauriLspBackend();
    lspBackend.setWorkspaceRoot('/workspace');
    const packs = await lspBackend.listLanguagePacks();
    expect(packs[0]?.manifest.id).toBe('go');
    expect(packs[0]?.manifest.grammar.kind).toBe('wasm');

    const sug = await lspBackend.suggestLanguagePackForPath('/workspace/main.ex');
    expect(sug.suggestedPackName).toBe('Elixir');

    const toggled = await lspBackend.setLanguagePackEnabled('go', true, '/workspace');
    expect(toggled.manifest.enabled).toBe(true);

    const extInstalled = await lspBackend.installLanguagePackExtension(
      '/tmp/ext-pack',
      true,
      '/workspace',
    );
    expect(extInstalled.packId).toBe('go');
    await lspBackend.uninstallLanguagePackExtension('go', '/workspace');

    const registry = await lspBackend.listLspRegistry('/workspace', '/workspace/main.go');
    expect(registry[0]?.id).toBe('gopls');
    expect(registry[0]?.matchesActiveFile).toBe(true);

    const installProgress: unknown[] = [];
    const installed = await lspBackend.installLspServer(
      'gopls',
      true,
      (ev) => installProgress.push(ev),
      '/workspace',
    );
    expect(installed.serverId).toBe('gopls');
    expect(installed.status.managedByIde).toBe(true);
    expect(installProgress.length).toBeGreaterThanOrEqual(0);
    await lspBackend.uninstallLspServer('gopls', '/workspace');

    const custom = await lspBackend.loadCustomLspServers('/workspace');
    expect(custom.userServers[0]?.id).toBe('custom-go');
    const saved = await lspBackend.saveUserCustomLspServers(custom.userServers, '/workspace');
    expect(saved.length).toBe(1);
    const approved = await lspBackend.approveProjectLspServer(
      '/workspace',
      'custom-go',
      'b'.repeat(64),
      true,
      true,
    );
    expect(approved.workspaceTrusted).toBe(true);
  });

  it('35. TauriReleaseTrustBackend maps Rust updater & crash-report fixtures across all 10 commands', async () => {
    const rt = RUST_IPC_CONTRACT_FIXTURES.releaseTrust;
    mockTauri((cmd) => {
      switch (cmd) {
        case 'release_get_settings':
        case 'release_save_settings':
          return rt.statusSnapshot;
        case 'updater_check':
          return rt.checkOutcome;
        case 'updater_verify_and_stage':
          return rt.stageResult;
        case 'updater_install_and_restart':
          return rt.installOutcome;
        case 'crash_report_record_webview_error':
          return rt.crashSummary;
        case 'crash_report_list':
          return [rt.crashSummary];
        case 'crash_report_preview':
          return rt.crashPreview;
        case 'crash_report_export':
          return rt.crashExport;
        case 'crash_report_submit':
          return rt.crashSubmit;
        case 'crash_report_delete':
          return true;
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const backend = new TauriReleaseTrustBackend();
    const status = await backend.getSettings();
    expect(status.currentVersion).toBe('1.0.0');
    expect(status.settings.usageTelemetryOptIn).toBe(false);

    const saved = await backend.saveSettings(status.settings);
    expect(saved.activeEndpoint).toContain('github.com/krocon/dev-commander');

    const check = await backend.checkForUpdate(true);
    expect(check.status).toBe('available');
    expect(check.availableVersion).toBe('1.1.0');

    const staged = await backend.verifyAndStageUpdate(check);
    expect(staged.verified).toBe(true);

    const installed = await backend.installAndRestart('1.1.0', 'hotExitSnapshot');
    expect(installed.installed).toBe(true);
    expect(installed.hotExitSavedCount).toBe(1);

    const rec = await backend.recordWebViewError({
      source: 'webViewError',
      message: 'err',
      stack: 'stack',
      context: 'ctx',
    });
    expect(rec.id).toBe(rt.crashSummary.id);

    const list = await backend.listCrashReports();
    expect(list.length).toBe(1);

    const preview = await backend.previewCrashReport(rec.id);
    expect(preview.scrubbedFields.length).toBeGreaterThan(0);

    const exported = await backend.exportCrashReport(rec.id, false);
    expect(exported.reportId).toBe(rec.id);

    const submitted = await backend.submitCrashReport(rec.id, true);
    expect(submitted.httpStatus).toBe(202);

    expect(await backend.deleteCrashReport(rec.id)).toBe(true);
  });

  it('36. TauriTestBackend deserializes real Rust Prompt 025 runner descriptors and structured reports', async () => {
    const p25 = RUST_IPC_CONTRACT_FIXTURES.polyglotTests;
    expect(p25.runners.length).toBeGreaterThanOrEqual(13);
    const runnerIds = p25.runners.map((r) => r.id);
    for (const id of [
      'vitest',
      'jest',
      'playwright',
      'node',
      'cargo',
      'nextest',
      'pytest',
      'unittest',
      'junitMaven',
      'junitGradle',
      'goTest',
      'dotnet',
      'phpunit',
    ]) {
      expect(runnerIds).toContain(id);
    }

    expect(p25.structuredReport.framework).toBe('pytest');
    expect(p25.structuredReport.scope).toBe('affected');
    expect(p25.structuredReport.passed).toBe(false);
    expect(p25.structuredReport.affectedFiles).toEqual(['tests/test_calc.py']);
    expect(p25.structuredReport.failures?.[0]?.diff).toEqual({
      expected: '5',
      actual: '4',
      operator: '==',
    });
    expect(p25.structuredReport.failures?.[0]?.stackTrace?.[0]?.filePath).toBe(
      'tests/test_calc.py',
    );

    mockTauri((cmd) => {
      if (cmd === 'test_list_runners') {
        return p25.runners;
      }
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const backend = new TauriTestBackend();
    const list = await backend.listRunners();
    expect(list.length).toBeGreaterThanOrEqual(13);
    expect(list.find((r) => r.id === 'pytest')?.supportsWatch).toBe(false);
    expect(list.find((r) => r.id === 'junitGradle')?.supportsWatch).toBe(true);
    expect(list.find((r) => r.id === 'goTest')?.coverageFormats).toContain('goCoverProfile');
  });

  it('37. TauriRemoteK8sBackend deserializes real Rust Prompt 026 remote workspace fixtures', async () => {
    const rw = RUST_IPC_CONTRACT_FIXTURES.remoteWorkspace;
    expect(rw.remoteConnectionStatus.kind).toBe('local');
    expect(rw.remoteBootstrapReport.targetPlatform).toBe('linux-x86_64');
    expect(rw.remoteBootstrapReport.sha256).toHaveLength(64);
    expect(rw.remoteReconnectResult.restoredBuffers).toBe(1);
    expect(rw.wslDistro.name).toBe('Ubuntu-24.04');

    mockTauri((cmd) => {
      switch (cmd) {
        case 'remote_connection_status':
          return rw.remoteConnectionStatus;
        case 'remote_bootstrap_server':
          return rw.remoteBootstrapReport;
        case 'remote_reconnect_workspace':
          return rw.remoteReconnectResult;
        case 'remote_list_wsl_distros':
          return [rw.wslDistro];
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const backend = new TauriRemoteK8sBackend();
    expect((await backend.getRemoteConnectionStatus()).label).toBe('Local');
    expect(
      (await backend.bootstrapRemoteServer({ kind: 'ssh', hostAlias: 'devbox' }, '/srv/app', false))
        .uploaded,
    ).toBe(true);
    expect((await backend.reconnectRemoteWorkspace()).restoredBufferPaths).toEqual(['src/main.ts']);
    expect((await backend.listWslDistros())[0]?.wslVersion).toBe(2);
  });

  it('38. TauriExtensionHostBackend deserializes real Rust Prompt 027 extension platform fixtures', async () => {
    const ext = RUST_IPC_CONTRACT_FIXTURES.extensionPlatform;
    expect(ext.extensionHostSnapshot.restrictedMode).toBe(false);
    expect(ext.extensionHostSnapshot.commands[0]?.id).toBe('referenceTodo.scanSummary');
    expect(ext.vsixCompatibilityReport.hasUnexecutedCode).toBe(true);
    expect(ext.staticRegistryIndex.schemaVersion).toBe(1);

    mockTauri((cmd) => {
      switch (cmd) {
        case 'ext_host_snapshot':
          return ext.extensionHostSnapshot;
        case 'ext_audit_vsix_path':
          return ext.vsixCompatibilityReport;
        case 'ext_registry_fetch_index':
          return ext.staticRegistryIndex;
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const backend = new TauriExtensionHostBackend();
    const snap = await backend.getHostSnapshot('/workspace');
    expect(snap.loadedExtensions[0]?.extensionId).toBe('dev-commander.reference-todo-linter');
    expect(snap.statusBarItems[0]?.text).toBe('TODOs: 2');
    expect(snap.chatSlashCommands[0]?.name).toBe('todo-audit');
    expect((await backend.auditVsixPath('acme.sample-hybrid')).hasUnexecutedCode).toBe(true);
    expect((await backend.fetchStaticRegistryIndex('/tmp/registry')).registryId).toBe(
      'local-team-registry',
    );
  });

  it('39. TauriSyncOnboardingBackend and I18nBackendBridge deserialize real Rust Prompt 029 fixtures', async () => {
    const so = RUST_IPC_CONTRACT_FIXTURES.syncOnboarding;
    expect(so.syncConfig.mode).toBe('folder');
    expect(so.syncConfig.gitBranch).toBe('main');
    expect(so.syncRunOutcome.status).toBe('upToDate');
    expect(so.syncRunOutcome.secretAudit.strippedCount).toBe(0);
    expect(so.onboardingState.osLocale).toBe('de');
    expect(so.onboardingState.effectiveLocale).toBe('de');
    expect(so.onboardingPreview.editor).toBe('cursor');
    expect(so.onboardingPreview.recommendedKeymapProfile).toBe('vscode');

    const invokeSpy = mockTauri((cmd) => {
      switch (cmd) {
        case 'i18n_detect_os_locale':
          return 'de-DE';
        case 'i18n_set_native_menu_locale':
          return 'de';
        case 'settings_sync_get_config':
          return so.syncConfig;
        case 'settings_sync_run':
          return so.syncRunOutcome;
        case 'onboarding_get_state':
          return so.onboardingState;
        case 'onboarding_preview_editor_import':
          return so.onboardingPreview;
        default:
          throw new Error(`Unexpected command: ${cmd}`);
      }
    });

    const bridge = createI18nBackendBridge();
    expect(await bridge.detectOsLocale()).toBe('de-DE');
    await bridge.setNativeMenuLocale('de');
    expect(
      invokeSpy.mock.calls.some(
        ([cmd, args]) => cmd === 'i18n_set_native_menu_locale' && args?.['locale'] === 'de',
      ),
    ).toBe(true);

    const backend = new TauriSyncOnboardingBackend();
    expect((await backend.getSyncConfig()).folderPath).toBe('/Users/dev/Sync/dev-commander');
    expect((await backend.runSync('/workspace')).messageKey).toBe('settingsSync.status.upToDate');
    expect((await backend.getOnboardingState('/workspace')).osLocale).toBe('de');
    expect((await backend.previewEditorImport('cursor', '/tmp/cursor')).displayName).toBe('Cursor');
  });

  it('40. Prompt 036: editor_compare_source and clipboard_read_text deserialize real Rust fixtures', async () => {
    const source = RUST_IPC_CONTRACT_FIXTURES.editor.compare.source satisfies CompareSource;
    const text = RUST_IPC_CONTRACT_FIXTURES.editor.compare.clipboardText satisfies ClipboardText;
    const empty = RUST_IPC_CONTRACT_FIXTURES.editor.compare.clipboardEmpty satisfies ClipboardText;
    const payloads: Record<string, Record<string, unknown> | undefined> = {};
    let clipboardAnswer: ClipboardText = text;
    mockTauri((cmd, args) => {
      payloads[cmd] = args;
      if (cmd === 'editor_compare_source') return source;
      if (cmd === 'clipboard_read_text') return clipboardAnswer;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const snapshot = await new TauriEditorBackend().getCompareSource('buf-7', 'secondary');
    expect(payloads['editor_compare_source']).toEqual({ bufferId: 'buf-7', viewId: 'secondary' });
    // CRLF buffer, lines 2-3 selected: text keeps the file's line ending.
    expect(snapshot).toEqual({
      text: 'two\r\nthree\r\n',
      wholeDocument: false,
      start: { line: 2, column: 1 },
      end: { line: 4, column: 1 },
      startLine: 2,
      lineCount: 2,
      byteLen: 12,
      eol: 'crlf',
      mixedEolOnLoad: false,
      lineNumbersExact: true,
      singleRange: true,
      readOnly: false,
      revision: 0,
    });

    const clipboard = new TauriClipboardBackend();
    expect(await clipboard.readSystemText()).toEqual({
      kind: 'text',
      text: 'two\r\n3\r\n',
      byteLen: 8,
      lineCount: 2,
      eol: 'crlf',
    });
    expect(Object.keys(payloads['clipboard_read_text'] ?? {})).toEqual([]);
    clipboardAnswer = empty;
    expect(await clipboard.readSystemText()).toEqual({ kind: 'empty' });
  });

  it('41. Prompt 037: editor_apply_compare_result sends expected payload and deserializes real Rust fixture', async () => {
    const applyResult = RUST_IPC_CONTRACT_FIXTURES.editor.compare
      .applyResult satisfies CompareApplyResult;
    const payloads: Record<string, Record<string, unknown> | undefined> = {};
    mockTauri((cmd, args) => {
      payloads[cmd] = args;
      if (cmd === 'editor_apply_compare_result') return applyResult;
      throw new Error(`Unexpected command: ${cmd}`);
    });

    const res = await new TauriEditorBackend().applyCompareResult(
      'buf-7',
      { line: 2, column: 1 },
      { line: 4, column: 1 },
      'two\n3\n',
      0,
      'secondary',
    );
    expect(payloads['editor_apply_compare_result']).toEqual({
      bufferId: 'buf-7',
      viewId: 'secondary',
      start: { line: 2, column: 1 },
      end: { line: 4, column: 1 },
      text: 'two\n3\n',
      expectedRevision: 0,
      window: {
        firstLine: 1,
        visibleRows: 60,
        firstCol: 0,
        visibleCols: 240,
        viewId: 'secondary',
      },
    });
    expect(res.changed).toBe(true);
    expect(res.revision).toBe(1);
    expect(res.end).toEqual({ line: 4, column: 1 });
    expect(res.eol).toBe('crlf');
    expect(res.lineCount).toBe(2);
    expect(res.byteLen).toBe(8);
    expect(res.frame.dirty).toBe(true);
    expect(res.frame.documentRevision).toBe(1);
    expect(res.frame.lines.map((l) => l.text)).toEqual(['one', 'two', '3', '']);
  });
});
