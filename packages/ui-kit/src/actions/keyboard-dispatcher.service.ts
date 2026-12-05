import {
  DOCUMENT,
  DestroyRef,
  Injectable,
  InjectionToken,
  computed,
  effect,
  inject,
  signal,
} from '@angular/core';
import { ActionCatalogService, ActionContext, KeymapProfileId } from './action-catalog.service';

const KEYMAP_STORAGE_KEY = 'dev-commander.keymap.v1';

export interface KeymapConfig {
  readonly activeProfile: KeymapProfileId;
  readonly overrides: Readonly<Record<string, string>>;
}

export interface KeymapConflict {
  readonly shortcut: string;
  readonly kind: 'actionCollision' | 'systemShortcut';
  readonly actionIds: readonly string[];
  readonly message: string;
}

export interface KeymapPersistenceAdapter {
  load(): Promise<KeymapConfig | null>;
  save(config: KeymapConfig): Promise<void>;
}

export const KEYMAP_PERSISTENCE = new InjectionToken<KeymapPersistenceAdapter>(
  'DC_KEYMAP_PERSISTENCE',
);

const MACOS_SYSTEM_SHORTCUTS: Readonly<Record<string, string>> = {
  'Cmd+Space': 'macOS Spotlight Search',
  'Cmd+Tab': 'macOS Application Switcher',
  'Cmd+Q': 'macOS Quit Application',
  'Cmd+H': 'macOS Hide Window',
  'Cmd+M': 'macOS Minimize Window',
  'Ctrl+ArrowUp': 'macOS Mission Control',
  'Ctrl+ArrowDown': 'macOS Application Windows',
  'Ctrl+ArrowLeft': 'macOS Switch Desktop Left',
  'Ctrl+ArrowRight': 'macOS Switch Desktop Right',
};

export function normalizeChord(raw: string): string {
  return raw
    .trim()
    .replace(/\s*\+\s*/g, '+')
    .split(/\s+/)
    .map(normalizeStroke)
    .filter((s) => s.length > 0)
    .join(' ');
}

function normalizeStroke(stroke: string): string {
  const trimmed = stroke.trim();
  if (!trimmed) {
    return '';
  }
  if (trimmed.toLowerCase() === 'double-shift') {
    return 'Double-Shift';
  }
  let ctrl = false;
  let alt = false;
  let shift = false;
  let cmd = false;
  let key = '';

  for (const rawPart of trimmed.split('+')) {
    const part = rawPart.trim();
    if (!part) {
      continue;
    }
    const lower = part.toLowerCase();
    if (lower === 'ctrl' || lower === 'control') {
      ctrl = true;
    } else if (lower === 'alt' || lower === 'opt' || lower === 'option') {
      alt = true;
    } else if (lower === 'shift') {
      shift = true;
    } else if (lower === 'cmd' || lower === 'meta' || lower === 'super' || lower === 'command') {
      cmd = true;
    } else {
      key = part.length === 1 ? part.toUpperCase() : part[0].toUpperCase() + part.slice(1);
    }
  }

  const out: string[] = [];
  if (ctrl) out.push('Ctrl');
  if (alt) out.push('Alt');
  if (shift) out.push('Shift');
  if (cmd) out.push('Cmd');
  if (key) out.push(key);
  return out.join('+');
}

export function eventToStroke(event: KeyboardEvent): string {
  const key = event.key;
  if (key === 'Shift' || key === 'Control' || key === 'Alt' || key === 'Meta') {
    return '';
  }
  const parts: string[] = [];
  if (event.ctrlKey) parts.push('Ctrl');
  if (event.altKey) parts.push('Alt');
  if (event.shiftKey) parts.push('Shift');
  if (event.metaKey) parts.push('Cmd');
  const normalizedKey = key === ' ' ? 'Space' : key.length === 1 ? key.toUpperCase() : key;
  parts.push(normalizedKey);
  return parts.join('+');
}

@Injectable({ providedIn: 'root' })
export class KeyboardDispatcherService {
  private readonly document = inject(DOCUMENT);
  private readonly destroyRef = inject(DestroyRef);
  private readonly catalog = inject(ActionCatalogService);
  private readonly persistence = inject(KEYMAP_PERSISTENCE, { optional: true });

  private readonly configState = signal<KeymapConfig>(this.loadLocal());
  readonly activeContext = signal<ActionContext>('global');
  readonly pendingChordPrefix = signal<string | null>(null);

  private lastShiftTimestamp = 0;
  private chordResetTimer: ReturnType<typeof setTimeout> | null = null;

  readonly config = computed(() => this.configState());
  readonly activeProfile = computed(() => this.configState().activeProfile);

  readonly resolvedShortcuts = computed<ReadonlyMap<string, string>>(() => {
    const cfg = this.configState();
    const map = new Map<string, string>();
    for (const action of this.catalog.actions()) {
      const override = cfg.overrides[action.id];
      const raw = override !== undefined ? override : (action.shortcuts[cfg.activeProfile] ?? '');
      const normalized = normalizeChord(raw);
      if (normalized) {
        map.set(action.id, normalized);
      }
    }
    return map;
  });

  readonly conflicts = computed<readonly KeymapConflict[]>(() => {
    const byChord = new Map<string, { actionId: string; when: ActionContext }[]>();
    const shortcuts = this.resolvedShortcuts();
    for (const action of this.catalog.actions()) {
      const chord = shortcuts.get(action.id);
      if (!chord) continue;
      const list = byChord.get(chord) ?? [];
      list.push({ actionId: action.id, when: action.when });
      byChord.set(chord, list);
    }

    const result: KeymapConflict[] = [];
    for (const [chord, entries] of byChord.entries()) {
      const sysLabel = MACOS_SYSTEM_SHORTCUTS[chord];
      if (sysLabel) {
        result.push({
          shortcut: chord,
          kind: 'systemShortcut',
          actionIds: entries.map((e) => e.actionId),
          message: `Conflicts with system shortcut: ${sysLabel}`,
        });
      }

      if (entries.length > 1) {
        const colliding = new Set<string>();
        for (let i = 0; i < entries.length; i++) {
          for (let j = i + 1; j < entries.length; j++) {
            const a = entries[i];
            const b = entries[j];
            if (a.when === b.when || a.when === 'global' || b.when === 'global') {
              colliding.add(a.actionId);
              colliding.add(b.actionId);
            }
          }
        }
        if (colliding.size > 1) {
          const sorted = [...colliding].sort();
          result.push({
            shortcut: chord,
            kind: 'actionCollision',
            actionIds: sorted,
            message: `Assigned to multiple actions: ${sorted.join(', ')}`,
          });
        }
      }
    }
    return result;
  });

  constructor() {
    void this.hydrateFromPersistence();

    const win = this.document.defaultView;
    const listener = (event: KeyboardEvent) => this.handleKeydown(event);
    win?.addEventListener('keydown', listener);
    this.destroyRef.onDestroy(() => {
      win?.removeEventListener('keydown', listener);
      if (this.chordResetTimer) {
        clearTimeout(this.chordResetTimer);
      }
    });

    effect(() => {
      const cfg = this.configState();
      this.saveLocal(cfg);
      if (this.persistence) {
        void this.persistence.save(cfg);
      }
    });
  }

  getShortcutForAction(actionId: string): string {
    return this.resolvedShortcuts().get(actionId) ?? '';
  }

  setProfile(profile: KeymapProfileId): void {
    this.configState.update((prev) => ({ ...prev, activeProfile: profile }));
  }

  setOverride(actionId: string, shortcut: string): void {
    const normalized = normalizeChord(shortcut);
    this.configState.update((prev) => ({
      ...prev,
      overrides: { ...prev.overrides, [actionId]: normalized },
    }));
  }

  clearOverride(actionId: string): void {
    this.configState.update((prev) => {
      const next = { ...prev.overrides };
      delete next[actionId];
      return { ...prev, overrides: next };
    });
  }

  resetAllOverrides(): void {
    this.configState.update((prev) => ({ ...prev, overrides: {} }));
  }

  handleKeydown(event: KeyboardEvent): boolean {
    if (event.defaultPrevented) {
      return false;
    }
    const now = Date.now();
    // Double-Shift detection
    if (
      event.key === 'Shift' &&
      !event.ctrlKey &&
      !event.altKey &&
      !event.metaKey &&
      !event.repeat
    ) {
      if (this.lastShiftTimestamp > 0 && now - this.lastShiftTimestamp <= 400) {
        this.lastShiftTimestamp = 0;
        const executed = this.dispatchChord('Double-Shift');
        if (executed) {
          event.preventDefault();
        }
        return executed;
      }
      this.lastShiftTimestamp = now;
      return false;
    }

    // Any other key cancels Double-Shift window
    this.lastShiftTimestamp = 0;

    const stroke = eventToStroke(event);
    if (!stroke) {
      return false;
    }

    const prefix = this.pendingChordPrefix();
    if (prefix) {
      const combined = `${prefix} ${stroke}`;
      this.clearPendingChord();
      if (this.dispatchChord(combined)) {
        event.preventDefault();
        return true;
      }
    }

    // Check if stroke is the first part of any registered two-stroke chord
    if (this.hasChordPrefix(stroke)) {
      this.setPendingChord(stroke);
      event.preventDefault();
      return true;
    }

    if (this.dispatchChord(stroke)) {
      event.preventDefault();
      return true;
    }
    return false;
  }

  private hasChordPrefix(prefix: string): boolean {
    const expected = `${prefix} `;
    for (const chord of this.resolvedShortcuts().values()) {
      if (chord.startsWith(expected)) {
        return true;
      }
    }
    return false;
  }

  private dispatchChord(chord: string): boolean {
    const context = this.activeContext();
    const shortcuts = this.resolvedShortcuts();
    // Prefer context-specific match before global fallback
    const candidates = this.catalog
      .actions()
      .filter((a) => shortcuts.get(a.id) === chord)
      .filter((a) => a.when === context || a.when === 'global')
      .sort((a, b) => (a.when === context ? -1 : b.when === context ? 1 : 0));

    for (const action of candidates) {
      if (this.catalog.execute(action.id)) {
        return true;
      }
    }
    return false;
  }

  private setPendingChord(stroke: string): void {
    this.pendingChordPrefix.set(stroke);
    if (this.chordResetTimer) {
      clearTimeout(this.chordResetTimer);
    }
    this.chordResetTimer = setTimeout(() => this.clearPendingChord(), 1500);
  }

  private clearPendingChord(): void {
    this.pendingChordPrefix.set(null);
    if (this.chordResetTimer) {
      clearTimeout(this.chordResetTimer);
      this.chordResetTimer = null;
    }
  }

  private async hydrateFromPersistence(): Promise<void> {
    if (!this.persistence) return;
    try {
      const remote = await this.persistence.load();
      if (remote) {
        this.configState.set(remote);
      }
    } catch {
      // Keep local keymap config on fallback.
    }
  }

  private loadLocal(): KeymapConfig {
    try {
      const raw = this.document.defaultView?.localStorage?.getItem(KEYMAP_STORAGE_KEY);
      if (raw) {
        const parsed = JSON.parse(raw) as Partial<KeymapConfig>;
        return {
          activeProfile: parsed.activeProfile ?? this.defaultProfile(),
          overrides: parsed.overrides ?? {},
        };
      }
    } catch {
      // Ignore storage errors.
    }
    return { activeProfile: this.defaultProfile(), overrides: {} };
  }

  private saveLocal(cfg: KeymapConfig): void {
    try {
      this.document.defaultView?.localStorage?.setItem(KEYMAP_STORAGE_KEY, JSON.stringify(cfg));
    } catch {
      // Ignore storage errors.
    }
  }

  private defaultProfile(): KeymapProfileId {
    const platform = this.document.defaultView?.navigator?.platform ?? '';
    return /mac/i.test(platform) ? 'webstorm-macos' : 'webstorm-win-linux';
  }
}
