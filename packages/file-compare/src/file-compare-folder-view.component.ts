import { Component, computed, effect, inject, signal } from '@angular/core';
import {
  DataGridComponent,
  DcFileIconComponent,
  DcIconComponent,
  ICON_REGISTRY,
  resolveFileIcon,
} from '@dev-commander/ui-kit';
import {
  AreaIdent,
  AreaModelIf,
  CellRendererIf,
  ColumnDef,
  GeMouseEvent,
  RendererCleanupFnType,
  TableApi,
  TableFactory,
  TableModelIf,
  px120,
  px160,
  px80,
} from '@guiexpert/table';
import {
  FILE_COMPARE_HOST,
  FolderGridRow,
  createRegistrySvg,
  formatSize,
  formatStatusLabel,
  iconToneToCssVar,
  isFolderGridRow,
} from './file-compare.models';

/**
 * GuiExpert Table body cell renderer pairing crisp registry file/folder SVG icons with entry paths.
 */
class FolderPathCellRenderer implements CellRendererIf {
  render(
    cellDiv: HTMLDivElement,
    rowIndex: number,
    _columnIndex: number,
    _areaIdent: AreaIdent,
    areaModel: AreaModelIf,
    cellValue: unknown,
  ): RendererCleanupFnType | undefined {
    const rawRow: unknown = areaModel.getRowByIndex(rowIndex);
    const wrap = document.createElement('div');
    wrap.style.display = 'flex';
    wrap.style.alignItems = 'center';
    wrap.style.gap = '6px';
    wrap.style.height = '100%';
    wrap.style.overflow = 'hidden';
    wrap.style.whiteSpace = 'nowrap';

    const path = isFolderGridRow(rawRow)
      ? rawRow.entry.relPath
      : typeof cellValue === 'string'
        ? cellValue
        : String(cellValue ?? '');
    const isDir = isFolderGridRow(rawRow) ? rawRow.entry.isDir : false;
    const resolved = resolveFileIcon(path, isDir);
    const def = ICON_REGISTRY[resolved.icon] ?? ICON_REGISTRY.file;
    wrap.appendChild(createRegistrySvg(def.primitives, iconToneToCssVar(resolved.tone), 14));

    const label = document.createElement('span');
    label.textContent = path;
    label.style.overflow = 'hidden';
    label.style.textOverflow = 'ellipsis';
    label.style.color = 'var(--dc-text)';
    wrap.appendChild(label);

    cellDiv.replaceChildren(wrap);
    return undefined;
  }
}

@Component({
  selector: 'dc-file-compare-folder-view',
  imports: [DataGridComponent, DcFileIconComponent, DcIconComponent],
  host: { style: 'display: contents' },
  styleUrls: ['./file-compare-shared.css', './file-compare-folder-view.component.css'],
  template: `
    <!-- FOLDER COMPARE VIEW (GuiExpert Table) -->
    @if (fc.mode() === 'folder') {
      <div class="dc-fc-folder-bar">
        <label class="dc-fc-dir-input">
          <dc-icon name="folder" [size]="13" tone="muted" />
          <span>Left Dir</span>
          <input
            type="text"
            class="dc-fc-input"
            [value]="fc.leftDir()"
            (input)="fc.onDirInput('left', $event)"
          />
        </label>
        <label class="dc-fc-dir-input">
          <dc-icon name="folder" [size]="13" tone="muted" />
          <span>Right Dir</span>
          <input
            type="text"
            class="dc-fc-input"
            [value]="fc.rightDir()"
            (input)="fc.onDirInput('right', $event)"
          />
        </label>
        <label class="dc-fc-check">
          <input
            type="checkbox"
            [checked]="fc.folderUseSha256()"
            (change)="fc.toggleFolderSha256()"
          />
          <span>SHA-256</span>
        </label>
        <button
          type="button"
          class="dc-fc-btn primary"
          title="Refresh directory comparison"
          (click)="fc.refreshFolderCompare()"
        >
          <dc-icon name="refresh" [size]="13" />
          <span>Compare</span>
        </button>
      </div>

      <div class="dc-fc-filter-bar">
        <div class="dc-fc-chips" role="group" aria-label="Directory diff filter">
          @for (chip of fc.filterChips; track chip.value) {
            <button
              type="button"
              class="dc-fc-chip"
              [class.active]="fc.folderFilter() === chip.value"
              (click)="fc.setFolderFilter(chip.value)"
            >
              {{ chip.label }}
            </button>
          }
        </div>

        <div class="dc-fc-folder-actions">
          @if (fc.selectedFolderEntry(); as entry) {
            <span class="dc-fc-selected-entry" [title]="entry.relPath">
              <dc-file-icon [path]="entry.relPath" [isDir]="entry.isDir" [size]="14" />
              <span class="dc-fc-selected-entry-path">{{ entry.relPath }}</span>
            </span>
          }
          <button
            type="button"
            class="dc-fc-btn"
            [disabled]="!fc.selectedFolderEntry() || fc.selectedFolderEntry()?.isDir"
            (click)="fc.openSelectedFolderEntry()"
          >
            <dc-icon name="split-horizontal" [size]="13" />
            <span>Open Side-by-Side</span>
          </button>
          <button
            type="button"
            class="dc-fc-btn"
            aria-label="Sync selected entry left to right"
            title="Sync left to right"
            [disabled]="!fc.selectedFolderEntry()"
            (click)="fc.syncSelectedEntry('leftToRight')"
          >
            <span>Sync</span>
            <dc-icon name="arrow-right" [size]="12" />
          </button>
          <button
            type="button"
            class="dc-fc-btn"
            aria-label="Sync selected entry right to left"
            title="Sync right to left"
            [disabled]="!fc.selectedFolderEntry()"
            (click)="fc.syncSelectedEntry('rightToLeft')"
          >
            <dc-icon name="arrow-left" [size]="12" />
            <span>Sync</span>
          </button>
        </div>
      </div>

      <div class="dc-fc-grid-wrap">
        <dc-data-grid
          [tableModel]="folderTableModel()"
          [(tableApi)]="folderTableApi"
          ariaLabel="Folder comparison entries"
        />
      </div>
    }
  `,
})
export class FileCompareFolderViewComponent {
  readonly fc = inject(FILE_COMPARE_HOST);
  readonly folderTableApi = signal<TableApi | undefined>(undefined);
  private readonly folderPathRenderer = new FolderPathCellRenderer();

  readonly folderRows = computed<readonly FolderGridRow[]>(() =>
    this.fc.folderEntries().map((entry) => ({
      relPath: entry.relPath,
      statusLabel: formatStatusLabel(entry.status),
      leftSizeLabel: formatSize(entry.leftSize, entry.isDir),
      rightSizeLabel: formatSize(entry.rightSize, entry.isDir),
      hashStatus:
        entry.leftSha256 && entry.rightSha256
          ? entry.leftSha256 === entry.rightSha256
            ? 'SHA-256 Match'
            : 'SHA-256 Diff'
          : entry.leftSha256 || entry.rightSha256
            ? 'Single Side'
            : 'Metadata',
      entry,
    })),
  );

  readonly folderTableModel = computed<TableModelIf>(() =>
    TableFactory.createTableModel({
      rows: [...this.folderRows()],
      columnDefs: [
        ColumnDef.create({
          property: 'relPath',
          headerLabel: 'Relative Path',
          width: px160,
          bodyRenderer: this.folderPathRenderer,
        }),
        ColumnDef.create({ property: 'statusLabel', headerLabel: 'Status', width: px120 }),
        ColumnDef.create({ property: 'leftSizeLabel', headerLabel: 'Left Size', width: px80 }),
        ColumnDef.create({ property: 'rightSizeLabel', headerLabel: 'Right Size', width: px80 }),
        ColumnDef.create({ property: 'hashStatus', headerLabel: 'Compare Mode', width: px120 }),
      ],
    }),
  );

  constructor() {
    effect((onCleanup) => {
      const api = this.folderTableApi();
      if (!api) {
        return;
      }
      const unsubscribe = api.subscribe({
        onMouseClicked: (evt: GeMouseEvent) => {
          if (evt.areaIdent !== 'body' || evt.rowIndex < 0) {
            return;
          }
          const rows = this.folderRows();
          const row = rows[evt.rowIndex];
          if (!row) {
            return;
          }
          this.fc.selectedFolderEntry.set(row.entry);
          if (evt.clickCount === 2 && !row.entry.isDir) {
            void this.fc.openFolderEntryInSideBySide(row.entry);
          }
        },
      });
      onCleanup(() => unsubscribe());
    });
  }
}
