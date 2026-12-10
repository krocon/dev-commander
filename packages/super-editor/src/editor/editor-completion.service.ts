import { findSmartImportInsertLine } from '../completion-ranking.helper';
import { detectPathCompletionContext } from '../path-completion.helper';
import { BatchTextEdit, EditorPosition, LanguageId, ViewportFrame } from '../editor-backend.models';
import {
  EditorCompletionItem,
  EditorCompletionRequestOptions,
} from '../editor-intelligence.models';
import {
  advancePositionByTextOffset,
  buildActiveSnippetSession,
  comparePositions,
  parseSnippetClient,
  replaceActiveTabstopText,
} from '../snippet-session.helper';
import { Injectable } from '@angular/core';
import { SuperEditorHost } from './editor-host.token';

@Injectable()
export class EditorCompletionService {
  private se!: SuperEditorHost;

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  isInsideCommentOrString(frame: ViewportFrame, caret: EditorPosition): boolean {
    const rowIdx = frame.lines.findIndex((l) => l.lineNumber === caret.line);
    if (rowIdx < 0) return false;
    const spans = frame.spans[rowIdx] ?? [];
    const col0 = Math.max(0, caret.column - 2);
    for (const span of spans) {
      if (col0 >= span.startCol && col0 < span.endCol) {
        return span.tokenKind === 'comment' || span.tokenKind === 'string';
      }
    }
    return false;
  }

  scheduleCompletionItemResolve(index: number): void {
    if (this.se.completionResolveTimer !== null) {
      clearTimeout(this.se.completionResolveTimer);
      this.se.completionResolveTimer = null;
    }
    const items = this.se.completionItems();
    const target = items[index];
    if (!target || !target.needsResolve || !this.se.intelligence.resolveCompletionItem) {
      return;
    }
    const filePath =
      this.se.render.activeBuffer()?.path ?? this.se.render.activeBuffer()?.title ?? undefined;
    const seq = this.se.completionQuerySeq;
    this.se.completionResolveTimer = setTimeout(() => {
      this.se.completionResolveTimer = null;
      void this.se.intelligence.resolveCompletionItem?.(target, filePath).then((resolved) => {
        if (this.se.destroyed || !this.se.completionOpen() || seq !== this.se.completionQuerySeq) {
          return;
        }
        this.se.completionRawItems = this.se.completionRawItems.map((it) =>
          it.label === target.label && it.kind === target.kind ? resolved : it,
        );
        this.se.completionItems.update((list) =>
          list.map((it) =>
            it.label === target.label && it.kind === target.kind
              ? { ...resolved, matchIndices: it.matchIndices }
              : it,
          ),
        );
      });
    }, 80);
  }

  filterCompletionItemsLocally(
    language: LanguageId,
    wordPrefix: string,
    rawItems: readonly EditorCompletionItem[],
  ): readonly EditorCompletionItem[] {
    const disabledSet = new Set(this.se.disabledPostfixIds());
    const langPrefix =
      language === 'typeScript' || language === 'javaScript'
        ? 'ts'
        : language === 'rust'
          ? 'rust'
          : language === 'python'
            ? 'python'
            : language === 'java'
              ? 'java'
              : language;
    const enabledItems =
      disabledSet.size > 0
        ? rawItems.filter(
            (item) =>
              item.replaceStartCol === undefined || !disabledSet.has(`${langPrefix}:${item.label}`),
          )
        : rawItems;
    const hasPostfix = enabledItems.some((item) => item.replaceStartCol !== undefined);
    const ranked = this.se.clientFrecency.rankItems(language, wordPrefix, enabledItems, {
      caseSensitivity: this.se.completionCaseSensitivity(),
      sortByFrecency: this.se.sortByFrecency(),
      filterNonMatching: wordPrefix.length > 0 && !hasPostfix,
      limit: 120,
    });
    return ranked;
  }

  refreshOpenCompletionAfterEdit(frame: ViewportFrame, deletedChar: boolean): void {
    if (!this.se.completionOpen()) {
      return;
    }
    if (frame.caret.line !== this.se.completionAnchorLine) {
      this.se.aiInlineSvc.closeCompletionPopup();
      return;
    }
    const curRow = frame.lines.find((l) => l.lineNumber === frame.caret.line);
    const lineText = curRow?.text ?? '';
    const relCol = Math.max(0, frame.caret.column - 1 - frame.firstCol);
    const before = lineText.slice(0, relCol);
    const wordMatch = /([A-Za-z0-9_$]*)$/.exec(before);
    const wordPrefix = wordMatch?.[1] ?? '';

    if (frame.caret.column < this.se.completionAnchorCol) {
      if (deletedChar && wordPrefix.length > 0) {
        void this.triggerCompletions({ triggerKind: 3 });
      } else {
        this.se.aiInlineSvc.closeCompletionPopup();
      }
      return;
    }

    if (deletedChar && wordPrefix.length === 0 && !before.endsWith('.') && !before.endsWith(':')) {
      this.se.aiInlineSvc.closeCompletionPopup();
      return;
    }

    const filtered = this.filterCompletionItemsLocally(
      frame.language,
      wordPrefix,
      this.se.completionRawItems,
    );
    if (filtered.length === 0) {
      if (this.se.completionIsIncomplete) {
        void this.triggerCompletions({ triggerKind: 3 });
      } else {
        this.se.aiInlineSvc.closeCompletionPopup();
      }
      return;
    }
    this.se.completionItems.set(filtered);
    this.se.completionIndex.set(0);

    if (
      this.se.completionIsIncomplete ||
      (deletedChar && wordPrefix.length < this.se.completionAnchorPrefixLen)
    ) {
      void this.triggerCompletions({ triggerKind: 3 });
    }
  }

  async triggerSmartCompletions(): Promise<void> {
    const secondInvocation = this.se.completionOpen() && this.se.completionSmartMode();
    await this.triggerCompletions({
      triggerKind: 1,
      smartMode: true,
      secondInvocation,
    });
  }

  async completeCurrentStatement(): Promise<boolean> {
    const id = this.se.activeBufferId();
    const frame = this.se.primaryFrame();
    if (!id || !frame || !this.se.menusTabsSvc.guardWritable()) return false;
    this.se.aiInlineSvc.closeCompletionPopup();
    this.se.aiInlineSvc.resetHippieSession();
    this.dismissSnippetSession();

    const text = await this.se.imeInputSvc.ensureIntelligenceText(true);
    const edit = this.se.intelligence.completeCurrentStatement
      ? await this.se.intelligence.completeCurrentStatement(
          text,
          frame.language,
          frame.caret,
          frame.indentStyle,
        )
      : (await import('../statement-complete.helper')).completeCurrentStatementClient(
          text,
          frame.language,
          frame.caret,
          frame.indentStyle,
        );
    if (!edit || !edit.changed || edit.edits.length === 0) {
      return false;
    }

    let nextFrame: ViewportFrame;
    if (this.se.backend.applyBatchEdits) {
      nextFrame = await this.se.backend.applyBatchEdits(id, edit.edits, edit.edits.length - 1);
    } else {
      const first = edit.edits[0]!;
      nextFrame = await this.se.backend.replaceRange(id, first.start, first.end, first.newText);
    }
    nextFrame = await this.se.backend.setCaret(id, edit.nextCaret);
    this.se.primaryFrame.set(nextFrame);
    this.se.buffersSvc.promotePreviewTab(id);
    await this.se.intellisenseSvc.refreshBufferList();
    await this.se.buffersSvc.syncActiveBufferText();
    this.se.pointerSvc.focusImeInput();
    return true;
  }

  async triggerHippieCompletion(direction: 1 | -1 = 1): Promise<boolean> {
    const id = this.se.activeBufferId();
    const frame = this.se.primaryFrame();
    if (!id || !frame || !this.se.menusTabsSvc.guardWritable()) return false;
    this.se.aiInlineSvc.closeCompletionPopup();

    const existing = this.se.activeHippieSession();
    if (
      existing &&
      existing.bufferId === id &&
      existing.candidates.length > 0 &&
      existing.currentEnd.line === frame.caret.line &&
      existing.currentEnd.column === frame.caret.column
    ) {
      const len = existing.candidates.length;
      const nextIdx = (existing.activeIndex + direction + len) % len;
      const nextWord = existing.candidates[nextIdx]!.word;
      // Undo previous cycle insertion so a single Undo always restores the original prefix
      await this.se.backend.undo(id);
      const replaceEnd: EditorPosition = {
        line: existing.replaceStart.line,
        column: existing.replaceStart.column + existing.prefix.length,
      };
      let nextFrame = await this.se.backend.replaceRange(
        id,
        existing.replaceStart,
        replaceEnd,
        nextWord,
      );
      const nextCaret: EditorPosition = {
        line: existing.replaceStart.line,
        column: existing.replaceStart.column + nextWord.length,
      };
      nextFrame = await this.se.backend.setCaret(id, nextCaret);
      this.se.activeHippieSession.set({
        ...existing,
        currentEnd: nextCaret,
        activeIndex: nextIdx,
      });
      this.se.primaryFrame.set(nextFrame);
      await this.se.buffersSvc.syncActiveBufferText();
      this.se.pointerSvc.focusImeInput();
      return true;
    }

    const activeText = await this.se.imeInputSvc.ensureIntelligenceText(true);
    const otherBuffers: [string, string][] = [];
    for (const buf of this.se.buffers()) {
      if (buf.id === id) continue;
      try {
        const bufText = await this.se.backend.getBufferText(buf.id);
        if (bufText) {
          otherBuffers.push([buf.id, bufText]);
        }
      } catch {
        // Ignore unreadable/closed tab during hippie scan
      }
    }

    const result = this.se.intelligence.provideHippieCandidates
      ? await this.se.intelligence.provideHippieCandidates(activeText, frame.caret, otherBuffers)
      : (await import('../hippie-completion.helper')).collectHippieCandidatesClient(
          activeText,
          frame.caret,
          otherBuffers,
          64,
        );

    if (!result || result.candidates.length === 0) {
      this.se.aiInlineSvc.resetHippieSession();
      return false;
    }

    const initialIdx = direction > 0 ? 0 : result.candidates.length - 1;
    const chosenWord = result.candidates[initialIdx]!.word;
    let nextFrame = await this.se.backend.replaceRange(
      id,
      result.replaceStart,
      result.replaceEnd,
      chosenWord,
    );
    const nextCaret: EditorPosition = {
      line: result.replaceStart.line,
      column: result.replaceStart.column + chosenWord.length,
    };
    nextFrame = await this.se.backend.setCaret(id, nextCaret);
    this.se.activeHippieSession.set({
      bufferId: id,
      prefix: result.prefix,
      replaceStart: result.replaceStart,
      currentEnd: nextCaret,
      candidates: result.candidates,
      activeIndex: initialIdx,
    });
    this.se.primaryFrame.set(nextFrame);
    this.se.buffersSvc.promotePreviewTab(id);
    await this.se.intellisenseSvc.refreshBufferList();
    await this.se.buffersSvc.syncActiveBufferText();
    this.se.pointerSvc.focusImeInput();
    return true;
  }

  async triggerCompletions(options?: EditorCompletionRequestOptions): Promise<void> {
    this.se.aiInlineSvc.cancelAutoPopupTimer();
    this.se.aiInlineSvc.resetHippieSession();
    const frame = this.se.primaryFrame();
    if (!frame) return;
    const reqSeq = ++this.se.completionQuerySeq;
    // For typing-driven popups (auto-popup / Basic completion and the re-query of an incomplete
    // list on the next keystroke) derive line-aligned text from the current ViewportFrame instead
    // of issuing a full-document `editor_get_text` IPC. Only a full-text mirror that is actively
    // kept in sync (Markdown/SVG preview) takes precedence; an incidental `activeBufferFullText`
    // snapshot cached by inline completion, signature help or code actions must not, otherwise
    // every popup after the first typing pause would transfer the whole document again.
    const activeId = this.se.activeBufferId();
    const hasMaintainedFullText =
      activeId !== null && this.se.viewportSyncSvc.maintainsFullTextMirror(activeId);
    const canUseViewportContext =
      (options?.triggerKind === 1 || options?.triggerKind === 3) &&
      !options?.smartMode &&
      !hasMaintainedFullText &&
      Boolean(this.se.intelligence.provideCompletionList) &&
      frame.firstCol === 0 &&
      (frame.foldedLineStarts?.length ?? 0) === 0 &&
      frame.lines.length > 0;
    const text = canUseViewportContext
      ? '\n'.repeat(Math.max(0, frame.firstLine - 1)) + frame.lines.map((l) => l.text).join('\n')
      : await this.se.imeInputSvc.ensureIntelligenceText(true);
    const curLine = text.split('\n')[frame.caret.line - 1] ?? '';
    const before = curLine.slice(0, frame.caret.column - 1);
    const prefixMatch = /([@A-Za-z0-9_$.]*)$/.exec(before);
    const prefix = prefixMatch?.[1] ?? '';
    const wordMatch = /([A-Za-z0-9_$]*)$/.exec(before);
    const wordPrefix = wordMatch?.[1] ?? '';
    const filePath =
      this.se.render.activeBuffer()?.path ?? this.se.render.activeBuffer()?.title ?? undefined;

    let rawItems: readonly EditorCompletionItem[];
    let isIncomplete = false;
    let smartMode = Boolean(options?.smartMode);
    let expectedTypeName: string | null = null;
    let smartFallbackMessage: string | null = null;
    let isPathCompletion = false;

    if (this.se.intelligence.provideCompletionList) {
      const result = await this.se.intelligence.provideCompletionList(
        text,
        frame.language,
        frame.caret,
        prefix,
        filePath,
        options,
      );
      rawItems = result.items;
      isIncomplete = result.isIncomplete;
      smartMode = result.smartMode ?? smartMode;
      expectedTypeName = result.expectedTypeName ?? null;
      smartFallbackMessage = result.smartFallbackMessage ?? null;
      isPathCompletion = Boolean(result.isPathCompletion);
    } else {
      const pathCtx = detectPathCompletionContext(text, frame.language, frame.caret);
      if (pathCtx && this.se.intelligence.providePathCompletions) {
        const pathItems = await this.se.intelligence.providePathCompletions(
          text,
          frame.language,
          frame.caret,
          filePath,
        );
        if (pathItems.length > 0) {
          rawItems = pathItems;
          isPathCompletion = true;
        } else {
          rawItems = await this.se.intelligence.provideCompletions(
            text,
            frame.language,
            frame.caret,
            prefix,
            filePath,
            options,
          );
        }
      } else {
        rawItems = await this.se.intelligence.provideCompletions(
          text,
          frame.language,
          frame.caret,
          prefix,
          filePath,
          options,
        );
      }

      if (smartMode && !isPathCompletion) {
        const smartMod = await import('../smart-completion.helper');
        let hint = this.se.intelligence.analyzeExpectedType
          ? await this.se.intelligence.analyzeExpectedType(text, frame.language, frame.caret)
          : smartMod.analyzeExpectedTypeClient(text, frame.language, frame.caret);
        if (hint && hint.contextKind === 'callArgument' && !hint.typeName) {
          const sig = await this.se.intelligence.provideSignatureHelp(
            text,
            frame.language,
            frame.caret,
            filePath,
          );
          hint = smartMod.enrichExpectedTypeFromSignatureHelp(hint, sig);
        }
        if (hint) {
          expectedTypeName =
            hint.typeName ??
            (hint.isBooleanContext
              ? frame.language === 'rust'
                ? 'bool'
                : 'boolean'
              : hint.isNumericContext
                ? 'number'
                : null);
          const filteredSmart = smartMod.applySmartTypeMatching(
            rawItems,
            hint,
            true,
            Boolean(options?.secondInvocation),
          );
          rawItems = filteredSmart.items;
          smartFallbackMessage = filteredSmart.fallbackMessage ?? null;
        }
      }
    }

    if (this.se.destroyed || reqSeq !== this.se.completionQuerySeq) {
      return;
    }

    this.se.completionRawItems = rawItems;
    this.se.completionIsIncomplete = isIncomplete;
    this.se.completionAnchorLine = frame.caret.line;
    this.se.completionAnchorCol = Math.max(1, frame.caret.column - wordPrefix.length);
    this.se.completionAnchorPrefixLen = wordPrefix.length;
    this.se.completionSmartMode.set(smartMode);
    this.se.completionExpectedTypeLabel.set(expectedTypeName);
    this.se.completionSmartFallbackMessage.set(smartFallbackMessage);

    const ranked = isPathCompletion
      ? rawItems
      : this.filterCompletionItemsLocally(frame.language, wordPrefix, rawItems);
    this.se.completionItems.set(ranked);
    this.se.completionIndex.set(0);
    if (ranked.length > 0) {
      this.se.aiInlineSvc.cancelPendingInlineCompletion();
    }
    this.se.completionOpen.set(ranked.length > 0);
  }

  async acceptCompletion(
    item: EditorCompletionItem,
    mode: 'insert' | 'replace' = 'insert',
  ): Promise<void> {
    const id = this.se.activeBufferId();
    const frame = this.se.primaryFrame();
    if (!id || !frame || !this.se.menusTabsSvc.guardWritable()) return;
    this.se.aiInlineSvc.closeCompletionPopup();

    const filePath =
      this.se.render.activeBuffer()?.path ?? this.se.render.activeBuffer()?.title ?? undefined;
    let resolved = item;
    if (item.needsResolve && this.se.intelligence.resolveCompletionItem) {
      try {
        resolved = await Promise.race([
          this.se.intelligence.resolveCompletionItem(item, filePath),
          new Promise<EditorCompletionItem>((resolve) => setTimeout(() => resolve(item), 250)),
        ]);
      } catch {
        resolved = item;
      }
    }

    const fullText = await this.se.imeInputSvc.ensureIntelligenceText(true);
    const lines = fullText.split('\n');
    const curLine = lines[frame.caret.line - 1] ?? '';
    const lineScalars = Array.from(curLine);
    const col0 = Math.max(0, Math.min(frame.caret.column - 1, lineScalars.length));
    const before = lineScalars.slice(0, col0).join('');
    const after = lineScalars.slice(col0).join('');
    const leftWordLen = Array.from(/([A-Za-z0-9_$]*)$/.exec(before)?.[1] ?? '').length;
    const rightWordLen = Array.from(/^([A-Za-z0-9_$]*)/.exec(after)?.[1] ?? '').length;

    let primaryStart: EditorPosition;
    let primaryEnd: EditorPosition;
    let primaryText = resolved.insertText;
    let primaryUtf16 = false;

    if (resolved.textEdit) {
      primaryUtf16 = Boolean(resolved.textEdit.utf16Columns);
      primaryText = resolved.isSnippet ? resolved.insertText : resolved.textEdit.newText;
      if (resolved.textEdit.kind === 'insertReplace') {
        const chosenRange =
          mode === 'replace' ? resolved.textEdit.replace : resolved.textEdit.insert;
        primaryStart = chosenRange.start;
        primaryEnd = chosenRange.end;
      } else {
        primaryStart = resolved.textEdit.range.start;
        primaryEnd = resolved.textEdit.range.end;
        if (
          mode === 'replace' &&
          rightWordLen > 0 &&
          primaryEnd.line === frame.caret.line &&
          primaryEnd.column <= frame.caret.column
        ) {
          primaryEnd = {
            line: frame.caret.line,
            column: frame.caret.column + rightWordLen,
          };
          primaryUtf16 = false;
        }
      }
    } else if (resolved.replaceStartCol !== undefined) {
      primaryStart = { line: frame.caret.line, column: Math.max(1, resolved.replaceStartCol) };
      primaryEnd = frame.caret;
    } else {
      const startCol = Math.max(1, frame.caret.column - leftWordLen);
      const endCol = mode === 'replace' ? frame.caret.column + rightWordLen : frame.caret.column;
      primaryStart = { line: frame.caret.line, column: startCol };
      primaryEnd = { line: frame.caret.line, column: endCol };
    }

    const batchEdits: BatchTextEdit[] = [];

    if (resolved.additionalTextEdits && resolved.additionalTextEdits.length > 0) {
      for (const extra of resolved.additionalTextEdits) {
        batchEdits.push({
          start: extra.start,
          end: extra.end,
          newText: extra.newText,
          utf16Columns: extra.utf16Columns,
        });
      }
    } else if (resolved.autoImport && !fullText.includes(resolved.autoImport.trim())) {
      const importLine = resolved.autoImport.endsWith('\n')
        ? resolved.autoImport
        : `${resolved.autoImport}\n`;
      const insertLine = findSmartImportInsertLine(lines, frame.language);
      batchEdits.push({
        start: { line: insertLine, column: 1 },
        end: { line: insertLine, column: 1 },
        newText: importLine,
      });
    }

    const primaryIndex = batchEdits.length;
    const isSnippetInsert = Boolean(resolved.isSnippet);
    let parsedSnippet: ReturnType<typeof parseSnippetClient> | null = null;
    if (isSnippetInsert) {
      const startLineText = lines[primaryStart.line - 1] ?? '';
      const baseIndent = /^[\t ]*/.exec(startLineText)?.[0] ?? '';
      parsedSnippet = parseSnippetClient(
        primaryText,
        {
          baseIndent,
          filePath: filePath ?? null,
          currentLine: startLineText,
          selectedText: '',
        },
        frame.indentStyle,
      );
      primaryText = parsedSnippet.expandedText;
    }

    batchEdits.push({
      start: primaryStart,
      end: primaryEnd,
      newText: primaryText,
      utf16Columns: primaryUtf16,
    });

    // Compute shifted insert origin when additionalTextEdits (e.g. auto-imports) insert lines above primaryStart.
    let lineDeltaBeforePrimary = 0;
    for (let i = 0; i < primaryIndex; i += 1) {
      const extra = batchEdits[i]!;
      if (extra.end.line <= primaryStart.line) {
        const removedLines = Math.max(0, extra.end.line - extra.start.line);
        const addedLines = (extra.newText.match(/\n/g) ?? []).length;
        lineDeltaBeforePrimary += addedLines - removedLines;
      }
    }
    const effectiveInsertOrigin: EditorPosition = {
      line: Math.max(1, primaryStart.line + lineDeltaBeforePrimary),
      column: primaryStart.column,
    };

    let nextFrame = this.se.backend.applyBatchEdits
      ? await this.se.backend.applyBatchEdits(id, batchEdits, primaryIndex)
      : await this.se.backend.replaceRange(id, primaryStart, primaryEnd, primaryText);

    if (parsedSnippet) {
      const session = buildActiveSnippetSession(effectiveInsertOrigin, parsedSnippet);
      if (session) {
        this.se.activeSnippetSession.set(session);
        this.se.snippetChoiceIndex.set(0);
        const firstRange = session.groups[0]?.ranges[0];
        if (firstRange) {
          nextFrame =
            comparePositions(firstRange.start, firstRange.end) !== 0
              ? await this.se.backend.setSelection(id, firstRange.start, firstRange.end)
              : await this.se.backend.setCaret(id, firstRange.start);
        }
      } else {
        this.dismissSnippetSession();
        const finalStop = parsedSnippet.tabstops.find((t) => t.index === 0)?.ranges[0];
        if (finalStop) {
          const finalPos = advancePositionByTextOffset(
            effectiveInsertOrigin,
            parsedSnippet.expandedText,
            finalStop.startOffset,
          );
          nextFrame = await this.se.backend.setCaret(id, finalPos);
        }
      }
    } else {
      this.dismissSnippetSession();
    }

    this.se.clientFrecency.recordSelection(frame.language, resolved.label);
    this.se.intelligence.recordCompletionSelection?.(frame.language, resolved.label);

    this.se.primaryFrame.set(nextFrame);
    this.se.buffersSvc.promotePreviewTab(id);
    await this.se.intellisenseSvc.refreshBufferList();
    await this.se.buffersSvc.syncActiveBufferText();
    this.se.pointerSvc.focusImeInput();

    // Selecting a directory in File-Path Completion appends `/` and keeps popup open for the next level
    if (resolved.kind === 'folder' && primaryText.endsWith('/')) {
      void this.triggerCompletions({ triggerKind: 2, triggerCharacter: '/' });
    }
  }

  dismissSnippetSession(): void {
    this.se.activeSnippetSession.set(null);
    this.se.snippetChoiceIndex.set(0);
  }

  snippetTabstopRectsForLine(lineNumber: number): readonly {
    readonly startCol: number;
    readonly widthCols: number;
    readonly active: boolean;
  }[] {
    const session = this.se.activeSnippetSession();
    const frame = this.se.primaryFrame();
    if (!session || !frame) return [];
    const firstCol = frame.firstCol;
    const out: { startCol: number; widthCols: number; active: boolean }[] = [];
    for (let gIdx = 0; gIdx < session.groups.length; gIdx += 1) {
      const group = session.groups[gIdx]!;
      const isActive = gIdx === session.activeGroupIdx;
      if (group.index === 0 && !isActive) continue;
      for (const range of group.ranges) {
        if (lineNumber < range.start.line || lineNumber > range.end.line) continue;
        const startCol = Math.max(
          0,
          (lineNumber === range.start.line ? range.start.column - 1 : 0) - firstCol,
        );
        const endCol =
          lineNumber === range.end.line
            ? Math.max(startCol, range.end.column - 1 - firstCol)
            : startCol + 1;
        out.push({
          startCol,
          widthCols: Math.max(0.25, endCol - startCol),
          active: isActive,
        });
      }
    }
    return out;
  }

  async advanceSnippetTabstop(delta: 1 | -1): Promise<boolean> {
    const session = this.se.activeSnippetSession();
    const id = this.se.activeBufferId();
    if (!session || !id) return false;
    const nextIdx = session.activeGroupIdx + delta;
    if (nextIdx < 0) {
      return false;
    }
    if (nextIdx >= session.groups.length) {
      this.dismissSnippetSession();
      return false;
    }
    const targetGroup = session.groups[nextIdx]!;
    const targetRange = targetGroup.ranges[0];
    if (!targetRange) {
      this.dismissSnippetSession();
      return false;
    }

    const nextFrame =
      comparePositions(targetRange.start, targetRange.end) !== 0
        ? await this.se.backend.setSelection(id, targetRange.start, targetRange.end)
        : await this.se.backend.setCaret(id, targetRange.start);
    this.se.primaryFrame.set(nextFrame);
    this.se.viewportSyncSvc.ensureCaretVisible(
      nextFrame.caret.line,
      nextFrame.caret.column,
      'primary',
    );

    if (targetGroup.index === 0) {
      this.dismissSnippetSession();
    } else {
      this.se.activeSnippetSession.set({
        ...session,
        activeGroupIdx: nextIdx,
      });
      this.se.snippetChoiceIndex.set(0);
    }
    this.se.pointerSvc.focusImeInput();
    return true;
  }

  async acceptSnippetChoice(choice: string): Promise<void> {
    const session = this.se.activeSnippetSession();
    const id = this.se.activeBufferId();
    if (!session || !id || !this.se.menusTabsSvc.guardWritable()) return;
    const fullText = await this.se.imeInputSvc.ensureIntelligenceText(true);
    const replaced = replaceActiveTabstopText(session, fullText, choice);
    if (replaced.edits.length === 0) return;

    const frame = this.se.backend.applyBatchEdits
      ? await this.se.backend.applyBatchEdits(id, replaced.edits, replaced.primaryIndex)
      : await this.se.backend.replaceRange(
          id,
          replaced.edits[0]!.start,
          replaced.edits[0]!.end,
          replaced.edits[0]!.newText,
        );
    this.se.activeSnippetSession.set(replaced.nextSession);
    this.se.viewportSyncSvc.applyMutatedFrame('primary', id, frame);
    await this.se.buffersSvc.syncActiveBufferText();
    await this.advanceSnippetTabstop(1);
  }

  async triggerHoverAtCaret(): Promise<void> {
    const frame = this.se.primaryFrame();
    if (!frame) return;
    const text = await this.se.imeInputSvc.ensureIntelligenceText();
    const filePath =
      this.se.render.activeBuffer()?.path ?? this.se.render.activeBuffer()?.title ?? undefined;
    const card = await this.se.intelligence.provideHover(
      text,
      frame.language,
      frame.caret,
      filePath,
    );
    this.se.hoverCard.set(card);
  }
}
