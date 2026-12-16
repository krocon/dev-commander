import { Component, ElementRef, inject, input, output, signal, viewChild } from '@angular/core';
import { DcIconComponent } from '../icons/icon.component';
import { DcFileIconComponent } from '../icons/file-icon.component';
import { I18nService } from '../i18n/i18n.service';
import { BreadcrumbPickerPopupComponent } from './breadcrumb-picker-popup.component';

export interface BreadcrumbSegment {
  readonly id: string;
  readonly label: string;
  readonly isFile?: boolean;
  readonly isDir?: boolean;
  readonly isProjectRoot?: boolean;
  readonly path?: string;
}

export interface BreadcrumbPickerEntry {
  readonly id: string;
  readonly label: string;
  readonly path: string;
  readonly isDir: boolean;
  readonly isHidden?: boolean;
  readonly isIgnored?: boolean;
}

export type BreadcrumbEntriesLoader = (
  dirPath: string,
) => Promise<readonly BreadcrumbPickerEntry[]> | readonly BreadcrumbPickerEntry[];

let nextBreadcrumbId = 1;

@Component({
  selector: 'dc-breadcrumbs',
  imports: [DcIconComponent, DcFileIconComponent, BreadcrumbPickerPopupComponent],
  template: `
    <nav #navEl class="dc-breadcrumbs" [attr.aria-label]="i18n.t('breadcrumbs.ariaLabel')">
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
              [class.open]="openIdx() === idx"
              [attr.data-crumb-index]="idx"
              [attr.aria-current]="last ? 'page' : null"
              [attr.aria-haspopup]="loadEntries() ? 'menu' : null"
              [attr.aria-expanded]="loadEntries() ? openIdx() === idx : null"
              [attr.aria-controls]="openIdx() === idx ? pickerId : null"
              [title]="segment.path ?? segment.label"
              (click)="onClick(segment, idx, $event)"
              (keydown)="onKey($event, idx)"
            >
              @if (segment.isFile || (last && !segment.isDir)) {
                <dc-file-icon [path]="segment.path ?? segment.label" [isDir]="false" [size]="13" />
              } @else if (segment.isProjectRoot) {
                <dc-icon name="folder" [size]="12" tone="muted" />
              }
              <span>{{ segment.label }}</span>
            </button>
          </li>
        }
      </ol>

      @if (openIdx() !== null && loadEntries(); as loader) {
        @defer (on immediate) {
          <dc-breadcrumb-picker-popup
            [pickerId]="pickerId"
            [segments]="segments()"
            [segmentIndex]="openIdx()!"
            [navEl]="navEl"
            [placement]="placement()"
            [focusOnOpen]="focusList()"
            [loadEntries]="loader"
            (entryActivated)="close(false); entryActivated.emit($event)"
            (segmentChanged)="openAt($event.index, $event.focus)"
            (closed)="close($event)"
            (fallbackSelect)="close(false); segmentSelected.emit($event)"
          />
        }
      }
    </nav>
  `,
  styles: `
    :host,
    .dc-breadcrumbs {
      display: block;
      min-width: 0;
      overflow: hidden;
    }
    .dc-breadcrumbs-list {
      list-style: none;
      margin: 0;
      padding: 0;
      display: flex;
      align-items: center;
      gap: 2px;
      white-space: nowrap;
      overflow: hidden;
    }
    .dc-breadcrumbs-item,
    .dc-crumb-sep {
      display: inline-flex;
      align-items: center;
      gap: 2px;
      flex-shrink: 0;
    }
    .dc-crumb-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      padding: 2px 5px;
      border-radius: var(--dc-radius-sm);
      white-space: nowrap;
      cursor: pointer;
    }
    .dc-crumb-btn:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }
    .dc-crumb-btn.open {
      background: var(--dc-bg-control);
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
  readonly segments = input<readonly BreadcrumbSegment[]>([]);
  readonly loadEntries = input<BreadcrumbEntriesLoader | null>(null);
  readonly placement = input<'above' | 'below'>('above');
  readonly segmentSelected = output<BreadcrumbSegment>();
  readonly entryActivated = output<BreadcrumbPickerEntry>();

  private readonly navRef = viewChild<ElementRef<HTMLElement>>('navEl');
  readonly pickerId = `dc-crumb-picker-${nextBreadcrumbId++}`;
  readonly openIdx = signal<number | null>(null);
  readonly focusList = signal(false);

  onClick(segment: BreadcrumbSegment, idx: number, event: MouseEvent): void {
    if (!this.loadEntries()) {
      this.segmentSelected.emit(segment);
      return;
    }
    if (this.openIdx() === idx) this.close(false);
    else this.openAt(idx, event.detail === 0);
  }

  onKey(event: KeyboardEvent, idx: number): void {
    if (!this.loadEntries()) return;
    if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
      event.preventDefault();
      this.openAt(idx, true);
    } else if (this.openIdx() !== null && event.key === 'Escape') {
      event.preventDefault();
      this.close(true);
    }
  }

  openAt(idx: number, focus: boolean): void {
    this.focusList.set(focus);
    this.openIdx.set(idx);
  }

  close(restoreFocus: boolean): void {
    const prev = this.openIdx();
    this.openIdx.set(null);
    if (restoreFocus && prev !== null) {
      this.navRef()
        ?.nativeElement.querySelector<HTMLButtonElement>(`[data-crumb-index="${prev}"]`)
        ?.focus();
    }
  }
}
