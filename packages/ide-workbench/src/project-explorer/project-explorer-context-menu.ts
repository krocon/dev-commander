import { ContextMenuItem, GitContextMenuShortcuts } from '@dev-commander/ui-kit';
import { buildExplorerGitSubmenu } from './project-explorer-git-menu';
import {
  DirectoryMark,
  FlatTreeRow,
  GitPathContext,
  ProjectExplorerActionEvent,
  ProjectMetadata,
  ProjectTreeNode,
} from './project-explorer.models';

export interface ExplorerHeaderOverflowDeps {
  readonly openProjects: readonly ProjectMetadata[];
  readonly activeProject: ProjectMetadata | null;
  readonly openFolder: () => void;
  readonly collapseAll: () => void;
  readonly reloadAll: () => void;
  readonly emitAction: (event: ProjectExplorerActionEvent) => void;
}

export interface ExplorerRowContextMenuDeps {
  readonly parentDir: string;
  readonly multiRoot: boolean;
  readonly gitContext: GitPathContext;
  readonly gitShortcuts: GitContextMenuShortcuts;
  readonly t: (key: string) => string;
  readonly openInlineCreate: (
    mode: 'newFile' | 'newFolder',
    parentDir: string,
    title: string,
  ) => void;
  readonly openRenamePrompt: (row: FlatTreeRow) => void;
  readonly requestDelete: (row: FlatTreeRow, permanent: boolean) => void;
  readonly copyName: (row: FlatTreeRow) => void;
  readonly copyPathReference: (row: FlatTreeRow) => void;
  readonly copyAbsolutePath: (row: FlatTreeRow) => void;
  readonly reloadDirectory: (projectId: string, parentDir: string) => void;
  readonly markDirectory: (
    projectId: string,
    relativePath: string,
    mark: DirectoryMark | null,
  ) => void;
  readonly emitAction: (event: ProjectExplorerActionEvent) => void;
}

export interface ExplorerMultiSelectionMenuDeps {
  /** Copies `text`; `summary` names it in status line and toast, e.g. "3 names". */
  readonly copyText: (text: string, summary: string) => void;
  readonly requestDelete: (rows: readonly FlatTreeRow[], permanent: boolean) => void;
}

/** Context menu for several selected rows: only actions that make sense for all of them. */
export function buildExplorerMultiSelectionMenuItems(
  rows: readonly FlatTreeRow[],
  deps: ExplorerMultiSelectionMenuDeps,
): ContextMenuItem[] {
  const count = rows.length;
  const hasProjectRoot = rows.some((row) => row.depth === 0);
  const lines = (pick: (row: FlatTreeRow) => string): string => rows.map(pick).join('\n');
  return [
    {
      id: 'explorer.multi.copyNames',
      label: 'Copy Names',
      action: () =>
        deps.copyText(
          lines((row) => row.node.name),
          `${count} names`,
        ),
    },
    {
      id: 'explorer.multi.copyRelativePaths',
      label: 'Copy Relative Paths',
      action: () =>
        deps.copyText(
          lines((row) => row.node.relativePath || '.'),
          `${count} relative paths`,
        ),
    },
    {
      id: 'explorer.multi.copyAbsolutePaths',
      label: 'Copy Absolute Paths',
      action: () =>
        deps.copyText(
          lines((row) => row.node.path),
          `${count} absolute paths`,
        ),
    },
    {
      id: 'explorer.multi.deleteTrash',
      label: `Delete ${count} Items (Move to Trash)`,
      shortcut: 'Del',
      danger: true,
      separatorBefore: true,
      disabled: hasProjectRoot,
      action: () => deps.requestDelete(rows, false),
    },
    {
      id: 'explorer.multi.deletePermanent',
      label: `Delete ${count} Items Permanently`,
      danger: true,
      disabled: hasProjectRoot,
      action: () => deps.requestDelete(rows, true),
    },
  ];
}

export function osFileManagerLabel(): string {
  if (typeof navigator === 'undefined') {
    return 'File Manager';
  }
  const ua = `${navigator.platform ?? ''} ${navigator.userAgent ?? ''}`.toLowerCase();
  if (ua.includes('mac')) {
    return 'Finder';
  }
  if (ua.includes('win')) {
    return 'Explorer';
  }
  return 'File Manager';
}

export function buildExplorerHeaderOverflowItems(
  deps: ExplorerHeaderOverflowDeps,
): ContextMenuItem[] {
  const { openProjects, activeProject } = deps;
  const items: ContextMenuItem[] = [
    {
      id: 'explorer.openFolder',
      label: 'Open Project Folder...',
      icon: 'folder-open',
      action: () => deps.openFolder(),
    },
    {
      id: 'explorer.collapseAll',
      label: 'Collapse All',
      icon: 'collapse-all',
      action: () => deps.collapseAll(),
    },
    {
      id: 'explorer.reloadAll',
      label: 'Reload from Disk',
      icon: 'refresh',
      action: () => deps.reloadAll(),
    },
  ];
  if (activeProject) {
    const rootNode: ProjectTreeNode = {
      name: activeProject.name,
      path: activeProject.rootPath,
      relativePath: '',
      isDir: true,
      isSymlink: false,
      size: 0,
      fileKind: 'directory',
      extension: null,
      isHidden: false,
      isIgnored: false,
      isExcluded: false,
      directoryMark: null,
      hasChildren: true,
    };
    items.push({
      id: 'explorer.header.closeProject',
      label:
        openProjects.length > 1
          ? `Close Project (${activeProject.name})`
          : 'Close Project / Folder',
      icon: 'close',
      separatorBefore: true,
      action: () =>
        deps.emitAction({
          kind: 'closeProject',
          projectId: activeProject.id,
          node: rootNode,
        }),
    });
    if (openProjects.length > 1) {
      items.push({
        id: 'explorer.header.closeAllProjects',
        label: 'Close All Projects',
        icon: 'close',
        action: () =>
          deps.emitAction({
            kind: 'closeAllProjects',
            projectId: activeProject.id,
            node: rootNode,
          }),
      });
    }
  }
  return items;
}

export function buildExplorerRowContextMenuItems(
  row: FlatTreeRow,
  deps: ExplorerRowContextMenuDeps,
): ContextMenuItem[] {
  const { parentDir } = deps;
  const items: ContextMenuItem[] = [
    {
      id: 'explorer.newFile',
      label: 'New File...',
      icon: '+',
      action: () =>
        deps.openInlineCreate(
          'newFile',
          parentDir,
          `New file in ${row.node.isDir ? row.node.name : 'folder'}`,
        ),
    },
    {
      id: 'explorer.newFolder',
      label: 'New Folder...',
      icon: '+',
      action: () =>
        deps.openInlineCreate(
          'newFolder',
          parentDir,
          `New folder in ${row.node.isDir ? row.node.name : 'folder'}`,
        ),
    },
    {
      id: 'explorer.rename',
      label: row.depth === 0 ? 'Rename Project...' : 'Rename...',
      shortcut: 'Shift+F6',
      separatorBefore: true,
      action: () => deps.openRenamePrompt(row),
    },
    {
      id: 'explorer.deleteTrash',
      label: 'Delete (Move to Trash)',
      shortcut: 'Del',
      danger: true,
      disabled: row.depth === 0,
      action: () => deps.requestDelete(row, false),
    },
    {
      id: 'explorer.deletePermanent',
      label: 'Delete Permanently',
      danger: true,
      disabled: row.depth === 0,
      action: () => deps.requestDelete(row, true),
    },
    {
      id: 'explorer.copyName',
      label: 'Copy Name',
      separatorBefore: true,
      action: () => deps.copyName(row),
    },
    {
      id: 'explorer.copyPath',
      label: 'Copy Relative Path',
      shortcut: 'Cmd+Shift+C',
      action: () => deps.copyPathReference(row),
    },
    {
      id: 'explorer.copyAbsolutePath',
      label: 'Copy Absolute Path',
      action: () => deps.copyAbsolutePath(row),
    },
    {
      id: 'explorer.findInFiles',
      label: 'Find in Files...',
      shortcut: 'Cmd+Shift+F',
      action: () =>
        deps.emitAction({
          kind: 'findInFiles',
          projectId: row.projectId,
          node: row.node,
        }),
    },
    {
      id: 'explorer.compareWith',
      label: 'Compare With...',
      disabled: row.node.isDir,
      action: () =>
        deps.emitAction({
          kind: 'compareWith',
          projectId: row.projectId,
          node: row.node,
        }),
    },
    {
      id: 'explorer.openInRightSplit',
      label: 'Open in Right Split',
      icon: 'split-horizontal',
      separatorBefore: true,
      disabled: row.node.isDir,
      action: () =>
        deps.emitAction({
          kind: 'openInRightSplit',
          projectId: row.projectId,
          node: row.node,
        }),
    },
    {
      id: 'explorer.openIn',
      label: 'Open In',
      icon: 'external-link',
      children: [
        {
          id: 'explorer.openInFinder',
          label: osFileManagerLabel(),
          icon: 'folder-open',
          action: () =>
            deps.emitAction({
              kind: 'openInFinder',
              projectId: row.projectId,
              node: row.node,
            }),
        },
        {
          id: 'explorer.openIn.associatedApp',
          label: 'Open in Associated Application',
          icon: 'external-link',
          action: () =>
            deps.emitAction({
              kind: 'openInAssociatedApp',
              projectId: row.projectId,
              node: row.node,
            }),
        },
        {
          id: 'explorer.openIn.pathPopup',
          label: 'Path Popup...',
          shortcut: 'Cmd+Alt+F12',
          icon: 'copy',
          action: () =>
            deps.emitAction({
              kind: 'openPathPopup',
              projectId: row.projectId,
              node: row.node,
            }),
        },
        {
          id: 'explorer.openIn.terminal',
          label: 'Terminal',
          icon: 'terminal',
          separatorBefore: true,
          action: () =>
            deps.emitAction({
              kind: 'openInTerminal',
              projectId: row.projectId,
              node: row.node,
            }),
        },
        {
          id: 'explorer.openIn.externalTerminal',
          label: 'External Terminal',
          icon: 'terminal',
          action: () =>
            deps.emitAction({
              kind: 'openInExternalTerminal',
              projectId: row.projectId,
              node: row.node,
            }),
        },
        {
          id: 'explorer.openIn.newWindow',
          label: 'New Window',
          icon: 'external-link',
          separatorBefore: true,
          disabled: row.node.isDir,
          action: () =>
            deps.emitAction({
              kind: 'openInNewWindow',
              projectId: row.projectId,
              node: row.node,
            }),
        },
        {
          id: 'explorer.openIn.gitLog',
          label: 'Git Log',
          icon: 'git-branch',
          action: () =>
            deps.emitAction({
              kind: 'gitHistory',
              projectId: row.projectId,
              node: row.node,
            }),
        },
        {
          id: 'explorer.openIn.browser',
          label: 'View in Browser',
          icon: 'globe',
          disabled: row.node.isDir,
          action: () =>
            deps.emitAction({
              kind: 'openInBrowser',
              projectId: row.projectId,
              node: row.node,
            }),
        },
      ],
    },
    {
      id: 'explorer.localHistory',
      label: 'Local History',
      icon: 'history',
      separatorBefore: true,
      children: [
        {
          id: 'explorer.localHistory.show',
          label: 'Show History...',
          icon: 'history',
          action: () =>
            deps.emitAction({
              kind: 'localHistoryShow',
              projectId: row.projectId,
              node: row.node,
            }),
        },
        {
          id: 'explorer.localHistory.showProject',
          label: 'Show Project History...',
          icon: 'folder-open',
          separatorBefore: true,
          action: () =>
            deps.emitAction({
              kind: 'localHistoryProject',
              projectId: row.projectId,
              node: row.node,
            }),
        },
        {
          id: 'explorer.localHistory.recentChanges',
          label: 'Recent Changes',
          shortcut: 'Alt+Shift+C',
          icon: 'history',
          action: () =>
            deps.emitAction({
              kind: 'localHistoryRecentChanges',
              projectId: row.projectId,
              node: row.node,
            }),
        },
        {
          id: 'explorer.localHistory.putLabel',
          label: 'Put Label...',
          icon: 'tag',
          disabled: row.node.isDir,
          action: () =>
            deps.emitAction({
              kind: 'localHistoryPutLabel',
              projectId: row.projectId,
              node: row.node,
            }),
        },
      ],
    },
    buildExplorerGitSubmenu(row, deps.gitContext, {
      t: deps.t,
      shortcuts: deps.gitShortcuts,
      emit: (kind, payload) =>
        deps.emitAction({ kind, projectId: row.projectId, node: row.node, payload }),
    }),
    {
      id: 'explorer.reload',
      label: 'Reload from Disk',
      action: () => deps.reloadDirectory(row.projectId, parentDir),
    },
  ];

  if (row.depth === 0) {
    items.push({
      id: 'explorer.closeProject',
      label: deps.multiRoot ? 'Close Project (Remove from Workspace)' : 'Close Project / Folder',
      icon: 'close',
      separatorBefore: true,
      action: () =>
        deps.emitAction({
          kind: 'closeProject',
          projectId: row.projectId,
          node: row.node,
        }),
    });
    if (deps.multiRoot) {
      items.push({
        id: 'explorer.closeOtherProjects',
        label: 'Close Other Projects',
        action: () =>
          deps.emitAction({
            kind: 'closeOtherProjects',
            projectId: row.projectId,
            node: row.node,
          }),
      });
    }
  }

  if (row.node.isDir && row.depth > 0) {
    items.push(
      {
        id: 'explorer.mark.sources',
        label: 'Mark Directory As: Sources Root',
        separatorBefore: true,
        action: () => deps.markDirectory(row.projectId, row.node.relativePath, 'sourcesRoot'),
      },
      {
        id: 'explorer.mark.tests',
        label: 'Mark Directory As: Test Sources Root',
        action: () => deps.markDirectory(row.projectId, row.node.relativePath, 'testSourcesRoot'),
      },
      {
        id: 'explorer.mark.resources',
        label: 'Mark Directory As: Resources',
        action: () => deps.markDirectory(row.projectId, row.node.relativePath, 'resources'),
      },
      {
        id: 'explorer.mark.excluded',
        label: 'Mark Directory As: Excluded',
        action: () => deps.markDirectory(row.projectId, row.node.relativePath, 'excluded'),
      },
      {
        id: 'explorer.mark.library',
        label: 'Mark Directory As: Library Root',
        action: () => deps.markDirectory(row.projectId, row.node.relativePath, 'libraryRoot'),
      },
      {
        id: 'explorer.mark.clear',
        label: 'Unmark Directory',
        disabled: row.node.directoryMark === null,
        action: () => deps.markDirectory(row.projectId, row.node.relativePath, null),
      },
    );
  }

  if (!row.node.isDir) {
    const lowerName = row.node.name.toLowerCase();
    if (
      lowerName.endsWith('.js') ||
      lowerName.endsWith('.mjs') ||
      lowerName.endsWith('.cjs') ||
      lowerName.endsWith('.ts') ||
      lowerName.endsWith('.mts') ||
      lowerName.endsWith('.cts') ||
      lowerName.endsWith('.sh') ||
      lowerName.endsWith('.py') ||
      lowerName.endsWith('.rs')
    ) {
      items.push({
        id: 'explorer.runFile',
        label: `Run '${row.node.name}'`,
        icon: 'play',
        separatorBefore: true,
        action: () =>
          deps.emitAction({
            kind: 'runFile',
            projectId: row.projectId,
            node: row.node,
          }),
      });
    }
    if (lowerName.endsWith('.html') || lowerName.endsWith('.htm')) {
      items.push({
        id: 'explorer.runHtmlServer',
        label: `Run '${row.node.name}'`,
        shortcut: 'Ctrl+Shift+R',
        separatorBefore: true,
        action: () =>
          deps.emitAction({
            kind: 'runHtmlServer',
            projectId: row.projectId,
            node: row.node,
          }),
      });
    }
    if (lowerName === 'package.json') {
      items.push({
        id: 'explorer.showNpmScripts',
        label: 'Show npm Scripts',
        separatorBefore: true,
        action: () =>
          deps.emitAction({
            kind: 'showNpmScripts',
            projectId: row.projectId,
            node: row.node,
          }),
      });
    }
  }

  return items;
}
