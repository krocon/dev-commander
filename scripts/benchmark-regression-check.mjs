#!/usr/bin/env node
/**
 * Automated Benchmark Regression Checker (Folge-035)
 *
 * Modes:
 *   --mode=ci (default)  Runs fast deterministic Release `dc-index` workspace benchmark +
 *                        `pnpm perf:gate` (`dc-editor-core` perf_budget_gate & engine_conformance)
 *                        and checks all metrics against `scripts/benchmark-budgets.json`.
 *   --mode=desktop       Runs full `scripts/benchmark-comparison.mjs --runs=1` plus Release
 *                        `dc-index` benchmark and checks every metric including cold start,
 *                        Find-in-Files, Go-to-Symbol, and total RSS (including macOS WebKit XPC).
 *   --report=PATH        Evaluates an already-generated benchmark JSON report against budgets
 *                        without spawning Cargo or the desktop binary.
 *
 * Options:
 *   --profile=NAME       Budget profile in `scripts/benchmark-budgets.json` (default: "default";
 *                        use "ci-ubuntu" on hosted GitHub Actions Linux runners).
 *   --budgets=PATH       Override path to budgets JSON file.
 *   --json-out=PATH      Write structured regression report JSON to PATH.
 *   --markdown-out=PATH  Write Markdown summary table to PATH.
 *   --skip-perf-gate     Skip running `dc-editor-core` perf_budget_gate in `--mode=ci`.
 *
 * Pure Node ESM, zero external dependencies.
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '..');
const DEFAULT_BUDGETS_PATH = path.join(__dirname, 'benchmark-budgets.json');

export function parseArgs(argv) {
  const getVal = (prefix) => {
    const found = argv.find((a) => a.startsWith(prefix));
    return found ? found.slice(prefix.length) : null;
  };
  return {
    mode: getVal('--mode=') ?? 'ci',
    profile: getVal('--profile=') ?? 'default',
    budgetsPath: getVal('--budgets=') ?? DEFAULT_BUDGETS_PATH,
    reportPath: getVal('--report='),
    jsonOut: getVal('--json-out='),
    markdownOut: getVal('--markdown-out='),
    skipPerfGate: argv.includes('--skip-perf-gate'),
  };
}

export function loadBenchmarkBudgets(budgetsPath = DEFAULT_BUDGETS_PATH, profile = 'default') {
  const raw = JSON.parse(fs.readFileSync(budgetsPath, 'utf8'));
  const profiles = raw?.profiles;
  if (!profiles || typeof profiles !== 'object' || !(profile in profiles)) {
    const available = profiles ? Object.keys(profiles).join(', ') : '(none)';
    throw new Error(`Unknown benchmark budget profile "${profile}" in ${budgetsPath}. Available: ${available}`);
  }
  return {
    schemaVersion: raw.schemaVersion ?? 1,
    profile,
    budgets: { ...profiles[profile] },
  };
}

export function parseReleaseIndexMetricOutput(stdout) {
  if (typeof stdout !== 'string') return null;
  const prefix = 'RELEASE_INDEX_PERF_METRIC ';
  for (const line of stdout.split(/\r?\n/)) {
    const idx = line.indexOf(prefix);
    if (idx !== -1) {
      const jsonPart = line.slice(idx + prefix.length).trim();
      return JSON.parse(jsonPart);
    }
  }
  return null;
}

export function parsePerfGateOutput(stdout) {
  if (typeof stdout !== 'string') {
    return { passed: false, passedTests: 0, failedTests: 0, summaryLines: [] };
  }
  const summaryLines = [];
  let passedTests = 0;
  let failedTests = 0;
  let sawResult = false;

  for (const rawLine of stdout.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (line.startsWith('test result:')) {
      sawResult = true;
      summaryLines.push(line);
      const match = /test result:\s+(\w+)\.\s+(\d+)\s+passed;\s+(\d+)\s+failed;/.exec(line);
      if (match) {
        passedTests += Number.parseInt(match[2], 10);
        failedTests += Number.parseInt(match[3], 10);
      }
    } else if (line.includes('[perf_budget_gate]')) {
      summaryLines.push(line);
    }
  }

  return {
    passed: sawResult && failedTests === 0 && passedTests > 0,
    passedTests,
    failedTests,
    summaryLines,
  };
}

export function extractMetricsFromComparisonReport(report) {
  if (!report || typeof report !== 'object') return {};
  const ts = report.projects?.tsMonorepo ?? {};
  const rs = report.projects?.rustWorkspace ?? {};
  return {
    coldStartInteractiveMs: ts.coldStart?.medianInteractiveMs ?? null,
    findInFilesMonorepoMs: ts.findInFiles?.medianMs ?? null,
    symbolQueryTsMs: ts.goToSymbol?.medianMs ?? null,
    symbolQueryRustMs: rs.goToSymbolRust?.medianMs ?? null,
    mainProcessIdleRssMb: ts.idleRss?.mainProcessRssMb ?? null,
    totalIdleRssMb: ts.idleRss?.totalRssMb ?? null,
    webkitXpcRssMb: ts.idleRss?.webkitXpcRssMb ?? null,
    perfGateElapsedMs: typeof report.perfGate?.elapsedMs === 'number' ? report.perfGate.elapsedMs : null,
    perfGatePassed: report.perfGate?.skipped ? null : report.perfGate?.passed ?? true,
  };
}

const METRIC_SPECS = [
  { key: 'releaseIndexMs', label: 'Release Cold Workspace Index', unit: 'ms' },
  { key: 'releaseIndexIncrementalNoopMs', label: 'Release Incremental No-op Index', unit: 'ms' },
  { key: 'symbolQueryTsMs', label: 'Go to Symbol (TypeScript)', unit: 'ms' },
  { key: 'symbolQueryRustMs', label: 'Go to Symbol (Rust)', unit: 'ms' },
  { key: 'ftsQueryMs', label: 'FTS5 Full-Text Query', unit: 'ms' },
  { key: 'findInFilesMonorepoMs', label: 'Find in Files (Monorepo)', unit: 'ms' },
  { key: 'coldStartInteractiveMs', label: 'Cold Start to Interactive', unit: 'ms' },
  { key: 'mainProcessIdleRssMb', label: 'Idle RSS (Main Process Tree)', unit: 'MB' },
  { key: 'totalIdleRssMb', label: 'Idle RSS (Total incl. WebKit XPC)', unit: 'MB' },
  { key: 'perfGateElapsedMs', label: 'Editor Perf Gate Runtime', unit: 'ms' },
];

export function evaluateBenchmarkMetrics(measurements, budgets) {
  const checks = [];
  const failures = [];

  if (measurements.perfGatePassed === false) {
    const check = {
      metric: 'perfGatePassed',
      label: 'Editor Perf Gate & Engine Conformance',
      actual: 'FAILED',
      budget: 'PASS',
      unit: '',
      status: 'fail',
      detail: 'dc-editor-core perf_budget_gate or engine_conformance reported failures',
    };
    checks.push(check);
    failures.push(check);
  } else if (measurements.perfGatePassed === true) {
    checks.push({
      metric: 'perfGatePassed',
      label: 'Editor Perf Gate & Engine Conformance',
      actual: 'PASS',
      budget: 'PASS',
      unit: '',
      status: 'pass',
      detail: 'All editor latency/memory budget & conformance tests passed',
    });
  }

  for (const spec of METRIC_SPECS) {
    const budget = budgets[spec.key];
    const actual = measurements[spec.key];
    if (typeof budget !== 'number') continue;

    if (typeof actual !== 'number' || !Number.isFinite(actual)) {
      checks.push({
        metric: spec.key,
        label: spec.label,
        actual: null,
        budget,
        unit: spec.unit,
        status: 'skipped',
        detail: 'Metric not measured in this mode',
      });
      continue;
    }

    const ok = actual <= budget;
    const check = {
      metric: spec.key,
      label: spec.label,
      actual,
      budget,
      unit: spec.unit,
      status: ok ? 'pass' : 'fail',
      detail: ok
        ? `${actual} ${spec.unit} <= ${budget} ${spec.unit} budget`
        : `REGRESSION: ${actual} ${spec.unit} exceeded ${budget} ${spec.unit} budget (+${Math.round((actual - budget) * 10) / 10} ${spec.unit})`,
    };
    checks.push(check);
    if (!ok) failures.push(check);
  }

  const evaluatedCount = checks.filter((c) => c.status !== 'skipped').length;
  const ok = evaluatedCount > 0 && failures.length === 0;
  const summaryMarkdown = formatMarkdownSummary({ ok, checks, evaluatedCount, failures });
  return { ok, evaluatedCount, checks, failures, summaryMarkdown };
}

export function formatMarkdownSummary({ ok, checks, evaluatedCount, failures }) {
  const lines = [
    `## Dev Commander Benchmark Regression Check: ${ok ? 'PASSED' : 'FAILED'}`,
    '',
    `Evaluated **${evaluatedCount}** metric(s), **${failures.length}** regression(s).`,
    '',
    '| Metric | Actual | Budget | Status |',
    '|---|---:|---:|---|',
  ];
  for (const c of checks) {
    if (c.status === 'skipped') continue;
    const actualStr = typeof c.actual === 'number' ? `${c.actual} ${c.unit}`.trim() : String(c.actual);
    const budgetStr = typeof c.budget === 'number' ? `<= ${c.budget} ${c.unit}`.trim() : String(c.budget);
    const badge = c.status === 'pass' ? 'PASS' : 'FAIL';
    lines.push(`| ${c.label} | ${actualStr} | ${budgetStr} | ${badge} |`);
  }
  if (failures.length > 0) {
    lines.push('', '### Regressions', '');
    for (const f of failures) {
      lines.push(`- **${f.label}**: ${f.detail}`);
    }
  }
  lines.push('');
  return lines.join('\n');
}

function runReleaseIndexBenchmark(budgetMs) {
  const output = execFileSync(
    'cargo',
    [
      'test',
      '--release',
      '-p',
      'dc-index',
      '--test',
      'release_index_perf',
      'measure_repo_release_index_speed',
      '--',
      '--ignored',
      '--nocapture',
    ],
    {
      cwd: REPO_ROOT,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
      // Allow the regression checker itself to evaluate & report any budget overrun cleanly.
      env: {
        ...process.env,
        DC_RELEASE_INDEX_BUDGET_MS: String(Math.max(budgetMs * 10, 60_000)),
      },
    },
  );
  const parsed = parseReleaseIndexMetricOutput(output);
  if (!parsed) {
    throw new Error(`Failed to parse RELEASE_INDEX_PERF_METRIC from cargo output:\n${output}`);
  }
  return parsed;
}

function runEditorPerfGate() {
  // Pre-compile test binaries before timing so `perfGateElapsedMs` reflects runtime, not rustc build time.
  execFileSync(
    'cargo',
    ['test', '--no-run', '-p', 'dc-editor-core', '--test', 'perf_budget_gate', '--test', 'engine_conformance'],
    { cwd: REPO_ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] },
  );
  const t0 = performance.now();
  try {
    const output = execFileSync(
      'cargo',
      [
        'test',
        '-p',
        'dc-editor-core',
        '--test',
        'perf_budget_gate',
        '--test',
        'engine_conformance',
        '--',
        '--nocapture',
      ],
      { cwd: REPO_ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] },
    );
    const elapsedMs = Math.round(performance.now() - t0);
    return { elapsedMs, ...parsePerfGateOutput(output) };
  } catch (err) {
    const elapsedMs = Math.round(performance.now() - t0);
    const stdout = String(err?.stdout ?? '');
    return {
      elapsedMs,
      ...parsePerfGateOutput(stdout),
      passed: false,
      error: String(err?.message ?? err),
    };
  }
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const { profile, budgets } = loadBenchmarkBudgets(opts.budgetsPath, opts.profile);

  const measurements = {};
  const rawDetails = {
    capturedAt: new Date().toISOString(),
    platform: process.platform,
    arch: process.arch,
    cores: os.cpus().length,
    mode: opts.reportPath ? 'report' : opts.mode,
    profile,
  };

  if (opts.reportPath) {
    const report = JSON.parse(fs.readFileSync(path.resolve(opts.reportPath), 'utf8'));
    Object.assign(measurements, extractMetricsFromComparisonReport(report));
    if (typeof report.releaseIndex?.coldIndexMs === 'number') {
      measurements.releaseIndexMs = report.releaseIndex.coldIndexMs;
      measurements.releaseIndexIncrementalNoopMs = report.releaseIndex.incrementalNoopMs ?? null;
      measurements.ftsQueryMs = report.releaseIndex.ftsQueryMs ?? null;
    }
    rawDetails.sourceReport = path.resolve(opts.reportPath);
  } else {
    console.log(`[bench-gate] Running Release dc-index benchmark (profile=${profile})...`);
    const releaseIndex = runReleaseIndexBenchmark(budgets.releaseIndexMs ?? 2000);
    rawDetails.releaseIndex = releaseIndex;
    measurements.releaseIndexMs = releaseIndex.coldIndexMs;
    measurements.releaseIndexIncrementalNoopMs = releaseIndex.incrementalNoopMs;
    measurements.symbolQueryTsMs = releaseIndex.symbolQueryTsMs;
    measurements.symbolQueryRustMs = releaseIndex.symbolQueryRustMs;
    measurements.ftsQueryMs = releaseIndex.ftsQueryMs;

    if (!opts.skipPerfGate) {
      console.log('[bench-gate] Running dc-editor-core perf_budget_gate & engine_conformance...');
      const perfGate = runEditorPerfGate();
      rawDetails.perfGate = perfGate;
      measurements.perfGatePassed = perfGate.passed;
      measurements.perfGateElapsedMs = perfGate.elapsedMs;
    }

    if (opts.mode === 'desktop') {
      const tmpReport = path.join(os.tmpdir(), `dc-bench-desktop-${Date.now()}.json`);
      try {
        console.log('[bench-gate] Running full desktop benchmark-comparison.mjs (--runs=1)...');
        execFileSync(
          process.execPath,
          [path.join(__dirname, 'benchmark-comparison.mjs'), '--runs=1', '--skip-perf-gate', `--json-out=${tmpReport}`],
          { cwd: REPO_ROOT, stdio: 'inherit' },
        );
        const desktopReport = JSON.parse(fs.readFileSync(tmpReport, 'utf8'));
        rawDetails.desktopComparison = desktopReport;
        const desktopMetrics = extractMetricsFromComparisonReport(desktopReport);
        for (const [k, v] of Object.entries(desktopMetrics)) {
          if (v !== null && v !== undefined && measurements[k] === undefined) {
            measurements[k] = v;
          }
        }
      } finally {
        fs.rmSync(tmpReport, { force: true });
      }
    }
  }

  const evaluation = evaluateBenchmarkMetrics(measurements, budgets);
  const fullReport = {
    schemaVersion: 1,
    ...rawDetails,
    budgets,
    measurements,
    ok: evaluation.ok,
    evaluatedCount: evaluation.evaluatedCount,
    checks: evaluation.checks,
    failures: evaluation.failures,
  };

  if (opts.jsonOut) {
    const outPath = path.resolve(opts.jsonOut);
    fs.mkdirSync(path.dirname(outPath), { recursive: true });
    fs.writeFileSync(outPath, `${JSON.stringify(fullReport, null, 2)}\n`, 'utf8');
  }
  if (opts.markdownOut) {
    const mdPath = path.resolve(opts.markdownOut);
    fs.mkdirSync(path.dirname(mdPath), { recursive: true });
    fs.writeFileSync(mdPath, evaluation.summaryMarkdown, 'utf8');
  }

  console.log(`\n${evaluation.summaryMarkdown}`);
  if (!evaluation.ok) {
    process.exit(1);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === __filename) {
  main();
}
