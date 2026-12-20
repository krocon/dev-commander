import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import { Injectable, computed, inject, signal } from '@angular/core';
import {
  ArchCouplingRow,
  ArchCycleRow,
  ArchEgoHops,
  ArchGraphEdgeItem,
  ArchGraphNodeItem,
  ArchImpactRow,
  ArchLayoutKind,
  ArchLevel,
  ArchSidebarTab,
  ArchViolationRow,
  ARCHITECTURE_BACKEND_API,
  BackendArchGraphReport,
} from './architecture.models';
import {
  EMPTY_LEVEL_SEED,
  LEVEL_SEEDS,
  LevelSeedData,
  escapeXml,
  mapBackendEdgeKind,
  mapBackendNodeKind,
  sanitizeMermaidId,
} from './architecture-graph.fixtures';

@Injectable({ providedIn: 'root' })
export class ArchitectureGraphService {
  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('architecture', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }

  private readonly backend = inject(ARCHITECTURE_BACKEND_API, { optional: true });
  private readonly liveLevelSeeds = signal<Partial<Record<ArchLevel, LevelSeedData>>>({});
  private readonly liveLevelCycles = signal<Partial<Record<ArchLevel, readonly ArchCycleRow[]>>>(
    {},
  );
  private readonly liveLevelViolations = signal<
    Partial<Record<ArchLevel, readonly ArchViolationRow[]>>
  >({});
  private readonly lastRawReports = new Map<ArchLevel, BackendArchGraphReport>();

  readonly isDesktopBacked = this.backend !== null;
  readonly workspaceRoot = signal<string>('');
  readonly loading = signal<boolean>(false);
  readonly hasLiveGraph = signal<boolean>(false);

  readonly level = signal<ArchLevel>('workspace');
  readonly layout = signal<ArchLayoutKind>('layered');
  readonly sidebarTab = signal<ArchSidebarTab>('cycles');
  readonly onlyCycles = signal<boolean>(false);
  readonly onlyViolations = signal<boolean>(false);
  readonly hideTests = signal<boolean>(false);
  readonly searchQuery = signal<string>('');
  readonly selectedNodeId = signal<string | null>(this.backend ? null : 'packages/ide-workbench');
  readonly selectedEdgeId = signal<string | null>(null);
  readonly egoHops = signal<ArchEgoHops>(2);
  readonly statusMessage = signal<string | null>(null);

  private readonly seedData = computed<LevelSeedData>(() => {
    const active = this.level();
    if (this.backend) {
      return this.liveLevelSeeds()[active] ?? EMPTY_LEVEL_SEED;
    }
    return LEVEL_SEEDS[active];
  });

  readonly allEdges = computed<readonly ArchGraphEdgeItem[]>(() =>
    this.seedData().edges.map((e) => ({
      id: e.id,
      source: e.source,
      target: e.target,
      label: e.label,
      importFile: e.importFile,
      importLine: e.importLine,
      isCycle: e.isCycle === true,
      isViolation: e.isViolation === true,
      kind: e.kind,
    })),
  );

  readonly allNodes = computed<readonly ArchGraphNodeItem[]>(() => {
    const seeds = this.seedData().nodes;
    const edges = this.allEdges();
    const fanIn = new Map<string, number>();
    const fanOut = new Map<string, number>();

    for (const e of edges) {
      fanOut.set(e.source, (fanOut.get(e.source) ?? 0) + 1);
      fanIn.set(e.target, (fanIn.get(e.target) ?? 0) + 1);
    }

    return seeds.map((n) => {
      const ca = fanIn.get(n.id) ?? 0;
      const ce = fanOut.get(n.id) ?? 0;
      const instability = ca + ce > 0 ? Math.round((ce / (ca + ce)) * 100) / 100 : 0;
      return {
        id: n.id,
        label: n.label,
        kind: n.kind,
        group: n.group,
        filePath: n.filePath,
        lineNumber: n.lineNumber,
        layer: n.layer,
        fanIn: ca,
        fanOut: ce,
        instability,
        isTest: n.isTest === true,
        hasVulnerability: n.hasVulnerability === true,
        x: 0,
        y: 0,
      };
    });
  });

  readonly visibleEdges = computed<readonly ArchGraphEdgeItem[]>(() => {
    const hideTests = this.hideTests();
    const onlyCycles = this.onlyCycles();
    const onlyViolations = this.onlyViolations();
    const testNodeIds = new Set(
      this.allNodes()
        .filter((n) => n.isTest)
        .map((n) => n.id),
    );

    return this.allEdges().filter((e) => {
      if (hideTests && (testNodeIds.has(e.source) || testNodeIds.has(e.target))) {
        return false;
      }
      if (onlyCycles && !e.isCycle) {
        return false;
      }
      if (onlyViolations && !e.isViolation) {
        return false;
      }
      return true;
    });
  });

  readonly visibleNodes = computed<readonly ArchGraphNodeItem[]>(() => {
    const query = this.searchQuery().trim().toLowerCase();
    const hideTests = this.hideTests();
    const onlyCycles = this.onlyCycles();
    const onlyViolations = this.onlyViolations();
    const layoutKind = this.layout();
    const hops = this.egoHops();
    const activeEdgeList = this.visibleEdges();

    const edgeNodeIds = new Set<string>();
    for (const e of activeEdgeList) {
      edgeNodeIds.add(e.source);
      edgeNodeIds.add(e.target);
    }

    let nodes = this.allNodes().filter((n) => {
      if (hideTests && n.isTest) {
        return false;
      }
      if ((onlyCycles || onlyViolations) && !edgeNodeIds.has(n.id)) {
        return false;
      }
      if (query && !n.label.toLowerCase().includes(query) && !n.id.toLowerCase().includes(query)) {
        return false;
      }
      return true;
    });

    const centerId = this.selectedNodeId() ?? nodes[0]?.id ?? null;
    if (layoutKind === 'radial' && centerId) {
      const withinHops = this.computeUndirectedHops(centerId, activeEdgeList, hops);
      nodes = nodes.filter((n) => withinHops.has(n.id));
    }

    return this.assignCoordinates(nodes, layoutKind, centerId, activeEdgeList);
  });

  readonly selectedNode = computed<ArchGraphNodeItem | null>(() => {
    const id = this.selectedNodeId();
    return this.visibleNodes().find((n) => n.id === id) ?? this.visibleNodes()[0] ?? null;
  });

  readonly selectedEdge = computed<ArchGraphEdgeItem | null>(() => {
    const id = this.selectedEdgeId();
    return this.visibleEdges().find((e) => e.id === id) ?? null;
  });

  readonly cycles = computed<readonly ArchCycleRow[]>(() => {
    if (this.backend) {
      const live = this.liveLevelCycles()[this.level()];
      if (live) {
        return live;
      }
    }
    const cycleEdges = this.allEdges().filter((e) => e.isCycle);
    if (cycleEdges.length === 0) {
      return [];
    }
    const orderedIds: string[] = [];
    const seen = new Set<string>();
    for (const e of cycleEdges) {
      if (!seen.has(e.source)) {
        seen.add(e.source);
        orderedIds.push(e.source);
      }
      if (!seen.has(e.target)) {
        seen.add(e.target);
        orderedIds.push(e.target);
      }
    }
    const pathText = orderedIds.length > 0 ? `${orderedIds.join(' -> ')} -> ${orderedIds[0]}` : '';
    return [
      {
        id: `cycle-${this.level()}-1`,
        length: orderedIds.length,
        path: pathText,
        nodeIds: orderedIds,
        severity: orderedIds.length >= 3 ? 'error' : 'warning',
      },
    ];
  });

  readonly violations = computed<readonly ArchViolationRow[]>(() => {
    if (this.backend) {
      const live = this.liveLevelViolations()[this.level()];
      if (live) {
        return live;
      }
    }
    return this.seedData()
      .edges.filter((e) => e.isViolation === true)
      .map((e) => ({
        id: `viol-${e.id}`,
        ruleId: e.violationRule ?? 'arch-boundary-rule',
        source: e.source,
        target: e.target,
        message: e.violationMessage ?? `Forbidden dependency ${e.source} -> ${e.target}`,
        filePath: e.importFile,
        lineNumber: e.importLine,
      }));
  });

  readonly couplingMetrics = computed<readonly ArchCouplingRow[]>(() =>
    this.allNodes()
      .map((n) => {
        const total = n.fanIn + n.fanOut;
        const hubStatus: ArchCouplingRow['hubStatus'] =
          total >= 5
            ? 'Hub'
            : n.instability <= 0.25
              ? 'Stable'
              : n.instability >= 0.75
                ? 'Unstable'
                : 'Balanced';
        return {
          nodeId: n.id,
          label: n.label,
          group: n.group,
          fanIn: n.fanIn,
          fanOut: n.fanOut,
          instability: n.instability,
          depth: n.layer,
          hubStatus,
        };
      })
      .sort((a, b) => b.fanIn + b.fanOut - (a.fanIn + a.fanOut) || a.label.localeCompare(b.label)),
  );

  readonly impactRows = computed<readonly ArchImpactRow[]>(() => {
    const target = this.selectedNode();
    if (!target) {
      return [];
    }
    const maxHops = this.egoHops();
    const reverseAdj = new Map<string, string[]>();
    for (const e of this.allEdges()) {
      const list = reverseAdj.get(e.target) ?? [];
      list.push(e.source);
      reverseAdj.set(e.target, list);
    }

    const nodeById = new Map<string, ArchGraphNodeItem>();
    for (const n of this.allNodes()) {
      nodeById.set(n.id, n);
    }

    const visited = new Map<string, number>();
    const queue: { readonly id: string; readonly depth: number }[] = [{ id: target.id, depth: 0 }];
    visited.set(target.id, 0);

    const rows: ArchImpactRow[] = [];
    while (queue.length > 0) {
      const current = queue.shift();
      if (!current || current.depth >= maxHops) {
        continue;
      }
      const dependents = reverseAdj.get(current.id) ?? [];
      for (const depId of dependents) {
        if (visited.has(depId)) {
          continue;
        }
        const nextDepth = current.depth + 1;
        visited.set(depId, nextDepth);
        queue.push({ id: depId, depth: nextDepth });
        const depNode = nodeById.get(depId);
        if (depNode) {
          rows.push({
            nodeId: depNode.id,
            label: depNode.label,
            filePath: depNode.filePath,
            lineNumber: depNode.lineNumber,
            hops: nextDepth,
            impactKind: depNode.isTest ? 'affectedTest' : nextDepth === 1 ? 'direct' : 'transitive',
            isTest: depNode.isTest,
          });
        }
      }
    }

    return rows.sort((a, b) => a.hops - b.hops || a.label.localeCompare(b.label));
  });

  readonly affectedTestFiles = computed<readonly string[]>(() => {
    const testFiles = this.impactRows()
      .filter((r) => r.isTest)
      .map((r) => r.filePath);
    if (testFiles.length > 0) {
      return testFiles;
    }
    const target = this.selectedNode();
    return target ? [target.filePath] : [];
  });

  resetWorkspace(): void {
    this.workspaceRoot.set('');
    this.lastRawReports.clear();
    this.selectedEdgeId.set(null);
    this.statusMessage.set(null);
    if (this.backend) {
      this.liveLevelSeeds.set({});
      this.liveLevelCycles.set({});
      this.liveLevelViolations.set({});
      this.selectedNodeId.set(null);
      this.hasLiveGraph.set(false);
      this.loading.set(false);
    }
  }

  /** Extracts the live Rust dependency graph for `workspaceRoot` and active/specified level. */
  async hydrateWorkspace(workspaceRoot: string, targetLevel?: ArchLevel): Promise<void> {
    const clean = workspaceRoot.trim();
    if (!clean) {
      return;
    }
    const levelToLoad = targetLevel ?? this.level();
    if (clean !== this.workspaceRoot()) {
      this.lastRawReports.clear();
      this.liveLevelSeeds.set({});
      this.liveLevelCycles.set({});
      this.liveLevelViolations.set({});
      this.selectedNodeId.set(null);
      this.selectedEdgeId.set(null);
      this.hasLiveGraph.set(false);
    }
    this.workspaceRoot.set(clean);
    if (targetLevel) {
      this.level.set(targetLevel);
    }
    const backend = this.backend;
    if (!backend) {
      return;
    }

    this.loading.set(true);
    try {
      const [report, rulesCheck] = await Promise.all([
        backend.extractGraph(clean, levelToLoad),
        backend.checkRules(clean, levelToLoad).catch(() => null),
      ]);
      if (this.workspaceRoot() !== clean) {
        return;
      }
      this.lastRawReports.set(levelToLoad, report);
      const allViolations = rulesCheck?.violations ?? report.violations;
      const violationKeys = new Set(allViolations.map((v) => `${v.source}=>${v.target}`));
      const violationByKey = new Map(allViolations.map((v) => [`${v.source}=>${v.target}`, v]));

      const seed: LevelSeedData = {
        nodes: report.nodes.map((n) => {
          const fp = n.filePath ?? n.id;
          const isTest =
            /(\.spec\.|\.test\.|__tests__|\/tests\/)/i.test(fp) ||
            n.group.toLowerCase() === 'tests';
          return {
            id: n.id,
            label: n.label,
            kind: mapBackendNodeKind(n.kind),
            group: n.group || 'workspace',
            filePath: fp,
            lineNumber: n.line ?? 1,
            layer: n.layer,
            isTest,
            hasVulnerability: n.metadata?.['vulnerable'] === 'true',
          };
        }),
        edges: report.edges.map((e) => {
          const key = `${e.source}=>${e.target}`;
          const viol = violationByKey.get(key);
          return {
            id: e.id,
            source: e.source,
            target: e.target,
            label: e.label ?? e.kind,
            importFile: e.sourceFile ?? e.source,
            importLine: e.line ?? 1,
            isCycle: e.inCycle,
            isViolation: e.isViolation || violationKeys.has(key),
            violationRule: viol?.ruleId,
            violationMessage: viol?.message,
            kind: mapBackendEdgeKind(e.kind),
          };
        }),
      };

      this.liveLevelSeeds.update((prev) => ({ ...prev, [levelToLoad]: seed }));
      this.liveLevelCycles.update((prev) => ({
        ...prev,
        [levelToLoad]: report.cycles.map((c) => ({
          id: c.id,
          length: c.length,
          path: c.path.join(' -> '),
          nodeIds: c.nodes,
          severity: c.length >= 3 ? 'error' : 'warning',
        })),
      }));
      this.liveLevelViolations.update((prev) => ({
        ...prev,
        [levelToLoad]: allViolations.map((v, idx) => ({
          id: `viol-${levelToLoad}-${idx + 1}`,
          ruleId: v.ruleId,
          source: v.source,
          target: v.target,
          message: v.message,
          filePath: v.sourceFile ?? v.source,
          lineNumber: v.line ?? 1,
        })),
      }));
      this.hasLiveGraph.set(true);
      this.selectedNodeId.set(seed.nodes[0]?.id ?? null);
      this.selectedEdgeId.set(null);
      this.statusMessage.set(
        `Loaded ${seed.nodes.length} nodes and ${seed.edges.length} edges (${levelToLoad}).`,
      );
    } catch (err) {
      this.statusMessage.set(
        `Architecture graph extraction failed: ${err instanceof Error ? err.message : String(err)}`,
      );
    } finally {
      this.loading.set(false);
    }
  }

  async exportFromBackend(format: 'mermaid' | 'svg'): Promise<string> {
    const raw = this.lastRawReports.get(this.level());
    if (this.backend && raw) {
      return this.backend.exportGraph(raw, format);
    }
    return format === 'svg' ? this.exportSvg() : this.exportMermaid();
  }

  setLevel(level: ArchLevel): void {
    this.level.set(level);
    if (this.backend) {
      const cached = this.liveLevelSeeds()[level];
      this.selectedNodeId.set(cached?.nodes[0]?.id ?? null);
      this.selectedEdgeId.set(null);
      const ws = this.workspaceRoot();
      if (ws && !cached) {
        void this.hydrateWorkspace(ws, level);
      }
      return;
    }
    const first = LEVEL_SEEDS[level].nodes[0]?.id ?? null;
    this.selectedNodeId.set(first);
    this.selectedEdgeId.set(null);
  }

  setLayout(layout: ArchLayoutKind): void {
    this.layout.set(layout);
  }

  setSidebarTab(tab: ArchSidebarTab): void {
    this.sidebarTab.set(tab);
  }

  setEgoHops(hops: ArchEgoHops): void {
    this.egoHops.set(hops);
  }

  toggleOnlyCycles(): void {
    this.onlyCycles.update((v) => !v);
  }

  toggleOnlyViolations(): void {
    this.onlyViolations.update((v) => !v);
  }

  toggleHideTests(): void {
    this.hideTests.update((v) => !v);
  }

  setSearchQuery(query: string): void {
    this.searchQuery.set(query);
  }

  selectNode(nodeId: string | null): void {
    this.selectedNodeId.set(nodeId);
    this.selectedEdgeId.set(null);
  }

  selectEdge(edgeId: string | null): void {
    this.selectedEdgeId.set(edgeId);
  }

  focusCycle(cycleId: string): void {
    const found = this.cycles().find((c) => c.id === cycleId);
    if (!found) {
      return;
    }
    this.onlyCycles.set(true);
    if (found.nodeIds[0]) {
      this.selectedNodeId.set(found.nodeIds[0]);
    }
    this.statusMessage.set(`Focused circular dependency: ${found.path}`);
  }

  exportMermaid(): string {
    const nodes = this.visibleNodes();
    const edges = this.visibleEdges();
    const visibleIds = new Set(nodes.map((n) => n.id));
    const lines: string[] = [];

    if (this.level() === 'typeComponent') {
      lines.push('classDiagram');
      for (const n of nodes) {
        lines.push(`  class ${sanitizeMermaidId(n.id)}`);
      }
      for (const e of edges) {
        if (!visibleIds.has(e.source) || !visibleIds.has(e.target)) {
          continue;
        }
        lines.push(
          `  ${sanitizeMermaidId(e.source)} --> ${sanitizeMermaidId(e.target)} : ${e.label}`,
        );
      }
      return lines.join('\n');
    }

    lines.push('flowchart LR');
    for (const n of nodes) {
      lines.push(`  ${sanitizeMermaidId(n.id)}["${n.label}"]`);
    }
    for (const e of edges) {
      if (!visibleIds.has(e.source) || !visibleIds.has(e.target)) {
        continue;
      }
      const s = sanitizeMermaidId(e.source);
      const t = sanitizeMermaidId(e.target);
      if (e.isViolation) {
        lines.push(`  ${s} == "violation: ${e.label}" ==> ${t}`);
      } else if (e.isCycle) {
        lines.push(`  ${s} -. "cycle" .-> ${t}`);
      } else {
        lines.push(`  ${s} --> ${t}`);
      }
    }
    return lines.join('\n');
  }

  exportSvg(): string {
    const nodes = this.visibleNodes();
    const edges = this.visibleEdges();
    const nodeMap = new Map<string, ArchGraphNodeItem>();
    for (const n of nodes) {
      nodeMap.set(n.id, n);
    }

    const xs = nodes.map((n) => n.x);
    const ys = nodes.map((n) => n.y);
    const minX = xs.length > 0 ? Math.min(...xs) - 110 : 0;
    const maxX = xs.length > 0 ? Math.max(...xs) + 110 : 640;
    const minY = ys.length > 0 ? Math.min(...ys) - 60 : 0;
    const maxY = ys.length > 0 ? Math.max(...ys) + 60 : 360;
    const width = Math.max(320, Math.round(maxX - minX));
    const height = Math.max(220, Math.round(maxY - minY));

    const edgeSvg = edges
      .map((e) => {
        const src = nodeMap.get(e.source);
        const dst = nodeMap.get(e.target);
        if (!src || !dst) {
          return '';
        }
        const stroke = e.isViolation
          ? 'var(--dc-danger, crimson)'
          : e.isCycle
            ? 'var(--dc-warning, darkorange)'
            : 'var(--dc-border, gray)';
        const dash = e.isViolation ? '3 3' : e.isCycle ? '7 4' : '';
        const dashAttr = dash ? ` stroke-dasharray="${dash}"` : '';
        return `<line x1="${src.x}" y1="${src.y}" x2="${dst.x}" y2="${dst.y}" stroke="${stroke}" stroke-width="${e.isViolation || e.isCycle ? 2.2 : 1.4}"${dashAttr} marker-end="url(#dc-arrow)" />`;
      })
      .filter(Boolean)
      .join('\n  ');

    const nodeSvg = nodes
      .map((n) => {
        const border = n.hasVulnerability
          ? 'var(--dc-danger, crimson)'
          : 'var(--dc-accent, steelblue)';
        return [
          `<g transform="translate(${n.x - 68}, ${n.y - 18})">`,
          `<rect width="136" height="36" rx="7" fill="var(--dc-bg-surface, Canvas)" stroke="${border}" stroke-width="1.5" />`,
          `<text x="68" y="22" text-anchor="middle" font-family="sans-serif" font-size="11" fill="var(--dc-text, CanvasText)">${escapeXml(n.label)}</text>`,
          '</g>',
        ].join('');
      })
      .join('\n  ');

    return [
      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${Math.round(minX)} ${Math.round(minY)} ${width} ${height}" role="img" aria-label="Architecture Dependency Graph">`,
      '  <defs>',
      '    <marker id="dc-arrow" viewBox="0 0 10 10" refX="10" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">',
      '      <path d="M 0 0 L 10 5 L 0 10 z" fill="var(--dc-text-muted, gray)" />',
      '    </marker>',
      '  </defs>',
      `  ${edgeSvg}`,
      `  ${nodeSvg}`,
      '</svg>',
    ].join('\n');
  }

  private computeUndirectedHops(
    centerId: string,
    edges: readonly ArchGraphEdgeItem[],
    maxHops: number,
  ): ReadonlySet<string> {
    const adj = new Map<string, string[]>();
    for (const e of edges) {
      const a = adj.get(e.source) ?? [];
      a.push(e.target);
      adj.set(e.source, a);
      const b = adj.get(e.target) ?? [];
      b.push(e.source);
      adj.set(e.target, b);
    }
    const visited = new Set<string>([centerId]);
    const queue: { readonly id: string; readonly depth: number }[] = [{ id: centerId, depth: 0 }];
    while (queue.length > 0) {
      const cur = queue.shift();
      if (!cur || cur.depth >= maxHops) {
        continue;
      }
      for (const next of adj.get(cur.id) ?? []) {
        if (!visited.has(next)) {
          visited.add(next);
          queue.push({ id: next, depth: cur.depth + 1 });
        }
      }
    }
    return visited;
  }

  private assignCoordinates(
    nodes: readonly ArchGraphNodeItem[],
    layout: ArchLayoutKind,
    centerId: string | null,
    edges: readonly ArchGraphEdgeItem[],
  ): readonly ArchGraphNodeItem[] {
    if (nodes.length === 0) {
      return [];
    }

    if (layout === 'radial' && centerId) {
      const depthMap = new Map<string, number>([[centerId, 0]]);
      const adj = new Map<string, string[]>();
      for (const e of edges) {
        const a = adj.get(e.source) ?? [];
        a.push(e.target);
        adj.set(e.source, a);
        const b = adj.get(e.target) ?? [];
        b.push(e.source);
        adj.set(e.target, b);
      }
      const queue = [centerId];
      while (queue.length > 0) {
        const cur = queue.shift();
        if (!cur) continue;
        const d = depthMap.get(cur) ?? 0;
        for (const nb of adj.get(cur) ?? []) {
          if (!depthMap.has(nb)) {
            depthMap.set(nb, d + 1);
            queue.push(nb);
          }
        }
      }
      const rings = new Map<number, ArchGraphNodeItem[]>();
      for (const n of nodes) {
        const ring = depthMap.get(n.id) ?? 1;
        const bucket = rings.get(ring) ?? [];
        bucket.push(n);
        rings.set(ring, bucket);
      }
      const positioned: ArchGraphNodeItem[] = [];
      for (const [ring, items] of rings.entries()) {
        if (ring === 0) {
          for (const item of items) {
            positioned.push({ ...item, x: 340, y: 200 });
          }
          continue;
        }
        const radius = ring * 135;
        items.forEach((item, idx) => {
          const angle = (Math.PI * 2 * idx) / items.length - Math.PI / 2;
          positioned.push({
            ...item,
            x: Math.round(340 + Math.cos(angle) * radius),
            y: Math.round(200 + Math.sin(angle) * radius),
          });
        });
      }
      return positioned;
    }

    if (layout === 'clustered') {
      const groups = new Map<string, ArchGraphNodeItem[]>();
      for (const n of nodes) {
        const list = groups.get(n.group) ?? [];
        list.push(n);
        groups.set(n.group, list);
      }
      const positioned: ArchGraphNodeItem[] = [];
      let col = 0;
      for (const [, items] of groups.entries()) {
        const baseX = 120 + (col % 3) * 230;
        const baseY = 70 + Math.floor(col / 3) * 200;
        items.forEach((item, idx) => {
          positioned.push({
            ...item,
            x: baseX,
            y: baseY + idx * 54,
          });
        });
        col += 1;
      }
      return positioned;
    }

    // Default: layered (Sugiyama-style rows by layer)
    const layers = new Map<number, ArchGraphNodeItem[]>();
    for (const n of nodes) {
      const list = layers.get(n.layer) ?? [];
      list.push(n);
      layers.set(n.layer, list);
    }
    const sortedLayers = [...layers.keys()].sort((a, b) => a - b);
    const positioned: ArchGraphNodeItem[] = [];
    sortedLayers.forEach((layerKey, rowIdx) => {
      const items = layers.get(layerKey) ?? [];
      const rowWidth = Math.max(1, items.length - 1) * 175;
      const startX = 340 - rowWidth / 2;
      items.forEach((item, idx) => {
        positioned.push({
          ...item,
          x: Math.round(startX + idx * 175),
          y: 65 + rowIdx * 95,
        });
      });
    });
    return positioned;
  }
}
