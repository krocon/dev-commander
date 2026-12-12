import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';
import {
  DataGridComponent,
  DcIconComponent,
  I18nService,
  ModalDialogComponent,
  handleRovingTablistKeydown,
} from '@dev-commander/ui-kit';
import { ColumnDef, TableFactory, TableModelIf, px100, px300, px80 } from '@guiexpert/table';
import { BranchKind, BranchRef, GIT_BACKEND_API } from './git-backend.api';
import {
  GIT_PICKER_ROW_HEIGHTS,
  GIT_PICKER_STYLES,
  GitBadgeCellRenderer,
  GitPickerGrid,
  gitErrorMessage,
} from './git-picker-grid.helper';

export type GitRefFilter = 'all' | BranchKind;

const FILTERS: readonly GitRefFilter[] = ['all', 'local', 'remote', 'tag'];
const KIND_ORDER: Readonly<Record<BranchKind, number>> = { local: 0, remote: 1, tag: 2 };

interface RefGridRow {
  readonly name: string;
  readonly kind: string;
  readonly hash: string;
  /** `HEAD` for the checked-out branch, otherwise empty. */
  readonly current: string;
  readonly ref: BranchRef;
}

const REF_PREFIXES: Readonly<Record<BranchKind, string>> = {
  local: 'refs/heads/',
  remote: 'refs/remotes/',
  tag: 'refs/tags/',
};

/**
 * Name of a branch or tag as shown to the user: the full ref without its `refs/heads/`,
 * `refs/remotes/` or `refs/tags/` prefix. Git's own short name is not used, because it turns a
 * branch and a tag of the same name into `heads/<name>` and `tags/<name>`; the type column tells
 * the two apart. The ref passed to Git is always `BranchRef.fullRef`.
 */
export function gitRefDisplayName(ref: Pick<BranchRef, 'name' | 'fullRef' | 'kind'>): string {
  const prefix = REF_PREFIXES[ref.kind];
  return ref.fullRef?.startsWith(prefix) ? ref.fullRef.slice(prefix.length) : ref.name;
}

/**
 * The ref to pass to Git: the full ref name. A remote workspace served by an older `dc-server`
 * reports no full name; the short name is the best that is known then.
 */
export function gitRefArgument(ref: Pick<BranchRef, 'name' | 'fullRef'>): string {
  return ref.fullRef || ref.name;
}

/**
 * Picker for `Git > Compare with Branch or Tag...`: lists local branches, remote branches and
 * tags and reports the chosen ref. Opening the comparison is up to the host.
 */
@Component({
  selector: 'dc-git-branch-tag-picker-dialog',
  imports: [DataGridComponent, DcIconComponent, ModalDialogComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('git.refPicker.title')"
      width="640px"
      (closed)="closed.emit()"
    >
      <div class="dc-gpk-body" role="group" tabindex="-1" (keydown)="grid.onKeydown($event)">
        <p class="dc-gpk-target" data-testid="git-ref-picker-target">
          <dc-icon [name]="isDir() ? 'folder' : 'file'" [size]="14" tone="accent" />
          <span>{{ targetLabel() }}</span>
        </p>
        <div class="dc-gpk-toolbar">
          <label class="dc-gpk-search">
            <dc-icon name="search" [size]="12" tone="muted" />
            <input
              type="search"
              class="dc-gpk-input"
              data-autofocus="true"
              data-testid="git-ref-picker-search"
              [attr.aria-label]="i18n.t('git.refPicker.searchAria')"
              [placeholder]="i18n.t('git.refPicker.searchPlaceholder')"
              [value]="query()"
              (input)="onQueryInput($event)"
            />
          </label>
          <div
            class="dc-grp-tabs"
            role="tablist"
            [attr.aria-label]="i18n.t('git.refPicker.tabsAria')"
            (keydown)="onTabsKeydown($event)"
          >
            @for (tab of tabs(); track tab.id) {
              <button
                type="button"
                role="tab"
                class="dc-grp-tab"
                [class.active]="filter() === tab.id"
                [attr.aria-selected]="filter() === tab.id"
                [attr.tabindex]="filter() === tab.id ? 0 : -1"
                [attr.data-filter]="tab.id"
                (click)="setFilter(tab.id)"
              >
                {{ tab.label }} <span class="dc-grp-tab-count">{{ tab.count }}</span>
              </button>
            }
          </div>
        </div>

        @if (headBranch(); as head) {
          <p class="dc-gpk-hint" data-testid="git-ref-picker-head">
            {{ i18n.t('git.refPicker.currentBranch', { name: head }) }}
          </p>
        }

        <div class="dc-gpk-grid" role="tabpanel">
          @if (loading()) {
            <p class="dc-gpk-state" role="status" data-testid="git-ref-picker-loading">
              {{ i18n.t('git.refPicker.loading') }}
            </p>
          } @else if (errorMessage(); as message) {
            <p class="dc-gpk-state dc-gpk-state-error" role="alert">{{ message }}</p>
          } @else if (refs().length === 0) {
            <p class="dc-gpk-state" data-testid="git-ref-picker-empty">
              {{ i18n.t('git.refPicker.empty') }}
            </p>
          } @else if (rows().length === 0) {
            <p class="dc-gpk-state" data-testid="git-ref-picker-no-match">
              {{ i18n.t('git.refPicker.noMatch') }}
            </p>
          } @else {
            <dc-data-grid
              [tableModel]="tableModel()"
              [tableOptions]="grid.options"
              [ariaLabel]="i18n.t('git.refPicker.gridAria')"
              [(tableApi)]="grid.api"
            />
          }
        </div>
      </div>

      <div dcModalFooter class="dc-gpk-footer">
        <button
          type="button"
          class="dc-gpk-btn"
          data-testid="git-ref-picker-cancel"
          (click)="closed.emit()"
        >
          {{ i18n.t('common.cancel') }}
        </button>
        <button
          type="button"
          class="dc-gpk-btn dc-gpk-btn-primary"
          data-testid="git-ref-picker-confirm"
          [disabled]="rows().length === 0"
          (click)="grid.confirm()"
        >
          {{ i18n.t('git.refPicker.confirm') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
  styles: [
    GIT_PICKER_STYLES,
    `
      .dc-grp-tabs {
        display: inline-flex;
        gap: 2px;
        padding: 2px;
        border: 1px solid var(--dc-border-subtle);
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-surface-alt);
      }

      .dc-grp-tab {
        display: inline-flex;
        align-items: center;
        gap: 5px;
        height: 22px;
        padding: 0 8px;
        border: none;
        border-radius: var(--dc-radius-sm);
        background: transparent;
        color: var(--dc-text-muted);
        font: inherit;
        font-size: 12px;
        cursor: pointer;
      }

      .dc-grp-tab:hover {
        background: var(--dc-bg-hover);
      }

      .dc-grp-tab.active {
        background: var(--dc-bg-selected);
        color: var(--dc-text);
        font-weight: 600;
      }

      .dc-grp-tab:focus-visible {
        outline: none;
        box-shadow: var(--dc-focus-ring);
      }

      .dc-grp-tab-count {
        font-size: 11px;
        color: var(--dc-text-muted);
      }
    `,
  ],
})
export class GitBranchTagPickerDialogComponent {
  private readonly backend = inject(GIT_BACKEND_API);
  readonly i18n = inject(I18nService);

  readonly open = input<boolean>(false);
  readonly repoPath = input.required<string>();
  readonly isDir = input<boolean>(false);
  /** Path as shown to the user. */
  readonly targetLabel = input<string>('');

  readonly refPicked = output<BranchRef>();
  readonly closed = output<void>();

  readonly query = signal<string>('');
  readonly filter = signal<GitRefFilter>('all');
  readonly loading = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  readonly refs = signal<readonly BranchRef[]>([]);
  private loadSeq = 0;
  private readonly headBadge = new GitBadgeCellRenderer(() => 'accent');

  /** Name of the checked-out local branch, `null` on a detached HEAD. */
  readonly headBranch = computed<string | null>(() => {
    const head = this.refs().find((ref) => ref.isHead && ref.kind === 'local');
    return head ? gitRefDisplayName(head) : null;
  });

  /** All refs grouped as Local, Remote, Tags and sorted by name within each group. */
  private readonly grouped = computed<readonly BranchRef[]>(() =>
    [...this.refs()].sort(
      (a, b) =>
        KIND_ORDER[a.kind] - KIND_ORDER[b.kind] ||
        gitRefDisplayName(a).localeCompare(gitRefDisplayName(b)),
    ),
  );

  private readonly searched = computed<readonly BranchRef[]>(() => {
    const needle = this.query().trim().toLowerCase();
    return this.grouped().filter(
      (ref) =>
        !needle ||
        gitRefDisplayName(ref).toLowerCase().includes(needle) ||
        ref.targetHash.toLowerCase().startsWith(needle),
    );
  });

  readonly tabs = computed(() => {
    const searched = this.searched();
    return FILTERS.map((id) => ({
      id,
      label: this.i18n.t(this.filterLabelKey(id)),
      count: id === 'all' ? searched.length : searched.filter((ref) => ref.kind === id).length,
    }));
  });

  readonly rows = computed<readonly RefGridRow[]>(() => {
    const filter = this.filter();
    return this.searched()
      .filter((ref) => filter === 'all' || ref.kind === filter)
      .map((ref) => ({
        name: gitRefDisplayName(ref),
        kind: this.i18n.t(this.kindLabelKey(ref.kind)),
        hash: ref.targetHash.slice(0, 7),
        current: ref.isHead ? 'HEAD' : '',
        ref,
      }));
  });

  readonly grid = new GitPickerGrid<RefGridRow>(this.rows, (picked) =>
    this.refPicked.emit(picked.ref),
  );

  readonly tableModel = computed<TableModelIf>(() =>
    TableFactory.createTableModel({
      rows: [...this.rows()],
      defaultRowHeights: GIT_PICKER_ROW_HEIGHTS,
      columnDefs: [
        ColumnDef.create({
          property: 'name',
          headerLabel: this.i18n.t('git.refPicker.col.name'),
          width: px300,
        }),
        ColumnDef.create({
          property: 'current',
          headerLabel: this.i18n.t('git.refPicker.col.current'),
          width: px80,
          bodyRenderer: this.headBadge,
        }),
        ColumnDef.create({
          property: 'kind',
          headerLabel: this.i18n.t('git.refPicker.col.type'),
          width: px100,
        }),
        ColumnDef.create({
          property: 'hash',
          headerLabel: this.i18n.t('git.refPicker.col.hash'),
          width: px80,
        }),
      ],
    }),
  );

  constructor() {
    effect(() => {
      const repo = this.repoPath();
      if (!this.open()) {
        return;
      }
      untracked(() => {
        this.query.set('');
        this.filter.set('all');
        this.grid.select(0);
        void this.load(repo);
      });
    });
  }

  onQueryInput(event: Event): void {
    this.query.set((event.target as HTMLInputElement).value);
    this.grid.selectedIndex.set(0);
  }

  setFilter(filter: GitRefFilter): void {
    this.filter.set(filter);
    this.grid.selectedIndex.set(0);
  }

  onTabsKeydown(event: KeyboardEvent): void {
    handleRovingTablistKeydown(event, FILTERS, this.filter(), (next) => this.setFilter(next));
  }

  private filterLabelKey(filter: GitRefFilter): string {
    switch (filter) {
      case 'local':
        return 'git.refPicker.tab.local';
      case 'remote':
        return 'git.refPicker.tab.remote';
      case 'tag':
        return 'git.refPicker.tab.tags';
      default:
        return 'git.refPicker.tab.all';
    }
  }

  private kindLabelKey(kind: BranchKind): string {
    switch (kind) {
      case 'local':
        return 'git.refPicker.kind.local';
      case 'remote':
        return 'git.refPicker.kind.remote';
      default:
        return 'git.refPicker.kind.tag';
    }
  }

  private async load(repoPath: string): Promise<void> {
    const seq = ++this.loadSeq;
    this.loading.set(true);
    this.errorMessage.set(null);
    try {
      const refs = await this.backend.listBranchesAndTags(repoPath);
      if (seq === this.loadSeq) {
        this.refs.set(refs);
      }
    } catch (err: unknown) {
      if (seq === this.loadSeq) {
        this.refs.set([]);
        this.errorMessage.set(gitErrorMessage(err));
      }
    } finally {
      if (seq === this.loadSeq) {
        this.loading.set(false);
      }
    }
  }
}
