import { Component, computed, inject } from '@angular/core';
import { I18nService } from '@dev-commander/ui-kit';
import { StudioStore } from './studio.store';

const MAX_NAME_LENGTH = 60;

/** Name of the theme, and what will happen to the original. */
@Component({
  selector: 'dc-studio-header',
  template: `
    <div class="row">
      <input
        type="text"
        spellcheck="false"
        autocomplete="off"
        [maxLength]="maxName"
        [attr.aria-label]="i18n.t('themeStudio.name')"
        [value]="store.draft().name"
        [attr.aria-invalid]="nameMissing() ? 'true' : null"
        aria-describedby="studio-origin"
        (input)="store.setName($any($event.target).value)"
      />
    </div>
    <p id="studio-origin">{{ origin() }}</p>
  `,
  styles: `
    :host {
      display: block;
      padding: 12px 12px 10px;
    }
    .row {
      display: flex;
      gap: 12px;
      align-items: center;
    }
    input[type='text'] {
      flex: 1;
      font-weight: 600;
    }
    p {
      margin: 6px 0 0;
      color: var(--dc-text-muted);
      font-size: 11px;
      line-height: 1.35;
    }
  `,
})
export class StudioHeaderComponent {
  protected readonly store = inject(StudioStore);
  protected readonly i18n = inject(I18nService);
  protected readonly maxName = MAX_NAME_LENGTH;
  protected readonly nameMissing = computed(() => this.store.draft().name.trim() === '');
  protected readonly origin = computed(() => {
    const base = this.store.base();
    if (this.nameMissing()) {
      return this.i18n.t('themeStudio.nameMissing');
    }
    return base?.builtIn
      ? this.i18n.t('themeStudio.copyOf', { name: base.name })
      : this.i18n.t('themeStudio.ownTheme');
  });
}
