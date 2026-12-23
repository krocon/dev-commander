import {
  HttpAssertionResult,
  HttpDocument,
  HttpHeader,
  HttpMethod,
  HttpQueryParam,
  HttpRequestBlock,
  HttpResponseData,
} from './http-client.models';
import {
  VALID_METHODS,
  extractInlineQueryParams,
  resolveJsonPath,
  valueToInterpolationString,
} from './http-client.helpers';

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
