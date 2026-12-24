import { Component, ElementRef, inject, output, signal } from '@angular/core';
import {
  ActionCatalogService,
  I18nService,
  UserTheme,
  UserThemesService,
  findThemeById,
  formatGlobalBackendError,
} from '@dev-commander/ui-kit';
import { SettingsStoreService } from '../settings-store.service';
import { withoutUserTheme } from '../settings-user-theme.helper';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

/** The themes the user saved: rename, delete, and the way to the live color editor. */
@Component({
  selector: 'dc-user-themes-manager',
  template: `
    <div class="head">
      <h3 class="dc-section-title">{{ i18n.t('settings.userThemes.title') }}</h3>
      @if (canOpenEditor()) {
        <button
          type="button"
          class="dc-btn-subtle"
          data-testid="dc-settings-open-theme-studio"
          (click)="openThemeStudio.emit()"
        >
          {{ i18n.t('settings.userThemes.openEditor') }}
        </button>
      }
    </div>
    @if (themes().length === 0) {
      <p class="hint">{{ i18n.t('settings.userThemes.empty') }}</p>
    } @else {
      <ul class="list">
        @for (theme of themes(); track theme.id) {
          <li class="row" [attr.data-theme-id]="theme.id">
            <span class="swatch" aria-hidden="true">
              @for (color of swatch(theme); track $index) {
                <i [style.background]="color"></i>
              }
            </span>
            @if (renaming() === theme.id) {
              <input
                #name
                class="dc-input dc-input-grow"
                maxlength="80"
                [value]="theme.name"
                [attr.aria-label]="i18n.t('settings.userThemes.nameLabel')"
                (keydown.enter)="rename(theme, name.value); $event.preventDefault()"
                (keydown.escape)="leave(theme.id, $event)"
              />
              <button type="button" class="dc-btn-subtle" (click)="leave(theme.id)">
                {{ i18n.t('common.cancel') }}
              </button>
              <button
                type="button"
                class="dc-btn-primary"
                [disabled]="busy() || !name.value.trim()"
                (click)="rename(theme, name.value)"
              >
                {{ i18n.t('settings.userThemes.rename') }}
              </button>
            } @else if (deleting() === theme.id) {
              <span class="question" role="alert">
                {{ i18n.t('settings.userThemes.deleteQuestion', { name: theme.name }) }}
              </span>
              <button type="button" class="dc-btn-subtle keep" (click)="leave(theme.id)">
                {{ i18n.t('common.cancel') }}
              </button>
              <button
                type="button"
                class="dc-btn-subtle danger"
                [disabled]="busy()"
                (click)="remove(theme)"
              >
                {{ i18n.t('settings.userThemes.delete') }}
              </button>
            } @else {
              <span class="name">
                <span class="title">{{ theme.name }}</span>
                <span class="base">{{
                  i18n.t('settings.userThemes.basedOn', { name: baseName(theme) })
                }}</span>
              </span>
              <button
                type="button"
                class="dc-btn-subtle edit"
                [attr.aria-label]="i18n.t('settings.userThemes.renameNamed', { name: theme.name })"
                (click)="open(theme.id, 'rename')"
              >
                {{ i18n.t('settings.userThemes.rename') }}
              </button>
              <button
                type="button"
                class="dc-btn-subtle"
                [attr.aria-label]="i18n.t('settings.userThemes.deleteNamed', { name: theme.name })"
                (click)="open(theme.id, 'delete')"
              >
                {{ i18n.t('settings.userThemes.delete') }}
              </button>
            }
          </li>
        }
      </ul>
    }
    @if (error()) {
      <p class="error" role="alert">{{ error() }}</p>
    }
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      :host {
        display: flex;
        flex-direction: column;
        gap: 8px;
      }
      .head {
        display: flex;
        align-items: center;
        justify-content: space-between;
      }
      .hint,
      .error {
        margin: 0;
        font-size: 12px;
        color: var(--dc-text-muted);
      }
      .error {
        color: var(--dc-danger);
      }
      .list {
        display: flex;
        flex-direction: column;
        margin: 0;
        padding: 0;
        list-style: none;
        border: 1px solid var(--dc-border-subtle);
        border-radius: var(--dc-radius-sm);
      }
      .row {
        display: flex;
        align-items: center;
        gap: 8px;
        min-height: 40px;
        padding: 5px 8px;
      }
      .row + .row {
        border-top: 1px solid var(--dc-border-subtle);
      }
      .swatch {
        display: inline-flex;
        flex: none;
        overflow: hidden;
        border: 1px solid var(--dc-border);
        border-radius: 4px;
      }
      .swatch i {
        width: 10px;
        height: 18px;
      }
      .name {
        display: flex;
        flex: 1;
        flex-direction: column;
        min-width: 0;
      }
      .title,
      .question {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .question {
        flex: 1;
      }
      .base {
        font-size: 11px;
        color: var(--dc-text-muted);
      }
      .danger {
        color: var(--dc-danger);
      }
    `,
  ],
})
export class UserThemesManagerComponent {
  readonly openThemeStudio = output<void>();

  protected readonly i18n = inject(I18nService);
  private readonly store = inject(SettingsStoreService);
  private readonly service = inject(UserThemesService);
  private readonly actions = inject(ActionCatalogService);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  protected readonly themes = this.service.themes;
  /** Not in a detached editor window: the color editor works on the main window. */
  protected readonly canOpenEditor = () => this.actions.isEnabled('view.themeStudio');
  protected readonly renaming = signal<string | null>(null);
  protected readonly deleting = signal<string | null>(null);
  protected readonly busy = signal(false);
  protected readonly error = signal<string | null>(null);

  protected swatch(theme: UserTheme): readonly string[] {
    const shown = findThemeById(theme.id);
    return [shown.background, shown.surface, shown.accent, shown.text];
  }

  protected baseName(theme: UserTheme): string {
    return findThemeById(theme.baseThemeId).name;
  }

  protected open(id: string, what: 'rename' | 'delete'): void {
    this.error.set(null);
    this.renaming.set(what === 'rename' ? id : null);
    this.deleting.set(what === 'delete' ? id : null);
    this.focus(id, what === 'rename' ? 'input' : '.keep');
  }

  protected leave(id: string, event?: Event): void {
    // Escape ends the renaming, not the settings
    event?.preventDefault();
    event?.stopPropagation();
    this.renaming.set(null);
    this.deleting.set(null);
    this.focus(id, '.edit');
  }

  protected async rename(theme: UserTheme, name: string): Promise<void> {
    const clean = name.trim();
    if (!clean || clean === theme.name) {
      this.leave(theme.id);
      return;
    }
    await this.run(async () => {
      await this.service.save({ ...theme, name: clean });
      this.leave(theme.id);
    });
  }

  protected async remove(theme: UserTheme): Promise<void> {
    await this.run(async () => {
      // first the settings: an id that is no longer known would become the default theme
      this.store.commitNow((doc) => withoutUserTheme(doc, theme));
      await this.service.remove(theme.id);
      this.deleting.set(null);
    });
  }

  private async run(work: () => Promise<void>): Promise<void> {
    if (this.busy()) {
      return;
    }
    this.busy.set(true);
    this.error.set(null);
    try {
      await work();
    } catch (err) {
      this.error.set(formatGlobalBackendError(err));
    } finally {
      this.busy.set(false);
    }
  }

  private focus(id: string, selector: string): void {
    setTimeout(() => {
      const row = this.host.nativeElement.querySelector(`[data-theme-id="${id}"]`);
      const target = row?.querySelector<HTMLElement>(selector);
      target?.focus();
      if (target instanceof HTMLInputElement) {
        target.select();
      }
    });
  }
}
