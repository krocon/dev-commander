import { InjectionToken } from '@angular/core';
export type ProfilerPanelTab = 'flamegraph' | 'hotspotsHeap' | 'advancedDebug' | 'ideSelfProfiler';

export type AdvancedDebugSubTab = 'attach' | 'disassembly' | 'memory';

export type FlameFrameCategory = 'rust' | 'typescript' | 'angular' | 'dom' | 'runtime';

export interface FlameFrameItem {
  readonly id: string;
  readonly name: string;
  readonly module: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly depth: number;
  readonly startMs: number;
  readonly durationMs: number;
  readonly selfMs: number;
  readonly samples: number;
  readonly totalPct: number;
  readonly selfPct: number;
  readonly category: FlameFrameCategory;
  readonly parentId: string | null;
  readonly diffDeltaMs: number;
}

export interface CallTreeEntry {
  readonly id: string;
  readonly name: string;
  readonly module: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly depth: number;
  readonly totalMs: number;
  readonly selfMs: number;
  readonly totalPct: number;
  readonly selfPct: number;
  readonly samples: number;
}

export interface HotspotEntry {
  readonly id: string;
  readonly functionName: string;
  readonly module: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly selfMs: number;
  readonly selfPct: number;
  readonly totalMs: number;
  readonly totalPct: number;
  readonly samples: number;
}

export interface DiffFlameEntry {
  readonly id: string;
  readonly functionName: string;
  readonly module: string;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
  readonly baselineMs: number;
  readonly currentMs: number;
  readonly deltaMs: number;
  readonly deltaPct: number;
  readonly status: 'regression' | 'improvement' | 'unchanged';
}

export interface HeapDeltaEntry {
  readonly id: string;
  readonly constructorName: string;
  readonly category: string;
  readonly snapshotACount: number;
  readonly snapshotBCount: number;
  readonly countDelta: number;
  readonly shallowSizeKb: number;
  readonly retainedSizeKb: number;
  readonly retainedDeltaKb: number;
  readonly leakSuspect: boolean;
  readonly filePath: string;
  readonly relPath: string;
  readonly line: number;
}

export interface AttachProcessItem {
  readonly pid: number;
  readonly name: string;
  readonly runtime: 'Node' | 'Rust' | 'Deno' | 'Chromium' | 'Python';
  readonly commandLine: string;
  readonly debugPort: number | null;
  readonly cpuPct: number;
  readonly memoryMb: number;
  readonly requiresElevatedPermission: boolean;
}

export interface DisassemblyLineItem {
  readonly address: string;
  readonly opcode: string;
  readonly instruction: string;
  readonly operands: string;
  readonly sourceFile: string;
  readonly relPath: string;
  readonly sourceLine: number;
  readonly symbol?: string;
  readonly isCurrentIp: boolean;
  readonly hasBreakpoint: boolean;
}

export interface HexMemoryRowItem {
  readonly address: string;
  readonly bytes: readonly string[];
  readonly ascii: string;
  readonly changedOffsets: readonly number[];
}

export interface IdeStartupPhaseItem {
  readonly id: string;
  readonly phase: string;
  readonly category: 'boot' | 'config' | 'ui' | 'workspace' | 'index';
  readonly startMs: number;
  readonly durationMs: number;
  readonly budgetMs: number;
  readonly withinBudget: boolean;
}

export interface ProfilerLocationEvent {
  readonly filePath: string;
  readonly line: number;
  readonly column?: number;
  readonly label?: string;
}

export interface BackendFlameNode {
  readonly id: number;
  readonly name: string;
  readonly filePath?: string | null;
  readonly line?: number | null;
  readonly category: string;
  readonly selfUs: number;
  readonly totalUs: number;
  readonly sampleCount: number;
  readonly depth: number;
  readonly startRatio: number;
  readonly widthRatio: number;
  readonly children: readonly BackendFlameNode[];
}

export interface BackendCpuProfileReport {
  readonly sourceKind: string;
  readonly title: string;
  readonly totalUs: number;
  readonly totalSamples: number;
  readonly maxDepth: number;
  readonly frameCount: number;
  readonly root: BackendFlameNode;
}

export interface BackendDiffFlameNode {
  readonly name: string;
  readonly filePath?: string | null;
  readonly beforeUs: number;
  readonly afterUs: number;
  readonly deltaUs: number;
  readonly deltaPct: number;
  readonly beforePct?: number;
  readonly afterPct?: number;
}

export interface BackendHeapSnapshotReport {
  readonly title: string;
  readonly totalNodes: number;
  readonly totalShallowBytes: number;
  readonly totalRetainedBytes: number;
  readonly constructors: readonly {
    readonly constructorName: string;
    readonly shallowBytes: number;
    readonly retainedBytes: number;
    readonly objectCount: number;
  }[];
}

export interface BackendNativeProfilerTool {
  readonly id: string;
  readonly name: string;
  readonly command: string;
  readonly available: boolean;
  readonly resolvedPath?: string | null;
  readonly description: string;
}

export interface BackendIdeSelfProfileReport {
  readonly totalColdStartMs: number;
  readonly startupPhases: readonly {
    readonly phase: string;
    readonly startMs: number;
    readonly durationMs: number;
    readonly budgetMs: number;
    readonly withinBudget: boolean;
  }[];
  readonly overallIpcP50Ms: number;
  readonly overallIpcP95Ms: number;
  readonly overallIpcP99Ms: number;
  readonly editorFrameBudget: {
    readonly avgFrameMs: number;
    readonly p95FrameMs: number;
    readonly budgetMs: number;
  };
}

export interface ProfilerBackendApi {
  loadCpuProfileFile(filePath: string): Promise<BackendCpuProfileReport>;
  compareCpuProfileFiles(
    beforePath: string,
    afterPath: string,
    normalized: boolean,
  ): Promise<readonly BackendDiffFlameNode[]>;
  loadHeapSnapshotFile(filePath: string): Promise<BackendHeapSnapshotReport>;
  compareHeapSnapshotFiles(
    beforePath: string,
    afterPath: string,
  ): Promise<readonly HeapDeltaEntry[]>;
  captureV8CpuProfile(wsUrl: string, durationMs?: number): Promise<BackendCpuProfileReport>;
  captureV8HeapSnapshot(wsUrl: string): Promise<BackendHeapSnapshotReport>;
  detectNativeProfilers(): Promise<readonly BackendNativeProfilerTool[]>;
  listAttachableProcesses(): Promise<readonly AttachProcessItem[]>;
  getIdeSelfProfile(): Promise<BackendIdeSelfProfileReport>;
  recordEditorFrame(frameMs: number): Promise<void>;
  resetIdeSelfProfile(): Promise<BackendIdeSelfProfileReport>;
  pickFile?(title: string, extensions: readonly string[]): Promise<string | null>;
}

export const PROFILER_BACKEND_API = new InjectionToken<ProfilerBackendApi | null>(
  'DC_PROFILER_BACKEND_API',
  {
    providedIn: 'root',
    factory: () => null,
  },
);
