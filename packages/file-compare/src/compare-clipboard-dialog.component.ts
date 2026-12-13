import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { I18nService, ModalDialogComponent } from '@dev-commander/ui-kit';
import {
  CompareClipboardDialogData,
  buildCompareClipboardView,
  compareClipboardStatus,
} from './compare-clipboard-dialog.helper';
import { FileCompareComponent } from './file-compare.component';
import type { CompareViewMode } from './file-compare.models';

/**
 * `Compare with Clipboard` result (Prompt 036): clipboard left, editor text right, both read-only,
 * real document line numbers on the right, unchanged blocks collapsed. Opened by the host only
 * for a `ready` outcome; problems never reach this dialog. Closing at any time discards the
 * comparison (the host drops the texts with the request).
 */
@Component({
  selector: 'dc-compare-clipboard-dialog',
  imports: [ModalDialogComponent, FileCompareComponent],
  styleUrl: './compare-clipboard-dialog.component.css',
  template: `
    <dc-modal-dialog
      [open]="true"
      [title]="view().title"
      width="min(90rem, calc(96vw / var(--dc-ui-zoom, 1)))"
      maxWidth="calc(96vw / var(--dc-ui-zoom, 1))"
      height="calc(88vh / var(--dc-ui-zoom, 1))"
      [bodyScrollable]="false"
      (closed)="closed.emit()"
    >
      <div class="dc-ccd-root" data-testid="compare-clipboard-dialog">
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
          [rightReadOnly]="true"
          [collapseUnchanged]="true"
          [(mode)]="mode"
          [leftLabel]="view().leftLabel"
          [rightLabel]="view().rightLabel"
          [paneMeta]="view().paneMeta"
          [leftContent]="data().clipboard.text"
          [rightContent]="data().editor.text"
          leftDir=""
          rightDir=""
          baseContent=""
          mergeLeftContent=""
          mergeRightContent=""
        />
      </div>
    </dc-modal-dialog>
  `,
})
export class CompareClipboardDialogComponent {
  readonly i18n = inject(I18nService);
  readonly data = input.required<CompareClipboardDialogData>();
  readonly closed = output<void>();
  readonly mode = signal<CompareViewMode>('sideBySide');

  private readonly compare = viewChild(FileCompareComponent);
  private revealedFirst = false;

  readonly view = computed(() =>
    buildCompareClipboardView(
      this.data(),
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
    return compareClipboardStatus(
      this.diffState(),
      fc?.hunkCount() ?? 0,
      fc?.activeHunkIndex() ?? 0,
      fc?.options() ?? null,
      (key, params) => this.i18n.t(key, params),
      { left: this.data().clipboard.eol, right: this.data().editor.eol },
    );
  });

  constructor() {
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
}
