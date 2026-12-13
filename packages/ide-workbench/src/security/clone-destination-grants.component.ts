import { Component, OnInit, inject, signal } from '@angular/core';
import { GIT_BACKEND_API } from '@dev-commander/git-browser/token';
import { DcIconComponent, I18nService } from '@dev-commander/ui-kit';

/**
 * Security Center list of folders released for `Clone Repository` (Prompt 034), each with
 * `Revoke`. A release only allows cloning into new or empty subfolders; it is not Workspace Trust.
 */
@Component({
  selector: 'dc-clone-destination-grants',
  imports: [DcIconComponent],
  template: `
    <section
      class="dc-cg"
      data-testid="clone-destination-grants"
      [attr.aria-labelledby]="headingId"
    >
      <h3 class="dc-cg-title" [id]="headingId">
        <dc-icon name="download" [size]="13" />
        <span>{{ i18n.t('clone.grants.title') }}</span>
      </h3>
      <p class="dc-cg-hint">{{ i18n.t('clone.grants.hint') }}</p>
      @if (folders().length === 0) {
        <p class="dc-cg-hint">{{ i18n.t('clone.grants.empty') }}</p>
      } @else {
        <ul class="dc-cg-list">
          @for (folder of folders(); track folder) {
            <li class="dc-cg-row">
              <span class="dc-cg-path">{{ folder }}</span>
              <button
                type="button"
                class="dc-cg-btn"
                [attr.aria-label]="i18n.t('clone.grants.revokeAria', { path: folder })"
                (click)="revoke(folder)"
              >
                {{ i18n.t('clone.grants.revoke') }}
              </button>
            </li>
          }
        </ul>
      }
    </section>
  `,
  styles: `
    .dc-cg {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 0;
    }
    .dc-cg-title {
      display: flex;
      align-items: center;
      gap: 6px;
      margin: 0;
      font-size: 12px;
      font-weight: 600;
      color: var(--dc-text);
    }
    .dc-cg-hint {
      margin: 0;
      font-size: 12px;
      color: var(--dc-text-muted);
    }
    .dc-cg-list {
      margin: 0;
      padding: 0;
      list-style: none;
    }
    .dc-cg-row {
      display: flex;
      align-items: center;
      gap: 8px;
      padding: 3px 0;
    }
    .dc-cg-path {
      flex: 1;
      min-width: 0;
      font-family: var(--dc-font-mono);
      font-size: 12px;
      overflow-wrap: anywhere;
    }
    .dc-cg-btn {
      padding: 2px 10px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-control);
      color: var(--dc-text);
      font: inherit;
      font-size: 12px;
      cursor: pointer;
    }
    .dc-cg-btn:hover {
      background: var(--dc-bg-control-hover);
    }
    .dc-cg-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }
  `,
})
export class CloneDestinationGrantsComponent implements OnInit {
  readonly i18n = inject(I18nService);
  private readonly git = inject(GIT_BACKEND_API, { optional: true });
  readonly folders = signal<readonly string[]>([]);
  readonly headingId = 'dc-clone-grants-title';

  ngOnInit(): void {
    void this.git
      ?.listCloneParents()
      .then((folders) => this.folders.set(folders))
      .catch(() => this.folders.set([]));
  }

  async revoke(folder: string): Promise<void> {
    if (!this.git) {
      return;
    }
    this.folders.set(await this.git.revokeCloneParent(folder));
  }
}
