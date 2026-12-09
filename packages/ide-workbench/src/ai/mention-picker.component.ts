import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import { DcIconComponent, DcIconName } from '@dev-commander/ui-kit';
import { MentionCandidate, MentionKind, ResolveMentionRequest } from './ai.models';
import { AiAssistantService } from './ai.service';

export interface MentionCategoryOption {
  readonly kind: MentionKind;
  readonly tag: string;
  readonly aliases: readonly string[];
  readonly label: string;
  readonly description: string;
  readonly icon: DcIconName;
  readonly needsTargetPicker: boolean;
  readonly needsUrlPrompt?: boolean;
}

export const MENTION_CATEGORIES: readonly MentionCategoryOption[] = [
  {
    kind: 'file',
    tag: '@file',
    aliases: ['@datei', 'file', 'datei'],
    label: '@file / @datei',
    description: 'Attach real file content (live buffer or disk)',
    icon: 'file-code',
    needsTargetPicker: true,
  },
  {
    kind: 'folder',
    tag: '@folder',
    aliases: ['@ordner', 'folder', 'ordner'],
    label: '@folder / @ordner',
    description: 'Attach directory tree & bounded previews',
    icon: 'folder',
    needsTargetPicker: true,
  },
  {
    kind: 'symbol',
    tag: '@symbol',
    aliases: ['symbol', 'function', 'class'],
    label: '@symbol',
    description: 'Attach indexed symbol definition from dc-index',
    icon: 'code',
    needsTargetPicker: true,
  },
  {
    kind: 'selection',
    tag: '@selection',
    aliases: ['@selektion', 'selection', 'selektion'],
    label: '@selection / @selektion',
    description: 'Attach active editor selection with line numbers',
    icon: 'edit',
    needsTargetPicker: false,
  },
  {
    kind: 'openTabs',
    tag: '@open-tabs',
    aliases: ['@offene-tabs', 'open-tabs', 'offene-tabs', 'tabs'],
    label: '@open-tabs / @offene-tabs',
    description: 'Attach all open editor buffers (including unsaved)',
    icon: 'layers',
    needsTargetPicker: false,
  },
  {
    kind: 'gitDiff',
    tag: '@git-diff',
    aliases: ['git-diff', 'diff', 'git'],
    label: '@git-diff',
    description: 'Attach working tree, staged, or branch diff',
    icon: 'git-branch',
    needsTargetPicker: true,
  },
  {
    kind: 'commit',
    tag: '@commit',
    aliases: ['commit', 'git-commit'],
    label: '@commit',
    description: 'Attach commit metadata and diff',
    icon: 'git-commit',
    needsTargetPicker: true,
  },
  {
    kind: 'problems',
    tag: '@problems',
    aliases: ['problems', 'diagnostics', 'errors', 'fehler'],
    label: '@problems',
    description: 'Attach live LSP diagnostics and errors',
    icon: 'warning',
    needsTargetPicker: false,
  },
  {
    kind: 'terminal',
    tag: '@terminal',
    aliases: ['terminal', 'console', 'shell'],
    label: '@terminal',
    description: 'Attach recent integrated terminal output',
    icon: 'terminal',
    needsTargetPicker: false,
  },
  {
    kind: 'testFailures',
    tag: '@test-failures',
    aliases: ['@test-fehler', 'test-failures', 'test-fehler', 'tests'],
    label: '@test-failures / @test-fehler',
    description: 'Attach latest failed test cases & stack traces',
    icon: 'check-circle',
    needsTargetPicker: false,
  },
  {
    kind: 'url',
    tag: '@url',
    aliases: ['url', 'web', 'docs', 'https'],
    label: '@url',
    description: 'Fetch HTTPS documentation page (SSRF-protected)',
    icon: 'globe',
    needsTargetPicker: false,
    needsUrlPrompt: true,
  },
  {
    kind: 'image',
    tag: '@image',
    aliases: ['@bild', 'image', 'bild', 'screenshot'],
    label: '@image / @bild',
    description: 'Attach workspace image (or paste/drop image)',
    icon: 'file-image',
    needsTargetPicker: true,
  },
  {
    kind: 'mcpResource',
    tag: '@mcp',
    aliases: ['mcp', 'resource'],
    label: '@mcp',
    description: 'Attach an MCP server resource',
    icon: 'puzzle',
    needsTargetPicker: true,
  },
];

function fuzzyMatchQuery(text: string, query: string): boolean {
  const q = query.trim().toLowerCase().replace(/^@/, '');
  if (!q) {
    return true;
  }
  const hay = text.toLowerCase();
  if (hay.includes(q)) {
    return true;
  }
  let idx = 0;
  for (const ch of q) {
    const pos = hay.indexOf(ch, idx);
    if (pos < 0) {
      return false;
    }
    idx = pos + 1;
  }
  return true;
}

@Component({
  selector: 'dc-mention-picker',
  imports: [DcIconComponent],
  host: {
    class: 'dc-mention-picker-host',
  },
  template: `
    @if (open()) {
      <div
        class="dc-mp-popup"
        [attr.id]="listboxId()"
        role="listbox"
        [attr.aria-label]="
          selectedCategory()
            ? 'Select ' + selectedCategory()!.label + ' target'
            : 'Attach context mention'
        "
      >
        <div class="dc-mp-header">
          <span class="dc-mp-title">
            @if (selectedCategory(); as cat) {
              <span>{{ cat.label }}</span>
              <span class="dc-mp-hint">Type to filter, Enter/Tab to attach, Esc to go back</span>
            } @else {
              <span>&#64;-Mentions</span>
              <span class="dc-mp-hint">Arrow keys + Enter/Tab, Esc to close</span>
            }
          </span>
          @if (selectedCategory()) {
            <button
              type="button"
              class="dc-mp-back-btn"
              (click)="resetCategory()"
              aria-label="Back to mention categories"
            >
              Back
            </button>
          }
        </div>

        @if (selectedCategory(); as cat) {
          @if (cat.needsUrlPrompt) {
            <div class="dc-mp-url-row">
              <input
                type="url"
                class="dc-mp-url-input"
                placeholder="https://docs.example.com/guide"
                aria-label="HTTPS URL to attach"
                [value]="urlDraft()"
                (input)="onUrlInput($event)"
                (keydown)="onUrlKeydown($event)"
              />
              <button
                type="button"
                class="dc-mp-attach-btn"
                [disabled]="!urlDraft().trim().startsWith('https://')"
                (click)="submitUrl()"
              >
                Attach HTTPS
              </button>
            </div>
          } @else {
            @if (loadingCandidates()) {
              <div class="dc-mp-empty">Searching workspace candidates...</div>
            } @else if (candidates().length === 0) {
              <div class="dc-mp-empty">
                No candidates matched "{{ targetQuery() }}".
                @if (targetQuery().trim()) {
                  <button
                    type="button"
                    class="dc-mp-attach-btn"
                    (click)="selectDirectTarget(cat.kind, targetQuery().trim())"
                  >
                    Attach "{{ targetQuery().trim() }}"
                  </button>
                }
              </div>
            } @else {
              <div class="dc-mp-list">
                @for (cand of candidates(); track cand.target; let idx = $index) {
                  <button
                    type="button"
                    role="option"
                    class="dc-mp-option"
                    [id]="optionId(idx)"
                    [class.active]="idx === activeIndex()"
                    [attr.aria-selected]="idx === activeIndex()"
                    (mouseenter)="activeIndex.set(idx)"
                    (mousedown)="$event.preventDefault()"
                    (click)="pickCandidate(cand)"
                  >
                    <dc-icon [name]="cat.icon" [size]="12" />
                    <span class="dc-mp-opt-label">{{ cand.label }}</span>
                    <span class="dc-mp-opt-detail">{{ cand.detail }}</span>
                  </button>
                }
              </div>
            }
          }
        } @else {
          <div class="dc-mp-list">
            @for (cat of filteredCategories(); track cat.kind; let idx = $index) {
              <button
                type="button"
                role="option"
                class="dc-mp-option"
                [id]="optionId(idx)"
                [class.active]="idx === activeIndex()"
                [attr.aria-selected]="idx === activeIndex()"
                (mouseenter)="activeIndex.set(idx)"
                (mousedown)="$event.preventDefault()"
                (click)="pickCategory(cat)"
              >
                <dc-icon [name]="cat.icon" [size]="12" />
                <span class="dc-mp-opt-label">{{ cat.label }}</span>
                <span class="dc-mp-opt-detail">{{ cat.description }}</span>
              </button>
            }
            @if (filteredCategories().length === 0) {
              <div class="dc-mp-empty">No matching &#64;-mention for "{{ filterQuery() }}"</div>
            }
          </div>
        }
      </div>
    }
  `,
  styles: `
    :host {
      display: block;
      position: relative;
    }

    .dc-mp-popup {
      position: absolute;
      left: 0;
      right: 0;
      bottom: calc(100% + 4px);
      z-index: 40;
      max-height: 260px;
      display: flex;
      flex-direction: column;
      border: 1px solid var(--dc-border-strong);
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-popup);
      color: var(--dc-text);
      box-shadow: var(--dc-shadow-md);
      overflow: hidden;
    }

    .dc-mp-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 5px 8px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      font-size: 11px;
    }

    .dc-mp-title {
      display: flex;
      align-items: center;
      gap: 8px;
      font-weight: 600;
      min-width: 0;
    }

    .dc-mp-hint {
      font-weight: 400;
      color: var(--dc-text-muted);
      font-size: 10px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-mp-back-btn,
    .dc-mp-attach-btn {
      padding: 2px 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-mp-attach-btn {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-mp-attach-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-mp-list {
      overflow-y: auto;
      display: flex;
      flex-direction: column;
      padding: 3px;
      gap: 1px;
    }

    .dc-mp-option {
      display: flex;
      align-items: center;
      gap: 7px;
      width: 100%;
      padding: 5px 8px;
      border: 1px solid transparent;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 11px;
      text-align: left;
      cursor: pointer;
    }

    .dc-mp-option.active,
    .dc-mp-option:hover {
      background: var(--dc-bg-hover);
      border-color: var(--dc-accent);
    }

    .dc-mp-opt-label {
      font-weight: 600;
      white-space: nowrap;
      flex-shrink: 0;
    }

    .dc-mp-opt-detail {
      color: var(--dc-text-muted);
      font-size: 10.5px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      margin-left: auto;
    }

    .dc-mp-empty {
      padding: 10px;
      font-size: 11px;
      color: var(--dc-text-muted);
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-mp-url-row {
      display: flex;
      gap: 6px;
      padding: 8px;
    }

    .dc-mp-url-input {
      flex: 1;
      padding: 4px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-input);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }
  `,
})
export class MentionPickerComponent {
  private readonly ai = inject(AiAssistantService);

  readonly open = input<boolean>(false);
  readonly query = input<string>('');
  readonly listboxId = input<string>('dc-mention-picker-listbox');
  readonly activeSelectionText = input<string>('');
  readonly activeFilePath = input<string | null>(null);

  readonly mentionResolved = output<ResolveMentionRequest>();
  readonly closed = output<void>();

  readonly selectedCategory = signal<MentionCategoryOption | null>(null);
  readonly activeIndex = signal<number>(0);
  readonly candidates = signal<readonly MentionCandidate[]>([]);
  readonly loadingCandidates = signal<boolean>(false);
  readonly urlDraft = signal<string>('https://');

  private candidateEpoch = 0;

  readonly filterQuery = computed<string>(() => {
    const raw = this.query().trim().replace(/^@/, '');
    const spaceIdx = raw.indexOf(' ');
    return spaceIdx >= 0 ? raw.slice(0, spaceIdx) : raw;
  });

  readonly targetQuery = computed<string>(() => {
    const raw = this.query().trim().replace(/^@/, '');
    const spaceIdx = raw.indexOf(' ');
    if (spaceIdx >= 0) {
      return raw.slice(spaceIdx + 1).trim();
    }
    const cat = this.selectedCategory();
    if (cat && raw.length > 0) {
      const lower = raw.toLowerCase();
      const isCategoryToken =
        cat.tag.replace(/^@/, '').toLowerCase().startsWith(lower) ||
        cat.aliases.some((alias) => alias.replace(/^@/, '').toLowerCase().startsWith(lower));
      return isCategoryToken ? '' : raw;
    }
    return '';
  });

  readonly filteredCategories = computed<readonly MentionCategoryOption[]>(() => {
    const q = this.filterQuery();
    if (!q) {
      return MENTION_CATEGORIES;
    }
    return MENTION_CATEGORIES.filter(
      (cat) =>
        fuzzyMatchQuery(cat.tag, q) ||
        fuzzyMatchQuery(cat.label, q) ||
        cat.aliases.some((alias) => fuzzyMatchQuery(alias, q)),
    );
  });

  readonly activeOptionId = computed<string | null>(() => {
    if (!this.open()) {
      return null;
    }
    const count = this.selectedCategory()
      ? this.candidates().length
      : this.filteredCategories().length;
    if (count === 0) {
      return null;
    }
    const clamped = Math.min(Math.max(0, this.activeIndex()), count - 1);
    return this.optionId(clamped);
  });

  constructor() {
    effect(() => {
      const isOpen = this.open();
      if (!isOpen) {
        this.selectedCategory.set(null);
        this.activeIndex.set(0);
        this.candidates.set([]);
        return;
      }
      // Auto-enter category if query has `@file foo` or `@datei foo` syntax
      const raw = this.query().trim().replace(/^@/, '');
      const spaceIdx = raw.indexOf(' ');
      if (spaceIdx > 0 && !this.selectedCategory()) {
        const head = raw.slice(0, spaceIdx).toLowerCase();
        const match = MENTION_CATEGORIES.find(
          (cat) =>
            cat.tag.toLowerCase() === `@${head}` ||
            cat.aliases.some((a) => a.replace(/^@/, '').toLowerCase() === head),
        );
        if (match && (match.needsTargetPicker || match.needsUrlPrompt)) {
          this.selectedCategory.set(match);
          this.activeIndex.set(0);
        }
      }
    });

    effect(() => {
      const cat = this.selectedCategory();
      const q = this.targetQuery();
      const isOpen = this.open();
      if (!isOpen || !cat || !cat.needsTargetPicker) {
        return;
      }
      const epoch = ++this.candidateEpoch;
      this.loadingCandidates.set(true);
      const queryKind: MentionKind = cat.kind === 'image' ? 'file' : cat.kind;
      void this.ai.listMentionCandidates(queryKind, q, 25).then((list) => {
        if (epoch !== this.candidateEpoch) {
          return;
        }
        const filtered =
          cat.kind === 'image'
            ? list
                .filter((c) => /\.(png|jpe?g|webp|gif)$/i.test(c.target))
                .map<MentionCandidate>((c) => ({ ...c, kind: 'image' }))
            : list;
        this.candidates.set(filtered);
        this.activeIndex.set(0);
        this.loadingCandidates.set(false);
      });
    });
  }

  optionId(index: number): string {
    return `${this.listboxId()}-opt-${index}`;
  }

  /**
   * Handles keyboard navigation delegated from the parent textarea.
   * Returns `true` when the key was consumed by the picker.
   */
  handleKeydown(event: KeyboardEvent): boolean {
    if (!this.open()) {
      return false;
    }
    const cat = this.selectedCategory();
    if (cat?.needsUrlPrompt) {
      if (event.key === 'Escape') {
        event.preventDefault();
        this.resetCategory();
        return true;
      }
      return false;
    }

    const total = cat ? this.candidates().length : this.filteredCategories().length;
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (total > 0) {
        this.activeIndex.update((i) => (i + 1) % total);
      }
      return true;
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (total > 0) {
        this.activeIndex.update((i) => (i - 1 + total) % total);
      }
      return true;
    }
    if (event.key === 'Enter' || event.key === 'Tab') {
      if (total > 0) {
        event.preventDefault();
        const idx = Math.min(this.activeIndex(), total - 1);
        if (cat) {
          const cand = this.candidates()[idx];
          if (cand) {
            this.pickCandidate(cand);
          }
        } else {
          const pickedCat = this.filteredCategories()[idx];
          if (pickedCat) {
            this.pickCategory(pickedCat);
          }
        }
        return true;
      }
      return false;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      if (cat) {
        this.resetCategory();
      } else {
        this.closed.emit();
      }
      return true;
    }
    return false;
  }

  protected resetCategory(): void {
    this.selectedCategory.set(null);
    this.activeIndex.set(0);
    this.candidates.set([]);
  }

  protected pickCategory(cat: MentionCategoryOption): void {
    if (cat.needsTargetPicker || cat.needsUrlPrompt) {
      this.selectedCategory.set(cat);
      this.activeIndex.set(0);
      return;
    }
    if (cat.kind === 'selection') {
      this.mentionResolved.emit({
        kind: 'selection',
        target: this.activeFilePath(),
        inlinePayload: this.activeSelectionText().trim() || null,
      });
    } else {
      this.mentionResolved.emit({ kind: cat.kind });
    }
    this.resetCategory();
    this.closed.emit();
  }

  protected pickCandidate(cand: MentionCandidate): void {
    this.mentionResolved.emit({
      kind: cand.kind,
      target: cand.target,
      label: cand.label.startsWith('@')
        ? cand.label
        : `${this.selectedCategory()?.tag ?? '@file'}:${cand.label}`,
    });
    this.resetCategory();
    this.closed.emit();
  }

  protected selectDirectTarget(kind: MentionKind, target: string): void {
    this.mentionResolved.emit({ kind, target });
    this.resetCategory();
    this.closed.emit();
  }

  protected onUrlInput(event: Event): void {
    this.urlDraft.set((event.target as HTMLInputElement).value);
  }

  protected onUrlKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter') {
      event.preventDefault();
      this.submitUrl();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      this.resetCategory();
    }
  }

  protected submitUrl(): void {
    const url = this.urlDraft().trim();
    if (!url.startsWith('https://')) {
      return;
    }
    this.mentionResolved.emit({ kind: 'url', target: url, label: `@url:${url}` });
    this.urlDraft.set('https://');
    this.resetCategory();
    this.closed.emit();
  }
}
