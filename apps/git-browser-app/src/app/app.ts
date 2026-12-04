import { Component, inject, signal } from '@angular/core';
import { GitBrowserComponent } from '@dev-commander/git-browser';
import { ThemeService } from '@dev-commander/ui-kit';
import { invoke } from '@tauri-apps/api/core';

interface GitBrowserCliContext {
  readonly repoPath: string;
}

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

@Component({
  selector: 'dc-root',
  imports: [GitBrowserComponent],
  template: `
    <div class="standalone-shell">
      <header class="standalone-topbar" role="banner">
        <div class="standalone-brand">
          <span class="standalone-badge" aria-hidden="true">GB</span>
          <span class="standalone-title">Git-Browser</span>
          <label class="repo-input-wrap">
            <span class="sr-only">Repository path</span>
            <input
              type="text"
              class="repo-input"
              aria-label="Repository path"
              [value]="repoDraft()"
              (input)="onRepoDraftInput($event)"
              (keydown.enter)="applyRepoPath()"
            />
          </label>
          <button type="button" class="ctrl-btn" (click)="applyRepoPath()">Open</button>
        </div>

        <div class="standalone-controls">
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
        <dc-git-browser [repoPath]="repoPath()" />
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
      flex: 1;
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

    .repo-input-wrap {
      flex: 1;
      max-width: 420px;
      min-width: 160px;
    }

    .repo-input {
      width: 100%;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      padding: 3px 8px;
      font-family: var(--dc-font-mono);
      font-size: 12px;
    }

    .standalone-controls {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    .ctrl-btn {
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

  readonly repoPath = signal<string>('/workspace/dev-commander');
  readonly repoDraft = signal<string>('/workspace/dev-commander');

  constructor() {
    void this.hydrateCliContext();
  }

  onThemeChange(event: Event): void {
    const target = event.target as HTMLSelectElement | null;
    if (target?.value) {
      this.themeService.setIdeTheme(target.value);
    }
  }

  onRepoDraftInput(event: Event): void {
    const target = event.target as HTMLInputElement | null;
    if (target) {
      this.repoDraft.set(target.value);
    }
  }

  applyRepoPath(): void {
    const trimmed = this.repoDraft().trim();
    if (trimmed) {
      this.repoPath.set(trimmed);
    }
  }

  private async hydrateCliContext(): Promise<void> {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      const ctx = await invoke<GitBrowserCliContext>('get_cli_launch_context');
      if (ctx.repoPath) {
        this.repoPath.set(ctx.repoPath);
        this.repoDraft.set(ctx.repoPath);
      }
    } catch {
      // Keep default sample repository in browser preview.
    }
  }
}
