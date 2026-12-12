import { DesktopAppSession } from './desktop-driver';

/**
 * Shared WebView helpers for the Real Tauri Desktop E2E specs of the `Git >` context menu
 * (Project Explorer rows, context menu levels, Git status classes).
 */

export const MENU_HELPERS = `
  const norm = (p) => String(p || '').replace(/\\\\/g, '/');
  const findRow = (rowPath) =>
    Array.from(document.querySelectorAll('dc-project-explorer [data-row-path]')).find(
      (el) => norm(el.getAttribute('data-row-path')) === norm(rowPath),
    );
  const menuItems = (level) =>
    Array.from(
      document.querySelectorAll('.dc-context-menu[data-level="' + level + '"] .dc-menu-item'),
    );
  const itemText = (el) => (el.querySelector('.dc-menu-text')?.textContent || '').trim();
`;

/**
 * Labels of the `Git >` groups 3 to 7 (Prompt 033) in menu order. `hosting` names the hosting
 * submenu: `GitHub`, `GitLab`, or `Git Hosting` without a GitHub/GitLab remote.
 */
export function gitSyncMenuLabels(hosting = 'Git Hosting'): string[] {
  return [
    'Push...',
    'Pull...',
    'Fetch',
    'Merge...',
    'Rebase...',
    'Branches...',
    'New Branch...',
    'New Tag...',
    'Reset HEAD...',
    'Stash Changes...',
    'Unstash Changes...',
    hosting,
    'Manage Remotes...',
    'Clone...',
  ];
}

/** Opens the Project Explorer context menu of `rowPath` and its `Git >` submenu. */
export async function openGitSubmenu(app: DesktopAppSession, rowPath: string): Promise<void> {
  await openGitSubmenuOf(app, 'findRow(args.rowPath)', { rowPath });
}

/**
 * Opens the context menu of the element `targetExpression` evaluates to (inside the WebView, with
 * `args` and the menu helpers in scope) and then its `Git >` submenu.
 */
export async function openGitSubmenuOf(
  app: DesktopAppSession,
  targetExpression: string,
  args: Record<string, unknown> = {},
): Promise<void> {
  await app.waitFor(
    `
      ${MENU_HELPERS}
      const target = ${targetExpression};
      if (!target) return false;
      const rect = target.getBoundingClientRect();
      target.dispatchEvent(
        new MouseEvent('contextmenu', {
          bubbles: true,
          cancelable: true,
          clientX: rect.left + 24,
          clientY: rect.top + rect.height / 2,
        }),
      );
      return true;
    `,
    args,
    15_000,
  );
  await app.waitFor(
    `
      ${MENU_HELPERS}
      const git = menuItems(0).find((el) => itemText(el) === 'Git');
      if (!git) return false;
      if (menuItems(1).length === 0) git.click();
      return menuItems(1).length > 0;
    `,
    {},
    10_000,
  );
}

/**
 * Returns label -> enabled for every entry of the open `Git >` submenu, in menu order.
 *
 * The entries cross the driver as an array: WebDriver does not keep the key order of an object.
 */
export async function readGitSubmenu(app: DesktopAppSession): Promise<Map<string, boolean>> {
  const entries = await app.evalAsync<[string, boolean][]>(
    `
      ${MENU_HELPERS}
      return menuItems(1).map((el) => [itemText(el), !el.disabled]);
    `,
  );
  return new Map(entries);
}

export async function clickGitEntry(app: DesktopAppSession, label: string): Promise<void> {
  await app.evalAsync(
    `
      ${MENU_HELPERS}
      const entry = menuItems(1).find((el) => itemText(el) === args.label);
      if (!entry) throw new Error('Git menu entry not found: ' + args.label);
      if (entry.disabled) throw new Error('Git menu entry is disabled: ' + args.label);
      entry.click();
    `,
    { label },
  );
}

/**
 * Opens the hosting submenu (`Git > GitHub >` etc.) of the open `Git >` menu and clicks `label`
 * on level 2. Returns the labels of level 2.
 */
export async function clickGitHostingEntry(
  app: DesktopAppSession,
  hosting: string,
  label: string,
): Promise<string[]> {
  const labels = await app.waitFor<string[]>(
    `
      ${MENU_HELPERS}
      const parent = menuItems(1).find((el) => itemText(el) === args.hosting);
      if (!parent) return false;
      if (menuItems(2).length === 0) parent.click();
      const items = menuItems(2);
      return items.length > 0 ? items.map(itemText) : false;
    `,
    { hosting },
    10_000,
  );
  await app.evalAsync(
    `
      ${MENU_HELPERS}
      const entry = menuItems(2).find((el) => itemText(el) === args.label);
      if (!entry) throw new Error('hosting entry not found: ' + args.label);
      if (entry.disabled) throw new Error('hosting entry is disabled: ' + args.label);
      entry.click();
    `,
    { label },
  );
  return labels;
}

export async function pickGitEntry(
  app: DesktopAppSession,
  rowPath: string,
  label: string,
): Promise<void> {
  await openGitSubmenu(app, rowPath);
  await clickGitEntry(app, label);
}

/** Closes an open context menu (a pointer press outside, as the user would). */
export async function closeContextMenu(app: DesktopAppSession): Promise<void> {
  await app.evalAsync(`window.dispatchEvent(new PointerEvent('pointerdown'));`);
}

/**
 * Re-opens the `Git >` menu of `rowPath` until the entry `label` exists with the wanted enabled
 * state. Menu facts (remotes, stash count) arrive with the next status refresh, which a window
 * focus triggers right away.
 */
export async function waitForGitEntry(
  app: DesktopAppSession,
  rowPath: string,
  label: string,
  enabled: boolean,
  timeoutMs = 20_000,
): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  let last: Map<string, boolean> = new Map();
  while (Date.now() < deadline) {
    await app.evalAsync(`window.dispatchEvent(new Event('focus'));`);
    await openGitSubmenu(app, rowPath);
    last = await readGitSubmenu(app);
    await closeContextMenu(app);
    if (last.get(label) === enabled) {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 500));
  }
  throw new Error(`Git menu entry ${label} never became ${enabled}: ${JSON.stringify([...last])}`);
}

/** Polls until the explorer row of `rowPath` carries the Git status class `dc-git-<status>`. */
export async function waitForRowStatus(
  app: DesktopAppSession,
  rowPath: string,
  status: string,
): Promise<void> {
  await app.waitFor(
    `
      ${MENU_HELPERS}
      // A window focus makes the IDE re-read 'git status' right away (same path as Cmd+Tab).
      window.dispatchEvent(new Event('focus'));
      const row = findRow(args.rowPath);
      return !!row && row.classList.contains('dc-git-' + args.status);
    `,
    { rowPath, status },
    20_000,
    250,
  );
}

/** Reads title, path, flags and text of every open editor buffer through the real editor IPC. */
export const READ_BUFFERS = `
  const invoke = window.__TAURI_INTERNALS__.invoke;
  const buffers = await Promise.all(
    (await invoke('editor_list_buffers')).map(async (b) => ({
      id: b.id,
      title: b.title,
      path: b.path ?? null,
      dirty: !!b.dirty,
      readOnly: !!b.readOnly,
      language: b.language,
      text: await invoke('editor_get_text', { bufferId: b.id }),
    })),
  );
  const bufferByTitle = (title) => buffers.find((b) => b.title === title);
  const bufferByPath = (suffix) =>
    buffers.find((b) => String(b.path || '').replace(/\\\\/g, '/').endsWith(suffix));
`;

/** Text of the left and the right side of the open side-by-side diff inside `scope`. */
export const COMPARE_HELPERS = `
  const compareOf = (scope) => (scope || document).querySelector('dc-file-compare');
  const paneText = (pane) =>
    Array.from(pane.querySelectorAll('.dc-fc-row'))
      .map((row) => {
        const input = row.querySelector('input.dc-fc-inline-input, textarea');
        return input ? input.value : row.querySelector('.dc-fc-code')?.textContent || '';
      })
      .join('\\n');
  const compareState = (scope) => {
    const cmp = compareOf(scope);
    if (!cmp) return null;
    // Embedded compare views show the label as text, the compare panel as the placeholder of
    // its path field (whose value is the file the side is bound to).
    const headers = Array.from(cmp.querySelectorAll('.dc-fc-sbs-headers .dc-fc-pane-header')).map(
      (header) => {
        const title = header.querySelector('.dc-fc-pane-title');
        const input = header.querySelector('input.dc-fc-path-input');
        return {
          label: (title ? title.textContent : input ? input.placeholder : '') || '',
          path: input ? input.value : '',
        };
      },
    );
    const panes = Array.from(cmp.querySelectorAll('.dc-fc-sbs-body .dc-fc-pane'));
    return {
      leftLabel: (headers[0]?.label || '').trim(),
      rightLabel: (headers[1]?.label || '').trim(),
      leftPath: headers[0]?.path || '',
      rightPath: headers[1]?.path || '',
      left: panes[0] ? paneText(panes[0]) : '',
      right: panes[1] ? paneText(panes[1]) : '',
    };
  };
`;

export interface CompareState {
  readonly leftLabel: string;
  readonly rightLabel: string;
  /** File a side of the compare panel is bound to; empty for a revision and in embedded views. */
  readonly leftPath: string;
  readonly rightPath: string;
  readonly left: string;
  readonly right: string;
}

export interface BufferInfo {
  readonly id: string;
  readonly title: string;
  readonly path: string | null;
  readonly dirty: boolean;
  readonly readOnly: boolean;
  readonly language: string;
  readonly text: string;
}

/** Types into the active editor through the real IME textarea, one character per frame. */
export async function typeInEditor(app: DesktopAppSession, text: string): Promise<void> {
  await app.evalAsync(
    `
      const yieldTick = () => new Promise((resolve) => {
        const ch = new MessageChannel();
        ch.port1.onmessage = () => resolve();
        ch.port2.postMessage(null);
      });
      const textarea = document.querySelector('dc-super-editor textarea.se-ime-capture');
      if (!textarea) throw new Error('editor IME textarea missing');
      textarea.focus();
      for (const ch of args.text) {
        textarea.value = ch;
        textarea.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: ch }));
        await yieldTick();
        await yieldTick();
      }
      for (let i = 0; i < 6; i += 1) await yieldTick();
    `,
    { text },
  );
}

export async function readBuffers(app: DesktopAppSession): Promise<BufferInfo[]> {
  return app.evalAsync<BufferInfo[]>(`${READ_BUFFERS} return buffers;`);
}

/** Titles of the editor tabs as rendered in the tab bar. */
export async function tabTitles(app: DesktopAppSession): Promise<string[]> {
  return app.evalAsync<string[]>(
    `return Array.from(document.querySelectorAll('dc-super-editor .se-tab-title')).map((el) => (el.textContent || '').trim());`,
  );
}

/** Text of every body row the GuiExpert grid inside `selector` currently renders. */
export async function gridRowTexts(app: DesktopAppSession, selector: string): Promise<string[]> {
  return app.evalAsync<string[]>(
    `
      const rows = new Map();
      for (const cell of document.querySelectorAll(args.selector + ' dc-data-grid [data-area="body"][data-row-index][data-col-index]')) {
        const row = Number(cell.getAttribute('data-row-index'));
        const col = Number(cell.getAttribute('data-col-index'));
        if (!rows.has(row)) rows.set(row, new Map());
        rows.get(row).set(col, (cell.textContent || '').trim());
      }
      return Array.from(rows.entries())
        .sort((a, b) => a[0] - b[0])
        .map(([, cols]) => Array.from(cols.entries()).sort((a, b) => a[0] - b[0]).map(([, text]) => text).join(' | '));
    `,
    { selector },
  );
}

/** Clicks the grid row whose text contains `needle` with real mouse events on its cell. */
export async function clickGridRow(
  app: DesktopAppSession,
  selector: string,
  needle: string,
  clicks = 1,
): Promise<void> {
  await app.evalAsync(
    `
      const cells = Array.from(
        document.querySelectorAll(args.selector + ' dc-data-grid [data-area="body"][data-row-index][data-col-index]'),
      );
      const hit = cells.find((cell) => (cell.textContent || '').includes(args.needle));
      if (!hit) throw new Error('grid row not found: ' + args.needle);
      const rect = hit.getBoundingClientRect();
      const base = {
        bubbles: true,
        cancelable: true,
        view: window,
        button: 0,
        clientX: rect.left + Math.min(12, rect.width / 2),
        clientY: rect.top + rect.height / 2,
      };
      for (let i = 1; i <= args.clicks; i += 1) {
        hit.dispatchEvent(new MouseEvent('mousedown', { ...base, buttons: 1, detail: i }));
        hit.dispatchEvent(new MouseEvent('mouseup', { ...base, buttons: 0, detail: i }));
        hit.dispatchEvent(new MouseEvent('click', { ...base, buttons: 0, detail: i }));
      }
      if (args.clicks === 2) {
        hit.dispatchEvent(new MouseEvent('dblclick', { ...base, buttons: 0, detail: 2 }));
      }
    `,
    { selector, needle, clicks },
  );
}

/** Types into the search field of a picker dialog. */
export async function searchInDialog(
  app: DesktopAppSession,
  testId: string,
  text: string,
): Promise<void> {
  await app.evalAsync(
    `
      const input = document.querySelector('[data-testid="' + args.testId + '"]');
      if (!input) throw new Error('search field missing: ' + args.testId);
      input.focus();
      input.value = args.text;
      input.dispatchEvent(new Event('input', { bubbles: true }));
    `,
    { testId, text },
  );
}

/** Presses a key on the search field of a picker dialog (handled by the dialog body). */
export async function pressInDialog(
  app: DesktopAppSession,
  testId: string,
  key: string,
): Promise<void> {
  await app.evalAsync(
    `
      const input = document.querySelector('[data-testid="' + args.testId + '"]');
      if (!input) throw new Error('search field missing: ' + args.testId);
      input.dispatchEvent(new KeyboardEvent('keydown', { key: args.key, bubbles: true, cancelable: true }));
    `,
    { testId, key },
  );
}

/**
 * Waits until the side-by-side diff inside `scopeSelector` (the whole window when `null`) shows
 * `leftLabel` and the rendered rows contain `contentMarker`. The labels change at once, the rows
 * follow after the diff was computed, so the marker keeps a stale diff from being read.
 */
export async function waitForCompare(
  app: DesktopAppSession,
  scopeSelector: string | null,
  leftLabel: string,
  contentMarker: string,
): Promise<CompareState> {
  return app.waitFor<CompareState>(
    `
      ${COMPARE_HELPERS}
      const scope = args.scopeSelector ? document.querySelector(args.scopeSelector) : document;
      if (!scope) return false;
      const state = compareState(scope);
      const shown = state && (state.left + '\\n' + state.right).includes(args.contentMarker);
      return state && state.leftLabel === args.leftLabel && shown ? state : false;
    `,
    { scopeSelector, leftLabel, contentMarker },
    20_000,
    250,
  );
}

export async function toastText(app: DesktopAppSession): Promise<string> {
  return app.evalAsync<string>(
    `return document.querySelector('dc-toast-host')?.textContent || '';`,
  );
}

/**
 * Waits for the comparison labelled `leftLabel` whose left side contains `present` and none of
 * `absent`: the labels change at once while the rows
 * of the previous comparison stay until the new diff is computed, and two refs can share a label.
 */
export async function waitForLeftSide(
  app: DesktopAppSession,
  scopeSelector: string | null,
  leftLabel: string,
  present: string,
  absent: readonly string[],
): Promise<CompareState> {
  return app.waitFor<CompareState>(
    `
      ${COMPARE_HELPERS}
      const scope = args.scopeSelector ? document.querySelector(args.scopeSelector) : document;
      if (!scope) return false;
      const state = compareState(scope);
      if (!state || state.leftLabel !== args.leftLabel) return false;
      if (!state.left.includes(args.present)) return false;
      return args.absent.every((marker) => !state.left.includes(marker)) ? state : false;
    `,
    { scopeSelector, leftLabel, present, absent },
    20_000,
    250,
  );
}
