import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import { ProjectExplorerComponent, ProjectExplorerService } from '@dev-commander/ide-workbench';
import {
  EDITOR_BACKEND_API,
  InMemoryEditorBackend,
  SuperEditorComponent,
  buildSafeHtmlPreview,
  buildSvgDataUri,
  isSafePreviewUrl,
  mountSanitizedHtml,
  renderMarkdownGfm,
  sanitizeSvgSource,
} from '@dev-commander/super-editor';
import { App } from './app';

describe('Prompt 046: P0 Security, XSS & Data-Loss Regression Suite', () => {
  beforeEach(() => {
    if (typeof globalThis.ResizeObserver === 'undefined') {
      class ResizeObserverStub {
        observe(): void {
          /* no-op */
        }
        unobserve(): void {
          /* no-op */
        }
        disconnect(): void {
          /* no-op */
        }
      }
      globalThis.ResizeObserver = ResizeObserverStub as unknown as typeof ResizeObserver;
    }
  });

  it('blocks control-char obfuscated URLs, data:image/svg+xml, nested scripts, and <Base> tags', () => {
    expect(isSafePreviewUrl('java\tscript:alert(1)')).toBe(false);
    expect(isSafePreviewUrl('java\nscript:alert(1)')).toBe(false);
    expect(isSafePreviewUrl('data:image/svg+xml;base64,PHN2Zz4=', true)).toBe(false);
    expect(isSafePreviewUrl('data:text/html,<script>alert(1)</script>', true)).toBe(false);
    expect(isSafePreviewUrl('https://angular.dev/guide')).toBe(true);
    expect(isSafePreviewUrl('data:image/png;base64,iVBORw0KGgo=', true)).toBe(true);

    const md = renderMarkdownGfm(
      '[bad](java\tscript:alert(1)) ![svg](data:image/svg+xml;base64,PHN2Zz4=)\n\n<script>alert(2)</script>',
    );
    const host = document.createElement('div');
    mountSanitizedHtml(host, md.html);
    expect(host.querySelector('script')).toBeNull();
    expect(host.innerHTML.toLowerCase()).not.toContain('javascript:');
    expect(host.innerHTML.toLowerCase()).not.toContain('data:image/svg+xml');

    const htmlDoc = buildSafeHtmlPreview(
      '<Base href="https://evil.example"><scr<script>ipt>alert(1)</script><a href="jAvA\tScRiPt:alert(2)" ONCLICK="evil()">click</a>',
    );
    expect(htmlDoc).toContain("script-src 'none'");
    expect(htmlDoc.toLowerCase()).not.toContain('<base');
    expect(htmlDoc.toLowerCase()).not.toContain('<script');
    expect(htmlDoc.toLowerCase()).not.toContain('onclick=');
    expect(htmlDoc.toLowerCase()).not.toContain('javascript:');
  });

  it('sanitizes nested-tag and entity-obfuscated SVG XSS payloads via DOM allowlist', () => {
    const nestedTagSvg =
      '<svg xmlns="http://www.w3.org/2000/svg"><scr<script>ipt>alert(1)</script></svg>';
    const cleanNested = sanitizeSvgSource(nestedTagSvg);
    expect(cleanNested.toLowerCase()).not.toContain('<script');
    expect(cleanNested.toLowerCase()).not.toContain('alert(');

    const evilSvg =
      '<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script><foreignObject><iframe></iframe></foreignObject><a href="&#x6a;avascript:alert(2)"><circle r="5" onload="alert(3)"/></a></svg>';
    const clean = sanitizeSvgSource(evilSvg);
    expect(clean.toLowerCase()).not.toContain('<script');
    expect(clean.toLowerCase()).not.toContain('foreignobject');
    expect(clean.toLowerCase()).not.toContain('onload');
    expect(clean.toLowerCase()).not.toContain('javascript:');
    expect(clean.toLowerCase()).toContain('<circle');
    expect(clean.match(/xmlns=/g)?.length).toBe(1);

    const uri = buildSvgDataUri(evilSvg);
    expect(decodeURIComponent(uri).toLowerCase()).not.toContain('alert(');
  });

  it('refuses saving truncated large-file previews or read-only buffers', async () => {
    const backend = new InMemoryEditorBackend();
    const large = await backend.createBuffer({
      title: 'huge.log',
      path: '/workspace/huge.log',
      text: 'partial 2mb preview',
      readOnly: true,
      truncated: true,
      largeFileWarning: 'Large file opened read-only',
    });

    expect(large.readOnly).toBe(true);
    expect(large.truncated).toBe(true);
    await expect(backend.saveBuffer(large.id)).rejects.toThrow(/truncated large-file preview/i);

    const locked = await backend.createBuffer({
      title: 'locked.ts',
      path: '/workspace/locked.ts',
      text: 'export const x = 1;',
      readOnly: true,
    });
    await expect(backend.saveBuffer(locked.id)).rejects.toThrow(/read-only/i);
  });

  it('requires explicit modal confirmation before deleting entries in ProjectExplorerComponent', async () => {
    await TestBed.configureTestingModule({
      imports: [ProjectExplorerComponent],
    }).compileComponents();

    const explorer = TestBed.inject(ProjectExplorerService);
    await explorer.initialize();
    const deleteSpy = vi.spyOn(explorer, 'deleteEntry');

    const fixture = TestBed.createComponent(ProjectExplorerComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const rows = explorer.visibleRows();
    const targetRow = rows.find((r) => r.depth > 0);
    expect(targetRow).toBeDefined();
    if (!targetRow) return;

    // Triggering Delete key opens confirmation modal instead of deleting immediately.
    const keyEvent = new KeyboardEvent('keydown', { key: 'Delete', cancelable: true });
    fixture.componentInstance.onRowKeydown(keyEvent, targetRow);
    expect(deleteSpy).not.toHaveBeenCalled();
    expect(fixture.componentInstance.pendingDelete()?.path).toBe(targetRow.node.path);
    expect(fixture.componentInstance.pendingDelete()?.permanent).toBe(false);

    // Cancelling closes the modal without deleting.
    fixture.componentInstance.cancelDeleteConfirmation();
    expect(fixture.componentInstance.pendingDelete()).toBeNull();
    expect(deleteSpy).not.toHaveBeenCalled();

    // Context menu "Delete Permanently" also requires confirmation.
    const menuItems = fixture.componentInstance.buildContextMenuItems(targetRow);
    const permItem = menuItems.find((i) => i.id === 'explorer.deletePermanent');
    expect(permItem).toBeDefined();
    permItem?.action?.();
    expect(deleteSpy).not.toHaveBeenCalled();
    expect(fixture.componentInstance.pendingDelete()?.permanent).toBe(true);

    // Confirming invokes explorer.deleteEntry with the chosen permanence mode.
    await fixture.componentInstance.confirmPendingDelete(false);
    expect(deleteSpy).toHaveBeenCalledWith(targetRow.node.path, false);
  });

  it('guards window beforeunload when editor has unsaved dirty buffers', async () => {
    await TestBed.configureTestingModule({
      imports: [App],
    }).compileComponents();

    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    // Clean state: beforeunload is not prevented.
    const cleanEvent = new Event('beforeunload', { cancelable: true }) as BeforeUnloadEvent;
    window.dispatchEvent(cleanEvent);
    expect(cleanEvent.defaultPrevented).toBe(false);

    // Dirty editor buffer: beforeunload must be prevented.
    const editorDe = fixture.debugElement.query(By.directive(SuperEditorComponent));
    expect(editorDe).toBeTruthy();
    const editor = editorDe.componentInstance as SuperEditorComponent;
    const editorBackend = TestBed.inject(EDITOR_BACKEND_API);
    // The initial buffer opens asynchronously; under a loaded runner it can lag behind whenStable().
    await vi.waitFor(() => expect(editor.activeBufferId()).toBeTruthy());
    const activeId = editor.activeBufferId();
    if (activeId) {
      await editorBackend.insertText(activeId, '// unsaved edit\n');
      await editor.selectBuffer(activeId);
      fixture.detectChanges();
      await fixture.whenStable();
      fixture.detectChanges();
      expect(fixture.componentInstance.hasDirtyBuffers()).toBe(true);

      const dirtyEvent = new Event('beforeunload', { cancelable: true }) as BeforeUnloadEvent;
      window.dispatchEvent(dirtyEvent);
      expect(dirtyEvent.defaultPrevented).toBe(true);
    }
  });
});
