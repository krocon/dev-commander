import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import {
  LanguageId,
  LiveTemplateRegistryService,
  RegisteredLiveTemplate,
  previewSnippetExpanded,
} from '@dev-commander/super-editor';
import { LspService } from '../../lsp/lsp.service';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

const TEMPLATE_SCOPE_LANGUAGES: readonly { readonly id: LanguageId; readonly label: string }[] = [
  { id: 'typeScript', label: 'TypeScript' },
  { id: 'javaScript', label: 'JavaScript' },
  { id: 'rust', label: 'Rust' },
  { id: 'python', label: 'Python' },
  { id: 'java', label: 'Java' },
  { id: 'sql', label: 'SQL' },
  { id: 'html', label: 'HTML' },
  { id: 'css', label: 'CSS' },
];

@Component({
  selector: 'dc-settings-live-templates-page',
  template: `
    <div class="dc-page">
      <div class="dc-row-inline">
        <label class="dc-sr-only" for="dc-lt-search">Search live templates</label>
        <input
          id="dc-lt-search"
          type="search"
          class="dc-input dc-input-grow"
          placeholder="Search live templates (forof, psvm, pytest, rfn)..."
          [value]="filterQuery()"
          (input)="filterQuery.set($any($event.target).value)"
        />
        <button type="button" class="dc-btn-primary dc-btn-compact" (click)="startNewTemplate()">
          New Template
        </button>
        <button
          type="button"
          class="dc-btn-subtle dc-btn-compact"
          [disabled]="!selectedTemplate()"
          (click)="duplicateSelected()"
        >
          Duplicate
        </button>
        <button
          type="button"
          class="dc-btn-subtle dc-btn-compact"
          [disabled]="selectedTemplate()?.source !== 'user'"
          (click)="deleteSelected()"
        >
          Delete
        </button>
      </div>

      <div class="dc-lt-split">
        <div class="dc-lt-list" role="listbox" aria-label="Live templates">
          @for (tpl of filteredTemplates(); track tpl.trigger + ':' + tpl.source) {
            <button
              type="button"
              role="option"
              class="dc-lt-row"
              [class.active]="selectedTrigger() === tpl.trigger"
              [attr.aria-selected]="selectedTrigger() === tpl.trigger"
              (click)="selectTemplate(tpl)"
            >
              <span class="dc-lt-trigger">{{ tpl.trigger }}</span>
              <span class="dc-lt-desc">{{ tpl.description }}</span>
              <span class="dc-lt-badge">{{ tpl.source }}</span>
            </button>
          }
        </div>

        <div class="dc-lt-editor">
          <div class="dc-row-inline">
            <label class="dc-label-inline" for="dc-lt-trigger-input">Abbreviation:</label>
            <input
              id="dc-lt-trigger-input"
              type="text"
              class="dc-input dc-input-grow"
              [value]="editTrigger()"
              (input)="editTrigger.set($any($event.target).value)"
            />
          </div>

          <div class="dc-row-inline">
            <label class="dc-label-inline" for="dc-lt-desc-input">Description:</label>
            <input
              id="dc-lt-desc-input"
              type="text"
              class="dc-input dc-input-grow"
              [value]="editDescription()"
              (input)="editDescription.set($any($event.target).value)"
            />
          </div>

          <div class="dc-field-stack">
            <label class="dc-section-title" for="dc-lt-body-input">
              Template Body (supports $1, &#36;&#123;1:default&#125;, $0)
            </label>
            <textarea
              id="dc-lt-body-input"
              class="dc-textarea dc-mono-area"
              rows="5"
              [value]="editBody()"
              (input)="editBody.set($any($event.target).value)"
            ></textarea>
          </div>

          <div class="dc-field-stack">
            <span class="dc-section-title">Applicable Languages</span>
            <div class="dc-row-inline">
              @for (lang of scopeLanguages; track lang.id) {
                <label class="dc-checkbox-label">
                  <input
                    type="checkbox"
                    [checked]="editLanguages().includes(lang.id)"
                    (change)="toggleEditLanguage(lang.id, $event)"
                  />
                  <span>{{ lang.label }}</span>
                </label>
              }
            </div>
          </div>

          <div class="dc-field-stack">
            <span class="dc-section-title">Expanded Preview</span>
            <pre class="dc-preview-code">{{ expandedPreview() }}</pre>
          </div>

          <div class="dc-row-inline">
            <button
              type="button"
              class="dc-btn-primary dc-btn-compact"
              (click)="saveEditedTemplate()"
            >
              Save Template
            </button>
            @if (feedback(); as msg) {
              <span class="dc-help" role="status" aria-live="polite">{{ msg }}</span>
            }
          </div>
        </div>
      </div>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-lt-split {
        display: grid;
        grid-template-columns: minmax(190px, 240px) minmax(0, 1fr);
        gap: 12px;
        min-height: 310px;
      }
      .dc-lt-list {
        border: 1px solid var(--dc-border);
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-surface);
        overflow-y: auto;
        max-height: 360px;
        display: flex;
        flex-direction: column;
      }
      .dc-lt-row {
        display: grid;
        grid-template-columns: auto minmax(0, 1fr) auto;
        gap: 6px;
        align-items: center;
        padding: 6px 8px;
        border: 0;
        border-bottom: 1px solid var(--dc-border-subtle);
        background: transparent;
        color: var(--dc-text);
        font: inherit;
        text-align: left;
        cursor: pointer;
      }
      .dc-lt-row:hover {
        background: var(--dc-bg-hover);
      }
      .dc-lt-row.active {
        background: var(--dc-accent-subtle);
      }
      .dc-lt-trigger {
        font-family: var(--dc-font-mono);
        font-weight: 600;
        font-size: 11px;
      }
      .dc-lt-desc {
        font-size: 11px;
        color: var(--dc-text-muted);
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
      }
      .dc-lt-badge {
        font-size: 10px;
        padding: 1px 5px;
        border-radius: 3px;
        border: 1px solid var(--dc-border);
        color: var(--dc-text-muted);
      }
      .dc-lt-editor {
        display: flex;
        flex-direction: column;
        gap: 8px;
      }
      .dc-mono-area {
        font-family: var(--dc-font-mono);
        font-size: 11px;
        padding: 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        resize: vertical;
      }
      .dc-preview-code {
        margin: 0;
        padding: 8px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        font-family: var(--dc-font-mono);
        font-size: 11px;
        white-space: pre-wrap;
      }
    `,
  ],
})
export class SettingsLiveTemplatesPageComponent implements OnInit {
  private readonly registry = inject(LiveTemplateRegistryService);
  private readonly lsp = inject(LspService);

  readonly searchQuery = input('');
  readonly scopeLanguages = TEMPLATE_SCOPE_LANGUAGES;
  readonly filterQuery = signal('');
  readonly selectedTrigger = signal('');
  readonly editTrigger = signal('');
  readonly editDescription = signal('');
  readonly editBody = signal('');
  readonly editLanguages = signal<readonly LanguageId[]>(['typeScript', 'javaScript']);
  readonly feedback = signal<string | null>(null);

  readonly filteredTemplates = computed(() => {
    const q = (this.filterQuery().trim() || this.searchQuery().trim()).toLowerCase();
    const list = this.registry.allTemplates();
    if (!q) return list;
    return list.filter(
      (t) =>
        t.trigger.toLowerCase().includes(q) ||
        t.description.toLowerCase().includes(q) ||
        t.languages.some((l) => l.toLowerCase().includes(q)),
    );
  });

  readonly selectedTemplate = computed(
    () => this.registry.allTemplates().find((t) => t.trigger === this.selectedTrigger()) ?? null,
  );

  readonly expandedPreview = computed(() => previewSnippetExpanded(this.editBody()));

  ngOnInit(): void {
    const first = this.registry.allTemplates()[0];
    if (first) {
      this.selectTemplate(first);
    }
  }

  selectTemplate(tpl: RegisteredLiveTemplate): void {
    this.selectedTrigger.set(tpl.trigger);
    this.editTrigger.set(tpl.trigger);
    this.editDescription.set(tpl.description);
    this.editBody.set(tpl.body);
    this.editLanguages.set([...tpl.languages]);
    this.feedback.set(null);
  }

  startNewTemplate(): void {
    this.selectedTrigger.set('');
    this.editTrigger.set('myTpl');
    this.editDescription.set('Custom live template');
    this.editBody.set('const ${1:name} = ${2:value};$0');
    this.editLanguages.set(['typeScript', 'javaScript']);
    this.feedback.set(null);
  }

  duplicateSelected(): void {
    const cur = this.selectedTemplate();
    if (!cur) return;
    this.selectedTrigger.set('');
    this.editTrigger.set(`${cur.trigger}_copy`);
    this.editDescription.set(`${cur.description} (Copy)`);
    this.editBody.set(cur.body);
    this.editLanguages.set([...cur.languages]);
    this.feedback.set('Edit copy and click Save Template.');
  }

  toggleEditLanguage(lang: LanguageId, event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    this.editLanguages.update((prev) =>
      checked ? Array.from(new Set([...prev, lang])) : prev.filter((l) => l !== lang),
    );
  }

  async saveEditedTemplate(): Promise<void> {
    const trigger = this.editTrigger().trim();
    if (!trigger) {
      this.feedback.set('Abbreviation cannot be empty.');
      return;
    }
    const langs = this.editLanguages();
    this.registry.upsertUserTemplate({
      trigger,
      description: this.editDescription().trim() || trigger,
      body: this.editBody(),
      languages: langs.length > 0 ? langs : ['typeScript'],
      enabled: true,
    });
    this.selectedTrigger.set(trigger);
    await this.persistUserTemplates();
    this.feedback.set(`Saved template "${trigger}".`);
  }

  async deleteSelected(): Promise<void> {
    const cur = this.selectedTemplate();
    if (!cur || cur.source !== 'user') return;
    this.registry.removeUserTemplate(cur.trigger);
    await this.persistUserTemplates();
    this.feedback.set(`Deleted user template "${cur.trigger}".`);
    const next = this.registry.allTemplates()[0];
    if (next) this.selectTemplate(next);
  }

  private async persistUserTemplates(): Promise<void> {
    const userOnly = this.registry
      .allTemplates()
      .filter((t) => t.source === 'user')
      .map((t) => ({
        trigger: t.trigger,
        description: t.description,
        body: t.body,
        languages: [...t.languages],
        source: 'user' as const,
        enabled: t.enabled,
      }));
    await this.lsp.saveLiveTemplates(userOnly);
  }
}
