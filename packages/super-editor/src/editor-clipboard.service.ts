import { Injectable, computed, signal } from '@angular/core';

export interface ClipboardHistoryEntry {
  readonly id: string;
  readonly text: string;
  readonly preview: string;
  readonly lineCount: number;
  readonly wholeLine: boolean;
  readonly copiedAtMs: number;
}

const MAX_HISTORY_ITEMS = 30;
let clipSeq = 1;

@Injectable({ providedIn: 'root' })
export class EditorClipboardService {
  private readonly entriesState = signal<readonly ClipboardHistoryEntry[]>([]);

  readonly history = computed(() => this.entriesState());
  readonly latest = computed(() => this.entriesState()[0] ?? null);

  async copyText(text: string, wholeLine = false): Promise<ClipboardHistoryEntry> {
    const entry = this.record(text, wholeLine);
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
        await navigator.clipboard.writeText(text);
      }
    } catch {
      // Headless / permission-restricted browser fallback uses internal ring.
    }
    return entry;
  }

  async readText(): Promise<{ readonly text: string; readonly wholeLine: boolean }> {
    const latest = this.entriesState()[0];
    try {
      if (typeof navigator !== 'undefined' && navigator.clipboard?.readText) {
        const sys = await navigator.clipboard.readText();
        if (sys) {
          const isSameAsLatest = latest && latest.text === sys;
          return { text: sys, wholeLine: Boolean(isSameAsLatest && latest.wholeLine) };
        }
      }
    } catch {
      // Fall back to internal clipboard history ring.
    }
    return {
      text: latest?.text ?? '',
      wholeLine: latest?.wholeLine ?? false,
    };
  }

  record(text: string, wholeLine = false): ClipboardHistoryEntry {
    const normalized = text.replace(/\r\n/g, '\n');
    const firstLine = normalized.split('\n')[0]?.trim() ?? '';
    const lineCount = normalized.split('\n').length;
    const preview = firstLine.length > 72 ? `${firstLine.slice(0, 72)}...` : firstLine || '(empty)';
    const entry: ClipboardHistoryEntry = {
      id: `clip-${clipSeq++}`,
      text: normalized,
      preview,
      lineCount,
      wholeLine,
      copiedAtMs: Date.now(),
    };

    this.entriesState.update((prev) => {
      const deduped = prev.filter((item) => item.text !== normalized);
      return [entry, ...deduped].slice(0, MAX_HISTORY_ITEMS);
    });
    return entry;
  }

  clear(): void {
    this.entriesState.set([]);
  }
}
