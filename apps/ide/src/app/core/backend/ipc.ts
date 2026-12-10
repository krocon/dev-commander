export {
  createIpcChannel,
  invokeCommand,
  isDesktopRuntime,
  listenDesktopEvent,
  listenDragDropEvent,
  registerIpcErrorFormatter,
} from '@dev-commander/tauri-adapters/ipc';
export type { DesktopDragDropPayload, StructuredIpcError } from '@dev-commander/tauri-adapters/ipc';
