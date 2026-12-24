import {
  BrowserThemeStudioApi,
  HostMsg,
  Outbox,
  RelayEvent,
  StudioMsg,
  ThemeStudioApi,
  mergeStates,
} from '@dev-commander/ide-workbench/theme-studio-api';
import type {
  StudioMsg as WireStudioMsg,
  StudioRelayEvent,
} from '@dev-commander/tauri-adapters/ipc-types';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from './ipc';

/** Commands in `src-tauri/src/theme_studio_commands.rs`. */
class TauriThemeStudioApi implements ThemeStudioApi {
  private readonly toMain = new Outbox<WireStudioMsg>(
    (msg) => invokeCommand('theme_studio_send', { msg }),
    mergeStates,
  );
  private readonly toStudio = new Outbox<HostMsg>((msg) =>
    invokeCommand('theme_studio_host_send', { msg }),
  );

  open(title: string): Promise<void> {
    return invokeCommand('theme_studio_open', { title });
  }

  subscribe(onEvent: (event: RelayEvent) => void): Promise<boolean> {
    const channel = createIpcChannel<StudioRelayEvent>(onEvent);
    return invokeCommand<boolean>('theme_studio_subscribe', { onEvent: channel });
  }

  hostSend(msg: HostMsg): Promise<void> {
    return this.toStudio.send(msg);
  }

  send(msg: StudioMsg): Promise<void> {
    return this.toMain.send(msg);
  }

  focusMain(): Promise<void> {
    return invokeCommand('theme_studio_focus_main');
  }

  setHeight(height: number): Promise<void> {
    return invokeCommand('theme_studio_set_height', { height: Math.max(0, Math.round(height)) });
  }

  pickScreenColor(): Promise<string | null> {
    return invokeCommand<string | null>('theme_studio_pick_screen_color');
  }

  close(): Promise<void> {
    return invokeCommand('theme_studio_close');
  }
}

export function createThemeStudioApi(side: 'main' | 'studio'): ThemeStudioApi {
  return isDesktopRuntime() ? new TauriThemeStudioApi() : new BrowserThemeStudioApi(side, window);
}
