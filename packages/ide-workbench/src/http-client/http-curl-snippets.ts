import {
  CodeSnippetLanguage,
  HttpAuthConfig,
  HttpBodyMode,
  HttpHeader,
  HttpMethod,
  HttpRequestDraft,
} from './http-client.models';
import {
  VALID_METHODS,
  createEmptyAuthConfig,
  encodeBase64Utf8,
  extractInlineQueryParams,
} from './http-client.helpers';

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

export function buildEffectiveUrlWithApiKey(draft: HttpRequestDraft, url: string): string {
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

export function buildWireBody(draft: HttpRequestDraft): string | null {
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
