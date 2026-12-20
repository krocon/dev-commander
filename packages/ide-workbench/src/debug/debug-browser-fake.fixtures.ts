import {
  DebugAdapterRegistryStatus,
  DetectedDebugAdapter,
  LoadedLaunchConfig,
  WorkspaceLaunchConfigs,
} from './debug.models';
import { DEFAULT_DEBUG_PROGRAM } from './debug-formatters';

export interface TraceVarEntry {
  name: string;
  value: string;
  varType: string;
  variablesReference: number;
  evaluateName: string;
  line: number;
}

export interface TraceStep {
  readonly line: number;
  readonly depth: number;
  readonly functionName: string;
  readonly callerLine: number | null;
  readonly locals: readonly TraceVarEntry[];
}

export function createBrowserFakeTraceData(): {
  readonly steps: TraceStep[];
  readonly childVars: Map<number, TraceVarEntry[]>;
  readonly closureVars: TraceVarEntry[];
  readonly globalVars: TraceVarEntry[];
} {
  const userVar: TraceVarEntry = {
    name: 'user',
    value: '{ id: 42, name: "Ada", role: "admin" }',
    varType: 'User',
    variablesReference: 201,
    evaluateName: 'user',
    line: 6,
  };
  const itemsVar: TraceVarEntry = {
    name: 'items',
    value: '[10, 20, 30]',
    varType: 'Array(3)',
    variablesReference: 202,
    evaluateName: 'items',
    line: 6,
  };
  const num = (name: string, value: string, line: number): TraceVarEntry => ({
    name,
    value,
    varType: 'number',
    variablesReference: 0,
    evaluateName: name,
    line,
  });

  const steps: TraceStep[] = [
    {
      line: 7,
      depth: 0,
      functionName: 'calculateTotal',
      callerLine: null,
      locals: [num('subtotal', '0', 7), userVar, itemsVar],
    },
    {
      line: 8,
      depth: 0,
      functionName: 'calculateTotal',
      callerLine: null,
      locals: [num('subtotal', '60', 8), userVar, itemsVar],
    },
    {
      line: 9,
      depth: 0,
      functionName: 'calculateTotal',
      callerLine: null,
      locals: [num('subtotal', '60', 8), userVar, itemsVar],
    },
    {
      line: 2,
      depth: 1,
      functionName: 'applyDiscount',
      callerLine: 9,
      locals: [num('amount', '60', 1), num('rate', '0.1', 1), num('saved', '6', 2)],
    },
    {
      line: 3,
      depth: 1,
      functionName: 'applyDiscount',
      callerLine: 9,
      locals: [num('amount', '60', 1), num('rate', '0.1', 1), num('saved', '6', 2)],
    },
    {
      line: 10,
      depth: 0,
      functionName: 'calculateTotal',
      callerLine: null,
      locals: [num('subtotal', '60', 8), num('discounted', '54', 9), userVar, itemsVar],
    },
    {
      line: 11,
      depth: 0,
      functionName: 'calculateTotal',
      callerLine: null,
      locals: [
        num('subtotal', '60', 8),
        num('discounted', '54', 9),
        num('tax', '10.8', 10),
        userVar,
        itemsVar,
      ],
    },
    {
      line: 12,
      depth: 0,
      functionName: 'calculateTotal',
      callerLine: null,
      locals: [
        num('subtotal', '60', 8),
        num('discounted', '54', 9),
        num('tax', '10.8', 10),
        num('total', '64.8', 11),
        userVar,
        itemsVar,
      ],
    },
  ];

  const childVars = new Map<number, TraceVarEntry[]>();
  childVars.set(201, [
    {
      name: 'id',
      value: '42',
      varType: 'number',
      variablesReference: 0,
      evaluateName: 'user.id',
      line: 6,
    },
    {
      name: 'name',
      value: '"Ada"',
      varType: 'string',
      variablesReference: 0,
      evaluateName: 'user.name',
      line: 6,
    },
    {
      name: 'role',
      value: '"admin"',
      varType: 'string',
      variablesReference: 0,
      evaluateName: 'user.role',
      line: 6,
    },
  ]);

  childVars.set(202, [
    {
      name: '0',
      value: '10',
      varType: 'number',
      variablesReference: 0,
      evaluateName: 'items[0]',
      line: 6,
    },
    {
      name: '1',
      value: '20',
      varType: 'number',
      variablesReference: 0,
      evaluateName: 'items[1]',
      line: 6,
    },
    {
      name: '2',
      value: '30',
      varType: 'number',
      variablesReference: 0,
      evaluateName: 'items[2]',
      line: 6,
    },
    {
      name: 'length',
      value: '3',
      varType: 'number',
      variablesReference: 0,
      evaluateName: 'items.length',
      line: 6,
    },
  ]);

  const closureVars: TraceVarEntry[] = [
    {
      name: 'currency',
      value: '"EUR"',
      varType: 'string',
      variablesReference: 0,
      evaluateName: 'currency',
      line: 1,
    },
    {
      name: 'taxRate',
      value: '0.2',
      varType: 'number',
      variablesReference: 0,
      evaluateName: 'taxRate',
      line: 1,
    },
  ];

  const globalVars: TraceVarEntry[] = [
    {
      name: 'NODE_ENV',
      value: '"development"',
      varType: 'string',
      variablesReference: 0,
      evaluateName: 'NODE_ENV',
      line: 1,
    },
    {
      name: 'DEBUG_PROTOCOL',
      value: '"DAP 1.60"',
      varType: 'string',
      variablesReference: 0,
      evaluateName: 'DEBUG_PROTOCOL',
      line: 1,
    },
  ];

  return { steps, childVars, closureVars, globalVars };
}

export const FAKE_DETECTED_ADAPTERS: readonly DetectedDebugAdapter[] = [
  {
    kind: 'node',
    name: 'Node.js / TypeScript (js-debug)',
    command: 'node',
    args: ['--inspect-brk=0'],
    source: 'workspaceNodeModules',
    available: true,
    description: 'JavaScript, TypeScript, and Vitest debugger with source maps',
  },
  {
    kind: 'browser',
    name: 'Chrome / Edge (pwa-chrome)',
    command: 'js-debug-adapter',
    args: ['--browser'],
    source: 'vsCodeExtension',
    available: true,
    description: 'Frontend Angular / WebView debugging over CDP',
  },
  {
    kind: 'codeLldb',
    name: 'CodeLLDB (Rust / Native)',
    command: 'codelldb',
    args: ['--port', '0'],
    source: 'vsCodeExtension',
    available: true,
    description: 'Rust Cargo binary and #[test] native debugger',
  },
  {
    kind: 'mock',
    name: 'Mock DAP Adapter (Simulated)',
    command: 'builtin:mock-dap',
    args: [],
    source: 'builtin',
    available: true,
    description: 'Deterministic in-memory DAP session for previews and tests',
  },
];

export const FAKE_ADAPTER_REGISTRY: readonly DebugAdapterRegistryStatus[] = [
  {
    id: 'vscode-js-debug',
    displayName: 'JavaScript / TypeScript Debugger (vscode-js-debug)',
    adapterKinds: ['node', 'browser'],
    languages: ['javascript', 'typescript'],
    version: '1.140.1',
    installedVersion: '1.140.1',
    license: 'MIT',
    homepage: 'https://github.com/microsoft/vscode-js-debug',
    description: 'Browser preview stub for vscode-js-debug.',
    transport: 'tcpServer',
    installed: true,
    managedByIde: false,
    supportsAutoInstall: true,
    downloadUrl: null,
    downloadSha256: null,
    requiresRuntime: 'node',
    runtimeAvailable: true,
    source: 'builtin',
    resolvedCommand: 'mock-dap',
    installHint: 'Run desktop IDE to install real adapters.',
  },
];

export function buildFakeLaunchConfigs(workspaceRoot = '/workspace'): WorkspaceLaunchConfigs {
  const entries: LoadedLaunchConfig[] = [
    {
      config: {
        name: 'Debug Checkout Service (Node/TS)',
        type: 'pwa-node',
        request: 'launch',
        program: DEFAULT_DEBUG_PROGRAM,
        cwd: workspaceRoot,
        sourceMaps: true,
        stopOnEntry: false,
        console: 'internalConsole',
      },
      source: 'devCommander',
      sourcePath: `${workspaceRoot}/.dev-commander/launch.json`,
    },
    {
      config: {
        name: 'VS Code: Debug Current TS File',
        type: 'node',
        request: 'launch',
        program: DEFAULT_DEBUG_PROGRAM,
        cwd: workspaceRoot,
        sourceMaps: true,
        stopOnEntry: true,
      },
      source: 'vsCode',
      sourcePath: `${workspaceRoot}/.vscode/launch.json`,
    },
    {
      config: {
        name: 'VS Code: Attach to Node (:9229)',
        type: 'pwa-node',
        request: 'attach',
        host: '127.0.0.1',
        port: 9229,
        program: DEFAULT_DEBUG_PROGRAM,
      },
      source: 'vsCode',
      sourcePath: `${workspaceRoot}/.vscode/launch.json`,
    },
    {
      config: {
        name: 'Debug IDE Frontend (Chrome)',
        type: 'pwa-chrome',
        request: 'launch',
        port: 1460,
        program: `${workspaceRoot}/apps/ide/src/main.ts`,
      },
      source: 'preset',
      sourcePath: null,
    },
    {
      config: {
        name: 'Debug Cargo Tests (CodeLLDB)',
        type: 'codelldb',
        request: 'launch',
        program: `${workspaceRoot}/crates/dc-debug/src/client.rs`,
        cargo: {
          args: ['test', '--no-run', '-p', 'dc-debug'],
          package: 'dc-debug',
        },
      },
      source: 'preset',
      sourcePath: null,
    },
  ];

  return {
    entries,
    compounds: [
      {
        name: 'Fullstack: IDE + Rust Backend',
        configurations: ['Debug IDE Frontend (Chrome)', 'Debug Cargo Tests (CodeLLDB)'],
        stopAll: true,
      },
    ],
    devCommanderPath: `${workspaceRoot}/.dev-commander/launch.json`,
    vscodePath: `${workspaceRoot}/.vscode/launch.json`,
  };
}
