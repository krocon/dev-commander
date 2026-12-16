import type {
  ProjectMetadata,
  ProjectTreeNode,
  WorkspaceBackendApi,
} from '@dev-commander/ide-workbench/tokens';
import type { BreadcrumbPickerEntry } from '@dev-commander/ui-kit';
import { normalizeBreadcrumbPath } from './breadcrumb-path.helper';

export function mapTreeNodesToBreadcrumbEntries(
  nodes: readonly ProjectTreeNode[],
  hideIgnoredFiles: boolean,
): readonly BreadcrumbPickerEntry[] {
  return nodes
    .filter((n) => {
      const lower = n.name.toLowerCase();
      return lower !== '.ds_store' && lower !== 'thumbs.db' && (!hideIgnoredFiles || !n.isIgnored);
    })
    .map((n) => {
      const path = normalizeBreadcrumbPath(n.path) || n.path;
      return {
        id: path || n.name,
        label: n.name,
        path,
        isDir: n.isDir,
        isHidden: n.isHidden,
        isIgnored: n.isIgnored,
      };
    });
}

export async function loadBreadcrumbDirectoryEntries(
  backend: WorkspaceBackendApi | null,
  dirPath: string,
  openProjects: readonly ProjectMetadata[],
  activeProject: ProjectMetadata | null,
  fallbackRoot: string,
  hideIgnoredFiles: boolean,
): Promise<readonly BreadcrumbPickerEntry[]> {
  const cleanDir = normalizeBreadcrumbPath(dirPath);
  if (!backend || !cleanDir) {
    return [];
  }
  const owner =
    [...openProjects]
      .sort((a, b) => b.rootPath.length - a.rootPath.length)
      .find((project) => {
        const cleanRoot = normalizeBreadcrumbPath(project.rootPath);
        const prefix = cleanRoot.endsWith('/') ? cleanRoot : `${cleanRoot}/`;
        return cleanDir === cleanRoot || cleanDir.startsWith(prefix);
      }) ?? activeProject;
  const projectRoot = owner?.rootPath ?? (fallbackRoot || cleanDir);
  const marks = owner?.marks ?? {};
  try {
    const nodes = await backend.readDirectoryTreeNode(projectRoot, cleanDir, marks);
    return mapTreeNodesToBreadcrumbEntries(nodes, hideIgnoredFiles);
  } catch {
    return [];
  }
}
