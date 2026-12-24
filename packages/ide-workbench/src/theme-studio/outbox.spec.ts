import { mergeStates, Outbox } from './outbox';
import { StudioMsg } from './theme-studio.models';

const patch = (value: string, token = '--dc-bg-canvas'): StudioMsg => ({
  type: 'patch',
  tokens: { [token]: value },
  dirty: true,
});
const settle = () => new Promise((r) => setTimeout(r));

describe('Outbox', () => {
  /** A backend that answers only when told to. */
  function slow() {
    const posted: StudioMsg[] = [];
    const answers: (() => void)[] = [];
    const box = new Outbox<StudioMsg>((m) => {
      posted.push(m);
      return new Promise((r) => answers.push(r));
    }, mergeStates);
    return { box, posted, answer: () => answers.shift()?.() };
  }

  it('sends one message at a time and joins the patches that wait', async () => {
    const { box, posted, answer } = slow();
    const all = [box.send(patch('#1')), box.send(patch('#2')), box.send(patch('#3', '--dc-text'))];
    all.push(box.send(patch('#4')));
    expect(posted).toEqual([patch('#1')]);
    answer();
    await settle();
    expect(posted.slice(1)).toEqual([
      { type: 'patch', tokens: { '--dc-bg-canvas': '#4', '--dc-text': '#3' }, dirty: true },
    ]);
    answer();
    await Promise.all(all);
  });

  it('keeps the order around other messages', async () => {
    const { box, posted, answer } = slow();
    void box.send({ type: 'pick', mode: 'off', delayMs: 0 });
    void box.send(patch('#1'));
    void box.send({ type: 'save', requestId: 1, name: 'n', asCopy: true });
    void box.send(patch('#2'));
    for (let i = 0; i < 4; i++) {
      answer();
      await settle();
    }
    expect(posted.map((m) => m.type)).toEqual(['pick', 'patch', 'save', 'patch']);
  });

  it('joins drafts and patches: the newest state is what counts', () => {
    const draft: StudioMsg = {
      type: 'draft',
      name: 'n',
      tokens: { '--dc-bg-canvas': '#1', '--dc-text': '#2' },
      dirty: false,
    };
    expect(mergeStates(patch('#9'), draft)).toEqual(draft);
    expect(mergeStates(draft, patch('#9'))).toEqual({
      ...draft,
      tokens: { '--dc-bg-canvas': '#9', '--dc-text': '#2' },
      dirty: true,
    });
    expect(mergeStates(draft, { type: 'end' })).toBeNull();
    expect(mergeStates({ type: 'end' }, draft)).toBeNull();
  });

  it('goes on after a failure and tells only the one who sent it', async () => {
    let n = 0;
    const box = new Outbox<number>(() => (n++ === 0 ? Promise.reject('no') : Promise.resolve()));
    const first = box.send(1);
    const second = box.send(2);
    await expect(first).rejects.toBe('no');
    await expect(second).resolves.toBeUndefined();
  });
});
