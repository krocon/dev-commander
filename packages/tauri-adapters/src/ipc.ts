import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export type DesktopDragDropPayload =
  | { readonly type: 'enter'; readonly paths: readonly string[] }
  | { readonly type: 'over' }
  | { readonly type: 'drop'; readonly paths: readonly string[] }
  | { readonly type: 'leave' };

export function isDesktopRuntime(): boolean {
  try {
    return isTauri();
  } catch {
    return false;
  }
}

let ipcErrorFormatter: ((err: unknown) => string) | null = null;

export interface StructuredIpcError extends Error {
  readonly code?: string;
  readonly messageKey?: string | null;
  readonly params?: Readonly<Record<string, string>> | null;
}

export function registerIpcErrorFormatter(formatter: ((err: unknown) => string) | null): void {
  ipcErrorFormatter = formatter;
}

function wrapIpcError(err: unknown): unknown {
  if (!ipcErrorFormatter) {
    return err;
  }
  const formatted = ipcErrorFormatter(err);
  if (!formatted) {
    return err;
  }
  const wrapped = new Error(formatted) as StructuredIpcError & {
    code?: string;
    messageKey?: string | null;
    params?: Readonly<Record<string, string>> | null;
    cause?: unknown;
  };
  wrapped.cause = err;
  if (err && typeof err === 'object') {
    const rec = err as Record<string, unknown>;
    if (typeof rec['code'] === 'string') wrapped.code = rec['code'];
    if (typeof rec['messageKey'] === 'string') wrapped.messageKey = rec['messageKey'];
    if (rec['params'] && typeof rec['params'] === 'object') {
      wrapped.params = rec['params'] as Readonly<Record<string, string>>;
    }
  }
  return wrapped;
}

export async function invokeCommand<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (err) {
    throw wrapIpcError(err);
  }
}

export function createIpcChannel<T>(onMessage: (payload: T) => void): Channel<T> {
  const channel = new Channel<T>();
  channel.onmessage = onMessage;
  return channel;
}

export async function listenDesktopEvent<T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<() => void> {
  if (!isDesktopRuntime()) {
    return () => undefined;
  }
  return listen<T>(eventName, (event) => handler(event.payload));
}

/**
 * Listens to `eventName` for this webview window only. Tauri delivers a broadcast (`emit`) to
 * every listener, but an `emit_to(label)` only to listeners targeting that window, and always to
 * listeners targeting `Any` (`match_any_or_filter` in tauri `event/listener.rs`). `listen()`
 * defaults to `Any`, so a window-addressed event would reach every window; this listener does not.
 */
export async function listenDesktopEventForThisWindow<T>(
  eventName: string,
  handler: (payload: T) => void,
): Promise<() => void> {
  if (!isDesktopRuntime()) {
    return () => undefined;
  }
  // Loaded on demand, like the webview module below: it pulls the Tauri window API in.
  const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow');
  return getCurrentWebviewWindow().listen<T>(eventName, (event) => handler(event.payload));
}

/** The label of this window; `null` outside of the desktop app. Known before anything is loaded. */
export function desktopWindowLabel(): string | null {
  const { __TAURI_INTERNALS__: internals } = globalThis as {
    __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } };
  };
  return internals?.metadata?.currentWindow?.label ?? null;
}

export async function isDesktopWindowFullscreen(): Promise<boolean> {
  if (!isDesktopRuntime()) {
    return false;
  }
  try {
    const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow');
    return await getCurrentWebviewWindow().isFullscreen();
  } catch {
    return false;
  }
}

export async function listenDragDropEvent(
  handler: (payload: DesktopDragDropPayload) => void,
): Promise<() => void> {
  if (!isDesktopRuntime()) {
    return () => undefined;
  }
  // Loaded on demand: the webview module pulls the whole Tauri window API into the start bundle.
  const { getCurrentWebview } = await import('@tauri-apps/api/webview');
  return getCurrentWebview().onDragDropEvent((event) => {
    const p = event.payload;
    if (p.type === 'enter' || p.type === 'drop') {
      handler({ type: p.type, paths: p.paths });
    } else if (p.type === 'over') {
      handler({ type: 'over' });
    } else {
      handler({ type: 'leave' });
    }
  });
}
