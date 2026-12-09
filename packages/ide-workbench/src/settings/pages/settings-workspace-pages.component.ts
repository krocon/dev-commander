import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import { ThemeService } from '@dev-commander/ui-kit';
import { UserRuleEntry } from '../../ai/ai.models';
import { AiAssistantService } from '../../ai/ai.service';
import {
  AiProviderKind,
  DefaultShellKind,
  PackageManagerKind,
  SqlDialectKind,
  TerminalCursorShape,
  TsServerMode,
  VCS_FILE_STATUS_COLORS,
  VcsFileStatusColorDescriptor,
  VcsFileStatusColorKey,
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

      <div
        class="dc-section"
        [class.dc-search-hit]="
          matches(
            'file status colors modified added unversioned untracked ignored conflict blue green red'
          )
        "
      >
        <div class="dc-vcs-header-row">
          <h2 class="dc-section-title">File Status Colors</h2>
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="!hasCustomFileColors()"
            (click)="store.resetVcsFileStatusColors()"
          >
            Reset All Colors
          </button>
        </div>
        <label class="dc-checkbox-label">
          <input
            id="dc-vcs-enable-file-colors"
            type="checkbox"
            [checked]="draft().versionControl.enableFileStatusColors"
            (change)="onBool('enableFileStatusColors', $event)"
          />
          <span>Show Git file status colors in Project Tree and Editor Tabs</span>
        </label>
        <p class="dc-help">
          Color-codes file names in the Project Explorer and Editor Tabs by Git status (Blue:
          Modified, Green: Added/Staged, Red: Unversioned/Conflicted, Grey-Brown: Ignored).
        </p>

        <div class="dc-vcs-color-list">
          @for (item of statusColors; track item.key) {
            <div class="dc-vcs-color-row">
              <div class="dc-vcs-color-meta">
                <label class="dc-vcs-color-label" [for]="'dc-vcs-color-' + item.key">
                  {{ item.label }}
                </label>
                <span class="dc-vcs-color-desc">{{ item.description }}</span>
              </div>
              <span
                class="dc-vcs-sample"
                [style.color]="
                  draft().versionControl.enableFileStatusColors
                    ? resolvedColor(item)
                    : 'var(--dc-text)'
                "
              >
                {{ item.sampleFile }}
              </span>
              <input
                [id]="'dc-vcs-color-' + item.key"
                type="color"
                class="dc-color-input"
                [attr.aria-label]="item.label + ' file status color'"
                [disabled]="!draft().versionControl.enableFileStatusColors"
                [value]="resolvedColor(item)"
                (input)="onColorPick(item.key, $event)"
              />
              <button
                type="button"
                class="dc-btn-subtle dc-btn-compact"
                [disabled]="!draft().versionControl.fileStatusColors[item.key]"
                (click)="store.setVcsFileStatusColor(item.key, null)"
              >
                Reset
              </button>
            </div>
          }
        </div>
      </div>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-vcs-header-row {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
      }

      .dc-vcs-color-list {
        display: flex;
        flex-direction: column;
        gap: 6px;
        margin-top: 4px;
      }

      .dc-vcs-color-row {
        display: grid;
        grid-template-columns: minmax(0, 1fr) minmax(100px, auto) auto auto;
        align-items: center;
        gap: 10px;
        padding: 6px 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface-alt);
      }

      .dc-vcs-color-meta {
        display: flex;
        flex-direction: column;
        gap: 1px;
        min-width: 0;
      }

      .dc-vcs-color-label {
        font-size: 12px;
        font-weight: 600;
        color: var(--dc-text);
      }

      .dc-vcs-color-desc {
        font-size: 11px;
        color: var(--dc-text-muted);
      }

      .dc-vcs-sample {
        font-family: var(--dc-font-mono);
        font-size: 12px;
        font-weight: 500;
        padding: 2px 8px;
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-surface);
        border: 1px solid var(--dc-border-subtle);
        white-space: nowrap;
      }
    `,
  ],
})
export class SettingsVcsPageComponent {
  private readonly themeService = inject(ThemeService);
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;
  readonly statusColors = VCS_FILE_STATUS_COLORS;

  readonly hasCustomFileColors = computed(
    () => Object.keys(this.draft().versionControl.fileStatusColors).length > 0,
  );

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  resolvedColor(item: VcsFileStatusColorDescriptor): string {
    const custom = this.draft().versionControl.fileStatusColors[item.key];
    if (custom) {
      return custom;
    }
    return this.themeService.activeIdeTheme().mode === 'dark'
      ? item.defaultDark
      : item.defaultLight;
  }

  onDiffModeChange(event: Event): void {
    this.store.patchVersionControl({
      defaultDiffMode: (event.target as HTMLSelectElement).value as 'sideBySide' | 'unified',
    });
  }

  onBool(key: 'signCommits' | 'showInlineBlame' | 'enableFileStatusColors', event: Event): void {
    this.store.patchVersionControl({ [key]: (event.target as HTMLInputElement).checked });
  }

  onColorPick(key: VcsFileStatusColorKey, event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.store.setVcsFileStatusColor(key, value);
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
          [class.dc-search-hit]="matches('lsp formatter formatting priority eslint ruff')"
        >
          <label class="dc-label" for="dc-lt-fmt-priority">Formatter server priority:</label>
          <select
            id="dc-lt-fmt-priority"
            class="dc-select"
            [value]="draft().languagesAndTools.lspFormattingPriority ?? 'primaryFirst'"
            (change)="onFormattingPriorityChange($event)"
          >
            <option
              value="primaryFirst"
              [selected]="
                (draft().languagesAndTools.lspFormattingPriority ?? 'primaryFirst') ===
                'primaryFirst'
              "
            >
              Primary Language Server (TS / Pyright)
            </option>
            <option
              value="linterFirst"
              [selected]="draft().languagesAndTools.lspFormattingPriority === 'linterFirst'"
            >
              Linter Server First (ESLint / Ruff)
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

  onFormattingPriorityChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      lspFormattingPriority: (event.target as HTMLSelectElement).value as
        'primaryFirst' | 'linterFirst',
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

        @if (ai) {
          <div
            class="dc-row-inline"
            [class.dc-search-hit]="matches('claude login browser oauth keychain token api key')"
          >
            <span class="dc-label">Claude Code login:</span>
            <span class="dc-hint">
              @if (ai.claudeCodeLoggedIn()) {
                Connected{{
                  ai.claudeAuthStatus()?.accountLabel
                    ? ' (' + ai.claudeAuthStatus()?.accountLabel + ')'
                    : ''
                }}
              } @else if (ai.claudeCodeInstalled()) {
                Not signed in
              } @else {
                CLI not installed
              }
            </span>
            @if (ai.claudeAuthBusy()) {
              <button type="button" class="dc-btn" (click)="ai.cancelClaudeBrowserLogin()">
                Cancel Login
              </button>
            } @else if (ai.claudeCodeLoggedIn()) {
              <button type="button" class="dc-btn" (click)="ai.signOutClaude()">Sign Out</button>
            } @else if (ai.claudeCodeInstalled()) {
              <button type="button" class="dc-btn" (click)="ai.signInWithClaudeBrowser('claudeAi')">
                Sign in with Claude (Browser)
              </button>
            }
          </div>
          <p class="dc-hint">
            API keys for Anthropic, OpenAI, and Gemini can be saved securely in the OS Keychain
            directly from the AI Assistant panel.
          </p>

          <!-- User-Wide AI Rules (persisted in app_config_dir()/user_rules.json, Prompt 016) -->
          <div
            class="dc-user-rules-box"
            [class.dc-search-hit]="matches('user rules instructions agents cursor copilot prompt')"
            data-testid="settings-user-rules-section"
          >
            <h3 class="dc-subsection-title">User-Wide AI Rules (All Projects)</h3>
            <p class="dc-hint">
              Applied uniformly across AI Chat, Agent, Inline-Edit, and Code Review alongside
              project rule files (AGENTS.md, CLAUDE.md, GEMINI.md, .cursor/rules/*,
              .github/instructions/*).
            </p>
            @for (rule of ai.userRules(); track rule.id) {
              <div class="dc-row-inline" data-testid="settings-user-rule-item">
                <label class="dc-checkbox-label">
                  <input
                    type="checkbox"
                    [checked]="rule.enabled"
                    (change)="toggleUserRule(rule.id)"
                  />
                  <strong>{{ rule.title }}</strong>
                </label>
                @if (rule.globs.length > 0) {
                  <span class="dc-hint">globs: {{ rule.globs.join(', ') }}</span>
                }
                <button
                  type="button"
                  class="dc-btn"
                  [attr.aria-label]="'Delete user rule ' + rule.title"
                  (click)="deleteUserRule(rule.id)"
                >
                  Delete
                </button>
              </div>
            }
            @if (ai.userRules().length === 0) {
              <p class="dc-hint">No user-wide AI rules configured yet.</p>
            }
            <div class="dc-user-rule-form">
              <input
                type="text"
                class="dc-input"
                placeholder="Rule title (e.g. Strict TypeScript)"
                aria-label="New user AI rule title"
                data-testid="settings-user-rule-title"
                [value]="newRuleTitle()"
                (input)="onNewRuleTitle($event)"
              />
              <input
                type="text"
                class="dc-input"
                placeholder="Optional globs (comma-separated, e.g. **/*.ts, **/*.rs)"
                aria-label="New user AI rule globs"
                data-testid="settings-user-rule-globs"
                [value]="newRuleGlobs()"
                (input)="onNewRuleGlobs($event)"
              />
              <textarea
                rows="3"
                class="dc-input"
                placeholder="Rule instruction text..."
                aria-label="New user AI rule content"
                data-testid="settings-user-rule-content"
                [value]="newRuleContent()"
                (input)="onNewRuleContent($event)"
              ></textarea>
              <button
                type="button"
                class="dc-btn"
                data-testid="settings-user-rule-add"
                [disabled]="!newRuleTitle().trim() || !newRuleContent().trim()"
                (click)="addUserRule()"
              >
                Add User Rule
              </button>
            </div>
          </div>
        }
      </div>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-user-rules-box {
        display: flex;
        flex-direction: column;
        gap: 6px;
        margin-top: 8px;
        padding-top: 8px;
        border-top: 1px solid var(--dc-border-subtle);
      }
      .dc-subsection-title {
        margin: 0;
        font-size: 12px;
        font-weight: 600;
      }
      .dc-user-rule-form {
        display: flex;
        flex-direction: column;
        gap: 6px;
        max-width: 480px;
      }
    `,
  ],
})
export class SettingsToolsPageComponent implements OnInit {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  protected readonly ai = inject(AiAssistantService, { optional: true });
  readonly draft = this.store.draft;

  readonly newRuleTitle = signal<string>('');
  readonly newRuleGlobs = signal<string>('');
  readonly newRuleContent = signal<string>('');

  ngOnInit(): void {
    void this.ai?.loadUserRules();
  }

  onNewRuleTitle(event: Event): void {
    this.newRuleTitle.set((event.target as HTMLInputElement).value);
  }

  onNewRuleGlobs(event: Event): void {
    this.newRuleGlobs.set((event.target as HTMLInputElement).value);
  }

  onNewRuleContent(event: Event): void {
    this.newRuleContent.set((event.target as HTMLTextAreaElement).value);
  }

  async addUserRule(): Promise<void> {
    if (!this.ai) {
      return;
    }
    const title = this.newRuleTitle().trim();
    const content = this.newRuleContent().trim();
    if (!title || !content) {
      return;
    }
    const globs = this.newRuleGlobs()
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    const next: UserRuleEntry = {
      id: `user-rule-${Date.now()}`,
      title,
      content,
      globs,
      enabled: true,
    };
    await this.ai.saveUserRules([...this.ai.userRules(), next]);
    this.newRuleTitle.set('');
    this.newRuleGlobs.set('');
    this.newRuleContent.set('');
  }

  async toggleUserRule(ruleId: string): Promise<void> {
    if (!this.ai) {
      return;
    }
    const updated = this.ai
      .userRules()
      .map((r) => (r.id === ruleId ? { ...r, enabled: !r.enabled } : r));
    await this.ai.saveUserRules(updated);
  }

  async deleteUserRule(ruleId: string): Promise<void> {
    if (!this.ai) {
      return;
    }
    await this.ai.saveUserRules(this.ai.userRules().filter((r) => r.id !== ruleId));
  }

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
