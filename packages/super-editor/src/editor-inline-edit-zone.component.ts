import {
  Component,
  ElementRef,
  afterNextRender,
  computed,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  InlineEditAnchor,
  InlineEditHunk,
  InlineEditScopeMode,
  composeInlineEditFromHunks,
} from './inline-edit.helper';

export interface InlineEditMentionChip {
  readonly id: string;
  readonly kind: string;
  readonly label: string;
  readonly path?: string | null;
  readonly content: string;
  readonly tokenEstimate: number;
}

export interface InlineEditMentionOption {
  readonly kind: string;
  readonly target: string;
  readonly label: string;
  readonly detail: string;
}

export interface InlineEditSubmitEvent {
  readonly instruction: string;
  readonly isFollowUp: boolean;
  readonly scopeMode: InlineEditScopeMode;
  readonly mentions: readonly InlineEditMentionChip[];
}

export interface InlineEditApplyEvent {
  readonly anchor: InlineEditAnchor;
  readonly originalCode: string;
  readonly finalCode: string;
}

@Component({
  selector: 'dc-editor-inline-edit-zone',
  imports: [DcIconComponent],
  host: {
    class: 'se-ie-zone-host',
    '(pointerdown)': '$event.stopPropagation()',
    '(keydown)': 'onZoneKeyDown($event)',
  },
  template: `
    <section
      class="se-ie-zone"
      role="region"
      aria-label="Inline AI Edit"
      data-testid="inline-edit-zone"
    >
      <header class="se-ie-header">
        <div class="se-ie-title-group">
          <span class="se-ie-badge">Inline AI</span>
          <span class="se-ie-scope-pill" data-testid="ie-scope-label">{{ scopeLabel() }}</span>
          @if (canToggleNoSelectionScope()) {
            <div class="se-ie-scope-toggle" role="group" aria-label="Edit target scope">
              <button
                type="button"
                class="se-ie-chip"
                data-testid="ie-scope-insert"
                [class.active]="anchor().mode === 'insertAtCaret'"
                [disabled]="streaming()"
                (click)="scopeModeChanged.emit('insertAtCaret')"
              >
                Insert at Caret
              </button>
              <button
                type="button"
                class="se-ie-chip"
                data-testid="ie-scope-block"
                [class.active]="anchor().mode === 'enclosingBlock'"
                [disabled]="streaming()"
                (click)="scopeModeChanged.emit('enclosingBlock')"
              >
                Edit Enclosing {{ enclosingNodeKind() || 'Block' }}
              </button>
            </div>
          }
          <span class="se-ie-meta" data-testid="ie-rules-badge">
            Active Rules: {{ activeRulesCount() }}
          </span>
          @if (modelLabel()) {
            <span class="se-ie-meta">{{ modelLabel() }}</span>
          }
        </div>
        <button
          type="button"
          class="se-ie-btn"
          aria-label="Close Inline AI Edit"
          data-testid="ie-close-btn"
          (click)="closed.emit()"
        >
          <dc-icon name="close" [size]="12" />
          <span>Esc</span>
        </button>
      </header>

      <form class="se-ie-form" (submit)="onPrimarySubmit($event)">
        <button
          type="button"
          class="se-ie-btn"
          data-testid="ie-mention-btn"
          title="Attach @-mention context (file, symbol, git diff, problems)"
          [disabled]="streaming()"
          (click)="toggleMentionPicker()"
        >
          <span>&#64; Context</span>
        </button>
        <input
          #instructionInput
          type="text"
          class="se-ie-input"
          data-testid="ie-instruction-input"
          aria-label="Inline edit instruction"
          placeholder="Describe the edit (or type @ to add context)..."
          [value]="instruction()"
          (input)="onInstructionInput($event)"
        />
        @if (streaming()) {
          <button
            type="button"
            class="se-ie-btn danger"
            data-testid="ie-stop-btn"
            (click)="stopRequested.emit()"
          >
            Stop
          </button>
        } @else {
          <button
            type="submit"
            class="se-ie-btn primary"
            data-testid="ie-submit-btn"
            [disabled]="!instruction().trim()"
          >
            {{ hasProposal() ? 'Regenerate' : 'Stream Edit' }}
          </button>
        }
      </form>

      @if (mentionPickerOpen()) {
        <div class="se-ie-mention-pop" role="listbox" aria-label="Inline edit mentions">
          <div class="se-ie-mention-bar">
            <input
              type="text"
              class="se-ie-input"
              data-testid="ie-mention-filter"
              placeholder="Filter files or symbols..."
              [value]="mentionQuery()"
              (input)="onMentionQueryInput($event)"
            />
          </div>
          @for (opt of mentionOptions(); track opt.kind + ':' + opt.target) {
            <button
              type="button"
              role="option"
              class="se-ie-mention-opt"
              data-testid="ie-mention-option"
              [attr.aria-selected]="false"
              (click)="selectMentionOption(opt)"
            >
              <strong>{{ opt.label }}</strong>
              <span class="se-ie-meta">{{ opt.detail }}</span>
            </button>
          } @empty {
            <div class="se-ie-meta se-ie-empty">No matching mentions found.</div>
          }
        </div>
      }

      @if (mentions().length > 0) {
        <div class="se-ie-chips" role="list" aria-label="Attached context">
          @for (chip of mentions(); track chip.id) {
            <span class="se-ie-chip active" role="listitem" data-testid="ie-mention-chip">
              <span>{{ chip.label }} ({{ chip.tokenEstimate }} tok)</span>
              <button
                type="button"
                class="se-ie-chip-x"
                aria-label="Remove mention"
                (click)="removeMention(chip.id)"
              >
                ×
              </button>
            </span>
          }
        </div>
      }

      @if (errorMessage(); as err) {
        <div class="se-ie-error" role="alert" data-testid="ie-error">{{ err }}</div>
      }

      @if (streaming() || hunks().length > 0) {
        <div class="se-ie-diff-box" data-testid="ie-diff-view">
          @if (streaming()) {
            <div class="se-ie-streaming-bar" role="status" aria-live="polite">
              Streaming inline diff...
            </div>
          }
          @for (hunk of hunks(); track hunk.id) {
            <div class="se-ie-hunk" [attr.data-status]="hunk.status" data-testid="ie-hunk">
              <div class="se-ie-hunk-bar">
                <span class="se-ie-meta">
                  Hunk #{{ $index + 1 }} (line {{ anchor().startLine + hunk.oldStartIndex }}) -
                  {{ hunk.status }}
                </span>
                <div class="se-ie-hunk-actions">
                  <button
                    type="button"
                    class="se-ie-btn"
                    data-testid="ie-hunk-accept"
                    [class.primary]="hunk.status === 'accepted'"
                    [disabled]="streaming()"
                    (click)="hunkDecision.emit({ hunkId: hunk.id, status: 'accepted' })"
                  >
                    Accept Hunk
                  </button>
                  <button
                    type="button"
                    class="se-ie-btn"
                    data-testid="ie-hunk-reject"
                    [class.danger]="hunk.status === 'rejected'"
                    [disabled]="streaming()"
                    (click)="hunkDecision.emit({ hunkId: hunk.id, status: 'rejected' })"
                  >
                    Reject Hunk
                  </button>
                </div>
              </div>
              @for (oldLine of hunk.oldLines; track $index) {
                <div class="se-ie-line del">- {{ oldLine }}</div>
              }
              @for (newLine of hunk.newLines; track $index) {
                <div class="se-ie-line add">+ {{ newLine }}</div>
              }
            </div>
          }
        </div>
      }

      @if (hasProposal() && !streaming()) {
        <form class="se-ie-form" (submit)="onFollowUpSubmit($event)">
          <input
            type="text"
            class="se-ie-input"
            data-testid="ie-followup-input"
            aria-label="Follow-up inline edit instruction"
            placeholder="Follow-up instruction in this same popup (e.g. keep signature unchanged)..."
            [value]="followUpText()"
            (input)="onFollowUpInput($event)"
          />
          <button
            type="submit"
            class="se-ie-btn"
            data-testid="ie-followup-btn"
            [disabled]="!followUpText().trim()"
          >
            Follow Up
          </button>
        </form>

        <footer class="se-ie-footer">
          <span class="se-ie-meta">
            Anchored to lines {{ anchor().startLine }}:{{ anchor().startColumn }}..{{
              anchor().endLine
            }}:{{ anchor().endColumn }} (atomic Undo)
          </span>
          <div class="se-ie-hunk-actions">
            <button
              type="button"
              class="se-ie-btn"
              data-testid="ie-reject-all"
              (click)="closed.emit()"
            >
              Reject
            </button>
            <button
              type="button"
              class="se-ie-btn primary"
              data-testid="ie-accept-all"
              (click)="onApplyAccepted()"
            >
              {{ hasRejectedHunks() ? 'Apply Accepted Hunks' : 'Accept All' }}
            </button>
          </div>
        </footer>
      }
    </section>
  `,
  styles: `
    :host {
      display: block;
      margin: 4px 12px 6px 56px;
    }

    .se-ie-zone {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 12px;
      box-shadow: var(--dc-shadow-popover);
    }

    .se-ie-header,
    .se-ie-title-group,
    .se-ie-scope-toggle,
    .se-ie-form,
    .se-ie-chips,
    .se-ie-hunk-bar,
    .se-ie-hunk-actions,
    .se-ie-footer {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .se-ie-header,
    .se-ie-hunk-bar,
    .se-ie-footer {
      justify-content: space-between;
    }

    .se-ie-badge {
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-size: 10px;
      font-weight: 700;
    }

    .se-ie-scope-pill,
    .se-ie-meta {
      color: var(--dc-text-muted);
      font-size: 11px;
    }

    .se-ie-input {
      flex: 1 1 200px;
      min-width: 140px;
      height: 26px;
      padding: 0 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-ui);
      font-size: 12px;
    }

    .se-ie-btn,
    .se-ie-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      height: 24px;
      padding: 0 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-header);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .se-ie-btn.primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .se-ie-btn.danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .se-ie-chip.active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
    }

    .se-ie-chip-x {
      border: 0;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      padding: 0 2px;
    }

    .se-ie-btn:disabled,
    .se-ie-chip:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .se-ie-mention-pop {
      display: flex;
      flex-direction: column;
      gap: 4px;
      max-height: 160px;
      overflow-y: auto;
      padding: 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .se-ie-mention-opt {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 4px 6px;
      border: 0;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
      font-size: 11px;
    }

    .se-ie-mention-opt:hover {
      background: var(--dc-bg-hover);
    }

    .se-ie-error {
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-danger);
      color: var(--dc-danger);
      font-size: 11px;
    }

    .se-ie-diff-box {
      display: flex;
      flex-direction: column;
      gap: 6px;
      max-height: 280px;
      overflow-y: auto;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      padding: 6px;
      font-family: var(--dc-font-mono);
      font-size: 12px;
    }

    .se-ie-streaming-bar {
      color: var(--dc-accent);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      font-weight: 600;
    }

    .se-ie-hunk {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      overflow: hidden;
    }

    .se-ie-hunk[data-status='rejected'] {
      opacity: 0.55;
    }

    .se-ie-hunk-bar {
      padding: 3px 6px;
      background: var(--dc-bg-header);
      font-family: var(--dc-font-ui);
    }

    .se-ie-line {
      padding: 1px 8px;
      white-space: pre-wrap;
      word-break: break-word;
    }

    .se-ie-line.del {
      background: color-mix(in srgb, var(--dc-danger) 14%, transparent);
      color: var(--dc-danger);
      text-decoration: line-through;
    }

    .se-ie-line.add {
      background: color-mix(in srgb, var(--dc-success) 16%, transparent);
      color: var(--dc-success);
    }
  `,
})
export class EditorInlineEditZoneComponent {
  readonly anchor = input.required<InlineEditAnchor>();
  readonly originalCode = input<string>('');
  readonly proposedCode = input<string>('');
  readonly hunks = input<readonly InlineEditHunk[]>([]);
  readonly streaming = input<boolean>(false);
  readonly errorMessage = input<string | null>(null);
  readonly activeRulesCount = input<number>(0);
  readonly modelLabel = input<string>('');
  readonly enclosingNodeKind = input<string | null>(null);
  readonly hasEnclosingBlockOption = input<boolean>(false);
  readonly mentionOptions = input<readonly InlineEditMentionOption[]>([]);

  readonly submitted = output<InlineEditSubmitEvent>();
  readonly scopeModeChanged = output<InlineEditScopeMode>();
  readonly hunkDecision = output<{
    readonly hunkId: string;
    readonly status: 'accepted' | 'rejected';
  }>();
  readonly mentionQueryChanged = output<string>();
  readonly mentionRequested = output<InlineEditMentionOption>();
  readonly applied = output<InlineEditApplyEvent>();
  readonly stopRequested = output<void>();
  readonly closed = output<void>();

  private readonly instructionInputRef =
    viewChild<ElementRef<HTMLInputElement>>('instructionInput');

  readonly instruction = signal<string>('');
  readonly followUpText = signal<string>('');
  readonly mentions = signal<readonly InlineEditMentionChip[]>([]);
  readonly mentionPickerOpen = signal<boolean>(false);
  readonly mentionQuery = signal<string>('');

  constructor() {
    afterNextRender(() => {
      this.instructionInputRef()?.nativeElement.focus();
    });
  }

  readonly hasProposal = computed<boolean>(
    () => this.proposedCode().length > 0 || this.hunks().length > 0,
  );
  readonly hasRejectedHunks = computed<boolean>(() =>
    this.hunks().some((h) => h.status === 'rejected'),
  );
  readonly canToggleNoSelectionScope = computed<boolean>(
    () => this.anchor().mode !== 'selection' && this.hasEnclosingBlockOption(),
  );
  readonly scopeLabel = computed<string>(() => {
    const a = this.anchor();
    if (a.mode === 'selection') {
      return `Selection L${a.startLine}-L${a.endLine}`;
    }
    if (a.mode === 'enclosingBlock') {
      return `Enclosing ${a.nodeKind ?? 'block'} L${a.startLine}-L${a.endLine}`;
    }
    return `Insert at Caret L${a.startLine}:${a.startColumn}`;
  });

  addResolvedMention(chip: InlineEditMentionChip): void {
    if (this.mentions().some((m) => m.id === chip.id)) {
      return;
    }
    this.mentions.update((list) => [...list, chip]);
    this.mentionPickerOpen.set(false);
  }

  protected onZoneKeyDown(event: KeyboardEvent): void {
    event.stopPropagation();
    if (event.key === 'Escape') {
      event.preventDefault();
      if (this.mentionPickerOpen()) {
        this.mentionPickerOpen.set(false);
      } else {
        this.closed.emit();
      }
    }
  }

  protected onInstructionInput(event: Event): void {
    const val = (event.target as HTMLInputElement).value;
    this.instruction.set(val);
    if (val.endsWith('@')) {
      this.mentionPickerOpen.set(true);
      this.mentionQueryChanged.emit('');
    }
  }

  protected onFollowUpInput(event: Event): void {
    this.followUpText.set((event.target as HTMLInputElement).value);
  }

  protected toggleMentionPicker(): void {
    const next = !this.mentionPickerOpen();
    this.mentionPickerOpen.set(next);
    if (next) {
      this.mentionQueryChanged.emit(this.mentionQuery());
    }
  }

  protected onMentionQueryInput(event: Event): void {
    const q = (event.target as HTMLInputElement).value;
    this.mentionQuery.set(q);
    this.mentionQueryChanged.emit(q);
  }

  protected selectMentionOption(opt: InlineEditMentionOption): void {
    this.mentionRequested.emit(opt);
  }

  protected removeMention(id: string): void {
    this.mentions.update((list) => list.filter((m) => m.id !== id));
  }

  protected onPrimarySubmit(event: Event): void {
    event.preventDefault();
    const text = this.instruction().trim();
    if (!text || this.streaming()) return;
    this.submitted.emit({
      instruction: text,
      isFollowUp: false,
      scopeMode: this.anchor().mode,
      mentions: this.mentions(),
    });
  }

  protected onFollowUpSubmit(event: Event): void {
    event.preventDefault();
    const text = this.followUpText().trim();
    if (!text || this.streaming()) return;
    this.followUpText.set('');
    this.submitted.emit({
      instruction: text,
      isFollowUp: true,
      scopeMode: this.anchor().mode,
      mentions: this.mentions(),
    });
  }

  protected onApplyAccepted(): void {
    const finalCode =
      this.hunks().length > 0
        ? composeInlineEditFromHunks(this.originalCode(), this.hunks(), true)
        : this.proposedCode();
    this.applied.emit({
      anchor: this.anchor(),
      originalCode: this.originalCode(),
      finalCode,
    });
  }
}
