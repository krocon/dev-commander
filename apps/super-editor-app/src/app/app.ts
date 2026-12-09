import { Component, DestroyRef, computed, effect, inject, signal, viewChild } from '@angular/core';
import { StructuredEditorComponent } from '@dev-commander/super-editor/structured';
import type { StructuredMode } from '@dev-commander/super-editor';
import {
  type CreateBufferOptions,
  SuperEditorComponent,
  binaryFileCategoryLabel,
  extractBinaryErrorMessage,
  isUnsupportedBinaryError,
  isUnsupportedBinaryPath,
} from '@dev-commander/super-editor/core';
import { StandaloneDesktopBridge } from '@dev-commander/tauri-adapters/standalone';
import { MarkdownViewMode, ThemeService } from '@dev-commander/ui-kit';

const MARKDOWN_VIEW_MODE_STORAGE_KEY = 'dev-commander.super-editor.markdown-view-mode.v1';

function loadStoredMarkdownViewMode(): MarkdownViewMode {
  try {
    const raw = globalThis.localStorage?.getItem(MARKDOWN_VIEW_MODE_STORAGE_KEY);
    return raw === 'source' || raw === 'split' || raw === 'preview' ? raw : 'split';
  } catch {
    return 'split';
  }
}

type EditorSurface = 'code' | 'structured';

interface SuperEditorCliContext {
  readonly filePaths: readonly string[];
  readonly mode?: string | null;
}

const DEFAULT_BUFFERS: readonly CreateBufferOptions[] = [
  {
    title: 'welcome.ts',
    path: 'welcome.ts',
    language: 'typeScript',
    text: [
      '// Super-Editor Standalone (Dev Commander)',
      'export interface BufferMetrics {',
      '  readonly lines: number;',
      '  readonly bytes: number;',
      '  readonly encoding: string;',
      '}',
      '',
      'export function summarize(lines: number, bytes: number): BufferMetrics {',
      "  return { lines, bytes, encoding: 'UTF-8' };",
      '}',
      '',
    ].join('\n'),
  },
];

const DEFAULT_STRUCTURED_SAMPLE = JSON.stringify(
  {
    product: 'Dev Commander Super-Editor',
    modes: ['source', 'json', 'xml', 'html', 'markdown'],
    themes: 24,
    engine: 'dc-editor-core',
  },
  null,
  2,
);

@Component({
  selector: 'dc-root',
  imports: [SuperEditorComponent, StructuredEditorComponent],
  template: `
    <div class="standalone-shell">
      <header class="standalone-topbar" role="banner">
        <div class="standalone-brand">
          <span class="standalone-badge" aria-hidden="true">SE</span>
          <span class="standalone-title">Super-Editor</span>
          <div class="mode-switch" role="tablist" aria-label="Editor workspace mode">
            <button
              type="button"
              role="tab"
              class="mode-btn"
              [class.active]="surface() === 'code'"
              [attr.aria-selected]="surface() === 'code'"
              (click)="surface.set('code')"
            >
              Code Editor
            </button>
            <button
              type="button"
              role="tab"
              class="mode-btn"
              [class.active]="surface() === 'structured'"
              [attr.aria-selected]="surface() === 'structured'"
              (click)="surface.set('structured')"
            >
              Structured (JSON/XML/HTML/MD)
            </button>
          </div>
          @if (statusMessage()) {
            <span class="status-chip" role="status">{{ statusMessage() }}</span>
          }
        </div>

        <div class="standalone-controls">
          <button type="button" class="ctrl-btn" (click)="openFileFromDialog()">Open...</button>
          <button type="button" class="ctrl-btn" (click)="saveCurrentFile()">Save</button>
          <button type="button" class="ctrl-btn" (click)="saveCurrentFileAs()">Save As...</button>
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
        <div class="close-guard-bar" role="alertdialog" aria-label="Unsaved changes">
          <span>You have unsaved changes. Save before closing Super-Editor?</span>
          <div class="close-guard-actions">
            <button type="button" class="ctrl-btn" (click)="saveAndClose()">
              Save &amp; Close
            </button>
            <button type="button" class="ctrl-btn danger" (click)="discardAndClose()">
              Discard &amp; Close
            </button>
            <button type="button" class="ctrl-btn" (click)="closePromptOpen.set(false)">
              Cancel
            </button>
          </div>
        </div>
      }

      <main class="standalone-main">
        @if (!cliReady()) {
          <div class="loading-shell" role="status">Loading workspace context...</div>
        } @else if (surface() === 'code') {
          <dc-super-editor
            [initialBuffers]="initialBuffers()"
            [initialFilePaths]="cliFilePaths()"
            [markdownViewMode]="markdownViewMode()"
            (markdownViewModeChange)="onMarkdownViewModeChange($event)"
          />
        } @else {
          @defer (when surface() === 'structured') {
            <dc-structured-editor
              [(mode)]="structuredMode"
              [(content)]="structuredContent"
              [fileName]="structuredFileName()"
              [darkMode]="isDarkMode()"
            />
          } @placeholder {
            <div class="loading-shell" role="status">Loading structured editor...</div>
          }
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
      color: var(--dc-text);
      white-space: nowrap;
    }

    .status-chip {
      font-size: 11px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      color: var(--dc-text-muted);
      max-width: 280px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .mode-switch {
      display: inline-flex;
      align-items: center;
      gap: 2px;
      padding: 2px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
    }

    .mode-btn,
    .ctrl-btn {
      border: 1px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      padding: 3px 9px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      font-size: 12px;
      line-height: 1.3;
    }

    .ctrl-btn {
      border-color: var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
    }

    .ctrl-btn.danger {
      border-color: var(--dc-danger);
      color: var(--dc-danger);
    }

    .mode-btn:hover,
    .ctrl-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .mode-btn.active,
    .ctrl-btn.active {
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border-color: var(--dc-border);
    }

    .standalone-controls {
      display: flex;
      align-items: center;
      gap: 8px;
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
  private readonly editorComp = viewChild(SuperEditorComponent);

  readonly cliReady = signal<boolean>(!this.bridge.isDesktop);
  readonly surface = signal<EditorSurface>('code');
  readonly initialBuffers = signal<readonly CreateBufferOptions[]>(DEFAULT_BUFFERS);
  readonly cliFilePaths = signal<readonly string[]>([]);
  readonly structuredMode = signal<StructuredMode>('json');
  readonly structuredContent = signal<string>(DEFAULT_STRUCTURED_SAMPLE);
  readonly markdownViewMode = signal<MarkdownViewMode>(loadStoredMarkdownViewMode());
  readonly statusMessage = signal<string | null>(null);
  readonly closePromptOpen = signal<boolean>(false);

  readonly structuredFileName = computed(() => {
    const extMap: Record<StructuredMode, string> = {
      json: 'document.json',
      xml: 'document.xml',
      html: 'document.html',
      markdown: 'document.md',
    };
    return extMap[this.structuredMode()];
  });
  readonly isDarkMode = computed(() => this.themeService.activeIdeTheme().mode === 'dark');

  constructor() {
    effect(() => {
      const editor = this.editorComp();
      if (!editor) return;
      const dirty = editor.hasUnsavedChanges();
      const active = editor.buffers().find((b) => b.id === editor.activeBufferId());
      const titleSuffix = active ? `${active.dirty ? '* ' : ''}${active.title} - ` : '';
      void this.bridge.setUnsavedChanges(dirty);
      void this.bridge.setWindowTitle(`${titleSuffix}Super-Editor - Dev Commander`);
    });

    void this.hydrateCliContext();
    void this.registerDesktopListeners();
  }

  onMarkdownViewModeChange(mode: MarkdownViewMode): void {
    this.markdownViewMode.set(mode);
    try {
      globalThis.localStorage?.setItem(MARKDOWN_VIEW_MODE_STORAGE_KEY, mode);
    } catch {
      // Ignore storage errors in restricted environments.
    }
  }

  onThemeChange(event: Event): void {
    const target = event.target as HTMLSelectElement | null;
    if (target?.value) {
      this.themeService.setIdeTheme(target.value, { linkEditor: true });
    }
  }

  async openFileFromDialog(): Promise<void> {
    const picked = await this.bridge.pickFile('Open File');
    if (!picked) {
      return;
    }
    await this.openPath(picked);
  }

  async openPath(filePath: string): Promise<void> {
    const fileName = filePath.split(/[\\/]/).pop() ?? filePath;
    if (isUnsupportedBinaryPath(filePath)) {
      this.statusMessage.set(
        `Cannot display binary file ${fileName} (${binaryFileCategoryLabel(filePath)}) in editor`,
      );
      return;
    }
    this.surface.set('code');
    const editor = this.editorComp();
    if (editor) {
      try {
        await editor.openFileAt(filePath, 1, 1);
        this.statusMessage.set(`Opened ${fileName}`);
      } catch (err: unknown) {
        if (isUnsupportedBinaryError(err)) {
          this.statusMessage.set(extractBinaryErrorMessage(err));
        } else {
          this.statusMessage.set(`Failed to open ${fileName}`);
        }
      }
    } else {
      this.cliFilePaths.update((paths) => [...paths, filePath]);
    }
  }

  async saveCurrentFile(): Promise<void> {
    const editor = this.editorComp();
    if (!editor) {
      return;
    }
    const active = editor.buffers().find((b) => b.id === editor.activeBufferId());
    if (!active) {
      return;
    }
    if (!active.path) {
      await this.saveCurrentFileAs();
      return;
    }
    try {
      await editor.saveActiveBuffer();
      this.statusMessage.set(`Saved ${active.title}`);
    } catch (err) {
      this.statusMessage.set(err instanceof Error ? err.message : 'Save failed');
    }
  }

  async saveCurrentFileAs(): Promise<void> {
    const editor = this.editorComp();
    if (!editor) {
      return;
    }
    const active = editor.buffers().find((b) => b.id === editor.activeBufferId());
    const target = await this.bridge.saveFileDialog(
      'Save File As',
      active?.title ?? 'untitled.txt',
    );
    if (!target) {
      return;
    }
    try {
      await editor.saveActiveBuffer(target);
      this.statusMessage.set(`Saved to ${target.split(/[\\/]/).pop() ?? target}`);
    } catch (err) {
      this.statusMessage.set(err instanceof Error ? err.message : 'Save As failed');
    }
  }

  async saveAndClose(): Promise<void> {
    const editor = this.editorComp();
    if (editor) {
      await editor.saveAllBuffers();
    }
    this.closePromptOpen.set(false);
    await this.bridge.confirmCloseWindow();
  }

  async discardAndClose(): Promise<void> {
    this.closePromptOpen.set(false);
    await this.bridge.confirmCloseWindow();
  }

  private async registerDesktopListeners(): Promise<void> {
    const unlistenMenu = await this.bridge.listenMenuAction((actionId) => {
      if (actionId === 'file.open') void this.openFileFromDialog();
      else if (actionId === 'file.save') void this.saveCurrentFile();
      else if (actionId === 'file.saveAs') void this.saveCurrentFileAs();
      else if (actionId === 'view.toggleCompact') {
        this.themeService.setCompactMode(!this.themeService.compactMode());
      }
    });
    const unlistenClose = await this.bridge.listenCloseRequested(() => {
      this.closePromptOpen.set(true);
    });
    const unlistenDrop = await this.bridge.listenDragDrop((payload) => {
      if (payload.type === 'drop' && payload.paths.length > 0) {
        for (const p of payload.paths) {
          void this.openPath(p);
        }
      }
    });
    this.destroyRef.onDestroy(() => {
      unlistenMenu();
      unlistenClose();
      unlistenDrop();
    });
  }

  private async hydrateCliContext(): Promise<void> {
    if (!this.bridge.isDesktop) {
      this.cliReady.set(true);
      return;
    }
    try {
      const ctx = await this.bridge.getCliLaunchContext<SuperEditorCliContext>();
      if (ctx) {
        if (ctx.filePaths.length > 0) {
          this.cliFilePaths.set(ctx.filePaths);
        }
        if (
          ctx.mode === 'json' ||
          ctx.mode === 'xml' ||
          ctx.mode === 'html' ||
          ctx.mode === 'markdown'
        ) {
          this.structuredMode.set(ctx.mode);
          if (ctx.filePaths[0]) {
            const text = await this.bridge.readTextFile(ctx.filePaths[0]).catch(() => null);
            if (text !== null) {
              this.structuredContent.set(text);
            }
          }
          this.surface.set('structured');
        }
      }
    } catch {
      // Retain default welcome buffer if CLI context command is unavailable.
    } finally {
      this.cliReady.set(true);
    }
  }
}
