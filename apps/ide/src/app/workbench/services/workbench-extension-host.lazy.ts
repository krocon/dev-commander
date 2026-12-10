import type {
  ExtensionDocumentSnapshot,
  ExtensionTextEditDto,
} from '@dev-commander/ide-workbench/tokens';
import type { EditorWorkspaceEditPayload } from '@dev-commander/super-editor/core';
import type { WorkbenchHost } from './workbench-host.token';

export async function resolveWorkbenchActiveExtDoc(
  wb: WorkbenchHost,
): Promise<ExtensionDocumentSnapshot | null> {
  const filePath = wb.computed.activeFileDisplayPath();
  if (!filePath) {
    return null;
  }
  const languageId = wb.computed.activeFileDisplayLanguage() || 'plaintext';
  const activeBuf = wb.activeEditorBuffer();
  const editor = wb.editorRef();

  // Prefer the live in-memory editor buffer whenever the active buffer is open/dirty so
  // unsaved changes are analyzed accurately instead of stale disk snapshots.
  if (activeBuf?.dirty && editor && typeof editor.getActiveBufferText === 'function') {
    try {
      const liveText = await editor.getActiveBufferText();
      if (typeof liveText === 'string') {
        return { filePath, languageId, text: liveText };
      }
    } catch {
      // Fall through to disk / tab lines below.
    }
  }

  if (wb.backend.isDesktop) {
    try {
      const text = await wb.backend.readTextFile(filePath);
      return { filePath, languageId, text };
    } catch {
      // Fall back to live buffer or in-memory tab lines below.
    }
  }

  if (editor && typeof editor.getActiveBufferText === 'function') {
    try {
      const liveText = await editor.getActiveBufferText();
      if (typeof liveText === 'string') {
        return { filePath, languageId, text: liveText };
      }
    } catch {
      // Fall through to local tab lines.
    }
  }

  const localTab = wb.activeFile();
  if (localTab && localTab.lines.length > 0) {
    return { filePath, languageId, text: localTab.lines.map((l) => l.text).join('\n') };
  }
  return null;
}

export async function syncAndAnalyzeActiveExtDoc(wb: WorkbenchHost): Promise<void> {
  const doc = await resolveWorkbenchActiveExtDoc(wb);
  if (doc) {
    await wb.extensionHostService.analyzeDocument(doc);
  }
}

const PROTECTED_WORKSPACE_SEGMENTS = new Set([
  '.dc',
  '.dev-commander',
  '.git',
  '.dcaiignore',
  '.aiignore',
]);

function normalizePathForCompare(p: string): string {
  const norm = p.replace(/\\/g, '/').replace(/\/+$/, '');
  if (norm.startsWith('/private/var/')) {
    return norm.slice('/private'.length);
  }
  if (norm.startsWith('/private/tmp/')) {
    return norm.slice('/private'.length);
  }
  return norm;
}

function hasControlChars(value: string): boolean {
  for (let i = 0; i < value.length; i += 1) {
    const code = value.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) {
      return true;
    }
  }
  return false;
}

export function resolveExtensionEditTargetPath(wsRoot: string, rawPath: string): string | null {
  if (hasControlChars(rawPath)) {
    return null;
  }
  const trimmed = rawPath.trim();
  if (!trimmed || trimmed.includes('%')) {
    return null;
  }

  const hasWinDrive = /^[A-Za-z]:[\\/]/.test(trimmed);
  const colonCheck = hasWinDrive ? trimmed.slice(2) : trimmed;
  if (trimmed.includes('://') || colonCheck.includes(':')) {
    return null;
  }

  const normPath = trimmed.replace(/\\/g, '/');
  const rawSegments = normPath.split('/').filter((seg) => seg.length > 0 && seg !== '.');
  for (const seg of rawSegments) {
    if (seg === '..' || PROTECTED_WORKSPACE_SEGMENTS.has(seg.toLowerCase())) {
      return null;
    }
  }

  const base = wsRoot.trim().replace(/\\/g, '/').replace(/\/+$/, '');
  if (!base) {
    return null;
  }

  const isAbsolute = normPath.startsWith('/') || hasWinDrive;
  if (isAbsolute) {
    const cmpBase = normalizePathForCompare(base);
    const cmpTarget = normalizePathForCompare(normPath);
    if (cmpTarget === cmpBase || !cmpTarget.startsWith(`${cmpBase}/`)) {
      return null;
    }
    const rel = cmpTarget.slice(cmpBase.length + 1);
    for (const seg of rel.split('/').filter((s) => s.length > 0 && s !== '.')) {
      if (seg === '..' || PROTECTED_WORKSPACE_SEGMENTS.has(seg.toLowerCase())) {
        return null;
      }
    }
    return `${base}/${rel}`;
  }

  const cleanRel = rawSegments.join('/');
  return cleanRel ? `${base}/${cleanRel}` : null;
}

export async function applyProposedExtensionEdits(
  wb: WorkbenchHost,
  label: string,
  edits: readonly ExtensionTextEditDto[],
): Promise<void> {
  if (edits.length === 0) {
    return;
  }
  const wsRoot = wb.computed.activeProjectRoot() || '';
  const activeFallback = wb.computed.activeFileDisplayPath() || '';
  const changes: Record<
    string,
    {
      start: { line: number; column: number };
      end: { line: number; column: number };
      newText: string;
    }[]
  > = {};

  for (const edit of edits) {
    const target = resolveExtensionEditTargetPath(wsRoot, edit.filePath || activeFallback);
    if (!target) {
      continue;
    }
    if (!changes[target]) {
      changes[target] = [];
    }
    changes[target].push({
      start: { line: edit.range.start.line, column: edit.range.start.column },
      end: { line: edit.range.end.line, column: edit.range.end.column },
      newText: edit.newText,
    });
  }

  if (Object.keys(changes).length === 0) {
    return;
  }
  const payload: EditorWorkspaceEditPayload = {
    label,
    changes,
  };
  await wb.tabs.onEditorWorkspaceEdit(payload);
}
