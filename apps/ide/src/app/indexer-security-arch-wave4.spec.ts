import { TestBed } from '@angular/core/testing';
import {
  ARCHITECTURE_BACKEND_API,
  ArchitectureGraphService,
  CODE_ANALYSIS_BACKEND_API,
  CodeAnalysisService,
  PRODUCTIVITY_BACKEND_API,
  ProductivityService,
  SECURITY_CENTER_BACKEND_API,
  SecurityCenterService,
  WORKBENCH_SERVICES_BACKEND_API,
  WorkbenchServicesStore,
} from '@dev-commander/ide-workbench';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  TauriArchitectureBackend,
  TauriCodeAnalysisBackend,
  TauriProductivityBackend,
  TauriSecurityCenterBackend,
  TauriWorkbenchServicesBackend,
} from './core/backend/tauri-domain-backends';

interface MockTauriInternals {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void) => number;
  unregisterCallback: (id: number) => void;
}

describe('Prompt 056: Wave-4 Real Indexer, Security, Architecture, Productivity & Services IPC', () => {
  const globalRecord = globalThis as unknown as {
    __TAURI_INTERNALS__?: MockTauriInternals;
  };
  let prevInternals: MockTauriInternals | undefined;
  let invokedCommands: { readonly cmd: string; readonly args?: Record<string, unknown> }[];
  let callbacks: Map<number, (payload: unknown) => void>;
  let nextCbId: number;

  beforeEach(() => {
    prevInternals = globalRecord.__TAURI_INTERNALS__;
    invokedCommands = [];
    callbacks = new Map<number, (payload: unknown) => void>();
    nextCbId = 1;

    globalRecord.__TAURI_INTERNALS__ = {
      transformCallback: (cb) => {
        const id = nextCbId++;
        callbacks.set(id, cb);
        return id;
      },
      unregisterCallback: (id) => {
        callbacks.delete(id);
      },
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        invokedCommands.push({ cmd, args });
        switch (cmd) {
          // Security Center
          case 'security_load_trust':
            return { trustedFolders: ['/real/project'], restrictedFolders: [], trustAll: false };
          case 'security_trust_folder':
            return {
              trustedFolders: ['/real/project', String(args?.['folderPath'] ?? '')],
              restrictedFolders: [],
              trustAll: false,
            };
          case 'security_revoke_trust':
            return {
              trustedFolders: [],
              restrictedFolders: [String(args?.['folderPath'] ?? '')],
              trustAll: false,
            };
          case 'security_scan_workspace_secrets':
            return [
              {
                filePath: 'src/secrets.ts',
                line: 9,
                column: 12,
                ruleId: 'aws-access-key',
                description: 'AWS Access Key ID',
                severity: 'critical',
                redactedPreview: 'AKIA...[REDACTED]',
              },
            ];
          case 'security_run_dependency_audit':
            return {
              vulnerabilities: [
                {
                  packageName: 'real-dep',
                  installedVersion: '1.0.0',
                  advisoryId: 'GHSA-real-1234',
                  title: 'Real audit finding',
                  severity: 'high',
                  fixedVersion: '1.0.1',
                  source: 'pnpm audit',
                  license: 'MIT',
                },
              ],
              toolsExecuted: ['pnpm audit'],
              warnings: [],
              offlineOrUnavailable: false,
            };
          case 'diagnostics_list_processes':
            return [
              {
                pid: 9911,
                name: 'rust-analyzer',
                subsystem: 'lsp',
                cpuPercent: 4.5,
                rssKb: 131072,
                uptimeSecs: 420,
                command: 'rust-analyzer --stdio',
              },
            ];
          case 'security_list_logs':
            return [
              {
                timestampMs: 1_765_000_000_000,
                level: 'warn',
                subsystem: 'lsp',
                message: 'Real rotated log entry',
              },
            ];
          case 'recovery_list_buffers':
            return [];
          case 'recovery_list_backups':
            return [];
          case 'workspace_discover_env_files':
            return [
              {
                name: 'Default (.env)',
                sourceFile: '.env',
                entries: [{ key: 'API_TOKEN', value: 'secret-val', isSecret: true }],
              },
            ];
          case 'workspace_discover_build_systems':
            return [
              {
                id: 'just-1',
                name: 'check',
                system: 'just',
                command: 'just',
                args: ['check'],
                sourceFile: 'justfile',
                line: 3,
                description: 'Run full check',
              },
            ];

          // Code Analysis & Background Indexer
          case 'index_start_background': {
            const ch = args?.['onProgress'] as { id?: number } | undefined;
            const cb = ch?.id ? callbacks.get(ch.id) : undefined;
            if (cb) {
              cb({
                index: 0,
                message: {
                  phase: 'watching',
                  processedFiles: 42,
                  totalFiles: 42,
                  currentFile: 'src/main.rs',
                  elapsedMs: 12,
                },
              });
            }
            return '/real/project';
          }
          case 'index_cancel_background':
            return true;
          case 'index_stats':
          case 'index_workspace_summary':
            return {
              indexedFiles: 42,
              skippedFiles: 0,
              removedFiles: 0,
              totalSymbols: 318,
              totalImports: 95,
              totalCssVariables: 12,
              elapsedMs: 15,
              dbSizeBytes: 2 * 1024 * 1024,
            };
          case 'index_invalidate_caches':
            return {
              indexedFiles: 0,
              skippedFiles: 0,
              removedFiles: 0,
              totalSymbols: 0,
              totalImports: 0,
              totalCssVariables: 0,
              elapsedMs: 1,
              dbSizeBytes: 0,
            };
          case 'index_search_symbols':
            return [
              {
                relPath: 'crates/dc-core/src/store.rs',
                name: 'WorkspaceFileStore',
                kind: 'struct',
                signature: 'pub struct WorkspaceFileStore',
                line: 14,
                column: 1,
                exported: true,
                score: 92.0,
              },
            ];
          case 'analysis_workspace_metrics':
            return [
              {
                relPath: 'src/engine.ts',
                language: 'typescript',
                totalLines: 80,
                sloc: 60,
                maxCyclomatic: 6,
                maxCognitive: 9,
                maintainabilityIndex: 74,
                functions: [
                  {
                    name: 'runEngine',
                    startLine: 10,
                    lineCount: 25,
                    paramCount: 2,
                    maxNesting: 2,
                    cyclomaticComplexity: 6,
                    cognitiveComplexity: 9,
                  },
                ],
              },
            ];
          case 'analysis_code_clones':
            return [];
          case 'analysis_dead_code':
            return [
              {
                kind: 'unusedExport',
                relPath: 'src/old.ts',
                symbol: 'staleHelper',
                line: 4,
                message: 'Unused export staleHelper',
                confidence: 0.9,
              },
            ];

          // Architecture Graph
          case 'arch_extract_workspace_graph':
            return {
              level: 'workspace',
              workspaceRoot: '/real/project',
              nodes: [
                {
                  id: 'crate:dc-core',
                  label: 'dc-core',
                  kind: 'crate',
                  group: 'crates',
                  filePath: 'crates/dc-core/Cargo.toml',
                  line: 1,
                  layer: 0,
                  fanIn: 1,
                  fanOut: 0,
                  instability: 0,
                  x: 100,
                  y: 100,
                },
                {
                  id: 'crate:dc-arch',
                  label: 'dc-arch',
                  kind: 'crate',
                  group: 'crates',
                  filePath: 'crates/dc-arch/Cargo.toml',
                  line: 1,
                  layer: 1,
                  fanIn: 0,
                  fanOut: 1,
                  instability: 1,
                  x: 200,
                  y: 100,
                },
              ],
              edges: [
                {
                  id: 'e1',
                  source: 'crate:dc-arch',
                  target: 'crate:dc-core',
                  kind: 'cargoDependency',
                  label: 'dep',
                  sourceFile: 'crates/dc-arch/Cargo.toml',
                  line: 12,
                  inCycle: false,
                  isViolation: false,
                },
              ],
              cycles: [],
              violations: [],
            };
          case 'arch_lockfile_graph':
            return {
              level: 'external',
              workspaceRoot: '/real/project',
              nodes: [
                {
                  id: 'cargo:syn@2.0.90',
                  label: 'syn@2.0.90',
                  kind: 'externalPackage',
                  group: 'cargo',
                  filePath: 'Cargo.lock',
                  line: 1,
                  layer: 0,
                  fanIn: 0,
                  fanOut: 0,
                  instability: 0,
                  x: 100,
                  y: 100,
                },
              ],
              edges: [],
              cycles: [],
              violations: [],
            };
          case 'arch_check_rules':
            return { rules: [], violations: [] };

          // Productivity
          case 'core_list_scratches':
            return [
              {
                name: 'notes.ts',
                path: '/cfg/scratches/notes.ts',
                language: 'typescript',
                byteLen: 18,
                modifiedMs: 1_765_000_000_000,
              },
            ];
          case 'core_read_scratch':
            return 'export const x = 1;';
          case 'core_scan_todos':
            return [
              {
                filePath: '/real/project/src/app.ts',
                line: 22,
                column: 3,
                tag: 'FIXME',
                text: 'Handle real edge case',
              },
            ];
          case 'core_workspace_structural_search':
            return [
              {
                filePath: 'src/app.ts',
                matchItem: {
                  line: 15,
                  startCol: 4,
                  matchedText: 'console.log(msg)',
                  replacementPreview: 'logger.debug(msg)',
                  captures: { ARG: 'msg' },
                },
              },
            ];
          case 'list_local_history':
            return [];
          case 'core_resolve_editorconfig':
            return { indentStyle: 'space', indentSize: 2 };

          // Services Panel
          case 'core_load_tasks':
            return [
              {
                id: 'task-build',
                label: 'Cargo Build',
                command: 'cargo',
                args: ['build'],
                group: 'build',
                isBackground: false,
                source: '.dev-commander/tasks.json',
              },
            ];
          case 'core_detect_listening_ports':
            return [
              {
                port: 8088,
                protocol: 'TCP',
                address: '127.0.0.1',
                pid: 4444,
                processName: 'dc-server',
                url: 'http://127.0.0.1:8088',
              },
            ];
          case 'core_load_profiles':
            return {
              activeProfileId: 'default',
              activeLayoutId: 'default',
              profiles: [],
              layouts: [],
            };
          case 'core_save_profiles':
            return args?.['state'];

          default:
            throw new Error(`Unexpected Tauri command in Wave-4 spec: ${cmd}`);
        }
      },
    };
  });

  afterEach(() => {
    globalRecord.__TAURI_INTERNALS__ = prevInternals;
    TestBed.resetTestingModule();
  });

  it('hydrates SecurityCenterService with zero INITIAL_* demo rows and real Tauri IPC data', async () => {
    TestBed.configureTestingModule({
      providers: [
        {
          provide: SECURITY_CENTER_BACKEND_API,
          useFactory: () => new TauriSecurityCenterBackend(),
        },
      ],
    });
    const service = TestBed.inject(SecurityCenterService);

    // Desktop mode starts completely clean (zero fake PIDs/CVEs/secrets/buffers).
    expect(service.isDesktopBacked).toBe(true);
    expect(service.processes()).toEqual([]);
    expect(service.vulnerabilities()).toEqual([]);
    expect(service.secretAlerts()).toEqual([]);
    expect(service.recoverableBuffers()).toEqual([]);

    await service.hydrateWorkspace('/real/project');
    // Let background secret scan & audit promises settle.
    await new Promise((r) => setTimeout(r, 10));

    expect(service.hasLiveTelemetry()).toBe(true);
    expect(service.processes().map((p) => p.name)).toEqual(['rust-analyzer']);
    expect(service.vulnerabilities().map((v) => v.advisoryId)).toEqual(['GHSA-real-1234']);
    expect(service.secretAlerts().length).toBe(1);
    expect(service.buildTargets().map((b) => b.name)).toEqual(['check']);
    expect(service.envVars().map((e) => e.key)).toEqual(['API_TOKEN']);
    expect(invokedCommands.some((c) => c.cmd === 'security_run_dependency_audit')).toBe(true);
    expect(invokedCommands.some((c) => c.cmd === 'diagnostics_list_processes')).toBe(true);
  });

  it('hydrates CodeAnalysisService via live background indexer Channel without hardcoded 2412', async () => {
    TestBed.configureTestingModule({
      providers: [
        { provide: CODE_ANALYSIS_BACKEND_API, useFactory: () => new TauriCodeAnalysisBackend() },
      ],
    });
    const service = TestBed.inject(CodeAnalysisService);

    expect(service.indexedFiles()).toBe(0);
    expect(service.metrics()).toEqual([]);

    await service.hydrateWorkspace('/real/project');
    const hits = await service.searchWorkspaceSymbols('WFS', 20);

    expect(service.hasLiveIndex()).toBe(true);
    expect(service.indexedFiles()).toBe(42);
    expect(service.indexedSymbols()).toBe(318);
    expect(service.metrics().map((m) => m.symbolName)).toEqual(['runEngine']);
    expect(service.deadCodeItems().map((d) => d.symbolName)).toEqual(['staleHelper']);
    expect(hits.map((h) => h.name)).toEqual(['WorkspaceFileStore']);
    expect(invokedCommands.some((c) => c.cmd === 'index_start_background')).toBe(true);
    expect(invokedCommands.some((c) => c.cmd === 'index_search_symbols')).toBe(true);
  });

  it('hydrates ArchitectureGraphService from Rust dc-arch instead of static LEVEL_SEEDS', async () => {
    TestBed.configureTestingModule({
      providers: [
        { provide: ARCHITECTURE_BACKEND_API, useFactory: () => new TauriArchitectureBackend() },
      ],
    });
    const service = TestBed.inject(ArchitectureGraphService);

    expect(service.allNodes()).toEqual([]);
    await service.hydrateWorkspace('/real/project');

    expect(service.hasLiveGraph()).toBe(true);
    expect(service.allNodes().map((n) => n.id)).toEqual(['crate:dc-core', 'crate:dc-arch']);
    expect(service.allEdges().length).toBe(1);

    // Switching level triggers Rust lockfile graph extraction on desktop.
    service.setLevel('externalDeps');
    await new Promise((r) => setTimeout(r, 10));
    expect(service.allNodes().map((n) => n.id)).toEqual(['cargo:syn@2.0.90']);
    expect(invokedCommands.some((c) => c.cmd === 'arch_lockfile_graph')).toBe(true);
  });

  it('hydrates ProductivityService and WorkbenchServicesStore with real Rust IPC', async () => {
    TestBed.configureTestingModule({
      providers: [
        { provide: PRODUCTIVITY_BACKEND_API, useFactory: () => new TauriProductivityBackend() },
        {
          provide: WORKBENCH_SERVICES_BACKEND_API,
          useFactory: () => new TauriWorkbenchServicesBackend(),
        },
      ],
    });
    const productivity = TestBed.inject(ProductivityService);
    const servicesStore = TestBed.inject(WorkbenchServicesStore);

    expect(productivity.scratches()).toEqual([]);
    expect(productivity.todos()).toEqual([]);
    expect(servicesStore.tasks()).toEqual([]);
    expect(servicesStore.ports()).toEqual([]);

    await productivity.hydrateWorkspace('/real/project');
    const ssrHits = await productivity.runWorkspaceStructuralSearch(
      'console.log($ARG$)',
      'logger.debug($ARG$)',
    );
    await servicesStore.hydrateWorkspace('/real/project');

    expect(productivity.scratches().map((s) => s.name)).toEqual(['notes.ts']);
    expect(productivity.scratches()[0]?.content).toBe('export const x = 1;');
    expect(productivity.todos().map((t) => t.tag)).toEqual(['FIXME']);
    expect(ssrHits.length).toBe(1);
    expect(servicesStore.tasks().map((t) => t.label)).toEqual(['Cargo Build']);
    expect(servicesStore.ports().map((p) => p.port)).toEqual([8088]);
    expect(invokedCommands.some((c) => c.cmd === 'core_detect_listening_ports')).toBe(true);
    expect(invokedCommands.some((c) => c.cmd === 'core_scan_todos')).toBe(true);
  });
});
