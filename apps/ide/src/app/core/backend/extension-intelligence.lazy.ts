import type {
  EditorCodeActionItem,
  EditorCompletionItem,
  EditorHoverCard,
  EditorPosition,
  LanguageId,
} from '@dev-commander/super-editor/core';
import {
  type ExtensionIntelligenceHost,
  extractHoverSymbol,
} from './extension-intelligence.helper';

function canInvokeExtensionHost(extHost: ExtensionIntelligenceHost | null): boolean {
  if (!extHost) {
    return false;
  }
  return extHost.hasWasmExtensions
    ? extHost.hasWasmExtensions()
    : extHost.loadedExtensions().length > 0;
}

export async function collectExtensionCompletions(
  extHost: ExtensionIntelligenceHost | null,
  text: string,
  language: LanguageId,
  pos: EditorPosition,
  filePath?: string,
): Promise<readonly EditorCompletionItem[]> {
  if (!extHost || !filePath || !canInvokeExtensionHost(extHost)) {
    return [];
  }
  const items = await extHost.provideCompletions(
    { filePath, languageId: String(language), text },
    { line: pos.line, column: pos.column },
  );
  return items.map((item) => ({
    label: item.label,
    kind: (item.kind === 'snippet' ? 'snippet' : 'keyword') as EditorCompletionItem['kind'],
    detail: item.detail ?? item.extensionId,
    documentation: item.documentation ?? undefined,
    insertText: item.insertText,
  }));
}

export async function collectExtensionHover(
  extHost: ExtensionIntelligenceHost | null,
  text: string,
  language: LanguageId,
  pos: EditorPosition,
  filePath?: string,
): Promise<EditorHoverCard | null> {
  if (!extHost || !filePath || !canInvokeExtensionHost(extHost)) {
    return null;
  }
  const hovers = await extHost.provideHover(
    { filePath, languageId: String(language), text },
    { line: pos.line, column: pos.column },
  );
  const first = hovers[0];
  if (!first) {
    return null;
  }
  return {
    symbol: extractHoverSymbol(text, pos),
    signature: first.extensionId,
    documentation: first.contentsMarkdown,
    lineNumber: first.range?.start.line ?? pos.line,
    column: first.range?.start.column ?? pos.column,
  };
}

function isSafeCodeActionEditPath(rawPath: string): boolean {
  for (let i = 0; i < rawPath.length; i += 1) {
    const c = rawPath.charCodeAt(i);
    if (c < 0x20 || c === 0x7f) {
      return false;
    }
  }
  const trimmed = rawPath.trim();
  if (!trimmed || trimmed.includes('%') || trimmed.includes('://')) {
    return false;
  }
  const hasWinDrive = /^[A-Za-z]:[\\/]/.test(trimmed);
  if ((hasWinDrive ? trimmed.slice(2) : trimmed).includes(':')) {
    return false;
  }
  const segs = trimmed.replace(/\\/g, '/').split('/');
  for (const seg of segs) {
    const low = seg.toLowerCase();
    if (
      seg === '..' ||
      low === '.dc' ||
      low === '.dev-commander' ||
      low === '.git' ||
      low === '.dcaiignore' ||
      low === '.aiignore'
    ) {
      return false;
    }
  }
  return true;
}

export async function collectExtensionCodeActions(
  extHost: ExtensionIntelligenceHost | null,
  text: string,
  language: LanguageId,
  pos: EditorPosition,
  filePath?: string,
): Promise<readonly EditorCodeActionItem[]> {
  if (!extHost || !filePath || !canInvokeExtensionHost(extHost)) {
    return [];
  }
  const actions = await extHost.provideCodeActions(
    { filePath, languageId: String(language), text },
    pos.line,
  );
  return actions.map((act, idx) => {
    const changes: Record<
      string,
      {
        start: { line: number; column: number };
        end: { line: number; column: number };
        newText: string;
      }[]
    > = {};
    for (const e of act.edits) {
      const target = (e.filePath || filePath).trim();
      if (!isSafeCodeActionEditPath(target)) {
        continue;
      }
      if (!changes[target]) {
        changes[target] = [];
      }
      changes[target].push({
        start: { line: e.range.start.line, column: e.range.start.column },
        end: { line: e.range.end.line, column: e.range.end.column },
        newText: e.newText,
      });
    }
    return {
      id: `ext.${act.extensionId}.${idx}`,
      title: act.title,
      category: act.kind.startsWith('refactor') ? 'refactor' : 'quickfix',
      workspaceEdit: Object.keys(changes).length > 0 ? { label: act.title, changes } : undefined,
    };
  });
}
