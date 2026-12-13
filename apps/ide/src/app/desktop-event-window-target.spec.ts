import {
  listenDesktopEvent,
  listenDesktopEventForThisWindow,
} from '@dev-commander/tauri-adapters/ipc';
import { afterEach, describe, expect, it, vi } from 'vitest';

/**
 * Native menu actions reach the frontend as `dc://menu-action`. Tauri delivers an
 * `emit_to(label)` to listeners targeting that window and to every listener targeting `Any`, so
 * only a window-targeted listener keeps `Compare with Clipboard` (sent with `emit_to` to the
 * focused window, menu.rs) in exactly one window. Broadcasts (`emit`) still reach it.
 */
function stubDesktop(label: string): { cmd: string; args: Record<string, unknown> }[] {
  const invoked: { cmd: string; args: Record<string, unknown> }[] = [];
  const g = globalThis as Record<string, unknown>;
  g['isTauri'] = true;
  g['__TAURI_INTERNALS__'] = {
    transformCallback: vi.fn(() => 7),
    invoke: vi.fn(async (cmd: string, args: Record<string, unknown> = {}) => {
      invoked.push({ cmd, args });
      return 1;
    }),
    metadata: {
      currentWindow: { label },
      currentWebview: { windowLabel: label, label },
    },
  };
  return invoked;
}

describe('desktop event listeners and their Tauri target', () => {
  afterEach(() => {
    delete (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'];
    delete (globalThis as Record<string, unknown>)['isTauri'];
  });

  it('registers the window listener for its own webview window, not for Any', async () => {
    const invoked = stubDesktop('editor-tab-3');

    await listenDesktopEventForThisWindow<string>('dc://menu-action', () => undefined);

    const listens = invoked.filter((call) => call.cmd === 'plugin:event|listen');
    expect(listens).toHaveLength(1);
    expect(listens[0]?.args['event']).toBe('dc://menu-action');
    expect(listens[0]?.args['target']).toEqual({ kind: 'WebviewWindow', label: 'editor-tab-3' });
  });

  it('the plain listener still targets Any (used for app-wide events)', async () => {
    const invoked = stubDesktop('main');

    await listenDesktopEvent<string>('dc://close-requested', () => undefined);

    const listens = invoked.filter((call) => call.cmd === 'plugin:event|listen');
    expect(listens[0]?.args['target']).toEqual({ kind: 'Any' });
  });
});
