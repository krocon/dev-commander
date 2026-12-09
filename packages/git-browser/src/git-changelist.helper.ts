import type { GitChangelistState } from './git-backend.api';

export class InMemoryChangelistStore {
  private state: GitChangelistState = {
    activeChangelistId: 'default',
    changelists: [{ id: 'default', name: 'Changes', comment: '', isDefault: true, files: [] }],
    shelf: [],
  };
  private readonly shelfPatches = new Map<string, string>();

  load(workingPaths: readonly string[]): GitChangelistState {
    const known = new Set(this.state.changelists.flatMap((c) => c.files));
    const missing = workingPaths.filter((p) => !known.has(p));
    if (missing.length > 0) {
      this.state = {
        ...this.state,
        changelists: this.state.changelists.map((c) =>
          c.isDefault ? { ...c, files: [...c.files, ...missing] } : c,
        ),
      };
    }
    return this.state;
  }

  create(name: string, comment = ''): GitChangelistState {
    const id = `cl-${Date.now()}`;
    this.state = {
      ...this.state,
      changelists: [...this.state.changelists, { id, name, comment, isDefault: false, files: [] }],
    };
    return this.state;
  }

  delete(changelistId: string): GitChangelistState {
    this.state = {
      ...this.state,
      changelists: this.state.changelists.filter((c) => c.isDefault || c.id !== changelistId),
    };
    return this.state;
  }

  assign(changelistId: string, files: readonly string[]): GitChangelistState {
    const moving = new Set(files);
    this.state = {
      ...this.state,
      changelists: this.state.changelists.map((c) => {
        const remaining = c.files.filter((f) => !moving.has(f));
        return c.id === changelistId
          ? { ...c, files: Array.from(new Set([...remaining, ...files])) }
          : { ...c, files: remaining };
      }),
    };
    return this.state;
  }

  shelve(name: string, files: readonly string[], baseCommit: string | null): GitChangelistState {
    const id = `shelf-${Date.now()}`;
    const patch = files.map((f) => `diff --git a/${f} b/${f}\n--- a/${f}\n+++ b/${f}`).join('\n');
    this.shelfPatches.set(id, patch);
    const moving = new Set(files);
    this.state = {
      ...this.state,
      changelists: this.state.changelists.map((c) => ({
        ...c,
        files: c.files.filter((f) => !moving.has(f)),
      })),
      shelf: [
        {
          id,
          name,
          createdAtMs: Date.now(),
          files: [...files],
          patchFile: `${id}.patch`,
          baseCommit,
        },
        ...this.state.shelf,
      ],
    };
    return this.state;
  }

  unshelve(
    shelfId: string,
    selectedFiles?: readonly string[],
    removeAfterUnshelve = true,
  ): GitChangelistState {
    const target = this.state.shelf.find((s) => s.id === shelfId);
    if (!target) return this.state;
    const restored = selectedFiles?.length ? selectedFiles : target.files;
    this.state = {
      ...this.state,
      changelists: this.state.changelists.map((c) =>
        c.isDefault ? { ...c, files: Array.from(new Set([...c.files, ...restored])) } : c,
      ),
      shelf: removeAfterUnshelve
        ? this.state.shelf.filter((s) => s.id !== shelfId)
        : this.state.shelf,
    };
    return this.state;
  }

  readPatch(shelfId: string): string {
    return this.shelfPatches.get(shelfId) ?? '';
  }
}
