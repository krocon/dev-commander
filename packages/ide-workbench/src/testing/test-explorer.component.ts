import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import {
  DataGridComponent,
  DcFileIconComponent,
  DcIconComponent,
  DcIconName,
  DcIconTone,
} from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px120,
  px140,
  px180,
  px220,
} from '@guiexpert/table';
import {
  TestDiffRequestEvent,
  TestExplorerTabId,
  TestFramework,
  TestLocationEvent,
  TestNode,
  TestStatus,
  TestStatusFilter,
} from './testing.models';
import {
  coverageTierFromPct,
  moveToolbarFocus,
  testStatusIconName,
  testStatusIconTone,
} from './testing-runners.helper';
import {
  FlattenedTestTreeRow,
  TestRunnerService,
  formatTestDuration,
  formatTestFrameworkLabel,
  formatUncoveredLinesSummary,
} from './testing.service';

interface FilterChipDescriptor {
  readonly id: TestStatusFilter;
  readonly label: string;
}

const FILTER_CHIPS: readonly FilterChipDescriptor[] = [
  { id: 'all', label: 'All' },
  { id: 'failed', label: 'Failed' },
  { id: 'skipped', label: 'Skipped' },
  { id: 'slow', label: 'Slow' },
];

const TEST_EXPLORER_TABS: readonly { readonly id: TestExplorerTabId; readonly label: string }[] = [
  { id: 'tests', label: 'Tests' },
  { id: 'coverage', label: 'Coverage' },
];

@Component({
  selector: 'dc-test-explorer',
  imports: [DataGridComponent, DcIconComponent, DcFileIconComponent],
  host: {
    class: 'dc-test-explorer-host',
  },
  templateUrl: './test-explorer.component.html',
  styleUrl: './test-explorer.component.css',
})
export class TestExplorerComponent {
  readonly runner = inject(TestRunnerService);

  readonly autoInitialize = input<boolean>(true);
  readonly workspaceRoot = input<string | undefined>(undefined);

  readonly openLocation = output<TestLocationEvent>();
  readonly openDiffRequested = output<TestDiffRequestEvent>();
  readonly debugNodeRequested = output<TestNode>();
  readonly fixWithAgentRequested = output<TestNode>();

  readonly filterChips = FILTER_CHIPS;
  readonly tabs = TEST_EXPLORER_TABS;
  readonly activeTab = signal<TestExplorerTabId>('tests');

  readonly inspectedFailureNode = computed<TestNode | null>(() => {
    const selected = this.runner.selectedNode();
    if (selected?.failure) {
      return selected;
    }
    return null;
  });

  readonly footerStatusText = computed<string>(() => {
    if (this.runner.isRunning()) {
      return 'Running tests...';
    }
    const summary = this.runner.lastSummary();
    if (summary) {
      return `Last run: ${summary.passed}/${summary.total} passed, ${summary.failed} failed, ${summary.skipped} skipped (${formatTestDuration(summary.durationMs)})`;
    }
    const c = this.runner.counts();
    return `${c.total} tests discovered (${c.passed} passed, ${c.failed} failed, ${c.skipped} skipped)`;
  });

  readonly coverageTableOptions: Partial<TableOptions> = this.createCoverageSelectionOptions();

  readonly coverageTableModel = computed<TableModelIf>(() => {
    const rows = this.runner.coverageRows().map((row) => ({
      file: row.filePath,
      lines: `${row.linePct.toFixed(1)}% (${row.linesCovered}/${row.linesTotal})`,
      branches: `${row.branchPct.toFixed(1)}% (${row.branchesCovered}/${row.branchesTotal})`,
      functions: `${row.functionPct.toFixed(1)}% (${row.functionsCovered}/${row.functionsTotal})`,
      uncovered: formatUncoveredLinesSummary(row.uncoveredLines),
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'file', headerLabel: 'File', width: px220 }),
        ColumnDef.create({ property: 'lines', headerLabel: 'Lines %', width: px120 }),
        ColumnDef.create({ property: 'branches', headerLabel: 'Branches %', width: px120 }),
        ColumnDef.create({ property: 'functions', headerLabel: 'Functions %', width: px140 }),
        ColumnDef.create({ property: 'uncovered', headerLabel: 'Uncovered', width: px180 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      const root = this.workspaceRoot();
      if (this.autoInitialize()) {
        void this.runner.initialize(root);
      }
    });
  }

  frameworkLabel(framework: TestFramework): string {
    return formatTestFrameworkLabel(framework);
  }

  onFrameworkFilterChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as TestFramework | 'all';
    this.runner.setFrameworkFilter(value);
  }

  onSearchInput(event: Event): void {
    this.runner.setSearchQuery((event.target as HTMLInputElement).value);
  }

  onCoverageSearchInput(event: Event): void {
    this.runner.setCoverageSearchQuery((event.target as HTMLInputElement).value);
  }

  filterChipCount(filter: TestStatusFilter): number {
    const c = this.runner.counts();
    switch (filter) {
      case 'all':
        return c.total;
      case 'failed':
        return c.failed;
      case 'skipped':
        return c.skipped;
      case 'slow':
        return c.slow;
    }
  }

  tabCount(tabId: TestExplorerTabId): number {
    if (tabId === 'tests') {
      return this.runner.counts().total;
    }
    return this.runner.coverageRows().length;
  }

  onTablistKeydown(event: KeyboardEvent): void {
    const ids = this.tabs.map((t) => t.id);
    const idx = ids.indexOf(this.activeTab());
    if (idx < 0) {
      return;
    }
    let nextIdx: number | null = null;
    if (event.key === 'ArrowRight') {
      nextIdx = (idx + 1) % ids.length;
    } else if (event.key === 'ArrowLeft') {
      nextIdx = (idx - 1 + ids.length) % ids.length;
    } else if (event.key === 'Home') {
      nextIdx = 0;
    } else if (event.key === 'End') {
      nextIdx = ids.length - 1;
    }
    if (nextIdx !== null) {
      event.preventDefault();
      const target = ids[nextIdx];
      if (target) {
        this.activeTab.set(target);
        const tablist = (event.currentTarget as HTMLElement | null)?.closest('[role="tablist"]');
        const nextBtn = tablist?.querySelector<HTMLButtonElement>(`#dc-test-tab-${target}`);
        nextBtn?.focus();
      }
    }
  }

  onToolbarKeydown(event: KeyboardEvent): void {
    moveToolbarFocus(event);
  }

  statusIconName(status: TestStatus): DcIconName {
    return testStatusIconName(status);
  }

  statusIconTone(status: TestStatus): DcIconTone {
    return testStatusIconTone(status);
  }

  formatDuration(durationMs?: number | null): string {
    return formatTestDuration(durationMs);
  }

  isSlowNode(node: TestNode): boolean {
    return node.kind === 'test' && (node.durationMs ?? 0) >= this.runner.slowThresholdMs();
  }

  onSelectTreeRow(row: FlattenedTestTreeRow): void {
    this.runner.selectNode(row.node.id);
  }

  jumpToNode(node: TestNode): void {
    if (!node.filePath) {
      return;
    }
    this.emitLocation(
      node.filePath,
      node.failure?.line ?? node.line ?? 1,
      node.column ?? 1,
      node.fullName,
    );
  }

  openExpectedActualDiff(node: TestNode): void {
    const diff = node.failure?.diff;
    if (!diff) {
      return;
    }
    this.openDiffRequested.emit({
      testId: node.id,
      testName: node.fullName,
      filePath: node.filePath ?? null,
      line: node.failure?.line ?? node.line ?? null,
      expected: diff.expected,
      actual: diff.actual,
      operator: diff.operator ?? null,
      expectedTitle: `Expected (${node.label})`,
      actualTitle: `Actual (${node.label})`,
    });
  }

  coverageTier(pct: number): 'high' | 'mid' | 'low' {
    return coverageTierFromPct(pct);
  }

  emitLocation(filePath: string, line: number, column = 1, label?: string): void {
    this.openLocation.emit({ filePath, line, column, label });
  }

  private createCoverageSelectionOptions(): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length === 0) {
          return;
        }
        const row = this.runner.coverageRows()[indices[0]];
        if (!row) {
          return;
        }
        this.runner.selectCoverageFile(row.filePath);
        this.emitLocation(
          row.filePath,
          row.firstUncoveredLine ?? 1,
          1,
          `${row.filePath} (${row.linePct.toFixed(1)}% covered)`,
        );
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
