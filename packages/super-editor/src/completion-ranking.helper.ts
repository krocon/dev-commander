import { LanguageId } from './editor-backend.models';
import { EditorCompletionItem } from './editor-intelligence.models';

export type CompletionCaseSensitivity = 'firstLetter' | 'all' | 'none';

export interface LabelHighlightSegment {
  readonly text: string;
  readonly matched: boolean;
}

interface FrecencyRecord {
  count: number;
  lastUsedSeq: number;
}

function isAlphabetic(ch: string): boolean {
  return /\p{L}/u.test(ch);
}

function charMatches(
  targetCh: string,
  queryCh: string,
  isFirst: boolean,
  caseSensitivity: CompletionCaseSensitivity,
): boolean {
  switch (caseSensitivity) {
    case 'all':
      return targetCh === queryCh;
    case 'firstLetter':
      if (isFirst && isAlphabetic(queryCh)) {
        return targetCh === queryCh;
      }
      return targetCh.toLowerCase() === queryCh.toLowerCase();
    case 'none':
      return targetCh.toLowerCase() === queryCh.toLowerCase();
  }
}

function matchCamelOrSnakeIndices(
  targetChars: readonly string[],
  queryChars: readonly string[],
  caseSensitivity: CompletionCaseSensitivity,
): number[] | null {
  const boundaries: { readonly idx: number; readonly ch: string }[] = [];
  for (let idx = 0; idx < targetChars.length; idx += 1) {
    const ch = targetChars[idx] ?? '';
    const prev = idx > 0 ? (targetChars[idx - 1] ?? '') : '';
    const isBoundary =
      idx === 0 || (ch >= 'A' && ch <= 'Z') || prev === '_' || prev === '-' || prev === '.';
    if (isBoundary && /[A-Za-z0-9]/.test(ch)) {
      boundaries.push({ idx, ch });
    }
  }
  if (queryChars.length > boundaries.length) {
    return null;
  }
  const matched: number[] = [];
  let qIdx = 0;
  for (const b of boundaries) {
    if (
      qIdx < queryChars.length &&
      charMatches(b.ch, queryChars[qIdx] ?? '', qIdx === 0, caseSensitivity)
    ) {
      matched.push(b.idx);
      qIdx += 1;
    }
  }
  return qIdx === queryChars.length ? matched : null;
}

/**
 * Mirrors Rust `dc_editor_core::semantic::match_completion_query` for instant `< 16 ms`
 * client-side live filtering and exact character `<mark>` highlighting.
 */
export function matchCompletionQuery(
  target: string,
  query: string,
  caseSensitivity: CompletionCaseSensitivity = 'firstLetter',
): { readonly score: number; readonly indices: readonly number[] } | null {
  const targetChars = Array.from(target);
  const queryChars = Array.from(query);
  if (queryChars.length === 0) {
    return { score: 0, indices: [] };
  }
  if (queryChars.length > targetChars.length) {
    return null;
  }

  // 1. Exact match
  if (target === query) {
    return { score: 120, indices: targetChars.map((_, i) => i) };
  }

  // 2. Exact case-sensitive prefix
  let csPrefix = true;
  for (let i = 0; i < queryChars.length; i += 1) {
    if (targetChars[i] !== queryChars[i]) {
      csPrefix = false;
      break;
    }
  }
  if (csPrefix) {
    return { score: 95, indices: queryChars.map((_, i) => i) };
  }

  // 3. Policy-compliant prefix
  let policyPrefix = true;
  for (let i = 0; i < queryChars.length; i += 1) {
    if (!charMatches(targetChars[i] ?? '', queryChars[i] ?? '', i === 0, caseSensitivity)) {
      policyPrefix = false;
      break;
    }
  }
  if (policyPrefix) {
    return { score: 75, indices: queryChars.map((_, i) => i) };
  }

  // 4. CamelCase / snake_case acronym initials
  const camel = matchCamelOrSnakeIndices(targetChars, queryChars, caseSensitivity);
  if (camel) {
    return { score: 60, indices: camel };
  }

  // 5. Contiguous middle / substring match
  const maxStart = targetChars.length - queryChars.length;
  for (let start = 1; start <= maxStart; start += 1) {
    let ok = true;
    for (let i = 0; i < queryChars.length; i += 1) {
      if (
        !charMatches(targetChars[start + i] ?? '', queryChars[i] ?? '', i === 0, caseSensitivity)
      ) {
        ok = false;
        break;
      }
    }
    if (ok) {
      const indices: number[] = [];
      for (let i = 0; i < queryChars.length; i += 1) {
        indices.push(start + i);
      }
      return { score: 35, indices };
    }
  }

  // 6. Ordered subsequence match
  const subIndices: number[] = [];
  let qIdx = 0;
  for (let tIdx = 0; tIdx < targetChars.length; tIdx += 1) {
    if (charMatches(targetChars[tIdx] ?? '', queryChars[qIdx] ?? '', qIdx === 0, caseSensitivity)) {
      subIndices.push(tIdx);
      qIdx += 1;
      if (qIdx === queryChars.length) {
        return { score: 20, indices: subIndices };
      }
    }
  }

  return null;
}

/**
 * Splits a completion label into contiguous plain / matched segments for `<mark>` highlighting.
 */
export function splitLabelForHighlight(
  label: string,
  matchIndices?: readonly number[],
): readonly LabelHighlightSegment[] {
  if (!matchIndices || matchIndices.length === 0) {
    return [{ text: label, matched: false }];
  }
  const matchedSet = new Set(matchIndices);
  const chars = Array.from(label);
  const segments: LabelHighlightSegment[] = [];
  let buf = '';
  let currentMatched = matchedSet.has(0);
  for (let i = 0; i < chars.length; i += 1) {
    const isMatched = matchedSet.has(i);
    if (isMatched !== currentMatched && buf.length > 0) {
      segments.push({ text: buf, matched: currentMatched });
      buf = '';
      currentMatched = isMatched;
    }
    buf += chars[i] ?? '';
  }
  if (buf.length > 0) {
    segments.push({ text: buf, matched: currentMatched });
  }
  return segments;
}

/**
 * Converts a 1-based UTF-16 column (LSP coordinate) into a 1-based Unicode scalar column.
 */
export function utf16ColToScalarCol(lineText: string, utf16Col1Based: number): number {
  const target = Math.max(0, utf16Col1Based - 1);
  let utf16Seen = 0;
  let scalarCol = 0;
  for (const ch of lineText) {
    if (utf16Seen >= target) {
      break;
    }
    utf16Seen += ch.length;
    scalarCol += 1;
  }
  return scalarCol + 1;
}

/**
 * Computes a safe 1-based insertion line for a fallback auto-import when the LSP did not provide
 * explicit `additionalTextEdits` ranges (preserving shebangs, directives, doc headers, and
 * existing import blocks — never blindly inserting at 1:1).
 */
export function findSmartImportInsertLine(lines: readonly string[], language: LanguageId): number {
  let idx = 0;
  // Skip shebang
  if ((lines[idx] ?? '').startsWith('#!')) {
    idx += 1;
  }
  // Skip leading license/doc block comments & blank lines
  while (idx < lines.length) {
    const trimmed = (lines[idx] ?? '').trim();
    if (trimmed === '' || trimmed.startsWith('//') || trimmed.startsWith('#')) {
      idx += 1;
      continue;
    }
    if (trimmed.startsWith('/*')) {
      while (idx < lines.length && !(lines[idx] ?? '').includes('*/')) {
        idx += 1;
      }
      idx += 1;
      continue;
    }
    if (trimmed === "'use strict';" || trimmed === '"use strict";') {
      idx += 1;
      continue;
    }
    break;
  }

  let lastImportLine = -1;
  const isImportLine = (line: string): boolean => {
    const t = line.trim();
    if (language === 'rust') {
      return t.startsWith('use ') || t.startsWith('pub use ') || t.startsWith('extern crate ');
    }
    return (
      t.startsWith('import ') ||
      t.startsWith('from ') ||
      /^const\s+\w+\s*=\s*require\(/.test(t) ||
      t.startsWith('package ')
    );
  };

  for (let i = idx; i < Math.min(lines.length, idx + 80); i += 1) {
    const trimmed = (lines[i] ?? '').trim();
    if (isImportLine(trimmed)) {
      lastImportLine = i;
    } else if (lastImportLine >= 0 && trimmed !== '' && !trimmed.startsWith('} from ')) {
      break;
    }
  }

  if (lastImportLine >= 0) {
    return lastImportLine + 2; // 1-based line directly after last import
  }
  return idx + 1;
}

/**
 * Lightweight client-side frecency scorer mirroring Rust `CompletionFrecencyScorer`.
 */
export class ClientCompletionFrecencyScorer {
  private readonly entries = new Map<string, Map<string, FrecencyRecord>>();
  private clock = 0;

  recordSelection(language: string, symbol: string): void {
    if (!language || !symbol) {
      return;
    }
    this.clock += 1;
    const langKey = language.toLowerCase();
    let langMap = this.entries.get(langKey);
    if (!langMap) {
      langMap = new Map<string, FrecencyRecord>();
      this.entries.set(langKey, langMap);
    }
    const existing = langMap.get(symbol);
    if (existing) {
      existing.count += 1;
      existing.lastUsedSeq = this.clock;
    } else {
      langMap.set(symbol, { count: 1, lastUsedSeq: this.clock });
    }
  }

  clear(): void {
    this.entries.clear();
    this.clock = 0;
  }

  frecencyBonus(language: string, symbol: string): number {
    const rec = this.entries.get(language.toLowerCase())?.get(symbol);
    if (!rec) {
      return 0;
    }
    const freq = Math.log1p(rec.count) * 25;
    const age = Math.max(0, this.clock - rec.lastUsedSeq);
    const recency = 30 / (1 + age * 0.15);
    return freq + recency;
  }

  rankItems(
    language: string,
    prefix: string,
    items: readonly EditorCompletionItem[],
    options?: {
      readonly caseSensitivity?: CompletionCaseSensitivity;
      readonly sortByFrecency?: boolean;
      readonly filterNonMatching?: boolean;
      readonly limit?: number;
    },
  ): readonly EditorCompletionItem[] {
    const caseSensitivity = options?.caseSensitivity ?? 'firstLetter';
    const sortByFrecency = options?.sortByFrecency ?? true;
    const filterNonMatching = options?.filterNonMatching ?? true;
    const limit = options?.limit ?? 100;

    const scored: { readonly item: EditorCompletionItem; readonly score: number }[] = [];

    for (const item of items) {
      const target = item.filterText ?? item.label;
      let score = 0;
      let matchIndices: readonly number[] = [];

      if (prefix.length > 0) {
        const res = matchCompletionQuery(target, prefix, caseSensitivity);
        if (!res) {
          if (filterNonMatching) {
            continue;
          }
          score -= 25;
        } else {
          score += res.score;
          matchIndices =
            target !== item.label
              ? (matchCompletionQuery(item.label, prefix, caseSensitivity)?.indices ?? [])
              : res.indices;
        }
      }

      if (item.matchesExpectedType) {
        score += 25;
      }
      if (item.preselect) {
        score += 22;
      }
      if (item.deprecated) {
        score -= 18;
      }
      if (item.sortText && item.sortText.length > 0) {
        let val = 0;
        for (let i = 0; i < 4; i += 1) {
          const b = i < item.sortText.length ? Math.min(127, item.sortText.charCodeAt(i)) : 0;
          val = val * 128 + b;
        }
        const maxVal = 128 ** 4 - 1;
        score += ((maxVal - val) / maxVal) * 15;
      }
      if (sortByFrecency) {
        score += this.frecencyBonus(language, item.label);
      }
      if (!item.sortText) {
        score -= Math.min(64, item.label.length) * 0.05;
      }

      scored.push({
        item: { ...item, matchIndices },
        score,
      });
    }

    scored.sort((a, b) => {
      if (b.score !== a.score) {
        return b.score - a.score;
      }
      const sa = a.item.sortText ?? a.item.label;
      const sb = b.item.sortText ?? b.item.label;
      if (sa !== sb) {
        return sa < sb ? -1 : 1;
      }
      return a.item.label.localeCompare(b.item.label);
    });

    return scored.slice(0, limit).map((entry) => entry.item);
  }
}
