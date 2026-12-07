import { Component, DestroyRef, effect, inject, signal } from '@angular/core';
import { CompareViewMode, FileCompareComponent } from '@dev-commander/file-compare';
import { StandaloneDesktopBridge } from '@dev-commander/tauri-adapters/standalone';
import { ThemeService } from '@dev-commander/ui-kit';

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
          <button type="button" class="ctrl-btn" (click)="pickLeftFile()">Open Left...</button>
          <button type="button" class="ctrl-btn" (click)="pickRightFile()">Open Right...</button>
          <button type="button" class="ctrl-btn" (click)="pickFoldersToCompare()">
            Compare Folders...
          </button>
          @if (latestMergedOutput() !== null) {
            <button type="button" class="primary-btn" (click)="writeMergeOutput()">
              Save Merged Output
            </button>
            <button type="button" class="ctrl-btn" (click)="saveMergeOutputAs()">Save As...</button>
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

      @if (closePromptOpen()) {
        <div class="close-guard-bar" role="alertdialog" aria-label="Unsaved merge output">
          <span>Resolved merge output has not been saved yet.</span>
          <div class="close-guard-actions">
            <button type="button" class="primary-btn" (click)="saveAndClose()">
              Save &amp; Close
            </button>
            <button type="button" class="ctrl-btn danger" (click)="discardAndClose()">
              Abort Merge &amp; Close
            </button>
            <button type="button" class="ctrl-btn" (click)="closePromptOpen.set(false)">
              Cancel
            </button>
          </div>
        </div>
      }

      <main class="standalone-main">
        @if (!cliReady()) {
          <div class="loading-shell" role="status">Loading comparison context...</div>
        } @else {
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

    .ctrl-btn.danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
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

    .close-guard-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 12px;
      padding: 6px 12px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-warning);
      font-size: 12px;
    }

    .close-guard-actions {
      display: flex;
      align-items: center;
      gap: 6px;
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
  readonly hasUnsavedMerge = signal<boolean>(false);
  readonly closePromptOpen = signal<boolean>(false);

  constructor() {
    effect(() => {
      const left = this.leftLabel().split(/[\\/]/).pop() ?? this.leftLabel();
      const right = this.rightLabel().split(/[\\/]/).pop() ?? this.rightLabel();
      const dirtyPrefix = this.hasUnsavedMerge() ? '* ' : '';
      void this.bridge.setWindowTitle(`${dirtyPrefix}${left} vs ${right} - File-Compare`);
      void this.bridge.setUnsavedChanges(this.hasUnsavedMerge());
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

  async pickLeftFile(): Promise<void> {
    const path = await this.bridge.pickFile('Select Left File');
    if (!path) return;
    try {
      const content = await this.bridge.readTextFile(path);
      this.leftLabel.set(path);
      this.leftContent.set(content);
      this.mergeLeftContent.set(content);
      this.saveStatus.set('Loaded left file');
    } catch (err) {
      this.saveStatus.set(err instanceof Error ? err.message : 'Failed to load left file');
    }
  }

  async pickRightFile(): Promise<void> {
    const path = await this.bridge.pickFile('Select Right File');
    if (!path) return;
    try {
      const content = await this.bridge.readTextFile(path);
      this.rightLabel.set(path);
      this.rightContent.set(content);
      this.mergeRightContent.set(content);
      this.saveStatus.set('Loaded right file');
    } catch (err) {
      this.saveStatus.set(err instanceof Error ? err.message : 'Failed to load right file');
    }
  }

  async pickFoldersToCompare(): Promise<void> {
    const left = await this.bridge.pickFolder('Select Left Directory');
    if (!left) return;
    const right = await this.bridge.pickFolder('Select Right Directory');
    if (!right) return;
    this.leftDir.set(left);
    this.rightDir.set(right);
    this.leftLabel.set(left);
    this.rightLabel.set(right);
    this.mode.set('folder');
  }

  onMergedOutput(content: string): void {
    this.latestMergedOutput.set(content);
    this.hasUnsavedMerge.set(true);
    if (this.outputPath()) {
      void this.writeMergeOutput();
    }
  }

  async writeMergeOutput(): Promise<void> {
    const content = this.latestMergedOutput();
    if (content === null) {
      return;
    }
    const target = this.outputPath();
    if (!target) {
      await this.saveMergeOutputAs();
      return;
    }
    if (!this.bridge.isDesktop) {
      this.hasUnsavedMerge.set(false);
      this.saveStatus.set('Merged output prepared (browser preview)');
      return;
    }
    try {
      await this.bridge.saveMergeOutput(target, content);
      this.hasUnsavedMerge.set(false);
      this.saveStatus.set('Saved to output file');
    } catch (err) {
      this.saveStatus.set(err instanceof Error ? err.message : 'Failed to write merge output');
    }
  }

  async saveMergeOutputAs(): Promise<void> {
    const content = this.latestMergedOutput();
    if (content === null) {
      return;
    }
    const defaultName = this.outputPath()?.split(/[\\/]/).pop() ?? 'merged.txt';
    const picked = await this.bridge.authorizeSaveMergeDialog('Save Merged Output As', defaultName);
    if (!picked) {
      return;
    }
    this.outputPath.set(picked);
    await this.writeMergeOutput();
  }

  async saveAndClose(): Promise<void> {
    await this.writeMergeOutput();
    if (!this.hasUnsavedMerge()) {
      this.closePromptOpen.set(false);
      await this.bridge.confirmCloseWindow();
    }
  }

  async discardAndClose(): Promise<void> {
    this.closePromptOpen.set(false);
    await this.bridge.confirmCloseWindow();
  }

  private async registerDesktopListeners(): Promise<void> {
    const unlistenMenu = await this.bridge.listenMenuAction((actionId) => {
      if (actionId === 'file.open') void this.pickLeftFile();
      else if (actionId === 'file.save') void this.writeMergeOutput();
      else if (actionId === 'file.saveAs') void this.saveMergeOutputAs();
      else if (actionId === 'view.toggleCompact') {
        this.themeService.setCompactMode(!this.themeService.compactMode());
      }
    });
    const unlistenClose = await this.bridge.listenCloseRequested(() => {
      this.closePromptOpen.set(true);
    });
    const unlistenDrop = await this.bridge.listenDragDrop((payload) => {
      if (payload.type === 'drop' && payload.paths.length >= 2) {
        void this.loadDroppedPair(payload.paths[0], payload.paths[1]);
      }
    });
    this.destroyRef.onDestroy(() => {
      unlistenMenu();
      unlistenClose();
      unlistenDrop();
    });
  }

  private async loadDroppedPair(leftPath: string, rightPath: string): Promise<void> {
    try {
      const [left, right] = await Promise.all([
        this.bridge.readTextFile(leftPath),
        this.bridge.readTextFile(rightPath),
      ]);
      this.leftLabel.set(leftPath);
      this.rightLabel.set(rightPath);
      this.leftContent.set(left);
      this.rightContent.set(right);
      this.mode.set('sideBySide');
    } catch {
      this.leftDir.set(leftPath);
      this.rightDir.set(rightPath);
      this.mode.set('folder');
    }
  }

  private async hydrateCliContext(): Promise<void> {
    if (!this.bridge.isDesktop) {
      this.cliReady.set(true);
      return;
    }
    try {
      const ctx = await this.bridge.getCliLaunchContext<FileCompareCliContext>();
      if (ctx) {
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
      }
    } catch {
      // Keep default sample comparison when no CLI context is provided.
    } finally {
      this.cliReady.set(true);
    }
  }
}
