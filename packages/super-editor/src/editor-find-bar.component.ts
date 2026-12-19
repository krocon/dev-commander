import { DOCUMENT } from '@angular/common';
import {
  Component,
  ElementRef,
  afterNextRender,
  inject,
  input,
  output,
  viewChild,
} from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import type { SearchOptions } from './editor-backend.models';

@Component({
  selector: 'dc-editor-find-bar',
  imports: [DcIconComponent],
  template: `
    <div class="se-findbar" role="search" aria-label="Find and replace in file">
      <div class="se-find-row">
        <input
          #findInput
          type="text"
          class="se-find-input"
          placeholder="Find..."
          aria-label="Find query"
          [value]="query()"
          (input)="queryChange.emit(inputVal($event))"
          (keydown.enter)="navigateMatch.emit(1)"
          (keydown.shift.enter)="navigateMatch.emit(-1)"
          (keydown.escape)="closed.emit()"
        />
        <span class="se-find-count" aria-live="polite">{{ matchSummary() }}</span>
        <button
          type="button"
          class="se-toggle-btn"
          [class.active]="options().caseSensitive"
          [attr.aria-pressed]="options().caseSensitive"
          aria-label="Match Case"
          title="Match Case"
          (click)="optionToggled.emit('caseSensitive')"
        >
          <dc-icon name="case-sensitive" [size]="13" />
        </button>
        <button
          type="button"
          class="se-toggle-btn"
          [class.active]="options().wholeWord"
          [attr.aria-pressed]="options().wholeWord"
          aria-label="Whole Word"
          title="Whole Word"
          (click)="optionToggled.emit('wholeWord')"
        >
          <dc-icon name="whole-word" [size]="13" />
        </button>
        <button
          type="button"
          class="se-toggle-btn"
          [class.active]="options().regex"
          [attr.aria-pressed]="options().regex"
          aria-label="Regular Expression"
          title="Regular Expression"
          (click)="optionToggled.emit('regex')"
        >
          <dc-icon name="regex" [size]="13" />
        </button>
        <button
          type="button"
          class="se-toggle-btn"
          [class.active]="options().inSelection"
          [attr.aria-pressed]="options().inSelection"
          aria-label="Find in Selection"
          title="Find in Selection"
          (click)="optionToggled.emit('inSelection')"
        >
          Sel
        </button>
        <button
          type="button"
          class="se-icon-btn"
          aria-label="Previous match"
          title="Previous Match (Shift+Enter)"
          (click)="navigateMatch.emit(-1)"
        >
          <dc-icon name="arrow-up" [size]="13" />
        </button>
        <button
          type="button"
          class="se-icon-btn"
          aria-label="Next match"
          title="Next Match (Enter)"
          (click)="navigateMatch.emit(1)"
        >
          <dc-icon name="arrow-down" [size]="13" />
        </button>
        <button
          type="button"
          class="se-toggle-btn"
          [class.active]="replaceOpen()"
          [attr.aria-pressed]="replaceOpen()"
          title="Toggle Replace"
          (click)="replaceToggled.emit()"
        >
          <dc-icon name="replace" [size]="13" />
          <span>Replace</span>
        </button>
        <button
          type="button"
          class="se-icon-btn"
          aria-label="Close find bar"
          title="Close (Esc)"
          (click)="closed.emit()"
        >
          <dc-icon name="close" [size]="13" />
        </button>
      </div>

      @if (replaceOpen()) {
        <div class="se-find-row">
          <input
            type="text"
            class="se-find-input"
            placeholder="Replace with..."
            aria-label="Replacement text"
            [value]="replaceText()"
            (input)="replaceTextChange.emit(inputVal($event))"
            (keydown.enter)="replaceCurrent.emit()"
            (keydown.escape)="closed.emit()"
          />
          <button
            type="button"
            class="se-toggle-btn"
            [class.active]="options().preserveCase"
            [attr.aria-pressed]="options().preserveCase"
            aria-label="Preserve Case"
            title="Preserve Case (AB)"
            (click)="optionToggled.emit('preserveCase')"
          >
            AB
          </button>
          <button type="button" class="se-action-btn" (click)="replaceCurrent.emit()">
            Replace
          </button>
          <button type="button" class="se-action-btn" (click)="replaceAll.emit()">
            Replace All
          </button>
        </div>
      }
    </div>
  `,
  styles: `
    .se-findbar {
      display: flex;
      flex-direction: column;
      gap: 5px;
      margin: 2px 14px 6px;
      padding: 6px 10px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .se-find-row {
      display: flex;
      align-items: center;
      gap: 5px;
      flex-wrap: wrap;
    }

    .se-find-input {
      flex: 1 1 180px;
      min-width: 140px;
      max-width: 320px;
      padding: 4px 9px;
      font-size: 12px;
      font-family: var(--dc-font-mono);
      color: var(--dc-text);
      background: var(--ed-bg);
      border: none;
      border-radius: 6px;
      box-shadow: inset 0 0 0 1px var(--dc-border-subtle);
    }

    .se-find-input:focus {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .se-find-count {
      font-size: 11px;
      color: var(--dc-text-muted);
      min-width: 64px;
    }

    .se-icon-btn,
    .se-action-btn,
    .se-toggle-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 4px 7px;
      border-radius: 6px;
      cursor: pointer;
    }

    .se-icon-btn:hover,
    .se-action-btn:hover,
    .se-toggle-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .se-action-btn.active,
    .se-toggle-btn.active,
    .se-icon-btn.active {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-weight: 600;
    }
  `,
})
export class EditorFindBarComponent {
  readonly query = input<string>('');
  readonly replaceText = input<string>('');
  readonly replaceOpen = input<boolean>(false);
  readonly options = input.required<SearchOptions>();
  readonly matchSummary = input<string>('');

  readonly queryChange = output<string>();
  readonly replaceTextChange = output<string>();
  readonly replaceToggled = output<void>();
  readonly optionToggled = output<keyof SearchOptions>();
  readonly navigateMatch = output<number>();
  readonly replaceCurrent = output<void>();
  readonly replaceAll = output<void>();
  readonly closed = output<void>();

  private readonly hostRef = inject<ElementRef<HTMLElement>>(ElementRef);
  private readonly document = inject(DOCUMENT);
  private readonly findInput = viewChild<ElementRef<HTMLInputElement>>('findInput');

  constructor() {
    afterNextRender(() => {
      this.focusInput(this.query());
    });
  }

  focusInput(expectedValue?: string): void {
    const el = this.findInput()?.nativeElement;
    if (!el) return;
    if (expectedValue !== undefined && el.value !== expectedValue) {
      el.value = expectedValue;
    }
    el.focus();
    el.select();
  }

  hasFocus(): boolean {
    const active = this.document.activeElement;
    return Boolean(active && this.hostRef.nativeElement.contains(active));
  }

  inputVal(event: Event): string {
    return (event.target as HTMLInputElement).value;
  }
}
