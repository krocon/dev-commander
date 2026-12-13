import {
  ClipboardUnavailableError,
  TauriClipboardBackend,
} from '@dev-commander/tauri-adapters/clipboard';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { IdeBackendApi } from './core/backend/ide-backend.api';

const originalClipboard = Object.getOwnPropertyDescriptor(navigator, 'clipboard');

function stubNavigatorClipboard(value: unknown): void {
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value });
}

/** Desktop runtime as `@tauri-apps/api` detects it (`isTauri`) plus a recording `invoke`. */
function stubDesktop(invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown>) {
  const g = globalThis as Record<string, unknown>;
  g['isTauri'] = true;
  g['__TAURI_INTERNALS__'] = { transformCallback: vi.fn(() => 1), invoke: vi.fn(invoke) };
}

describe('TauriClipboardBackend contract (native clipboard write)', () => {
  afterEach(() => {
    delete (globalThis as Record<string, unknown>)['__TAURI_INTERNALS__'];
    delete (globalThis as Record<string, unknown>)['isTauri'];
    if (originalClipboard) {
      Object.defineProperty(navigator, 'clipboard', originalClipboard);
    } else {
      delete (navigator as unknown as Record<string, unknown>)['clipboard'];
    }
  });

  it('writes through clipboard_write_text on the desktop, never through the WebView', async () => {
    const invoked: { cmd: string; args: Record<string, unknown> }[] = [];
    stubDesktop(async (cmd, args = {}) => {
      invoked.push({ cmd, args });
      return null;
    });
    const webviewWrite = vi.fn(async () => undefined);
    stubNavigatorClipboard({ writeText: webviewWrite });

    await new TauriClipboardBackend().writeText('https://github.com/o/r/blob/abc/a.ts#L2-L4');

    expect(invoked).toEqual([
      {
        cmd: 'clipboard_write_text',
        args: { text: 'https://github.com/o/r/blob/abc/a.ts#L2-L4' },
      },
    ]);
    expect(webviewWrite).not.toHaveBeenCalled();
  });

  it('passes a Rust error through instead of reporting success', async () => {
    stubDesktop(async () => {
      throw {
        code: 'InvalidInput',
        message: 'The text is too large for the clipboard (2097152 bytes, limit 1048576 bytes).',
        messageKey: 'errors.clipboard.tooLarge',
        params: { size: '2097152', limit: '1048576' },
      };
    });
    await expect(new TauriClipboardBackend().writeText('x')).rejects.toMatchObject({
      messageKey: 'errors.clipboard.tooLarge',
    });
  });

  it('falls back to navigator.clipboard in web mode and reports a missing clipboard', async () => {
    const webviewWrite = vi.fn(async () => undefined);
    stubNavigatorClipboard({ writeText: webviewWrite });
    const backend = new TauriClipboardBackend();
    await backend.writeText('copied');
    expect(webviewWrite).toHaveBeenCalledWith('copied');

    stubNavigatorClipboard(undefined);
    await expect(backend.writeText('copied')).rejects.toBeInstanceOf(ClipboardUnavailableError);
  });

  it('is what IdeBackendApi.writeClipboardText uses', async () => {
    const write = vi
      .spyOn(TauriClipboardBackend.prototype, 'writeText')
      .mockResolvedValue(undefined);
    await new IdeBackendApi().writeClipboardText('https://example.com/');
    expect(write).toHaveBeenCalledWith('https://example.com/');
    write.mockRestore();
  });
});
