import { ThemeTokens } from '@dev-commander/ui-kit';

/**
 * What the main window and the live color editor say to each other. Keep in sync with Rust
 * `dc_core::theme_studio::messages`; both sides test against
 * `crates/dc-core/testdata/theme-studio-messages.json`.
 */

/** `token`: find the color of the theme; `color`: take the color itself (eyedropper). */
export type PickMode = 'off' | 'token' | 'color';

export type PickRole =
  'text' | 'icon' | 'background' | 'border' | 'outline' | 'fill' | 'stroke' | 'declared';

/** One color of the spot the user pointed at. */
export interface PickItem {
  readonly role: PickRole;
  /** `null`: not a color of the theme. */
  readonly token: string | null;
  readonly value: string;
  /** Mixed from this token and others. */
  readonly mixed: boolean;
}

/** The theme the studio works on, with every token of the catalog. */
export interface StudioTheme {
  readonly id: string;
  readonly name: string;
  readonly dark: boolean;
  /** It can only be saved as a copy. */
  readonly builtIn: boolean;
  readonly tokens: ThemeTokens;
}

/** Unsaved changes, for a studio whose page was loaded again. */
export interface DraftState {
  readonly name: string;
  readonly tokens: ThemeTokens;
}

/** Studio -> main window. */
export type StudioMsg =
  | {
      readonly type: 'draft';
      readonly name: string;
      readonly tokens: ThemeTokens;
      readonly dirty: boolean;
    }
  | { readonly type: 'patch'; readonly tokens: ThemeTokens; readonly dirty: boolean }
  | { readonly type: 'pick'; readonly mode: PickMode; readonly delayMs: number }
  | { readonly type: 'editing'; readonly token: string | null }
  | { readonly type: 'flash'; readonly token: string }
  | {
      readonly type: 'save';
      readonly requestId: number;
      readonly name: string;
      readonly asCopy: boolean;
    }
  /** Answer to `closeRequested`: heard, the user is being asked (for Rust, never forwarded). */
  | { readonly type: 'asked' }
  /** Answer to `closeRequested`: go on editing (for Rust, never forwarded). */
  | { readonly type: 'keepOpen' }
  /** Drop the draft, the session is over. */
  | { readonly type: 'end' };

/** Main window -> studio. */
export type HostMsg =
  | {
      readonly type: 'init';
      readonly theme: StudioTheme;
      readonly draft: DraftState | null;
      readonly takenNames: readonly string[];
      readonly language: string;
      readonly platform: string;
      /** Shortcut of the pointer in the main window. */
      readonly pickShortcut: string | null;
    }
  | { readonly type: 'pickState'; readonly mode: PickMode; readonly countdownMs: number }
  | {
      readonly type: 'picked';
      readonly purpose: PickMode;
      readonly items: readonly PickItem[];
      readonly selected: number;
    }
  | {
      readonly type: 'saved';
      readonly requestId: number;
      readonly id: string;
      readonly name: string;
    }
  | { readonly type: 'saveFailed'; readonly requestId: number; readonly message: string }
  | { readonly type: 'language'; readonly language: string };

/** What a window hears on its channel. */
export type RelayEvent =
  | { readonly type: 'peerReady' }
  | { readonly type: 'peerClosed' }
  | { readonly type: 'closeRequested'; readonly quit: boolean }
  /** To the main window: the studio has (lost) the keyboard focus. */
  | { readonly type: 'studioFocus'; readonly focused: boolean }
  | { readonly type: 'studio'; readonly msg: StudioMsg }
  | { readonly type: 'host'; readonly msg: HostMsg };

export const MAX_SAVE_MESSAGE = 300;
export const MAX_TAKEN_NAMES = 200;
export const MAX_SHORTCUT_LENGTH = 40;
