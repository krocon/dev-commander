import { Channel, invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';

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

export async function invokeCommand<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  return invoke<T>(command, args);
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

export async function listenDragDropEvent(
  handler: (payload: DesktopDragDropPayload) => void,
): Promise<() => void> {
  if (!isDesktopRuntime()) {
    return () => undefined;
  }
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
