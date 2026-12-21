import { Injectable, signal } from '@angular/core';
import { BookmarkEntry, sameFsPath } from '@dev-commander/ide-workbench/tokens';
import { ActionCatalogService } from '@dev-commander/ui-kit';
import { basenameOf } from './workbench-helpers';
import { WorkbenchHost } from './workbench-host.token';

@Injectable({ providedIn: 'root' })
export class WorkbenchBookmarksService {
  private wb!: WorkbenchHost;

  readonly mnemonicPickerOpen = signal<boolean>(false);
  readonly mnemonicPickerFilePath = signal<string>('');
  readonly mnemonicPickerLine = signal<number>(1);
  readonly mnemonicPickerDescription = signal<string>('');
  readonly bookmarksOverviewOpen = signal<boolean>(false);

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  registerActions(catalog: ActionCatalogService): void {
    catalog.registerHandler('edit.bookmarks', () => {
      void this.toggleBookmarkAtLine();
    });
    catalog.registerHandler('edit.toggleBookmarkWithMnemonic', () => {
      this.openMnemonicPicker();
    });
    catalog.registerHandler('navigate.showBookmarks', () => {
      this.openBookmarksOverview();
    });
    for (let digit = 0; digit <= 9; digit++) {
      const key = String(digit);
      catalog.registerHandler(`navigate.goToBookmark.${key}`, () => {
        void this.goToBookmarkMnemonic(key);
      });
    }
    catalog.registerHandler('navigate.nextBookmark', () => {
      void this.navigateAdjacentBookmark(1);
    });
    catalog.registerHandler('navigate.previousBookmark', () => {
      void this.navigateAdjacentBookmark(-1);
    });
  }

  async toggleBookmarkAtLine(lineOverride?: number): Promise<void> {
    const path = this.wb.computed.activeFileDisplayPath();
    if (!path) {
      this.wb.toastService.show(this.wb.i18n.t('bookmarks.toast.noActiveFile'), {
        severity: 'info',
      });
      return;
    }
    const line = Math.max(
      1,
      Math.trunc(lineOverride ?? this.wb.activeEditorFrame()?.caret?.line ?? 1),
    );
    const target = `${basenameOf(path) || path}:${line}`;
    const created = await this.wb.searchService.toggleBookmark(path, line, target);
    const message = created
      ? this.wb.i18n.t('bookmarks.toast.toggledOn', { target })
      : this.wb.i18n.t('bookmarks.toast.removed', { target });
    this.wb.lastRunMessage.set(message);
    this.wb.toastService.show(message, { severity: 'info' });
  }

  openMnemonicPicker(filePath?: string, lineOverride?: number, description?: string): void {
    const resolvedPath = filePath ?? this.wb.computed.activeFileDisplayPath();
    if (!resolvedPath) {
      this.wb.toastService.show(this.wb.i18n.t('bookmarks.toast.noActiveFile'), {
        severity: 'info',
      });
      return;
    }
    const resolvedLine = Math.max(
      1,
      Math.trunc(lineOverride ?? this.wb.activeEditorFrame()?.caret?.line ?? 1),
    );
    this.bookmarksOverviewOpen.set(false);
    this.mnemonicPickerFilePath.set(resolvedPath);
    this.mnemonicPickerLine.set(resolvedLine);
    this.mnemonicPickerDescription.set(
      description ?? `${basenameOf(resolvedPath) || resolvedPath}:${resolvedLine}`,
    );
    this.mnemonicPickerOpen.set(true);
  }

  closeMnemonicPicker(restoreEditorFocus = true): void {
    this.mnemonicPickerOpen.set(false);
    if (restoreEditorFocus) {
      this.focusActiveEditor();
    }
  }

  onMnemonicAssigned(entry: BookmarkEntry): void {
    this.mnemonicPickerOpen.set(false);
    const target = `${basenameOf(entry.filePath) || entry.filePath}:${entry.line}`;
    const msg = this.wb.i18n.t('bookmarks.toast.assigned', {
      mnemonic: entry.mnemonic ?? '',
      target,
    });
    this.wb.lastRunMessage.set(msg);
    this.wb.toastService.show(msg, { severity: 'info' });
    this.focusActiveEditor();
  }

  onMnemonicCleared(entry: BookmarkEntry): void {
    this.mnemonicPickerOpen.set(false);
    const target = `${basenameOf(entry.filePath) || entry.filePath}:${entry.line}`;
    const msg = this.wb.i18n.t('bookmarks.toast.clearedMnemonic', { target });
    this.wb.lastRunMessage.set(msg);
    this.wb.toastService.show(msg, { severity: 'info' });
    this.focusActiveEditor();
  }

  onMnemonicBookmarkRemoved(): void {
    const path = this.mnemonicPickerFilePath();
    const line = this.mnemonicPickerLine();
    this.mnemonicPickerOpen.set(false);
    const target = `${basenameOf(path) || path}:${line}`;
    const msg = this.wb.i18n.t('bookmarks.toast.removed', { target });
    this.wb.lastRunMessage.set(msg);
    this.wb.toastService.show(msg, { severity: 'info' });
    this.focusActiveEditor();
  }

  openBookmarksOverview(): void {
    this.mnemonicPickerOpen.set(false);
    this.bookmarksOverviewOpen.set(true);
  }

  closeBookmarksOverview(restoreEditorFocus = true): void {
    this.bookmarksOverviewOpen.set(false);
    if (restoreEditorFocus) {
      this.focusActiveEditor();
    }
  }

  onOverviewBookmarkSelected(entry: BookmarkEntry): void {
    this.bookmarksOverviewOpen.set(false);
    void this.jumpToBookmark(entry);
  }

  onOverviewOpenToolWindow(): void {
    this.bookmarksOverviewOpen.set(false);
    this.wb.nav.ensureLeftTool('bookmarks');
  }

  onOverviewAssignMnemonic(entry: BookmarkEntry): void {
    this.openMnemonicPicker(entry.filePath, entry.line, entry.description);
  }

  async jumpToBookmark(entry: BookmarkEntry): Promise<void> {
    await this.wb.openFileInEditor(entry.filePath, entry.line, 1);
    const editor = this.wb.editorRef();
    if (editor && entry.line <= 1) {
      await editor.goToPosition(1, 1);
    }
    this.focusActiveEditor();
    this.wb.lastRunMessage.set(
      `Bookmark ${entry.mnemonic ? `[${entry.mnemonic}] ` : ''}${basenameOf(entry.filePath)}:${entry.line}`,
    );
  }

  async goToBookmarkMnemonic(mnemonic: string): Promise<void> {
    const key = mnemonic.trim().toUpperCase();
    let entry = this.wb.searchService.findBookmarkByMnemonic(key);
    if (!entry) {
      await this.wb.searchService.loadBookmarks();
      entry = this.wb.searchService.findBookmarkByMnemonic(key);
    }
    if (!entry) {
      const msg = this.wb.i18n.t('bookmarks.toast.notAssigned', { mnemonic: key });
      this.wb.lastRunMessage.set(msg);
      this.wb.toastService.show(msg, { severity: 'info' });
      return;
    }
    await this.jumpToBookmark(entry);
  }

  async navigateAdjacentBookmark(direction: 1 | -1): Promise<void> {
    let list = this.wb.searchService.bookmarks();
    if (list.length === 0) {
      list = await this.wb.searchService.loadBookmarks();
    }
    if (list.length === 0) {
      const msg = this.wb.i18n.t('bookmarks.toast.noneAvailable');
      this.wb.lastRunMessage.set(msg);
      this.wb.toastService.show(msg, { severity: 'info' });
      return;
    }
    const ordered = [...list].sort((a, b) => {
      const byPath = a.filePath.localeCompare(b.filePath);
      return byPath !== 0 ? byPath : a.line - b.line;
    });
    const currentPath = this.wb.computed.activeFileDisplayPath();
    const currentLine = this.wb.activeEditorFrame()?.caret?.line ?? 1;
    const exactIdx = ordered.findIndex(
      (bm) => sameFsPath(bm.filePath, currentPath) && bm.line === currentLine,
    );
    let targetIdx: number;
    if (exactIdx >= 0) {
      targetIdx = (exactIdx + direction + ordered.length) % ordered.length;
    } else if (direction > 0) {
      const nextIdx = ordered.findIndex(
        (bm) =>
          (sameFsPath(bm.filePath, currentPath) && bm.line > currentLine) ||
          bm.filePath.localeCompare(currentPath) > 0,
      );
      targetIdx = nextIdx >= 0 ? nextIdx : 0;
    } else {
      let prevIdx = -1;
      for (let i = ordered.length - 1; i >= 0; i--) {
        const bm = ordered[i];
        if (
          (sameFsPath(bm.filePath, currentPath) && bm.line < currentLine) ||
          bm.filePath.localeCompare(currentPath) < 0
        ) {
          prevIdx = i;
          break;
        }
      }
      targetIdx = prevIdx >= 0 ? prevIdx : ordered.length - 1;
    }
    const target = ordered[targetIdx];
    if (target) {
      await this.jumpToBookmark(target);
    }
  }

  private focusActiveEditor(): void {
    queueMicrotask(() => {
      this.wb.editorRef()?.focusImeInput('primary');
    });
  }
}
