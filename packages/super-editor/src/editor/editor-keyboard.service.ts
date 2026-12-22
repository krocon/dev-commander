import {
  EditorPosition,
  EditorViewId,
  MoveDirection,
  MoveGranularity,
  VimHostAction,
  VimKeyInput,
} from '../editor-backend.models';
import { expandPostfixClient, findMatchingBracketInLines } from '../editor-hit-test';
import { buildEmmetCompletionItems } from '../emmet-completion.helper';
import { editActiveTabstopMirrored, isPositionInRange } from '../snippet-session.helper';
import { Injectable } from '@angular/core';
import { IS_JSDOM, IS_MAC, SuperEditorHost } from './editor-host.token';

@Injectable()
export class EditorKeyboardService {
  private se!: SuperEditorHost;

  attach(host: SuperEditorHost): void {
    this.se = host;
  }

  onEditorKeydown(event: KeyboardEvent, pane: EditorViewId = 'primary'): void {
    this.se.imeInputSvc.onKeydownStart(event);
    const id = this.se.pointerSvc.bufferIdForPane(pane);
    const frame = this.se.pointerSvc.frameForPane(pane);
    if (!id || !frame || this.se.isComposing() || event.isComposing || event.keyCode === 229)
      return;
    const viewId = this.se.pointerSvc.viewIdForPane(pane);

    // Platform-accurate primary modifier: never hijack macOS Ctrl+A / Ctrl+D / Option+Z.
    const mod = IS_MAC
      ? event.metaKey && !event.ctrlKey
      : IS_JSDOM
        ? (event.metaKey || event.ctrlKey) && !(event.metaKey && event.ctrlKey)
        : event.ctrlKey && !event.metaKey;
    const wordMod = IS_MAC ? event.altKey && !event.metaKey : event.ctrlKey && !event.altKey;
    const lineEndMod = IS_MAC ? event.metaKey && !event.ctrlKey : false;
    const key = event.key;
    const lower = key.toLowerCase();

    // Completion popup keyboard navigation (primary pane)
    if (pane === 'primary' && this.se.completionOpen() && this.se.completionItems().length > 0) {
      const len = this.se.completionItems().length;
      if (key === 'ArrowDown') {
        event.preventDefault();
        this.se.completionIndex.update((i) => (i + 1) % len);
        return;
      }
      if (key === 'ArrowUp') {
        event.preventDefault();
        this.se.completionIndex.update((i) => (i - 1 + len) % len);
        return;
      }
      if (key === 'PageDown') {
        event.preventDefault();
        this.se.completionIndex.update((i) => Math.min(len - 1, i + 8));
        return;
      }
      if (key === 'PageUp') {
        event.preventDefault();
        this.se.completionIndex.update((i) => Math.max(0, i - 8));
        return;
      }
      if (key === 'Home') {
        event.preventDefault();
        this.se.completionIndex.set(0);
        return;
      }
      if (key === 'End') {
        event.preventDefault();
        this.se.completionIndex.set(len - 1);
        return;
      }
      if ((event.ctrlKey && lower === 'q') || key === 'F1') {
        event.preventDefault();
        this.se.aiInlineSvc.toggleCompletionDocs();
        return;
      }
      if (key === 'Enter' && !mod && !event.shiftKey && !event.altKey) {
        event.preventDefault();
        this.se.imeInputSvc.expectKeyEcho('lineBreak');
        const chosen = this.se.completionItems()[this.se.completionIndex()];
        if (chosen) void this.se.completionSvc.acceptCompletion(chosen, 'insert');
        return;
      }
      if (key === 'Tab') {
        event.preventDefault();
        this.se.imeInputSvc.expectKeyEcho('tab');
        const chosen = this.se.completionItems()[this.se.completionIndex()];
        if (chosen) void this.se.completionSvc.acceptCompletion(chosen, this.se.tabAcceptMode());
        return;
      }
      if (
        key === 'Escape' &&
        !event.shiftKey &&
        !event.ctrlKey &&
        !event.altKey &&
        !event.metaKey
      ) {
        event.preventDefault();
        this.se.aiInlineSvc.closeCompletionPopup();
        return;
      }
      if (key === 'ArrowLeft' || key === 'ArrowRight') {
        this.se.aiInlineSvc.closeCompletionPopup();
      }
    }

    // Snippet choice popup & active snippet tabstop navigation (Priority 2 & 3)
    if (pane === 'primary' && this.se.activeSnippetSession() && !this.se.completionOpen()) {
      const choices = this.se.render.activeSnippetChoices();
      if (choices.length > 0) {
        if (key === 'ArrowDown') {
          event.preventDefault();
          this.se.snippetChoiceIndex.update((i) => (i + 1) % choices.length);
          return;
        }
        if (key === 'ArrowUp') {
          event.preventDefault();
          this.se.snippetChoiceIndex.update((i) => (i - 1 + choices.length) % choices.length);
          return;
        }
        if (key === 'Enter') {
          event.preventDefault();
          this.se.imeInputSvc.expectKeyEcho('lineBreak');
          const chosen = choices[this.se.snippetChoiceIndex()] ?? choices[0];
          if (chosen !== undefined) {
            void this.se.viewportSyncSvc.enqueueEdit(() =>
              this.se.completionSvc.acceptSnippetChoice(chosen),
            );
          }
          return;
        }
      }
      if (key === 'Tab') {
        event.preventDefault();
        this.se.imeInputSvc.expectKeyEcho('tab');
        void this.se.viewportSyncSvc.enqueueEdit(async () => {
          await this.se.completionSvc.advanceSnippetTabstop(event.shiftKey ? -1 : 1);
        });
        return;
      }
      if (
        key === 'Escape' &&
        !event.shiftKey &&
        !event.ctrlKey &&
        !event.altKey &&
        !event.metaKey
      ) {
        event.preventDefault();
        this.se.completionSvc.dismissSnippetSession();
        return;
      }
    }

    // Accessibility shortcuts inside editor (Ctrl+Shift+M Tab Focus, Alt+F1 Help, Alt+F5 Diff Nav, Read Line/Diag)
    if (event.ctrlKey && event.shiftKey && !event.altKey && !event.metaKey && lower === 'm') {
      event.preventDefault();
      this.se.searchA11ySvc.toggleTabFocusMode();
      return;
    }
    if (event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey && key === 'F1') {
      event.preventDefault();
      this.se.searchA11ySvc.openAccessibilityHelp();
      return;
    }
    if (event.altKey && !event.ctrlKey && !event.metaKey && key === 'F5') {
      event.preventDefault();
      void this.se.searchA11ySvc.navigateAccessibleDiff(event.shiftKey ? -1 : 1);
      return;
    }
    if (event.altKey && event.shiftKey && !event.ctrlKey && !event.metaKey && lower === 'l') {
      event.preventDefault();
      this.se.searchA11ySvc.readCurrentLineAloud();
      return;
    }
    if (event.altKey && event.shiftKey && !event.ctrlKey && !event.metaKey && lower === 'd') {
      event.preventDefault();
      this.se.searchA11ySvc.readCurrentLineDiagnosticsAloud();
      return;
    }

    // Vim Modal Layer (runs after Completion & Snippet popups, before standard editor bindings)
    if (
      this.se.vimEnabled() &&
      this.se.backend.handleVimKey &&
      !this.se.imeInputSvc.isVimPassthroughEvent(event) &&
      key !== 'Shift' &&
      key !== 'Control' &&
      key !== 'Alt' &&
      key !== 'Meta'
    ) {
      if (key === 'Tab' && this.se.tabFocusMode()) {
        // Never trap Tab when Tab Moves Focus mode is enabled!
        return;
      }
      event.preventDefault();
      this.se.imeInputSvc.expectKeyEcho('any');
      const vimInput: VimKeyInput = {
        key,
        ctrl: event.ctrlKey,
        alt: event.altKey,
        shift: event.shiftKey,
        meta: event.metaKey,
      };
      let pendingHostAction: VimHostAction | null = null;
      void this.se.viewportSyncSvc
        .enqueueEdit(async () => {
          const st = this.se.vimStatus();
          const wantsSystemClipboard =
            ((st.activeRegister === '+' || st.activeRegister === '*') &&
              (key === 'p' || key === 'P') &&
              !event.ctrlKey &&
              !event.altKey &&
              !event.metaKey) ||
            (st.mode === 'insert' &&
              (key === '+' || key === '*') &&
              st.pendingKeys.includes('C-r'));
          let clipboardText: string | undefined;
          if (wantsSystemClipboard) {
            try {
              const clip = await this.se.clipboard.readText();
              if (clip.text) {
                clipboardText = clip.text;
              }
            } catch {
              clipboardText = undefined;
            }
          }
          const effectiveInput: VimKeyInput =
            clipboardText !== undefined ? { ...vimInput, clipboardText } : vimInput;
          let res = await this.se.backend.handleVimKey!(id, effectiveInput, viewId);
          if (!res.status.enabled && this.se.vimEnabled() && this.se.backend.setVimEnabled) {
            await this.se.backend.setVimEnabled(id, true);
            res = await this.se.backend.handleVimKey!(id, effectiveInput, viewId);
          }
          const prevMode = this.se.vimStatus().mode;
          this.se.vimStatus.set(res.status);
          this.se.vimStatusChange.emit(res.status);
          if (res.status.mode !== prevMode) {
            this.se.searchA11ySvc.announcePolite(`Vim mode: ${this.se.render.vimModeBadgeLabel()}`);
          }
          this.se.viewportSyncSvc.applyMutatedFrame(pane, id, res.frame);
          this.se.viewportSyncSvc.ensureCaretVisible(
            res.frame.caret.line,
            res.frame.caret.column,
            pane,
          );
          if (res.clipboardWrite) {
            await this.se.clipboard.copyText(res.clipboardWrite, res.clipboardWrite.endsWith('\n'));
          }
          if (res.hostAction) {
            pendingHostAction = res.hostAction;
          }
        })
        .then(() => {
          if (pendingHostAction) {
            void this.se.imeInputSvc.handleVimHostAction(id, pendingHostAction);
          }
        });
      return;
    }

    // IntelliSense, Smart Completion, Complete Statement, Hippie Expand, Quick Fix, Peek, Rename
    const isHippieShortcut =
      event.altKey &&
      !event.ctrlKey &&
      !event.metaKey &&
      (key === '/' || key === '?' || event.code === 'Slash');
    if (isHippieShortcut) {
      event.preventDefault();
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        await this.se.completionSvc.triggerHippieCompletion(event.shiftKey ? -1 : 1);
      });
      return;
    }
    if (
      key !== 'Shift' &&
      key !== 'Alt' &&
      key !== 'Control' &&
      key !== 'Meta' &&
      this.se.activeHippieSession() !== null
    ) {
      this.se.aiInlineSvc.resetHippieSession();
    }
    if (event.ctrlKey && event.shiftKey && !event.altKey && !event.metaKey && key === ' ') {
      event.preventDefault();
      void this.se.completionSvc.triggerSmartCompletions();
      return;
    }
    if (mod && event.shiftKey && !event.altKey && key === 'Enter') {
      event.preventDefault();
      this.se.imeInputSvc.expectKeyEcho('lineBreak');
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        await this.se.completionSvc.completeCurrentStatement();
      });
      return;
    }
    if (event.ctrlKey && !event.shiftKey && key === ' ') {
      event.preventDefault();
      const secondInvocation = this.se.completionOpen() && !this.se.completionSmartMode();
      void this.se.completionSvc.triggerCompletions({ triggerKind: 1, secondInvocation });
      return;
    }
    if ((mod && key === '.') || (event.altKey && key === 'Enter')) {
      event.preventDefault();
      void this.se.intellisenseSvc.toggleCodeActions();
      return;
    }
    if (event.altKey && event.shiftKey && key === 'F12') {
      event.preventDefault();
      void this.se.intellisenseSvc.openPeekDefinition();
      return;
    }
    if (key === 'F12' && !event.altKey && !event.shiftKey && !event.ctrlKey && !event.metaKey) {
      event.preventDefault();
      void this.se.intellisenseSvc.goToDefinition('definition');
      return;
    }
    if (mod && !event.shiftKey && !event.altKey && lower === 'b' && !this.se.keyboardDispatcher) {
      event.preventDefault();
      void this.se.intellisenseSvc.goToDefinition('declaration');
      return;
    }
    if (key === 'F2') {
      event.preventDefault();
      this.se.intellisenseSvc.openInlineRename();
      return;
    }
    if (mod && event.shiftKey && lower === 't') {
      event.preventDefault();
      void this.se.buffersSvc.reopenClosedTab();
      return;
    }

    // Clipboard & Clipboard History:
    // Let native browser/WKWebView `(paste)` fire on Cmd/Ctrl+V so real OS clipboard data
    // arrives without `navigator.clipboard.readText()` permission errors.
    if (mod && lower === 'c' && !event.shiftKey) {
      event.preventDefault();
      void this.se.pointerSvc.copySelection(pane);
      return;
    }
    if (mod && lower === 'x' && !event.shiftKey) {
      event.preventDefault();
      void this.se.pointerSvc.cutSelection(pane);
      return;
    }
    if (mod && event.shiftKey && lower === 'v') {
      event.preventDefault();
      this.se.clipboardHistoryOpen.set(!this.se.clipboardHistoryOpen());
      return;
    }
    if (mod && !event.shiftKey && lower === 'v') {
      return;
    }
    if (mod && !event.shiftKey && lower === 'a') {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation('selectAll', pane);
      return;
    }

    // Find & Replace & Save & Undo/Redo
    if (mod && !event.shiftKey && !event.altKey && lower === 'f') {
      event.preventDefault();
      void this.se.searchA11ySvc.openFind(false);
      return;
    }
    if (mod && !event.shiftKey && !event.altKey && (lower === 'r' || lower === 'h')) {
      event.preventDefault();
      void this.se.searchA11ySvc.openFind(true);
      return;
    }
    if (mod && !event.shiftKey && !event.altKey && lower === 's') {
      event.preventDefault();
      void this.se.buffersSvc.saveBufferById(id);
      return;
    }
    if (mod && !event.shiftKey && !event.altKey && lower === 'w') {
      event.preventDefault();
      void this.se.buffersSvc.closeTab(id);
      return;
    }
    if (event.shiftKey && !mod && !event.altKey && key === 'F4') {
      const tab = this.se.buffers().find((b) => b.id === id);
      if (tab) {
        event.preventDefault();
        this.se.menusTabsSvc.emitTabAction('openInNewWindow', tab);
        return;
      }
    }
    if (mod && lower === 'z') {
      event.preventDefault();
      if (!this.se.menusTabsSvc.guardWritable()) return;
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        const f = event.shiftKey
          ? await this.se.backend.redo(id, viewId)
          : await this.se.backend.undo(id, viewId);
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, f);
      });
      return;
    }
    if (mod && lower === 'y') {
      event.preventDefault();
      if (!this.se.menusTabsSvc.guardWritable()) return;
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        const f = await this.se.backend.redo(id, viewId);
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, f);
      });
      return;
    }

    // VS Code / WebStorm Multi-Cursor & Line Power Commands (profile-aware to avoid ActionCatalog collisions)
    const isVscodeProfile = this.se.keyboardDispatcher?.activeProfile() === 'vscode';
    if (mod && event.shiftKey && lower === 'l') {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation('selectAllOccurrences', pane);
      return;
    }
    if (isVscodeProfile && mod && event.shiftKey && lower === 'k') {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation('deleteLines', pane);
      return;
    }
    if (isVscodeProfile && mod && event.shiftKey && !event.altKey && lower === 't') {
      event.preventDefault();
      void this.se.buffersSvc.reopenClosedTab();
      return;
    }
    if (mod && !event.shiftKey && !event.altKey && lower === 'u') {
      event.preventDefault();
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        const f = await this.se.backend.undoCursor(id, viewId);
        this.se.pointerSvc.setFrameForPane(pane, f);
      });
      return;
    }
    if (mod && !event.altKey && lower === 'd') {
      if (isVscodeProfile) {
        event.preventDefault();
        void this.se.buffersSvc.executeOperation(
          event.shiftKey ? 'duplicateLine' : 'addNextOccurrence',
          pane,
        );
        return;
      }
      if (!event.shiftKey && !this.se.keyboardDispatcher) {
        event.preventDefault();
        void this.se.buffersSvc.executeOperation('duplicateLine', pane);
        return;
      }
      // In WebStorm profile with active KeyboardDispatcher, let ActionCatalog's edit.duplicateLine handle Cmd+D
      // and support Alt+Cmd+D / Shift+Cmd+D for addNextOccurrence.
      if (event.shiftKey) {
        event.preventDefault();
        void this.se.buffersSvc.executeOperation('addNextOccurrence', pane);
        return;
      }
    }
    if (event.shiftKey && event.altKey && (event.code === 'KeyI' || lower === 'i')) {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation('addCursorsToLineEnds', pane);
      return;
    }
    if (mod && event.altKey && (key === 'ArrowUp' || key === 'ArrowDown')) {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation(
        key === 'ArrowUp' ? 'addCursorAbove' : 'addCursorBelow',
        pane,
      );
      return;
    }
    if (
      isVscodeProfile &&
      event.altKey &&
      event.shiftKey &&
      (key === 'ArrowUp' || key === 'ArrowDown')
    ) {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation(
        key === 'ArrowUp' ? 'copyLinesUp' : 'copyLinesDown',
        pane,
      );
      return;
    }
    if (event.altKey && !mod && !event.shiftKey && (key === 'ArrowUp' || key === 'ArrowDown')) {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation(
        key === 'ArrowUp' ? 'moveLinesUp' : 'moveLinesDown',
        pane,
      );
      return;
    }
    // Alt+Z (macOS EN Option+Z emits 'Omega' \u03a9; macOS DE QWERTZ Option+Z emits \u201e)
    if (
      event.altKey &&
      !event.metaKey &&
      !event.ctrlKey &&
      (lower === 'z' ||
        key === '\u03a9' ||
        key === '\u201e' ||
        (event.code === 'KeyZ' && key !== '\u00a5'))
    ) {
      event.preventDefault();
      this.se.wordWrap.set(!this.se.wordWrap());
      return;
    }
    if (mod && key === 'Enter') {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation(
        event.shiftKey ? 'insertLineAbove' : 'insertLineBelow',
        pane,
      );
      return;
    }
    if (mod && event.shiftKey && key === '\\') {
      event.preventDefault();
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        const curFrame = this.se.pointerSvc.frameForPane(pane) ?? frame;
        let match =
          (pane === 'secondary'
            ? this.se.secondaryMatchingBracket()
            : this.se.primaryMatchingBracket()) ??
          curFrame.matchingBracket ??
          null;
        if (!match && !this.se.render.fullTextSyncDisabledByProfile()) {
          const fullText = await this.se.imeInputSvc.ensureIntelligenceText();
          match = findMatchingBracketInLines(fullText.split('\n'), curFrame.caret);
        }
        if (match) {
          const atOpen =
            match.open.line === curFrame.caret.line &&
            Math.abs(match.open.column - curFrame.caret.column) <= 1;
          const target = atOpen ? match.close : match.open;
          const f = await this.se.backend.setCaret(id, target, viewId);
          this.se.pointerSvc.setFrameForPane(pane, f);
          this.se.viewportSyncSvc.ensureCaretVisible(f.caret.line, f.caret.column, pane);
        }
      });
      return;
    }
    if (mod && key === '/') {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation('toggleLineComment', pane);
      return;
    }
    if (wordMod && key === 'Backspace') {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation('deleteWordLeft', pane);
      return;
    }
    if (wordMod && key === 'Delete') {
      event.preventDefault();
      void this.se.buffersSvc.executeOperation('deleteWordRight', pane);
      return;
    }

    if (key === 'Escape' && !event.shiftKey && !mod && !event.altKey) {
      event.preventDefault();
      // No popup is open here, but one may be on its way (auto-popup timer or a running
      // request). Escape withdraws it, so that it cannot appear under the next Tab or Enter.
      this.se.aiInlineSvc.closeCompletionPopup();
      if (this.se.fileTypePickerBufferId()) {
        this.se.searchA11ySvc.closeFileTypePicker();
      } else if (this.se.encodingPickerOpen()) {
        this.se.searchA11ySvc.closeEncodingPicker();
      } else if (this.se.activeColorPicker()) {
        this.se.intellisenseSvc.closeColorPicker();
      } else if (this.se.clipboardHistoryOpen()) {
        this.se.intellisenseSvc.closeClipboardHistory();
      } else if (this.se.inlineRenameOpen()) {
        this.se.searchA11ySvc.cancelInlineRename();
      } else if (this.se.codeActionsOpen()) {
        this.se.searchA11ySvc.closeCodeActions();
      } else if (this.se.signatureHelp()) {
        this.se.signatureHelp.set(null);
      } else if (this.se.hoverCard()) {
        this.se.hoverCard.set(null);
      } else if (this.se.activeHunkPeek()) {
        this.se.searchA11ySvc.closeHunkPeek();
      } else if (this.se.peekLocations().length > 0) {
        this.se.peekLocations.set([]);
        this.se.peekAnchorLine.set(null);
      } else if (this.se.findOpen()) {
        void this.se.searchA11ySvc.closeFind();
      } else if (pane === 'primary' && this.se.inlineEditAnchor()) {
        this.se.aiInlineSvc.closeInlineEdit();
      } else if (pane === 'primary' && this.se.render.activeNextEditProposal()) {
        this.se.aiInlineSvc.clearNextEditProposal();
      } else if (pane === 'primary' && this.se.render.activeGhostText()) {
        this.se.aiInlineSvc.dismissInlineCompletion();
      } else {
        void this.se.backend
          .clearSecondaryCarets(id, viewId)
          .then((f) => this.se.pointerSvc.setFrameForPane(pane, f));
      }
      return;
    }

    if (key === 'Enter') {
      event.preventDefault();
      if (
        this.se.lastCompositionEndAt !== null &&
        Math.abs(event.timeStamp - this.se.lastCompositionEndAt) < 50
      ) {
        return;
      }
      if (!this.se.menusTabsSvc.guardWritable()) return;
      this.se.imeInputSvc.expectKeyEcho('lineBreak');
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        await this.se.imeInputSvc.handleEnterKey(pane);
      });
      return;
    }
    if (key === 'Backspace') {
      event.preventDefault();
      if (!this.se.menusTabsSvc.guardWritable()) return;
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        if (pane === 'primary' && this.se.activeSnippetSession()) {
          const curSession = this.se.activeSnippetSession()!;
          const curFrame = this.se.primaryFrame();
          const primaryCaret = curFrame?.carets[0];
          if (curFrame && primaryCaret) {
            const fullText = await this.se.imeInputSvc.ensureIntelligenceText(true);
            const mirrored = editActiveTabstopMirrored(
              curSession,
              fullText,
              primaryCaret.anchor,
              primaryCaret.head,
              'deleteBackward',
            );
            if (mirrored) {
              const edited = this.se.backend.applyBatchEdits
                ? await this.se.backend.applyBatchEdits(id, mirrored.edits, mirrored.primaryIndex)
                : await this.se.backend.replaceRange(
                    id,
                    mirrored.edits[0]!.start,
                    mirrored.edits[0]!.end,
                    mirrored.edits[0]!.newText,
                  );
              const positioned = await this.se.backend.setCaret(id, mirrored.nextCaret, viewId);
              this.se.activeSnippetSession.set(mirrored.nextSession);
              this.se.viewportSyncSvc.applyMutatedFrame(pane, id, positioned ?? edited);
              await this.se.buffersSvc.syncActiveBufferText();
              return;
            }
            this.se.completionSvc.dismissSnippetSession();
          }
        }
        if (pane === 'primary' && !this.se.activeSnippetSession()) {
          const linkedApplied = await this.se.intellisenseSvc.tryApplyLinkedEdit(
            id,
            'deleteBackward',
            '',
            viewId,
          );
          if (linkedApplied) {
            return;
          }
        }
        const f = await this.se.backend.deleteBackward(id, viewId);
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, f);
        if (pane === 'primary') {
          this.se.aiInlineSvc.cancelAutoPopupTimer();
          this.se.aiInlineSvc.clearGhostCompletion(false);
          if (this.se.completionOpen()) {
            this.se.completionSvc.refreshOpenCompletionAfterEdit(f, true);
          } else {
            this.se.aiInlineSvc.scheduleInlineCompletion();
          }
        }
      });
      return;
    }
    if (key === 'Delete') {
      event.preventDefault();
      if (!this.se.menusTabsSvc.guardWritable()) return;
      void this.se.viewportSyncSvc.enqueueEdit(async () => {
        if (pane === 'primary' && this.se.activeSnippetSession()) {
          const curSession = this.se.activeSnippetSession()!;
          const curFrame = this.se.primaryFrame();
          const primaryCaret = curFrame?.carets[0];
          if (curFrame && primaryCaret) {
            const fullText = await this.se.imeInputSvc.ensureIntelligenceText(true);
            const mirrored = editActiveTabstopMirrored(
              curSession,
              fullText,
              primaryCaret.anchor,
              primaryCaret.head,
              'deleteForward',
            );
            if (mirrored) {
              const edited = this.se.backend.applyBatchEdits
                ? await this.se.backend.applyBatchEdits(id, mirrored.edits, mirrored.primaryIndex)
                : await this.se.backend.replaceRange(
                    id,
                    mirrored.edits[0]!.start,
                    mirrored.edits[0]!.end,
                    mirrored.edits[0]!.newText,
                  );
              const positioned = await this.se.backend.setCaret(id, mirrored.nextCaret, viewId);
              this.se.activeSnippetSession.set(mirrored.nextSession);
              this.se.viewportSyncSvc.applyMutatedFrame(pane, id, positioned ?? edited);
              await this.se.buffersSvc.syncActiveBufferText();
              return;
            }
            this.se.completionSvc.dismissSnippetSession();
          }
        }
        if (pane === 'primary' && !this.se.activeSnippetSession()) {
          const linkedApplied = await this.se.intellisenseSvc.tryApplyLinkedEdit(
            id,
            'deleteForward',
            '',
            viewId,
          );
          if (linkedApplied) {
            return;
          }
        }
        const f = await this.se.backend.deleteForward(id, viewId);
        this.se.viewportSyncSvc.applyMutatedFrame(pane, id, f);
      });
      return;
    }
    if (key === 'Tab') {
      // Escape Tab trap when Tab Moves Focus mode is enabled (unless accepting completion/snippet above).
      if (this.se.tabFocusMode()) {
        return;
      }
      event.preventDefault();
      if (!this.se.menusTabsSvc.guardWritable()) return;
      this.se.imeInputSvc.expectKeyEcho('tab');
      if (!event.shiftKey && pane === 'primary' && this.se.render.activeNextEditProposal()) {
        void this.se.aiInlineSvc.handleNextEditTab();
        return;
      }
      const ghost = pane === 'primary' ? this.se.render.activeGhostText() : null;
      if (!event.shiftKey && ghost) {
        void this.se.aiInlineSvc.acceptInlineCompletion(pane);
        return;
      }
      if (!event.shiftKey) {
        const curRow = frame.lines.find((l) => l.lineNumber === frame.caret.line);
        const prefix = (curRow?.text ?? '').slice(
          0,
          Math.max(0, frame.caret.column - 1 - frame.firstCol),
        );
        if (expandPostfixClient(prefix, frame.language)) {
          void this.se.buffersSvc.executeOperation('expandPostfix', pane);
          return;
        }
        if (pane === 'primary') {
          // Emmet reads the text up to the caret. The frame holds it without a full-text
          // transfer; a frame with folded lines still contributes the caret line itself.
          const emmetText =
            this.se.imeInputSvc.viewportIntelligenceText(frame) ??
            (frame.firstCol === 0 && curRow
              ? '\n'.repeat(frame.caret.line - 1) + curRow.text
              : null);
          const emmetItems =
            emmetText === null
              ? []
              : buildEmmetCompletionItems(emmetText, frame.language, frame.caret);
          if (emmetItems.length > 0 && emmetItems[0]) {
            void this.se.completionSvc.acceptCompletion(emmetItems[0], 'insert');
            return;
          }
        }
      }
      const hasSelection = frame.carets.some(
        (c) => c.anchor.line !== c.head.line || c.anchor.column !== c.head.column,
      );
      if (!event.shiftKey && !hasSelection) {
        const unit = frame.indentStyle.useTabs
          ? '\t'
          : ' '.repeat(Math.max(1, frame.indentStyle.size));
        void this.se.imeInputSvc.commitTextInput(unit, pane);
        return;
      }
      void this.se.buffersSvc.executeOperation(
        event.shiftKey ? 'unindentLines' : 'indentLines',
        pane,
      );
      return;
    }

    // Inline Ghost-Text Partial Accept & Candidate Cycling (Prompt 007)
    if (
      pane === 'primary' &&
      this.se.render.activeGhostText() &&
      !this.se.completionOpen() &&
      !this.se.activeSnippetSession()
    ) {
      if (
        event.altKey &&
        !event.metaKey &&
        !event.ctrlKey &&
        !event.shiftKey &&
        (key === ']' || event.code === 'BracketRight')
      ) {
        event.preventDefault();
        this.se.aiInlineSvc.nextInlineCompletion();
        return;
      }
      if (
        event.altKey &&
        !event.metaKey &&
        !event.ctrlKey &&
        !event.shiftKey &&
        (key === '[' || event.code === 'BracketLeft')
      ) {
        event.preventDefault();
        this.se.aiInlineSvc.prevInlineCompletion();
        return;
      }
      const acceptWordChord =
        key === 'ArrowRight' &&
        !event.shiftKey &&
        ((IS_MAC && event.metaKey && !event.altKey && !event.ctrlKey) ||
          (event.altKey && !event.metaKey && !event.ctrlKey) ||
          (!IS_MAC && event.ctrlKey && !event.altKey && !event.metaKey));
      if (acceptWordChord) {
        event.preventDefault();
        void this.se.aiInlineSvc.acceptInlineWord(pane);
        return;
      }
      if (key === 'End' && !event.shiftKey && !event.metaKey && !event.ctrlKey) {
        event.preventDefault();
        void this.se.aiInlineSvc.acceptInlineLine(pane);
        return;
      }
    }

    // Multi-Cursor-Preserving Navigation & Shift-Selection (Prompt 049)
    if (
      key === 'ArrowUp' ||
      key === 'ArrowDown' ||
      key === 'ArrowLeft' ||
      key === 'ArrowRight' ||
      key === 'Home' ||
      key === 'End' ||
      key === 'PageUp' ||
      key === 'PageDown'
    ) {
      event.preventDefault();
      this.se.pointerSvc.clearHoverTimer();
      this.se.hoverCard.set(null);

      if (key === 'PageUp' || key === 'PageDown') {
        const shiftKey = event.shiftKey;
        const pageStep = Math.max(5, this.se.render.effectiveVisibleRows() - 2);
        const delta = key === 'PageUp' ? -pageStep : pageStep;
        void this.se.viewportSyncSvc.enqueueEdit(async () => {
          const curFrame = this.se.pointerSvc.frameForPane(pane) ?? frame;
          const head = curFrame.caret;
          const targetLine = Math.max(1, Math.min(curFrame.totalLines, head.line + delta));
          const nextPos: EditorPosition = { line: targetLine, column: head.column };
          const primaryCaret = curFrame.carets[0];
          const f =
            shiftKey && primaryCaret
              ? await this.se.backend.setSelection(id, primaryCaret.anchor, nextPos, viewId)
              : await this.se.backend.setCaret(id, nextPos, viewId);
          this.se.pointerSvc.setFrameForPane(pane, f);
          this.se.viewportSyncSvc.ensureCaretVisible(f.caret.line, f.caret.column, pane);
        });
        return;
      }

      let direction: MoveDirection = 'right';
      let granularity: MoveGranularity = 'char';

      if (key === 'ArrowUp') {
        direction = mod ? 'docStart' : 'up';
        granularity = mod ? 'document' : 'char';
      } else if (key === 'ArrowDown') {
        direction = mod ? 'docEnd' : 'down';
        granularity = mod ? 'document' : 'char';
      } else if (key === 'ArrowLeft') {
        if (lineEndMod) {
          direction = 'lineStart';
          granularity = 'line';
        } else if (wordMod) {
          direction = 'left';
          granularity = 'word';
        } else {
          direction = 'left';
          granularity = 'char';
        }
      } else if (key === 'ArrowRight') {
        if (lineEndMod) {
          direction = 'lineEnd';
          granularity = 'line';
        } else if (wordMod) {
          direction = 'right';
          granularity = 'word';
        } else {
          direction = 'right';
          granularity = 'char';
        }
      } else if (key === 'Home') {
        direction = mod ? 'docStart' : 'lineStart';
        granularity = mod ? 'document' : 'line';
      } else if (key === 'End') {
        direction = mod ? 'docEnd' : 'lineEnd';
        granularity = mod ? 'document' : 'line';
      }

      if (this.se.backend.moveCarets) {
        if (pane === 'primary') {
          this.se.aiInlineSvc.clearGhostCompletion(false);
        }
        const navSeq = ++this.se.caretNavSeq;
        // Optimistic 0-ms caret update for simple single-caret navigation inside the current frame.
        const optimistic =
          !event.shiftKey &&
          !mod &&
          !wordMod &&
          !lineEndMod &&
          !this.se.render.effectiveWordWrap() &&
          this.se.collapsedFoldStarts().size === 0 &&
          this.se.pendingCoalescedInput === null &&
          frame.carets.length === 1
            ? this.se.imeInputSvc.computeOptimisticCaretPosition(frame, key)
            : null;
        if (optimistic) {
          this.se.pointerSvc.setFrameForPane(pane, {
            ...frame,
            caret: optimistic.pos,
            carets: [
              {
                anchor: optimistic.pos,
                head: optimistic.pos,
                virtualCol: optimistic.virtualCol ?? null,
              },
            ],
          });
        }
        const backendMove = this.se.backend.moveCarets.bind(this.se.backend);
        void this.se.viewportSyncSvc.enqueueEdit(async () => {
          const f = await backendMove(id, direction, granularity, event.shiftKey, viewId);
          if (this.se.destroyed || this.se.pointerSvc.bufferIdForPane(pane) !== id) return;
          if (navSeq === this.se.caretNavSeq) {
            this.se.pointerSvc.setFrameForPane(pane, f);
            this.se.viewportSyncSvc.ensureCaretVisible(f.caret.line, f.caret.column, pane);
          }
          if (pane === 'primary') {
            const session = this.se.activeSnippetSession();
            if (session && !isPositionInRange(f.caret, session.bounds)) {
              this.se.completionSvc.dismissSnippetSession();
            }
          }
        });
      }
    }
  }
}
