import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import {
  LanguageId,
  LiveTemplateRegistryService,
  RegisteredLiveTemplate,
  previewSnippetExpanded,
} from '@dev-commander/super-editor';
import { DataGridComponent } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  ColumnDefIf,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px220,
  px90,
} from '@guiexpert/table';
import { AiAssistantService } from '../../ai/ai.service';
import { LspService } from '../../lsp/lsp.service';
import { SettingsStoreService } from '../settings-store.service';
import {
  CodeCompletionCaseSensitivity,
  CodeCompletionInlineMode,
  CodeCompletionTabAcceptMode,
  PostfixExpandKeyKind,
  PythonServerPreference,
  PythonTypeCheckingMode,
} from '../settings.models';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

interface PostfixCatalogEntry {
  readonly id: string;
  readonly languageGroup: 'TS/JS' | 'Rust' | 'Python' | 'Java';
  readonly key: string;
  readonly description: string;
  readonly before: string;
  readonly after: string;
}

const POSTFIX_CATALOG: readonly PostfixCatalogEntry[] = [
  // TypeScript / JavaScript
  {
    id: 'ts:.log',
    languageGroup: 'TS/JS',
    key: '.log',
    description: 'Wrap expression in console.log(...)',
    before: 'user.name.log',
    after: 'console.log(user.name)',
  },
  {
    id: 'ts:.const',
    languageGroup: 'TS/JS',
    key: '.const',
    description: 'Introduce const variable',
    before: 'fetchUser().const',
    after: 'const value = fetchUser();',
  },
  {
    id: 'ts:.let',
    languageGroup: 'TS/JS',
    key: '.let',
    description: 'Introduce let variable',
    before: 'count + 1.let',
    after: 'let value = count + 1;',
  },
  {
    id: 'ts:.if',
    languageGroup: 'TS/JS',
    key: '.if',
    description: 'Wrap condition in if block',
    before: 'isReady.if',
    after: 'if (isReady) {\n  |\n}',
  },
  {
    id: 'ts:.not',
    languageGroup: 'TS/JS',
    key: '.not',
    description: 'Negate boolean expression',
    before: 'isValid.not',
    after: '!isValid',
  },
  {
    id: 'ts:.for',
    languageGroup: 'TS/JS',
    key: '.for',
    description: 'Iterate with for..of loop',
    before: 'orders.for',
    after: 'for (const item of orders) {\n  |\n}',
  },
  {
    id: 'ts:.return',
    languageGroup: 'TS/JS',
    key: '.return',
    description: 'Return expression from function',
    before: 'result.return',
    after: 'return result;',
  },
  {
    id: 'ts:.await',
    languageGroup: 'TS/JS',
    key: '.await',
    description: 'Await promise expression',
    before: 'loadOrder(id).await',
    after: 'await loadOrder(id)',
  },
  // Rust
  {
    id: 'rust:.dbg',
    languageGroup: 'Rust',
    key: '.dbg',
    description: 'Wrap expression in dbg!(...)',
    before: 'config.dbg',
    after: 'dbg!(config)',
  },
  {
    id: 'rust:.ok',
    languageGroup: 'Rust',
    key: '.ok',
    description: 'Wrap value in Ok(...)',
    before: 'value.ok',
    after: 'Ok(value)',
  },
  {
    id: 'rust:.some',
    languageGroup: 'Rust',
    key: '.some',
    description: 'Wrap value in Some(...)',
    before: 'user.some',
    after: 'Some(user)',
  },
  {
    id: 'rust:.let',
    languageGroup: 'Rust',
    key: '.let',
    description: 'Bind expression to immutable let',
    before: 'compute().let',
    after: 'let value = compute();',
  },
  {
    id: 'rust:.letm',
    languageGroup: 'Rust',
    key: '.letm',
    description: 'Bind expression to mutable let mut',
    before: 'Vec::new().letm',
    after: 'let mut value = Vec::new();',
  },
  {
    id: 'rust:.match',
    languageGroup: 'Rust',
    key: '.match',
    description: 'Expand match expression',
    before: 'status.match',
    after: 'match status {\n    pattern => |,\n    _ => todo!(),\n}',
  },
  // Python
  {
    id: 'python:.print',
    languageGroup: 'Python',
    key: '.print',
    description: 'Wrap expression in print(...)',
    before: 'user.name.print',
    after: 'print(user.name)',
  },
  {
    id: 'python:.if',
    languageGroup: 'Python',
    key: '.if',
    description: 'Wrap condition in if block',
    before: 'is_valid.if',
    after: 'if is_valid:\n    |',
  },
  {
    id: 'python:.not',
    languageGroup: 'Python',
    key: '.not',
    description: 'Negate with Python not',
    before: 'flag.not',
    after: 'not flag',
  },
  {
    id: 'python:.for',
    languageGroup: 'Python',
    key: '.for',
    description: 'Iterate with for item in expr',
    before: 'items.for',
    after: 'for item in items:\n    |',
  },
  {
    id: 'python:.fori',
    languageGroup: 'Python',
    key: '.fori',
    description: 'Iterate with enumerate(...)',
    before: 'items.fori',
    after: 'for idx, item in enumerate(items):\n    |',
  },
  {
    id: 'python:.len',
    languageGroup: 'Python',
    key: '.len',
    description: 'Wrap expression in len(...)',
    before: 'items.len',
    after: 'len(items)',
  },
  {
    id: 'python:.none',
    languageGroup: 'Python',
    key: '.none',
    description: 'Check if expr is None',
    before: 'user.none',
    after: 'if user is None:\n    |',
  },
  {
    id: 'python:.notnull',
    languageGroup: 'Python',
    key: '.notnull',
    description: 'Check if expr is not None',
    before: 'user.notnull',
    after: 'if user is not None:\n    |',
  },
  {
    id: 'python:.return',
    languageGroup: 'Python',
    key: '.return',
    description: 'Return expression',
    before: 'result.return',
    after: 'return result',
  },
  {
    id: 'python:.var',
    languageGroup: 'Python',
    key: '.var',
    description: 'Introduce Python variable',
    before: 'load().var',
    after: 'value = load()',
  },
  {
    id: 'python:.await',
    languageGroup: 'Python',
    key: '.await',
    description: 'Await coroutine expression',
    before: 'fetch().await',
    after: 'await fetch()',
  },
  {
    id: 'python:.try',
    languageGroup: 'Python',
    key: '.try',
    description: 'Wrap statement in try / except',
    before: 'parse(raw).try',
    after: 'try:\n    parse(raw)\nexcept Exception as err:\n    |',
  },
  {
    id: 'python:.with',
    languageGroup: 'Python',
    key: '.with',
    description: 'Wrap context manager in with',
    before: 'open(path).with',
    after: 'with open(path) as ctx:\n    |',
  },
  {
    id: 'python:.list',
    languageGroup: 'Python',
    key: '.list',
    description: 'Convert iterable to list(...)',
    before: 'gen.list',
    after: 'list(gen)',
  },
  // Java
  {
    id: 'java:.sout',
    languageGroup: 'Java',
    key: '.sout',
    description: 'Print with System.out.println',
    before: 'user.sout',
    after: 'System.out.println(user);',
  },
  {
    id: 'java:.soutv',
    languageGroup: 'Java',
    key: '.soutv',
    description: 'Print name and value',
    before: 'count.soutv',
    after: 'System.out.println("count = " + count);',
  },
  {
    id: 'java:.serr',
    languageGroup: 'Java',
    key: '.serr',
    description: 'Print to System.err.println',
    before: 'err.serr',
    after: 'System.err.println(err);',
  },
  {
    id: 'java:.var',
    languageGroup: 'Java',
    key: '.var',
    description: 'Introduce local var variable',
    before: 'service.load().var',
    after: 'var value = service.load();',
  },
  {
    id: 'java:.field',
    languageGroup: 'Java',
    key: '.field',
    description: 'Assign to this.<field>',
    before: 'name.field',
    after: 'this.field = name;',
  },
  {
    id: 'java:.if',
    languageGroup: 'Java',
    key: '.if',
    description: 'Wrap condition in if block',
    before: 'ready.if',
    after: 'if (ready) {\n    |\n}',
  },
  {
    id: 'java:.null',
    languageGroup: 'Java',
    key: '.null',
    description: 'Check if expression == null',
    before: 'user.null',
    after: 'if (user == null) {\n    |\n}',
  },
  {
    id: 'java:.nn',
    languageGroup: 'Java',
    key: '.nn',
    description: 'Check if expression != null',
    before: 'user.nn',
    after: 'if (user != null) {\n    |\n}',
  },
  {
    id: 'java:.for',
    languageGroup: 'Java',
    key: '.for',
    description: 'Enhanced for-each loop',
    before: 'orders.for',
    after: 'for (var item : orders) {\n    |\n}',
  },
  {
    id: 'java:.fori',
    languageGroup: 'Java',
    key: '.fori',
    description: 'Indexed for loop',
    before: 'items.fori',
    after: 'for (int i = 0; i < items.size(); i++) {\n    |\n}',
  },
  {
    id: 'java:.return',
    languageGroup: 'Java',
    key: '.return',
    description: 'Return expression',
    before: 'result.return',
    after: 'return result;',
  },
  {
    id: 'java:.opt',
    languageGroup: 'Java',
    key: '.opt',
    description: 'Wrap in Optional.ofNullable(...)',
    before: 'user.opt',
    after: 'Optional.ofNullable(user)',
  },
  {
    id: 'java:.try',
    languageGroup: 'Java',
    key: '.try',
    description: 'Wrap statement in try / catch',
    before: 'readFile().try',
    after: 'try {\n    readFile();\n} catch (Exception e) {\n    |\n}',
  },
];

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

@Component({
  selector: 'dc-settings-postfix-completion-page',
  imports: [DataGridComponent],
  template: `
    <div class="dc-page dc-postfix-page">
      <div class="dc-row-inline">
        <label class="dc-label-inline" for="dc-pf-expand-key">Expand postfix templates with:</label>
        <select
          id="dc-pf-expand-key"
          class="dc-select dc-select-sm"
          [value]="cc().postfixExpandKey"
          (change)="onExpandKeyChange($event)"
        >
          <option value="tab" [selected]="cc().postfixExpandKey === 'tab'">Tab</option>
          <option value="enter" [selected]="cc().postfixExpandKey === 'enter'">Enter</option>
          <option value="space" [selected]="cc().postfixExpandKey === 'space'">Space</option>
        </select>

        <label class="dc-label-inline" for="dc-pf-lang">Language:</label>
        <select
          id="dc-pf-lang"
          class="dc-select dc-select-sm"
          [value]="languageFilter()"
          (change)="onLanguageFilterChange($event)"
        >
          <option value="ALL">All Languages</option>
          <option value="TS/JS">TypeScript / JavaScript</option>
          <option value="Rust">Rust</option>
          <option value="Python">Python</option>
          <option value="Java">Java</option>
        </select>

        <label class="dc-sr-only" for="dc-pf-search">Filter postfix templates</label>
        <input
          id="dc-pf-search"
          type="search"
          class="dc-input dc-input-grow"
          placeholder="Search postfix templates (.log, .sout, .print)..."
          [value]="filterQuery()"
          (input)="onFilterInput($event)"
        />
      </div>

      <div class="dc-pf-grid-host">
        <dc-data-grid
          [tableModel]="tableModel()"
          [tableOptions]="tableOptions"
          ariaLabel="Postfix completion templates"
        />
      </div>

      <div class="dc-row-inline">
        <label class="dc-label-inline" for="dc-pf-select">Inspect / toggle template:</label>
        <select
          id="dc-pf-select"
          class="dc-select dc-input-grow"
          [value]="selectedEntry()?.id ?? ''"
          (change)="onSelectedChange($event)"
        >
          @for (item of filteredEntries(); track item.id) {
            <option [value]="item.id" [selected]="item.id === selectedEntry()?.id">
              {{ item.languageGroup }} {{ item.key }} — {{ item.description }}
            </option>
          }
        </select>
      </div>

      @if (selectedEntry(); as entry) {
        <section class="dc-section dc-pf-preview" aria-label="Postfix template preview">
          <div class="dc-row-inline">
            <strong>{{ entry.languageGroup }} {{ entry.key }}</strong>
            <span class="dc-help">{{ entry.description }}</span>
            <label class="dc-checkbox-label">
              <input
                type="checkbox"
                [checked]="isEntryEnabled(entry.id)"
                (change)="toggleEntryEnabled(entry.id, $event)"
              />
              <span>Enabled</span>
            </label>
          </div>
          <div class="dc-two-col">
            <div class="dc-field-stack">
              <span class="dc-section-title">Before</span>
              <pre class="dc-preview-code">{{ entry.before }}</pre>
            </div>
            <div class="dc-field-stack">
              <span class="dc-section-title">After</span>
              <pre class="dc-preview-code">{{ entry.after }}</pre>
            </div>
          </div>
        </section>
      }
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-postfix-page {
        gap: 10px;
      }
      .dc-pf-grid-host {
        height: 250px;
        border: 1px solid var(--dc-border);
        border-radius: var(--dc-radius-sm);
        overflow: hidden;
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
export class SettingsPostfixCompletionPageComponent {
  readonly store = inject(SettingsStoreService);
  readonly searchQuery = input('');

  readonly cc = computed(() => this.store.draft().codeCompletion);
  readonly languageFilter = signal<'ALL' | 'TS/JS' | 'Rust' | 'Python' | 'Java'>('ALL');
  readonly filterQuery = signal('');
  readonly selectedId = signal<string>(POSTFIX_CATALOG[0]?.id ?? '');

  readonly filteredEntries = computed(() => {
    const lang = this.languageFilter();
    const q = (this.filterQuery().trim() || this.searchQuery().trim()).toLowerCase();
    return POSTFIX_CATALOG.filter((entry) => {
      if (lang !== 'ALL' && entry.languageGroup !== lang) return false;
      if (!q) return true;
      return (
        entry.key.toLowerCase().includes(q) ||
        entry.description.toLowerCase().includes(q) ||
        entry.languageGroup.toLowerCase().includes(q) ||
        entry.after.toLowerCase().includes(q)
      );
    });
  });

  readonly selectedEntry = computed(() => {
    const list = this.filteredEntries();
    return list.find((e) => e.id === this.selectedId()) ?? list[0] ?? null;
  });

  readonly tableOptions: TableOptions = {
    ...new TableOptions(),
    hoverRowVisible: true,
    defaultRowHeights: { header: 28, body: 26, footer: 0 },
  };

  readonly tableModel = computed<TableModelIf>(() => {
    const disabled = new Set(this.cc().disabledPostfixIds);
    const rows = this.filteredEntries().map((entry) => ({
      id: entry.id,
      language: entry.languageGroup,
      key: entry.key,
      status: disabled.has(entry.id) ? 'Disabled' : 'Active',
      description: entry.description,
    }));
    const columns: ColumnDefIf[] = [
      ColumnDef.create({ property: 'language', headerLabel: 'Language', width: px90 }),
      ColumnDef.create({ property: 'key', headerLabel: 'Key', width: px100 }),
      ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px100 }),
      ColumnDef.create({ property: 'description', headerLabel: 'Description', width: px220 }),
    ];
    return TableFactory.createTableModel({ rows, columnDefs: columns });
  });

  isEntryEnabled(id: string): boolean {
    return !this.cc().disabledPostfixIds.includes(id);
  }

  toggleEntryEnabled(id: string, event: Event): void {
    const enabled = (event.target as HTMLInputElement).checked;
    const cur = new Set(this.cc().disabledPostfixIds);
    if (enabled) cur.delete(id);
    else cur.add(id);
    this.store.patchCodeCompletion({ disabledPostfixIds: [...cur] });
  }

  onExpandKeyChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as PostfixExpandKeyKind;
    this.store.patchCodeCompletion({ postfixExpandKey: value });
  }

  onLanguageFilterChange(event: Event): void {
    this.languageFilter.set(
      (event.target as HTMLSelectElement).value as 'ALL' | 'TS/JS' | 'Rust' | 'Python' | 'Java',
    );
  }

  onFilterInput(event: Event): void {
    this.filterQuery.set((event.target as HTMLInputElement).value);
  }

  onSelectedChange(event: Event): void {
    this.selectedId.set((event.target as HTMLSelectElement).value);
  }
}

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

@Component({
  selector: 'dc-settings-python-language-page',
  template: `
    <div class="dc-page">
      <section class="dc-section" aria-labelledby="dc-py-env-title">
        <h3 id="dc-py-env-title" class="dc-section-title">Python Interpreter &amp; Environment</h3>

        <div class="dc-row-inline">
          <span class="dc-label">Detected interpreter:</span>
          <code class="dc-code-pill">
            {{
              detectedPython()?.selected?.pythonPath ||
                'Not detected yet (click Detect Environment)'
            }}
          </code>
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="probing()"
            (click)="detectEnv()"
          >
            {{ probing() ? 'Detecting...' : 'Detect Environment' }}
          </button>
        </div>

        @if ((detectedPython()?.restrictedSkippedLocalVenvs?.length ?? 0) > 0) {
          <div class="dc-help" role="status">
            Restricted Mode: workspace-local .venv binaries are blocked until this folder is
            trusted.
          </div>
        }

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-py-custom-path">Custom interpreter path:</label>
          <input
            id="dc-py-custom-path"
            type="text"
            class="dc-input dc-input-grow"
            placeholder="Auto-detect (.venv / Poetry / Conda / system python3)"
            [value]="py().interpreterPath"
            (input)="onInterpreterChange($event)"
          />
        </div>
      </section>

      <section class="dc-section" aria-labelledby="dc-py-lsp-title">
        <h3 id="dc-py-lsp-title" class="dc-section-title">Python Language Server &amp; Linting</h3>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-py-server">Language server:</label>
          <select
            id="dc-py-server"
            class="dc-select dc-select-sm"
            [value]="py().serverPreference"
            (change)="onServerChange($event)"
          >
            <option value="auto" [selected]="py().serverPreference === 'auto'">
              Auto (basedpyright -&gt; pyright -&gt; pylsp)
            </option>
            <option value="basedpyright" [selected]="py().serverPreference === 'basedpyright'">
              basedpyright-langserver
            </option>
            <option value="pyright" [selected]="py().serverPreference === 'pyright'">
              pyright-langserver
            </option>
            <option value="pylsp" [selected]="py().serverPreference === 'pylsp'">pylsp</option>
          </select>
        </div>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-py-typecheck">Type checking mode:</label>
          <select
            id="dc-py-typecheck"
            class="dc-select dc-select-sm"
            [value]="py().typeCheckingMode"
            (change)="onTypeCheckChange($event)"
          >
            <option value="off" [selected]="py().typeCheckingMode === 'off'">Off</option>
            <option value="basic" [selected]="py().typeCheckingMode === 'basic'">Basic</option>
            <option value="standard" [selected]="py().typeCheckingMode === 'standard'">
              Standard (Recommended)
            </option>
            <option value="strict" [selected]="py().typeCheckingMode === 'strict'">Strict</option>
          </select>
        </div>

        <label class="dc-checkbox-label">
          <input
            id="dc-py-ruff"
            type="checkbox"
            [checked]="py().ruffEnabled"
            (change)="onRuffToggle($event)"
          />
          <span>Enable Ruff LSP for fast diagnostics &amp; quick fixes</span>
        </label>
      </section>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-code-pill {
        padding: 3px 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        font-family: var(--dc-font-mono);
        font-size: 11px;
      }
    `,
  ],
})
export class SettingsPythonLanguagePageComponent implements OnInit {
  readonly store = inject(SettingsStoreService);
  private readonly lsp = inject(LspService);

  readonly searchQuery = input('');
  readonly py = computed(() => this.store.draft().pythonLanguage);
  readonly detectedPython = computed(() => this.lsp.pythonEnvironment());
  readonly probing = signal(false);

  ngOnInit(): void {
    if (!this.detectedPython()) {
      void this.detectEnv();
    }
  }

  async detectEnv(): Promise<void> {
    this.probing.set(true);
    try {
      await this.lsp.detectPythonEnvironment(undefined, this.py().interpreterPath || null);
    } finally {
      this.probing.set(false);
    }
  }

  onInterpreterChange(event: Event): void {
    this.store.patchPythonLanguage({ interpreterPath: (event.target as HTMLInputElement).value });
  }

  onServerChange(event: Event): void {
    this.store.patchPythonLanguage({
      serverPreference: (event.target as HTMLSelectElement).value as PythonServerPreference,
    });
  }

  onTypeCheckChange(event: Event): void {
    this.store.patchPythonLanguage({
      typeCheckingMode: (event.target as HTMLSelectElement).value as PythonTypeCheckingMode,
    });
  }

  onRuffToggle(event: Event): void {
    this.store.patchPythonLanguage({ ruffEnabled: (event.target as HTMLInputElement).checked });
  }
}

@Component({
  selector: 'dc-settings-java-language-page',
  template: `
    <div class="dc-page">
      <section class="dc-section" aria-labelledby="dc-java-env-title">
        <h3 id="dc-java-env-title" class="dc-section-title">JDK &amp; Eclipse jdtls</h3>

        <div class="dc-row-inline">
          <span class="dc-label">Detected JDK:</span>
          <code class="dc-code-pill">
            {{
              detectedJava()?.jdk
                ? detectedJava()!.jdk!.javaHome +
                  (detectedJava()!.jdk!.majorVersion
                    ? ' (Java ' + detectedJava()!.jdk!.majorVersion + ')'
                    : '')
                : 'Not detected yet'
            }}
          </code>
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="probing()"
            (click)="detectEnv()"
          >
            {{ probing() ? 'Detecting...' : 'Detect JDK / jdtls' }}
          </button>
        </div>

        <div class="dc-row-inline">
          <span class="dc-label">Build Tool:</span>
          <code class="dc-code-pill">{{ detectedJava()?.buildTool || 'none' }}</code>
          <span class="dc-label-inline">jdtls:</span>
          <code class="dc-code-pill">
            {{
              detectedJava()?.jdtls?.command || detectedJava()?.jdtls?.launcherJar || 'Not found'
            }}
          </code>
        </div>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-java-home">JAVA_HOME override:</label>
          <input
            id="dc-java-home"
            type="text"
            class="dc-input dc-input-grow"
            placeholder="Auto-detect JDK 17+"
            [value]="java().javaHome"
            (input)="onJavaHomeChange($event)"
          />
        </div>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-java-jdtls">jdtls executable / launcher:</label>
          <input
            id="dc-java-jdtls"
            type="text"
            class="dc-input dc-input-grow"
            placeholder="Auto-detect jdtls on PATH"
            [value]="java().jdtlsPath"
            (input)="onJdtlsPathChange($event)"
          />
        </div>
      </section>

      <section class="dc-section" aria-labelledby="dc-java-build-title">
        <h3 id="dc-java-build-title" class="dc-section-title">
          Maven / Gradle &amp; Workspace Cache
        </h3>

        <label class="dc-checkbox-label">
          <input
            id="dc-java-maven"
            type="checkbox"
            [checked]="java().mavenImportEnabled"
            (change)="onBoolChange('mavenImportEnabled', $event)"
          />
          <span>Enable Maven project import in jdtls (Trusted workspaces only)</span>
        </label>

        <label class="dc-checkbox-label">
          <input
            id="dc-java-gradle"
            type="checkbox"
            [checked]="java().gradleImportEnabled"
            (change)="onBoolChange('gradleImportEnabled', $event)"
          />
          <span>Enable Gradle project import in jdtls (Trusted workspaces only)</span>
        </label>

        <div class="dc-row-inline">
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="cleaningCache()"
            (click)="cleanCache()"
          >
            {{ cleaningCache() ? 'Cleaning...' : 'Clean Java Workspace Cache' }}
          </button>
          @if (cacheFeedback(); as msg) {
            <span class="dc-help" role="status" aria-live="polite">{{ msg }}</span>
          }
        </div>
      </section>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-code-pill {
        padding: 3px 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        font-family: var(--dc-font-mono);
        font-size: 11px;
      }
    `,
  ],
})
export class SettingsJavaLanguagePageComponent implements OnInit {
  readonly store = inject(SettingsStoreService);
  private readonly lsp = inject(LspService);

  readonly searchQuery = input('');
  readonly java = computed(() => this.store.draft().javaLanguage);
  readonly detectedJava = computed(() => this.lsp.javaEnvironment());
  readonly probing = signal(false);
  readonly cleaningCache = signal(false);
  readonly cacheFeedback = signal<string | null>(null);

  ngOnInit(): void {
    if (!this.detectedJava()) {
      void this.detectEnv();
    }
  }

  async detectEnv(): Promise<void> {
    this.probing.set(true);
    try {
      await this.lsp.detectJavaEnvironment();
    } finally {
      this.probing.set(false);
    }
  }

  onJavaHomeChange(event: Event): void {
    this.store.patchJavaLanguage({ javaHome: (event.target as HTMLInputElement).value });
  }

  onJdtlsPathChange(event: Event): void {
    this.store.patchJavaLanguage({ jdtlsPath: (event.target as HTMLInputElement).value });
  }

  onBoolChange(key: 'mavenImportEnabled' | 'gradleImportEnabled', event: Event): void {
    this.store.patchJavaLanguage({ [key]: (event.target as HTMLInputElement).checked });
  }

  async cleanCache(): Promise<void> {
    this.cleaningCache.set(true);
    this.cacheFeedback.set(null);
    try {
      const removed = await this.lsp.cleanJavaWorkspaceCache();
      this.cacheFeedback.set(
        removed
          ? 'Cleared isolated jdtls -data workspace cache.'
          : 'No jdtls cache directory existed for this workspace.',
      );
    } finally {
      this.cleaningCache.set(false);
    }
  }
}
