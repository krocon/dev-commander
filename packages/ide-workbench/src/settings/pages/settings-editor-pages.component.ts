import { Component, inject, input } from '@angular/core';
import {
  LineNumberMode,
  ScreenReaderModePreference,
  WhitespaceVisibility,
} from '../settings.models';
import { SettingsStoreService } from '../settings-store.service';
import { SETTINGS_PAGE_STYLES, matchesSettingsSearch } from './settings-page-styles';

const TAG_TREE_PREVIEW_LEVELS: readonly number[] = [1, 2, 3, 4, 5, 6];

@Component({
  selector: 'dc-settings-editor-general-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Mouse Control</h2>
        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('mouse wheel zoom font size')"
        >
          <input
            type="checkbox"
            [checked]="draft().editorGeneral.mouseWheelZoom"
            (change)="onBool('mouseWheelZoom', $event)"
          />
          <span>Change editor font size with Cmd/Ctrl + Mouse Wheel</span>
        </label>

        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('drag and drop code fragments')"
        >
          <input
            type="checkbox"
            [checked]="draft().editorGeneral.dragAndDropCode"
            (change)="onBool('dragAndDropCode', $event)"
          />
          <span>Move selected code fragments with drag-and-drop</span>
        </label>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">Soft Wraps &amp; Scrolling</h2>
        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('soft wrap files')">
          <input
            type="checkbox"
            [checked]="draft().editorGeneral.softWrapsEnabled"
            (change)="onBool('softWrapsEnabled', $event)"
          />
          <span>Enable soft wraps in Super-Editor</span>
        </label>

        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('smooth scrolling')">
          <input
            type="checkbox"
            [checked]="draft().editorGeneral.smoothScrolling"
            (change)="onSmoothScrollToggle($event)"
          />
          <span>Enable smooth scrolling</span>
        </label>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">Indentation &amp; Tab Width</h2>
        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('tab width size spaces editorconfig indent')"
        >
          <label class="dc-label" for="dc-editor-tab-size">Tab width (columns):</label>
          <input
            id="dc-editor-tab-size"
            type="number"
            class="dc-input dc-input-num"
            min="1"
            max="16"
            [value]="draft().editorGeneral.tabSize"
            (input)="onTabSizeInput($event)"
          />
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().editorGeneral.insertSpaces"
              (change)="onBool('insertSpaces', $event)"
            />
            <span>Insert spaces instead of tabs</span>
          </label>
        </div>

        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('editorconfig tab_width indent_size')"
        >
          <input
            type="checkbox"
            [checked]="draft().editorGeneral.detectEditorConfig"
            (change)="onBool('detectEditorConfig', $event)"
          />
          <span>Respect .editorconfig tab_width and indent_size</span>
        </label>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">Accessibility &amp; Spellcheck</h2>
        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('screen reader accessibility a11y voiceover nvda')"
        >
          <label class="dc-label" for="dc-editor-sr-mode">Screen Reader Mode:</label>
          <select
            id="dc-editor-sr-mode"
            class="dc-select dc-select-sm"
            [value]="draft().appearance.screenReaderMode"
            (change)="onScreenReaderModeChange($event)"
          >
            <option value="off" [selected]="draft().appearance.screenReaderMode === 'off'">
              Off
            </option>
            <option value="auto" [selected]="draft().appearance.screenReaderMode === 'auto'">
              Auto (OS Accessibility)
            </option>
            <option value="on" [selected]="draft().appearance.screenReaderMode === 'on'">
              Always On
            </option>
          </select>
        </div>

        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="
            matches('spellcheck spelling comments strings markdown dictionary')
          "
        >
          <input
            type="checkbox"
            [checked]="draft().editorGeneral.spellcheckEnabled"
            (change)="onBool('spellcheckEnabled', $event)"
          />
          <span>Enable spellcheck in comments, strings, and Markdown</span>
        </label>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">Vim Modal Editing</h2>
        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('vim modal editing normal insert visual ex')"
        >
          <input
            id="dc-editor-vim-enabled"
            type="checkbox"
            [checked]="draft().editorGeneral.vimModeEnabled"
            (change)="onBool('vimModeEnabled', $event)"
          />
          <span>Enable Vim Mode (Normal / Insert / Visual / Ex commands)</span>
        </label>

        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('vim ctrl shortcuts conflicts visual block')"
        >
          <input
            type="checkbox"
            [disabled]="!draft().editorGeneral.vimModeEnabled"
            [checked]="draft().editorGeneral.vimUseCtrlKeys"
            (change)="onBool('vimUseCtrlKeys', $event)"
          />
          <span>Let Vim handle Ctrl shortcuts (Ctrl+R, Ctrl+V, Ctrl+D, Ctrl+U)</span>
        </label>

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('vim passthrough shortcuts conflicts keymap')"
        >
          <label class="dc-label" for="dc-vim-passthrough">IDE shortcut passthrough:</label>
          <input
            id="dc-vim-passthrough"
            type="text"
            class="dc-input"
            placeholder="e.g. Ctrl+F, Ctrl+P, Ctrl+C"
            [disabled]="!draft().editorGeneral.vimModeEnabled"
            [value]="draft().editorGeneral.vimPassthroughKeys.join(', ')"
            (change)="onVimPassthroughChange($event)"
          />
        </div>
      </div>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsEditorGeneralPageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onBool(
    key:
      | 'mouseWheelZoom'
      | 'dragAndDropCode'
      | 'softWrapsEnabled'
      | 'insertSpaces'
      | 'detectEditorConfig'
      | 'spellcheckEnabled'
      | 'vimModeEnabled'
      | 'vimUseCtrlKeys',
    event: Event,
  ): void {
    this.store.patchEditorGeneral({ [key]: (event.target as HTMLInputElement).checked });
  }

  onTabSizeInput(event: Event): void {
    const raw = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(raw)) {
      this.store.patchEditorGeneral({ tabSize: Math.max(1, Math.min(16, Math.round(raw))) });
    }
  }

  onScreenReaderModeChange(event: Event): void {
    const mode = (event.target as HTMLSelectElement).value as ScreenReaderModePreference;
    this.store.patchAppearance({
      screenReaderMode: mode,
      supportScreenReaders: mode === 'on',
    });
  }

  onVimPassthroughChange(event: Event): void {
    const raw = (event.target as HTMLInputElement).value;
    const keys = raw
      .split(',')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);
    this.store.patchEditorGeneral({ vimPassthroughKeys: keys });
  }

  onSmoothScrollToggle(event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    this.store.patchEditorGeneral({ smoothScrolling: checked });
    this.store.patchAppearance({ smoothScrolling: checked });
  }
}

@Component({
  selector: 'dc-settings-editor-appearance-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Caret</h2>
        <div class="dc-row-inline" [class.dc-search-hit]="matches('caret blink ms cursor')">
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().editorAppearance.caretBlinkEnabled"
              (change)="onBool('caretBlinkEnabled', $event)"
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
            (input)="onCaretBlinkMsInput($event)"
            (change)="onCaretBlinkMsCommit($event)"
          />
        </div>

        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('use smooth caret blinking cursor')"
        >
          <input
            type="checkbox"
            [disabled]="!draft().editorAppearance.caretBlinkEnabled"
            [checked]="draft().editorAppearance.smoothCaretBlinking"
            (change)="onBool('smoothCaretBlinking', $event)"
          />
          <span>Use smooth caret blinking</span>
        </label>

        <div class="dc-two-col">
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().editorAppearance.blockCaret"
              (change)="onBool('blockCaret', $event)"
            />
            <span>Use block caret</span>
          </label>
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().editorAppearance.fullLineHeightCaret"
              (change)="onBool('fullLineHeightCaret', $event)"
            />
            <span>Use full line height caret</span>
          </label>
        </div>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">Code Structure &amp; Gutter</h2>
        <div class="dc-row-inline" [class.dc-search-hit]="matches('hard wrap column guide')">
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().editorAppearance.showHardWrapGuides"
              (change)="onBool('showHardWrapGuides', $event)"
            />
            <span>Show vertical ruler at column:</span>
          </label>
          <input
            type="number"
            aria-label="Hard wrap guide column"
            class="dc-input dc-input-num"
            min="40"
            max="240"
            [disabled]="!draft().editorAppearance.showHardWrapGuides"
            [value]="draft().editorAppearance.hardWrapColumn"
            (input)="onNumber('hardWrapColumn', $event)"
          />
        </div>

        <div
          class="dc-row-inline"
          [class.dc-search-hit]="matches('line numbers absolute relative hybrid')"
        >
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().editorAppearance.showLineNumbers"
              (change)="onBool('showLineNumbers', $event)"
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
            <option
              value="absolute"
              [selected]="draft().editorAppearance.lineNumberMode === 'absolute'"
            >
              Absolute
            </option>
            <option
              value="relative"
              [selected]="draft().editorAppearance.lineNumberMode === 'relative'"
            >
              Relative
            </option>
            <option
              value="hybrid"
              [selected]="draft().editorAppearance.lineNumberMode === 'hybrid'"
            >
              Hybrid
            </option>
          </select>
        </div>

        <div class="dc-row-inline" [class.dc-search-hit]="matches('show whitespaces')">
          <label class="dc-label" for="dc-show-whitespaces">Show whitespaces:</label>
          <select
            id="dc-show-whitespaces"
            class="dc-select dc-select-sm"
            [value]="draft().editorAppearance.showWhitespaces"
            (change)="onWhitespaceModeChange($event)"
          >
            <option value="none" [selected]="draft().editorAppearance.showWhitespaces === 'none'">
              None
            </option>
            <option value="all" [selected]="draft().editorAppearance.showWhitespaces !== 'none'">
              All
            </option>
          </select>
        </div>

        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('sticky scroll scope header lines pinned class method')"
        >
          <input
            type="checkbox"
            [checked]="draft().editorAppearance.stickyScroll"
            (change)="onBool('stickyScroll', $event)"
          />
          <span>Show sticky scroll (pin enclosing class and method lines at the top)</span>
        </label>
      </div>

      <div class="dc-section">
        <h2 class="dc-section-title">Overlays &amp; Tag Tree Highlighting</h2>
        <div
          class="dc-tag-tree-box"
          [class.dc-search-hit]="matches('html xml tag tree highlighting levels opacity')"
        >
          <label class="dc-checkbox-label">
            <input
              type="checkbox"
              [checked]="draft().editorAppearance.tagTreeHighlighting"
              (change)="onBool('tagTreeHighlighting', $event)"
            />
            <span>Enable HTML/XML tag tree highlighting</span>
          </label>
          <div class="dc-row-inline dc-indent-row">
            <label class="dc-label-inline" for="dc-tag-levels">Levels (1-6):</label>
            <input
              id="dc-tag-levels"
              type="number"
              class="dc-input dc-input-num"
              min="1"
              max="6"
              [disabled]="!draft().editorAppearance.tagTreeHighlighting"
              [value]="draft().editorAppearance.tagTreeLevels"
              (input)="onNumber('tagTreeLevels', $event)"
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
              (input)="onOpacityInput($event)"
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

        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('css color preview')">
          <input
            type="checkbox"
            [checked]="draft().editorAppearance.cssColorPreview"
            (change)="onBool('cssColorPreview', $event)"
          />
          <span>Show inline CSS color swatches</span>
        </label>
      </div>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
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
    `,
  ],
})
export class SettingsEditorAppearancePageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;
  readonly Math = Math;
  readonly tagTreePreviewLevels = TAG_TREE_PREVIEW_LEVELS;

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onBool(
    key:
      | 'caretBlinkEnabled'
      | 'smoothCaretBlinking'
      | 'blockCaret'
      | 'fullLineHeightCaret'
      | 'showHardWrapGuides'
      | 'showLineNumbers'
      | 'stickyScroll'
      | 'tagTreeHighlighting'
      | 'cssColorPreview',
    event: Event,
  ): void {
    this.store.patchEditorAppearance({ [key]: (event.target as HTMLInputElement).checked });
  }

  onCaretBlinkMsInput(event: Event): void {
    const raw = (event.target as HTMLInputElement).value.trim();
    if (raw === '') {
      return;
    }
    const val = Number(raw);
    if (Number.isFinite(val) && val >= 100 && val <= 2000) {
      this.store.patchEditorAppearance({ caretBlinkMs: val });
    }
  }

  onCaretBlinkMsCommit(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    const val = Number(inputEl.value);
    if (Number.isFinite(val)) {
      this.store.patchEditorAppearance({ caretBlinkMs: val });
    }
    inputEl.value = String(this.draft().editorAppearance.caretBlinkMs);
  }

  onNumber(key: 'caretBlinkMs' | 'hardWrapColumn' | 'tagTreeLevels', event: Event): void {
    const val = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(val)) {
      this.store.patchEditorAppearance({ [key]: val });
    }
  }

  onOpacityInput(event: Event): void {
    const val = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(val)) {
      this.store.patchEditorAppearance({ tagTreeOpacity: val });
    }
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
}

@Component({
  selector: 'dc-settings-editor-tabs-page',
  template: `
    <div class="dc-page">
      <div class="dc-section">
        <h2 class="dc-section-title">Editor Tabs</h2>
        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('full path header tabs')">
          <input
            type="checkbox"
            [checked]="draft().appearance.fullPathInWindowHeader"
            (change)="onFullPathToggle($event)"
          />
          <span>Show full file path in active editor header</span>
        </label>

        <label class="dc-checkbox-label" [class.dc-search-hit]="matches('editor tabs soft wrap')">
          <input
            type="checkbox"
            [checked]="draft().editorGeneral.softWrapsEnabled"
            (change)="onSoftWrapToggle($event)"
          />
          <span>Enable soft wraps for newly opened tabs</span>
        </label>

        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('editor tabs line numbers gutter')"
        >
          <input
            type="checkbox"
            [checked]="draft().editorAppearance.showLineNumbers"
            (change)="onLineNumbersToggle($event)"
          />
          <span>Show line numbers in editor tabs</span>
        </label>

        <label
          class="dc-checkbox-label"
          [class.dc-search-hit]="matches('editor tabs smooth scrolling')"
        >
          <input
            type="checkbox"
            [checked]="draft().editorGeneral.smoothScrolling"
            (change)="onSmoothScrollToggle($event)"
          />
          <span>Enable smooth scrolling across open editor tabs</span>
        </label>
      </div>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsEditorTabsPageComponent {
  readonly searchQuery = input<string>('');
  readonly store = inject(SettingsStoreService);
  readonly draft = this.store.draft;

  matches(keywords: string): boolean {
    return matchesSettingsSearch(this.searchQuery(), keywords);
  }

  onFullPathToggle(event: Event): void {
    this.store.patchAppearance({
      fullPathInWindowHeader: (event.target as HTMLInputElement).checked,
    });
  }

  onSoftWrapToggle(event: Event): void {
    this.store.patchEditorGeneral({
      softWrapsEnabled: (event.target as HTMLInputElement).checked,
    });
  }

  onLineNumbersToggle(event: Event): void {
    this.store.patchEditorAppearance({
      showLineNumbers: (event.target as HTMLInputElement).checked,
    });
  }

  onSmoothScrollToggle(event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    this.store.patchEditorGeneral({ smoothScrolling: checked });
    this.store.patchAppearance({ smoothScrolling: checked });
  }
}
