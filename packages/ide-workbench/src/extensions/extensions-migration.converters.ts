import type { ThemeMode } from '@dev-commander/ui-kit';
import {
  ExtensionKeymapConflict,
  ImportedKeybinding,
  ImportedSnippet,
  ImportedThemeTokens,
  KeybindingImportResult,
  MigrationPasteKind,
  ThemeContrastCheck,
} from './extensions.models';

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

export function slugifyId(raw: string, fallback: string): string {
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
