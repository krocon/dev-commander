import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px160,
  px180,
  px200,
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  BreakpointSpec,
  DebugStackFrame,
  DebugVariable,
  DebugWatchItem,
  resolveBreakpointKind,
} from './debug.models';
import { DebugScopeView, formatDebugFileName, formatVariableDisplayValue } from './debug.service';

export interface DebugVariableGridRow {
  readonly id: string;
  readonly scopeName: string;
  readonly parentRef: number;
  readonly variable: DebugVariable;
  readonly depth: number;
  readonly expandable: boolean;
  readonly expanded: boolean;
  readonly displayName: string;
  readonly displayValue: string;
  readonly varType: string;
}

export interface DebugWatchGridRow {
  readonly watch: DebugWatchItem;
  readonly expression: string;
  readonly value: string;
  readonly varType: string;
  readonly isError: boolean;
}

export interface DebugFrameGridRow {
  readonly frame: DebugStackFrame;
  readonly name: string;
  readonly location: string;
  readonly kind: string;
  readonly isActive: boolean;
}

export interface DebugBreakpointGridRow {
  readonly breakpoint: BreakpointSpec;
  readonly enabled: string;
  readonly location: string;
  readonly detail: string;
  readonly group: string;
}

export function buildVariableGridRows(
  scopeViews: readonly DebugScopeView[],
  variablesByRef: ReadonlyMap<number, readonly DebugVariable[]>,
  expandedRefs: ReadonlySet<number>,
  numberFormat: 'dec' | 'hex',
): readonly DebugVariableGridRow[] {
  const rows: DebugVariableGridRow[] = [];

  const appendChildren = (
    scopeName: string,
    parentRef: number,
    variables: readonly DebugVariable[],
    depth: number,
    visitedRefs: ReadonlySet<number>,
  ): void => {
    for (const variable of variables) {
      const expandable = variable.variablesReference > 0;
      const expanded = expandable && expandedRefs.has(variable.variablesReference);
      const indent = depth > 0 ? '  '.repeat(depth) : '';
      const twisty = expandable ? (expanded ? 'v ' : '> ') : '  ';
      const pinPrefix = variable.pinned ? '[pin] ' : '';
      const changeSuffix = variable.changed ? ' *' : '';

      rows.push({
        id: `${parentRef}:${variable.name}:${depth}`,
        scopeName: depth === 0 ? scopeName : '',
        parentRef,
        variable,
        depth,
        expandable,
        expanded,
        displayName: `${indent}${twisty}${pinPrefix}${variable.name}`,
        displayValue: `${formatVariableDisplayValue(variable, numberFormat)}${changeSuffix}`,
        varType: variable.varType ?? '',
      });

      if (expanded && depth < 6 && !visitedRefs.has(variable.variablesReference)) {
        const children = variablesByRef.get(variable.variablesReference) ?? [];
        const nextVisited = new Set(visitedRefs);
        nextVisited.add(variable.variablesReference);
        appendChildren(scopeName, variable.variablesReference, children, depth + 1, nextVisited);
      }
    }
  };

  for (const group of scopeViews) {
    appendChildren(
      group.scope.name,
      group.scope.variablesReference,
      group.variables,
      0,
      new Set<number>([group.scope.variablesReference]),
    );
  }

  return rows;
}

export function buildWatchGridRows(
  watches: readonly DebugWatchItem[],
): readonly DebugWatchGridRow[] {
  return watches.map((watch) => {
    const ev = watch.evaluation;
    if (!ev) {
      return {
        watch,
        expression: watch.expression,
        value: 'not available',
        varType: '',
        isError: false,
      };
    }
    return {
      watch,
      expression: watch.expression,
      value: ev.isError ? `Error: ${ev.errorMessage ?? 'evaluation failed'}` : ev.result,
      varType: ev.varType ?? '',
      isError: ev.isError,
    };
  });
}

export function buildCallStackGridRows(
  frames: readonly DebugStackFrame[],
  activeFrameId: number | null,
): readonly DebugFrameGridRow[] {
  return frames.map((frame) => {
    if (frame.isAsyncBoundary) {
      return {
        frame,
        name: `--- ${frame.name} ---`,
        location: '',
        kind: 'async',
        isActive: false,
      };
    }
    const isActive = activeFrameId === frame.id;
    const sourceLabel = frame.sourceName ?? formatDebugFileName(frame.filePath ?? '');
    return {
      frame,
      name: `${isActive ? '> ' : '  '}${frame.name}`,
      location: sourceLabel ? `${sourceLabel}:${frame.line}:${frame.column}` : `:${frame.line}`,
      kind: frame.isLibrary ? 'library' : 'user',
      isActive,
    };
  });
}

export function formatBreakpointDetail(bp: BreakpointSpec): string {
  const kind = resolveBreakpointKind(bp);
  if (kind === 'logpoint' && bp.logMessage) {
    return `log: ${bp.logMessage}`;
  }
  if (kind === 'conditional' && bp.condition) {
    return `when: ${bp.condition}`;
  }
  if (kind === 'hitCount' && bp.hitCondition) {
    return `hit: ${bp.hitCondition}`;
  }
  return 'line';
}

export function buildBreakpointGridRows(
  breakpoints: readonly BreakpointSpec[],
  muted: boolean,
): readonly DebugBreakpointGridRow[] {
  return breakpoints.map((bp) => ({
    breakpoint: bp,
    enabled: muted ? 'muted' : bp.enabled ? 'on' : 'off',
    location: `${formatDebugFileName(bp.filePath)}:${bp.line}`,
    detail: formatBreakpointDetail(bp),
    group: bp.group ?? 'Ungrouped',
  }));
}

export function createVariablesTableModel(rows: readonly DebugVariableGridRow[]): TableModelIf {
  return TableFactory.createTableModel({
    rows: rows.map((row) => ({
      name: row.displayName,
      value: row.displayValue,
      type: row.varType || '-',
      scope: row.scopeName || '-',
    })),
    columnDefs: [
      ColumnDef.create({ property: 'name', headerLabel: 'Variable', width: px160 }),
      ColumnDef.create({ property: 'value', headerLabel: 'Value', width: px200 }),
      ColumnDef.create({ property: 'type', headerLabel: 'Type', width: px90 }),
      ColumnDef.create({ property: 'scope', headerLabel: 'Scope', width: px90 }),
    ],
  });
}

export function createWatchTableModel(rows: readonly DebugWatchGridRow[]): TableModelIf {
  return TableFactory.createTableModel({
    rows: rows.map((row) => ({
      expression: row.expression,
      value: row.value,
      type: row.varType || '-',
    })),
    columnDefs: [
      ColumnDef.create({ property: 'expression', headerLabel: 'Expression', width: px160 }),
      ColumnDef.create({ property: 'value', headerLabel: 'Result', width: px200 }),
      ColumnDef.create({ property: 'type', headerLabel: 'Type', width: px90 }),
    ],
  });
}

export function createCallStackTableModel(rows: readonly DebugFrameGridRow[]): TableModelIf {
  return TableFactory.createTableModel({
    rows: rows.map((row) => ({
      frame: row.name,
      location: row.location,
      kind: row.kind,
    })),
    columnDefs: [
      ColumnDef.create({ property: 'frame', headerLabel: 'Frame', width: px180 }),
      ColumnDef.create({ property: 'location', headerLabel: 'Location', width: px180 }),
      ColumnDef.create({ property: 'kind', headerLabel: 'Origin', width: px80 }),
    ],
  });
}

export function createBreakpointsTableModel(rows: readonly DebugBreakpointGridRow[]): TableModelIf {
  return TableFactory.createTableModel({
    rows: rows.map((row) => ({
      enabled: row.enabled,
      location: row.location,
      detail: row.detail,
      group: row.group,
    })),
    columnDefs: [
      ColumnDef.create({ property: 'enabled', headerLabel: 'State', width: px70 }),
      ColumnDef.create({ property: 'location', headerLabel: 'Location', width: px160 }),
      ColumnDef.create({ property: 'detail', headerLabel: 'Condition / Log', width: px180 }),
      ColumnDef.create({ property: 'group', headerLabel: 'Group', width: px120 }),
    ],
  });
}

export function createSingleRowSelectionOptions(
  onRowSelected: (rowIndex: number) => void,
): Partial<TableOptions> {
  const selectionModel = new SelectionModel('row', 'single');
  selectionModel.addEventSelectionChangedListener({
    onSelectionChanged: () => {
      const indices = selectionModel.getMergedRowIndices();
      if (indices.length > 0 && indices[0] !== undefined) {
        onRowSelected(indices[0]);
      }
    },
  });
  return {
    getSelectionModel: () => selectionModel,
    defaultRowHeights: {
      header: 26,
      body: 25,
      footer: 0,
    },
  };
}

export const DEBUG_GRID_COLUMN_WIDTHS = {
  narrow: px70,
  compact: px100,
  medium: px160,
  wide: px200,
};
