import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';
import {
  CodeSnippetLanguage,
  HttpAssertionResult,
  HttpAuthConfig,
  HttpBodyMode,
  HttpCompareResponsesEvent,
  HttpCookie,
  HttpDocument,
  HttpEnvironment,
  HttpExecutionOptions,
  HttpHeader,
  HttpHistoryEntry,
  HttpMethod,
  HttpQueryParam,
  HttpRequestBlock,
  HttpRequestDraft,
  HttpResponseData,
  HttpTimingBreakdown,
} from './http-client.models';

export interface HttpClientBackendApi {
  readonly isBrowserFake?: boolean;
  parseDocument(content: string): Promise<HttpDocument>;
  listEnvironments(baseDir?: string | null): Promise<readonly HttpEnvironment[]>;
  executeRequest(
    draft: HttpRequestDraft,
    options?: Partial<HttpExecutionOptions>,
  ): Promise<HttpResponseData>;
  importCurl(curlCommand: string): Promise<HttpRequestDraft>;
  generateSnippet(
    draft: HttpRequestDraft,
    language: CodeSnippetLanguage,
    environment?: string | null,
  ): Promise<string>;
  listHistory(): Promise<readonly HttpHistoryEntry[]>;
  clearHistory(): Promise<void>;
}

export const HTTP_CLIENT_BACKEND_API = new InjectionToken<HttpClientBackendApi>(
  'DC_HTTP_CLIENT_BACKEND_API',
);

export type HttpPresetId = 'login' | 'projects' | 'graphql';

const VALID_METHODS: ReadonlySet<string> = new Set<HttpMethod>([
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

const REDACTED_VALUE = '***REDACTED***';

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

function encodeBase64Utf8(input: string): string {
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

function utf8ByteLength(value: string): number {
  return new TextEncoder().encode(value).length;
}

function isRecord(value: unknown): value is Record<string, unknown> {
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

function valueToInterpolationString(value: unknown): string {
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

function parseTimeoutDirective(rawValue: string): number | null {
  const trimmed = rawValue.trim().toLowerCase();
  const match = /^(\d+)(ms|s|m)?$/.exec(trimmed);
  if (!match) {
    return null;
  }
  const amount = Number.parseInt(match[1] ?? '', 10);
  if (Number.isNaN(amount)) {
    return null;
  }
  const unit = match[2] ?? 'ms';
  if (unit === 's') {
    return amount * 1000;
  }
  if (unit === 'm') {
    return amount * 60_000;
  }
  return amount;
}

function extractInlineQueryParams(url: string): HttpQueryParam[] {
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

/**
 * Parses a WebStorm / Visual Studio compatible `.http` or `.rest` document into variables and
 * request blocks with exact 1-based line spans.
 */
export function parseHttpFile(content: string): HttpDocument {
  const lines = content.replace(/\r\n/g, '\n').replace(/\r/g, '\n').split('\n');
  const variables: Record<string, string> = {};
  const requests: HttpRequestBlock[] = [];
  const warnings: string[] = [];

  interface BlockBuilder {
    name: string | null;
    title: string | null;
    method: HttpMethod | null;
    url: string;
    httpVersion: string | null;
    queryParams: HttpQueryParam[];
    headers: HttpHeader[];
    bodyLines: string[];
    bodyFile: string | null;
    bodyFileInterpolate: boolean;
    outputFile: string | null;
    outputOverwrite: boolean;
    noRedirect: boolean;
    timeoutMs: number | null;
    assertions: string[];
    startLine: number;
    endLine: number;
    phase: 'preamble' | 'headers' | 'body';
  }

  const createBuilder = (title: string | null): BlockBuilder => ({
    name: null,
    title,
    method: null,
    url: '',
    httpVersion: null,
    queryParams: [],
    headers: [],
    bodyLines: [],
    bodyFile: null,
    bodyFileInterpolate: false,
    outputFile: null,
    outputOverwrite: false,
    noRedirect: false,
    timeoutMs: null,
    assertions: [],
    startLine: 1,
    endLine: 1,
    phase: 'preamble',
  });

  let current = createBuilder(null);

  const flushCurrent = (): void => {
    if (!current.method || !current.url) {
      return;
    }

    let body: string | null = null;
    let graphqlVariables: string | null = null;

    if (current.bodyLines.length > 0) {
      const trimmedEnd = [...current.bodyLines];
      while (trimmedEnd.length > 0 && trimmedEnd[trimmedEnd.length - 1]?.trim() === '') {
        trimmedEnd.pop();
      }

      if (current.method === 'GRAPHQL') {
        const blankIdx = trimmedEnd.findIndex((l) => l.trim() === '');
        if (blankIdx >= 0) {
          const queryPart = trimmedEnd.slice(0, blankIdx).join('\n').trim();
          const varsPart = trimmedEnd
            .slice(blankIdx + 1)
            .join('\n')
            .trim();
          body = queryPart || null;
          graphqlVariables = varsPart || null;
        } else {
          body = trimmedEnd.join('\n').trim() || null;
        }
      } else {
        body = trimmedEnd.join('\n');
      }
    }

    requests.push({
      index: requests.length,
      name: current.name,
      title: current.title,
      method: current.method,
      url: current.url,
      httpVersion: current.httpVersion,
      queryParams:
        current.queryParams.length > 0
          ? current.queryParams
          : extractInlineQueryParams(current.url),
      headers: current.headers,
      body,
      graphqlVariables,
      bodyFile: current.bodyFile,
      bodyFileInterpolate: current.bodyFileInterpolate,
      outputFile: current.outputFile,
      outputOverwrite: current.outputOverwrite,
      noRedirect: current.noRedirect,
      timeoutMs: current.timeoutMs,
      assertions: current.assertions,
      startLine: current.startLine,
      endLine: current.endLine,
    });
  };

  for (let i = 0; i < lines.length; i += 1) {
    const lineNo = i + 1;
    const rawLine = lines[i] ?? '';
    const trimmed = rawLine.trim();

    if (trimmed.startsWith('###')) {
      flushCurrent();
      const titleText = trimmed.slice(3).trim();
      current = createBuilder(titleText || null);
      continue;
    }

    if (current.phase === 'preamble') {
      if (!trimmed) {
        continue;
      }

      const varMatch = /^@([A-Za-z0-9_.-]+)\s*=\s*(.*)$/.exec(trimmed);
      if (varMatch) {
        const key = varMatch[1];
        const value = varMatch[2] ?? '';
        if (key) {
          variables[key] = value.trim();
        }
        continue;
      }

      if (trimmed.startsWith('#') || trimmed.startsWith('//')) {
        const commentBody = trimmed.replace(/^(?:#|\/\/)\s*/, '');
        if (commentBody.startsWith('@name ')) {
          current.name = commentBody.slice(6).trim() || null;
        } else if (commentBody === '@no-redirect') {
          current.noRedirect = true;
        } else if (commentBody.startsWith('@timeout ')) {
          current.timeoutMs = parseTimeoutDirective(commentBody.slice(9));
        } else if (commentBody.startsWith('@assert ')) {
          const assertion = commentBody.slice(8).trim();
          if (assertion) {
            current.assertions.push(assertion);
          }
        }
        continue;
      }

      const parts = trimmed.split(/\s+/);
      const firstToken = (parts[0] ?? '').toUpperCase();
      if (VALID_METHODS.has(firstToken) && parts.length >= 2) {
        current.method = firstToken as HttpMethod;
        current.url = parts[1] ?? '';
        current.httpVersion = parts[2] ?? null;
      } else if (/^(?:https?:\/\/|\{\{)/i.test(trimmed)) {
        current.method = 'GET';
        current.url = parts[0] ?? trimmed;
        current.httpVersion = parts[1] ?? null;
      } else {
        warnings.push(`Line ${lineNo}: ignored unrecognized preamble line "${trimmed}"`);
        continue;
      }
      current.startLine = lineNo;
      current.endLine = lineNo;
      current.phase = 'headers';
      continue;
    }

    if (current.phase === 'headers') {
      if (!trimmed) {
        current.phase = 'body';
        continue;
      }

      if (trimmed.startsWith('?') || trimmed.startsWith('&')) {
        current.url += trimmed;
        current.queryParams = extractInlineQueryParams(current.url);
        current.endLine = lineNo;
        continue;
      }

      if (trimmed.startsWith('#') || trimmed.startsWith('//')) {
        continue;
      }

      const colonIdx = rawLine.indexOf(':');
      if (colonIdx > 0) {
        const name = rawLine.slice(0, colonIdx).trim();
        const value = rawLine.slice(colonIdx + 1).trim();
        current.headers.push({ name, value, enabled: true });
        current.endLine = lineNo;
      } else {
        warnings.push(`Line ${lineNo}: malformed header "${trimmed}"`);
      }
      continue;
    }

    if (trimmed.startsWith('<@ ')) {
      current.bodyFile = trimmed.slice(3).trim();
      current.bodyFileInterpolate = true;
      current.endLine = lineNo;
      continue;
    }
    if (trimmed.startsWith('< ')) {
      current.bodyFile = trimmed.slice(2).trim();
      current.bodyFileInterpolate = false;
      current.endLine = lineNo;
      continue;
    }
    if (trimmed.startsWith('>>! ')) {
      current.outputFile = trimmed.slice(4).trim();
      current.outputOverwrite = true;
      current.endLine = lineNo;
      continue;
    }
    if (trimmed.startsWith('>> ')) {
      current.outputFile = trimmed.slice(3).trim();
      current.outputOverwrite = false;
      current.endLine = lineNo;
      continue;
    }

    current.bodyLines.push(rawLine);
    if (trimmed) {
      current.endLine = lineNo;
    }
  }

  flushCurrent();

  return {
    variables,
    requests,
    warnings,
  };
}

function resolveAssertionSubject(
  subject: string,
  response: Pick<HttpResponseData, 'status' | 'headers' | 'body' | 'timing' | 'totalSizeBytes'>,
  parsedJson: unknown,
  hasJson: boolean,
): { readonly exists: boolean; readonly value: unknown } {
  const s = subject.trim();
  if (s === 'status') {
    return { exists: true, value: response.status };
  }
  if (s === 'size' || s === 'totalSizeBytes') {
    return { exists: true, value: response.totalSizeBytes };
  }
  if (s.startsWith('timing.')) {
    const field = s.slice('timing.'.length);
    const map: Readonly<Record<string, number>> = {
      dnsMs: response.timing.dnsMs,
      connectMs: response.timing.connectMs,
      tlsMs: response.timing.tlsMs,
      ttfbMs: response.timing.ttfbMs,
      transferMs: response.timing.transferMs,
      totalMs: response.timing.totalMs,
    };
    const found = map[field];
    return found !== undefined
      ? { exists: true, value: found }
      : { exists: false, value: undefined };
  }
  if (s.startsWith('header.')) {
    const name = s.slice('header.'.length).toLowerCase();
    const header = response.headers.find((h) => h.name.toLowerCase() === name);
    return header ? { exists: true, value: header.value } : { exists: false, value: undefined };
  }
  if (s === 'body') {
    return { exists: response.body.length > 0, value: response.body };
  }
  if (s.startsWith('body.') || s.startsWith('$.')) {
    if (!hasJson) {
      return { exists: false, value: undefined };
    }
    const path = s.startsWith('body.') ? s.slice('body.'.length) : s.slice(2);
    const val = resolveJsonPath(parsedJson, path);
    return val !== undefined ? { exists: true, value: val } : { exists: false, value: undefined };
  }
  return { exists: false, value: undefined };
}

function stripOuterQuotes(value: string): string {
  const trimmed = value.trim();
  if (
    (trimmed.startsWith('"') && trimmed.endsWith('"')) ||
    (trimmed.startsWith("'") && trimmed.endsWith("'"))
  ) {
    return trimmed.slice(1, -1);
  }
  return trimmed;
}

export function evaluateHttpAssertions(
  assertions: readonly string[],
  response: Pick<HttpResponseData, 'status' | 'headers' | 'body' | 'timing' | 'totalSizeBytes'>,
): readonly HttpAssertionResult[] {
  let parsedJson: unknown = undefined;
  let hasJson = false;
  try {
    parsedJson = JSON.parse(response.body);
    hasJson = true;
  } catch {
    hasJson = false;
  }

  return assertions
    .map((expr) => expr.trim())
    .filter((expr) => expr.length > 0)
    .map((expression) => {
      const existsMatch = /^(.+?)\s+exists$/i.exec(expression);
      if (existsMatch) {
        const subject = existsMatch[1] ?? '';
        const resolved = resolveAssertionSubject(subject, response, parsedJson, hasJson);
        const passed = resolved.exists && resolved.value !== null && resolved.value !== '';
        const actual = resolved.exists ? valueToInterpolationString(resolved.value) : '<missing>';
        return {
          expression,
          passed,
          actual,
          expected: 'exists',
          message: passed ? `${subject} exists` : `Expected ${subject} to exist`,
        };
      }

      const opMatch = /^(.+?)\s+(==|!=|>=|<=|>|<|not\s+contains|contains|matches)\s+(.+)$/i.exec(
        expression,
      );
      if (!opMatch) {
        return {
          expression,
          passed: false,
          actual: '<invalid>',
          expected: '<syntax>',
          message: `Unsupported assertion syntax: "${expression}"`,
        };
      }

      const subject = (opMatch[1] ?? '').trim();
      const operator = (opMatch[2] ?? '').trim().toLowerCase().replace(/\s+/g, ' ');
      const expected = stripOuterQuotes(opMatch[3] ?? '');
      const resolved = resolveAssertionSubject(subject, response, parsedJson, hasJson);
      const actual = resolved.exists ? valueToInterpolationString(resolved.value) : '<missing>';

      let passed = false;
      if (resolved.exists) {
        const actualNum = Number(actual);
        const expectedNum = Number(expected);
        const bothNumeric =
          actual.trim() !== '' &&
          expected.trim() !== '' &&
          !Number.isNaN(actualNum) &&
          !Number.isNaN(expectedNum);

        switch (operator) {
          case '==':
            passed = bothNumeric ? actualNum === expectedNum : actual === expected;
            break;
          case '!=':
            passed = bothNumeric ? actualNum !== expectedNum : actual !== expected;
            break;
          case '>':
            passed = bothNumeric && actualNum > expectedNum;
            break;
          case '>=':
            passed = bothNumeric && actualNum >= expectedNum;
            break;
          case '<':
            passed = bothNumeric && actualNum < expectedNum;
            break;
          case '<=':
            passed = bothNumeric && actualNum <= expectedNum;
            break;
          case 'contains':
            passed = actual.toLowerCase().includes(expected.toLowerCase());
            break;
          case 'not contains':
            passed = !actual.toLowerCase().includes(expected.toLowerCase());
            break;
          case 'matches':
            try {
              passed = new RegExp(expected).test(actual);
            } catch {
              passed = false;
            }
            break;
          default:
            passed = false;
            break;
        }
      }

      return {
        expression,
        passed,
        actual,
        expected,
        message: passed
          ? `${subject} ${operator} ${expected}`
          : `Expected ${subject} ${operator} "${expected}", got "${actual}"`,
      };
    });
}

function tokenizeShellCommand(rawCommand: string): string[] {
  const normalized = rawCommand.replace(/\\\r?\n/g, ' ').trim();
  const tokens: string[] = [];
  let current = '';
  let inSingle = false;
  let inDouble = false;
  let tokenStarted = false;

  for (let i = 0; i < normalized.length; i += 1) {
    const ch = normalized[i] ?? '';
    if (inSingle) {
      if (ch === "'") {
        inSingle = false;
      } else {
        current += ch;
      }
      continue;
    }
    if (inDouble) {
      if (ch === '\\' && i + 1 < normalized.length) {
        current += normalized[i + 1] ?? '';
        i += 1;
      } else if (ch === '"') {
        inDouble = false;
      } else {
        current += ch;
      }
      continue;
    }
    if (ch === "'" && !inDouble) {
      inSingle = true;
      tokenStarted = true;
      continue;
    }
    if (ch === '"' && !inSingle) {
      inDouble = true;
      tokenStarted = true;
      continue;
    }
    if (ch === '\\' && i + 1 < normalized.length) {
      current += normalized[i + 1] ?? '';
      tokenStarted = true;
      i += 1;
      continue;
    }
    if (/\s/.test(ch)) {
      if (tokenStarted) {
        tokens.push(current);
        current = '';
        tokenStarted = false;
      }
      continue;
    }
    current += ch;
    tokenStarted = true;
  }

  if (tokenStarted) {
    tokens.push(current);
  }
  return tokens;
}

export function parseCurlCommand(curlCommand: string): HttpRequestDraft {
  const tokens = tokenizeShellCommand(curlCommand);
  if (tokens.length === 0) {
    throw new Error('Paste a cURL command starting with "curl ..."');
  }

  let idx = tokens[0]?.toLowerCase() === 'curl' ? 1 : 0;
  let method: HttpMethod | null = null;
  let url = '';
  const headers: HttpHeader[] = [];
  const dataParts: string[] = [];
  let auth: HttpAuthConfig = createEmptyAuthConfig();
  let forceGet = false;
  let timeoutMs: number | null = null;

  while (idx < tokens.length) {
    const tok = tokens[idx] ?? '';
    const next = tokens[idx + 1];

    if ((tok === '-X' || tok === '--request') && next !== undefined) {
      const upper = next.toUpperCase();
      if (VALID_METHODS.has(upper)) {
        method = upper as HttpMethod;
      }
      idx += 2;
      continue;
    }

    if ((tok === '-H' || tok === '--header') && next !== undefined) {
      const colonIdx = next.indexOf(':');
      if (colonIdx > 0) {
        const name = next.slice(0, colonIdx).trim();
        const value = next.slice(colonIdx + 1).trim();
        if (name.toLowerCase() === 'authorization' && value.toLowerCase().startsWith('bearer ')) {
          auth = {
            ...auth,
            kind: 'bearer',
            bearerToken: value.slice(7).trim(),
          };
        } else {
          headers.push({ name, value, enabled: true });
        }
      }
      idx += 2;
      continue;
    }

    if (
      (tok === '-d' ||
        tok === '--data' ||
        tok === '--data-raw' ||
        tok === '--data-binary' ||
        tok === '--data-urlencode') &&
      next !== undefined
    ) {
      dataParts.push(next);
      idx += 2;
      continue;
    }

    if ((tok === '-u' || tok === '--user') && next !== undefined) {
      const colonIdx = next.indexOf(':');
      const username = colonIdx >= 0 ? next.slice(0, colonIdx) : next;
      const password = colonIdx >= 0 ? next.slice(colonIdx + 1) : '';
      auth = {
        ...auth,
        kind: 'basic',
        username,
        password,
      };
      idx += 2;
      continue;
    }

    if ((tok === '-A' || tok === '--user-agent') && next !== undefined) {
      headers.push({ name: 'User-Agent', value: next, enabled: true });
      idx += 2;
      continue;
    }

    if ((tok === '-b' || tok === '--cookie') && next !== undefined) {
      headers.push({ name: 'Cookie', value: next, enabled: true });
      idx += 2;
      continue;
    }

    if ((tok === '-m' || tok === '--max-time') && next !== undefined) {
      const secs = Number.parseFloat(next);
      if (!Number.isNaN(secs) && secs > 0) {
        timeoutMs = Math.round(secs * 1000);
      }
      idx += 2;
      continue;
    }

    if (tok === '--url' && next !== undefined) {
      url = next;
      idx += 2;
      continue;
    }

    if (tok === '-G' || tok === '--get') {
      forceGet = true;
      idx += 1;
      continue;
    }

    if (tok === '-I' || tok === '--head') {
      method = 'HEAD';
      idx += 1;
      continue;
    }

    if (!tok.startsWith('-') && !url) {
      url = tok;
      idx += 1;
      continue;
    }

    idx += 1;
  }

  if (!url) {
    throw new Error('Could not find a target URL in the cURL command.');
  }

  let body = dataParts.join('&');
  if (forceGet && body) {
    url += (url.includes('?') ? '&' : '?') + body;
    body = '';
  }

  const resolvedMethod: HttpMethod = forceGet
    ? 'GET'
    : (method ?? (body.length > 0 ? 'POST' : 'GET'));

  const contentType = headers
    .find((h) => h.name.toLowerCase() === 'content-type')
    ?.value.toLowerCase();

  let bodyMode: HttpBodyMode = 'none';
  if (body.length > 0) {
    if (
      contentType?.includes('json') ||
      body.trim().startsWith('{') ||
      body.trim().startsWith('[')
    ) {
      bodyMode = 'json';
    } else if (contentType?.includes('x-www-form-urlencoded')) {
      bodyMode = 'form';
    } else {
      bodyMode = 'raw';
    }
  }

  return {
    id: `curl-${Date.now()}`,
    name: null,
    title: 'Imported from cURL',
    method: resolvedMethod,
    url,
    queryParams: extractInlineQueryParams(url),
    headers,
    auth,
    bodyMode,
    body,
    graphqlVariables: '',
    assertions: ['status == 200'],
    noRedirect: false,
    timeoutMs,
  };
}

export function buildEffectiveHeaders(draft: HttpRequestDraft): readonly HttpHeader[] {
  const result: HttpHeader[] = draft.headers.filter((h) => h.enabled && h.name.trim().length > 0);
  const hasHeader = (target: string): boolean =>
    result.some((h) => h.name.toLowerCase() === target.toLowerCase());

  if (
    draft.auth.kind === 'bearer' &&
    draft.auth.bearerToken.trim() &&
    !hasHeader('authorization')
  ) {
    result.push({
      name: 'Authorization',
      value: `Bearer ${draft.auth.bearerToken.trim()}`,
      enabled: true,
    });
  } else if (
    draft.auth.kind === 'basic' &&
    draft.auth.username.trim() &&
    !hasHeader('authorization')
  ) {
    const encoded = encodeBase64Utf8(`${draft.auth.username}:${draft.auth.password}`);
    result.push({
      name: 'Authorization',
      value: `Basic ${encoded}`,
      enabled: true,
    });
  } else if (
    draft.auth.kind === 'apiKey' &&
    draft.auth.apiKeyIn === 'header' &&
    draft.auth.apiKeyName.trim() &&
    draft.auth.apiKeyValue.trim() &&
    !hasHeader(draft.auth.apiKeyName)
  ) {
    result.push({
      name: draft.auth.apiKeyName.trim(),
      value: draft.auth.apiKeyValue.trim(),
      enabled: true,
    });
  }

  if (draft.method === 'GRAPHQL' && !hasHeader('content-type')) {
    result.push({ name: 'Content-Type', value: 'application/json', enabled: true });
  }

  return result;
}

function buildEffectiveUrlWithApiKey(draft: HttpRequestDraft, url: string): string {
  if (
    draft.auth.kind === 'apiKey' &&
    draft.auth.apiKeyIn === 'query' &&
    draft.auth.apiKeyName.trim() &&
    draft.auth.apiKeyValue.trim()
  ) {
    const sep = url.includes('?') ? '&' : '?';
    return `${url}${sep}${encodeURIComponent(draft.auth.apiKeyName.trim())}=${encodeURIComponent(draft.auth.apiKeyValue.trim())}`;
  }
  return url;
}

function buildWireBody(draft: HttpRequestDraft): string | null {
  if (draft.method === 'GRAPHQL' || draft.bodyMode === 'graphql') {
    const query = draft.body.trim();
    if (!query) {
      return null;
    }
    let variables: unknown = undefined;
    if (draft.graphqlVariables.trim()) {
      try {
        variables = JSON.parse(draft.graphqlVariables);
      } catch {
        variables = undefined;
      }
    }
    return JSON.stringify(variables !== undefined ? { query, variables } : { query });
  }
  if (draft.bodyMode === 'none') {
    return null;
  }
  return draft.body.trim().length > 0 ? draft.body : null;
}

function escapeSingleQuotedShell(value: string): string {
  return value.replace(/'/g, "'\\''");
}

function escapeRustString(value: string): string {
  return value.replace(/\\/g, '\\\\').replace(/"/g, '\\"').replace(/\n/g, '\\n');
}

export function generateCodeSnippet(
  draft: HttpRequestDraft,
  language: CodeSnippetLanguage,
): string {
  const wireMethod = draft.method === 'GRAPHQL' ? 'POST' : draft.method;
  const headers = buildEffectiveHeaders(draft);
  const url = buildEffectiveUrlWithApiKey(draft, draft.url);
  const body = buildWireBody(draft);

  switch (language) {
    case 'curl': {
      const lines = [`curl -X ${wireMethod} '${escapeSingleQuotedShell(url)}'`];
      for (const h of headers) {
        lines.push(`  -H '${escapeSingleQuotedShell(`${h.name}: ${h.value}`)}'`);
      }
      if (body !== null) {
        lines.push(`  --data-raw '${escapeSingleQuotedShell(body)}'`);
      }
      return lines.join(' \\\n');
    }

    case 'fetch': {
      const headerEntries = headers
        .map((h) => `    ${JSON.stringify(h.name)}: ${JSON.stringify(h.value)},`)
        .join('\n');
      const initLines = [`  method: ${JSON.stringify(wireMethod)},`];
      if (headers.length > 0) {
        initLines.push(`  headers: {\n${headerEntries}\n  },`);
      }
      if (body !== null) {
        initLines.push(`  body: ${JSON.stringify(body)},`);
      }
      return [
        `const response = await fetch(${JSON.stringify(url)}, {`,
        ...initLines,
        '});',
        'const data = await response.json();',
        'console.log(response.status, data);',
      ].join('\n');
    }

    case 'angularHttpClient': {
      const headerEntries = headers
        .map((h) => `    ${JSON.stringify(h.name)}: ${JSON.stringify(h.value)},`)
        .join('\n');
      const optsLines: string[] = [];
      if (headers.length > 0) {
        optsLines.push(`  headers: {\n${headerEntries}\n  },`);
      }
      if (body !== null) {
        optsLines.push(`  body: ${JSON.stringify(body)},`);
      }
      return [
        "import { HttpClient } from '@angular/common/http';",
        "import { inject } from '@angular/core';",
        "import { firstValueFrom } from 'rxjs';",
        '',
        'const http = inject(HttpClient);',
        `const data = await firstValueFrom(`,
        `  http.request(${JSON.stringify(wireMethod)}, ${JSON.stringify(url)}, {`,
        ...optsLines,
        '  }),',
        ');',
      ].join('\n');
    }

    case 'rustReqwest': {
      const methodFn = wireMethod.toLowerCase();
      const lines = [
        'let client = reqwest::Client::new();',
        `let response = client`,
        `    .${methodFn}("${escapeRustString(url)}")`,
      ];
      for (const h of headers) {
        lines.push(`    .header("${escapeRustString(h.name)}", "${escapeRustString(h.value)}")`);
      }
      if (body !== null) {
        lines.push(`    .body("${escapeRustString(body)}")`);
      }
      lines.push('    .send()');
      lines.push('    .await?;');
      lines.push('println!("{} {}", response.status(), response.text().await?);');
      return lines.join('\n');
    }
  }
}

/**
 * Deterministic browser-mode HTTP / GraphQL client engine so `pnpm start` and Vitest
 * work without a Tauri backend or external network access.
 */
export class BrowserHttpClientFake implements HttpClientBackendApi {
  readonly isBrowserFake = true;
  private readonly environments: readonly HttpEnvironment[] = [
    {
      name: 'dev',
      variables: {
        baseUrl: 'http://localhost:3000/api',
        graphqlUrl: 'http://localhost:3000/graphql',
        apiVersion: 'v1',
        apiKey: 'dc-dev-secret-key-991',
      },
      secretKeys: ['apiKey'],
    },
    {
      name: 'staging',
      variables: {
        baseUrl: 'https://staging.api.devcommander.local/api',
        graphqlUrl: 'https://staging.api.devcommander.local/graphql',
        apiVersion: 'v1',
        apiKey: 'dc-staging-secret-key-442',
      },
      secretKeys: ['apiKey'],
    },
    {
      name: 'prod',
      variables: {
        baseUrl: 'https://api.devcommander.local/api',
        graphqlUrl: 'https://api.devcommander.local/graphql',
        apiVersion: 'v2',
        apiKey: 'dc-prod-secret-key-808',
      },
      secretKeys: ['apiKey'],
    },
  ];

  private readonly chainedResponses = new Map<string, HttpResponseData>();
  private historyEntries: HttpHistoryEntry[] = [];
  private requestCounter = 10;

  constructor() {
    this.seedInitialState();
  }

  private seedInitialState(): void {
    const loginBody = JSON.stringify(
      {
        token: 'dc_jwt_dev_session_7741a9',
        accessToken: 'dc_jwt_dev_session_7741a9',
        tokenType: 'Bearer',
        expiresIn: 3600,
        user: {
          id: 42,
          email: 'dev@devcommander.local',
          role: 'maintainer',
        },
      },
      null,
      2,
    );

    const loginHeaders: readonly HttpHeader[] = [
      { name: 'Content-Type', value: 'application/json; charset=utf-8', enabled: true },
      { name: 'X-Request-Id', value: 'req-seed-login-01', enabled: true },
      { name: 'X-Environment', value: 'dev', enabled: true },
      { name: 'Cache-Control', value: 'no-store', enabled: true },
    ];

    const seededLoginResponse: HttpResponseData = {
      status: 200,
      statusText: 'OK',
      httpVersion: 'HTTP/1.1',
      finalUrl: 'http://localhost:3000/api/auth/login',
      headers: loginHeaders,
      cookies: [
        {
          name: 'dc_session',
          value: 'sid_dev_7741a9',
          path: '/',
          httpOnly: true,
          secure: true,
          sameSite: 'Strict',
        },
      ],
      body: loginBody,
      contentType: 'application/json; charset=utf-8',
      isJson: true,
      headersSizeBytes: 168,
      bodySizeBytes: utf8ByteLength(loginBody),
      totalSizeBytes: 168 + utf8ByteLength(loginBody),
      redirectCount: 0,
      timing: {
        dnsMs: 4,
        connectMs: 9,
        tlsMs: 0,
        ttfbMs: 38,
        transferMs: 5,
        totalMs: 56,
      },
      assertions: [],
      savedOutputPath: null,
    };

    this.chainedResponses.set('login', seededLoginResponse);

    const projectsBody = JSON.stringify(
      {
        environment: 'dev',
        total: 3,
        items: [
          { id: 'dc-editor-core', kind: 'crate', status: 'healthy', buildMs: 412 },
          { id: 'dc-http', kind: 'crate', status: 'healthy', buildMs: 289 },
          { id: 'ide-workbench', kind: 'package', status: 'healthy', buildMs: 635 },
        ],
      },
      null,
      2,
    );

    this.historyEntries = [
      {
        id: 'hist-seed-2',
        timestamp: '2026-12-04T21:15:00Z',
        requestName: 'listProjects',
        method: 'GET',
        url: 'http://localhost:3000/api/projects?limit=10',
        requestHeaders: [
          { name: 'Accept', value: 'application/json', enabled: true },
          { name: 'Authorization', value: REDACTED_VALUE, enabled: true },
        ],
        requestBody: null,
        status: 200,
        statusText: 'OK',
        durationMs: 49,
        responseSizeBytes: utf8ByteLength(projectsBody),
        responseHeaders: [
          { name: 'Content-Type', value: 'application/json; charset=utf-8', enabled: true },
          { name: 'X-Request-Id', value: 'req-seed-projects-02', enabled: true },
          { name: 'X-Environment', value: 'dev', enabled: true },
        ],
        responseBody: projectsBody,
        environment: 'dev',
      },
      {
        id: 'hist-seed-1',
        timestamp: '2026-12-04T21:14:20Z',
        requestName: 'login',
        method: 'POST',
        url: 'http://localhost:3000/api/auth/login',
        requestHeaders: [{ name: 'Content-Type', value: 'application/json', enabled: true }],
        requestBody: '{"email":"dev@devcommander.local"}',
        status: 200,
        statusText: 'OK',
        durationMs: 56,
        responseSizeBytes: utf8ByteLength(loginBody),
        responseHeaders: loginHeaders,
        responseBody: loginBody,
        environment: 'dev',
      },
    ];
  }

  async parseDocument(content: string): Promise<HttpDocument> {
    return parseHttpFile(content);
  }

  async listEnvironments(): Promise<readonly HttpEnvironment[]> {
    return this.environments;
  }

  async executeRequest(
    draft: HttpRequestDraft,
    options?: Partial<HttpExecutionOptions>,
  ): Promise<HttpResponseData> {
    this.requestCounter += 1;
    const counter = this.requestCounter;
    const envName = options?.environment ?? 'dev';
    const envObj = this.environments.find((e) => e.name === envName) ?? this.environments[0];
    const mergedVars: Record<string, string> = {
      ...(envObj?.variables ?? {}),
      ...(options?.extraVariables ?? {}),
    };

    const rawUrlWithKey = buildEffectiveUrlWithApiKey(draft, draft.url);
    const resolvedUrl = interpolateVariables(
      rawUrlWithKey,
      mergedVars,
      this.chainedResponses,
      counter,
    );

    const effectiveHeaders = buildEffectiveHeaders(draft).map((h) => ({
      ...h,
      value: interpolateVariables(h.value, mergedVars, this.chainedResponses, counter),
    }));

    const rawBody = buildWireBody(draft);
    const resolvedBody =
      rawBody !== null
        ? interpolateVariables(rawBody, mergedVars, this.chainedResponses, counter)
        : null;

    const isHttps = resolvedUrl.toLowerCase().startsWith('https://');
    const lowerUrl = resolvedUrl.toLowerCase();

    let status = 200;
    let statusText = 'OK';
    let responsePayload: unknown;
    const cookies: HttpCookie[] = [];

    if (lowerUrl.includes('/500') || lowerUrl.includes('/error')) {
      status = 500;
      statusText = 'Internal Server Error';
      responsePayload = {
        error: 'internal_error',
        message: 'Simulated upstream service failure',
        requestId: `req-${counter}`,
      };
    } else if (lowerUrl.includes('/404') || lowerUrl.includes('/not-found')) {
      status = 404;
      statusText = 'Not Found';
      responsePayload = {
        error: 'not_found',
        path: resolvedUrl,
        requestId: `req-${counter}`,
      };
    } else if (lowerUrl.includes('/401') || lowerUrl.includes('/unauthorized')) {
      status = 401;
      statusText = 'Unauthorized';
      responsePayload = {
        error: 'unauthorized',
        message: 'Missing or expired bearer token',
      };
    } else if (lowerUrl.includes('/auth/login') || lowerUrl.includes('/login')) {
      const token = `dc_jwt_${envName}_token_${counter}`;
      responsePayload = {
        token,
        accessToken: token,
        tokenType: 'Bearer',
        expiresIn: 3600,
        environment: envName,
        user: {
          id: 42,
          email: 'dev@devcommander.local',
          role: 'maintainer',
        },
      };
      cookies.push({
        name: 'dc_session',
        value: `sid_${envName}_${counter}`,
        path: '/',
        httpOnly: true,
        secure: isHttps,
        sameSite: 'Strict',
      });
    } else if (draft.method === 'GRAPHQL' || lowerUrl.includes('/graphql')) {
      let parsedVars: unknown = {};
      if (draft.graphqlVariables.trim()) {
        try {
          parsedVars = JSON.parse(
            interpolateVariables(
              draft.graphqlVariables,
              mergedVars,
              this.chainedResponses,
              counter,
            ),
          );
        } catch {
          parsedVars = {};
        }
      }
      responsePayload = {
        data: {
          workspace: {
            name: 'dev-commander',
            version: '0.1.0',
            environment: envName,
            cratesCount: 14,
            packages: [
              '@dev-commander/ui-kit',
              '@dev-commander/super-editor',
              '@dev-commander/file-compare',
              '@dev-commander/git-browser',
              '@dev-commander/shell-console',
              '@dev-commander/ide-workbench',
            ],
          },
        },
        extensions: {
          variablesEcho: parsedVars,
          requestId: `gql-${counter}`,
        },
      };
    } else if (lowerUrl.includes('/projects') || lowerUrl.includes('/items')) {
      const authHeader = effectiveHeaders.find((h) => h.name.toLowerCase() === 'authorization');
      responsePayload = {
        environment: envName,
        authenticated: !!authHeader && !authHeader.value.includes('{{'),
        authPreview: authHeader
          ? authHeader.value.length > 36
            ? `${authHeader.value.slice(0, 36)}...`
            : authHeader.value
          : null,
        total: 3,
        items: [
          {
            id: 'dc-editor-core',
            kind: 'crate',
            status: 'healthy',
            buildMs: envName === 'prod' ? 380 : 412,
          },
          {
            id: 'dc-http',
            kind: 'crate',
            status: 'healthy',
            buildMs: envName === 'prod' ? 250 : 289,
          },
          {
            id: 'ide-workbench',
            kind: 'package',
            status: 'healthy',
            buildMs: envName === 'prod' ? 590 : 635,
          },
        ],
      };
    } else if (draft.method === 'POST') {
      status = 201;
      statusText = 'Created';
      let parsedBody: unknown = resolvedBody;
      if (resolvedBody) {
        try {
          parsedBody = JSON.parse(resolvedBody);
        } catch {
          parsedBody = resolvedBody;
        }
      }
      responsePayload = {
        id: `res-${counter}`,
        created: true,
        environment: envName,
        payload: parsedBody,
      };
    } else if (draft.method === 'DELETE') {
      responsePayload = {
        deleted: true,
        url: resolvedUrl,
        environment: envName,
      };
    } else {
      responsePayload = {
        ok: true,
        method: draft.method,
        url: resolvedUrl,
        environment: envName,
        headersReceived: effectiveHeaders.map((h) => h.name),
        items: [{ id: `item-${counter}`, label: 'Sample Resource' }],
      };
    }

    const bodyText = JSON.stringify(responsePayload, null, 2);
    const responseHeaders: HttpHeader[] = [
      { name: 'Content-Type', value: 'application/json; charset=utf-8', enabled: true },
      { name: 'X-Request-Id', value: `req-${envName}-${counter}`, enabled: true },
      { name: 'X-Environment', value: envName, enabled: true },
      { name: 'X-RateLimit-Remaining', value: String(Math.max(10, 120 - counter)), enabled: true },
      { name: 'Cache-Control', value: 'no-cache', enabled: true },
    ];
    if (cookies.length > 0) {
      responseHeaders.push({
        name: 'Set-Cookie',
        value: `${cookies[0]?.name ?? 'sid'}=${cookies[0]?.value ?? ''}; Path=/; HttpOnly`,
        enabled: true,
      });
    }

    const dnsMs = isHttps ? 11 : 3;
    const connectMs = isHttps ? 18 : 7;
    const tlsMs = isHttps ? 24 : 0;
    const ttfbMs = 28 + (counter % 19);
    const transferMs = 4 + (bodyText.length > 500 ? 6 : 2);
    const timing: HttpTimingBreakdown = {
      dnsMs,
      connectMs,
      tlsMs,
      ttfbMs,
      transferMs,
      totalMs: dnsMs + connectMs + tlsMs + ttfbMs + transferMs,
    };

    const headersSizeBytes = responseHeaders.reduce(
      (sum, h) => sum + utf8ByteLength(`${h.name}: ${h.value}\r\n`),
      0,
    );
    const bodySizeBytes = utf8ByteLength(bodyText);
    const totalSizeBytes = headersSizeBytes + bodySizeBytes;

    const allAssertions = [...draft.assertions, ...(options?.assertions ?? [])];
    const assertionResults = evaluateHttpAssertions(allAssertions, {
      status,
      headers: responseHeaders,
      body: bodyText,
      timing,
      totalSizeBytes,
    });

    const response: HttpResponseData = {
      status,
      statusText,
      httpVersion: isHttps ? 'HTTP/2' : 'HTTP/1.1',
      finalUrl: resolvedUrl,
      headers: responseHeaders,
      cookies,
      body: bodyText,
      contentType: 'application/json; charset=utf-8',
      isJson: true,
      headersSizeBytes,
      bodySizeBytes,
      totalSizeBytes,
      redirectCount: 0,
      timing,
      assertions: assertionResults,
      savedOutputPath: null,
    };

    if (draft.name && draft.name.trim().length > 0) {
      this.chainedResponses.set(draft.name.trim(), response);
    }

    const historyEntry: HttpHistoryEntry = {
      id: `hist-${counter}`,
      timestamp: new Date().toISOString(),
      requestName: draft.name,
      method: draft.method,
      url: resolvedUrl,
      requestHeaders: redactSensitiveHeaders(effectiveHeaders),
      requestBody: resolvedBody,
      status,
      statusText,
      durationMs: timing.totalMs,
      responseSizeBytes: bodySizeBytes,
      responseHeaders: redactSensitiveHeaders(responseHeaders),
      responseBody: bodyText,
      environment: envName,
    };

    this.historyEntries = [historyEntry, ...this.historyEntries].slice(0, 200);
    return response;
  }

  async importCurl(curlCommand: string): Promise<HttpRequestDraft> {
    return parseCurlCommand(curlCommand);
  }

  async generateSnippet(
    draft: HttpRequestDraft,
    language: CodeSnippetLanguage,
    environment?: string | null,
  ): Promise<string> {
    const envName = environment ?? 'dev';
    const envObj = this.environments.find((e) => e.name === envName) ?? this.environments[0];
    const vars = envObj?.variables ?? {};
    const resolvedDraft: HttpRequestDraft = {
      ...draft,
      url: interpolateVariables(draft.url, vars, this.chainedResponses, this.requestCounter),
      headers: draft.headers.map((h) => ({
        ...h,
        value: interpolateVariables(h.value, vars, this.chainedResponses, this.requestCounter),
      })),
      auth: {
        ...draft.auth,
        bearerToken: interpolateVariables(
          draft.auth.bearerToken,
          vars,
          this.chainedResponses,
          this.requestCounter,
        ),
      },
      body: interpolateVariables(draft.body, vars, this.chainedResponses, this.requestCounter),
    };
    return generateCodeSnippet(resolvedDraft, language);
  }

  async listHistory(): Promise<readonly HttpHistoryEntry[]> {
    return this.historyEntries;
  }

  async clearHistory(): Promise<void> {
    this.historyEntries = [];
  }
}

@Injectable({ providedIn: 'root' })
export class HttpClientService {
  private readonly injectedApi = inject(HTTP_CLIENT_BACKEND_API, { optional: true });
  private readonly api: HttpClientBackendApi = this.injectedApi ?? new BrowserHttpClientFake();

  readonly usingBrowserFake = signal<boolean>(this.api.isBrowserFake === true);
  readonly environments = signal<readonly HttpEnvironment[]>([]);
  readonly activeEnvironmentName = signal<string>('dev');
  readonly draft = signal<HttpRequestDraft>(
    this.api.isBrowserFake === true
      ? createDefaultHttpRequestDraft()
      : createEmptyHttpRequestDraft(),
  );
  readonly response = signal<HttpResponseData | null>(null);
  readonly history = signal<readonly HttpHistoryEntry[]>([]);
  readonly sending = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  readonly parsedDocument = signal<HttpDocument | null>(null);
  readonly lastSnippet = signal<string | null>(null);
  readonly lastSnippetLanguage = signal<CodeSnippetLanguage>('curl');
  readonly compareLeftId = signal<string | null>(null);
  readonly compareRightId = signal<string | null>(null);

  readonly activeEnvironment = computed<HttpEnvironment | null>(() => {
    const envs = this.environments();
    const activeName = this.activeEnvironmentName();
    return envs.find((e) => e.name === activeName) ?? envs[0] ?? null;
  });

  readonly resolvedUrlPreview = computed<string>(() => {
    const rawUrl = this.draft().url;
    const envVars = this.activeEnvironment()?.variables ?? {};
    return interpolateVariables(rawUrl, envVars, new Map<string, HttpResponseData>());
  });

  readonly hasTemplateVariablesInUrl = computed<boolean>(() => this.draft().url.includes('{{'));

  readonly passedAssertionsCount = computed<number>(
    () => (this.response()?.assertions ?? []).filter((a) => a.passed).length,
  );

  readonly failedAssertionsCount = computed<number>(
    () => (this.response()?.assertions ?? []).filter((a) => !a.passed).length,
  );

  readonly selectedComparePair = computed<HttpCompareResponsesEvent | null>(() => {
    const leftId = this.compareLeftId();
    const rightId = this.compareRightId();
    if (!leftId || !rightId || leftId === rightId) {
      return null;
    }
    const entries = this.history();
    const left = entries.find((e) => e.id === leftId);
    const right = entries.find((e) => e.id === rightId);
    if (!left || !right) {
      return null;
    }
    return {
      left,
      right,
      leftLabel: `${left.method} ${left.status} (${left.environment ?? 'default'})`,
      rightLabel: `${right.method} ${right.status} (${right.environment ?? 'default'})`,
    };
  });

  async initialize(baseDir?: string | null): Promise<void> {
    this.errorMessage.set(null);
    try {
      const [envs, hist] = await Promise.all([
        this.api.listEnvironments(baseDir),
        this.api.listHistory(),
      ]);
      this.environments.set(envs);
      if (envs.length > 0 && !envs.some((e) => e.name === this.activeEnvironmentName())) {
        this.activeEnvironmentName.set(envs[0]?.name ?? 'dev');
      }
      this.history.set(hist);
      this.syncDefaultCompareIds(hist);
    } catch (err) {
      this.errorMessage.set(
        err instanceof Error ? err.message : 'Failed to initialize HTTP client',
      );
    }
  }

  selectEnvironment(name: string): void {
    this.activeEnvironmentName.set(name);
  }

  setMethod(method: HttpMethod): void {
    this.draft.update((d) => ({
      ...d,
      method,
      bodyMode: method === 'GRAPHQL' ? 'graphql' : d.bodyMode === 'graphql' ? 'json' : d.bodyMode,
    }));
  }

  setUrl(url: string): void {
    this.draft.update((d) => ({
      ...d,
      url,
      queryParams: extractInlineQueryParams(url),
    }));
  }

  setRequestName(name: string): void {
    const trimmed = name.trim();
    this.draft.update((d) => ({
      ...d,
      name: trimmed.length > 0 ? trimmed : null,
    }));
  }

  addHeader(name = '', value = ''): void {
    this.draft.update((d) => ({
      ...d,
      headers: [...d.headers, { name, value, enabled: true }],
    }));
  }

  updateHeader(index: number, patch: Partial<HttpHeader>): void {
    this.draft.update((d) => ({
      ...d,
      headers: d.headers.map((h, i) => (i === index ? { ...h, ...patch } : h)),
    }));
  }

  removeHeader(index: number): void {
    this.draft.update((d) => ({
      ...d,
      headers: d.headers.filter((_, i) => i !== index),
    }));
  }

  setAuth(patch: Partial<HttpAuthConfig>): void {
    this.draft.update((d) => ({
      ...d,
      auth: { ...d.auth, ...patch },
    }));
  }

  setBodyMode(bodyMode: HttpBodyMode): void {
    this.draft.update((d) => ({ ...d, bodyMode }));
  }

  setBody(body: string): void {
    this.draft.update((d) => ({ ...d, body }));
  }

  setGraphqlVariables(graphqlVariables: string): void {
    this.draft.update((d) => ({ ...d, graphqlVariables }));
  }

  formatBodyJson(): void {
    const current = this.draft();
    const formatted = formatJsonIfValid(current.body);
    if (formatted.isJson) {
      this.draft.update((d) => ({ ...d, body: formatted.formatted }));
    }
  }

  addAssertion(expression = 'status == 200'): void {
    this.draft.update((d) => ({
      ...d,
      assertions: [...d.assertions, expression],
    }));
  }

  updateAssertion(index: number, expression: string): void {
    this.draft.update((d) => ({
      ...d,
      assertions: d.assertions.map((item, i) => (i === index ? expression : item)),
    }));
  }

  removeAssertion(index: number): void {
    this.draft.update((d) => ({
      ...d,
      assertions: d.assertions.filter((_, i) => i !== index),
    }));
  }

  loadPreset(preset: HttpPresetId): void {
    this.draft.set(createPresetDraft(preset));
    this.errorMessage.set(null);
  }

  loadRequestBlock(block: HttpRequestBlock): void {
    this.draft.set({
      id: `block-${block.index}-${block.startLine}`,
      name: block.name ?? null,
      title: block.title ?? null,
      method: block.method,
      url: block.url,
      queryParams: block.queryParams,
      headers: block.headers,
      auth: createEmptyAuthConfig(),
      bodyMode:
        block.method === 'GRAPHQL'
          ? 'graphql'
          : block.body && block.body.trim().length > 0
            ? 'json'
            : 'none',
      body: block.body ?? '',
      graphqlVariables: block.graphqlVariables ?? '',
      assertions: block.assertions,
      noRedirect: block.noRedirect,
      timeoutMs: block.timeoutMs ?? null,
    });
  }

  loadFromHistoryEntry(entry: HttpHistoryEntry): void {
    this.draft.set({
      id: `replay-${entry.id}`,
      name: entry.requestName ?? null,
      title: `Replay ${entry.method}`,
      method: entry.method,
      url: entry.url,
      queryParams: extractInlineQueryParams(entry.url),
      headers: entry.requestHeaders.filter((h) => h.value !== REDACTED_VALUE),
      auth: createEmptyAuthConfig(),
      bodyMode:
        entry.method === 'GRAPHQL'
          ? 'graphql'
          : entry.requestBody && entry.requestBody.trim().length > 0
            ? 'json'
            : 'none',
      body: entry.requestBody ?? '',
      graphqlVariables: '',
      assertions: ['status == 200'],
      noRedirect: false,
      timeoutMs: null,
    });
  }

  async parseHttpText(content: string): Promise<HttpDocument> {
    const doc = await this.api.parseDocument(content);
    this.parsedDocument.set(doc);
    return doc;
  }

  async sendRequest(): Promise<HttpResponseData | null> {
    const currentDraft = this.draft();
    if (!currentDraft.url.trim()) {
      this.errorMessage.set('Enter a request URL before sending.');
      return null;
    }
    this.sending.set(true);
    this.errorMessage.set(null);
    try {
      const response = await this.api.executeRequest(currentDraft, {
        environment: this.activeEnvironmentName(),
        timeoutMs: currentDraft.timeoutMs,
        followRedirects: !currentDraft.noRedirect,
      });
      this.response.set(response);
      const updatedHistory = await this.api.listHistory();
      this.history.set(updatedHistory);
      this.syncDefaultCompareIds(updatedHistory);
      return response;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'HTTP request execution failed');
      return null;
    } finally {
      this.sending.set(false);
    }
  }

  async importCurl(curlText: string): Promise<boolean> {
    this.errorMessage.set(null);
    try {
      const imported = await this.api.importCurl(curlText);
      this.draft.set(imported);
      return true;
    } catch (err) {
      this.errorMessage.set(err instanceof Error ? err.message : 'Failed to parse cURL command');
      return false;
    }
  }

  async generateSnippet(language: CodeSnippetLanguage): Promise<string> {
    const snippet = await this.api.generateSnippet(
      this.draft(),
      language,
      this.activeEnvironmentName(),
    );
    this.lastSnippetLanguage.set(language);
    this.lastSnippet.set(snippet);
    return snippet;
  }

  clearSnippetPreview(): void {
    this.lastSnippet.set(null);
  }

  setCompareLeft(entryId: string | null): void {
    this.compareLeftId.set(entryId);
  }

  setCompareRight(entryId: string | null): void {
    this.compareRightId.set(entryId);
  }

  async clearHistory(): Promise<void> {
    await this.api.clearHistory();
    this.history.set([]);
    this.compareLeftId.set(null);
    this.compareRightId.set(null);
  }

  private syncDefaultCompareIds(entries: readonly HttpHistoryEntry[]): void {
    const validIds = new Set(entries.map((e) => e.id));
    if (!this.compareLeftId() || !validIds.has(this.compareLeftId() ?? '')) {
      this.compareLeftId.set(entries[0]?.id ?? null);
    }
    if (!this.compareRightId() || !validIds.has(this.compareRightId() ?? '')) {
      this.compareRightId.set(entries[1]?.id ?? null);
    }
  }
}
