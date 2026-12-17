import { ComponentFixture, TestBed } from '@angular/core/testing';
import { EDITOR_BACKEND_API, EditorBackendApi } from '@dev-commander/super-editor';
import type { SuperEditorComponent } from '@dev-commander/super-editor/core';
import { vi } from 'vitest';
import { App } from './app';
import {
  EXTERNAL_FILE_CHANGE_SOURCE,
  ExternalFileChangeSource,
} from './workbench/ide-workbench.controller';

const FILE = 'dev-commander/package.json';
const DISK_V1 = '{\n  "name": "disk-v1"\n}';
const DISK_V2 = '{\n  "name": "disk-v2"\n}';
const TYPED = 'typed_meanwhile';

describe('External file sync: changes that arrive while a sync is running', () => {
  let fixture: ComponentFixture<App>;
  let app: App;
  let editor: SuperEditorComponent;
  let backend: EditorBackendApi;
  let bufferId: string;
  let disk: string;
  /** Runs after the disk content was read and before the sync receives it. */
  let afterDiskRead: () => Promise<void>;

  beforeEach(async () => {
    disk = DISK_V1;
    afterDiskRead = () => Promise.resolve();
    const source: ExternalFileChangeSource = {
      readDiskContent: async (path) => {
        if (path !== FILE) {
          return null;
        }
        const content = disk;
        await afterDiskRead();
        return content;
      },
    };
    await TestBed.configureTestingModule({
      imports: [App],
      providers: [{ provide: EXTERNAL_FILE_CHANGE_SOURCE, useValue: source }],
    }).compileComponents();

    fixture = TestBed.createComponent(App);
    app = fixture.componentInstance;
    app.layoutService.resetLayout();
    app.hideBottomPanel();
    await app.ngOnInit();
    fixture.detectChanges();
    editor = await app.wb.runtime.editorMounted;
    await editor.ready;
    await vi.waitFor(() => {
      fixture.detectChanges();
      expect(app.activeEditorBuffer()?.path).toBe(FILE);
    });
    bufferId = app.activeEditorBuffer()!.id;
    backend = TestBed.inject(EDITOR_BACKEND_API);
  });

  afterEach(() => {
    vi.restoreAllMocks();
    fixture.destroy();
  });

  it('picks up a change that is reported after the running sync has read the file', async () => {
    let reported: Promise<void> | undefined;
    afterDiskRead = async () => {
      if (!reported) {
        disk = DISK_V2;
        reported = app.syncOpenFilesWithDisk([FILE]);
      }
    };

    await app.syncOpenFilesWithDisk([FILE]);
    await reported;

    expect(await backend.getBufferText(bufferId)).toBe(DISK_V2);
  });

  it('lets a caller that arrives during a running sync wait for its own change', async () => {
    let textSeenByCaller: string | undefined;
    let reported: Promise<void> | undefined;
    afterDiskRead = async () => {
      if (!reported) {
        disk = DISK_V2;
        reported = app.syncOpenFilesWithDisk([FILE]).then(async () => {
          textSeenByCaller = await backend.getBufferText(bufferId);
        });
      }
    };

    await app.syncOpenFilesWithDisk([FILE]);
    await reported;

    expect(textSeenByCaller).toBe(DISK_V2);
  });

  it('still picks up a reported change when the running sync fails', async () => {
    let reported: Promise<void> | undefined;
    afterDiskRead = async () => {
      if (!reported) {
        disk = DISK_V2;
        reported = app.syncOpenFilesWithDisk([FILE]).catch(() => undefined);
        throw new Error('disk read failed');
      }
    };

    await expect(app.syncOpenFilesWithDisk([FILE])).rejects.toThrow('disk read failed');
    await reported;

    expect(await backend.getBufferText(bufferId)).toBe(DISK_V2);
  });

  it('asks instead of overwriting text typed while the file was read from disk', async () => {
    let typed = false;
    afterDiskRead = async () => {
      if (!typed) {
        typed = true;
        await editor.commitTextInput(TYPED);
      }
    };

    await app.syncOpenFilesWithDisk([FILE]);

    expect(await backend.getBufferText(bufferId)).toContain(TYPED);
    expect(app.externalFileConflict()?.bufferId).toBe(bufferId);
    expect(app.externalFileConflict()?.diskContent).toBe(DISK_V1);
  });

  it('does not ask about unsaved changes when the disk has not changed', async () => {
    await app.syncOpenFilesWithDisk([FILE]); // the buffer now holds what is on disk
    await editor.commitTextInput(TYPED);

    // A window focus checks every open file; the unsaved edit alone is no external change.
    await app.syncOpenFilesWithDisk();
    expect(app.externalFileConflict()).toBeNull();
    await app.syncOpenFilesWithDisk([FILE]);
    expect(app.externalFileConflict()).toBeNull();

    disk = DISK_V2;
    await app.syncOpenFilesWithDisk();
    expect(app.externalFileConflict()?.diskContent).toBe(DISK_V2);
  });

  it('does not ask on window focus about a file that was edited before its first disk check', async () => {
    await editor.commitTextInput(TYPED);

    await app.syncOpenFilesWithDisk();
    expect(app.externalFileConflict()).toBeNull();

    disk = DISK_V2;
    await app.syncOpenFilesWithDisk();
    expect(app.externalFileConflict()?.diskContent).toBe(DISK_V2);
  });

  it('forgets the known disk content when the editor saves the file itself', async () => {
    await app.syncOpenFilesWithDisk([FILE]);
    await editor.commitTextInput(TYPED);
    // The editor wrote the file: the disk now differs from what the last check saw, by design.
    disk = `${DISK_V1}${TYPED}`;
    app.wb.onEditorBufferSaved({ ...app.activeEditorBuffer()!, path: FILE });
    app.wb.runtime.recentSelfSaves.clear(); // as if the save were more than a moment ago
    await editor.commitTextInput(TYPED);

    await app.syncOpenFilesWithDisk();
    expect(app.externalFileConflict()).toBeNull();
  });

  it('keeps text typed at the moment the buffer is being reloaded', async () => {
    const reload = backend.reloadBuffer!.bind(backend);
    let typing: Promise<void> | undefined;
    vi.spyOn(backend, 'reloadBuffer').mockImplementation(async (id, text) => {
      typing = editor.commitTextInput(TYPED);
      // Room for the keystroke to reach the backend ahead of the reload, as over slow IPC.
      await new Promise((resolve) => setTimeout(resolve, 0));
      return reload(id, text);
    });

    await app.syncOpenFilesWithDisk([FILE]);
    await typing;

    const text = await backend.getBufferText(bufferId);
    expect(text).toContain('disk-v1');
    expect(text).toContain(TYPED);
  });
});
