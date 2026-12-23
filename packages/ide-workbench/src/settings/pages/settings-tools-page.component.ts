import { Component, OnInit, inject, input, signal } from '@angular/core';
import { UserRuleEntry } from '../../ai/ai.models';
import { AiAssistantService } from '../../ai/ai.service';
import { AiProviderKind, DefaultShellKind, TerminalCursorShape } from '../settings.models';
import { SettingsStoreService } from '../settings-store.service';
import { SettingsCollabSectionComponent } from './settings-collab-section.component';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';

@Component({
  selector: 'dc-settings-tools-page',
  imports: [SettingsCollabSectionComponent],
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
      <dc-settings-collab-section [searchQuery]="searchQuery()" />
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
    const defaultShell = (event.target as HTMLSelectElement).value as DefaultShellKind;
    this.store.patchLanguagesAndTools({ defaultShell });
  }
  onCursorChange(event: Event): void {
    const terminalCursorShape = (event.target as HTMLSelectElement).value as TerminalCursorShape;
    this.store.patchLanguagesAndTools({ terminalCursorShape });
  }
  onAiProviderChange(event: Event): void {
    const aiDefaultProvider = (event.target as HTMLSelectElement).value as AiProviderKind;
    this.store.patchLanguagesAndTools({ aiDefaultProvider });
  }
  onInlineAiChange(event: Event): void {
    const aiInlineCompletionEnabled = (event.target as HTMLInputElement).checked;
    this.store.patchLanguagesAndTools({ aiInlineCompletionEnabled });
  }
}
