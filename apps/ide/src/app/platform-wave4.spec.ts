import { TestBed } from '@angular/core/testing';
import {
  COLLAB_BACKEND_API,
  CollabService,
  MARKETPLACE_BACKEND_API,
  MarketplaceService,
  REMOTE_K8S_BACKEND_API,
  RemoteWorkspaceService,
} from '@dev-commander/ide-workbench';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  TauriCollabBackend,
  TauriExtensionsBackend,
  TauriMarketplaceBackend,
  TauriRemoteK8sBackend,
} from './core/backend/tauri-domain-backends';

interface TauriInternalsMock {
  invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
  transformCallback: (cb: (payload: unknown) => void, once?: boolean) => number;
}

describe('Prompt 058: Real Marketplace, WASM Sandbox, Remote/K8s & Live Share IPC', () => {
  const originalTauri = (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'];
  let invokeSpy: ReturnType<
    typeof vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>
  >;
  let callbacks: Map<number, (payload: unknown) => void>;
  let nextCbId: number;

  beforeEach(() => {
    callbacks = new Map();
    nextCbId = 1;
    invokeSpy = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      switch (cmd) {
        case 'ext_discover_extensions':
          return [];
        case 'ext_set_enabled':
          return { schemaVersion: 1, activeProfileId: 'default' };
        case 'ext_preview_local_folder':
          return {
            manifest: {
              id: 'acme.demo',
              name: 'Demo',
              version: '1.0.0',
              publisher: 'acme',
              description: 'Demo',
              license: 'MIT',
              categories: ['Tools'],
              engines: { devCommander: '>=0.1.0' },
              permissions: [],
              contributes: {
                themes: [],
                iconThemes: [],
                keymaps: [],
                snippets: [],
                liveTemplates: [],
                languages: [],
                languageServers: [],
                mcpServers: [],
                commands: [],
                panels: [],
              },
            },
            source: 'localDev',
            enabled: true,
            issues: [],
            valid: true,
          };
        case 'ext_install_from_folder':
          return {
            manifest: { id: 'acme.demo', name: 'Demo', version: '1.0.0' },
            source: 'installed',
            enabled: true,
            issues: [],
            valid: true,
          };
        case 'ext_uninstall_extension':
          return true;
        case 'ext_preview_migration':
          return [
            {
              id: 'vscode-theme-1',
              sourceIde: 'vsCode',
              kind: 'vscodeTheme',
              label: 'One Dark',
              sourcePath: '/tmp/theme.json',
              itemCount: 1,
              selected: true,
              warnings: [],
            },
          ];
        case 'ext_run_migration':
          return {
            sourceDir: '/tmp/.vscode',
            previewItems: [],
            themes: [],
            snippets: [],
            keybindings: [],
            keybindingConflicts: [],
            launchConfigs: [],
            taskConfigs: [],
            warnings: [],
            errors: [],
          };
        case 'ext_import_vscode_theme':
          return {
            id: 'imported-dark',
            name: 'Imported Dark',
            mode: 'dark',
            uiTokens: {},
            editorTokens: {},
            syntaxTokens: {},
            allTokens: {},
            contrastChecks: [],
            wcagAaWarnings: [],
            unmappedKeys: [],
          };
        case 'ext_import_vscode_snippets':
        case 'ext_import_webstorm_templates':
          return [
            {
              id: 'snip-1',
              name: 'log',
              prefix: 'clg',
              language: 'typescript',
              body: ['console.log($0);'],
              description: 'Log',
              sourceIde: 'vsCode',
              reformat: true,
              placeholders: ['$0'],
            },
          ];
        case 'marketplace_search_live':
          return {
            items: [
              {
                id: 'rust-lang.rust-analyzer',
                name: 'rust-analyzer',
                publisher: 'rust-lang',
                verifiedPublisher: true,
                version: '0.4.2100',
                availableVersions: ['0.4.2100'],
                description: 'Rust LSP',
                readmeMarkdown: '# rust-analyzer',
                changelogMarkdown: '',
                categories: ['languages'],
                registry: 'openVsx',
                downloads: 1200000,
                rating: 4.9,
                updatedAt: '2026-12-01',
                engineRequirement: '>=0.1.0',
                sha256: 'a'.repeat(64),
                permissions: [],
              },
            ],
            totalCount: 1,
          };
        case 'marketplace_list_installed_locks':
          return [];
        case 'marketplace_install_vsix':
          return {
            lock: {
              id: 'rust-lang.rust-analyzer',
              version: '0.4.2100',
              pinned: false,
              sha256: 'a'.repeat(64),
              previousVersion: null,
              approvedPermissions: [],
            },
            installDir: '/tmp/marketplace/rust-lang.rust-analyzer/0.4.2100',
            extractedFiles: ['extension/package.json'],
            bytesDownloaded: 2048,
          };
        case 'marketplace_pin_package':
          return {
            id: 'rust-lang.rust-analyzer',
            version: '0.4.2100',
            pinned: true,
            sha256: 'a'.repeat(64),
            previousVersion: null,
            approvedPermissions: [],
          };
        case 'marketplace_uninstall_package':
          return {
            id: 'rust-lang.rust-analyzer',
            version: '0.4.2100',
            pinned: false,
            sha256: 'a'.repeat(64),
            previousVersion: null,
            approvedPermissions: [],
          };
        case 'marketplace_run_wasm_sandbox':
          return {
            extensionId: 'dev-commander.todo-lens-wasm',
            commands: [{ id: 'todoLens.scanWorkspace', title: 'Scan' }],
            statusBarItems: [{ id: 'todoLens.counter', text: 'WASM Ext: 3 TODOs' }],
            editorDecorations: [{ filePath: 'src/main.rs', line: 14, message: 'TODO' }],
            fuelConsumed: 185,
            memoryUsedBytes: 65536,
          };
        case 'marketplace_run_wasm_security_probe':
          return {
            extensionId: 'untrusted.fuelCutoff',
            ok: false,
            blockedReason: 'Sandbox fuel exhausted: consumed 50000 exceeding limit 50000',
            fuelConsumed: 50000,
            fuelLimit: 50000,
            durationMs: 3,
          };
        case 'remote_list_ssh_hosts_live':
          return [
            {
              alias: 'prod-arm',
              hostName: '10.9.0.4',
              user: 'ops',
              port: 2222,
              identityFile: '~/.ssh/id_ed25519',
              proxyJump: null,
              forwardAgent: true,
              localForwards: [],
              remoteForwards: [],
            },
          ];
        case 'remote_list_ssh_tunnels':
          return [];
        case 'remote_list_sftp_dir_live':
          return [
            {
              name: 'Cargo.toml',
              path: '/srv/Cargo.toml',
              isDir: false,
              sizeBytes: 1200,
              permissions: '-rw-r--r--',
              modifiedMs: 0,
            },
          ];
        case 'remote_discover_devcontainers':
          return [
            {
              name: 'Rust Dev',
              image: 'mcr.microsoft.com/devcontainers/rust:1',
              dockerComposeFile: [],
              workspaceFolder: '/workspaces/app',
              forwardPorts: [8080],
              postCreateCommand: 'cargo fetch',
              sourcePath: '.devcontainer/devcontainer.json',
            },
          ];
        case 'k8s_load_kubeconfig':
          return {
            currentContext: 'dev-cluster',
            contexts: [
              {
                name: 'dev-cluster',
                cluster: 'kind-dev',
                namespace: 'default',
                user: 'kind',
                isProduction: false,
              },
            ],
            clusters: [{ name: 'kind-dev', server: 'https://127.0.0.1:6443' }],
          };
        case 'k8s_list_namespaces_live':
          return ['default', 'kube-system'];
        case 'k8s_list_pods_live':
          return [
            {
              name: 'live-api-0',
              namespace: 'default',
              status: 'Running',
              ready: '1/1',
              restarts: 0,
              cpu: '12m',
              memory: '48Mi',
              age: '2h',
              node: 'kind-control-plane',
              containers: ['api'],
            },
          ];
        case 'k8s_list_workloads_live':
          return [];
        case 'k8s_list_services_live':
          return [];
        case 'k8s_list_secrets_live':
          return [
            {
              name: 'app-secret',
              namespace: 'default',
              secretType: 'Opaque',
              data: { API_KEY: '********' },
              masked: true,
              age: '2h',
            },
          ];
        case 'k8s_list_helm_releases_live':
          return [];
        case 'collab_host_start': {
          const cbId = Number(String(args?.['onEvent'] ?? '').replace('__CHANNEL__:', ''));
          const snap = {
            sessionId: 'collab-live-1',
            inviteToken: 'dc-live-csprng-9988',
            active: true,
            participants: [
              {
                id: 'host',
                siteId: 1,
                name: 'Alice',
                role: 'host',
                permissions: {
                  canEdit: true,
                  canRunTerminal: true,
                  canControlDebugger: true,
                },
                colorToken: '--dc-collab-1',
                fingerprint: 'fp-host-1',
              },
            ],
            pendingRequests: [],
            presences: [],
            chat: [],
          };
          if (callbacks.has(cbId)) {
            callbacks.get(cbId)?.({
              index: 0,
              message: {
                event: 'snapshot',
                snapshot: snap,
                sharedFiles: [],
                sharedTerminals: [],
                sharedAgents: [],
                localParticipantId: 'host',
              },
            });
          }
          return {
            mode: 'localhost',
            endpointUrl: 'ws://127.0.0.1:41234',
            roomId: 'collab-live-1',
            inviteLink:
              'dc-collab://join?mode=direct&ep=ws%3A%2F%2F127.0.0.1%3A41234&room=collab-live-1#t=dc-live-csprng-9988&k=testkey',
            tlsFingerprint: null,
            snapshot: snap,
            sharedFiles: [],
          };
        }
        case 'collab_host_stop':
        case 'collab_guest_leave':
        case 'collab_update_ignore_pattern':
          return undefined;
        case 'collab_send_chat':
          return {
            id: 'msg-1',
            senderId: 'host',
            senderName: 'Alice',
            text: String(args?.['text'] ?? ''),
            codeRef: args?.['codeRef'] ?? null,
            timestampMs: 1_733_400_000_000,
          };
        default:
          return undefined;
      }
    });

    const mockInternals: TauriInternalsMock = {
      invoke: (cmd, args) => invokeSpy(cmd, args),
      transformCallback: (cb) => {
        const id = nextCbId++;
        callbacks.set(id, cb);
        return id;
      },
    };
    (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'] = mockInternals;
  });

  afterEach(() => {
    if (originalTauri === undefined) {
      delete (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'];
    } else {
      (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'] = originalTauri;
    }
    TestBed.resetTestingModule();
  });

  it('wires all 10 TauriExtensionsBackend methods to native Rust commands', async () => {
    const ext = new TauriExtensionsBackend();
    await ext.listExtensions('default');
    await ext.setExtensionEnabled('acme.demo', false, 'default');
    await ext.reloadExtensions('default');
    const preview = await ext.previewLocalFolderInstall('/tmp/acme');
    expect(preview.valid).toBe(true);
    await ext.installFromFolder('/tmp/acme');
    await ext.uninstallExtension('acme.demo');
    const migPreview = await ext.previewMigrationFromFolder('/tmp/.vscode');
    expect(migPreview).toHaveLength(1);
    await ext.runMigrationFromFolder('/tmp/.vscode', ['vscode-theme-1']);
    const themeRep = await ext.previewMigrationFromText('vscodeTheme', '{}', 'Dark');
    expect(themeRep.themes).toHaveLength(1);
    const snipRep = await ext.previewMigrationFromText('vscodeSnippets', '{}');
    expect(snipRep.snippets).toHaveLength(1);
    const wsRep = await ext.previewMigrationFromText('webstormLiveTemplates', '<templateSet/>');
    expect(wsRep.snippets).toHaveLength(1);

    const called = invokeSpy.mock.calls.map((c) => c[0]);
    expect(called).toEqual(
      expect.arrayContaining([
        'ext_discover_extensions',
        'ext_set_enabled',
        'ext_preview_local_folder',
        'ext_install_from_folder',
        'ext_uninstall_extension',
        'ext_preview_migration',
        'ext_run_migration',
        'ext_import_vscode_theme',
        'ext_import_vscode_snippets',
        'ext_import_webstorm_templates',
      ]),
    );
  });

  it('starts MarketplaceService clean on desktop and executes Open VSX + real wasmi IPC', async () => {
    TestBed.configureTestingModule({
      providers: [{ provide: MARKETPLACE_BACKEND_API, useValue: new TauriMarketplaceBackend() }],
    });
    const svc = TestBed.inject(MarketplaceService);
    expect(svc.listings()).toEqual([]);
    expect(svc.installedLocks()).toEqual([]);

    svc.setWorkspaceRoot('/tmp/ws');
    await svc.refreshLiveCatalog('rust');
    expect(svc.listings()).toHaveLength(1);
    expect(svc.listings()[0].id).toBe('rust-lang.rust-analyzer');

    svc.installListing('rust-lang.rust-analyzer');
    svc.runSampleExtension();
    svc.testSandboxSecurityGuard('fuelCutoff');
    await vi.waitFor(() => {
      const called = invokeSpy.mock.calls.map((c) => c[0]);
      expect(called).toEqual(
        expect.arrayContaining([
          'marketplace_search_live',
          'marketplace_install_vsix',
          'marketplace_run_wasm_sandbox',
          'marketplace_run_wasm_security_probe',
        ]),
      );
    });
  });

  it('starts RemoteWorkspaceService clean on desktop and hydrates real SSH, DevContainers & K8s', async () => {
    TestBed.configureTestingModule({
      providers: [{ provide: REMOTE_K8S_BACKEND_API, useValue: new TauriRemoteK8sBackend() }],
    });
    const svc = TestBed.inject(RemoteWorkspaceService);
    expect(svc.sshHosts()).toEqual([]);
    expect(svc.workloads()).toEqual([]);
    expect(svc.secrets()).toEqual([]);

    await svc.hydrateWorkspace('/tmp/ws');
    expect(svc.sshHosts()[0]?.alias).toBe('prod-arm');
    expect(svc.devContainers()[0]?.name).toBe('Rust Dev');
    expect(svc.kubeContexts()[0]?.name).toBe('dev-cluster');
    expect(svc.workloads()[0]?.name).toBe('live-api-0');
    expect(svc.secrets()[0]?.maskedValue).toBe('********');

    await svc.refreshSftpDir('prod-arm', '/srv');
    expect(svc.sftpEntries()[0]?.name).toBe('Cargo.toml');
  });

  it('starts CollabService clean on desktop and persists real WebSocket Live Share host session', async () => {
    TestBed.configureTestingModule({
      providers: [{ provide: COLLAB_BACKEND_API, useValue: new TauriCollabBackend() }],
    });
    const svc = TestBed.inject(CollabService);
    expect(svc.sessionActive()).toBe(false);
    expect(svc.participants()).toEqual([]);

    svc.startSession('Alice');
    await vi.waitFor(() => {
      expect(svc.sessionActive()).toBe(true);
    });
    expect(svc.wsUrl()).toBe('ws://127.0.0.1:41234');
    expect(svc.inviteToken()).toBe('dc-live-csprng-9988');

    svc.sendChatMessage('Look at src/main.rs:10');
    svc.endSession();
    await vi.waitFor(() => {
      const called = invokeSpy.mock.calls.map((c) => c[0]);
      expect(called).toEqual(
        expect.arrayContaining(['collab_host_start', 'collab_send_chat', 'collab_host_stop']),
      );
    });
  });
});
