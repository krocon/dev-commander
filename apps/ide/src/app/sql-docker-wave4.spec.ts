import { TestBed } from '@angular/core/testing';
import {
  BrowserDatabaseBackendFake,
  BrowserDockerBackendFake,
  DATABASE_BACKEND_API,
  DOCKER_BACKEND_API,
  DatabaseStudioComponent,
  DockerExplorerComponent,
  DockerService,
} from '@dev-commander/ide-workbench';
import { vi } from 'vitest';
import { TauriDatabaseBackend, TauriDockerBackend } from './core/backend/tauri-domain-backends';

describe('Prompt 054: Real SQL Drivers (PG/MySQL/SQLite) & Live Docker/OCI Registry Client', () => {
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
    delete (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'];
  });

  function installTauriMock(handler: (cmd: string, args: Record<string, unknown>) => unknown): {
    readonly invoked: { cmd: string; args: Record<string, unknown> }[];
  } {
    const invoked: { cmd: string; args: Record<string, unknown> }[] = [];
    const callbacks: ((payload: unknown) => void)[] = [];
    (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'] = {
      transformCallback: vi.fn((cb: (payload: unknown) => void) => {
        callbacks.push(cb);
        return callbacks.length;
      }),
      invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
        invoked.push({ cmd, args });
        return handler(cmd, args);
      }),
    };
    return { invoked };
  }

  it('implements TauriDatabaseBackend directly without fake inheritance and wires PG/MySQL/SQLite, cancel, explain & update preview IPC', async () => {
    const pgConn = {
      id: 'pg-prod',
      name: 'Prod PG',
      dialect: 'postgres' as const,
      pathOrHost: 'db.internal',
      port: 5432,
      database: 'app',
      username: 'readonly',
      credentialKey: 'env:PG_PASSWORD',
      sslMode: 'require' as const,
      readOnly: true,
      queryTimeoutMs: 5000,
    };

    const { invoked } = installTauriMock((cmd) => {
      if (cmd === 'sql_load_connections') return [pgConn];
      if (cmd === 'sql_test_connection') {
        return {
          ok: true,
          dialect: 'postgres',
          serverVersion: 'PostgreSQL 16.4',
          elapsedMs: 12,
          message: 'Connected to PostgreSQL 16.4',
          warnings: [],
        };
      }
      if (cmd === 'sql_introspect_schema') {
        return { connectionId: 'pg-prod', tables: [] };
      }
      if (cmd === 'sql_execute_query') {
        return {
          columns: ['id'],
          rows: [[{ type: 'integer', value: 1 }]],
          totalRowsReturned: 1,
          truncated: false,
          elapsedMs: 4,
          affectedRows: 0,
        };
      }
      if (cmd === 'sql_cancel_query') return true;
      if (cmd === 'sql_explain_query') {
        return {
          dialect: 'postgres',
          planLines: ['Seq Scan on users'],
          elapsedMs: 2,
          rawResult: {
            columns: ['QUERY PLAN'],
            rows: [[{ type: 'text', value: 'Seq Scan on users' }]],
            totalRowsReturned: 1,
            truncated: false,
            elapsedMs: 2,
            affectedRows: 0,
          },
        };
      }
      if (cmd === 'sql_preview_cell_update') {
        return {
          sql: 'UPDATE "users" SET "name" = \'Ada\' WHERE "id" = 1;',
          dialect: 'postgres',
          tableName: 'users',
          columnName: 'name',
          warnings: [],
        };
      }
      if (cmd === 'sql_export_result') {
        return 'INSERT INTO `users` (`id`) VALUES (1);';
      }
      return null;
    });

    const backend = new TauriDatabaseBackend();
    expect(backend).not.toBeInstanceOf(BrowserDatabaseBackendFake);

    const list = await backend.listConnections();
    expect(list.length).toBe(1);

    const testRes = await backend.testConnection(pgConn);
    expect(testRes.ok).toBe(true);
    expect(testRes.serverVersion).toContain('PostgreSQL');

    const res = await backend.executeQuery('pg-prod', 'SELECT 1', 100, 0, {
      queryId: 'q-99',
      timeoutMs: 2000,
      readOnly: true,
    });
    expect(res.totalRowsReturned).toBe(1);

    expect(await backend.cancelQuery('q-99')).toBe(true);
    const plan = await backend.explainQuery('pg-prod', 'SELECT * FROM users');
    expect(plan.planLines[0]).toContain('Seq Scan');

    const upd = await backend.previewCellUpdate(
      'postgres',
      'users',
      'name',
      { type: 'text', value: 'Ada' },
      [['id', { type: 'integer', value: 1 }]],
    );
    expect(upd.sql).toContain('UPDATE "users"');

    const mysqlInsert = await backend.exportResult(res, 'users', 'sqlInsert', 'mysql');
    expect(mysqlInsert).toContain('`users`');

    const cmds = invoked.map((i) => i.cmd);
    expect(cmds).toContain('sql_test_connection');
    expect(cmds).toContain('sql_execute_query');
    expect(cmds).toContain('sql_cancel_query');
    expect(cmds).toContain('sql_explain_query');
    expect(cmds).toContain('sql_preview_cell_update');
    expect(cmds).toContain('sql_export_result');
  });

  it('implements TauriDockerBackend directly with all 6 missing overrides, streaming IPC, and live OCI registry calls', async () => {
    const ghcr = {
      id: 'reg-ghcr',
      name: 'GHCR',
      kind: 'ghcr' as const,
      url: 'https://ghcr.io',
      username: 'krocon',
      namespace: 'krocon',
      enabled: true,
    };

    const { invoked } = installTauriMock((cmd) => {
      if (cmd === 'docker_load_registries') return [ghcr];
      if (cmd === 'docker_pull_image') return 'Downloaded newer image';
      if (cmd === 'docker_remove_image') return 'Untagged';
      if (cmd === 'docker_prune_images') return 'Total reclaimed space: 120MB';
      if (cmd === 'docker_remove_volume') return 'dc_pgdata';
      if (cmd === 'docker_remove_network') return 'dc_net';
      if (cmd === 'docker_build_exec_shell_args') return ['exec', '-it', 'c1', '/bin/sh'];
      if (cmd === 'docker_build_image') return 'Successfully built app:local';
      if (cmd === 'docker_run_container') return 'abcdef123456';
      if (cmd === 'docker_cancel_stream') return true;
      if (cmd === 'docker_registry_list_repos') {
        return [
          { registryId: 'reg-ghcr', name: 'krocon/ide', fullName: 'ghcr.io/krocon/ide', tags: [] },
        ];
      }
      if (cmd === 'docker_registry_list_tags') {
        return [{ name: '1.0.0', digest: 'sha256:aaa', sizeBytes: 4096, pushedAt: null }];
      }
      return null;
    });

    const backend = new TauriDockerBackend();
    expect(backend).not.toBeInstanceOf(BrowserDockerBackendFake);
    expect(backend.isBrowserFake).toBe(false);

    await backend.pullImage('nginx:alpine');
    await backend.removeImage('sha256:123', true);
    await backend.pruneImages();
    await backend.removeVolume('dc_pgdata');
    await backend.removeNetwork('dc_net');
    const execArgs = await backend.buildExecShellArgs('c1', '/bin/sh');
    expect(execArgs).toEqual(['exec', '-it', 'c1', '/bin/sh']);

    await backend.buildImage('/repo/Dockerfile', '/repo', 'app:local');
    await backend.runContainer({ image: 'nginx:alpine', detach: true });
    await backend.streamContainerLogs('c1', 100, true, 'stream-1', () => undefined);
    expect(await backend.cancelStream('stream-1')).toBe(true);

    const repos = await backend.browseRegistryRepositories('reg-ghcr');
    expect(repos[0]?.fullName).toBe('ghcr.io/krocon/ide');

    const tags = await backend.listRegistryTags('reg-ghcr', 'krocon/ide');
    expect(tags[0]?.name).toBe('1.0.0');

    const cmds = invoked.map((i) => i.cmd);
    expect(cmds).toContain('docker_pull_image');
    expect(cmds).toContain('docker_remove_image');
    expect(cmds).toContain('docker_prune_images');
    expect(cmds).toContain('docker_remove_volume');
    expect(cmds).toContain('docker_remove_network');
    expect(cmds).toContain('docker_build_exec_shell_args');
    expect(cmds).toContain('docker_build_image');
    expect(cmds).toContain('docker_run_container');
    expect(cmds).toContain('docker_stream_logs');
    expect(cmds).toContain('docker_cancel_stream');
    expect(cmds).toContain('docker_registry_list_repos');
    expect(cmds).toContain('docker_registry_list_tags');

    // Verify DockerService.usingBrowserFake accurately distinguishes live Tauri vs BrowserFake.
    TestBed.configureTestingModule({
      providers: [{ provide: DOCKER_BACKEND_API, useValue: backend }],
    });
    const liveService = TestBed.inject(DockerService);
    expect(liveService.usingBrowserFake()).toBe(false);
  });

  it('renders DatabaseStudio Explain button and DockerExplorer Build/Run actions cleanly', async () => {
    TestBed.configureTestingModule({
      imports: [DatabaseStudioComponent, DockerExplorerComponent],
      providers: [
        { provide: DATABASE_BACKEND_API, useValue: new BrowserDatabaseBackendFake() },
        { provide: DOCKER_BACKEND_API, useValue: new BrowserDockerBackendFake() },
      ],
    });

    const dbFixture = TestBed.createComponent(DatabaseStudioComponent);
    dbFixture.detectChanges();
    await dbFixture.whenStable();
    dbFixture.detectChanges();
    expect((dbFixture.nativeElement as HTMLElement).textContent).toContain('Explain');

    const dockerFixture = TestBed.createComponent(DockerExplorerComponent);
    dockerFixture.detectChanges();
    await dockerFixture.whenStable();
    dockerFixture.componentInstance.docker.setActiveTab('images');
    dockerFixture.detectChanges();
    expect((dockerFixture.nativeElement as HTMLElement).textContent).toContain('Build');
    expect((dockerFixture.nativeElement as HTMLElement).textContent).toContain('Run');
  });
});
