import {
  SETTINGS_TREE,
  COLOR_SCHEME_TOKENS,
  filterSettingsTree,
  findSettingsTreeNode,
} from './settings-catalog.models';
import {
  Component,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import {
  DcIconComponent,
  I18nService,
  LocalePreference,
  ModalDialogComponent,
  ThemeService,
} from '@dev-commander/ui-kit';
import { SyncConflictPayloadDto } from '../sync-onboarding/sync-onboarding.models';
import { SettingsSyncPageComponent } from './pages/settings-sync-page.component';
import {
  ColorSchemeCategoryId,
  ColorTokenStyleOverride,
  IdeSettingsDocument,
  SettingsPageId,
} from './settings.models';
import { SettingsStoreService } from './settings-store.service';
import { SettingsAppearancePageComponent } from './pages/settings-appearance-page.component';
import { SettingsColorSchemePageComponent } from './pages/settings-color-scheme-page.component';
import { resolveThemeAwareTokenStyle } from './pages/settings-color-preview.helper';
import {
  SettingsEditorAppearancePageComponent,
  SettingsEditorGeneralPageComponent,
  SettingsEditorTabsPageComponent,
} from './pages/settings-editor-pages.component';
import { SettingsKeymapPageComponent } from './pages/settings-keymap-page.component';
import {
  SettingsCodeCompletionPageComponent,
  SettingsJavaLanguagePageComponent,
  SettingsLiveTemplatesPageComponent,
  SettingsPostfixCompletionPageComponent,
  SettingsPythonLanguagePageComponent,
} from './pages/settings-completion-pages.component';
import { SETTINGS_PAGE_STYLES } from './pages/settings-page-styles';
import {
  SettingsBuildPageComponent,
  SettingsDirectoriesPageComponent,
  SettingsLanguagesPageComponent,
  SettingsToolsPageComponent,
  SettingsVcsPageComponent,
} from './pages/settings-workspace-pages.component';
import { SettingsReleasePageComponent } from '../release/settings-release-page.component';
import { SettingsHostingAccountsPageComponent } from './pages/settings-hosting-accounts-page.component';

@Component({
  selector: 'dc-settings-dialog',
  imports: [
    ModalDialogComponent,
    DcIconComponent,
    SettingsAppearancePageComponent,
    SettingsSyncPageComponent,
    SettingsKeymapPageComponent,
    SettingsEditorGeneralPageComponent,
    SettingsCodeCompletionPageComponent,
    SettingsPostfixCompletionPageComponent,
    SettingsLiveTemplatesPageComponent,
    SettingsEditorTabsPageComponent,
    SettingsEditorAppearancePageComponent,
    SettingsColorSchemePageComponent,
    SettingsVcsPageComponent,
    SettingsHostingAccountsPageComponent,
    SettingsDirectoriesPageComponent,
    SettingsBuildPageComponent,
    SettingsLanguagesPageComponent,
    SettingsPythonLanguagePageComponent,
    SettingsJavaLanguagePageComponent,
    SettingsToolsPageComponent,
    SettingsReleasePageComponent,
  ],
  template: `
    <dc-modal-dialog
      [open]="open()"
      [title]="i18n.t('settings.title')"
      width="min(calc(94vw / var(--dc-ui-zoom, 1)), 960px)"
      [bodyScrollable]="false"
      [lightDismiss]="false"
      (closed)="onCancel()"
    >
      <div class="dc-settings-shell">
        <aside class="dc-settings-sidebar" [attr.aria-label]="i18n.t('settings.categoriesAria')">
          <div class="dc-sidebar-search">
            <label class="dc-sr-only" for="dc-settings-search-input">
              {{ i18n.t('settings.searchLabel') }}
            </label>
            <input
              id="dc-settings-search-input"
              type="search"
              class="dc-input dc-search-input"
              [placeholder]="i18n.t('settings.searchPlaceholder')"
              [value]="searchQuery()"
              (input)="onSearchInput($event)"
              (keydown.escape)="onSearchEscape($event)"
            />
            @if (searchQuery()) {
              <button
                type="button"
                class="dc-btn-subtle dc-btn-compact"
                [attr.aria-label]="i18n.t('settings.clearSearchAria')"
                (click)="clearSearch()"
              >
                {{ i18n.t('common.clear') }}
              </button>
            }
          </div>

          @if (searchQuery()) {
            <div class="dc-search-status" aria-live="polite">
              {{ i18n.t('settings.matchingPages', { count: filteredTree().length }) }}
            </div>
          }

          @if (filteredTree().length > 0) {
            <nav class="dc-tree" role="tree" [attr.aria-label]="i18n.t('settings.hierarchyAria')">
              @for (node of filteredTree(); track node.id) {
                <div class="dc-tree-branch" role="none">
                  <div class="dc-tree-row" role="none">
                    @if (node.children?.length) {
                      <span
                        class="dc-tree-toggle"
                        aria-hidden="true"
                        (click)="toggleNodeExpanded(node.id)"
                      >
                        <dc-icon
                          [name]="isExpanded(node.id) ? 'chevron-down' : 'chevron-right'"
                          [size]="12"
                        />
                      </span>
                    } @else {
                      <span class="dc-tree-spacer" aria-hidden="true"></span>
                    }
                    <button
                      type="button"
                      role="treeitem"
                      class="dc-tree-item"
                      [attr.data-settings-page]="node.id"
                      [class.active]="activePage() === node.id"
                      [attr.aria-selected]="activePage() === node.id"
                      [attr.aria-expanded]="
                        node.children?.length ? isExpanded(node.id) || !!searchQuery().trim() : null
                      "
                      (click)="navigateTo(node.id)"
                      (keydown.arrowRight)="
                        node.children?.length && !isExpanded(node.id) && toggleNodeExpanded(node.id)
                      "
                      (keydown.arrowLeft)="
                        node.children?.length && isExpanded(node.id) && toggleNodeExpanded(node.id)
                      "
                    >
                      {{ i18n.t('settings.tree.' + node.id) }}
                    </button>
                  </div>

                  @if (node.children?.length && (isExpanded(node.id) || searchQuery().trim())) {
                    <div class="dc-tree-children" role="group">
                      @for (child of node.children; track child.id) {
                        <button
                          type="button"
                          role="treeitem"
                          class="dc-tree-item dc-tree-child"
                          [attr.data-settings-page]="child.id"
                          [class.active]="activePage() === child.id"
                          [attr.aria-selected]="activePage() === child.id"
                          (click)="navigateTo(child.id)"
                        >
                          {{ i18n.t('settings.tree.' + child.id) }}
                        </button>
                      }
                    </div>
                  }
                </div>
              }
            </nav>
          } @else {
            <div class="dc-empty-tree" role="status">
              {{ i18n.t('settings.noMatches', { query: searchQuery() }) }}
            </div>
          }
        </aside>

        <section class="dc-settings-main" [attr.aria-label]="i18n.t('settings.pageAria')">
          <header class="dc-settings-header">
            <div class="dc-header-left">
              <div
                class="dc-nav-history"
                role="group"
                [attr.aria-label]="i18n.t('settings.historyAria')"
              >
                <button
                  type="button"
                  class="dc-btn-subtle dc-btn-compact"
                  [attr.aria-label]="i18n.t('settings.backAria')"
                  [disabled]="!canGoBack()"
                  (click)="goBack()"
                >
                  <dc-icon name="arrow-left" [size]="13" />
                </button>
                <button
                  type="button"
                  class="dc-btn-subtle dc-btn-compact"
                  [attr.aria-label]="i18n.t('settings.forwardAria')"
                  [disabled]="!canGoForward()"
                  (click)="goForward()"
                >
                  <dc-icon name="arrow-right" [size]="13" />
                </button>
              </div>
              <nav class="dc-breadcrumb" [attr.aria-label]="i18n.t('settings.breadcrumbAria')">
                @for (part of activeBreadcrumb(); track $index; let isLast = $last) {
                  <span class="dc-crumb" [class.current]="isLast">{{ part }}</span>
                  @if (!isLast) {
                    <span class="dc-crumb-sep" aria-hidden="true">
                      <dc-icon name="chevron-right" [size]="11" tone="muted" />
                    </span>
                  }
                }
              </nav>
            </div>

            <div class="dc-header-actions">
              <button
                type="button"
                class="dc-btn-subtle dc-btn-compact"
                (click)="openJsonTransfer('export')"
              >
                {{ i18n.t('settings.exportBtn') }}
              </button>
              <button
                type="button"
                class="dc-btn-subtle dc-btn-compact"
                (click)="openJsonTransfer('import')"
              >
                {{ i18n.t('settings.importBtn') }}
              </button>
              <button
                type="button"
                class="dc-btn-subtle dc-btn-compact"
                (click)="store.resetAllDefaults()"
              >
                {{ i18n.t('settings.resetBtn') }}
              </button>
            </div>
          </header>

          @if (jsonTransferMode(); as transferMode) {
            <div
              class="dc-transfer-drawer"
              role="region"
              [attr.aria-label]="i18n.t('settings.transferRegionAria')"
            >
              <div class="dc-transfer-header">
                <strong>
                  {{
                    transferMode === 'export'
                      ? i18n.t('settings.exportJsonTitle')
                      : i18n.t('settings.importJsonTitle')
                  }}
                </strong>
                <button
                  type="button"
                  class="dc-btn-subtle dc-btn-compact"
                  (click)="closeJsonTransfer()"
                >
                  {{ i18n.t('common.close') }}
                </button>
              </div>
              <label class="dc-sr-only" for="dc-settings-json-area">
                {{ i18n.t('settings.jsonPayloadLabel') }}
              </label>
              <textarea
                id="dc-settings-json-area"
                class="dc-textarea"
                rows="6"
                [readonly]="transferMode === 'export'"
                [value]="jsonTransferText()"
                (input)="onJsonTransferInput($event)"
              ></textarea>
              <div class="dc-transfer-actions">
                @if (transferMode === 'import') {
                  <button type="button" class="dc-btn-primary" (click)="applyImportedJson()">
                    {{ i18n.t('settings.loadIntoDraftBtn') }}
                  </button>
                }
                @if (transferFeedback(); as msg) {
                  <span class="dc-feedback-text" aria-live="polite">{{ msg }}</span>
                }
              </div>
            </div>
          }

          <div
            class="dc-settings-content"
            [class.dc-settings-content-fixed]="activePage() === 'keymap'"
          >
            @switch (activePage()) {
              @case ('appearance') {
                <dc-settings-appearance-page
                  [searchQuery]="searchQuery()"
                  (openOnboardingRequested)="openOnboardingRequested.emit()"
                  (openThemeStudioRequested)="openThemeStudio()"
                />
              }
              @case ('settings-sync') {
                <dc-settings-sync-page
                  [workspaceRoot]="workspaceRoot()"
                  (pickFolderRequested)="syncPickFolderRequested.emit()"
                  (exportFileRequested)="syncExportFileRequested.emit($event)"
                  (importFileRequested)="syncImportFileRequested.emit()"
                  (openConflictDiffRequested)="openSyncConflictDiffRequested.emit($event)"
                  (profileApplied)="onSyncProfileApplied()"
                />
              }
              @case ('keymap') {
                <dc-settings-keymap-page />
              }
              @case ('editor-general') {
                <dc-settings-editor-general-page [searchQuery]="searchQuery()" />
              }
              @case ('editor-code-completion') {
                <dc-settings-code-completion-page [searchQuery]="searchQuery()" />
              }
              @case ('editor-postfix-completion') {
                <dc-settings-postfix-completion-page [searchQuery]="searchQuery()" />
              }
              @case ('editor-live-templates') {
                <dc-settings-live-templates-page [searchQuery]="searchQuery()" />
              }
              @case ('editor-tabs') {
                <dc-settings-editor-tabs-page [searchQuery]="searchQuery()" />
              }
              @case ('editor-appearance') {
                <dc-settings-editor-appearance-page [searchQuery]="searchQuery()" />
              }
              @case ('editor-color-scheme') {
                <dc-settings-color-scheme-page
                  [(activeCategory)]="activeColorCategory"
                  [(selectedTokenId)]="selectedTokenId"
                  (exportSchemeRequested)="exportActiveColorScheme()"
                  (navigateAppearance)="navigateTo('appearance')"
                />
              }
              @case ('version-control') {
                <dc-settings-vcs-page [searchQuery]="searchQuery()" />
              }
              @case ('version-control-hosting') {
                <dc-settings-hosting-accounts-page
                  [restrictedMode]="restrictedMode()"
                  (openExternalUrlRequested)="openExternalUrlRequested.emit($event)"
                />
              }
              @case ('directories') {
                <dc-settings-directories-page [searchQuery]="searchQuery()" />
              }
              @case ('build-deployment') {
                <dc-settings-build-page [searchQuery]="searchQuery()" />
              }
              @case ('languages-frameworks') {
                <dc-settings-languages-page [searchQuery]="searchQuery()" />
              }
              @case ('languages-python') {
                <dc-settings-python-language-page [searchQuery]="searchQuery()" />
              }
              @case ('languages-java') {
                <dc-settings-java-language-page [searchQuery]="searchQuery()" />
              }
              @case ('tools') {
                <dc-settings-tools-page [searchQuery]="searchQuery()" />
              }
              @case ('updates-privacy') {
                <dc-settings-release-page />
              }
            }
          </div>
        </section>
      </div>

      <div dcModalFooter class="dc-settings-footer">
        <span class="dc-dirty-pill" [class.dirty]="store.isDirty()">
          {{ store.isDirty() ? i18n.t('settings.unsavedChanges') : i18n.t('common.save') }}
        </span>
        <div class="dc-footer-buttons">
          <button type="button" class="dc-btn-subtle" (click)="onCancel()">
            {{ i18n.t('common.cancel') }}
          </button>
          <button
            type="button"
            class="dc-btn-subtle"
            [disabled]="!store.isDirty()"
            (click)="onApply()"
          >
            {{ i18n.t('common.apply') }}
          </button>
          <button type="button" class="dc-btn-primary" (click)="onOk()">
            {{ i18n.t('common.ok') }}
          </button>
        </div>
      </div>
    </dc-modal-dialog>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-settings-shell {
        display: grid;
        grid-template-columns: 220px minmax(0, 1fr);
        gap: 14px;
        height: min(calc(68dvh / var(--dc-ui-zoom, 1)), 580px);
        min-height: 0;
        max-height: 100%;
        flex: 1 1 auto;
        overflow: hidden;
        color: var(--dc-text);
        font-size: var(--dc-font-size-ui);
      }

      .dc-settings-sidebar {
        display: flex;
        flex-direction: column;
        gap: 8px;
        padding-right: 10px;
        border-right: 1px solid var(--dc-border-subtle);
        min-height: 0;
      }

      .dc-sidebar-search {
        display: flex;
        gap: 4px;
        align-items: center;
      }

      .dc-search-input {
        flex: 1;
        min-width: 0;
      }

      .dc-search-status {
        font-size: 11px;
        color: var(--dc-text-muted);
      }

      .dc-tree {
        display: flex;
        flex-direction: column;
        gap: 2px;
        overflow-y: auto;
        min-height: 0;
      }

      .dc-tree-row {
        display: flex;
        align-items: center;
        gap: 2px;
      }

      .dc-tree-toggle {
        width: 20px;
        height: 22px;
        padding: 0;
        border: none;
        border-radius: var(--dc-radius-sm);
        background: transparent;
        color: var(--dc-text-muted);
        cursor: pointer;
        flex-shrink: 0;
      }

      .dc-tree-spacer {
        width: 20px;
        flex-shrink: 0;
      }

      .dc-tree-item {
        flex: 1;
        text-align: left;
        padding: 6px 8px;
        border: none;
        border-radius: var(--dc-radius-sm);
        background: transparent;
        color: var(--dc-text);
        font: inherit;
        cursor: pointer;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
      }

      .dc-tree-item:hover {
        background: var(--dc-bg-hover);
      }

      .dc-tree-item.active {
        background: var(--dc-bg-selected);
        font-weight: 600;
      }

      .dc-tree-children {
        display: flex;
        flex-direction: column;
        gap: 2px;
        padding-left: 22px;
      }

      .dc-empty-tree {
        padding: 12px 8px;
        color: var(--dc-text-muted);
        font-size: 12px;
      }

      .dc-settings-main {
        display: flex;
        flex-direction: column;
        min-width: 0;
        min-height: 0;
        gap: 10px;
      }

      .dc-settings-header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 10px;
        padding-bottom: 8px;
        border-bottom: 1px solid var(--dc-border-subtle);
      }

      .dc-header-left,
      .dc-header-actions,
      .dc-nav-history,
      .dc-breadcrumb {
        display: flex;
        align-items: center;
        gap: 6px;
        min-width: 0;
      }

      .dc-crumb {
        color: var(--dc-text-muted);
        white-space: nowrap;
      }

      .dc-crumb.current {
        color: var(--dc-text);
        font-weight: 600;
      }

      .dc-transfer-drawer {
        display: flex;
        flex-direction: column;
        gap: 6px;
        padding: 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface-alt);
      }

      .dc-transfer-header,
      .dc-transfer-actions {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 8px;
      }

      .dc-textarea {
        width: 100%;
        box-sizing: border-box;
        padding: 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        font-family: var(--dc-font-mono);
        font-size: 12px;
        resize: vertical;
      }

      .dc-feedback-text {
        font-size: 12px;
        color: var(--dc-accent);
      }

      .dc-settings-content {
        flex: 1;
        min-height: 0;
        overflow-y: auto;
        padding-right: 4px;
      }

      .dc-settings-content-fixed {
        display: flex;
        flex-direction: column;
        overflow: hidden;
        padding-right: 0;
      }

      .dc-settings-footer {
        display: flex;
        align-items: center;
        justify-content: space-between;
        width: 100%;
        gap: 12px;
      }

      .dc-dirty-pill {
        font-size: 12px;
        color: var(--dc-text-muted);
      }

      .dc-dirty-pill.dirty {
        color: var(--dc-accent);
        font-weight: 600;
      }

      .dc-footer-buttons {
        display: flex;
        align-items: center;
        gap: 8px;
      }
    `,
  ],
})
export class SettingsDialogComponent {
  readonly open = input<boolean>(false);
  readonly initialPage = input<SettingsPageId>('appearance');
  readonly workspaceRoot = input<string | null>(null);
  readonly restrictedMode = input<boolean>(false);
  readonly closed = output<void>();
  readonly applied = output<IdeSettingsDocument>();
  readonly openOnboardingRequested = output<void>();
  readonly openThemeStudioRequested = output<void>();
  readonly openExternalUrlRequested = output<string>();
  readonly openSyncConflictDiffRequested = output<SyncConflictPayloadDto>();
  readonly syncPickFolderRequested = output<void>();
  readonly syncExportFileRequested = output<string | null>();
  readonly syncImportFileRequested = output<void>();
  readonly syncProfileApplied = output<void>();

  readonly store = inject(SettingsStoreService);
  readonly i18n = inject(I18nService);
  private readonly themeService = inject(ThemeService);
  private readonly syncPageRef = viewChild(SettingsSyncPageComponent);

  readonly draft = this.store.draft;
  readonly searchQuery = signal<string>('');
  readonly expandedNodes = signal<ReadonlySet<SettingsPageId>>(
    new Set(['editor-general', 'version-control', 'languages-frameworks']),
  );
  readonly history = signal<readonly SettingsPageId[]>(['appearance']);
  readonly historyIndex = signal<number>(0);

  readonly jsonTransferMode = signal<'export' | 'import' | null>(null);
  readonly jsonTransferText = signal<string>('');
  readonly transferFeedback = signal<string | null>(null);

  readonly activeColorCategory = signal<ColorSchemeCategoryId>('general');
  readonly selectedTokenId = signal<string>('general.todo');

  private wasOpen = false;
  private initialLocaleOnOpen: LocalePreference = 'auto';

  readonly activePage = computed<SettingsPageId>(
    () => this.history()[this.historyIndex()] ?? 'appearance',
  );
  readonly canGoBack = computed(() => this.historyIndex() > 0);
  readonly canGoForward = computed(() => this.historyIndex() < this.history().length - 1);
  readonly activeBreadcrumb = computed<readonly string[]>(() => {
    const id = this.activePage();
    const localized = this.i18n.t(`settings.tree.${id}`);
    return [this.i18n.t('settings.title'), localized];
  });
  readonly filteredTree = computed(() => {
    // Reactively re-run when locale switches; match both active language AND English!
    this.i18n.activeLocale();
    return filterSettingsTree(this.searchQuery(), SETTINGS_TREE, (node) => [
      this.i18n.t(`settings.tree.${node.id}`),
      this.i18n.tEn(`settings.tree.${node.id}`),
      this.i18n.t(`settings.kw.${node.id}`),
      this.i18n.tEn(`settings.kw.${node.id}`),
    ]);
  });

  setSyncFolderPath(path: string): void {
    this.syncPageRef()?.setFolderPathFromPicker(path);
  }

  /** Syncs the Cancel revert baseline after an external Settings Sync import/pull reloaded locale. */
  syncCommittedLocaleBaseline(): void {
    this.initialLocaleOnOpen = this.i18n.localePreference();
  }

  onSyncProfileApplied(): void {
    this.initialLocaleOnOpen = this.i18n.localePreference();
    this.syncProfileApplied.emit();
  }
  readonly activePreviewSchemeLabel = computed(() => {
    const cs = this.draft().colorSchemeOverrides;
    if (cs.customSchemes[cs.activeSchemeName]) {
      return cs.activeSchemeName;
    }
    const id = this.draft().appearance.editorSchemeId;
    return this.themeService.themes().find((t) => t.id === id)?.name ?? cs.activeSchemeName;
  });

  constructor() {
    effect(() => {
      const isOpen = this.open();
      if (isOpen && !this.wasOpen) {
        this.wasOpen = true;
        this.store.beginEdit();
        this.initialLocaleOnOpen = this.i18n.localePreference();
        const startPage = this.initialPage();
        this.history.set([startPage]);
        this.historyIndex.set(0);
        this.searchQuery.set('');
        this.jsonTransferMode.set(null);
        this.transferFeedback.set(null);
      } else if (!isOpen && this.wasOpen) {
        this.wasOpen = false;
      }
    });
  }

  isExpanded(id: SettingsPageId): boolean {
    return this.expandedNodes().has(id);
  }

  toggleNodeExpanded(id: SettingsPageId): void {
    this.expandedNodes.update((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  navigateTo(page: SettingsPageId): void {
    if (this.activePage() === page) return;
    const next = [...this.history().slice(0, this.historyIndex() + 1), page];
    this.history.set(next);
    this.historyIndex.set(next.length - 1);
  }

  goBack(): void {
    if (this.canGoBack()) {
      this.historyIndex.update((i) => i - 1);
    }
  }

  goForward(): void {
    if (this.canGoForward()) {
      this.historyIndex.update((i) => i + 1);
    }
  }

  onSearchInput(event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.searchQuery.set(value);
    const matches = this.filteredTree();
    if (value.trim() && matches.length > 0 && !findSettingsTreeNode(this.activePage(), matches)) {
      this.navigateTo(matches[0].id);
    }
  }

  clearSearch(): void {
    this.searchQuery.set('');
  }

  onSearchEscape(event: Event): void {
    if (this.searchQuery().length > 0) {
      event.preventDefault();
      event.stopPropagation();
      this.searchQuery.set('');
    }
  }

  pickPreviewToken(tokenId: string): void {
    const token = COLOR_SCHEME_TOKENS.find((t) => t.id === tokenId);
    if (token) {
      this.activeColorCategory.set(token.category);
      this.selectedTokenId.set(token.id);
    }
  }

  getTokenStyle(tokenId: string): ColorTokenStyleOverride {
    return resolveThemeAwareTokenStyle(tokenId, this.draft().colorSchemeOverrides.tokenOverrides);
  }

  onApply(): void {
    const committed = this.store.apply();
    const pref = committed.appearance.locale ?? 'auto';
    this.initialLocaleOnOpen = pref;
    void this.i18n.setLocale(pref);
    this.applied.emit(committed);
  }

  onOk(): void {
    const committed = this.store.commitAndClose();
    const pref = committed.appearance.locale ?? 'auto';
    this.initialLocaleOnOpen = pref;
    void this.i18n.setLocale(pref);
    this.applied.emit(committed);
    this.closed.emit();
  }

  onCancel(): void {
    if (!this.store.editing() && !this.open()) {
      return;
    }
    this.store.cancel();
    void this.i18n.previewLocale(this.initialLocaleOnOpen);
    this.closed.emit();
  }

  /** The editor shows its colors in the main window: make room, unless something would be lost. */
  protected openThemeStudio(): void {
    if (!this.store.isDirty()) {
      this.onCancel();
    }
    this.openThemeStudioRequested.emit();
  }

  openJsonTransfer(mode: 'export' | 'import'): void {
    this.jsonTransferMode.set(mode);
    this.transferFeedback.set(null);
    this.jsonTransferText.set(mode === 'export' ? this.store.exportSettingsJson() : '');
  }

  closeJsonTransfer(): void {
    this.jsonTransferMode.set(null);
    this.transferFeedback.set(null);
  }

  onJsonTransferInput(event: Event): void {
    this.jsonTransferText.set((event.target as HTMLTextAreaElement).value);
  }

  applyImportedJson(): void {
    const res = this.store.importSettingsJson(this.jsonTransferText());
    this.transferFeedback.set(
      res.ok
        ? 'Settings loaded into draft. Click Apply or OK to save.'
        : (res.error ?? 'Failed to parse JSON.'),
    );
  }

  exportActiveColorScheme(): void {
    this.jsonTransferMode.set('export');
    this.jsonTransferText.set(this.store.exportColorSchemeJson());
    this.transferFeedback.set('Exported active color scheme JSON.');
  }
}
