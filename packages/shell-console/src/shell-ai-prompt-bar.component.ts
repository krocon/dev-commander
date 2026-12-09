import { Component, ElementRef, computed, input, output, signal, viewChild } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  TerminalAiCommandGenerator,
  TerminalAiSuggestion,
  TerminalCommandRisk,
  TerminalErrorFixExplainer,
  TerminalErrorFixSuggestion,
  classifyTerminalCommandRisk,
  synthesizeTerminalCommand,
} from './shell-ai-agent';

@Component({
  selector: 'dc-shell-ai-prompt-bar',
  imports: [DcIconComponent],
  template: `
    <div class="sai-bar" role="region" aria-label="Inline Terminal AI Agent">
      <div class="sai-row">
        <span class="sai-brand">
          <dc-icon name="bot" [size]="14" tone="accent" />
          <span>Terminal AI</span>
        </span>
        <input
          #goalInput
          type="text"
          class="sai-input"
          placeholder="Describe goal (e.g. find files > 10MB, soft reset last commit)..."
          aria-label="Natural language terminal goal"
          [value]="goal()"
          (input)="onGoalInput($event)"
          (keydown.enter)="generateCommand()"
          (keydown.escape)="closed.emit()"
        />
        <button
          type="submit"
          class="sai-btn sai-btn-primary"
          data-testid="shell-ai-generate-btn"
          [disabled]="!aiAvailable() || !goal().trim() || generating()"
          [title]="aiAvailable() ? 'Generate shell command with AI' : aiDisabledHint()"
          (click)="generateCommand()"
        >
          <dc-icon name="sparkles" [size]="12" />
          <span>{{ generating() ? 'Thinking...' : 'Generate' }}</span>
        </button>
        <button
          type="button"
          class="sai-icon-btn"
          aria-label="Close Terminal AI bar"
          title="Close (Esc)"
          (click)="closed.emit()"
        >
          <dc-icon name="close" [size]="12" />
        </button>
      </div>

      @if (!aiAvailable()) {
        <div class="sai-error" role="status" data-testid="shell-ai-disabled-hint">
          {{ aiDisabledHint() }}
        </div>
      }
      @if (errorMessage(); as err) {
        <div class="sai-error" role="alert" data-testid="shell-ai-error">{{ err }}</div>
      }
      @if (errorFix(); as fix) {
        <div class="sai-preview" data-testid="shell-ai-fix-result">
          <div class="sai-meta-row">
            <strong>{{ fix.explanation }}</strong>
            @if (fix.rootCause) {
              <span>Root cause: {{ fix.rootCause }}</span>
            }
          </div>
        </div>
      }

      @if (suggestion(); as current) {
        <div class="sai-preview">
          <div class="sai-cmd-row">
            <span class="sai-risk" [attr.data-risk]="effectiveRisk()">
              @if (effectiveRisk() === 'destructive') {
                <dc-icon name="shield-alert" [size]="12" tone="danger" />
                <span>Destructive</span>
              } @else if (effectiveRisk() === 'modifiesFiles') {
                <dc-icon name="warning" [size]="12" tone="warning" />
                <span>Modifies Files</span>
              } @else {
                <dc-icon name="check-circle" [size]="12" tone="success" />
                <span>Read-Only</span>
              }
            </span>

            <input
              type="text"
              class="sai-cmd-input"
              aria-label="Generated shell command"
              [value]="commandDraft()"
              (input)="onCommandDraftInput($event)"
              (keydown.escape)="closed.emit()"
            />

            <button
              type="button"
              class="sai-btn"
              title="Insert command into terminal prompt without running"
              [disabled]="!commandDraft().trim()"
              (click)="onInsertOnly()"
            >
              <span>Insert Only</span>
            </button>

            <button
              type="button"
              class="sai-btn"
              [class.sai-btn-danger]="effectiveRisk() === 'destructive'"
              [class.sai-btn-primary]="effectiveRisk() !== 'destructive'"
              [disabled]="!canRun()"
              (click)="onRun()"
            >
              <dc-icon name="play" [size]="11" />
              <span>{{ effectiveRisk() === 'destructive' ? 'Run (Confirmed)' : 'Run' }}</span>
            </button>
          </div>

          <div class="sai-meta-row">
            <span class="sai-explain">{{ current.explanation }} ({{ current.shell }})</span>
            @if (effectiveRisk() === 'destructive') {
              <label class="sai-confirm-label">
                <input
                  type="checkbox"
                  [checked]="destructiveConfirmed()"
                  (change)="onConfirmChange($event)"
                />
                <span>Confirm destructive command before running</span>
              </label>
            }
          </div>
        </div>
      }
    </div>
  `,
  styles: `
    .sai-bar {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border);
      color: var(--dc-text);
      flex-shrink: 0;
    }

    .sai-row,
    .sai-cmd-row,
    .sai-meta-row {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .sai-brand {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      font-size: 12px;
      font-weight: 600;
      color: var(--dc-text);
      white-space: nowrap;
    }

    .sai-input,
    .sai-cmd-input {
      flex: 1 1 220px;
      min-width: 140px;
      height: 25px;
      padding: 0 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
    }

    .sai-cmd-input {
      font-family: var(--dc-font-mono);
    }

    .sai-input:focus-visible,
    .sai-cmd-input:focus-visible,
    .sai-btn:focus-visible,
    .sai-icon-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .sai-preview {
      display: flex;
      flex-direction: column;
      gap: 5px;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
    }

    .sai-risk {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 2px 7px;
      border-radius: 999px;
      font-size: 11px;
      font-weight: 600;
      border: 1px solid var(--dc-border-subtle);
      white-space: nowrap;
    }

    .sai-risk[data-risk='readOnly'] {
      color: var(--dc-success);
      border-color: var(--dc-success);
      background: color-mix(in srgb, var(--dc-success) 12%, transparent);
    }

    .sai-risk[data-risk='modifiesFiles'] {
      color: var(--dc-warning);
      border-color: var(--dc-warning);
      background: color-mix(in srgb, var(--dc-warning) 14%, transparent);
    }

    .sai-risk[data-risk='destructive'] {
      color: var(--dc-danger);
      border-color: var(--dc-danger);
      background: color-mix(in srgb, var(--dc-danger) 14%, transparent);
    }

    .sai-btn,
    .sai-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      height: 24px;
      padding: 0 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
    }

    .sai-icon-btn {
      width: 24px;
      padding: 0;
      border-color: transparent;
      background: transparent;
    }

    .sai-btn:hover:not(:disabled),
    .sai-icon-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .sai-btn-primary {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .sai-btn-danger {
      background: color-mix(in srgb, var(--dc-danger) 16%, var(--dc-bg-surface));
      border-color: var(--dc-danger);
      color: var(--dc-danger);
      font-weight: 600;
    }

    .sai-btn:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .sai-meta-row {
      justify-content: space-between;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .sai-confirm-label {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      color: var(--dc-danger);
      font-weight: 600;
      cursor: pointer;
    }

    .sai-error {
      padding: 5px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-danger);
      color: var(--dc-danger);
      font-size: 11px;
    }
  `,
})
export class ShellAiPromptBarComponent {
  readonly shellId = input<string>('zsh');
  readonly cwd = input<string>('/workspace');
  readonly aiAvailable = input<boolean>(true);
  readonly isDesktop = input<boolean>(false);
  readonly aiDisabledHint = input<string>('Configure an AI provider in Settings');
  readonly generator = input<TerminalAiCommandGenerator | null>(null);
  readonly errorFixExplainer = input<TerminalErrorFixExplainer | null>(null);

  readonly runCommand = output<string>();
  readonly insertCommand = output<string>();
  readonly closed = output<void>();

  private readonly goalInput = viewChild<ElementRef<HTMLInputElement>>('goalInput');

  readonly goal = signal<string>('');
  readonly generating = signal<boolean>(false);
  readonly suggestion = signal<TerminalAiSuggestion | null>(null);
  readonly errorFix = signal<TerminalErrorFixSuggestion | null>(null);
  readonly errorMessage = signal<string | null>(null);
  readonly commandDraft = signal<string>('');
  readonly destructiveConfirmed = signal<boolean>(false);

  readonly effectiveRisk = computed<TerminalCommandRisk>(() =>
    classifyTerminalCommandRisk(this.commandDraft()),
  );

  readonly canRun = computed<boolean>(() => {
    if (!this.commandDraft().trim()) {
      return false;
    }
    if (this.effectiveRisk() === 'destructive') {
      return this.destructiveConfirmed();
    }
    return true;
  });

  focusGoalInput(): void {
    this.goalInput()?.nativeElement.focus();
  }

  onGoalInput(event: Event): void {
    this.goal.set((event.target as HTMLInputElement).value);
  }

  onCommandDraftInput(event: Event): void {
    this.commandDraft.set((event.target as HTMLInputElement).value);
    this.destructiveConfirmed.set(false);
  }

  onConfirmChange(event: Event): void {
    this.destructiveConfirmed.set((event.target as HTMLInputElement).checked);
  }

  async generateCommand(): Promise<void> {
    const trimmed = this.goal().trim();
    if (!trimmed) {
      return;
    }
    this.errorMessage.set(null);
    this.errorFix.set(null);
    if (!this.aiAvailable()) {
      this.errorMessage.set(this.aiDisabledHint());
      return;
    }
    const customGen = this.generator();
    if (this.isDesktop() && !customGen) {
      this.errorMessage.set(this.aiDisabledHint());
      return;
    }
    this.generating.set(true);
    this.destructiveConfirmed.set(false);
    try {
      const result = customGen
        ? await customGen(trimmed, this.shellId(), this.cwd())
        : synthesizeTerminalCommand(trimmed, this.shellId(), this.cwd());
      this.suggestion.set(result);
      this.commandDraft.set(result.command);
    } catch (err) {
      this.errorMessage.set(
        err instanceof Error ? err.message : 'Failed to generate terminal command via AI.',
      );
    } finally {
      this.generating.set(false);
    }
  }

  async explainSelectedOutput(
    selectedOutput: string,
    lastCommand?: string | null,
    exitCode?: number | null,
  ): Promise<void> {
    this.errorMessage.set(null);
    this.errorFix.set(null);
    this.suggestion.set(null);
    this.commandDraft.set('');
    this.destructiveConfirmed.set(false);
    if (!this.aiAvailable()) {
      this.errorMessage.set(this.aiDisabledHint());
      return;
    }
    const explainer = this.errorFixExplainer();
    if (!explainer) {
      this.errorMessage.set(this.aiDisabledHint());
      return;
    }
    this.generating.set(true);
    try {
      const res = await explainer({
        selectedOutput,
        lastCommand: lastCommand ?? null,
        exitCode: exitCode ?? null,
        shell: this.shellId(),
        cwd: this.cwd(),
      });
      this.errorFix.set(res);
      if (res.suggestedCommand && res.suggestedCommand.trim().length > 0) {
        this.suggestion.set({
          command: res.suggestedCommand,
          explanation: res.explanation,
          risk: res.risk,
          shell: res.shell,
        });
        this.commandDraft.set(res.suggestedCommand);
      }
    } catch (err) {
      this.errorMessage.set(
        err instanceof Error ? err.message : 'Failed to explain terminal output via AI.',
      );
    } finally {
      this.generating.set(false);
    }
  }

  onInsertOnly(): void {
    const cmd = this.commandDraft().trim();
    if (!cmd) {
      return;
    }
    this.insertCommand.emit(cmd);
  }

  onRun(): void {
    if (!this.canRun()) {
      return;
    }
    const cmd = this.commandDraft().trim();
    if (!cmd) {
      return;
    }
    this.runCommand.emit(cmd);
  }
}
