import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import {
  DcIconComponent,
  DesktopRuntimeService,
  ModalDialogComponent,
} from '@dev-commander/ui-kit';
import {
  CreateGistDraft,
  CreateGistResult,
  GistProvider,
  GistVisibility,
} from './tab-actions.models';

let gistIdSeq = 0;

const SENSITIVE_PATTERN_CHECKS: readonly RegExp[] = [
  /AKIA[0-9A-Z]{16}/,
  /gh[pousr]_[A-Za-z0-9]{20,}/,
  /glpat-[A-Za-z0-9_-]{16,}/,
  /sk-[A-Za-z0-9]{20,}/,
  /-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----/,
];

function computeDeterministicGistHash(seed: string): string {
  let hash = 2166136261;
  for (let i = 0; i < seed.length; i += 1) {
    hash ^= seed.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(16).padStart(8, '0');
}

function containsPotentialSecret(text: string): boolean {
  return SENSITIVE_PATTERN_CHECKS.some((pattern) => pattern.test(text));
}

@Component({
  selector: 'dc-create-gist-dialog',
  imports: [ModalDialogComponent, DcIconComponent],
  template: `
    <dc-modal-dialog [open]="open()" title="Create Gist..." width="560px" (closed)="close()">
      <form class="dc-gist-form" (submit)="onSubmit($event)">
        <div class="dc-gist-field">
          <span class="dc-gist-label">Provider</span>
          <div class="dc-gist-segment" role="group" aria-label="Gist hosting provider">
            <button
              type="button"
              class="dc-gist-seg-btn"
              [class.active]="provider() === 'github'"
              [attr.aria-pressed]="provider() === 'github'"
              (click)="setProvider('github')"
            >
              <dc-icon name="git-branch" [size]="13" />
              <span>GitHub Gist</span>
            </button>
            <button
              type="button"
              class="dc-gist-seg-btn"
              [class.active]="provider() === 'gitlab'"
              [attr.aria-pressed]="provider() === 'gitlab'"
              (click)="setProvider('gitlab')"
            >
              <dc-icon name="code" [size]="13" />
              <span>GitLab Snippet</span>
            </button>
          </div>
          <div class="dc-gist-auth-line">
            <dc-icon
              [name]="isProviderAuthenticated() ? 'check-circle' : 'warning'"
              [tone]="isProviderAuthenticated() ? 'success' : 'warning'"
              [size]="13"
            />
            <span>{{ providerStatusLabel() }}</span>
          </div>
        </div>

        <div class="dc-gist-field">
          <label class="dc-gist-label" [for]="fileNameId">File name</label>
          <input
            [id]="fileNameId"
            type="text"
            class="dc-gist-input"
            data-autofocus="true"
            required
            autocomplete="off"
            placeholder="example.ts"
            [value]="fileName()"
            [attr.aria-invalid]="validationError() !== null && fileName().trim().length === 0"
            (input)="onFileNameInput($event)"
          />
        </div>

        <div class="dc-gist-field">
          <label class="dc-gist-label" [for]="descriptionId">Description (optional)</label>
          <input
            [id]="descriptionId"
            type="text"
            class="dc-gist-input"
            autocomplete="off"
            placeholder="Short summary for this gist or snippet..."
            [value]="description()"
            (input)="onDescriptionInput($event)"
          />
        </div>

        <fieldset class="dc-gist-fieldset">
          <legend class="dc-gist-label">Visibility</legend>
          <div class="dc-gist-radio-row">
            <label class="dc-gist-radio-card" [class.active]="visibility() === 'secret'">
              <input
                type="radio"
                [name]="visibilityGroupName"
                value="secret"
                [checked]="visibility() === 'secret'"
                (change)="setVisibility('secret')"
              />
              <dc-icon name="lock" [size]="14" tone="success" />
              <span class="dc-gist-radio-copy">
                <span class="dc-gist-radio-title">Secret (Default)</span>
                <span class="dc-gist-radio-sub">Unlisted link; not indexed in public search</span>
              </span>
            </label>

            <label class="dc-gist-radio-card" [class.active]="visibility() === 'public'">
              <input
                type="radio"
                [name]="visibilityGroupName"
                value="public"
                [checked]="visibility() === 'public'"
                (change)="setVisibility('public')"
              />
              <dc-icon name="external-link" [size]="14" tone="warning" />
              <span class="dc-gist-radio-copy">
                <span class="dc-gist-radio-title">Public</span>
                <span class="dc-gist-radio-sub">Discoverable by anyone on the internet</span>
              </span>
            </label>
          </div>
        </fieldset>

        @if (visibility() === 'public') {
          <div class="dc-gist-banner dc-gist-banner-warn" role="alert">
            <dc-icon name="shield-alert" [size]="16" tone="warning" />
            <div>
              <strong>Public visibility warning:</strong> This snippet will be publicly visible and
              searchable. Confirm that no credentials, API keys, or proprietary code are included.
            </div>
          </div>
        }

        @if (secretDetectedInDraft()) {
          <div class="dc-gist-banner dc-gist-banner-danger" role="alert">
            <dc-icon name="shield-alert" [size]="16" tone="danger" />
            <div>
              <strong>Potential secret detected:</strong> Content appears to contain a token or
              private key pattern. Redact sensitive values before publishing.
            </div>
          </div>
        }

        <div class="dc-gist-summary">
          <dc-icon name="file-code" [size]="14" tone="accent" />
          <span>{{ scopeSummary() }}</span>
          <span class="dc-gist-pill">{{ lineCount() }} lines</span>
          <span class="dc-gist-pill">{{ charCount() }} chars</span>
        </div>

        <div class="dc-gist-checks">
          <label class="dc-gist-check" [for]="openBrowserId">
            <input
              [id]="openBrowserId"
              type="checkbox"
              [checked]="openInBrowser()"
              (change)="onOpenInBrowserChange($event)"
            />
            <span>Open in browser after creation</span>
          </label>
          <label class="dc-gist-check" [for]="copyUrlId">
            <input
              [id]="copyUrlId"
              type="checkbox"
              [checked]="copyUrlToClipboard()"
              (change)="onCopyUrlChange($event)"
            />
            <span>Copy URL to clipboard</span>
          </label>
        </div>

        @if (validationError(); as err) {
          <div class="dc-gist-banner dc-gist-banner-danger" role="alert">
            <dc-icon name="error" [size]="15" tone="danger" />
            <span>{{ err }}</span>
          </div>
        }

        @if (createdResult(); as result) {
          <div class="dc-gist-banner dc-gist-banner-ok" role="status" aria-live="polite">
            <dc-icon name="check-circle" [size]="15" tone="success" />
            <div class="dc-gist-result-copy">
              <span>
                Created {{ result.visibility }}
                {{ result.provider === 'github' ? 'GitHub Gist' : 'GitLab Snippet' }}:
              </span>
              <code class="dc-gist-url">{{ result.url }}</code>
            </div>
            <button type="button" class="dc-gist-btn" (click)="copyCreatedUrl(result.url)">
              <dc-icon name="copy" [size]="12" />
              <span>Copy URL</span>
            </button>
          </div>
        }
      </form>

      <div dcModalFooter class="dc-gist-footer">
        <button type="button" class="dc-gist-btn" (click)="close()">Cancel</button>
        <button
          type="button"
          class="dc-gist-btn dc-gist-btn-primary"
          [disabled]="submitting()"
          (click)="submitGist()"
        >
          <dc-icon name="external-link" [size]="13" />
          <span>{{ submitting() ? 'Creating...' : submitButtonLabel() }}</span>
        </button>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-gist-form {
      display: flex;
      flex-direction: column;
      gap: 12px;
      font-family: var(--dc-font-ui);
      color: var(--dc-text);
    }

    .dc-gist-field {
      display: flex;
      flex-direction: column;
      gap: 5px;
    }

    .dc-gist-fieldset {
      margin: 0;
      padding: 0;
      border: none;
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-gist-label {
      font-size: 12px;
      font-weight: 600;
      color: var(--dc-text);
    }

    .dc-gist-input {
      height: 30px;
      padding: 4px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-gist-input:focus-visible,
    .dc-gist-seg-btn:focus-visible,
    .dc-gist-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-gist-segment {
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 6px;
    }

    .dc-gist-seg-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 6px;
      min-height: 30px;
      padding: 4px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-size: 12px;
      font-weight: 500;
      cursor: pointer;
    }

    .dc-gist-seg-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-gist-seg-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-gist-auth-line {
      display: flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-gist-radio-row {
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 8px;
    }

    .dc-gist-radio-card {
      display: flex;
      align-items: flex-start;
      gap: 8px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      cursor: pointer;
    }

    .dc-gist-radio-card.active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
    }

    .dc-gist-radio-copy {
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-gist-radio-title {
      font-size: 12px;
      font-weight: 600;
    }

    .dc-gist-radio-sub {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-gist-banner {
      display: flex;
      align-items: flex-start;
      gap: 8px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      font-size: 12px;
      line-height: 1.4;
    }

    .dc-gist-banner-warn {
      border-color: var(--dc-warning);
      background: color-mix(in oklab, var(--dc-warning) 14%, var(--dc-bg-surface));
    }

    .dc-gist-banner-danger {
      border-color: var(--dc-danger);
      background: color-mix(in oklab, var(--dc-danger) 14%, var(--dc-bg-surface));
    }

    .dc-gist-banner-ok {
      align-items: center;
      border-color: var(--dc-success);
      background: color-mix(in oklab, var(--dc-success) 12%, var(--dc-bg-surface));
    }

    .dc-gist-summary {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 6px 10px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      font-size: 12px;
    }

    .dc-gist-pill {
      padding: 1px 6px;
      border-radius: 999px;
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border-subtle);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-gist-checks {
      display: flex;
      flex-wrap: wrap;
      gap: 14px;
    }

    .dc-gist-check {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
      cursor: pointer;
    }

    .dc-gist-result-copy {
      flex: 1;
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-gist-url {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-accent);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-gist-footer {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    .dc-gist-btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      min-height: 28px;
      padding: 0 12px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      cursor: pointer;
    }

    .dc-gist-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-gist-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .dc-gist-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-gist-btn-primary:hover:not(:disabled) {
      background: var(--dc-accent);
      filter: brightness(1.06);
    }
  `,
})
export class CreateGistDialogComponent {
  readonly open = input<boolean>(false);
  readonly initialFileName = input<string>('snippet.ts');
  readonly initialContent = input<string>('');
  readonly selectionOnly = input<boolean>(false);
  readonly authenticatedProviders = input<readonly GistProvider[]>(['github', 'gitlab']);
  readonly providerSubmit = input<((draft: CreateGistDraft) => Promise<CreateGistResult>) | null>(
    null,
  );

  readonly gistCreated = output<CreateGistResult>();
  readonly closed = output<void>();

  private readonly runtime = inject(DesktopRuntimeService);
  private readonly instanceSeq = ++gistIdSeq;
  readonly fileNameId = `dc-gist-filename-${this.instanceSeq}`;
  readonly descriptionId = `dc-gist-desc-${this.instanceSeq}`;
  readonly visibilityGroupName = `dc-gist-visibility-${this.instanceSeq}`;
  readonly openBrowserId = `dc-gist-open-browser-${this.instanceSeq}`;
  readonly copyUrlId = `dc-gist-copy-url-${this.instanceSeq}`;

  readonly fileName = signal<string>('snippet.ts');
  readonly description = signal<string>('');
  readonly visibility = signal<GistVisibility>('secret');
  readonly provider = signal<GistProvider>('github');
  readonly openInBrowser = signal<boolean>(true);
  readonly copyUrlToClipboard = signal<boolean>(true);
  readonly submitting = signal<boolean>(false);
  readonly validationError = signal<string | null>(null);
  readonly createdResult = signal<CreateGistResult | null>(null);

  readonly lineCount = computed<number>(() => {
    const content = this.initialContent();
    if (!content) {
      return 0;
    }
    return content.split(/\r?\n/).length;
  });

  readonly charCount = computed<number>(() => this.initialContent().length);

  readonly scopeSummary = computed<string>(() =>
    this.selectionOnly() ? 'Selected editor range' : 'Entire active file',
  );

  readonly isProviderAuthenticated = computed<boolean>(() =>
    this.authenticatedProviders().includes(this.provider()),
  );

  readonly providerStatusLabel = computed<string>(() => {
    const prov = this.provider();
    if (this.isProviderAuthenticated()) {
      return prov === 'github'
        ? 'Authenticated via gh CLI / GitHub session (token never logged)'
        : 'Authenticated via glab CLI / GitLab session (token never logged)';
    }
    return prov === 'github'
      ? 'GitHub CLI not authenticated. Run "gh auth login" to publish Gists.'
      : 'GitLab CLI not authenticated. Run "glab auth login" to publish Snippets.';
  });

  readonly secretDetectedInDraft = computed<boolean>(
    () =>
      containsPotentialSecret(this.initialContent()) || containsPotentialSecret(this.description()),
  );

  readonly submitButtonLabel = computed<string>(() => {
    const vis = this.visibility() === 'secret' ? 'Secret' : 'Public';
    return this.provider() === 'github' ? `Create ${vis} Gist` : `Create ${vis} Snippet`;
  });

  constructor() {
    effect(() => {
      if (this.open()) {
        this.fileName.set(this.initialFileName().trim() || 'snippet.ts');
        this.description.set('');
        this.visibility.set('secret');
        this.openInBrowser.set(true);
        this.copyUrlToClipboard.set(true);
        this.validationError.set(null);
        this.createdResult.set(null);
        this.submitting.set(false);
      }
    });
  }

  setProvider(provider: GistProvider): void {
    this.provider.set(provider);
    this.validationError.set(null);
  }

  setVisibility(visibility: GistVisibility): void {
    this.visibility.set(visibility);
  }

  onFileNameInput(event: Event): void {
    const el = event.target as HTMLInputElement;
    this.fileName.set(el.value);
    this.validationError.set(null);
  }

  onDescriptionInput(event: Event): void {
    const el = event.target as HTMLInputElement;
    this.description.set(el.value);
  }

  onOpenInBrowserChange(event: Event): void {
    const el = event.target as HTMLInputElement;
    this.openInBrowser.set(el.checked);
  }

  onCopyUrlChange(event: Event): void {
    const el = event.target as HTMLInputElement;
    this.copyUrlToClipboard.set(el.checked);
  }

  onSubmit(event: Event): void {
    event.preventDefault();
    void this.submitGist();
  }

  async submitGist(): Promise<void> {
    const cleanName = this.fileName().trim();
    if (!cleanName) {
      this.validationError.set('File name is required to create a gist.');
      return;
    }

    const content = this.initialContent();
    if (content.trim().length === 0) {
      this.validationError.set('Cannot publish an empty file or selection.');
      return;
    }

    if (!this.isProviderAuthenticated()) {
      const cliName = this.provider() === 'github' ? 'gh auth login' : 'glab auth login';
      this.validationError.set(
        `Authentication required for ${this.provider()}. Sign in with "${cliName}" and try again.`,
      );
      return;
    }

    const draft: CreateGistDraft = {
      fileName: cleanName,
      description: this.description().trim(),
      content,
      visibility: this.visibility(),
      provider: this.provider(),
      openInBrowser: this.openInBrowser(),
      copyUrlToClipboard: this.copyUrlToClipboard(),
      selectionOnly: this.selectionOnly(),
    };

    this.submitting.set(true);
    this.validationError.set(null);

    try {
      const customSubmit = this.providerSubmit();
      let result: CreateGistResult;
      if (customSubmit) {
        result = await customSubmit(draft);
      } else if (this.runtime.isDesktopRuntime()) {
        throw new Error(
          'Gist creation requires the desktop Git provider integration (gh/glab CLI); mock submission is disabled in desktop mode.',
        );
      } else {
        result = await this.runDeterministicMockSubmit(draft);
      }

      if (draft.copyUrlToClipboard) {
        await this.copyCreatedUrl(result.url);
      }

      this.createdResult.set(result);
      this.gistCreated.emit(result);
    } catch (error: unknown) {
      const message =
        error instanceof Error ? error.message : 'Failed to create gist due to a provider error.';
      this.validationError.set(message);
    } finally {
      this.submitting.set(false);
    }
  }

  async copyCreatedUrl(url: string): Promise<boolean> {
    try {
      const clipboard = globalThis.navigator?.clipboard;
      if (clipboard && typeof clipboard.writeText === 'function') {
        await clipboard.writeText(url);
        return true;
      }
    } catch {
      return false;
    }
    return false;
  }

  close(): void {
    this.closed.emit();
  }

  private async runDeterministicMockSubmit(draft: CreateGistDraft): Promise<CreateGistResult> {
    const hash = computeDeterministicGistHash(
      `${draft.provider}|${draft.visibility}|${draft.fileName}|${draft.description}|${draft.content.length}`,
    );
    const url =
      draft.provider === 'github'
        ? `https://gist.github.com/dev-commander/${hash}`
        : `https://gitlab.com/-/snippets/${parseInt(hash.slice(0, 6), 16)}`;

    return {
      id: `${draft.provider}-${hash}`,
      provider: draft.provider,
      visibility: draft.visibility,
      fileName: draft.fileName,
      description: draft.description,
      url,
      createdAtIso: new Date().toISOString(),
      openInBrowser: draft.openInBrowser,
      copiedUrl: draft.copyUrlToClipboard,
    };
  }
}
