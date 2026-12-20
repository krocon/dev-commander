/**
 * Cross-platform process-tree & macOS WKWebView XPC RSS measurement helper (`scripts/macos-rss.mjs`).
 *
 * On macOS, `WKWebView` spawns out-of-process XPC helpers (`com.apple.WebKit.WebContent`,
 * `com.apple.WebKit.Networking`, `com.apple.WebKit.GPU`) under `launchd` (`ppid = 1`).
 * A plain `ppid` tree walk misses those processes and under-reports real desktop memory.
 *
 * This module captures a baseline snapshot of pre-existing `com.apple.WebKit.*` PIDs BEFORE
 * launching the benchmarked `dev-commander-ide` process, then attributes newly spawned WebKit
 * XPC helpers (optionally confirmed via `lsof` open descriptors matching the isolated config dir)
 * and reports an honest structured breakdown:
 *   - `mainProcessRssMb` (main process + direct non-WebKit descendants)
 *   - `webkitXpcRssMb` (attributed WebKit XPC / WebKitGTK helper processes)
 *   - `totalRssMb` (`mainProcessRssMb + webkitXpcRssMb`)
 *   - `webkitXpcProcesses` (`[{ pid, name, rssMb, attribution }]`)
 *   - `attributionMethod` & `caveat`
 *
 * Pure Node ESM, zero external dependencies.
 */

import { execFileSync } from 'node:child_process';

function roundMbFromKb(kb) {
  return Math.round((kb / 1024) * 10) / 10;
}

function defaultExec(cmd, args) {
  try {
    return execFileSync(cmd, args, {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
      timeout: 5000,
    });
  } catch {
    return null;
  }
}

/**
 * Parses POSIX `ps` elapsed time (`etime`) formats: `SS`, `MM:SS`, `HH:MM:SS`, `DD-HH:MM:SS`.
 */
export function parseElapsedSeconds(raw) {
  if (typeof raw !== 'string') return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;

  let days = 0;
  let timePart = trimmed;
  const dashIdx = trimmed.indexOf('-');
  if (dashIdx !== -1) {
    const parsedDays = Number.parseInt(trimmed.slice(0, dashIdx), 10);
    if (!Number.isFinite(parsedDays) || parsedDays < 0) return null;
    days = parsedDays;
    timePart = trimmed.slice(dashIdx + 1);
  }

  const segments = timePart.split(':').map((s) => Number.parseInt(s, 10));
  if (segments.some((n) => !Number.isFinite(n) || n < 0)) return null;

  if (segments.length === 1) {
    return days * 86400 + segments[0];
  }
  if (segments.length === 2) {
    return days * 86400 + segments[0] * 60 + segments[1];
  }
  if (segments.length === 3) {
    return days * 86400 + segments[0] * 3600 + segments[1] * 60 + segments[2];
  }
  return null;
}

const ETIME_TOKEN_RE = /^(?:\d+-)?\d{1,2}:\d{2}(?::\d{2})?$/;

/**
 * Parses `ps -ww -ax -o pid=,ppid=,rss=,etime=,args=` (or `pid=,ppid=,rss=,args=`) output
 * into structured rows without breaking on spaces in executable paths or arguments.
 */
export function parsePsSnapshot(stdout) {
  if (typeof stdout !== 'string' || !stdout.trim()) return [];
  const rows = [];
  for (const rawLine of stdout.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;

    // Match leading `pid ppid rss <rest>`
    const match = /^(\d+)\s+(\d+)\s+(\d+)\s+(.+)$/.exec(line);
    if (!match) continue;

    const pid = Number.parseInt(match[1], 10);
    const ppid = Number.parseInt(match[2], 10);
    const rssKb = Number.parseInt(match[3], 10);
    if (!Number.isFinite(pid) || !Number.isFinite(ppid) || !Number.isFinite(rssKb)) {
      continue;
    }

    let rest = match[4].trim();
    let etimeSecs = null;

    // Detect optional `etime` column (`00:12`, `01:02:03`, `2-04:05:06`).
    const firstSpace = rest.search(/\s/);
    if (firstSpace !== -1) {
      const candidateToken = rest.slice(0, firstSpace);
      if (ETIME_TOKEN_RE.test(candidateToken)) {
        etimeSecs = parseElapsedSeconds(candidateToken);
        rest = rest.slice(firstSpace).trim();
      }
    }

    const args = rest;
    const command = extractExecutableToken(args);
    rows.push({ pid, ppid, rssKb, etimeSecs, command, args });
  }
  return rows;
}

function extractExecutableToken(args) {
  if (!args) return '';
  // macOS `.app` or framework paths may contain spaces (e.g. `/Applications/Visual Studio Code.app/...`),
  // while standard WebKit XPC paths contain `.xpc/Contents/MacOS/com.apple.WebKit.*`.
  const webkitMatch = /(\/[^\s]*WebKit\.framework\/[^\s]*\/com\.apple\.WebKit\.[A-Za-z0-9._-]+)/.exec(args);
  if (webkitMatch) {
    return webkitMatch[1];
  }
  const firstSpace = args.search(/\s/);
  return firstSpace === -1 ? args : args.slice(0, firstSpace);
}

/**
 * Classifies a `ps` row as a macOS WebKit XPC helper (`com.apple.WebKit.*`) or Linux WebKitGTK
 * helper (`WebKitWebProcess`, `WebKitNetworkProcess`, `WebKitGPUProcess`).
 *
 * Strictly checks the executable path (never shell/grep arguments) so `grep com.apple.WebKit`
 * is never misattributed.
 */
export function classifyWebKitHelperProcess(proc, platform = process.platform) {
  const cmd = proc?.command ?? '';
  if (!cmd) return null;

  if (platform === 'darwin') {
    // Only match actual WebKit XPC service binaries, not arbitrary shells passing the string as an argument.
    const macMatch = /(?:^|\/)(com\.apple\.WebKit\.[A-Za-z0-9._-]+)$/.exec(cmd);
    if (macMatch) {
      return macMatch[1];
    }
    return null;
  }

  if (platform === 'linux') {
    const linuxMatch = /(?:^|\/)(WebKit(?:Web|Network|GPU|Plugin)Process)$/.exec(cmd);
    if (linuxMatch) {
      return linuxMatch[1];
    }
    return null;
  }

  return null;
}

/**
 * Captures the baseline set of pre-existing WebKit XPC helper PIDs BEFORE launching
 * the benchmarked Dev Commander instance.
 */
export function captureWebKitXpcBaseline(options = {}) {
  const platform = options.platform ?? process.platform;
  const capturedAtMs = options.nowMs ?? Date.now();
  if (platform !== 'darwin') {
    return {
      platform,
      capturedAtMs,
      existingWebKitPids: new Set(),
      existingWebKitCount: 0,
    };
  }

  const psOutput =
    typeof options.psOutput === 'string'
      ? options.psOutput
      : defaultExec('ps', ['-ww', '-ax', '-o', 'pid=,ppid=,rss=,etime=,args=']) ?? '';
  const rows = parsePsSnapshot(psOutput);
  const existingWebKitPids = new Set();
  for (const row of rows) {
    if (classifyWebKitHelperProcess(row, 'darwin')) {
      existingWebKitPids.add(row.pid);
    }
  }
  return {
    platform,
    capturedAtMs,
    existingWebKitPids,
    existingWebKitCount: existingWebKitPids.size,
  };
}

function collectDescendantTree(rows, rootPid) {
  const tree = new Set([rootPid]);
  let changed = true;
  while (changed) {
    changed = false;
    for (const row of rows) {
      if (tree.has(row.ppid) && !tree.has(row.pid)) {
        tree.add(row.pid);
        changed = true;
      }
    }
  }
  return tree;
}

function defaultLsofMatchesConfig(pid, configDir) {
  if (!configDir) return false;
  const out = defaultExec('lsof', ['-nP', '-p', String(pid)]);
  if (!out) return false;
  return out.includes(configDir) || out.includes('dev-commander');
}

/**
 * Computes attributed RSS breakdown for a benchmarked Dev Commander instance on macOS,
 * Linux, or Windows from a parsed `ps` snapshot.
 */
export function computeAttributedRssFromRows({
  rows,
  rootPid,
  platform = process.platform,
  baseline = null,
  configDir = null,
  lsofMatches = null,
}) {
  if (!rootPid || !Array.isArray(rows) || rows.length === 0) {
    return null;
  }

  const rootRow = rows.find((r) => r.pid === rootPid);
  if (!rootRow) {
    return null;
  }

  const treePids = collectDescendantTree(rows, rootPid);
  let mainTreeKb = 0;
  let rootOnlyKb = rootRow.rssKb;
  let mainTreeProcessCount = 0;
  const webkitXpcProcesses = [];

  for (const row of rows) {
    if (!treePids.has(row.pid)) continue;
    const webkitName = classifyWebKitHelperProcess(row, platform);
    if (webkitName && row.pid !== rootPid) {
      webkitXpcProcesses.push({
        pid: row.pid,
        name: webkitName,
        rssMb: roundMbFromKb(row.rssKb),
        rssKb: row.rssKb,
        attribution: 'direct_child',
      });
    } else {
      mainTreeKb += row.rssKb;
      mainTreeProcessCount += 1;
    }
  }

  let attributionMethod = platform === 'linux' ? 'linux_process_tree' : 'process_tree';
  let caveat = null;

  if (platform === 'darwin') {
    const matcher =
      typeof lsofMatches === 'function'
        ? lsofMatches
        : configDir
          ? (pid) => defaultLsofMatchesConfig(pid, configDir)
          : () => false;

    const candidateWebKit = [];
    for (const row of rows) {
      if (treePids.has(row.pid)) continue;
      const name = classifyWebKitHelperProcess(row, 'darwin');
      if (!name) continue;
      candidateWebKit.push({ row, name });
    }

    const hasBaseline = baseline && baseline.existingWebKitPids instanceof Set;
    const matched = [];
    let lsofConfirmedCount = 0;

    if (hasBaseline) {
      for (const { row, name } of candidateWebKit) {
        const isNewSinceBaseline = !baseline.existingWebKitPids.has(row.pid);
        const lsofHit = isNewSinceBaseline && matcher(row.pid, row);
        if (isNewSinceBaseline) {
          if (lsofHit) lsofConfirmedCount += 1;
          matched.push({
            pid: row.pid,
            name,
            rssMb: roundMbFromKb(row.rssKb),
            rssKb: row.rssKb,
            attribution: lsofHit ? 'baseline_delta+lsof_confirmed' : 'baseline_delta',
          });
        }
      }

      if (matched.length === 0) {
        attributionMethod = 'macos_baseline_pid_delta';
        caveat =
          'No new com.apple.WebKit.* XPC helper processes spawned after baseline capture; totalRssMb reflects main process tree only.';
      } else {
        // Check for possible concurrent WebKit activity (e.g., user opened Safari during benchmark).
        const webContentCount = matched.filter((p) => p.name.includes('WebContent')).length;
        const unconfirmed = matched.filter((p) => p.attribution === 'baseline_delta');
        if (lsofConfirmedCount > 0 && unconfirmed.length === 0) {
          attributionMethod = 'macos_baseline_pid_delta+lsof';
        } else if (lsofConfirmedCount > 0) {
          attributionMethod = 'macos_baseline_pid_delta+lsof_partial';
          if (webContentCount > 1 || matched.length > 4) {
            caveat = `${unconfirmed.length} additional com.apple.WebKit.* XPC helper(s) appeared after baseline without lsof config-dir match (possible concurrent WebKit app activity).`;
          }
        } else {
          attributionMethod = 'macos_baseline_pid_delta';
          if (webContentCount > 1 || matched.length > 4) {
            caveat = `${matched.length} com.apple.WebKit.* XPC helpers (${webContentCount} WebContent) appeared after baseline without lsof disambiguation; another macOS WebKit app may have launched concurrently.`;
          }
        }
      }
    } else {
      // Fallback when caller did not capture a pre-launch baseline: match by process start window.
      const rootEtime = rootRow.etimeSecs;
      for (const { row, name } of candidateWebKit) {
        const lsofHit = matcher(row.pid, row);
        const withinEtime =
          rootEtime !== null && row.etimeSecs !== null && row.etimeSecs <= rootEtime + 3;
        if (lsofHit || withinEtime) {
          if (lsofHit) lsofConfirmedCount += 1;
          matched.push({
            pid: row.pid,
            name,
            rssMb: roundMbFromKb(row.rssKb),
            rssKb: row.rssKb,
            attribution: lsofHit ? 'lsof_confirmed' : 'etime_window_heuristic',
          });
        }
      }
      attributionMethod =
        lsofConfirmedCount > 0 ? 'macos_lsof_plus_etime_heuristic' : 'macos_etime_window_heuristic';
      caveat =
        'No pre-launch WebKit XPC baseline was provided; attribution relies on process elapsed-time window and/or lsof descriptors.';
    }

    for (const item of matched) {
      webkitXpcProcesses.push(item);
    }
  }

  webkitXpcProcesses.sort((a, b) => a.pid - b.pid);
  const webkitXpcKb = webkitXpcProcesses.reduce((sum, p) => sum + p.rssKb, 0);
  const mainProcessRssMb = roundMbFromKb(mainTreeKb);
  const webkitXpcRssMb = roundMbFromKb(webkitXpcKb);
  const totalRssMb = Math.round((mainProcessRssMb + webkitXpcRssMb) * 10) / 10;

  return {
    mainProcessRssMb,
    rootOnlyRssMb: roundMbFromKb(rootOnlyKb),
    webkitXpcRssMb,
    totalRssMb,
    processCount: mainTreeProcessCount + webkitXpcProcesses.length,
    mainTreeProcessCount,
    webkitXpcProcesses: webkitXpcProcesses.map(({ pid, name, rssMb, attribution }) => ({
      pid,
      name,
      rssMb,
      attribution,
    })),
    attributionMethod,
    caveat,
  };
}

/**
 * Measures resident set size (RSS in MiB) for `rootPid` including direct children AND
 * attributed macOS `com.apple.WebKit.*` XPC helper processes (or Linux WebKitGTK children).
 */
export function measureProcessTreeRssMb(rootPid, options = {}) {
  const platform = options.platform ?? process.platform;
  if (!rootPid) return null;

  if (platform === 'win32') {
    return {
      mainProcessRssMb: null,
      rootOnlyRssMb: null,
      webkitXpcRssMb: 0,
      totalRssMb: null,
      processCount: 0,
      mainTreeProcessCount: 0,
      webkitXpcProcesses: [],
      attributionMethod: 'unsupported_win32_ps',
      caveat: 'POSIX ps RSS sampling is not available on Windows; measure WebView2 + main WorkingSet via PowerShell/PerfMon.',
    };
  }

  const psArgs =
    platform === 'darwin'
      ? ['-ww', '-ax', '-o', 'pid=,ppid=,rss=,etime=,args=']
      : ['-ax', '-o', 'pid=,ppid=,rss=,etime=,args='];
  const psOutput =
    typeof options.psOutput === 'string' ? options.psOutput : defaultExec('ps', psArgs);
  if (!psOutput) return null;

  const rows = parsePsSnapshot(psOutput);
  return computeAttributedRssFromRows({
    rows,
    rootPid,
    platform,
    baseline: options.baseline ?? null,
    configDir: options.configDir ?? null,
    lsofMatches: options.lsofMatches ?? null,
  });
}
