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
import type { CloneFailureKind, CloneProgressPhase } from './git-clone.api';
import {
  CLONE_SOURCE_PROVIDERS,
  CloneSourceProvider,
  normalizeCloneUrlInput,
} from './clone-repository.models';
import { CloneFieldMessage, CloneRepositoryDialogState } from './clone-repository-dialog.state';
import { CloneUrlComboboxComponent } from './clone-url-combobox.component';

/** What the user chose after a successful clone. */
export interface CloneCompletion {
  readonly path: string;
  /** `open` replaces the project, `attach` adds it, `close` stays in the current project. */
  readonly action: 'open' | 'attach' | 'close';
}

let dialogSeq = 0;

const PHASE_LABELS: Record<CloneProgressPhase, string> = {
  connecting: 'clone.phase.connecting',
  counting: 'clone.phase.counting',
  compressing: 'clone.phase.compressing',
  receiving: 'clone.phase.receiving',
  resolving: 'clone.phase.resolving',
  checkingOut: 'clone.phase.checkingOut',
  done: 'clone.phase.done',
};

/** Heading and hint per failure kind. */
const FAILURE_TEXT: Record<CloneFailureKind, readonly [string, string]> = {
  authenticationFailed: [
    'clone.failure.authenticationFailed',
    'clone.failure.authenticationFailed.hint',
  ],
  hostKeyVerificationFailed: [
    'clone.failure.hostKeyVerificationFailed',
    'clone.failure.hostKeyVerificationFailed.hint',
  ],
  repositoryNotFound: ['clone.failure.repositoryNotFound', 'clone.failure.repositoryNotFound.hint'],
  networkUnreachable: ['clone.failure.networkUnreachable', 'clone.failure.networkUnreachable.hint'],
  destinationNotEmpty: [
    'clone.failure.destinationNotEmpty',
    'clone.failure.destinationNotEmpty.hint',
  ],
  invalidUrl: ['clone.failure.invalidUrl', 'clone.failure.invalidUrl.hint'],
  gitNotInstalled: ['clone.failure.gitNotInstalled', 'clone.failure.gitNotInstalled.hint'],
  cancelled: ['clone.failure.cancelled', 'clone.failure.cancelled.hint'],
  other: ['clone.failure.other', 'clone.failure.other.hint'],
};

/**
 * `Clone Repository` (PyCharm/WebStorm template): source sidebar, `Version control`, URL with
 * history, `Clone into` with automatic folder, shallow clone, progress and cancellation. Without
 * an open project the clone is opened right away; with one the dialog offers Open / Attach /
 * Close. Logic lives in `CloneRepositoryDialogState`.
 */
@Component({
  selector: 'dc-clone-repository-dialog',
  imports: [CloneUrlComboboxComponent, DcIconComponent, DropdownComponent, ModalDialogComponent],
  styleUrls: ['./clone-repository-dialog.component.css', './clone-fields.css'],
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('clone.title')"
      width="780px"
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
          @for (source of sources; track source.id; let i = $index) {
            <button
              type="button"
              role="tab"
              class="dc-clone-source"
              [id]="tabId(source)"
              [class.dc-clone-source-active]="activeSource() === source.id"
              [attr.aria-selected]="activeSource() === source.id ? 'true' : 'false'"
              [attr.aria-controls]="panelId"
              [tabindex]="activeSource() === source.id ? 0 : -1"
              (click)="activeSource.set(source.id)"
              (keydown)="onSourceKeydown($event, i)"
            >
              <dc-icon [name]="source.icon" [size]="14" tone="accent" />
              <span>{{ i18n.t(source.labelKey) }}</span>
            </button>
          }
        </div>

        <div
          class="dc-clone-panel"
          role="tabpanel"
          [id]="panelId"
          [attr.aria-labelledby]="activeTabId()"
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
                  (valueChange)="state.setUrl($event)"
                  (pasted)="state.setUrlNormalized($event)"
                  (picked)="state.setUrlNormalized($event)"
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
              </div>

              <label class="dc-clone-label" [for]="ids.dest">{{ i18n.t('clone.into') }}</label>
              <div class="dc-clone-field">
                <div class="dc-clone-path">
                  <input
                    type="text"
                    class="dc-clone-input"
                    spellcheck="false"
                    data-testid="clone-destination-input"
                    [id]="ids.dest"
                    [attr.aria-describedby]="state.destinationMessage() ? ids.destMsg : null"
                    [attr.aria-invalid]="
                      state.destinationMessage()?.severity === 'error' ? 'true' : null
                    "
                    [value]="state.destination()"
                    [disabled]="state.busy()"
                    (input)="state.setDestination(textOf($event))"
                    (keydown.enter)="startClone()"
                  />
                  <button
                    type="button"
                    class="dc-clone-icon-btn"
                    data-testid="clone-pick-directory"
                    [attr.aria-label]="i18n.t('clone.pickDirectory')"
                    [title]="i18n.t('clone.pickDirectory')"
                    [disabled]="state.busy()"
                    (click)="state.pickDirectory()"
                  >
                    <dc-icon name="folder-open" [size]="14" />
                  </button>
                </div>
                @if (state.destinationMessage(); as msg) {
                  <p
                    data-testid="clone-destination-message"
                    [id]="ids.destMsg"
                    [class]="'dc-clone-msg dc-clone-msg-' + msg.severity"
                  >
                    {{ text(msg) }}
                  </p>
                }
              </div>
            </div>

            <div class="dc-clone-shallow" role="group" [attr.aria-labelledby]="ids.shallowPrefix">
              <input
                type="checkbox"
                data-testid="clone-shallow"
                [id]="ids.shallow"
                [attr.aria-labelledby]="
                  ids.shallowPrefix + ' ' + ids.depth + ' ' + ids.shallowSuffix
                "
                [checked]="state.shallow()"
                [disabled]="state.busy()"
                (change)="state.setShallow(checkedOf($event))"
              />
              <label [id]="ids.shallowPrefix" [for]="ids.shallow">{{
                i18n.t('clone.shallow.prefix')
              }}</label>
              <input
                type="number"
                min="1"
                step="1"
                inputmode="numeric"
                class="dc-clone-input dc-clone-depth"
                data-testid="clone-depth"
                [id]="ids.depth"
                [attr.aria-labelledby]="
                  ids.shallowPrefix + ' ' + ids.depth + ' ' + ids.shallowSuffix
                "
                [attr.aria-invalid]="state.depthError() ? 'true' : null"
                [attr.aria-describedby]="state.depthError() ? ids.depthMsg : null"
                [value]="state.depthText()"
                [disabled]="!state.shallow() || state.busy()"
                (input)="state.setDepth(textOf($event))"
                (keydown.enter)="startClone()"
              />
              <span [id]="ids.shallowSuffix">{{ i18n.t('clone.shallow.suffix') }}</span>
            </div>
            @if (state.depthError(); as key) {
              <p
                class="dc-clone-msg dc-clone-msg-error"
                data-testid="clone-depth-message"
                [id]="ids.depthMsg"
              >
                {{ i18n.t(key) }}
              </p>
            }

            @if (state.busy()) {
              <div class="dc-clone-progress" data-testid="clone-progress">
                <div class="dc-clone-progress-head">
                  <dc-icon name="spinner" [size]="14" />
                  <span data-testid="clone-progress-phase">{{ phaseLabel() }}</span>
                  @if (state.progress()?.percent; as percent) {
                    <span class="dc-clone-muted">{{ percent }}%</span>
                  }
                </div>
                <div
                  class="dc-clone-bar"
                  role="progressbar"
                  aria-valuemin="0"
                  aria-valuemax="100"
                  [attr.aria-label]="i18n.t('clone.progressAria')"
                  [attr.aria-valuenow]="state.progress()?.percent ?? null"
                  [attr.aria-valuetext]="phaseLabel()"
                  [class.dc-clone-bar-indeterminate]="state.progress()?.percent == null"
                >
                  <div
                    class="dc-clone-bar-fill"
                    [style.width.%]="state.progress()?.percent ?? 30"
                  ></div>
                </div>
                <p class="dc-clone-mono dc-clone-status-line" data-testid="clone-status-line">
                  {{ state.progress()?.message }}
                </p>
              </div>
            }
            <div class="dc-clone-sr-only" aria-live="polite" data-testid="clone-live">
              {{ announcement() }}
            </div>

            @if (state.confirmCloseOpen()) {
              <div class="dc-clone-confirm" role="alert" data-testid="clone-confirm-close">
                <p>{{ i18n.t('clone.confirmClose.message') }}</p>
                <div class="dc-clone-actions">
                  <button
                    type="button"
                    class="dc-clone-btn dc-clone-btn-danger"
                    data-testid="clone-confirm-cancel-close"
                    (click)="cancelAndClose()"
                  >
                    {{ i18n.t('clone.confirmClose.cancelAndClose') }}
                  </button>
                  <button
                    type="button"
                    class="dc-clone-btn"
                    data-testid="clone-confirm-continue"
                    (click)="state.confirmCloseOpen.set(false)"
                  >
                    {{ i18n.t('clone.confirmClose.continue') }}
                  </button>
                </div>
              </div>
            }

            @if (state.error(); as err) {
              <div class="dc-clone-error" role="alert" data-testid="clone-error">
                <div class="dc-clone-error-head">
                  <dc-icon name="error" [size]="14" tone="danger" />
                  <strong data-testid="clone-error-title">{{ errorTitle() }}</strong>
                </div>
                @if (errorHint(); as hint) {
                  <p data-testid="clone-error-hint">{{ hint }}</p>
                }
                <pre class="dc-clone-mono dc-clone-error-detail">{{ err.detail }}</pre>
                @if (err.leftover) {
                  <p data-testid="clone-error-leftover">
                    {{ i18n.t(err.leftover.key, { path: err.leftover.path }) }}
                  </p>
                }
              </div>
            }
            @if (state.notice(); as notice) {
              <p
                data-testid="clone-notice"
                [attr.role]="notice.severity === 'error' ? 'alert' : 'status'"
                [class]="'dc-clone-msg dc-clone-msg-' + notice.severity"
              >
                {{ text(notice) }}
              </p>
            }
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
              [disabled]="!state.canClone()"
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
  readonly state = new CloneRepositoryDialogState(inject(GIT_BACKEND_API));
  readonly sources: readonly CloneSourceProvider[] = [...inject(CLONE_SOURCE_PROVIDERS)].sort(
    (a, b) => a.order - b.order,
  );

  readonly open = input(false);
  /** With an open project the dialog offers Open / Attach / Close after the clone. */
  readonly hasOpenProject = input(false);
  readonly cloned = output<CloneCompletion>();
  readonly closed = output<void>();

  readonly activeSource = signal(this.sources[0]?.id ?? 'repositoryUrl');
  readonly activeTabId = computed(() => `dc-clone-tab-${this.activeSource()}`);
  readonly vcsOptions = [{ value: 'git', label: 'Git' }];
  private readonly seq = ++dialogSeq;
  readonly panelId = `dc-clone-panel-${this.seq}`;
  readonly ids = {
    url: `dc-clone-url-${this.seq}`,
    urlLabel: `dc-clone-url-label-${this.seq}`,
    urlMsg: `dc-clone-url-msg-${this.seq}`,
    dest: `dc-clone-dest-${this.seq}`,
    destMsg: `dc-clone-dest-msg-${this.seq}`,
    shallow: `dc-clone-shallow-${this.seq}`,
    shallowPrefix: `dc-clone-shallow-prefix-${this.seq}`,
    shallowSuffix: `dc-clone-shallow-suffix-${this.seq}`,
    depth: `dc-clone-depth-${this.seq}`,
    depthMsg: `dc-clone-depth-msg-${this.seq}`,
  };
  private readonly urlBox = viewChild<CloneUrlComboboxComponent>('urlBox');

  /** Escape, the close button and backdrop clicks ask first while a clone runs. */
  readonly closeGuard = (): boolean => this.state.requestClose();

  readonly phaseLabel = computed(() => {
    if (this.state.phase() === 'authorizing') {
      return this.i18n.t('clone.phase.authorizing');
    }
    if (this.state.phase() === 'cancelling') {
      return this.i18n.t('clone.cancelling');
    }
    return this.i18n.t(PHASE_LABELS[this.state.progress()?.phase ?? 'connecting']);
  });
  /** Announced on phase changes only, not on every percent. */
  readonly announcement = computed(() => {
    const phase = this.state.announcedPhase();
    return this.state.busy() && phase ? this.i18n.t(PHASE_LABELS[phase]) : '';
  });
  readonly errorTitle = computed(() => {
    const err = this.state.error();
    if (!err) return '';
    return this.i18n.t(FAILURE_TEXT[err.kind ?? 'other'][0]);
  });
  readonly errorHint = computed(() => {
    const err = this.state.error();
    if (!err) return null;
    if (err.kind) return this.i18n.t(FAILURE_TEXT[err.kind][1]);
    if (err.messageKey) {
      const translated = this.i18n.t(err.messageKey, { path: err.detail, detail: err.detail });
      return translated === err.messageKey ? null : translated;
    }
    return null;
  });

  private previousPhase: string = 'editing';

  constructor() {
    // Keyboard users keep their place: the Clone button disappears while cloning, so the focus
    // moves to `Cancel Clone`, then to the completion actions, or back to the form.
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
                ? 'clone-url-input'
                : null;
        if (target) {
          setTimeout(() => this.focusTestId(target), 0);
        }
      });
    });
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

  ngOnInit(): void {
    // `data-autofocus` focuses the URL right after `showModal()`. If the focus got lost meanwhile
    // (another top-layer dialog closed), the URL gets it once the defaults are loaded.
    void this.state.init().then(() => {
      const active = document.activeElement as HTMLElement | null;
      const root = this.host.nativeElement as HTMLElement;
      // Only when the focus is nowhere in the dialog (e.g. on `body`); a button or field the user
      // already chose keeps it.
      const outside = active === null || active === document.body || !root.contains(active);
      if (outside && this.state.phase() === 'editing') {
        this.urlBox()?.focus();
      }
    });
  }

  ngOnDestroy(): void {
    this.state.dispose();
  }

  tabId(source: CloneSourceProvider): string {
    return `dc-clone-tab-${source.id}`;
  }

  text(msg: CloneFieldMessage): string {
    return this.i18n.t(msg.key, msg.params ?? {});
  }

  textOf(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  checkedOf(event: Event): boolean {
    return (event.target as HTMLInputElement).checked;
  }

  normalizeUrlOnBlur(): void {
    const raw = this.state.url();
    if (normalizeCloneUrlInput(raw) !== raw) {
      this.state.setUrlNormalized(raw);
    }
  }

  onSourceKeydown(event: KeyboardEvent, index: number): void {
    const delta = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (!delta || this.sources.length < 2) {
      return;
    }
    event.preventDefault();
    const next = this.sources[(index + delta + this.sources.length) % this.sources.length];
    this.activeSource.set(next.id);
    queueMicrotask(() => document.getElementById(this.tabId(next))?.focus());
  }

  async startClone(): Promise<void> {
    if (!this.state.canClone()) {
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
}
