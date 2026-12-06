import {
  AfterViewInit,
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DataGridComponent, DcIconComponent } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px140,
  px160,
  px180,
  px200,
  px70,
  px80,
} from '@guiexpert/table';
import {
  ArchEgoHops,
  ArchGraphNodeItem,
  ArchLayoutKind,
  ArchLevel,
  ArchOpenLocationEvent,
  ArchRunAffectedTestsEvent,
  ArchSidebarTab,
} from './architecture.models';
import { ArchitectureGraphService } from './architecture-graph.service';

const LEVEL_OPTIONS: readonly { readonly id: ArchLevel; readonly label: string }[] = [
  { id: 'workspace', label: 'Workspace' },
  { id: 'fileImports', label: 'File Imports' },
  { id: 'typeComponent', label: 'Type / Component' },
  { id: 'externalDeps', label: 'External Deps' },
];

const LAYOUT_OPTIONS: readonly { readonly id: ArchLayoutKind; readonly label: string }[] = [
  { id: 'layered', label: 'Layered' },
  { id: 'clustered', label: 'Clustered' },
  { id: 'radial', label: 'Radial' },
];

const SIDEBAR_TABS: readonly { readonly id: ArchSidebarTab; readonly label: string }[] = [
  { id: 'cycles', label: 'Cycles' },
  { id: 'violations', label: 'Violations' },
  { id: 'impact', label: 'Impact' },
  { id: 'metrics', label: 'Metrics' },
];

function isJsdomEnvironment(): boolean {
  return typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent);
}

@Component({
  selector: 'dc-architecture-panel',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-architecture-panel-host',
  },
  template: `
    <section class="dc-arch-panel" aria-label="Architecture and Dependency Graph">
      <header class="dc-arch-header">
        <div class="dc-arch-title-group">
          <dc-icon name="network" [size]="14" tone="accent" />
          <span class="dc-arch-title">Architecture</span>
          <span class="dc-pill"
            >{{ arch.visibleNodes().length }}n / {{ arch.visibleEdges().length }}e</span
          >
        </div>

        <div class="dc-arch-actions" role="toolbar" aria-label="Graph export actions">
          @if (!inEditorTab()) {
            <button
              type="button"
              class="dc-icon-btn"
              title="Open Architecture Graph in Editor Tab"
              aria-label="Open Architecture Graph in Editor Tab"
              (click)="openInEditorTab.emit()"
            >
              <dc-icon name="external-link" [size]="13" />
            </button>
          }
          <button
            type="button"
            class="dc-icon-btn"
            title="Copy Mermaid"
            aria-label="Copy Mermaid"
            (click)="copyMermaid()"
          >
            <dc-icon name="copy" [size]="13" />
          </button>
          <button
            type="button"
            class="dc-icon-btn"
            title="Export SVG"
            aria-label="Export SVG"
            (click)="exportSvg()"
          >
            <dc-icon name="download" [size]="13" />
          </button>
        </div>
      </header>

      <div class="dc-arch-controls" role="toolbar" aria-label="Graph layout and filters">
        <label class="dc-sr-only" for="dc-arch-level">Graph level</label>
        <select
          id="dc-arch-level"
          class="dc-select"
          [value]="arch.level()"
          (change)="onLevelChange($event)"
        >
          @for (opt of levelOptions; track opt.id) {
            <option [value]="opt.id">{{ opt.label }}</option>
          }
        </select>

        <label class="dc-sr-only" for="dc-arch-layout">Graph layout</label>
        <select
          id="dc-arch-layout"
          class="dc-select"
          [value]="arch.layout()"
          (change)="onLayoutChange($event)"
        >
          @for (opt of layoutOptions; track opt.id) {
            <option [value]="opt.id">{{ opt.label }}</option>
          }
        </select>

        <label class="dc-sr-only" for="dc-arch-hops">Ego network depth</label>
        <select
          id="dc-arch-hops"
          class="dc-select"
          [value]="arch.egoHops()"
          (change)="onHopsChange($event)"
        >
          <option value="1">1 Hop</option>
          <option value="2">2 Hops</option>
          <option value="3">3 Hops</option>
        </select>

        <button
          type="button"
          class="dc-chip"
          [class.active]="arch.onlyCycles()"
          [attr.aria-pressed]="arch.onlyCycles()"
          (click)="arch.toggleOnlyCycles()"
        >
          <dc-icon name="warning" [size]="12" tone="warning" />
          <span>Only Cycles ({{ arch.cycles().length }})</span>
        </button>

        <button
          type="button"
          class="dc-chip"
          [class.active]="arch.onlyViolations()"
          [attr.aria-pressed]="arch.onlyViolations()"
          (click)="arch.toggleOnlyViolations()"
        >
          <dc-icon name="shield-alert" [size]="12" tone="danger" />
          <span>Only Violations ({{ arch.violations().length }})</span>
        </button>

        <button
          type="button"
          class="dc-chip"
          [class.active]="arch.hideTests()"
          [attr.aria-pressed]="arch.hideTests()"
          (click)="arch.toggleHideTests()"
        >
          <dc-icon name="filter" [size]="12" />
          <span>Hide Tests</span>
        </button>

        <div class="dc-zoom-group" role="group" aria-label="Canvas zoom controls">
          <button
            type="button"
            class="dc-icon-btn"
            title="Zoom out"
            aria-label="Zoom out"
            (click)="adjustZoom(-0.15)"
          >
            <dc-icon name="zoom-out" [size]="13" />
          </button>
          <span class="dc-zoom-label">{{ zoomPercent() }}%</span>
          <button
            type="button"
            class="dc-icon-btn"
            title="Zoom in"
            aria-label="Zoom in"
            (click)="adjustZoom(0.15)"
          >
            <dc-icon name="zoom-in" [size]="13" />
          </button>
          <button
            type="button"
            class="dc-icon-btn"
            title="Reset viewport"
            aria-label="Reset viewport"
            (click)="resetViewport()"
          >
            <dc-icon name="refresh" [size]="13" />
          </button>
        </div>
      </div>

      @if (liveFeedback(); as feedback) {
        <div class="dc-status-banner" role="status" aria-live="polite">
          <dc-icon name="info" [size]="13" tone="accent" />
          <span>{{ feedback }}</span>
        </div>
      }

      <div class="dc-arch-split">
        <div class="dc-canvas-pane">
          <canvas
            #graphCanvas
            class="dc-graph-canvas"
            tabindex="0"
            role="img"
            aria-label="Interactive dependency graph canvas. Use plus, minus, and arrow keys to zoom and pan."
            (pointerdown)="onCanvasPointerDown($event)"
            (pointermove)="onCanvasPointerMove($event)"
            (pointerup)="onCanvasPointerUp($event)"
            (dblclick)="onCanvasDoubleClick($event)"
            (wheel)="onCanvasWheel($event)"
            (keydown)="onCanvasKeydown($event)"
          ></canvas>

          <div class="dc-legend" aria-label="Edge style legend">
            <span class="dc-legend-item">Solid: Dependency</span>
            <span class="dc-legend-item" data-tone="warning">Long-Dash [CYCLE]: Circular</span>
            <span class="dc-legend-item" data-tone="danger">Dot-Dash [!]: Boundary Rule</span>
          </div>
        </div>

        <aside class="dc-arch-sidebar" aria-label="Architecture analysis tables">
          <nav class="dc-tabs" role="tablist" aria-label="Analysis views">
            @for (tab of sidebarTabs; track tab.id) {
              <button
                type="button"
                role="tab"
                class="dc-tab"
                [id]="'dc-arch-tab-' + tab.id"
                [class.active]="arch.sidebarTab() === tab.id"
                [attr.aria-selected]="arch.sidebarTab() === tab.id"
                [attr.aria-controls]="'dc-arch-panel-' + tab.id"
                (click)="arch.setSidebarTab(tab.id)"
              >
                {{ tab.label }}
              </button>
            }
          </nav>

          @if (arch.selectedNode(); as node) {
            <div class="dc-selected-bar">
              <span class="dc-selected-copy">
                <strong>{{ node.label }}</strong>
                <span class="dc-muted"
                  >Ca:{{ node.fanIn }} Ce:{{ node.fanOut }} I:{{ node.instability }}</span
                >
              </span>
              <div class="dc-btn-row">
                <button type="button" class="dc-btn" (click)="openSelectedNode()">
                  <dc-icon name="external-link" [size]="12" />
                  <span>Open</span>
                </button>
                <button type="button" class="dc-btn-primary" (click)="emitRunAffectedTests()">
                  <dc-icon name="flask" [size]="12" />
                  <span>Run Affected Tests</span>
                </button>
              </div>
            </div>
          }

          <div
            class="dc-grid-wrap"
            role="tabpanel"
            [id]="'dc-arch-panel-' + arch.sidebarTab()"
            [attr.aria-labelledby]="'dc-arch-tab-' + arch.sidebarTab()"
          >
            @switch (arch.sidebarTab()) {
              @case ('cycles') {
                @if (arch.cycles().length === 0) {
                  <div class="dc-empty">No circular dependencies detected on this graph level.</div>
                } @else {
                  <dc-data-grid
                    [tableModel]="cyclesTableModel()"
                    [tableOptions]="cyclesTableOptions"
                    ariaLabel="Circular dependencies table"
                  />
                }
              }
              @case ('violations') {
                @if (arch.violations().length === 0) {
                  <div class="dc-empty">Zero architecture boundary violations on this level.</div>
                } @else {
                  <dc-data-grid
                    [tableModel]="violationsTableModel()"
                    [tableOptions]="violationsTableOptions"
                    ariaLabel="Architecture boundary violations table"
                  />
                }
              }
              @case ('impact') {
                @if (arch.impactRows().length === 0) {
                  <div class="dc-empty">No upstream dependents for the selected node.</div>
                } @else {
                  <dc-data-grid
                    [tableModel]="impactTableModel()"
                    [tableOptions]="impactTableOptions"
                    ariaLabel="Change impact analysis table"
                  />
                }
              }
              @case ('metrics') {
                <dc-data-grid
                  [tableModel]="metricsTableModel()"
                  [tableOptions]="metricsTableOptions"
                  ariaLabel="Coupling metrics table"
                />
              }
            }
          </div>
        </aside>
      </div>
    </section>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .dc-arch-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-arch-header,
    .dc-arch-controls {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 4px;
      flex-wrap: wrap;
      padding: 4px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-arch-controls {
      justify-content: flex-start;
      background: var(--dc-bg-surface);
    }

    .dc-arch-title-group,
    .dc-arch-actions,
    .dc-zoom-group,
    .dc-btn-row {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
    }

    .dc-zoom-group {
      margin-left: auto;
    }

    @container (max-width: 520px) {
      .dc-zoom-group {
        margin-left: 0;
      }
    }

    .dc-arch-title {
      font-weight: 600;
    }

    .dc-pill {
      padding: 1px 6px;
      border-radius: 999px;
      font-size: 11px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
    }

    .dc-select,
    .dc-btn,
    .dc-btn-primary,
    .dc-chip,
    .dc-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      min-block-size: 24px;
      min-inline-size: 24px;
      max-inline-size: 100%;
      padding: 3px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font: inherit;
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
      flex-shrink: 0;
    }

    .dc-icon-btn {
      padding: 3px;
    }

    .dc-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-chip {
      border-radius: 999px;
      font-size: 11px;
    }

    .dc-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-zoom-label,
    .dc-muted {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-status-banner {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 10px;
      font-size: 11px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-arch-split {
      flex: 1;
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: minmax(200px, 1.35fr) minmax(140px, 1fr);
      min-height: 0;
      overflow: hidden;
    }

    @container (min-width: 560px) {
      .dc-arch-split {
        grid-template-columns: minmax(260px, 58%) minmax(0, 1fr);
        grid-template-rows: minmax(0, 1fr);
      }

      .dc-canvas-pane {
        border-bottom: none;
        border-right: 1px solid var(--dc-border-subtle);
      }
    }

    .dc-canvas-pane {
      position: relative;
      display: flex;
      flex-direction: column;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--ed-bg);
      min-height: 0;
      overflow: hidden;
    }

    .dc-graph-canvas {
      flex: 1;
      width: 100%;
      height: 100%;
      display: block;
      cursor: grab;
      touch-action: none;
    }

    .dc-graph-canvas:active {
      cursor: grabbing;
    }

    .dc-legend {
      display: flex;
      align-items: center;
      gap: 4px 8px;
      flex-wrap: wrap;
      padding: 3px 6px;
      font-size: 10.5px;
      background: var(--dc-bg-surface-alt);
      border-top: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
    }

    .dc-legend-item[data-tone='warning'] {
      color: var(--dc-warning);
      font-weight: 600;
    }

    .dc-legend-item[data-tone='danger'] {
      color: var(--dc-danger);
      font-weight: 600;
    }

    .dc-arch-sidebar {
      display: flex;
      flex-direction: column;
      min-height: 0;
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-tabs {
      display: flex;
      gap: 2px;
      padding: 4px 8px 0;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-tab {
      min-block-size: 26px;
      padding: 4px 9px;
      border: none;
      border-bottom: 2px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      font: inherit;
      font-size: 12px;
      cursor: pointer;
    }

    .dc-tab.active {
      color: var(--dc-text);
      border-bottom-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-selected-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
      padding: 6px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-size: 12px;
      flex-shrink: 0;
    }

    .dc-selected-copy {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-grid-wrap {
      flex: 1;
      min-height: 140px;
      overflow: hidden;
    }

    .dc-empty {
      padding: 18px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    button:focus-visible,
    select:focus-visible,
    canvas:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 2px;
    }
  `,
})
export class ArchitecturePanelComponent implements AfterViewInit {
  readonly arch = inject(ArchitectureGraphService);

  readonly openLocation = output<ArchOpenLocationEvent>();
  readonly runAffectedTests = output<ArchRunAffectedTestsEvent>();
  readonly inEditorTab = input<boolean>(false);
  readonly openInEditorTab = output<void>();

  private readonly canvasRef = viewChild<ElementRef<HTMLCanvasElement>>('graphCanvas');

  readonly levelOptions = LEVEL_OPTIONS;
  readonly layoutOptions = LAYOUT_OPTIONS;
  readonly sidebarTabs = SIDEBAR_TABS;

  readonly zoom = signal<number>(1);
  readonly panX = signal<number>(0);
  readonly panY = signal<number>(0);
  readonly exportFeedback = signal<string | null>(null);

  private dragging = false;
  private dragMoved = false;
  private dragStartX = 0;
  private dragStartY = 0;
  private originPanX = 0;
  private originPanY = 0;

  readonly zoomPercent = computed(() => Math.round(this.zoom() * 100));
  readonly liveFeedback = computed(() => this.exportFeedback() ?? this.arch.statusMessage());

  readonly cyclesTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.arch.cycles()[rowIndex];
    if (row) {
      this.arch.focusCycle(row.id);
    }
  });

  readonly violationsTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.arch.violations()[rowIndex];
    if (row) {
      this.arch.selectNode(row.source);
      this.openLocation.emit({
        filePath: row.filePath,
        lineNumber: row.lineNumber,
        label: row.ruleId,
      });
    }
  });

  readonly impactTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.arch.impactRows()[rowIndex];
    if (row) {
      this.arch.selectNode(row.nodeId);
    }
  });

  readonly metricsTableOptions = this.createRowSelectionOptions((rowIndex) => {
    const row = this.arch.couplingMetrics()[rowIndex];
    if (row) {
      this.arch.selectNode(row.nodeId);
    }
  });

  readonly cyclesTableModel = computed<TableModelIf>(() => {
    const rows = this.arch.cycles().map((c) => ({
      severity: c.severity.toUpperCase(),
      length: String(c.length),
      path: c.path,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'severity', headerLabel: 'Severity', width: px80 }),
        ColumnDef.create({ property: 'length', headerLabel: 'Nodes', width: px70 }),
        ColumnDef.create({ property: 'path', headerLabel: 'Cycle Path', width: px200 }),
      ],
    });
  });

  readonly violationsTableModel = computed<TableModelIf>(() => {
    const rows = this.arch.violations().map((v) => ({
      ruleId: v.ruleId,
      edge: `${v.source} -> ${v.target}`,
      location: `${v.filePath}:${v.lineNumber}`,
      message: v.message,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'ruleId', headerLabel: 'Rule', width: px140 }),
        ColumnDef.create({ property: 'edge', headerLabel: 'Edge', width: px160 }),
        ColumnDef.create({ property: 'location', headerLabel: 'Source', width: px160 }),
        ColumnDef.create({ property: 'message', headerLabel: 'Message', width: px200 }),
      ],
    });
  });

  readonly impactTableModel = computed<TableModelIf>(() => {
    const rows = this.arch.impactRows().map((r) => ({
      label: r.label,
      impactKind: r.impactKind,
      hops: String(r.hops),
      filePath: `${r.filePath}:${r.lineNumber}`,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'label', headerLabel: 'Dependent', width: px140 }),
        ColumnDef.create({ property: 'impactKind', headerLabel: 'Impact', width: px100 }),
        ColumnDef.create({ property: 'hops', headerLabel: 'Hops', width: px70 }),
        ColumnDef.create({ property: 'filePath', headerLabel: 'Location', width: px180 }),
      ],
    });
  });

  readonly metricsTableModel = computed<TableModelIf>(() => {
    const rows = this.arch.couplingMetrics().map((m) => ({
      label: m.label,
      fanIn: String(m.fanIn),
      fanOut: String(m.fanOut),
      instability: m.instability.toFixed(2),
      hubStatus: m.hubStatus,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'label', headerLabel: 'Module', width: px140 }),
        ColumnDef.create({ property: 'fanIn', headerLabel: 'Ca', width: px70 }),
        ColumnDef.create({ property: 'fanOut', headerLabel: 'Ce', width: px70 }),
        ColumnDef.create({ property: 'instability', headerLabel: 'I', width: px80 }),
        ColumnDef.create({ property: 'hubStatus', headerLabel: 'Profile', width: px120 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      this.arch.visibleNodes();
      this.arch.visibleEdges();
      this.arch.selectedNodeId();
      this.zoom();
      this.panX();
      this.panY();
      this.drawGraph();
    });
  }

  ngAfterViewInit(): void {
    this.drawGraph();
  }

  onLevelChange(event: Event): void {
    this.arch.setLevel((event.target as HTMLSelectElement).value as ArchLevel);
  }

  onLayoutChange(event: Event): void {
    this.arch.setLayout((event.target as HTMLSelectElement).value as ArchLayoutKind);
  }

  onHopsChange(event: Event): void {
    const parsed = Number((event.target as HTMLSelectElement).value);
    const hops: ArchEgoHops = parsed === 1 ? 1 : parsed === 3 ? 3 : 2;
    this.arch.setEgoHops(hops);
  }

  adjustZoom(delta: number): void {
    this.zoom.update((z) => Math.min(2.2, Math.max(0.45, Math.round((z + delta) * 100) / 100)));
  }

  resetViewport(): void {
    this.zoom.set(1);
    this.panX.set(0);
    this.panY.set(0);
  }

  openSelectedNode(): void {
    const node = this.arch.selectedNode();
    if (!node) {
      return;
    }
    this.openLocation.emit({
      filePath: node.filePath,
      lineNumber: node.lineNumber,
      label: node.label,
    });
  }

  emitRunAffectedTests(): void {
    const node = this.arch.selectedNode();
    if (!node) {
      return;
    }
    this.runAffectedTests.emit({
      targetNodeId: node.id,
      testFiles: this.arch.affectedTestFiles(),
    });
  }

  async copyMermaid(): Promise<void> {
    const mermaid = this.arch.exportMermaid();
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(mermaid);
      }
      this.exportFeedback.set(`Copied Mermaid diagram (${mermaid.split('\n').length} lines).`);
    } catch {
      this.exportFeedback.set('Generated Mermaid diagram (clipboard unavailable in this context).');
    }
  }

  async exportSvg(): Promise<void> {
    const svg = this.arch.exportSvg();
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(svg);
      }
      this.exportFeedback.set(`Exported Architecture SVG (${svg.length} bytes).`);
    } catch {
      this.exportFeedback.set(`Generated Architecture SVG (${svg.length} bytes).`);
    }
  }

  onCanvasPointerDown(event: PointerEvent): void {
    this.dragging = true;
    this.dragMoved = false;
    this.dragStartX = event.clientX;
    this.dragStartY = event.clientY;
    this.originPanX = this.panX();
    this.originPanY = this.panY();
  }

  onCanvasPointerMove(event: PointerEvent): void {
    if (!this.dragging) {
      return;
    }
    const dx = event.clientX - this.dragStartX;
    const dy = event.clientY - this.dragStartY;
    if (Math.abs(dx) > 3 || Math.abs(dy) > 3) {
      this.dragMoved = true;
      this.panX.set(this.originPanX + dx);
      this.panY.set(this.originPanY + dy);
    }
  }

  onCanvasPointerUp(event: PointerEvent): void {
    const wasClick = this.dragging && !this.dragMoved;
    this.dragging = false;
    if (!wasClick) {
      return;
    }
    const hit = this.hitTestNode(event);
    if (hit) {
      this.arch.selectNode(hit.id);
    }
  }

  onCanvasDoubleClick(event: MouseEvent): void {
    const hit = this.hitTestNode(event);
    if (hit) {
      this.arch.selectNode(hit.id);
      this.openLocation.emit({
        filePath: hit.filePath,
        lineNumber: hit.lineNumber,
        label: hit.label,
      });
    }
  }

  onCanvasWheel(event: WheelEvent): void {
    event.preventDefault();
    this.adjustZoom(event.deltaY < 0 ? 0.1 : -0.1);
  }

  onCanvasKeydown(event: KeyboardEvent): void {
    switch (event.key) {
      case '+':
      case '=':
        this.adjustZoom(0.15);
        break;
      case '-':
        this.adjustZoom(-0.15);
        break;
      case '0':
        this.resetViewport();
        break;
      case 'ArrowLeft':
        this.panX.update((x) => x + 24);
        break;
      case 'ArrowRight':
        this.panX.update((x) => x - 24);
        break;
      case 'ArrowUp':
        this.panY.update((y) => y + 24);
        break;
      case 'ArrowDown':
        this.panY.update((y) => y - 24);
        break;
    }
  }

  private hitTestNode(event: MouseEvent): ArchGraphNodeItem | null {
    const canvas = this.canvasRef()?.nativeElement;
    if (!canvas) {
      return null;
    }
    const rect = canvas.getBoundingClientRect();
    const scale = this.zoom();
    const worldX = (event.clientX - rect.left - this.panX()) / scale;
    const worldY = (event.clientY - rect.top - this.panY()) / scale;

    for (const node of this.arch.visibleNodes()) {
      if (Math.abs(worldX - node.x) <= 68 && Math.abs(worldY - node.y) <= 18) {
        return node;
      }
    }
    return null;
  }

  private drawGraph(): void {
    if (isJsdomEnvironment()) {
      return;
    }
    const canvas = this.canvasRef()?.nativeElement;
    if (!canvas) {
      return;
    }
    const ctx = canvas.getContext('2d');
    if (!ctx) {
      return;
    }

    const dpr = typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1;
    const width = Math.max(300, canvas.clientWidth || 640);
    const height = Math.max(220, canvas.clientHeight || 360);
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);

    const styles = getComputedStyle(canvas);
    const tok = (name: string, fallback: string): string =>
      styles.getPropertyValue(name).trim() || fallback;

    const bgColor = tok('--ed-bg', 'Canvas');
    const surfaceColor = tok('--dc-bg-surface', 'Canvas');
    const selectedBg = tok('--dc-bg-selected', 'Highlight');
    const borderColor = tok('--dc-border', 'GrayText');
    const textColor = tok('--dc-text', 'CanvasText');
    const accentColor = tok('--dc-accent', 'Highlight');
    const warnColor = tok('--dc-warning', 'darkorange');
    const dangerColor = tok('--dc-danger', 'crimson');

    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.fillStyle = bgColor;
    ctx.fillRect(0, 0, width, height);

    ctx.translate(this.panX(), this.panY());
    ctx.scale(this.zoom(), this.zoom());

    const nodes = this.arch.visibleNodes();
    const edges = this.arch.visibleEdges();
    const selectedId = this.arch.selectedNodeId();
    const nodeById = new Map<string, ArchGraphNodeItem>();
    for (const n of nodes) {
      nodeById.set(n.id, n);
    }

    for (const edge of edges) {
      const src = nodeById.get(edge.source);
      const dst = nodeById.get(edge.target);
      if (!src || !dst) {
        continue;
      }
      ctx.save();
      ctx.beginPath();
      if (edge.isViolation) {
        ctx.strokeStyle = dangerColor;
        ctx.lineWidth = 2.2;
        ctx.setLineDash([3, 3]);
      } else if (edge.isCycle) {
        ctx.strokeStyle = warnColor;
        ctx.lineWidth = 2.2;
        ctx.setLineDash([8, 4]);
      } else if (edge.source === selectedId || edge.target === selectedId) {
        ctx.strokeStyle = accentColor;
        ctx.lineWidth = 1.8;
      } else {
        ctx.strokeStyle = borderColor;
        ctx.lineWidth = 1.2;
      }
      ctx.moveTo(src.x, src.y);
      ctx.lineTo(dst.x, dst.y);
      ctx.stroke();

      if (edge.isViolation || edge.isCycle) {
        const mx = (src.x + dst.x) / 2;
        const my = (src.y + dst.y) / 2;
        ctx.setLineDash([]);
        ctx.fillStyle = edge.isViolation ? dangerColor : warnColor;
        ctx.font = '600 10px sans-serif';
        ctx.textAlign = 'center';
        ctx.fillText(edge.isViolation ? '[!]' : '[CYCLE]', mx, my - 4);
      }
      ctx.restore();
    }

    for (const node of nodes) {
      const isSelected = node.id === selectedId;
      const boxW = 136;
      const boxH = 36;
      const x = node.x - boxW / 2;
      const y = node.y - boxH / 2;

      ctx.fillStyle = isSelected ? selectedBg : surfaceColor;
      ctx.strokeStyle = node.hasVulnerability
        ? dangerColor
        : isSelected
          ? accentColor
          : borderColor;
      ctx.lineWidth = isSelected ? 2 : 1.2;
      ctx.beginPath();
      ctx.roundRect(x, y, boxW, boxH, 6);
      ctx.fill();
      ctx.stroke();

      ctx.fillStyle = textColor;
      ctx.font = isSelected ? '600 11px sans-serif' : '500 11px sans-serif';
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(node.label.slice(0, 20), node.x, node.y);
    }

    ctx.restore();
  }

  private createRowSelectionOptions(
    onRowSelected: (rowIndex: number) => void,
  ): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          onRowSelected(indices[0]);
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
