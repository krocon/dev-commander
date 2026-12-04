export type ArchLevel = 'workspace' | 'fileImports' | 'typeComponent' | 'externalDeps';

export type ArchLayoutKind = 'layered' | 'clustered' | 'radial';

export type ArchSidebarTab = 'cycles' | 'violations' | 'impact' | 'metrics';

export type ArchNodeKind =
  'app' | 'package' | 'crate' | 'file' | 'component' | 'service' | 'external';

export type ArchEgoHops = 1 | 2 | 3;

export interface ArchGraphNodeItem {
  readonly id: string;
  readonly label: string;
  readonly kind: ArchNodeKind;
  readonly group: string;
  readonly filePath: string;
  readonly lineNumber: number;
  readonly layer: number;
  readonly fanIn: number;
  readonly fanOut: number;
  readonly instability: number;
  readonly isTest: boolean;
  readonly hasVulnerability: boolean;
  readonly x: number;
  readonly y: number;
}

export interface ArchGraphEdgeItem {
  readonly id: string;
  readonly source: string;
  readonly target: string;
  readonly label: string;
  readonly importFile: string;
  readonly importLine: number;
  readonly isCycle: boolean;
  readonly isViolation: boolean;
  readonly kind: 'runtime' | 'dev' | 'di' | 'use';
}

export interface ArchCycleRow {
  readonly id: string;
  readonly length: number;
  readonly path: string;
  readonly nodeIds: readonly string[];
  readonly severity: 'warning' | 'error';
}

export interface ArchViolationRow {
  readonly id: string;
  readonly ruleId: string;
  readonly source: string;
  readonly target: string;
  readonly message: string;
  readonly filePath: string;
  readonly lineNumber: number;
}

export interface ArchCouplingRow {
  readonly nodeId: string;
  readonly label: string;
  readonly group: string;
  readonly fanIn: number;
  readonly fanOut: number;
  readonly instability: number;
  readonly depth: number;
  readonly hubStatus: 'Hub' | 'Stable' | 'Balanced' | 'Unstable';
}

export interface ArchImpactRow {
  readonly nodeId: string;
  readonly label: string;
  readonly filePath: string;
  readonly lineNumber: number;
  readonly hops: number;
  readonly impactKind: 'direct' | 'transitive' | 'affectedTest';
  readonly isTest: boolean;
}

export interface ArchOpenLocationEvent {
  readonly filePath: string;
  readonly lineNumber: number;
  readonly label: string;
}

export interface ArchRunAffectedTestsEvent {
  readonly targetNodeId: string;
  readonly testFiles: readonly string[];
}
