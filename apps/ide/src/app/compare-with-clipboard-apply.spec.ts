import { ComponentFixture, TestBed } from '@angular/core/testing';
import {
  CompareClipboardApplyResponse,
  CompareClipboardDialogComponent,
  CompareClipboardDialogData,
  CompareClipboardReadOnlyReason,
  DIFF_BACKEND_API,
  FileCompareComponent,
  InMemoryDiffBackend,
} from '@dev-commander/file-compare';
import { I18nService } from '@dev-commander/ui-kit';
import { afterEach, describe, expect, it, vi } from 'vitest';

/**
 * Prompt 037: Compare with Clipboard editing, explicit Apply to Editor, staleness/refresh,
 * discard confirmation, lock reasons, Jump to Source, Sync-Scroll toggle, and EN/DE ARIA/A11y.
 */

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function settle(fixture: ComponentFixture<unknown>, rounds = 5): Promise<void> {
  for (let i = 0; i < rounds; i += 1) {
    fixture.detectChanges();
    await fixture.whenStable();
    await sleep(0);
  }
  fixture.detectChanges();
}

const EDITOR_TEXT = [
  '  <dl>',
  '    <dd>Angular</dd>',
  '    <dd>React</dd>',
  '  </dl>',
  '  <div class="videos">',
  '  </div>',
].join('\n');

const CLIPBOARD_TEXT = [
  '  <dl>',
  '    <dd>Angular</dd>',
  '    <dd>Vue</dd>',
  '  </dl>',
  '  </div>',
].join('\n');

function makeData(overrides: Partial<CompareClipboardDialogData> = {}): CompareClipboardDialogData {
  return {
    fileName: 'index.html',
    filePath: '/Users/dev/site/index.html',
    selection: true,
    startLine: 560,
    lineNumbersExact: true,
    bufferId: 'buf-1',
    viewId: 'primary',
    revision: 3,
    start: { line: 560, column: 1 },
    end: { line: 565, column: 9 },
    singleRange: true,
    readOnly: false,
    readOnlyReason: null,
    canApply: true,
    editor: { text: EDITOR_TEXT, byteLen: EDITOR_TEXT.length, lineCount: 6, eol: 'lf' },
    clipboard: { text: CLIPBOARD_TEXT, byteLen: CLIPBOARD_TEXT.length, lineCount: 5, eol: 'lf' },
    ...overrides,
  };
}

interface OpenOptions {
  readonly data?: CompareClipboardDialogData;
  readonly liveRevision?: number | null;
  readonly liveReadOnly?: boolean | null;
  readonly liveReadOnlyReason?: CompareClipboardReadOnlyReason | null;
  readonly bufferClosed?: boolean;
  readonly applyHandler?: (text: string) => Promise<CompareClipboardApplyResponse>;
  readonly refreshHandler?: () => Promise<CompareClipboardDialogData | null>;
  readonly locale?: 'en' | 'de';
}

async function openDialog(opts: OpenOptions = {}) {
  TestBed.configureTestingModule({
    imports: [CompareClipboardDialogComponent],
    providers: [{ provide: DIFF_BACKEND_API, useValue: new InMemoryDiffBackend() }],
  });
  const i18n = TestBed.inject(I18nService);
  await i18n.setLocale(opts.locale ?? 'en');
  const fixture = TestBed.createComponent(CompareClipboardDialogComponent);
  const initialData = opts.data ?? makeData();
  fixture.componentRef.setInput('data', initialData);
  if (opts.liveRevision !== undefined) {
    fixture.componentRef.setInput('liveRevision', opts.liveRevision);
  }
  if (opts.liveReadOnly !== undefined) {
    fixture.componentRef.setInput('liveReadOnly', opts.liveReadOnly);
  }
  if (opts.liveReadOnlyReason !== undefined) {
    fixture.componentRef.setInput('liveReadOnlyReason', opts.liveReadOnlyReason);
  }
  if (opts.bufferClosed !== undefined) {
    fixture.componentRef.setInput('bufferClosed', opts.bufferClosed);
  }
  const appliedTexts: string[] = [];
  let rev = initialData.revision ?? 0;
  const defaultApply = async (text: string): Promise<CompareClipboardApplyResponse> => {
    appliedTexts.push(text);
    rev += 1;
    const lines = text.split('\n');
    return {
      kind: 'applied',
      changed: true,
      text,
      revision: rev,
      end: {
        line: initialData.startLine + lines.length - 1,
        column: (lines[lines.length - 1]?.length ?? 0) + 1,
      },
      lineCount: lines.length,
      byteLen: new TextEncoder().encode(text).length,
      eol: initialData.editor.eol,
    };
  };
  fixture.componentRef.setInput('applyHandler', opts.applyHandler ?? defaultApply);
  if (opts.refreshHandler) {
    fixture.componentRef.setInput('refreshHandler', opts.refreshHandler);
  }
  let closedCount = 0;
  const jumps: { readonly line: number; readonly stale: boolean }[] = [];
  fixture.componentInstance.closed.subscribe(() => (closedCount += 1));
  fixture.componentInstance.jumpToSource.subscribe((j) => jumps.push(j));
  await settle(fixture);
  const root = fixture.nativeElement as HTMLElement;
  const text = (sel: string) => (root.querySelector(sel)?.textContent ?? '').trim();
  return {
    fixture,
    root,
    text,
    appliedTexts,
    closedCount: () => closedCount,
    jumps,
  };
}

describe('CompareClipboardDialogComponent (Prompt 037)', () => {
  afterEach(() => {
    TestBed.resetTestingModule();
    localStorage.clear();
    vi.restoreAllMocks();
  });

  it('applies a hunk via >>, supports inline edit + dialog Undo/Redo, and never writes to clipboard', async () => {
    const clipWrite = vi.fn();
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: clipWrite, readText: vi.fn() },
    });

    const { fixture, root, appliedTexts, closedCount } = await openDialog();
    const applyBtn = () => root.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!;

    // Initially clean: Apply to Editor is disabled, no Modified badge, left side strictly read-only.
    expect(applyBtn().disabled).toBe(true);
    expect(root.querySelector('[data-testid="fc-right-modified"]')).toBeNull();
    expect(root.querySelector('button[aria-label^="Apply right hunk"]')).toBeNull();
    expect(root.querySelector('button[aria-label^="Edit left line"]')).toBeNull();

    // >> hunk button is keyboard-reachable with descriptive aria-label.
    const hunkBtns = root.querySelectorAll<HTMLButtonElement>(
      '[data-testid="fc-apply-hunk-right"]',
    );
    expect(hunkBtns.length).toBe(2);
    expect(hunkBtns[0].tagName).toBe('BUTTON');
    expect(hunkBtns[0].getAttribute('aria-label')).toBe('Apply block 1 from clipboard to editor');

    // Click >> on hunk 1 -> updates working copy ONLY (editor not called yet).
    hunkBtns[0].click();
    await settle(fixture);
    expect(appliedTexts).toEqual([]);
    expect(applyBtn().disabled).toBe(false);
    expect(root.querySelector('[data-testid="fc-right-modified"]')?.textContent?.trim()).toBe(
      'Modified',
    );
    expect(root.querySelectorAll('.dc-fc-sbs-body .dc-fc-pane')[1]?.textContent).toContain('Vue');

    // Dialog Undo (Cmd/Ctrl+Z) restores working copy and disables Apply again.
    const fcHost = root.querySelector('dc-file-compare') as HTMLElement;
    fcHost.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'z', ctrlKey: true, bubbles: true, cancelable: true }),
    );
    await settle(fixture);
    expect(applyBtn().disabled).toBe(true);
    expect(root.querySelector('[data-testid="fc-right-modified"]')).toBeNull();

    // Dialog Redo (Cmd/Ctrl+Shift+Z) re-applies the working copy change.
    fcHost.dispatchEvent(
      new KeyboardEvent('keydown', {
        key: 'z',
        ctrlKey: true,
        shiftKey: true,
        bubbles: true,
        cancelable: true,
      }),
    );
    await settle(fixture);
    expect(applyBtn().disabled).toBe(false);

    // Inline edit on right side + Escape cancels only the inline input (dialog stays open, W3: preventDefault).
    const editLineBtn = root.querySelector<HTMLButtonElement>(
      'button[aria-label="Edit right line 3"]',
    )!;
    editLineBtn.click();
    await settle(fixture);
    const input = root.querySelector<HTMLInputElement>('input.dc-fc-inline-input')!;
    expect(input).not.toBeNull();
    input.value = '    <dd>Svelte</dd>';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    const escEvent = new KeyboardEvent('keydown', {
      key: 'Escape',
      bubbles: true,
      cancelable: true,
    });
    input.dispatchEvent(escEvent);
    await settle(fixture);
    expect(escEvent.defaultPrevented).toBe(true);
    expect(root.querySelector('input.dc-fc-inline-input')).toBeNull();
    expect(root.querySelector('[data-testid="compare-clipboard-dialog"]')).not.toBeNull();
    expect(closedCount()).toBe(0);

    // Commit inline edit with Enter.
    root.querySelector<HTMLButtonElement>('button[aria-label="Edit right line 3"]')!.click();
    await settle(fixture);
    const input2 = root.querySelector<HTMLInputElement>('input.dc-fc-inline-input')!;
    input2.value = '    <dd>Solid</dd>';
    input2.dispatchEvent(new Event('input', { bubbles: true }));
    input2.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }),
    );
    await settle(fixture);
    expect(root.querySelectorAll('.dc-fc-sbs-body .dc-fc-pane')[1]?.textContent).toContain('Solid');
    expect(clipWrite).not.toHaveBeenCalled();
  });

  it('keeps dialog open after Apply to Editor, updates diff/revision/status, and uses new revision on 2nd Apply', async () => {
    const revisionsSeen: number[] = [];
    let currentRev = 3;
    let liveRev = 3;
    const { fixture, root, text } = await openDialog({
      liveRevision: liveRev,
      applyHandler: async (appliedText) => {
        revisionsSeen.push(currentRev);
        currentRev += 1;
        liveRev = currentRev;
        fixture.componentRef.setInput('liveRevision', liveRev);
        const lines = appliedText.split('\n');
        return {
          kind: 'applied',
          changed: true,
          text: appliedText,
          revision: currentRev,
          end: { line: 560 + lines.length - 1, column: (lines[lines.length - 1]?.length ?? 0) + 1 },
          lineCount: lines.length,
          byteLen: appliedText.length,
          eol: 'lf',
        };
      },
    });

    // Apply hunk 1 via >> and click Apply to Editor.
    root.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
    await settle(fixture);
    root.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.click();
    await settle(fixture);

    // Dialog stays open, dirty cleared, live status announces applied, remaining diff count is 1.
    expect(root.querySelector('[data-testid="compare-clipboard-dialog"]')).not.toBeNull();
    expect(root.querySelector('[data-testid="fc-right-modified"]')).toBeNull();
    expect(root.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.disabled).toBe(
      true,
    );
    expect(text('[data-testid="ccd-status"]')).toContain('Changes applied to editor');
    expect(text('[data-testid="ccd-status"]')).toContain('1 difference');
    expect(root.querySelector('[data-testid="ccd-stale-banner"]')).toBeNull();

    // Apply hunk 2 -> second Apply sends updated revision (4) and makes both sides identical.
    root.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
    await settle(fixture);
    root.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.click();
    await settle(fixture);

    expect(revisionsSeen).toEqual([3, 4]);
    expect(text('[data-testid="ccd-status"]')).toContain('Changes applied to editor');
    expect(text('[data-testid="ccd-status"]')).toContain('Contents are identical');
    // Right line numbers still start at real document startLine 560.
    const rightNums = Array.from(
      root.querySelectorAll('.dc-fc-sbs-body .dc-fc-pane')[1]?.querySelectorAll('.dc-fc-lnum') ??
        [],
    )
      .map((el) => (el.textContent ?? '').trim())
      .filter(Boolean);
    expect(rightNums[0]).toBe('560');
  });

  it('asks for discard confirmation on Close/Escape/X when dirty with focus trap and default focus on Cancel', async () => {
    const { fixture, root, closedCount, appliedTexts } = await openDialog();
    root.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
    await settle(fixture);

    // Clicking Close opens confirmation modal instead of closing immediately.
    root.querySelector<HTMLButtonElement>('[data-testid="ccd-close-btn"]')!.click();
    await settle(fixture);
    expect(closedCount()).toBe(0);
    expect(root.querySelector('[data-testid="ccd-discard-dialog"]')).not.toBeNull();

    // Default focus lands on Cancel (not Discard), and Tab/Shift+Tab are trapped inside confirm dialog.
    const cancelBtn = root.querySelector<HTMLButtonElement>('[data-testid="ccd-discard-cancel"]')!;
    const discardBtn = root.querySelector<HTMLButtonElement>(
      '[data-testid="ccd-discard-confirm"]',
    )!;
    expect(document.activeElement).toBe(cancelBtn);
    const confirmDialog = discardBtn.closest('dialog') as HTMLDialogElement;
    const focusable = [
      ...confirmDialog.querySelectorAll<HTMLElement>(
        'button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])',
      ),
    ].filter((el) => !el.hasAttribute('disabled'));
    const last = focusable[focusable.length - 1];
    last.focus();
    const tab = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
    last.dispatchEvent(tab);
    expect(tab.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(focusable[0]);

    // Cancel keeps dialog open and preserves unsaved working copy.
    cancelBtn.click();
    await settle(fixture);
    expect(closedCount()).toBe(0);
    expect(root.querySelector('[data-testid="fc-right-modified"]')).not.toBeNull();

    // Escape (`cancel` event on outer <dialog>) also opens discard confirmation.
    const outerDialog = root.querySelector('dialog') as HTMLDialogElement;
    outerDialog.dispatchEvent(new Event('cancel', { cancelable: true }));
    await settle(fixture);
    expect(closedCount()).toBe(0);
    expect(root.querySelector('[data-testid="ccd-discard-dialog"]')?.closest('dialog')?.open).toBe(
      true,
    );

    // Confirming Discard closes without calling Apply to Editor.
    root.querySelector<HTMLButtonElement>('[data-testid="ccd-discard-confirm"]')!.click();
    await settle(fixture);
    expect(closedCount()).toBe(1);
    expect(appliedTexts).toEqual([]);
  });

  it('detects live staleness and backend conflict: whole doc offers Refresh (with discard confirm if dirty), selection offers Close', async () => {
    // 1. Whole-document comparison: live revision change -> stale banner with Refresh.
    let refreshes = 0;
    const whole = makeData({ selection: false, startLine: 1, revision: 5 });
    const view = await openDialog({
      data: whole,
      liveRevision: 5,
      refreshHandler: async () => {
        refreshes += 1;
        return makeData({
          selection: false,
          startLine: 1,
          revision: 6,
          editor: { text: CLIPBOARD_TEXT, byteLen: CLIPBOARD_TEXT.length, lineCount: 5, eol: 'lf' },
        });
      },
    });

    // Make a working-copy change first, then simulate background revision bump.
    view.root.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
    await settle(view.fixture);
    view.fixture.componentRef.setInput('liveRevision', 6);
    await settle(view.fixture);

    const staleBanner = view.root.querySelector('[data-testid="ccd-stale-banner"]');
    expect(staleBanner).not.toBeNull();
    expect(staleBanner?.getAttribute('role')).toBe('status');
    expect(staleBanner?.textContent).toContain('The editor content has changed');
    expect(
      view.root.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.disabled,
    ).toBe(true);

    // Refresh while dirty asks discard confirmation first.
    view.root.querySelector<HTMLButtonElement>('[data-testid="ccd-refresh-btn"]')!.click();
    await settle(view.fixture);
    expect(refreshes).toBe(0);
    expect(
      view.root.querySelector('[data-testid="ccd-discard-dialog"]')?.closest('dialog')?.open,
    ).toBe(true);
    view.root.querySelector<HTMLButtonElement>('[data-testid="ccd-discard-confirm"]')!.click();
    await settle(view.fixture);
    expect(refreshes).toBe(1);
    expect(view.root.querySelector('[data-testid="ccd-stale-banner"]')).toBeNull();
    expect(view.text('[data-testid="ccd-status"]')).toBe('Contents are identical');

    // 2. Selection comparison: backend conflict on Apply -> role="alert" banner, no Refresh, Close offered.
    TestBed.resetTestingModule();
    const sel = await openDialog({
      data: makeData({ selection: true, revision: 3 }),
      liveRevision: 3,
      applyHandler: async () => ({ kind: 'conflict' }),
    });
    sel.root.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
    await settle(sel.fixture);
    sel.root.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.click();
    await settle(sel.fixture);

    const conflictBanner = sel.root.querySelector('[data-testid="ccd-stale-banner"]');
    expect(conflictBanner?.getAttribute('role')).toBe('alert');
    expect(conflictBanner?.textContent).toContain('The compared selection is outdated');
    expect(sel.root.querySelector('[data-testid="ccd-refresh-btn"]')).toBeNull();
    expect(sel.root.querySelector('[data-testid="ccd-stale-close-btn"]')).not.toBeNull();
    expect(
      sel.root.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.disabled,
    ).toBe(true);
  });

  it('shows visible lock banners for read-only reasons, closed buffer, missing permission, and multi-range selection', async () => {
    const cases: {
      readonly label: string;
      readonly opts: OpenOptions;
      readonly expectedText: string;
    }[] = [
      {
        label: 'read-only manualToggle',
        opts: { data: makeData({ readOnly: true, readOnlyReason: 'manualToggle' }) },
        expectedText: 'the buffer is locked as read-only',
      },
      {
        label: 'read-only osPermission',
        opts: { data: makeData({ readOnly: true, readOnlyReason: 'osPermission' }) },
        expectedText: 'the file is read-only on disk',
      },
      {
        label: 'read-only libraryPath',
        opts: { data: makeData({ readOnly: true, readOnlyReason: 'libraryPath' }) },
        expectedText: 'library files are read-only',
      },
      {
        label: 'read-only binaryAsset',
        opts: { data: makeData({ readOnly: true, readOnlyReason: 'binaryAsset' }) },
        expectedText: 'binary assets are read-only',
      },
      {
        label: 'buffer closed',
        opts: { bufferClosed: true },
        expectedText: 'the file was closed in the editor',
      },
      {
        label: 'missing window permission',
        opts: { data: makeData({ canApply: false }) },
        expectedText: 'editing is not permitted in this window',
      },
      {
        label: 'multi-caret/block selection',
        opts: { data: makeData({ singleRange: false }) },
        expectedText: 'only a single selection or the whole file can be written back',
      },
    ];

    for (const item of cases) {
      TestBed.resetTestingModule();
      const view = await openDialog(item.opts);
      const banner = view.root.querySelector('[data-testid="ccd-lock-banner"]');
      expect(banner, item.label).not.toBeNull();
      expect(banner?.getAttribute('role')).toBe('status');
      expect(banner?.textContent).toContain(item.expectedText);
      expect(
        view.root.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.disabled,
      ).toBe(true);
      expect(view.root.querySelector('[data-testid="fc-apply-hunk-right"]')).toBeNull();
    }
  });

  it('Jump to Source (F4 & button) emits real document line and respects discard confirmation + stale flag', async () => {
    const { fixture, root, jumps } = await openDialog({ liveRevision: 3 });

    // Hunk 1 is at raw rightLine 3 -> document line 560 + 2 = 562.
    const fcHost = root.querySelector('dc-file-compare') as HTMLElement;
    fcHost.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'F4', bubbles: true, cancelable: true }),
    );
    await settle(fixture);
    expect(jumps).toEqual([{ line: 562, stale: false }]);

    // Focusing right line 5 -> Jump to Source button emits 560 + 4 = 564.
    const line5 = root.querySelector<HTMLButtonElement>('button[aria-label="Edit right line 5"]')!;
    line5.dispatchEvent(new FocusEvent('focus'));
    await settle(fixture);
    root.querySelector<HTMLButtonElement>('[data-testid="fc-jump-to-source-btn"]')!.click();
    await settle(fixture);
    expect(jumps[1]).toEqual({ line: 564, stale: false });

    // Dirty + stale: triggers discard confirmation first, then emits stale: true.
    root.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
    await settle(fixture);
    fixture.componentRef.setInput('liveRevision', 9);
    await settle(fixture);
    root.querySelector<HTMLButtonElement>('[data-testid="fc-header-jump-to-source-btn"]')!.click();
    await settle(fixture);
    expect(jumps.length).toBe(2);
    expect(root.querySelector('[data-testid="ccd-discard-dialog"]')?.closest('dialog')?.open).toBe(
      true,
    );
    root.querySelector<HTMLButtonElement>('[data-testid="ccd-discard-confirm"]')!.click();
    await settle(fixture);
    expect(jumps[2]).toEqual({ line: 564, stale: true });
  });

  it('renders genuine German umlauts for all Prompt 037 buttons, banners, and confirmation modal', async () => {
    const { fixture, root, text } = await openDialog({ locale: 'de', liveRevision: 3 });
    expect(text('[data-testid="ccd-apply-btn"]')).toBe('In den Editor übernehmen');
    expect(text('[data-testid="ccd-close-btn"]')).toBe('Schließen');
    expect(
      root.querySelector('[data-testid="fc-jump-to-source-btn"]')?.getAttribute('aria-label'),
    ).toBe('Zur Quelle springen (F4)');
    expect(
      root.querySelector('[data-testid="fc-sync-scroll-btn"]')?.getAttribute('aria-label'),
    ).toBe('Synchron scrollen');
    expect(
      root.querySelector('[data-testid="fc-apply-hunk-right"]')?.getAttribute('aria-label'),
    ).toBe('Block 1 aus der Zwischenablage in den Editor übernehmen');

    // Dirty -> Modified badge in German -> Close triggers German discard dialog.
    root.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
    await settle(fixture);
    expect(text('[data-testid="fc-right-modified"]')).toBe('Geändert');
    root.querySelector<HTMLButtonElement>('[data-testid="ccd-close-btn"]')!.click();
    await settle(fixture);
    const confirmDialog = root
      .querySelector('[data-testid="ccd-discard-dialog"]')
      ?.closest('dialog');
    expect(confirmDialog?.querySelector('.dc-modal-title')?.textContent?.trim()).toBe(
      'Änderungen verwerfen?',
    );
    expect(text('[data-testid="ccd-discard-cancel"]')).toBe('Abbrechen');
    expect(text('[data-testid="ccd-discard-confirm"]')).toBe('Verwerfen');
  });

  it('Sync-Scroll toggle defaults to true in FileCompareComponent, decouples scrolling when off, and F7 still aligns both panes', async () => {
    TestBed.configureTestingModule({
      imports: [FileCompareComponent],
      providers: [{ provide: DIFF_BACKEND_API, useValue: new InMemoryDiffBackend() }],
    });
    const fixture = TestBed.createComponent(FileCompareComponent);
    const leftLines = Array.from({ length: 120 }, (_, i) => `left line ${i + 1}`);
    const rightLines = [...leftLines];
    rightLines[5] = 'right changed 6';
    rightLines[90] = 'right changed 91';
    fixture.componentRef.setInput('leftContent', leftLines.join('\n') + '\n');
    fixture.componentRef.setInput('rightContent', rightLines.join('\n') + '\n');
    await settle(fixture);

    const root = fixture.nativeElement as HTMLElement;
    const syncBtn = root.querySelector<HTMLButtonElement>('[data-testid="fc-sync-scroll-btn"]')!;
    expect(syncBtn.getAttribute('aria-pressed')).toBe('true');

    const panes = root.querySelectorAll<HTMLDivElement>('.dc-fc-sbs-body .dc-fc-pane');
    const leftPane = panes[0];
    const rightPane = panes[1];

    // Sync ON: scrolling left mirrors right.
    leftPane.scrollTop = 220;
    leftPane.dispatchEvent(new Event('scroll'));
    await settle(fixture, 2);
    expect(rightPane.scrollTop).toBe(220);

    // Toggle Sync OFF -> aria-pressed="false", scrolling left does NOT move right (and vice versa).
    syncBtn.click();
    await settle(fixture, 2);
    expect(syncBtn.getAttribute('aria-pressed')).toBe('false');

    leftPane.scrollTop = 500;
    leftPane.dispatchEvent(new Event('scroll'));
    await settle(fixture, 2);
    expect(rightPane.scrollTop).toBe(220);

    rightPane.scrollTop = 88;
    rightPane.dispatchEvent(new Event('scroll'));
    await settle(fixture, 2);
    expect(leftPane.scrollTop).toBe(500);

    // F7 navigates to next difference and aligns BOTH panes even with Sync-Scroll OFF.
    root.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'F7', bubbles: true, cancelable: true }),
    );
    await settle(fixture, 2);
    expect(leftPane.scrollTop).toBe(rightPane.scrollTop);
    expect(leftPane.scrollTop).toBeGreaterThan(0);
  });

  it('K1: left and right diff panes virtualize independently when syncScrolling is false on >100 lines', async () => {
    TestBed.configureTestingModule({
      imports: [FileCompareComponent],
      providers: [{ provide: DIFF_BACKEND_API, useValue: new InMemoryDiffBackend() }],
    });
    const fixture = TestBed.createComponent(FileCompareComponent);
    const leftLines = Array.from({ length: 160 }, (_, i) => `left-row-${i + 1}`);
    const rightLines = Array.from({ length: 160 }, (_, i) => `right-row-${i + 1}`);
    fixture.componentRef.setInput('leftContent', leftLines.join('\n') + '\n');
    fixture.componentRef.setInput('rightContent', rightLines.join('\n') + '\n');
    await settle(fixture);

    const root = fixture.nativeElement as HTMLElement;
    const syncBtn = root.querySelector<HTMLButtonElement>('[data-testid="fc-sync-scroll-btn"]')!;
    syncBtn.click();
    await settle(fixture, 2);
    expect(syncBtn.getAttribute('aria-pressed')).toBe('false');

    const panes = root.querySelectorAll<HTMLDivElement>('.dc-fc-sbs-body .dc-fc-pane');
    const leftPane = panes[0];
    const rightPane = panes[1];
    const leftSlice = () => leftPane.querySelector<HTMLDivElement>('.dc-fc-vslice')!;
    const rightSlice = () => rightPane.querySelector<HTMLDivElement>('.dc-fc-vslice')!;
    const paneNums = (pane: HTMLElement) =>
      Array.from(pane.querySelectorAll('.dc-fc-row .dc-fc-lnum')).map((el) =>
        (el.textContent ?? '').trim(),
      );

    // 1. Scroll left pane down -> left transform & rendered rows advance, right pane stays at top.
    leftPane.scrollTop = 2200;
    leftPane.dispatchEvent(new Event('scroll'));
    await settle(fixture, 2);
    expect(leftSlice().style.transform).not.toBe('translateY(0px)');
    expect(paneNums(leftPane)).toContain('100');
    expect(paneNums(leftPane)).not.toContain('1');
    expect(rightSlice().style.transform).toBe('translateY(0px)');
    expect(paneNums(rightPane)).toContain('1');

    // 2. Scroll left back to top and scroll right pane down -> right advances, left stays at top with rows intact.
    leftPane.scrollTop = 0;
    leftPane.dispatchEvent(new Event('scroll'));
    rightPane.scrollTop = 2200;
    rightPane.dispatchEvent(new Event('scroll'));
    await settle(fixture, 2);
    expect(rightSlice().style.transform).not.toBe('translateY(0px)');
    expect(paneNums(rightPane)).toContain('100');
    expect(leftSlice().style.transform).toBe('translateY(0px)');
    expect(paneNums(leftPane)).toContain('1');
    expect(paneNums(leftPane).length).toBeGreaterThan(0);

    // W3: left inline-edit Escape also calls preventDefault() so a hosting <dialog> does not cancel.
    const leftEditBtn = leftPane.querySelector<HTMLButtonElement>(
      'button[aria-label="Edit left line 1"]',
    )!;
    leftEditBtn.click();
    await settle(fixture, 2);
    const leftInput = leftPane.querySelector<HTMLInputElement>('input.dc-fc-inline-input')!;
    expect(leftInput).not.toBeNull();
    const leftEsc = new KeyboardEvent('keydown', {
      key: 'Escape',
      bubbles: true,
      cancelable: true,
    });
    leftInput.dispatchEvent(leftEsc);
    await settle(fixture, 2);
    expect(leftEsc.defaultPrevented).toBe(true);
    expect(leftPane.querySelector('input.dc-fc-inline-input')).toBeNull();
  });

  it('G5: announces no-op status and clears dirty state when Apply returns changed: false (EN & DE)', async () => {
    for (const [locale, expectedStatus, forbiddenStatus] of [
      ['en', 'No changes applied', 'Changes applied to editor'],
      ['de', 'Keine Änderungen übernommen', 'Änderungen in den Editor übernommen'],
    ] as const) {
      TestBed.resetTestingModule();
      const { fixture, root, text } = await openDialog({
        locale,
        applyHandler: async () => ({
          kind: 'applied',
          changed: false,
          text: EDITOR_TEXT,
          revision: 3,
          end: { line: 565, column: 9 },
          lineCount: 6,
          byteLen: EDITOR_TEXT.length,
          eol: 'lf',
        }),
      });

      root.querySelector<HTMLButtonElement>('[data-testid="fc-apply-hunk-right"]')!.click();
      await settle(fixture);
      expect(root.querySelector('[data-testid="fc-right-modified"]')).not.toBeNull();

      root.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.click();
      await settle(fixture);

      expect(root.querySelector('[data-testid="fc-right-modified"]')).toBeNull();
      expect(root.querySelector<HTMLButtonElement>('[data-testid="ccd-apply-btn"]')!.disabled).toBe(
        true,
      );
      expect(text('[data-testid="ccd-status"]')).toContain(expectedStatus);
      expect(text('[data-testid="ccd-status"]')).not.toContain(forbiddenStatus);
    }
  });
});
