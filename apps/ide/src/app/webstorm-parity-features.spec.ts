import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import {
  FlatTreeRow,
  ProductivityService,
  ProjectExplorerComponent,
  ProjectTreeNode,
  TodoPanelComponent,
  scanTextTodos,
} from '@dev-commander/ide-workbench';
import {
  EDITOR_BACKEND_API,
  EditorMinimapComponent,
  SuperEditorComponent,
  buildEditorContextMenu,
  buildJsDocCodeAction,
  buildJsDocInsertionAtLine,
  buildJsDocTagCompletions,
  buildEditorGitSubmenu,
  buildTabContextMenu,
  computeJsDocEnterAction,
  computeMinimapLayout,
  computeMinimapLineSegments,
  computeTodoCommentLines,
  resolveMinimapPalette,
} from '@dev-commander/super-editor';
import { I18nService } from '@dev-commander/ui-kit';
import { describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';

function makeTreeRow(overrides: Partial<ProjectTreeNode> = {}): FlatTreeRow {
  const node: ProjectTreeNode = {
    path: '/workspace/mein-haus/data/garten.json',
    name: 'garten.json',
    relativePath: 'data/garten.json',
    isDir: false,
    isSymlink: false,
    size: 512,
    fileKind: 'json',
    extension: 'json',
    isHidden: false,
    isIgnored: false,
    isExcluded: false,
    directoryMark: null,
    hasChildren: false,
    ...overrides,
  };
  return {
    id: `p1:${node.path}`,
    projectId: 'p1',
    projectRoot: '/workspace/mein-haus',
    node,
    depth: 2,
    expanded: false,
    loading: false,
    gitStatus: 'modified',
    badge: { label: 'JSON', variant: 'json' },
  };
}

describe('WebStorm parity features: Open In, TODO Panel, Create JSDoc, Colored Minimap', () => {
  describe('Project Explorer File Popup Open In submenu', () => {
    it('builds Open in Right Split and Open In submenu with file vs folder disabled states', async () => {
      await TestBed.configureTestingModule({
        imports: [ProjectExplorerComponent],
      }).compileComponents();

      const fixture = TestBed.createComponent(ProjectExplorerComponent);
      fixture.detectChanges();

      const fileRow = makeTreeRow({ isDir: false, name: 'garten.json' });
      const fileMenu = fixture.componentInstance.buildContextMenuItems(fileRow);

      const splitItem = fileMenu.find((m) => m.id === 'explorer.openInRightSplit');
      expect(splitItem?.label).toBe('Open in Right Split');
      expect(splitItem?.disabled).toBe(false);

      const openIn = fileMenu.find((m) => m.id === 'explorer.openIn');
      expect(openIn?.label).toBe('Open In');
      expect(openIn?.children?.map((c) => c.id)).toEqual([
        'explorer.openInFinder',
        'explorer.openIn.associatedApp',
        'explorer.openIn.pathPopup',
        'explorer.openIn.terminal',
        'explorer.openIn.externalTerminal',
        'explorer.openIn.newWindow',
        'explorer.openIn.gitLog',
        'explorer.openIn.browser',
      ]);
      expect(openIn?.children?.find((c) => c.id === 'explorer.openIn.associatedApp')?.label).toBe(
        'Open in Associated Application',
      );
      expect(openIn?.children?.find((c) => c.id === 'explorer.openIn.newWindow')?.disabled).toBe(
        false,
      );
      expect(openIn?.children?.find((c) => c.id === 'explorer.openIn.browser')?.disabled).toBe(
        false,
      );

      // Directory row disables file-only actions while keeping Finder, Associated App, Terminal, Git Log enabled.
      const dirRow = makeTreeRow({
        isDir: true,
        name: 'data',
        path: '/workspace/mein-haus/data',
        relativePath: 'data',
      });
      const dirMenu = fixture.componentInstance.buildContextMenuItems(dirRow);
      expect(dirMenu.find((m) => m.id === 'explorer.openInRightSplit')?.disabled).toBe(true);
      const dirOpenIn = dirMenu.find((m) => m.id === 'explorer.openIn');
      expect(
        dirOpenIn?.children?.find((c) => c.id === 'explorer.openInFinder')?.disabled,
      ).toBeFalsy();
      expect(
        dirOpenIn?.children?.find((c) => c.id === 'explorer.openIn.terminal')?.disabled,
      ).toBeFalsy();
      expect(dirOpenIn?.children?.find((c) => c.id === 'explorer.openIn.newWindow')?.disabled).toBe(
        true,
      );
      expect(dirOpenIn?.children?.find((c) => c.id === 'explorer.openIn.browser')?.disabled).toBe(
        true,
      );
    });

    it('offers Copy Relative Path and Copy Absolute Path as separate entries', async () => {
      await TestBed.configureTestingModule({
        imports: [ProjectExplorerComponent],
      }).compileComponents();

      const fixture = TestBed.createComponent(ProjectExplorerComponent);
      fixture.detectChanges();

      const payloads: (string | undefined)[] = [];
      fixture.componentInstance.actionRequested.subscribe((ev) => {
        if (ev.kind === 'copyPath') {
          payloads.push(ev.payload);
        }
      });

      const fileRow = makeTreeRow();
      const menu = fixture.componentInstance.buildContextMenuItems(fileRow);
      const relativeIndex = menu.findIndex((m) => m.id === 'explorer.copyPath');
      const absoluteIndex = menu.findIndex((m) => m.id === 'explorer.copyAbsolutePath');
      expect(menu[relativeIndex]?.label).toBe('Copy Relative Path');
      expect(menu[absoluteIndex]?.label).toBe('Copy Absolute Path');
      expect(absoluteIndex).toBe(relativeIndex + 1);

      menu[relativeIndex]?.action?.();
      await vi.waitFor(() => expect(payloads).toEqual(['data/garten.json']));

      menu[absoluteIndex]?.action?.();
      await vi.waitFor(() =>
        expect(payloads).toEqual(['data/garten.json', '/workspace/mein-haus/data/garten.json']),
      );
    });

    it('dispatches all Open In actions from IdeWorkbenchController.onExplorerAction', async () => {
      await TestBed.configureTestingModule({
        imports: [App],
      }).compileComponents();

      const fixture = TestBed.createComponent(App);
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      const wb = fixture.componentInstance.wb;
      const backend = TestBed.inject(IdeBackendApi);
      const revealSpy = vi.spyOn(backend, 'revealInOsFileManager').mockResolvedValue();
      const openUrlSpy = vi.spyOn(wb, 'openExternalUrl').mockResolvedValue();

      const fileNode = makeTreeRow({
        path: `${wb.activeProjectRoot()}/src/app/app.ts`,
        relativePath: 'src/app/app.ts',
        name: 'app.ts',
      }).node;

      wb.onExplorerAction({ kind: 'openInFinder', projectId: 'p1', node: fileNode });
      expect(revealSpy).toHaveBeenCalledWith(fileNode.path);

      wb.onExplorerAction({ kind: 'openPathPopup', projectId: 'p1', node: fileNode });
      expect(wb.copyPathDialogOpen()).toBe(true);
      expect(wb.copyPathTarget()).toBe(fileNode.path);
      wb.copyPathDialogOpen.set(false);

      wb.onExplorerAction({ kind: 'openInTerminal', projectId: 'p1', node: fileNode });
      expect(wb.layoutService.bottomDock().open).toBe(true);
      expect(wb.layoutService.bottomDock().activeToolId).toBe('terminal');

      wb.activeGitRemoteUrl.set('https://github.com/krocon/dev-commander');
      wb.gitBranchLabel.set('main');
      wb.onExplorerAction({ kind: 'openInBrowser', projectId: 'p1', node: fileNode });
      await fixture.whenStable();
      expect(openUrlSpy).toHaveBeenCalledWith(
        'https://github.com/krocon/dev-commander/blob/main/src/app/app.ts',
      );

      const editor = wb.editorRef();
      expect(editor).toBeTruthy();
      wb.onExplorerAction({ kind: 'openInRightSplit', projectId: 'p1', node: fileNode });
      await vi.waitFor(() => expect(editor?.splitEnabled()).toBe(true));
      expect(editor?.splitDirection()).toBe('horizontal');
    });
  });

  describe('Bottom TODO Panel & multiline TODO scanner', () => {
    it('scans single-line and WebStorm-style multiline block/line TODO comments', () => {
      const sample = [
        'export class Descendant extends Parent {',
        '    /*TODO Add some useful code here*/',
        '',
        '    /*FIXME Add more classes:',
        '       - Child',
        '       - Pet',
        '     */',
        '    /*Please be careful!*/',
        '    // TODO: refactor utils',
        '    //   - split parser',
        '    //   - add tests',
        '    // regular trailing note',
        '}',
      ].join('\n');

      const items = scanTextTodos('/ws/app/SSR/descendant.ts', 'app/SSR/descendant.ts', sample);
      expect(items).toHaveLength(3);

      expect(items[0]?.tag).toBe('TODO');
      expect(items[0]?.line).toBe(2);
      expect(items[0]?.endLine).toBe(2);
      expect(items[0]?.text).toBe('Add some useful code here');
      expect(items[0]?.continuationLines).toBeUndefined();

      expect(items[1]?.tag).toBe('FIXME');
      expect(items[1]?.line).toBe(4);
      expect(items[1]?.endLine).toBe(6);
      expect(items[1]?.text).toBe('Add more classes:');
      expect(items[1]?.continuationLines).toEqual(['- Child', '- Pet']);

      expect(items[2]?.tag).toBe('TODO');
      expect(items[2]?.line).toBe(9);
      expect(items[2]?.endLine).toBe(11);
      expect(items[2]?.continuationLines).toEqual(['- split parser', '- add tests']);
    });

    it('highlights single-line and multiline TODO comments without highlighting regular comments', () => {
      const todoLines = computeTodoCommentLines(
        [
          { lineNumber: 4, text: '    /*TODO Add some useful code here*/', displayWidth: 38 },
          { lineNumber: 6, text: '    /*FIXME Add more classes:', displayWidth: 29 },
          { lineNumber: 7, text: '       - Child', displayWidth: 14 },
          { lineNumber: 8, text: '       - Pet', displayWidth: 12 },
          { lineNumber: 9, text: '     */', displayWidth: 7 },
          { lineNumber: 10, text: '    /*Please be careful!*/', displayWidth: 26 },
        ],
        [
          [{ startCol: 4, endCol: 38, tokenKind: 'comment' }],
          [{ startCol: 4, endCol: 29, tokenKind: 'comment' }],
          [{ startCol: 0, endCol: 14, tokenKind: 'comment' }],
          [{ startCol: 0, endCol: 12, tokenKind: 'comment' }],
          [{ startCol: 0, endCol: 7, tokenKind: 'comment' }],
          [{ startCol: 4, endCol: 26, tokenKind: 'comment' }],
        ],
      );

      expect(todoLines.has(4)).toBe(true);
      expect(todoLines.has(6)).toBe(true);
      expect(todoLines.has(7)).toBe(true);
      expect(todoLines.has(8)).toBe(true);
      expect(todoLines.has(9)).toBe(false);
      expect(todoLines.has(10)).toBe(false);
    });

    it('renders hierarchical TODO tree with Project / Current File / Scope Based tabs and emits navigation', async () => {
      await TestBed.configureTestingModule({
        imports: [TodoPanelComponent],
      }).compileComponents();

      const productivity = TestBed.inject(ProductivityService);
      productivity.setTodos([
        {
          id: 't1',
          filePath: '/ws/ts_refactoring/app/SSR/descendant.ts',
          relPath: 'app/SSR/descendant.ts',
          line: 4,
          endLine: 4,
          column: 7,
          tag: 'TODO',
          text: 'Add some useful code here',
          inChangedFile: true,
        },
        {
          id: 't2',
          filePath: '/ws/ts_refactoring/app/SSR/descendant.ts',
          relPath: 'app/SSR/descendant.ts',
          line: 6,
          endLine: 8,
          column: 7,
          tag: 'FIXME',
          text: 'Add more classes:',
          continuationLines: ['- Child', '- Pet'],
          inChangedFile: true,
        },
        {
          id: 't3',
          filePath: '/ws/ts_refactoring/app/other.ts',
          relPath: 'app/other.ts',
          line: 12,
          endLine: 12,
          column: 3,
          tag: 'NOTE',
          text: 'Clean file note',
          inChangedFile: false,
        },
      ]);
      productivity.setActiveFilePath('/ws/ts_refactoring/app/SSR/descendant.ts');

      const fixture = TestBed.createComponent(TodoPanelComponent);
      fixture.componentRef.setInput('projectName', 'ts_refactoring');
      fixture.componentRef.setInput('workspaceRoot', '/ws/ts_refactoring');
      fixture.componentRef.setInput('activeFilePath', '/ws/ts_refactoring/app/SSR/descendant.ts');
      fixture.detectChanges();

      const comp = fixture.componentInstance;
      const projectRows = comp.treeRows();
      expect(projectRows[0]?.label).toBe('Found 3 TODO items in 2 files');
      expect(projectRows.some((r) => r.kind === 'dir' && r.label === 'ts_refactoring')).toBe(true);
      expect(projectRows.some((r) => r.kind === 'dir' && r.label === 'SSR')).toBe(true);
      expect(projectRows.some((r) => r.kind === 'file' && r.label === 'descendant.ts')).toBe(true);

      // Switch to Current File tab
      comp.selectTab('currentFile');
      fixture.detectChanges();
      expect(comp.treeRows()[0]?.label).toBe('Found 2 TODO items in 1 file');

      // Switch to Scope Based -> Changed Files (Git)
      comp.selectTab('scopeBased');
      fixture.detectChanges();
      expect(comp.todoItems().every((t) => t.inChangedFile)).toBe(true);

      // Next occurrence emits navigation event
      const navigated: { filePath: string; line: number }[] = [];
      comp.openLocation.subscribe((ev) => navigated.push(ev));
      comp.navigateRelative(1);
      expect(navigated.length).toBe(1);
      expect(navigated[0]?.filePath).toBe('/ws/ts_refactoring/app/SSR/descendant.ts');
      expect(navigated[0]?.line).toBe(4);

      // Toggle preview source pane
      comp.togglePreview();
      fixture.detectChanges();
      expect(comp.showPreview()).toBe(true);
      expect(comp.previewLines().length).toBeGreaterThan(0);
    });

    it('mounts TODO tool window tab inside the bottom dock', async () => {
      await TestBed.configureTestingModule({
        imports: [App],
      }).compileComponents();

      const fixture = TestBed.createComponent(App);
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      const app = fixture.componentInstance;
      expect(app.wb.bottomPrimaryTools.some((t) => t.id === 'todo' && t.label === 'TODO')).toBe(
        true,
      );
      app.activateBottomTool('todo');
      fixture.detectChanges();
      expect(app.layoutService.bottomDock().open).toBe(true);
      expect(app.layoutService.bottomDock().activeToolId).toBe('todo');
    });
  });

  describe('Editor Create JSDoc comments', () => {
    const sampleJs = [
      '/**',
      'function findAverage(a, b) {',
      '  let result = 0;',
      '  for (let i = 0; i < b; i++) {',
      '    result = result + a[i];',
      '  }',
      '  return result / b;',
      '}',
    ].join('\n');

    it('expands /** + Enter into a full WebStorm JSDoc stub with @param and @returns', () => {
      const edit = computeJsDocEnterAction(sampleJs, 1, 4, 'javaScript');
      expect(edit).not.toBeNull();
      expect(edit?.text).toBe(
        ['/**', ' * ', ' * @param a', ' * @param b', ' * @returns ', ' */'].join('\n'),
      );
      expect(edit?.nextCaret).toEqual({ line: 2, column: 4 });
    });

    it('handles TS generics, void return, constructors, arrow functions, and JSDoc Enter continuation', () => {
      const tsSource = [
        '  /**',
        '  public async fetchItems<T, U = string>(url: string, limit = 20): Promise<T[]> {',
        '    return [];',
        '  }',
      ].join('\n');
      const tsEdit = computeJsDocEnterAction(tsSource, 1, 6, 'typeScript');
      expect(tsEdit?.text).toBe(
        [
          '  /**',
          '   * ',
          '   * @template T',
          '   * @template U',
          '   * @param url',
          '   * @param limit',
          '   * @returns ',
          '   */',
        ].join('\n'),
      );
      expect(tsEdit?.nextCaret).toEqual({ line: 2, column: 6 });

      const voidFn = ['function logMsg(msg: string): void {', '  console.log(msg);', '}'].join(
        '\n',
      );
      const voidInsert = buildJsDocInsertionAtLine(voidFn, 'typeScript', 1);
      expect(voidInsert?.text).toContain('@param msg');
      expect(voidInsert?.text).not.toContain('@returns');

      const arrowFn = 'export const double = (x: number) => x * 2;';
      const arrowInsert = buildJsDocInsertionAtLine(arrowFn, 'typeScript', 1);
      expect(arrowInsert?.text).toContain('@param x');
      expect(arrowInsert?.text).toContain('@returns');

      // Continuation inside existing JSDoc comment
      const insideDoc = ['/**', ' * Summary line', ' */'].join('\n');
      const cont = computeJsDocEnterAction(insideDoc, 2, 16, 'javaScript');
      expect(cont?.text).toBe('\n * ');
      expect(cont?.nextCaret).toEqual({ line: 3, column: 4 });
    });

    it('provides Add JSDoc comment code action and @tag completions inside JSDoc blocks', () => {
      const bareJs = ['function findAverage(a, b) {', '  return a / b;', '}'].join('\n');
      const action = buildJsDocCodeAction(bareJs, 'javaScript', { line: 1, column: 10 });
      expect(action?.id).toBe('source.create-jsdoc');
      expect(action?.title).toBe('Add JSDoc comment');
      expect(action?.replacement?.text).toContain('@param a');
      expect(action?.replacement?.text).toContain('@param b');
      expect(action?.replacement?.text).toContain('@returns');

      // Already documented function does not offer duplicate action
      const documentedJs = [
        '/** Existing */',
        'function findAverage(a, b) {',
        '  return a / b;',
        '}',
      ].join('\n');
      expect(buildJsDocCodeAction(documentedJs, 'javaScript', { line: 2, column: 5 })).toBeNull();

      // JSDoc @tag completion inside /** ... */
      const docWithTag = ['/**', ' * @pa', ' */', 'function f(a) {}'].join('\n');
      const tags = buildJsDocTagCompletions(docWithTag, 'javaScript', { line: 2, column: 7 });
      expect(tags.map((t) => t.label)).toContain('@param');
      expect(tags[0]?.replaceStartCol).toBe(4);

      // Outside JSDoc returns empty
      expect(
        buildJsDocTagCompletions('const x = "@pa";', 'javaScript', { line: 1, column: 15 }),
      ).toEqual([]);
    });

    it('inserts JSDoc above active JS function via SuperEditorComponent.createJsDocAtCaret()', async () => {
      await TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
      }).compileComponents();

      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.detectChanges();
      await fixture.whenStable();

      const editor = fixture.componentInstance;
      const backend = TestBed.inject(EDITOR_BACKEND_API);
      await vi.waitFor(() => expect(editor.activeBufferId()).toBeTruthy());
      const buf = await editor.openFileAt(
        '/ws/Print_Chart.js',
        1,
        1,
        [
          'function findAverage(a, b) {',
          '  let result = 0;',
          '  for (let i = 0; i < b; i++) {',
          '    result = result + a[i];',
          '  }',
          '  return result / b;',
          '}',
        ].join('\n'),
      );
      fixture.detectChanges();

      const inserted = await editor.createJsDocAtCaret('primary');
      expect(inserted).toBe(true);

      const updated = await backend.getBufferText(buf.id);
      expect(
        updated.startsWith(
          '/**\n * \n * @param a\n * @param b\n * @returns \n */\nfunction findAverage',
        ),
      ).toBe(true);
      expect(editor.primaryFrame()?.caret).toEqual({ line: 2, column: 4 });
    });
  });

  describe('Syntax-colored right-side Minimap', () => {
    it('tokenizes lines into syntax-colored segments including keywords, strings, functions, comments, and TODOs', () => {
      const importRow = computeMinimapLineSegments(
        "import { highlightCode } from './syntax.js';",
        'javaScript',
      );
      expect(importRow.segments.some((s) => s.kind === 'keyword')).toBe(true);
      expect(importRow.segments.some((s) => s.kind === 'string')).toBe(true);

      const callRow = computeMinimapLineSegments(
        "  scrollProgress: document.getElementById('scroll-progress'),",
        'javaScript',
      );
      expect(callRow.segments.some((s) => s.kind === 'function')).toBe(true);
      expect(callRow.segments.some((s) => s.kind === 'string')).toBe(true);

      const blockStart = computeMinimapLineSegments('/* FIXME multiline', 'typeScript', false);
      expect(blockStart.nextInBlockComment).toBe(true);
      expect(blockStart.segments.every((s) => s.kind === 'todo')).toBe(true);

      const blockEnd = computeMinimapLineSegments(
        '   continuation */ const n = 42;',
        'typeScript',
        true,
      );
      expect(blockEnd.nextInBlockComment).toBe(false);
      expect(blockEnd.segments.some((s) => s.kind === 'comment')).toBe(true);
      expect(blockEnd.segments.some((s) => s.kind === 'keyword')).toBe(true);
      expect(blockEnd.segments.some((s) => s.kind === 'number')).toBe(true);

      const markerRow = computeMinimapLineSegments('// MARK: STATE', 'javaScript');
      expect(markerRow.segments).toEqual([{ startCol: 0, endCol: 14, kind: 'accent' }]);
    });

    it('resolves minimap colors directly from active Editor Color Scheme CSS variables', () => {
      const mockStyle = {
        color: '#222222',
        getPropertyValue: (name: string) =>
          ({
            '--syn-keyword': '#c678dd',
            '--syn-string': '#98c379',
            '--syn-number': '#d19a66',
            '--syn-type': '#e5c07b',
            '--syn-function': '#61afef',
            '--syn-property': '#e06c75',
            '--syn-comment': '#5c6370',
            '--syn-operator': '#56b6c2',
            '--ed-token-todo': '#0073bf',
            '--ed-text': '#abb2bf',
            '--dc-accent': '#528bff',
          })[name] ?? '',
      } as unknown as CSSStyleDeclaration;

      const palette = resolveMinimapPalette(mockStyle);
      expect(palette.keyword).toBe('#c678dd');
      expect(palette.string).toBe('#98c379');
      expect(palette.function).toBe('#61afef');
      expect(palette.comment).toBe('#5c6370');
      expect(palette.todo).toBe('#0073bf');
      expect(palette.plain).toBe('#abb2bf');
    });

    it('passes the active editor language to EditorMinimapComponent', async () => {
      await TestBed.configureTestingModule({
        imports: [SuperEditorComponent],
      }).compileComponents();

      const fixture = TestBed.createComponent(SuperEditorComponent);
      fixture.detectChanges();
      await fixture.whenStable();

      const editor = fixture.componentInstance;
      await vi.waitFor(() => expect(editor.activeBufferId()).toBeTruthy());
      editor.viewportWidthPx.set(900);
      editor.minimapEnabled.set(true);
      await editor.openFileAt(
        '/ws/app.js',
        1,
        1,
        "import { x } from './x.js';\nconst state = { ok: true };\n",
      );
      fixture.detectChanges();

      const minimapDe = fixture.debugElement.query(By.directive(EditorMinimapComponent));
      expect(minimapDe).toBeTruthy();
      expect((minimapDe.componentInstance as EditorMinimapComponent).language()).toBe('javaScript');
    });

    it('synchronizes minimap slider bounds with rendered code height for short and long files', () => {
      // Short file (113 lines, 33 visible rows, scrolled to line 81 inside a 650px viewport):
      // Rendered lines occupy 113 * 2.4 = 271.2px; slider must stay aligned over lines 81..113,
      // never jumping down into the empty area at the bottom of the 650px canvas.
      const shortAtBottom = computeMinimapLayout(113, 81, 33, 650);
      expect(shortAtBottom.useProportional).toBe(false);
      expect(shortAtBottom.contentHeightPx).toBeCloseTo(271.2, 1);
      expect(shortAtBottom.sliderTopPx).toBeCloseTo(2 + 80 * 2.4, 1);
      expect(shortAtBottom.sliderHeightPx).toBeCloseTo(33 * 2.4, 1);
      expect(shortAtBottom.sliderTopPx + shortAtBottom.sliderHeightPx).toBeCloseTo(
        shortAtBottom.topPadPx + shortAtBottom.contentHeightPx,
        1,
      );

      // Ultra-short file (12 lines inside 40-row editor): slider exactly covers all 12 rendered lines.
      const ultraShort = computeMinimapLayout(12, 1, 40, 650);
      expect(ultraShort.useProportional).toBe(false);
      expect(ultraShort.sliderTopPx).toBe(2);
      expect(ultraShort.sliderHeightPx).toBeCloseTo(12 * 2.4, 1);

      // Long file (5,000 lines): proportional mode spans the full usable canvas height.
      const longTop = computeMinimapLayout(5000, 1, 40, 650);
      expect(longTop.useProportional).toBe(true);
      expect(longTop.sliderTopPx).toBe(2);
      const longBottom = computeMinimapLayout(5000, 4961, 40, 650);
      expect(longBottom.sliderTopPx + longBottom.sliderHeightPx).toBeCloseTo(648, 1);
    });
  });

  describe('Git: Add to .gitignore with missing-file confirmation (WebStorm parity)', () => {
    it('exposes Add to .gitignore in Project Explorer, Tab, and Editor Git submenus', async () => {
      await TestBed.configureTestingModule({
        imports: [ProjectExplorerComponent],
      }).compileComponents();

      const fixture = TestBed.createComponent(ProjectExplorerComponent);
      fixture.detectChanges();

      const emitted: unknown[] = [];
      fixture.componentInstance.actionRequested.subscribe((ev) => emitted.push(ev));

      const fileRow = makeTreeRow({
        isDir: false,
        name: 'secrets.env',
        path: '/workspace/mein-haus/secrets.env',
        relativePath: 'secrets.env',
      });
      const fileMenu = fixture.componentInstance.buildContextMenuItems(fileRow);
      const gitSubmenu = fileMenu.find((m) => m.id === 'explorer.git');
      const addIgnoreItem = gitSubmenu?.children?.find(
        (c) => c.id === 'explorer.gitAddToGitignore',
      );
      expect(addIgnoreItem?.label).toBe('Add to .gitignore');
      expect(addIgnoreItem?.disabled).toBe(false);
      addIgnoreItem?.action?.();
      expect(emitted).toEqual([
        {
          kind: 'gitAddToGitignore',
          projectId: fileRow.projectId,
          node: fileRow.node,
        },
      ]);

      // Disabled for project root (depth === 0) and for .gitignore itself.
      const rootRow: FlatTreeRow = { ...fileRow, depth: 0 };
      const rootGit = fixture.componentInstance
        .buildContextMenuItems(rootRow)
        .find((m) => m.id === 'explorer.git');
      expect(rootGit?.children?.find((c) => c.id === 'explorer.gitAddToGitignore')?.disabled).toBe(
        true,
      );

      const gitignoreRow = makeTreeRow({
        isDir: false,
        name: '.gitignore',
        path: '/workspace/mein-haus/.gitignore',
        relativePath: '.gitignore',
      });
      const giGit = fixture.componentInstance
        .buildContextMenuItems(gitignoreRow)
        .find((m) => m.id === 'explorer.git');
      expect(giGit?.children?.find((c) => c.id === 'explorer.gitAddToGitignore')?.disabled).toBe(
        true,
      );

      // Editor Tab & Editor Git submenus also expose Add to .gitignore.
      const noop = () => undefined;
      const tabEmits: string[] = [];
      const tabMenu = buildTabContextMenu(
        {
          id: 'b1',
          title: 'secrets.env',
          path: '/workspace/mein-haus/secrets.env',
          language: 'plainText',
          dirty: false,
          lineCount: 1,
          lineEnding: 'lf',
          encoding: 'utf8',
          indentStyle: { useTabs: false, size: 2 },
        },
        {
          orderedBuffers: [],
          hasClosedTabs: false,
          isReadOnly: false,
          isTabPinned: () => false,
          hasFileTypeOverride: () => false,
          isTabIgnoredInFile: () => false,
          closeTab: noop,
          closeOtherTabs: noop,
          closeAllTabs: noop,
          closeTabsToLeft: noop,
          closeTabsToRight: noop,
          closeSavedTabs: noop,
          closeUnmodifiedTabs: noop,
          closeIgnoredTabs: noop,
          reopenClosedTab: noop,
          openSplitForTab: noop,
          splitAndMove: noop,
          pinTab: noop,
          toggleReadOnly: noop,
          openFileTypePicker: noop,
          revertFileTypeOverride: noop,
          toggleIgnoreFileForTab: noop,
          emitTabAction: noop,
          gitMenu: buildEditorGitSubmenu(
            { title: 'secrets.env', path: '/workspace/mein-haus/secrets.env' },
            {
              surface: 'tab',
              context: null,
              hasSelection: false,
              showInlineBlame: false,
              t: (key) => TestBed.inject(I18nService).t(key),
              toggleInlineBlame: noop,
              emit: (action, payload) => tabEmits.push(`${action}:${payload ?? ''}`),
            },
          ),
        },
      );
      // Without Git facts (no repository known) only the .gitignore entry stays available,
      // plus (Prompt 033) `Clone...` and the hosting submenu with its hints.
      expect(
        tabMenu
          .find((i) => i.id === 'tab.git')
          ?.children?.filter((c) => !c.disabled)
          .map((c) => c.id),
      ).toEqual(['tab.git.addToGitignore', 'tab.git.hosting', 'tab.git.clone']);
      const tabGitAdd = tabMenu
        .find((i) => i.id === 'tab.git')
        ?.children?.find((c) => c.id === 'tab.git.addToGitignore');
      expect(tabGitAdd?.label).toBe('Add to .gitignore');
      expect(tabGitAdd?.disabled).toBe(false);
      tabGitAdd?.action?.();
      expect(tabEmits).toEqual(['addToIgnoreFile:.gitignore']);

      let editorAddClicked = false;
      const edMenu = buildEditorContextMenu({
        openPeekDefinition: noop,
        openInlineRename: noop,
        toggleCodeActions: noop,
        cutSelection: noop,
        copySelection: noop,
        pasteFromClipboard: noop,
        openClipboardHistory: noop,
        foldAll: noop,
        unfoldAll: noop,
        gitMenu: buildEditorGitSubmenu(
          { title: 'secrets.env', path: '/workspace/mein-haus/secrets.env' },
          {
            surface: 'editor',
            context: null,
            hasSelection: false,
            showInlineBlame: false,
            t: (key) => TestBed.inject(I18nService).t(key),
            toggleInlineBlame: noop,
            emit: (action, payload) => {
              editorAddClicked = action === 'addToIgnoreFile' && payload === '.gitignore';
            },
          },
        ),
      });
      const edGitAdd = edMenu
        .find((i) => i.id === 'ed.git')
        ?.children?.find((c) => c.id === 'ed.git.addToGitignore');
      expect(edGitAdd?.label).toBe('Add to .gitignore');
      edGitAdd?.action?.();
      expect(editorAddClicked).toBe(true);
      // Prompt 036: without a Compare with Clipboard consumer the entry is not rendered.
      expect(edMenu.some((i) => i.id === 'ed.compareClip')).toBe(false);
    });

    it('appends directly when .gitignore exists and asks to create .gitignore when missing', async () => {
      await TestBed.configureTestingModule({
        imports: [App],
      }).compileComponents();

      const fixture = TestBed.createComponent(App);
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();

      const wb = fixture.componentInstance.wb;
      const root = wb.activeProjectRoot();
      const gitignorePath = `${root}/.gitignore`;

      // 1. Existing .gitignore: appends immediately without opening confirmation modal.
      await wb.requestAddToIgnoreFile(`${root}/secrets.env`, 'secrets.env', 'gitIgnore');
      expect(wb.pendingCreateIgnoreFile()).toBeNull();
      const afterAppend = await wb.explorerService.readCurrentFileContent(gitignorePath);
      expect(afterAppend).toContain('secrets.env\n');

      // 2. Missing .gitignore: opens confirmation modal instead of silently creating it.
      await wb.explorerService.deleteEntry(gitignorePath, true);
      expect(await wb.explorerService.readCurrentFileContent(gitignorePath)).toBeNull();

      await wb.requestAddToIgnoreFile(`${root}/tmp-cache`, 'tmp-cache', 'gitIgnore', {
        isDir: true,
      });
      const pending = wb.pendingCreateIgnoreFile();
      expect(pending).not.toBeNull();
      expect(pending?.ignoreFileName).toBe('.gitignore');
      expect(pending?.relativeTarget).toBe('tmp-cache/');
      expect(await wb.explorerService.readCurrentFileContent(gitignorePath)).toBeNull();

      // Cancel keeps .gitignore absent.
      wb.cancelCreateIgnoreFile();
      expect(wb.pendingCreateIgnoreFile()).toBeNull();
      expect(await wb.explorerService.readCurrentFileContent(gitignorePath)).toBeNull();

      // Re-trigger and confirm creates .gitignore with the directory entry.
      await wb.requestAddToIgnoreFile(`${root}/tmp-cache`, 'tmp-cache', 'gitIgnore', {
        isDir: true,
      });
      expect(wb.pendingCreateIgnoreFile()).not.toBeNull();
      await wb.confirmCreateIgnoreFile();
      expect(wb.pendingCreateIgnoreFile()).toBeNull();
      const createdContent = await wb.explorerService.readCurrentFileContent(gitignorePath);
      expect(createdContent).toBe('tmp-cache/\n');
    });
  });
});
