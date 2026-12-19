import {
  Component,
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
  CompareClipboardApplyResponse,
  CompareClipboardDialogData,
  CompareClipboardLockReason,
  CompareClipboardReadOnlyReason,
  buildCompareClipboardView,
  compareClipboardStatus,
  formatCompareLockReason,
} from './compare-clipboard-dialog.helper';
import { FileCompareComponent } from './file-compare.component';
import type { CompareViewMode } from './file-compare.models';

type PendingDiscardAction =
  | { readonly kind: 'close' }
  | { readonly kind: 'refresh' }
  | { readonly kind: 'jump'; readonly line: number; readonly stale: boolean };

/**
 * `Compare with Clipboard` dialog (Prompts 036 & 037):
 * - Left (clipboard) side is ALWAYS read-only and never writes to the system clipboard.
 * - Right (editor) side is editable on a local working copy (`>>`, inline edit, Undo/Redo)
 *   when the buffer is writable and current; `Apply to Editor` writes back explicitly with
 *   revision check, keeps the dialog open, and updates range/revision/diff.
 * - Stale or locked states surface a visible banner and disable `Apply to Editor`.
 * - Closing, refreshing, or jumping with unapplied changes asks for confirmation (Cancel focused).
 */
@Component({
  selector: 'dc-compare-clipboard-dialog',
  imports: [ModalDialogComponent, FileCompareComponent, DcIconComponent],
  styleUrl: './compare-clipboard-dialog.component.css',
  template: `
    <dc-modal-dialog
      [open]="true"
      [title]="view().title"
      width="min(90rem, calc(96vw / var(--dc-ui-zoom, 1)))"
      maxWidth="calc(96vw / var(--dc-ui-zoom, 1))"
      height="calc(88vh / var(--dc-ui-zoom, 1))"
      [bodyScrollable]="false"
      [closeGuard]="closeGuard"
      (closed)="closed.emit()"
    >
      <div class="dc-ccd-root" data-testid="compare-clipboard-dialog">
        @if (lockReason(); as lock) {
          <div class="dc-ccd-banner dc-ccd-banner-lock" role="status" data-testid="ccd-lock-banner">
            <dc-icon name="lock" [size]="14" tone="muted" />
            <span class="dc-ccd-banner-text">{{ lockBannerText(lock) }}</span>
          </div>
        } @else if (isStale()) {
          <div
            class="dc-ccd-banner dc-ccd-banner-stale"
            [attr.role]="conflictStale() ? 'alert' : 'status'"
            data-testid="ccd-stale-banner"
          >
            <dc-icon name="warning" [size]="14" tone="warning" />
            <div class="dc-ccd-banner-body">
              <strong class="dc-ccd-banner-title">{{
                i18n.t('compareClipboard.stale.title')
              }}</strong>
              <span class="dc-ccd-banner-text">
                {{
                  effectiveData().selection
                    ? i18n.t('compareClipboard.stale.selection')
                    : i18n.t('compareClipboard.stale.wholeDoc')
                }}
              </span>
            </div>
            @if (!effectiveData().selection && refreshHandler()) {
              <button
                type="button"
                class="dc-ccd-btn dc-ccd-btn-secondary"
                data-testid="ccd-refresh-btn"
                [disabled]="refreshing()"
                (click)="onRequestRefresh()"
              >
                <dc-icon name="refresh" [size]="13" />
                <span>{{ i18n.t('compareClipboard.refresh') }}</span>
              </button>
            } @else {
              <button
                type="button"
                class="dc-ccd-btn dc-ccd-btn-secondary"
                data-testid="ccd-stale-close-btn"
                (click)="onRequestClose()"
              >
                <span>{{ i18n.t('common.close') }}</span>
              </button>
            }
          </div>
        }

        @if (applyError(); as errMsg) {
          <div
            class="dc-ccd-banner dc-ccd-banner-error"
            role="alert"
            data-testid="ccd-error-banner"
          >
            <dc-icon name="error" [size]="14" tone="danger" />
            <span class="dc-ccd-banner-text">{{ errMsg }}</span>
          </div>
        }

        <div
          class="dc-ccd-status"
          [class.dc-ccd-status-error]="isError()"
          [class.dc-ccd-status-identical]="isIdentical()"
          role="status"
          aria-live="polite"
          aria-atomic="true"
          data-testid="ccd-status"
        >
          {{ statusText() }}
        </div>

        <dc-file-compare
          class="dc-ccd-compare"
          data-autofocus
          tabindex="-1"
          [attr.aria-label]="i18n.t('compareClipboard.diffRegion')"
          [embedded]="true"
          [leftReadOnly]="true"
          [rightReadOnly]="isRightReadOnly()"
          [showJumpToSource]="true"
          [collapseUnchanged]="true"
          [(mode)]="mode"
          [leftLabel]="view().leftLabel"
          [rightLabel]="view().rightLabel"
          [paneMeta]="view().paneMeta"
          [leftContent]="effectiveData().clipboard.text"
          [rightContent]="effectiveData().editor.text"
          leftDir=""
          rightDir=""
          baseContent=""
          mergeLeftContent=""
          mergeRightContent=""
          (jumpToSourceRequested)="onJumpToSourceRequested($event)"
        />
      </div>

      <div dcModalFooter class="dc-ccd-footer">
        <button
          type="button"
          class="dc-ccd-btn dc-ccd-btn-secondary"
          data-testid="ccd-close-btn"
          (click)="onRequestClose()"
        >
          {{ i18n.t('common.close') }}
        </button>
        <button
          type="button"
          class="dc-ccd-btn dc-ccd-btn-primary"
          data-testid="ccd-apply-btn"
          [disabled]="!canApplyNow()"
          (click)="onApplyToEditor()"
        >
          <dc-icon name="check" [size]="13" />
          <span>{{
            applying()
              ? i18n.t('compareClipboard.applying')
              : i18n.t('compareClipboard.applyToEditor')
          }}</span>
        </button>
      </div>
    </dc-modal-dialog>

    <dc-modal-dialog
      [open]="pendingDiscard() !== null"
      [title]="i18n.t('compareClipboard.discard.title')"
      width="min(28rem, calc(90vw / var(--dc-ui-zoom, 1)))"
      [lightDismiss]="false"
      (closed)="cancelDiscard()"
    >
      <p class="dc-ccd-discard-msg" data-testid="ccd-discard-dialog">
        {{ i18n.t('compareClipboard.discard.message') }}
      </p>
      <div dcModalFooter class="dc-ccd-footer">
        <button
          type="button"
          class="dc-ccd-btn dc-ccd-btn-secondary"
          data-autofocus
          data-testid="ccd-discard-cancel"
          (click)="cancelDiscard()"
        >
          {{ i18n.t('common.cancel') }}
        </button>
        <button
          type="button"
          class="dc-ccd-btn dc-ccd-btn-danger"
          data-testid="ccd-discard-confirm"
          (click)="confirmDiscard()"
        >
          {{ i18n.t('compareClipboard.discard.confirm') }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
})
export class CompareClipboardDialogComponent {
  readonly i18n = inject(I18nService);
  readonly data = input.required<CompareClipboardDialogData>();
  readonly liveRevision = input<number | null>(null);
  readonly liveReadOnly = input<boolean | null>(null);
  readonly liveReadOnlyReason = input<CompareClipboardReadOnlyReason | null>(null);
  readonly bufferClosed = input<boolean>(false);
  readonly applyHandler = input<((text: string) => Promise<CompareClipboardApplyResponse>) | null>(
    null,
  );
  readonly refreshHandler = input<(() => Promise<CompareClipboardDialogData | null>) | null>(null);

  readonly closed = output<void>();
  readonly jumpToSource = output<{ readonly line: number; readonly stale: boolean }>();

  readonly mode = signal<CompareViewMode>('sideBySide');
  readonly applying = signal<boolean>(false);
  readonly refreshing = signal<boolean>(false);
  readonly conflictStale = signal<boolean>(false);
  readonly applyError = signal<string | null>(null);
  readonly appliedAnnouncement = signal<string | null>(null);
  readonly pendingDiscard = signal<PendingDiscardAction | null>(null);

  private readonly snapshotOverride = signal<CompareClipboardDialogData | null>(null);
  private readonly applyLockOverride = signal<CompareClipboardLockReason | null>(null);
  private readonly compare = viewChild(FileCompareComponent);
  private revealedFirst = false;

  readonly effectiveData = computed<CompareClipboardDialogData>(
    () => this.snapshotOverride() ?? this.data(),
  );

  readonly lockReason = computed<CompareClipboardLockReason | null>(() => {
    if (this.bufferClosed()) {
      return { kind: 'closed' };
    }
    const override = this.applyLockOverride();
    if (override) {
      return override;
    }
    const d = this.effectiveData();
    if (d.canApply === false) {
      return { kind: 'noPermission' };
    }
    const ro = this.liveReadOnly() ?? d.readOnly ?? false;
    if (ro) {
      return {
        kind: 'readOnly',
        readOnlyReason: this.liveReadOnlyReason() ?? d.readOnlyReason ?? null,
      };
    }
    if (d.singleRange === false) {
      return { kind: 'multiRange' };
    }
    return null;
  });

  readonly isRevisionMismatch = computed(() => {
    const live = this.liveRevision();
    const expected = this.effectiveData().revision;
    return live !== null && expected !== undefined && live !== expected;
  });

  readonly isStale = computed(
    () => this.lockReason() === null && (this.conflictStale() || this.isRevisionMismatch()),
  );

  readonly isRightReadOnly = computed(
    () => this.lockReason() !== null || this.isStale() || this.applying() || this.refreshing(),
  );

  readonly hasUnsavedChanges = computed(() => {
    const fc = this.compare();
    if (!fc) return false;
    return fc.rightDirty() && fc.rightContent() !== this.effectiveData().editor.text;
  });

  readonly canApplyNow = computed(
    () =>
      this.hasUnsavedChanges() &&
      this.lockReason() === null &&
      !this.isStale() &&
      !this.applying() &&
      !this.refreshing() &&
      this.applyHandler() !== null,
  );

  readonly view = computed(() =>
    buildCompareClipboardView(
      this.effectiveData(),
      (key, params) => this.i18n.t(key, params),
      (value, options) => this.i18n.formatNumber(value, options),
    ),
  );

  private readonly diffState = computed(() => this.compare()?.diffState() ?? null);
  readonly isError = computed(() => this.diffState()?.status === 'error');
  readonly isIdentical = computed(
    () => this.diffState()?.status === 'ready' && (this.compare()?.hunkCount() ?? 0) === 0,
  );

  readonly statusText = computed(() => {
    const fc = this.compare();
    const base = compareClipboardStatus(
      this.diffState(),
      fc?.hunkCount() ?? 0,
      fc?.activeHunkIndex() ?? 0,
      fc?.options() ?? null,
      (key, params) => this.i18n.t(key, params),
      { left: this.effectiveData().clipboard.eol, right: this.effectiveData().editor.eol },
    );
    const applied = this.appliedAnnouncement();
    return applied ? `${applied} \u00b7 ${base}` : base;
  });

  readonly closeGuard = (): boolean => {
    if (this.hasUnsavedChanges()) {
      this.pendingDiscard.set({ kind: 'close' });
      return false;
    }
    return true;
  };

  constructor() {
    // Reset local state whenever the host supplies a fresh comparison snapshot.
    effect(() => {
      this.data();
      untracked(() => {
        this.snapshotOverride.set(null);
        this.conflictStale.set(false);
        this.applyLockOverride.set(null);
        this.applyError.set(null);
        this.appliedAnnouncement.set(null);
        this.pendingDiscard.set(null);
        this.revealedFirst = false;
      });
    });

    // Clear the one-shot "applied" announcement as soon as the user edits again.
    effect(() => {
      if (this.hasUnsavedChanges()) {
        untracked(() => {
          if (this.appliedAnnouncement() !== null) {
            this.appliedAnnouncement.set(null);
          }
        });
      }
    });

    // The first difference is selected and scrolled into view once the first result arrives.
    effect(() => {
      const fc = this.compare();
      if (!fc || this.revealedFirst || fc.diffState().status !== 'ready') return;
      this.revealedFirst = true;
      if (fc.hunkCount() > 0) {
        queueMicrotask(() => fc.revealDifference(0));
      }
    });
  }

  lockBannerText(reason: CompareClipboardLockReason): string {
    return formatCompareLockReason(reason, (key, params) => this.i18n.t(key, params));
  }

  onRequestClose(): void {
    if (this.hasUnsavedChanges()) {
      this.pendingDiscard.set({ kind: 'close' });
      return;
    }
    this.closed.emit();
  }

  onRequestRefresh(): void {
    if (this.refreshing()) return;
    if (this.hasUnsavedChanges()) {
      this.pendingDiscard.set({ kind: 'refresh' });
      return;
    }
    void this.executeRefresh();
  }

  onJumpToSourceRequested(line: number): void {
    const stale = this.isStale();
    if (this.hasUnsavedChanges()) {
      this.pendingDiscard.set({ kind: 'jump', line, stale });
      return;
    }
    this.jumpToSource.emit({ line, stale });
  }

  cancelDiscard(): void {
    this.pendingDiscard.set(null);
  }

  confirmDiscard(): void {
    const action = this.pendingDiscard();
    this.pendingDiscard.set(null);
    if (!action) return;
    if (action.kind === 'close') {
      this.closed.emit();
    } else if (action.kind === 'refresh') {
      void this.executeRefresh();
    } else {
      this.jumpToSource.emit({ line: action.line, stale: action.stale });
    }
  }

  async onApplyToEditor(): Promise<void> {
    const fc = this.compare();
    const handler = this.applyHandler();
    if (!fc || !handler || !this.canApplyNow()) {
      return;
    }
    if (fc.editingCell()) {
      fc.commitInlineEdit();
    }
    const workingText = fc.rightContent();
    this.applying.set(true);
    this.applyError.set(null);
    try {
      const res = await handler(workingText);
      switch (res.kind) {
        case 'applied': {
          const prev = this.effectiveData();
          this.snapshotOverride.set({
            ...prev,
            revision: res.revision,
            end: res.end,
            editor: {
              ...prev.editor,
              text: res.text,
              lineCount: res.lineCount,
              byteLen: res.byteLen,
              eol: res.eol,
            },
          });
          fc.resetWorkingCopy(res.text);
          this.conflictStale.set(false);
          this.appliedAnnouncement.set(
            this.i18n.t(
              res.changed ? 'compareClipboard.applied' : 'compareClipboard.noChangesApplied',
            ),
          );
          return;
        }
        case 'conflict':
          this.conflictStale.set(true);
          return;
        case 'readOnly':
          this.applyLockOverride.set({ kind: 'readOnly', readOnlyReason: res.readOnlyReason });
          return;
        case 'closed':
          this.applyLockOverride.set({ kind: 'closed' });
          return;
        case 'noPermission':
          this.applyLockOverride.set({ kind: 'noPermission' });
          return;
        case 'failed':
          this.applyError.set(this.i18n.t('compareClipboard.applyFailed', { detail: res.message }));
          return;
      }
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      this.applyError.set(this.i18n.t('compareClipboard.applyFailed', { detail }));
    } finally {
      this.applying.set(false);
    }
  }

  private async executeRefresh(): Promise<void> {
    const handler = this.refreshHandler();
    if (!handler) return;
    this.refreshing.set(true);
    this.applyError.set(null);
    try {
      const fresh = await handler();
      if (fresh) {
        this.snapshotOverride.set(fresh);
        this.conflictStale.set(false);
        this.applyLockOverride.set(null);
        this.appliedAnnouncement.set(null);
        this.compare()?.resetWorkingCopy(fresh.editor.text);
      }
    } catch (err) {
      const detail = err instanceof Error ? err.message : String(err);
      this.applyError.set(this.i18n.t('compareClipboard.applyFailed', { detail }));
    } finally {
      this.refreshing.set(false);
    }
  }
}
