/**
 * Creates a lightweight async proxy around a lazily imported backend implementation.
 * All method calls dynamically load and cache the underlying backend on first use,
 * while optional `staticProps` (such as `isBrowserFake` / `isDesktopLive` or explicitly
 * `undefined` optional capabilities) are served synchronously without triggering loading.
 *
 * Wrapper functions are cached on the proxy target and standard property traps
 * (`has`, `getOwnPropertyDescriptor`, `set`, `defineProperty`, `deleteProperty`)
 * are implemented so unit-test spies (`vi.spyOn`) work transparently.
 */
export function createLazyBackendProxy<T extends object>(
  loader: () => Promise<T>,
  staticProps?: Partial<Record<keyof T, unknown>>,
): T {
  let cached: Promise<T> | null = null;
  const load = (): Promise<T> => {
    if (!cached) {
      cached = loader();
    }
    return cached;
  };
  const target = {} as Record<PropertyKey, unknown>;

  const hasStaticProp = (prop: PropertyKey): boolean =>
    staticProps !== undefined && Object.prototype.hasOwnProperty.call(staticProps, prop);

  const ensureMethodWrapper = (prop: PropertyKey): unknown => {
    if (Object.prototype.hasOwnProperty.call(target, prop)) {
      return target[prop];
    }
    if (hasStaticProp(prop)) {
      const value = staticProps![prop as keyof T];
      if (value === undefined) {
        return undefined;
      }
      target[prop] = value;
      return value;
    }
    if (prop === 'then' || typeof prop === 'symbol') {
      return undefined;
    }
    const fn = (...args: unknown[]) =>
      load().then((impl) => {
        const member = (impl as Record<PropertyKey, unknown>)[prop];
        if (typeof member !== 'function') {
          return member;
        }
        return (member as (...a: unknown[]) => unknown).apply(impl, args);
      });
    target[prop] = fn;
    return fn;
  };

  return new Proxy(target as T, {
    get(_t, prop) {
      return ensureMethodWrapper(prop);
    },
    has(_t, prop) {
      if (Object.prototype.hasOwnProperty.call(target, prop)) {
        return true;
      }
      if (hasStaticProp(prop)) {
        return staticProps![prop as keyof T] !== undefined;
      }
      return prop !== 'then' && typeof prop !== 'symbol';
    },
    getOwnPropertyDescriptor(_t, prop) {
      if (Object.prototype.hasOwnProperty.call(target, prop)) {
        return Reflect.getOwnPropertyDescriptor(target, prop);
      }
      if (hasStaticProp(prop) && staticProps![prop as keyof T] === undefined) {
        return undefined;
      }
      if (prop === 'then' || typeof prop === 'symbol') {
        return undefined;
      }
      ensureMethodWrapper(prop);
      return Reflect.getOwnPropertyDescriptor(target, prop);
    },
    set(_t, prop, value) {
      target[prop] = value;
      return true;
    },
    defineProperty(_t, prop, descriptor) {
      return Reflect.defineProperty(target, prop, descriptor);
    },
    deleteProperty(_t, prop) {
      return Reflect.deleteProperty(target, prop);
    },
  });
}
