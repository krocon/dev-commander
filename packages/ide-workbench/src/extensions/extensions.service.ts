import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import type { ThemeMode } from '@dev-commander/ui-kit';
import {
  ExtensionContributes,
  ExtensionDetailTab,
  ExtensionFilterTab,
  ExtensionKeymapConflict,
  ExtensionManifest,
  ExtensionPermission,
  ExtensionValidationIssue,
  ImportedKeybinding,
  ImportedLaunchConfig,
  ImportedSnippet,
  ImportedTaskConfig,
  ImportedThemeTokens,
  InstalledExtension,
  KeybindingImportResult,
  LocalFolderInstallPreview,
  MigrationImportReport,
  MigrationPasteKind,
  MigrationPreviewItem,
  SnippetContribution,
  ThemeContrastCheck,
  ThemeContribution,
} from './extensions.models';

export interface ExtensionsBackendApi {
  listExtensions(
    profileId?: string,
    workspaceRoot?: string | null,
  ): Promise<readonly InstalledExtension[]>;
  setExtensionEnabled(
    extensionId: string,
    enabled: boolean,
    profileId?: string,
  ): Promise<readonly InstalledExtension[]>;
  reloadExtensions(profileId?: string): Promise<readonly InstalledExtension[]>;
  previewLocalFolderInstall(folderPath: string): Promise<LocalFolderInstallPreview>;
  installFromFolder(folderPath: string, profileId?: string): Promise<InstalledExtension>;
  uninstallExtension(
    extensionId: string,
    profileId?: string,
  ): Promise<readonly InstalledExtension[]>;
  previewMigrationFromFolder(sourceDir: string): Promise<readonly MigrationPreviewItem[]>;
  runMigrationFromFolder(
    sourceDir: string,
    selectedIds: readonly string[],
  ): Promise<MigrationImportReport>;
  previewMigrationFromText(
    kind: MigrationPasteKind,
    content: string,
    sourceLabel?: string,
  ): Promise<MigrationImportReport>;
  applyMigrationReport(
    report: MigrationImportReport,
    profileId?: string,
  ): Promise<InstalledExtension>;
}

export const EXTENSIONS_BACKEND_API = new InjectionToken<ExtensionsBackendApi>(
  'DC_EXTENSIONS_BACKEND_API',
);

export const DEFAULT_EXTENSION_PROFILES: readonly string[] = [
  'default',
  'rust-systems',
  'fullstack-ts',
];

export interface PermissionDescriptor {
  readonly permission: ExtensionPermission;
  readonly label: string;
  readonly risk: 'low' | 'elevated';
  readonly description: string;
}

const PERMISSION_METADATA: Readonly<Record<ExtensionPermission, PermissionDescriptor>> = {
  workspaceRead: {
    permission: 'workspaceRead',
    label: 'Read Workspace Files',
    risk: 'low',
    description: 'Allows read-only inspection of open files and project configuration metadata.',
  },
  workspaceWrite: {
    permission: 'workspaceWrite',
    label: 'Modify Workspace Files',
    risk: 'elevated',
    description:
      'Allows writing generated templates or configuration updates inside the workspace.',
  },
  spawnLanguageServer: {
    permission: 'spawnLanguageServer',
    label: 'Spawn Language Server (LSP)',
    risk: 'elevated',
    description:
      'Permits launching declarative Language Server child processes configured in the manifest.',
  },
  mcpServer: {
    permission: 'mcpServer',
    label: 'Run MCP Tool Server',
    risk: 'elevated',
    description:
      'Permits registering an MCP tool server for AI workflows with explicit IDE context opt-in.',
  },
  webviewPanel: {
    permission: 'webviewPanel',
    label: 'Sandboxed Tool Panel',
    risk: 'low',
    description:
      'Allows rendering a sandboxed declarative panel constrained by an explicit strict CSP.',
  },
  network: {
    permission: 'network',
    label: 'Outbound Network Access',
    risk: 'elevated',
    description: 'Permits network requests to explicitly declared remote endpoints.',
  },
  clipboard: {
    permission: 'clipboard',
    label: 'Clipboard Read/Write',
    risk: 'low',
    description: 'Allows copying formatted snippets or diagnostics to the system clipboard.',
  },
  settingsWrite: {
    permission: 'settingsWrite',
    label: 'Update IDE Settings',
    risk: 'elevated',
    description: 'Allows persisting theme, keymap, or workspace profile overrides.',
  },
};

export function getPermissionDescriptor(permission: ExtensionPermission): PermissionDescriptor {
  return PERMISSION_METADATA[permission];
}

export function countManifestContributions(contributes: ExtensionContributes): number {
  return (
    contributes.themes.length +
    contributes.iconThemes.length +
    contributes.keymaps.length +
    contributes.snippets.length +
    contributes.liveTemplates.length +
    contributes.languages.length +
    contributes.languageServers.length +
    contributes.mcpServers.length +
    contributes.commands.length +
    contributes.panels.length
  );
}

export const SAMPLE_MIGRATION_INPUTS: Readonly<Record<MigrationPasteKind, string>> = {
  vscodeTheme: JSON.stringify(
    {
      name: 'Midnight Tokyo',
      type: 'dark',
      colors: {
        'editor.background': '#1a1b26',
        'editor.foreground': '#c0caf5',
        'sideBar.background': '#16161e',
        'activityBar.background': '#13131a',
        'panel.background': '#1a1b26',
        focusBorder: '#7aa2f7',
        'list.activeSelectionBackground': '#283457',
        'editor.lineHighlightBackground': '#24283b',
        'editor.selectionBackground': '#33467c',
        'editorLineNumber.foreground': '#737aa2',
        'statusBar.background': '#16161e',
      },
      tokenColors: [
        { scope: ['keyword', 'storage.type'], settings: { foreground: '#bb9af7' } },
        { scope: 'string', settings: { foreground: '#9ece6a' } },
        { scope: 'constant.numeric', settings: { foreground: '#ff9e64' } },
        { scope: 'entity.name.type', settings: { foreground: '#2ac3de' } },
        { scope: 'entity.name.function', settings: { foreground: '#7aa2f7' } },
        { scope: 'variable.other.property', settings: { foreground: '#73daca' } },
        { scope: 'comment', settings: { foreground: '#737aa2' } },
        { scope: 'keyword.operator', settings: { foreground: '#89ddff' } },
      ],
    },
    null,
    2,
  ),
  vscodeSnippets: `{
  // Angular 22 signal component snippet
  "Angular Signal Component": {
    "scope": "typescript",
    "prefix": ["ngsigcomp", "dcomp"],
    "body": [
      "@Component({",
      "  selector: 'dc-\${1:widget}',",
      "  template: \`<div>\${2:content}</div>\`,",
      "})",
      "export class \${3:Widget}Component {",
      "  readonly title = input<string>('\${4:Untitled}');$0",
      "}"
    ],
    "description": "Create an Angular 22 zoneless standalone component",
  },
}`,
  vscodeKeybindings: `[
  // Migrated from VS Code user keybindings.json
  { "key": "cmd+shift+p", "command": "workbench.action.showCommands" },
  { "key": "cmd+p", "command": "workbench.action.quickOpen" },
  { "key": "cmd+shift+f", "command": "workbench.action.findInFiles" },
  { "key": "alt+shift+f", "command": "editor.action.formatDocument", "when": "editorTextFocus" },
]`,
  webstormLiveTemplates: `<templateSet group="DevCommander TypeScript">
  <template name="rsig" value="readonly $NAME$ = signal&lt;$TYPE$&gt;($DEFAULT$);&#10;$END$" description="Create a readonly Angular Signal" toReformat="true">
    <variable name="NAME" expression="" defaultValue="&quot;state&quot;" alwaysStopAt="true" />
    <variable name="TYPE" expression="" defaultValue="&quot;string&quot;" alwaysStopAt="true" />
    <variable name="DEFAULT" expression="" defaultValue="&quot;''&quot;" alwaysStopAt="true" />
    <context>
      <option name="TypeScript" value="true" />
    </context>
  </template>
  <template name="rcomp" value="readonly $NAME$ = computed(() =&gt; $EXPR$);$END$" description="Create a readonly Angular computed signal" toReformat="true">
    <variable name="NAME" expression="" defaultValue="&quot;derived&quot;" alwaysStopAt="true" />
    <variable name="EXPR" expression="" defaultValue="&quot;this.state()&quot;" alwaysStopAt="true" />
    <context>
      <option name="TypeScript" value="true" />
    </context>
  </template>
</templateSet>`,
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/**
 * Strips UTF-8 BOM, line comments (`//`), block comments (`/* ... *\/`), and trailing commas
 * from JSONC files without altering string literals.
 */
export function stripJsonc(input: string): string {
  const src = input.replace(/^\uFEFF/, '');
  let noComments = '';
  let inString = false;
  let escaped = false;

  for (let i = 0; i < src.length; i += 1) {
    const ch = src[i] ?? '';
    const next = src[i + 1] ?? '';

    if (inString) {
      noComments += ch;
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === '"') {
        inString = false;
      }
      continue;
    }

    if (ch === '"') {
      inString = true;
      noComments += ch;
      continue;
    }

    if (ch === '/' && next === '/') {
      i += 2;
      while (i < src.length && src[i] !== '\n') {
        i += 1;
      }
      if (i < src.length && src[i] === '\n') {
        noComments += '\n';
      }
      continue;
    }

    if (ch === '/' && next === '*') {
      i += 2;
      while (i + 1 < src.length && !(src[i] === '*' && src[i + 1] === '/')) {
        if (src[i] === '\n') {
          noComments += '\n';
        }
        i += 1;
      }
      i += 1;
      continue;
    }

    noComments += ch;
  }

  let cleaned = '';
  inString = false;
  escaped = false;
  for (let i = 0; i < noComments.length; i += 1) {
    const ch = noComments[i] ?? '';
    if (inString) {
      cleaned += ch;
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === '"') {
        inString = false;
      }
      continue;
    }

    if (ch === '"') {
      inString = true;
      cleaned += ch;
      continue;
    }

    if (ch === ',') {
      let j = i + 1;
      while (j < noComments.length && /\s/.test(noComments[j] ?? '')) {
        j += 1;
      }
      const lookahead = noComments[j];
      if (lookahead === '}' || lookahead === ']') {
        continue;
      }
    }

    cleaned += ch;
  }

  return cleaned;
}

function parseHexToRgb(hex: string): readonly [number, number, number] | null {
  const cleaned = hex.trim().replace(/^#/, '');
  if (/^[0-9a-fA-F]{3}$/.test(cleaned)) {
    const r = Number.parseInt((cleaned[0] ?? '0') + (cleaned[0] ?? '0'), 16);
    const g = Number.parseInt((cleaned[1] ?? '0') + (cleaned[1] ?? '0'), 16);
    const b = Number.parseInt((cleaned[2] ?? '0') + (cleaned[2] ?? '0'), 16);
    return [r, g, b];
  }
  if (/^[0-9a-fA-F]{6}$/.test(cleaned) || /^[0-9a-fA-F]{8}$/.test(cleaned)) {
    const r = Number.parseInt(cleaned.slice(0, 2), 16);
    const g = Number.parseInt(cleaned.slice(2, 4), 16);
    const b = Number.parseInt(cleaned.slice(4, 6), 16);
    return [r, g, b];
  }
  return null;
}

function relativeLuminance(rgb: readonly [number, number, number]): number {
  const channels = rgb.map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return (channels[0] ?? 0) * 0.2126 + (channels[1] ?? 0) * 0.7152 + (channels[2] ?? 0) * 0.0722;
}

export function computeContrastRatio(fgHex: string, bgHex: string): number {
  const fg = parseHexToRgb(fgHex);
  const bg = parseHexToRgb(bgHex);
  if (!fg || !bg) {
    return 1;
  }
  const l1 = relativeLuminance(fg);
  const l2 = relativeLuminance(bg);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return Math.round(((lighter + 0.05) / (darker + 0.05)) * 100) / 100;
}

function normalizeHex(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed.startsWith('#')) {
    return null;
  }
  const body = trimmed.slice(1);
  if (/^[0-9a-fA-F]{3}$/.test(body)) {
    return `#${body[0]}${body[0]}${body[1]}${body[1]}${body[2]}${body[2]}`.toLowerCase();
  }
  if (/^[0-9a-fA-F]{6}$/.test(body)) {
    return `#${body.toLowerCase()}`;
  }
  if (/^[0-9a-fA-F]{8}$/.test(body)) {
    return `#${body.slice(0, 6).toLowerCase()}`;
  }
  return null;
}

function slugifyId(raw: string, fallback: string): string {
  const slug = raw
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return slug || fallback;
}

const VSCODE_COLOR_TO_UI_TOKEN: Readonly<Record<string, string>> = {
  'activityBar.background': '--dc-bg-canvas',
  'sideBar.background': '--dc-bg-surface',
  'panel.background': '--dc-bg-surface-alt',
  'statusBar.background': '--dc-bg-header',
  'list.hoverBackground': '--dc-bg-hover',
  'list.activeSelectionBackground': '--dc-bg-selected',
  'sideBar.border': '--dc-border',
  'panel.border': '--dc-border-subtle',
  foreground: '--dc-text',
  descriptionForeground: '--dc-text-muted',
  focusBorder: '--dc-accent',
  'button.background': '--dc-accent',
  'button.foreground': '--dc-accent-fg',
};

const VSCODE_COLOR_TO_EDITOR_TOKEN: Readonly<Record<string, string>> = {
  'editor.background': '--ed-bg',
  'editorGutter.background': '--ed-gutter-bg',
  'editorLineNumber.foreground': '--ed-gutter-fg',
  'editor.foreground': '--ed-text',
  'editorCursor.foreground': '--ed-caret',
  'editor.lineHighlightBackground': '--ed-line-highlight',
  'editor.selectionBackground': '--ed-selection',
};

function mapScopeToSyntaxToken(scope: string): string | null {
  const s = scope.trim().toLowerCase();
  if (s.startsWith('comment')) {
    return '--syn-comment';
  }
  if (s.startsWith('keyword.operator') || s.includes('punctuation.operator')) {
    return '--syn-operator';
  }
  if (s.startsWith('keyword') || s.startsWith('storage')) {
    return '--syn-keyword';
  }
  if (s.startsWith('string')) {
    return '--syn-string';
  }
  if (s.startsWith('constant.numeric')) {
    return '--syn-number';
  }
  if (s.startsWith('entity.name.function') || s.startsWith('support.function')) {
    return '--syn-function';
  }
  if (
    s.startsWith('entity.name.type') ||
    s.startsWith('entity.name.class') ||
    s.startsWith('support.type')
  ) {
    return '--syn-type';
  }
  if (s.startsWith('variable.other.property') || s.startsWith('support.type.property-name')) {
    return '--syn-property';
  }
  return null;
}

export function convertVscodeThemeJson(
  rawJson: string,
  fallbackName = 'Imported VS Code Theme',
): ImportedThemeTokens {
  const parsed: unknown = JSON.parse(stripJsonc(rawJson));
  if (!isRecord(parsed)) {
    throw new Error('VS Code theme JSON must be an object with "colors" or "tokenColors".');
  }

  const name =
    typeof parsed['name'] === 'string' && parsed['name'].trim().length > 0
      ? parsed['name'].trim()
      : fallbackName;
  const typeRaw = typeof parsed['type'] === 'string' ? parsed['type'].toLowerCase() : 'dark';
  const mode: ThemeMode = typeRaw === 'light' ? 'light' : 'dark';

  const uiTokens: Record<string, string> = {};
  const editorTokens: Record<string, string> = {};
  const syntaxTokens: Record<string, string> = {};
  const unmappedKeys: string[] = [];

  const colors = parsed['colors'];
  if (isRecord(colors)) {
    for (const [key, val] of Object.entries(colors)) {
      if (typeof val !== 'string') {
        continue;
      }
      const hex = normalizeHex(val);
      if (!hex) {
        continue;
      }
      const uiToken = VSCODE_COLOR_TO_UI_TOKEN[key];
      const edToken = VSCODE_COLOR_TO_EDITOR_TOKEN[key];
      if (uiToken) {
        uiTokens[uiToken] = hex;
      }
      if (edToken) {
        editorTokens[edToken] = hex;
      }
      if (!uiToken && !edToken) {
        unmappedKeys.push(key);
      }
    }
  }

  // Ensure essential UI/Editor baseline tokens exist when partial themes omit them.
  if (!uiTokens['--dc-bg-surface'] && editorTokens['--ed-bg']) {
    uiTokens['--dc-bg-surface'] = editorTokens['--ed-bg'];
  }
  if (!uiTokens['--dc-bg-canvas']) {
    uiTokens['--dc-bg-canvas'] =
      uiTokens['--dc-bg-surface'] ?? (mode === 'dark' ? '#141720' : '#eef0f4');
  }
  if (!uiTokens['--dc-text'] && editorTokens['--ed-text']) {
    uiTokens['--dc-text'] = editorTokens['--ed-text'];
  }
  if (!uiTokens['--dc-accent']) {
    uiTokens['--dc-accent'] = mode === 'dark' ? '#63b3ed' : '#2563eb';
  }
  if (!uiTokens['--dc-accent-fg']) {
    uiTokens['--dc-accent-fg'] = mode === 'dark' ? '#0f172a' : '#ffffff';
  }

  const tokenColors = parsed['tokenColors'];
  if (Array.isArray(tokenColors)) {
    for (const entry of tokenColors) {
      if (!isRecord(entry) || !isRecord(entry['settings'])) {
        continue;
      }
      const fgRaw = entry['settings']['foreground'];
      if (typeof fgRaw !== 'string') {
        continue;
      }
      const fgHex = normalizeHex(fgRaw);
      if (!fgHex) {
        continue;
      }
      const scopeRaw = entry['scope'];
      const scopes: string[] = Array.isArray(scopeRaw)
        ? scopeRaw.filter((s): s is string => typeof s === 'string')
        : typeof scopeRaw === 'string'
          ? scopeRaw.split(',')
          : [];
      for (const scope of scopes) {
        const synToken = mapScopeToSyntaxToken(scope);
        if (synToken && !syntaxTokens[synToken]) {
          syntaxTokens[synToken] = fgHex;
        }
      }
    }
  }

  const allTokens: Record<string, string> = {
    ...uiTokens,
    ...editorTokens,
    ...syntaxTokens,
  };

  const pairsToCheck: readonly {
    readonly pairLabel: string;
    readonly fgToken: string;
    readonly bgToken: string;
    readonly minRequired: number;
  }[] = [
    {
      pairLabel: 'UI Text / Surface',
      fgToken: '--dc-text',
      bgToken: '--dc-bg-surface',
      minRequired: 4.5,
    },
    {
      pairLabel: 'Editor Text / Background',
      fgToken: '--ed-text',
      bgToken: '--ed-bg',
      minRequired: 4.5,
    },
    {
      pairLabel: 'Accent / Surface',
      fgToken: '--dc-accent',
      bgToken: '--dc-bg-surface',
      minRequired: 3.0,
    },
    {
      pairLabel: 'Accent Foreground / Accent',
      fgToken: '--dc-accent-fg',
      bgToken: '--dc-accent',
      minRequired: 4.5,
    },
  ];

  const contrastChecks: ThemeContrastCheck[] = [];
  const wcagAaWarnings: string[] = [];

  for (const check of pairsToCheck) {
    const fg = allTokens[check.fgToken];
    const bg = allTokens[check.bgToken];
    if (!fg || !bg) {
      continue;
    }
    const ratio = computeContrastRatio(fg, bg);
    const passesWcagAa = ratio >= check.minRequired;
    contrastChecks.push({
      pairLabel: check.pairLabel,
      foregroundToken: check.fgToken,
      backgroundToken: check.bgToken,
      foreground: fg,
      background: bg,
      ratio,
      minRequired: check.minRequired,
      passesWcagAa,
    });
    if (!passesWcagAa) {
      wcagAaWarnings.push(
        `${check.pairLabel} (${fg} on ${bg}) contrast ${ratio}:1 is below WCAG AA ${check.minRequired}:1`,
      );
    }
  }

  return {
    id: slugifyId(name, 'imported-theme'),
    name,
    mode,
    uiTokens,
    editorTokens,
    syntaxTokens,
    allTokens,
    contrastChecks,
    wcagAaWarnings,
    unmappedKeys,
  };
}

function extractPlaceholders(lines: readonly string[]): readonly string[] {
  const found = new Set<string>();
  const joined = lines.join('\n');
  const regex = /\$\{(\d+)(?::([^}]+))?\}|\$(\d+)/g;
  let match = regex.exec(joined);
  while (match !== null) {
    const index = match[1] ?? match[3] ?? '0';
    const label = match[2];
    found.add(label ? `$${index}:${label}` : `$${index}`);
    match = regex.exec(joined);
  }
  return [...found];
}

export function convertVscodeSnippetsJson(
  rawJson: string,
  languageHint = 'typescript',
): readonly ImportedSnippet[] {
  const parsed: unknown = JSON.parse(stripJsonc(rawJson));
  if (!isRecord(parsed)) {
    throw new Error('VS Code snippets JSON must be an object mapping snippet names to entries.');
  }

  const snippets: ImportedSnippet[] = [];
  for (const [name, entry] of Object.entries(parsed)) {
    if (!isRecord(entry)) {
      continue;
    }
    const rawPrefix = entry['prefix'];
    const prefixes: string[] = Array.isArray(rawPrefix)
      ? rawPrefix.filter((p): p is string => typeof p === 'string' && p.trim().length > 0)
      : typeof rawPrefix === 'string' && rawPrefix.trim().length > 0
        ? [rawPrefix.trim()]
        : [];

    const rawBody = entry['body'];
    const body: string[] = Array.isArray(rawBody)
      ? rawBody.filter((l): l is string => typeof l === 'string')
      : typeof rawBody === 'string'
        ? rawBody.split(/\r?\n/)
        : [];

    if (prefixes.length === 0 || body.length === 0) {
      continue;
    }

    const scopeRaw = typeof entry['scope'] === 'string' ? entry['scope'].trim() : '';
    const language = scopeRaw ? scopeRaw.split(',')[0]?.trim() || languageHint : languageHint;
    const description =
      typeof entry['description'] === 'string' ? entry['description'].trim() : name;

    snippets.push({
      id: slugifyId(`${language}-${prefixes[0] ?? name}`, `snippet-${snippets.length + 1}`),
      name,
      prefix: prefixes[0] ?? name,
      language,
      body,
      description,
      sourceIde: 'vsCode',
      reformat: true,
      placeholders: extractPlaceholders(body),
    });
  }

  return snippets;
}

const VSCODE_COMMAND_MAP: Readonly<Record<string, string>> = {
  'workbench.action.showCommands': 'commandPalette.open',
  'workbench.action.quickOpen': 'quickNav.files',
  'workbench.action.findInFiles': 'search.findInFiles',
  'workbench.action.replaceInFiles': 'search.replaceInFiles',
  'workbench.action.terminal.toggleTerminal': 'toolWindow.terminal',
  'workbench.action.files.save': 'file.save',
  'editor.action.formatDocument': 'editor.formatDocument',
  'editor.action.commentLine': 'editor.toggleLineComment',
  'editor.action.revealDefinition': 'editor.goToDefinition',
  'editor.action.rename': 'editor.renameSymbol',
};

const SYSTEM_SHORTCUTS: ReadonlySet<string> = new Set<string>(['Mod+Q', 'Mod+H', 'Mod+Tab']);

function normalizeShortcutChord(rawKey: string): string {
  return rawKey
    .trim()
    .split(/\s+/)
    .map((part) =>
      part
        .split('+')
        .map((tok) => {
          const lower = tok.trim().toLowerCase();
          if (lower === 'cmd' || lower === 'meta' || lower === 'ctrlcmd') {
            return 'Mod';
          }
          if (lower === 'ctrl' || lower === 'control') {
            return 'Ctrl';
          }
          if (lower === 'shift') {
            return 'Shift';
          }
          if (lower === 'alt' || lower === 'option') {
            return 'Alt';
          }
          return tok.length === 1 ? tok.toUpperCase() : tok;
        })
        .join('+'),
    )
    .join(' ');
}

export function convertVscodeKeybindingsJson(rawJson: string): KeybindingImportResult {
  const parsed: unknown = JSON.parse(stripJsonc(rawJson));
  if (!Array.isArray(parsed)) {
    throw new Error('VS Code keybindings.json must be a JSON array.');
  }

  const bindings: ImportedKeybinding[] = [];
  const warnings: string[] = [];
  const conflicts: ExtensionKeymapConflict[] = [];
  const byShortcut = new Map<string, string[]>();

  for (const item of parsed) {
    if (!isRecord(item)) {
      continue;
    }
    const rawKey = typeof item['key'] === 'string' ? item['key'].trim() : '';
    const rawCommand = typeof item['command'] === 'string' ? item['command'].trim() : '';
    if (!rawKey || !rawCommand) {
      continue;
    }
    const isRemoval = rawCommand.startsWith('-');
    const cleanCommand = isRemoval ? rawCommand.slice(1) : rawCommand;
    const mappedAction = VSCODE_COMMAND_MAP[cleanCommand];
    const actionId = mappedAction ?? `vscode.${cleanCommand}`;
    const shortcut = normalizeShortcutChord(rawKey);
    const when =
      typeof item['when'] === 'string' && item['when'].trim() ? item['when'].trim() : 'global';

    bindings.push({
      sourceCommand: rawCommand,
      actionId,
      rawKey,
      shortcut,
      when,
      isRemoval,
      mapped: mappedAction !== undefined,
    });

    if (!mappedAction) {
      warnings.push(`Unmapped VS Code command "${cleanCommand}" kept as "${actionId}".`);
    }

    if (!isRemoval) {
      const existing = byShortcut.get(shortcut) ?? [];
      existing.push(actionId);
      byShortcut.set(shortcut, existing);

      if (SYSTEM_SHORTCUTS.has(shortcut)) {
        conflicts.push({
          shortcut,
          kind: 'systemShortcut',
          actionIds: [actionId],
          message: `Shortcut "${shortcut}" conflicts with an OS system shortcut.`,
        });
      }
    }
  }

  for (const [shortcut, actionIds] of byShortcut.entries()) {
    if (actionIds.length > 1) {
      conflicts.push({
        shortcut,
        kind: 'actionCollision',
        actionIds,
        message: `Shortcut "${shortcut}" is assigned to multiple actions (${actionIds.join(', ')}).`,
      });
    }
  }

  return { bindings, conflicts, warnings };
}

function decodeXmlEntities(raw: string): string {
  return raw
    .replace(/&#10;/g, '\n')
    .replace(/&#13;/g, '\r')
    .replace(/&#9;/g, '\t')
    .replace(/&quot;/g, '"')
    .replace(/&apos;/g, "'")
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&amp;/g, '&');
}

function parseXmlAttributes(attrSource: string): Record<string, string> {
  const attrs: Record<string, string> = {};
  const attrRegex = /([A-Za-z0-9_:-]+)\s*=\s*"([^"]*)"/g;
  let match = attrRegex.exec(attrSource);
  while (match !== null) {
    const key = match[1];
    const value = match[2] ?? '';
    if (key) {
      attrs[key] = decodeXmlEntities(value);
    }
    match = attrRegex.exec(attrSource);
  }
  return attrs;
}

function mapWebstormContextToLanguage(contextName: string): string {
  const lower = contextName.toLowerCase();
  if (lower.includes('typescript')) {
    return 'typescript';
  }
  if (lower.includes('javascript') || lower.includes('ecma')) {
    return 'javascript';
  }
  if (lower.includes('html')) {
    return 'html';
  }
  if (lower.includes('css') || lower.includes('scss')) {
    return 'css';
  }
  if (lower.includes('rust')) {
    return 'rust';
  }
  if (lower.includes('sql')) {
    return 'sql';
  }
  if (lower.includes('json')) {
    return 'json';
  }
  return '*';
}

export function convertWebstormLiveTemplatesXml(rawXml: string): readonly ImportedSnippet[] {
  const templates: ImportedSnippet[] = [];
  const blockRegex = /<template\b([^>]*?)(?:\/>|>([\s\S]*?)<\/template>)/gi;
  let match = blockRegex.exec(rawXml);

  while (match !== null) {
    const attrs = parseXmlAttributes(match[1] ?? '');
    const inner = match[2] ?? '';
    const prefix = (attrs['name'] ?? '').trim();
    const rawValue = attrs['value'] ?? '';
    if (!prefix || !rawValue) {
      match = blockRegex.exec(rawXml);
      continue;
    }

    const defaultsByVar = new Map<string, string>();
    const varRegex = /<variable\b([^>]*)\/?>/gi;
    let varMatch = varRegex.exec(inner);
    while (varMatch !== null) {
      const vAttrs = parseXmlAttributes(varMatch[1] ?? '');
      const varName = vAttrs['name'];
      if (varName) {
        const defaultRaw = (vAttrs['defaultValue'] ?? '').trim().replace(/^"(.*)"$/, '$1');
        defaultsByVar.set(varName, defaultRaw);
      }
      varMatch = varRegex.exec(inner);
    }

    let language = '*';
    const ctxRegex = /<option\b([^>]*)\/?>/gi;
    let ctxMatch = ctxRegex.exec(inner);
    while (ctxMatch !== null) {
      const cAttrs = parseXmlAttributes(ctxMatch[1] ?? '');
      if ((cAttrs['value'] ?? '').toLowerCase() === 'true' && cAttrs['name']) {
        language = mapWebstormContextToLanguage(cAttrs['name']);
        break;
      }
      ctxMatch = ctxRegex.exec(inner);
    }

    const tabStopMap = new Map<string, number>();
    let nextTabStop = 1;
    const translated = rawValue.replace(/\$([A-Za-z0-9_]*)\$/g, (_full, varName: string) => {
      if (varName === '') {
        return '\\$';
      }
      if (varName === 'END') {
        return '$0';
      }
      if (varName === 'SELECTION') {
        return '$TM_SELECTED_TEXT';
      }
      let idx = tabStopMap.get(varName);
      if (idx === undefined) {
        idx = nextTabStop;
        nextTabStop += 1;
        tabStopMap.set(varName, idx);
        const defVal = defaultsByVar.get(varName);
        return defVal ? `\${${idx}:${defVal}}` : `\${${idx}:${varName}}`;
      }
      return `$${idx}`;
    });

    const body = translated.replace(/\r\n/g, '\n').split('\n');
    const description = (attrs['description'] ?? '').trim() || `WebStorm live template "${prefix}"`;
    const reformat = (attrs['toReformat'] ?? 'true').toLowerCase() !== 'false';

    templates.push({
      id: slugifyId(`ws-${language}-${prefix}`, `ws-template-${templates.length + 1}`),
      name: prefix,
      prefix,
      language,
      body,
      description,
      sourceIde: 'webStorm',
      reformat,
      placeholders: extractPlaceholders(body),
    });

    match = blockRegex.exec(rawXml);
  }

  if (templates.length === 0) {
    throw new Error('No <template name="..." value="..."> entries found in WebStorm XML.');
  }

  return templates;
}

function createEmptyContributes(): ExtensionContributes {
  return {
    themes: [],
    iconThemes: [],
    keymaps: [],
    snippets: [],
    liveTemplates: [],
    languages: [],
    languageServers: [],
    mcpServers: [],
    commands: [],
    panels: [],
  };
}

function createSeedExtensions(): readonly InstalledExtension[] {
  return [
    {
      manifest: {
        id: 'dev-commander.sample-language-pack',
        name: 'Sample Language Pack',
        version: '0.1.0',
        publisher: 'dev-commander',
        description:
          'Built-in reference extension contributing the Nordic Aurora theme, KDL/DCLang language definition, snippets, and live templates.',
        license: 'MIT',
        icon: 'puzzle',
        readmePath: null,
        categories: ['Themes', 'Languages', 'Snippets'],
        engines: { devCommander: '>=0.1.0' },
        permissions: [],
        contributes: {
          ...createEmptyContributes(),
          themes: [
            {
              id: 'nordic-aurora',
              label: 'Nordic Aurora',
              mode: 'dark',
              path: null,
              tokens: {
                '--dc-bg-canvas': '#12161f',
                '--dc-bg-surface': '#1a202c',
                '--dc-bg-surface-alt': '#222938',
                '--dc-text': '#edf2f7',
                '--dc-text-muted': '#a0aec0',
                '--dc-accent': '#63b3ed',
                '--dc-accent-fg': '#0f172a',
                '--ed-bg': '#151b26',
                '--ed-text': '#e2e8f0',
                '--syn-keyword': '#c792ea',
                '--syn-string': '#a3e635',
                '--syn-function': '#63b3ed',
              },
              description:
                'WCAG AA verified Arctic dark palette from the built-in Sample Language Pack',
            },
          ],
          snippets: [
            {
              id: 'dclang-node',
              language: 'dclang',
              prefix: 'dcnode',
              body: ['${1:node} "${2:name}" {', '  ${0}', '}'],
              description: 'Insert a DCLang / KDL configuration node',
              isPostfix: false,
              reformat: true,
              path: null,
            },
            {
              id: 'ts-signal-computed',
              language: 'typescript',
              prefix: 'dcsig',
              body: [
                "readonly ${1:state} = signal<${2:string}>(${3:''});",
                'readonly ${4:derived} = computed(() => this.${1:state}());$0',
              ],
              description: 'Angular zoneless signal + computed pair',
              isPostfix: false,
              reformat: true,
              path: null,
            },
          ],
          liveTemplates: [
            {
              id: 'dclang-profile',
              language: 'dclang',
              prefix: 'dcprof',
              body: ['profile "${1:default}" {', '  theme "${2:nordic-aurora}"', '  $0', '}'],
              description: 'Create a workspace profile block',
              isPostfix: false,
              reformat: true,
              path: null,
            },
          ],
          languages: [
            {
              id: 'dclang',
              aliases: ['Dev Commander Config', 'KDL'],
              extensions: ['.dclang', '.kdl'],
              filenames: ['dev-commander.kdl'],
              lineComment: '//',
              blockComment: ['/*', '*/'],
              autoClosingPairs: [
                { open: '{', close: '}' },
                { open: '[', close: ']' },
                { open: '(', close: ')' },
                { open: '"', close: '"' },
              ],
              grammarPath: null,
              grammarFormat: 'textmate',
            },
          ],
          commands: [
            {
              id: 'dev-commander.sampleLanguagePack.insertHeader',
              title: 'Insert DCLang Config Header',
              category: 'Sample Language Pack',
              icon: 'file-code',
              defaultShortcut: null,
              when: 'editor',
            },
          ],
        },
      },
      source: 'builtIn',
      enabled: true,
      installDir: null,
      readmeMarkdown:
        '# Dev Commander Sample Language Pack\n\nBundled reference extension demonstrating declarative themes (Nordic Aurora), custom languages (.dclang, .kdl), snippets, and live templates with zero elevated permissions.',
      issues: [],
      valid: true,
    },
    {
      manifest: {
        id: 'dev-commander.python-lsp-pack',
        name: 'Python & Pyright Pack',
        version: '1.2.0',
        publisher: 'dev-commander',
        description:
          'Declarative Pyright language server integration, Python grammar metadata, and FastAPI/pytest snippets.',
        license: 'MIT',
        icon: 'code',
        readmePath: 'README.md',
        categories: ['Languages', 'LSP', 'Snippets'],
        engines: { devCommander: '>=0.1.0' },
        permissions: ['spawnLanguageServer', 'workspaceRead'],
        contributes: {
          ...createEmptyContributes(),
          languages: [
            {
              id: 'python',
              aliases: ['Python', 'py'],
              extensions: ['.py', '.pyi'],
              filenames: ['pyproject.toml'],
              lineComment: '#',
              blockComment: null,
              autoClosingPairs: [
                { open: '(', close: ')' },
                { open: '[', close: ']' },
                { open: '{', close: '}' },
              ],
              grammarPath: 'grammars/python.tmLanguage.json',
              grammarFormat: 'textmate',
            },
          ],
          languageServers: [
            {
              id: 'pyright-langserver',
              name: 'Pyright Language Server',
              languages: ['python'],
              command: 'pyright-langserver',
              args: ['--stdio'],
            },
          ],
          snippets: [
            {
              id: 'py-dataclass',
              language: 'python',
              prefix: 'dclass',
              body: ['@dataclass(frozen=True)', 'class ${1:Model}:', '    ${2:id}: ${3:str}$0'],
              description: 'Frozen Python dataclass definition',
              isPostfix: false,
              reformat: true,
              path: null,
            },
          ],
          commands: [
            {
              id: 'dev-commander.python.restartPyright',
              title: 'Restart Pyright Language Server',
              category: 'Python',
              icon: 'refresh',
              defaultShortcut: null,
              when: 'editor',
            },
          ],
        },
      },
      source: 'global',
      enabled: true,
      installDir: '~/.config/dev-commander/extensions/dev-commander.python-lsp-pack',
      readmeMarkdown:
        '# Python & Pyright Pack\n\nProvides static type checking, completions, and go-to-definition for Python workspaces via `pyright-langserver --stdio`.',
      issues: [],
      valid: true,
    },
    {
      manifest: {
        id: 'dev-commander.go-toolkit',
        name: 'Go & gopls Toolkit',
        version: '0.9.4',
        publisher: 'dev-commander',
        description:
          'Go language support powered by gopls, table-driven test live templates, and JetBrains-style Go keymap shortcuts.',
        license: 'Apache-2.0',
        icon: 'terminal',
        readmePath: 'README.md',
        categories: ['Languages', 'LSP', 'Keymaps'],
        engines: { devCommander: '>=0.1.0' },
        permissions: ['spawnLanguageServer'],
        contributes: {
          ...createEmptyContributes(),
          languages: [
            {
              id: 'go',
              aliases: ['Go', 'Golang'],
              extensions: ['.go'],
              filenames: ['go.mod', 'go.sum'],
              lineComment: '//',
              blockComment: ['/*', '*/'],
              autoClosingPairs: [
                { open: '{', close: '}' },
                { open: '(', close: ')' },
              ],
              grammarPath: null,
              grammarFormat: 'tree-sitter',
            },
          ],
          languageServers: [
            {
              id: 'gopls',
              name: 'gopls',
              languages: ['go'],
              command: 'gopls',
              args: ['serve'],
            },
          ],
          liveTemplates: [
            {
              id: 'go-err-check',
              language: 'go',
              prefix: 'iferr',
              body: ['if err != nil {', '\treturn ${1:err}', '}$0'],
              description: 'Idiomatic Go error return guard',
              isPostfix: false,
              reformat: true,
              path: null,
            },
          ],
          keymaps: [
            {
              id: 'go-toolkit-keys',
              label: 'Go Toolkit Actions',
              extends: 'default',
              bindings: [
                {
                  actionId: 'go.runPackageTests',
                  shortcut: 'Mod+Shift+G',
                  when: 'editor',
                },
              ],
            },
          ],
        },
      },
      source: 'global',
      enabled: true,
      installDir: '~/.config/dev-commander/extensions/dev-commander.go-toolkit',
      readmeMarkdown:
        '# Go & gopls Toolkit\n\nDeclarative `gopls` launcher with Go live templates (`iferr`) and package test commands.',
      issues: [],
      valid: true,
    },
    {
      manifest: {
        id: 'community.mcp-postgres-tools',
        name: 'PostgreSQL MCP Context Bridge',
        version: '0.4.2',
        publisher: 'community',
        description:
          'Preconfigured read-only MCP schema explorer for PostgreSQL databases used by the Dev Commander AI Assistant.',
        license: 'MIT',
        icon: 'server',
        readmePath: 'README.md',
        categories: ['AI & MCP', 'Databases'],
        engines: { devCommander: '>=0.1.0' },
        permissions: ['mcpServer', 'workspaceRead'],
        contributes: {
          ...createEmptyContributes(),
          mcpServers: [
            {
              id: 'postgres-schema-mcp',
              name: 'Postgres Schema Inspector',
              command: 'npx',
              args: ['-y', '@modelcontextprotocol/server-postgres', '--read-only'],
              description: 'Exposes read-only table schema inspection tools to dc-ai.',
              exposeIdeContextOptIn: true,
            },
          ],
        },
      },
      source: 'workspace',
      enabled: true,
      installDir: '.dev-commander/extensions/community.mcp-postgres-tools',
      readmeMarkdown:
        '# PostgreSQL MCP Context Bridge\n\nRegisters a read-only MCP server with explicit IDE context opt-in and zero raw credentials in manifest arguments.',
      issues: [],
      valid: true,
    },
    {
      manifest: {
        id: 'local.dracula-pro-bridge',
        name: 'Dracula Midnight Bridge',
        version: '0.2.1',
        publisher: 'local',
        description:
          'Local developer theme, icon pack, and sandboxed color contrast inspector panel.',
        license: 'MIT',
        icon: 'palette',
        readmePath: null,
        categories: ['Themes', 'Icons'],
        engines: { devCommander: '>=0.1.0' },
        permissions: ['webviewPanel'],
        contributes: {
          ...createEmptyContributes(),
          themes: [
            {
              id: 'dracula-midnight',
              label: 'Dracula Midnight',
              mode: 'dark',
              path: null,
              tokens: {
                '--dc-bg-canvas': '#191a21',
                '--dc-bg-surface': '#282a36',
                '--dc-text': '#f8f8f2',
                '--dc-accent': '#bd93f9',
                '--ed-bg': '#282a36',
                '--ed-text': '#f8f8f2',
                '--syn-keyword': '#ff79c6',
                '--syn-string': '#f1fa8c',
              },
              description: 'High-contrast Dracula dark theme',
            },
          ],
          iconThemes: [
            {
              id: 'dracula-icons',
              label: 'Dracula Minimal SVG Icons',
              path: 'icons/dracula-pack.json',
              description: 'Pastel monochrome file badges',
            },
          ],
          panels: [
            {
              id: 'dracula-contrast-audit',
              title: 'Theme Contrast Inspector',
              icon: 'palette',
              location: 'right',
              entryHtml: 'panels/contrast.html',
              csp: "default-src 'none'; style-src 'self'; img-src 'self' data:",
            },
          ],
        },
      },
      source: 'localDev',
      enabled: false,
      installDir: '.dev-commander/extensions/local.dracula-pro-bridge',
      readmeMarkdown:
        '# Dracula Midnight Bridge\n\nLocal development extension showcasing sandboxed panels with strict Content-Security-Policy.',
      issues: [],
      valid: true,
    },
  ];
}

/**
 * Deterministic browser-mode Extensions Manager & VS Code / WebStorm Migration Engine
 * so `pnpm start` and Vitest run seamlessly without Tauri filesystem access.
 */
export class BrowserExtensionsFake implements ExtensionsBackendApi {
  private extensions: InstalledExtension[] = [...createSeedExtensions()];
  private readonly disabledByProfile = new Map<string, Set<string>>([
    ['default', new Set<string>(['local.dracula-pro-bridge'])],
    [
      'rust-systems',
      new Set<string>(['dev-commander.python-lsp-pack', 'local.dracula-pro-bridge']),
    ],
    ['fullstack-ts', new Set<string>(['dev-commander.go-toolkit', 'local.dracula-pro-bridge'])],
  ]);

  private resolveForProfile(profileId = 'default'): readonly InstalledExtension[] {
    const disabled = this.disabledByProfile.get(profileId) ?? new Set<string>();
    return this.extensions.map((ext) => ({
      ...ext,
      enabled: !disabled.has(ext.manifest.id),
    }));
  }

  async listExtensions(
    profileId = 'default',
    _workspaceRoot?: string | null,
  ): Promise<readonly InstalledExtension[]> {
    return this.resolveForProfile(profileId);
  }

  async setExtensionEnabled(
    extensionId: string,
    enabled: boolean,
    profileId = 'default',
  ): Promise<readonly InstalledExtension[]> {
    let disabled = this.disabledByProfile.get(profileId);
    if (!disabled) {
      disabled = new Set<string>();
      this.disabledByProfile.set(profileId, disabled);
    }
    if (enabled) {
      disabled.delete(extensionId);
    } else {
      disabled.add(extensionId);
    }
    return this.resolveForProfile(profileId);
  }

  async reloadExtensions(profileId = 'default'): Promise<readonly InstalledExtension[]> {
    return this.resolveForProfile(profileId);
  }

  async previewLocalFolderInstall(folderPath: string): Promise<LocalFolderInstallPreview> {
    const cleaned = folderPath.trim();
    const rawSegment = cleaned.replace(/\\/g, '/').replace(/\/+$/, '').split('/').pop() ?? '';
    const slug = slugifyId(rawSegment, 'custom-pack');
    const id = `local.${slug}`;
    const issues: ExtensionValidationIssue[] = [];

    if (!cleaned) {
      issues.push({
        extensionId: id,
        severity: 'error',
        code: 'missingPath',
        message: 'Provide a local extension folder path containing dc-extension.json.',
        field: 'folderPath',
      });
    } else if (cleaned.includes('..')) {
      issues.push({
        extensionId: id,
        severity: 'error',
        code: 'unsafePath',
        message: 'Folder path must not contain parent directory traversal ("..").',
        field: 'folderPath',
      });
    }

    const displayName = rawSegment
      ? rawSegment.replace(/[-_]+/g, ' ').replace(/\b\w/g, (ch) => ch.toUpperCase())
      : 'Local Custom Extension';

    const manifest: ExtensionManifest = {
      id,
      name: displayName,
      version: '0.1.0',
      publisher: 'local',
      description: `Local extension loaded from ${cleaned || '<unspecified>'}.`,
      license: 'MIT',
      icon: 'package',
      readmePath: 'README.md',
      categories: ['Local Dev', 'Snippets'],
      engines: { devCommander: '>=0.1.0' },
      permissions: ['workspaceRead'],
      contributes: {
        ...createEmptyContributes(),
        snippets: [
          {
            id: `${slug}-snippet`,
            language: 'typescript',
            prefix: slug.slice(0, 6),
            body: [`// Generated by ${displayName}`, 'export const ${1:name} = ${2:true};$0'],
            description: `Sample snippet from ${displayName}`,
            isPostfix: false,
            reformat: true,
            path: null,
          },
        ],
        commands: [
          {
            id: `${id}.runAction`,
            title: `${displayName}: Run Workspace Check`,
            category: displayName,
            icon: 'play',
            defaultShortcut: null,
            when: 'global',
          },
        ],
      },
    };

    const valid = !issues.some((issue) => issue.severity === 'error');
    return { folderPath: cleaned, manifest, issues, valid };
  }

  async installFromFolder(folderPath: string, profileId = 'default'): Promise<InstalledExtension> {
    const preview = await this.previewLocalFolderInstall(folderPath);
    if (!preview.valid) {
      throw new Error(preview.issues[0]?.message ?? 'Invalid extension manifest.');
    }
    const installed: InstalledExtension = {
      manifest: preview.manifest,
      source: 'localDev',
      enabled: true,
      installDir: preview.folderPath,
      readmeMarkdown: `# ${preview.manifest.name}\n\nInstalled from local folder \`${preview.folderPath}\`.`,
      issues: preview.issues,
      valid: true,
    };
    this.extensions = [
      installed,
      ...this.extensions.filter((e) => e.manifest.id !== installed.manifest.id),
    ];
    this.disabledByProfile.get(profileId)?.delete(installed.manifest.id);
    return installed;
  }

  async uninstallExtension(
    extensionId: string,
    profileId = 'default',
  ): Promise<readonly InstalledExtension[]> {
    const target = this.extensions.find((e) => e.manifest.id === extensionId);
    if (!target) {
      return this.resolveForProfile(profileId);
    }
    if (target.source === 'builtIn') {
      throw new Error(
        `Built-in extension "${extensionId}" cannot be uninstalled (disable it instead).`,
      );
    }
    this.extensions = this.extensions.filter((e) => e.manifest.id !== extensionId);
    for (const set of this.disabledByProfile.values()) {
      set.delete(extensionId);
    }
    return this.resolveForProfile(profileId);
  }

  async previewMigrationFromFolder(sourceDir: string): Promise<readonly MigrationPreviewItem[]> {
    const normalized = sourceDir.trim().replace(/\/+$/, '');
    if (!normalized) {
      throw new Error('Enter a folder path to scan for VS Code or WebStorm settings.');
    }
    if (normalized.includes('..')) {
      throw new Error('Migration folder path must not contain ".." segments.');
    }

    const lower = normalized.toLowerCase();
    const looksLikeWebStorm = lower.includes('webstorm') || lower.includes('jetbrains');

    if (looksLikeWebStorm) {
      return [
        {
          id: 'ws-live-templates',
          sourceIde: 'webStorm',
          kind: 'webstormLiveTemplates',
          label: 'WebStorm Live Templates (DevCommander TypeScript.xml)',
          sourcePath: `${normalized}/templates/DevCommander.xml`,
          itemCount: 2,
          selected: true,
          warnings: [],
        },
      ];
    }

    return [
      {
        id: 'vscode-theme-tokyo',
        sourceIde: 'vsCode',
        kind: 'vscodeTheme',
        label: 'VS Code Color Theme (Midnight Tokyo)',
        sourcePath: `${normalized}/themes/midnight-tokyo.json`,
        itemCount: 19,
        selected: true,
        warnings: [],
      },
      {
        id: 'vscode-snippets-ts',
        sourceIde: 'vsCode',
        kind: 'vscodeSnippets',
        label: 'VS Code User Snippets (typescript.code-snippets)',
        sourcePath: `${normalized}/snippets/typescript.code-snippets`,
        itemCount: 1,
        selected: true,
        warnings: [],
      },
      {
        id: 'vscode-keybindings',
        sourceIde: 'vsCode',
        kind: 'vscodeKeybindings',
        label: 'VS Code Keybindings (keybindings.json)',
        sourcePath: `${normalized}/keybindings.json`,
        itemCount: 4,
        selected: true,
        warnings: [],
      },
      {
        id: 'vscode-launch',
        sourceIde: 'vsCode',
        kind: 'vscodeLaunch',
        label: 'Workspace Debug Launch (.vscode/launch.json)',
        sourcePath: `${normalized}/.vscode/launch.json`,
        itemCount: 1,
        selected: true,
        warnings: [],
      },
      {
        id: 'vscode-tasks',
        sourceIde: 'vsCode',
        kind: 'vscodeTasks',
        label: 'Workspace Tasks (.vscode/tasks.json)',
        sourcePath: `${normalized}/.vscode/tasks.json`,
        itemCount: 1,
        selected: true,
        warnings: [],
      },
    ];
  }

  async runMigrationFromFolder(
    sourceDir: string,
    selectedIds: readonly string[],
  ): Promise<MigrationImportReport> {
    const previewItems = await this.previewMigrationFromFolder(sourceDir);
    const chosen = new Set(selectedIds);
    const themes: ImportedThemeTokens[] = [];
    const snippets: ImportedSnippet[] = [];
    const keybindings: ImportedKeybinding[] = [];
    const keybindingConflicts: ExtensionKeymapConflict[] = [];
    const launchConfigs: ImportedLaunchConfig[] = [];
    const taskConfigs: ImportedTaskConfig[] = [];
    const warnings: string[] = [];

    for (const item of previewItems) {
      if (!chosen.has(item.id)) {
        continue;
      }
      switch (item.kind) {
        case 'vscodeTheme': {
          const theme = convertVscodeThemeJson(SAMPLE_MIGRATION_INPUTS.vscodeTheme);
          themes.push(theme);
          warnings.push(...theme.wcagAaWarnings);
          break;
        }
        case 'vscodeSnippets':
          snippets.push(...convertVscodeSnippetsJson(SAMPLE_MIGRATION_INPUTS.vscodeSnippets));
          break;
        case 'vscodeKeybindings': {
          const kb = convertVscodeKeybindingsJson(SAMPLE_MIGRATION_INPUTS.vscodeKeybindings);
          keybindings.push(...kb.bindings);
          keybindingConflicts.push(...kb.conflicts);
          warnings.push(...kb.warnings);
          break;
        }
        case 'webstormLiveTemplates':
          snippets.push(
            ...convertWebstormLiveTemplatesXml(SAMPLE_MIGRATION_INPUTS.webstormLiveTemplates),
          );
          break;
        case 'vscodeLaunch':
          launchConfigs.push({
            name: 'Debug Angular IDE (Chrome)',
            request: 'launch',
            adapterType: 'pwa-chrome',
            program: null,
            args: [],
            cwd: '${workspaceFolder}',
            env: { NODE_ENV: 'development' },
            preLaunchTask: 'pnpm: start',
          });
          break;
        case 'vscodeTasks':
          taskConfigs.push({
            label: 'pnpm: check',
            taskType: 'shell',
            command: 'pnpm',
            args: ['check'],
            group: 'test',
            isBackground: false,
            dependsOn: [],
            problemMatcher: ['$tsc'],
          });
          break;
      }
    }

    return {
      sourceDir,
      previewItems: previewItems.map((item) => ({ ...item, selected: chosen.has(item.id) })),
      themes,
      snippets,
      keybindings,
      keybindingConflicts,
      launchConfigs,
      taskConfigs,
      warnings,
      errors: [],
    };
  }

  async previewMigrationFromText(
    kind: MigrationPasteKind,
    content: string,
    sourceLabel = 'pasted-config',
  ): Promise<MigrationImportReport> {
    if (!content.trim()) {
      throw new Error('Paste configuration JSON or XML content before previewing.');
    }

    const themes: ImportedThemeTokens[] = [];
    const snippets: ImportedSnippet[] = [];
    const keybindings: ImportedKeybinding[] = [];
    const keybindingConflicts: ExtensionKeymapConflict[] = [];
    const warnings: string[] = [];

    switch (kind) {
      case 'vscodeTheme': {
        const theme = convertVscodeThemeJson(content);
        themes.push(theme);
        warnings.push(...theme.wcagAaWarnings);
        break;
      }
      case 'vscodeSnippets':
        snippets.push(...convertVscodeSnippetsJson(content));
        break;
      case 'vscodeKeybindings': {
        const kb = convertVscodeKeybindingsJson(content);
        keybindings.push(...kb.bindings);
        keybindingConflicts.push(...kb.conflicts);
        warnings.push(...kb.warnings);
        break;
      }
      case 'webstormLiveTemplates':
        snippets.push(...convertWebstormLiveTemplatesXml(content));
        break;
    }

    const previewItems: MigrationPreviewItem[] = [
      {
        id: `paste-${kind}`,
        sourceIde: kind === 'webstormLiveTemplates' ? 'webStorm' : 'vsCode',
        kind,
        label: sourceLabel,
        sourcePath: sourceLabel,
        itemCount:
          themes.reduce((n, t) => n + Object.keys(t.allTokens).length, 0) +
          snippets.length +
          keybindings.length,
        selected: true,
        warnings,
      },
    ];

    return {
      sourceDir: sourceLabel,
      previewItems,
      themes,
      snippets,
      keybindings,
      keybindingConflicts,
      launchConfigs: [],
      taskConfigs: [],
      warnings,
      errors: [],
    };
  }

  async applyMigrationReport(
    report: MigrationImportReport,
    profileId = 'default',
  ): Promise<InstalledExtension> {
    const id = 'user.migrated-settings-pack';
    const existing = this.extensions.find((e) => e.manifest.id === id);

    const newThemes: ThemeContribution[] = report.themes.map((t) => ({
      id: t.id,
      label: t.name,
      mode: t.mode,
      path: null,
      tokens: t.allTokens,
      description: `Imported from ${report.sourceDir}`,
    }));

    const newSnippets: SnippetContribution[] = report.snippets
      .filter((s) => s.sourceIde === 'vsCode')
      .map((s) => ({
        id: s.id,
        language: s.language,
        prefix: s.prefix,
        body: s.body,
        description: s.description,
        isPostfix: false,
        reformat: s.reformat,
        path: null,
      }));

    const newLiveTemplates: SnippetContribution[] = report.snippets
      .filter((s) => s.sourceIde === 'webStorm')
      .map((s) => ({
        id: s.id,
        language: s.language,
        prefix: s.prefix,
        body: s.body,
        description: s.description,
        isPostfix: false,
        reformat: s.reformat,
        path: null,
      }));

    const newKeymaps =
      report.keybindings.length > 0
        ? [
            {
              id: 'imported-vscode-keymap',
              label: 'Imported VS Code Keybindings',
              extends: 'default',
              bindings: report.keybindings
                .filter((b) => !b.isRemoval)
                .map((b) => ({
                  actionId: b.actionId,
                  shortcut: b.shortcut,
                  when: b.when,
                })),
            },
          ]
        : [];

    const prevContributes = existing?.manifest.contributes ?? createEmptyContributes();
    const mergedThemes = [
      ...prevContributes.themes.filter((t) => !newThemes.some((nt) => nt.id === t.id)),
      ...newThemes,
    ];
    const mergedSnippets = [
      ...prevContributes.snippets.filter((s) => !newSnippets.some((ns) => ns.id === s.id)),
      ...newSnippets,
    ];
    const mergedLiveTemplates = [
      ...prevContributes.liveTemplates.filter(
        (s) => !newLiveTemplates.some((ns) => ns.id === s.id),
      ),
      ...newLiveTemplates,
    ];
    const mergedKeymaps = newKeymaps.length > 0 ? newKeymaps : prevContributes.keymaps;

    const installed: InstalledExtension = {
      manifest: {
        id,
        name: 'Migrated VS Code & WebStorm Pack',
        version: '1.0.0',
        publisher: 'user',
        description:
          'User-imported themes, snippets, live templates, and keybindings migrated into Dev Commander.',
        license: 'MIT',
        icon: 'wand',
        readmePath: null,
        categories: ['Migrated', 'Themes', 'Snippets', 'Keymaps'],
        engines: { devCommander: '>=0.1.0' },
        permissions: [],
        contributes: {
          ...prevContributes,
          themes: mergedThemes,
          snippets: mergedSnippets,
          liveTemplates: mergedLiveTemplates,
          keymaps: mergedKeymaps,
        },
      },
      source: 'global',
      enabled: true,
      installDir: '~/.config/dev-commander/extensions/user.migrated-settings-pack',
      readmeMarkdown: `# Migrated Settings Pack\n\nLast imported from \`${report.sourceDir}\`: ${mergedThemes.length} theme(s), ${mergedSnippets.length} snippet(s), ${mergedLiveTemplates.length} live template(s), ${mergedKeymaps.reduce((n, k) => n + k.bindings.length, 0)} keybinding(s).`,
      issues: report.warnings.map((message) => ({
        extensionId: id,
        severity: 'warning' as const,
        code: 'migrationWarning',
        message,
        field: null,
      })),
      valid: true,
    };

    this.extensions = [
      installed,
      ...this.extensions.filter((e) => e.manifest.id !== installed.manifest.id),
    ];
    this.disabledByProfile.get(profileId)?.delete(installed.manifest.id);
    return installed;
  }
}

@Injectable({ providedIn: 'root' })
export class ExtensionsService {
  private readonly injectedApi = inject(EXTENSIONS_BACKEND_API, { optional: true });
  private readonly api: ExtensionsBackendApi = this.injectedApi ?? new BrowserExtensionsFake();

  readonly usingBrowserFake = signal<boolean>(this.injectedApi === null);
  readonly availableProfiles = signal<readonly string[]>(DEFAULT_EXTENSION_PROFILES);
  readonly activeProfileId = signal<string>('default');
  readonly extensions = signal<readonly InstalledExtension[]>([]);
  readonly selectedExtensionId = signal<string | null>(null);
  readonly searchQuery = signal<string>('');
  readonly activeFilter = signal<ExtensionFilterTab>('all');
  readonly activeDetailTab = signal<ExtensionDetailTab>('overview');
  readonly loading = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  readonly statusMessage = signal<string | null>(null);

  readonly localInstallPreview = signal<LocalFolderInstallPreview | null>(null);
  readonly migrationPreviewItems = signal<readonly MigrationPreviewItem[]>([]);
  readonly migrationReport = signal<MigrationImportReport | null>(null);

  readonly filterCounts = computed<Readonly<Record<ExtensionFilterTab, number>>>(() => {
    const all = this.extensions();
    return {
      all: all.length,
      installed: all.filter((e) => e.source !== 'builtIn').length,
      builtIn: all.filter((e) => e.source === 'builtIn').length,
      disabled: all.filter((e) => !e.enabled).length,
    };
  });

  readonly filteredExtensions = computed<readonly InstalledExtension[]>(() => {
    const filter = this.activeFilter();
    const q = this.searchQuery().trim().toLowerCase();
    return this.extensions().filter((ext) => {
      if (filter === 'installed' && ext.source === 'builtIn') {
        return false;
      }
      if (filter === 'builtIn' && ext.source !== 'builtIn') {
        return false;
      }
      if (filter === 'disabled' && ext.enabled) {
        return false;
      }
      if (!q) {
        return true;
      }
      return (
        ext.manifest.name.toLowerCase().includes(q) ||
        ext.manifest.id.toLowerCase().includes(q) ||
        ext.manifest.publisher.toLowerCase().includes(q) ||
        ext.manifest.description.toLowerCase().includes(q) ||
        ext.manifest.categories.some((c) => c.toLowerCase().includes(q))
      );
    });
  });

  readonly selectedExtension = computed<InstalledExtension | null>(() => {
    const id = this.selectedExtensionId();
    const filtered = this.filteredExtensions();
    const all = this.extensions();
    return all.find((e) => e.manifest.id === id) ?? filtered[0] ?? all[0] ?? null;
  });

  readonly totalActiveContributions = computed<number>(() =>
    this.extensions()
      .filter((e) => e.enabled && e.valid)
      .reduce((sum, e) => sum + countManifestContributions(e.manifest.contributes), 0),
  );

  readonly workspaceRoot = signal<string | null>(null);

  setWorkspaceRoot(root?: string | null): void {
    const clean = root?.trim() || null;
    this.workspaceRoot.set(clean);
  }

  async initialize(profileId?: string, workspaceRoot?: string | null): Promise<void> {
    if (profileId) {
      this.activeProfileId.set(profileId);
    }
    if (workspaceRoot !== undefined) {
      this.workspaceRoot.set(workspaceRoot?.trim() || null);
    }
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const list = await this.api.listExtensions(this.activeProfileId(), this.workspaceRoot());
      this.extensions.set(list);
      this.ensureSelection(list);
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to load extensions');
    } finally {
      this.loading.set(false);
    }
  }

  async setProfile(profileId: string): Promise<void> {
    this.activeProfileId.set(profileId);
    this.statusMessage.set(`Switched to profile "${profileId}"`);
    await this.initialize(profileId);
  }

  setFilter(tab: ExtensionFilterTab): void {
    this.activeFilter.set(tab);
  }

  setSearchQuery(query: string): void {
    this.searchQuery.set(query);
  }

  selectExtension(extensionId: string): void {
    this.selectedExtensionId.set(extensionId);
  }

  setDetailTab(tab: ExtensionDetailTab): void {
    this.activeDetailTab.set(tab);
  }

  async toggleExtensionEnabled(extensionId: string): Promise<InstalledExtension | null> {
    const current = this.extensions().find((e) => e.manifest.id === extensionId);
    if (!current) {
      return null;
    }
    const nextEnabled = !current.enabled;
    this.errorMessage.set(null);
    try {
      const updated = await this.api.setExtensionEnabled(
        extensionId,
        nextEnabled,
        this.activeProfileId(),
      );
      this.extensions.set(updated);
      const target = updated.find((e) => e.manifest.id === extensionId) ?? null;
      this.statusMessage.set(
        `${current.manifest.name} ${nextEnabled ? 'enabled' : 'disabled'} for profile "${this.activeProfileId()}".`,
      );
      return target;
    } catch (err) {
      this.errorMessage.set(
        err instanceof Error ? err.message : 'Failed to update extension state',
      );
      return null;
    }
  }

  async reload(): Promise<void> {
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const refreshed = await this.api.reloadExtensions(this.activeProfileId());
      this.extensions.set(refreshed);
      this.ensureSelection(refreshed);
      this.statusMessage.set(`Reloaded ${refreshed.length} extension(s).`);
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to reload extensions');
    } finally {
      this.loading.set(false);
    }
  }

  async previewLocalFolder(folderPath: string): Promise<LocalFolderInstallPreview | null> {
    this.errorMessage.set(null);
    try {
      const preview = await this.api.previewLocalFolderInstall(folderPath);
      this.localInstallPreview.set(preview);
      return preview;
    } catch (err) {
      this.errorMessage.set(
        err instanceof Error ? err.message : 'Failed to inspect extension folder',
      );
      return null;
    }
  }

  async confirmLocalInstall(): Promise<InstalledExtension | null> {
    const preview = this.localInstallPreview();
    if (!preview || !preview.valid) {
      return null;
    }
    this.errorMessage.set(null);
    try {
      const installed = await this.api.installFromFolder(
        preview.folderPath,
        this.activeProfileId(),
      );
      const list = await this.api.listExtensions(this.activeProfileId(), this.workspaceRoot());
      this.extensions.set(list);
      this.selectedExtensionId.set(installed.manifest.id);
      this.localInstallPreview.set(null);
      this.statusMessage.set(
        `Installed "${installed.manifest.name}" v${installed.manifest.version}.`,
      );
      return installed;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Local folder install failed');
      return null;
    }
  }

  clearLocalInstallPreview(): void {
    this.localInstallPreview.set(null);
  }

  async uninstallExtension(extensionId: string): Promise<boolean> {
    this.errorMessage.set(null);
    try {
      const list = await this.api.uninstallExtension(extensionId, this.activeProfileId());
      this.extensions.set(list);
      this.ensureSelection(list);
      this.statusMessage.set(`Uninstalled extension "${extensionId}".`);
      return true;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Uninstall failed');
      return false;
    }
  }

  async previewMigrationFolder(sourceDir: string): Promise<readonly MigrationPreviewItem[]> {
    this.errorMessage.set(null);
    try {
      const items = await this.api.previewMigrationFromFolder(sourceDir);
      this.migrationPreviewItems.set(items);
      this.migrationReport.set(null);
      return items;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to scan migration folder');
      return [];
    }
  }

  toggleMigrationPreviewItem(itemId: string): void {
    this.migrationPreviewItems.update((items) =>
      items.map((item) => (item.id === itemId ? { ...item, selected: !item.selected } : item)),
    );
  }

  async runMigrationFolderImport(sourceDir: string): Promise<MigrationImportReport | null> {
    this.errorMessage.set(null);
    const selectedIds = this.migrationPreviewItems()
      .filter((item) => item.selected)
      .map((item) => item.id);
    if (selectedIds.length === 0) {
      this.errorMessage.set('Select at least one discovered item to preview.');
      return null;
    }
    try {
      const report = await this.api.runMigrationFromFolder(sourceDir, selectedIds);
      this.migrationReport.set(report);
      return report;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Migration preview failed');
      return null;
    }
  }

  async previewMigrationPaste(
    kind: MigrationPasteKind,
    content: string,
    sourceLabel?: string,
  ): Promise<MigrationImportReport | null> {
    this.errorMessage.set(null);
    try {
      const report = await this.api.previewMigrationFromText(kind, content, sourceLabel);
      this.migrationReport.set(report);
      return report;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to parse pasted config');
      return null;
    }
  }

  async applyCurrentMigration(): Promise<{
    readonly extension: InstalledExtension;
    readonly report: MigrationImportReport;
  } | null> {
    const report = this.migrationReport();
    if (!report) {
      return null;
    }
    this.errorMessage.set(null);
    try {
      const extension = await this.api.applyMigrationReport(report, this.activeProfileId());
      const list = await this.api.listExtensions(this.activeProfileId(), this.workspaceRoot());
      this.extensions.set(list);
      this.selectedExtensionId.set(extension.manifest.id);
      this.activeDetailTab.set('contributions');
      this.statusMessage.set(
        `Applied migration: ${report.themes.length} theme(s), ${report.snippets.length} snippet(s), ${report.keybindings.length} keybinding(s).`,
      );
      return { extension, report };
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to apply migration');
      return null;
    }
  }

  clearMigrationState(): void {
    this.migrationPreviewItems.set([]);
    this.migrationReport.set(null);
  }

  private ensureSelection(list: readonly InstalledExtension[]): void {
    const current = this.selectedExtensionId();
    if (!current || !list.some((e) => e.manifest.id === current)) {
      this.selectedExtensionId.set(list[0]?.manifest.id ?? null);
    }
  }
}
