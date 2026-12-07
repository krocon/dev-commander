import { Component, DestroyRef, effect, inject, signal } from '@angular/core';
import { ShellConsoleComponent } from '@dev-commander/shell-console';
import { StandaloneDesktopBridge } from '@dev-commander/tauri-adapters/standalone';
import { ThemeService } from '@dev-commander/ui-kit';

interface ShellCliContext {
  readonly cwd: string;
  readonly profile: string | null;
}

@Component({
  selector: 'dc-root',
  imports: [ShellConsoleComponent],
  template: `
    <div class="standalone-shell">
      <header class="standalone-topbar" role="banner">
        <div class="standalone-brand">
          <span class="standalone-badge" aria-hidden="true">&gt;_</span>
          <span class="standalone-title">Shell Console</span>
          <span class="cwd-chip" [title]="activeCwd()">{{ activeCwd() }}</span>
          @if (initialProfile()) {
            <span class="profile-chip">{{ initialProfile() }}</span>
          }
        </div>

        <div class="standalone-controls">
          <button type="button" class="ctrl-btn" (click)="pickWorkingDirectory()">
            Open Folder...
          </button>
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
          <div class="loading-shell" role="status">Initializing shell session...</div>
        } @else {
          <dc-shell-console
            [initialCwd]="initialCwd()"
            [defaultProfileId]="initialProfile() ?? ''"
            (activeCwdChanged)="activeCwd.set($event)"
          />
        }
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
      width: 24px;
      height: 22px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 700;
      flex-shrink: 0;
    }

    .standalone-title {
      font-weight: 600;
      white-space: nowrap;
    }

    .cwd-chip,
    .profile-chip {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
      max-width: 360px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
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
  private readonly destroyRef = inject(DestroyRef);
  private readonly bridge = new StandaloneDesktopBridge();

  readonly cliReady = signal<boolean>(!this.bridge.isDesktop);
  readonly initialCwd = signal<string>('/workspace/dev-commander');
  readonly activeCwd = signal<string>('/workspace/dev-commander');
  readonly initialProfile = signal<string | null>(null);

  constructor() {
    effect(() => {
      const folder = this.activeCwd().split(/[\\/]/).filter(Boolean).pop() ?? 'Shell';
      void this.bridge.setWindowTitle(`${folder} - Shell Console - Dev Commander`);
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

  async pickWorkingDirectory(): Promise<void> {
    const folder = await this.bridge.pickFolder('Select Shell Working Directory');
    if (folder) {
      this.initialCwd.set(folder);
      this.activeCwd.set(folder);
    }
  }

  private async registerDesktopListeners(): Promise<void> {
    const unlistenMenu = await this.bridge.listenMenuAction((actionId) => {
      if (actionId === 'file.open') void this.pickWorkingDirectory();
      else if (actionId === 'view.toggleCompact') {
        this.themeService.setCompactMode(!this.themeService.compactMode());
      }
    });
    const unlistenDrop = await this.bridge.listenDragDrop((payload) => {
      if (payload.type === 'drop' && payload.paths[0]) {
        this.initialCwd.set(payload.paths[0]);
        this.activeCwd.set(payload.paths[0]);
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
      const ctx = await this.bridge.getCliLaunchContext<ShellCliContext>();
      if (ctx) {
        if (ctx.cwd) {
          this.initialCwd.set(ctx.cwd);
          this.activeCwd.set(ctx.cwd);
        }
        if (ctx.profile) {
          this.initialProfile.set(ctx.profile);
        }
      }
    } catch {
      // Keep default sample workspace directory in browser preview.
    } finally {
      this.cliReady.set(true);
    }
  }
}
