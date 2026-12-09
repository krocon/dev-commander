import type {
  GateCheckResult,
  ManagedSessionStatus,
  ManagedSessionSummary,
  SessionGateStatus,
  SessionGateSuiteResult,
} from './agent-sessions.models';

export function sessionStatusLabel(status: ManagedSessionStatus): string {
  switch (status) {
    case 'running':
      return 'Running';
    case 'awaitingApproval':
      return 'Awaiting Approval';
    case 'awaitingInput':
      return 'Awaiting Input';
    case 'completed':
      return 'Completed';
    case 'interrupted':
      return 'Interrupted';
    case 'cancelled':
      return 'Cancelled';
    case 'error':
      return 'Error';
    case 'archived':
      return 'Archived';
    default:
      return 'Idle';
  }
}

export function sessionGateBadge(status: SessionGateStatus): string {
  switch (status) {
    case 'passed':
      return 'PASS';
    case 'failed':
      return 'FAIL';
    case 'running':
      return '...';
    case 'skipped':
      return 'off';
    default:
      return '-';
  }
}

export function formatSessionGatesSummary(gates: SessionGateSuiteResult): string {
  return `T:${sessionGateBadge(gates.tests.status)} L:${sessionGateBadge(gates.lint.status)} B:${sessionGateBadge(gates.build.status)}`;
}

export function formatSessionCost(s: ManagedSessionSummary): string {
  return s.costKnown ? `$${s.usedCostUsd.toFixed(4)}` : '-';
}

export function formatSessionDuration(ms: number): string {
  if (ms < 1000) {
    return `${ms}ms`;
  }
  const secs = Math.floor(ms / 1000);
  if (secs < 60) {
    return `${secs}s`;
  }
  return `${Math.floor(secs / 60)}m ${secs % 60}s`;
}

export function formatSessionHunkCode(oldText: string, newText: string): string {
  const oldLines = oldText ? oldText.split('\n').map((l) => `- ${l}`) : [];
  const newLines = newText ? newText.split('\n').map((l) => `+ ${l}`) : [];
  return [...oldLines, ...newLines].join('\n');
}

export function formatGateTestFailurePreview(gate: GateCheckResult): string | null {
  const report = gate.testReport;
  if (!report || report.failures.length === 0) {
    return null;
  }
  return report.failures
    .slice(0, 3)
    .map((f) => {
      const loc = f.filePath ? ` (${f.filePath}${f.line ? `:${f.line}` : ''})` : '';
      const diff = f.diff ? ` [expected=${f.diff.expected}, actual=${f.diff.actual}]` : '';
      return `${f.name}${loc}: ${f.message}${diff}`;
    })
    .join(' | ');
}
