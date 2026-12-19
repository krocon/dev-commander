import { expect, test } from '@playwright/test';
import fs from 'node:fs';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';
import { MENU_HELPERS, pickGitEntry } from './git-menu-driver';
import { systemClipboardTool } from './system-clipboard';

/**
 * Real Tauri Desktop E2E for `Compare with Clipboard` (Prompt 036) against the compiled
 * `dev-commander-ide` binary: real editor copy into the system clipboard, real native clipboard
 * read (`clipboard_read_text`), real editor snapshot (`editor_compare_source`), real diff. No test
 * hook bypasses the clipboard read; the clipboard is set/read with the OS tools.
 *
 * The owner's clipboard is saved before and restored after the run.
 */

const BLOCK = [
  'export function describe(order: Order): string {',
  '  const total = order.items.length;',
  '  const label = order.express ? "express" : "standard";',
  '  const city = order.address.city;',
  '  const note = order.note ?? "";',
  '  return `${total} items (${label}) to ${city} ${note}`;',
  '}',
];
/** Same block with line 3 changed and line 5 missing. */
const BLOCK_IN_B = [
  BLOCK[0],
  BLOCK[1],
  '  const label = order.priority;',
  BLOCK[3],
  BLOCK[5],
  BLOCK[6],
];
const FILLER = Array.from({ length: 120 }, (_, i) => `// filler line ${i + 1}`);
const B_START_LINE = FILLER.length + 1;
const MATH_MARKER = 'DC_036_BOTTOM_DOCK_MARKER';

const norm = (p: string) => p.replace(/\\/g, '/');

interface DialogState {
  readonly title: string;
  readonly left: string;
  readonly right: string;
  readonly leftInfo: string;
  readonly rightInfo: string;
  readonly status: string;
  readonly rightNumbers: number[];
  readonly rightText: string;
  readonly rightTooltip: string;
}

const READ_DIALOG = `
  const root = document.querySelector('[data-testid="compare-clipboard-dialog"]');
  if (!root) return null;
  const dialog = root.closest('dialog');
  const txt = (sel) => (root.querySelector(sel)?.textContent || '').trim();
  const panes = root.querySelectorAll('.dc-fc-sbs-body .dc-fc-pane');
  const right = panes[1];
  return {
    title: (dialog?.querySelector('.dc-modal-title')?.textContent || '').trim(),
    left: txt('[data-testid="fc-left-title"]'),
    right: txt('[data-testid="fc-right-title"]'),
    leftInfo: txt('[data-testid="fc-left-info"]'),
    rightInfo: txt('[data-testid="fc-right-info"]'),
    status: txt('[data-testid="ccd-status"]'),
    rightNumbers: Array.from(right ? right.querySelectorAll('.dc-fc-row .dc-fc-lnum') : [])
      .map((el) => Number((el.textContent || '').trim()))
      .filter((n) => Number.isFinite(n) && n > 0),
    rightText: right ? right.textContent || '' : '',
    rightTooltip: root.querySelector('[data-testid="fc-right-title"]')?.getAttribute('title') || '',
  };
`;

async function waitForDialog(app: DesktopAppSession, statusIncludes: string): Promise<DialogState> {
  return app.waitFor<DialogState>(
    `const s = (() => { ${READ_DIALOG} })(); return s && s.status.includes(args.statusIncludes) ? s : false;`,
    { statusIncludes },
    20_000,
    200,
  );
}

async function closeDialog(app: DesktopAppSession): Promise<void> {
  await app.evalAsync(
    `document.querySelector('[data-testid="compare-clipboard-dialog"]')?.closest('dialog')?.querySelector('.dc-modal-close')?.click();`,
  );
  await app.waitFor(`return !document.querySelector('[data-testid="compare-clipboard-dialog"]');`);
}

/** Opens `rel` from the Project Explorer (double click) and waits for its editor buffer. */
async function openInEditor(app: DesktopAppSession, root: string, rel: string): Promise<string> {
  const rowPath = path.join(root, rel);
  await app.waitFor(`${MENU_HELPERS} return !!findRow(args.rowPath);`, { rowPath }, 15_000, 250);
  await app.evalAsync(
    `${MENU_HELPERS}
     const row = findRow(args.rowPath);
     row.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
     row.click();`,
    { rowPath },
  );
  return app.waitFor<string>(
    `
      const buffers = await window.__TAURI_INTERNALS__.invoke('editor_list_buffers');
      const buf = buffers.find((b) => String(b.path || '').replace(/\\\\/g, '/').endsWith(args.rel));
      const tab = Array.from(document.querySelectorAll('dc-super-editor .se-tab.active, dc-super-editor [aria-selected="true"]'))
        .some((el) => (el.textContent || '').includes(args.name));
      return buf && tab ? buf.id : false;
    `,
    { rel, name: path.basename(rel) },
    20_000,
    250,
  );
}

/** Synthetic key on the editor's IME textarea (handled by the editor's own keydown logic). */
async function editorKey(
  app: DesktopAppSession,
  key: string,
  mods: { shift?: boolean; mod?: boolean } = {},
): Promise<void> {
  await app.evalAsync(
    `
      const ta = document.querySelector('dc-super-editor textarea.se-ime-capture');
      ta.focus();
      const mac = navigator.platform.includes('Mac');
      ta.dispatchEvent(new KeyboardEvent('keydown', {
        key: args.key, bubbles: true, cancelable: true, shiftKey: !!args.shift,
        metaKey: mac && !!args.mod, ctrlKey: !mac && !!args.mod,
      }));
      await new Promise((r) => setTimeout(r, 250));
    `,
    { key, shift: mods.shift ?? false, mod: mods.mod ?? false },
  );
}

/**
 * Marks lines `from`..`to` (whole lines) through the editor IPC, then lets the editor's own
 * Shift+Arrow handling round-trip once so the UI frame shows exactly that selection.
 */
async function selectLines(
  app: DesktopAppSession,
  bufferId: string,
  from: number,
  toExclusive: number,
): Promise<void> {
  await app.evalAsync(
    `
      await window.__TAURI_INTERNALS__.invoke('editor_set_selections', {
        bufferId: args.bufferId,
        selection: { kind: 'setSelection', anchor: { line: args.from, column: 1 }, head: { line: args.to, column: 2 } },
        window: { firstLine: Math.max(1, args.from - 5), visibleRows: 60 },
      });
    `,
    { bufferId, from, to: toExclusive },
  );
  await editorKey(app, 'ArrowLeft', { shift: true });
  await app.waitFor(
    `
      const sel = await window.__TAURI_INTERNALS__.invoke('editor_get_selected_text', { bufferId: args.bufferId });
      return !sel.wholeLine && sel.text.length > 0;
    `,
    { bufferId },
  );
}

async function selectedText(app: DesktopAppSession, bufferId: string): Promise<string> {
  return app.evalAsync<string>(
    `const s = await window.__TAURI_INTERNALS__.invoke('editor_get_selected_text', { bufferId: args.bufferId });
     return s.wholeLine ? '<no selection>' : s.text;`,
    { bufferId },
  );
}

async function clickEditorContextMenuEntry(app: DesktopAppSession, label: string): Promise<void> {
  await app.evalAsync(
    `
      const vp = document.querySelector('dc-super-editor .se-viewport');
      const r = vp.getBoundingClientRect();
      vp.dispatchEvent(new MouseEvent('contextmenu', {
        bubbles: true, cancelable: true, button: 2, clientX: r.left + 80, clientY: r.top + 40,
      }));
    `,
  );
  await app.waitFor(
    `${MENU_HELPERS}
     const item = menuItems(0).find((el) => itemText(el) === args.label);
     if (!item) return false;
     item.click();
     return true;`,
    { label },
    10_000,
    150,
  );
}

async function toastText(app: DesktopAppSession): Promise<string> {
  return app.evalAsync<string>(
    `return document.querySelector('dc-toast-host')?.textContent || '';`,
  );
}

async function bottomDockCompare(app: DesktopAppSession): Promise<string> {
  return app.evalAsync<string>(
    `return (document.querySelector('dc-workbench-bottom-dock dc-file-compare')?.textContent || '').replace(/\\s+/g, ' ');`,
  );
}

test.describe('Real Desktop E2E: Compare with Clipboard (Prompt 036)', () => {
  test('selection or whole file against the real system clipboard, from menu and palette', async () => {
    test.setTimeout(240_000);
    const clip = systemClipboardTool();
    test.skip(
      clip === null,
      'No system clipboard tool on this host (Linux without xclip/wl-clipboard); CI installs xclip.',
    );
    const tool = clip!;
    const saved = tool.read();
    let fixture: TempFixtureWorkspace | null = null;
    let app: DesktopAppSession | null = null;
    try {
      fixture = createTempFixtureWorkspace('dc-desktop-e2e-036-');
      const root = fixture.rootDir;
      fs.writeFileSync(path.join(root, 'src/a.ts'), BLOCK.join('\n'), 'utf8');
      fs.writeFileSync(
        path.join(root, 'src/b.ts'),
        [...FILLER, ...BLOCK_IN_B, '// trailer'].join('\n') + '\n',
        'utf8',
      );
      // An existing bottom-dock comparison (Git > Show Diff of a changed file) must survive.
      fs.appendFileSync(path.join(root, 'src/math.ts'), `\n// ${MATH_MARKER}\n`, 'utf8');
      tool.write('placeholder before the editor copy');

      app = await launchDesktopApp({ workspaceRoot: root });
      await app.waitFor(
        `${MENU_HELPERS}
         if (findRow(args.a)) return true;
         const src = findRow(args.src);
         if (src && src.getAttribute('aria-expanded') !== 'true') src.click();
         return false;`,
        { a: path.join(root, 'src/a.ts'), src: path.join(root, 'src') },
        20_000,
        250,
      );

      // 0. Bottom-dock compare: Git > Show Diff on src/math.ts.
      await pickGitEntry(app, path.join(root, 'src/math.ts'), 'Show Diff');
      await app.waitFor(
        `return (document.querySelector('dc-workbench-bottom-dock dc-file-compare')?.textContent || '').includes(args.m);`,
        { m: MATH_MARKER },
        20_000,
      );
      const dockBefore = await bottomDockCompare(app);

      // 1. Open a.ts, select everything and copy with the editor's own Cmd/Ctrl+C.
      await openInEditor(app, root, 'src/a.ts');
      await editorKey(app, 'a', { mod: true });
      await editorKey(app, 'c', { mod: true });
      const copied = BLOCK.join('\n');
      const reachedSystem = await expect
        .poll(() => tool.read().replace(/\r\n/g, '\n'), { timeout: 5_000 })
        .toBe(copied)
        .then(() => true)
        .catch(() => false);
      if (!reachedSystem) {
        // Editor copy is not part of Prompt 036 (design 7, Nebenbefund): WebKitGTK may reject
        // navigator.clipboard.writeText after an await. Verified on macOS, so it must work there.
        expect(process.platform, 'editor copy must reach the system clipboard on macOS').not.toBe(
          'darwin',
        );
        test.info().annotations.push({
          type: 'issue',
          description: `Editor Cmd/Ctrl+C did not reach the system clipboard (${tool.name}); set via the OS tool instead.`,
        });
        tool.write(copied);
      }

      // 2. Open b.ts, select the changed block (lines 121-126) -> context menu -> dialog.
      const bId = await openInEditor(app, root, 'src/b.ts');
      await selectLines(app, bId, B_START_LINE, B_START_LINE + BLOCK_IN_B.length);
      const selectionBefore = await selectedText(app, bId);
      expect(selectionBefore.replace(/\r\n/g, '\n')).toBe(`${BLOCK_IN_B.join('\n')}\n`);
      await clickEditorContextMenuEntry(app, 'Compare with Clipboard');
      let state = await waitForDialog(app, 'Difference 1 of 2');
      expect(state.title).toBe('Clipboard vs b.ts');
      expect(state.left).toBe('From clipboard');
      expect(state.right.startsWith('Selection from b.ts (')).toBe(true);
      // Long folders are shortened in the middle; the tooltip carries the full path.
      expect(norm(state.rightTooltip)).toBe(norm(path.join(root, 'src/b.ts')));
      // The editor copy writes the platform's line endings into the system clipboard (WebView2:
      // CRLF, WebKit: LF); the info line must name what really is on the clipboard.
      const systemEol = tool.read().includes('\r\n') ? 'CRLF' : 'LF';
      expect(state.leftInfo).toMatch(new RegExp(`^7 lines · \\d+ B · ${systemEol}$`));
      expect(state.rightInfo).toMatch(/^6 lines · \d+ B · LF$/);

      // 3. Real line numbers on the right, counter, F7 steps on.
      expect(state.status).toBe('2 differences · Difference 1 of 2');
      expect(Math.min(...state.rightNumbers)).toBe(B_START_LINE);
      expect(Math.max(...state.rightNumbers)).toBe(B_START_LINE + BLOCK_IN_B.length - 1);
      await app.evalAsync(
        `document.querySelector('[data-testid="compare-clipboard-dialog"] dc-file-compare')
           .dispatchEvent(new KeyboardEvent('keydown', { key: 'F7', bubbles: true, cancelable: true }));`,
      );
      state = await waitForDialog(app, 'Difference 2 of 2');
      expect(state.status).toBe('2 differences · Difference 2 of 2');
      await closeDialog(app);

      // 7. After closing: selection unchanged, buffer clean, bottom-dock compare unchanged.
      expect(await selectedText(app, bId)).toBe(selectionBefore);
      const dirty = await app.evalAsync<boolean>(
        `const b = (await window.__TAURI_INTERNALS__.invoke('editor_list_buffers')).find((x) => x.id === args.id);
         return !!b?.dirty;`,
        { id: bId },
      );
      expect(dirty).toBe(false);
      expect(await bottomDockCompare(app)).toBe(dockBefore);

      // 4. Without selection: the whole file, head without "Selection from".
      await editorKey(app, 'ArrowLeft');
      await app.waitFor(
        `const s = await window.__TAURI_INTERNALS__.invoke('editor_get_selected_text', { bufferId: args.id });
         return s.wholeLine;`,
        { id: bId },
      );
      await clickEditorContextMenuEntry(app, 'Compare with Clipboard');
      state = await waitForDialog(app, 'differences');
      expect(state.right.startsWith('b.ts (')).toBe(true);
      expect(state.right).not.toContain('Selection from');
      expect(state.rightInfo).toMatch(/^127 lines · /);
      await closeDialog(app);

      // 6. Command palette -> the same dialog.
      await selectLines(app, bId, B_START_LINE, B_START_LINE + BLOCK_IN_B.length);
      await app.evalAsync(
        `document.querySelector('button[aria-label="Open Search Everywhere / Command Palette"]').click();`,
      );
      await app.waitFor(`return !!document.querySelector('.dc-palette-input');`);
      await app.evalAsync(
        `
          const input = document.querySelector('.dc-palette-input');
          input.focus();
          input.value = 'Compare with Clipboard';
          input.dispatchEvent(new Event('input', { bubbles: true }));
        `,
      );
      await app.waitFor(
        `return Array.from(document.querySelectorAll('[role="option"]')).some((o) => (o.textContent || '').includes('Compare with Clipboard'));`,
      );
      await app.evalAsync(
        `
          const opt = Array.from(document.querySelectorAll('[role="option"]'))
            .find((o) => (o.textContent || '').includes('Compare with Clipboard'));
          opt.click();
        `,
      );
      state = await waitForDialog(app, 'Difference 1 of 2');
      expect(state.right.startsWith('Selection from b.ts (')).toBe(true);
      await closeDialog(app);

      // CRLF clipboard text against the LF selection: only line endings differ -> identical.
      tool.write(`${BLOCK_IN_B.join('\r\n')}`);
      await clickEditorContextMenuEntry(app, 'Compare with Clipboard');
      state = await waitForDialog(app, 'identical');
      expect(state.status).toBe(
        'Contents are identical (only the line endings differ: CRLF vs. LF)',
      );
      expect(state.leftInfo).toContain('CRLF');
      await closeDialog(app);

      // Native menu delivery: menu.rs sends `editor.compareWithClipboard` with `emit_to` to the
      // focused window only. Addressed to another window it must not run here (absence check
      // with a bounded wait); addressed to this window it runs.
      const emitMenuActionTo = (label: string) =>
        app!.evalAsync(
          `
            const I = window.__TAURI_INTERNALS__;
            const target = args.label === '@self' ? I.metadata.currentWebview.label : args.label;
            await I.invoke('plugin:event|emit_to', {
              target: { kind: 'AnyLabel', label: target },
              event: 'dc://menu-action',
              payload: 'editor.compareWithClipboard',
            });
          `,
          { label },
        );
      await emitMenuActionTo('editor-tab-not-this-window');
      await new Promise((resolve) => setTimeout(resolve, 2_500));
      expect(
        await app.evalAsync<boolean>(
          `return !!document.querySelector('[data-testid="compare-clipboard-dialog"]');`,
        ),
      ).toBe(false);
      await emitMenuActionTo('@self');
      state = await waitForDialog(app, 'identical');
      await closeDialog(app);

      // Above the limit: a toast with size and limit, no dialog.
      tool.write('x'.repeat(1024 * 1024 + 10));
      await clickEditorContextMenuEntry(app, 'Compare with Clipboard');
      await app.waitFor(
        `return (document.querySelector('dc-toast-host')?.textContent || '').includes('The clipboard text is too large to compare');`,
        {},
        15_000,
      );
      expect(await toastText(app)).toContain('limit 1,048,576 B');
      expect(
        await app.evalAsync<boolean>(
          `return !!document.querySelector('[data-testid="compare-clipboard-dialog"]');`,
        ),
      ).toBe(false);

      // 5. Empty clipboard: toast, no dialog.
      tool.write('');
      await clickEditorContextMenuEntry(app, 'Compare with Clipboard');
      await app.waitFor(
        `return (document.querySelector('dc-toast-host')?.textContent || '').includes('The clipboard contains no text');`,
        {},
        15_000,
      );
      expect(
        await app.evalAsync<boolean>(
          `return !!document.querySelector('[data-testid="compare-clipboard-dialog"]');`,
        ),
      ).toBe(false);
      expect(await bottomDockCompare(app)).toBe(dockBefore);
    } finally {
      await app?.close();
      fixture?.cleanup();
      try {
        tool.write(saved);
      } catch {
        // Restoring is best effort; the run itself already passed or failed.
      }
    }
  });

  test('Prompt 037: apply to editor, 1-step undo, disk-reload staleness, Jump to Source, and read-only lock', async () => {
    test.setTimeout(240_000);
    const clip = systemClipboardTool();
    test.skip(
      clip === null,
      'No system clipboard tool on this host (Linux without xclip/wl-clipboard); CI installs xclip.',
    );
    const tool = clip!;
    const saved = tool.read();
    let fixture: TempFixtureWorkspace | null = null;
    let app: DesktopAppSession | null = null;
    try {
      fixture = createTempFixtureWorkspace('dc-desktop-e2e-037-');
      const root = fixture.rootDir;
      const bPath = path.join(root, 'src/b.ts');
      const originalB = [...FILLER, ...BLOCK_IN_B, '// trailer'].join('\n') + '\n';
      fs.writeFileSync(path.join(root, 'src/a.ts'), BLOCK.join('\n') + '\n', 'utf8');
      fs.writeFileSync(bPath, originalB, 'utf8');
      tool.write('placeholder before prompt 037 copy');

      app = await launchDesktopApp({ workspaceRoot: root });
      await app.waitFor(
        `${MENU_HELPERS}
         if (findRow(args.a)) return true;
         const src = findRow(args.src);
         if (src && src.getAttribute('aria-expanded') !== 'true') src.click();
         return false;`,
        { a: path.join(root, 'src/a.ts'), src: path.join(root, 'src') },
        20_000,
        250,
      );

      // 1. Copy block from a.ts, select differing block in b.ts, open Compare with Clipboard.
      await openInEditor(app, root, 'src/a.ts');
      await editorKey(app, 'a', { mod: true });
      await editorKey(app, 'c', { mod: true });
      const copied = BLOCK.join('\n') + '\n';
      const reachedSystem = await expect
        .poll(() => tool.read().replace(/\r\n/g, '\n'), { timeout: 5_000 })
        .toBe(copied)
        .then(() => true)
        .catch(() => false);
      if (!reachedSystem) {
        expect(process.platform, 'editor copy must reach the system clipboard on macOS').not.toBe(
          'darwin',
        );
        tool.write(copied);
      }

      const bId = await openInEditor(app, root, 'src/b.ts');
      await selectLines(app, bId, B_START_LINE, B_START_LINE + BLOCK_IN_B.length);
      await clickEditorContextMenuEntry(app, 'Compare with Clipboard');
      let state = await waitForDialog(app, 'Difference 1 of 2');
      expect(state.status).toBe('2 differences · Difference 1 of 2');

      // 2. Click >> on the first difference, click Apply to Editor -> buffer updated, tab dirty,
      //    file on disk STILL unchanged (no silent save).
      await app.evalAsync(
        `document.querySelector('[data-testid="compare-clipboard-dialog"] [data-testid="fc-apply-hunk-right"]')?.click();`,
      );
      await app.waitFor(
        `const btn = document.querySelector('[data-testid="ccd-apply-btn"]');
         return !!btn && !btn.disabled && !!document.querySelector('[data-testid="fc-right-modified"]');`,
      );
      await app.evalAsync(`document.querySelector('[data-testid="ccd-apply-btn"]')?.click();`);
      state = await waitForDialog(app, 'Changes applied to editor');
      expect(state.status).toContain('1 difference');

      const afterApply = await app.evalAsync<{ readonly text: string; readonly dirty: boolean }>(
        `const text = await window.__TAURI_INTERNALS__.invoke('editor_get_text', { bufferId: args.id });
         const buf = (await window.__TAURI_INTERNALS__.invoke('editor_list_buffers')).find((b) => b.id === args.id);
         return { text, dirty: !!buf?.dirty };`,
        { id: bId },
      );
      expect(afterApply.dirty).toBe(true);
      expect(afterApply.text).toContain(BLOCK[2]);
      expect(afterApply.text).not.toContain(BLOCK_IN_B[2]);
      // Disk file must remain untouched until the user explicitly saves.
      expect(fs.readFileSync(bPath, 'utf8')).toBe(originalB);

      // 3. Close dialog, press Cmd/Ctrl+Z in editor -> original text restored in ONE undo.
      await closeDialog(app);
      await editorKey(app, 'z', { mod: true });
      await app.waitFor(
        `const text = await window.__TAURI_INTERNALS__.invoke('editor_get_text', { bufferId: args.id });
         return text === args.expected;`,
        { id: bId, expected: originalB },
        10_000,
        200,
      );

      // 4. Open whole-file comparison, modify file on disk while dialog is open -> stale banner
      //    appears, Apply to Editor stays disabled, no text is overwritten.
      await editorKey(app, 'ArrowLeft');
      await app.waitFor(
        `const s = await window.__TAURI_INTERNALS__.invoke('editor_get_selected_text', { bufferId: args.id });
         return s.wholeLine;`,
        { id: bId },
      );
      await clickEditorContextMenuEntry(app, 'Compare with Clipboard');
      await waitForDialog(app, 'differences');

      const externalDisk = originalB.replace('// trailer', '// trailer updated on disk');
      fs.writeFileSync(bPath, externalDisk, 'utf8');
      await app.waitFor(
        `const banner = document.querySelector('[data-testid="ccd-stale-banner"]');
         const btn = document.querySelector('[data-testid="ccd-apply-btn"]');
         return !!banner && !!btn && btn.disabled;`,
        {},
        20_000,
        250,
      );
      const diskTextInBuffer = await app.evalAsync<string>(
        `return await window.__TAURI_INTERNALS__.invoke('editor_get_text', { bufferId: args.id });`,
        { id: bId },
      );
      expect(diskTextInBuffer).toBe(externalDisk);
      await closeDialog(app);

      // 5. Jump to Source (F4) -> closes dialog and places caret on the expected document line.
      await selectLines(app, bId, B_START_LINE, B_START_LINE + BLOCK_IN_B.length);
      await clickEditorContextMenuEntry(app, 'Compare with Clipboard');
      await waitForDialog(app, 'Difference 1 of 2');
      await app.evalAsync(
        `document.querySelector('[data-testid="compare-clipboard-dialog"] dc-file-compare')
           .dispatchEvent(new KeyboardEvent('keydown', { key: 'F4', bubbles: true, cancelable: true }));`,
      );
      await app.waitFor(
        `return !document.querySelector('[data-testid="compare-clipboard-dialog"]');`,
      );
      const caretLine = await app.evalAsync<number>(
        `const frame = await window.__TAURI_INTERNALS__.invoke('editor_get_frame', {
           bufferId: args.id,
           firstLine: 1,
           visibleRows: 200,
         });
         return frame.caret.line;`,
        { id: bId },
      );
      expect(caretLine).toBe(B_START_LINE + 2);

      // 6. Read-only buffer -> toggle via editor tab context menu, verify apply locked with visible reason.
      await app.evalAsync(
        `const tab = document.querySelector('dc-super-editor .se-tab.active');
         if (!tab) throw new Error('active editor tab missing');
         const r = tab.getBoundingClientRect();
         tab.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, button: 2, clientX: r.left + 20, clientY: r.top + 10 }));`,
      );
      await app.waitFor(
        `const items = Array.from(document.querySelectorAll('[role="menuitem"], [role="menuitemcheckbox"]'));
         const item = items.find((n) => (n.textContent || '').includes('Make File Read-Only'));
         if (!item) return false;
         item.click();
         return true;`,
        {},
        5_000,
      );
      await app.waitFor(
        `const b = (await window.__TAURI_INTERNALS__.invoke('editor_list_buffers')).find((x) => x.id === args.id);
         return !!b?.readOnly;`,
        { id: bId },
      );
      await clickEditorContextMenuEntry(app, 'Compare with Clipboard');
      await waitForDialog(app, 'differences');
      const lockState = await app.evalAsync<{
        readonly banner: string;
        readonly applyDisabled: boolean;
        readonly hunkButtons: number;
      }>(
        `return {
           banner: (document.querySelector('[data-testid="ccd-lock-banner"]')?.textContent || '').trim(),
           applyDisabled: !!document.querySelector('[data-testid="ccd-apply-btn"]')?.disabled,
           hunkButtons: document.querySelectorAll('[data-testid="fc-apply-hunk-right"]').length,
         };`,
      );
      expect(lockState.banner).toContain('read-only');
      expect(lockState.applyDisabled).toBe(true);
      expect(lockState.hunkButtons).toBe(0);
      await closeDialog(app);
    } finally {
      await app?.close();
      fixture?.cleanup();
      try {
        tool.write(saved);
      } catch {
        // Restoring is best effort; the run itself already passed or failed.
      }
    }
  });
});
