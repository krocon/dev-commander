/** Normalizes a repository-relative path: forward slashes, no leading `./` or `/`, no trailing `/`. */
export function normalizeGitRelPath(path: string): string {
  const cleaned = path
    .trim()
    .replace(/\\/g, '/')
    .replace(/^(?:\.\/)+/, '')
    .replace(/^\/+/, '')
    .replace(/\/+$/, '');
  return cleaned === '.' ? '' : cleaned;
}

/**
 * True when `filePath` is `scopePath` itself or lies below the directory `scopePath`.
 * An empty scope (or `.`) addresses the whole repository.
 */
export function isWithinGitPath(filePath: string, scopePath: string): boolean {
  const scope = normalizeGitRelPath(scopePath);
  if (!scope) {
    return true;
  }
  const file = normalizeGitRelPath(filePath);
  return file === scope || file.startsWith(`${scope}/`);
}

export function isWithinAnyGitPath(filePath: string, scopePaths: readonly string[]): boolean {
  return scopePaths.some((scope) => isWithinGitPath(filePath, scope));
}
