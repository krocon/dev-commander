import { ThemeStudioApi } from './theme-studio.api';
import { HostMsg, RelayEvent, StudioMsg } from './theme-studio.models';

const CHANNEL = 'dc-theme-studio';
/** `window.name` of the studio, so that its page knows what it is. */
export const STUDIO_WINDOW_NAME = 'dc-theme-studio';

type Side = 'main' | 'studio';
type Wire =
  | { readonly to: Side; readonly event: RelayEvent }
  | { readonly to: 'studio'; readonly ping: true };

/**
 * Without the desktop shell (development, browser tests) the studio is a second browser window,
 * and a `BroadcastChannel` does what Rust does otherwise. Closing the window asks nothing.
 */
export class BrowserThemeStudioApi implements ThemeStudioApi {
  private channel: BroadcastChannel | null = null;
  private popup: Window | null = null;

  constructor(
    private readonly side: Side,
    private readonly win: Window,
  ) {}

  async open(_title: string): Promise<void> {
    if (this.popup && !this.popup.closed) {
      this.popup.focus();
      return;
    }
    this.popup = this.win.open(
      this.win.location.pathname,
      STUDIO_WINDOW_NAME,
      'popup,width=380,height=900',
    );
    if (!this.popup) {
      throw new Error('The browser blocked the window.');
    }
  }

  async subscribe(onEvent: (event: RelayEvent) => void): Promise<boolean> {
    this.channel?.close();
    this.channel = new BroadcastChannel(CHANNEL);
    this.channel.onmessage = ({ data }: MessageEvent<Wire>) => {
      if (data.to !== this.side) {
        return;
      }
      if ('ping' in data) {
        this.post('main', { type: 'peerReady' });
      } else {
        onEvent(data.event);
      }
    };
    if (this.side === 'main') {
      this.channel.postMessage({ to: 'studio', ping: true } satisfies Wire);
      return false; // a studio that is there answers with `peerReady`
    }
    this.post('main', { type: 'peerReady' });
    const focus = (focused: boolean) => () => this.post('main', { type: 'studioFocus', focused });
    this.win.addEventListener('focus', focus(true));
    this.win.addEventListener('blur', focus(false));
    this.win.addEventListener('pagehide', () => this.post('main', { type: 'peerClosed' }));
    return true;
  }

  async hostSend(msg: HostMsg): Promise<void> {
    this.post('studio', { type: 'host', msg });
  }

  async send(msg: StudioMsg): Promise<void> {
    if (msg.type !== 'keepOpen' && msg.type !== 'asked') {
      this.post('main', { type: 'studio', msg });
    }
  }

  async focusMain(): Promise<void> {
    (this.side === 'main' ? this.win : (this.win.opener as Window | null))?.focus();
  }

  async setHeight(height: number): Promise<void> {
    this.win.resizeTo(this.win.outerWidth, height + this.win.outerHeight - this.win.innerHeight);
  }

  async pickScreenColor(): Promise<string | null> {
    return null;
  }

  async close(): Promise<void> {
    this.win.close();
  }

  private post(to: Side, event: RelayEvent): void {
    this.channel?.postMessage({ to, event } satisfies Wire);
  }
}
