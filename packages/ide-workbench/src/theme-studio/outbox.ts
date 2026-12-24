import { StudioMsg } from './theme-studio.models';

/**
 * Sends one message after the other: the commands run on several threads in Rust, two calls at
 * once could overtake each other. While one is on its way, the next ones wait; two that `merge`
 * can join become one, so a slider never builds a queue.
 */
export class Outbox<M> {
  private queue: { msg: M; done: (() => void)[]; failed: ((e: unknown) => void)[] }[] = [];
  private busy = false;

  constructor(
    private readonly post: (msg: M) => Promise<void>,
    private readonly merge: (first: M, second: M) => M | null = () => null,
  ) {}

  send(msg: M): Promise<void> {
    return new Promise((resolve, reject) => {
      const last = this.queue.at(-1);
      const joined = last ? this.merge(last.msg, msg) : null;
      if (last && joined !== null) {
        last.msg = joined;
        last.done.push(resolve);
        last.failed.push(reject);
        return;
      }
      this.queue.push({ msg, done: [resolve], failed: [reject] });
      void this.pump();
    });
  }

  private async pump(): Promise<void> {
    if (this.busy) {
      return;
    }
    this.busy = true;
    for (let next = this.queue.shift(); next; next = this.queue.shift()) {
      try {
        await this.post(next.msg);
        next.done.forEach((f) => f());
      } catch (e) {
        next.failed.forEach((f) => f(e));
      }
    }
    this.busy = false;
  }
}

/** What waits is joined: a draft replaces everything before it, patches add up. */
export function mergeStates(a: StudioMsg, b: StudioMsg): StudioMsg | null {
  if (a.type !== 'patch' && a.type !== 'draft') {
    return null;
  }
  if (b.type === 'draft') {
    return b;
  }
  return b.type === 'patch' ? { ...a, tokens: { ...a.tokens, ...b.tokens }, dirty: b.dirty } : null;
}
