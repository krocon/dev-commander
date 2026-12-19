import { TestBed } from '@angular/core/testing';
import { By } from '@angular/platform-browser';
import { CompareClipboardDialogComponent } from '@dev-commander/file-compare';
import { GIT_BACKEND_API, GitBackendApi } from '@dev-commander/git-browser/backend';
import { ProjectExplorerService } from '@dev-commander/ide-workbench';
import {
  CompareApplyError,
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
import { CLIPBOARD_COMPARE_BUSY_DELAY_MS } from './workbench/services/workbench-clipboard-compare.service';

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

  it('Prompt 037: applies edited selection to editor with 1-step Undo, marks dirty, and uses updated revision on 2nd Apply', async () => {
    const ide = await bootIde();
    const wb = ide.app.wb;
    const editor = wb.editorRef()!;
    await editor.openFileAt('/tmp/project/apply.ts', 1, 1, 'alpha\nbeta\ngamma\ndelta\n');
    await ide.settle();
    const id = editor.activeBufferId() as string;
    await ide.editorBackend.setSelection(id, { line: 2, column: 1 }, { line: 4, column: 1 });
    await editor.buffersSvc.refreshPrimaryFrame();
    clipboard = {
      kind: 'text',
      text: 'BETA\nGAMMA\n',
      byteLen: 11,
      lineCount: 2,
      eol: 'lf',
    };

    await wb.actionCatalog.execute('editor.compareWithClipboard');
    await vi.waitFor(() => expect(ide.dialog()).not.toBeNull());
    await ide.settle();

    const dlgEl = ide.dialog().nativeElement as HTMLElement;
    const hunkBtn = dlgEl.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!;
    hunkBtn.click();
    await ide.settle();

    // Editor buffer is STILL untouched until explicit Apply to Editor.
    expect(await ide.editorBackend.getBufferText(id)).toBe('alpha\nbeta\ngamma\ndelta\n');
    expect(editor.buffers().find((b) => b.id === id)?.dirty).toBe(false);

    // Click Apply to Editor -> updates editor buffer, marks tab dirty, dialog stays open.
    dlgEl.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.click();
    await ide.settle();
    expect(await ide.editorBackend.getBufferText(id)).toBe('alpha\nBETA\nGAMMA\ndelta\n');
    expect(editor.buffers().find((b) => b.id === id)?.dirty).toBe(true);
    expect(ide.dialog()).not.toBeNull();
    expect(dlgEl.querySelector('[data-testid="ccd-stale-banner"]')).toBeNull();

    // Second edit inside the open dialog + Apply to Editor succeeds using the new revision.
    dlgEl.querySelector<HTMLButtonElement>('button[aria-label="Edit right line 1"]')!.click();
    await ide.settle();
    const input = dlgEl.querySelector<HTMLInputElement>('input.dc-fc-inline-input')!;
    input.value = 'BETA_2';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await ide.settle();
    dlgEl.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.click();
    await ide.settle();
    expect(await ide.editorBackend.getBufferText(id)).toBe('alpha\nBETA_2\nGAMMA\ndelta\n');

    // Close dialog and undo once per Apply (each Apply is exactly 1 undo step).
    dlgEl.querySelector<HTMLButtonElement>('[data-testid="ccd-close-btn"]')!.click();
    await ide.settle();
    expect(ide.dialog()).toBeNull();

    await ide.editorBackend.undo(id);
    expect(await ide.editorBackend.getBufferText(id)).toBe('alpha\nBETA\nGAMMA\ndelta\n');
    await ide.editorBackend.undo(id);
    expect(await ide.editorBackend.getBufferText(id)).toBe('alpha\nbeta\ngamma\ndelta\n');
  });

  it('Prompt 037: live staleness on reload + Refresh without re-reading system clipboard + Jump to Source', async () => {
    const ide = await bootIde();
    const wb = ide.app.wb;
    const editor = wb.editorRef()!;
    await editor.openFileAt('/tmp/project/stale.ts', 1, 1, 'line1\nline2\nline3\nline4\n');
    await ide.settle();
    const id = editor.activeBufferId() as string;
    clipboard = {
      kind: 'text',
      text: 'line1\nLINE_TWO\nline3\nline4\n',
      byteLen: 27,
      lineCount: 4,
      eol: 'lf',
    };

    await wb.actionCatalog.execute('editor.compareWithClipboard');
    await vi.waitFor(() => expect(ide.dialog()).not.toBeNull());
    await ide.settle();
    expect(ide.reads).toEqual(['read']);

    // Simulate external disk reload updating the buffer + frame revision (zero polling).
    await ide.editorBackend.reloadBuffer(id, 'line1\nexternal\nline3\nline4\n');
    await editor.buffersSvc.refreshPrimaryFrame();
    await ide.settle();

    const dlgEl = ide.dialog().nativeElement as HTMLElement;
    expect(dlgEl.querySelector('[data-testid="ccd-stale-banner"]')).not.toBeNull();
    expect(dlgEl.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.disabled).toBe(
      true,
    );

    // Whole-doc Refresh reloads latest editor text WITHOUT reading system clipboard again.
    dlgEl.querySelector<HTMLButtonElement>('[data-testid="ccd-refresh-btn"]')!.click();
    await ide.settle();
    expect(ide.reads).toEqual(['read']);
    expect(dlgEl.querySelector('[data-testid="ccd-stale-banner"]')).toBeNull();
    expect(dlgEl.querySelectorAll('.dc-fc-sbs-body .dc-fc-pane')[1]?.textContent).toContain(
      'external',
    );

    // Jump to Source (F4) closes dialog and positions editor caret at line 2 (active diff hunk).
    const fcHost = dlgEl.querySelector('dc-file-compare') as HTMLElement;
    fcHost.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'F4', bubbles: true, cancelable: true }),
    );
    await ide.settle();
    expect(ide.dialog()).toBeNull();
    expect(editor.primaryFrame()?.caret.line).toBe(2);
  });

  it('Prompt 037: locks dialog when buffer becomes read-only or is closed while open', async () => {
    const ide = await bootIde();
    const wb = ide.app.wb;
    const editor = wb.editorRef()!;
    await editor.openFileAt('/tmp/project/lock.ts', 1, 1, 'a\nb\n');
    await ide.settle();
    const id = editor.activeBufferId() as string;
    clipboard = { kind: 'text', text: 'a\nB\n', byteLen: 4, lineCount: 2, eol: 'lf' };

    await wb.actionCatalog.execute('editor.compareWithClipboard');
    await vi.waitFor(() => expect(ide.dialog()).not.toBeNull());
    await ide.settle();

    // Toggle buffer read-only while open -> lock banner appears with read-only reason.
    await ide.editorBackend.setReadOnly(id, true);
    await editor.buffersSvc.refreshPrimaryFrame();
    await ide.settle();
    const dlgEl = ide.dialog().nativeElement as HTMLElement;
    expect(dlgEl.querySelector('[data-testid="ccd-lock-banner"]')?.textContent).toContain(
      'locked as read-only',
    );

    // Close the buffer while open -> lock banner reports buffer closed.
    await editor.closeAllBuffers();
    await ide.settle();
    expect(dlgEl.querySelector('[data-testid="ccd-lock-banner"]')?.textContent).toContain(
      'closed in the editor',
    );
  });

  it('W1: Refresh after backend revision conflict updates editor liveFrame so stale banner clears and Apply succeeds with N+1', async () => {
    const ide = await bootIde();
    const wb = ide.app.wb;
    const editor = wb.editorRef()!;
    await editor.openFileAt('/tmp/project/conflict-refresh.ts', 1, 1, 'alpha\nbeta\ngamma\n');
    await ide.settle();
    const id = editor.activeBufferId() as string;
    const revN = editor.primaryFrame()?.documentRevision ?? 0;
    clipboard = {
      kind: 'text',
      text: 'alpha\nCLIPBOARD_LINE\ngamma\n',
      byteLen: 27,
      lineCount: 3,
      eol: 'lf',
    };

    await wb.actionCatalog.execute('editor.compareWithClipboard');
    await vi.waitFor(() => expect(ide.dialog()).not.toBeNull());
    await ide.settle();

    // Mutate backend to revision N+1 WITHOUT updating editor.primaryFrame() (simulating race).
    await ide.editorBackend.reloadBuffer(id, 'alpha\nexternal_v2\ngamma\n');
    expect(editor.primaryFrame()?.documentRevision).toBe(revN);

    const dlgEl = ide.dialog().nativeElement as HTMLElement;
    dlgEl.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
    await ide.settle();

    // Apply fails with conflict -> role="alert" stale banner appears while liveFrame is still at N.
    dlgEl.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.click();
    await ide.settle();
    expect(dlgEl.querySelector('[data-testid="ccd-stale-banner"]')?.getAttribute('role')).toBe(
      'alert',
    );
    expect(editor.primaryFrame()?.documentRevision).toBe(revN);

    // Click Refresh (confirm discard) -> liveFrame refreshes to N+1 and stale banner clears!
    dlgEl.querySelector<HTMLButtonElement>('[data-testid="ccd-refresh-btn"]')!.click();
    await ide.settle();
    dlgEl.querySelector<HTMLButtonElement>('[data-testid="ccd-discard-confirm"]')!.click();
    await ide.settle();
    expect(editor.primaryFrame()?.documentRevision).toBe(revN + 1);
    expect(wb.clipboardCompare.liveRevision()).toBe(revN + 1);
    expect(dlgEl.querySelector('[data-testid="ccd-stale-banner"]')).toBeNull();

    // Subsequent Apply to Editor succeeds against revision N+1 and writes to the editor.
    dlgEl.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
    await ide.settle();
    const applyBtn = dlgEl.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!;
    expect(applyBtn.disabled).toBe(false);
    applyBtn.click();
    await ide.settle();
    expect(await ide.editorBackend.getBufferText(id)).toBe('alpha\nCLIPBOARD_LINE\ngamma\n');
    expect(editor.primaryFrame()?.documentRevision).toBe(revN + 2);
    expect(dlgEl.querySelector('[data-testid="ccd-stale-banner"]')).toBeNull();
  });

  it('W2: preserves specific readOnlyReason from errors.compare.readOnly on apply error', async () => {
    const cases: readonly {
      readonly params: Readonly<Record<string, string>>;
      readonly expectedBanner: string;
    }[] = [
      {
        params: { reason: 'OS read-only file', reasonCode: 'osPermission' },
        expectedBanner: 'the file is read-only on disk',
      },
      {
        params: { reason: 'library/vendor path', reasonCode: 'libraryPath' },
        expectedBanner: 'library files are read-only',
      },
      {
        params: { reason: 'binary image asset', reasonCode: 'binaryAsset' },
        expectedBanner: 'binary assets are read-only',
      },
      {
        params: { reason: 'manual toggle', reasonCode: 'manualToggle' },
        expectedBanner: 'the buffer is locked as read-only',
      },
      {
        // Label-only payload without reasonCode still resolves to the exact specific reason.
        params: { reason: 'OS read-only file' },
        expectedBanner: 'the file is read-only on disk',
      },
    ];

    for (const item of cases) {
      TestBed.resetTestingModule();
      const ide = await bootIde();
      const wb = ide.app.wb;
      const editor = wb.editorRef()!;
      await editor.openFileAt('/tmp/project/ro-apply.ts', 1, 1, 'old\n');
      await ide.settle();
      clipboard = { kind: 'text', text: 'new\n', byteLen: 4, lineCount: 1, eol: 'lf' };

      await wb.actionCatalog.execute('editor.compareWithClipboard');
      await vi.waitFor(() => expect(ide.dialog()).not.toBeNull());
      await ide.settle();

      vi.spyOn(ide.editorBackend, 'applyCompareResult').mockRejectedValueOnce(
        new CompareApplyError(
          'permissionDenied',
          'errors.compare.readOnly',
          item.params,
          `Cannot apply changes to a read-only buffer (${item.params['reason']}).`,
        ),
      );

      const dlgEl = ide.dialog().nativeElement as HTMLElement;
      dlgEl.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
      await ide.settle();
      dlgEl.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.click();
      await ide.settle();

      const banner = dlgEl.querySelector('[data-testid="ccd-lock-banner"]');
      expect(banner?.textContent).toContain(item.expectedBanner);
    }
  });

  it('G1: stale Jump to Source reports the clamped target line when the file shrank externally', async () => {
    const ide = await bootIde();
    const wb = ide.app.wb;
    const editor = wb.editorRef()!;
    const twentyLines = Array.from({ length: 20 }, (_, i) => `line-${i + 1}`).join('\n');
    const clipLines = Array.from({ length: 20 }, (_, i) =>
      i === 17 ? 'LINE-18-CHANGED' : `line-${i + 1}`,
    ).join('\n');
    await editor.openFileAt('/tmp/project/shrank.ts', 1, 1, twentyLines);
    await ide.settle();
    const id = editor.activeBufferId() as string;
    clipboard = {
      kind: 'text',
      text: clipLines,
      byteLen: clipLines.length,
      lineCount: 20,
      eol: 'lf',
    };

    await wb.actionCatalog.execute('editor.compareWithClipboard');
    await vi.waitFor(() => expect(ide.dialog()).not.toBeNull());
    await ide.settle();

    // File shrinks externally from 20 lines down to 3 lines while comparison dialog is open.
    await ide.editorBackend.reloadBuffer(id, 'short-1\nshort-2\nshort-3');
    await editor.buffersSvc.refreshPrimaryFrame();
    await ide.settle();
    ide.toasts.mockClear();

    const dlgEl = ide.dialog().nativeElement as HTMLElement;
    expect(dlgEl.querySelector('[data-testid="ccd-stale-banner"]')).not.toBeNull();

    // Active hunk is on line 18, which is now past EOF (3) -> Jump to Source clamps to line 3.
    const fcHost = dlgEl.querySelector('dc-file-compare') as HTMLElement;
    fcHost.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'F4', bubbles: true, cancelable: true }),
    );
    await ide.settle();

    expect(ide.dialog()).toBeNull();
    expect(editor.primaryFrame()?.caret.line).toBe(3);
    expect(ide.toasts).toHaveBeenCalledWith(
      'The comparison was outdated; jumped to line 3.',
      expect.objectContaining({ severity: 'info' }),
    );
  });
});
