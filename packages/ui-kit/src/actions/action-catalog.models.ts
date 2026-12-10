export type ActionCategory =
  | 'File'
  | 'Edit'
  | 'View'
  | 'Navigate'
  | 'Code'
  | 'Refactor'
  | 'Build'
  | 'Run'
  | 'Tools'
  | 'Git'
  | 'Window'
  | 'Help';

export type ActionContext = 'global' | 'editor' | 'projectTree' | 'git' | 'terminal' | 'diff';

export type KeymapProfileId = 'webstorm-macos' | 'webstorm-win-linux' | 'vscode';

export interface ActionDefinition {
  readonly id: string;
  readonly title: string;
  readonly category: ActionCategory;
  readonly icon?: string;
  readonly when: ActionContext;
  readonly shortcuts: Readonly<Partial<Record<KeymapProfileId, string>>>;
  readonly separatorBefore?: boolean;
}

export const ACTION_CATEGORIES: readonly ActionCategory[] = [
  'File',
  'Edit',
  'View',
  'Navigate',
  'Code',
  'Refactor',
  'Build',
  'Run',
  'Tools',
  'Git',
  'Window',
  'Help',
];
