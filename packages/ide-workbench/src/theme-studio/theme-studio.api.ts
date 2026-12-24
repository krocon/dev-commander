import { InjectionToken } from '@angular/core';
import { HostMsg, RelayEvent, StudioMsg } from './theme-studio.models';

/**
 * The connection between the main window and the live color editor. Messages arrive in the order
 * they were sent. Desktop: Rust relays them and lets the studio call only its own few commands.
 */
export interface ThemeStudioApi {
  /** Main window: opens the studio or brings it to the front. */
  open(title: string): Promise<void>;
  /** Connects this window; resolves with whether the other one is there already. */
  subscribe(onEvent: (event: RelayEvent) => void): Promise<boolean>;
  /** Main window -> studio. */
  hostSend(msg: HostMsg): Promise<void>;
  /** Studio -> main window. */
  send(msg: StudioMsg): Promise<void>;
  /** Gives the main window the keyboard focus (the pointer works there). */
  focusMain(): Promise<void>;
  /** Studio: height of its page in CSS pixels; Rust keeps the window on the screen. */
  setHeight(height: number): Promise<void>;
  /** Studio, macOS: the system's eyedropper for the whole screen; `null` = canceled. */
  pickScreenColor(): Promise<string | null>;
  /** Studio: closes its window without a question. */
  close(): Promise<void>;
}

export const THEME_STUDIO_API = new InjectionToken<ThemeStudioApi>('DC_THEME_STUDIO_API');
