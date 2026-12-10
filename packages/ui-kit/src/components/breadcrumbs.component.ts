import { Component, inject, input, output } from '@angular/core';
import { DcIconComponent } from '../icons/icon.component';
import { DcFileIconComponent } from '../icons/file-icon.component';
import { I18nService } from '../i18n/i18n.service';

export interface BreadcrumbSegment {
  readonly id: string;
  readonly label: string;
  readonly isFile?: boolean;
  readonly isDir?: boolean;
  readonly path?: string;
}

@Component({
  selector: 'dc-breadcrumbs',
  imports: [DcIconComponent, DcFileIconComponent],
  template: `
    <nav class="dc-breadcrumbs" [attr.aria-label]="i18n.t('breadcrumbs.ariaLabel')">
      <ol class="dc-breadcrumbs-list">
        @for (segment of segments(); track segment.id; let idx = $index; let last = $last) {
          <li class="dc-breadcrumbs-item">
            @if (idx > 0) {
              <span class="dc-crumb-sep" aria-hidden="true">
                <dc-icon name="chevron-right" [size]="11" tone="muted" />
              </span>
            }
            <button
              type="button"
              class="dc-crumb-btn"
              [attr.aria-current]="last ? 'page' : null"
              (click)="segmentSelected.emit(segment)"
            >
              @if (last || segment.isFile) {
                <dc-file-icon
                  [path]="segment.path ?? segment.label"
                  [isDir]="!!segment.isDir"
                  [size]="13"
                />
              } @else if (segment.isDir) {
                <dc-icon name="folder" [size]="12" tone="muted" />
              }
              <span>{{ segment.label }}</span>
            </button>
          </li>
        }
      </ol>
    </nav>
  `,
  styles: `
    :host {
      display: block;
      min-width: 0;
      overflow: hidden;
    }

    .dc-breadcrumbs {
      min-width: 0;
      overflow: hidden;
    }

    .dc-breadcrumbs-list {
      list-style: none;
      margin: 0;
      padding: 0;
      display: flex;
      align-items: center;
      gap: 4px;
      white-space: nowrap;
      overflow: hidden;
    }

    .dc-breadcrumbs-item {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      flex-shrink: 0;
    }

    .dc-crumb-sep {
      color: var(--dc-text-muted);
      font-size: 10px;
    }

    .dc-crumb-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 2px 4px;
      border-radius: var(--dc-radius-sm);
      white-space: nowrap;
      cursor: pointer;
    }

    .dc-crumb-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-crumb-btn[aria-current='page'] {
      color: var(--dc-text);
      font-weight: 600;
    }
  `,
})
export class BreadcrumbsComponent {
  readonly i18n = inject(I18nService);
  readonly segments = input.required<readonly BreadcrumbSegment[]>();
  readonly segmentSelected = output<BreadcrumbSegment>();
}
