import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { DesktopAppSession, launchDesktopApp } from './desktop-driver';
import { TempFixtureWorkspace, createTempFixtureWorkspace } from './fixture-workspace';

function findHostBinary(candidates: readonly string[], args: readonly string[]): string | null {
  for (const bin of candidates) {
    try {
      execFileSync(bin, [...args], { stdio: 'ignore' });
      return bin;
    } catch {
      // try next
    }
  }
  return null;
}

/**
 * Provisions a real workspace `.venv` backed by the host `python3` interpreter with a lightweight
 * stdlib-only `pytest` module so the real compiled Tauri binary executes genuine Python tests,
 * `--collect-only -q`, `-k`, `--lf`, and `--junitxml=...` without requiring global `pytest` on host.
 */
function setupVenvPytestFixture(workspaceRoot: string, hostPython: string): void {
  const venvDir = path.join(workspaceRoot, '.venv');
  const binDir = path.join(venvDir, 'bin');
  const sitePkg = path.join(venvDir, 'site-packages');
  if (process.platform === 'win32') {
    // A real, pip-less venv: the IDE only accepts Scripts\python.exe as a venv interpreter (what
    // real Windows venvs contain), and a .cmd wrapper is not one.
    execFileSync(hostPython, ['-m', 'venv', '--without-pip', venvDir], { stdio: 'ignore' });
  } else {
    fs.mkdirSync(binDir, { recursive: true });
    fs.writeFileSync(path.join(venvDir, 'pyvenv.cfg'), 'home = /usr/bin\n', 'utf8');
  }
  fs.mkdirSync(sitePkg, { recursive: true });

  const pytestModule = `import importlib.util, json, os, sys, traceback, xml.etree.ElementTree as ET
from pathlib import Path

CACHE_FILE = ".pytest_lastfailed.json"

def load_module(p: Path):
    spec = importlib.util.spec_from_file_location(p.stem, str(p))
    mod = importlib.util.module_from_spec(spec)
    if os.getcwd() not in sys.path:
        sys.path.insert(0, os.getcwd())
    spec.loader.exec_module(mod)
    return mod

def discover(targets):
    root = Path(os.getcwd())
    files = []
    if targets:
        for t in targets:
            base = t.split("::")[0]
            p = root / base
            if p.is_file():
                files.append((p, t if "::" in t else None))
    else:
        for p in sorted(root.rglob("test_*.py")):
            if ".venv" not in p.parts:
                files.append((p, None))
    items = []
    for fpath, exact in files:
        rel = fpath.relative_to(root).as_posix()
        mod = load_module(fpath)
        for name in sorted(dir(mod)):
            obj = getattr(mod, name)
            if name.startswith("test_") and callable(obj):
                nodeid = f"{rel}::{name}"
                if exact is None or exact == nodeid:
                    items.append((nodeid, rel, name, obj))
    return items

def main(argv):
    collect_only = False
    lf = False
    k_filter = None
    junit_path = None
    targets = []
    i = 0
    while i < len(argv):
        a = argv[i]
        if a == "--collect-only":
            collect_only = True
        elif a == "--lf":
            lf = True
        elif a == "-k" and i + 1 < len(argv):
            i += 1
            k_filter = argv[i]
            if "/" in k_filter or "::" in k_filter:
                sys.stderr.write(f"ERROR: Wrong expression passed to '-k': {k_filter}\\n")
                return 4
        elif a.startswith("--junitxml="):
            junit_path = a.split("=", 1)[1]
        elif not a.startswith("-"):
            targets.append(a)
        i += 1

    items = discover(targets)
    if k_filter:
        items = [it for it in items if k_filter in it[0]]
    if lf and Path(CACHE_FILE).is_file():
        prev = set(json.loads(Path(CACHE_FILE).read_text()))
        items = [it for it in items if it[0] in prev]

    if collect_only:
        for it in items:
            print(it[0])
        return 0

    suite = ET.Element("testsuite", name="pytest", tests=str(len(items)), failures="0", errors="0", skipped="0")
    failed = []
    for nodeid, rel, name, fn in items:
        classname = rel[:-3].replace("/", ".")
        tc = ET.SubElement(suite, "testcase", classname=classname, name=name, file=rel, time="0.004")
        try:
            fn()
            print(f"{nodeid} PASSED [100%]")
        except Exception as exc:
            failed.append(nodeid)
            tb = traceback.format_exc()
            fail = ET.SubElement(tc, "failure", message=str(exc) or "AssertionError")
            fail.text = tb
            print(f"{nodeid} FAILED [100%]")

    suite.set("failures", str(len(failed)))
    Path(CACHE_FILE).write_text(json.dumps(failed))
    if junit_path:
        ET.ElementTree(suite).write(junit_path, encoding="utf-8", xml_declaration=True)
    return 1 if failed else 0

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
`;
  fs.writeFileSync(path.join(sitePkg, 'pytest.py'), pytestModule, 'utf8');

  if (process.platform === 'win32') {
    // A .pth file in the venv's own site-packages puts the fixture's module directory on sys.path.
    fs.writeFileSync(
      path.join(venvDir, 'Lib', 'site-packages', 'dc_fixture.pth'),
      `${sitePkg}\n`,
      'utf8',
    );
  } else {
    const pyBin = path.join(binDir, 'python');
    fs.writeFileSync(
      pyBin,
      `#!/bin/sh\nPYTHONPATH="${sitePkg}:$PYTHONPATH" exec "${hostPython}" "$@"\n`,
      'utf8',
    );
    fs.chmodSync(pyBin, 0o755);
  }
}

test.describe('Prompt 025: Polyglot Test Runner (pytest + Go) & Structured Agent Test Loop', () => {
  test('discovers and runs pytest fixture in Test Explorer, shows gutter status, Fix with Agent, IDE-MCP structured run_tests, and real Go coverage', async () => {
    test.setTimeout(180_000);
    const hostPython = findHostBinary(['python3', 'python'], ['--version']);
    test.skip(!hostPython, 'python3 is required for the real pytest Desktop E2E test');

    const fixture: TempFixtureWorkspace = createTempFixtureWorkspace('dc-e2e-polyglot-025-');
    let app: DesktopAppSession | null = null;

    // Keep a minimal package.json (required by waitForWorkbenchBoot) without JS test runners
    // so pytest & goTest are the discovered frameworks in Test Explorer.
    fixture.writeFile(
      'package.json',
      JSON.stringify({ name: 'polyglot-demo', private: true }, null, 2),
    );
    for (const rel of ['vitest.config.ts', 'src/math.spec.ts']) {
      const p = path.join(fixture.rootDir, rel);
      if (fs.existsSync(p)) {
        fs.rmSync(p, { force: true });
      }
    }

    fixture.writeFile('pytest.ini', '[pytest]\ntestpaths = tests\n');
    fixture.writeFile('pkg/__init__.py', '');
    fixture.writeFile(
      'pkg/calc.py',
      ['def add(a, b):', '    return a + b', '', 'def sub(a, b):', '    return a - b', ''].join(
        '\n',
      ),
    );
    fixture.writeFile(
      'tests/test_calc.py',
      [
        'from pkg.calc import add, sub',
        '',
        'def test_add():',
        '    assert add(2, 3) == 5',
        '',
        'def test_sub():',
        '    got = sub(10, 6)',
        '    assert got == 5, f"assert {got} == 5"',
        '',
      ].join('\n'),
    );
    setupVenvPytestFixture(fixture.rootDir, hostPython!);

    // Also include a real Go package in the same polyglot workspace
    fixture.writeFile('go.mod', 'module example.com/e2epoly\n\ngo 1.22\n');
    fixture.writeFile(
      'gocalc/calc.go',
      'package gocalc\n\nfunc Add(a, b int) int {\n\treturn a + b\n}\n',
    );
    fixture.writeFile(
      'gocalc/calc_test.go',
      [
        'package gocalc',
        '',
        'import "testing"',
        '',
        'func TestGoCalc(t *testing.T) {',
        '\tt.Run("add_ok", func(t *testing.T) {',
        '\t\tif got := Add(2, 3); got != 5 {',
        '\t\t\tt.Fatalf("got %d, want %d", got, 5)',
        '\t\t}',
        '\t})',
        '\tt.Run("add_fail", func(t *testing.T) {',
        '\t\tif got := Add(2, 2); got != 5 {',
        '\t\t\tt.Fatalf("got %d, want %d", got, 5)',
        '\t\t}',
        '\t})',
        '}',
        '',
      ].join('\n'),
    );

    try {
      app = await launchDesktopApp({ workspaceRoot: fixture.rootDir });

      // 1. Verify `test_list_runners` returns all 13 built-in runners from Rust registry
      const runners = await app.evalAsync<Array<{ id: string; supportsWatch: boolean }>>(
        `return await window.__TAURI_INTERNALS__.invoke('test_list_runners');`,
      );
      const ids = runners.map((r) => r.id);
      for (const expectedId of [
        'pytest',
        'unittest',
        'junitMaven',
        'junitGradle',
        'goTest',
        'dotnet',
        'phpunit',
      ]) {
        expect(ids).toContain(expectedId);
      }

      // 2. Open Test Explorer dock and verify pytest fixture appears in the live tree
      const clickedDirect = await app.evalAsync<boolean>(`
        const directBtn = document.querySelector('dc-workbench-left-stripe button[aria-label="Test Explorer and Coverage"]');
        if (directBtn) { directBtn.click(); return true; }
        const moreBtn = document.querySelector('dc-workbench-left-stripe button[aria-label="More Tool Windows"]');
        if (!moreBtn) throw new Error('Tests dock button not found');
        moreBtn.click();
        return false;
      `);
      if (!clickedDirect) {
        await app.waitFor(
          `
          const btn = Array.from(document.querySelectorAll('[role="menuitem"], .dc-context-menu button'))
            .find((el) => (el.textContent || '').trim() === 'Tests');
          if (!btn) return false;
          btn.click();
          return true;
        `,
          {},
          10_000,
          150,
        );
      }
      await app.waitFor(`return !!document.querySelector('dc-test-explorer');`, {}, 15_000);

      // Refresh discovery and wait for pytest `test_calc.py` + `test_add` + `test_sub` in tree
      await app.evalAsync(`
        const refreshBtn = document.querySelector('dc-test-explorer button[aria-label="Refresh test discovery"]');
        if (refreshBtn && !refreshBtn.disabled) refreshBtn.click();
      `);
      await app.waitFor(
        `
          const el = document.querySelector('dc-test-explorer');
          if (!el) return false;
          const txt = el.textContent || '';
          return txt.includes('test_calc.py') && txt.includes('test_add') && txt.includes('test_sub');
        `,
        {},
        15_000,
        250,
      );

      // Select pytest framework filter, then click Run All -> real `.venv/bin/python -m pytest`
      await app.evalAsync(`
        const sel = document.querySelector('#dc-test-fw-select');
        if (sel) {
          sel.value = 'pytest';
          sel.dispatchEvent(new Event('change', { bubbles: true }));
        }
      `);
      await app.waitFor(
        `
          const sel = document.querySelector('#dc-test-fw-select');
          return !sel || sel.value === 'pytest';
        `,
        {},
        5_000,
        100,
      );
      await app.evalAsync(`
        const runBtn = Array.from(document.querySelectorAll('dc-test-explorer .dc-primary-toolbar button'))
          .find((b) => /run all/i.test(b.textContent || ''));
        if (!runBtn) throw new Error('Run All button not found');
        runBtn.click();
      `);

      // Wait for real pytest run to finish: 1 passed (`test_add`) and 1 failed (`test_sub`) with Expected 5 / Actual 4
      let runSnapshot: { text: string; passCount: string; failCount: string } | false = false;
      try {
        runSnapshot = await app.waitFor<
          { text: string; passCount: string; failCount: string } | false
        >(
          `
            const el = document.querySelector('dc-test-explorer');
            if (!el) return false;
            const passCount = el.querySelector('.dc-stat-pass')?.textContent?.trim() || '';
            const failCount = el.querySelector('.dc-stat-fail')?.textContent?.trim() || '';
            const txt = el.textContent || '';
            if (passCount === '1' && failCount === '1' && txt.includes('Expected') && txt.includes('Actual')) {
              return { text: txt, passCount, failCount };
            }
            return false;
          `,
          {},
          20_000,
          250,
        );
      } catch (err) {
        const diag = await app
          .evalAsync<string>(
            `
              const el = document.querySelector('dc-test-explorer');
              return JSON.stringify({
                pass: el?.querySelector('.dc-stat-pass')?.textContent?.trim(),
                fail: el?.querySelector('.dc-stat-fail')?.textContent?.trim(),
                text: (el?.textContent || '').slice(0, 1200),
              });
            `,
          )
          .catch(() => 'unavailable');
        throw new Error(`${String(err)}\nTestExplorer DOM snapshot: ${diag}`);
      }
      expect(runSnapshot).not.toBe(false);

      // 3. Click stack trace frame in Failure Inspector -> jumps to `tests/test_calc.py` in `<dc-super-editor>`
      await app.evalAsync(`
        const links = Array.from(document.querySelectorAll('dc-test-explorer .dc-stack-link'));
        const stackBtn = links.find((el) => (el.textContent || '').includes('test_calc.py')) || links[0];
        if (!stackBtn) throw new Error('Clickable stack trace frame not found in Failure Inspector');
        stackBtn.click();
      `);

      // Wait for `<dc-super-editor>` gutter Play/Status & Debug buttons on `tests/test_calc.py`!
      let gutterState: { runButtons: number; debugButtons: number; statuses: string[] } | false =
        false;
      try {
        gutterState = await app.waitFor<
          { runButtons: number; debugButtons: number; statuses: string[] } | false
        >(
          `
            const runBtns = Array.from(document.querySelectorAll('dc-super-editor [data-testid="editor-gutter-run-test"]'));
            const dbgBtns = Array.from(document.querySelectorAll('dc-super-editor [data-testid="editor-gutter-debug-test"]'));
            const statuses = runBtns.map((b) => b.getAttribute('data-test-status') || '');
            if (runBtns.length >= 2 && dbgBtns.length >= 2 && statuses.includes('passed') && statuses.includes('failed')) {
              return { runButtons: runBtns.length, debugButtons: dbgBtns.length, statuses };
            }
            return false;
          `,
          {},
          15_000,
          250,
        );
      } catch (err) {
        const diag = await app
          .evalAsync<string>(
            `
              const tab = document.querySelector('dc-super-editor .se-tab.active')?.textContent?.trim();
              const runBtns = Array.from(document.querySelectorAll('dc-super-editor [data-testid="editor-gutter-run-test"]'));
              return JSON.stringify({
                activeTab: tab,
                runCount: runBtns.length,
                statuses: runBtns.map((b) => b.getAttribute('data-test-status')),
                labels: runBtns.map((b) => b.getAttribute('aria-label')),
              });
            `,
          )
          .catch(() => 'unavailable');
        throw new Error(`${String(err)}\nEditor gutter snapshot: ${diag}`);
      }
      expect(gutterState).not.toBe(false);

      // 4. Click "Fix with Agent" in Failure Inspector -> opens Agent Sessions composer with structured diff + dc-arch affected loop!
      await app.evalAsync(`
        const fixBtn = document.querySelector('dc-test-explorer [data-testid="test-inspector-fix-with-agent"]');
        if (!fixBtn) throw new Error('Fix with Agent button not found in Failure Inspector');
        fixBtn.click();
      `);
      const composerPrompt = await app.waitFor<string | false>(
        `
          const textarea = document.querySelector('dc-agent-sessions-panel textarea');
          if (!textarea) return false;
          const val = textarea.value || '';
          if (val.includes('Expected: 5') && val.includes('Actual: 4') && val.includes('"affected": true')) {
            return val;
          }
          return false;
        `,
        {},
        15_000,
        250,
      );
      expect(String(composerPrompt)).toContain('tests/test_calc.py');
      expect(String(composerPrompt)).toContain('Expected: 5');
      expect(String(composerPrompt)).toContain('Actual: 4');

      // 5. Real IDE-MCP Server `ide_run_tests` with `affected: true` & `changedFiles: ["pkg/calc.py"]`
      await app.waitFor(
        `
          const pill = document.querySelector('#dc-mcp-status-pill');
          return Boolean(pill && /MCP\\s*:\\d+/.test((pill.textContent || '').trim()));
        `,
        {},
        15_000,
        200,
      );
      await app.evalAsync(`
        return await window.__TAURI_INTERNALS__.invoke('mcp_ide_server_set_write_tools', { enabled: true });
      `);
      const lockfilePath = path.join(app.configDir, 'ide-mcp-server.json');
      expect(fs.existsSync(lockfilePath)).toBe(true);
      const lock = JSON.parse(fs.readFileSync(lockfilePath, 'utf8')) as {
        url: string;
        token: string;
      };

      const initRes = await fetch(lock.url, {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Accept: 'application/json, text/event-stream',
          Authorization: `Bearer ${lock.token}`,
        },
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 1,
          method: 'initialize',
          params: {
            protocolVersion: '2025-11-25',
            capabilities: {},
            clientInfo: { name: 'e2e-p025', version: '1.0.0' },
          },
        }),
      });
      const mcpHeaders = {
        'Content-Type': 'application/json',
        Accept: 'application/json, text/event-stream',
        Authorization: `Bearer ${lock.token}`,
        'Mcp-Session-Id': initRes.headers.get('mcp-session-id')!,
        'MCP-Protocol-Version': initRes.headers.get('mcp-protocol-version')!,
      };
      await fetch(lock.url, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
      });

      // Kick off `ide_run_tests` and approve the real UI approval dialog (`#dc-mcp-approval-allow-btn`)
      const mcpCallPromise = fetch(lock.url, {
        method: 'POST',
        headers: mcpHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 2,
          method: 'tools/call',
          params: {
            name: 'ide_run_tests',
            arguments: {
              framework: 'pytest',
              affected: true,
              changedFiles: ['pkg/calc.py'],
            },
          },
        }),
      });

      await app.waitFor(
        `
          const allowBtn = document.querySelector('#dc-mcp-approval-allow-btn');
          if (!allowBtn) return false;
          allowBtn.click();
          return true;
        `,
        {},
        15_000,
        150,
      );

      const mcpRes = await mcpCallPromise;
      expect(mcpRes.status).toBe(200);
      const mcpJson = (await mcpRes.json()) as {
        result: { content: Array<{ text: string }> };
      };
      const structured = JSON.parse(mcpJson.result.content[0]!.text) as {
        framework: string;
        passed: boolean;
        affectedFiles: string[];
        failures: Array<{
          name: string;
          diff?: { expected: string; actual: string } | null;
          stackTrace: Array<{ filePath: string }>;
        }>;
      };
      expect(structured.framework).toBe('pytest');
      expect(structured.passed).toBe(false);
      expect(structured.affectedFiles).toEqual(['tests/test_calc.py']);
      expect(structured.failures.length).toBe(1);
      expect(structured.failures[0]?.diff?.expected).toBe('5');
      expect(structured.failures[0]?.diff?.actual).toBe('4');
      expect(
        structured.failures[0]?.stackTrace.some((f) => f.filePath.endsWith('test_calc.py')),
      ).toBe(true);

      // 6. Real `go test -json` + `-coverprofile` via Test Explorer Coverage button if `go` is installed locally
      if (findHostBinary(['go'], ['version'])) {
        await app.evalAsync(`
          const sel = document.querySelector('#dc-test-fw-select');
          if (!sel) throw new Error('Framework selector not found');
          sel.value = 'goTest';
          sel.dispatchEvent(new Event('change', { bubbles: true }));
        `);
        await app.waitFor(
          `return document.querySelector('#dc-test-fw-select')?.value === 'goTest';`,
          {},
          5_000,
          100,
        );
        await app.evalAsync(`
          const covBtn = document.querySelector('dc-test-explorer [data-testid="test-run-coverage"]');
          if (!covBtn) throw new Error('Coverage button not found');
          covBtn.click();
        `);
        // Switch to Coverage tab and wait for real `go test -coverprofile` report for `gocalc/calc.go`
        await app.evalAsync(`
          const covTab = Array.from(document.querySelectorAll('dc-test-explorer [role="tab"]'))
            .find((el) => /coverage/i.test(el.textContent || ''));
          if (!covTab) throw new Error('Coverage tab not found');
          covTab.click();
        `);
        const covText = await app.waitFor<string | false>(
          `
            const el = document.querySelector('dc-test-explorer');
            const txt = el?.textContent || '';
            if (txt.includes('calc.go') && txt.includes('100')) {
              return txt;
            }
            return false;
          `,
          {},
          // The first coverage run compiles the Go standard library into an empty build cache;
          // on hosted Windows runners that alone can take longer than 25 s.
          90_000,
          300,
        );
        expect(covText).not.toBe(false);
      }
    } finally {
      await app?.close();
      fixture.cleanup();
    }
  });
});
