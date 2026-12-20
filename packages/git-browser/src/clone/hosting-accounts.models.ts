import type { CloneSourceProvider } from './clone-repository.models';
import type {
  HostingFailureKind,
  VcsAccount,
  VcsAccountState,
  VcsAuthSource,
  VcsHostingProvider,
} from './git-hosting.api';

export const ACCOUNT_STATE_LABEL_KEYS: Readonly<Record<VcsAccountState, string>> = {
  ok: 'clone.hosting.accountState.ok',
  tokenInvalid: 'clone.hosting.accountState.tokenInvalid',
  cliUnavailable: 'clone.hosting.accountState.cliUnavailable',
  unreachable: 'clone.hosting.accountState.unreachable',
};

export const AUTH_SOURCE_LABEL_KEYS: Readonly<Record<VcsAuthSource, string>> = {
  cli: 'clone.hosting.authSource.cli',
  token: 'clone.hosting.authSource.token',
};

export const GITHUB_CLONE_SOURCE: CloneSourceProvider = {
  id: 'github',
  labelKey: 'clone.source.github',
  icon: 'github',
  order: 1,
};

export const GITHUB_ENTERPRISE_CLONE_SOURCE: CloneSourceProvider = {
  id: 'githubEnterprise',
  labelKey: 'clone.source.githubEnterprise',
  icon: 'github-enterprise',
  order: 2,
};

export const GITLAB_CLONE_SOURCE: CloneSourceProvider = {
  id: 'gitlab',
  labelKey: 'clone.source.gitlab',
  icon: 'gitlab',
  order: 3,
};

export function sourceIdToHostingProvider(sourceId: string): VcsHostingProvider | null {
  switch (sourceId) {
    case 'github':
      return 'github';
    case 'githubEnterprise':
      return 'githubEnterprise';
    case 'gitlab':
      return 'gitlab';
    default:
      return null;
  }
}

export function hostingProviderToSourceId(provider: VcsHostingProvider): string {
  switch (provider) {
    case 'github':
      return 'github';
    case 'githubEnterprise':
      return 'githubEnterprise';
    case 'gitlab':
      return 'gitlab';
  }
}

export function hostingProviderLabelKey(provider: VcsHostingProvider): string {
  switch (provider) {
    case 'github':
      return 'clone.source.github';
    case 'githubEnterprise':
      return 'clone.source.githubEnterprise';
    case 'gitlab':
      return 'clone.source.gitlab';
  }
}

export function hostingProviderIcon(
  provider: VcsHostingProvider,
): 'github' | 'github-enterprise' | 'gitlab' {
  switch (provider) {
    case 'github':
      return 'github';
    case 'githubEnterprise':
      return 'github-enterprise';
    case 'gitlab':
      return 'gitlab';
  }
}

/** Shows `host / username` for GHES and self-hosted GitLab, `username` for github.com/gitlab.com. */
export function accountDisplayLabel(account: VcsAccount): string {
  const showHost =
    account.provider === 'githubEnterprise' ||
    (account.provider === 'gitlab' && account.host.toLowerCase() !== 'gitlab.com');
  return showHost ? `${account.host} / ${account.username}` : account.username;
}

/** Up to two uppercase initials for the local avatar badge (never fetches remote images). */
export function accountInitials(account: VcsAccount): string {
  const source = (account.displayName?.trim() || account.username || '?').trim();
  const parts = source.split(/[\s._-]+/).filter((p) => p.length > 0);
  if (parts.length >= 2) {
    return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
  }
  return source.slice(0, 2).toUpperCase() || '?';
}

/** Strict loopback check (`localhost`, `127.0.0.0/8`, `::1`). */
export function isLoopbackHostname(hostname: string): boolean {
  const bare = hostname
    .trim()
    .toLowerCase()
    .replace(/^\[|\]$/g, '');
  if (bare === 'localhost' || bare === '::1') {
    return true;
  }
  const m = /^127\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/.exec(bare);
  return m !== null && Number(m[1]) <= 255 && Number(m[2]) <= 255 && Number(m[3]) <= 255;
}

/**
 * Derives the server URL to prefill when re-authenticating an account.
 * Preserves `http://` for loopback servers and any self-hosted base path
 * (stripping `/api/v3` or `/api/v4` and trailing slashes).
 */
export function accountServerUrlForLogin(account: VcsAccount): string | null {
  if (account.provider === 'github') {
    return null;
  }
  const rawBase = (account.apiBaseUrl ?? '').trim();
  if (rawBase) {
    try {
      const parsed = new URL(rawBase);
      let path = parsed.pathname.replace(/\/+$/, '');
      if (account.provider === 'githubEnterprise') {
        const expectedResidencyApi = `api.${account.host.toLowerCase()}`;
        if (parsed.hostname.toLowerCase() === expectedResidencyApi && !path) {
          return `${parsed.protocol}//${account.host}`;
        }
        path = path.replace(/\/api\/v3$/i, '').replace(/\/+$/, '');
      } else {
        path = path.replace(/\/api\/v4$/i, '').replace(/\/+$/, '');
      }
      return `${parsed.origin}${path}`;
    } catch {
      // Fall through to host fallback below.
    }
  }
  return `https://${account.host}`;
}

/** Builds a safe browser URL for generating a personal access token on the given host. */
export function tokenCreationUrlForProvider(
  provider: VcsHostingProvider,
  serverInput?: string | null,
): { readonly url: string; readonly hostLabel: string } | null {
  const raw = (serverInput ?? '').trim();
  let origin: string;
  let hostLabel: string;
  if (provider === 'github') {
    origin = 'https://github.com';
    hostLabel = 'github.com';
  } else {
    const candidate = raw || (provider === 'gitlab' ? 'https://gitlab.com' : '');
    if (!candidate) {
      return null;
    }
    const withScheme = /^[a-z][a-z0-9+.-]*:\/\//i.test(candidate)
      ? candidate
      : `https://${candidate}`;
    try {
      const parsed = new URL(withScheme);
      const isLoopback = isLoopbackHostname(parsed.hostname);
      if (parsed.protocol !== 'https:' && !(parsed.protocol === 'http:' && isLoopback)) {
        return null;
      }
      if (parsed.username || parsed.password) {
        return null;
      }
      const basePath = parsed.pathname.replace(/\/+$/, '');
      origin = `${parsed.origin}${basePath}`;
      hostLabel = parsed.host.toLowerCase();
    } catch {
      return null;
    }
  }
  const url =
    provider === 'gitlab'
      ? `${origin}/-/user_settings/personal_access_tokens?name=Dev%20Commander&scopes=read_api,read_repository`
      : `${origin}/settings/tokens/new?scopes=repo&description=Dev%20Commander`;
  return { url, hostLabel };
}

/** Extracts `scheme://host[:port]` from an HTTPS (or loopback HTTP) clone URL. */
export function extractServerOriginFromCloneUrl(rawUrl: string): string | null {
  const trimmed = rawUrl.trim();
  if (!/^https?:\/\//i.test(trimmed)) {
    return null;
  }
  try {
    const parsed = new URL(trimmed);
    const isLoopback = isLoopbackHostname(parsed.hostname);
    if (parsed.protocol !== 'https:' && !(parsed.protocol === 'http:' && isLoopback)) {
      return null;
    }
    return parsed.origin || null;
  } catch {
    return null;
  }
}

/** Extracts lowercase `host[:port]` from an HTTPS (or loopback HTTP) clone URL. */
export function extractHttpsHostFromCloneUrl(rawUrl: string): string | null {
  const origin = extractServerOriginFromCloneUrl(rawUrl);
  if (!origin) {
    return null;
  }
  try {
    return new URL(origin).host.toLowerCase() || null;
  } catch {
    return null;
  }
}

/** Returns connected accounts whose normalized `host` exactly matches the URL's host[:port]. */
export function matchAccountsForCloneUrl(
  rawUrl: string,
  accounts: readonly VcsAccount[],
): readonly VcsAccount[] {
  const host = extractHttpsHostFromCloneUrl(rawUrl);
  if (!host) {
    return [];
  }
  return accounts.filter((acc) => acc.host.toLowerCase() === host);
}

/** Best-effort provider guess when offering `Connect Account...` for an unauthenticated host. */
export function guessProviderForHost(host: string): VcsHostingProvider {
  const lower = host.trim().toLowerCase();
  if (lower === 'github.com') {
    return 'github';
  }
  if (lower === 'gitlab.com' || lower.includes('gitlab')) {
    return 'gitlab';
  }
  return 'githubEnterprise';
}

const HOSTING_FAILURE_KINDS: readonly HostingFailureKind[] = [
  'unauthorized',
  'insufficientScope',
  'ssoRequired',
  'rateLimited',
  'notFound',
  'validationFailed',
  'network',
  'invalidServerUrl',
  'other',
];

export interface HostingErrorInfo {
  readonly kind: HostingFailureKind | null;
  readonly messageKey: string | null;
  readonly detail: string;
  readonly rateLimitResetAt: number | null;
  readonly isRestrictedMode: boolean;
}

export function hostingErrorInfo(err: unknown): HostingErrorInfo {
  const rec = (err ?? {}) as {
    code?: unknown;
    messageKey?: unknown;
    params?: Record<string, unknown> | null;
    message?: unknown;
    cause?: {
      code?: unknown;
      messageKey?: unknown;
      params?: Record<string, unknown> | null;
      message?: unknown;
    };
  };
  const key =
    typeof rec.messageKey === 'string'
      ? rec.messageKey
      : typeof rec.cause?.messageKey === 'string'
        ? rec.cause.messageKey
        : null;
  const params = rec.params ?? rec.cause?.params ?? null;
  const detail =
    (typeof params?.['detail'] === 'string' ? params['detail'] : null) ??
    (typeof rec.cause?.message === 'string' ? rec.cause.message : null) ??
    (typeof rec.message === 'string' ? rec.message : String(err));
  const suffix = key?.startsWith('errors.hosting.') ? key.slice('errors.hosting.'.length) : null;
  const kind = HOSTING_FAILURE_KINDS.find((k) => k === suffix) ?? null;
  const rawReset = params?.['resetAt'];
  const parsedReset =
    typeof rawReset === 'number'
      ? rawReset
      : typeof rawReset === 'string' && /^\d+$/.test(rawReset)
        ? Number(rawReset)
        : null;
  const isRestrictedMode = key === 'errors.restrictedMode';
  return {
    kind,
    messageKey: key,
    detail,
    rateLimitResetAt: parsedReset && Number.isFinite(parsedReset) ? parsedReset : null,
    isRestrictedMode,
  };
}

export function formatRateLimitResetTime(epochSecs: number): string {
  try {
    const date = new Date(epochSecs * 1000);
    return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  } catch {
    return String(epochSecs);
  }
}
