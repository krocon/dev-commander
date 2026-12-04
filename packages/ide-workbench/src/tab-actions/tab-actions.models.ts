export type CopyReferenceFormatId =
  | 'absolutePath'
  | 'fileName'
  | 'contentRootPath'
  | 'repoRootPath'
  | 'pathWithLineCol'
  | 'remotePermalink';

export interface CopyReferenceOption {
  readonly id: CopyReferenceFormatId;
  readonly keyIndex: number;
  readonly label: string;
  readonly description: string;
  readonly value: string;
  readonly available: boolean;
}

export interface CopyPathContext {
  readonly filePath: string;
  readonly workspaceRoot?: string | null;
  readonly repoRoot?: string | null;
  readonly line?: number | null;
  readonly column?: number | null;
  readonly remoteRepoUrl?: string | null;
  readonly branchOrCommit?: string | null;
}

export interface CopyPathCopiedEvent {
  readonly option: CopyReferenceOption;
  readonly clipboardSuccess: boolean;
}

export type GistVisibility = 'secret' | 'public';

export type GistProvider = 'github' | 'gitlab';

export interface CreateGistDraft {
  readonly fileName: string;
  readonly description: string;
  readonly content: string;
  readonly visibility: GistVisibility;
  readonly provider: GistProvider;
  readonly openInBrowser: boolean;
  readonly copyUrlToClipboard: boolean;
  readonly selectionOnly?: boolean;
}

export interface CreateGistResult {
  readonly id: string;
  readonly provider: GistProvider;
  readonly visibility: GistVisibility;
  readonly fileName: string;
  readonly description: string;
  readonly url: string;
  readonly createdAtIso: string;
  readonly openInBrowser: boolean;
  readonly copiedUrl: boolean;
}

export type EditorTabPlacement = 'top' | 'bottom' | 'left' | 'right' | 'none';
export type EditorTabCloseButtonPosition = 'left' | 'right' | 'none';
export type EditorTabLimitPolicy = 'closeUnused' | 'closeNonModifiedFirst';
export type EditorTabCloseActivationPolicy = 'mostRecentlyUsed' | 'rightNeighbor' | 'leftNeighbor';

export interface EditorTabsSettingsModel {
  readonly placement: EditorTabPlacement;
  readonly singleRow: boolean;
  readonly pinnedInSeparateRow: boolean;
  readonly hideFileExtension: boolean;
  readonly showDirectoryForNonUnique: boolean;
  readonly markModified: boolean;
  readonly vcsColorOnTabTitle: boolean;
  readonly colorCodedTabs: boolean;
  readonly closeButtonPosition: EditorTabCloseButtonPosition;
  readonly tabLimit: number;
  readonly limitPolicy: EditorTabLimitPolicy;
  readonly activationAfterClose: EditorTabCloseActivationPolicy;
  readonly enablePreviewTab: boolean;
  readonly openDeclarationInSameTab: boolean;
}

export const DEFAULT_EDITOR_TABS_SETTINGS: EditorTabsSettingsModel = {
  placement: 'top',
  singleRow: true,
  pinnedInSeparateRow: false,
  hideFileExtension: false,
  showDirectoryForNonUnique: true,
  markModified: true,
  vcsColorOnTabTitle: true,
  colorCodedTabs: false,
  closeButtonPosition: 'right',
  tabLimit: 20,
  limitPolicy: 'closeUnused',
  activationAfterClose: 'mostRecentlyUsed',
  enablePreviewTab: true,
  openDeclarationInSameTab: false,
};

export interface LocalHistoryLabelEvent {
  readonly filePath: string;
  readonly label: string;
  readonly notes?: string;
  readonly timestampMs: number;
}

function normalizeSlashes(rawPath: string): string {
  return rawPath.replace(/\\/g, '/').replace(/\/+$/, '');
}

function makeRelativePath(fullPath: string, rootPath: string | null | undefined): string | null {
  if (!rootPath) {
    return null;
  }
  const normalizedFull = normalizeSlashes(fullPath);
  const normalizedRoot = normalizeSlashes(rootPath);
  if (!normalizedRoot) {
    return null;
  }
  const prefix = `${normalizedRoot}/`;
  if (normalizedFull.startsWith(prefix)) {
    return normalizedFull.slice(prefix.length);
  }
  if (normalizedFull === normalizedRoot) {
    return '.';
  }
  return null;
}

export function buildCopyReferenceOptions(
  context: CopyPathContext,
): readonly CopyReferenceOption[] {
  const normalizedFull = normalizeSlashes(context.filePath.trim());
  const lastSlash = normalizedFull.lastIndexOf('/');
  const fileName = lastSlash >= 0 ? normalizedFull.slice(lastSlash + 1) : normalizedFull;

  const contentRootRel = makeRelativePath(normalizedFull, context.workspaceRoot) ?? fileName;
  const repoRootRel =
    makeRelativePath(normalizedFull, context.repoRoot ?? context.workspaceRoot) ?? contentRootRel;

  const validLine =
    typeof context.line === 'number' && Number.isFinite(context.line) && context.line > 0
      ? Math.floor(context.line)
      : null;
  const validCol =
    typeof context.column === 'number' && Number.isFinite(context.column) && context.column > 0
      ? Math.floor(context.column)
      : null;

  const lineColSuffix =
    validLine !== null ? (validCol !== null ? `:${validLine}:${validCol}` : `:${validLine}`) : '';
  const pathWithLineCol = `${repoRootRel}${lineColSuffix}`;

  const cleanRemote =
    context.remoteRepoUrl
      ?.trim()
      .replace(/\/+$/, '')
      .replace(/\.git$/, '') ?? '';
  const refName = context.branchOrCommit?.trim() || 'main';
  const hasRemote = cleanRemote.length > 0 && repoRootRel.length > 0;
  const isGitLab = cleanRemote.toLowerCase().includes('gitlab');
  const blobSegment = isGitLab ? `/-/blob/${refName}` : `/blob/${refName}`;
  const lineAnchor = validLine !== null ? `#L${validLine}` : '';
  const remotePermalink = hasRemote
    ? `${cleanRemote}${blobSegment}/${repoRootRel}${lineAnchor}`
    : '';

  return [
    {
      id: 'absolutePath',
      keyIndex: 1,
      label: 'Absolute Path',
      description: 'Full filesystem path',
      value: normalizedFull,
      available: normalizedFull.length > 0,
    },
    {
      id: 'fileName',
      keyIndex: 2,
      label: 'File Name',
      description: 'Basename with extension',
      value: fileName,
      available: fileName.length > 0,
    },
    {
      id: 'contentRootPath',
      keyIndex: 3,
      label: 'Path From Content Root',
      description: 'Relative to active workspace folder',
      value: contentRootRel,
      available: contentRootRel.length > 0,
    },
    {
      id: 'repoRootPath',
      keyIndex: 4,
      label: 'Path From Repository Root',
      description: 'Relative to Git repository root',
      value: repoRootRel,
      available: repoRootRel.length > 0,
    },
    {
      id: 'pathWithLineCol',
      keyIndex: 5,
      label: 'Path With Line:Column',
      description: 'Repository path with active caret location',
      value: pathWithLineCol,
      available: pathWithLineCol.length > 0,
    },
    {
      id: 'remotePermalink',
      keyIndex: 6,
      label: 'Remote Permalink #L',
      description: 'GitHub/GitLab blob URL with line anchor',
      value: hasRemote ? remotePermalink : '(no Git remote configured)',
      available: hasRemote,
    },
  ];
}
