import { ThemeStudioApi } from './theme-studio.api';
import { HostMsg, RelayEvent, StudioMsg } from './theme-studio.models';

type Listener = (event: RelayEvent) => void;

/**
 * For specs: both ends of the relay in memory: `main` and `studio` are connected facades that
 * behave like Rust's hub (messages without a peer are dropped, `peerReady` goes to the
 * side that was there first). Delivery is synchronous.
 */
export class FakeStudioRelay {
  readonly opened: string[] = [];
  openError: unknown = null;
  focusMainCalls = 0;
  /** Heights the studio asked its window for. */
  readonly heights: number[] = [];
  /** Answer of the system's eyedropper. */
  screenColor: string | null | Promise<never> = null;
  readonly sent: { toMain: StudioMsg[]; toStudio: HostMsg[] } = { toMain: [], toStudio: [] };
  studioOpen = false;
  private onMain: Listener | null = null;
  private onStudio: Listener | null = null;

  readonly main: ThemeStudioApi = new Side(this, 'main');
  readonly studio: ThemeStudioApi = new Side(this, 'studio');

  subscribe(side: 'main' | 'studio', listener: Listener): boolean {
    const peer = side === 'main' ? this.onStudio : this.onMain;
    if (side === 'main') {
      this.onMain = listener;
    } else {
      this.onStudio = listener;
      this.studioOpen = true;
    }
    peer?.({ type: 'peerReady' });
    return peer !== null;
  }

  toMain(msg: StudioMsg): void {
    this.sent.toMain.push(structuredClone(msg));
    if (msg.type !== 'keepOpen' && msg.type !== 'asked') {
      this.onMain?.({ type: 'studio', msg });
    }
  }

  toStudio(msg: HostMsg): void {
    this.sent.toStudio.push(structuredClone(msg));
    this.onStudio?.({ type: 'host', msg });
  }

  /** The studio window is gone (closed, crashed). */
  destroyStudio(): void {
    this.onStudio = null;
    this.studioOpen = false;
    this.onMain?.({ type: 'peerClosed' });
  }

  askClose(quit: boolean): void {
    this.onStudio?.({ type: 'closeRequested', quit });
  }

  focusStudio(focused: boolean): void {
    this.onMain?.({ type: 'studioFocus', focused });
  }
}

class Side implements ThemeStudioApi {
  constructor(
    private readonly relay: FakeStudioRelay,
    private readonly side: 'main' | 'studio',
  ) {}

  open(title: string): Promise<void> {
    if (this.relay.openError) {
      return Promise.reject(this.relay.openError);
    }
    this.relay.opened.push(title);
    return Promise.resolve();
  }

  subscribe(onEvent: Listener): Promise<boolean> {
    return Promise.resolve(this.relay.subscribe(this.side, onEvent));
  }

  hostSend(msg: HostMsg): Promise<void> {
    this.relay.toStudio(msg);
    return Promise.resolve();
  }

  send(msg: StudioMsg): Promise<void> {
    this.relay.toMain(msg);
    return Promise.resolve();
  }

  focusMain(): Promise<void> {
    this.relay.focusMainCalls++;
    return Promise.resolve();
  }

  setHeight(height: number): Promise<void> {
    this.relay.heights.push(height);
    return Promise.resolve();
  }

  pickScreenColor(): Promise<string | null> {
    return Promise.resolve(this.relay.screenColor);
  }

  close(): Promise<void> {
    this.relay.destroyStudio();
    return Promise.resolve();
  }
}
