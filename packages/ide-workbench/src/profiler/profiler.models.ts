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
