import {
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
  viewChild,
} from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import { GIT_BACKEND_API } from '../git-backend.token';
import type { VcsAccount, VcsHostingProvider } from './git-hosting.api';
import {
  HostingErrorInfo,
  accountDisplayLabel,
  formatRateLimitResetTime,
  hostingErrorInfo,
  hostingProviderIcon,
  hostingProviderLabelKey,
  tokenCreationUrlForProvider,
} from './hosting-accounts.models';

let loginFormSeq = 0;

/**
 * Reusable VCS Hosting Account login form (Prompt 035).
 *
 * Shared by the Clone Repository dialog (empty provider state, `Add Account...`, `Log In Again`)
 * and `Settings > Version Control > Hosting Accounts`.
 *
 * Security: `token` input uses `type="password"` and `autocomplete="off"`, and is wiped from
 * component state immediately on submit before awaiting IPC.
 */
@Component({
  selector: 'dc-hosting-account-login-form',
  imports: [DcIconComponent],
  styleUrls: [
    './clone-repository-dialog.component.css',
    './clone-fields.css',
    './hosting-styles.css',
  ],
  template: `
    <div class="dc-hosting-box" data-testid="hosting-login-form">
      <div class="dc-hosting-card">
        <div class="dc-hosting-identity">
          <dc-icon [name]="providerIcon()" [size]="16" tone="accent" />
          <h3 class="dc-hosting-title">
            {{ i18n.t('clone.hosting.loginTitle', { provider: providerLabel() }) }}
          </h3>
        </div>
        <p class="dc-hosting-subtitle">
          {{ i18n.t('clone.hosting.loginSubtitle', { provider: providerLabel() }) }}
        </p>

        @if (filteredCliAccounts().length > 0) {
          <div class="dc-hosting-cli-block" data-testid="hosting-cli-section">
            <strong class="dc-hosting-title">{{ cliHeading() }}</strong>
            <p class="dc-hosting-hint">{{ i18n.t('clone.hosting.cliSectionHint') }}</p>
            <div class="dc-hosting-cli-list">
              @for (cli of filteredCliAccounts(); track cli.id) {
                <button
                  type="button"
                  class="dc-clone-btn"
                  data-testid="hosting-cli-adopt-btn"
                  [disabled]="submitting() || disabled()"
                  (click)="adoptCliAccount(cli)"
                >
                  {{ i18n.t('clone.hosting.cliAdoptBtn', { label: cliLabel(cli) }) }}
                </button>
              }
            </div>
          </div>
        }

        <form class="dc-hosting-form" novalidate (submit)="submitToken($event)">
          <strong class="dc-hosting-title">{{ i18n.t('clone.hosting.loginWithToken') }}</strong>

          <div class="dc-hosting-form-grid">
            @if (showProviderPicker()) {
              <label class="dc-clone-label" [for]="ids.provider">{{
                i18n.t('clone.hosting.providerLabel')
              }}</label>
              <select
                class="dc-hosting-select"
                data-testid="hosting-provider-select"
                [id]="ids.provider"
                [value]="effectiveProvider()"
                [disabled]="submitting() || disabled()"
                (change)="onProviderChange($event)"
              >
                <option value="github">{{ i18n.t('clone.source.github') }}</option>
                <option value="githubEnterprise">
                  {{ i18n.t('clone.source.githubEnterprise') }}
                </option>
                <option value="gitlab">{{ i18n.t('clone.source.gitlab') }}</option>
              </select>
            }

            @if (needsServerField()) {
              <label class="dc-clone-label" [for]="ids.server">{{
                i18n.t('clone.hosting.serverLabel')
              }}</label>
              <input
                type="text"
                inputmode="url"
                autocapitalize="none"
                autocorrect="off"
                class="dc-clone-input"
                spellcheck="false"
                data-testid="hosting-server-input"
                [id]="ids.server"
                [placeholder]="serverPlaceholder()"
                [value]="serverUrl()"
                [disabled]="submitting() || disabled()"
                [attr.aria-invalid]="error()?.kind === 'invalidServerUrl' ? 'true' : null"
                [attr.aria-describedby]="error() ? ids.error : null"
                (input)="onServerInput($event)"
              />
            }

            <label class="dc-clone-label" [for]="ids.token">{{
              i18n.t('clone.hosting.tokenLabel')
            }}</label>
            <input
              #tokenInput
              type="password"
              autocomplete="off"
              spellcheck="false"
              class="dc-clone-input"
              data-testid="hosting-token-input"
              [id]="ids.token"
              [placeholder]="i18n.t('clone.hosting.tokenPlaceholder')"
              [value]="token()"
              [disabled]="submitting() || disabled()"
              [attr.aria-invalid]="error() ? 'true' : null"
              [attr.aria-describedby]="error() ? ids.error : ids.scope"
              (input)="onTokenInput($event)"
            />
          </div>

          <p class="dc-hosting-hint" [id]="ids.scope">{{ scopeHint() }}</p>

          @if (error(); as err) {
            <div
              class="dc-clone-error"
              role="alert"
              data-testid="hosting-login-error"
              [id]="ids.error"
            >
              <div class="dc-clone-error-head">
                <dc-icon name="error" [size]="14" tone="danger" />
                <span>{{ formatError(err) }}</span>
              </div>
            </div>
          }

          <div class="dc-hosting-form-actions">
            @if (tokenLink(); as link) {
              <button
                type="button"
                class="dc-hosting-link-btn"
                data-testid="hosting-generate-token-link"
                [disabled]="submitting() || disabled()"
                (click)="openExternalUrl.emit(link.url)"
              >
                <dc-icon name="external-link" [size]="12" />
                <span>{{
                  i18n.t('clone.hosting.generateTokenLink', { host: link.hostLabel })
                }}</span>
              </button>
            } @else {
              <span></span>
            }

            <div class="dc-hosting-btn-row">
              @if (showCancel()) {
                <button
                  type="button"
                  class="dc-clone-btn"
                  data-testid="hosting-login-cancel"
                  [disabled]="submitting()"
                  (click)="cancelled.emit()"
                >
                  {{ i18n.t('clone.hosting.cancelAdd') }}
                </button>
              }
              <button
                type="submit"
                class="dc-clone-btn dc-clone-btn-primary"
                data-testid="hosting-login-submit"
                [disabled]="!canSubmit()"
              >
                {{
                  submitting()
                    ? i18n.t('clone.hosting.connecting')
                    : i18n.t('clone.hosting.connectBtn')
                }}
              </button>
            </div>
          </div>
        </form>
      </div>
    </div>
  `,
})
export class HostingAccountLoginFormComponent {
  readonly i18n = inject(I18nService);
  private readonly backend = inject(GIT_BACKEND_API);

  readonly provider = input.required<VcsHostingProvider>();
  readonly initialServerUrl = input<string | null>(null);
  readonly cliAccounts = input<readonly VcsAccount[]>([]);
  readonly showCancel = input(false);
  readonly showProviderPicker = input(false);
  readonly disabled = input(false);

  readonly accountConnected = output<VcsAccount>();
  readonly cancelled = output<void>();
  readonly openExternalUrl = output<string>();

  readonly selectedProvider = signal<VcsHostingProvider | null>(null);
  readonly serverUrl = signal('');
  readonly token = signal('');
  readonly submitting = signal(false);
  readonly error = signal<HostingErrorInfo | null>(null);

  private readonly seq = ++loginFormSeq;
  readonly ids = {
    provider: `dc-hosting-provider-${this.seq}`,
    server: `dc-hosting-server-${this.seq}`,
    token: `dc-hosting-token-${this.seq}`,
    scope: `dc-hosting-scope-${this.seq}`,
    error: `dc-hosting-err-${this.seq}`,
  };
  private readonly tokenInputEl = viewChild<ElementRef<HTMLInputElement>>('tokenInput');

  readonly effectiveProvider = computed<VcsHostingProvider>(
    () => (this.showProviderPicker() ? this.selectedProvider() : null) ?? this.provider(),
  );

  readonly providerIcon = computed(() => hostingProviderIcon(this.effectiveProvider()));
  readonly providerLabel = computed(() =>
    this.i18n.t(hostingProviderLabelKey(this.effectiveProvider())),
  );
  readonly needsServerField = computed(() => this.effectiveProvider() !== 'github');

  readonly serverPlaceholder = computed(() =>
    this.effectiveProvider() === 'gitlab'
      ? this.i18n.t('clone.hosting.serverPlaceholderGitlab')
      : this.i18n.t('clone.hosting.serverPlaceholderGhes'),
  );

  readonly scopeHint = computed(() =>
    this.effectiveProvider() === 'gitlab'
      ? this.i18n.t('clone.hosting.tokenScopeGitlab')
      : this.i18n.t('clone.hosting.tokenScopeGithub'),
  );

  readonly cliHeading = computed(() =>
    this.effectiveProvider() === 'gitlab'
      ? this.i18n.t('clone.hosting.useCliGitlab')
      : this.i18n.t('clone.hosting.useCliGithub'),
  );

  readonly filteredCliAccounts = computed(() => {
    const p = this.effectiveProvider();
    return this.cliAccounts().filter((acc) => acc.provider === p);
  });

  readonly tokenLink = computed(() =>
    tokenCreationUrlForProvider(this.effectiveProvider(), this.serverUrl()),
  );

  readonly canSubmit = computed(() => {
    if (this.submitting() || this.disabled()) {
      return false;
    }
    if (!this.token().trim()) {
      return false;
    }
    if (this.effectiveProvider() === 'githubEnterprise' && !this.serverUrl().trim()) {
      return false;
    }
    return true;
  });

  constructor() {
    effect(() => {
      const p = this.effectiveProvider();
      const init = this.initialServerUrl();
      untracked(() => {
        if (init && init.trim()) {
          this.serverUrl.set(init.trim());
        } else if (p === 'gitlab') {
          this.serverUrl.set('https://gitlab.com');
        } else {
          this.serverUrl.set('');
        }
        this.error.set(null);
      });
    });
  }

  cliLabel(account: VcsAccount): string {
    return accountDisplayLabel(account);
  }

  onProviderChange(event: Event): void {
    const val = (event.target as HTMLSelectElement).value as VcsHostingProvider;
    this.selectedProvider.set(val);
    this.error.set(null);
  }

  onServerInput(event: Event): void {
    this.serverUrl.set((event.target as HTMLInputElement).value);
    if (this.error()) {
      this.error.set(null);
    }
  }

  onTokenInput(event: Event): void {
    this.token.set((event.target as HTMLInputElement).value);
    if (this.error()) {
      this.error.set(null);
    }
  }

  async adoptCliAccount(account: VcsAccount): Promise<void> {
    if (this.submitting() || this.disabled()) {
      return;
    }
    this.submitting.set(true);
    this.error.set(null);
    try {
      const connected = await this.backend.addCliHostingAccount(
        account.provider,
        account.host,
        account.username,
      );
      this.accountConnected.emit(connected);
    } catch (err) {
      this.error.set(hostingErrorInfo(err));
    } finally {
      this.submitting.set(false);
    }
  }

  async submitToken(event: Event): Promise<void> {
    event.preventDefault();
    if (!this.canSubmit()) {
      return;
    }
    const provider = this.effectiveProvider();
    const server = this.needsServerField() ? this.serverUrl().trim() || null : null;
    const rawToken = this.token();
    // Wipe token from component signal & DOM input IMMEDIATELY before awaiting IPC.
    this.token.set('');
    const inputEl = this.tokenInputEl()?.nativeElement;
    if (inputEl) {
      inputEl.value = '';
    }
    this.submitting.set(true);
    this.error.set(null);
    try {
      const connected = await this.backend.addTokenHostingAccount(provider, server, rawToken);
      this.accountConnected.emit(connected);
    } catch (err) {
      this.error.set(hostingErrorInfo(err));
    } finally {
      this.submitting.set(false);
    }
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
}
