import { WritableSignal } from '@angular/core';
import { FsChangeEvent, ProjectTreeNode } from './project-explorer.models';

/** The parts of the project tree the refresher reads and updates. */
export interface ExplorerFsRefreshHost {
  /** Directory path -> its listed entries, for every directory the tree has read. */
  readonly children: WritableSignal<ReadonlyMap<string, readonly ProjectTreeNode[]>>;
  readonly expanded: WritableSignal<ReadonlySet<string>>;
  /** Root of the open project that contains `dirPath`, if any. */
  rootOf(dirPath: string): string | undefined;
  /** Lists `dirPath`; rejects when it is gone or outside every open project. */
  read(dirPath: string): Promise<readonly ProjectTreeNode[]>;
}

/**
 * Applies changes made outside the IDE (another editor, a CLI agent, `git checkout`, a build)
 * to the loaded part of the project tree. Only directories the tree has already read are read
 * again, without a loading indicator; overlapping batches share one refresh run.
 */
export class ExplorerFsRefresher {
  private readonly pending = new Set<string>();
  private running: Promise<void> | null = null;

  constructor(private readonly host: ExplorerFsRefreshHost) {}

  apply(events: readonly FsChangeEvent[]): Promise<void> {
    const loaded = this.host.children();
    for (const event of events) {
      const path = event.path.replace(/\\/g, '/');
      const parent = path.slice(0, path.lastIndexOf('/'));
      if (loaded.has(parent)) {
        this.pending.add(parent);
      }
      if (loaded.has(path)) {
        if (event.kind === 'removed') {
          this.forget(path);
        } else {
          this.pending.add(path);
        }
      }
    }
    return (this.running ??= this.drain());
  }

  private async drain(): Promise<void> {
    try {
      for (const dir of this.pending) {
        // A Set iterates entries added meanwhile; a deleted one may be added again.
        this.pending.delete(dir);
        await this.refresh(dir);
      }
    } finally {
      // Cleared in the same turn as the last look at `pending`, so a later batch runs again.
      this.running = null;
    }
  }

  private async refresh(dir: string): Promise<void> {
    if (!this.host.children().has(dir)) {
      return;
    }
    try {
      const listed = await this.host.read(dir);
      this.host.children.update((prev) => new Map(prev).set(dir, listed));
    } catch {
      // Removed or renamed in the meantime; its parent is refreshed by the same change.
      this.forget(dir);
    }
  }

  /** Drops the cached content and expansion of a directory that no longer exists. */
  private forget(dir: string): void {
    if (this.host.rootOf(dir) === dir) {
      return;
    }
    const gone = (key: string): boolean => key === dir || key.startsWith(`${dir}/`);
    this.host.children.update((prev) => new Map([...prev].filter(([key]) => !gone(key))));
    this.host.expanded.update((prev) => new Set([...prev].filter((key) => !gone(key))));
  }
}
