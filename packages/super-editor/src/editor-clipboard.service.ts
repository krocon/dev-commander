import { Injectable, computed, inject, signal } from '@angular/core';
import {
  EDITOR_SYSTEM_CLIPBOARD,
  SystemClipboardRead,
  readNavigatorClipboardText,
} from './editor-compare-clipboard.models';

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
  private readonly systemClipboard = inject(EDITOR_SYSTEM_CLIPBOARD, { optional: true });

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

  /**
   * Honest read of the system clipboard for `Compare with Clipboard` (Prompt 036): exactly one
   * of `text` / `empty` / `unavailable`. Unlike {@link readText} there is no fallback to the
   * internal ring and nothing is recorded (a comparison must not change the clipboard history).
   * Uses the host's native reader when provided (IDE: `clipboard_read_text`), else
   * `navigator.clipboard`. Text above the compare limits rejects with the limit error.
   */
  readSystemText(): Promise<SystemClipboardRead> {
    return this.systemClipboard
      ? this.systemClipboard.readSystemText()
      : readNavigatorClipboardText();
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
