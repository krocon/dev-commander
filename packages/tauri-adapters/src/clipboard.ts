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
 * Desktop: native write in Rust (size-checked there), so it works after an `await` without a
 * live user gesture (WebKitGTK rejects `navigator.clipboard` then). Web mode and Vitest:
 * `navigator.clipboard`. Prompt 036 adds the read path to this class.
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
}
