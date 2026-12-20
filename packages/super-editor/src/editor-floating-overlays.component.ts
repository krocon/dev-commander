import {
  Component,
  ElementRef,
  computed,
  effect,
  input,
  output,
  signal,
  viewChild,
  viewChildren,
} from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  EditorCodeActionItem,
  EditorGitHunk,
  EditorHoverCard,
  EditorSignatureHelp,
} from './editor-intelligence.models';
import { clampOverlayPosition } from './editor-wrap-layout';

export type EditorOverlayCodeActions = readonly EditorCodeActionItem[];
export type EditorOverlayHover = EditorHoverCard;
export type EditorOverlaySignature = EditorSignatureHelp;
export type EditorOverlayGitHunk = EditorGitHunk;

@Component({
  selector: 'dc-editor-floating-overlays',
  imports: [DcIconComponent],
  template: `
    @if (signatureHelp(); as sig) {
      <div
        id="dc-sig-help-tooltip"
        class="se-sig-popup"
        role="tooltip"
        aria-live="polite"
        aria-label="Parameter hints"
        [style.left.px]="signaturePos().leftPx"
        [style.top.px]="signaturePos().topPx"
      >
        <span class="se-sig-text">{{ sig.signatures[sig.activeSignature]?.label }}</span>
        <button
          type="button"
          class="ov-icon-btn"
          aria-label="Close parameter hints"
          (click)="signatureClosed.emit()"
        >
          <dc-icon name="close" [size]="11" />
        </button>
      </div>
    }

    @if (hoverCard(); as hover) {
      <div
        id="dc-hover-tooltip"
        class="se-hover-card"
        role="tooltip"
        aria-label="Symbol documentation"
        [style.left.px]="hoverPos().leftPx"
        [style.top.px]="hoverPos().topPx"
      >
        <div class="se-hover-head">
          <code>{{ hover.signature }}</code>
          <button
            type="button"
            class="ov-icon-btn"
            aria-label="Close hover card"
            (click)="hoverClosed.emit()"
          >
            <dc-icon name="close" [size]="11" />
          </button>
        </div>
        <p class="se-hover-doc">{{ hover.documentation }}</p>
        <div class="se-hover-links">
          <button type="button" class="ov-btn" (click)="peekRequested.emit()">
            Peek Definition
          </button>
          <button type="button" class="ov-btn" (click)="renameRequested.emit()">Rename (F2)</button>
        </div>
      </div>
    }

    @if (codeActionsOpen() && codeActions().length > 0) {
      <div
        #codeActionsMenu
        class="se-code-actions"
        role="menu"
        tabindex="-1"
        aria-label="Code Actions and Quick Fixes"
        [style.left.px]="codeActionsPos().leftPx"
        [style.top.px]="codeActionsPos().topPx"
        (keydown)="onCodeActionKeydown($event)"
      >
        @for (action of codeActions(); track action.id; let idx = $index) {
          <button
            #codeActionBtn
            type="button"
            role="menuitem"
            class="se-ca-item"
            [class.active]="idx === activeCodeActionIdx()"
            (mouseenter)="activeCodeActionIdx.set(idx)"
            (click)="codeActionSelected.emit(action)"
          >
            <dc-icon
              [name]="
                action.category === 'ai'
                  ? 'sparkles'
                  : action.category === 'quickfix'
                    ? 'lightbulb'
                    : 'wand'
              "
              [size]="13"
              tone="accent"
            />
            <span>{{ action.title }}</span>
          </button>
        }
      </div>
    }

    @if (inlineRenameOpen()) {
      <form
        class="se-rename-box"
        role="dialog"
        aria-label="Rename symbol"
        [style.left.px]="renamePos().leftPx"
        [style.top.px]="renamePos().topPx"
        (submit)="onRenameSubmit($event)"
      >
        <dc-icon name="edit" [size]="13" tone="accent" />
        <input
          #renameInput
          type="text"
          class="se-rename-input"
          aria-label="New symbol name"
          [value]="inlineRenameDraft()"
          (input)="onRenameInput($event)"
          (keydown.escape)="onRenameEscape($event)"
        />
        <button type="submit" class="ov-btn active">Rename</button>
        <button
          type="button"
          class="ov-icon-btn"
          aria-label="Cancel rename"
          (click)="renameCanceled.emit()"
        >
          <dc-icon name="close" [size]="12" />
        </button>
      </form>
    }
  `,
  styles: `
    .se-sig-popup,
    .se-hover-card,
    .se-code-actions,
    .se-rename-box {
      position: absolute;
      z-index: 48;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow);
    }

    .se-sig-popup {
      display: inline-flex;
      align-items: center;
      gap: 8px;
      padding: 4px 8px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .se-hover-card {
      max-width: 420px;
      padding: 8px 10px;
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .se-hover-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .se-hover-doc {
      margin: 0;
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .se-hover-links {
      display: flex;
      gap: 6px;
    }

    .se-code-actions {
      padding: 4px;
      display: flex;
      flex-direction: column;
      gap: 2px;
      min-width: 240px;
    }

    .se-ca-item {
      display: flex;
      align-items: center;
      gap: 7px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      padding: 5px 8px;
      text-align: left;
      cursor: pointer;
    }

    .se-ca-item.active,
    .se-ca-item:hover {
      background: var(--dc-bg-selected);
    }

    .se-rename-box {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      padding: 5px 8px;
    }

    .se-rename-input {
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 12px;
      padding: 3px 6px;
      width: 180px;
    }

    .ov-btn,
    .ov-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: 1px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 3px 6px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
    }

    .ov-btn:hover,
    .ov-icon-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .ov-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
    }
  `,
})
export class EditorFloatingOverlaysComponent {
  readonly signatureHelp = input<EditorSignatureHelp | null>(null);
  readonly hoverCard = input<EditorHoverCard | null>(null);
  readonly codeActionsOpen = input<boolean>(false);
  readonly codeActions = input<readonly EditorCodeActionItem[]>([]);
  readonly inlineRenameOpen = input<boolean>(false);
  readonly inlineRenameDraft = input<string>('');
  readonly anchorLeft = input<number>(84);
  readonly anchorTop = input<number>(28);
  readonly hoverAnchorLeft = input<number | null>(null);
  readonly hoverAnchorTop = input<number | null>(null);
  readonly lineHeightPx = input<number>(20);
  readonly containerWidth = input<number>(800);
  readonly containerHeight = input<number>(500);

  readonly signatureClosed = output<void>();
  readonly hoverClosed = output<void>();
  readonly peekRequested = output<void>();
  readonly renameRequested = output<void>();
  readonly codeActionSelected = output<EditorCodeActionItem>();
  readonly codeActionsClosed = output<void>();
  readonly renameDraftChange = output<string>();
  readonly renameCommitted = output<void>();
  readonly renameCanceled = output<void>();

  readonly activeCodeActionIdx = signal<number>(0);
  private readonly renameInputRef = viewChild<ElementRef<HTMLInputElement>>('renameInput');
  private readonly codeActionsMenuRef = viewChild<ElementRef<HTMLElement>>('codeActionsMenu');
  private readonly codeActionBtnRefs = viewChildren<ElementRef<HTMLButtonElement>>('codeActionBtn');

  constructor() {
    effect(() => {
      if (this.inlineRenameOpen()) {
        queueMicrotask(() => {
          const el = this.renameInputRef()?.nativeElement;
          if (el) {
            el.focus();
            el.select();
          }
        });
      }
    });

    effect(() => {
      if (this.codeActionsOpen() && this.codeActions().length > 0) {
        this.activeCodeActionIdx.set(0);
        queueMicrotask(() => {
          const firstBtn = this.codeActionBtnRefs()[0]?.nativeElement;
          if (firstBtn) {
            firstBtn.focus();
          } else {
            this.codeActionsMenuRef()?.nativeElement.focus();
          }
        });
      }
    });
  }

  readonly signaturePos = computed(() => {
    // Prefer placing signature help directly ABOVE the caret line when room exists.
    const aboveTop = this.anchorTop() - 36;
    if (aboveTop >= 8) {
      return {
        leftPx: Math.max(8, Math.min(this.anchorLeft(), Math.max(8, this.containerWidth() - 320))),
        topPx: aboveTop,
      };
    }
    return clampOverlayPosition(
      this.anchorLeft(),
      this.anchorTop(),
      this.lineHeightPx(),
      320,
      34,
      this.containerWidth(),
      this.containerHeight(),
    );
  });

  readonly hoverPos = computed(() =>
    clampOverlayPosition(
      this.hoverAnchorLeft() ?? this.anchorLeft(),
      this.hoverAnchorTop() ?? this.anchorTop(),
      this.lineHeightPx(),
      420,
      140,
      this.containerWidth(),
      this.containerHeight(),
    ),
  );

  readonly codeActionsPos = computed(() =>
    clampOverlayPosition(
      this.anchorLeft(),
      this.anchorTop(),
      this.lineHeightPx(),
      260,
      Math.min(240, Math.max(56, this.codeActions().length * 30 + 16)),
      this.containerWidth(),
      this.containerHeight(),
    ),
  );

  readonly renamePos = computed(() =>
    clampOverlayPosition(
      this.anchorLeft(),
      this.anchorTop(),
      this.lineHeightPx(),
      290,
      44,
      this.containerWidth(),
      this.containerHeight(),
    ),
  );

  onCodeActionKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      this.codeActionsClosed.emit();
      return;
    }
    const items = this.codeActions();
    if (items.length === 0) return;
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      const nextIdx = (this.activeCodeActionIdx() + 1) % items.length;
      this.activeCodeActionIdx.set(nextIdx);
      this.codeActionBtnRefs()[nextIdx]?.nativeElement.focus();
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      const nextIdx = (this.activeCodeActionIdx() - 1 + items.length) % items.length;
      this.activeCodeActionIdx.set(nextIdx);
      this.codeActionBtnRefs()[nextIdx]?.nativeElement.focus();
    } else if (event.key === 'Enter') {
      event.preventDefault();
      const item = items[this.activeCodeActionIdx()];
      if (item) this.codeActionSelected.emit(item);
    }
  }

  onRenameEscape(event: Event): void {
    event.preventDefault();
    event.stopPropagation();
    this.renameCanceled.emit();
  }

  onRenameInput(event: Event): void {
    this.renameDraftChange.emit((event.target as HTMLInputElement).value);
  }

  onRenameSubmit(event: Event): void {
    event.preventDefault();
    this.renameCommitted.emit();
  }
}

@Component({
  selector: 'dc-editor-snippet-choices-popup',
  template: `
    @if (open() && choices().length > 0) {
      <div
        class="ov-snippet-choices"
        role="listbox"
        aria-label="Snippet choice values"
        [style.left.px]="popupPos().leftPx"
        [style.top.px]="popupPos().topPx"
      >
        @for (choice of choices(); track choice; let idx = $index) {
          <button
            type="button"
            class="ov-choice-row"
            role="option"
            [class.active]="idx === selectedIndex()"
            [attr.aria-selected]="idx === selectedIndex()"
            (mousedown)="$event.preventDefault(); choiceSelected.emit(choice)"
          >
            {{ choice }}
          </button>
        }
      </div>
    }
  `,
  styles: [
    `
      .ov-snippet-choices {
        position: absolute;
        z-index: 44;
        min-width: 120px;
        max-width: 240px;
        max-height: 180px;
        overflow-y: auto;
        padding: 3px;
        background: var(--dc-bg-elevated);
        border: 1px solid var(--dc-border);
        border-radius: 5px;
        box-shadow: var(--dc-shadow-md);
        display: flex;
        flex-direction: column;
        gap: 1px;
      }
      .ov-choice-row {
        display: flex;
        align-items: center;
        width: 100%;
        padding: 3px 8px;
        border: 0;
        border-radius: 3px;
        background: transparent;
        color: var(--dc-text);
        font-family: var(--dc-font-mono);
        font-size: 11px;
        text-align: left;
        cursor: pointer;
      }
      .ov-choice-row:hover {
        background: var(--dc-bg-hover);
      }
      .ov-choice-row.active {
        background: var(--dc-accent-subtle);
        color: var(--dc-text);
        font-weight: 600;
      }
    `,
  ],
})
export class EditorSnippetChoicesPopupComponent {
  readonly open = input(false);
  readonly choices = input<readonly string[]>([]);
  readonly selectedIndex = input(0);
  readonly anchorLeft = input(0);
  readonly anchorTop = input(0);
  readonly lineHeightPx = input(20);
  readonly containerWidth = input(800);
  readonly containerHeight = input(600);

  readonly choiceSelected = output<string>();

  readonly popupPos = computed(() =>
    clampOverlayPosition(
      this.anchorLeft(),
      this.anchorTop(),
      this.lineHeightPx(),
      180,
      Math.min(180, this.choices().length * 24 + 12),
      this.containerWidth(),
      this.containerHeight(),
    ),
  );
}
