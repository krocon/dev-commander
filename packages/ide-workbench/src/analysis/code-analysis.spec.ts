import { TestBed } from '@angular/core/testing';
import { CodeAnalysisPanelComponent } from './code-analysis-panel.component';
import { CodeAnalysisService } from './code-analysis.service';

describe('Code Analysis, Metrics, Clones, Dead Code & Indexer (Prompts 036 & 037)', () => {
  it('filters code metrics hotspots and exports CSV/JSON', () => {
    const service = TestBed.inject(CodeAnalysisService);

    service.setHotspotFilter('complex');
    expect(
      service
        .filteredMetrics()
        .every((row) => row.cognitiveComplexity > 15 || row.cyclomaticComplexity > 10),
    ).toBe(true);

    service.setHotspotFilter('lowMaintainability');
    expect(service.filteredMetrics().every((row) => row.maintainabilityIndex < 65)).toBe(true);

    service.setHotspotFilter('all');
    const csv = service.exportMetricsCsv();
    expect(csv).toContain('File,Symbol,Language,Line,SLOC');

    const json = service.exportMetricsJson();
    expect(json).toContain('"avgMaintainability"');
  });

  it('builds clone compare payload, handles dead-code safe delete, and manages indexer caches', () => {
    const service = TestBed.inject(CodeAnalysisService);
    const firstClone = service.clones()[0];
    expect(firstClone).toBeDefined();
    if (firstClone) {
      const payload = service.compareClones(firstClone.id);
      expect(payload?.groupId).toBe(firstClone.id);
      expect(payload?.leftContent.length).toBeGreaterThan(0);
      expect(payload?.rightContent.length).toBeGreaterThan(0);
    }

    const beforeDead = service.deadCodeItems().length;
    const selectedIds = service.selectedDeadCodeItems().map((item) => item.id);
    expect(selectedIds.length).toBeGreaterThan(0);
    const removed = service.removeDeadCodeItems(selectedIds);
    expect(removed).toBe(selectedIds.length);
    expect(service.deadCodeItems().length).toBe(beforeDead - removed);

    expect(service.togglePause()).toBe(true);
    expect(service.paused()).toBe(true);
    service.invalidateCaches();
    expect(service.indexedFiles()).toBe(0);
    service.reindexWorkspace();
    expect(service.indexedFiles()).toBeGreaterThan(0);
  });

  it('renders <dc-code-analysis-panel> across tabs', () => {
    TestBed.configureTestingModule({
      imports: [CodeAnalysisPanelComponent],
    });
    const fixture = TestBed.createComponent(CodeAnalysisPanelComponent);
    fixture.detectChanges();

    expect(fixture.nativeElement.textContent).toContain('Code Analysis & Indexer');
    expect(fixture.nativeElement.textContent).toContain('Total SLOC');

    fixture.componentInstance.activeTab.set('indexer');
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Move Symbol Refactoring Preview');
  });
});
