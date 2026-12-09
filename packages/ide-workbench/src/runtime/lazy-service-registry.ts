import { Injectable } from '@angular/core';

/**
 * Lightweight zero-dependency root registry that allows lazily-loaded workbench
 * domain services to announce themselves synchronously when instantiated
 * (either via dynamic `import()` or direct DI / `TestBed.inject()`).
 */
@Injectable({ providedIn: 'root' })
export class WorkbenchServiceRegistry {
  private readonly instances = new Map<string, unknown>();
  private readonly listeners = new Map<string, Set<(instance: unknown) => void>>();

  register<T>(key: string, instance: T): void {
    this.instances.set(key, instance);
    const callbacks = this.listeners.get(key);
    if (callbacks) {
      for (const cb of callbacks) {
        cb(instance);
      }
    }
  }

  get<T>(key: string): T | null {
    return (this.instances.get(key) as T | undefined) ?? null;
  }

  onRegister<T>(key: string, listener: (instance: T) => void): void {
    const existing = this.instances.get(key);
    if (existing !== undefined) {
      listener(existing as T);
    }
    let set = this.listeners.get(key);
    if (!set) {
      set = new Set();
      this.listeners.set(key, set);
    }
    set.add(listener as (instance: unknown) => void);
  }
}
