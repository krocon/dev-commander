import {
  Component,
  DestroyRef,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import {
  DataGridComponent,
  DcIconComponent,
  DcIconName,
  handleRovingTablistKeydown,
  injectThemeRevision,
} from '@dev-commander/ui-kit';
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
  px220,
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  AdvancedDebugSubTab,
  AttachProcessItem,
  FlameFrameCategory,
  FlameFrameItem,
  ProfilerLocationEvent,
  ProfilerPanelTab,
} from './profiler.models';
import { ProfilerService } from './profiler.service';
import { DebugService } from '../debug/debug.service';

interface ProfilerTabDescriptor {
  readonly id: ProfilerPanelTab;
  readonly label: string;
  readonly icon: DcIconName;
}

interface FlameHitRect {
  readonly frame: FlameFrameItem;
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
}

const PROFILER_TABS: readonly ProfilerTabDescriptor[] = [
  { id: 'flamegraph', label: 'Flamegraph', icon: 'flame' },
  { id: 'hotspotsHeap', label: 'Hotspots & Heap', icon: 'cpu' },
  { id: 'advancedDebug', label: 'Advanced Debug', icon: 'debug' },
  { id: 'ideSelfProfiler', label: 'IDE Self-Profiler', icon: 'gauge' },
];

const ADVANCED_DEBUG_TABS: readonly { readonly id: AdvancedDebugSubTab; readonly label: string }[] =
  [
    { id: 'attach', label: 'Attach Process' },
    { id: 'disassembly', label: 'Disassembly' },
    { id: 'memory', label: 'Hex Memory' },
  ];

const ROW_HEIGHT = 22;
const ROW_GAP = 2;

@Component({
  selector: 'dc-profiler-panel',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-profiler-panel-host',
  },
  templateUrl: './profiler-panel.component.html',
  styleUrl: './profiler-panel.component.css',
})
export class ProfilerPanelComponent {
  readonly profiler = inject(ProfilerService);
  readonly debug = inject(DebugService, { optional: true });

  readonly initialTab = input<ProfilerPanelTab>('flamegraph');

  readonly openLocation = output<ProfilerLocationEvent>();
  readonly attachProcessRequested = output<AttachProcessItem>();

  readonly flameCanvas = viewChild<ElementRef<HTMLCanvasElement>>('flameCanvas');

  readonly tabs = PROFILER_TABS;
  readonly advancedDebugTabs = ADVANCED_DEBUG_TABS;

  readonly supportsDisassemble = computed<boolean>(() =>
    Boolean(this.debug?.isActive() && this.debug.activeCapabilities().supportsDisassembleRequest),
  );

  readonly supportsReadMemory = computed<boolean>(() =>
    Boolean(this.debug?.isActive() && this.debug.activeCapabilities().supportsReadMemoryRequest),
  );

  readonly visibleAdvancedDebugTabs = computed<
    readonly { readonly id: AdvancedDebugSubTab; readonly label: string }[]
  >(() =>
    ADVANCED_DEBUG_TABS.filter((tab) => {
      if (tab.id === 'disassembly') {
        return this.supportsDisassemble();
      }
      if (tab.id === 'memory') {
        return this.supportsReadMemory();
      }
      return true;
    }),
  );

  readonly liveDisassemblyRows = signal<
    readonly {
      readonly address: string;
      readonly opcode: string;
      readonly instruction: string;
      readonly operands: string;
      readonly sourceFile: string;
      readonly relPath: string;
      readonly sourceLine: number;
      readonly symbol: string | null;
      readonly hasBreakpoint: boolean;
      readonly isCurrentIp: boolean;
    }[]
  >([]);

  readonly liveMemoryRows = signal<
    readonly {
      readonly address: string;
      readonly bytes: readonly string[];
      readonly ascii: string;
      readonly changedOffsets: readonly number[];
    }[]
  >([]);

  readonly memoryRefInput = signal<string>('');

  readonly activeDisassemblyRows = computed(() =>
    this.profiler.isDesktopRuntime()
      ? this.liveDisassemblyRows()
      : this.profiler.disassemblyLines(),
  );

  readonly activeMemoryRows = computed(() => {
    const base = this.profiler.isDesktopRuntime()
      ? this.liveMemoryRows()
      : this.profiler.filteredMemoryRows();
    const query = this.profiler.memorySearchQuery().trim().toLowerCase();
    if (!query || !this.profiler.isDesktopRuntime()) {
      return base;
    }
    return base.filter(
      (row) =>
        row.address.toLowerCase().includes(query) ||
        row.ascii.toLowerCase().includes(query) ||
        row.bytes.some((b) => b.toLowerCase().includes(query)),
    );
  });

  readonly activeTab = signal<ProfilerPanelTab>('flamegraph');
  readonly activeDebugTab = signal<AdvancedDebugSubTab>('attach');
  readonly hoveredFrameId = signal<string | null>(null);
  readonly selectedCallIndex = signal<number>(0);
  readonly selectedHotspotIndex = signal<number>(0);
  readonly selectedHeapIndex = signal<number>(0);
  readonly selectedProcessIndex = signal<number>(0);

  private hitRects: FlameHitRect[] = [];

  readonly activeInspectorFrame = computed<FlameFrameItem | null>(() => {
    const hovered = this.hoveredFrameId();
    const list = this.profiler.visibleFrames();
    if (hovered) {
      return list.find((f) => f.id === hovered) ?? null;
    }
    return this.profiler.zoomedFrame() ?? list[this.selectedCallIndex()] ?? list[0] ?? null;
  });

  readonly selectedHotspot = computed(
    () =>
      this.profiler.hotspots()[this.selectedHotspotIndex()] ?? this.profiler.hotspots()[0] ?? null,
  );

  readonly selectedHeapDelta = computed(
    () =>
      this.profiler.filteredHeapDeltas()[this.selectedHeapIndex()] ??
      this.profiler.filteredHeapDeltas()[0] ??
      null,
  );

  readonly selectedProcess = computed(
    () =>
      this.profiler.filteredAttachProcesses()[this.selectedProcessIndex()] ??
      this.profiler.filteredAttachProcesses()[0] ??
      null,
  );

  readonly callTreeTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      this.selectedCallIndex.set(rowIndex);
    },
  );

  readonly callTreeTableModel = computed<TableModelIf>(() => {
    const rows = this.profiler.callTree().map((entry) => ({
      name: `${'  '.repeat(entry.depth)}${entry.name}`,
      module: entry.module,
      selfMs: `${entry.selfMs} ms (${entry.selfPct}%)`,
      totalMs: `${entry.totalMs} ms (${entry.totalPct}%)`,
      samples: String(entry.samples),
      source: `${entry.relPath}:${entry.line}`,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Call Tree Frame', width: px220 }),
        ColumnDef.create({ property: 'module', headerLabel: 'Module', width: px140 }),
        ColumnDef.create({ property: 'selfMs', headerLabel: 'Self Time', width: px120 }),
        ColumnDef.create({ property: 'totalMs', headerLabel: 'Total Time', width: px120 }),
        ColumnDef.create({ property: 'samples', headerLabel: 'Samples', width: px80 }),
        ColumnDef.create({ property: 'source', headerLabel: 'Source', width: px200 }),
      ],
    });
  });

  readonly diffTableModel = computed<TableModelIf>(() => {
    const rows = this.profiler.diffEntries().map((entry) => ({
      fn: entry.functionName,
      baseline: `${entry.baselineMs} ms`,
      current: `${entry.currentMs} ms`,
      delta: `${entry.deltaMs > 0 ? '+' : ''}${entry.deltaMs} ms (${entry.deltaPct}%)`,
      status: entry.status.toUpperCase(),
      source: `${entry.relPath}:${entry.line}`,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'fn', headerLabel: 'Function', width: px220 }),
        ColumnDef.create({ property: 'baseline', headerLabel: 'Before', width: px90 }),
        ColumnDef.create({ property: 'current', headerLabel: 'After', width: px90 }),
        ColumnDef.create({ property: 'delta', headerLabel: 'Delta', width: px140 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Trend', width: px100 }),
        ColumnDef.create({ property: 'source', headerLabel: 'Source', width: px180 }),
      ],
    });
  });

  readonly hotspotsTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      this.selectedHotspotIndex.set(rowIndex);
    },
  );

  readonly hotspotsTableModel = computed<TableModelIf>(() => {
    const rows = this.profiler.hotspots().map((item) => ({
      fn: item.functionName,
      module: item.module,
      self: `${item.selfMs} ms (${item.selfPct}%)`,
      total: `${item.totalMs} ms`,
      samples: String(item.samples),
      source: `${item.relPath}:${item.line}`,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'fn', headerLabel: 'Hotspot Function', width: px220 }),
        ColumnDef.create({ property: 'module', headerLabel: 'Module', width: px120 }),
        ColumnDef.create({ property: 'self', headerLabel: 'Self Time', width: px120 }),
        ColumnDef.create({ property: 'total', headerLabel: 'Total', width: px90 }),
        ColumnDef.create({ property: 'samples', headerLabel: 'Samples', width: px80 }),
        ColumnDef.create({ property: 'source', headerLabel: 'Source', width: px180 }),
      ],
    });
  });

  readonly heapTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((rowIndex) => {
    this.selectedHeapIndex.set(rowIndex);
  });

  readonly heapTableModel = computed<TableModelIf>(() => {
    const rows = this.profiler.filteredHeapDeltas().map((item) => ({
      ctor: item.constructorName,
      deltaCount: `${item.countDelta >= 0 ? '+' : ''}${item.countDelta}`,
      shallow: `${item.shallowSizeKb} KB`,
      retained: `${item.retainedSizeKb} KB`,
      deltaKb: `${item.retainedDeltaKb >= 0 ? '+' : ''}${item.retainedDeltaKb} KB`,
      leak: item.leakSuspect ? 'LEAK SUSPECT' : 'OK',
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'ctor', headerLabel: 'Constructor', width: px200 }),
        ColumnDef.create({ property: 'deltaCount', headerLabel: 'Delta Count', width: px100 }),
        ColumnDef.create({ property: 'shallow', headerLabel: 'Shallow', width: px90 }),
        ColumnDef.create({ property: 'retained', headerLabel: 'Retained', width: px100 }),
        ColumnDef.create({ property: 'deltaKb', headerLabel: 'Delta A->B', width: px100 }),
        ColumnDef.create({ property: 'leak', headerLabel: 'Status', width: px120 }),
      ],
    });
  });

  readonly processTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      this.selectedProcessIndex.set(rowIndex);
    },
  );

  readonly processTableModel = computed<TableModelIf>(() => {
    const attached = this.profiler.attachedPid();
    const rows = this.profiler.filteredAttachProcesses().map((proc) => ({
      pid: proc.pid === attached ? `${proc.pid} *` : String(proc.pid),
      name: proc.name,
      runtime: proc.runtime,
      port: proc.debugPort !== null ? `:${proc.debugPort}` : '-',
      cpu: `${proc.cpuPct}%`,
      mem: `${proc.memoryMb} MB`,
      cmd: proc.commandLine,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'pid', headerLabel: 'PID', width: px80 }),
        ColumnDef.create({ property: 'name', headerLabel: 'Process', width: px160 }),
        ColumnDef.create({ property: 'runtime', headerLabel: 'Runtime', width: px80 }),
        ColumnDef.create({ property: 'port', headerLabel: 'Debug Port', width: px90 }),
        ColumnDef.create({ property: 'cpu', headerLabel: 'CPU', width: px70 }),
        ColumnDef.create({ property: 'mem', headerLabel: 'Memory', width: px80 }),
        ColumnDef.create({ property: 'cmd', headerLabel: 'Command', width: px220 }),
      ],
    });
  });

  readonly memoryTableModel = computed<TableModelIf>(() => {
    const rows = this.activeMemoryRows().map((row) => {
      const formatted = row.bytes.map((byte, idx) =>
        row.changedOffsets.includes(idx) ? `[${byte}]` : byte,
      );
      return {
        address: row.address,
        low: formatted.slice(0, 8).join(' '),
        high: formatted.slice(8, 16).join(' '),
        ascii: row.ascii,
        changed:
          row.changedOffsets.length > 0
            ? row.changedOffsets.map((o) => `+0x${o.toString(16)}`).join(', ')
            : '-',
      };
    });

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'address', headerLabel: 'Address', width: px140 }),
        ColumnDef.create({ property: 'low', headerLabel: '00 - 07', width: px200 }),
        ColumnDef.create({ property: 'high', headerLabel: '08 - 0F', width: px200 }),
        ColumnDef.create({ property: 'ascii', headerLabel: 'ASCII', width: px140 }),
        ColumnDef.create({ property: 'changed', headerLabel: 'Changed', width: px100 }),
      ],
    });
  });

  constructor() {
    const destroyRef = inject(DestroyRef);
    destroyRef.onDestroy(() => {
      if (this.pendingZoomTimer !== null) {
        clearTimeout(this.pendingZoomTimer);
        this.pendingZoomTimer = null;
      }
    });

    effect(() => {
      this.activeTab.set(this.initialTab());
    });

    effect(() => {
      const visible = this.visibleAdvancedDebugTabs();
      const current = this.activeDebugTab();
      if (!visible.some((tab) => tab.id === current)) {
        this.activeDebugTab.set('attach');
      }
    });

    const themeRevision = injectThemeRevision();
    effect(() => {
      themeRevision();
      const canvasRef = this.flameCanvas();
      const frames = this.profiler.visibleFrames();
      const matched = this.profiler.matchedFrameIds();
      const diff = this.profiler.diffMode();
      const hovered = this.hoveredFrameId();
      if (canvasRef) {
        this.renderFlamegraph(canvasRef.nativeElement, frames, matched, diff, hovered);
      }
    });
  }

  tabBadge(tab: ProfilerPanelTab): number {
    switch (tab) {
      case 'flamegraph':
        return this.profiler.visibleFrames().length;
      case 'hotspotsHeap':
        return this.profiler.leakSuspectCount();
      case 'advancedDebug':
        return this.profiler.attachProcesses().length;
      case 'ideSelfProfiler':
        return this.profiler.startupPhases().length;
    }
  }

  onMemoryRefInput(event: Event): void {
    this.memoryRefInput.set((event.target as HTMLInputElement).value);
  }

  async loadLiveDisassembly(): Promise<void> {
    if (!this.debug) {
      return;
    }
    const items = await this.debug.disassembleActiveFrame(32);
    const mapped = items.map((item, idx) => {
      const sourceFile = String(item['sourceFile'] ?? item['sourcePath'] ?? '');
      return {
        address: String(item['address'] ?? ''),
        opcode: String(item['opcodes'] ?? item['instructionBytes'] ?? ''),
        instruction: String(item['instruction'] ?? ''),
        operands: '',
        sourceFile,
        relPath: sourceFile.split(/[/\\]/).pop() ?? '',
        sourceLine: Number(item['line'] ?? 0),
        symbol: typeof item['symbol'] === 'string' ? item['symbol'] : null,
        hasBreakpoint: false,
        isCurrentIp: idx === 0,
      };
    });
    this.liveDisassemblyRows.set(mapped);
  }

  async loadLiveMemory(): Promise<void> {
    if (!this.debug) {
      return;
    }
    const ref = this.memoryRefInput().trim();
    if (!ref) {
      return;
    }
    const snapshot = await this.debug.readMemoryReference(ref, 256);
    const rawRows = Array.isArray(snapshot?.['rows'])
      ? (snapshot['rows'] as readonly Record<string, unknown>[])
      : [];
    this.liveMemoryRows.set(
      rawRows.map((row) => ({
        address: String(row['address'] ?? ''),
        bytes: Array.isArray(row['hexBytes'])
          ? row['hexBytes'].map(String)
          : Array.isArray(row['bytes'])
            ? row['bytes'].map(String)
            : [],
        ascii: String(row['ascii'] ?? ''),
        changedOffsets: Array.isArray(row['changedIndices'])
          ? row['changedIndices'].map(Number)
          : Array.isArray(row['changedOffsets'])
            ? row['changedOffsets'].map(Number)
            : [],
      })),
    );
  }

  onTabsKeydown(event: KeyboardEvent): void {
    handleRovingTablistKeydown(
      event,
      this.tabs.map((t) => t.id),
      this.activeTab(),
      (nextTab) => this.activeTab.set(nextTab),
    );
  }

  onFlameSearch(event: Event): void {
    this.profiler.setSearchQuery((event.target as HTMLInputElement).value);
  }

  onProcessFilter(event: Event): void {
    this.profiler.setProcessFilterQuery((event.target as HTMLInputElement).value);
    this.selectedProcessIndex.set(0);
  }

  onMemorySearch(event: Event): void {
    this.profiler.setMemorySearchQuery((event.target as HTMLInputElement).value);
  }

  attachSelectedProcess(proc: AttachProcessItem): void {
    this.profiler.attachToPid(proc.pid);
    this.attachProcessRequested.emit(proc);
  }

  emitLocation(filePath: string, line: number, label?: string): void {
    this.openLocation.emit({ filePath, line, column: 1, label });
  }

  phaseOffsetPct(startMs: number): number {
    const total = Math.max(1, this.profiler.totalStartupMs());
    return Math.min(95, Math.round((startMs / total) * 100));
  }

  phaseWidthPct(durationMs: number): number {
    const total = Math.max(1, this.profiler.totalStartupMs());
    return Math.max(3, Math.round((durationMs / total) * 100));
  }

  private pendingZoomTimer: ReturnType<typeof setTimeout> | null = null;
  private lastClickedFrame: FlameFrameItem | null = null;

  onCanvasMouseMove(event: MouseEvent): void {
    const hit = this.findHitFrame(event);
    this.hoveredFrameId.set(hit?.id ?? null);
  }

  onCanvasClick(event: MouseEvent): void {
    const hit = this.findHitFrame(event);
    if (!hit) {
      return;
    }
    // Preserve the originally clicked frame so a double-click navigates to it even before zoom reflows hitRects.
    if (event.detail <= 1) {
      this.lastClickedFrame = hit;
      if (this.pendingZoomTimer !== null) {
        clearTimeout(this.pendingZoomTimer);
      }
      const targetId = hit.id;
      this.pendingZoomTimer = setTimeout(() => {
        this.pendingZoomTimer = null;
        this.profiler.zoomToFrame(targetId);
      }, 220);
    } else if (this.pendingZoomTimer !== null) {
      clearTimeout(this.pendingZoomTimer);
      this.pendingZoomTimer = null;
    }
  }

  onCanvasDoubleClick(event: MouseEvent): void {
    if (this.pendingZoomTimer !== null) {
      clearTimeout(this.pendingZoomTimer);
      this.pendingZoomTimer = null;
    }
    const target = this.lastClickedFrame ?? this.findHitFrame(event);
    this.lastClickedFrame = null;
    if (target) {
      this.emitLocation(target.filePath, target.line, target.name);
    }
  }

  onCanvasKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      this.profiler.resetZoom();
    } else if (event.key === 'Backspace') {
      event.preventDefault();
      this.profiler.zoomOut();
    } else if (event.key === 'Enter' || event.key === ' ') {
      const frame = this.activeInspectorFrame();
      if (frame) {
        event.preventDefault();
        this.emitLocation(frame.filePath, frame.line, frame.name);
      }
    }
  }

  private findHitFrame(event: MouseEvent): FlameFrameItem | null {
    const canvas = this.flameCanvas()?.nativeElement;
    if (!canvas) {
      return null;
    }
    const rect = canvas.getBoundingClientRect();
    const x = event.clientX - rect.left;
    const y = event.clientY - rect.top;
    const match = this.hitRects.find(
      (item) => x >= item.x && x <= item.x + item.w && y >= item.y && y <= item.y + item.h,
    );
    return match?.frame ?? null;
  }

  private renderFlamegraph(
    canvas: HTMLCanvasElement,
    frames: readonly FlameFrameItem[],
    matchedIds: ReadonlySet<string>,
    diffMode: boolean,
    hoveredId: string | null,
  ): void {
    this.hitRects = this.computeHitRects(canvas, frames);
    if (typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent)) {
      return;
    }

    const ctx = canvas.getContext('2d');
    if (!ctx) {
      return;
    }

    const cssWidth = Math.max(320, canvas.clientWidth || canvas.width);
    const cssHeight = Math.max(120, canvas.clientHeight || canvas.height);
    const dpr = typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1;

    canvas.width = Math.round(cssWidth * dpr);
    canvas.height = Math.round(cssHeight * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const styles = getComputedStyle(canvas);
    const bg = styles.getPropertyValue('--ed-bg').trim() || 'Canvas';
    const text = styles.getPropertyValue('--ed-text').trim() || 'CanvasText';
    const border = styles.getPropertyValue('--dc-border').trim() || 'GrayText';
    const accent = styles.getPropertyValue('--dc-accent').trim() || 'Highlight';

    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, cssWidth, cssHeight);
    ctx.font = '11px monospace';
    ctx.textBaseline = 'middle';

    for (const rect of this.hitRects) {
      const isMatched = matchedIds.has(rect.frame.id);
      const isHovered = hoveredId === rect.frame.id;
      ctx.fillStyle = this.resolveFrameColor(styles, rect.frame, diffMode, isMatched);
      ctx.globalAlpha = matchedIds.size > 0 && !isMatched ? 0.35 : isHovered ? 1 : 0.86;
      ctx.fillRect(rect.x, rect.y, rect.w, rect.h);

      ctx.globalAlpha = 1;
      ctx.strokeStyle = isMatched || isHovered ? accent : border;
      ctx.lineWidth = isMatched || isHovered ? 1.5 : 0.75;
      ctx.strokeRect(rect.x + 0.5, rect.y + 0.5, Math.max(0, rect.w - 1), Math.max(0, rect.h - 1));

      if (rect.w > 46) {
        ctx.save();
        ctx.beginPath();
        ctx.rect(rect.x + 4, rect.y, Math.max(0, rect.w - 8), rect.h);
        ctx.clip();
        ctx.fillStyle = text;
        ctx.fillText(
          `${rect.frame.name} (${rect.frame.totalPct}%)`,
          rect.x + 5,
          rect.y + rect.h / 2,
        );
        ctx.restore();
      }
    }
  }

  private computeHitRects(
    canvas: HTMLCanvasElement,
    frames: readonly FlameFrameItem[],
  ): FlameHitRect[] {
    if (frames.length === 0) {
      return [];
    }
    const width = Math.max(320, canvas.clientWidth || canvas.width || 820);
    const minDepth = frames.reduce((min, f) => Math.min(min, f.depth), frames[0].depth);
    const zoomed = this.profiler.zoomedFrame();
    const minStart = zoomed ? zoomed.startMs : 0;
    const totalSpan = Math.max(1, zoomed ? zoomed.durationMs : 1000);

    return frames.map((frame) => {
      const x = ((frame.startMs - minStart) / totalSpan) * width;
      const w = Math.max(4, (frame.durationMs / totalSpan) * width - 1);
      const y = 6 + (frame.depth - minDepth) * (ROW_HEIGHT + ROW_GAP);
      return { frame, x, y, w, h: ROW_HEIGHT };
    });
  }

  private resolveFrameColor(
    styles: CSSStyleDeclaration,
    frame: FlameFrameItem,
    diffMode: boolean,
    isMatched: boolean,
  ): string {
    if (isMatched) {
      return styles.getPropertyValue('--dc-warning').trim() || 'Highlight';
    }
    if (diffMode) {
      if (frame.diffDeltaMs > 0) {
        return styles.getPropertyValue('--dc-danger').trim() || 'Canvas';
      }
      if (frame.diffDeltaMs < 0) {
        return styles.getPropertyValue('--dc-success').trim() || 'Canvas';
      }
      return styles.getPropertyValue('--dc-bg-surface-alt').trim() || 'Canvas';
    }
    return this.categoryTokenColor(styles, frame.category);
  }

  private categoryTokenColor(styles: CSSStyleDeclaration, category: FlameFrameCategory): string {
    const tokenMap: Record<FlameFrameCategory, string> = {
      rust: '--dc-collab-7',
      typescript: '--dc-collab-1',
      angular: '--dc-collab-3',
      dom: '--dc-collab-2',
      runtime: '--dc-bg-selected',
    };
    return (
      styles.getPropertyValue(tokenMap[category]).trim() ||
      styles.getPropertyValue('--dc-bg-selected').trim() ||
      'Highlight'
    );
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
