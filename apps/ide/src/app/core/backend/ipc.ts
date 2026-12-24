export {
  createIpcChannel,
  desktopWindowLabel,
  invokeCommand,
  isDesktopRuntime,
  isDesktopWindowFullscreen,
  listenDesktopEvent,
  listenDesktopEventForThisWindow,
  listenDragDropEvent,
  registerIpcErrorFormatter,
} from '@dev-commander/tauri-adapters/ipc';
export type { DesktopDragDropPayload, StructuredIpcError } from '@dev-commander/tauri-adapters/ipc';
