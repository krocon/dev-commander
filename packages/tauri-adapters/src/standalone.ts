import {
  DesktopDragDropPayload,
  invokeCommand,
  isDesktopRuntime,
  listenDesktopEvent,
  listenDragDropEvent,
} from './ipc';

/**
 * Typed IPC bridge for Dev Commander standalone desktop apps.
 * Eliminates all direct `@tauri-apps/api/core` `invoke()` calls from UI components.
 */
export class StandaloneDesktopBridge {
  readonly isDesktop = isDesktopRuntime();

  async getCliLaunchContext<T>(): Promise<T | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<T>('get_cli_launch_context');
  }

  async pickFile(title?: string, extensions?: readonly string[]): Promise<string | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<string | null>('pick_file_dialog', {
      title: title ?? null,
      extensions: extensions ? [...extensions] : null,
    });
  }

  async pickFolder(title?: string): Promise<string | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<string | null>('pick_folder_dialog', {
      title: title ?? null,
    });
  }

  async saveFileDialog(title?: string, defaultFileName?: string): Promise<string | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<string | null>('save_file_dialog', {
      title: title ?? null,
      defaultFileName: defaultFileName ?? null,
    });
  }

  async authorizeSaveMergeDialog(title?: string, defaultFileName?: string): Promise<string | null> {
    if (!this.isDesktop) {
      return null;
    }
    return invokeCommand<string | null>('authorize_save_merge_dialog', {
      title: title ?? null,
      defaultFileName: defaultFileName ?? null,
    });
  }

  async saveMergeOutput(outputPath: string, content: string): Promise<void> {
    if (!this.isDesktop) {
      return;
    }
    await invokeCommand<void>('save_merge_output', { outputPath, content });
  }

  async readTextFile(path: string): Promise<string> {
    return invokeCommand<string>('read_text_file', { path });
  }

  async setWindowTitle(title: string): Promise<void> {
    if (!this.isDesktop) {
      if (typeof document !== 'undefined') {
        document.title = title;
      }
      return;
    }
    await invokeCommand<void>('set_window_title', { title });
  }

  async setUnsavedChanges(dirty: boolean): Promise<void> {
    if (!this.isDesktop) {
      return;
    }
    await invokeCommand<void>('set_unsaved_changes_state', { dirty });
  }

  async confirmCloseWindow(): Promise<void> {
    if (!this.isDesktop) {
      return;
    }
    await invokeCommand<void>('confirm_close_window');
  }

  listenMenuAction(handler: (actionId: string) => void): Promise<() => void> {
    return listenDesktopEvent<string>('dc://menu-action', handler);
  }

  listenCloseRequested(handler: () => void): Promise<() => void> {
    return listenDesktopEvent<void>('dc://close-requested', () => handler());
  }

  listenDragDrop(handler: (payload: DesktopDragDropPayload) => void): Promise<() => void> {
    return listenDragDropEvent(handler);
  }
}
