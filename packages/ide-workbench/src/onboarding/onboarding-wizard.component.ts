import {
  Component,
  ElementRef,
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
  KeymapProfileId,
  LocalePreference,
  ToastService,
} from '@dev-commander/ui-kit';
import { OnboardingSourceEditorDto } from '../sync-onboarding/sync-onboarding.models';
import { SyncOnboardingService } from '../sync-onboarding/sync-onboarding.service';

type WizardStep = 0 | 1 | 2 | 3 | 4;
type OnboardingKeymapPreset = 'webstorm-macos' | 'webstorm-win-linux' | 'vscode' | 'dc-standard';

const TOTAL_STEPS = 5;

@Component({
  selector: 'dc-onboarding-wizard',
  imports: [DcIconComponent],
  styleUrl: './onboarding-wizard.component.css',
  template: `
    <dialog
      #dialogEl
      class="dc-ob-dialog"
      data-testid="dc-onboarding-dialog"
      [attr.aria-labelledby]="titleId"
      (cancel)="onNativeCancel($event)"
      (close)="onNativeClose()"
    >
      <div class="dc-ob-surface">
        <header class="dc-ob-header">
          <div class="dc-ob-title-group">
            <h1 [id]="titleId" class="dc-ob-title">{{ i18n.t('onboarding.title') }}</h1>
            <span class="dc-ob-step-meta">
              {{ i18n.t('onboarding.stepIndicator', { current: step() + 1, total: totalSteps }) }}
            </span>
          </div>
          <button
            type="button"
            class="dc-ob-close"
            [attr.aria-label]="i18n.t('modal.close')"
            [title]="i18n.t('common.close')"
            (click)="requestClose()"
          >
            <dc-icon name="close" [size]="14" />
          </button>
        </header>

        <nav class="dc-ob-stepper" [attr.aria-label]="i18n.t('onboarding.stepsAria')">
          <ol class="dc-ob-steps-list">
            @for (labelKey of stepLabelKeys; track labelKey; let idx = $index) {
              <li>
                <button
                  type="button"
                  class="dc-ob-step-pill"
                  [class.active]="step() === idx"
                  [class.done]="step() > idx"
                  [attr.aria-current]="step() === idx ? 'step' : null"
                  (click)="goToStep(idx)"
                >
                  <span class="dc-ob-step-num" aria-hidden="true">{{ idx + 1 }}</span>
                  <span>{{ i18n.t(labelKey) }}</span>
                </button>
              </li>
            }
          </ol>
        </nav>

        <div class="dc-ob-body">
          @switch (step()) {
            @case (0) {
              <section class="dc-ob-panel">
                <h2 #stepHeading tabindex="-1" class="dc-ob-heading">
                  {{ i18n.t('onboarding.lang.heading') }}
                </h2>
                <p class="dc-ob-sub">
                  {{
                    i18n.t('onboarding.lang.subtitle', {
                      osLocale: i18n.osLocale().toUpperCase(),
                    })
                  }}
                </p>
                <fieldset class="dc-ob-fieldset">
                  <legend class="dc-ob-legend">{{ i18n.t('onboarding.lang.legend') }}</legend>
                  <div class="dc-ob-choice-grid">
                    <label class="dc-ob-card" [class.selected]="selectedLocale() === 'auto'">
                      <input
                        type="radio"
                        name="ob-locale"
                        value="auto"
                        data-testid="dc-ob-lang-auto"
                        [checked]="selectedLocale() === 'auto'"
                        (change)="onSelectLocale('auto')"
                      />
                      <span>
                        {{
                          i18n.t('settings.appearance.languageAuto', {
                            osLocale: i18n.osLocale().toUpperCase(),
                          })
                        }}
                      </span>
                    </label>
                    <label class="dc-ob-card" [class.selected]="selectedLocale() === 'en'">
                      <input
                        type="radio"
                        name="ob-locale"
                        value="en"
                        data-testid="dc-ob-lang-en"
                        [checked]="selectedLocale() === 'en'"
                        (change)="onSelectLocale('en')"
                      />
                      <span>{{ i18n.t('settings.appearance.languageEn') }}</span>
                    </label>
                    <label class="dc-ob-card" [class.selected]="selectedLocale() === 'de'">
                      <input
                        type="radio"
                        name="ob-locale"
                        value="de"
                        data-testid="dc-ob-lang-de"
                        [checked]="selectedLocale() === 'de'"
                        (change)="onSelectLocale('de')"
                      />
                      <span>{{ i18n.t('settings.appearance.languageDe') }}</span>
                    </label>
                    <label class="dc-ob-card" [class.selected]="selectedLocale() === 'fr'">
                      <input
                        type="radio"
                        name="ob-locale"
                        value="fr"
                        data-testid="dc-ob-lang-fr"
                        [checked]="selectedLocale() === 'fr'"
                        (change)="onSelectLocale('fr')"
                      />
                      <span>{{ i18n.t('settings.appearance.languageFr') }}</span>
                    </label>
                    <label class="dc-ob-card" [class.selected]="selectedLocale() === 'es'">
                      <input
                        type="radio"
                        name="ob-locale"
                        value="es"
                        data-testid="dc-ob-lang-es"
                        [checked]="selectedLocale() === 'es'"
                        (change)="onSelectLocale('es')"
                      />
                      <span>{{ i18n.t('settings.appearance.languageEs') }}</span>
                    </label>
                    <label class="dc-ob-card" [class.selected]="selectedLocale() === 'pl'">
                      <input
                        type="radio"
                        name="ob-locale"
                        value="pl"
                        data-testid="dc-ob-lang-pl"
                        [checked]="selectedLocale() === 'pl'"
                        (change)="onSelectLocale('pl')"
                      />
                      <span>{{ i18n.t('settings.appearance.languagePl') }}</span>
                    </label>
                    <label class="dc-ob-card" [class.selected]="selectedLocale() === 'ru'">
                      <input
                        type="radio"
                        name="ob-locale"
                        value="ru"
                        data-testid="dc-ob-lang-ru"
                        [checked]="selectedLocale() === 'ru'"
                        (change)="onSelectLocale('ru')"
                      />
                      <span>{{ i18n.t('settings.appearance.languageRu') }}</span>
                    </label>
                  </div>
                </fieldset>
              </section>
            }

            @case (1) {
              <section class="dc-ob-panel">
                <h2 #stepHeading tabindex="-1" class="dc-ob-heading">
                  {{ i18n.t('onboarding.import.heading') }}
                </h2>
                <p class="dc-ob-sub">{{ i18n.t('onboarding.import.subtitle') }}</p>

                <div class="dc-ob-editor-grid">
                  @for (ed of detectedEditors(); track ed.editor) {
                    <button
                      type="button"
                      class="dc-ob-editor-btn"
                      [attr.data-testid]="'dc-ob-editor-' + ed.editor"
                      [class.selected]="selectedEditor() === ed.editor"
                      (click)="selectEditor(ed.editor)"
                    >
                      <span class="dc-ob-editor-name">{{ ed.displayName }}</span>
                      <span class="dc-ob-badge" [class.installed]="ed.installed">
                        {{
                          ed.installed
                            ? i18n.t('onboarding.import.detected')
                            : i18n.t('onboarding.import.notDetected')
                        }}
                      </span>
                    </button>
                  }
                </div>

                <div class="dc-ob-inline-field">
                  <label for="dc-ob-custom-dir">
                    {{ i18n.t('onboarding.import.customPathLabel') }}
                  </label>
                  <div class="dc-ob-inline-row">
                    <input
                      id="dc-ob-custom-dir"
                      type="text"
                      class="dc-ob-input"
                      data-testid="dc-ob-custom-dir-input"
                      [placeholder]="i18n.t('onboarding.import.customPathPlaceholder')"
                      [value]="customEditorDir()"
                      (input)="customEditorDir.set(inputVal($event))"
                    />
                    <button
                      type="button"
                      class="dc-ob-btn"
                      data-testid="dc-ob-preview-btn"
                      [disabled]="syncService.importPreviewLoading()"
                      (click)="onPreviewImport()"
                    >
                      {{ i18n.t('onboarding.import.previewBtn') }}
                    </button>
                  </div>
                </div>

                @if (syncService.importPreview(); as preview) {
                  <div class="dc-ob-preview-grid" data-testid="dc-ob-import-preview">
                    <div class="dc-ob-preview-col">
                      <h3>{{ i18n.t('onboarding.import.willImportHeading') }}</h3>
                      @if (preview.willImport.length > 0) {
                        <ul class="dc-ob-list">
                          @for (item of preview.willImport; track item.category) {
                            <li>
                              <label class="dc-ob-check">
                                <input
                                  type="checkbox"
                                  [checked]="selectedCategories().has(item.category)"
                                  (change)="toggleCategory(item.category, $event)"
                                />
                                <span>
                                  <strong>{{ i18n.t(item.titleKey) }}</strong>
                                  <span class="dc-ob-muted"> — {{ item.detail }}</span>
                                </span>
                              </label>
                            </li>
                          }
                        </ul>
                        <button
                          type="button"
                          class="dc-ob-btn dc-ob-btn-primary"
                          data-testid="dc-ob-apply-import-btn"
                          [disabled]="selectedCategories().size === 0"
                          (click)="onApplyImport()"
                        >
                          {{ i18n.t('onboarding.import.applyBtn') }}
                        </button>
                      } @else {
                        <p class="dc-ob-muted">
                          {{
                            i18n.t('onboarding.import.nothingFound', {
                              editor: preview.displayName,
                            })
                          }}
                        </p>
                      }
                    </div>

                    <div class="dc-ob-preview-col dc-ob-preview-limits">
                      <h3>{{ i18n.t('onboarding.import.willNotImportHeading') }}</h3>
                      <ul class="dc-ob-list">
                        @for (skip of preview.willNotImport; track skip.category + skip.reasonKey) {
                          <li class="dc-ob-skip-item">
                            <dc-icon name="info" [size]="13" tone="warning" />
                            <span>
                              {{ i18n.t(skip.reasonKey) }}
                              @if (skip.detail) {
                                <span class="dc-ob-item-detail"> — {{ skip.detail }}</span>
                              }
                            </span>
                          </li>
                        }
                      </ul>
                    </div>
                  </div>
                }
              </section>
            }

            @case (2) {
              <section class="dc-ob-panel">
                <h2 #stepHeading tabindex="-1" class="dc-ob-heading">
                  {{ i18n.t('onboarding.keymap.heading') }}
                </h2>
                <p class="dc-ob-sub">{{ i18n.t('onboarding.keymap.subtitle') }}</p>
                <fieldset class="dc-ob-fieldset">
                  <legend class="dc-ob-legend">{{ i18n.t('onboarding.keymap.legend') }}</legend>
                  <div class="dc-ob-choice-grid">
                    <label
                      class="dc-ob-card"
                      [class.selected]="selectedKeymapPreset() === 'webstorm-macos'"
                    >
                      <input
                        type="radio"
                        name="ob-keymap"
                        value="webstorm-macos"
                        data-testid="dc-ob-keymap-webstorm-mac"
                        [checked]="selectedKeymapPreset() === 'webstorm-macos'"
                        (change)="selectedKeymapPreset.set('webstorm-macos')"
                      />
                      <span>{{ i18n.t('onboarding.keymap.webstormMac') }}</span>
                    </label>
                    <label
                      class="dc-ob-card"
                      [class.selected]="selectedKeymapPreset() === 'webstorm-win-linux'"
                    >
                      <input
                        type="radio"
                        name="ob-keymap"
                        value="webstorm-win-linux"
                        data-testid="dc-ob-keymap-webstorm-win"
                        [checked]="selectedKeymapPreset() === 'webstorm-win-linux'"
                        (change)="selectedKeymapPreset.set('webstorm-win-linux')"
                      />
                      <span>{{ i18n.t('onboarding.keymap.webstormWin') }}</span>
                    </label>
                    <label
                      class="dc-ob-card"
                      [class.selected]="selectedKeymapPreset() === 'vscode'"
                    >
                      <input
                        type="radio"
                        name="ob-keymap"
                        value="vscode"
                        data-testid="dc-ob-keymap-vscode"
                        [checked]="selectedKeymapPreset() === 'vscode'"
                        (change)="selectedKeymapPreset.set('vscode')"
                      />
                      <span>{{ i18n.t('onboarding.keymap.vscode') }}</span>
                    </label>
                    <label
                      class="dc-ob-card"
                      [class.selected]="selectedKeymapPreset() === 'dc-standard'"
                    >
                      <input
                        type="radio"
                        name="ob-keymap"
                        value="dc-standard"
                        data-testid="dc-ob-keymap-dc-standard"
                        [checked]="selectedKeymapPreset() === 'dc-standard'"
                        (change)="selectedKeymapPreset.set('dc-standard')"
                      />
                      <span>{{ i18n.t('onboarding.keymap.dcDefault') }}</span>
                    </label>
                  </div>
                </fieldset>
              </section>
            }

            @case (3) {
              <section class="dc-ob-panel">
                <h2 #stepHeading tabindex="-1" class="dc-ob-heading">
                  {{ i18n.t('onboarding.ai.heading') }}
                </h2>
                <p class="dc-ob-sub">{{ i18n.t('onboarding.ai.subtitle') }}</p>

                <div class="dc-ob-ai-grid">
                  <div class="dc-ob-preview-col">
                    <h3>{{ i18n.t('onboarding.ai.localModelsHeading') }}</h3>
                    @if (localModels().length > 0) {
                      <ul class="dc-ob-list">
                        @for (m of localModels(); track m.runtime + m.modelId) {
                          <li>
                            <strong>{{ m.runtime }}</strong>: {{ m.modelId }}
                          </li>
                        }
                      </ul>
                    } @else {
                      <p class="dc-ob-muted">{{ i18n.t('onboarding.ai.noLocalModels') }}</p>
                    }
                  </div>

                  <div class="dc-ob-preview-col">
                    <h3>{{ i18n.t('onboarding.ai.acpHeading') }}</h3>
                    <ul class="dc-ob-list">
                      @for (agent of acpAgents(); track agent.id) {
                        <li class="dc-ob-agent-row">
                          <span>{{ agent.name }}</span>
                          <span class="dc-ob-badge" [class.installed]="agent.installed">
                            {{
                              agent.installed
                                ? i18n.t('onboarding.ai.acpInstalled')
                                : i18n.t('onboarding.ai.acpNotInstalled')
                            }}
                          </span>
                        </li>
                      }
                    </ul>
                  </div>
                </div>

                @if (keyableProviders().length > 0) {
                  <div class="dc-ob-key-box">
                    <h3>{{ i18n.t('onboarding.ai.keysHeading') }}</h3>
                    <p class="dc-ob-muted">{{ i18n.t('onboarding.ai.keysNotice') }}</p>
                    <div class="dc-ob-inline-row">
                      <label for="dc-ob-provider-select">
                        {{ i18n.t('onboarding.ai.providerLabel') }}
                      </label>
                      <select
                        id="dc-ob-provider-select"
                        class="dc-ob-select"
                        [value]="selectedProviderId()"
                        (change)="selectedProviderId.set(inputVal($event))"
                      >
                        @for (prov of keyableProviders(); track prov.id) {
                          <option [value]="prov.id">{{ prov.label }}</option>
                        }
                      </select>
                      <label class="dc-sr-only" for="dc-ob-api-key">
                        {{ i18n.t('onboarding.ai.apiKeyLabel') }}
                      </label>
                      <input
                        id="dc-ob-api-key"
                        type="password"
                        autocomplete="off"
                        class="dc-ob-input"
                        [placeholder]="i18n.t('onboarding.ai.apiKeyPlaceholder')"
                        [value]="apiKeyDraft()"
                        (input)="apiKeyDraft.set(inputVal($event))"
                      />
                      <button
                        type="button"
                        class="dc-ob-btn"
                        [disabled]="!apiKeyDraft().trim()"
                        (click)="onSaveApiKey()"
                      >
                        {{ i18n.t('onboarding.ai.saveKeyBtn') }}
                      </button>
                    </div>
                  </div>
                }
              </section>
            }

            @case (4) {
              <section class="dc-ob-panel">
                <h2 #stepHeading tabindex="-1" class="dc-ob-heading">
                  {{ i18n.t('onboarding.summary.heading') }}
                </h2>
                <p class="dc-ob-sub">{{ i18n.t('onboarding.summary.subtitle') }}</p>

                <dl class="dc-ob-summary-list">
                  <div class="dc-ob-summary-row">
                    <dt>{{ i18n.t('onboarding.summary.languageRow') }}</dt>
                    <dd>{{ i18n.activeLocale().toUpperCase() }}</dd>
                  </div>
                  <div class="dc-ob-summary-row">
                    <dt>{{ i18n.t('onboarding.summary.keymapRow') }}</dt>
                    <dd>{{ selectedKeymap() }}</dd>
                  </div>
                  <div class="dc-ob-summary-row">
                    <dt>{{ i18n.t('onboarding.summary.importRow') }}</dt>
                    <dd>
                      {{ lastAppliedImportSummary() ?? i18n.t('onboarding.summary.notImported') }}
                    </dd>
                  </div>
                </dl>
              </section>
            }
          }

          @if (syncService.lastError(); as errMsg) {
            <div class="dc-ob-error" role="alert">{{ errMsg }}</div>
          }
        </div>

        <footer class="dc-ob-footer">
          <button type="button" class="dc-ob-btn" (click)="requestClose()">
            {{ i18n.t('common.skip') }}
          </button>
          <div class="dc-ob-footer-nav">
            <button
              type="button"
              class="dc-ob-btn"
              data-testid="dc-ob-back-btn"
              [disabled]="step() === 0"
              (click)="prevStep()"
            >
              {{ i18n.t('common.back') }}
            </button>
            @if (step() < totalSteps - 1) {
              <button
                type="button"
                class="dc-ob-btn dc-ob-btn-primary"
                data-testid="dc-ob-next-btn"
                (click)="nextStep()"
              >
                {{ i18n.t('common.next') }}
              </button>
            } @else {
              <button
                type="button"
                class="dc-ob-btn dc-ob-btn-primary"
                data-testid="dc-ob-finish-btn"
                (click)="onFinish()"
              >
                {{ i18n.t('common.finish') }}
              </button>
            }
          </div>
        </footer>
      </div>
    </dialog>
  `,
})
export class OnboardingWizardComponent {
  readonly open = input<boolean>(false);
  readonly workspaceRoot = input<string | null>(null);
  readonly closed = output<void>();
  readonly completed = output<{ locale: string; keymapProfile: KeymapProfileId }>();
  readonly profileApplied = output<void>();

  readonly i18n = inject(I18nService);
  readonly syncService = inject(SyncOnboardingService);
  private readonly toast = inject(ToastService);

  private readonly dialogRef = viewChild<ElementRef<HTMLDialogElement>>('dialogEl');
  private readonly stepHeadingRef = viewChild<ElementRef<HTMLElement>>('stepHeading');

  readonly titleId = 'dc-onboarding-wizard-title';
  readonly totalSteps = TOTAL_STEPS;
  readonly stepLabelKeys = [
    'onboarding.step.language',
    'onboarding.step.import',
    'onboarding.step.keymap',
    'onboarding.step.ai',
    'onboarding.step.summary',
  ] as const;

  readonly step = signal<WizardStep>(0);
  readonly selectedLocale = signal<LocalePreference>(this.i18n.localePreference());
  readonly selectedEditor = signal<OnboardingSourceEditorDto>('vsCode');
  readonly customEditorDir = signal<string>('');
  readonly selectedCategories = signal<ReadonlySet<string>>(new Set());
  readonly selectedKeymapPreset = signal<OnboardingKeymapPreset>('dc-standard');
  readonly selectedKeymap = computed<KeymapProfileId>(() => {
    const preset = this.selectedKeymapPreset();
    return preset === 'dc-standard' ? 'webstorm-macos' : preset;
  });
  readonly selectedProviderId = signal<string>('');
  readonly apiKeyDraft = signal<string>('');
  readonly lastAppliedImportSummary = signal<string | null>(null);

  readonly detectedEditors = computed(
    () => this.syncService.onboardingState()?.detectedEditors ?? [],
  );
  readonly localModels = computed(() => this.syncService.onboardingState()?.localModels ?? []);
  readonly acpAgents = computed(() => this.syncService.onboardingState()?.detectedAcpAgents ?? []);
  readonly keyableProviders = computed(() =>
    (this.syncService.onboardingState()?.providerStatuses ?? []).filter((p) =>
      Boolean(p.apiKeyEnvVar),
    ),
  );

  constructor() {
    effect(() => {
      const dialog = this.dialogRef()?.nativeElement;
      if (!dialog) return;
      if (this.open()) {
        if (!dialog.open) {
          dialog.returnValue = '';
          if (typeof dialog.showModal === 'function') {
            dialog.showModal();
          } else {
            dialog.setAttribute('open', '');
          }
          void this.initializeWizard();
        }
      } else if (dialog.open) {
        dialog.close();
        dialog.returnValue = '';
      }
    });
  }

  private async initializeWizard(): Promise<void> {
    this.step.set(0);
    this.selectedLocale.set(this.i18n.localePreference());
    const state = await this.syncService.loadOnboardingState(this.workspaceRoot());
    const firstKeyable = state.providerStatuses.find((p) => Boolean(p.apiKeyEnvVar));
    if (firstKeyable && !this.selectedProviderId()) {
      this.selectedProviderId.set(firstKeyable.id);
    }
    const firstInstalled = state.detectedEditors.find((e) => e.installed);
    if (firstInstalled) {
      this.selectedEditor.set(firstInstalled.editor);
    }
  }

  inputVal(event: Event): string {
    return (event.target as HTMLInputElement | HTMLSelectElement).value;
  }

  async onSelectLocale(pref: LocalePreference): Promise<void> {
    this.selectedLocale.set(pref);
    await this.i18n.setLocale(pref);
  }

  selectEditor(editor: OnboardingSourceEditorDto): void {
    this.selectedEditor.set(editor);
    this.syncService.importPreview.set(null);
  }

  async onPreviewImport(): Promise<void> {
    const preview = await this.syncService.previewEditorImport(
      this.selectedEditor(),
      this.customEditorDir().trim() || null,
      this.workspaceRoot(),
    );
    this.selectedCategories.set(new Set(preview.willImport.map((item) => item.category)));
    if (preview.recommendedKeymapProfile === 'vscode') {
      this.selectedKeymapPreset.set('vscode');
    } else if (preview.recommendedKeymapProfile === 'webstorm-win-linux') {
      this.selectedKeymapPreset.set('webstorm-win-linux');
    }
  }

  toggleCategory(category: string, event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    this.selectedCategories.update((cur) => {
      const next = new Set(cur);
      if (checked) next.add(category);
      else next.delete(category);
      return next;
    });
  }

  async onApplyImport(): Promise<void> {
    const categories = [...this.selectedCategories()];
    if (categories.length === 0) return;
    const res = await this.syncService.applyEditorImport({
      editor: this.selectedEditor(),
      sourceDir: this.customEditorDir().trim() || null,
      workspaceRoot: this.workspaceRoot(),
      selectedCategories: categories,
    });
    const displayName = this.syncService.importPreview()?.displayName ?? this.selectedEditor();
    const summary = this.i18n.t('onboarding.import.appliedToast', {
      count: res.appliedCategories.length,
      editor: displayName,
    });
    this.lastAppliedImportSummary.set(summary);
    this.profileApplied.emit();
    this.toast.show(displayName, { detail: summary, severity: 'success' });
  }

  async onSaveApiKey(): Promise<void> {
    const providerId = this.selectedProviderId();
    const key = this.apiKeyDraft().trim();
    if (!providerId || !key) return;
    await this.syncService.saveProviderKey(providerId, key, this.workspaceRoot());
    this.apiKeyDraft.set('');
  }

  goToStep(idx: number): void {
    if (idx < 0 || idx >= TOTAL_STEPS) return;
    this.step.set(idx as WizardStep);
    queueMicrotask(() => this.stepHeadingRef()?.nativeElement.focus());
  }

  nextStep(): void {
    this.goToStep(this.step() + 1);
  }

  prevStep(): void {
    this.goToStep(this.step() - 1);
  }

  async onFinish(): Promise<void> {
    const effective = await this.syncService.completeOnboarding({
      locale: this.selectedLocale(),
      keymapProfile: this.selectedKeymap(),
    });
    this.completed.emit({ locale: effective, keymapProfile: this.selectedKeymap() });
    this.requestClose();
  }

  requestClose(): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog?.open) {
      dialog.close();
      dialog.returnValue = '';
    }
    this.closed.emit();
  }

  onNativeCancel(event: Event): void {
    event.preventDefault();
    this.requestClose();
  }

  onNativeClose(): void {
    const dialog = this.dialogRef()?.nativeElement;
    if (dialog) {
      dialog.returnValue = '';
    }
    if (this.open()) {
      this.closed.emit();
    }
  }
}
