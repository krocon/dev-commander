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

const PROTECTED_CODE_ACTION_SEGMENTS = new Set([
  '.dc',
  '.dev-commander',
  '.git',
  '.dcaiignore',
  '.aiignore',
]);

function normalizeComparePath(p: string): string {
  const norm = p.replace(/\\/g, '/').replace(/\/+$/, '');
  if (norm.startsWith('/private/var/') || norm.startsWith('/private/tmp/')) {
    return norm.slice('/private'.length);
  }
  return norm;
}

function resolveSafeCodeActionEditPath(
  rawPath: string,
  activeFilePath: string,
  workspaceRoot?: string,
): string | null {
  for (let i = 0; i < rawPath.length; i += 1) {
    const c = rawPath.charCodeAt(i);
    if (c < 0x20 || c === 0x7f) {
      return null;
    }
  }
  const trimmed = rawPath.trim();
  if (!trimmed || trimmed.includes('%') || trimmed.includes('://')) {
    return null;
  }
  const hasWinDrive = /^[A-Za-z]:[\\/]/.test(trimmed);
  if ((hasWinDrive ? trimmed.slice(2) : trimmed).includes(':')) {
    return null;
  }
  const normPath = trimmed.replace(/\\/g, '/');
  const rawSegs = normPath.split('/').filter((seg) => seg.length > 0 && seg !== '.');
  for (const seg of rawSegs) {
    if (seg === '..' || PROTECTED_CODE_ACTION_SEGMENTS.has(seg.toLowerCase())) {
      return null;
    }
  }

  const isAbsolute = normPath.startsWith('/') || hasWinDrive;
  const base = (workspaceRoot ?? '').trim().replace(/\\/g, '/').replace(/\/+$/, '');
  if (base) {
    if (isAbsolute) {
      const cmpBase = normalizeComparePath(base);
      const cmpTarget = normalizeComparePath(normPath);
      if (cmpTarget === cmpBase || !cmpTarget.startsWith(`${cmpBase}/`)) {
        return null;
      }
      const rel = cmpTarget.slice(cmpBase.length + 1);
      for (const seg of rel.split('/').filter((s) => s.length > 0 && s !== '.')) {
        if (seg === '..' || PROTECTED_CODE_ACTION_SEGMENTS.has(seg.toLowerCase())) {
          return null;
        }
      }
      return `${base}/${rel}`;
    }
    const cleanRel = rawSegs.join('/');
    return cleanRel ? `${base}/${cleanRel}` : null;
  }

  // Without an explicit workspaceRoot, never allow arbitrary absolute targets other than activeFilePath.
  if (isAbsolute) {
    return normalizeComparePath(normPath) === normalizeComparePath(activeFilePath) ? trimmed : null;
  }
  return rawSegs.join('/') || null;
}

export async function collectExtensionCodeActions(
  extHost: ExtensionIntelligenceHost | null,
  text: string,
  language: LanguageId,
  pos: EditorPosition,
  filePath?: string,
  workspaceRoot?: string,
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
      const target = resolveSafeCodeActionEditPath(e.filePath || filePath, filePath, workspaceRoot);
      if (!target) {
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
