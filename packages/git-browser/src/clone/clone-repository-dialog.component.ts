import {
  Component,
  ElementRef,
  OnDestroy,
  OnInit,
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
  DcIconComponent,
  DropdownComponent,
  I18nService,
  ModalDialogComponent,
} from '@dev-commander/ui-kit';
import { GIT_BACKEND_API } from '../git-backend.token';
import type { VcsAccount, VcsHostingProvider } from './git-hosting.api';
import {
  CLONE_SOURCE_PROVIDERS,
  CloneSourceProvider,
  normalizeCloneUrlInput,
} from './clone-repository.models';
import { CloneFieldMessage, CloneRepositoryDialogState } from './clone-repository-dialog.state';
import { CloneTargetFieldsComponent } from './clone-target-fields.component';
import { CloneUrlComboboxComponent } from './clone-url-combobox.component';
import { HostingAccountLoginFormComponent } from './hosting-account-login-form.component';
import {
  HostingRepoBrowserComponent,
  SelectedHostedRepository,
} from './hosting-repo-browser.component';
import {
  ACCOUNT_STATE_LABEL_KEYS,
  accountDisplayLabel,
  accountServerUrlForLogin,
  extractHttpsHostFromCloneUrl,
  extractServerOriginFromCloneUrl,
  guessProviderForHost,
  hostingErrorInfo,
  hostingProviderToSourceId,
  matchAccountsForCloneUrl,
  sourceIdToHostingProvider,
} from './hosting-accounts.models';

/** What the user chose after a successful clone. */
export interface CloneCompletion {
  readonly path: string;
  /** `open` replaces the project, `attach` adds it, `close` stays in the current project. */
  readonly action: 'open' | 'attach' | 'close';
}

interface SidebarTabItem {
  readonly key: string;
  readonly sourceId: string;
  readonly accountId: string | null;
}

let dialogSeq = 0;

/**
 * `Clone Repository` (Prompts 034 & 035): source sidebar (`Repository URL`, `GitHub`,
 * `GitHub Enterprise`, `GitLab` with connected account subrows), URL combobox with host account
 * matching, hosting login & repository browser, shared `Clone into` / shallow / progress block.
 */
@Component({
  selector: 'dc-clone-repository-dialog',
  imports: [
    CloneTargetFieldsComponent,
    CloneUrlComboboxComponent,
    DcIconComponent,
    DropdownComponent,
    HostingAccountLoginFormComponent,
    HostingRepoBrowserComponent,
    ModalDialogComponent,
  ],
  styleUrls: [
    './clone-repository-dialog.component.css',
    './clone-fields.css',
    './hosting-styles.css',
  ],
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('clone.title')"
      width="860px"
      [lightDismiss]="false"
      [closeGuard]="closeGuard"
      (closed)="closed.emit()"
    >
      <div class="dc-clone" data-testid="clone-repository-dialog">
        <div
          class="dc-clone-sidebar"
          role="tablist"
          aria-orientation="vertical"
          [attr.aria-label]="i18n.t('clone.sources')"
        >
          @for (source of sources; track source.id) {
            <button
              type="button"
              role="tab"
              class="dc-clone-source"
              [id]="providerTabId(source.id)"
              [attr.data-testid]="'clone-source-' + source.id"
              [class.dc-clone-source-active]="isProviderTabActive(source.id)"
              [attr.aria-selected]="isProviderTabActive(source.id) ? 'true' : 'false'"
              [attr.aria-controls]="panelId"
              [tabindex]="isProviderTabActive(source.id) ? 0 : -1"
              (click)="selectSource(source.id, null)"
              (keydown)="onSidebarTabKeydown($event, providerTabKey(source.id))"
            >
              <span class="dc-clone-source-row">
                <dc-icon [name]="source.icon" [size]="14" tone="accent" />
                <span>{{ i18n.t(source.labelKey) }}</span>
              </span>
              @if (isHostingSource(source.id) && accountsForSource(source.id).length === 0) {
                <span
                  class="dc-clone-source-sub"
                  [attr.data-testid]="'clone-source-empty-' + source.id"
                >
                  {{ i18n.t('clone.source.noAccounts') }}
                </span>
              }
            </button>

            @for (acc of accountsForSource(source.id); track acc.id) {
              <button
                type="button"
                role="tab"
                class="dc-clone-account-tab"
                data-testid="clone-account-subrow"
                [id]="accountTabId(acc.id)"
                [attr.data-account-id]="acc.id"
                [class.dc-clone-account-tab-active]="isAccountTabActive(source.id, acc.id)"
                [attr.aria-selected]="isAccountTabActive(source.id, acc.id) ? 'true' : 'false'"
                [attr.aria-controls]="panelId"
                [tabindex]="isAccountTabActive(source.id, acc.id) ? 0 : -1"
                (click)="selectSource(source.id, acc.id)"
                (keydown)="onSidebarTabKeydown($event, accountTabKey(acc.id))"
              >
                <span class="dc-clone-account-tab-label">{{ accountLabel(acc) }}</span>
                @if (acc.state !== 'ok') {
                  <dc-icon name="warning" [size]="12" tone="warning" />
                  <span class="dc-clone-sr-only">{{ accountWarningText(acc) }}</span>
                }
              </button>
            }
          }
        </div>

        <div
          class="dc-clone-panel"
          role="tabpanel"
          [id]="panelId"
          [attr.aria-labelledby]="activeTabElementId()"
        >
          @if (state.phase() === 'done') {
            <div class="dc-clone-done" data-testid="clone-done" role="status">
              <dc-icon name="check-circle" [size]="16" tone="success" />
              <div>
                <p class="dc-clone-done-title">{{ i18n.t('clone.done.title') }}</p>
                <p class="dc-clone-mono">{{ state.clonedPath() }}</p>
                <p class="dc-clone-muted">{{ i18n.t('clone.done.question') }}</p>
              </div>
            </div>
          } @else if (activeHostingProvider(); as provider) {
            @if (isHostingRestricted()) {
              <div
                class="dc-hosting-restricted"
                role="status"
                data-testid="hosting-restricted-notice"
              >
                <div class="dc-hosting-restricted-head">
                  <dc-icon name="shield" [size]="16" tone="warning" />
                  <span>{{ i18n.t('clone.hosting.restrictedTitle') }}</span>
                </div>
                <p class="dc-hosting-subtitle">{{ i18n.t('clone.hosting.restrictedBody') }}</p>
              </div>
            } @else if (showHostingLoginForm()) {
              <dc-hosting-account-login-form
                [provider]="provider"
                [initialServerUrl]="addAccountInitialServer()"
                [cliAccounts]="cliAccounts()"
                [showCancel]="activeProviderAccounts().length > 0"
                [disabled]="state.busy()"
                (accountConnected)="onHostingAccountConnected($event)"
                (cancelled)="cancelHostingLogin()"
                (openExternalUrl)="openExternalUrl.emit($event)"
              />
            } @else {
              <dc-hosting-repo-browser
                #repoBrowser
                [provider]="provider"
                [accounts]="activeProviderAccounts()"
                [selectedAccountId]="selectedAccountFilterId()"
                [defaultProtocol]="defaultCloneProtocol()"
                [busy]="state.busy()"
                (repositorySelected)="onHostedRepoSelected($event)"
                (cloneRequested)="onHostedCloneRequested()"
                (addAccountRequested)="openAddAccountForProvider()"
                (reloginRequested)="openReloginForAccount($event)"
                (accountUpdated)="onHostingAccountUpdated($event)"
                (accountRemoved)="onHostingAccountRemoved($event)"
              />
              <dc-clone-target-fields
                [state]="state"
                [ids]="targetIds"
                [restrictedMode]="isHostingRestricted()"
                (submitRequested)="startClone()"
                (cancelAndCloseRequested)="cancelAndClose()"
                (connectHostRequested)="openConnectForHost($event)"
              />
            }
          } @else {
            <div class="dc-clone-grid">
              <span class="dc-clone-label">{{ i18n.t('clone.versionControl') }}</span>
              <div class="dc-clone-vcs">
                <dc-dropdown
                  [options]="vcsOptions"
                  [value]="'git'"
                  [ariaLabel]="i18n.t('clone.versionControlAria')"
                />
              </div>

              <label class="dc-clone-label" [id]="ids.urlLabel" [for]="ids.url">{{
                i18n.t('clone.url')
              }}</label>
              <div class="dc-clone-field">
                <dc-clone-url-combobox
                  #urlBox
                  [inputId]="ids.url"
                  [labelledBy]="ids.urlLabel"
                  [describedBy]="state.urlMessage() ? ids.urlMsg : null"
                  [invalid]="state.urlMessage()?.severity === 'error'"
                  [value]="state.url()"
                  [history]="state.history()"
                  [disabled]="state.busy()"
                  (valueChange)="onUrlChanged($event)"
                  (pasted)="onUrlNormalized($event)"
                  (picked)="onUrlNormalized($event)"
                  (blurred)="normalizeUrlOnBlur()"
                  (enter)="startClone()"
                  (clearHistory)="state.clearHistory()"
                />
                @if (state.urlMessage(); as msg) {
                  <p
                    class="dc-clone-msg"
                    data-testid="clone-url-message"
                    [id]="ids.urlMsg"
                    [class]="'dc-clone-msg dc-clone-msg-' + msg.severity"
                  >
                    {{ text(msg) }}
                  </p>
                }
                @if (!isHostingRestricted() && matchedUrlAccounts().length === 1) {
                  <div class="dc-hosting-url-account" data-testid="clone-url-matched-account">
                    <dc-icon name="shield" [size]="12" tone="accent" />
                    <span>
                      {{
                        i18n.t('clone.hosting.urlMatchedSingle', {
                          account: accountLabel(matchedUrlAccounts()[0]),
                        })
                      }}
                    </span>
                  </div>
                } @else if (!isHostingRestricted() && matchedUrlAccounts().length > 1) {
                  <div class="dc-hosting-url-account" data-testid="clone-url-matched-account">
                    <label [for]="ids.urlAccount">
                      {{
                        i18n.t('clone.hosting.urlMatchedLabel', {
                          host: matchedUrlHost() ?? '',
                        })
                      }}
                    </label>
                    <select
                      class="dc-hosting-select"
                      data-testid="clone-url-account-select"
                      [id]="ids.urlAccount"
                      [value]="state.selectedAccountId() ?? ''"
                      [disabled]="state.busy()"
                      (change)="onUrlAccountSelected($event)"
                    >
                      @for (acc of matchedUrlAccounts(); track acc.id) {
                        <option [value]="acc.id">{{ accountLabel(acc) }}</option>
                      }
                      <option value="">{{ i18n.t('clone.hosting.urlMatchedNone') }}</option>
                    </select>
                  </div>
                }
              </div>
            </div>

            <dc-clone-target-fields
              [state]="state"
              [ids]="targetIds"
              [restrictedMode]="isHostingRestricted()"
              (submitRequested)="startClone()"
              (cancelAndCloseRequested)="cancelAndClose()"
              (connectHostRequested)="openConnectForHost($event)"
            />
          }
        </div>
      </div>

      <div dcModalFooter class="dc-clone-footer">
        @switch (state.phase()) {
          @case ('done') {
            <button
              type="button"
              class="dc-clone-btn"
              data-testid="clone-done-close"
              (click)="finish('close')"
            >
              {{ i18n.t('common.close') }}
            </button>
            <button
              type="button"
              class="dc-clone-btn"
              data-testid="clone-done-attach"
              (click)="finish('attach')"
            >
              {{ i18n.t('clone.done.attach') }}
            </button>
            <button
              type="button"
              class="dc-clone-btn dc-clone-btn-primary"
              data-testid="clone-done-open"
              (click)="finish('open')"
            >
              {{ i18n.t('clone.done.open') }}
            </button>
          }
          @case ('editing') {
            <button
              type="button"
              class="dc-clone-btn"
              data-testid="clone-cancel"
              (click)="closed.emit()"
            >
              {{ i18n.t('common.cancel') }}
            </button>
            <button
              type="button"
              class="dc-clone-btn dc-clone-btn-primary"
              data-testid="clone-confirm"
              [disabled]="!canTriggerClone()"
              (click)="startClone()"
            >
              {{ i18n.t('clone.clone') }}
            </button>
          }
          @default {
            <button
              type="button"
              class="dc-clone-btn"
              data-testid="clone-cancel-running"
              [disabled]="state.phase() !== 'cloning'"
              (click)="state.cancel()"
            >
              {{
                state.phase() === 'cancelling'
                  ? i18n.t('clone.cancelling')
                  : i18n.t('clone.cancelClone')
              }}
            </button>
          }
        }
      </div>
    </dc-modal-dialog>
  `,
})
export class CloneRepositoryDialogComponent implements OnInit, OnDestroy {
  readonly i18n = inject(I18nService);
  private readonly host = inject(ElementRef);
  private readonly backend = inject(GIT_BACKEND_API);
  readonly state = new CloneRepositoryDialogState(this.backend);
  readonly sources: readonly CloneSourceProvider[] = [...inject(CLONE_SOURCE_PROVIDERS)].sort(
    (a, b) => a.order - b.order,
  );

  readonly open = input(false);
  /** With an open project the dialog offers Open / Attach / Close after the clone. */
  readonly hasOpenProject = input(false);
  /** Default clone protocol from `Settings > Version Control`. */
  readonly defaultCloneProtocol = input<'https' | 'ssh'>('https');
  /** When true, hosting provider views display a Restricted Mode notice immediately. */
  readonly restrictedMode = input(false);
  readonly cloned = output<CloneCompletion>();
  readonly closed = output<void>();
  readonly openExternalUrl = output<string>();

  readonly activeSource = signal(this.sources[0]?.id ?? 'repositoryUrl');
  readonly selectedAccountFilterId = signal<string | null>(null);
  readonly accounts = signal<readonly VcsAccount[]>([]);
  readonly cliAccounts = signal<readonly VcsAccount[]>([]);
  readonly hostingRestrictedByBackend = signal(false);
  readonly addAccountMode = signal(false);
  readonly addAccountInitialServer = signal<string | null>(null);

  private cliDiscoveryAttempted = false;
  private manualUrlAccountChoice: string | null | undefined = undefined;

  readonly vcsOptions = [{ value: 'git', label: 'Git' }];
  private readonly seq = ++dialogSeq;
  readonly panelId = `dc-clone-panel-${this.seq}`;
  readonly ids = {
    url: `dc-clone-url-${this.seq}`,
    urlLabel: `dc-clone-url-label-${this.seq}`,
    urlMsg: `dc-clone-url-msg-${this.seq}`,
    urlAccount: `dc-clone-url-account-${this.seq}`,
  };
  readonly targetIds = {
    dest: `dc-clone-dest-${this.seq}`,
    destMsg: `dc-clone-dest-msg-${this.seq}`,
    shallow: `dc-clone-shallow-${this.seq}`,
    shallowPrefix: `dc-clone-shallow-prefix-${this.seq}`,
    shallowSuffix: `dc-clone-shallow-suffix-${this.seq}`,
    depth: `dc-clone-depth-${this.seq}`,
    depthMsg: `dc-clone-depth-msg-${this.seq}`,
  };
  private readonly urlBox = viewChild<CloneUrlComboboxComponent>('urlBox');
  private readonly repoBrowser = viewChild<HostingRepoBrowserComponent>('repoBrowser');

  /** Escape, the close button and backdrop clicks ask first while a clone runs. */
  readonly closeGuard = (): boolean => this.state.requestClose();

  readonly isHostingRestricted = computed(
    () => this.restrictedMode() || this.hostingRestrictedByBackend(),
  );

  readonly activeHostingProvider = computed<VcsHostingProvider | null>(() =>
    sourceIdToHostingProvider(this.activeSource()),
  );

  readonly activeProviderAccounts = computed<readonly VcsAccount[]>(() => {
    const provider = this.activeHostingProvider();
    if (!provider) return [];
    return this.accounts().filter((a) => a.provider === provider);
  });

  readonly showHostingLoginForm = computed(
    () =>
      this.activeHostingProvider() !== null &&
      !this.isHostingRestricted() &&
      (this.addAccountMode() || this.activeProviderAccounts().length === 0),
  );

  readonly matchedUrlHost = computed(() => extractHttpsHostFromCloneUrl(this.state.url()));
  readonly matchedUrlAccounts = computed(() =>
    matchAccountsForCloneUrl(this.state.url(), this.accounts()),
  );

  readonly canTriggerClone = computed(() => {
    if (this.activeHostingProvider() !== null) {
      if (this.isHostingRestricted() || this.showHostingLoginForm()) {
        return false;
      }
    }
    return this.state.canClone();
  });

  readonly sidebarTabs = computed<readonly SidebarTabItem[]>(() => {
    const list: SidebarTabItem[] = [];
    for (const source of this.sources) {
      list.push({ key: this.providerTabKey(source.id), sourceId: source.id, accountId: null });
      for (const acc of this.accountsForSource(source.id)) {
        list.push({ key: this.accountTabKey(acc.id), sourceId: source.id, accountId: acc.id });
      }
    }
    return list;
  });

  readonly activeTabElementId = computed(() => {
    const accId = this.selectedAccountFilterId();
    return accId ? this.accountTabId(accId) : this.providerTabId(this.activeSource());
  });

  private previousPhase: string = 'editing';

  constructor() {
    // Sync host-matched account onto CloneRepositoryDialogState when on Repository URL tab.
    effect(() => {
      const isUrlTab = this.activeHostingProvider() === null;
      const matches = this.matchedUrlAccounts();
      const restricted = this.isHostingRestricted();
      if (!isUrlTab) {
        return;
      }
      untracked(() => {
        if (restricted || matches.length === 0) {
          this.state.setSelectedAccountId(null);
          return;
        }
        if (matches.length === 1) {
          this.state.setSelectedAccountId(matches[0].id);
          return;
        }
        const current = this.manualUrlAccountChoice;
        if (current === null) {
          this.state.setSelectedAccountId(null);
        } else if (current && matches.some((m) => m.id === current)) {
          this.state.setSelectedAccountId(current);
        } else {
          this.state.setSelectedAccountId(matches[0].id);
        }
      });
    });

    // Keyboard users keep their place across phase transitions.
    effect(() => {
      const phase = this.state.phase();
      const hasError = this.state.error() !== null;
      untracked(() => {
        const previous = this.previousPhase;
        this.previousPhase = phase;
        if (phase === previous && !(phase === 'editing' && hasError)) {
          return;
        }
        const target =
          phase === 'cloning' || phase === 'cancelling'
            ? 'clone-cancel-running'
            : phase === 'done'
              ? 'clone-done-open'
              : phase === 'editing' && (hasError || previous !== 'editing')
                ? this.activeHostingProvider()
                  ? 'hosting-repo-search'
                  : 'clone-url-input'
                : null;
        if (target) {
          setTimeout(() => this.focusTestId(target), 0);
        }
      });
    });
  }

  ngOnInit(): void {
    void this.loadHostingAccounts();
    void this.state.init().then(() => {
      const active = document.activeElement as HTMLElement | null;
      const root = this.host.nativeElement as HTMLElement;
      const outside = active === null || active === document.body || !root.contains(active);
      if (outside && this.state.phase() === 'editing' && this.activeHostingProvider() === null) {
        this.urlBox()?.focus();
      }
    });
  }

  ngOnDestroy(): void {
    this.state.dispose();
  }

  isHostingSource(sourceId: string): boolean {
    return sourceIdToHostingProvider(sourceId) !== null;
  }

  accountsForSource(sourceId: string): readonly VcsAccount[] {
    const provider = sourceIdToHostingProvider(sourceId);
    if (!provider) return [];
    return this.accounts().filter((a) => a.provider === provider);
  }

  providerTabKey(sourceId: string): string {
    return `source:${sourceId}`;
  }

  accountTabKey(accountId: string): string {
    return `account:${accountId}`;
  }

  providerTabId(sourceId: string): string {
    return `dc-clone-tab-${this.seq}-${sourceId}`;
  }

  accountTabId(accountId: string): string {
    return `dc-clone-acc-${this.seq}-${accountId.replace(/[^a-zA-Z0-9_-]/g, '_')}`;
  }

  isProviderTabActive(sourceId: string): boolean {
    return this.activeSource() === sourceId && this.selectedAccountFilterId() === null;
  }

  isAccountTabActive(sourceId: string, accountId: string): boolean {
    return this.activeSource() === sourceId && this.selectedAccountFilterId() === accountId;
  }

  accountLabel(account: VcsAccount): string {
    return accountDisplayLabel(account);
  }

  accountWarningText(account: VcsAccount): string {
    const status = this.i18n.t(ACCOUNT_STATE_LABEL_KEYS[account.state]);
    return this.i18n.t('clone.source.accountWarningAria', { status });
  }

  selectSource(sourceId: string, accountId: string | null, focusPanel = true): void {
    this.activeSource.set(sourceId);
    this.selectedAccountFilterId.set(accountId);
    this.addAccountMode.set(false);
    this.addAccountInitialServer.set(null);
    if (sourceIdToHostingProvider(sourceId) !== null) {
      void this.ensureCliDiscovered();
      if (focusPanel) {
        setTimeout(() => this.repoBrowser()?.focusSearch(), 0);
      }
    }
  }

  onSidebarTabKeydown(event: KeyboardEvent, currentKey: string): void {
    const tabs = this.sidebarTabs();
    if (tabs.length < 2) return;
    const idx = tabs.findIndex((t) => t.key === currentKey);
    if (idx < 0) return;
    let nextIdx = -1;
    if (event.key === 'ArrowDown') {
      nextIdx = (idx + 1) % tabs.length;
    } else if (event.key === 'ArrowUp') {
      nextIdx = (idx - 1 + tabs.length) % tabs.length;
    } else if (event.key === 'Home') {
      nextIdx = 0;
    } else if (event.key === 'End') {
      nextIdx = tabs.length - 1;
    } else {
      return;
    }
    event.preventDefault();
    const next = tabs[nextIdx];
    this.selectSource(next.sourceId, next.accountId, false);
    const nextId = next.accountId
      ? this.accountTabId(next.accountId)
      : this.providerTabId(next.sourceId);
    queueMicrotask(() => document.getElementById(nextId)?.focus());
  }

  onUrlChanged(url: string): void {
    this.manualUrlAccountChoice = undefined;
    this.state.setUrl(url);
  }

  onUrlNormalized(url: string): void {
    this.manualUrlAccountChoice = undefined;
    this.state.setUrlNormalized(url);
  }

  onUrlAccountSelected(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    const selected = value.trim() || null;
    this.manualUrlAccountChoice = selected;
    this.state.setSelectedAccountId(selected);
  }

  onHostedRepoSelected(sel: SelectedHostedRepository): void {
    this.state.selectHostedRepository(sel.url, sel.accountId);
  }

  async onHostedCloneRequested(): Promise<void> {
    if (this.state.validating()) {
      await this.state.validateNow();
    }
    await this.startClone();
  }

  openAddAccountForProvider(): void {
    this.addAccountInitialServer.set(null);
    this.addAccountMode.set(true);
    void this.ensureCliDiscovered();
  }

  openReloginForAccount(account: VcsAccount): void {
    this.addAccountInitialServer.set(accountServerUrlForLogin(account));
    this.addAccountMode.set(true);
    void this.ensureCliDiscovered();
  }

  openConnectForHost(host: string): void {
    const provider = guessProviderForHost(host);
    this.activeSource.set(hostingProviderToSourceId(provider));
    this.selectedAccountFilterId.set(null);
    let initialServer: string | null = null;
    if (provider !== 'github') {
      const enteredOrigin = extractServerOriginFromCloneUrl(this.state.url());
      if (enteredOrigin && extractHttpsHostFromCloneUrl(enteredOrigin) === host.toLowerCase()) {
        initialServer = enteredOrigin;
      } else {
        initialServer = `https://${host}`;
      }
    }
    this.addAccountInitialServer.set(initialServer);
    this.addAccountMode.set(true);
    void this.ensureCliDiscovered();
  }

  cancelHostingLogin(): void {
    this.addAccountMode.set(false);
    this.addAccountInitialServer.set(null);
  }

  onHostingAccountConnected(account: VcsAccount): void {
    this.accounts.update((prev) => [...prev.filter((a) => a.id !== account.id), account]);
    this.addAccountMode.set(false);
    this.addAccountInitialServer.set(null);
    this.activeSource.set(hostingProviderToSourceId(account.provider));
    this.selectedAccountFilterId.set(account.id);
    setTimeout(() => this.repoBrowser()?.focusSearch(), 0);
  }

  onHostingAccountUpdated(account: VcsAccount): void {
    this.accounts.update((prev) => prev.map((a) => (a.id === account.id ? account : a)));
  }

  onHostingAccountRemoved(accountId: string): void {
    this.accounts.update((prev) => prev.filter((a) => a.id !== accountId));
    if (this.selectedAccountFilterId() === accountId) {
      this.selectedAccountFilterId.set(null);
    }
    if (this.state.selectedAccountId() === accountId) {
      this.state.setSelectedAccountId(null);
    }
  }

  text(msg: CloneFieldMessage): string {
    return this.i18n.t(msg.key, msg.params ?? {});
  }

  normalizeUrlOnBlur(): void {
    const raw = this.state.url();
    if (normalizeCloneUrlInput(raw) !== raw) {
      this.state.setUrlNormalized(raw);
    }
  }

  async startClone(): Promise<void> {
    if (!this.canTriggerClone()) {
      return;
    }
    const path = await this.state.clone();
    if (path) {
      if (!this.hasOpenProject()) {
        this.cloned.emit({ path, action: 'open' });
      }
      return;
    }
    if (this.state.shouldCloseAfterCancel()) {
      this.closed.emit();
    }
  }

  async cancelAndClose(): Promise<void> {
    await this.state.cancelAndClose();
  }

  finish(action: CloneCompletion['action']): void {
    const path = this.state.clonedPath();
    if (path) {
      this.cloned.emit({ path, action });
    }
  }

  private focusTestId(testId: string): void {
    const root = this.host.nativeElement as HTMLElement;
    const el = root.querySelector<HTMLElement>(`[data-testid="${testId}"]`);
    if (el && !(el as HTMLButtonElement).disabled) {
      el.focus();
    } else if (testId === 'clone-url-input') {
      this.urlBox()?.focus();
    }
  }

  private async loadHostingAccounts(): Promise<void> {
    if (this.restrictedMode() || typeof this.backend.listHostingAccounts !== 'function') {
      return;
    }
    try {
      const list = await this.backend.listHostingAccounts();
      this.accounts.set(list);
      this.hostingRestrictedByBackend.set(false);
    } catch (err) {
      if (hostingErrorInfo(err).isRestrictedMode) {
        this.hostingRestrictedByBackend.set(true);
      }
    }
  }

  private async ensureCliDiscovered(): Promise<void> {
    if (
      this.cliDiscoveryAttempted ||
      this.isHostingRestricted() ||
      typeof this.backend.discoverCliHostingAccounts !== 'function'
    ) {
      return;
    }
    this.cliDiscoveryAttempted = true;
    try {
      const discovered = await this.backend.discoverCliHostingAccounts();
      this.cliAccounts.set(discovered);
    } catch (err) {
      if (hostingErrorInfo(err).isRestrictedMode) {
        this.hostingRestrictedByBackend.set(true);
      }
    }
  }
}
