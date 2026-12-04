import { Injectable, computed, signal } from '@angular/core';

export type ToastSeverity = 'info' | 'success' | 'warning' | 'error';

export interface ToastMessage {
  readonly id: number;
  readonly title: string;
  readonly detail?: string;
  readonly severity: ToastSeverity;
}

@Injectable({ providedIn: 'root' })
export class ToastService {
  private nextId = 1;
  private readonly items = signal<readonly ToastMessage[]>([]);

  readonly toasts = computed(() => this.items());

  show(
    title: string,
    options?: { detail?: string; severity?: ToastSeverity; durationMs?: number },
  ): number {
    const id = this.nextId++;
    const severity = options?.severity ?? 'info';
    const message: ToastMessage = {
      id,
      title,
      detail: options?.detail,
      severity,
    };
    this.items.update((prev) => [...prev.slice(-4), message]);

    const durationMs = options?.durationMs ?? 4000;
    if (durationMs > 0) {
      setTimeout(() => this.dismiss(id), durationMs);
    }
    return id;
  }

  dismiss(id: number): void {
    this.items.update((prev) => prev.filter((item) => item.id !== id));
  }

  clear(): void {
    this.items.set([]);
  }
}
