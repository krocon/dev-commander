import { Injectable, computed, inject, signal } from '@angular/core';
import { I18nService } from '../i18n/i18n.service';

export type ToastSeverity = 'info' | 'success' | 'warning' | 'error';

export interface ToastMessage {
  readonly id: number;
  readonly title: string;
  readonly detail?: string;
  readonly severity: ToastSeverity;
}

@Injectable({ providedIn: 'root' })
export class ToastService {
  private readonly i18n = inject(I18nService, { optional: true });
  private nextId = 1;
  private readonly items = signal<readonly ToastMessage[]>([]);
  private readonly timers = new Map<number, ReturnType<typeof setTimeout>>();

  readonly toasts = computed(() => this.items());

  show(
    title: string,
    options?: { detail?: string; severity?: ToastSeverity; durationMs?: number },
  ): number {
    const id = this.nextId++;
    const severity = options?.severity ?? 'info';
    let detail = options?.detail;
    if (detail && this.i18n && detail.trim().startsWith('{') && detail.trim().endsWith('}')) {
      detail = this.i18n.formatBackendError(detail);
    }
    const message: ToastMessage = {
      id,
      title,
      detail,
      severity,
    };
    const prev = this.items();
    const kept = prev.slice(-4);
    for (const evicted of prev.slice(0, Math.max(0, prev.length - 4))) {
      this.clearTimer(evicted.id);
    }
    this.items.set([...kept, message]);

    const durationMs = options?.durationMs ?? 4000;
    if (durationMs > 0) {
      const handle = setTimeout(() => this.dismiss(id), durationMs);
      this.timers.set(id, handle);
    }
    return id;
  }

  dismiss(id: number): void {
    this.clearTimer(id);
    this.items.update((prev) => prev.filter((item) => item.id !== id));
  }

  clear(): void {
    for (const handle of this.timers.values()) {
      clearTimeout(handle);
    }
    this.timers.clear();
    this.items.set([]);
  }

  private clearTimer(id: number): void {
    const handle = this.timers.get(id);
    if (handle !== undefined) {
      clearTimeout(handle);
      this.timers.delete(id);
    }
  }
}
