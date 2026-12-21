import {
  Component,
  DestroyRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { DcSafeHtmlDirective } from '../safe-html.directive';
import { renderMarkdownGfm } from '../structured-html-markdown.helper';
import {
  InMemoryNotebookBackend,
  parseNotebookJson,
  serializeNotebookJson,
} from './notebook-in-memory.backend';
import {
  NOTEBOOK_BACKEND_API,
  NotebookActionBridgeService,
  NotebookBackendApi,
  NotebookCellDto,
  NotebookCellType,
  NotebookDocumentDto,
  NotebookExecutionState,
  NotebookKernelSpecDto,
  NotebookOutputDto,
  NotebookSessionInfoDto,
  NotebookStreamEventDto,
} from './notebook.models';
import { NotebookOutputRendererComponent } from './notebook-output-renderer.component';

@Component({
  selector: 'dc-notebook-editor',
  imports: [DcIconComponent, DcSafeHtmlDirective, NotebookOutputRendererComponent],
  templateUrl: './notebook-editor.component.html',
  styleUrl: './notebook-editor.component.css',
})
export class NotebookEditorComponent {
  readonly filePath = input<string | null>(null);
  readonly workspaceRoot = input<string>('');
  readonly workspaceTrusted = input<boolean>(true);
  readonly rawSource = input<string>('');
  readonly readOnly = input<boolean>(false);

  readonly sourceChange = output<string>();
  readonly saved = output<string>();
  readonly toggleRawSourceRequested = output<void>();

  protected readonly i18n = inject(I18nService);
  protected readonly backend: NotebookBackendApi =
    inject(NOTEBOOK_BACKEND_API, { optional: true }) ?? new InMemoryNotebookBackend();
  private readonly actionBridge = inject(NotebookActionBridgeService, { optional: true });
  private readonly destroyRef = inject(DestroyRef);

  readonly document = signal<NotebookDocumentDto | null>(null);
  readonly cells = computed<readonly NotebookCellDto[]>(() => this.document()?.cells ?? []);
  readonly selectedCellId = signal<string | null>(null);
  readonly runningCellId = signal<string | null>(null);
  readonly kernels = signal<readonly NotebookKernelSpecDto[]>([]);
  readonly selectedKernelId = signal<string>('');
  readonly session = signal<NotebookSessionInfoDto | null>(null);
  readonly kernelState = signal<NotebookExecutionState>('disconnected');
  readonly dirty = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);

  private readonly editingMarkdownIds = signal<ReadonlySet<string>>(new Set());
  private readonly collapsedOutputIds = signal<ReadonlySet<string>>(new Set());
  private readonly cursorOffsets = new Map<string, number>();
  private lastLoadedKey = '';
  private cellSeq = 1;

  readonly busy = computed(
    () =>
      this.runningCellId() !== null ||
      this.kernelState() === 'busy' ||
      this.kernelState() === 'starting',
  );
  readonly canExecute = computed(() => this.workspaceTrusted() && !this.backend.isBrowserFake);
  readonly hasAnyOutputs = computed(() => this.cells().some((c) => c.outputs.length > 0));
  readonly kernelStateLabel = computed(() => {
    switch (this.kernelState()) {
      case 'starting':
        return this.i18n.t('notebook.status.starting');
      case 'idle':
        return this.i18n.t('notebook.status.idle');
      case 'busy':
        return this.i18n.t('notebook.status.busy');
      case 'error':
        return this.i18n.t('notebook.status.error');
      case 'disconnected':
      default:
        return this.i18n.t('notebook.status.disconnected');
    }
  });

  constructor() {
    effect(() => {
      const path = this.filePath() ?? 'untitled.ipynb';
      const raw = this.rawSource();
      const key = `${path}::${raw.length}::${raw.slice(0, 64)}`;
      if (key === this.lastLoadedKey) return;
      this.lastLoadedKey = key;
      void this.loadFromInputs(path, raw);
    });

    effect(() => {
      const ws = this.workspaceRoot();
      void this.refreshKernels(ws);
    });

    this.registerActions();
    this.destroyRef.onDestroy(() => {
      const active = this.session();
      if (active) {
        void this.backend.shutdownKernel(active.sessionId);
      }
    });
  }

  private registerActions(): void {
    if (!this.actionBridge) return;
    const unsub = this.actionBridge.registerDelegate((actionId) => this.handleAction(actionId));
    this.destroyRef.onDestroy(unsub);
  }

  handleAction(actionId: string): void {
    switch (actionId) {
      case 'notebook.runCell': {
        const id = this.selectedCellId();
        if (id) void this.runCell(id, true);
        break;
      }
      case 'notebook.runCellInPlace': {
        const id = this.selectedCellId();
        if (id) void this.runCell(id, false);
        break;
      }
      case 'notebook.runAll':
        void this.runAllCells();
        break;
      case 'notebook.interruptKernel':
        void this.interruptKernel();
        break;
      case 'notebook.restartKernel':
        void this.restartKernel();
        break;
      case 'notebook.addCodeCell':
        this.insertCellBelow('code');
        break;
      case 'notebook.addMarkdownCell':
        this.insertCellBelow('markdown');
        break;
      case 'notebook.clearOutputs':
        this.clearAllOutputs();
        break;
      case 'notebook.toggleRawSource':
        this.toggleRawSourceRequested.emit();
        break;
    }
  }

  private async loadFromInputs(path: string, raw: string): Promise<void> {
    this.errorMessage.set(null);
    try {
      let doc: NotebookDocumentDto;
      if (!this.backend.isBrowserFake && path && path !== 'untitled.ipynb') {
        doc = await this.backend.loadNotebook(path);
      } else {
        doc = parseNotebookJson(path, raw);
      }
      this.document.set(doc);
      this.dirty.set(false);
      if (!this.selectedCellId() || !doc.cells.some((c) => c.id === this.selectedCellId())) {
        this.selectedCellId.set(doc.cells[0]?.id ?? null);
      }
      this.syncPreferredKernel(doc);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.errorMessage.set(`${this.i18n.t('notebook.loadError')} ${msg}`);
    }
  }

  async refreshKernels(wsOverride?: string): Promise<void> {
    try {
      const ws = (wsOverride ?? this.workspaceRoot()).trim() || null;
      const list = await this.backend.discoverKernels(ws);
      this.kernels.set(list);
      const doc = this.document();
      if (doc) {
        this.syncPreferredKernel(doc);
      } else if (!this.selectedKernelId() && list.length > 0) {
        this.selectedKernelId.set(list[0].id);
      }
    } catch {
      this.kernels.set([]);
    }
  }

  private syncPreferredKernel(doc: NotebookDocumentDto): void {
    const list = this.kernels();
    if (list.length === 0) return;
    if (list.some((k) => k.id === this.selectedKernelId())) return;
    const preferred =
      (doc.kernelspecName && list.find((k) => k.name === doc.kernelspecName)) ||
      (doc.language &&
        list.find((k) => k.language.toLowerCase() === doc.language?.toLowerCase())) ||
      list[0];
    if (preferred) {
      this.selectedKernelId.set(preferred.id);
    }
  }

  selectCell(cellId: string): void {
    this.selectedCellId.set(cellId);
  }

  cellTypeLabel(ty: NotebookCellType): string {
    switch (ty) {
      case 'code':
        return this.i18n.t('notebook.cell.code');
      case 'markdown':
        return this.i18n.t('notebook.cell.markdown');
      case 'raw':
        return this.i18n.t('notebook.cell.raw');
    }
  }

  renderMarkdown(source: string): string {
    return renderMarkdownGfm(source).html;
  }

  computeRows(source: string): number {
    const count = source ? source.split('\n').length : 1;
    return Math.min(28, Math.max(2, count));
  }

  isMarkdownEditing(cellId: string): boolean {
    return this.editingMarkdownIds().has(cellId);
  }

  enterMarkdownEdit(cellId: string): void {
    if (this.readOnly()) return;
    this.editingMarkdownIds.update((prev) => new Set([...prev, cellId]));
  }

  toggleMarkdownEdit(event: Event, cellId: string): void {
    event.stopPropagation();
    this.editingMarkdownIds.update((prev) => {
      const next = new Set(prev);
      if (next.has(cellId)) {
        next.delete(cellId);
      } else if (!this.readOnly()) {
        next.add(cellId);
      }
      return next;
    });
  }

  isOutputCollapsed(cellId: string): boolean {
    return this.collapsedOutputIds().has(cellId);
  }

  toggleOutputCollapsed(event: Event, cellId: string): void {
    event.stopPropagation();
    this.collapsedOutputIds.update((prev) => {
      const next = new Set(prev);
      if (next.has(cellId)) next.delete(cellId);
      else next.add(cellId);
      return next;
    });
  }

  onKernelSelectChange(event: Event): void {
    const nextId = (event.target as HTMLSelectElement).value;
    if (nextId === this.selectedKernelId()) return;
    this.selectedKernelId.set(nextId);
    const active = this.session();
    if (active) {
      void this.backend.shutdownKernel(active.sessionId);
      this.session.set(null);
      this.kernelState.set('disconnected');
    }
  }

  onCellSourceInput(cellId: string, event: Event): void {
    if (this.readOnly()) return;
    const target = event.target as HTMLTextAreaElement;
    this.cursorOffsets.set(cellId, target.selectionStart ?? target.value.length);
    this.mutateCells((list) =>
      list.map((c) => (c.id === cellId ? { ...c, source: target.value } : c)),
    );
  }

  onCellEditorKeydown(event: KeyboardEvent, cell: NotebookCellDto): void {
    const target = event.target as HTMLTextAreaElement;
    this.cursorOffsets.set(cell.id, target.selectionStart ?? target.value.length);
    if (event.key === 'Enter' && event.shiftKey) {
      event.preventDefault();
      if (cell.cellType === 'markdown') {
        this.editingMarkdownIds.update((prev) => {
          const next = new Set(prev);
          next.delete(cell.id);
          return next;
        });
        this.advanceSelection(cell.id);
      } else {
        void this.runCell(cell.id, true);
      }
    } else if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
      event.preventDefault();
      if (cell.cellType === 'markdown') {
        this.editingMarkdownIds.update((prev) => {
          const next = new Set(prev);
          next.delete(cell.id);
          return next;
        });
      } else {
        void this.runCell(cell.id, false);
      }
    }
  }

  insertCellBelow(cellType: NotebookCellType): void {
    if (this.readOnly()) return;
    const newId = `nb-cell-${Date.now()}-${this.cellSeq++}`;
    const newCell: NotebookCellDto = {
      id: newId,
      cellType,
      source: '',
      executionCount: null,
      outputs: [],
      metadata: {},
      attachments: null,
      extra: {},
    };
    this.mutateCells((list) => {
      const selIdx = list.findIndex((c) => c.id === this.selectedCellId());
      const insertAt = selIdx === -1 ? list.length : selIdx + 1;
      return [...list.slice(0, insertAt), newCell, ...list.slice(insertAt)];
    });
    this.selectedCellId.set(newId);
    if (cellType === 'markdown') {
      this.enterMarkdownEdit(newId);
    }
  }

  deleteCell(event: Event, cellId: string): void {
    event.stopPropagation();
    if (this.readOnly()) return;
    const cur = this.cells();
    const idx = cur.findIndex((c) => c.id === cellId);
    if (idx === -1) return;
    this.mutateCells((list) => list.filter((c) => c.id !== cellId));
    const nextList = this.cells();
    const nextFocus = nextList[Math.min(idx, nextList.length - 1)]?.id ?? null;
    this.selectedCellId.set(nextFocus);
  }

  moveCell(event: Event, index: number, delta: -1 | 1): void {
    event.stopPropagation();
    if (this.readOnly()) return;
    const target = index + delta;
    const cur = this.cells();
    if (target < 0 || target >= cur.length) return;
    this.mutateCells((list) => {
      const copy = [...list];
      const [item] = copy.splice(index, 1);
      if (item) copy.splice(target, 0, item);
      return copy;
    });
  }

  splitCell(event: Event, cellId: string): void {
    event.stopPropagation();
    if (this.readOnly()) return;
    const cur = this.cells();
    const idx = cur.findIndex((c) => c.id === cellId);
    const cell = cur[idx];
    if (!cell) return;
    const offset = this.cursorOffsets.get(cellId) ?? Math.floor(cell.source.length / 2);
    const before = cell.source.slice(0, offset).replace(/\n$/, '');
    const after = cell.source.slice(offset).replace(/^\n/, '');
    const nextId = `nb-cell-${Date.now()}-${this.cellSeq++}`;
    const second: NotebookCellDto = {
      id: nextId,
      cellType: cell.cellType,
      source: after,
      executionCount: null,
      outputs: [],
      metadata: {},
      attachments: null,
      extra: {},
    };
    this.mutateCells((list) => [
      ...list.slice(0, idx),
      { ...cell, source: before },
      second,
      ...list.slice(idx + 1),
    ]);
    this.selectedCellId.set(nextId);
  }

  cycleCellType(event: Event, cellId: string): void {
    event.stopPropagation();
    if (this.readOnly()) return;
    this.mutateCells((list) =>
      list.map((c) => {
        if (c.id !== cellId) return c;
        const nextType: NotebookCellType =
          c.cellType === 'code' ? 'markdown' : c.cellType === 'markdown' ? 'raw' : 'code';
        return {
          ...c,
          cellType: nextType,
          outputs: nextType === 'code' ? c.outputs : [],
          executionCount: nextType === 'code' ? c.executionCount : null,
        };
      }),
    );
  }

  clearCellOutputs(event: Event, cellId: string): void {
    event.stopPropagation();
    if (this.readOnly()) return;
    this.mutateCells((list) =>
      list.map((c) => (c.id === cellId ? { ...c, outputs: [], executionCount: null } : c)),
    );
  }

  clearAllOutputs(): void {
    if (this.readOnly()) return;
    this.mutateCells((list) =>
      list.map((c) => (c.cellType === 'code' ? { ...c, outputs: [], executionCount: null } : c)),
    );
  }

  onRunCellClick(event: Event, cellId: string, advance: boolean): void {
    event.stopPropagation();
    void this.runCell(cellId, advance);
  }

  private async ensureKernelSession(): Promise<NotebookSessionInfoDto | null> {
    if (!this.canExecute()) {
      this.errorMessage.set(
        this.workspaceTrusted()
          ? this.i18n.t('notebook.browserRuntimeHint')
          : this.i18n.t('notebook.restrictedBanner'),
      );
      return null;
    }
    const existing = this.session();
    if (existing && this.kernelState() !== 'disconnected' && this.kernelState() !== 'error') {
      return existing;
    }
    let kernelId = this.selectedKernelId();
    if (!kernelId) {
      await this.refreshKernels();
      kernelId = this.selectedKernelId();
    }
    if (!kernelId) {
      this.errorMessage.set(this.i18n.t('notebook.toolbar.noKernels'));
      return null;
    }
    this.kernelState.set('starting');
    this.errorMessage.set(null);
    try {
      const ws = this.workspaceRoot().trim() || '.';
      const nbPath = this.filePath() ?? 'untitled.ipynb';
      const started = await this.backend.startKernel(ws, kernelId, nbPath);
      this.session.set(started);
      this.kernelState.set(started.state);
      return started;
    } catch (err) {
      this.kernelState.set('error');
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async runCell(cellId: string, advance: boolean): Promise<boolean> {
    const cell = this.cells().find((c) => c.id === cellId);
    if (!cell || cell.cellType !== 'code') return false;
    const sess = await this.ensureKernelSession();
    if (!sess) return false;

    this.runningCellId.set(cellId);
    this.errorMessage.set(null);
    let pendingClear = false;
    this.mutateCells(
      (list) => list.map((c) => (c.id === cellId ? { ...c, outputs: [] } : c)),
      false,
    );

    try {
      const result = await this.backend.executeCell(
        sess.sessionId,
        cellId,
        cell.source,
        (ev: NotebookStreamEventDto) => {
          if (ev.kind === 'statusChanged') {
            this.kernelState.set(ev.state);
          } else if (ev.kind === 'clearOutput') {
            if (ev.wait) {
              pendingClear = true;
            } else {
              this.mutateCells(
                (list) => list.map((c) => (c.id === cellId ? { ...c, outputs: [] } : c)),
                false,
              );
            }
          } else if (ev.kind === 'outputAppended') {
            this.mutateCells(
              (list) =>
                list.map((c) => {
                  if (c.id !== cellId) return c;
                  const base: readonly NotebookOutputDto[] = pendingClear ? [] : c.outputs;
                  return { ...c, outputs: [...base, ev.output] };
                }),
              false,
            );
            pendingClear = false;
          } else if (ev.kind === 'kernelError') {
            this.errorMessage.set(ev.message);
          }
        },
      );

      this.mutateCells((list) =>
        list.map((c) =>
          c.id === cellId
            ? {
                ...c,
                executionCount: result.executionCount ?? c.executionCount,
                outputs: result.outputs,
              }
            : c,
        ),
      );
      if (advance) {
        this.advanceSelection(cellId);
      }
      return result.status === 'ok';
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      this.kernelState.set('error');
      return false;
    } finally {
      this.runningCellId.set(null);
      if (this.kernelState() === 'busy') {
        this.kernelState.set('idle');
      }
    }
  }

  async runAllCells(): Promise<void> {
    const codeIds = this.cells()
      .filter((c) => c.cellType === 'code')
      .map((c) => c.id);
    for (const id of codeIds) {
      const ok = await this.runCell(id, false);
      if (!ok) break;
    }
  }

  async interruptKernel(): Promise<void> {
    const sess = this.session();
    if (!sess) return;
    try {
      await this.backend.interruptKernel(sess.sessionId);
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
    }
  }

  async restartKernel(): Promise<void> {
    const sess = this.session();
    if (!sess) return;
    this.kernelState.set('starting');
    try {
      const restarted = await this.backend.restartKernel(sess.sessionId);
      this.session.set(restarted);
      this.kernelState.set(restarted.state);
      this.runningCellId.set(null);
    } catch (err) {
      this.kernelState.set('error');
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
    }
  }

  async saveNotebook(): Promise<boolean> {
    const doc = this.document();
    const path = this.filePath();
    if (!doc || !path || this.readOnly()) return false;
    try {
      const res = await this.backend.saveNotebook(path, doc, doc.revision);
      this.document.set({ ...doc, revision: res.revision });
      this.dirty.set(false);
      const serialized = serializeNotebookJson({ ...doc, revision: res.revision });
      this.lastLoadedKey = `${path}::${serialized.length}::${serialized.slice(0, 64)}`;
      this.saved.emit(serialized);
      return true;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  private advanceSelection(cellId: string): void {
    const list = this.cells();
    const idx = list.findIndex((c) => c.id === cellId);
    if (idx >= 0 && idx + 1 < list.length) {
      this.selectedCellId.set(list[idx + 1].id);
    }
  }

  private mutateCells(
    updater: (cells: readonly NotebookCellDto[]) => readonly NotebookCellDto[],
    emitSource = true,
  ): void {
    const doc = this.document();
    if (!doc) return;
    const nextDoc: NotebookDocumentDto = {
      ...doc,
      cells: updater(doc.cells),
    };
    this.document.set(nextDoc);
    this.dirty.set(true);
    if (emitSource) {
      const serialized = serializeNotebookJson(nextDoc);
      this.lastLoadedKey = `${nextDoc.path}::${serialized.length}::${serialized.slice(0, 64)}`;
      this.sourceChange.emit(serialized);
    }
  }
}
