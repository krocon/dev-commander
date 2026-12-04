import { Component, inject, signal } from '@angular/core';
import { CompareViewMode, FileCompareComponent } from '@dev-commander/file-compare';
import { ThemeService } from '@dev-commander/ui-kit';
import { invoke } from '@tauri-apps/api/core';

interface FileCompareCliContext {
  readonly mode: CompareViewMode;
  readonly leftPath: string | null;
  readonly rightPath: string | null;
  readonly basePath: string | null;
  readonly outputPath: string | null;
  readonly leftContent: string | null;
  readonly rightContent: string | null;
  readonly baseContent: string | null;
}

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

@Component({
  selector: 'dc-root',
  imports: [FileCompareComponent],
  template: `
    <div class="standalone-shell">
      <header class="standalone-topbar" role="banner">
        <div class="standalone-brand">
          <span class="standalone-badge" aria-hidden="true">FC</span>
          <span class="standalone-title">File-Compare</span>
          @if (outputPath()) {
            <span class="output-chip" [title]="outputPath() ?? ''">
              Merge Output: {{ outputPath() }}
            </span>
          }
          @if (saveStatus()) {
            <span class="status-chip" role="status">{{ saveStatus() }}</span>
          }
        </div>

        <div class="standalone-controls">
          @if (outputPath() && latestMergedOutput() !== null) {
            <button type="button" class="primary-btn" (click)="writeMergeOutput()">
              Save Merged Output
            </button>
          }
          <button
            type="button"
            class="ctrl-btn"
            [class.active]="themeService.compactMode()"
            (click)="themeService.setCompactMode(!themeService.compactMode())"
          >
            Compact
          </button>
          <label class="theme-picker-label">
            <span class="sr-only">Select UI Theme</span>
            <select
              class="theme-select"
              aria-label="Select UI Theme"
              [value]="themeService.ideThemeId()"
              (change)="onThemeChange($event)"
            >
              @for (item of themeService.themes(); track item.id) {
                <option [value]="item.id">{{ item.name }} ({{ item.mode }})</option>
              }
            </select>
          </label>
        </div>
      </header>

      <main class="standalone-main">
        <dc-file-compare
          [(mode)]="mode"
          [leftLabel]="leftLabel()"
          [rightLabel]="rightLabel()"
          [baseLabel]="baseLabel()"
          [(leftContent)]="leftContent"
          [(rightContent)]="rightContent"
          [(baseContent)]="baseContent"
          [(mergeLeftContent)]="mergeLeftContent"
          [(mergeRightContent)]="mergeRightContent"
          [(leftDir)]="leftDir"
          [(rightDir)]="rightDir"
          (mergedOutput)="onMergedOutput($event)"
        />
      </main>
    </div>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
    }

    .standalone-shell {
      display: flex;
      flex-direction: column;
      height: 100%;
      width: 100%;
      background: var(--dc-bg-canvas);
      color: var(--dc-text);
    }

    .standalone-topbar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      height: 38px;
      padding: 0 12px;
      background: var(--dc-bg-toolbar);
      border-bottom: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .standalone-brand {
      display: flex;
      align-items: center;
      gap: 10px;
      min-width: 0;
    }

    .standalone-badge {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 22px;
      height: 22px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-size: 11px;
      font-weight: 700;
      flex-shrink: 0;
    }

    .standalone-title {
      font-weight: 600;
      white-space: nowrap;
    }

    .output-chip,
    .status-chip {
      font-size: 11px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
      max-width: 320px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .status-chip {
      color: var(--dc-success);
      border-color: var(--dc-success);
    }

    .standalone-controls {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    .ctrl-btn,
    .primary-btn {
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      padding: 3px 9px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      font-size: 12px;
      line-height: 1.3;
    }

    .ctrl-btn:hover {
      background: var(--dc-bg-hover);
    }

    .ctrl-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .primary-btn {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .theme-select {
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      padding: 3px 8px;
      font-size: 12px;
    }

    .standalone-main {
      flex: 1;
      min-height: 0;
      overflow: hidden;
      display: flex;
      flex-direction: column;
    }

    .sr-only {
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
  `,
})
export class App {
  readonly themeService = inject(ThemeService);

  readonly mode = signal<CompareViewMode>('sideBySide');
  readonly leftLabel = signal<string>('Left (Original)');
  readonly rightLabel = signal<string>('Right (Modified)');
  readonly baseLabel = signal<string>('Base (Ancestor)');

  readonly leftContent = signal<string>(
    'export const mode = "myers";\nexport const ignoreWhitespace = false;\n',
  );
  readonly rightContent = signal<string>(
    'export const mode = "histogram";\nexport const ignoreWhitespace = true;\n',
  );
  readonly baseContent = signal<string>(
    'export const mode = "myers";\nexport const ignoreWhitespace = false;\n',
  );
  readonly mergeLeftContent = signal<string>(
    'export const mode = "patience";\nexport const ignoreWhitespace = false;\n',
  );
  readonly mergeRightContent = signal<string>(
    'export const mode = "myers";\nexport const ignoreWhitespace = true;\n',
  );
  readonly leftDir = signal<string>('/workspace/main');
  readonly rightDir = signal<string>('/workspace/feature');

  readonly outputPath = signal<string | null>(null);
  readonly latestMergedOutput = signal<string | null>(null);
  readonly saveStatus = signal<string | null>(null);

  constructor() {
    void this.hydrateCliContext();
  }

  onThemeChange(event: Event): void {
    const target = event.target as HTMLSelectElement | null;
    if (target?.value) {
      this.themeService.setIdeTheme(target.value);
    }
  }

  onMergedOutput(content: string): void {
    this.latestMergedOutput.set(content);
    if (this.outputPath()) {
      void this.writeMergeOutput();
    }
  }

  async writeMergeOutput(): Promise<void> {
    const target = this.outputPath();
    const content = this.latestMergedOutput();
    if (!target || content === null) {
      return;
    }
    if (!isTauriRuntime()) {
      this.saveStatus.set('Merged output prepared (browser preview)');
      return;
    }
    try {
      await invoke<void>('save_merge_output', { outputPath: target, content });
      this.saveStatus.set('Saved to output file');
    } catch {
      this.saveStatus.set('Failed to write merge output');
    }
  }

  private async hydrateCliContext(): Promise<void> {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      const ctx = await invoke<FileCompareCliContext>('get_cli_launch_context');
      this.mode.set(ctx.mode);
      if (ctx.leftPath) {
        this.leftLabel.set(ctx.leftPath);
        if (ctx.mode === 'folder') {
          this.leftDir.set(ctx.leftPath);
        }
      }
      if (ctx.rightPath) {
        this.rightLabel.set(ctx.rightPath);
        if (ctx.mode === 'folder') {
          this.rightDir.set(ctx.rightPath);
        }
      }
      if (ctx.basePath) {
        this.baseLabel.set(ctx.basePath);
      }
      if (ctx.outputPath) {
        this.outputPath.set(ctx.outputPath);
      }
      if (ctx.leftContent !== null) {
        this.leftContent.set(ctx.leftContent);
        this.mergeLeftContent.set(ctx.leftContent);
      }
      if (ctx.rightContent !== null) {
        this.rightContent.set(ctx.rightContent);
        this.mergeRightContent.set(ctx.rightContent);
      }
      if (ctx.baseContent !== null) {
        this.baseContent.set(ctx.baseContent);
      }
    } catch {
      // Keep default sample comparison in standalone preview.
    }
  }
}
