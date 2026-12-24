import { expect, test } from '@playwright/test';
import { ChildProcess, spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { DesktopAppSession, DesktopWindows, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

/**
 * Real Tauri Desktop E2E for the live color editor (Prompt 042): what the test in a browser
 * cannot show - the second native window, the relay and the rights of both windows in Rust, the
 * saved theme, the place of the window, and a quit that asks first.
 */

const STUDIO = 'theme-studio';
const TOKEN = '--dc-bg-toolwindow';

/** Runs until `read` gives something that is truthy. */
async function until<T>(read: () => Promise<T>, what: string, ms = 15_000): Promise<T> {
  const end = Date.now() + ms;
  let last: unknown;
  while (Date.now() < end) {
    try {
      last = await read();
      if (last) {
        return last as T;
      }
    } catch (err) {
      last = err;
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`Timed out: ${what} (last: ${String(last)})`);
}

const isOpen = async (windows: DesktopWindows) =>
  (await windows.list()).some(({ label }) => label === STUDIO);

/** Opens the editor by its menu entry and waits for the list of colors. */
async function openStudio(windows: DesktopWindows): Promise<void> {
  await windows.menu('view.themeStudio');
  await until(
    () =>
      windows.evalIn<boolean>(
        STUDIO,
        `return document.querySelectorAll('dc-token-list [data-key]').length > 100;`,
      ),
    'the editor window shows the colors',
  );
}

/** Chooses a color in the list and types a value, as a person does. */
async function setColor(windows: DesktopWindows, value: string): Promise<void> {
  await windows.evalIn(
    STUDIO,
    `document.querySelector('dc-token-list [data-key="' + args.token + '"]').click();`,
    { token: TOKEN },
  );
  await until(
    () =>
      windows.evalIn<boolean>(
        STUDIO,
        `const row = document.querySelector('dc-token-list [data-key="' + args.token + '"]');
         return row.getAttribute('aria-current') === 'true' && !!document.querySelector('dc-color-editor input.hex');`,
        { token: TOKEN },
      ),
    'the color is in the editor',
  );
  await windows.evalIn(
    STUDIO,
    `const field = document.querySelector('dc-color-editor input.hex');
     field.focus();
     field.value = args.value;
     field.dispatchEvent(new Event('input', { bubbles: true }));
     field.dispatchEvent(new Event('change', { bubbles: true }));`,
    { value },
  );
}

const press = (windows: DesktopWindows, selector: string): Promise<void> =>
  windows.evalIn(STUDIO, `document.querySelector(args.selector).click();`, { selector });

const toolWindowColor = (app: DesktopAppSession): Promise<string> =>
  app.evalAsync(
    `const probe = document.body.appendChild(document.createElement('i'));
     probe.style.color = 'var(' + args.token + ')';
     const { color } = getComputedStyle(probe);
     probe.remove();
     return color;`,
    { token: TOKEN },
  );

test.describe('Real Desktop E2E: live color editor (Prompt 042)', () => {
  let fixture: TempFixtureWorkspace;
  let app: DesktopAppSession;
  let windows: DesktopWindows;
  let configDir: string;
  let awake: ChildProcess | null = null;

  test.beforeAll(async () => {
    // a sleeping display is no monitor for macOS: the grip needs the edges of the screen
    if (process.platform === 'darwin') {
      awake = spawn('caffeinate', ['-u', '-t', '60'], { stdio: 'ignore' });
      await new Promise((resolve) => setTimeout(resolve, 3_000)); // it takes a moment to wake up
    }
  });

  test.afterAll(() => {
    awake?.kill();
  });

  test.beforeEach(async () => {
    fixture = createTempFixtureWorkspace('dc-e2e-colors-');
    fs.writeFileSync(path.join(fixture.rootDir, 'unsaved.ts'), 'export const one = 1;\n');
    configDir = fs.mkdtempSync(path.join(path.dirname(fixture.rootDir), 'dc-e2e-colors-cfg-'));
    app = await launchDesktopApp({ workspaceRoot: fixture.rootDir, configDir, trusted: true });
    test.skip(!app.windows, 'tauri-driver drives one window only');
    windows = app.windows!;
  });

  test.afterEach(async () => {
    await app?.close();
    fixture?.cleanup();
    fs.rmSync(configDir, { recursive: true, force: true });
  });

  test('a second window with few rights changes the app live, saves a copy, and keeps its place', async () => {
    await openStudio(windows);

    // the rights of the window: its own commands, no files, no settings, not the other side
    const refused = await windows.evalIn<string[]>(
      STUDIO,
      `const calls = [['load_appearance_settings', {}], ['theme_studio_open', { title: 'x' }],
         ['theme_studio_host_send', { msg: { type: 'pickerOff' } }], ['load_user_themes', {}],
         ['plugin:event|emit', { event: 'dc://menu-action', payload: 'app.quit' }]];
       const out = [];
       for (const [name, args] of calls) {
         try { await window.__TAURI_INTERNALS__.invoke(name, args); } catch (err) {
           if (/not allowed/.test(String(err?.message ?? err))) out.push(name);
         }
       }
       return out;`,
    );
    expect(refused).toEqual([
      'load_appearance_settings',
      'theme_studio_open',
      'theme_studio_host_send',
      'load_user_themes',
      'plugin:event|emit',
    ]);

    await setColor(windows, '#ff0000');
    await expect.poll(() => toolWindowColor(app)).toBe('rgb(255, 0, 0)');

    // the grip at the lower edge
    const before = (await windows.list()).find(({ label }) => label === STUDIO)!;
    await windows.evalIn(
      STUDIO,
      `document.querySelector('dc-studio-grip').dispatchEvent(
         new KeyboardEvent('keydown', { key: 'ArrowUp', bubbles: true }));`,
    );
    const lower = await until(async () => {
      const now = (await windows.list()).find(({ label }) => label === STUDIO)!;
      return now.height < before.height ? now : null;
    }, 'the grip changes the height');
    expect(before.height - lower.height).toBe(40);
    expect([lower.x, lower.y, lower.width]).toEqual([before.x, before.y, before.width]);

    await press(windows, '[data-id="save"]');
    const themes = await until(
      async () =>
        JSON.parse(fs.readFileSync(path.join(configDir, 'user_themes.json'), 'utf8')) as {
          themes: { name: string; tokens: Record<string, string> }[];
        },
      'the theme is saved',
    );
    expect(themes.themes).toHaveLength(1);
    expect(themes.themes[0].tokens[TOKEN]).toBe('#ff0000');

    // nothing is unsaved: the close button closes, and the next start is at the same place
    await windows.close(STUDIO);
    await until(async () => !(await isOpen(windows)), 'the editor window is gone');
    expect(await toolWindowColor(app)).toBe('rgb(255, 0, 0)');
    await openStudio(windows);
    expect((await windows.list()).find(({ label }) => label === STUDIO)).toEqual(lower);
  });

  test('quitting asks about unsaved colors, and goes on after the answer', async () => {
    await openStudio(windows);
    await setColor(windows, '#00ff00');
    await expect.poll(() => toolWindowColor(app)).toBe('rgb(0, 255, 0)');

    const question = () =>
      windows.evalIn<boolean>(STUDIO, `return !!document.querySelector('[data-id="discard"]');`);
    await windows.menu('app.quit');
    await until(question, 'the editor asks before the app ends');
    // an impatient second and third attempt is no answer
    await windows.menu('app.quit');
    await windows.close(STUDIO);
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(windows.exited()).toBe(false);
    expect(await question()).toBe(true);

    // "Keep editing" takes the quit back
    await press(windows, '[data-id="keep"]');
    await until(async () => !(await question()), 'the question is gone');
    await windows.close(STUDIO);
    await until(question, 'the close button asks as well');
    await press(windows, '[data-id="keep"]');
    await until(async () => !(await question()), 'the question is gone again');

    await windows.menu('app.quit');
    await until(question, 'it asks again');
    await press(windows, '[data-id="discard"]').catch(() => undefined); // the app may be faster
    await until(async () => windows.exited(), 'the app ends after the answer');
    expect(fs.existsSync(path.join(configDir, 'user_themes.json'))).toBe(false);
  });

  test('quitting asks about unsaved files, also without the color editor', async () => {
    const file = path.join(fixture.rootDir, 'unsaved.ts');
    await until(
      () =>
        app.evalAsync<boolean>(
          `const row = [...document.querySelectorAll('dc-project-explorer [role="treeitem"], dc-project-explorer .tree-row')]
             .find((el) => (el.textContent || '').includes('unsaved.ts'));
           row?.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
           return !!row;`,
        ),
      'the file is in the tree',
    );
    await until(
      () =>
        app.evalAsync<boolean>(
          `return (document.querySelector('dc-super-editor .se-row[data-line="1"]')?.textContent || '')
             .includes('one = 1');`,
        ),
      'the file is open',
    );
    await app.evalAsync(
      `const field = document.querySelector('dc-super-editor textarea.se-ime-capture');
       field.focus();
       field.value = 'x';
       field.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText', data: 'x' }));`,
    );
    const button = (label: string, click = false) =>
      app.evalAsync<boolean>(
        `const found = [...document.querySelectorAll('dialog[open] button')]
           .find((el) => el.textContent.trim() === args.label);
         if (args.click) found?.click();
         return !!found;`,
        { label, click },
      );
    await until(
      () =>
        app.evalAsync<boolean>(
          `return (document.querySelector('dc-super-editor .se-row[data-line="1"]')?.textContent || '')
             .includes('xexport');`,
        ),
      'the edit is in the file',
    );
    await windows.menu('app.quit');
    await until(() => button('Discard Changes'), 'the app asks before it ends');
    await windows.menu('app.quit');
    await new Promise((resolve) => setTimeout(resolve, 500));
    expect(windows.exited()).toBe(false);
    expect(await button('Cancel', true)).toBe(true);
    await until(async () => !(await button('Discard Changes')), 'the question is gone');
    expect(windows.exited()).toBe(false);

    await windows.menu('app.quit');
    await until(() => button('Discard Changes'), 'it asks again');
    await button('Discard Changes', true).catch(() => undefined); // the app may be faster
    await until(async () => windows.exited(), 'the app ends after the answer');
    expect(fs.readFileSync(file, 'utf8')).toBe('export const one = 1;\n');
  });
});
