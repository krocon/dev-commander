import { TestBed } from '@angular/core/testing';
import {
  EDITOR_BACKEND_API,
  InMemoryEditorBackend,
  binaryFileCategoryLabel,
  extractBinaryErrorMessage,
  isUnsupportedBinaryError,
  isUnsupportedBinaryPath,
} from '@dev-commander/super-editor';
import { ToastService } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';

describe('Unsupported Binary File Guard', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('classifies non-displayable binary extensions while allowing images, SVG, and TypeScript/text', () => {
    for (const blocked of [
      '/workspace/media/video.webm',
      '/workspace/media/CLIP.MP4',
      '/workspace/media/demo.mov',
      '/workspace/media/movie.mkv',
      '/workspace/audio/track.mp3',
      '/workspace/dist/bundle.zip',
      '/workspace/docs/manual.pdf',
      '/workspace/pkg/engine.wasm',
      '/workspace/data/app.sqlite',
      '/workspace/out/installer.dmg',
    ]) {
      expect(isUnsupportedBinaryPath(blocked), blocked).toBe(true);
    }

    for (const allowed of [
      '/workspace/public/favicon.png',
      '/workspace/public/hero.webp',
      '/workspace/assets/logo.svg',
      '/workspace/src/app.ts',
      '/workspace/src/entry.mts',
      '/workspace/src/legacy.cts',
      '/workspace/src/main.rs',
      '/workspace/README.md',
      '/workspace/Makefile',
      '',
      null,
    ]) {
      expect(isUnsupportedBinaryPath(allowed), String(allowed)).toBe(false);
    }

    expect(binaryFileCategoryLabel('video.webm')).toBe('WEBM Video');
    expect(binaryFileCategoryLabel('movie.mp4')).toBe('MP4 Video');
    expect(binaryFileCategoryLabel('track.mp3')).toBe('MP3 Audio');
    expect(binaryFileCategoryLabel('archive.zip')).toBe('ZIP Archive');
    expect(binaryFileCategoryLabel('manual.pdf')).toBe('PDF Document');
    expect(binaryFileCategoryLabel('app.sqlite')).toBe('SQLITE Database');
    expect(binaryFileCategoryLabel('engine.wasm')).toBe('WASM Binary');
    expect(binaryFileCategoryLabel('compiled-tool')).toBe('Binary File');

    expect(
      isUnsupportedBinaryError({
        code: 'invalidInput',
        message: "Binary file 'compiled-tool' (18.4 MB) cannot be displayed in the editor",
      }),
    ).toBe(true);
    expect(
      extractBinaryErrorMessage({
        code: 'invalidInput',
        message: "Binary file 'compiled-tool' (18.4 MB) cannot be displayed in the editor",
      }),
    ).toContain('18.4 MB');
    expect(isUnsupportedBinaryError(new Error('File not found'))).toBe(false);
  });

  it('rejects unsupported binary paths in InMemoryEditorBackend without adding a buffer', async () => {
    const backend = new InMemoryEditorBackend();
    await expect(backend.openBuffer('/workspace/video.webm')).rejects.toThrow(
      /cannot be displayed in the editor/i,
    );
    await expect(backend.openBuffer('/workspace/movie.mp4')).rejects.toThrow(
      /cannot be displayed in the editor/i,
    );
    expect(await backend.listBuffers()).toHaveLength(0);
  });

  it('blocks opening webm/mp4 and backend-sniffed binaries from Explorer and right split with an info toast', async () => {
    const editorBackend = new InMemoryEditorBackend();
    TestBed.configureTestingModule({
      imports: [App],
      providers: [IdeBackendApi, { provide: EDITOR_BACKEND_API, useValue: editorBackend }],
    });
    const fixture = TestBed.createComponent(App);
    const app = fixture.componentInstance;
    fixture.detectChanges();
    const editor = app.wb.editorRef();
    await editor?.ready;
    expect(editor).toBeTruthy();

    const toastService = TestBed.inject(ToastService);
    const toastSpy = vi.spyOn(toastService, 'show');
    const initialBufferIds = editor!.buffers().map((b) => b.id);
    const initialActiveId = editor!.activeBufferId();

    app.wb.onExplorerFileOpened({
      name: 'video.webm',
      path: '/workspace/video.webm',
      relativePath: 'video.webm',
      isDir: false,
      isSymlink: false,
      size: 45_000_000,
      fileKind: 'binary',
      extension: 'webm',
      isHidden: false,
      isIgnored: false,
      isExcluded: false,
      directoryMark: null,
      hasChildren: false,
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    fixture.detectChanges();

    expect(editor!.buffers().map((b) => b.id)).toEqual(initialBufferIds);
    expect(editor!.activeBufferId()).toBe(initialActiveId);
    expect(toastSpy).toHaveBeenCalledWith(
      "Binary file 'video.webm' cannot be displayed in the editor",
      expect.objectContaining({ severity: 'info' }),
    );
    expect(app.wb.lastRunMessage()).toContain('Skipped binary file video.webm');

    // Opening a binary file in the right split must also be blocked cleanly.
    toastSpy.mockClear();
    await app.wb.openFileInRightSplit('/workspace/recording.mp4', 'recording.mp4');
    fixture.detectChanges();
    expect(editor!.splitEnabled()).toBe(false);
    expect(editor!.buffers().map((b) => b.id)).toEqual(initialBufferIds);
    expect(toastSpy).toHaveBeenCalledWith(
      "Binary file 'recording.mp4' cannot be displayed in the editor",
      expect.objectContaining({ severity: 'info' }),
    );

    // An extensionless binary file rejected by Rust content sniffing produces the same clean info toast.
    toastSpy.mockClear();
    const openSpy = vi.spyOn(editorBackend, 'openBuffer').mockRejectedValueOnce({
      code: 'invalidInput',
      message: "Binary file 'compiled-tool' (12.5 MB) cannot be displayed in the editor",
    });
    app.wb.onExplorerFileOpened({
      name: 'compiled-tool',
      path: '/workspace/bin/compiled-tool',
      relativePath: 'bin/compiled-tool',
      isDir: false,
      isSymlink: false,
      size: 13_107_200,
      fileKind: 'binary',
      extension: null,
      isHidden: false,
      isIgnored: false,
      isExcluded: false,
      directoryMark: null,
      hasChildren: false,
    });
    await new Promise((resolve) => setTimeout(resolve, 0));
    fixture.detectChanges();

    expect(openSpy).toHaveBeenCalledWith('/workspace/bin/compiled-tool', undefined);
    expect(editor!.buffers().map((b) => b.id)).toEqual(initialBufferIds);
    expect(toastSpy).toHaveBeenCalledWith(
      "Binary file 'compiled-tool' cannot be displayed in the editor",
      expect.objectContaining({
        severity: 'info',
        detail: "Binary file 'compiled-tool' (12.5 MB) cannot be displayed in the editor",
      }),
    );
  });
});
