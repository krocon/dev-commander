import { ExtensionContributes, InstalledExtension } from './extensions.models';

export function createEmptyContributes(): ExtensionContributes {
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

export function createSeedExtensions(): readonly InstalledExtension[] {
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
