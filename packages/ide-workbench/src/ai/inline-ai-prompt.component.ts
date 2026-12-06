import {
  DOCUMENT,
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  model,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { CompareViewMode, FileCompareComponent } from '@dev-commander/file-compare';
import { InlineAiAcceptEvent, InlineCodeProposal } from './ai.models';
import { AiAssistantService } from './ai.service';

const INLINE_PRESETS: readonly string[] = [
  'Add error handling',
  'Refactor for readability',
  'Add doc comments',
  'Add unit test helper',
];

@Component({
  selector: 'dc-inline-ai-prompt',
  imports: [FileCompareComponent],
  host: {
    class: 'dc-inline-ai-host',
    '(window:keydown.escape)': 'onWindowEscape($event)',
  },
  template: `
    @if (visible()) {
      <div class="dc-inline-ai-overlay" (pointerdown)="onBackdropPointerDown($event)">
        <section
          class="dc-inline-ai-card"
          role="dialog"
          aria-modal="true"
          aria-label="Generate Code with AI"
        >
          <header class="dc-inline-ai-header">
            <div class="dc-inline-ai-title-group">
              <span class="dc-inline-ai-badge">AI</span>
              <strong class="dc-inline-ai-title">Generate Code with AI...</strong>
              <kbd class="dc-inline-ai-kbd">Cmd+#</kbd>
              <span class="dc-inline-ai-meta"> {{ filePath() }} - {{ ai.activeModel() }} </span>
            </div>

            <button
              type="button"
              class="dc-inline-ai-btn"
              aria-label="Close inline AI prompt"
              (click)="reject()"
            >
              Close
            </button>
          </header>

          <form class="dc-inline-ai-form" (submit)="submitPrompt($event)">
            <label class="dc-sr-only" for="dc-inline-ai-input">Inline AI instruction</label>
            <input
              #promptInput
              id="dc-inline-ai-input"
              type="text"
              class="dc-inline-ai-input"
              placeholder="Describe the change to generate over the selected code..."
              [value]="promptText()"
              (input)="onPromptInput($event)"
            />
            <button
              type="submit"
              class="dc-inline-ai-btn primary"
              [disabled]="generating() || promptText().trim().length === 0"
            >
              {{ generating() ? 'Generating...' : proposal() ? 'Regenerate' : 'Generate Diff' }}
            </button>
          </form>

          <div class="dc-inline-ai-presets" role="group" aria-label="Quick inline instructions">
            @for (preset of presets; track preset) {
              <button
                type="button"
                class="dc-inline-ai-preset"
                [disabled]="generating()"
                (click)="applyPreset(preset)"
              >
                {{ preset }}
              </button>
            }
          </div>

          @if (errorMessage(); as err) {
            <div class="dc-inline-ai-error" role="alert">{{ err }}</div>
          }

          @if (proposal(); as currentProposal) {
            <div class="dc-inline-ai-preview-bar">
              <span class="dc-inline-ai-summary">{{ currentProposal.summary }}</span>
              <div class="dc-inline-ai-mode-group" role="group" aria-label="Diff preview mode">
                <button
                  type="button"
                  class="dc-inline-ai-btn"
                  [class.active]="diffMode() === 'sideBySide'"
                  (click)="setDiffMode('sideBySide')"
                >
                  Side-by-Side
                </button>
                <button
                  type="button"
                  class="dc-inline-ai-btn"
                  [class.active]="diffMode() === 'unified'"
                  (click)="setDiffMode('unified')"
                >
                  Unified
                </button>
              </div>
            </div>

            <div class="dc-inline-ai-diff-wrap">
              <dc-file-compare
                [mode]="diffMode()"
                [leftLabel]="originalLabel()"
                [rightLabel]="proposedLabel()"
                [leftContent]="currentProposal.originalCode"
                [rightContent]="currentProposal.proposedCode"
              />
            </div>

            <form class="dc-inline-ai-refine-row" (submit)="submitRefine($event)">
              <label class="dc-sr-only" for="dc-inline-ai-refine">Refine proposed code</label>
              <input
                id="dc-inline-ai-refine"
                type="text"
                class="dc-inline-ai-input"
                placeholder="Refine this diff (e.g. keep function signature unchanged)..."
                [value]="refineText()"
                (input)="onRefineInput($event)"
              />
              <button
                type="submit"
                class="dc-inline-ai-btn"
                [disabled]="generating() || refineText().trim().length === 0"
              >
                Refine
              </button>
            </form>

            <footer class="dc-inline-ai-footer">
              <span class="dc-inline-ai-undo-hint">
                Accept applies this diff in a single atomic Undo step.
              </span>
              <div class="dc-inline-ai-footer-actions">
                <button type="button" class="dc-inline-ai-btn" (click)="reject()">Reject</button>
                <button
                  type="button"
                  class="dc-inline-ai-btn primary"
                  [disabled]="generating()"
                  (click)="accept()"
                >
                  Accept
                </button>
              </div>
            </footer>
          }
        </section>
      </div>
    }
  `,
  styles: `
    :host {
      display: contents;
    }

    .dc-inline-ai-overlay {
      position: fixed;
      inset: 0;
      z-index: 1200;
      display: flex;
      align-items: flex-start;
      justify-content: center;
      padding: min(12vh, 96px) 16px 16px;
      background: color-mix(in srgb, var(--dc-bg-canvas) 36%, transparent);
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip: rect(0, 0, 0, 0);
      white-space: nowrap;
      border: 0;
    }

    .dc-inline-ai-card {
      display: flex;
      flex-direction: column;
      gap: 8px;
      width: min(680px, calc(100vw - 32px));
      max-height: calc(100dvh - 120px);
      overflow-y: auto;
      overscroll-behavior: contain;
      padding: 10px 12px;
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      box-shadow: var(--dc-shadow-popover);
    }

    .dc-inline-ai-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-inline-ai-title-group {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
      flex-wrap: wrap;
    }

    .dc-inline-ai-badge {
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-size: 10px;
      font-weight: 700;
    }

    .dc-inline-ai-title {
      font-weight: 600;
    }

    .dc-inline-ai-kbd {
      padding: 1px 5px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-header);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-inline-ai-meta,
    .dc-inline-ai-summary,
    .dc-inline-ai-undo-hint {
      color: var(--dc-text-muted);
      font-size: 11px;
    }

    .dc-inline-ai-form,
    .dc-inline-ai-refine-row {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-inline-ai-input {
      flex: 1 1 auto;
      height: 28px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-ui);
      font-size: 12px;
      min-width: 0;
    }

    .dc-inline-ai-presets {
      display: flex;
      flex-wrap: wrap;
      gap: 5px;
    }

    .dc-inline-ai-preset,
    .dc-inline-ai-btn {
      height: 24px;
      padding: 0 9px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-header);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-inline-ai-btn.primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-inline-ai-btn.active {
      border-color: var(--dc-accent);
      color: var(--dc-accent);
    }

    .dc-inline-ai-error {
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-danger);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-danger);
      font-size: 11px;
    }

    .dc-inline-ai-preview-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-inline-ai-mode-group,
    .dc-inline-ai-footer-actions {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-inline-ai-diff-wrap {
      height: 240px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      overflow: hidden;
    }

    .dc-inline-ai-footer {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding-top: 4px;
      border-top: 1px solid var(--dc-border-subtle);
      flex-wrap: wrap;
    }
  `,
})
export class InlineAiPromptComponent {
  protected readonly ai = inject(AiAssistantService);
  private readonly document = inject(DOCUMENT);
  private readonly promptInputRef = viewChild<ElementRef<HTMLInputElement>>('promptInput');
  private previouslyFocused: HTMLElement | null = null;
  private wasVisible = false;

  readonly filePath = input<string>('src/app.ts');
  readonly language = input<string>('typescript');
  readonly originalCode = input<string>('');
  readonly visible = model<boolean>(true);

  readonly accepted = output<InlineAiAcceptEvent>();
  readonly rejected = output<void>();

  protected readonly presets = INLINE_PRESETS;
  protected readonly promptText = signal<string>('');
  protected readonly refineText = signal<string>('');
  protected readonly generating = signal<boolean>(false);
  protected readonly proposal = signal<InlineCodeProposal | null>(null);
  protected readonly diffMode = signal<CompareViewMode>('sideBySide');
  protected readonly errorMessage = signal<string | null>(null);

  protected readonly originalLabel = computed(() => `Original (${this.filePath()})`);
  protected readonly proposedLabel = computed(() => {
    const current = this.proposal();
    return current ? `AI Proposal (${current.model})` : `AI Proposal (${this.ai.activeModel()})`;
  });

  constructor() {
    effect(() => {
      const isVisible = this.visible();
      const inputEl = this.promptInputRef()?.nativeElement ?? null;
      if (isVisible && !this.wasVisible) {
        this.wasVisible = true;
        const active = this.document.activeElement;
        this.previouslyFocused = active instanceof HTMLElement ? active : null;
      }
      if (isVisible && inputEl) {
        queueMicrotask(() => {
          if (this.visible() && inputEl.isConnected) {
            inputEl.focus();
          }
        });
      } else if (!isVisible && this.wasVisible) {
        this.wasVisible = false;
        this.restoreFocus();
      }
    });
  }

  protected onWindowEscape(event: Event): void {
    if (!this.visible()) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    this.reject();
  }

  protected onBackdropPointerDown(event: PointerEvent): void {
    if (event.target === event.currentTarget) {
      this.reject();
    }
  }

  private restoreFocus(): void {
    const target = this.previouslyFocused;
    this.previouslyFocused = null;
    if (target && target.isConnected && typeof target.focus === 'function') {
      queueMicrotask(() => {
        if (target.isConnected) {
          target.focus();
        }
      });
    }
  }

  protected onPromptInput(event: Event): void {
    this.promptText.set((event.target as HTMLInputElement).value);
  }

  protected onRefineInput(event: Event): void {
    this.refineText.set((event.target as HTMLInputElement).value);
  }

  protected setDiffMode(mode: CompareViewMode): void {
    this.diffMode.set(mode);
  }

  protected applyPreset(preset: string): void {
    this.promptText.set(preset);
    void this.runGeneration(preset);
  }

  protected submitPrompt(event: Event): void {
    event.preventDefault();
    const prompt = this.promptText().trim();
    if (!prompt) {
      return;
    }
    void this.runGeneration(prompt);
  }

  protected submitRefine(event: Event): void {
    event.preventDefault();
    const refine = this.refineText().trim();
    const current = this.proposal();
    if (!refine || !current) {
      return;
    }
    this.refineText.set('');
    void this.runGeneration(refine, current.proposedCode);
  }

  protected accept(): void {
    const current = this.proposal();
    if (!current) {
      return;
    }
    const prompt = this.promptText().trim() || 'Inline AI Edit';
    this.accepted.emit({
      filePath: this.filePath(),
      originalCode: current.originalCode,
      acceptedCode: current.proposedCode,
      prompt,
      atomicUndoLabel: `AI Edit: ${prompt.slice(0, 48)}`,
    });
    this.proposal.set(null);
    this.visible.set(false);
  }

  protected reject(): void {
    this.proposal.set(null);
    this.errorMessage.set(null);
    this.visible.set(false);
    this.rejected.emit();
  }

  private async runGeneration(prompt: string, previousProposal?: string): Promise<void> {
    this.generating.set(true);
    this.errorMessage.set(null);
    try {
      const result = await this.ai.generateInlineCode(
        this.filePath(),
        this.language(),
        this.originalCode(),
        prompt,
        previousProposal,
      );
      this.proposal.set(result);
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.generating.set(false);
    }
  }
}
