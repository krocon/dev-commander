import { ActionDefinition } from './action-catalog.models';

function buildGoToBookmarkAction(digit: number): ActionDefinition {
  const hasDefaultShortcut = digit >= 1 && digit <= 9;
  const chord = hasDefaultShortcut ? `Ctrl+${digit}` : '';
  return {
    id: `navigate.goToBookmark.${digit}`,
    title: `Go to Bookmark ${digit}`,
    category: 'Navigate',
    when: 'global',
    shortcuts: hasDefaultShortcut
      ? {
          'webstorm-macos': chord,
          'webstorm-win-linux': chord,
          vscode: chord,
        }
      : {},
  };
}

/** IntelliJ-style anonymous and mnemonic bookmark actions (Design 039). */
export const BOOKMARK_ACTIONS: readonly ActionDefinition[] = [
  {
    id: 'edit.bookmarks',
    title: 'Toggle Bookmark',
    category: 'Edit',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'F3', 'webstorm-win-linux': 'F11', vscode: '' },
    separatorBefore: true,
  },
  {
    id: 'edit.toggleBookmarkWithMnemonic',
    title: 'Toggle Bookmark with Mnemonic...',
    category: 'Edit',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+F3',
      'webstorm-win-linux': 'Ctrl+F11',
      vscode: 'Ctrl+Alt+K',
    },
  },
  {
    id: 'navigate.showBookmarks',
    title: 'Show Bookmarks...',
    category: 'Navigate',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Cmd+F3',
      'webstorm-win-linux': 'Alt+Shift+F11',
      vscode: 'Alt+Shift+F11',
    },
    separatorBefore: true,
  },
  buildGoToBookmarkAction(0),
  buildGoToBookmarkAction(1),
  buildGoToBookmarkAction(2),
  buildGoToBookmarkAction(3),
  buildGoToBookmarkAction(4),
  buildGoToBookmarkAction(5),
  buildGoToBookmarkAction(6),
  buildGoToBookmarkAction(7),
  buildGoToBookmarkAction(8),
  buildGoToBookmarkAction(9),
  {
    id: 'navigate.nextBookmark',
    title: 'Next Bookmark',
    category: 'Navigate',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'navigate.previousBookmark',
    title: 'Previous Bookmark',
    category: 'Navigate',
    when: 'global',
    shortcuts: {},
  },
];
