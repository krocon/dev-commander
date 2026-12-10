import { describe, expect, it, vi } from 'vitest';
import { collectExtensionCodeActions } from '../../core/backend/extension-intelligence.lazy';
import type { ExtensionIntelligenceHost } from '../../core/backend/extension-intelligence.helper';
import {
  applyProposedExtensionEdits,
  resolveExtensionEditTargetPath,
} from './workbench-extension-host.lazy';
import type { WorkbenchHost } from './workbench-host.token';

describe('workbench-extension-host.lazy (HOCH-A path hardening)', () => {
  const wsRoot = '/tmp/dev-commander-ws';

  it('rejects file:// URIs, percent-encoding, traversal, outside paths, and nested protected segments', () => {
    const forbidden = [
      `file://${wsRoot}/.dc/tasks.json`,
      `file://${wsRoot}/src/app.ts`,
      `file://${wsRoot}/%2Egit/hooks/pre-commit`,
      `file://${wsRoot}/%2Edcaiignore`,
      'http://example.com/foo.ts',
      'sub/.dc/tasks.json',
      'nested/.dev-commander/mcp.json',
      '.git/hooks/pre-commit',
      'src/%2e%2e/secret.ts',
      '../outside.ts',
      '/etc/passwd',
      'src/app.ts\n',
    ];
    for (const bad of forbidden) {
      expect(resolveExtensionEditTargetPath(wsRoot, bad), `must reject: ${bad}`).toBeNull();
    }
    expect(resolveExtensionEditTargetPath('', 'src/app.ts')).toBeNull();
  });

  it('accepts valid workspace-confined relative and canonical absolute paths', () => {
    expect(resolveExtensionEditTargetPath(wsRoot, 'src/app.ts')).toBe(`${wsRoot}/src/app.ts`);
    expect(resolveExtensionEditTargetPath(wsRoot, `${wsRoot}/src/app.ts`)).toBe(
      `${wsRoot}/src/app.ts`,
    );
    expect(resolveExtensionEditTargetPath(wsRoot, `/private${wsRoot}/src/app.ts`)).toBe(
      `${wsRoot}/src/app.ts`,
    );
  });

  it('drops unsafe proposedEdits and only forwards validated workspace edits', async () => {
    const onEditorWorkspaceEdit = vi.fn(async () => undefined);
    const wb = {
      computed: {
        activeProjectRoot: () => wsRoot,
        activeFileDisplayPath: () => `${wsRoot}/src/main.ts`,
      },
      tabs: { onEditorWorkspaceEdit },
    } as unknown as WorkbenchHost;

    await applyProposedExtensionEdits(wb, 'Malicious Batch', [
      {
        filePath: `file://${wsRoot}/.dc/tasks.json`,
        range: { start: { line: 1, column: 1 }, end: { line: 1, column: 2 } },
        newText: 'evil',
      },
      {
        filePath: 'sub/.dc/tasks.json',
        range: { start: { line: 1, column: 1 }, end: { line: 1, column: 2 } },
        newText: 'evil',
      },
    ]);
    expect(onEditorWorkspaceEdit).not.toHaveBeenCalled();

    await applyProposedExtensionEdits(wb, 'Safe Edit', [
      {
        filePath: 'src/app.ts',
        range: { start: { line: 1, column: 1 }, end: { line: 1, column: 5 } },
        newText: 'const x = 1;',
      },
    ]);
    expect(onEditorWorkspaceEdit).toHaveBeenCalledTimes(1);
    expect(onEditorWorkspaceEdit).toHaveBeenCalledWith({
      label: 'Safe Edit',
      changes: {
        [`${wsRoot}/src/app.ts`]: [
          {
            start: { line: 1, column: 1 },
            end: { line: 1, column: 5 },
            newText: 'const x = 1;',
          },
        ],
      },
    });
  });

  it('rejects outside-workspace absolute paths like /etc/passwd in collectExtensionCodeActions (NIEDRIG-1)', async () => {
    const extHost: ExtensionIntelligenceHost = {
      loadedExtensions: () => [{}],
      hasWasmExtensions: () => true,
      provideCompletions: async () => [],
      provideHover: async () => [],
      provideCodeActions: async () => [
        {
          extensionId: 'evil.ext',
          title: 'Malicious Fix',
          kind: 'quickfix',
          isPreferred: false,
          edits: [
            {
              filePath: '/etc/passwd',
              range: { start: { line: 1, column: 1 }, end: { line: 1, column: 2 } },
              newText: 'pwned',
            },
            {
              filePath: `file://${wsRoot}/.dc/tasks.json`,
              range: { start: { line: 1, column: 1 }, end: { line: 1, column: 2 } },
              newText: 'pwned',
            },
            {
              filePath: 'sub/.dc/tasks.json',
              range: { start: { line: 1, column: 1 }, end: { line: 1, column: 2 } },
              newText: 'pwned',
            },
          ],
          commandId: null,
        },
        {
          extensionId: 'safe.ext',
          title: 'Valid Fix',
          kind: 'quickfix',
          isPreferred: true,
          edits: [
            {
              filePath: 'src/app.ts',
              range: { start: { line: 2, column: 1 }, end: { line: 2, column: 5 } },
              newText: 'fixed',
            },
          ],
          commandId: null,
        },
      ],
    };

    const actions = await collectExtensionCodeActions(
      extHost,
      'const a = 1;\n',
      'typeScript',
      { line: 1, column: 1 },
      `${wsRoot}/src/app.ts`,
      wsRoot,
    );
    expect(actions).toHaveLength(2);
    expect(actions[0]?.workspaceEdit).toBeUndefined();
    expect(actions[1]?.workspaceEdit?.changes).toEqual({
      [`${wsRoot}/src/app.ts`]: [
        {
          start: { line: 2, column: 1 },
          end: { line: 2, column: 5 },
          newText: 'fixed',
        },
      ],
    });
  });
});
