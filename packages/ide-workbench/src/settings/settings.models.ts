import {
  AppearancePreferences,
  DEFAULT_APPEARANCE_PREFERENCES,
  KeymapProfileId,
} from '@dev-commander/ui-kit';

export type SettingsPageId =
  | 'appearance'
  | 'settings-sync'
  | 'keymap'
  | 'editor-general'
  | 'editor-code-completion'
  | 'editor-postfix-completion'
  | 'editor-live-templates'
  | 'editor-tabs'
  | 'editor-appearance'
  | 'editor-color-scheme'
  | 'version-control'
  | 'version-control-hosting'
  | 'directories'
  | 'build-deployment'
  | 'languages-frameworks'
  | 'languages-python'
  | 'languages-java'
  | 'tools'
  | 'updates-privacy';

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
  /** Optional self-hosted `dc-collab-relay` WebSocket URL (`wss://...`). Empty by default (no public relay). */
  readonly collabRelayUrl?: string;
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

export type CloneProtocolPreference = 'https' | 'ssh';

/** How `Update Project` brings in the commits of the upstream branch. */
export type UpdateProjectMethod = 'merge' | 'rebase';

export interface VersionControlSettings {
  readonly autoFetchMinutes: number;
  readonly defaultDiffMode: 'sideBySide' | 'unified';
  readonly signCommits: boolean;
  readonly showInlineBlame: boolean;
  readonly enableFileStatusColors: boolean;
  readonly fileStatusColors: FileStatusColorOverrides;
  /** Base folder of `Clone Repository`; empty = automatic (machine-specific, never synced). */
  readonly defaultCloneDirectory: string;
  /** Preferred protocol when selecting a repository from a connected hosting account. */
  readonly defaultCloneProtocol: CloneProtocolPreference;
  /** Last used (or here chosen) method of `Update Project`. */
  readonly updateProjectMethod: UpdateProjectMethod;
  /** `false`: `Update Project` runs `updateProjectMethod` without asking. */
  readonly showUpdateProjectDialog: boolean;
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

export interface ColorSchemeTokenCssVar {
  readonly id: string;
  readonly cssVar: string;
}

export const COLOR_SCHEME_TOKEN_CSS_VARS: readonly ColorSchemeTokenCssVar[] = [
  { id: 'general.todo', cssVar: '--ed-token-todo' },
  { id: 'general.hyperlink', cssVar: '--ed-token-hyperlink' },
  { id: 'general.hyperlinkFollowed', cssVar: '--ed-token-hyperlink-followed' },
  { id: 'general.searchResult', cssVar: '--ed-search-match' },
  { id: 'general.identifierUnderCaret', cssVar: '--ed-token-identifier-caret' },
  { id: 'general.foldedText', cssVar: '--ed-token-folded' },
  { id: 'general.liveTemplateActive', cssVar: '--ed-token-live-template' },
  { id: 'general.injectedLanguage', cssVar: '--ed-token-injected' },
  { id: 'general.error', cssVar: '--ed-diag-error' },
  { id: 'general.warning', cssVar: '--ed-diag-warning' },
  { id: 'general.weakWarning', cssVar: '--ed-diag-weak-warning' },
  { id: 'general.deprecated', cssVar: '--ed-token-deprecated' },
  { id: 'general.unused', cssVar: '--ed-token-unused' },
  { id: 'general.unknownSymbol', cssVar: '--ed-token-unknown' },
  { id: 'lang.keyword', cssVar: '--syn-keyword' },
  { id: 'lang.string', cssVar: '--syn-string' },
  { id: 'lang.number', cssVar: '--syn-number' },
  { id: 'lang.function', cssVar: '--syn-function' },
  { id: 'lang.comment', cssVar: '--syn-comment' },
  { id: 'console.stdout', cssVar: '--term-fg' },
  { id: 'console.stderr', cssVar: '--term-ansi-1' },
  { id: 'diff.added', cssVar: '--ed-diff-added' },
  { id: 'diff.removed', cssVar: '--ed-diff-removed' },
  { id: 'vcs.modified', cssVar: '--ed-diff-modified' },
  { id: 'jsts.decorator', cssVar: '--syn-type' },
  { id: 'angular.controlFlow', cssVar: '--syn-angular-control' },
  { id: 'rust.lifetime', cssVar: '--syn-rust-lifetime' },
  { id: 'sql.keyword', cssVar: '--syn-sql-keyword' },
  { id: 'html.tag', cssVar: '--syn-html-tag' },
  { id: 'css.property', cssVar: '--syn-property' },
  { id: 'json.key', cssVar: '--syn-json-key' },
  { id: 'xml.attribute', cssVar: '--syn-xml-attr' },
  { id: 'markdown.heading', cssVar: '--syn-md-heading' },
  { id: 'dockerfile.instruction', cssVar: '--syn-docker-instr' },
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
  collabRelayUrl: '',
};

export const DEFAULT_VERSION_CONTROL_SETTINGS: VersionControlSettings = {
  autoFetchMinutes: 5,
  defaultDiffMode: 'sideBySide',
  signCommits: false,
  showInlineBlame: false,
  enableFileStatusColors: true,
  fileStatusColors: {},
  defaultCloneDirectory: '',
  defaultCloneProtocol: 'https',
  updateProjectMethod: 'merge',
  showUpdateProjectDialog: true,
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

export function resolveColorTokenStyle(
  token: ColorTokenDescriptor,
  overrides: Readonly<Record<string, ColorTokenStyleOverride>>,
): ColorTokenStyleOverride {
  const custom = overrides[token.id];
  return custom ? { ...token.defaults, ...custom } : { ...token.defaults };
}
