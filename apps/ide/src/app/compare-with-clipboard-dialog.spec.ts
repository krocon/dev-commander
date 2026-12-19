import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  CompareClipboardDialogComponent,
  CompareClipboardDialogData,
  DIFF_BACKEND_API,
  DiffBackendApi,
  FullDiffResult,
  InMemoryDiffBackend,
  folderOf,
  middleTruncate,
} from '@dev-commander/file-compare';

/** Prompt 036: the Compare with Clipboard result dialog. */

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function settle(fixture: ComponentFixture<unknown>, rounds = 4): Promise<void> {
  for (let i = 0; i < rounds; i += 1) {
    fixture.detectChanges();
    await fixture.whenStable();
    await sleep(0);
  }
  fixture.detectChanges();
}

const EDITOR = [
  '  <dl>',
  '    <dd>Angular</dd>',
  '    <dd>React</dd>',
  '  </dl>',
  '  <div class="videos">',
  '  </div>',
].join('\n');
const CLIPBOARD = [
  '  <dl>',
  '    <dd>Angular</dd>',
  '    <dd>Vue</dd>',
  '  </dl>',
  '  </div>',
].join('\n');

function data(overrides: Partial<CompareClipboardDialogData> = {}): CompareClipboardDialogData {
  return {
    fileName: 'index.html',
    filePath: '/Users/dev/site/public/products/index.html',
    selection: true,
    startLine: 560,
    lineNumbersExact: true,
    editor: { text: EDITOR, byteLen: EDITOR.length, lineCount: 6, eol: 'lf' },
    clipboard: { text: CLIPBOARD, byteLen: CLIPBOARD.length, lineCount: 5, eol: 'crlf' },
    ...overrides,
  };
}

async function open(
  input: CompareClipboardDialogData = data(),
  backend: DiffBackendApi = new InMemoryDiffBackend(),
) {
  TestBed.configureTestingModule({
    imports: [CompareClipboardDialogComponent],
    providers: [{ provide: DIFF_BACKEND_API, useValue: backend }],
  });
  const fixture = TestBed.createComponent(CompareClipboardDialogComponent);
  fixture.componentRef.setInput('data', input);
  let closed = 0;
  fixture.componentInstance.closed.subscribe(() => (closed += 1));
  await settle(fixture);
  const root = fixture.nativeElement as HTMLElement;
  const text = (sel: string) => (root.querySelector(sel)?.textContent ?? '').trim();
  return { fixture, root, text, closed: () => closed };
}

function sideLineNumbers(root: HTMLElement, pane: 0 | 1): string[] {
  const panes = root.querySelectorAll('.dc-fc-sbs-body .dc-fc-pane');
  return Array.from(panes[pane]?.querySelectorAll('.dc-fc-row .dc-fc-lnum') ?? [])
    .map((el) => (el.textContent ?? '').trim())
    .filter((n) => n.length > 0);
}

describe('CompareClipboardDialogComponent (Prompt 036)', () => {
  afterEach(() => TestBed.resetTestingModule());

  it('shows the clipboard left and the selection right with title, heads and info lines', async () => {
    const { root, text } = await open();
    expect(text('.dc-modal-title')).toBe('Clipboard vs index.html');
    expect(text('[data-testid="fc-left-title"]')).toBe('From clipboard');
    expect(text('[data-testid="fc-right-title"]')).toBe(
      'Selection from index.html (/Users/dev/site/public/products)',
    );
    expect(root.querySelector('[data-testid="fc-right-title"]')?.getAttribute('title')).toBe(
      '/Users/dev/site/public/products/index.html',
    );
    expect(text('[data-testid="fc-left-info"]')).toBe(`5 lines · ${CLIPBOARD.length} B · CRLF`);
    expect(text('[data-testid="fc-right-info"]')).toBe(`6 lines · ${EDITOR.length} B · LF`);
    // Clipboard text in the left pane, editor text in the right pane.
    const panes = root.querySelectorAll('.dc-fc-sbs-body .dc-fc-pane');
    expect(panes[0]?.textContent).toContain('Vue');
    expect(panes[1]?.textContent).toContain('class="videos"');
  });

  it('labels the whole file and unnamed buffers without "Selection from"', async () => {
    let view = await open(data({ selection: false, startLine: 1 }));
    expect(view.text('[data-testid="fc-right-title"]')).toBe(
      'index.html (/Users/dev/site/public/products)',
    );
    TestBed.resetTestingModule();
    view = await open(data({ fileName: 'Untitled-1', filePath: null, selection: false }));
    expect(view.text('[data-testid="fc-right-title"]')).toBe('Untitled-1');
    TestBed.resetTestingModule();
    view = await open(data({ fileName: 'Untitled-2', filePath: null, selection: true }));
    expect(view.text('[data-testid="fc-right-title"]')).toBe('Selection from Untitled-2');
  });

  it('numbers the editor side from the real start line in side-by-side and unified view', async () => {
    const { fixture, root } = await open();
    expect(sideLineNumbers(root, 0)[0]).toBe('1');
    expect(sideLineNumbers(root, 1)[0]).toBe('560');
    expect(sideLineNumbers(root, 1)).toContain('565');

    const unifiedBtn = root.querySelector<HTMLButtonElement>('button[aria-label="Unified Viewer"]');
    unifiedBtn?.click();
    await settle(fixture);
    const firstRow = root.querySelector('.dc-fc-unified .dc-fc-row.unified');
    const nums = Array.from(firstRow?.querySelectorAll('.dc-fc-lnum') ?? []).map((n) =>
      (n.textContent ?? '').trim(),
    );
    expect(nums).toEqual(['1', '560']);
  });

  it('starts at the first difference and steps with F7 / Shift+F7', async () => {
    const { fixture, root, text } = await open();
    expect(text('[data-testid="ccd-status"]')).toBe('2 differences · Difference 1 of 2');
    const host = root.querySelector('dc-file-compare') as HTMLElement;
    host.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'F7', bubbles: true, cancelable: true }),
    );
    await settle(fixture);
    expect(text('[data-testid="ccd-status"]')).toBe('2 differences · Difference 2 of 2');
    host.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'F7', shiftKey: true, bubbles: true, cancelable: true }),
    );
    await settle(fixture);
    expect(text('[data-testid="ccd-status"]')).toBe('2 differences · Difference 1 of 2');
    expect(root.querySelector('[data-testid="ccd-status"]')?.getAttribute('aria-live')).toBe(
      'polite',
    );
  });

  it('shows a distinct identical state and names line-ending-only differences', async () => {
    const same = 'a\nb\n';
    const { root, text } = await open(
      data({
        editor: { text: same, byteLen: 4, lineCount: 2, eol: 'lf' },
        clipboard: { text: 'a\r\nb\r\n', byteLen: 6, lineCount: 2, eol: 'crlf' },
      }),
    );
    expect(text('[data-testid="ccd-status"]')).toBe(
      'Contents are identical (only the line endings differ: CRLF vs. LF)',
    );
    expect(root.querySelector('.dc-ccd-status-identical')).not.toBeNull();
    TestBed.resetTestingModule();
    const same2 = await open(
      data({
        editor: { text: same, byteLen: 4, lineCount: 2, eol: 'lf' },
        clipboard: { text: same, byteLen: 4, lineCount: 2, eol: 'lf' },
      }),
    );
    expect(same2.text('[data-testid="ccd-status"]')).toBe('Contents are identical');
  });

  it('numbers from 1 when the selections are not adjacent and names mixed line endings', async () => {
    const { root, text } = await open(
      data({
        lineNumbersExact: false,
        editor: {
          text: EDITOR,
          byteLen: EDITOR.length,
          lineCount: 6,
          eol: 'crlf',
          mixedEolOnLoad: true,
        },
      }),
    );
    expect(sideLineNumbers(root, 1)[0]).toBe('1');
    expect(text('[data-testid="fc-right-info"]')).toBe(
      `6 lines · ${EDITOR.length} B · CRLF (file had mixed line endings when opened)`,
    );
  });

  it('names active whitespace/case options in the identical state', async () => {
    const { fixture, root, text } = await open(
      data({
        editor: { text: 'Value\n', byteLen: 6, lineCount: 1, eol: 'lf' },
        clipboard: { text: 'value\n', byteLen: 6, lineCount: 1, eol: 'lf' },
      }),
    );
    expect(text('[data-testid="ccd-status"]')).toBe('1 difference · Difference 1 of 1');
    const caseBox = root.querySelector<HTMLInputElement>('label[title="Ignore Case"] input');
    caseBox?.click();
    await settle(fixture);
    expect(text('[data-testid="ccd-status"]')).toBe(
      'Contents are identical (whitespace or case differences ignored)',
    );
  });

  it('keeps the left clipboard side read-only without swap/path/merge controls, and locks both sides when read-only', async () => {
    const { root } = await open();
    expect(root.querySelector('input.dc-fc-path-input')).toBeNull();
    expect(root.querySelector('.dc-fc-apply-btn')).toBeNull();
    expect(root.querySelector('button[aria-label="Swap left and right sides"]')).toBeNull();
    expect(root.querySelector('button[aria-label^="Apply right hunk"]')).toBeNull();
    expect(root.querySelector('.dc-fc-tabs')).toBeNull();
    expect(root.querySelector('button[aria-label^="Edit left line"]')).toBeNull();
    expect(root.querySelectorAll('.dc-fc-pane-header dc-icon[name="lock"]').length).toBe(1);
    // Right side is editable when writable (Prompt 037) and Sync-Scroll + Collapse are on by default.
    expect(root.querySelector('button[aria-label^="Edit right line"]')).not.toBeNull();
    expect(
      root
        .querySelector('button[aria-label="Collapse unchanged fragments"]')
        ?.getAttribute('aria-pressed'),
    ).toBe('true');
    expect(
      root.querySelector('[data-testid="fc-sync-scroll-btn"]')?.getAttribute('aria-pressed'),
    ).toBe('true');

    // Locked / read-only buffer falls back to full viewer-only mode (both sides locked).
    TestBed.resetTestingModule();
    const locked = await open(data({ readOnly: true, readOnlyReason: 'osPermission' }));
    expect(locked.root.querySelector('button[aria-label="Undo last compare change"]')).toBeNull();
    expect(locked.root.querySelector('button[aria-label^="Edit left line"]')).toBeNull();
    expect(locked.root.querySelector('button[aria-label^="Edit right line"]')).toBeNull();
    expect(locked.root.querySelector('[data-testid="fc-apply-hunk-right"]')).toBeNull();
    expect(locked.root.querySelectorAll('.dc-fc-pane-header dc-icon[name="lock"]').length).toBe(2);
  });

  it('shows a loading state until the diff arrives and an honest error when it fails', async () => {
    let finish!: (value: FullDiffResult) => void;
    const real = new InMemoryDiffBackend();
    const slow: DiffBackendApi = Object.assign(Object.create(real) as DiffBackendApi, {
      computeDiff: () => new Promise<FullDiffResult>((resolve) => (finish = resolve)),
    });
    const view = await open(data(), slow);
    expect(view.text('[data-testid="ccd-status"]')).toBe('Computing differences...');
    finish(
      await real.computeDiff(CLIPBOARD, EDITOR, {
        algorithm: 'histogram',
        whitespace: 'exact',
        ignoreEol: true,
        ignoreCase: false,
      }),
    );
    await settle(view.fixture);
    expect(view.text('[data-testid="ccd-status"]')).toContain('2 differences');

    TestBed.resetTestingModule();
    const failing: DiffBackendApi = Object.assign(Object.create(real) as DiffBackendApi, {
      computeDiff: () => Promise.reject(new Error('worker task failed')),
    });
    const broken = await open(data(), failing);
    expect(broken.text('[data-testid="ccd-status"]')).toBe(
      'The differences could not be computed: worker task failed',
    );
    expect(broken.root.querySelector('.dc-ccd-status-error')).not.toBeNull();
  });

  it('discards a stale diff answer that arrives after a newer one', async () => {
    const real = new InMemoryDiffBackend();
    const pending: ((v: FullDiffResult) => void)[] = [];
    const queued: DiffBackendApi = Object.assign(Object.create(real) as DiffBackendApi, {
      computeDiff: () => new Promise<FullDiffResult>((resolve) => pending.push(resolve)),
    });
    const { fixture, text } = await open(data(), queued);
    const opts = {
      algorithm: 'histogram',
      whitespace: 'exact',
      ignoreEol: true,
      ignoreCase: false,
    } as const;
    // A newer input (identical texts) replaces the first request before it answers.
    fixture.componentRef.setInput(
      'data',
      data({ clipboard: { text: EDITOR, byteLen: EDITOR.length, lineCount: 6, eol: 'lf' } }),
    );
    await settle(fixture);
    expect(pending.length).toBe(2);
    pending[1](await real.computeDiff(EDITOR, EDITOR, opts));
    await settle(fixture);
    pending[0](await real.computeDiff(CLIPBOARD, EDITOR, opts));
    await settle(fixture);
    expect(text('[data-testid="ccd-status"]')).toBe('Contents are identical');
  });

  it('closes on Escape and traps the focus inside the dialog', async () => {
    const { root, closed } = await open();
    const dialog = root.querySelector('dialog') as HTMLDialogElement;
    const focusable = [
      ...dialog.querySelectorAll<HTMLElement>(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    ].filter((n) => !n.hasAttribute('disabled'));
    expect(focusable.length).toBeGreaterThan(1);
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

    dialog.dispatchEvent(new Event('cancel', { cancelable: true }));
    expect(closed()).toBe(1);
  });

  it('focuses the diff region on open', async () => {
    const { root } = await open();
    await sleep(0);
    const host = root.querySelector('dc-file-compare');
    expect(host?.hasAttribute('data-autofocus')).toBe(true);
    expect(document.activeElement).toBe(host);
  });

  describe('helpers', () => {
    it('finds the folder for both separators and shortens long folders in the middle', () => {
      expect(folderOf('/a/b/c.ts')).toBe('/a/b');
      expect(folderOf('C:\\work\\src\\c.ts')).toBe('C:\\work\\src');
      expect(folderOf('c.ts')).toBe('');
      expect(folderOf(null)).toBe('');
      const long =
        '/Users/someone/WebstormProjects/astro-krocon-de/public/products/very/deep/folder';
      const short = middleTruncate(long, 30);
      expect(Array.from(short).length).toBe(30);
      expect(short.startsWith('/Users/someone/')).toBe(true);
      expect(short.endsWith('/deep/folder')).toBe(true);
      expect(short).toContain('\u2026');
      expect(middleTruncate('/short', 30)).toBe('/short');
    });
  });
});
