import { ActionDefinition } from './action-catalog.models';

export const NOTEBOOK_ACTIONS: readonly ActionDefinition[] = [
  {
    id: 'notebook.runCell',
    title: 'Notebook: Run Cell and Advance',
    category: 'Run',
    when: 'editor',
    shortcuts: {
      'webstorm-macos': 'Shift+Enter',
      'webstorm-win-linux': 'Shift+Enter',
      vscode: 'Shift+Enter',
    },
  },
  {
    id: 'notebook.runCellInPlace',
    title: 'Notebook: Run Cell in Place',
    category: 'Run',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'notebook.runAll',
    title: 'Notebook: Run All Cells',
    category: 'Run',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'notebook.interruptKernel',
    title: 'Notebook: Interrupt Kernel',
    category: 'Run',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'notebook.restartKernel',
    title: 'Notebook: Restart Kernel',
    category: 'Run',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'notebook.addCodeCell',
    title: 'Notebook: Insert Code Cell Below',
    category: 'Code',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'notebook.addMarkdownCell',
    title: 'Notebook: Insert Markdown Cell Below',
    category: 'Code',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'notebook.clearOutputs',
    title: 'Notebook: Clear All Outputs',
    category: 'Edit',
    when: 'editor',
    shortcuts: {},
  },
  {
    id: 'notebook.toggleRawSource',
    title: 'Notebook: Toggle Raw JSON Source',
    category: 'View',
    when: 'editor',
    shortcuts: {},
  },
];
