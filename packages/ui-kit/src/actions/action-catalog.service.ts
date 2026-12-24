import { Injectable, computed, signal } from '@angular/core';
import { ActionCategory, ActionDefinition } from './action-catalog.models';
import { BOOKMARK_ACTIONS } from './bookmark-actions';
import { CODE_ACTIONS } from './code-actions';
import { EDIT_ACTIONS } from './edit-actions';
import { FILE_ACTIONS } from './file-actions';
import { GIT_ACTIONS } from './git-actions';
import { NAVIGATE_ACTIONS } from './navigate-actions';
import { NOTEBOOK_ACTIONS } from './notebook-actions';
import { TOOLS_ACTIONS } from './tools-actions';
import { VIEW_ACTIONS } from './view-actions';
import { WINDOW_HELP_ACTIONS } from './window-help-actions';
export * from './action-catalog.models';

export const BUILTIN_ACTIONS: readonly ActionDefinition[] = [
  ...FILE_ACTIONS,
  ...EDIT_ACTIONS,
  ...BOOKMARK_ACTIONS,
  {
    id: 'edit.encodeXmlHtml',
    title: 'Encode XML/HTML Special Characters',
    category: 'Edit',
    when: 'editor',
    shortcuts: {},
  },
  ...VIEW_ACTIONS,
  ...NAVIGATE_ACTIONS,
  ...CODE_ACTIONS,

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

  ...TOOLS_ACTIONS,
  ...GIT_ACTIONS,
  ...NOTEBOOK_ACTIONS,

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
  ...WINDOW_HELP_ACTIONS,
];

export type ActionHandler = () => void;

@Injectable({ providedIn: 'root' })
export class ActionCatalogService {
  /** While set, only this action runs (the color pointer is on). */
  readonly onlyAction = signal<string | null>(null);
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
    const only = this.onlyAction();
    if ((only !== null && actionId !== only) || !this.isEnabled(actionId)) {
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
