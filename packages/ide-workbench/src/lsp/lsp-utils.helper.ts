import {
  DiagnosticSeverity,
  LspDiagnostic,
  LspResourceOperationPreview,
  LspServerKind,
  LspServerState,
  LspWorkspaceEdit,
  LspWorkspaceEditPreview,
} from './lsp.models';

export function pathToFileUri(filePath: string): string {
  const trimmed = filePath.trim();
  if (!trimmed) {
    return '';
  }
  if (/^file:\/\//i.test(trimmed)) {
    return trimmed;
  }
  const normalized = trimmed.replace(/\\/g, '/');
  const encoded = normalized
    .split('/')
    .map((seg, idx) => {
      if (idx === 0 && /^[A-Za-z]:$/.test(seg)) {
        return seg;
      }
      return encodeURIComponent(seg);
    })
    .join('/');
  return encoded.startsWith('/') ? `file://${encoded}` : `file:///${encoded}`;
}

export function fileUriToPath(uri: string): string {
  const withoutFragmentOrQuery = uri.split(/[?#]/, 1)[0] ?? uri;
  const stripped = withoutFragmentOrQuery
    .replace(/^file:\/\/localhost/i, '')
    .replace(/^file:\/\//i, '');
  let decoded: string;
  try {
    decoded = decodeURIComponent(stripped);
  } catch {
    decoded = stripped;
  }
  if (/^\/[A-Za-z]:\//.test(decoded)) {
    return decoded.slice(1);
  }
  return decoded;
}

export interface ParsedFileLinkTarget {
  readonly path: string;
  readonly line: number;
  readonly column: number;
}

/**
 * Parses a local `file://` URI or filesystem path with optional `#L12`, `#L12C5`, `#L12-L20`,
 * `#12`, `#12,5`, or `:12:5` line/column targets.
 */
export function parseFileLinkTarget(rawTarget: string): ParsedFileLinkTarget {
  const trimmed = rawTarget.trim();
  let line = 1;
  let column = 1;

  const hashIdx = trimmed.indexOf('#');
  const fragment = hashIdx >= 0 ? trimmed.slice(hashIdx + 1) : '';
  const beforeHash = hashIdx >= 0 ? trimmed.slice(0, hashIdx) : trimmed;

  if (fragment) {
    const lineColMatch = /^L?(\d+)(?:(?:C|,|:)(\d+))?/i.exec(fragment);
    if (lineColMatch) {
      line = Math.max(1, Number.parseInt(lineColMatch[1], 10) || 1);
      if (lineColMatch[2]) {
        column = Math.max(1, Number.parseInt(lineColMatch[2], 10) || 1);
      }
    }
  }

  let pathPart = /^file:\/\//i.test(beforeHash)
    ? fileUriToPath(beforeHash)
    : (beforeHash.split('?', 1)[0] ?? beforeHash);

  if (!fragment) {
    const colonMatch = /^(.*):(\d+)(?::(\d+))?$/.exec(pathPart);
    if (colonMatch && colonMatch[1] && !/^[A-Za-z]$/.test(colonMatch[1])) {
      pathPart = colonMatch[1];
      line = Math.max(1, Number.parseInt(colonMatch[2], 10) || 1);
      if (colonMatch[3]) {
        column = Math.max(1, Number.parseInt(colonMatch[3], 10) || 1);
      }
    }
  }

  return { path: pathPart, line, column };
}

export function normalizeFsPath(rawPath: string): string {
  const trimmed = rawPath.trim();
  if (!trimmed) {
    return '';
  }
  const asPath = /^file:\/\//i.test(trimmed) ? fileUriToPath(trimmed) : trimmed;
  const slashes = asPath.replace(/\\/g, '/');
  const stripped =
    slashes.length > 1 && !/^[A-Za-z]:\/$/.test(slashes) ? slashes.replace(/\/+$/, '') : slashes;
  return /^[A-Za-z]:\//.test(stripped)
    ? `${stripped[0].toLowerCase()}${stripped.slice(1)}`
    : stripped;
}

export function sameFsPath(a: string | null | undefined, b: string | null | undefined): boolean {
  if (!a || !b) {
    return false;
  }
  const na = normalizeFsPath(a);
  const nb = normalizeFsPath(b);
  if (!na || !nb) {
    return false;
  }
  if (na === nb) {
    return true;
  }
  if (/^[a-z]:\//.test(na) && /^[a-z]:\//.test(nb)) {
    return na.toLowerCase() === nb.toLowerCase();
  }
  return false;
}

export function diagnosticKey(diag: LspDiagnostic): string {
  const serverTag = diag.serverKind ?? diag.source ?? '';
  return `${diag.uri}:${serverTag}:${diag.range.start.line}:${diag.range.start.column}:${diag.code ?? ''}:${diag.message}`;
}

export function formatDiagnosticFileName(uri: string): string {
  const clean = normalizeFsPath(uri);
  const idx = clean.lastIndexOf('/');
  return idx >= 0 ? clean.slice(idx + 1) : clean;
}

export function formatDiagnosticRelativePath(uri: string, workspaceRoot?: string | null): string {
  const clean = normalizeFsPath(uri);
  const normalizedRoot = workspaceRoot ? normalizeFsPath(workspaceRoot) : '';
  if (normalizedRoot && clean.startsWith(`${normalizedRoot}/`)) {
    return clean.slice(normalizedRoot.length + 1);
  }
  if (clean.startsWith('/workspace/dev-commander/')) {
    return clean.slice('/workspace/dev-commander/'.length);
  }
  return clean;
}

export function formatSeverityLabel(severity: DiagnosticSeverity): string {
  switch (severity) {
    case 'error':
      return 'Error';
    case 'warning':
      return 'Warning';
    case 'information':
      return 'Info';
    case 'hint':
      return 'Hint';
  }
}

export function formatServerStateLabel(state: LspServerState): string {
  switch (state) {
    case 'ready':
      return 'Ready';
    case 'indexing':
      return 'Indexing';
    case 'starting':
      return 'Starting';
    case 'stopped':
      return 'Stopped';
    case 'error':
      return 'Error';
  }
}

export function buildFallbackWorkspaceEditPreview(
  edit: LspWorkspaceEdit,
  label?: string | null,
): LspWorkspaceEditPreview {
  const fileEdits = Object.entries(edit.changes).map(([uri, edits]) => ({
    uri,
    path: fileUriToPath(uri),
    editCount: edits.length,
    beforeSnippet: '',
    afterSnippet: edits.map((e) => e.newText).join('\n'),
  }));
  const resourceOperations: LspResourceOperationPreview[] = (edit.resourceOperations ?? []).map(
    (op) => {
      switch (op.kind) {
        case 'createFile':
          return {
            kind: 'createFile' as const,
            path: fileUriToPath(op.uri),
            targetPath: null,
            detail: op.overwrite ? 'Create file (overwrite)' : 'Create file',
          };
        case 'renameFile':
          return {
            kind: 'renameFile' as const,
            path: fileUriToPath(op.oldUri),
            targetPath: fileUriToPath(op.newUri),
            detail: `Rename to ${fileUriToPath(op.newUri)}`,
          };
        case 'deleteFile':
          return {
            kind: 'deleteFile' as const,
            path: fileUriToPath(op.uri),
            targetPath: null,
            detail: op.recursive ? 'Delete recursively' : 'Delete file',
          };
      }
    },
  );
  return {
    label: label ?? null,
    fileEdits,
    resourceOperations,
    warnings: [],
  };
}

export function serverInstanceKey(status: {
  readonly kind: LspServerKind;
  readonly workspaceRoot?: string | null;
}): string {
  return `${status.kind}::${normalizeFsPath(status.workspaceRoot ?? '')}`;
}

export function shortLspLabel(kind: LspServerKind): string {
  switch (kind) {
    case 'typeScript':
      return 'TS';
    case 'eslint':
      return 'ESLint';
    case 'angular':
      return 'Angular';
    case 'vue':
      return 'Vue';
    case 'rustAnalyzer':
      return 'Rust';
    case 'java':
      return 'Java';
    case 'html':
      return 'HTML';
    case 'css':
      return 'CSS';
    case 'json':
      return 'JSON';
    case 'tailwind':
      return 'Tailwind';
    case 'svelte':
      return 'Svelte';
    case 'sql':
      return 'SQL';
    case 'python':
      return 'Python';
    case 'pythonRuff':
      return 'Ruff';
    case 'go':
      return 'Go';
    case 'clangd':
      return 'C/C++';
    case 'cSharp':
      return 'C#';
    case 'php':
      return 'PHP';
    case 'ruby':
      return 'Ruby';
    case 'kotlin':
      return 'Kotlin';
    case 'swift':
      return 'Swift';
    case 'bash':
      return 'Bash';
    case 'yaml':
      return 'YAML';
    case 'toml':
      return 'TOML';
    case 'dockerfile':
      return 'Docker';
    case 'lua':
      return 'Lua';
    case 'zig':
      return 'Zig';
    case 'terraform':
      return 'HCL';
    case 'graphQl':
      return 'GraphQL';
    case 'protobuf':
      return 'Proto';
    case 'custom':
      return 'Custom';
  }
}
