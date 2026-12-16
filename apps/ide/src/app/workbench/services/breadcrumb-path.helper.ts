import type { BreadcrumbSegment } from '@dev-commander/ui-kit';

export interface BreadcrumbProjectRoot {
  readonly name: string;
  readonly rootPath: string;
}

const WIN = /^[A-Za-z]:\//;
const HOME = /^((?:\/Users|\/home|[A-Za-z]:\/Users)\/[^/]+)(\/.*)?$/i;

export function normalizeBreadcrumbPath(raw: string): string {
  const s = raw.replace(/\\/g, '/').trim();
  if (!s || s === '/') return s;
  const t = s.replace(/\/+$/, '');
  return /^[A-Za-z]:$/.test(t) ? `${t}/` : t;
}

const join = (a: string, b: string): string => (a.endsWith('/') ? `${a}${b}` : `${a}/${b}`);
const base = (p: string): string => {
  const c = p.replace(/\/+$/, '');
  return c.slice(c.lastIndexOf('/') + 1);
};

function chain(
  root: string,
  rootLabel: string,
  parts: readonly string[],
  isProjectRoot: boolean,
): BreadcrumbSegment[] {
  const out: BreadcrumbSegment[] = [
    { id: root, label: rootLabel, path: root, isDir: true, isFile: false, isProjectRoot },
  ];
  let cur = root;
  for (let i = 0; i < parts.length; i += 1) {
    cur = join(cur, parts[i]);
    const isFile = i === parts.length - 1;
    out.push({ id: cur, label: parts[i], path: cur, isDir: !isFile, isFile });
  }
  return out;
}

export function buildProjectBreadcrumbSegments(
  rawFilePath: string,
  openProjects: readonly BreadcrumbProjectRoot[],
  activeProject: BreadcrumbProjectRoot | null = null,
  fallbackRoot = '',
): readonly BreadcrumbSegment[] {
  const file = normalizeBreadcrumbPath(rawFilePath);
  if (!file) return [];

  const seen = new Set<string>();
  const roots: BreadcrumbProjectRoot[] = [];
  for (const p of [
    ...openProjects,
    activeProject,
    fallbackRoot ? { name: base(fallbackRoot), rootPath: fallbackRoot } : null,
  ]) {
    const r = p ? normalizeBreadcrumbPath(p.rootPath) : '';
    if (r && !seen.has(r)) {
      seen.add(r);
      roots.push({ name: p?.name.trim() || base(r) || r, rootPath: r });
    }
  }
  roots.sort((a, b) => b.rootPath.length - a.rootPath.length);

  const isWin = WIN.test(file);
  const owner = roots.find(({ rootPath: r }) => {
    const ci = isWin || WIN.test(r);
    const a = ci ? file.toLowerCase() : file;
    const b = ci ? r.toLowerCase() : r;
    return a === b || a.startsWith(b.endsWith('/') ? b : `${b}/`);
  });
  if (owner) {
    const r = owner.rootPath;
    const rel = file.length > r.length ? file.slice(r.endsWith('/') ? r.length : r.length + 1) : '';
    return chain(r, owner.name, rel.split('/').filter(Boolean), true);
  }

  if (!file.startsWith('/') && !isWin) {
    const parts = file.split('/').filter(Boolean);
    const byName = roots.find((r) => parts[0] === r.name || parts[0] === base(r.rootPath));
    if (byName) return chain(byName.rootPath, byName.name, parts.slice(1), true);
    const def =
      (activeProject &&
        roots.find((r) => r.rootPath === normalizeBreadcrumbPath(activeProject.rootPath))) ||
      roots[0];
    if (parts.length > 1 && def) return chain(def.rootPath, def.name, parts, true);
    return parts.map((label, i) => {
      const path = parts.slice(0, i + 1).join('/');
      return { id: path, label, path, isFile: i === parts.length - 1, isDir: i < parts.length - 1 };
    });
  }

  const home = HOME.exec(file);
  const parts = (home ? (home[2] ?? '') : file).split('/').filter(Boolean);
  const segs = home
    ? chain(home[1], '~', parts, false)
    : parts.map((label, i, arr) => {
        const path = isWin
          ? `${arr[0]}/${arr.slice(1, i + 1).join('/')}`.replace(/\/$/, i === 0 ? '/' : '')
          : `/${arr.slice(0, i + 1).join('/')}`;
        return { id: path, label, path, isDir: i < arr.length - 1, isFile: i === arr.length - 1 };
      });
  if (segs.length <= 5) return segs;
  const col = segs[segs.length - 4];
  return [
    segs[0],
    { id: `${col.path}::ellipsis`, label: '...', path: col.path, isDir: true, isFile: false },
    ...segs.slice(-3),
  ];
}
