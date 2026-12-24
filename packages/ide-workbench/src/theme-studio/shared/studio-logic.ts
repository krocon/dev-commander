import {
  ContrastResult,
  Rgba,
  THEME_TOKENS,
  THEME_TOKENS_BY_GROUP,
  THEME_TOKEN_GROUPS,
  ThemeTokenGroup,
  ThemeTokens,
  checkContrast,
  formatColor,
  refsOf,
  resolveColor,
  toHex,
  uniqueThemeName,
} from '@dev-commander/ui-kit';
import { DraftState, StudioTheme } from '../theme-studio.models';

/** Pure logic of the live color editor: draft, history, list, links, contrast. */

type Change = readonly [before: string | undefined, after: string | undefined];

/** One change that can be undone; links (`var(...)`) are values like any other. */
export type Step = Readonly<Record<string, Change>>;

export interface History {
  readonly past: readonly Step[];
  readonly future: readonly Step[];
}

export const HISTORY_LIMIT = 200;
export const EMPTY_HISTORY: History = { past: [], future: [] };

const NAMES: readonly string[] = THEME_TOKENS.map(({ name }) => name);

/** A built-in theme is never changed: its draft is a copy under another name. */
export function draftOf(theme: StudioTheme, takenNames: readonly string[]): DraftState {
  return {
    name: theme.builtIn ? uniqueThemeName(theme.name, new Set(takenNames)) : theme.name,
    tokens: theme.tokens,
  };
}

function differing(a: ThemeTokens, b: ThemeTokens): readonly string[] {
  return Object.keys({ ...a, ...b }).filter((name) => a[name] !== b[name]);
}

export function changedTokens(draft: DraftState, base: StudioTheme): readonly string[] {
  return differing(base.tokens, draft.tokens);
}

/** Something would be lost. The suggested name of a copy is no change, a renamed own theme is. */
export function isDirty(draft: DraftState, base: StudioTheme): boolean {
  return (!base.builtIn && draft.name !== base.name) || changedTokens(draft, base).length > 0;
}

/** What changed from `before` to `after`; `null` for nothing. */
export function stepBetween(before: ThemeTokens, after: ThemeTokens): Step | null {
  const names = differing(before, after);
  return names.length === 0
    ? null
    : Object.fromEntries(names.map((name) => [name, [before[name], after[name]]]));
}

export function pushStep(h: History, step: Step): History {
  return { past: [...h.past, step].slice(-HISTORY_LIMIT), future: [] };
}

export function applyStep(tokens: ThemeTokens, step: Step, dir: 'undo' | 'redo'): ThemeTokens {
  const next: Record<string, string> = { ...tokens };
  for (const [name, [before, after]] of Object.entries(step)) {
    const value = dir === 'undo' ? before : after;
    if (value === undefined) {
      delete next[name];
    } else {
      next[name] = value;
    }
  }
  return next;
}

// ---- color list ----

export type ListFilter = 'all' | 'changed' | 'contrast';

export interface TokenRow {
  readonly token: string;
  readonly label: string;
  readonly value: string;
  /** Resolved color without its alpha; `null` = not resolvable. */
  readonly hex: string | null;
  readonly alpha: number;
  readonly changed: boolean;
  readonly warn: boolean;
}

export interface TokenRows {
  readonly group: ThemeTokenGroup;
  readonly label: string;
  readonly rows: readonly TokenRow[];
}

/** Names of tokens and groups in the language of the user, and what else a search finds. */
export interface TokenNames {
  label(token: string): string;
  group(group: ThemeTokenGroup): string;
  /** The English name, so that a search for it works in every language. */
  english(token: string): string;
}

/** The list in groups; every word of `query` must match name, token, value, or group. */
export function tokenRows(
  tokens: ThemeTokens,
  base: ThemeTokens,
  names: TokenNames,
  query: string,
  filter: ListFilter,
): readonly TokenRows[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const warn = problemTokens(tokens);
  return THEME_TOKEN_GROUPS.map((group) => {
    const label = names.group(group);
    const rows = THEME_TOKENS_BY_GROUP[group]
      .map((token): TokenRow => {
        const c = resolveColor(token, tokens);
        return {
          token,
          label: names.label(token),
          value: tokens[token] ?? '',
          hex: c && toHex(c),
          alpha: c?.a ?? 0,
          changed: tokens[token] !== base[token],
          warn: warn.has(token),
        };
      })
      .filter((r) => filter === 'all' || (filter === 'changed' ? r.changed : r.warn))
      .filter((r) => {
        const text = [r.label, names.english(r.token), r.token, r.value, r.hex, label, group]
          .join(' ')
          .toLowerCase();
        return words.every((w) => text.includes(w));
      });
    return { group, label, rows };
  }).filter((g) => g.rows.length > 0);
}

// ---- used colors, links ----

export interface UsedColor {
  readonly value: string;
  readonly tokens: readonly string[];
}

/** The different colors of the theme, the most used first; invisible ones are left out. */
export function usedColors(tokens: ThemeTokens): readonly UsedColor[] {
  const found = new Map<string, { c: Rgba; tokens: string[] }>();
  for (const name of NAMES) {
    const c = resolveColor(name, tokens);
    if (!c || c.a === 0) {
      continue;
    }
    const key = lookOf(c)!;
    const entry = found.get(key) ?? { c, tokens: [] };
    entry.tokens.push(name);
    found.set(key, entry);
  }
  return [...found.values()]
    .sort((a, b) => b.tokens.length - a.tokens.length)
    .map(({ c, tokens: names }) => ({ value: formatColor(c), tokens: names }));
}

/** Everything a color takes its value from, directly or through others (links and mixes). */
function sourcesOf(token: string, tokens: ThemeTokens): ReadonlySet<string> {
  const sources = new Set<string>();
  const add = (name: string): void => {
    for (const ref of refsOf(tokens[name] ?? '')) {
      if (!sources.has(ref)) {
        sources.add(ref);
        add(ref);
      }
    }
  };
  add(token);
  return sources;
}

/** All colors that change along with this one, also through others. */
export function followers(token: string, tokens: ThemeTokens): readonly string[] {
  return NAMES.filter((name) => name !== token && sourcesOf(name, tokens).has(token));
}

/** All colors that look the same now: an own value, another notation, or a link. */
export function sameColor(token: string, tokens: ThemeTokens): readonly string[] {
  const wanted = lookOf(resolveColor(token, tokens));
  return wanted === null
    ? []
    : NAMES.filter((name) => name !== token && lookOf(resolveColor(name, tokens)) === wanted);
}

function lookOf(c: Rgba | null): string | null {
  return c && `${toHex(c)}/${c.a.toFixed(3)}`;
}

/** Changes along with one of the group, because it follows it (also through others). */
export function follows(token: string, group: ReadonlySet<string>, tokens: ThemeTokens): boolean {
  return [...sourcesOf(token, tokens)].some((name) => name !== token && group.has(name));
}

// ---- contrast ----

/** The contrast pairs a color is part of. */
export function pairsOf(token: string, tokens: ThemeTokens): readonly ContrastResult[] {
  return checkContrast(tokens).filter(({ pair }) => pair.fg === token || pair.bg === token);
}

/** The colors of all pairs below their minimum. */
export function problemTokens(tokens: ThemeTokens): ReadonlySet<string> {
  return new Set(
    checkContrast(tokens)
      .filter((r) => !r.ok)
      .flatMap((r) => [r.pair.fg, r.pair.bg]),
  );
}
