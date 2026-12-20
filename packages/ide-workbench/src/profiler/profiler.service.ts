import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { Injectable, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  AttachProcessItem,
  CallTreeEntry,
  DiffFlameEntry,
  DisassemblyLineItem,
  FlameFrameItem,
  HeapDeltaEntry,
  HexMemoryRowItem,
  HotspotEntry,
  IdeStartupPhaseItem,
} from './profiler.models';
import {
  BackendCpuProfileReport,
  BackendNativeProfilerTool,
  BackendIdeSelfProfileReport,
  PROFILER_BACKEND_API,
} from './profiler.models';
import {
  INITIAL_DISASSEMBLY,
  INITIAL_FLAME_FRAMES,
  INITIAL_HEAP_DELTAS,
  INITIAL_MEMORY_ROWS,
  INITIAL_PROCESSES,
  INITIAL_STARTUP_PHASES,
  TOTAL_PROFILE_MS,
  flattenBackendFlameTree,
} from './profiler.fixtures';

@Injectable({ providedIn: 'root' })
export class ProfilerService {
  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('profiler', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }

  private readonly backend = inject(PROFILER_BACKEND_API, { optional: true });
  private readonly runtime = inject(DesktopRuntimeService);

  readonly isDesktopBacked = this.backend !== null;
  readonly isDesktopRuntime = computed<boolean>(
    () => this.runtime.isDesktopRuntime() || this.backend !== null,
  );
  private readonly useDemoData = !this.runtime.isDesktopRuntime() && this.backend === null;

  readonly diffNormalized = signal<boolean>(true);
  readonly nativeProfilers = signal<readonly BackendNativeProfilerTool[]>([]);
  readonly v8InspectorUrl = signal<string>('ws://127.0.0.1:9229');
  private readonly liveDiffRows = signal<readonly DiffFlameEntry[] | null>(null);
  private lastBeforeCpuPath: string | null = null;
  private lastAfterCpuPath: string | null = null;

  // --- CPU Flamegraph & Call Tree ---
  readonly recording = signal<boolean>(false);
  readonly profileSourceLabel = signal<string>(
    this.useDemoData
      ? 'v8-ide-startup.cpuprofile (48,200 samples, 1000 ms)'
      : 'No profile loaded - open .cpuprofile/.folded or capture V8 Inspector',
  );
  readonly frames = signal<readonly FlameFrameItem[]>(this.useDemoData ? INITIAL_FLAME_FRAMES : []);
  readonly zoomedFrameId = signal<string | null>(null);
  readonly zoomStack = signal<readonly string[]>([]);
  readonly searchQuery = signal<string>('');
  readonly diffMode = signal<boolean>(false);
  readonly statusMessage = signal<string | null>(null);

  readonly zoomedFrame = computed<FlameFrameItem | null>(() => {
    const id = this.zoomedFrameId();
    if (!id) {
      return null;
    }
    return this.frames().find((frame) => frame.id === id) ?? null;
  });

  readonly visibleFrames = computed<readonly FlameFrameItem[]>(() => {
    const all = this.frames();
    const zoomed = this.zoomedFrame();
    if (!zoomed) {
      return all;
    }
    const zStart = zoomed.startMs;
    const zEnd = zoomed.startMs + zoomed.durationMs;
    return all.filter((frame) => {
      const fEnd = frame.startMs + frame.durationMs;
      return frame.depth >= zoomed.depth && frame.startMs >= zStart && fEnd <= zEnd;
    });
  });

  readonly matchedFrameIds = computed<ReadonlySet<string>>(() => {
    const query = this.searchQuery().trim().toLowerCase();
    if (!query) {
      return new Set<string>();
    }
    const ids = new Set<string>();
    for (const frame of this.visibleFrames()) {
      if (
        frame.name.toLowerCase().includes(query) ||
        frame.module.toLowerCase().includes(query) ||
        frame.relPath.toLowerCase().includes(query)
      ) {
        ids.add(frame.id);
      }
    }
    return ids;
  });

  readonly matchedTotalPct = computed<number>(() => {
    const matched = this.matchedFrameIds();
    if (matched.size === 0) {
      return 0;
    }
    const sum = this.visibleFrames()
      .filter((frame) => matched.has(frame.id))
      .reduce((acc, frame) => acc + frame.selfPct, 0);
    return Number(Math.min(100, sum).toFixed(1));
  });

  readonly callTree = computed<readonly CallTreeEntry[]>(() =>
    this.visibleFrames().map((frame) => ({
      id: frame.id,
      name: frame.name,
      module: frame.module,
      filePath: frame.filePath,
      relPath: frame.relPath,
      line: frame.line,
      depth: frame.depth,
      totalMs: frame.durationMs,
      selfMs: frame.selfMs,
      totalPct: frame.totalPct,
      selfPct: frame.selfPct,
      samples: frame.samples,
    })),
  );

  readonly hotspots = computed<readonly HotspotEntry[]>(() =>
    [...this.frames()]
      .sort((a, b) => b.selfMs - a.selfMs)
      .map((frame) => ({
        id: frame.id,
        functionName: frame.name,
        module: frame.module,
        filePath: frame.filePath,
        relPath: frame.relPath,
        line: frame.line,
        selfMs: frame.selfMs,
        selfPct: frame.selfPct,
        totalMs: frame.durationMs,
        totalPct: frame.totalPct,
        samples: frame.samples,
      })),
  );

  readonly diffEntries = computed<readonly DiffFlameEntry[]>(() => {
    const live = this.liveDiffRows();
    if (live !== null) {
      return live;
    }
    return this.frames()
      .filter((frame) => frame.depth > 0)
      .map((frame) => {
        const baselineMs = Math.max(1, frame.durationMs - frame.diffDeltaMs);
        const deltaPct = Number(((frame.diffDeltaMs / baselineMs) * 100).toFixed(1));
        const status: 'regression' | 'improvement' | 'unchanged' =
          frame.diffDeltaMs > 0
            ? 'regression'
            : frame.diffDeltaMs < 0
              ? 'improvement'
              : 'unchanged';
        return {
          id: frame.id,
          functionName: frame.name,
          module: frame.module,
          filePath: frame.filePath,
          relPath: frame.relPath,
          line: frame.line,
          baselineMs,
          currentMs: frame.durationMs,
          deltaMs: frame.diffDeltaMs,
          deltaPct,
          status,
        };
      })
      .sort((a, b) => Math.abs(b.deltaMs) - Math.abs(a.deltaMs));
  });

  // --- Heap Snapshot A/B Delta ---
  readonly heapDeltas = signal<readonly HeapDeltaEntry[]>(
    this.useDemoData ? INITIAL_HEAP_DELTAS : [],
  );
  readonly leakOnlyFilter = signal<boolean>(false);

  readonly filteredHeapDeltas = computed<readonly HeapDeltaEntry[]>(() => {
    const list = this.heapDeltas();
    return this.leakOnlyFilter() ? list.filter((item) => item.leakSuspect) : list;
  });

  readonly leakSuspectCount = computed<number>(
    () => this.heapDeltas().filter((item) => item.leakSuspect).length,
  );

  readonly totalRetainedDeltaKb = computed<number>(() =>
    this.heapDeltas().reduce((sum, item) => sum + item.retainedDeltaKb, 0),
  );

  // --- Advanced Debug (Attach, Disassembly, Hex Memory) ---
  readonly attachProcesses = signal<readonly AttachProcessItem[]>(
    this.useDemoData ? INITIAL_PROCESSES : [],
  );
  readonly processFilterQuery = signal<string>('');
  readonly attachedPid = signal<number | null>(null);

  readonly filteredAttachProcesses = computed<readonly AttachProcessItem[]>(() => {
    const query = this.processFilterQuery().trim().toLowerCase();
    if (!query) {
      return this.attachProcesses();
    }
    return this.attachProcesses().filter(
      (proc) =>
        String(proc.pid).includes(query) ||
        proc.name.toLowerCase().includes(query) ||
        proc.runtime.toLowerCase().includes(query) ||
        proc.commandLine.toLowerCase().includes(query),
    );
  });

  readonly disassemblyLines = signal<readonly DisassemblyLineItem[]>(
    this.useDemoData ? INITIAL_DISASSEMBLY : [],
  );
  readonly memoryRows = signal<readonly HexMemoryRowItem[]>(
    this.useDemoData ? INITIAL_MEMORY_ROWS : [],
  );
  readonly memorySearchQuery = signal<string>('');

  readonly filteredMemoryRows = computed<readonly HexMemoryRowItem[]>(() => {
    const query = this.memorySearchQuery().trim().toLowerCase();
    if (!query) {
      return this.memoryRows();
    }
    return this.memoryRows().filter(
      (row) =>
        row.address.toLowerCase().includes(query) ||
        row.bytes.join(' ').toLowerCase().includes(query) ||
        row.ascii.toLowerCase().includes(query),
    );
  });

  // --- IDE Self-Profiler ---
  readonly startupPhases = signal<readonly IdeStartupPhaseItem[]>(
    this.useDemoData ? INITIAL_STARTUP_PHASES : [],
  );
  readonly ipcLatencyP50Ms = signal<number>(this.useDemoData ? 1.4 : 0);
  readonly ipcLatencyP95Ms = signal<number>(this.useDemoData ? 4.2 : 0);
  readonly ipcLatencyP99Ms = signal<number>(this.useDemoData ? 8.9 : 0);
  readonly editorFrameMs = signal<number>(this.useDemoData ? 6.8 : 0);
  readonly frameBudgetMs = 16;

  readonly totalStartupMs = computed<number>(() =>
    this.startupPhases().reduce((sum, phase) => sum + phase.durationMs, 0),
  );

  /** Hydrates real OS attachable processes, native profiler tools, and live IDE self-telemetry. */
  async hydrateDesktop(): Promise<void> {
    if (!this.backend) {
      return;
    }
    const [selfRes, procsRes, toolsRes] = await Promise.allSettled([
      this.backend.getIdeSelfProfile(),
      this.backend.listAttachableProcesses(),
      this.backend.detectNativeProfilers(),
    ]);
    if (selfRes.status === 'fulfilled') {
      this.applySelfProfileReport(selfRes.value);
    }
    if (procsRes.status === 'fulfilled') {
      this.attachProcesses.set(procsRes.value);
    }
    if (toolsRes.status === 'fulfilled') {
      this.nativeProfilers.set(toolsRes.value);
    }
  }

  async openCpuProfileFile(filePath?: string): Promise<boolean> {
    if (!this.backend) {
      return false;
    }
    const target =
      filePath ??
      (this.backend.pickFile
        ? await this.backend.pickFile('Open CPU Profile (.cpuprofile / .folded)', [
            'cpuprofile',
            'folded',
            'collapsed',
            'json',
          ])
        : null);
    if (!target) {
      return false;
    }
    try {
      const report = await this.backend.loadCpuProfileFile(target);
      this.applyCpuProfileReport(report);
      this.statusMessage.set(
        `Loaded CPU profile ${report.title} (${report.totalSamples} samples).`,
      );
      return true;
    } catch (err) {
      this.statusMessage.set(
        `Failed to load CPU profile: ${err instanceof Error ? err.message : String(err)}`,
      );
      return false;
    }
  }

  async compareCpuProfileFiles(beforePath?: string, afterPath?: string): Promise<boolean> {
    if (!this.backend) {
      return false;
    }
    const before =
      beforePath ??
      (this.backend.pickFile
        ? await this.backend.pickFile('Select Baseline CPU Profile', [
            'cpuprofile',
            'folded',
            'collapsed',
            'json',
          ])
        : null);
    if (!before) {
      return false;
    }
    const after =
      afterPath ??
      (this.backend.pickFile
        ? await this.backend.pickFile('Select Current CPU Profile', [
            'cpuprofile',
            'folded',
            'collapsed',
            'json',
          ])
        : null);
    if (!after) {
      return false;
    }
    this.lastBeforeCpuPath = before;
    this.lastAfterCpuPath = after;
    try {
      const diffs = await this.backend.compareCpuProfileFiles(before, after, this.diffNormalized());
      this.liveDiffRows.set(
        diffs.map((d, idx) => ({
          id: `diff-${idx + 1}`,
          functionName: d.name,
          module: d.filePath?.split('/')[0] ?? 'profile',
          filePath: d.filePath ?? '',
          relPath: d.filePath ?? d.name,
          line: 1,
          baselineMs: Math.round((d.beforeUs / 1000) * 100) / 100,
          currentMs: Math.round((d.afterUs / 1000) * 100) / 100,
          deltaMs: Math.round((d.deltaUs / 1000) * 100) / 100,
          deltaPct: Math.round(d.deltaPct * 10) / 10,
          status: d.deltaPct > 0.1 ? 'regression' : d.deltaPct < -0.1 ? 'improvement' : 'unchanged',
        })),
      );
      this.diffMode.set(true);
      this.statusMessage.set(
        `Computed ${this.diffNormalized() ? 'share-normalized' : 'absolute'} diff (${diffs.length} functions).`,
      );
      return true;
    } catch (err) {
      this.statusMessage.set(
        `CPU profile diff failed: ${err instanceof Error ? err.message : String(err)}`,
      );
      return false;
    }
  }

  async compareHeapSnapshotFiles(beforePath?: string, afterPath?: string): Promise<boolean> {
    if (!this.backend) {
      return false;
    }
    const before =
      beforePath ??
      (this.backend.pickFile
        ? await this.backend.pickFile('Select Baseline Heap Snapshot (.heapsnapshot)', [
            'heapsnapshot',
            'json',
          ])
        : null);
    if (!before) {
      return false;
    }
    const after =
      afterPath ??
      (this.backend.pickFile
        ? await this.backend.pickFile('Select Current Heap Snapshot (.heapsnapshot)', [
            'heapsnapshot',
            'json',
          ])
        : null);
    if (!after) {
      return false;
    }
    try {
      const deltas = await this.backend.compareHeapSnapshotFiles(before, after);
      this.heapDeltas.set(deltas);
      this.statusMessage.set(`Loaded heap snapshot delta (${deltas.length} constructors).`);
      return true;
    } catch (err) {
      this.statusMessage.set(
        `Heap comparison failed: ${err instanceof Error ? err.message : String(err)}`,
      );
      return false;
    }
  }

  async captureLiveV8Cpu(wsUrl = this.v8InspectorUrl(), durationMs = 3_000): Promise<boolean> {
    if (!this.backend || !wsUrl.trim()) {
      return false;
    }
    this.recording.set(true);
    this.statusMessage.set(`Capturing live V8 CPU profile from ${wsUrl} (${durationMs}ms)...`);
    try {
      const report = await this.backend.captureV8CpuProfile(wsUrl.trim(), durationMs);
      this.applyCpuProfileReport(report);
      this.statusMessage.set(`Captured live V8 CPU profile (${report.totalSamples} samples).`);
      return true;
    } catch (err) {
      this.statusMessage.set(
        `V8 CPU capture failed: ${err instanceof Error ? err.message : String(err)}`,
      );
      return false;
    } finally {
      this.recording.set(false);
    }
  }

  async captureLiveV8Heap(wsUrl = this.v8InspectorUrl()): Promise<boolean> {
    if (!this.backend || !wsUrl.trim()) {
      return false;
    }
    this.statusMessage.set(`Capturing live V8 Heap Snapshot from ${wsUrl}...`);
    try {
      const report = await this.backend.captureV8HeapSnapshot(wsUrl.trim());
      this.heapDeltas.set(
        report.constructors.slice(0, 100).map((c, idx) => ({
          id: `heap-live-${idx + 1}`,
          constructorName: c.constructorName,
          category: 'Live V8 Snapshot',
          snapshotACount: 0,
          snapshotBCount: c.objectCount,
          countDelta: c.objectCount,
          shallowSizeKb: Math.round(c.shallowBytes / 1024),
          retainedSizeKb: Math.round(c.retainedBytes / 1024),
          retainedDeltaKb: Math.round(c.retainedBytes / 1024),
          leakSuspect: false,
          filePath: '',
          relPath: 'v8-live.heapsnapshot',
          line: 1,
        })),
      );
      this.statusMessage.set(
        `Captured live V8 heap snapshot (${report.totalNodes} nodes, ${Math.round(report.totalShallowBytes / 1024)} KB shallow).`,
      );
      return true;
    } catch (err) {
      this.statusMessage.set(
        `V8 heap capture failed: ${err instanceof Error ? err.message : String(err)}`,
      );
      return false;
    }
  }

  toggleDiffNormalized(): void {
    this.diffNormalized.update((prev) => !prev);
    if (this.backend && this.lastBeforeCpuPath && this.lastAfterCpuPath) {
      void this.compareCpuProfileFiles(this.lastBeforeCpuPath, this.lastAfterCpuPath);
    }
  }

  private applyCpuProfileReport(report: BackendCpuProfileReport): void {
    const flat = flattenBackendFlameTree(report);
    this.frames.set(flat);
    this.zoomedFrameId.set(null);
    this.zoomStack.set([]);
    this.liveDiffRows.set(null);
    const totalMs = Math.round((report.totalUs / 1000) * 10) / 10;
    this.profileSourceLabel.set(
      `${report.title} (${report.totalSamples.toLocaleString()} samples, ${totalMs} ms)`,
    );
  }

  private applySelfProfileReport(report: BackendIdeSelfProfileReport): void {
    this.startupPhases.set(
      report.startupPhases.map((p, idx) => ({
        id: `ph-live-${idx + 1}`,
        phase: p.phase,
        category: idx === 0 ? 'boot' : 'ui',
        startMs: Math.round(p.startMs * 10) / 10,
        durationMs: Math.round(p.durationMs * 10) / 10,
        budgetMs: Math.round(p.budgetMs * 10) / 10,
        withinBudget: p.withinBudget,
      })),
    );
    this.ipcLatencyP50Ms.set(Math.round(report.overallIpcP50Ms * 10) / 10);
    this.ipcLatencyP95Ms.set(Math.round(report.overallIpcP95Ms * 10) / 10);
    this.ipcLatencyP99Ms.set(Math.round(report.overallIpcP99Ms * 10) / 10);
    this.editorFrameMs.set(Math.round(report.editorFrameBudget.avgFrameMs * 10) / 10);
  }

  // --- Flamegraph Actions ---
  toggleRecording(): void {
    if (this.backend) {
      if (!this.recording()) {
        void this.captureLiveV8Cpu();
      }
      return;
    }
    const next = !this.recording();
    this.recording.set(next);
    if (next) {
      this.statusMessage.set('Profiling CPU & allocations (V8 Inspector + samply bridge)...');
    } else {
      this.profileSourceLabel.set(
        `captured-session.cpuprofile (51,420 samples, ${TOTAL_PROFILE_MS} ms)`,
      );
      this.statusMessage.set('Captured fresh CPU flamegraph & heap snapshot delta.');
    }
  }

  zoomToFrame(frameId: string): void {
    const target = this.frames().find((frame) => frame.id === frameId);
    if (!target) {
      return;
    }
    const current = this.zoomedFrameId();
    if (current && current !== frameId) {
      this.zoomStack.update((stack) => [...stack, current]);
    }
    this.zoomedFrameId.set(frameId);
  }

  zoomOut(): void {
    const stack = this.zoomStack();
    if (stack.length === 0) {
      this.zoomedFrameId.set(null);
      return;
    }
    const parentId = stack[stack.length - 1];
    this.zoomStack.set(stack.slice(0, -1));
    this.zoomedFrameId.set(parentId);
  }

  resetZoom(): void {
    this.zoomedFrameId.set(null);
    this.zoomStack.set([]);
  }

  setSearchQuery(query: string): void {
    this.searchQuery.set(query);
  }

  toggleDiffMode(): void {
    this.diffMode.update((prev) => !prev);
  }

  // --- Heap Actions ---
  toggleLeakOnlyFilter(): void {
    this.leakOnlyFilter.update((prev) => !prev);
  }

  // --- Advanced Debug Actions ---
  setProcessFilterQuery(query: string): void {
    this.processFilterQuery.set(query);
  }

  beginAttach(proc: AttachProcessItem): void {
    this.statusMessage.set(
      `Attaching DAP session to PID ${proc.pid} (${proc.name}${proc.debugPort ? ` :${proc.debugPort}` : ''})...`,
    );
  }

  reportAttachOutcome(pid: number, ok: boolean, message: string): void {
    this.attachedPid.set(ok ? pid : null);
    this.statusMessage.set(message);
  }

  attachToPid(pid: number): AttachProcessItem | null {
    const proc = this.attachProcesses().find((item) => item.pid === pid);
    if (!proc) {
      return null;
    }
    if (this.isDesktopRuntime()) {
      this.beginAttach(proc);
      return proc;
    }
    this.attachedPid.set(proc.pid);
    this.statusMessage.set(
      proc.requiresElevatedPermission
        ? `Attached to PID ${proc.pid} (${proc.name}). Note: native ptrace/code-signing permission may be required on macOS/Linux.`
        : `Attached DAP session to PID ${proc.pid} (${proc.name}${proc.debugPort ? ` :${proc.debugPort}` : ''}).`,
    );
    return proc;
  }

  stepInstruction(): DisassemblyLineItem | null {
    if (this.isDesktopRuntime()) {
      this.statusMessage.set(
        'Instruction stepping requires a paused native DAP debug session with disassembly support.',
      );
      return null;
    }
    const lines = this.disassemblyLines();
    if (lines.length === 0) {
      return null;
    }
    const currentIdx = lines.findIndex((line) => line.isCurrentIp);
    const nextIdx = (currentIdx + 1) % lines.length;
    const updated = lines.map((line, idx) => ({
      ...line,
      isCurrentIp: idx === nextIdx,
    }));
    this.disassemblyLines.set(updated);

    // Highlight simulated changed byte in row 0 on each instruction step.
    this.memoryRows.update((rows) =>
      rows.map((row, idx) => {
        if (idx !== 0) {
          return row;
        }
        const offset = (nextIdx * 3) % row.bytes.length;
        const prevByte = Number.parseInt(row.bytes[offset], 16);
        const nextByte = ((prevByte + 1) & 0xff).toString(16).padStart(2, '0');
        const nextBytes = row.bytes.map((b, i) => (i === offset ? nextByte : b));
        return {
          ...row,
          bytes: nextBytes,
          changedOffsets: [offset],
        };
      }),
    );

    const active = updated[nextIdx];
    this.statusMessage.set(
      `Stepped instruction to ${active.address} (${active.instruction} ${active.operands}).`,
    );
    return active;
  }

  toggleDisassemblyBreakpoint(address: string): void {
    this.disassemblyLines.update((lines) =>
      lines.map((line) =>
        line.address === address ? { ...line, hasBreakpoint: !line.hasBreakpoint } : line,
      ),
    );
  }

  setMemorySearchQuery(query: string): void {
    this.memorySearchQuery.set(query);
  }

  // --- IDE Self-Profiler Actions ---
  refreshSelfDiagnostics(): void {
    if (this.backend) {
      void this.backend
        .getIdeSelfProfile()
        .then((report) => {
          this.applySelfProfileReport(report);
          this.statusMessage.set(
            'Refreshed live IDE startup phases, Tauri IPC percentiles, and frame times.',
          );
        })
        .catch(() => {
          // Retain last known metrics on transient read failure.
        });
      return;
    }
    this.ipcLatencyP50Ms.set(1.2);
    this.ipcLatencyP95Ms.set(3.8);
    this.ipcLatencyP99Ms.set(7.6);
    this.editorFrameMs.set(6.1);
    this.statusMessage.set('Refreshed IDE startup phases, Tauri IPC percentiles, and frame times.');
  }
}
