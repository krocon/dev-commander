import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { ActiveRuleEntry, MemoryProposal, ProjectMemoryNote, UserRuleEntry } from './ai.models';
import { AiAssistantService, formatContextTokens } from './ai.service';

export type ContextDrawerTab = 'rules' | 'memory';

@Component({
  selector: 'dc-context-rules-memory-drawer',
  imports: [DcIconComponent],
  host: {
    class: 'dc-ctx-drawer-host',
  },
  template: `
    <section class="dc-ctx-drawer" aria-label="Active Rules and Project Memory Inspector">
      <div class="dc-ctx-drawer-head">
        <div class="dc-ctx-tabs" role="tablist" aria-label="Context inspector tabs">
          <button
            type="button"
            role="tab"
            class="dc-ctx-tab"
            [class.active]="activeTab() === 'rules'"
            [attr.aria-selected]="activeTab() === 'rules'"
            (click)="activeTab.set('rules')"
          >
            Active Rules ({{ ai.activeRulesReport().rules.length }})
            <span class="dc-ctx-pill">{{ formatTokens(ai.activeRulesReport().totalTokens) }}</span>
          </button>
          <button
            type="button"
            role="tab"
            class="dc-ctx-tab"
            [class.active]="activeTab() === 'memory'"
            [attr.aria-selected]="activeTab() === 'memory'"
            (click)="activeTab.set('memory')"
          >
            Project Memory ({{ ai.projectMemories().length }})
            @if (ai.pendingMemoryProposals().length > 0) {
              <span class="dc-ctx-pill dc-ctx-pill-warn">
                {{ ai.pendingMemoryProposals().length }} pending
              </span>
            }
          </button>
        </div>
        <div class="dc-ctx-head-actions">
          <button
            type="button"
            class="dc-ctx-btn"
            aria-label="Refresh active rules and project memory"
            (click)="refresh()"
          >
            <dc-icon name="refresh" [size]="11" />
          </button>
          <button
            type="button"
            class="dc-ctx-btn"
            aria-label="Close rules and memory inspector"
            (click)="closed.emit()"
          >
            <dc-icon name="close" [size]="11" />
          </button>
        </div>
      </div>

      @if (activeTab() === 'rules') {
        <div class="dc-ctx-body" role="tabpanel" aria-label="Active rules list">
          <div class="dc-ctx-summary">
            <span>
              {{ ai.activeRulesReport().rules.length }} active rule(s) in current prompt ({{
                formatTokens(ai.activeRulesReport().totalTokens)
              }})
            </span>
            <button type="button" class="dc-ctx-btn" (click)="showUserRuleForm.update((v) => !v)">
              {{ showUserRuleForm() ? 'Cancel' : '+ User Rule' }}
            </button>
          </div>

          @if (showUserRuleForm()) {
            <div class="dc-ctx-form">
              <input
                type="text"
                class="dc-ctx-input"
                placeholder="Rule title (e.g. Strict TypeScript)"
                aria-label="User rule title"
                [value]="userRuleTitle()"
                (input)="onUserRuleTitle($event)"
              />
              <input
                type="text"
                class="dc-ctx-input"
                placeholder="Optional globs (comma-separated, e.g. **/*.ts, **/*.rs)"
                aria-label="User rule glob filter"
                [value]="userRuleGlobs()"
                (input)="onUserRuleGlobs($event)"
              />
              <textarea
                rows="3"
                class="dc-ctx-textarea"
                placeholder="Instruction applied globally across all workspaces..."
                aria-label="User rule content"
                [value]="userRuleContent()"
                (input)="onUserRuleContent($event)"
              ></textarea>
              <div class="dc-ctx-form-actions">
                <button
                  type="button"
                  class="dc-ctx-btn dc-ctx-btn-primary"
                  [disabled]="!userRuleTitle().trim() || !userRuleContent().trim()"
                  (click)="addUserRule()"
                >
                  Save User Rule
                </button>
              </div>
            </div>
          }

          @for (rule of ai.activeRulesReport().rules; track rule.id) {
            <div class="dc-ctx-card" data-testid="active-rule-item">
              <div class="dc-ctx-card-top">
                <span class="dc-ctx-badge">{{ sourceBadge(rule) }}</span>
                <strong class="dc-ctx-card-title">{{ rule.path }}</strong>
                <span class="dc-ctx-pill">{{ formatTokens(rule.tokenEstimate) }}</span>
                @if (rule.sourceKind === 'userGlobal') {
                  <button
                    type="button"
                    class="dc-ctx-btn"
                    [attr.aria-label]="'Delete user rule ' + rule.title"
                    (click)="deleteUserRule(rule.id)"
                  >
                    <dc-icon name="trash" [size]="11" />
                  </button>
                }
                <button type="button" class="dc-ctx-btn" (click)="toggleRulePreview(rule.id)">
                  {{ expandedRuleId() === rule.id ? 'Hide' : 'Preview' }}
                </button>
              </div>
              <div class="dc-ctx-meta">
                <span>{{ rule.matchReason }}</span>
                @if (rule.matchedGlob) {
                  <span class="dc-ctx-mono">glob: {{ rule.matchedGlob }}</span>
                }
                @if (rule.truncated) {
                  <span class="dc-ctx-warn">Truncated</span>
                }
              </div>
              @if (expandedRuleId() === rule.id) {
                <pre class="dc-ctx-pre">{{ rule.content }}</pre>
              }
            </div>
          }
          @if (ai.activeRulesReport().rules.length === 0) {
            <div class="dc-ctx-empty">
              No active rules found. Add AGENTS.md, .cursor/rules/*.mdc, .github/instructions/*, or
              a User Rule.
            </div>
          }
        </div>
      } @else {
        <div class="dc-ctx-body" role="tabpanel" aria-label="Project memory notes">
          <div class="dc-ctx-summary">
            <span>Markdown notes in <code>.dc/memory/</code> (transparent, user-confirmed)</span>
            <button
              type="button"
              class="dc-ctx-btn"
              data-testid="memory-new-btn"
              (click)="startNewMemory()"
            >
              + New Note
            </button>
          </div>

          <!-- Pending Agent Memory Proposals (never written silently!) -->
          @for (prop of ai.pendingMemoryProposals(); track prop.id) {
            <div class="dc-ctx-card dc-ctx-card-proposal" data-testid="memory-proposal-card">
              <div class="dc-ctx-card-top">
                <span class="dc-ctx-badge dc-ctx-badge-warn">Proposed by Agent</span>
                <strong class="dc-ctx-card-title">{{ prop.title }}</strong>
                <span class="dc-ctx-mono">.dc/memory/{{ prop.suggestedSlug }}.md</span>
              </div>
              <div class="dc-ctx-meta">{{ prop.rationale }}</div>
              <pre class="dc-ctx-pre">{{ prop.content }}</pre>
              <div class="dc-ctx-form-actions">
                <button
                  type="button"
                  class="dc-ctx-btn dc-ctx-btn-primary"
                  data-testid="memory-proposal-confirm"
                  (click)="confirmProposal(prop)"
                >
                  Confirm &amp; Save to .dc/memory/
                </button>
                <button
                  type="button"
                  class="dc-ctx-btn"
                  data-testid="memory-proposal-dismiss"
                  (click)="ai.dismissMemoryProposal(prop.id)"
                >
                  Dismiss
                </button>
              </div>
            </div>
          }

          @if (showMemoryForm()) {
            <div class="dc-ctx-form" data-testid="memory-editor-form">
              <input
                type="text"
                class="dc-ctx-input"
                placeholder="Memory title (e.g. Testing Guidelines)"
                aria-label="Memory note title"
                data-testid="memory-title-input"
                [value]="memTitle()"
                (input)="onMemTitle($event)"
              />
              <input
                type="text"
                class="dc-ctx-input"
                placeholder="Tags (comma-separated)"
                aria-label="Memory note tags"
                [value]="memTags()"
                (input)="onMemTags($event)"
              />
              <textarea
                rows="4"
                class="dc-ctx-textarea"
                placeholder="Markdown note saved to .dc/memory/<slug>.md..."
                aria-label="Memory note markdown content"
                data-testid="memory-content-input"
                [value]="memContent()"
                (input)="onMemContent($event)"
              ></textarea>
              <div class="dc-ctx-form-actions">
                <button
                  type="button"
                  class="dc-ctx-btn dc-ctx-btn-primary"
                  data-testid="memory-save-btn"
                  [disabled]="!memTitle().trim() || !memContent().trim()"
                  (click)="saveMemory()"
                >
                  {{ editingSlug() ? 'Update Note' : 'Save Note' }}
                </button>
                <button type="button" class="dc-ctx-btn" (click)="cancelMemoryEdit()">
                  Cancel
                </button>
              </div>
            </div>
          }

          @for (note of ai.projectMemories(); track note.slug) {
            <div class="dc-ctx-card" data-testid="memory-note-item">
              <div class="dc-ctx-card-top">
                <span class="dc-ctx-badge">{{ note.source }}</span>
                <strong class="dc-ctx-card-title">{{ note.title }}</strong>
                <span class="dc-ctx-pill">{{ formatTokens(note.tokenEstimate) }}</span>
                <button type="button" class="dc-ctx-btn" (click)="editMemory(note)">Edit</button>
                <button
                  type="button"
                  class="dc-ctx-btn"
                  [attr.aria-label]="'Delete memory ' + note.title"
                  (click)="deleteMemory(note.slug)"
                >
                  <dc-icon name="trash" [size]="11" />
                </button>
              </div>
              <div class="dc-ctx-meta">
                <span class="dc-ctx-mono">{{ note.relPath }}</span>
                @if (note.tags.length > 0) {
                  <span>tags: {{ note.tags.join(', ') }}</span>
                }
              </div>
              <pre class="dc-ctx-pre">{{ note.content }}</pre>
            </div>
          }
          @if (ai.projectMemories().length === 0 && ai.pendingMemoryProposals().length === 0) {
            <div class="dc-ctx-empty">
              No project memory notes yet. Click "+ New Note" or confirm an agent suggestion.
            </div>
          }
        </div>
      }
    </section>
  `,
  styles: `
    :host {
      display: block;
    }

    .dc-ctx-drawer {
      border-bottom: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      max-height: 290px;
      display: flex;
      flex-direction: column;
    }

    .dc-ctx-drawer-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 4px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-header);
    }

    .dc-ctx-tabs {
      display: flex;
      align-items: center;
      gap: 4px;
    }

    .dc-ctx-tab {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      padding: 3px 8px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-ctx-tab.active {
      background: var(--dc-bg-surface);
      border-color: var(--dc-accent);
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-ctx-head-actions,
    .dc-ctx-form-actions {
      display: flex;
      align-items: center;
      gap: 5px;
    }

    .dc-ctx-body {
      overflow-y: auto;
      padding: 8px;
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-ctx-summary {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      color: var(--dc-text-muted);
    }

    .dc-ctx-card {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      padding: 6px 8px;
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-ctx-card-proposal {
      border-color: var(--dc-warning);
    }

    .dc-ctx-card-top {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-ctx-card-title {
      font-size: 11px;
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dc-ctx-badge {
      padding: 1px 5px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-ctx-badge-warn {
      border-color: var(--dc-warning);
      color: var(--dc-warning);
    }

    .dc-ctx-pill {
      padding: 1px 5px;
      border-radius: 99px;
      background: var(--dc-bg-surface-alt);
      font-size: 10px;
      color: var(--dc-text-muted);
      margin-left: auto;
    }

    .dc-ctx-pill-warn {
      color: var(--dc-warning);
    }

    .dc-ctx-meta {
      display: flex;
      align-items: center;
      gap: 8px;
      flex-wrap: wrap;
      font-size: 10.5px;
      color: var(--dc-text-muted);
    }

    .dc-ctx-mono {
      font-family: var(--dc-font-mono);
      font-size: 10.5px;
    }

    .dc-ctx-warn {
      color: var(--dc-warning);
      font-weight: 600;
    }

    .dc-ctx-pre {
      margin: 2px 0 0;
      padding: 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      font-family: var(--dc-font-mono);
      font-size: 10.5px;
      white-space: pre-wrap;
      word-break: break-word;
      max-height: 110px;
      overflow-y: auto;
    }

    .dc-ctx-form {
      display: flex;
      flex-direction: column;
      gap: 5px;
      padding: 6px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
    }

    .dc-ctx-input,
    .dc-ctx-textarea {
      width: 100%;
      box-sizing: border-box;
      padding: 4px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
    }

    .dc-ctx-textarea {
      font-family: var(--dc-font-mono);
      resize: vertical;
    }

    .dc-ctx-btn {
      padding: 2px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-ctx-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-ctx-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-ctx-empty {
      color: var(--dc-text-muted);
      padding: 8px 4px;
    }
  `,
})
export class ContextRulesMemoryDrawerComponent {
  protected readonly ai = inject(AiAssistantService);

  readonly initialTab = input<ContextDrawerTab>('rules');
  readonly referencedPaths = input<readonly string[]>([]);
  readonly closed = output<void>();

  readonly activeTab = signal<ContextDrawerTab>('rules');
  readonly expandedRuleId = signal<string | null>(null);

  // User-wide rule form
  readonly showUserRuleForm = signal<boolean>(false);
  readonly userRuleTitle = signal<string>('');
  readonly userRuleGlobs = signal<string>('');
  readonly userRuleContent = signal<string>('');

  // Project memory form
  readonly showMemoryForm = signal<boolean>(false);
  readonly editingSlug = signal<string | null>(null);
  readonly memTitle = signal<string>('');
  readonly memTags = signal<string>('');
  readonly memContent = signal<string>('');

  readonly totalTokensLabel = computed(() =>
    formatContextTokens(this.ai.activeRulesReport().totalTokens),
  );

  constructor() {
    effect(() => {
      this.activeTab.set(this.initialTab());
    });
  }

  ngOnInit(): void {
    this.activeTab.set(this.initialTab());
    this.refresh();
  }

  protected formatTokens(tokens: number): string {
    return formatContextTokens(tokens);
  }

  protected sourceBadge(rule: ActiveRuleEntry): string {
    switch (rule.sourceKind) {
      case 'userGlobal':
        return 'User Settings';
      case 'agentsMd':
        return 'AGENTS.md';
      case 'claudeMd':
        return 'CLAUDE.md';
      case 'geminiMd':
        return 'GEMINI.md';
      case 'cursorRules':
        return '.cursorrules';
      case 'cursorRuleFile':
        return '.cursor/rules';
      case 'copilotInstructions':
        return 'copilot-instructions';
      case 'gitHubInstructions':
        return '.github/instructions';
    }
  }

  protected refresh(): void {
    void this.ai.refreshActiveRules(this.referencedPaths());
    void this.ai.loadUserRules();
    void this.ai.refreshProjectMemories();
  }

  protected toggleRulePreview(id: string): void {
    this.expandedRuleId.update((cur) => (cur === id ? null : id));
  }

  protected onUserRuleTitle(e: Event): void {
    this.userRuleTitle.set((e.target as HTMLInputElement).value);
  }

  protected onUserRuleGlobs(e: Event): void {
    this.userRuleGlobs.set((e.target as HTMLInputElement).value);
  }

  protected onUserRuleContent(e: Event): void {
    this.userRuleContent.set((e.target as HTMLTextAreaElement).value);
  }

  protected async addUserRule(): Promise<void> {
    const title = this.userRuleTitle().trim();
    const content = this.userRuleContent().trim();
    if (!title || !content) {
      return;
    }
    const globs = this.userRuleGlobs()
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    const next: UserRuleEntry = {
      id: `u-${Date.now()}`,
      title,
      content,
      globs,
      enabled: true,
    };
    await this.ai.saveUserRules([...this.ai.userRules(), next]);
    this.userRuleTitle.set('');
    this.userRuleGlobs.set('');
    this.userRuleContent.set('');
    this.showUserRuleForm.set(false);
  }

  protected async deleteUserRule(ruleId: string): Promise<void> {
    const rawId = ruleId.replace(/^user-rule:/, '');
    await this.ai.saveUserRules(this.ai.userRules().filter((r) => r.id !== rawId));
  }

  protected startNewMemory(): void {
    this.editingSlug.set(null);
    this.memTitle.set('');
    this.memTags.set('');
    this.memContent.set('');
    this.showMemoryForm.set(true);
  }

  protected editMemory(note: ProjectMemoryNote): void {
    this.editingSlug.set(note.slug);
    this.memTitle.set(note.title);
    this.memTags.set(note.tags.join(', '));
    this.memContent.set(note.content);
    this.showMemoryForm.set(true);
  }

  protected cancelMemoryEdit(): void {
    this.showMemoryForm.set(false);
    this.editingSlug.set(null);
  }

  protected onMemTitle(e: Event): void {
    this.memTitle.set((e.target as HTMLInputElement).value);
  }

  protected onMemTags(e: Event): void {
    this.memTags.set((e.target as HTMLInputElement).value);
  }

  protected onMemContent(e: Event): void {
    this.memContent.set((e.target as HTMLTextAreaElement).value);
  }

  protected async saveMemory(): Promise<void> {
    const title = this.memTitle().trim();
    const content = this.memContent().trim();
    if (!title || !content) {
      return;
    }
    const tags = this.memTags()
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    const saved = await this.ai.saveProjectMemory({
      slug: this.editingSlug(),
      title,
      content,
      tags,
      source: 'user',
    });
    if (saved) {
      this.showMemoryForm.set(false);
      this.editingSlug.set(null);
    }
  }

  protected async confirmProposal(prop: MemoryProposal): Promise<void> {
    await this.ai.confirmMemoryProposal(prop.id);
  }

  protected async deleteMemory(slug: string): Promise<void> {
    await this.ai.deleteProjectMemory(slug);
  }
}
