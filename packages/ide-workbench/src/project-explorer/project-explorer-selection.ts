import { WritableSignal, computed, signal } from '@angular/core';
import { FlatTreeRow } from './project-explorer.models';

/**
 * Selection of the project tree. `lead` is the row that carries the keyboard focus; it is owned by
 * the explorer service, which also moves it on its own (reveal, create, rename). A multi-selection
 * is only in effect while it contains the lead row, so it falls back to the lead row alone as soon
 * as the lead moves to a row outside of it.
 */
export class ExplorerSelection {
  private readonly multi = signal<ReadonlySet<string>>(new Set());
  /** Row a Shift range starts from. */
  private anchorPath: string | null = null;

  constructor(
    private readonly lead: WritableSignal<string | null>,
    private readonly visibleRows: () => readonly FlatTreeRow[],
  ) {}

  /** All selected paths, the lead row included. */
  readonly paths = computed<ReadonlySet<string>>(() => {
    const lead = this.lead();
    if (!lead) {
      return new Set<string>();
    }
    const multi = this.multi();
    return multi.size > 1 && multi.has(lead) ? multi : new Set([lead]);
  });

  /** Selected rows in tree order; rows hidden by a collapsed folder or the filter are left out. */
  readonly rows = computed<readonly FlatTreeRow[]>(() => {
    const paths = this.paths();
    return paths.size === 0 ? [] : this.visibleRows().filter((row) => paths.has(row.node.path));
  });

  /** Selects one row and drops any multi-selection. */
  select(path: string | null): void {
    this.multi.set(new Set());
    this.anchorPath = path;
    this.lead.set(path);
  }

  /** Adds a row to the selection or takes it out again (Cmd/Ctrl+click). */
  toggle(path: string): void {
    const next = new Set(this.paths());
    let lead: string | null = path;
    if (next.has(path)) {
      next.delete(path);
      const previousLead = this.lead();
      lead = previousLead !== path ? previousLead : ([...next].pop() ?? null);
    } else {
      next.add(path);
    }
    this.multi.set(next);
    this.anchorPath = lead;
    this.lead.set(lead);
  }

  /** Selects every visible row between the anchor row and `path` (Shift+click, Shift+arrows). */
  selectRange(path: string): void {
    const rows = this.visibleRows();
    const to = rows.findIndex((row) => row.node.path === path);
    if (to < 0) {
      return;
    }
    const anchor =
      this.anchorPath !== null && this.paths().has(this.anchorPath) ? this.anchorPath : this.lead();
    const from = anchor === null ? -1 : rows.findIndex((row) => row.node.path === anchor);
    if (from < 0) {
      this.select(path);
      return;
    }
    const range = rows.slice(Math.min(from, to), Math.max(from, to) + 1);
    this.multi.set(new Set(range.map((row) => row.node.path)));
    this.anchorPath = anchor;
    this.lead.set(path);
  }
}
