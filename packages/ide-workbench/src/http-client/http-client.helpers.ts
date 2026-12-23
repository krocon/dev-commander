import {
  HttpAuthConfig,
  HttpHeader,
  HttpMethod,
  HttpQueryParam,
  HttpRequestDraft,
  HttpResponseData,
} from './http-client.models';

export type HttpPresetId = 'login' | 'projects' | 'graphql';

export const VALID_METHODS: ReadonlySet<string> = new Set<HttpMethod>([
  'GET',
  'POST',
  'PUT',
  'PATCH',
  'DELETE',
  'HEAD',
  'OPTIONS',
  'GRAPHQL',
]);

const SENSITIVE_HEADER_NAMES: ReadonlySet<string> = new Set<string>([
  'authorization',
  'proxy-authorization',
  'cookie',
  'set-cookie',
  'x-api-key',
  'api-key',
  'x-auth-token',
]);

export const REDACTED_VALUE = '***REDACTED***';

export function createEmptyAuthConfig(): HttpAuthConfig {
  return {
    kind: 'none',
    bearerToken: '',
    username: '',
    password: '',
    apiKeyName: 'X-Api-Key',
    apiKeyValue: '',
    apiKeyIn: 'header',
  };
}

export function createPresetDraft(preset: HttpPresetId): HttpRequestDraft {
  switch (preset) {
    case 'login':
      return {
        id: 'preset-login',
        name: 'login',
        title: 'Authenticate Session',
        method: 'POST',
        url: '{{baseUrl}}/auth/login',
        queryParams: [],
        headers: [
          { name: 'Content-Type', value: 'application/json', enabled: true },
          { name: 'Accept', value: 'application/json', enabled: true },
        ],
        auth: createEmptyAuthConfig(),
        bodyMode: 'json',
        body: JSON.stringify(
          {
            email: 'dev@devcommander.local',
            apiKey: '{{apiKey}}',
          },
          null,
          2,
        ),
        graphqlVariables: '',
        assertions: [
          'status == 200',
          'body.token exists',
          'body.user.role == maintainer',
          'timing.totalMs < 500',
        ],
        noRedirect: false,
        timeoutMs: 10_000,
      };
    case 'projects':
      return {
        id: 'preset-projects',
        name: 'listProjects',
        title: 'List Workspace Projects',
        method: 'GET',
        url: '{{baseUrl}}/projects?limit=10',
        queryParams: [{ key: 'limit', value: '10', enabled: true }],
        headers: [
          { name: 'Accept', value: 'application/json', enabled: true },
          { name: 'X-Api-Version', value: '{{apiVersion}}', enabled: true },
        ],
        auth: {
          ...createEmptyAuthConfig(),
          kind: 'bearer',
          bearerToken: '{{login.response.body.token}}',
        },
        bodyMode: 'none',
        body: '',
        graphqlVariables: '',
        assertions: [
          'status == 200',
          'body.items.length > 0',
          'header.Content-Type contains application/json',
        ],
        noRedirect: false,
        timeoutMs: 10_000,
      };
    case 'graphql':
      return {
        id: 'preset-graphql',
        name: 'workspaceSummary',
        title: 'Workspace GraphQL Query',
        method: 'GRAPHQL',
        url: '{{graphqlUrl}}',
        queryParams: [],
        headers: [
          { name: 'Content-Type', value: 'application/json', enabled: true },
          { name: 'Accept', value: 'application/json', enabled: true },
        ],
        auth: {
          ...createEmptyAuthConfig(),
          kind: 'bearer',
          bearerToken: '{{login.response.body.token}}',
        },
        bodyMode: 'graphql',
        body: [
          'query WorkspaceSummary($includeCrates: Boolean!) {',
          '  workspace {',
          '    name',
          '    version',
          '    cratesCount @include(if: $includeCrates)',
          '    packages',
          '  }',
          '}',
        ].join('\n'),
        graphqlVariables: JSON.stringify({ includeCrates: true }, null, 2),
        assertions: ['status == 200', 'body.data.workspace.name == dev-commander'],
        noRedirect: false,
        timeoutMs: 10_000,
      };
  }
}

export function createDefaultHttpRequestDraft(): HttpRequestDraft {
  return createPresetDraft('projects');
}

export function createEmptyHttpRequestDraft(): HttpRequestDraft {
  return {
    id: 'draft-empty',
    name: 'request',
    title: 'New HTTP Request',
    method: 'GET',
    url: '',
    queryParams: [],
    headers: [{ name: 'Accept', value: 'application/json', enabled: true }],
    auth: createEmptyAuthConfig(),
    bodyMode: 'none',
    body: '',
    graphqlVariables: '',
    assertions: [],
    noRedirect: false,
    timeoutMs: 10_000,
  };
}

export function formatHttpBytes(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KiB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
}

export function formatJsonIfValid(body: string): {
  readonly formatted: string;
  readonly isJson: boolean;
} {
  const trimmed = body.trim();
  if (!trimmed) {
    return { formatted: '', isJson: false };
  }
  if (
    (trimmed.startsWith('{') && trimmed.endsWith('}')) ||
    (trimmed.startsWith('[') && trimmed.endsWith(']'))
  ) {
    try {
      const parsed: unknown = JSON.parse(trimmed);
      return { formatted: JSON.stringify(parsed, null, 2), isJson: true };
    } catch {
      return { formatted: body, isJson: false };
    }
  }
  return { formatted: body, isJson: false };
}

export function isSensitiveHeader(name: string): boolean {
  return SENSITIVE_HEADER_NAMES.has(name.trim().toLowerCase());
}

export function redactSensitiveHeaders(headers: readonly HttpHeader[]): readonly HttpHeader[] {
  return headers.map((header) =>
    isSensitiveHeader(header.name) ? { ...header, value: REDACTED_VALUE } : header,
  );
}

export function encodeBase64Utf8(input: string): string {
  const bytes = new TextEncoder().encode(input);
  let binary = '';
  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }
  if (typeof btoa === 'function') {
    return btoa(binary);
  }
  return input;
}

export function utf8ByteLength(value: string): number {
  return new TextEncoder().encode(value).length;
}

export function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

export function resolveJsonPath(root: unknown, rawPath: string): unknown {
  let cleaned = rawPath.trim();
  if (cleaned.startsWith('$.')) {
    cleaned = cleaned.slice(2);
  } else if (cleaned === '$') {
    return root;
  }
  if (!cleaned) {
    return root;
  }

  const tokens: string[] = [];
  const tokenRegex = /([^.[\]]+)|\[(?:'([^']*)'|"([^"]*)"|(\d+))\]/g;
  let match = tokenRegex.exec(cleaned);
  while (match !== null) {
    const token = match[1] ?? match[2] ?? match[3] ?? match[4];
    if (token !== undefined) {
      tokens.push(token);
    }
    match = tokenRegex.exec(cleaned);
  }

  let current: unknown = root;
  for (const segment of tokens) {
    if (current === null || current === undefined) {
      return undefined;
    }
    if (Array.isArray(current)) {
      if (segment === 'length') {
        current = current.length;
        continue;
      }
      const idx = Number.parseInt(segment, 10);
      if (Number.isNaN(idx) || idx < 0 || idx >= current.length) {
        return undefined;
      }
      current = current[idx];
      continue;
    }
    if (typeof current === 'string' && segment === 'length') {
      current = current.length;
      continue;
    }
    if (isRecord(current)) {
      if (Object.prototype.hasOwnProperty.call(current, segment)) {
        current = current[segment];
      } else {
        return undefined;
      }
      continue;
    }
    return undefined;
  }
  return current;
}

export function valueToInterpolationString(value: unknown): string {
  if (value === undefined || value === null) {
    return '';
  }
  if (typeof value === 'string') {
    return value;
  }
  if (typeof value === 'number' || typeof value === 'boolean') {
    return String(value);
  }
  return JSON.stringify(value);
}

function generateDeterministicUuid(seedCounter: number): string {
  const hex = seedCounter.toString(16).padStart(12, '0');
  return `7b3d9f10-4c2a-48b1-9e0d-${hex}`;
}

export function interpolateVariables(
  template: string,
  variables: Readonly<Record<string, string>>,
  chainedResponses: ReadonlyMap<string, HttpResponseData>,
  dynamicCounter = 1,
): string {
  if (!template.includes('{{')) {
    return template;
  }

  let current = template;
  for (let pass = 0; pass < 8; pass += 1) {
    let changed = false;
    const next = current.replace(/\{\{\s*([^{}]+?)\s*\}\}/g, (fullMatch, exprRaw: string) => {
      const expr = exprRaw.trim();

      if (expr === '$uuid' || expr === '$guid') {
        changed = true;
        return generateDeterministicUuid(dynamicCounter + pass);
      }
      if (expr === '$timestamp') {
        changed = true;
        return String(Math.floor(Date.now() / 1000));
      }
      if (expr === '$isoTimestamp') {
        changed = true;
        return new Date().toISOString();
      }
      if (expr === '$randomInt') {
        changed = true;
        return String(((dynamicCounter * 7919) % 900) + 100);
      }

      const chainMatch = /^([A-Za-z0-9_-]+)\.response\.(status|body\.(.+)|headers\.(.+))$/.exec(
        expr,
      );
      if (chainMatch) {
        const reqName = chainMatch[1];
        const target = chainMatch[2];
        const bodyPath = chainMatch[3];
        const headerName = chainMatch[4];
        const chained = reqName ? chainedResponses.get(reqName) : undefined;
        if (!chained) {
          return fullMatch;
        }
        if (target === 'status') {
          changed = true;
          return String(chained.status);
        }
        if (headerName) {
          const matchedHeader = chained.headers.find(
            (h) => h.name.toLowerCase() === headerName.toLowerCase(),
          );
          if (matchedHeader) {
            changed = true;
            return matchedHeader.value;
          }
          return fullMatch;
        }
        if (bodyPath) {
          try {
            const parsed: unknown = JSON.parse(chained.body);
            const resolved = resolveJsonPath(parsed, bodyPath);
            if (resolved !== undefined) {
              changed = true;
              return valueToInterpolationString(resolved);
            }
          } catch {
            return fullMatch;
          }
        }
        return fullMatch;
      }

      if (Object.prototype.hasOwnProperty.call(variables, expr)) {
        const resolved = variables[expr];
        if (resolved !== undefined) {
          changed = true;
          return resolved;
        }
      }

      return fullMatch;
    });

    current = next;
    if (!changed || !current.includes('{{')) {
      break;
    }
  }

  return current;
}

export function extractInlineQueryParams(url: string): HttpQueryParam[] {
  const qIndex = url.indexOf('?');
  if (qIndex < 0) {
    return [];
  }
  const hashIndex = url.indexOf('#', qIndex);
  const querySlice = hashIndex >= 0 ? url.slice(qIndex + 1, hashIndex) : url.slice(qIndex + 1);
  if (!querySlice) {
    return [];
  }
  const params: HttpQueryParam[] = [];
  for (const part of querySlice.split('&')) {
    if (!part) {
      continue;
    }
    const eqIdx = part.indexOf('=');
    if (eqIdx < 0) {
      params.push({ key: part, value: '', enabled: true });
    } else {
      params.push({ key: part.slice(0, eqIdx), value: part.slice(eqIdx + 1), enabled: true });
    }
  }
  return params;
}
