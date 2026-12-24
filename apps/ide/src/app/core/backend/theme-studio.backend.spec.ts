import { HostMsg, RelayEvent, StudioMsg } from '@dev-commander/ide-workbench/theme-studio-api';
import type { StudioHostMsg, StudioRelayEvent } from '@dev-commander/tauri-adapters/ipc-types';
import fixture from '../../../../../../crates/dc-core/testdata/theme-studio-messages.json';

/** Every field of every message; the compiler keeps this list equal to the types. */
type Fields<M extends { type: string }> = {
  readonly [K in M['type']]: Readonly<Record<Exclude<keyof Extract<M, { type: K }>, 'type'>, true>>;
};
const STUDIO: Fields<StudioMsg> = {
  draft: { name: true, tokens: true, dirty: true },
  patch: { tokens: true, dirty: true },
  pick: { mode: true, delayMs: true },
  editing: { token: true },
  flash: { token: true },
  save: { requestId: true, name: true, asCopy: true },
  asked: {},
  keepOpen: {},
  end: {},
};
const HOST: Fields<HostMsg> = {
  init: {
    theme: true,
    draft: true,
    takenNames: true,
    language: true,
    platform: true,
    pickShortcut: true,
  },
  pickState: { mode: true, countdownMs: true },
  picked: { purpose: true, items: true, selected: true },
  saved: { requestId: true, id: true, name: true },
  saveFailed: { requestId: true, message: true },
  language: { language: true },
};
const RELAY: Fields<RelayEvent> = {
  peerReady: {},
  peerClosed: {},
  closeRequested: { quit: true },
  studioFocus: { focused: true },
  studio: { msg: true },
  host: { msg: true },
};

describe('messages between the main window and the live color editor', () => {
  it('have the same types and fields as in Rust', () => {
    for (const [side, fields] of [
      ['studio', STUDIO],
      ['host', HOST],
      ['relay', RELAY],
    ] as const) {
      const names = (value: object): string[] =>
        Object.keys(value)
          .filter((key) => key !== 'type')
          .sort();
      const seen = Object.fromEntries(fixture[side].map((msg) => [msg.type, names(msg)]));
      const ours = Object.fromEntries(
        Object.entries(fields).map(([type, value]) => [type, names(value)]),
      );
      expect(seen, side).toEqual(ours);
    }
  });

  it('fit the types generated from Rust', () => {
    const event = (wire: StudioRelayEvent): RelayEvent => wire;
    const host = (wire: StudioHostMsg): HostMsg => wire;
    expect([event, host]).toHaveLength(2);
  });
});
