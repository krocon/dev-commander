import { Component, computed, inject } from '@angular/core';
import {
  DcIconComponent,
  I18nService,
  TooltipDirective,
  checkContrast,
} from '@dev-commander/ui-kit';
import { StudioStore } from './studio.store';

/** The pointer (now, or in three seconds), undo and redo. */
@Component({
  selector: 'dc-studio-toolbar',
  imports: [DcIconComponent, TooltipDirective],
  template: `
    <button
      type="button"
      class="btn pointer"
      data-id="pointer"
      [attr.aria-pressed]="on()"
      [dcTooltip]="
        i18n.t('themeStudio.pointerTip') +
        (store.pickShortcut() ? ' (' + store.pickShortcut() + ')' : '')
      "
      (click)="store.togglePick()"
    >
      <dc-icon name="locate" [size]="14" />
      {{ i18n.t('themeStudio.pointer') }}
    </button>
    <button
      type="button"
      class="btn"
      data-id="pointer-delayed"
      [attr.aria-label]="i18n.t('themeStudio.pointerDelayed')"
      [dcTooltip]="
        i18n.t('themeStudio.pointerDelayed') + ' - ' + i18n.t('themeStudio.pointerDelayedTip')
      "
      (click)="store.startPick('token', 3000)"
    >
      <dc-icon name="clock" [size]="14" /> 3 s
    </button>
    <span class="spacer"></span>
    @if (problems() > 0) {
      <button
        type="button"
        class="btn problems"
        data-id="contrast"
        [attr.aria-label]="i18n.t('themeStudio.contrastProblems', { count: problems() })"
        [dcTooltip]="
          i18n.t('themeStudio.contrastProblems', { count: problems() }) +
          ' - ' +
          i18n.t('themeStudio.contrastProblemsTip')
        "
        (click)="store.showProblems()"
      >
        <dc-icon name="warning" [size]="14" /> {{ problems() }}
      </button>
    }
    <button
      type="button"
      class="btn icon"
      data-id="undo"
      [disabled]="!store.canUndo()"
      [attr.aria-label]="i18n.t('themeStudio.undo')"
      [dcTooltip]="i18n.t('themeStudio.undo') + ' ' + undoKey()"
      (click)="store.undo()"
    >
      <dc-icon name="undo" [size]="14" />
    </button>
    <button
      type="button"
      class="btn icon"
      data-id="redo"
      [disabled]="!store.canRedo()"
      [attr.aria-label]="i18n.t('themeStudio.redo')"
      [dcTooltip]="i18n.t('themeStudio.redo') + ' ' + redoKey()"
      (click)="store.redo()"
    >
      <dc-icon name="redo" [size]="14" />
    </button>
  `,
  styles: `
    :host {
      display: flex;
      gap: 6px;
      align-items: center;
      padding: 0 12px 10px;
    }
    .spacer {
      flex: 1;
    }
    .btn {
      min-width: 0;
      padding-inline: 9px;
    }
    .problems {
      color: var(--dc-danger);
    }
    .icon {
      width: 32px;
      padding: 0;
    }
  `,
  host: { role: 'toolbar', '[attr.aria-label]': 'i18n.t("themeStudio.tools")' },
})
export class StudioToolbarComponent {
  protected readonly store = inject(StudioStore);
  protected readonly i18n = inject(I18nService);
  protected readonly on = computed(() => this.store.pick().mode === 'token');
  protected readonly problems = computed(
    () => checkContrast(this.store.draft().tokens).filter((r) => !r.ok).length,
  );
  protected readonly undoKey = computed(() => (this.store.mac() ? 'Cmd+Z' : 'Ctrl+Z'));
  protected readonly redoKey = computed(() => (this.store.mac() ? 'Shift+Cmd+Z' : 'Ctrl+Shift+Z'));
}
