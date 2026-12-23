import { GitStatusLookup } from './project-explorer-git-index';
import { getFileBadge } from './project-explorer.helpers';
import {
  FlatTreeRow,
  GitFileStatus,
  ProjectMetadata,
  ProjectTreeNode,
} from './project-explorer.models';

export const DEFAULT_BROWSER_GIT_STATUSES: readonly (readonly [string, GitFileStatus])[] = [
  ['/workspace/dev-commander/apps/ide/src/app.component.ts', 'modified'],
  ['/workspace/dev-commander/crates/dc-core/src/workspace.rs', 'added'],
  ['/workspace/dev-commander/crates/dc-core/src/local_history.rs', 'untracked'],
  ['/workspace/dev-commander/dist', 'ignored'],
];

export interface BuildVisibleTreeRowsParams {
  readonly projects: readonly ProjectMetadata[];
  readonly expanded: ReadonlySet<string>;
  readonly loading: ReadonlySet<string>;
  readonly childrenByPath: ReadonlyMap<string, readonly ProjectTreeNode[]>;
  readonly gitMap: GitStatusLookup;
  readonly query: string;
  readonly hideIgnored: boolean;
  readonly extraExcluded: readonly string[];
}

export function isInsideRoot(rootPath: string, candidate: string): boolean {
  const root = rootPath.replace(/[\\/]+$/, '');
  return (
    candidate === rootPath ||
    candidate === root ||
    candidate.startsWith(`${root}/`) ||
    candidate.startsWith(`${root}\\`)
  );
}

export function createProjectRootNode(project: ProjectMetadata): ProjectTreeNode {
  return {
    name: project.name,
    path: project.rootPath,
    relativePath: '',
    isDir: true,
    isSymlink: false,
    size: 0,
    fileKind: 'directory',
    extension: null,
    isHidden: false,
    isIgnored: false,
    isExcluded: false,
    directoryMark: null,
    hasChildren: true,
  };
}

export function buildVisibleTreeRows(params: BuildVisibleTreeRowsParams): readonly FlatTreeRow[] {
  const { projects, expanded, loading, childrenByPath, gitMap, query, hideIgnored, extraExcluded } =
    params;
  const rows: FlatTreeRow[] = [];

  const visitChildren = (project: ProjectMetadata, parentPath: string, depth: number): void => {
    const children = childrenByPath.get(parentPath) ?? [];
    for (const rawNode of children) {
      if (hideIgnored && rawNode.isIgnored) {
        continue;
      }
      const matchedExcluded =
        rawNode.isExcluded ||
        extraExcluded.some(
          (pat) =>
            rawNode.name === pat ||
            rawNode.relativePath === pat ||
            rawNode.relativePath.startsWith(`${pat}/`),
        );
      const node =
        matchedExcluded === rawNode.isExcluded ? rawNode : { ...rawNode, isExcluded: true };
      const isExpanded = node.isDir && expanded.has(node.path);
      const gitStatus = gitMap.statusFor(node);

      if (query.length > 0) {
        const matchesSelf =
          node.name.toLowerCase().includes(query) ||
          node.relativePath.toLowerCase().includes(query);
        const descendantRows: FlatTreeRow[] = [];
        if (node.isDir && childrenByPath.has(node.path)) {
          collectMatchingDescendants(
            project,
            node.path,
            depth + 1,
            query,
            childrenByPath,
            expanded,
            loading,
            gitMap,
            descendantRows,
          );
        }
        if (!matchesSelf && descendantRows.length === 0) {
          continue;
        }
        rows.push({
          id: `${project.id}::${node.path}`,
          projectId: project.id,
          projectRoot: project.rootPath,
          node,
          depth,
          expanded: isExpanded || descendantRows.length > 0,
          loading: loading.has(node.path),
          gitStatus,
          badge: getFileBadge(node),
        });
        rows.push(...descendantRows);
      } else {
        rows.push({
          id: `${project.id}::${node.path}`,
          projectId: project.id,
          projectRoot: project.rootPath,
          node,
          depth,
          expanded: isExpanded,
          loading: loading.has(node.path),
          gitStatus,
          badge: getFileBadge(node),
        });
        if (isExpanded) {
          visitChildren(project, node.path, depth + 1);
        }
      }
    }
  };

  for (const project of projects) {
    const rootNode = createProjectRootNode(project);
    const isExpanded = expanded.has(project.rootPath);
    rows.push({
      id: `${project.id}::root`,
      projectId: project.id,
      projectRoot: project.rootPath,
      node: rootNode,
      depth: 0,
      expanded: isExpanded || query.length > 0,
      loading: loading.has(project.rootPath),
      gitStatus: 'clean',
      badge: { label: project.monogram, variant: 'project' },
    });
    if (isExpanded || query.length > 0) {
      visitChildren(project, project.rootPath, 1);
    }
  }

  return rows;
}

function collectMatchingDescendants(
  project: ProjectMetadata,
  parentPath: string,
  depth: number,
  query: string,
  childrenByPath: ReadonlyMap<string, readonly ProjectTreeNode[]>,
  expanded: ReadonlySet<string>,
  loading: ReadonlySet<string>,
  gitMap: GitStatusLookup,
  out: FlatTreeRow[],
): void {
  const children = childrenByPath.get(parentPath) ?? [];
  for (const node of children) {
    const matchesSelf =
      node.name.toLowerCase().includes(query) || node.relativePath.toLowerCase().includes(query);
    const nested: FlatTreeRow[] = [];
    if (node.isDir && childrenByPath.has(node.path)) {
      collectMatchingDescendants(
        project,
        node.path,
        depth + 1,
        query,
        childrenByPath,
        expanded,
        loading,
        gitMap,
        nested,
      );
    }
    if (matchesSelf || nested.length > 0) {
      out.push({
        id: `${project.id}::${node.path}`,
        projectId: project.id,
        projectRoot: project.rootPath,
        node,
        depth,
        expanded: node.isDir && (expanded.has(node.path) || nested.length > 0),
        loading: loading.has(node.path),
        gitStatus: gitMap.statusFor(node),
        badge: getFileBadge(node),
      });
      out.push(...nested);
    }
  }
}
