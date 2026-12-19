import { Component, computed, inject, input, output } from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';
import type { CloneFailureKind, CloneProgressPhase } from './git-clone.api';
import type {
  CloneFieldMessage,
  CloneRepositoryDialogState,
} from './clone-repository-dialog.state';
import { extractHttpsHostFromCloneUrl } from './hosting-accounts.models';

const PHASE_LABELS: Record<CloneProgressPhase, string> = {
  connecting: 'clone.phase.connecting',
  counting: 'clone.phase.counting',
  compressing: 'clone.phase.compressing',
  receiving: 'clone.phase.receiving',
  resolving: 'clone.phase.resolving',
  checkingOut: 'clone.phase.checkingOut',
  done: 'clone.phase.done',
};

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

export interface CloneTargetFieldIds {
  readonly dest: string;
  readonly destMsg: string;
  readonly shallow: string;
  readonly shallowPrefix: string;
  readonly shallowSuffix: string;
  readonly depth: string;
  readonly depthMsg: string;
}

/**
 * Shared target/shallow/progress/error block for `Clone Repository`, reused across `Repository URL`
 * and all hosting provider views without copy-pasting fields or progress handling.
 */
@Component({
  selector: 'dc-clone-target-fields',
  imports: [DcIconComponent],
  styleUrls: ['./clone-repository-dialog.component.css', './clone-fields.css'],
  template: `
    <div class="dc-clone-grid">
      <label class="dc-clone-label" [for]="ids().dest">{{ i18n.t('clone.into') }}</label>
      <div class="dc-clone-field">
        <div class="dc-clone-path">
          <input
            type="text"
            class="dc-clone-input"
            spellcheck="false"
            data-testid="clone-destination-input"
            [id]="ids().dest"
            [attr.aria-describedby]="state().destinationMessage() ? ids().destMsg : null"
            [attr.aria-invalid]="state().destinationMessage()?.severity === 'error' ? 'true' : null"
            [value]="state().destination()"
            [disabled]="state().busy()"
            (input)="state().setDestination(textOf($event))"
            (keydown.enter)="submitRequested.emit()"
          />
          <button
            type="button"
            class="dc-clone-icon-btn"
            data-testid="clone-pick-directory"
            [attr.aria-label]="i18n.t('clone.pickDirectory')"
            [title]="i18n.t('clone.pickDirectory')"
            [disabled]="state().busy()"
            (click)="state().pickDirectory()"
          >
            <dc-icon name="folder-open" [size]="14" />
          </button>
        </div>
        @if (state().destinationMessage(); as msg) {
          <p
            data-testid="clone-destination-message"
            [id]="ids().destMsg"
            [class]="'dc-clone-msg dc-clone-msg-' + msg.severity"
          >
            {{ text(msg) }}
          </p>
        }
      </div>
    </div>

    <div class="dc-clone-shallow" role="group" [attr.aria-labelledby]="ids().shallowPrefix">
      <input
        type="checkbox"
        data-testid="clone-shallow"
        [id]="ids().shallow"
        [attr.aria-labelledby]="ids().shallowPrefix + ' ' + ids().depth + ' ' + ids().shallowSuffix"
        [checked]="state().shallow()"
        [disabled]="state().busy()"
        (change)="state().setShallow(checkedOf($event))"
      />
      <label [id]="ids().shallowPrefix" [for]="ids().shallow">{{
        i18n.t('clone.shallow.prefix')
      }}</label>
      <input
        type="number"
        min="1"
        step="1"
        inputmode="numeric"
        class="dc-clone-input dc-clone-depth"
        data-testid="clone-depth"
        [id]="ids().depth"
        [attr.aria-labelledby]="ids().shallowPrefix + ' ' + ids().depth + ' ' + ids().shallowSuffix"
        [attr.aria-invalid]="state().depthError() ? 'true' : null"
        [attr.aria-describedby]="state().depthError() ? ids().depthMsg : null"
        [value]="state().depthText()"
        [disabled]="!state().shallow() || state().busy()"
        (input)="state().setDepth(textOf($event))"
        (keydown.enter)="submitRequested.emit()"
      />
      <span [id]="ids().shallowSuffix">{{ i18n.t('clone.shallow.suffix') }}</span>
    </div>
    @if (state().depthError(); as key) {
      <p
        class="dc-clone-msg dc-clone-msg-error"
        data-testid="clone-depth-message"
        [id]="ids().depthMsg"
      >
        {{ i18n.t(key) }}
      </p>
    }

    @if (state().busy()) {
      <div class="dc-clone-progress" data-testid="clone-progress">
        <div class="dc-clone-progress-head">
          <dc-icon name="spinner" [size]="14" />
          <span data-testid="clone-progress-phase">{{ phaseLabel() }}</span>
          @if (state().progress()?.percent; as percent) {
            <span class="dc-clone-muted">{{ percent }}%</span>
          }
        </div>
        <div
          class="dc-clone-bar"
          role="progressbar"
          aria-valuemin="0"
          aria-valuemax="100"
          [attr.aria-label]="i18n.t('clone.progressAria')"
          [attr.aria-valuenow]="state().progress()?.percent ?? null"
          [attr.aria-valuetext]="phaseLabel()"
          [class.dc-clone-bar-indeterminate]="state().progress()?.percent == null"
        >
          <div class="dc-clone-bar-fill" [style.width.%]="state().progress()?.percent ?? 30"></div>
        </div>
        <p class="dc-clone-mono dc-clone-status-line" data-testid="clone-status-line">
          {{ state().progress()?.message }}
        </p>
      </div>
    }
    <div class="dc-clone-sr-only" aria-live="polite" data-testid="clone-live">
      {{ announcement() }}
    </div>

    @if (state().confirmCloseOpen()) {
      <div class="dc-clone-confirm" role="alert" data-testid="clone-confirm-close">
        <p>{{ i18n.t('clone.confirmClose.message') }}</p>
        <div class="dc-clone-actions">
          <button
            type="button"
            class="dc-clone-btn dc-clone-btn-danger"
            data-testid="clone-confirm-cancel-close"
            (click)="cancelAndCloseRequested.emit()"
          >
            {{ i18n.t('clone.confirmClose.cancelAndClose') }}
          </button>
          <button
            type="button"
            class="dc-clone-btn"
            data-testid="clone-confirm-continue"
            (click)="state().confirmCloseOpen.set(false)"
          >
            {{ i18n.t('clone.confirmClose.continue') }}
          </button>
        </div>
      </div>
    }

    @if (state().error(); as err) {
      <div class="dc-clone-error" role="alert" data-testid="clone-error">
        <div class="dc-clone-error-head">
          <dc-icon name="error" [size]="14" tone="danger" />
          <strong data-testid="clone-error-title">{{ errorTitle() }}</strong>
        </div>
        @if (errorHint(); as hint) {
          <p data-testid="clone-error-hint">{{ hint }}</p>
        }
        @if (connectableFailedHost(); as host) {
          <div class="dc-clone-actions">
            <button
              type="button"
              class="dc-clone-btn"
              data-testid="clone-error-connect-account"
              (click)="connectHostRequested.emit(host)"
            >
              {{ i18n.t('clone.hosting.connectForHost') }}
            </button>
          </div>
        }
        <pre class="dc-clone-mono dc-clone-error-detail">{{ err.detail }}</pre>
        @if (err.leftover) {
          <p data-testid="clone-error-leftover">
            {{ i18n.t(err.leftover.key, { path: err.leftover.path }) }}
          </p>
        }
      </div>
    }
    @if (state().notice(); as notice) {
      <p
        data-testid="clone-notice"
        [attr.role]="notice.severity === 'error' ? 'alert' : 'status'"
        [class]="'dc-clone-msg dc-clone-msg-' + notice.severity"
      >
        {{ text(notice) }}
      </p>
    }
  `,
})
export class CloneTargetFieldsComponent {
  readonly i18n = inject(I18nService);
  readonly state = input.required<CloneRepositoryDialogState>();
  readonly ids = input.required<CloneTargetFieldIds>();
  readonly restrictedMode = input(false);
  readonly submitRequested = output<void>();
  readonly cancelAndCloseRequested = output<void>();
  readonly connectHostRequested = output<string>();

  readonly phaseLabel = computed(() => {
    const s = this.state();
    if (s.phase() === 'authorizing') {
      return this.i18n.t('clone.phase.authorizing');
    }
    if (s.phase() === 'cancelling') {
      return this.i18n.t('clone.cancelling');
    }
    return this.i18n.t(PHASE_LABELS[s.progress()?.phase ?? 'connecting']);
  });

  readonly announcement = computed(() => {
    const s = this.state();
    const phase = s.announcedPhase();
    return s.busy() && phase ? this.i18n.t(PHASE_LABELS[phase]) : '';
  });

  readonly errorTitle = computed(() => {
    const err = this.state().error();
    if (!err) return '';
    return this.i18n.t(FAILURE_TEXT[err.kind ?? 'other'][0]);
  });

  readonly errorHint = computed(() => {
    const err = this.state().error();
    if (!err) return null;
    if (err.kind === 'authenticationFailed' && err.authUsed) {
      const host = err.host ?? extractHttpsHostFromCloneUrl(this.state().url()) ?? '';
      return this.i18n.t('clone.hosting.authFailedUsedAccountHint', { host });
    }
    if (err.kind) return this.i18n.t(FAILURE_TEXT[err.kind][1]);
    if (err.messageKey) {
      const translated = this.i18n.t(err.messageKey, { path: err.detail, detail: err.detail });
      return translated === err.messageKey ? null : translated;
    }
    return null;
  });

  readonly connectableFailedHost = computed<string | null>(() => {
    if (this.restrictedMode()) {
      return null;
    }
    const err = this.state().error();
    if (!err || err.kind !== 'authenticationFailed' || err.authUsed) {
      return null;
    }
    return err.host ?? extractHttpsHostFromCloneUrl(this.state().url());
  });

  text(msg: CloneFieldMessage): string {
    return this.i18n.t(msg.key, msg.params ?? {});
  }

  textOf(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  checkedOf(event: Event): boolean {
    return (event.target as HTMLInputElement).checked;
  }
}
