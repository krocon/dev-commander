import { InjectionToken } from '@angular/core';
import type { EditorPosition, LanguageId, ViewportFrame } from './editor-backend.models';

/**
 * `Compare with Clipboard` (Prompts 036 & 037): shared contract between the editor, the clipboard
 * reader and the host. Mirrors the Rust types in `dc-editor-core::{compare_source, compare_apply}`
 * (`CompareEol`, `CompareSource`, `CompareApplyResult`, `ClipboardText`, `ReadOnlyReason`).
 */

/** Largest text (UTF-8 bytes) one side of a clipboard comparison may have (Rust: same value). */
export const MAX_COMPARE_TEXT_BYTES = 1024 * 1024;
/** Largest number of lines one side of a clipboard comparison may have (Rust: same value). */
export const MAX_COMPARE_LINES = 20_000;

export type CompareEol = 'lf' | 'crlf' | 'cr' | 'mixed' | 'none';

/** Reason a buffer is read-only (`dc_editor_core::ReadOnlyReason`). */
export type EditorReadOnlyReason = 'manualToggle' | 'osPermission' | 'libraryPath' | 'binaryAsset';

/** Atomic snapshot of the editor side (`editor_compare_source`). */
export interface EditorCompareSource {
  /** Primary selection, or the whole document when the selection is empty. */
  readonly text: string;
  readonly wholeDocument: boolean;
  readonly start: EditorPosition;
  readonly end: EditorPosition;
  /** 1-based document line of the first compared line. */
  readonly startLine: number;
  readonly lineCount: number;
  readonly byteLen: number;
  readonly eol: CompareEol;
  /** The file mixed line endings when it was loaded (the editor normalized them to `eol`). */
  readonly mixedEolOnLoad: boolean;
  /** The compared lines are consecutive document lines (numbering from `startLine` is exact). */
  readonly lineNumbersExact: boolean;
  /** `true` for whole document or one contiguous selection (safe to write back). */
  readonly singleRange?: boolean;
  /** Read-only state at snapshot time. */
  readonly readOnly?: boolean;
  /** Detailed read-only reason when `readOnly` is true. */
  readonly readOnlyReason?: EditorReadOnlyReason | null;
  readonly revision: number;
}

/** Result of `editor_apply_compare_result` (Prompt 037). */
export interface EditorCompareApplyResult {
  readonly frame: ViewportFrame;
  readonly end: EditorPosition;
  readonly revision: number;
  readonly changed: boolean;
  readonly lineCount: number;
  readonly byteLen: number;
  readonly eol: CompareEol;
}

/** Structured classification of errors from `editor_apply_compare_result`. */
export type CompareApplyErrorKind =
  | { readonly kind: 'documentChanged'; readonly expected?: number; readonly actual?: number }
  | {
      readonly kind: 'readOnly';
      readonly reason: string | null;
      readonly reasonCode?: string | null;
    }
  | { readonly kind: 'notFound' }
  | { readonly kind: 'noPermission'; readonly message: string }
  | { readonly kind: 'failed'; readonly message: string };

/** One honest result of reading the system clipboard: never a fallback to the internal ring. */
export type SystemClipboardRead =
  | {
      readonly kind: 'text';
      readonly text: string;
      readonly byteLen: number;
      readonly lineCount: number;
      readonly eol: CompareEol;
    }
  | { readonly kind: 'empty' }
  | {
      readonly kind: 'unavailable';
      readonly reason: string;
      /** The operating system refused the read (macOS pasteboard privacy, browser permission). */
      readonly denied: boolean;
    };

/** Native (desktop) reader of the system clipboard, provided by the host. */
export interface EditorSystemClipboard {
  readSystemText(): Promise<SystemClipboardRead>;
}

/**
 * Optional host-provided reader (the IDE provides the native `clipboard_read_text` path).
 * Without it `EditorClipboardService.readSystemText()` uses `navigator.clipboard`.
 */
export const EDITOR_SYSTEM_CLIPBOARD = new InjectionToken<EditorSystemClipboard>(
  'DC_EDITOR_SYSTEM_CLIPBOARD',
);

/** Which side exceeded a limit, and which limit. */
export interface CompareLimitExceeded {
  readonly side: 'editor' | 'clipboard';
  readonly unit: 'bytes' | 'lines';
  readonly size: number;
  readonly limit: number;
}

/** Result of `Compare with Clipboard`, emitted by the editor to its host. */
export type CompareWithClipboardOutcome =
  | {
      readonly kind: 'ready';
      readonly bufferId: string;
      readonly viewId?: 'primary' | 'secondary';
      readonly fileName: string;
      readonly filePath: string | null;
      readonly language: LanguageId;
      readonly source: EditorCompareSource;
      readonly clipboard: Extract<SystemClipboardRead, { kind: 'text' }>;
    }
  | { readonly kind: 'clipboardEmpty' }
  | { readonly kind: 'clipboardUnavailable'; readonly reason: string; readonly denied: boolean }
  | ({ readonly kind: 'tooLarge' } & CompareLimitExceeded)
  | { readonly kind: 'noTextBuffer' }
  | { readonly kind: 'failed'; readonly message: string };

/** Line ending(s) of `text` (same rules as Rust `detect_compare_eol`). */
export function detectCompareEol(text: string): CompareEol {
  let crlf = 0;
  let lf = 0;
  let cr = 0;
  for (let i = 0; i < text.length; i += 1) {
    const ch = text.charCodeAt(i);
    if (ch === 13) {
      if (text.charCodeAt(i + 1) === 10) {
        crlf += 1;
        i += 1;
      } else {
        cr += 1;
      }
    } else if (ch === 10) {
      lf += 1;
    }
  }
  const kinds = [crlf > 0, lf > 0, cr > 0].filter(Boolean).length;
  if (kinds === 0) return 'none';
  if (kinds > 1) return 'mixed';
  return crlf > 0 ? 'crlf' : lf > 0 ? 'lf' : 'cr';
}

/** Lines of `text` for any line ending; a trailing break opens no extra line (Rust: same). */
export function countCompareLines(text: string): number {
  if (text.length === 0) return 0;
  const breaks = text.match(/\r\n|\r|\n/g)?.length ?? 0;
  const trailing = text.endsWith('\n') || text.endsWith('\r') ? 1 : 0;
  return breaks + 1 - trailing;
}

/** UTF-8 byte length of `text`. */
export function utf8ByteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

/** Limit check used where no Rust is involved (web mode, in-memory backend). */
export function compareLimitExceeded(
  side: 'editor' | 'clipboard',
  byteLen: number,
  lineCount: number,
): CompareLimitExceeded | null {
  if (byteLen > MAX_COMPARE_TEXT_BYTES) {
    return { side, unit: 'bytes', size: byteLen, limit: MAX_COMPARE_TEXT_BYTES };
  }
  if (lineCount > MAX_COMPARE_LINES) {
    return { side, unit: 'lines', size: lineCount, limit: MAX_COMPARE_LINES };
  }
  return null;
}

/** Error thrown by non-Rust backends with the same `messageKey`/params shape as `DcError`. */
export class CompareLimitError extends Error {
  readonly messageKey: string;
  readonly params: Readonly<Record<string, string>>;

  constructor(exceeded: CompareLimitExceeded) {
    super(
      `The ${exceeded.side} text is too large to compare (${exceeded.size} ${exceeded.unit}, limit ${exceeded.limit}).`,
    );
    this.name = 'CompareLimitError';
    this.messageKey =
      exceeded.unit === 'bytes' ? 'errors.compare.tooLarge' : 'errors.compare.tooManyLines';
    this.params =
      exceeded.unit === 'bytes'
        ? { size: String(exceeded.size), limit: String(exceeded.limit), side: exceeded.side }
        : { lines: String(exceeded.size), limit: String(exceeded.limit), side: exceeded.side };
  }
}

/**
 * Reads `errors.compare.tooLarge` / `errors.compare.tooManyLines` out of a backend error (a Rust
 * `DcError` arrives as object or JSON string through `invoke`, the in-memory backend throws a
 * {@link CompareLimitError}); anything else gives `null`.
 */
export function parseCompareLimitError(err: unknown): CompareLimitExceeded | null {
  let value: unknown = err;
  if (typeof value === 'string') {
    try {
      value = JSON.parse(value) as unknown;
    } catch {
      return null;
    }
  }
  if (typeof value !== 'object' || value === null) return null;
  const record = value as {
    readonly messageKey?: unknown;
    readonly params?: Readonly<Record<string, unknown>>;
  };
  const key = record.messageKey;
  if (key !== 'errors.compare.tooLarge' && key !== 'errors.compare.tooManyLines') return null;
  const params = record.params ?? {};
  const side = params['side'] === 'clipboard' ? 'clipboard' : 'editor';
  const unit = key === 'errors.compare.tooLarge' ? 'bytes' : 'lines';
  const size = Number(unit === 'bytes' ? params['size'] : params['lines']);
  const limit = Number(params['limit']);
  return {
    side,
    unit,
    size: Number.isFinite(size) ? size : 0,
    limit: Number.isFinite(limit) ? limit : 0,
  };
}

/** Human-readable message of an unknown error (never clipboard content). */
export function describeCompareError(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (typeof err === 'string') {
    try {
      const parsed = JSON.parse(err) as { readonly message?: unknown };
      if (typeof parsed.message === 'string') return parsed.message;
    } catch {
      return err;
    }
    return err;
  }
  if (typeof err === 'object' && err !== null) {
    const message = (err as { readonly message?: unknown }).message;
    if (typeof message === 'string') return message;
  }
  return String(err);
}

/** Structured error thrown by the in-memory backend matching Rust `DcError` shape. */
export class CompareApplyError extends Error {
  readonly code: string;
  readonly messageKey: string;
  readonly params: Readonly<Record<string, string>>;

  constructor(
    code: string,
    messageKey: string,
    params: Readonly<Record<string, string>>,
    message: string,
  ) {
    super(message);
    this.name = 'CompareApplyError';
    this.code = code;
    this.messageKey = messageKey;
    this.params = params;
  }
}

/** Classifies a backend error returned by `editor_apply_compare_result`. */
export function parseCompareApplyError(err: unknown): CompareApplyErrorKind {
  let value: unknown = err;
  if (typeof value === 'string') {
    const raw = value;
    try {
      value = JSON.parse(raw) as unknown;
    } catch {
      const lower = raw.toLowerCase();
      if (lower.includes('not allowed by acl') || lower.includes('permission')) {
        return { kind: 'noPermission', message: raw };
      }
      return { kind: 'failed', message: raw };
    }
  }
  if (typeof value === 'object' && value !== null) {
    const rec = value as {
      readonly code?: unknown;
      readonly messageKey?: unknown;
      readonly params?: Readonly<Record<string, unknown>>;
      readonly message?: unknown;
      readonly cause?: unknown;
    };
    const key = rec.messageKey;
    const params = rec.params ?? {};
    if (key === 'errors.compare.documentChanged') {
      const expected = Number(params['expected']);
      const actual = Number(params['actual']);
      return {
        kind: 'documentChanged',
        expected: Number.isFinite(expected) ? expected : undefined,
        actual: Number.isFinite(actual) ? actual : undefined,
      };
    }
    if (key === 'errors.compare.readOnly') {
      const reasonCode = typeof params['reasonCode'] === 'string' ? params['reasonCode'] : null;
      const reason = typeof params['reason'] === 'string' ? params['reason'] : null;
      return { kind: 'readOnly', reason: reasonCode ?? reason, reasonCode };
    }
    if (rec.code === 'notFound') {
      return { kind: 'notFound' };
    }
    if (rec.cause && rec.cause !== value) {
      const nested = parseCompareApplyError(rec.cause);
      if (nested.kind !== 'failed') return nested;
    }
    const msg = describeCompareError(value);
    const lower = msg.toLowerCase();
    if (
      rec.code === 'permissionDenied' ||
      lower.includes('not allowed by acl') ||
      lower.includes('permission denied')
    ) {
      return { kind: 'noPermission', message: msg };
    }
    return { kind: 'failed', message: msg };
  }
  return { kind: 'failed', message: describeCompareError(err) };
}

/** `navigator.clipboard.readText()` mapped to the three honest states (web mode, Vitest). */
export async function readNavigatorClipboardText(): Promise<SystemClipboardRead> {
  if (typeof navigator === 'undefined' || !navigator.clipboard?.readText) {
    return {
      kind: 'unavailable',
      reason: 'The clipboard is not available in this environment.',
      denied: false,
    };
  }
  let text: string;
  try {
    text = await navigator.clipboard.readText();
  } catch (err) {
    // `NotAllowedError`: the browser/WebView refused the read (no permission or gesture).
    // (`DOMException` is not an `Error` subclass in every environment.)
    const record = (typeof err === 'object' && err !== null ? err : {}) as {
      readonly name?: unknown;
      readonly message?: unknown;
    };
    const denied = record.name === 'NotAllowedError';
    const reason = typeof record.message === 'string' ? record.message : String(err);
    return { kind: 'unavailable', reason, denied };
  }
  if (text.length === 0) {
    return { kind: 'empty' };
  }
  const byteLen = utf8ByteLength(text);
  const lineCount = countCompareLines(text);
  const exceeded = compareLimitExceeded('clipboard', byteLen, lineCount);
  if (exceeded) {
    throw new CompareLimitError(exceeded);
  }
  return { kind: 'text', text, byteLen, lineCount, eol: detectCompareEol(text) };
}
