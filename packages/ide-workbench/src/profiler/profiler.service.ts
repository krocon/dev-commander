import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import { DesktopRuntimeService } from '@dev-commander/ui-kit';
import {
  AttachProcessItem,
  CallTreeEntry,
  DiffFlameEntry,
  DisassemblyLineItem,
  FlameFrameCategory,
  FlameFrameItem,
  HeapDeltaEntry,
  HexMemoryRowItem,
  HotspotEntry,
  IdeStartupPhaseItem,
} from './profiler.models';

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

function mapFlameCategory(raw: string): FlameFrameCategory {
  const lower = raw.toLowerCase();
  if (lower === 'app') return 'typescript';
  if (lower === 'framework') return 'angular';
  if (lower === 'native') return 'rust';
  if (lower === 'dom') return 'dom';
  return 'runtime';
}

function flattenBackendFlameTree(report: BackendCpuProfileReport): FlameFrameItem[] {
  const totalMs = Math.max(0.001, report.totalUs / 1000);
  const out: FlameFrameItem[] = [];

  const visit = (node: BackendFlameNode, parentId: string | null): void => {
    const id = `fr-${node.id}`;
    const durationMs = Math.round((node.totalUs / 1000) * 100) / 100;
    const selfMs = Math.round((node.selfUs / 1000) * 100) / 100;
    const startMs = Math.round(node.startRatio * totalMs * 100) / 100;
    const totalPct = Math.round((durationMs / totalMs) * 1000) / 10;
    const selfPct = Math.round((selfMs / totalMs) * 1000) / 10;
    const fp = node.filePath ?? '';
    const rel = fp.replace(/^\/+/, '');
    out.push({
      id,
      name: node.name,
      module: rel.split('/')[0] || node.category,
      filePath: fp,
      relPath: rel || node.name,
      line: node.line ?? 1,
      depth: node.depth,
      startMs,
      durationMs,
      selfMs,
      samples: node.sampleCount,
      totalPct,
      selfPct,
      category: mapFlameCategory(node.category),
      parentId,
      diffDeltaMs: 0,
    });
    for (const child of node.children) {
      visit(child, id);
    }
  };

  visit(report.root, null);
  return out;
}

const TOTAL_PROFILE_MS = 1000;

const INITIAL_FLAME_FRAMES: readonly FlameFrameItem[] = [
  {
    id: 'fr-root',
    name: '(root) dev-commander',
    module: 'runtime',
    filePath: '/workspace/apps/ide/src/main.ts',
    relPath: 'apps/ide/src/main.ts',
    line: 1,
    depth: 0,
    startMs: 0,
    durationMs: 1000,
    selfMs: 18,
    samples: 48200,
    totalPct: 100,
    selfPct: 1.8,
    category: 'runtime',
    parentId: null,
    diffDeltaMs: -14,
  },
  {
    id: 'fr-editor',
    name: 'dc_editor_core::render_viewport',
    module: 'dc-editor-core',
    filePath: '/workspace/crates/dc-editor-core/src/viewport.rs',
    relPath: 'crates/dc-editor-core/src/viewport.rs',
    line: 64,
    depth: 1,
    startMs: 0,
    durationMs: 420,
    selfMs: 48,
    samples: 20244,
    totalPct: 42,
    selfPct: 4.8,
    category: 'rust',
    parentId: 'fr-root',
    diffDeltaMs: -32,
  },
  {
    id: 'fr-rope',
    name: 'ropey::Rope::slice_lines',
    module: 'dc-editor-core',
    filePath: '/workspace/crates/dc-editor-core/src/viewport.rs',
    relPath: 'crates/dc-editor-core/src/viewport.rs',
    line: 88,
    depth: 2,
    startMs: 0,
    durationMs: 165,
    selfMs: 122,
    samples: 7953,
    totalPct: 16.5,
    selfPct: 12.2,
    category: 'rust',
    parentId: 'fr-editor',
    diffDeltaMs: -24,
  },
  {
    id: 'fr-ts-hl',
    name: 'tree_sitter::highlight_range',
    module: 'dc-editor-core',
    filePath: '/workspace/crates/dc-editor-core/src/syntax.rs',
    relPath: 'crates/dc-editor-core/src/syntax.rs',
    line: 142,
    depth: 2,
    startMs: 165,
    durationMs: 207,
    selfMs: 92,
    samples: 9977,
    totalPct: 20.7,
    selfPct: 9.2,
    category: 'rust',
    parentId: 'fr-editor',
    diffDeltaMs: +18,
  },
  {
    id: 'fr-ts-query',
    name: 'QueryCursor::captures',
    module: 'dc-editor-core',
    filePath: '/workspace/crates/dc-editor-core/src/syntax.rs',
    relPath: 'crates/dc-editor-core/src/syntax.rs',
    line: 184,
    depth: 3,
    startMs: 165,
    durationMs: 115,
    selfMs: 115,
    samples: 5543,
    totalPct: 11.5,
    selfPct: 11.5,
    category: 'rust',
    parentId: 'fr-ts-hl',
    diffDeltaMs: +14,
  },
  {
    id: 'fr-angular',
    name: 'Angular::synchronizeSignals',
    module: '@angular/core',
    filePath: '/workspace/apps/ide/src/app/app.ts',
    relPath: 'apps/ide/src/app/app.ts',
    line: 120,
    depth: 1,
    startMs: 420,
    durationMs: 310,
    selfMs: 44,
    samples: 14942,
    totalPct: 31,
    selfPct: 4.4,
    category: 'angular',
    parentId: 'fr-root',
    diffDeltaMs: -12,
  },
  {
    id: 'fr-grid',
    name: 'GuiExpertTable::renderVisibleRows',
    module: '@guiexpert/table',
    filePath: '/workspace/packages/ui-kit/src/components/data-grid.component.ts',
    relPath: 'packages/ui-kit/src/components/data-grid.component.ts',
    line: 32,
    depth: 2,
    startMs: 420,
    durationMs: 174,
    selfMs: 98,
    samples: 8387,
    totalPct: 17.4,
    selfPct: 9.8,
    category: 'dom',
    parentId: 'fr-angular',
    diffDeltaMs: -18,
  },
  {
    id: 'fr-layout',
    name: 'Browser::recalculateStyle',
    module: 'blink-dom',
    filePath: '/workspace/packages/ui-kit/styles/themes.css',
    relPath: 'packages/ui-kit/styles/themes.css',
    line: 24,
    depth: 3,
    startMs: 420,
    durationMs: 76,
    selfMs: 76,
    samples: 3663,
    totalPct: 7.6,
    selfPct: 7.6,
    category: 'dom',
    parentId: 'fr-grid',
    diffDeltaMs: +4,
  },
  {
    id: 'fr-diff-ui',
    name: 'FileCompareComponent::projectHunks',
    module: '@dev-commander/file-compare',
    filePath: '/workspace/packages/file-compare/src/file-compare.component.ts',
    relPath: 'packages/file-compare/src/file-compare.component.ts',
    line: 112,
    depth: 2,
    startMs: 594,
    durationMs: 92,
    selfMs: 92,
    samples: 4434,
    totalPct: 9.2,
    selfPct: 9.2,
    category: 'typescript',
    parentId: 'fr-angular',
    diffDeltaMs: +9,
  },
  {
    id: 'fr-index',
    name: 'dc_index::fts5_symbol_search',
    module: 'dc-index',
    filePath: '/workspace/crates/dc-index/src/lib.rs',
    relPath: 'crates/dc-index/src/lib.rs',
    line: 45,
    depth: 1,
    startMs: 730,
    durationMs: 162,
    selfMs: 64,
    samples: 7808,
    totalPct: 16.2,
    selfPct: 6.4,
    category: 'rust',
    parentId: 'fr-root',
    diffDeltaMs: +22,
  },
  {
    id: 'fr-sqlite',
    name: 'rusqlite::Statement::query_map',
    module: 'dc-index',
    filePath: '/workspace/crates/dc-index/src/lib.rs',
    relPath: 'crates/dc-index/src/lib.rs',
    line: 82,
    depth: 2,
    startMs: 730,
    durationMs: 98,
    selfMs: 98,
    samples: 4724,
    totalPct: 9.8,
    selfPct: 9.8,
    category: 'rust',
    parentId: 'fr-index',
    diffDeltaMs: +16,
  },
  {
    id: 'fr-git',
    name: 'dc_git::compute_commit_graph',
    module: 'dc-git',
    filePath: '/workspace/crates/dc-git/src/lib.rs',
    relPath: 'crates/dc-git/src/lib.rs',
    line: 116,
    depth: 1,
    startMs: 892,
    durationMs: 108,
    selfMs: 108,
    samples: 5206,
    totalPct: 10.8,
    selfPct: 10.8,
    category: 'rust',
    parentId: 'fr-root',
    diffDeltaMs: -8,
  },
];

const INITIAL_HEAP_DELTAS: readonly HeapDeltaEntry[] = [
  {
    id: 'heap-1',
    constructorName: 'DetachedHTMLElement',
    category: 'DOM / View',
    snapshotACount: 14,
    snapshotBCount: 162,
    countDelta: 148,
    shallowSizeKb: 248,
    retainedSizeKb: 3_840,
    retainedDeltaKb: 3_120,
    leakSuspect: true,
    filePath: '/workspace/packages/ide-workbench/src/web-studio/web-studio-panel.component.ts',
    relPath: 'packages/ide-workbench/src/web-studio/web-studio-panel.component.ts',
    line: 120,
  },
  {
    id: 'heap-2',
    constructorName: 'RopeChunkBuffer',
    category: 'Editor Buffer',
    snapshotACount: 420,
    snapshotBCount: 446,
    countDelta: 26,
    shallowSizeKb: 1_920,
    retainedSizeKb: 6_420,
    retainedDeltaKb: 280,
    leakSuspect: false,
    filePath: '/workspace/crates/dc-editor-core/src/viewport.rs',
    relPath: 'crates/dc-editor-core/src/viewport.rs',
    line: 64,
  },
  {
    id: 'heap-3',
    constructorName: 'UnclosedChannelSubscription',
    category: 'IPC Stream',
    snapshotACount: 4,
    snapshotBCount: 38,
    countDelta: 34,
    shallowSizeKb: 96,
    retainedSizeKb: 1_460,
    retainedDeltaKb: 1_240,
    leakSuspect: true,
    filePath: '/workspace/packages/ide-workbench/src/debug/debug.service.ts',
    relPath: 'packages/ide-workbench/src/debug/debug.service.ts',
    line: 84,
  },
  {
    id: 'heap-4',
    constructorName: 'AstSyntaxNodeCache',
    category: 'Tree-sitter',
    snapshotACount: 2_800,
    snapshotBCount: 2_610,
    countDelta: -190,
    shallowSizeKb: 840,
    retainedSizeKb: 2_190,
    retainedDeltaKb: -340,
    leakSuspect: false,
    filePath: '/workspace/crates/dc-editor-core/src/syntax.rs',
    relPath: 'crates/dc-editor-core/src/syntax.rs',
    line: 142,
  },
  {
    id: 'heap-5',
    constructorName: 'SignalEffectClosure',
    category: 'Angular Signals',
    snapshotACount: 180,
    snapshotBCount: 192,
    countDelta: 12,
    shallowSizeKb: 64,
    retainedSizeKb: 310,
    retainedDeltaKb: 28,
    leakSuspect: false,
    filePath: '/workspace/packages/ui-kit/src/theme.service.ts',
    relPath: 'packages/ui-kit/src/theme.service.ts',
    line: 120,
  },
];

const INITIAL_PROCESSES: readonly AttachProcessItem[] = [
  {
    pid: 41280,
    name: 'node (ng serve)',
    runtime: 'Node',
    commandLine: 'node --inspect=9229 ./node_modules/@angular/cli/bin/ng serve --port 1460',
    debugPort: 9229,
    cpuPct: 8.4,
    memoryMb: 412,
    requiresElevatedPermission: false,
  },
  {
    pid: 41312,
    name: 'dev-commander-ide',
    runtime: 'Rust',
    commandLine: './target/debug/dev-commander-ide --workspace /Users/dev/dev-commander',
    debugPort: 45100,
    cpuPct: 4.2,
    memoryMb: 196,
    requiresElevatedPermission: true,
  },
  {
    pid: 41490,
    name: 'vitest-worker',
    runtime: 'Node',
    commandLine: 'node --inspect-brk=9230 ./node_modules/vitest/vitest.mjs --run',
    debugPort: 9230,
    cpuPct: 16.5,
    memoryMb: 328,
    requiresElevatedPermission: false,
  },
  {
    pid: 41604,
    name: 'deno-edge-api',
    runtime: 'Deno',
    commandLine: 'deno run --inspect=9231 --allow-net server.ts',
    debugPort: 9231,
    cpuPct: 2.1,
    memoryMb: 84,
    requiresElevatedPermission: false,
  },
  {
    pid: 41720,
    name: 'chromium-preview',
    runtime: 'Chromium',
    commandLine: 'chromium --remote-debugging-port=9222 http://localhost:1460',
    debugPort: 9222,
    cpuPct: 6.8,
    memoryMb: 510,
    requiresElevatedPermission: false,
  },
];

const INITIAL_DISASSEMBLY: readonly DisassemblyLineItem[] = [
  {
    address: '0x000010004a20',
    opcode: '55',
    instruction: 'push',
    operands: 'rbp',
    sourceFile: '/workspace/crates/dc-editor-core/src/viewport.rs',
    relPath: 'crates/dc-editor-core/src/viewport.rs',
    sourceLine: 64,
    symbol: 'dc_editor_core::render_viewport',
    isCurrentIp: false,
    hasBreakpoint: false,
  },
  {
    address: '0x000010004a21',
    opcode: '48 89 e5',
    instruction: 'mov',
    operands: 'rbp, rsp',
    sourceFile: '/workspace/crates/dc-editor-core/src/viewport.rs',
    relPath: 'crates/dc-editor-core/src/viewport.rs',
    sourceLine: 65,
    isCurrentIp: true,
    hasBreakpoint: true,
  },
  {
    address: '0x000010004a24',
    opcode: '48 8b 47 10',
    instruction: 'mov',
    operands: 'rax, qword ptr [rdi + 0x10]',
    sourceFile: '/workspace/crates/dc-editor-core/src/viewport.rs',
    relPath: 'crates/dc-editor-core/src/viewport.rs',
    sourceLine: 68,
    isCurrentIp: false,
    hasBreakpoint: false,
  },
  {
    address: '0x000010004a28',
    opcode: '48 01 f0',
    instruction: 'add',
    operands: 'rax, rsi',
    sourceFile: '/workspace/crates/dc-editor-core/src/viewport.rs',
    relPath: 'crates/dc-editor-core/src/viewport.rs',
    sourceLine: 70,
    isCurrentIp: false,
    hasBreakpoint: false,
  },
  {
    address: '0x000010004a2b',
    opcode: 'e8 c0 08 00 00',
    instruction: 'call',
    operands: 'ropey::Rope::slice_lines',
    sourceFile: '/workspace/crates/dc-editor-core/src/viewport.rs',
    relPath: 'crates/dc-editor-core/src/viewport.rs',
    sourceLine: 88,
    isCurrentIp: false,
    hasBreakpoint: false,
  },
  {
    address: '0x000010004a30',
    opcode: '5d c3',
    instruction: 'pop / ret',
    operands: 'rbp',
    sourceFile: '/workspace/crates/dc-editor-core/src/viewport.rs',
    relPath: 'crates/dc-editor-core/src/viewport.rs',
    sourceLine: 95,
    isCurrentIp: false,
    hasBreakpoint: false,
  },
];

const INITIAL_MEMORY_ROWS: readonly HexMemoryRowItem[] = [
  {
    address: '0x7ffee0400000',
    bytes: [
      '44',
      '43',
      '5f',
      '52',
      '4f',
      '50',
      '45',
      '00',
      '00',
      '00',
      '10',
      '00',
      '2a',
      '00',
      '00',
      '00',
    ],
    ascii: 'DC_ROPE.....*...',
    changedOffsets: [12],
  },
  {
    address: '0x7ffee0400010',
    bytes: [
      '76',
      '69',
      '65',
      '77',
      '70',
      '6f',
      '72',
      '74',
      '5f',
      '66',
      '72',
      '61',
      '6d',
      '65',
      '00',
      '01',
    ],
    ascii: 'viewport_frame..',
    changedOffsets: [15],
  },
  {
    address: '0x7ffee0400020',
    bytes: [
      '00',
      '04',
      '00',
      '00',
      '80',
      '02',
      '00',
      '00',
      'ff',
      'fe',
      '01',
      '02',
      '03',
      '04',
      '05',
      '06',
    ],
    ascii: '................',
    changedOffsets: [],
  },
  {
    address: '0x7ffee0400030',
    bytes: [
      '61',
      '6e',
      '67',
      '75',
      '6c',
      '61',
      '72',
      '32',
      '32',
      '5f',
      '7a',
      '6f',
      '6e',
      '65',
      '00',
      '00',
    ],
    ascii: 'angular22_zone..',
    changedOffsets: [],
  },
];

const INITIAL_STARTUP_PHASES: readonly IdeStartupPhaseItem[] = [
  {
    id: 'ph-tauri',
    phase: 'Tauri 2 Native Boot',
    category: 'boot',
    startMs: 0,
    durationMs: 118,
    budgetMs: 180,
    withinBudget: true,
  },
  {
    id: 'ph-config',
    phase: 'Settings & Keymap Load',
    category: 'config',
    startMs: 118,
    durationMs: 34,
    budgetMs: 60,
    withinBudget: true,
  },
  {
    id: 'ph-theme',
    phase: 'Theme Tokens & Icon Registry Init',
    category: 'ui',
    startMs: 152,
    durationMs: 28,
    budgetMs: 50,
    withinBudget: true,
  },
  {
    id: 'ph-workspace',
    phase: 'Workspace Restore & Git Status',
    category: 'workspace',
    startMs: 180,
    durationMs: 164,
    budgetMs: 200,
    withinBudget: true,
  },
  {
    id: 'ph-index',
    phase: 'FTS5 & Tree-sitter Index Warmup',
    category: 'index',
    startMs: 344,
    durationMs: 218,
    budgetMs: 250,
    withinBudget: true,
  },
  {
    id: 'ph-frame',
    phase: 'Super-Editor First Paint Frame',
    category: 'ui',
    startMs: 562,
    durationMs: 12,
    budgetMs: 16,
    withinBudget: true,
  },
];

@Injectable({ providedIn: 'root' })
export class ProfilerService {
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
