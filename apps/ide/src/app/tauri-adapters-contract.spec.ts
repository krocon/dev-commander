import { DEFAULT_DIFF_OPTIONS } from '@dev-commander/file-compare/backend';
import {
  DEFAULT_APPEARANCE_PREFERENCES,
  DEFAULT_WORKSPACE_LAYOUT,
  KeymapConfig,
} from '@dev-commander/ui-kit';
import { createTauriAppearancePersistence } from '@dev-commander/tauri-adapters/appearance';
import { TauriDiffBackend, createDiffBackend } from '@dev-commander/tauri-adapters/diff';
import { TauriEditorBackend, createEditorBackend } from '@dev-commander/tauri-adapters/editor';
import { TauriGitBackend, createGitBackend } from '@dev-commander/tauri-adapters/git';
import { TauriShellBackend, createShellBackend } from '@dev-commander/tauri-adapters/shell';
import { StandaloneDesktopBridge } from '@dev-commander/tauri-adapters/standalone';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import {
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
  TauriRemoteK8sBackend,
  TauriSecurityCenterBackend,
  TauriTestBackend,
  TauriWebStudioBackend,
  TauriWorkbenchServicesBackend,
  TauriWorkspaceBackend,
  TauriWorkspacePackagesBackend,
  TauriWorkspaceSearchBackend,
  createAiAgentBackend,
  createAiBackend,
  createArchitectureBackend,
  createCodeAnalysisBackend,
  createCollabBackend,
  createDatabaseBackend,
  createDebugBackend,
  createDockerBackend,
  createExtensionsBackend,
  createHttpClientBackend,
  createLspBackend,
  createMarketplaceBackend,
  createProductivityBackend,
  createProfilerBackend,
  createRemoteK8sBackend,
  createSecurityCenterBackend,
  createTestBackend,
  createWebStudioBackend,
  createWorkbenchServicesBackend,
  createWorkspaceBackend,
  createWorkspacePackagesBackend,
  createWorkspaceSearchBackend,
} from './core/backend/tauri-domain-backends';

interface TauriInternalsMock {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void) => number;
  unregisterCallback: (id: number) => void;
  metadata?: {
    currentWindow: { label: string };
    currentWebview: { label: string; windowLabel: string };
  };
}

interface TauriEventPluginInternalsMock {
  unregisterListener: (event: string, eventId: number) => void;
}

describe('Prompt 060: Full Tauri Adapter IPC Contract & Error Propagation Suite', () => {
  const originalInternals = (globalThis as unknown as { __TAURI_INTERNALS__?: TauriInternalsMock })
    .__TAURI_INTERNALS__;
  const originalEventInternals = (
    globalThis as unknown as { __TAURI_EVENT_PLUGIN_INTERNALS__?: TauriEventPluginInternalsMock }
  ).__TAURI_EVENT_PLUGIN_INTERNALS__;
  const originalIsTauri = (globalThis as unknown as { isTauri?: unknown }).isTauri;

  afterEach(() => {
    const g = globalThis as unknown as {
      __TAURI_INTERNALS__?: TauriInternalsMock;
      __TAURI_EVENT_PLUGIN_INTERNALS__?: TauriEventPluginInternalsMock;
      isTauri?: unknown;
    };
    if (originalInternals === undefined) {
      delete g.__TAURI_INTERNALS__;
    } else {
      g.__TAURI_INTERNALS__ = originalInternals;
    }
    if (originalEventInternals === undefined) {
      delete g.__TAURI_EVENT_PLUGIN_INTERNALS__;
    } else {
      g.__TAURI_EVENT_PLUGIN_INTERNALS__ = originalEventInternals;
    }
    if (originalIsTauri === undefined) {
      delete g.isTauri;
    } else {
      g.isTauri = originalIsTauri;
    }
  });

  function installTauriMock(
    handler: (
      cmd: string,
      args: Record<string, unknown> | undefined,
      emitChannel: (id: number, payload: unknown) => void,
    ) => unknown,
  ): ReturnType<typeof vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>> {
    let nextCbId = 100;
    const callbacks = new Map<number, (payload: unknown) => void>();
    const emitChannel = (id: number, payload: unknown) => {
      callbacks.get(id)?.({ message: payload, index: 0 });
    };

    const invokeSpy = vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(
      async (cmd, args) => handler(cmd, args, emitChannel),
    );

    const g = globalThis as unknown as {
      __TAURI_INTERNALS__: TauriInternalsMock;
      __TAURI_EVENT_PLUGIN_INTERNALS__: TauriEventPluginInternalsMock;
      isTauri: boolean;
    };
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
    g.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: () => undefined,
    };

    return invokeSpy;
  }

  function clearTauriRuntime(): void {
    const g = globalThis as unknown as {
      __TAURI_INTERNALS__?: TauriInternalsMock;
      __TAURI_EVENT_PLUGIN_INTERNALS__?: TauriEventPluginInternalsMock;
      isTauri?: unknown;
    };
    delete g.__TAURI_INTERNALS__;
    delete g.__TAURI_EVENT_PLUGIN_INTERNALS__;
    delete g.isTauri;
  }

  it('selects live Tauri adapters in desktop mode and null/in-memory fallbacks in browser mode', () => {
    installTauriMock(() => ({}));

    expect(createEditorBackend()).toBeInstanceOf(TauriEditorBackend);
    expect(createDiffBackend()).toBeInstanceOf(TauriDiffBackend);
    expect(createGitBackend()).toBeInstanceOf(TauriGitBackend);
    expect(createShellBackend()).toBeInstanceOf(TauriShellBackend);
    expect(createWorkspaceBackend()).toBeInstanceOf(TauriWorkspaceBackend);
    expect(createWorkspaceSearchBackend()).toBeInstanceOf(TauriWorkspaceSearchBackend);
    expect(createWorkspacePackagesBackend()).toBeInstanceOf(TauriWorkspacePackagesBackend);
    expect(createDockerBackend()).toBeInstanceOf(TauriDockerBackend);
    expect(createLspBackend()).toBeInstanceOf(TauriLspBackend);
    expect(createDatabaseBackend()).toBeInstanceOf(TauriDatabaseBackend);
    expect(createAiBackend()).toBeInstanceOf(TauriAiBackend);
    expect(createAiAgentBackend()).toBeInstanceOf(TauriAiAgentBackend);
    expect(createDebugBackend()).toBeInstanceOf(TauriDebugBackend);
    expect(createTestBackend()).toBeInstanceOf(TauriTestBackend);
    expect(createHttpClientBackend()).toBeInstanceOf(TauriHttpClientBackend);
    expect(createExtensionsBackend()).toBeInstanceOf(TauriExtensionsBackend);
    expect(createSecurityCenterBackend()).toBeInstanceOf(TauriSecurityCenterBackend);
    expect(createCodeAnalysisBackend()).toBeInstanceOf(TauriCodeAnalysisBackend);
    expect(createArchitectureBackend()).toBeInstanceOf(TauriArchitectureBackend);
    expect(createProductivityBackend()).toBeInstanceOf(TauriProductivityBackend);
    expect(createWorkbenchServicesBackend()).toBeInstanceOf(TauriWorkbenchServicesBackend);
    expect(createWebStudioBackend()).toBeInstanceOf(TauriWebStudioBackend);
    expect(createProfilerBackend()).toBeInstanceOf(TauriProfilerBackend);
    expect(createMarketplaceBackend()).toBeInstanceOf(TauriMarketplaceBackend);
    expect(createRemoteK8sBackend()).toBeInstanceOf(TauriRemoteK8sBackend);
    expect(createCollabBackend()).toBeInstanceOf(TauriCollabBackend);

    clearTauriRuntime();

    expect(createEditorBackend()).not.toBeInstanceOf(TauriEditorBackend);
    expect(createDiffBackend()).not.toBeInstanceOf(TauriDiffBackend);
    expect(createGitBackend()).not.toBeInstanceOf(TauriGitBackend);
    expect(createShellBackend()).not.toBeInstanceOf(TauriShellBackend);
    expect(createAiAgentBackend()).toBeNull();
    expect(createSecurityCenterBackend()).toBeNull();
    expect(createCodeAnalysisBackend()).toBeNull();
    expect(createArchitectureBackend()).toBeNull();
    expect(createProductivityBackend()).toBeNull();
    expect(createWorkbenchServicesBackend()).toBeNull();
    expect(createWebStudioBackend()).toBeNull();
    expect(createProfilerBackend()).toBeNull();
    expect(createMarketplaceBackend()).toBeNull();
    expect(createRemoteK8sBackend()).toBeNull();
    expect(createCollabBackend()).toBeNull();
  });

  it('verifies IdeBackendApi, StandaloneDesktopBridge, and AppearancePersistence IPC contracts', async () => {
    const spy = installTauriMock((cmd) => {
      switch (cmd) {
        case 'get_app_info':
          return {
            name: 'Dev Commander',
            version: '0.1.0',
            os: 'macos',
            arch: 'aarch64',
            tauriVersion: '2.10.0',
          };
        case 'list_themes':
          return [{ id: 'islands-dark', name: 'Islands Dark' }];
        case 'detect_keymap_conflicts':
          return [];
        case 'read_text_file_safe':
          return {
            path: '/repo/large.log',
            content: 'preview',
            truncated: true,
            readOnly: true,
            isBinary: false,
            byteLen: 20_000_000,
            warning: 'File exceeds 16 MB; opened as read-only preview',
          };
        case 'load_appearance_settings':
        case 'save_appearance_settings':
          return DEFAULT_APPEARANCE_PREFERENCES;
        case 'load_workspace_layout':
        case 'save_workspace_layout':
          return DEFAULT_WORKSPACE_LAYOUT;
        case 'pick_file_dialog':
          return '/repo/README.md';
        case 'pick_folder_dialog':
          return '/repo';
        default:
          return null;
      }
    });

    const api = new IdeBackendApi();
    expect(api.isDesktop).toBe(true);
    const info = await api.getAppInfo();
    expect(info.name).toBe('Dev Commander');

    const themes = await api.listThemes();
    expect(themes).toHaveLength(1);

    const keymap: KeymapConfig = { activeProfile: 'webstorm-macos', overrides: {} };
    expect(await api.detectKeymapConflicts(keymap)).toEqual([]);

    const safeFile = await api.readTextFileSafe('/repo/large.log');
    expect(safeFile.truncated).toBe(true);
    expect(safeFile.readOnly).toBe(true);

    const persistence = createTauriAppearancePersistence();
    expect((await persistence.load())?.ideThemeId).toBe(DEFAULT_APPEARANCE_PREFERENCES.ideThemeId);
    await persistence.save(DEFAULT_APPEARANCE_PREFERENCES);

    const bridge = new StandaloneDesktopBridge();
    expect(await bridge.pickFile('Open')).toBe('/repo/README.md');
    expect(await bridge.pickFolder('Open Folder')).toBe('/repo');
    await bridge.setUnsavedChanges(true);

    expect(spy).toHaveBeenCalledWith('get_app_info', {}, undefined);
    expect(spy).toHaveBeenCalledWith('list_themes', {}, undefined);
    expect(spy).toHaveBeenCalledWith('detect_keymap_conflicts', { config: keymap }, undefined);
    expect(spy).toHaveBeenCalledWith('read_text_file_safe', { path: '/repo/large.log' }, undefined);
    expect(spy).toHaveBeenCalledWith('set_unsaved_changes_state', { dirty: true }, undefined);
  });

  it('verifies core workspace, search, packages, editor, diff, git, and shell adapters', async () => {
    const spy = installTauriMock((cmd) => {
      if (
        cmd === 'load_workspace_state' ||
        cmd === 'remove_recent_project' ||
        cmd === 'clear_recent_projects' ||
        cmd === 'prune_missing_recent_projects'
      ) {
        return {
          openProjects: [
            {
              id: 'p1',
              name: 'repo',
              rootPath: '/repo',
              monogram: 'RE',
              accentColor: '#2563eb',
              marks: {},
            },
          ],
          activeProjectId: 'p1',
          recentProjects: [],
        };
      }
      if (
        cmd === 'workspace_search' ||
        cmd === 'workspace_list_files' ||
        cmd === 'list_bookmarks'
      ) {
        return [];
      }
      if (cmd === 'scan_workspace_packages') {
        return {
          workspaceRoot: '/repo',
          packageManager: 'pnpm',
          manifests: [],
          scripts: [],
          dependencies: [],
        };
      }
      if (cmd === 'editor_list_buffers') return [];
      if (cmd === 'diff_compute')
        return { hunks: [], stats: { added: 0, deleted: 0, modified: 0 } };
      if (cmd === 'git_status') {
        return {
          branch: 'main',
          ahead: 0,
          behind: 0,
          staged: [],
          unstaged: [],
          untracked: [],
          conflicted: [],
        };
      }
      if (cmd === 'detect_shell_profiles') return [];
      return null;
    });

    const workspace = new TauriWorkspaceBackend();
    const state = await workspace.loadWorkspaceState();
    expect(state.activeProjectId).toBe('p1');
    await workspace.removeRecentProject('p1');
    await workspace.pruneMissingRecentProjects();
    await workspace.clearRecentProjects();
    await workspace.createFile('/repo/a.ts', 'export const a = 1;');

    const search = new TauriWorkspaceSearchBackend();
    await search.searchWorkspace('/repo', {
      query: 'hello',
      regex: false,
      caseSensitive: false,
      wholeWord: false,
      fileMasks: [],
      scope: { kind: 'project' },
      maxResults: 50,
    });

    const packages = new TauriWorkspacePackagesBackend();
    await packages.scanWorkspacePackages('/repo');

    const editor = new TauriEditorBackend();
    await editor.listBuffers();

    const diff = new TauriDiffBackend();
    await diff.computeDiff('a\n', 'b\n', DEFAULT_DIFF_OPTIONS);

    const git = new TauriGitBackend();
    await git.getStatus('/repo');

    const shell = new TauriShellBackend();
    await shell.detectProfiles();

    expect(spy).toHaveBeenCalledWith('load_workspace_state', {}, undefined);
    expect(spy).toHaveBeenCalledWith('remove_recent_project', { projectId: 'p1' }, undefined);
    expect(spy).toHaveBeenCalledWith('prune_missing_recent_projects', {}, undefined);
    expect(spy).toHaveBeenCalledWith('clear_recent_projects', {}, undefined);
    expect(spy).toHaveBeenCalledWith(
      'create_fs_entry',
      { path: '/repo/a.ts', isDir: false },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'write_text_file',
      { path: '/repo/a.ts', content: 'export const a = 1;' },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'workspace_search',
      expect.objectContaining({ root: '/repo' }),
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'workspace_scan_packages',
      { workspaceRoot: '/repo' },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith('editor_list_buffers', {}, undefined);
    expect(spy).toHaveBeenCalledWith(
      'diff_compute',
      expect.objectContaining({ left: 'a\n' }),
      undefined,
    );
    expect(spy).toHaveBeenCalledWith('git_status', { repoPath: '/repo' }, undefined);
    expect(spy).toHaveBeenCalledWith(
      'detect_shell_profiles',
      expect.objectContaining({ workspaceRoot: null }),
      undefined,
    );
  });

  it('verifies Wave-4 live domain adapters (LSP, SQL, Docker, AI, AI Agent, Debug, Test, HTTP, Extensions)', async () => {
    const spy = installTauriMock((cmd) => {
      switch (cmd) {
        case 'lsp_detect_servers':
        case 'lsp_document_symbol':
        case 'lsp_workspace_symbol':
        case 'lsp_call_hierarchy':
        case 'lsp_type_hierarchy':
        case 'sql_split_statements':
        case 'docker_list_containers':
        case 'ai_list_providers':
        case 'debug_detect_adapters':
        case 'debug_step_in_targets':
        case 'debug_goto_targets':
        case 'http_list_environments':
        case 'ext_discover_extensions':
          return [];
        case 'lsp_linked_editing_range':
        case 'debug_data_breakpoint_info':
          return { ranges: [] };
        case 'lsp_completion':
          return {
            isIncomplete: false,
            items: [{ label: 'map', kind: 'method', additionalTextEdits: [] }],
          };
        case 'lsp_completion_resolve':
          return {
            label: 'map',
            kind: 'method',
            documentation: 'Resolved docs',
            additionalTextEdits: [],
          };
        case 'lsp_server_capabilities':
          return {
            completionTriggerCharacters: ['.'],
            completionCommitCharacters: ['('],
            completionResolveProvider: true,
            signatureHelpTriggerCharacters: ['('],
            signatureHelpRetriggerCharacters: [','],
            incrementalSync: true,
          };
        case 'editor_rank_completions':
          return [
            {
              candidate: { label: 'map' },
              score: 120,
              matchIndices: [0, 1, 2],
              matched: true,
            },
          ];
        case 'editor_record_completion_selection':
          return null;
        case 'sql_export_result_dialect':
          return 'INSERT INTO t VALUES (1);';
        case 'docker_stream_logs':
          return 'stream-1';
        case 'ai_generate_docs_live':
          return '/// Docs';
        case 'test_run_suite':
          return {
            summary: {
              runId: 'run-1',
              framework: 'vitest',
              total: 1,
              passed: 1,
              failed: 0,
              skipped: 0,
              durationMs: 12,
            },
            results: [],
            coverage: null,
            outputLines: [],
          };
        case 'http_execute_request':
          return {
            status: 201,
            statusText: 'Created',
            headers: [],
            body: '{"ok":true}',
            durationMs: 14,
            sizeBytes: 11,
            contentType: 'application/json',
          };
        default:
          return null;
      }
    });

    const lsp = new TauriLspBackend();
    lsp.setWorkspaceRoot('/repo');
    await lsp.detectServers('/repo');
    await lsp.requestDocumentSymbols('file:///repo/a.ts');
    await lsp.requestWorkspaceSymbols('App');
    await lsp.requestCallHierarchy('file:///repo/a.ts', { line: 1, column: 1 });
    await lsp.requestTypeHierarchy('file:///repo/a.ts', { line: 1, column: 1 });
    await lsp.requestLinkedEditingRange('file:///repo/a.html', { line: 1, column: 2 });
    await lsp.requestImplementation('file:///repo/a.ts', { line: 1, column: 2 });
    await lsp.requestDocumentHighlights('file:///repo/a.ts', { line: 1, column: 2 });
    await lsp.requestFoldingRanges('file:///repo/a.ts');
    await lsp.requestSelectionRanges('file:///repo/a.ts', [{ line: 1, column: 2 }]);
    await lsp.requestDocumentLinks('file:///repo/a.ts');
    await lsp.pullDiagnostics('file:///repo/a.ts');
    await lsp.pullWorkspaceDiagnostics();
    await lsp.updateWorkspaceFolders(['/repo']);
    await lsp.setFormattingPriority('typescript', ['eslint', 'typeScript']);
    await lsp.previewWorkspaceEdit({ changes: {}, resourceOperations: [] }, 'Preview');
    await lsp.respondApplyEdit('edit-1', false, null, 'Cancelled');
    await lsp.requestCompletion(
      'file:///repo/a.ts',
      { line: 2, column: 6 },
      { triggerKind: 2, triggerCharacter: '.' },
    );
    await lsp.resolveCompletionItem('file:///repo/a.ts', {
      label: 'map',
      kind: 'method',
      additionalTextEdits: [],
    });
    await lsp.getServerCapabilities('file:///repo/a.ts');
    await lsp.rankCompletions('typeScript', 'map', [{ label: 'map' }], 'firstLetter', true);
    await lsp.recordCompletionSelection('typeScript', 'map');

    const db = new TauriDatabaseBackend();
    await db.splitStatements('SELECT 1; SELECT 2;', 'postgres');
    const sqlExport = await db.exportResultForDialect(
      {
        columns: ['id'],
        rows: [[{ type: 'integer', value: 1 }]],
        totalRowsReturned: 1,
        affectedRows: 0,
        elapsedMs: 1,
        truncated: false,
      },
      'users',
      'sqlInsert',
      'postgres',
    );
    expect(sqlExport).toContain('INSERT');

    const docker = new TauriDockerBackend();
    await docker.listContainers(true);
    await docker.streamContainerLogs('cid-1', 50, true, 'stream-1', () => undefined);

    const ai = new TauriAiBackend();
    await ai.listProviders();

    const aiAgent = new TauriAiAgentBackend();
    expect(
      await aiAgent.generateDocsLive({
        code: 'fn foo() {}',
        language: 'rust',
        symbolName: 'foo',
      }),
    ).toBe('/// Docs');

    const dbg = new TauriDebugBackend();
    await dbg.detectAdapters('/repo');
    await dbg.saveLaunchConfigs('/repo', { version: '0.2.0', configurations: [] });
    await dbg.setFunctionBreakpoints('s1', [{ name: 'main' }]);
    await dbg.dataBreakpointInfo('s1', 'count', 1, 2);
    await dbg.setDataBreakpoints('s1', [{ dataId: 'd1', accessType: 'write' }]);
    await dbg.stepInTargets('s1', 1);
    await dbg.gotoTargets('s1', '/repo/a.ts', 10);
    await dbg.gotoTarget('s1', 1, 7);

    const testBackend = new TauriTestBackend();
    const runSummary = await testBackend.runTests(
      {
        runId: 'run-1',
        workspaceRoot: '/repo',
        framework: 'vitest',
        scope: 'all',
        collectCoverage: false,
        watch: false,
      },
      () => undefined,
    );
    expect(runSummary.summary.passed).toBe(1);

    const http = new TauriHttpClientBackend();
    const resp = await http.executeRequest({
      id: 'req-1',
      name: 'Create item',
      title: 'Create item',
      method: 'POST',
      url: 'https://api.example.test/items',
      queryParams: [],
      headers: [],
      auth: {
        kind: 'none',
        bearerToken: '',
        username: '',
        password: '',
        apiKeyName: '',
        apiKeyValue: '',
        apiKeyIn: 'header',
      },
      bodyMode: 'json',
      body: '{"name":"x"}',
      graphqlVariables: '',
      assertions: [],
      noRedirect: false,
      timeoutMs: null,
    });
    expect(resp.status).toBe(201);

    const ext = new TauriExtensionsBackend();
    await ext.listExtensions();

    expect(spy).toHaveBeenCalledWith(
      'lsp_detect_servers',
      {
        workspaceRoot: '/repo',
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'lsp_completion',
      {
        uri: 'file:///repo/a.ts',
        position: { line: 2, column: 6 },
        context: { triggerKind: 2, triggerCharacter: '.' },
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'lsp_implementation',
      { uri: 'file:///repo/a.ts', position: { line: 1, column: 2 } },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'lsp_document_highlight',
      { uri: 'file:///repo/a.ts', position: { line: 1, column: 2 } },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith('lsp_folding_ranges', { uri: 'file:///repo/a.ts' }, undefined);
    expect(spy).toHaveBeenCalledWith(
      'lsp_selection_ranges',
      { uri: 'file:///repo/a.ts', positions: [{ line: 1, column: 2 }] },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith('lsp_document_links', { uri: 'file:///repo/a.ts' }, undefined);
    expect(spy).toHaveBeenCalledWith(
      'lsp_pull_diagnostics',
      { uri: 'file:///repo/a.ts' },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith('lsp_pull_workspace_diagnostics', {}, undefined);
    expect(spy).toHaveBeenCalledWith(
      'lsp_update_workspace_folders',
      { folders: ['/repo'] },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'lsp_set_formatting_priority',
      { languageId: 'typescript', order: ['eslint', 'typeScript'] },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'lsp_preview_workspace_edit',
      {
        workspaceRoot: '/repo',
        edit: { changes: {}, resourceOperations: [], orderedOperations: [] },
        label: 'Preview',
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'lsp_respond_apply_edit',
      {
        workspaceRoot: '/repo',
        editId: 'edit-1',
        approved: false,
        edit: null,
        failureReason: 'Cancelled',
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'lsp_completion_resolve',
      {
        uri: 'file:///repo/a.ts',
        item: {
          label: 'map',
          kind: 'method',
          additionalTextEdits: [],
        },
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'lsp_server_capabilities',
      {
        uri: 'file:///repo/a.ts',
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'editor_rank_completions',
      {
        language: 'typeScript',
        prefix: 'map',
        candidates: [{ label: 'map' }],
        caseSensitivity: 'firstLetter',
        filterNonMatching: true,
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'editor_record_completion_selection',
      {
        language: 'typeScript',
        symbol: 'map',
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'sql_split_statements',
      {
        sql: 'SELECT 1; SELECT 2;',
        dialect: 'postgres',
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'ai_generate_docs_live',
      expect.objectContaining({ symbolName: 'foo' }),
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'debug_save_launch_configs',
      {
        workspaceRoot: '/repo',
        configFile: { version: '0.2.0', configurations: [] },
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'debug_goto',
      {
        sessionId: 's1',
        threadId: 1,
        targetId: 7,
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith('http_execute_request', expect.any(Object), undefined);
    expect(spy).toHaveBeenCalledWith('ext_discover_extensions', expect.any(Object), undefined);
  });

  it('verifies Wave-4 platform adapters (Security, CodeAnalysis, Architecture, Productivity, Services, WebStudio, Profiler, Marketplace, Remote/K8s, Collab)', async () => {
    const spy = installTauriMock((cmd) => {
      switch (cmd) {
        case 'security_load_trust':
          return { trustedFolders: ['/repo'] };
        case 'index_stats':
          return {
            indexedFiles: 12,
            indexedSymbols: 100,
            dbSizeBytes: 4096,
            lastIndexedAtMs: 1,
            inProgress: false,
          };
        case 'arch_extract_workspace_graph':
          return { nodes: [], edges: [], cycles: [] };
        case 'core_list_scratches':
        case 'core_load_tasks':
        case 'marketplace_list_installed_locks':
        case 'k8s_list_port_forwards':
          return [];
        case 'devtools_cdp_snapshot':
          return { connected: true, domNodes: [], consoleEntries: [], networkEntries: [] };
        case 'profile_ide_self':
          return {
            editorFrames: { sampleCount: 0, avgMs: 0, p95Ms: 0, p99Ms: 0, maxMs: 0 },
            ipcCalls: [],
            memoryBytes: 0,
          };
        case 'marketplace_get_extension_details':
          return {
            listing: {
              id: 'rust-lang.rust-analyzer',
              name: 'rust-analyzer',
              publisher: 'rust-lang',
              verifiedPublisher: true,
              registry: 'Open VSX',
              categories: ['Languages'],
              description: 'Rust LSP',
              readmeMarkdown: '# rust-analyzer',
              changelogMarkdown: '',
              version: '0.4.0',
              availableVersions: ['0.4.0'],
              downloads: 1000,
              rating: 4.9,
              updatedAt: '2026-01-01',
              engineRequirement: '>=0.1.0',
              sha256: 'abc',
              permissions: [],
            },
            license: 'MIT',
          };
        case 'k8s_get_resource_yaml_live':
          return 'apiVersion: v1\nkind: Pod\n';
        case 'collab_set_terminal_write':
          return {
            id: 'guest-2',
            name: 'GuestB',
            role: 'readWrite',
            colorToken: '--dc-collab-2',
            fingerprint: 'fp-guest',
            siteId: 2,
            permissions: {
              canEditFiles: true,
              canRunTerminal: true,
              canControlDebugger: false,
            },
          };
        default:
          return null;
      }
    });

    const security = new TauriSecurityCenterBackend();
    expect((await security.loadTrust()).trustedFolders).toEqual(['/repo']);

    const analysis = new TauriCodeAnalysisBackend();
    expect((await analysis.getIndexStats('/repo')).indexedFiles).toBe(12);

    const arch = new TauriArchitectureBackend();
    await arch.extractGraph('/repo', 'workspace');

    const prod = new TauriProductivityBackend();
    await prod.listScratches();

    const services = new TauriWorkbenchServicesBackend();
    await services.loadTasks('/repo');

    const webStudio = new TauriWebStudioBackend();
    await webStudio.getCdpSnapshot();

    const profiler = new TauriProfilerBackend();
    await profiler.getIdeSelfProfile();
    await profiler.recordIpcMetric('editor_get_frame', 1.4);

    const marketplace = new TauriMarketplaceBackend();
    await marketplace.listInstalledLocks();
    const extDetails = await marketplace.getExtensionDetails('rust-lang', 'rust-analyzer');
    expect(extDetails?.id).toBe('rust-lang.rust-analyzer');

    const remoteK8s = new TauriRemoteK8sBackend();
    expect(await remoteK8s.getResourceYaml('dev', 'default', 'pod', 'api-0')).toContain(
      'kind: Pod',
    );
    expect(await remoteK8s.listPortForwards()).toEqual([]);

    const collab = new TauriCollabBackend();
    expect('sendOps' in collab).toBe(false);
    await collab.listNetworkInterfaces();
    await collab.shareTerminal('term-1', 'zsh', true);
    await collab.setTerminalWrite('guest-2', true, 'term-1');

    expect(spy).toHaveBeenCalledWith('security_load_trust', {}, undefined);
    expect(spy).toHaveBeenCalledWith('index_stats', { workspaceRoot: '/repo' }, undefined);
    expect(spy).toHaveBeenCalledWith(
      'arch_extract_workspace_graph',
      { workspaceRoot: '/repo' },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith('core_list_scratches', {}, undefined);
    expect(spy).toHaveBeenCalledWith('core_load_tasks', { workspaceRoot: '/repo' }, undefined);
    expect(spy).toHaveBeenCalledWith('devtools_cdp_snapshot', {}, undefined);
    expect(spy).toHaveBeenCalledWith(
      'profile_record_ipc_metric',
      {
        command: 'editor_get_frame',
        durationMs: 1.4,
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'marketplace_get_extension_details',
      {
        namespace: 'rust-lang',
        name: 'rust-analyzer',
        version: null,
        baseUrl: null,
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'collab_set_terminal_write',
      { participantId: 'guest-2', canWrite: true, terminalId: 'term-1' },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith(
      'k8s_get_resource_yaml_live',
      {
        kind: 'pod',
        name: 'api-0',
        namespace: 'default',
        context: 'dev',
      },
      undefined,
    );
    expect(spy).toHaveBeenCalledWith('k8s_list_port_forwards', {}, undefined);
    expect(spy).toHaveBeenCalledWith('collab_list_network_interfaces', {}, undefined);
    expect(spy).toHaveBeenCalledWith(
      'collab_share_terminal',
      {
        terminalId: 'term-1',
        title: 'zsh',
        shared: true,
      },
      undefined,
    );
  });

  it('propagates backend IPC errors honestly without masking as fake 200 OK or demo data', async () => {
    installTauriMock((cmd) => {
      throw { code: 'IoError', message: `Backend failed for ${cmd}` };
    });

    const http = new TauriHttpClientBackend();
    const httpErrResp = await http.executeRequest({
      id: 'req-fail',
      name: 'Fail',
      title: 'Fail',
      method: 'GET',
      url: 'http://127.0.0.1:1/unreachable',
      queryParams: [],
      headers: [],
      auth: {
        kind: 'none',
        bearerToken: '',
        username: '',
        password: '',
        apiKeyName: '',
        apiKeyValue: '',
        apiKeyIn: 'header',
      },
      bodyMode: 'none',
      body: '',
      graphqlVariables: '',
      assertions: [],
      noRedirect: false,
      timeoutMs: null,
    });
    expect(httpErrResp.status).toBe(0);
    expect(httpErrResp.statusText).toBe('Request Failed');
    expect(httpErrResp.body).toContain('Backend failed for http_execute_request');
    expect(httpErrResp.body).not.toContain('[object Object]');

    const db = new TauriDatabaseBackend();
    await expect(
      db.testConnection({
        id: 'conn-1',
        name: 'Local PG',
        dialect: 'postgres',
        pathOrHost: '127.0.0.1',
        port: 5432,
        database: 'app',
        username: 'dev',
        readOnly: false,
      }),
    ).rejects.toMatchObject({ message: expect.stringContaining('sql_test_connection') });

    const docker = new TauriDockerBackend();
    expect(await docker.listContainers(true)).toEqual([]);
    await expect(docker.performContainerAction('cid-1', 'start')).rejects.toMatchObject({
      message: expect.stringContaining('docker_container_action'),
    });

    const marketplace = new TauriMarketplaceBackend();
    await expect(marketplace.searchLive('rust', 'All', 'downloads')).rejects.toMatchObject({
      message: expect.stringContaining('marketplace_search_live'),
    });

    const remoteK8s = new TauriRemoteK8sBackend();
    await expect(remoteK8s.listSshHosts()).rejects.toMatchObject({
      message: expect.stringContaining('remote_list_ssh_hosts'),
    });

    const collab = new TauriCollabBackend();
    await expect(
      collab.startHost(
        { hostName: 'Alice', mode: 'localhost', ignorePatterns: ['.env'] },
        () => undefined,
      ),
    ).rejects.toMatchObject({
      message: expect.stringContaining('collab_host_start'),
    });

    const security = new TauriSecurityCenterBackend();
    await expect(security.runDependencyAudit('/repo')).rejects.toMatchObject({
      message: expect.stringContaining('security_run_dependency_audit'),
    });

    const aiAgent = new TauriAiAgentBackend();
    await expect(
      aiAgent.generateDocsLive({ code: 'x', language: 'ts', symbolName: 'x' }),
    ).rejects.toMatchObject({
      message: expect.stringContaining('ai_generate_docs_live'),
    });
  });

  it('delivers real-time streaming payloads over Tauri IPC Channels across Docker, Test, Indexer, and Collab', async () => {
    installTauriMock((cmd, args, emitChannel) => {
      const channelArg = (args?.['onEvent'] ?? args?.['onProgress']) as
        { readonly id?: number } | undefined;
      if (cmd === 'docker_stream_logs' && channelArg?.id !== undefined) {
        emitChannel(channelArg.id, {
          kind: 'log',
          streamId: 'stream-1',
          line: 'Server listening on :8080',
        });
        return undefined;
      }
      if (cmd === 'index_start_background' && channelArg?.id !== undefined) {
        emitChannel(channelArg.id, {
          phase: 'indexing',
          processedFiles: 42,
          totalFiles: 100,
          currentFile: 'src/main.rs',
        });
        return 'job-42';
      }
      if (cmd === 'collab_host_start' && channelArg?.id !== undefined) {
        emitChannel(channelArg.id, {
          event: 'chat',
          message: {
            id: 'c1',
            senderId: 'host',
            senderName: 'Alice',
            text: 'Welcome!',
            codeRef: null,
            timestampMs: 1,
          },
        });
        return {
          mode: 'localhost',
          endpointUrl: 'ws://127.0.0.1:49200',
          roomId: 'sess-1',
          inviteLink:
            'dc-collab://join?mode=direct&ep=ws%3A%2F%2F127.0.0.1%3A49200&room=sess-1#t=tok&k=key',
          tlsFingerprint: null,
          sharedFiles: [],
          snapshot: {
            sessionId: 'sess-1',
            inviteToken: 'tok',
            active: true,
            participants: [],
            pendingRequests: [],
            presences: [],
            chat: [],
          },
        };
      }
      return null;
    });

    const dockerLogs: unknown[] = [];
    const docker = new TauriDockerBackend();
    await docker.streamContainerLogs('cid-1', 20, true, 'stream-1', (ev) => dockerLogs.push(ev));
    expect(dockerLogs).toHaveLength(1);

    const indexProgress: { processedFiles: number; currentPath: string | null }[] = [];
    const analysis = new TauriCodeAnalysisBackend();
    const jobId = await analysis.startBackgroundIndex('/repo', (ev) =>
      indexProgress.push({
        processedFiles: ev.processedFiles,
        currentPath: ev.currentPath ?? null,
      }),
    );
    expect(jobId).toBe('job-42');
    expect(indexProgress).toEqual([{ processedFiles: 42, currentPath: 'src/main.rs' }]);

    const collabEvents: string[] = [];
    const collab = new TauriCollabBackend();
    const started = await collab.startHost(
      { hostName: 'Alice', mode: 'localhost', ignorePatterns: ['.env'] },
      (ev) => collabEvents.push(ev.event),
    );
    expect(started.endpointUrl).toBe('ws://127.0.0.1:49200');
    expect(collabEvents).toContain('chat');
  });
});
