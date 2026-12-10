import { Injectable, computed, inject, signal } from '@angular/core';
import { ActionCatalogService } from '../actions/action-catalog.service';
import { ThemeService } from '../theme.service';

export type PaletteItemKind = 'action' | 'file' | 'theme' | 'setting';

export interface PaletteExtraItem {
  readonly id: string;
  readonly title: string;
  readonly detail: string;
  readonly kind: PaletteItemKind;
  readonly searchAliases?: readonly string[];
  readonly run: () => void;
}

export interface CommandHistoryEntry {
  readonly id: string;
  readonly title: string;
  readonly detail: string;
  readonly kind: PaletteItemKind;
  readonly shortcut?: string;
  readonly timestamp: number;
  readonly count: number;
}

const HISTORY_STORAGE_KEY = 'dc.commandPalette.history.v1';
const MAX_HISTORY_ENTRIES = 30;
export const PINNED_RECENT_LIMIT = 5;

export function formatHistoryTimestamp(timestamp: number, now = Date.now()): string {
  const diffMs = Math.max(0, now - timestamp);
  if (diffMs < 60_000) {
    return 'just now';
  }
  if (diffMs < 3_600_000) {
    return `${Math.floor(diffMs / 60_000)}m ago`;
  }
  if (diffMs < 86_400_000) {
    return `${Math.floor(diffMs / 3_600_000)}h ago`;
  }
  return `${Math.floor(diffMs / 86_400_000)}d ago`;
}

function isPaletteItemKind(value: unknown): value is PaletteItemKind {
  return value === 'action' || value === 'file' || value === 'theme' || value === 'setting';
}

function readStoredHistory(): CommandHistoryEntry[] {
  if (typeof localStorage === 'undefined') {
    return [];
  }
  try {
    const raw = localStorage.getItem(HISTORY_STORAGE_KEY);
    if (!raw) {
      return [];
    }
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) {
      return [];
    }
    const valid: CommandHistoryEntry[] = [];
    for (const item of parsed) {
      if (typeof item !== 'object' || item === null) {
        continue;
      }
      const rec = item as Record<string, unknown>;
      if (
        typeof rec['id'] === 'string' &&
        typeof rec['title'] === 'string' &&
        typeof rec['detail'] === 'string' &&
        isPaletteItemKind(rec['kind']) &&
        typeof rec['timestamp'] === 'number'
      ) {
        valid.push({
          id: rec['id'],
          title: rec['title'],
          detail: rec['detail'],
          kind: rec['kind'],
          shortcut: typeof rec['shortcut'] === 'string' ? rec['shortcut'] : undefined,
          timestamp: rec['timestamp'],
          count: typeof rec['count'] === 'number' && rec['count'] > 0 ? rec['count'] : 1,
        });
      }
    }
    return valid.sort((a, b) => b.timestamp - a.timestamp).slice(0, MAX_HISTORY_ENTRIES);
  } catch {
    return [];
  }
}

function writeStoredHistory(entries: readonly CommandHistoryEntry[]): void {
  if (typeof localStorage === 'undefined') {
    return;
  }
  try {
    localStorage.setItem(HISTORY_STORAGE_KEY, JSON.stringify(entries));
  } catch {
    // Ignore storage quota or private-mode restrictions.
  }
}

@Injectable({ providedIn: 'root' })
export class CommandHistoryService {
  private readonly catalog = inject(ActionCatalogService);
  private readonly themeService = inject(ThemeService);

  private readonly history = signal<readonly CommandHistoryEntry[]>(readStoredHistory());
  private readonly runners = new Map<string, () => void>();

  readonly entries = computed(() => this.history());
  readonly lastEntry = computed(() => this.history()[0] ?? null);

  recentTop(limit = PINNED_RECENT_LIMIT): readonly CommandHistoryEntry[] {
    return this.history().slice(0, Math.max(0, limit));
  }

  record(
    entry: {
      readonly id: string;
      readonly title: string;
      readonly detail: string;
      readonly kind: PaletteItemKind;
      readonly shortcut?: string;
    },
    run?: () => void,
    now = Date.now(),
  ): void {
    if (run) {
      this.runners.set(entry.id, run);
    }
    this.history.update((prev) => {
      const existing = prev.find((item) => item.id === entry.id);
      const nextEntry: CommandHistoryEntry = {
        id: entry.id,
        title: entry.title,
        detail: entry.detail,
        kind: entry.kind,
        shortcut: entry.shortcut,
        timestamp: now,
        count: (existing?.count ?? 0) + 1,
      };
      const merged = [nextEntry, ...prev.filter((item) => item.id !== entry.id)].slice(
        0,
        MAX_HISTORY_ENTRIES,
      );
      writeStoredHistory(merged);
      return merged;
    });
  }

  resolveRunner(id: string): (() => void) | null {
    const cached = this.runners.get(id);
    if (cached) {
      return cached;
    }
    if (id.startsWith('action:')) {
      const actionId = id.slice('action:'.length);
      if (this.catalog.actions().some((a) => a.id === actionId)) {
        return () => {
          if (this.catalog.isEnabled(actionId)) {
            this.catalog.execute(actionId);
          }
        };
      }
    }
    if (id.startsWith('theme:')) {
      const themeId = id.slice('theme:'.length);
      if (this.themeService.themes().some((t) => t.id === themeId)) {
        return () => this.themeService.setIdeTheme(themeId, { linkEditor: true });
      }
    }
    return null;
  }

  repeatLastCommand(): boolean {
    const last = this.lastEntry();
    if (!last) {
      return false;
    }
    const runner = this.resolveRunner(last.id);
    if (!runner) {
      return false;
    }
    this.record(last, runner);
    runner();
    return true;
  }

  clear(): void {
    this.history.set([]);
    this.runners.clear();
    writeStoredHistory([]);
  }
}

export function fuzzyScore(query: string, target: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return 1;
  const t = target.toLowerCase();
  if (t === q) return 1000;
  if (t.startsWith(q)) return 600 - t.length;
  const idx = t.indexOf(q);
  if (idx >= 0) return 300 - idx;

  let qi = 0;
  let consecutive = 0;
  let score = 0;
  for (let ti = 0; ti < t.length && qi < q.length; ti++) {
    if (t[ti] === q[qi]) {
      qi++;
      consecutive++;
      score += 10 + consecutive * 4;
    } else {
      consecutive = 0;
    }
  }
  return qi === q.length ? score : 0;
}
