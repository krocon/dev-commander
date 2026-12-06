import { Component, computed, effect, input, output, signal } from '@angular/core';
import { DcIconComponent, ModalDialogComponent } from '@dev-commander/ui-kit';
import { LocalHistoryLabelEvent } from './tab-actions.models';

let labelDialogSeq = 0;

const QUICK_LABEL_PRESETS: readonly string[] = [
  'Before refactor',
  'Working checkpoint',
  'Pre-release milestone',
];

@Component({
  selector: 'dc-local-history-label-dialog',
  imports: [ModalDialogComponent, DcIconComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      title="Put Local History Label"
      width="460px"
      (closed)="close()"
    >
      <form class="dc-lhl-form" (submit)="onSubmit($event)">
        <div class="dc-lhl-target">
          <dc-icon name="history" [size]="15" tone="accent" />
          <div class="dc-lhl-target-copy">
            <span class="dc-lhl-file">{{ fileName() }}</span>
            <span class="dc-lhl-path">{{ filePath() || 'Active workspace' }}</span>
          </div>
        </div>

        <div class="dc-lhl-field">
          <label class="dc-lhl-label" [for]="labelInputId">Milestone label</label>
          <input
            [id]="labelInputId"
            type="text"
            class="dc-lhl-input"
            data-autofocus="true"
            required
            maxlength="120"
            autocomplete="off"
            placeholder="e.g. Before API refactor"
            [value]="labelText()"
            [attr.aria-invalid]="errorMessage() !== null"
            (input)="onLabelInput($event)"
          />
          <div class="dc-lhl-presets" role="group" aria-label="Quick milestone label presets">
            @for (preset of quickPresets; track preset) {
              <button type="button" class="dc-lhl-chip" (click)="applyPreset(preset)">
                <dc-icon name="tag" [size]="11" />
                <span>{{ preset }}</span>
              </button>
            }
          </div>
        </div>

        <div class="dc-lhl-field">
          <label class="dc-lhl-label" [for]="notesInputId">Notes (optional)</label>
          <textarea
            [id]="notesInputId"
            rows="3"
            class="dc-lhl-textarea"
            placeholder="Optional context saved with this Local History milestone..."
            [value]="notesText()"
            (input)="onNotesInput($event)"
          ></textarea>
        </div>

        @if (errorMessage(); as err) {
          <div class="dc-lhl-error" role="alert">
            <dc-icon name="error" [size]="14" tone="danger" />
            <span>{{ err }}</span>
          </div>
        }
      </form>

      <div dcModalFooter class="dc-lhl-footer">
        <button type="button" class="dc-lhl-btn" (click)="close()">Cancel</button>
        <button type="button" class="dc-lhl-btn dc-lhl-btn-primary" (click)="submitLabel()">
          <dc-icon name="check" [size]="13" />
          <span>Put Label</span>
        </button>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-lhl-form {
      display: flex;
      flex-direction: column;
      gap: 12px;
      font-family: var(--dc-font-ui);
      color: var(--dc-text);
    }

    .dc-lhl-target {
      display: flex;
      align-items: center;
      gap: 10px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
    }

    .dc-lhl-target-copy {
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-lhl-file {
      font-size: 12px;
      font-weight: 600;
    }

    .dc-lhl-path {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-lhl-field {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-lhl-label {
      font-size: 12px;
      font-weight: 600;
    }

    .dc-lhl-input,
    .dc-lhl-textarea {
      padding: 6px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 12px;
      font-family: var(--dc-font-ui);
    }

    .dc-lhl-textarea {
      resize: vertical;
    }

    .dc-lhl-input:focus-visible,
    .dc-lhl-textarea:focus-visible,
    .dc-lhl-chip:focus-visible,
    .dc-lhl-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-lhl-presets {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
    }

    .dc-lhl-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      min-height: 24px;
      padding: 0 8px;
      border-radius: 999px;
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-lhl-chip:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-lhl-error {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-danger);
      background: color-mix(in oklab, var(--dc-danger) 14%, var(--dc-bg-surface));
      font-size: 12px;
    }

    .dc-lhl-footer {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    .dc-lhl-btn {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      min-height: 28px;
      padding: 0 12px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      cursor: pointer;
    }

    .dc-lhl-btn:hover {
      background: var(--dc-bg-hover);
    }

    .dc-lhl-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-lhl-btn-primary:hover {
      background: var(--dc-accent);
      filter: brightness(1.06);
    }
  `,
})
export class LocalHistoryLabelDialogComponent {
  readonly open = input<boolean>(false);
  readonly filePath = input<string>('');
  readonly suggestedLabel = input<string>('');

  readonly labelCreated = output<LocalHistoryLabelEvent>();
  readonly closed = output<void>();

  private readonly instanceSeq = ++labelDialogSeq;
  readonly labelInputId = `dc-lhl-label-${this.instanceSeq}`;
  readonly notesInputId = `dc-lhl-notes-${this.instanceSeq}`;

  readonly quickPresets = QUICK_LABEL_PRESETS;
  readonly labelText = signal<string>('');
  readonly notesText = signal<string>('');
  readonly errorMessage = signal<string | null>(null);

  readonly fileName = computed<string>(() => {
    const clean = this.filePath().replace(/\\/g, '/').replace(/\/+$/, '');
    if (!clean) {
      return 'Workspace Milestone';
    }
    const idx = clean.lastIndexOf('/');
    return idx >= 0 ? clean.slice(idx + 1) : clean;
  });

  constructor() {
    effect(() => {
      if (this.open()) {
        this.labelText.set(this.suggestedLabel().trim());
        this.notesText.set('');
        this.errorMessage.set(null);
      }
    });
  }

  onLabelInput(event: Event): void {
    const el = event.target as HTMLInputElement;
    this.labelText.set(el.value);
    this.errorMessage.set(null);
  }

  onNotesInput(event: Event): void {
    const el = event.target as HTMLTextAreaElement;
    this.notesText.set(el.value);
  }

  applyPreset(preset: string): void {
    this.labelText.set(preset);
    this.errorMessage.set(null);
  }

  onSubmit(event: Event): void {
    event.preventDefault();
    this.submitLabel();
  }

  submitLabel(): void {
    const cleanLabel = this.labelText().trim();
    if (!cleanLabel) {
      this.errorMessage.set('Please enter a milestone label name.');
      return;
    }

    const cleanNotes = this.notesText().trim();
    this.labelCreated.emit({
      filePath: this.filePath(),
      label: cleanLabel,
      notes: cleanNotes.length > 0 ? cleanNotes : undefined,
      timestampMs: Date.now(),
    });
    this.close();
  }

  close(): void {
    this.closed.emit();
  }
}
