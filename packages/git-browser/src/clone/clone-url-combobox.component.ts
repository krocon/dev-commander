import { Component, ElementRef, inject, input, output, signal, viewChild } from '@angular/core';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';

let comboSeq = 0;

/**
 * Editable URL field with history (ARIA 1.2 combobox: `role="combobox"`, `aria-expanded`,
 * `aria-controls`, listbox with `aria-activedescendant`). `Alt+ArrowDown` or the arrow button
 * opens the history; the last option clears it.
 */
@Component({
  selector: 'dc-clone-url-combobox',
  imports: [DcIconComponent],
  styleUrl: './clone-fields.css',
  // Fills the field column of the dialog grid (the URL input used to keep its intrinsic width).
  host: { style: 'display: block; min-width: 0' },
  template: `
    <div class="dc-clone-combo">
      <input
        #inputEl
        type="text"
        class="dc-clone-input"
        role="combobox"
        autocomplete="off"
        spellcheck="false"
        aria-autocomplete="list"
        data-testid="clone-url-input"
        data-autofocus="true"
        [id]="inputId()"
        [attr.aria-labelledby]="labelledBy()"
        [attr.aria-describedby]="describedBy() || null"
        [attr.aria-invalid]="invalid() ? 'true' : null"
        [attr.aria-expanded]="open() ? 'true' : 'false'"
        [attr.aria-controls]="listId"
        [attr.aria-activedescendant]="open() && active() >= 0 ? optionId(active()) : null"
        [value]="value()"
        [disabled]="disabled()"
        (input)="valueChange.emit(textOf($event))"
        (paste)="onPaste($event)"
        (blur)="blurred.emit()"
        (keydown)="onKeydown($event)"
      />
      <button
        type="button"
        class="dc-clone-combo-btn"
        tabindex="-1"
        data-testid="clone-url-history-btn"
        [attr.aria-label]="i18n.t('clone.url.showHistory')"
        [attr.aria-expanded]="open() ? 'true' : 'false'"
        [attr.aria-controls]="listId"
        [disabled]="disabled()"
        (click)="toggle()"
      >
        <dc-icon name="chevron-down" [size]="12" />
      </button>
      @if (open()) {
        <ul
          class="dc-clone-combo-list dc-dropdown-panel"
          role="listbox"
          data-testid="clone-url-history"
          [id]="listId"
          [attr.aria-label]="i18n.t('clone.url.history')"
        >
          @for (url of history(); track url; let i = $index) {
            <li
              role="option"
              class="dc-clone-combo-option"
              [id]="optionId(i)"
              [class.dc-clone-combo-active]="active() === i"
              [attr.aria-selected]="active() === i ? 'true' : 'false'"
              (mousedown)="$event.preventDefault()"
              (click)="choose(i)"
            >
              {{ url }}
            </li>
          } @empty {
            <li role="option" class="dc-clone-combo-empty" aria-disabled="true">
              {{ i18n.t('clone.url.historyEmpty') }}
            </li>
          }
          @if (history().length > 0) {
            <li
              role="option"
              class="dc-clone-combo-option dc-clone-combo-clear"
              data-testid="clone-url-history-clear"
              [id]="optionId(history().length)"
              [class.dc-clone-combo-active]="active() === history().length"
              [attr.aria-selected]="active() === history().length ? 'true' : 'false'"
              (mousedown)="$event.preventDefault()"
              (click)="choose(history().length)"
            >
              {{ i18n.t('clone.url.clearHistory') }}
            </li>
          }
        </ul>
      }
    </div>
  `,
})
export class CloneUrlComboboxComponent {
  readonly i18n = inject(I18nService);
  readonly value = input('');
  readonly history = input<readonly string[]>([]);
  readonly disabled = input(false);
  readonly invalid = input(false);
  readonly inputId = input.required<string>();
  readonly labelledBy = input<string | null>(null);
  readonly describedBy = input<string | null>(null);

  readonly valueChange = output<string>();
  /** A pasted URL (raw text; the dialog normalizes it). */
  readonly pasted = output<string>();
  readonly picked = output<string>();
  readonly enter = output<void>();
  readonly blurred = output<void>();
  readonly clearHistory = output<void>();

  readonly open = signal(false);
  readonly active = signal(-1);
  readonly listId = `dc-clone-url-list-${++comboSeq}`;
  private readonly inputEl = viewChild<ElementRef<HTMLInputElement>>('inputEl');

  optionId(index: number): string {
    return `${this.listId}-opt-${index}`;
  }

  textOf(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }

  focus(): void {
    this.inputEl()?.nativeElement.focus();
  }

  toggle(): void {
    if (this.open()) {
      this.close();
    } else {
      this.show();
    }
    this.focus();
  }

  show(): void {
    this.open.set(true);
    this.active.set(-1);
  }

  close(): void {
    this.open.set(false);
    this.active.set(-1);
  }

  choose(index: number): void {
    const history = this.history();
    if (index === history.length && history.length > 0) {
      this.clearHistory.emit();
    } else if (history[index] !== undefined) {
      this.picked.emit(history[index]);
    }
    this.close();
    this.focus();
  }

  onPaste(event: ClipboardEvent): void {
    const text = event.clipboardData?.getData('text/plain');
    if (text === undefined || text === null) {
      return;
    }
    event.preventDefault();
    this.pasted.emit(text);
  }

  onKeydown(event: KeyboardEvent): void {
    const count = this.history().length + (this.history().length > 0 ? 1 : 0);
    if (event.key === 'ArrowDown' && (event.altKey || !this.open())) {
      event.preventDefault();
      this.show();
      return;
    }
    if (!this.open()) {
      if (event.key === 'Enter') {
        event.preventDefault();
        this.enter.emit();
      }
      return;
    }
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      this.active.set(count === 0 ? -1 : (this.active() + 1) % count);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      this.active.set(count === 0 ? -1 : this.active() <= 0 ? count - 1 : this.active() - 1);
    } else if (event.key === 'Enter') {
      event.preventDefault();
      if (this.active() >= 0) {
        this.choose(this.active());
      } else {
        this.close();
      }
    } else if (event.key === 'Escape') {
      // Only the list closes, not the dialog.
      event.preventDefault();
      event.stopPropagation();
      this.close();
    } else if (event.key === 'Tab') {
      this.close();
    }
  }
}
