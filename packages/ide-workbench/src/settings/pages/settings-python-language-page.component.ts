import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import { LspService } from '../../lsp/lsp.service';
import { SettingsStoreService } from '../settings-store.service';
import { PythonServerPreference, PythonTypeCheckingMode } from '../settings.models';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

@Component({
  selector: 'dc-settings-python-language-page',
  template: `
    <div class="dc-page">
      <section class="dc-section" aria-labelledby="dc-py-env-title">
        <h3 id="dc-py-env-title" class="dc-section-title">Python Interpreter &amp; Environment</h3>

        <div class="dc-row-inline">
          <span class="dc-label">Detected interpreter:</span>
          <code class="dc-code-pill">
            {{
              detectedPython()?.selected?.pythonPath ||
                'Not detected yet (click Detect Environment)'
            }}
          </code>
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="probing()"
            (click)="detectEnv()"
          >
            {{ probing() ? 'Detecting...' : 'Detect Environment' }}
          </button>
        </div>

        @if ((detectedPython()?.restrictedSkippedLocalVenvs?.length ?? 0) > 0) {
          <div class="dc-help" role="status">
            Restricted Mode: workspace-local .venv binaries are blocked until this folder is
            trusted.
          </div>
        }

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-py-custom-path">Custom interpreter path:</label>
          <input
            id="dc-py-custom-path"
            type="text"
            class="dc-input dc-input-grow"
            placeholder="Auto-detect (.venv / Poetry / Conda / system python3)"
            [value]="py().interpreterPath"
            (input)="onInterpreterChange($event)"
          />
        </div>
      </section>

      <section class="dc-section" aria-labelledby="dc-py-lsp-title">
        <h3 id="dc-py-lsp-title" class="dc-section-title">Python Language Server &amp; Linting</h3>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-py-server">Language server:</label>
          <select
            id="dc-py-server"
            class="dc-select dc-select-sm"
            [value]="py().serverPreference"
            (change)="onServerChange($event)"
          >
            <option value="auto" [selected]="py().serverPreference === 'auto'">
              Auto (basedpyright -&gt; pyright -&gt; pylsp)
            </option>
            <option value="basedpyright" [selected]="py().serverPreference === 'basedpyright'">
              basedpyright-langserver
            </option>
            <option value="pyright" [selected]="py().serverPreference === 'pyright'">
              pyright-langserver
            </option>
            <option value="pylsp" [selected]="py().serverPreference === 'pylsp'">pylsp</option>
          </select>
        </div>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-py-typecheck">Type checking mode:</label>
          <select
            id="dc-py-typecheck"
            class="dc-select dc-select-sm"
            [value]="py().typeCheckingMode"
            (change)="onTypeCheckChange($event)"
          >
            <option value="off" [selected]="py().typeCheckingMode === 'off'">Off</option>
            <option value="basic" [selected]="py().typeCheckingMode === 'basic'">Basic</option>
            <option value="standard" [selected]="py().typeCheckingMode === 'standard'">
              Standard (Recommended)
            </option>
            <option value="strict" [selected]="py().typeCheckingMode === 'strict'">Strict</option>
          </select>
        </div>

        <label class="dc-checkbox-label">
          <input
            id="dc-py-ruff"
            type="checkbox"
            [checked]="py().ruffEnabled"
            (change)="onRuffToggle($event)"
          />
          <span>Enable Ruff LSP for fast diagnostics &amp; quick fixes</span>
        </label>
      </section>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-code-pill {
        padding: 3px 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        font-family: var(--dc-font-mono);
        font-size: 11px;
      }
    `,
  ],
})
export class SettingsPythonLanguagePageComponent implements OnInit {
  readonly store = inject(SettingsStoreService);
  private readonly lsp = inject(LspService);

  readonly searchQuery = input('');
  readonly py = computed(() => this.store.draft().pythonLanguage);
  readonly detectedPython = computed(() => this.lsp.pythonEnvironment());
  readonly probing = signal(false);

  ngOnInit(): void {
    if (!this.detectedPython()) {
      void this.detectEnv();
    }
  }

  async detectEnv(): Promise<void> {
    this.probing.set(true);
    try {
      await this.lsp.detectPythonEnvironment(undefined, this.py().interpreterPath || null);
    } finally {
      this.probing.set(false);
    }
  }

  onInterpreterChange(event: Event): void {
    this.store.patchPythonLanguage({ interpreterPath: (event.target as HTMLInputElement).value });
  }

  onServerChange(event: Event): void {
    this.store.patchPythonLanguage({
      serverPreference: (event.target as HTMLSelectElement).value as PythonServerPreference,
    });
  }

  onTypeCheckChange(event: Event): void {
    this.store.patchPythonLanguage({
      typeCheckingMode: (event.target as HTMLSelectElement).value as PythonTypeCheckingMode,
    });
  }

  onRuffToggle(event: Event): void {
    this.store.patchPythonLanguage({ ruffEnabled: (event.target as HTMLInputElement).checked });
  }
}
