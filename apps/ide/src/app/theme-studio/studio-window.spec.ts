import { STUDIO_WINDOW_NAME } from '@dev-commander/ide-workbench/theme-studio-api';
import { isStudioWindow } from './studio-window';

describe('isStudioWindow', () => {
  const scope = globalThis as { __TAURI_INTERNALS__?: unknown };
  const before = scope.__TAURI_INTERNALS__;
  afterEach(() => {
    if (before === undefined) {
      delete scope.__TAURI_INTERNALS__;
    } else {
      scope.__TAURI_INTERNALS__ = before;
    }
  });
  const label = (name: string) =>
    (scope.__TAURI_INTERNALS__ = { metadata: { currentWindow: { label: name } } });

  it('goes by the label of the desktop window', () => {
    label('theme-studio');
    expect(isStudioWindow({ name: '' })).toBe(true);
    label('main');
    expect(isStudioWindow({ name: STUDIO_WINDOW_NAME })).toBe(false);
    label('editor-tab-1');
    expect(isStudioWindow({ name: '' })).toBe(false);
  });

  it('goes by the name of the window in a browser', () => {
    delete scope.__TAURI_INTERNALS__;
    expect(isStudioWindow({ name: STUDIO_WINDOW_NAME })).toBe(true);
    expect(isStudioWindow({ name: '' })).toBe(false);
  });
});
