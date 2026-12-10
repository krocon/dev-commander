import { TestBed } from '@angular/core/testing';
import {
  EDITOR_BACKEND_API,
  EditorImageMetrics,
  EditorImageViewerComponent,
  InMemoryEditorBackend,
  SuperEditorComponent,
  formatImageByteSize,
  imageFormatLabel,
  isRasterImagePath,
} from '@dev-commander/super-editor';
import { TauriEditorBackend } from '@dev-commander/tauri-adapters/editor';
import { resolveFileIcon } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';

// Valid 1x1 transparent PNG data URI for deterministic tests.
const SAMPLE_PNG_BASE64 =
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=';
const SAMPLE_PNG_DATA_URL = `data:image/png;base64,${SAMPLE_PNG_BASE64}`;
const SAMPLE_WEBP_DATA_URL =
  'data:image/webp;base64,UklGRh4AAABXRUJQVlA4TBEAAAAvAAAAAAfQ//73v/+BiOh/AAA=';

describe('Image Viewer & Binary Image Protection', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('detects all common raster image extensions and formats labels and file sizes', () => {
    for (const file of [
      '/proj/public/favicon.png',
      '/proj/assets/HERO.WEBP',
      '/proj/img/photo.jpg',
      '/proj/img/photo.jpeg',
      '/proj/img/anim.gif',
      '/proj/img/sprite.bmp',
      '/proj/public/app.ico',
      '/proj/public/cursor.cur',
      '/proj/img/banner.avif',
      '/proj/img/scan.tif',
      '/proj/img/scan.tiff',
      '/proj/img/shot.heic',
      '/proj/img/shot.heif',
      '/proj/img/render.jxl',
      '/proj/img/anim.apng',
    ]) {
      expect(isRasterImagePath(file), file).toBe(true);
      expect(resolveFileIcon(file, false).icon, file).toBe('file-image');
    }

    // SVG stays on the editable SVG studio; regular code/text files are never treated as raster images.
    for (const nonRaster of [
      '/proj/logo.svg',
      '/proj/src/main.ts',
      '/proj/README.md',
      '/proj/Makefile',
      '',
      null,
    ]) {
      expect(isRasterImagePath(nonRaster), String(nonRaster)).toBe(false);
    }

    expect(imageFormatLabel('favicon.png', 'image/png')).toBe('PNG');
    expect(imageFormatLabel('hero.webp', 'image/webp')).toBe('WebP');
    expect(imageFormatLabel('photo.jpg', 'image/jpeg')).toBe('JPEG');
    expect(imageFormatLabel('anim.gif', null)).toBe('GIF');
    expect(imageFormatLabel('banner.avif', null)).toBe('AVIF');
    expect(imageFormatLabel('render.jxl', null)).toBe('JPEG XL');

    expect(formatImageByteSize(512)).toBe('512 B');
    expect(formatImageByteSize(2048)).toBe('2.0 KB');
    expect(formatImageByteSize(1.5 * 1024 * 1024)).toBe('1.50 MB');
  });

  it('renders EditorImageViewerComponent with zoom, fit, 1:1, rotation, backdrop, pixel grid, and error fallback', async () => {
    const emissions: EditorImageMetrics[] = [];
    TestBed.configureTestingModule({ imports: [EditorImageViewerComponent] });
    const fixture = TestBed.createComponent(EditorImageViewerComponent);
    const cmp = fixture.componentInstance;
    cmp.metricsChange.subscribe((m) => emissions.push(m));

    let loadCalls = 0;
    fixture.componentRef.setInput('filePath', '/proj/public/favicon.png');
    fixture.componentRef.setInput('fileName', 'favicon.png');
    fixture.componentRef.setInput('assetLoader', async () => {
      loadCalls += 1;
      return {
        dataUrl: SAMPLE_PNG_DATA_URL,
        mime: 'image/png',
        byteLen: 4096,
      };
    });
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    const img = host.querySelector<HTMLImageElement>('img.img-preview-img');
    expect(img).not.toBeNull();
    expect(img?.getAttribute('alt')).toBe('favicon.png');
    expect(loadCalls).toBe(1);

    // Simulate browser image load event to populate natural dimensions.
    Object.defineProperty(img, 'naturalWidth', { value: 64, configurable: true });
    Object.defineProperty(img, 'naturalHeight', { value: 64, configurable: true });
    img?.dispatchEvent(new Event('load'));
    fixture.detectChanges();

    expect(host.textContent).toContain('PNG');
    expect(host.textContent).toContain('64 x 64 px');
    expect(host.textContent).toContain('1:1');
    expect(host.textContent).toContain('4.0 KB');

    // Zoom in/out, 1:1, Fit, Rotate, Backdrop, Pixelated, Grid controls work cleanly.
    cmp.zoomIn();
    fixture.detectChanges();
    expect(cmp.fitMode()).toBe(false);
    expect(cmp.zoomPct()).toBeGreaterThan(100);

    cmp.actualSize();
    fixture.detectChanges();
    expect(cmp.zoomPct()).toBe(100);
    expect(cmp.fitMode()).toBe(false);

    cmp.fitToView();
    fixture.detectChanges();
    expect(cmp.fitMode()).toBe(true);

    cmp.rotateRight();
    fixture.detectChanges();
    expect(cmp.rotationDeg()).toBe(90);

    cmp.backdrop.set('dark');
    cmp.pixelated.set(true);
    cmp.showPixelGrid.set(true);
    fixture.detectChanges();
    expect(host.querySelector('.img-stage')?.getAttribute('data-backdrop')).toBe('dark');
    expect(host.querySelector('img.img-preview-img')?.classList.contains('pixelated')).toBe(true);
    expect(host.querySelector('.img-stage')?.classList.contains('with-grid')).toBe(true);

    // Reload invokes the asset loader again.
    cmp.reloadImage();
    await new Promise((resolve) => setTimeout(resolve, 0));
    fixture.detectChanges();
    expect(loadCalls).toBe(2);

    // Error state displays a clear alert instead of binary characters.
    fixture.componentRef.setInput('assetLoader', async () => {
      throw new Error('File is not a supported image format');
    });
    fixture.componentRef.setInput('filePath', '/proj/public/corrupt.webp');
    fixture.componentRef.setInput('fileName', 'corrupt.webp');
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 0));
    fixture.detectChanges();

    expect(host.querySelector('img.img-preview-img')).toBeNull();
    expect(host.querySelector('[role="alert"]')?.textContent).toContain(
      'File is not a supported image format',
    );
    expect(emissions.length).toBeGreaterThan(0);
  });

  it('renders raster images in SuperEditorComponent instead of text bytes and hides code-only controls', async () => {
    const backend = new InMemoryEditorBackend();
    backend.registerImageAsset('/proj/public/favicon.png', {
      dataUrl: SAMPLE_PNG_DATA_URL,
      mime: 'image/png',
      byteLen: 1536,
    });
    backend.registerImageAsset('/proj/public/hero.webp', {
      dataUrl: SAMPLE_WEBP_DATA_URL,
      mime: 'image/webp',
      byteLen: 8192,
    });

    TestBed.configureTestingModule({
      imports: [SuperEditorComponent],
      providers: [{ provide: EDITOR_BACKEND_API, useValue: backend }],
    });
    const fixture = TestBed.createComponent(SuperEditorComponent);
    const editor = fixture.componentInstance;
    fixture.detectChanges();
    await editor.ready;

    await editor.openFileAt('/proj/public/favicon.png');
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    expect(editor.isImageActiveBuffer()).toBe(true);
    expect(host.querySelector('dc-editor-image-viewer')).not.toBeNull();
    expect(host.querySelector('#se-primary-viewport')).toBeNull();
    // No spurious read-only unlock banner and no text Find button on image tabs.
    expect(host.textContent).not.toContain('read-only mode to prevent data loss');
    expect(host.querySelector('[aria-label="Toggle Find and Replace"]')).toBeNull();

    // Opening Find on an image tab is a safe no-op, and toggling read-only keeps it locked.
    await editor.openFind(false);
    expect(editor.findOpen()).toBe(false);
    editor.toggleReadOnly();
    expect(editor.readOnly()).toBe(true);
    expect(await editor.saveActiveBuffer()).toBeNull();

    // Switching to another image format (WebP) updates the viewer cleanly.
    await editor.openFileAt('/proj/public/hero.webp');
    fixture.detectChanges();
    await new Promise((resolve) => setTimeout(resolve, 0));
    fixture.detectChanges();
    expect(host.querySelector('dc-editor-image-viewer')?.textContent).toContain('WebP');

    // Switching to a regular code file restores the text editor viewport.
    await editor.openFileAt('/proj/src/app.ts', 1, 1, 'export const ok = true;\n');
    fixture.detectChanges();
    expect(editor.isImageActiveBuffer()).toBe(false);
    expect(host.querySelector('dc-editor-image-viewer')).toBeNull();
    expect(host.querySelector('#se-primary-viewport')).not.toBeNull();
  });

  it('wires TauriEditorBackend.readImageAsset to the read_image_file IPC command', async () => {
    const g = globalThis as unknown as {
      __TAURI_INTERNALS__?: {
        invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>;
      };
    };
    const prev = g.__TAURI_INTERNALS__;
    const invokeSpy = vi.fn(async (cmd: string) => {
      if (cmd === 'read_image_file') {
        return {
          mime: 'image/png',
          dataBase64: SAMPLE_PNG_BASE64,
          byteLen: 68,
        };
      }
      throw new Error(`unexpected command: ${cmd}`);
    });
    g.__TAURI_INTERNALS__ = { invoke: invokeSpy };
    try {
      const adapter = new TauriEditorBackend();
      const asset = await adapter.readImageAsset('/proj/public/favicon.png');
      expect(invokeSpy).toHaveBeenCalledWith(
        'read_image_file',
        { path: '/proj/public/favicon.png' },
        undefined,
      );
      expect(asset).toEqual({
        dataUrl: SAMPLE_PNG_DATA_URL,
        mime: 'image/png',
        byteLen: 68,
      });
    } finally {
      if (prev === undefined) {
        delete g.__TAURI_INTERNALS__;
      } else {
        g.__TAURI_INTERNALS__ = prev;
      }
    }
  });

  it('shows image status metadata in the IDE status bar instead of Windows-1252 / Plain Text', async () => {
    const editorBackend = new InMemoryEditorBackend();
    editorBackend.registerImageAsset('/workspace/public/favicon.png', {
      dataUrl: SAMPLE_PNG_DATA_URL,
      mime: 'image/png',
      byteLen: 2048,
    });

    TestBed.configureTestingModule({
      imports: [App],
      providers: [IdeBackendApi, { provide: EDITOR_BACKEND_API, useValue: editorBackend }],
    });
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    fixture.detectChanges();
    const editor = app.wb.editorRef();
    await editor?.ready;

    const pullDiagSpy = vi.spyOn(app.wb.lspService, 'pullDiagnostics');
    const docSymSpy = vi.spyOn(app.wb.lspService, 'requestDocumentSymbols');
    await editor?.openFileAt('/workspace/public/favicon.png');
    fixture.detectChanges();
    await fixture.whenStable();
    await new Promise((resolve) => setTimeout(resolve, 0));
    fixture.detectChanges();

    expect(app.wb.activeBufferIsImage()).toBe(true);
    expect(app.wb.activeFileDisplayLanguage()).toBe('PNG Image');
    // Binary images must never be pushed to LSP queries.
    expect(pullDiagSpy).not.toHaveBeenCalledWith('/workspace/public/favicon.png');
    expect(docSymSpy).not.toHaveBeenCalledWith('/workspace/public/favicon.png');

    const statusBar = (fixture.nativeElement as HTMLElement).querySelector('footer.status-bar');
    expect(statusBar?.textContent).toContain('PNG Image');
    expect(statusBar?.textContent).not.toContain('Plain Text');
    expect(statusBar?.textContent).not.toContain('Windows-1252');
  });
});
