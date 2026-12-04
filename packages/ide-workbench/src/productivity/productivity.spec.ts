import { TestBed } from '@angular/core/testing';
import { PowerToolsPanelComponent } from './power-tools-panel.component';
import { MAX_RECENT_LOCATIONS, ProductivityService } from './productivity.service';
import { RecentLocationsComponent, tokenizeSnippetLine } from './recent-locations.component';
import { SwitcherModalComponent } from './switcher-modal.component';

describe('Productivity Suite & Power Tools (Prompts 024, 028, 029)', () => {
  it('caps recent locations at 40 and supports changedOnly filtering', () => {
    const service = TestBed.inject(ProductivityService);
    service.clearRecentLocations();

    for (let i = 1; i <= 48; i += 1) {
      service.recordLocation({
        filePath: `/workspace/dev-commander/src/file_${i}.ts`,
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

  it('creates, edits, runs, and deletes scratch files across languages', () => {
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

  it('runs structural search ignoring comments and applies placeholder replacements', () => {
    const service = TestBed.inject(ProductivityService);
    const matches = service.structuralSearch('console.log($ARG$)', 'logger.debug($ARG$)');
    expect(matches.length).toBe(2);
    expect(matches[0]?.replacementPreview).toContain('logger.debug(');
    expect(matches.some((m) => m.matchedText.includes('ignored comment'))).toBe(false);

    const unwrapMatches = service.structuralSearch('$X$.unwrap()', '$X$.expect("msg")');
    expect(unwrapMatches.length).toBe(2);
    expect(unwrapMatches[0]?.replacementPreview).toBe('raw.expect("msg")');

    const applied = service.applyAllSsrMatches();
    expect(applied).toBe(2);
    expect(service.ssrMatches().every((m) => m.applied)).toBe(true);
  });

  it('manages TODO scope filtering, Call/Type hierarchies, unified Timeline, Macros, View Modes, and Prompt 029 helpers', () => {
    const service = TestBed.inject(ProductivityService);

    service.setTodoScopeFilter('changedFiles');
    expect(service.filteredTodos().every((t) => t.inChangedFile)).toBe(true);

    service.loadCallHierarchy('openWorkbenchTab', 'outgoing');
    expect(service.callHierarchy()[0]?.children.length).toBeGreaterThan(0);

    service.loadTypeHierarchy('PowerToolsPanelComponent', 'supertypes');
    expect(service.typeHierarchy()[0]?.children[0]?.name).toBe('DockableToolWindow');

    const snap = service.addLocalHistorySnapshot(
      '/workspace/dev-commander/apps/ide/src/app/app.ts',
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
      const played = service.playbackMacro(savedMacro.id);
      expect(played?.runCount).toBe(1);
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
    TestBed.configureTestingModule({
      imports: [SwitcherModalComponent, RecentLocationsComponent, PowerToolsPanelComponent],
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
