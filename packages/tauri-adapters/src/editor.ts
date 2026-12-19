import { Channel } from '@tauri-apps/api/core';
import {
  BatchTextEdit,
  BracketColorSpan,
  BufferSummary,
  CreateBufferOptions,
  DecorationItem,
  EditOperation,
  EditorBackendApi,
  EditorCompareApplyResult,
  EditorCompareSource,
  EditorDerivedEvent,
  EditorPosition,
  EditorViewId,
  EnclosingBlockRange,
  EncodingKind,
  FoldRange,
  ImageAssetData,
  IndentStyle,
  LanguageId,
  LineEnding,
  MoveDirection,
  MoveGranularity,
  RecentEditEntry,
  SearchMatch,
  SearchOptions,
  SelectionCopyPayload,
  SpellIssue,
  StickyLine,
  StructureSymbol,
  TagLineDepths,
  TextContextLimits,
  TextContextSlice,
  ViewportFrame,
  VimKeyInput,
  VimKeyResponse,
} from '@dev-commander/super-editor';
import { createLazyBackendProxy } from '@dev-commander/ui-kit';
import { invokeCommand, isDesktopRuntime } from './ipc';

interface FrameWindowPayload {
  readonly firstLine: number;
  readonly visibleRows: number;
  readonly firstCol: number;
  readonly visibleCols: number;
  readonly viewId: EditorViewId;
}

export class TauriEditorBackend implements EditorBackendApi {
  readonly isDesktopLive = true;
  private readonly windows = new Map<string, FrameWindowPayload>();

  private windowKey(bufferId: string, viewId: EditorViewId): string {
    return `${bufferId}::${viewId}`;
  }

  private getWindow(bufferId: string, viewId: EditorViewId = 'primary'): FrameWindowPayload {
    return (
      this.windows.get(this.windowKey(bufferId, viewId)) ?? {
        firstLine: 1,
        visibleRows: 60,
        firstCol: 0,
        visibleCols: 240,
        viewId,
      }
    );
  }

  async listBuffers(): Promise<BufferSummary[]> {
    return invokeCommand<BufferSummary[]>('editor_list_buffers');
  }

  async createBuffer(options: CreateBufferOptions): Promise<BufferSummary> {
    return invokeCommand<BufferSummary>('editor_create_buffer', {
      title: options.title,
      path: options.path ?? null,
      text: options.text ?? '',
      language: options.language ?? null,
      readOnly: options.readOnly ?? false,
    });
  }

  async openBuffer(
    path: string,
    initialText?: string,
    detectEditorConfig?: boolean,
  ): Promise<BufferSummary> {
    return invokeCommand<BufferSummary>('editor_open_file', {
      path,
      initialText: initialText ?? null,
      detectEditorConfig: detectEditorConfig ?? true,
    });
  }

  async closeBuffer(bufferId: string): Promise<void> {
    this.windows.delete(this.windowKey(bufferId, 'primary'));
    this.windows.delete(this.windowKey(bufferId, 'secondary'));
    await invokeCommand<void>('editor_close_buffer', { bufferId });
  }

  async saveBuffer(bufferId: string, targetPath?: string): Promise<BufferSummary> {
    return invokeCommand<BufferSummary>('editor_save_file', {
      bufferId,
      targetPath: targetPath ?? null,
    });
  }

  async reloadBuffer(bufferId: string, diskText?: string): Promise<BufferSummary> {
    return invokeCommand<BufferSummary>('editor_reload_buffer', {
      bufferId,
      diskText: diskText ?? null,
    });
  }

  async getBufferText(bufferId: string): Promise<string> {
    return invokeCommand<string>('editor_get_text', { bufferId });
  }

  async readPreviewImage(path: string): Promise<string | null> {
    try {
      const image = await invokeCommand<{ readonly mime: string; readonly dataBase64: string }>(
        'read_preview_image',
        { path },
      );
      return `data:${image.mime};base64,${image.dataBase64}`;
    } catch {
      // Missing, oversized, or non-image files keep their alt text in the preview.
      return null;
    }
  }

  async readImageAsset(path: string): Promise<ImageAssetData> {
    const image = await invokeCommand<{
      readonly mime: string;
      readonly dataBase64: string;
      readonly byteLen: number;
    }>('read_image_file', { path });
    return {
      dataUrl: `data:${image.mime};base64,${image.dataBase64}`,
      mime: image.mime,
      byteLen: image.byteLen,
    };
  }

  async getViewportFrame(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
    firstCol = 0,
    visibleCols = 240,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    const window: FrameWindowPayload = {
      firstLine: Math.max(1, firstLine),
      visibleRows: Math.max(1, visibleRows),
      firstCol: Math.max(0, firstCol),
      visibleCols: Math.max(16, visibleCols),
      viewId,
    };
    this.windows.set(this.windowKey(bufferId, viewId), window);
    return invokeCommand<ViewportFrame>('editor_get_frame', {
      bufferId,
      firstLine: window.firstLine,
      visibleRows: window.visibleRows,
      firstCol: window.firstCol,
      visibleCols: window.visibleCols,
      viewId,
    });
  }

  async insertText(
    bufferId: string,
    text: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'insertText', text },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async insertWithAutoClose(
    bufferId: string,
    ch: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'insertWithAutoClose', ch },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async insertNewline(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'insertNewline' },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async deleteBackward(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'deleteBackward' },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async deleteForward(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'deleteForward' },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async setCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_caret', {
      bufferId,
      position,
      window: this.getWindow(bufferId, viewId),
    });
  }

  async addCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'addCaret', position },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async toggleCaret(
    bufferId: string,
    position: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'toggleCaret', position },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async setSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'setSelection', anchor, head },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async setBlockSelection(
    bufferId: string,
    anchor: EditorPosition,
    head: EditorPosition,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'setBlockSelection', anchor, head },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async clearSecondaryCarets(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'clearSecondaryCarets' },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async undoCursor(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'undoCursor' },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async moveCarets(
    bufferId: string,
    direction: MoveDirection,
    granularity: MoveGranularity,
    extend = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_selections', {
      bufferId,
      selection: { kind: 'moveCarets', direction, granularity, extend },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async getSelectedText(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<SelectionCopyPayload> {
    return invokeCommand<SelectionCopyPayload>('editor_get_selected_text', {
      bufferId,
      viewId,
    });
  }

  async getCompareSource(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<EditorCompareSource> {
    return invokeCommand<EditorCompareSource>('editor_compare_source', { bufferId, viewId });
  }

  async applyCompareResult(
    bufferId: string,
    start: EditorPosition,
    end: EditorPosition,
    text: string,
    expectedRevision: number,
    viewId: EditorViewId = 'primary',
  ): Promise<EditorCompareApplyResult> {
    return invokeCommand<EditorCompareApplyResult>('editor_apply_compare_result', {
      bufferId,
      viewId,
      start,
      end,
      text,
      expectedRevision,
      window: this.getWindow(bufferId, viewId),
    });
  }

  async cutSelection(
    bufferId: string,
    viewId: EditorViewId = 'primary',
  ): Promise<SelectionCopyPayload & { readonly frame: ViewportFrame }> {
    return invokeCommand<SelectionCopyPayload & { readonly frame: ViewportFrame }>(
      'editor_cut_selection',
      {
        bufferId,
        window: this.getWindow(bufferId, viewId),
      },
    );
  }

  async pasteText(
    bufferId: string,
    text: string,
    wholeLine = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'pasteText', text, wholeLine },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async moveSelectedText(
    bufferId: string,
    targetPos: EditorPosition,
    copyOnly = false,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'moveSelectedText', target: targetPos, copyOnly },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async replaceRange(
    bufferId: string,
    start: EditorPosition,
    end: EditorPosition,
    text: string,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'replaceRange', start, end, text },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async applyBatchEdits(
    bufferId: string,
    edits: readonly BatchTextEdit[],
    primaryIndex?: number,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: {
        kind: 'applyBatchEdits',
        edits: edits.map((e) => ({
          start: e.start,
          end: e.end,
          newText: e.newText,
          utf16Columns: Boolean(e.utf16Columns),
        })),
        primaryIndex: primaryIndex ?? null,
      },
      window: this.getWindow(bufferId, viewId),
    });
  }

  async replaceSingleMatch(
    bufferId: string,
    match: SearchMatch,
    replacement: string,
    options: SearchOptions,
  ): Promise<ViewportFrame> {
    const res = await invokeCommand<{ replaced: number; frame: ViewportFrame }>(
      'editor_replace_matches',
      {
        bufferId,
        query: null,
        singleMatch: match,
        replacement,
        options: {
          caseSensitive: options.caseSensitive,
          wholeWord: options.wholeWord,
          regex: options.regex,
        },
        window: this.getWindow(bufferId, 'primary'),
      },
    );
    return res.frame;
  }

  async undo(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_undo', {
      bufferId,
      window: this.getWindow(bufferId, viewId),
    });
  }

  async redo(bufferId: string, viewId: EditorViewId = 'primary'): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_redo', {
      bufferId,
      window: this.getWindow(bufferId, viewId),
    });
  }

  async runOperation(
    bufferId: string,
    operation: EditOperation,
    viewId: EditorViewId = 'primary',
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_multi_edit', {
      bufferId,
      operation,
      window: this.getWindow(bufferId, viewId),
    });
  }

  async search(bufferId: string, query: string, options: SearchOptions): Promise<SearchMatch[]> {
    return invokeCommand<SearchMatch[]>('editor_search', {
      bufferId,
      query,
      options: {
        caseSensitive: options.caseSensitive,
        wholeWord: options.wholeWord,
        regex: options.regex,
      },
    });
  }

  async replaceAll(
    bufferId: string,
    query: string,
    replacement: string,
    options: SearchOptions,
  ): Promise<{ replaced: number; frame: ViewportFrame }> {
    return invokeCommand<{ replaced: number; frame: ViewportFrame }>('editor_replace_matches', {
      bufferId,
      query,
      singleMatch: null,
      replacement,
      options: {
        caseSensitive: options.caseSensitive,
        wholeWord: options.wholeWord,
        regex: options.regex,
      },
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setLineEnding(bufferId: string, lineEnding: LineEnding): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_eol', {
      bufferId,
      lineEnding,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setIndentStyle(
    bufferId: string,
    indentStyle: IndentStyle,
    tabSize?: number,
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_indent_style', {
      bufferId,
      indentStyle,
      tabSize: tabSize ?? null,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setVimEnabled(bufferId: string, enabled: boolean): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_vim_set_enabled', {
      bufferId,
      enabled,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async handleVimKey(
    bufferId: string,
    input: VimKeyInput,
    viewId: EditorViewId = 'primary',
  ): Promise<VimKeyResponse> {
    return invokeCommand<VimKeyResponse>('editor_vim_key', {
      bufferId,
      input,
      window: this.getWindow(bufferId, viewId),
    });
  }

  async checkSpelling(
    bufferId: string,
    firstLine: number,
    lastLine: number,
  ): Promise<SpellIssue[]> {
    return invokeCommand<SpellIssue[]>('editor_check_spelling', {
      bufferId,
      firstLine,
      lastLine,
    });
  }

  async addSpellWord(word: string): Promise<string[]> {
    return invokeCommand<string[]>('editor_spell_add_word', { word });
  }

  async ignoreSpellWord(bufferId: string, word: string): Promise<boolean> {
    return invokeCommand<boolean>('editor_spell_ignore_word', { bufferId, word });
  }

  async setLanguage(bufferId: string, language: LanguageId): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_language', {
      bufferId,
      language,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setEncoding(
    bufferId: string,
    encoding: EncodingKind,
    mode: 'reopen' | 'save' = 'save',
  ): Promise<ViewportFrame> {
    const command = mode === 'reopen' ? 'editor_reopen_with_encoding' : 'editor_set_save_encoding';
    return invokeCommand<ViewportFrame>(command, {
      bufferId,
      encoding,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setReadOnly(bufferId: string, readOnly: boolean): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_read_only', {
      bufferId,
      readOnly,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async toggleFold(
    bufferId: string,
    startLine: number,
    collapsedStarts?: readonly number[],
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_toggle_fold', {
      bufferId,
      startLine,
      collapsedStarts: collapsedStarts ? Array.from(collapsedStarts) : null,
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async getMinimapSlice(bufferId: string, maxSamples = 600): Promise<string[]> {
    return invokeCommand<string[]>('editor_get_minimap_slice', {
      bufferId,
      maxSamples,
    });
  }

  async getBracketColors(
    bufferId: string,
    firstLine: number,
    visibleRows: number,
  ): Promise<BracketColorSpan[]> {
    return invokeCommand<BracketColorSpan[]>('editor_get_viewport_brackets', {
      bufferId,
      firstLine,
      visibleRows,
    });
  }

  async getBufferOutline(bufferId: string): Promise<StructureSymbol[]> {
    return invokeCommand<StructureSymbol[]>('editor_get_buffer_outline', { bufferId });
  }

  async getBufferFolds(bufferId: string): Promise<FoldRange[]> {
    return invokeCommand<FoldRange[]>('editor_get_buffer_folds', { bufferId });
  }

  async getBufferStickyLines(
    bufferId: string,
    topLine: number,
    maxSticky = 5,
  ): Promise<StickyLine[]> {
    return invokeCommand<StickyLine[]>('editor_get_buffer_sticky_lines', {
      bufferId,
      topLine,
      maxSticky,
    });
  }

  async getTagDepths(bufferId: string, lines: readonly number[]): Promise<TagLineDepths> {
    return invokeCommand<TagLineDepths>('editor_get_tag_depths', { bufferId, lines });
  }

  async replaceAllText(bufferId: string, text: string): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_apply_edit', {
      bufferId,
      edit: { kind: 'replaceAllText', text },
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async setDecorations(
    bufferId: string,
    owner: string,
    items: readonly DecorationItem[],
  ): Promise<ViewportFrame> {
    return invokeCommand<ViewportFrame>('editor_set_decorations', {
      bufferId,
      owner,
      items: items.map((item) => ({
        kind: item.kind,
        startLine: item.startLine,
        startCol: item.startCol,
        endLine: item.endLine,
        endCol: item.endCol,
        message: item.message ?? null,
        gutter: item.gutter ?? null,
        wholeLine: Boolean(item.wholeLine),
      })),
      window: this.getWindow(bufferId, 'primary'),
    });
  }

  async completeWords(bufferId: string, prefix: string, limit = 12): Promise<string[]> {
    return invokeCommand<string[]>('editor_complete_words', {
      bufferId,
      prefix,
      limit,
    });
  }

  async getEnclosingBlock(
    bufferId: string,
    position: EditorPosition,
  ): Promise<EnclosingBlockRange | null> {
    return invokeCommand<EnclosingBlockRange | null>('editor_get_enclosing_block', {
      bufferId,
      position,
    });
  }

  async getRecentEdits(bufferId: string, limit = 8): Promise<readonly RecentEditEntry[]> {
    return invokeCommand<RecentEditEntry[]>('editor_get_recent_edits', {
      bufferId,
      limit,
    });
  }

  async getTextContext(
    bufferId: string,
    position: EditorPosition | null,
    limits: TextContextLimits,
  ): Promise<TextContextSlice> {
    return invokeCommand<TextContextSlice>('editor_get_text_context', {
      bufferId,
      position,
      limits,
    });
  }

  async subscribeDerivedEvents(
    bufferId: string,
    onEvent: (event: EditorDerivedEvent) => void,
    window?: {
      readonly firstLine: number;
      readonly visibleRows: number;
      readonly firstCol: number;
      readonly visibleCols: number;
    },
  ): Promise<() => void> {
    let closed = false;
    const channel = new Channel<EditorDerivedEvent>();
    channel.onmessage = (event) => {
      if (!closed) {
        onEvent(event);
      }
    };
    const effectiveWindow = window
      ? { ...window, viewId: 'primary' as const }
      : this.getWindow(bufferId, 'primary');
    const subscriptionId = await invokeCommand<number>('editor_subscribe_derived', {
      bufferId,
      window: effectiveWindow,
      channel,
    });
    return () => {
      if (closed) return;
      closed = true;
      void invokeCommand<void>('editor_unsubscribe_derived', {
        viewId: effectiveWindow.viewId,
        subscriptionId,
      }).catch(() => undefined);
    };
  }
}

export function createEditorBackend(): EditorBackendApi {
  return isDesktopRuntime()
    ? new TauriEditorBackend()
    : createLazyBackendProxy<EditorBackendApi>(
        () =>
          import('@dev-commander/super-editor/in-memory').then(
            (m) => new m.InMemoryEditorBackend(),
          ),
        { readPreviewImage: undefined },
      );
}
