import { Component, computed, effect, inject, input, output } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import {
  FrameworkKind,
  ManifestOpenRequest,
  PackageInstallRequest,
  PackageScript,
  RunConfiguration,
  ScriptFavoriteEntry,
  ScriptRunRequest,
  WorkspacePackageInfo,
  WorkspacePackagesService,
  getFrameworkLabel,
} from './workspace-packages.service';

@Component({
  selector: 'dc-npm-scripts-panel',
  imports: [DcIconComponent],
  template: `
    <section class="dc-npm-panel" aria-label="npm and pnpm scripts">
      <header class="dc-npm-header">
        <div class="dc-npm-title-group">
          <span class="dc-npm-title">{{ packagesService.packageManager() }}</span>
          @if (packagesService.isMonorepo()) {
            <span class="dc-npm-badge">monorepo</span>
          }
        </div>
        <div class="dc-npm-toolbar" role="toolbar" aria-label="Script actions">
          <button
            type="button"
            class="dc-npm-icon-btn"
            title="Expand all packages"
            aria-label="Expand all packages"
            (click)="packagesService.expandAll()"
          >
            <dc-icon name="expand-all" [size]="13" />
          </button>
          <button
            type="button"
            class="dc-npm-icon-btn"
            title="Collapse all packages"
            aria-label="Collapse all packages"
            (click)="packagesService.collapseAll()"
          >
            <dc-icon name="collapse-all" [size]="13" />
          </button>
          <button
            type="button"
            class="dc-npm-icon-btn"
            title="Refresh workspace packages"
            aria-label="Refresh workspace packages"
            [disabled]="packagesService.loading()"
            (click)="onRefresh()"
          >
            <dc-icon name="refresh" [size]="13" [spin]="packagesService.loading()" />
          </button>
          <button
            type="button"
            class="dc-npm-action-btn"
            [title]="'Run ' + packagesService.buildInstallCommand()"
            (click)="onInstall()"
          >
            Install
          </button>
          <button
            type="button"
            class="dc-npm-action-btn"
            title="Open Framework Generator"
            (click)="onRequestGenerator()"
          >
            Generate
          </button>
        </div>
      </header>

      <div class="dc-npm-filter-bar">
        <input
          type="search"
          class="dc-npm-filter-input"
          placeholder="Filter scripts or packages..."
          aria-label="Filter scripts or packages"
          [value]="packagesService.filterQuery()"
          (input)="onFilterInput($event)"
        />
      </div>

      @if (packagesService.error(); as errorMsg) {
        <div class="dc-npm-error" role="alert">{{ errorMsg }}</div>
      }

      <div class="dc-npm-body">
        @if (packagesService.favoriteScripts().length > 0) {
          <section class="dc-npm-section" aria-label="Favorite scripts">
            <div class="dc-npm-section-label">
              Favorites ({{ packagesService.favoriteScripts().length }})
            </div>
            <div class="dc-npm-list" role="list">
              @for (fav of packagesService.favoriteScripts(); track fav.key) {
                <div class="dc-npm-script-row" role="listitem">
                  <button
                    type="button"
                    class="dc-npm-run-trigger"
                    [title]="'Run ' + packagesService.buildRunCommand(fav.script.name)"
                    (click)="runFavorite(fav, false)"
                  >
                    <span class="dc-npm-play-glyph" aria-hidden="true"
                      ><dc-icon name="play" [size]="11" tone="success"
                    /></span>
                    <span class="dc-npm-script-copy">
                      <span class="dc-npm-script-name">{{ fav.script.name }}</span>
                      <span class="dc-npm-script-meta">{{ fav.packageName }}</span>
                    </span>
                  </button>
                  <div class="dc-npm-row-actions">
                    <button
                      type="button"
                      class="dc-npm-mini-btn"
                      [attr.aria-label]="'Debug ' + fav.script.name + ' in ' + fav.packageName"
                      title="Debug script"
                      (click)="runFavorite(fav, true)"
                    >
                      Dbg
                    </button>
                    <button
                      type="button"
                      class="dc-npm-mini-btn pinned"
                      [attr.aria-label]="'Unpin ' + fav.script.name + ' from favorites'"
                      title="Unpin from favorites"
                      (click)="packagesService.toggleFavorite(fav.manifestPath, fav.script.name)"
                    >
                      <dc-icon name="pin" [size]="11" tone="accent" />
                    </button>
                  </div>
                </div>
              }
            </div>
          </section>
        }

        <section class="dc-npm-section" aria-label="Workspace package manifests">
          @for (pkg of packagesService.filteredPackages(); track pkg.manifestPath) {
            <div class="dc-npm-pkg-group">
              <div class="dc-npm-pkg-header">
                <button
                  type="button"
                  class="dc-npm-pkg-toggle"
                  [attr.aria-expanded]="!packagesService.isPackageCollapsed(pkg.manifestPath)"
                  (click)="packagesService.togglePackageCollapsed(pkg.manifestPath)"
                >
                  <span class="dc-npm-chevron" aria-hidden="true">
                    <dc-icon
                      [name]="
                        packagesService.isPackageCollapsed(pkg.manifestPath)
                          ? 'chevron-right'
                          : 'chevron-down'
                      "
                      [size]="12"
                      tone="muted"
                    />
                  </span>
                  <span class="dc-npm-manifest-icon" aria-hidden="true">
                    <dc-icon name="npm-badge" [size]="14" tone="danger" />
                  </span>
                  <span class="dc-npm-manifest-label" [title]="pkg.manifestPath">
                    {{ manifestDisplayLabel(pkg) }}
                  </span>
                </button>

                <div class="dc-npm-pkg-right">
                  @for (fw of pkg.frameworks; track fw) {
                    <span class="dc-npm-fw-pill">{{ frameworkLabel(fw) }}</span>
                  }
                  <button
                    type="button"
                    class="dc-npm-mini-btn"
                    [attr.aria-label]="'Open ' + manifestDisplayLabel(pkg)"
                    title="Open package.json"
                    (click)="openManifest(pkg.manifestPath)"
                  >
                    JSON
                  </button>
                </div>
              </div>

              @if (!packagesService.isPackageCollapsed(pkg.manifestPath)) {
                <div class="dc-npm-list" role="list">
                  @for (script of pkg.scripts; track script.name) {
                    <div class="dc-npm-script-row" role="listitem">
                      <button
                        type="button"
                        class="dc-npm-run-trigger"
                        [title]="script.command"
                        (click)="runScript(pkg, script, false)"
                      >
                        <span class="dc-npm-play-glyph" aria-hidden="true"
                          ><dc-icon name="play" [size]="11" tone="success"
                        /></span>
                        <span class="dc-npm-script-copy">
                          <span class="dc-npm-script-name">{{ script.name }}</span>
                          <span class="dc-npm-script-cmd">{{ script.command }}</span>
                        </span>
                      </button>

                      <div class="dc-npm-row-actions">
                        <button
                          type="button"
                          class="dc-npm-line-btn"
                          [attr.aria-label]="
                            'Open ' + manifestDisplayLabel(pkg) + ' at line ' + script.lineNumber
                          "
                          [title]="'Jump to line ' + script.lineNumber"
                          (click)="openManifest(pkg.manifestPath, script.lineNumber)"
                        >
                          L{{ script.lineNumber }}
                        </button>
                        <button
                          type="button"
                          class="dc-npm-mini-btn"
                          [attr.aria-label]="'Debug ' + script.name + ' in ' + pkg.name"
                          title="Debug script"
                          (click)="runScript(pkg, script, true)"
                        >
                          Dbg
                        </button>
                        <button
                          type="button"
                          class="dc-npm-mini-btn"
                          [class.pinned]="packagesService.isFavorite(pkg.manifestPath, script.name)"
                          [attr.aria-label]="
                            (packagesService.isFavorite(pkg.manifestPath, script.name)
                              ? 'Unpin '
                              : 'Pin ') +
                            script.name +
                            ' in ' +
                            pkg.name
                          "
                          [title]="
                            packagesService.isFavorite(pkg.manifestPath, script.name)
                              ? 'Unpin favorite'
                              : 'Pin to favorites'
                          "
                          (click)="packagesService.toggleFavorite(pkg.manifestPath, script.name)"
                        >
                          <dc-icon
                            [name]="
                              packagesService.isFavorite(pkg.manifestPath, script.name)
                                ? 'pin'
                                : 'plus'
                            "
                            [size]="11"
                          />
                        </button>
                      </div>
                    </div>
                  } @empty {
                    <div class="dc-npm-empty-inline">No scripts defined in this manifest.</div>
                  }
                </div>
              }
            </div>
          } @empty {
            <div class="dc-npm-empty">No workspace packages match the current filter.</div>
          }
        </section>
      </div>

      @if (packagesService.runConfigurations().length > 0) {
        <footer class="dc-npm-footer" aria-label="Run configurations">
          <select
            class="dc-npm-run-select"
            aria-label="Select run configuration"
            [value]="packagesService.selectedRunConfig()?.id ?? ''"
            (change)="onRunConfigChange($event)"
          >
            @for (cfg of packagesService.runConfigurations(); track cfg.id) {
              <option [value]="cfg.id">{{ cfg.name }}</option>
            }
          </select>
          <button
            type="button"
            class="dc-npm-run-cfg-btn"
            [disabled]="!packagesService.selectedRunConfig()"
            (click)="onRunSelectedConfig()"
          >
            &#9654; Run
          </button>
        </footer>
      }
    </section>
  `,
  styles: `
    :host {
      display: block;
      height: 100%;
      width: 100%;
      min-height: 0;
      min-width: 0;
    }

    .dc-npm-panel {
      --dc-npm-row-gap: 6px;
      --dc-npm-copy-gap: 8px;
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-npm-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: transparent;
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-npm-title-group {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
      overflow: hidden;
    }

    .dc-npm-title {
      font-weight: 600;
      text-transform: lowercase;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dc-npm-badge {
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-size: 10px;
      font-weight: 600;
      white-space: nowrap;
      flex-shrink: 0;
    }

    .dc-npm-toolbar {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
    }

    .dc-npm-icon-btn,
    .dc-npm-action-btn,
    .dc-npm-mini-btn,
    .dc-npm-line-btn,
    .dc-npm-run-cfg-btn {
      height: 22px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-npm-icon-btn {
      width: 22px;
      padding: 0;
      font-family: var(--dc-font-mono);
    }

    .dc-npm-action-btn,
    .dc-npm-run-cfg-btn {
      padding: 0 7px;
    }

    .dc-npm-mini-btn,
    .dc-npm-line-btn {
      padding: 0 5px;
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
      border-color: var(--dc-border-subtle);
    }

    .dc-npm-mini-btn.pinned {
      color: var(--dc-warning);
      border-color: var(--dc-warning);
      background: var(--dc-bg-surface-alt);
    }

    .dc-npm-icon-btn:hover,
    .dc-npm-action-btn:hover,
    .dc-npm-mini-btn:hover,
    .dc-npm-line-btn:hover,
    .dc-npm-run-cfg-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-npm-icon-btn:disabled,
    .dc-npm-run-cfg-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-npm-filter-bar {
      padding: 6px 10px;
      background: transparent;
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-npm-filter-input {
      width: 100%;
      height: 24px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
    }

    .dc-npm-error {
      padding: 6px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-danger);
      color: var(--dc-danger);
      font-size: 11px;
    }

    .dc-npm-body {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      overflow-x: hidden;
      overscroll-behavior: contain;
      display: flex;
      flex-direction: column;
    }

    .dc-npm-section {
      display: flex;
      flex-direction: column;
    }

    .dc-npm-section-label {
      padding: 5px 10px;
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
      background: transparent;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-npm-pkg-group:not(:last-child) {
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-npm-pkg-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 0;
      padding: 4px 8px;
      background: transparent;
    }

    .dc-npm-pkg-header:hover {
      background: var(--dc-bg-hover);
    }

    .dc-npm-pkg-toggle {
      flex: 1;
      min-width: 0;
      min-block-size: 22px;
      display: flex;
      align-items: center;
      gap: 6px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      padding: 2px 0;
      cursor: pointer;
    }

    .dc-npm-chevron {
      width: 12px;
      text-align: center;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-npm-manifest-icon {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      flex-shrink: 0;
    }

    .dc-npm-manifest-label {
      font-weight: 600;
      font-size: 12px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-npm-pkg-right {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
      min-inline-size: 0;
      max-inline-size: 0;
      overflow: hidden;
      opacity: 0;
      pointer-events: none;
      transition: opacity 120ms ease-out;
    }

    .dc-npm-fw-pill {
      padding: 1px 5px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      font-size: 10px;
      font-weight: 600;
    }

    .dc-npm-list {
      display: flex;
      flex-direction: column;
    }

    .dc-npm-script-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 0;
      padding: 3px 8px 3px 14px;
    }

    .dc-npm-script-row:hover {
      background: var(--dc-bg-hover);
    }

    .dc-npm-run-trigger {
      flex: 1 1 auto;
      min-inline-size: 0;
      min-block-size: 22px;
      display: flex;
      align-items: center;
      gap: 6px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      padding: 2px 0;
      outline-offset: -2px;
      cursor: pointer;
    }

    .dc-npm-play-glyph {
      color: var(--dc-success);
      font-size: 10px;
      flex-shrink: 0;
    }

    .dc-npm-script-copy {
      flex: 1 1 auto;
      display: flex;
      align-items: baseline;
      gap: 0;
      min-inline-size: 0;
      overflow: hidden;
    }

    .dc-npm-script-name {
      font-family: var(--dc-font-mono);
      font-size: 12px;
      font-weight: 500;
      flex: 0 0 auto;
      white-space: nowrap;
    }

    @container (max-width: 310px) {
      .dc-npm-badge {
        display: none;
      }

      .dc-npm-header {
        gap: 4px;
        padding: 6px 8px;
      }
    }

    @container (max-width: 300px) {
      .dc-npm-body {
        --dc-npm-row-gap: 4px;
        --dc-npm-copy-gap: 4px;
      }

      .dc-npm-script-row {
        padding: 3px 6px 3px 10px;
      }

      .dc-npm-script-cmd {
        display: none;
      }

      .dc-npm-line-btn {
        display: none;
      }
    }

    .dc-npm-script-cmd,
    .dc-npm-script-meta {
      flex: 1 1 0;
      min-inline-size: 0;
      max-inline-size: 0;
      opacity: 0;
      pointer-events: none;
      transition: opacity 120ms ease-out;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-npm-row-actions {
      display: flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
      min-inline-size: 0;
      max-inline-size: 0;
      overflow: hidden;
      opacity: 0;
      pointer-events: none;
      transition: opacity 120ms ease-out;
    }

    .dc-npm-panel:is(:hover, :has(:focus-visible)) .dc-npm-pkg-header,
    .dc-npm-panel:is(:hover, :has(:focus-visible)) .dc-npm-script-row {
      gap: var(--dc-npm-row-gap);
    }

    .dc-npm-panel:is(:hover, :has(:focus-visible)) .dc-npm-script-copy {
      gap: var(--dc-npm-copy-gap);
    }

    .dc-npm-panel:is(:hover, :has(:focus-visible)) .dc-npm-pkg-right,
    .dc-npm-panel:is(:hover, :has(:focus-visible)) .dc-npm-row-actions {
      opacity: 1;
      max-inline-size: none;
      overflow: visible;
      pointer-events: auto;
    }

    .dc-npm-panel:is(:hover, :has(:focus-visible)) .dc-npm-script-cmd,
    .dc-npm-panel:is(:hover, :has(:focus-visible)) .dc-npm-script-meta {
      opacity: 1;
      max-inline-size: none;
      pointer-events: auto;
    }

    @media (hover: none) {
      .dc-npm-pkg-header,
      .dc-npm-script-row {
        gap: var(--dc-npm-row-gap);
      }

      .dc-npm-script-copy {
        gap: var(--dc-npm-copy-gap);
      }

      .dc-npm-pkg-right,
      .dc-npm-row-actions {
        opacity: 1;
        max-inline-size: none;
        overflow: visible;
        pointer-events: auto;
      }

      .dc-npm-script-cmd,
      .dc-npm-script-meta {
        opacity: 1;
        max-inline-size: none;
        pointer-events: auto;
      }
    }

    @media (prefers-reduced-motion: reduce) {
      .dc-npm-pkg-right,
      .dc-npm-script-cmd,
      .dc-npm-script-meta,
      .dc-npm-row-actions {
        transition: none;
      }
    }

    .dc-npm-empty,
    .dc-npm-empty-inline {
      padding: 12px 16px;
      color: var(--dc-text-muted);
      font-size: 12px;
      text-align: center;
    }

    .dc-npm-footer {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 10px;
      background: transparent;
      border-top: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-npm-run-select {
      flex: 1;
      min-width: 0;
      height: 24px;
      padding: 0 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
    }

    .dc-npm-run-cfg-btn {
      color: var(--dc-success);
      font-weight: 600;
    }

    .dc-npm-icon-btn:focus-visible,
    .dc-npm-action-btn:focus-visible,
    .dc-npm-filter-input:focus-visible,
    .dc-npm-pkg-toggle:focus-visible,
    .dc-npm-run-trigger:focus-visible,
    .dc-npm-mini-btn:focus-visible,
    .dc-npm-line-btn:focus-visible,
    .dc-npm-run-select:focus-visible,
    .dc-npm-run-cfg-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }
  `,
})
export class NpmScriptsPanelComponent {
  readonly packagesService = inject(WorkspacePackagesService);

  readonly workspaceRoot = input<string | null>(null);

  readonly scriptRunRequested = output<ScriptRunRequest>();
  readonly manifestOpenRequested = output<ManifestOpenRequest>();
  readonly installRequested = output<PackageInstallRequest>();
  readonly runConfigRequested = output<RunConfiguration>();
  readonly generatorRequested = output<string>();

  constructor() {
    effect(() => {
      const root = this.workspaceRoot();
      if (root && root.trim().length > 0) {
        void this.packagesService.refresh(root);
      } else if (root === '') {
        this.packagesService.reset();
      }
    });
  }

  readonly defaultTargetDir = computed<string>(() => {
    const firstApp = this.packagesService
      .packages()
      .find((pkg) => pkg.relDir !== '.' && pkg.frameworks.length > 0);
    return firstApp ? `${firstApp.relDir}/src` : 'src';
  });

  onFilterInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.packagesService.setFilterQuery(inputEl.value);
  }

  onRefresh(): void {
    void this.packagesService.refresh();
  }

  onInstall(): void {
    const pm = this.packagesService.packageManager();
    this.installRequested.emit({
      packageManager: pm,
      command: this.packagesService.buildInstallCommand(),
      cwd: this.packagesService.workspaceRoot(),
    });
  }

  onRequestGenerator(): void {
    this.generatorRequested.emit(this.defaultTargetDir());
  }

  manifestDisplayLabel(pkg: WorkspacePackageInfo): string {
    return pkg.relDir === '.' ? `${pkg.name}/package.json` : `${pkg.relDir}/package.json`;
  }

  frameworkLabel(fw: FrameworkKind): string {
    return getFrameworkLabel(fw);
  }

  runScript(pkg: WorkspacePackageInfo, script: PackageScript, debug: boolean): void {
    const pm = this.packagesService.packageManager();
    this.scriptRunRequested.emit({
      packageName: pkg.name,
      manifestPath: pkg.manifestPath,
      relDir: pkg.relDir,
      scriptName: script.name,
      command: script.command,
      resolvedCommand: this.packagesService.buildRunCommand(script.name, debug),
      packageManager: pm,
      debug,
      lineNumber: script.lineNumber,
    });
  }

  runFavorite(fav: ScriptFavoriteEntry, debug: boolean): void {
    const pm = this.packagesService.packageManager();
    this.scriptRunRequested.emit({
      packageName: fav.packageName,
      manifestPath: fav.manifestPath,
      relDir: fav.relDir,
      scriptName: fav.script.name,
      command: fav.script.command,
      resolvedCommand: this.packagesService.buildRunCommand(fav.script.name, debug),
      packageManager: pm,
      debug,
      lineNumber: fav.script.lineNumber,
    });
  }

  openManifest(manifestPath: string, lineNumber?: number): void {
    this.manifestOpenRequested.emit(
      lineNumber === undefined ? { manifestPath } : { manifestPath, lineNumber },
    );
  }

  onRunConfigChange(event: Event): void {
    const selectEl = event.target as HTMLSelectElement;
    this.packagesService.selectRunConfig(selectEl.value);
  }

  onRunSelectedConfig(): void {
    const config = this.packagesService.selectedRunConfig();
    if (config) {
      this.runConfigRequested.emit(config);
    }
  }
}
