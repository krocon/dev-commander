import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import { PowerToolsPanelComponent } from './power-tools-panel.component';
import { MAX_RECENT_LOCATIONS, ProductivityService } from './productivity.service';
import { PRODUCTIVITY_BACKEND_API, ProductivityBackendApi } from './productivity.models';
import { RecentLocationsComponent, tokenizeSnippetLine } from './recent-locations.component';
import { SwitcherModalComponent } from './switcher-modal.component';

function createFakeProductivityBackend(): {
  backend: ProductivityBackendApi;
  ssrQueries: string[];
} {
  const ssrQueries: string[] = [];
  const backend: ProductivityBackendApi = {
    listScratches: async () => [],
    createScratch: async (language, name, initialContent) => ({
      id: `scr-${name ?? 'new'}`,
      name: `${name ?? 'scratch'}.${language === 'json' ? 'json' : 'ts'}`,
      path: `/tmp/scratches/${name ?? 'scratch'}.${language === 'json' ? 'json' : 'ts'}`,
      language,
      content: initialContent ?? '',
      byteLen: (initialContent ?? '').length,
      modifiedMs: Date.now(),
    }),
    readScratch: async () => '',
    saveScratch: async (name, content) => ({
      id: `scr-${name}`,
      name,
      path: `/tmp/scratches/${name}`,
      language: 'json',
      content,
      byteLen: content.length,
      modifiedMs: Date.now(),
    }),
    deleteScratch: async () => undefined,
    scanTodos: async (workspaceRoot) => [
      {
        id: 'todo-live-1',
        filePath: `${workspaceRoot}/src/app.ts`,
        relPath: 'src/app.ts',
        line: 14,
        column: 3,
        tag: 'TODO',
        text: 'Wire real telemetry stream',
        inChangedFile: true,
      },
      {
        id: 'todo-live-2',
        filePath: `${workspaceRoot}/src/legacy.ts`,
        relPath: 'src/legacy.ts',
        line: 8,
        column: 3,
        tag: 'FIXME',
        text: 'Drop deprecated path',
        inChangedFile: false,
      },
    ],
    workspaceStructuralSearch: async (workspaceRoot, pattern, replacement) => {
      ssrQueries.push(pattern);
      return [
        {
          id: 'ssr-live-1',
          filePath: `${workspaceRoot}/src/math.ts`,
          relPath: 'src/math.ts',
          line: 4,
          column: 3,
          matchedText: 'console.log(result)',
          replacementPreview: (replacement ?? '').replace('$ARG$', 'result'),
          captures: { ARG: 'result' },
          applied: false,
        },
      ];
    },
    resolveEditorConfig: async () => ({ indent_size: 2 }),
    previewSafeMove: async (_ws, oldPath, newPath) => ({
      sourcePath: oldPath,
      targetPath: newPath,
      impacts: [],
      backupSnapshotId: 'snap-1',
    }),
    applySafeMove: async (_ws, oldPath, newPath) => ({
      sourcePath: oldPath,
      targetPath: newPath,
      impacts: [],
      backupSnapshotId: 'snap-1',
    }),
    checkSafeDelete: async (_ws, targetPath) => ({
      targetPath,
      canSafelyDelete: true,
      usages: [],
    }),
    listLocalHistory: async () => [],
  };

  return { backend, ssrQueries };
}

describe('Productivity Suite & Power Tools (Backend-Driven Behavior)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('caps recent locations at 40 and supports changedOnly filtering', () => {
    const { backend } = createFakeProductivityBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: PRODUCTIVITY_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(ProductivityService);
    service.clearRecentLocations();

    for (let i = 1; i <= 48; i += 1) {
      service.recordLocation({
        filePath: `/tmp/ws/src/file_${i}.ts`,
        line: i,
        changed: i % 2 === 0,
      });
    }

    expect(service.recentLocations().length).toBe(MAX_RECENT_LOCATIONS);
    expect(service.recentLocations()[0]?.line).toBe(48);

    service.setRecentLocationsChangedOnly(true);
    expect(service.filteredRecentLocations().every((item) => item.changed)).toBe(true);
    expect(service.filteredRecentLocations().length).toBe(20);
  });

  it('creates, validates JSON, and deletes scratch files', () => {
    const { backend } = createFakeProductivityBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: PRODUCTIVITY_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(ProductivityService);
    const created = service.createScratch('json', 'demo', '{"ok": true, "items": [1, 2]}');
    expect(created.name).toBe('demo.json');

    const ran = service.runScratch(created.id);
    expect(ran?.lastRunStatus).toBe('ok');
    expect(ran?.lastRunOutput).toContain('Valid JSON');

    service.updateScratchContent(created.id, '{ invalid json');
    const failed = service.runScratch(created.id);
    expect(failed?.lastRunStatus).toBe('error');

    service.deleteScratch(created.id);
    expect(service.scratches().some((s) => s.id === created.id)).toBe(false);
  });

  it('delegates workspace structural search & TODO scanning to backend and supports timeline, macros, view modes, and actions-on-save', async () => {
    const { backend, ssrQueries } = createFakeProductivityBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: PRODUCTIVITY_BACKEND_API, useValue: backend },
      ],
    });

    const service = TestBed.inject(ProductivityService);
    await service.hydrateWorkspace('/tmp/ws');

    expect(service.todos().length).toBe(2);
    service.setTodoScopeFilter('changedFiles');
    expect(service.filteredTodos().map((t) => t.id)).toEqual(['todo-live-1']);

    const matches = await service.runWorkspaceStructuralSearch(
      'console.log($ARG$)',
      'logger.debug($ARG$)',
    );
    expect(ssrQueries).toEqual(['console.log($ARG$)']);
    expect(matches.length).toBe(1);
    expect(matches[0]?.replacementPreview).toBe('logger.debug(result)');

    const snap = service.addLocalHistorySnapshot(
      '/tmp/ws/src/app.ts',
      'Unit test snapshot',
      'const a = 1;\n',
      'const a = 2;\n',
    );
    const diffReq = service.buildTimelineDiffRequest(snap);
    expect(diffReq.leftContent).toBe('const a = 1;\n');
    expect(diffReq.rightContent).toBe('const a = 2;\n');

    service.startMacroRecording();
    service.recordMacroStep('editor.format', 'Format Document');
    service.recordMacroStep('file.save', 'Save File');
    const savedMacro = service.stopMacroRecording('Format & Save');
    expect(savedMacro?.steps.length).toBe(2);
    if (savedMacro) {
      expect(service.playbackMacro(savedMacro.id)?.runCount).toBe(1);
    }

    expect(service.toggleViewMode('zenMode')).toBe(true);
    expect(service.viewModes().distractionFree).toBe(true);
    service.setViewMode('screencastMode', true);
    expect(service.pushKeystroke('Cmd+Shift+E', 'Recent Locations')?.keys).toBe('Cmd+Shift+E');

    const hint = service.recordMouseActionForTrainer('file.save', 'Save', 'Cmd+S');
    expect(hint?.mouseClicks).toBe(1);

    const saved = service.runActionsOnSave('test.ts', 'const x = 1;   ');
    expect(saved.content).toBe('const x = 1;\n');
    expect(saved.modified).toBe(true);
  });

  it('renders <dc-ide-switcher>, <dc-recent-locations>, and <dc-power-tools-panel>', () => {
    const { backend } = createFakeProductivityBackend();
    TestBed.configureTestingModule({
      imports: [SwitcherModalComponent, RecentLocationsComponent, PowerToolsPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: PRODUCTIVITY_BACKEND_API, useValue: backend },
      ],
    });

    const switcherFixture = TestBed.createComponent(SwitcherModalComponent);
    switcherFixture.detectChanges();
    expect(switcherFixture.nativeElement.textContent).toContain('Tool Windows');
    expect(switcherFixture.nativeElement.textContent).toContain('Recent Open Tabs');

    const recentFixture = TestBed.createComponent(RecentLocationsComponent);
    recentFixture.detectChanges();
    expect(recentFixture.nativeElement.textContent).toContain('Show changed only');
    expect(tokenizeSnippetLine('const count = 42; // comment').length).toBeGreaterThan(2);

    const panelFixture = TestBed.createComponent(PowerToolsPanelComponent);
    panelFixture.detectChanges();
    expect(panelFixture.nativeElement.textContent).toContain('Power Tools');
    expect(panelFixture.nativeElement.textContent).toContain('Structural Search');
  });
});
