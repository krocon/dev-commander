/** Quiet period before inlay hints / code lenses are re-requested after the text changed. */
export const LSP_DECORATION_REFRESH_DELAY_MS = 250;

/**
 * Decides when a per-file request that depends on the current text has to be issued again.
 *
 * `request()` is called on every evaluation with a key for the text (a hash). The first request
 * of a file goes out at once, so decorations appear on open. Every later key change - which each
 * keystroke and scroll step causes - only restarts a quiet-period timer, so a typing burst ends in
 * one request for the final text instead of one per keystroke. Calls with an unchanged key do
 * nothing.
 */
export class DebouncedTextRefresh {
  private readonly requestedKeys = new Map<string, string>();
  private readonly timers = new Map<string, ReturnType<typeof setTimeout>>();

  constructor(private readonly delayMs = LSP_DECORATION_REFRESH_DELAY_MS) {}

  request(filePath: string, textKey: string, run: () => void): void {
    const requestedKey = this.requestedKeys.get(filePath);
    if (requestedKey === textKey) {
      return;
    }
    this.requestedKeys.set(filePath, textKey);
    this.cancelTimer(filePath);
    if (requestedKey === undefined) {
      run();
      return;
    }
    this.timers.set(
      filePath,
      setTimeout(() => {
        this.timers.delete(filePath);
        run();
      }, this.delayMs),
    );
  }

  /** Forgets every file and drops pending requests. */
  clear(): void {
    for (const timer of this.timers.values()) {
      clearTimeout(timer);
    }
    this.timers.clear();
    this.requestedKeys.clear();
  }

  private cancelTimer(filePath: string): void {
    const pending = this.timers.get(filePath);
    if (pending !== undefined) {
      clearTimeout(pending);
      this.timers.delete(filePath);
    }
  }
}
