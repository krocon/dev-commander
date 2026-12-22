import { ActionDefinition } from './action-catalog.models';

/** Built-in Window and Help menu actions. */
export const WINDOW_HELP_ACTIONS: readonly ActionDefinition[] = [
  {
    id: 'window.resetLayout',
    title: 'Restore Default Layout',
    category: 'Window',
    when: 'global',
    shortcuts: {},
  },
  {
    id: 'help.findAction',
    title: 'Find Action...',
    category: 'Help',
    when: 'global',
    shortcuts: {
      'webstorm-macos': 'Shift+Cmd+A',
      'webstorm-win-linux': 'Ctrl+Shift+A',
      vscode: 'Shift+Cmd+A',
    },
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
