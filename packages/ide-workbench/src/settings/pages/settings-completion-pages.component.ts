import { Component, computed, inject, input, signal } from '@angular/core';
import { AiAssistantService } from '../../ai/ai.service';
import { LspService } from '../../lsp/lsp.service';
import { SettingsStoreService } from '../settings-store.service';
import {
  CodeCompletionCaseSensitivity,
  CodeCompletionInlineMode,
  CodeCompletionTabAcceptMode,
} from '../settings.models';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

export { SettingsPostfixCompletionPageComponent } from './settings-postfix-completion-page.component';
export { SettingsLiveTemplatesPageComponent } from './settings-live-templates-page.component';
export { SettingsPythonLanguagePageComponent } from './settings-python-language-page.component';
export { SettingsJavaLanguagePageComponent } from './settings-java-language-page.component';

@Component({
  selector: 'dc-settings-code-completion-page',
  template: `
    <div class="dc-page">
      <section class="dc-section" aria-labelledby="dc-cc-basic-title">
        <h3 id="dc-cc-basic-title" class="dc-section-title">Basic &amp; Auto-Popup Completion</h3>

        <label class="dc-checkbox-label">
          <input
            id="dc-cc-autopopup"
            type="checkbox"
            [checked]="cc().autoPopupEnabled"
            (change)="onBoolChange('autoPopupEnabled', $event)"
          />
          <span>Show suggestions as you type (Auto-Popup)</span>
        </label>

        <div class="dc-indent-row">
          <label class="dc-label" for="dc-cc-autopopup-delay">Auto-popup delay (ms):</label>
          <input
            id="dc-cc-autopopup-delay"
            type="number"
            min="0"
            max="500"
            step="10"
            class="dc-input dc-input-num"
            [value]="cc().autoPopupDelayMs"
            [disabled]="!cc().autoPopupEnabled"
            (input)="onNumChange('autoPopupDelayMs', $event)"
          />
        </div>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-cc-case">Match case:</label>
          <select
            id="dc-cc-case"
            class="dc-select dc-select-sm"
            [value]="cc().caseSensitivity"
            (change)="onCaseChange($event)"
          >
            <option value="firstLetter" [selected]="cc().caseSensitivity === 'firstLetter'">
              First letter only (WebStorm default)
            </option>
            <option value="all" [selected]="cc().caseSensitivity === 'all'">All letters</option>
            <option value="none" [selected]="cc().caseSensitivity === 'none'">
              Case-insensitive (None)
            </option>
          </select>
        </div>

        <div class="dc-row-inline">
          <label class="dc-checkbox-label">
            <input
              id="dc-cc-frecency"
              type="checkbox"
              [checked]="cc().sortByFrecency"
              (change)="onBoolChange('sortByFrecency', $event)"
            />
            <span>Sort suggestions by learned frecency (ML / recency ranking)</span>
          </label>
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            (click)="resetLearnedFrecency()"
          >
            Reset Learned Frecency
          </button>
          @if (frecencyFeedback(); as msg) {
            <span class="dc-help" role="status" aria-live="polite">{{ msg }}</span>
          }
        </div>
      </section>

      <section class="dc-section" aria-labelledby="dc-cc-popups-title">
        <h3 id="dc-cc-popups-title" class="dc-section-title">Popups &amp; Acceptance Behavior</h3>

        <label class="dc-checkbox-label">
          <input
            id="dc-cc-param-info"
            type="checkbox"
            [checked]="cc().showParameterInfoPopup"
            (change)="onBoolChange('showParameterInfoPopup', $event)"
          />
          <span>Show parameter info popup automatically on "(" and ","</span>
        </label>

        <label class="dc-checkbox-label">
          <input
            id="dc-cc-doc-popup"
            type="checkbox"
            [checked]="cc().showDocumentationPopup"
            (change)="onBoolChange('showDocumentationPopup', $event)"
          />
          <span>Show documentation popup beside completion list (Ctrl+Q / F1)</span>
        </label>

        <label class="dc-checkbox-label">
          <input
            id="dc-cc-commit-chars"
            type="checkbox"
            [checked]="cc().insertSelectedOnCommitChars"
            (change)="onBoolChange('insertSelectedOnCommitChars', $event)"
          />
          <span>Insert selected suggestion by pressing space, dot, or other commit characters</span>
        </label>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-cc-tab-mode">Tab acceptance mode:</label>
          <select
            id="dc-cc-tab-mode"
            class="dc-select dc-select-sm"
            [value]="cc().tabAcceptMode"
            (change)="onTabModeChange($event)"
          >
            <option value="replace" [selected]="cc().tabAcceptMode === 'replace'">
              Replace existing identifier (WebStorm default)
            </option>
            <option value="insert" [selected]="cc().tabAcceptMode === 'insert'">
              Insert at caret (same as Enter)
            </option>
          </select>
        </div>
      </section>

      <section class="dc-section" aria-labelledby="dc-cc-inline-title">
        <h3 id="dc-cc-inline-title" class="dc-section-title">
          Full-Line &amp; AI Inline Ghost Completion
        </h3>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-cc-inline-mode">Inline ghost mode:</label>
          <select
            id="dc-cc-inline-mode"
            class="dc-select"
            [value]="cc().inlineCompletionMode"
            (change)="onInlineModeChange($event)"
          >
            <option value="off" [selected]="cc().inlineCompletionMode === 'off'">Off</option>
            <option
              value="localFullLine"
              [selected]="cc().inlineCompletionMode === 'localFullLine'"
            >
              Local Offline FIM - Single Line (Recommended)
            </option>
            <option
              value="localMultiLine"
              [selected]="cc().inlineCompletionMode === 'localMultiLine'"
            >
              Local Offline FIM - Multi-Line
            </option>
            <option value="cloud" [selected]="cc().inlineCompletionMode === 'cloud'">
              Cloud AI FIM (Opt-in)
            </option>
          </select>
        </div>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-cc-inline-delay">Inline trigger delay (ms):</label>
          <input
            id="dc-cc-inline-delay"
            type="number"
            min="50"
            max="1000"
            step="10"
            class="dc-input dc-input-num"
            [value]="cc().inlineCompletionDelayMs"
            [disabled]="cc().inlineCompletionMode === 'off'"
            (input)="onNumChange('inlineCompletionDelayMs', $event)"
          />
        </div>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-cc-fim-url">Local FIM Base URL:</label>
          <input
            id="dc-cc-fim-url"
            type="text"
            class="dc-input dc-input-grow"
            [value]="cc().localFimBaseUrl"
            placeholder="http://127.0.0.1:11434"
            (input)="onTextChange('localFimBaseUrl', $event)"
          />
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="detectingModels()"
            (click)="detectLocalModels()"
          >
            {{ detectingModels() ? 'Detecting...' : 'Detect Models' }}
          </button>
        </div>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-cc-fim-model">Local FIM Model:</label>
          @if (detectedModels().length > 0) {
            <select
              id="dc-cc-fim-model"
              class="dc-select dc-input-grow"
              [value]="cc().localFimModel"
              (change)="onTextChange('localFimModel', $event)"
            >
              <option value="">Auto-select first FIM model</option>
              @for (m of detectedModels(); track m.name) {
                <option [value]="m.name" [selected]="cc().localFimModel === m.name">
                  {{ m.name }} {{ m.supportsNativeFim ? '(FIM)' : '' }}
                </option>
              }
            </select>
          } @else {
            <input
              id="dc-cc-fim-model"
              type="text"
              class="dc-input dc-input-grow"
              [value]="cc().localFimModel"
              placeholder="e.g. qwen2.5-coder:1.5b or starcoder2:3b"
              (input)="onTextChange('localFimModel', $event)"
            />
          }
        </div>
        @if (modelFeedback(); as mf) {
          <div class="dc-help" role="status" aria-live="polite">{{ mf }}</div>
        }
      </section>

      <section class="dc-section" aria-labelledby="dc-cc-next-edit-title">
        <h3 id="dc-cc-next-edit-title" class="dc-section-title">
          Next-Edit Prediction (Multi-Location &amp; Cross-File)
        </h3>
        <div class="dc-row-inline">
          <label class="dc-label" for="dc-cc-next-edit-mode">Next-Edit model backend:</label>
          <select
            id="dc-cc-next-edit-mode"
            class="dc-select"
            [value]="cc().nextEditMode"
            (change)="onNextEditModeChange($event)"
          >
            <option value="off" [selected]="cc().nextEditMode === 'off'">Off</option>
            <option value="local" [selected]="cc().nextEditMode === 'local'">
              Local Edit Model (Ollama / OpenAI-Compatible Loopback)
            </option>
            <option value="cloud" [selected]="cc().nextEditMode === 'cloud'">
              Fast Cloud Model (Configured AI Provider)
            </option>
          </select>
        </div>
        <div class="dc-row-inline">
          <label class="dc-label" for="dc-cc-next-edit-model">Next-Edit Model:</label>
          <input
            id="dc-cc-next-edit-model"
            type="text"
            class="dc-input dc-input-grow"
            [value]="cc().nextEditModel"
            [disabled]="cc().nextEditMode === 'off'"
            placeholder="Leave empty to use default local/cloud model"
            (input)="onNextEditTextChange('nextEditModel', $event)"
          />
        </div>
        @if (cc().nextEditMode === 'local') {
          <div class="dc-row-inline">
            <label class="dc-label" for="dc-cc-next-edit-url">Local Edit Base URL:</label>
            <input
              id="dc-cc-next-edit-url"
              type="text"
              class="dc-input dc-input-grow"
              [value]="cc().nextEditBaseUrl"
              placeholder="http://127.0.0.1:11434"
              (input)="onNextEditTextChange('nextEditBaseUrl', $event)"
            />
          </div>
        }
        <p class="dc-help">
          Uses recent buffer edits to predict follow-up changes near your caret or in open tabs.
          Press Tab to jump, Tab again to apply, Esc to dismiss. Automatically suppressed during IME
          composition, active snippets, and open completion popups.
        </p>
      </section>
    </div>
  `,
  styles: [SETTINGS_PAGE_STYLES],
})
export class SettingsCodeCompletionPageComponent {
  readonly store = inject(SettingsStoreService);
  private readonly lsp = inject(LspService);
  private readonly ai = inject(AiAssistantService);

  readonly searchQuery = input('');
  readonly cc = computed(() => this.store.draft().codeCompletion);
  readonly detectingModels = signal(false);
  readonly detectedModels = computed(() => this.ai.localFimModels());
  readonly frecencyFeedback = signal<string | null>(null);
  readonly modelFeedback = signal<string | null>(null);

  onBoolChange(
    key:
      | 'autoPopupEnabled'
      | 'sortByFrecency'
      | 'showParameterInfoPopup'
      | 'showDocumentationPopup'
      | 'insertSelectedOnCommitChars',
    event: Event,
  ): void {
    const checked = (event.target as HTMLInputElement).checked;
    this.store.patchCodeCompletion({ [key]: checked });
  }

  onNumChange(key: 'autoPopupDelayMs' | 'inlineCompletionDelayMs', event: Event): void {
    const val = Number((event.target as HTMLInputElement).value);
    if (Number.isFinite(val)) {
      this.store.patchCodeCompletion({ [key]: val });
    }
  }

  onTextChange(key: 'localFimBaseUrl' | 'localFimModel', event: Event): void {
    const value = (event.target as HTMLInputElement | HTMLSelectElement).value;
    this.store.patchCodeCompletion({ [key]: value });
  }

  onCaseChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as CodeCompletionCaseSensitivity;
    this.store.patchCodeCompletion({ caseSensitivity: value });
  }

  onTabModeChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as CodeCompletionTabAcceptMode;
    this.store.patchCodeCompletion({ tabAcceptMode: value });
  }

  onInlineModeChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as CodeCompletionInlineMode;
    this.store.patchCodeCompletion({
      inlineCompletionMode: value,
      ...(value === 'cloud' ? { cloudCompletionConsent: true } : {}),
    });
  }

  onNextEditModeChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as 'off' | 'local' | 'cloud';
    this.store.patchCodeCompletion({ nextEditMode: value });
  }

  onNextEditTextChange(key: 'nextEditModel' | 'nextEditBaseUrl', event: Event): void {
    const value = (event.target as HTMLInputElement).value;
    this.store.patchCodeCompletion({ [key]: value });
  }

  async resetLearnedFrecency(): Promise<void> {
    this.frecencyFeedback.set(null);
    await this.lsp.resetCompletionFrecency();
    this.frecencyFeedback.set('Learned completion ranking history cleared.');
  }

  async detectLocalModels(): Promise<void> {
    this.detectingModels.set(true);
    this.modelFeedback.set(null);
    try {
      const models = await this.ai.detectLocalFimModels(this.cc().localFimBaseUrl);
      if (models.length === 0) {
        this.modelFeedback.set(
          'No local FIM models detected at endpoint (start Ollama or LM Studio first).',
        );
      } else {
        this.modelFeedback.set(`Detected ${models.length} local model(s).`);
      }
    } catch {
      this.modelFeedback.set('Could not reach local FIM endpoint.');
    } finally {
      this.detectingModels.set(false);
    }
  }
}
