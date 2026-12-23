#!/usr/bin/env node
/**
 * Updates SHA-256 checksums across all Dev Commander package manager manifests
 * (Homebrew Cask, winget, Flatpak, AUR PKGBUILD) from a GitHub Release SHA256SUMS.txt.
 *
 * Usage:
 *   node scripts/update-packaging-checksums.mjs --sums SHA256SUMS.txt [--version 1.6.0] [--root .] [--check]
 *   gh release download v1.6.0 -p SHA256SUMS.txt -O - | node scripts/update-packaging-checksums.mjs --sums -
 *
 * Fails closed (exit code 1) if any required release artifact checksum is missing,
 * malformed, or if a manifest anchor cannot be matched.
 */

import fs from 'node:fs';
import path from 'node:path';
import { pathToFileURL } from 'node:url';

const SHA256_RE = /^[0-9a-f]{64}$/;

/**
 * Parses a standard `sha256sum` file (`<64-hex>  <filename>` or `<64-hex> *<filename>`).
 * @param {string} content
 * @returns {Map<string, string>} filename -> lowercase 64-char SHA-256 hex digest
 */
export function parseSha256Sums(content) {
  const sums = new Map();
  const lines = String(content ?? '')
    .replace(/\r\n/g, '\n')
    .split('\n');

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i].trim();
    if (!line || line.startsWith('#')) continue;
    const match = /^([0-9a-fA-F]{64})\s+\*?(.+)$/.exec(line);
    if (!match) {
      throw new Error(`Malformed SHA256SUMS line ${i + 1}: "${line}"`);
    }
    const digest = match[1].toLowerCase();
    const rawName = match[2].trim().replace(/^\.\//, '');
    if (!rawName) {
      throw new Error(`Missing filename on SHA256SUMS line ${i + 1}.`);
    }
    if (!SHA256_RE.test(digest)) {
      throw new Error(`Invalid SHA-256 digest for "${rawName}" on line ${i + 1}.`);
    }
    sums.set(rawName, digest);
  }

  return sums;
}

function requireSum(sums, filename) {
  const digest = sums.get(filename);
  if (!digest) {
    throw new Error(`Required release artifact "${filename}" was not found in SHA256SUMS.txt.`);
  }
  return digest;
}

function replaceExactlyOnce(content, pattern, replacer, label) {
  let count = 0;
  const updated = content.replace(pattern, (...args) => {
    count += 1;
    return replacer(...args);
  });
  if (count !== 1) {
    throw new Error(`Expected exactly 1 match for ${label}, found ${count}.`);
  }
  return updated;
}

/**
 * Computes updated contents for all 4 package manager manifests without touching disk.
 * @param {{ repoRoot: string, version: string, sums: Map<string, string> }} opts
 * @returns {Array<{ relPath: string, fullPath: string, before: string, after: string, changed: boolean }>}
 */
export function computePackagingManifestUpdates({ repoRoot, version, sums }) {
  const normalizedVersion = String(version ?? '')
    .trim()
    .replace(/^v/i, '');
  if (!normalizedVersion) {
    throw new Error('Target version must not be empty.');
  }

  const dmgHash = requireSum(sums, `Dev.Commander_${normalizedVersion}_universal.dmg`);
  const winX64Hash = requireSum(sums, `Dev.Commander_${normalizedVersion}_x64-setup.exe`);
  const winArm64Hash = requireSum(sums, `Dev.Commander_${normalizedVersion}_arm64-setup.exe`);
  const debAmd64Hash = requireSum(sums, `Dev.Commander_${normalizedVersion}_amd64.deb`);
  const debArm64Hash = requireSum(sums, `Dev.Commander_${normalizedVersion}_arm64.deb`);
  const appImageAmd64Hash = requireSum(sums, `Dev.Commander_${normalizedVersion}_amd64.AppImage`);
  const appImageArm64Hash = requireSum(sums, `Dev.Commander_${normalizedVersion}_aarch64.AppImage`);

  const specs = [
    {
      relPath: 'packaging/homebrew/dev-commander.rb',
      transform(raw) {
        return replaceExactlyOnce(
          raw,
          /^(\s*sha256\s+)(?::no_check(?:\s*#.*)?|"[0-9a-fA-F]{64}")$/m,
          (_m, prefix) => `${prefix}"${dmgHash}"`,
          'Homebrew Cask sha256',
        );
      },
    },
    {
      relPath: 'packaging/winget/krocon.DevCommander.installer.yaml',
      transform(raw) {
        let next = replaceExactlyOnce(
          raw,
          /(-\s+Architecture:\s*x64[\s\S]*?InstallerUrl:[^\n]*\n)(?:\s*#[^\n]*\n)?(\s*InstallerSha256:\s*)[0-9a-fA-F]{64}/m,
          (_m, head, field) => `${head}${field}${winX64Hash.toUpperCase()}`,
          'winget x64 InstallerSha256',
        );
        next = replaceExactlyOnce(
          next,
          /(-\s+Architecture:\s*arm64[\s\S]*?InstallerUrl:[^\n]*\n)(?:\s*#[^\n]*\n)?(\s*InstallerSha256:\s*)[0-9a-fA-F]{64}/m,
          (_m, head, field) => `${head}${field}${winArm64Hash.toUpperCase()}`,
          'winget arm64 InstallerSha256',
        );
        return next;
      },
    },
    {
      relPath: 'packaging/linux/io.github.krocon.devcommander.yml',
      transform(raw) {
        let next = replaceExactlyOnce(
          raw,
          /(only-arches:\s*\n\s*-\s*x86_64[\s\S]*?url:[^\n]*\n)(?:\s*#[^\n]*\n)?(\s*sha256:\s*)[0-9a-fA-F]{64}/m,
          (_m, head, field) => `${head}${field}${debAmd64Hash}`,
          'Flatpak x86_64 sha256',
        );
        next = replaceExactlyOnce(
          next,
          /(only-arches:\s*\n\s*-\s*aarch64[\s\S]*?url:[^\n]*\n)(?:\s*#[^\n]*\n)?(\s*sha256:\s*)[0-9a-fA-F]{64}/m,
          (_m, head, field) => `${head}${field}${debArm64Hash}`,
          'Flatpak aarch64 sha256',
        );
        return next;
      },
    },
    {
      relPath: 'packaging/linux/PKGBUILD',
      transform(raw) {
        let next = raw.replace(/^# Update sha256sums from SHA256SUMS\.txt[^\n]*\n/m, '');
        next = replaceExactlyOnce(
          next,
          /^(sha256sums_x86_64=\(')(?:SKIP|[0-9a-fA-F]{64})('\))$/m,
          (_m, open, close) => `${open}${appImageAmd64Hash}${close}`,
          'PKGBUILD sha256sums_x86_64',
        );
        next = replaceExactlyOnce(
          next,
          /^(sha256sums_aarch64=\(')(?:SKIP|[0-9a-fA-F]{64})('\))$/m,
          (_m, open, close) => `${open}${appImageArm64Hash}${close}`,
          'PKGBUILD sha256sums_aarch64',
        );
        return next;
      },
    },
  ];

  return specs.map(({ relPath, transform }) => {
    const fullPath = path.join(repoRoot, relPath);
    const before = fs.readFileSync(fullPath, 'utf8');
    const after = transform(before);
    return {
      relPath,
      fullPath,
      before,
      after,
      changed: before !== after,
    };
  });
}

/**
 * Updates (or verifies when `checkOnly` is true) all packaging manifests on disk.
 * @param {{ repoRoot: string, version: string, sumsContent: string, checkOnly?: boolean }} opts
 */
export function updatePackagingChecksums({ repoRoot, version, sumsContent, checkOnly = false }) {
  const sums = parseSha256Sums(sumsContent);
  const updates = computePackagingManifestUpdates({ repoRoot, version, sums });

  if (checkOnly) {
    const drifted = updates.filter((u) => u.changed).map((u) => u.relPath);
    if (drifted.length > 0) {
      throw new Error(
        `Packaging manifest checksums are out of date for v${version}: ${drifted.join(', ')}`,
      );
    }
    return updates;
  }

  for (const item of updates) {
    if (item.changed) {
      fs.writeFileSync(item.fullPath, item.after, 'utf8');
    }
  }
  return updates;
}

function parseCliArgs(argv) {
  let sumsPath = '';
  let version = '';
  let repoRoot = path.resolve(import.meta.dirname, '..');
  let checkOnly = false;

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === '--sums' && argv[i + 1]) {
      sumsPath = argv[++i];
    } else if (arg === '--version' && argv[i + 1]) {
      version = argv[++i];
    } else if (arg === '--root' && argv[i + 1]) {
      repoRoot = path.resolve(argv[++i]);
    } else if (arg === '--check') {
      checkOnly = true;
    }
  }

  if (!sumsPath) {
    throw new Error(
      'Missing required --sums <path|-> argument (path to release SHA256SUMS.txt or "-" for stdin).',
    );
  }

  if (!version) {
    const rootPkg = JSON.parse(fs.readFileSync(path.join(repoRoot, 'package.json'), 'utf8'));
    version = rootPkg.version;
  }

  return { sumsPath, version, repoRoot, checkOnly };
}

function main() {
  try {
    const { sumsPath, version, repoRoot, checkOnly } = parseCliArgs(process.argv.slice(2));
    const sumsContent =
      sumsPath === '-' ? fs.readFileSync(0, 'utf8') : fs.readFileSync(path.resolve(sumsPath), 'utf8');

    const updates = updatePackagingChecksums({
      repoRoot,
      version,
      sumsContent,
      checkOnly,
    });

    const normalizedVersion = version.replace(/^v/i, '');
    if (checkOnly) {
      console.log(
        `Packaging checksum check PASSED: all ${updates.length} manifests match v${normalizedVersion} SHA256SUMS.txt.`,
      );
    } else {
      const changedCount = updates.filter((u) => u.changed).length;
      console.log(
        `Updated packaging checksums for v${normalizedVersion} (${changedCount}/${updates.length} manifests changed).`,
      );
    }
  } catch (err) {
    console.error(`update-packaging-checksums FAILED: ${err instanceof Error ? err.message : String(err)}`);
    process.exit(1);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main();
}
