import {
  CodeSnippetLanguage,
  HttpClientBackendApi,
  HttpCookie,
  HttpDocument,
  HttpEnvironment,
  HttpExecutionOptions,
  HttpHeader,
  HttpHistoryEntry,
  HttpRequestDraft,
  HttpResponseData,
  HttpTimingBreakdown,
} from './http-client.models';
import {
  REDACTED_VALUE,
  interpolateVariables,
  redactSensitiveHeaders,
  utf8ByteLength,
} from './http-client.helpers';
import { evaluateHttpAssertions, parseHttpFile } from './http-file.parser';
import {
  buildEffectiveHeaders,
  buildEffectiveUrlWithApiKey,
  buildWireBody,
  generateCodeSnippet,
  parseCurlCommand,
} from './http-curl-snippets';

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
