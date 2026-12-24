import {
  ApplicationRef,
  ComponentRef,
  DOCUMENT,
  EnvironmentInjector,
  Injectable,
  computed,
  createComponent,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import {
  ActionCatalogService,
  I18nService,
  KeyboardDispatcherService,
  Rgba,
  THEME_TOKENS,
  ThemeService,
  ThemeTokens,
  ToastService,
  UserThemesService,
  isThemeColorValue,
  readStylesheetTokens,
  resolveColor,
  tokensOfLayer,
} from '@dev-commander/ui-kit';
import { SettingsStoreService } from '../../settings/settings-store.service';
import { withUserTheme } from '../../settings/settings-user-theme.helper';
import { THEME_STUDIO_API } from '../theme-studio.api';
import {
  DraftState,
  HostMsg,
  MAX_SAVE_MESSAGE,
  MAX_SHORTCUT_LENGTH,
  MAX_TAKEN_NAMES,
  PickMode,
  RelayEvent,
  StudioMsg,
  StudioTheme,
} from '../theme-studio.models';
import { changedTokens } from '../shared/studio-logic';
import { PickOverlayComponent } from './pick/pick-overlay.component';
import { swallowClicks } from './pick/swallow-clicks';
import { STUDIO_FRAME } from './studio-frame';

const PICK_ACTION = 'view.themeStudioPick';
const PICK_OFF = { mode: 'off', countdownMs: 0 } as const;
const FLASHES = 3;
const FLASH_MS = 150;

/** The theme a session works on, and the built-in themes under it. */
interface Base {
  readonly theme: StudioTheme;
  readonly baseThemeId: string;
  readonly baseSchemeId: string;
}

/** A color that stands out from `current`. */
export function flashColor(current: Rgba | null): string {
  const pink = { r: 255, g: 0, b: 212 };
  const far =
    !current ||
    Math.abs(current.r - pink.r) + Math.abs(current.g - pink.g) + Math.abs(current.b - pink.b) >
      150;
  return far ? '#ff00d4' : '#00e5ff';
}

/** `macos`, `windows`, or `linux`, as the messages name it. */
export function platformOf(navigator: Navigator | undefined): string {
  const text = `${navigator?.platform ?? ''} ${navigator?.userAgent ?? ''}`;
  return /mac/i.test(text) ? 'macos' : /win/i.test(text) ? 'windows' : 'linux';
}

/**
 * The main window's end of the live color editor: sends the active theme, shows the draft of the
 * studio live, and saves it. The draft itself lives in the studio window. Loaded on demand.
 */
@Injectable()
export class ThemeStudioHost {
  private readonly api = inject(THEME_STUDIO_API);
  private readonly theme = inject(ThemeService);
  private readonly userThemes = inject(UserThemesService);
  private readonly settings = inject(SettingsStoreService);
  private readonly actions = inject(ActionCatalogService);
  private readonly keyboard = inject(KeyboardDispatcherService);
  private readonly toasts = inject(ToastService);
  private readonly i18n = inject(I18nService);
  private readonly frame = inject(STUDIO_FRAME);
  private readonly app = inject(ApplicationRef);
  private readonly injector = inject(EnvironmentInjector);
  private readonly doc = inject(DOCUMENT);

  /** A session runs (from opening the window until it is gone). */
  readonly active = signal(false);
  /** The studio has unsaved colors. */
  readonly dirty = signal(false);

  readonly pick = signal<{ readonly mode: PickMode; readonly countdownMs: number }>(PICK_OFF);
  /** The pointer over the app while it is on. */
  overlay: ComponentRef<PickOverlayComponent> | null = null;
  private countdown: ReturnType<typeof setInterval> | undefined;
  private pickWhenReady = false;
  private stopSwallowing: (() => void) | null = null;
  private editing: string | null = null;
  private flashing: ReturnType<typeof setInterval> | undefined;

  /** What the session works on, `null` until it was sent. */
  private base: Base | null = null;
  private draft: DraftState | null = null;
  private saving = false;
  /** Counts the sessions: what comes back from a save of an older one is ignored. */
  private session = 0;
  private subscribed = false;
  private framePending = false;
  private shown = 0;
  private toldLanguage = '';

  /** Everything the colors of the app depend on, apart from the preview. */
  private readonly source = computed(() => {
    const { colorSchemeOverrides, versionControl } = this.settings.committed();
    const [ide, scheme] = [this.theme.activeIdeTheme(), this.theme.activeEditorScheme()];
    return JSON.stringify([
      [ide.id, ide.name, ide.user?.tokens],
      [scheme.id, scheme.user?.tokens],
      Object.entries(colorSchemeOverrides.tokenOverrides).map(([id, s]) => [id, s.foreground]),
      versionControl.enableFileStatusColors && versionControl.fileStatusColors,
    ]);
  });
  /** `source` when the theme was sent the last time. */
  private sentSource = '';

  constructor() {
    // another theme was chosen, or other colors in the settings
    effect(() => {
      const source = this.source();
      if (this.base && !this.saving && source !== this.sentSource) {
        this.sentSource = source;
        untracked(() => this.themeChanged());
      }
    });
    effect(() => {
      const language = this.i18n.activeLocale();
      if (this.base && language !== this.toldLanguage) {
        this.toldLanguage = language;
        this.post({ type: 'language', language });
      }
    });
  }

  /** Opens the studio window, or brings it to the front. */
  async open(): Promise<void> {
    if (!this.active()) {
      this.begin();
    }
    try {
      if (!this.subscribed) {
        const peerPresent = await this.api.subscribe((e) => this.onEvent(e));
        this.subscribed = true;
        if (peerPresent) {
          this.sendInit();
        }
      }
      await this.api.open(this.i18n.t('themeStudio.title'));
    } catch (err) {
      if (!this.base) {
        this.end();
      }
      this.toasts.show(this.i18n.t('themeStudio.failed'), {
        detail: this.i18n.formatBackendError(err),
        severity: 'error',
      });
    }
  }

  /** Switches the pointer; opens the studio for it if need be. */
  async togglePick(): Promise<void> {
    if (!this.active()) {
      this.pickWhenReady = true;
      await this.open();
      this.pickWhenReady &&= this.active();
    } else {
      this.setPick(this.pick().mode === 'off' ? 'token' : 'off', 0);
    }
  }

  private begin(): void {
    this.session++;
    this.active.set(true);
  }

  private end(): void {
    this.session++;
    this.pickWhenReady = false;
    this.editing = null;
    this.stopFlash();
    this.removeOverlay();
    this.stopSwallowing?.();
    this.stopSwallowing = null;
    this.active.set(false);
    this.dirty.set(false);
    this.base = null;
    this.draft = null;
    this.theme.preview(null);
  }

  private onEvent(event: RelayEvent): void {
    switch (event.type) {
      case 'peerReady':
        if (!this.active()) {
          this.begin();
        }
        this.sendInit();
        break;
      case 'peerClosed':
        this.end();
        break;
      case 'studio':
        if (this.active()) {
          this.onMessage(event.msg);
        }
        break;
    }
  }

  private onMessage(msg: StudioMsg): void {
    switch (msg.type) {
      case 'draft':
        this.draft = { name: msg.name, tokens: msg.tokens };
        this.changed(msg.dirty);
        if (this.pickWhenReady) {
          this.pickWhenReady = false;
          this.setPick('token', 0);
        }
        break;
      case 'patch':
        if (this.draft) {
          this.draft = { ...this.draft, tokens: { ...this.draft.tokens, ...msg.tokens } };
          this.changed(msg.dirty);
        }
        break;
      case 'pick':
        this.setPick(msg.mode, msg.delayMs);
        break;
      case 'editing':
        this.editing = msg.token;
        this.overlay?.setInput('editing', msg.token);
        break;
      case 'flash':
        this.flash(msg.token);
        break;
      case 'save':
        void this.save(msg.requestId, msg.name, msg.asCopy);
        break;
      case 'end':
        this.end();
        break;
    }
  }

  /** Shows the newest state with the next frame, however many changes come until then. */
  private changed(dirty: boolean): void {
    this.stopFlash();
    this.dirty.set(dirty);
    if (this.framePending) {
      return;
    }
    this.framePending = true;
    this.frame(() => {
      this.framePending = false;
      this.show();
    });
  }

  private show(): void {
    this.look(this.dirty() && this.draft ? this.draft.tokens : null);
  }

  private look(tokens: ThemeTokens | null): void {
    const base = this.base;
    this.theme.preview(
      base && tokens
        ? { baseThemeId: base.baseThemeId, baseSchemeId: base.baseSchemeId, tokens }
        : null,
    );
    this.overlay?.setInput('shown', ++this.shown);
  }

  // ---- the theme ----

  /** Changed colors stay as they are; without any, the studio goes on with the new theme. */
  private themeChanged(): void {
    if (this.dirty()) {
      this.toasts.show(this.i18n.t('themeStudio.otherTheme'), {
        detail: this.i18n.t('themeStudio.otherThemeDetail'),
        severity: 'info',
      });
      return;
    }
    // when this change detection is over, the page has the colors of the new theme
    queueMicrotask(() => {
      if (this.base) {
        this.sendInit();
      }
    });
  }

  /** The colors the app shows now, without preview and accessibility settings. */
  private readBase(): Base {
    this.app.tick(); // a theme that was just chosen may not be on the page yet
    const ide = this.theme.activeIdeTheme();
    const scheme = this.theme.activeEditorScheme();
    const tokens: Record<string, string> = {
      ...readStylesheetTokens(this.doc),
      ...tokensOfLayer(ide.user?.tokens ?? {}, 'ide'),
      ...tokensOfLayer(scheme.user?.tokens ?? {}, 'scheme'),
    };
    // the colors of the settings (Color Scheme, Version Control) lie over the theme
    const { style } = this.doc.documentElement;
    for (const { name } of THEME_TOKENS) {
      const value = style.getPropertyValue(name).trim();
      if (value && isThemeColorValue(value)) {
        tokens[name] = value;
      }
    }
    return {
      baseThemeId: ide.user?.baseThemeId ?? ide.id,
      baseSchemeId: scheme.user?.baseSchemeId ?? scheme.id,
      theme: {
        id: ide.id,
        name: ide.name,
        dark: ide.mode === 'dark',
        // two themes mixed: neither of them is replaced
        builtIn: !ide.user || ide.id !== scheme.id,
        tokens,
      },
    };
  }

  private sendInit(): void {
    const kept = this.dirty() ? this.draft : null;
    if (!this.base || !kept) {
      this.base = this.readBase();
      this.sentSource = untracked(this.source);
    }
    this.toldLanguage = untracked(this.i18n.activeLocale);
    this.post({
      type: 'init',
      theme: this.base.theme,
      // its page was loaded again: what is not saved is only here
      draft: kept,
      takenNames: this.theme
        .themes()
        .map((theme) => theme.name)
        .slice(0, MAX_TAKEN_NAMES),
      language: this.toldLanguage,
      platform: platformOf(this.doc.defaultView?.navigator),
      pickShortcut: this.pickShortcut(),
    });
    // a studio that was reloaded does not know that the pointer is on
    const { mode, countdownMs } = this.pick();
    if (mode !== 'off') {
      this.post({ type: 'pickState', mode, countdownMs });
    }
  }

  private async save(requestId: number, name: string, asCopy: boolean): Promise<void> {
    const { base, draft, session } = this;
    if (!base || !draft) {
      this.post({ type: 'saveFailed', requestId, message: this.i18n.t('themeStudio.connecting') });
      return;
    }
    const { id, builtIn } = base.theme;
    const known = this.userThemes.themes().some((theme) => theme.id === id);
    this.saving = true;
    try {
      const saved = await this.userThemes.save({
        id: !builtIn && !asCopy && known ? id : null,
        name,
        baseThemeId: base.baseThemeId,
        baseSchemeId: base.baseSchemeId,
        tokens: draft.tokens,
      });
      const changed = new Set(changedTokens({ name, tokens: draft.tokens }, base.theme));
      this.settings.commitNow((doc) => withUserTheme(doc, saved, changed));
      if (session !== this.session) {
        return;
      }
      this.dirty.set(false);
      this.show();
      this.post({ type: 'saved', requestId, id: saved.id, name: saved.name });
      this.sendInit();
    } catch (err) {
      if (session === this.session) {
        const message = [...this.i18n.formatBackendError(err)].slice(0, MAX_SAVE_MESSAGE).join('');
        this.post({ type: 'saveFailed', requestId, message });
      }
    } finally {
      this.saving = false;
    }
  }

  // ---- pointer ----

  private setPick(mode: PickMode, delayMs: number): void {
    this.removeOverlay();
    if (mode === 'off') {
      this.tellPick(mode, 0);
      return;
    }
    const ref = createComponent(PickOverlayComponent, { environmentInjector: this.injector });
    this.overlay = ref;
    let seconds = Math.ceil(delayMs / 1000);
    ref.setInput('mode', mode);
    ref.setInput('seconds', seconds);
    ref.setInput('editing', this.editing);
    ref.setInput('shortcut', this.pickShortcut());
    ref.setInput('alt', platformOf(this.doc.defaultView?.navigator) === 'macos' ? 'Option' : 'Alt');
    ref.instance.picked.subscribe((p) => {
      this.post({ type: 'picked', purpose: mode, ...p });
      if (mode === 'color') {
        this.setPick('off', 0); // the eyedropper takes one color
        this.stopSwallowing?.();
        this.stopSwallowing = swallowClicks(this.doc.defaultView!, () => this.focusStudio());
        this.focusStudio();
      }
    });
    ref.instance.stopped.subscribe(() => {
      this.setPick('off', 0);
      if (mode === 'color') {
        this.focusStudio();
      }
    });
    this.doc.body.append(ref.location.nativeElement);
    this.app.attachView(ref.hostView);
    // pointing works in the main window; so does opening a menu during the countdown
    this.api.focusMain().catch(() => undefined);
    this.tellPick(mode, seconds * 1000);
    if (seconds > 0) {
      this.countdown = setInterval(() => {
        seconds--;
        ref.setInput('seconds', seconds);
        this.tellPick(mode, seconds * 1000);
        if (seconds === 0) {
          clearInterval(this.countdown);
        }
      }, 1000);
    }
  }

  /** The eyedropper came from the studio: the next key belongs there, not to the files. */
  private focusStudio(): void {
    if (this.active()) {
      this.api.open(this.i18n.t('themeStudio.title')).catch(() => undefined);
    }
  }

  private removeOverlay(): void {
    clearInterval(this.countdown);
    this.overlay?.destroy();
    this.overlay = null;
    this.pick.set(PICK_OFF);
    this.actions.onlyAction.set(null);
  }

  private tellPick(mode: PickMode, countdownMs: number): void {
    this.pick.set({ mode, countdownMs });
    // the menu bar must not start anything while one points at the app
    this.actions.onlyAction.set(mode !== 'off' && countdownMs === 0 ? PICK_ACTION : null);
    this.post({ type: 'pickState', mode, countdownMs });
  }

  /** The pointer's shortcut for the studio, which has no keymap; chords stay here. */
  private pickShortcut(): string | null {
    const shortcut = this.keyboard.getShortcutForAction(PICK_ACTION);
    return shortcut && !shortcut.includes(' ') && shortcut.length <= MAX_SHORTCUT_LENGTH
      ? shortcut
      : null;
  }

  /** "Show in window": the color blinks three times, in the preview, never in the draft. */
  private flash(token: string): void {
    this.stopFlash();
    const now = this.draft?.tokens ?? this.base?.theme.tokens;
    if (!now) {
      return;
    }
    const on = { ...now, [token]: flashColor(resolveColor(token, now)) };
    let phase = 0;
    this.look(on);
    this.flashing = setInterval(() => {
      phase++;
      if (phase % 2 === 0) {
        this.look(on);
      } else {
        this.show();
      }
      if (phase === 2 * FLASHES - 1) {
        this.stopFlash();
      }
    }, FLASH_MS);
  }

  private stopFlash(): void {
    if (this.flashing !== undefined) {
      clearInterval(this.flashing);
      this.flashing = undefined;
      this.show();
    }
  }

  private post(msg: HostMsg): void {
    this.api
      .hostSend(msg)
      .catch((err) => this.toasts.show(this.i18n.formatBackendError(err), { severity: 'error' }));
  }
}
