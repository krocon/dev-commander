import {
  Component,
  ElementRef,
  OnInit,
  afterRenderEffect,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import {
  ContextMenuItem,
  ContextMenuService,
  DcFileIconComponent,
  DcIconComponent,
  I18nService,
  KeyboardDispatcherService,
  gitMenuShortcuts,
} from '@dev-commander/ui-kit';
import {
  type ExplorerPendingDeleteState,
  type ExplorerPendingMoveState,
  ProjectExplorerOverlaysComponent,
} from './project-explorer-overlays.component';
import {
  buildExplorerHeaderOverflowItems,
  buildExplorerMultiSelectionMenuItems,
  buildExplorerRowContextMenuItems,
} from './project-explorer-context-menu';
import {
  DirectoryMark,
  FlatTreeRow,
  HistorySnapshot,
  ProjectExplorerActionEvent,
  ProjectTreeNode,
} from './project-explorer.models';
import {
  ProjectExplorerService,
  getDirectoryMarkLabel,
  getGitStatusClass,
} from './project-explorer.service';
import { SettingsStoreService } from '../settings/settings-store.service';

const ROW_HEIGHT_PX = 24;
const VIRTUAL_OVERSCAN = 8;

// Returns the centered scroll offset to reveal a row, or null if already visible.
export function scrollTopToRevealRow(
  rowIndex: number,
  scrollTop: number,
  viewportHeight: number,
): number | null {
  const rowTop = rowIndex * ROW_HEIGHT_PX;
  const rowBottom = rowTop + ROW_HEIGHT_PX;
  if (rowTop >= scrollTop && rowBottom <= scrollTop + viewportHeight) {
    return null;
  }
  return Math.max(0, Math.round(rowTop - (viewportHeight - ROW_HEIGHT_PX) / 2));
}

type PromptMode = 'newFile' | 'newFolder' | 'rename' | 'renameProject';

interface InlinePromptState {
  readonly mode: PromptMode;
  readonly targetPath: string;
  readonly projectId: string;
  readonly title: string;
  readonly value: string;
}

type PendingDeleteState = ExplorerPendingDeleteState;
type PendingMoveState = ExplorerPendingMoveState;

@Component({
  selector: 'dc-project-explorer',
  imports: [DcIconComponent, DcFileIconComponent, ProjectExplorerOverlaysComponent],
  host: {
    class: 'dc-project-explorer-host',
  },
  templateUrl: './project-explorer.component.html',
  styleUrl: './project-explorer.component.css',
})
export class ProjectExplorerComponent implements OnInit {
  readonly explorer = inject(ProjectExplorerService);
  readonly i18n = inject(I18nService);
  private readonly keyboard = inject(KeyboardDispatcherService);
  private readonly contextMenu = inject(ContextMenuService);
  private readonly settingsStore = inject(SettingsStoreService, { optional: true });
  readonly dropTargetPath = signal<string | null>(null);
  readonly pendingMove = signal<PendingMoveState | null>(null);
  private draggedRow: FlatTreeRow | null = null;

  readonly autoInitialize = input<boolean>(true);
  readonly viewportHeightPx = input<number>(480);

  readonly fileOpened = output<ProjectTreeNode>();
  readonly openFolderRequested = output<void>();
  readonly actionRequested = output<ProjectExplorerActionEvent>();
  readonly historyRestored = output<{
    readonly snapshot: HistorySnapshot;
    readonly targetPath: string;
  }>();

  private readonly treeViewportRef = viewChild<ElementRef<HTMLElement>>('treeViewport');
  private readonly promptInputRef = viewChild<ElementRef<HTMLInputElement>>('promptInput');
  private hadOpenInlinePrompt = false;
  private handledScrollSeq = 0;

  constructor() {
    effect(() => {
      // Only when a prompt opens (or another one replaces it): every keystroke updates the
      // prompt's value, and selecting the text again then would let the next letter replace it.
      if (this.inlinePromptKey()) {
        const prompt = untracked(() => this.inlinePrompt())!;
        this.hadOpenInlinePrompt = true;
        queueMicrotask(() => {
          const inputEl = this.promptInputRef()?.nativeElement;
          if (!inputEl) {
            return;
          }
          inputEl.focus();
          if (prompt.mode === 'rename') {
            const dotIdx = prompt.value.lastIndexOf('.');
            inputEl.setSelectionRange(0, dotIdx > 0 ? dotIdx : prompt.value.length);
          } else {
            inputEl.select();
          }
        });
      } else if (this.hadOpenInlinePrompt) {
        this.hadOpenInlinePrompt = false;
        this.focusSelectedTreeRow();
      }
    });

    // "Scroll to source": bring the row of the active editor tab into view.
    // Only scrolls; keyboard focus stays in the editor. Runs after rendering,
    // so the scroll range already covers directories that were just expanded.
    afterRenderEffect(() => {
      const request = this.explorer.scrollRequest();
      const viewport = this.treeViewportRef()?.nativeElement;
      if (!request || !viewport || request.seq === this.handledScrollSeq) {
        return;
      }
      const rowIndex = this.visibleRows().findIndex((row) => row.node.path === request.path);
      if (rowIndex < 0) {
        return;
      }
      this.handledScrollSeq = request.seq;
      // The real panel height: the virtualization height may be larger than it.
      const viewHeight =
        viewport.clientHeight > 0
          ? viewport.clientHeight
          : untracked(() => this.effectiveViewportHeight());
      const nextScroll = scrollTopToRevealRow(rowIndex, viewport.scrollTop, viewHeight);
      if (nextScroll !== null) {
        viewport.scrollTop = nextScroll;
        this.scrollTopPx.set(nextScroll);
      }
    });

    effect((onCleanup) => {
      const el = this.treeViewportRef()?.nativeElement;
      if (!el) {
        return;
      }
      if (el.clientHeight > 0) {
        this.measuredViewportHeight.set(el.clientHeight);
      }
      if (typeof ResizeObserver === 'undefined') {
        return;
      }
      const observer = new ResizeObserver((entries) => {
        const height = entries[0]?.contentRect.height ?? el.clientHeight;
        if (height > 0) {
          this.measuredViewportHeight.set(Math.ceil(height));
        }
      });
      observer.observe(el);
      onCleanup(() => observer.disconnect());
    });
  }

  readonly rowHeightPx = ROW_HEIGHT_PX;

  private readonly scrollTopPx = signal<number>(0);
  private readonly measuredViewportHeight = signal<number>(0);
  readonly inlinePrompt = signal<InlinePromptState | null>(null);

  /** Identifies the open prompt; unlike `inlinePrompt` it does not change while typing. */
  private readonly inlinePromptKey = computed(() => {
    const p = this.inlinePrompt();
    return p ? [p.mode, p.projectId, p.targetPath, p.title].join('\u0000') : null;
  });

  readonly activeProject = this.explorer.activeProject;
  readonly visibleRows = this.explorer.visibleRows;
  readonly selectedPath = this.explorer.selectedPath;
  readonly selectedPaths = this.explorer.selectedPaths;
  readonly filterQuery = this.explorer.filterQuery;
  readonly historyOpen = this.explorer.historyOpen;
  readonly historyTargetPath = this.explorer.historyTargetPath;
  readonly historySnapshots = this.explorer.historySnapshots;
  readonly selectedSnapshotId = this.explorer.selectedSnapshotId;
  readonly historyPreviewContent = this.explorer.historyPreviewContent;
  readonly statusMessage = this.explorer.statusMessage;
  readonly errorMessage = this.explorer.errorMessage;

  readonly totalRowCount = computed(() => this.visibleRows().length);
  readonly totalHeightPx = computed(() => this.totalRowCount() * ROW_HEIGHT_PX);

  readonly effectiveViewportHeight = computed(() =>
    Math.max(this.measuredViewportHeight(), this.viewportHeightPx(), ROW_HEIGHT_PX * 4),
  );

  readonly virtualRange = computed(() => {
    const total = this.totalRowCount();
    const scrollTop = this.scrollTopPx();
    const viewHeight = this.effectiveViewportHeight();
    const start = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT_PX) - VIRTUAL_OVERSCAN);
    const visibleCount = Math.ceil(viewHeight / ROW_HEIGHT_PX) + VIRTUAL_OVERSCAN * 2;
    const end = Math.min(total, start + visibleCount);
    return { start, end };
  });

  readonly virtualRows = computed(() => {
    const rows = this.visibleRows();
    const { start, end } = this.virtualRange();
    return rows.slice(start, end);
  });

  readonly windowTransform = computed(
    () => `translateY(${this.virtualRange().start * ROW_HEIGHT_PX}px)`,
  );

  readonly historyTargetName = computed(() => {
    const path = this.historyTargetPath();
    if (!path) {
      return '';
    }
    const idx = path.lastIndexOf('/');
    return idx >= 0 ? path.slice(idx + 1) : path;
  });

  ngOnInit(): void {
    if (this.autoInitialize() && this.explorer.openProjects().length === 0) {
      void this.explorer.initialize();
    }
  }

  onViewportScroll(event: Event): void {
    const el = event.target as HTMLElement | null;
    if (!el) {
      return;
    }
    this.scrollTopPx.set(el.scrollTop);
    if (el.clientHeight > 0) {
      this.measuredViewportHeight.set(el.clientHeight);
    }
  }

  onFilterInput(event: Event): void {
    const target = event.target as HTMLInputElement | null;
    this.explorer.setFilterQuery(target?.value ?? '');
    this.scrollTopPx.set(0);
  }

  rowGitClass(row: FlatTreeRow): string {
    return getGitStatusClass(row.gitStatus);
  }

  directoryMarkLabel(mark: DirectoryMark | null): string | null {
    return getDirectoryMarkLabel(mark);
  }

  gitStatusCode(status: FlatTreeRow['gitStatus']): string {
    switch (status) {
      case 'modified':
        return 'M';
      case 'added':
        return 'A';
      case 'untracked':
        return 'U';
      case 'conflict':
        return '!';
      case 'deleted':
        return 'D';
      case 'renamed':
        return 'R';
      default:
        return '';
    }
  }

  isRowFocusable(row: FlatTreeRow): boolean {
    const selected = this.selectedPath();
    if (selected) {
      return selected === row.node.path;
    }
    return this.virtualRows()[0]?.id === row.id;
  }

  /** Plain click selects one row; Cmd/Ctrl+click and Shift+click build a multi-selection. */
  onRowClick(row: FlatTreeRow, event?: MouseEvent): void {
    if (event?.metaKey || event?.ctrlKey) {
      this.explorer.toggleSelection(row.node.path);
      return;
    }
    if (event?.shiftKey) {
      this.explorer.selectRange(row.node.path);
      return;
    }
    this.explorer.selectPath(row.node.path);
    if (row.node.isDir) {
      void this.explorer.toggleDirectory(row.projectId, row.node.path);
    }
  }

  onRowDoubleClick(row: FlatTreeRow): void {
    this.explorer.selectPath(row.node.path);
    if (!row.node.isDir) {
      this.fileOpened.emit(row.node);
    }
  }

  onRowKeydown(event: KeyboardEvent, row: FlatTreeRow): void {
    const rows = this.visibleRows();
    const selected = this.selectedPath();
    const selectedIdx = selected ? rows.findIndex((r) => r.node.path === selected) : -1;
    const index = selectedIdx >= 0 ? selectedIdx : rows.findIndex((r) => r.id === row.id);
    if (index < 0) {
      return;
    }
    const activeRow = rows[index] ?? row;

    switch (event.key) {
      case 'ArrowDown': {
        event.preventDefault();
        const nextIdx = Math.min(rows.length - 1, index + 1);
        const next = rows[nextIdx];
        if (next) {
          this.selectAndFocusRow(next, nextIdx, event.shiftKey);
        }
        break;
      }
      case 'ArrowUp': {
        event.preventDefault();
        const prevIdx = Math.max(0, index - 1);
        const prev = rows[prevIdx];
        if (prev) {
          this.selectAndFocusRow(prev, prevIdx, event.shiftKey);
        }
        break;
      }
      case 'Home': {
        event.preventDefault();
        const first = rows[0];
        if (first) {
          this.selectAndFocusRow(first, 0, event.shiftKey);
        }
        break;
      }
      case 'End': {
        event.preventDefault();
        const lastIdx = rows.length - 1;
        const last = rows[lastIdx];
        if (last) {
          this.selectAndFocusRow(last, lastIdx, event.shiftKey);
        }
        break;
      }
      case 'ArrowRight': {
        event.preventDefault();
        if (activeRow.node.isDir && !activeRow.expanded) {
          void this.explorer.expandDirectory(activeRow.projectId, activeRow.node.path);
        } else if (activeRow.node.isDir && activeRow.expanded) {
          const firstChild = rows[index + 1];
          if (firstChild && firstChild.depth > activeRow.depth) {
            this.selectAndFocusRow(firstChild, index + 1);
          }
        }
        break;
      }
      case 'ArrowLeft': {
        event.preventDefault();
        if (activeRow.node.isDir && activeRow.expanded) {
          this.explorer.collapseDirectory(activeRow.node.path);
        } else if (activeRow.depth > 0) {
          for (let i = index - 1; i >= 0; i -= 1) {
            if (rows[i].depth < activeRow.depth) {
              this.selectAndFocusRow(rows[i], i);
              break;
            }
          }
        }
        break;
      }
      case 'Enter': {
        event.preventDefault();
        if (activeRow.node.isDir) {
          void this.explorer.toggleDirectory(activeRow.projectId, activeRow.node.path);
        } else {
          this.fileOpened.emit(activeRow.node);
        }
        break;
      }
      case ' ': {
        event.preventDefault();
        if (activeRow.node.isDir) {
          void this.explorer.toggleDirectory(activeRow.projectId, activeRow.node.path);
        } else {
          this.explorer.selectPath(activeRow.node.path);
        }
        break;
      }
      case 'F2': {
        event.preventDefault();
        this.openRenamePrompt(activeRow);
        break;
      }
      case 'F6': {
        if (event.shiftKey) {
          event.preventDefault();
          this.openRenamePrompt(activeRow);
        }
        break;
      }
      case 'Delete': {
        event.preventDefault();
        const selection = this.explorer.selectedRows();
        if (selection.length > 1) {
          this.requestDeleteOfRows(selection, false);
        } else if (activeRow.depth > 0) {
          this.requestDeleteConfirmation(activeRow, false);
        }
        break;
      }
      case 'Escape': {
        if (this.selectedPaths().size > 1) {
          event.preventDefault();
          this.explorer.selectPath(activeRow.node.path);
        }
        break;
      }
      default:
        break;
    }
  }

  /** Moves the lead row; with `extend` the range from the anchor row up to it gets selected. */
  private selectAndFocusRow(row: FlatTreeRow, rowIndex: number, extend = false): void {
    if (extend) {
      this.explorer.selectRange(row.node.path);
    } else {
      this.explorer.selectPath(row.node.path);
    }
    const viewport = this.treeViewportRef()?.nativeElement;
    if (viewport) {
      const rowTop = rowIndex * ROW_HEIGHT_PX;
      const rowBottom = rowTop + ROW_HEIGHT_PX;
      const viewHeight = this.effectiveViewportHeight();
      const curScroll = viewport.scrollTop;
      if (rowTop < curScroll) {
        viewport.scrollTop = rowTop;
        this.scrollTopPx.set(rowTop);
      } else if (rowBottom > curScroll + viewHeight) {
        const nextScroll = Math.max(0, rowBottom - viewHeight);
        viewport.scrollTop = nextScroll;
        this.scrollTopPx.set(nextScroll);
      }
    }
    this.focusTreeRowByPath(row.node.path);
  }

  private focusSelectedTreeRow(): void {
    const selected = this.selectedPath();
    if (selected) {
      this.focusTreeRowByPath(selected);
    }
  }

  private focusTreeRowByPath(path: string): void {
    const attemptFocus = (): boolean => {
      const viewport = this.treeViewportRef()?.nativeElement;
      if (!viewport) {
        return false;
      }
      const items = viewport.querySelectorAll<HTMLElement>('[role="treeitem"][data-row-path]');
      for (const el of Array.from(items)) {
        if (el.getAttribute('data-row-path') === path) {
          el.focus();
          return true;
        }
      }
      return false;
    };
    if (attemptFocus()) {
      return;
    }
    queueMicrotask(() => {
      if (!attemptFocus() && typeof requestAnimationFrame === 'function') {
        requestAnimationFrame(() => {
          attemptFocus();
        });
      }
    });
  }

  openHeaderOverflowMenu(event: MouseEvent): void {
    event.stopPropagation();
    const target = event.currentTarget as HTMLElement | null;
    const rect = target?.getBoundingClientRect();
    const items = buildExplorerHeaderOverflowItems({
      openProjects: this.explorer.openProjects(),
      activeProject: this.explorer.activeProject(),
      openFolder: () => this.openFolderRequested.emit(),
      collapseAll: () => this.explorer.collapseAll(),
      reloadAll: () => void this.explorer.reloadAll(),
      emitAction: (action) => this.actionRequested.emit(action),
    });
    this.contextMenu.openAt(
      rect ? rect.left : event.clientX,
      rect ? rect.bottom + 4 : event.clientY,
      items,
      'Explorer Actions',
    );
  }

  onRowContextMenu(event: MouseEvent, row: FlatTreeRow): void {
    event.preventDefault();
    const selection = this.explorer.selectedRows();
    if (selection.length > 1 && selection.some((r) => r.id === row.id)) {
      this.contextMenu.openAt(
        event.clientX,
        event.clientY,
        this.buildMultiSelectionMenuItems(selection),
        `Actions for ${selection.length} selected items`,
      );
      return;
    }
    this.explorer.selectPath(row.node.path);
    const items = this.buildContextMenuItems(row);
    this.contextMenu.openAt(event.clientX, event.clientY, items, `Actions for ${row.node.name}`);
  }

  buildMultiSelectionMenuItems(rows: readonly FlatTreeRow[]): ContextMenuItem[] {
    return buildExplorerMultiSelectionMenuItems(rows, {
      copyText: (text, summary) => this.copyTextOfRow(rows[0], text, summary),
      requestDelete: (targets, permanent) => this.requestDeleteOfRows(targets, permanent),
    });
  }

  /** Copies `text` and reports it to the host, which shows the toast. */
  private copyTextOfRow(row: FlatTreeRow, text: string, summary: string = text): void {
    void this.explorer.copyToClipboard(text, summary).then(() => {
      this.actionRequested.emit({
        kind: 'copyPath',
        projectId: row.projectId,
        node: row.node,
        payload: text,
      });
    });
  }

  buildContextMenuItems(row: FlatTreeRow): ContextMenuItem[] {
    const parentDir = row.node.isDir ? row.node.path : this.parentDirectory(row.node.path);
    return buildExplorerRowContextMenuItems(row, {
      parentDir,
      multiRoot: this.explorer.openProjects().length > 1,
      gitContext: this.explorer.gitContextFor(row.node.path),
      gitShortcuts: gitMenuShortcuts(this.keyboard.resolvedShortcuts()),
      t: (key) => this.i18n.t(key),
      openInlineCreate: (mode, targetPath, title) =>
        this.inlinePrompt.set({
          mode,
          targetPath,
          projectId: row.projectId,
          title,
          value: '',
        }),
      openRenamePrompt: (targetRow) => this.openRenamePrompt(targetRow),
      requestDelete: (targetRow, permanent) => this.requestDeleteConfirmation(targetRow, permanent),
      copyName: (targetRow) => this.copyTextOfRow(targetRow, targetRow.node.name),
      copyPathReference: (targetRow) => {
        void this.explorer
          .copyPathReference(targetRow.projectRoot, targetRow.node.path)
          .then((ref) => {
            if (ref) {
              this.actionRequested.emit({
                kind: 'copyPath',
                projectId: targetRow.projectId,
                node: targetRow.node,
                payload: ref,
              });
            }
          });
      },
      copyAbsolutePath: (targetRow) => this.copyTextOfRow(targetRow, targetRow.node.path),
      reloadDirectory: (projectId, dir) => void this.explorer.reloadDirectory(projectId, dir),
      markDirectory: (projectId, relativePath, mark) =>
        void this.explorer.markDirectory(projectId, relativePath, mark),
      emitAction: (action) => this.actionRequested.emit(action),
    });
  }

  startCreateInSelection(mode: 'newFile' | 'newFolder'): void {
    const project = this.activeProject();
    if (!project) {
      return;
    }
    const selected = this.selectedPath();
    const row = selected ? this.visibleRows().find((r) => r.node.path === selected) : undefined;
    const targetDir = row
      ? row.node.isDir
        ? row.node.path
        : this.parentDirectory(row.node.path)
      : project.rootPath;

    this.inlinePrompt.set({
      mode,
      targetPath: targetDir,
      projectId: row?.projectId ?? project.id,
      title: mode === 'newFile' ? 'New file name' : 'New folder name',
      value: '',
    });
  }

  openRenamePrompt(row: FlatTreeRow): void {
    this.inlinePrompt.set({
      mode: row.depth === 0 ? 'renameProject' : 'rename',
      targetPath: row.node.path,
      projectId: row.projectId,
      title: row.depth === 0 ? 'Rename project' : `Rename ${row.node.name}`,
      value: row.node.name,
    });
  }

  updatePromptValue(event: Event): void {
    const target = event.target as HTMLInputElement | null;
    const value = target?.value ?? '';
    this.inlinePrompt.update((prev) => (prev ? { ...prev, value } : null));
  }

  cancelInlinePrompt(): void {
    this.inlinePrompt.set(null);
  }

  async submitInlinePrompt(event: Event): Promise<void> {
    event.preventDefault();
    const prompt = this.inlinePrompt();
    if (!prompt) {
      return;
    }
    const value = prompt.value.trim();
    if (!value) {
      return;
    }

    this.inlinePrompt.set(null);
    switch (prompt.mode) {
      case 'newFile':
        await this.explorer.createFile(prompt.targetPath, value);
        break;
      case 'newFolder':
        await this.explorer.createDirectory(prompt.targetPath, value);
        break;
      case 'rename':
        await this.explorer.renameEntry(prompt.targetPath, value);
        break;
      case 'renameProject':
        await this.explorer.renameProject(prompt.projectId, value);
        break;
    }
  }

  async restoreSelectedSnapshot(): Promise<void> {
    const snapshotId = this.selectedSnapshotId();
    const targetPath = this.historyTargetPath();
    if (!snapshotId || !targetPath) {
      return;
    }
    const restored = await this.explorer.restoreHistorySnapshot(snapshotId, targetPath);
    if (restored) {
      this.historyRestored.emit({ snapshot: restored, targetPath });
    }
  }

  formatTimestamp(timestampMs: number): string {
    const date = new Date(timestampMs);
    const hh = String(date.getHours()).padStart(2, '0');
    const mm = String(date.getMinutes()).padStart(2, '0');
    const ss = String(date.getSeconds()).padStart(2, '0');
    return `${hh}:${mm}:${ss}`;
  }

  readonly pendingDelete = signal<PendingDeleteState | null>(null);

  requestDeleteConfirmation(row: FlatTreeRow, permanent: boolean): void {
    this.pendingDelete.set({
      path: row.node.path,
      name: row.node.name,
      isDir: row.node.isDir,
      permanent,
    });
  }

  /** Asks once for all rows; project roots are never deleted from here. */
  requestDeleteOfRows(rows: readonly FlatTreeRow[], permanent: boolean): void {
    const targets = rows
      .filter((row) => row.depth > 0)
      .map((row) => ({ path: row.node.path, name: row.node.name, isDir: row.node.isDir }));
    if (targets.length === 0) {
      return;
    }
    this.pendingDelete.set({
      ...targets[0],
      permanent,
      targets: targets.length > 1 ? targets : undefined,
    });
  }

  cancelDeleteConfirmation(): void {
    this.pendingDelete.set(null);
  }

  async confirmPendingDelete(permanent: boolean): Promise<void> {
    const target = this.pendingDelete();
    if (!target) {
      return;
    }
    this.pendingDelete.set(null);
    if (target.targets) {
      await this.explorer.deleteEntries(
        target.targets.map((item) => item.path),
        permanent,
      );
      return;
    }
    await this.explorer.deleteEntry(target.path, permanent);
  }

  onRowDragStart(event: DragEvent, row: FlatTreeRow): void {
    if (row.depth === 0) {
      event.preventDefault();
      return;
    }
    const requireAlt = this.settingsStore?.committed().appearance.dragDropWithAltOnly ?? false;
    if (requireAlt && !event.altKey) {
      event.preventDefault();
      return;
    }
    this.draggedRow = row;
    if (event.dataTransfer) {
      event.dataTransfer.effectAllowed = 'copyMove';
      event.dataTransfer.setData('text/plain', row.node.path);
      event.dataTransfer.setData(
        'application/x-dc-context',
        JSON.stringify({
          kind: row.node.isDir ? 'folder' : 'file',
          path: row.node.path,
          label: `${row.node.isDir ? '@folder' : '@file'}:${row.node.name}`,
        }),
      );
    }
  }

  onRowDragOver(event: DragEvent, row: FlatTreeRow): void {
    if (!this.draggedRow) {
      return;
    }
    const targetDir = row.node.isDir ? row.node.path : this.parentDirectory(row.node.path);
    if (
      targetDir === this.draggedRow.node.path ||
      targetDir.startsWith(`${this.draggedRow.node.path}/`) ||
      targetDir === this.parentDirectory(this.draggedRow.node.path)
    ) {
      return;
    }
    event.preventDefault();
    if (event.dataTransfer) {
      event.dataTransfer.dropEffect = 'move';
    }
    this.dropTargetPath.set(row.node.path);
  }

  onRowDragLeave(row: FlatTreeRow): void {
    if (this.dropTargetPath() === row.node.path) {
      this.dropTargetPath.set(null);
    }
  }

  onRowDrop(event: DragEvent, row: FlatTreeRow): void {
    event.preventDefault();
    event.stopPropagation();
    const dragged = this.draggedRow;
    this.draggedRow = null;
    this.dropTargetPath.set(null);
    if (!dragged) {
      return;
    }
    const targetDirPath = row.node.isDir ? row.node.path : this.parentDirectory(row.node.path);
    const targetDirName = row.node.isDir
      ? row.node.name
      : targetDirPath.slice(targetDirPath.lastIndexOf('/') + 1) || targetDirPath;
    if (
      targetDirPath === dragged.node.path ||
      targetDirPath.startsWith(`${dragged.node.path}/`) ||
      targetDirPath === this.parentDirectory(dragged.node.path)
    ) {
      return;
    }
    this.pendingMove.set({
      sourcePath: dragged.node.path,
      sourceName: dragged.node.name,
      targetDirPath,
      targetDirName,
    });
  }

  onRowDragEnd(): void {
    this.draggedRow = null;
    this.dropTargetPath.set(null);
  }

  cancelPendingMove(): void {
    this.pendingMove.set(null);
  }

  async confirmPendingMove(): Promise<void> {
    const req = this.pendingMove();
    if (!req) {
      return;
    }
    this.pendingMove.set(null);
    await this.explorer.moveEntryToDirectory(req.sourcePath, req.targetDirPath);
  }

  private parentDirectory(path: string): string {
    const clean = path.replace(/\\/g, '/').replace(/\/+$/, '');
    const idx = clean.lastIndexOf('/');
    return idx > 0 ? clean.slice(0, idx) : '/';
  }
}
