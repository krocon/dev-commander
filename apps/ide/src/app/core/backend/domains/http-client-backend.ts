import {
  BrowserHttpClientFake,
  buildEffectiveHeaders,
  CodeSnippetLanguage,
  createEmptyAuthConfig,
  HttpBodyMode,
  HttpClientBackendApi,
  HttpDocument,
  HttpEnvConfig,
  HttpEnvironment,
  HttpExecutionOptions,
  HttpHistoryEntry,
  HttpRequestBlock,
  HttpRequestDraft,
  HttpResponseData,
} from '@dev-commander/ide-workbench/tokens';
import { invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriHttpClientBackend implements HttpClientBackendApi {
  readonly isBrowserFake = false;
  private draftToRequestBlock(
    draft: HttpRequestDraft,
    options?: Partial<HttpExecutionOptions>,
  ): HttpRequestBlock {
    let url = draft.url.trim();
    if (
      draft.auth.kind === 'apiKey' &&
      draft.auth.apiKeyIn === 'query' &&
      draft.auth.apiKeyName.trim() &&
      draft.auth.apiKeyValue.trim()
    ) {
      const sep = url.includes('?') ? '&' : '?';
      url = `${url}${sep}${encodeURIComponent(draft.auth.apiKeyName.trim())}=${encodeURIComponent(draft.auth.apiKeyValue.trim())}`;
    }

    const headers = buildEffectiveHeaders(draft).map((h) => ({
      name: h.name.trim(),
      value: h.value,
      enabled: true,
    }));
    const queryParams = draft.queryParams
      .filter((p) => p.enabled && p.key.trim().length > 0)
      .map((p) => ({
        key: p.key.trim(),
        value: p.value,
        enabled: true,
      }));

    return {
      index: 0,
      name: draft.name || null,
      title: draft.title || null,
      method: draft.method,
      url,
      httpVersion: null,
      headers,
      queryParams,
      body: draft.bodyMode === 'none' ? null : draft.body || null,
      graphqlVariables: draft.graphqlVariables || null,
      bodyFile: null,
      bodyFileInterpolate: false,
      outputFile: null,
      outputOverwrite: false,
      noRedirect: draft.noRedirect,
      timeoutMs: draft.timeoutMs ?? options?.timeoutMs ?? null,
      assertions: [...draft.assertions],
      startLine: 1,
      endLine: 1,
    };
  }

  private blockToDraft(block: HttpRequestBlock): HttpRequestDraft {
    const contentType = block.headers
      .find((h) => h.name.toLowerCase() === 'content-type')
      ?.value.toLowerCase();
    const body = block.body ?? '';
    let bodyMode: HttpBodyMode = 'none';
    if (block.method === 'GRAPHQL') {
      bodyMode = 'graphql';
    } else if (body.length > 0) {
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
      name: block.name ?? null,
      title: block.title ?? 'Imported from cURL',
      method: block.method,
      url: block.url,
      queryParams: block.queryParams.map((p) => ({
        key: p.key,
        value: p.value,
        enabled: p.enabled ?? true,
      })),
      headers: block.headers.map((h) => ({
        name: h.name,
        value: h.value,
        enabled: h.enabled ?? true,
      })),
      auth: createEmptyAuthConfig(),
      bodyMode,
      body,
      graphqlVariables: block.graphqlVariables ?? '',
      assertions: [...block.assertions],
      noRedirect: block.noRedirect,
      timeoutMs: block.timeoutMs ?? null,
    };
  }

  async parseDocument(content: string): Promise<HttpDocument> {
    return invokeCommand<HttpDocument>('http_parse_document', { source: content });
  }

  async listEnvironments(baseDir?: string | null): Promise<readonly HttpEnvironment[]> {
    try {
      const cfg = await invokeCommand<HttpEnvConfig>('http_list_environments', {
        baseDir: baseDir ?? null,
      });
      const envNames = Object.keys(cfg.environments ?? {});
      if (envNames.length === 0) {
        const sharedKeys = Object.keys(cfg.shared ?? {});
        if (sharedKeys.length === 0) {
          return [];
        }
        return [
          {
            name: 'shared',
            variables: { ...cfg.shared },
            secretKeys: [...(cfg.secretKeys ?? [])],
          },
        ];
      }
      return envNames.map((name) => ({
        name,
        variables: {
          ...(cfg.shared ?? {}),
          ...(cfg.environments[name] ?? {}),
        },
        secretKeys: [...(cfg.secretKeys ?? [])],
      }));
    } catch {
      return [];
    }
  }

  async executeRequest(
    draft: HttpRequestDraft,
    options?: Partial<HttpExecutionOptions>,
  ): Promise<HttpResponseData> {
    const trimmedUrl = draft.url.trim();
    const zeroTiming = {
      dnsMs: 0,
      connectMs: 0,
      tlsMs: 0,
      ttfbMs: 0,
      transferMs: 0,
      totalMs: 0,
    };
    if (!/^https?:\/\//i.test(trimmedUrl) && !trimmedUrl.includes('{{')) {
      const errBody = JSON.stringify({
        error: 'URL must begin with http:// or https://',
        url: trimmedUrl,
      });
      return {
        status: 0,
        statusText: 'Invalid URL',
        httpVersion: 'HTTP/1.1',
        finalUrl: trimmedUrl,
        headers: [],
        cookies: [],
        body: errBody,
        contentType: 'application/json',
        isJson: true,
        headersSizeBytes: 0,
        bodySizeBytes: errBody.length,
        totalSizeBytes: errBody.length,
        redirectCount: 0,
        timing: zeroTiming,
        assertions: [],
      };
    }

    const request = this.draftToRequestBlock(draft, options);
    try {
      return await invokeCommand<HttpResponseData>('http_execute_request', {
        request,
        options: options ?? null,
      });
    } catch (err) {
      const detail =
        err instanceof Error
          ? err.message
          : typeof err === 'object' &&
              err !== null &&
              'message' in err &&
              typeof (err as { readonly message?: unknown }).message === 'string'
            ? (err as { readonly message: string }).message
            : String(err);
      const errBody = JSON.stringify({ error: detail, url: trimmedUrl }, null, 2);
      return {
        status: 0,
        statusText: 'Request Failed',
        httpVersion: 'HTTP/1.1',
        finalUrl: trimmedUrl,
        headers: [],
        cookies: [],
        body: errBody,
        contentType: 'application/json',
        isJson: true,
        headersSizeBytes: 0,
        bodySizeBytes: errBody.length,
        totalSizeBytes: errBody.length,
        redirectCount: 0,
        timing: zeroTiming,
        assertions: [],
      };
    }
  }

  async importCurl(curlCommand: string): Promise<HttpRequestDraft> {
    const block = await invokeCommand<HttpRequestBlock>('http_import_curl', { curlCommand });
    return this.blockToDraft(block);
  }

  async generateSnippet(draft: HttpRequestDraft, language: CodeSnippetLanguage): Promise<string> {
    const request = this.draftToRequestBlock(draft);
    return invokeCommand<string>('http_generate_snippet', { request, language });
  }

  async listHistory(): Promise<readonly HttpHistoryEntry[]> {
    try {
      return await invokeCommand<HttpHistoryEntry[]>('http_load_history', {});
    } catch {
      return [];
    }
  }

  async clearHistory(): Promise<void> {
    await invokeCommand<void>('http_clear_history', {});
  }
}

export function createHttpClientBackend(): HttpClientBackendApi {
  return isDesktopRuntime() ? new TauriHttpClientBackend() : new BrowserHttpClientFake();
}
