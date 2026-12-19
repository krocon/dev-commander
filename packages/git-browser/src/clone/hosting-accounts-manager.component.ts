import {
  Component,
  OnInit,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
} from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { GIT_BACKEND_API } from '../git-backend.token';
import type { VcsAccount, VcsHostingProvider } from './git-hosting.api';
import {
  ACCOUNT_STATE_LABEL_KEYS,
  AUTH_SOURCE_LABEL_KEYS,
  HostingErrorInfo,
  accountDisplayLabel,
  accountInitials,
  accountServerUrlForLogin,
  hostingErrorInfo,
  hostingProviderIcon,
  hostingProviderLabelKey,
} from './hosting-accounts.models';
import { HostingAccountLoginFormComponent } from './hosting-account-login-form.component';

/**
 * Shared Hosting Accounts manager reused by both `Settings > Version Control > Hosting Accounts`
 * (`mode="settings"`) and the `Clone Repository` dialog (`mode="compact"`). Lists connected
 * accounts with visible provider name and host, and handles verification, re-login, removal with
 * confirmation, and adding accounts via CLI or Personal Access Token.
 */
@Component({
  selector: 'dc-hosting-accounts-manager',
  imports: [DcIconComponent, HostingAccountLoginFormComponent],
  styleUrls: [
    './clone-repository-dialog.component.css',
    './clone-fields.css',
    './hosting-styles.css',
  ],
  template: `
    @if (mode() === 'compact') {
      <div class="dc-hosting-box" data-testid="hosting-accounts-manager">
        <div class="dc-hosting-header">
          <div class="dc-hosting-identity">
            @if (activeAccount(); as acc) {
              <span class="dc-hosting-avatar" aria-hidden="true">{{ initialsOf(acc) }}</span>
              <dc-icon [name]="iconOf(acc)" [size]="14" tone="accent" />
              <span class="dc-hosting-identity-name" data-testid="hosting-active-account-label">
                {{ labelOf(acc) }}
              </span>
              <span class="dc-hosting-badge" data-testid="hosting-account-provider">
                {{ providerNameOf(acc) }}
              </span>
              @if (!labelIncludesHost(acc)) {
                <span class="dc-hosting-meta" data-testid="hosting-account-host">
                  {{ acc.host }}
                </span>
              }
              <span class="dc-hosting-badge">
                {{ i18n.t(authSourceKey(acc)) }}
              </span>
              @if (acc.state !== 'ok') {
                <span
                  class="dc-hosting-badge dc-hosting-badge-warn"
                  data-testid="hosting-account-problem"
                >
                  <dc-icon name="warning" [size]="12" tone="warning" />
                  <span>{{ i18n.t(accountStateKey(acc)) }}</span>
                </span>
              }
            } @else {
              <span class="dc-hosting-identity-name" data-testid="hosting-active-account-label">
                {{ i18n.t('clone.hosting.allAccounts', { provider: compactProviderLabel() }) }}
              </span>
            }
          </div>

          <div class="dc-hosting-btn-row">
            @if (activeAccount(); as acc) {
              <button
                type="button"
                class="dc-clone-btn dc-hosting-btn-sm"
                data-testid="hosting-revalidate-btn"
                [disabled]="busy() || busyAccountId() === acc.id"
                (click)="revalidate(acc)"
              >
                {{ i18n.t('clone.hosting.revalidate') }}
              </button>
              @if (acc.state !== 'ok') {
                <button
                  type="button"
                  class="dc-clone-btn dc-hosting-btn-sm"
                  data-testid="hosting-relogin-btn"
                  [disabled]="busy()"
                  (click)="reloginRequested.emit(acc)"
                >
                  {{ i18n.t('clone.hosting.logInAgain') }}
                </button>
              }
            } @else if (displayedAccounts().length > 0) {
              <button
                type="button"
                class="dc-clone-btn dc-hosting-btn-sm"
                data-testid="hosting-manage-accounts-btn"
                [attr.aria-expanded]="manageExpanded() ? 'true' : 'false'"
                [disabled]="busy()"
                (click)="manageExpanded.set(!manageExpanded())"
              >
                {{ i18n.t('clone.hosting.manageAccounts') }}
              </button>
            }
            <button
              type="button"
              class="dc-clone-btn dc-hosting-btn-sm"
              data-testid="hosting-refresh-btn"
              [disabled]="refreshDisabled() || busy()"
              (click)="refreshRequested.emit()"
            >
              {{ i18n.t('clone.hosting.refresh') }}
            </button>
            <button
              type="button"
              class="dc-clone-btn dc-hosting-btn-sm"
              data-testid="hosting-add-account-btn"
              [disabled]="busy()"
              (click)="addAccountRequested.emit()"
            >
              {{ i18n.t('clone.hosting.addAccount') }}
            </button>
            @if (activeAccount(); as acc) {
              <button
                type="button"
                class="dc-clone-btn dc-hosting-btn-sm"
                data-testid="hosting-remove-account-btn"
                [disabled]="busy() || busyAccountId() === acc.id"
                (click)="confirmRemoveId.set(acc.id)"
              >
                {{ i18n.t('clone.hosting.removeAccount') }}
              </button>
            }
          </div>
        </div>

        @if (error(); as err) {
          <div class="dc-clone-error" role="alert" data-testid="hosting-accounts-error">
            <span>{{ formatError(err) }}</span>
          </div>
        }

        @if (activeAccount(); as acc) {
          @if (confirmRemoveId() === acc.id) {
            <div class="dc-clone-confirm" role="alert" data-testid="hosting-remove-confirm">
              <p>{{ i18n.t('clone.hosting.removeConfirm', { label: labelOf(acc) }) }}</p>
              <div class="dc-clone-actions">
                <button
                  type="button"
                  class="dc-clone-btn dc-clone-btn-danger dc-hosting-btn-sm"
                  data-testid="hosting-remove-confirm-btn"
                  (click)="removeAccount(acc)"
                >
                  {{ i18n.t('clone.hosting.removeConfirmBtn') }}
                </button>
                <button
                  type="button"
                  class="dc-clone-btn dc-hosting-btn-sm"
                  data-testid="hosting-remove-cancel-btn"
                  (click)="confirmRemoveId.set(null)"
                >
                  {{ i18n.t('common.cancel') }}
                </button>
              </div>
            </div>
          }
        } @else if (manageExpanded()) {
          <div class="dc-hosting-account-list" data-testid="hosting-compact-account-list">
            @for (acc of displayedAccounts(); track acc.id) {
              <div class="dc-hosting-account-row" data-testid="hosting-settings-account-row">
                <div class="dc-hosting-identity">
                  <span class="dc-hosting-avatar" aria-hidden="true">{{ initialsOf(acc) }}</span>
                  <dc-icon [name]="iconOf(acc)" [size]="14" tone="accent" />
                  <span class="dc-hosting-identity-name">{{ acc.username }}</span>
                  <span class="dc-hosting-badge" data-testid="hosting-account-provider">
                    {{ providerNameOf(acc) }}
                  </span>
                  <span class="dc-hosting-meta" data-testid="hosting-account-host">
                    {{ acc.host }}
                  </span>
                  <span class="dc-hosting-badge">{{ i18n.t(authSourceKey(acc)) }}</span>
                  <span class="dc-hosting-badge" [class.dc-hosting-badge-warn]="acc.state !== 'ok'">
                    @if (acc.state !== 'ok') {
                      <dc-icon name="warning" [size]="12" tone="warning" />
                    }
                    <span>{{ i18n.t(accountStateKey(acc)) }}</span>
                  </span>
                </div>
                <div class="dc-hosting-btn-row">
                  <button
                    type="button"
                    class="dc-clone-btn dc-hosting-btn-sm"
                    data-testid="hosting-revalidate-btn"
                    [disabled]="busy() || busyAccountId() === acc.id"
                    (click)="revalidate(acc)"
                  >
                    {{ i18n.t('clone.hosting.revalidate') }}
                  </button>
                  @if (acc.state !== 'ok') {
                    <button
                      type="button"
                      class="dc-clone-btn dc-hosting-btn-sm"
                      data-testid="hosting-relogin-btn"
                      [disabled]="busy()"
                      (click)="reloginRequested.emit(acc)"
                    >
                      {{ i18n.t('clone.hosting.logInAgain') }}
                    </button>
                  }
                  <button
                    type="button"
                    class="dc-clone-btn dc-hosting-btn-sm"
                    data-testid="hosting-remove-account-btn"
                    [disabled]="busy() || busyAccountId() === acc.id"
                    (click)="confirmRemoveId.set(acc.id)"
                  >
                    {{ i18n.t('clone.hosting.removeAccount') }}
                  </button>
                </div>
              </div>
              @if (confirmRemoveId() === acc.id) {
                <div class="dc-clone-confirm" role="alert" data-testid="hosting-remove-confirm">
                  <p>{{ i18n.t('clone.hosting.removeConfirm', { label: labelOf(acc) }) }}</p>
                  <div class="dc-clone-actions">
                    <button
                      type="button"
                      class="dc-clone-btn dc-clone-btn-danger dc-hosting-btn-sm"
                      data-testid="hosting-remove-confirm-btn"
                      (click)="removeAccount(acc)"
                    >
                      {{ i18n.t('clone.hosting.removeConfirmBtn') }}
                    </button>
                    <button
                      type="button"
                      class="dc-clone-btn dc-hosting-btn-sm"
                      data-testid="hosting-remove-cancel-btn"
                      (click)="confirmRemoveId.set(null)"
                    >
                      {{ i18n.t('common.cancel') }}
                    </button>
                  </div>
                </div>
              }
            }
          </div>
        }
      </div>
    } @else {
      <div class="dc-hosting-box" data-testid="hosting-accounts-manager">
        <div class="dc-hosting-header">
          <div>
            <h3 class="dc-hosting-title">{{ i18n.t('clone.hosting.settingsTitle') }}</h3>
            <p class="dc-hosting-hint">{{ i18n.t('clone.hosting.settingsHint') }}</p>
          </div>
          @if (!isRestricted() && !adding()) {
            <button
              type="button"
              class="dc-clone-btn dc-clone-btn-primary dc-hosting-btn-sm"
              data-testid="hosting-settings-add-btn"
              (click)="openAddForm()"
            >
              {{ i18n.t('clone.hosting.addAccount') }}
            </button>
          }
        </div>

        @if (isRestricted()) {
          <div
            class="dc-hosting-restricted"
            role="status"
            data-testid="hosting-settings-restricted"
          >
            <div class="dc-hosting-restricted-head">
              <dc-icon name="shield" [size]="16" tone="warning" />
              <span>{{ i18n.t('clone.hosting.restrictedTitle') }}</span>
            </div>
            <p class="dc-hosting-subtitle">{{ i18n.t('clone.hosting.restrictedBody') }}</p>
          </div>
        } @else {
          @if (error(); as err) {
            <div class="dc-clone-error" role="alert" data-testid="hosting-settings-error">
              <span>{{ formatError(err) }}</span>
            </div>
          }

          @if (adding()) {
            <dc-hosting-account-login-form
              [provider]="addProvider()"
              [initialServerUrl]="addInitialServer()"
              [cliAccounts]="cliAccounts()"
              [showCancel]="true"
              [showProviderPicker]="addProviderEditable()"
              (accountConnected)="onAccountConnected($event)"
              (cancelled)="adding.set(false)"
              (openExternalUrl)="openExternalUrl.emit($event)"
            />
          }

          @if (displayedAccounts().length === 0) {
            <p class="dc-hosting-hint" data-testid="hosting-settings-empty">
              {{ i18n.t('clone.hosting.settingsEmpty') }}
            </p>
          } @else {
            <div class="dc-hosting-account-list">
              @for (acc of displayedAccounts(); track acc.id) {
                <div class="dc-hosting-account-row" data-testid="hosting-settings-account-row">
                  <div class="dc-hosting-identity">
                    <span class="dc-hosting-avatar" aria-hidden="true">{{ initialsOf(acc) }}</span>
                    <dc-icon [name]="iconOf(acc)" [size]="14" tone="accent" />
                    <span class="dc-hosting-identity-name">{{ acc.username }}</span>
                    <span class="dc-hosting-badge" data-testid="hosting-account-provider">
                      {{ providerNameOf(acc) }}
                    </span>
                    <span class="dc-hosting-meta" data-testid="hosting-account-host">
                      {{ acc.host }}
                    </span>
                    <span class="dc-hosting-badge">
                      {{ i18n.t(authSourceKey(acc)) }}
                    </span>
                    <span
                      class="dc-hosting-badge"
                      [class.dc-hosting-badge-warn]="acc.state !== 'ok'"
                    >
                      @if (acc.state !== 'ok') {
                        <dc-icon name="warning" [size]="12" tone="warning" />
                      }
                      <span>{{ i18n.t(accountStateKey(acc)) }}</span>
                    </span>
                  </div>

                  <div class="dc-hosting-btn-row">
                    <button
                      type="button"
                      class="dc-clone-btn dc-hosting-btn-sm"
                      data-testid="hosting-settings-revalidate-btn"
                      [disabled]="busyAccountId() === acc.id"
                      (click)="revalidate(acc)"
                    >
                      {{ i18n.t('clone.hosting.revalidate') }}
                    </button>
                    @if (acc.state !== 'ok') {
                      <button
                        type="button"
                        class="dc-clone-btn dc-hosting-btn-sm"
                        data-testid="hosting-settings-relogin-btn"
                        (click)="openRelogin(acc)"
                      >
                        {{ i18n.t('clone.hosting.logInAgain') }}
                      </button>
                    }
                    <button
                      type="button"
                      class="dc-clone-btn dc-hosting-btn-sm"
                      data-testid="hosting-settings-remove-btn"
                      [disabled]="busyAccountId() === acc.id"
                      (click)="confirmRemoveId.set(acc.id)"
                    >
                      {{ i18n.t('clone.hosting.removeAccount') }}
                    </button>
                  </div>
                </div>

                @if (confirmRemoveId() === acc.id) {
                  <div
                    class="dc-clone-confirm"
                    role="alert"
                    data-testid="hosting-settings-remove-confirm"
                  >
                    <p>{{ i18n.t('clone.hosting.removeConfirm', { label: labelOf(acc) }) }}</p>
                    <div class="dc-clone-actions">
                      <button
                        type="button"
                        class="dc-clone-btn dc-clone-btn-danger dc-hosting-btn-sm"
                        data-testid="hosting-settings-remove-confirm-btn"
                        (click)="removeAccount(acc)"
                      >
                        {{ i18n.t('clone.hosting.removeConfirmBtn') }}
                      </button>
                      <button
                        type="button"
                        class="dc-clone-btn dc-hosting-btn-sm"
                        (click)="confirmRemoveId.set(null)"
                      >
                        {{ i18n.t('common.cancel') }}
                      </button>
                    </div>
                  </div>
                }
              }
            </div>
          }
        }
      </div>
    }
  `,
})
export class HostingAccountsManagerComponent implements OnInit {
  readonly i18n = inject(I18nService);
  private readonly backend = inject(GIT_BACKEND_API, { optional: true });

  readonly mode = input<'settings' | 'compact'>('settings');
  readonly restrictedMode = input(false);
  readonly externalAccounts = input<readonly VcsAccount[] | null>(null);
  readonly selectedAccountId = input<string | null>(null);
  readonly provider = input<VcsHostingProvider | null>(null);
  readonly busy = input(false);
  readonly refreshDisabled = input(false);

  readonly openExternalUrl = output<string>();
  readonly accountConnected = output<VcsAccount>();
  readonly accountUpdated = output<VcsAccount>();
  readonly accountRemoved = output<string>();
  readonly addAccountRequested = output<void>();
  readonly reloginRequested = output<VcsAccount>();
  readonly refreshRequested = output<void>();

  readonly accounts = signal<readonly VcsAccount[]>([]);
  readonly cliAccounts = signal<readonly VcsAccount[]>([]);
  readonly backendRestricted = signal(false);
  readonly adding = signal(false);
  readonly addProvider = signal<VcsHostingProvider>('github');
  readonly addInitialServer = signal<string | null>(null);
  readonly addProviderEditable = signal(true);
  readonly confirmRemoveId = signal<string | null>(null);
  readonly busyAccountId = signal<string | null>(null);
  readonly manageExpanded = signal(false);
  readonly error = signal<HostingErrorInfo | null>(null);

  readonly displayedAccounts = computed<readonly VcsAccount[]>(
    () => this.externalAccounts() ?? this.accounts(),
  );

  readonly activeAccounts = computed<readonly VcsAccount[]>(() => {
    const filterId = this.selectedAccountId();
    const list = this.displayedAccounts();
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

  readonly compactProviderLabel = computed(() => {
    const p = this.provider();
    return p ? this.i18n.t(hostingProviderLabelKey(p)) : '';
  });

  constructor() {
    effect(() => {
      this.provider();
      this.selectedAccountId();
      untracked(() => {
        this.confirmRemoveId.set(null);
        this.manageExpanded.set(false);
        this.error.set(null);
      });
    });
  }

  isRestricted(): boolean {
    return this.restrictedMode() || this.backendRestricted();
  }

  ngOnInit(): void {
    if (this.externalAccounts() === null) {
      void this.loadAccounts();
    }
  }

  async loadAccounts(): Promise<void> {
    if (!this.backend || typeof this.backend.listHostingAccounts !== 'function') {
      return;
    }
    this.error.set(null);
    try {
      const list = await this.backend.listHostingAccounts();
      this.accounts.set(list);
      this.backendRestricted.set(false);
    } catch (err) {
      const info = hostingErrorInfo(err);
      if (info.isRestrictedMode) {
        this.backendRestricted.set(true);
      } else {
        this.error.set(info);
      }
      return;
    }
    if (typeof this.backend.discoverCliHostingAccounts === 'function') {
      const discovered = await this.backend.discoverCliHostingAccounts().catch(() => []);
      this.cliAccounts.set(discovered);
    }
  }

  openAddForm(): void {
    this.addProvider.set('github');
    this.addInitialServer.set(null);
    this.addProviderEditable.set(true);
    this.adding.set(true);
  }

  openRelogin(account: VcsAccount): void {
    this.addProvider.set(account.provider);
    this.addInitialServer.set(accountServerUrlForLogin(account));
    this.addProviderEditable.set(false);
    this.adding.set(true);
  }

  onAccountConnected(account: VcsAccount): void {
    this.accounts.update((prev) => [...prev.filter((a) => a.id !== account.id), account]);
    this.adding.set(false);
    this.accountConnected.emit(account);
  }

  async revalidate(account: VcsAccount): Promise<void> {
    if (!this.backend || typeof this.backend.revalidateHostingAccount !== 'function') {
      return;
    }
    this.busyAccountId.set(account.id);
    this.error.set(null);
    try {
      const updated = await this.backend.revalidateHostingAccount(account.id);
      this.accounts.update((prev) => prev.map((a) => (a.id === updated.id ? updated : a)));
      this.accountUpdated.emit(updated);
    } catch (err) {
      this.error.set(hostingErrorInfo(err));
    } finally {
      this.busyAccountId.set(null);
    }
  }

  async removeAccount(account: VcsAccount): Promise<void> {
    if (!this.backend || typeof this.backend.removeHostingAccount !== 'function') {
      return;
    }
    this.confirmRemoveId.set(null);
    this.busyAccountId.set(account.id);
    this.error.set(null);
    try {
      await this.backend.removeHostingAccount(account.id);
      this.accounts.update((prev) => prev.filter((a) => a.id !== account.id));
      this.accountRemoved.emit(account.id);
    } catch (err) {
      this.error.set(hostingErrorInfo(err));
    } finally {
      this.busyAccountId.set(null);
    }
  }

  labelOf(account: VcsAccount): string {
    return accountDisplayLabel(account);
  }

  labelIncludesHost(account: VcsAccount): boolean {
    return (
      account.provider === 'githubEnterprise' ||
      (account.provider === 'gitlab' && account.host.toLowerCase() !== 'gitlab.com')
    );
  }

  providerNameOf(account: VcsAccount): string {
    return this.i18n.t(hostingProviderLabelKey(account.provider));
  }

  initialsOf(account: VcsAccount): string {
    return accountInitials(account);
  }

  iconOf(account: VcsAccount): 'github' | 'github-enterprise' | 'gitlab' {
    return hostingProviderIcon(account.provider);
  }

  authSourceKey(account: VcsAccount): string {
    return AUTH_SOURCE_LABEL_KEYS[account.authSource];
  }

  accountStateKey(account: VcsAccount): string {
    return ACCOUNT_STATE_LABEL_KEYS[account.state];
  }

  formatError(err: HostingErrorInfo): string {
    if (err.messageKey) {
      const translated = this.i18n.t(err.messageKey, { detail: err.detail });
      if (translated !== err.messageKey) {
        return translated;
      }
    }
    return err.detail;
  }
}
