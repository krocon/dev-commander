import type { BranchRef, ChangedFileEntry, CommitEntry, WorkingTreeFile } from './git-backend.api';

export interface StoredCommitRecord {
  readonly commit: CommitEntry;
  readonly authorEmail: string;
  readonly body: string;
  readonly changedFiles: readonly ChangedFileEntry[];
  readonly fileDiffs: Readonly<Record<string, { readonly left: string; readonly right: string }>>;
}

export interface StoredWorkingFile extends WorkingTreeFile {
  readonly headContent: string;
  readonly workContent: string;
}

export function makeHash(seed: number): string {
  let h = (seed ^ 0x9e3779b9) >>> 0;
  const parts: string[] = [];
  for (let i = 0; i < 5; i += 1) {
    h = Math.imul(h ^ (h >>> 16), 0x85ebca6b) >>> 0;
    h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35) >>> 0;
    h = (h ^ (h >>> 16)) >>> 0;
    parts.push(h.toString(16).padStart(8, '0'));
    h = (h + 0x9e3779b9 + i * 0x7f4a7c15) >>> 0;
  }
  return parts.join('');
}

export function buildInitialCommits(): StoredCommitRecord[] {
  const h = (n: number) => makeHash(1000 + n);

  const specs: {
    id: number;
    parents: number[];
    author: string;
    email: string;
    timestamp: string;
    subject: string;
    body: string;
    refs: string[];
    files: ChangedFileEntry[];
    diffs?: Record<string, { left: string; right: string }>;
  }[] = [
    {
      id: 32,
      parents: [31, 30],
      author: 'Marc Kronberg',
      email: 'marc@dev-commander.dev',
      timestamp: '2026-12-04T18:42:00Z',
      subject: "Merge branch 'feat/super-editor' into main",
      body: 'Integrates structured Tree-sitter folding and multi-caret editor frames into main.',
      refs: ['HEAD', 'main', 'origin/main', 'v0.2.0'],
      files: [
        {
          path: 'crates/dc-editor-core/src/frame.rs',
          status: 'modified',
          additions: 48,
          deletions: 12,
        },
        {
          path: 'packages/super-editor/src/super-editor.component.ts',
          status: 'modified',
          additions: 94,
          deletions: 19,
        },
      ],
      diffs: {
        'crates/dc-editor-core/src/frame.rs': {
          left: [
            'pub struct EditorFrame {',
            '    pub first_line: usize,',
            '    pub lines: Vec<String>,',
            '}',
            '',
            'pub fn slice_frame(lines: &[String], start: usize, count: usize) -> EditorFrame {',
            '    EditorFrame {',
            '        first_line: start,',
            '        lines: lines.iter().skip(start).take(count).cloned().collect(),',
            '    }',
            '}',
          ].join('\n'),
          right: [
            'pub struct EditorFrame {',
            '    pub first_line: usize,',
            '    pub lines: Vec<String>,',
            '    pub folded_ranges: Vec<(usize, usize)>,',
            '    pub active_carets: usize,',
            '}',
            '',
            'pub fn slice_frame(lines: &[String], start: usize, count: usize) -> EditorFrame {',
            '    EditorFrame {',
            '        first_line: start,',
            '        lines: lines.iter().skip(start).take(count).cloned().collect(),',
            '        folded_ranges: Vec::new(),',
            '        active_carets: 1,',
            '    }',
            '}',
          ].join('\n'),
        },
        'packages/super-editor/src/super-editor.component.ts': {
          left: [
            'export class SuperEditorComponent {',
            '  readonly mode = signal<"source" | "preview">("source");',
            '  readonly lineNumbers = input<boolean>(true);',
            '}',
          ].join('\n'),
          right: [
            'export class SuperEditorComponent {',
            '  readonly mode = signal<"source" | "tree" | "split" | "preview">("source");',
            '  readonly lineNumbers = input<"absolute" | "relative" | "hybrid">("absolute");',
            '  readonly showGutterDiff = input<boolean>(true);',
            '}',
          ].join('\n'),
        },
      },
    },
    {
      id: 31,
      parents: [29, 28],
      author: 'Elena Voss',
      email: 'elena@dev-commander.dev',
      timestamp: '2026-12-04T17:15:00Z',
      subject: "Merge branch 'fix/pty-cleanup' into main",
      body: 'Ensures PTY child processes terminate cleanly on tab close across macOS and Windows.',
      refs: [],
      files: [
        {
          path: 'crates/dc-shell/src/pty.rs',
          status: 'modified',
          additions: 31,
          deletions: 7,
        },
      ],
    },
    {
      id: 30,
      parents: [27],
      author: 'Marc Kronberg',
      email: 'marc@dev-commander.dev',
      timestamp: '2026-12-04T16:50:00Z',
      subject: 'feat(super-editor): wire Tree-sitter fold ranges into viewport frame',
      body: 'Computes foldable AST blocks in dc-editor-core and streams collapsed line maps.',
      refs: ['feat/super-editor', 'origin/feat/super-editor'],
      files: [
        {
          path: 'crates/dc-editor-core/src/folding.rs',
          status: 'added',
          additions: 142,
          deletions: 0,
        },
        {
          path: 'crates/dc-editor-core/src/frame.rs',
          status: 'modified',
          additions: 22,
          deletions: 5,
        },
      ],
    },
    {
      id: 29,
      parents: [26],
      author: 'Lukas Meyer',
      email: 'lukas@dev-commander.dev',
      timestamp: '2026-12-04T15:30:00Z',
      subject: 'feat(git-browser): add O(N) Metro branch graph layout in dc-git',
      body: 'Replaces O(N*L) scan with hash-indexed lane allocation and min-heap slot recycling.',
      refs: ['feat/metro-graph'],
      files: [
        { path: 'crates/dc-git/src/graph.rs', status: 'added', additions: 188, deletions: 0 },
        { path: 'crates/dc-git/src/models.rs', status: 'added', additions: 165, deletions: 0 },
      ],
    },
    {
      id: 28,
      parents: [25],
      author: 'Elena Voss',
      email: 'elena@dev-commander.dev',
      timestamp: '2026-12-04T14:40:00Z',
      subject: 'fix(shell): reap PTY process group on session drop',
      body: 'Sends SIGHUP/SIGTERM on Unix and closes ConPTY handles on Windows when tabs close.',
      refs: ['fix/pty-cleanup', 'origin/fix/pty-cleanup'],
      files: [
        { path: 'crates/dc-shell/src/pty.rs', status: 'modified', additions: 27, deletions: 6 },
        {
          path: 'packages/shell-console/src/shell-console.component.ts',
          status: 'modified',
          additions: 14,
          deletions: 4,
        },
      ],
    },
    {
      id: 27,
      parents: [24],
      author: 'Marc Kronberg',
      email: 'marc@dev-commander.dev',
      timestamp: '2026-12-04T13:18:00Z',
      subject: 'feat(super-editor): support relative and hybrid gutter line numbers',
      body: 'Adds Absolute, Relative, and Hybrid line numbering options matching WebStorm.',
      refs: [],
      files: [
        {
          path: 'packages/super-editor/src/super-editor.component.ts',
          status: 'modified',
          additions: 63,
          deletions: 11,
        },
      ],
    },
    {
      id: 26,
      parents: [24],
      author: 'Hannah Stein',
      email: 'hannah@dev-commander.dev',
      timestamp: '2026-12-04T12:05:00Z',
      subject: 'feat(file-compare): add 3-way merge conflict resolution bar',
      body: 'Implements Accept Left, Accept Right, Accept Both, Accept Base, and Apply Non-Conflicting.',
      refs: [],
      files: [
        { path: 'crates/dc-diff/src/merge.rs', status: 'modified', additions: 118, deletions: 24 },
        {
          path: 'packages/file-compare/src/file-compare.component.ts',
          status: 'modified',
          additions: 136,
          deletions: 18,
        },
      ],
    },
    {
      id: 25,
      parents: [23],
      author: 'Elena Voss',
      email: 'elena@dev-commander.dev',
      timestamp: '2026-12-04T11:20:00Z',
      subject: 'fix(shell): flush partial UTF-8 sequences in ANSI stream decoder',
      body: 'Buffers incomplete multi-byte sequences across PTY read chunks.',
      refs: [],
      files: [
        { path: 'crates/dc-shell/src/ansi.rs', status: 'modified', additions: 39, deletions: 14 },
      ],
    },
    {
      id: 24,
      parents: [23, 22],
      author: 'Marc Kronberg',
      email: 'marc@dev-commander.dev',
      timestamp: '2026-12-04T10:02:00Z',
      subject: "Merge branch 'fix/theme-contrast' into main",
      body: 'Improves WCAG AA contrast ratios across Islands Light, Darcula, and Solarized themes.',
      refs: [],
      files: [
        {
          path: 'packages/ui-kit/styles/themes.css',
          status: 'modified',
          additions: 44,
          deletions: 44,
        },
      ],
    },
    {
      id: 23,
      parents: [21],
      author: 'Lukas Meyer',
      email: 'lukas@dev-commander.dev',
      timestamp: '2026-12-03T19:45:00Z',
      subject: 'feat(docker): stream container logs via channel pagination',
      body: 'Adds live tailing and registry tag browsing to dc-docker.',
      refs: [],
      files: [
        { path: 'crates/dc-docker/src/logs.rs', status: 'added', additions: 112, deletions: 0 },
      ],
    },
    {
      id: 22,
      parents: [20],
      author: 'Hannah Stein',
      email: 'hannah@dev-commander.dev',
      timestamp: '2026-12-03T18:10:00Z',
      subject: 'fix(ui-kit): tune CVD diff highlight palette for deuteranopia',
      body: 'Switches diff added/removed/modified colors to high-contrast blue/orange/magenta.',
      refs: ['fix/theme-contrast'],
      files: [
        {
          path: 'packages/ui-kit/styles/themes.css',
          status: 'modified',
          additions: 16,
          deletions: 12,
        },
      ],
    },
  ];

  const olderSubjects: readonly [string, string, string, string][] = [
    [
      'feat(search): add regex and glob filters to workspace find-in-files',
      'Lukas Meyer',
      'lukas@dev-commander.dev',
      'crates/dc-core/src/search.rs',
    ],
    [
      'feat(ui-kit): wrap GuiExpert Table in zoneless <dc-data-grid>',
      'Hannah Stein',
      'hannah@dev-commander.dev',
      'packages/ui-kit/src/components/data-grid.component.ts',
    ],
    [
      'feat(file-compare): render SVG Bezier hunk connectors in center gutter',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'packages/file-compare/src/file-compare.component.ts',
    ],
    [
      'refactor(dc-diff): optimize patience line diff for 50k+ line files',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'crates/dc-diff/src/diff.rs',
    ],
    [
      'feat(shell): add AI Agents dropdown for Claude Code, Gemini CLI, Codex',
      'Elena Voss',
      'elena@dev-commander.dev',
      'packages/shell-console/src/shell-console.component.ts',
    ],
    [
      'feat(workspace): persist recent projects and directory marks atomically',
      'Lukas Meyer',
      'lukas@dev-commander.dev',
      'crates/dc-core/src/workspace.rs',
    ],
    [
      'feat(ui-kit): implement modal dialog focus trap and Escape dismissal',
      'Hannah Stein',
      'hannah@dev-commander.dev',
      'packages/ui-kit/src/components/modal-dialog.component.ts',
    ],
    [
      'feat(keymap): add WebStorm, macOS, and VS Code keymap profiles',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'crates/dc-core/src/keymap.rs',
    ],
    [
      'feat(ui-kit): implement split-pane docking and bottom tool-window strip',
      'Hannah Stein',
      'hannah@dev-commander.dev',
      'packages/ui-kit/src/components/split-pane.component.ts',
    ],
    [
      'feat(dc-core): add local history snapshots before atomic file writes',
      'Lukas Meyer',
      'lukas@dev-commander.dev',
      'crates/dc-core/src/local_history.rs',
    ],
    [
      'feat(themes): curate 24 light and dark IDE themes and editor schemes',
      'Hannah Stein',
      'hannah@dev-commander.dev',
      'packages/ui-kit/src/themes.ts',
    ],
    [
      'feat(super-editor): fork editlicious rope buffer into dc-editor-core',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'crates/dc-editor-core/src/lib.rs',
    ],
    [
      'test(dc-core): add TempDir integration tests for atomic file I/O',
      'Elena Voss',
      'elena@dev-commander.dev',
      'crates/dc-core/src/fs.rs',
    ],
    [
      'feat(ui-kit): build command palette and Search Everywhere overlay',
      'Hannah Stein',
      'hannah@dev-commander.dev',
      'packages/ui-kit/src/components/command-palette.component.ts',
    ],
    [
      'feat(actions): add central ActionCatalogService and keyboard dispatcher',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'packages/ui-kit/src/actions/action-catalog.service.ts',
    ],
    [
      'chore(tauri): configure thin async command layer and capabilities',
      'Elena Voss',
      'elena@dev-commander.dev',
      'apps/ide/src-tauri/src/commands.rs',
    ],
    [
      'feat(dc-core): define structured DcError and camelCase IPC contracts',
      'Lukas Meyer',
      'lukas@dev-commander.dev',
      'crates/dc-core/src/error.rs',
    ],
    [
      'docs(architecture): document dual pnpm + Cargo workspace boundaries',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'docs/architecture.md',
    ],
    [
      'chore(lint): enable strict Angular 22 ESLint and Clippy -D warnings',
      'Elena Voss',
      'elena@dev-commander.dev',
      'eslint.config.js',
    ],
    [
      'feat(ide): bootstrap zoneless Angular 22 workbench shell',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'apps/ide/src/app/app.ts',
    ],
    [
      'chore(init): initialize Dev Commander monorepo workspace',
      'Marc Kronberg',
      'marc@dev-commander.dev',
      'Cargo.toml',
    ],
  ];

  for (let i = 0; i < olderSubjects.length; i++) {
    const id = 21 - i;
    const [subject, author, email, filePath] = olderSubjects[i];
    const day = Math.max(1, 3 - Math.floor(i / 7));
    const hour = String(22 - (i % 12)).padStart(2, '0');
    specs.push({
      id,
      parents: id > 1 ? [id - 1] : [],
      author,
      email,
      timestamp: `2026-12-0${day}T${hour}:15:00Z`,
      subject,
      body: `${subject}.\n\nVerified with pnpm check and Rust workspace tests.`,
      refs: id === 12 ? ['v0.1.0'] : [],
      files: [
        {
          path: filePath,
          status: id === 1 ? 'added' : 'modified',
          additions: 18 + (i % 7) * 9,
          deletions: id === 1 ? 0 : (i % 4) * 5,
        },
      ],
    });
  }

  return specs.map((spec) => {
    const hash = h(spec.id);
    const diffs: Record<string, { left: string; right: string }> = { ...(spec.diffs ?? {}) };
    for (const file of spec.files) {
      if (!diffs[file.path]) {
        diffs[file.path] = {
          left: [
            `// ${file.path} (before ${hash.slice(0, 7)})`,
            `export const revision = '${spec.parents[0] ? h(spec.parents[0]).slice(0, 7) : '0000000'}';`,
            `export const status = 'previous';`,
          ].join('\n'),
          right: [
            `// ${file.path} (${hash.slice(0, 7)})`,
            `export const revision = '${hash.slice(0, 7)}';`,
            `export const summary = '${spec.subject.replace(/'/g, '')}';`,
            `export const status = '${file.status}';`,
          ].join('\n'),
        };
      }
    }

    return {
      commit: {
        hash,
        shortHash: hash.slice(0, 7),
        author: spec.author,
        timestamp: spec.timestamp,
        subject: spec.subject,
        parents: spec.parents.map((p) => h(p)),
        refs: spec.refs,
        lane: 0,
      },
      authorEmail: spec.email,
      body: spec.body,
      changedFiles: spec.files,
      fileDiffs: diffs,
    };
  });
}

const REF_PREFIXES = { local: 'refs/heads/', remote: 'refs/remotes/', tag: 'refs/tags/' } as const;

/** A branch or tag of the browser fake with the full ref name the desktop backend reports. */
export function fakeBranchRef(
  name: string,
  kind: BranchRef['kind'],
  isHead: boolean,
  targetHash: string,
): BranchRef {
  return { name, fullRef: `${REF_PREFIXES[kind]}${name}`, kind, isHead, targetHash };
}

export function buildInitialBranches(commits: readonly StoredCommitRecord[]): BranchRef[] {
  const hashOf = (idx: number) => commits[idx]?.commit.hash ?? makeHash(1032);
  return [
    fakeBranchRef('main', 'local', true, hashOf(0)),
    fakeBranchRef('feat/super-editor', 'local', false, hashOf(2)),
    fakeBranchRef('feat/metro-graph', 'local', false, hashOf(3)),
    fakeBranchRef('fix/pty-cleanup', 'local', false, hashOf(4)),
    fakeBranchRef('fix/theme-contrast', 'local', false, hashOf(10)),
    fakeBranchRef('origin/main', 'remote', false, hashOf(0)),
    fakeBranchRef('origin/feat/super-editor', 'remote', false, hashOf(2)),
    fakeBranchRef('origin/fix/pty-cleanup', 'remote', false, hashOf(4)),
    fakeBranchRef('v0.2.0', 'tag', false, hashOf(0)),
    fakeBranchRef('v0.1.0', 'tag', false, hashOf(20)),
  ];
}

export function buildInitialWorkingFiles(): StoredWorkingFile[] {
  return [
    {
      path: 'packages/git-browser/src/git-browser.component.ts',
      status: 'modified',
      staged: true,
      unstaged: false,
      headContent: [
        'export class GitBrowserComponent {',
        '  readonly activeTab = signal<string>("log");',
        '  readonly filterText = signal<string>("");',
        '}',
      ].join('\n'),
      workContent: [
        'export class GitBrowserComponent {',
        '  readonly activeTab = signal<"log" | "commit" | "worktrees" | "stash">("log");',
        '  readonly filterText = signal<string>("");',
        '  readonly useRegex = signal<boolean>(false);',
        '  readonly matchCase = signal<boolean>(false);',
        '}',
      ].join('\n'),
    },
    {
      path: 'crates/dc-git/src/graph.rs',
      status: 'modified',
      staged: true,
      unstaged: false,
      headContent: [
        'pub const GRAPH_COLOR_PALETTE_SIZE: usize = 6;',
        'pub fn assign_commit_lanes(commits: &mut [CommitEntry]) {',
        '    // linear lane scan',
        '}',
      ].join('\n'),
      workContent: [
        'pub const GRAPH_COLOR_PALETTE_SIZE: usize = 8;',
        'pub fn assign_commit_lanes(commits: &mut [CommitEntry]) {',
        '    // O(N) hash-indexed lane assignment with slot recycling',
        '}',
      ].join('\n'),
    },
    {
      path: 'crates/dc-git/src/repo.rs',
      status: 'modified',
      staged: false,
      unstaged: true,
      headContent: [
        'pub fn gutter_diff_hunks(&self, path: &str) -> DcResult<Vec<GutterDiffHunk>> {',
        '    Ok(Vec::new())',
        '}',
      ].join('\n'),
      workContent: [
        'pub fn gutter_diff_hunks(&self, path: &str) -> DcResult<Vec<GutterDiffHunk>> {',
        '    let diff = self.run_git(&["diff", "-U0", "--no-color", "HEAD", "--", path])?;',
        '    Ok(parse_gutter_diff_hunks(&diff))',
        '}',
      ].join('\n'),
    },
    {
      path: 'docs/git-browser-shortcuts.md',
      status: 'untracked',
      staged: false,
      unstaged: true,
      headContent: '',
      workContent: [
        '# Git Browser Shortcuts',
        '',
        '- `Ctrl+V`: Open VCS Operations Popup',
        '- `Cmd+K`: Switch to Commit panel',
        '- `F7` / `Shift+F7`: Navigate file diff hunks',
      ].join('\n'),
    },
  ];
}

/** Browser-fake commit message heuristic derived from the staged file names. */
export function suggestFixtureCommitMessage(stagedFiles: readonly WorkingTreeFile[]): string {
  if (stagedFiles.length === 0) {
    return 'chore: update workspace configuration';
  }
  const hasRust = stagedFiles.some((f) => f.path.endsWith('.rs'));
  const hasUi = stagedFiles.some((f) => f.path.endsWith('.ts'));
  const hasDocs = stagedFiles.every((f) => f.path.endsWith('.md'));

  if (hasDocs) {
    return `docs: update ${stagedFiles[0].path.split('/').pop() ?? 'documentation'}`;
  }
  const scope = hasRust && hasUi ? 'git-browser' : hasRust ? 'dc-git' : 'git-browser';
  const fileList = stagedFiles
    .slice(0, 3)
    .map((f) => f.path.split('/').pop() ?? f.path)
    .join(', ');
  return `feat(${scope}): update ${fileList}`;
}
