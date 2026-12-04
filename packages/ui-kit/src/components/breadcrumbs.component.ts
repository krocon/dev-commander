import { Component, input, output } from '@angular/core';

export interface BreadcrumbSegment {
  readonly id: string;
  readonly label: string;
}

@Component({
  selector: 'dc-breadcrumbs',
  template: `
    <nav class="dc-breadcrumbs" aria-label="Breadcrumb">
      <ol class="dc-breadcrumbs-list">
        @for (segment of segments(); track segment.id; let idx = $index; let last = $last) {
          <li class="dc-breadcrumbs-item">
            @if (idx > 0) {
              <span class="dc-crumb-sep" aria-hidden="true">&gt;</span>
            }
            <button
              type="button"
              class="dc-crumb-btn"
              [attr.aria-current]="last ? 'page' : null"
              (click)="segmentSelected.emit(segment)"
            >
              {{ segment.label }}
            </button>
          </li>
        }
      </ol>
    </nav>
  `,
  styles: `
    .dc-breadcrumbs-list {
      list-style: none;
      margin: 0;
      padding: 0;
      display: flex;
      align-items: center;
      gap: 4px;
    }

    .dc-breadcrumbs-item {
      display: inline-flex;
      align-items: center;
      gap: 4px;
    }

    .dc-crumb-sep {
      color: var(--dc-text-muted);
      font-size: 10px;
    }

    .dc-crumb-btn {
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 2px 4px;
      border-radius: var(--dc-radius-sm);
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
  readonly segments = input.required<readonly BreadcrumbSegment[]>();
  readonly segmentSelected = output<BreadcrumbSegment>();
}
