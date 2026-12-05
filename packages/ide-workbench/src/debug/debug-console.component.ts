import { Component, inject, output, signal } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { DebugConsoleEntry, DebugLocationEvent } from './debug.models';
import { DebugService, formatDebugFileName } from './debug.service';

@Component({
  selector: 'dc-debug-console',
  imports: [DcIconComponent],
  host: {
    class: 'dc-debug-console-host',
  },
  template: `
    <div class="dc-console-subbar">
      <span class="dc-console-meta">{{ debug.consoleEntries().length }} message(s)</span>
      <button
        type="button"
        class="dc-chip-btn"
        [disabled]="debug.consoleEntries().length === 0"
        (click)="debug.clearConsole()"
      >
        Clear Console
      </button>
    </div>

    <div class="dc-console-log" role="log" aria-live="polite" aria-label="Debug console output">
      @if (debug.consoleEntries().length === 0) {
        <div class="dc-empty-state">Debug console output and logpoints appear here.</div>
      } @else {
        @for (entry of debug.consoleEntries(); track entry.id) {
          <div class="dc-console-line" [attr.data-kind]="entry.kind">
            <span class="dc-console-time">{{ entry.timestamp }}</span>
            <span class="dc-console-prefix">{{ consolePrefix(entry) }}</span>
            <span class="dc-console-text">{{ entry.text }}</span>
            @if (entry.varType; as vt) {
              <span class="dc-var-type">{{ vt }}</span>
            }
            @if (entry.source && entry.line) {
              <button
                type="button"
                class="dc-link-btn dc-console-src"
                (click)="emitLocation(entry.source, entry.line)"
              >
                {{ formatFile(entry.source) }}:{{ entry.line }}
              </button>
            }
          </div>
        }
      }
    </div>

    <form class="dc-repl-form" (submit)="submitRepl($event)">
      <span class="dc-repl-prompt" aria-hidden="true">&gt;</span>
      <label class="dc-sr-only" for="dc-repl-input">Evaluate expression in active frame</label>
      <input
        id="dc-repl-input"
        type="text"
        class="dc-repl-input"
        placeholder="Evaluate expression (e.g. user.name, subtotal * 0.1)..."
        [value]="replInput()"
        (input)="onReplInput($event)"
        (keydown)="onReplKeydown($event)"
      />
      <button type="submit" class="dc-mini-btn dc-mini-accent">
        <dc-icon name="send" [size]="11" />
        <span>Eval</span>
      </button>
    </form>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
      border: 0;
    }

    .dc-console-subbar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 5px 8px;
      background: var(--dc-bg-surface);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-console-meta {
      font-size: 11px;
      color: var(--dc-text-muted);
      margin-inline-end: auto;
    }

    .dc-chip-btn,
    .dc-mini-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      min-width: 24px;
      min-height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-chip-btn:disabled,
    .dc-mini-btn:disabled {
      opacity: 0.42;
      cursor: not-allowed;
    }

    .dc-mini-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-console-log {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      padding: 6px 8px;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      line-height: 1.5;
    }

    .dc-empty-state {
      padding: 18px 14px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-console-line {
      display: flex;
      align-items: baseline;
      gap: 6px;
      padding: 2px 4px;
      border-radius: var(--dc-radius-sm);
    }

    .dc-console-line[data-kind='error'],
    .dc-console-line[data-kind='stderr'] {
      color: var(--dc-danger);
      background: var(--ed-diff-removed);
    }

    .dc-console-line[data-kind='logpoint'] {
      color: var(--dc-accent);
      background: color-mix(in oklab, var(--dc-accent) 10%, transparent);
    }

    .dc-console-line[data-kind='input'] {
      color: var(--dc-text-muted);
    }

    .dc-console-line[data-kind='result'] {
      color: var(--dc-success);
    }

    .dc-console-time {
      font-size: 10px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-console-prefix {
      font-weight: 600;
      flex-shrink: 0;
    }

    .dc-console-text {
      flex: 1;
      min-width: 0;
      white-space: pre-wrap;
      word-break: break-word;
    }

    .dc-var-type {
      color: var(--syn-type);
      font-size: 10px;
      white-space: nowrap;
    }

    .dc-link-btn {
      display: inline-flex;
      align-items: center;
      border: none;
      background: transparent;
      color: var(--dc-accent);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      padding: 2px 3px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-console-src {
      margin-inline-start: auto;
    }

    .dc-repl-form {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 5px 8px;
      background: var(--dc-bg-surface);
      border-top: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-repl-prompt {
      font-family: var(--dc-font-mono);
      font-weight: 700;
      color: var(--dc-accent);
    }

    .dc-repl-input {
      flex: 1;
      min-width: 0;
      min-height: 24px;
      padding: 2px 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    button:focus-visible,
    input:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 1px;
    }
  `,
})
export class DebugConsoleComponent {
  readonly debug = inject(DebugService);
  readonly openLocation = output<DebugLocationEvent>();

  readonly replInput = signal<string>('');
  readonly replHistory = signal<readonly string[]>([]);
  readonly replHistoryIndex = signal<number>(-1);

  consolePrefix(entry: DebugConsoleEntry): string {
    switch (entry.kind) {
      case 'input':
        return '>';
      case 'result':
        return '<';
      case 'error':
      case 'stderr':
        return '!';
      case 'logpoint':
        return 'L';
      default:
        return '*';
    }
  }

  onReplInput(event: Event): void {
    this.replInput.set((event.target as HTMLInputElement).value);
  }

  onReplKeydown(event: KeyboardEvent): void {
    const history = this.replHistory();
    if (history.length === 0) {
      return;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      const idx = this.replHistoryIndex();
      const next = idx < 0 ? history.length - 1 : Math.max(0, idx - 1);
      this.replHistoryIndex.set(next);
      this.replInput.set(history[next] ?? '');
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      const idx = this.replHistoryIndex();
      if (idx < 0) {
        return;
      }
      if (idx >= history.length - 1) {
        this.replHistoryIndex.set(-1);
        this.replInput.set('');
      } else {
        const next = idx + 1;
        this.replHistoryIndex.set(next);
        this.replInput.set(history[next] ?? '');
      }
    }
  }

  async submitRepl(event: Event): Promise<void> {
    event.preventDefault();
    const expr = this.replInput().trim();
    if (!expr) {
      return;
    }
    this.replHistory.update((prev) => [...prev.slice(-49), expr]);
    this.replHistoryIndex.set(-1);
    this.replInput.set('');
    await this.debug.evaluateRepl(expr);
  }

  formatFile(filePath: string): string {
    return formatDebugFileName(filePath);
  }

  emitLocation(filePath: string, line: number): void {
    this.openLocation.emit({ filePath, line, column: 1 });
  }
}
