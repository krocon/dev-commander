import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { FileCompareComponent } from '@dev-commander/file-compare';
import {
  ARCHITECTURE_BACKEND_API,
  ArchitectureBackendApi,
  ArchitectureGraphService,
} from '@dev-commander/ide-workbench/architecture-service';
import {
  DATABASE_BACKEND_API,
  DatabaseBackendApi,
  DatabaseService,
} from '@dev-commander/ide-workbench/database';
import {
  DEBUG_BACKEND_API,
  DebugBackendApi,
  DebugService,
} from '@dev-commander/ide-workbench/debug-service';
import {
  LSP_BACKEND_API,
  LspBackendApi,
  LspCodeAction,
  LspService,
} from '@dev-commander/ide-workbench/lsp-service';
import { MarketplaceService } from '@dev-commander/ide-workbench/marketplace-service';
import { SearchReplaceService } from '@dev-commander/ide-workbench/search-service';
import { SecurityCenterService } from '@dev-commander/ide-workbench/security-service';
import { StructurePanelComponent } from '@dev-commander/ide-workbench/structure';
import {
  SHELL_BACKEND_API,
  ShellBackendApi,
  ShellConsoleComponent,
} from '@dev-commander/shell-console';
import { SuperEditorComponent } from '@dev-commander/super-editor';
import {
  ActionCatalogService,
  KeyboardDispatcherService,
  LayoutService,
  ThemeService,
  TooltipDirective,
  eventToStroke,
} from '@dev-commander/ui-kit';
import { vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import type { EditorWorkspacePanelKind } from './workbench/ide-workbench.controller';

@Component({
  selector: 'dc-tooltip-test-host',
  imports: [TooltipDirective],
  template: `<button type="button" dcTooltip="Project Explorer">Project</button>`,
})
class TooltipTestHostComponent {}

describe('Dev Commander Post-Install Usability, Functional & Wave-5 Audit Suite', () => {
  const originalResizeObserver = globalThis.ResizeObserver;

  beforeAll(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class MockResizeObserver {
        readonly observe = vi.fn();
        readonly unobserve = vi.fn();
        readonly disconnect = vi.fn();
      }
      globalThis.ResizeObserver = MockResizeObserver as unknown as typeof ResizeObserver;
    }
  });

  afterAll(() => {
    if (originalResizeObserver === undefined) {
      delete (globalThis as Record<string, unknown>)['ResizeObserver'];
    } else {
      globalThis.ResizeObserver = originalResizeObserver;
    }
  });

  describe('Verified Fixes & Core IDE Functional Matrix', () => {
    beforeEach(async () => {
      await TestBed.configureTestingModule({
        imports: [App],
      }).compileComponents();
    });

    it('renders desktop empty-start Welcome Screen, hides HTML menubar on macOS, and keeps modals outside .workbench', async () => {
      const backend = TestBed.inject(IdeBackendApi);
      const prevDesktopDesc = Object.getOwnPropertyDescriptor(backend, 'isDesktop');
      Object.defineProperty(backend, 'isDesktop', { get: () => true, configurable: true });
      vi.spyOn(backend, 'getAppInfo').mockResolvedValue({
        name: 'Dev Commander',
        version: '0.1.0',
        os: 'macos',
        arch: 'aarch64',
        tauriVersion: '2.10.3',
      });
      vi.spyOn(backend, 'detectShellProfiles').mockResolvedValue([]);
      vi.spyOn(backend, 'loadFileTypeOverrides').mockResolvedValue(null);
      vi.spyOn(backend, 'getCliLaunchContext').mockResolvedValue(null);
      vi.spyOn(backend, 'watchWorkspaceFiles').mockResolvedValue();
      vi.spyOn(backend, 'setUnsavedChangesState').mockResolvedValue();

      try {
        const fixture = TestBed.createComponent(App);
        const app = fixture.componentInstance;
        await app.ngOnInit();
        fixture.detectChanges();
        await new Promise((resolve) => setTimeout(resolve, 25));
        fixture.detectChanges();

        const host = fixture.nativeElement as HTMLElement;

        expect(app.wb.showInAppMenuBar()).toBe(false);
        expect(host.querySelector('dc-menu-bar')).toBeNull();
        expect(app.wb.showWelcomeScreen()).toBe(true);
        expect(host.querySelector('.welcome-screen')).toBeTruthy();

        const editorEl = host.querySelector('dc-super-editor');
        expect(editorEl?.hasAttribute('hidden')).toBe(true);

        // Modals host sits outside .workbench so flex/grid tracks never break
        const workbench = host.querySelector('.workbench');
        const modalsHost = host.querySelector('dc-workbench-modals-host');
        expect(workbench).toBeTruthy();
        expect(modalsHost).toBeTruthy();
        expect(workbench?.contains(modalsHost)).toBe(false);
      } finally {
        if (prevDesktopDesc) {
          Object.defineProperty(backend, 'isDesktop', prevDesktopDesc);
        } else {
          delete (backend as unknown as Record<string, unknown>)['isDesktop'];
        }
        vi.restoreAllMocks();
      }
    });

    it('formats status bar language labels and RAM telemetry cleanly without raw float noise', () => {
      const fixture = TestBed.createComponent(App);
      const app = fixture.componentInstance;

      app.onActiveEditorFrameChange({
        totalLines: 10,
        firstLine: 1,
        firstCol: 0,
        lineEnding: 'lf',
        encoding: 'utf8',
        dirty: false,
        language: 'typeScript',
        indentStyle: { useTabs: false, size: 2 },
        caret: { line: 1, column: 1 },
        carets: [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }],
        lines: [],
        spans: [],
        decorations: [],
        colors: [],
      });
      expect(app.wb.activeFileDisplayLanguage()).toBe('TypeScript');

      app.onActiveEditorFrameChange({
        totalLines: 10,
        firstLine: 1,
        firstCol: 0,
        lineEnding: 'lf',
        encoding: 'utf8',
        dirty: false,
        language: 'json',
        indentStyle: { useTabs: false, size: 2 },
        caret: { line: 1, column: 1 },
        carets: [{ anchor: { line: 1, column: 1 }, head: { line: 1, column: 1 } }],
        lines: [],
        spans: [],
        decorations: [],
        colors: [],
      });
      expect(app.wb.activeFileDisplayLanguage()).toBe('JSON');

      const security = TestBed.inject(SecurityCenterService);
      expect(security.formattedTotalRam()).toMatch(/^(\d+(\.\d+)?\s*(MB|GB))$/);
      expect(security.formattedTotalRam()).not.toContain('999999');
    });

    it('supports all 12 left dock tools, all 10 bottom dock tools, all 5 right dock tools, and all 6 expandable editor-tab panels', () => {
      const fixture = TestBed.createComponent(App);
      const app = fixture.componentInstance;
      const layout = TestBed.inject(LayoutService);
      layout.resetLayout();
      fixture.detectChanges();

      const leftTools = [
        'structure',
        'npm',
        'docker',
        'tests',
        'bookmarks',
        'power',
        'extensions',
        'marketplace',
        'security',
        'analysis',
        'architecture',
        'project',
      ] as const;

      for (const tool of leftTools) {
        layout.toggleSideDock('left', tool);
        expect(layout.leftDock().open).toBe(true);
        expect(layout.leftDock().primaryToolId).toBe(tool);
      }

      const bottomTools = [
        'git',
        'terminal',
        'find',
        'problems',
        'compare',
        'debug',
        'services',
        'webstudio',
        'profiler',
        'remote',
      ] as const;

      for (const tool of bottomTools) {
        app.activateBottomTool(tool);
        expect(layout.bottomDock().open).toBe(true);
        expect(layout.bottomDock().activeToolId).toBe(tool);
      }

      const rightTools = ['ai', 'agent', 'database', 'http', 'collab'] as const;
      for (const tool of rightTools) {
        layout.toggleSideDock('right', tool);
        expect(layout.rightDock().open).toBe(true);
        expect(layout.rightDock().primaryToolId).toBe(tool);
      }

      const expandable: readonly EditorWorkspacePanelKind[] = [
        'git',
        'compare',
        'web-studio',
        'profiler',
        'remote',
        'arch',
      ];
      for (const panel of expandable) {
        app.wb.openPanelInEditorTab(panel);
        expect(app.wb.activeEditorWorkspacePanel()).toBe(panel);
        app.wb.closeEditorWorkspacePanel();
        expect(app.wb.activeEditorWorkspacePanel()).toBeNull();
      }
    });

    it('synchronizes SearchReplaceService.workspaceRoot and finds deep workspace files like src/index.html in Search Everywhere', async () => {
      const fixture = TestBed.createComponent(App);
      const app = fixture.componentInstance;
      const searchService = TestBed.inject(SearchReplaceService);

      vi.spyOn(searchService, 'listFiles').mockResolvedValue([
        {
          filePath: '/workspace/demo/package.json',
          relPath: 'package.json',
          fileName: 'package.json',
          score: 500,
        },
        {
          filePath: '/workspace/demo/src/index.html',
          relPath: 'src/index.html',
          fileName: 'index.html',
          score: 1000,
        },
      ]);

      await app.wb.refreshPaletteWorkspaceFiles('index.html', 80);
      const files = app.wb.paletteWorkspaceFiles();
      expect(files.some((entry) => entry.filePath.endsWith('src/index.html'))).toBe(true);
      expect(files.some((entry) => entry.fileName === 'index.html')).toBe(true);
    });

    it('maintains zero default keymap conflicts and supports switching themes and compact mode', () => {
      const dispatcher = TestBed.inject(KeyboardDispatcherService);
      const themeService = TestBed.inject(ThemeService);

      expect(dispatcher.conflicts().length).toBe(0);

      themeService.setIdeTheme('islands-dark');
      themeService.setCompactMode(true);
      expect(themeService.ideThemeId()).toBe('islands-dark');
      expect(themeService.compactMode()).toBe(true);
    });
  });

  /**
   * Executable Wave-5 Bug Contracts (`it.fails(...)`):
   * Every test below asserts the CORRECT target behavior documented in `.prompts/061` - `.prompts/083`.
   * While those prompts are still "Offen", Vitest verifies that each bug genuinely reproduces (so CI
   * remains 100% green). As each Wave-5 prompt is implemented, its contract flips from `it.fails` to `it`
   * (completed in Prompt 084).
   */
  describe('Wave-5 Executable Regression Contracts (Prompts 061 - 083)', () => {
    it.fails(
      'Prompt 061: eventToStroke maps German QWERTZ Cmd+Z and Cmd+# using event.key instead of physical US code',
      () => {
        const qwertzUndo = new KeyboardEvent('keydown', {
          key: 'z',
          code: 'KeyY',
          metaKey: true,
        });
        expect(eventToStroke(qwertzUndo)).toBe('Cmd+Z');

        const hashAi = new KeyboardEvent('keydown', {
          key: '#',
          code: 'Backslash',
          metaKey: true,
        });
        expect(eventToStroke(hashAi)).toBe('Cmd+#');
      },
    );

    it.fails(
      'Prompt 061: KeyboardDispatcherService treats SuperEditor .se-ime-capture textarea as editor surface (not form input)',
      () => {
        TestBed.resetTestingModule();
        TestBed.configureTestingModule({});
        const catalog = TestBed.inject(ActionCatalogService);
        const dispatcher = TestBed.inject(KeyboardDispatcherService);

        const handler = vi.fn();
        catalog.registerAction(
          {
            id: 'test.editorShortcutAudit',
            title: 'Editor Audit Action',
            category: 'Edit',
            when: 'editor',
            shortcuts: {
              'webstorm-macos': 'Cmd+Shift+F9',
              'webstorm-win-linux': 'Ctrl+Shift+F9',
              vscode: 'Cmd+Shift+F9',
            },
          },
          handler,
        );
        dispatcher.activeContext.set('editor');

        const imeTextarea = document.createElement('textarea');
        imeTextarea.className = 'se-ime-capture';
        document.body.appendChild(imeTextarea);

        try {
          const ev = new KeyboardEvent('keydown', {
            key: 'F9',
            code: 'F9',
            metaKey: true,
            shiftKey: true,
            bubbles: true,
            cancelable: true,
          });
          Object.defineProperty(ev, 'target', { value: imeTextarea });
          dispatcher.handleKeydown(ev);
          expect(handler).toHaveBeenCalledTimes(1);
        } finally {
          imeTextarea.remove();
        }
      },
    );

    it.fails(
      'Prompt 064: SuperEditorComponent guards closing a dirty tab and resets readOnly per buffer on tab switch',
      async () => {
        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [SuperEditorComponent],
        }).compileComponents();

        const fixture = TestBed.createComponent(SuperEditorComponent);
        fixture.detectChanges();
        await fixture.whenStable();
        const editor = fixture.componentInstance;

        await editor.openBuffer('src/first.ts', 'const a = 1;\n');
        const b1 = editor.activeBufferId();
        expect(b1).toBeTruthy();

        await editor.openBuffer('src/second.ts', 'const b = 2;\n');
        const b2 = editor.activeBufferId();
        expect(b2).toBeTruthy();

        // Lock b2 as read-only, switch to b1 -> b1 must remain writable
        editor.readOnly.set(true);
        await editor.selectBuffer(b1!);
        expect(editor.readOnly()).toBe(false);

        // Mutate b1 so it is dirty and try to close without force -> must NOT silently close
        await editor.insertTextAtCaret('// edited ');
        expect(editor.buffers().find((b) => b.id === b1)?.dirty).toBe(true);
        await editor.closeTab(b1!);
        expect(editor.buffers().some((b) => b.id === b1)).toBe(true);
      },
    );

    it.fails(
      'Prompt 065: FileCompareComponent.swapSides() swaps leftPath and rightPath alongside content so Save writes to the right file',
      async () => {
        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [FileCompareComponent],
        }).compileComponents();

        const fixture = TestBed.createComponent(FileCompareComponent);
        const cmp = fixture.componentInstance;
        fixture.componentRef.setInput('leftLabel', 'a.ts');
        fixture.componentRef.setInput('rightLabel', 'b.ts');
        cmp.leftPath.set('/project/src/a.ts');
        cmp.rightPath.set('/project/src/b.ts');
        cmp.leftContent.set('alpha');
        cmp.rightContent.set('beta');
        fixture.detectChanges();

        cmp.swapSides();
        expect(cmp.leftContent()).toBe('beta');
        expect(cmp.rightContent()).toBe('alpha');
        expect(cmp.leftPath()).toBe('/project/src/b.ts');
        expect(cmp.rightPath()).toBe('/project/src/a.ts');
      },
    );

    it.fails(
      'Prompt 066: closeAllProjects() clears stale gitBranchLabel and workspace metadata',
      async () => {
        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [App],
        }).compileComponents();

        const fixture = TestBed.createComponent(App);
        const app = fixture.componentInstance;
        app.wb.gitBranchLabel.set('feature/stale-branch');

        await app.closeAllProjects();
        expect(app.wb.gitBranchLabel()).not.toBe('feature/stale-branch');
      },
    );

    it.fails(
      'Prompt 067: switcherOpenTabs reflects real open SuperEditor buffers instead of hardcoded INITIAL_FILES',
      async () => {
        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [App],
        }).compileComponents();

        const fixture = TestBed.createComponent(App);
        fixture.detectChanges();
        await fixture.whenStable();
        const app = fixture.componentInstance;

        await app.wb.editorRef()?.openBuffer('/workspace/custom/index.html', '<!doctype html>');
        fixture.detectChanges();

        const tabs = app.wb.switcherOpenTabs();
        expect(tabs.some((tab) => tab.filePath === '/workspace/custom/index.html')).toBe(true);
      },
    );

    it.fails(
      'Prompt 068: Left dock renders activated primaryTool (docker) even while secondaryToolId split is active',
      async () => {
        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [App],
        }).compileComponents();

        const fixture = TestBed.createComponent(App);
        const layout = TestBed.inject(LayoutService);
        layout.resetLayout();
        layout.setSideSecondaryTool('left', 'npm');
        expect(layout.leftDock().secondaryToolId).toBe('npm');

        layout.toggleSideDock('left', 'docker');
        fixture.detectChanges();
        await fixture.whenStable();
        fixture.detectChanges();

        const host = fixture.nativeElement as HTMLElement;
        expect(host.querySelector('dc-docker-explorer')).toBeTruthy();
      },
    );

    it.fails(
      'Prompt 070: ShellConsoleComponent.runCommandInActiveTab uses provided newCwd when a tab is already open',
      async () => {
        const spawnSession = vi.fn().mockResolvedValue({
          sessionId: 'pty-1',
          profileId: 'zsh',
          title: 'zsh',
          cwd: '/project-a',
          cols: 80,
          rows: 24,
        });
        const writeInput = vi.fn().mockResolvedValue(undefined);
        const mockShellBackend: ShellBackendApi = {
          detectProfiles: vi.fn().mockResolvedValue([
            {
              id: 'zsh',
              name: 'Zsh',
              kind: 'zsh',
              program: '/bin/zsh',
              args: [],
              env: {},
              cwd: '/project-a',
              available: true,
              isDefault: true,
              icon: 'terminal',
            },
          ]),
          spawnSession,
          writeInput,
          resizeSession: vi.fn().mockResolvedValue(undefined),
          sendSignal: vi.fn().mockResolvedValue(undefined),
          closeSession: vi.fn().mockResolvedValue(0),
        };

        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [ShellConsoleComponent],
          providers: [{ provide: SHELL_BACKEND_API, useValue: mockShellBackend }],
        }).compileComponents();

        const fixture = TestBed.createComponent(ShellConsoleComponent);
        fixture.componentRef.setInput('initialCwd', '/project-a');
        fixture.detectChanges();
        await fixture.whenStable();

        const shell = fixture.componentInstance;
        await shell.launchProfileById('zsh', '/project-a');
        expect(spawnSession).toHaveBeenCalledTimes(1);

        await shell.runCommandInActiveTab('pnpm test', '/project-b');

        const spawnedInProjectB = spawnSession.mock.calls.some((call) => {
          const req = call[0] as { cwd?: string };
          return req.cwd === '/project-b';
        });
        const wroteCdProjectB = writeInput.mock.calls.some((call) =>
          String(call[1] ?? '').includes('/project-b'),
        );
        expect(spawnedInProjectB || wroteCdProjectB).toBe(true);
      },
    );

    it.fails(
      'Prompt 071: DatabaseService.initialize() does not auto-execute DEFAULT_SQL_CONSOLE against a live connection',
      async () => {
        const executeQuery = vi.fn().mockResolvedValue({
          columns: [],
          rows: [],
          totalRows: 0,
          truncated: false,
          executionMs: 1,
          affectedRows: 0,
          dialect: 'sqlite',
        });
        const mockDbApi: DatabaseBackendApi = {
          listConnections: vi.fn().mockResolvedValue([
            {
              id: 'prod-sqlite',
              name: 'Production Local',
              dialect: 'sqlite',
              filePath: '/tmp/prod.db',
            },
          ]),
          saveConnection: vi.fn().mockResolvedValue([]),
          removeConnection: vi.fn().mockResolvedValue([]),
          testConnection: vi.fn().mockResolvedValue({ ok: true, latencyMs: 1, message: 'ok' }),
          introspectSchema: vi.fn().mockResolvedValue({
            connectionId: 'prod-sqlite',
            dialect: 'sqlite',
            tables: [],
            refreshedAt: new Date().toISOString(),
          }),
          executeQuery,
          formatSql: vi.fn().mockImplementation(async (sql: string) => sql),
          exportResult: vi.fn().mockResolvedValue(''),
        };

        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          providers: [{ provide: DATABASE_BACKEND_API, useValue: mockDbApi }],
        }).compileComponents();

        const db = TestBed.inject(DatabaseService);
        await db.initialize();

        expect(executeQuery).not.toHaveBeenCalled();
      },
    );

    it.fails(
      'Prompt 074: LspService.applyQuickFix invokes backend.applyWorkspaceEdit when code action has edit',
      async () => {
        const applyWorkspaceEdit = vi.fn().mockResolvedValue(['file:///workspace/src/a.ts']);
        const mockLsp: LspBackendApi = {
          listServerStatuses: vi.fn().mockResolvedValue([]),
          restartServer: vi.fn().mockResolvedValue({
            kind: 'typescript',
            name: 'TypeScript',
            state: 'ready',
            restartCount: 0,
          }),
          getDiagnostics: vi.fn().mockResolvedValue([]),
          requestCompletion: vi.fn().mockResolvedValue([]),
          requestHover: vi.fn().mockResolvedValue(null),
          requestCodeActions: vi.fn().mockResolvedValue([]),
          applyWorkspaceEdit,
          extractRustRunnables: vi.fn().mockResolvedValue([]),
        };

        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          providers: [{ provide: LSP_BACKEND_API, useValue: mockLsp }],
        }).compileComponents();

        const lsp = TestBed.inject(LspService);
        const quickFix: LspCodeAction = {
          title: 'Remove unused import',
          kind: 'quickfix',
          isPreferred: true,
          edit: {
            changes: {
              'file:///workspace/src/a.ts': [
                {
                  range: {
                    start: { line: 0, character: 0 },
                    end: { line: 1, character: 0 },
                  },
                  newText: '',
                },
              ],
            },
          },
        };

        await lsp.applyQuickFix(quickFix);
        expect(applyWorkspaceEdit).toHaveBeenCalledWith(quickFix.edit);
      },
    );

    it.fails(
      'Prompt 074: MarketplaceService.workspaceTrusted stays synchronized with Restricted Mode in workbench',
      async () => {
        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [App],
        }).compileComponents();

        const fixture = TestBed.createComponent(App);
        fixture.detectChanges();
        const security = TestBed.inject(SecurityCenterService);
        const marketplace = TestBed.inject(MarketplaceService);

        security.enterRestrictedMode();
        fixture.detectChanges();

        expect(marketplace.workspaceTrusted()).toBe(false);
      },
    );

    it.fails(
      'Prompt 075: ActionCatalog navigate.searchEverywhere refreshes workspace files just like toolbar button click',
      async () => {
        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [App],
        }).compileComponents();

        const fixture = TestBed.createComponent(App);
        const app = fixture.componentInstance;
        const catalog = TestBed.inject(ActionCatalogService);
        const refreshSpy = vi.spyOn(app.wb, 'refreshPaletteWorkspaceFiles');

        catalog.execute('navigate.searchEverywhere');
        expect(app.wb.commandPaletteOpen()).toBe(true);
        expect(refreshSpy).toHaveBeenCalled();
      },
    );

    it.fails(
      'Prompt 078: ArchitectureGraphService clears cached liveLevelSeeds when switching to another workspace',
      async () => {
        const mockArchBackend: ArchitectureBackendApi = {
          extractGraph: vi.fn().mockImplementation(async (root: string, level: string) => ({
            level,
            workspaceRoot: root,
            nodes: [
              {
                id: `${root}:${level}:n1`,
                label: `${root}-${level}`,
                kind: 'module',
                group: 'core',
                filePath: `${root}/src/index.ts`,
                line: 1,
                layer: 0,
                fanIn: 0,
                fanOut: 0,
                instability: 0,
                x: 0,
                y: 0,
              },
            ],
            edges: [],
            cycles: [],
            violations: [],
          })),
          computeImpact: vi.fn().mockResolvedValue({
            targetNodeId: '',
            directDependents: [],
            transitiveDependents: [],
            affectedPackages: [],
            affectedTests: [],
            impactScore: 0,
          }),
          checkRules: vi.fn().mockResolvedValue({ rules: [], violations: [] }),
          exportGraph: vi.fn().mockResolvedValue(''),
        };

        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          providers: [{ provide: ARCHITECTURE_BACKEND_API, useValue: mockArchBackend }],
        }).compileComponents();

        const arch = TestBed.inject(ArchitectureGraphService);
        await arch.hydrateWorkspace('/projects/alpha', 'fileImports');
        await arch.hydrateWorkspace('/projects/beta', 'workspace');

        // Switching to 'fileImports' in project beta must NOT display stale nodes from /projects/alpha
        arch.setLevel('fileImports');
        const nodeIds = arch.allNodes().map((n) => n.id);
        expect(nodeIds.some((id) => id.includes('/projects/alpha'))).toBe(false);
      },
    );

    it.fails(
      'Prompt 078: DebugService does not seed demo /workspace/src/checkout.ts breakpoints when a real backend is injected',
      async () => {
        const mockDebugBackend: DebugBackendApi = {
          detectAdapters: vi.fn().mockResolvedValue([]),
          loadLaunchConfigs: vi.fn().mockResolvedValue({
            sourcePath: null,
            configurations: [],
            warnings: [],
          }),
          startSession: vi.fn(),
          controlSession: vi.fn(),
          syncBreakpoints: vi.fn().mockResolvedValue([]),
          getScopes: vi.fn().mockResolvedValue([]),
          getVariables: vi.fn().mockResolvedValue([]),
          setVariable: vi.fn(),
          evaluate: vi.fn(),
          getInlineValues: vi.fn().mockResolvedValue([]),
        };

        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          providers: [{ provide: DEBUG_BACKEND_API, useValue: mockDebugBackend }],
        }).compileComponents();

        const debugService = TestBed.inject(DebugService);
        expect(
          debugService
            .breakpoints()
            .some((bp) => bp.filePath.includes('/workspace/src/checkout.ts')),
        ).toBe(false);
      },
    );

    it.fails(
      'Prompt 080: StructurePanelComponent.collapseAll() collapses parent symbols when sortMode is alpha',
      async () => {
        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [StructurePanelComponent],
        }).compileComponents();

        const fixture = TestBed.createComponent(StructurePanelComponent);
        fixture.componentRef.setInput('symbols', [
          {
            name: 'ZetaService',
            kind: 'class',
            startLine: 1,
            endLine: 10,
            selectionLine: 1,
            children: [
              {
                name: 'zetaRun',
                kind: 'method',
                startLine: 2,
                endLine: 5,
                selectionLine: 2,
                children: [],
              },
            ],
          },
          {
            name: 'AlphaService',
            kind: 'class',
            startLine: 12,
            endLine: 25,
            selectionLine: 12,
            children: [
              {
                name: 'alphaRun',
                kind: 'method',
                startLine: 13,
                endLine: 18,
                selectionLine: 13,
                children: [],
              },
            ],
          },
        ]);
        fixture.detectChanges();

        const cmp = fixture.componentInstance;
        cmp.setSortMode('alpha');
        cmp.collapseAll();
        fixture.detectChanges();

        const visibleNames = cmp.rows().map((r) => r.symbol.name);
        expect(visibleNames).toEqual(['AlphaService', 'ZetaService']);
      },
    );

    it.fails(
      'Prompt 081: TooltipDirective does not reopen a sticky floating tooltip on focusin immediately after pointerdown',
      async () => {
        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [TooltipTestHostComponent],
        }).compileComponents();

        const fixture = TestBed.createComponent(TooltipTestHostComponent);
        fixture.detectChanges();

        const btn = fixture.nativeElement.querySelector('button') as HTMLButtonElement;
        btn.dispatchEvent(new MouseEvent('mouseenter'));
        expect(document.querySelectorAll('.dc-floating-tooltip').length).toBe(1);

        // Browser click sequence: pointerdown -> focusin
        btn.dispatchEvent(new Event('pointerdown'));
        btn.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));

        expect(document.querySelectorAll('.dc-floating-tooltip').length).toBe(0);
      },
    );
  });
});
