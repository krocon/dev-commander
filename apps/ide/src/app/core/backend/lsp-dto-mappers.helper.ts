import {
  LspCompletionContext,
  LspCompletionItem,
  LspCompletionTextEdit,
  LspSelectionRange,
  LspTextEdit,
  LspWorkspaceEdit,
  fileUriToPath,
} from '@dev-commander/ide-workbench/lsp-service';
import {
  EditorCompletionItem,
  EditorCompletionTextEdit,
  EditorSelectionRangeNode,
  EditorTextEdit,
  EditorWorkspaceEditPayload,
} from '@dev-commander/super-editor/core';

export function inferCompletionContext(
  lineBefore: string,
  serverTriggers?: readonly string[],
): LspCompletionContext {
  const lastChar = lineBefore.slice(-1);
  const triggers =
    serverTriggers && serverTriggers.length > 0 ? serverTriggers : ['.', ':', '@', '/', '<'];
  if (lastChar && triggers.includes(lastChar)) {
    return { triggerKind: 2, triggerCharacter: lastChar };
  }
  return { triggerKind: 1 };
}

export function fromLspTextEdit(edit: LspTextEdit): EditorTextEdit {
  return {
    start: { line: edit.range.start.line, column: edit.range.start.column },
    end: { line: edit.range.end.line, column: edit.range.end.column },
    newText: edit.newText,
  };
}

export function fromLspCompletionTextEdit(
  edit: LspCompletionTextEdit | null | undefined,
): EditorCompletionTextEdit | undefined {
  if (!edit) {
    return undefined;
  }
  if (edit.kind === 'insertReplace') {
    return {
      kind: 'insertReplace',
      newText: edit.newText,
      insert: {
        start: { line: edit.insert.start.line, column: edit.insert.start.column },
        end: { line: edit.insert.end.line, column: edit.insert.end.column },
      },
      replace: {
        start: { line: edit.replace.start.line, column: edit.replace.start.column },
        end: { line: edit.replace.end.line, column: edit.replace.end.column },
      },
    };
  }
  return {
    kind: 'textEdit',
    newText: edit.newText,
    range: {
      start: { line: edit.range.start.line, column: edit.range.start.column },
      end: { line: edit.range.end.line, column: edit.range.end.column },
    },
  };
}

export function mapLspItemToEditorItem(
  item: LspCompletionItem,
  supportsResolve: boolean,
): EditorCompletionItem {
  const mappedTextEdit = fromLspCompletionTextEdit(item.textEdit);
  const rawInsert = mappedTextEdit?.newText ?? item.insertText ?? item.label;
  const additionalTextEdits =
    item.additionalTextEdits.length > 0 ? item.additionalTextEdits.map(fromLspTextEdit) : undefined;
  const needsResolve =
    supportsResolve && (item.data !== undefined || (!item.documentation && !additionalTextEdits));

  return {
    label: item.label,
    kind: item.kind,
    labelDetails: item.labelDetails
      ? {
          detail: item.labelDetails.detail ?? undefined,
          description: item.labelDetails.description ?? undefined,
        }
      : undefined,
    detail: item.detail ?? item.labelDetails?.detail ?? undefined,
    documentation: item.documentation ?? undefined,
    sortText: item.sortText ?? undefined,
    filterText: item.filterText ?? undefined,
    preselect: item.preselect ?? false,
    deprecated: item.deprecated ?? false,
    insertText: rawInsert,
    isSnippet: item.insertTextFormat === 2,
    textEdit: mappedTextEdit,
    additionalTextEdits,
    commitCharacters:
      item.commitCharacters && item.commitCharacters.length > 0 ? item.commitCharacters : undefined,
    autoImport: item.additionalTextEdits[0]?.newText,
    sourceLabel: item.sourceLabel ?? undefined,
    needsResolve,
    rawLspItem: item,
  };
}

export function fromLspWorkspaceEdit(
  ws: LspWorkspaceEdit,
  label?: string,
): EditorWorkspaceEditPayload {
  const changes: Record<string, readonly EditorTextEdit[]> = {};
  for (const [uri, edits] of Object.entries(ws.changes)) {
    changes[fileUriToPath(uri)] = edits.map(fromLspTextEdit);
  }
  return {
    changes,
    resourceOperations: ws.resourceOperations?.length ? ws.resourceOperations : undefined,
    orderedOperations: ws.orderedOperations?.length ? ws.orderedOperations : undefined,
    label,
  };
}

export function mapSelectionRangeNode(node: LspSelectionRange): EditorSelectionRangeNode {
  return {
    start: { line: node.range.start.line, column: node.range.start.column },
    end: { line: node.range.end.line, column: node.range.end.column },
    parent: node.parent ? mapSelectionRangeNode(node.parent) : null,
  };
}
