import {
  afterRenderEffect,
  Component,
  computed,
  ElementRef,
  inject,
  viewChild,
} from '@angular/core';
import { I18nService } from '@dev-commander/ui-kit';
import { StudioStore } from './studio.store';

/**
 * State of the changes and the ways out. The main button is the rightmost one; with
 * unsaved changes the question replaces the row - "Discard" is never the
 * preselected button.
 */
@Component({
  selector: 'dc-studio-footer',
  template: `
    <div class="state">
      <span role="status" [class.error]="store.message()?.kind === 'error'">{{ status() }}</span>
      @if (store.changed().length > 0 && !store.confirming()) {
        <button type="button" class="link" (click)="store.resetAll()">
          {{ i18n.t('themeStudio.resetAll') }}
        </button>
      }
    </div>
    <div class="buttons">
      @if (store.confirming()) {
        <button
          type="button"
          class="btn"
          data-id="discard"
          [disabled]="store.saving()"
          (click)="store.discard()"
        >
          {{ i18n.t('themeStudio.discard') }}
        </button>
        <button type="button" class="btn" data-id="keep" (click)="store.keepEditing()">
          {{ i18n.t('themeStudio.keepEditing') }}
        </button>
        <button
          #confirm
          type="button"
          class="btn primary"
          data-id="save"
          [disabled]="store.saving()"
          (click)="store.saveAndClose()"
        >
          {{ builtIn() ? i18n.t('themeStudio.saveCopy') : i18n.t('common.save') }}
        </button>
      } @else {
        <button type="button" class="btn" data-id="close" (click)="store.requestClose()">
          {{ store.dirty() ? i18n.t('common.cancel') : i18n.t('common.close') }}
        </button>
        @if (!builtIn()) {
          <button
            type="button"
            class="btn"
            data-id="copy"
            [disabled]="!store.canCopy()"
            (click)="store.save(true)"
          >
            {{ i18n.t('themeStudio.asCopy') }}
          </button>
        }
        <button
          #main
          type="button"
          class="btn primary"
          data-id="save"
          [disabled]="!store.canSave()"
          (click)="store.save(false)"
        >
          {{ builtIn() ? i18n.t('themeStudio.saveCopy') : i18n.t('common.save') }}
        </button>
      }
    </div>
  `,
  styles: `
    :host {
      display: block;
      padding: 8px 12px 0;
      border-top: 1px solid var(--dc-border-subtle);
    }
    .state {
      display: flex;
      gap: 8px;
      align-items: baseline;
      justify-content: space-between;
      min-height: 18px;
      margin-bottom: 8px;
      color: var(--dc-text-muted);
      font-size: 11px;
    }
    .error {
      color: var(--dc-danger);
    }
    .link {
      flex: none;
      padding: 0;
      color: var(--dc-accent);
      font: inherit;
      background: none;
      border: 0;
      border-radius: 2px;
      cursor: pointer;

      &:hover {
        text-decoration: underline;
      }

      &:focus-visible {
        outline: 2px solid var(--dc-accent);
        outline-offset: 2px;
      }
    }
    .buttons {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
      justify-content: flex-end;

      .btn {
        padding-inline: 12px;
      }
    }
  `,
})
export class StudioFooterComponent {
  protected readonly store = inject(StudioStore);
  protected readonly i18n = inject(I18nService);
  private readonly main = viewChild<ElementRef<HTMLButtonElement>>('main');
  private readonly confirm = viewChild<ElementRef<HTMLButtonElement>>('confirm');

  protected readonly builtIn = computed(() => this.store.base()?.builtIn === true);
  protected readonly status = computed(() => {
    const message = this.store.message();
    if (message) {
      return message.text;
    }
    const { mode, countdownMs } = this.store.pick();
    if (mode !== 'off' && !this.store.confirming()) {
      return countdownMs > 0
        ? this.i18n.t('themeStudio.pointerCountdown', { seconds: Math.ceil(countdownMs / 1000) })
        : mode === 'color'
          ? this.i18n.t('themeStudio.eyedropperActive')
          : this.i18n.t('themeStudio.pointerActive');
    }
    if (this.store.confirming()) {
      return this.i18n.t('themeStudio.unsaved');
    }
    return this.i18n.t('themeStudio.changes', { count: this.store.changed().length });
  });

  constructor() {
    // the question preselects saving; afterwards the focus is not lost with its buttons
    let asked = false;
    afterRenderEffect(() => {
      const confirm = this.confirm();
      const main = this.main();
      if (confirm) {
        asked = true;
        confirm.nativeElement.focus();
      } else if (asked) {
        asked = false;
        main?.nativeElement.focus();
      }
    });
  }
}
