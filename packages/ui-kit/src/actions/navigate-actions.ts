import { ActionDefinition } from './action-catalog.models';

/** Built-in Navigate menu actions (files, symbols, declarations, hierarchies). */
export const NAVIGATE_ACTIONS: readonly ActionDefinition[] = [
  // --- Navigate ---
  {
    id: 'navigate.goToFile',
    title: 'Go to File...',
    category: 'Navigate',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+O',
      'webstorm-win-linux': 'Ctrl+Shift+N',
      vscode: 'Cmd+P',
    },
  },
  {
    id: 'navigate.goToSymbol',
    title: 'Go to Symbol...',
    category: 'Navigate',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Alt+Cmd+O',
      'webstorm-win-linux': 'Ctrl+Alt+Shift+N',
      vscode: 'Cmd+T',
    },
  },
  {
    id: 'navigate.goToLine',
    title: 'Go to Line:Column...',
    category: 'Navigate',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Cmd+L', 'webstorm-win-linux': 'Ctrl+G', vscode: 'Ctrl+G' },
  },
  {
    id: 'navigate.recentFiles',
    title: 'Recent Files',
    category: 'Navigate',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+E', 'webstorm-win-linux': 'Ctrl+E', vscode: '' },
  },
  {
    id: 'navigate.recentLocations',
    title: 'Recent Locations',
    category: 'Navigate',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+E',
      'webstorm-win-linux': 'Ctrl+Shift+E',
      vscode: '',
    },
  },
  {
    id: 'navigate.switcher',
    title: 'IDE Switcher (Tabs & Tool Windows)',
    category: 'Navigate',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Ctrl+Tab',
      'webstorm-win-linux': 'Ctrl+Tab',
      vscode: 'Ctrl+Tab',
    },
  },
  {
    id: 'navigate.goToDeclaration',
    title: 'Go to Declaration',
    category: 'Navigate',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Cmd+B',
      'webstorm-win-linux': 'Ctrl+B',
      vscode: 'F12',
    },
  },
  {
    id: 'navigate.goToTypeDefinition',
    title: 'Go to Type Definition',
    category: 'Navigate',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'navigate.goToImplementation',
    title: 'Go to Implementation(s)',
    category: 'Navigate',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Opt+Cmd+B',
      'webstorm-win-linux': 'Ctrl+Alt+B',
      vscode: 'Cmd+F12',
    },
  },
  {
    id: 'navigate.callHierarchy',
    title: 'Call Hierarchy',
    category: 'Navigate',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Ctrl+Opt+H',
      'webstorm-win-linux': 'Ctrl+Alt+H',
      vscode: 'Shift+Alt+H',
    },
  },
  {
    id: 'navigate.typeHierarchy',
    title: 'Type Hierarchy',
    category: 'Navigate',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Ctrl+H',
      'webstorm-win-linux': 'Ctrl+H',
      vscode: '',
    },
  },
  {
    id: 'navigate.goToRelatedFile',
    title: 'Go to Related File (Test <-> Implementation)',
    category: 'Navigate',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+T',
      'webstorm-win-linux': 'Ctrl+Shift+T',
      vscode: '',
    },
  },
  {
    id: 'navigate.repeatLastCommand',
    title: 'Repeat Last Command',
    category: 'Navigate',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+.',
      'webstorm-win-linux': 'Ctrl+Shift+.',
      vscode: '',
    },
  },
];
