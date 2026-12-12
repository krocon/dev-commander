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

export async function pickGitEntry(
  app: DesktopAppSession,
  rowPath: string,
  label: string,
): Promise<void> {
  await openGitSubmenu(app, rowPath);
  await clickGitEntry(app, label);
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
