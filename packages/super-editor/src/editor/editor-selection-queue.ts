interface QueuedRequest {
  readonly view: string;
  readonly run: () => Promise<void>;
}

/**
 * Sends the selection changes of the pointer to the backend one after the other.
 *
 * Every request is its own IPC call that the backend runs on a thread pool, so two calls sent
 * at once can arrive in the wrong order. A double click sends "set caret" and "select word";
 * swapped, the word was no longer selected.
 */
export class EditorSelectionQueue {
  private queued: QueuedRequest[] = [];
  private running = false;

  /** For a request that sets the whole selection of `view`: waiting ones are outdated. */
  replace(view: string, run: () => Promise<void>): void {
    this.queued = this.queued.filter((item) => item.view !== view);
    this.append(view, run);
  }

  /** For a request that builds on the current selection, e.g. toggling one more caret. */
  append(view: string, run: () => Promise<void>): void {
    this.queued.push({ view, run });
    if (!this.running) {
      void this.drain();
    }
  }

  private async drain(): Promise<void> {
    this.running = true;
    // The first request starts synchronously, a single click does not get slower.
    for (let next = this.queued.shift(); next; next = this.queued.shift()) {
      const request = next.run();
      // Failures stay visible as unhandled rejections but do not stop the queue.
      void request.then(() => undefined);
      await request.catch(() => undefined);
    }
    this.running = false;
  }
}
