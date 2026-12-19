import { Component, DestroyRef, effect, inject, signal } from '@angular/core';
import {
  CloneCompletion,
  CloneRepositoryDialogComponent,
  GitBrowserComponent,
} from '@dev-commander/git-browser';
import { StandaloneDesktopBridge } from '@dev-commander/tauri-adapters/standalone';
import { I18nService, ThemeService } from '@dev-commander/ui-kit';
import { GitBrowserDesktopApi } from './git-browser-desktop.api';

interface GitBrowserCliContext {
  readonly repoPath: string;
}

@Component({
  selector: 'dc-root',
  imports: [CloneRepositoryDialogComponent, GitBrowserComponent],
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
          <button type="button" class="ctrl-btn" (click)="browseRepository()">Browse...</button>
          <button
            type="button"
            class="ctrl-btn"
            data-testid="git-browser-clone-btn"
            (click)="cloneOpen.set(true)"
          >
            {{ i18n.t('welcome.cloneRepo') }}
          </button>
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
        @if (!cliReady()) {
          <div class="loading-shell" role="status">Loading repository...</div>
        } @else if (!repoPath()) {
          <div class="loading-shell" role="status">No repository open.</div>
        } @else {
          <dc-git-browser [repoPath]="repoPath()" />
        }
      </main>
      @if (cloneOpen()) {
        @defer (when cloneOpen()) {
          <dc-clone-repository-dialog
            [open]="true"
            [hasOpenProject]="false"
            (cloned)="onCloned($event)"
            (closed)="cloneOpen.set(false)"
            (openExternalUrl)="onOpenExternalUrl($event)"
          />
        }
      }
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

    .loading-shell {
      display: flex;
      align-items: center;
      justify-content: center;
      flex: 1;
      color: var(--dc-text-muted);
      font-size: 13px;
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
  readonly i18n = inject(I18nService);
  readonly cloneOpen = signal(false);
  private readonly destroyRef = inject(DestroyRef);
  private readonly desktopApi = inject(GitBrowserDesktopApi);
  private readonly bridge = new StandaloneDesktopBridge();

  readonly cliReady = signal<boolean>(!this.bridge.isDesktop);
  readonly repoPath = signal<string>('/workspace/dev-commander');
  readonly repoDraft = signal<string>('/workspace/dev-commander');

  constructor() {
    effect(() => {
      if (!this.cliReady()) {
        return;
      }
      const active = this.repoPath().trim();
      const repoName = active.split(/[\\/]/).filter(Boolean).pop() ?? 'Git-Browser';
      void this.bridge.setWindowTitle(`${repoName} - Git-Browser - Dev Commander`);
      void this.desktopApi.setActiveWorkspaceRoot(active || null).catch(() => undefined);
    });

    void this.hydrateCliContext();
    void this.registerDesktopListeners();
  }

  onThemeChange(event: Event): void {
    const target = event.target as HTMLSelectElement | null;
    if (target?.value) {
      this.themeService.setIdeTheme(target.value, { linkEditor: true });
    }
  }

  /** The cloned repository replaces the shown one (the standalone app has no workspace). */
  onCloned(event: CloneCompletion): void {
    this.cloneOpen.set(false);
    this.repoDraft.set(event.path);
    this.repoPath.set(event.path);
  }

  /** Opens validated external URLs (such as hosting token pages) in the system browser. */
  onOpenExternalUrl(url: string): void {
    void this.desktopApi.openExternalUrl(url).catch(() => undefined);
  }

  onRepoDraftInput(event: Event): void {
    const target = event.target as HTMLInputElement | null;
    if (target) {
      this.repoDraft.set(target.value);
    }
  }

  applyRepoPath(): void {
    const trimmed = this.repoDraft().trim();
    this.repoPath.set(trimmed);
  }

  async browseRepository(): Promise<void> {
    const folder = await this.bridge.pickFolder('Open Git Repository');
    if (folder) {
      this.repoDraft.set(folder);
      this.repoPath.set(folder);
    }
  }

  private async registerDesktopListeners(): Promise<void> {
    const unlistenMenu = await this.bridge.listenMenuAction((actionId) => {
      if (actionId === 'file.open') void this.browseRepository();
      else if (actionId === 'view.toggleCompact') {
        this.themeService.setCompactMode(!this.themeService.compactMode());
      }
    });
    const unlistenDrop = await this.bridge.listenDragDrop((payload) => {
      if (payload.type === 'drop' && payload.paths[0]) {
        this.repoDraft.set(payload.paths[0]);
        this.repoPath.set(payload.paths[0]);
      }
    });
    this.destroyRef.onDestroy(() => {
      unlistenMenu();
      unlistenDrop();
    });
  }

  private async hydrateCliContext(): Promise<void> {
    if (!this.bridge.isDesktop) {
      this.cliReady.set(true);
      return;
    }
    try {
      const ctx = await this.bridge.getCliLaunchContext<GitBrowserCliContext>();
      const next = ctx?.repoPath?.trim() ?? '';
      this.repoPath.set(next);
      this.repoDraft.set(next);
    } catch {
      // Keep default repository path if CLI context is unavailable.
    } finally {
      this.cliReady.set(true);
    }
  }
}
