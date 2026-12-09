import type { GitChangelistState, GitHunkPatchRequest } from './git-backend.api';

export function parseUnifiedDiffHunks(unifiedDiff: string): readonly GitHunkPatchRequest[] {
  const hunks: GitHunkPatchRequest[] = [];
  let currentFile = '';
  let cur: {
    filePath: string;
    oldStart: number;
    oldCount: number;
    newStart: number;
    newCount: number;
    lines: string[];
  } | null = null;
  for (const line of unifiedDiff.split('\n')) {
    if (line.startsWith('diff --git ')) {
      if (cur) {
        hunks.push(cur);
        cur = null;
      }
      const m = /\sb\/(.+)$/.exec(line);
      currentFile = m ? m[1].replace(/^"|"$/g, '') : '';
    } else if (line.startsWith('@@ ')) {
      if (cur) hunks.push(cur);
      const m = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/.exec(line);
      if (m && currentFile) {
        cur = {
          filePath: currentFile,
          oldStart: Number(m[1]),
          oldCount: m[2] ? Number(m[2]) : 1,
          newStart: Number(m[3]),
          newCount: m[4] ? Number(m[4]) : 1,
          lines: [],
        };
      }
    } else if (cur && (line.startsWith(' ') || line.startsWith('+') || line.startsWith('-'))) {
      cur.lines.push(line);
    }
  }
  if (cur) hunks.push(cur);
  return hunks;
}

export function buildUnifiedHunkPatch(req: GitHunkPatchRequest): string {
  const selected = req.selectedLineIndices ? new Set(req.selectedLineIndices) : null;
  const filtered: string[] = [];
  let oldCount = 0;
  let newCount = 0;
  req.lines.forEach((line, idx) => {
    if (line.startsWith('+')) {
      if (!selected || selected.has(idx)) {
        filtered.push(line);
        newCount += 1;
      }
    } else if (line.startsWith('-')) {
      if (!selected || selected.has(idx)) {
        filtered.push(line);
        oldCount += 1;
      } else {
        filtered.push(` ${line.slice(1)}`);
        oldCount += 1;
        newCount += 1;
      }
    } else {
      filtered.push(line);
      oldCount += 1;
      newCount += 1;
    }
  });
  return `diff --git a/${req.filePath} b/${req.filePath}\n--- a/${req.filePath}\n+++ b/${req.filePath}\n@@ -${req.oldStart},${oldCount} +${req.newStart},${newCount} @@\n${filtered.join('\n')}\n`;
}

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
