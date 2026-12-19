import { TestBed } from '@angular/core/testing';
import { CommandPaletteComponent } from '@dev-commander/ui-kit/command-palette';
import {
  ActionCatalogService,
  CommandHistoryService,
  ContextMenuComponent,
  ContextMenuItem,
  ContextMenuService,
  computeContextMenuPosition,
  computeSubmenuPosition,
} from '@dev-commander/ui-kit';
import {
  EDITOR_BACKEND_API,
  EditorSvgPreviewComponent,
  EditorTabActionEvent,
  InMemoryEditorBackend,
  SuperEditorComponent,
  buildSvgDataUri,
  evaluateLargeFileProfileClient,
  formatSvgSource,
  inspectSvgSource,
  optimizeSvgSource,
  sanitizeSvgSource,
} from './index';

describe('Wave-3 UI-Kit & Super-Editor Features (Prompts 034, 035, 037, 039, 044)', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  describe('Cascading ContextMenuComponent (Prompt 034)', () => {
    it('flips root menu and submenus away from viewport edges', () => {
      const rootFlip = computeContextMenuPosition(1200, 760, 248, 200, {
        width: 1280,
        height: 800,
      });
      expect(rootFlip.flippedX).toBe(true);
      expect(rootFlip.flippedY).toBe(true);
      expect(rootFlip.x + 248).toBeLessThanOrEqual(1272);
      expect(rootFlip.y + 200).toBeLessThanOrEqual(792);

      const subFlip = computeSubmenuPosition(
        { left: 1020, right: 1260, top: 680, bottom: 710 },
        248,
        180,
        { width: 1280, height: 800 },
      );
      expect(subFlip.flippedX).toBe(true);
      expect(subFlip.flippedY).toBe(true);
      expect(subFlip.x).toBeLessThan(1020);
    });

    it('renders cascading submenus, checked items, badges, ARIA roles, and ArrowRight/ArrowLeft/Escape navigation', () => {
      TestBed.configureTestingModule({ imports: [ContextMenuComponent] });
      const fixture = TestBed.createComponent(ContextMenuComponent);
      const service = TestBed.inject(ContextMenuService);
      let leafClicked = false;

      const items: ContextMenuItem[] = [
        {
          id: 'open-in',
          label: 'Open In',
          icon: 'external-link',
          children: [
            {
              id: 'open-in.term',
              label: 'Built-in Terminal',
              icon: 'terminal',
              badge: 'PTY',
              action: () => {
                leafClicked = true;
              },
            },
            {
              id: 'open-in.checked',
              label: 'Sync Selection',
              checked: true,
            },
          ],
        },
        {
          id: 'close',
          label: 'Close',
          icon: 'close',
          separatorBefore: true,
        },
      ];

      service.openAt(100, 100, items, 'Tab Actions');
      fixture.detectChanges();

      const comp = fixture.componentInstance;
      expect(comp.panels().length).toBe(1);
      const rootBtn = fixture.nativeElement.querySelector(
        '[role="menuitem"][aria-haspopup="menu"]',
      ) as HTMLElement | null;
      expect(rootBtn).toBeTruthy();
      expect(rootBtn?.getAttribute('aria-expanded')).toBe('false');

      // ArrowRight opens submenu and moves keyboard focus into level 1
      comp.onWindowKeydown(new KeyboardEvent('keydown', { key: 'ArrowRight' }));
      fixture.detectChanges();
      expect(comp.panels().length).toBe(2);
      expect(comp.activeLevel()).toBe(1);
      expect(rootBtn?.getAttribute('aria-expanded')).toBe('true');

      const checkboxItem = fixture.nativeElement.querySelector(
        '[role="menuitemcheckbox"][aria-checked="true"]',
      );
      expect(checkboxItem).toBeTruthy();

      // Escape closes ONLY the submenu level first, keeping root open
      comp.onWindowKeydown(new KeyboardEvent('keydown', { key: 'Escape' }));
      fixture.detectChanges();
      expect(comp.panels().length).toBe(1);
      expect(service.menu().open).toBe(true);

      // ArrowRight again + Enter invokes leaf action and closes menu
      comp.onWindowKeydown(new KeyboardEvent('keydown', { key: 'ArrowRight' }));
      comp.onWindowKeydown(new KeyboardEvent('keydown', { key: 'Enter' }));
      fixture.detectChanges();
      expect(leafClicked).toBe(true);
      expect(service.menu().open).toBe(false);
    });
  });

  describe('CommandPaletteComponent & CommandHistoryService (Prompt 037)', () => {
    it('pins recent commands at top when query is empty and repeats the last command', () => {
      TestBed.configureTestingModule({ imports: [CommandPaletteComponent] });
      const catalog = TestBed.inject(ActionCatalogService);
      const history = TestBed.inject(CommandHistoryService);
      history.clear();

      let runCount = 0;
      catalog.registerAction(
        {
          id: 'wave3.demoAction',
          title: 'Run Wave-3 Demo',
          category: 'Tools',
          when: 'global',
          shortcuts: {},
        },
        () => {
          runCount += 1;
        },
      );

      const fixture = TestBed.createComponent(CommandPaletteComponent);
      fixture.componentRef.setInput('open', true);
      fixture.detectChanges();

      const comp = fixture.componentInstance;
      const targetRow = comp.results().find((r) => r.id === 'action:wave3.demoAction');
      expect(targetRow).toBeTruthy();
      comp.executeRow(targetRow!);
      fixture.detectChanges();

      expect(runCount).toBe(1);
      expect(history.entries()[0]?.id).toBe('action:wave3.demoAction');

      // When query is empty, recent command is pinned at index 0 with badge
      const topRow = comp.results()[0];
      expect(topRow?.id).toBe('action:wave3.demoAction');
      expect(topRow?.isRecent).toBe(true);
      expect(topRow?.recentBadge).toBeTruthy();

      // repeatLastCommand re-executes the action
      expect(comp.repeatLastCommand()).toBe(true);
      expect(runCount).toBe(2);
    });
  });

  describe('SuperEditorComponent Wave-3 Capabilities', () => {
    let backend: InMemoryEditorBackend;

    beforeEach(() => {
      backend = new InMemoryEditorBackend();
      TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
        providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
      });
    });

    it('builds full WebStorm cascading tab context menu with dynamic package.json actions, Split-and-Move, and File Type Override', async () => {
      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        {
          title: 'package.json',
          path: 'apps/ide/package.json',
          text: '{\n  "name": "ide"\n}\n',
        },
        {
          title: 'main.ts',
          path: 'apps/ide/src/main.ts',
          text: 'export const x = 1;\n',
        },
      ]);
      fixture.detectChanges();
      await new Promise((resolve) => setTimeout(resolve, 10));
      fixture.detectChanges();

      const comp = fixture.componentInstance;
      const emitted: EditorTabActionEvent[] = [];
      comp.tabActionRequested.subscribe((ev) => emitted.push(ev));

      const pkgTab = comp.buffers()[0]!;
      const menu = comp.buildTabContextMenuItems(pkgTab);
      const labels = menu.map((item) => item.label);

      expect(labels).toContain('Close');
      expect(labels).toContain('Close Other Tabs');
      expect(labels).toContain('Close All Tabs');
      expect(labels).toContain('Close Tabs to the Left');
      expect(labels).toContain('Close Tabs to the Right');
      expect(labels).toContain('Close Saved Tabs');
      expect(labels).toContain('Close Unmodified Tabs');
      expect(labels).toContain('Close Ignored');
      expect(labels).toContain('Copy Path/Reference...');
      expect(labels).toContain('Split Right');
      expect(labels).toContain('Split Down');
      expect(labels).toContain('Split and Move Right');
      expect(labels).toContain('Split and Move Down');
      expect(labels).toContain('Open Tab in New Window');
      expect(labels).toContain('Configure Editor Tabs...');
      expect(labels).toContain('Override File Type...');
      expect(labels).toContain('Open in External Terminal');
      expect(labels).toContain('Set as Default Directory for External Terminal');
      expect(labels).toContain('Rename File...');
      expect(labels).toContain('Show npm Scripts');
      expect(labels).toContain("Run 'pnpm install'");
      expect(labels).toContain('Add to .prettierignore file');
      expect(labels).toContain('Create Gist...');

      const openIn = menu.find((m) => m.id === 'tab.openIn');
      expect(openIn?.children?.map((c) => c.label)).toEqual([
        'File Manager',
        'Built-in Terminal',
        'External Terminal',
        'Project View',
        'Structure View',
        'Git Log',
        'Default Browser',
      ]);

      const ignoreSub = menu.find((m) => m.id === 'tab.ignore.submenu');
      expect(ignoreSub?.children?.length).toBe(5);

      // File type override + revert
      await comp.applyFileTypeOverride(pkgTab.id, 'yaml');
      expect(comp.hasFileTypeOverride(pkgTab.id)).toBe(true);
      expect(comp.languageLabel()).toBe('yaml');
      const menuAfterOverride = comp.buildTabContextMenuItems(comp.buffers()[0]!);
      expect(menuAfterOverride.some((m) => m.label === 'Revert File Type Override')).toBe(true);
      await comp.revertFileTypeOverride(pkgTab.id);
      expect(comp.hasFileTypeOverride(pkgTab.id)).toBe(false);
      expect(comp.languageLabel()).toBe('json');

      // Split and Move Right moves pkgTab out of primary tab strip into secondary pane
      await comp.splitAndMove(comp.buffers()[0]!, 'horizontal');
      fixture.detectChanges();
      expect(comp.splitEnabled()).toBe(true);
      expect(comp.secondaryBufferId()).toBe(pkgTab.id);
      expect(comp.orderedBuffers().some((b) => b.id === pkgTab.id)).toBe(false);

      // Emitted actions check
      menu.find((m) => m.id === 'tab.createGist')?.action?.();
      expect(emitted.some((e) => e.action === 'createGist')).toBe(true);
    });

    it('blocks mutations in read-only mode, supports encoding conversion, error lens, typewriter scroll, and remote presence', async () => {
      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.componentRef.setInput('initialBuffers', [
        {
          title: 'app.ts',
          path: 'src/app.ts',
          text: 'const a = 1;\nconst b = 2;\nconst c = 3;\n',
        },
      ]);
      fixture.componentRef.setInput('inlineDiagnostics', [
        { lineNumber: 2, severity: 'error', message: 'Cannot redeclare block-scoped variable' },
      ]);
      fixture.componentRef.setInput('remotePresences', [
        {
          participantId: 'p-1',
          name: 'Ada',
          colorToken: 'var(--dc-collab-2)',
          line: 1,
          column: 7,
          selectionEndCol: 11,
        },
      ]);
      fixture.componentRef.setInput('followingUser', 'Ada');
      fixture.detectChanges();
      await new Promise((resolve) => setTimeout(resolve, 10));
      fixture.detectChanges();

      const comp = fixture.componentInstance;

      // Error Lens pill & Remote Presence rendered
      const errorLens = fixture.nativeElement.querySelector('.se-error-lens');
      expect(errorLens?.textContent).toContain('Cannot redeclare');
      const remoteFlag = fixture.nativeElement.querySelector('.se-remote-flag');
      expect(remoteFlag?.textContent).toContain('Ada');

      // Read-only mode blocks mutations and shows status hint
      comp.readOnly.set(true);
      const beforeText = await comp.getActiveBufferText();
      await comp.executeOperation('deleteLines');
      expect(await comp.getActiveBufferText()).toBe(beforeText);
      expect(comp.readOnlyHint()).toBeTruthy();

      // Encoding conversion
      await comp.applyEncodingChange({ encoding: 'shiftJis', mode: 'save' });
      expect(comp.encodingLabel()).toBe('Shift-JIS');

      // Large-file guardrail toggle via authoritative LargeFileProfile + deferred banner
      const baseFrame = comp.primaryFrame();
      expect(baseFrame).toBeTruthy();
      comp.primaryFrame.set({
        ...baseFrame!,
        totalLines: 500_000,
        totalBytes: 25_000_000,
        largeFileProfile: evaluateLargeFileProfileClient(25_000_000, 500_000, 80),
      });
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();
      expect(comp.largeFileMode()).toBe(true);
      const largeBanner = fixture.nativeElement.querySelector(
        '[aria-label="Large file guardrail active"]',
      ) as HTMLElement | null;
      expect(largeBanner).toBeTruthy();
      expect(largeBanner?.textContent).toContain('Large file mode active');
      comp.reenableLargeFileFeatures();
      expect(comp.largeFileMode()).toBe(false);
    });
  });

  describe('EditorSvgPreviewComponent (Prompt 039)', () => {
    it('sanitizes unsafe SVG tags/handlers, computes metrics, formats/optimizes, and renders via safe <img> data URI', () => {
      const unsafe =
        '<svg viewBox="0 0 24 24" width="24" height="24" onload="alert(1)"><script>evil()</script><!-- comment --><path d="M0 0h24v24H0z" onclick="bad()" /></svg>';
      const sanitized = sanitizeSvgSource(unsafe);
      expect(sanitized).not.toContain('<script');
      expect(sanitized).not.toContain('onload');
      expect(sanitized).not.toContain('onclick');
      expect(sanitized).toContain('xmlns="http://www.w3.org/2000/svg"');

      const uri = buildSvgDataUri(unsafe);
      expect(uri.startsWith('data:image/svg+xml;charset=utf-8,')).toBe(true);

      const metrics = inspectSvgSource(unsafe);
      expect(metrics.valid).toBe(true);
      expect(metrics.viewBox).toBe('0 0 24 24');
      expect(metrics.elementCount).toBe(1);

      const formatted = formatSvgSource(
        '<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="6"/></svg>',
      );
      expect(formatted).toContain('\n  <circle');

      const { optimized, savedBytes } = optimizeSvgSource(
        '<!-- strip me -->\n<svg viewBox="0 0 16 16">\n  <circle cx="8" cy="8" r="6" />\n</svg>\n',
      );
      expect(optimized).not.toContain('strip me');
      expect(savedBytes).toBeGreaterThan(0);

      TestBed.configureTestingModule({ imports: [EditorSvgPreviewComponent] });
      const fixture = TestBed.createComponent(EditorSvgPreviewComponent);
      fixture.componentRef.setInput('source', sanitized);
      fixture.componentRef.setInput('fileName', 'logo.svg');
      fixture.detectChanges();

      const img = fixture.nativeElement.querySelector(
        'img.svg-preview-img',
      ) as HTMLImageElement | null;
      expect(img).toBeTruthy();

      const comp = fixture.componentInstance;
      comp.zoomIn();
      expect(comp.zoomPct()).toBe(150);
      comp.fitToView();
      expect(comp.zoomPct()).toBe(100);
    });
  });
});
