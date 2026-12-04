import { TestBed } from '@angular/core/testing';
import { ProfilerPanelComponent } from './profiler-panel.component';
import { ProfilerService } from './profiler.service';

describe('Performance Profiler, Flamegraph, Heap Delta & Advanced Debug (Prompt 040)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('supports CPU flamegraph zoom stack, search highlight, diff mode, and heap leak filter', () => {
    const service = TestBed.inject(ProfilerService);

    service.zoomToFrame('fr-editor');
    expect(service.zoomedFrameId()).toBe('fr-editor');
    expect(service.visibleFrames().every((f) => f.depth >= 1)).toBe(true);

    service.setSearchQuery('rope');
    expect(service.matchedFrameIds().has('fr-rope')).toBe(true);
    expect(service.matchedTotalPct()).toBeGreaterThan(0);

    service.resetZoom();
    expect(service.zoomedFrameId()).toBeNull();

    service.toggleDiffMode();
    expect(service.diffMode()).toBe(true);
    expect(service.diffEntries().length).toBeGreaterThan(0);

    service.toggleLeakOnlyFilter();
    expect(service.filteredHeapDeltas().every((item) => item.leakSuspect)).toBe(true);
  });

  it('handles process attach, disassembly instruction stepping, hex byte diffing, and IDE self-profiler', () => {
    const service = TestBed.inject(ProfilerService);

    const attached = service.attachToPid(41280);
    expect(attached?.name).toContain('node');
    expect(service.attachedPid()).toBe(41280);

    const beforeIp = service.disassemblyLines().find((l) => l.isCurrentIp)?.address;
    const afterStep = service.stepInstruction();
    expect(afterStep?.address).not.toBe(beforeIp);
    expect(service.memoryRows()[0].changedOffsets.length).toBeGreaterThan(0);

    expect(service.totalStartupMs()).toBeGreaterThan(0);
    service.refreshSelfDiagnostics();
    expect(service.editorFrameMs()).toBeLessThan(service.frameBudgetMs);
  });

  it('renders <dc-profiler-panel> safely in jsdom without canvas getContext errors', () => {
    TestBed.configureTestingModule({
      imports: [ProfilerPanelComponent],
    });
    const fixture = TestBed.createComponent(ProfilerPanelComponent);
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).toContain('Performance Profiler');
    expect(text).toContain('Flamegraph');
    expect(text).toContain('Hotspots & Heap');
    expect(text).toContain('Advanced Debug');
    expect(text).toContain('IDE Self-Profiler');

    let attachedCount = 0;
    fixture.componentInstance.attachProcessRequested.subscribe(() => {
      attachedCount += 1;
    });
    const proc = fixture.componentInstance.selectedProcess();
    expect(proc).not.toBeNull();
    if (proc) {
      fixture.componentInstance.attachSelectedProcess(proc);
    }
    expect(attachedCount).toBe(1);
  });
});
