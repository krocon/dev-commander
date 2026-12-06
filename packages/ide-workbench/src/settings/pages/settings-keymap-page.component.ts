import { Component, computed, effect, inject, signal } from '@angular/core';
import {
  ACTION_CATEGORIES,
  ActionCatalogService,
  ActionCategory,
  DataGridComponent,
  KeymapProfileId,
  KeyboardDispatcherService,
  eventToStroke,
  normalizeChord,
} from '@dev-commander/ui-kit';
import {
  ColumnDef,
  GeMouseEvent,
  SelectionModel,
  TableApi,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px140,
  px220,
  px90,
} from '@guiexpert/table';
import { SettingsStoreService } from '../settings-store.service';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

interface KeymapRow {
  readonly actionId: string;
  readonly title: string;
  readonly category: ActionCategory;
  readonly when: string;
  readonly shortcut: string;
  readonly isCustom: boolean;
}

const KEYMAP_PROFILES: readonly { readonly id: KeymapProfileId; readonly label: string }[] = [
  { id: 'webstorm-macos', label: 'macOS (WebStorm)' },
  { id: 'webstorm-win-linux', label: 'Windows / Linux (WebStorm)' },
  { id: 'vscode', label: 'VS Code' },
];

@Component({
  selector: 'dc-settings-keymap-page',
  imports: [DataGridComponent],
  template: `
    <div class="dc-page dc-keymap-page">
      <div class="dc-keymap-toolbar">
        <div class="dc-row-inline">
          <label class="dc-label-inline" for="dc-keymap-profile">Keymap:</label>
          <select
            id="dc-keymap-profile"
            class="dc-select"
            [value]="draft().keymap.activeProfile"
            (change)="onProfileChange($event)"
          >
            @for (prof of keymapProfiles; track prof.id) {
              <option [value]="prof.id" [selected]="prof.id === draft().keymap.activeProfile">
                {{ prof.label }}
              </option>
            }
          </select>

          <label class="dc-label-inline" for="dc-keymap-category">Category:</label>
          <select
            id="dc-keymap-category"
            class="dc-select dc-select-sm"
            [value]="categoryFilter()"
            (change)="onCategoryChange($event)"
          >
            <option value="ALL">All Categories</option>
            @for (cat of actionCategories; track cat) {
              <option [value]="cat">{{ cat }}</option>
            }
          </select>

          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            (click)="store.resetKeymapOverrides()"
          >
            Reset Overrides
          </button>
        </div>

        <div class="dc-row-inline">
          <label class="dc-sr-only" for="dc-keymap-search"
            >Filter actions by name or shortcut</label
          >
          <input
            id="dc-keymap-search"
            type="search"
            class="dc-input dc-keymap-search"
            [placeholder]="
              filterByShortcut()
                ? 'Press keys to filter by shortcut...'
                : 'Filter by action name or shortcut...'
            "
            [value]="filterQuery()"
            (input)="onSearchInput($event)"
            (keydown)="onSearchKeydown($event)"
          />
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [class.dc-btn-active]="filterByShortcut()"
            [attr.aria-pressed]="filterByShortcut()"
            (click)="filterByShortcut.update((v) => !v)"
          >
            Find Shortcut
          </button>
          @if (filterQuery()) {
            <button
              type="button"
              class="dc-btn-subtle dc-btn-compact"
              (click)="filterQuery.set('')"
            >
              Clear
            </button>
          }
        </div>
      </div>

      <div class="dc-keymap-grid-wrap">
        @if (filteredRows().length === 0) {
          <div class="dc-empty-state">No actions match the current keymap filter.</div>
        } @else {
          <dc-data-grid
            [tableModel]="tableModel()"
            [tableOptions]="tableOptions"
            [(tableApi)]="tableApi"
            ariaLabel="Keymap actions and shortcuts"
          />
        }
      </div>

      <div class="dc-keymap-editor" aria-label="Edit selected shortcut">
        <div class="dc-row-inline">
          <label class="dc-label-inline" for="dc-keymap-action-select">Action:</label>
          <select
            id="dc-keymap-action-select"
            class="dc-select"
            [value]="selectedActionId() ?? ''"
            (change)="onActionSelect($event)"
          >
            @for (row of filteredRows(); track row.actionId) {
              <option [value]="row.actionId">
                {{ row.category }}: {{ row.title }} ({{ row.shortcut || 'unassigned' }})
              </option>
            }
          </select>
        </div>

        <div class="dc-row-inline">
          <label class="dc-label-inline" for="dc-keymap-chord-input">Shortcut:</label>
          <input
            id="dc-keymap-chord-input"
            type="text"
            class="dc-input dc-chord-input"
            placeholder="Click & press key combination (e.g. Shift+Cmd+K)"
            [value]="shortcutDraft()"
            (input)="shortcutDraft.set(inputVal($event))"
            (keydown)="onCaptureShortcut($event)"
          />
          <button
            type="button"
            class="dc-btn-primary dc-btn-compact"
            [disabled]="!selectedActionId() || !shortcutDraft().trim()"
            (click)="assignSelected()"
          >
            Assign
          </button>
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="!selectedActionId()"
            (click)="unassignSelected()"
          >
            Clear
          </button>
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="!selectedActionId()"
            (click)="resetSelected()"
          >
            Default
          </button>
        </div>
      </div>

      @if (conflicts().length > 0) {
        <div class="dc-conflict-bar" role="alert" aria-live="polite">
          <strong class="dc-conflict-heading">
            Warning: {{ conflicts().length }} shortcut
            {{ conflicts().length === 1 ? 'conflict' : 'conflicts' }} detected:
          </strong>
          <div class="dc-conflict-list">
            @for (conflict of conflicts().slice(0, 4); track conflict.shortcut) {
              <button
                type="button"
                class="dc-conflict-pill"
                (click)="filterByConflict(conflict.shortcut)"
              >
                {{ conflict.shortcut }} - {{ conflict.message }}
              </button>
            }
          </div>
        </div>
      }
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      :host {
        display: flex;
        flex-direction: column;
        flex: 1 1 auto;
        height: 100%;
        min-height: 0;
        overflow: hidden;
      }

      .dc-keymap-page {
        flex: 1 1 auto;
        height: 100%;
        min-height: 0;
        display: flex;
        flex-direction: column;
        overflow: hidden;
      }

      .dc-keymap-toolbar {
        display: flex;
        flex-direction: column;
        gap: 8px;
      }

      .dc-keymap-search {
        flex: 1;
        min-width: 200px;
      }

      .dc-keymap-grid-wrap {
        flex: 1 1 auto;
        min-height: 120px;
        border: 1px solid var(--dc-border);
        border-radius: var(--dc-radius-sm);
        overflow: hidden;
        background: var(--dc-bg-surface);
      }

      .dc-keymap-editor {
        display: flex;
        flex-direction: column;
        gap: 8px;
        padding: 8px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface-alt);
      }

      .dc-chord-input {
        flex: 1;
        min-width: 180px;
        font-family: var(--dc-font-mono);
      }

      .dc-conflict-bar {
        display: flex;
        flex-direction: column;
        gap: 6px;
        padding: 8px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-warning);
        background: color-mix(in oklab, var(--dc-warning) 14%, transparent);
      }

      .dc-conflict-heading {
        font-size: 12px;
        color: var(--dc-text);
      }

      .dc-conflict-list {
        display: flex;
        flex-wrap: wrap;
        gap: 6px;
      }

      .dc-conflict-pill {
        padding: 3px 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-warning);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        font-size: 11px;
        cursor: pointer;
      }

      .dc-empty-state {
        padding: 20px;
        text-align: center;
        color: var(--dc-text-muted);
      }
    `,
  ],
})
export class SettingsKeymapPageComponent {
  readonly store = inject(SettingsStoreService);
  private readonly actionCatalog = inject(ActionCatalogService);
  private readonly keyboardDispatcher = inject(KeyboardDispatcherService);

  readonly draft = this.store.draft;
  readonly keymapProfiles = KEYMAP_PROFILES;
  readonly actionCategories = ACTION_CATEGORIES;
  readonly conflicts = this.keyboardDispatcher.conflicts;

  readonly categoryFilter = signal<ActionCategory | 'ALL'>('ALL');
  readonly filterQuery = signal<string>('');
  readonly filterByShortcut = signal<boolean>(false);
  readonly selectedActionId = signal<string | null>(null);
  readonly shortcutDraft = signal<string>('');
  readonly tableApi = signal<TableApi | undefined>(undefined);

  readonly filteredRows = computed<readonly KeymapRow[]>(() => {
    const keymap = this.draft().keymap;
    const cat = this.categoryFilter();
    const query = this.filterQuery().trim().toLowerCase();
    const byShortcut = this.filterByShortcut();

    const rows: KeymapRow[] = [];
    for (const action of this.actionCatalog.actions()) {
      if (cat !== 'ALL' && action.category !== cat) {
        continue;
      }
      const override = keymap.overrides[action.id];
      const raw =
        override !== undefined ? override : (action.shortcuts[keymap.activeProfile] ?? '');
      const shortcut = normalizeChord(raw);
      if (query) {
        const hay = byShortcut
          ? shortcut.toLowerCase()
          : `${action.title} ${action.category} ${action.id} ${shortcut}`.toLowerCase();
        if (!hay.includes(query)) {
          continue;
        }
      }
      rows.push({
        actionId: action.id,
        title: action.title,
        category: action.category,
        when: action.when,
        shortcut,
        isCustom: override !== undefined,
      });
    }
    return rows;
  });

  readonly tableOptions: TableOptions = {
    ...new TableOptions(),
    getSelectionModel: () => new SelectionModel('row', 'single'),
  };

  readonly tableModel = computed<TableModelIf>(() =>
    TableFactory.createTableModel({
      rows: [...this.filteredRows()],
      columnDefs: [
        ColumnDef.create({ property: 'title', headerLabel: 'Action', width: px220 }),
        ColumnDef.create({ property: 'category', headerLabel: 'Category', width: px100 }),
        ColumnDef.create({ property: 'when', headerLabel: 'Context', width: px90 }),
        ColumnDef.create({ property: 'shortcut', headerLabel: 'Shortcut', width: px140 }),
      ],
    }),
  );

  constructor() {
    effect(() => {
      const rows = this.filteredRows();
      const currentId = this.selectedActionId();
      if (rows.length === 0) {
        if (currentId !== null) {
          this.selectedActionId.set(null);
          this.shortcutDraft.set('');
        }
        return;
      }
      const match = rows.find((r) => r.actionId === currentId);
      if (!match) {
        this.selectAction(rows[0].actionId);
      }
    });

    effect((onCleanup) => {
      const api = this.tableApi();
      if (!api) {
        return;
      }
      const unsubscribe = api.subscribe({
        onMouseClicked: (evt: GeMouseEvent) => {
          if (evt.areaIdent !== 'body' || evt.rowIndex < 0) {
            return;
          }
          const row = this.filteredRows()[evt.rowIndex];
          if (row) {
            this.selectAction(row.actionId);
          }
        },
      });
      onCleanup(() => {
        if (typeof unsubscribe === 'function') {
          unsubscribe();
        }
      });
    });
  }

  inputVal(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  onProfileChange(event: Event): void {
    this.store.patchKeymap({
      activeProfile: (event.target as HTMLSelectElement).value as KeymapProfileId,
    });
  }

  onCategoryChange(event: Event): void {
    this.categoryFilter.set((event.target as HTMLSelectElement).value as ActionCategory | 'ALL');
  }

  onSearchInput(event: Event): void {
    if (!this.filterByShortcut()) {
      this.filterQuery.set((event.target as HTMLInputElement).value);
    }
  }

  onSearchKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      if (this.filterQuery().length > 0 || this.filterByShortcut()) {
        event.preventDefault();
        event.stopPropagation();
        this.filterQuery.set('');
        this.filterByShortcut.set(false);
      }
      return;
    }
    if (!this.filterByShortcut()) {
      return;
    }
    const stroke = eventToStroke(event);
    if (stroke) {
      event.preventDefault();
      this.filterQuery.set(stroke);
    }
  }

  filterByConflict(shortcut: string): void {
    this.filterByShortcut.set(true);
    this.filterQuery.set(shortcut);
  }

  onActionSelect(event: Event): void {
    const id = (event.target as HTMLSelectElement).value;
    if (id) {
      this.selectAction(id);
    }
  }

  onCaptureShortcut(event: KeyboardEvent): void {
    if (event.key === 'Tab' || event.key === 'Escape' || event.key === 'Enter') {
      return;
    }
    const stroke = eventToStroke(event);
    if (stroke) {
      event.preventDefault();
      this.shortcutDraft.set(stroke);
    }
  }

  assignSelected(): void {
    const id = this.selectedActionId();
    const chord = this.shortcutDraft().trim();
    if (id && chord) {
      this.store.setKeymapOverride(id, chord);
    }
  }

  unassignSelected(): void {
    const id = this.selectedActionId();
    if (id) {
      this.store.setKeymapOverride(id, '');
      this.shortcutDraft.set('');
    }
  }

  resetSelected(): void {
    const id = this.selectedActionId();
    if (id) {
      this.store.clearKeymapOverride(id);
      const row = this.filteredRows().find((r) => r.actionId === id);
      this.shortcutDraft.set(row?.shortcut ?? '');
    }
  }

  private selectAction(actionId: string): void {
    this.selectedActionId.set(actionId);
    const row = this.filteredRows().find((r) => r.actionId === actionId);
    this.shortcutDraft.set(row?.shortcut ?? '');
  }
}
