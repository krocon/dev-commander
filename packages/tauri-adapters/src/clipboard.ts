import {
  type SystemClipboardRead,
  readNavigatorClipboardText,
} from '@dev-commander/super-editor/core';
import { invokeCommand, isDesktopRuntime } from './ipc';

/** No clipboard API is reachable (browser without `navigator.clipboard`, insecure context). */
export class ClipboardUnavailableError extends Error {
  constructor() {
    super('The clipboard is not available');
    this.name = 'ClipboardUnavailableError';
  }
}

/**
 * System clipboard behind the `clipboard_*` commands (`apps/ide/src-tauri/src/clipboard_commands.rs`).
 *
 * Desktop: native write and read in Rust (size-checked there), so they work after an `await`
 * without a live user gesture (WebKitGTK rejects `navigator.clipboard` then) and reading never
 * hits WebKit's "Paste" callout, which blocks the WebView (Prompt 036). Web mode and Vitest:
 * `navigator.clipboard`.
 */
export class TauriClipboardBackend {
  async writeText(text: string): Promise<void> {
    if (isDesktopRuntime()) {
      await invokeCommand<void>('clipboard_write_text', { text });
      return;
    }
    if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
      throw new ClipboardUnavailableError();
    }
    await navigator.clipboard.writeText(text);
  }

  /**
   * Reads plain text for `Compare with Clipboard`: exactly one of `text` / `empty` /
   * `unavailable`, never a fallback to an internal copy ring. Text above the compare limits
   * rejects with `errors.compare.tooLarge` / `errors.compare.tooManyLines` (checked in Rust on
   * desktop, before the text reaches the WebView).
   */
  async readSystemText(): Promise<SystemClipboardRead> {
    if (isDesktopRuntime()) {
      return invokeCommand<SystemClipboardRead>('clipboard_read_text');
    }
    return readNavigatorClipboardText();
  }
}
