import { Component } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { FileCompareComponent, FileCompareSaveEvent } from '@dev-commander/file-compare';
import { GitAdvancedPanelsComponent, GitBrowserComponent } from '@dev-commander/git-browser';
import {
  GIT_BACKEND_API,
  GitBackendApi,
  InMemoryGitBackend,
} from '@dev-commander/git-browser/backend';
import {
  AiAssistantPanelComponent,
  InlineAiPromptComponent,
} from '@dev-commander/ide-workbench/ai';
import { AiAgentPanelComponent } from '@dev-commander/ide-workbench/ai-agent';
import { AiAgentService } from '@dev-commander/ide-workbench/ai-agent-service';
import { AiAssistantService } from '@dev-commander/ide-workbench/ai-service';
import { CodeAnalysisPanelComponent } from '@dev-commander/ide-workbench/analysis';
import {
  CODE_ANALYSIS_BACKEND_API,
  CodeAnalysisBackendApi,
  CodeAnalysisService,
} from '@dev-commander/ide-workbench/analysis-service';
import { CollabPanelComponent } from '@dev-commander/ide-workbench/collab';
import { CollabService } from '@dev-commander/ide-workbench/collab-service';
import { ArchitecturePanelComponent } from '@dev-commander/ide-workbench/architecture';
import {
  ARCHITECTURE_BACKEND_API,
  ArchitectureBackendApi,
  ArchitectureGraphService,
} from '@dev-commander/ide-workbench/architecture-service';
import {
  DATABASE_BACKEND_API,
  DatabaseBackendApi,
  DatabaseService,
  DatabaseStudioComponent,
  formatConnectionOptionLabel,
  resolveSqlStatementAtSelection,
} from '@dev-commander/ide-workbench/database';
import { DebugPanelComponent } from '@dev-commander/ide-workbench/debug';
import {
  DEBUG_BACKEND_API,
  DebugBackendApi,
  DebugService,
} from '@dev-commander/ide-workbench/debug-service';
import { DockerExplorerComponent } from '@dev-commander/ide-workbench/docker';
import {
  EXTENSIONS_BACKEND_API,
  ExtensionsBackendApi,
  ExtensionsPanelComponent,
  ExtensionsService,
} from '@dev-commander/ide-workbench/extensions';
import { NpmScriptsPanelComponent } from '@dev-commander/ide-workbench/frameworks';
import { HttpClientPanelComponent } from '@dev-commander/ide-workbench/http-client';
import {
  HTTP_CLIENT_BACKEND_API,
  HttpClientBackendApi,
  HttpClientService,
} from '@dev-commander/ide-workbench/http-client-service';
import {
  TEST_BACKEND_API,
  TestBackendApi,
  TestRunnerService,
} from '@dev-commander/ide-workbench/testing-service';
import {
  LSP_BACKEND_API,
  LspBackendApi,
  LspCodeAction,
  LspService,
  sameFsPath,
} from '@dev-commander/ide-workbench/lsp-service';
import { MarketplaceService } from '@dev-commander/ide-workbench/marketplace-service';
import {
  PowerToolsPanelComponent,
  ProductivityService,
  RecentLocationsComponent,
  SwitcherModalComponent,
} from '@dev-commander/ide-workbench/productivity';
import { ProfilerPanelComponent } from '@dev-commander/ide-workbench/profiler';
import { RemoteK8sPanelComponent } from '@dev-commander/ide-workbench/remote';
import {
  REMOTE_K8S_BACKEND_API,
  RemoteK8sBackendApi,
  RemoteWorkspaceService,
} from '@dev-commander/ide-workbench/remote-service';
import { ProjectExplorerComponent } from '@dev-commander/ide-workbench/project-explorer';
import { FindInFilesComponent, QuickNavComponent } from '@dev-commander/ide-workbench/search';
import {
  SearchReplaceService,
  WORKSPACE_SEARCH_API,
  WorkspaceSearchApi,
} from '@dev-commander/ide-workbench/search-service';
import { SecurityDiagnosticsPanelComponent } from '@dev-commander/ide-workbench/security';
import {
  SECURITY_CENTER_BACKEND_API,
  SecurityCenterBackendApi,
  SecurityCenterService,
} from '@dev-commander/ide-workbench/security-service';
import { ServicesPanelComponent } from '@dev-commander/ide-workbench/services-panel';
import { WorkbenchServicesStore } from '@dev-commander/ide-workbench/services-panel-service';
import { WebStudioPanelComponent } from '@dev-commander/ide-workbench/web-studio';
import { WebStudioService } from '@dev-commander/ide-workbench/web-studio-service';
import {
  COLOR_SCHEME_TOKENS,
  SettingsDialogComponent,
  SettingsKeymapPageComponent,
  SettingsStoreService,
  resolveCssColorToHex,
  resolveTokenStyleToHex,
} from '@dev-commander/ide-workbench/settings';
import { StructurePanelComponent } from '@dev-commander/ide-workbench/structure';
import {
  CopyPathDialogComponent,
  CreateGistDialogComponent,
  LocalHistoryLabelDialogComponent,
} from '@dev-commander/ide-workbench/tab-actions';
import {
  ProjectExplorerService,
  WORKSPACE_PACKAGES_API,
  WorkspacePackagesApi,
  WorkspacePackagesService,
  parentDirOf,
} from '@dev-commander/ide-workbench/tokens';
import {
  SHELL_BACKEND_API,
  ShellBackendApi,
  ShellConsoleComponent,
  ShellTabBarComponent,
  TerminalPaneViewportComponent,
} from '@dev-commander/shell-console';
import {
  EDITOR_BACKEND_API,
  EditorClipboardPopupComponent,
  EditorColorPickerComponent,
  EditorFloatingOverlaysComponent,
  EditorSvgPreviewComponent,
  InMemoryEditorBackend,
  StructuredEditorComponent,
  SuperEditorComponent,
} from '@dev-commander/super-editor';
import { CommandPaletteComponent } from '@dev-commander/ui-kit/command-palette';
import {
  ActionCatalogService,
  ContextMenuComponent,
  ContextMenuService,
  DataGridComponent,
  DropdownComponent,
  KeyboardDispatcherService,
  LayoutService,
  ModalDialogComponent,
  ThemeService,
  ToastHostComponent,
  ToastService,
  TooltipDirective,
  eventToStroke,
  handleRovingTablistKeydown,
  shouldAlignMenuDropdownRight,
} from '@dev-commander/ui-kit';
import { vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import { LSP_DECORATION_REFRESH_DELAY_MS } from './core/backend/debounced-text-refresh';
import { LspEditorIntelligenceProvider } from './core/backend/lsp-intelligence.provider';
import {
  extractCrossPlatformBasename,
  parseCollabCodeRef,
} from './core/backend/tauri-domain-backends';
import {
  IdeWorkbenchController,
  buildRunFileCommand,
  computeZoomAdjustedDockSize,
  toRelativeRepoPath,
} from './workbench/ide-workbench.controller';
import type { EditorWorkspacePanelKind } from './workbench/ide-workbench.controller';

@Component({
  selector: 'dc-tooltip-test-host',
  imports: [TooltipDirective],
  template: `<button type="button" dcTooltip="Project Explorer">Project</button>`,
})
class TooltipTestHostComponent {}

@Component({
  selector: 'dc-dropdown-modal-host',
  imports: [ModalDialogComponent, DropdownComponent, ContextMenuComponent],
  template: `
    <dc-modal-dialog [open]="modalOpen" title="Test Modal" (closed)="modalOpen = false">
      <dc-dropdown
        ariaLabel="First dropdown"
        [options]="[
          { value: 'a', label: 'Alpha' },
          { value: 'b', label: 'Beta' },
        ]"
      />
      <dc-dropdown
        ariaLabel="Second dropdown"
        [options]="[
          { value: 'x', label: 'Xray' },
          { value: 'y', label: 'Yankee' },
        ]"
      />
    </dc-modal-dialog>
    <dc-context-menu />
  `,
})
class DropdownModalHostComponent {
  modalOpen = true;
}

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
      vi.spyOn(TestBed.inject(ProjectExplorerService), 'initialize').mockResolvedValue();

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
  describe('Wave-5 Executable Regression Contracts (Prompts 061 - 084)', () => {
    it('Prompt 061: eventToStroke maps German QWERTZ Cmd+Z, Cmd+#, and Cmd+- via event.key while falling back to code on macOS Option symbols', () => {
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

      const qwertzMinus = new KeyboardEvent('keydown', {
        key: '-',
        code: 'Slash',
        metaKey: true,
      });
      expect(eventToStroke(qwertzMinus)).toBe('Cmd+-');

      const macOptO = new KeyboardEvent('keydown', {
        key: '\u00f8',
        code: 'KeyO',
        altKey: true,
        metaKey: true,
      });
      expect(eventToStroke(macOptO)).toBe('Alt+Cmd+O');
    });

    it('Prompt 061: KeyboardDispatcherService tracks focusin activeContext, treats .se-ime-capture as editor surface, and normalizes vscode preset on non-macOS', () => {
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

      const imeTextarea = document.createElement('textarea');
      imeTextarea.className = 'se-ime-capture';
      imeTextarea.dataset['dcEditorSurface'] = 'true';
      document.body.appendChild(imeTextarea);

      try {
        // Real focusin switches activeContext to 'editor' automatically
        imeTextarea.dispatchEvent(new FocusEvent('focusin', { bubbles: true }));
        expect(dispatcher.activeContext()).toBe('editor');

        const isMac = /mac/i.test(window.navigator.platform ?? '');
        const ev = new KeyboardEvent('keydown', {
          key: 'F9',
          code: 'F9',
          metaKey: isMac,
          ctrlKey: !isMac,
          shiftKey: true,
          bubbles: true,
          cancelable: true,
        });
        Object.defineProperty(ev, 'target', { value: imeTextarea });
        dispatcher.handleKeydown(ev);
        expect(handler).toHaveBeenCalledTimes(1);

        // Zero conflicts across all 3 profiles
        for (const profile of ['webstorm-macos', 'webstorm-win-linux', 'vscode'] as const) {
          dispatcher.setProfile(profile);
          expect(dispatcher.conflicts()).toEqual([]);
        }

        // VS Code preset maps Cmd+ -> Ctrl+ on Windows/Linux
        const prevPlatform = Object.getOwnPropertyDescriptor(window.navigator, 'platform');
        Object.defineProperty(window.navigator, 'platform', {
          value: 'Win32',
          configurable: true,
        });
        try {
          dispatcher.setProfile('webstorm-win-linux');
          dispatcher.setProfile('vscode');
          expect(dispatcher.getShortcutForAction('file.saveAll')).toBe('Ctrl+S');
          expect(dispatcher.getShortcutForAction('view.toggleBottomPanel')).toBe('Ctrl+J');
          expect(dispatcher.conflicts()).toEqual([]);
        } finally {
          if (prevPlatform) {
            Object.defineProperty(window.navigator, 'platform', prevPlatform);
          } else {
            delete (window.navigator as unknown as Record<string, unknown>)['platform'];
          }
        }
      } finally {
        imeTextarea.remove();
      }
    });

    it('Prompt 061: SuperEditorComponent guards Shift+Cmd+S, supports Cmd+W close tab, Shift+F4 new window, and German Option+Z word wrap', async () => {
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
      }).compileComponents();

      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.detectChanges();
      await fixture.whenStable();
      const editor = fixture.componentInstance;

      await editor.openBuffer('src/key-test.ts', 'const x = 1;\n');
      fixture.detectChanges();

      // Both IME capture textareas carry data-dc-editor-surface="true"
      const imeEl = fixture.nativeElement.querySelector(
        'textarea.se-ime-capture',
      ) as HTMLElement | null;
      expect(imeEl?.dataset['dcEditorSurface']).toBe('true');

      // Shift+Cmd+S must NOT be swallowed by SuperEditor's Cmd+S handler
      const shiftCmdS = new KeyboardEvent('keydown', {
        key: 'S',
        code: 'KeyS',
        metaKey: true,
        shiftKey: true,
        cancelable: true,
      });
      editor.onEditorKeydown(shiftCmdS, 'primary');
      expect(shiftCmdS.defaultPrevented).toBe(false);

      // German macOS Option+Z (\u201e) toggles word wrap
      const initialWrap = editor.wordWrap();
      const deOptZ = new KeyboardEvent('keydown', {
        key: '\u201e',
        code: 'KeyY',
        altKey: true,
        cancelable: true,
      });
      editor.onEditorKeydown(deOptZ, 'primary');
      expect(deOptZ.defaultPrevented).toBe(true);
      expect(editor.wordWrap()).toBe(!initialWrap);

      // Shift+F4 emits openInNewWindow tab action
      const tabActions: string[] = [];
      editor.tabActionRequested.subscribe((ev) => tabActions.push(ev.action));
      const shiftF4 = new KeyboardEvent('keydown', {
        key: 'F4',
        code: 'F4',
        shiftKey: true,
        cancelable: true,
      });
      editor.onEditorKeydown(shiftF4, 'primary');
      expect(shiftF4.defaultPrevented).toBe(true);
      expect(tabActions).toContain('openInNewWindow');

      // Cmd+W closes active tab
      const countBefore = editor.buffers().length;
      const cmdW = new KeyboardEvent('keydown', {
        key: 'w',
        code: 'KeyW',
        metaKey: true,
        cancelable: true,
      });
      editor.onEditorKeydown(cmdW, 'primary');
      expect(cmdW.defaultPrevented).toBe(true);
      await fixture.whenStable();
      expect(editor.buffers().length).toBe(countBefore - 1);
    });

    it('Prompt 063: InlineAiPromptComponent autofocuses input, closes on window Escape, and passes originalCode to generateInlineCode', async () => {
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [InlineAiPromptComponent],
      }).compileComponents();

      const ai = TestBed.inject(AiAssistantService);
      const genSpy = vi.spyOn(ai, 'generateInlineCode').mockResolvedValue({
        originalCode: 'const total = 1;',
        proposedCode: 'const total = 2;',
        summary: 'Incremented total',
        providerLabel: 'Test Provider',
        model: 'test-model',
      });

      const fixture = TestBed.createComponent(InlineAiPromptComponent);
      fixture.componentRef.setInput('filePath', 'src/app.ts');
      fixture.componentRef.setInput('language', 'typescript');
      fixture.componentRef.setInput('originalCode', 'const total = 1;');
      fixture.componentInstance.visible.set(true);
      fixture.detectChanges();
      await Promise.resolve();
      await fixture.whenStable();

      const input = fixture.nativeElement.querySelector('#dc-inline-ai-input') as HTMLInputElement;
      expect(input).toBeTruthy();
      expect(document.activeElement).toBe(input);

      input.value = 'Double total';
      input.dispatchEvent(new Event('input'));
      const form = fixture.nativeElement.querySelector('form.dc-inline-ai-form') as HTMLFormElement;
      form.dispatchEvent(new Event('submit'));
      await fixture.whenStable();

      expect(genSpy).toHaveBeenCalledWith(
        'src/app.ts',
        'typescript',
        'const total = 1;',
        'Double total',
        undefined,
      );

      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', cancelable: true }));
      fixture.detectChanges();
      expect(fixture.componentInstance.visible()).toBe(false);
    });

    it('Prompt 064: SuperEditorComponent guards dirty tab close (Cancel/Discard), resets readOnly per buffer, preserves scroll, and clears history on closeAllBuffers', async () => {
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
      }).compileComponents();

      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.detectChanges();
      await fixture.whenStable();
      const editor = fixture.componentInstance;

      const longLines = Array.from(
        { length: 80 },
        (_, idx) => `export const v${idx} = ${idx};`,
      ).join('\n');
      await editor.openBuffer('src/first.ts', longLines);
      const b1 = editor.activeBufferId();
      expect(b1).toBeTruthy();
      editor.primaryFirstLine.set(42);

      await editor.openBuffer('src/second.ts', 'const b = 2;\n');
      const b2 = editor.activeBufferId();
      expect(b2).toBeTruthy();

      // Lock b2 as read-only, switch to b1 -> b1 must remain writable and restore scroll line 42
      editor.readOnly.set(true);
      await editor.selectBuffer(b1!);
      expect(editor.readOnly()).toBe(false);
      expect(editor.primaryFirstLine()).toBe(42);

      // Mutate b1 so it is dirty and try to close without force -> opens confirmation modal and keeps tab open
      await editor.insertTextAtCaret('// edited ');
      expect(editor.buffers().find((b) => b.id === b1)?.dirty).toBe(true);
      const closed = await editor.closeTab(b1!);
      expect(closed).toBe(false);
      expect(editor.pendingDirtyCloseIds()).toEqual([b1]);
      expect(editor.buffers().some((b) => b.id === b1)).toBe(true);

      // Cancel keeps tab open; Discard closes it
      editor.cancelPendingDirtyClose();
      expect(editor.pendingDirtyCloseIds()).toEqual([]);
      expect(editor.buffers().some((b) => b.id === b1)).toBe(true);

      await editor.closeTab(b1!);
      await editor.discardPendingDirtyClose();
      expect(editor.buffers().some((b) => b.id === b1)).toBe(false);

      // closeAllBuffers clears history so reopenClosedTab does not resurrect old project tabs
      await editor.closeAllBuffers(true);
      expect(editor.buffers().length).toBe(0);
      await editor.reopenClosedTab();
      expect(editor.buffers().length).toBe(0);
    });

    it('Prompt 065: FileCompareComponent swaps paths/dirty with undo, supports Raw-Edit undo, and IdeWorkbenchController.openCustomDiff resets mode & paths', async () => {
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

      // Undo restores both content and paths
      cmp.undoChange();
      expect(cmp.leftContent()).toBe('alpha');
      expect(cmp.leftPath()).toBe('/project/src/a.ts');
      expect(cmp.rightPath()).toBe('/project/src/b.ts');

      // Raw-Edit pushes undo snapshot
      const fakeEvent = { target: { value: 'alpha-edited' } } as unknown as Event;
      cmp.onRawContentChange('left', fakeEvent);
      expect(cmp.leftContent()).toBe('alpha-edited');
      cmp.undoChange();
      expect(cmp.leftContent()).toBe('alpha');

      // IdeWorkbenchController.openCustomDiff resets stale merge mode and paths
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [App],
      }).compileComponents();
      const appFixture = TestBed.createComponent(App);
      const wb = appFixture.componentInstance.wb;
      wb.compareModeOverride.set('merge');
      wb.compareLeftPath.set('/stale/left.ts');
      wb.compareRightPath.set('/stale/right.ts');
      wb.compareMergeTargetPath.set('/stale/merge.ts');

      wb.openCustomDiff({
        leftLabel: 'Expected',
        rightLabel: 'Actual',
        leftContent: '1',
        rightContent: '2',
      });
      expect(wb.effectiveCompareMode()).toBe('sideBySide');
      expect(wb.compareLeftPath()).toBe('');
      expect(wb.compareRightPath()).toBe('');
      expect(wb.compareMergeTargetPath()).toBe('');
    });

    it('Prompt 066: closeAllProjects() resets workspace metadata, re-hydrates on reopen, avoids desktop demo leaks, preserves multi-root switching, and syncs explorer Git statuses', async () => {
      // 1. Desktop empty start must leak neither dev-commander/package.json nor tauri:dev nor main
      TestBed.resetTestingModule();
      const scanWorkspacePackages = vi.fn().mockResolvedValue({
        packageManager: 'pnpm',
        isMonorepo: false,
        workspaceGlobs: [],
        packages: [],
      });
      const loadRunConfigurations = vi.fn().mockResolvedValue([]);
      const mockPkgApi: WorkspacePackagesApi = {
        isBrowserFake: false,
        scanWorkspacePackages,
        loadRunConfigurations,
        saveRunConfigurations: vi.fn().mockResolvedValue(undefined),
        previewFrameworkFiles: vi.fn().mockResolvedValue([]),
        generateFrameworkFiles: vi.fn().mockResolvedValue([]),
        findLinkedFiles: vi.fn().mockResolvedValue([]),
      };
      await TestBed.configureTestingModule({
        imports: [App],
        providers: [{ provide: WORKSPACE_PACKAGES_API, useValue: mockPkgApi }],
      }).compileComponents();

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
      const checkTrustSpy = vi.spyOn(backend, 'checkWorkspaceTrusted').mockResolvedValue(true);
      const trustWriteSpy = vi.spyOn(backend, 'trustWorkspaceFolder').mockResolvedValue();
      const revokeWriteSpy = vi.spyOn(backend, 'revokeWorkspaceTrust').mockResolvedValue();
      vi.spyOn(backend, 'watchWorkspaceFiles').mockResolvedValue();
      vi.spyOn(backend, 'setUnsavedChangesState').mockResolvedValue();

      try {
        const pkgSvc = TestBed.inject(WorkspacePackagesService);
        expect(pkgSvc.workspaceRoot()).toBe('');
        expect(scanWorkspacePackages).not.toHaveBeenCalled();

        const fixture = TestBed.createComponent(App);
        const app = fixture.componentInstance;
        fixture.detectChanges();

        expect(app.wb.files()).toEqual([]);
        expect(app.wb.activeFileDisplayPath()).toBe('');
        expect(app.wb.activeFileDisplayName()).toBe('');
        expect(app.wb.activeFileDisplayLanguage()).toBe('');
        expect(app.wb.activeBufferText()).toBe('');
        expect(app.wb.availableScripts()).toEqual([]);
        expect(app.wb.gitBranchLabel()).toBe('');
        expect(app.wb.activeRunConfig()).toBe('');

        const runSelect = fixture.nativeElement.querySelector(
          '#run-config-select',
        ) as HTMLSelectElement | null;
        expect(runSelect?.disabled).toBe(true);
        expect(runSelect?.textContent).toContain('No scripts');

        // Open a project, verify hydration + Git status sync + zero redundant trust writes
        const gitBackend = TestBed.inject(GIT_BACKEND_API);
        vi.spyOn(gitBackend, 'getStatus').mockResolvedValue({
          branch: 'feat/wave5-clean',
          headHash: 'abc1234',
          detached: false,
          ahead: 0,
          behind: 0,
          files: [
            { path: 'src/main.ts', status: 'modified', staged: false, unstaged: true },
            { path: 'src/conflict.ts', status: 'conflicted', staged: false, unstaged: true },
          ],
          hasConflicts: true,
        });
        const codeHydrateSpy = vi.spyOn(app.wb.codeAnalysisService, 'hydrateWorkspace');

        await app.wb.loadProjectAtPath('/projects/alpha', false);
        fixture.detectChanges();
        await new Promise((r) => setTimeout(r, 25));
        fixture.detectChanges();

        expect(codeHydrateSpy).toHaveBeenCalledWith('/projects/alpha');
        expect(checkTrustSpy).toHaveBeenCalledWith('/projects/alpha');
        expect(trustWriteSpy).not.toHaveBeenCalled();
        expect(revokeWriteSpy).not.toHaveBeenCalled();
        expect(app.wb.gitBranchLabel()).toBe('feat/wave5-clean');
        expect(app.explorerService.gitStatuses().get('src/main.ts')).toBe('modified');
        expect(app.explorerService.gitStatuses().get('src/conflict.ts')).toBe('conflict');

        // Close all projects -> clears stale gitBranchLabel, activeRunConfig, gitStatuses & allows re-hydration
        app.wb.gitBranchLabel.set('feature/stale-branch');
        await app.closeAllProjects();
        fixture.detectChanges();

        expect(app.wb.gitBranchLabel()).toBe('');
        expect(app.wb.activeRunConfig()).toBe('');
        expect(app.explorerService.gitStatuses().size).toBe(0);

        // Re-opening the exact same project must hydrate desktop services again
        codeHydrateSpy.mockClear();
        await app.wb.loadProjectAtPath('/projects/alpha', false);
        fixture.detectChanges();
        await new Promise((r) => setTimeout(r, 25));
        expect(codeHydrateSpy).toHaveBeenCalledWith('/projects/alpha');

        // Multi-root attach + switchToOpenProject keeps both projects open
        await app.wb.loadProjectAtPath('/projects/beta', true);
        expect(app.explorerService.openProjects().length).toBe(2);
        const alpha = app.explorerService
          .openProjects()
          .find((p) => p.rootPath === '/projects/alpha');
        expect(alpha).toBeTruthy();
        await app.wb.switchToOpenProject(alpha!.id);
        expect(app.explorerService.openProjects().length).toBe(2);
        expect(app.explorerService.activeProject()?.rootPath).toBe('/projects/alpha');

        // Closing single last project closes open buffers & resets state
        const explorer = TestBed.inject(ProjectExplorerService);
        expect(explorer.openProjects().length).toBe(2);
        await app.wb.closeActiveProject(alpha!.id, alpha!.name);
        expect(explorer.openProjects().length).toBe(1);
        const remaining = explorer.openProjects()[0];
        await app.wb.closeActiveProject(remaining.id, remaining.name);
        expect(explorer.openProjects().length).toBe(0);
        expect(app.wb.gitBranchLabel()).toBe('');
      } finally {
        if (prevDesktopDesc) {
          Object.defineProperty(backend, 'isDesktop', prevDesktopDesc);
        } else {
          delete (backend as unknown as Record<string, unknown>)['isDesktop'];
        }
        vi.restoreAllMocks();
      }
    });

    it('Prompt 067: switcherOpenTabs reflects real SuperEditor buffers, Switcher filter & input keys work cleanly, and Recent Locations records real navigation + protects input Delete & Cmd+Shift+E', async () => {
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [App],
      }).compileComponents();

      const fixture = TestBed.createComponent(App);
      fixture.detectChanges();
      await fixture.whenStable();
      const app = fixture.componentInstance;

      await app.wb
        .editorRef()
        ?.openBuffer('/workspace/custom/index.html', '<!doctype html>\n<h1>Hi</h1>\n');
      fixture.detectChanges();

      const tabs = app.wb.switcherOpenTabs();
      expect(tabs.some((tab) => tab.filePath === '/workspace/custom/index.html')).toBe(true);
      expect(app.wb.activeSwitcherTabId()).toBe(app.wb.activeEditorBuffer()?.id);

      // Selecting a tab from Switcher focuses that buffer in SuperEditor
      const firstTab = tabs[0];
      app.wb.onSwitcherTabSelected(firstTab);
      await fixture.whenStable();
      expect(app.wb.activeEditorBuffer()?.id).toBe(firstTab.id);

      // Editor navigation records real locations in ProductivityService
      const productivity = TestBed.inject(ProductivityService);
      productivity.clearRecentLocations();
      app.wb.onActiveEditorFrameChange({
        totalLines: 20,
        firstLine: 1,
        firstCol: 0,
        lineEnding: 'lf',
        encoding: 'utf8',
        dirty: true,
        language: 'html',
        indentStyle: { useTabs: false, size: 2 },
        caret: { line: 8, column: 3 },
        carets: [{ anchor: { line: 8, column: 3 }, head: { line: 8, column: 3 } }],
        lines: [
          { lineNumber: 7, text: '<div>', displayWidth: 5 },
          { lineNumber: 8, text: '  <span>Recorded</span>', displayWidth: 23 },
          { lineNumber: 9, text: '</div>', displayWidth: 6 },
        ],
        spans: [],
        decorations: [],
        colors: [],
      });
      expect(productivity.recentLocations().length).toBeGreaterThan(0);
      expect(productivity.recentLocations()[0].line).toBe(8);
      expect(productivity.recentLocations()[0].changed).toBe(true);
      expect(
        productivity.recentLocations()[0].snippetLines.some((l) => l.text.includes('Recorded')),
      ).toBe(true);

      // SwitcherModalComponent: initial selection index 1 on open, index 0 on filter, input keys protected
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [SwitcherModalComponent],
      }).compileComponents();
      const swFixture = TestBed.createComponent(SwitcherModalComponent);
      const sw = swFixture.componentInstance;
      swFixture.componentRef.setInput('openTabs', [
        { id: 'b1', title: 'alpha.ts', filePath: '/p/alpha.ts', relPath: 'alpha.ts' },
        { id: 'b2', title: 'beta.ts', filePath: '/p/beta.ts', relPath: 'beta.ts' },
        { id: 'b3', title: 'alpha-two.ts', filePath: '/p/alpha-two.ts', relPath: 'alpha-two.ts' },
      ]);
      swFixture.componentRef.setInput('activeTabId', 'b1');
      swFixture.componentRef.setInput('open', true);
      swFixture.detectChanges();
      await Promise.resolve();

      expect(sw.selectedTabIndex()).toBe(1);
      const swInput = swFixture.nativeElement.querySelector(
        '.dc-switcher-input',
      ) as HTMLInputElement;
      swInput.focus();
      swInput.value = 'alpha';
      swInput.dispatchEvent(new Event('input'));
      swFixture.detectChanges();

      // Filter must keep selection at index 0 (first match), NOT jump to index 1
      expect(sw.filteredTabs().length).toBe(2);
      expect(sw.selectedTabIndex()).toBe(0);

      // ArrowLeft and Delete inside filter input must NOT switch column or close tab
      const closedTabs: string[] = [];
      sw.tabClosed.subscribe((t) => closedTabs.push(t.id));
      const arrowLeft = new KeyboardEvent('keydown', { key: 'ArrowLeft', cancelable: true });
      swInput.dispatchEvent(arrowLeft);
      expect(arrowLeft.defaultPrevented).toBe(false);
      expect(sw.activeColumn()).toBe('tabs');

      const delKey = new KeyboardEvent('keydown', { key: 'Delete', cancelable: true });
      swInput.dispatchEvent(delKey);
      expect(delKey.defaultPrevented).toBe(false);
      expect(closedTabs).toEqual([]);

      // RecentLocationsComponent: Delete inside filter input does not remove cards; Cmd+Shift+E toggles Changed Only
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [RecentLocationsComponent],
      }).compileComponents();
      const rlFixture = TestBed.createComponent(RecentLocationsComponent);
      const rlProd = TestBed.inject(ProductivityService);
      rlProd.clearRecentLocations();
      rlProd.recordLocation({ filePath: '/p/one.ts', line: 5, changed: false });
      rlProd.recordLocation({ filePath: '/p/two.ts', line: 12, changed: true });
      rlFixture.componentRef.setInput('open', true);
      rlFixture.detectChanges();
      await Promise.resolve();

      const rlInput = rlFixture.nativeElement.querySelector('.dc-recent-input') as HTMLInputElement;
      rlInput.focus();
      const rlDel = new KeyboardEvent('keydown', { key: 'Delete', cancelable: true });
      rlInput.dispatchEvent(rlDel);
      expect(rlDel.defaultPrevented).toBe(false);
      expect(rlProd.recentLocations().length).toBe(2);

      const cmdShiftE = new KeyboardEvent('keydown', {
        key: 'E',
        metaKey: true,
        shiftKey: true,
        cancelable: true,
      });
      rlInput.dispatchEvent(cmdShiftE);
      expect(rlProd.recentLocationsChangedOnly()).toBe(true);
      expect(rlFixture.componentInstance.locations().length).toBe(1);
    });

    it('Prompt 068: Left dock renders activated primaryTool (docker) even while secondaryToolId split is active', async () => {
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

      layout.toggleSideDock('left', 'bookmarks');
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();
      expect(host.querySelector('dc-bookmarks-panel')).toBeTruthy();
    });

    it('Prompt 069: TerminalPaneViewportComponent, StructuredEditorComponent Markdown preview, and SettingsKeymapPageComponent render cleanly with compact non-overflowing keymap columns', async () => {
      // 1. TerminalPaneViewportComponent mounts .tpv-xterm-host
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [TerminalPaneViewportComponent],
      }).compileComponents();
      const termFixture = TestBed.createComponent(TerminalPaneViewportComponent);
      termFixture.componentRef.setInput('sessionId', 'sess-test-1');
      termFixture.componentRef.setInput('cwd', '/workspace/demo');
      termFixture.detectChanges();
      expect(termFixture.nativeElement.querySelector('.tpv-xterm-host')).toBeTruthy();

      // 2. StructuredEditorComponent renders sanitized Markdown preview in .se-md-preview
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [StructuredEditorComponent],
      }).compileComponents();
      const seFixture = TestBed.createComponent(StructuredEditorComponent);
      seFixture.componentRef.setInput('mode', 'markdown');
      seFixture.componentRef.setInput('layout', 'preview');
      seFixture.componentRef.setInput('fileName', 'README.md');
      seFixture.componentRef.setInput(
        'content',
        '# Heading\n\nParagraph with `code`.\n\n```ts\nconst x = 1;\n```',
      );
      seFixture.detectChanges();
      await seFixture.whenStable();
      const mdPreview = seFixture.nativeElement.querySelector(
        '.se-md-preview',
      ) as HTMLElement | null;
      expect(mdPreview).toBeTruthy();
      expect(mdPreview?.querySelector('h1')?.textContent).toContain('Heading');
      expect(mdPreview?.querySelector('pre')).toBeTruthy();

      // 3. SettingsKeymapPageComponent column widths fit without horizontal overflow (<= 560px)
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [SettingsKeymapPageComponent],
      }).compileComponents();
      const kmFixture = TestBed.createComponent(SettingsKeymapPageComponent);
      kmFixture.detectChanges();
      const km = kmFixture.componentInstance;
      const model = km.tableModel();
      const totalWidth = Array.from({ length: model.getColumnCount() }, (_, i) =>
        model.getColumnWidth(i),
      ).reduce((acc, w) => acc + w, 0);
      expect(totalWidth).toBeLessThanOrEqual(560);
      expect(kmFixture.nativeElement.querySelector('.dc-keymap-grid-wrap')).toBeTruthy();
    });

    it('Prompt 070: ShellConsoleComponent syncs initialCwd, runs commands in target cwd with defaultProfileId, guards Ctrl+F in alternate-screen TUI, preserves custom labels, and autofocuses inline rename', async () => {
      let sessionSeq = 1;
      const onChunkBySession = new Map<
        string,
        (chunk: {
          sessionId: string;
          raw: string;
          spans: readonly never[];
          exited: boolean;
          exitCode?: number;
        }) => void
      >();
      const spawnSession = vi
        .fn()
        .mockImplementation(
          async (
            req: { profileId?: string; cwd?: string },
            onChunk: (c: {
              sessionId: string;
              raw: string;
              spans: readonly never[];
              exited: boolean;
              exitCode?: number;
            }) => void,
          ) => {
            const sid = `pty-${sessionSeq++}`;
            onChunkBySession.set(sid, onChunk);
            return {
              sessionId: sid,
              profileId: req.profileId ?? 'zsh',
              title: req.profileId ?? 'zsh',
              cwd: req.cwd ?? '/project-a',
              cols: 80,
              rows: 24,
            };
          },
        );
      const writeInput = vi.fn().mockResolvedValue(undefined);
      const mockShellBackend: ShellBackendApi = {
        detectProfiles: vi.fn().mockResolvedValue([
          {
            id: 'zsh',
            label: 'Zsh',
            kind: 'shell',
            command: '/bin/zsh',
            args: [],
            available: true,
            custom: false,
          },
          {
            id: 'bash',
            label: 'Bash',
            kind: 'shell',
            command: '/bin/bash',
            args: [],
            available: true,
            custom: false,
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
      fixture.componentRef.setInput('defaultProfileId', 'bash');
      fixture.componentRef.setInput('autoStart', false);
      fixture.detectChanges();
      await fixture.whenStable();

      const shell = fixture.componentInstance;
      await shell.launchProfileById('zsh', '/project-a');
      expect(spawnSession).toHaveBeenCalledTimes(1);

      // Switching workspace to /project-b -> openDefaultTab starts in /project-b with defaultProfileId 'bash'
      fixture.componentRef.setInput('initialCwd', '/project-b');
      fixture.detectChanges();
      await shell.openDefaultTab();
      const lastSpawnReq = spawnSession.mock.calls.at(-1)?.[0] as {
        cwd?: string;
        profileId?: string;
      };
      expect(lastSpawnReq.cwd).toBe('/project-b');
      expect(lastSpawnReq.profileId).toBe('bash');

      // runCommandInActiveTab with new cwd '/project-c' spawns a new tab in '/project-c' using defaultProfileId 'bash'
      await shell.runCommandInActiveTab('pnpm test', '/project-c');
      const projectCSpawn = spawnSession.mock.calls.find((call) => {
        const req = call[0] as { cwd?: string; profileId?: string };
        return req.cwd === '/project-c' && req.profileId === 'bash';
      });
      expect(projectCSpawn).toBeTruthy();

      // Custom command tab preserves its explicit label (never overwritten with 'Local')
      await shell.openCommandTab(
        'Docker: api',
        'docker',
        ['exec', '-it', 'api', '/bin/sh'],
        '/project-c',
      );
      expect(shell.activeTab()?.title).toBe('Docker: api');

      // Alternate screen TUI: Ctrl+F must NOT open terminal scrollback search
      const activeSid = shell.activeTab()!.primary.sessionId;
      fixture.detectChanges();
      onChunkBySession.get(activeSid)?.({
        sessionId: activeSid,
        raw: '\x1b[?1049hVIM',
        spans: [],
        exited: false,
      });
      fixture.detectChanges();
      const ctrlF = new KeyboardEvent('keydown', { key: 'f', ctrlKey: true, cancelable: true });
      shell.onHostKeydown(ctrlF);
      expect(shell.searchOpen()).toBe(false);
      expect(ctrlF.defaultPrevented).toBe(false);

      // Inline tab rename autofocuses input
      shell.startRenameById(shell.activeTab()!.id);
      fixture.detectChanges();
      await Promise.resolve();
      const renameInput = fixture.nativeElement.querySelector(
        '.shell-tab-rename-input',
      ) as HTMLInputElement | null;
      expect(renameInput).toBeTruthy();
      expect(document.activeElement).toBe(renameInput);
    });

    it('Prompt 071: DatabaseService.initialize() does not auto-execute DEFAULT_SQL_CONSOLE against a live connection, runs cursor/selected SQL, and deduplicates dialect suffix', async () => {
      const executeQuery = vi.fn().mockResolvedValue({
        columns: ['ok'],
        rows: [[{ type: 'integer', value: 1 }]],
        totalRowsReturned: 1,
        truncated: false,
        elapsedMs: 1,
        affectedRows: 0,
      });
      const mockDbApi: DatabaseBackendApi = {
        listConnections: vi.fn().mockResolvedValue([
          {
            id: 'prod-sqlite',
            name: 'Production Local (SQLite)',
            dialect: 'sqlite',
            pathOrHost: '/tmp/prod.db',
          },
          {
            id: 'staging-pg',
            name: 'Staging Analytics',
            dialect: 'postgres',
            pathOrHost: 'localhost',
          },
        ]),
        saveConnection: vi.fn().mockResolvedValue([]),
        removeConnection: vi.fn().mockResolvedValue([]),
        testConnection: vi.fn().mockResolvedValue({
          ok: true,
          dialect: 'sqlite',
          elapsedMs: 1,
          message: 'ok',
        }),
        introspectSchema: vi.fn().mockResolvedValue({
          connectionId: 'prod-sqlite',
          tables: [],
        }),
        executeQuery,
        formatSql: vi.fn().mockImplementation(async (sql: string) => sql),
        exportResult: vi.fn().mockResolvedValue(''),
      };

      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [DatabaseStudioComponent],
        providers: [{ provide: DATABASE_BACKEND_API, useValue: mockDbApi }],
      }).compileComponents();

      const db = TestBed.inject(DatabaseService);
      expect(db.usingBrowserFake()).toBe(false);
      expect(db.sqlText()).not.toContain('FROM projects');
      expect(db.sqlText()).not.toContain('v_recent_builds');
      expect(db.expandedTables().size).toBe(0);

      await db.initialize();
      expect(executeQuery).not.toHaveBeenCalled();

      // Connection option label deduplication
      expect(
        formatConnectionOptionLabel({ name: 'Workspace Metrics (SQLite)', dialect: 'sqlite' }),
      ).toBe('Workspace Metrics (SQLite)');
      expect(formatConnectionOptionLabel({ name: 'Staging Analytics', dialect: 'postgres' })).toBe(
        'Staging Analytics (PostgreSQL)',
      );

      // Mount DatabaseStudioComponent and verify rendered <select> + selection/cursor execution
      const fixture = TestBed.createComponent(DatabaseStudioComponent);
      fixture.componentRef.setInput('autoInitialize', false);
      fixture.detectChanges();

      const options = Array.from(
        (fixture.nativeElement as HTMLElement).querySelectorAll('#dc-db-connection-select option'),
      ).map((opt) => (opt.textContent ?? '').trim());
      expect(options).toEqual(['Production Local (SQLite)', 'Staging Analytics (PostgreSQL)']);
      expect(options[0]).not.toContain('(SQLite) (SQLite)');

      const twoStatements = 'SELECT 1 AS first_stmt;\n\nSELECT 2 AS second_stmt;';
      db.setSqlText(twoStatements);
      fixture.detectChanges();

      const textarea = (fixture.nativeElement as HTMLElement).querySelector(
        '#dc-sql-editor',
      ) as HTMLTextAreaElement;
      expect(textarea).toBeTruthy();

      // 1. Caret inside statement #2 executes statement #2 (not statement #1)
      const secondIdx = twoStatements.indexOf('SELECT 2');
      textarea.setSelectionRange(secondIdx + 4, secondIdx + 4);
      await fixture.componentInstance.runSelectedOrCurrent();
      expect(executeQuery).toHaveBeenCalledTimes(1);
      expect(executeQuery.mock.calls[0]?.[1]).toBe('SELECT 2 AS second_stmt');

      // 2. Explicit text selection executes the exact selected SQL
      const selectedSql = 'SELECT 2 AS second_stmt';
      textarea.setSelectionRange(secondIdx, secondIdx + selectedSql.length);
      await fixture.componentInstance.runSelectedOrCurrent();
      expect(executeQuery).toHaveBeenCalledTimes(2);
      expect(executeQuery.mock.calls[1]?.[1]).toBe(selectedSql);

      // Pure helper check for comments & semicolons
      expect(resolveSqlStatementAtSelection(twoStatements, 5, 5)).toBe('SELECT 1 AS first_stmt');
      expect(resolveSqlStatementAtSelection(twoStatements, secondIdx + 8, secondIdx + 8)).toBe(
        'SELECT 2 AS second_stmt',
      );
    });

    it('Prompt 072: GitBrowser resets state across repo switch & non-git folders, saves inline working diffs, shows Changelist/Shelf errors visibly, and generates unique fake hashes', async () => {
      // 1. InMemoryGitBackend generates unique 7-char shortHashes across all seeded commits
      const fakeGit = new InMemoryGitBackend();
      const seededRows = await fakeGit.logCommits('/workspace/repo-a', { limit: 100 });
      expect(seededRows.length).toBeGreaterThan(5);
      const uniqueShortHashes = new Set(seededRows.map((r) => r.commit.shortHash));
      expect(uniqueShortHashes.size).toBe(seededRows.length);

      // 2. Repo switch A -> B clears filters, knownAuthors, diffs, commitMessage, and non-git shows empty state cleanly
      const getStatus = vi.fn().mockImplementation(async (repo: string) => {
        if (repo === '/not-a-git-repo') {
          throw new Error('fatal: not a git repository');
        }
        return {
          branch: repo === '/repo-a' ? 'feat/repo-a' : 'main',
          headHash:
            repo === '/repo-a'
              ? 'aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111'
              : 'bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222',
          detached: false,
          ahead: 0,
          behind: 0,
          files:
            repo === '/repo-a'
              ? [{ path: 'src/a.ts', status: 'modified' as const, staged: false, unstaged: true }]
              : [],
          hasConflicts: false,
        };
      });
      const logCommits = vi.fn().mockImplementation(async (repo: string) => {
        if (repo === '/not-a-git-repo') {
          throw new Error('fatal: not a git repository');
        }
        return [
          {
            commit: {
              hash:
                repo === '/repo-a'
                  ? 'aaaa1111aaaa1111aaaa1111aaaa1111aaaa1111'
                  : 'bbbb2222bbbb2222bbbb2222bbbb2222bbbb2222',
              shortHash: repo === '/repo-a' ? 'aaaa111' : 'bbbb222',
              author: repo === '/repo-a' ? 'Alice RepoA' : 'Bob RepoB',
              timestamp: '2026-12-05T10:00:00Z',
              subject: repo === '/repo-a' ? 'Repo A commit' : 'Repo B commit',
              parents: [],
              refs: [repo === '/repo-a' ? 'feat/repo-a' : 'main'],
              lane: 0,
            },
            lane: 0,
            colorIndex: 0,
            edges: [],
            activeLanes: [0],
          },
        ];
      });
      const mockGitApi: GitBackendApi = {
        getStatus,
        logCommits,
        getCommitDetail: vi.fn().mockImplementation(async (_repo: string, hash: string) => ({
          commit: {
            hash,
            shortHash: hash.slice(0, 7),
            author: 'Author',
            timestamp: '2026-12-05T10:00:00Z',
            subject: 'Subject',
            parents: [],
            refs: [],
            lane: 0,
          },
          authorEmail: 'author@example.com',
          body: '',
          changedFiles: [],
        })),
        getCommitFileDiff: vi.fn().mockResolvedValue({
          path: 'src/a.ts',
          leftLabel: 'HEAD',
          rightLabel: 'Commit',
          leftContent: 'old',
          rightContent: 'new',
        }),
        getWorkingTreeFileDiff: vi.fn().mockResolvedValue({
          path: 'src/a.ts',
          leftLabel: 'HEAD: src/a.ts',
          rightLabel: 'Working Tree: src/a.ts',
          leftContent: 'const x = 1;',
          rightContent: 'const x = 2;',
        }),
        listBranchesAndTags: vi.fn().mockResolvedValue([]),
        checkoutBranch: vi.fn().mockResolvedValue(undefined),
        createBranch: vi.fn().mockResolvedValue(undefined),
        deleteBranch: vi.fn().mockResolvedValue(undefined),
        mergeBranch: vi.fn().mockResolvedValue({
          merged: true,
          hasConflicts: false,
          conflictingFiles: [],
          output: 'ok',
        }),
        stageFile: vi.fn().mockResolvedValue(undefined),
        unstageFile: vi.fn().mockResolvedValue(undefined),
        commit: vi.fn().mockResolvedValue('cccc333'),
        push: vi.fn().mockResolvedValue('ok'),
        listWorktrees: vi.fn().mockResolvedValue([]),
        addWorktree: vi.fn().mockResolvedValue({
          path: '/wt',
          headHash: 'aaaa111',
          isBare: false,
          isMain: false,
          isDetached: false,
        }),
        removeWorktree: vi.fn().mockResolvedValue(undefined),
        stashPush: vi.fn().mockResolvedValue(undefined),
        stashList: vi.fn().mockResolvedValue([]),
        stashPop: vi.fn().mockResolvedValue(undefined),
        createPatch: vi.fn().mockResolvedValue('diff --git'),
        blameFile: vi.fn().mockResolvedValue([]),
        fileHistory: vi.fn().mockResolvedValue([]),
        gutterDiffHunks: vi.fn().mockResolvedValue([]),
        readFileAtRevision: vi.fn().mockRejectedValue(new Error('not used by this test')),
        diffPathAgainstRev: vi.fn().mockResolvedValue([]),
        stashShowPatch: vi.fn().mockRejectedValue(new Error('not used by this test')),
        pushPreview: vi.fn().mockRejectedValue(new Error('not used by this test')),
        repoContextSummary: vi.fn().mockRejectedValue(new Error('not used by this test')),
        buildRemoteWebUrl: vi.fn().mockRejectedValue(new Error('not used by this test')),
        abortOperation: vi.fn().mockResolvedValue(null),
        // Prompt 034: the clone methods are required members of the contract.
        startClone: vi.fn().mockRejectedValue(new Error('not used by this test')),
        cancelClone: vi.fn().mockResolvedValue(false),
        validateCloneTarget: vi.fn().mockRejectedValue(new Error('not used by this test')),
        defaultCloneDirectory: vi.fn().mockRejectedValue(new Error('not used by this test')),
        pickCloneDirectory: vi.fn().mockResolvedValue(null),
        authorizeCloneParent: vi.fn().mockResolvedValue(false),
        listCloneParents: vi.fn().mockResolvedValue([]),
        revokeCloneParent: vi.fn().mockResolvedValue([]),
        cloneUrlHistory: vi.fn().mockResolvedValue([]),
        clearCloneUrlHistory: vi.fn().mockResolvedValue(undefined),
        // Prompt 035: hosting account methods are required members of the contract.
        listHostingAccounts: vi.fn().mockResolvedValue([]),
        discoverCliHostingAccounts: vi.fn().mockResolvedValue([]),
        addTokenHostingAccount: vi.fn().mockRejectedValue(new Error('not used by this test')),
        addCliHostingAccount: vi.fn().mockRejectedValue(new Error('not used by this test')),
        removeHostingAccount: vi.fn().mockResolvedValue(undefined),
        revalidateHostingAccount: vi.fn().mockRejectedValue(new Error('not used by this test')),
        listHostingRepositories: vi.fn().mockResolvedValue({ items: [] }),
        listRemotes: vi.fn().mockResolvedValue([]),
        suggestCommitMessage: vi.fn().mockResolvedValue('chore: update'),
        loadChangelists: vi.fn().mockRejectedValue(new Error('Shelf storage read failed')),
        listPullRequests: vi.fn().mockResolvedValue([]),
      };

      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [GitBrowserComponent, GitAdvancedPanelsComponent],
        providers: [{ provide: GIT_BACKEND_API, useValue: mockGitApi }],
      }).compileComponents();

      const fixture = TestBed.createComponent(GitBrowserComponent);
      fixture.componentRef.setInput('repoPath', '/repo-a');
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      const gb = fixture.componentInstance;
      gb.filterText.set('stale-query');
      gb.filterAuthor.set('Alice RepoA');
      gb.commitMessage.set('wip: repo-a');
      gb.setTab('commit');
      await gb.inspectWorkingFile('src/a.ts');
      fixture.detectChanges();

      // Inline working diff binds full rightPath and emits saveFileRequested with resolved path
      const savedEvents: FileCompareSaveEvent[] = [];
      gb.saveFileRequested.subscribe((ev) => savedEvents.push(ev));
      expect(gb.resolveWorkingFileFullPath('src/a.ts')).toBe('/repo-a/src/a.ts');
      gb.onWorkingCompareSave({
        side: 'right',
        path: '/repo-a/src/a.ts',
        content: 'const x = 42;',
      });
      expect(savedEvents).toEqual([
        { side: 'right', path: '/repo-a/src/a.ts', content: 'const x = 42;' },
      ]);

      // Switch Repo A -> Repo B resets filters, knownAuthors, commitMessage, activeWorkingDiff
      fixture.componentRef.setInput('repoPath', '/repo-b');
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      expect(gb.filterText()).toBe('');
      expect(gb.filterAuthor()).toBe('');
      expect(gb.commitMessage()).toBe('');
      expect(gb.activeWorkingDiff()).toBeNull();
      expect(gb.knownAuthors()).not.toContain('Alice RepoA');
      expect(gb.knownAuthors()).toContain('Bob RepoB');

      // Non-Git folder renders empty state without unhandled rejection
      fixture.componentRef.setInput('repoPath', '/not-a-git-repo');
      fixture.detectChanges();
      await new Promise((r) => setTimeout(r, 0));
      fixture.detectChanges();

      expect(gb.isGitRepo()).toBe(false);
      expect((fixture.nativeElement as HTMLElement).textContent).toContain('Not a Git repository');

      // GitAdvancedPanelsComponent displays Changelist/Shelf errors visibly inside the changelists tab & clears on repo switch
      const advFixture = TestBed.createComponent(GitAdvancedPanelsComponent);
      advFixture.componentRef.setInput('panel', 'changelists');
      advFixture.componentRef.setInput('repoPath', '/repo-a');
      advFixture.detectChanges();
      await new Promise((r) => setTimeout(r, 0));
      advFixture.detectChanges();

      expect((advFixture.nativeElement as HTMLElement).textContent).toContain(
        'Shelf storage read failed',
      );
      advFixture.componentRef.setInput('repoPath', '');
      advFixture.detectChanges();
      expect(advFixture.componentInstance.panelStatus()).toBeNull();
      expect(advFixture.componentInstance.changelists().length).toBe(0);
    });

    it('Prompt 073: ProjectExplorer moves DOM focus across repeated ArrowDown + Enter, autofocuses inline prompts, wires context actions, and fixes Windows root parentDirOf', async () => {
      // 1. Windows root path parentDirOf edge cases
      expect(parentDirOf('C:')).toBe('');
      expect(parentDirOf('C:/')).toBe('');
      expect(parentDirOf('C:\\')).toBe('');
      expect(parentDirOf('C:/Users')).toBe('C:/');
      expect(parentDirOf('C:/Users/dev')).toBe('C:/Users');
      expect(parentDirOf('/workspace/src')).toBe('/workspace');

      // 2. Extension-aware buildRunFileCommand with safe quoting
      expect(buildRunFileCommand('/repo/my app/script.py')).toEqual({
        command: "python3 '/repo/my app/script.py'",
      });
      expect(buildRunFileCommand('/repo/app.ts')).toEqual({
        command: 'npx tsx /repo/app.ts',
      });
      expect(buildRunFileCommand('/repo/src/main.rs')).toEqual({
        command: 'cargo run',
      });
      expect(buildRunFileCommand('/repo/build.sh')).toEqual({
        command: 'sh /repo/build.sh',
      });
      expect('error' in buildRunFileCommand('/repo/notes.txt')).toBe(true);

      // 3. ProjectExplorer keyboard nav: repeated ArrowDown moves BOTH selectedPath and DOM focus, Enter opens selected row
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [ProjectExplorerComponent],
      }).compileComponents();

      const fixture = TestBed.createComponent(ProjectExplorerComponent);
      fixture.detectChanges();
      await new Promise((r) => setTimeout(r, 0));
      fixture.detectChanges();

      const pe = fixture.componentInstance;
      const rows = pe.visibleRows();
      expect(rows.length).toBeGreaterThanOrEqual(4);

      const firstItem = (fixture.nativeElement as HTMLElement).querySelector(
        '[role="treeitem"]',
      ) as HTMLElement;
      expect(firstItem).toBeTruthy();
      firstItem.focus();
      pe.explorer.selectPath(rows[0].node.path);
      fixture.detectChanges();

      for (let step = 0; step < 3; step += 1) {
        const activeEl = document.activeElement as HTMLElement;
        const activePath = activeEl?.getAttribute('data-row-path');
        const currentRow = rows.find((r) => r.node.path === activePath) ?? rows[step];
        pe.onRowKeydown(
          new KeyboardEvent('keydown', { key: 'ArrowDown', cancelable: true }),
          currentRow,
        );
        fixture.detectChanges();
        await Promise.resolve();
      }

      const expectedRow = rows[3];
      expect(pe.selectedPath()).toBe(expectedRow.node.path);
      expect((document.activeElement as HTMLElement)?.getAttribute('data-row-path')).toBe(
        expectedRow.node.path,
      );

      // Enter triggers fileOpened on the currently selected file row (never the original row 0)
      const fileRowIdx = rows.findIndex((r) => !r.node.isDir);
      expect(fileRowIdx).toBeGreaterThan(0);
      pe.explorer.selectPath(rows[fileRowIdx].node.path);
      fixture.detectChanges();
      const openedPaths: string[] = [];
      pe.fileOpened.subscribe((node) => openedPaths.push(node.path));
      pe.onRowKeydown(new KeyboardEvent('keydown', { key: 'Enter', cancelable: true }), rows[0]);
      expect(openedPaths).toEqual([rows[fileRowIdx].node.path]);

      // 4. Inline prompt ("New File") autofocuses #dc-explorer-prompt-input automatically
      pe.startCreateInSelection('newFile');
      fixture.detectChanges();
      await Promise.resolve();
      const promptInput = (fixture.nativeElement as HTMLElement).querySelector(
        '#dc-explorer-prompt-input',
      ) as HTMLInputElement | null;
      expect(promptInput).toBeTruthy();
      expect(document.activeElement).toBe(promptInput);

      // 5. Explorer findInFiles context action sets scopeKind='directory' + scopeDirectory on SearchReplaceService
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [App],
      }).compileComponents();
      const appFixture = TestBed.createComponent(App);
      appFixture.detectChanges();
      const wb = appFixture.debugElement.injector.get(IdeWorkbenchController);
      wb.onExplorerAction({
        kind: 'findInFiles',
        projectId: 'p1',
        node: {
          path: '/workspace/dev-commander/crates/dc-core',
          relativePath: 'crates/dc-core',
          name: 'dc-core',
          isDir: true,
          isSymlink: false,
          size: 0,
          fileKind: 'directory',
          extension: null,
          isHidden: false,
          hasChildren: true,
          isExcluded: false,
          isIgnored: false,
          directoryMark: null,
        },
      });
      expect(wb.searchService.scopeKind()).toBe('directory');
      expect(wb.searchService.scopeDirectory()).toBe('/workspace/dev-commander/crates/dc-core');
      expect(wb.layoutService.bottomDock().activeToolId).toBe('find');
    });

    it('Prompt 074: LspService.applyQuickFix invokes backend.applyWorkspaceEdit, URI decoding prevents basename leaks, and intelligence cache hashes full document content', async () => {
      const applyWorkspaceEdit = vi.fn().mockResolvedValue(['file:///workspace/src/a.ts']);
      const requestInlayHints = vi
        .fn()
        .mockResolvedValue([
          { position: { line: 0, character: 6 }, label: ': number', kind: 'type' as const },
        ]);
      const mockLsp: LspBackendApi = {
        isDesktopLive: true,
        listServerStatuses: vi.fn().mockResolvedValue([]),
        restartServer: vi.fn().mockResolvedValue({
          kind: 'typeScript',
          name: 'TypeScript',
          state: 'ready',
          restartCount: 0,
          binaryPath: null,
          workspaceRoot: '/workspace',
          progress: null,
          message: null,
        }),
        getDiagnostics: vi.fn().mockResolvedValue([]),
        requestCompletion: vi.fn().mockResolvedValue([]),
        requestHover: vi.fn().mockResolvedValue(null),
        requestCodeActions: vi.fn().mockResolvedValue([]),
        requestInlayHints,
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
                  start: { line: 1, column: 1 },
                  end: { line: 2, column: 1 },
                },
                newText: '',
              },
            ],
          },
        },
      };

      await lsp.applyQuickFix(quickFix);
      expect(applyWorkspaceEdit).toHaveBeenCalledWith(quickFix.edit);

      // file:// URI decoding with %20 and Windows drive paths matches exact file and never leaks to same-basename sibling
      expect(
        sameFsPath('file:///Users/me/My%20App/src/a/index.ts', '/Users/me/My App/src/a/index.ts'),
      ).toBe(true);
      expect(
        sameFsPath('file:///Users/me/My%20App/src/a/index.ts', '/Users/me/My App/src/b/index.ts'),
      ).toBe(false);
      expect(sameFsPath('file:///C:/My%20App/src/a/index.ts', 'C:\\My App\\src\\a\\index.ts')).toBe(
        true,
      );
      expect(sameFsPath('file:///C:/My%20App/src/a/index.ts', 'C:/My App/src/b/index.ts')).toBe(
        false,
      );

      // Same-length edit past char 64 invalidates LspEditorIntelligenceProvider inlay cache
      const provider = TestBed.inject(LspEditorIntelligenceProvider);
      // Let the provider's workspace-revision effect (which clears its caches) run first.
      TestBed.tick();
      const prefix = 'const a = 1; '.repeat(6); // > 64 chars
      const doc1 = `${prefix}const tail = 100;`;
      const doc2 = `${prefix}const tail = 200;`;
      expect(doc1.length).toBe(doc2.length);
      expect(doc1.slice(0, 64)).toBe(doc2.slice(0, 64));

      provider.provideInlayHints(doc1, 'typeScript', '/workspace/src/a.ts');
      expect(requestInlayHints).toHaveBeenCalledTimes(1);
      // The changed document is noticed (hash differs); its re-request is debounced.
      provider.provideInlayHints(doc2, 'typeScript', '/workspace/src/a.ts');
      await new Promise((r) => setTimeout(r, LSP_DECORATION_REFRESH_DELAY_MS + 50));
      expect(requestInlayHints).toHaveBeenCalledTimes(2);
    });

    it('Prompt 074: MarketplaceService.workspaceTrusted stays synchronized with Restricted Mode and blocks elevated installs', async () => {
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

      // Elevated extension requiring fs:write / process:spawn must be blocked in Restricted Mode
      const elevated = marketplace
        .listings()
        .find((item) => item.permissions.some((p) => p === 'fs:write' || p === 'process:spawn'));
      expect(elevated).toBeTruthy();
      const res = marketplace.installListing(elevated!.id);
      expect(res.ok).toBe(false);
      expect(res.message.toLowerCase()).toContain('restricted mode');
    });

    it('Prompt 075: Search Everywhere refreshes files via shortcut, closes on 1x Escape with query, Find in Files submits once + searches Open Files, and QuickNav preserves button Enter', async () => {
      // 1. ActionCatalog navigate.searchEverywhere refreshes workspace files just like toolbar click
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [App],
      }).compileComponents();

      const fixture = TestBed.createComponent(App);
      fixture.detectChanges();
      const app = fixture.componentInstance;
      const catalog = TestBed.inject(ActionCatalogService);
      const refreshSpy = vi.spyOn(app.wb, 'refreshPaletteWorkspaceFiles');

      catalog.execute('navigate.searchEverywhere');
      expect(app.wb.commandPaletteOpen()).toBe(true);
      expect(refreshSpy).toHaveBeenCalled();

      // 2. CommandPaletteComponent closes on a single Escape even when query text is typed
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [CommandPaletteComponent],
      }).compileComponents();
      const palFixture = TestBed.createComponent(CommandPaletteComponent);
      palFixture.componentRef.setInput('open', true);
      palFixture.detectChanges();
      let closedCount = 0;
      palFixture.componentInstance.closed.subscribe(() => {
        closedCount += 1;
      });
      palFixture.componentInstance.query.set('index.html');
      const escEvent = new KeyboardEvent('keydown', { key: 'Escape', cancelable: true });
      palFixture.componentInstance.onKeydown(escEvent);
      expect(escEvent.defaultPrevented).toBe(true);
      expect(closedCount).toBeGreaterThanOrEqual(1);
      expect(palFixture.componentInstance.query()).toBe('');

      // 3. FindInFilesComponent: Enter in form calls search() exactly ONCE & Scope 'openFiles' passes open buffer paths
      const searchWorkspace = vi.fn().mockResolvedValue({
        filesSearched: 1,
        totalHits: 0,
        elapsedMs: 1,
        truncated: false,
        cancelled: false,
      });
      const mockSearchApi: WorkspaceSearchApi = {
        isBrowserFake: false,
        searchWorkspace,
        previewReplaceInFiles: vi.fn().mockResolvedValue([]),
        replaceInFiles: vi.fn().mockResolvedValue({
          filesModified: 0,
          totalReplacements: 0,
          historySnapshotIds: [],
        }),
        listWorkspaceFiles: vi.fn().mockResolvedValue([]),
        listBookmarks: vi.fn().mockResolvedValue([]),
        toggleBookmark: vi.fn().mockResolvedValue(null),
        setBookmarkMnemonic: vi.fn(),
        removeBookmark: vi.fn().mockResolvedValue(false),
      };

      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [FindInFilesComponent, QuickNavComponent],
        providers: [{ provide: WORKSPACE_SEARCH_API, useValue: mockSearchApi }],
      }).compileComponents();

      const searchSvc = TestBed.inject(SearchReplaceService);
      // Desktop/real backend must NOT leak fake recentFiles
      expect(searchSvc.recentFiles().length).toBe(0);

      const findFixture = TestBed.createComponent(FindInFilesComponent);
      findFixture.detectChanges();
      searchSvc.query.set('hello');
      searchSvc.scopeKind.set('openFiles');
      searchSvc.openFiles.set(['/repo/src/open.ts']);
      findFixture.detectChanges();

      const form = (findFixture.nativeElement as HTMLElement).querySelector(
        'form.dc-find-controls',
      ) as HTMLFormElement;
      form.dispatchEvent(new Event('submit', { cancelable: true }));
      await Promise.resolve();
      expect(searchWorkspace).toHaveBeenCalledTimes(1);
      const passedOpts = searchWorkspace.mock.calls[0]?.[1] as {
        scope: { kind: string; value?: readonly string[] };
      };
      expect(passedOpts.scope).toEqual({ kind: 'openFiles', value: ['/repo/src/open.ts'] });

      // 4. QuickNavComponent: Enter pressed while focus is on a mode button does NOT hijack Enter into selectRow
      const navFixture = TestBed.createComponent(QuickNavComponent);
      navFixture.componentRef.setInput('open', true);
      navFixture.detectChanges();
      const navigated: unknown[] = [];
      navFixture.componentInstance.navigate.subscribe((t) => navigated.push(t));
      const modeBtn = (navFixture.nativeElement as HTMLElement).querySelector(
        'button[role="tab"]',
      ) as HTMLButtonElement;
      expect(modeBtn).toBeTruthy();
      const enterOnBtn = new KeyboardEvent('keydown', {
        key: 'Enter',
        bubbles: true,
        cancelable: true,
      });
      modeBtn.dispatchEvent(enterOnBtn);
      expect(enterOnBtn.defaultPrevented).toBe(false);
      expect(navigated.length).toBe(0);
    });

    it('Prompt 076: navigateMatch scrolls off-screen hits, editor popups autofocus and close on Escape/outside-click, SVG copy notice matches, StructuredEditor preserves editor instance, and Inline Blame syncs two-way', async () => {
      // 1. SuperEditorComponent.navigateMatch() scrolls primaryFirstLine to off-screen match on line 140
      const lines150 = Array.from({ length: 150 }, (_, idx) =>
        idx === 139 ? 'const TARGET_MATCH_140 = 140;' : `const line${idx + 1} = ${idx + 1};`,
      ).join('\n');
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useFactory: () => new InMemoryEditorBackend() }],
      }).compileComponents();
      const edFixture = TestBed.createComponent(SuperEditorComponent);
      edFixture.componentRef.setInput('initialBuffers', [
        {
          id: 'long-buf',
          title: 'long.ts',
          path: '/repo/long.ts',
          text: lines150,
          language: 'typeScript',
        },
      ]);
      edFixture.detectChanges();
      await new Promise((r) => setTimeout(r, 0));
      edFixture.detectChanges();
      const ed = edFixture.componentInstance;
      expect(ed.primaryFirstLine()).toBe(1);
      ed.onSearchQueryValue('TARGET_MATCH_140');
      await new Promise((r) => setTimeout(r, 0));
      await ed.navigateMatch(0);
      expect(ed.primaryFirstLine()).toBeGreaterThan(80);

      // 2. SuperEditor Escape closes activeColorPicker, signatureHelp, and activeHunkPeek
      const imeEl = (edFixture.nativeElement as HTMLElement).querySelector(
        'textarea.se-ime-capture',
      ) as HTMLTextAreaElement;
      expect(imeEl).toBeTruthy();

      ed.activeColorPicker.set({
        lineNumber: 1,
        startCol: 0,
        endCol: 7,
        hex: '#2563eb',
        raw: '#2563eb',
      });
      imeEl.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      expect(ed.activeColorPicker()).toBeNull();

      ed.signatureHelp.set({
        signatures: [{ label: 'fn(a: number): void', parameters: ['a: number'] }],
        activeSignature: 0,
        activeParameter: 0,
      });
      imeEl.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      expect(ed.signatureHelp()).toBeNull();

      ed.activeHunkPeek.set({
        kind: 'modified',
        startLine: 1,
        endLine: 1,
        originalLines: ['old'],
      });
      imeEl.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      expect(ed.activeHunkPeek()).toBeNull();

      // 3. EditorFloatingOverlaysComponent autofocuses Inline Rename & Code Actions and closes on Escape
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [
          EditorFloatingOverlaysComponent,
          EditorClipboardPopupComponent,
          EditorColorPickerComponent,
          EditorSvgPreviewComponent,
          StructuredEditorComponent,
        ],
      }).compileComponents();

      const ovFixture = TestBed.createComponent(EditorFloatingOverlaysComponent);
      ovFixture.componentRef.setInput('inlineRenameOpen', true);
      ovFixture.componentRef.setInput('inlineRenameDraft', 'mySymbol');
      ovFixture.detectChanges();
      await Promise.resolve();
      const renameInput = (ovFixture.nativeElement as HTMLElement).querySelector(
        '.se-rename-input',
      ) as HTMLInputElement;
      expect(renameInput).toBeTruthy();
      expect(document.activeElement).toBe(renameInput);
      let renameCanceled = 0;
      ovFixture.componentInstance.renameCanceled.subscribe(() => {
        renameCanceled += 1;
      });
      renameInput.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
      );
      expect(renameCanceled).toBe(1);

      ovFixture.componentRef.setInput('inlineRenameOpen', false);
      ovFixture.componentRef.setInput('codeActionsOpen', true);
      ovFixture.componentRef.setInput('codeActions', [
        { id: 'fix.1', title: 'Add missing import', category: 'quickfix' },
      ]);
      ovFixture.detectChanges();
      await Promise.resolve();
      const caItem = (ovFixture.nativeElement as HTMLElement).querySelector(
        '.se-ca-item',
      ) as HTMLButtonElement;
      expect(caItem).toBeTruthy();
      expect(document.activeElement).toBe(caItem);
      let caClosed = 0;
      ovFixture.componentInstance.codeActionsClosed.subscribe(() => {
        caClosed += 1;
      });
      caItem.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
      );
      expect(caClosed).toBe(1);

      // 4. EditorClipboardPopupComponent autofocuses filter input and closes on Escape
      const clipFixture = TestBed.createComponent(EditorClipboardPopupComponent);
      clipFixture.componentRef.setInput('entries', [
        { id: 'c1', text: 'hello world', preview: 'hello world', lineCount: 1, wholeLine: false },
      ]);
      clipFixture.detectChanges();
      await Promise.resolve();
      const clipInput = (clipFixture.nativeElement as HTMLElement).querySelector(
        '.ov-clip-filter',
      ) as HTMLInputElement;
      expect(document.activeElement).toBe(clipInput);
      let clipClosed = 0;
      clipFixture.componentInstance.closed.subscribe(() => {
        clipClosed += 1;
      });
      clipInput.dispatchEvent(
        new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }),
      );
      expect(clipClosed).toBe(1);

      // 5. EditorColorPickerComponent closes on Escape and outside pointerdown
      const cpFixture = TestBed.createComponent(EditorColorPickerComponent);
      cpFixture.componentRef.setInput('request', {
        lineNumber: 1,
        startCol: 0,
        endCol: 7,
        hex: '#2563eb',
        raw: '#2563eb',
      });
      cpFixture.detectChanges();
      await Promise.resolve();
      let cpClosed = 0;
      cpFixture.componentInstance.closed.subscribe(() => {
        cpClosed += 1;
      });
      document.dispatchEvent(new Event('pointerdown', { bubbles: true }));
      expect(cpClosed).toBe(1);

      // 6. EditorSvgPreviewComponent copy notice matches template check icon condition
      const svgFixture = TestBed.createComponent(EditorSvgPreviewComponent);
      svgFixture.componentRef.setInput('source', '<svg viewBox="0 0 10 10"><circle r="4"/></svg>');
      svgFixture.detectChanges();
      await svgFixture.componentInstance.onCopyDataUri();
      expect(svgFixture.componentInstance.actionNotice()).toBe('Copied Data URI');

      // 7. StructuredEditorComponent preserves single <dc-super-editor> across source <-> split <-> preview
      const structFixture = TestBed.createComponent(StructuredEditorComponent);
      structFixture.componentRef.setInput('mode', 'json');
      structFixture.componentRef.setInput('layout', 'split');
      structFixture.componentRef.setInput('content', '{"a": 1}');
      structFixture.detectChanges();
      await new Promise((r) => setTimeout(r, 0));
      const editorElBefore = (structFixture.nativeElement as HTMLElement).querySelector(
        'dc-super-editor',
      );
      expect(editorElBefore).toBeTruthy();
      structFixture.componentInstance.layout.set('source');
      structFixture.detectChanges();
      structFixture.componentInstance.layout.set('preview');
      structFixture.detectChanges();
      structFixture.componentInstance.layout.set('split');
      structFixture.detectChanges();
      const editorElAfter = (structFixture.nativeElement as HTMLElement).querySelector(
        'dc-super-editor',
      );
      expect(editorElAfter).toBe(editorElBefore);

      // 8. IdeWorkbenchController.onShowInlineBlameChange syncs settingsStore and clears blame when disabled
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [App],
      }).compileComponents();
      const appFixture = TestBed.createComponent(App);
      appFixture.detectChanges();
      const wb = appFixture.componentInstance.wb;
      expect(wb.settingsStore.committed().versionControl.showInlineBlame).toBe(false);
      wb.onShowInlineBlameChange(true);
      expect(wb.settingsStore.committed().versionControl.showInlineBlame).toBe(true);
      wb.onShowInlineBlameChange(false);
      expect(wb.settingsStore.committed().versionControl.showInlineBlame).toBe(false);
      expect(wb.activeEditorBlameAnnotations()).toEqual([]);
      appFixture.destroy();
    });

    it('Prompt 077: Color Scheme resolves valid hex for all 32 tokens, Keymap syncs filter & Escape, Stripe settings sync bidirectionally, and all 9 options reach runtime consumers', async () => {
      // 1. All 32 COLOR_SCHEME_TOKENS have a cssVar mapping and resolveTokenStyleToHex never returns var(...)
      expect(COLOR_SCHEME_TOKENS.length).toBeGreaterThanOrEqual(32);
      for (const token of COLOR_SCHEME_TOKENS) {
        expect(token.cssVar, `Missing cssVar on ${token.id}`).toBeTruthy();
        const style = resolveTokenStyleToHex(token.id, {});
        if (style.foreground !== null) {
          expect(style.foreground).toMatch(/^#[0-9a-f]{6}$/i);
          expect(style.foreground).not.toContain('var(');
        }
        if (style.background !== null) {
          expect(style.background).toMatch(/^#[0-9a-f]{6}$/i);
          expect(style.background).not.toContain('var(');
        }
      }
      expect(resolveCssColorToHex('#abc')).toBe('#aabbcc');
      expect(resolveCssColorToHex('rgb(37, 99, 235)')).toBe('#2563eb');

      // 2. Keymap filter updates selectedActionId to a visible row (or null when empty), and Escape clears search without closing Settings
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [SettingsDialogComponent, SettingsKeymapPageComponent],
      }).compileComponents();

      const actionCatalog = TestBed.inject(ActionCatalogService);
      const kmFixture = TestBed.createComponent(SettingsKeymapPageComponent);
      kmFixture.detectChanges();
      const km = kmFixture.componentInstance;
      expect(km.selectedActionId()).toBeTruthy();

      const allActions = actionCatalog.actions();
      const targetAction = allActions[allActions.length - 1];
      expect(targetAction).toBeTruthy();
      km.filterQuery.set(targetAction.id);
      kmFixture.detectChanges();
      expect(km.selectedActionId()).toBe(targetAction.id);

      km.filterQuery.set('___nonexistent_action___');
      kmFixture.detectChanges();
      expect(km.selectedActionId()).toBeNull();

      const kmEsc = new KeyboardEvent('keydown', {
        key: 'Escape',
        cancelable: true,
        bubbles: true,
      });
      km.onSearchKeydown(kmEsc);
      expect(kmEsc.defaultPrevented).toBe(true);
      expect(km.filterQuery()).toBe('');

      // SettingsDialog 1st Escape in non-empty search clears search without closing dialog
      const dlgFixture = TestBed.createComponent(SettingsDialogComponent);
      dlgFixture.componentRef.setInput('open', true);
      dlgFixture.detectChanges();
      let dlgClosed = 0;
      dlgFixture.componentInstance.closed.subscribe(() => {
        dlgClosed += 1;
      });
      dlgFixture.componentInstance.searchQuery.set('keymap');
      const dlgEsc = new KeyboardEvent('keydown', {
        key: 'Escape',
        cancelable: true,
        bubbles: true,
      });
      dlgFixture.componentInstance.onSearchEscape(dlgEsc);
      expect(dlgEsc.defaultPrevented).toBe(true);
      expect(dlgFixture.componentInstance.searchQuery()).toBe('');
      expect(dlgClosed).toBe(0);

      // 3. Tool-window stripe style & showToolWindowNames stay bidirectionally synchronized
      const settingsStore = TestBed.inject(SettingsStoreService);
      settingsStore.patchAppearance({ toolWindowStripeStyle: 'iconsAndLabels' });
      settingsStore.apply();
      expect(settingsStore.committed().appearance.showToolWindowNames).toBe(true);
      expect(document.documentElement.getAttribute('data-dc-stripe-style')).toBe('iconsAndLabels');
      expect(document.documentElement.getAttribute('data-dc-toolwindow-names')).toBe('true');

      settingsStore.patchAppearance({ showToolWindowNames: false });
      settingsStore.apply();
      expect(settingsStore.committed().appearance.toolWindowStripeStyle).toBe('iconsOnly');
      expect(document.documentElement.getAttribute('data-dc-stripe-style')).toBe('iconsOnly');
      expect(document.documentElement.getAttribute('data-dc-toolwindow-names')).toBe('false');

      // 4. All 9 previously dead runtime options reach their consumers
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [App],
      }).compileComponents();
      const appFixture = TestBed.createComponent(App);
      appFixture.detectChanges();
      const appStore = TestBed.inject(SettingsStoreService);
      const lsp = TestBed.inject(LspService);
      const db = TestBed.inject(DatabaseService);
      const ai = TestBed.inject(AiAssistantService);

      appStore.patchAppearance({ supportScreenReaders: true });
      appStore.patchEditorAppearance({
        tagTreeHighlighting: true,
        tagTreeLevels: 5,
        tagTreeOpacity: 0.4,
      });
      appStore.patchVersionControl({ signCommits: true });
      appStore.patchLanguagesAndTools({
        tsServerMode: 'disabled',
        sqlDefaultDialect: 'mysql',
        aiDefaultProvider: 'gemini-cli',
        aiInlineCompletionEnabled: false,
      });
      appStore.apply();
      appFixture.detectChanges();
      await Promise.resolve();

      expect(document.documentElement.getAttribute('data-dc-screen-reader')).toBe('true');
      expect(lsp.tsServerMode()).toBe('disabled');
      expect(db.defaultDialect()).toBe('mysql');
      expect(ai.preferredProviderSetting()).toBe('gemini-cli');

      // SuperEditor consumes inlineCompletionEnabled, screenReaderMode, and tagTreeHighlighting
      const edHost = (appFixture.nativeElement as HTMLElement).querySelector('dc-super-editor');
      expect(edHost?.getAttribute('data-screen-reader')).toBe('true');
      expect(edHost?.getAttribute('data-tag-tree')).toBe('true');
      expect(appFixture.componentInstance.wb.editorRef()?.inlineCompletionEnabled()).toBe(false);
      expect(appFixture.componentInstance.wb.editorRef()?.activeGhostText()).toBeNull();
      expect(appStore.committed().versionControl.signCommits).toBe(true);

      // GitBrowserComponent forwards signCommits to backend.commit()
      const commitSpy = vi.fn().mockResolvedValue('abc1234567890');
      const mockGit = new InMemoryGitBackend();
      mockGit.commit = commitSpy;
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [GitBrowserComponent],
        providers: [{ provide: GIT_BACKEND_API, useValue: mockGit }],
      }).compileComponents();
      const gbFixture = TestBed.createComponent(GitBrowserComponent);
      gbFixture.componentRef.setInput('signCommits', true);
      gbFixture.detectChanges();
      gbFixture.componentInstance.commitMessage.set('feat: signed commit');
      await gbFixture.componentInstance.submitCommit(false);
      expect(commitSpy).toHaveBeenCalledWith(
        expect.any(String),
        'feat: signed commit',
        false,
        true,
      );

      appFixture.destroy();
    });

    it('Prompt 078: ArchitectureGraphService clears cached liveLevelSeeds when switching to another workspace', async () => {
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
    });

    it('Prompt 078: DebugService does not seed demo /workspace/src/checkout.ts breakpoints when a real backend is injected', async () => {
      const mockDebugBackend: DebugBackendApi = {
        isBrowserFake: false,
        detectAdapters: vi.fn().mockResolvedValue([]),
        loadLaunchConfigs: vi.fn().mockResolvedValue({
          sourcePath: null,
          entries: [],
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
      expect(debugService.usingBrowserFake()).toBe(false);
      expect(
        debugService.breakpoints().some((bp) => bp.filePath.includes('/workspace/src/checkout.ts')),
      ).toBe(false);
      expect(debugService.watches().length).toBe(0);
    });

    it('Prompt 078: TestRunnerService, CodeAnalysisService, HttpClient, AI Assistant/Agent, Docker confirmation, and Extensions workspace sync behave honestly', async () => {
      // 1. TestRunnerService clears history/logs/summary/selection when switching workspaces
      const mockTestBackend: TestBackendApi = {
        isBrowserFake: false,
        discoverTests: vi.fn().mockResolvedValue({ frameworks: [], roots: [] }),
        runTests: vi.fn().mockResolvedValue({
          summary: {
            runId: 'r1',
            timestamp: '2026-12-05T00:00:00Z',
            passed: 1,
            failed: 0,
            skipped: 0,
            total: 1,
            durationMs: 12,
          },
          results: [],
          output: ['ok'],
        }),
        cancelRun: vi.fn().mockResolvedValue(true),
        loadCoverage: vi.fn().mockResolvedValue({
          files: [],
          summary: { lines: 0, branches: 0, functions: 0, statements: 0 },
        }),
        planAffectedTests: vi
          .fn()
          .mockResolvedValue({ changedFiles: [], affectedTestIds: [], reason: 'none' }),
      };
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        providers: [{ provide: TEST_BACKEND_API, useValue: mockTestBackend }],
      }).compileComponents();
      const testing = TestBed.inject(TestRunnerService);
      await testing.initialize('/projects/alpha');
      testing.outputLog.set(['old alpha log']);
      testing.selectedNodeId.set('alpha-node');
      await testing.initialize('/projects/beta');
      expect(testing.outputLog()).toEqual([]);
      expect(testing.selectedNodeId()).toBeNull();
      expect(testing.history()).toEqual([]);

      // 2. CodeAnalysisService cancels previous index, rejects cross-workspace events, and resets totalFiles
      const cancelBg = vi.fn().mockResolvedValue(true);
      const callbackHolder: {
        cb:
          | ((ev: {
              phase: string;
              processedFiles: number;
              totalFiles: number;
              currentPath?: string | null;
            }) => void)
          | null;
      } = { cb: null };
      const emptyStats = {
        indexedFiles: 5,
        skippedFiles: 0,
        removedFiles: 0,
        totalSymbols: 10,
        totalImports: 4,
        totalCssVariables: 0,
        elapsedMs: 10,
        dbSizeBytes: 1024,
      };
      const mockAnalysisBackend: CodeAnalysisBackendApi = {
        startBackgroundIndex: vi
          .fn()
          .mockImplementation(async (ws: string, cb: NonNullable<typeof callbackHolder.cb>) => {
            if (ws === '/projects/alpha') {
              callbackHolder.cb = cb;
            }
            return `job-${ws}`;
          }),
        cancelBackgroundIndex: cancelBg,
        reindexWorkspace: vi.fn().mockResolvedValue(emptyStats),
        invalidateCaches: vi.fn().mockResolvedValue(emptyStats),
        getIndexStats: vi.fn().mockImplementation(async (ws: string) => ({
          ...emptyStats,
          indexedFiles: ws === '/projects/alpha' ? 500 : 12,
          totalSymbols: ws === '/projects/alpha' ? 2000 : 30,
        })),
        getWorkspaceMetrics: vi.fn().mockResolvedValue([]),
        getCodeClones: vi.fn().mockResolvedValue([]),
        getDeadCode: vi.fn().mockResolvedValue([]),
        searchSymbols: vi.fn().mockResolvedValue([]),
        searchFulltext: vi.fn().mockResolvedValue([]),
      };
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        providers: [{ provide: CODE_ANALYSIS_BACKEND_API, useValue: mockAnalysisBackend }],
      }).compileComponents();
      const analysis = TestBed.inject(CodeAnalysisService);
      await analysis.hydrateWorkspace('/projects/alpha');
      expect(analysis.indexStatus().totalFiles).toBe(500);
      await analysis.hydrateWorkspace('/projects/beta');
      expect(cancelBg).toHaveBeenCalledWith('/projects/alpha');
      expect(analysis.indexStatus().totalFiles).toBe(12);
      // Late progress event from /projects/alpha must be dropped
      callbackHolder.cb?.({ phase: 'indexing', processedFiles: 450, totalFiles: 500 });
      expect(analysis.indexStatus().totalFiles).toBe(12);

      // 3. HttpClientService starts clean on real backend & HttpClientPanel closes snippet menu on Escape
      const mockHttpBackend: HttpClientBackendApi = {
        isBrowserFake: false,
        listEnvironments: vi.fn().mockResolvedValue([]),
        executeRequest: vi.fn(),
        parseDocument: vi.fn().mockResolvedValue({ requests: [], fileVariables: {} }),
        importCurl: vi.fn(),
        generateSnippet: vi.fn().mockResolvedValue('curl ...'),
        listHistory: vi.fn().mockResolvedValue([]),
        clearHistory: vi.fn().mockResolvedValue(undefined),
      };
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [HttpClientPanelComponent],
        providers: [{ provide: HTTP_CLIENT_BACKEND_API, useValue: mockHttpBackend }],
      }).compileComponents();
      const httpSvc = TestBed.inject(HttpClientService);
      expect(httpSvc.usingBrowserFake()).toBe(false);
      expect(httpSvc.draft().url).toBe('');
      const httpFixture = TestBed.createComponent(HttpClientPanelComponent);
      httpFixture.componentRef.setInput('autoInitialize', false);
      httpFixture.detectChanges();
      httpFixture.componentInstance.snippetMenuOpen.set(true);
      const escEv = new KeyboardEvent('keydown', { key: 'Escape', cancelable: true });
      httpFixture.componentInstance.onGlobalEscape(escEv);
      expect(httpFixture.componentInstance.snippetMenuOpen()).toBe(false);

      // 4. AiAssistant deduplicates provider label & AiAgent resets on workspace switch
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [AiAssistantPanelComponent, DockerExplorerComponent],
      }).compileComponents();
      const aiAgent = TestBed.inject(AiAgentService);
      aiAgent.setWorkspaceRoot('/projects/alpha');
      aiAgent.activeGoal.set('Alpha goal');
      aiAgent.setWorkspaceRoot('/projects/beta');
      expect(aiAgent.activeGoal()).toBe('');
      expect(aiAgent.planSteps()).toEqual([]);

      const aiFixture = TestBed.createComponent(AiAssistantPanelComponent);
      aiFixture.componentRef.setInput('workspaceRoot', '/projects/beta');
      aiFixture.componentRef.setInput('activeSelection', 'const realSelected = 42;');
      aiFixture.detectChanges();
      await new Promise((r) => setTimeout(r, 0));
      aiFixture.detectChanges();
      const options = Array.from(
        (aiFixture.nativeElement as HTMLElement).querySelectorAll('#dc-ai-provider-select option'),
      ).map((o) => (o.textContent ?? '').trim());
      for (const opt of options) {
        expect(opt).not.toMatch(/\(([^)]+)\)$.*\(\1\)/);
        expect(opt).not.toContain('Anthropic Claude (Anthropic Claude)');
      }

      // 5. DockerExplorer requests confirmation before destructive Prune
      const dockerFixture = TestBed.createComponent(DockerExplorerComponent);
      dockerFixture.componentRef.setInput('autoInitialize', false);
      dockerFixture.detectChanges();
      dockerFixture.componentInstance.requestPruneUnusedImages();
      dockerFixture.detectChanges();
      expect(dockerFixture.componentInstance.pendingDestructiveAction()).not.toBeNull();
      dockerFixture.componentInstance.cancelDestructiveAction();
      expect(dockerFixture.componentInstance.pendingDestructiveAction()).toBeNull();

      // 6. ExtensionsService forwards workspaceRoot to listExtensions
      const listExtensions = vi.fn().mockResolvedValue([]);
      const mockExtBackend: ExtensionsBackendApi = {
        listExtensions,
        setExtensionEnabled: vi.fn().mockResolvedValue([]),
        reloadExtensions: vi.fn().mockResolvedValue([]),
        previewLocalFolderInstall: vi.fn(),
        installFromFolder: vi.fn(),
        uninstallExtension: vi.fn().mockResolvedValue([]),
        previewMigrationFromFolder: vi.fn().mockResolvedValue([]),
        runMigrationFromFolder: vi.fn(),
        previewMigrationFromText: vi.fn(),
        applyMigrationReport: vi.fn(),
      };
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        providers: [{ provide: EXTENSIONS_BACKEND_API, useValue: mockExtBackend }],
      }).compileComponents();
      const extSvc = TestBed.inject(ExtensionsService);
      await extSvc.initialize('default', '/projects/beta');
      expect(listExtensions).toHaveBeenCalledWith('default', '/projects/beta');
    });

    it('Prompt 079: Power Tools macros/timeline, Security export/multi-root, CodeAnalysis safe-delete/export, Services validation, Remote SFTP/K8s, Profiler/Collab Windows paths, and WebStudio reset work cleanly', async () => {
      // 1. Macro recording captures real ActionCatalog dispatches & playback executes real actions
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [PowerToolsPanelComponent, CodeAnalysisPanelComponent, ProfilerPanelComponent],
        providers: [IdeWorkbenchController],
      }).compileComponents();
      const wb = TestBed.inject(IdeWorkbenchController);
      await wb.init();
      const actionCatalog = TestBed.inject(ActionCatalogService);
      const prod = TestBed.inject(ProductivityService);
      const executedSpy = vi.fn();
      actionCatalog.registerHandler('view.toggleWordWrap', executedSpy);

      prod.startMacroRecording();
      actionCatalog.execute('view.toggleWordWrap');
      expect(prod.recordedSteps().some((s) => s.commandId === 'view.toggleWordWrap')).toBe(true);
      const savedMacro = prod.stopMacroRecording('Wrap Toggle Macro');
      expect(savedMacro).not.toBeNull();
      executedSpy.mockClear();
      wb.onPowerToolsMacroPlayback(savedMacro!);
      expect(executedSpy).toHaveBeenCalledTimes(1);

      // Timeline strictly filters to active file (never falls back to unrelated files)
      prod.setActiveFilePath('/projects/demo/untracked-new-file.ts');
      expect(prod.filteredTimelineEntries()).toEqual([]);

      // shortFilePath strips active workspaceRoot cleanly (POSIX & Windows)
      const ptFixture = TestBed.createComponent(PowerToolsPanelComponent);
      ptFixture.componentRef.setInput('workspaceRoot', 'C:\\Users\\dev\\my-app');
      ptFixture.detectChanges();
      expect(
        ptFixture.componentInstance.shortFilePath('C:\\Users\\dev\\my-app\\src\\main.ts'),
      ).toBe('src/main.ts');

      // 2. Security Diagnostics Export & Code Analysis Export invoke real exportFileSaver with content
      const savedExports: { filename: string; content: string; mimeType: string }[] = [];
      wb.exportFileSaver = async (filename, content, mimeType) => {
        savedExports.push({ filename, content, mimeType });
        return filename;
      };
      wb.onDiagnosticsExported({
        filename: 'diag.json',
        sanitizedJson: '{"ok":true,"redacted":true}',
      });
      wb.onAnalysisExportMetrics({
        filename: 'metrics.csv',
        format: 'csv',
        content: 'File,Symbol\nsrc/a.ts,fnA',
        mimeType: 'text/csv;charset=utf-8',
      });
      await new Promise((r) => setTimeout(r, 0));
      expect(savedExports.length).toBe(2);
      expect(savedExports[0].content).toContain('"redacted":true');
      expect(savedExports[1].content).toContain('src/a.ts,fnA');

      // 3. CodeAnalysis triggerSafeDelete does NOT pre-delete; safeDeleteItems blocks used symbols and deletes only unused
      const analysis = TestBed.inject(CodeAnalysisService);
      const deadItems = analysis.deadCodeItems();
      expect(deadItems.length).toBeGreaterThanOrEqual(2);
      analysis.selectAllDeadCode(true);
      const caFixture = TestBed.createComponent(CodeAnalysisPanelComponent);
      caFixture.detectChanges();
      const emittedBatches: unknown[] = [];
      caFixture.componentInstance.safeDeleteRequested.subscribe((rows) =>
        emittedBatches.push(rows),
      );
      const countBefore = analysis.deadCodeItems().length;
      caFixture.componentInstance.triggerSafeDelete();
      expect(emittedBatches.length).toBe(1);
      // Must NOT have deleted before verification!
      expect(analysis.deadCodeItems().length).toBe(countBefore);
      const safeResult = await analysis.safeDeleteItems(
        analysis.deadCodeItems().slice(0, 2),
        (row) => row.id === deadItems[0].id,
      );
      expect(safeResult.removedIds).toEqual([deadItems[0].id]);
      expect(safeResult.blockedIds).toEqual([deadItems[1].id]);
      expect(analysis.deadCodeItems().some((d) => d.id === deadItems[0].id)).toBe(false);
      expect(analysis.deadCodeItems().some((d) => d.id === deadItems[1].id)).toBe(true);

      // 4. Services Panel rejects whitespace-only profile & layout names
      const servicesStore = TestBed.inject(WorkbenchServicesStore);
      const profilesBefore = servicesStore.profiles().length;
      const layoutsBefore = servicesStore.layouts().length;
      expect(servicesStore.createProfile('   ')).toBeNull();
      expect(servicesStore.saveLayoutPreset('\t  ')).toBeNull();
      expect(servicesStore.profiles().length).toBe(profilesBefore);
      expect(servicesStore.layouts().length).toBe(layoutsBefore);

      // 5. SecurityCenterService.hydrateWorkspace preserves multi-root folders
      const mockSecurityBackend: SecurityCenterBackendApi = {
        loadTrust: vi.fn().mockResolvedValue({ trustedFolders: ['/projects/alpha'] }),
        trustFolder: vi.fn().mockResolvedValue({ trustedFolders: ['/projects/alpha'] }),
        revokeTrust: vi.fn().mockResolvedValue({ trustedFolders: [] }),
        listRecoveryBuffers: vi.fn().mockResolvedValue([]),
        discardRecovery: vi.fn().mockResolvedValue(0),
        listBackups: vi.fn().mockResolvedValue([]),
        createBackup: vi.fn(),
        restoreBackup: vi.fn(),
        listProcesses: vi.fn().mockResolvedValue([]),
        listLogs: vi.fn().mockResolvedValue([]),
        discoverEnvFiles: vi.fn().mockResolvedValue([]),
        discoverBuildSystems: vi.fn().mockResolvedValue([]),
        scanSecretsText: vi.fn().mockResolvedValue([]),
        scanWorkspaceSecrets: vi.fn().mockResolvedValue([]),
        runDependencyAudit: vi
          .fn()
          .mockResolvedValue({ vulnerabilities: [], offline: false, toolsExecuted: [], notes: [] }),
        exportDiagnosticsBundle: vi
          .fn()
          .mockResolvedValue({ outputPath: 'diag.json', includedFiles: [] }),
      };
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        providers: [{ provide: SECURITY_CENTER_BACKEND_API, useValue: mockSecurityBackend }],
      }).compileComponents();
      const secSvc = TestBed.inject(SecurityCenterService);
      secSvc.workspaceFolders.set([
        {
          id: 'extra-root',
          name: 'shared-lib',
          path: '/projects/shared-lib',
          colorToken: 'var(--dc-info)',
          trusted: true,
          modifiedSettingsCount: 0,
        },
      ]);
      await secSvc.hydrateWorkspace('/projects/alpha');
      expect(secSvc.workspaceFolders().map((f) => f.path)).toContain('/projects/shared-lib');
      expect(secSvc.workspaceFolders().map((f) => f.path)).toContain('/projects/alpha');

      // 6. Remote SFTP subfolder & parent (..), K8s +1 / -1 scale, devContainers reset on switch
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({}).compileComponents();
      const remote = TestBed.inject(RemoteWorkspaceService);
      const startPath = remote.sftpCurrentPath();
      const dirEntry = remote.sftpEntries().find((e) => e.kind === 'dir');
      expect(dirEntry).toBeDefined();
      await remote.enterSftpDirectory(dirEntry!);
      expect(remote.sftpCurrentPath()).toBe(dirEntry!.path.replace(/\/+$/, ''));
      await remote.navigateSftpParent();
      expect(remote.sftpCurrentPath()).toBe(startPath);

      const wl = remote.filteredWorkloads()[0];
      expect(wl).toBeDefined();
      const initialReplicas = wl.replicas;
      remote.scaleWorkload(wl.id, 1);
      expect(remote.filteredWorkloads().find((w) => w.id === wl.id)?.replicas).toBe(
        initialReplicas + 1,
      );
      remote.scaleWorkload(wl.id, -1);
      expect(remote.filteredWorkloads().find((w) => w.id === wl.id)?.replicas).toBe(
        initialReplicas,
      );

      // Remote backend clears devContainers on workspace switch & derives workspaceFolder from active root
      const discoverDevContainers = vi
        .fn()
        .mockResolvedValueOnce([
          {
            id: 'dc-a',
            name: 'alpha-container',
            configPath: '.devcontainer/devcontainer.json',
            sourceKind: 'image',
            imageOrService: 'node:24',
            workspaceFolder: '/workspaces/alpha',
            forwardPorts: [3000],
            postCreateCommand: null,
            status: 'stopped',
          },
        ])
        .mockResolvedValueOnce([]);
      const mockRemoteBackend: RemoteK8sBackendApi = {
        listSshHosts: vi.fn().mockResolvedValue([]),
        listSftpDir: vi.fn().mockResolvedValue([]),
        buildSshCommand: vi.fn().mockResolvedValue([]),
        startSshTunnel: vi.fn(),
        stopSshTunnel: vi.fn().mockResolvedValue(true),
        listSshTunnels: vi.fn().mockResolvedValue([]),
        discoverDevContainers,
        startDevContainer: vi.fn().mockResolvedValue({ started: true, containerId: 'cid' }),
        generateDevContainerTemplate: vi.fn().mockResolvedValue('{}'),
        loadKubeConfig: vi.fn().mockResolvedValue({ currentContext: null, contexts: [] }),
        listNamespaces: vi.fn().mockResolvedValue([]),
        listWorkloadsAndPods: vi.fn().mockResolvedValue([]),
        listSecretsMasked: vi.fn().mockResolvedValue([]),
        listHelmReleases: vi.fn().mockResolvedValue([]),
        scaleWorkload: vi.fn(),
        restartWorkload: vi.fn(),
        buildPodExecCommand: vi.fn().mockResolvedValue([]),
        startPodLogsStream: vi.fn().mockResolvedValue('s1'),
        stopPodLogsStream: vi.fn().mockResolvedValue(true),
        startPortForward: vi.fn(),
        stopPortForward: vi.fn().mockResolvedValue(true),
        dryRunYamlDiff: vi.fn(),
        applyYaml: vi.fn(),
      };
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        providers: [{ provide: REMOTE_K8S_BACKEND_API, useValue: mockRemoteBackend }],
      }).compileComponents();
      const desktopRemote = TestBed.inject(RemoteWorkspaceService);
      await desktopRemote.hydrateWorkspace('/projects/alpha');
      expect(desktopRemote.devContainers().length).toBe(1);
      await desktopRemote.hydrateWorkspace('/projects/beta');
      expect(desktopRemote.devContainers().length).toBe(0);
      const tpl = desktopRemote.generateTemplate('rust');
      expect(tpl.workspaceFolder).toBe('/workspaces/beta');

      // 7. Windows path parsing in Collab & Profiler + WebStudio reset + Collab active file path
      expect(parseCollabCodeRef('C:\\proj\\a.ts:12')).toEqual({
        filePath: 'C:\\proj\\a.ts',
        lineNumber: 12,
      });
      expect(parseCollabCodeRef('/home/dev/a.ts:48')).toEqual({
        filePath: '/home/dev/a.ts',
        lineNumber: 48,
      });
      expect(extractCrossPlatformBasename('C:\\proj\\dumps\\after.heapsnapshot')).toBe(
        'after.heapsnapshot',
      );

      const webStudio = TestBed.inject(WebStudioService);
      webStudio.simulateNetworkRequest();
      expect(webStudio.networkRows().length).toBeGreaterThan(0);
      webStudio.resetWorkspace();
      expect(webStudio.networkRows()).toEqual([]);
      expect(webStudio.consoleRows()).toEqual([]);

      const collab = TestBed.inject(CollabService);
      collab.setActiveEditorLocation('src/custom/file.ts', 99);
      collab.spotlightAll();
      expect(collab.spotlightNotice()).toContain('src/custom/file.ts:99');
    });

    it('Prompt 080: StructurePanelComponent.collapseAll() collapses parent symbols when sortMode is alpha and kind', async () => {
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

      expect(cmp.rows().map((r) => r.symbol.name)).toEqual(['AlphaService', 'ZetaService']);

      cmp.setSortMode('kind');
      cmp.collapseAll();
      fixture.detectChanges();
      expect(cmp.rows().map((r) => r.symbol.name)).toEqual(['AlphaService', 'ZetaService']);
    });

    it('Prompt 080: edit.delete, removeFromIgnoreFile, toRelativeRepoPath (Windows), CopyPathDialog defaults & Enter on Close, and cycleWorkbenchFocus work cleanly', async () => {
      // 1. toRelativeRepoPath handles Windows drive-letter case differences & rejects out-of-repo absolute paths
      expect(toRelativeRepoPath('c:/repo/src/a.ts', 'C:/Repo')).toBe('src/a.ts');
      expect(toRelativeRepoPath('C:\\Repo\\src\\b.ts', 'c:\\repo')).toBe('src/b.ts');
      expect(toRelativeRepoPath('D:/other/a.ts', 'C:/Repo')).toBeNull();
      expect(toRelativeRepoPath('/workspace/proj/src/a.ts', '/workspace/proj')).toBe('src/a.ts');

      // 2. CopyPathDialog defaults remoteRepoUrl to null (no dev-commander leak) & does not hijack Enter on Close button
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [CopyPathDialogComponent],
        providers: [IdeWorkbenchController],
      }).compileComponents();
      const copyFixture = TestBed.createComponent(CopyPathDialogComponent);
      copyFixture.componentRef.setInput('open', true);
      copyFixture.componentRef.setInput('filePath', '/projects/other/src/index.ts');
      copyFixture.componentRef.setInput('workspaceRoot', '/projects/other');
      copyFixture.componentRef.setInput('repoRoot', '/projects/other');
      copyFixture.detectChanges();
      const permalink = copyFixture.componentInstance
        .resolvedOptions()
        .find((o) => o.id === 'remotePermalink');
      expect(permalink?.available).toBe(false);
      expect(permalink?.value ?? '').not.toContain('krocon/dev-commander');

      const copiedSpy = vi.fn();
      copyFixture.componentInstance.copied.subscribe(copiedSpy);
      const closeBtn = (copyFixture.nativeElement as HTMLElement).querySelector(
        '.dc-cpr-footer button',
      ) as HTMLButtonElement;
      const enterOnClose = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true });
      Object.defineProperty(enterOnClose, 'target', { value: closeBtn });
      copyFixture.componentInstance.onKeydown(enterOnClose);
      expect(enterOnClose.defaultPrevented).toBe(false);
      expect(copiedSpy).not.toHaveBeenCalled();

      // 3. edit.delete calls deleteSelectionOrForwardChar (never deleteLines), removeFromIgnoreFile toasts "Removed",
      //    setDefaultExternalTerminalDir stores parent directory, configureEditorTabs opens 'editor-tabs', localHistoryShow opens Local History dialog
      const wb = TestBed.inject(IdeWorkbenchController);
      await wb.init();
      const actionCatalog = TestBed.inject(ActionCatalogService);
      const deleteSelectionOrForwardChar = vi.fn().mockResolvedValue(undefined);
      const executeOperation = vi.fn().mockResolvedValue(undefined);
      wb.editorRef.set({
        deleteSelectionOrForwardChar,
        executeOperation,
      } as unknown as SuperEditorComponent);
      actionCatalog.execute('edit.delete');
      expect(deleteSelectionOrForwardChar).toHaveBeenCalledTimes(1);
      expect(executeOperation).not.toHaveBeenCalledWith('deleteLines');

      wb.onEditorTabAction({
        action: 'removeFromIgnoreFile',
        bufferId: 'b1',
        title: 'app.ts',
        path: '/projects/other/src/app.ts',
        payload: '.prettierignore',
      });
      const toastService = TestBed.inject(ToastService);
      expect(
        toastService.toasts().some((t) => t.title.includes('Removed app.ts from .prettierignore')),
      ).toBe(true);

      wb.onEditorTabAction({
        action: 'setDefaultExternalTerminalDir',
        bufferId: 'b1',
        title: 'app.ts',
        path: '/projects/other/src/app.ts',
      });
      expect(wb.defaultExternalTerminalDir()).toBe('/projects/other/src');

      wb.onEditorTabAction({
        action: 'configureEditorTabs',
        bufferId: 'b1',
        title: 'app.ts',
        path: '/projects/other/src/app.ts',
      });
      expect(wb.settingsOpen()).toBe(true);
      expect(wb.settingsInitialPage()).toBe('editor-tabs');

      wb.onEditorTabAction({
        action: 'localHistoryShow',
        bufferId: 'b1',
        title: 'app.ts',
        path: '/projects/other/src/app.ts',
      });
      expect(wb.localHistoryDialogOpen()).toBe(true);
      expect(wb.localHistoryMode()).toBe('file');
      expect(wb.localHistoryTargetPath()).toBe('/projects/other/src/app.ts');

      // 4. F6 shortcut conflict resolved (refactor.moveSymbol no longer bound to F6)
      const moveDef = actionCatalog.actions().find((d) => d.id === 'refactor.moveSymbol');
      expect(moveDef?.shortcuts['webstorm-macos']).not.toBe('F6');
      expect(moveDef?.shortcuts['webstorm-win-linux']).not.toBe('F6');
    });

    it('Prompt 081: TooltipDirective does not reopen a sticky floating tooltip on focusin immediately after pointerdown', async () => {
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
    });

    it('Prompt 081: Dropdowns mutually close, Escape in Dropdown/ContextMenu preserves open ModalDialog, and modals expose data-autofocus', async () => {
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [
          DropdownModalHostComponent,
          CreateGistDialogComponent,
          LocalHistoryLabelDialogComponent,
        ],
      }).compileComponents();

      const hostFixture = TestBed.createComponent(DropdownModalHostComponent);
      hostFixture.detectChanges();
      const hostEl = hostFixture.nativeElement as HTMLElement;
      const triggers = Array.from(
        hostEl.querySelectorAll<HTMLButtonElement>('.dc-dropdown-trigger'),
      );
      expect(triggers.length).toBe(2);

      // Opening Dropdown B automatically closes Dropdown A
      triggers[0].click();
      hostFixture.detectChanges();
      expect(hostEl.querySelectorAll('.dc-dropdown-panel').length).toBe(1);
      triggers[1].click();
      hostFixture.detectChanges();
      expect(hostEl.querySelectorAll('.dc-dropdown-panel').length).toBe(1);
      expect(triggers[0].getAttribute('aria-expanded')).toBe('false');
      expect(triggers[1].getAttribute('aria-expanded')).toBe('true');

      // Escape inside open Dropdown stops propagation and keeps enclosing ModalDialog open
      const escDropdown = new KeyboardEvent('keydown', {
        key: 'Escape',
        bubbles: true,
        cancelable: true,
      });
      triggers[1].dispatchEvent(escDropdown);
      hostFixture.detectChanges();
      expect(escDropdown.defaultPrevented).toBe(true);
      expect(hostFixture.componentInstance.modalOpen).toBe(true);
      expect(hostEl.querySelectorAll('.dc-dropdown-panel').length).toBe(0);

      // ContextMenu renders inside popover="manual" host & Escape closes menu without closing modal
      const ctxService = TestBed.inject(ContextMenuService);
      ctxService.openAt(120, 120, [{ id: 'a', label: 'Action A' }]);
      hostFixture.detectChanges();
      expect(hostEl.querySelector('[popover="manual"] .dc-context-menu')).not.toBeNull();
      const escCtx = new KeyboardEvent('keydown', {
        key: 'Escape',
        bubbles: true,
        cancelable: true,
      });
      window.dispatchEvent(escCtx);
      hostFixture.detectChanges();
      expect(ctxService.menu().open).toBe(false);
      expect(hostFixture.componentInstance.modalOpen).toBe(true);

      // Create Gist & Local History Label modals declare data-autofocus on their primary input
      const gistFixture = TestBed.createComponent(CreateGistDialogComponent);
      gistFixture.componentRef.setInput('open', true);
      gistFixture.detectChanges();
      expect(
        (gistFixture.nativeElement as HTMLElement).querySelector('input[data-autofocus="true"]'),
      ).not.toBeNull();

      const lhlFixture = TestBed.createComponent(LocalHistoryLabelDialogComponent);
      lhlFixture.componentRef.setInput('open', true);
      lhlFixture.detectChanges();
      expect(
        (lhlFixture.nativeElement as HTMLElement).querySelector('input[data-autofocus="true"]'),
      ).not.toBeNull();
    });

    it('Prompt 082: Dock sash drag delta scales cleanly with uiZoom (1.25x & 0.85x), MenuBar aligns under zoom, and Settings modal uses fixed non-scrolling body', async () => {
      // 1. Pure zoom-adjusted dock size calculation
      expect(computeZoomAdjustedDockSize(260, 100, 125)).toBe(340);
      expect(computeZoomAdjustedDockSize(260, -100, 125)).toBe(180);
      expect(computeZoomAdjustedDockSize(260, 85, 85)).toBe(360);
      expect(computeZoomAdjustedDockSize(260, -85, 85)).toBe(160);
      expect(computeZoomAdjustedDockSize(260, 50, 100)).toBe(310);

      // 2. MenuBar right-alignment accounts for zoom factor
      expect(shouldAlignMenuDropdownRight(780, 840, 1024, 1.0, 300)).toBe(true);
      expect(shouldAlignMenuDropdownRight(690, 750, 1024, 1.0, 300)).toBe(false);
      // At 1.25x zoom, 300 * 1.25 = 375 visual px overflows 1024 -> aligns right
      expect(shouldAlignMenuDropdownRight(690, 750, 1024, 1.25, 300)).toBe(true);

      // 3. Live startDockResize scales pointer delta by ThemeService.uiZoom()
      TestBed.resetTestingModule();
      await TestBed.configureTestingModule({
        imports: [SettingsDialogComponent],
        providers: [IdeWorkbenchController],
      }).compileComponents();

      const wb = TestBed.inject(IdeWorkbenchController);
      const theme = TestBed.inject(ThemeService);
      const layout = TestBed.inject(LayoutService);
      layout.resizeSideDock('left', 260);
      theme.setUiZoom(125);

      const startEvt = new MouseEvent('pointerdown', {
        clientX: 260,
        clientY: 200,
        cancelable: true,
      }) as unknown as PointerEvent;
      wb.startDockResize(startEvt, 'left');
      window.dispatchEvent(
        new MouseEvent('pointermove', { clientX: 360, clientY: 200 }) as unknown as PointerEvent,
      );
      window.dispatchEvent(new MouseEvent('pointerup') as unknown as PointerEvent);
      expect(layout.leftDock().sizePx).toBe(340);

      // Test at 85% zoom
      layout.resizeSideDock('left', 260);
      theme.setUiZoom(85);
      wb.startDockResize(startEvt, 'left');
      window.dispatchEvent(
        new MouseEvent('pointermove', { clientX: 345, clientY: 200 }) as unknown as PointerEvent,
      );
      window.dispatchEvent(new MouseEvent('pointerup') as unknown as PointerEvent);
      expect(layout.leftDock().sizePx).toBe(360);
      theme.setUiZoom(100);

      // 4. SettingsDialog renders ModalDialog with non-scrolling body (dc-modal-body-fixed)
      const settingsFixture = TestBed.createComponent(SettingsDialogComponent);
      settingsFixture.componentRef.setInput('open', true);
      settingsFixture.detectChanges();
      expect(
        (settingsFixture.nativeElement as HTMLElement).querySelector(
          '.dc-modal-body.dc-modal-body-fixed',
        ),
      ).not.toBeNull();

      // 5. CSS layout checks across all 6 audited panels confirm no nested outer overflow:auto rules
      const getStyles = (cmp: unknown): string =>
        (((cmp as { ɵcmp?: { styles?: string[] } }).ɵcmp?.styles ?? []) as string[]).join('\n');

      const securityCss = getStyles(SecurityDiagnosticsPanelComponent);
      expect(securityCss).toMatch(/\.dc-sec-split[^{]*\{[^}]*overflow:\s*hidden/);
      expect(securityCss).not.toMatch(/\.dc-sec-split[^{]*\{[^}]*overflow-y:\s*auto/);

      const httpCss = getStyles(HttpClientPanelComponent);
      expect(httpCss).toMatch(/\.dc-pane-body[^{]*\{[^}]*overflow:\s*hidden/);
      expect(httpCss).not.toMatch(/\.dc-pane-body[^{]*\{[^}]*overflow:\s*auto/);

      const servicesCss = getStyles(ServicesPanelComponent);
      expect(servicesCss).toMatch(/\.dc-sp-profiles-grid[^{]*\{[^}]*overflow:\s*hidden/);
      expect(servicesCss).not.toMatch(/\.dc-sp-profiles-grid[^{]*\{[^}]*overflow-y:\s*auto/);

      const aiAgentCss = getStyles(AiAgentPanelComponent);
      expect(aiAgentCss).toMatch(/\.dc-ag-detail-box[^{]*\{[^}]*overflow:\s*hidden/);
      expect(aiAgentCss).not.toMatch(/\.dc-ag-detail-box[^{]*\{[^}]*overflow:\s*auto/);

      const collabCss = getStyles(CollabPanelComponent);
      expect(collabCss).not.toMatch(/\.dc-chat-log[^{]*\{[^}]*overflow-y:\s*auto/);

      const settingsCss = getStyles(SettingsDialogComponent);
      expect(settingsCss).toMatch(/\.dc-settings-shell[^{]*\{[^}]*min-height:\s*0/);
      expect(settingsCss).toMatch(/\.dc-settings-shell[^{]*\{[^}]*overflow:\s*hidden/);
      expect(settingsCss).not.toMatch(/\.dc-settings-shell[^{]*\{[^}]*min-height:\s*440px/);
    });

    it('Prompt 083: macOS WKWebView scrollbars (::-webkit-scrollbar), -webkit-backdrop-filter, and 10 layout polish fixes are present', () => {
      const getStyles = (cmp: unknown): string =>
        (((cmp as { ɵcmp?: { styles?: string[] } }).ɵcmp?.styles ?? []) as string[]).join('\n');

      // 1. Every component declaring scrollbar-width: none also declares ::-webkit-scrollbar { display: none; }
      const scrollbarComponents: readonly [string, unknown][] = [
        ['FileCompareComponent', FileCompareComponent],
        ['GitBrowserComponent', GitBrowserComponent],
        ['AiAgentPanelComponent', AiAgentPanelComponent],
        ['DebugPanelComponent', DebugPanelComponent],
        ['ExtensionsPanelComponent', ExtensionsPanelComponent],
        ['HttpClientPanelComponent', HttpClientPanelComponent],
        ['ProfilerPanelComponent', ProfilerPanelComponent],
        ['RemoteK8sPanelComponent', RemoteK8sPanelComponent],
        ['SecurityDiagnosticsPanelComponent', SecurityDiagnosticsPanelComponent],
        ['ServicesPanelComponent', ServicesPanelComponent],
        ['WebStudioPanelComponent', WebStudioPanelComponent],
        ['ShellTabBarComponent', ShellTabBarComponent],
        ['SuperEditorComponent', SuperEditorComponent],
      ];
      for (const [name, cmp] of scrollbarComponents) {
        const css = getStyles(cmp);
        expect(css, `${name} scrollbar-width: none`).toMatch(/scrollbar-width:\s*none/);
        expect(css, `${name} ::-webkit-scrollbar`).toMatch(
          /::-webkit-scrollbar[^{]*\{[^}]*display:\s*none/,
        );
      }

      // 2. ModalDialogComponent pairs backdrop-filter with -webkit-backdrop-filter
      const modalCss = getStyles(ModalDialogComponent);
      expect(modalCss).toMatch(/-webkit-backdrop-filter:\s*blur\(/);
      expect(modalCss).toMatch(/backdrop-filter:\s*blur\(/);

      // 3. Layout polish checks (Toast, DataGrid, AI Agent, AI Assistant, Architecture, Docker, Remote/K8s, npm Scripts)
      const toastCss = getStyles(ToastHostComponent);
      expect(toastCss).toMatch(/grid-template-columns:\s*auto\s+minmax\(0,\s*1fr\)\s+auto/);
      expect(toastCss).toMatch(/overflow-wrap:\s*anywhere/);

      const gridCss = getStyles(DataGridComponent);
      expect(gridCss).toMatch(/min-width:\s*0/);

      const aiAgentCss = getStyles(AiAgentPanelComponent);
      expect(aiAgentCss).toMatch(/minmax\(min\(260px,\s*100%\),\s*1fr\)/);

      const aiAssistantCss = getStyles(AiAssistantPanelComponent);
      expect(aiAssistantCss).toMatch(
        /grid-template-columns:\s*minmax\(0,\s*1fr\)\s+minmax\(0,\s*1fr\)/,
      );

      const archCss = getStyles(ArchitecturePanelComponent);
      expect(archCss).toMatch(/\.dc-canvas-pane[^{]*\{[^}]*border-bottom:/);

      const dockerCss = getStyles(DockerExplorerComponent);
      expect(dockerCss).toMatch(/\.dc-logs-drawer[^{]*\{[^}]*overflow:\s*hidden/);
      expect(dockerCss).toMatch(/\.dc-logs-drawer[^{]*\{[^}]*min-height:\s*0/);

      const remoteCss = getStyles(RemoteK8sPanelComponent);
      expect(remoteCss).toMatch(/\.dc-logs-drawer[^{]*\{[^}]*overflow:\s*hidden/);
      expect((remoteCss.match(/\.dc-k8s-bar(?:\[[^\]]+\])?\s*\{/g) ?? []).length).toBe(1);

      const npmCss = getStyles(NpmScriptsPanelComponent);
      expect(npmCss).toMatch(/container-type:\s*inline-size/);
      expect(npmCss).toMatch(/@container\s*\(max-width:\s*300px\)/);
    });

    it('Prompt 084: Roving-tabindex moves DOM focus (document.activeElement) across ArrowRight, End, ArrowLeft, and Home in all 7 workbench tablists', async () => {
      // 1. Unit check for handleRovingTablistKeydown helper
      const ids = ['a', 'b', 'c'] as const;
      let current: (typeof ids)[number] = 'a';
      const rightEv = new KeyboardEvent('keydown', { key: 'ArrowRight', cancelable: true });
      expect(handleRovingTablistKeydown(rightEv, ids, current, (n) => (current = n))).toBe(true);
      expect(rightEv.defaultPrevented).toBe(true);
      expect(current).toBe('b');

      const endEv = new KeyboardEvent('keydown', { key: 'End', cancelable: true });
      expect(handleRovingTablistKeydown(endEv, ids, current, (n) => (current = n))).toBe(true);
      expect(current).toBe('c');

      const wrapRightEv = new KeyboardEvent('keydown', { key: 'ArrowRight', cancelable: true });
      expect(handleRovingTablistKeydown(wrapRightEv, ids, current, (n) => (current = n))).toBe(
        true,
      );
      expect(current).toBe('a');

      const wrapLeftEv = new KeyboardEvent('keydown', { key: 'ArrowLeft', cancelable: true });
      expect(handleRovingTablistKeydown(wrapLeftEv, ids, current, (n) => (current = n))).toBe(true);
      expect(current).toBe('c');

      const homeEv = new KeyboardEvent('keydown', { key: 'Home', cancelable: true });
      expect(handleRovingTablistKeydown(homeEv, ids, current, (n) => (current = n))).toBe(true);
      expect(current).toBe('a');

      const otherEv = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true });
      expect(handleRovingTablistKeydown(otherEv, ids, current, (n) => (current = n))).toBe(false);
      expect(otherEv.defaultPrevented).toBe(false);

      // 2. Live DOM focus & roving tabindex verification across all 7 workbench panels
      const panelDefs: readonly { name: string; component: new () => unknown }[] = [
        { name: 'PowerToolsPanelComponent', component: PowerToolsPanelComponent },
        { name: 'AiAgentPanelComponent', component: AiAgentPanelComponent },
        { name: 'ServicesPanelComponent', component: ServicesPanelComponent },
        { name: 'WebStudioPanelComponent', component: WebStudioPanelComponent },
        { name: 'ProfilerPanelComponent', component: ProfilerPanelComponent },
        {
          name: 'SecurityDiagnosticsPanelComponent',
          component: SecurityDiagnosticsPanelComponent,
        },
        { name: 'CodeAnalysisPanelComponent', component: CodeAnalysisPanelComponent },
      ];

      for (const def of panelDefs) {
        TestBed.resetTestingModule();
        await TestBed.configureTestingModule({
          imports: [def.component],
        }).compileComponents();

        const fixture = TestBed.createComponent(def.component);
        const hostEl = fixture.nativeElement as HTMLElement;
        document.body.appendChild(hostEl);
        try {
          fixture.detectChanges();
          const primaryTablist = hostEl.querySelector<HTMLElement>('[role="tablist"]');
          expect(primaryTablist, `${def.name} tablist`).not.toBeNull();
          const tabs = Array.from(
            primaryTablist!.querySelectorAll<HTMLButtonElement>('[role="tab"]'),
          );
          expect(tabs.length, `${def.name} tab count`).toBeGreaterThanOrEqual(3);

          // Initial roving tabindex: tab 0 is 0, others are -1
          expect(tabs[0].getAttribute('tabindex'), `${def.name} initial tab 0`).toBe('0');
          expect(tabs[1].getAttribute('tabindex'), `${def.name} initial tab 1`).toBe('-1');

          // ArrowRight moves selection & DOM focus to tab 1
          tabs[0].focus();
          tabs[0].dispatchEvent(
            new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true, cancelable: true }),
          );
          fixture.detectChanges();
          await Promise.resolve();
          expect(document.activeElement, `${def.name} ArrowRight activeElement`).toBe(tabs[1]);
          expect(tabs[1].getAttribute('tabindex'), `${def.name} tab 1 tabindex`).toBe('0');
          expect(tabs[0].getAttribute('tabindex'), `${def.name} tab 0 tabindex`).toBe('-1');

          // End moves selection & DOM focus to last tab
          const lastIdx = tabs.length - 1;
          tabs[1].dispatchEvent(
            new KeyboardEvent('keydown', { key: 'End', bubbles: true, cancelable: true }),
          );
          fixture.detectChanges();
          await Promise.resolve();
          expect(document.activeElement, `${def.name} End activeElement`).toBe(tabs[lastIdx]);
          expect(tabs[lastIdx].getAttribute('tabindex')).toBe('0');

          // ArrowLeft moves selection & DOM focus to second-to-last tab
          tabs[lastIdx].dispatchEvent(
            new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true, cancelable: true }),
          );
          fixture.detectChanges();
          await Promise.resolve();
          expect(document.activeElement, `${def.name} ArrowLeft activeElement`).toBe(
            tabs[lastIdx - 1],
          );

          // Home returns selection & DOM focus to tab 0
          tabs[lastIdx - 1].dispatchEvent(
            new KeyboardEvent('keydown', { key: 'Home', bubbles: true, cancelable: true }),
          );
          fixture.detectChanges();
          await Promise.resolve();
          expect(document.activeElement, `${def.name} Home activeElement`).toBe(tabs[0]);
          expect(tabs[0].getAttribute('tabindex')).toBe('0');
        } finally {
          fixture.destroy();
          hostEl.remove();
        }
      }
    });
  });
});
