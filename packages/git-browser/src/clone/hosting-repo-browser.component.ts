import {
  Component,
  ElementRef,
  OnDestroy,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { DataGridComponent, DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import {
  AreaIdent,
  AreaModelIf,
  CellRendererIf,
  ColumnDef,
  RendererCleanupFnType,
  TableFactory,
  TableModelIf,
  px110,
  px130,
  px200,
  px220,
} from '@guiexpert/table';
import { GIT_BACKEND_API } from '../git-backend.token';
import {
  GIT_PICKER_ROW_HEIGHTS,
  GitPickerGrid,
  formatGitTimestamp,
} from '../git-picker-grid.helper';
import type { RemoteRepositorySummary, VcsAccount, VcsHostingProvider } from './git-hosting.api';
import { HostingAccountsManagerComponent } from './hosting-accounts-manager.component';
import {
  HostingErrorInfo,
  formatRateLimitResetTime,
  hostingErrorInfo,
} from './hosting-accounts.models';

export interface SelectedHostedRepository {
  readonly repo: RemoteRepositorySummary;
  readonly url: string;
  readonly accountId: string | null;
}

interface RepoGridRow {
  readonly fullName: string;
  readonly status: string;
  readonly description: string;
  readonly updated: string;
  readonly repo: RemoteRepositorySummary;
}

const SEARCH_DEBOUNCE_MS = 250;

/** Renders comma-separated repository status labels (`Private`, `Fork`, `Archived`) as styled badges. */
class RepoStatusBadgeCellRenderer implements CellRendererIf {
  render(
    cellDiv: HTMLDivElement,
    _rowIndex: number,
    _columnIndex: number,
    _areaIdent: AreaIdent,
    _areaModel: AreaModelIf,
    cellValue: unknown,
  ): RendererCleanupFnType | undefined {
    const raw = typeof cellValue === 'string' ? cellValue.trim() : '';
    if (!raw) {
      cellDiv.replaceChildren();
      return undefined;
    }
    const wrap = document.createElement('div');
    wrap.style.display = 'flex';
    wrap.style.alignItems = 'center';
    wrap.style.gap = '4px';
    wrap.style.height = '100%';
    wrap.style.paddingLeft = '6px';
    for (const label of raw
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)) {
      const badge = document.createElement('span');
      badge.textContent = label;
      badge.className = 'dc-hosting-badge';
      wrap.appendChild(badge);
    }
    cellDiv.replaceChildren(wrap);
    return undefined;
  }
}

const STATUS_BADGE_RENDERER = new RepoStatusBadgeCellRenderer();

/**
 * Hosting repository browser inside `Clone Repository` (Prompt 035).
 *
 * Reuses `HostingAccountsManagerComponent` (`mode="compact"`) for account controls, provides
 * debounced search + instant client filter, `HTTPS | SSH` toggle, accessible `aria-live="polite"`
 * status announcements, and a GuiExpert Table (`<dc-data-grid>`) with keyboard navigation,
 * pagination, and explicit loading / empty / error / rate-limit states.
 */
@Component({
  selector: 'dc-hosting-repo-browser',
  imports: [DataGridComponent, DcIconComponent, HostingAccountsManagerComponent],
  styleUrls: [
    './clone-repository-dialog.component.css',
    './clone-fields.css',
    './hosting-styles.css',
  ],
  template: `
    <div
      class="dc-hosting-box"
      data-testid="hosting-repo-browser"
      (keydown)="onContainerKeydown($event)"
    >
      <dc-hosting-accounts-manager
        mode="compact"
        [provider]="provider()"
        [externalAccounts]="accounts()"
        [selectedAccountId]="selectedAccountId()"
        [busy]="busy()"
        [refreshDisabled]="loading()"
        (refreshRequested)="refresh()"
        (addAccountRequested)="addAccountRequested.emit()"
        (reloginRequested)="reloginRequested.emit($event)"
        (accountUpdated)="accountUpdated.emit($event)"
        (accountRemoved)="accountRemoved.emit($event)"
      />

      <div class="dc-hosting-toolbar">
        <search class="dc-hosting-search">
          <dc-icon name="search" [size]="12" tone="muted" />
          <input
            #searchInput
            type="search"
            class="dc-hosting-search-input"
            data-autofocus="true"
            data-testid="hosting-repo-search"
            [attr.aria-label]="i18n.t('clone.hosting.searchAria')"
            [placeholder]="i18n.t('clone.hosting.searchPlaceholder')"
            [value]="query()"
            [disabled]="busy()"
            (input)="onQueryInput($event)"
          />
        </search>

        <div
          class="dc-hosting-segmented"
          role="group"
          [attr.aria-label]="i18n.t('clone.hosting.protocolAria')"
        >
          <button
            type="button"
            class="dc-hosting-seg-btn"
            data-testid="hosting-protocol-https"
            [attr.aria-pressed]="protocol() === 'https' ? 'true' : 'false'"
            [disabled]="busy()"
            (click)="setProtocol('https')"
          >
            {{ i18n.t('clone.hosting.protocolHttps') }}
          </button>
          <button
            type="button"
            class="dc-hosting-seg-btn"
            data-testid="hosting-protocol-ssh"
            [attr.aria-pressed]="protocol() === 'ssh' ? 'true' : 'false'"
            [disabled]="busy()"
            (click)="setProtocol('ssh')"
          >
            {{ i18n.t('clone.hosting.protocolSsh') }}
          </button>
        </div>
      </div>

      <div
        class="dc-clone-sr-only"
        role="status"
        aria-live="polite"
        aria-atomic="true"
        data-testid="hosting-repos-live"
      >
        {{ statusAnnouncement() }}
      </div>

      <div #gridWrap class="dc-hosting-grid-wrap">
        @if (loading() && items().length === 0) {
          <div class="dc-hosting-state" role="status" data-testid="hosting-repos-loading">
            <dc-icon name="spinner" [size]="16" />
            <span>{{ i18n.t('clone.hosting.loadingRepos') }}</span>
          </div>
        } @else if (error(); as err) {
          <div
            class="dc-hosting-state dc-hosting-state-error"
            role="alert"
            data-testid="hosting-repos-error"
          >
            <dc-icon name="error" [size]="16" tone="danger" />
            <span>{{ formatError(err) }}</span>
            <div class="dc-hosting-btn-row">
              <button
                type="button"
                class="dc-clone-btn dc-hosting-btn-sm"
                data-testid="hosting-repos-retry"
                (click)="refresh()"
              >
                {{ i18n.t('clone.hosting.retry') }}
              </button>
              @if (needsReloginError(err) && activeAccount(); as acc) {
                <button
                  type="button"
                  class="dc-clone-btn dc-clone-btn-primary dc-hosting-btn-sm"
                  data-testid="hosting-error-relogin"
                  (click)="reloginRequested.emit(acc)"
                >
                  {{ i18n.t('clone.hosting.logInAgain') }}
                </button>
              }
            </div>
          </div>
        } @else if (filteredRows().length === 0 && query().trim().length > 0) {
          <div class="dc-hosting-state" data-testid="hosting-repos-empty-search">
            <span>{{ i18n.t('clone.hosting.emptySearch', { query: query().trim() }) }}</span>
          </div>
        } @else if (items().length === 0) {
          <div class="dc-hosting-state" data-testid="hosting-repos-empty">
            <span>{{ i18n.t('clone.hosting.emptyRepos') }}</span>
          </div>
        } @else {
          <dc-data-grid
            [tableModel]="tableModel()"
            [tableOptions]="grid.options"
            [ariaLabel]="i18n.t('clone.hosting.tableAria')"
            [(tableApi)]="grid.api"
          />
        }
      </div>

      @if (selectedRepoBadges().length > 0) {
        <div class="dc-hosting-identity" data-testid="hosting-selected-repo-badges">
          @for (badge of selectedRepoBadges(); track badge) {
            <span class="dc-hosting-badge">{{ badge }}</span>
          }
        </div>
      }

      @if (sshWarningVisible()) {
        <p class="dc-clone-msg dc-clone-msg-warning" data-testid="hosting-ssh-unavailable">
          {{ i18n.t('clone.hosting.sshUnavailable') }}
        </p>
      }

      @if (hasMore()) {
        <div class="dc-hosting-load-more">
          <button
            type="button"
            class="dc-clone-btn dc-hosting-btn-sm"
            data-testid="hosting-load-more"
            [disabled]="loadingMore() || busy()"
            (click)="loadMore()"
          >
            {{
              loadingMore() ? i18n.t('clone.hosting.loadingMore') : i18n.t('clone.hosting.loadMore')
            }}
          </button>
        </div>
      }
    </div>
  `,
})
export class HostingRepoBrowserComponent implements OnDestroy {
  readonly i18n = inject(I18nService);
  private readonly backend = inject(GIT_BACKEND_API);

  readonly provider = input.required<VcsHostingProvider>();
  readonly accounts = input.required<readonly VcsAccount[]>();
  readonly selectedAccountId = input<string | null>(null);
  readonly defaultProtocol = input<'https' | 'ssh'>('https');
  readonly busy = input(false);

  readonly repositorySelected = output<SelectedHostedRepository>();
  readonly cloneRequested = output<void>();
  readonly addAccountRequested = output<void>();
  readonly reloginRequested = output<VcsAccount>();
  readonly accountUpdated = output<VcsAccount>();
  readonly accountRemoved = output<string>();

  readonly query = signal('');
  readonly protocol = signal<'https' | 'ssh'>('https');
  readonly items = signal<readonly RemoteRepositorySummary[]>([]);
  readonly loading = signal(false);
  readonly loadingMore = signal(false);
  readonly hasLoadedOnce = signal(false);
  readonly error = signal<HostingErrorInfo | null>(null);
  /** Next cursor per account ID for pagination across one or all accounts of this provider. */
  private readonly cursorsByAccount = signal<Readonly<Record<string, string | null>>>({});

  private searchTimer: ReturnType<typeof setTimeout> | null = null;
  private requestSeq = 0;
  private protocolInitialized = false;

  private readonly searchInputEl = viewChild<ElementRef<HTMLInputElement>>('searchInput');
  private readonly gridWrapEl = viewChild<ElementRef<HTMLElement>>('gridWrap');

  readonly activeAccounts = computed<readonly VcsAccount[]>(() => {
    const filterId = this.selectedAccountId();
    const list = this.accounts();
    if (filterId) {
      const match = list.find((a) => a.id === filterId);
      return match ? [match] : list;
    }
    return list;
  });

  readonly activeAccount = computed<VcsAccount | null>(() => {
    const active = this.activeAccounts();
    return active.length === 1 ? active[0] : null;
  });

  readonly hasMore = computed(() =>
    Object.values(this.cursorsByAccount()).some((c) => typeof c === 'string' && c.length > 0),
  );

  readonly filteredRows = computed<readonly RepoGridRow[]>(() => {
    const needle = this.query().trim().toLowerCase();
    const source = this.items();
    const matching = needle
      ? source.filter(
          (r) =>
            r.fullName.toLowerCase().includes(needle) ||
            (r.description ?? '').toLowerCase().includes(needle),
        )
      : source;
    return matching.map((repo) => {
      const badges: string[] = [];
      if (repo.isPrivate) badges.push(this.i18n.t('clone.hosting.badge.private'));
      if (repo.isFork) badges.push(this.i18n.t('clone.hosting.badge.fork'));
      if (repo.isArchived) badges.push(this.i18n.t('clone.hosting.badge.archived'));
      return {
        fullName: repo.fullName,
        status: badges.join(', '),
        description: repo.description ?? '',
        updated: formatGitTimestamp(repo.updatedAt ?? ''),
        repo,
      };
    });
  });

  readonly statusAnnouncement = computed<string>(() => {
    if (this.loading()) {
      return this.i18n.t('clone.hosting.loadingRepos');
    }
    const err = this.error();
    if (err) {
      return this.formatError(err);
    }
    if (!this.hasLoadedOnce()) {
      return '';
    }
    const trimmedQuery = this.query().trim();
    const count = this.filteredRows().length;
    if (trimmedQuery.length > 0) {
      if (count === 0) {
        return this.i18n.t('clone.hosting.emptySearch', { query: trimmedQuery });
      }
      return count === 1
        ? this.i18n.t('clone.hosting.liveSearchMatchOne', { query: trimmedQuery })
        : this.i18n.t('clone.hosting.liveSearchMatches', {
            count: String(count),
            query: trimmedQuery,
          });
    }
    if (count === 0) {
      return this.i18n.t('clone.hosting.emptyRepos');
    }
    return count === 1
      ? this.i18n.t('clone.hosting.liveLoadedOne')
      : this.i18n.t('clone.hosting.liveLoadedCount', { count: String(count) });
  });

  readonly grid = new GitPickerGrid<RepoGridRow>(
    this.filteredRows,
    (row) => {
      if (!this.busy()) {
        this.emitSelection(row.repo, this.protocol());
        this.cloneRequested.emit();
      }
    },
    false,
  );

  readonly tableModel = computed<TableModelIf>(() => {
    const rows = this.filteredRows();
    const columnDefs = [
      ColumnDef.create({
        property: 'fullName',
        headerLabel: this.i18n.t('clone.hosting.col.repository'),
        width: px220,
      }),
      ColumnDef.create({
        property: 'status',
        headerLabel: this.i18n.t('clone.hosting.col.visibility'),
        width: px110,
        bodyRenderer: STATUS_BADGE_RENDERER,
      }),
      ColumnDef.create({
        property: 'description',
        headerLabel: this.i18n.t('clone.hosting.col.description'),
        width: px200,
      }),
      ColumnDef.create({
        property: 'updated',
        headerLabel: this.i18n.t('clone.hosting.col.updated'),
        width: px130,
      }),
    ];
    return TableFactory.createTableModel({
      rows: [...rows],
      defaultRowHeights: GIT_PICKER_ROW_HEIGHTS,
      columnDefs,
    });
  });

  readonly selectedRepoBadges = computed<readonly string[]>(() => {
    const row = this.grid.selected();
    if (!row || !row.status) {
      return [];
    }
    return row.status
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean);
  });

  readonly sshWarningVisible = computed(() => {
    const row = this.grid.selected();
    return this.protocol() === 'ssh' && Boolean(row && !row.repo.cloneUrlSsh);
  });

  constructor() {
    // Initialize protocol from settings once (or when defaultProtocol changes while untouched).
    effect(() => {
      const def = this.defaultProtocol();
      untracked(() => {
        if (!this.protocolInitialized) {
          this.protocol.set(def);
          this.protocolInitialized = true;
        }
      });
    });

    // Reload repositories whenever provider or active account filter changes.
    effect(() => {
      const targets = this.activeAccounts();
      const targetKey = targets.map((a) => a.id).join('|');
      untracked(() => {
        if (targetKey) {
          void this.fetchPage(this.query().trim() || null, false);
        } else {
          this.items.set([]);
          this.cursorsByAccount.set({});
          this.hasLoadedOnce.set(false);
        }
      });
    });

    // Emit the currently selected repository URL whenever row selection or protocol changes.
    effect(() => {
      const row = this.grid.selected();
      const proto = this.protocol();
      if (!row) {
        return;
      }
      untracked(() => this.emitSelection(row.repo, proto));
    });

    // Attach infinite-scroll near-bottom listener on the GuiExpert scroll viewport.
    effect((onCleanup) => {
      this.grid.api();
      this.filteredRows();
      const wrap = this.gridWrapEl()?.nativeElement;
      if (!wrap) {
        return;
      }
      const viewport = wrap.querySelector<HTMLElement>('.ge-table-scroll-viewport');
      if (!viewport) {
        return;
      }
      const onScroll = () => {
        if (
          this.hasMore() &&
          !this.loadingMore() &&
          !this.loading() &&
          viewport.scrollTop + viewport.clientHeight >= viewport.scrollHeight - 48
        ) {
          void this.loadMore();
        }
      };
      viewport.addEventListener('scroll', onScroll, { passive: true });
      onCleanup(() => viewport.removeEventListener('scroll', onScroll));
    });
  }

  ngOnDestroy(): void {
    if (this.searchTimer !== null) {
      clearTimeout(this.searchTimer);
      this.searchTimer = null;
    }
  }

  focusSearch(): void {
    this.searchInputEl()?.nativeElement.focus();
  }

  onQueryInput(event: Event): void {
    const val = (event.target as HTMLInputElement).value;
    this.query.set(val);
    if (this.searchTimer !== null) {
      clearTimeout(this.searchTimer);
    }
    this.searchTimer = setTimeout(() => {
      this.searchTimer = null;
      void this.fetchPage(this.query().trim() || null, false);
    }, SEARCH_DEBOUNCE_MS);
  }

  setProtocol(next: 'https' | 'ssh'): void {
    this.protocol.set(next);
  }

  onContainerKeydown(event: KeyboardEvent): void {
    if (this.busy()) {
      return;
    }
    this.grid.onKeydown(event);
  }

  refresh(): void {
    void this.fetchPage(this.query().trim() || null, false);
  }

  async loadMore(): Promise<void> {
    if (!this.hasMore() || this.loadingMore() || this.loading()) {
      return;
    }
    await this.fetchPage(this.query().trim() || null, true);
  }

  needsReloginError(err: HostingErrorInfo): boolean {
    return (
      err.kind === 'unauthorized' || err.kind === 'insufficientScope' || err.kind === 'ssoRequired'
    );
  }

  formatError(err: HostingErrorInfo): string {
    if (err.kind === 'rateLimited' && err.rateLimitResetAt) {
      return this.i18n.t('clone.hosting.rateLimitedUntil', {
        time: formatRateLimitResetTime(err.rateLimitResetAt),
      });
    }
    if (err.messageKey) {
      const translated = this.i18n.t(err.messageKey, { detail: err.detail });
      if (translated !== err.messageKey) {
        return translated;
      }
    }
    return err.detail;
  }

  private emitSelection(repo: RemoteRepositorySummary, protocol: 'https' | 'ssh'): void {
    const useSsh = protocol === 'ssh' && Boolean(repo.cloneUrlSsh);
    const url = useSsh ? (repo.cloneUrlSsh ?? '') : (repo.cloneUrlHttps ?? repo.cloneUrlSsh ?? '');
    if (!url) {
      return;
    }
    this.repositorySelected.emit({
      repo,
      url,
      accountId: useSsh ? null : repo.accountId,
    });
  }

  private async fetchPage(searchQuery: string | null, append: boolean): Promise<void> {
    const targets = this.activeAccounts();
    if (targets.length === 0) {
      return;
    }
    const seq = ++this.requestSeq;
    if (append) {
      this.loadingMore.set(true);
    } else {
      this.loading.set(true);
      this.error.set(null);
    }

    const prevCursors = append ? this.cursorsByAccount() : {};
    const nextCursors: Record<string, string | null> = {};
    const collected: RemoteRepositorySummary[] = [];
    let firstError: HostingErrorInfo | null = null;

    await Promise.all(
      targets.map(async (account) => {
        const cursor = append ? (prevCursors[account.id] ?? null) : null;
        if (append && !cursor) {
          nextCursors[account.id] = null;
          return;
        }
        try {
          const page = await this.backend.listHostingRepositories(account.id, searchQuery, cursor);
          collected.push(...page.items);
          nextCursors[account.id] = page.nextCursor ?? null;
        } catch (err) {
          nextCursors[account.id] = null;
          if (!firstError) {
            firstError = hostingErrorInfo(err);
          }
        }
      }),
    );

    if (seq !== this.requestSeq) {
      return;
    }

    if (firstError && collected.length === 0 && !append) {
      this.error.set(firstError);
      this.items.set([]);
      this.cursorsByAccount.set({});
    } else {
      this.cursorsByAccount.set(nextCursors);
      const merged = append ? [...this.items(), ...collected] : collected;
      const deduped: RemoteRepositorySummary[] = [];
      const seen = new Set<string>();
      for (const item of merged) {
        const key = `${item.accountId}:${item.id}`;
        if (!seen.has(key)) {
          seen.add(key);
          deduped.push(item);
        }
      }
      this.items.set(deduped);
      if (!append) {
        this.grid.select(0);
      }
    }

    this.hasLoadedOnce.set(true);
    this.loading.set(false);
    this.loadingMore.set(false);
  }
}
