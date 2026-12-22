import {
  ContextMenuItem,
  GitContextMenuCommand,
  GitContextMenuShortcuts,
  GitMenuFileStatus,
  GitMenuHostingProvider,
  buildGitContextSubmenu,
} from '@dev-commander/ui-kit';
import { BufferSummary } from './editor-backend.models';
import { EditorTabActionKind } from './editor-intelligence.models';
import { IGNORE_FILE_TARGETS } from './editor-render.helper';

export interface TabContextMenuCallbacks {
  readonly orderedBuffers: readonly BufferSummary[];
  readonly hasClosedTabs: boolean;
  readonly isReadOnly: boolean;
  readonly isTabPinned: (bufferId: string) => boolean;
  readonly hasFileTypeOverride: (bufferId: string) => boolean;
  readonly isTabIgnoredInFile: (tab: BufferSummary, ignoreFile: string) => boolean;
  readonly closeTab: (bufferId: string) => void;
  readonly closeOtherTabs: (bufferId: string) => void;
  readonly closeAllTabs: () => void;
  readonly closeTabsToLeft: (bufferId: string) => void;
  readonly closeTabsToRight: (bufferId: string) => void;
  readonly closeSavedTabs: () => void;
  readonly closeUnmodifiedTabs: (tab: BufferSummary) => void;
  readonly closeIgnoredTabs: (tab: BufferSummary) => void;
  readonly reopenClosedTab: () => void;
  readonly openSplitForTab: (tabId: string, direction: 'horizontal' | 'vertical') => void;
  readonly splitAndMove: (tab: BufferSummary, direction: 'horizontal' | 'vertical') => void;
  readonly pinTab: (bufferId: string) => void;
  readonly toggleReadOnly: () => void;
  readonly openFileTypePicker: (bufferId: string) => void;
  readonly revertFileTypeOverride: (bufferId: string) => void;
  readonly toggleIgnoreFileForTab: (tab: BufferSummary, ignoreFile: string) => void;
  readonly emitTabAction: (
    action: EditorTabActionKind,
    tab: BufferSummary,
    payload?: string,
  ) => void;
  /** Pre-built `Git >` submenu (see `buildEditorGitSubmenu`); omitted hosts show none. */
  readonly gitMenu?: ContextMenuItem;
}

/** Git facts about one file, supplied by the host that knows the repository. */
export interface EditorGitContext {
  readonly isGitRepo: boolean;
  readonly isRepoRoot: boolean;
  readonly relativePath: string;
  readonly gitStatus: GitMenuFileStatus;
  readonly hasStagedChanges: boolean;
  readonly hasUnstagedChanges: boolean;
  readonly hasUntrackedChanges: boolean;
  /** Repository facts of the menu groups 3 to 7 (stash, remotes, hosting). */
  readonly stashCount?: number;
  readonly remoteCount?: number;
  readonly repoHasLocalChanges?: boolean;
  readonly repoHasCommits?: boolean;
  readonly hostingProvider?: GitMenuHostingProvider | null;
}

export type EditorGitContextResolver = (path: string | null) => EditorGitContext | null;

export interface EditorGitMenuDeps {
  readonly surface: 'tab' | 'editor';
  /** `null` when the host has no Git integration: repository commands are disabled. */
  readonly context: EditorGitContext | null;
  readonly hasSelection: boolean;
  readonly showInlineBlame: boolean;
  readonly t: (key: string) => string;
  readonly shortcuts?: GitContextMenuShortcuts;
  readonly toggleInlineBlame: () => void;
  readonly emit: (action: EditorTabActionKind, payload?: string) => void;
}

/** Builds the `Git >` submenu of an editor tab or the editor canvas from the shared builder. */
export function buildEditorGitSubmenu(
  tab: Pick<BufferSummary, 'title' | 'path'>,
  deps: EditorGitMenuDeps,
): ContextMenuItem {
  const run = (command: GitContextMenuCommand): void => {
    switch (command) {
      case 'commit':
        return deps.emit('gitCommitFile');
      case 'add':
        return deps.emit('gitAdd');
      case 'addToGitignore':
        return deps.emit('addToIgnoreFile', '.gitignore');
      case 'removeFromGitignore':
        return deps.emit('removeFromIgnoreFile', '.gitignore');
      case 'blame':
        deps.toggleInlineBlame();
        return deps.emit('gitAnnotateBlame');
      case 'showDiff':
        return deps.emit('gitShowDiff');
      case 'compareWithRevision':
        return deps.emit('gitCompareWithRevision');
      case 'compareWithBranchOrTag':
        return deps.emit('gitCompareWithBranch');
      case 'showCurrentRevision':
        return deps.emit('gitShowCurrentRevision');
      case 'showHistory':
        return deps.emit('gitShowHistory');
      case 'showHistorySelection':
        return deps.emit('gitShowHistorySelection');
      case 'rollback':
        return deps.emit('gitRollback');
      default:
        return deps.emit('gitCommand', command);
    }
  };
  const context = deps.context;
  return buildGitContextSubmenu(
    {
      surface: deps.surface,
      isGitRepo: context?.isGitRepo ?? false,
      isDir: false,
      isRepoRoot: context?.isRepoRoot ?? false,
      isDotGitignore: tab.title.toLowerCase() === '.gitignore',
      fileName: tab.title,
      relativePath: context?.relativePath ?? '',
      gitStatus: context?.gitStatus ?? 'clean',
      hasStagedChanges: context?.hasStagedChanges ?? false,
      hasUnstagedChanges: context?.hasUnstagedChanges ?? false,
      hasUntrackedChanges: context?.hasUntrackedChanges ?? false,
      hasSelection: deps.hasSelection,
      showInlineBlame: deps.showInlineBlame,
      stashCount: context?.stashCount,
      remoteCount: context?.remoteCount,
      repoHasLocalChanges: context?.repoHasLocalChanges,
      repoHasCommits: context?.repoHasCommits,
      hostingProvider: context?.hostingProvider,
    },
    { t: deps.t, shortcuts: deps.shortcuts, run },
  );
}

export interface EditorContextMenuCallbacks {
  readonly goToDefinition?: () => void;
  readonly openPeekDefinition: () => void;
  readonly openInlineRename: () => void;
  readonly toggleCodeActions: () => void;
  readonly createJsDocComment?: () => void;
  readonly cutSelection: () => void;
  readonly copySelection: () => void;
  readonly pasteFromClipboard: () => void;
  readonly openClipboardHistory: () => void;
  /** `Compare with Clipboard` (Prompt 036); omitted (no host / no text buffer): no entry. */
  readonly compareWithClipboard?: () => void;
  /** Localized label of the `Compare with Clipboard` entry. */
  readonly compareWithClipboardLabel?: string;
  readonly foldAll: () => void;
  readonly unfoldAll: () => void;
  readonly hasSelection?: boolean;
  readonly onLocalHistoryShow?: () => void;
  readonly onLocalHistoryShowSelection?: () => void;
  readonly onLocalHistoryShowProject?: () => void;
  readonly onLocalHistoryRecentChanges?: () => void;
  readonly onLocalHistoryPutLabel?: () => void;
  /** Pre-built `Git >` submenu (see `buildEditorGitSubmenu`); omitted hosts show none. */
  readonly gitMenu?: ContextMenuItem;
  /** Pre-built `Bookmarks >` submenu for the editor popup menu. */
  readonly bookmarksMenu?: ContextMenuItem;
  readonly onNewAgentTaskFromSelection?: () => void;
}

export function buildTabContextMenu(
  tab: BufferSummary,
  cb: TabContextMenuCallbacks,
): ContextMenuItem[] {
  const ordered = cb.orderedBuffers;
  const tabIdx = ordered.findIndex((b) => b.id === tab.id);
  const hasLeft = tabIdx > 0 && ordered.slice(0, tabIdx).some((b) => !cb.isTabPinned(b.id));
  const hasRight = tabIdx >= 0 && ordered.slice(tabIdx + 1).some((b) => !cb.isTabPinned(b.id));
  const hasOthers = ordered.some((b) => b.id !== tab.id && !cb.isTabPinned(b.id));
  const normalizedPath = (tab.path ?? tab.title).replace(/\\/g, '/').toLowerCase();
  const isPackageJson =
    tab.title.toLowerCase() === 'package.json' || normalizedPath.endsWith('/package.json');
  const prettierIgnored = cb.isTabIgnoredInFile(tab, '.prettierignore');

  const items: ContextMenuItem[] = [
    {
      id: 'tab.close',
      label: 'Close',
      shortcut: 'Cmd+W',
      icon: 'close',
      action: () => cb.closeTab(tab.id),
    },
    {
      id: 'tab.closeOthers',
      label: 'Close Other Tabs',
      disabled: !hasOthers,
      action: () => cb.closeOtherTabs(tab.id),
    },
    {
      id: 'tab.closeAll',
      label: 'Close All Tabs',
      action: () => cb.closeAllTabs(),
    },
    {
      id: 'tab.closeLeft',
      label: 'Close Tabs to the Left',
      icon: 'arrow-left',
      disabled: !hasLeft,
      action: () => cb.closeTabsToLeft(tab.id),
    },
    {
      id: 'tab.closeRight',
      label: 'Close Tabs to the Right',
      icon: 'arrow-right',
      disabled: !hasRight,
      action: () => cb.closeTabsToRight(tab.id),
    },
    {
      id: 'tab.closeSaved',
      label: 'Close Saved Tabs',
      icon: 'save',
      action: () => cb.closeSavedTabs(),
    },
    {
      id: 'tab.closeUnmodified',
      label: 'Close Unmodified Tabs',
      icon: 'check-circle',
      action: () => cb.closeUnmodifiedTabs(tab),
    },
    {
      id: 'tab.closeIgnored',
      label: 'Close Ignored',
      icon: 'eye-off',
      action: () => cb.closeIgnoredTabs(tab),
    },
    {
      id: 'tab.reopen',
      label: 'Reopen Closed Tab',
      shortcut: 'Cmd+Shift+T',
      icon: 'undo',
      disabled: !cb.hasClosedTabs,
      action: () => cb.reopenClosedTab(),
    },
    {
      id: 'tab.copyPathRef',
      label: 'Copy Path/Reference...',
      shortcut: 'Cmd+Shift+C',
      icon: 'copy',
      separatorBefore: true,
      action: () => cb.emitTabAction('copyPathReference', tab),
    },
    {
      id: 'tab.splitRight',
      label: 'Split Right',
      icon: 'split-horizontal',
      separatorBefore: true,
      action: () => cb.openSplitForTab(tab.id, 'horizontal'),
    },
    {
      id: 'tab.splitDown',
      label: 'Split Down',
      icon: 'split-vertical',
      action: () => cb.openSplitForTab(tab.id, 'vertical'),
    },
    {
      id: 'tab.splitMoveRight',
      label: 'Split and Move Right',
      icon: 'split-horizontal',
      action: () => cb.splitAndMove(tab, 'horizontal'),
    },
    {
      id: 'tab.splitMoveDown',
      label: 'Split and Move Down',
      icon: 'split-vertical',
      action: () => cb.splitAndMove(tab, 'vertical'),
    },
    {
      id: 'tab.pin',
      label: cb.isTabPinned(tab.id) ? 'Unpin Tab' : 'Pin Tab',
      icon: 'pin',
      separatorBefore: true,
      action: () => cb.pinTab(tab.id),
    },
    {
      id: 'tab.readOnly',
      label: cb.isReadOnly ? 'Disable Read-Only Mode' : 'Make File Read-Only',
      icon: cb.isReadOnly ? 'unlock' : 'lock',
      checked: cb.isReadOnly,
      action: () => cb.toggleReadOnly(),
    },
    {
      id: 'tab.openNewWindow',
      label: 'Open Tab in New Window',
      shortcut: 'Shift+F4',
      icon: 'external-link',
      action: () => cb.emitTabAction('openInNewWindow', tab),
    },
    {
      id: 'tab.configureTabs',
      label: 'Configure Editor Tabs...',
      icon: 'settings',
      action: () => cb.emitTabAction('configureEditorTabs', tab),
    },
    {
      id: 'tab.bookmarks',
      label: 'Bookmarks',
      icon: 'bookmark',
      separatorBefore: true,
      children: [
        {
          id: 'tab.bookmarks.toggle',
          label: 'Toggle File Bookmark',
          icon: 'bookmark',
          action: () => cb.emitTabAction('toggleFileBookmark', tab),
        },
        {
          id: 'tab.bookmarks.show',
          label: 'Show Bookmarks',
          icon: 'list-tree',
          action: () => cb.emitTabAction('showBookmarks', tab),
        },
      ],
    },
    {
      id: 'tab.overrideFileType',
      label: 'Override File Type...',
      icon: 'file-code',
      badge: cb.hasFileTypeOverride(tab.id) ? tab.language : undefined,
      action: () => cb.openFileTypePicker(tab.id),
    },
  ];

  if (cb.hasFileTypeOverride(tab.id)) {
    items.push({
      id: 'tab.revertFileType',
      label: 'Revert File Type Override',
      icon: 'undo',
      action: () => cb.revertFileTypeOverride(tab.id),
    });
  }

  items.push(
    {
      id: 'tab.openExternalTerm',
      label: 'Open in External Terminal',
      icon: 'terminal',
      separatorBefore: true,
      action: () => cb.emitTabAction('openInExternalTerminal', tab),
    },
    {
      id: 'tab.setDefaultExternalTermDir',
      label: 'Set as Default Directory for External Terminal',
      icon: 'folder',
      action: () => cb.emitTabAction('setDefaultExternalTerminalDir', tab),
    },
    {
      id: 'tab.openIn',
      label: 'Open In',
      icon: 'external-link',
      children: [
        {
          id: 'tab.openIn.fileManager',
          label: 'File Manager',
          icon: 'folder-open',
          action: () => cb.emitTabAction('openInFileManager', tab),
        },
        {
          id: 'tab.openIn.builtInTerminal',
          label: 'Built-in Terminal',
          icon: 'terminal',
          action: () => cb.emitTabAction('openInBuiltInTerminal', tab),
        },
        {
          id: 'tab.openIn.externalTerminal',
          label: 'External Terminal',
          icon: 'terminal',
          action: () => cb.emitTabAction('openInExternalTerminalSub', tab),
        },
        {
          id: 'tab.openIn.projectView',
          label: 'Project View',
          icon: 'folder',
          action: () => cb.emitTabAction('openInProjectView', tab),
        },
        {
          id: 'tab.openIn.structureView',
          label: 'Structure View',
          icon: 'structure',
          action: () => cb.emitTabAction('openInStructureView', tab),
        },
        {
          id: 'tab.openIn.gitLog',
          label: 'Git Log',
          icon: 'git-branch',
          action: () => cb.emitTabAction('openInGitLog', tab),
        },
        {
          id: 'tab.openIn.defaultBrowser',
          label: 'Default Browser',
          icon: 'globe',
          action: () => cb.emitTabAction('openInDefaultBrowser', tab),
        },
      ],
    },
    {
      id: 'tab.localHistory',
      label: 'Local History',
      icon: 'history',
      children: [
        {
          id: 'tab.localHistory.show',
          label: 'Show History...',
          icon: 'history',
          action: () => cb.emitTabAction('localHistoryShow', tab),
        },
        {
          id: 'tab.localHistory.showProject',
          label: 'Show Project History...',
          icon: 'folder-open',
          separatorBefore: true,
          action: () => cb.emitTabAction('localHistoryShowProject', tab),
        },
        {
          id: 'tab.localHistory.recentChanges',
          label: 'Recent Changes',
          shortcut: 'Alt+Shift+C',
          icon: 'history',
          action: () => cb.emitTabAction('localHistoryRecentChanges', tab),
        },
        {
          id: 'tab.localHistory.putLabel',
          label: 'Put Label...',
          icon: 'tag',
          action: () => cb.emitTabAction('localHistoryPutLabel', tab),
        },
      ],
    },
    ...(cb.gitMenu ? [cb.gitMenu] : []),
    {
      id: 'tab.renameFile',
      label: 'Rename File...',
      shortcut: 'Shift+F6',
      icon: 'edit',
      action: () => cb.emitTabAction('renameFile', tab),
    },
  );

  if (isPackageJson) {
    items.push(
      {
        id: 'tab.pkg.scripts',
        label: 'Show npm Scripts',
        icon: 'package',
        separatorBefore: true,
        action: () => cb.emitTabAction('showNpmScripts', tab),
      },
      {
        id: 'tab.pkg.install',
        label: "Run 'pnpm install'",
        icon: 'play',
        action: () => cb.emitTabAction('runPackageInstall', tab, 'pnpm'),
      },
    );
  }

  items.push(
    {
      id: 'tab.ignore.prettier',
      label: prettierIgnored ? 'Remove from .prettierignore file' : 'Add to .prettierignore file',
      icon: 'eye-off',
      separatorBefore: true,
      action: () => cb.toggleIgnoreFileForTab(tab, '.prettierignore'),
    },
    {
      id: 'tab.ignore.submenu',
      label: 'Add to ignore file (unignore)',
      icon: 'filter',
      children: IGNORE_FILE_TARGETS.map((ignoreFile) => ({
        id: `tab.ignore.${ignoreFile}`,
        label: ignoreFile,
        checked: cb.isTabIgnoredInFile(tab, ignoreFile),
        action: () => cb.toggleIgnoreFileForTab(tab, ignoreFile),
      })),
    },
    {
      id: 'tab.createGist',
      label: 'Create Gist...',
      icon: 'share',
      separatorBefore: true,
      action: () => cb.emitTabAction('createGist', tab),
    },
  );

  return items;
}

export function buildEditorContextMenu(cb: EditorContextMenuCallbacks): ContextMenuItem[] {
  return [
    ...(cb.goToDefinition
      ? [
          {
            id: 'ed.goToDefinition',
            label: 'Go to Declaration',
            shortcut: 'Cmd+B',
            icon: 'arrow-right',
            action: () => cb.goToDefinition?.(),
          } satisfies ContextMenuItem,
        ]
      : []),
    {
      id: 'ed.peek',
      label: 'Peek Definition / References',
      shortcut: 'Alt+Shift+F12',
      icon: 'eye',
      action: () => cb.openPeekDefinition(),
    },
    {
      id: 'ed.rename',
      label: 'Rename Symbol...',
      shortcut: 'F2',
      icon: 'edit',
      action: () => cb.openInlineRename(),
    },
    {
      id: 'ed.actions',
      label: 'Quick Fix / Code Actions...',
      shortcut: 'Cmd+.',
      icon: 'lightbulb',
      action: () => cb.toggleCodeActions(),
    },
    ...(cb.createJsDocComment
      ? [
          {
            id: 'ed.createJsDoc',
            label: 'Create JSDoc Comment',
            icon: 'file-code',
            action: () => cb.createJsDocComment?.(),
          } satisfies ContextMenuItem,
        ]
      : []),
    {
      id: 'ed.cut',
      label: 'Cut',
      shortcut: 'Cmd+X',
      icon: 'cut',
      separatorBefore: true,
      action: () => cb.cutSelection(),
    },
    {
      id: 'ed.copy',
      label: 'Copy',
      shortcut: 'Cmd+C',
      icon: 'copy',
      action: () => cb.copySelection(),
    },
    {
      id: 'ed.paste',
      label: 'Paste',
      shortcut: 'Cmd+V',
      icon: 'paste',
      action: () => cb.pasteFromClipboard(),
    },
    {
      id: 'ed.pasteHistory',
      label: 'Paste from History...',
      shortcut: 'Cmd+Shift+V',
      icon: 'history',
      action: () => cb.openClipboardHistory(),
    },
    ...(cb.onLocalHistoryShow || cb.onLocalHistoryShowProject || cb.onLocalHistoryPutLabel
      ? [
          {
            id: 'ed.localHistory',
            label: 'Local History',
            icon: 'history',
            separatorBefore: true,
            children: [
              {
                id: 'ed.localHistory.show',
                label: 'Show History...',
                icon: 'history',
                disabled: !cb.onLocalHistoryShow,
                action: () => cb.onLocalHistoryShow?.(),
              },
              {
                id: 'ed.localHistory.showSelection',
                label: 'Show History for Selection...',
                icon: 'history',
                disabled: !cb.hasSelection || !cb.onLocalHistoryShowSelection,
                action: () => cb.onLocalHistoryShowSelection?.(),
              },
              {
                id: 'ed.localHistory.showProject',
                label: 'Show Project History...',
                icon: 'folder-open',
                separatorBefore: true,
                disabled: !cb.onLocalHistoryShowProject,
                action: () => cb.onLocalHistoryShowProject?.(),
              },
              {
                id: 'ed.localHistory.recentChanges',
                label: 'Recent Changes',
                shortcut: 'Alt+Shift+C',
                icon: 'history',
                disabled: !cb.onLocalHistoryRecentChanges,
                action: () => cb.onLocalHistoryRecentChanges?.(),
              },
              {
                id: 'ed.localHistory.putLabel',
                label: 'Put Label...',
                icon: 'tag',
                disabled: !cb.onLocalHistoryPutLabel,
                action: () => cb.onLocalHistoryPutLabel?.(),
              },
            ],
          } satisfies ContextMenuItem,
        ]
      : []),
    ...(cb.gitMenu ? [cb.gitMenu] : []),
    ...(cb.compareWithClipboard
      ? [
          {
            id: 'ed.compareClip',
            label: cb.compareWithClipboardLabel ?? 'Compare with Clipboard',
            icon: 'git-diff',
            separatorBefore: true,
            action: () => cb.compareWithClipboard?.(),
          } satisfies ContextMenuItem,
        ]
      : []),
    ...(cb.bookmarksMenu ? [cb.bookmarksMenu] : []),
    ...(cb.onNewAgentTaskFromSelection
      ? [
          {
            id: 'ed.newAgentTaskFromSelection',
            label: 'New Agent Task from Selection...',
            icon: 'bot',
            separatorBefore: true,
            action: () => cb.onNewAgentTaskFromSelection?.(),
          } satisfies ContextMenuItem,
        ]
      : []),
    {
      id: 'ed.foldAll',
      label: 'Fold All',
      icon: 'collapse-all',
      separatorBefore: true,
      action: () => cb.foldAll(),
    },
    {
      id: 'ed.unfoldAll',
      label: 'Unfold All',
      icon: 'expand-all',
      action: () => cb.unfoldAll(),
    },
  ];
}
