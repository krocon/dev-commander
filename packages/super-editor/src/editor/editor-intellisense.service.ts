import {
  BatchTextEdit,
  EditorPosition,
  EditorViewId,
  FrameColorSwatch,
  LanguageId,
  ViewportFrame,
} from '../editor-backend.models';
import type { ActiveColorPickerRequest } from '../editor-color-picker.component';
import { compareEditorPos, findWordBoundsAt } from '../editor-hit-test';
import {
  EditorCodeActionItem,
  EditorCodeLens,
  EditorDocumentLink,
  EditorGitHunk,
  EditorPeekLocation,
  EditorPeekMode,
  EditorTextEdit,
  EditorWorkspaceEditPayload,
} from '../editor-intelligence.models';
import { Injectable } from '@angular/core';
import { SuperEditorHost, normalizeEditPath } from './editor-host.token';

@Injectable()
export class EditorIntellisenseService {
  private se!: SuperEditorHost;

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  async expandSelection(): Promise<boolean> {
    const id = this.se.activeBufferId();
    const frame = this.se.primaryFrame();
    const filePath = this.se.render.activeBuffer()?.path ?? null;
    if (!id || !frame) return false;
    const primary = frame.carets[0] ?? { anchor: frame.caret, head: frame.caret };
    if (!filePath || !this.se.intelligence.provideSelectionRanges) {
      return false;
    }
    try {
      const root = await this.se.intelligence.provideSelectionRanges(filePath, frame.caret);
      if (!root) {
        return false;
      }
      const [curStart, curEnd] =
        compareEditorPos(primary.anchor, primary.head) <= 0
          ? [primary.anchor, primary.head]
          : [primary.head, primary.anchor];
      let node: typeof root | null | undefined = root;
      while (node) {
        const strictlyLarger =
          compareEditorPos(node.start, curStart) <= 0 &&
          compareEditorPos(node.end, curEnd) >= 0 &&
          (compareEditorPos(node.start, curStart) < 0 || compareEditorPos(node.end, curEnd) > 0);
        if (strictlyLarger) {
          this.se.selectionRangeHistory.push({
            bufferId: id,
            anchor: primary.anchor,
            head: primary.head,
          });
          const next = await this.se.backend.setSelection(id, node.start, node.end, 'primary');
          this.se.primaryFrame.set(next);
          return true;
        }
        node = node.parent;
      }
    } catch {
      // Fall back to local word expansion.
    }
    return false;
  }

  async shrinkSelection(): Promise<boolean> {
    const id = this.se.activeBufferId();
    const frame = this.se.primaryFrame();
    if (!id || !frame) return false;
    while (this.se.selectionRangeHistory.length > 0) {
      const prev = this.se.selectionRangeHistory.pop()!;
      if (prev.bufferId !== id) continue;
      const collapsed =
        prev.anchor.line === prev.head.line && prev.anchor.column === prev.head.column;
      const next = collapsed
        ? await this.se.backend.setCaret(id, prev.head, 'primary')
        : await this.se.backend.setSelection(id, prev.anchor, prev.head, 'primary');
      this.se.primaryFrame.set(next);
      return true;
    }
    const next = await this.se.backend.setCaret(id, frame.caret);
    this.se.primaryFrame.set(next);
    return true;
  }

  async reformatActiveBuffer(): Promise<boolean> {
    const id = this.se.activeBufferId();
    if (!id || !this.se.menusTabsSvc.guardWritable()) return false;
    const raw = await this.se.backend.getBufferText(id);
    const lang = this.se.primaryFrame()?.language ?? 'plainText';
    let formatted = raw;
    if (lang === 'json') {
      try {
        formatted = `${JSON.stringify(JSON.parse(raw), null, 2)}\n`;
      } catch {
        formatted = raw
          .split('\n')
          .map((l) => l.replace(/[ \t]+$/g, ''))
          .join('\n');
      }
    } else {
      formatted = raw
        .split('\n')
        .map((l) => l.replace(/[ \t]+$/g, ''))
        .join('\n');
      if (formatted.length > 0 && !formatted.endsWith('\n')) {
        formatted += '\n';
      }
    }
    if (formatted === raw) {
      return false;
    }
    const lineCount = Math.max(1, raw.split('\n').length);
    const lastLineLen = (raw.split('\n')[lineCount - 1] ?? '').length;
    const frame = await this.se.backend.replaceRange(
      id,
      { line: 1, column: 1 },
      { line: lineCount, column: lastLineLen + 1 },
      formatted,
    );
    this.se.primaryFrame.set(frame);
    this.se.buffersSvc.promotePreviewTab(id);
    await this.se.buffersSvc.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async optimizeImportsActiveBuffer(): Promise<boolean> {
    const id = this.se.activeBufferId();
    if (!id || !this.se.menusTabsSvc.guardWritable()) return false;
    const raw = await this.se.backend.getBufferText(id);
    const lines = raw.split('\n');
    const importLines: string[] = [];
    const seen = new Set<string>();
    let firstImportIdx = -1;
    let lastImportIdx = -1;
    for (let i = 0; i < lines.length; i += 1) {
      const trimmed = lines[i].trim();
      if (/^(import\s|use\s)/.test(trimmed) && trimmed.endsWith(';')) {
        if (firstImportIdx < 0) firstImportIdx = i;
        lastImportIdx = i;
        if (!seen.has(lines[i])) {
          seen.add(lines[i]);
          importLines.push(lines[i]);
        }
      } else if (firstImportIdx >= 0 && trimmed.length > 0) {
        break;
      }
    }
    if (importLines.length <= 1 || firstImportIdx < 0) {
      return false;
    }
    const sorted = [...importLines].sort((a, b) => a.localeCompare(b));
    const nextLines = [
      ...lines.slice(0, firstImportIdx),
      ...sorted,
      ...lines.slice(lastImportIdx + 1),
    ];
    const nextText = nextLines.join('\n');
    if (nextText === raw) {
      return false;
    }
    const lastLineLen = (lines[lines.length - 1] ?? '').length;
    const frame = await this.se.backend.replaceRange(
      id,
      { line: 1, column: 1 },
      { line: lines.length, column: lastLineLen + 1 },
      nextText,
    );
    this.se.primaryFrame.set(frame);
    this.se.buffersSvc.promotePreviewTab(id);
    await this.se.buffersSvc.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async encodeXmlHtmlActiveSelection(): Promise<boolean> {
    const id = this.se.activeBufferId();
    if (!id || !this.se.menusTabsSvc.guardWritable()) return false;
    const payload = await this.se.backend.getSelectedText(id);
    const source = payload.text;
    if (!source) return false;
    const encoded = source
      .replace(/&/g, '&amp;')
      .replace(/</g, '&lt;')
      .replace(/>/g, '&gt;')
      .replace(/"/g, '&quot;')
      .replace(/'/g, '&#39;');
    if (encoded === source) return false;
    const frame = await this.se.backend.pasteText(id, encoded, false);
    this.se.primaryFrame.set(frame);
    this.se.buffersSvc.promotePreviewTab(id);
    await this.se.buffersSvc.syncActiveBufferText();
    await this.refreshBufferList();
    return true;
  }

  async surroundActiveSelection(kind: 'try' | 'if' | 'block'): Promise<boolean> {
    const id = this.se.activeBufferId();
    if (!id || !this.se.menusTabsSvc.guardWritable()) return false;
    const payload = await this.se.backend.getSelectedText(id);
    const body = payload.text || '// ...';
    const indented = body
      .split('\n')
      .map((l: string) => `  ${l}`)
      .join('\n');
    const wrapped =
      kind === 'try'
        ? `try {\n${indented}\n} catch (error) {\n  throw error;\n}`
        : kind === 'if'
          ? `if (condition) {\n${indented}\n}`
          : `{\n${indented}\n}`;
    return this.se.searchA11ySvc.insertTextAtCaret(wrapped);
  }

  applyPersistedFileTypeOverrides(overrides: Readonly<Record<string, string>>): void {
    const next: Record<string, LanguageId> = { ...this.se.fileTypeOverrides() };
    for (const [key, value] of Object.entries(overrides)) {
      if (value) {
        next[key] = value as LanguageId;
      }
    }
    this.se.fileTypeOverrides.set(next);
  }

  toggleHunkPeek(event: Event, hunk: EditorGitHunk): void {
    event.stopPropagation();
    const cur = this.se.activeHunkPeek();
    this.se.activeHunkPeek.set(cur && cur.startLine === hunk.startLine ? null : hunk);
  }

  openColorPicker(event: Event, swatch: FrameColorSwatch): void {
    event.stopPropagation();
    const vp = this.se.primaryViewport()?.nativeElement;
    const target = event.currentTarget as HTMLElement | null;
    let anchorLeftPx = this.se.render.imeLeftPx();
    let anchorTopPx = this.se.render.imeTopPx();
    if (vp && target) {
      const vpRect = vp.getBoundingClientRect();
      const tRect = target.getBoundingClientRect();
      anchorLeftPx = Math.max(8, Math.round(tRect.left - vpRect.left));
      anchorTopPx = Math.max(8, Math.round(tRect.top - vpRect.top));
    }
    this.se.activeColorPicker.set({
      lineNumber: swatch.lineNumber,
      startCol: swatch.startCol,
      endCol: swatch.endCol,
      hex: swatch.hex,
      raw: swatch.raw,
      anchorLeftPx,
      anchorTopPx,
    });
  }

  async applyColorPicker(ev: {
    readonly request: ActiveColorPickerRequest;
    readonly value: string;
  }): Promise<void> {
    const id = this.se.activeBufferId();
    if (!id || !this.se.menusTabsSvc.guardWritable()) return;
    const firstCol = this.se.primaryFrame()?.firstCol ?? 0;
    const frame = await this.se.backend.replaceRange(
      id,
      { line: ev.request.lineNumber, column: ev.request.startCol + firstCol + 1 },
      { line: ev.request.lineNumber, column: ev.request.endCol + firstCol + 1 },
      ev.value,
    );
    this.se.primaryFrame.set(frame);
    this.se.activeColorPicker.set(null);
    await this.refreshBufferList();
    await this.se.buffersSvc.syncActiveBufferText();
    this.se.pointerSvc.focusImeInput();
  }

  closeColorPicker(): void {
    this.se.activeColorPicker.set(null);
    this.se.pointerSvc.focusImeInput();
  }

  closeClipboardHistory(): void {
    this.se.clipboardHistoryOpen.set(false);
    this.se.pointerSvc.focusImeInput();
  }

  async toggleCodeActions(): Promise<void> {
    if (this.se.codeActionsOpen()) {
      this.se.codeActionsOpen.set(false);
      return;
    }
    const frame = this.se.primaryFrame();
    if (!frame) return;
    const text = await this.se.imeInputSvc.ensureIntelligenceText();
    const filePath =
      this.se.render.activeBuffer()?.path ?? this.se.render.activeBuffer()?.title ?? undefined;
    const actions = await this.se.intelligence.provideCodeActions(
      text,
      frame.language,
      frame.caret,
      filePath,
    );
    const spellActions: EditorCodeActionItem[] = [];
    if (this.se.spellcheckEnabled()) {
      const issue = this.se
        .activeSpellIssues()
        .find(
          (s) =>
            s.lineNumber === frame.caret.line &&
            frame.caret.column >= s.startCol &&
            frame.caret.column <= s.endCol,
        );
      if (issue) {
        for (const sug of issue.suggestions.slice(0, 4)) {
          spellActions.push({
            id: `spell.replace:${issue.word}:${sug}`,
            title: `Spelling: Replace "${issue.word}" with "${sug}"`,
            category: 'quickfix',
            replacement: {
              start: { line: issue.lineNumber, column: issue.startCol },
              end: { line: issue.lineNumber, column: issue.endCol },
              text: sug,
            },
          });
        }
        spellActions.push({
          id: `spell.add-word:${issue.word}`,
          title: `Spelling: Add "${issue.word}" to dictionary`,
          category: 'quickfix',
        });
        spellActions.push({
          id: `spell.ignore-word:${issue.word}`,
          title: `Spelling: Ignore "${issue.word}" in this buffer`,
          category: 'quickfix',
        });
      }
    }
    const merged = [...spellActions, ...actions];
    this.se.activeCodeActions.set(merged);
    this.se.codeActionsOpen.set(merged.length > 0);
  }

  async applyCodeAction(action: EditorCodeActionItem): Promise<void> {
    this.se.codeActionsOpen.set(false);
    const id = this.se.activeBufferId();
    const frame = this.se.primaryFrame();
    if (!id || !frame) return;

    if (action.workspaceEdit) {
      if (!this.se.menusTabsSvc.guardWritable()) return;
      await this.applyWorkspaceEditPayload(id, action.workspaceEdit);
      return;
    }

    if (action.replacement) {
      if (!this.se.menusTabsSvc.guardWritable()) return;
      let nextFrame = await this.se.backend.replaceRange(
        id,
        action.replacement.start,
        action.replacement.end,
        action.replacement.text,
      );
      if (action.id === 'source.create-jsdoc') {
        const firstLineIndent = /^[\t ]*/.exec(action.replacement.text)?.[0] ?? '';
        nextFrame = await this.se.backend.setCaret(id, {
          line: action.replacement.start.line + 1,
          column: firstLineIndent.length + 4,
        });
      }
      this.se.primaryFrame.set(nextFrame);
      this.se.buffersSvc.promotePreviewTab(id);
      await this.refreshBufferList();
      await this.se.buffersSvc.syncActiveBufferText();
      if (action.id === 'source.create-jsdoc') {
        this.se.pointerSvc.focusImeInput();
      }
      return;
    }

    if (action.id.startsWith('spell.add-word:')) {
      const word = action.id.slice('spell.add-word:'.length);
      if (this.se.backend.addSpellWord) {
        await this.se.backend.addSpellWord(word);
      }
      this.se.activeSpellIssues.update((list) =>
        list.filter((i) => i.word.toLowerCase() !== word.toLowerCase()),
      );
      this.se.searchA11ySvc.announcePolite(`Added ${word} to dictionary`);
      return;
    }

    if (action.id.startsWith('spell.ignore-word:')) {
      const word = action.id.slice('spell.ignore-word:'.length);
      if (this.se.backend.ignoreSpellWord) {
        await this.se.backend.ignoreSpellWord(id, word);
      }
      this.se.activeSpellIssues.update((list) =>
        list.filter((i) => i.word.toLowerCase() !== word.toLowerCase()),
      );
      this.se.searchA11ySvc.announcePolite(`Ignored ${word} in current buffer`);
      return;
    }

    if (action.id === 'refactor.rename') {
      this.openInlineRename();
      return;
    }

    if (action.id === 'refactor.extract-const') {
      if (!this.se.menusTabsSvc.guardWritable()) return;
      await this.extractSelectionToConstant(id, frame);
      return;
    }

    if (action.id === 'source.organize-imports') {
      if (!this.se.menusTabsSvc.guardWritable()) return;
      await this.optimizeImportsActiveBuffer();
      return;
    }

    if (action.id === 'source.format') {
      if (!this.se.menusTabsSvc.guardWritable()) return;
      const filePath =
        this.se.render.activeBuffer()?.path ?? this.se.render.activeBuffer()?.title ?? '';
      const fullText = await this.se.imeInputSvc.ensureIntelligenceText();
      const lspEdits = this.se.intelligence.provideFormatEdits
        ? await this.se.intelligence.provideFormatEdits(fullText, filePath, frame.language)
        : [];
      if (lspEdits.length > 0) {
        await this.applyTextEditsToActiveBuffer(id, lspEdits);
      } else {
        await this.reformatActiveBuffer();
      }
      return;
    }

    if (action.id === 'ai.explain-or-fix') {
      const sel = await this.se.backend.getSelectedText(id);
      const fullText = await this.se.imeInputSvc.ensureIntelligenceText();
      const fallbackLine = fullText.split('\n')[frame.caret.line - 1] ?? '';
      this.se.aiCodeActionRequested.emit({
        filePath:
          this.se.render.activeBuffer()?.path ?? this.se.render.activeBuffer()?.title ?? 'untitled',
        line: frame.caret.line,
        selectedText: sel.text.trim() || fallbackLine.trim(),
        language: frame.language,
      });
    }
  }

  async openPeekDefinition(
    mode: EditorPeekMode = 'definition',
    atPos?: EditorPosition,
  ): Promise<void> {
    const frame = this.se.primaryFrame();
    const buf = this.se.render.activeBuffer();
    if (!frame || !buf) return;
    const pos = atPos ?? frame.caret;
    if (atPos) {
      this.se.hoverCard.set(null);
    }
    const text = await this.se.imeInputSvc.ensureIntelligenceText();
    const locs = await this.se.intelligence.providePeekLocations(
      text,
      buf.path ?? buf.title,
      pos,
      mode,
    );
    const title =
      mode === 'declaration'
        ? 'Peek Declaration'
        : mode === 'typeDefinition'
          ? 'Peek Type Definition'
          : mode === 'implementation'
            ? 'Peek Implementations'
            : mode === 'references'
              ? 'Peek References'
              : 'Peek Definition / References';
    this.se.peekTitle.set(title);
    this.se.peekAnchorLine.set(pos.line);
    this.se.peekLocations.set(locs);
  }

  async goToDefinition(
    mode: EditorPeekMode = 'definition',
    atPos?: EditorPosition,
  ): Promise<boolean> {
    const frame = this.se.primaryFrame();
    const buf = this.se.render.activeBuffer();
    if (!frame || !buf) return false;
    const pos = atPos ?? frame.caret;
    this.se.hoverCard.set(null);
    const activePath = buf.path ?? buf.title;
    const text = await this.se.imeInputSvc.ensureIntelligenceText();
    const rawLocs = await this.se.intelligence.providePeekLocations(text, activePath, pos, mode);

    const seen = new Set<string>();
    const locs: EditorPeekLocation[] = [];
    for (const loc of rawLocs) {
      const key = `${normalizeEditPath(loc.filePath)}:${loc.line}:${loc.column}`;
      if (!seen.has(key)) {
        seen.add(key);
        locs.push(loc);
      }
    }
    if (locs.length === 0) {
      this.se.peekLocations.set([]);
      this.se.peekAnchorLine.set(null);
      return false;
    }

    const activeNorm = normalizeEditPath(activePath);
    const nonSelf = locs.filter(
      (loc) =>
        normalizeEditPath(loc.filePath) !== activeNorm ||
        loc.line !== pos.line ||
        Math.abs(loc.column - pos.column) > 1,
    );
    const directTarget = locs.length === 1 ? locs[0] : nonSelf.length === 1 ? nonSelf[0] : null;
    if (directTarget) {
      this.onPeekOpenLocation(directTarget);
      return true;
    }

    const title =
      mode === 'declaration'
        ? 'Declarations'
        : mode === 'typeDefinition'
          ? 'Type Definitions'
          : mode === 'implementation'
            ? 'Implementations'
            : 'Definitions';
    this.se.peekTitle.set(title);
    this.se.peekAnchorLine.set(pos.line);
    this.se.peekLocations.set(locs);
    return true;
  }

  onPeekOpenLocation(loc: EditorPeekLocation): void {
    this.se.peekLocations.set([]);
    this.se.peekAnchorLine.set(null);
    const active = this.se.render.activeBuffer();
    const activePath = (active?.path ?? active?.title ?? '').replace(/\\/g, '/');
    const targetPath = (loc.filePath ?? '').replace(/\\/g, '/');
    if (targetPath && targetPath !== activePath) {
      void this.se.buffersSvc.openFileAt(loc.filePath, loc.line, loc.column);
    } else {
      void this.se.buffersSvc.goToPosition(loc.line, loc.column);
    }
  }

  onCodeLensClick(lens: EditorCodeLens): void {
    if (lens.commandId === 'editor.peekReferences') {
      void this.se.buffersSvc
        .goToPosition(lens.lineNumber, 1)
        .then(() => this.openPeekDefinition());
    } else {
      this.se.codeLensActivated.emit(lens);
    }
  }

  openInlineRename(): void {
    const frame = this.se.primaryFrame();
    if (!frame) return;
    const frameLineAt = (lineNumber: number): string | undefined =>
      frame.firstCol === 0 ? frame.lines.find((l) => l.lineNumber === lineNumber)?.text : undefined;
    if (frameLineAt(frame.caret.line) !== undefined) {
      this.openInlineRenameWithLines(frame, (lineNumber) => frameLineAt(lineNumber) ?? '');
      return;
    }
    // The frame does not show the caret line (horizontal scroll, caret outside the viewport).
    // Rename is a discrete command, so the document is read on demand; `commitInlineRename`
    // reuses that read for the same revision.
    const bufferId = this.se.activeBufferId();
    void this.se.imeInputSvc
      .ensureIntelligenceText()
      .then((text) => {
        const caretNow = this.se.primaryFrame()?.caret;
        if (
          this.se.destroyed ||
          this.se.activeBufferId() !== bufferId ||
          caretNow?.line !== frame.caret.line ||
          caretNow.column !== frame.caret.column
        ) {
          return;
        }
        const lines = text.split('\n');
        this.openInlineRenameWithLines(frame, (lineNumber) => lines[lineNumber - 1] ?? '');
      })
      .catch(() => undefined);
  }

  private openInlineRenameWithLines(
    frame: ViewportFrame,
    lineAt: (lineNumber: number) => string,
  ): void {
    const sliceScalars = (text: string, startCol1: number, endCol1: number): string => {
      const scalars = Array.from(text);
      const startIdx = Math.max(0, Math.min(startCol1 - 1, scalars.length));
      const endIdx = Math.max(startIdx, Math.min(endCol1 - 1, scalars.length));
      return scalars.slice(startIdx, endIdx).join('');
    };

    const caretLine = lineAt(frame.caret.line);
    const bounds = findWordBoundsAt(caretLine, frame.caret.column);
    const fallbackWord = sliceScalars(caretLine, bounds.startCol, bounds.endCol).trim();
    const filePath = this.se.render.activeBuffer()?.path ?? null;

    if (filePath && this.se.intelligence.prepareRename) {
      void this.se.intelligence
        .prepareRename(filePath, frame.caret)
        .then((prepared) => {
          if (this.se.destroyed) return;
          if (!prepared) {
            this.se.menusTabsSvc.showEditorHint(
              'Symbol cannot be renamed at the current cursor position.',
            );
            return;
          }
          let initialName = prepared.placeholder?.trim() ?? '';
          if (
            !initialName &&
            prepared.range &&
            prepared.range.start.line > 0 &&
            prepared.range.start.line === prepared.range.end.line &&
            prepared.range.end.column > prepared.range.start.column
          ) {
            const rangeLine = lineAt(prepared.range.start.line);
            initialName = sliceScalars(
              rangeLine,
              prepared.range.start.column,
              prepared.range.end.column,
            ).trim();
          }
          if (!initialName && prepared.defaultBehavior) {
            initialName = fallbackWord;
          }
          if (!initialName) {
            this.se.menusTabsSvc.showEditorHint(
              'Symbol cannot be renamed at the current cursor position.',
            );
            return;
          }
          this.se.inlineRenameOriginal = initialName;
          this.se.inlineRenameDraft.set(initialName);
          this.se.inlineRenameOpen.set(true);
        })
        .catch(() => {
          if (!this.se.destroyed && fallbackWord) {
            this.se.inlineRenameOriginal = fallbackWord;
            this.se.inlineRenameDraft.set(fallbackWord);
            this.se.inlineRenameOpen.set(true);
          }
        });
      return;
    }

    if (!fallbackWord) return;
    this.se.inlineRenameOriginal = fallbackWord;
    this.se.inlineRenameDraft.set(fallbackWord);
    this.se.inlineRenameOpen.set(true);
  }

  onInlineRenameInput(event: Event): void {
    this.se.inlineRenameDraft.set((event.target as HTMLInputElement).value);
  }

  async commitInlineRename(event?: Event): Promise<void> {
    event?.preventDefault();
    const id = this.se.activeBufferId();
    const frame = this.se.primaryFrame();
    const nextName = this.se.inlineRenameDraft().trim();
    this.se.inlineRenameOpen.set(false);
    if (
      !id ||
      !frame ||
      !nextName ||
      nextName === this.se.inlineRenameOriginal ||
      !this.se.menusTabsSvc.guardWritable()
    ) {
      this.se.pointerSvc.focusImeInput();
      return;
    }

    const filePath =
      this.se.render.activeBuffer()?.path ?? this.se.render.activeBuffer()?.title ?? '';
    if (this.se.intelligence.provideRenameEdit && filePath) {
      const fullText = await this.se.imeInputSvc.ensureIntelligenceText();
      const wsEdit = await this.se.intelligence.provideRenameEdit(
        fullText,
        filePath,
        frame.language,
        frame.caret,
        nextName,
      );
      if (
        wsEdit &&
        (Object.keys(wsEdit.changes).length > 0 || (wsEdit.resourceOperations?.length ?? 0) > 0)
      ) {
        await this.applyWorkspaceEditPayload(id, wsEdit);
        this.se.pointerSvc.focusImeInput();
        return;
      }
    }

    const res = await this.se.backend.replaceAll(id, this.se.inlineRenameOriginal, nextName, {
      caseSensitive: true,
      wholeWord: true,
      regex: false,
    });
    this.se.primaryFrame.set(res.frame);
    this.se.buffersSvc.promotePreviewTab(id);
    await this.refreshBufferList();
    await this.se.buffersSvc.syncActiveBufferText();
    this.se.pointerSvc.focusImeInput();
  }

  async applyTextEditsToActiveBuffer(
    bufferId: string,
    edits: readonly EditorTextEdit[],
  ): Promise<void> {
    if (edits.length === 0) return;
    const sorted = [...edits].sort((a, b) => {
      if (b.start.line !== a.start.line) return b.start.line - a.start.line;
      if (b.start.column !== a.start.column) return b.start.column - a.start.column;
      if (b.end.line !== a.end.line) return b.end.line - a.end.line;
      return b.end.column - a.end.column;
    });
    let latestFrame = this.se.primaryFrame();
    for (const edit of sorted) {
      latestFrame = await this.se.backend.replaceRange(
        bufferId,
        edit.start,
        edit.end,
        edit.newText,
      );
    }
    if (latestFrame) {
      this.se.primaryFrame.set(latestFrame);
    }
    this.se.buffersSvc.promotePreviewTab(bufferId);
    await this.refreshBufferList();
    await this.se.buffersSvc.syncActiveBufferText();
  }

  async applyWorkspaceEditPayload(
    activeBufferId: string,
    payload: EditorWorkspaceEditPayload,
  ): Promise<void> {
    const activePath = normalizeEditPath(
      this.se.render.activeBuffer()?.path ?? this.se.render.activeBuffer()?.title ?? '',
    );
    const localEdits: EditorTextEdit[] = [];
    const remoteChanges: Record<string, readonly EditorTextEdit[]> = {};

    for (const [rawPath, edits] of Object.entries(payload.changes)) {
      if (edits.length === 0) continue;
      if (activePath && normalizeEditPath(rawPath) === activePath) {
        localEdits.push(...edits);
      } else {
        remoteChanges[rawPath] = edits;
      }
    }

    const hasResourceOps = (payload.resourceOperations?.length ?? 0) > 0;
    if (hasResourceOps) {
      this.se.workspaceEditRequested.emit(payload);
      return;
    }
    if (localEdits.length > 0) {
      await this.applyTextEditsToActiveBuffer(activeBufferId, localEdits);
    }
    if (Object.keys(remoteChanges).length > 0) {
      this.se.workspaceEditRequested.emit({ changes: remoteChanges, label: payload.label });
    }
  }

  async extractSelectionToConstant(bufferId: string, frame: ViewportFrame): Promise<void> {
    const fullText = await this.se.imeInputSvc.ensureIntelligenceText(true);
    const lines = fullText.split('\n');
    const primaryCaret = frame.carets[0];
    const hasRange =
      primaryCaret &&
      (primaryCaret.anchor.line !== primaryCaret.head.line ||
        primaryCaret.anchor.column !== primaryCaret.head.column);
    const isRust = frame.language === 'rust';
    const declKeyword = isRust ? 'let' : 'const';
    const varName = 'extractedValue';

    if (hasRange && primaryCaret) {
      const [start, end] =
        compareEditorPos(primaryCaret.anchor, primaryCaret.head) <= 0
          ? [primaryCaret.anchor, primaryCaret.head]
          : [primaryCaret.head, primaryCaret.anchor];
      const sel = await this.se.backend.getSelectedText(bufferId);
      const expr = sel.text.trim();
      if (!expr) return;
      const lineText = lines[start.line - 1] ?? '';
      const indent = /^(\s*)/.exec(lineText)?.[1] ?? '';
      await this.applyTextEditsToActiveBuffer(bufferId, [
        { start, end, newText: varName },
        {
          start: { line: start.line, column: 1 },
          end: { line: start.line, column: 1 },
          newText: `${indent}${declKeyword} ${varName} = ${expr};\n`,
        },
      ]);
      return;
    }

    const lineIdx = Math.max(0, Math.min(lines.length - 1, frame.caret.line - 1));
    const curLine = lines[lineIdx] ?? '';
    const indent = /^(\s*)/.exec(curLine)?.[1] ?? '';
    const trimmed = curLine.trim();
    if (!trimmed) return;
    const rhsMatch = /^(?:return\s+)(.+?);?$/.exec(trimmed);
    const expr = rhsMatch ? rhsMatch[1].trim() : trimmed.replace(/;$/, '');
    const replacement = rhsMatch
      ? `${indent}${declKeyword} ${varName} = ${expr};\n${indent}return ${varName};`
      : `${indent}${declKeyword} ${varName} = ${expr};`;
    await this.applyTextEditsToActiveBuffer(bufferId, [
      {
        start: { line: lineIdx + 1, column: 1 },
        end: { line: lineIdx + 1, column: curLine.length + 1 },
        newText: replacement,
      },
    ]);
  }

  scheduleCaretIntelligenceRefresh(filePath: string, pos: EditorPosition): void {
    if (
      !this.se.intelligence.provideDocumentHighlights &&
      !this.se.intelligence.provideLinkedEditingRanges
    ) {
      return;
    }
    if (this.se.caretIntelligenceTimer !== null) {
      clearTimeout(this.se.caretIntelligenceTimer);
    }
    const seq = ++this.se.caretIntelligenceSeq;
    this.se.caretIntelligenceTimer = setTimeout(() => {
      this.se.caretIntelligenceTimer = null;
      if (this.se.destroyed || seq !== this.se.caretIntelligenceSeq) return;
      if (this.se.intelligence.provideDocumentHighlights) {
        void this.se.intelligence
          .provideDocumentHighlights(filePath, pos)
          .then((items) => {
            if (!this.se.destroyed && seq === this.se.caretIntelligenceSeq) {
              this.se.documentHighlights.set(items);
            }
          })
          .catch(() => undefined);
      }
      if (this.se.intelligence.provideLinkedEditingRanges) {
        void this.se.intelligence
          .provideLinkedEditingRanges(filePath, pos)
          .then((res) => {
            if (!this.se.destroyed && seq === this.se.caretIntelligenceSeq) {
              this.se.linkedEditingRanges.set(res && res.ranges.length >= 2 ? res.ranges : []);
            }
          })
          .catch(() => undefined);
      }
    }, 240);
  }

  findDocumentLinkAt(pos: EditorPosition): EditorDocumentLink | null {
    for (const link of this.se.documentLinks()) {
      const afterStart =
        pos.line > link.start.line ||
        (pos.line === link.start.line && pos.column >= link.start.column);
      const beforeEnd =
        pos.line < link.end.line || (pos.line === link.end.line && pos.column <= link.end.column);
      if (afterStart && beforeEnd) {
        return link;
      }
    }
    return null;
  }

  async tryApplyLinkedEdit(
    bufferId: string,
    op: 'insert' | 'deleteBackward' | 'deleteForward',
    insertText: string,
    viewId: EditorViewId,
  ): Promise<boolean> {
    const ranges = this.se.linkedEditingRanges();
    if (ranges.length < 2 || !this.se.backend.applyBatchEdits) {
      return false;
    }
    if (op === 'insert' && (!insertText || /[\r\n\s]/.test(insertText))) {
      return false;
    }
    const frame = this.se.primaryFrame();
    const caret = frame?.carets[0];
    if (!frame || !caret || frame.carets.length !== 1) {
      return false;
    }
    const [selStart, selEnd] =
      compareEditorPos(caret.anchor, caret.head) <= 0
        ? [caret.anchor, caret.head]
        : [caret.head, caret.anchor];
    if (selStart.line !== selEnd.line) {
      return false;
    }
    const primaryIdx = ranges.findIndex(
      (r) =>
        r.start.line === r.end.line &&
        r.start.line === selStart.line &&
        selStart.column >= r.start.column &&
        selEnd.column <= r.end.column,
    );
    if (primaryIdx < 0) {
      return false;
    }
    const primary = ranges[primaryIdx]!;
    const relStart = selStart.column - primary.start.column;
    const relEnd = selEnd.column - primary.start.column;
    const primaryLen = primary.end.column - primary.start.column;

    let editRelStart = relStart;
    let editRelEnd = relEnd;
    let replacement = insertText;
    if (op === 'deleteBackward') {
      if (relStart === relEnd) {
        if (relStart <= 0) return false;
        editRelStart = relStart - 1;
        editRelEnd = relStart;
      }
      replacement = '';
    } else if (op === 'deleteForward') {
      if (relStart === relEnd) {
        if (relStart >= primaryLen) return false;
        editRelStart = relStart;
        editRelEnd = relStart + 1;
      }
      replacement = '';
    }

    const insertedCpLen = Array.from(replacement).length;
    const delta = insertedCpLen - (editRelEnd - editRelStart);
    const edits: BatchTextEdit[] = [];
    for (const r of ranges) {
      if (r.start.line !== r.end.line) return false;
      const rLen = r.end.column - r.start.column;
      if (editRelEnd > rLen) return false;
      edits.push({
        start: { line: r.start.line, column: r.start.column + editRelStart },
        end: { line: r.start.line, column: r.start.column + editRelEnd },
        newText: replacement,
      });
    }

    const updatedFrame = await this.se.backend.applyBatchEdits(bufferId, edits, primaryIdx, viewId);
    let sameLineShift = 0;
    const nextRanges = ranges.map((r) => {
      const priorShift = r.start.line === primary.start.line ? sameLineShift : 0;
      const shiftedStart = { line: r.start.line, column: r.start.column + priorShift };
      const shiftedEnd = {
        line: r.end.line,
        column: Math.max(shiftedStart.column, r.end.column + priorShift + delta),
      };
      if (r.start.line === primary.start.line) {
        sameLineShift += delta;
      }
      return { start: shiftedStart, end: shiftedEnd };
    });
    const nextPrimary = nextRanges[primaryIdx]!;
    const nextCaret: EditorPosition = {
      line: nextPrimary.start.line,
      column: nextPrimary.start.column + editRelStart + insertedCpLen,
    };
    const positioned = await this.se.backend.setCaret(bufferId, nextCaret, viewId);
    this.se.linkedEditingRanges.set(nextRanges);
    this.se.viewportSyncSvc.applyMutatedFrame('primary', bufferId, positioned ?? updatedFrame);
    await this.se.buffersSvc.syncActiveBufferText();
    return true;
  }

  async refreshBufferList(): Promise<void> {
    this.se.buffers.set(await this.se.backend.listBuffers());
  }
}
