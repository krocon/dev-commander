import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import {
  ACTION_CATEGORIES,
  ActionCatalogService,
  ActionCategory,
  BUILTIN_ICON_THEMES,
  DataGridComponent,
  DcIconComponent,
  DcIconThemeId,
  DcToolWindowStripeStyle,
  KeymapProfileId,
  KeyboardDispatcherService,
  ModalDialogComponent,
  ThemeService,
  eventToStroke,
  normalizeChord,
} from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px180,
  px280,
} from '@guiexpert/table';
import {
  AiProviderKind,
  COLOR_SCHEME_CATEGORIES,
  COLOR_SCHEME_TOKENS,
  CaretLineBreakMode,
  CaretWordMovementMode,
  ColorSchemeCategoryId,
  ColorTokenDescriptor,
  ColorTokenStyleOverride,
  DefaultShellKind,
  IdeSettingsDocument,
  LineNumberMode,
  MouseWheelZoomScope,
  PackageManagerKind,
  SETTINGS_TREE,
  SettingsPageId,
  SmoothCaretMovement,
  SqlDialectKind,
  TerminalCursorShape,
  TsServerMode,
  WhitespaceVisibility,
  filterSettingsTree,
  findSettingsTreeNode,
  resolveColorTokenStyle,
} from './settings.models';
import { SettingsStoreService } from './settings-store.service';

interface KeymapRow {
  readonly actionId: string;
  readonly title: string;
  readonly category: ActionCategory;
  readonly when: string;
  readonly shortcut: string;
  readonly isCustom: boolean;
}

interface PreviewStripe {
  readonly tokenId: string;
  readonly label: string;
  readonly topPercent: number;
  readonly color: string;
}

const UI_ZOOM_OPTIONS: readonly number[] = [80, 90, 100, 110, 120, 125, 135, 150];
const UI_FONT_OPTIONS: readonly string[] = [
  'Inter',
  'SF Pro Text',
  'Segoe UI',
  'Roboto',
  'Helvetica Neue',
];
const KEYMAP_PROFILES: readonly { readonly id: KeymapProfileId; readonly label: string }[] = [
  { id: 'webstorm-macos', label: 'macOS (WebStorm)' },
  { id: 'webstorm-win-linux', label: 'Windows / Linux (WebStorm)' },
  { id: 'vscode', label: 'VS Code' },
];
const TAG_TREE_PREVIEW_LEVELS: readonly number[] = [1, 2, 3, 4, 5, 6];

const PREVIEW_STRIPE_POSITIONS: Readonly<Record<string, number>> = {
  'general.todo': 8,
  'general.searchResult': 36,
  'general.identifierUnderCaret': 42,
  'general.error': 66,
  'general.warning': 73,
  'general.weakWarning': 79,
  'general.unknownSymbol': 92,
};

@Component({
  selector: 'dc-settings-dialog',
  imports: [ModalDialogComponent, DataGridComponent, DcIconComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      title="Settings"
      width="min(94vw, 960px)"
      [lightDismiss]="false"
      (closed)="onCancel()"
    >
      <div class="dc-settings-shell">
        <!-- Left Navigation Sidebar -->
        <aside class="dc-settings-sidebar" aria-label="Settings categories">
          <div class="dc-sidebar-search">
            <label class="dc-sr-only" for="dc-settings-search-input">Search settings</label>
            <input
              id="dc-settings-search-input"
              type="search"
              class="dc-input dc-search-input"
              placeholder="Search settings..."
              [value]="searchQuery()"
              (input)="onSearchInput($event)"
              (keydown.escape)="clearSearch()"
            />
            @if (searchQuery()) {
              <button
                type="button"
                class="dc-btn-subtle dc-btn-compact"
                aria-label="Clear settings search"
                (click)="clearSearch()"
              >
                Clear
              </button>
            }
          </div>

          @if (searchQuery()) {
            <div class="dc-search-status" aria-live="polite">
              Matching pages: {{ filteredTree().length }}
            </div>
          }

          <nav class="dc-tree" role="tree" aria-label="Settings hierarchy">
            @for (node of filteredTree(); track node.id) {
              <div class="dc-tree-branch" role="none">
                <div class="dc-tree-row">
                  @if (node.children?.length) {
                    <button
                      type="button"
                      class="dc-tree-toggle"
                      [attr.aria-label]="
                        isExpanded(node.id) ? 'Collapse ' + node.label : 'Expand ' + node.label
                      "
                      [attr.aria-expanded]="isExpanded(node.id)"
                      (click)="toggleNodeExpanded(node.id)"
                    >
                      <dc-icon
                        [name]="isExpanded(node.id) ? 'chevron-down' : 'chevron-right'"
                        [size]="12"
                      />
                    </button>
                  } @else {
                    <span class="dc-tree-spacer" aria-hidden="true"></span>
                  }
                  <button
                    type="button"
                    role="treeitem"
                    class="dc-tree-item"
                    [class.active]="activePage() === node.id"
                    [attr.aria-selected]="activePage() === node.id"
                    (click)="navigateTo(node.id)"
                  >
                    {{ node.label }}
                  </button>
                </div>

                @if (node.children?.length && (isExpanded(node.id) || searchQuery().trim())) {
                  <div class="dc-tree-children" role="group">
                    @for (child of node.children; track child.id) {
                      <button
                        type="button"
                        role="treeitem"
                        class="dc-tree-item dc-tree-child"
                        [class.active]="activePage() === child.id"
                        [attr.aria-selected]="activePage() === child.id"
                        (click)="navigateTo(child.id)"
                      >
                        {{ child.label }}
                      </button>
                    }
                  </div>
                }
              </div>
            }
            @if (filteredTree().length === 0) {
              <div class="dc-empty-tree">No settings match "{{ searchQuery() }}".</div>
            }
          </nav>
        </aside>

        <!-- Right Settings Content Pane -->
        <section class="dc-settings-main" aria-label="Settings page">
          <header class="dc-settings-header">
            <div class="dc-header-left">
              <div class="dc-nav-history" role="group" aria-label="Page navigation history">
                <button
                  type="button"
                  class="dc-btn-subtle dc-btn-compact"
                  aria-label="Back to previous settings page"
                  [disabled]="!canGoBack()"
                  (click)="goBack()"
                >
                  <dc-icon name="arrow-left" [size]="13" />
                </button>
                <button
                  type="button"
                  class="dc-btn-subtle dc-btn-compact"
                  aria-label="Forward to next settings page"
                  [disabled]="!canGoForward()"
                  (click)="goForward()"
                >
                  <dc-icon name="arrow-right" [size]="13" />
                </button>
              </div>
              <nav class="dc-breadcrumb" aria-label="Settings breadcrumb">
                @for (part of activeBreadcrumb(); track part; let isLast = $last) {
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
                Export
              </button>
              <button
                type="button"
                class="dc-btn-subtle dc-btn-compact"
                (click)="openJsonTransfer('import')"
              >
                Import
              </button>
              <button
                type="button"
                class="dc-btn-subtle dc-btn-compact"
                (click)="resetAllDefaults()"
              >
                Reset
              </button>
            </div>
          </header>

          @if (jsonTransferMode(); as transferMode) {
            <div class="dc-transfer-drawer" role="region" aria-label="Import or Export settings">
              <div class="dc-transfer-header">
                <strong>
                  {{
                    transferMode === 'export'
                      ? 'Export Settings JSON'
                      : 'Import Settings JSON (Paste & Apply to Draft)'
                  }}
                </strong>
                <button
                  type="button"
                  class="dc-btn-subtle dc-btn-compact"
                  (click)="closeJsonTransfer()"
                >
                  Close
                </button>
              </div>
              <label class="dc-sr-only" for="dc-settings-json-area">Settings JSON payload</label>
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
                    Load into Draft
                  </button>
                }
                @if (transferFeedback(); as msg) {
                  <span class="dc-feedback-text" aria-live="polite">{{ msg }}</span>
                }
              </div>
            </div>
          }

          <div class="dc-settings-content">
            @switch (activePage()) {
              <!-- ============================================================ -->
              <!-- PAGE 1: APPEARANCE (img_setup_01.png)                        -->
              <!-- ============================================================ -->
              @case ('appearance') {
                <div class="dc-page">
                  <div class="dc-section">
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('theme islands dark light sync with os')"
                    >
                      <label class="dc-label" for="dc-set-ide-theme">Theme:</label>
                      <select
                        id="dc-set-ide-theme"
                        class="dc-select"
                        [value]="draft().appearance.ideThemeId"
                        [disabled]="draft().appearance.syncWithOs"
                        (change)="onIdeThemeChange($event)"
                      >
                        <optgroup label="Light Themes">
                          @for (theme of lightThemes(); track theme.id) {
                            <option
                              [value]="theme.id"
                              [selected]="theme.id === draft().appearance.ideThemeId"
                            >
                              {{ theme.name }}
                            </option>
                          }
                        </optgroup>
                        <optgroup label="Dark Themes">
                          @for (theme of darkThemes(); track theme.id) {
                            <option
                              [value]="theme.id"
                              [selected]="theme.id === draft().appearance.ideThemeId"
                            >
                              {{ theme.name }}
                            </option>
                          }
                        </optgroup>
                      </select>

                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.syncWithOs"
                          (change)="onAppearanceBool('syncWithOs', $event)"
                        />
                        <span>Sync with OS</span>
                      </label>
                    </div>

                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('editor color scheme link')"
                    >
                      <label class="dc-label" for="dc-set-editor-scheme"
                        >Editor color scheme:</label
                      >
                      <select
                        id="dc-set-editor-scheme"
                        class="dc-select"
                        [value]="draft().appearance.editorSchemeId"
                        [disabled]="draft().appearance.linkEditorToIdeTheme"
                        (change)="onEditorSchemeChange($event)"
                      >
                        @for (theme of allThemes(); track theme.id) {
                          <option
                            [value]="theme.id"
                            [selected]="theme.id === draft().appearance.editorSchemeId"
                          >
                            {{ theme.name }}
                          </option>
                        }
                      </select>
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.linkEditorToIdeTheme"
                          (change)="onLinkEditorThemeChange($event)"
                        />
                        <span>Match IDE theme</span>
                      </label>
                    </div>

                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('icon theme icons stripe svg')"
                    >
                      <label class="dc-label" for="dc-set-icon-theme">Icon theme:</label>
                      <select
                        id="dc-set-icon-theme"
                        class="dc-select"
                        [value]="draft().appearance.iconThemeId"
                        (change)="onIconThemeChange($event)"
                      >
                        @for (iconTheme of iconThemes; track iconTheme.id) {
                          <option [value]="iconTheme.id">{{ iconTheme.name }}</option>
                        }
                      </select>

                      <label class="dc-label-inline" for="dc-set-stripe-style">Tool stripe:</label>
                      <select
                        id="dc-set-stripe-style"
                        class="dc-select dc-select-sm"
                        [value]="draft().appearance.toolWindowStripeStyle"
                        (change)="onStripeStyleChange($event)"
                      >
                        <option value="iconsAndLabels">Icons + Labels</option>
                        <option value="iconsOnly">Icons only</option>
                      </select>
                    </div>

                    <div
                      class="dc-field-stack"
                      [class.dc-search-hit]="matchesSearch('different tool window background')"
                    >
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.differentToolWindowBackground"
                          (change)="onAppearanceBool('differentToolWindowBackground', $event)"
                        />
                        <span>Different tool window background</span>
                      </label>
                      <span class="dc-help">
                        Use a distinct surface tone for side tool windows compared to the editor.
                      </span>
                    </div>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Accessibility</h2>

                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('zoom accessibility scale')"
                    >
                      <label class="dc-label" for="dc-set-zoom">Zoom:</label>
                      <select
                        id="dc-set-zoom"
                        class="dc-select dc-select-sm"
                        [value]="draft().appearance.uiZoom"
                        (change)="onUiZoomChange($event)"
                      >
                        @for (z of zoomOptions; track z) {
                          <option [value]="z" [selected]="z === draft().appearance.uiZoom">
                            {{ z }}%
                          </option>
                        }
                      </select>
                    </div>

                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('custom font size typography')"
                    >
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.customUiFont !== null"
                          (change)="onToggleCustomUiFont($event)"
                        />
                        <span>Use custom font:</span>
                      </label>
                      <select
                        aria-label="Custom UI font family"
                        class="dc-select"
                        [disabled]="draft().appearance.customUiFont === null"
                        [value]="draft().appearance.customUiFont ?? 'Inter'"
                        (change)="onCustomUiFontChange($event)"
                      >
                        @for (font of uiFontOptions; track font) {
                          <option
                            [value]="font"
                            [selected]="font === (draft().appearance.customUiFont ?? 'Inter')"
                          >
                            {{ font }}
                          </option>
                        }
                      </select>
                      <label class="dc-label-inline" for="dc-set-font-size">Size:</label>
                      <input
                        id="dc-set-font-size"
                        type="number"
                        class="dc-input dc-input-num"
                        min="10"
                        max="24"
                        [value]="draft().appearance.customUiFontSize"
                        (input)="onAppearanceNumber('customUiFontSize', $event)"
                      />
                    </div>

                    <label
                      class="dc-checkbox-label"
                      [class.dc-search-hit]="matchesSearch('screen reader accessibility')"
                    >
                      <input
                        type="checkbox"
                        [checked]="draft().appearance.supportScreenReaders"
                        (change)="onAppearanceBool('supportScreenReaders', $event)"
                      />
                      <span>Support screen readers</span>
                    </label>

                    <label
                      class="dc-checkbox-label"
                      [class.dc-search-hit]="matchesSearch('contrast scrollbars')"
                    >
                      <input
                        type="checkbox"
                        [checked]="draft().appearance.useContrastScrollbars"
                        (change)="onAppearanceBool('useContrastScrollbars', $event)"
                      />
                      <span>Use contrast scrollbars</span>
                    </label>

                    <label
                      class="dc-checkbox-label"
                      [class.dc-search-hit]="
                        matchesSearch('red-green vision deficiency cvd protanopia deuteranopia')
                      "
                    >
                      <input
                        type="checkbox"
                        [checked]="draft().appearance.colorVisionDeficiency"
                        (change)="onAppearanceBool('colorVisionDeficiency', $event)"
                      />
                      <span>Adjust colors for red-green vision deficiency</span>
                    </label>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">UI Options</h2>
                    <div class="dc-two-col">
                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('compact mode')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.compactMode"
                          (change)="onAppearanceBool('compactMode', $event)"
                        />
                        <span>Compact mode</span>
                      </label>

                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('drag and drop alt')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.dragDropWithAltOnly"
                          (change)="onAppearanceBool('dragDropWithAltOnly', $event)"
                        />
                        <span>Drag-and-drop with Alt pressed only</span>
                      </label>

                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('full path window header')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.fullPathInWindowHeader"
                          (change)="onAppearanceBool('fullPathInWindowHeader', $event)"
                        />
                        <span>Always show full path in window header</span>
                      </label>

                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('smooth scrolling')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.smoothScrolling"
                          (change)="onAppearanceBool('smoothScrolling', $event)"
                        />
                        <span>Smooth scrolling</span>
                      </label>

                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('project colors main toolbar')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.useProjectColorsInMainToolbar"
                          (change)="onAppearanceBool('useProjectColorsInMainToolbar', $event)"
                        />
                        <span>Use project colors in main toolbar</span>
                      </label>

                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('display icons menu items')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.displayIconsInMenus"
                          (change)="onAppearanceBool('displayIconsInMenus', $event)"
                        />
                        <span>Display icons in menu items</span>
                      </label>

                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('keep popups open toggle')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.keepPopupsOpenForToggle"
                          (change)="onAppearanceBool('keepPopupsOpenForToggle', $event)"
                        />
                        <span>Keep popups open for toggle items</span>
                      </label>

                      @if (draft().appearance.useProjectColorsInMainToolbar) {
                        <div class="dc-row-inline">
                          <label class="dc-label-inline" for="dc-project-accent">
                            Project accent:
                          </label>
                          <input
                            id="dc-project-accent"
                            type="color"
                            class="dc-color-input"
                            [value]="draft().appearance.projectAccentColor ?? '#2563eb'"
                            (input)="onProjectAccentChange($event)"
                          />
                          @if (draft().appearance.projectAccentColor) {
                            <button
                              type="button"
                              class="dc-btn-subtle dc-btn-compact"
                              (click)="clearProjectAccent()"
                            >
                              Default
                            </button>
                          }
                        </div>
                      }
                    </div>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Tree Views &amp; Tool Windows</h2>
                    <div class="dc-two-col">
                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('tree indent guides')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.treeIndentGuides"
                          (change)="onAppearanceBool('treeIndentGuides', $event)"
                        />
                        <span>Show indent guides</span>
                      </label>

                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('smaller indents tree')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.treeSmallerIndents"
                          (change)="onAppearanceBool('treeSmallerIndents', $event)"
                        />
                        <span>Use smaller indents</span>
                      </label>

                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('show tool window bars')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.showToolWindowBars"
                          (change)="onAppearanceBool('showToolWindowBars', $event)"
                        />
                        <span>Show tool window bars</span>
                      </label>

                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('show tool window names')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().appearance.showToolWindowNames"
                          (change)="onAppearanceBool('showToolWindowNames', $event)"
                        />
                        <span>Show tool window names</span>
                      </label>
                    </div>

                    <!-- Mini Tool Window Layout Preview -->
                    <div class="dc-layout-preview" aria-label="Tool window layout preview">
                      <div class="dc-preview-toolbar">
                        <span class="dc-preview-dot"></span>
                        <span class="dc-preview-dot"></span>
                        <span class="dc-preview-dot"></span>
                        <span class="dc-preview-title">
                          {{
                            draft().appearance.fullPathInWindowHeader
                              ? '~/dev/dev-commander - main.ts'
                              : 'dev-commander'
                          }}
                        </span>
                      </div>
                      <div class="dc-preview-body">
                        @if (draft().appearance.showToolWindowBars) {
                          <div class="dc-preview-stripe">
                            {{ draft().appearance.showToolWindowNames ? 'Proj' : 'P' }}
                          </div>
                        }
                        <div class="dc-preview-toolwindow">Project</div>
                        <div class="dc-preview-editor">Editor</div>
                        @if (draft().appearance.showToolWindowBars) {
                          <div class="dc-preview-stripe">
                            {{ draft().appearance.showToolWindowNames ? 'AI' : 'A' }}
                          </div>
                        }
                      </div>
                    </div>
                  </div>
                </div>
              }

              <!-- ============================================================ -->
              <!-- PAGE 2: KEYMAP (img_setup_keymaps.png)                       -->
              <!-- ============================================================ -->
              @case ('keymap') {
                <div class="dc-page dc-keymap-page">
                  <div class="dc-keymap-toolbar">
                    <div class="dc-row-inline">
                      <label class="dc-label-inline" for="dc-keymap-profile">Keymap:</label>
                      <select
                        id="dc-keymap-profile"
                        class="dc-select"
                        [value]="draft().keymap.activeProfile"
                        (change)="onKeymapProfileChange($event)"
                      >
                        @for (prof of keymapProfiles; track prof.id) {
                          <option [value]="prof.id">{{ prof.label }}</option>
                        }
                      </select>

                      <label class="dc-label-inline" for="dc-keymap-category">Category:</label>
                      <select
                        id="dc-keymap-category"
                        class="dc-select dc-select-sm"
                        [value]="keymapCategoryFilter()"
                        (change)="onKeymapCategoryChange($event)"
                      >
                        <option value="ALL">All Categories</option>
                        @for (cat of actionCategories; track cat) {
                          <option [value]="cat">{{ cat }}</option>
                        }
                      </select>

                      <button
                        type="button"
                        class="dc-btn-subtle dc-btn-compact"
                        (click)="store.resetKeymapOverrides()"
                      >
                        Reset Overrides
                      </button>
                    </div>

                    <div class="dc-row-inline">
                      <label class="dc-sr-only" for="dc-keymap-search">
                        Filter actions by name or shortcut
                      </label>
                      <input
                        id="dc-keymap-search"
                        type="search"
                        class="dc-input dc-keymap-search"
                        [placeholder]="
                          keymapFilterByShortcut()
                            ? 'Press keys to filter by shortcut...'
                            : 'Filter by action name or shortcut...'
                        "
                        [value]="keymapFilterQuery()"
                        (input)="onKeymapSearchInput($event)"
                        (keydown)="onKeymapSearchKeydown($event)"
                      />
                      <button
                        type="button"
                        class="dc-btn-subtle dc-btn-compact"
                        [class.dc-btn-active]="keymapFilterByShortcut()"
                        [attr.aria-pressed]="keymapFilterByShortcut()"
                        (click)="toggleKeymapFilterByShortcut()"
                      >
                        Find Shortcut
                      </button>
                      @if (keymapFilterQuery()) {
                        <button
                          type="button"
                          class="dc-btn-subtle dc-btn-compact"
                          (click)="clearKeymapFilter()"
                        >
                          Clear
                        </button>
                      }
                    </div>
                  </div>

                  <!-- Virtualized Actions Table (GuiExpert Table) -->
                  <div class="dc-keymap-grid-wrap">
                    @if (filteredKeymapRows().length === 0) {
                      <div class="dc-empty-state">No actions match the current keymap filter.</div>
                    } @else {
                      <dc-data-grid
                        [tableModel]="keymapTableModel()"
                        [tableOptions]="keymapTableOptions"
                        ariaLabel="Keymap actions and shortcuts"
                      />
                    }
                  </div>

                  <!-- Inline Shortcut Assignment Strip -->
                  <div class="dc-keymap-editor" aria-label="Edit selected shortcut">
                    <div class="dc-row-inline">
                      <label class="dc-label-inline" for="dc-keymap-action-select">Action:</label>
                      <select
                        id="dc-keymap-action-select"
                        class="dc-select"
                        [value]="selectedKeymapActionId() ?? ''"
                        (change)="onKeymapActionSelectChange($event)"
                      >
                        @for (row of filteredKeymapRows(); track row.actionId) {
                          <option [value]="row.actionId">
                            {{ row.category }}: {{ row.title }} ({{ row.shortcut || 'unassigned' }})
                          </option>
                        }
                      </select>
                    </div>

                    <div class="dc-row-inline">
                      <label class="dc-label-inline" for="dc-keymap-chord-input">Shortcut:</label>
                      <input
                        id="dc-keymap-chord-input"
                        type="text"
                        class="dc-input dc-chord-input"
                        placeholder="Click & press key combination (e.g. Shift+Cmd+K)"
                        [value]="shortcutDraftInput()"
                        (input)="onShortcutDraftTextInput($event)"
                        (keydown)="onCaptureShortcutKeydown($event)"
                      />
                      <button
                        type="button"
                        class="dc-btn-primary dc-btn-compact"
                        [disabled]="!selectedKeymapActionId() || !shortcutDraftInput().trim()"
                        (click)="assignSelectedShortcut()"
                      >
                        Assign
                      </button>
                      <button
                        type="button"
                        class="dc-btn-subtle dc-btn-compact"
                        [disabled]="!selectedKeymapActionId()"
                        (click)="unassignSelectedShortcut()"
                      >
                        Clear
                      </button>
                      <button
                        type="button"
                        class="dc-btn-subtle dc-btn-compact"
                        [disabled]="!selectedKeymapActionId()"
                        (click)="resetSelectedShortcut()"
                      >
                        Default
                      </button>
                    </div>
                  </div>

                  <label class="dc-checkbox-label">
                    <input
                      type="checkbox"
                      [checked]="draft().keymap.useNationalLayouts"
                      (change)="onKeymapNationalLayoutChange($event)"
                    />
                    <span>Use national layouts for shortcuts</span>
                  </label>

                  <!-- Conflict Warning Bar (bottom of img_setup_keymaps.png) -->
                  @if (keymapConflicts().length > 0) {
                    <div class="dc-conflict-bar" role="alert" aria-live="polite">
                      <strong class="dc-conflict-heading">
                        Warning: {{ keymapConflicts().length }} shortcut
                        {{ keymapConflicts().length === 1 ? 'conflict' : 'conflicts' }} detected:
                      </strong>
                      <div class="dc-conflict-list">
                        @for (conflict of keymapConflicts().slice(0, 4); track conflict.shortcut) {
                          <button
                            type="button"
                            class="dc-conflict-pill"
                            (click)="filterByConflictShortcut(conflict.shortcut)"
                          >
                            {{ conflict.shortcut }} &mdash; {{ conflict.message }}
                          </button>
                        }
                      </div>
                    </div>
                  }
                </div>
              }

              <!-- ============================================================ -->
              <!-- PAGE 3: EDITOR > GENERAL (img_setup_editor_general.png)      -->
              <!-- ============================================================ -->
              @case ('editor-general') {
                <div class="dc-page">
                  <div class="dc-section">
                    <h2 class="dc-section-title">Mouse Control</h2>
                    <label
                      class="dc-checkbox-label"
                      [class.dc-search-hit]="matchesSearch('mouse wheel zoom font size')"
                    >
                      <input
                        type="checkbox"
                        [checked]="draft().editorGeneral.mouseWheelZoom"
                        (change)="onEditorGeneralBool('mouseWheelZoom', $event)"
                      />
                      <span>Change font size with Command+Mouse Wheel in:</span>
                    </label>
                    <div
                      class="dc-indent-row"
                      role="radiogroup"
                      aria-label="Mouse wheel zoom scope"
                    >
                      <label class="dc-checkbox-label">
                        <input
                          type="radio"
                          name="dc-wheel-scope"
                          value="active"
                          [disabled]="!draft().editorGeneral.mouseWheelZoom"
                          [checked]="draft().editorGeneral.mouseWheelZoomScope === 'active'"
                          (change)="onMouseWheelScopeChange('active')"
                        />
                        <span>Active editor</span>
                      </label>
                      <label class="dc-checkbox-label">
                        <input
                          type="radio"
                          name="dc-wheel-scope"
                          value="all"
                          [disabled]="!draft().editorGeneral.mouseWheelZoom"
                          [checked]="draft().editorGeneral.mouseWheelZoomScope === 'all'"
                          (change)="onMouseWheelScopeChange('all')"
                        />
                        <span>All editors</span>
                      </label>
                    </div>

                    <label
                      class="dc-checkbox-label"
                      [class.dc-search-hit]="matchesSearch('drag and drop code fragments')"
                    >
                      <input
                        type="checkbox"
                        [checked]="draft().editorGeneral.dragAndDropCode"
                        (change)="onEditorGeneralBool('dragAndDropCode', $event)"
                      />
                      <span>Move code fragments with drag-and-drop</span>
                    </label>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Soft Wraps</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('soft wrap globs files')"
                    >
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().editorGeneral.softWrapsEnabled"
                          (change)="onEditorGeneralBool('softWrapsEnabled', $event)"
                        />
                        <span>Soft-wrap these files:</span>
                      </label>
                      <input
                        type="text"
                        aria-label="Soft-wrap file glob patterns"
                        class="dc-input dc-input-grow"
                        [value]="draft().editorGeneral.softWrapGlobs"
                        (input)="onEditorGeneralText('softWrapGlobs', $event)"
                      />
                    </div>

                    <label class="dc-checkbox-label">
                      <input
                        type="checkbox"
                        [checked]="draft().editorGeneral.softWrapOriginalIndent"
                        (change)="onEditorGeneralBool('softWrapOriginalIndent', $event)"
                      />
                      <span>Use the original line's indent for wrapped fragments</span>
                    </label>

                    <div class="dc-row-inline dc-indent-row">
                      <label class="dc-label-inline" for="dc-soft-wrap-indent">
                        Add additional indent (symbols):
                      </label>
                      <input
                        id="dc-soft-wrap-indent"
                        type="number"
                        class="dc-input dc-input-num"
                        min="0"
                        max="16"
                        [value]="draft().editorGeneral.softWrapAdditionalIndent"
                        (input)="onEditorGeneralNumber('softWrapAdditionalIndent', $event)"
                      />
                    </div>

                    <label class="dc-checkbox-label">
                      <input
                        type="checkbox"
                        [checked]="draft().editorGeneral.softWrapIndicatorsCurrentLineOnly"
                        (change)="onEditorGeneralBool('softWrapIndicatorsCurrentLineOnly', $event)"
                      />
                      <span>Only show soft-wrap indicators for the current line</span>
                    </label>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Virtual Space</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('virtual space end of line tabs')"
                    >
                      <span class="dc-label-inline">Allow caret placement:</span>
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().editorGeneral.virtualSpaceAfterEol"
                          (change)="onEditorGeneralBool('virtualSpaceAfterEol', $event)"
                        />
                        <span>After the end of line</span>
                      </label>
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().editorGeneral.virtualSpaceInsideTabs"
                          (change)="onEditorGeneralBool('virtualSpaceInsideTabs', $event)"
                        />
                        <span>Inside tabs</span>
                      </label>
                    </div>
                    <label class="dc-checkbox-label">
                      <input
                        type="checkbox"
                        [checked]="draft().editorGeneral.virtualSpaceAtBottom"
                        (change)="onEditorGeneralBool('virtualSpaceAtBottom', $event)"
                      />
                      <span>Show virtual space at the bottom of the file</span>
                    </label>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Scroll Offset</h2>
                    <div
                      class="dc-two-col"
                      [class.dc-search-hit]="
                        matchesSearch('scroll offset vertical horizontal jump')
                      "
                    >
                      <div class="dc-row-inline">
                        <label class="dc-label-sm" for="dc-scroll-v-offset">
                          Vertical scroll offset:
                        </label>
                        <input
                          id="dc-scroll-v-offset"
                          type="number"
                          class="dc-input dc-input-num"
                          min="0"
                          max="20"
                          [value]="draft().editorGeneral.scrollOffsetVertical"
                          (input)="onEditorGeneralNumber('scrollOffsetVertical', $event)"
                        />
                      </div>
                      <div class="dc-row-inline">
                        <label class="dc-label-sm" for="dc-scroll-v-jump">
                          Vertical scroll jump:
                        </label>
                        <input
                          id="dc-scroll-v-jump"
                          type="number"
                          class="dc-input dc-input-num"
                          min="0"
                          max="20"
                          [value]="draft().editorGeneral.scrollJumpVertical"
                          (input)="onEditorGeneralNumber('scrollJumpVertical', $event)"
                        />
                      </div>
                      <div class="dc-row-inline">
                        <label class="dc-label-sm" for="dc-scroll-h-offset">
                          Horizontal scroll offset:
                        </label>
                        <input
                          id="dc-scroll-h-offset"
                          type="number"
                          class="dc-input dc-input-num"
                          min="0"
                          max="40"
                          [value]="draft().editorGeneral.scrollOffsetHorizontal"
                          (input)="onEditorGeneralNumber('scrollOffsetHorizontal', $event)"
                        />
                      </div>
                      <div class="dc-row-inline">
                        <label class="dc-label-sm" for="dc-scroll-h-jump">
                          Horizontal scroll jump:
                        </label>
                        <input
                          id="dc-scroll-h-jump"
                          type="number"
                          class="dc-input dc-input-num"
                          min="0"
                          max="40"
                          [value]="draft().editorGeneral.scrollJumpHorizontal"
                          (input)="onEditorGeneralNumber('scrollJumpHorizontal', $event)"
                        />
                      </div>
                    </div>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Caret Movement &amp; Scrolling</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('caret movement words line break')"
                    >
                      <label class="dc-label" for="dc-caret-words">When moving by words:</label>
                      <select
                        id="dc-caret-words"
                        class="dc-select"
                        [value]="draft().editorGeneral.caretMoveByWords"
                        (change)="onCaretWordMoveChange($event)"
                      >
                        <option value="currentBoundary">Jump to current word boundaries</option>
                        <option value="nextWordStart">Jump to next word start</option>
                        <option value="previousWordEnd">Jump to previous word end</option>
                      </select>
                    </div>
                    <div class="dc-row-inline">
                      <label class="dc-label" for="dc-caret-linebreak">Upon line break:</label>
                      <select
                        id="dc-caret-linebreak"
                        class="dc-select"
                        [value]="draft().editorGeneral.caretMoveLineBreak"
                        (change)="onCaretLineBreakChange($event)"
                      >
                        <option value="nextPreviousLine">
                          Jump to next/previous line boundaries
                        </option>
                        <option value="stopAtLineEnd">Stop at line start/end</option>
                      </select>
                    </div>
                    <label
                      class="dc-checkbox-label"
                      [class.dc-search-hit]="matchesSearch('smooth scrolling')"
                    >
                      <input
                        type="checkbox"
                        [checked]="draft().editorGeneral.smoothScrolling"
                        (change)="onEditorGeneralBool('smoothScrolling', $event)"
                      />
                      <span>Enable smooth scrolling</span>
                    </label>
                  </div>
                </div>
              }

              <!-- ============================================================ -->
              <!-- PAGE 4: EDITOR > GENERAL > APPEARANCE                        -->
              <!-- (img_setup_editor_appearance.png)                            -->
              <!-- ============================================================ -->
              @case ('editor-appearance') {
                <div class="dc-page">
                  <div class="dc-section">
                    <h2 class="dc-section-title">Caret</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('caret blink ms block')"
                    >
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.caretBlinkEnabled"
                          (change)="onEditorAppearanceBool('caretBlinkEnabled', $event)"
                        />
                        <span>Caret blinking (ms):</span>
                      </label>
                      <input
                        type="number"
                        aria-label="Caret blinking interval in milliseconds"
                        class="dc-input dc-input-num"
                        min="100"
                        max="2000"
                        step="50"
                        [disabled]="!draft().editorAppearance.caretBlinkEnabled"
                        [value]="draft().editorAppearance.caretBlinkMs"
                        (input)="onEditorAppearanceNumber('caretBlinkMs', $event)"
                      />
                    </div>

                    <div class="dc-two-col">
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.smoothCaretBlinking"
                          (change)="onEditorAppearanceBool('smoothCaretBlinking', $event)"
                        />
                        <span>Use smooth caret blinking</span>
                      </label>
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.blockCaret"
                          (change)="onEditorAppearanceBool('blockCaret', $event)"
                        />
                        <span>Use block caret</span>
                      </label>
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.fullLineHeightCaret"
                          (change)="onEditorAppearanceBool('fullLineHeightCaret', $event)"
                        />
                        <span>Use full line height caret</span>
                      </label>
                      <div class="dc-row-inline">
                        <label class="dc-label-inline" for="dc-smooth-caret-move">
                          Smooth caret movement:
                        </label>
                        <select
                          id="dc-smooth-caret-move"
                          class="dc-select dc-select-sm"
                          [value]="draft().editorAppearance.smoothCaretMovement"
                          (change)="onSmoothCaretMovementChange($event)"
                        >
                          <option value="off">Off</option>
                          <option value="snappy">Snappy</option>
                          <option value="smooth">Smooth</option>
                        </select>
                      </div>
                    </div>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Code Structure</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('hard wrap column guide')"
                    >
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.showHardWrapGuides"
                          (change)="onEditorAppearanceBool('showHardWrapGuides', $event)"
                        />
                        <span>Show hard wrap and visual guides at column:</span>
                      </label>
                      <input
                        type="number"
                        aria-label="Hard wrap guide column"
                        class="dc-input dc-input-num"
                        min="40"
                        max="240"
                        [disabled]="!draft().editorAppearance.showHardWrapGuides"
                        [value]="draft().editorAppearance.hardWrapColumn"
                        (input)="onEditorAppearanceNumber('hardWrapColumn', $event)"
                      />
                    </div>

                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('line numbers absolute relative hybrid')"
                    >
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.showLineNumbers"
                          (change)="onEditorAppearanceBool('showLineNumbers', $event)"
                        />
                        <span>Show line numbers:</span>
                      </label>
                      <select
                        aria-label="Line number display mode"
                        class="dc-select dc-select-sm"
                        [disabled]="!draft().editorAppearance.showLineNumbers"
                        [value]="draft().editorAppearance.lineNumberMode"
                        (change)="onLineNumberModeChange($event)"
                      >
                        <option value="absolute">Absolute</option>
                        <option value="relative">Relative</option>
                        <option value="hybrid">Hybrid</option>
                      </select>
                    </div>

                    <div class="dc-two-col">
                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('method separators')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.methodSeparators"
                          (change)="onEditorAppearanceBool('methodSeparators', $event)"
                        />
                        <span>Show method separators</span>
                      </label>
                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('indent guides')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.indentGuides"
                          (change)="onEditorAppearanceBool('indentGuides', $event)"
                        />
                        <span>Show indent guides</span>
                      </label>
                    </div>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Presentation</h2>
                    <label
                      class="dc-checkbox-label"
                      [class.dc-search-hit]="matchesSearch('highlight occurrences selected text')"
                    >
                      <input
                        type="checkbox"
                        [checked]="draft().editorAppearance.highlightOccurrences"
                        (change)="onEditorAppearanceBool('highlightOccurrences', $event)"
                      />
                      <span>Highlight occurrences of selected text</span>
                    </label>

                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="
                        matchesSearch('show whitespaces leading inner trailing selection')
                      "
                    >
                      <label class="dc-label" for="dc-show-whitespaces">Show whitespaces:</label>
                      <select
                        id="dc-show-whitespaces"
                        class="dc-select dc-select-sm"
                        [value]="draft().editorAppearance.showWhitespaces"
                        (change)="onWhitespaceModeChange($event)"
                      >
                        <option value="none">None</option>
                        <option value="leading">Leading</option>
                        <option value="inner">Inner</option>
                        <option value="trailing">Trailing</option>
                        <option value="selection">Selection</option>
                        <option value="all">All</option>
                      </select>
                    </div>

                    <div class="dc-two-col">
                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('render documentation comments')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.renderDocComments"
                          (change)="onEditorAppearanceBool('renderDocComments', $event)"
                        />
                        <span>Render documentation comments</span>
                      </label>
                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('editor font inlay hints')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.editorFontForInlayHints"
                          (change)="onEditorAppearanceBool('editorFontForInlayHints', $event)"
                        />
                        <span>Use editor font for inlay hints</span>
                      </label>
                    </div>

                    <!-- HTML/XML Tag Tree Highlighting (levels 1..6 & opacity) -->
                    <div
                      class="dc-tag-tree-box"
                      [class.dc-search-hit]="
                        matchesSearch('html xml tag tree highlighting levels opacity')
                      "
                    >
                      <label class="dc-checkbox-label">
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.tagTreeHighlighting"
                          (change)="onEditorAppearanceBool('tagTreeHighlighting', $event)"
                        />
                        <span>Enable HTML/XML tag tree highlighting</span>
                      </label>
                      <div class="dc-row-inline dc-indent-row">
                        <label class="dc-label-inline" for="dc-tag-levels">
                          Levels to highlight (1-6):
                        </label>
                        <input
                          id="dc-tag-levels"
                          type="number"
                          class="dc-input dc-input-num"
                          min="1"
                          max="6"
                          [disabled]="!draft().editorAppearance.tagTreeHighlighting"
                          [value]="draft().editorAppearance.tagTreeLevels"
                          (input)="onEditorAppearanceNumber('tagTreeLevels', $event)"
                        />
                        <label class="dc-label-inline" for="dc-tag-opacity">Opacity:</label>
                        <input
                          id="dc-tag-opacity"
                          type="number"
                          class="dc-input dc-input-num"
                          min="0.05"
                          max="1"
                          step="0.05"
                          [disabled]="!draft().editorAppearance.tagTreeHighlighting"
                          [value]="draft().editorAppearance.tagTreeOpacity"
                          (input)="onEditorAppearanceFloat('tagTreeOpacity', $event)"
                        />
                      </div>
                      @if (draft().editorAppearance.tagTreeHighlighting) {
                        <div class="dc-tag-levels-strip" aria-label="Tag tree depth preview">
                          @for (lvl of tagTreePreviewLevels; track lvl) {
                            <span
                              class="dc-tag-level-chip"
                              [class.enabled]="lvl <= draft().editorAppearance.tagTreeLevels"
                              [style.opacity]="
                                lvl <= draft().editorAppearance.tagTreeLevels
                                  ? Math.min(1, draft().editorAppearance.tagTreeOpacity + 0.35)
                                  : 0.2
                              "
                            >
                              L{{ lvl }}
                            </span>
                          }
                        </div>
                      }
                    </div>

                    <div class="dc-two-col">
                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('css color preview background')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.cssColorPreview"
                          (change)="onEditorAppearanceBool('cssColorPreview', $event)"
                        />
                        <span>Show CSS color preview as background</span>
                      </label>
                      <label
                        class="dc-checkbox-label"
                        [class.dc-search-hit]="matchesSearch('intention bulb code assistance')"
                      >
                        <input
                          type="checkbox"
                          [checked]="draft().editorAppearance.intentionBulb"
                          (change)="onEditorAppearanceBool('intentionBulb', $event)"
                        />
                        <span>Show intention bulb</span>
                      </label>
                    </div>
                  </div>
                </div>
              }

              <!-- ============================================================ -->
              <!-- PAGE 5: EDITOR > COLOR SCHEME LIVE-EDITOR                    -->
              <!-- (img_setup_color_scheme.png + _general.png)                  -->
              <!-- ============================================================ -->
              @case ('editor-color-scheme') {
                <div class="dc-page dc-color-scheme-page">
                  <!-- Scheme Management Bar -->
                  <div class="dc-scheme-bar">
                    <label class="dc-label-inline" for="dc-color-scheme-select">Scheme:</label>
                    <select
                      id="dc-color-scheme-select"
                      class="dc-select"
                      [value]="activeSchemeSelectValue()"
                      (change)="onSelectColorScheme($event)"
                    >
                      @if (customSchemeNames().length > 0) {
                        <optgroup label="Custom Schemes">
                          @for (name of customSchemeNames(); track name) {
                            <option [value]="name">{{ name }}</option>
                          }
                        </optgroup>
                      }
                      <optgroup label="Built-in Schemes">
                        @for (theme of allThemes(); track theme.id) {
                          <option
                            [value]="theme.id"
                            [selected]="theme.id === draft().appearance.editorSchemeId"
                          >
                            {{ theme.name }}
                          </option>
                        }
                      </optgroup>
                    </select>

                    <button
                      type="button"
                      class="dc-btn-subtle dc-btn-compact"
                      (click)="openSchemeAction('duplicate')"
                    >
                      Duplicate
                    </button>
                    <button
                      type="button"
                      class="dc-btn-subtle dc-btn-compact"
                      (click)="openSchemeAction('rename')"
                    >
                      Rename
                    </button>
                    <button
                      type="button"
                      class="dc-btn-subtle dc-btn-compact"
                      (click)="store.resetActiveColorScheme()"
                    >
                      Reset
                    </button>
                    <button
                      type="button"
                      class="dc-btn-subtle dc-btn-compact"
                      (click)="exportActiveColorScheme()"
                    >
                      Export Scheme
                    </button>
                    <button type="button" class="dc-link-btn" (click)="navigateTo('appearance')">
                      Change IDE Theme...
                    </button>
                  </div>

                  @if (schemeActionMode(); as actionMode) {
                    <div class="dc-scheme-action-row">
                      <label class="dc-label-inline" for="dc-scheme-name-input">
                        {{ actionMode === 'duplicate' ? 'Duplicate as:' : 'Rename to:' }}
                      </label>
                      <input
                        id="dc-scheme-name-input"
                        type="text"
                        class="dc-input"
                        [value]="schemeNameInput()"
                        (input)="onSchemeNameInput($event)"
                        (keydown.enter)="confirmSchemeAction()"
                      />
                      <button
                        type="button"
                        class="dc-btn-primary dc-btn-compact"
                        (click)="confirmSchemeAction()"
                      >
                        Save
                      </button>
                      <button
                        type="button"
                        class="dc-btn-subtle dc-btn-compact"
                        (click)="cancelSchemeAction()"
                      >
                        Cancel
                      </button>
                    </div>
                  }

                  <!-- Category Pills -->
                  <div
                    class="dc-category-strip"
                    role="tablist"
                    aria-label="Color scheme categories"
                  >
                    @for (cat of colorSchemeCategories; track cat.id) {
                      <button
                        type="button"
                        role="tab"
                        class="dc-cat-pill"
                        [class.active]="activeColorCategory() === cat.id"
                        [attr.aria-selected]="activeColorCategory() === cat.id"
                        (click)="selectColorCategory(cat.id)"
                      >
                        {{ cat.label }}
                      </button>
                    }
                  </div>

                  <!-- Token Selector + Style Inspector -->
                  <div class="dc-token-editor-grid">
                    <div
                      class="dc-token-list"
                      role="listbox"
                      aria-label="Tokens in selected category"
                    >
                      @for (token of tokensInActiveCategory(); track token.id) {
                        <button
                          type="button"
                          role="option"
                          class="dc-token-item"
                          [class.selected]="selectedTokenId() === token.id"
                          [attr.aria-selected]="selectedTokenId() === token.id"
                          (click)="selectColorToken(token.id)"
                        >
                          <span class="dc-token-name">{{ token.label }}</span>
                          <span
                            class="dc-token-swatch"
                            [style.backgroundColor]="
                              getTokenStyle(token.id).foreground ??
                              getTokenStyle(token.id).background ??
                              'transparent'
                            "
                          ></span>
                        </button>
                      }
                    </div>

                    @if (selectedToken(); as token) {
                      <div class="dc-token-inspector" aria-label="Token style properties">
                        <div class="dc-inspector-head">
                          <div>
                            <strong>{{ token.label }}</strong>
                            <span class="dc-inspector-meta">
                              {{ token.group }} &middot; {{ token.id }}
                            </span>
                          </div>
                          <button
                            type="button"
                            class="dc-btn-subtle dc-btn-compact"
                            (click)="store.resetColorTokenOverride(token.id)"
                          >
                            Reset Token
                          </button>
                        </div>

                        <div class="dc-inspector-row">
                          <label class="dc-checkbox-label">
                            <input
                              type="checkbox"
                              [checked]="selectedTokenStyle().foreground !== null"
                              (change)="toggleTokenColor('foreground', $event)"
                            />
                            <span>Foreground</span>
                          </label>
                          <input
                            type="color"
                            aria-label="Token foreground color"
                            class="dc-color-input"
                            [disabled]="selectedTokenStyle().foreground === null"
                            [value]="selectedTokenStyle().foreground ?? '#1f2328'"
                            (input)="onTokenColorChange('foreground', $event)"
                          />
                          <span
                            class="dc-swatch-chip"
                            [style.backgroundColor]="
                              selectedTokenStyle().foreground ?? 'transparent'
                            "
                          ></span>
                          <span class="dc-mono-val">
                            {{ selectedTokenStyle().foreground ?? 'Inherited' }}
                          </span>
                        </div>

                        <div class="dc-inspector-row">
                          <label class="dc-checkbox-label">
                            <input
                              type="checkbox"
                              [checked]="selectedTokenStyle().background !== null"
                              (change)="toggleTokenColor('background', $event)"
                            />
                            <span>Background</span>
                          </label>
                          <input
                            type="color"
                            aria-label="Token background color"
                            class="dc-color-input"
                            [disabled]="selectedTokenStyle().background === null"
                            [value]="selectedTokenStyle().background ?? '#fef3c7'"
                            (input)="onTokenColorChange('background', $event)"
                          />
                          <span
                            class="dc-swatch-chip"
                            [style.backgroundColor]="
                              selectedTokenStyle().background ?? 'transparent'
                            "
                          ></span>
                          <span class="dc-mono-val">
                            {{ selectedTokenStyle().background ?? 'None' }}
                          </span>
                        </div>

                        <div class="dc-inspector-row">
                          <label class="dc-checkbox-label">
                            <input
                              type="checkbox"
                              [checked]="selectedTokenStyle().errorStripe !== null"
                              (change)="toggleTokenColor('errorStripe', $event)"
                            />
                            <span>Error Stripe</span>
                          </label>
                          <input
                            type="color"
                            aria-label="Token scrollbar error stripe color"
                            class="dc-color-input"
                            [disabled]="selectedTokenStyle().errorStripe === null"
                            [value]="selectedTokenStyle().errorStripe ?? '#dc2626'"
                            (input)="onTokenColorChange('errorStripe', $event)"
                          />
                          <span
                            class="dc-swatch-chip"
                            [style.backgroundColor]="
                              selectedTokenStyle().errorStripe ?? 'transparent'
                            "
                          ></span>
                          <span class="dc-mono-val">
                            {{ selectedTokenStyle().errorStripe ?? 'None' }}
                          </span>
                        </div>

                        <div class="dc-style-flags">
                          <label class="dc-checkbox-label">
                            <input
                              type="checkbox"
                              [checked]="selectedTokenStyle().bold"
                              (change)="onTokenFlagChange('bold', $event)"
                            />
                            <span>Bold</span>
                          </label>
                          <label class="dc-checkbox-label">
                            <input
                              type="checkbox"
                              [checked]="selectedTokenStyle().italic"
                              (change)="onTokenFlagChange('italic', $event)"
                            />
                            <span>Italic</span>
                          </label>
                          <label class="dc-checkbox-label">
                            <input
                              type="checkbox"
                              [checked]="selectedTokenStyle().underwaved"
                              (change)="onTokenFlagChange('underwaved', $event)"
                            />
                            <span>Underwaved</span>
                          </label>
                        </div>
                      </div>
                    }
                  </div>

                  <!-- Interactive Live Code Preview (img_setup_color_scheme_general.png) -->
                  <div class="dc-live-preview-shell" aria-label="Interactive color scheme preview">
                    <div class="dc-preview-caption">
                      <span>Interactive Live Code Preview (click any token to inspect/edit)</span>
                      <span class="dc-mono-val">{{ activePreviewSchemeLabel() }}</span>
                    </div>

                    <div class="dc-preview-code-frame">
                      <div class="dc-preview-lines">
                        <!-- Line 1: TODO -->
                        <div class="dc-code-line">
                          <span class="dc-line-num">1</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'general.todo'"
                            [style.color]="getTokenStyle('general.todo').foreground"
                            [style.backgroundColor]="getTokenStyle('general.todo').background"
                            [style.fontWeight]="
                              getTokenStyle('general.todo').bold ? '700' : 'normal'
                            "
                            [style.fontStyle]="
                              getTokenStyle('general.todo').italic ? 'italic' : 'normal'
                            "
                            (click)="pickPreviewToken('general.todo')"
                          >
                            //TODO: Visit Dev Commander resources:
                          </button>
                        </div>

                        <!-- Line 2: Hyperlink -->
                        <div class="dc-code-line">
                          <span class="dc-line-num">2</span>
                          <span>Repository: </span>
                          <button
                            type="button"
                            class="dc-code-token dc-token-underline"
                            [class.token-selected]="selectedTokenId() === 'general.hyperlink'"
                            [style.color]="getTokenStyle('general.hyperlink').foreground"
                            [style.backgroundColor]="getTokenStyle('general.hyperlink').background"
                            [style.fontWeight]="
                              getTokenStyle('general.hyperlink').bold ? '700' : 'normal'
                            "
                            (click)="pickPreviewToken('general.hyperlink')"
                          >
                            https://github.com/krocon/dev-commander
                          </button>
                        </div>

                        <!-- Line 3: Followed Hyperlink -->
                        <div class="dc-code-line">
                          <span class="dc-line-num">3</span>
                          <span>Docs: </span>
                          <button
                            type="button"
                            class="dc-code-token dc-token-underline"
                            [class.token-selected]="
                              selectedTokenId() === 'general.hyperlinkFollowed'
                            "
                            [style.color]="getTokenStyle('general.hyperlinkFollowed').foreground"
                            [style.backgroundColor]="
                              getTokenStyle('general.hyperlinkFollowed').background
                            "
                            (click)="pickPreviewToken('general.hyperlinkFollowed')"
                          >
                            ReferenceHyperlink
                          </button>
                        </div>

                        <!-- Line 4: Language syntax line -->
                        <div class="dc-code-line">
                          <span class="dc-line-num">4</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'lang.keyword'"
                            [style.color]="getTokenStyle('lang.keyword').foreground"
                            [style.backgroundColor]="getTokenStyle('lang.keyword').background"
                            [style.fontWeight]="
                              getTokenStyle('lang.keyword').bold ? '700' : 'normal'
                            "
                            (click)="pickPreviewToken('lang.keyword')"
                          >
                            export const
                          </button>
                          <span>&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'lang.function'"
                            [style.color]="getTokenStyle('lang.function').foreground"
                            [style.backgroundColor]="getTokenStyle('lang.function').background"
                            (click)="pickPreviewToken('lang.function')"
                          >
                            computeFrame
                          </button>
                          <span>&nbsp;=&nbsp;(</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'lang.number'"
                            [style.color]="getTokenStyle('lang.number').foreground"
                            (click)="pickPreviewToken('lang.number')"
                          >
                            42
                          </button>
                          <span>,&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'lang.string'"
                            [style.color]="getTokenStyle('lang.string').foreground"
                            (click)="pickPreviewToken('lang.string')"
                          >
                            "Dev Commander"
                          </button>
                          <span>);&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'lang.comment'"
                            [style.color]="getTokenStyle('lang.comment').foreground"
                            [style.fontStyle]="
                              getTokenStyle('lang.comment').italic ? 'italic' : 'normal'
                            "
                            (click)="pickPreviewToken('lang.comment')"
                          >
                            // Frame slice
                          </button>
                        </div>

                        <!-- Line 5: Search & Identifier under caret -->
                        <div class="dc-code-line">
                          <span class="dc-line-num">5</span>
                          <span>Search:&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="
                              selectedTokenId() === 'general.identifierUnderCaret'
                            "
                            [style.color]="getTokenStyle('general.identifierUnderCaret').foreground"
                            [style.backgroundColor]="
                              getTokenStyle('general.identifierUnderCaret').background
                            "
                            (click)="pickPreviewToken('general.identifierUnderCaret')"
                          >
                            result
                          </button>
                          <span>&nbsp;=&nbsp;"</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'general.searchResult'"
                            [style.color]="getTokenStyle('general.searchResult').foreground"
                            [style.backgroundColor]="
                              getTokenStyle('general.searchResult').background
                            "
                            (click)="pickPreviewToken('general.searchResult')"
                          >
                            text
                          </button>
                          <span>,&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'general.searchResult'"
                            [style.color]="getTokenStyle('general.searchResult').foreground"
                            [style.backgroundColor]="
                              getTokenStyle('general.searchResult').background
                            "
                            (click)="pickPreviewToken('general.searchResult')"
                          >
                            text
                          </button>
                          <span>";</span>
                        </div>

                        <!-- Line 6: Folded Text -->
                        <div class="dc-code-line">
                          <span class="dc-line-num">6</span>
                          <button
                            type="button"
                            class="dc-code-token dc-token-box"
                            [class.token-selected]="selectedTokenId() === 'general.foldedText'"
                            [style.color]="getTokenStyle('general.foldedText').foreground"
                            [style.backgroundColor]="getTokenStyle('general.foldedText').background"
                            (click)="pickPreviewToken('general.foldedText')"
                          >
                            Folded text with highlighting
                          </button>
                        </div>

                        <!-- Line 7: Live Template & Injected Language -->
                        <div class="dc-code-line">
                          <span class="dc-line-num">7</span>
                          <span>Live template:&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token dc-token-box"
                            [class.token-selected]="
                              selectedTokenId() === 'general.liveTemplateActive'
                            "
                            [style.color]="getTokenStyle('general.liveTemplateActive').foreground"
                            [style.backgroundColor]="
                              getTokenStyle('general.liveTemplateActive').background
                            "
                            [style.fontWeight]="
                              getTokenStyle('general.liveTemplateActive').bold ? '700' : 'normal'
                            "
                            (click)="pickPreviewToken('general.liveTemplateActive')"
                          >
                            active
                          </button>
                          <span>&nbsp;&middot;&nbsp;Injected:&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="
                              selectedTokenId() === 'general.injectedLanguage'
                            "
                            [style.color]="getTokenStyle('general.injectedLanguage').foreground"
                            [style.backgroundColor]="
                              getTokenStyle('general.injectedLanguage').background
                            "
                            (click)="pickPreviewToken('general.injectedLanguage')"
                          >
                            .(gif|jpg|png)$
                          </button>
                        </div>

                        <!-- Line 8: Inspections - Error & Warning -->
                        <div class="dc-code-line">
                          <span class="dc-line-num">8</span>
                          <span>Inspections:&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'general.error'"
                            [class.dc-token-wave]="getTokenStyle('general.error').underwaved"
                            [style.color]="getTokenStyle('general.error').foreground"
                            [style.backgroundColor]="getTokenStyle('general.error').background"
                            (click)="pickPreviewToken('general.error')"
                          >
                            Error
                          </button>
                          <span>&nbsp;&middot;&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'general.warning'"
                            [class.dc-token-wave]="getTokenStyle('general.warning').underwaved"
                            [style.color]="getTokenStyle('general.warning').foreground"
                            [style.backgroundColor]="getTokenStyle('general.warning').background"
                            (click)="pickPreviewToken('general.warning')"
                          >
                            Warning
                          </button>
                          <span>&nbsp;&middot;&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'general.weakWarning'"
                            [class.dc-token-wave]="getTokenStyle('general.weakWarning').underwaved"
                            [style.color]="getTokenStyle('general.weakWarning').foreground"
                            (click)="pickPreviewToken('general.weakWarning')"
                          >
                            Weak warning
                          </button>
                        </div>

                        <!-- Line 9: Deprecated, Unused, Unknown -->
                        <div class="dc-code-line">
                          <span class="dc-line-num">9</span>
                          <button
                            type="button"
                            class="dc-code-token dc-token-strike"
                            [class.token-selected]="selectedTokenId() === 'general.deprecated'"
                            [style.color]="getTokenStyle('general.deprecated').foreground"
                            (click)="pickPreviewToken('general.deprecated')"
                          >
                            Deprecated symbol
                          </button>
                          <span>&nbsp;&middot;&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'general.unused'"
                            [style.color]="getTokenStyle('general.unused').foreground"
                            [style.fontStyle]="
                              getTokenStyle('general.unused').italic ? 'italic' : 'normal'
                            "
                            (click)="pickPreviewToken('general.unused')"
                          >
                            Unused symbol
                          </button>
                          <span>&nbsp;&middot;&nbsp;</span>
                          <button
                            type="button"
                            class="dc-code-token"
                            [class.token-selected]="selectedTokenId() === 'general.unknownSymbol'"
                            [class.dc-token-wave]="
                              getTokenStyle('general.unknownSymbol').underwaved
                            "
                            [style.color]="getTokenStyle('general.unknownSymbol').foreground"
                            [style.fontWeight]="
                              getTokenStyle('general.unknownSymbol').bold ? '700' : 'normal'
                            "
                            (click)="pickPreviewToken('general.unknownSymbol')"
                          >
                            Unknown symbol
                          </button>
                        </div>
                      </div>

                      <!-- Scrollbar Error/Warning Stripe Rail -->
                      <div class="dc-stripe-rail" aria-label="Scrollbar indicator stripes">
                        @for (stripe of previewStripes(); track stripe.tokenId) {
                          <button
                            type="button"
                            class="dc-stripe-mark"
                            [attr.aria-label]="'Inspect ' + stripe.label + ' stripe'"
                            [title]="stripe.label"
                            [style.top.%]="stripe.topPercent"
                            [style.backgroundColor]="stripe.color"
                            (click)="pickPreviewToken(stripe.tokenId)"
                          ></button>
                        }
                      </div>
                    </div>
                  </div>
                </div>
              }

              <!-- ============================================================ -->
              <!-- PAGE 6: VERSION CONTROL                                      -->
              <!-- ============================================================ -->
              @case ('version-control') {
                <div class="dc-page">
                  <div class="dc-section">
                    <h2 class="dc-section-title">Git &amp; Diff</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('git fetch interval')"
                    >
                      <label class="dc-label" for="dc-vcs-fetch">
                        Auto-fetch interval (minutes, 0 = off):
                      </label>
                      <input
                        id="dc-vcs-fetch"
                        type="number"
                        class="dc-input dc-input-num"
                        min="0"
                        max="120"
                        [value]="draft().versionControl.autoFetchMinutes"
                        (input)="onVcsAutoFetchChange($event)"
                      />
                    </div>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('diff side by side unified')"
                    >
                      <label class="dc-label" for="dc-vcs-diff-mode">Default diff layout:</label>
                      <select
                        id="dc-vcs-diff-mode"
                        class="dc-select dc-select-sm"
                        [value]="draft().versionControl.defaultDiffMode"
                        (change)="onVcsDiffModeChange($event)"
                      >
                        <option value="sideBySide">Side-by-side</option>
                        <option value="unified">Unified</option>
                      </select>
                    </div>
                    <label
                      class="dc-checkbox-label"
                      [class.dc-search-hit]="matchesSearch('gpg sign commits')"
                    >
                      <input
                        type="checkbox"
                        [checked]="draft().versionControl.signCommits"
                        (change)="onVcsBool('signCommits', $event)"
                      />
                      <span>Sign Git commits with GPG / SSH key</span>
                    </label>
                    <label
                      class="dc-checkbox-label"
                      [class.dc-search-hit]="matchesSearch('inline blame gutter')"
                    >
                      <input
                        type="checkbox"
                        [checked]="draft().versionControl.showInlineBlame"
                        (change)="onVcsBool('showInlineBlame', $event)"
                      />
                      <span>Show Git blame annotations in editor gutter</span>
                    </label>
                  </div>
                </div>
              }

              <!-- ============================================================ -->
              <!-- PAGE 7: DIRECTORIES                                          -->
              <!-- ============================================================ -->
              @case ('directories') {
                <div class="dc-page">
                  <div class="dc-section">
                    <h2 class="dc-section-title">Workspace Directories</h2>
                    <div
                      class="dc-field-stack"
                      [class.dc-search-hit]="matchesSearch('excluded directories node_modules')"
                    >
                      <label class="dc-label" for="dc-dir-excluded">
                        Excluded folders (semicolon-separated):
                      </label>
                      <input
                        id="dc-dir-excluded"
                        type="text"
                        class="dc-input"
                        [value]="draft().directories.excludedPatterns"
                        (input)="onDirectoriesText('excludedPatterns', $event)"
                      />
                    </div>
                    <div
                      class="dc-field-stack"
                      [class.dc-search-hit]="matchesSearch('source roots packages crates')"
                    >
                      <label class="dc-label" for="dc-dir-sources">
                        Source roots (semicolon-separated):
                      </label>
                      <input
                        id="dc-dir-sources"
                        type="text"
                        class="dc-input"
                        [value]="draft().directories.sourceRoots"
                        (input)="onDirectoriesText('sourceRoots', $event)"
                      />
                    </div>
                    <label class="dc-checkbox-label">
                      <input
                        type="checkbox"
                        [checked]="draft().directories.hideIgnoredFiles"
                        (change)="onDirectoriesBool('hideIgnoredFiles', $event)"
                      />
                      <span>Hide Git-ignored files in Project Explorer</span>
                    </label>
                  </div>
                </div>
              }

              <!-- ============================================================ -->
              <!-- PAGE 8: BUILD, EXECUTION, DEPLOYMENT                         -->
              <!-- ============================================================ -->
              @case ('build-deployment') {
                <div class="dc-page">
                  <div class="dc-section">
                    <h2 class="dc-section-title">Build &amp; Run</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('parallel jobs build')"
                    >
                      <label class="dc-label" for="dc-build-jobs">Parallel build jobs:</label>
                      <input
                        id="dc-build-jobs"
                        type="number"
                        class="dc-input dc-input-num"
                        min="1"
                        max="32"
                        [value]="draft().buildDeployment.parallelJobs"
                        (input)="onBuildJobsChange($event)"
                      />
                    </div>
                    <label
                      class="dc-checkbox-label"
                      [class.dc-search-hit]="matchesSearch('auto save before run')"
                    >
                      <input
                        type="checkbox"
                        [checked]="draft().buildDeployment.autoSaveBeforeRun"
                        (change)="onBuildBool('autoSaveBeforeRun', $event)"
                      />
                      <span>Save all modified files before running scripts</span>
                    </label>
                    <label class="dc-checkbox-label">
                      <input
                        type="checkbox"
                        [checked]="draft().buildDeployment.openRunToolWindowOnStart"
                        (change)="onBuildBool('openRunToolWindowOnStart', $event)"
                      />
                      <span>Focus Run / Terminal tool window when starting a task</span>
                    </label>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Docker Deployment</h2>
                    <div
                      class="dc-field-stack"
                      [class.dc-search-hit]="matchesSearch('docker socket registry')"
                    >
                      <label class="dc-label" for="dc-build-docker-socket">
                        Docker daemon socket:
                      </label>
                      <input
                        id="dc-build-docker-socket"
                        type="text"
                        class="dc-input"
                        [value]="draft().languagesAndTools.dockerSocket"
                        (input)="onLangToolsText('dockerSocket', $event)"
                      />
                    </div>
                  </div>
                </div>
              }

              <!-- ============================================================ -->
              <!-- PAGE 9: LANGUAGES & FRAMEWORKS                               -->
              <!-- ============================================================ -->
              @case ('languages-frameworks') {
                <div class="dc-page">
                  <div class="dc-section">
                    <h2 class="dc-section-title">Node.js &amp; Package Manager</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('node pnpm npm yarn package manager')"
                    >
                      <label class="dc-label" for="dc-lt-pkg-mgr">Package manager:</label>
                      <select
                        id="dc-lt-pkg-mgr"
                        class="dc-select dc-select-sm"
                        [value]="draft().languagesAndTools.packageManager"
                        (change)="onPackageManagerChange($event)"
                      >
                        <option value="pnpm">pnpm</option>
                        <option value="npm">npm</option>
                        <option value="yarn">yarn</option>
                      </select>
                    </div>
                    <div class="dc-field-stack">
                      <label class="dc-label" for="dc-lt-pkg-path">Package manager path:</label>
                      <input
                        id="dc-lt-pkg-path"
                        type="text"
                        class="dc-input"
                        [value]="draft().languagesAndTools.packageManagerPath"
                        (input)="onLangToolsText('packageManagerPath', $event)"
                      />
                    </div>
                    <div class="dc-field-stack">
                      <label class="dc-label" for="dc-lt-node-path">Node interpreter path:</label>
                      <input
                        id="dc-lt-node-path"
                        type="text"
                        class="dc-input"
                        [value]="draft().languagesAndTools.nodePath"
                        (input)="onLangToolsText('nodePath', $event)"
                      />
                    </div>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Language Servers (TypeScript, Rust, SQL)</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('typescript lsp server mode')"
                    >
                      <label class="dc-label" for="dc-lt-ts-mode">TypeScript Server mode:</label>
                      <select
                        id="dc-lt-ts-mode"
                        class="dc-select"
                        [value]="draft().languagesAndTools.tsServerMode"
                        (change)="onTsServerModeChange($event)"
                      >
                        <option value="workspace">Use workspace TypeScript</option>
                        <option value="bundled">Use bundled TypeScript</option>
                        <option value="disabled">Disabled</option>
                      </select>
                    </div>

                    <div
                      class="dc-field-stack"
                      [class.dc-search-hit]="matchesSearch('rust analyzer lsp path')"
                    >
                      <label class="dc-label" for="dc-lt-rust-path">rust-analyzer binary:</label>
                      <input
                        id="dc-lt-rust-path"
                        type="text"
                        class="dc-input"
                        [value]="draft().languagesAndTools.rustAnalyzerPath"
                        (input)="onLangToolsText('rustAnalyzerPath', $event)"
                      />
                    </div>

                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('sql dialect postgresql sqlite mysql')"
                    >
                      <label class="dc-label" for="dc-lt-sql-dialect">Default SQL dialect:</label>
                      <select
                        id="dc-lt-sql-dialect"
                        class="dc-select dc-select-sm"
                        [value]="draft().languagesAndTools.sqlDefaultDialect"
                        (change)="onSqlDialectChange($event)"
                      >
                        <option value="postgresql">PostgreSQL</option>
                        <option value="sqlite">SQLite</option>
                        <option value="mysql">MySQL</option>
                      </select>
                    </div>
                  </div>
                </div>
              }

              <!-- ============================================================ -->
              <!-- PAGE 10: TOOLS (Terminal, Docker, AI Assistants)             -->
              <!-- ============================================================ -->
              @case ('tools') {
                <div class="dc-page">
                  <div class="dc-section">
                    <h2 class="dc-section-title">Terminal / Shell Console</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('default shell zsh bash pwsh terminal')"
                    >
                      <label class="dc-label" for="dc-tools-shell">Default shell:</label>
                      <select
                        id="dc-tools-shell"
                        class="dc-select dc-select-sm"
                        [value]="draft().languagesAndTools.defaultShell"
                        (change)="onDefaultShellChange($event)"
                      >
                        <option value="zsh">zsh</option>
                        <option value="bash">bash</option>
                        <option value="pwsh">pwsh (PowerShell)</option>
                      </select>
                    </div>
                    <div class="dc-row-inline">
                      <label class="dc-label" for="dc-tools-cursor">Cursor shape:</label>
                      <select
                        id="dc-tools-cursor"
                        class="dc-select dc-select-sm"
                        [value]="draft().languagesAndTools.terminalCursorShape"
                        (change)="onTerminalCursorChange($event)"
                      >
                        <option value="bar">Vertical Bar</option>
                        <option value="block">Block</option>
                        <option value="underline">Underline</option>
                      </select>
                    </div>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">Docker &amp; Container Registries</h2>
                    <div
                      class="dc-field-stack"
                      [class.dc-search-hit]="matchesSearch('docker socket path')"
                    >
                      <label class="dc-label" for="dc-tools-docker-sock">Docker socket:</label>
                      <input
                        id="dc-tools-docker-sock"
                        type="text"
                        class="dc-input"
                        [value]="draft().languagesAndTools.dockerSocket"
                        (input)="onLangToolsText('dockerSocket', $event)"
                      />
                    </div>
                    <div class="dc-field-stack">
                      <label class="dc-label" for="dc-tools-docker-reg">
                        Default container registry URL:
                      </label>
                      <input
                        id="dc-tools-docker-reg"
                        type="url"
                        class="dc-input"
                        [value]="draft().languagesAndTools.dockerDefaultRegistry"
                        (input)="onLangToolsText('dockerDefaultRegistry', $event)"
                      />
                    </div>
                  </div>

                  <div class="dc-section">
                    <h2 class="dc-section-title">AI Assistant &amp; CLI Agents</h2>
                    <div
                      class="dc-row-inline"
                      [class.dc-search-hit]="matchesSearch('ai provider claude gemini codex')"
                    >
                      <label class="dc-label" for="dc-tools-ai-provider">
                        Default AI provider:
                      </label>
                      <select
                        id="dc-tools-ai-provider"
                        class="dc-select"
                        [value]="draft().languagesAndTools.aiDefaultProvider"
                        (change)="onAiProviderChange($event)"
                      >
                        <option value="claude-code">Claude Code</option>
                        <option value="gemini-cli">Gemini CLI</option>
                        <option value="codex">ChatGPT / Codex CLI</option>
                      </select>
                    </div>
                    <label class="dc-checkbox-label">
                      <input
                        type="checkbox"
                        [checked]="draft().languagesAndTools.aiInlineCompletionEnabled"
                        (change)="onAiInlineCompletionChange($event)"
                      />
                      <span>Enable inline AI code suggestions</span>
                    </label>
                  </div>
                </div>
              }
            }
          </div>
        </section>
      </div>

      <!-- Modal Footer: Dirty Indicator + Cancel / Apply / OK -->
      <div dcModalFooter class="dc-settings-footer">
        <span class="dc-dirty-pill" [class.dirty]="store.isDirty()" aria-live="polite">
          {{ store.isDirty() ? 'Unsaved changes' : 'No pending changes' }}
        </span>
        <div class="dc-footer-buttons">
          <button type="button" class="dc-btn-subtle" (click)="onCancel()">Cancel</button>
          <button
            type="button"
            class="dc-btn-subtle"
            [disabled]="!store.isDirty()"
            (click)="onApply()"
          >
            Apply
          </button>
          <button type="button" class="dc-btn-primary" (click)="onOk()">OK</button>
        </div>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-sr-only {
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

    .dc-settings-shell {
      display: grid;
      grid-template-columns: 230px minmax(0, 1fr);
      gap: 12px;
      height: min(72vh, 620px);
      min-height: 440px;
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
    }

    .dc-settings-sidebar {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding-right: 10px;
      border-right: 1px solid var(--dc-border-subtle);
      min-height: 0;
      overflow: hidden;
    }

    .dc-sidebar-search {
      display: flex;
      gap: 6px;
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
      flex: 1;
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
      font-family: var(--dc-font-mono);
      font-size: 11px;
      flex-shrink: 0;
    }

    .dc-tree-toggle:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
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
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-tree-children {
      display: flex;
      flex-direction: column;
      gap: 2px;
      padding-left: 22px;
    }

    .dc-tree-child {
      padding: 5px 8px;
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
      flex-shrink: 0;
    }

    .dc-header-left,
    .dc-header-actions,
    .dc-nav-history {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }

    .dc-breadcrumb {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
      overflow: hidden;
    }

    .dc-crumb {
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .dc-crumb.current {
      color: var(--dc-text);
      font-weight: 600;
    }

    .dc-crumb-sep {
      color: var(--dc-text-muted);
      font-size: 11px;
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

    .dc-page {
      display: flex;
      flex-direction: column;
      gap: 14px;
    }

    .dc-section {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding-bottom: 12px;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-section:last-child {
      border-bottom: none;
    }

    .dc-section-title {
      margin: 0 0 2px;
      font-size: 12px;
      font-weight: 600;
      color: var(--dc-text-muted);
      text-transform: uppercase;
      letter-spacing: 0.03em;
    }

    .dc-row-inline {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 8px;
    }

    .dc-indent-row {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 10px;
      padding-left: 22px;
    }

    .dc-field-stack {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-two-col {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
      gap: 8px 16px;
    }

    .dc-label {
      min-width: 145px;
      color: var(--dc-text);
    }

    .dc-label-sm {
      min-width: 155px;
      color: var(--dc-text);
    }

    .dc-label-inline {
      color: var(--dc-text);
      white-space: nowrap;
    }

    .dc-help {
      font-size: 11px;
      color: var(--dc-text-muted);
      padding-left: 22px;
    }

    .dc-checkbox-label {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      cursor: pointer;
      color: var(--dc-text);
    }

    .dc-input,
    .dc-select {
      height: 28px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font: inherit;
    }

    .dc-input:focus-visible,
    .dc-select:focus-visible,
    .dc-textarea:focus-visible,
    .dc-btn-subtle:focus-visible,
    .dc-btn-primary:focus-visible,
    .dc-tree-item:focus-visible,
    .dc-code-token:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-input-grow {
      flex: 1;
      min-width: 180px;
    }

    .dc-input-num {
      width: 74px;
    }

    .dc-select-sm {
      min-width: 120px;
    }

    .dc-color-input {
      width: 30px;
      height: 24px;
      padding: 1px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      cursor: pointer;
    }

    .dc-search-hit {
      padding: 4px 6px;
      border-radius: var(--dc-radius-sm);
      background: color-mix(in oklab, var(--dc-accent) 14%, transparent);
      outline: 1px solid color-mix(in oklab, var(--dc-accent) 45%, transparent);
    }

    /* Tool Window Layout Mini-Preview */
    .dc-layout-preview {
      margin-top: 4px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-canvas);
      overflow: hidden;
      max-width: 380px;
    }

    .dc-preview-toolbar {
      display: flex;
      align-items: center;
      gap: 5px;
      padding: 4px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
    }

    .dc-preview-dot {
      width: 7px;
      height: 7px;
      border-radius: 50%;
      background: var(--dc-border);
    }

    .dc-preview-title {
      color: var(--dc-text-muted);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-preview-body {
      display: flex;
      height: 62px;
      gap: 4px;
      padding: 4px;
    }

    .dc-preview-stripe {
      width: 28px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-header);
      border: 1px solid var(--dc-border-subtle);
      display: flex;
      align-items: center;
      justify-content: center;
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-preview-toolwindow {
      width: 82px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-toolwindow);
      border: 1px solid var(--dc-border-subtle);
      display: flex;
      align-items: center;
      justify-content: center;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-preview-editor {
      flex: 1;
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--ed-text);
      border: 1px solid var(--dc-border-subtle);
      display: flex;
      align-items: center;
      justify-content: center;
      font-size: 11px;
    }

    /* Keymap Page */
    .dc-keymap-page {
      height: 100%;
    }

    .dc-keymap-toolbar {
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-keymap-search {
      flex: 1;
      min-width: 200px;
    }

    .dc-keymap-grid-wrap {
      height: 230px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      overflow: hidden;
      background: var(--dc-bg-surface);
    }

    .dc-keymap-grid-wrap :is(.ge-table-col-div-0, .ge-table-header .ge-table-col-div-0) {
      text-align: start;
      padding-inline-start: 10px;
    }

    .dc-keymap-editor {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
    }

    .dc-chord-input {
      flex: 1;
      min-width: 180px;
      font-family: var(--dc-font-mono);
    }

    .dc-conflict-bar {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-warning);
      background: color-mix(in oklab, var(--dc-warning) 14%, transparent);
    }

    .dc-conflict-heading {
      font-size: 12px;
      color: var(--dc-text);
    }

    .dc-conflict-list {
      display: flex;
      flex-wrap: wrap;
      gap: 6px;
    }

    .dc-conflict-pill {
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-warning);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-conflict-pill:hover {
      background: var(--dc-bg-hover);
    }

    /* Tag Tree Highlighting */
    .dc-tag-tree-box {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
    }

    .dc-tag-levels-strip {
      display: flex;
      gap: 6px;
      padding-left: 22px;
    }

    .dc-tag-level-chip {
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-tag-level-chip.enabled {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
    }

    /* Color Scheme Page */
    .dc-scheme-bar,
    .dc-scheme-action-row {
      display: flex;
      align-items: center;
      flex-wrap: wrap;
      gap: 6px;
    }

    .dc-link-btn {
      border: none;
      background: transparent;
      color: var(--dc-accent);
      font: inherit;
      cursor: pointer;
      text-decoration: underline;
      padding: 2px 4px;
    }

    .dc-category-strip {
      display: flex;
      flex-wrap: wrap;
      gap: 4px;
    }

    .dc-cat-pill {
      padding: 4px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }

    .dc-cat-pill:hover {
      background: var(--dc-bg-hover);
    }

    .dc-cat-pill.active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
      font-weight: 600;
    }

    .dc-token-editor-grid {
      display: grid;
      grid-template-columns: minmax(170px, 220px) minmax(0, 1fr);
      gap: 10px;
    }

    .dc-token-list {
      display: flex;
      flex-direction: column;
      gap: 2px;
      max-height: 175px;
      overflow-y: auto;
      padding: 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
    }

    .dc-token-item {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 5px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
      text-align: left;
      cursor: pointer;
    }

    .dc-token-item:hover {
      background: var(--dc-bg-hover);
    }

    .dc-token-item.selected {
      background: var(--dc-bg-selected);
      font-weight: 600;
    }

    .dc-token-swatch,
    .dc-swatch-chip {
      width: 14px;
      height: 14px;
      border-radius: 3px;
      border: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-token-inspector {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 8px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
    }

    .dc-inspector-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-inspector-meta {
      display: block;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-inspector-row {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    .dc-style-flags {
      display: flex;
      align-items: center;
      gap: 14px;
      padding-top: 2px;
    }

    .dc-mono-val {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    /* Interactive Live Code Preview */
    .dc-live-preview-shell {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .dc-preview-caption {
      display: flex;
      justify-content: space-between;
      align-items: center;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-preview-code-frame {
      display: grid;
      grid-template-columns: minmax(0, 1fr) 14px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 12px;
      overflow: hidden;
    }

    .dc-preview-lines {
      display: flex;
      flex-direction: column;
      padding: 6px 8px;
      gap: 3px;
      overflow-x: auto;
    }

    .dc-code-line {
      display: flex;
      align-items: center;
      white-space: nowrap;
      line-height: 1.5;
    }

    .dc-line-num {
      width: 24px;
      text-align: right;
      padding-right: 10px;
      color: var(--ed-gutter-fg);
      user-select: none;
      flex-shrink: 0;
    }

    .dc-code-token {
      border: 1px solid transparent;
      border-radius: 3px;
      padding: 0 3px;
      background: transparent;
      color: inherit;
      font: inherit;
      cursor: pointer;
      line-height: inherit;
    }

    .dc-code-token:hover {
      border-color: var(--dc-border);
    }

    .dc-code-token.token-selected {
      border-color: var(--dc-accent);
      box-shadow: var(--dc-focus-ring);
    }

    .dc-token-underline {
      text-decoration: underline;
    }

    .dc-token-strike {
      text-decoration: line-through;
    }

    .dc-token-wave {
      text-decoration-line: underline;
      text-decoration-style: wavy;
    }

    .dc-token-box {
      border-color: var(--dc-border);
    }

    .dc-stripe-rail {
      position: relative;
      background: var(--ed-gutter-bg);
      border-left: 1px solid var(--dc-border-subtle);
    }

    .dc-stripe-mark {
      position: absolute;
      left: 2px;
      right: 2px;
      height: 5px;
      padding: 0;
      border: none;
      border-radius: 1px;
      cursor: pointer;
    }

    .dc-empty-state {
      padding: 20px;
      text-align: center;
      color: var(--dc-text-muted);
    }

    /* Buttons & Footer */
    .dc-btn-subtle,
    .dc-btn-primary {
      height: 28px;
      padding: 0 12px;
      border-radius: var(--dc-radius-sm);
      font: inherit;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-btn-compact {
      height: 24px;
      padding: 0 8px;
      font-size: 12px;
    }

    .dc-btn-subtle {
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
    }

    .dc-btn-subtle:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-btn-subtle.dc-btn-active {
      border-color: var(--dc-accent);
      background: var(--dc-bg-selected);
    }

    .dc-btn-primary {
      border: 1px solid var(--dc-accent);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-btn-subtle:disabled,
    .dc-btn-primary:disabled {
      opacity: 0.45;
      cursor: not-allowed;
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
})
export class SettingsDialogComponent {
  readonly open = input<boolean>(false);
  readonly initialPage = input<SettingsPageId>('appearance');
  readonly closed = output<void>();
  readonly applied = output<IdeSettingsDocument>();

  readonly store = inject(SettingsStoreService);
  private readonly themeService = inject(ThemeService);
  private readonly actionCatalog = inject(ActionCatalogService);
  private readonly keyboardDispatcher = inject(KeyboardDispatcherService);

  readonly Math = Math;
  readonly zoomOptions = UI_ZOOM_OPTIONS;
  readonly uiFontOptions = UI_FONT_OPTIONS;
  readonly keymapProfiles = KEYMAP_PROFILES;
  readonly actionCategories = ACTION_CATEGORIES;
  readonly colorSchemeCategories = COLOR_SCHEME_CATEGORIES;
  readonly tagTreePreviewLevels = TAG_TREE_PREVIEW_LEVELS;

  readonly draft = this.store.draft;

  // Navigation & sidebar state
  readonly searchQuery = signal<string>('');
  readonly expandedNodes = signal<ReadonlySet<SettingsPageId>>(new Set(['editor-general']));
  readonly history = signal<readonly SettingsPageId[]>(['appearance']);
  readonly historyIndex = signal<number>(0);

  // Import/Export transfer drawer state
  readonly jsonTransferMode = signal<'export' | 'import' | null>(null);
  readonly jsonTransferText = signal<string>('');
  readonly transferFeedback = signal<string | null>(null);

  // Keymap page state
  readonly keymapCategoryFilter = signal<ActionCategory | 'ALL'>('ALL');
  readonly keymapFilterQuery = signal<string>('');
  readonly keymapFilterByShortcut = signal<boolean>(false);
  readonly selectedKeymapActionId = signal<string | null>(null);
  readonly shortcutDraftInput = signal<string>('');

  // Color scheme page state
  readonly activeColorCategory = signal<ColorSchemeCategoryId>('general');
  readonly selectedTokenId = signal<string>('general.todo');
  readonly schemeActionMode = signal<'duplicate' | 'rename' | null>(null);
  readonly schemeNameInput = signal<string>('');

  private wasOpen = false;

  readonly activePage = computed<SettingsPageId>(
    () => this.history()[this.historyIndex()] ?? 'appearance',
  );
  readonly canGoBack = computed(() => this.historyIndex() > 0);
  readonly canGoForward = computed(() => this.historyIndex() < this.history().length - 1);

  readonly activeBreadcrumb = computed<readonly string[]>(() => {
    const node = findSettingsTreeNode(this.activePage());
    return node?.breadcrumb ?? ['Settings'];
  });

  readonly filteredTree = computed(() => filterSettingsTree(this.searchQuery(), SETTINGS_TREE));

  readonly allThemes = computed(() => this.themeService.themes());
  readonly lightThemes = computed(() =>
    this.themeService.themes().filter((t) => t.mode === 'light'),
  );
  readonly darkThemes = computed(() => this.themeService.themes().filter((t) => t.mode === 'dark'));

  readonly customSchemeNames = computed(() =>
    Object.keys(this.draft().colorSchemeOverrides.customSchemes),
  );

  readonly activeSchemeSelectValue = computed(() => {
    const cfg = this.draft().colorSchemeOverrides;
    if (cfg.customSchemes[cfg.activeSchemeName]) {
      return cfg.activeSchemeName;
    }
    return cfg.baseSchemeId;
  });

  readonly activePreviewSchemeLabel = computed(() => {
    const cfg = this.draft().colorSchemeOverrides;
    if (cfg.customSchemes[cfg.activeSchemeName]) {
      return cfg.activeSchemeName;
    }
    return this.themeService.activeEditorScheme().name;
  });

  readonly tokensInActiveCategory = computed<readonly ColorTokenDescriptor[]>(() =>
    COLOR_SCHEME_TOKENS.filter((token) => token.category === this.activeColorCategory()),
  );

  readonly selectedToken = computed<ColorTokenDescriptor | undefined>(
    () =>
      COLOR_SCHEME_TOKENS.find((t) => t.id === this.selectedTokenId()) ??
      this.tokensInActiveCategory()[0],
  );

  readonly selectedTokenStyle = computed<ColorTokenStyleOverride>(() => {
    const token = this.selectedToken();
    if (!token) {
      return {
        foreground: null,
        background: null,
        bold: false,
        italic: false,
        underwaved: false,
        errorStripe: null,
      };
    }
    return resolveColorTokenStyle(token, this.draft().colorSchemeOverrides.tokenOverrides);
  });

  readonly previewStripes = computed<readonly PreviewStripe[]>(() => {
    const overrides = this.draft().colorSchemeOverrides.tokenOverrides;
    const stripes: PreviewStripe[] = [];
    for (const [tokenId, topPercent] of Object.entries(PREVIEW_STRIPE_POSITIONS)) {
      const token = COLOR_SCHEME_TOKENS.find((t) => t.id === tokenId);
      if (!token) {
        continue;
      }
      const style = resolveColorTokenStyle(token, overrides);
      if (style.errorStripe) {
        stripes.push({
          tokenId,
          label: token.label,
          topPercent,
          color: style.errorStripe,
        });
      }
    }
    return stripes;
  });

  readonly filteredKeymapRows = computed<readonly KeymapRow[]>(() => {
    const profile = this.draft().keymap.activeProfile;
    const overrides = this.draft().keymap.overrides;
    const categoryFilter = this.keymapCategoryFilter();
    const query = this.keymapFilterQuery().trim().toLowerCase();

    const rows: KeymapRow[] = [];
    for (const action of this.actionCatalog.actions()) {
      if (categoryFilter !== 'ALL' && action.category !== categoryFilter) {
        continue;
      }
      const override = overrides[action.id];
      const isCustom = override !== undefined;
      const rawShortcut = isCustom ? override : (action.shortcuts[profile] ?? '');
      const shortcut = normalizeChord(rawShortcut);

      if (query) {
        const matches = this.keymapFilterByShortcut()
          ? shortcut.toLowerCase().includes(query)
          : action.title.toLowerCase().includes(query) ||
            action.id.toLowerCase().includes(query) ||
            action.category.toLowerCase().includes(query) ||
            shortcut.toLowerCase().includes(query);
        if (!matches) {
          continue;
        }
      }

      rows.push({
        actionId: action.id,
        title: action.title,
        category: action.category,
        when: action.when,
        shortcut,
        isCustom,
      });
    }
    return rows;
  });

  readonly keymapConflicts = computed(() => this.keyboardDispatcher.conflicts());

  readonly keymapTableOptions = this.createKeymapSelectionOptions();

  readonly keymapTableModel = computed<TableModelIf>(() => {
    const rows = this.filteredKeymapRows().map((row) => ({
      title: row.title,
      category: row.category,
      when: row.when,
      shortcut: row.shortcut ? (row.isCustom ? `${row.shortcut} *` : row.shortcut) : '-',
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'title', headerLabel: 'Action', width: px280 }),
        ColumnDef.create({ property: 'category', headerLabel: 'Category', width: px120 }),
        ColumnDef.create({ property: 'when', headerLabel: 'Context', width: px100 }),
        ColumnDef.create({ property: 'shortcut', headerLabel: 'Shortcut', width: px180 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      const isOpen = this.open();
      if (isOpen && !this.wasOpen) {
        this.wasOpen = true;
        this.store.beginEdit();
        const startPage = this.initialPage();
        this.history.set([startPage]);
        this.historyIndex.set(0);
        this.searchQuery.set('');
        this.jsonTransferMode.set(null);
        this.transferFeedback.set(null);
        this.schemeActionMode.set(null);
        const firstAction = this.actionCatalog.actions()[0];
        if (firstAction) {
          this.selectKeymapAction(firstAction.id);
        }
      } else if (!isOpen && this.wasOpen) {
        this.wasOpen = false;
      }
    });
  }

  // --- Navigation & Search ---

  isExpanded(id: SettingsPageId): boolean {
    return this.expandedNodes().has(id);
  }

  toggleNodeExpanded(id: SettingsPageId): void {
    this.expandedNodes.update((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  }

  navigateTo(page: SettingsPageId): void {
    if (this.activePage() === page) {
      return;
    }
    const trimmed = this.history().slice(0, this.historyIndex() + 1);
    const next = [...trimmed, page];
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
    const matches = filterSettingsTree(value, SETTINGS_TREE);
    if (value.trim() && matches.length > 0) {
      const firstMatch = matches[0];
      const currentInTree = findSettingsTreeNode(this.activePage(), matches);
      if (!currentInTree) {
        this.navigateTo(firstMatch.id);
      }
    }
  }

  clearSearch(): void {
    this.searchQuery.set('');
  }

  matchesSearch(keywords: string): boolean {
    const needle = this.searchQuery().trim().toLowerCase();
    if (!needle) {
      return false;
    }
    return keywords.toLowerCase().includes(needle);
  }

  // --- Dialog Transactions ---

  onApply(): void {
    const committed = this.store.apply();
    this.applied.emit(committed);
  }

  onOk(): void {
    const committed = this.store.commitAndClose();
    this.applied.emit(committed);
    this.closed.emit();
  }

  onCancel(): void {
    this.store.cancel();
    this.closed.emit();
  }

  resetAllDefaults(): void {
    this.store.resetAllDefaults();
  }

  // --- Export / Import JSON ---

  openJsonTransfer(mode: 'export' | 'import'): void {
    this.jsonTransferMode.set(mode);
    this.transferFeedback.set(null);
    if (mode === 'export') {
      this.jsonTransferText.set(this.store.exportSettingsJson());
    } else {
      this.jsonTransferText.set('');
    }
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
    if (res.ok) {
      this.transferFeedback.set('Settings loaded into draft. Click Apply or OK to save.');
    } else {
      this.transferFeedback.set(res.error ?? 'Failed to parse JSON.');
    }
  }

  // --- Appearance Handlers ---

  onIdeThemeChange(event: Event): void {
    const themeId = (event.target as HTMLSelectElement).value;
    this.store.patchAppearance({ ideThemeId: themeId, syncWithOs: false });
  }

  onEditorSchemeChange(event: Event): void {
    const schemeId = (event.target as HTMLSelectElement).value;
    this.store.patchAppearance({ editorSchemeId: schemeId, linkEditorToIdeTheme: false });
  }

  onLinkEditorThemeChange(event: Event): void {
    const linked = (event.target as HTMLInputElement).checked;
    this.store.patchAppearance({ linkEditorToIdeTheme: linked });
  }

  onUiZoomChange(event: Event): void {
    const zoom = Number((event.target as HTMLSelectElement).value);
    this.store.patchAppearance({ uiZoom: zoom });
  }

  onToggleCustomUiFont(event: Event): void {
    const enabled = (event.target as HTMLInputElement).checked;
    this.store.patchAppearance({ customUiFont: enabled ? 'Inter' : null });
  }

  onCustomUiFontChange(event: Event): void {
    const font = (event.target as HTMLSelectElement).value;
    this.store.patchAppearance({ customUiFont: font });
  }

  readonly iconThemes = BUILTIN_ICON_THEMES;

  onIconThemeChange(event: Event): void {
    const iconThemeId = (event.target as HTMLSelectElement).value as DcIconThemeId;
    this.store.patchAppearance({ iconThemeId });
  }

  onStripeStyleChange(event: Event): void {
    const toolWindowStripeStyle = (event.target as HTMLSelectElement)
      .value as DcToolWindowStripeStyle;
    this.store.patchAppearance({ toolWindowStripeStyle });
  }

  onProjectAccentChange(event: Event): void {
    const color = (event.target as HTMLInputElement).value;
    this.store.patchAppearance({ projectAccentColor: color });
  }

  clearProjectAccent(): void {
    this.store.patchAppearance({ projectAccentColor: null });
  }

  onAppearanceBool(
    key:
      | 'syncWithOs'
      | 'differentToolWindowBackground'
      | 'supportScreenReaders'
      | 'useContrastScrollbars'
      | 'colorVisionDeficiency'
      | 'compactMode'
      | 'dragDropWithAltOnly'
      | 'fullPathInWindowHeader'
      | 'smoothScrolling'
      | 'useProjectColorsInMainToolbar'
      | 'displayIconsInMenus'
      | 'keepPopupsOpenForToggle'
      | 'treeIndentGuides'
      | 'treeSmallerIndents'
      | 'showToolWindowBars'
      | 'showToolWindowNames',
    event: Event,
  ): void {
    const checked = (event.target as HTMLInputElement).checked;
    this.store.patchAppearance({ [key]: checked });
  }

  onAppearanceNumber(key: 'customUiFontSize', event: Event): void {
    const value = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(value)) {
      this.store.patchAppearance({ [key]: value });
    }
  }

  // --- Keymap Handlers ---

  onKeymapProfileChange(event: Event): void {
    const profile = (event.target as HTMLSelectElement).value as KeymapProfileId;
    this.store.patchKeymap({ activeProfile: profile });
  }

  onKeymapCategoryChange(event: Event): void {
    this.keymapCategoryFilter.set(
      (event.target as HTMLSelectElement).value as ActionCategory | 'ALL',
    );
  }

  onKeymapSearchInput(event: Event): void {
    if (!this.keymapFilterByShortcut()) {
      this.keymapFilterQuery.set((event.target as HTMLInputElement).value);
    }
  }

  onKeymapSearchKeydown(event: KeyboardEvent): void {
    if (!this.keymapFilterByShortcut()) {
      return;
    }
    if (event.key === 'Escape') {
      this.clearKeymapFilter();
      return;
    }
    const stroke = eventToStroke(event);
    if (stroke) {
      event.preventDefault();
      this.keymapFilterQuery.set(stroke);
    }
  }

  toggleKeymapFilterByShortcut(): void {
    this.keymapFilterByShortcut.update((v) => !v);
  }

  clearKeymapFilter(): void {
    this.keymapFilterQuery.set('');
  }

  filterByConflictShortcut(shortcut: string): void {
    this.keymapFilterByShortcut.set(true);
    this.keymapFilterQuery.set(shortcut);
  }

  onKeymapActionSelectChange(event: Event): void {
    const actionId = (event.target as HTMLSelectElement).value;
    if (actionId) {
      this.selectKeymapAction(actionId);
    }
  }

  onShortcutDraftTextInput(event: Event): void {
    this.shortcutDraftInput.set((event.target as HTMLInputElement).value);
  }

  onCaptureShortcutKeydown(event: KeyboardEvent): void {
    if (event.key === 'Tab' || event.key === 'Escape' || event.key === 'Enter') {
      return;
    }
    const stroke = eventToStroke(event);
    if (stroke) {
      event.preventDefault();
      this.shortcutDraftInput.set(stroke);
    }
  }

  assignSelectedShortcut(): void {
    const actionId = this.selectedKeymapActionId();
    const chord = this.shortcutDraftInput().trim();
    if (!actionId || !chord) {
      return;
    }
    this.store.setKeymapOverride(actionId, chord);
  }

  unassignSelectedShortcut(): void {
    const actionId = this.selectedKeymapActionId();
    if (!actionId) {
      return;
    }
    this.store.setKeymapOverride(actionId, '');
    this.shortcutDraftInput.set('');
  }

  resetSelectedShortcut(): void {
    const actionId = this.selectedKeymapActionId();
    if (!actionId) {
      return;
    }
    this.store.clearKeymapOverride(actionId);
    this.selectKeymapAction(actionId);
  }

  onKeymapNationalLayoutChange(event: Event): void {
    this.store.patchKeymap({ useNationalLayouts: (event.target as HTMLInputElement).checked });
  }

  // --- Editor > General Handlers ---

  onEditorGeneralBool(
    key:
      | 'mouseWheelZoom'
      | 'dragAndDropCode'
      | 'softWrapsEnabled'
      | 'softWrapOriginalIndent'
      | 'softWrapIndicatorsCurrentLineOnly'
      | 'virtualSpaceAfterEol'
      | 'virtualSpaceInsideTabs'
      | 'virtualSpaceAtBottom'
      | 'smoothScrolling',
    event: Event,
  ): void {
    this.store.patchEditorGeneral({ [key]: (event.target as HTMLInputElement).checked });
  }

  onMouseWheelScopeChange(scope: MouseWheelZoomScope): void {
    this.store.patchEditorGeneral({ mouseWheelZoomScope: scope });
  }

  onEditorGeneralText(key: 'softWrapGlobs', event: Event): void {
    this.store.patchEditorGeneral({ [key]: (event.target as HTMLInputElement).value });
  }

  onEditorGeneralNumber(
    key:
      | 'softWrapAdditionalIndent'
      | 'scrollOffsetVertical'
      | 'scrollJumpVertical'
      | 'scrollOffsetHorizontal'
      | 'scrollJumpHorizontal',
    event: Event,
  ): void {
    const val = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(val)) {
      this.store.patchEditorGeneral({ [key]: val });
    }
  }

  onCaretWordMoveChange(event: Event): void {
    this.store.patchEditorGeneral({
      caretMoveByWords: (event.target as HTMLSelectElement).value as CaretWordMovementMode,
    });
  }

  onCaretLineBreakChange(event: Event): void {
    this.store.patchEditorGeneral({
      caretMoveLineBreak: (event.target as HTMLSelectElement).value as CaretLineBreakMode,
    });
  }

  // --- Editor > Appearance Handlers ---

  onEditorAppearanceBool(
    key:
      | 'caretBlinkEnabled'
      | 'smoothCaretBlinking'
      | 'blockCaret'
      | 'fullLineHeightCaret'
      | 'showHardWrapGuides'
      | 'showLineNumbers'
      | 'methodSeparators'
      | 'indentGuides'
      | 'highlightOccurrences'
      | 'renderDocComments'
      | 'editorFontForInlayHints'
      | 'tagTreeHighlighting'
      | 'cssColorPreview'
      | 'intentionBulb',
    event: Event,
  ): void {
    this.store.patchEditorAppearance({ [key]: (event.target as HTMLInputElement).checked });
  }

  onEditorAppearanceNumber(
    key: 'caretBlinkMs' | 'hardWrapColumn' | 'tagTreeLevels',
    event: Event,
  ): void {
    const val = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(val)) {
      this.store.patchEditorAppearance({ [key]: val });
    }
  }

  onEditorAppearanceFloat(key: 'tagTreeOpacity', event: Event): void {
    const val = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(val)) {
      this.store.patchEditorAppearance({ [key]: val });
    }
  }

  onSmoothCaretMovementChange(event: Event): void {
    this.store.patchEditorAppearance({
      smoothCaretMovement: (event.target as HTMLSelectElement).value as SmoothCaretMovement,
    });
  }

  onLineNumberModeChange(event: Event): void {
    this.store.patchEditorAppearance({
      lineNumberMode: (event.target as HTMLSelectElement).value as LineNumberMode,
    });
  }

  onWhitespaceModeChange(event: Event): void {
    this.store.patchEditorAppearance({
      showWhitespaces: (event.target as HTMLSelectElement).value as WhitespaceVisibility,
    });
  }

  // --- Color Scheme Live-Editor Handlers ---

  onSelectColorScheme(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.store.selectColorScheme(value);
  }

  openSchemeAction(mode: 'duplicate' | 'rename'): void {
    this.schemeActionMode.set(mode);
    const currentName = this.draft().colorSchemeOverrides.activeSchemeName;
    this.schemeNameInput.set(mode === 'duplicate' ? `${currentName} Copy` : currentName);
  }

  onSchemeNameInput(event: Event): void {
    this.schemeNameInput.set((event.target as HTMLInputElement).value);
  }

  confirmSchemeAction(): void {
    const mode = this.schemeActionMode();
    const name = this.schemeNameInput().trim();
    if (!mode || !name) {
      return;
    }
    if (mode === 'duplicate') {
      this.store.duplicateColorScheme(name);
    } else {
      this.store.renameColorScheme(name);
    }
    this.schemeActionMode.set(null);
  }

  cancelSchemeAction(): void {
    this.schemeActionMode.set(null);
  }

  exportActiveColorScheme(): void {
    this.jsonTransferMode.set('export');
    this.jsonTransferText.set(this.store.exportColorSchemeJson());
    this.transferFeedback.set('Exported active color scheme JSON.');
  }

  selectColorCategory(category: ColorSchemeCategoryId): void {
    this.activeColorCategory.set(category);
    const first = COLOR_SCHEME_TOKENS.find((t) => t.category === category);
    if (first) {
      this.selectedTokenId.set(first.id);
    }
  }

  selectColorToken(tokenId: string): void {
    this.selectedTokenId.set(tokenId);
  }

  pickPreviewToken(tokenId: string): void {
    const token = COLOR_SCHEME_TOKENS.find((t) => t.id === tokenId);
    if (token) {
      this.activeColorCategory.set(token.category);
      this.selectedTokenId.set(token.id);
    }
  }

  getTokenStyle(tokenId: string): ColorTokenStyleOverride {
    const overrides = this.draft().colorSchemeOverrides.tokenOverrides;
    const explicit = overrides[tokenId];
    const token = COLOR_SCHEME_TOKENS.find((t) => t.id === tokenId);
    if (!token) {
      return {
        foreground: null,
        background: null,
        bold: false,
        italic: false,
        underwaved: false,
        errorStripe: null,
      };
    }
    if (explicit) {
      return resolveColorTokenStyle(token, overrides);
    }
    // Theme-aware semantic defaults so the live preview stays WCAG-AA legible across all 24 light & dark schemes.
    switch (tokenId) {
      case 'general.todo':
        return { ...token.defaults, foreground: 'var(--dc-accent)', background: null };
      case 'general.hyperlink':
        return { ...token.defaults, foreground: 'var(--dc-accent)', background: null };
      case 'general.hyperlinkFollowed':
        return { ...token.defaults, foreground: 'var(--syn-property)', background: null };
      case 'general.searchResult':
        return {
          ...token.defaults,
          foreground: 'var(--ed-text)',
          background: 'color-mix(in oklab, var(--dc-warning) 28%, transparent)',
        };
      case 'general.identifierUnderCaret':
        return {
          ...token.defaults,
          foreground: 'var(--ed-text)',
          background: 'color-mix(in oklab, var(--dc-accent) 22%, transparent)',
        };
      case 'general.foldedText':
        return {
          ...token.defaults,
          foreground: 'var(--dc-text-muted)',
          background: 'var(--dc-bg-control)',
        };
      case 'general.liveTemplateActive':
        return {
          ...token.defaults,
          foreground: 'var(--dc-accent)',
          background: 'var(--dc-bg-selected)',
        };
      case 'general.injectedLanguage':
        return {
          ...token.defaults,
          foreground: 'var(--syn-string)',
          background: 'var(--ed-diff-added)',
        };
      case 'general.error':
        return { ...token.defaults, foreground: 'var(--dc-danger)', background: null };
      case 'general.warning':
        return {
          ...token.defaults,
          foreground: 'var(--dc-warning)',
          background: 'color-mix(in oklab, var(--dc-warning) 18%, transparent)',
        };
      case 'general.weakWarning':
        return { ...token.defaults, foreground: 'var(--dc-text-muted)', background: null };
      case 'general.deprecated':
      case 'general.unused':
        return { ...token.defaults, foreground: 'var(--syn-comment)', background: null };
      case 'general.unknownSymbol':
        return { ...token.defaults, foreground: 'var(--dc-danger)', background: null };
      case 'lang.keyword':
        return { ...token.defaults, foreground: 'var(--syn-keyword)', background: null };
      case 'lang.function':
        return { ...token.defaults, foreground: 'var(--syn-function)', background: null };
      case 'lang.number':
        return { ...token.defaults, foreground: 'var(--syn-number)', background: null };
      case 'lang.string':
        return { ...token.defaults, foreground: 'var(--syn-string)', background: null };
      case 'lang.comment':
        return { ...token.defaults, foreground: 'var(--syn-comment)', background: null };
      default:
        return resolveColorTokenStyle(token, overrides);
    }
  }

  toggleTokenColor(channel: 'foreground' | 'background' | 'errorStripe', event: Event): void {
    const token = this.selectedToken();
    if (!token) {
      return;
    }
    const enabled = (event.target as HTMLInputElement).checked;
    const current = this.selectedTokenStyle();
    const fallback =
      channel === 'foreground' ? '#1f2328' : channel === 'background' ? '#fef3c7' : '#dc2626';
    const nextColor = enabled ? (token.defaults[channel] ?? fallback) : null;
    this.store.setColorTokenOverride(token.id, {
      ...current,
      [channel]: nextColor,
    });
  }

  onTokenColorChange(channel: 'foreground' | 'background' | 'errorStripe', event: Event): void {
    const token = this.selectedToken();
    if (!token) {
      return;
    }
    const color = (event.target as HTMLInputElement).value;
    const current = this.selectedTokenStyle();
    this.store.setColorTokenOverride(token.id, {
      ...current,
      [channel]: color,
    });
  }

  onTokenFlagChange(flag: 'bold' | 'italic' | 'underwaved', event: Event): void {
    const token = this.selectedToken();
    if (!token) {
      return;
    }
    const enabled = (event.target as HTMLInputElement).checked;
    const current = this.selectedTokenStyle();
    this.store.setColorTokenOverride(token.id, {
      ...current,
      [flag]: enabled,
    });
  }

  // --- VCS, Directories, Build, Languages & Tools Handlers ---

  onVcsAutoFetchChange(event: Event): void {
    const val = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(val)) {
      this.store.patchVersionControl({ autoFetchMinutes: val });
    }
  }

  onVcsDiffModeChange(event: Event): void {
    this.store.patchVersionControl({
      defaultDiffMode: (event.target as HTMLSelectElement).value as 'sideBySide' | 'unified',
    });
  }

  onVcsBool(key: 'signCommits' | 'showInlineBlame', event: Event): void {
    this.store.patchVersionControl({ [key]: (event.target as HTMLInputElement).checked });
  }

  onDirectoriesText(key: 'excludedPatterns' | 'sourceRoots', event: Event): void {
    this.store.patchDirectories({ [key]: (event.target as HTMLInputElement).value });
  }

  onDirectoriesBool(key: 'hideIgnoredFiles', event: Event): void {
    this.store.patchDirectories({ [key]: (event.target as HTMLInputElement).checked });
  }

  onBuildJobsChange(event: Event): void {
    const val = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(val)) {
      this.store.patchBuildDeployment({ parallelJobs: val });
    }
  }

  onBuildBool(key: 'autoSaveBeforeRun' | 'openRunToolWindowOnStart', event: Event): void {
    this.store.patchBuildDeployment({ [key]: (event.target as HTMLInputElement).checked });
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

  onDefaultShellChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      defaultShell: (event.target as HTMLSelectElement).value as DefaultShellKind,
    });
  }

  onTerminalCursorChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      terminalCursorShape: (event.target as HTMLSelectElement).value as TerminalCursorShape,
    });
  }

  onAiProviderChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      aiDefaultProvider: (event.target as HTMLSelectElement).value as AiProviderKind,
    });
  }

  onAiInlineCompletionChange(event: Event): void {
    this.store.patchLanguagesAndTools({
      aiInlineCompletionEnabled: (event.target as HTMLInputElement).checked,
    });
  }

  onLangToolsText(
    key:
      | 'packageManagerPath'
      | 'nodePath'
      | 'rustAnalyzerPath'
      | 'dockerSocket'
      | 'dockerDefaultRegistry',
    event: Event,
  ): void {
    this.store.patchLanguagesAndTools({ [key]: (event.target as HTMLInputElement).value });
  }

  private selectKeymapAction(actionId: string): void {
    this.selectedKeymapActionId.set(actionId);
    const row = this.filteredKeymapRows().find((r) => r.actionId === actionId);
    this.shortcutDraftInput.set(
      row?.shortcut ?? this.keyboardDispatcher.getShortcutForAction(actionId),
    );
  }

  private createKeymapSelectionOptions(): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          const row = this.filteredKeymapRows()[indices[0]];
          if (row) {
            this.selectKeymapAction(row.actionId);
          }
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
