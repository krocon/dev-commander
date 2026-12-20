import {
  Component,
  ElementRef,
  afterRenderEffect,
  effect,
  inject,
  input,
  output,
  signal,
  untracked,
  viewChild,
  computed,
} from '@angular/core';
import { DcIconComponent } from '../icons/icon.component';
import { DcFileIconComponent } from '../icons/file-icon.component';
import { I18nService } from '../i18n/i18n.service';
import { onGlobalPointerDown } from '../runtime/global-pointer-down';
import type {
  BreadcrumbEntriesLoader,
  BreadcrumbPickerEntry,
  BreadcrumbSegment,
} from './breadcrumbs.component';

interface DrillFrame {
  readonly dirPath: string;
  readonly label: string;
  readonly highlightPath: string | null;
}

function normalizePathKey(rawPath: string | null | undefined): string {
  if (!rawPath) {
    return '';
  }
  const clean = rawPath.replace(/\\/g, '/').replace(/\/+$/, '');
  return /^[A-Za-z]:\//.test(clean) ? clean.toLowerCase() : clean;
}

function parentDirOf(rawPath: string | undefined): string | null {
  if (!rawPath) {
    return null;
  }
  const clean = rawPath.replace(/\\/g, '/').replace(/\/+$/, '');
  if (!clean || clean === '/' || /^[A-Za-z]:$/.test(clean)) {
    return null;
  }
  const idx = clean.lastIndexOf('/');
  if (idx < 0) {
    return null;
  }
  if (idx === 0) {
    return '/';
  }
  const parent = clean.slice(0, idx);
  return /^[A-Za-z]:$/.test(parent) ? `${parent}/` : parent;
}

function detectNativePopoverSupport(): boolean {
  return typeof HTMLElement !== 'undefined' && 'showPopover' in HTMLElement.prototype;
}

function detectAnchorPositioningSupport(): boolean {
  if (!detectNativePopoverSupport() || typeof CSS === 'undefined') {
    return false;
  }
  return (
    typeof CSS.supports === 'function' &&
    CSS.supports('position-area', 'block-start') &&
    CSS.supports('anchor-name', '--dc-crumb-test')
  );
}

@Component({
  selector: 'dc-breadcrumb-picker-popup',
  imports: [DcIconComponent, DcFileIconComponent],
  host: {
    '(document:keydown)': 'onDocumentKeydown($event)',
    '(window:resize)': 'onWindowResize()',
  },
  template: `
    <div
      #pickerEl
      [id]="pickerId()"
      class="dc-crumb-picker"
      [class.dc-crumb-picker-anchored]="usesAnchorPositioning"
      [class.dc-crumb-picker-fixed]="!usesAnchorPositioning"
      [class.dc-crumb-picker-below]="placement() === 'below'"
      [attr.popover]="usesNativePopover ? 'manual' : null"
      [style.position-anchor]="usesAnchorPositioning ? anchorName() : null"
      [style.--dc-picker-left.px]="fallbackLeftPx()"
      [style.--dc-picker-bottom]="fallbackBottomPx() !== null ? fallbackBottomPx() + 'px' : 'auto'"
      [style.--dc-picker-top]="fallbackTopPx() !== null ? fallbackTopPx() + 'px' : 'auto'"
      [style.--dc-picker-max-h.px]="fallbackMaxHeightPx()"
      (keydown)="onPickerKeydown($event)"
    >
      @if (drillStack().length > 0 || filterQuery().length > 0) {
        <div class="dc-crumb-picker-header">
          @if (drillStack().length > 0) {
            <button
              type="button"
              class="dc-crumb-picker-back"
              [attr.aria-label]="i18n.t('breadcrumbs.backAria')"
              (click)="popDrillLevel()"
            >
              <dc-icon name="arrow-left" [size]="12" />
              <span class="dc-crumb-picker-trail">{{ currentDirLabel() }}</span>
            </button>
          }
          @if (filterQuery().length > 0) {
            <div class="dc-crumb-picker-filter-chip">
              <dc-icon name="search" [size]="11" tone="muted" />
              <span class="dc-crumb-picker-filter-text">{{ filterQuery() }}</span>
              <button
                type="button"
                class="dc-crumb-picker-filter-clear"
                [attr.aria-label]="i18n.t('breadcrumbs.clearFilterAria')"
                (click)="clearFilter()"
              >
                <dc-icon name="close" [size]="10" />
              </button>
            </div>
          }
        </div>
      }

      <div
        #listEl
        class="dc-crumb-picker-list"
        role="menu"
        tabindex="-1"
        [attr.aria-label]="i18n.t('breadcrumbs.pickerAria', { name: currentDirLabel() })"
      >
        @if (loading()) {
          <div class="dc-crumb-picker-empty">{{ i18n.t('breadcrumbs.loading') }}</div>
        } @else if (filteredEntries().length === 0) {
          <div class="dc-crumb-picker-empty">
            @if (filterQuery().length > 0) {
              {{ i18n.t('breadcrumbs.noMatches', { query: filterQuery() }) }}
            } @else {
              {{ i18n.t('breadcrumbs.emptyFolder') }}
            }
          </div>
        } @else {
          @for (entry of filteredEntries(); track entry.id; let itemIdx = $index) {
            <button
              type="button"
              role="menuitem"
              class="dc-crumb-picker-item"
              [class.active]="activeIndex() === itemIdx"
              [class.is-muted]="entry.isHidden || entry.isIgnored"
              [attr.data-picker-index]="itemIdx"
              [attr.tabindex]="activeIndex() === itemIdx ? 0 : -1"
              [title]="entry.label"
              (mouseenter)="activeIndex.set(itemIdx)"
              (click)="activateEntry(entry)"
            >
              <dc-file-icon [path]="entry.path" [isDir]="entry.isDir" [size]="15" />
              <span class="dc-crumb-entry-label">{{ entry.label }}</span>
              @if (entry.isDir) {
                <span class="dc-crumb-entry-chevron" aria-hidden="true">
                  <dc-icon name="chevron-right" [size]="11" tone="muted" />
                </span>
              }
            </button>
          }
        }
      </div>
    </div>
  `,
  styles: `
    .dc-crumb-picker {
      padding: 0;
      min-width: 240px;
      max-width: min(520px, calc(100vw / var(--dc-ui-zoom, 1) - 16px));
      display: flex;
      flex-direction: column;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      box-shadow: var(--dc-shadow-popover);
      overflow: hidden;
      font-family: var(--dc-font-ui);
    }

    .dc-crumb-picker.dc-crumb-picker-fixed {
      position: fixed;
      inset: auto;
      margin: 0;
      z-index: 1400;
      left: var(--dc-picker-left, 8px);
      bottom: var(--dc-picker-bottom, auto);
      top: var(--dc-picker-top, auto);
      max-height: var(--dc-picker-max-h, 420px);
    }

    @supports (position-area: block-start) {
      .dc-crumb-picker.dc-crumb-picker-anchored {
        inset: auto;
        margin: 0;
        margin-block-end: 4px;
        position-area: block-start span-inline-end;
        position-try-fallbacks:
          flip-inline,
          flip-block,
          flip-block flip-inline;
        max-height: min(440px, 60dvh);
      }

      .dc-crumb-picker.dc-crumb-picker-anchored.dc-crumb-picker-below {
        margin-block-end: 0;
        margin-block-start: 4px;
        position-area: block-end span-inline-end;
        position-try-fallbacks:
          flip-block,
          flip-inline,
          flip-block flip-inline;
      }
    }

    .dc-crumb-picker-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      padding: 4px 6px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      flex-shrink: 0;
    }

    .dc-crumb-picker-back {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-size: 11.5px;
      font-weight: 600;
      padding: 2px 6px;
      border-radius: var(--dc-radius-sm);
      cursor: pointer;
      min-width: 0;
    }

    .dc-crumb-picker-back:hover {
      background: var(--dc-bg-hover);
    }

    .dc-crumb-picker-trail {
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-crumb-picker-filter-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 2px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-control);
      color: var(--dc-text);
      font-size: 11px;
      margin-inline-start: auto;
    }

    .dc-crumb-picker-filter-text {
      max-width: 140px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-crumb-picker-filter-clear {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border: none;
      background: transparent;
      color: var(--dc-text-muted);
      padding: 1px;
      border-radius: 3px;
      cursor: pointer;
    }

    .dc-crumb-picker-filter-clear:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-crumb-picker-list {
      display: flex;
      flex-direction: column;
      gap: 1px;
      padding: 4px;
      overflow-y: auto;
      overflow-x: hidden;
      min-height: 0;
      outline: none;
    }

    .dc-crumb-picker-item {
      display: flex;
      align-items: center;
      gap: 7px;
      width: 100%;
      border: none;
      background: transparent;
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 12.5px;
      line-height: 1.4;
      padding: 4px 10px;
      border-radius: var(--dc-radius-sm);
      text-align: left;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-crumb-picker-item.is-muted {
      color: var(--dc-text-muted);
    }

    .dc-crumb-picker-item:hover,
    .dc-crumb-picker-item.active {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
    }

    .dc-crumb-picker-item:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-crumb-entry-label {
      flex: 1 1 auto;
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .dc-crumb-entry-chevron {
      display: inline-flex;
      align-items: center;
      margin-inline-start: auto;
      flex-shrink: 0;
    }

    .dc-crumb-picker-empty {
      padding: 10px 12px;
      font-size: 12px;
      color: var(--dc-text-muted);
      text-align: center;
    }
  `,
})
export class BreadcrumbPickerPopupComponent {
  readonly i18n = inject(I18nService);
  private readonly hostRef = inject(ElementRef<HTMLElement>);

  readonly pickerId = input.required<string>();
  readonly segments = input.required<readonly BreadcrumbSegment[]>();
  readonly segmentIndex = input.required<number>();
  readonly navEl = input<HTMLElement | null>(null);
  readonly placement = input<'above' | 'below'>('above');
  readonly focusOnOpen = input<boolean>(false);
  readonly loadEntries = input.required<BreadcrumbEntriesLoader>();

  readonly entryActivated = output<BreadcrumbPickerEntry>();
  readonly segmentChanged = output<{ readonly index: number; readonly focus: boolean }>();
  readonly closed = output<boolean>();
  readonly fallbackSelect = output<BreadcrumbSegment>();

  private readonly pickerRef = viewChild<ElementRef<HTMLElement>>('pickerEl');
  private readonly listRef = viewChild<ElementRef<HTMLElement>>('listEl');

  readonly usesNativePopover = detectNativePopoverSupport();
  readonly usesAnchorPositioning = detectAnchorPositioningSupport();
  readonly anchorName = computed(() => `--${this.pickerId()}-${this.segmentIndex()}`);

  readonly entries = signal<readonly BreadcrumbPickerEntry[]>([]);
  readonly loading = signal(false);
  readonly activeIndex = signal(0);
  readonly filterQuery = signal('');
  readonly drillStack = signal<readonly DrillFrame[]>([]);
  readonly currentDirPath = signal('');
  readonly currentDirLabel = signal('');

  readonly fallbackLeftPx = signal(8);
  readonly fallbackBottomPx = signal<number | null>(32);
  readonly fallbackTopPx = signal<number | null>(null);
  readonly fallbackMaxHeightPx = signal(380);

  readonly filteredEntries = computed<readonly BreadcrumbPickerEntry[]>(() => {
    const query = this.filterQuery().trim().toLowerCase();
    const list = this.entries();
    if (!query) {
      return list;
    }
    return list.filter((entry) => entry.label.toLowerCase().includes(query));
  });

  private loadSeq = 0;

  constructor() {
    onGlobalPointerDown((event) => this.onDocumentPointerDown(event));
    let lastSegmentsKey: string | null = null;
    effect(() => {
      const nextKey = this.segments()
        .map((s) => `${s.id}|${s.path ?? ''}|${s.label}`)
        .join('\0');
      if (lastSegmentsKey !== null && nextKey !== lastSegmentsKey) {
        untracked(() => this.closed.emit(false));
      }
      lastSegmentsKey = nextKey;
    });

    effect((onCleanup) => {
      const idx = this.segmentIndex();
      const segs = this.segments();
      const anchor = this.anchorName();
      const trigger = this.triggerAt(idx);
      if (trigger && this.usesAnchorPositioning) {
        trigger.style.setProperty('anchor-name', anchor);
        onCleanup(() => trigger.style.removeProperty('anchor-name'));
      }
      const segment = segs[idx];
      if (!segment) {
        return;
      }
      untracked(() => {
        if (trigger) {
          this.updateFallbackPosition(trigger);
        }
        void this.openSegment(segment, idx, segs, this.focusOnOpen());
      });
    });

    // Run after Angular applies DOM bindings (`[attr.popover]`, anchor styles) so
    // `showPopover()` sees the `popover="manual"` attribute instead of throwing NotSupportedError.
    afterRenderEffect((onCleanup) => {
      const el = this.pickerRef()?.nativeElement;
      if (!el || !this.usesNativePopover) {
        return;
      }
      try {
        if (!el.matches(':popover-open')) {
          el.showPopover();
        }
      } catch {
        // Ignore if environment exposes showPopover without top-layer support.
      }
      onCleanup(() => {
        try {
          if (el.matches(':popover-open')) {
            el.hidePopover();
          }
        } catch {
          // Ignore if already detached.
        }
      });
    });
  }

  onDocumentPointerDown(event: PointerEvent): void {
    const target = event.target as Node | null;
    if (!target) {
      return;
    }
    if (this.hostRef.nativeElement.contains(target) || this.navEl()?.contains(target)) {
      return;
    }
    this.closed.emit(false);
  }

  onDocumentKeydown(event: KeyboardEvent): void {
    const target = event.target as Node | null;
    if (!target || this.hostRef.nativeElement.contains(target)) {
      return;
    }
    if (this.navEl()?.contains(target)) {
      this.onPickerKeydown(event);
    }
  }

  onWindowResize(): void {
    const trigger = this.triggerAt(this.segmentIndex());
    if (trigger) {
      this.updateFallbackPosition(trigger);
    }
  }

  focusActiveItem(): void {
    this.focusItemAt(this.activeIndex());
  }

  applyTypeaheadChar(key: string): void {
    this.filterQuery.update((q) => q + key);
    this.activeIndex.set(0);
    this.focusItemAt(0);
  }

  onPickerKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (this.filterQuery().length > 0) {
        this.clearFilter();
        return;
      }
      this.closed.emit(true);
      return;
    }

    if (event.key === 'Tab') {
      this.closed.emit(false);
      return;
    }

    const list = this.filteredEntries();

    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (list.length > 0) {
        const next = (this.activeIndex() + 1) % list.length;
        this.activeIndex.set(next);
        this.focusItemAt(next);
      }
      return;
    }

    if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (list.length > 0) {
        const prev = (this.activeIndex() - 1 + list.length) % list.length;
        this.activeIndex.set(prev);
        this.focusItemAt(prev);
      }
      return;
    }

    if (event.key === 'Home') {
      event.preventDefault();
      if (list.length > 0) {
        this.activeIndex.set(0);
        this.focusItemAt(0);
      }
      return;
    }

    if (event.key === 'End') {
      event.preventDefault();
      if (list.length > 0) {
        const last = list.length - 1;
        this.activeIndex.set(last);
        this.focusItemAt(last);
      }
      return;
    }

    if (event.key === 'Enter' || event.key === ' ') {
      const current = list[this.activeIndex()];
      if (current) {
        event.preventDefault();
        this.activateEntry(current);
      }
      return;
    }

    if (event.key === 'ArrowRight') {
      event.preventDefault();
      const current = list[this.activeIndex()];
      if (current?.isDir) {
        void this.drillIntoFolder(current);
        return;
      }
      const openIdx = this.segmentIndex();
      if (this.drillStack().length === 0 && openIdx + 1 < this.segments().length) {
        this.segmentChanged.emit({ index: openIdx + 1, focus: true });
      }
      return;
    }

    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      if (this.drillStack().length > 0) {
        this.popDrillLevel();
        return;
      }
      const openIdx = this.segmentIndex();
      if (openIdx > 0) {
        this.segmentChanged.emit({ index: openIdx - 1, focus: true });
      }
      return;
    }

    if (event.key === 'Backspace') {
      event.preventDefault();
      const q = this.filterQuery();
      if (q.length > 0) {
        this.filterQuery.set(q.slice(0, -1));
        this.activeIndex.set(0);
        this.focusItemAt(0);
      } else if (this.drillStack().length > 0) {
        this.popDrillLevel();
      }
      return;
    }

    if (event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey) {
      event.preventDefault();
      this.applyTypeaheadChar(event.key);
    }
  }

  activateEntry(entry: BreadcrumbPickerEntry): void {
    if (entry.isDir) {
      void this.drillIntoFolder(entry);
      return;
    }
    this.entryActivated.emit(entry);
  }

  popDrillLevel(): void {
    const stack = this.drillStack();
    if (stack.length === 0) {
      return;
    }
    const previous = stack[stack.length - 1];
    this.drillStack.set(stack.slice(0, -1));
    this.filterQuery.set('');
    void this.loadDirectory(previous.dirPath, previous.label, previous.highlightPath, true);
  }

  clearFilter(): void {
    this.filterQuery.set('');
    this.activeIndex.set(0);
    this.focusItemAt(0);
  }

  private async openSegment(
    segment: BreadcrumbSegment,
    index: number,
    segs: readonly BreadcrumbSegment[],
    focusIntoList: boolean,
  ): Promise<void> {
    const isFileSegment = Boolean(segment.isFile || (index === segs.length - 1 && !segment.isDir));
    let targetDir: string | null = null;
    let targetLabel = segment.label;
    let highlightPath: string | null = null;

    if (isFileSegment) {
      const parentSegment = index > 0 ? segs[index - 1] : null;
      targetDir = parentSegment?.path ?? parentDirOf(segment.path);
      targetLabel = parentSegment?.label ?? segment.label;
      highlightPath = segment.path ?? null;
    } else {
      targetDir = segment.path ?? null;
      targetLabel = segment.label;
      highlightPath = segs[index + 1]?.path ?? null;
    }

    if (!targetDir) {
      this.fallbackSelect.emit(segment);
      return;
    }

    this.drillStack.set([]);
    this.filterQuery.set('');
    await this.loadDirectory(targetDir, targetLabel, highlightPath, focusIntoList);
  }

  private async drillIntoFolder(folder: BreadcrumbPickerEntry): Promise<void> {
    const currentDir = this.currentDirPath();
    const currentLabel = this.currentDirLabel();
    if (currentDir) {
      this.drillStack.update((stack) => [
        ...stack,
        { dirPath: currentDir, label: currentLabel, highlightPath: folder.path },
      ]);
    }
    this.filterQuery.set('');
    await this.loadDirectory(folder.path, folder.label, null, true);
  }

  private async loadDirectory(
    dirPath: string,
    label: string,
    highlightPath: string | null,
    focusIntoList: boolean,
  ): Promise<void> {
    const seq = ++this.loadSeq;
    this.currentDirPath.set(dirPath);
    this.currentDirLabel.set(label);
    this.loading.set(true);
    this.entries.set([]);
    this.activeIndex.set(0);

    try {
      const loaded = await this.loadEntries()(dirPath);
      if (seq !== this.loadSeq) {
        return;
      }
      this.entries.set(loaded);
      const targetKey = normalizePathKey(highlightPath);
      const matchedIdx = targetKey
        ? loaded.findIndex((entry) => normalizePathKey(entry.path) === targetKey)
        : -1;
      const initialIdx = matchedIdx >= 0 ? matchedIdx : 0;
      this.activeIndex.set(initialIdx);
      this.loading.set(false);
      if (focusIntoList && loaded.length > 0) {
        this.focusItemAt(initialIdx);
      } else if (loaded.length > 0) {
        this.scrollItemIntoView(initialIdx);
      }
    } catch {
      if (seq !== this.loadSeq) {
        return;
      }
      this.entries.set([]);
      this.loading.set(false);
    }
  }

  private updateFallbackPosition(triggerEl: HTMLElement): void {
    if (typeof window === 'undefined') {
      return;
    }
    const rect = triggerEl.getBoundingClientRect();
    const rawZoom =
      typeof document !== 'undefined'
        ? parseFloat(getComputedStyle(document.documentElement).getPropertyValue('--dc-ui-zoom'))
        : 1;
    const zoom = Number.isFinite(rawZoom) && rawZoom > 0 ? rawZoom : 1;
    const viewportW = (window.innerWidth || 1280) / zoom;
    const viewportH = (window.innerHeight || 800) / zoom;
    const triggerLeft = rect.left / zoom;
    const triggerTop = rect.top / zoom;
    const triggerBottom = rect.bottom / zoom;
    const estimatedWidth = Math.min(360, Math.max(240, viewportW - 16));
    const left = Math.max(8, Math.min(triggerLeft, viewportW - estimatedWidth - 8));
    const placeAbove =
      this.placement() === 'above'
        ? triggerTop >= 180 || triggerTop >= viewportH - triggerBottom
        : viewportH - triggerBottom < 220 && triggerTop > viewportH - triggerBottom;

    this.fallbackLeftPx.set(Math.round(left));
    if (placeAbove) {
      this.fallbackBottomPx.set(Math.max(8, Math.round(viewportH - triggerTop + 4)));
      this.fallbackTopPx.set(null);
      this.fallbackMaxHeightPx.set(Math.max(140, Math.min(440, Math.round(triggerTop - 16))));
    } else {
      this.fallbackTopPx.set(Math.max(8, Math.round(triggerBottom + 4)));
      this.fallbackBottomPx.set(null);
      this.fallbackMaxHeightPx.set(
        Math.max(140, Math.min(440, Math.round(viewportH - triggerBottom - 16))),
      );
    }
  }

  private triggerAt(index: number): HTMLButtonElement | null {
    return this.navEl()?.querySelector<HTMLButtonElement>(`[data-crumb-index="${index}"]`) ?? null;
  }

  private focusItemAt(index: number): void {
    queueMicrotask(() => {
      const btn = this.listRef()?.nativeElement.querySelector<HTMLButtonElement>(
        `[data-picker-index="${index}"]`,
      );
      if (btn) {
        btn.focus({ preventScroll: true });
        if (typeof btn.scrollIntoView === 'function') {
          btn.scrollIntoView({ block: 'nearest' });
        }
      } else {
        this.listRef()?.nativeElement.focus({ preventScroll: true });
      }
    });
  }

  private scrollItemIntoView(index: number): void {
    queueMicrotask(() => {
      const btn = this.listRef()?.nativeElement.querySelector<HTMLButtonElement>(
        `[data-picker-index="${index}"]`,
      );
      if (btn && typeof btn.scrollIntoView === 'function') {
        btn.scrollIntoView({ block: 'nearest' });
      }
    });
  }
}
