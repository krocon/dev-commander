import { Component, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import {
  BreadcrumbEntriesLoader,
  BreadcrumbPickerEntry,
  BreadcrumbSegment,
  BreadcrumbsComponent,
} from '@dev-commander/ui-kit';
import { buildProjectBreadcrumbSegments } from './workbench/services/breadcrumb-path.helper';
import { mapTreeNodesToBreadcrumbEntries } from './workbench/services/breadcrumb-entries.loader';
import { App } from './app';
import { appConfig } from './app.config';

@Component({
  imports: [BreadcrumbsComponent],
  template: `
    <dc-breadcrumbs
      [segments]="segments()"
      [loadEntries]="loader"
      (segmentSelected)="selectedSegments.push($event)"
      (entryActivated)="activatedEntries.push($event)"
    />
  `,
})
class BreadcrumbPickerHost {
  readonly segments = signal<readonly BreadcrumbSegment[]>([
    {
      id: '/Users/dev/angular-signals',
      label: 'angular-signals',
      path: '/Users/dev/angular-signals',
      isDir: true,
      isProjectRoot: true,
    },
    {
      id: '/Users/dev/angular-signals/src',
      label: 'src',
      path: '/Users/dev/angular-signals/src',
      isDir: true,
    },
    {
      id: '/Users/dev/angular-signals/src/pages',
      label: 'pages',
      path: '/Users/dev/angular-signals/src/pages',
      isDir: true,
    },
    {
      id: '/Users/dev/angular-signals/src/pages/home.page.ts',
      label: 'home.page.ts',
      path: '/Users/dev/angular-signals/src/pages/home.page.ts',
      isFile: true,
    },
  ]);

  readonly loadedDirs: string[] = [];
  readonly selectedSegments: BreadcrumbSegment[] = [];
  readonly activatedEntries: BreadcrumbPickerEntry[] = [];

  readonly directoryMap = new Map<string, readonly BreadcrumbPickerEntry[]>([
    [
      '/Users/dev/angular-signals',
      [
        {
          id: '/Users/dev/angular-signals/src',
          label: 'src',
          path: '/Users/dev/angular-signals/src',
          isDir: true,
        },
        {
          id: '/Users/dev/angular-signals/package.json',
          label: 'package.json',
          path: '/Users/dev/angular-signals/package.json',
          isDir: false,
        },
      ],
    ],
    [
      '/Users/dev/angular-signals/src',
      [
        {
          id: '/Users/dev/angular-signals/src/pages',
          label: 'pages',
          path: '/Users/dev/angular-signals/src/pages',
          isDir: true,
        },
        {
          id: '/Users/dev/angular-signals/src/shared',
          label: 'shared',
          path: '/Users/dev/angular-signals/src/shared',
          isDir: true,
        },
        {
          id: '/Users/dev/angular-signals/src/main.ts',
          label: 'main.ts',
          path: '/Users/dev/angular-signals/src/main.ts',
          isDir: false,
        },
      ],
    ],
    [
      '/Users/dev/angular-signals/src/pages',
      [
        {
          id: '/Users/dev/angular-signals/src/pages/about.page.ts',
          label: 'about.page.ts',
          path: '/Users/dev/angular-signals/src/pages/about.page.ts',
          isDir: false,
        },
        {
          id: '/Users/dev/angular-signals/src/pages/home.page.ts',
          label: 'home.page.ts',
          path: '/Users/dev/angular-signals/src/pages/home.page.ts',
          isDir: false,
        },
      ],
    ],
    [
      '/Users/dev/angular-signals/src/shared',
      [
        {
          id: '/Users/dev/angular-signals/src/shared/badge.component.ts',
          label: 'badge.component.ts',
          path: '/Users/dev/angular-signals/src/shared/badge.component.ts',
          isDir: false,
        },
      ],
    ],
  ]);

  loader: BreadcrumbEntriesLoader | null = async (dirPath: string) => {
    this.loadedDirs.push(dirPath);
    return this.directoryMap.get(dirPath) ?? [];
  };
}

describe('Breadcrumb path trimming and per-segment picker', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('trims ancestor segments outside the owning project root while preserving full paths', () => {
    const projects = [
      {
        name: 'angular-signals',
        rootPath: '/Users/marckronberg/dev.nosync/angular-signals',
      },
    ];

    const segs = buildProjectBreadcrumbSegments(
      '/Users/marckronberg/dev.nosync/angular-signals/src/app/pages/home.page.ts',
      projects,
    );

    expect(segs.map((s) => s.label)).toEqual([
      'angular-signals',
      'src',
      'app',
      'pages',
      'home.page.ts',
    ]);
    expect(segs[0]).toMatchObject({
      label: 'angular-signals',
      path: '/Users/marckronberg/dev.nosync/angular-signals',
      isDir: true,
      isProjectRoot: true,
    });
    expect(segs[3]).toMatchObject({
      label: 'pages',
      path: '/Users/marckronberg/dev.nosync/angular-signals/src/app/pages',
      isDir: true,
    });
    expect(segs[4]).toMatchObject({
      label: 'home.page.ts',
      path: '/Users/marckronberg/dev.nosync/angular-signals/src/app/pages/home.page.ts',
      isFile: true,
    });
  });

  it('matches the deepest attached project root and supports Windows paths', () => {
    const projects = [
      { name: 'monorepo', rootPath: 'C:\\Users\\dev\\monorepo' },
      { name: 'ui-lib', rootPath: 'C:\\Users\\dev\\monorepo\\packages\\ui-lib' },
    ];

    const segs = buildProjectBreadcrumbSegments(
      'C:\\Users\\dev\\monorepo\\packages\\ui-lib\\src\\button.ts',
      projects,
    );

    expect(segs.map((s) => s.label)).toEqual(['ui-lib', 'src', 'button.ts']);
    expect(segs[0].path).toBe('C:/Users/dev/monorepo/packages/ui-lib');
    expect(segs[2].path).toBe('C:/Users/dev/monorepo/packages/ui-lib/src/button.ts');
  });

  it('compacts external paths outside open projects with ~ while keeping real paths', () => {
    const projects = [{ name: 'angular-signals', rootPath: '/Users/alice/dev/angular-signals' }];
    const segs = buildProjectBreadcrumbSegments('/Users/alice/notes/todo.md', projects);

    expect(segs.map((s) => s.label)).toEqual(['~', 'notes', 'todo.md']);
    expect(segs[0].path).toBe('/Users/alice');
    expect(segs[2].path).toBe('/Users/alice/notes/todo.md');
  });

  it('filters OS noise and respects hideIgnoredFiles when mapping tree nodes', () => {
    const mapped = mapTreeNodesToBreadcrumbEntries(
      [
        {
          name: '.DS_Store',
          path: '/ws/.DS_Store',
          relativePath: '.DS_Store',
          isDir: false,
          isSymlink: false,
          size: 0,
          fileKind: 'binary',
          extension: null,
          isHidden: true,
          isIgnored: false,
          isExcluded: false,
          directoryMark: null,
          hasChildren: false,
        },
        {
          name: 'node_modules',
          path: '/ws/node_modules',
          relativePath: 'node_modules',
          isDir: true,
          isSymlink: false,
          size: 0,
          fileKind: 'directory',
          extension: null,
          isHidden: false,
          isIgnored: true,
          isExcluded: false,
          directoryMark: 'libraryRoot',
          hasChildren: true,
        },
        {
          name: 'src',
          path: '/ws/src',
          relativePath: 'src',
          isDir: true,
          isSymlink: false,
          size: 0,
          fileKind: 'directory',
          extension: null,
          isHidden: false,
          isIgnored: false,
          isExcluded: false,
          directoryMark: null,
          hasChildren: true,
        },
      ],
      true,
    );

    expect(mapped.map((e) => e.label)).toEqual(['src']);
  });

  it('opens a directory picker per segment, pre-highlights the active child, drills into subfolders, and activates files', async () => {
    await TestBed.configureTestingModule({
      imports: [BreadcrumbPickerHost],
    }).compileComponents();

    const fixture = TestBed.createComponent(BreadcrumbPickerHost);
    fixture.detectChanges();
    const hostEl = fixture.nativeElement as HTMLElement;
    const crumbButtons = () =>
      Array.from(hostEl.querySelectorAll<HTMLButtonElement>('.dc-crumb-btn'));

    // 1. Click on `pages` directory segment -> opens picker listing children with `home.page.ts` highlighted.
    crumbButtons()[2].click();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(fixture.componentInstance.loadedDirs).toEqual(['/Users/dev/angular-signals/src/pages']);
    const itemsAfterPages = Array.from(
      hostEl.querySelectorAll<HTMLButtonElement>('.dc-crumb-picker-item'),
    );
    expect(itemsAfterPages.map((el) => el.textContent?.trim())).toEqual([
      'about.page.ts',
      'home.page.ts',
    ]);
    expect(itemsAfterPages[1].classList.contains('active')).toBe(true);

    // 2. Click `about.page.ts` -> emits entryActivated and closes picker.
    itemsAfterPages[0].click();
    fixture.detectChanges();

    expect(fixture.componentInstance.activatedEntries.map((e) => e.path)).toEqual([
      '/Users/dev/angular-signals/src/pages/about.page.ts',
    ]);
    expect(hostEl.querySelector('.dc-crumb-picker')).toBeNull();

    // 3. Click on the file segment `home.page.ts` -> opens sibling picker in `pages` with `home.page.ts` active.
    crumbButtons()[3].click();
    await fixture.whenStable();
    fixture.detectChanges();

    const siblingItems = Array.from(
      hostEl.querySelectorAll<HTMLButtonElement>('.dc-crumb-picker-item'),
    );
    expect(siblingItems.map((el) => el.textContent?.trim())).toEqual([
      'about.page.ts',
      'home.page.ts',
    ]);
    expect(siblingItems[1].classList.contains('active')).toBe(true);

    // 4. Switch directly to `src` segment, drill into `shared` folder, then go back via Back button.
    crumbButtons()[1].click();
    await fixture.whenStable();
    fixture.detectChanges();

    const srcItems = Array.from(
      hostEl.querySelectorAll<HTMLButtonElement>('.dc-crumb-picker-item'),
    );
    expect(srcItems.map((el) => el.textContent?.trim())).toEqual(['pages', 'shared', 'main.ts']);
    expect(srcItems[0].classList.contains('active')).toBe(true);

    srcItems[1].click(); // drill into `shared`
    await fixture.whenStable();
    fixture.detectChanges();

    const sharedItems = Array.from(
      hostEl.querySelectorAll<HTMLButtonElement>('.dc-crumb-picker-item'),
    );
    expect(sharedItems.map((el) => el.textContent?.trim())).toEqual(['badge.component.ts']);

    const backBtn = hostEl.querySelector<HTMLButtonElement>('.dc-crumb-picker-back');
    expect(backBtn).toBeTruthy();
    backBtn?.click();
    await fixture.whenStable();
    fixture.detectChanges();

    const restoredSrcItems = Array.from(
      hostEl.querySelectorAll<HTMLButtonElement>('.dc-crumb-picker-item'),
    );
    expect(restoredSrcItems.map((el) => el.textContent?.trim())).toEqual([
      'pages',
      'shared',
      'main.ts',
    ]);
    expect(restoredSrcItems[1].classList.contains('active')).toBe(true);

    // 5. Typeahead filtering + Escape clears filter first, second Escape closes picker.
    const picker = hostEl.querySelector<HTMLElement>('.dc-crumb-picker');
    picker?.dispatchEvent(new KeyboardEvent('keydown', { key: 'm', bubbles: true }));
    fixture.detectChanges();
    expect(
      Array.from(hostEl.querySelectorAll<HTMLButtonElement>('.dc-crumb-picker-item')).map((el) =>
        el.textContent?.trim(),
      ),
    ).toEqual(['main.ts']);

    picker?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    fixture.detectChanges();
    expect(hostEl.querySelector('.dc-crumb-picker')).toBeTruthy();
    expect(hostEl.querySelectorAll('.dc-crumb-picker-item').length).toBe(3);

    picker?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    fixture.detectChanges();
    expect(hostEl.querySelector('.dc-crumb-picker')).toBeNull();
  });

  it('trims outside-project paths and opens sibling files from the status bar breadcrumb picker in the IDE workbench', async () => {
    await TestBed.configureTestingModule({
      imports: [App],
      providers: [...(appConfig.providers ?? [])],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    fixture.detectChanges();
    await fixture.whenStable();

    await app.wb.explorerService.initialize();
    await app.wb.openFileInEditor('/workspace/dev-commander/apps/ide/src/app.component.ts', 1, 1);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(app.breadcrumbSegments().map((s) => s.label)).toEqual([
      'dev-commander',
      'apps',
      'ide',
      'src',
      'app.component.ts',
    ]);

    const hostEl = fixture.nativeElement as HTMLElement;
    const srcButton = Array.from(hostEl.querySelectorAll<HTMLButtonElement>('.dc-crumb-btn')).find(
      (btn) => btn.textContent?.trim() === 'src',
    );
    expect(srcButton).toBeTruthy();

    srcButton?.click();
    fixture.detectChanges();
    await vi.waitFor(() => {
      fixture.detectChanges();
      expect(hostEl.querySelectorAll('.dc-crumb-picker-item').length).toBeGreaterThan(0);
    });

    const pickerItems = Array.from(
      hostEl.querySelectorAll<HTMLButtonElement>('.dc-crumb-picker-item'),
    );
    expect(pickerItems.map((el) => el.textContent?.trim())).toEqual([
      'app.component.ts',
      'index.html',
      'styles.css',
    ]);

    const stylesItem = pickerItems.find((el) => el.textContent?.trim() === 'styles.css');
    stylesItem?.click();
    await fixture.whenStable();
    fixture.detectChanges();

    expect(app.activeFileDisplayPath()).toBe('/workspace/dev-commander/apps/ide/src/styles.css');
    expect(app.breadcrumbSegments().map((s) => s.label)).toEqual([
      'dev-commander',
      'apps',
      'ide',
      'src',
      'styles.css',
    ]);
  });

  it('promotes the breadcrumb picker to the native top layer via popover="manual" even when CSS anchor positioning is unavailable', async () => {
    const proto = HTMLElement.prototype as HTMLElement & {
      showPopover?: () => void;
      hidePopover?: () => void;
    };
    const origShow = Object.getOwnPropertyDescriptor(proto, 'showPopover');
    const origHide = Object.getOwnPropertyDescriptor(proto, 'hidePopover');
    const origMatches = proto.matches;
    const origCssSupports = globalThis.CSS?.supports;
    const openPopovers = new WeakSet<Element>();
    const showSpy = vi.fn(function (this: Element) {
      if (this.getAttribute('popover') === null) {
        throw new DOMException('Element does not have the popover attribute', 'NotSupportedError');
      }
      openPopovers.add(this);
    });
    const hideSpy = vi.fn(function (this: Element) {
      openPopovers.delete(this);
    });

    Object.defineProperty(proto, 'showPopover', {
      configurable: true,
      writable: true,
      value: showSpy,
    });
    Object.defineProperty(proto, 'hidePopover', {
      configurable: true,
      writable: true,
      value: hideSpy,
    });
    Object.defineProperty(proto, 'matches', {
      configurable: true,
      writable: true,
      value(this: Element, selector: string): boolean {
        if (selector === ':popover-open') {
          return openPopovers.has(this);
        }
        return origMatches.call(this, selector);
      },
    });
    const cssObj = globalThis.CSS;
    if (cssObj) {
      cssObj.supports = () => false;
    }

    try {
      await TestBed.configureTestingModule({
        imports: [BreadcrumbPickerHost],
      }).compileComponents();

      const fixture = TestBed.createComponent(BreadcrumbPickerHost);
      fixture.detectChanges();
      const hostEl = fixture.nativeElement as HTMLElement;
      const srcBtn = hostEl.querySelectorAll<HTMLButtonElement>('.dc-crumb-btn')[1];
      srcBtn.click();
      await fixture.whenStable();
      fixture.detectChanges();

      const picker = hostEl.querySelector<HTMLElement>('.dc-crumb-picker');
      expect(picker).toBeTruthy();
      expect(picker?.getAttribute('popover')).toBe('manual');
      expect(picker?.classList.contains('dc-crumb-picker-fixed')).toBe(true);
      expect(picker?.classList.contains('dc-crumb-picker-anchored')).toBe(false);
      expect(showSpy).toHaveBeenCalledTimes(1);
      expect(picker?.matches(':popover-open')).toBe(true);

      // Closing the picker hides the top-layer popover cleanly.
      picker?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      fixture.detectChanges();
      expect(hideSpy).toHaveBeenCalledTimes(1);
      expect(picker?.matches(':popover-open')).toBe(false);
    } finally {
      if (origShow) {
        Object.defineProperty(proto, 'showPopover', origShow);
      } else {
        delete (proto as { showPopover?: unknown }).showPopover;
      }
      if (origHide) {
        Object.defineProperty(proto, 'hidePopover', origHide);
      } else {
        delete (proto as { hidePopover?: unknown }).hidePopover;
      }
      proto.matches = origMatches;
      if (cssObj && origCssSupports) {
        cssObj.supports = origCssSupports;
      }
    }
  });
});
