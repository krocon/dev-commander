/**
 * Unit tests for macOS WebKit XPC RSS attribution (`scripts/macos-rss.mjs`) and
 * automated benchmark regression checking (`scripts/benchmark-regression-check.mjs`).
 *
 * Run via:
 *   node --test scripts/benchmark-regression-check.test.mjs
 */

import assert from 'node:assert/strict';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  evaluateBenchmarkMetrics,
  extractMetricsFromComparisonReport,
  loadBenchmarkBudgets,
  parsePerfGateOutput,
  parseReleaseIndexMetricOutput,
} from './benchmark-regression-check.mjs';
import {
  captureWebKitXpcBaseline,
  classifyWebKitHelperProcess,
  computeAttributedRssFromRows,
  measureProcessTreeRssMb,
  parseElapsedSeconds,
  parsePsSnapshot,
} from './macos-rss.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const BUDGETS_PATH = path.join(__dirname, 'benchmark-budgets.json');

test('parseElapsedSeconds parses POSIX ps etime formats accurately', () => {
  assert.equal(parseElapsedSeconds('00:05'), 5);
  assert.equal(parseElapsedSeconds('02:30'), 150);
  assert.equal(parseElapsedSeconds('01:02:03'), 3723);
  assert.equal(parseElapsedSeconds('2-04:05:06'), 2 * 86400 + 4 * 3600 + 5 * 60 + 6);
  assert.equal(parseElapsedSeconds('42'), 42);
  assert.equal(parseElapsedSeconds(''), null);
  assert.equal(parseElapsedSeconds('not-a-time'), null);
});

test('parsePsSnapshot and classifyWebKitHelperProcess handle macOS XPC paths and ignore shell/grep noise', () => {
  const samplePs = [
    '24105     1   6288 01-20:30:16 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.GPU.xpc/Contents/MacOS/com.apple.WebKit.GPU',
    '92347     1 1143024 01-18:23:10 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent',
    '50100     1 163840       00:08 /Users/dev/target/release/dev-commander-ide /Users/dev/repo',
    '50101 50100  10240       00:07 /Users/dev/node_modules/.bin/typescript-language-server --stdio',
    '50110     1 102400       00:07 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent',
    '50111     1  20480       00:07 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.Networking.xpc/Contents/MacOS/com.apple.WebKit.Networking',
    '50112     1  15360       00:07 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.GPU.xpc/Contents/MacOS/com.apple.WebKit.GPU',
    '87998 30392   2736       00:00 zsh -c ps -ww -ax | grep com.apple.WebKit',
    '88000 87998   1168       00:00 grep com.apple.WebKit',
  ].join('\n');

  const rows = parsePsSnapshot(samplePs);
  assert.equal(rows.length, 9);

  const webContent = rows.find((r) => r.pid === 50110);
  assert.equal(webContent.etimeSecs, 7);
  assert.equal(classifyWebKitHelperProcess(webContent, 'darwin'), 'com.apple.WebKit.WebContent');

  // Shell & grep mentioning com.apple.WebKit in arguments MUST NOT be classified as WebKit XPC.
  const zshRow = rows.find((r) => r.pid === 87998);
  const grepRow = rows.find((r) => r.pid === 88000);
  assert.equal(classifyWebKitHelperProcess(zshRow, 'darwin'), null);
  assert.equal(classifyWebKitHelperProcess(grepRow, 'darwin'), null);
});

test('macOS baseline PID delta excludes pre-existing WebKit helpers and attributes newly spawned WKWebView XPCs', () => {
  const preLaunchPs = [
    '24105     1   6288 01-20:30:16 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.GPU.xpc/Contents/MacOS/com.apple.WebKit.GPU',
    '92347     1 1143024 01-18:23:10 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent',
  ].join('\n');

  const baseline = captureWebKitXpcBaseline({ platform: 'darwin', psOutput: preLaunchPs });
  assert.equal(baseline.existingWebKitCount, 2);
  assert.equal(baseline.existingWebKitPids.has(24105), true);
  assert.equal(baseline.existingWebKitPids.has(92347), true);

  const postLaunchPs = [
    preLaunchPs,
    '50100     1 163840       00:08 /Users/dev/target/release/dev-commander-ide /Users/dev/repo',
    '50101 50100  10240       00:07 /Users/dev/node_modules/.bin/typescript-language-server --stdio',
    '50110     1 102400       00:07 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent',
    '50111     1  20480       00:07 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.Networking.xpc/Contents/MacOS/com.apple.WebKit.Networking',
    '50112     1  15360       00:07 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.GPU.xpc/Contents/MacOS/com.apple.WebKit.GPU',
  ].join('\n');

  const result = measureProcessTreeRssMb(50100, {
    platform: 'darwin',
    psOutput: postLaunchPs,
    baseline,
    lsofMatches: (pid) => pid === 50110 || pid === 50111 || pid === 50112,
  });

  // Main process tree: 163840 + 10240 = 174080 KiB = 170.0 MB
  assert.equal(result.mainProcessRssMb, 170);
  assert.equal(result.rootOnlyRssMb, 160);
  // Newly spawned XPC helpers only: 102400 + 20480 + 15360 = 138240 KiB = 135.0 MB (excludes 1.1 GB Safari PID 92347!)
  assert.equal(result.webkitXpcRssMb, 135);
  assert.equal(result.totalRssMb, 305);
  assert.equal(result.processCount, 5);
  assert.equal(result.webkitXpcProcesses.length, 3);
  assert.equal(result.attributionMethod, 'macos_baseline_pid_delta+lsof');
  assert.equal(result.caveat, null);
});

test('macOS attribution emits honest caveat when ambiguous extra WebContent XPCs appear or baseline is absent', () => {
  const baseline = captureWebKitXpcBaseline({ platform: 'darwin', psOutput: '' });
  const ambiguousRows = parsePsSnapshot(
    [
      '60000     1 102400 00:05 /Users/dev/target/release/dev-commander-ide',
      '60010     1  51200 00:04 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent',
      '60011     1  61440 00:03 /System/Library/Frameworks/WebKit.framework/Versions/A/XPCServices/com.apple.WebKit.WebContent.xpc/Contents/MacOS/com.apple.WebKit.WebContent',
    ].join('\n'),
  );

  const ambiguous = computeAttributedRssFromRows({
    rows: ambiguousRows,
    rootPid: 60000,
    platform: 'darwin',
    baseline,
    lsofMatches: () => false,
  });
  assert.equal(ambiguous.attributionMethod, 'macos_baseline_pid_delta');
  assert.equal(ambiguous.mainProcessRssMb, 100);
  assert.equal(ambiguous.webkitXpcRssMb, 110);
  assert.equal(ambiguous.totalRssMb, 210);
  assert.ok(ambiguous.caveat && ambiguous.caveat.includes('WebContent'));

  const noBaseline = computeAttributedRssFromRows({
    rows: ambiguousRows,
    rootPid: 60000,
    platform: 'darwin',
    baseline: null,
    lsofMatches: () => false,
  });
  assert.equal(noBaseline.attributionMethod, 'macos_etime_window_heuristic');
  assert.ok(noBaseline.caveat && noBaseline.caveat.includes('No pre-launch'));
});

test('Linux process tree separates WebKitGTK children and Windows returns explicit unsupported fallback', () => {
  const linuxPs = [
    '2000    1 122880 00:10 /usr/bin/dev-commander-ide /work/repo',
    '2010 2000  81920 00:09 /usr/lib/x86_64-linux-gnu/webkit2gtk-4.1/WebKitWebProcess 12 34',
    '2011 2000  20480 00:09 /usr/lib/x86_64-linux-gnu/webkit2gtk-4.1/WebKitNetworkProcess 12 35',
    '2020 2000  10240 00:08 /usr/bin/node /work/node_modules/.bin/typescript-language-server --stdio',
    '9999    1 500000 01:00 /usr/bin/other-app',
  ].join('\n');

  const linuxRss = measureProcessTreeRssMb(2000, { platform: 'linux', psOutput: linuxPs });
  assert.equal(linuxRss.mainProcessRssMb, 130);
  assert.equal(linuxRss.webkitXpcRssMb, 100);
  assert.equal(linuxRss.totalRssMb, 230);
  assert.equal(linuxRss.webkitXpcProcesses.length, 2);
  assert.equal(linuxRss.attributionMethod, 'linux_process_tree');
  assert.equal(linuxRss.caveat, null);

  const winRss = measureProcessTreeRssMb(4242, { platform: 'win32' });
  assert.equal(winRss.totalRssMb, null);
  assert.equal(winRss.attributionMethod, 'unsupported_win32_ps');
  assert.ok(winRss.caveat.includes('Windows'));
});

test('benchmark budgets load cleanly and regression evaluator enforces pass and fail thresholds', () => {
  const def = loadBenchmarkBudgets(BUDGETS_PATH, 'default');
  assert.equal(def.profile, 'default');
  assert.equal(def.budgets.releaseIndexMs, 2000);
  assert.ok(def.budgets.totalIdleRssMb >= 500);

  const ci = loadBenchmarkBudgets(BUDGETS_PATH, 'ci-ubuntu');
  assert.equal(ci.profile, 'ci-ubuntu');
  assert.ok(ci.budgets.releaseIndexMs >= def.budgets.releaseIndexMs);

  const passing = evaluateBenchmarkMetrics(
    {
      releaseIndexMs: 1320,
      releaseIndexIncrementalNoopMs: 21,
      symbolQueryTsMs: 6,
      symbolQueryRustMs: 6,
      ftsQueryMs: 3,
      findInFilesMonorepoMs: 113,
      coldStartInteractiveMs: 672,
      mainProcessIdleRssMb: 170,
      totalIdleRssMb: 340,
      perfGatePassed: true,
      perfGateElapsedMs: 1200,
    },
    def.budgets,
  );
  assert.equal(passing.ok, true);
  assert.equal(passing.failures.length, 0);
  assert.ok(passing.summaryMarkdown.includes('PASSED'));

  const regressing = evaluateBenchmarkMetrics(
    {
      releaseIndexMs: 2450,
      totalIdleRssMb: 820,
      perfGatePassed: false,
      perfGateElapsedMs: 1500,
    },
    def.budgets,
  );
  assert.equal(regressing.ok, false);
  assert.equal(regressing.failures.length, 3);
  assert.ok(regressing.summaryMarkdown.includes('FAILED'));
  assert.ok(regressing.summaryMarkdown.includes('REGRESSION'));
});

test('parsers extract structured metrics from Cargo release_index_perf, perf_budget_gate, and comparison JSON', () => {
  const cargoIdxOut = [
    'running 1 test',
    'RELEASE_INDEX_PERF_METRIC {"coldIndexMs":1318,"incrementalNoopMs":21,"indexedFiles":1638,"totalSymbols":38774,"symbolQueryTsMs":6,"symbolQueryRustMs":6,"ftsQueryMs":3}',
    'test measure_repo_release_index_speed ... ok',
  ].join('\n');
  const parsedIdx = parseReleaseIndexMetricOutput(cargoIdxOut);
  assert.equal(parsedIdx.coldIndexMs, 1318);
  assert.equal(parsedIdx.totalSymbols, 38774);

  const perfGatePass = parsePerfGateOutput(
    [
      '[perf_budget_gate] open_100mb_ms=120',
      'test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out',
      'test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out',
    ].join('\n'),
  );
  assert.equal(perfGatePass.passed, true);
  assert.equal(perfGatePass.passedTests, 11);
  assert.equal(perfGatePass.failedTests, 0);

  const perfGateFail = parsePerfGateOutput(
    'test result: FAILED. 8 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out',
  );
  assert.equal(perfGateFail.passed, false);
  assert.equal(perfGateFail.failedTests, 1);

  const extracted = extractMetricsFromComparisonReport({
    projects: {
      tsMonorepo: {
        coldStart: { medianInteractiveMs: 672 },
        findInFiles: { medianMs: 113 },
        goToSymbol: { medianMs: 16 },
        idleRss: { mainProcessRssMb: 170, webkitXpcRssMb: 135, totalRssMb: 305 },
      },
      rustWorkspace: {
        goToSymbolRust: { medianMs: 15 },
      },
    },
    perfGate: { elapsedMs: 610 },
  });
  assert.equal(extracted.coldStartInteractiveMs, 672);
  assert.equal(extracted.totalIdleRssMb, 305);
  assert.equal(extracted.webkitXpcRssMb, 135);
  assert.equal(extracted.symbolQueryRustMs, 15);
});
