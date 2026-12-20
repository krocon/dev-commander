import { ArchLevel, ArchNodeKind } from './architecture.models';

export const EMPTY_LEVEL_SEED: LevelSeedData = {
  nodes: [],
  edges: [],
};

export function mapBackendNodeKind(raw: string): ArchNodeKind {
  const lower = raw.toLowerCase();
  if (lower.includes('app')) return 'app';
  if (lower.includes('crate')) return 'crate';
  if (lower.includes('package') || lower.includes('workspace')) return 'package';
  if (lower.includes('component')) return 'component';
  if (lower.includes('service') || lower.includes('type') || lower.includes('class')) {
    return 'service';
  }
  if (lower.includes('external') || lower.includes('lock')) return 'external';
  return 'file';
}

export function mapBackendEdgeKind(raw: string): 'runtime' | 'dev' | 'di' | 'use' {
  const lower = raw.toLowerCase();
  if (lower.includes('dev')) return 'dev';
  if (lower.includes('inject') || lower.includes('di')) return 'di';
  if (lower.includes('rust') || lower.includes('use') || lower.includes('mod')) return 'use';
  return 'runtime';
}

interface RawNodeSeed {
  readonly id: string;
  readonly label: string;
  readonly kind: ArchNodeKind;
  readonly group: string;
  readonly filePath: string;
  readonly lineNumber: number;
  readonly layer: number;
  readonly isTest?: boolean;
  readonly hasVulnerability?: boolean;
}

interface RawEdgeSeed {
  readonly id: string;
  readonly source: string;
  readonly target: string;
  readonly label: string;
  readonly importFile: string;
  readonly importLine: number;
  readonly isCycle?: boolean;
  readonly isViolation?: boolean;
  readonly violationRule?: string;
  readonly violationMessage?: string;
  readonly kind: 'runtime' | 'dev' | 'di' | 'use';
}

export interface LevelSeedData {
  readonly nodes: readonly RawNodeSeed[];
  readonly edges: readonly RawEdgeSeed[];
}

export const LEVEL_SEEDS: Readonly<Record<ArchLevel, LevelSeedData>> = {
  workspace: {
    nodes: [
      {
        id: 'apps/ide',
        label: 'apps/ide',
        kind: 'app',
        group: 'apps',
        filePath: 'apps/ide/src/app/app.ts',
        lineNumber: 1,
        layer: 0,
      },
      {
        id: 'packages/ide-workbench',
        label: 'ide-workbench',
        kind: 'package',
        group: 'packages',
        filePath: 'packages/ide-workbench/src/index.ts',
        lineNumber: 1,
        layer: 1,
      },
      {
        id: 'packages/super-editor',
        label: 'super-editor',
        kind: 'package',
        group: 'packages',
        filePath: 'packages/super-editor/src/index.ts',
        lineNumber: 1,
        layer: 2,
      },
      {
        id: 'packages/file-compare',
        label: 'file-compare',
        kind: 'package',
        group: 'packages',
        filePath: 'packages/file-compare/src/index.ts',
        lineNumber: 1,
        layer: 2,
      },
      {
        id: 'packages/git-browser',
        label: 'git-browser',
        kind: 'package',
        group: 'packages',
        filePath: 'packages/git-browser/src/index.ts',
        lineNumber: 1,
        layer: 2,
      },
      {
        id: 'packages/shell-console',
        label: 'shell-console',
        kind: 'package',
        group: 'packages',
        filePath: 'packages/shell-console/src/index.ts',
        lineNumber: 1,
        layer: 2,
      },
      {
        id: 'packages/ui-kit',
        label: 'ui-kit',
        kind: 'package',
        group: 'packages',
        filePath: 'packages/ui-kit/src/index.ts',
        lineNumber: 1,
        layer: 3,
      },
      {
        id: 'crates/dc-arch',
        label: 'dc-arch',
        kind: 'crate',
        group: 'crates',
        filePath: 'crates/dc-arch/src/lib.rs',
        lineNumber: 1,
        layer: 1,
      },
      {
        id: 'crates/dc-editor-core',
        label: 'dc-editor-core',
        kind: 'crate',
        group: 'crates',
        filePath: 'crates/dc-editor-core/src/lib.rs',
        lineNumber: 1,
        layer: 2,
      },
      {
        id: 'crates/dc-core',
        label: 'dc-core',
        kind: 'crate',
        group: 'crates',
        filePath: 'crates/dc-core/src/lib.rs',
        lineNumber: 1,
        layer: 3,
      },
      {
        id: 'apps/ide/wave2-ide.spec.ts',
        label: 'wave2-ide.spec.ts',
        kind: 'file',
        group: 'tests',
        filePath: 'apps/ide/src/app/wave2-ide.spec.ts',
        lineNumber: 1,
        layer: 0,
        isTest: true,
      },
    ],
    edges: [
      {
        id: 'ws-1',
        source: 'apps/ide',
        target: 'packages/ide-workbench',
        label: 'import',
        importFile: 'apps/ide/src/app/app.ts',
        importLine: 18,
        kind: 'runtime',
      },
      {
        id: 'ws-2',
        source: 'apps/ide',
        target: 'packages/super-editor',
        label: 'import',
        importFile: 'apps/ide/src/app/app.ts',
        importLine: 12,
        kind: 'runtime',
      },
      {
        id: 'ws-3',
        source: 'apps/ide',
        target: 'packages/ui-kit',
        label: 'import',
        importFile: 'apps/ide/src/app/app.ts',
        importLine: 5,
        kind: 'runtime',
      },
      {
        id: 'ws-4',
        source: 'packages/ide-workbench',
        target: 'packages/super-editor',
        label: 'import',
        importFile: 'packages/ide-workbench/package.json',
        importLine: 15,
        kind: 'runtime',
      },
      {
        id: 'ws-5',
        source: 'packages/ide-workbench',
        target: 'packages/file-compare',
        label: 'import',
        importFile: 'packages/ide-workbench/package.json',
        importLine: 12,
        kind: 'runtime',
      },
      {
        id: 'ws-6',
        source: 'packages/ide-workbench',
        target: 'packages/git-browser',
        label: 'import',
        importFile: 'packages/ide-workbench/package.json',
        importLine: 13,
        kind: 'runtime',
      },
      {
        id: 'ws-7',
        source: 'packages/ide-workbench',
        target: 'packages/shell-console',
        label: 'import',
        importFile: 'packages/ide-workbench/package.json',
        importLine: 14,
        kind: 'runtime',
      },
      {
        id: 'ws-8',
        source: 'packages/ide-workbench',
        target: 'packages/ui-kit',
        label: 'import',
        importFile: 'packages/ide-workbench/package.json',
        importLine: 16,
        kind: 'runtime',
      },
      {
        id: 'ws-9',
        source: 'packages/super-editor',
        target: 'packages/ui-kit',
        label: 'import',
        importFile: 'packages/super-editor/src/super-editor.component.ts',
        importLine: 14,
        kind: 'runtime',
      },
      {
        id: 'ws-10',
        source: 'packages/file-compare',
        target: 'packages/super-editor',
        label: 'import',
        importFile: 'packages/file-compare/package.json',
        importLine: 12,
        kind: 'runtime',
      },
      {
        id: 'ws-11',
        source: 'packages/file-compare',
        target: 'packages/ui-kit',
        label: 'import',
        importFile: 'packages/file-compare/package.json',
        importLine: 13,
        kind: 'runtime',
      },
      {
        id: 'ws-12',
        source: 'packages/git-browser',
        target: 'packages/file-compare',
        label: 'import',
        importFile: 'packages/git-browser/package.json',
        importLine: 12,
        kind: 'runtime',
      },
      {
        id: 'ws-13',
        source: 'packages/git-browser',
        target: 'packages/ui-kit',
        label: 'import',
        importFile: 'packages/git-browser/package.json',
        importLine: 13,
        kind: 'runtime',
      },
      {
        id: 'ws-14',
        source: 'packages/shell-console',
        target: 'packages/ui-kit',
        label: 'import',
        importFile: 'packages/shell-console/package.json',
        importLine: 12,
        kind: 'runtime',
      },
      {
        id: 'ws-15',
        source: 'crates/dc-arch',
        target: 'crates/dc-core',
        label: 'use',
        importFile: 'crates/dc-arch/Cargo.toml',
        importLine: 8,
        kind: 'use',
      },
      {
        id: 'ws-16',
        source: 'crates/dc-editor-core',
        target: 'crates/dc-core',
        label: 'use',
        importFile: 'crates/dc-editor-core/Cargo.toml',
        importLine: 9,
        kind: 'use',
      },
      {
        id: 'ws-17',
        source: 'apps/ide/wave2-ide.spec.ts',
        target: 'packages/ide-workbench',
        label: 'test',
        importFile: 'apps/ide/src/app/wave2-ide.spec.ts',
        importLine: 4,
        kind: 'dev',
      },
    ],
  },
  fileImports: {
    nodes: [
      {
        id: 'src/app/app.ts',
        label: 'app.ts',
        kind: 'file',
        group: 'apps/ide',
        filePath: 'apps/ide/src/app/app.ts',
        lineNumber: 1,
        layer: 0,
      },
      {
        id: 'src/marketplace/service.ts',
        label: 'marketplace.service.ts',
        kind: 'file',
        group: 'marketplace',
        filePath: 'packages/ide-workbench/src/marketplace/marketplace.service.ts',
        lineNumber: 1,
        layer: 1,
      },
      {
        id: 'src/remote/service.ts',
        label: 'remote-workspace.service.ts',
        kind: 'file',
        group: 'remote',
        filePath: 'packages/ide-workbench/src/remote/remote-workspace.service.ts',
        lineNumber: 1,
        layer: 1,
      },
      {
        id: 'src/collab/service.ts',
        label: 'collab.service.ts',
        kind: 'file',
        group: 'collab',
        filePath: 'packages/ide-workbench/src/collab/collab.service.ts',
        lineNumber: 1,
        layer: 1,
      },
      {
        id: 'src/shared/cache.ts',
        label: 'workspace-cache.ts',
        kind: 'file',
        group: 'shared',
        filePath: 'packages/ide-workbench/src/project-explorer/project-explorer.service.ts',
        lineNumber: 12,
        layer: 2,
      },
      {
        id: 'src/shared/session.ts',
        label: 'session-sync.ts',
        kind: 'file',
        group: 'shared',
        filePath: 'packages/ide-workbench/src/settings/settings-store.service.ts',
        lineNumber: 20,
        layer: 2,
      },
      {
        id: 'src/super-editor/draft.ts',
        label: 'super-editor.component.ts',
        kind: 'file',
        group: 'super-editor',
        filePath: 'packages/super-editor/src/super-editor.component.ts',
        lineNumber: 1,
        layer: 3,
      },
      {
        id: 'src/tests/collab.spec.ts',
        label: 'collab.spec.ts',
        kind: 'file',
        group: 'tests',
        filePath: 'apps/ide/src/app/wave2-ide.spec.ts',
        lineNumber: 15,
        layer: 0,
        isTest: true,
      },
    ],
    edges: [
      {
        id: 'fi-1',
        source: 'src/app/app.ts',
        target: 'src/marketplace/service.ts',
        label: 'import',
        importFile: 'apps/ide/src/app/app.ts',
        importLine: 34,
        kind: 'runtime',
      },
      {
        id: 'fi-2',
        source: 'src/app/app.ts',
        target: 'src/remote/service.ts',
        label: 'import',
        importFile: 'apps/ide/src/app/app.ts',
        importLine: 35,
        kind: 'runtime',
      },
      {
        id: 'fi-3',
        source: 'src/app/app.ts',
        target: 'src/collab/service.ts',
        label: 'import',
        importFile: 'apps/ide/src/app/app.ts',
        importLine: 36,
        kind: 'runtime',
      },
      {
        id: 'fi-4',
        source: 'src/collab/service.ts',
        target: 'src/shared/cache.ts',
        label: 'cycle',
        importFile: 'packages/ide-workbench/src/collab/collab.service.ts',
        importLine: 14,
        isCycle: true,
        kind: 'runtime',
      },
      {
        id: 'fi-5',
        source: 'src/shared/cache.ts',
        target: 'src/shared/session.ts',
        label: 'cycle',
        importFile: 'packages/ide-workbench/src/project-explorer/project-explorer.service.ts',
        importLine: 44,
        isCycle: true,
        kind: 'runtime',
      },
      {
        id: 'fi-6',
        source: 'src/shared/session.ts',
        target: 'src/collab/service.ts',
        label: 'cycle',
        importFile: 'packages/ide-workbench/src/settings/settings-store.service.ts',
        importLine: 68,
        isCycle: true,
        kind: 'runtime',
      },
      {
        id: 'fi-7',
        source: 'src/super-editor/draft.ts',
        target: 'src/collab/service.ts',
        label: 'boundary violation',
        importFile: 'packages/super-editor/src/super-editor.component.ts',
        importLine: 92,
        isViolation: true,
        violationRule: 'no-standalone-to-workbench',
        violationMessage:
          'Standalone package "packages/super-editor" must not import "@dev-commander/ide-workbench".',
        kind: 'runtime',
      },
      {
        id: 'fi-8',
        source: 'src/tests/collab.spec.ts',
        target: 'src/collab/service.ts',
        label: 'spec',
        importFile: 'apps/ide/src/app/wave2-ide.spec.ts',
        importLine: 18,
        kind: 'dev',
      },
    ],
  },
  typeComponent: {
    nodes: [
      {
        id: 'AppComponent',
        label: 'AppComponent',
        kind: 'component',
        group: 'ide',
        filePath: 'apps/ide/src/app/app.ts',
        lineNumber: 48,
        layer: 0,
      },
      {
        id: 'ArchitecturePanelComponent',
        label: 'ArchitecturePanelComponent',
        kind: 'component',
        group: 'architecture',
        filePath: 'packages/ide-workbench/src/architecture/architecture-panel.component.ts',
        lineNumber: 32,
        layer: 1,
      },
      {
        id: 'ArchitectureGraphService',
        label: 'ArchitectureGraphService',
        kind: 'service',
        group: 'architecture',
        filePath: 'packages/ide-workbench/src/architecture/architecture-graph.service.ts',
        lineNumber: 1,
        layer: 2,
      },
      {
        id: 'DataGridComponent',
        label: 'DataGridComponent',
        kind: 'component',
        group: 'ui-kit',
        filePath: 'packages/ui-kit/src/components/data-grid.component.ts',
        lineNumber: 26,
        layer: 3,
      },
      {
        id: 'ThemeService',
        label: 'ThemeService',
        kind: 'service',
        group: 'ui-kit',
        filePath: 'packages/ui-kit/src/theme.service.ts',
        lineNumber: 69,
        layer: 3,
      },
    ],
    edges: [
      {
        id: 'tc-1',
        source: 'AppComponent',
        target: 'ArchitecturePanelComponent',
        label: 'template',
        importFile: 'apps/ide/src/app/app.html',
        importLine: 210,
        kind: 'di',
      },
      {
        id: 'tc-2',
        source: 'ArchitecturePanelComponent',
        target: 'ArchitectureGraphService',
        label: 'inject()',
        importFile: 'packages/ide-workbench/src/architecture/architecture-panel.component.ts',
        importLine: 40,
        kind: 'di',
      },
      {
        id: 'tc-3',
        source: 'ArchitecturePanelComponent',
        target: 'DataGridComponent',
        label: 'imports',
        importFile: 'packages/ide-workbench/src/architecture/architecture-panel.component.ts',
        importLine: 2,
        kind: 'di',
      },
      {
        id: 'tc-4',
        source: 'AppComponent',
        target: 'ThemeService',
        label: 'inject()',
        importFile: 'apps/ide/src/app/app.ts',
        importLine: 60,
        kind: 'di',
      },
    ],
  },
  externalDeps: {
    nodes: [
      {
        id: 'ext/angular-core',
        label: '@angular/core@22.3',
        kind: 'external',
        group: 'npm',
        filePath: 'package.json',
        lineNumber: 18,
        layer: 0,
      },
      {
        id: 'ext/guiexpert-table',
        label: '@guiexpert/table@1.1',
        kind: 'external',
        group: 'npm',
        filePath: 'packages/ide-workbench/package.json',
        lineNumber: 22,
        layer: 1,
      },
      {
        id: 'ext/tauri-api',
        label: '@tauri-apps/api@2.x',
        kind: 'external',
        group: 'npm',
        filePath: 'apps/ide/package.json',
        lineNumber: 15,
        layer: 1,
      },
      {
        id: 'ext/ropey',
        label: 'ropey@1.6',
        kind: 'external',
        group: 'cargo',
        filePath: 'Cargo.toml',
        lineNumber: 24,
        layer: 1,
      },
      {
        id: 'ext/legacy-xml',
        label: 'xml-sample@0.4 (CVE)',
        kind: 'external',
        group: 'cargo',
        filePath: 'Cargo.lock',
        lineNumber: 112,
        layer: 2,
        hasVulnerability: true,
      },
    ],
    edges: [
      {
        id: 'ex-1',
        source: 'ext/angular-core',
        target: 'ext/guiexpert-table',
        label: 'peer',
        importFile: 'pnpm-lock.yaml',
        importLine: 40,
        kind: 'runtime',
      },
      {
        id: 'ex-2',
        source: 'ext/tauri-api',
        target: 'ext/ropey',
        label: 'ipc',
        importFile: 'Cargo.toml',
        importLine: 18,
        kind: 'runtime',
      },
      {
        id: 'ex-3',
        source: 'ext/ropey',
        target: 'ext/legacy-xml',
        label: 'transitive',
        importFile: 'Cargo.lock',
        importLine: 112,
        isViolation: true,
        violationRule: 'cve-audit-gate',
        violationMessage: 'Transitive dependency flagged by vulnerability audit (high severity).',
        kind: 'runtime',
      },
    ],
  },
};

export function sanitizeMermaidId(raw: string): string {
  return raw.replace(/[^a-zA-Z0-9_]/g, '_');
}

export function escapeXml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}
