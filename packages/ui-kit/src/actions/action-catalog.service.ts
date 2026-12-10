import { Injectable, computed, signal } from '@angular/core';
import { ActionCategory, ActionDefinition } from './action-catalog.models';

export * from './action-catalog.models';

export const BUILTIN_ACTIONS: readonly ActionDefinition[] = [
  // --- File (img_main_menu_file.png) ---
  {
    id: 'file.new',
    title: 'New...',
    category: 'File',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+N', 'webstorm-win-linux': 'Ctrl+N', vscode: 'Cmd+N' },
  },
  {
    id: 'file.open',
    title: 'Open...',
    category: 'File',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+O', 'webstorm-win-linux': 'Ctrl+O', vscode: 'Cmd+O' },
  },
  {
    id: 'file.attachProject',
    title: 'Attach Project...',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.recentProjects',
    title: 'Recent Projects',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.saveAll',
    title: 'Save All',
    category: 'File',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+S', 'webstorm-win-linux': 'Ctrl+S', vscode: 'Cmd+S' },
    separatorBefore: true,
  },
  {
    id: 'file.saveAs',
    title: 'Save As...',
    category: 'File',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+S',
      'webstorm-win-linux': 'Ctrl+Shift+S',
      vscode: 'Shift+Cmd+S',
    },
  },
  {
    id: 'file.reloadAllFromDisk',
    title: 'Reload All from Disk',
    category: 'File',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Alt+Cmd+Y', 'webstorm-win-linux': 'Ctrl+Alt+Y', vscode: '' },
  },
  {
    id: 'file.closeProject',
    title: 'Close Project',
    category: 'File',
    when: 'global',
    shortcuts: {},
    separatorBefore: true,
  },
  {
    id: 'file.closeOtherProjects',
    title: 'Close Other Projects',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.closeAllProjects',
    title: 'Close All Projects',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.renameProject',
    title: 'Rename Project...',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.properties',
    title: 'File Properties (Encoding / Line Separator)',
    category: 'File',
    when: 'editor',
    shortcuts: {},
    separatorBefore: true,
  },
  {
    id: 'file.localHistory',
    title: 'Local History: Show History...',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.localHistorySelection',
    title: 'Local History: Show History for Selection...',
    category: 'File',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'file.localHistoryProject',
    title: 'Local History: Show Project History...',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.recentChanges',
    title: 'Local History: Recent Changes',
    category: 'File',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Alt+Shift+C',
      'webstorm-win-linux': 'Alt+Shift+C',
      vscode: 'Alt+Shift+C',
    },
  },
  {
    id: 'file.localHistoryPutLabel',
    title: 'Local History: Put Label...',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.repairIde',
    title: 'Repair IDE / Invalidate Caches...',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.openWorkspaceFile',
    title: 'Open Multi-Root Workspace (.dc-workspace)...',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.createGist',
    title: 'Create Gist...',
    category: 'File',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'file.manageSettings',
    title: 'Manage IDE Settings (Import / Export)',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.powerSaveMode',
    title: 'Power Save Mode',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.settingsSync',
    title: 'Settings Sync...',
    category: 'File',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'file.settings',
    title: 'Settings...',
    category: 'File',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+,', 'webstorm-win-linux': 'Ctrl+Alt+S', vscode: 'Cmd+,' },
    separatorBefore: true,
  },

  // --- Edit (img_main_menu_edit.png) ---
  {
    id: 'edit.undo',
    title: 'Undo',
    category: 'Edit',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Cmd+Z', 'webstorm-win-linux': 'Ctrl+Z', vscode: 'Cmd+Z' },
  },
  {
    id: 'edit.redo',
    title: 'Redo',
    category: 'Edit',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+Z',
      'webstorm-win-linux': 'Ctrl+Shift+Z',
      vscode: 'Shift+Cmd+Z',
    },
  },
  {
    id: 'edit.cut',
    title: 'Cut',
    category: 'Edit',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Cmd+X', 'webstorm-win-linux': 'Ctrl+X', vscode: 'Cmd+X' },
    separatorBefore: true,
  },
  {
    id: 'edit.copy',
    title: 'Copy',
    category: 'Edit',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+C', 'webstorm-win-linux': 'Ctrl+C', vscode: 'Cmd+C' },
  },
  {
    id: 'edit.copyPlain',
    title: 'Copy as Plain Text',
    category: 'Edit',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'edit.copyPathReference',
    title: 'Copy Path / Reference...',
    category: 'Edit',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+C',
      'webstorm-win-linux': 'Ctrl+Shift+C',
      vscode: 'Alt+Cmd+C',
    },
  },
  {
    id: 'edit.paste',
    title: 'Paste',
    category: 'Edit',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Cmd+V', 'webstorm-win-linux': 'Ctrl+V', vscode: 'Cmd+V' },
  },
  { id: 'edit.delete', title: 'Delete', category: 'Edit', when: 'global', shortcuts: {} },
  {
    id: 'edit.find',
    title: 'Find...',
    category: 'Edit',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Cmd+F', 'webstorm-win-linux': 'Ctrl+F', vscode: 'Cmd+F' },
    separatorBefore: true,
  },
  {
    id: 'edit.replace',
    title: 'Replace...',
    category: 'Edit',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Cmd+R', 'webstorm-win-linux': 'Ctrl+R', vscode: 'Alt+Cmd+F' },
  },
  {
    id: 'edit.findInFiles',
    title: 'Find in Files...',
    category: 'Edit',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+F',
      'webstorm-win-linux': 'Ctrl+Shift+F',
      vscode: 'Shift+Cmd+F',
    },
  },
  {
    id: 'edit.replaceInFiles',
    title: 'Replace in Files...',
    category: 'Edit',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+R',
      'webstorm-win-linux': 'Ctrl+Shift+R',
      vscode: 'Shift+Cmd+H',
    },
  },
  {
    id: 'edit.findUsages',
    title: 'Find Usages',
    category: 'Edit',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Alt+F7', 'webstorm-win-linux': 'Alt+F7', vscode: 'Shift+F12' },
  },
  {
    id: 'edit.searchInSelection',
    title: 'Search in Selection',
    category: 'Edit',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'edit.selectAll',
    title: 'Select All',
    category: 'Edit',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Cmd+A', 'webstorm-win-linux': 'Ctrl+A', vscode: 'Cmd+A' },
    separatorBefore: true,
  },
  {
    id: 'edit.addCaretsToLineEnds',
    title: 'Add Carets to Ends of Selected Lines',
    category: 'Edit',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+Shift+G',
      'webstorm-win-linux': 'Alt+Shift+G',
      vscode: 'Alt+Shift+I',
    },
  },
  {
    id: 'edit.extendSelection',
    title: 'Extend Selection',
    category: 'Edit',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+ArrowUp',
      'webstorm-win-linux': 'Ctrl+W',
      vscode: 'Ctrl+Shift+ArrowRight',
    },
  },
  {
    id: 'edit.shrinkSelection',
    title: 'Shrink Selection',
    category: 'Edit',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+ArrowDown',
      'webstorm-win-linux': 'Ctrl+Shift+W',
      vscode: 'Ctrl+Shift+ArrowLeft',
    },
  },
  {
    id: 'edit.toggleCase',
    title: 'Toggle Case',
    category: 'Edit',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+U',
      'webstorm-win-linux': 'Ctrl+Shift+U',
      vscode: '',
    },
    separatorBefore: true,
  },
  {
    id: 'edit.joinLines',
    title: 'Join Lines',
    category: 'Edit',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Ctrl+Shift+J',
      'webstorm-win-linux': 'Ctrl+Shift+J',
      vscode: '',
    },
  },
  {
    id: 'edit.duplicateLine',
    title: 'Duplicate Line or Selection',
    category: 'Edit',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Cmd+D',
      'webstorm-win-linux': 'Ctrl+D',
      vscode: 'Alt+Shift+ArrowDown',
    },
  },
  { id: 'edit.sortLines', title: 'Sort Lines', category: 'Edit', when: 'editor', shortcuts: {} },
  {
    id: 'edit.reverseLines',
    title: 'Reverse Lines',
    category: 'Edit',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'edit.transposeLines',
    title: 'Transpose Lines',
    category: 'Edit',
    when: 'editor',
    shortcuts: {},
  },
  { id: 'edit.indent', title: 'Indent Selection', category: 'Edit', when: 'editor', shortcuts: {} },
  {
    id: 'edit.unindent',
    title: 'Unindent Line or Selection',
    category: 'Edit',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'edit.convertIndents',
    title: 'Convert Indents (Spaces / Tabs)',
    category: 'Edit',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'edit.bookmarks',
    title: 'Toggle Bookmark',
    category: 'Edit',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'F3', 'webstorm-win-linux': 'F11', vscode: '' },
    separatorBefore: true,
  },
  {
    id: 'edit.encodeXmlHtml',
    title: 'Encode XML/HTML Special Characters',
    category: 'Edit',
    when: 'editor',
    shortcuts: {},
  },

  // --- View ---
  {
    id: 'view.commandPalette',
    title: 'Search Everywhere / Command Palette',
    category: 'View',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+P',
      'webstorm-win-linux': 'Ctrl+Shift+P',
      vscode: 'Shift+Cmd+P',
    },
  },
  {
    id: 'view.searchEverywhere',
    title: 'Search Everywhere (Double-Shift)',
    category: 'View',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Double-Shift',
      'webstorm-win-linux': 'Double-Shift',
      vscode: 'Double-Shift',
    },
  },
  {
    id: 'view.toggleProject',
    title: 'Toggle Project Tool Window',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+1', 'webstorm-win-linux': 'Alt+1', vscode: 'Cmd+B' },
    separatorBefore: true,
  },
  {
    id: 'view.toggleStructure',
    title: 'Toggle Structure Tool Window',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+7', 'webstorm-win-linux': 'Alt+7', vscode: '' },
  },
  {
    id: 'view.toggleGit',
    title: 'Toggle Git Tool Window',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+9', 'webstorm-win-linux': 'Alt+9', vscode: '' },
  },
  {
    id: 'view.toggleTerminal',
    title: 'Toggle Terminal',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Alt+F12', 'webstorm-win-linux': 'Alt+F12', vscode: 'Ctrl+`' },
  },
  {
    id: 'view.toggleBottomPanel',
    title: 'Toggle Bottom Tool Window',
    category: 'View',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Escape',
      'webstorm-win-linux': 'Shift+Escape',
      vscode: 'Cmd+J',
    },
  },
  {
    id: 'view.splitRight',
    title: 'Split Editor Right',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+\\', 'webstorm-win-linux': 'Ctrl+\\', vscode: 'Cmd+\\' },
    separatorBefore: true,
  },
  {
    id: 'view.splitDown',
    title: 'Split Editor Down',
    category: 'View',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'view.zenMode',
    title: 'Toggle Zen Mode',
    category: 'View',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Alt+Shift+Cmd+Z',
      'webstorm-win-linux': 'Ctrl+Alt+Shift+Z',
      vscode: 'Cmd+K Z',
    },
    separatorBefore: true,
  },
  {
    id: 'view.presentationMode',
    title: 'Toggle Presentation Mode',
    category: 'View',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'view.screencastMode',
    title: 'Toggle Screencast Mode',
    category: 'View',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'view.increaseFontSize',
    title: 'Increase Font Size',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+=', 'webstorm-win-linux': 'Ctrl+=', vscode: 'Cmd+=' },
    separatorBefore: true,
  },
  {
    id: 'view.decreaseFontSize',
    title: 'Decrease Font Size',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+-', 'webstorm-win-linux': 'Ctrl+-', vscode: 'Cmd+-' },
  },
  {
    id: 'view.resetFontSize',
    title: 'Reset Font Size',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+0', 'webstorm-win-linux': 'Ctrl+0', vscode: 'Cmd+0' },
  },
  {
    id: 'view.toggleDebug',
    title: 'Toggle Debug Tool Window',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+5', 'webstorm-win-linux': 'Alt+5', vscode: 'Shift+Cmd+D' },
    separatorBefore: true,
  },
  {
    id: 'view.toggleTests',
    title: 'Toggle Test Explorer',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+4', 'webstorm-win-linux': 'Alt+4', vscode: '' },
  },
  {
    id: 'view.toggleServices',
    title: 'Toggle Services, Tasks & Ports',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+8', 'webstorm-win-linux': 'Alt+8', vscode: '' },
  },
  {
    id: 'view.toggleTodo',
    title: 'Toggle TODO Tool Window',
    category: 'View',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+6', 'webstorm-win-linux': 'Alt+6', vscode: '' },
  },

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
    shortcuts: {},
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

  // --- Code (img_main_menu_code.png) ---
  {
    id: 'code.overrideMethods',
    title: 'Override Methods...',
    category: 'Code',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Ctrl+O', 'webstorm-win-linux': 'Alt+Shift+O', vscode: '' },
  },
  {
    id: 'code.implementMethods',
    title: 'Implement Methods...',
    category: 'Code',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Ctrl+I', 'webstorm-win-linux': 'Ctrl+I', vscode: '' },
  },
  {
    id: 'code.generate',
    title: 'Generate...',
    category: 'Code',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Ctrl+Enter', 'webstorm-win-linux': 'Alt+Insert', vscode: '' },
  },
  {
    id: 'code.createJsDoc',
    title: 'Create JSDoc Comment',
    category: 'Code',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'code.generateWithAi',
    title: 'Generate Code with AI...',
    category: 'Code',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Cmd+#', 'webstorm-win-linux': 'Ctrl+Shift+I', vscode: 'Cmd+I' },
  },
  {
    id: 'code.completion',
    title: 'Code Completion',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Ctrl+Space',
      'webstorm-win-linux': 'Ctrl+Space',
      vscode: 'Ctrl+Space',
    },
    separatorBefore: true,
  },
  {
    id: 'code.smartCompletion',
    title: 'Code Completion: Type-Matching',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Ctrl+Shift+Space',
      'webstorm-win-linux': 'Ctrl+Shift+Space',
      vscode: 'Ctrl+Shift+Space',
    },
  },
  {
    id: 'code.completeStatement',
    title: 'Complete Current Statement',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+Enter',
      'webstorm-win-linux': 'Ctrl+Shift+Enter',
      vscode: 'Shift+Cmd+Enter',
    },
  },
  {
    id: 'code.hippieCompletion',
    title: 'Code Completion: Cyclic Expand Word',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+/',
      'webstorm-win-linux': 'Alt+/',
      vscode: 'Alt+/',
    },
  },
  {
    id: 'code.hippieCompletionBackward',
    title: 'Code Completion: Cyclic Expand Word (Backward)',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+Shift+/',
      'webstorm-win-linux': 'Alt+Shift+/',
      vscode: 'Alt+Shift+/',
    },
  },
  {
    id: 'code.acceptInlineWord',
    title: 'Accept Inline Completion Word',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Cmd+ArrowRight',
      'webstorm-win-linux': 'Alt+ArrowRight',
      vscode: 'Alt+ArrowRight',
    },
  },
  {
    id: 'code.acceptInlineLine',
    title: 'Accept Inline Completion Line',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+End',
      'webstorm-win-linux': 'Alt+End',
      vscode: 'Alt+End',
    },
  },
  {
    id: 'code.nextInlineCompletion',
    title: 'Next Inline Completion Suggestion',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+]',
      'webstorm-win-linux': 'Alt+]',
      vscode: 'Alt+]',
    },
  },
  {
    id: 'code.prevInlineCompletion',
    title: 'Previous Inline Completion Suggestion',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+[',
      'webstorm-win-linux': 'Alt+[',
      vscode: 'Alt+[',
    },
  },
  {
    id: 'code.inspectCode',
    title: 'Inspect Code...',
    category: 'Code',
    when: 'global',
    shortcuts: {},
  },
  { id: 'code.cleanup', title: 'Code Cleanup...', category: 'Code', when: 'global', shortcuts: {} },
  {
    id: 'code.liveTemplate',
    title: 'Insert Live Template...',
    category: 'Code',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Cmd+J', 'webstorm-win-linux': 'Ctrl+J', vscode: '' },
  },
  {
    id: 'code.surroundWith',
    title: 'Surround With...',
    category: 'Code',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Alt+Cmd+T', 'webstorm-win-linux': 'Ctrl+Alt+T', vscode: '' },
  },
  {
    id: 'code.folding.collapse',
    title: 'Folding: Collapse',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+Cmd+[',
      'webstorm-win-linux': 'Ctrl+Shift+[',
      vscode: 'Alt+Cmd+[',
    },
    separatorBefore: true,
  },
  {
    id: 'code.folding.expand',
    title: 'Folding: Expand',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+Cmd+]',
      'webstorm-win-linux': 'Ctrl+Shift+]',
      vscode: 'Alt+Cmd+]',
    },
  },
  {
    id: 'code.lineComment',
    title: 'Comment with Line Comment',
    category: 'Code',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Cmd+/', 'webstorm-win-linux': 'Ctrl+/', vscode: 'Cmd+K Cmd+C' },
    separatorBefore: true,
  },
  {
    id: 'code.blockComment',
    title: 'Comment with Block Comment',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+Cmd+/',
      'webstorm-win-linux': 'Ctrl+Shift+/',
      vscode: 'Alt+Shift+A',
    },
  },
  {
    id: 'code.reformat',
    title: 'Reformat Code',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+Cmd+L',
      'webstorm-win-linux': 'Ctrl+Alt+L',
      vscode: 'Alt+Shift+F',
    },
    separatorBefore: true,
  },
  {
    id: 'code.autoIndent',
    title: 'Auto-Indent Lines',
    category: 'Code',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Ctrl+Alt+I', 'webstorm-win-linux': 'Ctrl+Alt+I', vscode: '' },
  },
  {
    id: 'code.optimizeImports',
    title: 'Optimize Imports',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Ctrl+Alt+O',
      'webstorm-win-linux': 'Ctrl+Alt+O',
      vscode: 'Alt+Shift+O',
    },
  },
  {
    id: 'code.moveStatementUp',
    title: 'Move Statement Up',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+ArrowUp',
      'webstorm-win-linux': 'Ctrl+Shift+ArrowUp',
      vscode: '',
    },
    separatorBefore: true,
  },
  {
    id: 'code.moveStatementDown',
    title: 'Move Statement Down',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+ArrowDown',
      'webstorm-win-linux': 'Ctrl+Shift+ArrowDown',
      vscode: '',
    },
  },
  {
    id: 'code.moveLineUp',
    title: 'Move Line Up',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+Shift+ArrowUp',
      'webstorm-win-linux': 'Alt+Shift+ArrowUp',
      vscode: 'Alt+ArrowUp',
    },
  },
  {
    id: 'code.moveLineDown',
    title: 'Move Line Down',
    category: 'Code',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+Shift+ArrowDown',
      'webstorm-win-linux': 'Alt+Shift+ArrowDown',
      vscode: 'Alt+ArrowDown',
    },
  },

  // --- Refactor ---
  {
    id: 'refactor.rename',
    title: 'Rename...',
    category: 'Refactor',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Shift+F6', 'webstorm-win-linux': 'Shift+F6', vscode: 'F2' },
  },
  {
    id: 'refactor.extractMethod',
    title: 'Extract Method...',
    category: 'Refactor',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Alt+Cmd+M', 'webstorm-win-linux': 'Ctrl+Alt+M', vscode: '' },
  },
  {
    id: 'refactor.moveSymbol',
    title: 'Move Symbol...',
    category: 'Refactor',
    when: 'editor',
    shortcuts: { 'webstorm-macos': 'Alt+Shift+M', 'webstorm-win-linux': 'Alt+Shift+M', vscode: '' },
  },

  // --- Build ---
  {
    id: 'build.workspace',
    title: 'Build Workspace',
    category: 'Build',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Cmd+F9',
      'webstorm-win-linux': 'Ctrl+F9',
      vscode: 'Shift+Cmd+B',
    },
  },
  {
    id: 'build.check',
    title: 'Run Full Check (pnpm check)',
    category: 'Build',
    when: 'global',
    shortcuts: {},
  },

  // --- Run ---
  {
    id: 'run.runSelected',
    title: 'Run Selected Configuration',
    category: 'Run',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Ctrl+R',
      'webstorm-win-linux': 'Shift+F10',
      vscode: 'Ctrl+F5',
    },
  },
  {
    id: 'run.debugSelected',
    title: 'Debug Selected Configuration',
    category: 'Run',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Ctrl+D', 'webstorm-win-linux': 'Shift+F9', vscode: '' },
  },
  {
    id: 'debug.currentFile',
    title: 'Debug Current File',
    category: 'Run',
    when: 'global',
    shortcuts: { 'webstorm-macos': '', 'webstorm-win-linux': '', vscode: '' },
  },
  {
    id: 'debug.cargoRun',
    title: 'Debug Cargo Run',
    category: 'Run',
    when: 'global',
    shortcuts: { 'webstorm-macos': '', 'webstorm-win-linux': '', vscode: '' },
  },
  {
    id: 'debug.cargoTest',
    title: 'Debug Cargo Test',
    category: 'Run',
    when: 'global',
    shortcuts: { 'webstorm-macos': '', 'webstorm-win-linux': '', vscode: '' },
  },
  {
    id: 'debug.continue',
    title: 'Debug: Start / Continue',
    category: 'Run',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'F5', 'webstorm-win-linux': 'F5', vscode: 'F5' },
  },
  {
    id: 'debug.stepOver',
    title: 'Debug: Step Over',
    category: 'Run',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'F10', 'webstorm-win-linux': 'F10', vscode: 'F10' },
  },
  {
    id: 'debug.stepInto',
    title: 'Debug: Step Into',
    category: 'Run',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'F11', 'webstorm-win-linux': 'Alt+F11', vscode: 'F11' },
  },
  {
    id: 'debug.stepOut',
    title: 'Debug: Step Out',
    category: 'Run',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+F11',
      'webstorm-win-linux': 'Shift+F11',
      vscode: 'Shift+F11',
    },
  },
  {
    id: 'debug.stop',
    title: 'Debug: Stop Session',
    category: 'Run',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+F5',
      'webstorm-win-linux': 'Shift+F5',
      vscode: 'Shift+F5',
    },
  },
  {
    id: 'test.runAll',
    title: 'Run All Tests',
    category: 'Run',
    when: 'global',
    shortcuts: {},
    separatorBefore: true,
  },
  {
    id: 'test.toggleLiveTesting',
    title: 'Toggle Live Unit Testing',
    category: 'Run',
    when: 'global',
    shortcuts: {},
  },

  // --- Tools ---
  {
    id: 'tools.openTerminal',
    title: 'Open Shell Console',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.dockerExplorer',
    title: 'Docker & Registry Explorer',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.databaseStudio',
    title: 'Database / SQL Studio',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.compareFiles',
    title: 'Compare Files...',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.httpClient',
    title: 'HTTP / REST / GraphQL Client',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
    separatorBefore: true,
  },
  {
    id: 'tools.extensions',
    title: 'Extensions & VS Code Importer',
    category: 'Tools',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+X',
      'webstorm-win-linux': 'Ctrl+Shift+X',
      vscode: 'Shift+Cmd+X',
    },
  },
  {
    id: 'tools.powerTools',
    title: 'Power Tools (Scratches, SSR, TODOs, Timeline)',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.notifications',
    title: 'Notifications & Activity Log',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.securityCenter',
    title: 'Security, Trust, Recovery & Diagnostics Center',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
    separatorBefore: true,
  },
  {
    id: 'tools.codeAnalysis',
    title: 'Code Metrics, Clones, Dead Code & Indexer',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.aiAgent',
    title: 'AI Agent Mode, Multi-File Diff & Codebase Q&A',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.agentSessions',
    title: 'Agent Sessions Center (Parallel Worktrees & Review)',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'ai.newAgentTask',
    title: 'New Agent Task (Worktree / Multi-Agent)...',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'ai.newAgentTaskFromSelection',
    title: 'New Agent Task from Selection...',
    category: 'Code',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'tools.webStudio',
    title: 'Web Studio, Live Preview & Browser DevTools',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.profiler',
    title: 'Performance Profiler (Flamegraph, Heap & Disassembly)',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.marketplace',
    title: 'Plugin Marketplace & Sandboxed Extension Host',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.remoteK8s',
    title: 'Remote SSH, Dev Containers & Kubernetes Explorer',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.architecture',
    title: 'Architecture & Dependency Graph',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.collab',
    title: 'Live Share Real-Time Collaboration',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'tools.externalTerminal',
    title: 'Open in External Terminal',
    category: 'Tools',
    when: 'global',
    shortcuts: {},
  },

  // --- Git (img_main_menu_git.png) ---
  {
    id: 'git.commit',
    title: 'Commit...',
    category: 'Git',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+K', 'webstorm-win-linux': 'Ctrl+K', vscode: '' },
  },
  {
    id: 'git.push',
    title: 'Push...',
    category: 'Git',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+K',
      'webstorm-win-linux': 'Ctrl+Shift+K',
      vscode: '',
    },
  },
  {
    id: 'git.updateProject',
    title: 'Update Project',
    category: 'Git',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Cmd+T', 'webstorm-win-linux': 'Ctrl+T', vscode: '' },
  },
  { id: 'git.pull', title: 'Pull...', category: 'Git', when: 'global', shortcuts: {} },
  { id: 'git.fetch', title: 'Fetch', category: 'Git', when: 'global', shortcuts: {} },
  {
    id: 'git.merge',
    title: 'Merge...',
    category: 'Git',
    when: 'global',
    shortcuts: {},
    separatorBefore: true,
  },
  { id: 'git.rebase', title: 'Rebase...', category: 'Git', when: 'global', shortcuts: {} },
  {
    id: 'git.branches',
    title: 'Branches...',
    category: 'Git',
    when: 'global',
    shortcuts: {},
    separatorBefore: true,
  },
  {
    id: 'git.newBranch',
    title: 'New Branch...',
    category: 'Git',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Alt+Cmd+N', 'webstorm-win-linux': 'Ctrl+Alt+N', vscode: '' },
  },
  { id: 'git.newTag', title: 'New Tag...', category: 'Git', when: 'global', shortcuts: {} },
  { id: 'git.resetHead', title: 'Reset HEAD...', category: 'Git', when: 'global', shortcuts: {} },
  {
    id: 'git.newWorktree',
    title: 'New Worktree...',
    category: 'Git',
    when: 'global',
    shortcuts: {},
    separatorBefore: true,
  },
  {
    id: 'git.worktrees',
    title: 'Manage Worktrees...',
    category: 'Git',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'git.showLog',
    title: 'Show Git Log',
    category: 'Git',
    when: 'global',
    shortcuts: {},
    separatorBefore: true,
  },
  {
    id: 'git.createPatch',
    title: 'Create Patch...',
    category: 'Git',
    when: 'global',
    shortcuts: {},
  },
  { id: 'git.applyPatch', title: 'Apply Patch...', category: 'Git', when: 'global', shortcuts: {} },
  { id: 'git.stash', title: 'Stash Changes...', category: 'Git', when: 'global', shortcuts: {} },
  {
    id: 'git.rollback',
    title: 'Rollback Uncommitted Changes...',
    category: 'Git',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'git.fileHistory',
    title: 'Current File: Show History',
    category: 'Git',
    when: 'editor',
    shortcuts: {},
    separatorBefore: true,
  },
  {
    id: 'git.fileHistorySelection',
    title: 'Current File: Show History for Selection',
    category: 'Git',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'git.blame',
    title: 'Current File: Annotate with Git Blame',
    category: 'Git',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'git.compareWithRevision',
    title: 'Current File: Compare with Revision...',
    category: 'Git',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'git.addToGitignore',
    title: 'Add to .gitignore',
    category: 'Git',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'git.manageRemotes',
    title: 'Manage Remotes...',
    category: 'Git',
    when: 'global',
    shortcuts: {},
    separatorBefore: true,
  },
  { id: 'git.clone', title: 'Clone...', category: 'Git', when: 'global', shortcuts: {} },
  {
    id: 'git.vcsOperationsPopup',
    title: 'VCS Operations Popup...',
    category: 'Git',
    when: 'global',
    shortcuts: { 'webstorm-macos': 'Ctrl+V', 'webstorm-win-linux': 'Alt+`', vscode: '' },
  },

  // --- Accessibility & Modal Editing ---
  {
    id: 'editor.toggleScreenReaderMode',
    title: 'Toggle Screen Reader Optimized Mode',
    category: 'View',
    when: 'global',
    shortcuts: {},
    separatorBefore: true,
  },
  {
    id: 'editor.toggleTabFocusMode',
    title: 'Toggle Tab Moves Focus',
    category: 'Edit',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Ctrl+Shift+M',
      'webstorm-win-linux': 'Ctrl+Shift+M',
      vscode: 'Ctrl+Shift+M',
    },
  },
  {
    id: 'editor.readCurrentLine',
    title: 'Read Current Line Aloud',
    category: 'View',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+Shift+L',
      'webstorm-win-linux': 'Alt+Shift+L',
      vscode: 'Alt+Shift+L',
    },
  },
  {
    id: 'editor.readLineDiagnostics',
    title: 'Read Current Line Diagnostics',
    category: 'View',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Alt+Shift+D',
      'webstorm-win-linux': 'Alt+Shift+D',
      vscode: 'Alt+Shift+D',
    },
  },
  {
    id: 'diff.accessibleNextChange',
    title: 'Accessible Diff: Next Change',
    category: 'Navigate',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Alt+F5',
      'webstorm-win-linux': 'Alt+F5',
      vscode: 'Alt+F5',
    },
  },
  {
    id: 'diff.accessiblePrevChange',
    title: 'Accessible Diff: Previous Change',
    category: 'Navigate',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Alt+F5',
      'webstorm-win-linux': 'Shift+Alt+F5',
      vscode: 'Shift+Alt+F5',
    },
  },
  {
    id: 'editor.toggleVimMode',
    title: 'Toggle Vim Mode',
    category: 'Edit',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'help.accessibilityHelp',
    title: 'Accessibility Help',
    category: 'Help',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Alt+F1',
      'webstorm-win-linux': 'Alt+F1',
      vscode: 'Alt+F1',
    },
  },

  // --- Window & Help ---
  {
    id: 'window.resetLayout',
    title: 'Restore Default Layout',
    category: 'Window',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'help.onboarding',
    title: 'Setup Wizard & Editor Import...',
    category: 'Help',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'help.about',
    title: 'About Dev Commander',
    category: 'Help',
    when: 'global',
    shortcuts: {},
  },
];

export type ActionHandler = () => void;

@Injectable({ providedIn: 'root' })
export class ActionCatalogService {
  private readonly definitions = signal<readonly ActionDefinition[]>(BUILTIN_ACTIONS);
  private readonly handlers = signal<ReadonlyMap<string, ActionHandler>>(new Map());
  private readonly enabledOverrides = signal<ReadonlyMap<string, boolean>>(new Map());

  readonly actions = computed(() => this.definitions());

  registerAction(action: ActionDefinition, handler?: ActionHandler): void {
    this.definitions.update((list) => {
      const idx = list.findIndex((a) => a.id === action.id);
      if (idx >= 0) {
        const copy = [...list];
        copy[idx] = action;
        return copy;
      }
      return [...list, action];
    });
    if (handler) {
      this.registerHandler(action.id, handler);
    }
  }

  unregisterAction(actionId: string): void {
    this.definitions.update((list) => list.filter((a) => a.id !== actionId));
    this.handlers.update((map) => {
      if (!map.has(actionId)) {
        return map;
      }
      const next = new Map(map);
      next.delete(actionId);
      return next;
    });
    this.enabledOverrides.update((map) => {
      if (!map.has(actionId)) {
        return map;
      }
      const next = new Map(map);
      next.delete(actionId);
      return next;
    });
  }

  registerHandler(actionId: string, handler: ActionHandler): () => void {
    this.handlers.update((map) => {
      const next = new Map(map);
      next.set(actionId, handler);
      return next;
    });
    return () => {
      this.handlers.update((map) => {
        const next = new Map(map);
        if (next.get(actionId) === handler) {
          next.delete(actionId);
        }
        return next;
      });
    };
  }

  setActionEnabled(actionId: string, enabled: boolean): void {
    this.enabledOverrides.update((map) => {
      const next = new Map(map);
      next.set(actionId, enabled);
      return next;
    });
  }

  isRegistered(actionId: string): boolean {
    return this.handlers().has(actionId);
  }

  isEnabled(actionId: string): boolean {
    const override = this.enabledOverrides().get(actionId);
    if (override !== undefined) {
      return override;
    }
    return this.handlers().has(actionId);
  }

  getByCategory(category: ActionCategory): readonly ActionDefinition[] {
    return this.definitions().filter((a) => a.category === category);
  }

  private readonly executionListeners = new Set<(actionId: string, label: string) => void>();

  addExecutionListener(listener: (actionId: string, label: string) => void): () => void {
    this.executionListeners.add(listener);
    return () => {
      this.executionListeners.delete(listener);
    };
  }

  execute(actionId: string): boolean {
    if (!this.isEnabled(actionId)) {
      return false;
    }
    const handler = this.handlers().get(actionId);
    if (!handler) {
      return false;
    }
    handler();
    const def = this.definitions().find((item) => item.id === actionId);
    const label = def?.title ?? actionId;
    for (const listener of this.executionListeners) {
      listener(actionId, label);
    }
    return true;
  }
}
