import { InjectionToken } from '@angular/core';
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

export interface BackendArchNode {
  readonly id: string;
  readonly label: string;
  readonly kind: string;
  readonly group: string;
  readonly filePath?: string | null;
  readonly line?: number | null;
  readonly layer: number;
  readonly fanIn: number;
  readonly fanOut: number;
  readonly instability: number;
  readonly x: number;
  readonly y: number;
  readonly metadata?: Readonly<Record<string, string>>;
}

export interface BackendArchEdge {
  readonly id: string;
  readonly source: string;
  readonly target: string;
  readonly kind: string;
  readonly label?: string | null;
  readonly sourceFile?: string | null;
  readonly line?: number | null;
  readonly inCycle: boolean;
  readonly isViolation: boolean;
}

export interface BackendCycleGroup {
  readonly id: string;
  readonly nodes: readonly string[];
  readonly path: readonly string[];
  readonly length: number;
}

export interface BackendBoundaryViolation {
  readonly ruleId: string;
  readonly ruleName: string;
  readonly severity: string;
  readonly source: string;
  readonly target: string;
  readonly sourceFile?: string | null;
  readonly line?: number | null;
  readonly message: string;
}

export interface BackendArchGraphReport {
  readonly level: string;
  readonly workspaceRoot: string;
  readonly nodes: readonly BackendArchNode[];
  readonly edges: readonly BackendArchEdge[];
  readonly cycles: readonly BackendCycleGroup[];
  readonly violations: readonly BackendBoundaryViolation[];
}

export interface BackendArchImpactReport {
  readonly targetNodeId: string;
  readonly directDependents: readonly string[];
  readonly transitiveDependents: readonly string[];
  readonly affectedPackages: readonly string[];
  readonly affectedTests: readonly string[];
  readonly impactScore: number;
}

export interface BackendArchRulesCheckResult {
  readonly rules: readonly unknown[];
  readonly violations: readonly BackendBoundaryViolation[];
}

export interface ArchitectureBackendApi {
  extractGraph(workspaceRoot: string, level: ArchLevel): Promise<BackendArchGraphReport>;
  computeImpact(
    workspaceRoot: string,
    level: ArchLevel,
    nodeId: string,
  ): Promise<BackendArchImpactReport>;
  checkRules(workspaceRoot: string, level: ArchLevel): Promise<BackendArchRulesCheckResult>;
  exportGraph(report: BackendArchGraphReport, format: 'mermaid' | 'svg'): Promise<string>;
}

export const ARCHITECTURE_BACKEND_API = new InjectionToken<ArchitectureBackendApi | null>(
  'DC_ARCHITECTURE_BACKEND_API',
  {
    providedIn: 'root',
    factory: () => null,
  },
);
