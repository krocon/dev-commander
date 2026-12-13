import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  CloneCompletion,
  CloneRepositoryDialogComponent,
  normalizeCloneHistory,
  normalizeCloneUrlInput,
  shallowDepthError,
  stripUrlCredentials,
} from '@dev-commander/git-browser';
import {
  CloneOptions,
  CloneProgressEvent,
  CloneTargetRequest,
  CloneTargetValidation,
  GIT_BACKEND_API,
} from '@dev-commander/git-browser/backend';
import { afterEach, describe, expect, it, vi } from 'vitest';

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function settle(fixture: ComponentFixture<unknown>, rounds = 3): Promise<void> {
  for (let i = 0; i < rounds; i += 1) {
    fixture.detectChanges();
    await fixture.whenStable();
    await sleep(0);
  }
  fixture.detectChanges();
}

/** Waits past the validation debounce (250 ms) and lets the answer render. */
async function afterValidation(fixture: ComponentFixture<unknown>): Promise<void> {
  await sleep(320);
  await settle(fixture);
}

const q = <T extends HTMLElement = HTMLElement>(f: ComponentFixture<unknown>, id: string) =>
  (f.nativeElement as HTMLElement).querySelector<T>(`[data-testid="${id}"]`);
const el = <T extends HTMLElement = HTMLElement>(f: ComponentFixture<unknown>, id: string) => {
  const found = q<T>(f, id);
  if (!found) throw new Error(`${id} missing`);
  return found;
};

function type(input: HTMLInputElement, value: string): void {
  input.value = value;
  input.dispatchEvent(new Event('input'));
}

function nameOf(url: string): string | null {
  const last = url
    .replace(/[?#].*$/, '')
    .split(/[/:\\]/)
    .filter(Boolean)
    .pop();
  return last ? last.replace(/\.git$/i, '') : null;
}

interface FakeOptions {
  readonly existing?: readonly string[];
  readonly authorized?: boolean;
  readonly history?: readonly string[];
}

/** Backend double: validation like Rust for the cases under test, clone controlled per test. */
function fakeBackend(opts: FakeOptions = {}) {
  let authorized = opts.authorized ?? true;
  const existing = new Set(opts.existing ?? []);
  const backend = {
    defaultCloneDirectory: vi.fn(async () => '/home/me/DevCommanderProjects'),
    cloneUrlHistory: vi.fn(async () => [...(opts.history ?? [])]),
    clearCloneUrlHistory: vi.fn(async () => undefined),
    pickCloneDirectory: vi.fn(async (): Promise<string | null> => '/picked'),
    authorizeCloneParent: vi.fn(async () => {
      authorized = true;
      return true;
    }),
    listCloneParents: vi.fn(async () => []),
    revokeCloneParent: vi.fn(async () => []),
    cancelClone: vi.fn(async () => true),
    startClone: vi.fn<
      (o: CloneOptions, id: string, p: (e: CloneProgressEvent) => void) => Promise<string>
    >(async () => '/home/me/DevCommanderProjects/repo'),
    validateCloneTarget: vi.fn(async (req: CloneTargetRequest): Promise<CloneTargetValidation> => {
      const url = req.url.trim();
      const urlValid = /^(https?|ssh|file):\/\/.+|^[^@\s]+@[^:\s]+:.+/.test(url);
      const name = nameOf(url);
      const destination = req.destination?.trim()
        ? req.destination.trim()
        : req.baseDirectory && name
          ? `${req.baseDirectory}/${name}`
          : null;
      const parent = destination ? destination.slice(0, destination.lastIndexOf('/')) : null;
      return {
        urlValid,
        urlError: urlValid ? null : 'errors.clone.url.invalid',
        urlWarnings: url.startsWith('http://') ? ['unencrypted'] : [],
        destination,
        destinationState: !destination
          ? 'unchecked'
          : !authorized
            ? 'unchecked'
            : existing.has(destination)
              ? 'existsNotEmpty'
              : 'free',
        destinationError: null,
        parentAuthorized: authorized,
        parentToAuthorize: parent,
        suggestedDirectoryName: name,
      };
    }),
  };
  return backend;
}

async function open(backend: ReturnType<typeof fakeBackend>, hasOpenProject = false) {
  TestBed.configureTestingModule({
    imports: [CloneRepositoryDialogComponent],
    providers: [{ provide: GIT_BACKEND_API, useValue: backend }],
  });
  const fixture = TestBed.createComponent(CloneRepositoryDialogComponent);
  fixture.componentRef.setInput('hasOpenProject', hasOpenProject);
  fixture.componentRef.setInput('open', true);
  const cloned: CloneCompletion[] = [];
  let closed = 0;
  fixture.componentInstance.cloned.subscribe((ev) => cloned.push(ev));
  fixture.componentInstance.closed.subscribe(() => closed++);
  await settle(fixture);
  const url = () => el<HTMLInputElement>(fixture, 'clone-url-input');
  const dest = () => el<HTMLInputElement>(fixture, 'clone-destination-input');
  const cloneBtn = () => el<HTMLButtonElement>(fixture, 'clone-confirm');
  return { fixture, cloned, closed: () => closed, url, dest, cloneBtn };
}

describe('Prompt 034 - clone helpers', () => {
  it('normalizes pasted URLs, strips credentials and keeps the history unique and short', () => {
    expect(normalizeCloneUrlInput('  git clone   https://github.com/o/r.git  ')).toBe(
      'https://github.com/o/r.git',
    );
    expect(normalizeCloneUrlInput('git clone git clone x')).toBe('x');
    expect(stripUrlCredentials('https://u:secret@host/r.git')).toBe('https://host/r.git');
    expect(stripUrlCredentials('git@github.com:o/r.git')).toBe('git@github.com:o/r.git');
    const many = Array.from({ length: 30 }, (_, i) => `https://h/r${i}.git`);
    const history = normalizeCloneHistory([
      'https://h/r1.git',
      'https://tok@h/r1.git',
      '  ',
      ...many,
    ]);
    expect(history).toHaveLength(20);
    expect(history[0]).toBe('https://h/r1.git');
    expect(history.filter((u) => u === 'https://h/r1.git')).toHaveLength(1);
    expect(history.some((u) => u.includes('tok@'))).toBe(false);
    expect(shallowDepthError('1')).toBeNull();
    expect(shallowDepthError('0')).not.toBeNull();
    expect(shallowDepthError('1.5')).not.toBeNull();
    expect(shallowDepthError('')).not.toBeNull();
    expect(shallowDepthError('1000001')).not.toBeNull();
  });
});

describe('Prompt 034 - CloneRepositoryDialogComponent', () => {
  afterEach(() => vi.restoreAllMocks());

  it('autofocuses the URL, derives the folder from the URL, keeps a manual edit, resumes after picking', async () => {
    const backend = fakeBackend();
    const { fixture, url, dest } = await open(backend);
    expect(document.activeElement).toBe(url());
    expect(el(fixture, 'clone-url-message').textContent).toContain('Enter the URL');
    // No silent clipboard read on open.
    expect(url().value).toBe('');

    type(url(), 'https://github.com/owner/first.git');
    await afterValidation(fixture);
    expect(dest().value).toBe('/home/me/DevCommanderProjects/first');
    type(url(), 'git@gitlab.com:group/sub/second.git');
    await afterValidation(fixture);
    expect(dest().value).toBe('/home/me/DevCommanderProjects/second');

    type(dest(), '/elsewhere/mine');
    await afterValidation(fixture);
    type(url(), 'https://github.com/owner/third.git');
    await afterValidation(fixture);
    expect(dest().value).toBe('/elsewhere/mine');
    expect(backend.validateCloneTarget).toHaveBeenLastCalledWith({
      url: 'https://github.com/owner/third.git',
      destination: '/elsewhere/mine',
      baseDirectory: null,
    });

    el(fixture, 'clone-pick-directory').click();
    await settle(fixture);
    expect(backend.pickCloneDirectory).toHaveBeenCalledWith('/elsewhere/mine');
    expect(dest().value).toBe('/picked/third');
    type(url(), 'https://github.com/owner/fourth.git');
    await afterValidation(fixture);
    expect(dest().value).toBe('/picked/fourth');
  });

  it('strips a pasted "git clone " prefix and drops stale validation answers', async () => {
    const backend = fakeBackend();
    const original = backend.validateCloneTarget.getMockImplementation()!;
    const releases: (() => void)[] = [];
    backend.validateCloneTarget.mockImplementation(async (req) => {
      const result = await original(req);
      if (req.url.includes('slow')) {
        await new Promise<void>((resolve) => releases.push(resolve));
      }
      return result;
    });
    const { fixture, url, dest } = await open(backend);
    const paste = new Event('paste', { cancelable: true }) as ClipboardEvent;
    Object.defineProperty(paste, 'clipboardData', {
      value: { getData: () => '  git clone https://github.com/o/slow.git \n' },
    });
    url().dispatchEvent(paste);
    await settle(fixture);
    expect(url().value).toBe('https://github.com/o/slow.git');
    await sleep(320);
    // The slow answer is still pending; the user types a new URL.
    type(url(), 'https://github.com/o/fast.git');
    await afterValidation(fixture);
    expect(dest().value).toBe('/home/me/DevCommanderProjects/fast');
    releases.forEach((release) => release());
    await settle(fixture);
    expect(dest().value).toBe('/home/me/DevCommanderProjects/fast');
  });

  it('shallow checkbox enables the depth field; invalid depth blocks Clone; depth is passed or omitted', async () => {
    const backend = fakeBackend();
    const { fixture, url, cloneBtn } = await open(backend, true);
    type(url(), 'https://github.com/o/repo.git');
    await afterValidation(fixture);
    const depth = el<HTMLInputElement>(fixture, 'clone-depth');
    expect(depth.disabled).toBe(true);
    expect(cloneBtn().disabled).toBe(false);
    const box = el<HTMLInputElement>(fixture, 'clone-shallow');
    expect(box.getAttribute('aria-labelledby')?.split(' ')).toHaveLength(3);
    box.checked = true;
    box.dispatchEvent(new Event('change'));
    await settle(fixture);
    expect(depth.disabled).toBe(false);
    type(depth, '0');
    await settle(fixture);
    expect(cloneBtn().disabled).toBe(true);
    expect(el(fixture, 'clone-depth-message').textContent).toContain('whole number');
    expect(depth.getAttribute('aria-invalid')).toBe('true');
    type(depth, '3');
    await settle(fixture);
    cloneBtn().click();
    await settle(fixture);
    expect(backend.startClone.mock.calls[0][0]).toEqual({
      url: 'https://github.com/o/repo.git',
      destination: '/home/me/DevCommanderProjects/repo',
      depth: 3,
    });

    // Unchecked: no depth.
    el(fixture, 'clone-done-close').click();
    TestBed.resetTestingModule();
    const second = await open(fakeBackend());
    type(second.url(), 'https://github.com/o/repo.git');
    await afterValidation(second.fixture);
    const backend2 = TestBed.inject(GIT_BACKEND_API) as unknown as ReturnType<typeof fakeBackend>;
    second.cloneBtn().click();
    await settle(second.fixture);
    expect(backend2.startClone.mock.calls[0][0].depth).toBeNull();
  });

  it('operates the URL history like an ARIA combobox and clears it', async () => {
    const backend = fakeBackend({
      history: ['https://h/one.git', 'https://user:pw@h/two.git', 'https://h/one.git'],
    });
    const { fixture, url } = await open(backend);
    const input = url();
    expect(input.getAttribute('role')).toBe('combobox');
    expect(input.getAttribute('aria-expanded')).toBe('false');
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', altKey: true }));
    await settle(fixture);
    expect(input.getAttribute('aria-expanded')).toBe('true');
    const list = el(fixture, 'clone-url-history');
    expect(input.getAttribute('aria-controls')).toBe(list.id);
    const options = [...list.querySelectorAll('[role="option"]')].map((o) => o.textContent?.trim());
    expect(options).toEqual(['https://h/one.git', 'https://h/two.git', 'Clear History']);
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown' }));
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown' }));
    await settle(fixture);
    const active = input.getAttribute('aria-activedescendant');
    expect(active && document.getElementById(active)?.textContent?.trim()).toBe(
      'https://h/two.git',
    );
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter' }));
    await settle(fixture);
    expect(input.value).toBe('https://h/two.git');
    expect(input.getAttribute('aria-expanded')).toBe('false');

    // Escape closes only the list, not the dialog.
    el(fixture, 'clone-url-history-btn').click();
    await settle(fixture);
    const esc = new KeyboardEvent('keydown', { key: 'Escape', cancelable: true, bubbles: true });
    input.dispatchEvent(esc);
    await settle(fixture);
    expect(esc.defaultPrevented).toBe(true);
    expect(q(fixture, 'clone-url-history')).toBeNull();
    expect(q(fixture, 'clone-repository-dialog')).not.toBeNull();

    el(fixture, 'clone-url-history-btn').click();
    await settle(fixture);
    el(fixture, 'clone-url-history-clear').click();
    await settle(fixture);
    expect(backend.clearCloneUrlHistory).toHaveBeenCalled();
    el(fixture, 'clone-url-history-btn').click();
    await settle(fixture);
    expect(el(fixture, 'clone-url-history').textContent).toContain('No recent URLs');
  });

  it('shows not-empty and invalid-URL reasons at the field and disables Clone', async () => {
    const backend = fakeBackend({ existing: ['/home/me/DevCommanderProjects/taken'] });
    const { fixture, url, cloneBtn } = await open(backend);
    type(url(), 'https://github.com/o/taken.git');
    await afterValidation(fixture);
    expect(cloneBtn().disabled).toBe(true);
    expect(el(fixture, 'clone-destination-message').textContent).toContain('not empty');
    expect(el(fixture, 'clone-destination-input').getAttribute('aria-describedby')).toBe(
      el(fixture, 'clone-destination-message').id,
    );
    type(url(), 'not a url');
    await afterValidation(fixture);
    expect(cloneBtn().disabled).toBe(true);
    expect(el(fixture, 'clone-url-message').textContent).toContain('Not a repository URL');
    expect(url().getAttribute('aria-invalid')).toBe('true');
    type(url(), 'http://intranet/o/plain.git');
    await afterValidation(fixture);
    expect(el(fixture, 'clone-url-message').textContent).toContain('Unencrypted');
    expect(cloneBtn().disabled).toBe(false);
  });

  it('asks for the folder release first; a refusal keeps the dialog open with a message', async () => {
    const backend = fakeBackend({ authorized: false });
    backend.authorizeCloneParent.mockResolvedValueOnce(false);
    const { fixture, url, cloneBtn, cloned } = await open(backend);
    type(url(), 'https://github.com/o/repo.git');
    await afterValidation(fixture);
    expect(el(fixture, 'clone-destination-message').textContent).toContain(
      'ask you to allow cloning into /home/me/DevCommanderProjects',
    );
    cloneBtn().click();
    await settle(fixture);
    expect(backend.authorizeCloneParent).toHaveBeenCalledWith('/home/me/DevCommanderProjects');
    expect(backend.startClone).not.toHaveBeenCalled();
    expect(el(fixture, 'clone-notice').textContent).toContain('was not allowed');
    expect(q(fixture, 'clone-repository-dialog')).not.toBeNull();

    cloneBtn().click();
    await settle(fixture, 6);
    expect(backend.startClone).toHaveBeenCalledTimes(1);
    expect(cloned).toEqual([{ path: '/home/me/DevCommanderProjects/repo', action: 'open' }]);
  });

  it('shows a localized hint per failure kind and keeps the input for another try', async () => {
    const titles: Record<string, string> = {
      authenticationFailed: 'Authentication failed',
      hostKeyVerificationFailed: 'Host key verification failed',
      repositoryNotFound: 'Repository not found',
      networkUnreachable: 'Server not reachable',
      destinationNotEmpty: 'Destination folder not empty',
      invalidUrl: 'Unsupported URL',
      gitNotInstalled: 'Git is not installed',
      other: 'Clone failed',
    };
    const backend = fakeBackend();
    const { fixture, url, cloneBtn } = await open(backend);
    type(url(), 'https://github.com/o/repo.git');
    await afterValidation(fixture);
    for (const [kind, title] of Object.entries(titles)) {
      backend.startClone.mockRejectedValueOnce(
        Object.assign(new Error('x'), {
          messageKey: `errors.clone.${kind}`,
          params: { detail: `fatal: ${kind} detail` },
        }),
      );
      cloneBtn().click();
      await settle(fixture, 5);
      await afterValidation(fixture);
      expect(el(fixture, 'clone-error-title').textContent?.trim()).toBe(title);
      expect(el(fixture, 'clone-error').textContent).toContain(`fatal: ${kind} detail`);
      expect(url().value).toBe('https://github.com/o/repo.git');
      expect(cloneBtn().disabled).toBe(false);
    }
    expect(el(fixture, 'clone-error-hint').textContent).toContain('Git reported');
    backend.startClone.mockRejectedValueOnce(
      Object.assign(new Error('x'), { messageKey: 'errors.clone.authenticationFailed' }),
    );
    cloneBtn().click();
    await settle(fixture, 5);
    expect(el(fixture, 'clone-error-hint').textContent).toContain('credential helper');
  });

  it('shows progress, announces phase changes only, and Cancel Clone stops it honestly', async () => {
    const backend = fakeBackend();
    let report: ((e: CloneProgressEvent) => void) | null = null;
    let rejectRun: ((e: unknown) => void) | null = null;
    backend.startClone.mockImplementation(
      (_o, _id, onProgress) =>
        new Promise<string>((_resolve, reject) => {
          report = onProgress;
          rejectRun = reject;
        }),
    );
    backend.cancelClone.mockImplementation(async () => {
      rejectRun?.(Object.assign(new Error('c'), { messageKey: 'errors.clone.cancelled' }));
      return true;
    });
    const { fixture, url, cloned } = await open(backend);
    type(url(), 'https://github.com/o/repo.git');
    await afterValidation(fixture);
    el(fixture, 'clone-confirm').click();
    await settle(fixture);
    expect(url().disabled).toBe(true);
    const bar = () => el(fixture, 'clone-progress').querySelector('[role="progressbar"]')!;
    expect(bar().hasAttribute('aria-valuenow')).toBe(false);
    expect(el(fixture, 'clone-live').textContent?.trim()).toBe('Connecting...');
    report!({ phase: 'receiving', percent: 12, message: 'Receiving objects:  12% (1/8)' });
    await settle(fixture);
    expect(bar().getAttribute('aria-valuenow')).toBe('12');
    expect(el(fixture, 'clone-status-line').textContent).toContain('Receiving objects');
    expect(el(fixture, 'clone-live').textContent?.trim()).toBe('Receiving objects...');
    report!({ phase: 'receiving', percent: 55, message: 'Receiving objects:  55% (4/8)' });
    await settle(fixture);
    expect(el(fixture, 'clone-live').textContent?.trim()).toBe('Receiving objects...');
    el(fixture, 'clone-cancel-running').click();
    await settle(fixture, 5);
    expect(backend.cancelClone).toHaveBeenCalled();
    expect(el(fixture, 'clone-notice').textContent).toContain('cancelled');
    expect(q(fixture, 'clone-error')).toBeNull();
    expect(url().disabled).toBe(false);
    expect(cloned).toEqual([]);
  });

  it('Escape during a clone asks first: continue keeps it running, cancel-and-close stops and closes', async () => {
    const backend = fakeBackend();
    let rejectRun: ((e: unknown) => void) | null = null;
    backend.startClone.mockImplementation(
      () =>
        new Promise<string>((_resolve, reject) => {
          rejectRun = reject;
        }),
    );
    backend.cancelClone.mockImplementation(async () => {
      rejectRun?.(Object.assign(new Error('c'), { messageKey: 'errors.clone.cancelled' }));
      return true;
    });
    const { fixture, url, closed } = await open(backend);
    type(url(), 'https://github.com/o/repo.git');
    await afterValidation(fixture);
    el(fixture, 'clone-confirm').click();
    await settle(fixture);
    const dialog = (fixture.nativeElement as HTMLElement).querySelector('dialog')!;
    dialog.dispatchEvent(new Event('cancel', { cancelable: true }));
    await settle(fixture);
    expect(closed()).toBe(0);
    expect(el(fixture, 'clone-confirm-close')).not.toBeNull();
    el(fixture, 'clone-confirm-continue').click();
    await settle(fixture);
    expect(q(fixture, 'clone-confirm-close')).toBeNull();
    expect(q(fixture, 'clone-progress')).not.toBeNull();
    expect(backend.cancelClone).not.toHaveBeenCalled();

    // The close button asks as well.
    (dialog.querySelector('.dc-modal-close') as HTMLButtonElement).click();
    await settle(fixture);
    el(fixture, 'clone-confirm-cancel-close').click();
    await settle(fixture, 5);
    expect(backend.cancelClone).toHaveBeenCalledTimes(1);
    expect(closed()).toBe(1);
  });

  it('traps the focus inside the dialog and returns it to the opener', async () => {
    const opener = document.createElement('button');
    document.body.appendChild(opener);
    opener.focus();
    const backend = fakeBackend();
    const { fixture, closed } = await open(backend);
    const dialog = (fixture.nativeElement as HTMLElement).querySelector('dialog')!;
    const focusable = [
      ...dialog.querySelectorAll<HTMLElement>(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    ].filter((n) => !n.hasAttribute('disabled'));
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    last.focus();
    const tab = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
    last.dispatchEvent(tab);
    expect(tab.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(first);
    const back = new KeyboardEvent('keydown', {
      key: 'Tab',
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });
    first.dispatchEvent(back);
    expect(back.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(last);

    el(fixture, 'clone-cancel').click();
    await settle(fixture);
    expect(closed()).toBe(1);
    fixture.componentRef.setInput('open', false);
    await settle(fixture);
    await sleep(0);
    expect(document.activeElement).toBe(opener);
    opener.remove();
  });

  it('with an open project offers Open, Attach to Workspace and Close after the clone', async () => {
    for (const action of ['open', 'attach', 'close'] as const) {
      TestBed.resetTestingModule();
      const backend = fakeBackend();
      const { fixture, url, cloned } = await open(backend, true);
      type(url(), 'https://github.com/o/repo.git');
      await afterValidation(fixture);
      el(fixture, 'clone-confirm').click();
      await settle(fixture);
      expect(el(fixture, 'clone-done').textContent).toContain('/home/me/DevCommanderProjects/repo');
      expect(cloned).toEqual([]);
      el(fixture, `clone-done-${action}`).click();
      expect(cloned).toEqual([{ path: '/home/me/DevCommanderProjects/repo', action }]);
    }
  });

  it('moves the focus to Cancel Clone while cloning and to Open or the form afterwards', async () => {
    const backend = fakeBackend();
    let rejectRun: ((e: unknown) => void) | null = null;
    let resolveRun: ((path: string) => void) | null = null;
    backend.startClone.mockImplementation(
      () =>
        new Promise<string>((resolve, reject) => {
          resolveRun = resolve;
          rejectRun = reject;
        }),
    );
    backend.cancelClone.mockImplementation(async () => {
      rejectRun?.(
        Object.assign(new Error('c'), {
          messageKey: 'errors.clone.cancelled',
          params: { leftover: '/home/me/DevCommanderProjects/repo', leftoverReason: 'foreign' },
        }),
      );
      return true;
    });
    const { fixture, url } = await open(backend, true);
    type(url(), 'https://github.com/o/repo.git');
    await afterValidation(fixture);
    el(fixture, 'clone-confirm').focus();
    el(fixture, 'clone-confirm').click();
    await settle(fixture);
    await sleep(5);
    expect(document.activeElement?.getAttribute('data-testid')).toBe('clone-cancel-running');
    el(fixture, 'clone-cancel-running').click();
    await settle(fixture, 5);
    await sleep(5);
    expect(document.activeElement).toBe(url());
    // Honest about what the cleanup kept.
    expect(el(fixture, 'clone-notice').textContent).toContain(
      '/home/me/DevCommanderProjects/repo was kept because it contains files',
    );

    el(fixture, 'clone-confirm').click();
    await settle(fixture);
    resolveRun!('/home/me/DevCommanderProjects/repo');
    await settle(fixture, 5);
    await sleep(5);
    expect(document.activeElement?.getAttribute('data-testid')).toBe('clone-done-open');
  });

  it('reports a folder the native folder dialog may not release instead of failing silently', async () => {
    const backend = fakeBackend();
    backend.pickCloneDirectory.mockRejectedValueOnce(
      Object.assign(new Error('root'), { messageKey: 'errors.clone.grant.tooBroad' }),
    );
    const { fixture } = await open(backend);
    el(fixture, 'clone-pick-directory').click();
    await settle(fixture);
    expect(el(fixture, 'clone-error').textContent).toContain('cannot be released for cloning');
  });

  it('after loading the defaults the URL gets the focus only if the focus is not in the dialog', async () => {
    for (const userMoved of [true, false]) {
      TestBed.resetTestingModule();
      const backend = fakeBackend();
      let release: (dir: string) => void = () => undefined;
      backend.defaultCloneDirectory.mockImplementation(
        () => new Promise<string>((resolve) => (release = resolve)),
      );
      const { fixture } = await open(backend);
      if (userMoved) {
        el(fixture, 'clone-cancel').focus();
      } else {
        (document.activeElement as HTMLElement | null)?.blur();
      }
      release('/home/me/DevCommanderProjects');
      await settle(fixture);
      expect(document.activeElement?.getAttribute('data-testid')).toBe(
        userMoved ? 'clone-cancel' : 'clone-url-input',
      );
    }
  });
});
