import { Component, computed, inject, input, OnInit, output, signal } from '@angular/core';
import { DcIconComponent, I18nService, ToastService } from '@dev-commander/ui-kit';
import {
  SettingsSyncConfigDto,
  SyncBackendModeDto,
  SyncConflictPayloadDto,
  SyncConflictResolutionDto,
  SyncImportPreviewDto,
} from '../../sync-onboarding/sync-onboarding.models';
import { SyncOnboardingService } from '../../sync-onboarding/sync-onboarding.service';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

@Component({
  selector: 'dc-settings-sync-page',
  imports: [DcIconComponent],
  template: `
    <div class="dc-page dc-sync-page">
      <div class="dc-section">
        <h2 class="dc-section-title">{{ i18n.t('settingsSync.heading') }}</h2>
        <p class="dc-sync-intro">{{ i18n.t('settingsSync.intro') }}</p>
        <div class="dc-secret-badge" role="note" data-testid="dc-sync-secret-badge">
          <dc-icon name="shield" [size]="14" tone="success" />
          <span>{{ i18n.t('settingsSync.secretBadge') }}</span>
        </div>
      </div>

      <fieldset class="dc-section dc-sync-fieldset">
        <legend class="dc-section-title">{{ i18n.t('settingsSync.modeLegend') }}</legend>
        <div class="dc-radio-list">
          <label class="dc-checkbox-label">
            <input
              type="radio"
              name="dc-sync-mode"
              value="disabled"
              [checked]="mode() === 'disabled'"
              (change)="mode.set('disabled')"
            />
            <span>{{ i18n.t('settingsSync.mode.disabled') }}</span>
          </label>
          <label class="dc-checkbox-label">
            <input
              type="radio"
              name="dc-sync-mode"
              value="folder"
              [checked]="mode() === 'folder'"
              (change)="mode.set('folder')"
            />
            <span>{{ i18n.t('settingsSync.mode.folder') }}</span>
          </label>
          <label class="dc-checkbox-label">
            <input
              type="radio"
              name="dc-sync-mode"
              value="git"
              [checked]="mode() === 'git'"
              (change)="mode.set('git')"
            />
            <span>{{ i18n.t('settingsSync.mode.git') }}</span>
          </label>
        </div>

        @if (mode() === 'folder') {
          <div class="dc-row-inline">
            <label class="dc-label" for="dc-sync-folder-path">
              {{ i18n.t('settingsSync.folderPathLabel') }}
            </label>
            <input
              id="dc-sync-folder-path"
              type="text"
              class="dc-input dc-input-grow"
              data-testid="dc-sync-folder-input"
              [placeholder]="i18n.t('settingsSync.folderPathPlaceholder')"
              [value]="folderPath()"
              (input)="folderPath.set(inputVal($event))"
            />
            <button type="button" class="dc-btn-subtle" (click)="pickFolderRequested.emit()">
              {{ i18n.t('common.browse') }}
            </button>
          </div>
        }

        @if (mode() === 'git') {
          <div class="dc-row-inline">
            <label class="dc-label" for="dc-sync-git-url">
              {{ i18n.t('settingsSync.gitUrlLabel') }}
            </label>
            <input
              id="dc-sync-git-url"
              type="url"
              class="dc-input dc-input-grow"
              data-testid="dc-sync-git-url-input"
              [placeholder]="i18n.t('settingsSync.gitUrlPlaceholder')"
              [value]="gitRepoUrl()"
              (input)="gitRepoUrl.set(inputVal($event))"
            />
          </div>
          <div class="dc-row-inline">
            <label class="dc-label" for="dc-sync-git-branch">
              {{ i18n.t('settingsSync.gitBranchLabel') }}
            </label>
            <input
              id="dc-sync-git-branch"
              type="text"
              class="dc-input dc-select-sm"
              [value]="gitBranch()"
              (input)="gitBranch.set(inputVal($event))"
            />
          </div>
        }

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-sync-device-label">
            {{ i18n.t('settingsSync.deviceLabel') }}
          </label>
          <input
            id="dc-sync-device-label"
            type="text"
            class="dc-input dc-input-grow"
            [placeholder]="i18n.t('settingsSync.deviceLabelPlaceholder')"
            [value]="deviceLabel()"
            (input)="deviceLabel.set(inputVal($event))"
          />
        </div>

        <div class="dc-row-inline">
          <button
            type="button"
            class="dc-btn-subtle"
            data-testid="dc-sync-save-btn"
            [disabled]="syncService.syncBusy()"
            (click)="onSaveConfig()"
          >
            {{ i18n.t('settingsSync.saveConfig') }}
          </button>
          <button
            type="button"
            class="dc-btn-primary"
            data-testid="dc-sync-now-btn"
            [disabled]="syncService.syncBusy() || mode() === 'disabled'"
            (click)="onSyncNow()"
          >
            {{
              syncService.syncBusy()
                ? i18n.t('settingsSync.syncing')
                : i18n.t('settingsSync.syncNow')
            }}
          </button>
          <span class="dc-sync-meta">{{ lastSyncLabel() }}</span>
        </div>

        @if (syncService.lastSyncOutcome(); as outcome) {
          <div class="dc-sync-status" role="status" data-testid="dc-sync-status">
            <span>{{ i18n.t(outcome.messageKey) }}</span>
          </div>
        }

        @if (syncService.lastError(); as errMsg) {
          <div class="dc-sync-error" role="alert" data-testid="dc-sync-error">
            <span>{{ errMsg }}</span>
          </div>
        }
      </fieldset>

      @if (syncService.activeConflict(); as conflict) {
        <div class="dc-section dc-conflict-card" role="region" data-testid="dc-sync-conflict-card">
          <h3 class="dc-conflict-title">
            <dc-icon name="warning" [size]="15" tone="warning" />
            <span>{{ i18n.t('settingsSync.conflictTitle') }}</span>
          </h3>
          <p class="dc-sync-intro">{{ i18n.t('settingsSync.conflictSummary') }}</p>
          <div class="dc-row-inline">
            <button
              type="button"
              class="dc-btn-primary"
              data-testid="dc-sync-open-diff-btn"
              (click)="openConflictDiffRequested.emit(conflict)"
            >
              {{ i18n.t('settingsSync.openDiffBtn') }}
            </button>
            <button
              type="button"
              class="dc-btn-subtle"
              data-testid="dc-sync-resolve-local-btn"
              (click)="onResolveConflict('useLocal')"
            >
              {{ i18n.t('settingsSync.resolveLocalBtn') }}
            </button>
            <button
              type="button"
              class="dc-btn-subtle"
              data-testid="dc-sync-resolve-remote-btn"
              (click)="onResolveConflict('useRemote')"
            >
              {{ i18n.t('settingsSync.resolveRemoteBtn') }}
            </button>
          </div>
        </div>
      }

      <div class="dc-section">
        <h2 class="dc-section-title">{{ i18n.t('settingsSync.portableHeading') }}</h2>
        <div class="dc-row-inline">
          <button
            type="button"
            class="dc-btn-subtle"
            data-testid="dc-sync-export-json-btn"
            (click)="onExportJson()"
          >
            {{ i18n.t('settingsSync.exportJsonBtn') }}
          </button>
          <button
            type="button"
            class="dc-btn-subtle"
            data-testid="dc-sync-export-file-btn"
            (click)="exportFileRequested.emit(deviceLabel() || null)"
          >
            {{ i18n.t('settingsSync.exportFileBtn') }}
          </button>
          <button
            type="button"
            class="dc-btn-subtle"
            data-testid="dc-sync-import-file-btn"
            (click)="importFileRequested.emit()"
          >
            {{ i18n.t('settingsSync.importFileBtn') }}
          </button>
        </div>

        @if (syncService.lastExportResult(); as exported) {
          <div class="dc-secret-audit" role="status" data-testid="dc-sync-secret-audit">
            <dc-icon name="check-circle" [size]="13" tone="success" />
            <span>
              {{
                i18n.t('settingsSync.secretAudit', {
                  count: exported.secretAudit.strippedCount,
                })
              }}
            </span>
          </div>
        }

        <label class="dc-sr-only" for="dc-sync-profile-json">
          {{ i18n.t('settingsSync.portableHeading') }}
        </label>
        <textarea
          id="dc-sync-profile-json"
          class="dc-sync-textarea"
          rows="7"
          data-testid="dc-sync-profile-textarea"
          [placeholder]="i18n.t('settingsSync.importJsonPlaceholder')"
          [value]="profileJsonText()"
          (input)="onProfileJsonInput($event)"
        ></textarea>

        @if (pendingImportPreview(); as preview) {
          <div class="dc-sync-status" role="region" data-testid="dc-sync-import-preview-card">
            <strong>
              {{ i18n.t('settingsSync.previewHeading', { device: preview.deviceLabel }) }}
            </strong>
            <div class="dc-sync-intro">
              {{
                i18n.t('settingsSync.previewDetails', {
                  sections: preview.changedSections.join(', ') || '-',
                  snippets: preview.snippetCount,
                  providers: preview.aiProviderCount,
                  keymaps: preview.keymapOverrideCount,
                })
              }}
            </div>
            <div class="dc-sync-intro">
              {{
                i18n.t('settingsSync.secretAudit', {
                  count: preview.secretAudit.strippedCount,
                })
              }}
            </div>
          </div>
        }

        <div class="dc-row-inline">
          <button
            type="button"
            class="dc-btn-subtle"
            data-testid="dc-sync-preview-json-btn"
            [disabled]="!profileJsonText().trim()"
            (click)="onPreviewJson()"
          >
            {{ i18n.t('settingsSync.previewJsonBtn') }}
          </button>
          <button
            type="button"
            class="dc-btn-primary"
            data-testid="dc-sync-import-json-btn"
            [disabled]="!profileJsonText().trim()"
            (click)="onImportJson()"
          >
            {{
              pendingImportPreview()
                ? i18n.t('settingsSync.confirmImportBtn')
                : i18n.t('settingsSync.importJsonBtn')
            }}
          </button>
        </div>
      </div>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-sync-intro {
        margin: 0;
        color: var(--dc-text-muted);
        font-size: 12px;
        line-height: 1.45;
      }

      .dc-sync-fieldset {
        margin: 0;
        padding: 0 0 12px;
        border: none;
        border-bottom: 1px solid var(--dc-border-subtle);
      }

      .dc-radio-list {
        display: flex;
        flex-direction: column;
        gap: 6px;
        margin-top: 6px;
      }

      .dc-secret-badge,
      .dc-secret-audit {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        padding: 6px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface-alt);
        color: var(--dc-text);
        font-size: 12px;
      }

      .dc-sync-meta {
        font-size: 11px;
        color: var(--dc-text-muted);
      }

      .dc-sync-status {
        padding: 6px 10px;
        border-radius: var(--dc-radius-sm);
        background: var(--dc-bg-selected);
        color: var(--dc-text);
        font-size: 12px;
      }

      .dc-sync-error {
        padding: 6px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-danger);
        background: var(--dc-bg-surface-alt);
        color: var(--dc-danger);
        font-size: 12px;
      }

      .dc-conflict-card {
        padding: 10px 12px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-warning);
        background: var(--dc-bg-surface-alt);
      }

      .dc-conflict-title {
        display: flex;
        align-items: center;
        gap: 6px;
        margin: 0;
        font-size: 13px;
        color: var(--dc-warning);
      }

      .dc-sync-textarea {
        width: 100%;
        box-sizing: border-box;
        padding: 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        font-family: var(--dc-font-mono);
        font-size: 11px;
        resize: vertical;
      }
    `,
  ],
})
export class SettingsSyncPageComponent implements OnInit {
  readonly workspaceRoot = input<string | null>(null);

  readonly pickFolderRequested = output<void>();
  readonly exportFileRequested = output<string | null>();
  readonly importFileRequested = output<void>();
  readonly openConflictDiffRequested = output<SyncConflictPayloadDto>();
  readonly profileApplied = output<void>();

  readonly syncService = inject(SyncOnboardingService);
  readonly i18n = inject(I18nService);
  private readonly toast = inject(ToastService);

  readonly mode = signal<SyncBackendModeDto>('disabled');
  readonly folderPath = signal<string>('');
  readonly gitRepoUrl = signal<string>('');
  readonly gitBranch = signal<string>('main');
  readonly deviceLabel = signal<string>('');
  readonly profileJsonText = signal<string>('');
  readonly pendingImportPreview = signal<SyncImportPreviewDto | null>(null);

  readonly lastSyncLabel = computed(() => {
    const ts = this.syncService.syncConfig().lastSyncAtMs;
    if (!ts) {
      return this.i18n.t('settingsSync.neverSynced');
    }
    return this.i18n.t('settingsSync.lastSync', { time: this.i18n.formatDate(ts) });
  });

  async ngOnInit(): Promise<void> {
    try {
      const cfg = await this.syncService.loadSyncConfig();
      this.applyConfigToForm(cfg);
    } catch {
      // Error surfaced via syncService.lastError()
    }
  }

  setFolderPathFromPicker(path: string): void {
    this.folderPath.set(path);
  }

  inputVal(event: Event): string {
    return (event.target as HTMLInputElement | HTMLTextAreaElement).value;
  }

  onProfileJsonInput(event: Event): void {
    this.profileJsonText.set(this.inputVal(event));
    this.pendingImportPreview.set(null);
  }

  private buildConfig(): SettingsSyncConfigDto {
    const cur = this.syncService.syncConfig();
    return {
      mode: this.mode(),
      folderPath: this.folderPath().trim() || null,
      gitRepoUrl: this.gitRepoUrl().trim() || null,
      gitBranch: this.gitBranch().trim() || 'main',
      deviceLabel: this.deviceLabel().trim() || null,
      lastSyncAtMs: cur.lastSyncAtMs ?? null,
      lastSyncHash: cur.lastSyncHash ?? null,
    };
  }

  private applyConfigToForm(cfg: SettingsSyncConfigDto): void {
    this.mode.set(cfg.mode);
    this.folderPath.set(cfg.folderPath ?? '');
    this.gitRepoUrl.set(cfg.gitRepoUrl ?? '');
    this.gitBranch.set(cfg.gitBranch || 'main');
    this.deviceLabel.set(cfg.deviceLabel ?? '');
  }

  async onSaveConfig(): Promise<void> {
    const saved = await this.syncService.saveSyncConfig(this.buildConfig(), this.workspaceRoot());
    this.applyConfigToForm(saved);
    this.toast.show(this.i18n.t('settings.tree.settings-sync'), {
      detail: this.i18n.t('common.save'),
      severity: 'success',
    });
  }

  async onSyncNow(): Promise<void> {
    await this.syncService.saveSyncConfig(this.buildConfig(), this.workspaceRoot());
    const outcome = await this.syncService.runSync(this.workspaceRoot());
    this.applyConfigToForm(outcome.config);
    if (outcome.status === 'conflict') {
      this.toast.show(this.i18n.t('settingsSync.conflictTitle'), {
        detail: this.i18n.t(outcome.messageKey),
        severity: 'warning',
      });
    } else {
      this.toast.show(this.i18n.t('settings.tree.settings-sync'), {
        detail: this.i18n.t(outcome.messageKey),
        severity: 'success',
      });
      if (outcome.status === 'pulled') {
        this.profileApplied.emit();
      }
    }
  }

  async onResolveConflict(resolution: SyncConflictResolutionDto): Promise<void> {
    const outcome = await this.syncService.resolveConflict(resolution, null, this.workspaceRoot());
    this.applyConfigToForm(outcome.config);
    if (resolution === 'useRemote' || resolution === 'useMerged') {
      this.profileApplied.emit();
    }
    this.toast.show(this.i18n.t('settings.tree.settings-sync'), {
      detail: this.i18n.t(outcome.messageKey),
      severity: 'success',
    });
  }

  async onExportJson(): Promise<void> {
    const res = await this.syncService.exportProfileJson(this.deviceLabel().trim() || null);
    this.profileJsonText.set(res.json);
    this.pendingImportPreview.set(null);
  }

  async onPreviewJson(): Promise<void> {
    const raw = this.profileJsonText().trim();
    if (!raw) return;
    const preview = await this.syncService.previewImportJson(raw);
    this.pendingImportPreview.set(preview);
  }

  async onImportJson(): Promise<void> {
    const raw = this.profileJsonText().trim();
    if (!raw) return;
    if (!this.pendingImportPreview()) {
      const preview = await this.syncService.previewImportJson(raw);
      this.pendingImportPreview.set(preview);
      return;
    }
    const res = await this.syncService.importProfileJson(raw, this.workspaceRoot());
    this.pendingImportPreview.set(null);
    this.profileApplied.emit();
    this.toast.show(this.i18n.t('settings.tree.settings-sync'), {
      detail: this.i18n.t('settingsSync.secretAudit', { count: res.secretAudit.strippedCount }),
      severity: 'success',
    });
  }
}
