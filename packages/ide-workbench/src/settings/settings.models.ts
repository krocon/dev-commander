import {
  AppearancePreferences,
  DEFAULT_APPEARANCE_PREFERENCES,
  KeymapProfileId,
} from '@dev-commander/ui-kit';

export type SettingsPageId =
  | 'appearance'
  | 'keymap'
  | 'editor-general'
  | 'editor-code-completion'
  | 'editor-postfix-completion'
  | 'editor-live-templates'
  | 'editor-tabs'
  | 'editor-appearance'
  | 'editor-color-scheme'
  | 'version-control'
  | 'directories'
  | 'build-deployment'
  | 'languages-frameworks'
  | 'languages-python'
  | 'languages-java'
  | 'tools';

export type ScreenReaderModePreference = 'auto' | 'on' | 'off';

export interface AppearanceSettings extends AppearancePreferences {
  readonly fullPathInWindowHeader: boolean;
  readonly smoothScrolling: boolean;
  readonly treeIndentGuides: boolean;
  readonly treeSmallerIndents: boolean;
  readonly showToolWindowBars: boolean;
  readonly showToolWindowNames: boolean;
  readonly supportScreenReaders: boolean;
  readonly screenReaderMode: ScreenReaderModePreference;
  readonly displayIconsInMenus: boolean;
  readonly keepPopupsOpenForToggle: boolean;
  readonly dragDropWithAltOnly: boolean;
}

export interface KeymapSettings {
  readonly activeProfile: KeymapProfileId;
  readonly overrides: Readonly<Record<string, string>>;
  readonly useNationalLayouts: boolean;
}

export type MouseWheelZoomScope = 'active' | 'all';
export type CaretWordMovementMode = 'currentBoundary' | 'nextWordStart' | 'previousWordEnd';
export type CaretLineBreakMode = 'nextPreviousLine' | 'stopAtLineEnd';

export interface EditorGeneralSettings {
  readonly mouseWheelZoom: boolean;
  readonly mouseWheelZoomScope: MouseWheelZoomScope;
  readonly dragAndDropCode: boolean;
  readonly softWrapsEnabled: boolean;
  readonly softWrapGlobs: string;
  readonly softWrapOriginalIndent: boolean;
  readonly softWrapAdditionalIndent: number;
  readonly softWrapIndicatorsCurrentLineOnly: boolean;
  readonly virtualSpaceAfterEol: boolean;
  readonly virtualSpaceInsideTabs: boolean;
  readonly virtualSpaceAtBottom: boolean;
  readonly scrollOffsetVertical: number;
  readonly scrollJumpVertical: number;
  readonly scrollOffsetHorizontal: number;
  readonly scrollJumpHorizontal: number;
  readonly caretMoveByWords: CaretWordMovementMode;
  readonly caretMoveLineBreak: CaretLineBreakMode;
  readonly smoothScrolling: boolean;
  readonly tabSize: number;
  readonly insertSpaces: boolean;
  readonly detectEditorConfig: boolean;
  readonly spellcheckEnabled: boolean;
  readonly vimModeEnabled: boolean;
  readonly vimUseCtrlKeys: boolean;
  readonly vimPassthroughKeys: readonly string[];
}

export type LineNumberMode = 'absolute' | 'relative' | 'hybrid';
export type WhitespaceVisibility = 'none' | 'leading' | 'inner' | 'trailing' | 'selection' | 'all';
export type SmoothCaretMovement = 'off' | 'snappy' | 'smooth';

export interface EditorAppearanceSettings {
  readonly caretBlinkEnabled: boolean;
  readonly caretBlinkMs: number;
  readonly smoothCaretBlinking: boolean;
  readonly blockCaret: boolean;
  readonly fullLineHeightCaret: boolean;
  readonly smoothCaretMovement: SmoothCaretMovement;
  readonly showHardWrapGuides: boolean;
  readonly hardWrapColumn: number;
  readonly showLineNumbers: boolean;
  readonly lineNumberMode: LineNumberMode;
  readonly methodSeparators: boolean;
  readonly indentGuides: boolean;
  readonly highlightOccurrences: boolean;
  readonly showWhitespaces: WhitespaceVisibility;
  /** Pins the enclosing class/function header lines above the code while scrolling. */
  readonly stickyScroll: boolean;
  readonly renderDocComments: boolean;
  readonly editorFontForInlayHints: boolean;
  readonly tagTreeHighlighting: boolean;
  readonly tagTreeLevels: number;
  readonly tagTreeOpacity: number;
  readonly cssColorPreview: boolean;
  readonly intentionBulb: boolean;
}

export type ColorSchemeCategoryId =
  | 'general'
  | 'language-defaults'
  | 'console'
  | 'diff-merge'
  | 'vcs'
  | 'js-ts'
  | 'angular-template'
  | 'rust'
  | 'sql'
  | 'html'
  | 'css'
  | 'json'
  | 'xml'
  | 'markdown'
  | 'dockerfile';

export interface ColorTokenStyleOverride {
  readonly foreground: string | null;
  readonly background: string | null;
  readonly bold: boolean;
  readonly italic: boolean;
  readonly underwaved: boolean;
  readonly strikethrough?: boolean;
  readonly errorStripe: string | null;
}

export interface CustomColorScheme {
  readonly name: string;
  readonly baseSchemeId: string;
  readonly tokenOverrides: Readonly<Record<string, ColorTokenStyleOverride>>;
}

export interface ColorSchemeOverrideDocument {
  readonly activeSchemeName: string;
  readonly baseSchemeId: string;
  readonly customSchemes: Readonly<Record<string, CustomColorScheme>>;
  readonly tokenOverrides: Readonly<Record<string, ColorTokenStyleOverride>>;
}

export type PackageManagerKind = 'pnpm' | 'npm' | 'yarn';
export type TsServerMode = 'bundled' | 'workspace' | 'disabled';
export type LspFormattingPriorityMode = 'primaryFirst' | 'linterFirst';
export type SqlDialectKind = 'postgresql' | 'sqlite' | 'mysql';
export type DefaultShellKind = 'zsh' | 'bash' | 'pwsh';
export type TerminalCursorShape = 'block' | 'bar' | 'underline';
export type AiProviderKind = 'claude-code' | 'gemini-cli' | 'codex';

export interface LanguagesAndToolsSettings {
  readonly packageManager: PackageManagerKind;
  readonly packageManagerPath: string;
  readonly nodePath: string;
  readonly tsServerMode: TsServerMode;
  readonly lspFormattingPriority?: LspFormattingPriorityMode;
  readonly rustAnalyzerPath: string;
  readonly sqlDefaultDialect: SqlDialectKind;
  readonly dockerSocket: string;
  readonly dockerDefaultRegistry: string;
  readonly defaultShell: DefaultShellKind;
  readonly terminalCursorShape: TerminalCursorShape;
  readonly aiDefaultProvider: AiProviderKind;
  readonly aiInlineCompletionEnabled: boolean;
}

export type VcsFileStatusColorKey =
  'modified' | 'added' | 'untracked' | 'conflict' | 'deleted' | 'ignored' | 'renamed';

export type FileStatusColorOverrides = Readonly<Partial<Record<VcsFileStatusColorKey, string>>>;

export interface VcsFileStatusColorDescriptor {
  readonly key: VcsFileStatusColorKey;
  readonly label: string;
  readonly description: string;
  readonly sampleFile: string;
  readonly cssVar: string;
  readonly defaultLight: string;
  readonly defaultDark: string;
}

export const VCS_FILE_STATUS_COLORS: readonly VcsFileStatusColorDescriptor[] = [
  {
    key: 'modified',
    label: 'Modified',
    description: 'Tracked files with uncommitted changes',
    sampleFile: 'garten.json',
    cssVar: '--dc-vcs-modified',
    defaultLight: '#0033b3',
    defaultDark: '#6897f5',
  },
  {
    key: 'added',
    label: 'Added / Staged',
    description: 'Newly added files staged for commit',
    sampleFile: 'new-feature.ts',
    cssVar: '--dc-vcs-added',
    defaultLight: '#067d17',
    defaultDark: '#62b86f',
  },
  {
    key: 'untracked',
    label: 'Unversioned (Untracked)',
    description: 'New files not yet added to Git',
    sampleFile: 'scratch.json',
    cssVar: '--dc-vcs-untracked',
    defaultLight: '#b5200d',
    defaultDark: '#e06c65',
  },
  {
    key: 'conflict',
    label: 'Conflicted',
    description: 'Files with unresolved merge conflicts',
    sampleFile: 'merge-target.ts',
    cssVar: '--dc-vcs-conflict',
    defaultLight: '#c81e1e',
    defaultDark: '#ff6b68',
  },
  {
    key: 'ignored',
    label: 'Ignored',
    description: 'Files ignored via .gitignore',
    sampleFile: 'dist/bundle.js',
    cssVar: '--dc-vcs-ignored',
    defaultLight: '#5f5439',
    defaultDark: '#a19679',
  },
  {
    key: 'renamed',
    label: 'Renamed / Moved',
    description: 'Tracked files renamed or moved',
    sampleFile: 'renamed.ts',
    cssVar: '--dc-vcs-renamed',
    defaultLight: '#0050a0',
    defaultDark: '#56b6c2',
  },
];

export interface VersionControlSettings {
  readonly autoFetchMinutes: number;
  readonly defaultDiffMode: 'sideBySide' | 'unified';
  readonly signCommits: boolean;
  readonly showInlineBlame: boolean;
  readonly enableFileStatusColors: boolean;
  readonly fileStatusColors: FileStatusColorOverrides;
}

export interface DirectoriesSettings {
  readonly excludedPatterns: string;
  readonly sourceRoots: string;
  readonly hideIgnoredFiles: boolean;
  /** Select the file of the active editor tab in the Project tree ("scroll to source"). */
  readonly selectOpenedFile: boolean;
}

export interface BuildDeploymentSettings {
  readonly parallelJobs: number;
  readonly autoSaveBeforeRun: boolean;
  readonly openRunToolWindowOnStart: boolean;
}

export type CodeCompletionCaseSensitivity = 'firstLetter' | 'all' | 'none';
export type CodeCompletionTabAcceptMode = 'replace' | 'insert';
export type CodeCompletionInlineMode = 'off' | 'localFullLine' | 'localMultiLine' | 'cloud';
export type CodeCompletionNextEditMode = 'off' | 'local' | 'cloud';
export type PostfixExpandKeyKind = 'tab' | 'enter' | 'space';
export type PythonServerPreference = 'auto' | 'basedpyright' | 'pyright' | 'pylsp';
export type PythonTypeCheckingMode = 'off' | 'basic' | 'standard' | 'strict';

export interface CodeCompletionSettings {
  readonly autoPopupEnabled: boolean;
  readonly autoPopupDelayMs: number;
  readonly caseSensitivity: CodeCompletionCaseSensitivity;
  readonly sortByFrecency: boolean;
  readonly showParameterInfoPopup: boolean;
  readonly showDocumentationPopup: boolean;
  readonly insertSelectedOnCommitChars: boolean;
  readonly tabAcceptMode: CodeCompletionTabAcceptMode;
  readonly inlineCompletionMode: CodeCompletionInlineMode;
  readonly inlineCompletionDelayMs: number;
  readonly localFimBaseUrl: string;
  readonly localFimModel: string;
  readonly cloudCompletionConsent: boolean;
  readonly cloudOnboardingDismissed: boolean;
  readonly nextEditMode: CodeCompletionNextEditMode;
  readonly nextEditModel: string;
  readonly nextEditBaseUrl: string;
  readonly postfixExpandKey: PostfixExpandKeyKind;
  readonly disabledPostfixIds: readonly string[];
}

export interface PythonLanguageSettings {
  readonly interpreterPath: string;
  readonly serverPreference: PythonServerPreference;
  readonly ruffEnabled: boolean;
  readonly typeCheckingMode: PythonTypeCheckingMode;
}

export interface JavaLanguageSettings {
  readonly javaHome: string;
  readonly jdtlsPath: string;
  readonly mavenImportEnabled: boolean;
  readonly gradleImportEnabled: boolean;
}

export interface IdeSettingsDocument {
  readonly version: 1;
  readonly appearance: AppearanceSettings;
  readonly keymap: KeymapSettings;
  readonly editorGeneral: EditorGeneralSettings;
  readonly editorAppearance: EditorAppearanceSettings;
  readonly codeCompletion: CodeCompletionSettings;
  readonly pythonLanguage: PythonLanguageSettings;
  readonly javaLanguage: JavaLanguageSettings;
  readonly colorSchemeOverrides: ColorSchemeOverrideDocument;
  readonly languagesAndTools: LanguagesAndToolsSettings;
  readonly versionControl: VersionControlSettings;
  readonly directories: DirectoriesSettings;
  readonly buildDeployment: BuildDeploymentSettings;
}

export interface SettingsTreeNode {
  readonly id: SettingsPageId;
  readonly label: string;
  readonly breadcrumb: readonly string[];
  readonly keywords: readonly string[];
  readonly children?: readonly SettingsTreeNode[];
}

export interface ColorSchemeCategoryDescriptor {
  readonly id: ColorSchemeCategoryId;
  readonly label: string;
  readonly description: string;
}

export interface ColorTokenDescriptor {
  readonly id: string;
  readonly label: string;
  readonly category: ColorSchemeCategoryId;
  readonly group: string;
  readonly cssVar?: string;
  readonly sampleText: string;
  readonly defaults: ColorTokenStyleOverride;
}

export const SETTINGS_TREE: readonly SettingsTreeNode[] = [
  {
    id: 'appearance',
    label: 'Appearance & Behavior',
    breadcrumb: ['Appearance & Behavior', 'Appearance'],
    keywords: [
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
          'blink',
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
];

export const COLOR_SCHEME_CATEGORIES: readonly ColorSchemeCategoryDescriptor[] = [
  {
    id: 'general',
    label: 'General',
    description:
      'Editor diagnostics, TODOs, hyperlinks, search highlights, folding, and templates.',
  },
  {
    id: 'language-defaults',
    label: 'Language Defaults',
    description: 'Base syntax tokens inherited by all programming languages.',
  },
  {
    id: 'console',
    label: 'Console Colors',
    description: 'Terminal ANSI foreground, error, and log output styling.',
  },
  {
    id: 'diff-merge',
    label: 'Diff & Merge',
    description: 'Added, deleted, modified, and conflict gutter/line highlights.',
  },
  {
    id: 'vcs',
    label: 'VCS',
    description: 'Git file status colors for modified, untracked, and ignored files.',
  },
  {
    id: 'js-ts',
    label: 'JavaScript / TypeScript',
    description: 'TS/JS decorators, types, signals, and module imports.',
  },
  {
    id: 'angular-template',
    label: 'Angular Template',
    description: 'Control flow (@if/@for), structural bindings, and component selectors.',
  },
  {
    id: 'rust',
    label: 'Rust',
    description: 'Lifetimes, macros, traits, and unsafe blocks.',
  },
  {
    id: 'sql',
    label: 'SQL',
    description: 'SQL clauses, tables, columns, and parameter bindings.',
  },
  {
    id: 'html',
    label: 'HTML',
    description: 'Element tags, attributes, entities, and tag tree guides.',
  },
  {
    id: 'css',
    label: 'CSS',
    description: 'Selectors, custom properties (--dc-*), and units.',
  },
  {
    id: 'json',
    label: 'JSON',
    description: 'Property keys, strings, booleans, and numeric values.',
  },
  {
    id: 'xml',
    label: 'XML',
    description: 'XML namespaces, processing instructions, and CDATA blocks.',
  },
  {
    id: 'markdown',
    label: 'Markdown',
    description: 'Headings, inline code spans, blockquotes, and links.',
  },
  {
    id: 'dockerfile',
    label: 'Dockerfile',
    description: 'FROM/RUN/COPY instructions, build args, and image tags.',
  },
];

export const COLOR_SCHEME_TOKENS: readonly ColorTokenDescriptor[] = [
  // General (img_setup_color_scheme_general.png)
  {
    id: 'general.todo',
    label: 'TODO Comment',
    category: 'general',
    group: 'Code',
    cssVar: '--ed-token-todo',
    sampleText: '//TODO: Visit Dev Commander resources',
    defaults: {
      foreground: '#0073bf',
      background: null,
      bold: true,
      italic: true,
      underwaved: false,
      errorStripe: '#2b95ff',
    },
  },
  {
    id: 'general.hyperlink',
    label: 'Hyperlink',
    category: 'general',
    group: 'Hyperlinks',
    cssVar: '--ed-token-hyperlink',
    sampleText: 'https://github.com/krocon/dev-commander',
    defaults: {
      foreground: '#2563eb',
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'general.hyperlinkFollowed',
    label: 'Followed Hyperlink',
    category: 'general',
    group: 'Hyperlinks',
    cssVar: '--ed-token-hyperlink-followed',
    sampleText: 'https://angular.dev/ai/develop-with-ai',
    defaults: {
      foreground: '#7c3aed',
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'general.searchResult',
    label: 'Search Result',
    category: 'general',
    group: 'Search Results',
    cssVar: '--ed-search-match',
    sampleText: 'text',
    defaults: {
      foreground: null,
      background: '#fde68a',
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: '#d97706',
    },
  },
  {
    id: 'general.identifierUnderCaret',
    label: 'Identifier Under Caret',
    category: 'general',
    group: 'Identifiers',
    cssVar: '--ed-token-identifier-caret',
    sampleText: 'result',
    defaults: {
      foreground: null,
      background: '#ddd6fe',
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: '#8b5cf6',
    },
  },
  {
    id: 'general.foldedText',
    label: 'Folded Text',
    category: 'general',
    group: 'Text',
    cssVar: '--ed-token-folded',
    sampleText: 'Folded text',
    defaults: {
      foreground: '#4b5563',
      background: '#e5f5ec',
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'general.liveTemplateActive',
    label: 'Live Template (Active)',
    category: 'general',
    group: 'Live Templates',
    cssVar: '--ed-token-live-template',
    sampleText: 'active',
    defaults: {
      foreground: '#1d4ed8',
      background: '#dbeafe',
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'general.injectedLanguage',
    label: 'Injected Language Fragment',
    category: 'general',
    group: 'Code',
    cssVar: '--ed-token-injected',
    sampleText: '\\.(gif|jpg|png)$',
    defaults: {
      foreground: '#065f46',
      background: '#ecfdf5',
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'general.error',
    label: 'Error',
    category: 'general',
    group: 'Errors and Warnings',
    cssVar: '--ed-diag-error',
    sampleText: 'Error',
    defaults: {
      foreground: '#b91c1c',
      background: null,
      bold: false,
      italic: false,
      underwaved: true,
      errorStripe: '#dc2626',
    },
  },
  {
    id: 'general.warning',
    label: 'Warning',
    category: 'general',
    group: 'Errors and Warnings',
    cssVar: '--ed-diag-warning',
    sampleText: 'Warning',
    defaults: {
      foreground: '#92400e',
      background: '#fef3c7',
      bold: false,
      italic: false,
      underwaved: true,
      errorStripe: '#f59e0b',
    },
  },
  {
    id: 'general.weakWarning',
    label: 'Weak Warning',
    category: 'general',
    group: 'Errors and Warnings',
    cssVar: '--ed-diag-weak-warning',
    sampleText: 'Weak warning',
    defaults: {
      foreground: '#4b5563',
      background: null,
      bold: false,
      italic: false,
      underwaved: true,
      errorStripe: '#9ca3af',
    },
  },
  {
    id: 'general.deprecated',
    label: 'Deprecated Symbol',
    category: 'general',
    group: 'Errors and Warnings',
    cssVar: '--ed-token-deprecated',
    sampleText: 'Deprecated symbol',
    defaults: {
      foreground: '#6b7280',
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      strikethrough: true,
      errorStripe: null,
    },
  },
  {
    id: 'general.unused',
    label: 'Unused Symbol',
    category: 'general',
    group: 'Errors and Warnings',
    cssVar: '--ed-token-unused',
    sampleText: 'Unused symbol',
    defaults: {
      foreground: '#9ca3af',
      background: null,
      bold: false,
      italic: true,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'general.unknownSymbol',
    label: 'Unknown Symbol',
    category: 'general',
    group: 'Errors and Warnings',
    cssVar: '--ed-token-unknown',
    sampleText: 'Unknown symbol',
    defaults: {
      foreground: '#dc2626',
      background: null,
      bold: true,
      italic: false,
      underwaved: true,
      errorStripe: '#ef4444',
    },
  },
  // Language Defaults
  {
    id: 'lang.keyword',
    label: 'Keyword',
    category: 'language-defaults',
    group: 'Keywords',
    cssVar: '--syn-keyword',
    sampleText: 'export const',
    defaults: {
      foreground: '#0033b3',
      background: null,
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'lang.string',
    label: 'String Literal',
    category: 'language-defaults',
    group: 'Strings',
    cssVar: '--syn-string',
    sampleText: '"Dev Commander"',
    defaults: {
      foreground: '#067d17',
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'lang.number',
    label: 'Number',
    category: 'language-defaults',
    group: 'Literals',
    cssVar: '--syn-number',
    sampleText: '42',
    defaults: {
      foreground: '#1750eb',
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'lang.function',
    label: 'Function / Method',
    category: 'language-defaults',
    group: 'Identifiers',
    cssVar: '--syn-function',
    sampleText: 'computeFrame',
    defaults: {
      foreground: '#00627a',
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'lang.comment',
    label: 'Line Comment',
    category: 'language-defaults',
    group: 'Comments',
    cssVar: '--syn-comment',
    sampleText: '// Frame viewport slice',
    defaults: {
      foreground: '#6e7781',
      background: null,
      bold: false,
      italic: true,
      underwaved: false,
      errorStripe: null,
    },
  },
  // Console, Diff, VCS, and language-specific tokens
  {
    id: 'console.stdout',
    label: 'Console Standard Output',
    category: 'console',
    group: 'Console',
    cssVar: '--term-fg',
    sampleText: 'Built workspace in 1.8s',
    defaults: {
      foreground: '#1f2328',
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'console.stderr',
    label: 'Console Error Output',
    category: 'console',
    group: 'Console',
    cssVar: '--term-ansi-1',
    sampleText: 'error[E0382]: borrow of moved value',
    defaults: {
      foreground: '#cf222e',
      background: null,
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: '#cf222e',
    },
  },
  {
    id: 'diff.added',
    label: 'Added Lines',
    category: 'diff-merge',
    group: 'Diff',
    cssVar: '--ed-diff-added',
    sampleText: '+ added line',
    defaults: {
      foreground: '#116329',
      background: '#dafbe1',
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: '#2da44e',
    },
  },
  {
    id: 'diff.removed',
    label: 'Deleted Lines',
    category: 'diff-merge',
    group: 'Diff',
    cssVar: '--ed-diff-removed',
    sampleText: '- removed line',
    defaults: {
      foreground: '#a40e26',
      background: '#ffebe9',
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: '#cf222e',
    },
  },
  {
    id: 'vcs.modified',
    label: 'Modified File',
    category: 'vcs',
    group: 'File Status',
    cssVar: '--ed-diff-modified',
    sampleText: 'settings-dialog.component.ts',
    defaults: {
      foreground: '#0969da',
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: '#0969da',
    },
  },
  {
    id: 'jsts.decorator',
    label: 'TypeScript Decorator',
    category: 'js-ts',
    group: 'TypeScript',
    cssVar: '--syn-type',
    sampleText: '@Component',
    defaults: {
      foreground: '#9a6700',
      background: null,
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'angular.controlFlow',
    label: 'Angular Control Flow',
    category: 'angular-template',
    group: 'Control Flow',
    cssVar: '--syn-angular-control',
    sampleText: '@for (item of items(); track item.id)',
    defaults: {
      foreground: '#8250df',
      background: null,
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'rust.lifetime',
    label: 'Rust Lifetime',
    category: 'rust',
    group: 'Types',
    cssVar: '--syn-rust-lifetime',
    sampleText: "'static",
    defaults: {
      foreground: '#0e7490',
      background: null,
      bold: false,
      italic: true,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'sql.keyword',
    label: 'SQL Clause',
    category: 'sql',
    group: 'Queries',
    cssVar: '--syn-sql-keyword',
    sampleText: 'SELECT * FROM workspaces',
    defaults: {
      foreground: '#0033b3',
      background: null,
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'html.tag',
    label: 'HTML Tag Name',
    category: 'html',
    group: 'Markup',
    cssVar: '--syn-html-tag',
    sampleText: '<dc-settings-dialog>',
    defaults: {
      foreground: '#0550ae',
      background: null,
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'css.property',
    label: 'CSS Custom Property',
    category: 'css',
    group: 'Styles',
    cssVar: '--syn-property',
    sampleText: '--dc-bg-surface',
    defaults: {
      foreground: '#871094',
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'json.key',
    label: 'JSON Property Key',
    category: 'json',
    group: 'Structure',
    cssVar: '--syn-json-key',
    sampleText: '"ideThemeId"',
    defaults: {
      foreground: '#871094',
      background: null,
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'xml.attribute',
    label: 'XML Attribute',
    category: 'xml',
    group: 'Markup',
    cssVar: '--syn-xml-attr',
    sampleText: 'xmlns:dc="urn:dev-commander"',
    defaults: {
      foreground: '#1750eb',
      background: null,
      bold: false,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'markdown.heading',
    label: 'Markdown Heading',
    category: 'markdown',
    group: 'Document',
    cssVar: '--syn-md-heading',
    sampleText: '## Architecture Overview',
    defaults: {
      foreground: '#0033b3',
      background: null,
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
  {
    id: 'dockerfile.instruction',
    label: 'Dockerfile Instruction',
    category: 'dockerfile',
    group: 'Container',
    cssVar: '--syn-docker-instr',
    sampleText: 'FROM rust:1.86-slim',
    defaults: {
      foreground: '#0969da',
      background: null,
      bold: true,
      italic: false,
      underwaved: false,
      errorStripe: null,
    },
  },
];

export const DEFAULT_APPEARANCE_SETTINGS: AppearanceSettings = {
  ...DEFAULT_APPEARANCE_PREFERENCES,
  fullPathInWindowHeader: true,
  smoothScrolling: true,
  treeIndentGuides: false,
  treeSmallerIndents: false,
  showToolWindowBars: true,
  showToolWindowNames: false,
  supportScreenReaders: false,
  screenReaderMode: 'off',
  displayIconsInMenus: true,
  keepPopupsOpenForToggle: true,
  dragDropWithAltOnly: false,
};

export const DEFAULT_KEYMAP_SETTINGS: KeymapSettings = {
  activeProfile: 'webstorm-macos',
  overrides: {},
  useNationalLayouts: true,
};

export const DEFAULT_EDITOR_GENERAL_SETTINGS: EditorGeneralSettings = {
  mouseWheelZoom: true,
  mouseWheelZoomScope: 'all',
  dragAndDropCode: true,
  softWrapsEnabled: false,
  softWrapGlobs: '*.md; *.txt; *.rst; *.adoc',
  softWrapOriginalIndent: true,
  softWrapAdditionalIndent: 0,
  softWrapIndicatorsCurrentLineOnly: true,
  virtualSpaceAfterEol: false,
  virtualSpaceInsideTabs: false,
  virtualSpaceAtBottom: false,
  scrollOffsetVertical: 1,
  scrollJumpVertical: 0,
  scrollOffsetHorizontal: 3,
  scrollJumpHorizontal: 0,
  caretMoveByWords: 'currentBoundary',
  caretMoveLineBreak: 'nextPreviousLine',
  smoothScrolling: true,
  tabSize: 2,
  insertSpaces: true,
  detectEditorConfig: true,
  spellcheckEnabled: false,
  vimModeEnabled: false,
  vimUseCtrlKeys: true,
  vimPassthroughKeys: [],
};

export const DEFAULT_EDITOR_APPEARANCE_SETTINGS: EditorAppearanceSettings = {
  caretBlinkEnabled: true,
  caretBlinkMs: 500,
  smoothCaretBlinking: false,
  blockCaret: false,
  fullLineHeightCaret: false,
  smoothCaretMovement: 'snappy',
  showHardWrapGuides: true,
  hardWrapColumn: 100,
  showLineNumbers: true,
  lineNumberMode: 'absolute',
  methodSeparators: false,
  indentGuides: true,
  highlightOccurrences: true,
  showWhitespaces: 'none',
  stickyScroll: false,
  renderDocComments: false,
  editorFontForInlayHints: false,
  tagTreeHighlighting: true,
  tagTreeLevels: 6,
  tagTreeOpacity: 0.1,
  cssColorPreview: true,
  intentionBulb: true,
};

export const DEFAULT_COLOR_SCHEME_OVERRIDES: ColorSchemeOverrideDocument = {
  activeSchemeName: 'Islands Light (Default)',
  baseSchemeId: DEFAULT_APPEARANCE_PREFERENCES.editorSchemeId,
  customSchemes: {},
  tokenOverrides: {},
};

export const DEFAULT_LANGUAGES_AND_TOOLS_SETTINGS: LanguagesAndToolsSettings = {
  packageManager: 'pnpm',
  packageManagerPath: '/usr/local/bin/pnpm',
  nodePath: '/usr/local/bin/node',
  tsServerMode: 'workspace',
  lspFormattingPriority: 'primaryFirst',
  rustAnalyzerPath: 'rust-analyzer',
  sqlDefaultDialect: 'postgresql',
  dockerSocket: '/var/run/docker.sock',
  dockerDefaultRegistry: 'https://registry-1.docker.io',
  defaultShell: 'zsh',
  terminalCursorShape: 'bar',
  aiDefaultProvider: 'claude-code',
  aiInlineCompletionEnabled: true,
};

export const DEFAULT_VERSION_CONTROL_SETTINGS: VersionControlSettings = {
  autoFetchMinutes: 5,
  defaultDiffMode: 'sideBySide',
  signCommits: false,
  showInlineBlame: true,
  enableFileStatusColors: true,
  fileStatusColors: {},
};

export const DEFAULT_DIRECTORIES_SETTINGS: DirectoriesSettings = {
  excludedPatterns: 'node_modules; target; dist; .angular',
  sourceRoots: 'src; packages; crates',
  hideIgnoredFiles: false,
  selectOpenedFile: true,
};

export const DEFAULT_BUILD_DEPLOYMENT_SETTINGS: BuildDeploymentSettings = {
  parallelJobs: 4,
  autoSaveBeforeRun: true,
  openRunToolWindowOnStart: true,
};

export const DEFAULT_CODE_COMPLETION_SETTINGS: CodeCompletionSettings = {
  autoPopupEnabled: true,
  autoPopupDelayMs: 60,
  caseSensitivity: 'firstLetter',
  sortByFrecency: true,
  showParameterInfoPopup: true,
  showDocumentationPopup: true,
  insertSelectedOnCommitChars: false,
  tabAcceptMode: 'replace',
  inlineCompletionMode: 'localFullLine',
  inlineCompletionDelayMs: 140,
  localFimBaseUrl: 'http://127.0.0.1:11434',
  localFimModel: '',
  cloudCompletionConsent: false,
  cloudOnboardingDismissed: false,
  nextEditMode: 'off',
  nextEditModel: '',
  nextEditBaseUrl: 'http://127.0.0.1:11434',
  postfixExpandKey: 'tab',
  disabledPostfixIds: [],
};

export const DEFAULT_PYTHON_LANGUAGE_SETTINGS: PythonLanguageSettings = {
  interpreterPath: '',
  serverPreference: 'auto',
  ruffEnabled: true,
  typeCheckingMode: 'standard',
};

export const DEFAULT_JAVA_LANGUAGE_SETTINGS: JavaLanguageSettings = {
  javaHome: '',
  jdtlsPath: '',
  mavenImportEnabled: true,
  gradleImportEnabled: true,
};

export function createDefaultIdeSettings(): IdeSettingsDocument {
  return {
    version: 1,
    appearance: { ...DEFAULT_APPEARANCE_SETTINGS },
    keymap: {
      ...DEFAULT_KEYMAP_SETTINGS,
      overrides: {},
    },
    editorGeneral: { ...DEFAULT_EDITOR_GENERAL_SETTINGS },
    editorAppearance: { ...DEFAULT_EDITOR_APPEARANCE_SETTINGS },
    codeCompletion: {
      ...DEFAULT_CODE_COMPLETION_SETTINGS,
      disabledPostfixIds: [],
    },
    pythonLanguage: { ...DEFAULT_PYTHON_LANGUAGE_SETTINGS },
    javaLanguage: { ...DEFAULT_JAVA_LANGUAGE_SETTINGS },
    colorSchemeOverrides: {
      ...DEFAULT_COLOR_SCHEME_OVERRIDES,
      customSchemes: {},
      tokenOverrides: {},
    },
    languagesAndTools: { ...DEFAULT_LANGUAGES_AND_TOOLS_SETTINGS },
    versionControl: {
      ...DEFAULT_VERSION_CONTROL_SETTINGS,
      fileStatusColors: {},
    },
    directories: { ...DEFAULT_DIRECTORIES_SETTINGS },
    buildDeployment: { ...DEFAULT_BUILD_DEPLOYMENT_SETTINGS },
  };
}

export function cloneIdeSettings(doc: IdeSettingsDocument): IdeSettingsDocument {
  const customSchemes: Record<string, CustomColorScheme> = {};
  for (const [key, scheme] of Object.entries(doc.colorSchemeOverrides.customSchemes)) {
    const schemeTokens: Record<string, ColorTokenStyleOverride> = {};
    for (const [tokenId, style] of Object.entries(scheme.tokenOverrides)) {
      schemeTokens[tokenId] = { ...style };
    }
    customSchemes[key] = {
      name: scheme.name,
      baseSchemeId: scheme.baseSchemeId,
      tokenOverrides: schemeTokens,
    };
  }

  const tokenOverrides: Record<string, ColorTokenStyleOverride> = {};
  for (const [tokenId, style] of Object.entries(doc.colorSchemeOverrides.tokenOverrides)) {
    tokenOverrides[tokenId] = { ...style };
  }

  return {
    version: 1,
    appearance: { ...doc.appearance },
    keymap: {
      ...doc.keymap,
      overrides: { ...doc.keymap.overrides },
    },
    editorGeneral: { ...doc.editorGeneral },
    editorAppearance: { ...doc.editorAppearance },
    codeCompletion: {
      ...doc.codeCompletion,
      disabledPostfixIds: [...doc.codeCompletion.disabledPostfixIds],
    },
    pythonLanguage: { ...doc.pythonLanguage },
    javaLanguage: { ...doc.javaLanguage },
    colorSchemeOverrides: {
      activeSchemeName: doc.colorSchemeOverrides.activeSchemeName,
      baseSchemeId: doc.colorSchemeOverrides.baseSchemeId,
      customSchemes,
      tokenOverrides,
    },
    languagesAndTools: { ...doc.languagesAndTools },
    versionControl: {
      ...doc.versionControl,
      fileStatusColors: { ...doc.versionControl.fileStatusColors },
    },
    directories: { ...doc.directories },
    buildDeployment: { ...doc.buildDeployment },
  };
}

export function areSettingsEqual(a: IdeSettingsDocument, b: IdeSettingsDocument): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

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
): SettingsTreeNode[] {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return [...nodes];
  }
  const filtered: SettingsTreeNode[] = [];
  for (const node of nodes) {
    const matchedChildren = node.children?.length ? filterSettingsTree(needle, node.children) : [];
    const selfMatches =
      node.label.toLowerCase().includes(needle) ||
      node.breadcrumb.some((part) => part.toLowerCase().includes(needle)) ||
      node.keywords.some((kw) => kw.toLowerCase().includes(needle));
    if (selfMatches || matchedChildren.length > 0) {
      filtered.push({
        ...node,
        children: matchedChildren.length > 0 ? matchedChildren : node.children,
      });
    }
  }
  return filtered;
}

export function resolveColorTokenStyle(
  token: ColorTokenDescriptor,
  overrides: Readonly<Record<string, ColorTokenStyleOverride>>,
): ColorTokenStyleOverride {
  const custom = overrides[token.id];
  return custom ? { ...token.defaults, ...custom } : { ...token.defaults };
}
