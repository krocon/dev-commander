import { SettingsPageId, SettingsTreeNode } from './settings.models';

export const SETTINGS_TREE: readonly SettingsTreeNode[] = [
  {
    id: 'appearance',
    label: 'Appearance & Behavior',
    breadcrumb: ['Appearance & Behavior', 'Appearance'],
    keywords: [
      'language',
      'locale',
      'german',
      'deutsch',
      'english',
      'sprache',
      'onboarding',
      'wizard',
      'theme',
      'islands',
      'dark',
      'light',
      'sync with os',
      'editor color scheme',
      'tool window background',
      'zoom',
      'custom font',
      'screen reader',
      'contrast scrollbars',
      'vision deficiency',
      'compact mode',
      'full path',
      'project colors',
      'smooth scrolling',
      'indent guides',
      'tool window bars',
      'accessibility',
    ],
  },
  {
    id: 'settings-sync',
    label: 'Settings Sync',
    breadcrumb: ['Appearance & Behavior', 'Settings Sync'],
    keywords: [
      'settings sync',
      'sync',
      'profile',
      'export',
      'import',
      'git',
      'folder',
      'backup',
      'cloud',
      'secrets',
      'conflict',
      'synchronisieren',
    ],
  },
  {
    id: 'keymap',
    label: 'Keymap',
    breadcrumb: ['Keymap'],
    keywords: [
      'keymap',
      'shortcut',
      'keybinding',
      'hotkey',
      'profile',
      'webstorm',
      'macos',
      'vscode',
      'conflict',
      'national layout',
    ],
  },
  {
    id: 'editor-general',
    label: 'Editor',
    breadcrumb: ['Editor', 'General'],
    keywords: [
      'editor',
      'general',
      'mouse wheel',
      'zoom',
      'drag and drop',
      'soft wrap',
      'glob',
      'virtual space',
      'scroll offset',
      'caret movement',
      'smooth scrolling',
    ],
    children: [
      {
        id: 'editor-code-completion',
        label: 'Code Completion',
        breadcrumb: ['Editor', 'General', 'Code Completion'],
        keywords: [
          'code completion',
          'intellisense',
          'auto popup',
          'autocomplete',
          'case sensitivity',
          'frecency',
          'parameter info',
          'documentation popup',
          'commit characters',
          'tab replace',
          'inline completion',
          'ghost text',
          'fim',
          'ollama',
          'full line',
        ],
      },
      {
        id: 'editor-postfix-completion',
        label: 'Postfix Completion',
        breadcrumb: ['Editor', 'General', 'Postfix Completion'],
        keywords: [
          'postfix',
          'log',
          'sout',
          'print',
          'expand key',
          'templates',
          'rust',
          'python',
          'java',
          'typescript',
        ],
      },
      {
        id: 'editor-live-templates',
        label: 'Live Templates',
        breadcrumb: ['Editor', 'Live Templates'],
        keywords: [
          'live templates',
          'snippets',
          'tabstops',
          'abbreviation',
          'psvm',
          'pytest',
          'forof',
          'custom template',
        ],
      },
      {
        id: 'editor-tabs',
        label: 'Editor Tabs',
        breadcrumb: ['Editor', 'General', 'Editor Tabs'],
        keywords: [
          'editor tabs',
          'tab placement',
          'tab limit',
          'pin',
          'close button',
          'modified asterisk',
          'single row',
          'multiple rows',
        ],
      },
      {
        id: 'editor-appearance',
        label: 'Appearance',
        breadcrumb: ['Editor', 'General', 'Appearance'],
        keywords: [
          'caret',
          'cursor',
          'blink',
          'smooth caret',
          'smooth blinking',
          'block caret',
          'hard wrap',
          'line numbers',
          'relative',
          'hybrid',
          'method separators',
          'indent guides',
          'highlight occurrences',
          'whitespaces',
          'sticky scroll',
          'doc comments',
          'inlay hints',
          'tag tree highlighting',
          'html',
          'xml',
          'opacity',
          'css color preview',
          'intention bulb',
        ],
      },
      {
        id: 'editor-color-scheme',
        label: 'Color Scheme',
        breadcrumb: ['Editor', 'Color Scheme', 'General'],
        keywords: [
          'color scheme',
          'syntax',
          'foreground',
          'background',
          'bold',
          'italic',
          'underwaved',
          'error stripe',
          'todo',
          'hyperlink',
          'search',
          'folded text',
          'live template',
          'injected language',
          'error',
          'warning',
          'deprecated',
          'unused',
          'keyword',
          'string',
          'console',
          'diff',
          'vcs',
          'rust',
          'sql',
          'markdown',
          'dockerfile',
        ],
      },
    ],
  },
  {
    id: 'version-control',
    label: 'Version Control',
    breadcrumb: ['Version Control', 'Git'],
    keywords: [
      'git',
      'vcs',
      'fetch',
      'diff',
      'merge',
      'blame',
      'gpg',
      'commit',
      'file status colors',
      'file colors',
      'modified',
      'added',
      'unversioned',
      'untracked',
      'ignored',
      'conflict',
      'clone',
      'https',
      'ssh',
    ],
    children: [
      {
        id: 'version-control-hosting',
        label: 'Hosting Accounts',
        breadcrumb: ['Version Control', 'Hosting Accounts'],
        keywords: [
          'hosting',
          'accounts',
          'github',
          'github enterprise',
          'gitlab',
          'token',
          'pat',
          'cli',
          'gh',
          'glab',
        ],
      },
    ],
  },
  {
    id: 'directories',
    label: 'Directories',
    breadcrumb: ['Directories'],
    keywords: [
      'directories',
      'exclude',
      'node_modules',
      'target',
      'dist',
      'source roots',
      'scroll to source',
      'select opened file',
    ],
  },
  {
    id: 'build-deployment',
    label: 'Build, Execution, Deployment',
    breadcrumb: ['Build, Execution, Deployment'],
    keywords: ['build', 'execution', 'deployment', 'docker', 'run', 'parallel', 'auto save'],
  },
  {
    id: 'languages-frameworks',
    label: 'Languages & Frameworks',
    breadcrumb: ['Languages & Frameworks'],
    keywords: [
      'languages',
      'frameworks',
      'node',
      'npm',
      'pnpm',
      'yarn',
      'typescript',
      'lsp',
      'rust',
      'rust-analyzer',
      'sql',
      'postgresql',
      'sqlite',
      'angular',
      'python',
      'java',
    ],
    children: [
      {
        id: 'languages-python',
        label: 'Python',
        breadcrumb: ['Languages & Frameworks', 'Python'],
        keywords: [
          'python',
          'venv',
          'virtualenv',
          'interpreter',
          'basedpyright',
          'pyright',
          'pylsp',
          'ruff',
          'type checking',
          'poetry',
          'conda',
        ],
      },
      {
        id: 'languages-java',
        label: 'Java',
        breadcrumb: ['Languages & Frameworks', 'Java'],
        keywords: [
          'java',
          'jdk',
          'java_home',
          'jdtls',
          'eclipse',
          'maven',
          'gradle',
          'workspace cache',
        ],
      },
    ],
  },
  {
    id: 'tools',
    label: 'Tools',
    breadcrumb: ['Tools'],
    keywords: [
      'tools',
      'terminal',
      'shell',
      'zsh',
      'bash',
      'pwsh',
      'docker',
      'socket',
      'registry',
      'ai',
      'claude',
      'gemini',
      'codex',
      'chatgpt',
    ],
  },
  {
    id: 'updates-privacy',
    label: 'Updates & Privacy',
    breadcrumb: ['Appearance & Behavior', 'Updates & Privacy'],
    keywords: [
      'update',
      'updater',
      'auto update',
      'channel',
      'stable',
      'beta',
      'policy',
      'crash',
      'crash report',
      'privacy',
      'telemetry',
      'release notes',
    ],
  },
];

export function flattenSettingsTree(
  nodes: readonly SettingsTreeNode[] = SETTINGS_TREE,
): SettingsTreeNode[] {
  const result: SettingsTreeNode[] = [];
  for (const node of nodes) {
    result.push(node);
    if (node.children?.length) {
      result.push(...flattenSettingsTree(node.children));
    }
  }
  return result;
}

export function findSettingsTreeNode(
  id: SettingsPageId,
  nodes: readonly SettingsTreeNode[] = SETTINGS_TREE,
): SettingsTreeNode | undefined {
  for (const node of nodes) {
    if (node.id === id) {
      return node;
    }
    if (node.children?.length) {
      const found = findSettingsTreeNode(id, node.children);
      if (found) {
        return found;
      }
    }
  }
  return undefined;
}

export function filterSettingsTree(
  query: string,
  nodes: readonly SettingsTreeNode[] = SETTINGS_TREE,
  extraTermsForNode?: (node: SettingsTreeNode) => readonly string[],
): SettingsTreeNode[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return [...nodes];
  }
  const filtered: SettingsTreeNode[] = [];
  for (const node of nodes) {
    const matchedChildren = node.children?.length
      ? filterSettingsTree(needle, node.children, extraTermsForNode)
      : [];
    const extraTerms = extraTermsForNode ? extraTermsForNode(node) : [];
    const selfMatches =
      node.label.toLowerCase().includes(needle) ||
      node.breadcrumb.some((part) => part.toLowerCase().includes(needle)) ||
      node.keywords.some((kw) => kw.toLowerCase().includes(needle)) ||
      extraTerms.some((term) => term.toLowerCase().includes(needle));
    if (selfMatches || matchedChildren.length > 0) {
      filtered.push({
        ...node,
        children: matchedChildren.length > 0 ? matchedChildren : node.children,
      });
    }
  }
  return filtered;
}
