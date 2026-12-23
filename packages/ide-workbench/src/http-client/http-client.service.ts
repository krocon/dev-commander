import { Injectable, computed, inject, signal } from '@angular/core';
import { WorkbenchServiceRegistry } from '../runtime/lazy-service-registry';
import {
  CodeSnippetLanguage,
  HTTP_CLIENT_BACKEND_API,
  HttpAuthConfig,
  HttpBodyMode,
  HttpClientBackendApi,
  HttpCompareResponsesEvent,
  HttpDocument,
  HttpEnvironment,
  HttpHeader,
  HttpHistoryEntry,
  HttpMethod,
  HttpRequestBlock,
  HttpRequestDraft,
  HttpResponseData,
} from './http-client.models';
import {
  HttpPresetId,
  REDACTED_VALUE,
  createDefaultHttpRequestDraft,
  createEmptyAuthConfig,
  createEmptyHttpRequestDraft,
  createPresetDraft,
  extractInlineQueryParams,
  formatJsonIfValid,
  interpolateVariables,
} from './http-client.helpers';
import { BrowserHttpClientFake } from './http-client.in-memory';

export type { HttpPresetId } from './http-client.helpers';
export {
  createDefaultHttpRequestDraft,
  createEmptyAuthConfig,
  createEmptyHttpRequestDraft,
  createPresetDraft,
  formatHttpBytes,
  formatJsonIfValid,
  interpolateVariables,
  isSensitiveHeader,
  redactSensitiveHeaders,
  resolveJsonPath,
} from './http-client.helpers';
export { evaluateHttpAssertions, parseHttpFile } from './http-file.parser';
export { buildEffectiveHeaders, generateCodeSnippet, parseCurlCommand } from './http-curl-snippets';
export { BrowserHttpClientFake } from './http-client.in-memory';

@Injectable({ providedIn: 'root' })
export class HttpClientService {
  constructor() {
    try {
      inject(WorkbenchServiceRegistry).register('httpClient', this);
    } catch {
      // Instantiated outside Angular DI (e.g. direct unit test).
    }
  }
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
