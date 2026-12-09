import type {
  BranchRef,
  BranchTreeNode,
  CommitEntry,
  CommitGraphRow,
  GraphEdge,
} from './git-backend.api';

const GRAPH_COLOR_COUNT = 8;

interface TrieNode {
  readonly folders: Map<string, TrieNode>;
  readonly leaves: Map<string, BranchRef>;
}

/**
 * Deterministically groups flat branch/tag references into `HEAD`, `Local`, `Remote`, and `Tags`
 * sections with nested prefix folders (`feat/`, `fix/`, `origin/`).
 */
export function buildBranchTree(refs: readonly BranchRef[]): BranchTreeNode[] {
  const sections: BranchTreeNode[] = [];
  const headRef = refs.find((r) => r.isHead);
  if (headRef) {
    sections.push({
      id: 'section:head',
      label: `HEAD (${headRef.name})`,
      fullName: headRef.name,
      kind: headRef.kind,
      isFolder: false,
      isHead: true,
      targetHash: headRef.targetHash,
      children: [],
    });
  }

  sections.push({
    id: 'section:local',
    label: 'Local',
    kind: 'local',
    isFolder: true,
    isHead: false,
    children: buildPrefixChildren(
      'local',
      refs.filter((r) => r.kind === 'local'),
    ),
  });

  sections.push({
    id: 'section:remote',
    label: 'Remote',
    kind: 'remote',
    isFolder: true,
    isHead: false,
    children: buildPrefixChildren(
      'remote',
      refs.filter((r) => r.kind === 'remote'),
    ),
  });

  sections.push({
    id: 'section:tags',
    label: 'Tags',
    kind: 'tag',
    isFolder: true,
    isHead: false,
    children: buildPrefixChildren(
      'tag',
      refs.filter((r) => r.kind === 'tag'),
    ),
  });

  return sections;
}

function buildPrefixChildren(prefix: string, refs: readonly BranchRef[]): BranchTreeNode[] {
  const root: TrieNode = { folders: new Map(), leaves: new Map() };

  for (const ref of refs) {
    const segments = ref.name.split('/').filter((s) => s.length > 0);
    if (segments.length === 0) {
      continue;
    }
    let cursor = root;
    for (let i = 0; i < segments.length - 1; i++) {
      const seg = segments[i];
      let next = cursor.folders.get(seg);
      if (!next) {
        next = { folders: new Map(), leaves: new Map() };
        cursor.folders.set(seg, next);
      }
      cursor = next;
    }
    cursor.leaves.set(segments[segments.length - 1], ref);
  }

  return flattenTrie(root, prefix);
}

function flattenTrie(node: TrieNode, idPrefix: string): BranchTreeNode[] {
  const result: BranchTreeNode[] = [];

  const folderNames = [...node.folders.keys()].sort((a, b) => a.localeCompare(b));
  for (const name of folderNames) {
    const child = node.folders.get(name);
    if (!child) {
      continue;
    }
    const id = `${idPrefix}/${name}`;
    result.push({
      id,
      label: name,
      isFolder: true,
      isHead: false,
      children: flattenTrie(child, id),
    });
  }

  const leafNames = [...node.leaves.keys()].sort((a, b) => a.localeCompare(b));
  for (const name of leafNames) {
    const branch = node.leaves.get(name);
    if (!branch) {
      continue;
    }
    result.push({
      id: `${idPrefix}/${name}`,
      label: name,
      fullName: branch.name,
      kind: branch.kind,
      isFolder: false,
      isHead: branch.isHead,
      targetHash: branch.targetHash,
      children: [],
    });
  }

  return result;
}

/**
 * Deterministic O(N) Metro branch-graph lane & edge computation mirrored from `crates/dc-git`.
 */
export function computeGraphRows(commits: readonly CommitEntry[]): CommitGraphRow[] {
  const laneExpected: (string | null)[] = [];
  const laneColors: number[] = [];
  const hashToLane = new Map<string, number>();
  let nextColor = 0;

  const allocateLane = (): { lane: number; color: number } => {
    const color = nextColor % GRAPH_COLOR_COUNT;
    nextColor += 1;
    const freeIdx = laneExpected.findIndex((slot) => slot === null);
    if (freeIdx >= 0) {
      laneColors[freeIdx] = color;
      return { lane: freeIdx, color };
    }
    laneExpected.push(null);
    laneColors.push(color);
    return { lane: laneExpected.length - 1, color };
  };

  const releaseLane = (lane: number): void => {
    if (lane < laneExpected.length) {
      laneExpected[lane] = null;
    }
    while (laneExpected.length > 0 && laneExpected[laneExpected.length - 1] === null) {
      laneExpected.pop();
      laneColors.pop();
    }
  };

  const rows: CommitGraphRow[] = [];

  for (const commit of commits) {
    let commitLane: number;
    let commitColor: number;
    const mapped = hashToLane.get(commit.hash);
    if (mapped !== undefined) {
      hashToLane.delete(commit.hash);
      commitLane = mapped;
      commitColor = laneColors[mapped] ?? 0;
    } else {
      const alloc = allocateLane();
      commitLane = alloc.lane;
      commitColor = alloc.color;
    }

    const activeLanes: number[] = [];
    const edges: GraphEdge[] = [];

    for (let i = 0; i < laneExpected.length; i++) {
      if (i === commitLane) {
        activeLanes.push(i);
      } else if (laneExpected[i] !== null) {
        activeLanes.push(i);
        edges.push({ fromLane: i, toLane: i, colorIndex: laneColors[i] ?? 0 });
      }
    }

    if (commit.parents.length === 0) {
      releaseLane(commitLane);
    } else {
      const firstParent = commit.parents[0];
      const existingFirst = hashToLane.get(firstParent);
      if (existingFirst !== undefined) {
        edges.push({ fromLane: commitLane, toLane: existingFirst, colorIndex: commitColor });
        releaseLane(commitLane);
      } else {
        laneExpected[commitLane] = firstParent;
        hashToLane.set(firstParent, commitLane);
        edges.push({ fromLane: commitLane, toLane: commitLane, colorIndex: commitColor });
      }

      for (let p = 1; p < commit.parents.length; p++) {
        const parentHash = commit.parents[p];
        const existing = hashToLane.get(parentHash);
        if (existing !== undefined) {
          edges.push({
            fromLane: commitLane,
            toLane: existing,
            colorIndex: laneColors[existing] ?? commitColor,
          });
        } else {
          const alloc = allocateLane();
          laneExpected[alloc.lane] = parentHash;
          hashToLane.set(parentHash, alloc.lane);
          edges.push({
            fromLane: commitLane,
            toLane: alloc.lane,
            colorIndex: alloc.color,
          });
        }
      }
    }

    rows.push({
      commit: { ...commit, lane: commitLane },
      lane: commitLane,
      colorIndex: commitColor,
      edges,
      activeLanes,
    });
  }

  return rows;
}
