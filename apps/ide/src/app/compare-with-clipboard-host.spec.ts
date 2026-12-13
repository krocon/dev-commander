import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import { CompareClipboardDialogComponent } from '@dev-commander/file-compare';
import { GIT_BACKEND_API, GitBackendApi } from '@dev-commander/git-browser/backend';
import { ProjectExplorerService } from '@dev-commander/ide-workbench';
import {
  CompareWithClipboardOutcome,
  EDITOR_BACKEND_API,
  EDITOR_SYSTEM_CLIPBOARD,
  InMemoryEditorBackend,
  SystemClipboardRead,
} from '@dev-commander/super-editor';
import { BUILTIN_ACTIONS } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from './app';
import { IdeBackendApi } from './core/backend/ide-backend.api';
import {
  CLIPBOARD_COMPARE_BUSY_DELAY_MS,
  shouldRunNativeMenuAction,
} from './workbench/services/workbench-clipboard-compare.service';

/** Prompt 036: Compare with Clipboard in the real IDE shell (host service, action, dialog). */

let clipboard: SystemClipboardRead = { kind: 'empty' };

async function bootIde() {
  const git = {
    getStatus: vi.fn(async () => ({
      branch: 'main',
      headHash: 'abc',
      detached: false,
      ahead: 0,
      behind: 0,
      hasConflicts: false,
      files: [],
    })),
    gutterDiffHunks: vi.fn(async () => []),
    blameFile: vi.fn(async () => []),
    listRemotes: vi.fn(async () => []),
    stashList: vi.fn(async () => []),
  } satisfies Partial<GitBackendApi>;
  const editorBackend = new InMemoryEditorBackend();
  const reads: string[] = [];
  TestBed.configureTestingModule({
    imports: [App],
    providers: [
      IdeBackendApi,
      { provide: EDITOR_BACKEND_API, useValue: editorBackend },
      { provide: GIT_BACKEND_API, useValue: git },
      {
        provide: EDITOR_SYSTEM_CLIPBOARD,
        useValue: {
          readSystemText: async () => {
            reads.push('read');
            return clipboard;
          },
        },
      },
    ],
  });
  const fixture = TestBed.createComponent(App);
  const app = fixture.componentInstance;
  const backend = TestBed.inject(IdeBackendApi);
  vi.spyOn(backend, 'watchWorkspaceFiles').mockResolvedValue();
  fixture.detectChanges();
  await app.wb.editorRef()?.ready;
  await TestBed.inject(ProjectExplorerService).initialize();
  const settle = async () => {
    for (let i = 0; i < 6; i++) {
      await new Promise((resolve) => setTimeout(resolve, 0));
      fixture.detectChanges();
      await fixture.whenStable();
    }
  };
  await settle();
  const toasts = vi.spyOn(app.wb.toastService, 'show');
  const dialog = () => fixture.debugElement.query(By.directive(CompareClipboardDialogComponent));
  return { fixture, app, settle, toasts, dialog, reads, editorBackend };
}

const TEXT: SystemClipboardRead = {
  kind: 'text',
  text: 'beta\nGAMMA\n',
  byteLen: 11,
  lineCount: 2,
  eol: 'lf',
};

describe('Prompt 036 - Compare with Clipboard host', () => {
  afterEach(() => {
    vi.restoreAllMocks();
    localStorage.clear();
    clipboard = { kind: 'empty' };
  });

  it('registers editor.compareWithClipboard without a default shortcut in the View category', () => {
    const def = BUILTIN_ACTIONS.find((a) => a.id === 'editor.compareWithClipboard');
    expect(def).toMatchObject({
      title: 'Compare with Clipboard',
      category: 'View',
      when: 'editor',
    });
    expect(def?.shortcuts).toEqual({});
  });

  it('the action opens the dialog for the selection and leaves the bottom-dock compare untouched', async () => {
    const ide = await bootIde();
    const wb = ide.app.wb;
    // A comparison already open in the shared bottom-dock slot.
    wb.openCustomDiff({
      leftLabel: 'HEAD',
      rightLabel: 'Local',
      leftContent: 'left side',
      rightContent: 'right side',
    });
    const slotBefore = {
      has: wb.hasCustomCompare(),
      left: wb.compareLeftContent(),
      right: wb.compareRightContent(),
      leftLabel: wb.compareLeftLabel(),
      rightLabel: wb.compareRightLabel(),
    };
    const editor = wb.editorRef()!;
    await editor.openFileAt('/tmp/project/b.ts', 1, 1, 'alpha\nbeta\ngamma\ndelta\n');
    await ide.settle();
    const id = editor.activeBufferId() as string;
    await ide.editorBackend.setSelection(id, { line: 2, column: 1 }, { line: 4, column: 1 });
    await editor.buffersSvc.refreshPrimaryFrame();
    clipboard = TEXT;

    await wb.actionCatalog.execute('editor.compareWithClipboard');
    await vi.waitFor(() => expect(wb.clipboardCompare.request()).not.toBeNull());
    await ide.settle();

    expect(wb.clipboardCompare.request()).toMatchObject({
      fileName: 'b.ts',
      filePath: '/tmp/project/b.ts',
      selection: true,
      startLine: 2,
      editor: { text: 'beta\ngamma\n', lineCount: 2, eol: 'lf' },
      clipboard: { text: 'beta\nGAMMA\n' },
    });
    expect(ide.dialog()).not.toBeNull();
    expect(ide.reads).toEqual(['read']);
    expect(ide.toasts).not.toHaveBeenCalled();

    const focus = vi.spyOn(editor, 'focusImeInput');
    ide.dialog().componentInstance.closed.emit();
    await ide.settle();
    expect(wb.clipboardCompare.request()).toBeNull();
    expect(ide.dialog()).toBeNull();
    expect(focus).toHaveBeenCalled();
    // Caret/selection unchanged, buffer not dirty, bottom-dock slot as before.
    const caret = editor.primaryFrame()?.carets[0];
    expect(caret?.anchor).toEqual({ line: 2, column: 1 });
    expect(caret?.head).toEqual({ line: 4, column: 1 });
    expect(editor.buffers().find((b) => b.id === id)?.dirty).toBe(false);
    expect({
      has: wb.hasCustomCompare(),
      left: wb.compareLeftContent(),
      right: wb.compareRightContent(),
      leftLabel: wb.compareLeftLabel(),
      rightLabel: wb.compareRightLabel(),
    }).toEqual(slotBefore);
  });

  it('the editor context menu offers the entry in the IDE and triggers the same flow', async () => {
    const ide = await bootIde();
    const editor = ide.app.wb.editorRef()!;
    await editor.openFileAt('/tmp/project/c.ts', 1, 1, 'one\n');
    await ide.settle();
    clipboard = { kind: 'text', text: 'one\n', byteLen: 4, lineCount: 1, eol: 'lf' };
    const entry = editor.menusTabsSvc
      .buildEditorContextMenuItems()
      .find((item) => item.id === 'ed.compareClip');
    expect(entry?.label).toBe('Compare with Clipboard');
    expect(ide.reads).toEqual([]);
    entry?.action?.();
    await vi.waitFor(() => expect(ide.app.wb.clipboardCompare.request()).not.toBeNull());
    expect(ide.app.wb.clipboardCompare.request()?.selection).toBe(false);
  });

  it('every problem case shows its toast and no dialog', async () => {
    const ide = await bootIde();
    const svc = ide.app.wb.clipboardCompare;
    const cases: [CompareWithClipboardOutcome, string, string | undefined][] = [
      [
        { kind: 'clipboardEmpty' },
        'The clipboard contains no text',
        'Copy some text first. Images and files cannot be compared.',
      ],
      [
        { kind: 'clipboardUnavailable', reason: 'occupied by another app', denied: false },
        'The clipboard could not be read',
        'occupied by another app',
      ],
      [
        { kind: 'clipboardUnavailable', reason: 'refused', denied: true },
        'Access to the clipboard was denied',
        'The system did not allow Dev Commander to read the clipboard. On macOS, allow it under System Settings > Privacy & Security > Paste from Other Apps, then try again.',
      ],
      [
        { kind: 'noTextBuffer' },
        'No text file is open in the editor',
        'Open a text file to compare it with the clipboard.',
      ],
      [
        { kind: 'tooLarge', side: 'editor', unit: 'bytes', size: 2_097_152, limit: 1_048_576 },
        'The editor text is too large to compare',
        '2,097,152 B (limit 1,048,576 B). Select a smaller section and try again.',
      ],
      [
        { kind: 'tooLarge', side: 'editor', unit: 'lines', size: 25_000, limit: 20_000 },
        'The editor text is too large to compare',
        '25,000 lines (limit 20,000). Select a smaller section and try again.',
      ],
      [
        { kind: 'tooLarge', side: 'clipboard', unit: 'bytes', size: 3_000_000, limit: 1_048_576 },
        'The clipboard text is too large to compare',
        '3,000,000 B (limit 1,048,576 B).',
      ],
      [
        { kind: 'failed', message: 'Unknown buffer buf-9' },
        'Compare with Clipboard failed',
        'Unknown buffer buf-9',
      ],
    ];
    for (const [outcome, title, detail] of cases) {
      ide.toasts.mockClear();
      svc.onOutcome(outcome);
      await ide.settle();
      expect(ide.toasts).toHaveBeenCalledTimes(1);
      expect(ide.toasts.mock.calls[0][0]).toBe(title);
      expect(ide.toasts.mock.calls[0][1]?.detail).toBe(detail);
      expect(svc.request()).toBeNull();
      expect(ide.dialog()).toBeNull();
    }
  });

  it('the action without a text buffer reports it honestly (no dialog, no clipboard read)', async () => {
    const ide = await bootIde();
    await ide.app.wb.editorRef()?.closeAllBuffers();
    await ide.settle();
    clipboard = TEXT;
    await ide.app.wb.actionCatalog.execute('editor.compareWithClipboard');
    await vi.waitFor(() => expect(ide.toasts).toHaveBeenCalled());
    expect(ide.toasts.mock.calls[0][0]).toBe('No text file is open in the editor');
    expect(ide.reads).toEqual([]);
    expect(ide.dialog()).toBeNull();
  });

  it('an empty clipboard ends in a toast through the real editor path', async () => {
    const ide = await bootIde();
    const editor = ide.app.wb.editorRef()!;
    await editor.openFileAt('/tmp/project/d.ts', 1, 1, 'x\n');
    await ide.settle();
    clipboard = { kind: 'empty' };
    await ide.app.wb.actionCatalog.execute('editor.compareWithClipboard');
    await vi.waitFor(() => expect(ide.toasts).toHaveBeenCalled());
    expect(ide.toasts.mock.calls[0][0]).toBe('The clipboard contains no text');
    expect(ide.dialog()).toBeNull();
  });

  it('shows a busy hint while a slow clipboard read runs and removes it with the outcome', async () => {
    const ide = await bootIde();
    const svc = ide.app.wb.clipboardCompare;
    const dismiss = vi.spyOn(ide.app.wb.toastService, 'dismiss');
    svc.onBusy(true);
    await new Promise((resolve) => setTimeout(resolve, CLIPBOARD_COMPARE_BUSY_DELAY_MS + 50));
    expect(ide.toasts).toHaveBeenCalledWith('Reading the clipboard...', {
      severity: 'info',
      durationMs: 0,
    });
    const id = ide.toasts.mock.results[0]?.value as number;
    svc.onBusy(false);
    expect(dismiss).toHaveBeenCalledWith(id);

    // A fast read never shows the hint.
    ide.toasts.mockClear();
    svc.onBusy(true);
    svc.onBusy(false);
    await new Promise((resolve) => setTimeout(resolve, CLIPBOARD_COMPARE_BUSY_DELAY_MS + 50));
    expect(ide.toasts).not.toHaveBeenCalled();
  });

  it('the editor reports busy around a slow clipboard read', async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    const ide = await bootIde();
    const editor = ide.app.wb.editorRef()!;
    await editor.openFileAt('/tmp/project/e.ts', 1, 1, 'x\n');
    await ide.settle();
    const busy: boolean[] = [];
    editor.compareWithClipboardBusy.subscribe((b) => busy.push(b));
    const original = TEXT;
    clipboard = original;
    const reader = TestBed.inject(EDITOR_SYSTEM_CLIPBOARD);
    vi.spyOn(reader, 'readSystemText').mockImplementation(async () => {
      await gate;
      return original;
    });
    const run = editor.compareWithClipboard();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(busy).toEqual([true]);
    release();
    await run;
    expect(busy).toEqual([true, false]);
  });

  it('the native menu reaches every window; only the focused one runs the clipboard compare', () => {
    expect(shouldRunNativeMenuAction('editor.compareWithClipboard', false)).toBe(false);
    expect(shouldRunNativeMenuAction('editor.compareWithClipboard', true)).toBe(true);
    // The other native menu entries keep their current behaviour.
    expect(shouldRunNativeMenuAction('view.toggleTerminal', false)).toBe(true);
  });
});
