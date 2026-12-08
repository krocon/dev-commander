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
  template: `
    <section class="dc-pf-panel" aria-label="Performance Profiler">
      <header class="dc-pf-header">
        <div class="dc-pf-title-group">
          <dc-icon name="flame" [size]="14" tone="accent" />
          <span class="dc-pf-title">Profiler</span>
          <span
            class="dc-pf-tag"
            [attr.title]="
              profiler.isDesktopRuntime()
                ? 'Active profiler capture or file source'
                : 'Sample profile until live capture or file load is run'
            "
          >
            {{ profiler.profileSourceLabel() }}
          </span>
        </div>

        <div class="dc-pf-tabs" role="tablist" aria-label="Profiler views">
          @for (tab of tabs; track tab.id) {
            <button
              type="button"
              role="tab"
              class="dc-pf-tab"
              [id]="'dc-pf-tab-' + tab.id"
              [attr.aria-selected]="activeTab() === tab.id"
              [attr.tabindex]="activeTab() === tab.id ? 0 : -1"
              (click)="activeTab.set(tab.id)"
              (keydown)="onTabsKeydown($event)"
            >
              <dc-icon [name]="tab.icon" [size]="12" />
              <span>{{ tab.label }}</span>
              <span class="dc-pf-badge">{{ tabBadge(tab.id) }}</span>
            </button>
          }
        </div>

        <div class="dc-pf-row">
          @if (profiler.isDesktopRuntime()) {
            <button
              type="button"
              class="dc-pf-btn"
              title="Open .cpuprofile or .folded file from disk"
              (click)="profiler.openCpuProfileFile()"
            >
              <dc-icon name="folder-open" [size]="11" />
              <span>Open CPU</span>
            </button>
            <button
              type="button"
              class="dc-pf-btn"
              title="Compare two CPU profile files"
              (click)="profiler.compareCpuProfileFiles()"
            >
              <dc-icon name="git-diff" [size]="11" />
              <span>Diff CPU</span>
            </button>
            <button
              type="button"
              class="dc-pf-btn"
              title="Compare two V8 .heapsnapshot files"
              (click)="profiler.compareHeapSnapshotFiles()"
            >
              <dc-icon name="layers" [size]="11" />
              <span>Diff Heap</span>
            </button>
          }

          <button
            type="button"
            class="dc-pf-btn"
            [class.dc-pf-btn-danger]="profiler.recording()"
            [class.dc-pf-btn-accent]="!profiler.recording()"
            (click)="profiler.toggleRecording()"
          >
            <dc-icon [name]="profiler.recording() ? 'stop' : 'play'" [size]="11" />
            <span>{{ profiler.recording() ? 'Stop' : 'Record' }}</span>
          </button>

          <button
            type="button"
            class="dc-pf-chip"
            [class.active]="profiler.diffMode()"
            [attr.aria-pressed]="profiler.diffMode()"
            (click)="profiler.toggleDiffMode()"
          >
            <dc-icon name="activity" [size]="11" />
            <span>Diff</span>
          </button>

          @if (profiler.diffMode()) {
            <button
              type="button"
              class="dc-pf-chip"
              [class.active]="profiler.diffNormalized()"
              [attr.aria-pressed]="profiler.diffNormalized()"
              title="Toggle share-normalized percentage diff vs absolute microseconds"
              (click)="profiler.toggleDiffNormalized()"
            >
              <span>{{ profiler.diffNormalized() ? 'Normalized %' : 'Absolute' }}</span>
            </button>
          }
        </div>
      </header>

      <div class="dc-pf-body" role="tabpanel" [attr.aria-labelledby]="'dc-pf-tab-' + activeTab()">
        @switch (activeTab()) {
          @case ('flamegraph') {
            <div class="dc-pf-toolbar">
              <label class="dc-pf-sr" for="dc-pf-search">Search flamegraph frames</label>
              <input
                id="dc-pf-search"
                type="search"
                class="dc-pf-input"
                placeholder="Search function or module (e.g. rope, tree_sitter, Angular)..."
                [value]="profiler.searchQuery()"
                (input)="onFlameSearch($event)"
              />
              @if (profiler.searchQuery().trim().length > 0) {
                <span class="dc-pf-tag">
                  matches: {{ profiler.matchedTotalPct() }}% self time
                </span>
              }

              <button
                type="button"
                class="dc-pf-btn"
                [disabled]="profiler.zoomedFrameId() === null"
                (click)="profiler.zoomOut()"
              >
                <dc-icon name="zoom-out" [size]="12" />
                <span>Zoom Out</span>
              </button>
              <button
                type="button"
                class="dc-pf-btn"
                [disabled]="profiler.zoomedFrameId() === null"
                (click)="profiler.resetZoom()"
              >
                <span>Reset Zoom</span>
              </button>

              @if (activeInspectorFrame(); as frame) {
                <button
                  type="button"
                  class="dc-pf-btn dc-pf-btn-accent"
                  (click)="emitLocation(frame.filePath, frame.line, frame.name)"
                >
                  <dc-icon name="external-link" [size]="12" />
                  <span>Open {{ frame.relPath }}:{{ frame.line }}</span>
                </button>
              }
            </div>

            <div class="dc-pf-flame-wrap">
              <canvas
                #flameCanvas
                class="dc-pf-canvas"
                width="820"
                height="136"
                tabindex="0"
                role="application"
                aria-label="Interactive CPU Flamegraph canvas. Click a frame to zoom, double-click to open source, Escape to reset zoom."
                (mousemove)="onCanvasMouseMove($event)"
                (mouseleave)="hoveredFrameId.set(null)"
                (click)="onCanvasClick($event)"
                (dblclick)="onCanvasDoubleClick($event)"
                (keydown)="onCanvasKeydown($event)"
              ></canvas>

              <div class="dc-pf-tooltip-bar" role="status" aria-live="polite">
                @if (activeInspectorFrame(); as frame) {
                  <span class="dc-pf-mono dc-pf-strong">{{ frame.name }}</span>
                  <span class="dc-pf-tag">Self: {{ frame.selfMs }} ms ({{ frame.selfPct }}%)</span>
                  <span class="dc-pf-tag">
                    Total: {{ frame.durationMs }} ms ({{ frame.totalPct }}%)
                  </span>
                  <span class="dc-pf-tag">{{ frame.samples }} samples</span>
                  @if (profiler.diffMode()) {
                    <span
                      class="dc-pf-tag"
                      [attr.data-diff]="frame.diffDeltaMs > 0 ? 'reg' : 'imp'"
                    >
                      Diff: {{ frame.diffDeltaMs > 0 ? '+' : '' }}{{ frame.diffDeltaMs }} ms
                    </span>
                  }
                } @else {
                  <span class="dc-pf-muted">
                    Hover or click any frame to inspect timing and zoom into its call subtree.
                  </span>
                }
              </div>
            </div>

            <div class="dc-pf-grid-wrap">
              <dc-data-grid
                [tableModel]="profiler.diffMode() ? diffTableModel() : callTreeTableModel()"
                [tableOptions]="callTreeTableOptions"
                [ariaLabel]="
                  profiler.diffMode()
                    ? 'Differential CPU flamegraph comparison'
                    : 'CPU profile top-down call tree'
                "
              />
            </div>
          }

          @case ('hotspotsHeap') {
            <div class="dc-pf-toolbar">
              <span class="dc-pf-strong">Bottom-Up Hotspots &amp; Heap Snapshot A/B Delta</span>
              <button
                type="button"
                class="dc-pf-chip"
                [class.active]="profiler.leakOnlyFilter()"
                [attr.aria-pressed]="profiler.leakOnlyFilter()"
                (click)="profiler.toggleLeakOnlyFilter()"
              >
                <dc-icon name="warning" [size]="11" tone="warning" />
                <span>Leaks Only ({{ profiler.leakSuspectCount() }})</span>
              </button>
              <span class="dc-pf-tag">
                Retained Delta: {{ profiler.totalRetainedDeltaKb() > 0 ? '+' : ''
                }}{{ profiler.totalRetainedDeltaKb() }} KB
              </span>
              @if (selectedHotspot(); as hs) {
                <button
                  type="button"
                  class="dc-pf-btn dc-pf-push-right"
                  (click)="emitLocation(hs.filePath, hs.line, hs.functionName)"
                >
                  <dc-icon name="file-code" [size]="12" />
                  <span>Open Hotspot</span>
                </button>
              }
              @if (selectedHeapDelta(); as hd) {
                <button
                  type="button"
                  class="dc-pf-btn"
                  (click)="emitLocation(hd.filePath, hd.line, hd.constructorName)"
                >
                  <dc-icon name="external-link" [size]="12" />
                  <span>Open Allocator</span>
                </button>
              }
            </div>

            <div class="dc-pf-dual-grids">
              <section class="dc-pf-grid-section" aria-label="CPU Bottom-Up Hotspots">
                <div class="dc-pf-pane-head">
                  <span class="dc-pf-strong">Hotspots (Self Time)</span>
                  <span class="dc-pf-tag">{{ profiler.hotspots().length }} functions</span>
                </div>
                <div class="dc-pf-grid-wrap">
                  <dc-data-grid
                    [tableModel]="hotspotsTableModel()"
                    [tableOptions]="hotspotsTableOptions"
                    ariaLabel="CPU Bottom-Up Hotspots table"
                  />
                </div>
              </section>

              <section class="dc-pf-grid-section" aria-label="Heap Snapshot A/B Delta">
                <div class="dc-pf-pane-head">
                  <span class="dc-pf-strong">Heap Snapshot A/B Delta</span>
                  <span class="dc-pf-tag">{{ profiler.filteredHeapDeltas().length }} types</span>
                </div>
                <div class="dc-pf-grid-wrap">
                  <dc-data-grid
                    [tableModel]="heapTableModel()"
                    [tableOptions]="heapTableOptions"
                    ariaLabel="Heap Snapshot A/B Delta table"
                  />
                </div>
              </section>
            </div>
          }

          @case ('advancedDebug') {
            <div class="dc-pf-subtabs" role="tablist" aria-label="Advanced debug views">
              @for (sub of visibleAdvancedDebugTabs(); track sub.id) {
                <button
                  type="button"
                  role="tab"
                  class="dc-pf-chip"
                  [class.active]="activeDebugTab() === sub.id"
                  [attr.aria-selected]="activeDebugTab() === sub.id"
                  (click)="activeDebugTab.set(sub.id)"
                >
                  {{ sub.label }}
                </button>
              }
            </div>

            @switch (activeDebugTab()) {
              @case ('attach') {
                <div class="dc-pf-toolbar">
                  <label class="dc-pf-sr" for="dc-pf-proc-filter">Filter OS processes</label>
                  <input
                    id="dc-pf-proc-filter"
                    type="search"
                    class="dc-pf-input"
                    placeholder="Filter by PID, runtime, command line, or debug port..."
                    [value]="profiler.processFilterQuery()"
                    (input)="onProcessFilter($event)"
                  />
                  @if (selectedProcess(); as proc) {
                    <button
                      type="button"
                      class="dc-pf-btn dc-pf-btn-accent"
                      (click)="attachSelectedProcess(proc)"
                    >
                      <dc-icon name="debug" [size]="12" />
                      <span>Attach PID {{ proc.pid }}</span>
                    </button>
                  }
                </div>

                <div class="dc-pf-grid-wrap">
                  <dc-data-grid
                    [tableModel]="processTableModel()"
                    [tableOptions]="processTableOptions"
                    ariaLabel="OS Process Picker for Attach to Process"
                  />
                </div>
              }

              @case ('disassembly') {
                @if (supportsDisassemble()) {
                  <div class="dc-pf-toolbar">
                    @if (!profiler.isDesktopRuntime()) {
                      <button
                        type="button"
                        class="dc-pf-btn dc-pf-btn-accent"
                        (click)="profiler.stepInstruction()"
                      >
                        <dc-icon name="step-into" [size]="12" />
                        <span>Step Instruction</span>
                      </button>
                    } @else {
                      <button
                        type="button"
                        class="dc-pf-btn dc-pf-btn-accent"
                        [disabled]="!(debug?.isPaused() ?? false)"
                        (click)="loadLiveDisassembly()"
                      >
                        <dc-icon name="refresh" [size]="12" />
                        <span>Load Disassembly</span>
                      </button>
                    }
                    <span class="dc-pf-muted">
                      DAP disassemble view (instruction granularity)
                    </span>
                  </div>

                  <div class="dc-pf-disasm-list" role="list" aria-label="Disassembly listing">
                    @if (activeDisassemblyRows().length === 0) {
                      <div class="dc-pf-status">
                        Pause at a native frame and press Load Disassembly to inspect instructions.
                      </div>
                    }
                    @for (line of activeDisassemblyRows(); track line.address) {
                      <div
                        class="dc-pf-disasm-row"
                        role="listitem"
                        [class.current]="line.isCurrentIp"
                      >
                        <button
                          type="button"
                          class="dc-pf-bp-btn"
                          [attr.aria-pressed]="line.hasBreakpoint"
                          [attr.aria-label]="'Toggle breakpoint at ' + line.address"
                          (click)="profiler.toggleDisassemblyBreakpoint(line.address)"
                        >
                          <dc-icon
                            name="breakpoint"
                            [size]="11"
                            [tone]="line.hasBreakpoint ? 'danger' : 'muted'"
                          />
                        </button>
                        <span class="dc-pf-mono dc-pf-addr">{{ line.address }}</span>
                        <span class="dc-pf-mono dc-pf-opcode">{{ line.opcode }}</span>
                        <span class="dc-pf-mono dc-pf-instr">{{ line.instruction }}</span>
                        <span class="dc-pf-mono dc-pf-ops">{{ line.operands }}</span>
                        @if (line.sourceFile && line.sourceLine > 0) {
                          <button
                            type="button"
                            class="dc-pf-link-btn dc-pf-push-right"
                            (click)="
                              emitLocation(
                                line.sourceFile,
                                line.sourceLine,
                                line.symbol ?? line.address
                              )
                            "
                          >
                            {{ line.relPath }}:{{ line.sourceLine }}
                          </button>
                        }
                      </div>
                    }
                  </div>
                }
              }

              @case ('memory') {
                @if (supportsReadMemory()) {
                  <div class="dc-pf-toolbar">
                    <label class="dc-pf-sr" for="dc-pf-mem-search">Search hex memory</label>
                    <input
                      id="dc-pf-mem-search"
                      type="search"
                      class="dc-pf-input dc-pf-mono"
                      placeholder="Filter hex address, bytes, or ASCII..."
                      [value]="profiler.memorySearchQuery()"
                      (input)="onMemorySearch($event)"
                    />
                    @if (!profiler.isDesktopRuntime()) {
                      <button type="button" class="dc-pf-btn" (click)="profiler.stepInstruction()">
                        <dc-icon name="step-into" [size]="12" />
                        <span>Step &amp; Diff Bytes</span>
                      </button>
                    } @else {
                      <input
                        type="text"
                        class="dc-pf-input dc-pf-mono"
                        aria-label="Memory reference address"
                        placeholder="0x... memory reference"
                        [value]="memoryRefInput()"
                        (input)="onMemoryRefInput($event)"
                      />
                      <button
                        type="button"
                        class="dc-pf-btn dc-pf-btn-accent"
                        [disabled]="!(debug?.isPaused() ?? false) || !memoryRefInput().trim()"
                        (click)="loadLiveMemory()"
                      >
                        <dc-icon name="refresh" [size]="12" />
                        <span>Read Memory</span>
                      </button>
                    }
                  </div>

                  <div class="dc-pf-grid-wrap">
                    @if (profiler.isDesktopRuntime() && activeMemoryRows().length === 0) {
                      <div class="dc-pf-status">
                        Enter a memory reference from a paused variable or frame and press Read
                        Memory.
                      </div>
                    } @else {
                      <dc-data-grid
                        [tableModel]="memoryTableModel()"
                        ariaLabel="Hex Memory Viewer with changed byte highlights"
                      />
                    }
                  </div>
                }
              }
            }
          }

          @case ('ideSelfProfiler') {
            <div class="dc-pf-toolbar">
              <span class="dc-pf-strong">IDE Startup &amp; Frame Diagnostics</span>
              <button
                type="button"
                class="dc-pf-btn dc-pf-push-right"
                (click)="profiler.refreshSelfDiagnostics()"
              >
                <dc-icon name="refresh" [size]="12" />
                <span>Refresh Telemetry</span>
              </button>
            </div>

            <div class="dc-pf-self-scroll">
              <div class="dc-pf-kpi-grid">
                <div class="dc-pf-kpi-card">
                  <span class="dc-pf-muted">Cold Start Total</span>
                  <strong class="dc-pf-kpi-val">{{ profiler.totalStartupMs() }} ms</strong>
                  <span class="dc-pf-tag">Budget &lt; 800 ms</span>
                </div>
                <div class="dc-pf-kpi-card">
                  <span class="dc-pf-muted">Tauri IPC p95 Latency</span>
                  <strong class="dc-pf-kpi-val">{{ profiler.ipcLatencyP95Ms() }} ms</strong>
                  <span class="dc-pf-tag">
                    p50: {{ profiler.ipcLatencyP50Ms() }} ms / p99:
                    {{ profiler.ipcLatencyP99Ms() }} ms
                  </span>
                </div>
                <div class="dc-pf-kpi-card">
                  <span class="dc-pf-muted">Editor Frame Budget</span>
                  <strong class="dc-pf-kpi-val">{{ profiler.editorFrameMs() }} ms</strong>
                  <span class="dc-pf-tag">
                    Target &lt; {{ profiler.frameBudgetMs }} ms (60 fps)
                  </span>
                </div>
              </div>

              <div class="dc-pf-phase-list">
                @for (phase of profiler.startupPhases(); track phase.id) {
                  <div class="dc-pf-phase-row">
                    <div class="dc-pf-phase-meta">
                      <span class="dc-pf-strong">{{ phase.phase }}</span>
                      <span class="dc-pf-mono">
                        {{ phase.durationMs }} ms / {{ phase.budgetMs }} ms
                      </span>
                    </div>
                    <div class="dc-pf-phase-track">
                      <div
                        class="dc-pf-phase-bar"
                        [attr.data-ok]="phase.withinBudget ? 'true' : 'false'"
                        [style.margin-left.%]="phaseOffsetPct(phase.startMs)"
                        [style.width.%]="phaseWidthPct(phase.durationMs)"
                      ></div>
                    </div>
                  </div>
                }
              </div>
            </div>
          }
        }
      </div>
    </section>
  `,
  styles: `
    :host {
      display: block;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-pf-sr {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .dc-pf-panel {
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

    .dc-pf-header,
    .dc-pf-toolbar,
    .dc-pf-subtabs,
    .dc-pf-pane-head {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 3px 8px;
      min-height: 28px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: nowrap;
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-pf-header::-webkit-scrollbar,
    .dc-pf-toolbar::-webkit-scrollbar,
    .dc-pf-subtabs::-webkit-scrollbar,
    .dc-pf-pane-head::-webkit-scrollbar,
    .dc-pf-tabs::-webkit-scrollbar {
      display: none;
    }

    .dc-pf-header {
      justify-content: space-between;
    }

    .dc-pf-toolbar,
    .dc-pf-subtabs {
      background: var(--dc-bg-surface-alt);
    }

    .dc-pf-title-group,
    .dc-pf-row {
      display: flex;
      align-items: center;
      gap: 5px;
      flex-shrink: 0;
    }

    .dc-pf-title,
    .dc-pf-strong {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-pf-status {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-pf-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-pf-tab {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 3px 7px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11.5px;
      cursor: pointer;
      white-space: nowrap;
      flex: none;
    }

    .dc-pf-tab:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-pf-tab[aria-selected='true'] {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-pf-badge {
      padding: 0 5px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-pf-body {
      flex: 1;
      min-height: 0;
      display: flex;
      flex-direction: column;
      overflow: hidden;
    }

    .dc-pf-input {
      flex: 1;
      min-width: 140px;
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
    }

    .dc-pf-btn,
    .dc-pf-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-pf-chip {
      height: 22px;
      padding: 0 7px;
      color: var(--dc-text-muted);
    }

    .dc-pf-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
    }

    .dc-pf-btn-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-pf-btn-danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-pf-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-pf-link-btn {
      border: 0;
      padding: 0;
      background: transparent;
      color: var(--dc-accent);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
      text-decoration: underline;
    }

    .dc-pf-tab:focus-visible,
    .dc-pf-btn:focus-visible,
    .dc-pf-chip:focus-visible,
    .dc-pf-canvas:focus-visible,
    .dc-pf-input:focus-visible,
    .dc-pf-link-btn:focus-visible,
    .dc-pf-bp-btn:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 1px;
    }

    .dc-pf-flame-wrap {
      display: flex;
      flex-direction: column;
      border-bottom: 1px solid var(--dc-border);
      background: var(--ed-bg);
      flex-shrink: 0;
    }

    .dc-pf-canvas {
      width: 100%;
      height: 76px;
      display: block;
      cursor: pointer;
    }

    .dc-pf-tooltip-bar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 2px 8px;
      background: var(--dc-bg-header);
      border-top: 1px solid var(--dc-border-subtle);
      flex-wrap: wrap;
      min-height: 20px;
    }

    .dc-pf-grid-wrap {
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    .dc-pf-dual-grids {
      flex: 1;
      min-height: 0;
      display: grid;
      grid-template-rows: minmax(0, 1fr) minmax(0, 1fr);
      overflow: hidden;
    }

    @container (min-width: 720px) {
      .dc-pf-dual-grids {
        grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
        grid-template-rows: minmax(0, 1fr);
      }

      .dc-pf-grid-section {
        border-bottom: none;
        border-right: 1px solid var(--dc-border-subtle);
      }
    }

    .dc-pf-grid-section {
      display: flex;
      flex-direction: column;
      min-height: 0;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-pf-disasm-list {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      display: flex;
      flex-direction: column;
      background: var(--ed-bg);
    }

    .dc-pf-disasm-row {
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 4px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-pf-disasm-row.current {
      background: var(--ed-line-highlight);
    }

    .dc-pf-bp-btn {
      display: inline-flex;
      align-items: center;
      border: 0;
      background: transparent;
      cursor: pointer;
      padding: 2px;
    }

    .dc-pf-addr {
      color: var(--ed-gutter-fg);
      min-width: 112px;
    }

    .dc-pf-opcode {
      color: var(--syn-comment);
      min-width: 96px;
    }

    .dc-pf-instr {
      color: var(--syn-keyword);
      min-width: 64px;
      font-weight: 600;
    }

    .dc-pf-ops {
      color: var(--ed-text);
    }

    .dc-pf-self-scroll {
      flex: 1;
      overflow-y: auto;
      padding: 10px;
      display: flex;
      flex-direction: column;
      gap: 12px;
    }

    .dc-pf-kpi-grid {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
      gap: 8px;
    }

    .dc-pf-kpi-card {
      padding: 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-pf-kpi-val {
      font-family: var(--dc-font-mono);
      font-size: 16px;
      color: var(--dc-accent);
    }

    .dc-pf-phase-list {
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-pf-phase-row {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-pf-phase-meta {
      display: flex;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-pf-phase-track {
      height: 10px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      overflow: hidden;
    }

    .dc-pf-phase-bar {
      height: 100%;
      background: var(--dc-accent);
      border-radius: 999px;
    }

    .dc-pf-phase-bar[data-ok='false'] {
      background: var(--dc-danger);
    }

    .dc-pf-tag {
      padding: 1px 6px;
      border-radius: 3px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-pf-tag[data-diff='reg'] {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .dc-pf-tag[data-diff='imp'] {
      border-color: var(--dc-success);
      color: var(--dc-success);
    }

    .dc-pf-mono {
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-pf-muted {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-pf-push-right {
      margin-left: auto;
    }
  `,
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

    effect(() => {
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
