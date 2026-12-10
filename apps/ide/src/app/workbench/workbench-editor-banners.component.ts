import { Component, inject } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-editor-banners',
  imports: [DcIconComponent],
  host: { style: 'display: contents' },
  template: `
    @if (wb.lspInstallOfferForActiveFile(); as missingLsp) {
      <div
        class="dc-editor-info-banner"
        role="status"
        data-testid="dc-lsp-install-offer-banner"
        [attr.data-lsp-server-id]="missingLsp.id"
      >
        <span class="dc-editor-info-banner-text">
          <dc-icon name="terminal" [size]="13" tone="accent" />
          <span>
            {{
              wb.i18n.t('banner.lspNotInstalled', {
                name: missingLsp.displayName,
                version: missingLsp.version,
              })
            }}
          </span>
        </span>
        <span class="dc-editor-info-banner-actions">
          <button
            type="button"
            class="dc-banner-btn dc-banner-btn-primary"
            [attr.data-testid]="'dc-banner-install-' + missingLsp.id"
            (click)="wb.openLspPopoverForInstall()"
          >
            {{ wb.i18n.t('banner.installServer', { id: missingLsp.id }) }}
          </button>
          <button
            type="button"
            class="dc-banner-btn"
            (click)="wb.dismissLspInstallOffer(missingLsp.id)"
          >
            {{ wb.i18n.t('common.dismiss') }}
          </button>
        </span>
      </div>
    }

    @if (wb.lspService.activeFileSuggestion(); as packHint) {
      <div
        class="dc-editor-info-banner"
        role="status"
        data-testid="dc-language-pack-suggestion-banner"
      >
        <span class="dc-editor-info-banner-text">
          <dc-icon name="puzzle" [size]="13" tone="accent" />
          <span>{{ packHint.message }}</span>
        </span>
        <span class="dc-editor-info-banner-actions">
          @if (packHint.disabledPackId; as disabledId) {
            <button
              type="button"
              class="dc-banner-btn dc-banner-btn-primary"
              (click)="wb.enableSuggestedLanguagePack(disabledId)"
            >
              {{
                wb.i18n.t('banner.enableLanguagePack', {
                  name: packHint.suggestedPackName ?? disabledId,
                })
              }}
            </button>
          } @else {
            <button
              type="button"
              class="dc-banner-btn dc-banner-btn-primary"
              (click)="wb.openLanguagePackSettings()"
            >
              {{ wb.i18n.t('banner.installLanguagePack') }}
            </button>
          }
          <button
            type="button"
            class="dc-banner-btn"
            (click)="wb.lspService.dismissLanguagePackSuggestion()"
          >
            {{ wb.i18n.t('common.dismiss') }}
          </button>
        </span>
      </div>
    }
  `,
  styles: `
    .dc-editor-info-banner {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 5px 12px;
      font-size: 11.5px;
      color: var(--dc-text);
      background: color-mix(in oklab, var(--dc-accent) 10%, var(--dc-bg-surface));
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }
    .dc-editor-info-banner-text {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }
    .dc-editor-info-banner-actions {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      flex-shrink: 0;
    }
    .dc-banner-btn {
      height: 22px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-elevated);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
    }
    .dc-banner-btn:hover {
      background: var(--dc-bg-hover);
    }
    .dc-banner-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }
    .dc-banner-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }
  `,
})
export class WorkbenchEditorBannersComponent {
  readonly wb = inject(IdeWorkbenchController);
}
