import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

export const REPO_ROOT = path.resolve(__dirname, '../..');
const TEMPLATE_DIR = path.join(REPO_ROOT, 'e2e/fixtures/sample-workspace');

/**
 * Removes a temporary test directory without ever failing the test that owns it.
 *
 * On Windows a directory cannot be deleted while a process still has it as working directory or
 * holds a handle inside it (language servers, agent subprocesses, file watchers of an app that
 * was just closed), so the removal is retried for a few seconds. If it still fails, the leftover
 * is reported and the directory stays behind: a temp folder on a throwaway runner must not turn
 * a passed test into a failed one.
 */
export function removeDirBestEffort(dir: string): void {
  try {
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 150 });
  } catch (err) {
    console.warn(`[desktop-e2e] could not remove ${dir}: ${String(err)}`);
  }
}

export interface TempFixtureWorkspace {
  readonly rootDir: string;
  readonly cleanup: () => void;
  readFile(relPath: string): string;
  writeFile(relPath: string, content: string): void;
  git(args: string[]): string;
}

/**
 * Copies `e2e/fixtures/sample-workspace` (TS + Rust + Python) into a fresh temporary directory,
 * links repo `node_modules` for offline Vitest execution, and creates a real Git repo with
 * two initial commits on `main`.
 */
export function createTempFixtureWorkspace(prefix = 'dc-desktop-e2e-'): TempFixtureWorkspace {
  const rawDir = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  // Resolve OS symlinks (e.g. macOS `/var` -> `/private/var`) so paths match Rust canonicalize().
  // The native variant also expands Windows 8.3 short names: `os.tmpdir()` on hosted runners is
  // `C:\\Users\\RUNNER~1\\...`, which Rust reports as `C:\\Users\\runneradmin\\...`.
  const rootDir = fs.realpathSync.native(rawDir);

  fs.cpSync(TEMPLATE_DIR, rootDir, { recursive: true });

  const repoNodeModules = path.join(REPO_ROOT, 'node_modules');
  const fixtureNodeModules = path.join(rootDir, 'node_modules');
  if (fs.existsSync(repoNodeModules) && !fs.existsSync(fixtureNodeModules)) {
    fs.symlinkSync(
      repoNodeModules,
      fixtureNodeModules,
      process.platform === 'win32' ? 'junction' : 'dir',
    );
  }

  const runGit = (args: string[]): string =>
    execFileSync('git', args, {
      cwd: rootDir,
      encoding: 'utf8',
      env: {
        ...process.env,
        LC_ALL: 'C',
        GIT_TERMINAL_PROMPT: '0',
        GIT_AUTHOR_NAME: 'Dev Commander E2E',
        GIT_AUTHOR_EMAIL: 'e2e@dev-commander.local',
        GIT_COMMITTER_NAME: 'Dev Commander E2E',
        GIT_COMMITTER_EMAIL: 'e2e@dev-commander.local',
      },
    }).trim();

  runGit(['init', '-b', 'main']);
  runGit(['config', 'user.name', 'Dev Commander E2E']);
  runGit(['config', 'user.email', 'e2e@dev-commander.local']);
  runGit(['config', 'commit.gpgsign', 'false']);
  // Git for Windows defaults to core.autocrlf=true, which checks every new worktree out with CRLF
  // while the files written here keep LF. The fixture pins it so file contents do not depend on
  // the machine's Git configuration; CRLF handling itself is covered by unit tests.
  runGit(['config', 'core.autocrlf', 'false']);

  // Commit 1: base files
  runGit([
    'add',
    '.gitignore',
    'package.json',
    'tsconfig.json',
    'vitest.config.ts',
    'Cargo.toml',
    'src/math.ts',
    'src/app.ts',
    'src/math.spec.ts',
    'src/debug-target.mjs',
    'py_tools/greeter.py',
  ]);
  runGit(['commit', '-m', 'chore: initial fixture workspace']);

  // Commit 2: Rust modules (gives a real 2-commit Git history for Log/Graph & Diff)
  runGit(['add', 'src/util.rs', 'src/lib.rs']);
  runGit(['commit', '-m', 'feat: add rust fixture crate']);

  return {
    rootDir,
    cleanup: () => {
      try {
        // Remove the node_modules link first so rmSync never traverses into repo node_modules.
        // A Windows junction is a directory reparse point and needs rmdir instead of unlink.
        if (fs.existsSync(fixtureNodeModules)) {
          if (process.platform === 'win32') {
            fs.rmdirSync(fixtureNodeModules);
          } else {
            fs.unlinkSync(fixtureNodeModules);
          }
        }
      } catch {
        // ignore
      }
      removeDirBestEffort(rootDir);
    },
    readFile: (relPath: string) => fs.readFileSync(path.join(rootDir, relPath), 'utf8'),
    writeFile: (relPath: string, content: string) => {
      const target = path.join(rootDir, relPath);
      fs.mkdirSync(path.dirname(target), { recursive: true });
      fs.writeFileSync(target, content, 'utf8');
    },
    git: runGit,
  };
}
