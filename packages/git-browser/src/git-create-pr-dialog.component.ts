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
import { DcIconComponent, I18nService, ModalDialogComponent } from '@dev-commander/ui-kit';
import {
  HostingCreatedPullRequest,
  HostingPullRequestContext,
  VcsAccount,
} from './clone/git-hosting.api';
import {
  ACCOUNT_STATE_LABEL_KEYS,
  HostingErrorInfo,
  accountDisplayLabel,
  formatRateLimitResetTime,
  hostingErrorInfo,
  hostingProviderIcon,
} from './clone/hosting-accounts.models';
import { GIT_BACKEND_API } from './git-backend.api';

/** Builds the provider web creation URL for the "Open on GitHub/GitLab instead" fallback button. */
export function buildBrowserPrCreateUrl(
  context: HostingPullRequestContext,
  headBranch: string,
): string {
  const base = context.repoWebUrl.replace(/\/+$/, '');
  const branch = headBranch.trim();
  if (context.provider === 'gitlab') {
    return branch
      ? `${base}/-/merge_requests/new?merge_request%5Bsource_branch%5D=${encodeURIComponent(branch)}`
      : `${base}/-/merge_requests/new`;
  }
  if (!branch) {
    return `${base}/compare`;
  }
  const encoded = branch
    .split('/')
    .filter(Boolean)
    .map((segment) => encodeURIComponent(segment))
    .join('/');
  return `${base}/compare/${encoded}?expand=1`;
}

/**
 * Lazy-loaded In-IDE Pull Request / Merge Request creation dialog for GitHub, GitHub Enterprise,
 * and GitLab. Opens when a local repository remote matches at least one connected hosting account.
 */
@Component({
  selector: 'dc-git-create-pr-dialog',
  imports: [DcIconComponent, ModalDialogComponent],
  styleUrls: ['./git-sync-dialogs.css', './git-create-pr-dialog.component.css'],
  template: `
    <dc-modal-dialog [open]="open()" [title]="dialogTitle()" width="560px" (closed)="closed.emit()">
      <div class="dc-gsd-body" data-testid="git-pr-create-dialog">
        @if (createdPr(); as pr) {
          <div class="dc-pr-created-card" data-testid="git-pr-created" role="status">
            <div class="dc-pr-created-title-row">
              <dc-icon [name]="providerIcon()" [size]="16" tone="success" />
              <span data-testid="git-pr-created-heading">{{ createdHeading(pr) }}</span>
              @if (pr.draft) {
                <span class="dc-gsd-badge" data-testid="git-pr-created-draft">
                  {{ i18n.t('git.prCreate.draftBadge') }}
                </span>
              }
            </div>
            <div class="dc-pr-created-subject">{{ pr.title }}</div>
            <div class="dc-pr-created-route">{{ createdRoute(pr) }}</div>
            <button
              type="button"
              class="dc-pr-url-btn"
              data-testid="git-pr-created-link"
              (click)="openExternalUrl.emit(pr.url)"
            >
              <dc-icon name="external-link" [size]="13" tone="accent" />
              <span>{{ pr.url }}</span>
            </button>
          </div>
        } @else {
          <div class="dc-pr-head">
            <div class="dc-pr-repo-meta">
              <dc-icon [name]="providerIcon()" [size]="16" tone="accent" />
              <div class="dc-pr-repo-text">
                <span class="dc-pr-repo-label">{{ i18n.t('git.prCreate.repository') }}</span>
                <span class="dc-pr-repo-name" data-testid="git-pr-repo">
                  {{ context().repositoryPath }}
                </span>
              </div>
            </div>
            <span class="dc-pr-host-pill" data-testid="git-pr-host">{{ context().host }}</span>
          </div>

          <form
            id="dc-git-pr-create-form"
            class="dc-pr-form"
            novalidate
            (submit)="onSubmit($event)"
          >
            <div class="dc-gsd-grid">
              @if (context().accounts.length > 1) {
                <label for="dc-git-pr-account">{{ i18n.t('git.prCreate.account') }}</label>
                <select
                  id="dc-git-pr-account"
                  class="dc-gsd-select"
                  data-testid="git-pr-account"
                  [disabled]="busy()"
                  [value]="selectedAccountId()"
                  (change)="onAccountChange($event)"
                >
                  @for (acc of context().accounts; track acc.id) {
                    <option [value]="acc.id" [selected]="acc.id === selectedAccountId()">
                      {{ accountLabel(acc) }}
                    </option>
                  }
                </select>
              } @else {
                <span id="dc-git-pr-account-label">{{ i18n.t('git.prCreate.account') }}</span>
                <span
                  aria-labelledby="dc-git-pr-account-label"
                  class="dc-gsd-mono"
                  data-testid="git-pr-account"
                >
                  {{ selectedAccountLabel() }}
                </span>
              }
            </div>

            @if (accountWarningText(); as warning) {
              <div class="dc-pr-warning" data-testid="git-pr-account-warning" role="note">
                <dc-icon name="warning" [size]="14" tone="warning" />
                <span>{{ warning }}</span>
              </div>
            }

            <div class="dc-pr-branch-grid">
              <div class="dc-pr-field">
                <label for="dc-git-pr-head">{{ i18n.t('git.prCreate.headBranch') }}</label>
                <select
                  #headSelect
                  id="dc-git-pr-head"
                  class="dc-gsd-select dc-gsd-mono"
                  [class.dc-pr-input-invalid]="showSameBranchesError()"
                  data-testid="git-pr-head-branch"
                  [disabled]="busy()"
                  [attr.aria-invalid]="showSameBranchesError() ? 'true' : 'false'"
                  [attr.aria-describedby]="showSameBranchesError() ? 'dc-git-pr-branch-err' : null"
                  [value]="headBranch()"
                  (change)="onHeadBranchChange($event)"
                >
                  @for (branch of branchOptions(); track branch) {
                    <option [value]="branch" [selected]="branch === headBranch()">
                      {{ branch }}
                    </option>
                  }
                </select>
              </div>
              <div class="dc-pr-field">
                <label for="dc-git-pr-base">{{ i18n.t('git.prCreate.baseBranch') }}</label>
                <select
                  id="dc-git-pr-base"
                  class="dc-gsd-select dc-gsd-mono"
                  [class.dc-pr-input-invalid]="showSameBranchesError()"
                  data-testid="git-pr-base-branch"
                  [disabled]="busy()"
                  [attr.aria-invalid]="showSameBranchesError() ? 'true' : 'false'"
                  [attr.aria-describedby]="showSameBranchesError() ? 'dc-git-pr-branch-err' : null"
                  [value]="baseBranch()"
                  (change)="onBaseBranchChange($event)"
                >
                  @for (branch of branchOptions(); track branch) {
                    <option [value]="branch" [selected]="branch === baseBranch()">
                      {{ branch }}
                    </option>
                  }
                </select>
              </div>
            </div>

            @if (showSameBranchesError()) {
              <span
                id="dc-git-pr-branch-err"
                class="dc-pr-field-error"
                data-testid="git-pr-branches-error"
              >
                {{ i18n.t('git.prCreate.sameBranchesError') }}
              </span>
            }

            @if (showNoUpstreamHint()) {
              <div class="dc-gsd-note" data-testid="git-pr-no-upstream-hint" role="note">
                <dc-icon name="info" [size]="14" tone="accent" />
                <span>
                  {{ i18n.t('git.prCreate.noUpstreamHint', { remote: context().remoteName }) }}
                </span>
              </div>
            }

            <div class="dc-pr-field">
              <label for="dc-git-pr-title">{{ i18n.t('git.prCreate.titleLabel') }}</label>
              <input
                #titleInput
                id="dc-git-pr-title"
                type="text"
                class="dc-gsd-input"
                [class.dc-pr-input-invalid]="showTitleError()"
                data-autofocus="true"
                data-testid="git-pr-title"
                required
                [placeholder]="i18n.t('git.prCreate.titlePlaceholder')"
                [disabled]="busy()"
                [attr.aria-invalid]="showTitleError() ? 'true' : 'false'"
                [attr.aria-describedby]="showTitleError() ? 'dc-git-pr-title-err' : null"
                [value]="title()"
                (input)="onTitleInput($event)"
                (blur)="titleTouched.set(true)"
              />
              @if (showTitleError()) {
                <span
                  id="dc-git-pr-title-err"
                  class="dc-pr-field-error"
                  data-testid="git-pr-title-error"
                >
                  {{ i18n.t('git.prCreate.titleRequired') }}
                </span>
              }
            </div>

            <div class="dc-pr-field">
              <label for="dc-git-pr-description">
                {{ i18n.t('git.prCreate.descriptionLabel') }}
              </label>
              <textarea
                id="dc-git-pr-description"
                class="dc-pr-textarea"
                data-testid="git-pr-description"
                rows="4"
                [placeholder]="i18n.t('git.prCreate.descriptionPlaceholder')"
                [disabled]="busy()"
                [value]="description()"
                (input)="onDescriptionInput($event)"
              ></textarea>
            </div>

            <label class="dc-gsd-option">
              <input
                type="checkbox"
                data-testid="git-pr-draft"
                [disabled]="busy()"
                [checked]="draft()"
                (change)="onDraftChange($event)"
              />
              <span>{{ draftLabel() }}</span>
            </label>

            @if (apiError(); as err) {
              <div class="dc-gsd-error" data-testid="git-pr-create-error" role="alert">
                <span class="dc-gsd-error-text">{{ formatError(err) }}</span>
              </div>
            }
          </form>
        }
      </div>

      <div dcModalFooter class="dc-pr-footer">
        @if (createdPr(); as pr) {
          <span></span>
          <div class="dc-pr-footer-right">
            <button
              type="button"
              class="dc-gsd-btn"
              data-testid="git-pr-created-close"
              (click)="closed.emit()"
            >
              {{ i18n.t('common.close') }}
            </button>
            <button
              #createdOpenBtn
              type="button"
              class="dc-gsd-btn dc-gsd-btn-primary"
              data-testid="git-pr-created-open"
              data-autofocus="true"
              (click)="openExternalUrl.emit(pr.url)"
            >
              {{ i18n.t('git.prCreate.openCreated') }}
            </button>
          </div>
        } @else {
          <button
            type="button"
            class="dc-gsd-link"
            data-testid="git-pr-open-browser"
            [disabled]="busy()"
            (click)="openInBrowser()"
          >
            {{ openOnBrowserLabel() }}
          </button>
          <div class="dc-pr-footer-right">
            <button
              type="button"
              class="dc-gsd-btn"
              data-testid="git-pr-cancel"
              [disabled]="busy()"
              (click)="closed.emit()"
            >
              {{ i18n.t('common.cancel') }}
            </button>
            <button
              type="submit"
              form="dc-git-pr-create-form"
              class="dc-gsd-btn dc-gsd-btn-primary"
              data-testid="git-pr-submit"
              [disabled]="busy() || !selectedAccountId() || branchOptions().length === 0"
            >
              {{ busy() ? i18n.t('git.prCreate.submitting') : submitLabel() }}
            </button>
          </div>
        }
      </div>
    </dc-modal-dialog>
  `,
})
export class GitCreatePrDialogComponent {
  readonly i18n = inject(I18nService);
  private readonly backend = inject(GIT_BACKEND_API);

  readonly open = input(false);
  readonly repoPath = input.required<string>();
  readonly context = input.required<HostingPullRequestContext>();

  readonly created = output<HostingCreatedPullRequest>();
  readonly openExternalUrl = output<string>();
  readonly closed = output<void>();

  readonly selectedAccountId = signal('');
  readonly headBranch = signal('');
  readonly baseBranch = signal('');
  readonly title = signal('');
  readonly description = signal('');
  readonly draft = signal(false);
  readonly titleTouched = signal(false);
  readonly submitted = signal(false);
  readonly busy = signal(false);
  readonly apiError = signal<HostingErrorInfo | null>(null);
  readonly createdPr = signal<HostingCreatedPullRequest | null>(null);

  private readonly titleInputRef = viewChild<ElementRef<HTMLInputElement>>('titleInput');
  private readonly headSelectRef = viewChild<ElementRef<HTMLSelectElement>>('headSelect');
  private readonly createdOpenBtnRef = viewChild<ElementRef<HTMLButtonElement>>('createdOpenBtn');

  readonly isGitLab = computed(() => this.context().provider === 'gitlab');
  readonly providerIcon = computed(() => hostingProviderIcon(this.context().provider));

  readonly dialogTitle = computed(() =>
    this.isGitLab()
      ? this.i18n.t('git.prCreate.title.gitlab')
      : this.i18n.t('git.prCreate.title.github'),
  );

  readonly draftLabel = computed(() =>
    this.isGitLab()
      ? this.i18n.t('git.prCreate.draft.gitlab')
      : this.i18n.t('git.prCreate.draft.github'),
  );

  readonly submitLabel = computed(() =>
    this.isGitLab()
      ? this.i18n.t('git.prCreate.submit.gitlab')
      : this.i18n.t('git.prCreate.submit.github'),
  );

  readonly openOnBrowserLabel = computed(() =>
    this.isGitLab()
      ? this.i18n.t('git.prCreate.openOnBrowser.gitlab')
      : this.i18n.t('git.prCreate.openOnBrowser.github'),
  );

  readonly branchOptions = computed<readonly string[]>(() => {
    const ctx = this.context();
    const set = new Set<string>(ctx.candidateBranches);
    if (ctx.currentBranch) set.add(ctx.currentBranch);
    if (ctx.upstreamBranch) set.add(ctx.upstreamBranch);
    if (ctx.defaultBaseBranch) set.add(ctx.defaultBaseBranch);
    if (this.headBranch()) set.add(this.headBranch());
    if (this.baseBranch()) set.add(this.baseBranch());
    return [...set];
  });

  readonly selectedAccount = computed<VcsAccount | null>(
    () =>
      this.context().accounts.find((a) => a.id === this.selectedAccountId()) ??
      this.context().accounts[0] ??
      null,
  );

  readonly selectedAccountLabel = computed(() => {
    const acc = this.selectedAccount();
    return acc ? accountDisplayLabel(acc) : '';
  });

  readonly accountWarningText = computed<string | null>(() => {
    const acc = this.selectedAccount();
    if (!acc || acc.state === 'ok') {
      return null;
    }
    const status = this.i18n.t(ACCOUNT_STATE_LABEL_KEYS[acc.state]);
    return this.i18n.t('git.prCreate.accountWarning', { status });
  });

  readonly showNoUpstreamHint = computed(() => {
    const ctx = this.context();
    return !ctx.upstreamBranch && !!ctx.currentBranch && this.headBranch() === ctx.currentBranch;
  });

  readonly titleInvalid = computed(() => this.title().trim().length === 0);
  readonly showTitleError = computed(
    () => (this.titleTouched() || this.submitted()) && this.titleInvalid(),
  );

  readonly sameBranchesInvalid = computed(
    () =>
      this.headBranch().trim().length > 0 && this.headBranch().trim() === this.baseBranch().trim(),
  );
  readonly showSameBranchesError = computed(() => this.submitted() && this.sameBranchesInvalid());

  constructor() {
    effect(() => {
      const isOpen = this.open();
      const ctx = this.context();
      if (!isOpen) return;
      untracked(() => this.resetFromContext(ctx));
    });

    effect(() => {
      const pr = this.createdPr();
      const btn = this.createdOpenBtnRef()?.nativeElement;
      if (pr && btn) {
        queueMicrotask(() => btn.focus());
      }
    });
  }

  accountLabel(account: VcsAccount): string {
    return accountDisplayLabel(account);
  }

  createdHeading(pr: HostingCreatedPullRequest): string {
    return pr.provider === 'gitlab'
      ? this.i18n.t('git.prCreate.created.gitlab', { number: pr.number })
      : this.i18n.t('git.prCreate.created.github', { number: pr.number });
  }

  createdRoute(pr: HostingCreatedPullRequest): string {
    return `${pr.headBranch} -> ${pr.baseBranch}`;
  }

  onAccountChange(event: Event): void {
    this.selectedAccountId.set((event.target as HTMLSelectElement).value);
    this.apiError.set(null);
  }

  onHeadBranchChange(event: Event): void {
    this.headBranch.set((event.target as HTMLSelectElement).value);
    this.apiError.set(null);
  }

  onBaseBranchChange(event: Event): void {
    this.baseBranch.set((event.target as HTMLSelectElement).value);
    this.apiError.set(null);
  }

  onTitleInput(event: Event): void {
    this.title.set((event.target as HTMLInputElement).value);
    this.apiError.set(null);
  }

  onDescriptionInput(event: Event): void {
    this.description.set((event.target as HTMLTextAreaElement).value);
    this.apiError.set(null);
  }

  onDraftChange(event: Event): void {
    this.draft.set((event.target as HTMLInputElement).checked);
  }

  openInBrowser(): void {
    this.openExternalUrl.emit(buildBrowserPrCreateUrl(this.context(), this.headBranch()));
    this.closed.emit();
  }

  async onSubmit(event: Event): Promise<void> {
    event.preventDefault();
    if (this.busy()) return;
    this.submitted.set(true);
    this.apiError.set(null);

    if (this.sameBranchesInvalid()) {
      queueMicrotask(() => this.headSelectRef()?.nativeElement.focus());
      return;
    }
    if (this.titleInvalid()) {
      queueMicrotask(() => this.titleInputRef()?.nativeElement.focus());
      return;
    }

    const createFn = this.backend.createHostingPullRequest?.bind(this.backend);
    if (!createFn) return;

    this.busy.set(true);
    try {
      const pr = await createFn({
        repoPath: this.repoPath(),
        accountId: this.selectedAccountId(),
        remoteName: this.context().remoteName,
        title: this.title().trim(),
        description: this.description(),
        headBranch: this.headBranch().trim(),
        baseBranch: this.baseBranch().trim(),
        draft: this.draft(),
      });
      this.createdPr.set(pr);
      this.created.emit(pr);
    } catch (err: unknown) {
      this.apiError.set(hostingErrorInfo(err));
    } finally {
      this.busy.set(false);
    }
  }

  formatError(err: HostingErrorInfo): string {
    if (err.kind === 'insufficientScope') {
      return this.i18n.t('git.prCreate.insufficientScope');
    }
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

  private resetFromContext(ctx: HostingPullRequestContext): void {
    const candidates = ctx.candidateBranches;
    const head = ctx.upstreamBranch ?? ctx.currentBranch ?? candidates[0] ?? '';
    const base = ctx.defaultBaseBranch ?? candidates.find((b) => b !== head) ?? candidates[0] ?? '';
    this.selectedAccountId.set(ctx.accounts[0]?.id ?? '');
    this.headBranch.set(head);
    this.baseBranch.set(base);
    this.title.set(ctx.suggestedTitle?.trim() ?? '');
    this.description.set('');
    this.draft.set(false);
    this.titleTouched.set(false);
    this.submitted.set(false);
    this.busy.set(false);
    this.apiError.set(null);
    this.createdPr.set(null);
  }
}
