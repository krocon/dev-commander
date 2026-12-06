import { Component, inject, input } from '@angular/core';
import {
  AiProviderKind,
  DefaultShellKind,
  PackageManagerKind,
  SqlDialectKind,
  TerminalCursorShape,
  TsServerMode,
} from '../settings.models';
import { SettingsStoreService } from '../settings-store.service';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';

@Component({
  selector: 'dc-settings-vcs-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Git &amp; Diff</h2>
        <div class="dc-row-inline" [class.dc-search-hit]="matches('diff side by side unified')">
          <label class="dc-label" for="dc-vcs-diff-mode">Default diff layout:</label>
          <select
            id="dc-vcs-diff-mode"
            class="dc-select dc-select-sm"
            [value]="draft().versionControl.defaultDiffMode"
            (change)="onDiffModeChange($event)"
          >
            <option
              value="sideBySide"
              [selected]="draft().versionControl.defaultDiffMode === 'sideBySide'"
            >
              Side-by-side
            </option>
            <option
              value="unified"
              [selected]="draft().versionControl.defaultDiffMode === 'unified'"
            >
              Unified
            </option>
          </select>
        </div>
        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('inline blame gutter')">
          <input
            type="checkbox"
            [checked]="draft().versionControl.showInlineBlame"
            (change)="onBool('showInlineBlame', $event)"
          />
          <span>Show Git blame annotations in editor</span>
        </label>
        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('gpg sign commits')">
          <input
            type="checkbox"
            [checked]="draft().versionControl.signCommits"
            (change)="onBool('signCommits', $event)"
          />
          <span>Sign Git commits with GPG / SSH key</span>
        </label>
      </div>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsVcsPageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onDiffModeChange(event: Event): void {
    this.store.patchVersionControl({
      defaultDiffMode: (event.target as HTMLSelectElement).value as 'sideBySide' | 'unified',
    });
  }

  onBool(key: 'signCommits' | 'showInlineBlame', event: Event): void {
    this.store.patchVersionControl({ [key]: (event.target as HTMLInputElement).checked });
  }
}

@Component({
  selector: 'dc-settings-directories-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Workspace Directories</h2>
        <div
          class="dc-field-stack"
          [class.dc-search-hit]="matches('excluded directories node_modules')"
        >
          <label class="dc-label" for="dc-dir-excluded">
            Excluded folders (semicolon-separated):
          </label>
          <input
            id="dc-dir-excluded"
            type="text"
            class="dc-input"
            [value]="draft().directories.excludedPatterns"
            (input)="onExcludedInput($event)"
          />
        </div>
        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('hide ignored files')">
          <input
            type="checkbox"
            [checked]="draft().directories.hideIgnoredFiles"
            (change)="onHideIgnoredChange($event)"
          />
          <span>Hide Git-ignored files in Project Explorer</span>
        </label>
        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('scroll to source always select opened file tab')"
        >
          <input
            id="dc-dir-select-opened-file"
            type="checkbox"
            [checked]="draft().directories.selectOpenedFile"
            (change)="onSelectOpenedFileChange($event)"
          />
          <span>Scroll to source: always select the opened file in Project Explorer</span>
        </label>
      </div>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsDirectoriesPageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onExcludedInput(event: Event): void {
    this.store.patchDirectories({
      excludedPatterns: (event.target as HTMLInputElement).value,
    });
  }

  onSelectOpenedFileChange(event: Event): void {
    this.store.patchDirectories({
      selectOpenedFile: (event.target as HTMLInputElement).checked,
    });
  }

  onHideIgnoredChange(event: Event): void {
    this.store.patchDirectories({
      hideIgnoredFiles: (event.target as HTMLInputElement).checked,
    });
  }
}

@Component({
  selector: 'dc-settings-build-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Build &amp; Run</h2>
        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('auto save before run')">
          <input
            type="checkbox"
            [checked]="draft().buildDeployment.autoSaveBeforeRun"
            (change)="onBool('autoSaveBeforeRun', $event)"
          />
          <span>Save all modified files before running scripts</span>
        </label>
        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('open run tool window start')"
        >
          <input
            type="checkbox"
            [checked]="draft().buildDeployment.openRunToolWindowOnStart"
            (change)="onBool('openRunToolWindowOnStart', $event)"
          />
          <span>Focus Terminal tool window when starting a script</span>
        </label>
      </div>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsBuildPageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onBool(key: 'autoSaveBeforeRun' | 'openRunToolWindowOnStart', event: Event): void {
    this.store.patchBuildDeployment({ [key]: (event.target as HTMLInputElement).checked });
  }
}

@Component({
  selector: 'dc-settings-languages-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Node.js &amp; Package Manager</h2>
        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('node pnpm npm yarn package manager')"
        >
          <label class="dc-label" for="dc-lt-pkg-mgr">Preferred package manager:</label>
          <select
            id="dc-lt-pkg-mgr"
            class="dc-select dc-select-sm"
            [value]="draft().languagesAndTools.packageManager"
            (change)="onPackageManagerChange($event)"
          >
            <option value="pnpm" [selected]="draft().languagesAndTools.packageManager === 'pnpm'">
              pnpm
            </option>
            <option value="npm" [selected]="draft().languagesAndTools.packageManager === 'npm'">
              npm
            </option>
            <option value="yarn" [selected]="draft().languagesAndTools.packageManager === 'yarn'">
              yarn
            </option>
          </select>
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">Language Servers &amp; SQL</h2>
        <div class="dc-row-inline" [class.dc-search-hit]="matches('typescript lsp server mode')">
          <label class="dc-label" for="dc-lt-ts-mode">TypeScript Server mode:</label>
          <select
            id="dc-lt-ts-mode"
            class="dc-select"
            [value]="draft().languagesAndTools.tsServerMode"
            (change)="onTsServerModeChange($event)"
          >
            <option
              value="workspace"
              [selected]="draft().languagesAndTools.tsServerMode === 'workspace'"
            >
              Use workspace TypeScript
            </option>
            <option
              value="bundled"
              [selected]="draft().languagesAndTools.tsServerMode === 'bundled'"
            >
              Use bundled TypeScript
            </option>
            <option
              value="disabled"
              [selected]="draft().languagesAndTools.tsServerMode === 'disabled'"
            >
              Disabled
            </option>
          </select>
        </div>

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('sql dialect postgresql sqlite mysql')"
        >
          <label class="dc-label" for="dc-lt-sql-dialect">Default SQL dialect:</label>
          <select
            id="dc-lt-sql-dialect"
            class="dc-select dc-select-sm"
            [value]="draft().languagesAndTools.sqlDefaultDialect"
            (change)="onSqlDialectChange($event)"
          >
            <option
              value="postgresql"
              [selected]="draft().languagesAndTools.sqlDefaultDialect === 'postgresql'"
            >
              PostgreSQL
            </option>
            <option
              value="sqlite"
              [selected]="draft().languagesAndTools.sqlDefaultDialect === 'sqlite'"
            >
              SQLite
            </option>
            <option
              value="mysql"
              [selected]="draft().languagesAndTools.sqlDefaultDialect === 'mysql'"
            >
              MySQL
            </option>
          </select>
        </div>
      </div>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsLanguagesPageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onPackageManagerChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      packageManager: (event.target as HTMLSelectElement).value as PackageManagerKind,
    });
  }

  onTsServerModeChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      tsServerMode: (event.target as HTMLSelectElement).value as TsServerMode,
    });
  }

  onSqlDialectChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      sqlDefaultDialect: (event.target as HTMLSelectElement).value as SqlDialectKind,
    });
  }
}

@Component({
  selector: 'dc-settings-tools-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Terminal / Shell Console</h2>
        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('default shell zsh bash pwsh terminal')"
        >
          <label class="dc-label" for="dc-tools-shell">Default shell:</label>
          <select
            id="dc-tools-shell"
            class="dc-select dc-select-sm"
            [value]="draft().languagesAndTools.defaultShell"
            (change)="onShellChange($event)"
          >
            <option value="zsh" [selected]="draft().languagesAndTools.defaultShell === 'zsh'">
              zsh
            </option>
            <option value="bash" [selected]="draft().languagesAndTools.defaultShell === 'bash'">
              bash
            </option>
            <option value="pwsh" [selected]="draft().languagesAndTools.defaultShell === 'pwsh'">
              pwsh (PowerShell)
            </option>
          </select>
        </div>
        <div class="dc-row-inline">
          <label class="dc-label" for="dc-tools-cursor">Cursor shape:</label>
          <select
            id="dc-tools-cursor"
            class="dc-select dc-select-sm"
            [value]="draft().languagesAndTools.terminalCursorShape"
            (change)="onCursorChange($event)"
          >
            <option
              value="bar"
              [selected]="draft().languagesAndTools.terminalCursorShape === 'bar'"
            >
              Vertical Bar
            </option>
            <option
              value="block"
              [selected]="draft().languagesAndTools.terminalCursorShape === 'block'"
            >
              Block
            </option>
            <option
              value="underline"
              [selected]="draft().languagesAndTools.terminalCursorShape === 'underline'"
            >
              Underline
            </option>
          </select>
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">AI Assistant &amp; CLI Agents</h2>
        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('ai provider claude gemini codex')"
        >
          <label class="dc-label" for="dc-tools-ai-provider">Default AI provider:</label>
          <select
            id="dc-tools-ai-provider"
            class="dc-select"
            [value]="draft().languagesAndTools.aiDefaultProvider"
            (change)="onAiProviderChange($event)"
          >
            <option
              value="claude-code"
              [selected]="draft().languagesAndTools.aiDefaultProvider === 'claude-code'"
            >
              Claude Code
            </option>
            <option
              value="gemini-cli"
              [selected]="draft().languagesAndTools.aiDefaultProvider === 'gemini-cli'"
            >
              Gemini CLI
            </option>
            <option
              value="codex"
              [selected]="draft().languagesAndTools.aiDefaultProvider === 'codex'"
            >
              ChatGPT / Codex CLI
            </option>
          </select>
        </div>
        <label class="dc-checkbox-label">
          <input
            type="checkbox"
            [checked]="draft().languagesAndTools.aiInlineCompletionEnabled"
            (change)="onInlineAiChange($event)"
          />
          <span>Enable inline AI code suggestions</span>
        </label>
      </div>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsToolsPageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onShellChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      defaultShell: (event.target as HTMLSelectElement).value as DefaultShellKind,
    });
  }

  onCursorChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      terminalCursorShape: (event.target as HTMLSelectElement).value as TerminalCursorShape,
    });
  }

  onAiProviderChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      aiDefaultProvider: (event.target as HTMLSelectElement).value as AiProviderKind,
    });
  }

  onInlineAiChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      aiInlineCompletionEnabled: (event.target as HTMLInputElement).checked,
    });
  }
}
