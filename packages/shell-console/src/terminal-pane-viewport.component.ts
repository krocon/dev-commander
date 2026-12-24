import {
  Component,
  DestroyRef,
  ElementRef,
  afterNextRender,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DcIconComponent, LazyStylesheetLoader } from '@dev-commander/ui-kit';
import { FitAddon } from '@xterm/addon-fit';
import { ISearchOptions, SearchAddon } from '@xterm/addon-search';
import { WebLinksAddon } from '@xterm/addon-web-links';
import { ILink, ILinkProvider, ITheme, Terminal } from '@xterm/xterm';
import { ShellFileLinkEvent, detectTerminalLinks } from './shell-backend.api';

export interface TerminalViewportSize {
  readonly cols: number;
  readonly rows: number;
}

export interface TerminalSearchStatus {
  readonly resultIndex: number;
  readonly resultCount: number;
}

const ANSI_STRIP_PATTERN =
  // eslint-disable-next-line no-control-regex
  /\x1b(?:\][^\x07\x1b]*(?:\x07|\x1b\\)|\[[0-?]*[ -/]*[@-~]|[@-Z\\-_])/g;

function isJsdomEnvironment(): boolean {
  return typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent);
}

function isMacPlatform(): boolean {
  if (typeof navigator === 'undefined') {
    return false;
  }
  return /mac|iphone|ipad|ipod/i.test(navigator.platform || navigator.userAgent);
}

function clampByte(n: number): number {
  return Math.max(0, Math.min(255, Math.round(n)));
}

function cssColorToHex(color: string | undefined): string | undefined {
  if (!color) {
    return undefined;
  }
  const trimmed = color.trim();
  if (/^#[0-9a-f]{6}$/i.test(trimmed)) {
    return trimmed;
  }
  const shortHex = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/i.exec(trimmed);
  if (shortHex) {
    return `#${shortHex[1]}${shortHex[1]}${shortHex[2]}${shortHex[2]}${shortHex[3]}${shortHex[3]}`;
  }
  const rgbMatch = /^rgba?\(\s*([\d.]+)[,\s]+([\d.]+)[,\s]+([\d.]+)/i.exec(trimmed);
  if (rgbMatch) {
    const r = clampByte(Number.parseFloat(rgbMatch[1])).toString(16).padStart(2, '0');
    const g = clampByte(Number.parseFloat(rgbMatch[2])).toString(16).padStart(2, '0');
    const b = clampByte(Number.parseFloat(rgbMatch[3])).toString(16).padStart(2, '0');
    return `#${r}${g}${b}`;
  }
  return undefined;
}

/**
 * Evaluates a platform keyboard event for copy/paste/workbench shortcut routing.
 * Returns `'copy'`, `'paste'`, `'clear'`, `'host'` (pass through to workbench), or `'pty'` (forward to xterm/PTY).
 */
export function classifyTerminalShortcut(
  event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey' | 'altKey'>,
  options: {
    readonly isMac: boolean;
    readonly hasSelection: boolean;
    readonly isAlternateBuffer: boolean;
  },
): 'copy' | 'paste' | 'clear' | 'host' | 'pty' {
  const key = event.key.toLowerCase();

  // Terminal AI Agent (Cmd+I on macOS, Ctrl+Shift+I everywhere)
  if (
    (event.metaKey && !event.ctrlKey && !event.altKey && key === 'i') ||
    (event.ctrlKey && event.shiftKey && !event.altKey && key === 'i')
  ) {
    return 'host';
  }

  // Scrollback Search (Cmd+F / Ctrl+Shift+F always, Ctrl+F when not inside alternate screen TUI)
  if (
    (event.metaKey && !event.ctrlKey && !event.altKey && key === 'f') ||
    (event.ctrlKey && event.shiftKey && !event.altKey && key === 'f') ||
    (event.ctrlKey && !event.metaKey && !event.altKey && !options.isAlternateBuffer && key === 'f')
  ) {
    return 'host';
  }

  // Clear terminal buffer (Cmd+K on macOS, Ctrl+Shift+K everywhere)
  if (
    (options.isMac && event.metaKey && !event.ctrlKey && !event.altKey && key === 'k') ||
    (event.ctrlKey && event.shiftKey && !event.altKey && key === 'k')
  ) {
    return 'clear';
  }

  if (options.isMac) {
    if (event.metaKey && !event.ctrlKey && !event.altKey && key === 'c' && options.hasSelection) {
      return 'copy';
    }
    if (event.metaKey && !event.ctrlKey && !event.altKey && key === 'v') {
      return 'paste';
    }
    return 'pty';
  }

  // Windows / Linux: Ctrl+C copies when text is selected, otherwise sends SIGINT (\x03) to PTY
  if (event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey && key === 'c') {
    return options.hasSelection ? 'copy' : 'pty';
  }
  if (event.ctrlKey && event.shiftKey && !event.metaKey && !event.altKey && key === 'c') {
    return options.hasSelection ? 'copy' : 'host';
  }
  if (event.ctrlKey && event.shiftKey && !event.metaKey && !event.altKey && key === 'v') {
    return 'paste';
  }

  return 'pty';
}

@Component({
  selector: 'dc-terminal-pane-viewport',
  imports: [DcIconComponent],
  template: `
    <div
      class="tpv-shell"
      [class.focused]="focused()"
      [class.exited]="exited()"
      (pointerdown)="onSurfacePointerDown()"
    >
      <div
        #xtermHost
        class="tpv-xterm-host"
        role="region"
        [attr.aria-label]="ariaLabel()"
        [attr.data-session-id]="sessionId()"
        data-theme-tokens="--term-fg --term-bg --term-cursor --ed-selection --term-ansi-0 --term-ansi-1 --term-ansi-2 --term-ansi-3 --term-ansi-4 --term-ansi-5 --term-ansi-6 --term-ansi-7"
      ></div>

      @if (fallbackMode()) {
        <pre class="tpv-fallback-log" role="log" aria-live="off">{{ fallbackText() }}</pre>
      }

      @if (!isAtBottom() && !fallbackMode()) {
        <button
          type="button"
          class="tpv-scroll-bottom-pill"
          aria-label="Jump to bottom of terminal output"
          title="Jump to bottom"
          (click)="scrollToBottom()"
        >
          <dc-icon name="chevron-down" [size]="12" />
          <span>Bottom</span>
        </button>
      }

      @if (exited()) {
        <div class="tpv-exit-banner" role="status" aria-live="polite">
          <span>Session exited (code {{ exitCode() ?? 0 }})</span>
        </div>
      }
    </div>
  `,
  styles: `
    :host {
      display: flex;
      flex: 1;
      min-width: 0;
      min-height: 0;
      position: relative;
      background: var(--term-bg);
      color: var(--term-fg);
    }

    .tpv-shell {
      position: relative;
      display: flex;
      flex-direction: column;
      flex: 1;
      min-width: 0;
      min-height: 0;
      background: var(--term-bg);
      color: var(--term-fg);
      overflow: hidden;
    }

    .tpv-xterm-host {
      flex: 1;
      min-width: 0;
      min-height: 0;
      padding: 6px 8px;
      overflow: hidden;
      background: var(--term-bg);
    }

    .tpv-fallback-log {
      flex: 1;
      margin: 0;
      padding: 8px 10px;
      overflow: auto;
      font-family: var(--dc-term-font, var(--dc-font-mono));
      font-size: var(--dc-term-font-size, var(--dc-font-size-code));
      line-height: 1.45;
      white-space: pre-wrap;
      word-break: break-word;
      color: var(--term-fg);
      background: var(--term-bg);
    }

    .tpv-scroll-bottom-pill {
      position: absolute;
      right: 16px;
      bottom: 12px;
      z-index: 12;
      display: inline-flex;
      align-items: center;
      gap: 4px;
      min-block-size: 24px;
      padding: 2px 10px;
      border: 1px solid var(--dc-border);
      border-radius: 999px;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      font-weight: 600;
      box-shadow: var(--dc-shadow-sm);
      cursor: pointer;
    }

    .tpv-scroll-bottom-pill:hover {
      background: var(--dc-bg-hover);
    }

    .tpv-scroll-bottom-pill:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .tpv-exit-banner {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 4px 10px;
      border-top: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      flex-shrink: 0;
    }
  `,
})
export class TerminalPaneViewportComponent {
  private readonly destroyRef = inject(DestroyRef);
  private readonly hostEl = inject(ElementRef<HTMLElement>);
  private readonly lazyStylesheets = inject(LazyStylesheetLoader);
  private readonly xtermHost = viewChild<ElementRef<HTMLElement>>('xtermHost');

  readonly sessionId = input.required<string>();
  readonly cwd = input<string>('');
  readonly consoleFont = input<string>('var(--dc-font-mono)');
  readonly consoleFontSize = input<number>(13);
  readonly cursorStyle = input<'block' | 'bar' | 'underline'>('bar');
  readonly focused = input<boolean>(false);
  readonly exited = input<boolean>(false);
  readonly exitCode = input<number | undefined>(undefined);
  readonly ariaLabel = input<string>('Interactive terminal');
  readonly initialReplay = input<readonly string[]>([]);

  readonly dataInput = output<string>();
  readonly resized = output<TerminalViewportSize>();
  readonly fileLinkClicked = output<ShellFileLinkEvent>();
  readonly urlLinkClicked = output<string>();
  readonly paneFocused = output<void>();
  readonly clearRequested = output<void>();
  readonly searchResultsChanged = output<TerminalSearchStatus>();
  readonly copyNotice = output<string>();

  readonly fallbackMode = signal<boolean>(isJsdomEnvironment());
  readonly isAtBottom = signal<boolean>(true);
  private readonly fallbackLines = signal<readonly string[]>([]);
  readonly fallbackText = computed(() => this.fallbackLines().join(''));

  private terminal: Terminal | null = null;
  private fitAddon: FitAddon | null = null;
  private searchAddon: SearchAddon | null = null;
  private resizeObserver: ResizeObserver | null = null;
  private themeObserver: MutationObserver | null = null;
  private colorProbe: HTMLElement | null = null;
  private pendingWrites: string[] = [];
  private autoFollow = true;
  private lastCols = 0;
  private lastRows = 0;
  private lastSearchQuery = '';
  private fallbackAlternateScreen = false;
  private destroyed = false;

  constructor() {
    void this.lazyStylesheets.ensure('xterm').then(() => {
      if (!this.destroyed) {
        this.fitAndSyncSize();
      }
    });
    afterNextRender(() => {
      if (this.destroyed) {
        return;
      }
      const replay = this.initialReplay();
      if (replay.length > 0 && this.pendingWrites.length === 0) {
        this.pendingWrites.push(...replay);
      }
      this.mountTerminal();
    });

    effect(() => {
      const font = this.consoleFont();
      const size = this.consoleFontSize();
      const cursor = this.cursorStyle();
      if (!this.terminal) {
        return;
      }
      this.terminal.options.fontFamily = this.resolveFontFamily(font);
      this.terminal.options.fontSize = Math.max(9, Math.min(28, size));
      this.terminal.options.cursorStyle = cursor;
      this.fitAndSyncSize();
    });

    this.destroyRef.onDestroy(() => {
      this.destroyed = true;
      this.resizeObserver?.disconnect();
      this.resizeObserver = null;
      this.themeObserver?.disconnect();
      this.themeObserver = null;
      this.colorProbe?.remove();
      this.colorProbe = null;
      this.terminal?.dispose();
      this.terminal = null;
      this.fitAddon = null;
      this.searchAddon = null;
    });
  }

  writeRaw(raw: string): void {
    if (!raw || this.destroyed) {
      return;
    }
    this.updateFallbackAlternateScreen(raw);
    if (this.fallbackMode()) {
      this.appendFallbackText(raw);
      return;
    }
    if (!this.terminal) {
      this.pendingWrites.push(raw);
      return;
    }
    const shouldFollow = this.autoFollow;
    this.terminal.write(raw, () => {
      if (this.destroyed || !this.terminal) {
        return;
      }
      if (shouldFollow && this.autoFollow) {
        this.terminal.scrollToBottom();
        this.isAtBottom.set(true);
      } else {
        this.syncBottomFlag();
      }
    });
  }

  clear(): void {
    this.fallbackLines.set([]);
    if (this.terminal) {
      this.terminal.clear();
      this.autoFollow = true;
      this.isAtBottom.set(true);
    }
  }

  focus(): void {
    this.terminal?.focus();
  }

  scrollToBottom(): void {
    this.autoFollow = true;
    this.isAtBottom.set(true);
    this.terminal?.scrollToBottom();
  }

  getSelectionText(): string {
    return this.terminal?.getSelection() ?? '';
  }

  isAlternateBuffer(): boolean {
    if (this.terminal) {
      return this.terminal.buffer.active.type === 'alternate';
    }
    return this.fallbackAlternateScreen;
  }

  fitAndSyncSize(): void {
    if (!this.terminal || !this.fitAddon || this.fallbackMode()) {
      return;
    }
    const host = this.xtermHost()?.nativeElement;
    if (!host || host.clientWidth < 16 || host.clientHeight < 16) {
      return;
    }
    try {
      this.fitAddon.fit();
      const cols = Math.max(20, this.terminal.cols);
      const rows = Math.max(4, this.terminal.rows);
      if (cols !== this.lastCols || rows !== this.lastRows) {
        this.lastCols = cols;
        this.lastRows = rows;
        this.resized.emit({ cols, rows });
      }
    } catch {
      // Ignore layout fit errors while container is detached/hidden.
    }
  }

  findNext(query: string): boolean {
    const trimmed = query.trim();
    this.lastSearchQuery = trimmed;
    if (!trimmed) {
      this.clearSearch();
      return false;
    }
    if (!this.searchAddon) {
      return this.fallbackText().toLowerCase().includes(trimmed.toLowerCase());
    }
    return this.searchAddon.findNext(trimmed, this.buildSearchOptions());
  }

  findPrevious(query: string): boolean {
    const trimmed = query.trim();
    this.lastSearchQuery = trimmed;
    if (!trimmed) {
      this.clearSearch();
      return false;
    }
    if (!this.searchAddon) {
      return this.fallbackText().toLowerCase().includes(trimmed.toLowerCase());
    }
    return this.searchAddon.findPrevious(trimmed, this.buildSearchOptions());
  }

  clearSearch(): void {
    this.lastSearchQuery = '';
    this.searchAddon?.clearDecorations();
    this.searchResultsChanged.emit({ resultIndex: -1, resultCount: 0 });
  }

  onSurfacePointerDown(): void {
    this.paneFocused.emit();
    this.terminal?.focus();
  }

  private mountTerminal(): void {
    const container = this.xtermHost()?.nativeElement;
    if (!container) {
      return;
    }

    if (this.fallbackMode()) {
      for (const raw of this.pendingWrites) {
        this.appendFallbackText(raw);
      }
      this.pendingWrites = [];
      return;
    }

    try {
      const terminal = new Terminal({
        allowProposedApi: true,
        convertEol: false,
        cursorBlink: true,
        cursorStyle: this.cursorStyle(),
        fontFamily: this.resolveFontFamily(this.consoleFont()),
        fontSize: Math.max(9, Math.min(28, this.consoleFontSize())),
        lineHeight: 1.35,
        scrollback: 10000,
        smoothScrollDuration: 0,
        theme: this.readThemeFromCss(),
        overviewRuler: {
          width: 10,
        },
      });

      const fitAddon = new FitAddon();
      const searchAddon = new SearchAddon({ highlightLimit: 1000 });
      const webLinksAddon = new WebLinksAddon((_event, uri) => {
        this.urlLinkClicked.emit(uri);
      });

      terminal.loadAddon(fitAddon);
      terminal.loadAddon(searchAddon);
      terminal.loadAddon(webLinksAddon);
      terminal.open(container);
      // Keep macOS inline predictions out of the terminal's hidden input.
      terminal.textarea?.setAttribute('writingsuggestions', 'false');

      this.terminal = terminal;
      this.fitAddon = fitAddon;
      this.searchAddon = searchAddon;

      searchAddon.onDidChangeResults((ev) => {
        if (!this.lastSearchQuery) {
          this.searchResultsChanged.emit({ resultIndex: -1, resultCount: 0 });
          return;
        }
        this.searchResultsChanged.emit({
          resultIndex: ev.resultIndex,
          resultCount: ev.resultCount,
        });
      });

      terminal.registerLinkProvider(this.createFileLinkProvider(terminal));

      terminal.onData((data) => {
        if (this.exited()) {
          return;
        }
        this.autoFollow = true;
        this.isAtBottom.set(true);
        this.dataInput.emit(data);
      });

      terminal.onScroll(() => {
        this.syncBottomFlag();
      });

      const viewportEl = container.querySelector('.xterm-viewport');
      viewportEl?.addEventListener(
        'scroll',
        () => {
          this.syncBottomFlag();
        },
        { passive: true },
      );

      terminal.attachCustomKeyEventHandler((event) => this.handleCustomKeyEvent(terminal, event));

      if (typeof ResizeObserver !== 'undefined') {
        this.resizeObserver = new ResizeObserver(() => {
          this.fitAndSyncSize();
        });
        this.resizeObserver.observe(container);
      }

      if (typeof MutationObserver !== 'undefined' && typeof document !== 'undefined') {
        this.themeObserver = new MutationObserver(() => {
          this.applyLiveTheme();
        });
        this.themeObserver.observe(document.documentElement, {
          attributes: true,
          attributeFilter: ['data-dc-theme', 'data-ed-scheme', 'data-dc-look', 'style', 'class'],
        });
      }

      // Flush buffered chunks before initial fit
      const queued = this.pendingWrites;
      this.pendingWrites = [];
      for (const raw of queued) {
        this.writeRaw(raw);
      }

      requestAnimationFrame(() => {
        if (!this.destroyed) {
          this.fitAndSyncSize();
        }
      });
    } catch {
      this.fallbackMode.set(true);
      for (const raw of this.pendingWrites) {
        this.appendFallbackText(raw);
      }
      this.pendingWrites = [];
    }
  }

  private handleCustomKeyEvent(terminal: Terminal, event: KeyboardEvent): boolean {
    const decision = classifyTerminalShortcut(event, {
      isMac: isMacPlatform(),
      hasSelection: terminal.hasSelection(),
      isAlternateBuffer: terminal.buffer.active.type === 'alternate',
    });

    if (decision === 'pty') {
      return true;
    }

    if (decision === 'host') {
      return false;
    }

    if (event.type !== 'keydown') {
      return false;
    }

    if (decision === 'clear') {
      event.preventDefault();
      this.clear();
      this.clearRequested.emit();
      return false;
    }

    if (decision === 'copy') {
      event.preventDefault();
      const selected = terminal.getSelection();
      if (selected) {
        void this.copyToClipboard(selected);
        if (!isMacPlatform()) {
          terminal.clearSelection();
        }
      }
      return false;
    }

    if (decision === 'paste') {
      // On macOS Cmd+V, allow native browser paste event into xterm textarea;
      // on Win/Linux Ctrl+Shift+V, explicitly read clipboard and paste into xterm.
      if (isMacPlatform()) {
        return true;
      }
      event.preventDefault();
      void this.pasteFromClipboard(terminal);
      return false;
    }

    return true;
  }

  private async copyToClipboard(text: string): Promise<void> {
    if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
      return;
    }
    try {
      await navigator.clipboard.writeText(text);
      this.copyNotice.emit('Copied terminal selection');
    } catch {
      this.copyNotice.emit('Copy failed');
    }
  }

  private async pasteFromClipboard(terminal: Terminal): Promise<void> {
    if (typeof navigator === 'undefined' || !navigator.clipboard?.readText) {
      return;
    }
    try {
      const text = await navigator.clipboard.readText();
      if (text) {
        terminal.paste(text);
      }
    } catch {
      // Clipboard read denied by permissions policy.
    }
  }

  private createFileLinkProvider(terminal: Terminal): ILinkProvider {
    return {
      provideLinks: (bufferLineNumber: number, callback: (links: ILink[] | undefined) => void) => {
        const bufferLine = terminal.buffer.active.getLine(bufferLineNumber - 1);
        if (!bufferLine) {
          callback(undefined);
          return;
        }
        const lineText = bufferLine.translateToString(true);
        const fileLinks = detectTerminalLinks(lineText).filter((item) => item.kind === 'file');
        if (fileLinks.length === 0) {
          callback(undefined);
          return;
        }
        const resolved: ILink[] = fileLinks.map((item) => ({
          range: {
            start: { x: item.start + 1, y: bufferLineNumber },
            end: { x: item.end, y: bufferLineNumber },
          },
          text: item.text,
          activate: () => {
            this.fileLinkClicked.emit({
              target: item.target,
              line: item.line,
              column: item.column,
              cwd: this.cwd(),
            });
          },
        }));
        callback(resolved);
      },
    };
  }

  private syncBottomFlag(): void {
    if (!this.terminal) {
      return;
    }
    const active = this.terminal.buffer.active;
    const atBottom = active.viewportY >= active.baseY;
    this.autoFollow = atBottom;
    this.isAtBottom.set(atBottom);
  }

  private applyLiveTheme(): void {
    if (!this.terminal || this.destroyed) {
      return;
    }
    this.terminal.options.theme = this.readThemeFromCss();
  }

  private buildSearchOptions(): ISearchOptions {
    const matchHex =
      cssColorToHex(this.resolveCssColor('var(--ed-selection)')) ??
      cssColorToHex(this.resolveCssColor('var(--dc-bg-selected)'));
    const activeHex =
      cssColorToHex(this.resolveCssColor('var(--dc-accent)')) ??
      cssColorToHex(this.resolveCssColor('var(--dc-warning)'));
    const rulerHex = activeHex ?? matchHex;

    if (!matchHex || !activeHex || !rulerHex) {
      return { incremental: false };
    }
    return {
      incremental: false,
      decorations: {
        matchBackground: matchHex,
        matchOverviewRuler: rulerHex,
        activeMatchBackground: activeHex,
        activeMatchColorOverviewRuler: activeHex,
      },
    };
  }

  private readThemeFromCss(): ITheme {
    const bg = this.resolveCssColor('var(--term-bg)') ?? this.resolveCssColor('var(--ed-bg)');
    const fg = this.resolveCssColor('var(--term-fg)') ?? this.resolveCssColor('var(--ed-text)');
    const cursor =
      this.resolveCssColor('var(--term-cursor)') ?? this.resolveCssColor('var(--ed-caret)');
    const selectionBackground =
      this.resolveCssColor('var(--ed-selection)') ?? this.resolveCssColor('var(--dc-bg-selected)');
    const selectionInactiveBackground = this.resolveCssColor('var(--ed-selection-inactive)');

    return {
      background: bg,
      foreground: fg,
      cursor,
      cursorAccent: bg,
      selectionBackground,
      selectionInactiveBackground,
      black: this.resolveCssColor('var(--term-ansi-0)'),
      red: this.resolveCssColor('var(--term-ansi-1)'),
      green: this.resolveCssColor('var(--term-ansi-2)'),
      yellow: this.resolveCssColor('var(--term-ansi-3)'),
      blue: this.resolveCssColor('var(--term-ansi-4)'),
      magenta: this.resolveCssColor('var(--term-ansi-5)'),
      cyan: this.resolveCssColor('var(--term-ansi-6)'),
      white: this.resolveCssColor('var(--term-ansi-7)'),
      brightBlack: this.resolveCssColor('var(--term-ansi-8)'),
      brightRed: this.resolveCssColor('var(--term-ansi-9)'),
      brightGreen: this.resolveCssColor('var(--term-ansi-10)'),
      brightYellow: this.resolveCssColor('var(--term-ansi-11)'),
      brightBlue: this.resolveCssColor('var(--term-ansi-12)'),
      brightMagenta: this.resolveCssColor('var(--term-ansi-13)'),
      brightCyan: this.resolveCssColor('var(--term-ansi-14)'),
      brightWhite: this.resolveCssColor('var(--term-ansi-15)'),
    };
  }

  private resolveCssColor(cssExpr: string): string | undefined {
    if (typeof document === 'undefined' || typeof getComputedStyle === 'undefined') {
      return undefined;
    }
    if (!this.colorProbe) {
      const probe = document.createElement('span');
      probe.style.position = 'absolute';
      probe.style.visibility = 'hidden';
      probe.style.pointerEvents = 'none';
      probe.setAttribute('aria-hidden', 'true');
      this.hostEl.nativeElement.appendChild(probe);
      this.colorProbe = probe;
    }
    this.colorProbe.style.color = '';
    this.colorProbe.style.color = cssExpr;
    const computed = getComputedStyle(this.colorProbe).color?.trim();
    return computed && computed.length > 0 ? computed : undefined;
  }

  private resolveFontFamily(fontExpr: string): string {
    if (typeof getComputedStyle === 'undefined') {
      return 'monospace';
    }
    const trimmed = fontExpr.trim();
    if (!trimmed.startsWith('var(')) {
      return trimmed || 'monospace';
    }
    const varName = trimmed.slice(4, -1).split(',')[0]?.trim();
    if (!varName) {
      return 'monospace';
    }
    const resolved = getComputedStyle(document.documentElement).getPropertyValue(varName).trim();
    return resolved || 'monospace';
  }

  private updateFallbackAlternateScreen(raw: string): void {
    // Track standard VT100/xterm alternate screen enter/leave sequences for TUI shortcut routing.
    const enterIdx = Math.max(
      raw.lastIndexOf('\x1b[?1049h'),
      raw.lastIndexOf('\x1b[?1047h'),
      raw.lastIndexOf('\x1b[?47h'),
    );
    const leaveIdx = Math.max(
      raw.lastIndexOf('\x1b[?1049l'),
      raw.lastIndexOf('\x1b[?1047l'),
      raw.lastIndexOf('\x1b[?47l'),
    );
    if (enterIdx >= 0 || leaveIdx >= 0) {
      this.fallbackAlternateScreen = enterIdx > leaveIdx;
    }
  }

  private appendFallbackText(raw: string): void {
    this.updateFallbackAlternateScreen(raw);
    if (raw.includes('\x1b[2J')) {
      this.fallbackLines.set([]);
    }
    const cleaned = raw.replace(ANSI_STRIP_PATTERN, '').replace(/\r\n/g, '\n').replace(/\r/g, '\n');
    if (!cleaned) {
      return;
    }
    this.fallbackLines.update((prev) => {
      const next = [...prev, cleaned];
      return next.length > 400 ? next.slice(next.length - 400) : next;
    });
  }
}
