import type { ExtensionPermission } from './extensions.models';
import type { PermissionRiskLevel } from './extension-host.models';

export function getExtensionPermissionMeta(perm: ExtensionPermission): {
  readonly label: string;
  readonly description: string;
  readonly risk: PermissionRiskLevel;
} {
  switch (perm) {
    case 'workspaceRead':
      return {
        label: 'Read Workspace Files',
        description: 'Confined to active workspace; respects .dcaiignore and symlink boundaries.',
        risk: 'low',
      };
    case 'editorIntelligence':
      return {
        label: 'Editor Intelligence',
        description: 'Provides diagnostics, completions, hover cards, and quick-fix code actions.',
        risk: 'low',
      };
    case 'chatProvider':
      return {
        label: 'AI Chat Provider',
        description: 'Registers slash commands and context providers in the AI Assistant panel.',
        risk: 'low',
      };
    case 'webviewPanel':
      return {
        label: 'Declarative Panel',
        description: 'Renders a sandboxed tool window panel with strict CSP.',
        risk: 'low',
      };
    case 'clipboard':
      return {
        label: 'Clipboard Access',
        description: 'Reads or writes clipboard contents when triggered by a command.',
        risk: 'elevated',
      };
    case 'wasmExecution':
      return {
        label: 'Sandboxed WASM Component',
        description:
          'Runs WebAssembly Component Model (WIT v1) code with fuel, timeout, and memory limits.',
        risk: 'elevated',
      };
    case 'workspaceWrite':
      return {
        label: 'Write Workspace Files',
        description:
          'May write files confined inside the trusted workspace (never .dcaiignore files).',
        risk: 'elevated',
      };
    case 'settingsWrite':
      return {
        label: 'Modify Settings',
        description: 'May update IDE preferences within allowed scopes.',
        risk: 'elevated',
      };
    case 'spawnLanguageServer':
      return {
        label: 'Language Server Process',
        description:
          'Configures and starts a declared LSP server binary (trusted workspaces only).',
        risk: 'high',
      };
    case 'debugAdapter':
      return {
        label: 'Debug Adapter Process',
        description:
          'Configures and launches a declared DAP debug adapter (trusted workspaces only).',
        risk: 'high',
      };
    case 'testRunner':
      return {
        label: 'Test Runner Process',
        description: 'Registers a declarative test runner validated against shell-injection rules.',
        risk: 'elevated',
      };
    case 'mcpServer':
      return {
        label: 'MCP Tool Server',
        description: 'Registers a Model Context Protocol tool server for AI workflows.',
        risk: 'high',
      };
    case 'acpAgent':
      return {
        label: 'ACP External Agent',
        description: 'Registers an external Agent Client Protocol CLI agent.',
        risk: 'high',
      };
    case 'network':
      return {
        label: 'Allowlisted Network Fetch',
        description:
          'HTTPS requests strictly limited to declared hosts with SSRF and redirect protection.',
        risk: 'high',
      };
    case 'processSpawn':
      return {
        label: 'Allowlisted Process Spawn',
        description:
          'Runs only explicitly allowlisted bare binaries without shell execution (trusted only).',
        risk: 'high',
      };
  }
}
