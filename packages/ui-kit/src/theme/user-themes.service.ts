import { DOCUMENT, Injectable, InjectionToken, inject, signal } from '@angular/core';
import { BUILTIN_THEMES, registerUserThemes } from '../themes';
import { cleanTokens } from './theme-values';
import { UserTheme, UserThemeDraft, isUserThemeId } from './user-theme';

const STORAGE_KEY = 'dev-commander.user-themes.v1';

/** Desktop: `user_themes.json` through Rust. Without it (browser), localStorage is used. */
export interface UserThemesPersistence {
  load(): Promise<readonly UserTheme[]>;
  /** Returns the theme as it was saved: id, and a name that no other theme has. */
  save(draft: UserThemeDraft): Promise<UserTheme>;
  remove(id: string): Promise<void>;
}

export const USER_THEMES_PERSISTENCE = new InjectionToken<UserThemesPersistence | null>(
  'DC_USER_THEMES_PERSISTENCE',
);

/** `Name (2)`, `Name (3)`, ... until nothing else is called that. */
export function uniqueThemeName(wanted: string, taken: ReadonlySet<string>): string {
  let name = wanted;
  for (let n = 2; taken.has(name); n++) {
    name = `${wanted} (${n})`;
  }
  return name;
}

/** The themes the user saved: read once, then kept in step with every change made here. */
@Injectable({ providedIn: 'root' })
export class UserThemesService {
  private readonly storage = inject(DOCUMENT).defaultView?.localStorage;
  private readonly persistence =
    inject(USER_THEMES_PERSISTENCE, { optional: true }) ?? this.browserPersistence();
  private readonly list = signal<readonly UserTheme[]>([]);

  readonly themes = this.list.asReadonly();
  /** Resolves once the themes are read, also if that failed. */
  readonly ready: Promise<void>;

  constructor() {
    registerUserThemes(null);
    this.ready = this.reload();
  }

  async reload(): Promise<void> {
    try {
      this.show(await this.persistence.load());
    } catch {
      // unknown, not "none": the chosen theme must stay in the settings
      this.list.set([]);
      registerUserThemes(null);
    }
  }

  async save(draft: UserThemeDraft): Promise<UserTheme> {
    const saved = await this.persistence.save({ ...draft, tokens: cleanTokens(draft.tokens) });
    const others = this.list().filter((theme) => theme.id !== saved.id);
    const at = this.list().findIndex((theme) => theme.id === saved.id);
    this.show(at < 0 ? [...others, saved] : [...others.slice(0, at), saved, ...others.slice(at)]);
    return saved;
  }

  async remove(id: string): Promise<void> {
    await this.persistence.remove(id);
    this.show(this.list().filter((theme) => theme.id !== id));
  }

  private show(themes: readonly UserTheme[]): void {
    this.list.set(themes);
    registerUserThemes(themes);
  }

  private browserPersistence(): UserThemesPersistence {
    const read = (): UserTheme[] => {
      try {
        const raw = JSON.parse(this.storage?.getItem(STORAGE_KEY) ?? '[]') as UserTheme[];
        return raw
          .filter((theme) => isUserThemeId(theme.id) && typeof theme.name === 'string')
          .map((theme) => ({ ...theme, tokens: cleanTokens(theme.tokens) }));
      } catch {
        return [];
      }
    };
    const write = (themes: readonly UserTheme[]): void =>
      this.storage?.setItem(STORAGE_KEY, JSON.stringify(themes));
    return {
      load: async () => read(),
      save: async (draft) => {
        const others = read().filter((theme) => theme.id !== draft.id);
        const taken = new Set([...BUILTIN_THEMES, ...others].map((theme) => theme.name));
        const ids = new Set(others.map((theme) => theme.id));
        const slug =
          draft.name
            .toLowerCase()
            .replace(/[^a-z0-9]+/g, '-')
            .replace(/^-|-$/g, '')
            .slice(0, 40) || 'theme';
        let id = draft.id ?? `user-${slug}`;
        for (let n = 2; ids.has(id); n++) {
          id = `user-${slug}-${n}`;
        }
        const saved = { ...draft, id, name: uniqueThemeName(draft.name.trim(), taken) };
        write([...others, saved]);
        return saved;
      },
      remove: async (id) => write(read().filter((theme) => theme.id !== id)),
    };
  }
}
