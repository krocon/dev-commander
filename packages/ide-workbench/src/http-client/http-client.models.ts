import { InjectionToken } from '@angular/core';
export type HttpMethod =
  'GET' | 'POST' | 'PUT' | 'PATCH' | 'DELETE' | 'HEAD' | 'OPTIONS' | 'GRAPHQL';

export interface HttpHeader {
  readonly name: string;
  readonly value: string;
  readonly enabled: boolean;
}

export interface HttpQueryParam {
  readonly key: string;
  readonly value: string;
  readonly enabled: boolean;
}

export type HttpAuthKind = 'none' | 'bearer' | 'basic' | 'apiKey';

export type HttpApiKeyPlacement = 'header' | 'query';

export interface HttpAuthConfig {
  readonly kind: HttpAuthKind;
  readonly bearerToken: string;
  readonly username: string;
  readonly password: string;
  readonly apiKeyName: string;
  readonly apiKeyValue: string;
  readonly apiKeyIn: HttpApiKeyPlacement;
}

export type HttpBodyMode = 'none' | 'json' | 'graphql' | 'form' | 'raw';

export interface HttpRequestBlock {
  readonly index: number;
  readonly name?: string | null;
  readonly title?: string | null;
  readonly method: HttpMethod;
  readonly url: string;
  readonly httpVersion?: string | null;
  readonly queryParams: readonly HttpQueryParam[];
  readonly headers: readonly HttpHeader[];
  readonly body?: string | null;
  readonly graphqlVariables?: string | null;
  readonly bodyFile?: string | null;
  readonly bodyFileInterpolate: boolean;
  readonly outputFile?: string | null;
  readonly outputOverwrite: boolean;
  readonly noRedirect: boolean;
  readonly timeoutMs?: number | null;
  readonly assertions: readonly string[];
  readonly startLine: number;
  readonly endLine: number;
}

export interface HttpDocument {
  readonly variables: Readonly<Record<string, string>>;
  readonly requests: readonly HttpRequestBlock[];
  readonly warnings: readonly string[];
}

export interface HttpRequestDraft {
  readonly id: string;
  readonly name: string | null;
  readonly title: string | null;
  readonly method: HttpMethod;
  readonly url: string;
  readonly queryParams: readonly HttpQueryParam[];
  readonly headers: readonly HttpHeader[];
  readonly auth: HttpAuthConfig;
  readonly bodyMode: HttpBodyMode;
  readonly body: string;
  readonly graphqlVariables: string;
  readonly assertions: readonly string[];
  readonly noRedirect: boolean;
  readonly timeoutMs: number | null;
}

export interface HttpEnvironment {
  readonly name: string;
  readonly variables: Readonly<Record<string, string>>;
  readonly secretKeys: readonly string[];
}

export interface HttpEnvConfig {
  readonly environments: Readonly<Record<string, Readonly<Record<string, string>>>>;
  readonly shared: Readonly<Record<string, string>>;
  readonly secretKeys: readonly string[];
  readonly activeEnvironment?: string | null;
}

export interface HttpExecutionOptions {
  readonly environment?: string | null;
  readonly timeoutMs?: number | null;
  readonly followRedirects: boolean;
  readonly maxRedirects: number;
  readonly baseDir?: string | null;
  readonly extraVariables: Readonly<Record<string, string>>;
  readonly assertions: readonly string[];
  readonly maxResponseBytes: number;
}

export interface HttpTimingBreakdown {
  readonly dnsMs: number;
  readonly connectMs: number;
  readonly tlsMs: number;
  readonly ttfbMs: number;
  readonly transferMs: number;
  readonly totalMs: number;
}

export interface HttpCookie {
  readonly name: string;
  readonly value: string;
  readonly domain?: string | null;
  readonly path?: string | null;
  readonly expires?: string | null;
  readonly maxAge?: number | null;
  readonly httpOnly: boolean;
  readonly secure: boolean;
  readonly sameSite?: string | null;
}

export interface HttpAssertionResult {
  readonly expression: string;
  readonly passed: boolean;
  readonly actual: string;
  readonly expected: string;
  readonly message: string;
}

export interface HttpResponseData {
  readonly status: number;
  readonly statusText: string;
  readonly httpVersion: string;
  readonly finalUrl: string;
  readonly headers: readonly HttpHeader[];
  readonly cookies: readonly HttpCookie[];
  readonly body: string;
  readonly contentType?: string | null;
  readonly isJson: boolean;
  readonly headersSizeBytes: number;
  readonly bodySizeBytes: number;
  readonly totalSizeBytes: number;
  readonly redirectCount: number;
  readonly timing: HttpTimingBreakdown;
  readonly assertions: readonly HttpAssertionResult[];
  readonly savedOutputPath?: string | null;
}

export interface HttpHistoryEntry {
  readonly id: string;
  readonly timestamp: string;
  readonly requestName?: string | null;
  readonly method: HttpMethod;
  readonly url: string;
  readonly requestHeaders: readonly HttpHeader[];
  readonly requestBody?: string | null;
  readonly status: number;
  readonly statusText: string;
  readonly durationMs: number;
  readonly responseSizeBytes: number;
  readonly responseHeaders: readonly HttpHeader[];
  readonly responseBody: string;
  readonly environment?: string | null;
}

export type CodeSnippetLanguage = 'curl' | 'fetch' | 'angularHttpClient' | 'rustReqwest';

export type HttpRequestTabId = 'headers' | 'body' | 'auth' | 'assertions';

export type HttpResponseTabId = 'body' | 'headers' | 'timing' | 'assertions' | 'history';

export interface HttpCompareResponsesEvent {
  readonly left: HttpHistoryEntry;
  readonly right: HttpHistoryEntry;
  readonly leftLabel: string;
  readonly rightLabel: string;
}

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
