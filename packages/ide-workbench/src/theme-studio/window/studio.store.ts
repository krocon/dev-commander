import { Injectable, computed, inject, signal } from '@angular/core';
import {
  I18nService,
  SUPPORTED_UI_LOCALES,
  ThemeTokens,
  eventToStroke,
  formatColor,
  isThemeColorValue,
  parseColor,
  refsOf,
  resolveColor,
} from '@dev-commander/ui-kit';
import {
  EMPTY_HISTORY,
  History,
  ListFilter,
  applyStep,
  changedTokens,
  draftOf,
  follows,
  isDirty,
  pushStep,
  sameColor,
  stepBetween,
} from '../shared/studio-logic';
import { THEME_STUDIO_API } from '../theme-studio.api';
import {
  DraftState,
  HostMsg,
  PickItem,
  PickMode,
  RelayEvent,
  StudioMsg,
  StudioTheme,
} from '../theme-studio.models';

export interface StudioMessage {
  readonly kind: 'ok' | 'error' | 'info';
  readonly text: string;
}

const NO_DRAFT: DraftState = { name: '', tokens: {} };

/**
 * State of the live color editor's window: the draft lives here, with
 * its history; the main window only shows it. Every change goes there at once.
 */
@Injectable({ providedIn: 'root' })
export class StudioStore {
  private readonly api = inject(THEME_STUDIO_API);
  private readonly i18n = inject(I18nService);

  /** The theme the draft started from (after saving: the saved one). */
  readonly base = signal<StudioTheme | null>(null);
  /** Its colors at the start of the session ("before" in the editor). */
  readonly start = signal<StudioTheme | null>(null);
  readonly draft = signal<DraftState>(NO_DRAFT);
  private readonly history = signal<History>(EMPTY_HISTORY);
  /** The color in the editor. */
  readonly editing = signal<string | null>(null);
  /** Colors that change with it: found (the list stays as it was found) and chosen. */
  readonly together = signal<{
    readonly list: readonly string[];
    readonly chosen: readonly string[];
  } | null>(null);
  /** What the list shows (the contrast count in the tools sets it, too). */
  readonly filter = signal<ListFilter>('all');
  readonly picked = signal<readonly PickItem[]>([]);
  readonly pick = signal<{ readonly mode: PickMode; readonly countdownMs: number }>({
    mode: 'off',
    countdownMs: 0,
  });
  readonly message = signal<StudioMessage | null>(null);
  /** How the editor shows numbers. */
  readonly notation = signal<'hex' | 'rgb' | 'hsl'>('hex');
  /** The question about unsaved changes is on screen. */
  readonly confirming = signal(false);
  readonly platform = signal<string>('');
  readonly mac = computed(() => this.platform() === 'macos');
  readonly pickShortcut = signal<string | null>(null);
  /** Counts up when the search field should get the focus. */
  readonly searchRequest = signal(0);
  readonly problemsRequest = signal(0);

  readonly changed = computed(() => {
    const base = this.base();
    return base ? changedTokens(this.draft(), base) : [];
  });
  readonly dirty = computed(() => {
    const base = this.base();
    return base !== null && isDirty(this.draft(), base);
  });
  readonly canUndo = computed(() => this.history().past.length > 0);
  readonly canRedo = computed(() => this.history().future.length > 0);
  private readonly request = signal<{ readonly id: number; readonly draft: DraftState } | null>(
    null,
  );
  readonly saving = computed(() => this.request() !== null);
  /** A copy needs a name only (it may be a plain duplicate). */
  readonly canCopy = computed(
    () => this.base() !== null && !this.saving() && this.draft().name.trim() !== '',
  );
  /** The main button: a copy of a built-in theme, or the changes of an own one. */
  readonly canSave = computed(
    () => this.canCopy() && (this.base()?.builtIn === true || this.dirty()),
  );

  /** The draft before a drag that has not ended yet. */
  private dragged: { readonly token: string; readonly before: ThemeTokens } | null = null;
  private requests = 0;
  private closeAfterSave = false;
  private closed = false;
  /** Takes over a value that is typed but not entered yet (set by the text field). */
  pending: (() => void) | null = null;
  private takenNames: readonly string[] = [];

  async connect(): Promise<void> {
    await this.api.subscribe((e) => this.onEvent(e));
  }

  /** The contrast count in the tools: the list shows only those, and comes into view. */
  showProblems(): void {
    this.filter.set('contrast');
    this.problemsRequest.update((n) => n + 1);
  }

  // ---- editing ----

  /**
   * `live` while a slider moves, `commit` for the end of it. `false`: not a color. The
   * colors chosen in `together` change along, `alone` leaves them out.
   */
  setColor(token: string, value: string, step: 'live' | 'commit', alone = false): boolean {
    const tokens = Object.fromEntries(
      (alone ? [token] : this.written(token)).map((name) => [name, value]),
    );
    if (!isThemeColorValue(value)) {
      return false;
    }
    if (this.dragged && this.dragged.token !== token) {
      this.finishDrag();
    }
    const unlinks =
      refsOf(value).length === 0 &&
      Object.keys(tokens).some((name) => refsOf(this.draft().tokens[name] ?? '').length > 0);
    const sameDrag = this.dragged !== null;
    this.dragged ??= { token, before: this.draft().tokens };
    this.draft.update((d) => ({ ...d, tokens: { ...d.tokens, ...tokens } }));
    if (step === 'commit') {
      this.finishDrag();
    }
    if (unlinks) {
      this.message.set({ kind: 'info', text: this.i18n.t('themeStudio.unlinked') });
    } else if (!sameDrag) {
      this.message.set(null); // a hint stays until the drag is over
    }
    void this.post({ type: 'patch', tokens, dirty: this.dirty() });
    this.settle();
    return true;
  }

  private finishDrag(): void {
    const before = this.dragged?.before;
    this.dragged = null;
    const step = before && stepBetween(before, this.draft().tokens);
    if (step) {
      this.history.update((h) => pushStep(h, step));
    }
  }

  /** One undoable change of all colors. */
  private change(next: ThemeTokens): void {
    this.finishDrag();
    const step = stepBetween(this.draft().tokens, next);
    this.draft.update((d) => ({ ...d, tokens: next }));
    if (step) {
      this.history.update((h) => pushStep(h, step));
    }
    this.message.set(null);
    this.sendDraft();
  }

  setName(name: string): void {
    const plain = name.replace(/\p{Cc}/gu, ''); // a tab from a table is no part of a name
    this.draft.update((d) => ({ ...d, name: plain }));
    this.message.set(null);
    this.sendDraft();
  }

  resetToken(token: string): void {
    this.takeBack(token, this.base());
  }

  /** The color from the start of the session, with its link if it had one. */
  restoreStart(token: string): void {
    this.takeBack(token, this.start());
  }

  private takeBack(token: string, theme: StudioTheme | null): void {
    const tokens = { ...this.draft().tokens };
    for (const name of this.members(token)) {
      const value = theme?.tokens[name];
      if (value !== undefined) {
        tokens[name] = value;
      }
    }
    this.change(tokens);
  }

  // ---- several colors at once ----

  /** All that looked like the color in the editor; the chosen ones change with it. */
  findSame(): void {
    const token = this.editing();
    const list = token === null ? [] : sameColor(token, this.draft().tokens);
    this.together.set(list.length > 0 ? { list, chosen: list } : null);
  }

  endTogether(): void {
    this.together.set(null);
  }

  choose(token: string, on: boolean): void {
    this.together.update(
      (t) => t && { ...t, chosen: t.list.filter((n) => (n === token ? on : t.chosen.includes(n))) },
    );
  }

  chooseAll(on: boolean): void {
    this.together.update((t) => t && { ...t, chosen: on ? t.list : [] });
  }

  /** The color and what is chosen to change with it. */
  members(token: string): readonly string[] {
    return token === this.editing() ? [token, ...(this.together()?.chosen ?? [])] : [token];
  }

  /** Those that get the value: who follows another one of them has it by its link. */
  private written(token: string): readonly string[] {
    const members = this.members(token);
    const group = new Set(members);
    const own = members.filter((name) => !follows(name, group, this.draft().tokens));
    return own.length > 0 ? own : [token];
  }

  resetAll(): void {
    const base = this.base();
    if (base) {
      this.change(base.tokens);
    }
  }

  undo(): void {
    this.travel('undo');
  }

  redo(): void {
    this.travel('redo');
  }

  private travel(dir: 'undo' | 'redo'): void {
    this.finishDrag();
    const { past, future } = this.history();
    const step = dir === 'undo' ? past.at(-1) : future[0];
    if (!step) {
      return;
    }
    this.history.set(
      dir === 'undo'
        ? { past: past.slice(0, -1), future: [step, ...future] }
        : { past: [...past, step], future: future.slice(1) },
    );
    this.draft.update((d) => ({ ...d, tokens: applyStep(d.tokens, step, dir) }));
    this.message.set(null);
    this.sendDraft();
  }

  // ---- pointer ----

  edit(token: string | null): void {
    this.takePending(); // it belongs to the color before
    this.finishDrag();
    if (token !== this.editing()) {
      this.together.set(null);
    }
    this.editing.set(token);
    void this.post({ type: 'editing', token });
  }

  startPick(mode: 'token' | 'color', delayMs = 0): void {
    this.message.set(null);
    void this.post({ type: 'pick', mode, delayMs });
    this.focusMain();
  }

  stopPick(): void {
    void this.post({ type: 'pick', mode: 'off', delayMs: 0 });
  }

  togglePick(): void {
    if (this.pick().mode === 'off') {
      this.startPick('token');
    } else {
      this.stopPick();
    }
  }

  /** The system's eyedropper is open. */
  readonly sampling = signal(false);

  /** The system has an eyedropper for the whole screen (Linux has none for us). */
  readonly screenPicker = computed(() => this.mac() || webEyeDropper() !== null);

  /** Eyedropper in the main window: the value of a spot for the color in the editor. */
  toggleEyedropper(): void {
    if (this.pick().mode === 'color') {
      this.stopPick();
    } else if (this.editing() !== null) {
      this.startPick('color');
    }
  }

  async pickFromScreen(): Promise<void> {
    const token = this.editing();
    if (token === null || this.sampling()) {
      return;
    }
    if (this.pick().mode !== 'off') {
      this.stopPick();
    }
    this.sampling.set(true);
    try {
      const EyeDropper = webEyeDropper();
      const value =
        this.mac() || !EyeDropper
          ? await this.api.pickScreenColor()
          : (await new EyeDropper().open()).sRGBHex;
      const before = resolveColor(token, this.draft().tokens)?.a ?? 1;
      // the screen knows no opacity: a dimmed background stays one
      this.take(token, value, before > 0 ? before : 1);
    } catch (err) {
      if (!(err instanceof DOMException && err.name === 'AbortError')) {
        this.message.set({ kind: 'error', text: this.i18n.formatBackendError(err) });
      }
    } finally {
      this.sampling.set(false);
    }
  }

  /** A picked value, written like the editor writes it; one step. */
  private take(token: string | null, value: string | null, alpha?: number): void {
    const color = value === null ? null : parseColor(value);
    if (token !== null && color) {
      this.setColor(token, formatColor({ ...color, a: alpha ?? color.a }), 'commit');
    }
  }

  /** Lets a color blink in the main window. */
  flash(token: string): void {
    void this.post({ type: 'flash', token });
  }

  focusMain(): void {
    this.api.focusMain().catch(() => undefined); // no focus is no harm
  }

  // ---- saving and closing ----

  /** The value in a text field counts, also when it was not entered yet. */
  takePending(): void {
    const take = this.pending;
    this.pending = null;
    take?.();
  }

  save(asCopy: boolean): void {
    this.takePending();
    if (asCopy ? !this.canCopy() : !this.canSave()) {
      return;
    }
    this.finishDrag();
    const id = ++this.requests;
    const draft = this.draft();
    this.request.set({ id, draft });
    void this.post({ type: 'save', requestId: id, name: draft.name.trim(), asCopy }).then((ok) => {
      if (!ok && this.request()?.id === id) {
        this.request.set(null);
        this.closeAfterSave = false;
      }
    });
  }

  saveAndClose(): void {
    this.takePending();
    if (!this.dirty()) {
      this.finish();
      return;
    }
    this.closeAfterSave = true;
    this.save(false);
    if (!this.saving()) {
      this.closeAfterSave = false;
      this.message.set({ kind: 'error', text: this.i18n.t('themeStudio.nameMissing') });
    }
  }

  requestClose(): void {
    this.takePending();
    if (this.dirty()) {
      this.confirming.set(true);
    } else {
      this.finish();
    }
  }

  /** Undone or saved while the question is open: there is nothing left to ask. */
  private settle(): void {
    if (this.confirming() && !this.dirty()) {
      this.keepEditing();
    }
  }

  keepEditing(): void {
    this.confirming.set(false);
    void this.post({ type: 'keepOpen' });
  }

  discard(): void {
    this.finish();
  }

  private finish(): void {
    this.closed = true;
    void this.api
      .send({ type: 'end' })
      .catch(() => undefined)
      .then(() => this.api.close())
      .catch(() => undefined);
  }

  // ---- keys ----

  /** Handles a key of the window; `true` = it was one of ours. */
  handleKey(e: KeyboardEvent): boolean {
    const key = eventToStroke(e);
    if (!key) {
      return false;
    }
    if (key === this.pickShortcut()) {
      if (!e.repeat) {
        this.togglePick();
      }
      return true;
    }
    // Cmd on macOS, Ctrl elsewhere
    switch (key.replace(this.mac() ? 'Cmd' : 'Ctrl', 'Mod')) {
      case 'Escape':
        if (this.pick().mode !== 'off') {
          this.stopPick();
          return true;
        }
        if (this.confirming()) {
          this.keepEditing();
          return true;
        }
        return false;
      case 'Mod+Z':
      case 'Shift+Mod+Z':
      case 'Mod+Shift+Z':
        if (isTextField(e.target) && (this.pending || !isColorField(e.target))) {
          // the field undoes its text; an entered color is a step of ours
          return this.mac() && undoText(e);
        }
        this.travel(e.shiftKey ? 'redo' : 'undo');
        return true;
      case 'Mod+S':
        this.save(false);
        return true;
      case 'Mod+F':
        this.searchRequest.update((n) => n + 1);
        return true;
      case 'Mod+W':
        this.requestClose();
        return true;
      case 'F5':
      case 'Mod+F5':
      case 'Shift+F5':
      case 'Mod+R':
      case 'Shift+Mod+R':
      case 'Mod+Shift+R':
        return true; // WebView2 would load the page again, without its history
      default:
        return false;
    }
  }

  // ---- relay ----

  private onEvent(event: RelayEvent): void {
    if (this.closed) {
      return;
    }
    if (event.type === 'host') {
      this.onMessage(event.msg);
    } else if (event.type === 'closeRequested') {
      void this.post({ type: 'asked' });
      this.requestClose();
    }
  }

  private onMessage(msg: HostMsg): void {
    switch (msg.type) {
      case 'init':
        this.onInit(msg);
        break;
      case 'saved':
        this.onSaved(msg.requestId, msg.id, msg.name);
        break;
      case 'saveFailed':
        this.request.set(null);
        this.closeAfterSave = false;
        this.message.set({
          kind: 'error',
          text: this.i18n.t('themeStudio.saveFailed', { message: msg.message }),
        });
        break;
      case 'language':
        this.speak(msg.language);
        break;
      case 'pickState':
        this.pick.set({ mode: msg.mode, countdownMs: msg.countdownMs });
        break;
      case 'picked':
        this.onPicked(msg);
        break;
    }
  }

  private onPicked(msg: Extract<HostMsg, { type: 'picked' }>): void {
    if (msg.purpose === 'color') {
      this.take(this.editing(), msg.items[msg.selected]?.value ?? null);
      return;
    }
    this.picked.set(msg.items);
    const token = msg.items[msg.selected]?.token;
    if (token) {
      this.edit(token);
    }
  }

  /**
   * The same theme again (a window was reloaded, or it was just saved) keeps the changes;
   * a page that knows nothing yet takes the unsaved ones the main window still has.
   */
  private onInit(msg: Extract<HostMsg, { type: 'init' }>): void {
    this.speak(msg.language);
    // what the old page of the main window did is over: the pointer (it says so if not) and
    // a save without an answer
    this.pick.set({ mode: 'off', countdownMs: 0 });
    this.request.set(null);
    this.closeAfterSave = false;
    this.platform.set(msg.platform);
    this.pickShortcut.set(msg.pickShortcut);
    this.takenNames = msg.takenNames;
    const known = this.base()?.id === msg.theme.id;
    const keep = known && this.dirty();
    this.base.set(msg.theme);
    if (!keep) {
      this.draft.set((!known && msg.draft) || draftOf(msg.theme, this.takenNames));
    }
    if (!known) {
      this.start.set(msg.theme);
      this.history.set(EMPTY_HISTORY);
      this.dragged = null;
      this.together.set(null);
      this.picked.set([]);
      this.message.set(null);
    }
    this.sendDraft();
  }

  private onSaved(requestId: number, id: string, name: string): void {
    const request = this.request();
    const base = this.base();
    if (!base || request?.id !== requestId) {
      return;
    }
    this.request.set(null);
    this.base.set({
      id,
      name,
      builtIn: false,
      dark: base.dark,
      tokens: request.draft.tokens,
    });
    if (this.draft().name === request.draft.name) {
      this.draft.update((d) => ({ ...d, name }));
    }
    this.message.set({ kind: 'ok', text: this.i18n.t('themeStudio.saved', { name }) });
    if (this.closeAfterSave && !this.dirty()) {
      this.finish();
      return;
    }
    if (this.closeAfterSave) {
      // something was changed while it was written: the question stays
      this.closeAfterSave = false;
      this.message.set(null);
    }
    this.settle();
  }

  private speak(language: string): void {
    const locale = SUPPORTED_UI_LOCALES.find((known) => known === language);
    if (locale) {
      // only shown here: the main window keeps the choice
      void this.i18n.previewLocale(locale).catch(() => undefined);
    }
  }

  private sendDraft(): void {
    const { name, tokens } = this.draft();
    void this.post({ type: 'draft', name, tokens, dirty: this.dirty() });
    this.settle();
  }

  /** `false`: it did not get through (and the message says why). */
  private post(msg: StudioMsg): Promise<boolean> {
    return this.api.send(msg).then(
      () => true,
      (err) => {
        this.message.set({ kind: 'error', text: this.i18n.formatBackendError(err) });
        return false;
      },
    );
  }
}

interface WebEyeDropper {
  open(): Promise<{ readonly sRGBHex: string }>;
}

/** Chromium has one (WebView2 on Windows), WebKit has not. */
function webEyeDropper(): (new () => WebEyeDropper) | null {
  return (window as { EyeDropper?: new () => WebEyeDropper }).EyeDropper ?? null;
}

function isColorField(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest('dc-color-fields') !== null;
}

function isTextField(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLInputElement &&
    !['checkbox', 'radio', 'range', 'button', 'color'].includes(target.type)
  );
}

/**
 * On macOS the keys of the Edit menu do it, and its "Undo" is an action of the main window:
 * nothing would happen here.
 */
function undoText(e: KeyboardEvent): boolean {
  document.execCommand(e.shiftKey ? 'redo' : 'undo');
  return true;
}
