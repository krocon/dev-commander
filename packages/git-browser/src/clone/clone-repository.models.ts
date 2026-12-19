import { InjectionToken } from '@angular/core';
import type { DcIconName } from '@dev-commander/ui-kit';
import type { CloneFailureKind } from './git-clone.api';
import {
  GITHUB_CLONE_SOURCE,
  GITHUB_ENTERPRISE_CLONE_SOURCE,
  GITLAB_CLONE_SOURCE,
} from './hosting-accounts.models';

/**
 * One entry of the `Clone Repository` sidebar. `034` registers `Repository URL`; `035` adds
 * GitHub, GitHub Enterprise and GitLab through the same multi token without touching the dialog.
 */
export interface CloneSourceProvider {
  readonly id: string;
  /** i18n key of the sidebar label. */
  readonly labelKey: string;
  readonly icon: DcIconName;
  /** Sort order in the sidebar. */
  readonly order: number;
}

export const REPOSITORY_URL_CLONE_SOURCE: CloneSourceProvider = {
  id: 'repositoryUrl',
  labelKey: 'clone.source.repositoryUrl',
  icon: 'git-branch',
  order: 0,
};

export const CLONE_SOURCE_PROVIDERS = new InjectionToken<readonly CloneSourceProvider[]>(
  'CLONE_SOURCE_PROVIDERS',
  {
    factory: () => [
      REPOSITORY_URL_CLONE_SOURCE,
      GITHUB_CLONE_SOURCE,
      GITHUB_ENTERPRISE_CLONE_SOURCE,
      GITLAB_CLONE_SOURCE,
    ],
  },
);

/** Entries kept in the URL history (same as Rust `MAX_CLONE_URL_HISTORY`). */
export const MAX_CLONE_URL_HISTORY = 20;
/** Largest shallow clone depth (same as Rust `MAX_CLONE_DEPTH`). */
export const MAX_CLONE_DEPTH = 1_000_000;

/** Trims a pasted URL and drops an accidentally copied `git clone ` in front of it. */
export function normalizeCloneUrlInput(raw: string): string {
  let url = raw.trim();
  const prefix = /^git\s+clone\s+/i;
  while (prefix.test(url)) {
    url = url.replace(prefix, '').trim();
  }
  return url;
}

/** Removes `user:password@` / `token@` from HTTP(S) URLs (history and display never show it). */
export function stripUrlCredentials(url: string): string {
  return url.replace(/^(https?:\/\/)[^/@\s]+@/i, '$1');
}

/** Newest first, credentials removed, duplicates and empty entries dropped, at most 20. */
export function normalizeCloneHistory(urls: readonly string[]): string[] {
  const out: string[] = [];
  for (const raw of urls) {
    const url = stripUrlCredentials(raw.trim());
    if (url && !out.includes(url)) {
      out.push(url);
    }
    if (out.length === MAX_CLONE_URL_HISTORY) {
      break;
    }
  }
  return out;
}

/** `null` when the depth field holds a whole number from 1 to `MAX_CLONE_DEPTH`. */
export function shallowDepthError(raw: string): string | null {
  const text = raw.trim();
  if (!/^\d+$/.test(text)) {
    return 'clone.shallow.invalid';
  }
  const value = Number(text);
  return value >= 1 && value <= MAX_CLONE_DEPTH ? null : 'clone.shallow.invalid';
}

const FAILURE_KINDS: readonly CloneFailureKind[] = [
  'authenticationFailed',
  'hostKeyVerificationFailed',
  'repositoryNotFound',
  'networkUnreachable',
  'destinationNotEmpty',
  'invalidUrl',
  'gitNotInstalled',
  'cancelled',
  'other',
];

/** Why a folder was left behind (`params.leftoverReason` from Rust). */
const LEFTOVER_KEYS: Record<string, string> = {
  changed: 'clone.leftover.changed',
  foreign: 'clone.leftover.foreign',
  failed: 'clone.leftover.failed',
  changedAfterGitCleanup: 'clone.leftover.changedAfterGitCleanup',
};

export interface CloneErrorInfo {
  /** Failure class when the backend reported one (`errors.clone.<kind>`). */
  readonly kind: CloneFailureKind | null;
  /** i18n key the backend reported (also for validation and trust errors). */
  readonly messageKey: string | null;
  /** Git's message (redacted by the backend) or the plain error text. */
  readonly detail: string;
  /** Folder the cleanup left behind instead of deleting it, and why (i18n key). */
  readonly leftover: { readonly path: string; readonly key: string } | null;
  /** True when the failed clone used a saved hosting account's token. */
  readonly authUsed: boolean;
  /** Host[:port] associated with the failed HTTPS clone, when known. */
  readonly host: string | null;
}

/** Reads kind, key and detail from a backend error (structured IPC error or plain `Error`). */
export function cloneErrorInfo(err: unknown): CloneErrorInfo {
  const rec = (err ?? {}) as {
    messageKey?: unknown;
    params?: Record<string, unknown> | null;
    message?: unknown;
    cause?: { messageKey?: unknown; params?: Record<string, unknown> | null; message?: unknown };
  };
  const key =
    typeof rec.messageKey === 'string'
      ? rec.messageKey
      : typeof rec.cause?.messageKey === 'string'
        ? rec.cause.messageKey
        : null;
  const params = rec.params ?? rec.cause?.params ?? null;
  const fromParams = typeof params?.['detail'] === 'string' ? params['detail'] : null;
  const fromCause = typeof rec.cause?.message === 'string' ? rec.cause.message : null;
  const plain = typeof rec.message === 'string' ? rec.message : String(err);
  const suffix = key?.startsWith('errors.clone.') ? key.slice('errors.clone.'.length) : null;
  const kind = FAILURE_KINDS.find((k) => k === suffix) ?? null;
  const leftoverPath = typeof params?.['leftover'] === 'string' ? params['leftover'] : null;
  const leftover = leftoverPath
    ? {
        path: leftoverPath,
        key: LEFTOVER_KEYS[String(params?.['leftoverReason'])] ?? LEFTOVER_KEYS['failed'],
      }
    : null;
  const authUsed = params?.['authUsed'] === 'true' || params?.['authUsed'] === true;
  const host =
    typeof params?.['host'] === 'string' && params['host'].trim() ? params['host'].trim() : null;
  const detail = fromParams ?? fromCause ?? plain;
  return { kind, messageKey: key, detail, leftover, authUsed, host };
}

let cloneSeq = 0;

/** Unique id of one clone run (`[A-Za-z0-9_-]`, as the backend requires). */
export function newCloneId(): string {
  cloneSeq += 1;
  return `clone-${Date.now().toString(36)}-${cloneSeq}`;
}
