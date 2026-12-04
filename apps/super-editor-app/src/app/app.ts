import { Component, computed, inject, signal } from '@angular/core';
import {
  CreateBufferOptions,
  StructuredEditorComponent,
  StructuredMode,
  SuperEditorComponent,
} from '@dev-commander/super-editor';
import { ThemeService } from '@dev-commander/ui-kit';
import { invoke } from '@tauri-apps/api/core';

type EditorSurface = 'code' | 'structured';

interface CliOpenFilePayload {
  readonly path: string;
  readonly title: string;
  readonly text: string;
}

interface SuperEditorCliContext {
  readonly files: readonly CliOpenFilePayload[];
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

function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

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
        @if (surface() === 'code') {
          <dc-super-editor [initialBuffers]="initialBuffers()" />
        } @else {
          <dc-structured-editor
            [(mode)]="structuredMode"
            [(content)]="structuredContent"
            [fileName]="structuredFileName()"
            [darkMode]="isDarkMode()"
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
      color: var(--dc-text);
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

  readonly surface = signal<EditorSurface>('code');
  readonly initialBuffers = signal<readonly CreateBufferOptions[]>(DEFAULT_BUFFERS);
  readonly structuredMode = signal<StructuredMode>('json');
  readonly structuredContent = signal<string>(DEFAULT_STRUCTURED_SAMPLE);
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
    void this.hydrateCliContext();
  }

  onThemeChange(event: Event): void {
    const target = event.target as HTMLSelectElement | null;
    if (target?.value) {
      this.themeService.setIdeTheme(target.value);
    }
  }

  private async hydrateCliContext(): Promise<void> {
    if (!isTauriRuntime()) {
      return;
    }
    try {
      const ctx = await invoke<SuperEditorCliContext>('get_cli_launch_context');
      if (ctx.files.length > 0) {
        this.initialBuffers.set(
          ctx.files.map((file) => ({
            title: file.title,
            path: file.path,
            text: file.text,
          })),
        );
      }
      if (
        ctx.mode === 'json' ||
        ctx.mode === 'xml' ||
        ctx.mode === 'html' ||
        ctx.mode === 'markdown'
      ) {
        this.structuredMode.set(ctx.mode);
        if (ctx.files[0]) {
          this.structuredContent.set(ctx.files[0].text);
        }
        this.surface.set('structured');
      }
    } catch {
      // Retain default welcome buffer if CLI context command is unavailable.
    }
  }
}
